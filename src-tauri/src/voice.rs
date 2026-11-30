use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use regex::Regex;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, Once};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

const MAX_SECONDS: u64 = 30;
const TARGET_RATE: u32 = 16000;
const MODEL_FILE: &str = "ggml-base.en-q5_1.bin";
const MODEL_URL: &str =
    "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.en-q5_1.bin";
const MIN_MODEL_BYTES: u64 = 10_000_000;
const HINT: &str = "Remind me to call mom at 5:30 pm tomorrow.";
const IDLE_UNLOAD_SECS: u64 = 180;

type Captured = Result<(Vec<f32>, u32), String>;

static CONTEXT: Mutex<Option<WhisperContext>> = Mutex::new(None);
static MODEL: Mutex<Option<PathBuf>> = Mutex::new(None);
static LAST_USED: AtomicU64 = AtomicU64::new(0);
static WATCHER: Once = Once::new();

pub struct Recording {
    stop: Arc<AtomicBool>,
    handle: JoinHandle<Captured>,
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub fn cpu_supported() -> bool {
    is_x86_feature_detected!("avx2")
        && is_x86_feature_detected!("fma")
        && is_x86_feature_detected!("f16c")
}

#[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
pub fn cpu_supported() -> bool {
    true
}

pub fn model_path(dir: &Path) -> PathBuf {
    dir.join(MODEL_FILE)
}

pub fn model_ready(dir: &Path) -> bool {
    model_path(dir).exists()
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn start_watcher() {
    WATCHER.call_once(|| {
        thread::spawn(|| -> () {
            loop {
                thread::sleep(Duration::from_secs(60));
                let idle = now_secs().saturating_sub(LAST_USED.load(Ordering::Relaxed));
                if idle >= IDLE_UNLOAD_SECS {
                    if let Ok(mut guard) = CONTEXT.try_lock() {
                        *guard = None;
                    }
                }
            }
        });
    });
}

fn with_context<T, F>(model: &Path, work: F) -> Result<T, String>
where
    F: FnOnce(&WhisperContext) -> Result<T, String>,
{
    start_watcher();
    let mut guard = CONTEXT
        .lock()
        .map_err(|_| "Voice engine is busy".to_string())?;
    LAST_USED.store(now_secs(), Ordering::Relaxed);

    if guard.is_none() {
        let path = model.to_str().ok_or("Bad model path".to_string())?;
        match WhisperContext::new_with_params(path, WhisperContextParameters::default()) {
            Ok(ctx) => *guard = Some(ctx),
            Err(_) => {
                let _ = fs::remove_file(model);
                return Err("Voice model was damaged. It will download again".to_string());
            }
        }
    }

    let result = match guard.as_ref() {
        Some(ctx) => work(ctx),
        None => Err("Voice engine failed to start".to_string()),
    };
    LAST_USED.store(now_secs(), Ordering::Relaxed);
    result
}

fn warm_in_background() {
    let known = MODEL.lock().ok().and_then(|g| g.clone());
    if let Some(path) = known {
        thread::spawn(move || {
            if path.exists() {
                let _ = with_context(&path, |_| Ok(()));
            }
        });
    }
}

fn fetch<F: Fn(u64, u64)>(part: &Path, on_progress: &F) -> Result<(), String> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(30))
        .build();

    let response = agent
        .get(MODEL_URL)
        .call()
        .map_err(|_| "Could not download the voice model. Check your internet".to_string())?;

    let total = response
        .header("Content-Length")
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0);

    let mut reader = response.into_reader();
    let mut file = File::create(part).map_err(|e| e.to_string())?;
    let mut buffer = [0u8; 65536];
    let mut done: u64 = 0;
    let mut last_report = Instant::now();

    loop {
        let n = reader.read(&mut buffer).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        file.write_all(&buffer[..n]).map_err(|e| e.to_string())?;
        done += n as u64;
        if last_report.elapsed() >= Duration::from_millis(250) {
            on_progress(done, total);
            last_report = Instant::now();
        }
    }

    file.flush().map_err(|e| e.to_string())?;
    drop(file);

    if total > 0 && done != total {
        return Err("Voice model download was cut short".to_string());
    }
    if done < MIN_MODEL_BYTES {
        return Err("Voice model download looks wrong".to_string());
    }

    on_progress(done, if total > 0 { total } else { done });
    Ok(())
}

