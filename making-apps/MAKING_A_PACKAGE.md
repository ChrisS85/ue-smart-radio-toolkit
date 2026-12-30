<!-- MAKING_A_PACKAGE.md - how to make a 3rd party package for the UE Smart Radio Toolkit: the first package step by step, then the exact rules -->
# Making a 3rd Party Package

A package adds one app to a UE Smart Radio or Squeezebox Radio. It is one zip file with a short description,
`package.ini`, and one folder that holds the app. The UE Smart Radio Toolkit installs, updates and removes it. A package
contains no install script.

| | |
|---|---|
| Toolkit | 1.1.80 or newer: <https://github.com/HieronymusFox/ue-smart-radio-toolkit/releases>. The version is in the lower right corner of the window. |
| Radio | Community Firmware 9.0.2 r17160 or newer. The Toolkit shows it in the column "Firmware". |
| Apps package | 1.0.21 or newer, installed on the radio. |
| Knowledge | None for section 1 |

What is here:

| | |
|---|---|
| This document | The first package step by step, then the rules, then what an app can do |
| Radio Viewer | A Windows program that shows an app on a picture of the radio: screen, buttons, knobs, sound and log. For apps in Lua. An app with a helper program requires a radio (section 5). |
| Kitchen Timer | A complete app to copy from: a list, settings, a screen of its own, music, the presets of the radio and an alarm |
| Weather | An app that reads from the internet and is also a screensaver |

## 1. The first package

The result is a new row "Example App" in the radio's Home menu. Steps 1 to 5 make the zip. The finished zip:
[example-app-1.0.0.zip](example/example-app-1.0.0.zip).

### Step 1: Make the folders

Make a new folder, for example `Radio` in Documents. In it, make the folder `example-app-1.0.0` and, inside that one,
the folder `ExampleApp`.

```
Radio
    example-app-1.0.0
        package.ini
        ExampleApp
            ExampleAppMeta.lua
            ExampleAppApplet.lua
```

On Windows, first turn on View > Show > File name extensions in File Explorer. With it off, a file can be named
`package.ini.txt` and still appear as `package.ini`.

To save a file from Notepad: File > Save as, "Save as type" All files, "Encoding" UTF-8, not "UTF-8 with BOM". Copy only
the lines inside a box. A line of ``` does not belong to the file.

### Step 2: package.ini

Save this as `package.ini` in the folder `example-app-1.0.0`:

```ini
[package]
kind = 3rd party
name = Example App
version = 1.0.0
author = Example Author
toolkit = 1.1.80
```

### Step 3: The two Lua files

Save this as `ExampleAppMeta.lua` in the folder `ExampleApp`:

```lua
-- ExampleAppMeta.lua - adds the row "Example App" to the radio's Home menu
local oo         = require("loop.simple")
local AppletMeta = require("jive.AppletMeta")
local jiveMain   = jiveMain

module(...)
oo.class(_M, AppletMeta)

function jiveVersion(self)
	return 1, 1
end

function registerApplet(self)
	jiveMain:addItem(self:menuItem("ExampleApp", "home", "Example App",
		function(applet) applet:show() end, 80, nil, "hm_myApps"))
end
```

Save this as `ExampleAppApplet.lua` in the same folder:

```lua
-- ExampleAppApplet.lua - the screen that "Example App" opens
local oo       = require("loop.simple")
local Applet   = require("jive.Applet")
local Textarea = require("jive.ui.Textarea")
local Window   = require("jive.ui.Window")

module(...)
oo.class(_M, Applet)

function show(self)
	local window = Window("text_list", "Example App")
	window:addWidget(Textarea("text", "Hello from Example App."))
	self:tieAndShowWindow(window)
end
```

### Step 4: Check the folder

`check_package.py` finds most mistakes before the package is on the radio. It requires Python 3.8 or newer. On Windows,
open <https://www.python.org/downloads/>, press "Download Python install manager", open the downloaded file and select
"Install". Without Python, go on to step 5. A mistake in a Lua file then shows only on the radio (section 8).

1. Open [check_package.py](check_package.py), press the download button and save the file in the folder `Radio`.
2. Right-click an empty place in the folder `Radio` and select "Open in Terminal". A window for typed commands opens.
3. Type this line and press Enter. On Linux and macOS, write `python3` in place of `python`.

```
python check_package.py example-app-1.0.0
```

Result:

```
PASS: Example App 1.0.0 by Example Author. App folder ExampleApp: 2 files, 1 KB.
```

Any other line of the checker names a place, what is wrong there and what to do. If the terminal shows that Python was
not found, close it and open it again. If that does not help, Python is not installed.

### Step 5: Make the zip

- Windows: right-click the folder `example-app-1.0.0` and select "Compress to ZIP file" or "Compress to > ZIP File"
  (Windows 11), or "Send to > Compressed (zipped) folder" (Windows 10).
- macOS and Linux: `python3 -m zipfile -c example-app-1.0.0.zip example-app-1.0.0`

The zip file is now beside the folder. Its name is free. The checker accepts the zip too. After a correction, delete the
old zip and make a new one.

### Step 6: Install it

1. Start the Toolkit and select the radio.
2. Press "Select package" on the card "3rd party packages". In the list that opens, click the path under the title. The
   packages folder opens.
3. Copy the zip file into that folder, close the list and press "Select package" again.
4. Select "Example App 1.0.0" and press "Select". The card shows "Install Example App 1.0.0?" and "By Example Author.
   The radio will restart." For a radio without a backup, "Back up the radio first" is selected. A backup takes about 15
   minutes. To install without one, remove the check mark.
5. Press "Install 1.0.0". The restart takes about 2 minutes. The card then shows "Installed Example App 1.0.0." For an
   interrupted install, see section 6.

On the radio, navigate to: Home > Example App. The screen shows "Hello from Example App."

### Step 7: Make the next version

1. In `ExampleAppApplet.lua`, change the text `Hello from Example App.` Keep the quotation marks around it. For a
   quotation mark inside the text, write `\"`.
