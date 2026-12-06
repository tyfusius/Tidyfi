local _, ns = ...
ns = ns or {}

local ZoneTracker = {}
ns.ZoneTracker = ZoneTracker

ZoneTracker.startedCombatLog = false
ZoneTracker.currentZone = nil
ZoneTracker.matchedRuleKey = ""
ZoneTracker.matchedRule = nil

--------------------------------------------------------------------------------
-- Zone & Instance Reading (Secret-Value Guarded)
--------------------------------------------------------------------------------

function ZoneTracker.ReadCurrentZone()
    local realZone = ""
    if type(_G.GetRealZoneText) == "function" then
        realZone = ns.Trim(ns.SafeString(_G.GetRealZoneText(), ""))
    end

    local zoneText = ""
    if type(_G.GetZoneText) == "function" then
        zoneText = ns.Trim(ns.SafeString(_G.GetZoneText(), ""))
    end

    local subZone = ""
    if type(_G.GetSubZoneText) == "function" then
        subZone = ns.Trim(ns.SafeString(_G.GetSubZoneText(), ""))
    end

    local instanceName = ""
    local instanceType = "none"
    local instanceID = 0
    if type(_G.GetInstanceInfo) == "function" then
        local name, instType, _, _, _, _, _, instID = _G.GetInstanceInfo()
        instanceName = ns.Trim(ns.SafeString(name, ""))
        local safeType = ns.Trim(ns.SafeString(instType, ""))
        if safeType ~= "" then
            instanceType = safeType
        end
        instanceID = ns.SafeNumber(instID, 0)
    end

    local uiMapID = 0
    local mapName = ""
    local cMap = _G.C_Map
    if ns.CanAccessTable(cMap) then
        if type(cMap.GetBestMapForUnit) == "function" then
            uiMapID = ns.SafeNumber(cMap.GetBestMapForUnit("player"), 0)
        end
        if uiMapID > 0 and type(cMap.GetMapInfo) == "function" then
            local mapInfo = cMap.GetMapInfo(uiMapID)
            if ns.CanAccessTable(mapInfo) then
                mapName = ns.Trim(ns.SafeString(mapInfo.name, ""))
            end
        end
    end

    local zone = realZone
    if zone == "" then
        zone = zoneText
    end
    if zone == "" then
        zone = mapName
    end
    if zone == "" then
        zone = instanceName
    end

    local updatedAt = 0
    if type(_G.time) == "function" then
        updatedAt = ns.SafeNumber(_G.time(), 0)
    end

    return {
        zone = zone,
        subZone = subZone,
        instanceName = instanceName,
        instanceType = instanceType,
        instanceID = instanceID,
        uiMapID = uiMapID,
        mapName = mapName,
        updatedAt = updatedAt,
    }
end

--------------------------------------------------------------------------------
-- Zone Rule Matching (Strict Priority: instance > map > subzone > zone)
--------------------------------------------------------------------------------

local function findEnabledRule(rules, expectedType, targetValue)
    local target = ns.Trim(targetValue):lower()
    if target == "" then
        return nil, nil
    end

    -- Fast path via canonical key
    local canonicalKey = expectedType .. ":" .. target
    local direct = rules[canonicalKey]
    if ns.CanAccessTable(direct) and direct.enabled ~= false then
        local mt = ns.Trim(direct.matchType):lower()
        if mt == "" then
            mt = expectedType
        end
        if mt == expectedType then
            return canonicalKey, direct
        end
    end

    -- Deterministic fallback scan (handles manually edited keys or mixed case)
    local bestKey = nil
    local bestRule = nil
    for key, rule in pairs(rules) do
        if type(key) == "string" and ns.CanAccessTable(rule) and rule.enabled ~= false then
            local mt = ns.Trim(rule.matchType):lower()
            if mt == expectedType then
                local mv = ns.Trim(rule.matchValue):lower()
                if mv == target then
                    if bestKey == nil or key < bestKey then
                        bestKey = key
                        bestRule = rule
                    end
                end
            end
        end
    end

    return bestKey, bestRule
end

