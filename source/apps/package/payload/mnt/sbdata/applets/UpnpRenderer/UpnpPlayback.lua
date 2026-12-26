--[[ UpnpPlayback: the UPnP renderer's own playback on Standalone Radio.

The renderer is a source of its own here, the way Pandora, LiveOne or Bandcamp
are: it builds a station table from the track the controller handed over and
gives it to Standalone Radio (radio:_playStation), which owns the decoder, the
Now Playing record and the hardware keys. Nothing in here calls the Subsonic
applet.

A track is a URL the controller sent (already rewritten for the radio's TLS
proxy when it was https), its metadata from the DIDL, and a session number the
renderer assigns. start() hands it over, the watcher below follows the player
(state, position, natural end) and reports what the action handlers need.

The optional metadata gap fill calls appletManager:callService(
"subsonicLookupStream", url, callback) when some applet registered it; with no
such service the call returns nil and playback is unchanged. The same for
"subsonicStreamUrl", a synchronous URL fix-up that returns a replacement URL or
nil.
--]]

local setmetatable, tostring, tonumber, pcall, pairs, ipairs, type, os, math =
	setmetatable, tostring, tonumber, pcall, pairs, ipairs, type, os, math
local string = require("string")
local table = require("table")
local Timer = require("jive.ui.Timer")
local Player = require("jive.slim.Player")
local md5 = require("md5")

local log = require("jive.utils.log").logger("applet.UpnpRenderer")
local appletManager = appletManager

module(...)

local M = {}
M.__index = M

-- codec names StreamPlayer's CODEC_DECODERS knows; an unknown name silently
-- becomes mp3, so the station has to carry the right one
local CODEC_BY_SUFFIX = {
	mp3 = "mp3", flac = "flac", flc = "flac", ogg = "ogg", oga = "ogg",
	aac = "aac", aif = "aiff", aiff = "aiff", wav = "pcm", wave = "pcm",
}
local CODEC_BY_MIME = {
	["audio/mpeg"] = "mp3", ["audio/mp3"] = "mp3", ["audio/x-mpeg"] = "mp3", ["audio/mpeg3"] = "mp3",
	["audio/flac"] = "flac", ["audio/x-flac"] = "flac",
	["audio/ogg"] = "ogg", ["application/ogg"] = "ogg", ["audio/x-ogg"] = "ogg", ["audio/vorbis"] = "ogg",
	["audio/aac"] = "aac", ["audio/aacp"] = "aac+", ["audio/mp4"] = "aac", ["audio/x-m4a"] = "aac", ["audio/m4a"] = "aac",
	["audio/wav"] = "pcm", ["audio/x-wav"] = "pcm", ["audio/wave"] = "pcm", ["audio/vnd.wave"] = "pcm",
	["audio/aiff"] = "aiff", ["audio/x-aiff"] = "aiff",
}


local function hex(value)
	return (string.gsub(tostring(value or ""), ".", function(c)
		return string.format("%02x", string.byte(c))
	end))
end


-- a short, stable fingerprint of the URL: sbbase keeps a station id in 192
-- bytes and the stream URL (with its credentials) is both too long and too
-- revealing for that. The id only has to be stable while the track plays.
local function fingerprint(value)
	local digest = md5.new()
	digest:update(tostring(value or ""))
	local result = digest:digest()
	if type(result) == "string" and #result == 16 then result = hex(result) end
	return string.sub(tostring(result), 1, 12)
end


local function radio()
	local ok, instance = pcall(function() return appletManager:getAppletInstance("StandaloneRadio") end)
	if not instance then
		local loadedOk, loaded = pcall(function() return appletManager:loadApplet("StandaloneRadio") end)
		instance = loadedOk and loaded or nil
	end
	return instance
end


local function streamPlayer()
	local r = radio()
	if type(r) ~= "table" then return nil end
	return r.streamPlayer
end


-- the stock Playback object the knob and its mute state agree with
local function volumePlayback()
	local ok, lp = pcall(function() return Player:getLocalPlayer() or Player:getCurrentPlayer() end)
	local pb = ok and lp and lp.playback or nil
	if pb and type(pb:getVolume()) == "number" then return pb end
	return nil
end


local function codecOf(track)
	local mime = string.lower(string.match(tostring(track.mime or ""), "^([^;]+)") or "")
	if mime == "*" then mime = "" end
	if CODEC_BY_MIME[mime] then return CODEC_BY_MIME[mime] end
	local suffix = string.lower(tostring(track.suffix or ""))
	if suffix == "" then
		suffix = string.lower(string.match(string.match(tostring(track.url or ""), "^[^?#]*") or "", "%.(%w+)$") or "")
	end
	return CODEC_BY_SUFFIX[suffix] or "mp3"
