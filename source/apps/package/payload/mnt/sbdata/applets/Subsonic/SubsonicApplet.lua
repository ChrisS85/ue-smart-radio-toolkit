-- Subsonic browser and direct stream playback for SqueezePlay.
local oo             = require("loop.simple")
local string         = require("string")
local table          = require("table")
local socket         = require("socket")
local json           = require("json")
local Applet         = require("jive.Applet")
local Framework      = require("jive.ui.Framework")
local Window         = require("jive.ui.Window")
local SimpleMenu     = require("jive.ui.SimpleMenu")
local ContextMenuWindow = require("jive.ui.ContextMenuWindow")
local Textarea       = require("jive.ui.Textarea")
local Textinput      = require("jive.ui.Textinput")
local RequestHttp    = require("jive.net.RequestHttp")
local SocketHttp     = require("jive.net.SocketHttp")
local Timer          = require("jive.ui.Timer")
local Popup          = require("jive.ui.Popup")
local Icon           = require("jive.ui.Icon")
local Group          = require("jive.ui.Group")
local Label          = require("jive.ui.Label")
local Playback       = require("jive.audio.Playback")
local Player         = require("jive.slim.Player")
local decode         = require("squeezeplay.decode")
local log            = require("jive.utils.log").logger("applet.Subsonic")
local Accounts       = require("applets.Subsonic.SubsonicAccounts")

local jnt = jnt
local jiveMain = jiveMain
local appletManager = appletManager
local tostring, tonumber, pairs, ipairs, type, pcall = tostring, tonumber, pairs, ipairs, type, pcall
local math = require("math")
local os = require("os")

module(..., Framework.constants)
oo.class(_M, Applet)

local GAIN = 0x4000
local lastEvent
local _playQueue, _probeMp3SeekTable, _invalidateFavoriteActivations
local _shuffleOn, _shuffleOff, _shuffleRange
local _showMusicFolder

-- Servers name music-directory ids in their own way: classic Subsonic uses
-- "folder-12", Aurral "directory:2:QUNEQw". Anything else in getIndexes is an
-- artist id, which must not be sent to getMusicDirectory.
local function _isDirectoryId(id)
	if type(id) ~= "string" then return false end
	return string.match(id, "^folder") ~= nil or string.match(id, "^directory") ~= nil
end

-- DNS lookups block the UI thread, so keep results for a few minutes.
local dnsCache = {}
local function _resolve(host)
	if string.match(host or "", "^%d+%.%d+%.%d+%.%d+$") then return host end
	local now = Framework:getTicks()
	local hit = dnsCache[host]
	if hit and now - hit.at < 300000 then return hit.ip end
	local ip, err = socket.dns.toip(host)
	if ip then dnsCache[host] = { ip = ip, at = now } else dnsCache[host] = nil end
	return ip, err
end

-- One long-lived HTTP socket per purpose instead of a new one per request.
local function _httpSocket(self, purpose, uri)
	self.httpSockets = self.httpSockets or {}
	local cached = self.httpSockets[purpose]
	if cached and cached.host == uri.host and cached.port == uri.port and cached.socket:connected() == false then
		-- The pooled socket is mid-connect or has been closed by a failed
		-- request; a fresh one is cheaper than debugging a half-dead socket.
		pcall(function() cached.socket:free() end)
		cached = nil
		self.httpSockets[purpose] = nil
	end
	if cached and cached.host == uri.host and cached.port == uri.port then
		return cached.socket
	end
	if cached then pcall(function() cached.socket:free() end) end
	local sock = SocketHttp(jnt, uri.host, uri.port, "subsonic-" .. purpose)
	self.httpSockets[purpose] = { host = uri.host, port = uri.port, socket = sock }
	return sock
end

local function _dropHttpSocket(self, purpose)
	local cached = self.httpSockets and self.httpSockets[purpose]
	if cached then
		pcall(function() cached.socket:free() end)
		self.httpSockets[purpose] = nil
	end
end

--[[ Playback on the standalone firmware

There is one decoder on this Radio and one owner for it: Standalone Radio's
StreamPlayer takes it with playback:setLocalOwner (jive/audio/Playback.lua), and
the firmware then ignores the library's stream commands for it. So this applet
never builds a Playback and never calls decode: it hands StreamPlayer a station
table and follows that station from the outside.
--]]

local function _radio()
	local ok, radio = pcall(function() return appletManager:getAppletInstance("StandaloneRadio") end)
	if not radio then
		local loadedOk, loaded = pcall(function() return appletManager:loadApplet("StandaloneRadio") end)
		radio = loadedOk and loaded or nil
	end
	return radio
end


local function _streamPlayer()
	local radio = _radio()
	if type(radio) ~= "table" then return nil, nil end
	return radio.streamPlayer, radio
end


-- The id our stations carry, so the player's current station can be recognised
-- as ours.
local function _stationId(song)
	--[[ A station id is capped at 192 bytes by sbbase, and a handed-over track's id
	is its whole stream URL (with credentials in it). Such an id is both too long --
	every now-playing update was answered 400 invalid_station, which leaves the Now
	Playing screen empty -- and too revealing, so a stream is identified by a
	fingerprint of its URL. The id only has to be stable while the track plays.
	--]]
	local key = song.id
	if song.url then key = "stream:" .. Accounts.fingerprint(song.url) end
	return "subsonic:" .. tostring(Accounts.accountOf(song)) .. ":" .. tostring(key)
end


-- The stock playback object StreamPlayer drives. Used for volume only, so the
-- knob, its popup, mute and our buttons all agree.
local function _getPlayback(applet)
	local lp = Player:getLocalPlayer() or Player:getCurrentPlayer()
	return lp and lp.playback or nil
end


-- Codec names as StreamPlayer's CODEC_DECODERS knows them; an unknown name is
-- silently treated as mp3, so anything not listed here has to be converted by
-- the server instead.
local CODEC_BY_SUFFIX = {
	mp3 = "mp3", flac = "flac", flc = "flac", ogg = "ogg", oga = "ogg",
	aac = "aac", aif = "aiff", aiff = "aiff", wav = "pcm", wave = "pcm",
}
local CODEC_BY_MIME = {
	["audio/mpeg"] = "mp3", ["audio/mp3"] = "mp3", ["audio/x-mpeg"] = "mp3",
	["audio/flac"] = "flac", ["audio/x-flac"] = "flac",
	["audio/ogg"] = "ogg", ["application/ogg"] = "ogg", ["audio/vorbis"] = "ogg",
	["audio/aac"] = "aac", ["audio/aacp"] = "aac+",
	["audio/wav"] = "pcm", ["audio/x-wav"] = "pcm", ["audio/wave"] = "pcm",
	["audio/aiff"] = "aiff", ["audio/x-aiff"] = "aiff",
}
-- the suffixes this decoder really handles; ALAC and the MP4 family are not in
-- CODEC_DECODERS, and 24-bit or >48 kHz FLAC hangs the decoder without sound
-- Ogg is deliberately absent: an Ogg episode was taken by the decoder and
-- stopped in the same second on the device (decoder started codec=ogg mode=o,
-- HTTP 200, then stopped), while the same path plays MP3. Until that is
-- understood the server converts Ogg.
local STANDALONE_NATIVE = {
	mp3 = true, flac = true, aac = true,
	aif = true, aiff = true, wav = true, wave = true,
}


local function _stationCodec(song, transcode)
	if transcode then return "mp3" end
	-- a browsed song carries contentType and suffix; a track handed over by the
	-- UPnP renderer carries mime and only a URL
	local mime = string.lower(string.match(song.contentType or song.mime or "", "^([^;]+)") or "")
	if CODEC_BY_MIME[mime] then return CODEC_BY_MIME[mime] end
	local suffix = string.lower(song.suffix or "")
	if suffix == "" and song.url then
		suffix = string.lower(string.match(string.match(song.url, "^[^?#]*") or "", "%.(%w+)$") or "")
	end
	return CODEC_BY_SUFFIX[suffix] or "mp3"
end


local function _hostPort(settings)
	local host = settings.host or ""
	local port = tonumber(settings.port) or 80
	return host, port
end

local function _apiPath(settings, method, params, account)
	return Accounts.apiPath(settings, method, params, account)
end

-- External tracks (for example from the UPnP renderer) carry a plain http:// URL
-- instead of a Subsonic id. They never touch the Subsonic server calls.
local MIME_MODES = {
	["audio/mpeg"] = "m", ["audio/mp3"] = "m", ["audio/x-mpeg"] = "m", ["audio/mpeg3"] = "m",
	["audio/flac"] = "f", ["audio/x-flac"] = "f",
	["audio/wav"] = "p", ["audio/x-wav"] = "p", ["audio/wave"] = "p", ["audio/vnd.wave"] = "p",
	["audio/aac"] = "a", ["audio/aacp"] = "a", ["audio/mp4"] = "a", ["audio/x-m4a"] = "a", ["audio/m4a"] = "a",
	["audio/alac"] = "l", ["audio/x-alac"] = "l",
	["audio/ogg"] = "o", ["application/ogg"] = "o", ["audio/x-ogg"] = "o", ["audio/vorbis"] = "o",
}
local SUFFIX_MODES = { mp3 = "m", flac = "f", ogg = "o", oga = "o", aac = "a", m4a = "a", mp4 = "a", alac = "l",
	wav = "p", wave = "p", aif = "p", aiff = "p" }

-- Formats this player decodes itself (src/audio/decode/decode.c installs the
-- ALAC, AAC, Vorbis, FLAC, PCM and MP3 decoders; WMA exists only in the private
-- build). Anything else has to be converted by the server, which is what the
-- Subsonic stream API is for: format= and maxBitRate= are client-side choices.
local NATIVE_SUFFIXES = {
	mp3 = true, flac = true, ogg = true, oga = true, wav = true, wave = true,
	aif = true, aiff = true, aac = true, m4a = true, mp4 = true, alac = true,
}
-- The FLAC decoder here is CD quality; 24-bit or >48 kHz hangs without audio.
local NATIVE_MAX_RATE = 48000
local NATIVE_MAX_BITS = 16
local TRANSCODE_FORMAT = "mp3"
local TRANSCODE_BITRATE = 320

-- One key per track class, so learning that hi-res FLAC is unplayable does not
-- force every ordinary FLAC through a lossy conversion.
local function _formatSignature(song)
	local suffix = string.lower(song.suffix or "")
	return suffix .. ":" .. tostring(tonumber(song.bitDepth) or "-") .. ":" ..
		tostring(tonumber(song.samplingRate) or "-")
end

function _needsTranscode(self, settings, song)
	local mode = settings.transcode or "auto"
	if mode == "never" then return false end
	local suffix = string.lower(song.suffix or "")
	if suffix == "" or song.url then return false end
	if mode == "always" then return true end
	if self.forcedFormats and self.forcedFormats[_formatSignature(song)] then return true end
	if not STANDALONE_NATIVE[suffix] then return true end
	local rate, bits = tonumber(song.samplingRate), tonumber(song.bitDepth)
	return (rate and rate > NATIVE_MAX_RATE) or (bits and bits > NATIVE_MAX_BITS) or false
end


-- Cover art URL for the station: Standalone Radio hands it to the artwork cache
-- and the stock Now Playing screen shows it.
local function _coverArtUrl(settings, song)
	if not song.coverArt then return nil end
	local host, port = _hostPort(settings)
	return "http://" .. host .. (port ~= 80 and (":" .. port) or "") ..
		_apiPath(settings, "getCoverArt", { id = song.coverArt, size = 300 }, Accounts.accountOf(song))
end


local function _parseHttpUrl(url)
	local host, port, path = string.match(url or "", "^http://([^/:]+):?(%d*)(/?.*)$")
	if not host then return nil end
	if path == "" then path = "/" end
	return host, tonumber(port) or 80, path
end

local function _externalMode(song, fallback)
	local mime = string.lower(string.match(song.mime or "", "^([^;]+)") or "")
	return MIME_MODES[mime] or SUFFIX_MODES[string.lower(song.suffix or "")] or fallback
end

local function _streamParams(song, transcode)
	local params = { id = song.id }
	if transcode then
		params.format = TRANSCODE_FORMAT
		params.maxBitRate = TRANSCODE_BITRATE
	end
	return params
end

local function _streamPath(settings, song, transcode)
	return _apiPath(settings, "stream", _streamParams(song, transcode), Accounts.accountOf(song))
end

-- Seeking is not possible on this firmware: StreamPlayer has no seek and the
-- sound comes from its own decoder. The Xing/byte-range seek tables, the
-- timeOffset request and the PCM skip went with it.

function _message(self, token, details)
	local title = self:string(token)
	if type(title) == "table" then title = title.str or token end
	if details and string.find(title, "%%[sd]") then
		title = self:string(token, details)
		if type(title) == "table" then title = title.str or token end
		details = nil
	end
	local window = Window("text_list", title)
	window:addWidget(Textarea("text", details or ""))
	self:tieAndShowWindow(window)
end

local function _text(self, token)
	local value = self:string(token)
	if type(value) == "table" then return value.str or token end
	return value
end

-- The UI thread never waits for the network: the host name is resolved and the
-- connection made by the network thread. User-initiated requests show a waiting
-- popup at once (Back cancels it), and a timeout turns an unreachable server into
-- an error message instead of a long wait with a frozen-looking screen.
function _request(self, method, params, callback, silent, account)
	local settings = self:getSettings()
	local host, port = _hostPort(settings)
	if not Accounts.configured(settings, account) then
		if silent then callback(nil, "not configured") else self:_message("SUBSONIC_NOT_CONFIGURED") end
		return
	end

	local done, timer, popup = false, nil, nil
	local function finish(root, err)
		if done then return end
		done = true
		if timer then timer:stop() end
		if popup then popup:hide() end
		callback(root, err)
	end

	if not silent then
		popup = Popup("waiting_popup")
		popup:setAllowScreensaver(false)
		popup:setAlwaysOnTop(true)
		popup:setAutoHide(false)
		popup:ignoreAllInputExcept({ "back", "go_home", "go_home_or_now_playing", "volume_up", "volume_down", "mute", "power" })
		popup:addWidget(Icon("icon_connecting"))
		popup:addWidget(Label("text", self:string("SUBSONIC_LOADING")))
		-- Back pressed: forget the request, ignore whatever arrives later.
		popup:addListener(EVENT_WINDOW_POP, function()
			if not done then
				done = true
				if timer then timer:stop() end
			end
		end)
		popup:show()
	end

	timer = Timer((tonumber(settings.timeoutSeconds) or 20) * 1000, function()
		finish(nil, tostring(self:string("SUBSONIC_TIMEOUT")))
	end, true)
	timer:start()

	local url = "http://" .. host .. ":" .. port .. _apiPath(settings, method, params, account)
	-- One retry on a fresh socket: Subsonic servers close idle keep-alive
	-- connections, and a request sent on one of those fails with "closed" while
	-- the server is perfectly reachable. Without the retry the user sees a
	-- failure in the middle of browsing for no reason.
	local function send(retried)
		if done then return end
		local req = RequestHttp(function(body, err)
			if err then
				log:warn("Subsonic request failed: ", tostring(err), " (", host, ":", port, ")",
					retried and " after a retry" or "")
				-- never keep a socket that just failed
				_dropHttpSocket(self, "api")
				if not retried then
					send(true)
					return
				end
				finish(nil, tostring(err))
			elseif body then
				local ok, response = pcall(json.decode, body)
				if not ok or type(response) ~= "table" then
					finish(nil, tostring(self:string("SUBSONIC_INVALID_RESPONSE")))
					return
				end
				local root = response["subsonic-response"]
				if not root or root.status ~= "ok" then
					local error = root and root.error
					finish(nil, error and (error.message or error.code) or tostring(self:string("SUBSONIC_API_UNKNOWN")))
				else
					finish(root)
				end
			end
		end, "GET", url)
		local uri = req:getURI()
		local sent, problem = pcall(function() _httpSocket(self, "api", uri):fetch(req) end)
		if not sent and not done then
			_dropHttpSocket(self, "api")
			if not retried then
				send(true)
				return
			end
			finish(nil, tostring(problem))
		end
	end
	send(false)