function ZoneTracker.MatchRule(zoneInfo, rules)
    if not ns.CanAccessTable(zoneInfo) or not ns.CanAccessTable(rules) then
        return nil, nil
    end

    -- 1. instance (matching instanceID or instanceName)
    local instanceID = ns.SafeNumber(zoneInfo.instanceID, 0)
    if instanceID > 0 then
        local k, r = findEnabledRule(rules, "instance", tostring(instanceID))
        if k then
            return k, r
        end
    end
    local instanceName = ns.Trim(zoneInfo.instanceName)
    if instanceName ~= "" then
        local k, r = findEnabledRule(rules, "instance", instanceName)
        if k then
            return k, r
        end
    end

    -- 2. map (matching uiMapID)
    local uiMapID = ns.SafeNumber(zoneInfo.uiMapID, 0)
    if uiMapID > 0 then
        local k, r = findEnabledRule(rules, "map", tostring(uiMapID))
        if k then
            return k, r
        end
    end

    -- 3. subzone (matching explicit subzone rule, then Zone rule matching subZone)
    local subZone = ns.Trim(zoneInfo.subZone)
    if subZone ~= "" then
        local k, r = findEnabledRule(rules, "subzone", subZone)
        if k then
            return k, r
        end
        local zk, zr = findEnabledRule(rules, "zone", subZone)
        if zk then
            return zk, zr
        end
    end

    -- 4. zone (matching zone or instanceName)
    local zone = ns.Trim(zoneInfo.zone)
    if zone ~= "" then
        local k, r = findEnabledRule(rules, "zone", zone)
        if k then
            return k, r
        end
    end
    if instanceName ~= "" then
        local k, r = findEnabledRule(rules, "zone", instanceName)
        if k then
            return k, r
        end
    end

    return nil, nil
end

--------------------------------------------------------------------------------
-- Auto Combat Logging (Never Interrupts External / Raid Combat Logs)
--------------------------------------------------------------------------------

function ZoneTracker.IsCombatLoggingActive()
    if type(_G.LoggingCombat) ~= "function" then
        return false
    end
    local state = _G.LoggingCombat()
    if ns.IsSecretValue(state) then
        return false
    end
    return state and true or false
end

function ZoneTracker.EnsureCombatLogging()
    local db = ns.EnsureDB()
    if type(_G.LoggingCombat) ~= "function" then
        return false, "unavailable"
    end

    local active = ZoneTracker.IsCombatLoggingActive()

    if db.enabled and db.autoCombatLog then
        if not active then
            _G.LoggingCombat(true)
            ZoneTracker.startedCombatLog = true
            ns.DebugPrint("Auto Combat Log enabled for live zoning detection.")
            return true, "started"
        end
        return true, "already_active"
    else
        if ZoneTracker.startedCombatLog then
            if active then
                _G.LoggingCombat(false)
            end
            ZoneTracker.startedCombatLog = false
            ns.DebugPrint("Disabled combat logging started by Tidyfi.")
            return false, "stopped"
        end
        -- Never disable an externally started combat log (e.g. raid logging).
        return active, "preserved"
    end
end

--------------------------------------------------------------------------------
-- Zone Refresh & Notification
--------------------------------------------------------------------------------

function ZoneTracker.GetMatchValueForType(zoneInfo, matchType)
    if not ns.CanAccessTable(zoneInfo) then
        return ""
    end
    local mt = ns.Trim(matchType):lower()
    if mt == "zone" then
        return ns.Trim(zoneInfo.zone)
    elseif mt == "subzone" then
        return ns.Trim(zoneInfo.subZone)
    elseif mt == "map" then
        local mapID = ns.SafeNumber(zoneInfo.uiMapID, 0)
        if mapID > 0 then
            return tostring(mapID)
        end
        return ""
    elseif mt == "instance" then
        local instID = ns.SafeNumber(zoneInfo.instanceID, 0)
        if instID > 0 then
            return tostring(instID)
        end
        return ns.Trim(zoneInfo.instanceName)
    end
    return ""
end

function ZoneTracker.Refresh(reason)
    local db = ns.EnsureDB()
    local prevKey = ZoneTracker.matchedRuleKey or ""
    local zoneInfo = ZoneTracker.ReadCurrentZone()

    local matchedKey, matchedRule = nil, nil
    if db.enabled then
        matchedKey, matchedRule = ZoneTracker.MatchRule(zoneInfo, db.zoneRules)
    end

    db.lastZone.zone = zoneInfo.zone
    db.lastZone.subZone = zoneInfo.subZone
    db.lastZone.instanceName = zoneInfo.instanceName
    db.lastZone.instanceType = zoneInfo.instanceType
    db.lastZone.instanceID = zoneInfo.instanceID
    db.lastZone.uiMapID = zoneInfo.uiMapID
    db.lastZone.matchedRuleKey = matchedKey or ""
    db.lastZone.updatedAt = zoneInfo.updatedAt

    ZoneTracker.currentZone = zoneInfo
    ZoneTracker.matchedRuleKey = matchedKey or ""
    ZoneTracker.matchedRule = matchedRule

    ns.FireCallback("ZONE_UPDATED", zoneInfo, matchedKey, matchedRule, reason)

    local newKey = matchedKey or ""
    if newKey ~= prevKey then
        if matchedRule then
            local label = ns.SafeString(matchedRule.playlistName, matchedRule.playlistId)
            ns.DebugPrint("Zone rule matched [" .. newKey .. "] -> " .. label)
        elseif prevKey ~= "" then
            local zLabel = zoneInfo.zone ~= "" and zoneInfo.zone or "Unknown"
            ns.DebugPrint("Zone cleared rule match (" .. zLabel .. ").")
        end
    end

    return zoneInfo, matchedKey, matchedRule
end
