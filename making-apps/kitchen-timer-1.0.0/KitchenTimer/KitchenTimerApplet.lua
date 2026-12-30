-- KitchenTimerApplet.lua - counts down with music, then a bell rings or a melody plays
local math          = require("math")
local string        = require("string")
local oo            = require("loop.simple")
local Applet        = require("jive.Applet")
local Player        = require("jive.slim.Player")
local Choice        = require("jive.ui.Choice")
local Font          = require("jive.ui.Font")
local Framework     = require("jive.ui.Framework")
local Label         = require("jive.ui.Label")
local RadioButton   = require("jive.ui.RadioButton")
local RadioGroup    = require("jive.ui.RadioGroup")
local ScrollAccel   = require("jive.ui.ScrollAccel")
local SimpleMenu    = require("jive.ui.SimpleMenu")
local Timer         = require("jive.ui.Timer")
local Window        = require("jive.ui.Window")
local pairs         = pairs
local jive          = jive
local jiveMain      = jiveMain
local appletManager = appletManager

module(...)
oo.class(_M, Applet)

-- the station in the list "Music"; in your own app, write your own here
local STATION = { name = "Groove Salad", address = "http://ice1.somafm.com/groovesalad-128-mp3" }

local MOST    = { hours = 23, minutes = 59 }
local MINUTE  = 60 * 1000	-- ms
local BRIGHT  = { 0xE7, 0xE7, 0xE7 }
local DARK    = { 0x60, 0x60, 0x60 }


-- ---- the sound function of the Apps package -------------------------------------------------------------------------

local function sound(request, onState)
	request.app     = "KitchenTimer"
	request.onState = onState
	return appletManager:callService("appSound", request)
end

local function silence()
	sound({ action = "stopTone" })
	sound({ action = "stop" })
end


-- ---- the list -------------------------------------------------------------------------------------------------------

-- 90 minutes: "1 hr 30 min"
local function timeText(minutes)
	local hours, rest = math.floor(minutes / 60), minutes % 60
	if hours == 0 then
		return rest .. " min"
	elseif rest == 0 then
		return hours .. " hr"
	end
	return hours .. " hr " .. rest .. " min"
end

-- the two rows whose text changes
function updateRows(self)
	if self.menu then
		self.menu:setText(self.startRow, self.countdown and "Stop Timer" or "Start Timer")
		self.menu:setText(self.timeRow, "Set Time" .. (self.minutes and " (" .. timeText(self.minutes) .. ")" or ""))
	end
end

function show(self)
	local window = Window("text_list", "Kitchen Timer")
	self.startRow = {
		text     = "Start Timer",
		style    = "item_no_arrow",
		callback = function()
			if self.countdown then
				silence()
				self:endTimer()
			elseif self.minutes then
				self:startTimer()
			else
				self:chooseTime(true)
			end
		end,
	}
	self.timeRow = { text = "Set Time", callback = function() self:chooseTime() end }
	self.menu = SimpleMenu("menu", {
		self.startRow,
		self.timeRow,
		{ text = "Music (during countdown)", callback = function() self:chooseMusic() end },
		{ text = "Sound (end of countdown)", callback = function() self:chooseSound() end },
	})
	self:updateRows()
	window:addWidget(self.menu)
	self:tieAndShowWindow(window)

	if self.countdown then
		self:showCountdown()
	end
end


-- ---- Set Time: a screen of its own ----------------------------------------------------------------------------------

local function style(x, y, w, h, align, size, color)
	return {
		position = jive.ui.LAYOUT_NONE,
		x = x, y = y, w = w, h = h,
		align = align,
		font  = Font:load("fonts/FreeSansBold.ttf", size),
		fg    = color,
	}
end

