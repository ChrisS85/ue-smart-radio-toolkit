-- SoundPlay.lua - what other people's apps play: the actions play, pause, resume, stop and presets of appSound (Sound.lua)
-- An app's sound is a guest of the player and never becomes the user's station. When it is over, or the wake alarm
-- starts, the user's own station is the current one again. The player tells this file what happens and never asks it
-- before it plays anything else: nothing here can hold back a station or the alarm.
local io, math, pairs, pcall, string, tonumber, tostring, type = io, math, pairs, pcall, string, tonumber, tostring, type
local appletManager = appletManager
local jiveMain = jiveMain

local decode = require("squeezeplay.decode")
local Framework = require("jive.ui.Framework")
local Player = require("jive.slim.Player")
local Timer = require("jive.ui.Timer")
local Stations = require("applets.StandaloneRadio.Stations")
local UrlTransport = require("applets.StandaloneRadio.UrlTransport")
local log = require("jive.utils.log").logger("StandaloneRadio")

module(...)

-- milliseconds
local LIMIT = 30000		-- without sound: failed
local BREAK = 300000	-- a stream that was heard is tried again for so long
local GAP = 3000		-- a silence that is told as "waiting"
local ALARM = 10000		-- by then the window of the alarm is open
local NEXT = 10000		-- a title that begins by then follows the last one
local FILE_MAX = 3000000	-- bytes: the firmware's stream buffer
local APPLETS = "/usr/share/jive/applets/"
local PRESETS = 6

-- the decoder for a type or an ending; without one the server's answer decides ("auto")
local CODECS = {
	mp3 = "mp3", ["audio/mpeg"] = "mp3", ["audio/mp3"] = "mp3",
	aac = "aac", ["audio/aac"] = "aac", ["audio/aacp"] = "aac",
	m4a = "aac_mp4", mp4 = "aac_mp4", ["audio/mp4"] = "aac_mp4", ["audio/x-m4a"] = "aac_mp4", ["audio/m4a"] = "aac_mp4",
}

