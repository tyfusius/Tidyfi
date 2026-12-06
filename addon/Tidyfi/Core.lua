local ADDON_NAME, ns = ...
ADDON_NAME = ADDON_NAME or "Tidyfi"
ns = ns or {}

ns.ADDON_NAME = ADDON_NAME
ns.VERSION = "0.1.0"
ns.SCHEMA_VERSION = 1

ns.VALID_MATCH_TYPES = {
    zone = true,
    subzone = true,
    map = true,
    instance = true,
}

ns.MATCH_TYPE_PRIORITY = {
    instance = 1,
    map = 2,
    subzone = 3,
    zone = 4,
}

ns.RESTRICTED_EVENTS = {
    COMBAT_LOG_EVENT = true,
    COMBAT_LOG_EVENT_UNFILTERED = true,
    MINIMAP_PING = true,
}

ns.DEFAULT_DOCK_POINT = {
    point = "TOPRIGHT",
    relativePoint = "TOPRIGHT",
    x = -24,
    y = -24,
    width = 396,
    height = 112,
}

-- Weak-keyed side table if metadata ever needs to associate with a frame
-- without writing fields onto Blizzard frames.
ns.FrameMeta = setmetatable({}, { __mode = "k" })

local callbacks = {}
local initialized = false

--------------------------------------------------------------------------------
-- Secret-Value & Type Guards (WoW Forever 1.60.1.71139)
--------------------------------------------------------------------------------

function ns.IsSecretValue(v)
    if v == nil then
        return false
    end
    local isSecretVal = _G.issecretvalue
    if type(isSecretVal) == "function" and isSecretVal(v) then
        return true
    end
    if type(v) == "table" then
        local isSecretTbl = _G.issecrettable
        if type(isSecretTbl) == "function" and isSecretTbl(v) then
            return true
        end
    end
    return false
end

function ns.CanAccessTable(t)
    if type(t) ~= "table" then
        return false
    end
    if ns.IsSecretValue(t) then
        return false
    end
    local canAccess = _G.canaccesstable
    if type(canAccess) == "function" and not canAccess(t) then
        return false
    end
    return true
end

function ns.SafeString(v, fallback)
    if fallback == nil then
        fallback = ""
    end
    if v == nil or ns.IsSecretValue(v) then
        return fallback
    end
    local tv = type(v)
    if tv == "string" then
        return v
    elseif tv == "number" then
        return tostring(v)
    end
    return fallback
end

function ns.SafeNumber(v, fallback)
    if fallback == nil then
        fallback = 0
    end
    if v == nil or ns.IsSecretValue(v) then
        return fallback
    end
    local tv = type(v)
    if tv == "number" then
        return v
    elseif tv == "string" then
        local num = tonumber(v)
        if num ~= nil then
            return num
        end
    end
    return fallback
end

function ns.Trim(v)
    local s = ns.SafeString(v, "")
    return (s:gsub("^%s+", ""):gsub("%s+$", ""))
end

function ns.InCombatLockdown()
    local fn = _G.InCombatLockdown
    if type(fn) == "function" then
        local ok = fn()
        if ns.IsSecretValue(ok) then
            return true
        end
        return ok and true or false
    end
    return false
end

--------------------------------------------------------------------------------
-- Logging
--------------------------------------------------------------------------------

function ns.Print(msg)
    local text = "|cffd4af37Tidyfi:|r " .. ns.SafeString(msg, "")
    local chatFrame = _G.DEFAULT_CHAT_FRAME
    if ns.CanAccessTable(chatFrame) and type(chatFrame.AddMessage) == "function" then
        chatFrame:AddMessage(text)
    elseif type(_G.print) == "function" then
        _G.print(text)
    end
end

function ns.DebugPrint(msg)
    if not (ns.CanAccessTable(_G.TidyfiDB) and _G.TidyfiDB.debug) then
        return
    end
    local text = "|cff9aa0a6[Tidyfi Debug]|r " .. ns.SafeString(msg, "")
    local chatFrame = _G.DEFAULT_CHAT_FRAME
    if ns.CanAccessTable(chatFrame) and type(chatFrame.AddMessage) == "function" then
        chatFrame:AddMessage(text)
    elseif type(_G.print) == "function" then
        _G.print(text)
    end
