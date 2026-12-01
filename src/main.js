const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const input = document.getElementById("text");
const status = document.getElementById("status");
const mic = document.getElementById("mic");
const listEl = document.getElementById("list");
const preview = document.getElementById("preview");
const previewTask = document.getElementById("previewTask");
const previewWhen = document.getElementById("previewWhen");
const saveBtn = document.getElementById("save");
const editBtn = document.getElementById("edit");
const clearAllBtn = document.getElementById("clearAll");
const modelBox = document.getElementById("model");
const modelText = document.getElementById("modelText");
const track = document.getElementById("track");
const fill = document.getElementById("fill");

const TAIL_DELAY = 350;
const EDIT_HINT = "Edit the reminder text, date, and/or time above";

const CHECK_ICON =
  '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3.2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M5 12.5l4.5 4.5L19 7.5"/></svg>';
const EDIT_ICON =
  '<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 20h9"/><path d="M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4Z"/></svg>';
const TRASH_ICON =
  '<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M4 7h16"/><path d="M10 11v6M14 11v6"/><path d="M6 7l1 12a2 2 0 0 0 2 2h6a2 2 0 0 0 2-2l1-12"/><path d="M9 7V4h6v3"/></svg>';

let state = "idle";
let pending = null;
let pendingRaw = "";
let timer = null;
let modelReady = false;
let modelHideTimer = null;
let editingId = null;