2. In `package.ini`, write `version = 1.0.1`.
3. Rename the outer folder to `example-app-1.0.1`. Do not rename the folder `ExampleApp`.
4. Repeat steps 4 to 6. In step 4, type the new name: `python check_package.py example-app-1.0.1`. In step 6, select
   "Example App 1.0.1". The button is now "Update". The old zip can stay in the packages folder.

### Step 8: Remove it

Press "Remove" on the card, then "Yes, remove". With several packages installed, select them in the list and press
"Remove". The radio restarts, and the row is gone from the Home menu.

### Step 9: Turn it into your own app

1. Copy the folder `example-app-1.0.1`. Name the copy after your app, for example `train-times-1.0.0`. Work in the
   copy.
2. Choose a name for the app folder, letters and digits without spaces, for example `TrainTimes`. Write it in place of
   `ExampleApp` everywhere: the app folder, the names of both Lua files, and inside both Lua files (Notepad: Edit >
   Replace).
3. In `package.ini`, write the name of your app, your name as the author, and `version = 1.0.0`. Section 3 lists the
   allowed characters.
4. In both Lua files, write the name of your app in place of `Example App`, and your own text.
5. Repeat steps 4 to 6 with your folder. The checker names every place that still has a name of the example. Your app is
   installed beside Example App. For its next version, repeat step 7.

An app that does more requires Lua (section 5) or an AI assistant (section 10).

## 2. The zip

```
example-app-1.0.0.zip
    example-app-1.0.0          any name
        package.ini            required
        README.md, LICENSE     optional, stay in the zip
        ExampleApp             required, the app folder: everything in it goes to the radio
```

- One package per zip, one app folder per package.
- Beside `package.ini` and the app folder, only `.txt` and `.md` files and files named `README`, `LICENSE`, `COPYING` or
  `NOTICE` are allowed. They are not copied to the radio.
- Ignored: names beside `package.ini` that begin with a dot, and everywhere `.DS_Store`, `__MACOSX`, `._*`, `Thumbs.db`
  and `desktop.ini`.
- Everything in the zip together, ignored files included, has at most 10 MB, unpacked.
- Links, passwords, 64-bit zips (zip64) and compression methods other than Deflate are not allowed.

## 3. package.ini

A text file in UTF-8. The line `[package]` stands above the others. Every other line has the form `name = value`, in any
order, each once. Empty lines and lines that begin with `;` or `#` are ignored. A line that is not in this table makes
the package not valid.

| Line | Required | Value | Example |
|---|---|---|---|
| `kind` | yes | Always `3rd party` | `kind = 3rd party` |
| `name` | yes | The app's name as the Toolkit shows it. 1 to 24 letters, digits, single spaces and `. - _ ' & +`. The first is a letter or digit. A dot only inside a word. Accented Latin letters are allowed. Not a name that is in use (section 4). | `name = Example App` |
| `version` | yes | Three numbers with dots, each 0 to 9999, no zeros in front, nothing else. | `version = 1.0.0` |
| `author` | yes | The name of the maker, real or not. 1 to 30 characters, as in `name`. A dot is allowed everywhere. | `author = Example Author` |
| `toolkit` | yes | Always `1.1.80` for the lines of this table. | `toolkit = 1.1.80` |

Capital letters count: `Name` is not a known line. Quotation marks around a value and a comment after it are not
allowed.

## 4. The app folder

The name of the app folder identifies the app. Keep this name and the line `author` for all versions. A package with the
same app folder and author is an update. With another author it cannot be installed.

- 3 to 30 letters and digits. The first is a capital letter: `ExampleApp`.
- Not a name that is in use on the radio, such as `Clock`, `Playback` or `AirPlay`, also not with other capital letters.
  The list is in `check_package.py`.
- Required files: `<folder>Meta.lua` and `<folder>Applet.lua`, with the same capital letters as the folder.
- Other files and subfolders are allowed. Their names have up to 60 letters, digits and `. _ -`. The first and the last
  are not a dot, and the first is not a `-`. No spaces.
- Two names may not differ only in capital letters.
- Names that Windows does not allow, such as `Con`, `Aux`, `Nul` and `Com1`, are not allowed.
- The path from the app folder on has at most 90 characters.
- At most 500 files and folders. No empty folders.
- Not allowed: `loadPriority.lua`, names that end in `settings.lua`, and subfolders named `etc` or `root`.
- PNG and JPG pictures have at most 480,000 pixels, for example 800 x 600.
- An M4A file has its index at the beginning (`ffmpeg -i old.m4a -c copy -movflags +faststart new.m4a`).
- A shell script begins with `#!/bin/sh` and has Linux line ends (LF). Other text files can also have Windows line ends.
- A program is built for the radio's processor, ARMv5 (section 5). No kernel and no kernel module.

On the radio the folder is `/usr/share/jive/applets/ExampleApp`. A package cannot place files anywhere else. The Toolkit
makes programs and shell scripts executable.

## 5. Writing the app

