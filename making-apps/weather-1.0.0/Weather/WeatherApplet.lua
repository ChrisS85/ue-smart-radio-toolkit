-- WeatherApplet.lua - the weather now and for 7 days, for one location, in a window and as a screen saver with a clock
local ipairs, pairs, pcall, tostring, type = ipairs, pairs, pcall, tostring, type
local json          = require("json")
local math          = require("math")
local os            = require("os")
local string        = require("string")
local table         = require("table")
local oo            = require("loop.simple")
local Applet        = require("jive.Applet")
local RequestHttp   = require("jive.net.RequestHttp")
local SocketHttp    = require("jive.net.SocketHttp")
local Canvas        = require("jive.ui.Canvas")
local Font          = require("jive.ui.Font")
local Framework     = require("jive.ui.Framework")
local Icon          = require("jive.ui.Icon")
local Label         = require("jive.ui.Label")
local Popup         = require("jive.ui.Popup")
local RadioButton   = require("jive.ui.RadioButton")
local RadioGroup    = require("jive.ui.RadioGroup")
local SimpleMenu    = require("jive.ui.SimpleMenu")
local Textarea      = require("jive.ui.Textarea")
local Textinput     = require("jive.ui.Textinput")
local Tile          = require("jive.ui.Tile")
local Timer         = require("jive.ui.Timer")
local Window        = require("jive.ui.Window")
local datetime      = require("jive.utils.datetime")
local jive          = jive
local jnt           = jnt
local appletManager = appletManager

module(...)
oo.class(_M, Applet)

local KEEP_MS  = 15 * 60 * 1000	-- an answer is new for this long
local NOW_MS   = 3 * 60 * 60 * 1000	-- the present weather is shown for this long
local PAUSES   = { 1, 2, 4, 8, 15 }	-- minutes from one try of the screen saver to the next, after 1, 2, ... failures
local LIMIT_MS = 20 * 1000	-- the longest wait for an answer
local LIMIT_BYTES = 100 * 1024	-- the largest answer

local DAYS = { "Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat" }

-- WMO weather codes
local SKY = {
	[0]  = "Clear", [1] = "Clear", [2] = "Partly cloudy", [3] = "Cloudy",
	[45] = "Fog", [48] = "Fog",
	[51] = "Drizzle", [53] = "Drizzle", [55] = "Drizzle", [56] = "Drizzle", [57] = "Drizzle",
	[61] = "Rain", [63] = "Rain", [65] = "Rain", [66] = "Rain", [67] = "Rain",
	[71] = "Snow", [73] = "Snow", [75] = "Snow", [77] = "Snow", [85] = "Snow", [86] = "Snow",
	[80] = "Showers", [81] = "Showers", [82] = "Showers",
	[95] = "Thunderstorm", [96] = "Thunderstorm", [99] = "Thunderstorm",
}

local FONT  = "fonts/FreeSansBold.ttf"
local WHITE = { 0xE7, 0xE7, 0xE7 }
local LIGHT = { 0xBB, 0xBB, 0xBB }
local GREY  = { 0x9A, 0x9A, 0x9A }
local BLUE  = { 0x5F, 0xC9, 0xE8 }

-- every byte but letters, digits and - _ . ~ as %XX, also those of accented letters
local function encode(text)
	return (string.gsub(text, "[^A-Za-z0-9%-_%.~]", function(c)
		return string.format("%%%02X", string.byte(c))
	end))
end

-- a number, or nil for anything else: a missing value in JSON is not nil
local function number(value)
	return type(value) == "number" and value or nil
end

-- true in the first "length" milliseconds after "start"
local function isWithin(start, length)
	local age = Framework:getTicks() - start
	return age >= 0 and age < length
end

-- reads http://host/path and calls done(answer), or done(nil) without a usable answer.
-- Returns a function that ends the wait: done is not called then.
local function ask(host, path, done)
	local http = SocketHttp(jnt, host, 80, "Weather")
	local limit
	local finished = false
	local parts, size = {}, 0

	local function stop()
		if not finished then
			finished = true
			limit:stop()
			http:close()
		end
	end
	local function finish(answer)
		if not finished then
			stop()
			done(answer)
		end
	end

	limit = Timer(LIMIT_MS, function() finish(nil) end, true)
	limit:start()

	-- "stream": the function is called for every part, and without one at the end
	local request = RequestHttp(function(part, err)
		if part and not finished then
			size = size + #part
			table.insert(parts, part)
			if size > LIMIT_BYTES then
				finish(nil)
			end
		elseif not finished then
			local ok, answer = pcall(json.decode, table.concat(parts))
			finish(not err and ok and type(answer) == "table" and answer or nil)
		end
	end, "GET", path, { stream = true })
	request.redirect = 5	-- the most the radio follows: none
	http:fetch(request)
	return stop