end

function _checkServerCapabilities(self)
	local settings = self:getSettings()
	local account = Accounts.configured(settings, "A") and "A" or "B"
	if not Accounts.configured(settings, account) then return end
	self.supportsTranscodeOffset = false
	self.capabilityCheckGeneration = (self.capabilityCheckGeneration or 0) + 1
	local generation = self.capabilityCheckGeneration
	local attempts = self.capabilityAttempts or 0
	self.capabilityAttempts = attempts + 1
	self:_request("getOpenSubsonicExtensions", {}, function(root, err)
		if self.capabilityCheckGeneration ~= generation then return end
		local extensions = root and root.openSubsonicExtensions or {}
		local supported = false
		for _, extension in pairs(extensions) do
			if type(extension) == "table" and extension.name == "transcodeOffset" then
				supported = true
				break
			end
		end
		self.supportsTranscodeOffset = supported
		if err then
			log:warn("Subsonic seek capability transcodeOffset=unknown; ", tostring(err))
			-- At boot the applet is evaluated before the player's socket layer
			-- settles, so the first request can be refused; try again a few
			-- times instead of keeping "unknown" until the next restart.
			if attempts < 10 then
				local timer
				timer = Timer(15000, function()
					if self.capabilityCheckGeneration == generation then self:_checkServerCapabilities() end
				end, true)
				timer:start()
			end
		else
			log:warn("Subsonic seek capability transcodeOffset=", supported and "true" or "false")
			self.capabilityAttempts = 0
		end
	end, true, account)
end

