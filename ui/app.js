const DEFAULT_ARL = "10510fa2c46cd5eb698031bfdffad03d05cb5fde487b7f68ca7338267766913b59d203da23168059835bad6c73d663da231b558ef2bd646eff16c41c74616452fed541753e4eb2f8b88824c3ed8d4c484d9babf706faca5cdcbbdb967d34ac26";
const SEED_COLORS = ["#00A8BF", "#0B57D0", "#6750A4", "#146C2E", "#B86200", "#C62828", "#AD1457", "#00695C"];

const statusText = document.getElementById("statusText");
const percentText = document.getElementById("percentText");
const progressBar = document.getElementById("progressBar");
const queueBadge = document.getElementById("queueBadge");

const tauriApi = window.__TAURI__;
const invoke = tauriApi && tauriApi.core ? tauriApi.core.invoke : null;
const listen = tauriApi && tauriApi.event ? tauriApi.event.listen : null;

let currentType = "track";
let currentArl = localStorage.getItem("umi_arl") || DEFAULT_ARL;
let darkMode = localStorage.getItem("umi_dark") !== "0";
let followCover = localStorage.getItem("umi_cover_accent") !== "0";
let activeSeed = localStorage.getItem("umi_seed") || "#00A8BF";
let queue = JSON.parse(localStorage.getItem("umi_queue") || "[]");

if (!localStorage.getItem("umi_arl")) localStorage.setItem("umi_arl", DEFAULT_ARL);

// ---- Full Material 3 Palette Generator (Fixes color bug completely!) ----
function hexToHsl(hex) {
  let clean = String(hex || "#00A8BF").replace("#", "");
  if (clean.length !== 6) clean = "00A8BF";
  const r = parseInt(clean.slice(0, 2), 16) / 255;
  const g = parseInt(clean.slice(2, 4), 16) / 255;
  const b = parseInt(clean.slice(4, 6), 16) / 255;
  const max = Math.max(r, g, b), min = Math.min(r, g, b);
  let h = 0, s = 0;
  const l = (max + min) / 2;
  if (max !== min) {
    const d = max - min;
    s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
    if (max === r) h = ((g - b) / d + (g < b ? 6 : 0)) / 6;
    else if (max === g) h = ((b - r) / d + 2) / 6;
    else h = ((r - g) / d + 4) / 6;
  }
  return { h: Math.round(h * 360), s: Math.round(s * 100), l: Math.round(l * 100) };
}

function hsl(h, s, l, a = 1) {
  const hue = ((h % 360) + 360) % 360;
  const sat = Math.max(0, Math.min(100, s));
  const lig = Math.max(0, Math.min(100, l));
  return a < 1 ? `hsla(${hue}, ${sat}%, ${lig}%, ${a})` : `hsl(${hue}, ${sat}%, ${lig}%)`;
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
    b.style.setProperty("--surface-low",          hsl(h, nSat, 11, 0.72));
    b.style.setProperty("--surface",              hsl(h, nSat, 14, 0.76));
    b.style.setProperty("--surface-high",         hsl(h, nSat, 20, 0.84));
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
    b.style.setProperty("--surface-low",          "rgba(255, 255, 255, 0.62)");
    b.style.setProperty("--surface",              "rgba(255, 255, 255, 0.74)");
    b.style.setProperty("--surface-high",         hsl(h, nSat + 10, 91, 0.86));
    b.style.setProperty("--text",                 hsl(h, nSat + 8, 12));
    b.style.setProperty("--muted",                hsl(h, nSat + 4, 38));
    b.style.setProperty("--outline",              hsl(h, nSat + 12, 20, 0.13));
    b.style.setProperty("--blob-1",               hsl(h, pSat, 62, 0.30));
    b.style.setProperty("--blob-2",               hsl(h + 40, pSat - 10, 68, 0.28));
    b.style.setProperty("--blob-3",               hsl(h - 35, pSat - 12, 74, 0.24));
  }
  renderSeedSwatches();
}