The radio's interface is SqueezePlay. Its apps are called applets and are written in Lua 5.1. One difference from Lua on a
PC: the radio calculates `a * b ^ c` as `(a * b) ^ c`. Write `a * (b ^ c)`.

### How an app is loaded

1. At each start, the radio runs the Meta file of every app before it draws the first screen. The Meta file only adds
   the menu row and the first settings. It must not wait, read from the network or run a command.
2. The Applet file is loaded when the row is opened, or at the start by `configureApplet` (below).
3. When the last window shown with `self:tieAndShowWindow(window)` is closed, the app is taken out of memory, unless its
   function `free` returns `false` ("Timers and messages"). Values in `self` and in local variables are lost. Keep what
   must stay in the settings.

A Lua error while an app is loaded does not stop the others. The app with the error is missing from the menu or does not
open, and the error is in the radio's log.

### module(...)

After `module(...)`, only the app's own functions and the names that were made `local` above it exist. Everything else
requires a line above it:

| Name | Line |
|---|---|
| The parts of a screen | `local Window = require("jive.ui.Window")`, and `jive.ui.` with the name for every part below |
| `string`, `table`, `math`, `os`, `io`, `json` | `local os = require("os")` |
| `pairs`, `ipairs`, `tostring`, `tonumber`, `print` and Lua's other functions | `local pairs = pairs` |
| `jive`, `jiveMain`, `appletManager`, `jnt` | `local jiveMain = jiveMain` |

`log` exists inside the functions of the Meta and the Applet file without a line. `log:warn("text")` writes to the
radio's log.

### The menu row

```
self:menuItem(id, place, text, function(applet) ... end, weight, nil, icon)
```

| Part | Meaning |
|---|---|
| `id` | The name of the app folder. For a second row, add to it: `"ExampleAppSetup"`. |
| `place` | The menu that contains the row, from the list below or a new one |
| `text` | The text of the row, or a name from `strings.txt` |
| `weight` | The position in the menu. A smaller number is higher. |
| `icon` | `"hm_myApps"` for the general app icon |

For a picture of its own, a PNG file of 41 x 41 pixels in the app folder, keep the row in `local item` and write after
`jiveMain:addItem(item)`: `item.icon:setValue(Surface:loadImage("applets/ExampleApp/icon.png"))`.

### Where the row goes

The row can go in any of these menus, at any position:

| `place` | Menu |
|---|---|
| `"home"` | Home |
| `"standaloneRadio"` | Home > Live Radio |
| `"onDemand"` | Home > On-Demand |
| `"extras"` | Home > Extras. Hidden while it is empty. |
| `"games"` | Home > Extras > Games. Hidden while it is empty. |
| `"settings"` | Home > Settings |
| `"settingsAudio"` | Settings > Audio Settings |
| `"settingsBrightness"` | Settings > Brightness |
| `"screenSettings"` | Settings > Screen |
| `"screenSettingsNowPlaying"` | Settings > Screen > Now Playing |
| `"advancedSettings"` | Settings > Advanced |
| `"networkSettings"` | Settings > Advanced > Networking |
| `"advancedSettingsBetaFeatures"` | Settings > Advanced > Beta Features |
| `"factoryTest"` | Settings > Advanced > Factory Test |

The rows that are already in the first three menus:

| Menu | Row | `weight` | `id` |
|---|---|---|---|
| Home | Now Playing | 1 | `appletNowPlaying` |
| | Live Radio | 45 | `standaloneRadio` |
| | On-Demand | 46 | `onDemand` |
| | Settings | 1005 | `settings` |
| Live Radio | My Radio Stations | 10 | `liveRadioStations` |
| | Search | 20 | `liveRadioSearch` |
| | iHeartRadio | 30 | `liveRadioIHeart` |
| | TuneIn | 40 | `liveRadioTuneIn` |
| | Radio Browser | 50 | `liveRadioBrowser` |
| | RadioFeeds UK & Ireland | 60 | `liveRadioFeeds` |
| | SiriusXM | 70 | `liveRadioSiriusXM` |
| On-Demand | LiveOne | 10 | `onDemandLiveOne` |
| | Pandora | 20 | `onDemandPandora` |
| | SoundCloud | 30 | `onDemandSoundCloud` |
| | Bandcamp | 40 | `onDemandBandcamp` |

This puts a radio app into Live Radio, between TuneIn and Radio Browser:

```
jiveMain:addItem(self:menuItem("ExampleApp", "standaloneRadio", "Example App",
	function(applet) applet:show() end, 45, nil, "hm_myApps"))
```

A streaming app plays its music with the function `play` (see "Sound").

### Add a submenu, move and hide rows

An app can also change the rest of the menu. It can add a submenu, move rows and hide rows, including the rows of other
apps.

The radio does not save these changes. The Meta file makes them again each time the radio starts. When the app is
removed, the radio restarts and the menu returns to normal.

The example makes three changes:

- Adds a submenu named "My Apps" and moves Kitchen Timer into it
- Moves Settings up, above Live Radio
- Hides On-Demand

The changes are inside a one-second timer. Without it, the rows of some apps are not in the menu yet and cannot be
moved.

