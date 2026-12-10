/* global module */
(function initTidalProvider(rootScope) {
  'use strict';

  const TIDAL_ORIGIN = 'https://listen.tidal.com';
  const PLAYLIST_CACHE_KEY = 'tidyfi:playlists:v1';
  const PENDING_PLAY_KEY = 'tidyfi:pending-play:v1';
  const PENDING_PLAY_TTL_MS = 10_000;
  const PENDING_POLL_MS = 250;
  const MAX_CACHED_PLAYLISTS = 200;

  const UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
  const RESERVED_PLAYLIST_SLUGS = new Set([
    'create',
    'new',
    'edit',
    'all',
    'my-playlists',
    'collection',
    'favorites',
    'recommended',
    'mixes',
  ]);
  const JUNK_PLAYLIST_NAMES = new Set([
    'play',
    'play all',
    'play playlist',
    'shuffle',
    'shuffle play',
    'shuffle all',
    'more',
    'share',
    'playlist',
    'playlists',
    'open',
    'view',
    'view all',
    'edit',
    'delete',
    '...',
    '\u2026',
  ]);

  function isHttpsUrl(value) {
    if (typeof value !== 'string') return false;
    const trimmed = value.trim();
    if (!trimmed) return false;
    try {
      const parsed = new URL(trimmed);
      return parsed.protocol === 'https:';
    } catch {
      return false;
    }
  }

  function parseImageArea(sizesStr, urlStr) {
    let best = 0;
    if (typeof sizesStr === 'string' && sizesStr.trim()) {
      const matches = sizesStr.matchAll(/(\d{2,5})\s*[xX]\s*(\d{2,5})/g);
      for (const match of matches) {
        const area = Number(match[1]) * Number(match[2]);
        if (Number.isFinite(area) && area > best) best = area;
      }
    }
    if (best === 0 && typeof urlStr === 'string') {
      const urlMatch = urlStr.match(/(?:\/|[_-])(\d{2,4})x(\d{2,4})(?:\.|\/|$|[?#])/i);
      if (urlMatch) {
        const area = Number(urlMatch[1]) * Number(urlMatch[2]);
        if (Number.isFinite(area)) best = area;
      }
    }
    return best;
  }

  function bestUrlFromSrcset(srcset) {
    if (typeof srcset !== 'string' || !srcset.trim()) return null;
    let bestUrl = null;
    let bestScore = -1;
    const entries = srcset.split(',');
    for (const entry of entries) {
      const parts = entry.trim().split(/\s+/);
      const url = parts[0];
      if (!isHttpsUrl(url)) continue;
      const descriptor = parts[1] || '';
      let score = 0;
      const wMatch = descriptor.match(/^(\d+)w$/i);
      const xMatch = descriptor.match(/^(\d+(?:\.\d+)?)x$/i);
      if (wMatch) score = Number(wMatch[1]) * Number(wMatch[1]);
      else if (xMatch) score = Number(xMatch[1]) * 1000;
      else score = parseImageArea('', url);
      if (score > bestScore) {
        bestScore = score;
        bestUrl = url.trim();
      }
    }
    return bestUrl;
  }

  function getImageUrl(img) {
    if (!img) return null;
    const candidates = [];
    const currentSrc = typeof img.currentSrc === 'string' ? img.currentSrc.trim() : '';
    const attrSrc = typeof img.getAttribute === 'function' ? (img.getAttribute('src') || '').trim() : '';
    const propSrc = typeof img.src === 'string' ? img.src.trim() : '';
    const srcset = typeof img.getAttribute === 'function' ? img.getAttribute('srcset') : img.srcset;
    const srcsetUrl = bestUrlFromSrcset(srcset);

    for (const candidate of [srcsetUrl, currentSrc, attrSrc, propSrc]) {
      if (candidate && isHttpsUrl(candidate)) {
        candidates.push(candidate);
      }
    }
    if (candidates.length === 0) return null;
    let best = candidates[0];
    let bestArea = parseImageArea('', best);
    for (let i = 1; i < candidates.length; i += 1) {
      const area = parseImageArea('', candidates[i]);
      if (area > bestArea) {
        best = candidates[i];
        bestArea = area;
      }
    }
    return best;
  }

  function selectBestArtwork(artworkList) {
    if (!Array.isArray(artworkList) || artworkList.length === 0) return null;
    let bestUrl = null;
    let bestArea = -1;
    for (const item of artworkList) {
      if (!item || typeof item.src !== 'string') continue;
      const src = item.src.trim();
      if (!isHttpsUrl(src)) continue;
      const area = parseImageArea(item.sizes, src);
      if (bestUrl === null || area > bestArea) {
        bestUrl = src;
        bestArea = area;
      }
    }
    return bestUrl;
  }

  function extractPlaylistId(hrefOrPath) {
    if (typeof hrefOrPath !== 'string') return null;
    const trimmed = hrefOrPath.trim();
    if (!trimmed) return null;

    if (UUID_RE.test(trimmed)) return trimmed.toLowerCase();

    let pathname = trimmed;
    if (/^https?:\/\//i.test(trimmed)) {
      try {
        const parsed = new URL(trimmed);
        if (parsed.hostname && !parsed.hostname.endsWith('tidal.com')) return null;
        pathname = parsed.pathname;
      } catch {
        return null;
      }
    } else if (trimmed.startsWith('/')) {
      pathname = trimmed.split(/[?#]/)[0];
    } else if (trimmed.includes('/playlist/')) {
      pathname = trimmed.split(/[?#]/)[0];
    } else {
      return null;
    }

    const match = pathname.match(/\/playlist\/([^/?#]+)/i);
    if (!match) return null;
    const rawId = match[1].trim();
    if (!rawId) return null;
    if (UUID_RE.test(rawId)) return rawId.toLowerCase();
    if (RESERVED_PLAYLIST_SLUGS.has(rawId.toLowerCase())) return null;
    if (/^[A-Za-z0-9_-]{8,64}$/.test(rawId)) return rawId;
    return null;
  }

  function extractTidalOrigin(value) {
    if (typeof value !== 'string' || !value.trim()) return null;
    try {
      const parsed = new URL(value.trim());
      if (parsed.protocol === 'https:' && /^(listen\.)?tidal\.com$/i.test(parsed.hostname)) {
        return parsed.origin;
      }
    } catch {
      // Ignore malformed URLs or origins.
    }
    return null;
  }

  function canonicalPlaylistUrl(id, origin) {
    const base = extractTidalOrigin(origin) || TIDAL_ORIGIN;
    return `${base}/playlist/${id}`;
  }

  function cleanText(value) {
    if (typeof value !== 'string') return '';
    return value.replace(/\s+/g, ' ').trim();
  }

  function isJunkPlaylistName(name) {
    const cleaned = cleanText(name);
    if (!cleaned) return true;
    const lower = cleaned.toLowerCase();
    if (JUNK_PLAYLIST_NAMES.has(lower)) return true;
    if (/^\d+\s*(tracks?|songs?|videos?|items?)$/i.test(cleaned)) return true;
    if (/^\d{1,2}:\d{2}(?::\d{2})?$/.test(cleaned)) return true;
    return false;
  }

  function normalizePlaylistEntry(entry, preferredOrigin) {
    if (!entry || typeof entry !== 'object') return null;
    const id = extractPlaylistId(entry.id || '') || extractPlaylistId(entry.url || '');
    if (!id) return null;
    const name = cleanText(entry.name || '');
    if (isJunkPlaylistName(name)) return null;
    const artwork = isHttpsUrl(entry.artwork) ? entry.artwork.trim() : null;
    const origin = extractTidalOrigin(preferredOrigin) || extractTidalOrigin(entry.url);
    return {
      id,
      name,
      url: canonicalPlaylistUrl(id, origin),
      artwork,
    };
  }

  function mergePlaylists(cachedList, freshList, maxCount = MAX_CACHED_PLAYLISTS) {
    const byId = new Map();
    const order = [];

    const upsert = (raw, isFresh) => {
      const item = normalizePlaylistEntry(raw);
      if (!item) return;
      const key = item.id.toLowerCase();
      const existing = byId.get(key);
      if (!existing) {
        byId.set(key, item);
        order.push(key);
        return;
      }
      if (isFresh) {
        byId.set(key, {
          id: item.id,
          name: item.name || existing.name,
          url: item.url,
          artwork: item.artwork || existing.artwork || null,
        });
      } else {
        byId.set(key, {
          id: existing.id,
          name: existing.name || item.name,
          url: existing.url,
          artwork: existing.artwork || item.artwork || null,
        });
      }
    };

    if (Array.isArray(freshList)) {
      for (const item of freshList) upsert(item, true);
    }
    if (Array.isArray(cachedList)) {
      for (const item of cachedList) upsert(item, false);
    }

    return order.slice(0, maxCount).map((key) => byId.get(key));
  }

  function isButtonInteractive(button, getComputedStyleFn) {
    if (!button) return false;
    if (button.disabled) return false;
    if (typeof button.getAttribute === 'function' && button.getAttribute('aria-disabled') === 'true') {
      return false;
    }
    if (button.style && (button.style.display === 'none' || button.style.visibility === 'hidden')) {
      return false;
    }
    if (typeof getComputedStyleFn === 'function') {
      try {
        const cs = getComputedStyleFn(button);
        if (
          cs &&
          (cs.display === 'none' ||
            cs.visibility === 'hidden' ||
            cs.pointerEvents === 'none' ||
            cs.opacity === '0')
        ) {
          return false;
        }
      } catch {
        // Ignore computed style errors in non-DOM test harnesses.
      }
    }
    if (typeof button.getClientRects === 'function') {
      const rects = button.getClientRects();
      if (!rects || rects.length === 0) return false;
      let hasArea = false;
      for (const rect of rects) {
        if (!rect || (typeof rect.width === 'number' && typeof rect.height === 'number' && rect.width > 0 && rect.height > 0)) {
          hasArea = true;
          break;
        }
      }
      if (!hasArea) return false;
    }
    return true;
  }

  function isShuffleActive(button) {
    if (!button) return false;
    const getAttr = (name) => (typeof button.getAttribute === 'function' ? button.getAttribute(name) : null);

    const ariaPressed = getAttr('aria-pressed');
    if (ariaPressed === 'true') return true;
    if (ariaPressed === 'false') return false;

    const ariaChecked = getAttr('aria-checked');
    if (ariaChecked === 'true') return true;
    if (ariaChecked === 'false') return false;

    for (const attr of ['data-test-active', 'data-active', 'data-test-shuffle-active']) {
      const val = getAttr(attr);
      if (val === 'true') return true;
      if (val === 'false') return false;
    }

    const label = `${getAttr('aria-label') || ''} ${getAttr('title') || ''}`;
    if (/\b(?:disable|turn off|deactivate)\s+shuffle\b/i.test(label) || /\bshuffle\s*[:\-]?\s*on\b/i.test(label)) {
      return true;
    }

    const className = typeof button.className === 'string'
      ? button.className
      : (button.classList ? [...button.classList].join(' ') : '');
    if (className) {
      const tokens = className.split(/\s+/).filter(Boolean);
      for (const token of tokens) {
        if (/(?:^|[-_])(inactive|disabled|unselected)(?:$|[-_])/i.test(token)) continue;
        if (/(?:^|[-_])(active|selected|checked|enabled)(?:$|[-_])/i.test(token)) {
          return true;
        }
      }
    }
    return false;
  }

  function createTidalProvider(env = {}) {
    const getDoc = () => env.document || rootScope.document;
    const getLoc = () => env.location || rootScope.location;
    const getNav = () => env.navigator || rootScope.navigator;
    const getStorage = () => (env.sessionStorage !== undefined ? env.sessionStorage : rootScope.sessionStorage);
    const getObserverCtor = () => (env.MutationObserver !== undefined ? env.MutationObserver : rootScope.MutationObserver);
    const getComputedStyleFn = env.getComputedStyle !== undefined
      ? env.getComputedStyle
      : (typeof rootScope.getComputedStyle === 'function' ? rootScope.getComputedStyle.bind(rootScope) : null);
    const setTimer = env.setTimeout || rootScope.setTimeout.bind(rootScope);
    const clearTimer = env.clearTimeout || rootScope.clearTimeout.bind(rootScope);
    const setIntervalFn = env.setInterval || rootScope.setInterval.bind(rootScope);
    const clearIntervalFn = env.clearInterval || rootScope.clearInterval.bind(rootScope);
    const now = env.now || (() => Date.now());

    let activeObserver = null;
    let activePollId = null;
    let activeTimeoutId = null;
    let pendingNavigation = null;

    function isElementInteractive(button) {
      return isButtonInteractive(button, getComputedStyleFn);
    }

    function getCurrentOrigin() {
      const loc = getLoc();
      if (!loc) return TIDAL_ORIGIN;
      return extractTidalOrigin(loc.origin) || extractTidalOrigin(loc.href) || TIDAL_ORIGIN;
    }

    function stopPendingWatchers() {
      if (activeObserver) {
        try {
          activeObserver.disconnect();
        } catch {
          // Ignore observer disconnect errors.
        }
        activeObserver = null;
      }
      if (activePollId !== null) {
        clearIntervalFn(activePollId);
        activePollId = null;
      }
      if (activeTimeoutId !== null) {
        clearTimer(activeTimeoutId);
        activeTimeoutId = null;
      }
    }

    function readSessionJson(key) {
      try {
        const storage = getStorage();
        if (!storage) return null;
        const raw = storage.getItem(key);
        if (!raw) return null;
        return JSON.parse(raw);
      } catch {
        return null;
      }
    }

    function writeSessionJson(key, value) {
      try {
        const storage = getStorage();
        if (!storage) return;
        storage.setItem(key, JSON.stringify(value));
      } catch {
        // Ignore storage quota / privacy errors.
      }
    }

    function removeSessionKey(key) {
      try {
        const storage = getStorage();
        if (!storage) return;
        storage.removeItem(key);
      } catch {
        // Ignore storage errors.
      }
    }

    function getActivePlaylistId() {
      const loc = getLoc();
      if (!loc) return null;
      return extractPlaylistId(loc.pathname || loc.href || '');
    }

    function findControlButton(root, selectors) {
      if (!root || typeof root.querySelectorAll !== 'function') return null;
      for (const selector of selectors) {
        const matches = [...root.querySelectorAll(selector)];
        for (const el of matches) {
          const button = typeof el.closest === 'function'
            ? (el.closest('button') || (el.tagName === 'BUTTON' ? el : null))
            : el;
          if (isElementInteractive(button)) return button;
        }
      }
      return null;
    }

    function controls() {
      const doc = getDoc();
      const nav = getNav();
      const footerRoot = doc?.querySelector?.('#footerPlayer')
        || doc?.querySelector?.('[data-test="footer-player"]')
        || doc;

      const pause = findControlButton(footerRoot, ['[data-test="pause"]']);
      const play = findControlButton(footerRoot, ['[data-test="play"]']);
      const prev = findControlButton(footerRoot, ['[data-test="previous"]', '[data-test="prev"]']);
      const next = findControlButton(footerRoot, ['[data-test="next"]']);
      const shuffleBtn = findControlButton(footerRoot, ['[data-test="shuffle"]']);

      const playing = pause
        ? true
        : (play ? false : nav?.mediaSession?.playbackState === 'playing');

      return {
        playing,
        shuffle: isShuffleActive(shuffleBtn),
        toggle: pause || play,
        prev,
        next,
        shuffleButton: shuffleBtn,
      };
    }

    function readAlbumArt() {
      const nav = getNav();
      const doc = getDoc();

      const fromSession = selectBestArtwork(nav?.mediaSession?.metadata?.artwork);
      if (fromSession) return fromSession;

      const selectorGroups = [
        '[data-test="current-media-imagery"] img',
        '#footerPlayer img',
        '[data-test="footer-player"] img',
      ];
      for (const selector of selectorGroups) {
        const imgs = doc?.querySelectorAll ? [...doc.querySelectorAll(selector)] : [];
        let bestUrl = null;
        let bestArea = -1;
        for (const img of imgs) {
          const url = getImageUrl(img);
          if (!url) continue;
          const area = parseImageArea('', url);
          if (bestUrl === null || area > bestArea) {
            bestUrl = url;
            bestArea = area;
          }
        }
        if (bestUrl) return bestUrl;
      }
      return null;
    }

    function extractNameFromAnchor(anchor, playlistId) {
      if (!anchor) return '';
      const titleChildSelectors = [
        '[data-test="grid-item-detail-text-title"]',
        '[data-test*="playlist-title"]',
        '[data-test*="title"]',
        '[class*="title"]',
        'span',
        'p',
      ];
      if (typeof anchor.querySelector === 'function') {
        for (const sel of titleChildSelectors) {
          const el = anchor.querySelector(sel);
          const text = cleanText(el?.textContent || '');
          if (!isJunkPlaylistName(text)) return text;
        }
      }

      const attrTitle = typeof anchor.getAttribute === 'function' ? cleanText(anchor.getAttribute('title') || '') : '';
      if (!isJunkPlaylistName(attrTitle)) return attrTitle;

      const ariaLabel = typeof anchor.getAttribute === 'function' ? cleanText(anchor.getAttribute('aria-label') || '') : '';
      if (!isJunkPlaylistName(ariaLabel)) return ariaLabel;

      const ownText = cleanText(anchor.textContent || '');
      if (!isJunkPlaylistName(ownText)) return ownText;

      if (typeof anchor.closest === 'function') {
        const container = anchor.closest('[data-test="grid-item"], [role="listitem"], li, article, [class*="card"]');
        if (container && typeof container.querySelectorAll === 'function') {
          const links = [...container.querySelectorAll('a[href*="/playlist/"]')];
          const distinctIds = new Set(links.map((l) => extractPlaylistId(l.getAttribute?.('href') || l.href || '')).filter(Boolean));
          if (distinctIds.size <= 1 && (!distinctIds.size || distinctIds.has(playlistId))) {
            for (const sel of ['[data-test="grid-item-detail-text-title"]', '[data-test*="title"]', '[class*="title"]']) {
              const titleEl = container.querySelector(sel);
              const text = cleanText(titleEl?.textContent || '');
              if (!isJunkPlaylistName(text)) return text;
            }
          }
        }
      }
      return '';
    }

    function extractArtworkFromAnchor(anchor, playlistId) {
      if (!anchor) return null;
      if (typeof anchor.querySelector === 'function') {
        const directImg = anchor.querySelector('img');
        const directUrl = getImageUrl(directImg);
        if (directUrl) return directUrl;
      }
      if (typeof anchor.closest === 'function') {
        const container = anchor.closest('[data-test="grid-item"], [role="listitem"], li, article, [class*="card"]');
        if (container && typeof container.querySelectorAll === 'function') {
          const links = [...container.querySelectorAll('a[href*="/playlist/"]')];
          const distinctIds = new Set(links.map((l) => extractPlaylistId(l.getAttribute?.('href') || l.href || '')).filter(Boolean));
          if (distinctIds.size <= 1 && (!distinctIds.size || distinctIds.has(playlistId))) {
            const containerImg = container.querySelector('img');
            const url = getImageUrl(containerImg);
            if (url) return url;
          }
        }
      }
      return null;
    }

    function scrapePlaylistsFromDom() {
      const doc = getDoc();
      if (!doc || typeof doc.querySelectorAll !== 'function') return [];

      const byId = new Map();
      const order = [];

      const record = (id, name, artwork) => {
        if (!id) return;
        const key = id.toLowerCase();
        const cleanedName = isJunkPlaylistName(name) ? '' : cleanText(name);
        const validArt = isHttpsUrl(artwork) ? artwork.trim() : null;
        const existing = byId.get(key);
        if (!existing) {
          byId.set(key, {
            id,
            name: cleanedName,
            url: canonicalPlaylistUrl(id, getCurrentOrigin()),
            artwork: validArt,
          });
          order.push(key);
        } else {
          if (!existing.name && cleanedName) existing.name = cleanedName;
          if (!existing.artwork && validArt) existing.artwork = validArt;
        }
      };

      const anchors = [...doc.querySelectorAll('a[href*="/playlist/"]')];
      for (const anchor of anchors) {
        const rawHref = typeof anchor.getAttribute === 'function'
          ? (anchor.getAttribute('href') || anchor.href || '')
          : (anchor.href || '');
        const id = extractPlaylistId(rawHref);
        if (!id) continue;
        const name = extractNameFromAnchor(anchor, id);
        const artwork = extractArtworkFromAnchor(anchor, id);
        record(id, name, artwork);
      }

      const activeId = getActivePlaylistId();
      if (activeId) {
        const headerTitleEl = doc.querySelector?.('[data-test="playlist-title"], [data-test="header-title"], main h1, h1');
        const headerName = cleanText(headerTitleEl?.textContent || '');
        const headerImgEl = doc.querySelector?.('[data-test="playlist-image"] img, [data-test="header-image"] img, [data-test="playlist-header"] img, main header img');
        const headerArt = getImageUrl(headerImgEl);
        if (!isJunkPlaylistName(headerName) || headerArt) {
          record(activeId, headerName, headerArt);
        }
      }

      return order
        .map((key) => byId.get(key))
        .filter((entry) => entry && !isJunkPlaylistName(entry.name));
    }

    function readPlaylists() {
      const fresh = scrapePlaylistsFromDom();
      const cached = readSessionJson(PLAYLIST_CACHE_KEY);
      const merged = mergePlaylists(Array.isArray(cached) ? cached : [], fresh);
      if (merged.length > 0) {
        writeSessionJson(PLAYLIST_CACHE_KEY, merged);
      }
      return merged;
    }

    function read() {
      const doc = getDoc();
      const nav = getNav();
      const metadata = nav?.mediaSession?.metadata;

      const titleEl = doc?.querySelector?.(
        '[data-test="track-info"] [class*="titleContainer"], [data-test^="footer-track-title"], #footerPlayer [data-test="track-title"]'
      );
      const artistEls = doc?.querySelectorAll?.(
        '#footerPlayer [data-test^="grid-item-detail-text-title-artist"], [data-test="track-info"] [data-test*="artist"], #footerPlayer [data-test="footer-track-artist"]'
      ) || [];

      const artistNames = [];
      for (const el of [...artistEls]) {
        const text = cleanText(el?.textContent || '');
        if (text && !artistNames.includes(text)) {
          artistNames.push(text);
        }
      }

      const ctrl = controls();
      const playlists = readPlaylists();

      return {
        provider: 'TIDAL',
        title: cleanText(titleEl?.textContent || '') || cleanText(metadata?.title || ''),
        artist: artistNames.join(', ') || cleanText(metadata?.artist || ''),
        albumArt: readAlbumArt(),
        playing: ctrl.playing,
        shuffle: ctrl.shuffle,
        toggle: Boolean(ctrl.toggle),
        prev: Boolean(ctrl.prev),
        next: Boolean(ctrl.next),
        canShuffle: Boolean(ctrl.shuffleButton),
        activePlaylistId: getActivePlaylistId(),
        playlists,
      };
    }

    function isInsideNonMainChrome(element) {
      if (!element || typeof element.closest !== 'function') return false;
      return Boolean(element.closest('#footerPlayer, [data-test="footer-player"], nav, aside'));
    }

    function isToggleButton(button) {
      if (!button || typeof button.getAttribute !== 'function') return false;
      return button.getAttribute('aria-pressed') !== null || button.getAttribute('aria-checked') !== null;
    }

    function getPlaylistActionScopes(doc) {
      const scopes = [];
      const seen = new Set();
      const add = (el) => {
        if (el && !seen.has(el) && typeof el.querySelectorAll === 'function') {
          seen.add(el);
          scopes.push(el);
        }
      };

      // Priority order: dedicated playlist header, then main content region.
      // Never lock solely to [data-test="header"] (top app bar on tidal.com), and
      // only fall back to the full document when no content region exists at all.
      add(doc.querySelector?.('[data-test="playlist-header"]'));
      add(doc.querySelector?.('main'));
      add(doc.querySelector?.('[role="main"]'));
      if (scopes.length === 0) {
        add(doc);
      }
      return scopes;
    }

    function readMainContentSignature() {
      const doc = getDoc();
      if (!doc || typeof doc.querySelector !== 'function') return '';
      const mainEl = doc.querySelector('[data-test="playlist-header"], main, [role="main"]');
      if (!mainEl) return '';
      const textPart = cleanText(mainEl.textContent || '').slice(0, 256);
      const img = typeof mainEl.querySelector === 'function' ? mainEl.querySelector('img') : null;
      const imgUrl = getImageUrl(img) || '';
      return `${textPart}|${imgUrl}`;
    }

    function findPlaylistActionButton(wantShuffle) {
      const doc = getDoc();
      if (!doc || typeof doc.querySelectorAll !== 'function') return null;

      const scopes = getPlaylistActionScopes(doc);
      const pickFirstIn = (scope, selectors, rejectToggle = false) => {
        for (const selector of selectors) {
          const elements = [...scope.querySelectorAll(selector)];
          for (const el of elements) {
            const btn = typeof el.closest === 'function'
              ? (el.closest('button') || (el.tagName === 'BUTTON' ? el : null))
              : el;
            if (!btn || isInsideNonMainChrome(btn)) continue;
            if (rejectToggle && isToggleButton(btn)) continue;
            if (isElementInteractive(btn)) return btn;
          }
        }
        return null;
      };

      const pickByLabelIn = (scope, pattern, rejectToggle = false) => {
        const buttons = [...scope.querySelectorAll('button')];
        for (const btn of buttons) {
          if (isInsideNonMainChrome(btn) || !isElementInteractive(btn)) continue;
          if (rejectToggle && isToggleButton(btn)) continue;
          const aria = typeof btn.getAttribute === 'function' ? cleanText(btn.getAttribute('aria-label') || '') : '';
          const text = cleanText(btn.textContent || '');
          if (pattern.test(aria) || pattern.test(text)) {
            return btn;
          }
        }
        return null;
      };

      const shuffleSelectors = [
        '[data-test="shuffle-all"]',
        '[data-test="playlist-shuffle"]',
        '[data-test="shuffle-play"]',
        '[data-test="shuffle-button"]',
      ];
      const playSelectors = [
        '[data-test="play-all"]',
        '[data-test="playlist-play"]',
        '[data-test="play-button"]',
        '[data-test="play"]',
      ];

      for (const scope of scopes) {
        if (wantShuffle) {
          const shuffleBtn = pickFirstIn(scope, shuffleSelectors, true)
            || pickByLabelIn(scope, /^shuffle(?:\s+(?:play|all|playlist|tracks|all\s+tracks))?$/i, true);
          if (shuffleBtn) return { button: shuffleBtn, kind: 'shuffle' };
        }

        const playBtn = pickFirstIn(scope, playSelectors, false)
          || pickByLabelIn(scope, /^play(?:\s+(?:all|playlist))?$/i, false);
        if (playBtn) return { button: playBtn, kind: 'play' };
      }

      return null;
    }

    function triggerPlaylistButton(found, wantShuffle) {
      if (!found || !found.button) return false;
      found.button.click();
      if (wantShuffle && found.kind !== 'shuffle') {
        const ctrl = controls();
        if (ctrl.shuffleButton && !ctrl.shuffle) {
          ctrl.shuffleButton.click();
        }
      }
      return true;
    }

    function tryFulfillPendingIntent() {
      const intent = readSessionJson(PENDING_PLAY_KEY);
      if (!intent || !intent.playlistId) {
        pendingNavigation = null;
        stopPendingWatchers();
        return false;
      }
      if (typeof intent.expiresAt === 'number' && now() > intent.expiresAt) {
        pendingNavigation = null;
        removeSessionKey(PENDING_PLAY_KEY);
        stopPendingWatchers();
        return false;
      }
      const activeId = getActivePlaylistId();
      if (!activeId || activeId.toLowerCase() !== String(intent.playlistId).toLowerCase()) {
        return false;
      }
      const found = findPlaylistActionButton(Boolean(intent.shuffle));
      if (!found) return false;

      const targetLower = String(intent.playlistId).toLowerCase();
      if (pendingNavigation && pendingNavigation.targetId === targetLower) {
        const prevBtn = pendingNavigation.previousButton;
        const btnReplaced = !prevBtn || found.button !== prevBtn || prevBtn.isConnected === false;
        if (!btnReplaced) {
          const currentSig = readMainContentSignature();
          const sigChanged = Boolean(pendingNavigation.previousSignature)
            && currentSig !== pendingNavigation.previousSignature;
          if (!sigChanged) {
            return false;
          }
        }
      }

      pendingNavigation = null;
      removeSessionKey(PENDING_PLAY_KEY);
      stopPendingWatchers();
      return triggerPlaylistButton(found, Boolean(intent.shuffle));
    }

    function checkPendingPlayIntent() {
      const intent = readSessionJson(PENDING_PLAY_KEY);
      if (!intent || !intent.playlistId) {
        pendingNavigation = null;
        stopPendingWatchers();
        return false;
      }
      if (typeof intent.expiresAt === 'number' && now() > intent.expiresAt) {
        pendingNavigation = null;
        removeSessionKey(PENDING_PLAY_KEY);
        stopPendingWatchers();
        return false;
      }
      if (tryFulfillPendingIntent()) {
        return true;
      }

      stopPendingWatchers();
      const remaining = Math.max(0, (intent.expiresAt || now() + PENDING_PLAY_TTL_MS) - now());
      const doc = getDoc();
      const ObserverCtor = getObserverCtor();
      const observeRoot = doc?.documentElement || doc?.body;

      if (typeof ObserverCtor === 'function' && observeRoot) {
        try {
          activeObserver = new ObserverCtor(() => {
            tryFulfillPendingIntent();
          });
          activeObserver.observe(observeRoot, { childList: true, subtree: true, attributes: true });
        } catch {
          activeObserver = null;
        }
      }

      activePollId = setIntervalFn(() => {
        tryFulfillPendingIntent();
      }, PENDING_POLL_MS);

      activeTimeoutId = setTimer(() => {
        pendingNavigation = null;
        removeSessionKey(PENDING_PLAY_KEY);
        stopPendingWatchers();
      }, remaining);

      return false;
    }

    function resolvePlaylistTarget(command) {
      const playlists = readPlaylists();
      const requestedId = extractPlaylistId(command.playlistId || '') || extractPlaylistId(command.playlistUrl || '');
      const requestedUrl = typeof command.playlistUrl === 'string' ? command.playlistUrl.trim() : '';
      const requestedName = cleanText(command.playlistName || '').toLowerCase();

      let matched = null;
      if (requestedId) {
        matched = playlists.find((p) => p.id.toLowerCase() === requestedId.toLowerCase()) || null;
      }
      if (!matched && requestedUrl) {
        const urlId = extractPlaylistId(requestedUrl);
        if (urlId) {
          matched = playlists.find((p) => p.id.toLowerCase() === urlId.toLowerCase()) || null;
        }
      }
      if (!matched && requestedName) {
        matched = playlists.find((p) => p.name.toLowerCase() === requestedName) || null;
      }

      const id = matched?.id || requestedId || extractPlaylistId(requestedUrl);
      const url = id
        ? canonicalPlaylistUrl(id, getCurrentOrigin())
        : (isHttpsUrl(requestedUrl) ? requestedUrl : null);
      if (!id || !url) return null;
      return { id, url, matched };
    }

    function findPlaylistLink(playlistId) {
      const doc = getDoc();
      if (!doc || typeof doc.querySelectorAll !== 'function') return null;
      const anchors = [...doc.querySelectorAll('a[href*="/playlist/"]')];
      const lowerId = playlistId.toLowerCase();
      return anchors.find((anchor) => {
        const href = typeof anchor.getAttribute === 'function'
          ? (anchor.getAttribute('href') || anchor.href || '')
          : (anchor.href || '');
        const id = extractPlaylistId(href);
        return id && id.toLowerCase() === lowerId;
      }) || null;
    }

    function runPlayPlaylist(command) {
      const target = resolvePlaylistTarget(command);
      if (!target) {
        return { ok: false, reason: 'playlist-not-found' };
      }

      const wantShuffle = command.shuffle === true;
      const activeId = getActivePlaylistId();
      if (activeId && activeId.toLowerCase() === target.id.toLowerCase()) {
        const found = findPlaylistActionButton(wantShuffle);
        if (found) {
          pendingNavigation = null;
          removeSessionKey(PENDING_PLAY_KEY);
          stopPendingWatchers();
          triggerPlaylistButton(found, wantShuffle);
          return { ok: true, immediate: true, playlistId: target.id };
        }
      }

      const targetName = cleanText(target.matched?.name || command.playlistName || '');
      if (!activeId || activeId.toLowerCase() !== target.id.toLowerCase()) {
        const previousFound = findPlaylistActionButton(wantShuffle) || findPlaylistActionButton(false);
        pendingNavigation = {
          targetId: target.id.toLowerCase(),
          targetName: targetName.toLowerCase(),
          previousButton: previousFound ? previousFound.button : null,
          previousSignature: readMainContentSignature(),
        };
      } else {
        pendingNavigation = null;
      }

      writeSessionJson(PENDING_PLAY_KEY, {
        playlistId: target.id,
        playlistName: targetName,
        playlistUrl: target.url,
        shuffle: wantShuffle,
        expiresAt: now() + PENDING_PLAY_TTL_MS,
      });
      checkPendingPlayIntent();

      if (!activeId || activeId.toLowerCase() !== target.id.toLowerCase()) {
        const link = findPlaylistLink(target.id);
        if (link && typeof link.click === 'function') {
          link.click();
        } else {
          const loc = getLoc();
          if (loc && typeof loc.assign === 'function') {
            loc.assign(target.url);
          } else if (loc) {
            loc.href = target.url;
          }
        }
      }

      return { ok: true, navigating: true, playlistId: target.id, playlistUrl: target.url };
    }

    function runRefreshPlaylists() {
      const doc = getDoc();
      let playlists = readPlaylists();
      if (playlists.length === 0 && doc && typeof doc.querySelectorAll === 'function') {
        const navButtons = [...doc.querySelectorAll('nav button[aria-expanded="false"], aside button[aria-expanded="false"]')];
        const toggleBtn = navButtons.find((btn) => {
          if (!isElementInteractive(btn)) return false;
          const label = `${btn.getAttribute?.('aria-label') || ''} ${btn.textContent || ''}`;
          return /\bplaylists?\b/i.test(label);
        });
        if (toggleBtn && typeof toggleBtn.click === 'function') {
          toggleBtn.click();
          playlists = readPlaylists();
        }
      }
      return { ok: true, count: playlists.length, state: read() };
    }

    function run(commandInput) {
      const command = typeof commandInput === 'string'
        ? { action: commandInput }
        : (commandInput && typeof commandInput === 'object' ? commandInput : null);
      if (!command || typeof command.action !== 'string') {
        return { ok: false, reason: 'invalid-command' };
      }

      const ctrl = controls();
      switch (command.action) {
        case 'toggle':
          if (!ctrl.toggle) return { ok: false, reason: 'control-unavailable' };
          ctrl.toggle.click();
          return { ok: true };
        case 'prev':
          if (!ctrl.prev) return { ok: false, reason: 'control-unavailable' };
          ctrl.prev.click();
          return { ok: true };
        case 'next':
          if (!ctrl.next) return { ok: false, reason: 'control-unavailable' };
          ctrl.next.click();
          return { ok: true };
        case 'shuffle':
          if (!ctrl.shuffleButton) return { ok: false, reason: 'control-unavailable' };
          if (typeof command.shuffle === 'boolean') {
            if (ctrl.shuffle === command.shuffle) {
              return { ok: true, changed: false, shuffle: ctrl.shuffle };
            }
            ctrl.shuffleButton.click();
            return { ok: true, changed: true, shuffle: command.shuffle };
          }
          ctrl.shuffleButton.click();
          return { ok: true, changed: true, shuffle: !ctrl.shuffle };
        case 'play-playlist':
          return runPlayPlaylist(command);
        case 'refresh-playlists':
          return runRefreshPlaylists();
        default:
          return { ok: false, reason: 'unknown-action' };
      }
    }

    return {
      name: 'TIDAL',
      controls,
      read,
      run,
      checkPendingPlayIntent,
      cleanup() {
        pendingNavigation = null;
        stopPendingWatchers();
      },
    };
  }

  const defaultProvider = createTidalProvider();
  defaultProvider.createTidalProvider = createTidalProvider;
  defaultProvider.helpers = {
    isHttpsUrl,
    parseImageArea,
    bestUrlFromSrcset,
    selectBestArtwork,
    extractPlaylistId,
    canonicalPlaylistUrl,
    isJunkPlaylistName,
    normalizePlaylistEntry,
    mergePlaylists,
    isShuffleActive,
    PLAYLIST_CACHE_KEY,
    PENDING_PLAY_KEY,
  };

  rootScope.TidyfiProvider = defaultProvider;

  if (typeof module !== 'undefined' && module.exports) {
    module.exports = defaultProvider;
  }
})(typeof globalThis !== 'undefined' ? globalThis : this);