end


function new(options)
	options = options or {}
	return setmetatable({
		log = options.log or log,
		onNext = options.onNext,        -- called at a natural end when a next track is queued
		hasNext = options.hasNext,      -- true when the renderer holds a next track
		onChange = options.onChange,    -- called when the transport state changes
		current = nil,                  -- the track the player is holding (playing, paused or starting)
		station = nil,                  -- the station table handed to Standalone Radio
		session = nil,                  -- the renderer session this track belongs to
		generation = 0,
		seen = false,                   -- PLAYING was seen for this track
		paused = false,
		over = false,
		lastEvent = "none",
		failure = nil,
		timer = nil,
	}, M)
end


function M:_changed()
	if type(self.onChange) == "function" then
		pcall(self.onChange)
	end
end


-- is there a track to hand over at a natural end?
function M:_queued()
	return type(self.onNext) == "function" and type(self.hasNext) == "function" and self.hasNext() == true
end


-- Is the station the player holds ours? StreamPlayer may hand a copy of the
-- station table (the redirect probe resolves a URL into a new table), so the
-- station id and source decide, never table identity.
local function isOurStation(cur, station)
	return type(cur) == "table" and type(station) == "table" and cur.id == station.id
		and cur.source == station.source
end


function M:_stopTimer()
	if self.timer then
		self.timer:stop()
		self.timer = nil
	end
end


function M:_station(track)
	local duration = tonumber(track.duration) or 0
	local id = "upnp:" .. fingerprint(track.url)
	return {
		id = id,
		stationuuid = "upnp-" .. fingerprint(track.url),
		name = track.title or "UPnP",
		title = track.title,
		source = "upnp",
		provider = "upnp",
		url = track.url,
		codec = codecOf(track),
		-- a finite stream: no reconnect, stop at its end
		episode = true,
		episodeTitle = track.title,
		duration_ms = math.floor(duration * 1000),
		trackFields = {
			title = track.title or "",
			artist = track.artist or "",
			album = track.album or "",
		},
		favicon = track.artworkUrl,
	}
end


-- ------------------------------------------------------------------ queries

function M:track()
	return self.current
end


-- true from the handoff until a stop or the natural end (includes starting,
-- playing and paused), matching what the action handlers gate on
function M:active()
	return self.current ~= nil and self.lastEvent ~= "stopped"
end


function M:isStarting()
	if self.current == nil or self.seen or self.paused then return false end
	return self.lastEvent ~= "stopped"
end


function M:isPaused()
	if self.paused then return true end
	local player = streamPlayer()
	return type(player) == "table" and isOurStation(player.desiredStation, self.station) and player.paused == true
end


function M:elapsed()
	local player = streamPlayer()
	local cur = type(player) == "table" and player.desiredStation or nil
	if isOurStation(cur, self.station) then
		return math.floor((tonumber(cur.position_ms) or 0) / 1000)
	end
	return 0
end


function M:volume()
	local pb = volumePlayback()
	if pb then return math.abs(pb:getVolume()) end
	return 0
end


function M:muted()
	local pb = volumePlayback()
	return pb ~= nil and pb:getVolume() < 0
end


function M:setVolume(value)
	value = math.max(0, math.min(100, math.floor(tonumber(value) or 0)))
	local pb = volumePlayback()
	if pb then
		pb:setVolume(value)
		return true
	end
	return false
end


function M:setMute(mute)
	local pb = volumePlayback()
	if not pb then return false end
	mute = mute and true or false
	local volume = pb:getVolume()
	local isMuted = volume < 0
	if isMuted ~= mute then pb:setVolume(-volume) end
	return true
end


-- ------------------------------------------------------------------ stream helpers

-- A synchronous URL fix-up offered by another applet (the Subsonic applet
-- knows when /rest/stream needs format= to be decodable). Called only when
-- a service is registered; no service means the URL is played as it came.
function M:_fixUrl(track)
	local ok, value = pcall(function()
		return appletManager:callService("subsonicStreamUrl", track.url, track.mime)
	end)
	if ok and type(value) == "string" and value ~= "" then
		track.url = value
		if string.find(string.lower(value), "format=mp3", 1, true) and (not track.mime or track.mime == "" or track.mime == "*") then
			track.mime = "audio/mpeg"
		end
	end
