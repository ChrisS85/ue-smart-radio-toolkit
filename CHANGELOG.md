# Changelog

Each release of UE Smart Radio Toolkit and its packages, newest first. The downloads of each release are on its
Release page; the full list of changes in each component is in its release notes in `release/`.

## 9.0.2 r17164 port (unreleased)

Port of the three packages and the Toolkit to Community Firmware 9.0.2 r17164. The r17164 firmware differs from
r17160 only in the following; everything the packages lay over the firmware was checked against r17164:

- SqueezeOS: `/etc/inetd.conf` (telnet disabled) only.
- SqueezePlay: the CrashLog applet is removed.
- The Lua, script and config files the packages replace are unchanged; every diff in `changes/` applies to the
  r17164 originals and gives the published files byte for byte.
- `busybox` and `jive_alsa` are rebuilt in r17164 (different build date / build id); both binary patches still match
  their instructions, and the patched outputs were rebuilt from the r17164 files.
- The kernel image `zImage` was rebuilt (build line `#1 PREEMPT RT Fri Dec 11 18:05:51 EST 2026`); its embedded
  configuration differs from r17160 only in the generated date line. The Kernel Package ships the r17164 `zImage` as
  `Image.original`; the Modified kernel is unchanged.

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

The packages are installed on Community Firmware 9.0.2 r17164. Every released program can be rebuilt from this
repository (`source/build/`); every file's origin and every change to third-party code are recorded in `changes/`.
