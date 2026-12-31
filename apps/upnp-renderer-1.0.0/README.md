# UPnP Renderer 1.0.0

A UPnP / DLNA MediaRenderer for the Squeezebox Radio, for use with the UE Smart
Radio Toolkit's Standalone Radio stack.

- Advertises the radio on the local network over SSDP and serves AVTransport and
  RenderingControl to UPnP controllers.
- Plays the controller's http or https stream through Standalone Radio's
  StreamPlayer and the stock Now Playing screen.
- Has a Settings entry **UPnP Renderer** to enable it and choose its port.
- Uses the optional `subsonicStreamUrl` and `subsonicLookupStream` services when
  the Subsonic applet is installed, to fix ambiguous MIME types and fill in a
  missing track length from the server.

## Install

Requires the UE Smart Radio Toolkit 1.1.80 or newer and the Standalone Radio
Apps package 1.0.21 or newer on the radio. Copy the zip into the Toolkit's
packages folder and install it on the card **3rd party packages**.

## Files

```
upnp-renderer-1.0.0
    package.ini
    README.md
    LICENSE
    UpnpRenderer
        UpnpRendererMeta.lua    Settings row, defaults
        UpnpRendererApplet.lua  the HTTP server, SSDP and UPnP actions
        UpnpPlayback.lua        the queue and stand-alone player handoff
        Ssdp.lua                SSDP discovery and announcements
        strings.txt             UI strings
```