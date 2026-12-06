-- Offline WoW Forever 1.60.1.71139 test suite for Tidyfi.
-- Executed by tests/lua/run_lua_tests.py via lupa.

local M = {}

local function assert_eq(actual, expected, msg)
    if actual ~= expected then
        error(
            string.format(
                "%s\n  expected: %s\n  actual:   %s",
                msg or "assert_eq failed",
                tostring(expected),
                tostring(actual)
            ),
            2
        )
    end
end

local function assert_true(val, msg)
    if not val then
        error(msg or "expected truthy value", 2)
    end
end

local function assert_false(val, msg)
    if val then
        error(msg or "expected falsy value", 2)
    end
end

local function assert_contains(haystack, needle, msg)
    if type(haystack) ~= "string" or not haystack:find(needle, 1, true) then
        error(
            string.format(
                "%s\n  expected substring: %s\n  in string:          %s",
                msg or "assert_contains failed",
                tostring(needle),
                tostring(haystack)
            ),
            2
        )
    end
end

--------------------------------------------------------------------------------
-- Synthetic WoW Forever 1.60.1.71139 Environment Factory
--------------------------------------------------------------------------------

local RESTRICTED_EVENTS = {
    COMBAT_LOG_EVENT = true,
    COMBAT_LOG_EVENT_UNFILTERED = true,
    MINIMAP_PING = true,
}

