--[[ Audiobookshelf browser and audiobook playback for the standalone radio.

The stack has one decoder and one owner: Standalone Radio's StreamPlayer. So this
applet never builds a Playback and never calls decode. It asks the Audiobookshelf
API what to play, then hands StreamPlayer one station per audio file and follows
that station from the outside: an audiobook is a queue of ordinary "episode"
stations, one per track, and the next track is handed over when the current one
ends. What is playing is drawn by the firmware's own Now Playing screen, because
StreamPlayer publishes the station to Standalone Base (/api/nowplaying).

There is no seek on this firmware. A resume therefore starts at the beginning of
the track that contains the saved position; the saved position is written back to
the server as the book-level position (track start offset + elapsed), so the next
client continues where this radio actually is.
--]]

local oo             = require("loop.simple")
local string         = require("string")
local table          = require("table")
local json           = require("json")
local ltn12          = require("ltn12")
local Applet         = require("jive.Applet")
local Framework      = require("jive.ui.Framework")
local Window         = require("jive.ui.Window")
local SimpleMenu     = require("jive.ui.SimpleMenu")
local Textarea       = require("jive.ui.Textarea")
local Textinput      = require("jive.ui.Textinput")
local RequestHttp    = require("jive.net.RequestHttp")
local SocketHttp     = require("jive.net.SocketHttp")
local Timer          = require("jive.ui.Timer")
local Popup          = require("jive.ui.Popup")
local Icon           = require("jive.ui.Icon")
local Label          = require("jive.ui.Label")
local log            = require("jive.utils.log").logger("applet.Audiobookshelf")

local jnt = jnt
local jiveMain = jiveMain
local appletManager = appletManager
local tostring, tonumber, pairs, ipairs, type, pcall = tostring, tonumber, pairs, ipairs, type, pcall
local math = require("math")
local os = require("os")

module(..., Framework.constants)
oo.class(_M, Applet)

local REQUEST_TIMEOUT_MS = 20000
local PROGRESS_INTERVAL_MS = 30000
local PAGE_SIZE = 50

local lastEvent
local _playTrack, _resumeLatest, _playItem, _syncProgress

-- Decoder names StreamPlayer's CODEC_DECODERS knows. An unknown name is
-- silently taken for mp3, which plays silence, so anything not listed here goes
-- through the server's HLS session instead of being handed over as-is.
local CODEC_BY_MIME = {
	["audio/mpeg"] = "mp3", ["audio/mp3"] = "mp3", ["audio/mpeg3"] = "mp3", ["audio/x-mpeg"] = "mp3",
	["audio/mp2"] = "mp3", ["audio/mpga"] = "mp3",
	["audio/flac"] = "flac", ["audio/x-flac"] = "flac",
	["audio/aac"] = "aac", ["audio/aacp"] = "aac",
	["audio/mp4"] = "aac_mp4", ["audio/x-m4a"] = "aac_mp4", ["audio/m4a"] = "aac_mp4", ["audio/m4b"] = "aac_mp4",
	["audio/wav"] = "pcm", ["audio/x-wav"] = "pcm", ["audio/wave"] = "pcm",
	["audio/aiff"] = "aiff", ["audio/x-aiff"] = "aiff",
	["audio/alac"] = "alac", ["audio/x-alac"] = "alac",
	["audio/ogg"] = "ogg", ["application/ogg"] = "ogg", ["audio/vorbis"] = "ogg",
	["audio/opus"] = "opus",
}
-- What the firmware's decoder table really has. FLAC only at 16-bit/48 kHz;
-- ALAC, the MP4 family, Opus and WMA are absent, so those are transcoded.
local NATIVE_CODECS = { mp3 = true, flac = true, aac = true, pcm = true, aiff = true, ogg = true }


local function _text(self, token)
	local value = self:string(token)
	if type(value) == "table" then return value.str or token end
	return value
end


local function _clock(seconds)
	seconds = math.floor(tonumber(seconds) or 0)
	if seconds < 0 then seconds = 0 end
	local hours = math.floor(seconds / 3600)
	local minutes = math.floor((seconds % 3600) / 60)
	if hours > 0 then
		return string.format("%d:%02d:%02d", hours, minutes, seconds % 60)
	end
	return string.format("%d:%02d", minutes, seconds % 60)
end


-- Query values are sent as-is by the server, so a umlaut in a search term or in
-- an author name has to survive the trip.
local function _urlEncode(value)
	return (string.gsub(tostring(value or ""), "([^%w%-_%.~])", function(char)
		return string.format("%%%02X", string.byte(char))
	end))
end


local function _configured(settings)
	return settings ~= nil and (settings.host or "") ~= "" and (settings.apiKey or "") ~= ""
end


local function _port(settings)
	return tonumber(settings.port) or 13378
end


local function _base(settings)
	local port = _port(settings)
	return "http://" .. (settings.host or "") .. (port ~= 80 and (":" .. port) or "")
end


-- StreamPlayer builds its own request and can send no headers: the API key
-- rides in the query, the way the Subsonic applet's token does.
local function _fileUrl(settings, itemId, ino)
	return _base(settings) .. "/api/items/" .. itemId .. "/file/" .. ino .. "?token=" .. _urlEncode(settings.apiKey or "")
end


local function _coverUrl(settings, itemId, width)
	return _base(settings) .. "/api/items/" .. itemId .. "/cover?width=" .. tostring(width or 300)
end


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
	if type(radio) ~= "table" then return nil end
	return radio.streamPlayer
end


-- Is the station the player is holding one of ours? Unlike audiobookshelfIsPlaying
-- this stays true after a stop, which is what the Play key needs to continue.
local function _ownsAudio()
	local player = _streamPlayer()
	local cur = type(player) == "table" and player.desiredStation or nil
	return type(cur) == "table" and cur.source == "audiobookshelf"
end


-- A station id is capped at 192 bytes by sbbase and only has to be stable while
-- the track plays, so it names the book and the track, never the stream URL.
local function _stationId(itemId, index)
	return "audiobookshelf:" .. tostring(itemId) .. ":" .. tostring(index or 0)
end


local function _codecOf(mime)
	local base = string.lower(string.match(mime or "", "^([^;]+)") or "")
	return CODEC_BY_MIME[base] or "mp3"
end


local function _isNative(mime)
	return NATIVE_CODECS[_codecOf(mime)] == true
end


--[[ Two metadata shapes

A library/list answer carries authorName and seriesName as strings; a single item
("/api/items/:id") carries authors[] and series[] as objects instead. Both are
read here so browsing, the resume cache and the Now Playing line agree.
--]]

local function _seriesOf(metadata)
	local series = metadata.seriesName
	if series ~= nil and series ~= "" then return series end
	local list = metadata.series
	if type(list) == "table" then
		local first = list[1]
		if type(first) == "table" then
			if type(first.series) == "table" and first.series.name then return first.series.name end
			if first.name then return first.name end
		end
	end
	return series or ""
