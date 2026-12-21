const DEFAULT_ARL = "10510fa2c46cd5eb698031bfdffad03d05cb5fde487b7f68ca7338267766913b59d203da23168059835bad6c73d663da231b558ef2bd646eff16c41c74616452fed541753e4eb2f8b88824c3ed8d4c484d9babf706faca5cdcbbdb967d34ac26";
const SEED_COLORS = ["#00A8BF", "#0B57D0", "#6750A4", "#146C2E", "#8F4C00", "#B3261E", "#984061", "#005F8D"];

const statusText = document.getElementById("statusText");
const percentText = document.getElementById("percentText");
const progressBar = document.getElementById("progressBar");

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

function applyTheme() {
  document.body.classList.toggle("dark-theme", darkMode);
  document.documentElement.style.setProperty("--primary", activeSeed);
  renderSeedSwatches();
}

function setStatus(msg) { statusText.innerText = msg; }
function setProgress(pct) {
  const v = Math.max(0, Math.min(100, Math.round(pct)));
  progressBar.style.width = `${v}%`;
  percentText.innerText = `${v}%`;
}

// Navigation tabs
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
document.getElementById("searchInput").addEventListener("keydown", e => {
  if (e.key === "Enter") doSearch();
});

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
  items.forEach(item => {
    const card = document.createElement("div");
    card.className = "track-card";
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
      if (item.track_type === "album") openAlbumDialog(item);
      else downloadSingle(item);
    });

    if (item.track_type === "album") albumBox.appendChild(card);
    else trackBox.appendChild(card);
  });
}

async function downloadSingle(item) {
  if (!invoke) return;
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

if (listen) {
  listen("download-progress", event => {
    const { percent, status } = event.payload;
    setProgress(percent);
    setStatus(`${status} (${percent}%)`);
  });
}

// Sandwich Menu & Settings Dialog
const settingsDialog = document.getElementById("settingsDialog");
const arlInput = document.getElementById("arlInput");
const themeToggle = document.getElementById("themeToggle");
const accentToggle = document.getElementById("accentToggle");

document.getElementById("menuBtn").addEventListener("click", () => {
  arlInput.value = currentArl;
  themeToggle.checked = darkMode;
  accentToggle.checked = followCover;
  settingsDialog.showModal();
});
document.getElementById("closeSettingsBtn").addEventListener("click", () => settingsDialog.close());

document.getElementById("saveArlBtn").addEventListener("click", () => {
  currentArl = arlInput.value.trim() || DEFAULT_ARL;
  localStorage.setItem("umi_arl", currentArl);
  setStatus("ARL saved.");
  settingsDialog.close();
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
    dot.className = "seed-dot" + (activeSeed.toLowerCase() === hex.toLowerCase() ? " selected" : "");
    dot.style.background = hex;
    dot.innerHTML = activeSeed.toLowerCase() === hex.toLowerCase() ? `<span class="material-icons">check</span>` : "";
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