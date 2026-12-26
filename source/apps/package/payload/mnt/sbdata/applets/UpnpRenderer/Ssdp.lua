--[[ SSDP responder for the UPnP renderer.

Why this is done in Lua on a kernel with no CONFIG_IP_MULTICAST: this Radio does
receive group traffic without joining a group. Its mDNS responder proves it (it
answers queries sent to 224.0.0.251 while IP_ADD_MEMBERSHIP is refused), because
the Wi-Fi chip and the kernel hand datagrams addressed to a bound 0.0.0.0 port up
to the socket. So the responder below binds 0.0.0.0:1900, answers M-SEARCH with a
unicast reply and announces itself to 239.255.255.250:1900. The membership call
is still attempted once, and its refusal is logged: on a kernel that does allow
it, joining is what makes the same code portable.

Everything is polled from a Timer with a zero-timeout socket, so nothing blocks
the interface.
--]]

local setmetatable, tostring, tonumber, pcall, pairs, ipairs, type, os = setmetatable, tostring, tonumber, pcall, pairs, ipairs, type, os
local string = require("string")
local socket = require("socket")
local Timer = require("jive.ui.Timer")

module(...)

local GROUP, PORT = "239.255.255.250", 1900
local MAX_AGE = 1800

local Ssdp = {}
Ssdp.__index = Ssdp

