-- ExampleAppMeta.lua - adds the row "Example App" to the radio's Home menu
local oo         = require("loop.simple")
local AppletMeta = require("jive.AppletMeta")
local jiveMain   = jiveMain

module(...)
oo.class(_M, AppletMeta)

function jiveVersion(self)
	return 1, 1
end

function defaultSettings(self)
	return { size = 32, note = "My note" }
end

function registerApplet(self)
	jiveMain:addItem(self:menuItem("ExampleApp", "home", "Example App",
		function(applet) applet:show() end, 80, nil, "hm_myApps"))
end
