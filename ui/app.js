const DEFAULT_ARL = "10510fa2c46cd5eb698031bfdffad03d05cb5fde487b7f68ca7338267766913b59d203da23168059835bad6c73d663da231b558ef2bd646eff16c41c74616452fed541753e4eb2f8b88824c3ed8d4c484d9babf706faca5cdcbbdb967d34ac26";
const SEED_COLORS = ["#00A8BF", "#0B57D0", "#6750A4", "#146C2E", "#B86200", "#C62828", "#AD1457", "#00695C"];

const isAndroid = /android/i.test(navigator.userAgent);
if (isAndroid) document.body.classList.add("is-android");

const statusText = document.getElementById("statusText");
const percentText = document.getElementById("percentText");
const progressBar = document.getElementById("progressBar");
const queueBadge = document.getElementById("queueBadge");
const ctxMenu = document.getElementById("ctxMenu");

const tauriApi = window.__TAURI__;
const invoke = tauriApi && tauriApi.core ? tauriApi.core.invoke : null;
const listen = tauriApi && tauriApi.event ? tauriApi.event.listen : null;
const appWindow = (!isAndroid && tauriApi && tauriApi.window) ? tauriApi.window.getCurrentWindow() : null;

let currentType = "track";
let currentArl = localStorage.getItem("umi_arl") || DEFAULT_ARL;
let darkMode = localStorage.getItem("umi_dark") !== "0";
let followCover = localStorage.getItem("umi_cover_accent") !== "0";
let activeSeed = localStorage.getItem("umi_seed") || "#00A8BF";
let queue = JSON.parse(localStorage.getItem("umi_queue") || "[]");
let selectionMode = false;
let selectedSet = new Set();
let ctxTargetIdx = -1;

if (!localStorage.getItem("umi_arl")) localStorage.setItem("umi_arl", DEFAULT_ARL);

// Desktop Custom Window Controls (instant theme match!)
if (appWindow) {
  document.getElementById("winMinBtn")?.addEventListener("click", () => appWindow.minimize());
  document.getElementById("winMaxBtn")?.addEventListener("click", () => appWindow.toggleMaximize());
  document.getElementById("winCloseBtn")?.addEventListener("click", () => appWindow.close());
}

// Dynamic Material 3 Palette
function hexToHsl(hex) {
  let c = String(hex || "#00A8BF").replace("#", "");
  if (c.length !== 6) c = "00A8BF";
  const r = parseInt(c.slice(0,2),16)/255, g = parseInt(c.slice(2,4),16)/255, b = parseInt(c.slice(4,6),16)/255;
  const max = Math.max(r,g,b), min = Math.min(r,g,b);
  let h = 0, s = 0, l = (max + min) / 2;
  if (max !== min) {
    const d = max - min;
    s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
    if (max === r) h = ((g - b) / d + (g < b ? 6 : 0)) / 6;
    else if (max === g) h = ((b - r) / d + 2) / 6;
    else h = ((r - g) / d + 4) / 6;
  }
  return { h: Math.round(h*360), s: Math.round(s*100), l: Math.round(l*100) };
}
function hsl(h, s, l, a = 1) {
  const hh = ((h % 360) + 360) % 360, ss = Math.max(0, Math.min(100, s)), ll = Math.max(0, Math.min(100, l));
  return a < 1 ? `hsla(${hh},${ss}%,${ll}%,${a})` : `hsl(${hh},${ss}%,${ll}%)`;
}

function applyTheme() {
  const { h, s } = hexToHsl(activeSeed);
  const pSat = Math.max(55, Math.min(88, s));
  const nSat = Math.max(8, Math.min(18, Math.round(pSat * 0.2)));
  const b = document.body;
  b.classList.toggle("dark-theme", darkMode);

  if (darkMode) {
    b.style.setProperty("--primary",              hsl(h, pSat, 74));
    b.style.setProperty("--on-primary",           hsl(h, pSat, 14));
    b.style.setProperty("--primary-container",    hsl(h, pSat, 23));
    b.style.setProperty("--on-primary-container", hsl(h, pSat, 90));
    b.style.setProperty("--bg",                   hsl(h, nSat, 7));
    b.style.setProperty("--surface-low",          hsl(h, nSat, 11, 0.80));
    b.style.setProperty("--surface",              hsl(h, nSat, 14, 0.84));
    b.style.setProperty("--surface-high",         hsl(h, nSat, 20, 0.90));
    b.style.setProperty("--text",                 hsl(h, nSat, 93));
    b.style.setProperty("--muted",                hsl(h, nSat, 72));
    b.style.setProperty("--outline",              hsl(h, nSat + 8, 65, 0.16));
    b.style.setProperty("--blob-1",               hsl(h, pSat, 46, 0.34));
    b.style.setProperty("--blob-2",               hsl(h + 38, pSat - 8, 42, 0.28));
    b.style.setProperty("--blob-3",               hsl(h - 32, pSat - 14, 48, 0.20));
  } else {
    b.style.setProperty("--primary",              hsl(h, pSat, 36));
    b.style.setProperty("--on-primary",           "#FFFFFF");
    b.style.setProperty("--primary-container",    hsl(h, Math.min(72, pSat), 88));
    b.style.setProperty("--on-primary-container", hsl(h, pSat, 14));
    b.style.setProperty("--bg",                   hsl(h, nSat, 96));
    b.style.setProperty("--surface-low",          "rgba(255,255,255,0.72)");
    b.style.setProperty("--surface",              "rgba(255,255,255,0.82)");
    b.style.setProperty("--surface-high",         hsl(h, nSat + 10, 91, 0.92));
    b.style.setProperty("--text",                 hsl(h, nSat + 8, 12));
    b.style.setProperty("--muted",                hsl(h, nSat + 4, 38));
    b.style.setProperty("--outline",              hsl(h, nSat + 12, 20, 0.14));
    b.style.setProperty("--blob-1",               hsl(h, pSat, 62, 0.30));
    b.style.setProperty("--blob-2",               hsl(h + 40, pSat - 10, 68, 0.28));
    b.style.setProperty("--blob-3",               hsl(h - 35, pSat - 12, 74, 0.24));
  }
  if (invoke && !isAndroid) invoke("set_window_theme", { dark: darkMode }).catch(() => {});
  renderSeedSwatches();
}

