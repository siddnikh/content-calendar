"use strict";

const $ = (s) => document.querySelector(s);
const PLATFORMS = Object.keys(window.ICONS);
const WEEKDAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const mobile = window.matchMedia("(max-width: 720px)");

const state = {
  projects: [],
  projectId: Number(localStorage.getItem("cc.project")) || null,
  categories: [],
  posts: [],
  year: 0,
  month: 0,
  filter: new Set(JSON.parse(localStorage.getItem("cc.filter") || "[]")),
  selected: null,
  editing: null,
};

const pad = (n) => String(n).padStart(2, "0");
const iso = (d) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
const todayIso = () => iso(new Date());

async function api(method, path, body) {
  const res = await fetch(path, {
    method,
    headers: body ? { "Content-Type": "application/json" } : {},
    body: body ? JSON.stringify(body) : undefined,
  });
  const data = await res.json().catch(() => ({}));
  if (!res.ok) throw new Error(data.error || `Request failed (${res.status})`);
  return data;
}

let toastTimer;
function toast(msg, isError = false) {
  const t = $("#toast");
  t.textContent = msg;
  t.className = "toast" + (isError ? " error" : "");
  t.hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => (t.hidden = true), isError ? 5000 : 1800);
}

function logo(platform) {
  const i = window.ICONS[platform] || window.ICONS.other;
  const span = document.createElement("span");
  span.className = "logo";
  span.title = i.label;
  if (i.color) span.style.color = i.color;
  span.innerHTML = `<svg viewBox="0 0 24 24" aria-hidden="true">${i.svg}</svg>`;
  return span;
}

function logos(platforms) {
  const wrap = el("span", { className: "logos" });
  wrap.append(...platforms.map(logo));
  return wrap;
}

const platformLabels = (platforms) => platforms.map((p) => window.ICONS[p]?.label ?? p).join(", ");

function el(tag, props = {}, ...children) {
  const e = Object.assign(document.createElement(tag), props);
  for (const c of children) if (c != null) e.append(c);
  return e;
}

// ---------- data

async function loadProjects() {
  state.projects = await api("GET", "/api/projects");
  if (!state.projects.some((p) => p.id === state.projectId)) state.projectId = state.projects[0]?.id ?? null;
  localStorage.setItem("cc.project", state.projectId ?? "");
  renderProjects();
}

async function loadCategories() {
  state.categories = state.projectId ? await api("GET", `/api/categories?project_id=${state.projectId}`) : [];
}

function visibleRange() {
  const first = new Date(state.year, state.month, 1);
  const start = new Date(first);
  start.setDate(1 - ((first.getDay() + 6) % 7));
  const end = new Date(start);
  const daysInMonth = new Date(state.year, state.month + 1, 0).getDate();
  const cells = Math.ceil((((first.getDay() + 6) % 7) + daysInMonth) / 7) * 7;
  end.setDate(start.getDate() + cells - 1);
  return { start, end, cells };
}

async function loadPosts() {
  if (!state.projectId) {
    state.posts = [];
    return render();
  }
  const { start, end } = visibleRange();
  const q = new URLSearchParams({ project_id: state.projectId, from: iso(start), to: iso(end) });
  if (state.filter.size) q.set("platform", [...state.filter].join(","));
  $("#grid").classList.add("loading");
  try {
    state.posts = await api("GET", `/api/posts?${q}`);
  } catch (e) {
    toast(e.message, true);
  } finally {
    $("#grid").classList.remove("loading");
  }
  render();
}

async function refreshAll() {
  try {
    await loadCategories();
  } catch (e) {
    toast(e.message, true);
  }
  await loadPosts();
}

// ---------- rendering

function renderProjects() {
  const sel = $("#project");
  sel.replaceChildren(
    ...state.projects.map((p) => el("option", { value: p.id, textContent: p.name, selected: p.id === state.projectId })),
    el("option", { value: "__new", textContent: "+ New project…" }),
  );
}

