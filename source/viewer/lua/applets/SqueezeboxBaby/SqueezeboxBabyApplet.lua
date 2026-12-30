-- SqueezeboxBabyApplet.lua - the services of the radio's hardware, without hardware
local type      = type
local oo        = require("loop.simple")
local Applet    = require("jive.Applet")
local Framework = require("jive.ui.Framework")

module(...)
oo.class(_M, Applet)

local brightness, alarm = 100, nil

function init(self)
	self.powerState = "ACTIVE"
	Framework:registerWakeup(function() self.powerState = "ACTIVE" end)
end

function setPowerState(self, state) self.powerState = state end
function getBrightness(self) return brightness end
function setBrightness(self, value) if type(value) == "number" then brightness = value end end
function getWakeupAlarm(self) return alarm or "none" end
function setWakeupAlarm(self, time) alarm = time end
function getDefaultWallpaper(self) return "bb_encore.png" end
function isBatteryLow(self) return false end
function wasLastShutdownUnclean(self) return false end
function isLineInConnected(self) return false end
function performHalfDuplexBugTest(self) return false end
function poweroff(self) end
function reboot(self) end
function lowBattery(self) end
function lowBatteryCancel(self) end
function overrideAudioEndpoint(self) end

-- stays in memory
function free(self) return false end
