-- SubsonicProbe: the first milestone of the Subsonic port.
--
-- It browses nothing. It asks the Subsonic server for one song and hands it to
-- Standalone Radio, which owns the decoder on this firmware, so the stock Now
-- Playing screen and the stock keys are the ones that run. This proves the
-- handoff before any of the real applet is moved over.

local ipairs, pairs, pcall, tostring, tonumber, type = ipairs, pairs, pcall, tostring, tonumber, type
local os          = require("os")
local math        = require("math")

local string      = require("string")
local table       = require("table")
local json        = require("json")
local md5         = require("md5")

local oo          = require("loop.simple")
local Applet      = require("jive.Applet")
local Framework   = require("jive.ui.Framework")
local Window      = require("jive.ui.Window")
local SimpleMenu  = require("jive.ui.SimpleMenu")
local Textarea    = require("jive.ui.Textarea")
local Timer       = require("jive.ui.Timer")
local Popup       = require("jive.ui.Popup")
local Label       = require("jive.ui.Label")
local RequestHttp = require("jive.net.RequestHttp")
local SocketHttp  = require("jive.net.SocketHttp")

local log             = require("jive.utils.log").logger("applet.SubsonicProbe")
local appletManager   = appletManager
local jiveMain        = jiveMain
local jnt             = jnt

module(..., Framework.constants)
oo.class(_M, Applet)


-- suffixes this player decodes itself, and the codec name Standalone Radio's
-- StreamPlayer.lua maps to a decoder (its CODEC_DECODERS table)
local NATIVE_CODEC = {
	mp3 = "mp3", flac = "flac", ogg = "ogg", oga = "ogg",
	aac = "aac", m4a = "aac", mp4 = "aac",
}


local function _escape(value)
	return (string.gsub(tostring(value or ""), "[^%w%-%._~]", function(c)
		return string.format("%%%02X", string.byte(c))
	end))
end


