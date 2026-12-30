-- dates.lua - os.date as on the radio: Windows ends the program at a form it does not know, such as %e or %-I
local date, time, type, tonumber = os.date, os.time, type, tonumber
local math, string = math, string

local KNOWN = "^[aAbBcdHIjmMpSUwWxXyYZ]$"

local function two(number) return string.format("%02d", number) end
local function wide(number) return string.format("%2d", number) end

-- the number of the week and its year, as %V and %G give them
local function week(at, utc)
	local weekday = (date(utc .. "*t", at).wday + 5) % 7	-- Monday is 0
	local thursday = date(utc .. "*t", at + (3 - weekday) * 86400)
	return math.floor((thursday.yday - 1) / 7) + 1, thursday.year
end

local EXTRA = {
	C = function(t) return two(math.floor(t.year / 100)) end,
	D = "%m/%d/%y",
	e = function(t) return wide(t.day) end,
	F = "%Y-%m-%d",
	g = function(_, at, utc) local _, year = week(at, utc) return two(year % 100) end,
	G = function(_, at, utc) local _, year = week(at, utc) return string.format("%d", year) end,
	h = "%b",
	k = function(t) return wide(t.hour) end,
	l = function(t) return wide((t.hour + 11) % 12 + 1) end,
	n = function() return "\n" end,
	P = function(t) return t.hour < 12 and "am" or "pm" end,
	r = "%I:%M:%S %p",
	R = "%H:%M",
	s = function(_, at) return string.format("%d", at) end,
	t = function() return "\t" end,
	T = "%H:%M:%S",
	u = function(t) return string.format("%d", (t.wday + 5) % 7 + 1) end,
	V = function(_, at, utc) local number = week(at, utc) return two(number) end,
	z = function(_, at)
		local utc = date("!*t", at)
		utc.isdst = date("*t", at).isdst
		local minutes = math.floor((at - time(utc)) / 60)
		local size = math.abs(minutes)
		return (minutes < 0 and "-" or "+") .. two(math.floor(size / 60)) .. two(size % 60)
	end,
	["%"] = function() return "%" end,
}

local function part(utc, flag, letter, at)
	local text
	local extra = EXTRA[letter]
	if string.find(letter, KNOWN) then
		text = date(utc .. "%" .. letter, at)
	elseif type(extra) == "string" then
		text = os.date(utc .. extra, at)
	elseif extra then
		text = extra(date(utc .. "*t", at), at, utc)
	else
		return "%" .. flag .. letter
	end
	if flag == "-" then
		text = string.gsub(text, "^[0 ]+(.)", "%1")
	elseif flag == "_" then
		text = string.gsub(text, "^0(.)", " %1")
	elseif flag == "0" then
		text = string.gsub(text, "^ ", "0")
	elseif flag == "^" then
		text = string.upper(text)
	end
	return text
end

os.date = function(form, at)
	if type(form) ~= "string" then return date(form, at) end
	at = at == nil and time() or tonumber(at) or time()
	local utc, rest = string.match(form, "^(!?)(.*)$")
	if string.sub(rest, 1, 2) == "*t" then return date(form, at) end
	return (string.gsub(rest, "%%([-_0^#]?)[EO]?(.?)", function(flag, letter) return part(utc, flag, letter, at) end))
end
