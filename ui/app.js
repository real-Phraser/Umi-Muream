const { invoke } = window.__TAURI__.core;
document.getElementById('searchSubmitBtn').addEventListener('click', async () => {
  const query = document.getElementById('searchInput').value.trim();
  if(!query) return;
  document.getElementById('statusText').innerText = 'Searching...';
  try {
    const results = await invoke('search_deezer', { query, searchType: 'track' });
    const list = document.getElementById('resultsList');
    list.innerHTML = '';
    results.forEach(item => {
      const card = document.createElement('div');
      card.style = "padding: 10px 14px; background: #18222C; border-radius: 12px; cursor: pointer;";
      card.innerText = `${item.title} - ${item.artist}`;
      list.appendChild(card);
    });
    document.getElementById('statusText').innerText = `Found ${results.length} results`;
  } catch(e) {
    document.getElementById('statusText').innerText = String(e);
  }
});
document.getElementById('openFolderBtn').addEventListener('click', () => invoke('open_storage_folder'));
