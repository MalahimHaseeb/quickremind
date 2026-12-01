#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod db;
mod parser;
mod scheduler;
mod speech;
mod voice;

use chrono::{DateTime, Local};
use db::{Db, Reminder};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
use tauri_plugin_notification::NotificationExt;
use tokio::sync::Notify;

struct AppState {
    db: Db,
    wake: Arc<Notify>,
    recording: Mutex<Option<voice::Recording>>,
    recording_gen: AtomicU64,
    downloading: Arc<AtomicBool>,
}

#[derive(Serialize)]
struct Preview {
    task: String,
    due_at: i64,
    when: String,
}

#[derive(Serialize)]
struct ListItem {
    id: i64,
    text: String,
    when: String,
    due_at: i64,
    done: bool,
    delivered: bool,
}

#[derive(Serialize, Clone)]
struct Progress {
    done: u64,
    total: u64,
}

fn format_local(ms: i64) -> String {
    DateTime::from_timestamp_millis(ms)
        .map(|d| d.with_timezone(&Local).format("%a %d %b, %I:%M %p").to_string())
        .unwrap_or_default()
}

fn model_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path().app_data_dir().map_err(|e| e.to_string())
}

fn begin_model_download(app: AppHandle, flag: Arc<AtomicBool>) {
    let dir = match model_dir(&app) {
        Ok(d) => d,
        Err(_) => return,
    };
    if voice::model_ready(&dir) {
        return;
    }
    if flag
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }
    tauri::async_runtime::spawn_blocking(move || {
        let progress_app = app.clone();
        let result = voice::download_model(&dir, move |done, total| {
            let _ = progress_app.emit("model-progress", Progress { done, total });
        });
        flag.store(false, Ordering::SeqCst);
        match result {
            Ok(()) => {
                let _ = app.emit("model-ready", ());
            }
            Err(e) => {
                let _ = app.emit("model-error", e);
            }
        }
    });
}

fn show_popup(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.center();
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
        let _ = app.emit("popup-opened", ());
    }
}

#[tauri::command]
fn preview_reminder(text: String) -> Result<Preview, String> {
    let parsed = parser::parse(&text, Local::now())?;
    Ok(Preview {
        task: parsed.task,
        due_at: parsed.due_at,
        when: parsed.when,
    })
}

#[tauri::command]
fn save_reminder(state: State<AppState>, task: String, due_at: i64) -> Result<(), String> {
    state.db.add(&task, due_at).map_err(|e| e.to_string())?;
    state.wake.notify_one();
    Ok(())
}

#[tauri::command]
fn list_reminders(state: State<AppState>) -> Result<Vec<ListItem>, String> {
    let rows = state.db.list().map_err(|e| e.to_string())?;
    Ok(rows
        .into_iter()
        .map(|r| ListItem {
            id: r.id,
            text: r.text,
            when: format_local(r.due_at),
            due_at: r.due_at,
            done: r.done,
            delivered: r.delivered,
        })
        .collect())
}

#[tauri::command]
fn update_reminder(
    state: State<AppState>,
    id: i64,
    text: String,
    fallback_due_at: i64,
) -> Result<(), String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("Reminder text cannot be empty".to_string());
    }
    let now = Local::now();
    let (new_text, new_due_at) = match parser::parse(trimmed, now) {
        Ok(parsed) => (parsed.task, parsed.due_at),
        Err(e) if e.starts_with("I could not find a time") => {
            if fallback_due_at <= now.timestamp_millis() {
                return Err("That date and time is in the past. Pick a future time".to_string());
            }
            (trimmed.to_string(), fallback_due_at)
        }
        Err(e) => return Err(e),
    };
    state
        .db
        .update(id, &new_text, new_due_at)
        .map_err(|e| e.to_string())?;
    state.wake.notify_one();
    Ok(())
}

#[tauri::command]
fn toggle_done(state: State<AppState>, id: i64, done: bool) -> Result<(), String> {
    state
        .db
        .set_done(id, done, scheduler::now_ms())
        .map_err(|e| e.to_string())?;
    state.wake.notify_one();
    Ok(())
}

#[tauri::command]
fn delete_reminder(state: State<AppState>, id: i64) -> Result<(), String> {
    state.db.delete(id).map_err(|e| e.to_string())?;
    state.wake.notify_one();
    Ok(())
}

#[tauri::command]
fn clear_day(state: State<AppState>, start: i64, end: i64) -> Result<(), String> {
    state
        .db
        .delete_range(start, end)
        .map_err(|e| e.to_string())?;
    state.wake.notify_one();
    Ok(())
}

#[tauri::command]
fn clear_all_reminders(state: State<AppState>) -> Result<(), String> {
    state.db.clear_all().map_err(|e| e.to_string())?;
    state.wake.notify_one();
    Ok(())
}

fn cancel_active_recording(state: &AppState) {
    state.recording_gen.fetch_add(1, Ordering::SeqCst);
    let taken = state.recording.lock().unwrap().take();
    if let Some(rec) = taken {
        tauri::async_runtime::spawn_blocking(move || voice::cancel(rec));
    }
}

#[tauri::command]
fn hide_popup(window: tauri::WebviewWindow, state: State<AppState>) {
    cancel_active_recording(&state);
    let _ = window.hide();
}

#[tauri::command]
fn model_status(app: AppHandle, state: State<AppState>) -> Result<bool, String> {
    let dir = model_dir(&app)?;
    let ready = voice::model_ready(&dir);
    if !ready {
        begin_model_download(app.clone(), state.downloading.clone());
    }
    Ok(ready)
}