```lua
-- ExampleAppMeta.lua - changes the radio's Home menu
local oo         = require("loop.simple")
local AppletMeta = require("jive.AppletMeta")
local Timer      = require("jive.ui.Timer")
local jiveMain   = jiveMain

module(...)
oo.class(_M, AppletMeta)

function jiveVersion(self)
	return 1, 1
end

-- moves the row of any app to a menu and a position
local function put(id, place, weight)
	local item = jiveMain:getMenuItem(id)
	if item then	-- nil: this radio does not have the row
		jiveMain:removeItem(item)
		item.node, item.weight, item.weights = place, weight, nil
		jiveMain:addItem(item)
	end
end

function registerApplet(self)
	jiveMain:addItem(self:menuItem("ExampleApp", "home", "Example App",
		function(applet) applet:show() end, 80, nil, "hm_myApps"))
	jiveMain:addNode({ id = "ExampleAppGroup", node = "home", text = "My Apps", weight = 47, iconStyle = "hm_myApps" })

	Timer(1000, function()
		put("KitchenTimer", "ExampleAppGroup", 10)
		put("settings", "home", 20)
		put("onDemand", "hidden", 1)
	end, true):start()
end
```

| Line | Meaning |
|---|---|
| `jiveMain:addNode({ id = ..., node = place, ... })` | Adds a submenu to any menu of the list above. It appears when it has a row. Its `id` is the `place` of its rows. |
| `put(id, place, weight)` | Moves a row to any menu of the list above, or to a submenu. With the `place` `"hidden"`, it hides the row. The app itself still works. |
| `jiveMain:getMenuItem(id)` | A row, or `nil` |

- The row of a package has the `id` from its `menuItem` line, usually the name of the app folder. This line in the timer
  writes every `id` to the log, with `local pairs = pairs` above `module(...)`:
  `for id, item in pairs(jiveMain:getMenuTable()) do log:warn(id, " in ", item.node) end`
- All rows can be moved and hidden, also Live Radio and On-Demand with everything in them.
- Do not hide Settings. The Wi-Fi network is set there.
- The user can move rows too: hold the large knob on a row. At the next start, the rows that an app moves are back at the
  app's position.
- The radio adds Now Playing again while it runs, at its own position. For a row above it, use the `weight` 0. To hide it,
  use `jiveMain:setCustomNode("appletNowPlaying", "hidden")`.

### An app with a list, settings and text entry

This is Example App 1.1.0. It shows the time and a note in a text size that is set on the radio. The finished zip:
[example-app-1.1.0.zip](example/example-app-1.1.0.zip).

Add this to `ExampleAppMeta.lua`. These are the settings until the user changes them.

```lua
function defaultSettings(self)
	return { size = 32, note = "My note" }
end
```

Replace `ExampleAppApplet.lua` with this file:

```lua
-- ExampleAppApplet.lua - the time and a note, with a choice of the text size
local ipairs, tostring = ipairs, tostring
local os          = require("os")
local oo          = require("loop.simple")
local Applet      = require("jive.Applet")
local Font        = require("jive.ui.Font")
local RadioButton = require("jive.ui.RadioButton")
local RadioGroup  = require("jive.ui.RadioGroup")
local SimpleMenu  = require("jive.ui.SimpleMenu")
local Textarea    = require("jive.ui.Textarea")
local Textinput   = require("jive.ui.Textinput")
local Window      = require("jive.ui.Window")

module(...)
oo.class(_M, Applet)

-- a list
function show(self)
	local window = Window("text_list", "Example App")
	window:addWidget(SimpleMenu("menu", {
		{ text = "Time and note", callback = function() self:showNote() end },
		{ text = "Text size",     callback = function() self:chooseSize() end },
		{ text = "Change note",   callback = function() self:changeNote() end },
	}))
	self:tieAndShowWindow(window)
end

-- a text in its own size that changes every second
function showNote(self)
	local settings = self:getSettings()
	local function text()
		return os.date("%H:%M:%S") .. "\n" .. settings.note
	end
	local window = Window("text_list", "Time and note")
	window:setSkin({ large = {
		w          = 320,
		padding    = { 10, 10, 10, 10 },
		font       = Font:load("fonts/FreeSansBold.ttf", settings.size),
		lineHeight = settings.size + 6,
		fg         = { 0xE7, 0xE7, 0xE7 },
	} })
	local area = Textarea("large", text())
	window:addWidget(area)
	window:addTimer(1000, function() area:setValue(text()) end)
	self:tieAndShowWindow(window)
end

-- one of several values: the current one is marked, the new one is saved
function chooseSize(self)
	local settings = self:getSettings()
	local window = Window("text_list", "Text size")
	local group = RadioGroup()
	local rows, current = {}, 1
	for i, size in ipairs({ 16, 24, 32, 48 }) do
		if size == settings.size then
			current = i
		end
		rows[i] = {
			text  = tostring(size),
			style = "item_choice",
			check = RadioButton("radio", group, function()
				settings.size = size
				self:storeSettings()
				window:hide()
			end, size == settings.size),
		}
	end
	local menu = SimpleMenu("menu", rows)
	menu:setSelectedIndex(current)
	window:addWidget(menu)
	self:tieAndShowWindow(window)
end

-- a text entered with the knob, 1 to 60 characters
function changeNote(self)
	local settings = self:getSettings()
	local window = Window("input", "Change note")
	window:addWidget(Textinput("textinput", Textinput.textValue(settings.note, 1, 60), function(_, note)
		settings.note = tostring(note)
		self:storeSettings()
		window:hide()
		return true
	end))
	self:tieAndShowWindow(window)
end
```

### Screens

The screen has 320 x 240 pixels.