-- the description types this renderer answers for
function Ssdp:types()
	local types = {
		"upnp:rootdevice",
		"uuid:" .. self.uuid,
		"urn:schemas-upnp-org:device:MediaRenderer:1",
	}
	for _, service in ipairs(self.services or {}) do
		types[#types + 1] = service
	end
	return types
end


local function dateHeader()
	return os.date("!%a, %d %b %Y %H:%M:%S GMT")
end


function Ssdp:_location()
	-- the address is looked up per announcement: a Wi-Fi restart makes a new one
	local address = self.addressOf and self.addressOf() or self.address
	if not address or address == "?" then address = self.address end
	return "http://" .. tostring(address) .. ":" .. tostring(self.port) .. "/description.xml"
end


function Ssdp:_alive(nt)
	local location = self:_location()
	if not location or location == "?" then return end
	local usn = (nt == "uuid:" .. self.uuid) and nt or (nt .. "::uuid:" .. self.uuid)
	return "NOTIFY * HTTP/1.1\r\n" ..
		"HOST: " .. GROUP .. ":" .. PORT .. "\r\n" ..
		"CACHE-CONTROL: max-age=" .. MAX_AGE .. "\r\n" ..
		"LOCATION: " .. location .. "\r\n" ..
		"SERVER: " .. self.server .. "\r\n" ..
		"NT: " .. nt .. "\r\n" ..
		"NTS: ssdp:alive\r\n" ..
		"USN: " .. usn .. "\r\n" ..
		"BOOTID.UPNP.ORG: " .. tostring(self.bootId) .. "\r\n" ..
		"CONFIGID.UPNP.ORG: 1\r\n\r\n"
end


function Ssdp:_byebye(nt)
	local usn = (nt == "uuid:" .. self.uuid) and nt or (nt .. "::uuid:" .. self.uuid)
	return "NOTIFY * HTTP/1.1\r\n" ..
		"HOST: " .. GROUP .. ":" .. PORT .. "\r\n" ..
		"NT: " .. nt .. "\r\n" ..
		"NTS: ssdp:byebye\r\n" ..
		"USN: " .. usn .. "\r\n" ..
		"BOOTID.UPNP.ORG: " .. tostring(self.bootId) .. "\r\n\r\n"
end


-- one M-SEARCH answered
function Ssdp:_answer(st, peer, peerPort)
	local usn
	if st == "ssdp:all" then
		-- a search for everything is answered once per type by most devices; one
		-- answer for the device itself is enough for a control point to find it
		st = "urn:schemas-upnp-org:device:MediaRenderer:1"
	end
	if st == "uuid:" .. self.uuid then usn = st else usn = st .. "::uuid:" .. self.uuid end
	return "HTTP/1.1 200 OK\r\n" ..
		"CACHE-CONTROL: max-age=" .. MAX_AGE .. "\r\n" ..
		"DATE: " .. dateHeader() .. "\r\n" ..
		"EXT:\r\n" ..
		"LOCATION: " .. self:_location() .. "\r\n" ..
		"SERVER: " .. self.server .. "\r\n" ..
		"ST: " .. st .. "\r\n" ..
		"USN: " .. usn .. "\r\n" ..
		"BOOTID.UPNP.ORG: " .. tostring(self.bootId) .. "\r\n" ..
		"CONFIGID.UPNP.ORG: 1\r\n\r\n"
end


function Ssdp:_wanted(st)
	if not st or st == "" then return nil end
	if st == "ssdp:all" then return st end
	for _, mine in ipairs(self:types()) do
		if mine == st then return st end
	end
	return nil
end


function Ssdp:_handle(data, peer, peerPort)
	if type(data) ~= "string" or string.sub(data, 1, 8) ~= "M-SEARCH" then return end
	local headers = {}
	for line in string.gmatch(data, "([^\r\n]+)") do
		local name, value = string.match(line, "^([%w%-_]+):%s*(.-)%s*$")
		if name then headers[string.lower(name)] = value end
	end
	local st = headers.st
	if string.lower(tostring(headers.man or "")) ~= '"ssdp:discover"' then return end
	local wanted = self:_wanted(st)
	if not wanted then return end
	local reply = self:_answer(wanted, peer, peerPort)
	if not reply then return end
	local sent, err = self.udp:sendto(reply, peer, peerPort)
	if not sent then
		self.log:warn("SSDP: reply to ", tostring(peer), ":", tostring(peerPort), " failed: ", tostring(err))
	else
		self.log:warn("SSDP: answered M-SEARCH st=", tostring(st), " from ", tostring(peer))
	end
end


function Ssdp:poll()
	if not self.udp then return end
	for _ = 1, 32 do
		local data, peer, peerPort = self.udp:receivefrom()
		if not data then break end
		pcall(function() self:_handle(data, peer, peerPort) end)
	end
end


function Ssdp:_announce(kind)
	for _, nt in ipairs(self:types()) do
		local message = (kind == "byebye") and self:_byebye(nt) or self:_alive(nt)
		local sent, err = self.udp:sendto(message, GROUP, PORT)
		if not sent then
			self.log:warn("SSDP: ", kind, " ", nt, " failed: ", tostring(err))
		end
	end
end


function Ssdp:start()
	local udp, err = socket.udp()
	if not udp then
		self.log:warn("SSDP: no UDP socket: ", tostring(err))
		return false
	end
	udp:setoption("reuseaddr", true)
	local ok, bindErr = udp:setsockname("*", PORT)
	if not ok then
		self.log:warn("SSDP: can not listen on port ", PORT, ": ", tostring(bindErr))
		udp:close()
		return false
	end
	-- on a kernel with IP multicast this joins the group; this Radio refuses the
	-- call and receives the group's datagrams anyway, which is why the refusal is
	-- a note and not a failure
	pcall(function()
		udp:setoption("ip-add-membership", { multiaddr = GROUP, interface = "*" })
	end)
	pcall(function() udp:setoption("ip-multicast-ttl", 2) end)
	udp:settimeout(0)
	self.udp = udp
	-- Timer's third argument is "once", not "repeat": without it the timer runs
	-- for as long as the responder does, which is what a listening socket needs
	self.timer = Timer(500, function() self:poll() end)
	self.timer:start()
	-- three announcements spaced over a second, as the specification asks
	self.announced = 1
	self:_announce("alive")
	local again
	again = Timer(300, function()
		self.announced = (self.announced or 1) + 1
		if self.announced >= 3 then
			again:stop()
			self.repeatTimer = nil
		else
			self:_announce("alive")
		end
	end)
	self.repeatTimer = again
	again:start()
	-- and again well inside the advert's max-age, so a control point that started
	-- later still learns about the device
	self.keepAliveTimer = Timer(900000, function() self:_announce("alive") end)
	self.keepAliveTimer:start()
	self.log:warn("SSDP: listening on 0.0.0.0:", PORT, " as ", self.uuid)
	return true
end


function Ssdp:stop()
	pcall(function() self:_announce("byebye") end)
	if self.timer then self.timer:stop() self.timer = nil end
	if self.repeatTimer then self.repeatTimer:stop() self.repeatTimer = nil end
	if self.keepAliveTimer then self.keepAliveTimer:stop() self.keepAliveTimer = nil end
	if self.udp then pcall(function() self.udp:close() end) self.udp = nil end
end


function new(options)
	return setmetatable({
		log = options.log,
		uuid = options.uuid,
		port = options.port,
		address = options.address,
		addressOf = options.addressOf,
		services = options.services or {},
		server = options.server or "Linux/2.6.26 UPnP/1.0 SqueezePlay/9.0.2",
		bootId = tonumber(os.time()) or 1,
	}, Ssdp)
end
