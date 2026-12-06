/* global chrome */
'use strict';

const BRIDGE_URL = 'http://127.0.0.1:41627/exchange';
const PLAYER_URLS = ['https://listen.tidal.com/*', 'https://tidal.com/*'];
const CONTENT_SCRIPT_FILES = ['providers/tidal.js', 'player.js'];
const ALARM_NAME = 'reconnect';
const POLL_INTERVAL_MS = 900;
const TAB_TIMEOUT_MS = 650;
const COMMAND_TIMEOUT_MS = 1500;
const FETCH_TIMEOUT_MS = 1500;
const MAX_CACHED_PLAYLISTS = 200;
const MAX_EXECUTED_CMD_IDS = 100;
const TOKEN_RE = /^[0-9a-f]{48}$/i;

// Ephemeral in-turn concurrency guards only; all durable state lives in chrome.storage.
let pollTimer = null;
let inFlightPromise = null;
let rerunRequested = false;

function normalizeToken(value) {
  if (typeof value !== 'string') return '';
  const trimmed = value.trim().toLowerCase();
  return TOKEN_RE.test(trimmed) ? trimmed : '';
}

function isHttpsUrl(value) {
  if (typeof value !== 'string' || !value.trim()) return false;
  try {
    return new URL(value.trim()).protocol === 'https:';
  } catch {
    return false;
  }
}

function mergePlaylists(cached, incoming) {
  const byId = new Map();
  const order = [];

  const upsert = (entry, preferIncoming) => {
    if (!entry || typeof entry !== 'object') return;
    const id = typeof entry.id === 'string' ? entry.id.trim() : '';
    const name = typeof entry.name === 'string' ? entry.name.trim() : '';
    const url = typeof entry.url === 'string' ? entry.url.trim() : '';
    if (!id || !name || !url) return;
    const artwork = isHttpsUrl(entry.artwork) ? entry.artwork.trim() : null;
    const key = id.toLowerCase();
    const existing = byId.get(key);
    if (!existing) {
      byId.set(key, { id, name, url, artwork });
      order.push(key);
      return;
    }
    if (preferIncoming) {
      byId.set(key, {
        id,
        name: name || existing.name,
        url,
        artwork: artwork || existing.artwork || null,
      });
    } else {
      byId.set(key, {
        id: existing.id,
        name: existing.name || name,
        url: existing.url,
        artwork: existing.artwork || artwork || null,
      });
    }
  };

  if (Array.isArray(incoming)) {
    for (const item of incoming) upsert(item, true);
  }
  if (Array.isArray(cached)) {
    for (const item of cached) upsert(item, false);
  }

  return order.slice(0, MAX_CACHED_PLAYLISTS).map((key) => byId.get(key));
}

function playlistsEqual(a, b) {
  if (!Array.isArray(a) || !Array.isArray(b) || a.length !== b.length) return false;
  for (let i = 0; i < a.length; i += 1) {
    if (
      a[i].id !== b[i].id ||
      a[i].name !== b[i].name ||
      a[i].url !== b[i].url ||
      (a[i].artwork || null) !== (b[i].artwork || null)
    ) {
      return false;
    }
  }
  return true;
}

function selectBestPlayer(players) {
  const valid = players.filter((player) => player && player.state);
  return valid.find((player) => player.state.playing && player.audible)
    || valid.find((player) => player.state.playing)
    || valid.find((player) => Boolean(player.state.title))
    || valid[0]
    || null;
}

async function sendTabMessageRaw(tabId, message, timeoutMs) {
  let timerId = null;
  try {
    const timeoutPromise = new Promise((resolve) => {
      timerId = setTimeout(() => resolve({ ok: false, timedOut: true }), timeoutMs);
    });
    const messagePromise = (async () => {
      try {
        const value = await chrome.tabs.sendMessage(tabId, message);
        return { ok: true, value };
      } catch (error) {
        return {
          ok: false,
          error: error instanceof Error ? error.message : String(error),
        };
      }
    })();
    return await Promise.race([messagePromise, timeoutPromise]);
  } finally {
    if (timerId !== null) clearTimeout(timerId);
  }
}

async function sendTabMessageWithTimeout(tabId, message, timeoutMs) {
  const first = await sendTabMessageRaw(tabId, message, timeoutMs);
  if (first.ok) return first.value;

  // If the TIDAL tab was already open before installing/reloading the extension,
  // programmatically inject the content scripts and retry once automatically.
  if (!first.timedOut && chrome.scripting?.executeScript) {
    try {
      await chrome.scripting.executeScript({
        target: { tabId },
        files: CONTENT_SCRIPT_FILES,
      });
      const retry = await sendTabMessageRaw(tabId, message, timeoutMs);
      if (retry.ok) return retry.value;
    } catch {
      return null;
    }
  }
  return null;
}

async function queryTidalPlayers() {
  const tabs = await chrome.tabs.query({ url: PLAYER_URLS, discarded: false });
  const results = await Promise.all(
    tabs.map(async (tab) => {
      if (typeof tab.id !== 'number') return null;
      const state = await sendTabMessageWithTimeout(tab.id, { type: 'read-player' }, TAB_TIMEOUT_MS);
      if (!state || typeof state !== 'object') return null;
      return { tab: tab.id, state, audible: Boolean(tab.audible) };
    })
  );
  return { tabsFound: tabs.length, players: results.filter(Boolean) };
}