pub fn download_model<F: Fn(u64, u64)>(dir: &Path, on_progress: F) -> Result<(), String> {
    let target = model_path(dir);
    if target.exists() {
        return Ok(());
    }
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let part = dir.join(format!("{}.part", MODEL_FILE));

    match fetch(&part, &on_progress) {
        Ok(()) => fs::rename(&part, &target).map_err(|e| e.to_string()),
        Err(e) => {
            let _ = fs::remove_file(&part);
            Err(e)
        }
    }
}

fn push<T: Copy>(buf: &Arc<Mutex<Vec<f32>>>, data: &[T], channels: usize, conv: fn(T) -> f32) {
    let mut guard = match buf.lock() {
        Ok(g) => g,
        Err(_) => return,
    };
    for frame in data.chunks(channels) {
        let sum: f32 = frame.iter().map(|s| conv(*s)).sum();
        guard.push(sum / frame.len() as f32);
    }
}

fn capture(stop: Arc<AtomicBool>, ready: &Sender<Result<(), String>>) -> Captured {
    let host = cpal::default_host();
    let device = host
        .default_input_device()
        .ok_or("No microphone found".to_string())?;
    let config = device.default_input_config().map_err(|e| e.to_string())?;
    let sample_rate = config.sample_rate().0;
    let channels = config.channels() as usize;
    let format = config.sample_format();
    let stream_config: cpal::StreamConfig = config.into();

    let buffer = Arc::new(Mutex::new(Vec::<f32>::new()));
    let buf = buffer.clone();
    let err_fn = |_e: cpal::StreamError| {};

    let stream = match format {
        cpal::SampleFormat::F32 => device.build_input_stream(
            &stream_config,
            move |data: &[f32], _: &cpal::InputCallbackInfo| push(&buf, data, channels, |s| s),
            err_fn,
            None,
        ),
        cpal::SampleFormat::I16 => device.build_input_stream(
            &stream_config,
            move |data: &[i16], _: &cpal::InputCallbackInfo| {
                push(&buf, data, channels, |s: i16| s as f32 / 32768.0)
            },
            err_fn,
            None,
        ),
        cpal::SampleFormat::U16 => device.build_input_stream(
            &stream_config,
            move |data: &[u16], _: &cpal::InputCallbackInfo| {
                push(&buf, data, channels, |s: u16| (s as f32 - 32768.0) / 32768.0)
            },
            err_fn,
            None,
        ),
        _ => return Err("Microphone format not supported".to_string()),
    }
    .map_err(|e| e.to_string())?;

    stream.play().map_err(|e| e.to_string())?;
    let _ = ready.send(Ok(()));

    let started = Instant::now();
    while !stop.load(Ordering::Relaxed) && started.elapsed() < Duration::from_secs(MAX_SECONDS) {
        thread::sleep(Duration::from_millis(40));
    }
    drop(stream);

    let samples = buffer.lock().map_err(|_| "Audio buffer failed".to_string())?.clone();
    Ok((samples, sample_rate))
}

pub fn start() -> Result<Recording, String> {
    if !cpu_supported() {
        return Err("This computer's processor is too old for voice".to_string());
    }
    warm_in_background();

    let stop = Arc::new(AtomicBool::new(false));
    let stop_thread = stop.clone();
    let (ready_tx, ready_rx) = channel::<Result<(), String>>();

    let handle = thread::spawn(move || {
        let result = capture(stop_thread, &ready_tx);
        if let Err(e) = &result {
            let _ = ready_tx.send(Err(e.clone()));
        }
        result
    });

    match ready_rx.recv_timeout(Duration::from_secs(3)) {
        Ok(Ok(())) => Ok(Recording { stop, handle }),
        Ok(Err(e)) => {
            let _ = handle.join();
            Err(e)
        }
        Err(_) => {
            stop.store(true, Ordering::Relaxed);
            Err("Microphone did not start".to_string())
        }
    }
}