function card(post) {
  const cat = state.categories.find((c) => c.id === post.category_id);
  const b = el("button", { type: "button", className: `card ${post.status}`, draggable: !mobile.matches });
  b.title = `${post.title} · ${platformLabels(post.platforms)} · ${post.status}${cat ? " · " + cat.name : ""}`;
  b.append(logos(post.platforms), el("span", { className: "t", textContent: post.title }));
  if (post.time) b.append(el("span", { className: "tm", textContent: post.time }));
  if (post.status === "posted") {
    const check = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    check.setAttribute("viewBox", "0 0 24 24");
    check.classList.add("check");
    check.innerHTML = '<path d="m5 12 5 5 9-10" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"/>';
    b.append(check);
  }
  if (cat) b.append(el("span", { className: "dot", style: `background:${cat.color}` }));
  b.addEventListener("click", (e) => {
    e.stopPropagation();
    openPost(post);
  });
  b.addEventListener("dragstart", (e) => {
    e.dataTransfer.setData("text/plain", String(post.id));
    e.dataTransfer.effectAllowed = "move";
    b.classList.add("dragging");
  });
  b.addEventListener("dragend", () => b.classList.remove("dragging"));
  return b;
}

function renderLabel() {
  const label = new Date(state.year, state.month, 1).toLocaleDateString(undefined, { month: "long", year: "numeric" });
  $("#month-label").textContent = label;
  document.title = `${label} · Content Calendar`;
}

function render() {
  renderLabel();

  const { start, cells } = visibleRange();
  const today = todayIso();
  const byDate = new Map();
  for (const p of state.posts) (byDate.get(p.date) ?? byDate.set(p.date, []).get(p.date)).push(p);

  const days = [];
  for (let i = 0; i < cells; i++) {
    const d = new Date(start);
    d.setDate(start.getDate() + i);
    const date = iso(d);
    const cls = ["day"];
    if (d.getMonth() !== state.month) cls.push("out");
    if (date === today) cls.push("today");
    if (mobile.matches && date === state.selected) cls.push("selected");
    const cell = el("div", { className: cls.join(" ") });
    cell.dataset.date = date;
    cell.setAttribute("role", "button");
    cell.setAttribute("aria-label", d.toLocaleDateString(undefined, { weekday: "long", day: "numeric", month: "long" }));
    cell.append(el("span", { className: "num", textContent: d.getDate() }));
    for (const p of byDate.get(date) ?? []) cell.append(card(p));
    days.push(cell);
  }
  $("#grid").replaceChildren(...days);
  renderAgenda(byDate);
  renderFilterButton();
}

function renderAgenda(byDate) {
  const a = $("#agenda");
  a.hidden = !mobile.matches || !state.selected;
  if (a.hidden) return;
  const d = new Date(state.selected + "T00:00");
  $("#agenda-label").textContent = d.toLocaleDateString(undefined, { weekday: "long", day: "numeric", month: "long" });
  const posts = byDate.get(state.selected) ?? [];
  $("#agenda-list").replaceChildren(...(posts.length ? posts.map(card) : [el("p", { className: "empty", textContent: "Nothing planned." })]));
}

function renderFilterButton() {
  const n = state.filter.size;
  $("#filter-count").hidden = !n;
  $("#filter-count").textContent = n;
  $("#filter-btn").classList.toggle("active", n > 0);
}

// ---------- calendar interactions

$("#grid").addEventListener("click", (e) => {
  const cell = e.target.closest(".day");
  if (!cell || !state.projectId) return;
  if (mobile.matches) {
    state.selected = cell.dataset.date;
    render();
    $("#agenda").scrollIntoView({ behavior: "smooth", block: "nearest" });
  } else {
    openPost(null, cell.dataset.date);
  }
});
$("#agenda-add").addEventListener("click", () => openPost(null, state.selected));

