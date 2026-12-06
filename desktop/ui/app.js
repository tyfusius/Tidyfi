(function () {
  "use strict";

  const HEIGHT_COMPACT = 118;
  const HEIGHT_PLAYLISTS = 430;
  const HEIGHT_ZONES = 540;

  const tauriCore = window.__TAURI__ && window.__TAURI__.core;
  const tauriEvent = window.__TAURI__ && window.__TAURI__.event;

  async function invoke(cmd, args) {
    if (!tauriCore || typeof tauriCore.invoke !== "function") {
      throw new Error("Tauri IPC is unavailable");
    }
    return tauriCore.invoke(cmd, args || {});
  }

  const state = {
    snapshot: null,
    config: null,
    pairingCode: "",
    activeDrawer: null, // null | "playlists" | "zones"
    playlistQuery: "",
    editingRuleId: null,
    editingRuleEnabled: true,
    pendingBindPlaylist: null,
    lastPlaylistsKey: "",
    lastDropdownKey: "",
    lastRulesKey: "",
    toastTimer: null,
  };

  const els = {
    statusDot: document.getElementById("status-dot"),
    topbarPill: document.getElementById("topbar-pill"),
    btnPlaylists: document.getElementById("btn-playlists"),
    playlistCountBadge: document.getElementById("playlist-count-badge"),
    btnZones: document.getElementById("btn-zones"),
    btnPin: document.getElementById("btn-pin"),
    btnCopyCode: document.getElementById("btn-copy-code"),
    btnClose: document.getElementById("btn-close"),

    albumArt: document.getElementById("album-art"),
    albumArtFallback: document.getElementById("album-art-fallback"),
    trackTitle: document.getElementById("track-title"),
    trackArtist: document.getElementById("track-artist"),
    providerPill: document.getElementById("provider-pill"),
    zonePill: document.getElementById("zone-pill"),

    btnShuffle: document.getElementById("btn-shuffle"),
    btnPrev: document.getElementById("btn-prev"),
    btnToggle: document.getElementById("btn-toggle"),
    iconPlay: document.getElementById("icon-play"),
    iconPause: document.getElementById("icon-pause"),
    btnNext: document.getElementById("btn-next"),

    toast: document.getElementById("toast"),

    drawerPlaylists: document.getElementById("drawer-playlists"),
    playlistSearch: document.getElementById("playlist-search"),
    btnRefreshPlaylists: document.getElementById("btn-refresh-playlists"),
    playlistList: document.getElementById("playlist-list"),

    drawerZones: document.getElementById("drawer-zones"),
    bridgeStatusText: document.getElementById("bridge-status-text"),
    pairingPreview: document.getElementById("pairing-preview"),
    btnCopyCodeDrawer: document.getElementById("btn-copy-code-drawer"),
    btnOpenTidal: document.getElementById("btn-open-tidal"),

    watcherFileBadge: document.getElementById("watcher-file-badge"),
    inputLogsDir: document.getElementById("input-logs-dir"),
    inputSvPath: document.getElementById("input-sv-path"),
    btnSavePaths: document.getElementById("btn-save-paths"),
    btnImportRules: document.getElementById("btn-import-rules"),
    btnSyncSv: document.getElementById("btn-sync-sv"),

    chkZoneTriggers: document.getElementById("chk-zone-triggers"),
    lastZoneSummary: document.getElementById("last-zone-summary"),
    formSimulate: document.getElementById("form-simulate"),
    simMatchType: document.getElementById("sim-match-type"),
    simValue: document.getElementById("sim-value"),

    ruleFormTitle: document.getElementById("rule-form-title"),
    btnRuleReset: document.getElementById("btn-rule-reset"),
    formZoneRule: document.getElementById("form-zone-rule"),
    ruleMatchType: document.getElementById("rule-match-type"),
    ruleMatchValue: document.getElementById("rule-match-value"),
    rulePlaylistSelect: document.getElementById("rule-playlist-select"),
    ruleShuffle: document.getElementById("rule-shuffle"),
    rulesCountText: document.getElementById("rules-count-text"),
    zoneRulesList: document.getElementById("zone-rules-list"),
  };

  function isSafeHttpsUrl(url) {
    return typeof url === "string" && /^https:\/\/[^\s]+$/i.test(url.trim());
  }

  function showToast(message, isError) {
    els.toast.textContent = message;
    els.toast.classList.toggle("error", Boolean(isError));
    els.toast.classList.remove("hidden");
    if (state.toastTimer) {
      clearTimeout(state.toastTimer);
    }
    state.toastTimer = setTimeout(function () {
      els.toast.classList.add("hidden");
    }, 2600);
  }

  function maskPairingCode(code) {
    if (!code || code.length < 12) return "••••••••";
    return code.slice(0, 6) + "••••••••" + code.slice(-6);
  }

  function setDrawer(nextDrawer) {
    state.activeDrawer = state.activeDrawer === nextDrawer ? null : nextDrawer;
    const showPlaylists = state.activeDrawer === "playlists";
    const showZones = state.activeDrawer === "zones";

    els.drawerPlaylists.classList.toggle("hidden", !showPlaylists);
    els.drawerZones.classList.toggle("hidden", !showZones);
    els.btnPlaylists.classList.toggle("active", showPlaylists);
    els.btnZones.classList.toggle("active", showZones);

    const targetHeight = showPlaylists
      ? HEIGHT_PLAYLISTS
      : showZones
        ? HEIGHT_ZONES
        : HEIGHT_COMPACT;

    invoke("set_window_height", { height: targetHeight }).catch(function () {});
  }

  function renderAlbumArt(url) {
    if (isSafeHttpsUrl(url)) {
      if (els.albumArt.dataset.loadedUrl !== url) {
        els.albumArt.dataset.loadedUrl = url;
        els.albumArt.src = url;
      }
      els.albumArt.classList.remove("hidden");
      els.albumArtFallback.classList.add("hidden");
    } else {
      els.albumArt.dataset.loadedUrl = "";
      els.albumArt.removeAttribute("src");
      els.albumArt.classList.add("hidden");
      els.albumArtFallback.classList.remove("hidden");
    }
  }

  els.albumArt.addEventListener("error", function () {
    els.albumArt.classList.add("hidden");
    els.albumArtFallback.classList.remove("hidden");
  });

  function renderPlaylists(snap) {
    const playlists = Array.isArray(snap.playlists) ? snap.playlists : [];
    const activeId = snap.connected && snap.state ? snap.state.activePlaylistId : null;
    const query = state.playlistQuery.trim().toLowerCase();

    if (playlists.length > 0) {
      els.playlistCountBadge.textContent = String(playlists.length);
      els.playlistCountBadge.classList.remove("hidden");
    } else {
      els.playlistCountBadge.classList.add("hidden");
    }

    const filtered = query
      ? playlists.filter(function (pl) {
          return (pl.name || "").toLowerCase().includes(query);
        })
      : playlists;

    const listKey = JSON.stringify([activeId || "", query, filtered]);
    if (listKey === state.lastPlaylistsKey) {
      return;
    }
    state.lastPlaylistsKey = listKey;

    els.playlistList.textContent = "";

    if (filtered.length === 0) {
      const empty = document.createElement("div");
      empty.className = "empty-state";
      empty.textContent =
        playlists.length === 0
          ? "No TIDAL playlists synced yet. Open listen.tidal.com and click Refresh."
          : "No playlists match your filter.";
      els.playlistList.appendChild(empty);
      return;
    }

    filtered.forEach(function (pl) {
      const row = document.createElement("div");
      row.className = "playlist-item" + (activeId && activeId === pl.id ? " active" : "");

      if (isSafeHttpsUrl(pl.artwork)) {
        const img = document.createElement("img");
        img.className = "playlist-thumb";
        img.src = pl.artwork;
        img.alt = "";
        img.referrerPolicy = "no-referrer";
        img.addEventListener("error", function () {
          img.replaceWith(createMonogram(pl.name));
        });
        row.appendChild(img);
      } else {
        row.appendChild(createMonogram(pl.name));
      }

      const info = document.createElement("div");
      info.className = "playlist-info";

      const name = document.createElement("div");
      name.className = "playlist-name";
      name.textContent = pl.name;

      const sub = document.createElement("div");
      sub.className = "playlist-sub";
      sub.textContent = activeId && activeId === pl.id ? "Active playlist" : "Click to play";

      info.appendChild(name);
      info.appendChild(sub);
      row.appendChild(info);

      const bindBtn = document.createElement("button");
      bindBtn.type = "button";
      bindBtn.className = "action-btn mini primary-gold";
      bindBtn.textContent = "Bind Zone";
      bindBtn.addEventListener("click", function (ev) {
        ev.stopPropagation();
        prefillZoneBind(pl);
      });
      row.appendChild(bindBtn);

      row.addEventListener("click", function () {
        invoke("play_playlist", {
          playlistId: pl.id,
          playlistUrl: pl.url,
          playlistName: pl.name,
          shuffle: null,
        })
          .then(function (nextSnap) {
            applySnapshot(nextSnap);
            showToast("Switching to " + pl.name);
          })
          .catch(function (err) {
            showToast(String(err), true);
          });
      });

      els.playlistList.appendChild(row);
    });
  }

  function createMonogram(name) {
    const div = document.createElement("div");
    div.className = "playlist-monogram";
    div.textContent = ((name || "?").trim().charAt(0) || "?").toUpperCase();
    return div;
  }

  function renderPlaylistDropdown(snap, force) {
    const playlists = Array.isArray(snap.playlists) ? snap.playlists : [];
    const dropdownKey = JSON.stringify([
      playlists.map(function (p) {
        return [p.id, p.name, p.url];
      }),
      state.pendingBindPlaylist || null,
    ]);
    if (!force && dropdownKey === state.lastDropdownKey) {
      return;
    }
    state.lastDropdownKey = dropdownKey;

    const currentValue =
      (state.pendingBindPlaylist && state.pendingBindPlaylist.id) ||
      els.rulePlaylistSelect.value;

    els.rulePlaylistSelect.textContent = "";

    const placeholder = document.createElement("option");
    placeholder.value = "";
    placeholder.textContent =
      playlists.length > 0
        ? "Select a TIDAL playlist..."
        : "Sync TIDAL playlists first...";
    els.rulePlaylistSelect.appendChild(placeholder);

    let foundCurrent = false;
    playlists.forEach(function (pl) {
      const opt = document.createElement("option");
      opt.value = pl.id;
      opt.textContent = pl.name;
      opt.dataset.url = pl.url;
      opt.dataset.name = pl.name;
      if (pl.id === currentValue) {
        foundCurrent = true;
      }
      els.rulePlaylistSelect.appendChild(opt);
    });

    if (state.pendingBindPlaylist && !foundCurrent) {
      const p = state.pendingBindPlaylist;
      const opt = document.createElement("option");
      opt.value = p.id;
      opt.textContent = p.name;
      opt.dataset.url = p.url;
      opt.dataset.name = p.name;
      els.rulePlaylistSelect.appendChild(opt);
      foundCurrent = true;
    }

    if (foundCurrent && currentValue) {
      els.rulePlaylistSelect.value = currentValue;
    }
  }

  function renderZoneRules(snap) {
    const rules = Array.isArray(snap.zoneRules) ? snap.zoneRules : [];
    els.rulesCountText.textContent =
      rules.length === 1 ? "1 rule" : String(rules.length) + " rules";

    const rulesKey = JSON.stringify(rules);
    if (rulesKey === state.lastRulesKey) {
      return;
    }
    state.lastRulesKey = rulesKey;

    els.zoneRulesList.textContent = "";

    if (rules.length === 0) {
      const empty = document.createElement("div");
      empty.className = "empty-state";
      empty.textContent = "No zone rules yet. Bind a zone above or import from Tidyfi.lua.";
      els.zoneRulesList.appendChild(empty);
      return;
    }

    rules.forEach(function (rule) {
      const row = document.createElement("div");
      row.className = "rule-row" + (rule.enabled ? "" : " disabled");

      const main = document.createElement("div");
      main.className = "rule-main";

      const top = document.createElement("div");
      top.className = "rule-top";

      const badge = document.createElement("span");
      badge.className = "type-badge";
      badge.textContent = rule.matchType;

      const val = document.createElement("span");
      val.className = "rule-value";
      val.textContent = rule.matchValue;

      top.appendChild(badge);
      top.appendChild(val);

      const target = document.createElement("div");
      target.className = "rule-target";
      target.textContent = rule.playlistName + (rule.shuffle ? " · Shuffle" : "");

      main.appendChild(top);
      main.appendChild(target);
      row.appendChild(main);

      const actions = document.createElement("div");
      actions.className = "rule-actions";

      const toggleBtn = document.createElement("button");
      toggleBtn.type = "button";
      toggleBtn.className = "action-btn mini secondary";
      toggleBtn.textContent = rule.enabled ? "On" : "Off";
      toggleBtn.title = "Enable or disable rule";
      toggleBtn.addEventListener("click", function () {
        invoke("upsert_zone_rule", {
          rule: {
            matchType: rule.matchType,
            matchValue: rule.matchValue,
            playlistId: rule.playlistId,
            playlistName: rule.playlistName,
            playlistUrl: rule.playlistUrl,
            shuffle: Boolean(rule.shuffle),
            enabled: !rule.enabled,
          },
        })
          .then(applySnapshot)
          .catch(function (err) {
            showToast(String(err), true);
          });
      });

      const editBtn = document.createElement("button");
      editBtn.type = "button";
      editBtn.className = "action-btn mini secondary";
      editBtn.textContent = "Edit";
      editBtn.addEventListener("click", function () {
        state.editingRuleId = rule.id;
        state.editingRuleEnabled = Boolean(rule.enabled);
        state.pendingBindPlaylist = {
          id: rule.playlistId,
          name: rule.playlistName,
          url: rule.playlistUrl,
        };
        els.ruleFormTitle.textContent = "Edit Zone Rule";
        els.btnRuleReset.classList.remove("hidden");
        els.ruleMatchType.value = rule.matchType;
        els.ruleMatchValue.value = rule.matchValue;
        els.ruleShuffle.checked = Boolean(rule.shuffle);
        if (state.snapshot) {
          renderPlaylistDropdown(state.snapshot, true);
        }
        els.ruleMatchValue.focus();
      });

      const delBtn = document.createElement("button");
      delBtn.type = "button";
      delBtn.className = "action-btn mini danger-ghost";
      delBtn.textContent = "Del";
      delBtn.addEventListener("click", function () {
        invoke("delete_zone_rule", { ruleId: rule.id })
          .then(function (nextSnap) {
            if (state.editingRuleId === rule.id) {
              resetRuleForm();
            }
            applySnapshot(nextSnap);
            showToast("Deleted rule " + rule.matchValue);
          })
          .catch(function (err) {
            showToast(String(err), true);
          });
      });

      actions.appendChild(toggleBtn);
      actions.appendChild(editBtn);
      actions.appendChild(delBtn);
      row.appendChild(actions);

      els.zoneRulesList.appendChild(row);
    });
  }

  function prefillZoneBind(playlist) {
    state.editingRuleId = null;
    state.editingRuleEnabled = true;
    state.pendingBindPlaylist = {
      id: playlist.id,
      name: playlist.name,
      url: playlist.url,
    };
    els.ruleFormTitle.textContent = "Bind Zone to " + playlist.name;
    els.btnRuleReset.classList.remove("hidden");
    if (state.snapshot) {
      renderPlaylistDropdown(state.snapshot, true);
      if (state.snapshot.lastZone && state.snapshot.lastZone.zoneName && !els.ruleMatchValue.value) {
        els.ruleMatchType.value = "zone";
        els.ruleMatchValue.value = state.snapshot.lastZone.zoneName;
      }
    }
    if (state.activeDrawer !== "zones") {
      setDrawer("zones");
    }
    els.ruleMatchValue.focus();
  }

  function resetRuleForm() {
    state.editingRuleId = null;
    state.editingRuleEnabled = true;
    state.pendingBindPlaylist = null;
    els.ruleFormTitle.textContent = "Bind Zone to Playlist";
    els.btnRuleReset.classList.add("hidden");
    els.ruleMatchType.value = "zone";
    els.ruleMatchValue.value = "";
    els.ruleShuffle.checked = true;
    if (state.snapshot) {
      renderPlaylistDropdown(state.snapshot, true);
    }
  }

  function applySnapshot(snap) {
    if (!snap) return;
    state.snapshot = snap;

    // Connection dot & header status
    els.statusDot.classList.toggle("connected", Boolean(snap.connected));
    els.statusDot.classList.toggle("stale", !snap.connected && Boolean(snap.stale));
    els.statusDot.classList.toggle("disconnected", !snap.connected && !snap.stale);

    const lastZoneLabel =
      snap.lastZone &&
      (snap.lastZone.zoneName ||
        snap.lastZone.subzoneName ||
        (snap.lastZone.instanceId ? "Instance #" + snap.lastZone.instanceId : null) ||
        (snap.lastZone.mapId ? "Map #" + snap.lastZone.mapId : null));

    if (snap.bridgeError) {
      els.topbarPill.textContent = "Bridge error";
      els.bridgeStatusText.textContent = snap.bridgeError;
    } else if (snap.connected) {
      els.topbarPill.textContent = lastZoneLabel ? "Zone: " + lastZoneLabel : "Connected";
      els.bridgeStatusText.textContent = snap.bridgeAddress + " · live";
    } else if (snap.stale) {
      els.topbarPill.textContent = "TIDAL paused / idle";
      els.bridgeStatusText.textContent = snap.bridgeAddress + " · waiting";
    } else {
      els.topbarPill.textContent = "Waiting for TIDAL";
      els.bridgeStatusText.textContent = snap.bridgeAddress + " · ready";
    }

    // Track info
    const ps = snap.state || {};
    if (snap.connected && (ps.title || ps.artist)) {
      els.trackTitle.textContent = ps.title || "Untitled Track";
      els.trackArtist.textContent = ps.artist || "Unknown Artist";
      renderAlbumArt(ps.albumArt);
    } else if (snap.connected) {
      els.trackTitle.textContent = "TIDAL Connected";
      els.trackArtist.textContent = "Pick a track or playlist to play";
      renderAlbumArt(null);
    } else {
      els.trackTitle.textContent = "Open TIDAL Web";
      els.trackArtist.textContent = "Pair browser extension with code";
      renderAlbumArt(null);
    }

    els.providerPill.textContent = ps.provider || "TIDAL";
    if (lastZoneLabel) {
      els.zonePill.textContent = lastZoneLabel;
      els.zonePill.classList.remove("hidden");
    } else {
      els.zonePill.classList.add("hidden");
    }

    // Transport buttons
    const canControl = Boolean(snap.connected);
    els.btnToggle.disabled = !canControl || ps.toggle === false;
    els.btnPrev.disabled = !canControl || ps.prev === false;
    els.btnNext.disabled = !canControl || ps.next === false;
    els.btnShuffle.disabled = !canControl || ps.canShuffle === false;
    els.btnShuffle.classList.toggle("active", Boolean(snap.connected && ps.shuffle));

    const isPlaying = Boolean(snap.connected && ps.playing);
    els.iconPlay.classList.toggle("hidden", isPlaying);
    els.iconPause.classList.toggle("hidden", !isPlaying);

    // Pin & zone triggers toggles
    els.btnPin.classList.toggle("active", Boolean(snap.alwaysOnTop));
    els.chkZoneTriggers.checked = Boolean(snap.zoneTriggersEnabled);

    // Watcher & last zone summary
    els.watcherFileBadge.textContent = snap.watcherFile
      ? "Watching " + snap.watcherFile
      : "No combat log attached";

    if (snap.lastZone) {
      const z = snap.lastZone;
      const where = lastZoneLabel || z.kind;
      els.lastZoneSummary.textContent = z.matchedPlaylistName
        ? where + " → " + z.matchedPlaylistName
        : where + " (no rule)";
    } else {
      els.lastZoneSummary.textContent = "No zone seen yet";
    }

    renderPlaylists(snap);
    renderPlaylistDropdown(snap);
    renderZoneRules(snap);
  }

  function applyConfig(cfg) {
    if (!cfg) return;
    state.config = cfg;
    state.pairingCode = cfg.pairingToken || "";
    els.pairingPreview.textContent = maskPairingCode(state.pairingCode);
    els.inputLogsDir.value = cfg.wowLogsDir || "";
    els.inputSvPath.value = cfg.wowSavedVarsPath || "";
  }

  function copyPairingCode() {
    invoke("copy_pairing_code")
      .then(function () {
        showToast("Pairing code copied to clipboard");
      })
      .catch(function (err) {
        showToast(String(err), true);
      });
  }

  // Wire UI events
  els.btnPlaylists.addEventListener("click", function () {
    setDrawer("playlists");
  });

  els.btnZones.addEventListener("click", function () {
    setDrawer("zones");
  });

  els.btnPin.addEventListener("click", function () {
    const next = !(state.snapshot && state.snapshot.alwaysOnTop);
    invoke("set_always_on_top", { enabled: next })
      .then(function (snap) {
        applySnapshot(snap);
        showToast(next ? "Pinned above WoW" : "Unpinned");
      })
      .catch(function (err) {
        showToast(String(err), true);
      });
  });

  els.btnCopyCode.addEventListener("click", copyPairingCode);
  els.btnCopyCodeDrawer.addEventListener("click", copyPairingCode);

  els.btnOpenTidal.addEventListener("click", function () {
    invoke("open_tidal").catch(function (err) {
      showToast(String(err), true);
    });
  });

  els.btnClose.addEventListener("click", function () {
    invoke("close_overlay").catch(function () {});
  });

  els.btnToggle.addEventListener("click", function () {
    invoke("send_command", { action: "toggle", shuffle: null })
      .then(applySnapshot)
      .catch(function (err) {
        showToast(String(err), true);
      });
  });

  els.btnPrev.addEventListener("click", function () {
    invoke("send_command", { action: "prev", shuffle: null })
      .then(applySnapshot)
      .catch(function (err) {
        showToast(String(err), true);
      });
  });

  els.btnNext.addEventListener("click", function () {
    invoke("send_command", { action: "next", shuffle: null })
      .then(applySnapshot)
      .catch(function (err) {
        showToast(String(err), true);
      });
  });

  els.btnShuffle.addEventListener("click", function () {
    const nextShuffle = !(state.snapshot && state.snapshot.state && state.snapshot.state.shuffle);
    invoke("send_command", { action: "shuffle", shuffle: nextShuffle })
      .then(applySnapshot)
      .catch(function (err) {
        showToast(String(err), true);
      });
  });

  els.playlistSearch.addEventListener("input", function () {
    state.playlistQuery = els.playlistSearch.value || "";
    if (state.snapshot) {
      renderPlaylists(state.snapshot);
    }
  });

  els.btnRefreshPlaylists.addEventListener("click", function () {
    invoke("refresh_playlists")
      .then(function (snap) {
        applySnapshot(snap);
        showToast("Requested playlist refresh from TIDAL");
      })
      .catch(function (err) {
        showToast(String(err), true);
      });
  });

  els.btnSavePaths.addEventListener("click", function () {
    invoke("save_wow_paths", {
      wowLogsDir: els.inputLogsDir.value,
      wowSavedVarsPath: els.inputSvPath.value,
    })
      .then(function (cfg) {
        applyConfig(cfg);
        showToast("Saved WoW Forever paths");
      })
      .catch(function (err) {
        showToast(String(err), true);
      });
  });

  els.btnImportRules.addEventListener("click", function () {
    invoke("import_saved_vars_rules")
      .then(function (res) {
        applySnapshot(res.snapshot);
        showToast("Imported " + res.importedCount + " rule(s) from Tidyfi.lua");
      })
      .catch(function (err) {
        showToast(String(err), true);
      });
  });

  els.btnSyncSv.addEventListener("click", function () {
    invoke("sync_saved_vars_now")
      .then(function (res) {
        showToast("Synced " + res.syncedCount + " playlist(s) to Tidyfi.lua");
      })
      .catch(function (err) {
        showToast(String(err), true);
      });
  });

  els.chkZoneTriggers.addEventListener("change", function () {
    invoke("set_zone_triggers_enabled", { enabled: els.chkZoneTriggers.checked })
      .then(function (snap) {
        applySnapshot(snap);
        showToast(
          els.chkZoneTriggers.checked ? "Auto-switch enabled" : "Auto-switch paused"
        );
      })
      .catch(function (err) {
        showToast(String(err), true);
      });
  });

  els.formSimulate.addEventListener("submit", function (ev) {
    ev.preventDefault();
    const val = (els.simValue.value || "").trim();
    if (!val) {
      showToast("Enter a zone name or ID to simulate", true);
      return;
    }
    invoke("test_zone_trigger", {
      matchType: els.simMatchType.value,
      value: val,
    })
      .then(function (evt) {
        if (evt.matchedPlaylistName) {
          showToast(
            evt.triggered
              ? "Matched! Queued " + evt.matchedPlaylistName
              : "Matched " + evt.matchedPlaylistName
          );
        } else {
          showToast("No zone rule matched \"" + val + "\"");
        }
      })
      .catch(function (err) {
        showToast(String(err), true);
      });
  });

  els.btnRuleReset.addEventListener("click", resetRuleForm);

  els.formZoneRule.addEventListener("submit", function (ev) {
    ev.preventDefault();
    const matchValue = (els.ruleMatchValue.value || "").trim();
    const selectedOpt =
      els.rulePlaylistSelect.options[els.rulePlaylistSelect.selectedIndex];
    const playlistId = selectedOpt ? selectedOpt.value : "";
    const playlistUrl = selectedOpt ? selectedOpt.dataset.url : "";
    const playlistName = selectedOpt ? selectedOpt.dataset.name : "";

    if (!matchValue || !playlistId || !playlistUrl) {
      showToast("Enter a zone value and choose a TIDAL playlist", true);
      return;
    }

    invoke("upsert_zone_rule", {
      rule: {
        previousRuleId: state.editingRuleId,
        matchType: els.ruleMatchType.value,
        matchValue: matchValue,
        playlistId: playlistId,
        playlistName: playlistName,
        playlistUrl: playlistUrl,
        shuffle: els.ruleShuffle.checked,
        enabled: state.editingRuleId ? state.editingRuleEnabled : true,
      },
    })
      .then(function (snap) {
        resetRuleForm();
        applySnapshot(snap);
        showToast("Saved rule for " + matchValue);
      })
      .catch(function (err) {
        showToast(String(err), true);
      });
  });

  async function init() {
    try {
      const results = await Promise.all([
        invoke("get_config"),
        invoke("get_snapshot"),
        invoke("get_pairing_code"),
      ]);
      applyConfig(results[0]);
      applySnapshot(results[1]);
      if (results[2]) {
        state.pairingCode = results[2];
        els.pairingPreview.textContent = maskPairingCode(state.pairingCode);
      }
    } catch (err) {
      showToast(String(err), true);
    }

    if (tauriEvent && typeof tauriEvent.listen === "function") {
      tauriEvent.listen("tidyfi://snapshot", function (event) {
        applySnapshot(event.payload);
      });
    }
  }

  init();
})();
