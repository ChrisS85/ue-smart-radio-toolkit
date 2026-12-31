# Subsonic 1.0.0

A Subsonic / OpenSubsonic browser and player for the UE Smart Radio Toolkit's
Standalone Radio stack.

- Home menu entry **Subsonic** and Settings entry **Subsonic server**.
- Browses artists, albums, favourites and playlists on the server and plays
  through Standalone Radio's player and the stock Now Playing screen.
- Supports two accounts, server-side transcoding, scrobbling and favourite
  lists bound to the preset keys.
- Registers the optional `subsonicStreamUrl` and `subsonicLookupStream`
  services used by the UPnP Renderer when both are installed.

## Install

Requires the UE Smart Radio Toolkit 1.1.80 or newer and the Standalone Radio
Apps package 1.0.21 or newer on the radio. Copy the zip into the Toolkit's
packages folder and install it on the card **3rd party packages**.

Configure the server under Home > Settings > Subsonic server.

## Files

```
subsonic-1.0.0
    package.ini
    README.md
    LICENSE
    Subsonic
        SubsonicMeta.lua        Home and Settings rows, services, defaults
        SubsonicApplet.lua      the browser, queue and playback integration
        SubsonicAccounts.lua   settings migration and account helpers
        strings.txt             UI strings
```