end

-- the same with a picture meanwhile. Any button ends the wait.
local function askAndWait(host, path, done)
	local popup = Popup("waiting_popup")
	popup:addWidget(Icon("icon_connecting"))
	popup:addListener(jive.ui.EVENT_WINDOW_POP, ask(host, path, function(answer)
		popup:hide()
		done(answer)
	end))
	popup:show()
end

function init(self)
	self.failures = 0
end

function show(self)
	local window = Window("text_list", "Weather")
	window:addWidget(SimpleMenu("menu", {
		{ text = "Forecast", callback = function() self:openForecast() end },
		{ text = "Location", callback = function() self:enterLocation() end },
		{ text = "Units",    callback = function() self:chooseUnits() end },
		{ text = "About",    callback = function()
			self:showMessage("About", "Weather data by Open-Meteo.com\nLocation search: GeoNames")
		end },
	}))
	self:tieAndShowWindow(window)
	if not self:getSettings().latitude then
		self:enterLocation()
	end
end

function showMessage(self, title, text)
	local window = Window("text_list", title)
	window:addWidget(Textarea("text", text))
	self:tieAndShowWindow(window)
end

-- the values of an answer that are shown, or nil
local function weatherOf(answer, latitude, longitude)
	local now, daily = answer.current, answer.daily
	if type(now) ~= "table" or type(daily) ~= "table" or type(daily.time) ~= "table" then
		return nil
	end
	local function value(name, i)
		return type(daily[name]) == "table" and number(daily[name][i]) or nil
	end
	local weather = {
		at          = Framework:getTicks(),
		latitude    = latitude,
		longitude   = longitude,
		ahead       = number(answer.utc_offset_seconds) or 0,	-- of the location's time before UTC
		temperature = number(now.temperature_2m),
		code        = number(now.weather_code),
		days        = {},
	}
	for i, date in ipairs(daily.time) do
		local year, month, day = string.match(tostring(date), "^(%d+)-(%d+)-(%d+)$")
		if year then
			local noon = os.time({ year = year, month = month, day = day, hour = 12 })
			table.insert(weather.days, {
				date = date,
				name = DAYS[os.date("*t", noon).wday],
				high = value("temperature_2m_max", i),
				low  = value("temperature_2m_min", i),
				code = value("weather_code", i),
				rain = value("precipitation_probability_max", i),
			})
		end
	end
	return weather
end

-- reads the weather for the chosen location with one of the two functions above and keeps it.
-- Calls done(true), or done(false) without a usable answer
function read(self, askWith, done)
	local settings = self:getSettings()
	local latitude, longitude = settings.latitude, settings.longitude
	-- 8 days: after midnight there are still 7
	return askWith("api.open-meteo.com", string.format("/v1/forecast?latitude=%.5f&longitude=%.5f"
		.. "&current=temperature_2m,weather_code"
		.. "&daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max"
		.. "&forecast_days=8&timezone=auto", latitude, longitude), function(answer)
		local weather = answer and weatherOf(answer, latitude, longitude)
		if weather then
			self.weather = weather
			self.failures = 0
		end
		done(weather ~= nil)
	end)
end

-- the last weather for the chosen location, however old, or nil
function lastWeather(self)
	local settings, weather = self:getSettings(), self.weather
	if weather and weather.latitude == settings.latitude and weather.longitude == settings.longitude then
		return weather
	end
end

-- the last weather is not older than 15 minutes
function isNew(self)
	local weather = self:lastWeather()
	return weather and isWithin(weather.at, KEEP_MS)
end

-- the style of a text with its own place on the screen
local function style(x, y, w, h, size, color, align)
	return {
		position = jive.ui.LAYOUT_NONE,
		x     = x,
		y     = y,
		w     = w,
		h     = h,
		font  = Font:load(FONT, size),
		fg    = color,
		align = align or "left",
	}
end

-- the text, or as much of it as fits with "..." at its end
local function fit(text, size, width)
	local font = Font:load(FONT, size)
	if font:width(text) <= width then
		return text
	end
	repeat
		text = string.gsub(text, "[%s%p]*[^\128-\191][\128-\191]*$", "")	-- one letter less
	until font:width(text .. "...") <= width
	return text .. "..."
end

local COLUMNS = { "day", "high", "low", "sky", "dry", "wet" }
local BLANK   = "\194\160"	-- for a line without a text: a label leaves out empty lines and those of spaces

