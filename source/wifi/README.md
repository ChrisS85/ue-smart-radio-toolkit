# Custom Wi-Fi Package for UE Smart Radio and Squeezebox Radio

| | |
|---|---|
| Version | 2.2.1.386_hf |
| Supported devices | UE Smart Radio and Squeezebox Radio, hardware revision below 9 |
| Required firmware | Squeezebox Radio firmware: Logitech 7.4.0 to 7.7.3, Community Firmware 8 or 9. SSH enabled. |

## Overview

This package installs an updated Wi-Fi driver, updated Wi-Fi chip firmware and updated network scripts. It resolves
playback stalls, slow reconnects, dropouts and missing network addresses. No kernel change is required.

The stock Wi-Fi software stays on the radio. The radio uses it automatically if the package is disabled, fails to start
or does not support the installed firmware.

The fixes and known issues are listed in `RELEASE_NOTES.md`.

## Compatibility

| Firmware | Tested versions |
|---|---|
| Logitech | 7.4.0 r7790 to 7.7.3 r16676 |
| Community Firmware 8 | 8.0.1 r16924, 8.5.0 r16962, 8.5.3 r16974 |
| Community Firmware 9 | 9.0.1 r17084, 9.0.2 r17124, r17146, r17157, r17160, r17164 |

Other versions are checked by the installer. It stops if a version is not supported.

Not supported:

- Hardware revision 9 and later. These radios have another Wi-Fi chip.
- UE Smart Radio firmware (version 10 and later).

## Installation

### UE Smart Radio Toolkit

1. Copy `wifi-2.2.1.386_hf.zip` to the Toolkit's Packages folder.
2. Select the radio. On the Wi-Fi update card, click Select package and choose this package.
3. Click the Install or Update button. The radio restarts when the installation is complete.

### Manual

1. Copy the package folder to the radio:

       scp -O -r <package-folder> root@<radio-ip>:/tmp/firmware-driver

2. Check the radio and the package. This makes no changes:

       sh /tmp/firmware-driver/install.sh --check

3. Install and restart:

       sh /tmp/firmware-driver/install.sh && reboot

If the installation is interrupted, run the same command again.

| Exit code | Meaning |
|---|---|
| 0 | Completed. |
| 1 | Stopped by a check. Nothing was changed. |
| 2 | Incorrect usage. |
| 3 | Stopped before completion. Run the same command again. |

If you changed `/etc/network/wpa_action` or a script of this package yourself, the installer stops. `--force` installs
anyway and saves your file. `--uninstall` restores it.

## Verification

In the Toolkit, the Wi-Fi update card shows the installed version. Over SSH:

    cat /tmp/fw_in_use

| Result | Meaning |
|---|---|
| `/etc/ar6000/athwlan.bin` | The package is in use. |
| `/lib/atheros/athwlan.bin` | The stock Wi-Fi software is in use. The reason is in the log: `grep 'wlan:' /var/log/messages` |

## If the Package Does Not Start

The radio uses its stock Wi-Fi software in the same start. After two failed starts in a row, the next start uses the stock
software too. If that start is good for 3 minutes, the package is tried again at the following start.

A radio that is out of range of the router does not count as a failed start.

## Configuration

Restart the radio after each change.

| Setting | Effect |
|---|---|
| Create `/etc/ar6000.stock` | Uses the stock Wi-Fi software. Delete the file to return to the package. |
| Create `/etc/ar6000.nofollow` | The radio no longer follows the router to another channel. |
| Create `/etc/ar6000.nounhold` | Turns off the automatic reconnect described below. |
| `activescan=on` in `/etc/wlan.conf` | Turns on active scanning. The default is passive scanning. |
| `maxperf=off` in `/etc/wlan.conf` | Turns on Wi-Fi power saving. It is off by default. On Community Firmware 9 this is also in the menu: Settings > Advanced > Networking > Wifi Robustness Options > Enable 'Power Maxperf'. |
| `filterall=on`, `gonly=on` in `/etc/wlan.conf` | Turn on the options `--filter=all` and 802.11g only. Both are off by default. |

The radio's menu warns that Power Maxperf may trigger Wi-Fi issues. Those issues are caused by long messages from modern
routers. The package prevents them.

## Automatic Reconnect

A small helper program, `/etc/ar6000/wifi-unhold.sh`, reconnects the radio:

- after the router was restarted
- after a failed attempt to join a network
- when the Ethernet cable is unplugged. The radio returns to the Wi-Fi network it used last.

## Firmware Updates

| Updated to | What happens |
|---|---|
| A supported firmware | The radio starts with the stock Wi-Fi software, restores the package and restarts by itself once or twice. |
| An unsupported firmware | The stock Wi-Fi software is used. |
| Factory reset | The package is erased. Install it again. |

## Uninstallation

In the Toolkit, click Remove on the Wi-Fi update card. Manually, on the radio:

    sh /etc/ar6000/install.sh --uninstall && reboot

The stock Wi-Fi software is used after the restart. The power saving setting returns to its earlier value unless it was
changed after the installation.

## Package Contents

| File or folder | Contents |
|---|---|
| `install.sh` | Installer and uninstaller |
| `install/etc/ar6000/` | The files installed on the radio: the driver (`ar6000.ko`), the chip firmware (`athwlan.bin`) and the scripts |
| `install/stock/` | Stock files of the firmware |
| `package.ini`, `state.sh`, `MD5SUMS` | Used by the UE Smart Radio Toolkit |
| `source/driver/` | Source of the driver. All changes are in `ar6000-changes.patch`. |
| `source/firmware/` | Source of the chip firmware: the 103 corrected functions and the build scripts |
| `RELEASE_NOTES.md` | Fixes, changed settings and known issues |
| `SHA256SUMS` | Checksums of every file |
| `COPYING` | GNU General Public License, version 2 |

On the radio, the package is in `/etc/ar6000`. It also replaces `/etc/init.d/wlan` and `/etc/network/wpa_action`, and adds
one block to `/etc/init.d/rcS.local`. Uninstalling restores them.

## Source and Licenses

- **Driver:** GNU General Public License, version 2 (`COPYING`). To build it, see `source/driver/BUILDING.md`.
- **Chip firmware:** based on the Atheros firmware 2.1.2.62 of the radio. To build it, see `source/firmware/BUILDING.md`.
