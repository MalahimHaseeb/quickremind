const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const input = document.getElementById("text");
const status = document.getElementById("status");
const mic = document.getElementById("mic");
const listEl = document.getElementById("list");
const preview = document.getElementById("preview");
const previewTask = document.getElementById("previewTask");
const previewWhen = document.getElementById("previewWhen");
const bar = document.getElementById("bar");
const saveBtn = document.getElementById("save");
const editBtn = document.getElementById("edit");
const modelBox = document.getElementById("model");
const modelText = document.getElementById("modelText");
const track = document.getElementById("track");
const fill = document.getElementById("fill");

const SAVE_DELAY = 2500;
const TAIL_DELAY = 350;

const CLOCK_ICON =
  '<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/></svg>';
const TRASH_ICON =
  '<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M4 7h16"/><path d="M10 11v6M14 11v6"/><path d="M6 7l1 12a2 2 0 0 0 2 2h6a2 2 0 0 0 2-2l1-12"/><path d="M9 7V4h6v3"/></svg>';

let state = "idle";
let pending = null;
let timer = null;
let modelReady = false;
let modelHideTimer = null;

function wait(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function setStatus(message, isError) {
  status.textContent = message;
  status.classList.toggle("error", Boolean(isError));
}

function clearTimer() {
  if (timer) {
    clearTimeout(timer);
    timer = null;
  }
}

function setMic(on) {
  mic.classList.toggle("listening", on);
  mic.setAttribute("aria-pressed", on ? "true" : "false");
  mic.setAttribute("aria-label", on ? "Stop listening" : "Speak a reminder");
}

function showPreview(item) {
  previewTask.textContent = item.task;
  previewWhen.textContent = item.when;
  preview.hidden = false;
  bar.classList.remove("run");
  void bar.offsetWidth;
  bar.classList.add("run");
}

function hidePreview() {
  preview.hidden = true;
  bar.classList.remove("run");
}

function setModel(text, percent) {
  if (modelHideTimer) {
    clearTimeout(modelHideTimer);
    modelHideTimer = null;
  }
  modelBox.hidden = text === "";
  modelText.textContent = text;
  if (percent === null) {
    track.hidden = true;
  } else {
    track.hidden = false;
    track.setAttribute("aria-valuenow", String(percent));
    fill.style.width = percent + "%";
  }
}

async function checkModel() {
  try {
    modelReady = await invoke("model_status");
  } catch (e) {
    modelReady = false;
  }
  if (!modelReady) {
    setModel("Getting the voice model ready", null);
  }
  return modelReady;
}

async function refreshList() {
  let items = [];
  try {
    items = await invoke("list_reminders");
  } catch (e) {
    items = [];
  }
  listEl.textContent = "";

  if (items.length === 0) {
    const empty = document.createElement("li");
    empty.className = "empty";
    empty.textContent = "Nothing waiting. Press the green button and say what to remember.";
    listEl.appendChild(empty);
    return;
  }

  for (const item of items) {
    const row = document.createElement("li");
    row.className = "row";

    const icon = document.createElement("span");
    icon.className = "rowicon";
    icon.innerHTML = CLOCK_ICON;

    const body = document.createElement("div");
    body.className = "rowbody";
    const title = document.createElement("div");
    title.className = "rowtitle";
    title.textContent = item.text;
    const when = document.createElement("div");
    when.className = "rowwhen";
    when.textContent = item.when;
    body.appendChild(title);
    body.appendChild(when);

    const remove = document.createElement("button");
    remove.className = "del";
    remove.type = "button";
    remove.setAttribute("aria-label", "Delete reminder " + item.text);
    remove.innerHTML = TRASH_ICON;
    remove.addEventListener("click", async () => {
      await invoke("delete_reminder", { id: item.id });
      await refreshList();
    });

    row.appendChild(icon);
    row.appendChild(body);
    row.appendChild(remove);
    listEl.appendChild(row);
  }
}

async function closePopup() {
  clearTimer();
  try {
    await invoke("cancel_recording");
  } catch (e) {}
  state = "idle";
  pending = null;
  setMic(false);
  hidePreview();
  await invoke("hide_popup");
}

async function previewText(text) {
  clearTimer();
  try {
    pending = await invoke("preview_reminder", { text });
    state = "confirm";
    showPreview(pending);
    setStatus("Saving in a moment. Press Esc to cancel or Edit to change it", false);
    timer = setTimeout(confirmSave, SAVE_DELAY);
  } catch (e) {
    state = "idle";
    pending = null;
    hidePreview();
    setStatus(String(e), true);
    input.focus();
  }
}

async function confirmSave() {
  clearTimer();
  if (state !== "confirm" || !pending) {
    return;
  }
  const item = pending;
  state = "saving";
  try {
    await invoke("save_reminder", { task: item.task, dueAt: item.due_at });
    hidePreview();
    setStatus("Saved. Reminder set for " + item.when, false);
    await refreshList();
    setTimeout(closePopup, 900);
  } catch (e) {
    state = "idle";
    setStatus(String(e), true);
  }
}

async function startListening() {
  clearTimer();
  pending = null;
  input.value = "";
  state = "starting";
  setMic(false);
  hidePreview();
  setStatus("Starting the microphone", false);

  const ready = await checkModel();
  if (state !== "starting") {
    return;
  }
  if (!ready) {
    state = "idle";
    setStatus("Voice is not ready yet. Type your reminder for now", false);
    input.focus();
    return;
  }

  try {
    await invoke("start_recording");
  } catch (e) {
    state = "idle";
    setMic(false);
    setStatus(String(e) + ". Type your reminder instead", true);
    input.focus();
    return;
  }

  if (state !== "starting") {
    invoke("cancel_recording").catch(() => {});
    return;
  }

  state = "listening";
  setMic(true);
  setStatus("Listening. Speak now, then press Enter", false);
}

async function stopListening() {
  state = "thinking";
  setMic(false);
  setStatus("Finishing up", false);
  try {
    await wait(TAIL_DELAY);
    setStatus("Thinking", false);
    const text = await invoke("stop_recording");
    if (!text) {
      state = "idle";
      setStatus("Heard nothing. Type it or press the green button to try again", false);
      input.focus();
      return;
    }
    input.value = text;
    await previewText(text);
  } catch (e) {
    state = "idle";
    setStatus(String(e) + ". Type your reminder instead", true);
    input.focus();
  }
}

document.addEventListener("keydown", (event) => {
  if (event.key === "Escape") {
    event.preventDefault();
    closePopup();
    return;
  }
  if (event.key === "Enter") {
    if (event.target.closest && event.target.closest("button")) {
      return;
    }
    event.preventDefault();
    if (state === "listening") {
      stopListening();
    } else if (state === "confirm") {
      confirmSave();
    } else if (state === "idle" && input.value.trim()) {
      previewText(input.value.trim());
    }
  }
});

input.addEventListener("input", () => {
  clearTimer();
  if (state === "confirm") {
    state = "idle";
    pending = null;
    hidePreview();
  }
  if (state === "listening" || state === "starting") {
    invoke("cancel_recording").catch(() => {});
    state = "idle";
    setMic(false);
    setStatus("Typing mode. Press Enter to set it", false);
  }
});

mic.addEventListener("click", () => {
  if (state === "listening") {
    stopListening();
  } else if (state === "idle" || state === "confirm") {
    startListening();
  }
});

saveBtn.addEventListener("click", () => {
  confirmSave();
});

editBtn.addEventListener("click", () => {
  clearTimer();
  state = "idle";
  pending = null;
  hidePreview();
  setStatus("Edit your reminder, then press Enter", false);
  input.focus();
});

listen("popup-opened", () => {
  refreshList();
  startListening();
});

listen("model-progress", (event) => {
  const { done, total } = event.payload;
  if (total > 0) {
    const percent = Math.floor((done / total) * 100);
    setModel("Downloading voice model " + percent + "%", percent);
  } else {
    setModel("Downloading voice model " + (done / 1048576).toFixed(0) + " MB", null);
  }
});

listen("model-ready", () => {
  modelReady = true;
  setModel("Voice is ready", 100);
  modelHideTimer = setTimeout(() => setModel("", null), 4000);
});

listen("model-error", (event) => {
  modelReady = false;
  setModel(String(event.payload), null);
});

checkModel();
refreshList();