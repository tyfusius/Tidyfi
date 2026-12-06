local _, ns = ...
ns = ns or {}

local SettingsUI = {}
ns.SettingsUI = SettingsUI

SettingsUI.canvasFrame = nil
SettingsUI.configFrame = nil
SettingsUI.category = nil
SettingsUI.categoryID = nil
SettingsUI.selectedMatchType = "zone"
SettingsUI.selectedPlaylist = nil
SettingsUI.widgets = {}

local MAX_QUICK_PICK_BUTTONS = 6
local MAX_RULE_ROWS = 7

--------------------------------------------------------------------------------
-- UI Helper Primitives (Zero Blizzard Frame Mutation)
--------------------------------------------------------------------------------

local function setTextSafe(obj, text)
    if obj and type(obj.SetText) == "function" then
        obj:SetText(text)
    end
end

local function createBackground(frame, r, g, b, a)
    if not frame or type(frame.CreateTexture) ~= "function" then
        return nil
    end
    local tex = frame:CreateTexture(nil, "BACKGROUND")
    if tex then
        if type(tex.SetColorTexture) == "function" then
            tex:SetColorTexture(r, g, b, a or 1)
        end
        if type(tex.SetAllPoints) == "function" then
            tex:SetAllPoints(frame)
        end
    end
    return tex
end

local function createAccentLine(parent, anchorPoint, x, y, width, r, g, b, a)
    if not parent or type(parent.CreateTexture) ~= "function" then
        return nil
    end
    local tex = parent:CreateTexture(nil, "ARTWORK")
    if tex then
        if type(tex.SetColorTexture) == "function" then
            tex:SetColorTexture(r, g, b, a or 1)
        end
        if type(tex.SetPoint) == "function" then
            tex:SetPoint(anchorPoint, parent, anchorPoint, x, y)
        end
        if type(tex.SetSize) == "function" then
            tex:SetSize(width, 1)
        end
    end
    return tex
end

local function createCheckbox(parent, labelText, x, y, onToggle)
    local cb = _G.CreateFrame("CheckButton", nil, parent, "UICheckButtonTemplate")
    if not cb then
        return nil
    end
    if type(cb.SetPoint) == "function" then
        cb:SetPoint("TOPLEFT", parent, "TOPLEFT", x, y)
    end
    if type(cb.SetSize) == "function" then
        cb:SetSize(24, 24)
    end

    local label = nil
    if type(cb.CreateFontString) == "function" then
        label = cb:CreateFontString(nil, "OVERLAY", "GameFontHighlight")
        if label then
            if type(label.SetPoint) == "function" then
                label:SetPoint("LEFT", cb, "RIGHT", 6, 0)
            end
            setTextSafe(label, labelText)
        end
    end

    if type(cb.SetScript) == "function" then
        cb:SetScript("OnClick", function(btn)
            local checked = false
            if type(btn.GetChecked) == "function" then
                checked = btn:GetChecked() and true or false
            end
            if type(onToggle) == "function" then
                onToggle(checked)
            end
        end)
    end

    return cb, label
end

local function createButton(parent, labelText, width, height, x, y, onClick)
    local btn = _G.CreateFrame("Button", nil, parent, "UIPanelButtonTemplate")
    if not btn then
        return nil
    end
    if type(btn.SetSize) == "function" then
        btn:SetSize(width, height)
    end
    if type(btn.SetPoint) == "function" then
        btn:SetPoint("TOPLEFT", parent, "TOPLEFT", x, y)
    end
    setTextSafe(btn, labelText)
    if type(btn.SetScript) == "function" then
        btn:SetScript("OnClick", function()
            if type(onClick) == "function" then
                onClick()
            end
        end)
    end
    return btn
end

--------------------------------------------------------------------------------
-- Shared Setting Mutators
--------------------------------------------------------------------------------

