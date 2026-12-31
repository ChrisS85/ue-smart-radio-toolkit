<!-- MAKING_A_PACKAGE.md - how to package an app for the UE Smart Radio Toolkit: a first package step by step, the rules, what the radio offers an app, testing -->
# Making a 3rd Party Package

This page explains how to package your own app so that the UE Smart Radio Toolkit can install it on a UE Smart Radio or
Squeezebox Radio. A package is a zip file with your app and a short text file that describes it. The Toolkit does the
installing, updating and removing. You do not write an installer.

Apps for the radio are written in Lua. This page does not teach Lua. If you need help with that, use these:

- [SqueezePlay Applet Developing Guide](https://lyrion.org/reference/squeezeplay-applet/): how an app for the radio is written
- [Lua 5.1 Reference Manual](https://www.lua.org/manual/5.1/)

**You need**

| | |
|---|---|
| UE Smart Radio Toolkit | 1.1.80 or newer |
| Firmware on the radio | Community Firmware 9.0.2 r17160 or newer |
| Apps package on the radio | 1.0.21 or newer |
| For the package checker | Python 3.8 or newer. The checker is optional. |

**Start from an example**

| Example | What it shows |
|---|---|
| Example App | The smallest package that works. Section 1 builds it. |
| Kitchen Timer | An app with a list, its own screen, settings, music and an alarm |
| Weather | An app that reads from the internet and is also a screensaver |

Kitchen Timer and Weather are finished packages, on the
[download page](https://github.com/HieronymusFox/ue-smart-radio-toolkit/releases). The README in each one lists its files
and explains how to turn it into your own app.

## 1. Your first package

These steps build Example App. It adds a row to the radio's Home menu that opens a screen with one line of text. The
finished zip is [example-app-1.0.0.zip](example/example-app-1.0.0.zip).

### Step 1: Make the folders

```
example-app-1.0.0
    package.ini
    ExampleApp
        ExampleAppMeta.lua
        ExampleAppApplet.lua
```

The outer folder becomes the zip. The inner folder, `ExampleApp`, is the app. Only the inner folder is copied to the
radio.

Save all files as UTF-8 without BOM. In Notepad, select "UTF-8" as the encoding, not "UTF-8 with BOM".

### Step 2: Describe the package

Save this as `package.ini`:

```ini
[package]
kind = 3rd party
name = Example App
version = 1.0.0
author = Example Author
toolkit = 1.1.80
```

### Step 3: Add the app

Save this as `ExampleAppMeta.lua`. The radio runs this file each time it starts. It adds the row to the menu.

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

Save this as `ExampleAppApplet.lua`. The radio loads this file when the row is opened.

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

### Step 4: Check the package

[check_package.py](check_package.py) finds most mistakes before the package is on a radio. Save it beside the folder
`example-app-1.0.0`, open a terminal there and run:

```
python check_package.py example-app-1.0.0
```

The result:

```
PASS: Example App 1.0.0 by Example Author. App folder ExampleApp: 2 files, 1 KB.
```

If something is wrong, the checker names the file and says what to change. On Linux and macOS, use `python3`.

### Step 5: Make the zip

- Windows: right-click the folder `example-app-1.0.0` and select "Compress to ZIP file" (Windows 11), or "Send to" and
  "Compressed (zipped) folder" (Windows 10).
- Linux and macOS: `python3 -m zipfile -c example-app-1.0.0.zip example-app-1.0.0`

The checker also accepts the zip: `python check_package.py example-app-1.0.0.zip`

### Step 6: Install it

1. Open the Toolkit and select the radio.
2. On the card "3rd party packages", click "Select package".
3. Click the folder path under the title of the list. Copy your zip into the folder that opens.
4. Close the list and click "Select package" again. Select "Example App 1.0.0" and click "Select".
5. Click "Install 1.0.0". The radio restarts, which takes about 2 minutes.

On the radio, navigate to: Home > Example App.

### Step 7: Release a new version

1. Change your files.
2. Raise the version in `package.ini`, for example to `version = 1.0.1`.
3. Check, zip and install as before. The Toolkit now shows "Update".

Do not change the name of the app folder or the author. The Toolkit uses both to recognize the update.

## 2. The zip

```
example-app-1.0.0.zip
    example-app-1.0.0          any name
        package.ini            required
        README.md, LICENSE     optional, stay in the zip
        ExampleApp             required, the app folder, copied to the radio
```

- A zip holds one package, and a package has one app folder.
- Next to `package.ini` and the app folder, only `.txt` and `.md` files and files named `README`, `LICENSE`, `COPYING` or
  `NOTICE` are allowed.
- The unpacked size is at most 10 MB.
- The zip cannot have links or a password. Zip64 and compression methods other than Deflate are not supported.
- Files that Windows and macOS add, such as `Thumbs.db` and `.DS_Store`, are ignored.

## 3. package.ini

The first line is `[package]`. All five lines below it are required. Lines that begin with `;` or `#` are comments.
Put each comment on its own line.

| Line | Required | What to write | Example |
|---|---|---|---|
| `kind` | yes | Always `3rd party` | `kind = 3rd party` |
| `name` | yes | The name of your app as the Toolkit shows it. 1 to 24 letters, digits, single spaces and `. - _ ' & +`. The first is a letter or digit. A dot only inside a word. | `name = Example App` |
| `version` | yes | Three numbers with dots, each 0 to 9999, without leading zeros | `version = 1.0.0` |
| `author` | yes | Your name or a made-up one. 1 to 30 characters, the same ones as in `name`. | `author = Example Author` |
| `toolkit` | yes | Always `1.1.80`, the oldest Toolkit that can install the package | `toolkit = 1.1.80` |

The Toolkit does not accept any other lines.

## 4. The app folder

The name of the app folder identifies your app on the radio. Choose it once and keep it for every version.

**The name**

- 3 to 30 letters and digits, beginning with a capital letter: `ExampleApp`
- Not the name of an app that is already part of the radio, such as `Clock`, `Playback` or `AirPlay`. The checker has the
  full list.

**The files**

- Two files are required: `<folder>Meta.lua` and `<folder>Applet.lua`. Both begin with the exact name of the folder.
- You can add other files and folders. File names have up to 60 letters, digits and `. _ -`, without spaces. They cannot
  begin with a dot or a `-`, or end with a dot.
- At most 500 files and folders, no empty folders, and at most 90 characters in a path.
- Two names cannot differ only in capital letters. Names that Windows reserves, such as `Con` and `Aux`, are not allowed.
- Not allowed: `loadPriority.lua`, names that end in `settings.lua`, folders named `etc` or `root`, and kernels or kernel
  modules.

**Formats**

- Pictures: PNG or JPG, at most 480,000 pixels, for example 800 x 600.
- M4A files need their index at the beginning: `ffmpeg -i old.m4a -c copy -movflags +faststart new.m4a`
- Shell scripts begin with `#!/bin/sh` and have Linux line ends (LF).
- Programs are built for the radio's processor (see "Helper programs" in section 5).

On the radio, the folder is `/usr/share/jive/applets/ExampleApp`. A package cannot install files anywhere else.

## 5. Working with the radio

This section lists what is specific to this radio and to the Apps package: the menus, sound, helper programs and where
an app can save files.

### Menus

Your Meta file adds the row, as in step 3:

```
self:menuItem(id, menu, text, function, weight, nil, icon)
```

| Part | What to write |
|---|---|
| `id` | The name of your app folder. For a second row, add to it: `"ExampleAppSetup"`. |
| `menu` | The menu the row goes into, from the table below |
| `text` | The text of the row |
| `weight` | The position in the menu. Smaller numbers are higher. |
| `icon` | `"hm_myApps"` for the standard app icon. For your own icon, 41 x 41 pixels, see `WeatherMeta.lua`. |

| `menu` | Where it is on the radio |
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

These rows are already in the first three menus. Use their weights to place your row between them:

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

An app can also add a submenu, and move or hide rows, including those of other apps. The radio does not save these
changes. The Meta file makes them again at every start, and the menu is back to normal when your app is removed.

This Meta file adds a submenu "My Apps", moves Kitchen Timer into it, moves Settings above Live Radio and hides
On-Demand. It waits one second first, because some rows are not in the menu before that.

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

- The `id` of another package's row is usually the name of its app folder.
- Do not hide Settings. The Wi-Fi network is set there.
- To hide Now Playing, use `jiveMain:setCustomNode("appletNowPlaying", "hidden")`.

### Sound

Use `appSound` for all sound. It is part of the Apps package and works together with the stations, the wake alarm and
AirPlay.

```lua
-- above module(...):
-- local appletManager = appletManager

function ring(self)
	local ok, reason = appletManager:callService("appSound", { app = "ExampleApp", action = "tone", seconds = 10 })
	if not ok then
		log:warn("no sound: ", reason)
	end
end
```

`app` is the name of your app folder. `action` is one of these:

| `action` | What it does |
|---|---|
| `"tone"` | Rings a bell for `seconds` (1 to 300, or 60 if left out). It plays over anything else and also when the radio is switched off. It rings at the radio's volume, but never below 30. Any button stops it. |
| `"play"` with `file` | Plays a file from your app folder (at most 3 MB) or from an `http://` address. MP3 or M4A. |
| `"play"` with `stream` | Plays a radio station: an `http://` address, `.m3u` and `.pls` included. MP3 or AAC. |
| `"play"` with `preset` | Plays the station on preset button 1 to 6 |
| `"presets"` | Returns the names of the stations on the preset buttons. Empty buttons are left out. |
| `"pause"`, `"resume"` | Pauses and continues what your app plays |
| `"stopTone"`, `"stop"` | Stops your app's bell, or what your app plays |

These are optional, for `"play"`:

| Field | What it does |
|---|---|
| `title` | Shows Now Playing with this title |
| `picture` | An `http://` address of a picture for Now Playing |
| `artist`, `album`, `length` | More for Now Playing, with `file`. `length` is in seconds. |
| `type` | For an address without a file ending: `"audio/mpeg"`, `"audio/aac"` or `"audio/mp4"` |

`appSound` returns `true`, or `false` and a reason:

| Reason | Meaning |
|---|---|
| `"alarm"` | The wake alarm is ringing |
| `"off"` | The radio is switched off |
| `"no preset"` | The preset button is empty |
| `"not playing"` | There is nothing to pause or resume |
| `"other library"` | The radio is connected to a music server |
| `"bad request"` | A field is wrong. The radio's log says which one. |
| `"error"` | Anything else |

To follow what happens, add `onState = function(state) ... end`:

| State | Meaning |
|---|---|
| `"playing"`, `"paused"` | It plays or is paused |
| `"waiting"` | The connection was lost and the radio is trying again |
| `"ended"` | It played to the end |
| `"stopped"` | Your app, a button, the sleep timer or switching the radio off ended it |
| `"failed"` | The file or station could not be played |
| `"replaced"` | The wake alarm, a station or another app took over |

`play` stops the station that was on, and it does not come back by itself. Sound continues after your app is closed, so
stop it yourself if it should end with the screen. Later versions can add states and reasons. Ignore those you do not
know.

`KitchenTimerApplet.lua` uses most of this.

### Helper programs

A Lua app can start a program of its own, for example to use https or DLNA, or to show a web page on a phone. The program
goes into the app folder, and the Applet file starts it. Radio Viewer cannot run helper programs, so you need a radio to
test them.

The radio has an ARMv5 processor (ARM926EJ-S) without hardware floating point, and Linux 2.6.26. Programs must be static.
Use the musl C library, because current versions of glibc do not run on this kernel. This builds a C program with
[Zig](https://ziglang.org/):

```
zig cc -target arm-linux-musleabi -mcpu=arm926ej_s -Os -static -o examplehelper examplehelper.c
```

This sample answers `http://127.0.0.1:20500/` with the seconds since it was started:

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

Start it from the Applet file with `os.execute(START)`:

```lua
local START = [[pidof examplehelper >/dev/null || (]]
	.. [[for f in /proc/$$/fd/*; do f=${f##*/}; case $f in 0|1|2) ;; *) eval "exec $f>&-" 2>/dev/null ;; esac; done; ]]
	.. [[echo 5 >/proc/self/oom_adj; ]]
	.. [[nice -n 10 /usr/share/jive/applets/ExampleApp/examplehelper </dev/null >/dev/null 2>&1 &)]]
```

`START` does nothing if the program is already running. It also keeps the program from holding the radio's sound and
network open, lets the radio end it first when memory runs out, and gives the player priority. Change only the name and
the path of the program. The name has at most 15 characters.

To stop it: `os.execute("kill $(pidof examplehelper) 2>/dev/null")`

The app and the helper exchange data over a port on `127.0.0.1`, from 20000 to 29999. The helper takes a moment to
start, so try again if the first request fails.

### Settings and files

- `self:getSettings()` and `self:storeSettings()` keep your settings. They stay when the app is updated or removed.
- Save other files in `/etc/squeezeplay/userpath/ExampleApp`. Your app creates this folder itself.
- Do not save anything in the app folder. An update replaces it.
- Save when something changes, not on a timer. Every save writes to the flash memory.
- Do not put large files in `/tmp`. It uses the radio's memory.

## 6. Install, update and remove

| What the user does | What happens |
|---|---|
| Installs your app | The app folder is copied to the radio and checked, and the radio restarts. |
| Updates it | The new files replace the old ones and the radio restarts. Settings stay. An older version can be installed the same way. |
| Removes it | The app's files are deleted and the radio restarts. Settings stay. |
| Loses the connection during an install | The radio starts normally. The user installs the package again. |
| Updates the firmware | Your app is off until the Apps package is installed again. Settings stay. |
| Removes the Apps package | Your app is off until the Apps package is installed again. If the user does not keep the apps, it is deleted. |

A package that cannot be installed is grey in the Toolkit's list, with the reason:

| Reason | What to do |
|---|---|
| needs Toolkit 1.1.80 or newer | Update the Toolkit |
| requires the Apps package | Install the Apps package first |
| replaces files of the Apps package | Choose another name for the app folder |
| contains a kernel | Delete the kernel or kernel module |

It is also grey if it breaks a rule of sections 2 to 4, if an app folder with that name is on the radio already from
someone else, or if the radio does not have enough space.

## 7. Limits of the radio

| | |
|---|---|
| Memory | 62 MB in total. Only a few MB are free. |
| Space | About 8 MB for all 3rd party packages together |
| Screen | 320 x 240 pixels |
| Shell | BusyBox 1.18 `sh`. No bash, Python, Perl or curl. |
| Network in Lua | http only. For https, use a helper program. |

- Do not block the interface. If an app keeps it busy for 10 seconds, the radio can restart. This includes
  `os.execute` with a slow command.
- The Meta file must not wait, read from the network or run a command. It runs while the radio starts.
- Limit everything that can grow, such as lists, downloads and logs.
- An app has full access to the radio. Do not write passwords to the log.

## 8. Testing

**Radio Viewer** shows your app on a Windows PC, with the radio's screen, buttons and sound. Start `Radio Viewer.exe`,
click "Select folder" and select the folder that holds `package.ini`. The app starts again each time you save a file.
Radio Viewer does not run helper programs or shell commands. Test on a radio before you give the package to anyone.

**The package checker** finds mistakes in the package and in the form of the Lua files. `PASS` does not mean that the app
works.

**The radio's log** shows Lua errors. In a web browser, open `http://<the radio's address>/` and select System Logs. The
Toolkit shows the address. Search for the name of your app folder.

| Problem | What to check |
|---|---|
| The row is not in the menu | The name of the Meta file, then the log |
| The row does nothing | The name of the Applet file, then the log |
| The radio restarts when the app opens | A loop or a command that takes too long |
| The radio keeps restarting after the install | The Meta file. After three failed starts the radio starts without added apps. Remove the package with the Toolkit. |

## 9. Before you share it

1. The app folder, `name` and `author` are your own.
2. The checker prints `PASS` for the zip.
3. The version is higher than the last one you shared.
4. You installed it on a radio, opened and closed it, and restarted the radio.
5. You updated it from the last version, and the settings were still there.
6. You tried it without a network connection.
7. You removed it, and the radio started normally.
8. Your download page says which Toolkit version and Apps package it requires.

## 10. Using an AI assistant

Give the assistant this page, `check_package.py` and the Kitchen Timer folder. Tell it:

- Use only the files, lines and functions named here, used in Kitchen Timer or Weather, or named in the SqueezePlay
  guide linked above. Do not guess function names. The checker does not find them.
- Write Lua 5.1.
- Ask for the names of the app and the author.
- Run `check_package.py` after every change until it prints `PASS`. Change the package, not the checker.