| Part | Use |
|---|---|
| `Window("text_list", title)` | A screen. `window:addWidget(part)` adds a part, `self:tieAndShowWindow(window)` shows the screen, `window:hide()` closes it. |
| `Textarea("text", text)` | Text, 16 pixels high. Long lines are wrapped, and the knob scrolls. `area:setValue(text)` changes it. `\n` begins a new line. |
| `window:setSkin(...)` | Another text size, as in the example. `w` is required: without it the interface stops. |
| `SimpleMenu("menu", rows)` | A list. `menu:setSelectedIndex(2)` selects the second row, `menu:setText(rows[2], text)` changes its text. |
| A row | `{ text = "Row", callback = function() ... end }`. The function returns nothing. A text longer than the row scrolls while the row is selected. |
| `Checkbox("checkbox", function(_, isSelected) ... end, on)` | On or off, in a row: `{ text = "Row", style = "item_choice", check = Checkbox(...) }` |
| `RadioButton`, `RadioGroup` | One of several values, as in the example |
| `Textinput` | Text entry, as in the example |
| `Choice("choice", { "Off", "On" }, function(_, number) ... end, 1)` | A value that changes with each press, in a row as `Checkbox` |
| `Label(style, text)` | One line of text with a style of its own from `window:setSkin(...)`. `label:setValue(text)` changes the text, `label:setStyle(style)` the style. |
| A part at a fixed place | In its style: `position = jive.ui.LAYOUT_NONE, x = 10, y = 62, w = 128, h = 90, align = "right"`. `y` counts from the top of the screen; the title ends at 34. The bottom line begins at 216. |
| `style = "item_no_arrow"` | In a row: no arrow at its end |
| `window:addListener(jive.ui.EVENT_SCROLL, function(event) ... end)` | The large knob. `event:getScroll()` is the number of steps, negative to the left. The function returns `jive.ui.EVENT_CONSUME`. |
| `ScrollAccel` | Larger steps when the knob is turned fast: `local accel = ScrollAccel()`, then `accel:event(event, value, value, 1, most)` in place of `event:getScroll()`. `most` is the largest value. |
| `window:addActionListener("go", self, function() ... end)` | A press of the large knob. `"back"` is the Back button. `EVENT_CONSUME` ends it there, `EVENT_UNUSED` leaves it to the radio. |
| `window:hideOnAllButtonInput()` | Any button closes the screen |
| `window:setAllowScreensaver(false)` | The screen stays. Without it, the radio shows Now Playing or the screen saver over it, also when music begins. |
| `window:addTimer(1000, function() ... end)` | Runs the function every 1000 ms while the window is on the screen, not while another window or the screen saver covers it |
| `window:addListener(jive.ui.EVENT_WINDOW_POP, function() ... end)` | Runs the function when the window is closed |
| `window:playSound("WINDOWSHOW")` | A short sound of the interface. The user can turn these sounds off. |

`os.date` gives the local time. After `local now = os.date("*t")`, the date is `now.year`, `now.month` and `now.day`. A
year before 2010 means that the clock is not set yet. The clock can be corrected at any time: measure a duration with a
`Timer` or with `Framework:getTicks()`, which counts milliseconds.

### Timers and messages

A `Timer` also runs while the window is covered or closed. This countdown ends with a message, also over the screen
saver.

```lua
-- above module(...):
-- local Timer         = require("jive.ui.Timer")
-- local appletManager = appletManager

function startCountdown(self, minutes)
	if self.countdown then
		self.countdown:stop()
	end
	self.countdown = Timer(minutes * 60000, function()
		self.countdown = nil
		self:showMessage()
	end, true)	-- once; without true again and again
	self.countdown:start()
end

function showMessage(self)
	appletManager:callService("deactivateScreensaver")
	local window = Window("text_list", "Example App")
	window:addWidget(Textarea("text", "Time is up."))
	window:setAllowScreensaver(false)
	self:tieAndShowWindow(window)
end

-- false: stay in memory after the last window is closed
function free(self)
	return not self.countdown
end
```

`appletManager:callService("restartScreenSaverTimer")` lets the screen saver come again when the message is over.
`Framework:isWindowInStack(window)` tells whether a window is still open. An app also has to stay in memory while its sound
plays and it shows the state.

### Settings and files

`self:getSettings()` gives the settings, `self:storeSettings()` saves them in
`/etc/squeezeplay/userpath/settings/ExampleApp.lua`. Each saving writes to the flash memory: save when a value changes,
not on a timer. After an update, a value that is new in this version is missing: `settings.size or 32`.

Other files that an app writes go into `/etc/squeezeplay/userpath/ExampleApp`. The app creates this folder itself:
`os.execute("mkdir -p /etc/squeezeplay/userpath/ExampleApp")`. An app must not write into its own app folder: an update
replaces it. Large temporary files must not go into `/tmp`: it is in the radio's memory.

### Texts in several languages

Optional. Save the texts as `strings.txt` in the app folder, in UTF-8. The language is the one set on the radio. A name
in capital letters, digits and `_` is on a line of its own. Below it, each language has a line: TAB, language, TAB,
text. `EN` is required for every name. It is used when a language is missing. The others are
`CS DA DE ES FI FR IT NL NO PL RU SV`. `\n` in a text begins a new line. Empty lines and lines that begin with `#` are
ignored.

```
EXAMPLEAPP_TITLE
	DE	Beispiel
	EN	Example App

EXAMPLEAPP_HELLO
	DE	Hallo von Example App.
	EN	Hello from Example App.
```