local function applyEnabled(value)
    local db = ns.EnsureDB()
    db.enabled = value and true or false
    if ns.ZoneTracker then
        ns.ZoneTracker.EnsureCombatLogging()
        ns.ZoneTracker.Refresh("SETTINGS_ENABLED")
    end
    ns.FireCallback("SETTINGS_CHANGED")
end

local function applyAutoCombatLog(value)
    local db = ns.EnsureDB()
    db.autoCombatLog = value and true or false
    if ns.ZoneTracker then
        ns.ZoneTracker.EnsureCombatLogging()
    end
    ns.FireCallback("SETTINGS_CHANGED")
end

local function applyShowDock(value)
    if ns.DockFrame then
        local ok, reason = ns.DockFrame:SetShown(value)
        if not ok and reason == "combat_lockdown" then
            ns.Print("Dock visibility update queued until combat ends.")
        end
    else
        local db = ns.EnsureDB()
        db.showDock = value and true or false
    end
    ns.FireCallback("SETTINGS_CHANGED")
end

local function applyDockLocked(value)
    if ns.DockFrame then
        ns.DockFrame:SetLocked(value)
    else
        local db = ns.EnsureDB()
        db.dockLocked = value and true or false
    end
    ns.FireCallback("SETTINGS_CHANGED")
end

local function applyDebug(value)
    local db = ns.EnsureDB()
    db.debug = value and true or false
    ns.FireCallback("SETTINGS_CHANGED")
end

local function applyZoneBeacon(value)
    local db = ns.EnsureDB()
    db.zoneBeaconEnabled = value and true or false
    ns.FireCallback("SETTINGS_CHANGED")
end

--------------------------------------------------------------------------------
-- Blizzard AddOns Settings Canvas Panel
--------------------------------------------------------------------------------

function SettingsUI:BuildBlizzardCanvas()
    if self.canvasFrame or type(_G.CreateFrame) ~= "function" then
        return
    end

    local panel = _G.CreateFrame("Frame")
    if not panel then
        return
    end
    self.canvasFrame = panel
    self.widgets.canvas = {}

    if type(panel.CreateFontString) == "function" then
        local title = panel:CreateFontString(nil, "ARTWORK", "GameFontNormalLarge")
        if title and type(title.SetPoint) == "function" then
            title:SetPoint("TOPLEFT", panel, "TOPLEFT", 16, -16)
        end
        setTextSafe(title, "|cffd4af37Tidyfi|r — WoW Forever Music Companion")

        local subtitle = panel:CreateFontString(nil, "ARTWORK", "GameFontHighlightSmall")
        if subtitle and type(subtitle.SetPoint) == "function" then
            subtitle:SetPoint("TOPLEFT", panel, "TOPLEFT", 16, -42)
        end
        setTextSafe(subtitle, "Bind zones, subzones, maps, and instances to your TIDAL playlists and align the desktop overlay dock.")

        local statusLabel = panel:CreateFontString(nil, "ARTWORK", "GameFontNormal")
        if statusLabel and type(statusLabel.SetPoint) == "function" then
            statusLabel:SetPoint("TOPLEFT", panel, "TOPLEFT", 16, -264)
        end
        self.widgets.canvas.statusLabel = statusLabel

        local reloadTip = panel:CreateFontString(nil, "ARTWORK", "GameFontDisableSmall")
        if reloadTip and type(reloadTip.SetPoint) == "function" then
            reloadTip:SetPoint("TOPLEFT", panel, "TOPLEFT", 16, -354)
        end
        setTextSafe(reloadTip, "Live Zone Beacon streams open-world zones and subzones directly to the Tidyfi Windows overlay without /reload.")
    end

    self.widgets.canvas.cbEnabled = createCheckbox(panel, "Enable Tidyfi", 16, -74, applyEnabled)
    self.widgets.canvas.cbBeacon = createCheckbox(panel, "Live Zone Beacon (instant open-world & subzone playlist switching)", 16, -104, applyZoneBeacon)
    self.widgets.canvas.cbAutoLog = createCheckbox(panel, "Auto Combat Log for Instance Zoning (never turns off existing raid logs)", 16, -134, applyAutoCombatLog)
    self.widgets.canvas.cbShowDock = createCheckbox(panel, "Show HUD Dock Anchor", 16, -164, applyShowDock)
    self.widgets.canvas.cbLockDock = createCheckbox(panel, "Lock HUD Dock Position", 16, -194, applyDockLocked)
    self.widgets.canvas.cbDebug = createCheckbox(panel, "Debug Chat Messages", 16, -224, applyDebug)

    createButton(panel, "Open Zone Rule Manager (/tidyfi)", 230, 26, 16, -304, function()
        self:ShowConfigWindow()
    end)

    createButton(panel, "Reset Dock Position", 150, 26, 258, -304, function()
        if ns.DockFrame then
            ns.DockFrame:ResetPosition()
            ns.Print("HUD Dock position reset to default.")
        end
    end)

    local settingsAPI = _G.Settings
    if ns.CanAccessTable(settingsAPI)
        and type(settingsAPI.RegisterCanvasLayoutCategory) == "function"
        and type(settingsAPI.RegisterAddOnCategory) == "function"
    then
        local category = settingsAPI.RegisterCanvasLayoutCategory(panel, "Tidyfi")
        if category then
            settingsAPI.RegisterAddOnCategory(category)
            self.category = category
            if type(category.GetID) == "function" then
                self.categoryID = category:GetID()
            elseif ns.CanAccessTable(category) and category.ID ~= nil then
                self.categoryID = category.ID
            end
        end
    end