local function _showMenu(self, title, entries, activate, more, presetKind, selectedIndex, account)
	if account then
		for _, entry in ipairs(entries or {}) do
			Accounts.tag(entry, account)
			if type(entry) == "table" then Accounts.tag(entry.item, account) end
		end
	end
	local window = Window("text_list", title)
	local menu = SimpleMenu("menu")
	menu:setComparator(SimpleMenu.itemComparatorWeightAlpha)
	if not entries or #entries == 0 then
		menu:addItem({ text = self:string("SUBSONIC_EMPTY"), weight = 1 })
	else
		for i, entry in ipairs(entries) do
			local label = entry.label or entry.title or entry.name or entry.value or entry[1] or "?"
			if type(entry[1]) == "string" and string.match(entry[1], "^SUBSONIC_") then
				label = self:string(entry[1])
			end
			local selected, selectedIndex = entry, i
			menu:addItem({
				text = label,
				weight = selectedIndex,
				sound = "WINDOWSHOW",
				callback = function() activate(selected, selectedIndex) end,
			})
		end
	end
	if selectedIndex and entries and #entries > 0 then
		menu:setSelectedIndex(math.max(1, math.min(selectedIndex, #entries)))
	end
	if more and entries and #entries > 0 then
		window:addActionListener("add", menu, function(selectedMenu)
			local index = selectedMenu:getSelectedIndex()
			if index then return more(entries[index], index) end
			return EVENT_CONSUME
		end)
	end
	window:addWidget(menu)
	window._subsonic = true
	window._subsonicAccount = account
	window._subsonicPresetMenu = presetKind and menu or nil
	window._subsonicPresetEntries = presetKind and entries or nil
	window._subsonicPresetKind = presetKind
	self:tieAndShowWindow(window)
	return window
end

local function _tracksFrom(root)
	local songs = root.song or root.entry or root
	if type(songs) ~= "table" then return {} end
	if songs.id then return { songs } end
	return songs
end

-- The decoder and the stream buffer are shared by every Playback instance, so
-- Subsonic and LMS must never play at the same time. Whoever starts last wins
-- and the other side is stopped cleanly.
local function _lmsPlayer()
	local lp = Player:getLocalPlayer()
	if lp and lp:isConnected() then return lp end
end

-- A lost link is not the track's fault: keep what was playing and start it
-- again from where it stopped once the player is back on the network.
local NETWORK_RESUME_INTERVAL = 5000
local NETWORK_RESUME_TRIES = 120          -- about ten minutes of polling
local NETWORK_RESUME_RESTARTS = 3         -- automatic restarts per interruption

-- The kernel's own view of the link: a default route on an interface that
-- reports carrier. This keeps the wait independent of LMS, which a non-LMS
-- firmware will not have, and it costs nothing until it says the link is back.
local function _readFirstLine(path)
	local file = io.open(path)
	if not file then return nil end
	local line = file:read("*l")
	file:close()
	return line
end

local function _linkUp()
	local routes = io.open("/proc/net/route")
	if not routes then return true end      -- no /proc: let the probe decide
	local iface
	for line in routes:lines() do
		local name, destination, gateway = string.match(line, "^(%S+)%s+(%x+)%s+(%x+)")
		if name and destination == "00000000" and gateway ~= "00000000" then
			iface = name
			break
		end
	end
	routes:close()
	if not iface then return false end      -- no default route: nothing to reach
	local base = "/sys/class/net/" .. iface .. "/"
	local state = _readFirstLine(base .. "operstate")
	if state == "down" or state == "dormant" or state == "lowerlayerdown" then return false end
	if _readFirstLine(base .. "carrier") == "0" then return false end
	return true
end

local function _cancelNetworkResume(self)
	if self.networkResumeTimer then
		self.networkResumeTimer:stop()
		self.networkResumeTimer = nil
	end
	self.networkResume = nil
end

-- Wrap the stock Playback object (the one LMS drives) once, so that LMS
-- commands cannot disturb a running Subsonic stream and a new LMS stream makes
-- Subsonic stand down.
--[[ The firmware arbitrates now

On this firmware Standalone Radio owns the decoder through Playback's
setLocalOwner, and Playback.lua itself ignores the library's strm/cont/aude
commands while a local owner is active. Wrapping the stock Playback's _strm (as
the LMS build did) would patch the very object StreamPlayer drives, so nothing is
wrapped any more.
--]]

function _installAudioArbiter(self)
	local lp = Player:getLocalPlayer()
	return lp and lp.playback or nil
end


-- Kept for the callers that used to stop the library; the player starts the new
-- station itself, and StreamPlayer's own start stops the previous one.
function _takeAudio(self)
	return self:_installAudioArbiter()
end

-- LMS started a stream: drop all Subsonic playback state without a message.
function _yieldAudio(self)
	_invalidateFavoriteActivations(self)
	_cancelNetworkResume(self)
	self.activeFavorite = nil
	self.pendingFavorite = nil
	log:warn("LMS started playback, Subsonic stands down")
	self:_scrobbleCancel()
	self.skipToken = (self.skipToken or 0) + 1
	self.queueGeneration = (self.queueGeneration or 0) + 1
	self.queueSession = nil
	self.pendingSong, self.pendingQueueIndex, self.currentSong = nil, nil, nil
	self.pendingSeekTarget, self.pendingRangeSeek, self.pendingStreamOffset = nil, nil, nil
	self.seekRestart, self.paused = false, false
	if self.startWatchdog then self.startWatchdog:stop() end
	if self.stationTimer then self.stationTimer:stop() self.stationTimer = nil end
	lastEvent = "stopped"
	local sp = _streamPlayer()
	if type(sp) == "table" then pcall(function() sp:stop() end) end
end

-- Volume: use the volume the stock firmware keeps in its Playback object (0-100,
-- negative while muted). Then the volume knob, its popup, mute and our own
-- buttons all agree, and a new track never resets the volume.
local function _volumePlayback()
	local lp = Player:getLocalPlayer()
	local pb = lp and lp.playback
	if pb and type(pb:getVolume()) == "number" then return pb end
end

function _currentVolume(self)
	local pb = _volumePlayback()
	if pb then return math.abs(pb:getVolume()) end
	return math.floor(((self.gain or GAIN) * 100) / 65536)
end

function _applyVolume(self)
	local pb = _volumePlayback()
	if pb then
		pb:setVolume(pb:getVolume())
	else
		decode:audioGain(self.gain, self.gain)
	end
end

function _setVolume(self, value)
	value = math.max(0, math.min(100, math.floor(tonumber(value) or 0)))
	local pb = _volumePlayback()
	if pb then
		pb:setVolume(value)
	else
		self.gain = math.floor(value * 65536 / 100)
		decode:audioGain(self.gain, self.gain)
	end
end

local function _toast(self, text)
	local popup = Popup("toast_popup")
	popup:addWidget(Group("group", { text = Label("text", text) }))
	popup:addTimer(1500, function() popup:hide() end)
	self:tieAndShowWindow(popup)
end

function _isMuted(self)
	local pb = _volumePlayback()
	if pb then return pb:getVolume() < 0 end
	return self.muted == true
end

function _setMute(self, mute)
	mute = mute and true or false
	if self:_isMuted() ~= mute then self:_toggleMute() end
end

function _toggleMute(self)
	local pb = _volumePlayback()
	local muted
	if pb then
		local volume = pb:getVolume()
		muted = volume >= 0
		pb:setVolume(-volume)
	else
		muted = not self.muted
		self.muted = muted
		if muted then decode:audioGain(0, 0) else decode:audioGain(self.gain, self.gain) end
	end
	_toast(self, _text(self, muted and "SUBSONIC_MUTED" or "SUBSONIC_UNMUTED"))
end

-- Resume: like LMS, remember what was playing so that Play (or the Now Playing
-- entry) continues it after standby, stop or even a restart.
local RESUME_MAX_SONGS = 300
local RESUME_FIELDS = { "id", "title", "artist", "album", "albumId", "artistId", "coverArt", "duration",
	"suffix", "track", "discNumber", "year", "genre", "starred", "contentType", "bitRate", "size",
	"samplingRate", "bitDepth", "_account" }

local function _slimSong(song)
	local copy = {}
	for _, key in ipairs(RESUME_FIELDS) do
		local value = song[key]
		local kind = type(value)
		if kind == "string" or kind == "number" or kind == "boolean" then copy[key] = value end
	end
	return copy
end

function _rememberForResume(self, position)
	local queue = self.queue
	local index = self.activeQueueIndex or self.queueIndex
	if not queue or #queue == 0 or not index or not queue[index] then return end
	if queue[index].url then return end            -- external streams can not be resumed
	local first, last = 1, #queue
	if #queue > RESUME_MAX_SONGS then
		first = math.max(1, index - 20)
		last = math.min(#queue, first + RESUME_MAX_SONGS - 1)
	end
	local saved = {}
	for i = first, last do saved[#saved + 1] = _slimSong(queue[i]) end
	local resume = {
		queue = saved,
		index = index - first + 1,
		position = math.floor(tonumber(position) or 0),
		shuffle = self.shuffle and true or false,
		["repeat"] = self["repeat"] and true or false,
		savedAt = os.time(),
	}
	self.resume = resume
	self:getSettings().resume = resume
	self:storeSettings()
end

function _clearResume(self)
	self.resume = nil
	local settings = self:getSettings()
	if settings.resume ~= nil then
		settings.resume = nil
		self:storeSettings()
	end
end

function subsonicHasResume(self)
	return self.resume ~= nil and self.resume.queue ~= nil and #self.resume.queue > 0
end

-- Offer our resume state unless LMS has played something more recently.
function _resumePreferred(self)
	if not self:subsonicHasResume() then return false end
	return not (self.lmsLastStart and self.lmsLastStart > (self.resume.savedAt or 0))
end

function subsonicResume(self)
	if not self:subsonicHasResume() then return false end
	local resume = self.resume
	local queue = {}
	for i, song in ipairs(resume.queue) do queue[i] = song end
	local index = math.max(1, math.min(tonumber(resume.index) or 1, #queue))
	local position = tonumber(resume.position) or 0
	_playQueue(self, queue, index, position > 5 and position or nil)
	-- _playQueue treats this as a new list and resets the modes; restore them.
	self.shuffle = resume.shuffle and true or false
	self["repeat"] = resume["repeat"] and true or false
	if self.shuffle then
		local original = {}
		for i, song in ipairs(self.queue) do original[i] = song end
		self.shuffleOriginalQueue = original
	end
	return true
end

-- Power / standby: the firmware does not stop local playback when it goes to
-- standby, so stop here, but remember the position first.
function _enterStandby(self)
	if not self:subsonicIsPlaying() then return end
	local position = (self:subsonicGetStatus() or {}).elapsed or 0
	self:_rememberForResume(position)
	self.resumeLocked = true
	self:subsonicControl("stop")
	self.resumeLocked = false
end

-- Home menu: a "Now Playing" entry at the very top while a track is playing or paused.
function _syncNowPlayingItem(self)
	-- Standby noticed by polling (covers every way of switching off).
	local power = jiveMain:getSoftPowerState()
	if self.lastPowerState == "on" and power == "off" then self:_enterStandby() end
	self.lastPowerState = power

	-- No Home entry of its own any more: the stock Now Playing screen is what this
	-- applet opened anyway, and the radio already offers it. An entry added by an
	-- older build is taken off once.
	if self.nowPlayingItemShown then
		pcall(function() jiveMain:removeItemById("subsonicNowPlaying") end)
		self.nowPlayingItemShown = false
	end
end

-- Poll the kernel's link state, then ask the server whether it answers before
-- restarting the interrupted track. A request is only sent once the local
-- interface reports a default route with carrier, so an outage costs no traffic.
local function _networkResumeTick(self, timer)
	if self.networkResumeTimer ~= timer then return end
	local pending = self.networkResume
	if not pending then return _cancelNetworkResume(self) end
	if self.currentSong or self.pendingSong then return _cancelNetworkResume(self) end
	if self.queue ~= pending.queue or not pending.queue[pending.index] then
		return _cancelNetworkResume(self)
	end
	pending.tries = pending.tries + 1
	if pending.tries > NETWORK_RESUME_TRIES then
		log:warn("Subsonic network did not come back; the track stays stopped")
		return _cancelNetworkResume(self)
	end
	if pending.probing then return end
	-- A broken /proc must not block the retry: only a definite "down" waits.
	local ok, up = pcall(_linkUp)
	if ok and not up then return end
	pending.probing = true
	self:_request("ping", {}, function(root, err)
		pending.probing = false
		if self.networkResume ~= pending then return end
		if not root or err then return end
		if self.currentSong or self.pendingSong then return _cancelNetworkResume(self) end
		local queue, index, position = pending.queue, pending.index, pending.position
		_cancelNetworkResume(self)
		log:warn("Subsonic network is back; resuming the interrupted track")
		_playQueue(self, queue, index, position and position > 5 and position or nil)
	end, true)
end

function _waitForNetwork(self, position)
	local queue, index = self.queue, self.queueIndex
	if not queue or not index or not queue[index] then return false end
	local tries = self.networkResume and self.networkResume.tries or 0
	self.networkResume = {
		queue = queue, index = index,
		position = tonumber(position) or 0, tries = tries,
	}
	if self.networkResumeTimer then self.networkResumeTimer:stop() end
	local timer
	timer = Timer(NETWORK_RESUME_INTERVAL, function() _networkResumeTick(self, timer) end)
	self.networkResumeTimer = timer
	timer:start()
	return true
end

-- Playback could not be started (HTTP error, bad stream, timeout).
function _playFailed(self, reason)
	log:warn("Subsonic playback failed: ", tostring(reason))
	self.lastFailure = { reason = tostring(reason), time = os.time() }
	local failed = self.pendingSong or self.currentSong
	local position = (self:subsonicGetStatus() or {}).elapsed or 0
	local failedTranscode = self.activeTranscode
	self.pendingSong, self.pendingQueueIndex = nil, nil
	self.pendingSeekTarget, self.pendingRangeSeek, self.pendingStreamOffset = nil, nil, nil
	self.seekRestart = false
	self.currentSong = nil
	self.queueGeneration = (self.queueGeneration or 0) + 1
	self.suppressEndUntil = Framework:getTicks() + 3000
	self:_scrobbleCancel()
	local settings = self:getSettings()
	local host = settings.host
	if host then dnsCache[host] = nil end
	lastEvent = "stopped"
	local timer = Timer(50, function()
		local sp = _streamPlayer()
		if type(sp) == "table" then pcall(function() sp:stop() end) end
		self:_message("SUBSONIC_PLAY_FAILED", tostring(reason))
	end, true)
	timer:start()
	-- A track the decoder cannot handle (unsupported codec, corrupt file, gone
	-- from the server) must not end the playlist: move on after a short pause so
	-- the message can be read, and only stop when nothing follows.
	local text = tostring(reason)
	local trackProblem = string.find(text, "unsupported", 1, true) or string.find(text, "corrupt", 1, true) or
		string.find(text, "HTTP 404", 1, true) or string.find(text, "HTTP 415", 1, true)
	local queue, index = self.queue, self.queueIndex
	local generation = self.queueGeneration
	-- The link went away (WiFi drop, server unreachable). A browsed track is
	-- started again once the network answers; an external (renderer) stream is
	-- left alone because its controller owns the session. A server that did
	-- answer (HTTP status) is not a link problem and keeps the old handling.
	local linkProblem = not trackProblem and
		(string.find(text, "nothing received", 1, true) or string.find(text, "unavailable", 1, true) or
			string.find(text, "No route to host", 1, true) or string.find(text, "timeout", 1, true))
	if linkProblem and queue and index and queue[index] and not queue[index].url then
		self:_rememberForResume(position)
		self.networkResumeFailures = (self.networkResumeFailures or 0) + 1
		if self.networkResumeFailures <= NETWORK_RESUME_RESTARTS then
			self:_waitForNetwork(position)
		end
		return
	end
	-- A rejected stream is the only reliable capability probe on this device, so
	-- retry the same track once through the server's transcoder before treating
	-- it as unplayable. The failure is remembered per track class (suffix plus
	-- bit depth and sample rate), so one hi-res FLAC does not force every FLAC
	-- through a lossy conversion.
	local retryable = trackProblem and not string.find(text, "HTTP 404", 1, true) and
		not string.find(text, "HTTP 415", 1, true)
	-- External URLs bypass the Subsonic transcoder. "never" and an empty suffix
	-- also make _needsTranscode() return false even after a format is learned,
	-- so retrying those failures would repeat the same request forever.
	local canRetryTranscode = failed and not failed.url and (settings.transcode or "auto") ~= "never" and
		string.lower(failed.suffix or "") ~= ""
	if retryable and canRetryTranscode and not failedTranscode and queue and index then
		self.forcedFormats = self.forcedFormats or {}
		self.forcedFormats[_formatSignature(failed)] = true
		local retryTimer
		retryTimer = Timer(1500, function()
			if self.queueGeneration ~= generation then return end
			if self.currentSong or self.pendingSong then return end
			if self.queue ~= queue then return end
			if queue[index] then _playQueue(self, queue, index) end
		end, true)
		retryTimer:start()
		return
	end
	if trackProblem and queue and index and queue[index + 1] then
		local nextTimer
		nextTimer = Timer(5000, function()
			if self.queueGeneration ~= generation then return end
			if self.currentSong or self.pendingSong then return end
			if self.queue ~= queue then return end
			local nextIndex = (index or 0) + 1
			if queue[nextIndex] then _playQueue(self, queue, nextIndex) end
		end, true)
		nextTimer:start()
	end
end

-- Scrobbling: "now playing" when a track starts, a submission once it has
-- really been played for half its length or 4 minutes (tracks < 30 s are skipped).
function _scrobbleCancel(self)
	self.scrobbleToken = (self.scrobbleToken or 0) + 1
	if self.scrobbleTimer then
		self.scrobbleTimer:stop()
		self.scrobbleTimer = nil
	end
end

function _scrobbleSend(self, id, when, submission, account)
	account = account or "A"
	self:_request("scrobble", {
		id = id,
		time = string.format("%.0f", when * 1000),
		submission = submission and "true" or "false",
	}, function(root, err)
		if root or not submission then return end
		-- Keep failed submissions and retry them when the next track starts.
		self.pendingScrobbles = self.pendingScrobbles or {}
		if #self.pendingScrobbles < 50 then
			self.pendingScrobbles[#self.pendingScrobbles + 1] = { id = id, time = when, _account = account }
		end
		log:warn("Subsonic scrobble failed, will retry: ", tostring(err))
	end, true, account)
end

function _scrobbleFlush(self)
	local list = self.pendingScrobbles
	if not list or #list == 0 then return end
	self.pendingScrobbles = {}
	for _, entry in ipairs(list) do self:_scrobbleSend(entry.id, entry.time, true, entry._account) end
end

function _scrobbleTrackStarted(self, song)
	if self.seekRestart then
		-- A seek restarts the stream; that is still the same listening session.
		self.seekRestart = false
		if self.scrobbleSong == song and self.scrobbleTimer then return end
	end
	self:_scrobbleCancel()
	self.scrobbleSong = song
	if not song or not song.id or song.url then return end
	if self:getSettings().scrobble == false then return end
	local account = Accounts.accountOf(song)
	local startedAt = os.time()
	self:_scrobbleFlush()
	self:_scrobbleSend(song.id, startedAt, false, account)
	local duration = tonumber(song.duration) or 0
	if duration > 0 and duration < 30 then return end
	local threshold = duration > 0 and math.min(duration / 2, 240) or 240
	local token, played, timer = self.scrobbleToken, 0, nil
	timer = Timer(2000, function()
		if self.scrobbleToken ~= token then timer:stop() return end
		if self.paused then return end
		played = played + 2
		if played >= threshold then
			timer:stop()
			if self.scrobbleTimer == timer then self.scrobbleTimer = nil end
			self:_scrobbleSend(song.id, startedAt, true, account)
		end
	end)
	self.scrobbleTimer = timer
	timer:start()
end

-- decode.c computes interval * sample_rate in 32 bits, which overflows for
-- skips longer than about 97 s. Long forward skips are therefore done in steps.
local MAX_SKIP_SECONDS = 60
function _pcmSkipTo(self, target)
	log:warn("Subsonic: seek to ", tostring(target), " s is not supported by the standalone player")
end

-- Rapid skip presses are collapsed into one stream start, otherwise every press
-- tears down and reopens the stream and old events arrive in the middle of it.
function _skipTo(self, index)
	self.skipPendingIndex = index
	if self.skipTimer then self.skipTimer:stop() end
	self.skipTimer = Timer(300, function()
		self.skipTimer = nil
		local target = self.skipPendingIndex
		self.skipPendingIndex = nil
		if target and self.queue and self.queue[target] then
			_playQueue(self, self.queue, target)
		end
	end, true)
	self.skipTimer:start()
end

-- Holding forward/back: scrub through the track and seek once on release.
-- (The stock firmware would open its LMS scanner popup here.)
_playQueue = function(self, songs, index, startAt)
	-- Any new playback supersedes a track that was waiting for the network.
	_cancelNetworkResume(self)
	if not songs or not songs[index] then return false end
	-- A favorite saved with shuffle on starts on a random track, so its list is
	-- shuffled before the first track is picked. Only a copy is touched here, so
	-- the failure paths below still leave the playback state alone.
	local favorite = self.pendingFavorite
	local replacingQueue = self.queue ~= songs
	local savedShuffle = replacingQueue and favorite and favorite.preset and favorite.preset.shuffle
	local originalOrder
	if savedShuffle then
		local copy = {}
		for i, entry in ipairs(songs) do copy[i] = entry end
		originalOrder = {}
		for i, entry in ipairs(copy) do originalOrder[i] = entry end
		_shuffleRange(copy, 1)
		songs = copy
	end
	local song = songs[index]
	if not song.id then return false end
	_invalidateFavoriteActivations(self)
	local settings = self:getSettings()
	-- External tracks (the renderer) carry a plain http:// URL and never touch
	-- the server's API.
	local external = song.url ~= nil
	if external then
		local host, port, path = _parseHttpUrl(song.url)
		if not host then
			self.lastFailure = { reason = "Unsupported stream URL (only http://)", time = os.time() }
			self:_message("SUBSONIC_ERROR", "Unsupported stream URL (only http://)")
			return false
		end
	end

	local replacingTrack = self.currentSong ~= nil or self.pendingSong ~= nil
	if replacingQueue then
		if not savedShuffle then
			-- The queue owns a copy, so shuffling or adding songs never changes
			-- the list that a browse window still shows.
			local copy = {}
			for i, entry in ipairs(songs) do copy[i] = entry end
			songs = copy
		end
		self["repeat"], self.shuffle = false, false
		self.shuffleOriginalQueue = nil
	end
	self.queue, self.queueIndex = songs, index
	if replacingQueue then
		self.pendingFavorite = nil
		self.activeFavorite = favorite
		if favorite and favorite.preset then
			self["repeat"] = favorite.preset["repeat"] and true or false
		end
		if savedShuffle then
			-- The mode was applied to the copy above; record it so the status and
			-- the order the player advances in agree.
			self.shuffle = true
			self.shuffleOriginalQueue = originalOrder
			log:warn("Subsonic shuffle restored for favorite slot ", tostring(favorite.slot))
		end
	end
	self.queueSession = song.session
	self.pendingSong, self.pendingQueueIndex = song, index
	self.decoderEndedGeneration = nil
	self.queueGeneration = (self.queueGeneration or 0) + 1
	local generation = self.queueGeneration
	self.suppressEndUntil = Framework:getTicks() + 1000
	self.paused = false
	self:_scrobbleCancel()

	local player, radio = _streamPlayer()
	if type(player) ~= "table" or type(radio._playStation) ~= "function" then
		self.pendingSong, self.pendingQueueIndex = nil, nil
		self:_playFailed("the standalone player is not running")
		return false
	end

	-- The server converts what this decoder cannot take; that decision now also
	-- drives the codec name handed to StreamPlayer.
	local transcode = not external and self:_needsTranscode(settings, song)
	self.activeTranscode = transcode and _formatSignature(song) or nil
	local url
	if external then
		url = song.url
	else
		local host, port = _hostPort(settings)
		url = "http://" .. host .. (port ~= 80 and (":" .. port) or "") ..
			_streamPath(settings, song, transcode)
	end
	local station = {
		id = _stationId(song),
		stationuuid = _stationId(song),
		name = song.title or "Subsonic",
		title = song.title,
		source = "subsonic",
		provider = "subsonic",
		url = url,
		codec = _stationCodec(song, transcode),
		-- an episode plays out and stops; it is never reconnected from zero
		episode = true,
		episodeTitle = song.title,
		duration_ms = (tonumber(song.duration) or 0) * 1000,
		-- a station carries one extra string for an episode (shown as artist and
		-- album); trackFields is how a song carries both separately
		trackFields = {
			title = song.title,
			artist = song.artist,
			album = song.album,
		},
		-- the renderer sends the controller's artwork URL in artworkUrl; a browsed
		-- song has only a coverArt id, which becomes a getCoverArt URL
		favicon = external and (song.artworkUrl or song.coverArt) or _coverArtUrl(settings, song),
	}
	self.station = station
	self.stationSong = song
	lastEvent = "starting"
	-- The watch is in place before the player starts, so a start that fails at
	-- once is still seen.
	_watchStation(self, player, station, song, generation)
	log:warn("Subsonic -> standalone player: ", tostring(station.title), " codec=", station.codec,
		" transcode=", tostring(transcode), " index=", tostring(index))
	-- _playStation is what the shipped apps call: it switches back to Standalone
	-- Base if another library is selected, then hands over to StreamPlayer.
	local started, problem = pcall(function() radio:_playStation(station) end)
	if not started then
		if self.stationTimer then self.stationTimer:stop() self.stationTimer = nil end
		log:warn("Subsonic: handing the station over failed: ", tostring(problem))
		self.pendingSong, self.pendingQueueIndex = nil, nil
		return false
	end
	return true
end


-- Follow the handed-over station. StreamPlayer keeps the station it was given and
-- reports the position itself, so a natural end can be told from a stop by hand:
-- only an end in the last seconds of the track (or, for a length it does not
-- know, the player having read the file to its end) advances the queue.
function _watchStation(self, player, station, song, generation)
	if self.stationTimer then
		self.stationTimer:stop()
		self.stationTimer = nil
	end
	local seen, over, quiet = false, false, 0
	local lastPosition, still = nil, 0
	local timer
	timer = Timer(1000, function()
		if self.stationTimer ~= timer or self.queueGeneration ~= generation then
			timer:stop()
			if self.stationTimer == timer then self.stationTimer = nil end
			return
		end
		local cur = player.desiredStation
		if type(cur) ~= "table" or cur.id ~= station.id then
			-- another station was started: not ours to follow
			timer:stop()
			if self.stationTimer == timer then self.stationTimer = nil end
			return
		end
		-- read every tick: a length learned after the handoff (a controller's
		-- metadata carries none) has to take effect
		local duration = tonumber(song.duration) or 0
		local position = (tonumber(cur.position_ms) or 0) / 1000
		--[[ Without a length, "the file was read to its end" is not "the audio ended":
		the decoder reads ahead into the output buffer (20 s of it), so episodeEOF
		arrives long before the sound does. That ended a 45 s file after 18 s, which
		also made the renderer report STOPPED and a controller move on. The end is
		there when the file has been read and the position stops moving.
		--]]
		if lastPosition and math.abs(position - lastPosition) < 0.5 then
			still = still + 1
		else
			still = 0
		end
		lastPosition = position
		local nearEnd
		if duration > 0 then
			nearEnd = position >= duration - 8
		else
			nearEnd = player.episodeEOF == true and still >= 3
		end

		--[[ The player's own state decides, not playbackActive

		playbackActive drops out for a tick while the decoder drains and refills, and
		this watch read that one tick as "the track is over": it set the applet's
		last event to "stopped" and stopped watching, so the renderer reported
		STOPPED while the audio played on -- and a controller that cannot see a
		length takes that for the end of the track and moves on. Only a state that
		stays stopped or failed for a few ticks counts.
		--]]
		local state = player.state
		if state == "PLAYING" or (player.playbackActive and state ~= "PAUSED") then
			quiet = 0
			if not seen then
				seen = true
				self.currentSong = song
				self.pendingSong, self.pendingQueueIndex = nil, nil
				self.activeQueueIndex = self.queueIndex
				self.activeTrackGeneration = (self.activeTrackGeneration or 0) + 1
				self.activeStreamOffset = 0
				self.networkResumeFailures = nil
				lastEvent = "playing"
				self:_scrobbleTrackStarted(song)
			end
			if nearEnd and not over then
				over = true
				timer:stop()
				if self.stationTimer == timer then self.stationTimer = nil end
				_advanceQueue(self, generation)
			end
			return
		end

		-- not playing: starting, paused, draining or finished
		if state == "STOPPED" or state == "FAILED" then
			quiet = quiet + 1
		else
			quiet = 0
		end
		if quiet < 3 then
			return
		end
		timer:stop()
		if self.stationTimer == timer then self.stationTimer = nil end
		if seen then
			if nearEnd then
				_advanceQueue(self, generation)
			else
				-- a stop by hand: the queue state belongs to whoever stopped it
				lastEvent = "stopped"
			end
			return
		end
		-- never started: the stream itself failed
		self.pendingSong, self.pendingQueueIndex = nil, nil
		self:_playFailed("stream unavailable (nothing received)")
	end)
	self.stationTimer = timer
	timer:start()
end


function _advanceQueue(self, generation)
	if self.queueGeneration ~= generation then return end
	self.currentSong = nil
	local nextIndex = (self.queueIndex or 0) + 1
	if nextIndex > #(self.queue or {}) then
		if self["repeat"] and #(self.queue or {}) > 0 then
			nextIndex = 1
		else
			self.paused = false
			lastEvent = "stopped"
			self.queueSession = nil
			self:_scrobbleCancel()
			self:_clearResume()
			return
		end
	end
	_playQueue(self, self.queue, nextIndex)
end


local function _songIndex(songs, song)
	for i, candidate in ipairs(songs or {}) do
		if candidate.id == song.id then return i end
	end
end

local function _queueIndexOf(queue, song)
	if not song then return nil end
	for index, candidate in ipairs(queue or {}) do
		if candidate == song then return index end
	end
	for index, candidate in ipairs(queue or {}) do
		if candidate.id and candidate.id == song.id then return index end
	end
end

-- Fisher-Yates from `first` to the end of the list; earlier positions keep
-- their order.
_shuffleRange = function(list, first)
	first = first or 1
	for i = #list, first, -1 do
		local j = math.random(first, i)
		list[i], list[j] = list[j], list[i]
	end
end

-- Shuffle the rest of the queue behind the playing track, keeping the original
-- order so turning shuffle off again restores it.
_shuffleOn = function(self)
	if self.shuffle then return end
	local queue = self.queue or {}
	self.shuffle = true
	self.shuffleOriginalQueue = {}
	for index, song in ipairs(queue) do self.shuffleOriginalQueue[index] = song end
	_shuffleRange(queue, (self.queueIndex or 1) + 1)
end

_shuffleOff = function(self)
	if not self.shuffle then return end
	self.shuffle = false
	local original = self.shuffleOriginalQueue
	if original and #original > 0 then
		local anchor = self.pendingSong or self.currentSong or self.queue[self.queueIndex]
		local restoredIndex = _queueIndexOf(original, anchor)
		self.queue = original
		if restoredIndex then
			self.queueIndex = restoredIndex
			if self.pendingSong then self.pendingQueueIndex = restoredIndex
			else self.activeQueueIndex = restoredIndex end
		end
	end
	self.shuffleOriginalQueue = nil
end

local function _mirrorShuffleInsertion(self, songs, nextInQueue)
	local original = self.shuffleOriginalQueue
	if not self.shuffle or not original then return end
	local at = #original + 1
	if nextInQueue then
		local current = self.pendingSong or self.currentSong
		local index = _queueIndexOf(original, current)
		if index then at = index + 1 end
	end
	for offset, song in ipairs(songs) do table.insert(original, at + offset - 1, song) end
end

local function _queueSong(self, songs, index, nextInQueue)
	local song = songs and songs[index]
	if not song or not song.id then return end
	if not self.currentSong or not self.queue or #self.queue == 0 then
		return _playQueue(self, songs, index)
	end
	if nextInQueue then
		local at = math.min((self.queueIndex or 0) + 1, #self.queue + 1)
		table.insert(self.queue, at, song)
		_mirrorShuffleInsertion(self, { song }, true)
		if at <= (self.queueIndex or 0) then self.queueIndex = self.queueIndex + 1 end
	else
		table.insert(self.queue, song)
		_mirrorShuffleInsertion(self, { song }, false)
	end
	return true
end

local function _addSongToPlaylist(self, song)
	local account = Accounts.accountOf(song)
	self:_request("getPlaylists", {}, function(root, err)
		if not root then return self:_message("SUBSONIC_ERROR", err) end
		local playlists = (root.playlists and root.playlists.playlist) or {}
		local window = ContextMenuWindow(self:string("SUBSONIC_ADD_TO_PLAYLIST"))
		local menu = SimpleMenu("menu")
		for i, playlist in ipairs(playlists) do
			local selected = playlist
			menu:addItem({ text = selected.name or "?", weight = i, callback = function()
				self:_request("updatePlaylist", { playlistId = selected.id, songIdToAdd = song.id }, function(result, updateErr)
					if not result then return self:_message("SUBSONIC_ERROR", updateErr) end
					window:hide()
					self:_message("SUBSONIC_SAVED")
				end, nil, account)
			end })
		end
		menu:addItem({ text = self:string("SUBSONIC_CREATE_PLAYLIST"), weight = #playlists + 1, callback = function()
			local nameWindow = Window("text_list", self:string("SUBSONIC_CREATE_PLAYLIST"))
			nameWindow:addWidget(Textinput("textinput", "", function(widget)
				local name = widget:getValue()
				if name == "" then return false end
				self:_request("createPlaylist", { name = name, songId = song.id }, function(result, createErr)
					if not result then return self:_message("SUBSONIC_ERROR", createErr) end
					window:hide()
					nameWindow:hide()
					self:_message("SUBSONIC_SAVED")
				end, nil, account)
				return true
			end))
			self:tieAndShowWindow(nameWindow)
		end })
		window:addWidget(menu)
		window:show(Window.transitionPushLeft)
	end, nil, account)
end

local function _songContext(self, songs, index, inQueue)
	local song = songs and songs[index]
	if not song then return EVENT_CONSUME end
	local account = Accounts.accountOf(song)
	local window = ContextMenuWindow(song.title or self:string("SUBSONIC_NOW_PLAYING"))
	local menu = SimpleMenu("menu", {
		{ text = self:string("SUBSONIC_PLAY_NOW"), weight = 1, callback = function()
			window:hide()
			return _playQueue(self, songs, index)
		end },
		{ text = self:string("SUBSONIC_PLAY_NEXT"), weight = 2, callback = function()
			window:hide()
			_queueSong(self, songs, index, true)
			return EVENT_CONSUME
		end },
		{ text = self:string("SUBSONIC_ADD_TO_QUEUE"), weight = 3, callback = function()
			window:hide()
			_queueSong(self, songs, index, false)
			return EVENT_CONSUME
		end },
		{ text = self:string(song.starred and "SUBSONIC_REMOVE_FAVORITE" or "SUBSONIC_ADD_FAVORITE"), weight = 4, callback = function()
			self:_request(song.starred and "unstar" or "star", { id = song.id }, function(result, err)
				if not result then return self:_message("SUBSONIC_ERROR", err) end
				song.starred = not song.starred
				window:hide()
				self:_message("SUBSONIC_SAVED")
			end, nil, account)
		end },
		{ text = self:string("SUBSONIC_ADD_TO_PLAYLIST"), weight = 5, callback = function()
			window:hide()
			_addSongToPlaylist(self, song)
		end },
	})
	if inQueue and index > (self.queueIndex or 0) then
		menu:addItem({ text = self:string("SUBSONIC_REMOVE_FROM_QUEUE"), weight = 6, callback = function()
			window:hide()
			local removed = table.remove(self.queue, index)
			local originalIndex = _queueIndexOf(self.shuffleOriginalQueue, removed)
			if originalIndex then table.remove(self.shuffleOriginalQueue, originalIndex) end
			return EVENT_CONSUME
		end })
	end
	window:addWidget(menu)
	window:show(Window.transitionFadeIn)
	return EVENT_CONSUME
end

local function _favoriteActivationCurrent(self, generation)
	return generation == nil or self.favoriteActivationGeneration == generation
end

local function _loadContainerSongs(self, item, kind, callback, generation)
	local account = Accounts.accountOf(item)
	local function tagged(songs)
		Accounts.tagAll(songs, account)
		return songs
	end
	if kind == "album" or kind == "playlist" then
		local method = kind == "album" and "getAlbum" or "getPlaylist"
		self:_request(method, { id = item.id }, function(root, err)
			if not _favoriteActivationCurrent(self, generation) then return end
			if not root then return callback(nil, err) end
			local node = kind == "album" and (root.album or root) or (root.playlist or root)
			callback(tagged(_tracksFrom(node)))
		end, nil, account)
	elseif kind == "directory" then
		self:_request("getMusicDirectory", { id = item.id }, function(root, err)
			if not _favoriteActivationCurrent(self, generation) then return end
			if not root then return callback(nil, err) end
			local songs = {}
			for _, child in ipairs((root.directory or root).child or {}) do
				if not child.isDir then songs[#songs + 1] = child end
			end
			callback(tagged(songs))
		end, nil, account)
	elseif kind == "musicFolder" then
		self:_request("getIndexes", { musicFolderId = item.id }, function(root, err)
			if not _favoriteActivationCurrent(self, generation) then return end
			if not root then return callback(nil, err) end
			callback(tagged(((root.indexes or {}).child) or {}))
		end, nil, account)
	elseif kind == "artist" then
		self:_request("getArtist", { id = item.id }, function(root, err)
			if not _favoriteActivationCurrent(self, generation) then return end
			if not root then return callback(nil, err) end
			local albums = tagged((root.artist and root.artist.album) or {})
			local songs, albumIndex = {}, 1
			local function loadNextAlbum()
				if not _favoriteActivationCurrent(self, generation) then return end
				local album = albums[albumIndex]
				if not album then return callback(songs) end
				albumIndex = albumIndex + 1
				self:_request("getAlbum", { id = album.id }, function(albumRoot, albumErr)
					if not _favoriteActivationCurrent(self, generation) then return end
					if not albumRoot then return callback(nil, albumErr) end
					for _, song in ipairs(tagged(_tracksFrom(albumRoot.album or albumRoot))) do
						songs[#songs + 1] = song
					end
					loadNextAlbum()
				end, nil, account)
			end
			loadNextAlbum()
		end, nil, account)
	else
		callback(nil, self:string("SUBSONIC_EMPTY"))
	end
end

local function _loadFolderSongs(self, item, kind, callback, generation)
	local account = Accounts.accountOf(item)
	local function current()
		return _favoriteActivationCurrent(self, generation)
	end
	local songs, visited, failed = {}, {}, false
	local function fail(err)
		if failed or not current() then return end
		failed = true
		callback(nil, err)
	end
	local function append(newSongs)
		if not current() then return end
		Accounts.tagAll(newSongs, account)
		for _, song in ipairs(newSongs or {}) do songs[#songs + 1] = song end
	end
	local loadDirectory, loadArtist, loadFolder
	loadArtist = function(artistId, done)
		if not current() then return end
		local key = "artist:" .. tostring(artistId)
		if visited[key] then return done() end
		visited[key] = true
		_loadContainerSongs(self, { id = artistId, _account = account }, "artist", function(artistSongs, err)
			if failed or not current() then return end
			if not artistSongs then return fail(err) end
			append(artistSongs)
			done()
		end, generation)
	end
	loadDirectory = function(directoryId, done)
		if not current() then return end
		local key = "directory:" .. tostring(directoryId)
		if visited[key] then return done() end
		visited[key] = true
		self:_request("getMusicDirectory", { id = directoryId }, function(root, err)
			if failed or not current() then return end
			if not root then return fail(err) end
			local directories = {}
			for _, child in ipairs((root.directory or root).child or {}) do
				if child.isDir then directories[#directories + 1] = child
				else append({ child }) end
			end
			local index = 1
			local function nextDirectory()
				if failed or not current() then return end
				local child = directories[index]
				if not child then return done() end
				index = index + 1
				loadDirectory(child.id, nextDirectory)
			end
			nextDirectory()
		end, nil, account)
	end
	loadFolder = function(folderId, done)
		if not current() then return end
		local key = "musicFolder:" .. tostring(folderId)
		if visited[key] then return done() end
		visited[key] = true
		self:_request("getIndexes", { musicFolderId = folderId }, function(root, err)
			if failed or not current() then return end
			if not root then return fail(err) end
			local data = root.indexes or {}
			append(data.child or {})
			local entries = {}
			for _, group in ipairs(data.index or {}) do
				for _, entry in ipairs(group.artist or {}) do entries[#entries + 1] = entry end
			end
			local index = 1
			local function nextEntry()
				if failed or not current() then return end
				local entry = entries[index]
				if not entry then return done() end
				index = index + 1
				if _isDirectoryId(entry.id) then loadDirectory(entry.id, nextEntry)
				else loadArtist(entry.id, nextEntry) end
			end
			nextEntry()
		end, nil, account)
	end
	local function finish()
		if current() and not failed then callback(songs) end
	end
	if kind == "musicFolder" then loadFolder(item.id, finish)
	elseif kind == "directory" then loadDirectory(item.id, finish)
	else callback(nil, self:string("SUBSONIC_EMPTY")) end
end

local function _queueSongs(self, songs, nextInQueue)
	if not songs or #songs == 0 then return end
	if not self.currentSong or not self.queue or #self.queue == 0 then
		return _playQueue(self, songs, 1)
	end
	local at = nextInQueue and math.min((self.queueIndex or 0) + 1, #self.queue + 1) or (#self.queue + 1)
	for index, song in ipairs(songs) do table.insert(self.queue, at + index - 1, song) end
	_mirrorShuffleInsertion(self, songs, nextInQueue)
	if at <= (self.queueIndex or 0) then self.queueIndex = self.queueIndex + #songs end
	return true
end

local function _containerContext(self, item, kind, open)
	if not item then return EVENT_CONSUME end
	local account = Accounts.accountOf(item)
	local window = ContextMenuWindow(item.name or item.title or self:string("SUBSONIC"))
	local menu = SimpleMenu("menu")
	local function addAction(token, weight, action)
		menu:addItem({ text = self:string(token), weight = weight, callback = action })
	end
	addAction("SUBSONIC_OPEN", 1, function()
		window:hide()
		if open then open() end
		return EVENT_CONSUME
	end)
	local function withSongs(action)
		_loadContainerSongs(self, item, kind, function(songs, err)
			if not songs then return self:_message("SUBSONIC_ERROR", err) end
			if #songs == 0 then return self:_message("SUBSONIC_EMPTY") end
			window:hide()
			action(songs)
		end)
	end
	if kind == "album" or kind == "playlist" or kind == "artist" or kind == "directory" or kind == "musicFolder" then
		addAction("SUBSONIC_PLAY_NOW", 2, function() withSongs(function(songs) _playQueue(self, songs, 1) end) end)
		addAction("SUBSONIC_PLAY_NEXT", 3, function() withSongs(function(songs) _queueSongs(self, songs, true) end) end)
		addAction("SUBSONIC_ADD_TO_QUEUE", 4, function() withSongs(function(songs) _queueSongs(self, songs, false) end) end)
	end
	if kind == "album" or kind == "artist" then
		local favoriteParam = kind == "album" and "albumId" or "artistId"
		local starred = item.starred == true
		addAction(starred and "SUBSONIC_REMOVE_FAVORITE" or "SUBSONIC_ADD_FAVORITE", 5, function()
			self:_request(starred and "unstar" or "star", { [favoriteParam] = item.id }, function(result, err)
				if not result then return self:_message("SUBSONIC_ERROR", err) end
				item.starred = not starred
				window:hide()
				self:_message("SUBSONIC_SAVED")
			end, nil, account)
		end)
	end
	window:addWidget(menu)
	window:show(Window.transitionFadeIn)
	return EVENT_CONSUME
end

local function _showTracks(self, title, songs, account)
	account = account or Accounts.accountOf(songs and songs[1])
	Accounts.tagAll(songs, account)
	_showMenu(self, title, songs, function(song, index) _playQueue(self, songs, index) end,
		function(song, index) return _songContext(self, songs, index) end, "song", nil, account)
end

local function _showQueue(self)
	local queue = self.queue or {}
	_showMenu(self, self:string("SUBSONIC_QUEUE"), queue,
		function(song, index) _playQueue(self, queue, index) end,
		function(song, index) return _songContext(self, queue, index, true) end, "song",
		self.activeQueueIndex or self.pendingQueueIndex or self.queueIndex)
end

local function _showAlbum(self, album, account)
	account = account or Accounts.accountOf(album)
	Accounts.tag(album, account)
	self:_request("getAlbum", { id = album.id }, function(root, err)
		if not root then return self:_message("SUBSONIC_ERROR", err) end
		_showTracks(self, album.name or album.title or self:string("SUBSONIC_BROWSE_ALBUMS"), _tracksFrom(root.album or root), account)
	end, nil, account)
end

local function _showArtist(self, artist, account)
	account = account or Accounts.accountOf(artist)
	Accounts.tag(artist, account)
	self:_request("getArtist", { id = artist.id }, function(root, err)
		if not root then return self:_message("SUBSONIC_ERROR", err) end
		local albums = (root.artist and root.artist.album) or {}
		Accounts.tagAll(albums, account)
		_showMenu(self, artist.name, albums, function(album) _showAlbum(self, album, account) end,
			function(album) return _containerContext(self, album, "album", function() _showAlbum(self, album, account) end) end,
			"album", nil, account)
	end, nil, account)
end

local function _showDirectory(self, directory, account)
	account = account or Accounts.accountOf(directory)
	Accounts.tag(directory, account)
	self:_request("getMusicDirectory", { id = directory.id }, function(root, err)
		if not root then return self:_message("SUBSONIC_ERROR", err) end
		local node = root.directory or root
		local entries = {}
		for _, child in ipairs(node.child or {}) do
			entries[#entries + 1] = child
		end
		local songs = {}
		for _, child in ipairs(entries) do
			if not child.isDir then songs[#songs + 1] = child end
		end
		Accounts.tagAll(entries, account)
		Accounts.tagAll(songs, account)
		_showMenu(self, directory.name, entries, function(item)
			if item.isDir then
				_showDirectory(self, item, account)
			else
				for index, song in ipairs(songs) do
					if song.id == item.id then return _playQueue(self, songs, index) end
				end
			end
		end, function(item)
			local index = _songIndex(songs, item)
			if index then return _songContext(self, songs, index) end
			if item.isDir then
				return _containerContext(self, item, "directory", function() _showDirectory(self, item, account) end)
			end
			return EVENT_CONSUME
		end, function(item) return item.isDir and "directory" or "song" end, nil, account)
	end, nil, account)
end

function _browseArtists(self, account)
	account = account or "A"
	self:_request("getArtists", {}, function(root, err)
		if not root then return self:_message("SUBSONIC_ERROR", err) end
		local entries = {}
		for _, index in ipairs((root.artists and root.artists.index) or {}) do
			for _, artist in ipairs(index.artist or {}) do entries[#entries + 1] = artist end
		end
		Accounts.tagAll(entries, account)
		_showMenu(self, self:string("SUBSONIC_BROWSE_ARTISTS"), entries, function(artist) _showArtist(self, artist, account) end,
			function(artist) return _containerContext(self, artist, "artist", function() _showArtist(self, artist, account) end) end,
			"artist", nil, account)
	end, nil, account)
end

function _browseAlbums(self, method, title, params, account)
	account = account or "A"
	self:_request(method, params or {}, function(root, err)
		if not root then return self:_message("SUBSONIC_ERROR", err) end
		local albums = (root.albumList2 and root.albumList2.album) or (root.albumList and root.albumList.album) or {}
		Accounts.tagAll(albums, account)
		_showMenu(self, title, albums, function(album) _showAlbum(self, album, account) end,
			function(album) return _containerContext(self, album, "album", function() _showAlbum(self, album, account) end) end,
			"album", nil, account)
	end, nil, account)
end

_showMusicFolder = function(self, folder, account)
	account = account or Accounts.accountOf(folder)
	Accounts.tag(folder, account)
	self:_request("getIndexes", { musicFolderId = folder.id }, function(indexRoot, indexErr)
		if not indexRoot then return self:_message("SUBSONIC_ERROR", indexErr) end
		local indexData = indexRoot.indexes or {}
		local entries, songs = {}, {}
		for _, group in ipairs(indexData.index or {}) do
			for _, item in ipairs(group.artist or {}) do
				local kind = _isDirectoryId(item.id) and "folder" or "artist"
				entries[#entries + 1] = { label = item.name or item.title, kind = kind, item = item, _account = account }
			end
		end
		for _, song in ipairs(indexData.child or {}) do
			songs[#songs + 1] = song
			entries[#entries + 1] = { label = song.title, kind = "song", item = song, _account = account }
		end
		Accounts.tagAll(songs, account)
		_showMenu(self, folder.name, entries, function(entry)
			if entry.kind == "folder" then _showDirectory(self, entry.item, account)
			elseif entry.kind == "artist" then _showArtist(self, entry.item, account)
			else
				local index = _songIndex(songs, entry.item)
				if index then _playQueue(self, songs, index) end
			end
		end, function(entry)
			if entry.kind == "song" then
				local index = _songIndex(songs, entry.item)
				if index then return _songContext(self, songs, index) end
			elseif entry.kind == "artist" then
				return _containerContext(self, entry.item, "artist", function() _showArtist(self, entry.item, account) end)
			elseif entry.kind == "folder" then
				return _containerContext(self, entry.item, "directory", function() _showDirectory(self, entry.item, account) end)
			end
			return EVENT_CONSUME
		end, function(entry) return entry.kind end, nil, account)
	end, nil, account)
end

function _browsePlaylists(self, account)
	account = account or "A"
	self:_request("getPlaylists", {}, function(root, err)
		if not root then return self:_message("SUBSONIC_ERROR", err) end
		local lists = (root.playlists and root.playlists.playlist) or {}
		Accounts.tagAll(lists, account)
		_showMenu(self, self:string("SUBSONIC_BROWSE_PLAYLISTS"), lists, function(list)
			self:_request("getPlaylist", { id = list.id }, function(detail, detailErr)
				if not detail then return self:_message("SUBSONIC_ERROR", detailErr) end
				_showTracks(self, list.name, _tracksFrom(detail.playlist or detail), account)
			end, nil, account)
		end, function(list)
			return _containerContext(self, list, "playlist", function()
				self:_request("getPlaylist", { id = list.id }, function(detail, detailErr)
					if not detail then return self:_message("SUBSONIC_ERROR", detailErr) end
					_showTracks(self, list.name, _tracksFrom(detail.playlist or detail), account)
				end, nil, account)
			end)
		end, "playlist", nil, account)
	end, nil, account)
end

function _browseFolders(self, account)
	account = account or "A"
	self:_request("getMusicFolders", {}, function(root, err)
		if not root then return self:_message("SUBSONIC_ERROR", err) end
		local folders = (root.musicFolders and root.musicFolders.musicFolder) or {}
		Accounts.tagAll(folders, account)
		_showMenu(self, self:string("SUBSONIC_BROWSE_FOLDERS"), folders, function(folder)
			_showMusicFolder(self, folder, account)
		end, function(folder)
			return _containerContext(self, folder, "musicFolder", function() _showMusicFolder(self, folder, account) end)
		end, "musicFolder", nil, account)
	end, nil, account)
end

function _browseGenres(self, account)
	account = account or "A"
	self:_request("getGenres", {}, function(root, err)
		if not root then return self:_message("SUBSONIC_ERROR", err) end
		local genres = (root.genres and root.genres.genre) or {}
		Accounts.tagAll(genres, account)
		_showMenu(self, self:string("SUBSONIC_BROWSE_GENRES"), genres, function(genre)
			_browseAlbums(self, "getAlbumList2", genre.value, { type = "byGenre", genre = genre.value, size = 500 }, account)
		end, nil, nil, nil, account)
	end, nil, account)
end

function _browsePodcasts(self, account)
	account = account or "A"
	self:_request("getPodcasts", {}, function(root, err)
		if not root then return self:_message("SUBSONIC_ERROR", err) end
		local channels = (root.podcasts and root.podcasts.channel) or {}
		local entries = {}
		for _, channel in ipairs(channels) do
			for _, episode in ipairs(channel.episode or {}) do
				episode.title = channel.title .. " — " .. (episode.title or "")
				entries[#entries + 1] = episode
			end
		end
		_showTracks(self, self:string("SUBSONIC_BROWSE_PODCASTS"), entries, account)
	end, nil, account)
end

function _browseBookmarks(self, account)
	account = account or "A"
	self:_request("getBookmarks", {}, function(root, err)
		if not root then return self:_message("SUBSONIC_ERROR", err) end
		local bookmarks = (root.bookmarks and root.bookmarks.bookmark) or {}
		local songs = {}
		for _, bookmark in ipairs(bookmarks) do
			local song = bookmark.entry or bookmark
			song.title = (song.title or "?") .. " (" .. _text(self, "SUBSONIC_BOOKMARK") .. ")"
			songs[#songs + 1] = song
		end
		_showTracks(self, self:string("SUBSONIC_BROWSE_BOOKMARKS"), songs, account)
	end, nil, account)
end

function _browseSongs(self, method, title, params, account)
	account = account or "A"
	self:_request(method, params or {}, function(root, err)
		if not root then return self:_message("SUBSONIC_ERROR", err) end
		if root.starred2 then
			local starred = root.starred2
			local entries = {}
			Accounts.tagAll(starred.artist, account)
			Accounts.tagAll(starred.album, account)
			Accounts.tagAll(starred.song, account)
			for _, artist in ipairs(starred.artist or {}) do
				artist.starred = true
				entries[#entries + 1] = { label = self:string("SUBSONIC_ARTIST_PREFIX", artist.name), kind = "artist", item = artist }
			end
			for _, album in ipairs(starred.album or {}) do
				album.starred = true
				entries[#entries + 1] = { label = self:string("SUBSONIC_ALBUM_PREFIX", album.name), kind = "album", item = album }
			end
			for _, song in ipairs(starred.song or {}) do
				song.starred = true
				entries[#entries + 1] = { label = song.title, kind = "song", item = song }
			end
			_showMenu(self, title, entries, function(entry)
				if entry.kind == "artist" then _showArtist(self, entry.item, account)
				elseif entry.kind == "album" then _showAlbum(self, entry.item, account)
				else
					local songs = starred.song or {}
					local index = _songIndex(songs, entry.item)
					if index then _playQueue(self, songs, index) end
				end
			end, function(entry)
				if entry.kind == "song" then
					local songs = starred.song or {}
					local index = _songIndex(songs, entry.item)
					if index then return _songContext(self, songs, index) end
				elseif entry.kind == "artist" then
					return _containerContext(self, entry.item, "artist", function() _showArtist(self, entry.item, account) end)
				elseif entry.kind == "album" then
					return _containerContext(self, entry.item, "album", function() _showAlbum(self, entry.item, account) end)
				end
				return EVENT_CONSUME
			end, function(entry) return entry.kind end, nil, account)
		else
			_showTracks(self, title, _tracksFrom(root.randomSongs or root), account)
		end
	end, nil, account)
end

function _search(self, account)
	account = account or "A"
	local window = Window("text_list", self:string("SUBSONIC_BROWSE_SEARCH"))
	window._subsonic = true
	window._subsonicAccount = account
	window:addWidget(Textinput("textinput", "", function(widget)
		local term = widget:getValue()
		if term == "" then return false end
		self:_request("search3", { query = term, songCount = 100, albumCount = 100, artistCount = 100 }, function(root, err)
			if not root then return self:_message("SUBSONIC_ERROR", err) end
			local result = root.searchResult3 or {}
			local items = {}
			for _, artist in ipairs(result.artist or {}) do
				items[#items + 1] = { label = self:string("SUBSONIC_ARTIST_PREFIX", artist.name), kind = "artist", item = artist }
			end
			for _, album in ipairs(result.album or {}) do
				items[#items + 1] = { label = self:string("SUBSONIC_ALBUM_PREFIX", album.name), kind = "album", item = album }
			end
			for _, song in ipairs(result.song or {}) do
				items[#items + 1] = { label = song.title, kind = "song", item = song }
			end
			Accounts.tagAll(result.song, account)
			_showMenu(self, term, items, function(entry, index)
				if entry.kind == "artist" then _showArtist(self, entry.item, account)
				elseif entry.kind == "album" then _showAlbum(self, entry.item, account)
				else
					local songs = {}
					for _, resultEntry in ipairs(items) do
						if resultEntry.kind == "song" then songs[#songs + 1] = resultEntry.item end
					end
					for songIndex, song in ipairs(songs) do
						if song.id == entry.item.id then return _playQueue(self, songs, songIndex) end
					end
				end
			end, function(entry)
				if entry.kind == "song" then
					local songs = {}
					for _, resultEntry in ipairs(items) do
						if resultEntry.kind == "song" then songs[#songs + 1] = resultEntry.item end
					end
					local index = _songIndex(songs, entry.item)
					if index then return _songContext(self, songs, index) end
				elseif entry.kind == "artist" then
					return _containerContext(self, entry.item, "artist", function() _showArtist(self, entry.item, account) end)
				elseif entry.kind == "album" then
					return _containerContext(self, entry.item, "album", function() _showAlbum(self, entry.item, account) end)
				end
				return EVENT_CONSUME
			end, function(entry) return entry.kind end, nil, account)
		end, nil, account)
		return true
	end))
	self:tieAndShowWindow(window)
end

local function _editSetting(self, key, token, current, numeric, settingsWindow)
	local window = Window("text_list", self:string(token))
	window:addWidget(Textinput("textinput", tostring(current or ""), function(widget)
		local entered = widget:getValue()
		if numeric and not tonumber(entered) then return false end
		local settings = self:getSettings()
		settings[key] = numeric and tonumber(entered) or entered
		self:storeSettings()
		if key == "host" or key == "port" or key == "basePath" or key == "user" or key == "password" or
			key == "userB" or key == "passwordB" then
			self:_checkServerCapabilities()
		end
		widget:getWindow():hide()
		if settingsWindow then settingsWindow:hide() end
		self:settingsShow()
		return true
	end))
	self:tieAndShowWindow(window)
end

function settingsShow(self)
	local settings = self:getSettings()
	local fields = {
		{ "host", "SUBSONIC_SERVER", settings.host, false },
		{ "port", "SUBSONIC_PORT", settings.port, true },
		{ "basePath", "SUBSONIC_BASE_PATH", settings.basePath, false },
		{ "user", "SUBSONIC_USERNAME_A", settings.user, false },
		{ "password", "SUBSONIC_API_KEY_A", settings.password, false },
		{ "userB", "SUBSONIC_USERNAME_B", settings.userB, false },
		{ "passwordB", "SUBSONIC_API_KEY_B", settings.passwordB, false },
		{ "codec", "SUBSONIC_CODEC", settings.codec, false },
		{ "thresholdKB", "SUBSONIC_BUFFER", settings.thresholdKB or 128, true },
	}
	local entries = {}
	for i, field in ipairs(fields) do
		local secret = field[1] == "password" or field[1] == "passwordB"
		entries[i] = { label = _text(self, field[2]) .. ": " .. (secret and ((field[3] or "") ~= "" and "••••••" or "") or tostring(field[3] or "")), field = field }
	end
	local scrobbleOn = settings.scrobble ~= false
	local transcodeMode = settings.transcode or "auto"
	entries[#entries + 1] = {
		label = _text(self, "SUBSONIC_TRANSCODE") .. ": " ..
			_text(self, "SUBSONIC_TRANSCODE_" .. string.upper(transcodeMode)),
		choice = "transcode",
	}
	entries[#entries + 1] = {
		label = _text(self, "SUBSONIC_SCROBBLE") .. ": " .. _text(self, scrobbleOn and "SUBSONIC_ON" or "SUBSONIC_OFF"),
		toggle = "scrobble",
	}
	local settingsWindow
	settingsWindow = _showMenu(self, self:string("SUBSONIC_SETTINGS"), entries, function(entry)
		if entry.choice == "transcode" then
			local order = { "auto", "always", "never" }
			local current = self:getSettings()
			local mode = current.transcode or "auto"
			local nextIndex = 1
			for i = 1, #order do
				if order[i] == mode then nextIndex = (i % #order) + 1 end
			end
			current.transcode = order[nextIndex]
			self:storeSettings()
			settingsWindow:hide()
			self:settingsShow()
			return
		end
		if entry.toggle then
			local current = self:getSettings()
			current[entry.toggle] = (current[entry.toggle] == false)
			self:storeSettings()
			settingsWindow:hide()
			self:settingsShow()
			return
		end
		local field = entry.field
		_editSetting(self, field[1], field[2], field[3], field[4], settingsWindow)
	end)
end

local function _copyPresetTrack(song)
	local track = {}
	for _, key in ipairs({ "id", "title", "artist", "album", "suffix", "duration", "bitRate", "size", "contentType", "albumId", "coverArt", "type", "mediaType", "isDir", "samplingRate", "bitDepth" }) do
		track[key] = song[key]
	end
	return track
end

function subsonicSetPreset(self, entry, presetKind, slot, account)
	local item = entry.item or entry
	local kind = type(presetKind) == "function" and presetKind(entry) or presetKind
	if entry.kind then kind = entry.kind end
	if kind == "folder" then kind = "directory" end
	if not kind or not item or not item.id then
		Framework:playSound("BUMP")
		return EVENT_CONSUME
	end
	local origin = account or entry._account or Accounts.accountOf(item)
	local preset = { kind = kind, id = item.id, name = item.name or item.title or entry.label or "?", _account = origin,
		shuffle = self.shuffle and true or false,
		["repeat"] = self["repeat"] and true or false }
	if kind == "song" then
		preset.track = _copyPresetTrack(item)
		preset.track._account = origin
	end
	if not Accounts.addFavorite(self:getSettings(), slot, preset) then
		self:_message("SUBSONIC_PRESET_DUPLICATE", tostring(slot))
		return EVENT_CONSUME
	end
	self:storeSettings()
	self:_message("SUBSONIC_SAVED", self:string("SUBSONIC_PRESET_SAVED", slot, preset.name))
	return EVENT_CONSUME
end

_invalidateFavoriteActivations = function(self)
	self.favoriteActivationGeneration = (self.favoriteActivationGeneration or 0) + 1
	return self.favoriteActivationGeneration
end

-- Remember a shuffle change on the favorite that owns the playing queue, so the
-- next activation of that favorite starts the way the user left it.
local function _rememberFavoriteShuffle(self)
	local favorite = self.activeFavorite
	if not favorite or not favorite.preset then return end
	local shuffle = self.shuffle and true or false
	local repeatMode = self["repeat"] and true or false
	if favorite.preset.shuffle == shuffle and favorite.preset["repeat"] == repeatMode then return end
	favorite.preset.shuffle = shuffle
	favorite.preset["repeat"] = repeatMode
	self:storeSettings()
	log:warn("Subsonic modes saved for favorite slot ", tostring(favorite.slot),
		" shuffle=", tostring(shuffle), " repeat=", tostring(repeatMode))
end

local function _playPresetQueue(self, preset, songs, index, generation)
	if not _favoriteActivationCurrent(self, generation) then return false end
	local ok = _playQueue(self, songs, index)
	self.pendingFavorite = nil
	return ok
end

local function _activatePreset(self, preset, slot)
	local generation = _invalidateFavoriteActivations(self)
	local account = Accounts.accountOf(preset)
	self.pendingFavorite = { slot = slot, preset = preset }
	if preset.kind == "song" and preset.track then
		preset.track._account = account
		return _playPresetQueue(self, preset, { preset.track }, 1, generation)
	elseif preset.kind == "musicFolder" or preset.kind == "directory" then
		_loadFolderSongs(self, preset, preset.kind, function(songs, err)
			if not _favoriteActivationCurrent(self, generation) then return end
			if not songs then return self:_message("SUBSONIC_ERROR", err) end
			if #songs == 0 then return self:_message("SUBSONIC_EMPTY") end
			_playPresetQueue(self, preset, songs, 1, generation)
		end, generation)
	elseif preset.kind == "album" or preset.kind == "playlist" then
		local method = preset.kind == "album" and "getAlbum" or "getPlaylist"
		self:_request(method, { id = preset.id }, function(root, err)
			if not _favoriteActivationCurrent(self, generation) then return end
			if not root then return self:_message("SUBSONIC_ERROR", err) end
			local node = preset.kind == "album" and (root.album or root) or (root.playlist or root)
			local songs = _tracksFrom(node)
			Accounts.tagAll(songs, account)
			if #songs > 0 then _playPresetQueue(self, preset, songs, 1, generation)
			else self:_message("SUBSONIC_EMPTY") end
		end, nil, account)
	elseif preset.kind == "artist" then
		_loadContainerSongs(self, preset, "artist", function(songs, err)
			if not _favoriteActivationCurrent(self, generation) then return end
			if not songs then return self:_message("SUBSONIC_ERROR", err) end
			if #songs == 0 then return self:_message("SUBSONIC_EMPTY") end
			_playPresetQueue(self, preset, songs, 1, generation)
		end, generation)
	else
		self:_message("SUBSONIC_PRESET_EMPTY", tostring(slot))
	end
	return EVENT_CONSUME
end

local _showFavoriteList

local function _favoriteContext(self, slot, entry, index, parentWindow)
	local window = ContextMenuWindow(entry.label or entry.preset.name)
	local menu = SimpleMenu("menu")
	menu:addItem({ text = self:string("SUBSONIC_OPEN"), weight = 1, callback = function()
		window:hide()
		return _activatePreset(self, entry.preset, slot)
	end })
	local function onOff(value)
		return _text(self, value and "SUBSONIC_ON" or "SUBSONIC_OFF")
	end
	-- jive's string() returns a string object, not a Lua string: concatenating it
	-- raises "attempt to concatenate a table value". _text() gives the text back.
	menu:addItem({ text = _text(self, "SUBSONIC_SHUFFLE") .. ": " .. onOff(entry.preset.shuffle), weight = 3,
		callback = function()
			entry.preset.shuffle = not entry.preset.shuffle
			self:storeSettings()
			window:hide()
			return _favoriteContext(self, slot, entry, index, parentWindow)
		end })
	menu:addItem({ text = _text(self, "SUBSONIC_REPEAT") .. ": " .. onOff(entry.preset["repeat"]), weight = 4,
		callback = function()
			entry.preset["repeat"] = not entry.preset["repeat"]
			self:storeSettings()
			window:hide()
			return _favoriteContext(self, slot, entry, index, parentWindow)
		end })
	menu:addItem({ text = self:string("SUBSONIC_REMOVE_FROM_FAVORITE_LIST"), weight = 2, callback = function()
		if not Accounts.removeFavorite(self:getSettings(), slot, index) then return EVENT_CONSUME end
		self:storeSettings()
		window:hide()
		if parentWindow then parentWindow:hide() end
		self:_message("SUBSONIC_SAVED")
		_showFavoriteList(self, slot, true)
		return EVENT_CONSUME
	end })
	window:addWidget(menu)
	window:show(Window.transitionFadeIn)
	return EVENT_CONSUME
end

_showFavoriteList = function(self, slot, management)
	local settings = self:getSettings()
	local list = Accounts.favoriteList(settings, slot) or {}
	if #list == 0 then return self:_message("SUBSONIC_PRESET_EMPTY", tostring(slot)) end
	if #list == 1 and not management then return _activatePreset(self, list[1], slot) end
	local entries = {}
	for index, preset in ipairs(list) do
		local account = Accounts.accountOf(preset)
		entries[index] = {
			label = account .. " · " .. preset.name,
			kind = preset.kind,
			_account = account,
			item = preset.kind == "song" and preset.track or preset,
			preset = preset,
		}
	end
	local parentWindow
	parentWindow = _showMenu(self, self:string("SUBSONIC_FAVORITE_LIST", slot), entries, function(entry)
		return _activatePreset(self, entry.preset, slot)
	end, function(entry, index)
		return _favoriteContext(self, slot, entry, index, parentWindow)
	end, function(entry) return entry.kind end)
	if management then return parentWindow end
	return EVENT_CONSUME
end

function subsonicPlayPreset(self, slot)
	return _showFavoriteList(self, slot, false)
end

local function _showFavoriteLists(self)
	local entries = {}
	for slot = 1, 6 do
		entries[slot] = {
			self:string("SUBSONIC_FAVORITE_LIST", slot),
			function() return _showFavoriteList(self, slot, true) end,
		}
	end
	return _showMenu(self, self:string("SUBSONIC_FAVORITE_LISTS"), entries, function(entry) return entry[2]() end)
end

function nowPlaying(self)
	--[[ The stock Now Playing screen

	Standalone Radio publishes what is playing to Standalone Base
	(/api/nowplaying), and the firmware's own Now Playing applet draws it, with
	the position, the artwork and the stock keys. There is no Subsonic screen of
	our own on this firmware; this only brings that screen up.
	--]]
	if appletManager:hasService("goNowPlaying") then
		local ok, result = pcall(function() return appletManager:callService("goNowPlaying") end)
		if ok then return result end
		log:warn("goNowPlaying failed: ", tostring(result))
	end
	local song = self.currentSong
	if not song then return end
	local title = song.title or "?"
	local artist = song.artist or ""
	local album = song.album or ""
	local menu = SimpleMenu("menu")
	local window = Window("text_list", self:string("SUBSONIC_NOW_PLAYING"))
	local info = Textarea("text", title .. "\n" .. _text(self, "SUBSONIC_ARTIST") .. ": " .. artist .. "\n" .. _text(self, "SUBSONIC_ALBUM") .. ": " .. album)
	window:addWidget(info)
	local controls = {
		{ "SUBSONIC_PAUSE", function() self:subsonicControl("pause") end },
		{ "SUBSONIC_RESUME", function() self:subsonicControl("resume") end },
		{ "SUBSONIC_PREVIOUS", function() self:subsonicControl("previous") end },
		{ "SUBSONIC_NEXT", function() self:subsonicControl("next") end },
		{ "SUBSONIC_SEEK_BACK", function() self:subsonicControl("seek", (self:subsonicGetStatus().elapsed or 0) - 10) end },
		{ "SUBSONIC_SEEK_FORWARD", function() self:subsonicControl("seek", (self:subsonicGetStatus().elapsed or 0) + 10) end },
		{ "SUBSONIC_VOLUME_DOWN", function() self:subsonicControl("volumeDown") end },
		{ "SUBSONIC_VOLUME_UP", function() self:subsonicControl("volumeUp") end },
		{ "SUBSONIC_STOP", function() self:subsonicControl("stop") end },
		{ "SUBSONIC_STATUS", function() self:showStatus() end },
	}
	for i, control in ipairs(controls) do
		menu:addItem({ text = self:string(control[1]), weight = i, callback = control[2] })
	end
	window:addWidget(menu)
	window._subsonic = true
	window._subsonicPresetTrack = song
	self:tieAndShowWindow(window)
	window:addTimer(1000, function()
		if self.currentSong ~= song then return end
		local status = decode:status() or {}
		local elapsed = math.floor((tonumber(status.elapsed) or 0) / 1000)
		local duration = tonumber(song.duration) or 0
		local function clock(seconds)
			return string.format("%d:%02d", math.floor(seconds / 60), seconds % 60)
		end
		info:setValue(title .. "\n" .. _text(self, "SUBSONIC_ARTIST") .. ": " .. artist .. "\n" .. _text(self, "SUBSONIC_ALBUM") .. ": " .. album .. "\n\n" ..
			clock(elapsed) .. " / " .. (duration > 0 and clock(duration) or "--:--") ..
			"\n" .. tostring(lastEvent))
	end)
end

-- Services used by the native title-bar Now Playing button.
function subsonicIsPlaying(self)
	if not (self.currentSong or self.pendingSong) or lastEvent == "stopped" then return false end
	-- another source may have started meanwhile: only a station of ours counts
	local player = _streamPlayer()
	if type(player) == "table" then
		local cur = player.desiredStation
		if type(cur) ~= "table" or cur.source ~= "subsonic" then return false end
	end
	return true
end

-- True while the current track was pushed by the UPnP renderer rather than
-- browsed on the Subsonic server: its length and position come from the
-- controller, so the Now Playing screen hides progress, repeat and shuffle.
function subsonicIsUpnp(self)
	local track = self.currentSong or self.pendingSong
	return track ~= nil and track.upnp == true
end

function subsonicShowNowPlaying(self)
	return self:nowPlaying()
end

function subsonicGetTrack(self)
	if self.skipPendingIndex and self.queue and self.queue[self.skipPendingIndex] then
		return self.queue[self.skipPendingIndex]
	end
	return self.currentSong or self.pendingSong
end

function subsonicGetStatus(self)
	local player = _streamPlayer()
	local cur = type(player) == "table" and player.desiredStation or nil
	local elapsed = 0
	if type(cur) == "table" and cur.source == "subsonic" then
		elapsed = math.floor((tonumber(cur.position_ms) or 0) / 1000)
	end
	if self.scrubTarget then elapsed = math.floor(self.scrubTarget) end
	if self.skipPendingIndex then elapsed = 0 end
	return {
		elapsed = elapsed,
		duration = tonumber((self.currentSong or self.pendingSong) and (self.currentSong or self.pendingSong).duration) or 0,
		paused = self.paused or false,
		starting = self.pendingSong ~= nil and lastEvent ~= "stopped",
		startingSession = self.pendingSong and self.pendingSong.session,
		volume = self:_currentVolume(),
		muted = self:_isMuted(),
		lastEvent = lastEvent,
		failure = self.lastFailure,
		queueIndex = self.skipPendingIndex or self.activeQueueIndex or self.pendingQueueIndex or self.queueIndex or 1,
		queueSize = self.queue and #self.queue or 1,
		trackGeneration = self.activeTrackGeneration or 0,
		["repeat"] = self["repeat"] or false,
		shuffle = self.shuffle or false,
	}
end

function subsonicFetchCoverArt(self, icon, track)
	if track and track.url then
		-- external track: the cover art is a plain http:// URL (or nothing)
		if track.artworkUrl and string.match(track.artworkUrl, "^http://") then
			local request = RequestHttp(icon:sink(), "GET", track.artworkUrl)
			_httpSocket(self, "coverart", request:getURI()):fetch(request)
			return true
		end
		icon:setValue(nil)
		return false
	end
	local coverArt = track and (track.coverArt or track.albumId)
	if not coverArt then
		icon:setValue(nil)
		return false
	end
	local settings = self:getSettings()
	local host, port = _hostPort(settings)
	local url = "http://" .. host .. ":" .. port .. _apiPath(settings, "getCoverArt", {
		id = coverArt,
		size = 180,
	}, Accounts.accountOf(track))
	local request = RequestHttp(icon:sink(), "GET", url)
	local uri = request:getURI()
	_httpSocket(self, "coverart", uri):fetch(request)
	return true
end

function subsonicControl(self, action, value)
	if action == "stop" and value ~= nil and self.queueSession ~= value then return false end
	if action == "stop" then _invalidateFavoriteActivations(self) end
	local player = _streamPlayer()
	if action == "toggle" then
		if self.paused then
			if type(player) == "table" then pcall(function() player:play() end) end
			self.paused = false
		else
			if type(player) == "table" then pcall(function() player:pause() end) end
			self.paused = true
		end
	elseif action == "pause" then
		if not self.paused then
			if type(player) == "table" then pcall(function() player:pause() end) end
			self.paused = true
		end
	elseif action == "resume" then
		if self.paused then
			if type(player) == "table" then pcall(function() player:play() end) end
			self.paused = false
		end
	elseif action == "stop" then
		if not self.resumeLocked and self:subsonicIsPlaying() then self:_rememberForResume(0) end
		_cancelNetworkResume(self)
		self.activeFavorite = nil
		self.pendingFavorite = nil
		self:_scrobbleCancel()
		self.skipToken = (self.skipToken or 0) + 1
		self.queueGeneration = (self.queueGeneration or 0) + 1
		self.queueSession = nil
		self.suppressEndUntil = Framework:getTicks() + 3000
		self.pendingSeekTarget = nil
		if self.stationTimer then self.stationTimer:stop() self.stationTimer = nil end
		self.currentSong, self.pendingSong = nil, nil
		if type(player) == "table" then pcall(function() player:stop() end) end
		lastEvent = "stopped"
	elseif action == "next" then
		if not self.queue or #self.queue == 0 then return false end
		local nextIndex = (self.skipPendingIndex or self.queueIndex or 0) + 1
		if nextIndex > #self.queue then
			if self["repeat"] then nextIndex = 1 else return false end
		end
		_skipTo(self, nextIndex)
	elseif action == "previous" then
		if not self.queue or #self.queue == 0 then return false end
		local previousIndex = (self.skipPendingIndex or self.queueIndex or 1) - 1
		if previousIndex < 1 then previousIndex = self["repeat"] and #self.queue or 1 end
		_skipTo(self, previousIndex)
	elseif action == "repeat" then
		self["repeat"] = not self["repeat"]
	elseif action == "shuffle" then
		if not self.shuffle then _shuffleOn(self) else _shuffleOff(self) end
		_rememberFavoriteShuffle(self)
	elseif action == "seek" then
		-- no seek on this firmware: StreamPlayer plays a file from its start
		log:warn("Subsonic: seek ", tostring(value), " is not supported by the standalone player")
		return false
	elseif action == "volume" then
		self:_setVolume(value)
	elseif action == "mute" then
		self:_toggleMute()
	elseif action == "setMute" then
		self:_setMute(value)
	elseif action == "volumeDown" or action == "volumeUp" then
		local direction = action == "volumeUp" and 1 or -1
		self:subsonicControl("volume", self:_currentVolume() + direction * 3)
	end
	return true
end

function subsonicOpenBrowser(self)
	self:showMenu()
end

-- Reachable from the Now Playing screen with the "go" (knob press) key, because
-- the shuffle/repeat buttons of the on-screen controls need a touch screen.
function _showPlayOptions(self)
	local function onOff(value) return _text(self, value and "SUBSONIC_ON" or "SUBSONIC_OFF") end
	local entries = {
		{ label = _text(self, "SUBSONIC_QUEUE"), kind = "queue" },
		{ label = _text(self, "SUBSONIC_SHUFFLE") .. ": " .. onOff(self.shuffle), kind = "shuffle" },
		{ label = _text(self, "SUBSONIC_REPEAT") .. ": " .. onOff(self["repeat"]), kind = "repeat" },
	}
	local window
	window = _showMenu(self, self:string("SUBSONIC_PLAY_OPTIONS"), entries, function(entry)
		if entry.kind == "queue" then return _showQueue(self) end
		self:subsonicControl(entry.kind)
		window:hide()
		self:_showPlayOptions()
	end)
end

-- Play a stream that is not on the Subsonic server (used by the UPnP renderer).
-- track = { url = "http://...", title, artist, album, artworkUrl, duration, mime }
-- Play one browsed song now. Any applet that already holds a song table can use
-- this instead of building a station itself.
function subsonicPlaySong(self, songOrList, index)
	if type(songOrList) ~= "table" then return false end
	if songOrList.id then return _playQueue(self, { songOrList }, 1) or false end
	return _playQueue(self, songOrList, index or 1) or false
end


function subsonicPlayExternal(self, track, startAt)
	if type(track) ~= "table" or type(track.url) ~= "string" or not _parseHttpUrl(track.url) then
		return false
	end
	--[[ A controller rarely sends a usable MIME ("*"), and a Subsonic stream URL
	without format= serves the file's own coding, which this decoder may not take
	(a FLAC played as mp3 is silence). Ask the same server to convert, exactly as
	a browsed track does when its suffix is unsupported.
	--]]
	local mime = string.lower(tostring(track.mime or ""))
	if (mime == "" or mime == "*" or mime == "audio/*") and
		string.find(track.url, "/rest/stream", 1, true) and
		not string.find(track.url, "format=", 1, true) then
		track.url = track.url .. (string.find(track.url, "?", 1, true) and "&" or "?") ..
			"format=mp3&maxBitRate=320"
		track.mime = "audio/mpeg"
	end
	track.id = track.id or ("external:" .. track.url)
	-- Pushed by the UPnP renderer: mark it so the Now Playing screen knows the
	-- position and transport flags come from a controller, not from a browse.
	track.upnp = true
	--[[ A controller's metadata usually has no length (res@duration is absent and
	the protocol info says "*"), and a controller that cannot tell the length may
	jump to the next track at any moment. The stream URL names its song, so the
	length is asked for and filled in once the request answers.
	--]]
	-- either gap is worth one request: a controller may send a length but no picture
	-- (Tempus sends no upnp:albumArtURI at all), or the other way round
	if (tonumber(track.duration) or 0) <= 0 or not track.artworkUrl then
		local id = string.match(track.url, "[?&]id=([^&]+)")
		if id then
			id = (string.gsub(id, "%%(%x%x)", function(hexByte)
				return string.char(tonumber(hexByte, 16))
			end))
			local settings = self:getSettings()
			self:_request("getSong", { id = id }, function(response)
				local song = response and response.song
				if type(song) ~= "table" then return end
				if self.stationSong ~= track and self.currentSong ~= track then return end
				track.duration = tonumber(song.duration) or track.duration
				if self.station and self.station.id == _stationId(track) then
					self.station.duration_ms = (tonumber(track.duration) or 0) * 1000
				end
				--[[ The picture, which a controller may not name at all: Tempus sends
				no upnp:albumArtURI, so the cover had to come from somewhere. The song
				the server just answered carries its cover art id, which becomes the
				same getCoverArt URL a browsed track uses. The station is updated and
				the now-playing client told, so the picture appears without waiting for
				the next position update.
				--]]
				if song.coverArt and not track.artworkUrl then
					local art = _coverArtUrl(settings, { coverArt = song.coverArt,
						_account = Accounts.accountOf(track) })
					if art then
						track.artworkUrl = art
						if self.station and self.station.id == _stationId(track) then
							self.station.favicon = art
							local radio = _radio()
							pcall(function()
								radio.baseNowPlaying:updateTrackArtwork(art, self.station, nil, nil)
							end)
						end
					end
				end
				log:warn("Subsonic: length of the handed-over track is ", tostring(track.duration),
					" s, cover art ", tostring(track.artworkUrl and "found" or "none"))
			end, true, Accounts.accountOf(track))
		end
	end
	if not track.suffix then
		local _, _, path = _parseHttpUrl(track.url)
		local suffix = string.match(string.match(path, "^[^?#]*") or "", "%.(%w+)$")
		track.suffix = suffix and string.lower(suffix) or nil
	end
	-- Tell the renderer whether the stream could actually be started, so a Play
	-- for a dead or unresolvable URL answers with a UPnP error instead of
	-- pretending to play.
	return _playQueue(self, { track }, 1, startAt) or false
end

-- Announce the track that follows the current external one (gapless "next URI"),
-- or pass nil to forget it.
function subsonicSetNextExternal(self, track)
	-- while a new track is starting, that one is the current one
	local current = self.pendingSong or self.currentSong
	if not (current and current.url and self.queue and self.queueIndex) then return false end
	for i = #self.queue, self.queueIndex + 1, -1 do self.queue[i] = nil end
	if track and track.url and _parseHttpUrl(track.url) then
		track.id = track.id or ("external:" .. track.url)
		track.upnp = true
		self.queue[self.queueIndex + 1] = track
	end
	return true
end

function subsonicOpenQueue(self)
	return _showQueue(self)
end

function showStatus(self)
	local status = decode:status() or {}
	self:_message("SUBSONIC_STATUS", self:string("SUBSONIC_STATUS_EVENT", tostring(lastEvent)) ..
		"\n" .. self:string("SUBSONIC_STATUS_BYTES", tostring(status.bytesReceivedL)) ..
		"\n" .. self:string("SUBSONIC_STATUS_BUFFER", tostring(status.decodeFull), tostring(status.decodeSize)) ..
		"\n" .. self:string("SUBSONIC_STATUS_OUTPUT", tostring(status.outputTime)) ..
		"\n" .. self:string("SUBSONIC_STATUS_TRACKS", tostring(status.tracksStarted)))
end

local function _accountLabel(self, account)
	local user = Accounts.credentials(self:getSettings(), account)
	if user ~= "" then return user end
	return self:string(account == "B" and "SUBSONIC_USER_B" or "SUBSONIC_USER_A")
end

local function _showAccountMenu(self, account)
	local menu = {
		{ "SUBSONIC_BROWSE_ARTISTS", function() self:_browseArtists(account) end },
		{ "SUBSONIC_BROWSE_ALBUMS", function() _browseAlbums(self, "getAlbumList2", self:string("SUBSONIC_BROWSE_ALBUMS"), { type = "alphabeticalByName", size = 500 }, account) end },
		{ "SUBSONIC_BROWSE_SONGS", function() _browseSongs(self, "getRandomSongs", self:string("SUBSONIC_BROWSE_SONGS"), { size = 100 }, account) end },
		{ "SUBSONIC_BROWSE_PLAYLISTS", function() self:_browsePlaylists(account) end },
		{ "SUBSONIC_BROWSE_FOLDERS", function() self:_browseFolders(account) end },
		{ "SUBSONIC_BROWSE_STARRED", function() _browseSongs(self, "getStarred2", self:string("SUBSONIC_BROWSE_STARRED"), nil, account) end },
		{ "SUBSONIC_BROWSE_RECENT", function() _browseAlbums(self, "getAlbumList2", self:string("SUBSONIC_BROWSE_RECENT"), { type = "recent", size = 200 }, account) end },
		{ "SUBSONIC_BROWSE_MOST_PLAYED_ALBUMS", function() _browseAlbums(self, "getAlbumList2", self:string("SUBSONIC_BROWSE_MOST_PLAYED_ALBUMS"), { type = "frequent", size = 200 }, account) end },
		{ "SUBSONIC_BROWSE_SEARCH", function() _search(self, account) end },
		{ "SUBSONIC_BROWSE_GENRES", function() self:_browseGenres(account) end },
		{ "SUBSONIC_BROWSE_PODCASTS", function() self:_browsePodcasts(account) end },
		{ "SUBSONIC_BROWSE_BOOKMARKS", function() self:_browseBookmarks(account) end },
	}
	_showMenu(self, _accountLabel(self, account), menu, function(entry) entry[2]() end, nil, nil, nil, account)
end

function showMenu(self)
	local menu = {
		{ _accountLabel(self, "A"), function() _showAccountMenu(self, "A") end },
		{ _accountLabel(self, "B"), function() _showAccountMenu(self, "B") end },
		{ "SUBSONIC_FAVORITE_LISTS", function() _showFavoriteLists(self) end },
		{ "SUBSONIC_QUEUE", function() _showQueue(self) end },
		{ "SUBSONIC_PLAY_OPTIONS", function() _showPlayOptions(self) end },
		{ "SUBSONIC_NOW_PLAYING", function() self:nowPlaying() end },
		{ "SUBSONIC_SETTINGS", function() self:settingsShow() end },
	}
	_showMenu(self, self:string("SUBSONIC"), menu, function(entry) entry[2]() end)
end

local function _activeSubsonicWindow()
	-- Context menus and transient dialogs can sit above the browser view. Find
	-- the topmost Subsonic-owned view in the stack instead of assuming it is
	-- the first non-transient window.
	for _, window in ipairs(Framework.windowStack or {}) do
		if window._subsonic then return window end
	end
end

local function _presetSelection(window)
	local entry, kind
	if window._subsonicPresetMenu and window._subsonicPresetEntries then
		local index = window._subsonicPresetMenu:getSelectedIndex()
		entry = index and window._subsonicPresetEntries[index] or nil
		kind = window._subsonicPresetKind
	elseif window._subsonicPresetTrack then
		entry, kind = window._subsonicPresetTrack, "song"
	end
	if not entry then return end
	local account = entry._account or (entry.item and entry.item._account) or window._subsonicAccount or
		Accounts.accountOf(entry.item or entry)
	return entry, kind, account
end

-- Stay loaded after the last Subsonic window closes. Without this the applet
-- manager frees the applet (and unloads the module), which would orphan the
-- running playback, lose the queue and register the key listeners twice.
function free(self)
	return false
end

function init(self)
	self.resume = self:getSettings().resume
	self.lastPowerState = jiveMain:getSoftPowerState()
	self.nowPlayingItemTimer = Timer(1000, function() self:_syncNowPlayingItem() end)
	self.nowPlayingItemTimer:start()
	self.queue = {}
	self.queueIndex = 0
	self.supportsTranscodeOffset = false
	self.activeStreamOffset = 0
	self.supportsByteRange = false
	self.mp3SeekTables = {}
	lastEvent = "none"
	self.pendingPresetPlay = {}
	self.presetReleased = {}
	self.presetHeld = {}
	self.presetAssigned = {}
	self.presetActionAt = {}
	self.presetActionTimers = {}
	self:_checkServerCapabilities()
	-- The preset buttons belong to Standalone Radio on this firmware: it stores
	-- whatever station is playing (a Subsonic track included) and plays it back,
	-- so "the last one set wins" holds without this applet binding the keys.
	-- The favourite lists (Settings > Subsonic) are separate and remain ours.
	local presetKeys = {}
	local function savePreset(applet, slot)
		local active = _activeSubsonicWindow()
		if active then
			local entry, kind, account = _presetSelection(active)
			if entry and kind then applet:subsonicSetPreset(entry, kind, slot, account) end
			return
		end
		-- Outside the Subsonic windows, holding a button stores the playing track.
		local song = applet.currentSong or applet.pendingSong
		if song and not song.url then applet:subsonicSetPreset({ item = song }, "song", slot, Accounts.accountOf(song)) end
	end
	local function cancelPresetTimer(applet, slot)
		local timer = applet.presetActionTimers[slot]
		if timer then
			timer:stop()
			applet.presetActionTimers[slot] = nil
		end
	end
	-- Hardware transport keys. While a Subsonic track is playing they control it,
	-- otherwise they continue to the stock handlers (which talk to LMS).
	local transport = {
		pause = function(applet) applet:subsonicControl("toggle") end,
		-- Resume is a no-op on a running track, so Play has no other job while
		-- Subsonic owns the audio: use it to bring up Now Playing.
		play = function(applet)
			applet:subsonicControl("resume")
			applet:nowPlaying()
		end,
		stop = function(applet) applet:subsonicControl("stop") end,
		jump_fwd = function(applet) applet:subsonicControl("next") end,
		jump_rew = function(applet)
			-- no seek: a held/pressed back key always goes to the previous track
			applet:subsonicControl("previous")
		end,
	}
	for actionName, command in pairs(transport) do
		Framework:addActionListener(actionName, self, function(applet)
			if not applet:subsonicIsPlaying() then
				if (actionName == "play" or actionName == "pause") and applet:_resumePreferred() then
					local lp = _lmsPlayer()
					local mode = lp and lp:getPlayMode()
					if mode ~= "play" and mode ~= "pause" then
						Framework:playSound("PLAYBACK")
						applet:subsonicResume()
						return EVENT_CONSUME
					end
				end
				return EVENT_UNUSED
			end
			Framework:playSound("PLAYBACK")
			command(applet)
			return EVENT_CONSUME
		end, -0.5)
	end

	-- Switching off: stop and remember. We never consume the key, the firmware
	-- still has to switch the screen and the player off.
	for actionName, always in pairs({ power = false, power_off = true }) do
		Framework:addActionListener(actionName, self, function(applet)
			if always or jiveMain:getSoftPowerState() == "on" then applet:_enterStandby() end
			return EVENT_UNUSED
		end, -0.5)
	end

	-- Holding forward/back used to scrub the track; there is no seek on this
	-- firmware, and taking the stock LMS scanner popup away without a scan to
	-- offer would leave the keys dead, so the actions are left alone.

	-- Pressing the volume knob: mute / unmute (the stock handler talks to LMS).
	Framework:addActionListener("mute", self, function(applet)
		if not applet:subsonicIsPlaying() then return EVENT_UNUSED end
		applet:_toggleMute()
		return EVENT_CONSUME
	end, -0.5)

	-- IR remote / keyboard shuffle and repeat keys.
	for actionName, control in pairs({ shuffle_toggle = "shuffle", repeat_toggle = "repeat" }) do
		Framework:addActionListener(actionName, self, function(applet)
			if not applet:subsonicIsPlaying() then return EVENT_UNUSED end
			applet:subsonicControl(control)
			return EVENT_CONSUME
		end, -0.5)
	end

	-- On the Subsonic Now Playing screen: "go" opens the playback options,
	-- "add" the context menu of the current track.
	local function npWindowOnTop()
		local top = (Framework.windowStack or {})[1]
		return top ~= nil and top._subsonicPresetTrack ~= nil and top._subsonicPresetMenu == nil
	end
	Framework:addActionListener("go", self, function(applet)
		local playing = applet.currentSong or applet.pendingSong
		if not (applet:subsonicIsPlaying() and npWindowOnTop()) or (playing and playing.url) then return EVENT_UNUSED end
		applet:_showPlayOptions()
		return EVENT_CONSUME
	end, -0.5)
	Framework:addActionListener("add", self, function(applet)
		local song = applet.currentSong or applet.pendingSong
		if not (song and not song.url and applet:subsonicIsPlaying() and npWindowOnTop()) then return EVENT_UNUSED end
		_songContext(applet, { song }, 1, false)
		return EVENT_CONSUME
	end, -0.5)

	-- A slot belongs either to Subsonic or to another source (LMS), never both.
	-- Holding a button is "ours" while a Subsonic screen is open or a Subsonic
	-- track is playing; otherwise it belongs to whoever else handles the key.
	local function holdIsMine(applet)
		return _activeSubsonicWindow() ~= nil or applet:subsonicIsPlaying()
	end
	local function lmsPlayerPresent()
		local ok, current = pcall(function() return appletManager:callService("getCurrentPlayer") end)
		if not ok or not current then return false end
		local ok2, connected = pcall(function() return current:isConnected() end)
		return (ok2 and connected) and true or false
	end
	-- Another source sets this slot: drop our list so the slot goes back to
	-- it. Only done when something else can actually take the slot over.
	local function releaseSlot(applet, slot)
		cancelPresetTimer(applet, slot)
		applet.pendingPresetPlay[slot] = nil
		local settings = applet:getSettings()
		if not Accounts.favoriteList(settings, slot) then return end
		if not lmsPlayerPresent() then return end
		settings.favoriteLists[tostring(slot)] = nil
		applet:storeSettings()
	end
	self.presetKeyListener = Framework:addListener(EVENT_KEY_DOWN + EVENT_KEY_UP + EVENT_KEY_HOLD, function(event)
		local keycode = event:getKeycode()
		if keycode == KEY_FWD or keycode == KEY_REW then
			-- The stock player handler takes this key before actions are made
			-- (SlimBrowserApplet's player key handler), so it is caught here.
			if event:getType() ~= EVENT_KEY_DOWN or not self:subsonicIsPlaying() then
				return EVENT_UNUSED
			end
			self:subsonicControl(keycode == KEY_FWD and "next" or "previous")
			return EVENT_CONSUME
		end
		local slot = presetKeys[keycode]
		if not slot then return EVENT_UNUSED end
		local eventType = event:getType()
		if eventType == EVENT_KEY_DOWN then
			cancelPresetTimer(self, slot)
			self.pendingPresetPlay[slot] = nil
			self.presetReleased[slot] = nil
			self.presetHeld[slot] = nil
			self.presetAssigned[slot] = nil
			return EVENT_UNUSED
		elseif eventType == EVENT_KEY_UP then
			self.presetReleased[slot] = true
			if self.pendingPresetPlay[slot] and not self.presetHeld[slot] then
				cancelPresetTimer(self, slot)
				self.pendingPresetPlay[slot] = nil
				self:subsonicPlayPreset(slot)
				return EVENT_CONSUME
			end
			return EVENT_UNUSED
		end
		self.presetHeld[slot] = true
		cancelPresetTimer(self, slot)
		self.pendingPresetPlay[slot] = nil
		if not holdIsMine(self) then
			-- Not ours: let the key through so LMS can store its own preset.
			if not self.presetAssigned[slot] then
				self.presetAssigned[slot] = true
				releaseSlot(self, slot)
			end
			return EVENT_UNUSED
		end
		if not self.presetAssigned[slot] then
			self.presetAssigned[slot] = true
			savePreset(self, slot)
		end
		return EVENT_CONSUME
	end, -0.5)
	self.presetActionListeners = {}
	for preset = 1, 6 do
		local slot = preset
		for _, actionPrefix in ipairs({ "play_preset_", "set_preset_" }) do
			local actionName = actionPrefix .. slot
			local handle = Framework:addActionListener(actionName, self, function(applet)
				local active = _activeSubsonicWindow()
				if not active then
					-- Outside Subsonic windows: play an assigned preset, or store the
					-- playing track on hold. Otherwise leave the key to other applets.
					local settings = applet:getSettings()
					local isPlay = string.match(actionName, "^play_preset_") ~= nil
					local usable
					if isPlay then
						usable = Accounts.favoriteList(settings, slot) ~= nil
					else
						usable = applet:subsonicIsPlaying()
					end
					if not usable then
						if not isPlay then releaseSlot(applet, slot) end
						return EVENT_UNUSED
					end
				end
				if string.match(actionName, "^play_preset_") then
					local now = Framework:getTicks()
					local previous = applet.presetActionAt[slot]
					if applet.presetHeld[slot] and previous and now - previous <= 400 then
						applet.presetActionAt[slot] = now
						return EVENT_CONSUME
					end
					if previous and now - previous <= 400 then
						cancelPresetTimer(applet, slot)
						applet.pendingPresetPlay[slot] = nil
						applet.presetHeld[slot] = true
						applet.presetActionAt[slot] = now
						if not applet.presetAssigned[slot] then
							applet.presetAssigned[slot] = true
							savePreset(applet, slot)
						end
						return EVENT_CONSUME
					end
					cancelPresetTimer(applet, slot)
					applet.presetHeld[slot] = nil
					applet.presetAssigned[slot] = nil
					applet.presetActionAt[slot] = now
					if applet.presetReleased[slot] then
						applet.presetReleased[slot] = nil
						applet:subsonicPlayPreset(slot)
					else
						applet.pendingPresetPlay[slot] = true
						local timer
						timer = Timer(400, function()
							if applet.pendingPresetPlay[slot] then
								applet.pendingPresetPlay[slot] = nil
								applet.presetActionTimers[slot] = nil
								if not applet.presetHeld[slot] and (_activeSubsonicWindow() or Accounts.favoriteList(applet:getSettings(), slot)) then
									applet:subsonicPlayPreset(slot)
								end
							end
						end, true)
						applet.presetActionTimers[slot] = timer
						timer:start()
					end
				else
					cancelPresetTimer(applet, slot)
					applet.pendingPresetPlay[slot] = nil
					applet.presetHeld[slot] = true
					applet.presetActionAt[slot] = Framework:getTicks()
					if not applet.presetAssigned[slot] then
						applet.presetAssigned[slot] = true
						savePreset(applet, slot)
					end
				end
				return EVENT_CONSUME
			end, -0.5)
			self.presetActionListeners[#self.presetActionListeners + 1] = handle
		end
	end
end
