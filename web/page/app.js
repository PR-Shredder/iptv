// De webversie van PulseTv. De server erachter staat in web/src/main.rs.
"use strict";
const $ = (selector) => document.querySelector(selector);
const STORE = "pulsetv-playlist";
const PAGE = 120;
let items = [], tab = "live", found = [], shown = 0;

/// The provider's own address goes through this site, because a browser may not load http from https.
const through = (url) => "/api/stream?url=" + encodeURIComponent(url);

async function post(path, data) {
  const answer = await fetch("/api/" + path, { method: "POST", body: JSON.stringify(data) }).catch(() => null);
  if (!answer) throw new Error("This site can't be reached. Check your connection.");
  if (answer.status === 401 && path !== "login") { show("login"); throw new Error(""); }
  if (!answer.ok) throw new Error(answer.headers.get("content-type")?.startsWith("text/plain") ? await answer.text() : "Something went wrong here. Try again in a moment.");
  return answer;
}

function show(id) {
  for (const part of ["login", "add", "busy", "library", "show"]) $("#" + part).hidden = part !== id;
  $("#bar").hidden = id !== "library" && id !== "show";
}

const saved = () => JSON.parse(localStorage.getItem(STORE) || "null");

async function load(playlist) {
  show("busy");
  try {
    items = await (await post("list", playlist)).json();
    localStorage.setItem(STORE, JSON.stringify(playlist));
    open(["live", "movie", "series"].find((kind) => items.some((i) => kindOf(i) === kind)) || "live");
  } catch (e) {
    if (!e.message) return;
    show("add");
    $("#add .error").textContent = e.message;
  }
}

// Episodes in an M3U list are separate items.
const kindOf = (item) => item.kind === "episode" ? "series" : item.kind;

function open(kind) {
  tab = kind;
  for (const button of document.querySelectorAll("nav button")) button.dataset.tab === kind ? button.setAttribute("aria-current", "page") : button.removeAttribute("aria-current");
  $("#search").value = "";
  $("#search").placeholder = { live: "Search channels", movie: "Search movies", series: "Search shows" }[kind];
  const groups = [...new Set(items.filter((i) => kindOf(i) === kind && i.group).map((i) => i.group))];
  $("#group").replaceChildren(new Option("All categories", ""), ...groups.map((g) => new Option(g, g)));
  show("library");
  filter();
}

const plain = (text) => text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();

function filter() {
  const words = plain($("#search").value).split(/\s+/).filter(Boolean), group = $("#group").value;
  found = items.filter((i) => kindOf(i) === tab && (!group || i.group === group) && (!words.length || words.every((w) => (i.plain ??= plain(i.name)).includes(w))));
  shown = 0;
  $("#items").className = tab === "live" ? "list" : "posters";
  $("#items").replaceChildren();
  $("#none").hidden = found.length > 0;
  more();
}

function more() {
  $("#items").append(...found.slice(shown, shown += PAGE).map((item) => card(item, tab === "live")));
}

function card(item, small) {
  const button = document.createElement("button"), art = document.createElement("span"), name = document.createElement("b");
  button.className = "item";
  art.className = "art";
  name.textContent = item.name;
  if (item.logo) {
    const image = new Image();
    image.loading = "lazy";
    image.alt = "";
    image.onerror = () => image.remove();
    image.src = item.logo.startsWith("https:") ? item.logo : through(item.logo);
    art.append(image);
  }
  const text = document.createElement("span");
  text.className = "text";
  text.append(name);
  if (small && item.group) {
    const group = document.createElement("small");
    group.textContent = item.group;
    text.append(group);
  }
  button.append(art, text);
  button.onclick = () => item.url ? play(item) : openShow(item);
  return button;
}

async function openShow(item) {
  show("show");
  scrollTo(0, 0);
  $("#show h1").textContent = item.name;
  $("#show .plot").textContent = "Loading episodes";
  $("#episodes").replaceChildren();
  try {
    const info = await (await post("info", { ...saved(), kind: "series", id: item.id })).json();
    $("#show .plot").textContent = info.description || "";
    const seasons = new Map();
    for (const episode of info.episodes) seasons.set(episode.group, [...(seasons.get(episode.group) || []), episode]);
    for (const [season, episodes] of seasons) {
      const title = document.createElement("h2"), list = document.createElement("div");
      title.textContent = season;
      list.className = "list";
      list.append(...episodes.map((episode) => card(episode, false)));
      $("#episodes").append(title, list);
    }
    if (!info.episodes.length) $("#show .plot").textContent = "This show has no episodes.";
  } catch (e) {
    $("#show .plot").textContent = e.message;
  }
}