async function updateBadge(connection) {
  try {
    if (connection === 'connected') {
      await chrome.action.setBadgeText({ text: 'ON' });
      await chrome.action.setBadgeBackgroundColor({ color: '#0d9488' });
    } else if (connection === 'auth-error') {
      await chrome.action.setBadgeText({ text: '!' });
      await chrome.action.setBadgeBackgroundColor({ color: '#dc2626' });
    } else if (connection === 'offline') {
      await chrome.action.setBadgeText({ text: '!' });
      await chrome.action.setBadgeBackgroundColor({ color: '#d97706' });
    } else {
      await chrome.action.setBadgeText({ text: '' });
    }
  } catch {
    // Ignore badge API errors when action is unavailable.
  }
}

async function saveStatus(status) {
  await chrome.storage.local.set({ status });
  await updateBadge(status.connection);
}

async function claimCommandId(commandId) {
  if (typeof commandId !== 'string' || !commandId.trim()) return true;
  const id = commandId.trim();
  const { executedCommandIds = [] } = await chrome.storage.session.get('executedCommandIds');
  if (Array.isArray(executedCommandIds) && executedCommandIds.includes(id)) {
    return false;
  }
  const nextIds = [...(Array.isArray(executedCommandIds) ? executedCommandIds : []), id].slice(-MAX_EXECUTED_CMD_IDS);
  await chrome.storage.session.set({ executedCommandIds: nextIds });
  return true;
}

function buildStatus(connection, target, playlistCount, lastError = null) {
  return {
    connection,
    updatedAt: Date.now(),
    tabId: target ? target.tab : null,
    title: target?.state?.title || '',
    artist: target?.state?.artist || '',
    playing: Boolean(target?.state?.playing),
    activePlaylistId: target?.state?.activePlaylistId || null,
    playlistCount,
    lastError,
  };
}

async function runExchangeOnce() {
  if (pollTimer !== null) {
    clearTimeout(pollTimer);
    pollTimer = null;
  }

  let paired = false;
  let target = null;
  let cachedPlaylists = [];

  try {
    const stored = await chrome.storage.local.get(['token', 'cachedPlaylists']);
    const token = normalizeToken(stored.token);
    cachedPlaylists = Array.isArray(stored.cachedPlaylists) ? stored.cachedPlaylists : [];

    if (!token) {
      await saveStatus(buildStatus('unpaired', null, cachedPlaylists.length, null));
      return;
    }
    paired = true;

    const { players } = await queryTidalPlayers();
    target = selectBestPlayer(players);

    let payload = { tab: null, state: null };
    if (target) {
      const mergedPlaylists = mergePlaylists(cachedPlaylists, target.state.playlists);
      if (!playlistsEqual(cachedPlaylists, mergedPlaylists)) {
        cachedPlaylists = mergedPlaylists;
        await chrome.storage.local.set({ cachedPlaylists });
      }
      const mergedState = {
        ...target.state,
        playlists: cachedPlaylists,
      };
      payload = { tab: target.tab, state: mergedState };
    }

    const response = await fetch(BRIDGE_URL, {
      method: 'POST',
      headers: {
        Authorization: `Bearer ${token}`,
        'Content-Type': 'application/json',
      },
      body: JSON.stringify(payload),
      signal: AbortSignal.timeout(FETCH_TIMEOUT_MS),
    });

    if (response.status === 401 || response.status === 403) {
      await saveStatus(buildStatus('auth-error', target, cachedPlaylists.length, 'Pairing code rejected by desktop overlay'));
      return;
    }

    if (!response.ok) {
      await saveStatus(buildStatus('offline', target, cachedPlaylists.length, `Bridge HTTP ${response.status}`));
      return;
    }

    const body = await response.json();
    await saveStatus(buildStatus('connected', target, cachedPlaylists.length, null));

    const command = body?.command;
    if (command && typeof command === 'object' && typeof command.action === 'string') {
      const claimed = await claimCommandId(command.id);
      if (!claimed) return;

      let destTab = null;
      if (typeof command.tab === 'number') {
        const matchingPlayer = players.find((player) => player.tab === command.tab);
        destTab = matchingPlayer ? matchingPlayer.tab : null;
      } else if (target) {
        destTab = target.tab;
      }

      if (destTab !== null) {
        const reply = await sendTabMessageWithTimeout(
          destTab,
          { type: 'command', command },
          COMMAND_TIMEOUT_MS
        );
        if (reply?.state?.playlists) {
          const updatedPlaylists = mergePlaylists(cachedPlaylists, reply.state.playlists);
          if (!playlistsEqual(cachedPlaylists, updatedPlaylists)) {
            cachedPlaylists = updatedPlaylists;
            await chrome.storage.local.set({ cachedPlaylists });
            await saveStatus(buildStatus('connected', target, cachedPlaylists.length, null));
          }
        }
      }
    }
  } catch (error) {
    if (paired) {
      const message = error instanceof Error ? error.message : 'Desktop overlay unreachable';
      await saveStatus(buildStatus('offline', target, cachedPlaylists.length, message));
    }
  } finally {
    if (paired && !rerunRequested) {
      pollTimer = setTimeout(() => {
        void exchange();
      }, POLL_INTERVAL_MS);
    }
  }
}