end

--------------------------------------------------------------------------------
-- Standalone /tidyfi Configuration & Zone-Binding Window
--------------------------------------------------------------------------------

function SettingsUI:SaveCurrentZoneBindingFromUI()
    local db = ns.EnsureDB()
    local zoneInfo = ns.ZoneTracker and ns.ZoneTracker.ReadCurrentZone() or db.lastZone
    local matchType = self.selectedMatchType or "zone"
    local matchValue = ns.ZoneTracker and ns.ZoneTracker.GetMatchValueForType(zoneInfo, matchType) or ""
    if matchValue == "" then
        ns.Print("Current location has no value for match type '" .. matchType .. "'.")
        return false
    end

    local rawInput = ""
    if self.widgets.playlistInput and type(self.widgets.playlistInput.GetText) == "function" then
        rawInput = ns.Trim(self.widgets.playlistInput:GetText())
    end
    if rawInput == "" then
        ns.Print("Enter a playlist name/ID or pick a synced playlist first.")
        return false
    end

    local playlistId = rawInput
    local playlistName = rawInput
    local playlistUrl = ""

    local found = ns.FindPlaylistByQuery(rawInput)
    if found then
        playlistId = ns.SafeString(found.id, rawInput)
        playlistName = ns.SafeString(found.name, playlistId)
        playlistUrl = ns.SafeString(found.url, "")
    elseif self.selectedPlaylist and ns.Trim(self.selectedPlaylist.name):lower() == rawInput:lower() then
        playlistId = ns.SafeString(self.selectedPlaylist.id, rawInput)
        playlistName = ns.SafeString(self.selectedPlaylist.name, playlistId)
        playlistUrl = ns.SafeString(self.selectedPlaylist.url, "")
    elseif rawInput:match("^https?://") then
        local extractedId = rawInput:match("/playlist/([^/%?#]+)")
        if extractedId and extractedId ~= "" then
            playlistId = extractedId
            playlistName = extractedId
        end
        playlistUrl = rawInput
    end

    local shuffle = false
    if self.widgets.cbBindShuffle and type(self.widgets.cbBindShuffle.GetChecked) == "function" then
        shuffle = self.widgets.cbBindShuffle:GetChecked() and true or false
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
        ns.Print("Could not save rule: " .. ns.SafeString(err, "unknown error"))
        return false
    end

    if ns.ZoneTracker then
        ns.ZoneTracker.Refresh("UI_SAVE_RULE")
    end
    ns.Print("Bound [" .. key .. "] -> " .. playlistName .. (shuffle and " (Shuffle)" or "") .. ". Type /reload to sync to desktop.")
    return true
