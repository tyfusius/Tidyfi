local _, ns = ...
ns = ns or {}

local DockFrame = {}
ns.DockFrame = DockFrame

DockFrame.frame = nil
DockFrame.widgets = {}
DockFrame.pendingApply = false

local function createSolidTexture(parent, layer, r, g, b, a)
    if not parent or type(parent.CreateTexture) ~= "function" then
        return nil
    end
    local tex = parent:CreateTexture(nil, layer or "BACKGROUND")
    if tex and type(tex.SetColorTexture) == "function" then
        tex:SetColorTexture(r, g, b, a or 1)
    end
    return tex
end

local function createBorder(frame, r, g, b, a)
    local thickness = 1
    local top = createSolidTexture(frame, "BORDER", r, g, b, a)
    if top and type(top.SetPoint) == "function" then
        top:SetPoint("TOPLEFT", frame, "TOPLEFT", 0, 0)
        top:SetPoint("TOPRIGHT", frame, "TOPRIGHT", 0, 0)
        if type(top.SetHeight) == "function" then top:SetHeight(thickness) end
    end

    local bottom = createSolidTexture(frame, "BORDER", r, g, b, a)
    if bottom and type(bottom.SetPoint) == "function" then
        bottom:SetPoint("BOTTOMLEFT", frame, "BOTTOMLEFT", 0, 0)
        bottom:SetPoint("BOTTOMRIGHT", frame, "BOTTOMRIGHT", 0, 0)
        if type(bottom.SetHeight) == "function" then bottom:SetHeight(thickness) end
    end

    local left = createSolidTexture(frame, "BORDER", r, g, b, a)
    if left and type(left.SetPoint) == "function" then
        left:SetPoint("TOPLEFT", frame, "TOPLEFT", 0, 0)
        left:SetPoint("BOTTOMLEFT", frame, "BOTTOMLEFT", 0, 0)
        if type(left.SetWidth) == "function" then left:SetWidth(thickness) end
    end

    local right = createSolidTexture(frame, "BORDER", r, g, b, a)
    if right and type(right.SetPoint) == "function" then
        right:SetPoint("TOPRIGHT", frame, "TOPRIGHT", 0, 0)
        right:SetPoint("BOTTOMRIGHT", frame, "BOTTOMRIGHT", 0, 0)
        if type(right.SetWidth) == "function" then right:SetWidth(thickness) end
    end
end