end


-- A controller rarely sends a length or a picture; when another applet can
-- look them up for this URL it does so in the background and hands them back.
function M:_enrich(track)
	if (tonumber(track.duration) or 0) > 0 and track.artworkUrl then return end
	local ok, taken = pcall(function()
		return appletManager:callService("subsonicLookupStream", track.url, function(meta)
			self:_enriched(track, meta)
		end)
	end)
	if not ok or not taken then return end
end


function M:_enriched(track, meta)
	if type(meta) ~= "table" or self.current ~= track or not self.station then return end
	if (tonumber(track.duration) or 0) <= 0 and (tonumber(meta.duration) or 0) > 0 then
		track.duration = tonumber(meta.duration)
		self.station.duration_ms = math.floor(track.duration * 1000)
	end
	if not track.artworkUrl and type(meta.artworkUrl) == "string" and meta.artworkUrl ~= "" then
		track.artworkUrl = meta.artworkUrl
		self.station.favicon = track.artworkUrl
		local r = radio()
		local player = type(r) == "table" and r.streamPlayer or nil
		if type(r) == "table" and r.baseNowPlaying and type(player) == "table" and player.desiredStation == self.station then
			pcall(function()
				r.baseNowPlaying:updateTrackArtwork(track.artworkUrl, self.station, player.stationGeneration, nil)
			end)
		end
	end
	self.log:warn("UpnpPlayback: looked up ", tostring(track.title), " duration ",
		tostring(track.duration), " s, cover art ", tostring(track.artworkUrl and "found" or "none"))
end


-- ------------------------------------------------------------------ transport

-- hand the track to Standalone Radio; true when the player took it
function M:start(track)
	if type(track) ~= "table" or type(track.url) ~= "string" or track.url == "" then return false end
	local r = radio()
	local player = type(r) == "table" and r.streamPlayer or nil
	if type(r) ~= "table" or type(player) ~= "table" or type(r._playStation) ~= "function" then
		self.failure = { reason = "the standalone player is not running", time = os.time() }
		self.lastEvent = "stopped"
		return false
	end
	self:_fixUrl(track)
	self.generation = self.generation + 1
	local generation = self.generation
	self.current = track
	self.station = self:_station(track)
	self.session = track.session
	self.seen, self.over, self.paused, self.quiet = false, false, false, 0
	self.lastEvent = "starting"
	self.failure = nil
	self:_watch(player, self.station, track, generation)
	local started, problem = pcall(function() r:_playStation(self.station) end)
	if not started then
		self:_stopTimer()
		self.current, self.station = nil, nil
		self.lastEvent = "stopped"
		self.failure = { reason = "station handoff failed: " .. tostring(problem), time = os.time() }
		self.log:warn("UpnpPlayback: handing the station over failed: ", tostring(problem))
		self:_changed()
		return false
	end
	self.log:warn("UpnpPlayback -> standalone player: ", tostring(self.station.title),
		" codec=", tostring(self.station.codec), " session=", tostring(self.session))
	self:_enrich(track)
	self:_changed()
	return true
end


