local oo         = require("loop.simple")
local AppletMeta = require("jive.AppletMeta")
local Accounts = require("applets.Subsonic.SubsonicAccounts")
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
		port = 80,
		basePath = "/index.php/apps/music/subsonic",
		user = "",
		password = "",
		userB = "",
		passwordB = "",
		codec = "m",
		transcode = "auto",
		thresholdKB = 128,
		favoriteLists = {},
		scrobble = true,
		hideKeyInLogs = true,
	}
end

function upgradeSettings(meta, settings)
	return Accounts.upgradeSettings(settings)
end

function registerApplet(meta)
	meta:registerService("subsonicIsPlaying")
	meta:registerService("subsonicShowNowPlaying")
	meta:registerService("subsonicGetTrack")
	meta:registerService("subsonicGetStatus")
	meta:registerService("subsonicFetchCoverArt")
	meta:registerService("subsonicControl")
	meta:registerService("subsonicOpenBrowser")
	meta:registerService("subsonicOpenQueue")
	meta:registerService("subsonicPlayExternal")
	meta:registerService("subsonicSetNextExternal")
	-- Tells the native Now Playing screen that the current track was pushed by
	-- the UPnP renderer (no meaningful position, repeat or shuffle).
	meta:registerService("subsonicIsUpnp")
	-- Play one browsed song now, for a caller that already holds a song table.
	meta:registerService("subsonicPlaySong")
end

function configureApplet(meta)
	jiveMain:addItem(meta:menuItem("subsonicSettings", "settings", "SUBSONIC_SERVER_SETTINGS",
		function(applet) applet:settingsShow() end, 20))
	-- A Home entry of its own, the way the shipped apps add theirs: the app
	-- picture replaces the stock one when it can be loaded.
	local item = meta:menuItem("subsonicBrowser", "home", "SUBSONIC",
		function(applet) applet:showMenu() end, 52, nil, "hm_myApps")
	jiveMain:addItem(item)
	pcall(function()
		local image = require("jive.ui.Surface"):loadImage("applets/StandaloneRadio/ondemand_icon.png")
		if image and item.icon then
			item.icon:setValue(image)
		end
	end)

	-- Stay resident: the transport key listeners have to exist before the first
	-- time the user opens a Subsonic screen.
	appletManager:loadApplet("Subsonic")
end
