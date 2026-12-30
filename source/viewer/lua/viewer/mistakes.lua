-- mistakes.lua - finds the line of the app behind an error, and ends what never comes back
local coroutine, debug, error, os, select, string, type, unpack, xpcall =
	coroutine, debug, error, os, select, string, type, unpack, xpcall
local files = require("viewer.files")

local M = { where = function() end, gone = function() end }	-- set by link.lua
package.loaded["viewer.mistakes"] = M


-- the first line of the app on the way to here, or on the way to where `thread` stands
local function appLine(thread)
	local level = thread and 0 or 2
	while true do
		local info
		if thread then info = debug.getinfo(thread, level, "Sl") else info = debug.getinfo(level, "Sl") end
		if not info then return end
		local line = files.line(info)
		if line then return line end
		level = level + 1
	end
end

local function note(message, thread)
	local line = type(message) == "string" and appLine(thread)
	if line then M.where(message, line) end
	return message
end

local traceback = debug.traceback
debug.traceback = function(...)
	local first, second = ...
	if type(first) == "thread" then note(second, first) else note(first) end
	return traceback(...)
end
function pcall(f, ...)
	local n, arguments = select("#", ...), { ... }
	return xpcall(function() return f(unpack(arguments, 1, n)) end, note)
end


-- The radio starts again when an app keeps it busy for 10 seconds or more. Here the function that does it gets an
-- error; what goes on after that ends the program.
local LIMIT, STEP = 10, 1000000	-- seconds, instructions of Lua
local clock = os.clock
local beat, steps, errors = clock(), 0, 0
function M.beat() beat, steps, errors = clock(), 0, 0 end

local function look()
	steps = steps + 1
	if clock() - beat < LIMIT or steps < 50 then return end	-- 50: not after the computer has slept
	errors = errors + 1
	local line = appLine()
	if errors > 20 then
		M.gone(line)
		os.exit(1)
	end
	error((line and line .. ": " or "") .. "busy for 10 seconds", 0)
end
debug.sethook(look, "", STEP)

-- a hook belongs to one coroutine
local create, resume = coroutine.create, coroutine.resume
coroutine.create = function(f)
	local thread = create(f)
	debug.sethook(thread, look, "", STEP)
	return thread
end
local function answer(ok, ...)
	if not ok then error((...), 0) end
	return ...
end
coroutine.wrap = function(f)
	local thread = coroutine.create(f)
	return function(...) return answer(resume(thread, ...)) end
end

return M
