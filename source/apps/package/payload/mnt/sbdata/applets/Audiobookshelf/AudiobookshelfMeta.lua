-- Audiobookshelf for the UE Smart Radio Toolkit / Standalone Radio stack.
-- The manifest is loaded for every installed applet at startup, so it stays cheap.
local oo         = require("loop.simple")
local AppletMeta = require("jive.AppletMeta")
-- jive's restricted global table: a stdlib function used in this file has to be
-- declared here, or the call dies as "attempt to call global 'pcall' (a nil
-- value)" and the whole meta is left unconfigured (no Home entry, no settings)
local pcall, require = pcall, require
local jiveMain   = jiveMain
local appletManager = appletManager

module(...)
oo.class(_M, AppletMeta)

function jiveVersion(meta)
	return 1, 1
end

function defaultSettings(meta)
	return {
		host = "",
		port = 13378,
		apiKey = "",
		libraryId = "",
		-- Preset key 1..6 that means "resume the latest audiobook"; 0 = none.
		resumePreset = 0,
		-- Report the listening position back to the server (continue listening).
		progress = true,
		-- Last book seen in /api/me/items-in-progress, so the preset key works
		-- without waiting for a round trip.
		resumeCache = nil,
	}
end

function registerApplet(meta)
	meta:registerService("audiobookshelfResume")
	meta:registerService("audiobookshelfIsPlaying")
	meta:registerService("audiobookshelfGetTrack")
	meta:registerService("audiobookshelfShowNowPlaying")
	-- Play one book by id, from the start or from a position in seconds. Used by
	-- the test probe and by anything that wants to start a book without browsing.
	meta:registerService("audiobookshelfPlayItem")
end

function configureApplet(meta)
	jiveMain:addItem(meta:menuItem("audiobookshelfSettings", "settings", "ABS_SERVER_SETTINGS",
		function(applet) applet:settingsShow() end, 21))
	-- A Home entry of its own, the way the shipped apps add theirs: the app
	-- picture replaces the stock one when it can be loaded.
	local item = meta:menuItem("audiobookshelfBrowse", "home", "ABS",
		function(applet) applet:showMenu() end, 53, nil, "hm_myApps")
	jiveMain:addItem(item)
	pcall(function()
		local image = require("jive.ui.Surface"):loadImage("applets/StandaloneRadio/ondemand_icon.png")
		if image and item.icon then
			item.icon:setValue(image)
		end
	end)

	-- Stay resident: the transport keys and the preset key listener have to exist
	-- before the first time the user opens an Audiobookshelf screen.
	appletManager:loadApplet("Audiobookshelf")
end
