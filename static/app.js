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
    if (state.editing) await api("PATCH", `/api/posts/${state.editing.id}`, body);
    else await api("POST", "/api/posts", body);
    localStorage.setItem("cc.lastPlatforms", JSON.stringify(body.platforms));
    $("#post-dlg").close();
    toast(state.editing ? "Saved" : "Post added");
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
