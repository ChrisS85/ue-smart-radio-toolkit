--[[
UPnP / DLNA MediaRenderer for the Squeezebox Radio.

Discovery runs here too: Ssdp.lua answers M-SEARCH and announces the device to
239.255.255.250:1900 from this applet. That works although the kernel is built
without CONFIG_IP_MULTICAST and refuses IP_ADD_MEMBERSHIP -- this Radio does
receive and send group traffic without joining, as its own mDNS responder shows.
An external ssdp_proxy.py is no longer needed (it is kept in the SqueezePlay fork
for devices that really cannot). Everything else is plain unicast HTTP:

  * the device description and the three service descriptions (SCPD),
  * SOAP control: AVTransport, RenderingControl, ConnectionManager,
  * GENA event subscriptions (state changes are pushed to the controller).

Playback is its own: the applet builds a station table from the track a
controller hands over and plays it on Standalone Radio (radio:_playStation,
the radio's own decoder and Now Playing screen), the way the shipped source
applets do. UpnpPlayback.lua owns the transport state, the natural-end
advance to the next URI and pause/resume/restart. Nothing here calls the
Subsonic applet; when a Subsonic applet happens to be loaded its optional
metadata services fill in a missing length or cover art (see UpnpPlayback).
--]]

local oo          = require("loop.simple")
local string      = require("string")
local table       = require("table")
local math        = require("math")
local os          = require("os")
local socket      = require("socket")
local ltn12       = require("ltn12")

local Applet      = require("jive.Applet")
local Framework   = require("jive.ui.Framework")
local Window      = require("jive.ui.Window")
local SimpleMenu  = require("jive.ui.SimpleMenu")
local Timer       = require("jive.ui.Timer")
local Socket      = require("jive.net.Socket")
local RequestHttp = require("jive.net.RequestHttp")
local SocketHttp  = require("jive.net.SocketHttp")
local Player      = require("jive.slim.Player")

local Ssdp        = require("applets.UpnpRenderer.Ssdp")
local UpnpPlayback = require("applets.UpnpRenderer.UpnpPlayback")

local log         = require("jive.utils.log").logger("applet.UpnpRenderer")

local jnt, appletManager, jiveMain = jnt, appletManager, jiveMain
local pairs, ipairs, tostring, tonumber, type, pcall = pairs, ipairs, tostring, tonumber, type, pcall
local setmetatable = setmetatable

module(..., Framework.constants)
oo.class(_M, Applet)


-- ------------------------------------------------------------------ constants

local SERVER_HEADER = "Linux/2.6 UPnP/1.0 SqueezePlay-UPnP/1.0"
local MAX_HEADER, MAX_BODY, MAX_CONNECTIONS = 16 * 1024, 512 * 1024, 32
local SUBSCRIPTION_SECONDS = 1800

local DEVICE_TYPE = "urn:schemas-upnp-org:device:MediaRenderer:1"

-- declared here because makeTrack uses it long before the body below; a local
-- defined after its use resolves to a global and fails at runtime
local transportUrl

local SERVICES = {
	{ name = "AVTransport", type = "urn:schemas-upnp-org:service:AVTransport:1",
	  id = "urn:upnp-org:serviceId:AVTransport" },
	{ name = "RenderingControl", type = "urn:schemas-upnp-org:service:RenderingControl:1",
	  id = "urn:upnp-org:serviceId:RenderingControl" },
	{ name = "ConnectionManager", type = "urn:schemas-upnp-org:service:ConnectionManager:1",
	  id = "urn:upnp-org:serviceId:ConnectionManager" },
}
local SERVICE_BY_NAME = {}
for _, service in ipairs(SERVICES) do
	service.scpd = "/" .. service.name .. "/scpd.xml"
	service.control = "/" .. service.name .. "/control"
	service.event = "/" .. service.name .. "/event"
	SERVICE_BY_NAME[service.name] = service
end

-- formats the Radio can decode (see UpnpPlayback's codec table for the mapping to decoders)
local SINK_PROTOCOLS = table.concat({
	"http-get:*:audio/mpeg:*", "http-get:*:audio/mp3:*", "http-get:*:audio/flac:*",
	"http-get:*:audio/x-flac:*", "http-get:*:audio/wav:*", "http-get:*:audio/x-wav:*",
	"http-get:*:audio/aac:*", "http-get:*:audio/mp4:*", "http-get:*:audio/x-m4a:*",
	"http-get:*:audio/ogg:*", "http-get:*:application/ogg:*",
}, ",")

local STATUS_TEXT = {
	[200] = "OK", [400] = "Bad Request", [404] = "Not Found", [405] = "Method Not Allowed",
	[411] = "Length Required", [412] = "Precondition Failed", [413] = "Payload Too Large",
	[431] = "Request Header Fields Too Large", [500] = "Internal Server Error",
}

local UPNP_ERRORS = {
	[401] = "Invalid Action", [402] = "Invalid Args", [501] = "Action Failed",
	[701] = "Transition not available", [702] = "No contents", [710] = "Seek mode not supported",
	[711] = "Illegal seek target", [712] = "Play mode not supported", [714] = "Illegal MIME-type",
	[716] = "Resource not found", [718] = "Invalid InstanceID",
}


-- ------------------------------------------------------------------ small helpers

local function xmlEscape(value)
	return (string.gsub(tostring(value == nil and "" or value), "[&<>\"']", {
		["&"] = "&amp;", ["<"] = "&lt;", [">"] = "&gt;", ['"'] = "&quot;", ["'"] = "&apos;",
	}))
end

local function utf8char(n)
	if n < 0x80 then
		return string.char(n)
	elseif n < 0x800 then
		return string.char(0xC0 + math.floor(n / 64), 0x80 + n % 64)
	elseif n < 0x10000 then
		return string.char(0xE0 + math.floor(n / 4096), 0x80 + math.floor(n / 64) % 64, 0x80 + n % 64)
	end
	return string.char(0xF0 + math.floor(n / 262144), 0x80 + math.floor(n / 4096) % 64,
		0x80 + math.floor(n / 64) % 64, 0x80 + n % 64)
end

local function xmlUnescape(value)
	value = string.gsub(value, "&#[xX](%x+);", function(hex) return utf8char(tonumber(hex, 16)) end)
	value = string.gsub(value, "&#(%d+);", function(dec) return utf8char(tonumber(dec)) end)
	value = string.gsub(value, "&lt;", "<")
	value = string.gsub(value, "&gt;", ">")
	value = string.gsub(value, "&quot;", '"')
	value = string.gsub(value, "&apos;", "'")
	return (string.gsub(value, "&amp;", "&"))
end

local function formatTime(seconds)
	seconds = math.max(0, math.floor(tonumber(seconds) or 0))
	return string.format("%d:%02d:%02d", math.floor(seconds / 3600), math.floor(seconds / 60) % 60, seconds % 60)
end

local function parseTime(text)
	local h, m, s = string.match(text or "", "^%s*(%d+):(%d+):(%d+)")
	if h then return tonumber(h) * 3600 + tonumber(m) * 60 + tonumber(s) end
	return nil
end

local seeded = false
local function newUuid()
	if not seeded then
		math.randomseed(os.time() + math.floor(Framework:getTicks() or 0))
		seeded = true
	end
	local template = "xxxxxxxx-xxxx-4xxx-yxxx-xxxxxxxxxxxx"
	return (string.gsub(template, "[xy]", function(c)
		local v = c == "x" and math.random(0, 15) or math.random(8, 11)
		return string.format("%x", v)
	end))
end

local function text(self, token)
	local value = self:string(token)
	if type(value) == "table" then return value.str or token end
	return value
end

local function copyTrack(track)
	local copy = {}
	for key, value in pairs(track or {}) do copy[key] = value end
	return copy
end

local function localAddress()
	local udp = socket.udp and socket.udp()
	local address
	if udp then
		-- "connecting" a UDP socket sends nothing, it only picks the outgoing interface
		if udp:setpeername("192.0.2.1", 9) then
			address = udp:getsockname()
		end
		udp:close()
	end
	if not address or address == "0.0.0.0" then return "?" end
	return address
end

local function fileNameOf(url)
	local name = string.match(url or "", "([^/?]+)%?[^/]*$") or string.match(url or "", "([^/]+)$") or url or ""
	return name
end


-- ------------------------------------------------------------------ DIDL-Lite

local function didlAttribute(attributes, name)
	return string.match(attributes or "", name .. '%s*=%s*"([^"]*)"')
end

-- Reads title, artist, album, cover art, duration and MIME type from the metadata
-- a control point sends with SetAVTransportURI. Anything missing stays nil.
local function parseDidl(didl, url)
	local info = {}
	if type(didl) ~= "string" or not string.find(didl, "<", 1, true) then return info end
	local item = string.match(didl, "<item[^>]*>(.-)</item>") or didl

	local function tag(name)
		local value = string.match(item, "<" .. name .. "[^>]*>(.-)</" .. name .. ">")
		if value then
			value = xmlUnescape((string.gsub(value, "^%s+", "")))
			value = string.gsub(value, "%s+$", "")
			if value ~= "" then return value end
		end
	end

	info.title = tag("dc:title")
	info.artist = tag("upnp:artist") or tag("dc:creator")
	info.album = tag("upnp:album")
	info.artworkUrl = tag("upnp:albumArtURI")

	local chosen
	for attributes, content in string.gmatch(item, "<res([^>]*)>(.-)</res>") do
		local resource = xmlUnescape(content)
		if not chosen or resource == url then
			chosen = { attributes = attributes }
			if resource == url then break end
		end
	end
	if chosen then
		info.duration = parseTime(didlAttribute(chosen.attributes, "duration"))
		local protocolInfo = didlAttribute(chosen.attributes, "protocolInfo")
		info.mime = protocolInfo and string.match(protocolInfo, "^[^:]*:[^:]*:([^:]*):")
		if info.mime == "*" or info.mime == "" then info.mime = nil end
	end
	return info
end

local function buildDidl(track)
	return '<DIDL-Lite xmlns="urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/" ' ..
		'xmlns:dc="http://purl.org/dc/elements/1.1/" ' ..
		'xmlns:upnp="urn:schemas-upnp-org:metadata-1-0/upnp/">' ..
		'<item id="0" parentID="-1" restricted="1">' ..
		"<dc:title>" .. xmlEscape(track.title or "") .. "</dc:title>" ..
		(track.artist and ("<upnp:artist>" .. xmlEscape(track.artist) .. "</upnp:artist>") or "") ..
		(track.album and ("<upnp:album>" .. xmlEscape(track.album) .. "</upnp:album>") or "") ..
		(track.artworkUrl and ("<upnp:albumArtURI>" .. xmlEscape(track.artworkUrl) .. "</upnp:albumArtURI>") or "") ..
		"<upnp:class>object.item.audioItem.musicTrack</upnp:class>" ..
		"<res protocolInfo=\"http-get:*:" .. xmlEscape(track.mime or "audio/mpeg") .. ":*\"" ..
		((track.duration or 0) > 0 and (' duration="' .. formatTime(track.duration) .. '"') or "") .. ">" ..
		xmlEscape(track.url or "") .. "</res></item></DIDL-Lite>"
end

-- raw PCM, WMA, Opus and video can not be decoded by the Radio
local function formatSupported(track)
	local mime = string.lower(string.match(track.mime or "", "^([^;]+)") or "")
	if mime == "" then return true end
	return not (string.find(mime, "^audio/l%d") or string.find(mime, "wma", 1, true) or
		string.find(mime, "opus", 1, true) or string.find(mime, "^video/") or string.find(mime, "^image/"))
end

-- builds the track table that UpnpPlayback plays
local function makeTrack(url, didl, session)
	local info = parseDidl(didl, url)
	local suffix = string.lower(string.match(string.match(url, "^[^?#]*") or "", "%.(%w+)$") or "")
	local track = {
		url = url,
		title = info.title or fileNameOf(url),
		artist = info.artist,
		album = info.album,
		artworkUrl = transportUrl(info.artworkUrl),
		duration = info.duration or 0,
		mime = info.mime,
		suffix = suffix ~= "" and suffix or nil,
		didl = (type(didl) == "string" and string.find(didl, "<", 1, true)) and didl or nil,
		session = session,
		source = "upnp",
	}
	if not track.didl then track.didl = buildDidl(track) end
	return track
end


-- ------------------------------------------------------------------ service descriptions

local U = "A_ARG_TYPE_InstanceID"
local function var(name, dataType, options)
	options = options or {}
	options.name, options.dataType = name, dataType
	return options
end
local function act(name, ins, outs)
	return { name = name, ins = ins or {}, outs = outs or {} }
end

local SCPD = {}

SCPD.AVTransport = {
	actions = {
		act("SetAVTransportURI", { { "InstanceID", U }, { "CurrentURI", "AVTransportURI" },
			{ "CurrentURIMetaData", "AVTransportURIMetaData" } }),
		act("SetNextAVTransportURI", { { "InstanceID", U }, { "NextURI", "NextAVTransportURI" },
			{ "NextURIMetaData", "NextAVTransportURIMetaData" } }),
		act("GetMediaInfo", { { "InstanceID", U } }, { { "NrTracks", "NumberOfTracks" },
			{ "MediaDuration", "CurrentMediaDuration" }, { "CurrentURI", "AVTransportURI" },
			{ "CurrentURIMetaData", "AVTransportURIMetaData" }, { "NextURI", "NextAVTransportURI" },
			{ "NextURIMetaData", "NextAVTransportURIMetaData" }, { "PlayMedium", "PlaybackStorageMedium" },
			{ "RecordMedium", "RecordStorageMedium" }, { "WriteStatus", "RecordMediumWriteStatus" } }),
		act("GetTransportInfo", { { "InstanceID", U } }, { { "CurrentTransportState", "TransportState" },
			{ "CurrentTransportStatus", "TransportStatus" }, { "CurrentSpeed", "TransportPlaySpeed" } }),
		act("GetPositionInfo", { { "InstanceID", U } }, { { "Track", "CurrentTrack" },
			{ "TrackDuration", "CurrentTrackDuration" }, { "TrackMetaData", "CurrentTrackMetaData" },
			{ "TrackURI", "CurrentTrackURI" }, { "RelTime", "RelativeTimePosition" },
			{ "AbsTime", "AbsoluteTimePosition" }, { "RelCount", "RelativeCounterPosition" },
			{ "AbsCount", "AbsoluteCounterPosition" } }),
		act("GetDeviceCapabilities", { { "InstanceID", U } }, { { "PlayMedia", "PossiblePlaybackStorageMedia" },
			{ "RecMedia", "PossibleRecordStorageMedia" }, { "RecQualityModes", "PossibleRecordQualityModes" } }),
		act("GetTransportSettings", { { "InstanceID", U } }, { { "PlayMode", "CurrentPlayMode" },
			{ "RecQualityMode", "CurrentRecordQualityMode" } }),
		act("Stop", { { "InstanceID", U } }),
		act("Play", { { "InstanceID", U }, { "Speed", "TransportPlaySpeed" } }),
		act("Pause", { { "InstanceID", U } }),
		act("Seek", { { "InstanceID", U }, { "Unit", "A_ARG_TYPE_SeekMode" }, { "Target", "A_ARG_TYPE_SeekTarget" } }),
		act("Next", { { "InstanceID", U } }),
		act("Previous", { { "InstanceID", U } }),
		act("SetPlayMode", { { "InstanceID", U }, { "NewPlayMode", "CurrentPlayMode" } }),
		act("GetCurrentTransportActions", { { "InstanceID", U } }, { { "Actions", "CurrentTransportActions" } }),
	},
	vars = {
		var("TransportState", "string", { values = { "STOPPED", "PLAYING", "PAUSED_PLAYBACK", "TRANSITIONING", "NO_MEDIA_PRESENT" } }),
		var("TransportStatus", "string", { values = { "OK", "ERROR_OCCURRED" } }),
		var("PlaybackStorageMedium", "string", { values = { "NETWORK", "NONE" } }),
		var("RecordStorageMedium", "string", { values = { "NOT_IMPLEMENTED" } }),
		var("PossiblePlaybackStorageMedia", "string"),
		var("PossibleRecordStorageMedia", "string"),
		var("CurrentPlayMode", "string", { values = { "NORMAL" }, default = "NORMAL" }),
		var("TransportPlaySpeed", "string", { values = { "1" } }),
		var("RecordMediumWriteStatus", "string", { values = { "NOT_IMPLEMENTED" } }),
		var("CurrentRecordQualityMode", "string", { values = { "NOT_IMPLEMENTED" } }),
		var("PossibleRecordQualityModes", "string"),
		var("NumberOfTracks", "ui4", { range = { 0, 1, 1 } }),
		var("CurrentTrack", "ui4", { range = { 0, 1, 1 } }),
		var("CurrentTrackDuration", "string"),
		var("CurrentMediaDuration", "string"),
		var("CurrentTrackMetaData", "string"),
		var("CurrentTrackURI", "string"),
		var("AVTransportURI", "string"),
		var("AVTransportURIMetaData", "string"),
		var("NextAVTransportURI", "string"),
		var("NextAVTransportURIMetaData", "string"),
		var("RelativeTimePosition", "string"),
		var("AbsoluteTimePosition", "string"),
		var("RelativeCounterPosition", "i4"),
		var("AbsoluteCounterPosition", "ui4"),
		var("CurrentTransportActions", "string"),
		var("LastChange", "string", { events = true }),
		var("A_ARG_TYPE_SeekMode", "string", { values = { "REL_TIME", "ABS_TIME", "TRACK_NR" } }),
		var("A_ARG_TYPE_SeekTarget", "string"),
		var("A_ARG_TYPE_InstanceID", "ui4"),
	},
}

SCPD.RenderingControl = {
	actions = {
		act("ListPresets", { { "InstanceID", U } }, { { "CurrentPresetNameList", "PresetNameList" } }),
		act("SelectPreset", { { "InstanceID", U }, { "PresetName", "A_ARG_TYPE_PresetName" } }),
		act("GetMute", { { "InstanceID", U }, { "Channel", "A_ARG_TYPE_Channel" } }, { { "CurrentMute", "Mute" } }),
		act("SetMute", { { "InstanceID", U }, { "Channel", "A_ARG_TYPE_Channel" }, { "DesiredMute", "Mute" } }),
		act("GetVolume", { { "InstanceID", U }, { "Channel", "A_ARG_TYPE_Channel" } }, { { "CurrentVolume", "Volume" } }),
		act("SetVolume", { { "InstanceID", U }, { "Channel", "A_ARG_TYPE_Channel" }, { "DesiredVolume", "Volume" } }),
	},
	vars = {
		var("LastChange", "string", { events = true }),
		var("PresetNameList", "string"),
		var("Mute", "boolean"),
		var("Volume", "ui2", { range = { 0, 100, 1 } }),
		var("A_ARG_TYPE_Channel", "string", { values = { "Master" } }),
		var("A_ARG_TYPE_InstanceID", "ui4"),
		var("A_ARG_TYPE_PresetName", "string", { values = { "FactoryDefaults" } }),
	},
}

SCPD.ConnectionManager = {
	actions = {
		act("GetProtocolInfo", nil, { { "Source", "SourceProtocolInfo" }, { "Sink", "SinkProtocolInfo" } }),
		act("GetCurrentConnectionIDs", nil, { { "ConnectionIDs", "CurrentConnectionIDs" } }),
		act("GetCurrentConnectionInfo", { { "ConnectionID", "A_ARG_TYPE_ConnectionID" } }, {
			{ "RcsID", "A_ARG_TYPE_RcsID" }, { "AVTransportID", "A_ARG_TYPE_AVTransportID" },
			{ "ProtocolInfo", "A_ARG_TYPE_ProtocolInfo" }, { "PeerConnectionManager", "A_ARG_TYPE_ConnectionManager" },
			{ "PeerConnectionID", "A_ARG_TYPE_ConnectionID" }, { "Direction", "A_ARG_TYPE_Direction" },
			{ "Status", "A_ARG_TYPE_ConnectionStatus" } }),
	},
	vars = {
		var("SourceProtocolInfo", "string", { events = true }),
		var("SinkProtocolInfo", "string", { events = true }),
		var("CurrentConnectionIDs", "string", { events = true }),
		var("A_ARG_TYPE_ConnectionStatus", "string", { values = { "OK", "ContentFormatMismatch",
			"InsufficientBandwidth", "UnreliableChannel", "Unknown" } }),
		var("A_ARG_TYPE_ConnectionManager", "string"),
		var("A_ARG_TYPE_Direction", "string", { values = { "Input", "Output" } }),
		var("A_ARG_TYPE_ProtocolInfo", "string"),
		var("A_ARG_TYPE_ConnectionID", "i4"),
		var("A_ARG_TYPE_AVTransportID", "i4"),
		var("A_ARG_TYPE_RcsID", "i4"),
	},
}

local function buildScpd(definition)
	local out = { '<?xml version="1.0" encoding="utf-8"?>\n<scpd xmlns="urn:schemas-upnp-org:service-1-0">' ..
		"<specVersion><major>1</major><minor>0</minor></specVersion><actionList>" }
	for _, action in ipairs(definition.actions) do
		out[#out + 1] = "<action><name>" .. action.name .. "</name>"
		if #action.ins + #action.outs > 0 then
			out[#out + 1] = "<argumentList>"
			for _, arg in ipairs(action.ins) do
				out[#out + 1] = "<argument><name>" .. arg[1] .. "</name><direction>in</direction>" ..
					"<relatedStateVariable>" .. arg[2] .. "</relatedStateVariable></argument>"
			end
			for _, arg in ipairs(action.outs) do
				out[#out + 1] = "<argument><name>" .. arg[1] .. "</name><direction>out</direction>" ..
					"<relatedStateVariable>" .. arg[2] .. "</relatedStateVariable></argument>"
			end
			out[#out + 1] = "</argumentList>"
		end
		out[#out + 1] = "</action>"
	end
	out[#out + 1] = "</actionList><serviceStateTable>"
	for _, variable in ipairs(definition.vars) do
		out[#out + 1] = '<stateVariable sendEvents="' .. (variable.events and "yes" or "no") .. '"><name>' ..
			variable.name .. "</name><dataType>" .. variable.dataType .. "</dataType>"
		if variable.default then out[#out + 1] = "<defaultValue>" .. variable.default .. "</defaultValue>" end
		if variable.values then
			out[#out + 1] = "<allowedValueList>"
			for _, value in ipairs(variable.values) do out[#out + 1] = "<allowedValue>" .. value .. "</allowedValue>" end
			out[#out + 1] = "</allowedValueList>"
		elseif variable.range then
			out[#out + 1] = "<allowedValueRange><minimum>" .. variable.range[1] .. "</minimum><maximum>" ..
				variable.range[2] .. "</maximum><step>" .. variable.range[3] .. "</step></allowedValueRange>"
		end
		out[#out + 1] = "</stateVariable>"
	end
	out[#out + 1] = "</serviceStateTable></scpd>"
	return table.concat(out)
end


-- ------------------------------------------------------------------ SOAP

local SOAP_NS = 'xmlns:s="http://schemas.xmlsoap.org/soap/envelope/" ' ..
	's:encodingStyle="http://schemas.xmlsoap.org/soap/encoding/"'

local function soapResponse(serviceType, action, outputs)
	local out = { '<?xml version="1.0" encoding="utf-8"?>\n<s:Envelope ' .. SOAP_NS .. "><s:Body><u:" ..
		action .. 'Response xmlns:u="' .. serviceType .. '">' }
	for _, pair in ipairs(outputs or {}) do
		out[#out + 1] = "<" .. pair[1] .. ">" .. xmlEscape(pair[2]) .. "</" .. pair[1] .. ">"
	end
	out[#out + 1] = "</u:" .. action .. "Response></s:Body></s:Envelope>"
	return table.concat(out)
end

local function soapFault(code, description)
	return '<?xml version="1.0" encoding="utf-8"?>\n<s:Envelope ' .. SOAP_NS .. "><s:Body><s:Fault>" ..
		"<faultcode>s:Client</faultcode><faultstring>UPnPError</faultstring><detail>" ..
		'<UPnPError xmlns="urn:schemas-upnp-org:control-1-0"><errorCode>' .. code .. "</errorCode>" ..
		"<errorDescription>" .. xmlEscape(description or UPNP_ERRORS[code] or "Error") ..
		"</errorDescription></UPnPError></detail></s:Fault></s:Body></s:Envelope>"
end

-- returns the action name and a table of its (unescaped) arguments
local function parseSoap(body, soapAction)
	local action = string.match(soapAction or "", "#([%w_]+)")
	if not action then
		action = string.match(body, '<[%w_]+:([%w_]+)[^>]-xmlns:[%w_]+="urn:schemas%-upnp%-org:service:')
			or string.match(body, '<([%w_]+)[^>]-xmlns="urn:schemas%-upnp%-org:service:')
	end
	if not action then return nil end
	local inner = string.match(body, "<[%w_]+:" .. action .. "[^>]*>(.-)</[%w_]+:" .. action .. ">")
		or string.match(body, "<" .. action .. "[^>]*>(.-)</" .. action .. ">") or ""
	local args = {}
	for name, value in string.gmatch(inner, "<([%w_:]+)>(.-)</%1>") do
		args[string.match(name, "([^:]+)$")] = xmlUnescape(value)
	end
	for tagName in string.gmatch(inner, "<([%w_:]+)%s*/>") do
		local name = string.match(tagName, "([^:]+)$")
		args[name] = args[name] or ""
	end
	return action, args
end


-- ------------------------------------------------------------------ HTTP parsing / building

-- returns request table, or nil (need more data), or false + HTTP status (reject)
local function parseRequest(buffer)
	local headEnd = string.find(buffer, "\r\n\r\n", 1, true)
	if not headEnd then
		if #buffer > MAX_HEADER then return false, 431 end
		return nil
	end
	local head = string.sub(buffer, 1, headEnd - 1)
	local method, target = string.match(head, "^(%u+)%s+(%S+)%s+HTTP/%d%.%d")
	if not method then return false, 400 end

	local headers = {}
	local firstEnd = string.find(head, "\r\n", 1, true)
	if firstEnd then
		for line in string.gmatch(string.sub(head, firstEnd + 2), "[^\r\n]+") do
			local key, value = string.match(line, "^([^:]+):%s*(.*)$")
			if key then headers[string.lower(key)] = value end
		end
	end
	if headers["transfer-encoding"] and string.find(string.lower(headers["transfer-encoding"]), "chunked", 1, true) then
		return false, 411
	end
	local length = tonumber(headers["content-length"] or "0") or 0
	if length > MAX_BODY then return false, 413 end
	local bodyStart = headEnd + 4
	if #buffer - bodyStart + 1 < length then return nil end

	local path = string.gsub(target, "^https?://[^/]+", "")
	path = string.match(path, "^[^?#]*")
	return {
		method = method, target = target, path = path, headers = headers,
		body = string.sub(buffer, bodyStart, bodyStart + length - 1),
	}
end

local function buildResponse(status, headers, body, headOnly)
	body = body or ""
	local fields = {
		Server = SERVER_HEADER, Connection = "close", ["Content-Length"] = tostring(#body),
		Date = os.date("!%a, %d %b %Y %H:%M:%S GMT"),
	}
	for key, value in pairs(headers or {}) do fields[key] = value end
	local lines = { "HTTP/1.1 " .. status .. " " .. (STATUS_TEXT[status] or "OK") }
	for key, value in pairs(fields) do lines[#lines + 1] = key .. ": " .. value end
	return table.concat(lines, "\r\n") .. "\r\n\r\n" .. (headOnly and "" or body)
end


-- ------------------------------------------------------------------ playback bridge

-- the track this renderer session is playing, as UpnpPlayback holds it
function _track(self)
	local track = self.playback and self.playback:track()
	if track and track.url and track.session == self.session then return track end
end

-- true while one of our streams is starting, playing or paused
function _active(self)
	return self:_track() ~= nil and self.playback:active() and true or false
end

local function stopOwned(self)
	return self.playback:stop(self.session) and true or false
end

function _status(self)
	local playback = self.playback
	local track = playback:track()
	return {
		elapsed = playback:elapsed(),
		duration = tonumber(track and track.duration) or 0,
		paused = playback:isPaused(),
		starting = playback:isStarting(),
		volume = playback:volume(),
		muted = playback:muted(),
		lastEvent = playback.lastEvent,
		failure = playback.failure,
	}
end

-- a controller can see a track change that happened on its own (gapless advance)
function _syncTrack(self)
	local track = self:_track()
	if track and track.url ~= self.uri then
		self.uri, self.meta = track.url, track.didl or ""
		self.pending = copyTrack(track)
		if self.nextTrack and self.nextTrack.url == track.url then self.nextTrack = nil end
	end
end

function _state(self)
	local track = self:_track()
	if track and self.playback:active() then
		if self.playback:isPaused() then return "PAUSED_PLAYBACK" end
		if self.playback:isStarting() then return "TRANSITIONING" end
		return "PLAYING"
	end
	return self.uri and "STOPPED" or "NO_MEDIA_PRESENT"
end

-- the natural end of a track: hand over the pending next URI, or stop
function _advance(self)
	local nextTrack = self.nextTrack
	if not nextTrack then return end
	if nextTrack.session ~= self.session then return end
	self.nextTrack = nil
	self.pending = nextTrack
	self.uri, self.meta = nextTrack.url, nextTrack.didl or ""
	log:warn("UpnpRenderer: track ended, playing the next URI")
	self.playback:start(nextTrack)
end

-- Controllers such as Home Assistant only send an action that this list allows, and
-- they read it from an event that may still be on its way. A list that is too short can
-- therefore block a Play right after a Stop, so everything the Radio can do is always
-- offered while media is loaded (an action that does not fit gets a UPnP error anyway).
function _actions(self)
	if not self.uri then return "" end
	return "Play,Pause,Stop,Seek,Previous" .. (self.nextTrack and ",Next" or "")
end

function _snapshot(self)
	self:_syncTrack()
	local status = self:_status()
	local track = self:_track()
	return {
		state = self:_state(),
		uri = self.uri or "",
		meta = self.meta or "",
		nextUri = self.nextTrack and self.nextTrack.url or "",
		duration = (track and (status.duration or 0)) or (self.pending and self.pending.duration or 0),
		volume = status.volume or 0,
		muted = status.muted and true or false,
		actions = self:_actions(),
	}
end

local function wakeUp()
	pcall(function()
		if jiveMain:getSoftPowerState() == "off" then jiveMain:setSoftPowerState("on") end
	end)
end


-- ------------------------------------------------------------------ action handlers

local function fault(code, description) return nil, code, description end

--[[ Reaching a TLS server

The decoder has no TLS of its own, which is why an https URI used to be refused
outright. The radio runs sbproxy (127.0.0.1:8765) for exactly this, so an https
URI is rewritten into the proxy's form and played from there; anything else that
is not plain http is still refused.
--]]
local PROXY = "http://127.0.0.1:8765/https/"

transportUrl = function(url)
	if type(url) ~= "string" or url == "" then return nil, "no address" end
	if string.match(url, "^http://") then return url end
	if string.lower(string.sub(url, 1, 8)) == "https://" then
		if string.find(url, "@", 1, true) then return nil, "credentials in the address are not supported" end
		return PROXY .. string.sub(url, 9)
	end
	return nil, "only http and https streams are supported"
end

local function checkInstance(args)
	local id = args.InstanceID
	if id ~= nil and id ~= "" and tonumber(id) ~= 0 then return false end
	return true
end

local AVT = {}
local RCS = {}
local CM = {}

function AVT.SetAVTransportURI(self, args)
	local url = args.CurrentURI or ""
	-- a new URI ends whatever our session was playing
	stopOwned(self)
	self.nextTrack, self.startAt = nil, nil
	if url == "" then
		self.uri, self.meta, self.pending = nil, nil, nil
		self.session = self.session + 1
		return {}
	end
	-- the URI is kept as the controller sent it and played through the proxy
	local playUrl, problem = transportUrl(url)
	if not playUrl then return fault(714, problem) end
	local session = self.session + 1
	local track = makeTrack(playUrl, args.CurrentURIMetaData, session)
	if not formatSupported(track) then return fault(714, "Unsupported audio format: " .. tostring(track.mime)) end
	self.session = session
	self.uri, self.meta, self.pending = url, track.didl, track
	return {}
end

function AVT.SetNextAVTransportURI(self, args)
	local url = args.NextURI or ""
	if url == "" then
		self.nextTrack = nil
	else
		local playUrl, problem = transportUrl(url)
		if not playUrl then return fault(714, problem) end
		local track = makeTrack(playUrl, args.NextURIMetaData, self.session)
		if not formatSupported(track) then return fault(714, "Unsupported audio format: " .. tostring(track.mime)) end
		self.nextTrack = track
	end
	return {}
end

function AVT.GetMediaInfo(self, args)
	local snap = self:_snapshot()
	return {
		{ "NrTracks", snap.uri ~= "" and 1 or 0 },
		{ "MediaDuration", formatTime(snap.duration) },
		{ "CurrentURI", snap.uri }, { "CurrentURIMetaData", snap.meta },
		{ "NextURI", snap.nextUri }, { "NextURIMetaData", self.nextTrack and self.nextTrack.didl or "" },
		{ "PlayMedium", snap.uri ~= "" and "NETWORK" or "NONE" },
		{ "RecordMedium", "NOT_IMPLEMENTED" }, { "WriteStatus", "NOT_IMPLEMENTED" },
	}
end

function AVT.GetTransportInfo(self, args)
	return { { "CurrentTransportState", self:_state() }, { "CurrentTransportStatus", "OK" }, { "CurrentSpeed", "1" } }
end

function AVT.GetPositionInfo(self, args)
	local snap = self:_snapshot()
	local elapsed = self:_active() and self:_status().elapsed or 0
	return {
		{ "Track", snap.uri ~= "" and 1 or 0 },
		{ "TrackDuration", formatTime(snap.duration) },
		{ "TrackMetaData", snap.meta },
		{ "TrackURI", snap.uri },
		{ "RelTime", formatTime(elapsed) }, { "AbsTime", formatTime(elapsed) },
		{ "RelCount", 2147483647 }, { "AbsCount", 2147483647 },
	}
end

function AVT.GetDeviceCapabilities(self, args)
	return { { "PlayMedia", "NETWORK" }, { "RecMedia", "NOT_IMPLEMENTED" }, { "RecQualityModes", "NOT_IMPLEMENTED" } }
end

function AVT.GetTransportSettings(self, args)
	return { { "PlayMode", "NORMAL" }, { "RecQualityMode", "NOT_IMPLEMENTED" } }
end

function AVT.GetCurrentTransportActions(self, args)
	return { { "Actions", self:_actions() } }
end

function AVT.Play(self, args)
	local state = self:_state()
	if state == "PAUSED_PLAYBACK" then
		self.playback:resume()
		return {}
	elseif state == "PLAYING" or state == "TRANSITIONING" then
		return {}
	end
	if not self.pending then return fault(701) end
	wakeUp()
	self:_syncTrack()
	local track = copyTrack(self.pending)
	track.session = self.session
	self.startAt = nil
	if not self.playback:start(track) then
		local failure = self.playback.failure
		return fault(501, failure and failure.reason or nil)
	end
	return {}
end

function AVT.Pause(self, args)
	local state = self:_state()
	if state == "PLAYING" then
		if not self.playback:pause() then return fault(701) end
	elseif state ~= "PAUSED_PLAYBACK" then
		return fault(701)
	end
	return {}
end

function AVT.Stop(self, args)
	stopOwned(self)
	self.startAt = nil
	return {}
end

function AVT.Seek(self, args)
	local unit = args.Unit
	if unit ~= "REL_TIME" and unit ~= "ABS_TIME" then return fault(710) end
	local seconds = parseTime(args.Target)
	if not seconds then return fault(711) end
	if self.playback:isStarting() and self.pending then return fault(701) end
	local duration = (self:_active() and (self:_status().duration or 0)) or (self.pending and self.pending.duration) or 0
	if duration > 0 and seconds > duration then return fault(711) end
	if self:_active() then
		-- the standalone player has no seek; 710 is the protocol's own answer
		return fault(710, "Seek mode not supported")
	elseif self.pending then
		self.startAt = seconds          -- applied when Play starts the stream
	else
		return fault(701)
	end
	return {}
end

function AVT.Next(self, args)
	if not (self:_active() and self.nextTrack) then return fault(701) end
	self.playback:next()
	return {}
end

function AVT.Previous(self, args)
	if not self:_active() then return fault(701) end
	if not self.playback:restart() then return fault(701) end
	self.startAt = nil
	return {}
end

function AVT.SetPlayMode(self, args)
	if args.NewPlayMode ~= "NORMAL" then return fault(712) end
	return {}
end

function RCS.ListPresets(self, args)
	return { { "CurrentPresetNameList", "FactoryDefaults" } }
end

function RCS.SelectPreset(self, args)
	if args.PresetName ~= "FactoryDefaults" then return fault(701) end
	return {}
end

local function checkChannel(args)
	return args.Channel == nil or args.Channel == "" or args.Channel == "Master"
end

function RCS.GetVolume(self, args)
	if not checkChannel(args) then return fault(402) end
	return { { "CurrentVolume", self:_status().volume or 0 } }
end

function RCS.SetVolume(self, args)
	local volume = tonumber(args.DesiredVolume)
	if not checkChannel(args) or not volume or volume < 0 or volume > 100 then return fault(402) end
	self.playback:setVolume(volume)
	return {}
end

function RCS.GetMute(self, args)
	if not checkChannel(args) then return fault(402) end
	return { { "CurrentMute", self:_status().muted and 1 or 0 } }
end

function RCS.SetMute(self, args)
	if not checkChannel(args) then return fault(402) end
	local value = args.DesiredMute
	self.playback:setMute(value == "1" or value == "true" or value == "True")
	return {}
end

function CM.GetProtocolInfo(self, args)
	return { { "Source", "" }, { "Sink", SINK_PROTOCOLS } }
end

function CM.GetCurrentConnectionIDs(self, args)
	return { { "ConnectionIDs", "0" } }
end

function CM.GetCurrentConnectionInfo(self, args)
	if tonumber(args.ConnectionID) ~= 0 then return fault(402) end
	return {
		{ "RcsID", 0 }, { "AVTransportID", 0 }, { "ProtocolInfo", "" }, { "PeerConnectionManager", "" },
		{ "PeerConnectionID", -1 }, { "Direction", "Input" }, { "Status", "OK" },
	}
end

local HANDLERS = { AVTransport = AVT, RenderingControl = RCS, ConnectionManager = CM }


-- ------------------------------------------------------------------ diagnostics

local JOURNAL_MAX = 80

function _journalAdd(self, line)
	local journal = self.journal
	journal[#journal + 1] = os.date("%H:%M:%S") .. " " .. line
	while #journal > JOURNAL_MAX do table.remove(journal, 1) end
end

local function shorten(value, limit)
	value = tostring(value or "")
	if #value > limit then return string.sub(value, 1, limit - 3) .. "..." end
	return value
end

local function describeAction(action, args)
	if action == "SetAVTransportURI" then
		local mime = string.match(args.CurrentURIMetaData or "", "http%-get:%*:([^:]+):")
		return " " .. shorten(args.CurrentURI, 90) .. (mime and (" mime=" .. mime) or " (no metadata)")
	elseif action == "SetNextAVTransportURI" then
		return " " .. shorten(args.NextURI, 90)
	elseif action == "Seek" then
		return " " .. tostring(args.Unit) .. " " .. tostring(args.Target)
	elseif action == "SetVolume" then
		return " " .. tostring(args.DesiredVolume)
	elseif action == "SetMute" then
		return " " .. tostring(args.DesiredMute)
	end
	return ""
end

function _debugPage(self)
	local snap = self:_snapshot()
	local status = self:_status()
	local settings = self:getSettings()
	local lines = {
		"UPnP renderer debug page",
		"clock: " .. os.date("%Y-%m-%d %H:%M:%S"),
		"enabled: " .. tostring(settings.enabled ~= false) .. "  port: " .. tostring(settings.port) ..
			"  uuid: " .. tostring(settings.uuid),
		"session: " .. tostring(self.session) .. "  transport state: " .. snap.state,
		"loaded URI: " .. (snap.uri ~= "" and snap.uri or "-"),
		"next URI: " .. (snap.nextUri ~= "" and snap.nextUri or "-"),
		string.format("player: paused=%s elapsed=%s duration=%s volume=%s muted=%s active=%s",
			tostring(status.paused), tostring(status.elapsed), tostring(status.duration), tostring(status.volume),
			tostring(status.muted), tostring(self:_active())),
		"player last event: " .. tostring(status.lastEvent),
		"player last failure: " .. (status.failure and (tostring(status.failure.reason) .. " (" ..
			tostring(os.time() - (status.failure.time or os.time())) .. " s ago)") or "-"),
		"subscriptions:",
	}
	local any = false
	for sid, sub in pairs(self.subs) do
		any = true
		lines[#lines + 1] = "  " .. sub.service .. " " .. sid .. " -> " .. table.concat(sub.callbacks, ",") ..
			" seq=" .. sub.seq .. " failures=" .. sub.failures
	end
	if not any then lines[#lines + 1] = "  none" end
	lines[#lines + 1] = ""
	lines[#lines + 1] = "recent requests (oldest first):"
	for _, entry in ipairs(self.journal) do lines[#lines + 1] = entry end
	return table.concat(lines, "\n") .. "\n"
end


-- ------------------------------------------------------------------ description

function _friendlyName(self)
	local settings = self:getSettings()
	if settings.name and settings.name ~= "" then return settings.name end
	local ok, name = pcall(function()
		local player = Player:getLocalPlayer()
		return player and player:getName()
	end)
	if ok and name and name ~= "" then return tostring(name) end
	return "Squeezebox Radio"
end

function _description(self)
	local out = {
		'<?xml version="1.0" encoding="utf-8"?>\n<root xmlns="urn:schemas-upnp-org:device-1-0">',
		"<specVersion><major>1</major><minor>0</minor></specVersion><device>",
		"<deviceType>" .. DEVICE_TYPE .. "</deviceType>",
		"<friendlyName>" .. xmlEscape(self:_friendlyName()) .. "</friendlyName>",
		"<manufacturer>SqueezePlay community firmware</manufacturer>",
		"<modelDescription>Squeezebox Radio UPnP media renderer</modelDescription>",
		"<modelName>Squeezebox Radio</modelName>",
		"<modelNumber>1</modelNumber>",
		"<UDN>uuid:" .. self:getSettings().uuid .. "</UDN>",
		"<serviceList>",
	}
	for _, service in ipairs(SERVICES) do
		out[#out + 1] = "<service><serviceType>" .. service.type .. "</serviceType><serviceId>" .. service.id ..
			"</serviceId><SCPDURL>" .. service.scpd .. "</SCPDURL><controlURL>" .. service.control ..
			"</controlURL><eventSubURL>" .. service.event .. "</eventSubURL></service>"
	end
	out[#out + 1] = "</serviceList></device></root>"
	return table.concat(out)
end


-- ------------------------------------------------------------------ eventing (GENA)

local function propertySet(properties)
	local out = { '<?xml version="1.0" encoding="utf-8"?>\n<e:propertyset xmlns:e="urn:schemas-upnp-org:event-1-0">' }
	for _, pair in ipairs(properties) do
		out[#out + 1] = "<e:property><" .. pair[1] .. ">" .. xmlEscape(pair[2]) .. "</" .. pair[1] .. "></e:property>"
	end
	out[#out + 1] = "</e:propertyset>"
	return table.concat(out)
end

local function lastChangeAvt(snap, track)
	local function value(name, val) return "<" .. name .. ' val="' .. xmlEscape(val) .. '"/>' end
	local hasMedia = snap.uri ~= ""
	return '<Event xmlns="urn:schemas-upnp-org:metadata-1-0/AVT/"><InstanceID val="0">' ..
		value("TransportState", snap.state) .. value("TransportStatus", "OK") .. value("CurrentPlayMode", "NORMAL") ..
		value("TransportPlaySpeed", "1") .. value("NumberOfTracks", hasMedia and 1 or 0) ..
		value("CurrentTrack", hasMedia and 1 or 0) .. value("CurrentTrackDuration", formatTime(snap.duration)) ..
		value("CurrentMediaDuration", formatTime(snap.duration)) .. value("CurrentTrackURI", snap.uri) ..
		value("CurrentTrackMetaData", snap.meta) .. value("AVTransportURI", snap.uri) ..
		value("AVTransportURIMetaData", snap.meta) .. value("NextAVTransportURI", snap.nextUri) ..
		value("CurrentTransportActions", snap.actions) .. "</InstanceID></Event>"
end

local function lastChangeRcs(snap)
	return '<Event xmlns="urn:schemas-upnp-org:metadata-1-0/RCS/"><InstanceID val="0">' ..
		'<Volume channel="Master" val="' .. snap.volume .. '"/>' ..
		'<Mute channel="Master" val="' .. (snap.muted and 1 or 0) .. '"/></InstanceID></Event>'
end

function _eventBody(self, serviceName)
	if serviceName == "AVTransport" then
		return propertySet({ { "LastChange", lastChangeAvt(self:_snapshot()) } })
	elseif serviceName == "RenderingControl" then
		return propertySet({ { "LastChange", lastChangeRcs(self:_snapshot()) } })
	end
	return propertySet({ { "SourceProtocolInfo", "" }, { "SinkProtocolInfo", SINK_PROTOCOLS },
		{ "CurrentConnectionIDs", "0" } })
end

function _socketFor(self, uri)
	self.httpSockets = self.httpSockets or {}
	local key = uri.host .. ":" .. tostring(uri.port)
	if not self.httpSockets[key] then
		self.httpSockets[key] = SocketHttp(jnt, uri.host, uri.port, "upnp-event")
	end
	return self.httpSockets[key]
end

-- RequestHttp only sends a body for POST, so the NOTIFY request says it has one
function _sendNotify(self, sub, callbackUrl, body)
	local ok, err = pcall(function()
		local request = RequestHttp(function(_, requestError)
			if requestError then
				sub.failures = sub.failures + 1
				log:warn("event delivery to ", callbackUrl, " failed: ", tostring(requestError))
				self:_journalAdd("event delivery to " .. callbackUrl .. " failed: " .. shorten(requestError, 80))
			else
				sub.failures = 0
			end
		end, "NOTIFY", callbackUrl, {
			headers = {
				["Content-Type"] = 'text/xml; charset="utf-8"', NT = "upnp:event", NTS = "upnp:propchange",
				SID = sub.sid, SEQ = tostring(sub.seq),
			},
			t_bodySource = ltn12.source.string(body),
		})
		request.t_hasBody = function() return true end
		self:_socketFor(request:getURI()):fetch(request)
	end)
	if not ok then
		sub.failures = sub.failures + 1
		log:warn("could not send event: ", tostring(err))
	end
end

function _notifySubscriber(self, sub)
	local body = self:_eventBody(sub.service)
	for _, callbackUrl in ipairs(sub.callbacks) do
		self:_sendNotify(sub, callbackUrl, body)
	end
	sub.seq = sub.seq + 1
end

function _fire(self, serviceName)
	for _, sub in pairs(self.subs) do
		if sub.service == serviceName then self:_notifySubscriber(sub) end
	end
end

function _poll(self)
	local failure = self:_status().failure
	if failure and failure.time ~= self.seenFailure then
		self.seenFailure = failure.time
		log:warn("player could not play the stream: ", tostring(failure.reason))
		self:_journalAdd("PLAYER FAILURE: " .. tostring(failure.reason))
	end
	local snap = self:_snapshot()
	local last = self.lastSnap
	self.lastSnap = snap
	if last then
		if snap.state ~= last.state or snap.uri ~= last.uri or snap.nextUri ~= last.nextUri then
			self:_fire("AVTransport")
		end
		if snap.volume ~= last.volume or snap.muted ~= last.muted then
			self:_fire("RenderingControl")
		end
	end
	local now = Framework:getTicks()
	for sid, sub in pairs(self.subs) do
		if now > sub.expires or sub.failures >= 3 then
			log:info("subscription ended: ", sid)
			self.subs[sid] = nil
		end
	end
end

function _subscribe(self, service, req)
	local headers = req.headers
	local timeout = tonumber(string.match(headers["timeout"] or "", "Second%-(%d+)")) or SUBSCRIPTION_SECONDS
	timeout = math.min(timeout, SUBSCRIPTION_SECONDS)
	local sid = headers["sid"]
	local expires = Framework:getTicks() + timeout * 1000

	if sid then                                    -- renewal
		local sub = self.subs[sid]
		if not sub or sub.service ~= service.name then return 412, {}, "" end
		sub.expires = expires
		return 200, { SID = sid, TIMEOUT = "Second-" .. timeout, ["Content-Length"] = "0" }, ""
	end

	local callbacks = {}
	for url in string.gmatch(headers["callback"] or "", "<(http://[^>]+)>") do callbacks[#callbacks + 1] = url end
	if #callbacks == 0 then return 412, {}, "" end
	if headers["nt"] ~= "upnp:event" then return 412, {}, "" end

	sid = "uuid:" .. newUuid()
	local sub = { sid = sid, service = service.name, callbacks = callbacks, seq = 0, expires = expires, failures = 0 }
	self.subs[sid] = sub
	-- the initial event must follow the response, so send it a moment later
	local timer
	timer = Timer(200, function()
		if self.subs[sid] then self:_notifySubscriber(sub) end
	end, true)
	timer:start()
	return 200, { SID = sid, TIMEOUT = "Second-" .. timeout, ["Content-Length"] = "0" }, ""
end


-- ------------------------------------------------------------------ routing

-- an event for a state change should follow the action right away, not up to a second later
function _scheduleCheck(self)
	if self.checkPending then return end
	self.checkPending = true
	local timer = Timer(20, function()
		self.checkPending = false
		self:_poll()
	end, true)
	timer:start()
end

function _soap(self, service, req)
	local xml = { ["Content-Type"] = 'text/xml; charset="utf-8"', EXT = "" }
	local action, args = parseSoap(req.body, req.headers["soapaction"])
	local handler = action and HANDLERS[service.name][action]
	if not handler then
		self.requestNote = " [unknown action " .. tostring(action) .. "]"
		return 500, xml, soapFault(401)
	end
	local detail = describeAction(action, args)
	if service.name ~= "ConnectionManager" and not checkInstance(args) then
		self.requestNote = " [" .. action .. detail .. " FAULT 718]"
		return 500, xml, soapFault(718)
	end
	local ok, outputs, code, description = pcall(handler, self, args)
	if not ok then
		log:warn("action ", action, " failed: ", tostring(outputs))
		self.requestNote = " [" .. action .. detail .. " ERROR " .. shorten(outputs, 80) .. "]"
		return 500, xml, soapFault(501)
	end
	if not outputs then
		log:warn("action ", action, " refused: ", tostring(code), " ", tostring(description))
		self.requestNote = " [" .. action .. detail .. " FAULT " .. tostring(code) .. (description and (" " .. description) or "") .. "]"
		return 500, xml, soapFault(code or 501, description)
	end
	self.requestNote = " [" .. action .. detail .. "]"
	self:_scheduleCheck()
	return 200, xml, soapResponse(service.type, action, outputs)
end

-- request table in, status, headers and body out
function _route(self, req)
	local path = req.path
	local xml = { ["Content-Type"] = 'text/xml; charset="utf-8"' }

	if path == "/description.xml" then
		if req.method ~= "GET" and req.method ~= "HEAD" then return 405, {}, "" end
		return 200, xml, self:_description()
	elseif path == "/debug" then
		return 200, { ["Content-Type"] = "text/plain; charset=utf-8" }, self:_debugPage()
	end
	for _, service in ipairs(SERVICES) do
		if path == service.scpd then
			if req.method ~= "GET" and req.method ~= "HEAD" then return 405, {}, "" end
			return 200, xml, buildScpd(SCPD[service.name])
		elseif path == service.control then
			if req.method ~= "POST" then return 405, {}, "" end
			return self:_soap(service, req)
		elseif path == service.event then
			if req.method == "SUBSCRIBE" then
				return self:_subscribe(service, req)
			elseif req.method == "UNSUBSCRIBE" then
				local sid = req.headers["sid"]
				if sid and self.subs[sid] then
					self.subs[sid] = nil
					return 200, { ["Content-Length"] = "0" }, ""
				end
				return 412, {}, ""
			end
			return 405, {}, ""
		end
	end
	return 404, {}, ""
end

-- raw request in, raw response out (None while the request is still incomplete)
function _handleRaw(self, buffer, peer)
	local req, rejected = parseRequest(buffer)
	if req == nil then return nil end
	peer = peer or "?"
	if req == false then
		self:_journalAdd(peer .. " rejected request: HTTP " .. tostring(rejected))
		return buildResponse(rejected, {}, "")
	end
	self.requestNote = ""
	local ok, status, headers, body = pcall(self._route, self, req)
	if not ok then
		log:warn("request failed: ", tostring(status))
		self:_journalAdd(peer .. " " .. req.method .. " " .. req.path .. " ERROR " .. shorten(status, 100))
		return buildResponse(500, {}, "")
	end
	if req.path ~= "/debug" then
		self:_journalAdd(peer .. " " .. req.method .. " " .. req.path .. self.requestNote .. " -> " .. tostring(status))
	end
	return buildResponse(status, headers, body, req.method == "HEAD")
end


-- ------------------------------------------------------------------ sockets

function _closeConnection(self, conn)
	if conn and not conn.upnpClosed then
		conn.upnpClosed = true
		self.connections[conn] = nil
		self.connectionCount = self.connectionCount - 1
		conn:close()
	end
end

function _writePump(self, conn, response)
	local sent = 0
	return function(networkErr)
		if networkErr or not conn.t_sock then
			self:_closeConnection(conn)
			return false
		end
		local last, err, partial = conn.t_sock:send(response, sent + 1)
		sent = last or partial or sent
		if sent >= #response or (err and err ~= "timeout") then
			self:_closeConnection(conn)
		end
		return false
	end
end

function _respond(self, conn, response)
	conn:t_removeRead()
	local pump = self:_writePump(conn, response)
	pump()                                           -- most responses go out in one piece
	if not conn.upnpClosed then conn:t_addWrite(pump, 15) end
end

local function wantsContinue(buffer)
	local headEnd = string.find(buffer, "\r\n\r\n", 1, true)
	return headEnd ~= nil and string.find(string.lower(string.sub(buffer, 1, headEnd)), "\r\nexpect:%s*100%-continue") ~= nil
end

function _readPump(self, conn, state)
	return function(networkErr)
		if networkErr or not conn.t_sock then
			self:_closeConnection(conn)
			return false
		end
		local data, err, partial = conn.t_sock:receive(4096)
		data = data or partial
		if data and #data > 0 then state.buffer = state.buffer .. data end
		local response = self:_handleRaw(state.buffer, state.peer)
		if response then
			self:_respond(conn, response)
			return false
		end
		-- some clients wait for this before they send the body
		if not state.continued and wantsContinue(state.buffer) then
			state.continued = true
			pcall(function() conn.t_sock:send("HTTP/1.1 100 Continue\r\n\r\n") end)
		end
		if err and err ~= "timeout" then
			self:_closeConnection(conn)
			return false
		end
		return data ~= nil and #data > 0          -- more may be waiting
	end
end

function _newConnection(self, client)
	if self.connectionCount >= MAX_CONNECTIONS then
		client:close()
		return
	end
	client:settimeout(0)
	local conn = Socket(jnt, "upnp-connection")
	conn.t_sock = client
	self.connections[conn] = true
	self.connectionCount = self.connectionCount + 1
	local peer
	pcall(function() peer = client:getpeername() end)
	conn:t_addRead(self:_readPump(conn, { buffer = "", peer = peer }), 30)
end

function _startServer(self)
	if self.server then return true end
	local port = tonumber(self:getSettings().port) or 49200
	local tcp, err = socket.bind("*", port)
	if not tcp then
		log:error("UPnP renderer can not listen on port ", port, ": ", tostring(err))
		self.lastError = tostring(err)
		return false
	end
	tcp:settimeout(0)
	local server = Socket(jnt, "upnp-server")
	server.t_sock = tcp
	server:t_addRead(function(networkErr)
		if networkErr then return false end
		while true do
			local client = tcp:accept()
			if not client then return false end
			self:_newConnection(client)
		end
	end, 0)
	self.server, self.lastError = server, nil
	log:info("UPnP renderer listening on port ", port)

	-- Discovery runs on the device itself: this Radio receives group traffic
	-- without joining a group (see Ssdp.lua), so no external proxy is needed.
	local types = {}
	for _, service in ipairs(SERVICES) do types[#types + 1] = service.type end
	self.ssdp = Ssdp.new({
		log = log,
		uuid = tostring(self:getSettings().uuid),
		port = port,
		address = localAddress(),
		addressOf = localAddress,
		services = types,
	})
	pcall(function() self.ssdp:start() end)
	return true
end

function _stopServer(self)
	if self.ssdp then
		pcall(function() self.ssdp:stop() end)
		self.ssdp = nil
	end
	for conn in pairs(self.connections) do self:_closeConnection(conn) end
	if self.server then
		self.server:close()
		self.server = nil
		log:info("UPnP renderer stopped")
	end
	for key, sock in pairs(self.httpSockets or {}) do
		pcall(function() sock:free() end)
		self.httpSockets[key] = nil
	end
	self.subs = {}
end


-- ------------------------------------------------------------------ applet

local function actionExists(name)
	local ok, index = pcall(function() return Framework:_getActionEventIndexByName(name) end)
	return ok and index ~= nil
end

local function transportPress(self, kind)
	if not self:_active() then return EVENT_UNUSED end
	if kind == "next" then
		if self.nextTrack then self.playback:next() end
	else
		self.playback:restart()
	end
	pcall(function() Framework:playSound("PLAYBACK") end)
	return EVENT_CONSUME
end

-- The stock Now Playing screen's on-screen controls (and an IR remote) send
-- jump_fwd / jump_rew actions; the hardware FWD/REW keys are taken by the
-- stock player key handler before actions exist, so a raw key listener
-- catches them (the same split the applets use). Both do nothing unless our
-- stream is the one playing.
function _installKeys(self)
	if self.keyHandles then return end
	if not (actionExists("jump_fwd") and actionExists("jump_rew")) then
		self.keyAttempts = (self.keyAttempts or 0) + 1
		if self.keyAttempts <= 20 then
			local timer = Timer(2000, function() self:_installKeys() end, true)
			timer:start()
		end
		return
	end
	self.keyHandles = {
		Framework:addActionListener("jump_fwd", self, function(applet)
			return transportPress(applet, "next")
		end, -0.5),
		Framework:addActionListener("jump_rew", self, function(applet)
			return transportPress(applet, "previous")
		end, -0.5),
	}
	if not self.keyListenerAdded then
		self.keyListenerAdded = true
		Framework:addListener(EVENT_KEY_DOWN + EVENT_KEY_UP + EVENT_KEY_HOLD, function(event)
			if event:getType() ~= EVENT_KEY_DOWN then return EVENT_UNUSED end
			local keycode = event:getKeycode()
			if keycode == KEY_FWD then
				return transportPress(self, "next")
			elseif keycode == KEY_REW then
				return transportPress(self, "previous")
			end
			return EVENT_UNUSED
		end)
	end
	log:warn("UpnpRenderer: transport keys are watched")
end


function init(self)
	local settings = self:getSettings()
	if not settings.uuid then
		settings.uuid = newUuid()
		self:storeSettings()
	end
	self.session = 0
	self.journal = {}
	self.subs, self.connections, self.connectionCount = {}, {}, 0
	self.playback = UpnpPlayback.new({
		log = log,
		hasNext = function()
			return self.nextTrack ~= nil
		end,
		onNext = function()
			self:_advance()
		end,
		onChange = function()
			self:_scheduleCheck()
		end,
	})
	self:_installKeys()
	self.pollTimer = Timer(1000, function() self:_poll() end)
	self.pollTimer:start()
	if settings.enabled ~= false then self:_startServer() end
end

-- stay loaded: the server and its subscriptions live in this applet
function free(self)
	return false
end

function settingsShow(self)
	local settings = self:getSettings()
	local enabled = settings.enabled ~= false
	local window = Window("text_list", text(self, "UPNP_RENDERER"))
	local menu = SimpleMenu("menu")

	menu:addItem({
		text = text(self, "UPNP_ENABLED") .. ": " .. text(self, enabled and "UPNP_ON" or "UPNP_OFF"),
		sound = "WINDOWSHOW",
		weight = 1,
		callback = function()
			settings.enabled = not enabled
			self:storeSettings()
			if settings.enabled then self:_startServer() else self:_stopServer() end
			window:hide()
			self:settingsShow()
		end,
	})
	menu:addItem({ text = text(self, "UPNP_PORT") .. ": " .. tostring(tonumber(settings.port) or 49200), weight = 2 })
	menu:addItem({
		text = text(self, "UPNP_URL") .. ": http://" .. localAddress() .. ":" ..
			tostring(tonumber(settings.port) or 49200) .. "/description.xml",
		weight = 3,
	})
	if self.lastError and enabled and not self.server then
		menu:addItem({ text = text(self, "UPNP_ERROR") .. ": " .. self.lastError, weight = 4 })
	end
	menu:setComparator(SimpleMenu.itemComparatorWeightAlpha)
	window:addWidget(menu)
	self:tieAndShowWindow(window)
end