end

--------------------------------------------------------------------------------
-- Internal Callback Bus
--------------------------------------------------------------------------------

function ns.RegisterCallback(eventName, fn)
    if type(eventName) ~= "string" or type(fn) ~= "function" then
        return
    end
    if not callbacks[eventName] then
        callbacks[eventName] = {}
    end
    table.insert(callbacks[eventName], fn)
end

function ns.FireCallback(eventName, ...)
    local list = callbacks[eventName]
    if not list then
        return
    end
    for i = 1, #list do
        list[i](...)
    end
end

--------------------------------------------------------------------------------
-- SavedVariables (`TidyfiDB`) Schema & Migration
--------------------------------------------------------------------------------

function ns.NormalizeRuleKey(matchType, matchValue)
    local mt = ns.Trim(matchType):lower()
    if mt == "" then
        mt = "zone"
    end
    if not ns.VALID_MATCH_TYPES[mt] then
        return nil
    end

    local mv = ns.Trim(matchValue):lower()
    if mv == "" then
        return nil
    end

    return mt .. ":" .. mv
end

function ns.EnsureDB()
    if not ns.CanAccessTable(_G.TidyfiDB) then
        _G.TidyfiDB = {}
    end

    local db = _G.TidyfiDB

    if db.schemaVersion == nil or type(db.schemaVersion) ~= "number" or db.schemaVersion < ns.SCHEMA_VERSION then
        db.schemaVersion = ns.SCHEMA_VERSION
    end

    if db.enabled == nil then
        db.enabled = true
    end
    if db.autoCombatLog == nil then
        db.autoCombatLog = true
    end
    if db.zoneBeaconEnabled == nil then
        db.zoneBeaconEnabled = true
    end
    if db.showDock == nil then
        db.showDock = false
    end
    if db.dockLocked == nil then
        db.dockLocked = false
    end
    if db.debug == nil then
        db.debug = false
    end

    if not ns.CanAccessTable(db.dockPoint) then
        db.dockPoint = {}
    end
    local dp = db.dockPoint
    if type(dp.point) ~= "string" or dp.point == "" then
        dp.point = ns.DEFAULT_DOCK_POINT.point
    end
    if type(dp.relativePoint) ~= "string" or dp.relativePoint == "" then
        dp.relativePoint = ns.DEFAULT_DOCK_POINT.relativePoint
    end
    if type(dp.x) ~= "number" then
        dp.x = ns.DEFAULT_DOCK_POINT.x
    end
    if type(dp.y) ~= "number" then
        dp.y = ns.DEFAULT_DOCK_POINT.y
    end
    if type(dp.width) ~= "number" or dp.width <= 0 then
        dp.width = ns.DEFAULT_DOCK_POINT.width
    end
    if type(dp.height) ~= "number" or dp.height <= 0 then
        dp.height = ns.DEFAULT_DOCK_POINT.height
    end

    if not ns.CanAccessTable(db.zoneRules) then
        db.zoneRules = {}
    end

    if not ns.CanAccessTable(db.syncedPlaylists) then
        db.syncedPlaylists = {}
    end

    if not ns.CanAccessTable(db.lastZone) then
        db.lastZone = {}
    end
    local lz = db.lastZone
    if type(lz.zone) ~= "string" then
        lz.zone = ""
    end
    if type(lz.subZone) ~= "string" then
        lz.subZone = ""
    end
    if type(lz.instanceName) ~= "string" then
        lz.instanceName = ""
    end
    if type(lz.instanceType) ~= "string" or lz.instanceType == "" then
        lz.instanceType = "none"
    end
    if type(lz.instanceID) ~= "number" then
        lz.instanceID = 0
    end
    if type(lz.uiMapID) ~= "number" then
        lz.uiMapID = 0
    end
    if type(lz.matchedRuleKey) ~= "string" then
        lz.matchedRuleKey = ""
    end
    if type(lz.updatedAt) ~= "number" then
        lz.updatedAt = 0
    end

    return db
end

