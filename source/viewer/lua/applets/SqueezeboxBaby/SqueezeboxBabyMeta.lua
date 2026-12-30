-- SqueezeboxBabyMeta.lua - stands in for the radio's hardware inside desktop SqueezePlay: what the radio is and can do, and its sound
local ipairs        = ipairs
local oo            = require("loop.simple")
local AppletMeta    = require("jive.AppletMeta")
local LocalPlayer   = require("jive.slim.LocalPlayer")
local SlimServer    = require("jive.slim.SlimServer")
local System        = require("jive.System")
local Decode        = require("squeezeplay.decode")
local Sample        = require("squeezeplay.sample")
local appletManager = appletManager
local jiveMain      = jiveMain
local jnt           = jnt

module(...)
oo.class(_M, AppletMeta)

function jiveVersion(meta)
	return 1, 1
end

function defaultSettings(meta)
	return {}
end

function registerApplet(meta)
	jnt:setArpEnabled(false)
	System:init({ macAddress = "02:00:00:00:00:01", uuid = "00112233445566778899aabbccddeeff", machine = "baby", revision = 7 })
	System:setCapabilities({ ir = 1, coreKeys = 1, presetKeys = 1, alarmKey = 1, powerKey = 1, muteKey = 1, volumeKnob = 1,
		audioByDefault = 1, wiredNetworking = 1, batteryCapable = 1 })
	LocalPlayer:setDeviceType("baby", "Squeezebox Radio")
	SlimServer:setMinimumVersion("7.4")
	Decode:open({ alsaPlaybackDevice = "default", alsaPlaybackBufferTime = 100000, alsaPlaybackPeriodCount = 4,
		alsaSampleSize = 16, alsaFlags = 2 })
	Sample:setEffectAttenuation(Sample.MAXVOLUME / 25)
	jnt:setSNHostname("127.0.0.1")
	appletManager:addDefaultSetting("Playback", "enableAudio", 1)
	appletManager:addDefaultSetting("ScreenSavers", "whenStopped", "false:false")
	appletManager:addDefaultSetting("ScreenSavers", "whenOff", "Clock:openDetailedClockBlack")
	appletManager:addDefaultSetting("CustomizeHomeMenu", "_nodes", {})	-- its own row menu asks for it
	jiveMain:setDefaultSkin("QVGAlandscapeSkin")
	for _, service in ipairs({ "getBrightness", "setBrightness", "getWakeupAlarm", "setWakeupAlarm", "getDefaultWallpaper",
		"performHalfDuplexBugTest", "poweroff", "lowBattery", "lowBatteryCancel", "isBatteryLow", "reboot",
		"wasLastShutdownUnclean", "isLineInConnected", "overrideAudioEndpoint" }) do
		meta:registerService(service)
	end
	appletManager:loadApplet("SqueezeboxBaby")
end