-- follow the handed-over station: PLAYING seen, pause, natural end, a failed
-- start and a stop by another source all show up here
function M:_watch(player, station, track, generation)
	self:_stopTimer()
	local lastPosition, still = nil, 0
	local timer
	timer = Timer(1000, function()
		if self.timer ~= timer or self.generation ~= generation then
			timer:stop()
			if self.timer == timer then self.timer = nil end
			return
		end
		local cur = player.desiredStation
		if not isOurStation(cur, station) then
			-- another station was started: ours is no longer playing
			timer:stop()
			if self.timer == timer then self.timer = nil end
			if self.current == track then
				self.current, self.station = nil, nil
				self.paused, self.over = false, true
				self.lastEvent = "stopped"
				self:_changed()
			end
			return
		end
		local duration = tonumber(track.duration) or 0
		local position = (tonumber(cur.position_ms) or 0) / 1000
		if lastPosition and math.abs(position - lastPosition) < 0.5 then
			still = still + 1
		else
			still = 0
		end
		lastPosition = position
		-- the end of the file: a known length at its end, or the file read to
		-- its end with the position standing still (the decoder reads ahead
		-- into the output buffer, so EOF alone arrives early)
		local nearEnd
		if duration > 0 then
			nearEnd = position > 0 and position >= duration - 1
		else
			nearEnd = player.episodeEOF == true and still >= 2
		end
		local state = player.state
		if state == "PLAYING" or (player.playbackActive and state ~= "PAUSED") then
			self.quiet = 0
			if self.paused then
				self.paused = false
				self:_changed()
			end
			if not self.seen then
				self.seen = true
				self.lastEvent = "playing"
				self:_changed()
			end
			-- with a next track queued, hand it over just before the end so the
			-- listener does not hear the gap; without one, let the player play
			-- the last second and react to the stop it reports
			if nearEnd and not self.over and self:_queued() then
				self.over = true
				self:_finish(generation, true)
			end
			return
		end
		if state == "PAUSED" then
			if not self.paused then
				self.paused = true
				self.lastEvent = "paused"
				self:_changed()
			end
			return
		end
		if state == "STOPPED" or state == "FAILED" then
			self.quiet = (self.quiet or 0) + 1
		else
			self.quiet = 0
		end
		if (self.quiet or 0) < 2 then return end
		timer:stop()
		if self.timer == timer then self.timer = nil end
		if self.seen then
			if nearEnd then
				self:_finish(generation, true)
			else
				self.current, self.station = nil, nil
				self.paused, self.over = false, true
				self.lastEvent = "stopped"
				if state == "FAILED" then
					self.failure = { reason = "stream failed", time = os.time() }
				end
				self:_changed()
			end
			return
		end
		-- never started: the stream itself failed
		self.current, self.station = nil, nil
		self.paused, self.over = false, true
		self.lastEvent = "stopped"
		self.failure = { reason = "stream unavailable (nothing received)", time = os.time() }
		self.log:warn("UpnpPlayback: stream unavailable (nothing received)")
		self:_changed()
	end)
	self.timer = timer
	timer:start()
end


-- a natural end: hand over the next track when the renderer has one, else stop
function M:_finish(generation, naturalEnd)
	if self.generation ~= generation then return end
	self:_stopTimer()
	self.current, self.station = nil, nil
	self.paused = false
	self.lastEvent = "stopped"
	local advance = naturalEnd and self:_queued()
	self.over = true
	self:_changed()
	if advance then
		pcall(self.onNext)
	end
end


function M:stop(session)
	if session ~= nil and self.session ~= session then return false end
	local player = streamPlayer()
	local owns = self.current ~= nil or
		(self.station ~= nil and type(player) == "table" and isOurStation(player.desiredStation, self.station))
	if not owns then return false end
	self.generation = self.generation + 1
	self:_stopTimer()
	if type(player) == "table" then
		pcall(function() player:stop() end)
	end
	self.current, self.station = nil, nil
	self.seen, self.over, self.paused = false, true, false
	self.lastEvent = "stopped"
	self:_changed()
	return true
end


function M:pause()
	local player = streamPlayer()
	if type(player) ~= "table" or self.current == nil then return false end
	if not isOurStation(player.desiredStation, self.station) or player.paused then
		return player.paused == true
	end
	local ok = pcall(function() player:pause() end)
	if ok then
		self.paused = true
		self.lastEvent = "paused"
		self:_changed()
	end
	return ok
end


function M:resume()
	local player = streamPlayer()
	if type(player) ~= "table" or self.current == nil then return false end
	if not isOurStation(player.desiredStation, self.station) then return false end
	if player.paused then
		local ok = pcall(function() player:play() end)
		if ok then
			self.paused = false
			self.lastEvent = self.seen and "playing" or "starting"
			self:_changed()
		end
		return ok
	end
	return true
end


-- the renderer's Next: move on to the track the controller announced
function M:next()
	if not self:active() then return false end
	self:_finish(self.generation, true)
	return true
end


-- the renderer's Previous: restart the current track from its beginning
function M:restart()
	local player = streamPlayer()
	if type(player) ~= "table" or self.current == nil or not self.station then return false end
	local track, station = self.current, self.station
	if not isOurStation(player.desiredStation, station) then return false end
	self.generation = self.generation + 1
	local generation = self.generation
	self.seen, self.over, self.paused, self.quiet = false, false, false, 0
	self.failure = nil
	self.lastEvent = "starting"
	self:_watch(player, station, track, generation)
	local current = player.desiredStation
	local target = isOurStation(current, station) and current or station
	local ok = pcall(function() player:start(target) end)
	if not ok then
		self:_stopTimer()
		self.current, self.station = nil, nil
		self.lastEvent = "stopped"
		return false
	end
	self.log:warn("UpnpPlayback: restarted ", tostring(station.title))
	self:_changed()
	return true
end