end


local function _authorOf(metadata)
	local author = metadata.authorName
	if author ~= nil and author ~= "" then return author end
	local list = metadata.authors
	if type(list) == "table" then
		local first = list[1]
		if type(first) == "table" and first.name then return first.name end
	end
	return metadata.authorNameLF or ""
end


local function _itemMeta(item)
	local media = item.media or {}
	local metadata = media.metadata or {}
	return {
		id = item.id,
		title = metadata.title or item.relPath or "?",
		author = _authorOf(metadata),
		series = _seriesOf(metadata),
		duration = tonumber(media.duration) or 0,
		tracks = tonumber(media.numAudioFiles) or tonumber(media.numTracks) or 0,
	}
end


--[[ Talking to the server -------------------------------------------------

The UI thread never waits for the network: RequestHttp resolves and connects on
the network thread, and a timeout turns an unreachable server into a message
instead of a frozen-looking screen. RequestHttp only knows GET and POST, which
is why progress is written through /api/session/<id>/sync rather than a PATCH on
the progress record.
--]]

function _request(self, method, path, body, callback, silent)
	local settings = self:getSettings()
	if not _configured(settings) then
		-- A background request never gets to draw on the screen.
		if not silent then self:_message("ABS_NOT_CONFIGURED") end
		callback(nil, "not configured")
		return
	end

	local done, timer, popup, sock = false, nil, nil, nil
	local function finish(data, err)
		if done then return end
		done = true
		if timer then timer:stop() end
		if popup then popup:hide() end
		if sock then
			pcall(function() sock:free() end)
			sock = nil
		end
		callback(data, err)
	end

	if not silent then
		popup = Popup("waiting_popup")
		popup:setAllowScreensaver(false)
		popup:setAlwaysOnTop(true)
		popup:setAutoHide(false)
		popup:ignoreAllInputExcept({ "back", "go_home", "go_home_or_now_playing", "volume_up", "volume_down", "mute", "power" })
		popup:addWidget(Icon("icon_connecting"))
		popup:addWidget(Label("text", self:string("ABS_LOADING")))
		-- Back pressed: forget the request, ignore whatever arrives later.
		popup:addListener(EVENT_WINDOW_POP, function()
			if not done then
				done = true
				if timer then timer:stop() end
			end
		end)
		popup:show()
	end

	timer = Timer(REQUEST_TIMEOUT_MS, function()
		finish(nil, _text(self, "ABS_TIMEOUT"))
	end, true)
	timer:start()

	local url = _base(settings) .. path
	local payload = body and json.encode(body) or nil
	local request
	request = RequestHttp(function(response, err)
		local status = request:t_getResponseStatus()
		if err then
			log:warn("Audiobookshelf request failed: ", tostring(err), " ", path)
			finish(nil, tostring(err))
			return
		end
		if response == nil then return end
		if status and (status < 200 or status >= 300) then
			finish(nil, "HTTP " .. tostring(status))
			return
		end
		if response == "" then
			finish({}, nil)
			return
		end
		local ok, decoded = pcall(json.decode, response)
		if not ok or type(decoded) ~= "table" then
			-- /api/session/<id>/sync answers the bare text "OK"; a 2xx without a
			-- JSON body is a success, not a broken answer.
			finish({}, nil)
			return
		end
		finish(decoded, nil)
	end, method, url, {
		t_bodySource = payload and ltn12.source.string(payload) or nil,
		headers = {
			["Host"] = (settings.host or "") .. ":" .. tostring(_port(settings)),
			["Authorization"] = "Bearer " .. (settings.apiKey or ""),
			["Content-Type"] = "application/json",
			["Accept"] = "application/json",
			-- Content-Length is emitted by SocketHttp from the body; a second one
			-- here makes a strict parser drop the whole request, so the socket's
			-- own header generator is replaced instead of extended.
			["Connection"] = "close",
		},
	})
	-- One socket per request: the server closes the connection after every
	-- response ("Connection: close"), so a pooled socket would be handed out dead
	-- and each retry would fail identically. It is freed in finish().
	sock = SocketHttp(jnt, settings.host, _port(settings), "Audiobookshelf")
	sock.t_getSendHeaders = function()
		local headers = { ["User-Agent"] = "SqueezePlay Audiobookshelf" }
		if payload then headers["Content-Length"] = tostring(#payload) end
		return headers
	end
	local sent, problem = pcall(function() sock:fetch(request) end)
	if not sent then finish(nil, tostring(problem)) end
end


function _message(self, token, details)
	local title = _text(self, token)
	if details then
		if string.find(title, "%%%a") then title = string.format(title, tostring(details)) end
	end
	local window = Window("text_list", title)
	window:addWidget(Textarea("text", details and not string.find(_text(self, token), "%%") and details or ""))
	self:tieAndShowWindow(window)
	return window
end


local toastTimer
local function _toast(self, text)
	local window = Window("text_list", text)
	window:addWidget(Textarea("text", ""))
	self:tieAndShowWindow(window)
	if toastTimer then toastTimer:stop() end
	toastTimer = Timer(3000, function()
		window:hide()
		toastTimer = nil
	end, true)
	toastTimer:start()
end


local function _showMenu(self, title, entries, activate, binding)
	local window = Window("text_list", title)
	local menu = SimpleMenu("menu")
	menu:setComparator(SimpleMenu.itemComparatorWeightAlpha)
	if not entries or #entries == 0 then
		menu:addItem({ text = self:string("ABS_EMPTY"), weight = 1 })
	else
		for i, entry in ipairs(entries) do
			local selected = entry
			menu:addItem({
				text = entry.label or "?",
				weight = i,
				sound = "WINDOWSHOW",
				callback = function() activate(selected, i) end,
			})
		end
	end
	window:addWidget(menu)
	window._audiobookshelf = true
	-- What a held preset key stores while this screen is up: the highlighted row's
	-- own target when it carries one, otherwise the screen's.
	window._absMenu = menu
	window._absEntries = entries
	window._absBinding = binding
	if menu.setSelectedIndex and entries and #entries > 0 then
		menu:setSelectedIndex(1)
	end
	self:tieAndShowWindow(window)
	return window
end


--[[ Continue listening ---------------------------------------------------- ]]

function _recentProgress(self, callback)
	self:_request("GET", "/api/me", nil, function(me, err)
		if not me then callback(nil, err) return end
		local map = {}
		for _, entry in ipairs(me.mediaProgress or {}) do
			if entry.libraryItemId then map[entry.libraryItemId] = entry end
		end
		self.progressMap = map
		callback(map, nil)
	end, true)
end


-- Every book the server lists as in progress, in the server's own order (the
-- newest progress write first). The first entry is "the latest audiobook"; the
-- timestamps are not compared here because this jive's JSON decoder clamps large
-- integers to 32 bits and two different "lastUpdate" values then compare equal.
local function _progressItems(self, callback)
	self:_recentProgress(function(map, err)
		if not map then callback(nil, err) return end
		self:_request("GET", "/api/me/items-in-progress?limit=25", nil, function(root, err2)
			if not root then callback(nil, err2) return end
			local list = {}
			for _, item in ipairs(root.libraryItems or {}) do
				local progress = map[item.id]
				if progress and not progress.isFinished and not progress.hideFromContinueListening then
					list[#list + 1] = { item = item, progress = progress }
				end
			end
			local best = list[1]
			if best then
				local settings = self:getSettings()
				settings.resumeCache = {
					id = best.item.id,
					title = _itemMeta(best.item).title,
					time = tonumber(best.progress.currentTime) or 0,
					updated = os.time(),
				}
				self:storeSettings()
			end
			callback(list, nil)
		end, true)
	end)
end


local function _resumeTarget(self, callback)
	_progressItems(self, function(list, err)
		callback(list and list[1] or nil, err)
	end)
end


_resumeLatest = function(self)
	if self.wakingResume then return false end
	self.wakingResume = true
	_resumeTarget(self, function(best, err)
		self.wakingResume = false
		if not best then
			_toast(self, _text(self, "ABS_NOTHING_IN_PROGRESS"))
			return
		end
		_playItem(self, best.item, tonumber(best.progress.currentTime) or 0)
	end)
	return true
end


--[[ Playback -------------------------------------------------------------- ]]

local function _findTrackIndex(queue, seconds)
	if not queue or #queue == 0 then return 1 end
	local chosen = 1
	for i, track in ipairs(queue) do
		local start = tonumber(track.startOffset) or 0
		if seconds >= start - 0.5 then chosen = i end
	end
	return chosen
end


function _playTrack(self, index)
	local entry = self.queue and self.queue[index]
	if not entry then return false end
	local book = self.book or {}
	local player, radio = _streamPlayer(), _radio()
	if type(player) ~= "table" or type(radio) ~= "table" or type(radio._playStation) ~= "function" then
		self:_message("ABS_PLAYER_MISSING")
		return false
	end

	local total = #self.queue
	local label = entry.title or ""
	if total > 1 then
		local title = entry.title or ""
		if #title > 120 then title = string.sub(title, 1, 120) end
		label = string.format(_text(self, "ABS_TRACK"), tostring(index), tostring(total)) ..
			(title ~= "" and (" · " .. title) or "")
	end
	label = string.sub(label, 1, 200)

	-- A queued track may carry a resume offset; it is consumed here so that
	-- coming back to this track later starts it at its beginning.
	local rangeStart = entry.rangeStart
	local positionOffsetMs = entry.positionOffsetMs
	entry.rangeStart, entry.positionOffsetMs = nil, nil

	local station = {
		id = _stationId(book.id, index),
		stationuuid = _stationId(book.id, index),
		name = book.title or entry.title or "Audiobook",
		title = book.title or entry.title,
		source = "audiobookshelf",
		provider = "audiobookshelf",
		url = entry.url,
		codec = entry.hls and "mp3" or _codecOf(entry.mime),
		hls = entry.hls or nil,
		-- a finite file: no reconnect, stop at EOF
		episode = true,
		episodeTitle = book.title or entry.title,
		-- integer milliseconds: sbbase parses this with strtoull and rejects a
		-- fractional value with "400 invalid_track", which leaves the Now Playing
		-- record empty (Audiobookshelf durations are fractional seconds).
		duration_ms = math.floor((tonumber(entry.duration) or 0) * 1000),
		-- what the Now Playing screen shows, one line each
		trackFields = {
			title = book.title or entry.title or "",
			artist = book.author or "",
			album = label,
		},
		favicon = book.cover,
		-- where in the file this station starts (Standalone Radio asks the server
		-- for these bytes and counts the position from there)
		rangeStart = rangeStart,
		positionOffsetMs = positionOffsetMs,
	}

	self.queueIndex = index
	self.trackStart = tonumber(entry.startOffset) or 0
	self.currentSong = entry
	self.station = station
	self.paused = false
	self.queueGeneration = (self.queueGeneration or 0) + 1
	local generation = self.queueGeneration
	lastEvent = "starting"
	-- The watch is in place before the player starts, so a start that fails at
	-- once is still seen.
	self:_watchStation(player, station, entry, generation)
	log:warn("Audiobookshelf -> standalone player: ", tostring(book.title), " track ",
		tostring(index), "/", tostring(total), " codec=", tostring(station.codec),
		" hls=", tostring(station.hls))
	local started, problem = pcall(function() radio:_playStation(station) end)
	if not started then
		log:warn("Audiobookshelf: handing the station over failed: ", tostring(problem))
		if self.stationTimer then self.stationTimer:stop() self.stationTimer = nil end
		self.currentSong = nil
		return false
	end
	self:_startProgressTimer()
	return true
end


local function _advance(self, generation)
	if self.queueGeneration ~= generation then return end
	_syncProgress(self, true)
	local nextIndex = (self.queueIndex or 0) + 1
	if nextIndex > #(self.queue or {}) then
		log:warn("Audiobookshelf: end of ", tostring(self.book and self.book.title), " after ",
			tostring(self.queueIndex), " tracks")
		self.currentSong = nil
		self.paused = false
		lastEvent = "stopped"
		self:_stopProgressTimer()
		return
	end
	_playTrack(self, nextIndex)
end


-- Follow the handed-over station. Only an end in the last seconds of the file
-- (or, for a length the player does not know, the player having read the file
-- and the position standing still) advances the queue; a stop by hand does not.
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
			timer:stop()
			if self.stationTimer == timer then self.stationTimer = nil end
			return
		end
		local duration = tonumber(song.duration) or 0
		local position = (tonumber(cur.position_ms) or 0) / 1000
		if lastPosition and math.abs(position - lastPosition) < 0.5 then
			still = still + 1
		else
			still = 0
		end
		lastPosition = position
		--[[ The end of a track

		A track is handed over early (8 s before its end) so the next one starts
		without a gap, but only for a track long enough to have such a window: some
		books open with a one-second intro file, and "duration - 8" would then be
		true at position zero and the queue would race through itself. A file read
		to its end (episodeEOF) or a position at the very end is the other signal;
		the decoder reads ahead into the output buffer, so EOF alone arrives early.
		--]]
		local nearEnd
		if duration > 10 then
			nearEnd = position >= duration - 8
		elseif duration > 0 then
			nearEnd = position > 0 and (position >= duration - 0.2 or (player.episodeEOF == true and still >= 1))
		else
			nearEnd = player.episodeEOF == true and still >= 3
		end

		-- The player's own state decides, not playbackActive: that flag drops out
		-- for a tick while the decoder drains and refills.
		local state = player.state
		if state == "PLAYING" or (player.playbackActive and state ~= "PAUSED") then
			quiet = 0
			if not seen then
				seen = true
				lastEvent = "playing"
			end
			if nearEnd and not over then
				over = true
				timer:stop()
				if self.stationTimer == timer then self.stationTimer = nil end
				_advance(self, generation)
			end
			return
		end

		if state == "STOPPED" or state == "FAILED" then
			quiet = quiet + 1
		else
			quiet = 0
		end
		if quiet < 3 then return end
		timer:stop()
		if self.stationTimer == timer then self.stationTimer = nil end
		if seen then
			if nearEnd then
				_advance(self, generation)
			else
				-- a stop by hand: remember where it stopped, keep the queue
				lastEvent = "stopped"
				_syncProgress(self, true)
				self:_stopProgressTimer()
			end
			return
		end
		lastEvent = "stopped"
		self:_message("ABS_FAILED", "stream unavailable (nothing received)")
	end)
	self.stationTimer = timer
	timer:start()
