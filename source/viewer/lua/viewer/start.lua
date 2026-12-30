-- start.lua - the first file SqueezePlay runs for Radio Viewer: prepares this computer for the radio's apps, then starts the radio's interface
io.stdout:setvbuf("no")	-- otherwise the log reaches the viewer 4 KB at a time
require("viewer.keys")
require("viewer.dates")
require("viewer.files")
require("viewer.mistakes")
require("viewer.link")
-- SqueezePlay's log leaves out every app that logconf.lua does not name; the radio logs warn and error of all
require("jive.utils.log").logger("applet." .. (os.getenv("VIEW_APP") or "")):setLevel("warn")
require("jive.JiveMain")