function wait(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function pad(n) {
  return String(n).padStart(2, "0");
}

function dayKey(ms) {
  const d = new Date(ms);
  return d.getFullYear() + "-" + pad(d.getMonth() + 1) + "-" + pad(d.getDate());
}

function dayStart(ms) {
  const d = new Date(ms);
  return new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
}

function dayEnd(ms) {
  const d = new Date(ms);
  return new Date(d.getFullYear(), d.getMonth(), d.getDate() + 1).getTime();
}

function dayDiff(ms) {
  return Math.round((dayStart(ms) - dayStart(Date.now())) / 86400000);
}

function dayLabel(ms) {
  const full = new Date(ms).toLocaleDateString([], {
    weekday: "short",
    day: "numeric",
    month: "short",
    year: "numeric",
  });
  const diff = dayDiff(ms);
  if (diff === 0) return "Today, " + full;
  if (diff === 1) return "Tomorrow, " + full;
  if (diff === -1) return "Yesterday, " + full;
  return full;
}

function timeLabel(ms) {
  return new Date(ms).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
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
}

function hidePreview() {
  preview.hidden = true;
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

function buildEditForm(item) {
  const form = document.createElement("div");
  form.className = "rowedit";

  const editInput = document.createElement("input");
  editInput.className = "rowedit-input";
  editInput.type = "text";
  editInput.value = item.text;
  editInput.setAttribute("aria-label", "Edit reminder text");

  const d = new Date(item.due_at);

  const whenRow = document.createElement("div");
  whenRow.className = "rowedit-when";

  const dateLabel = document.createElement("label");
  dateLabel.className = "rowedit-when-label";
  dateLabel.textContent = "Date";

  const dateInput = document.createElement("input");
  dateInput.className = "rowedit-date";
  dateInput.type = "date";
  dateInput.value = d.getFullYear() + "-" + pad(d.getMonth() + 1) + "-" + pad(d.getDate());
  const nowD = new Date();
  dateInput.min = nowD.getFullYear() + "-" + pad(nowD.getMonth() + 1) + "-" + pad(nowD.getDate());
  dateInput.setAttribute("aria-label", "Edit date");

  const timeLabelEl = document.createElement("label");
  timeLabelEl.className = "rowedit-when-label";
  timeLabelEl.textContent = "Time";

  const timePicker = document.createElement("input");
  timePicker.className = "rowedit-timepicker";
  timePicker.type = "time";
  timePicker.value = pad(d.getHours()) + ":" + pad(d.getMinutes());
  timePicker.setAttribute("aria-label", "Edit time");

  const dateCol = document.createElement("div");
  dateCol.className = "rowedit-when-col";
  dateCol.appendChild(dateLabel);
  dateCol.appendChild(dateInput);

  const timeCol = document.createElement("div");
  timeCol.className = "rowedit-when-col";
  timeCol.appendChild(timeLabelEl);
  timeCol.appendChild(timePicker);

  whenRow.appendChild(dateCol);
  whenRow.appendChild(timeCol);

  const footer = document.createElement("div");
  footer.className = "rowedit-footer";

  const hint = document.createElement("span");
  hint.className = "rowedit-hint";
  hint.textContent = EDIT_HINT;

  const actions = document.createElement("div");
  actions.className = "rowedit-actions";

  const cancelEdit = document.createElement("button");
  cancelEdit.className = "btn plain sm";
  cancelEdit.type = "button";
  cancelEdit.textContent = "Cancel";
  cancelEdit.addEventListener("click", async () => {
    editingId = null;
    await refreshList();
    input.focus();
  });

  const saveEdit = document.createElement("button");
  saveEdit.className = "btn prominent sm";
  saveEdit.type = "button";
  saveEdit.textContent = "Save";

  const showHintError = (msg, focusEl) => {
    hint.textContent = msg;
    hint.classList.add("error");
    if (focusEl) focusEl.focus();
  };

  const commitEdit = async () => {
    const newText = editInput.value.trim();
    if (!newText) {
      showHintError("Reminder text cannot be empty", editInput);
      return;
    }

    const dateVal = dateInput.value;
    const timeVal = timePicker.value;
    if (!dateVal) {
      showHintError("Please pick a date", dateInput);
      return;
    }
    if (!timeVal) {
      showHintError("Please pick a time", timePicker);
      return;
    }

    const picked = new Date(dateVal + "T" + timeVal).getTime();
    if (isNaN(picked)) {
      showHintError("Invalid date or time. Please re-select", dateInput);
      return;
    }

    if (picked <= Date.now()) {
      showHintError("That date and time is in the past. Pick a future time", timePicker);
      return;
    }

    saveEdit.disabled = true;
    cancelEdit.disabled = true;
    try {
      await invoke("update_reminder", {
        id: item.id,
        text: newText,
        fallbackDueAt: picked,
      });
      editingId = null;
      setStatus("Reminder updated", false);
      await refreshList();
      input.focus();
    } catch (e) {
      showHintError(String(e), editInput);
      saveEdit.disabled = false;
      cancelEdit.disabled = false;
    }
  };

  saveEdit.addEventListener("click", commitEdit);

  const editKeydown = (event) => {
    if (event.key === "Enter") {
      event.preventDefault();
      event.stopPropagation();
      commitEdit();
    } else if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      editingId = null;
      refreshList();
      input.focus();
    }
  };
  editInput.addEventListener("keydown", editKeydown);
  dateInput.addEventListener("keydown", editKeydown);
  timePicker.addEventListener("keydown", editKeydown);

  const clearHint = () => {
    hint.classList.remove("error");
    hint.textContent = EDIT_HINT;
  };
  editInput.addEventListener("input", clearHint);
  dateInput.addEventListener("change", clearHint);
  timePicker.addEventListener("change", clearHint);

  actions.appendChild(cancelEdit);
  actions.appendChild(saveEdit);
  footer.appendChild(hint);
  footer.appendChild(actions);
  form.appendChild(editInput);
  form.appendChild(whenRow);
  form.appendChild(footer);

  return { form, focusEl: editInput };
}

function buildRow(item) {
  const row = document.createElement("li");
  row.className = "row" + (item.done ? " done" : "");

  if (editingId === item.id) {
    const { form, focusEl } = buildEditForm(item);
    row.appendChild(form);
    return { row, focusEl };
  }

  const check = document.createElement("button");
  check.className = "check";
  check.type = "button";
  check.setAttribute("role", "checkbox");
  check.setAttribute("aria-checked", item.done ? "true" : "false");
  check.setAttribute(
    "aria-label",
    (item.done ? "Mark as not done: " : "Mark as done: ") + item.text
  );
  check.innerHTML = '<span class="checkcircle">' + CHECK_ICON + "</span>";
  check.addEventListener("click", async () => {
    check.disabled = true;
    try {
      await invoke("toggle_done", { id: item.id, done: !item.done });
      await refreshList();
    } catch (e) {
      check.disabled = false;
      setStatus("Could not update: " + String(e), true);
    }
  });

  const body = document.createElement("div");
  body.className = "rowbody";
  const title = document.createElement("div");
  title.className = "rowtitle";
  title.textContent = item.text;
  const when = document.createElement("div");
  when.className = "rowwhen";
  when.textContent = timeLabel(item.due_at);
  body.appendChild(title);
  body.appendChild(when);

  const actions = document.createElement("div");
  actions.className = "rowactions";

  const edit = document.createElement("button");
  edit.className = "editbtn";
  edit.type = "button";
  edit.setAttribute("aria-label", "Edit reminder " + item.text);
  edit.innerHTML = EDIT_ICON;
  edit.addEventListener("click", async () => {
    editingId = item.id;
    await refreshList();
  });

  const remove = document.createElement("button");
  remove.className = "del";
  remove.type = "button";
  remove.setAttribute("aria-label", "Delete reminder " + item.text);
  remove.innerHTML = TRASH_ICON;
  remove.addEventListener("click", async () => {
    remove.disabled = true;
    try {
      await invoke("delete_reminder", { id: item.id });
      await refreshList();
    } catch (e) {
      remove.disabled = false;
      setStatus("Could not delete: " + String(e), true);
    }
  });

  actions.appendChild(edit);
  actions.appendChild(remove);
  row.appendChild(check);
  row.appendChild(body);
  row.appendChild(actions);

  return { row, focusEl: null };
}

function buildDay(dayItems) {
  const first = dayItems[0].due_at;
  const label = dayLabel(first);

  const section = document.createElement("section");
  section.className = "day";

  const header = document.createElement("div");
  header.className = "day-header";

  const title = document.createElement("span");
  title.className = "day-title" + (dayDiff(first) === 0 ? " today" : "");
  title.textContent = label;

  const clear = document.createElement("button");
  clear.className = "btn-clear-day";
  clear.type = "button";
  clear.textContent = "Clear";
  clear.title = "Delete all reminders on this date";
  clear.setAttribute("aria-label", "Clear all reminders on " + label);
  clear.addEventListener("click", async () => {
    const confirmed = window.confirm("Delete all reminders on this date? This cannot be undone.");
    if (!confirmed) return;
    clear.disabled = true;
    try {
      await invoke("clear_day", { start: dayStart(first), end: dayEnd(first) });
      if (dayItems.some((i) => i.id === editingId)) {
        editingId = null;
      }
      setStatus("Cleared " + label, false);
      await refreshList();
      input.focus();
    } catch (e) {
      clear.disabled = false;
      setStatus("Could not clear: " + String(e), true);
    }
  });

  header.appendChild(title);
  header.appendChild(clear);

  const ul = document.createElement("ul");
  ul.className = "group";

  let focusEl = null;
  for (const item of dayItems) {
    const built = buildRow(item);
    if (built.focusEl) focusEl = built.focusEl;
    ul.appendChild(built.row);
  }

  section.appendChild(header);
  section.appendChild(ul);
  return { section, focusEl };
}

async function refreshList() {
  let items = [];
  try {
    items = await invoke("list_reminders");
  } catch (e) {
    items = [];
  }

  const scrollTop = listEl.scrollTop;
  listEl.textContent = "";

  if (items.length === 0) {
    editingId = null;
    const ul = document.createElement("ul");
    ul.className = "group";
    const empty = document.createElement("li");
    empty.className = "empty";
    empty.textContent = "Nothing here yet. Press the green button and say what to remember.";
    ul.appendChild(empty);
    listEl.appendChild(ul);
    return;
  }

  const groups = new Map();
  for (const item of items) {
    const key = dayKey(item.due_at);
    if (!groups.has(key)) {
      groups.set(key, []);
    }
    groups.get(key).push(item);
  }

  const keys = Array.from(groups.keys()).sort().reverse();

  let focusInput = null;
  for (const key of keys) {
    const built = buildDay(groups.get(key));
    if (built.focusEl) focusInput = built.focusEl;
    listEl.appendChild(built.section);
  }

  listEl.scrollTop = scrollTop;

  if (focusInput) {
    focusInput.focus();
    focusInput.select();
  }
}

async function closePopup() {
  clearTimer();
  try {
    await invoke("cancel_recording");
  } catch (e) {}
  state = "idle";
  pending = null;
  pendingRaw = "";
  editingId = null;
  setMic(false);
  hidePreview();
  await invoke("hide_popup");
}

async function previewText(text) {
  clearTimer();
  pendingRaw = text;
  try {
    pending = await invoke("preview_reminder", { text });
    state = "confirm";
    showPreview(pending);
    setStatus("Press Enter or Save to add, or Edit to change it", false);
  } catch (e) {
    state = "idle";
    pending = null;
    pendingRaw = "";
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
  saveBtn.disabled = true;
  editBtn.disabled = true;
  try {
    await invoke("save_reminder", { task: item.task, dueAt: item.due_at });
    state = "idle";
    pending = null;
    pendingRaw = "";
    input.value = "";
    hidePreview();
    setStatus("Saved. Reminder set for " + item.when, false);
    await refreshList();
    input.focus();
  } catch (e) {
    state = "confirm";
    setStatus("Could not save: " + String(e), true);
  } finally {
    saveBtn.disabled = false;
    editBtn.disabled = false;
  }
}

async function startListening() {
  clearTimer();
  pending = null;
  pendingRaw = "";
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
  setStatus("Listening\u2026 speak now, then press Enter, Ctrl+M or the mic button", false);
}

async function stopListening() {
  state = "thinking";
  setMic(false);
  const partialSnapshot = input.value.trim();
  if (!partialSnapshot) {
    setStatus("Finishing up\u2026", false);
  }
  try {
    await wait(TAIL_DELAY);
    setStatus("Transcribing\u2026", false);
    const text = await invoke("stop_recording");
    const final = text || partialSnapshot;
    if (!final) {
      state = "idle";
      setStatus("Heard nothing. Type it or press the mic button to try again", false);
      input.focus();
      return;
    }
    input.value = final;
    await previewText(final);
  } catch (e) {
    state = "idle";
    setStatus(String(e) + ". Type your reminder instead", true);
    input.focus();
  }
}

function toggleMic() {
  if (state === "listening") {
    stopListening();
  } else if (state === "idle" || state === "confirm") {
    startListening();
  }
}

function addShortcutHint() {
  const hints = document.querySelector(".hints");
  if (!hints) return;
  const item = document.createElement("span");
  const isMac = /Mac|iPhone|iPad/.test(navigator.platform);
  item.innerHTML = isMac
    ? "<kbd>Cmd</kbd> <kbd>M</kbd> Mic on or off"
    : "<kbd>Ctrl</kbd> <kbd>M</kbd> Mic on or off";
  hints.insertBefore(item, hints.children[2] || null);
}

document.addEventListener("keydown", (event) => {
  if (
    (event.ctrlKey || event.metaKey) &&
    !event.shiftKey &&
    !event.altKey &&
    typeof event.key === "string" &&
    event.key.toLowerCase() === "m"
  ) {
    if (event.target.closest && event.target.closest(".rowedit")) {
      return;
    }
    event.preventDefault();
    toggleMic();
    return;
  }
  if (event.key === "Escape") {
    event.preventDefault();
    closePopup();
    return;
  }
  if (event.key === "Enter") {
    if (event.target.closest && (
      event.target.closest("button") ||
      event.target.closest(".rowedit")
    )) {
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
    pendingRaw = "";
    hidePreview();
  }
  if (state === "listening" || state === "starting") {
    invoke("cancel_recording").catch(() => {});
    state = "idle";
    setMic(false);
    setStatus("Typing mode. Press Enter to set it", false);
  }
});

input.addEventListener("wheel", (event) => {
  const delta = Math.abs(event.deltaX) > Math.abs(event.deltaY)
    ? event.deltaX
    : (event.shiftKey ? event.deltaY : 0);
  if (delta !== 0) {
    event.preventDefault();
    input.scrollLeft += delta;
  }
}, { passive: false });

mic.addEventListener("click", () => {
  toggleMic();
});

saveBtn.addEventListener("click", () => {
  confirmSave();
});

editBtn.addEventListener("click", () => {
  clearTimer();
  state = "idle";
  input.value = pendingRaw;
  pending = null;
  pendingRaw = "";
  hidePreview();
  setStatus("Edit your reminder text, then press Enter", false);
  input.focus();
  const len = input.value.length;
  input.setSelectionRange(len, len);
});

clearAllBtn.addEventListener("click", async () => {
  const items = listEl.querySelectorAll(".row");
  if (items.length === 0) {
    setStatus("No reminders to clear", false);
    return;
  }
  const confirmed = window.confirm("Delete all reminders? This cannot be undone.");
  if (!confirmed) return;
  clearAllBtn.disabled = true;
  try {
    await invoke("clear_all_reminders");
    editingId = null;
    setStatus("All reminders cleared", false);
    await refreshList();
    input.focus();
  } catch (e) {
    setStatus("Could not clear reminders: " + String(e), true);
  } finally {
    clearAllBtn.disabled = false;
  }
});

listen("popup-opened", () => {
  editingId = null;
  input.value = "";
  pendingRaw = "";
  hidePreview();
  state = "idle";
  pending = null;
  setStatus("", false);
  refreshList();
  input.focus();
});

listen("popup-closed", () => {
  clearTimer();
  state = "idle";
  pending = null;
  pendingRaw = "";
  editingId = null;
  input.value = "";
  setMic(false);
  hidePreview();
  setStatus("", false);
});

listen("reminders-changed", () => {
  if (editingId === null) {
    refreshList();
  }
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

listen("voice-partial", (event) => {
  if (state !== "listening") return;
  const partial = String(event.payload).trim();
  if (partial) {
    input.value = partial;
    input.scrollLeft = input.scrollWidth;
  }
});

listen("voice-auto-stop", () => {
  if (state === "listening") {
    stopListening();
  }
});

addShortcutHint();
checkModel();
refreshList();