# Radio Viewer

Source of Radio Viewer, a Windows program that shows an app as it looks and sounds on the radio.

| Folder or file | Contents |
|---|---|
| `src/` | The program (Rust). |
| `lua/` | Lua files that take the place of the radio's hardware in SqueezePlay. |
| `assets/` | The icon. |
| `kit.py`, `licenses.py` | Make the folder and the zip of the download. |
| `rules.py` | Writes `src/rules.rs` from `making-apps/check_package.py`. |

## Build the Program

The tools are listed in [`source/build/TOOLKIT.md`](../build/TOOLKIT.md).

    source\build\build_viewer.cmd

The program is `source\viewer\target\release\radio-viewer.exe`.

## Make the Download

1. Download `standaloneradioapps-1.0.23.zip` from the [Release page](https://github.com/HieronymusFox/ue-smart-radio-toolkit/releases/tag/v1.1.3).
2. Download [SqueezePlay 9.0.0 r1597 for Windows](https://sourceforge.net/projects/lmsclients/files/squeezeplay/windows/SqueezePlay-setup-9.0.0r1597.exe/download) and unpack it with [innoextract](https://constexpr.org/innoextract/) into `source\viewer\squeezeplay`. Its files are then in `source\viewer\squeezeplay\app`.
3. Download the [source of SqueezePlay](https://github.com/ralph-irving/squeezeplay/archive/758bc110e16de4a61905e19d012a0ad25d97859b.zip) to `source\viewer\squeezeplay\source_758bc11.zip`.
4. Run:

       python source\viewer\kit.py --apps <folder>\standaloneradioapps-1.0.23.zip

The folder and the zip are in `source\viewer\target\kit`.