async function exchange(forceFresh = false) {
  if (inFlightPromise) {
    if (forceFresh) {
      rerunRequested = true;
    }
    await inFlightPromise;
    if (forceFresh) {
      return exchange(false);
    }
    return;
  }

  inFlightPromise = (async () => {
    try {
      do {
        rerunRequested = false;
        await runExchangeOnce();
      } while (rerunRequested);
    } finally {
      inFlightPromise = null;
    }
  })();

  await inFlightPromise;
}

async function refreshPlaylistsNow() {
  const stored = await chrome.storage.local.get(['cachedPlaylists']);
  let cachedPlaylists = Array.isArray(stored.cachedPlaylists) ? stored.cachedPlaylists : [];
  const { tabsFound, players } = await queryTidalPlayers();
  const target = selectBestPlayer(players);

  if (!target) {
    return {
      ok: false,
      reason: tabsFound > 0 ? 'tab-unresponsive' : 'no-tidal-tab',
      tabsFound,
      playlistCount: cachedPlaylists.length,
    };
  }

  const reply = await sendTabMessageWithTimeout(
    target.tab,
    {
      type: 'command',
      command: { id: `popup-refresh-${Date.now()}`, action: 'refresh-playlists' },
    },
    COMMAND_TIMEOUT_MS
  );

  const incoming = reply?.state?.playlists || target.state.playlists || [];
  const merged = mergePlaylists(cachedPlaylists, incoming);
  if (!playlistsEqual(cachedPlaylists, merged)) {
    cachedPlaylists = merged;
    await chrome.storage.local.set({ cachedPlaylists });
  }

  await exchange(true);
  const { status = null } = await chrome.storage.local.get('status');
  return { ok: true, playlistCount: cachedPlaylists.length, status };
}

async function ensureReconnectAlarm() {
  try {
    const existing = await chrome.alarms.get(ALARM_NAME);
    if (!existing) {
      await chrome.alarms.create(ALARM_NAME, { periodInMinutes: 0.5 });
    }
  } catch {
    await chrome.alarms.create(ALARM_NAME, { periodInMinutes: 0.5 });
  }
}

chrome.runtime.onInstalled.addListener(() => {
  void (async () => {
    await ensureReconnectAlarm();
    await exchange();
  })();
});

chrome.runtime.onStartup.addListener(() => {
  void (async () => {
    await ensureReconnectAlarm();
    await exchange();
  })();
});

chrome.alarms.onAlarm.addListener((alarm) => {
  if (alarm.name === ALARM_NAME) {
    void exchange();
  }
});

chrome.storage.onChanged.addListener((changes, areaName) => {
  if (areaName === 'local' && changes.token) {
    void exchange();
  }
});

chrome.runtime.onMessage.addListener((message, _sender, sendResponse) => {
  if (!message || typeof message.type !== 'string') return false;

  (async () => {
    try {
      if (message.type === 'get-status') {
        const stored = await chrome.storage.local.get(['token', 'status', 'cachedPlaylists']);
        const paired = Boolean(normalizeToken(stored.token));
        const playlistCount = Array.isArray(stored.cachedPlaylists) ? stored.cachedPlaylists.length : 0;
        const status = stored.status || buildStatus(paired ? 'offline' : 'unpaired', null, playlistCount, null);
        sendResponse({ ok: true, paired, status, playlistCount });
        return;
      }

      if (message.type === 'save-token') {
        const token = normalizeToken(message.token);
        if (!token) {
          sendResponse({ ok: false, error: 'Enter a valid 48-character hex pairing code.' });
          return;
        }
        await chrome.storage.local.set({ token });
        await exchange(true);
        const stored = await chrome.storage.local.get(['status', 'cachedPlaylists']);
        sendResponse({
          ok: true,
          paired: true,
          status: stored.status || null,
          playlistCount: Array.isArray(stored.cachedPlaylists) ? stored.cachedPlaylists.length : 0,
        });
        return;
      }

      if (message.type === 'clear-token') {
        await chrome.storage.local.remove('token');
        const { cachedPlaylists = [] } = await chrome.storage.local.get('cachedPlaylists');
        const status = buildStatus('unpaired', null, Array.isArray(cachedPlaylists) ? cachedPlaylists.length : 0, null);
        await saveStatus(status);
        sendResponse({ ok: true, paired: false, status, playlistCount: status.playlistCount });
        return;
      }

      if (message.type === 'refresh-playlists') {
        const result = await refreshPlaylistsNow();
        sendResponse(result);
        return;
      }

      sendResponse({ ok: false, error: 'Unknown message type' });
    } catch (error) {
      sendResponse({ ok: false, error: error instanceof Error ? error.message : String(error) });
    }
  })();

  return true;
});

void (async () => {
  await ensureReconnectAlarm();
  await exchange();
})();
