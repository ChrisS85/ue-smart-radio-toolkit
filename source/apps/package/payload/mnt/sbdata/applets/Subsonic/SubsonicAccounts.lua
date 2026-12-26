-- Account and Radio-local favorite-list rules for the Subsonic applet.
local string = require("string")
local table = require("table")
local tostring, pairs, ipairs, type = tostring, pairs, ipairs, type
local os = require("os")
local md5 = require("md5")

local M = {}

local function encode(value)
	return (string.gsub(tostring(value or ""), "([^%w%-_%.~])", function(c)
		return string.format("%%%02X", string.byte(c))
	end))
end

local function hex(value)
	return (string.gsub(tostring(value or ""), ".", function(c)
		return string.format("%02x", string.byte(c))
	end))
end

-- Subsonic token authentication: t = md5(password + salt), s = the salt. The
-- password itself then never appears in a request line, a log line or the
-- now-playing record sbbase serves (with p=enc:<hex> it appears in all three).
-- The salt has to differ per request; the clock plus a counter is enough here.
local saltCounter = 0
local function token(password)
	local salt = string.format("%08x%04x", tonumber(os.time()) % 4294967296, saltCounter % 65536)
	saltCounter = saltCounter + 1
	local digest = md5.new()
	digest:update(tostring(password or "") .. salt)
	local value = digest:digest()
	if type(value) == "string" and #value == 16 then value = hex(value) end
	return tostring(value), salt
end

-- A short, stable fingerprint of a string. Used for station ids: sbbase keeps a
-- station id in 192 bytes, and a stream URL (which also carries credentials) is
-- far too long and too revealing for that.
function M.fingerprint(value)
	local digest = md5.new()
	digest:update(tostring(value or ""))
	local value2 = digest:digest()
	if type(value2) == "string" and #value2 == 16 then value2 = hex(value2) end
	return string.sub(tostring(value2), 1, 12)
end


function M.accountOf(item)
	return item and item._account or "A"
end

function M.tag(item, account)
	if type(item) == "table" and not item._account then item._account = account or "A" end
	return item
end

function M.tagAll(items, account)
	for _, item in ipairs(items or {}) do M.tag(item, account) end
	return items
end

function M.credentials(settings, account)
	if account == "B" then return settings.userB or "", settings.passwordB or "" end
	return settings.user or "", settings.password or ""
end

function M.configured(settings, account)
	local user, password = M.credentials(settings, account)
	return settings.host ~= nil and settings.host ~= "" and user ~= "" and password ~= ""
end

function M.apiPath(settings, method, params, account)
	local user, password = M.credentials(settings, account)
	local t, s = token(password)
	local query = {
		"u=" .. encode(user),
		"t=" .. encode(t),
		"s=" .. encode(s),
		"v=1.16.1",
		"c=squeezeplay",
		"f=json",
	}
	for key, value in pairs(params or {}) do
		query[#query + 1] = encode(key) .. "=" .. encode(value)
	end
	local base = string.gsub(settings.basePath or "", "/+$", "")
	if base ~= "" and string.sub(base, 1, 1) ~= "/" then base = "/" .. base end
	return base .. "/rest/" .. method .. ".view?" .. table.concat(query, "&")
end

local function copyTrack(song)
	local track = {}
	for _, key in ipairs({ "id", "title", "artist", "album", "suffix", "duration", "bitRate", "size",
		"contentType", "albumId", "coverArt", "type", "mediaType", "isDir", "samplingRate", "bitDepth", "_account" }) do
		track[key] = song[key]
	end
	return track
end

local function copyPreset(preset)
	local copy = {
		kind = preset.kind,
		id = preset.id,
		name = preset.name,
		_account = preset._account or "A",
		shuffle = preset.shuffle,
		["repeat"] = preset["repeat"],
	}
	if preset.track then
		copy.track = copyTrack(preset.track)
		copy.track._account = copy._account
	end
	return copy
end

function M.addFavorite(settings, slot, preset)
	settings.favoriteLists = settings.favoriteLists or {}
	local key = tostring(slot)
	local list = settings.favoriteLists[key] or {}
	settings.favoriteLists[key] = list
	for _, candidate in ipairs(list) do
		if candidate.kind == preset.kind and candidate.id == preset.id and
			(candidate._account or "A") == (preset._account or "A") then
			return false
		end
	end
	list[#list + 1] = copyPreset(preset)
	return true
end

function M.favoriteList(settings, slot)
	local list = settings.favoriteLists and settings.favoriteLists[tostring(slot)]
	return list and #list > 0 and list or nil
end

function M.removeFavorite(settings, slot, index)
	local list = settings.favoriteLists and settings.favoriteLists[tostring(slot)]
	if not list or not list[index] then return false end
	table.remove(list, index)
	return true
end

function M.upgradeSettings(settings)
	settings.userB = settings.userB or ""
	settings.passwordB = settings.passwordB or ""
	if settings.favoriteLists == nil then
		settings.favoriteLists = {}
		for slot = 1, 6 do
			local preset = settings.presets and settings.presets[tostring(slot)]
			if preset then settings.favoriteLists[tostring(slot)] = { copyPreset(preset) } end
		end
		settings.presets = nil
	end
	return settings
end

return M
