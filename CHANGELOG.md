# Changelog

Each release of UE Smart Radio Toolkit and its packages, newest first. The downloads of each release are on its
Release page; the full list of changes in each component is in its release notes in `release/`.

## 1.1.3 (2026-12-30)

Apps made by others can now be installed with the Toolkit. Included: directions for making an app, Radio Viewer to try an app on a Windows PC, and two apps, Kitchen Timer and Weather. New in Live Radio: Genres in Radio Browser and Trending in TuneIn. The rows in Live Radio and On-Demand can be moved. Resolves issues with the alarm's Fade In and Snooze.

| Component | Version | Release notes |
|---|---|---|
| UE Smart Radio Toolkit | 1.1.89 | [`release/RELEASE_NOTES_Toolkit.md`](release/RELEASE_NOTES_Toolkit.md) |
| Standalone Radio Apps | 1.0.23 | [`release/RELEASE_NOTES_Apps.md`](release/RELEASE_NOTES_Apps.md) |
| Custom Wi-Fi Package | 2.2.1.386_hf | [`release/RELEASE_NOTES_Wifi.md`](release/RELEASE_NOTES_Wifi.md) |
| Kernel Package | 1.0.10 | [`release/RELEASE_NOTES_Kernel.md`](release/RELEASE_NOTES_Kernel.md) |
| Radio Viewer | 0.1.2 | |
| Kitchen Timer | 1.0.0 | |
| Weather | 1.0.0 | |

## 1.1.2 (2026-12-26)

The apps and kernel packages now install on Community Firmware 9.0.2 r17160 or newer. Wi-Fi returns automatically after a firmware update, and Wi-Fi power saving is off by default (previous power saving issues have been resolved). The Toolkit shows when portable mode is on, and requires confirmation before data is moved. New in the Toolkit: a check for online updates, a command line, numbered installation steps, and backups that continue after a lost connection.

| Component | Version | Release notes |
|---|---|---|
| UE Smart Radio Toolkit | 1.1.72 | [`release/RELEASE_NOTES_Toolkit.md`](release/RELEASE_NOTES_Toolkit.md) |
| Standalone Radio Apps | 1.0.16 | [`release/RELEASE_NOTES_Apps.md`](release/RELEASE_NOTES_Apps.md) |
| Custom Wi-Fi Package | 2.2.1.385_hf | [`release/RELEASE_NOTES_Wifi.md`](release/RELEASE_NOTES_Wifi.md) |
| Kernel Package | 1.0.9 | [`release/RELEASE_NOTES_Kernel.md`](release/RELEASE_NOTES_Kernel.md) |

## 1.1.1 (2026-12-21)

Backup row: the text and the progress bar stay clear of the Stop button. No Stop button during a restore. The packages are unchanged.

| Component | Version | Release notes |
|---|---|---|
| UE Smart Radio Toolkit | 1.1.56 | [`release/RELEASE_NOTES_Toolkit.md`](release/RELEASE_NOTES_Toolkit.md) |
| Standalone Radio Apps | 1.0.14 | [`release/RELEASE_NOTES_Apps.md`](release/RELEASE_NOTES_Apps.md) |
| Custom Wi-Fi Package | 2.2.1.383_hf | [`release/RELEASE_NOTES_Wifi.md`](release/RELEASE_NOTES_Wifi.md) |
| Kernel Package | 1.0.7 | [`release/RELEASE_NOTES_Kernel.md`](release/RELEASE_NOTES_Kernel.md) |

## 1.1 (2026-12-20)

Linux support, a Stop button for backups, and backup progress. The packages are unchanged.

| Component | Version | Release notes |
|---|---|---|
| UE Smart Radio Toolkit | 1.1.55 | [`release/RELEASE_NOTES_Toolkit.md`](release/RELEASE_NOTES_Toolkit.md) |
| Standalone Radio Apps | 1.0.14 | [`release/RELEASE_NOTES_Apps.md`](release/RELEASE_NOTES_Apps.md) |
| Custom Wi-Fi Package | 2.2.1.383_hf | [`release/RELEASE_NOTES_Wifi.md`](release/RELEASE_NOTES_Wifi.md) |
| Kernel Package | 1.0.7 | [`release/RELEASE_NOTES_Kernel.md`](release/RELEASE_NOTES_Kernel.md) |

## 1.0.1 (2026-12-11)

The Custom Wi-Fi Package sends the radio's own name to the router: the rejoin helper used the fixed name
`SqueezeboxRadio`, and a name ending in "r" lost that letter. The other components are unchanged.

| Component | Version | Release notes |
|---|---|---|
| UE Smart Radio Toolkit | 1.0.50 | [`release/RELEASE_NOTES_Toolkit.md`](release/RELEASE_NOTES_Toolkit.md) |
| Standalone Radio Apps | 1.0.14 | [`release/RELEASE_NOTES_Apps.md`](release/RELEASE_NOTES_Apps.md) |
| Custom Wi-Fi Package | 2.2.1.383_hf | [`release/RELEASE_NOTES_Wifi.md`](release/RELEASE_NOTES_Wifi.md) |
| Kernel Package | 1.0.7 | [`release/RELEASE_NOTES_Kernel.md`](release/RELEASE_NOTES_Kernel.md) |

## 1.0 (2026-12-08)

First public release.

| Component | Version | Release notes |
|---|---|---|
| UE Smart Radio Toolkit | 1.0.50 | [`release/RELEASE_NOTES_Toolkit.md`](release/RELEASE_NOTES_Toolkit.md) |
| Standalone Radio Apps | 1.0.14 | [`release/RELEASE_NOTES_Apps.md`](release/RELEASE_NOTES_Apps.md) |
| Custom Wi-Fi Package | 2.2.1.382_hf | [`release/RELEASE_NOTES_Wifi.md`](release/RELEASE_NOTES_Wifi.md) |
| Kernel Package | 1.0.7 | [`release/RELEASE_NOTES_Kernel.md`](release/RELEASE_NOTES_Kernel.md) |

The packages are installed on Community Firmware 9.0.2 r17160. Every released program can be rebuilt from this
repository (`source/build/`); every file's origin and every change to third-party code are recorded in `changes/`.
