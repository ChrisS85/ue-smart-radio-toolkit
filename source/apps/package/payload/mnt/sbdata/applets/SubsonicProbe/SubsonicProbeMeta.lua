-- SubsonicProbeMeta: the Home entry and the server settings for the probe.
--
-- Everything here follows the conventions the shipped apps use (StandaloneRadioMeta,
-- SiriusXMMeta): a menu item on Home with the My Apps icon replaced by an own picture,
-- and settings kept in the applet's own settings file.

local oo          = require("loop.simple")
local pcall, require, tostring = pcall, require, tostring
local lfs         = require("lfs")

local AppletMeta  = require("jive.AppletMeta")
local Timer       = require("jive.ui.Timer")

local log           = require("jive.utils.log").logger("applet.SubsonicProbe")
local appletManager = appletManager
local jiveMain      = jiveMain

-- a boot-time self test, the way StandaloneRadio does it: press nothing, play one song
local AUTOTEST_MARKER = "/tmp/subsonic-probe-autotest"

module(...)
oo.class(_M, AppletMeta)


function jiveVersion(self)
	return 1, 1
end


function defaultSettings(self)
	return {
		host = "",
		port = 3001,
		basePath = "",
		user = "",
		password = "",
	}
end


function registerApplet(meta)
	local item = meta:menuItem('subsonicProbe', 'home', "SUBSONIC_PROBE",
		function(applet, ...) applet:menu() end, 47, nil, "hm_myApps")
	jiveMain:addItem(item)
	-- the picture from the On-Demand row; the stock My Apps icon stays if it cannot
	-- be loaded
	pcall(function()
		local image = require("jive.ui.Surface"):loadImage("applets/StandaloneRadio/ondemand_icon.png")
		if image and item.icon then
			item.icon:setValue(image)
		end
	end)

	log:warn("SubsonicProbe: registered on Home after ", tostring(item.order))
	if lfs.attributes(AUTOTEST_MARKER, "mode") then
		log:warn("SubsonicProbe: autotest marker found, playing one song in 8 s")
		local applet = appletManager:loadApplet("SubsonicProbe")
		local timer = Timer(8000, function()
			local ok, err = pcall(function() applet:playRandom() end)
			log:warn("SubsonicProbe: autotest play ok=", tostring(ok), " err=", tostring(err))
		end, true)
		timer:start()
	end
end