function applyCoverAccent(imgUrl) {
  if (!followCover || !imgUrl) return;
  try {
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.onload = () => {
      try {
        const c = document.createElement("canvas"); c.width = 20; c.height = 20;
        const ctx = c.getContext("2d"); ctx.drawImage(img, 0, 0, 20, 20);
        const data = ctx.getImageData(0, 0, 20, 20).data;
        let bestScore = -1, bestHex = null;
        for (let i = 0; i < data.length; i += 4) {
          if (data[i+3] < 200) continue;
          const hex = "#" + [data[i], data[i+1], data[i+2]].map(v => v.toString(16).padStart(2,"0")).join("");
          const { s, l } = hexToHsl(hex);
          if (s < 28 || l < 20 || l > 86) continue;
          const score = s * (1 - Math.abs(l - 50) / 50);
          if (score > bestScore) { bestScore = score; bestHex = hex; }
        }
        if (bestHex) { activeSeed = bestHex; applyTheme(); }
      } catch (_) {}
    };
    img.src = imgUrl;
  } catch (_) {}
}

function setStatus(msg) { statusText.innerText = msg; }
function setProgress(pct, indeterminate = false) {
  if (indeterminate) {
    progressBar.classList.add("indeterminate");
    percentText.innerText = "...";
  } else {
    progressBar.classList.remove("indeterminate");
    const v = Math.max(0, Math.min(100, Math.round(pct)));
    progressBar.style.transform = `scaleX(${v / 100})`;
    percentText.innerText = `${v}%`;
  }
}

// Navigation
document.querySelectorAll(".nav-tab").forEach(tab => {
  tab.addEventListener("click", () => {
    document.querySelectorAll(".nav-tab").forEach(t => t.classList.remove("active"));
    document.querySelectorAll(".view").forEach(v => v.classList.remove("active"));
    tab.classList.add("active");
    document.getElementById(`${tab.dataset.tab}View`).classList.add("active");
  });
});

// Chips
document.querySelectorAll(".m3-chip").forEach(chip => {
  chip.addEventListener("click", () => {
    document.querySelectorAll(".m3-chip").forEach(c => c.classList.remove("active"));
    chip.classList.add("active");
    currentType = chip.dataset.type;
    if (document.getElementById("searchInput").value.trim()) doSearch();
  });
});

// Search
document.getElementById("searchSubmitBtn").addEventListener("click", doSearch);
document.getElementById("searchInput").addEventListener("keydown", e => { if (e.key === "Enter") doSearch(); });

async function doSearch() {
  const query = document.getElementById("searchInput").value.trim();
  if (!query || !invoke) return;
  setStatus(`Searching ${currentType}s...`);
  document.getElementById("resultsList").innerHTML = "";
  try {
    const results = await invoke("search_deezer", { query, searchType: currentType });
    renderResults(results);
    setStatus(`Found ${results.length} results`);
  } catch (err) { setStatus(`Search error: ${err}`); }
}

function renderResults(items) {
  const list = document.getElementById("resultsList");
  list.innerHTML = "";
  items.forEach((item, idx) => {
    const card = document.createElement("div");
    card.className = "track-card";
    card.style.animationDelay = `${Math.min(idx * 20, 180)}ms`;
    card.innerHTML = `
      <img src="${item.image_url}" alt="" loading="lazy">
      <div class="track-info">
        <div class="track-title">${escapeHtml(item.title)}</div>
        <div class="track-artist">${escapeHtml(item.artist)}</div>
      </div>
      <div class="card-actions"><span class="material-icons">${item.track_type === "album" ? "album" : (item.track_type === "playlist" ? "queue_music" : "add")}</span></div>
    `;
    card.addEventListener("click", () => {
      applyCoverAccent(item.image_url);
      if (item.track_type === "album" || item.track_type === "playlist") openAlbumDialog(item);
      else addToQueue(item);
    });
    list.appendChild(card);
  });
}

// Album Dialog
const albumDialog = document.getElementById("albumDialog");
document.getElementById("closeAlbumBtn").addEventListener("click", () => albumDialog.close());

