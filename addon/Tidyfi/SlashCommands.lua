local _, ns = ...
ns = ns or {}

local SlashCommands = {}
ns.SlashCommands = SlashCommands

local function printHelp()
    ns.Print("Commands (/tidyfi or /tfi):")
    ns.Print("  /tidyfi [config]    - Open Tidyfi config & zone-binding window")
    ns.Print("  /tidyfi settings    - Open Blizzard AddOns Settings panel")
    ns.Print("  /tidyfi status      - Show current zone, combat log, and matched rule")
    ns.Print("  /tidyfi dock [show|hide|lock|unlock|reset] - Control HUD dock anchor")
    ns.Print("  /tidyfi log [on|off] - Toggle Auto Combat Log for live zoning")
    ns.Print("  /tidyfi playlists   - List synced TIDAL playlists with #index")
    ns.Print("  /tidyfi bind <playlist or #index> [zone|instance|map|subzone] [shuffle]")
    ns.Print("  /tidyfi unbind [ruleKey] - Remove matched rule or specific ruleKey")
    ns.Print("  /tidyfi rules       - List configured zone-to-playlist rules")
    ns.Print("  /tidyfi help        - Show this command reference")
end

local function handleStatus()
    local db = ns.EnsureDB()
    local zoneInfo, matchedKey, matchedRule
    if ns.ZoneTracker then
        zoneInfo, matchedKey, matchedRule = ns.ZoneTracker.Refresh("SLASH_STATUS")
    else
        zoneInfo = db.lastZone
    end

    local combatLogActive = ns.ZoneTracker and ns.ZoneTracker.IsCombatLoggingActive() or false
    local zName = (zoneInfo and zoneInfo.zone ~= "" and zoneInfo.zone) or "Unknown"
    local subName = (zoneInfo and zoneInfo.subZone ~= "" and zoneInfo.subZone) or "-"
    local instID = (zoneInfo and zoneInfo.instanceID) or 0
    local mapID = (zoneInfo and zoneInfo.uiMapID) or 0

    ns.Print(string.format(
        "Status: %s | AutoCombatLog: %s (Active: %s) | Synced Playlists: %d",
        db.enabled and "Enabled" or "Disabled",
        db.autoCombatLog and "ON" or "OFF",
        combatLogActive and "YES" or "NO",
        #db.syncedPlaylists
    ))
    ns.Print(string.format(
        "Location: Zone=%s | Subzone=%s | InstanceID=%d | MapID=%d",
        zName, subName, instID, mapID
    ))

    if matchedKey and matchedRule then
        ns.Print(string.format(
            "Matched Rule: [%s] -> %s%s",
            matchedKey,
            ns.SafeString(matchedRule.playlistName, matchedRule.playlistId),
            matchedRule.shuffle and " (Shuffle)" or ""
        ))
    else
        ns.Print("Matched Rule: None")
    end
end

local function handleDock(arg)
    local db = ns.EnsureDB()
    local sub = ns.Trim(arg):lower()
    if sub == "" then
        local target = not db.showDock
        local ok, reason = ns.DockFrame:SetShown(target)
        if not ok and reason == "combat_lockdown" then
            ns.Print("HUD dock update deferred until combat ends.")
        else
            ns.Print("HUD dock " .. (target and "shown." or "hidden."))
        end
    elseif sub == "show" then
        local ok, reason = ns.DockFrame:SetShown(true)
        if not ok and reason == "combat_lockdown" then
            ns.Print("HUD dock show deferred until combat ends.")
        else
            ns.Print("HUD dock shown.")
        end
    elseif sub == "hide" then
        local ok, reason = ns.DockFrame:SetShown(false)
        if not ok and reason == "combat_lockdown" then
            ns.Print("HUD dock hide deferred until combat ends.")
        else
            ns.Print("HUD dock hidden.")
        end
    elseif sub == "lock" then
        ns.DockFrame:SetLocked(true)
        ns.Print("HUD dock locked.")
    elseif sub == "unlock" then
        ns.DockFrame:SetLocked(false)
        ns.Print("HUD dock unlocked (drag to reposition).")
    elseif sub == "reset" then
        local ok, reason = ns.DockFrame:ResetPosition()
        if not ok and reason == "combat_lockdown" then
            ns.Print("HUD dock reset deferred until combat ends.")
        else
            ns.Print("HUD dock position reset.")
        end
    else
        ns.Print("Usage: /tidyfi dock [show|hide|lock|unlock|reset]")
    end
