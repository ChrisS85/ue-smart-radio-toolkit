--[[
UPnP / DLNA renderer, applet meta. See UpnpRendererApplet.lua.
Loaded at startup so the server is available whenever the Radio is on.
--]]

local oo            = require("loop.simple")
local AppletMeta    = require("jive.AppletMeta")

local appletManager = appletManager
local jiveMain      = jiveMain

module(...)
oo.class(_M, AppletMeta)


function jiveVersion(meta)
	return 1, 1
end


-- uuid is generated on first start and then kept, so the device stays the same one
function defaultSettings(meta)
	return {
		enabled = true,
		port = 49200,
	}
end


function registerApplet(meta)
end


function configureApplet(meta)
	jiveMain:addItem(meta:menuItem("UpnpRenderer", "settings", "UPNP_RENDERER",
		function(applet) applet:settingsShow() end, 21))

	-- stay resident: the HTTP server and its event subscriptions live in the applet
	appletManager:loadApplet("UpnpRenderer")
end