-- The seven days: each column is one text of seven lines. The chance of rain has two, one for each color.
local function addColumnStyles(skin, y, lineHeight)
	local function column(x, w, color, align)
		local lines = style(x, y, w, 7 * lineHeight, 15, color, align)
		lines.lineHeight = lineHeight
		return lines
	end
	skin.day  = column(10, 46, WHITE, "top-left")
	skin.high = column(52, 42, WHITE, "top-right")
	skin.low  = column(94, 44, GREY, "top-right")
	skin.sky  = column(156, 110, WHITE, "top-left")
	skin.dry  = column(266, 44, GREY, "top-right")
	skin.wet  = column(266, 44, BLUE, "top-right")
end

-- a window's texts by the names of their styles. Returns the function that sets them
local function addTexts(window, skin, names)
	window:setSkin(skin)
	local labels = {}
	for _, name in ipairs(names) do
		labels[name] = Label(name, "")
		window:addWidget(labels[name])
	end
	return function(texts)
		for name, label in pairs(labels) do
			label:setValue(texts[name] or "")
		end
	end
end

-- the texts of the weather by the names of their styles; empty without any weather
function weatherTexts(self)
	local settings, weather = self:getSettings(), self:lastWeather()
	if not weather then
		return {}
	end

	-- the answer is in °C
	local function degrees(celsius)
		if not celsius then
			return "-"
		end
		local value = settings.units == "C" and celsius or celsius * 9 / 5 + 32
		return string.format("%d°", math.floor(value + 0.5))
	end

	local lines = {}
	for _, name in ipairs(COLUMNS) do
		lines[name] = {}
	end
	local today = os.date("!%Y-%m-%d", os.time() + weather.ahead)
	for _, day in ipairs(weather.days) do
		if day.date >= today and #lines.day < 7 then
			local rain = day.rain and string.format("%d%%", day.rain) or BLANK
			local isWet = day.rain and day.rain >= 30
			table.insert(lines.day,  day.name)
			table.insert(lines.high, degrees(day.high))
			table.insert(lines.low,  degrees(day.low))
			table.insert(lines.sky,  SKY[day.code] or BLANK)
			table.insert(lines.dry,  isWet and BLANK or rain)
			table.insert(lines.wet,  isWet and rain or BLANK)
		end
	end
	if not lines.day[1] then	-- all its days are over
		return {}
	end

	local texts = {}
	if isWithin(weather.at, NOW_MS) then
		texts.temperature, texts.now = degrees(weather.temperature), SKY[weather.code]
	end
	for _, name in ipairs(COLUMNS) do
		texts[name] = table.concat(lines[name], "\n")
	end
	return texts
end

function openForecast(self)
	if not self:getSettings().latitude then
		self:enterLocation()
	elseif self:isNew() then
		self:showForecast()
	else
		self:read(askAndWait, function(ok)
			if ok then
				self:showForecast()
			else
				self:showMessage("Forecast", "No connection")
			end
		end)
	end
end

function showForecast(self)
	local window = Window("text_list", fit(self:getSettings().name, 19, 300))
	local skin = {
		temperature = style(10, 34, 100, 46, 40, WHITE),
		now         = style(110, 34, 200, 46, 20, WHITE),
	}
	addColumnStyles(skin, 85, 19)
	window:addWidget(Canvas("line", function(surface)
		surface:filledRectangle(0, 81, 319, 81, 0x333333FF)
	end))
	local setTexts = addTexts(window, skin, { "temperature", "now", "day", "high", "low", "sky", "dry", "wet" })
	local function draw()
		setTexts(self:weatherTexts())
	end
	window:addTimer(60 * 1000, draw)
	window:addListener(jive.ui.EVENT_SHOW, draw)
	self:tieAndShowWindow(window)
end

