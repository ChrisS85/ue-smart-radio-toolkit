# Release Notes — Custom Wi-Fi Package 2.2.1.386_hf

| | |
|---|---|
| Version | 2.2.1.386_hf |
| Supported devices | UE Smart Radio and Squeezebox Radio, hardware revision below 9 |
| Required firmware | Squeezebox Radio firmware: Logitech 7.4.0 to 7.7.3, Community Firmware 8 or 9 |

## Summary

This package installs an updated Wi-Fi driver, updated Wi-Fi chip firmware and updated network scripts. It resolves
playback stalls, slow reconnects, dropouts and missing network addresses. No kernel change is required.

The fixes are in two sections. The first lists issues that can occur on this radio in normal use. The second, at the
end, lists issues in parts of the Wi-Fi software that this radio does not normally use.

## UE Smart Radio Related Fixes

### Connection

- Resolves an issue where Wi-Fi could hang during a large transfer.
- Resolves an issue where playback stalled for several seconds.
- Resolves an issue where reconnecting took 10 to 40 seconds.
- Resolves an issue where the radio lost its connection when the router changed its channel.
- Resolves an issue where the radio stopped receiving with some routers.
- Resolves an issue where an idle radio repeatedly lost its Wi-Fi connection.
- Resolves an issue where some networks could not be found or joined.
- Resolves an issue where some WPA2/WPA3 routers could crash the Wi-Fi chip.
- Resolves an issue where the radio did not reconnect after a router restart until the radio was restarted.
- Resolves an issue where Wi-Fi stayed off after a failed attempt to join a network. The network is now re-enabled
  automatically.
- Resolves an issue where the radio had no Wi-Fi after a firmware update. The radio now restarts automatically to
  restore it.
- Resolves a Wi-Fi reception issue with power saving turned on. Power saving remains off by default.
- Unencrypted data is refused on a protected network.

### Restarting Wi-Fi

- Resolves an issue where restarting Wi-Fi could hang.
- Resolves an issue where Wi-Fi could not be used again until the radio was restarted.
- Resolves a memory leak each time the radio reconnected.

### Network Address and Name

- Resolves an issue where the radio stopped renewing its IP address after Wi-Fi was restarted.
- Resolves an issue where several DHCP clients could run at the same time.
- Resolves an issue where the radio appeared on the network as `SqueezeboxRadio` instead of its own name.
- Resolves an issue where a radio name ending in "r" lost that letter.

## Other Changes

- The radio returns to Wi-Fi when the Ethernet cable is unplugged.
- If the package fails to start, the radio uses its stock Wi-Fi software.
- After a firmware update, the package is restored automatically.

| Setting | Package | Stock 9.0.2 |
|---|---|---|
| Wi-Fi power saving | Off | On |
| Scanning for networks | Passive | Active |
| Scan time per channel | 120 ms | 50 ms |
| Router changes its channel | The radio follows | The radio disconnects |

## Known Issues

- Only the first 800 bytes of a router's announcement are read. With a longer one, the radio may join without WMM (QoS). A
  WPA1-only network may not be found. Turning off WPS on the router can help.
- If the radio loses power twice in a row within 3 minutes of starting, it uses its stock Wi-Fi software for one start.
- After a firmware update, the radio uses its stock Wi-Fi software for one or two starts. It restarts by itself.
- If another program replaces `/etc/init.d/rcS.local`, the package is not restored after a firmware update. Install it
  again.

## General AR6002 Fixes

### Wi-Fi Driver

- Resolves crashes and hangs after a failed transfer or an unexpected message from the Wi-Fi chip.
- Resolves an issue where some error reports from the chip turned Wi-Fi off.
- Resolves a delay when the Wi-Fi status was read while the chip did not respond.
- Resolves memory and range errors in the handling of commands and messages.

### Wi-Fi Chip Firmware

- Power saving and WMM: frames are sent with the correct priority.
- Sending and receiving: resolves lost buffers and crashes with invalid or unusual frames.
- Network list: resolves a crash when the list was full.
- Commands: commands with an invalid length or value are refused.
- Resolves issues in Bluetooth coexistence, Cisco Compatible Extensions (CCX), ad-hoc mode and wake-on-wireless.

### Startup and Network Scripts

- A failed start of the Wi-Fi chip is detected more reliably.
- The package driver and chip firmware are only used together, and only on the chip they are built for.

## Source

Every change to the driver is in `source/driver/ar6000-changes.patch`. The corrected functions of the chip firmware are in
`source/firmware/`.
