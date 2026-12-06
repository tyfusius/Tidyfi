/* global chrome */
'use strict';

const TOKEN_RE = /^[0-9a-f]{48}$/i;

const badgeEl = document.querySelector('#connection-badge');
const trackTitleEl = document.querySelector('#track-title');
const trackArtistEl = document.querySelector('#track-artist');
const playlistCountEl = document.querySelector('#playlist-count');
const refreshBtn = document.querySelector('#refresh-btn');
const formEl = document.querySelector('#pair-form');
const tokenInput = document.querySelector('#token');
const saveBtn = document.querySelector('#save-btn');
const unpairBtn = document.querySelector('#unpair-btn');
const statusEl = document.querySelector('#status-message');

function setStatusMessage(text, tone = '') {
  statusEl.textContent = text;
  statusEl.classList.remove('is-error', 'is-success');
  if (tone === 'error') statusEl.classList.add('is-error');
  if (tone === 'success') statusEl.classList.add('is-success');
}

function renderStatus(data) {
  const paired = Boolean(data?.paired);
  const status = data?.status || {};
  const connection = paired ? (status.connection || 'offline') : 'unpaired';
  const count = typeof data?.playlistCount === 'number'
    ? data.playlistCount
    : (typeof status.playlistCount === 'number' ? status.playlistCount : 0);

  badgeEl.className = 'badge';
  if (connection === 'connected') {
    badgeEl.classList.add('badge-connected');
    badgeEl.textContent = 'Connected';
  } else if (connection === 'auth-error') {
    badgeEl.classList.add('badge-auth-error');
    badgeEl.textContent = 'Invalid Code';
  } else if (connection === 'offline') {
    badgeEl.classList.add('badge-offline');
    badgeEl.textContent = 'Offline';
  } else {
    badgeEl.classList.add('badge-unpaired');
    badgeEl.textContent = 'Not Paired';
  }

  if (status.title) {
    const prefix = status.playing ? '\u25B6 ' : '\u23F8 ';
    trackTitleEl.textContent = `${prefix}${status.title}`;
    trackArtistEl.textContent = status.artist || 'TIDAL Web Player';
  } else if (status.tabId != null) {
    trackTitleEl.textContent = 'TIDAL tab connected';
    trackArtistEl.textContent = 'Start playback in TIDAL';
  } else {
    trackTitleEl.textContent = 'No active TIDAL tab';
    trackArtistEl.textContent = 'Open tidal.com in this browser to sync';
  }

  const label = count === 1 ? '1 playlist cached' : `${count} playlists cached`;
  playlistCountEl.textContent = label;
  unpairBtn.hidden = !paired;

  if (connection === 'auth-error') {
    setStatusMessage('Desktop overlay rejected pairing code. Copy a fresh code.', 'error');
  } else if (paired && !statusEl.textContent) {
    setStatusMessage(connection === 'connected' ? 'Paired and syncing with Tidyfi.' : 'Paired (waiting for Tidyfi desktop app).');
  }
}

async function loadStatus() {
  try {
    const response = await chrome.runtime.sendMessage({ type: 'get-status' });
    if (response?.ok) {
      renderStatus(response);
      return;
    }
  } catch {
    // Fallback to direct storage read if service worker is starting up.
  }
  const stored = await chrome.storage.local.get(['token', 'status', 'cachedPlaylists']);
  renderStatus({
    paired: Boolean(stored.token && TOKEN_RE.test(String(stored.token).trim())),
    status: stored.status || null,
    playlistCount: Array.isArray(stored.cachedPlaylists) ? stored.cachedPlaylists.length : 0,
  });
}

formEl.addEventListener('submit', async (event) => {
  event.preventDefault();
  const value = tokenInput.value.trim();
  if (!TOKEN_RE.test(value)) {
    setStatusMessage('Pairing code must be exactly 48 hexadecimal characters.', 'error');
    tokenInput.focus();
    return;
  }

  saveBtn.disabled = true;
  setStatusMessage('Saving pairing code...');
  try {
    const response = await chrome.runtime.sendMessage({ type: 'save-token', token: value });
    if (!response?.ok) {
      setStatusMessage(response?.error || 'Could not save pairing code.', 'error');
      return;
    }
    tokenInput.value = '';
    renderStatus(response);
    if (response.status?.connection === 'connected') {
      setStatusMessage('Paired and connected to Tidyfi.', 'success');
    } else if (response.status?.connection === 'auth-error') {
      setStatusMessage('Pairing code saved, but Tidyfi rejected it.', 'error');
    } else {
      setStatusMessage('Pairing code saved. Open Tidyfi desktop to connect.', 'success');
    }
  } catch (error) {
    setStatusMessage(error instanceof Error ? error.message : 'Failed to save pairing code.', 'error');
  } finally {
    saveBtn.disabled = false;
  }
});

unpairBtn.addEventListener('click', async () => {
  unpairBtn.disabled = true;
  try {
    const response = await chrome.runtime.sendMessage({ type: 'clear-token' });
    if (response?.ok) {
      renderStatus(response);
      setStatusMessage('Unpaired from Tidyfi.');
    }
  } catch (error) {
    setStatusMessage(error instanceof Error ? error.message : 'Failed to unpair.', 'error');
  } finally {
    unpairBtn.disabled = false;
  }
});

refreshBtn.addEventListener('click', async () => {
  refreshBtn.disabled = true;
  setStatusMessage('Scanning TIDAL playlists...');
  try {
    const response = await chrome.runtime.sendMessage({ type: 'refresh-playlists' });
    if (response?.ok) {
      await loadStatus();
      const count = response.playlistCount || 0;
      setStatusMessage(`Refreshed (${count} ${count === 1 ? 'playlist' : 'playlists'} cached).`, 'success');
    } else if (response?.reason === 'tab-unresponsive') {
      setStatusMessage('Found a TIDAL tab, but it did not respond. Reload the TIDAL tab once and try again.', 'error');
    } else if (response?.reason === 'no-tidal-tab') {
      setStatusMessage('No TIDAL tab found in this browser. Open tidal.com (web player, not desktop app).', 'error');
    } else {
      setStatusMessage(response?.error || 'Could not refresh playlists.', 'error');
    }
  } catch (error) {
    setStatusMessage(error instanceof Error ? error.message : 'Refresh failed.', 'error');
  } finally {
    refreshBtn.disabled = false;
  }
});

chrome.storage.onChanged.addListener((changes, areaName) => {
  if (areaName === 'local' && (changes.status || changes.cachedPlaylists || changes.token)) {
    void loadStatus();
  }
});

void loadStatus();