end


--[[ Position and progress ------------------------------------------------- ]]

function _positionSeconds(self)
	local player = _streamPlayer()
	local cur = type(player) == "table" and player.desiredStation or nil
	local elapsed = 0
	if type(cur) == "table" and cur.source == "audiobookshelf" then
		elapsed = (tonumber(cur.position_ms) or 0) / 1000
	end
	return (self.trackStart or 0) + elapsed
end


function _syncProgress(self, force)
	local book = self.book
	if not book or not book.id or not self.sessionId then return end
	if self:getSettings().progress == false then return end
	local now = Framework:getTicks()
	if not force and self.lastProgressSync and (now - self.lastProgressSync) < PROGRESS_INTERVAL_MS - 1000 then
		return
	end
	local position = self:_positionSeconds()
	if position <= 0 then return end
	self.lastProgressSync = now
	self:_request("POST", "/api/session/" .. self.sessionId .. "/sync", {
		currentTime = position,
		duration = tonumber(book.duration) or 0,
		timeListened = 0,
	}, function(_, err)
		if err then log:warn("Audiobookshelf progress not stored: ", tostring(err)) end
	end, true)
end


function _startProgressTimer(self)
	if self.progressTimer then return end
	self.progressTimer = Timer(PROGRESS_INTERVAL_MS, function()
		if lastEvent == "playing" then _syncProgress(self, false) end
	end)
	self.progressTimer:start()