In the Meta file, the name is the text of the row: `self:menuItem("ExampleApp", "home", "EXAMPLEAPP_TITLE", ...)`. In
the Applet file, `self:string("EXAMPLEAPP_HELLO")` takes the place of a text, for example in `Window` and `Textarea`. To
join it with other text: `tostring(self:string("EXAMPLEAPP_HELLO")) .. " 1"`.

### Network

This reads `http://example.com/status.json` without stopping the interface. `showAnswer` is a function of the app.

```lua
-- above module(...):
-- local RequestHttp = require("jive.net.RequestHttp")
-- local SocketHttp  = require("jive.net.SocketHttp")
-- local jnt         = jnt

function read(self)
	local http = SocketHttp(jnt, "example.com", 80, "ExampleApp")
	http:fetch(RequestHttp(function(body, err)
		if err then
			http:close()
			log:warn("no answer: ", err)
		elseif body then
			http:close()
			self:showAnswer(body)
		end
	end, "GET", "/status.json"))
end
```

With an empty answer, the function is not called. These parts support http, not https. `json.decode(text)` reads JSON.

### An app that runs without being opened

With this function in the Meta file, the app is loaded during the start of the radio. The Applet file and its function
`init(self)` then run at every start too. They must not wait: start a `Timer` in `init`. An app that also has windows
stays in memory when its function `free` returns `false`.

```lua
-- Meta file, with local appletManager = appletManager above module(...)
function configureApplet(self)
	appletManager:loadApplet("ExampleApp")
end
```

### A helper program

An app can have a program of its own beside its Lua files, for example for https, a web page for a phone, or DLNA. The
Applet file starts it, not the Meta file.

Radio Viewer does not run helper programs: it shows the screens of the app only. An app with a helper program is tested
on a radio.

The radio has an ARM926EJ-S processor (ARMv5TE, no hardware floating point) and Linux 2.6.26. A program is linked
statically. A program built with a current glibc does not run on this kernel. This line builds a C program with Zig and
the musl C library.

```
zig cc -target arm-linux-musleabi -mcpu=arm926ej_s -Os -static -o examplehelper examplehelper.c
```

A small helper in C. The app folder contains `examplehelper`, not the C file.

```c
/* examplehelper.c - answers http://127.0.0.1:20500/ with the seconds since it was started */
#include <arpa/inet.h>
#include <signal.h>
#include <stdio.h>
#include <sys/socket.h>
#include <time.h>
#include <unistd.h>

int main(void)
{
	struct sockaddr_in address = { .sin_family = AF_INET, .sin_port = htons(20500) };
	struct timespec start, now;
	char text[256];
	int on = 1, listener = socket(AF_INET, SOCK_STREAM, 0);

	address.sin_addr.s_addr = htonl(INADDR_LOOPBACK);	/* only from the radio itself */
	setsockopt(listener, SOL_SOCKET, SO_REUSEADDR, &on, sizeof on);
	if (bind(listener, (struct sockaddr *)&address, sizeof address) || listen(listener, 4))
		return 1;
	signal(SIGPIPE, SIG_IGN);
	clock_gettime(CLOCK_MONOTONIC, &start);

	for (;;) {
		int caller = accept(listener, NULL, NULL);
		if (caller < 0)
			continue;
		read(caller, text, sizeof text);
		clock_gettime(CLOCK_MONOTONIC, &now);
		int length = snprintf(text, sizeof text,
			"HTTP/1.0 200 OK\r\nContent-Type: application/json\r\n\r\n{\"seconds\":%ld}", (long)(now.tv_sec - start.tv_sec));
		write(caller, text, length);
		close(caller);
	}
}
```

In the Applet file, `os.execute(START)` starts it, and `os.execute("kill $(pidof examplehelper) 2>/dev/null")` stops it.

```lua
local START = [[pidof examplehelper >/dev/null || (]]
	.. [[for f in /proc/$$/fd/*; do f=${f##*/}; case $f in 0|1|2) ;; *) eval "exec $f>&-" 2>/dev/null ;; esac; done; ]]
	.. [[echo 5 >/proc/self/oom_adj; ]]
	.. [[nice -n 10 /usr/share/jive/applets/ExampleApp/examplehelper </dev/null >/dev/null 2>&1 &)]]
```

Keep all parts of `START`. The name of the program has at most 15 characters.

The app and the helper exchange data over a port of `127.0.0.1`. Choose a port from 20000 to 29999. The app reads the
helper above as in "Network", with `SocketHttp(jnt, "127.0.0.1", 20500, "ExampleApp")` and the path `"/"`. The first
answer comes a moment after the start: read again with a `Timer` after an error.

### Sound

The Apps package has one function for sound, `appSound`. What is described here stays the same in later versions.

This app has three rows. A press plays the sound, the next press stops it. `melody.mp3` is a file in the app folder, for
example the one of Kitchen Timer.

