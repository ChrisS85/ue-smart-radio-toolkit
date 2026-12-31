# Release Notes — Kernel Package 1.0.10

| | |
|---|---|
| Version | 1.0.10 |
| Supported devices | UE Smart Radio, Squeezebox Radio |
| Required firmware | Community Firmware 9.0.2 r17160 or newer |

## Summary

This package contains two kernels. One is installed at a time.

| Kernel | Description |
|---|---|
| Modified kernel 1.0.10 (2.6.26.8-rt16 hf) | The kernel of Community Firmware 9.0.2 r17160 with three corrections for the connection to the Wi-Fi chip |
| Community 9.0.2 kernel (Original) | The unmodified kernel of Community Firmware 9.0.2 r17160 |

The Modified kernel is optional. It is tested with the Custom Wi-Fi Package, not with the firmware's own Wi-Fi driver.

## Corrections in the Modified Kernel

- Resolves an issue where stopping Wi-Fi could hang when the Wi-Fi chip sent a signal at the same moment.
- Resolves an issue where signals from the Wi-Fi chip could stay off until the radio was restarted.
- Resolves an issue where stopping Wi-Fi could wait forever, and Wi-Fi could not be used again until the radio was
  restarted.

## Other Changes

- The previous kernel is no longer kept on the radio.

## Known Issues

- A firmware update replaces the kernel. Install the Modified kernel again after the update.
- Replacing the kernel carries risk. A radio whose kernel fails to start must be recovered from its backup firmware. See
  "Recovery" in `README.md`.

## Installation

Install with the UE Smart Radio Toolkit, on the Kernel card. For the manual installation, see `README.md` in the package.

## Source and License

The three corrections and the kernel configuration are in `source/kernel/`. Both kernels are distributed under the GNU
General Public License, version 2 (`COPYING`).