local function createWoWSandbox(opts)
    opts = opts or {}

    local state = {
        calls = {},
        messages = {},
        frames = {},
        registeredEvents = {},
        settingsCategories = {},
        openedCategoryID = nil,
        combatLogEnabled = opts.initialCombatLog and true or false,
        combatLogSetCalls = {},
        inCombat = opts.inCombat and true or false,
        realZone = opts.realZone or "Stormwind City",
        zoneText = opts.zoneText or "Stormwind City",
        subZone = opts.subZone or "Trade District",
        instanceName = opts.instanceName or "Eastern Kingdoms",
        instanceType = opts.instanceType or "none",
        instanceID = opts.instanceID or 0,
        uiMapID = opts.uiMapID or 1453,
        mapInfo = opts.mapInfo or { name = "Stormwind City" },
        now = opts.now or 1700000000,
        secretValues = {},
        secretTables = {},
        inaccessibleTables = {},
    }

    local function recordCall(name)
        state.calls[name] = (state.calls[name] or 0) + 1
    end

    local function makeWidget(kind, name)
        local w = {
            _kind = kind,
            _name = name,
            _shown = true,
            _checked = false,
            _text = "",
            _scripts = {},
            _events = {},
            _point = { "TOPRIGHT", nil, "TOPRIGHT", -24, -24 },
            _size = { 100, 100 },
            _methodCalls = {},
        }

        local function logMethod(m)
            w._methodCalls[m] = (w._methodCalls[m] or 0) + 1
        end

        function w:Show()
            logMethod("Show")
            self._shown = true
        end
        function w:Hide()
            logMethod("Hide")
            self._shown = false
        end
        function w:IsShown()
            return self._shown
        end
        function w:SetSize(width, height)
            logMethod("SetSize")
            self._size = { width, height }
        end
        function w:SetWidth(width)
            self._size[1] = width
        end
        function w:SetHeight(height)
            self._size[2] = height
        end
        function w:ClearAllPoints()
            logMethod("ClearAllPoints")
        end
        function w:SetPoint(point, relTo, relPoint, x, y)
            logMethod("SetPoint")
            self._point = { point, relTo, relPoint, x or 0, y or 0 }
        end
        function w:SetAllPoints() end
        function w:GetPoint()
            return self._point[1], self._point[2], self._point[3], self._point[4], self._point[5]
        end
        function w:SetFrameStrata() end
        function w:SetClampedToScreen() end
        function w:SetMovable() end
        function w:EnableMouse() end
        function w:RegisterForDrag() end
        function w:StartMoving()
            logMethod("StartMoving")
        end
        function w:StopMovingOrSizing()
            logMethod("StopMovingOrSizing")
        end
        function w:SetAutoFocus() end
        function w:SetJustifyH() end
        function w:SetColorTexture() end
        function w:SetText(txt)
            self._text = txt or ""
        end
        function w:GetText()
            return self._text
        end
        function w:SetChecked(val)
            self._checked = val and true or false
        end
        function w:GetChecked()
            return self._checked
        end
        function w:SetScript(scriptName, fn)
            self._scripts[scriptName] = fn
        end
        function w:GetScript(scriptName)
            return self._scripts[scriptName]
        end
        function w:Click()
            if self._kind == "CheckButton" then
                self._checked = not self._checked
            end
            if self._scripts.OnClick then
                self._scripts.OnClick(self)
            end
        end
        function w:RegisterEvent(ev)
            if RESTRICTED_EVENTS[ev] then
                error("RESTRICTED EVENT REGISTERED: " .. tostring(ev), 2)
            end
            self._events[ev] = true
            state.registeredEvents[ev] = true
        end
        function w:UnregisterEvent(ev)
            self._events[ev] = nil
        end
        function w:CreateTexture()
            return makeWidget("Texture")
        end
        function w:CreateFontString()
            return makeWidget("FontString")
        end

        return w
    end

    -- Snapshot initial keys of Blizzard globals to verify zero frame mutation
    local uiParent = { _isUIParent = true }
    local chatFrame = {
        AddMessage = function(_, text)
            recordCall("DEFAULT_CHAT_FRAME:AddMessage")
            table.insert(state.messages, text)
        end,
    }

    local env
    env = {
        -- Standard Lua library
        assert = assert,
        error = error,
        ipairs = ipairs,
        math = math,
        next = next,
        pairs = pairs,
        pcall = pcall,
        select = select,
        setmetatable = setmetatable,
        getmetatable = getmetatable,
        string = string,
        table = table,
        tonumber = tonumber,
        tostring = tostring,
        type = type,
        print = function(msg)
            table.insert(state.messages, tostring(msg))
        end,

        -- WoW Globals
        UIParent = uiParent,
        DEFAULT_CHAT_FRAME = chatFrame,
        UISpecialFrames = {},
        SlashCmdList = {},
        TidyfiDB = opts.initialDB,

        time = function()
            recordCall("time")
            return state.now
        end,

        CreateFrame = function(frameType, name, parent, template)
            recordCall("CreateFrame")
            local f = makeWidget(frameType, name)
            table.insert(state.frames, f)
            if type(name) == "string" and name ~= "" then
                -- Only register named addon frames on env (matches WoW behavior)
                env[name] = f
            end
            return f
        end,

        GetRealZoneText = function()
            recordCall("GetRealZoneText")
            return state.realZone
        end,

        GetZoneText = function()
            recordCall("GetZoneText")
            return state.zoneText
        end,

        GetSubZoneText = function()
            recordCall("GetSubZoneText")
            return state.subZone
        end,

        GetInstanceInfo = function()
            recordCall("GetInstanceInfo")
            return state.instanceName, state.instanceType, 0, "", 0, 0, false, state.instanceID, 0, 0, false
        end,

        C_Map = {
            GetBestMapForUnit = function(unit)
                recordCall("C_Map.GetBestMapForUnit")
                assert_eq(unit, "player", "GetBestMapForUnit should query player")
                return state.uiMapID
            end,
            GetMapInfo = function(mapID)
                recordCall("C_Map.GetMapInfo")
                return state.mapInfo
            end,
        },

        LoggingCombat = function(enable)
            recordCall("LoggingCombat")
            if enable ~= nil then
                state.combatLogEnabled = enable and true or false
                table.insert(state.combatLogSetCalls, state.combatLogEnabled)
            end
            return state.combatLogEnabled
        end,

        InCombatLockdown = function()
            recordCall("InCombatLockdown")
            return state.inCombat
        end,

        issecretvalue = function(v)
            return state.secretValues[v] == true
        end,

        issecrettable = function(t)
            return state.secretTables[t] == true
        end,

        canaccesstable = function(t)
            return state.inaccessibleTables[t] ~= true
        end,

        Settings = {
            RegisterCanvasLayoutCategory = function(frame, name)
                recordCall("Settings.RegisterCanvasLayoutCategory")
                local cat = {
                    ID = "TIDYFI_CAT_" .. tostring(#state.settingsCategories + 1),
                    name = name,
                    frame = frame,
                    GetID = function(self)
                        return self.ID
                    end,
                }
                return cat
            end,
            RegisterAddOnCategory = function(category)
                recordCall("Settings.RegisterAddOnCategory")
                table.insert(state.settingsCategories, category)
            end,
            OpenToCategory = function(categoryID)
                recordCall("Settings.OpenToCategory")
                state.openedCategoryID = categoryID
            end,
        },
    }
    env._G = env

    local ns = {}

    local function loadAddon(tocFiles)
        for i = 1, #tocFiles do
            local path = tocFiles[i]
            local chunk, err = loadfile(path, "t", env)
            if not chunk then
                error("Failed to compile " .. path .. ": " .. tostring(err))
            end
            chunk("Tidyfi", ns)
        end
    end

    local function fireEvent(ev, ...)
        assert_true(ns.eventFrame ~= nil, "ns.eventFrame should exist")
        local handler = ns.eventFrame:GetScript("OnEvent")
        assert_true(type(handler) == "function", "OnEvent handler should be registered")
        if ns.eventFrame._events[ev] then
            handler(ns.eventFrame, ev, ...)
        end
    end

    return {
        env = env,
        ns = ns,
        state = state,
        loadAddon = loadAddon,
        fireEvent = fireEvent,
    }
end

--------------------------------------------------------------------------------
-- Test Cases
--------------------------------------------------------------------------------

function M.run_all(tocFiles)
    local tests = {}
    local function addTest(name, fn)
        table.insert(tests, { name = name, fn = fn })
    end

    -- 1. Zero live API calls at file load time
    addTest("zero_live_api_calls_at_load_time", function()
        local sb = createWoWSandbox()
        sb.loadAddon(tocFiles)

        assert_eq(sb.state.calls["GetRealZoneText"], nil, "GetRealZoneText called at load time")
        assert_eq(sb.state.calls["GetZoneText"], nil, "GetZoneText called at load time")
        assert_eq(sb.state.calls["GetSubZoneText"], nil, "GetSubZoneText called at load time")
        assert_eq(sb.state.calls["GetInstanceInfo"], nil, "GetInstanceInfo called at load time")
        assert_eq(sb.state.calls["C_Map.GetBestMapForUnit"], nil, "C_Map.GetBestMapForUnit called at load time")
        assert_eq(sb.state.calls["C_Map.GetMapInfo"], nil, "C_Map.GetMapInfo called at load time")
        assert_eq(sb.state.calls["LoggingCombat"], nil, "LoggingCombat called at load time")
        assert_eq(sb.state.calls["Settings.RegisterCanvasLayoutCategory"], nil, "Settings called at load time")
        assert_eq(sb.state.calls["Settings.RegisterAddOnCategory"], nil, "RegisterAddOnCategory called at load time")
        assert_eq(sb.state.calls["InCombatLockdown"], nil, "InCombatLockdown called at load time")
        assert_eq(sb.state.calls["DEFAULT_CHAT_FRAME:AddMessage"], nil, "Chat message printed at load time")
        assert_eq(sb.state.calls["CreateFrame"], 1, "Only bootstrap event frame may be created at load time")

        assert_eq(sb.env.SlashCmdList["TIDYFI"], nil, "SlashCmdList must not register at load time")
        assert_eq(#sb.env.UISpecialFrames, 0, "UISpecialFrames must not be mutated at load time")
        assert_true(sb.state.registeredEvents["ADDON_LOADED"], "ADDON_LOADED should be registered")
        assert_eq(sb.state.registeredEvents["PLAYER_ENTERING_WORLD"], nil, "Zone events should wait for ADDON_LOADED")
    end)

    -- 2. Zero restricted event registrations
    addTest("zero_restricted_events_registered", function()
        local sb = createWoWSandbox()
        sb.loadAddon(tocFiles)
        sb.fireEvent("ADDON_LOADED", "Tidyfi")
        sb.fireEvent("PLAYER_ENTERING_WORLD", true, false)

        assert_eq(sb.state.registeredEvents["COMBAT_LOG_EVENT"], nil, "COMBAT_LOG_EVENT must never be registered")
        assert_eq(sb.state.registeredEvents["COMBAT_LOG_EVENT_UNFILTERED"], nil, "COMBAT_LOG_EVENT_UNFILTERED must never be registered")
        assert_eq(sb.state.registeredEvents["MINIMAP_PING"], nil, "MINIMAP_PING must never be registered")

        assert_false(sb.ns.RegisterWoWEvent("COMBAT_LOG_EVENT"), "RegisterWoWEvent must reject COMBAT_LOG_EVENT")
        assert_false(sb.ns.RegisterWoWEvent("COMBAT_LOG_EVENT_UNFILTERED"), "RegisterWoWEvent must reject COMBAT_LOG_EVENT_UNFILTERED")
        assert_false(sb.ns.RegisterWoWEvent("MINIMAP_PING"), "RegisterWoWEvent must reject MINIMAP_PING")
    end)

    -- 3. DB initialization & migration preserving pre-existing data
    addTest("db_init_and_migration_preserves_existing_data", function()
        local preExisting = {
            enabled = false,
            dockPoint = { x = -120 },
            zoneRules = {
                ["zone:stormwind city"] = {
                    matchType = "zone",
                    matchValue = "Stormwind City",
                    playlistId = "abc-123",
                    playlistName = "Chill Azeroth",
                    playlistUrl = "https://listen.tidal.com/playlist/abc-123",
                    shuffle = true,
                    enabled = true,
                },
            },
            syncedPlaylists = {
                { id = "abc-123", name = "Chill Azeroth", url = "https://listen.tidal.com/playlist/abc-123" },
            },
        }
        local sb = createWoWSandbox({ initialDB = preExisting })
        sb.loadAddon(tocFiles)
        sb.fireEvent("ADDON_LOADED", "Tidyfi")

        local db = sb.env.TidyfiDB
        assert_eq(db.schemaVersion, 1, "schemaVersion initialized")
        assert_eq(db.enabled, false, "pre-existing enabled=false must not be clobbered")
        assert_eq(db.autoCombatLog, true, "missing autoCombatLog defaults to true")
        assert_eq(db.showDock, false, "missing showDock defaults to false")
        assert_eq(db.dockLocked, false, "missing dockLocked defaults to false")
        assert_eq(db.debug, false, "missing debug defaults to false")
        assert_eq(db.dockPoint.x, -120, "pre-existing dockPoint.x preserved")
        assert_eq(db.dockPoint.width, 396, "missing dockPoint.width defaulted")
        assert_eq(db.dockPoint.height, 112, "missing dockPoint.height defaulted")
        assert_eq(db.zoneRules["zone:stormwind city"].playlistId, "abc-123", "existing zoneRules preserved")
        assert_eq(#db.syncedPlaylists, 1, "existing syncedPlaylists preserved")
        assert_eq(db.syncedPlaylists[1].name, "Chill Azeroth", "syncedPlaylists entry preserved")
        assert_eq(db.lastZone.instanceType, "none", "lastZone defaults initialized")
    end)

    -- 4. Secret-value protection
    addTest("secret_value_protection", function()
        local secretStr = "<secret_zone>"
        local secretNum = 999999
        local secretMapTbl = { name = "Secret Map" }

        local sb = createWoWSandbox({
            realZone = secretStr,
            zoneText = "Fallback Zone",
            subZone = secretStr,
            instanceName = secretStr,
            instanceID = secretNum,
            uiMapID = secretNum,
            mapInfo = secretMapTbl,
        })
        sb.state.secretValues[secretStr] = true
        sb.state.secretValues[secretNum] = true
        sb.state.secretTables[secretMapTbl] = true
        sb.state.inaccessibleTables[secretMapTbl] = true

        sb.loadAddon(tocFiles)
        sb.fireEvent("ADDON_LOADED", "Tidyfi")
        sb.fireEvent("PLAYER_ENTERING_WORLD", true, false)

        assert_true(sb.ns.IsSecretValue(secretStr), "IsSecretValue detects secret string")
        assert_true(sb.ns.IsSecretValue(secretNum), "IsSecretValue detects secret number")
        assert_false(sb.ns.CanAccessTable(secretMapTbl), "CanAccessTable rejects secret table")
        assert_eq(sb.ns.SafeString(secretStr, "safe"), "safe", "SafeString returns fallback for secret")
        assert_eq(sb.ns.SafeNumber(secretNum, 42), 42, "SafeNumber returns fallback for secret")

        local lz = sb.env.TidyfiDB.lastZone
        assert_eq(lz.zone, "Fallback Zone", "Falls back cleanly to non-secret GetZoneText")
        assert_eq(lz.subZone, "", "Secret subZone safely masked to empty string")
        assert_eq(lz.instanceID, 0, "Secret instanceID safely masked to 0")
        assert_eq(lz.uiMapID, 0, "Secret uiMapID safely masked to 0")
    end)

    -- 5. Zone rule priority (instance > map > subzone > zone) & case-insensitive matching
    addTest("zone_rule_priority_and_case_insensitive_matching", function()
        local sb = createWoWSandbox()
        sb.loadAddon(tocFiles)
        sb.fireEvent("ADDON_LOADED", "Tidyfi")

        local zoneInfo = {
            zone = "  Molten Core  ",
            subZone = "The Molten Span",
            instanceName = "Molten Core",
            instanceType = "raid",
            instanceID = 409,
            uiMapID = 232,
        }

        local rules = {
            ["instance:409"] = {
                matchType = "instance", matchValue = "409",
                playlistId = "pl-inst-id", playlistName = "Raid ID Mix", enabled = true,
            },
            ["instance:molten core"] = {
                matchType = "instance", matchValue = "MOLTEN CORE",
                playlistId = "pl-inst-name", playlistName = "Raid Name Mix", enabled = true,
            },
            ["map:232"] = {
                matchType = "map", matchValue = "232",
                playlistId = "pl-map", playlistName = "Map Mix", enabled = true,
            },
            ["subzone:the molten span"] = {
                matchType = "subzone", matchValue = "  the MOLTEN span ",
                playlistId = "pl-subzone", playlistName = "Subzone Mix", enabled = true,
            },
            ["zone:molten core"] = {
                matchType = "zone", matchValue = "molten core",
                playlistId = "pl-zone", playlistName = "Zone Mix", enabled = true,
            },
        }

        local k, r = sb.ns.ZoneTracker.MatchRule(zoneInfo, rules)
        assert_eq(k, "instance:409", "instance ID must have highest priority")
        assert_eq(r.playlistId, "pl-inst-id")

        rules["instance:409"].enabled = false
        k, r = sb.ns.ZoneTracker.MatchRule(zoneInfo, rules)
        assert_eq(k, "instance:molten core", "instance name wins when instance ID disabled")

        rules["instance:molten core"].enabled = false
        k, r = sb.ns.ZoneTracker.MatchRule(zoneInfo, rules)
        assert_eq(k, "map:232", "map wins over subzone and zone")

        rules["map:232"].enabled = false
        k, r = sb.ns.ZoneTracker.MatchRule(zoneInfo, rules)
        assert_eq(k, "subzone:the molten span", "subzone wins over zone (case-insensitive)")

        rules["subzone:the molten span"].enabled = false
        k, r = sb.ns.ZoneTracker.MatchRule(zoneInfo, rules)
        assert_eq(k, "zone:molten core", "zone matches when higher tiers disabled")

        rules["zone:molten core"].enabled = false
        k, r = sb.ns.ZoneTracker.MatchRule(zoneInfo, rules)
        assert_eq(k, nil, "no match when all rules disabled")
        assert_eq(r, nil)
    end)

    -- 6. AutoCombatLog enables when off and stops only what Tidyfi started
    addTest("auto_combat_log_starts_and_stops_cleanly", function()
        local sb = createWoWSandbox({ initialCombatLog = false })
        sb.loadAddon(tocFiles)
        sb.fireEvent("ADDON_LOADED", "Tidyfi")
        sb.fireEvent("PLAYER_ENTERING_WORLD", true, false)

        assert_true(sb.state.combatLogEnabled, "Tidyfi should enable combat log when off")
        assert_true(sb.ns.ZoneTracker.startedCombatLog, "startedCombatLog should be true")
        assert_eq(#sb.state.combatLogSetCalls, 1)
        assert_eq(sb.state.combatLogSetCalls[1], true)

        sb.env.SlashCmdList["TIDYFI"]("log off")
        assert_false(sb.state.combatLogEnabled, "Tidyfi should stop combat log it started")
        assert_false(sb.ns.ZoneTracker.startedCombatLog, "startedCombatLog reset to false")
    end)

    -- 7. AutoCombatLog NEVER disables an already-active raid combat log
    addTest("auto_combat_log_preserves_existing_raid_log", function()
        local sb = createWoWSandbox({ initialCombatLog = true })
        sb.loadAddon(tocFiles)
        sb.fireEvent("ADDON_LOADED", "Tidyfi")
        sb.fireEvent("PLAYER_ENTERING_WORLD", true, false)

        assert_true(sb.state.combatLogEnabled, "Existing combat log stays active")
        assert_false(sb.ns.ZoneTracker.startedCombatLog, "Tidyfi did not start this combat log")
        assert_eq(#sb.state.combatLogSetCalls, 0, "Should not call LoggingCombat(true/false) when already active")

        sb.env.SlashCmdList["TIDYFI"]("log off")
        assert_true(sb.state.combatLogEnabled, "MUST NOT disable already-active raid combat log")
        assert_eq(#sb.state.combatLogSetCalls, 0, "LoggingCombat(false) must never be called")
    end)

    -- 8. DockFrame respects InCombatLockdown and flushes on PLAYER_REGEN_ENABLED
    addTest("dock_frame_respects_combat_lockdown", function()
        local sb = createWoWSandbox({ inCombat = false })
        sb.loadAddon(tocFiles)
        sb.fireEvent("ADDON_LOADED", "Tidyfi")

        local dock = sb.ns.DockFrame.frame
        assert_true(dock ~= nil, "TidyfiDockFrame created on ADDON_LOADED")
        assert_false(dock:IsShown(), "Dock hidden by default")

        local showBefore = dock._methodCalls["Show"] or 0
        local setPointBefore = dock._methodCalls["SetPoint"] or 0

        -- Enter combat
        sb.state.inCombat = true
        local ok, reason = sb.ns.DockFrame:SetShown(true)
        assert_false(ok, "SetShown must refuse during combat")
        assert_eq(reason, "combat_lockdown")
        assert_eq(dock._methodCalls["Show"] or 0, showBefore, "Show must not be called in combat")
        assert_true(sb.ns.DockFrame.pendingApply, "pendingApply must be flagged")

        local resetOk, resetReason = sb.ns.DockFrame:ResetPosition()
        assert_false(resetOk, "ResetPosition must refuse during combat")
        assert_eq(resetReason, "combat_lockdown")
        assert_eq(dock._methodCalls["SetPoint"] or 0, setPointBefore, "SetPoint must not be called in combat")

        -- Drag in combat must not call StartMoving
        local startMoveBefore = dock._methodCalls["StartMoving"] or 0
        dock:GetScript("OnDragStart")(dock)
        assert_eq(dock._methodCalls["StartMoving"] or 0, startMoveBefore, "StartMoving must not run in combat")

        -- Leave combat and fire PLAYER_REGEN_ENABLED
        sb.state.inCombat = false
        sb.fireEvent("PLAYER_REGEN_ENABLED")
        assert_false(sb.ns.DockFrame.pendingApply, "pendingApply cleared after combat")
        assert_true(dock:IsShown(), "Deferred show applied after combat")

        -- Drag stop saves coordinates when unlocked
        dock._point = { "CENTER", nil, "CENTER", 42.6, -18.2 }
        dock:GetScript("OnDragStart")(dock)
        dock:GetScript("OnDragStop")(dock)
        assert_eq(sb.env.TidyfiDB.dockPoint.point, "CENTER")
        assert_eq(sb.env.TidyfiDB.dockPoint.x, 43)
        assert_eq(sb.env.TidyfiDB.dockPoint.y, -18)
    end)

    -- 9. Blizzard Settings registration & zero Blizzard frame mutation
    addTest("settings_registration_and_zero_blizzard_frame_mutation", function()
        local sb = createWoWSandbox()
        sb.loadAddon(tocFiles)
        sb.fireEvent("ADDON_LOADED", "Tidyfi")

        assert_eq(sb.state.calls["Settings.RegisterCanvasLayoutCategory"], 1, "Canvas category registered")
        assert_eq(sb.state.calls["Settings.RegisterAddOnCategory"], 1, "AddOn category registered")
        assert_eq(#sb.state.settingsCategories, 1)
        assert_eq(sb.state.settingsCategories[1].name, "Tidyfi")
        assert_true(sb.ns.SettingsUI.categoryID ~= nil, "categoryID stored")

        -- OpenSettings calls Settings.OpenToCategory
        assert_true(sb.ns.OpenSettings(), "OpenSettings succeeds out of combat")
        assert_eq(sb.state.openedCategoryID, sb.ns.SettingsUI.categoryID)

        -- OpenSettings refuses in combat
        sb.state.inCombat = true
        assert_false(sb.ns.OpenSettings(), "OpenSettings refuses in combat")
        sb.state.inCombat = false

        -- UISpecialFrames contains TidyfiConfigFrame
        assert_eq(sb.env.UISpecialFrames[1], "TidyfiConfigFrame")

        -- Verify zero custom fields written onto UIParent
        local uiParentKeys = 0
        for k in pairs(sb.env.UIParent) do
            assert_eq(k, "_isUIParent", "No custom fields may be written onto UIParent")
            uiParentKeys = uiParentKeys + 1
        end
        assert_eq(uiParentKeys, 1)
    end)

    -- 10. Full /tidyfi slash command suite
    addTest("slash_commands_end_to_end", function()
        local sb = createWoWSandbox({
            realZone = "Stormwind City",
            subZone = "Trade District",
            instanceName = "Eastern Kingdoms",
            instanceType = "none",
            instanceID = 0,
            uiMapID = 1453,
            initialDB = {
                syncedPlaylists = {
                    { id = "abc-123", name = "Chill Azeroth", url = "https://listen.tidal.com/playlist/abc-123" },
                    { id = "raid-999", name = "Boss Fight Synth", url = "https://listen.tidal.com/playlist/raid-999" },
                },
            },
        })
        sb.loadAddon(tocFiles)
        sb.fireEvent("ADDON_LOADED", "Tidyfi")
        sb.fireEvent("PLAYER_ENTERING_WORLD", true, false)

        assert_eq(sb.env.SLASH_TIDYFI1, "/tidyfi")
        assert_eq(sb.env.SLASH_TIDYFI2, "/tfi")
        local slash = sb.env.SlashCmdList["TIDYFI"]
        assert_true(type(slash) == "function", "SlashCmdList.TIDYFI registered")

        -- /tidyfi help
        sb.state.messages = {}
        slash("help")
        assert_contains(table.concat(sb.state.messages, "\n"), "/tidyfi bind")

        -- /tidyfi playlists
        sb.state.messages = {}
        slash("playlists")
        local plOut = table.concat(sb.state.messages, "\n")
        assert_contains(plOut, "#1: Chill Azeroth [abc-123]")
        assert_contains(plOut, "#2: Boss Fight Synth [raid-999]")

        -- /tidyfi bind #1 zone shuffle
        slash("bind #1 zone shuffle")
        local rule = sb.env.TidyfiDB.zoneRules["zone:stormwind city"]
        assert_true(rule ~= nil, "Rule created for zone:stormwind city")
        assert_eq(rule.playlistId, "abc-123")
        assert_eq(rule.playlistName, "Chill Azeroth")
        assert_eq(rule.playlistUrl, "https://listen.tidal.com/playlist/abc-123")
        assert_eq(rule.shuffle, true)
        assert_eq(rule.enabled, true)

        -- /tidyfi bind Boss Fight subzone (multi-word substring match)
        slash("bind Boss Fight subzone")
        local subRule = sb.env.TidyfiDB.zoneRules["subzone:trade district"]
        assert_true(subRule ~= nil, "Subzone rule created")
        assert_eq(subRule.playlistId, "raid-999")
        assert_eq(subRule.shuffle, false)

        -- /tidyfi status should report higher-priority subzone rule
        sb.state.messages = {}
        slash("status")
        local statusOut = table.concat(sb.state.messages, "\n")
        assert_contains(statusOut, "Zone=Stormwind City")
        assert_contains(statusOut, "subzone:trade district")
        assert_contains(statusOut, "Boss Fight Synth")

        -- /tidyfi rules lists both rules
        sb.state.messages = {}
        slash("rules")
        local rulesOut = table.concat(sb.state.messages, "\n")
        assert_contains(rulesOut, "subzone:trade district")
        assert_contains(rulesOut, "zone:stormwind city")

        -- /tidyfi unbind (removes current matched rule -> subzone:trade district)
        slash("unbind")
        assert_eq(sb.env.TidyfiDB.zoneRules["subzone:trade district"], nil, "Matched subzone rule removed")
        assert_true(sb.env.TidyfiDB.zoneRules["zone:stormwind city"] ~= nil, "Zone rule still present")

        -- /tidyfi unbind zone:stormwind city (explicit key)
        slash("unbind zone:stormwind city")
        assert_eq(sb.env.TidyfiDB.zoneRules["zone:stormwind city"], nil, "Explicit rule removed")

        -- /tidyfi dock show / lock / unlock / hide / reset
        slash("dock show")
        assert_true(sb.env.TidyfiDB.showDock)
        assert_true(sb.ns.DockFrame.frame:IsShown())
        slash("dock lock")
        assert_true(sb.env.TidyfiDB.dockLocked)
        slash("dock unlock")
        assert_false(sb.env.TidyfiDB.dockLocked)
        slash("dock hide")
        assert_false(sb.env.TidyfiDB.showDock)
        assert_false(sb.ns.DockFrame.frame:IsShown())
        slash("dock reset")
        assert_eq(sb.env.TidyfiDB.dockPoint.x, -24)

        -- /tidyfi (toggle config window)
        assert_false(sb.ns.SettingsUI.configFrame:IsShown())
        slash("")
        assert_true(sb.ns.SettingsUI.configFrame:IsShown())
        slash("config")
        assert_false(sb.ns.SettingsUI.configFrame:IsShown())
    end)

    -- 11. Standalone UI Save & Unbind flow
    addTest("settings_ui_save_and_unbind_flow", function()
        local sb = createWoWSandbox({
            realZone = "Ironforge",
            subZone = "The Commons",
            uiMapID = 1455,
            initialDB = {
                syncedPlaylists = {
                    { id = "forge-1", name = "Dwarven Tavern", url = "https://listen.tidal.com/playlist/forge-1" },
                },
            },
        })
        sb.loadAddon(tocFiles)
        sb.fireEvent("ADDON_LOADED", "Tidyfi")
        sb.fireEvent("PLAYER_ENTERING_WORLD", true, false)

        sb.ns.SettingsUI:ShowConfigWindow()
        -- Click quick-pick #1
        sb.ns.SettingsUI.widgets.quickPickButtons[1]:Click()
        assert_eq(sb.ns.SettingsUI.widgets.playlistInput:GetText(), "Dwarven Tavern")

        -- Switch to Map ID and check shuffle
        sb.ns.SettingsUI.widgets.matchTypeButtons["map"]:Click()
        sb.ns.SettingsUI.widgets.cbBindShuffle:Click()
        assert_true(sb.ns.SettingsUI:SaveCurrentZoneBindingFromUI())

        local rule = sb.env.TidyfiDB.zoneRules["map:1455"]
        assert_true(rule ~= nil, "UI created map:1455 rule")
        assert_eq(rule.playlistId, "forge-1")
        assert_eq(rule.shuffle, true)

        assert_true(sb.ns.SettingsUI:UnbindCurrentZoneFromUI())
        assert_eq(sb.env.TidyfiDB.zoneRules["map:1455"], nil, "UI unbound map:1455 rule")
    end)

    -- 12. Zone events update lastZone & DockFrame, and Settings=nil fallback works
    addTest("zone_events_and_settings_nil_fallback", function()
        local sb = createWoWSandbox({
            realZone = "Elwynn Forest",
            subZone = "Goldshire",
            uiMapID = 1429,
            initialDB = {
                syncedPlaylists = {
                    { id = "pl-(chill)-1", name = "Chill (Tavern) Mix", url = "https://listen.tidal.com/playlist/pl-(chill)-1" },
                },
            },
        })
        sb.env.Settings = nil -- Simulate client without Settings API
        sb.loadAddon(tocFiles)
        sb.fireEvent("ADDON_LOADED", "Tidyfi")
        sb.fireEvent("PLAYER_ENTERING_WORLD", true, false)

        -- FindPlaylistByQuery with Lua pattern characters in name/id
        local found, idx = sb.ns.FindPlaylistByQuery("(tavern)")
        assert_true(found ~= nil, "Plain substring search handles parentheses")
        assert_eq(idx, 1)
        assert_eq(sb.ns.NormalizeRuleKey("subzone", "  Goldshire "), "subzone:goldshire")

        -- Bind subzone via Core helper & trigger ZONE_CHANGED
        sb.ns.SetZoneRule({
            matchType = "subzone",
            matchValue = "Goldshire",
            playlistId = found.id,
            playlistName = found.name,
            playlistUrl = found.url,
            shuffle = true,
            enabled = true,
        })
        sb.fireEvent("ZONE_CHANGED")
        assert_eq(sb.env.TidyfiDB.lastZone.matchedRuleKey, "subzone:goldshire")
        assert_contains(sb.ns.DockFrame.widgets.playlistText:GetText(), "Chill (Tavern) Mix")

        -- Zone change to unmatched area clears match
        sb.state.realZone = "Westfall"
        sb.state.zoneText = "Westfall"
        sb.state.subZone = "Sentinel Hill"
        sb.state.uiMapID = 1436
        sb.fireEvent("ZONE_CHANGED_NEW_AREA")
        assert_eq(sb.env.TidyfiDB.lastZone.zone, "Westfall")
        assert_eq(sb.env.TidyfiDB.lastZone.matchedRuleKey, "")
        assert_contains(sb.ns.DockFrame.widgets.playlistText:GetText(), "No rule for this zone")

        -- OpenSettings safely falls back to standalone config window when Settings is nil
        assert_false(sb.ns.SettingsUI.configFrame:IsShown())
        assert_true(sb.ns.OpenSettings())
        assert_true(sb.ns.SettingsUI.configFrame:IsShown())
    end)

    -- 13. Live Zone Beacon cross-language Hash18 + 28-cell encoding + subzone-as-zone matching
    addTest("zone_beacon_hash18_encoding_and_subzone_as_zone_match", function()
        local sb = createWoWSandbox({
            realZone = "Duskwood",
            zoneText = "Duskwood",
            subZone = "The Hushed Bank",
            instanceName = "Eastern Kingdoms",
            instanceID = 0,
            uiMapID = 1431,
        })
        sb.loadAddon(tocFiles)
        sb.fireEvent("ADDON_LOADED", "Tidyfi")

        -- Exact cross-language hash18 vectors (must match Rust zone_beacon::hash18 bit-for-bit!)
        assert_eq(sb.ns.ZoneBeacon.Hash18(""), 0)
        assert_eq(sb.ns.ZoneBeacon.Hash18("   "), 0)
        assert_eq(sb.ns.ZoneBeacon.Hash18("Duskwood"), 218468)
        assert_eq(sb.ns.ZoneBeacon.Hash18("  duskwood  "), 218468)
        assert_eq(sb.ns.ZoneBeacon.Hash18("The Hushed Bank"), 52604)
        assert_eq(sb.ns.ZoneBeacon.Hash18("Westfall"), 100376)
        assert_eq(sb.ns.ZoneBeacon.Hash18("Stormwind City"), 96721)
        assert_eq(sb.ns.ZoneBeacon.Hash18("Molten Core"), 201302)

        -- Subzone saved as Zone Name ("The Hushed Bank") must take priority over parent zone ("Duskwood")
        sb.ns.SetZoneRule({ matchType = "zone", matchValue = "Duskwood", playlistId = "pl-1", playlistName = "Pillow Talk", enabled = true })
        sb.ns.SetZoneRule({ matchType = "zone", matchValue = "The Hushed Bank", playlistId = "pl-2", playlistName = "Gago", enabled = true })
        sb.fireEvent("PLAYER_ENTERING_WORLD", true, false)
        assert_eq(sb.env.TidyfiDB.lastZone.matchedRuleKey, "zone:the hushed bank")

        -- Verify 28-cell beacon encoding & checksum
        local cells = sb.ns.ZoneBeacon.lastCells
        assert_eq(#cells, 28)
        assert_eq(cells[1], 5) -- Magenta
        assert_eq(cells[2], 3) -- Cyan
        assert_eq(cells[3], 6) -- Yellow
        assert_eq(cells[4], 2) -- Green
        local sum = 17
        for i = 5, 26 do
            sum = (sum + cells[i]) % 64
        end
        assert_eq(cells[27] * 8 + cells[28], sum)
    end)

    local passed = 0
    local failures = {}

    for i = 1, #tests do
        local t = tests[i]
        local ok, err = pcall(t.fn)
        if ok then
            passed = passed + 1
            print("  [PASS] " .. t.name)
        else
            table.insert(failures, { name = t.name, err = tostring(err) })
            print("  [FAIL] " .. t.name .. "\n         " .. tostring(err))
        end
    end

    return passed, #tests, failures
end

return M