```lua
-- ExampleAppApplet.lua - three sounds; a press plays one, the next press stops it, and the row shows the state
local ipairs        = ipairs
local oo            = require("loop.simple")
local Applet        = require("jive.Applet")
local SimpleMenu    = require("jive.ui.SimpleMenu")
local Window        = require("jive.ui.Window")
local jive          = jive
local appletManager = appletManager

module(...)
oo.class(_M, Applet)

local SOUNDS = {
	{ text = "Bell",    action = "tone", seconds = 10 },
	{ text = "Melody",  action = "play", file = "melody.mp3" },	-- in the app folder
	{ text = "Station", action = "play", stream = "http://ice1.somafm.com/groovesalad-128-mp3" },
}
local IS_OVER = { ended = true, stopped = true, failed = true, replaced = true }

-- the sound function of the Apps package
local function sound(request)
	request.app = "ExampleApp"
	return appletManager:callService("appSound", request)
end

local function silence()
	sound({ action = "stopTone" })
	sound({ action = "stop" })
end

function show(self)
	local window = Window("text_list", "Example App")
	local rows, current, menu = {}, nil, nil
	for i, entry in ipairs(SOUNDS) do
		rows[i] = { text = entry.text, callback = function()
			local before = current
			current = nil
			silence()
			if before then
				menu:setText(rows[before], SOUNDS[before].text)
			end
			if before == i then
				return	-- the second press: only stop
			end
			entry.onState = function(state)
				if current == i then
					menu:setText(rows[i], entry.text .. ": " .. state)
					if IS_OVER[state] then
						current = nil
					end
				end
			end
			local ok, reason = sound(entry)
			if ok then
				current = i
			else
				menu:setText(rows[i], entry.text .. ": " .. reason)
			end
		end }
	end
	menu = SimpleMenu("menu", rows)
	window:addWidget(menu)
	-- without this line, the sound goes on after the window is closed
	window:addListener(jive.ui.EVENT_WINDOW_POP, silence)
	self:tieAndShowWindow(window)
end
```

| `action` | Result |
|---|---|
| `"tone"` | A bell for `seconds` (1 to 300; 60 if left out), over whatever plays and also with the radio switched off. It is as loud as the volume of the radio, at least as at volume 30. Any button stops it and does nothing else. With headphones plugged in, it is only in the headphones. |
| `"play"` with `file` | A sound with an end: a file in the app folder, for example `"melody.mp3"` (at most 3 MB), or an `http://` address. MP3, or M4A with its index at the beginning (section 4). To repeat it, call `play` again at `"ended"`; the gap is about 0.3 seconds. |
| `"play"` with `stream` | A radio station: an `http://` address, also of an `.m3u` or `.pls` list. MP3 or AAC. When the connection breaks off, the radio tries for 5 minutes to connect again. |
| `"play"` with `preset` | The station on a preset button of the radio, 1 to 6. To save one: play a station and hold the button for 2 seconds, in Radio Viewer too. |
| `"presets"` | The answer is a table with the names of the stations by the number of the button. An empty button is missing in it: `for number = 1, 6 do if presets[number] then ... end end`. |
| `"pause"`, `"resume"` | For what this app plays, from the state `"playing"` on. A file goes on where it was, a station with what is on then. A file from an address can fail after a long pause. |
| `"stopTone"`, `"stop"` | End this app's tone, or what it plays. |

`play` stops the station or song of before, which does not come back by itself. The Play button plays a station again; of
Pandora, LiveOne, SoundCloud and Bandcamp it plays only the last song, from its beginning.

A sound goes on when the app is closed. To end it with the screen, use `EVENT_WINDOW_POP` as in the example. To show it again
when the app is opened again, keep the state in `self` and return `false` from `free` while it plays.

A file at the loudness of a radio station has a mean volume of about -15 dB (`ffmpeg -i melody.mp3 -af volumedetect -f null -`).

`play` is as loud as the volume of the radio, silent at 0. `Player:getLocalPlayer():volumeLocal(volume, true)` sets the
volume, 0 to 100, with `local Player = require("jive.slim.Player")` above `module(...)`. Use it only while your own sound
plays, and set the old volume back: `Player:getLocalPlayer():getVolume()`.

Optional: `title` opens Now Playing, but not again for a next title that follows at once. `picture` (an `http://` address) is
shown there, and with `file` also `artist`, `album` and `length` (seconds). `type` is for an address without an ending:
`"audio/mpeg"`, `"audio/aac"` or `"audio/mp4"`. A station of an app that the user saves on a preset button gets the name in
`title`, or the name of the app folder.

