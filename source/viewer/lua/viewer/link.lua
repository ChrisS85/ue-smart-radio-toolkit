-- link.lua - the connection to Radio Viewer: pictures, sounds and mistakes go out, buttons and knobs come in
local io, ipairs, loadfile, os, pairs, select, string, table, tonumber, tostring, type =
	io, ipairs, loadfile, os, pairs, select, string, table, tonumber, tostring, type
local lfs = require("lfs")
local socket = require("socket")
local files, mistakes = require("viewer.files"), require("viewer.mistakes")

local APP = os.getenv("VIEW_APP") or ""
local PICTURE, PICTURES = os.getenv("VIEW_PICTURE"), 4	-- the files that are written in turn

local link = assert(socket.connect("127.0.0.1", tonumber(os.getenv("VIEW_PORT"))))
link:setoption("tcp-nodelay", true)
local function send(...)
	local words = { ... }
	for i, word in ipairs(words) do
		words[i] = string.gsub(string.sub(tostring(word), 1, 2000), "[\r\n\t]", " ")
	end
	link:send(table.concat(words, "\t") .. "\n")
end
send("hello", os.getenv("VIEW_KEY"))

files.told = function(name, command, line)
	if line then send("command", line, name, command) end
end
mistakes.where = function(message, line) send("where", line, string.match(message, "[^\r\n]*")) end
mistakes.gone = function(line)
	send("gone", line or "")
	socket.sleep(5)	-- the viewer ends this program; without it the line could be lost with the connection
end

local write = print
print = function(...)
	local info = debug.getinfo(2, "Sl")
	if not info or not files.line(info) then return write(...) end
	local words = { ... }
	for i = 1, select("#", ...) do words[i] = tostring(words[i]) end
	send("print", table.concat(words, " "))
end


local Framework = require("jive.ui.Framework")
local Event = require("jive.ui.Event")
local Window = require("jive.ui.Window")
local ui = jive.ui

-- buttons and knobs
local KIND = { down = "EVENT_KEY_DOWN", press = "EVENT_KEY_PRESS", hold = "EVENT_KEY_HOLD", up = "EVENT_KEY_UP" }
local function take(line)
	local what, word = string.match(line, "^(%S+) (%S+)$")
	if what == "scroll" then
		Framework:pushEvent(Event:new(ui.EVENT_SCROLL, tonumber(word)))
	elseif KIND[what] and ui[word] then
		Framework:pushEvent(Event:new(ui[KIND[what]], ui[word]))
	end
end

-- a picture is written only when something was drawn
local drawn, count, second = true, 0, 0
local half	-- a line of which only the beginning has come
local function draws(class, name)
	local f = class[name]
	class[name] = function(...)
		drawn = true
		return f(...)
	end
end
draws(Window, "draw")
draws(Framework, "setVideoMode")

-- The log is a file. When it is large the viewer reads what is left of it and empties it; until then nothing may be
-- written.
local MOST = 4 * 1024 * 1024
local function emptyLog()
	if io.stdout:seek("cur") < MOST then return end
	io.stdout:seek("set", 0)
	send("full")
	link:settimeout(5)
	local line, _
	repeat
		line, _, half = link:receive("*l", half)
		if line and line ~= "emptied" then take(line) end
	until not line or line == "emptied"
end

local update = Framework.updateScreen
Framework.updateScreen = function(self)
	mistakes.beat()
	emptyLog()
	link:settimeout(0)
	local line, why
	repeat
		line, why, half = link:receive("*l", half)
		if line then take(line) end
	until not line
	link:settimeout(nil)
	if why == "closed" then os.exit(0) end	-- the viewer is gone

	update(self)
	if drawn and self.screen.surface then
		drawn = false
		count = (count + 1) % PICTURES
		self.screen.surface:saveBMP(PICTURE .. count .. ".bmp")
		send("picture", count)
	end
	if os.time() ~= second then
		second = os.time()
		send("alive")
	end
end

-- the rows of the app, in the order in which it adds them; "Now Playing" has nothing to show here
local HomeMenu = require("jive.ui.HomeMenu")
local rows = {}
local addItem = HomeMenu.addItem
HomeMenu.addItem = function(self, item, ...)
	if type(item) == "table" then
		if item.id == "appletNowPlaying" then return end
		if files.fromApp() then rows[#rows + 1] = item.id end
	end
	return addItem(self, item, ...)
end

-- selects the first of them, or the row of Home that leads to it
local function selectApp()
	local home = jiveMain:getNodeTable().home.menu
	for _, id in ipairs(rows) do
		for _ = 1, 10 do
			local item = jiveMain:getMenuItem(id)
			if not item or item.node == "home" then break end
			id = item.node
		end
		local at = home:getIdIndex(id)
		if at then return home:setSelectedIndex(at) end
	end
end

-- A file that Lua cannot read is told at once, not only when the app is opened. The Meta file has been read already.
local function readFiles(folder)
	for name in lfs.dir(folder) do
		local path = folder .. "/" .. name
		if lfs.attributes(path, "mode") == "directory" then
			if string.sub(name, 1, 1) ~= "." then readFiles(path) end
		elseif string.match(name, "%.lua$") and name ~= APP .. "Meta.lua" then
			local _, why = loadfile(path)
			why = why and string.match(why, "%.lua:(%d+: .*)$")
			if why then send("mistake", name .. ":" .. why) end
		end
	end
end

-- the Meta files of all apps have run
local loop = Framework.eventLoop
Framework.eventLoop = function(...)
	if APP ~= "" then readFiles("/usr/share/jive/applets/" .. APP) end
	selectApp()
	send("ready")
	-- the radio has no mouse; after a move of one the lists show no selected row
	Framework:addListener(ui.EVENT_MOUSE_ALL, function() return ui.EVENT_CONSUME end, -0.5)	-- before every other listener
	-- the interface waits two seconds with its first screen, or until a key (JiveMain.lua); the end of a press does nothing else
	Framework:pushEvent(Event:new(ui.EVENT_KEY_UP, ui.KEY_PRINT))
	return loop(...)
end


-- the sounds that the app asks for
local AppletManager = require("jive.AppletManager")
local call = AppletManager.callService
AppletManager.callService = function(self, service, request, ...)
	if service ~= "appSound" or type(request) ~= "table" or request.app ~= APP then
		return call(self, service, request, ...)
	end
	local copy = {}
	for key, value in pairs(request) do copy[key] = value end
	local action = tostring(request.action)
	local name = action == "play" and tostring(request.file or request.stream or action) or action
	if action == "tone" or action == "play" then
		copy.onState = function(state)
			send("sound", name, state)
			if type(request.onState) == "function" then request.onState(state) end
		end
	end
	local ok, reason = call(self, service, copy, ...)
	if not ok then send("sound", name, reason or "error") end
	return ok, reason
end