--------------------------------------------------------------------------------
-- Zone Rule & Playlist Helpers
--------------------------------------------------------------------------------

function ns.SetZoneRule(rule)
    if not ns.CanAccessTable(rule) then
        return nil, "Rule must be a table"
    end

    local db = ns.EnsureDB()
    local matchType = ns.Trim(rule.matchType):lower()
    if matchType == "" then
        matchType = "zone"
    end
    local matchValue = ns.Trim(rule.matchValue)
    local key = ns.NormalizeRuleKey(matchType, matchValue)
    if not key then
        return nil, "Invalid matchType or empty matchValue"
    end

    local playlistId = ns.Trim(rule.playlistId)
    local playlistName = ns.Trim(rule.playlistName)
    local playlistUrl = ns.Trim(rule.playlistUrl)

    if playlistId == "" and playlistName == "" then
        return nil, "Playlist ID or name is required"
    end
    if playlistName == "" then
        playlistName = playlistId
    end
    if playlistId == "" then
        playlistId = playlistName
    end

    local entry = {
        matchType = matchType,
        matchValue = matchValue,
        playlistId = playlistId,
        playlistName = playlistName,
        playlistUrl = playlistUrl,
        shuffle = rule.shuffle and true or false,
        enabled = (rule.enabled ~= false),
    }

    db.zoneRules[key] = entry
    ns.FireCallback("RULES_CHANGED", key, entry)
    return key, entry
end

function ns.RemoveZoneRule(ruleKey)
    local db = ns.EnsureDB()
    local raw = ns.Trim(ruleKey)
    if raw == "" then
        return false, nil, nil
    end

    local targetKey = nil
    if db.zoneRules[raw] ~= nil then
        targetKey = raw
    else
        local lowered = raw:lower()
        if db.zoneRules[lowered] ~= nil then
            targetKey = lowered
        else
            for k in pairs(db.zoneRules) do
                if type(k) == "string" and k:lower() == lowered then
                    targetKey = k
                    break
                end
            end
        end
    end

    if not targetKey then
        return false, nil, nil
    end

    local removed = db.zoneRules[targetKey]
    db.zoneRules[targetKey] = nil
    ns.FireCallback("RULES_CHANGED", targetKey, nil)
    return true, targetKey, removed
end

function ns.FindPlaylistByQuery(query)
    local db = ns.EnsureDB()
    local list = db.syncedPlaylists
    if not ns.CanAccessTable(list) or #list == 0 then
        return nil, nil
    end

    local trimmed = ns.Trim(query)
    if trimmed == "" then
        return nil, nil
    end

    -- 1. Index lookup ("#2" or "2")
    local idxStr = trimmed:match("^#(%d+)$") or trimmed:match("^(%d+)$")
    if idxStr then
        local idx = tonumber(idxStr)
        if idx and idx >= 1 and idx <= #list and ns.CanAccessTable(list[idx]) then
            return list[idx], idx
        end
    end

    local needle = trimmed:lower()

    -- 2. Exact ID match
    for i = 1, #list do
        local item = list[i]
        if ns.CanAccessTable(item) then
            local id = ns.Trim(item.id):lower()
            if id ~= "" and id == needle then
                return item, i
            end
        end
    end

    -- 3. Exact Name match (case-insensitive)
    for i = 1, #list do
        local item = list[i]
        if ns.CanAccessTable(item) then
            local name = ns.Trim(item.name):lower()
            if name ~= "" and name == needle then
                return item, i
            end
        end
    end

    -- 4. Case-insensitive substring match on name (plain search)
    for i = 1, #list do
        local item = list[i]
        if ns.CanAccessTable(item) then
            local name = ns.Trim(item.name):lower()
            if name ~= "" and name:find(needle, 1, true) then
                return item, i
            end
        end
    end

    -- 5. Case-insensitive substring match on id (plain search)
    for i = 1, #list do
        local item = list[i]
        if ns.CanAccessTable(item) then
            local id = ns.Trim(item.id):lower()
            if id ~= "" and id:find(needle, 1, true) then
                return item, i
            end
        end
    end

    return nil, nil
end