`app` is the name of the app folder. The answer is `true`, or `false` and a reason: `"alarm"` (the radio's alarm rings or has
just begun), `"not playing"`, `"no preset"` (the button is empty), `"bad request"` (the radio's log says what is wrong),
`"error"`, and for `play` and `resume` also `"off"` (the radio is switched off) and `"other library"` (the radio is connected
to a music server).

`onState` is optional. It is called after `appSound` has answered, with `"playing"`, `"paused"` or `"waiting"` (the connection
broke off), and at the end once with one of these. The radio's Pause button gives `"paused"`, and Play goes on.

- `"ended"`: played to the end.
- `"stopped"`: by this app or a button; what `play` plays also by the sleep timer or because the radio was switched off.
- `"failed"`: not found, not a sound, no sound for 30 seconds, or 5 minutes after the connection broke off.
- `"replaced"`: the alarm or another app began; what `play` plays also by a station. Your own next `tone` or `play` takes the
  place of the last one, and nothing is told for that: with several sounds, set the text or state of the others back
  yourself, as in the example.

Fields, states and reasons can be added later. An unknown field is ignored; ignore a state that is not listed here, and
take an unknown reason as `"error"`.

### Kitchen Timer, part by part

Start from the part that your app requires. All of it is in `KitchenTimerApplet.lua`.

| Function | What it shows |
|---|---|
| `show`, `updateRows` | A list whose rows change their text |
| `chooseTime` | A screen of its own: large numbers at fixed places, the knob, the press and Back |
| `chooseMusic`, `playMusic` | A station and the presets of the radio, one of several values |
| `chooseSound` | A sound that is heard when it is selected, and a value that changes with each press |
| `startTimer`, `showCountdown` | A timer that runs while the app is closed, and a time that is drawn twice a second |
| `ring` | A message with sound over everything else: the bell when the melody cannot play, the radio's own alarm first, a radio that was switched off is switched off again |
| `stayOn` | On battery a radio switches itself off after 20 to 30 minutes without sound or a button. This prevents it while the timer runs. |

## 6. Install, update, remove

| Action | Result |
|---|---|
| Install | The app folder is copied to the radio, each file is compared with the zip, and the radio restarts. |
| Update | The same app folder and author with another version. The new files replace the old ones and the radio restarts. Settings stay. An older version can be installed the same way. |
| The same version again | Installs the files of the zip again. Raise the version for every zip that is given to anyone. |
| Remove | Every installed file is deleted and the radio restarts. Settings and files in `/etc/squeezeplay/userpath` stay. |
| Interrupted install or update | The radio starts normally. Install the package again. |
| Firmware update | The app is not active until the Apps package is installed for the new firmware. Settings stay. |
| Apps package removed | With "Keep my apps and stations on the radio", the app is not active until the Apps package is installed again. Otherwise it is deleted. Settings stay. |

A package that cannot be installed is grey in the Toolkit's list, with the reason:

| Reason | What to do |
|---|---|
| needs Toolkit 1.1.80 or newer | Update the Toolkit |
| requires the Apps package | Install the Apps package first |
| replaces files of the Apps package | The app folder has the name of an app of that package. Choose another name. |
| contains a kernel | Delete the kernel or kernel module from the app folder |

These packages are also grey:

- A package that breaks a rule of sections 2 to 4. The checker names the place.
- A package whose app folder is on the radio already, from the firmware, from another author or not installed by the
  Toolkit.
- A package that requires more space than the radio has.

## 7. The radio

| | |
|---|---|
| Memory | 62 MB. A few MB are free. |
| Space for apps | About 8 MB for all 3rd party packages together. The Toolkit keeps the rest free for updates of the Apps package. |
| Shell | BusyBox 1.18 `sh`. No bash, Python, Perl or curl. |

- An app that keeps the interface busy for 10 seconds or more can restart the radio. Never wait in a loop, and never
  call `os.execute` with a command that takes long. Use timers, `RequestHttp` or a helper program.
- Set a limit for everything that grows: lists, downloaded data, log files.
- An app has full access to the radio. Do not store a password in the settings if a token is enough, and do not write
  passwords to the log.

## 8. Finding a fault

On the PC:

- `check_package.py` finds mistakes in the zip, `package.ini`, names, `strings.txt`, the form of Lua files, programs and
  scripts. `PASS` does not show whether the app works. The checker does not find a wrong function name such as
  `window:addWidgets`, a loop without an end, or what an app does to files outside its folder.
- Radio Viewer (Windows) shows the app as on the radio, with sound, the check of the folder and the log. Unzip it, start
  `Radio Viewer.exe`, press "Select folder" and select the folder with `package.ini`. After a change of a file the app
  starts again by itself. It does not run helper programs or shell commands, and it does not replace a test on a radio.
  Keys: Up and Down turn the large knob, Enter presses it, Escape is Back, 1 to 6 are the preset buttons, + and - the
  volume, P is Play, Space is Pause, O is Power.
- On macOS and Linux: SqueezePlay is the interface as a desktop program,
  <https://lyrion.org/players-and-controllers/squeezeplay>. The sound function is not in it.

On the radio:

| What happens | Look at |
|---|---|
| No row in the menu | The name of the Meta file, then the log. With a wrong name the log shows nothing. |
| The row does nothing | The name of the Applet file, then the log |
| The radio restarts when the app is opened | A loop or a command that takes too long |
| The radio restarts again and again after the install | The Meta file, or `init`. After three failed starts the radio starts without added apps. Remove the package with the Toolkit. |

The log is in a web browser at `http://<the radio's address>/` under System Logs. The address is in the Toolkit's column
"Address". Search for the name of the app folder, for example `Error while loading meta for ExampleApp`.

The source code of SqueezePlay with the applets of the firmware: <https://github.com/ralph-irving/squeezeplay>.

## 9. Checklist

1. The app folder, `name` and `author` are your own, not those of the example.
2. `check_package.py` prints `PASS` for the zip.
3. The version is higher than that of the last zip that was given to anyone, and the app folder has the same name.
4. The app was installed on a radio, opened, closed and opened again, also after one more restart. An app with a helper
   program: also with the helper stopped.
5. The app was updated from the last version, and its settings are still there.
6. The app was tried with the network disconnected.
7. The app was removed, and the radio starts without it.
8. The download page names the minimum Toolkit version and the Apps package.

## 10. For an AI assistant

- This document is complete for the package format. Do not add lines, files or scripts that it does not name.
- Ask the person for the name of the app and of the author. Do not invent an author. Until there is an answer, write
  `Example Author` and say that point 1 of section 9 is open.
- Begin with the files of section 1, with an example of section 5 or with Kitchen Timer.
- Write tabs in `strings.txt`, UTF-8 without BOM everywhere, and Lua 5.1: `goto`, `//`, `table.unpack` and integer types
  do not exist.
- Run `python check_package.py <folder>` after every change until it prints `PASS`. Correct the package, not the
  checker.
- Use only functions of Lua 5.1, functions shown in section 5 or used in Kitchen Timer, and functions found in the source
  code named in section 8. Do not guess function names: the checker does not find them. If the source code cannot be
  opened, leave the function out and tell the person what is missing.
- Say which points of section 9 were done and which were not.