$("#grid").addEventListener("dragover", (e) => {
  const cell = e.target.closest(".day");
  if (!cell) return;
  e.preventDefault();
  document.querySelectorAll(".day.drop").forEach((c) => c !== cell && c.classList.remove("drop"));
  cell.classList.add("drop");
});
$("#grid").addEventListener("dragleave", (e) => {
  const cell = e.target.closest(".day");
  if (cell && !cell.contains(e.relatedTarget)) cell.classList.remove("drop");
});
$("#grid").addEventListener("drop", async (e) => {
  const cell = e.target.closest(".day");
  if (!cell) return;
  e.preventDefault();
  cell.classList.remove("drop");
  const id = Number(e.dataTransfer.getData("text/plain"));
  const post = state.posts.find((p) => p.id === id);
  if (!post || post.date === cell.dataset.date) return;
  const prev = post.date;
  post.date = cell.dataset.date;
  render();
  try {
    Object.assign(post, await api("PATCH", `/api/posts/${id}`, { date: cell.dataset.date }));
    toast("Moved");
  } catch (err) {
    post.date = prev;
    render();
    toast(err.message, true);
  }
});

function shiftMonth(delta) {
  const d = new Date(state.year, state.month + delta, 1);
  state.year = d.getFullYear();
  state.month = d.getMonth();
  state.selected = null;
  renderLabel();
  loadPosts();
}
$("#prev").addEventListener("click", () => shiftMonth(-1));
$("#next").addEventListener("click", () => shiftMonth(1));
$("#today").addEventListener("click", () => {
  const now = new Date();
  state.year = now.getFullYear();
  state.month = now.getMonth();
  state.selected = todayIso();
  renderLabel();
  loadPosts();
});
document.addEventListener("keydown", (e) => {
  if (document.querySelector("dialog[open]") || /INPUT|TEXTAREA|SELECT/.test(e.target.tagName)) return;
  if (e.key === "ArrowLeft") shiftMonth(-1);
  if (e.key === "ArrowRight") shiftMonth(1);
});
mobile.addEventListener("change", render);

// ---------- project switcher

$("#project").addEventListener("change", async (e) => {
  if (e.target.value === "__new") {
    renderProjects();
    $("#newproj-form").reset();
    $("#newproj-dlg").showModal();
    return;
  }
  state.projectId = Number(e.target.value);
  localStorage.setItem("cc.project", state.projectId);
  state.selected = null;
  await refreshAll();
});

$("#newproj-form").addEventListener("submit", async (e) => {
  e.preventDefault();
  const btn = e.submitter;
  btn.disabled = true;
  try {
    const p = await api("POST", "/api/projects", { name: e.target.name.value });
    state.projectId = p.id;
    await loadProjects();
    await refreshAll();
    $("#newproj-dlg").close();
    toast(`Created ${p.name}`);
  } catch (err) {
    toast(err.message, true);
  } finally {
    btn.disabled = false;
  }
});

// ---------- filter

function renderFilterList() {
  $("#filter-list").replaceChildren(
    ...PLATFORMS.map((p) => {
      const cb = el("input", { type: "checkbox", checked: state.filter.has(p), value: p });
      cb.addEventListener("change", () => {
        cb.checked ? state.filter.add(p) : state.filter.delete(p);
        localStorage.setItem("cc.filter", JSON.stringify([...state.filter]));
        loadPosts();
      });
      return el("label", {}, logo(p), el("span", { textContent: window.ICONS[p].label }), cb);
    }),
  );
}
function toggleFilter(open) {
  const pop = $("#filter-pop");
  pop.hidden = !(open ?? pop.hidden);
  $("#filter-btn").setAttribute("aria-expanded", String(!pop.hidden));
  if (!pop.hidden) renderFilterList();
}
$("#filter-btn").addEventListener("click", (e) => {
  e.stopPropagation();
  toggleFilter();
});
$("#filter-clear").addEventListener("click", () => {
  state.filter.clear();
  localStorage.setItem("cc.filter", "[]");
  renderFilterList();
  loadPosts();
});
document.addEventListener("click", (e) => {
  if (!e.target.closest(".pop-wrap")) toggleFilter(false);
});
document.addEventListener("keydown", (e) => e.key === "Escape" && toggleFilter(false));

// ---------- post editor

const form = $("#post-form");

