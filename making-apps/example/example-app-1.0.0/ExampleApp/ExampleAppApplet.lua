-- ExampleAppApplet.lua - the screen that "Example App" opens
local oo       = require("loop.simple")
local Applet   = require("jive.Applet")
local Textarea = require("jive.ui.Textarea")
local Window   = require("jive.ui.Window")

module(...)
oo.class(_M, Applet)

function show(self)
	local window = Window("text_list", "Example App")
	window:addWidget(Textarea("text", "Hello from Example App."))
	self:tieAndShowWindow(window)
end