async function openAlbumDialog(item) {
  applyCoverAccent(item.image_url);
  const isPlaylist = item.track_type === "playlist";
  document.getElementById("albumDialogTitle").innerText = `${item.artist} - ${item.title}`;
  const container = document.getElementById("albumTracksList");
  container.innerHTML = `<div class="track-artist" style="padding:10px;">Loading tracks...</div>`;
  albumDialog.showModal();

  const fullBtn = document.getElementById("addFullAlbumBtn");
  fullBtn.innerHTML = isPlaylist
    ? '<span class="material-icons">playlist_add</span> Add Full Playlist'
    : '<span class="material-icons">album</span> Add Full Album';
  fullBtn.onclick = () => { addToQueue(item); albumDialog.close(); };

  try {
    const tracks = isPlaylist
      ? await invoke("get_playlist_tracks", { playlistId: item.id, coverUrl: item.image_url })
      : await invoke("get_album_tracks", { albumId: item.id, coverUrl: item.image_url });
    container.innerHTML = "";
    const frag = document.createDocumentFragment();
    tracks.forEach((t, i) => {
      const row = document.createElement("div");
      row.className = "track-card";
      row.innerHTML = `
        <span class="track-artist" style="width:22px;">${i + 1}.</span>
        <div class="track-info">
          <div class="track-title">${escapeHtml(t.title)}</div>
          <div class="track-artist">${escapeHtml(t.artist || item.artist)}</div>
        </div>
        <span class="material-icons" style="color:var(--primary);">add</span>
      `;
      row.addEventListener("click", () => addToQueue(t));
      frag.appendChild(row);
    });
    container.appendChild(frag);
  } catch (err) {
    container.innerHTML = `<div class="track-artist" style="padding:10px;color:var(--error);">Error: ${err}</div>`;
  }
}

// Selection Mode Helpers
function setSelectionMode(on, initialIdx = -1) {
  selectionMode = on;
  if (!on) selectedSet.clear();
  else if (initialIdx >= 0) selectedSet.add(initialIdx);
  updateSelectionBar();
  renderQueue();
}
function updateSelectionBar() {
  const bar = document.getElementById("selectionBar");
  bar.style.display = selectionMode ? "flex" : "none";
  document.getElementById("selectionCount").innerText = `${selectedSet.size} selected`;
}
function hideCtxMenu() { ctxMenu.style.display = "none"; }
document.addEventListener("click", hideCtxMenu);

function openCtxMenuAt(x, y, idx) {
  ctxTargetIdx = idx;
  ctxMenu.style.left = `${Math.max(8, Math.min(x, window.innerWidth - 180))}px`;
  ctxMenu.style.top = `${Math.max(8, Math.min(y, window.innerHeight - 150))}px`;
  ctxMenu.style.display = "flex";
}
document.getElementById("ctxDownloadBtn")?.addEventListener("click", () => {
  const item = queue[ctxTargetIdx];
  hideCtxMenu();
  if (item) downloadSingle(item);
});
document.getElementById("ctxDownloadAllBtn")?.addEventListener("click", async () => {
  hideCtxMenu();
  for (const item of [...queue]) {
    if (!String(item.status).startsWith("Saved")) await downloadSingle(item);
  }
});
document.getElementById("ctxSelectBtn")?.addEventListener("click", () => {
  if (ctxTargetIdx >= 0) setSelectionMode(true, ctxTargetIdx);
  hideCtxMenu();
});
document.getElementById("ctxDeleteBtn")?.addEventListener("click", () => {
  if (ctxTargetIdx >= 0) { queue.splice(ctxTargetIdx, 1); saveQueue(); renderQueue(); }
  hideCtxMenu();
});
document.getElementById("selectAllBtn").addEventListener("click", () => {
  queue.forEach((_, i) => selectedSet.add(i));
  updateSelectionBar(); renderQueue();
});
document.getElementById("deleteSelectedBtn").addEventListener("click", () => {
  queue = queue.filter((_, i) => !selectedSet.has(i));
  saveQueue(); setSelectionMode(false);
});
document.getElementById("deleteAllBtn").addEventListener("click", () => {
  queue = []; saveQueue(); setSelectionMode(false);
  setStatus("Queue cleared.");
});
document.getElementById("cancelSelBtn").addEventListener("click", () => setSelectionMode(false));

// Queue
function saveQueue() { localStorage.setItem("umi_queue", JSON.stringify(queue)); }
function addToQueue(item) {
  queue.push({ ...item, status: "Paused (Ready)" });
  saveQueue(); renderQueue();
  setStatus(`Added to Queue: ${item.title}`);
}

