import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { createRequire } from 'node:module';

const require = createRequire(import.meta.url);
const __dirname = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(__dirname, '..', '..');
const EXT_DIR = path.join(REPO_ROOT, 'extension');

const tidalProvider = require(path.join(EXT_DIR, 'providers', 'tidal.js'));
const { createTidalProvider, helpers } = tidalProvider;

// --- Minimal DOM + Browser environment harness for unit tests ---

function matchesSimpleSelector(el, compound) {
  let rest = compound.trim();
  if (!rest) return false;

  // Tag prefix
  const tagMatch = rest.match(/^[a-zA-Z][a-zA-Z0-9-]*/);
  if (tagMatch) {
    if (el.tagName !== tagMatch[0].toUpperCase()) return false;
    rest = rest.slice(tagMatch[0].length);
  }

  while (rest.length > 0) {
    if (rest.startsWith('#')) {
      const m = rest.match(/^#([a-zA-Z0-9_-]+)/);
      if (!m || el.id !== m[1]) return false;
      rest = rest.slice(m[0].length);
    } else if (rest.startsWith('.')) {
      const m = rest.match(/^\.([a-zA-Z0-9_-]+)/);
      if (!m) return false;
      const classes = (el.className || '').split(/\s+/).filter(Boolean);
      if (!classes.includes(m[1])) return false;
      rest = rest.slice(m[0].length);
    } else if (rest.startsWith('[')) {
      const m = rest.match(/^\[([a-zA-Z0-9_-]+)(?:([\^*]?=)"([^"]*)"(\s+i)?)?\]/);
      if (!m) return false;
      const [, attrName, op, expected, ciFlag] = m;
      const actual = el.getAttribute(attrName);
      if (actual === null) return false;
      if (op) {
        const a = ciFlag ? actual.toLowerCase() : actual;
        const b = ciFlag ? expected.toLowerCase() : expected;
        if (op === '=' && a !== b) return false;
        if (op === '^=' && !a.startsWith(b)) return false;
        if (op === '*=' && !a.includes(b)) return false;
      }
      rest = rest.slice(m[0].length);
    } else {
      return false;
    }
  }
  return true;
}

function matchesSelector(el, selectorList) {
  const selectors = selectorList.split(',').map((s) => s.trim()).filter(Boolean);
  for (const selector of selectors) {
    const parts = selector.split(/\s+/).filter(Boolean);
    if (parts.length === 0) continue;
    if (!matchesSimpleSelector(el, parts[parts.length - 1])) continue;
    let idx = parts.length - 2;
    let curr = el.parentNode;
    while (idx >= 0 && curr) {
      if (matchesSimpleSelector(curr, parts[idx])) {
        idx -= 1;
      }
      curr = curr.parentNode;
    }
    if (idx < 0) return true;
  }
  return false;
}

class FakeElement {
  constructor(tagName, attrs = {}, children = [], options = {}) {
    this.tagName = tagName.toUpperCase();
    this.attrs = new Map();
    for (const [k, v] of Object.entries(attrs)) {
      if (v !== undefined && v !== null) this.attrs.set(k, String(v));
    }
    this.children = [];
    this.parentNode = null;
    this._text = options.text || '';
    this.disabled = Boolean(options.disabled);
    this.visible = options.visible !== false;
    this.style = options.style || {};
    this.clicks = 0;
    this.onClick = options.onClick || null;
    for (const child of children) {
      this.appendChild(child);
    }
  }

  get id() {
    return this.attrs.get('id') || '';
  }

  get className() {
    return this.attrs.get('class') || '';
  }

  set className(val) {
    this.attrs.set('class', val);
  }

  get href() {
    return this.attrs.get('href') || '';
  }

  get src() {
    return this.attrs.get('src') || '';
  }

  get currentSrc() {
    return this.attrs.get('currentSrc') || this.src;
  }

  get textContent() {
    if (this.children.length === 0) return this._text;
    return this._text + this.children.map((c) => c.textContent).join(' ');
  }

  appendChild(child) {
    child.parentNode = this;
    this.children.push(child);
    return child;
  }

  getAttribute(name) {
    return this.attrs.has(name) ? this.attrs.get(name) : null;
  }

  setAttribute(name, value) {
    this.attrs.set(name, String(value));
  }

  getClientRects() {
    return this.visible ? [{ width: 24, height: 24 }] : [];
  }

  closest(selectorList) {
    let curr = this;
    while (curr) {
      if (curr.tagName !== '#DOCUMENT' && matchesSelector(curr, selectorList)) return curr;
      curr = curr.parentNode;
    }
    return null;
  }

  querySelectorAll(selectorList) {
    const out = [];
    const walk = (node) => {
      for (const child of node.children) {
        if (matchesSelector(child, selectorList)) out.push(child);
        walk(child);
      }
    };
    walk(this);
    return out;
  }

  querySelector(selectorList) {
    return this.querySelectorAll(selectorList)[0] || null;
  }

  click() {
    this.clicks += 1;
    if (typeof this.onClick === 'function') this.onClick(this);
  }
}

class FakeDocument extends FakeElement {
  constructor(children = []) {
    super('#DOCUMENT', {}, children);
    this.documentElement = this;
    this.body = this;
  }
}

class FakeStorage {
  constructor() {
    this.map = new Map();
  }
  getItem(key) {
    return this.map.has(key) ? this.map.get(key) : null;
  }
  setItem(key, value) {
    this.map.set(key, String(value));
  }
  removeItem(key) {
    this.map.delete(key);
  }
}

function readPngDimensions(filePath) {
  const buf = fs.readFileSync(filePath);
  const sig = buf.subarray(0, 8);
  assert.deepEqual(
    [...sig],
    [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a],
    `${filePath} must have a valid PNG signature`
  );
  const width = buf.readUInt32BE(16);
  const height = buf.readUInt32BE(20);
  return { width, height };
}

// --- 1. Manifest & MV3 compliance checks ---

test('manifest.json is valid MV3 with real icons, scoped permissions, and valid files', () => {
  const manifestPath = path.join(EXT_DIR, 'manifest.json');
  const manifest = JSON.parse(fs.readFileSync(manifestPath, 'utf8'));

  assert.equal(manifest.manifest_version, 3);
  assert.equal(manifest.name, 'Tidyfi Connector');
  assert.equal(manifest.version, '0.1.0');
  assert.equal(manifest.background?.service_worker, 'worker.js');
  assert.equal(manifest.action?.default_popup, 'pair.html');

  assert.deepEqual(manifest.permissions, ['storage', 'alarms', 'tabs', 'scripting']);
  assert.deepEqual(manifest.host_permissions, [
    'http://127.0.0.1/*',
    'https://listen.tidal.com/*',
    'https://tidal.com/*',
  ]);

  // Verify every declared icon exists on disk with exact PNG dimensions
  for (const iconMap of [manifest.icons, manifest.action?.default_icon]) {
    assert.ok(iconMap, 'icon map must be defined');
    for (const [sizeStr, relPath] of Object.entries(iconMap)) {
      const expected = Number(sizeStr);
      const absPath = path.join(EXT_DIR, relPath);
      assert.ok(fs.existsSync(absPath), `missing icon file: ${relPath}`);
      const dims = readPngDimensions(absPath);
      assert.equal(dims.width, expected, `${relPath} width mismatch`);
      assert.equal(dims.height, expected, `${relPath} height mismatch`);
    }
  }

  // Verify content scripts and service worker files exist
  assert.ok(fs.existsSync(path.join(EXT_DIR, manifest.background.service_worker)));
  assert.ok(Array.isArray(manifest.content_scripts) && manifest.content_scripts.length === 1);
  assert.deepEqual(manifest.content_scripts[0].matches, [
    'https://listen.tidal.com/*',
    'https://tidal.com/*',
  ]);
  for (const scriptRel of manifest.content_scripts[0].js) {
    assert.ok(fs.existsSync(path.join(EXT_DIR, scriptRel)), `missing content script: ${scriptRel}`);
  }

  // Verify pair.html has no inline scripts or inline event handlers
  const html = fs.readFileSync(path.join(EXT_DIR, 'pair.html'), 'utf8');
  assert.ok(!/<script(?![^>]*\bsrc=)[^>]*>/i.test(html), 'pair.html must not contain inline scripts');
  assert.ok(!/\son[a-z]+\s*=/i.test(html), 'pair.html must not contain inline event handlers');

  // Verify extension JS files avoid .then() chains
  for (const rel of ['worker.js', 'player.js', 'pair.js', 'providers/tidal.js']) {
    const src = fs.readFileSync(path.join(EXT_DIR, rel), 'utf8');
    assert.ok(!/\.then\s*\(/.test(src), `${rel} should use async/await instead of .then()`);
  }
});

// --- 2. Album art extraction ---

test('selectBestArtwork chooses highest-resolution valid https entry from mediaSession', () => {
  const best = helpers.selectBestArtwork([
    { src: 'http://insecure.tidal.com/1280x1280.jpg', sizes: '1280x1280' },
    { src: 'data:image/png;base64,AAAA', sizes: '1024x1024' },
    { src: 'https://resources.tidal.com/images/abc/160x160.jpg', sizes: '160x160' },
    { src: 'https://resources.tidal.com/images/abc/640x640.jpg', sizes: '640x640' },
    { src: 'https://resources.tidal.com/images/abc/320x320.jpg', sizes: '320x320' },
  ]);
  assert.equal(best, 'https://resources.tidal.com/images/abc/640x640.jpg');
});

test('read() falls back to footer/imagery DOM img when mediaSession artwork is unavailable', () => {
  const doc = new FakeDocument([
    new FakeElement('div', { id: 'footerPlayer' }, [
      new FakeElement('div', { 'data-test': 'current-media-imagery' }, [
        new FakeElement('img', {
          src: 'https://resources.tidal.com/images/track-art/320x320.jpg',
          srcset: 'https://resources.tidal.com/images/track-art/160x160.jpg 160w, https://resources.tidal.com/images/track-art/640x640.jpg 640w',
        }),
      ]),
      new FakeElement('div', { 'data-test': 'track-info' }, [
        new FakeElement('span', { class: 'titleContainer--xyz' }, [], { text: 'Invincible' }),
        new FakeElement('a', { 'data-test': 'grid-item-detail-text-title-artist-0' }, [], { text: 'Russell Brower' }),
      ]),
    ]),
  ]);

  const provider = createTidalProvider({
    document: doc,
    location: { pathname: '/', href: 'https://listen.tidal.com/' },
    navigator: { mediaSession: { metadata: { title: 'Fallback', artist: 'Fallback', artwork: [] } } },
    sessionStorage: new FakeStorage(),
  });

  const state = provider.read();
  assert.equal(state.provider, 'TIDAL');
  assert.equal(state.title, 'Invincible');
  assert.equal(state.artist, 'Russell Brower');
  assert.equal(state.albumArt, 'https://resources.tidal.com/images/track-art/640x640.jpg');
});

// --- 3. Controls, shuffle detection, and idempotent shuffle commands ---

test('controls detection handles play/pause/prev/next/shuffle and ignores disabled/hidden buttons', () => {
  const pauseBtn = new FakeElement('button', { 'data-test': 'pause' });
  const prevBtn = new FakeElement('button', { 'data-test': 'previous' });
  const hiddenNext = new FakeElement('button', { 'data-test': 'next' }, [], { visible: false });
  const visibleNext = new FakeElement('button', { 'data-test': 'next' });
  const shuffleBtn = new FakeElement('button', { 'data-test': 'shuffle', 'aria-pressed': 'false' }, [], {
    onClick(btn) {
      const curr = btn.getAttribute('aria-pressed') === 'true';
      btn.setAttribute('aria-pressed', String(!curr));
    },
  });

  const doc = new FakeDocument([
    new FakeElement('div', { id: 'footerPlayer' }, [
      pauseBtn,
      prevBtn,
      hiddenNext,
      visibleNext,
      shuffleBtn,
    ]),
  ]);

  const provider = createTidalProvider({
    document: doc,
    location: { pathname: '/', href: 'https://listen.tidal.com/' },
    navigator: {},
    sessionStorage: new FakeStorage(),
  });

  const initial = provider.read();
  assert.equal(initial.playing, true);
  assert.equal(initial.toggle, true);
  assert.equal(initial.prev, true);
  assert.equal(initial.next, true);
  assert.equal(initial.canShuffle, true);
  assert.equal(initial.shuffle, false);

  // Basic transport controls
  assert.equal(provider.run({ action: 'toggle' }).ok, true);
  assert.equal(pauseBtn.clicks, 1);
  assert.equal(provider.run({ action: 'prev' }).ok, true);
  assert.equal(prevBtn.clicks, 1);
  assert.equal(provider.run({ action: 'next' }).ok, true);
  assert.equal(hiddenNext.clicks, 0);
  assert.equal(visibleNext.clicks, 1);

  // Idempotent shuffle: false when already false -> 0 clicks
  const noopOff = provider.run({ action: 'shuffle', shuffle: false });
  assert.equal(noopOff.ok, true);
  assert.equal(noopOff.changed, false);
  assert.equal(shuffleBtn.clicks, 0);

  // Idempotent shuffle: true when false -> 1 click, now true
  const turnOn = provider.run({ action: 'shuffle', shuffle: true });
  assert.equal(turnOn.ok, true);
  assert.equal(turnOn.changed, true);
  assert.equal(shuffleBtn.clicks, 1);
  assert.equal(provider.read().shuffle, true);

  // Idempotent shuffle: true when already true -> no extra click
  const noopOn = provider.run({ action: 'shuffle', shuffle: true });
  assert.equal(noopOn.ok, true);
  assert.equal(noopOn.changed, false);
  assert.equal(shuffleBtn.clicks, 1);

  // Idempotent shuffle: false when true -> clicks once, now false
  const turnOff = provider.run({ action: 'shuffle', shuffle: false });
  assert.equal(turnOff.ok, true);
  assert.equal(turnOff.changed, true);
  assert.equal(shuffleBtn.clicks, 2);
  assert.equal(provider.read().shuffle, false);

  // Toggle shuffle without explicit boolean
  const toggleRes = provider.run({ action: 'shuffle' });
  assert.equal(toggleRes.ok, true);
  assert.equal(shuffleBtn.clicks, 3);
  assert.equal(provider.read().shuffle, true);
});

test('isShuffleActive supports aria-checked, data-test-active, and active class fallback', () => {
  assert.equal(helpers.isShuffleActive(new FakeElement('button', { 'aria-checked': 'true' })), true);
  assert.equal(helpers.isShuffleActive(new FakeElement('button', { 'aria-checked': 'false', class: 'active' })), false);
  assert.equal(helpers.isShuffleActive(new FakeElement('button', { 'data-test-active': 'true' })), true);
  assert.equal(helpers.isShuffleActive(new FakeElement('button', { class: 'shuffleBtn active--123' })), true);
  assert.equal(helpers.isShuffleActive(new FakeElement('button', { class: 'shuffleBtn inactive--123' })), false);
});

// --- 4. Playlist scraping, UUID extraction, deduplication & sessionStorage merge ---

test('extractPlaylistId normalizes UUIDs and filters out invalid paths', () => {
  const uuid = '12345678-90AB-CDEF-1234-567890ABCDEF';
  assert.equal(helpers.extractPlaylistId(`/playlist/${uuid}?autoplay=1`), uuid.toLowerCase());
  assert.equal(helpers.extractPlaylistId(`https://listen.tidal.com/playlist/${uuid}/`), uuid.toLowerCase());
  assert.equal(helpers.extractPlaylistId('/playlist/create'), null);
  assert.equal(helpers.extractPlaylistId('/album/12345678-90ab-cdef-1234-567890abcdef'), null);
  assert.equal(helpers.extractPlaylistId('https://example.com/playlist/12345678-90ab-cdef-1234-567890abcdef'), null);
});

test('read() scrapes, deduplicates, filters junk playlists, and persists them in sessionStorage', () => {
  const storage = new FakeStorage();
  const idA = '11111111-1111-1111-1111-111111111111';
  const idB = '22222222-2222-2222-2222-222222222222';
  const idJunk = '33333333-3333-3333-3333-333333333333';

  const navDoc = new FakeDocument([
    new FakeElement('nav', {}, [
      new FakeElement('a', { href: `/playlist/${idA}` }, [], { text: 'Stormwind Chill' }),
      // Duplicate link with artwork inside a grid card
      new FakeElement('div', { 'data-test': 'grid-item' }, [
        new FakeElement('a', { href: `https://listen.tidal.com/playlist/${idA.toUpperCase()}?foo=bar` }, [
          new FakeElement('img', { src: 'https://resources.tidal.com/images/pl-a/320x320.jpg' }),
        ], { text: 'Play' }),
      ]),
      new FakeElement('li', {}, [
        new FakeElement('a', { href: `/playlist/${idB}` }, [
          new FakeElement('span', {}, [], { text: 'Raid Boss Metal' }),
        ]),
        new FakeElement('img', { src: 'https://resources.tidal.com/images/pl-b/320x320.jpg' }),
      ]),
      // Junk link with only generic label should be filtered out
      new FakeElement('a', { href: `/playlist/${idJunk}` }, [], { text: 'Play playlist' }),
      // Non-playlist slug should be ignored
      new FakeElement('a', { href: '/playlist/create' }, [], { text: 'Create Playlist' }),
    ]),
  ]);

  const loc = { pathname: `/playlist/${idA}`, href: `https://listen.tidal.com/playlist/${idA}` };
  const provider1 = createTidalProvider({
    document: navDoc,
    location: loc,
    navigator: {},
    sessionStorage: storage,
  });

  const state1 = provider1.read();
  assert.equal(state1.activePlaylistId, idA);
  assert.equal(state1.playlists.length, 2);
  assert.deepEqual(state1.playlists[0], {
    id: idA,
    name: 'Stormwind Chill',
    url: `https://listen.tidal.com/playlist/${idA}`,
    artwork: 'https://resources.tidal.com/images/pl-a/320x320.jpg',
  });
  assert.deepEqual(state1.playlists[1], {
    id: idB,
    name: 'Raid Boss Metal',
    url: `https://listen.tidal.com/playlist/${idB}`,
    artwork: 'https://resources.tidal.com/images/pl-b/320x320.jpg',
  });

  // Navigate to an album page with NO playlist links in DOM -> cached playlists remain available!
  const emptyAlbumDoc = new FakeDocument([
    new FakeElement('main', {}, [new FakeElement('h1', {}, [], { text: 'Some Album' })]),
  ]);
  const provider2 = createTidalProvider({
    document: emptyAlbumDoc,
    location: { pathname: '/album/99999', href: 'https://listen.tidal.com/album/99999' },
    navigator: {},
    sessionStorage: storage,
  });

  const state2 = provider2.read();
  assert.equal(state2.activePlaylistId, null);
  assert.equal(state2.playlists.length, 2);
  assert.equal(state2.playlists[0].name, 'Stormwind Chill');
  assert.equal(state2.playlists[1].name, 'Raid Boss Metal');
});

// --- 5. play-playlist matching & pending intent handling ---

test('play-playlist on active playlist clicks playlist header Play or Shuffle (not footer player)', () => {
  const idA = 'aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa';
  const footerPlay = new FakeElement('button', { 'data-test': 'play' });
  const footerShuffle = new FakeElement('button', { 'data-test': 'shuffle', 'aria-pressed': 'false' });
  const headerPlay = new FakeElement('button', { 'data-test': 'play-all' });
  const headerShuffle = new FakeElement('button', { 'data-test': 'shuffle-all' });

  const doc = new FakeDocument([
    new FakeElement('main', {}, [
      new FakeElement('div', { 'data-test': 'playlist-header' }, [
        new FakeElement('h1', { 'data-test': 'playlist-title' }, [], { text: 'Elwynn Ambience' }),
        headerPlay,
        headerShuffle,
      ]),
    ]),
    new FakeElement('div', { id: 'footerPlayer' }, [footerPlay, footerShuffle]),
  ]);

  const provider = createTidalProvider({
    document: doc,
    location: { pathname: `/playlist/${idA}`, href: `https://listen.tidal.com/playlist/${idA}` },
    navigator: {},
    sessionStorage: new FakeStorage(),
  });

  // Match by case-insensitive playlistName, normal play
  const res1 = provider.run({ action: 'play-playlist', playlistName: 'elwynn ambience', shuffle: false });
  assert.equal(res1.ok, true);
  assert.equal(res1.immediate, true);
  assert.equal(headerPlay.clicks, 1);
  assert.equal(headerShuffle.clicks, 0);
  assert.equal(footerPlay.clicks, 0);

  // Match by playlistUrl, shuffle play
  const res2 = provider.run({
    action: 'play-playlist',
    playlistUrl: `https://listen.tidal.com/playlist/${idA}`,
    shuffle: true,
  });
  assert.equal(res2.ok, true);
  assert.equal(res2.immediate, true);
  assert.equal(headerShuffle.clicks, 1);
  assert.equal(footerShuffle.clicks, 0);
  provider.cleanup();
});

test('play-playlist from another page persists pending intent, navigates, and auto-plays when header appears', () => {
  const storage = new FakeStorage();
  const idB = 'bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb';
  let currentNow = 1_000_000;
  let assignedUrl = null;
  let observerCallback = null;

  class FakeMutationObserver {
    constructor(cb) {
      this.cb = cb;
      observerCallback = cb;
      this.disconnected = false;
    }
    observe() {}
    disconnect() {
      this.disconnected = true;
    }
  }

  const sidebarLink = new FakeElement('a', { href: `/playlist/${idB}` }, [], { text: 'Molten Core' });
  const loc = {
    pathname: '/home',
    href: 'https://listen.tidal.com/home',
    assign(url) {
      assignedUrl = url;
    },
  };
  const mainEl = new FakeElement('main', {}, []);
  const doc = new FakeDocument([
    new FakeElement('nav', {}, [sidebarLink]),
    mainEl,
  ]);

  const provider = createTidalProvider({
    document: doc,
    location: loc,
    navigator: {},
    sessionStorage: storage,
    MutationObserver: FakeMutationObserver,
    now: () => currentNow,
  });

  // Trigger play-playlist by ID while on /home
  const res = provider.run({ action: 'play-playlist', playlistId: idB, shuffle: true });
  assert.equal(res.ok, true);
  assert.equal(res.navigating, true);
  assert.equal(sidebarLink.clicks, 1, 'should click sidebar link for SPA navigation');
  assert.equal(assignedUrl, null, 'should not force full reload when sidebar link exists');

  const pendingRaw = storage.getItem(helpers.PENDING_PLAY_KEY);
  assert.ok(pendingRaw, 'pending intent should be persisted in sessionStorage');
  const pending = JSON.parse(pendingRaw);
  assert.equal(pending.playlistId, idB);
  assert.equal(pending.shuffle, true);

  // Simulate SPA route transition + playlist header rendering
  loc.pathname = `/playlist/${idB}`;
  loc.href = `https://listen.tidal.com/playlist/${idB}`;
  const shuffleAllBtn = new FakeElement('button', { 'data-test': 'shuffle-all' });
  mainEl.appendChild(new FakeElement('div', { 'data-test': 'playlist-header' }, [shuffleAllBtn]));

  // Fire MutationObserver callback
  assert.equal(typeof observerCallback, 'function');
  observerCallback();

  assert.equal(shuffleAllBtn.clicks, 1, 'pending intent should auto-click Shuffle Play button');
  assert.equal(storage.getItem(helpers.PENDING_PLAY_KEY), null, 'pending intent must be cleared after firing');
  provider.cleanup();
});

test('play-playlist falls back to location.assign when no link exists and ignores expired pending intents', () => {
  const storage = new FakeStorage();
  const idC = 'cccccccc-cccc-cccc-cccc-cccccccccccc';
  let assignedUrl = null;
  let currentNow = 2_000_000;

  const loc = {
    pathname: '/search',
    href: 'https://listen.tidal.com/search',
    assign(url) {
      assignedUrl = url;
    },
  };
  const doc = new FakeDocument([new FakeElement('main', {}, [])]);

  const provider = createTidalProvider({
    document: doc,
    location: loc,
    navigator: {},
    sessionStorage: storage,
    now: () => currentNow,
  });

  const res = provider.run({ action: 'play-playlist', playlistId: idC, shuffle: false });
  assert.equal(res.ok, true);
  assert.equal(res.navigating, true);
  assert.equal(assignedUrl, `https://listen.tidal.com/playlist/${idC}`);
  provider.cleanup();

  // Advance clock past 10s TTL and mount playlist page -> expired intent must NOT click Play
  currentNow += 15_000;
  loc.pathname = `/playlist/${idC}`;
  const playAllBtn = new FakeElement('button', { 'data-test': 'play-all' });
  doc.appendChild(new FakeElement('main', {}, [playAllBtn]));

  assert.equal(provider.checkPendingPlayIntent(), false);
  assert.equal(playAllBtn.clicks, 0);
  assert.equal(storage.getItem(helpers.PENDING_PLAY_KEY), null);
  provider.cleanup();
});

// --- 6. refresh-playlists ---

test('refresh-playlists rescans DOM and expands collapsed Playlists nav toggle when empty', () => {
  const idD = 'dddddddd-dddd-dddd-dddd-dddddddddddd';
  const nav = new FakeElement('nav', {}, []);
  const expandBtn = new FakeElement('button', { 'aria-expanded': 'false' }, [], {
    text: 'Playlists',
    onClick() {
      expandBtn.setAttribute('aria-expanded', 'true');
      nav.appendChild(new FakeElement('a', { href: `/playlist/${idD}` }, [], { text: 'Ironforge Forge Beats' }));
    },
  });
  nav.appendChild(expandBtn);

  const doc = new FakeDocument([nav]);
  const provider = createTidalProvider({
    document: doc,
    location: { pathname: '/', href: 'https://listen.tidal.com/' },
    navigator: {},
    sessionStorage: new FakeStorage(),
  });

  const result = provider.run({ action: 'refresh-playlists' });
  assert.equal(result.ok, true);
  assert.equal(expandBtn.clicks, 1);
  assert.equal(result.count, 1);
  assert.equal(result.state.playlists.length, 1);
  assert.equal(result.state.playlists[0].name, 'Ironforge Forge Beats');
});

test('non-UUID TIDAL playlist slugs survive normalizePlaylistEntry and resolvePlaylistTarget', () => {
  const slug = 'my_raid_mix_2026';
  const nav = new FakeElement('nav', {}, [
    new FakeElement('a', { href: `/playlist/${slug}` }, [], { text: 'Raid Mix 2026' }),
  ]);
  const doc = new FakeDocument([nav]);
  const provider = createTidalProvider({
    document: doc,
    location: { pathname: `/playlist/${slug}`, href: `https://listen.tidal.com/playlist/${slug}` },
    navigator: {},
    sessionStorage: new FakeStorage(),
  });

  const state = provider.read();
  assert.equal(state.playlists.length, 1);
  assert.equal(state.playlists[0].id, slug);
  assert.equal(state.playlists[0].url, `https://listen.tidal.com/playlist/${slug}`);
});

// --- 7. Regression tests for live tidal.com playlist playback bugs ---

test('play-playlist finds shuffle-all inside <main> even when top app bar has data-test="header" and skips CSS-hidden duplicates', () => {
  const idGago = '44444444-4444-4444-4444-444444444444';
  const hiddenShuffle = new FakeElement('button', { 'data-test': 'shuffle-all', class: 'sticky-hidden' }, [], { text: 'Shuffle' });
  const visiblePlay = new FakeElement('button', { 'data-test': 'play-all' }, [], { text: 'Play' });
  const visibleShuffle = new FakeElement('button', { 'data-test': 'shuffle-all' }, [], { text: 'Shuffle' });

  // Mirrors live https://tidal.com/playlist/... DOM where top app bar uses data-test="header" before <main>
  const doc = new FakeDocument([
    new FakeElement('div', { 'data-test': 'header' }, [
      new FakeElement('button', { 'aria-label': 'Back' }),
    ]),
    new FakeElement('main', {}, [
      hiddenShuffle,
      visiblePlay,
      visibleShuffle,
    ]),
    new FakeElement('div', { id: 'footerPlayer' }, [
      new FakeElement('button', { 'data-test': 'pause' }),
      new FakeElement('button', { 'data-test': 'shuffle' }),
    ]),
  ]);

  const provider = createTidalProvider({
    document: doc,
    location: { origin: 'https://tidal.com', pathname: `/playlist/${idGago}`, href: `https://tidal.com/playlist/${idGago}` },
    navigator: {},
    sessionStorage: new FakeStorage(),
    getComputedStyle: (el) => ({
      display: 'block',
      visibility: el === hiddenShuffle ? 'hidden' : 'visible',
      pointerEvents: 'auto',
      opacity: '1',
    }),
  });

  try {
    const res = provider.run({
      action: 'play-playlist',
      playlistId: idGago,
      playlistUrl: `https://listen.tidal.com/playlist/${idGago}`,
      shuffle: true,
    });

    assert.equal(res.ok, true);
    assert.equal(res.immediate, true);
    assert.equal(hiddenShuffle.clicks, 0, 'must skip CSS-hidden duplicate shuffle-all button');
    assert.equal(visibleShuffle.clicks, 1, 'must click visible shuffle-all button inside <main>');
    assert.equal(visiblePlay.clicks, 0);
  } finally {
    provider.cleanup();
  }
});

test('play-playlist preserves https://tidal.com origin on fallback navigation even when rule URL is listen.tidal.com', () => {
  const storage = new FakeStorage();
  const idTarget = '55555555-5555-5555-5555-555555555555';
  let assignedUrl = null;

  const loc = {
    origin: 'https://tidal.com',
    pathname: '/home',
    href: 'https://tidal.com/home',
    assign(url) {
      assignedUrl = url;
    },
  };
  const doc = new FakeDocument([new FakeElement('main', {}, [])]);

  const provider = createTidalProvider({
    document: doc,
    location: loc,
    navigator: {},
    sessionStorage: storage,
  });

  try {
    const res = provider.run({
      action: 'play-playlist',
      playlistId: idTarget,
      playlistUrl: `https://listen.tidal.com/playlist/${idTarget}`,
      shuffle: true,
    });

    assert.equal(res.ok, true);
    assert.equal(res.navigating, true);
    assert.equal(
      assignedUrl,
      `https://tidal.com/playlist/${idTarget}`,
      'fallback navigation must stay on https://tidal.com so sessionStorage pending intent survives'
    );
  } finally {
    provider.cleanup();
  }
});

test('play-playlist SPA navigation between two playlists waits for new playlist DOM before clicking shuffle-all', () => {
  const storage = new FakeStorage();
  const idOld = '66666666-6666-6666-6666-666666666666';
  const idNew = '77777777-7777-7777-7777-777777777777';
  let currentNow = 3_000_000;
  let observerCallback = null;

  class FakeMutationObserver {
    constructor(cb) {
      observerCallback = cb;
    }
    observe() {}
    disconnect() {}
  }

  const oldShuffleBtn = new FakeElement('button', { 'data-test': 'shuffle-all' }, [], { text: 'Shuffle' });
  const mainEl = new FakeElement('main', {}, [
    new FakeElement('div', {}, [], { text: 'Pillow Talk' }),
    oldShuffleBtn,
  ]);
  const loc = {
    origin: 'https://tidal.com',
    pathname: `/playlist/${idOld}`,
    href: `https://tidal.com/playlist/${idOld}`,
  };
  const sidebarLink = new FakeElement('a', { href: `/playlist/${idNew}` }, [], {
    text: 'Gago',
    onClick() {
      // React Router updates URL immediately BEFORE new playlist header finishes rendering.
      loc.pathname = `/playlist/${idNew}`;
      loc.href = `https://tidal.com/playlist/${idNew}`;
    },
  });
  const doc = new FakeDocument([
    new FakeElement('div', { 'data-test': 'header' }, []),
    new FakeElement('nav', {}, [sidebarLink]),
    mainEl,
  ]);

  const provider = createTidalProvider({
    document: doc,
    location: loc,
    navigator: {},
    sessionStorage: storage,
    MutationObserver: FakeMutationObserver,
    now: () => currentNow,
  });

  try {
    const res = provider.run({ action: 'play-playlist', playlistId: idNew, shuffle: true });
    assert.equal(res.ok, true);
    assert.equal(res.navigating, true);
    assert.equal(sidebarLink.clicks, 1);

    // Mutation fires 20ms later and even 800ms later while old playlist header is STILL mounted -> must NOT click old button!
    currentNow += 20;
    assert.equal(typeof observerCallback, 'function');
    observerCallback();
    assert.equal(oldShuffleBtn.clicks, 0, 'must not click stale previous playlist button before new DOM renders');
    assert.ok(storage.getItem(helpers.PENDING_PLAY_KEY), 'pending intent must stay armed while waiting');

    currentNow += 800;
    observerCallback();
    assert.equal(oldShuffleBtn.clicks, 0, 'must not click stale previous playlist button after 800ms delay');
    assert.ok(storage.getItem(helpers.PENDING_PLAY_KEY), 'pending intent must still wait for target playlist');

    // Now React renders the new playlist header with its own shuffle-all button
    const newShuffleBtn = new FakeElement('button', { 'data-test': 'shuffle-all' }, [], { text: 'Shuffle' });
    mainEl.children = [];
    mainEl.appendChild(new FakeElement('div', {}, [], { text: 'Gago' }));
    mainEl.appendChild(newShuffleBtn);
    oldShuffleBtn.isConnected = false;

    currentNow += 120;
    observerCallback();
    assert.equal(oldShuffleBtn.clicks, 0);
    assert.equal(newShuffleBtn.clicks, 1, 'must click new playlist shuffle-all once new DOM mounts');
    assert.equal(storage.getItem(helpers.PENDING_PLAY_KEY), null, 'pending intent cleared after click');
  } finally {
    provider.cleanup();
  }
});

test('play-playlist SPA navigation from an album page waits for playlist DOM and never clicks stale album Shuffle', () => {
  const storage = new FakeStorage();
  const idNew = '88888888-8888-8888-8888-888888888888';
  let currentNow = 4_000_000;
  let observerCallback = null;

  class FakeMutationObserver {
    constructor(cb) {
      observerCallback = cb;
    }
    observe() {}
    disconnect() {}
  }

  const albumShuffleBtn = new FakeElement('button', { 'data-test': 'shuffle-all' }, [], { text: 'Shuffle' });
  const mainEl = new FakeElement('main', {}, [
    new FakeElement('div', {}, [], { text: 'Some Album' }),
    albumShuffleBtn,
  ]);
  const loc = {
    origin: 'https://tidal.com',
    pathname: '/album/12345',
    href: 'https://tidal.com/album/12345',
  };
  const sidebarLink = new FakeElement('a', { href: `/playlist/${idNew}` }, [], {
    text: 'Stormwind',
    onClick() {
      loc.pathname = `/playlist/${idNew}`;
      loc.href = `https://tidal.com/playlist/${idNew}`;
    },
  });
  const doc = new FakeDocument([
    new FakeElement('nav', {}, [sidebarLink]),
    mainEl,
  ]);

  const provider = createTidalProvider({
    document: doc,
    location: loc,
    navigator: {},
    sessionStorage: storage,
    MutationObserver: FakeMutationObserver,
    now: () => currentNow,
  });

  try {
    const res = provider.run({ action: 'play-playlist', playlistId: idNew, playlistName: 'Stormwind', shuffle: true });
    assert.equal(res.ok, true);
    assert.equal(res.navigating, true);

    currentNow += 20;
    observerCallback();
    assert.equal(albumShuffleBtn.clicks, 0, 'must not click stale album shuffle-all button');
    assert.ok(storage.getItem(helpers.PENDING_PLAY_KEY));

    const playlistShuffleBtn = new FakeElement('button', { 'data-test': 'shuffle-all' }, [], { text: 'Shuffle' });
    mainEl.children = [];
    mainEl.appendChild(new FakeElement('div', {}, [], { text: 'Stormwind' }));
    mainEl.appendChild(playlistShuffleBtn);
    albumShuffleBtn.isConnected = false;

    currentNow += 100;
    observerCallback();
    assert.equal(albumShuffleBtn.clicks, 0);
    assert.equal(playlistShuffleBtn.clicks, 1);
    assert.equal(storage.getItem(helpers.PENDING_PLAY_KEY), null);
  } finally {
    provider.cleanup();
  }
});

test('play-playlist does not click unrelated dialog play button while <main> is empty', () => {
  const idTarget = '99999999-9999-9999-9999-999999999999';
  const dialogPlayBtn = new FakeElement('button', { 'data-test': 'play' }, [], { text: 'Play' });
  const doc = new FakeDocument([
    new FakeElement('main', {}, []),
    new FakeElement('div', { role: 'dialog' }, [dialogPlayBtn]),
  ]);

  const provider = createTidalProvider({
    document: doc,
    location: { origin: 'https://tidal.com', pathname: `/playlist/${idTarget}`, href: `https://tidal.com/playlist/${idTarget}` },
    navigator: {},
    sessionStorage: new FakeStorage(),
  });

  try {
    const res = provider.run({ action: 'play-playlist', playlistId: idTarget, shuffle: false });
    assert.equal(res.ok, true);
    assert.equal(res.immediate, undefined, 'must wait for <main> instead of clicking dialog button');
    assert.equal(dialogPlayBtn.clicks, 0);
  } finally {
    provider.cleanup();
  }
});

test('play-playlist ignores shuffle toggle buttons (aria-pressed) and clicks play-all instead', () => {
  const idTarget = 'abababab-abab-abab-abab-abababababab';
  const shuffleToggle = new FakeElement('button', { 'data-test': 'shuffle', 'aria-pressed': 'true' }, [], { text: 'Shuffle' });
  const playAllBtn = new FakeElement('button', { 'data-test': 'play-all' }, [], { text: 'Play' });
  const footerShuffle = new FakeElement('button', { 'data-test': 'shuffle', 'aria-pressed': 'true' });

  const doc = new FakeDocument([
    new FakeElement('main', {}, [shuffleToggle, playAllBtn]),
    new FakeElement('div', { id: 'footerPlayer' }, [footerShuffle]),
  ]);

  const provider = createTidalProvider({
    document: doc,
    location: { origin: 'https://tidal.com', pathname: `/playlist/${idTarget}`, href: `https://tidal.com/playlist/${idTarget}` },
    navigator: {},
    sessionStorage: new FakeStorage(),
  });

  try {
    const res = provider.run({ action: 'play-playlist', playlistId: idTarget, shuffle: true });
    assert.equal(res.ok, true);
    assert.equal(res.immediate, true);
    assert.equal(shuffleToggle.clicks, 0, 'must not click a pressed shuffle toggle');
    assert.equal(playAllBtn.clicks, 1, 'must click play-all to start playlist playback');
    assert.equal(footerShuffle.clicks, 0, 'footer shuffle is already on');
  } finally {
    provider.cleanup();
  }
});

test('play-playlist recognizes non-toggle "Shuffle all tracks" action and handles reused button with differing anchor label', () => {
  const storage = new FakeStorage();
  const idOld = 'cdcdcdcd-cdcd-cdcd-cdcd-cdcdcdcdcdcd';
  const idNew = 'efefefef-efef-efef-efef-efefefefefef';
  let observerCallback = null;

  class FakeMutationObserver {
    constructor(cb) {
      observerCallback = cb;
    }
    observe() {}
    disconnect() {}
  }

  const reusedShuffleBtn = new FakeElement('button', { 'data-test': 'shuffle', 'aria-label': 'Shuffle all tracks' });
  const heading = new FakeElement('h1', {}, [], { text: 'Old Playlist' });
  const mainEl = new FakeElement('main', {}, [heading, reusedShuffleBtn]);
  const loc = {
    origin: 'https://tidal.com',
    pathname: `/playlist/${idOld}`,
    href: `https://tidal.com/playlist/${idOld}`,
  };
  const sidebarLink = new FakeElement('a', { href: `/playlist/${idNew}`, 'aria-label': 'Open Stormwind' }, [], {
    onClick() {
      loc.pathname = `/playlist/${idNew}`;
      loc.href = `https://tidal.com/playlist/${idNew}`;
    },
  });
  const doc = new FakeDocument([new FakeElement('nav', {}, [sidebarLink]), mainEl]);

  const provider = createTidalProvider({
    document: doc,
    location: loc,
    navigator: {},
    sessionStorage: storage,
    MutationObserver: FakeMutationObserver,
  });

  try {
    const res = provider.run({ action: 'play-playlist', playlistId: idNew, shuffle: true });
    assert.equal(res.ok, true);
    assert.equal(res.navigating, true);

    // Still showing Old Playlist -> must not click reused button yet
    observerCallback();
    assert.equal(reusedShuffleBtn.clicks, 0);

    // React updates heading text in place to "Stormwind" (does not contain "Open Stormwind") while reusing button node
    heading._text = 'Stormwind';
    observerCallback();
    assert.equal(reusedShuffleBtn.clicks, 1, 'must click non-toggle "Shuffle all tracks" once main content updates');
  } finally {
    provider.cleanup();
  }
});