end

function SettingsUI:UnbindCurrentZoneFromUI()
    local db = ns.EnsureDB()
    local targetKey = db.lastZone and db.lastZone.matchedRuleKey or ""
    if targetKey == "" and ns.ZoneTracker then
        local zoneInfo = ns.ZoneTracker.ReadCurrentZone()
        local matchType = self.selectedMatchType or "zone"
        local matchValue = ns.ZoneTracker.GetMatchValueForType(zoneInfo, matchType)
        targetKey = ns.NormalizeRuleKey(matchType, matchValue) or ""
    end

    if targetKey == "" then
        ns.Print("No matching rule found for the current zone.")
        return false
    end

    local removed, removedKey = ns.RemoveZoneRule(targetKey)
    if removed then
        if ns.ZoneTracker then
            ns.ZoneTracker.Refresh("UI_UNBIND_RULE")
        end
        ns.Print("Removed rule [" .. removedKey .. "]. Type /reload to sync to desktop.")
        return true
    end

    ns.Print("No rule found for [" .. targetKey .. "].")
    return false
end

function SettingsUI:BuildConfigWindow()
    if self.configFrame or type(_G.CreateFrame) ~= "function" then
        return
    end

    local frame = _G.CreateFrame("Frame", "TidyfiConfigFrame", _G.UIParent)
    if not frame then
        return
    end
    self.configFrame = frame

    if type(frame.SetSize) == "function" then
        frame:SetSize(560, 560)
    end
    if type(frame.SetPoint) == "function" then
        frame:SetPoint("CENTER", _G.UIParent, "CENTER", 0, 0)
    end
    if type(frame.SetFrameStrata) == "function" then
        frame:SetFrameStrata("DIALOG")
    end
    if type(frame.SetClampedToScreen) == "function" then
        frame:SetClampedToScreen(true)
    end
    if type(frame.SetMovable) == "function" then
        frame:SetMovable(true)
    end
    if type(frame.EnableMouse) == "function" then
        frame:EnableMouse(true)
    end
    if type(frame.RegisterForDrag) == "function" then
        frame:RegisterForDrag("LeftButton")
    end
    if type(frame.SetScript) == "function" then
        frame:SetScript("OnDragStart", function(f)
            if not ns.InCombatLockdown() and type(f.StartMoving) == "function" then
                f:StartMoving()
            end
        end)
        frame:SetScript("OnDragStop", function(f)
            if type(f.StopMovingOrSizing) == "function" then
                f:StopMovingOrSizing()
            end
        end)
    end

    createBackground(frame, 0.06, 0.07, 0.09, 0.95)
    createAccentLine(frame, "TOPLEFT", 0, 0, 560, 0.83, 0.69, 0.22, 0.85)
    createAccentLine(frame, "TOPLEFT", 16, -42, 528, 0.83, 0.69, 0.22, 0.35)

    -- Register for Escape-key dismissal cleanly at initialization (not file load time).
    if ns.CanAccessTable(_G.UISpecialFrames) then
        local exists = false
        for i = 1, #_G.UISpecialFrames do
            if _G.UISpecialFrames[i] == "TidyfiConfigFrame" then
                exists = true
                break
            end
        end
        if not exists then
            table.insert(_G.UISpecialFrames, "TidyfiConfigFrame")
        end
    end

    if type(frame.CreateFontString) == "function" then
        local header = frame:CreateFontString(nil, "OVERLAY", "GameFontNormalLarge")
        if header and type(header.SetPoint) == "function" then
            header:SetPoint("TOPLEFT", frame, "TOPLEFT", 16, -14)
        end
        setTextSafe(header, "|cffd4af37Tidyfi|r — Settings & Zone Rules")
    end

    createButton(frame, "X", 24, 22, 524, -10, function()
        self:HideConfigWindow()
    end)

    -- Section 1: Checkboxes (2 columns)
    self.widgets.cbEnabled = createCheckbox(frame, "Enable Tidyfi", 16, -54, applyEnabled)
    self.widgets.cbAutoLog = createCheckbox(frame, "Auto Combat Log for Live Zoning", 16, -80, applyAutoCombatLog)
    self.widgets.cbDebug = createCheckbox(frame, "Debug Chat Messages", 16, -106, applyDebug)

    self.widgets.cbShowDock = createCheckbox(frame, "Show HUD Dock Anchor", 300, -54, applyShowDock)
    self.widgets.cbLockDock = createCheckbox(frame, "Lock HUD Dock", 300, -80, applyDockLocked)

    createAccentLine(frame, "TOPLEFT", 16, -138, 528, 0.83, 0.69, 0.22, 0.25)

    -- Section 2: Current Zone Summary
    if type(frame.CreateFontString) == "function" then
        local secZone = frame:CreateFontString(nil, "OVERLAY", "GameFontNormal")
        if secZone and type(secZone.SetPoint) == "function" then
            secZone:SetPoint("TOPLEFT", frame, "TOPLEFT", 16, -148)
        end
        setTextSafe(secZone, "|cffd4af37Current Zone|r")

        local zoneSummary = frame:CreateFontString(nil, "OVERLAY", "GameFontHighlightSmall")
        if zoneSummary and type(zoneSummary.SetPoint) == "function" then
            zoneSummary:SetPoint("TOPLEFT", frame, "TOPLEFT", 16, -168)
            zoneSummary:SetPoint("TOPRIGHT", frame, "TOPRIGHT", -16, -168)
        end
        if zoneSummary and type(zoneSummary.SetJustifyH) == "function" then
            zoneSummary:SetJustifyH("LEFT")
        end
        self.widgets.zoneSummary = zoneSummary

        local matchedSummary = frame:CreateFontString(nil, "OVERLAY", "GameFontNormalSmall")
        if matchedSummary and type(matchedSummary.SetPoint) == "function" then
            matchedSummary:SetPoint("TOPLEFT", frame, "TOPLEFT", 16, -188)
        end
        self.widgets.matchedSummary = matchedSummary
    end

    createAccentLine(frame, "TOPLEFT", 16, -212, 528, 0.83, 0.69, 0.22, 0.25)

    -- Section 3: Bind Current Zone
    if type(frame.CreateFontString) == "function" then
        local secBind = frame:CreateFontString(nil, "OVERLAY", "GameFontNormal")
        if secBind and type(secBind.SetPoint) == "function" then
            secBind:SetPoint("TOPLEFT", frame, "TOPLEFT", 16, -222)
        end
        setTextSafe(secBind, "|cffd4af37Bind Current Zone|r")
    end

    self.widgets.matchTypeButtons = {}
    local matchTypes = {
        { id = "zone", label = "Zone" },
        { id = "instance", label = "Instance" },
        { id = "map", label = "Map ID" },
        { id = "subzone", label = "Subzone" },
    }
    for i = 1, #matchTypes do
        local entry = matchTypes[i]
        local btn = createButton(frame, entry.label, 84, 22, 16 + (i - 1) * 90, -244, function()
            self.selectedMatchType = entry.id
            self:Refresh()
        end)
        self.widgets.matchTypeButtons[entry.id] = btn
    end

    -- Playlist EditBox
    local editBox = _G.CreateFrame("EditBox", nil, frame, "InputBoxTemplate")
    if editBox then
        if type(editBox.SetSize) == "function" then
            editBox:SetSize(280, 24)
        end
        if type(editBox.SetPoint) == "function" then
            editBox:SetPoint("TOPLEFT", frame, "TOPLEFT", 22, -276)
        end
        if type(editBox.SetAutoFocus) == "function" then
            editBox:SetAutoFocus(false)
        end
        self.widgets.playlistInput = editBox
    end

    self.widgets.cbBindShuffle = createCheckbox(frame, "Shuffle", 312, -276, nil)

    createButton(frame, "Save Rule", 86, 24, 386, -276, function()
        self:SaveCurrentZoneBindingFromUI()
    end)

    createButton(frame, "Unbind", 68, 24, 476, -276, function()
        self:UnbindCurrentZoneFromUI()
    end)

    -- Quick-pick synced playlists
    if type(frame.CreateFontString) == "function" then
        local qpLabel = frame:CreateFontString(nil, "OVERLAY", "GameFontHighlightSmall")
        if qpLabel and type(qpLabel.SetPoint) == "function" then
            qpLabel:SetPoint("TOPLEFT", frame, "TOPLEFT", 16, -308)
        end
        setTextSafe(qpLabel, "Synced TIDAL Playlists (click to fill):")
        self.widgets.quickPickLabel = qpLabel
    end

    self.widgets.quickPickButtons = {}
    for i = 1, MAX_QUICK_PICK_BUTTONS do
        local col = (i - 1) % 3
        local row = math.floor((i - 1) / 3)
        local btn = createButton(frame, "", 168, 22, 16 + col * 176, -326 - row * 26, function()
            local db = ns.EnsureDB()
            local pl = db.syncedPlaylists[i]
            if ns.CanAccessTable(pl) then
                self.selectedPlaylist = pl
                setTextSafe(self.widgets.playlistInput, ns.SafeString(pl.name, pl.id))
            end
        end)
        self.widgets.quickPickButtons[i] = btn
    end

    createAccentLine(frame, "TOPLEFT", 16, -384, 528, 0.83, 0.69, 0.22, 0.25)

    -- Section 4: Configured Zone Rules
    if type(frame.CreateFontString) == "function" then
        local secRules = frame:CreateFontString(nil, "OVERLAY", "GameFontNormal")
        if secRules and type(secRules.SetPoint) == "function" then
            secRules:SetPoint("TOPLEFT", frame, "TOPLEFT", 16, -392)
        end
        setTextSafe(secRules, "|cffd4af37Configured Zone Rules|r")
        self.widgets.rulesHeader = secRules
    end

    self.widgets.ruleRows = {}
    for i = 1, MAX_RULE_ROWS do
        local rowY = -414 - (i - 1) * 18
        local rowText = nil
        if type(frame.CreateFontString) == "function" then
            rowText = frame:CreateFontString(nil, "OVERLAY", "GameFontHighlightSmall")
            if rowText and type(rowText.SetPoint) == "function" then
                rowText:SetPoint("TOPLEFT", frame, "TOPLEFT", 16, rowY)
            end
        end
        local delBtn = createButton(frame, "Delete", 56, 16, 488, rowY + 2, function()
            local rowData = self.widgets.ruleRows[i]
            if rowData and rowData.ruleKey then
                local ok = ns.RemoveZoneRule(rowData.ruleKey)
                if ok and ns.ZoneTracker then
                    ns.ZoneTracker.Refresh("UI_DELETE_RULE")
                end
            end
        end)
        self.widgets.ruleRows[i] = {
            text = rowText,
            deleteBtn = delBtn,
            ruleKey = nil,
        }
    end

    if type(frame.CreateFontString) == "function" then
        local footer = frame:CreateFontString(nil, "OVERLAY", "GameFontDisableSmall")
        if footer and type(footer.SetPoint) == "function" then
            footer:SetPoint("BOTTOMLEFT", frame, "BOTTOMLEFT", 16, 12)
        end
        setTextSafe(footer, "Type /reload after adding in-game rules so the Tidyfi desktop overlay imports them immediately.")
    end

    if type(frame.Hide) == "function" then
        frame:Hide()
    end
