-- files.lua - the radio's folders on this computer, no shell commands, and the ports of the radio's own helpers
local error, getmetatable, ipairs, pairs, string, tonumber, tostring, type = error, getmetatable, ipairs, pairs, string, tonumber, tostring, type
local debug, io, os, package = debug, io, os, package
local lfs = require("lfs")
local socket = require("socket")

local function slashes(path) return (string.gsub(path, "\\", "/")) end
local PROGRAM = slashes(os.getenv("VIEW_PROGRAM"))
local HOME    = slashes(os.getenv("SQUEEZEPLAY_HOME"))
local APP     = os.getenv("VIEW_APP") or ""
local USER    = HOME .. "/userpath"

local M = { told = function() end }	-- told: set by link.lua
package.loaded["viewer.files"] = M


-- a line of the app as "KitchenTimerApplet.lua:115"; nil when `info` is not a function of the app
function M.line(info)
	local file = APP ~= "" and string.match(slashes(info.source), "userpath/applets/" .. APP .. "/(.+)$")
	return file and file .. ":" .. info.currentline
end

-- the same for the function that called the one that asks
local function caller()
	local level = 3
	local info = debug.getinfo(level, "Sl")
	while info and info.what == "tail" do
		level = level + 1
		info = debug.getinfo(level, "Sl")
	end
	return info and M.line(info)
end

-- whether a function of the app is on the way to here
function M.fromApp()
	local level = 3
	local info = debug.getinfo(level, "Sl")
	while info and not M.line(info) do
		level = level + 1
		info = debug.getinfo(level, "Sl")
	end
	return info ~= nil
end