// --- Player ---
const dialog = $("#player"), video = dialog.querySelector("video");
let engine = null, quiet = 0;

function stop() {
  engine?.destroy();
  engine = null;
  video.onerror = null;
  video.removeAttribute("src");
  video.load();
}

function play(item) {
  stop();
  $("#playing").textContent = item.name;
  dialog.querySelector(".error").textContent = "";
  if (!dialog.open) dialog.showModal();
  wake();
  const path = item.url.split("?")[0].toLowerCase();
  // A live address without an ending is usually MPEG-TS. Some providers only have one of the two.
  const ways = item.kind !== "live" ? [file] : path.endsWith(".m3u8") ? [hls, (url, next) => ts(url.replace(/\.m3u8(?=$|\?)/i, ".ts"), next)] : [ts, hls];
  const attempt = () => {
    const way = ways.shift();
    if (way) way(item.url, attempt);
    else failed(item);
  };
  attempt();
}

function failed(item) {
  stop();
  dialog.querySelector(".error").textContent = item.kind === "live"
    ? "This channel can't be played here. It may be offline, in use on another device, or in a format browsers don't support. Try it in the PulseTv app."
    : "Your browser can't play this file. Movies in MKV or AVI often only work in the PulseTv app.";
}

const start = () => video.play().catch(() => {}); // The browser may want a tap first; the controls are visible.

function file(url, next) {
  video.onerror = next;
  video.src = through(url);
  start();
}

function hls(url, next) {
  if (!Hls.isSupported()) return file(url, next); // iPhone plays HLS by itself.
  let repaired = false;
  const player = engine = new Hls();
  player.on(Hls.Events.ERROR, (_, error) => {
    if (!error.fatal) return;
    if (error.type === Hls.ErrorTypes.MEDIA_ERROR && !repaired) { repaired = true; return player.recoverMediaError(); }
    player.destroy();
    engine = null;
    next();
  });
  player.loadSource(through(url));
  player.attachMedia(video);
  player.on(Hls.Events.MANIFEST_PARSED, start);
}

function ts(url, next) {
  if (!mpegts.isSupported()) return next();
  const player = engine = mpegts.createPlayer({ type: "mpegts", isLive: true, url: through(url) }, { liveBufferLatencyChasing: false });
  player.on(mpegts.Events.ERROR, () => {
    if (engine !== player) return;
    engine = null;
    player.destroy();
    next();
  });
  player.attachMediaElement(video);
  player.load();
  start();
}

function wake() {
  dialog.classList.remove("quiet");
  clearTimeout(quiet);
  quiet = setTimeout(() => dialog.classList.toggle("quiet", !video.paused), 3000);
}
dialog.onpointermove = dialog.onkeydown = dialog.onpointerdown = wake;
dialog.onclose = stop; // Also frees the connection at the provider.
$("#close").onclick = () => dialog.close();

// --- Forms ---
$("#login").onsubmit = async (event) => {
  event.preventDefault();
  try {
    await post("login", { code: event.target.code.value });
    event.target.reset();
    saved() ? load(saved()) : show("add");
  } catch (e) {
    $("#login .error").textContent = e.message;
  }
};

function fields() {
  const kind = $("#add").kind.value;
  for (const label of document.querySelectorAll("#add [data-for]")) {
    label.hidden = label.dataset.for !== kind;
    const input = label.querySelector("input");
    input.required = !label.hidden && !["username", "password"].includes(input.name);
  }
}
$("#add").onchange = fields;
$("#add").onsubmit = (event) => {
  event.preventDefault();
  const form = event.target;
  $("#add .error").textContent = "";
  load(form.kind.value === "m3u" ? { source: form.source.value } : { server: form.server.value, username: form.username.value, password: form.password.value });
};
$("#change").onclick = () => show("add");
$("#back").onclick = () => show("library");
for (const button of document.querySelectorAll("nav button")) button.onclick = () => open(button.dataset.tab);
let typing = 0;
$("#search").oninput = () => { clearTimeout(typing); typing = setTimeout(filter, 150); };
$("#group").onchange = filter;
new IntersectionObserver((entries) => { if (entries[0].isIntersecting && shown < found.length) more(); }, { rootMargin: "800px" }).observe($("#more"));
fields();
// Shows the access code form by itself when that is still needed.
saved() ? load(saved()) : post("check", {}).then(() => show("add")).catch((e) => { if (e.message) { show("login"); $("#login .error").textContent = e.message; } });
