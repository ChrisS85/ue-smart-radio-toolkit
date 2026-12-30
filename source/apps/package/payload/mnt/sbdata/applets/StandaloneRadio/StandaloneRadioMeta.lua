local oo = require("loop.simple")
local lfs = require("lfs")

local AppletMeta = require("jive.AppletMeta")
local Surface = require("jive.ui.Surface")
local string = require("string")
local pcall, require, ipairs, pairs, tostring, type = pcall, require, ipairs, pairs, tostring, type

local appletManager = appletManager
local jiveMain = jiveMain
local AUTOTEST_MARKER = "/tmp/standalone-radio-autotest"

module(...)
oo.class(_M, AppletMeta)


function jiveVersion(self)
	return 1, 1
end


function defaultSettings(self)
	return {}
end


function upgradeSettings(self, settings)
	settings = settings or {}
	settings.artworkBaseUrl = nil
	settings.forceHttp = nil
	return settings
end


-- a row with a picture of its own; without the file it has the one of its style
local function addRow(item, picture)
	jiveMain:addItem(item)
	pcall(function()
		item.icon:setValue(Surface:loadImage(picture))
	end)
	return item
end

local function folder(id, text, weight, style, picture, open)
	local item = {
		id = id, node = "home", text = text, weight = weight, iconStyle = style, windowStyle = "standalone_list",
		sound = "WINDOWSHOW", callback = function() open(appletManager:loadApplet("StandaloneRadio")) end,
	}
	jiveMain:addNode(item)
	pcall(function()
		item.icon:setValue(Surface:loadImage(picture))
	end)
	-- the rows of the apps that registered before this one
	local waiting = {}
	for _, row in pairs(jiveMain:getMenuTable()) do
		if row.node == id then
			waiting[#waiting + 1] = row
		end
	end
	for _, row in ipairs(waiting) do
		jiveMain:addItem(row)
	end
end

local function openApp(name)
	local applet = appletManager:loadApplet(name)
	if type(applet) == "table" and type(applet.menu) == "function" then
		applet:menu()
	end
end


-- custom: Live Radio and On-Demand are folders of the radio's menu, as Settings is, and everything in them is an
-- ordinary row of it: the user and other apps can move and hide them, and add their own. The order is the
-- weight's: 10, 20, 30 and so on, with room between.
local function addMenu(meta)
	folder("standaloneRadio", meta:string("STANDALONE_RADIO"), 45, "hm_appletNowPlaying", "applets/SiriusXM/liveradio_icon.png",
		function(applet) applet:menu() end)
	for _, row in ipairs({
		{ "liveRadioStations", "STANDALONE_RADIO_USER_STATIONS", 10, "mystations_icon.png",
			function(applet) applet:userStationsMenu() end },
		{ "liveRadioTuneIn", "STANDALONE_RADIO_TUNEIN", 40, "tunein_icon.png", function(applet) applet:tuneInMenu() end },
		{ "liveRadioBrowser", "STANDALONE_RADIO_BROWSER", 50, "radiobrowser_icon.png",
			function(applet) applet:radioBrowserMenu() end },
		{ "liveRadioFeeds", "STANDALONE_RADIO_RADIOFEEDS", 60, "radiofeeds_icon.png",
			function(applet) applet:radioFeedsMenu(applet.radioFeeds:rootUrl(), applet:string("STANDALONE_RADIO_RADIOFEEDS")) end },
	}) do
		local id, text, weight, picture, open = row[1], row[2], row[3], row[4], row[5]
		addRow(meta:menuItem(id, "standaloneRadio", text, function(applet)
			applet:openRow(id, function() open(applet) end)
		end, weight, nil, "hm_myApps"), "applets/SiriusXM/" .. picture).sound = "SELECT"
	end
	if appletManager:hasApplet("SiriusXM") then
		addRow(meta:menuItem("liveRadioSiriusXM", "standaloneRadio", "SiriusXM", function(applet)
			applet:openRow("SiriusXM", function() openApp("SiriusXM") end)
		end, 70, nil, "hm_myApps"), "applets/SiriusXM/sxm_icon.png")
	end
	folder("onDemand", meta:string("STANDALONE_RADIO_ON_DEMAND"), 46, "hm_myApps", "applets/StandaloneRadio/ondemand_icon.png",
		function(applet) applet:onDemandMenu() end)
	for i, app in ipairs({ "LiveOne", "Pandora", "SoundCloud", "Bandcamp" }) do
		if appletManager:hasApplet(app) then
			addRow(meta:menuItem("onDemand" .. app, "onDemand", app, function() openApp(app) end, 10 * i, nil, "hm_myApps"),
				"applets/" .. app .. "/" .. string.lower(app) .. "_icon.png")
		end
	end
end


function registerApplet(meta)
	-- asked by the firmware's source chooser before it connects to a library (StandaloneRadioApplet.lua)
	meta:registerService("standaloneRadioRelease")
	-- An error in the menu must not keep the presets and the player, below, from starting.
	local ok, problem = pcall(addMenu, meta)
	if not ok then
		log:error("StandaloneRadio: the menu: ", tostring(problem))
	end
	-- Those five applets still put an entry of their own on Home when they register (their files are unchanged, and with
	-- another Standalone Radio they keep it); the entries are taken off Home here, now for the applets registered before
	-- this one, and again once the interface runs, when every applet has registered.
	pcall(function()
		local function tidy()
			for _, id in ipairs({ "liveOne", "pandora", "soundCloud", "bandcamp", "siriusXM" }) do
				pcall(function()
					jiveMain:removeItemById(id)
				end)
			end
		end
		tidy()
		local later = require("jive.ui.Timer")(1000, function()
			meta.layoutTimer = nil
			tidy()
		end, true)
		later:start()
		meta.layoutTimer = later
	end)

	-- Stock SqueezePlay leaves the powered-off screensaver disabled. Give the
	-- standalone radio a useful power-off display without replacing a choice
	-- the owner has already made in ScreenSavers settings.
	local screenSavers = appletManager:loadApplet("ScreenSavers")
	local screenSaverSettings = screenSavers and screenSavers:getSettings()
	if screenSaverSettings and (not screenSaverSettings.whenOff or screenSaverSettings.whenOff == "false:false") then
		screenSaverSettings.whenOff = "Clock:openDetailedClock"
		screenSavers:setSettings(screenSaverSettings)
		screenSavers:storeSettings()
	end
	-- custom: the app of a chosen screensaver was removed: the radio's own one again. Without this, a radio that is
	-- switched off shows no clock.
	for when, own in pairs({ whenOff = "Clock:openDetailedClockBlack", whenStopped = "false:false", whenPlaying = "NowPlaying:openScreensaver" }) do
		local app = screenSaverSettings and string.match(tostring(screenSaverSettings[when]), "^([^:]+):")
		if app and app ~= "false" and not appletManager:hasApplet(app) then
			log:warn("StandaloneRadio: the screensaver ", app, " is not on the radio any more")
			screenSaverSettings[when] = own
			screenSavers:setSettings(screenSaverSettings)
			screenSavers:storeSettings()
		end
	end

	-- This is a standalone radio, so its physical preset/transport controls are
	-- active immediately after boot rather than only after opening its menu.
	local applet = appletManager:loadApplet("StandaloneRadio")
	-- custom: the service appSound, the sound function for other people's apps (Sound.lua, read at its first call).
	-- The service calls the applet by this name.
	applet.appSound = function(_, request)
		return require("applets.StandaloneRadio.Sound").request(request)
	end
	meta:registerService("appSound")
	applet:enableStandaloneMode()

	if lfs.attributes(AUTOTEST_MARKER, "mode") then
		applet:scheduleStartupTest()
	end
end