-- The knob changes the bright number. A press goes from the hours to the minutes, and from there it is done.
function chooseTime(self, isStart)
	local minutes = self.minutes or 0
	local time = { hours = math.floor(minutes / 60), minutes = minutes % 60 }
	local part = "hours"

	local window = Window("text_list", "Set Time")
	window:setSkin({
		colon         = style(138, 62, 34, 90, "center", 90, DARK),
		hoursBright   = style(10, 62, 128, 90, "right", 90, BRIGHT),
		hoursDark     = style(10, 62, 128, 90, "right", 90, DARK),
		minutesBright = style(172, 62, 138, 90, "left", 90, BRIGHT),
		minutesDark   = style(172, 62, 138, 90, "left", 90, DARK),
		hoursNameBright   = style(10, 160, 128, 24, "right", 18, BRIGHT),
		hoursNameDark     = style(10, 160, 128, 24, "right", 18, DARK),
		minutesNameBright = style(172, 160, 138, 24, "left", 18, BRIGHT),
		minutesNameDark   = style(172, 160, 138, 24, "left", 18, DARK),
	})
	local numbers = { hours = Label("hoursBright", ""), minutes = Label("minutesDark", "") }
	local names   = { hours = Label("hoursNameBright", "hours"), minutes = Label("minutesNameDark", "minutes") }
	window:addWidget(Label("colon", ":"))
	for name in pairs(MOST) do
		window:addWidget(numbers[name])
		window:addWidget(names[name])
	end

	local function draw()
		numbers.hours:setValue(time.hours .. "")
		numbers.minutes:setValue(string.format("%02d", time.minutes))
		for name in pairs(MOST) do
			local shade = name == part and "Bright" or "Dark"
			numbers[name]:setStyle(name .. shade)
			names[name]:setStyle(name .. "Name" .. shade)
		end
	end
	draw()

	local accel = ScrollAccel()
	window:addListener(jive.ui.EVENT_SCROLL, function(event)
		local step = accel:event(event, time[part], time[part], 1, MOST[part])
		time[part] = math.max(0, math.min(MOST[part], time[part] + step))
		draw()
		return jive.ui.EVENT_CONSUME
	end)
	window:addActionListener("go", self, function()
		if part == "hours" then
			part = "minutes"
			draw()
			return jive.ui.EVENT_CONSUME
		end
		window:hide()
		minutes = time.hours * 60 + time.minutes
		self.minutes = minutes > 0 and minutes or nil
		self:updateRows()
		if self.minutes and (isStart or self.countdown) then
			self:startTimer()
		end
		return jive.ui.EVENT_CONSUME
	end)
	window:addActionListener("back", self, function()
		if part == "hours" then
			return jive.ui.EVENT_UNUSED	-- the window closes
		end
		part = "hours"
		draw()
		return jive.ui.EVENT_CONSUME
	end)
	self:tieAndShowWindow(window)
end


-- ---- Music: a station and the presets of the radio ------------------------------------------------------------------