function renderQueue() {
  const albumBox = document.getElementById("albumQueue");
  const trackBox = document.getElementById("trackQueue");
  if (!albumBox || !trackBox) return;
  albumBox.innerHTML = "";
  trackBox.innerHTML = "";

  const pending = queue.filter(i => !String(i.status).startsWith("Saved")).length;
  queueBadge.style.display = pending > 0 ? "inline-block" : "none";
  queueBadge.innerText = String(pending);

  queue.forEach((item, idx) => {
    const isSel = selectionMode && selectedSet.has(idx);
    const isActive = activeDownloadIds.has(item.id);
    const isPausing = pausingIds.has(item.id);
    const isSaved = String(item.status || "").startsWith("Saved");
    const isPartial = !isSaved && ((item.percent > 0 && item.percent < 100) || String(item.status || "").startsWith("Paused ("));
    const showBar = isActive || (isPartial && item.percent > 0);
    const iconName = isSaved ? "check_circle" : (isActive ? "pause" : (isPartial ? "play_arrow" : "download"));
    const btnTitle = isSaved ? "Saved" : (isActive ? (isPausing ? "Pausing..." : "Pause") : (isPartial ? "Resume" : "Download"));

    const card = document.createElement("div");
    card.className = "track-card" + (isSel ? " selected" : "");
    card.dataset.trackId = item.id;
    card.innerHTML = `
      <img src="${item.image_url}" alt="" loading="lazy" decoding="async">
      <div class="track-info">
        <div class="track-title">${escapeHtml(item.title)}</div>
        <div class="track-artist q-status">${escapeHtml(item.artist)} • ${escapeHtml(item.status || "Ready")}</div>
        ${showBar ? `<div class="card-mini-progress"><div class="card-mini-fill" style="transform:scaleX(${(item.percent || 0) / 100})"></div></div>` : ""}
      </div>
      <div class="card-actions">
        ${selectionMode
          ? `<span class="material-icons sel-check">${isSel ? "check_box" : "check_box_outline_blank"}</span>`
          : `<button class="m3-icon-btn dl-btn" title="${btnTitle}" ${isSaved || isPausing ? "disabled" : ""}>
               <span class="material-icons">${iconName}</span>
             </button>
             <button class="m3-icon-btn more-btn" title="More options"><span class="material-icons">more_vert</span></button>`}
      </div>
    `;

    const dlBtn = card.querySelector(".dl-btn");
    if (dlBtn && !isSaved) {
      dlBtn.addEventListener("click", e => {
        e.stopPropagation();
        if (activeDownloadIds.has(item.id)) {
          if (pausingIds.has(item.id)) return;
          pausingIds.add(item.id);
          item.status = "Pausing...";
          renderQueue();
          if (invoke) invoke("pause_item", { itemId: item.id });
          setStatus(`Pausing ${item.title}...`);
        } else {
          downloadSingle(item);
        }
      });
    }

    const moreBtn = card.querySelector(".more-btn");
    if (moreBtn) {
      moreBtn.addEventListener("click", e => {
        e.stopPropagation();
        const r = moreBtn.getBoundingClientRect();
        openCtxMenuAt(r.left - 120, r.bottom + 4, idx);
      });
    }

    card.addEventListener("contextmenu", e => {
      e.preventDefault();
      openCtxMenuAt(e.clientX, e.clientY, idx);
    });

    let pressTimer = null;
    card.addEventListener("touchstart", () => {
      pressTimer = setTimeout(() => setSelectionMode(true, idx), 480);
    }, { passive: true });
    card.addEventListener("touchend", () => clearTimeout(pressTimer));
    card.addEventListener("touchmove", () => clearTimeout(pressTimer));

    card.addEventListener("click", () => {
      if (selectionMode) {
        if (selectedSet.has(idx)) selectedSet.delete(idx);
        else selectedSet.add(idx);
        updateSelectionBar();
        renderQueue();
        return;
      }
      applyCoverAccent(item.image_url);
      if (item.track_type === "album" || item.track_type === "playlist") openAlbumDialog(item); });

    if (item.track_type === "album" || item.track_type === "playlist") albumBox.appendChild(card);
    else trackBox.appendChild(card);
  });
}

let activeDownloadItem = null;
const activeDownloadIds = new Set();
const pausingIds = new Set();
async function downloadSingle(item) {
  if (!invoke || activeDownloadIds.has(item.id) || pausingIds.has(item.id)) return;
  activeDownloadIds.add(item.id);
  activeDownloadItem = item;
  applyCoverAccent(item.image_url);
  const arl = (currentArl || DEFAULT_ARL).trim();
  const isResume = item.percent > 0 && item.percent < 100;
  item.status = isResume ? `Resuming (${item.percent}%)...` : "Connecting...";
  renderQueue();
  setStatus(item.status);
  setProgress(item.percent || 0, !isResume);
  try {
    if (item.track_type === "playlist") {
      const count = await invoke("download_playlist", {
        playlistId: item.id,
        subfolder: `${item.title} - ${item.artist}`,
        arl
      });
      item.status = `Saved (${count} tracks)`;
    } else if (item.track_type === "album") {
      const count = await invoke("download_album", {
        albumId: item.id,
        subfolder: `${item.title} - ${item.artist}`,
        arl
      });
      item.status = `Saved (${count} tracks)`;
    } else {
      await invoke("download_track", { trackId: item.id, arl });
      item.status = "Saved";
    }
    item.percent = 100;
    setProgress(100, false);
    setStatus(`Saved: ${item.title}`);
  } catch (err) {
    const msg = String(err);
    if (msg.startsWith("Paused")) {
      item.status = msg;
      setStatus(`${item.title} — ${msg}`);
    } else {
      item.status = `Error: ${msg}`;
      setProgress(0, false);
      setStatus(`Error: ${msg}`);
    }
  } finally {
    activeDownloadIds.delete(item.id);
    pausingIds.delete(item.id);
    if (activeDownloadItem && activeDownloadItem.id === item.id) activeDownloadItem = null;
    saveQueue();
    renderQueue();
  }
}