-- What an app plays: app, onState, url, key (the station's appPlay), isStream, told (the last state), heard,
-- since (the last sound), lost and lastLost (the first and the last break of the connection)
local guest
local before	-- the user's own station while there is a guest: desired, last
local lastEnd	-- the last sound that played to its end: app, at
local gaveWay	-- when a guest was over last
local count = 0
local watch
local tell	-- of Sound.lua


local function applet()
	return appletManager:getAppletInstance("StandaloneRadio")
end

local function text(value)
	return (type(value) == "string" or type(value) == "number") and tostring(value) or nil
end

local function holds(station)
	return guest ~= nil and type(station) == "table" and station.appPlay == guest.key
end

local function say(state)
	if guest.told ~= state then
		guest.told = state
		tell(guest, state)
	end
end


-- The guest is over: the decoder is let go if it still has it, and the user's station is the current one again.
-- Without a state the app is told nothing.
local function finish(state)
	local over, now = guest, Framework:getTicks()
	if not over then return end
	guest, gaveWay = nil, now
	lastEnd = state == "ended" and { app = over.app, at = now } or nil
	watch:stop()
	local player = applet().streamPlayer
	if player.desiredStation and player.desiredStation.appPlay then
		-- after a failure always: the station of before can still sound (StreamPlayer.lua, _begin)
		if player.ownsPlayback or state == "failed" then player:stop() end
		player.desiredStation = before.desired
	end
	if player.lastStation and player.lastStation.appPlay then player.lastStation = before.last end
	if state == "failed" then
		log:warn("appSound: ", over.app, ": failed: ", UrlTransport.redact(over.url),
			" (no connection, not MP3 or AAC, or an M4A with its index at the end)")
	end
	if state then tell(over, state) end
end


-- once a second while there is a guest: is sound heard?
local function look()
	local player, now = applet().streamPlayer, Framework:getTicks()
	if jiveMain:getSoftPowerState() == "off" then return finish("stopped") end
	local isCurrent = holds(player.desiredStation)
	local source = player.hookedPlayback and player.hookedPlayback:getSource()
	if isCurrent and (source == "capture" or source == "file") then return finish("replaced") end	-- Line In, the alarm's own sound
	-- 1: the output runs and is not empty, as the wake alarm looks at it (AlarmSnoozeApplet.lua, _pollDecodeState)
	local status = decode:status()
	local isHeard = isCurrent and player.ownsPlayback and not player.pendingStation
		and type(status) == "table" and status.audioState == 1
	if guest.told == "paused" then
		if isHeard then decode:pauseAudio(0) end	-- a pause in the first moment of a file does not reach the output
	elseif isHeard then
		guest.since, guest.heard = now, true
		if guest.lost and now - guest.lastLost > LIMIT then guest.lost = nil end
		say("playing")
	elseif isCurrent and player.state == "FAILED"	-- the player has given up
		or now - guest.since >= (guest.heard and guest.isStream and BREAK or LIMIT) then
		finish("failed")
	elseif guest.told == "playing" and now - guest.since >= GAP then
		say("waiting")
	end
end

watch = Timer(1000, function() if guest then look() end end)


-- told by the player at every change (StandaloneRadioApplet.lua, onState); `why` is StreamPlayer.lua's stopReason
function playerState(station, state, why)
	if not guest then return end
	if not holds(station) then
		if state == "RESOLVING" then finish("replaced") end	-- another station was chosen
		return
	end
	local now = Framework:getTicks()
	if state == "FAILED" then
		-- a stream that was heard is tried again, also when its name cannot be looked up; `look` sees when it is not
		if not (guest.heard and guest.isStream) then finish("failed") end
	elseif state == "PAUSED" or why == "paused" then
		say("paused")
	elseif why == "ended" then
		say("playing")	-- a sound shorter than a second
		finish("ended")
	elseif state == "STOPPED" then
		finish("stopped")
	elseif state == "CONNECTION_LOST" then
		if not guest.heard or guest.lost and now - guest.lost > BREAK then return finish("failed") end
		guest.lost, guest.lastLost = guest.lost or now, now
	elseif guest.told == "paused" then	-- it goes on
		guest.told, guest.since = nil, now
	end
end


-- asked before the player starts what an app plays (StandaloneRadioApplet.lua, _playStation): it can be over by now, or
-- another library was chosen while its playlist was read. An app never changes the library.
function mayStart(station)
	if holds(station) and applet():onOtherLibrary(Player:getLocalPlayer()) then finish("stopped") end
	return holds(station)
end


-- the wake alarm starts (StandaloneRadioApplet.lua, alarmStarts)
function giveWay()
	finish("replaced")
	return gaveWay ~= nil and Framework:getTicks() - gaveWay < ALARM
end

-- the reason why nothing may play now
local function refused()
	local alarm, started, player = appletManager:getAppletInstance("AlarmSnooze"), applet().alarmStarted, Player:getLocalPlayer()
	-- The alarm can sound without its window: a second one while the first is snoozed, or one that goes on after a
	-- restart. Then the state from the server tells it.
	if alarm and alarm.alarmInProgress and alarm.alarmWindow or started and Framework:getTicks() - started < ALARM
		or player and player:getAlarmState() == "active" then
		return "alarm"
	end
	if applet():onOtherLibrary(player) then return "other library" end
	return jiveMain:getSoftPowerState() == "off" and "off" or nil
end


-- without a title, or when the next title follows the last one, the screen Now Playing is not called up
local function staysHidden(call)
	local isNext = lastEnd and lastEnd.app == call.app and Framework:getTicks() - lastEnd.at < NEXT
	return (not text(call.title) or isNext) and true or nil
end


-- What is on a preset button of the user, as a station of the app: a copy, so that the preset itself has no mark. Nil: the
-- button is empty.
local function presetFor(call)
	local radio = applet()
	radio:_ensureComponents()
	local preset = radio.presetStore:getPreset(tonumber(call.preset))
	if not preset then return nil end
	local station = {}
	for key, value in pairs(preset) do station[key] = value end
	station.appPlay, station.followOn = count + 1, staysHidden(call)
	return station
end


-- the station for a call, or nil and what is wrong with it
local function stationFor(call)
	local file, stream = text(call.file), text(call.stream)
	if not file == not stream then return nil, "one of file, stream and preset is needed" end
	local url, path = file or stream, nil
	if file and not string.match(file, "^%a+://") then
		path = APPLETS .. call.app .. "/" .. file
		if string.find(path, "..", 1, true) then return nil, "not in the folder of the app: " .. file end
		local handle = io.open(path, "rb")
		local size = handle and handle:seek("end")
		if handle then handle:close() end
		if not size then return nil, "no file " .. path end
		if size > FILE_MAX then return nil, "more than 3 MB: " .. path end
		url = "http://127.0.0.1:9/" .. string.gsub(file, "[^%w._/-]", "_")
	end
	if string.match(url, "^%a+://[^/?#]+$") then url = url .. "/" end

	local kind = string.match(text(call.type) or "", "^%s*([^;%s]+)")
	local ending = string.match(string.match(url, "^[^?#]*"), "%.(%w+)$")
	local codec = CODECS[string.lower(kind or ending or "")]
	if kind and not codec then return nil, "not MP3 or AAC: " .. kind end
	if path and not codec then return nil, "not an MP3 or M4A file: " .. path end

	local title, length = text(call.title), tonumber(call.length)
	local station = {
		id = "app:" .. call.app, stationuuid = call.app .. "-" .. (count + 1),
		name = title or call.app, url = url, codec = codec or "auto", source = "app",
		favicon = text(call.picture), followOn = staysHidden(call),
		appPlay = count + 1, appFile = path,	-- the player's copies of the station keep them
	}
	if file then
		station.episode, station.episodeTitle = true, station.name
		station.duration_ms = length and length > 0 and math.floor(length * 1000) or nil
		station.trackFields = { title = station.name, artist = text(call.artist) or "", album = text(call.album) or "" }
	end
	if not string.match(url, "^http://") or not Stations.normalize(station) then return nil, "no http address: " .. url end
	return station
end


ACTIONS = {}

function ACTIONS.play(call, tellState)
	tell = tellState
	local why = refused()
	if why then return false, why end
	local station, problem
	if call.preset == nil then
		station, problem = stationFor(call)
	elseif call.file or call.stream then
		problem = "one of file, stream and preset is needed"
	else
		station = presetFor(call)
		if not station then return false, "no preset" end
	end
	if not station then
		log:warn("appSound: ", call.app, ": play: ", problem)
		return false, "bad request"
	end

	local radio = applet()
	radio:_ensureComponents()
	radio.appSoundPlay = _M
	if guest then finish(guest.app ~= call.app and "replaced" or nil) end
	local player = radio.streamPlayer
	before = { desired = player.desiredStation, last = player.lastStation }
	count = station.appPlay
	guest = { app = call.app, onState = call.onState, url = station.appFile or station.url, key = count,
		isStream = not station.episode, since = Framework:getTicks() }
	watch:start()
	local ok, err = pcall(function() radio:_playStation(station) end)
	if not ok then
		log:warn("appSound: ", call.app, ": play: ", tostring(err))
		if guest then guest.onState = nil end	-- the answer tells it
		finish("failed")
		return false, "error"
	end
	return true
end

function ACTIONS.pause(call)
	if not guest or guest.app ~= call.app or guest.told ~= "playing" then return false, "not playing" end
	applet().streamPlayer:pause()
	return true
end

function ACTIONS.resume(call)
	if not guest or guest.app ~= call.app or guest.told ~= "paused" then return false, "not playing" end
	local why = refused()
	if why then return false, why end
	applet().streamPlayer:play()
	return true
end

-- the names of the user's presets by the number of the button; an empty button is left out
function ACTIONS.presets()
	local radio, names = applet(), {}
	radio:_ensureComponents()
	for i = 1, PRESETS do
		local preset = radio.presetStore:getPreset(i)
		if preset then names[i] = string.gsub(Stations.displayName(preset, radio), "%s+", " ") .. "" end
	end
	return names
end

-- ends what this app plays, and nothing else
function ACTIONS.stop(call)
	if guest and guest.app == call.app then finish("stopped") end
	return true
end
