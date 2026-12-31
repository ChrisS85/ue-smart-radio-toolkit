# Release Notes — UE Smart Radio Toolkit 1.1.89

| | |
|---|---|
| Version | 1.1.89 |
| Platform | Windows. Linux, built from source (`source/toolkit/BUILDING.md`). |
| Supported devices | UE Smart Radio, Squeezebox Radio |
| Requirements | The radio and the PC on the same network. Remote Login (SSH) enabled on the radio. |

## Summary

UE Smart Radio Toolkit is a program for Windows and Linux for maintaining UE Smart Radio and Squeezebox Radio units over the local
network. It finds the radios, reports what is installed on each, installs and removes firmware and software packages,
and backs up and restores a radio. It requires no music server. On Windows it is a single executable and requires no
installation.

## Features

### Radios

- Finds the radios on the local network. A radio can also be added by IP address.
- Lists each radio with its hardware version, address, firmware, kernel, Wi-Fi update, apps and latest backup.
- Reports, for the selected radio: name, model, hardware address, firmware, Wi-Fi network and signal strength,
  installed apps, free space and flash condition.
- Renames a radio.
- Restarts a radio.

### Packages

The Toolkit installs the package files located in the `Packages` folder of its data folder.

| Card | Package file | Actions |
|---|---|---|
| Wi-Fi update | Custom Wi-Fi Package (`wifi-<version>.zip`) | Install, update, remove |
| Firmware | Community Firmware image (`.bin`) | Install |
| Kernel | Kernel Package (`kernel-<version>.zip`) | Install either kernel in the package |
| Apps | Standalone Radio Apps (`standaloneradioapps-<version>.zip`) | Install, update, remove |
| 3rd party packages | Packages made by others (`.zip`) | Install, update, remove |

- Each card reports the installed version and indicates when the folder contains a newer one.
- Several 3rd party packages can be installed at the same time, with one restart.
- A package file copied to the folder while the Toolkit is open is listed automatically.
- Check for online updates downloads new packages and, on Windows, a new version of the Toolkit.
- Files that an installation replaces on the radio are saved on the PC in the `Changes` folder.
- A firmware image is offered to the radio over the network. The installation is started on the radio under
  Home > Settings > Advanced > Software Update.
- The radio restarts when an installation is complete.

### Backup and Restore

- Creates a complete backup of a radio on the PC and verifies it. A backup takes about 15 minutes.
- During a backup or a restore the Toolkit shows the current file, the amount transferred, the speed and the time remaining.
- A backup continues after a lost connection.
- A backup can be stopped. A stopped backup is not kept.
- Restores a backup to the radio. Firmware, Settings and Apps can be selected separately.
- Resolves an issue where an interrupted Restore or firmware update prevented later installs.
- Resolves an issue where a backup with another firmware version could not be restored.

### Data Folder

- The default data folder is `%APPDATA%\Hieronymus Fox\UE Smart Radio Toolkit` on Windows and
  `~/.local/share/Hieronymus Fox/UE Smart Radio Toolkit` on Linux. It contains `Packages`, `Full Backup` and `Changes`.
- The data folder can be changed. The Toolkit requires confirmation before data is moved to the
  new folder.
- Portable mode keeps all data in a `Data` folder beside the executable. It is turned on and off in the Data
  Folder window. A file named `portable.ini` beside the executable also turns it on.

### Command Line

`UESmartRadioToolkit.exe --help` lists the commands.

## Getting Started

1. On the radio, enable Remote Login: Home > Settings > Advanced > Remote Login > Enable SSH.
2. Run `UESmartRadioToolkit.exe` on Windows, or the program built from source on Linux.
3. Copy the package files to the `Packages` folder.
4. Select a radio. On a card, click Select package, choose a package, then click Install.

The Toolkit connects with the radio's default Remote Login password. If a radio has a different password, the Toolkit
requests it. Passwords are not saved.

## Compatible Packages

| Package | Version |
|---|---|
| Custom Wi-Fi Package | 2.2.1.386_hf |
| Standalone Radio Apps | 1.0.23 |
| Kernel Package | 1.0.10 |
| Community Firmware | 9.0.2 r17160 or newer |

Each package lists its own device and firmware requirements in its `README.md`.