local function _trimmedBase(base)
	base = base or ""
	if base ~= "" and string.sub(base, 1, 1) ~= "/" then
		base = "/" .. base
	end
	while #base > 0 and string.sub(base, -1) == "/" do
		base = string.sub(base, 1, #base - 1)
	end
	return base
end


function _server(self)
	local settings = self:getSettings() or {}
	return settings.host or "", tonumber(settings.port) or 80, _trimmedBase(settings.basePath)
end


function _auth(self)
	local settings = self:getSettings() or {}
	-- Subsonic token authentication: the password itself never reaches the URL,
	-- the stream's request line or the now-playing record
	local salt = string.format("%08x", tonumber(os.time()) % 4294967296) ..
		string.format("%04x", (self.saltCounter or 0) % 65536)
	self.saltCounter = (self.saltCounter or 0) + 1
	local token
	local ok, result = pcall(function()
		return _md5hex(tostring(settings.password or "") .. salt)
	end)
	if ok then
		token = result
	end
	if not token then
		return "u=" .. _escape(settings.user) .. "&p=enc%3A" .. _hex(settings.password) ..
			"&v=1.16.1&c=SqueezePlayProbe&f=json"
	end
	return "u=" .. _escape(settings.user) .. "&t=" .. token .. "&s=" .. salt ..
		"&v=1.16.1&c=SqueezePlayProbe&f=json"
end


function _hex(value)
	return (string.gsub(tostring(value or ""), ".", function(c)
		return string.format("%02x", string.byte(c))
	end))
end


-- the md5 module on this firmware is the streaming one (new/update/digest);
-- digest() gives the 16 raw bytes on some builds and the hex text on others
function _md5hex(value)
	local md5obj = md5.new()
	md5obj:update(tostring(value or ""))
	local digest = md5obj:digest()
	if type(digest) == "string" and #digest == 16 then
		return _hex(digest)
	end
	return tostring(digest)
end


function _baseUrl(self)
	local host, port, base = _server(self)
	return "http://" .. host .. ":" .. tostring(port) .. base
end


-- one GET, no pooling: the probe asks twice per press, so a fresh socket per
-- request is cheaper than the bookkeeping a pool needs
function _get(self, path, callback)
	local host, port = _server(self)
	local done = false
	local request
	request = RequestHttp(function(body, err)
		if done or (body == nil and not err) then
			return
		end
		done = true
		callback(body, err)
	end, "GET", path, {
		headers = { Host = host .. ":" .. tostring(port), Connection = "close" },
	})
	local socket = SocketHttp(jnt, host, port, "SubsonicProbe")
	self.http = socket
	local ok, err = pcall(function() socket:fetch(request) end)
	if not ok and not done then
		done = true
		callback(nil, err)
	end
end


function _api(self, method, extra, callback)
	local path = _trimmedBase((self:getSettings() or {}).basePath) ..
		"/rest/" .. method .. ".view?" .. self:_auth() .. (extra and ("&" .. extra) or "")
	log:warn("SubsonicProbe: GET ", method)
	self:_get(path, function(body, err)
		if not body then
			callback(nil, err or "no answer")
			return
		end
		local ok, decoded = pcall(json.decode, body)
		if not ok or type(decoded) ~= "table" then
			-- the server answers with a JSON object either way; a body that is
			-- not JSON is the server's error page
			callback(nil, "not JSON: " .. string.sub(tostring(body), 1, 120))
			return
		end
		local response = decoded["subsonic-response"] or decoded
		if response.status ~= "ok" then
			callback(nil, "server said " .. tostring(response.error and response.error.message or response.status))
			return
		end
		callback(response, nil)
	end)
end


local function _radio()
	local ok, radio = pcall(function() return appletManager:getAppletInstance("StandaloneRadio") end)
	if not radio then
		local loadedOk, loaded = pcall(function() return appletManager:loadApplet("StandaloneRadio") end)
		radio = loadedOk and loaded or nil
	end
	return radio
end


function _popup(self, text)
	-- a popup cannot be opened from inside a socket callback on this firmware
	-- ("attempt to call local 'transition'"); it is a nicety, never a reason to
	-- fail the handoff
	pcall(function()
		local popup = Popup("popup", tostring(text))
		popup:addWidget(Label("text", tostring(text)))
		popup:show()
		local timer = Timer(2500, function()
			popup:hide()
		end, true)
		timer:start()
	end)
end


-- hand the song to Standalone Radio: it builds the decoder, the HTTP request and
-- the Now Playing record itself, so nothing here touches decode or Playback
function _play(self, song)
	if type(song) ~= "table" then
		self:_popup("no song")
		return
	end
	local radio = _radio()
	if not radio or type(radio._playStation) ~= "function" then
		self:_popup("StandaloneRadio not available")
		log:warn("SubsonicProbe: StandaloneRadio applet or _playStation missing")
		return
	end

	local suffix = string.lower(tostring(song.suffix or ""))
	local codec = NATIVE_CODEC[suffix]
	local url = self:_baseUrl() .. "/rest/stream.view?" .. self:_auth() .. "&id=" .. _escape(song.id)
	-- the probe asks for MP3 whatever the file is: an Ogg episode died right
	-- after the decoder started (StreamPlayer: stopped, 0 s after 200 OK), and the
	-- port's transcode rules are a separate question
	codec = "mp3"
	url = url .. "&format=mp3&maxBitRate=320"
	local coverArt
	if song.coverArt then
		coverArt = self:_baseUrl() .. "/rest/getCoverArt.view?" .. self:_auth() ..
			"&id=" .. _escape(song.coverArt) .. "&size=300"
	end

	local station = {
		id = "subsonic:" .. tostring(song.id),
		stationuuid = "subsonic:" .. tostring(song.id),
		name = song.title or "Subsonic",
		title = song.title,
		source = "subsonic",
		provider = "subsonic",
		url = url,
		codec = codec,
		episode = true,
		episodeTitle = song.title,
		duration_ms = (tonumber(song.duration) or 0) * 1000,
		-- an episode shows its one extra string as both artist and album
		-- (StandaloneBaseNowPlaying.lua); trackFields is the way a track carries
		-- artist and album separately
		trackFields = {
			title = song.title,
			artist = song.artist,
			album = song.album,
		},
		favicon = coverArt,
	}
	log:warn("SubsonicProbe: handing over id=", tostring(song.id), " codec=", codec,
		" artist=", tostring(song.artist), " title=", tostring(song.title))
	radio:_playStation(station)
	self:_popup("playing " .. tostring(song.title or "?") .. " (" .. codec .. ")")
end


function playRandom(self)
	self:_api("getRandomSongs", "size=1", function(response, err)
		if not response then
			self:_popup("Subsonic: " .. tostring(err))
			log:warn("SubsonicProbe: getRandomSongs failed: ", tostring(err))
			return
		end
		local list = response.randomSongs and response.randomSongs.song
		local song = type(list) == "table" and (list[1] or list) or nil
		if type(song) ~= "table" then
			self:_popup("no songs on the server")
			return
		end
		self:_play(song)
	end)
end


function settingsShow(self)
	local host, port, base = _server(self)
	local window = Window("window", self:string("SUBSONIC_PROBE"))
	window:addWidget(Textarea("help", "server: " .. tostring(host) .. ":" .. tostring(port) ..
		" base: " .. tostring(base) ..
		"\nuser: " .. tostring((self:getSettings() or {}).user or "")))
	self:tieAndShowWindow(window)
	return window
end


function menu(self)
	local rows = {
		{ text = self:string("PROBE_PLAY_RANDOM"), callback = function() self:playRandom() end },
		{ text = self:string("PROBE_SETTINGS"), callback = function() self:settingsShow() end },
	}
	local window = Window("window", self:string("SUBSONIC_PROBE"))
	window:addWidget(SimpleMenu("menu", rows))
	self:tieAndShowWindow(window)
	return window
end
