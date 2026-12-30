-- Sound.lua - the one function for sound that other people's apps call: the service appSound (StandaloneRadioMeta.lua)
-- It can grow, not change: apps on radios rely on its actions, fields, states and reasons. The tone is here, the rest in
-- SoundPlay.lua.
local error, math, next, pairs, pcall, tonumber, tostring, type = error, math, next, pairs, pcall, tonumber, tostring, type
local appletManager = appletManager

local Framework = require("jive.ui.Framework")
local Player = require("jive.slim.Player")
local Sample = require("squeezeplay.sample")
local Timer = require("jive.ui.Timer")
local log = require("jive.utils.log").logger("StandaloneRadio")
local canPlay, Play = pcall(require, "applets.StandaloneRadio.SoundPlay")	-- the tone works without it

local ui = jive.ui
local EVENT_CONSUME, EVENT_UNUSED = ui.EVENT_CONSUME, ui.EVENT_UNUSED
local INPUT = ui.EVENT_KEY_ALL + ui.EVENT_IR_ALL + ui.EVENT_SCROLL + ui.ACTION
local KEY = { [ui.EVENT_KEY_DOWN] = true, [ui.EVENT_KEY_UP] = true, [ui.EVENT_KEY_PRESS] = true, [ui.EVENT_KEY_HOLD] = true }
local IR = { [ui.EVENT_IR_DOWN] = true, [ui.EVENT_IR_UP] = true, [ui.EVENT_IR_PRESS] = true, [ui.EVENT_IR_HOLD] = true,
	[ui.EVENT_IR_REPEAT] = true }
-- the parts of a press on a button of the radio or of a remote control
local DOWN = { [ui.EVENT_KEY_DOWN] = true, [ui.EVENT_IR_DOWN] = true }
local HELD = { [ui.EVENT_KEY_HOLD] = true, [ui.EVENT_IR_HOLD] = true, [ui.EVENT_IR_REPEAT] = true }
local UP = { [ui.EVENT_KEY_UP] = true, [ui.EVENT_IR_UP] = true }

module(...)

local BELL = "applets/StandaloneRadio/tone.wav"	-- shorter than STROKE
local STROKE = 1000
local BELL_VOLUME = 30		-- at least this loud on the radio's scale: as the firmware's own alarm
local ATTENUATION = Sample.MAXVOLUME / 25	-- the firmware's, for the sounds of its interface (SqueezeboxBabyMeta.lua)
local SECONDS, SECONDS_MAX = 60, 300
local TURNING = 1000		-- ms: so long a knob that is being turned does not stop a tone that began meanwhile

local tone		-- the tone that rings: app, onState, bell, left (strokes), began
local strokes, quiet	-- timers: the next stroke; the end of the listening after a press
local listener		-- to the buttons
local taken = {}	-- the buttons that are down since they stopped a tone


-- tells an app what became of its tone, after the call that caused it has returned
local function tell(owner, state)
	if type(owner.onState) ~= "function" then return end
	Timer(1, function()
		local ok, err = pcall(owner.onState, state)
		if not ok then log:warn("appSound: ", owner.app, ": onState: ", tostring(err)) end
	end, true):start()
end

-- the wake alarm sounds and its window is open; while it is snoozed there is no window
local function alarmRings()
	local alarm = appletManager:getAppletInstance("AlarmSnooze")
	return alarm and alarm.alarmInProgress and alarm.alarmWindow
end

local function unlisten()
	if listener then Framework:removeListener(listener) end
	listener, taken = nil, {}
end

-- without a state the app is told nothing
local function finish(state)
	if not tone then return end
	local over = tone
	tone = nil
	strokes:stop()
	if state then tell(over, state) end
	if not quiet:isRunning() then unlisten() end
end

quiet = Timer(300, function() if not tone then unlisten() end end, true)