end


function _stopProgressTimer(self)
	if self.progressTimer then
		self.progressTimer:stop()
		self.progressTimer = nil
	end
end


--[[ Starting a book ------------------------------------------------------- ]]

local function _queueFromTracks(self, item, session)
	local settings = self:getSettings()
	local tracks, native = {}, true
	for _, track in ipairs(session.audioTracks or {}) do
		local mime = track.mimeType or ""
		if not _isNative(mime) then native = false end
		local ino = string.match(track.contentUrl or "", "/file/(%w+)$")
		tracks[#tracks + 1] = {
			index = track.index,
			title = track.title,
			startOffset = tonumber(track.startOffset) or 0,
			duration = tonumber(track.duration) or 0,
			mime = mime,
			ino = ino,
			url = ino and _fileUrl(settings, item.id, ino) or nil,
		}
	end
	return tracks, native
end


-- Can the player start a file at a byte offset? Standalone Radio advertises it
-- (StreamPlayer.SUPPORTS_RANGE); an older payload would ignore the range and
-- play the file from its beginning while this applet claimed a position.
local function _supportsRange(self)
	local player = _streamPlayer()
	return type(player) == "table" and (player.SUPPORTS_RANGE or player.supportsRange) == true
end


-- The server offers no seek, so "12 s into this track" becomes a byte offset:
-- Audiobookshelf serves /api/items/:id/file/:ino with Range support, and the
-- item detail carries each file's size.
local function _fileSizes(self, itemId, callback)
	self:_request("GET", "/api/items/" .. itemId, nil, function(item, err)
		if not item then callback(nil, err) return end
		local sizes = {}
		for _, file in ipairs((item.media or {}).audioFiles or {}) do
			local size = tonumber(file.size) or tonumber(file.metadata and file.metadata.size)
			if file.ino and size then sizes[tostring(file.ino)] = size end
		end
		callback(sizes, nil)
	end, true)
end


-- A book whose files this decoder cannot take (m4b/ALAC, Opus) is streamed as
-- the server's HLS session, which the server transcodes on the fly. That path
-- cannot resume: the playlist starts at the beginning of the book.
local function _playItemHls(self, item, session, meta)
	local settings = self:getSettings()
	local track = (session.audioTracks or {})[1]
	if not track or not track.contentUrl then
		self:_message("ABS_FAILED", "no stream")
		return false
	end
	self.book = {
		id = item.id, title = meta.title, author = meta.author,
		duration = meta.duration, cover = _coverUrl(settings, item.id, 300),
	}
	self.queue = { {
		index = 1, title = meta.title, startOffset = 0, duration = meta.duration,
		mime = "audio/mpeg", hls = true,
		url = _base(settings) .. track.contentUrl .. "?token=" .. _urlEncode(settings.apiKey or ""),
	} }
	log:warn("Audiobookshelf: ", tostring(meta.title), " is not a native format; using the HLS session")
	return _playTrack(self, 1)
end


local function _openBook(self, item, startAt)
	local settings = self:getSettings()
	local meta = _itemMeta(item)
	self:_request("POST", "/api/items/" .. item.id .. "/play", { forceDirectPlay = true }, function(session, err)
		if not session then
			self:_message("ABS_FAILED", err or "?")
			return
		end
		local tracks = session.audioTracks or {}
		if #tracks == 0 then
			self:_message("ABS_FAILED", "no tracks")
			return
		end
		self.sessionId = session.id
		local queue, native = _queueFromTracks(self, item, session)
		if not native or not queue[1].url then
			_playItemHls(self, item, session, meta)
			return
		end
		local index = _findTrackIndex(queue, tonumber(startAt) or 0)
		self.book = {
			id = item.id,
			title = meta.title,
			author = meta.author,
			duration = meta.duration > 0 and meta.duration or (tonumber(session.duration) or 0),
			cover = _coverUrl(settings, item.id, 300),
		}
		self.queue = queue
		self.lastProgressSync = nil
		local offset = (tonumber(startAt) or 0) - (tonumber(queue[index].startOffset) or 0)
		if offset > 5 and _supportsRange(self) then
			-- Resume inside the file: the player asks the server for the bytes
			-- from this offset and reports the position from here on.
			_fileSizes(self, item.id, function(sizes)
				local entry = queue[index]
				local size = sizes and entry.ino and sizes[tostring(entry.ino)]
				if size and entry.duration > 0 then
					entry.rangeStart = math.floor(size * offset / entry.duration)
					entry.positionOffsetMs = math.floor(offset * 1000)
					log:warn("Audiobookshelf: resume ", string.format("%.0f", offset), " s into track ",
						tostring(index), " = byte ", tostring(entry.rangeStart), " of ", tostring(size))
				else
					log:warn("Audiobookshelf: no file size for track ", tostring(index),
						"; starting it at 0 instead of ", string.format("%.0f", offset), " s in")
				end
				_playTrack(self, index)
			end)
			return
		end
		if offset > 5 then
			log:warn("Audiobookshelf: this player cannot seek; track ", tostring(index),
				" starts at 0 instead of ", string.format("%.0f", offset), " s into the file")
		end
		_playTrack(self, index)
	end)