$("#platform-pick").append(
  ...PLATFORMS.map((p) => {
    const r = el("input", { type: "checkbox", name: "platforms", value: p });
    const label = el("label", { title: window.ICONS[p].label }, r, el("span", {}, logo(p)));
    label.setAttribute("aria-label", window.ICONS[p].label);
    return label;
  }),
);

function lastPlatforms() {
  try {
    const v = JSON.parse(localStorage.getItem("cc.lastPlatforms"));
    if (Array.isArray(v) && v.length && v.every((p) => PLATFORMS.includes(p))) return v;
  } catch {}
  const legacy = localStorage.getItem("cc.lastPlatform");
  return [PLATFORMS.includes(legacy) ? legacy : "linkedin"];
}

async function fillCategorySelect(projectId, selected) {
  const cats = projectId === state.projectId ? state.categories : await api("GET", `/api/categories?project_id=${projectId}`);
  form.category_id.replaceChildren(
    el("option", { value: "", textContent: "None" }),
    ...cats.map((c) => el("option", { value: c.id, textContent: c.name, selected: c.id === selected })),
  );
}

async function openPost(post, date) {
  state.editing = post;
  form.reset();
  $("#post-error").hidden = true;
  $("#post-dlg-title").textContent = post ? "Edit post" : "New post";
  $("#post-delete").hidden = !post;
  const p = post ?? { title: "", description: "", date, time: null, platforms: lastPlatforms(), status: "draft", category_id: null, project_id: state.projectId };
  form.title.value = p.title;
  form.description.value = p.description;
  form.date.value = p.date;
  form.time.value = p.time ?? "";
  for (const cb of form.querySelectorAll("input[name=platforms]")) cb.checked = p.platforms.includes(cb.value);
  form.querySelector(`input[name=status][value="${p.status}"]`).checked = true;
  form.project_id.replaceChildren(...state.projects.map((x) => el("option", { value: x.id, textContent: x.name, selected: x.id === p.project_id })));
  await fillCategorySelect(p.project_id, p.category_id);
  await loadPreviewData(post).catch((e) => toast(e.message, true));
  setMode(sessionStorage.getItem("cc.mode") === "preview" && post ? "preview" : "write");
  $("#post-dlg").showModal();
  if (!post) form.title.focus();
}

form.project_id.addEventListener("change", () => fillCategorySelect(Number(form.project_id.value), null).catch((e) => toast(e.message, true)));

form.addEventListener("submit", async (e) => {
  e.preventDefault();
  const err = $("#post-error");
  const body = {
    title: form.title.value.trim(),
    description: form.description.value,
    date: form.date.value,
    time: form.time.value || null,
    platforms: [...form.querySelectorAll("input[name=platforms]:checked")].map((cb) => cb.value),
    status: form.status.value,
    category_id: form.category_id.value ? Number(form.category_id.value) : null,
    project_id: Number(form.project_id.value),
  };
  const missing = !body.title ? "Add a title." : !body.description.trim() ? "Add a description." : !body.date ? "Pick a date." : !body.platforms.length ? "Pick at least one platform." : null;
  if (missing) {
    err.textContent = missing;
    err.hidden = false;
    return;
  }
  const save = $("#post-save");
  save.disabled = true;
  save.textContent = "Saving…";
  try {
    let dropped = [];
    if (state.editing) dropped = (await api("PATCH", `/api/posts/${state.editing.id}`, body)).dropped_annotations ?? [];
    else await api("POST", "/api/posts", body);
    localStorage.setItem("cc.lastPlatforms", JSON.stringify(body.platforms));
    $("#post-dlg").close();
    if (dropped.length) toast(`Saved. Removed ${dropped.length} tag${dropped.length === 1 ? "" : "s"} whose text is gone: ${dropped.map((a) => a.part).join(", ")}`);
    else toast(state.editing ? "Saved" : "Post added");
    await loadPosts();
  } catch (ex) {
    err.textContent = ex.message;
    err.hidden = false;
  } finally {
    save.disabled = false;
    save.textContent = "Save";
  }
});
form.addEventListener("keydown", (e) => {
  if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) form.requestSubmit();
});