document.getElementById("startAllBtn").addEventListener("click", async () => {
  for (const item of [...queue]) {
    if (!String(item.status).startsWith("Saved")) await downloadSingle(item);
  }
});
document.getElementById("pauseBtn").addEventListener("click", () => {
  if (invoke) invoke("pause_download");
  setProgress(0, false); setStatus("Paused");
});
document.getElementById("clearDoneBtn").addEventListener("click", () => {
  queue = queue.filter(i => !String(i.status).startsWith("Saved"));
  saveQueue(); renderQueue();
});

// Live Progress Listener (Updates bottom bar + active queue card!)
if (listen) {
  listen("download-progress", event => {
    const { item_id, percent, status, indeterminate } = event.payload;
    const id = item_id || (activeDownloadItem && activeDownloadItem.id);
    const target = queue.find(q => q.id === id) || activeDownloadItem;
    if (activeDownloadItem && target && activeDownloadItem.id !== target.id && !activeDownloadIds.has(target.id)) return;
    setProgress(percent, indeterminate);
    setStatus(indeterminate ? status : `${status} (${percent}%)`);
    if (target) {
      if (!indeterminate && (percent >= (target.percent || 0) || String(status).startsWith("Saved"))) {
        target.percent = percent;
      }
      target.status = status;
      const card = document.querySelector(`.track-card[data-track-id="${target.id}"]`);
      if (card) {
        const el = card.querySelector(".q-status");
        if (el) el.innerText = `${target.artist} • ${target.status}`;
        const fill = card.querySelector(".card-mini-fill");
        if (fill && !indeterminate) fill.style.transform = `scaleX(${(target.percent || 0) / 100})`;
      }
    }
  });
}
// Desktop folder buttons
if (!isAndroid) {
  document.getElementById("openFolderBtn")?.addEventListener("click", () => invoke && invoke("open_storage_folder"));
  document.getElementById("drawerFolderBtn")?.addEventListener("click", () => invoke && invoke("open_storage_folder"));
  const storagePathLabel = document.getElementById("storagePathLabel");
  document.getElementById("chooseFolderBtn")?.addEventListener("click", async () => {
    if (!invoke) return;
    try {
      const picked = await invoke("pick_storage_folder");
      if (picked && storagePathLabel) storagePathLabel.innerText = picked;
      setStatus("Storage folder updated.");
    } catch (err) {
      if (String(err) !== "Cancelled") setStatus(String(err));
    }
  });
  if (invoke && storagePathLabel) {
    invoke("get_storage_dir").then(p => { if (p) storagePathLabel.innerText = p; }).catch(() => {});
  }
}

// Left Side Settings Drawer
const settingsDrawer = document.getElementById("settingsDrawer");
const drawerBackdrop = document.getElementById("drawerBackdrop");
const arlInput = document.getElementById("arlInput");
const themeToggle = document.getElementById("themeToggle");
const accentToggle = document.getElementById("accentToggle");

function openDrawer() {
  arlInput.value = currentArl; themeToggle.checked = darkMode; accentToggle.checked = followCover;
  settingsDrawer.classList.add("open"); drawerBackdrop.classList.add("open");
  settingsDrawer.setAttribute("aria-hidden", "false");
}
function closeDrawer() {
  settingsDrawer.classList.remove("open"); drawerBackdrop.classList.remove("open");
  settingsDrawer.setAttribute("aria-hidden", "true");
}

document.getElementById("menuBtn").addEventListener("click", openDrawer);
document.getElementById("closeSettingsBtn").addEventListener("click", closeDrawer);
drawerBackdrop.addEventListener("click", closeDrawer);
document.addEventListener("keydown", e => { if (e.key === "Escape") { closeDrawer(); setSelectionMode(false); } });

const arlGuideToggle = document.getElementById("arlGuideToggle");
const arlGuideContent = document.getElementById("arlGuideContent");
arlGuideToggle.addEventListener("click", () => {
  arlGuideToggle.classList.toggle("open");
  arlGuideContent.classList.toggle("open");
});