function DockFrame:Init()
    if self.frame then
        return
    end
    if type(_G.CreateFrame) ~= "function" then
        return
    end

    local parent = _G.UIParent
    local frame = _G.CreateFrame("Frame", "TidyfiDockFrame", parent)
    if not frame then
        return
    end
    self.frame = frame

    if type(frame.SetFrameStrata) == "function" then
        frame:SetFrameStrata("MEDIUM")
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

    -- Obsidian background & muted gold border
    local bg = createSolidTexture(frame, "BACKGROUND", 0.05, 0.06, 0.08, 0.88)
    if bg and type(bg.SetAllPoints) == "function" then
        bg:SetAllPoints(frame)
    end

    local accent = createSolidTexture(frame, "ARTWORK", 0.83, 0.69, 0.22, 0.90)
    if accent and type(accent.SetPoint) == "function" then
        accent:SetPoint("TOPLEFT", frame, "TOPLEFT", 1, -1)
        accent:SetPoint("TOPRIGHT", frame, "TOPRIGHT", -1, -1)
        if type(accent.SetHeight) == "function" then
            accent:SetHeight(2)
        end
    end

    createBorder(frame, 0.83, 0.69, 0.22, 0.55)

    -- Header title + lock status
    if type(frame.CreateFontString) == "function" then
        local title = frame:CreateFontString(nil, "OVERLAY", "GameFontNormal")
        if title then
            if type(title.SetPoint) == "function" then
                title:SetPoint("TOPLEFT", frame, "TOPLEFT", 12, -10)
            end
            if type(title.SetText) == "function" then
                title:SetText("|cffd4af37TIDYFI|r |cff8a9099Overlay Anchor|r")
            end
            self.widgets.title = title
        end

        local lockText = frame:CreateFontString(nil, "OVERLAY", "GameFontNormalSmall")
        if lockText then
            if type(lockText.SetPoint) == "function" then
                lockText:SetPoint("TOPRIGHT", frame, "TOPRIGHT", -12, -11)
            end
            self.widgets.lockText = lockText
        end

        local zoneText = frame:CreateFontString(nil, "OVERLAY", "GameFontHighlight")
        if zoneText then
            if type(zoneText.SetPoint) == "function" then
                zoneText:SetPoint("TOPLEFT", frame, "TOPLEFT", 12, -34)
                zoneText:SetPoint("TOPRIGHT", frame, "TOPRIGHT", -12, -34)
            end
            if type(zoneText.SetJustifyH) == "function" then
                zoneText:SetJustifyH("LEFT")
            end
            self.widgets.zoneText = zoneText
        end

        local playlistText = frame:CreateFontString(nil, "OVERLAY", "GameFontNormal")
        if playlistText then
            if type(playlistText.SetPoint) == "function" then
                playlistText:SetPoint("TOPLEFT", frame, "TOPLEFT", 12, -58)
                playlistText:SetPoint("TOPRIGHT", frame, "TOPRIGHT", -12, -58)
            end
            if type(playlistText.SetJustifyH) == "function" then
                playlistText:SetJustifyH("LEFT")
            end
            self.widgets.playlistText = playlistText
        end

        local hintText = frame:CreateFontString(nil, "OVERLAY", "GameFontDisableSmall")
        if hintText then
            if type(hintText.SetPoint) == "function" then
                hintText:SetPoint("BOTTOMLEFT", frame, "BOTTOMLEFT", 12, 10)
            end
            if type(hintText.SetText) == "function" then
                hintText:SetText("Position Tidyfi desktop overlay over this slot  |  /tidyfi dock lock")
            end
            self.widgets.hintText = hintText
        end
    end

    if type(frame.SetScript) == "function" then
        frame:SetScript("OnDragStart", function(f)
            local db = ns.EnsureDB()
            if db.dockLocked or ns.InCombatLockdown() then
                return
            end
            if type(f.StartMoving) == "function" then
                f:StartMoving()
            end
        end)

        frame:SetScript("OnDragStop", function(f)
            if type(f.StopMovingOrSizing) == "function" then
                f:StopMovingOrSizing()
            end
            self:SaveCurrentPosition()
        end)
    end

    ns.RegisterCallback("ZONE_UPDATED", function()
        self:UpdateDisplay()
    end)
    ns.RegisterCallback("RULES_CHANGED", function()
        self:UpdateDisplay()
    end)
    ns.RegisterCallback("SETTINGS_CHANGED", function()
        self:UpdateDisplay()
    end)

    self:ApplyPosition()
    self:ApplyVisibility()
    self:UpdateDisplay()
end

function DockFrame:SaveCurrentPosition()
    if not self.frame or type(self.frame.GetPoint) ~= "function" then
        return false
    end
    local db = ns.EnsureDB()
    local point, _, relativePoint, x, y = self.frame:GetPoint()
    local safePoint = ns.SafeString(point, db.dockPoint.point)
    local safeRelPoint = ns.SafeString(relativePoint, db.dockPoint.relativePoint)
    local safeX = ns.SafeNumber(x, db.dockPoint.x)
    local safeY = ns.SafeNumber(y, db.dockPoint.y)

    db.dockPoint.point = safePoint ~= "" and safePoint or ns.DEFAULT_DOCK_POINT.point
    db.dockPoint.relativePoint = safeRelPoint ~= "" and safeRelPoint or ns.DEFAULT_DOCK_POINT.relativePoint
    db.dockPoint.x = math.floor(safeX + 0.5)
    db.dockPoint.y = math.floor(safeY + 0.5)

    ns.FireCallback("DOCK_CHANGED")
    return true
end