$("#post-delete").addEventListener("click", async () => {
  const post = state.editing;
  if (!post || !confirm(`Delete “${post.title}”?`)) return;
  try {
    await api("DELETE", `/api/posts/${post.id}`);
    $("#post-dlg").close();
    toast("Deleted");
    await loadPosts();
  } catch (e) {
    toast(e.message, true);
  }
});

// ---------- preview & annotations

const FOLD_CHARS = 210;
const FOLD_LINES = 3;
const preview = { frameworks: [], min: 3, annotations: [] };

// Offsets from the server count code points, so all slicing here goes through Array.from.
function foldOffset(chars) {
  let nl = 0;
  let byLines = null;
  for (let i = 0; i < chars.length; i++) {
    if (chars[i] === "\n" && ++nl === FOLD_LINES) {
      byLines = i;
      break;
    }
  }
  const off = byLines !== null && byLines < FOLD_CHARS ? byLines : FOLD_CHARS;
  if (off >= chars.length || !chars.slice(off).join("").trim()) return null;
  return off;
}

const frameworkName = (key) => preview.frameworks.find((f) => f.key === key)?.name ?? key;

async function loadPreviewData(post) {
  const [fw, anns] = await Promise.all([
    api("GET", "/api/frameworks").catch(() => ({ frameworks: [], min_frameworks: 3 })),
    post ? api("GET", `/api/posts/${post.id}/annotations`) : [],
  ]);
  preview.frameworks = fw.frameworks;
  preview.min = fw.min_frameworks;
  preview.annotations = anns;
}

function previewMode() {
  return form.mode.value === "preview";
}

function setMode(mode) {
  form.querySelector(`input[name=mode][value="${mode}"]`).checked = true;
  form.description.closest("label").hidden = mode === "preview";
  $("#preview").hidden = mode !== "preview";
  closeAnnPop();
  if (mode === "preview") renderPreview();
}

const isDirty = () => !state.editing || form.description.value !== state.editing.description;

function renderPreview() {
  const text = form.description.value;
  const chars = Array.from(text);
  const project = state.projects.find((p) => p.id === Number(form.project_id.value));
  $("#preview-name").textContent = project?.name ?? "Your post";
  $("#preview-avatar").textContent = (project?.name ?? "?").trim().charAt(0).toUpperCase();

  const valid = preview.annotations.filter((a) => chars.slice(a.start, a.end).join("") === a.quote);
  const stale = preview.annotations.length - valid.length;
  const fold = foldOffset(chars);
  let foldDone = fold === null;

  const appendText = (parent, s, e) => {
    if (!foldDone && fold >= s && fold < e) {
      foldDone = true;
      // Keep a newline that sits on the fold above the marker, so it does not add a blank line below.
      const cut = chars[fold] === "\n" ? fold + 1 : fold;
      if (cut > s) parent.append(chars.slice(s, cut).join(""));
      parent.append(el("span", { className: "fold", title: "Where the feed cuts the post" }));
      if (e > cut) parent.append(chars.slice(cut, e).join(""));
      return;
    }
    if (e > s) parent.append(chars.slice(s, e).join(""));
  };

  // Nest boxes; a box that crosses its parent's end is split into two pieces.
  const build = (parent, from, to, list) => {
    let pos = from;
    while (list.length) {
      const a = list.shift();
      const start = Math.max(a.start, pos);
      if (a.end <= start) continue;
      appendText(parent, pos, start);
      const inner = [];
      while (list.length && list[0].start < a.end) {
        const c = list.shift();
        if (c.end <= a.end) inner.push(c);
        else {
          inner.push({ ...c, end: a.end });
          list.push({ ...c, start: a.end });
          list.sort((x, y) => x.start - y.start || y.end - x.end);
        }
      }
      const span = el("span", { className: "ann", title: `${frameworkName(a.framework)} · ${a.part}` });
      span.style.setProperty("--c", a.color);
      span.dataset.id = a.id;
      build(span, start, a.end, inner);
      parent.append(span);
      pos = a.end;
    }
    appendText(parent, pos, to);
  };
  const body = $("#preview-body");
  body.replaceChildren();
  build(body, 0, chars.length, valid.map((a) => ({ ...a })).sort((x, y) => x.start - y.start || y.end - x.end));
  if (!chars.length) body.append(el("span", { className: "empty", textContent: "Nothing written yet." }));

  const seen = new Map();
  for (const a of valid) {
    const k = `${a.framework}\u0000${a.part}`;
    if (!seen.has(k)) seen.set(k, a);
  }
  $("#preview-legend").replaceChildren(
    ...[...seen.values()].map((a) => {
      const s = el("span", { textContent: a.part, title: frameworkName(a.framework) });
      s.style.setProperty("--c", a.color);
      return s;
    }),
  );

  const used = new Set(valid.map((a) => a.framework));
  const row = $("#preview-frameworks");
  const total = preview.frameworks.length;
  const count = el("span", {
    className: "count" + (used.size >= preview.min ? " ok" : ""),
    textContent: total ? `${used.size} of ${total} frameworks` : `${used.size} framework${used.size === 1 ? "" : "s"}`,
    title: `Aim for at least ${preview.min}`,
  });
  const chips = preview.frameworks.map((f) => {
    const first = valid.find((a) => a.framework === f.key);
    const c = el("span", { className: "chip" + (first ? " used" : ""), textContent: f.name, title: f.description });
    if (first) c.style.setProperty("--c", first.color);
    return c;
  });
  row.replaceChildren(count, ...chips);
  if (!total) row.append(el("span", { textContent: "· add FRAMEWORKS.md to the guides folder to list them" }));

  const note = $("#preview-note");
  const msgs = [];
  if (stale) msgs.push(`${stale} tag${stale === 1 ? "" : "s"} no longer match the edited text; saving re-anchors or drops them.`);
  if (!state.editing) msgs.push("Save the post to tag text.");
  note.textContent = msgs.join(" ");
  note.hidden = !msgs.length;
}