document.getElementById("saveArlBtn").addEventListener("click", () => {
  currentArl = arlInput.value.trim() || DEFAULT_ARL;
  localStorage.setItem("umi_arl", currentArl);
  setStatus("ARL saved."); closeDrawer();
});
document.getElementById("resetArlBtn").addEventListener("click", () => {
  currentArl = DEFAULT_ARL; arlInput.value = DEFAULT_ARL;
  localStorage.setItem("umi_arl", DEFAULT_ARL);
  setStatus("Default ARL restored.");
});
themeToggle.addEventListener("change", () => {
  darkMode = themeToggle.checked; localStorage.setItem("umi_dark", darkMode ? "1" : "0");
  applyTheme();
});
accentToggle.addEventListener("change", () => {
  followCover = accentToggle.checked; localStorage.setItem("umi_cover_accent", followCover ? "1" : "0");
});
const bugDialog = document.getElementById("bugDialog");
document.getElementById("reportBugBtn")?.addEventListener("click", () => {
  closeDrawer();
  bugDialog?.showModal();
});
document.getElementById("closeBugBtn")?.addEventListener("click", () => bugDialog?.close());
document.getElementById("copyBugBtn")?.addEventListener("click", async () => {
  const txt = (document.getElementById("bugText")?.value || "").trim();
  const report = `App: Umi Muream\nPlatform: ${isAndroid ? "Android" : "Desktop"}\nIssue:\n${txt || "(describe bug)"}`;
  try {
    await navigator.clipboard.writeText(report);
    setStatus("Bug report copied! Paste it on GitHub Issues.");
  } catch (_) {
    setStatus("Select and copy the text manually.");
  }
});
document.getElementById("openGitHubIssuesBtn")?.addEventListener("click", () => {
  const url = "https://github.com/real-Phraser/Umi-Muream/issues/new";
  if (invoke && !isAndroid) invoke("open_external_url", { url });
  else window.open(url, "_blank");
});

function renderSeedSwatches() {
  const row = document.getElementById("seedSwatches");
  row.innerHTML = "";
  SEED_COLORS.forEach(hex => {
    const dot = document.createElement("button");
    const isSel = activeSeed.toLowerCase() === hex.toLowerCase();
    dot.className = "seed-dot" + (isSel ? " selected" : "");
    dot.style.background = hex;
    const { l } = hexToHsl(hex);
    dot.style.color = l > 65 ? "#111" : "#FFF";
    dot.innerHTML = isSel ? `<span class="material-icons">check</span>` : "";
    dot.addEventListener("click", () => {
      activeSeed = hex; localStorage.setItem("umi_seed", hex); applyTheme();
    });
    row.appendChild(dot);
  });
}