function DockFrame:ApplyPosition()
    if not self.frame then
        return false, "no_frame"
    end
    if ns.InCombatLockdown() then
        self.pendingApply = true
        return false, "combat_lockdown"
    end

    local db = ns.EnsureDB()
    local dp = db.dockPoint
    if type(self.frame.SetSize) == "function" then
        self.frame:SetSize(dp.width, dp.height)
    end
    if type(self.frame.ClearAllPoints) == "function" then
        self.frame:ClearAllPoints()
    end
    if type(self.frame.SetPoint) == "function" then
        self.frame:SetPoint(dp.point, _G.UIParent, dp.relativePoint, dp.x, dp.y)
    end
    return true, "ok"
end

function DockFrame:ApplyVisibility()
    if not self.frame then
        return false, "no_frame"
    end
    if ns.InCombatLockdown() then
        self.pendingApply = true
        return false, "combat_lockdown"
    end

    local db = ns.EnsureDB()
    if db.showDock then
        if type(self.frame.Show) == "function" then
            self.frame:Show()
        end
    else
        if type(self.frame.Hide) == "function" then
            self.frame:Hide()
        end
    end
    return true, "ok"
end

function DockFrame:FlushPending()
    if not self.pendingApply then
        return false
    end
    if ns.InCombatLockdown() then
        return false
    end
    self.pendingApply = false
    self:ApplyPosition()
    self:ApplyVisibility()
    self:UpdateDisplay()
    return true
end

function DockFrame:SetShown(shown)
    local db = ns.EnsureDB()
    db.showDock = shown and true or false
    local ok, reason = self:ApplyVisibility()
    self:UpdateDisplay()
    ns.FireCallback("DOCK_CHANGED")
    return ok, reason
end

function DockFrame:SetLocked(locked)
    local db = ns.EnsureDB()
    db.dockLocked = locked and true or false
    self:UpdateDisplay()
    ns.FireCallback("DOCK_CHANGED")
    return true
end

function DockFrame:ResetPosition()
    local db = ns.EnsureDB()
    db.dockPoint.point = ns.DEFAULT_DOCK_POINT.point
    db.dockPoint.relativePoint = ns.DEFAULT_DOCK_POINT.relativePoint
    db.dockPoint.x = ns.DEFAULT_DOCK_POINT.x
    db.dockPoint.y = ns.DEFAULT_DOCK_POINT.y
    db.dockPoint.width = ns.DEFAULT_DOCK_POINT.width
    db.dockPoint.height = ns.DEFAULT_DOCK_POINT.height

    local ok, reason = self:ApplyPosition()
    ns.FireCallback("DOCK_CHANGED")
    return ok, reason
end

function DockFrame:UpdateDisplay()
    if not self.frame then
        return
    end
    local db = ns.EnsureDB()
    local lz = db.lastZone

    if self.widgets.lockText and type(self.widgets.lockText.SetText) == "function" then
        if db.dockLocked then
            self.widgets.lockText:SetText("|cffff6b6bLOCKED|r")
        else
            self.widgets.lockText:SetText("|cff7dd87dDRAGGABLE|r")
        end
    end

    local zoneLabel = lz.zone ~= "" and lz.zone or "Unknown Zone"
    if lz.subZone ~= "" and lz.subZone ~= lz.zone then
        zoneLabel = zoneLabel .. " — " .. lz.subZone
    end
    if self.widgets.zoneText and type(self.widgets.zoneText.SetText) == "function" then
        self.widgets.zoneText:SetText("Zone: " .. zoneLabel)
    end

    local playlistLabel = "|cff8a9099No rule for this zone|r"
    if not db.enabled then
        playlistLabel = "|cffffa94dTidyfi paused|r"
    elseif lz.matchedRuleKey ~= "" and ns.CanAccessTable(db.zoneRules[lz.matchedRuleKey]) then
        local rule = db.zoneRules[lz.matchedRuleKey]
        local name = ns.SafeString(rule.playlistName, rule.playlistId)
        local suffix = rule.shuffle and " |cff9aa0a6(Shuffle)|r" or ""
        playlistLabel = "|cffd4af37Playlist:|r " .. name .. suffix
    end
    if self.widgets.playlistText and type(self.widgets.playlistText.SetText) == "function" then
        self.widgets.playlistText:SetText(playlistLabel)
    end
end