-- a path of the radio as a path of this computer; every other path stays as it is
local function below(path, folder)
	if string.sub(path, 1, #folder) ~= folder then return end
	local rest = string.sub(path, #folder + 1)
	return (rest == "" or string.sub(rest, 1, 1) == "/") and rest or nil
end
local function place(path)
	if type(path) ~= "string" or string.sub(path, 1, 1) ~= "/" or string.sub(path, 1, 2) == "//" then return path end
	local rest = below(path, "/etc/squeezeplay/userpath")
	if rest then return USER .. rest end
	rest = below(path, "/usr/share/jive/applets/" .. APP)
	if rest and APP ~= "" then return USER .. "/applets/" .. APP .. rest end
	rest = below(path, "/usr/share/jive/fonts")
	if rest then return PROGRAM .. "/fonts" .. rest end
	rest = below(path, "/usr/share/jive")
	if rest then return PROGRAM .. "/lua" .. rest end
	return HOME .. "/radio" .. path
end

-- Only the folder that stands for the radio is written to. Windows takes ".. " for "..", and a path ends at a zero.
local function writable(path)
	path = string.lower(slashes(tostring(path)))
	local home = string.lower(HOME) .. "/"
	return string.sub(path, 1, #home) == home and not string.find(path .. "/", "/%.%.[%. ]*/") and not string.find(path, "%z")
end
local function refused(path) return nil, tostring(path) .. ": Permission denied", 13 end

local open, lines = io.open, io.lines
local function opened(path, mode)
	if type(path) == "number" then path = tostring(path) end
	if type(path) ~= "string" then return open(path) end	-- an error, as on the radio
	local here = place(path)
	local kind = string.match(mode == nil and "r" or tostring(mode), "^[rwa]")
	if not kind then return nil, path .. ": Invalid argument", 22 end
	if string.find(mode or "r", "+", 1, true) then kind = kind .. "+" end
	if kind ~= "r" and not writable(here) then return refused(path) end
	-- "b": Linux changes no line ends. No other letter goes on: Windows knows some that delete the file.
	local file, why, number = open(here, kind .. "b")
	if file then return file end
	return nil, path .. string.sub(why, #here + 1), number	-- the message names the path that was asked for
end
io.open = function(path, mode) return opened(path, mode) end
io.lines = function(path, ...) return lines(place(path), ...) end
for name, mode in pairs({ input = "r", output = "w" }) do
	local set = io[name]
	io[name] = function(file)
		if type(file) == "string" or type(file) == "number" then
			local why
			file, why = opened(file, mode)
			if not file then error(string.format("bad argument #1 to '%s' (%s)", name, why), 2) end
		end
		return set(file)
	end
end
for _, name in ipairs({ "loadfile", "dofile" }) do
	local f = _G[name]
	_G[name] = function(path, ...) return f(place(path), ...) end
end

local remove, rename = os.remove, os.rename
os.remove = function(path)
	local here = place(path)
	if not writable(here) then return refused(path) end
	return remove(here)
end
os.rename = function(from, to)
	local old, new = place(from), place(to)
	if not writable(old) or not writable(new) then return refused(from) end
	-- as on the radio, the new file takes the place of the old one
	if lfs.attributes(old, "mode") == "file" and lfs.attributes(new, "mode") == "file" then remove(new) end
	return rename(old, new)
end
local count = 0
os.tmpname = function()
	count = count + 1
	return string.format("/tmp/lua_%d_%d", os.time(), count)
end
-- Windows would make it in the first folder of the drive; "D" deletes it when it is closed
io.tmpfile = function() return open(place(os.tmpname()), "w+bD") end

local attributes, dir, mkdir, rmdir, touch = lfs.attributes, lfs.dir, lfs.mkdir, lfs.rmdir, lfs.touch
lfs.attributes = function(path, ...) return attributes(place(path), ...) end
lfs.dir = function(path) return dir(place(path)) end
lfs.mkdir = function(path)
	local here = place(path)
	if not writable(here) then return refused(path) end
	return mkdir(here)
end
lfs.rmdir = function(path)
	local here = place(path)
	if not writable(here) then return refused(path) end
	return rmdir(here)
end
lfs.touch = function(path, ...)
	local here = place(path)
	if not writable(here) then return refused(path) end
	return touch(here, ...)
end
lfs.chdir = refused

-- SqueezePlay's own functions that write a file
local ui, System = jive.ui, jive.System
System.atomicWrite = function(_, path, text)
	local file, why = opened(path .. ".new", "w")
	if not file then error("fopen:" .. string.match(why, "[^:]*$"), 2) end
	file:write(text)
	file:close()
	local ok
	ok, why = os.rename(path .. ".new", path)
	if not ok then error("rename:" .. string.match(why, "[^:]*$"), 2) end
end
local saveBMP = ui.Surface.saveBMP
ui.Surface.saveBMP = function(self, path)
	local here = place(path)
	return writable(here) and saveBMP(self, here) or -1
end

-- a library of Windows can do anything: the ones beside SqueezePlay are loaded, and no other
package.loadlib = nil
local cpath = package.cpath
for i = 3, 4 do
	local load = package.loaders[i]
	package.loaders[i] = function(name)
		if string.find(name, "[/\\:]") then return end
		package.cpath = cpath
		return load(name)
	end
end

local function makeFolders(path)
	local at = HOME
	for part in string.gmatch(string.sub(path, #HOME + 1), "[^/]+") do
		at = at .. "/" .. part
		if not attributes(at, "mode") then mkdir(at) end
	end
	return attributes(at, "mode") == "directory"
end
for _, path in ipairs({ "/tmp", "/etc/squeezeplay/userpath", "/mnt/storage" }) do makeFolders(place(path)) end


-- The commands are for the radio's Linux. None runs here: "mkdir" and the search for an address are answered, every
-- other one fails.
os.execute = function(command)
	if command == nil then return 1 end
	command = tostring(command)
	local folders = string.match(command, "^%s*mkdir%s+([^;&|<>$`*?]+)$")
	if folders then
		local good = true
		for path in string.gmatch(folders, "%S+") do
			path = string.gsub(path, "['\"]", "")
			if string.sub(path, 1, 1) ~= "-" then
				local here = place(path)
				good = writable(here) and makeFolders(here) and good
			end
		end
		return good and 0 or 256
	end
	M.told("os.execute", command, caller())
	return 32512	-- the radio's answer for a command that it does not find
end
io.popen = function(command)
	command = tostring(command)
	local host = string.match(command, "^nslookup ([%w%.%-]+)")
	local ip = host and socket.dns.toip(host)
	if not host then M.told("io.popen", command, caller()) end

	local text = ip and "Name: " .. host .. "\nAddress: " .. ip .. "\n" or ""
	local file = {}
	function file:read(form)
		local part
		if form == "*a" then
			part, text = text, ""
		elseif text ~= "" then
			part, text = string.match(text, "^([^\n]*)\n?(.*)$")
		end
		return part
	end
	function file:lines() return function() return file:read("*l") end end
	function file:write() end
	function file:setvbuf() return true end
	function file:flush() return true end
	function file:close() return true end
	return file
end


-- The radio's https helper waits at port 8765; here the viewer does its work, at a port of its own. The player feeds a
-- sound file of an app through a connection to port 9, on which nothing is sent: that one is the viewer's too.
local PORTS = { [8765] = tonumber(os.getenv("VIEW_HTTPS")), [9] = tonumber(os.getenv("VIEW_SILENT")) }
local HERE = { ["127.0.0.1"] = true, localhost = true, [2130706433] = true }
local function redirect(class)
	local connect = class.connect
	class.connect = function(self, host, port, ...)
		return connect(self, host, HERE[host] and PORTS[tonumber(port)] or port, ...)
	end
end
local tcp = socket.tcp()
redirect(getmetatable(tcp).__index)
tcp:close()
redirect(require("squeezeplay.stream"))

-- the search for music servers and players stays inside: nothing goes into the network of this computer
local SEARCH = { [3483] = true, [17784] = true }
local udp = socket.udp()
local class = getmetatable(udp).__index
udp:close()
local sendto, setsockname = class.sendto, class.setsockname
class.sendto = function(self, data, host, port)
	if SEARCH[tonumber(port)] then return #data end
	return sendto(self, data, host, port)
end
class.setsockname = function(self, host, port)
	if SEARCH[tonumber(port)] then return 1 end
	return setsockname(self, host, port)
end

return M