function escapeHtml(s) {
  return String(s || "").replace(/[&<>"']/g, c => ({ "&":"&amp;", "<":"&lt;", ">":"&gt;", '"':"&quot;", "'":"&#39;" }[c]));
}

applyTheme();
renderQueue();

// === Link Tab (Deezer & Spotify track / album links) ===
const linkInput = document.getElementById("linkInput");
const fetchLinkBtn = document.getElementById("fetchLinkBtn");
const pasteLinkBtn = document.getElementById("pasteLinkBtn");
const linkResultsList = document.getElementById("linkResultsList");

async function fetchFromLink() {
  if (!linkInput || !invoke) return;
  const url = linkInput.value.trim();
  if (!url) return;
  setStatus("Reading link...");
  linkResultsList.innerHTML = "";
  try {
    const items = await invoke("resolve_music_link", { url });
    const frag = document.createDocumentFragment();
    items.forEach(item => {
      const card = document.createElement("div");
      card.className = "track-card";
      card.innerHTML = `
        <img src="${item.image_url}" alt="" loading="lazy">
        <div class="track-info">
          <div class="track-title">${escapeHtml(item.title)}</div>
          <div class="track-artist">${escapeHtml(item.artist)}</div>
        </div>
        <div class="card-actions"><span class="material-icons">${item.track_type === "album" ? "album" : "add"}</span></div>
      `;
      card.addEventListener("click", () => {
        applyCoverAccent(item.image_url);
        if (item.track_type === "album" || item.track_type === "playlist") openAlbumDialog(item); else addToQueue(item);
      });
      frag.appendChild(card);
    });
    linkResultsList.appendChild(frag);
    setStatus(`Found ${items.length} match(es). Tap to add or open.`);
  } catch (err) {
    setStatus(`Link error: ${err}`);
  }
}

fetchLinkBtn?.addEventListener("click", fetchFromLink);
linkInput?.addEventListener("keydown", e => { if (e.key === "Enter") fetchFromLink(); });
pasteLinkBtn?.addEventListener("click", async () => {
  if (!linkInput) return;
  linkInput.focus();
  linkInput.select();
  try {
    const text = await navigator.clipboard.readText();
    if (text && text.trim()) {
      linkInput.value = text.trim();
      fetchFromLink();
      return;
    }
  } catch (_) {}
  setStatus("Tap Paste on your keyboard.");
});

// Download only the selected items in Queue
document.getElementById("downloadSelectedBtn")?.addEventListener("click", async () => {
  const targets = queue.filter((_, i) => selectedSet.has(i) && !String(queue[i].status).startsWith("Saved"));
  setSelectionMode(false);
  if (!targets.length) {
    setStatus("No pending items selected.");
    return;
  }
  for (const item of targets) {
    await downloadSingle(item);
  }
});

document.getElementById("aboutLinkBtn")?.addEventListener("click", e => {
  e.preventDefault();
  const url = "https://github.com/real-Phraser/Umi-Muream"; if (invoke && !isAndroid) invoke("open_external_url", { url }); else window.open(url, "_blank");
});

// In-App Folder Picker for Android
(function() {
  if (!isAndroid) return;
  const pathLbl = document.getElementById("storagePathLabel");
  const chooseBtn = document.getElementById("chooseFolderBtn");
  const dlg = document.getElementById("folderDialog");
  const listEl = document.getElementById("folderList");
  const curPathEl = document.getElementById("folderCurrentPath");
  if (!chooseBtn || !dlg) return;

  let browsingPath = "/storage/emulated/0/Music";
  if (invoke && pathLbl) {
    invoke("get_storage_dir").then(p => { if (p) { pathLbl.innerText = p; browsingPath = p; } }).catch(() => {});
  }

  async function loadDir(p) {
    try {
      const res = await invoke("list_directories", { path: p });
      browsingPath = res.current;
      curPathEl.innerText = res.current;
      const frag = document.createDocumentFragment();
      res.folders.forEach(name => {
        const row = document.createElement("div");
        row.className = "track-card";
        row.innerHTML = `<span class="material-icons" style="color:var(--primary);">folder</span><div class="track-info"><div class="track-title">${escapeHtml(name)}</div></div>`;
        row.addEventListener("click", () => loadDir(res.current.replace(/\/$/, "") + "/" + name));
        frag.appendChild(row);
      });
      listEl.innerHTML = "";
      listEl.appendChild(frag);
      document.getElementById("folderUpBtn").onclick = () => { if (res.parent) loadDir(res.parent); };
    } catch (err) {
      listEl.innerHTML = `<p class="group-desc" style="color:var(--error);padding:8px;">${escapeHtml(String(err))}<br>Allow "All files access" in Android Settings.</p>`;
    }
  }

  chooseBtn.addEventListener("click", () => { dlg.showModal(); loadDir(browsingPath); });
  document.getElementById("closeFolderDlgBtn")?.addEventListener("click", () => dlg.close());
  document.getElementById("folderNewBtn")?.addEventListener("click", async () => {
    const name = prompt("New folder name:", "UmiMuream");
    if (!name || !name.trim()) return;
    try { loadDir(await invoke("create_folder", { parent: browsingPath, name: name.trim() })); }
    catch (err) { setStatus(`Error: ${err}`); }
  });
  document.getElementById("folderSelectBtn")?.addEventListener("click", async () => {
    try {
      const saved = await invoke("set_storage_dir_cmd", { path: browsingPath });
      if (pathLbl) pathLbl.innerText = saved;
      setStatus("Storage folder updated.");
      dlg.close();
    } catch (err) { setStatus(`Error: ${err}`); }
  });
})();

// === Home Page (Hero width matching, Vertical Slide Indicator & Daily Mixes) ===
function switchTab(tabName) {
  document.querySelectorAll(".nav-tab").forEach(t => t.classList.toggle("active", t.dataset.tab === tabName));
  document.querySelectorAll(".view").forEach(v => v.classList.toggle("active", v.id === tabName + "View"));
}

function matchSubtitleWidth() {
  const brand = document.getElementById("heroBrand");
  const sub = document.getElementById("heroSubtitle");
  if (!brand || !sub) return;
  const targetW = brand.getBoundingClientRect().width;
  if (targetW < 40) return;
  sub.style.letterSpacing = "0px";
  sub.style.fontSize = "16px";
  const ratio = targetW / sub.getBoundingClientRect().width;
  const nextSize = Math.max(10, Math.min(28, 16 * ratio));
  sub.style.fontSize = nextSize + "px";
  const diff = targetW - sub.getBoundingClientRect().width;
  const chars = Math.max(1, sub.innerText.length - 1);
  if (diff > 0) sub.style.letterSpacing = (diff / chars).toFixed(2) + "px";
}

const homeSlides = document.getElementById("homeSlides");
const indDots = document.querySelectorAll(".ind-dot");

function updateSlideIndicator() {
  if (!homeSlides) return;
  const idx = homeSlides.scrollTop > homeSlides.clientHeight * 0.45 ? 1 : 0;
  indDots.forEach((d, i) => d.classList.toggle("active", i === idx));
}

homeSlides?.addEventListener("scroll", updateSlideIndicator, { passive: true });
indDots.forEach(dot => {
  dot.addEventListener("click", () => {
    const idx = Number(dot.dataset.slide || 0);
    homeSlides?.scrollTo({ top: idx * homeSlides.clientHeight, behavior: "smooth" });
  });
});
document.getElementById("homeScrollDownBtn")?.addEventListener("click", () => {
  homeSlides?.scrollTo({ top: homeSlides.clientHeight, behavior: "smooth" });
});
document.getElementById("goSearchLink")?.addEventListener("click", () => switchTab("search"));
document.getElementById("goPasteLink")?.addEventListener("click", () => switchTab("link"));

window.addEventListener("resize", matchSubtitleWidth);
if (document.fonts && document.fonts.ready) document.fonts.ready.then(matchSubtitleWidth);
setTimeout(matchSubtitleWidth, 80);

function renderMixShelf(elId, items) {
  const el = document.getElementById(elId);
  if (!el) return;
  el.innerHTML = "";
  const frag = document.createDocumentFragment();
  items.forEach(item => {
    const card = document.createElement("div");
    card.className = "mix-card";
    card.innerHTML = `
      <img src="${item.image_url}" alt="" loading="lazy" decoding="async">
      <div class="mix-card-title">${escapeHtml(item.title)}</div>
      <div class="mix-card-sub">${escapeHtml(item.artist)}</div>
    `;
    card.addEventListener("click", () => openAlbumDialog(item));
    frag.appendChild(card);
  });
  el.appendChild(frag);
}

const FALLBACK_ARTISTS = [
  { id: "artist:288166", title: "Taylor Swift Mix", artist: "Taylor Swift", image_url: "https://e-cdns-images.dzcdn.net/images/artist/194eb84e4f8d9b89694e214d0ad4b7be/250x250-000000-80-0-0.jpg", track_type: "playlist" },
  { id: "artist:140685", title: "Drake Mix", artist: "Drake", image_url: "https://e-cdns-images.dzcdn.net/images/artist/5d2ae4a100f91b489efd1e227361a9e5/250x250-000000-80-0-0.jpg", track_type: "playlist" },
  { id: "artist:13", title: "Eminem Mix", artist: "Eminem", image_url: "https://e-cdns-images.dzcdn.net/images/artist/1f11e9a7e657c2b5ec1e21b0dc372f87/250x250-000000-80-0-0.jpg", track_type: "playlist" },
  { id: "artist:9635624", title: "The Weeknd Mix", artist: "The Weeknd", image_url: "https://e-cdns-images.dzcdn.net/images/artist/6e5f3f038f28f09dfd306b9b23b1298c/250x250-000000-80-0-0.jpg", track_type: "playlist" },
  { id: "artist:8706544", title: "Billie Eilish Mix", artist: "Billie Eilish", image_url: "https://e-cdns-images.dzcdn.net/images/artist/e0892095f9e9d6d3968fa3d6668ce0e2/250x250-000000-80-0-0.jpg", track_type: "playlist" },
  { id: "artist:384236", title: "Bruno Mars Mix", artist: "Bruno Mars", image_url: "https://e-cdns-images.dzcdn.net/images/artist/d1f93931215b22b6ae0bf5ec28e4695b/250x250-000000-80-0-0.jpg", track_type: "playlist" }
];
const FALLBACK_GENRES = [
  { id: "3155776842", title: "Pop Mix", artist: "Top Hits", image_url: "https://e-cdns-images.dzcdn.net/images/playlist/7d9e4a8b7c6d5e4f3a2b1c0d9e8f7a6b/250x250-000000-80-0-0.jpg", track_type: "playlist" },
  { id: "1313621735", title: "Hip-Hop Mix", artist: "Urban Beats", image_url: "https://e-cdns-images.dzcdn.net/images/playlist/4a5b6c7d8e9f0a1b2c3d4e5f6a7b8c9d/250x250-000000-80-0-0.jpg", track_type: "playlist" },
  { id: "11161893", title: "Rock Mix", artist: "Guitar Anthems", image_url: "https://e-cdns-images.dzcdn.net/images/playlist/1a2b3c4d5e6f7a8b9c0d1e2f3a4b5c6d/250x250-000000-80-0-0.jpg", track_type: "playlist" },
  { id: "1963205762", title: "R&B Mix", artist: "Smooth R&B", image_url: "https://e-cdns-images.dzcdn.net/images/playlist/9f8e7d6c5b4a3f2e1d0c9b8a7f6e5d4c/250x250-000000-80-0-0.jpg", track_type: "playlist" },
  { id: "11161903", title: "Electronic Mix", artist: "Club Dance", image_url: "https://e-cdns-images.dzcdn.net/images/playlist/5c6d7e8f9a0b1c2d3e4f5a6b7c8d9e0f/250x250-000000-80-0-0.jpg", track_type: "playlist" },
  { id: "11161913", title: "Jazz Mix", artist: "Classic Jazz", image_url: "https://e-cdns-images.dzcdn.net/images/playlist/3d4e5f6a7b8c9d0e1f2a3b4c5d6e7f8a/250x250-000000-80-0-0.jpg", track_type: "playlist" }
];

async function loadDailyMixes() {
  const today = new Date().toISOString().slice(0, 10);
  const cacheKey = "umi_mixes_us_v3_" + today;
  let renderedFromCache = false;
  try {
    const raw = localStorage.getItem(cacheKey);
    if (raw) {
      const data = JSON.parse(raw);
      if (Array.isArray(data.artist_mixes) && data.artist_mixes.length &&
          Array.isArray(data.genre_mixes) && data.genre_mixes.length) {
        renderMixShelf("artistMixShelf", data.artist_mixes);
        renderMixShelf("genreMixShelf", data.genre_mixes);
        renderedFromCache = true;
      }
    }
  } catch (_) {}

  if (!renderedFromCache) {
    renderMixShelf("artistMixShelf", FALLBACK_ARTISTS);
    renderMixShelf("genreMixShelf", FALLBACK_GENRES);
  }
  if (!invoke || renderedFromCache) return;

  try {
    const data = await invoke("get_home_mixes", { dateSeed: today });
    const hasArt = Array.isArray(data.artist_mixes) && data.artist_mixes.length > 0;
    const hasGen = Array.isArray(data.genre_mixes) && data.genre_mixes.length > 0;
    if (hasArt) renderMixShelf("artistMixShelf", data.artist_mixes);
    if (hasGen) renderMixShelf("genreMixShelf", data.genre_mixes);
    if (hasArt && hasGen) localStorage.setItem(cacheKey, JSON.stringify(data));
  } catch (_) {}
}
loadDailyMixes();
