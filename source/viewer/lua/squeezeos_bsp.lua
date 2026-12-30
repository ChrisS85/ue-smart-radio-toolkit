-- squeezeos_bsp.lua - stands in for the radio's hardware library
local zone = "America/New_York"
return {
	getTimezone = function() return zone end,
	setTimezone = function(name) zone = name return true end,
	kill = function() return -1 end,
}