pub fn cancel(rec: Recording) {
    rec.stop.store(true, Ordering::Relaxed);
    let _ = rec.handle.join();
}

fn resample(input: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || input.is_empty() {
        return input.to_vec();
    }
    let ratio = from as f64 / to as f64;
    let out_len = (input.len() as f64 / ratio) as usize;
    (0..out_len)
        .map(|i| {
            let pos = i as f64 * ratio;
            let idx = pos as usize;
            let frac = (pos - idx as f64) as f32;
            let a = input[idx];
            let b = *input.get(idx + 1).unwrap_or(&a);
            a + (b - a) * frac
        })
        .collect()
}

fn clean_transcript(raw: &str) -> String {
    let tags = Regex::new(r"\[[^\]]*\]|\([^)]*\)|[♪♫]").unwrap();
    let spaces = Regex::new(r"\s+").unwrap();
    let without_tags = tags.replace_all(raw, " ");
    spaces.replace_all(&without_tags, " ").trim().to_string()
}

fn only_letters(text: &str) -> String {
    text.to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}

fn is_empty_or_hint(text: &str) -> bool {
    let flat = only_letters(text);
    flat.is_empty() || flat == only_letters(HINT)
}

fn transcribe(model: &Path, audio: &[f32]) -> Result<String, String> {
    let seconds = audio.len() as f32 / TARGET_RATE as f32;
    let audio_ctx = ((seconds * 50.0) as i32 + 250).clamp(500, 1500);
    let threads = thread::available_parallelism()
        .map(|n| n.get() as i32)
        .unwrap_or(2)
        .clamp(1, 6);

    let raw = with_context(model, |ctx| {
        let mut state = ctx.create_state().map_err(|e| e.to_string())?;

        let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        params.set_language(Some("en"));
        params.set_translate(false);
        params.set_initial_prompt(HINT);
        params.set_no_context(true);
        params.set_no_timestamps(true);
        params.set_single_segment(true);
        params.set_suppress_blank(true);
        params.set_suppress_non_speech_tokens(true);
        params.set_temperature_inc(0.0);
        params.set_audio_ctx(audio_ctx);
        params.set_n_threads(threads);
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_special(false);
        params.set_print_timestamps(false);

        state.full(params, audio).map_err(|e| e.to_string())?;

        let count = state.full_n_segments().map_err(|e| e.to_string())?;
        let mut text = String::new();
        for i in 0..count {
            let piece = state.full_get_segment_text(i).map_err(|e| e.to_string())?;
            text.push_str(&piece);
            text.push(' ');
        }
        Ok(text)
    })?;

    let cleaned = clean_transcript(&raw);
    if is_empty_or_hint(&cleaned) {
        return Ok(String::new());
    }
    Ok(cleaned)
}

pub fn finish(rec: Recording, model: &Path) -> Result<String, String> {
    rec.stop.store(true, Ordering::Relaxed);
    let (samples, rate) = rec
        .handle
        .join()
        .map_err(|_| "Recording crashed".to_string())??;

    if !model.exists() {
        return Err("Voice model is still downloading".to_string());
    }
    if let Ok(mut known) = MODEL.lock() {
        *known = Some(model.to_path_buf());
    }

    let mut audio = resample(&samples, rate, TARGET_RATE);
    if audio.len() < 8000 {
        return Ok(String::new());
    }
    if audio.len() < 17600 {
        audio.resize(17600, 0.0);
    }
    transcribe(model, &audio)
}