function ns.ListRulesSorted()
    local db = ns.EnsureDB()
    local result = {}
    if not ns.CanAccessTable(db.zoneRules) then
        return result
    end

    for key, rule in pairs(db.zoneRules) do
        if type(key) == "string" and ns.CanAccessTable(rule) then
            table.insert(result, {
                key = key,
                rule = rule,
            })
        end
    end

    table.sort(result, function(a, b)
        local pa = ns.MATCH_TYPE_PRIORITY[ns.Trim(a.rule.matchType):lower()] or 99
        local pb = ns.MATCH_TYPE_PRIORITY[ns.Trim(b.rule.matchType):lower()] or 99
        if pa ~= pb then
            return pa < pb
        end
        return a.key < b.key
    end)

    return result
end

--------------------------------------------------------------------------------
-- Event Frame & Lifecycle Bootstrap
-- (No live client API calls at file load time!)
--------------------------------------------------------------------------------

local eventFrame = nil

function ns.RegisterWoWEvent(eventName)
    if type(eventName) ~= "string" or eventName == "" then
        return false
    end
    if ns.RESTRICTED_EVENTS[eventName] then
        return false
    end
    if eventFrame and type(eventFrame.RegisterEvent) == "function" then
        eventFrame:RegisterEvent(eventName)
        return true
    end
    return false
end

function ns.Initialize()
    if initialized then
        return
    end
    initialized = true

    ns.EnsureDB()

    -- Register runtime zone & combat events only after ADDON_LOADED.
    ns.RegisterWoWEvent("PLAYER_ENTERING_WORLD")
    ns.RegisterWoWEvent("ZONE_CHANGED_NEW_AREA")
    ns.RegisterWoWEvent("ZONE_CHANGED")
    ns.RegisterWoWEvent("ZONE_CHANGED_INDOORS")
    ns.RegisterWoWEvent("PLAYER_REGEN_ENABLED")

    if ns.ZoneBeacon and type(ns.ZoneBeacon.Init) == "function" then
        ns.ZoneBeacon:Init()
    end
    if ns.DockFrame and type(ns.DockFrame.Init) == "function" then
        ns.DockFrame:Init()
    end
    if ns.SettingsUI and type(ns.SettingsUI.Init) == "function" then
        ns.SettingsUI:Init()
    end
    if ns.SlashCommands and type(ns.SlashCommands.Init) == "function" then
        ns.SlashCommands:Init()
    end

    ns.FireCallback("DB_READY")
end

local function OnEvent(_, event, arg1)
    if event == "ADDON_LOADED" then
        local loadedName = ns.SafeString(arg1, "")
        if loadedName == ADDON_NAME then
            if eventFrame and type(eventFrame.UnregisterEvent) == "function" then
                eventFrame:UnregisterEvent("ADDON_LOADED")
            end
            ns.Initialize()
        end
    elseif event == "PLAYER_ENTERING_WORLD" then
        if ns.ZoneTracker then
            if type(ns.ZoneTracker.EnsureCombatLogging) == "function" then
                ns.ZoneTracker.EnsureCombatLogging()
            end
            if type(ns.ZoneTracker.Refresh) == "function" then
                ns.ZoneTracker.Refresh("PLAYER_ENTERING_WORLD")
            end
        end
    elseif event == "ZONE_CHANGED_NEW_AREA"
        or event == "ZONE_CHANGED"
        or event == "ZONE_CHANGED_INDOORS"
    then
        if ns.ZoneTracker and type(ns.ZoneTracker.Refresh) == "function" then
            ns.ZoneTracker.Refresh(event)
        end
    elseif event == "PLAYER_REGEN_ENABLED" then
        if ns.DockFrame and type(ns.DockFrame.FlushPending) == "function" then
            ns.DockFrame:FlushPending()
        end
    end
end

if type(_G.CreateFrame) == "function" then
    eventFrame = _G.CreateFrame("Frame")
    ns.eventFrame = eventFrame
    if eventFrame then
        if type(eventFrame.SetScript) == "function" then
            eventFrame:SetScript("OnEvent", OnEvent)
        end
        ns.RegisterWoWEvent("ADDON_LOADED")
    end
end