function applyCoverAccent(imgUrl) {
  if (!followCover || !imgUrl) return;
  try {
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.onload = () => {
      try {
        const c = document.createElement("canvas");
        c.width = 24; c.height = 24;
        const ctx = c.getContext("2d");
        ctx.drawImage(img, 0, 0, 24, 24);
        const data = ctx.getImageData(0, 0, 24, 24).data;
        let bestScore = -1, bestHex = null;
        for (let i = 0; i < data.length; i += 4) {
          const r = data[i], g = data[i + 1], b = data[i + 2], a = data[i + 3];
          if (a < 200) continue;
          const hex = "#" + [r, g, b].map(v => v.toString(16).padStart(2, "0")).join("");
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
function setProgress(pct) {
  const v = Math.max(0, Math.min(100, Math.round(pct)));
  progressBar.style.width = `${v}%`;
  percentText.innerText = `${v}%`;
}

// Navigation Tabs
document.querySelectorAll(".nav-tab").forEach(tab => {
  tab.addEventListener("click", () => {
    document.querySelectorAll(".nav-tab").forEach(t => t.classList.remove("active"));
    document.querySelectorAll(".view").forEach(v => v.classList.remove("active"));
    tab.classList.add("active");
    document.getElementById(`${tab.dataset.tab}View`).classList.add("active");
  });
});

// Track / Album Filter Chips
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
  if (!query) return;
  if (!invoke) { setStatus("Tauri bridge unavailable."); return; }

  setStatus(`Searching ${currentType}s...`);
  const list = document.getElementById("resultsList");
  list.innerHTML = "";
  try {
    const results = await invoke("search_deezer", { query, searchType: currentType });
    renderResults(results);
    setStatus(`Found ${results.length} results`);
  } catch (err) {
    setStatus(`Search error: ${err}`);
  }
}

function renderResults(items) {
  const list = document.getElementById("resultsList");
  list.innerHTML = "";
  items.forEach((item, idx) => {
    const card = document.createElement("div");
    card.className = "track-card";
    card.style.animationDelay = `${Math.min(idx * 25, 220)}ms`;
    card.innerHTML = `
      <img src="${item.image_url}" alt="">
      <div class="track-info">
        <div class="track-title">${escapeHtml(item.title)}</div>
        <div class="track-artist">${escapeHtml(item.artist)}</div>
      </div>
      <div class="card-actions">
        <span class="material-icons">${item.track_type === "album" ? "album" : "add"}</span>
      </div>
    `;
    card.addEventListener("click", () => {
      applyCoverAccent(item.image_url);
      if (item.track_type === "album") openAlbumDialog(item);
      else addToQueue(item);
    });
    list.appendChild(card);
  });
}

// Album Track Picker Dialog
const albumDialog = document.getElementById("albumDialog");
document.getElementById("closeAlbumBtn").addEventListener("click", () => albumDialog.close());

async function openAlbumDialog(album) {
  applyCoverAccent(album.image_url);
  document.getElementById("albumDialogTitle").innerText = `${album.artist} - ${album.title}`;
  const container = document.getElementById("albumTracksList");
  container.innerHTML = `<div class="track-artist" style="padding:10px;">Loading tracks...</div>`;
  albumDialog.showModal();

  document.getElementById("addFullAlbumBtn").onclick = () => {
    addToQueue(album);
    albumDialog.close();
  };

  try {
    const tracks = await invoke("get_album_tracks", { albumId: album.id, coverUrl: album.image_url });
    container.innerHTML = "";
    tracks.forEach((t, i) => {
      const row = document.createElement("div");
      row.className = "track-card";
      row.style.animationDelay = `${Math.min(i * 18, 180)}ms`;
      row.innerHTML = `
        <span class="track-artist" style="width:22px;">${i + 1}.</span>
        <div class="track-info">
          <div class="track-title">${escapeHtml(t.title)}</div>
          <div class="track-artist">${escapeHtml(t.artist || album.artist)}</div>
        </div>
        <span class="material-icons" style="color:var(--primary);">add</span>
      `;
      row.addEventListener("click", () => addToQueue(t));
      container.appendChild(row);
    });
  } catch (err) {
    container.innerHTML = `<div class="track-artist" style="padding:10px;color:var(--error);">Error: ${err}</div>`;
  }
}

// Queue Management
function saveQueue() { localStorage.setItem("umi_queue", JSON.stringify(queue)); }

function addToQueue(item) {
  queue.push({ ...item, status: "Paused (Ready)" });
  saveQueue();
  renderQueue();
  setStatus(`Added to Queue: ${item.title}`);
}

function renderQueue() {
  const albumBox = document.getElementById("albumQueue");
  const trackBox = document.getElementById("trackQueue");
  albumBox.innerHTML = "";
  trackBox.innerHTML = "";

  const pendingCount = queue.filter(i => !String(i.status).startsWith("Saved")).length;
  queueBadge.style.display = pendingCount > 0 ? "inline-block" : "none";
  queueBadge.innerText = String(pendingCount);

  queue.forEach((item, idx) => {
    const card = document.createElement("div");
    card.className = "track-card";
    card.innerHTML = `
      <img src="${item.image_url}" alt="">
      <div class="track-info">
        <div class="track-title">${escapeHtml(item.title)}</div>
        <div class="track-artist">${escapeHtml(item.artist)} • ${escapeHtml(item.status || "Ready")}</div>
      </div>
      <div class="card-actions">
        <button class="m3-icon-btn delete-btn" title="Remove">
          <span class="material-icons">delete</span>
        </button>
      </div>
    `;
    card.querySelector(".delete-btn").addEventListener("click", e => {
      e.stopPropagation();
      queue.splice(idx, 1);
      saveQueue();
      renderQueue();
    });
    card.addEventListener("click", () => {
      applyCoverAccent(item.image_url);
      if (item.track_type === "album") openAlbumDialog(item);
      else downloadSingle(item);
    });

    if (item.track_type === "album") albumBox.appendChild(card);
    else trackBox.appendChild(card);
  });
}

async function downloadSingle(item) {
  if (!invoke) return;
  applyCoverAccent(item.image_url);
  const arl = (currentArl || DEFAULT_ARL).trim();
  item.status = "Downloading...";
  renderQueue();
  setStatus(`Downloading: ${item.title}`);
  setProgress(0);
  try {
    if (item.track_type === "album") {
      const tracks = await invoke("get_album_tracks", { albumId: item.id, coverUrl: item.image_url });
      for (let i = 0; i < tracks.length; i++) {
        item.status = `Album ${i + 1}/${tracks.length}`;
        renderQueue();
        await invoke("download_track", { trackId: tracks[i].id, arl });
      }
      item.status = `Saved (${tracks.length} tracks)`;
    } else {
      await invoke("download_track", { trackId: item.id, arl });
      item.status = "Saved";
    }
    setProgress(100);
    setStatus(`Saved: ${item.title}`);
  } catch (err) {
    item.status = `Error: ${err}`;
    setStatus(`Error: ${err}`);
  }
  saveQueue();
  renderQueue();
}

document.getElementById("startAllBtn").addEventListener("click", async () => {
  for (const item of queue) {
    if (!String(item.status).startsWith("Saved")) await downloadSingle(item);
  }
});
document.getElementById("pauseBtn").addEventListener("click", () => {
  if (invoke) invoke("pause_download");
  setStatus("Paused");
});
document.getElementById("clearDoneBtn").addEventListener("click", () => {
  queue = queue.filter(i => !String(i.status).startsWith("Saved"));
  saveQueue();
  renderQueue();
});
document.getElementById("openFolderBtn").addEventListener("click", () => {
  if (invoke) invoke("open_storage_folder");
});
document.getElementById("drawerFolderBtn").addEventListener("click", () => {
  if (invoke) invoke("open_storage_folder");
});

if (listen) {
  listen("download-progress", event => {
    const { percent, status } = event.payload;
    setProgress(percent);
    setStatus(`${status} (${percent}%)`);
  });
}

// Left Side Settings Drawer
const settingsDrawer = document.getElementById("settingsDrawer");
const drawerBackdrop = document.getElementById("drawerBackdrop");
const arlInput = document.getElementById("arlInput");
const themeToggle = document.getElementById("themeToggle");
const accentToggle = document.getElementById("accentToggle");

function openDrawer() {
  arlInput.value = currentArl;
  themeToggle.checked = darkMode;
  accentToggle.checked = followCover;
  settingsDrawer.classList.add("open");
  drawerBackdrop.classList.add("open");
  settingsDrawer.setAttribute("aria-hidden", "false");
}
function closeDrawer() {
  settingsDrawer.classList.remove("open");
  drawerBackdrop.classList.remove("open");
  settingsDrawer.setAttribute("aria-hidden", "true");
}

document.getElementById("menuBtn").addEventListener("click", openDrawer);
document.getElementById("closeSettingsBtn").addEventListener("click", closeDrawer);
drawerBackdrop.addEventListener("click", closeDrawer);
document.addEventListener("keydown", e => { if (e.key === "Escape") closeDrawer(); });

// Expandable ARL Guide Accordion
const arlGuideToggle = document.getElementById("arlGuideToggle");
const arlGuideContent = document.getElementById("arlGuideContent");
arlGuideToggle.addEventListener("click", () => {
  arlGuideToggle.classList.toggle("open");
  arlGuideContent.classList.toggle("open");
});

document.getElementById("saveArlBtn").addEventListener("click", () => {
  currentArl = arlInput.value.trim() || DEFAULT_ARL;
  localStorage.setItem("umi_arl", currentArl);
  setStatus("ARL saved.");
  closeDrawer();
});
document.getElementById("resetArlBtn").addEventListener("click", () => {
  currentArl = DEFAULT_ARL;
  arlInput.value = DEFAULT_ARL;
  localStorage.setItem("umi_arl", DEFAULT_ARL);
  setStatus("Default ARL restored.");
});
themeToggle.addEventListener("change", () => {
  darkMode = themeToggle.checked;
  localStorage.setItem("umi_dark", darkMode ? "1" : "0");
  applyTheme();
});
accentToggle.addEventListener("change", () => {
  followCover = accentToggle.checked;
  localStorage.setItem("umi_cover_accent", followCover ? "1" : "0");
});
document.getElementById("reportBugBtn").addEventListener("click", () => {
  window.open("https://github.com/real-Phraser/Umi-Muream/issues", "_blank");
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
      activeSeed = hex;
      localStorage.setItem("umi_seed", hex);
      applyTheme();
    });
    row.appendChild(dot);
  });
}

function escapeHtml(s) {
  return String(s || "").replace(/[&<>"']/g, c => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
}

applyTheme();
renderQueue();

// Custom Storage Folder Picker
const storagePathLabel = document.getElementById("storagePathLabel");
const chooseFolderBtn = document.getElementById("chooseFolderBtn");

async function refreshStoragePath() {
  if (!invoke || !storagePathLabel) return;
  try {
    const p = await invoke("get_storage_dir");
    if (p) storagePathLabel.innerText = p;
  } catch (_) {}
}

if (chooseFolderBtn) {
  chooseFolderBtn.addEventListener("click", async () => {
    if (!invoke) return;
    try {
      const picked = await invoke("pick_storage_folder");
      if (picked && storagePathLabel) storagePathLabel.innerText = picked;
      setStatus("Storage folder updated.");
    } catch (err) {
      if (String(err) !== "Cancelled") setStatus(String(err));
    }
  });
}

refreshStoragePath();