-- for the screen saver, once a second: reads the weather when the last is not new any more
function refresh(self)
	local pause = PAUSES[math.max(1, math.min(self.failures, #PAUSES))] * 60 * 1000
	if self.stopReading or not self:getSettings().latitude or self:isNew()
			or self.startedAt and isWithin(self.startedAt, pause) then
		return
	end
	self.startedAt = Framework:getTicks()
	self.stopReading = self:read(ask, function(ok)
		self.stopReading = nil
		if not ok then
			self.failures = self.failures + 1
		end
	end)
end

-- the screen saver. force: opened from the settings, to look at it
function openScreensaver(self, force)
	if not force and not datetime:isClockSet() then
		appletManager:callService("restartScreenSaverTimer")	-- it runs only once
		return false
	end
	local is24Hours = datetime:getHours() == "24"
	local window = Window("weather")
	local skin = {
		weather     = { w = 320, h = 240, bgImg = Tile:fillColor(0x000000FF) },
		place       = style(10, 8, 140, 20, 16, LIGHT),
		temperature = style(10, 26, 110, 44, 42, WHITE),
		now         = style(10, 69, 112, 20, 15, WHITE),
		clock       = style(150, 14, is24Hours and 160 or 136, 50, 50, WHITE, "right"),
		half        = style(290, 44, 30, 16, 13, LIGHT),
		date        = style(120, 63, 190, 20, 15, LIGHT, "right"),
	}
	addColumnStyles(skin, 94, 21)
	local place = self:getSettings().name
	place = place and fit(place, 16, 140)
	local minute, weather, texts
	window:addWidget(Canvas("line", function(surface)
		if texts.day then
			surface:filledRectangle(0, 91, 319, 91, 0x333333FF)
		end
	end))
	local setTexts = addTexts(window, skin, { "place", "temperature", "now", "day", "high", "low", "sky", "dry", "wet",
		"clock", "half", "date" })

	local function draw()
		local now = os.date("%Y-%m-%d %H:%M")
		if now == minute and self.weather == weather then
			return
		end
		minute, weather = now, self.weather
		local time = os.date("*t")
		texts = self:weatherTexts()
		texts.place = place
		texts.clock = string.format("%d:%02d", is24Hours and time.hour or (time.hour + 11) % 12 + 1, time.min)
		texts.half  = not is24Hours and (time.hour < 12 and "AM" or "PM") or nil
		texts.date  = os.date("%A, %B ") .. time.day
		setTexts(texts)
	end

	window:setShowFrameworkWidgets(false)
	window:addTimer(1000, function()
		self:refresh()
		draw()
	end)
	window:addListener(jive.ui.EVENT_SHOW, function()
		self.saver = window
		draw()
	end)
	window:addListener(jive.ui.EVENT_HIDE, function()
		if self.saver == window then	-- otherwise a new one has taken its place
			self.saver = nil
			if self.stopReading then
				self.stopReading()
				self.stopReading = nil
			end
		end
	end)
	appletManager:getAppletInstance("ScreenSavers"):screensaverWindow(window, nil, nil, nil, "Weather")
	self.isSaver = true
	self:tieAndShowWindow(window, Window.transitionFadeIn)
	return true
end

function enterLocation(self)
	local window = Window("input", "Location")
	window:addWidget(Textinput("textinput", Textinput.textValue("", 2, 60), function(_, value)
		local name = string.match(tostring(value), "^%s*(.-)%s*$")
		if #name < 2 then
			return false
		end
		askAndWait("geocoding-api.open-meteo.com", "/v1/search?count=10&language=en&format=json&name=" .. encode(name),
			function(answer)
				if not answer or answer.error then
					self:showMessage("Location", "No connection")
				elseif type(answer.results) ~= "table" or not answer.results[1] then
					self:showMessage("Location", "No location found")
				else
					self:chooseLocation(answer.results, window)
				end
			end)
		return true
	end))
	self:tieAndShowWindow(window)
end

-- the text of a row: name, region and country, with the county where two rows would read the same
local function label(place, withCounty)
	local parts = {}
	for _, key in ipairs({ "name", withCounty and "admin2" or "", "admin1", "country" }) do
		if type(place[key]) == "string" and place[key] ~= "" then
			table.insert(parts, place[key])
		end
	end
	return table.concat(parts, ", ")
end

function chooseLocation(self, places, inputWindow)
	local window = Window("text_list", "Location")
	local count = {}
	for _, place in ipairs(places) do
		local text = label(place)
		count[text] = (count[text] or 0) + 1
	end
	local rows = {}
	for _, place in ipairs(places) do
		if number(place.latitude) and number(place.longitude) then
			table.insert(rows, {
				text = label(place, count[label(place)] > 1),
				callback = function()
					local settings = self:getSettings()
					settings.name      = tostring(place.name)
					settings.latitude  = place.latitude
					settings.longitude = place.longitude
					self:storeSettings()
					inputWindow:hide()
					window:hide()
					self:openForecast()
				end,
			})
		end
	end
	window:addWidget(SimpleMenu("menu", rows))
	self:tieAndShowWindow(window)
end

function chooseUnits(self)
	local settings = self:getSettings()
	local window = Window("text_list", "Units")
	local group = RadioGroup()
	local rows, current = {}, 1
	for i, unit in ipairs({ { "F", "°F" }, { "C", "°C" } }) do
		if unit[1] == settings.units then
			current = i
		end
		rows[i] = {
			text  = unit[2],
			style = "item_choice",
			check = RadioButton("radio", group, function()
				settings.units = unit[1]
				self:storeSettings()
				window:hide()
			end, unit[1] == settings.units),
		}
	end
	local menu = SimpleMenu("menu", rows)
	menu:setSelectedIndex(current)
	window:addWidget(menu)
	self:tieAndShowWindow(window)
end

-- Stays in memory while the last weather is new, and for good once it was the screen saver: that shows the last weather
-- until there is a new one, and keeps its pauses.
function free(self)
	return not self.isSaver and not self:isNew()
end