-- Every button, the knobs and the buttons of the web remote (actions) stop the tone and do nothing else: the rest
-- of the same press is taken too.
local function key(event)
	local kind = event:getType()
	if IR[kind] and not Framework:isValidIRCode(event) then return EVENT_UNUSED end
	local button = IR[kind] and event:getIRCode() or KEY[kind] and event:getKeycode()
	local isRest = taken[button] and not DOWN[kind]
	if not isRest then
		if alarmRings() then	-- the press is for the alarm
			quiet:restart(300)
			finish("replaced")
			return EVENT_UNUSED
		end
		-- A press that began before the tone. The firmware has to see its end: it counts how long Back is held
		-- (Framework.lua, longHoldBackTimer).
		if UP[kind] then return EVENT_UNUSED end
		if HELD[kind] then return EVENT_CONSUME end
		-- a knob has no "down", also not the volume knob, whose clicks are key presses
		if (kind == ui.EVENT_SCROLL or kind == ui.EVENT_KEY_PRESS) and tone and Framework:getTicks() - tone.began < TURNING then
			return EVENT_CONSUME
		end
	end

	if DOWN[kind] then taken[button] = true elseif UP[kind] then taken[button] = nil end
	quiet:restart(next(taken) and 10000 or 300)
	if not isRest then finish("stopped") end
	return EVENT_CONSUME
end


-- An effect sound, as the clicks of the interface: the player program adds it to whatever plays (jive_alsa,
-- decode_mix_effects). No station, file, position or volume of the user is touched.
local function stroke()
	if alarmRings() then return finish("replaced") end
	if tone.left == 0 then return finish("ended") end
	tone.left = tone.left - 1

	-- a radio that is switched off turns its speaker off after 30 s
	Framework.wakeup()
	-- As loud as a station at the volume of the radio (half a decibel for each step), also when the sounds of the
	-- interface are turned down. The whole bell goes to the player program at once, so their loudness is back at once.
	local player = Player:getLocalPlayer()
	local volume = math.min(100, math.max(BELL_VOLUME, player and player:getVolume() or 0))
	local before = Sample:getEffectVolume()
	Sample:setEffectAttenuation(Sample.MAXVOLUME)
	Sample:setEffectVolume(math.ceil(Sample.MAXVOLUME * math.pow(10, (volume - 100) / 40)))	-- not ^: this Lua multiplies first
	local ok, err = pcall(tone.bell.play, tone.bell)
	Sample:setEffectAttenuation(ATTENUATION)
	Sample:setEffectVolume(before)
	if not ok then error(err, 0) end
end

strokes = Timer(STROKE, stroke)


local ACTIONS = {}

function ACTIONS.tone(call)
	if alarmRings() then return false, "alarm" end
	local bell = Sample:loadSample(BELL, 0)
	if not bell then return false, "error" end

	if tone then finish(tone.app ~= call.app and "replaced" or nil) end
	local seconds = math.ceil(math.max(1, math.min(SECONDS_MAX, tonumber(call.seconds) or SECONDS)))
	log:info("appSound: ", call.app, ": tone, ", seconds, " s")
	tone = { app = call.app, onState = call.onState, bell = bell, left = seconds, began = Framework:getTicks() }
	listener = listener or Framework:addListener(INPUT, key, true)
	strokes:start()
	stroke()
	tell(tone, "playing")
	return true
end

function ACTIONS.stopTone(call)
	if tone and tone.app == call.app then finish("stopped") end
	return true
end


if canPlay then
	for name, action in pairs(Play.ACTIONS) do
		ACTIONS[name] = function(call) return action(call, tell) end
	end
else
	log:warn("appSound: only the tone: ", tostring(Play))
end


-- the service: true, or false and a word for the reason
function request(call)
	local action = type(call) == "table" and type(call.app) == "string" and call.app ~= "" and ACTIONS[call.action]
	if not action then return false, "bad request" end
	local ok, done, reason = pcall(action, call)
	if not ok then
		log:warn("appSound: ", call.app, ": ", call.action, ": ", tostring(done))
		if call.action == "tone" then finish("stopped") end
		return false, "error"
	end
	return done, reason
end