function closeAnnPop() {
  $("#ann-pop").hidden = true;
}

function placePop(pop, rect) {
  const box = $("#preview").getBoundingClientRect();
  pop.hidden = false;
  const left = Math.min(Math.max(rect.left - box.left, 0), Math.max(box.width - pop.offsetWidth, 0));
  pop.style.left = `${left}px`;
  pop.style.top = `${rect.bottom - box.top + 6}px`;
}

function charOffsetOf(container, node, offset) {
  const r = document.createRange();
  r.setStart(container, 0);
  r.setEnd(node, offset);
  return Array.from(r.toString()).length;
}

// Matches the server: non-overlapping exact matches, in order.
function occurrenceAt(text, quote, startChar) {
  const starts = [];
  for (let i = text.indexOf(quote); i !== -1; i = text.indexOf(quote, i + quote.length)) starts.push(Array.from(text.slice(0, i)).length);
  const k = starts.indexOf(startChar);
  return { total: starts.length, occurrence: k + 1 };
}

function openTagPop(range) {
  const pop = $("#ann-pop");
  const body = $("#preview-body");
  let quote = range.toString();
  let start = charOffsetOf(body, range.startContainer, range.startOffset);
  const lead = quote.length - quote.trimStart().length;
  start += Array.from(quote.slice(0, lead)).length;
  quote = quote.trim();
  if (!quote) return;
  if (isDirty()) {
    pop.replaceChildren(el("div", { textContent: state.editing ? "Save your edits first, then tag the text." : "Save the post first, then tag the text." }));
    return placePop(pop, range.getBoundingClientRect());
  }
  const fwSel = el("select", { ariaLabel: "Framework" });
  const partWrap = el("div");
  const fws = preview.frameworks;
  if (fws.length) fwSel.append(...fws.map((f) => el("option", { value: f.key, textContent: f.number ? `${f.number}. ${f.name}` : f.name })));
  const fwFree = el("input", { placeholder: "Framework", ariaLabel: "Framework" });
  const partField = () => {
    const f = fws.find((x) => x.key === fwSel.value);
    if (f && f.parts.length) {
      const sel = el("select", { ariaLabel: "Part" });
      sel.append(...f.parts.map((p) => el("option", { value: p.label, textContent: p.label })));
      const sw = el("span", { className: "swatch" });
      const sync = () => sw.style.setProperty("--c", f.parts.find((p) => p.label === sel.value)?.color);
      sel.addEventListener("change", sync);
      sync();
      partWrap.replaceChildren(sel);
      partWrap.prepend(sw);
      partWrap.style.display = "flex";
      partWrap.style.alignItems = "center";
    } else {
      partWrap.replaceChildren(el("input", { placeholder: "Part label", ariaLabel: "Part" }));
    }
  };
  fwSel.addEventListener("change", partField);
  partField();
  const add = el("button", { type: "button", className: "btn primary", textContent: "Tag" });
  const cancel = el("button", { type: "button", className: "btn", textContent: "Cancel" });
  cancel.addEventListener("click", closeAnnPop);
  add.addEventListener("click", async () => {
    const part = partWrap.querySelector("select, input").value.trim();
    const framework = fws.length ? fwSel.value : fwFree.value.trim();
    if (!framework || !part) return toast("Pick a framework and a part.", true);
    const { total, occurrence } = occurrenceAt(state.editing.description, quote, start);
    const body = { framework, part, quote };
    if (total > 1 && occurrence > 0) body.occurrence = occurrence;
    add.disabled = true;
    try {
      const r = await api("POST", `/api/posts/${state.editing.id}/annotations`, body);
      preview.annotations = r.annotations;
      closeAnnPop();
      window.getSelection().removeAllRanges();
      renderPreview();
      toast("Tagged");
    } catch (e) {
      toast(e.message, true);
    } finally {
      add.disabled = false;
    }
  });
  pop.replaceChildren(
    el("div", { className: "q", textContent: `“${quote}”` }),
    fws.length ? fwSel : fwFree,
    partWrap,
    el("div", { className: "acts" }, cancel, add),
  );
  placePop(pop, range.getBoundingClientRect());
  (fws.length ? fwSel : fwFree).focus({ preventScroll: true });
}

