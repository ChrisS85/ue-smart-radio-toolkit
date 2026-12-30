-- KitchenTimerMeta.lua - adds the row "Kitchen Timer" to the radio's Home menu
local oo         = require("loop.simple")
local AppletMeta = require("jive.AppletMeta")
local jiveMain   = jiveMain

module(...)
oo.class(_M, AppletMeta)

function jiveVersion(self)
	return 1, 1
end

-- music: "none", "station" or the number of a preset button; sound: "bell" or "melody"
function defaultSettings(self)
	return { music = "station", sound = "bell", untilCanceled = true }
end

function registerApplet(self)
	jiveMain:addItem(self:menuItem("KitchenTimer", "home", "Kitchen Timer",
		function(applet) applet:show() end, 80, nil, "hm_myApps"))
end