#[tauri::command]
async fn start_recording(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    if state.recording.lock().unwrap().is_some() {
        return Ok(());
    }
    let model = voice::model_path(&model_dir(&app)?);
    if !model.exists() {
        return Err("Voice model is still downloading".to_string());
    }
    let gen = state.recording_gen.load(Ordering::SeqCst);
    let emit_app = app.clone();
    let stop_app = app.clone();
    let rec = tauri::async_runtime::spawn_blocking(move || {
        voice::start(
            model,
            move |partial| {
                let _ = emit_app.emit("voice-partial", partial);
            },
            move || {
                let _ = stop_app.emit("voice-auto-stop", ());
            },
        )
    })
    .await
    .map_err(|e| e.to_string())??;

    let leftover = {
        let mut slot = state.recording.lock().unwrap();
        if state.recording_gen.load(Ordering::SeqCst) != gen || slot.is_some() {
            Some(rec)
        } else {
            *slot = Some(rec);
            None
        }
    };
    if let Some(extra) = leftover {
        let _ = tauri::async_runtime::spawn_blocking(move || voice::cancel(extra)).await;
    }
    Ok(())
}

#[tauri::command]
async fn cancel_recording(state: State<'_, AppState>) -> Result<(), String> {
    state.recording_gen.fetch_add(1, Ordering::SeqCst);
    let taken = state.recording.lock().unwrap().take();
    if let Some(rec) = taken {
        let _ = tauri::async_runtime::spawn_blocking(move || voice::cancel(rec)).await;
    }
    Ok(())
}

#[tauri::command]
async fn stop_recording(app: AppHandle, state: State<'_, AppState>) -> Result<String, String> {
    let taken = state.recording.lock().unwrap().take();
    let rec = taken.ok_or("Not recording".to_string())?;
    let model = voice::model_path(&model_dir(&app)?);
    tauri::async_runtime::spawn_blocking(move || voice::finish(rec, &model))
        .await
        .map_err(|e| e.to_string())?
}

async fn deliver(app: AppHandle, db: Db, reminder: Reminder, missed: bool) {
    let id = reminder.id;
    let phrase = if missed {
        format!(
            "Reminder. You missed this one from {}. {}",
            format_local(reminder.due_at),
            reminder.text
        )
    } else {
        format!("Reminder. {}", reminder.text)
    };

    let _ = app
        .notification()
        .builder()
        .title("QuickRemind")
        .body(reminder.text.clone())
        .show();

    let _ = tauri::async_runtime::spawn_blocking(move || speech::speak(&phrase)).await;

    let _ = db.mark_delivered(id);
    let _ = app.emit("reminders-changed", ());
}

fn main() {
    let primary = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::Space);
    let backup = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyR);
    let handler_primary = primary.clone();
    let handler_backup = backup.clone();

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_popup(app);
        }))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec!["hidden"]),
        ))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(move |app, pressed, event| {
                    let ours = pressed == &handler_primary || pressed == &handler_backup;
                    if ours && event.state() == ShortcutState::Pressed {
                        show_popup(app);
                    }
                })
                .build(),
        )
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
                let app = window.app_handle();
                if let Some(state) = app.try_state::<AppState>() {
                    cancel_active_recording(&state);
                }
                let _ = app.emit("popup-closed", ());
            }
        })
        .setup(move |app| {
            let data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data_dir)?;
            let db_path = data_dir.join("reminders.db");
            let db = Db::open(db_path.to_str().unwrap())?;
            let wake = Arc::new(Notify::new());
            let downloading = Arc::new(AtomicBool::new(false));

            app.manage(AppState {
                db: db.clone(),
                wake: wake.clone(),
                recording: Mutex::new(None),
                recording_gen: AtomicU64::new(0),
                downloading: downloading.clone(),
            });

            begin_model_download(app.handle().clone(), downloading.clone());

            let handle = app.handle().clone();
            let sched_db = db.clone();
            let deliver_db = db.clone();
            let sched_wake = wake.clone();
            tauri::async_runtime::spawn(async move {
                scheduler::run(sched_db, sched_wake, move |reminder, missed| {
                    let handle = handle.clone();
                    let db = deliver_db.clone();
                    async move { deliver(handle, db, reminder, missed).await }
                })
                .await;
            });

            let compact_db = db.clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    tokio::time::sleep(Duration::from_secs(86400)).await;
                    let _ = compact_db.compact();
                }
            });

            let primary_ok = app.global_shortcut().register(primary).is_ok();
            let backup_ok = app.global_shortcut().register(backup).is_ok();
            if !primary_ok && !backup_ok {
                let _ = app
                    .notification()
                    .builder()
                    .title("QuickRemind")
                    .body("The keyboard shortcut is blocked on this desktop. Click the QuickRemind icon in the top bar and choose Add reminder.")
                    .show();
            }

            let open_item = MenuItem::with_id(app, "open", "Add reminder", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open_item, &quit_item])?;
            let mut tray = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip("QuickRemind")
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "open" => show_popup(app),
                    "quit" => app.exit(0),
                    _ => {}
                });
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            tray.build(app)?;

            if !cfg!(debug_assertions) {
                let _ = app.autolaunch().enable();
            }

            let started_hidden = std::env::args().any(|a| a == "hidden");
            if cfg!(debug_assertions) || !started_hidden {
                let delayed = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(250)).await;
                    show_popup(&delayed);
                });
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            preview_reminder,
            save_reminder,
            list_reminders,
            update_reminder,
            toggle_done,
            delete_reminder,
            clear_day,
            clear_all_reminders,
            hide_popup,
            model_status,
            start_recording,
            cancel_recording,
            stop_recording
        ])
        .run(tauri::generate_context!())
        .expect("error while running QuickRemind");
}