function openBoxPop(span) {
  const a = preview.annotations.find((x) => String(x.id) === span.dataset.id);
  if (!a) return;
  const pop = $("#ann-pop");
  const del = el("button", { type: "button", className: "btn danger", textContent: "Remove" });
  const close = el("button", { type: "button", className: "btn", textContent: "Close" });
  close.addEventListener("click", closeAnnPop);
  del.addEventListener("click", async () => {
    try {
      await api("DELETE", `/api/annotations/${a.id}`);
      preview.annotations = preview.annotations.filter((x) => x.id !== a.id);
      closeAnnPop();
      renderPreview();
      toast("Tag removed");
    } catch (e) {
      toast(e.message, true);
    }
  });
  const label = el("div", {}, el("span", { className: "swatch" }), `${frameworkName(a.framework)} · ${a.part}`);
  label.firstChild.style.setProperty("--c", a.color);
  pop.replaceChildren(label, el("div", { className: "q", textContent: `“${a.quote}”` }), el("div", { className: "acts" }, close, del));
  placePop(pop, span.getBoundingClientRect());
}

function onPreviewPointerUp(e) {
  if (e.target.closest("#ann-pop")) return;
  // Let the selection settle (touch handles, double-click word select) before reading it.
  setTimeout(() => {
    const sel = window.getSelection();
    const body = $("#preview-body");
    if (sel.rangeCount && !sel.isCollapsed) {
      const range = sel.getRangeAt(0);
      if (body.contains(range.startContainer) && body.contains(range.endContainer)) return openTagPop(range);
    }
    const box = e.target.closest(".ann");
    if (box) return openBoxPop(box);
    closeAnnPop();
  }, 10);
}
$("#preview-body").addEventListener("mouseup", onPreviewPointerUp);
$("#preview-body").addEventListener("touchend", onPreviewPointerUp);
$("#desc-mode").addEventListener("change", () => {
  sessionStorage.setItem("cc.mode", form.mode.value);
  setMode(form.mode.value);
});
form.description.addEventListener("input", () => previewMode() && renderPreview());
document.addEventListener("mousedown", (e) => {
  if (!$("#ann-pop").hidden && !e.target.closest("#ann-pop, #preview-body")) closeAnnPop();
});

