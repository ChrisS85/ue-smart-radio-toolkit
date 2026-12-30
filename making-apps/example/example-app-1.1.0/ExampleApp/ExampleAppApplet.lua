-- ExampleAppApplet.lua - the time and a note, with a choice of the text size
local ipairs, tostring = ipairs, tostring
local os          = require("os")
local oo          = require("loop.simple")
local Applet      = require("jive.Applet")
local Font        = require("jive.ui.Font")
local RadioButton = require("jive.ui.RadioButton")
local RadioGroup  = require("jive.ui.RadioGroup")
local SimpleMenu  = require("jive.ui.SimpleMenu")
local Textarea    = require("jive.ui.Textarea")
local Textinput   = require("jive.ui.Textinput")
local Window      = require("jive.ui.Window")

module(...)
oo.class(_M, Applet)

-- a list
function show(self)
	local window = Window("text_list", "Example App")
	window:addWidget(SimpleMenu("menu", {
		{ text = "Time and note", callback = function() self:showNote() end },
		{ text = "Text size",     callback = function() self:chooseSize() end },
		{ text = "Change note",   callback = function() self:changeNote() end },
	}))
	self:tieAndShowWindow(window)
end

-- a text in its own size that changes every second
function showNote(self)
	local settings = self:getSettings()
	local function text()
		return os.date("%H:%M:%S") .. "\n" .. settings.note
	end
	local window = Window("text_list", "Time and note")
	window:setSkin({ large = {
		w          = 320,
		padding    = { 10, 10, 10, 10 },
		font       = Font:load("fonts/FreeSansBold.ttf", settings.size),
		lineHeight = settings.size + 6,
		fg         = { 0xE7, 0xE7, 0xE7 },
	} })
	local area = Textarea("large", text())
	window:addWidget(area)
	window:addTimer(1000, function() area:setValue(text()) end)
	self:tieAndShowWindow(window)
end

-- one of several values: the current one is marked, the new one is saved
function chooseSize(self)
	local settings = self:getSettings()
	local window = Window("text_list", "Text size")
	local group = RadioGroup()
	local rows, current = {}, 1
	for i, size in ipairs({ 16, 24, 32, 48 }) do
		if size == settings.size then
			current = i
		end
		rows[i] = {
			text  = tostring(size),
			style = "item_choice",
			check = RadioButton("radio", group, function()
				settings.size = size
				self:storeSettings()
				window:hide()
			end, size == settings.size),
		}
	end
	local menu = SimpleMenu("menu", rows)
	menu:setSelectedIndex(current)
	window:addWidget(menu)
	self:tieAndShowWindow(window)
end

-- a text entered with the knob, 1 to 60 characters
function changeNote(self)
	local settings = self:getSettings()
	local window = Window("input", "Change note")
	window:addWidget(Textinput("textinput", Textinput.textValue(settings.note, 1, 60), function(_, note)
		settings.note = tostring(note)
		self:storeSettings()
		window:hide()
		return true
	end))
	self:tieAndShowWindow(window)
end
