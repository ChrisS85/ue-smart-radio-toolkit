-- WeatherMeta.lua - adds the row "Weather" to the radio's Settings and Weather to its screensavers
local oo            = require("loop.simple")
local AppletMeta    = require("jive.AppletMeta")
local Surface       = require("jive.ui.Surface")
local jiveMain      = jiveMain
local appletManager = appletManager

module(...)
oo.class(_M, AppletMeta)

function jiveVersion(self)
	return 1, 1
end

function defaultSettings(self)
	return { units = "F" }
end

function registerApplet(self)
	local item = self:menuItem("Weather", "settings", "Weather", function(applet) applet:show() end, 35, nil, "hm_myApps")
	jiveMain:addItem(item)	-- it also makes the row's icon
	local image = Surface:loadImage("applets/Weather/weather_icon.png")
	if image and item.icon then
		item.icon:setValue(image)
	end
end

function configureApplet(self)
	-- 29: in the list after the clocks, which have 23 to 27
	appletManager:callService("addScreenSaver", "Weather", "Weather", "openScreensaver", nil, nil, 29)
end