end


_playItem = function(self, item, startAt)
	if not item or not item.id then return false end
	_openBook(self, item, startAt or 0)
	return true
end


--[[ Browsing -------------------------------------------------------------- ]]

local function _libraryId(self, callback)
	local settings = self:getSettings()
	if (settings.libraryId or "") ~= "" then
		callback(settings.libraryId)
		return
	end
	self:_request("GET", "/api/libraries", nil, function(root, err)
		if not root then callback(nil, err) return end
		local chosen
		for _, library in ipairs(root.libraries or {}) do
			if library.mediaType == "book" and not chosen then chosen = library end
		end
		chosen = chosen or (root.libraries or {})[1]
		if not chosen then callback(nil, "no library") return end
		callback(chosen.id)
	end)
end


local function _showItems(self, libraryId, sort, desc, page, title)
	local path = "/api/libraries/" .. libraryId .. "/items?limit=" .. PAGE_SIZE .. "&page=" .. tostring(page) ..
		"&sort=" .. _urlEncode(sort) .. "&desc=" .. (desc and "1" or "0") .. "&minified=1"
	self:_request("GET", path, nil, function(root, err)
		if not root then self:_message("ABS_ERROR", err) return end
		local entries = {}
		for _, item in ipairs(root.results or {}) do
			local meta = _itemMeta(item)
			local label = meta.title
			if meta.author ~= "" then label = label .. " — " .. meta.author end
			entries[#entries + 1] = {
				label = label, item = item,
				binding = { kind = "book", id = item.id, label = meta.title },
			}
		end
		local total = tonumber(root.total) or #entries
		if (page + 1) * PAGE_SIZE < total then
			entries[#entries + 1] = { label = _text(self, "ABS_MORE"), more = page + 1 }
		end
		_showMenu(self, title or _text(self, "ABS_BOOKS"), entries, function(entry)
			if entry.more then
				_showItems(self, libraryId, sort, desc, entry.more, title)
			else
				self:_showItem(entry.item)
			end
		end, { kind = "items", libraryId = libraryId, sort = sort, desc = desc,
			label = title or _text(self, "ABS_BOOKS") })
	end)
end


function _showItem(self, item)
	local meta = _itemMeta(item)
	local entries = { { label = _text(self, "ABS_FROM_START"), play = true } }
	local details = meta.title .. "\n" .. meta.author
	if meta.series ~= "" then details = details .. "\n" .. meta.series end
	if meta.duration > 0 then details = details .. "\n" .. _clock(meta.duration) end
	if meta.tracks > 0 then details = details .. " · " .. tostring(meta.tracks) .. " tracks" end

	local function present()
		local progress = self.progressMap and self.progressMap[item.id]
		local resumeEntry
		if progress and not progress.isFinished and (tonumber(progress.currentTime) or 0) > 5 then
			resumeEntry = {
				label = string.format(_text(self, "ABS_CONTINUE"), _clock(progress.currentTime)),
				resume = true,
			}
			table.insert(entries, 1, resumeEntry)
		end
		entries[#entries + 1] = { label = _text(self, "ABS_DETAILS"), details = details }
		_showMenu(self, meta.title, entries, function(entry)
			if entry.play then
				_playItem(self, item, 0)
			elseif entry.resume then
				_playItem(self, item, tonumber(progress.currentTime) or 0)
			else
				local window = Window("text_list", meta.title)
				window:addWidget(Textarea("text", entry.details))
				self:tieAndShowWindow(window)
			end
		end, { kind = "book", id = item.id, label = meta.title })
	end

	self:_recentProgress(function() present() end)
end


local function _showBooks(self, libraryId)
	_showMenu(self, _text(self, "ABS_BOOKS"), {
		-- "title" is silently ignored by the server; the fully qualified path sorts
		{ label = _text(self, "ABS_BOOKS"), sort = "media.metadata.title", desc = false,
			binding = { kind = "items", libraryId = libraryId, sort = "media.metadata.title",
				desc = false, label = _text(self, "ABS_BOOKS") } },
		{ label = _text(self, "ABS_RECENT"), sort = "addedAt", desc = true,
			binding = { kind = "items", libraryId = libraryId, sort = "addedAt",
				desc = true, label = _text(self, "ABS_RECENT") } },
	}, function(entry)
		_showItems(self, libraryId, entry.sort, entry.desc, 0, entry.label)
	end, { kind = "books", libraryId = libraryId, label = _text(self, "ABS_BOOKS") })
end


local function _seriesBooksMenu(self, libraryId, series)
	local items = {}
	for _, book in ipairs(series.books or {}) do
		local meta = _itemMeta(book)
		items[#items + 1] = { label = meta.title, item = book,
			binding = { kind = "book", id = book.id, label = meta.title } }
	end
	_showMenu(self, series.name or "?", items, function(choice)
		self:_showItem(choice.item)
	end, { kind = "seriesBooks", libraryId = libraryId, id = series.id, label = series.name })
end


local function _showSeries(self, libraryId)
	self:_request("GET", "/api/libraries/" .. libraryId .. "/series?limit=100&sort=" .. _urlEncode("name") .. "&desc=0", nil, function(root, err)
		if not root then self:_message("ABS_ERROR", err) return end
		local entries = {}
		for _, series in ipairs(root.results or {}) do
			entries[#entries + 1] = { label = series.name or "?", series = series,
				binding = { kind = "seriesBooks", libraryId = libraryId, id = series.id, label = series.name } }
		end
		_showMenu(self, _text(self, "ABS_SERIES"), entries, function(entry)
			_seriesBooksMenu(self, libraryId, entry.series)
		end, { kind = "series", libraryId = libraryId, label = _text(self, "ABS_SERIES") })
	end)
end


--[[ An author's books

Neither the item query's author filter nor a search by author name gives them on
this server (the search answers with the author entry and no books), but
/api/authors/<id>?include=items carries the library items.
--]]
local function _showAuthorBooks(self, authorId, name)
	self:_request("GET", "/api/authors/" .. authorId .. "?include=items", nil, function(author, err)
		if not author then self:_message("ABS_ERROR", err) return end
		local items, seen = {}, {}
		for _, item in ipairs(author.libraryItems or {}) do
			if item.id and not seen[item.id] then
				seen[item.id] = true
				local meta = _itemMeta(item)
				local label = meta.title
				if meta.series ~= "" then label = label .. " — " .. meta.series end
				items[#items + 1] = { label = label, item = item, sortKey = string.lower(meta.title),
					binding = { kind = "book", id = item.id, label = meta.title } }
			end
		end
		table.sort(items, function(a, b) return a.sortKey < b.sortKey end)
		_showMenu(self, name or author.name or "?", items, function(choice)
			self:_showItem(choice.item)
		end, { kind = "authorBooks", id = authorId, label = name or author.name })
	end)
end


local function _showAuthors(self, libraryId)
	self:_request("GET", "/api/libraries/" .. libraryId .. "/authors?limit=100&sort=" .. _urlEncode("name"), nil, function(root, err)
		if not root then self:_message("ABS_ERROR", err) return end
		local entries = {}
		for _, author in ipairs(root.authors or {}) do
			local label = author.name or "?"
			if tonumber(author.numBooks) then label = label .. " (" .. tostring(author.numBooks) .. ")" end
			entries[#entries + 1] = { label = label, author = author,
				binding = { kind = "authorBooks", id = author.id, label = author.name } }
		end
		_showMenu(self, _text(self, "ABS_AUTHORS"), entries, function(entry)
			_showAuthorBooks(self, entry.author.id, entry.author.name)
		end, { kind = "authors", libraryId = libraryId, label = _text(self, "ABS_AUTHORS") })
	end)
end


local function _showSearch(self, libraryId)
	local window = Window("text_list", _text(self, "ABS_SEARCH"))
	window:addWidget(Textinput("textinput", "", function(widget)
		local query = widget:getValue()
		widget:getWindow():hide()
		if not query or query == "" then return false end
		self:_request("GET", "/api/libraries/" .. libraryId .. "/search?q=" .. _urlEncode(query), nil, function(result, err)
			if not result then self:_message("ABS_ERROR", err) return end
			local entries = {}
			for _, hit in ipairs(result.book or {}) do
				local item = hit.libraryItem
				if item then
					local meta = _itemMeta(item)
					entries[#entries + 1] = {
						label = meta.title .. (meta.author ~= "" and (" — " .. meta.author) or ""),
						item = item, sortKey = string.lower(meta.title),
						binding = { kind = "book", id = item.id, label = meta.title },
					}
				end
			end
			table.sort(entries, function(a, b) return a.sortKey < b.sortKey end)
			_showMenu(self, query, entries, function(choice)
				self:_showItem(choice.item)
			end, { kind = "search", libraryId = libraryId, label = _text(self, "ABS_SEARCH") })
		end)
		return true
	end))
	self:tieAndShowWindow(window)
end


-- The books in progress, newest first: pick one to continue it. The preset key
-- still resumes the newest one without a screen.
function _showContinue(self)
	_progressItems(self, function(list, err)
		if err then self:_message("ABS_ERROR", err) return end
		if not list or #list == 0 then
			_toast(self, _text(self, "ABS_NOTHING_IN_PROGRESS"))
			return
		end
		local entries = {}
		for _, item in ipairs(list) do
			local meta = _itemMeta(item.item)
			local percent = math.floor((tonumber(item.progress.progress) or 0) * 100 + 0.5)
			entries[#entries + 1] = {
				label = meta.title .. (meta.author ~= "" and (" — " .. meta.author) or "") ..
					" · " .. tostring(percent) .. "% · " .. _clock(item.progress.currentTime),
				item = item.item,
				progress = item.progress,
				binding = { kind = "book", id = item.item.id, label = meta.title },
			}
		end
		_showMenu(self, _text(self, "ABS_RESUME"), entries, function(choice)
			_playItem(self, choice.item, tonumber(choice.progress.currentTime) or 0)
		end, { kind = "recent", label = _text(self, "ABS_RESUME") })
	end)
end


local function _showBrowse(self)
	_libraryId(self, function(libraryId, err)
		if not libraryId then self:_message("ABS_ERROR", err) return end
		local books = _text(self, "ABS_BOOKS")
		local series = _text(self, "ABS_SERIES")
		local authors = _text(self, "ABS_AUTHORS")
		local search = _text(self, "ABS_SEARCH")
		_showMenu(self, _text(self, "ABS_BROWSE"), {
			{ label = books, run = function() _showBooks(self, libraryId) end,
				binding = { kind = "books", libraryId = libraryId, label = books } },
			{ label = series, run = function() _showSeries(self, libraryId) end,
				binding = { kind = "series", libraryId = libraryId, label = series } },
			{ label = authors, run = function() _showAuthors(self, libraryId) end,
				binding = { kind = "authors", libraryId = libraryId, label = authors } },
			{ label = search, run = function() _showSearch(self, libraryId) end,
				binding = { kind = "search", libraryId = libraryId, label = search } },
		}, function(choice) choice.run() end, { kind = "browse", label = _text(self, "ABS_BROWSE") })
	end)
end


-- The screen that a held preset key would bind: the topmost Audiobookshelf one.
local function _bindableWindow()
	for _, window in ipairs(Framework.windowStack or {}) do
		if window._audiobookshelf then return window end
	end
end


-- What that screen means: the highlighted row's own target if it has one, else the
-- screen itself.
local function _bindingForWindow(window)
	if not window then return nil end
	local menu, entries = window._absMenu, window._absEntries
	if menu and entries and menu.getSelectedIndex then
		local index = menu:getSelectedIndex()
		local entry = index and entries[index]
		if entry and entry.binding then return entry.binding end
	end
	return window._absBinding
end


function _applyBinding(self, binding)
	local kind = binding and binding.kind
	if kind == "recent" then
		_showContinue(self)
	elseif kind == "root" then
		showMenu(self)
	elseif kind == "browse" then
		_showBrowse(self)
	elseif kind == "books" then
		_showBooks(self, binding.libraryId)
	elseif kind == "items" then
		_showItems(self, binding.libraryId, binding.sort, binding.desc, 0, binding.label)
	elseif kind == "series" then
		_showSeries(self, binding.libraryId)
	elseif kind == "seriesBooks" then
		self:_request("GET", "/api/libraries/" .. binding.libraryId .. "/series?limit=200&sort=" .. _urlEncode("name"), nil,
			function(root, err)
				if not root then self:_message("ABS_ERROR", err) return end
				for _, series in ipairs(root.results or {}) do
					if series.id == binding.id then
						_seriesBooksMenu(self, binding.libraryId, series)
						return
					end
				end
				_toast(self, _text(self, "ABS_EMPTY"))
			end)
	elseif kind == "authors" then
		_showAuthors(self, binding.libraryId)
	elseif kind == "authorBooks" then
		_showAuthorBooks(self, binding.id, binding.label)
	elseif kind == "search" then
		_showSearch(self, binding.libraryId)
	elseif kind == "book" then
		self:_request("GET", "/api/items/" .. tostring(binding.id), nil, function(item, err)
			if not item then self:_message("ABS_FAILED", err or "?") return end
			self:_showItem(item)
		end)
	else
		_toast(self, _text(self, "ABS_KEY_EMPTY"))
	end
end


function showMenu(self)
	local settings = self:getSettings()
	if not _configured(settings) then
		self:_message("ABS_NOT_CONFIGURED")
		self:settingsShow()
		return
	end
	local resumeLabel = _text(self, "ABS_RESUME")
	if settings.resumeCache and settings.resumeCache.title then
		resumeLabel = resumeLabel .. ": " .. settings.resumeCache.title
	end
	_showMenu(self, _text(self, "ABS"), {
		{ label = resumeLabel, resume = true, binding = { kind = "recent", label = _text(self, "ABS_RESUME") } },
		{ label = _text(self, "ABS_BROWSE"), browse = true, binding = { kind = "browse", label = _text(self, "ABS_BROWSE") } },
		{ label = _text(self, "ABS_SETTINGS"), settings = true },
	}, function(entry)
		if entry.resume then
			_showContinue(self)
		elseif entry.settings then
			self:settingsShow()
		else
			_showBrowse(self)
		end
	end, { kind = "root", label = _text(self, "ABS") })
end


--[[ Services and keys ----------------------------------------------------- ]]

function audiobookshelfIsPlaying(self)
	if lastEvent == "stopped" or not self.currentSong then return false end
	local player = _streamPlayer()
	if type(player) == "table" then
		local cur = player.desiredStation
		if type(cur) ~= "table" or cur.source ~= "audiobookshelf" then return false end
	end
	return true
end


-- Continue the book at the position the player currently holds; used by the Play
-- key after a stop. It goes through the normal open path, so a fresh play session
-- and a byte range are built exactly as for a resume from the server's position.
function _continueHere(self)
	local book = self.book
	if not book or not book.id then return false end
	local position = self:_positionSeconds()
	_playItem(self, {
		id = book.id,
		media = {
			duration = book.duration,
			metadata = { title = book.title, authorName = book.author },
		},
	}, position)
	return true
end


function audiobookshelfGetTrack(self)
	return self.currentSong
end


function audiobookshelfResume(self)
	return _resumeLatest(self)
end


function audiobookshelfPlayItem(self, itemId, startAt)
	if not itemId then return false end
	self:_request("GET", "/api/items/" .. itemId, nil, function(item, err)
		if not item then
			self:_message("ABS_FAILED", err or "?")
			return
		end
		_playItem(self, item, tonumber(startAt) or 0)
	end)
	return true
end


function nowPlaying(self)
	if appletManager:hasService("goNowPlaying") then
		local ok, result = pcall(function() return appletManager:callService("goNowPlaying") end)
		if ok then return result end
		log:warn("goNowPlaying failed: ", tostring(result))
	end
end


function audiobookshelfShowNowPlaying(self)
	return self:nowPlaying()
end


--[[ Settings -------------------------------------------------------------- ]]

--[[ Preset keys

A held key stores what is on the screen: the highlighted row's target when it has
one (a book, a series, an author), otherwise the screen itself (the recently
played list, a book list, the browse menu). A short press opens whatever that key
holds. While no Audiobookshelf screen is up and no book is playing, both fall
through to Standalone Radio, which stores and plays radio stations in the same
slots -- so a slot belongs either to the applet or to a station, never both.

Three applets answer these keys on this radio, in the order Framework asks them
(it sorts listeners by the magnitude of the priority):

  0.1  this applet, while a key is bound and an Audiobookshelf screen is up
  0.5  Subsonic's favourite lists (play_preset_N / set_preset_N at -0.5)
  100  Standalone Radio, which stores and plays radio stations

so a key this applet has bound wins over a Subsonic favourite list and over the
radio's station in that slot; with nothing bound, or no Audiobookshelf screen up
for a hold, it declines (EVENT_UNUSED) and the next handler runs as before.
--]]

local function _bindingLabel(self, binding)
	if not binding then return _text(self, "ABS_KEY_EMPTY") end
	if binding.label and binding.label ~= "" then return tostring(binding.label) end
	return tostring(binding.kind or "?")
end


local function _holdPreset(self, slot)
	-- Only what is on an Audiobookshelf screen is bound: with a book playing in the
	-- background another applet's screens may be up, and a hold there means
	-- something else to them.
	local binding = _bindingForWindow(_bindableWindow())
	if not binding then return EVENT_UNUSED end
	local settings = self:getSettings()
	settings.bindings = settings.bindings or {}
	settings.bindings[tostring(slot)] = {
		kind = binding.kind, id = binding.id, libraryId = binding.libraryId,
		sort = binding.sort, desc = binding.desc, label = binding.label,
	}
	self:storeSettings()
	log:warn("Audiobookshelf: hold on key ", tostring(slot), " bound ", tostring(binding.kind),
		" ", tostring(binding.label))
	_toast(self, string.format(_text(self, "ABS_KEY_SAVED"), tostring(slot), _bindingLabel(self, binding)))
	return EVENT_CONSUME
end


local function _pressPreset(self, slot)
	local settings = self:getSettings()
	local binding = settings.bindings and settings.bindings[tostring(slot)]
	if not binding then return EVENT_UNUSED end
	if not _configured(settings) then return EVENT_UNUSED end
	log:warn("Audiobookshelf: key ", tostring(slot), " -> ", tostring(binding.kind), " ",
		tostring(binding.label))
	_applyBinding(self, binding)
	return EVENT_CONSUME
end


local function _actionExists(name)
	local ok, index = pcall(function() return Framework:_getActionEventIndexByName(name) end)
	return ok and index ~= nil
end


-- Standalone Radio registers its preset actions in its own init, which can run
-- after this one, and an action that does not exist yet makes addActionListener
-- return nil; so the whole set is installed at once and retried until it lands.
function _installPresetKeys(self)
	if self.presetKeysInstalled then return true end
	for slot = 1, 6 do
		if not (_actionExists("play_preset_" .. slot) and _actionExists("set_preset_" .. slot)) then
			return false
		end
	end
	local handles = {}
	for slot = 1, 6 do
		local number = slot
		handles[#handles + 1] = {
			press = Framework:addActionListener("play_preset_" .. number, self, function(applet)
				return _pressPreset(applet, number)
			end, -0.1),
			hold = Framework:addActionListener("set_preset_" .. number, self, function(applet)
				return _holdPreset(applet, number)
			end, -0.1),
		}
	end
	self.presetKeyHandles = handles
	self.presetKeysInstalled = true
	log:warn("Audiobookshelf: preset keys 1-6 are watched")
	return true
end


local function _editSetting(self, key, token, current, numeric, settingsWindow)
	local window = Window("text_list", _text(self, token))
	window:addWidget(Textinput("textinput", tostring(current or ""), function(widget)
		local entered = widget:getValue()
		if numeric and not tonumber(entered) then return false end
		local settings = self:getSettings()
		settings[key] = numeric and tonumber(entered) or entered
		self:storeSettings()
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
		{ "host", "ABS_SERVER", settings.host, false },
		{ "port", "ABS_PORT", settings.port, true },
		{ "apiKey", "ABS_API_KEY", settings.apiKey, false },
		{ "libraryId", "ABS_LIBRARY", settings.libraryId, false },
	}
	local entries = {}
	for i, field in ipairs(fields) do
		local secret = field[1] == "apiKey"
		local shown = secret and ((field[3] or "") ~= "" and "••••••" or "") or tostring(field[3] or "")
		entries[i] = { label = _text(self, field[2]) .. ": " .. shown, field = field }
	end
	entries[#entries + 1] = {
		label = _text(self, "ABS_PROGRESS") .. ": " .. _text(self, settings.progress == false and "ABS_OFF" or "ABS_ON"),
		toggle = "progress",
	}
	-- the preset keys, and how they are set
	for slot = 1, 6 do
		local binding = (settings.bindings or {})[tostring(slot)]
		if binding then
			entries[#entries + 1] = {
				label = string.format(_text(self, "ABS_KEY_BOUND"), tostring(slot), _bindingLabel(self, binding)),
				clearKey = tostring(slot),
			}
		end
	end
	entries[#entries + 1] = { label = _text(self, "ABS_KEY_HINT"), hint = true }
	entries[#entries + 1] = { label = _text(self, "ABS_TEST"), test = true }
	local settingsWindow
	settingsWindow = _showMenu(self, self:string("ABS_SERVER_SETTINGS"), entries, function(entry)
		if entry.hint then
			return
		elseif entry.clearKey then
			local current = self:getSettings()
			if current.bindings then current.bindings[entry.clearKey] = nil end
			self:storeSettings()
			settingsWindow:hide()
			self:settingsShow()
		elseif entry.toggle then
			local current = self:getSettings()
			current[entry.toggle] = (current[entry.toggle] == false)
			self:storeSettings()
			settingsWindow:hide()
			self:settingsShow()
		elseif entry.test then
			self:_request("GET", "/api/libraries", nil, function(root, err)
				if not root then self:_message("ABS_ERROR", err) return end
				local names = {}
				for _, library in ipairs(root.libraries or {}) do
					names[#names + 1] = (library.name or "?") .. " (" .. tostring(library.mediaType or "?") .. ")"
				end
				local window = Window("text_list", _text(self, "ABS_SERVER_SETTINGS"))
				window:addWidget(Textarea("text", #names > 0 and table.concat(names, "\n") or _text(self, "ABS_EMPTY")))
				self:tieAndShowWindow(window)
			end)
		else
			local field = entry.field
			_editSetting(self, field[1], field[2], field[3], field[4], settingsWindow)
		end
	end)
end


-- Stay resident: the transport keys and the preset key listener have to outlive
-- the last Audiobookshelf window, or a running book loses its queue.
function free(self)
	return false
end


function init(self)
	self.queue = {}
	self.queueIndex = 0
	self.queueGeneration = 0
	lastEvent = "none"

	-- Hardware transport keys while an audiobook is playing; otherwise the stock
	-- handlers keep them.
	Framework:addActionListener("jump_fwd", self, function(applet)
		if not applet:audiobookshelfIsPlaying() then return EVENT_UNUSED end
		_advance(applet, applet.queueGeneration)
		return EVENT_CONSUME
	end, -0.5)
	Framework:addActionListener("jump_rew", self, function(applet)
		if not applet:audiobookshelfIsPlaying() then return EVENT_UNUSED end
		local previous = (applet.queueIndex or 1) - 1
		if previous < 1 then previous = 1 end
		_playTrack(applet, previous)
		return EVENT_CONSUME
	end, -0.5)

	-- Play while an audiobook owns the audio. The stock handler would call
	-- StreamPlayer:play(), which restarts the whole station when it is not paused
	-- (that replays the chapter from its offset), so it is taken here: resume when
	-- paused, show the screen while it runs, continue where it stopped otherwise.
	Framework:addActionListener("play", self, function(applet)
		if not _ownsAudio() then return EVENT_UNUSED end
		local player = _streamPlayer()
		if type(player) ~= "table" then return EVENT_UNUSED end
		if player.paused then
			player:play()
			return EVENT_CONSUME
		end
		if player.state == "PLAYING" or player.playbackActive then
			applet:nowPlaying()
			return EVENT_CONSUME
		end
		applet:_continueHere()
		return EVENT_CONSUME
	end, -0.5)

	-- Pause and stop are answered by Standalone Radio itself, which owns the
	-- station; the position is written back on the way out without taking the key.
	for _, actionName in ipairs({ "pause", "stop" }) do
		Framework:addActionListener(actionName, self, function(applet)
			if applet:audiobookshelfIsPlaying() then _syncProgress(applet, true) end
			return EVENT_UNUSED
		end, -0.5)
	end

	-- Preset keys (see the block before the settings section). A slot that the
	-- numeric setting of an earlier version named becomes a binding for the
	-- recently played list, so an existing setup keeps working.
	local settings = self:getSettings()
	settings.bindings = settings.bindings or {}
	local legacy = tonumber(settings.resumePreset) or 0
	if legacy >= 1 and legacy <= 6 and not settings.bindings[tostring(legacy)] then
		settings.bindings[tostring(legacy)] = { kind = "recent", label = _text(self, "ABS_RESUME") }
		self:storeSettings()
	end
	local attempts = 0
	local install
	install = function()
		if self:_installPresetKeys() then return end
		attempts = attempts + 1
		if attempts <= 20 then
			local timer = Timer(3000, install, true)
			timer:start()
		end
	end
	install()

	-- Keep the cached resume target warm, so the preset key needs no round trip.
	local refresh = Timer(300000, function()
		if not _configured(self:getSettings()) then return end
		if self:audiobookshelfIsPlaying() then return end
		_resumeTarget(self, function() end)
	end)
	refresh:start()
	self.refreshTimer = refresh
	local warm = Timer(30000, function()
		if not _configured(self:getSettings()) then return end
		_resumeTarget(self, function() end)
	end, true)
	warm:start()
end