// ---------- project & categories

function renderCategories() {
  const list = $("#cat-list");
  if (!state.categories.length) {
    list.replaceChildren(el("p", { className: "empty", textContent: "No categories yet. They are optional coloured tags for posts." }));
    return;
  }
  list.replaceChildren(
    ...state.categories.map((c) => {
      const color = el("input", { type: "color", value: c.color, ariaLabel: `Colour for ${c.name}` });
      const name = el("input", { value: c.name, ariaLabel: "Category name", autocomplete: "off" });
      const del = el("button", { type: "button", className: "icon-btn", ariaLabel: `Delete ${c.name}`, title: "Delete" });
      del.innerHTML = '<svg viewBox="0 0 24 24"><path d="M5 7h14M10 11v6M14 11v6M6 7l1 12h10l1-12M9 7V4h6v3"/></svg>';
      const update = async (patch) => {
        try {
          Object.assign(c, await api("PATCH", `/api/categories/${c.id}`, patch));
          toast("Saved");
          render();
        } catch (e) {
          toast(e.message, true);
          name.value = c.name;
          color.value = c.color;
        }
      };
      color.addEventListener("change", () => update({ color: color.value }));
      name.addEventListener("change", () => update({ name: name.value }));
      del.addEventListener("click", async () => {
        if (!confirm(`Delete category “${c.name}”? Posts keep existing without it.`)) return;
        try {
          await api("DELETE", `/api/categories/${c.id}`);
          await refreshAll();
          renderCategories();
        } catch (e) {
          toast(e.message, true);
        }
      });
      return el("div", { className: "cat-row" }, color, name, del);
    }),
  );
}

$("#settings-btn").addEventListener("click", () => {
  if (!state.projectId) return toast("Create a project first.");
  $("#project-name").value = state.projects.find((p) => p.id === state.projectId)?.name ?? "";
  renderCategories();
  $("#settings-dlg").showModal();
});

$("#project-name").addEventListener("change", async (e) => {
  try {
    await api("PATCH", `/api/projects/${state.projectId}`, { name: e.target.value });
    await loadProjects();
    toast("Renamed");
  } catch (err) {
    toast(err.message, true);
  }
});

$("#cat-add").addEventListener("submit", async (e) => {
  e.preventDefault();
  const f = e.target;
  try {
    await api("POST", "/api/categories", { project_id: state.projectId, name: f.name.value, color: f.color.value });
    f.name.value = "";
    await loadCategories();
    renderCategories();
  } catch (err) {
    toast(err.message, true);
  }
});

$("#project-delete").addEventListener("click", async () => {
  const p = state.projects.find((x) => x.id === state.projectId);
  if (!p || !confirm(`Delete project “${p.name}” with all its posts and categories?`)) return;
  try {
    await api("DELETE", `/api/projects/${p.id}`);
    $("#settings-dlg").close();
    await loadProjects();
    await refreshAll();
    toast(`Deleted ${p.name}`);
  } catch (e) {
    toast(e.message, true);
  }
});

// ---------- dialogs

document.querySelectorAll("dialog").forEach((d) => {
  d.addEventListener("click", (e) => {
    if (e.target.closest("[data-close]")) return d.close();
    // The backdrop has no element of its own: a click on it targets the dialog at coordinates outside its box.
    const r = d.getBoundingClientRect();
    const outside = e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
    if (e.target === d && outside && e.detail > 0) d.close();
  });
});

// ---------- boot

$("#weekdays").replaceChildren(...WEEKDAYS.map((w) => el("div", { textContent: w })));
(async () => {
  const now = new Date();
  state.year = now.getFullYear();
  state.month = now.getMonth();
  state.selected = todayIso();
  try {
    await loadProjects();
    await refreshAll();
  } catch (e) {
    render();
    toast(`Could not load data: ${e.message}`, true);
  }
})();
