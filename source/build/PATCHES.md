<!-- PATCHES.md: how to rebuild the patched busybox and jive_alsa of the apps package from the published firmware image -->
# Patched firmware programs: busybox and jive_alsa

The apps package ships two programs of the radio's own firmware, patched as binaries:

| Output | What the patch does |
|---|---|
| `apps/firmware/bin/busybox` | `udhcp_get_option` (the DHCP client's option reader) is replaced, inside its own 144 bytes, by code that checks every option's length before reading it: the fixes for CVE-2018-20679 and CVE-2019-5747. No other byte of the file changes. |
| `apps/firmware/usr/bin/jive_alsa` | A failed audio open no longer ends the program. The jump to the exit path after the "Playback open failed" log line goes instead to 25 added instructions: log, check that the parent process is still alive (exit as before if not), ask for 44,100 Hz when no audio is playing, wait 2 seconds and open again. The added code is appended to the file and loaded through the program header entry that was PT_NOTE. |

Neither program is compiled from source. Both start from the files in Community Firmware 9.0.2 r17164
(`baby_9.0.2_r17164.bin`, inside the zip the Community Firmware project publishes at
https://sourceforge.net/projects/lmsclients/files/squeezeos/baby_9.0.2_r17164.zip/download).

## busybox and the GPL

The firmware's busybox is BusyBox 1.18.5 (its version string), licensed under GPL-2.0. The corresponding upstream source
is BusyBox 1.18.5 from https://busybox.net/downloads/busybox-1.18.5.tar.bz2. The source of the change is
`source/apps/firmware-patches/busybox_udhcp_get_option.S` (Thumb assembly) together with `build_patches.py`, which
assembles it and writes it over the stock function.

## Tools

- Python 3.8 or newer (standard library only).
- Zig 0.17.1, from https://ziglang.org/download/ (its `zig cc` assembles the busybox patch; the result depends only on
  the assembler, not on the folder it runs in). jive_alsa needs no compiler: its instructions are written as numbers
  by the script.

## Command

    python source/build/build_patches.py --work <empty folder> --zig <path to zig> [--local <folder>]

The script takes the image from `--firmware <file>` (the `.bin`, or the published zip), else from
`release/baby_9.0.2_r17164.bin` when you have put it there, else out of the published zip
`baby_9.0.2_r17164.zip` (SHA-256 `465c81c258d8fb9058d8f6581887c7ab3eb666a506a1957bbe49bcc6837555dd`, 16,023,687 bytes),
which it finds by name in a `--local` folder or downloads from the address above (`deps_patches.json`). It checks the
image's SHA-256 (`59e40e1f8ee5a41dcb8f1574e61663950d4d4b7e6427c32e0cc9983651ec3353`), takes
`root.cramfs` out of it (the image is a zip), reads `/bin/busybox` and `/usr/bin/jive_alsa` out of the cramfs with
its own reader, and checks them:

| Stock file | SHA-256 |
|---|---|
| `/bin/busybox` | `cf999ba43b5a6dabcd5567891f386b3c09e7f41908ac75a7b99ed7c0a5f5621b` |
| `/usr/bin/jive_alsa` | `1940e7f8da71e8e029a22aab847b14df6d97b686f414d09590018ae1ff1a7a03` |

Before patching it also checks the instructions each patch relies on, and refuses to write anything if one differs.

## Output

`<work>/out/apps/firmware/bin/busybox` and `<work>/out/apps/firmware/usr/bin/jive_alsa`. The script compares each with
`expected.sha256` in this folder and prints `MATCH` or `DIFFERENT` for each; it exits with 0 only when both match.