end

function SettingsUI:Init()
    self:BuildBlizzardCanvas()
    self:BuildConfigWindow()

    ns.RegisterCallback("DB_READY", function() self:Refresh() end)
    ns.RegisterCallback("ZONE_UPDATED", function() self:Refresh() end)
    ns.RegisterCallback("RULES_CHANGED", function() self:Refresh() end)
    ns.RegisterCallback("SETTINGS_CHANGED", function() self:Refresh() end)
    ns.RegisterCallback("DOCK_CHANGED", function() self:Refresh() end)

    self:Refresh()
end

function SettingsUI:Refresh()
    local db = ns.EnsureDB()

    local function syncCheck(cb, val)
        if cb and type(cb.SetChecked) == "function" then
            cb:SetChecked(val and true or false)
        end
    end

    -- Sync Blizzard canvas checkboxes
    if self.widgets.canvas then
        syncCheck(self.widgets.canvas.cbEnabled, db.enabled)
        syncCheck(self.widgets.canvas.cbBeacon, db.zoneBeaconEnabled ~= false)
        syncCheck(self.widgets.canvas.cbAutoLog, db.autoCombatLog)
        syncCheck(self.widgets.canvas.cbShowDock, db.showDock)
        syncCheck(self.widgets.canvas.cbLockDock, db.dockLocked)
        syncCheck(self.widgets.canvas.cbDebug, db.debug)

        local lz = db.lastZone
        local matchedText = "None"
        if lz.matchedRuleKey ~= "" and ns.CanAccessTable(db.zoneRules[lz.matchedRuleKey]) then
            local r = db.zoneRules[lz.matchedRuleKey]
            matchedText = ns.SafeString(r.playlistName, r.playlistId)
        end
        setTextSafe(
            self.widgets.canvas.statusLabel,
            string.format(
                "Current Zone: %s  |  Matched Playlist: %s  |  Synced Playlists: %d",
                lz.zone ~= "" and lz.zone or "Unknown",
                matchedText,
                #db.syncedPlaylists
            )
        )
    end

    -- Sync standalone config window
    syncCheck(self.widgets.cbEnabled, db.enabled)
    syncCheck(self.widgets.cbAutoLog, db.autoCombatLog)
    syncCheck(self.widgets.cbShowDock, db.showDock)
    syncCheck(self.widgets.cbLockDock, db.dockLocked)
    syncCheck(self.widgets.cbDebug, db.debug)

    local lz = db.lastZone
    setTextSafe(
        self.widgets.zoneSummary,
        string.format(
            "Zone: %s  |  Subzone: %s  |  Instance ID: %d  |  Map ID: %d",
            lz.zone ~= "" and lz.zone or "-",
            lz.subZone ~= "" and lz.subZone or "-",
            lz.instanceID or 0,
            lz.uiMapID or 0
        )
    )

    local matchedLine = "Matched Playlist: None"
    if lz.matchedRuleKey ~= "" and ns.CanAccessTable(db.zoneRules[lz.matchedRuleKey]) then
        local r = db.zoneRules[lz.matchedRuleKey]
        matchedLine = "Matched Playlist: " .. ns.SafeString(r.playlistName, r.playlistId) .. " [" .. lz.matchedRuleKey .. "]"
    end
    setTextSafe(self.widgets.matchedSummary, matchedLine)

    -- Match type button highlights
    if self.widgets.matchTypeButtons then
        local labels = { zone = "Zone", instance = "Instance", map = "Map ID", subzone = "Subzone" }
        for mt, btn in pairs(self.widgets.matchTypeButtons) do
            if mt == self.selectedMatchType then
                setTextSafe(btn, "|cffd4af37*" .. labels[mt] .. "*|r")
            else
                setTextSafe(btn, labels[mt])
            end
        end
    end

    -- Quick-pick synced playlists
    if self.widgets.quickPickButtons then
        local playlists = db.syncedPlaylists
        for i = 1, MAX_QUICK_PICK_BUTTONS do
            local btn = self.widgets.quickPickButtons[i]
            local pl = playlists[i]
            if btn then
                if ns.CanAccessTable(pl) then
                    local name = ns.SafeString(pl.name, pl.id)
                    if #name > 22 then
                        name = name:sub(1, 20) .. ".."
                    end
                    setTextSafe(btn, "#" .. i .. " " .. name)
                    if type(btn.Show) == "function" then btn:Show() end
                else
                    if type(btn.Hide) == "function" then btn:Hide() end
                end
            end
        end
    end

    -- Configured rules list
    local sorted = ns.ListRulesSorted()
    if self.widgets.rulesHeader then
        setTextSafe(self.widgets.rulesHeader, string.format("|cffd4af37Configured Zone Rules|r (%d)", #sorted))
    end
    if self.widgets.ruleRows then
        for i = 1, MAX_RULE_ROWS do
            local row = self.widgets.ruleRows[i]
            local item = sorted[i]
            if row then
                if item then
                    row.ruleKey = item.key
                    local r = item.rule
                    local label = string.format(
                        "[%s] %s -> %s%s",
                        ns.SafeString(r.matchType, "zone"),
                        ns.SafeString(r.matchValue, item.key),
                        ns.SafeString(r.playlistName, r.playlistId),
                        r.shuffle and " (Shuffle)" or ""
                    )
                    setTextSafe(row.text, label)
                    if row.text and type(row.text.Show) == "function" then row.text:Show() end
                    if row.deleteBtn and type(row.deleteBtn.Show) == "function" then row.deleteBtn:Show() end
                else
                    row.ruleKey = nil
                    if i == 1 and #sorted == 0 then
                        setTextSafe(row.text, "|cff8a9099No zone rules configured yet. Use Bind Current Zone above or /tidyfi bind.|r")
                        if row.text and type(row.text.Show) == "function" then row.text:Show() end
                    else
                        setTextSafe(row.text, "")
                        if row.text and type(row.text.Hide) == "function" then row.text:Hide() end
                    end
                    if row.deleteBtn and type(row.deleteBtn.Hide) == "function" then row.deleteBtn:Hide() end
                end
            end
        end
    end
end

function SettingsUI:ShowConfigWindow()
    if not self.configFrame then
        return false
    end
    if ns.InCombatLockdown() then
        ns.Print("Cannot open Tidyfi config window during combat.")
        return false
    end
    self:Refresh()
    if type(self.configFrame.Show) == "function" then
        self.configFrame:Show()
    end
    return true
end

function SettingsUI:HideConfigWindow()
    if not self.configFrame then
        return false
    end
    if ns.InCombatLockdown() then
        return false
    end
    if type(self.configFrame.Hide) == "function" then
        self.configFrame:Hide()
    end
    return true
end

function SettingsUI:ToggleConfigWindow()
    if not self.configFrame then
        return false
    end
    if ns.InCombatLockdown() then
        ns.Print("Cannot toggle Tidyfi config window during combat.")
        return false
    end
    local isShown = type(self.configFrame.IsShown) == "function" and self.configFrame:IsShown()
    if isShown then
        return self:HideConfigWindow()
    else
        return self:ShowConfigWindow()
    end
end

function ns.OpenSettings()
    if ns.InCombatLockdown() then
        ns.Print("Cannot open Blizzard Settings during combat.")
        return false
    end
    local settingsAPI = _G.Settings
    if ns.CanAccessTable(settingsAPI)
        and type(settingsAPI.OpenToCategory) == "function"
        and SettingsUI.categoryID ~= nil
    then
        settingsAPI.OpenToCategory(SettingsUI.categoryID)
        return true
    end
    return SettingsUI:ShowConfigWindow()
end
