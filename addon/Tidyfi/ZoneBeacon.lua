local _, ns = ...
ns = ns or {}

local ZoneBeacon = {}
ns.ZoneBeacon = ZoneBeacon

ZoneBeacon.CELL_COUNT = 28
ZoneBeacon.CELL_SIZE = 4
ZoneBeacon.HASH_MOD = 262139
ZoneBeacon.PREAMBLE = { 5, 3, 6, 2 } -- Magenta(101), Cyan(011), Yellow(110), Green(010)

ZoneBeacon.frame = nil
ZoneBeacon.cells = {}
ZoneBeacon.lastCells = nil

--------------------------------------------------------------------------------
-- Cross-Language 18-Bit Polynomial Hash (Matches Rust zone_beacon::hash18)
--------------------------------------------------------------------------------

function ZoneBeacon.Hash18(value)
    local s = ns.Trim(ns.SafeString(value, "")):lower()
    if s == "" then
        return 0
    end
    local h = 5381
    for i = 1, #s do
        local b = string.byte(s, i)
        h = (h * 131 + b) % ZoneBeacon.HASH_MOD
    end
    return h + 1
end

local function appendBits3(out, value, numCells)
    local v = math.floor(ns.SafeNumber(value, 0))
    if v < 0 then
        v = 0
    end
    local maxVal = (8 ^ numCells) - 1
    if v > maxVal then
        v = maxVal
    end
    for idx = numCells - 1, 0, -1 do
        local divisor = 8 ^ idx
        local chunk = math.floor(v / divisor) % 8
        out[#out + 1] = chunk
    end
end

function ZoneBeacon.EncodeCells(zoneInfo)
    local cells = {}
    for i = 1, #ZoneBeacon.PREAMBLE do
        cells[#cells + 1] = ZoneBeacon.PREAMBLE[i]
    end

    local zoneName = ""
    local subZoneName = ""
    local instanceID = 0
    local uiMapID = 0

    if ns.CanAccessTable(zoneInfo) then
        zoneName = ns.Trim(ns.SafeString(zoneInfo.zone, ""))
        subZoneName = ns.Trim(ns.SafeString(zoneInfo.subZone, ""))
        instanceID = ns.SafeNumber(zoneInfo.instanceID, 0)
        uiMapID = ns.SafeNumber(zoneInfo.uiMapID, 0)
    end

    local zoneHash = ZoneBeacon.Hash18(zoneName)
    local subzoneHash = ZoneBeacon.Hash18(subZoneName)

    appendBits3(cells, zoneHash, 6)    -- cells 5..10 (1-based)
    appendBits3(cells, subzoneHash, 6) -- cells 11..16
    appendBits3(cells, instanceID, 5)  -- cells 17..21
    appendBits3(cells, uiMapID, 5)     -- cells 22..26

    local checksum = 17
    for i = 5, 26 do
        checksum = (checksum + cells[i]) % 64
    end
    cells[#cells + 1] = math.floor(checksum / 8) % 8 -- cell 27
    cells[#cells + 1] = checksum % 8                 -- cell 28

    return cells
end

local function cellToRgb(chunk)
    local r = math.floor(chunk / 4) % 2
    local g = math.floor(chunk / 2) % 2
    local b = chunk % 2
    return r, g, b
end

--------------------------------------------------------------------------------
-- Frame Construction & Live Updates (Zero Blizzard Frame Mutation)
--------------------------------------------------------------------------------

function ZoneBeacon:Init()
    if self.frame then
        return
    end
    if type(_G.CreateFrame) ~= "function" then
        return
    end

    local parent = _G.UIParent
    local frame = _G.CreateFrame("Frame", "TidyfiZoneBeaconFrame", parent)
    if not frame then
        return
    end
    self.frame = frame

    if type(frame.SetFrameStrata) == "function" then
        frame:SetFrameStrata("TOOLTIP")
    end
    if type(frame.SetFrameLevel) == "function" then
        frame:SetFrameLevel(9999)
    end
    if type(frame.EnableMouse) == "function" then
        frame:EnableMouse(false)
    end
    if type(frame.SetIgnoreParentScale) == "function" then
        frame:SetIgnoreParentScale(true)
    end
    if type(frame.SetSize) == "function" then
        frame:SetSize(self.CELL_COUNT * self.CELL_SIZE, self.CELL_SIZE)
    end
    if type(frame.SetPoint) == "function" then
        frame:SetPoint("TOPLEFT", parent, "TOPLEFT", 0, 0)
    end

    self.cells = {}
    for i = 1, self.CELL_COUNT do
        if type(frame.CreateTexture) == "function" then
            local tex = frame:CreateTexture(nil, "OVERLAY")
            if tex then
                if type(tex.SetSize) == "function" then
                    tex:SetSize(self.CELL_SIZE, self.CELL_SIZE)
                end
                if type(tex.SetPoint) == "function" then
                    tex:SetPoint("TOPLEFT", frame, "TOPLEFT", (i - 1) * self.CELL_SIZE, 0)
                end
                if type(tex.SetColorTexture) == "function" then
                    tex:SetColorTexture(0, 0, 0, 1)
                end
                self.cells[i] = tex
            end
        end
    end

    ns.RegisterCallback("ZONE_UPDATED", function(zoneInfo)
        self:Update(zoneInfo)
    end)
    ns.RegisterCallback("SETTINGS_CHANGED", function()
        self:Update()
    end)

    self:Update()
end

function ZoneBeacon:Update(zoneInfo)
    local db = ns.EnsureDB()
    local info = zoneInfo or (ns.ZoneTracker and ns.ZoneTracker.currentZone) or db.lastZone
    local cells = ZoneBeacon.EncodeCells(info)
    self.lastCells = cells

    if not self.frame then
        return cells
    end

    local enabled = db.enabled ~= false and db.zoneBeaconEnabled ~= false
    if enabled then
        for i = 1, self.CELL_COUNT do
            local tex = self.cells[i]
            if tex and type(tex.SetColorTexture) == "function" then
                local r, g, b = cellToRgb(cells[i] or 0)
                tex:SetColorTexture(r, g, b, 1)
            end
        end
        if type(self.frame.Show) == "function" then
            self.frame:Show()
        end
    else
        if type(self.frame.Hide) == "function" then
            self.frame:Hide()
        end
    end

    return cells
end