end

local function handleLog(arg)
    local db = ns.EnsureDB()
    local sub = ns.Trim(arg):lower()
    if sub == "" then
        db.autoCombatLog = not db.autoCombatLog
    elseif sub == "on" or sub == "enable" or sub == "1" then
        db.autoCombatLog = true
    elseif sub == "off" or sub == "disable" or sub == "0" then
        db.autoCombatLog = false
    else
        ns.Print("Usage: /tidyfi log [on|off]")
        return
    end

    local active, action = ns.ZoneTracker.EnsureCombatLogging()
    ns.FireCallback("SETTINGS_CHANGED")

    if db.autoCombatLog then
        ns.Print("Auto Combat Log: ON (combat log active: " .. (active and "YES" or "NO") .. ").")
    else
        if action == "preserved" and active then
            ns.Print("Auto Combat Log: OFF (kept existing external combat log active).")
        else
            ns.Print("Auto Combat Log: OFF.")
        end
    end
end

local function handlePlaylists()
    local db = ns.EnsureDB()
    local list = db.syncedPlaylists
    if not ns.CanAccessTable(list) or #list == 0 then
        ns.Print("No synced TIDAL playlists yet. Connect TIDAL in the Tidyfi desktop app and /reload.")
        return
    end

    ns.Print(string.format("Synced TIDAL Playlists (%d):", #list))
    for i = 1, #list do
        local pl = list[i]
        if ns.CanAccessTable(pl) then
            ns.Print(string.format(
                "  #%d: %s [%s]",
                i,
                ns.SafeString(pl.name, pl.id),
                ns.SafeString(pl.id, "")
            ))
        end
    end
end

local function parseBindArgs(rest)
    local s = ns.Trim(rest)
    if s == "" then
        return "", "zone", false
    end

    local matchType = "zone"
    local hasMatchType = false
    local shuffle = false

    -- Strip trailing optional flags (`shuffle` and/or matchType) in either order.
    for _ = 1, 2 do
        local head, tail = s:match("^(.-)%s+(%S+)$")
        if not tail then
            break
        end
        local low = tail:lower()
        if low == "shuffle" and not shuffle then
            shuffle = true
            s = ns.Trim(head)
        elseif ns.VALID_MATCH_TYPES[low] and not hasMatchType then
            matchType = low
            hasMatchType = true
            s = ns.Trim(head)
        else
            break
        end
    end

    -- Strip matching surrounding quotes if provided.
    local unquoted = s:match('^"(.*)"$') or s:match("^'(.*)'$")
    if unquoted then
        s = ns.Trim(unquoted)
    end

    return s, matchType, shuffle
end

local function handleBind(rest)
    local query, matchType, shuffle = parseBindArgs(rest)
    if query == "" then
        ns.Print("Usage: /tidyfi bind <playlist name or #index> [zone|instance|map|subzone] [shuffle]")
        return
    end

    local zoneInfo = ns.ZoneTracker.ReadCurrentZone()
    local matchValue = ns.ZoneTracker.GetMatchValueForType(zoneInfo, matchType)
    if matchValue == "" then
        ns.Print("Cannot bind '" .. matchType .. "': current location has no value for that match type.")
        return
    end

    local playlistId = query
    local playlistName = query
    local playlistUrl = ""

    local found = ns.FindPlaylistByQuery(query)
    if found then
        playlistId = ns.SafeString(found.id, query)
        playlistName = ns.SafeString(found.name, playlistId)
        playlistUrl = ns.SafeString(found.url, "")
    else
        -- If a TIDAL playlist URL was pasted directly, extract its ID.
        local urlId = query:match("/playlist/([^/?#]+)")
        if urlId then
            playlistId = urlId
            playlistName = urlId
            playlistUrl = query
        end
    end

    local key, err = ns.SetZoneRule({
        matchType = matchType,
        matchValue = matchValue,
        playlistId = playlistId,
        playlistName = playlistName,
        playlistUrl = playlistUrl,
        shuffle = shuffle,
        enabled = true,
    })

    if not key then
        ns.Print("Bind failed: " .. ns.SafeString(err, "invalid rule"))
        return
    end

    ns.ZoneTracker.Refresh("SLASH_BIND")
    ns.Print(string.format(
        "Bound [%s] -> %s%s. Type /reload so Tidyfi desktop imports this rule.",
        key,
        playlistName,
        shuffle and " (Shuffle)" or ""
    ))
end

local function handleUnbind(rest)
    local db = ns.EnsureDB()
    local targetKey = ns.Trim(rest)

    if targetKey == "" then
        if ns.ZoneTracker then
            local _, matchedKey = ns.ZoneTracker.Refresh("SLASH_UNBIND")
            targetKey = matchedKey or ""
        end
        if targetKey == "" and db.lastZone then
            targetKey = ns.Trim(db.lastZone.matchedRuleKey)
        end
    end

    if targetKey == "" then
        ns.Print("No matched rule for the current zone. Specify a rule key (see /tidyfi rules).")
        return
    end

    local ok, removedKey = ns.RemoveZoneRule(targetKey)
    if ok then
        if ns.ZoneTracker then
            ns.ZoneTracker.Refresh("SLASH_UNBIND")
        end
        ns.Print("Removed rule [" .. removedKey .. "]. Type /reload to sync to desktop.")
    else
        ns.Print("Rule not found: " .. targetKey)
    end
end

local function handleRules()
    local sorted = ns.ListRulesSorted()
    if #sorted == 0 then
        ns.Print("No zone rules configured. Use /tidyfi bind <playlist> to add one.")
        return
    end

    ns.Print(string.format("Configured Zone Rules (%d):", #sorted))
    for i = 1, #sorted do
        local item = sorted[i]
        local r = item.rule
        ns.Print(string.format(
            "  %d. [%s] -> %s%s%s",
            i,
            item.key,
            ns.SafeString(r.playlistName, r.playlistId),
            r.shuffle and " (Shuffle)" or "",
            r.enabled == false and " [DISABLED]" or ""
        ))
    end
end

function SlashCommands.Handle(msg)
    local trimmed = ns.Trim(msg)
    if trimmed == "" then
        ns.SettingsUI:ToggleConfigWindow()
        return
    end

    local cmd, rest = trimmed:match("^(%S+)%s*(.*)$")
    cmd = (cmd or ""):lower()
    rest = rest or ""

    if cmd == "config" or cmd == "ui" or cmd == "open" then
        ns.SettingsUI:ToggleConfigWindow()
    elseif cmd == "settings" or cmd == "options" then
        ns.OpenSettings()
    elseif cmd == "status" then
        handleStatus()
    elseif cmd == "dock" then
        handleDock(rest)
    elseif cmd == "log" or cmd == "combatlog" then
        handleLog(rest)
    elseif cmd == "playlists" or cmd == "pl" then
        handlePlaylists()
    elseif cmd == "bind" then
        handleBind(rest)
    elseif cmd == "unbind" or cmd == "remove" or cmd == "delete" then
        handleUnbind(rest)
    elseif cmd == "rules" or cmd == "list" then
        handleRules()
    elseif cmd == "help" or cmd == "?" then
        printHelp()
    else
        ns.Print("Unknown command '" .. cmd .. "'. Type /tidyfi help for usage.")
    end
end

function SlashCommands:Init()
    _G.SLASH_TIDYFI1 = "/tidyfi"
    _G.SLASH_TIDYFI2 = "/tfi"
    if ns.CanAccessTable(_G.SlashCmdList) then
        _G.SlashCmdList["TIDYFI"] = function(msg)
            SlashCommands.Handle(msg)
        end
    end
end