-- settings.music is "none", "station" or the number of a preset button
function chooseMusic(self)
	local settings = self:getSettings()
	local presets = sound({ action = "presets" }) or {}	-- the names by their number
	local current = settings.music
	if current ~= "none" and not presets[current] then
		current = "station"
	end

	local group, rows, selected = RadioGroup(), {}, 1
	local function add(music, text)
		rows[#rows + 1] = {
			text  = text,
			style = "item_choice",
			check = RadioButton("radio", group, function()
				settings.music = music
				self:storeSettings()
				if self.countdown then
					self:playMusic()
				end
			end, music == current),
		}
		if music == current then
			selected = #rows
		end
	end

	add("none", "None")
	add("station", STATION.name)
	local hasPreset = false
	for number = 1, 6 do
		if presets[number] then
			hasPreset = true
			add(number, number .. ". " .. presets[number])
		end
	end
	if not hasPreset then
		rows[#rows + 1] = { text = "No preset buttons assigned", style = "item_no_arrow" }
	end

	local window = Window("text_list", "Music")
	local menu = SimpleMenu("menu", rows)
	menu:setSelectedIndex(selected)
	window:addWidget(menu)
	self:tieAndShowWindow(window)
end

function playMusic(self)
	local music = self:getSettings().music
	if music == "none" then
		sound({ action = "stop" })
	elseif music == "station" or not sound({ action = "play", preset = music }) then
		sound({ action = "play", stream = STATION.address })
	end
end


-- ---- Sound: what rings at the end -----------------------------------------------------------------------------------

function chooseSound(self)
	local settings = self:getSettings()
	local group = RadioGroup()
	-- A press on the row that is already selected is not told to the RadioButton. Here it is heard again, so the row has
	-- a callback.
	local function row(name, text, request)
		local button = RadioButton("radio", group, function() end, name == settings.sound)
		return {
			text     = text,
			style    = "item_choice",
			check    = button,
			callback = function()
				button:setSelected()
				settings.sound = name
				self:storeSettings()
				if not self.countdown then	-- the music would stop
					silence()
					sound(request)
				end
			end,
		}
	end

	local window = Window("text_list", "Sound")
	window:setAllowScreensaver(false)	-- otherwise Now Playing covers it while the melody plays
	window:addWidget(SimpleMenu("menu", {
		row("bell", "Bell", { action = "tone", seconds = 3 }),
		row("melody", "Melody", { action = "play", file = "melody.mp3" }),
		{
			text  = "Ring",
			style = "item_choice",
			check = Choice("choice", { "1 minute", "Until canceled" }, function(_, index)
				settings.untilCanceled = index == 2
				self:storeSettings()
			end, settings.untilCanceled and 2 or 1),
		},
	}))
	window:addListener(jive.ui.EVENT_WINDOW_POP, function()
		if not self.countdown then
			silence()
		end
	end)
	self:tieAndShowWindow(window)
end


-- ---- the countdown --------------------------------------------------------------------------------------------------

-- On battery the radio switches itself off after 20 minutes at rest. This begins that wait again.
local function stayOn()
	local radio = appletManager:getAppletInstance("SqueezeboxBaby")
	if radio and radio.powerState == "SLEEP" then
		radio:setPowerState("SLEEP")
	end
end

-- counts down self.minutes; a countdown that runs begins again
function startTimer(self)
	local minutes = self.minutes
	self:endTimer()
	self.minutes = minutes
	self.countdown = {
		ends   = Framework:getTicks() + minutes * MINUTE,
		timer  = Timer(minutes * MINUTE, function()
			self:ring()
			self:endTimer()
		end, true),
		stayOn = Timer(10 * MINUTE, stayOn),
	}
	self.countdown.timer:start()
	self.countdown.stayOn:start()
	self:updateRows()
	self:playMusic()
	self:showCountdown()
end

function endTimer(self)
	local countdown = self.countdown
	self.countdown, self.minutes = nil, nil
	if countdown then
		countdown.timer:stop()
		countdown.stayOn:stop()
		if Framework:isWindowInStack(countdown.window) then
			countdown.window:hide()
		end
	end
	self:updateRows()
end

-- a window with one large text in the middle
local function largeWindow(size, text)
	local window = Window("text_list", "Kitchen Timer")
	window:setSkin({ large = {
		w     = 320,
		h     = 180,
		align = "center",
		font  = Font:load("fonts/FreeSansBold.ttf", size),
		fg    = BRIGHT,
	} })
	local label = Label("large", text)
	window:addWidget(label)
	return window, label
end

-- the time that is left: 4:59 or 1:29:59
local function timeLeft(countdown)
	local seconds = math.max(0, math.ceil((countdown.ends - Framework:getTicks()) / 1000))
	local hours, minutes = math.floor(seconds / 3600), math.floor(seconds / 60) % 60
	if hours > 0 then
		return string.format("%d:%02d:%02d", hours, minutes, seconds % 60)
	end
	return string.format("%d:%02d", minutes, seconds % 60)
end

function showCountdown(self)
	local countdown = self.countdown
	local text = timeLeft(countdown)
	local window, label = largeWindow(#text > 5 and 70 or 90, text)
	countdown.window = window
	window:setAllowScreensaver(false)	-- otherwise Now Playing covers it when the music begins
	window:addTimer(500, function() label:setValue(timeLeft(countdown)) end)
	self:tieAndShowWindow(window)
end


-- ---- the end --------------------------------------------------------------------------------------------------------

-- The message and the sound, also over the screen saver and with the radio switched off.
function ring(self)
	local settings = self:getSettings()
	local player = Player:getLocalPlayer()
	local isBell = settings.sound == "bell" or player:getVolume() == 0	-- the bell is also heard at volume 0
	local isRinging = true
	local wasOff = jiveMain:getSoftPowerState() == "off"
	appletManager:callService("deactivateScreensaver")	-- it also switches the radio on
	silence()	-- the music

	local window = largeWindow(56, "Time is up")
	window:setAllowScreensaver(false)
	window:hideOnAllButtonInput()

	-- A radio that was off goes off again, unless something plays or the radio's alarm rings by then. It waits a moment:
	-- the end of a sound is not known everywhere at once.
	local function switchOff()
		Timer(2000, function()
			local alarm = player:getAlarmState()
			if wasOff and player:getEffectivePlayMode() ~= "play" and alarm ~= "active" and alarm ~= "snooze" then
				jiveMain:setSoftPowerState("off")
			end
			wasOff = false
		end, true):start()
	end

	-- no sound any more: the message stays until a button is pressed
	local function stop()
		if isRinging then
			isRinging = false
			silence()
			window:setAllowScreensaver(true)
			appletManager:callService("restartScreenSaverTimer")
			switchOff()
		end
	end

	local function play()
		local function onState(state)
			if not isRinging then
				return
			elseif state == "ended" then	-- once more
				play()
			elseif state == "failed" then
				isBell = true
				play()
			elseif state == "replaced" then	-- the radio's alarm, another app or a station
				wasOff = false
				stop()
			elseif state ~= "playing" then	-- a button was pressed
				window:hide()
			end
		end
		if isBell or not sound({ action = "play", file = "melody.mp3" }, onState) then
			if not sound({ action = "tone", seconds = 300 }, onState) then	-- the radio's alarm rings
				wasOff = false
				stop()
			end
		end
	end

	window:addListener(jive.ui.EVENT_WINDOW_POP, stop)
	self:tieAndShowWindow(window)
	play()
	if not settings.untilCanceled then
		Timer(MINUTE, stop, true):start()
	end
end

-- false: stay in memory, a time is set or a countdown runs
function free(self)
	return not (self.minutes or self.countdown)
end
