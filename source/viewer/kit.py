# kit.py - puts Radio Viewer together in target\kit: the program, SqueezePlay with one changed byte, the Lua files of an Apps package, Kitchen Timer, Weather, the licenses, and the zip
r"""
    python source/viewer/kit.py --apps <Apps package zip> [--document <file>] [--sample <folder>] [--no-exe] [--overlay <folder>] [--out <folder>]

  --apps      the zip of the Standalone Radio Apps package whose Lua files go in (a release zip for anything given away)
  --document  the instructions for makers; making-apps\MAKING_A_PACKAGE.md when not named
  --sample    another folder with Kitchen Timer than making-apps\kitchen-timer-1.0.0
  --no-exe    the kit without Radio Viewer.exe, for a test of the Lua side alone
  --overlay   a folder of applet folders laid over those of the package (a trial, never for a kit that is given away)
  --out       another folder than source\viewer\target\kit

SqueezePlay comes from source\viewer\squeezeplay (README.md says how it gets there). Nothing of Community
Firmware is read. Comments are taken out of the Lua files; lines keep their numbers.
"""
import hashlib
import json
import os
import re
import shutil
import sys
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
PROJECT = HERE.parent.parent
SQUEEZEPLAY = HERE / "squeezeplay"
OUT = HERE / "target" / "kit"
SAMPLE = PROJECT / "making-apps" / "kitchen-timer-1.0.0"
DOCUMENT = PROJECT / "making-apps" / "MAKING_A_PACKAGE.md"
WEATHER = SAMPLE.parent / "weather-1.0.0"
NAME = "Radio Viewer"

# SqueezePlay 9.0.0 r1597 for Windows. The changed byte is the 24 that decode_portaudio.c, line 341, hands to
# decode_mix_effects for its 32-bit output (push 8, the shift, instead of push 16): with it the sounds of the interface
# come out 48 dB too quiet.
PROGRAM_SHA256 = "dd0405f0eefce54671aee0ca045d20413161a8da7f7db2866b3acfe330d9f2a9"
CHANGED_SHA256 = "8cf6e97d8b9c588c87316e40f42a27f0b13b00a8b4d992b0b82562de9f4cfa80"
BYTE_AT, BYTE_OLD, BYTE_NEW = 0x31E4, 0x08, 0x10

# SqueezePlay's applets that the radio does not have, or that drive its hardware or change its system
NOT_IN = set(
    "Bounce CrashLog DebugSkin DebugTouch Demo DesktopJive Diagnostics Experiments FullscreenSkin Invaders JogglerSkin "
    "LineIn Linux MacroPlay QVGA240squareSkin QVGAportraitSkin Quit ScriptPlay SetupFactoryReset SetupFirmwareUpgrade "
    "SetupNetworking SetupSSH SetupWelcome SetupWifiRobustness Snake Squeezebox SqueezeNetworkPIN "
    "SqueezeboxBaby Test TestAmbient TestAudioRouting TestDisplay TestKeypad TestTones ToolkitAgent UdapControl "
    "WQVGAlargeSkin WQVGAsmallSkin".split())
KEEP = (".lua", ".png", ".jpg", ".txt", ".wav", ".mp3")
# pictures of other devices, tools of SqueezePlay's developers, a kind of picture that the radio cannot show
LEFT_OUT = re.compile(r"/wallpaper/(?!bb_)|(^|/)(luaprofiler|libtiff)\.dll$|/loop/component/|(^|/)unins", re.I)
KEYS = ("KEY_STOP", "KEY_REW_SCAN", "KEY_FWD_SCAN")     # names SqueezePlay's own files use and the radio's do not have


class Refused(Exception):
    pass


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def put(path, data):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(data)


def without_comments(text):
    """Lua text without its comments, on the same lines. The first line and what names a copyright or a license stay."""
    out, at, first = [], 0, text.find("\n") if text.startswith("--") and not text.startswith("--[") else -1
    token = re.compile(r"--\[(=*)\[.*?\]\1\]|--[^\n]*|\[(=*)\[.*?\]\2\]|\"(?:\\.|[^\"\\\n])*\"|'(?:\\.|[^'\\\n])*'", re.S)
    if first >= 0:
        out, at = [text[:first]], first
    for m in token.finditer(text, at):
        out.append(text[at:m.start()])
        word = m.group()
        if word.startswith("--") and not re.search(r"copyright|licen[sc]e", word, re.I):
            word = "\n" * word.count("\n")
        out.append(word)
        at = m.end()
    text = "".join(out) + text[at:]
    return re.sub(r"[ \t]+(?=\n|$)", "", text)


# a revision and a date in a first line
STAMP = re.compile(rb" - (_Rev\d+|v[\d.]+_\d+) - \d{4}-\d\d-\d\d \d\d:\d\d E[SD]T")


def copy_clean(source, to):
    """A file or folder as it is given away: without the stamp in a first line."""
    for f in sorted(source.rglob("*")) if source.is_dir() else [source]:
        if f.is_file():
            data = f.read_bytes()
            if b"\0" not in data:
                first, nl, rest = data.replace(b"\r\n", b"\n").partition(b"\n")
                data = STAMP.sub(b"", first) + nl + rest
            put(to / f.relative_to(source) if source.is_dir() else to, data)


def squeezeplay(to):
    program = (SQUEEZEPLAY / "app" / "squeezeplay.exe").read_bytes()
    if sha256(program) != PROGRAM_SHA256 or program[BYTE_AT] != BYTE_OLD:
        raise Refused("squeezeplay.exe is not the one of 9.0.0 r1597")
    program = program[:BYTE_AT] + bytes([BYTE_NEW]) + program[BYTE_AT + 1:]
    if sha256(program) != CHANGED_SHA256:
        raise Refused("the changed squeezeplay.exe is not the one that was tried")
    put(to / "squeezeplay.exe", program)
    for f in sorted((SQUEEZEPLAY / "app").rglob("*")):
        rel = f.relative_to(SQUEEZEPLAY / "app").as_posix()
        applet = re.match(r"lua/applets/([^/]+)/", rel)
        if f.is_dir() or rel == "squeezeplay.exe" or rel.startswith("fonts/") or LEFT_OUT.search(rel) \
                or applet and applet.group(1) in NOT_IN:
            continue
        put(to / rel, f.read_bytes())
    # the radio's letters: GNU FreeFont of 2009, from SqueezePlay's source; the Windows program has the newer ones
    from licenses import SOURCE, of_source
    with zipfile.ZipFile(SOURCE) as z:
        for f in ("FreeSans.ttf", "FreeSansBold.ttf"):
            put(to / "fonts" / f, of_source(z, "freefont-20090104/" + f))


def apps(to, package, overlay):
    """The Lua files, pictures and sounds of the Apps package: its applets, and its changed files of the interface."""
    count = 0
    with zipfile.ZipFile(package) as z:
        names = z.namelist()
        version = next((m.group(1) for n in names if (m := re.match(r"[^/]*?(\d+\.\d+\.\d+)[^/]*/", n))), "?")
        for name in names:
            m = re.search(r"payload/mnt/sbdata/(?:applets/|firmware/[^/]+/usr/share/jive/(jive/))(.+)$", name)
            if not m or name.endswith("/") or not name.lower().endswith(KEEP):
                continue
            rel = m.group(1) + m.group(2) if m.group(1) else "applets/" + m.group(2)
            if rel.split("/")[0] == "applets" and rel.split("/")[1] in NOT_IN:
                continue
            put_lua(to / "lua" / rel, z.read(name))
            count += 1
    if not count or not (to / "lua/applets/StandaloneRadio/Sound.lua").exists():
        raise Refused("%s: no Apps package with the sound function" % package)
    if overlay:
        for f in sorted(Path(overlay).rglob("*")):
            rel = f.relative_to(overlay).as_posix()
            if f.is_file() and rel.split("/")[0] not in NOT_IN and rel.lower().endswith(KEEP):
                put_lua(to / "lua/applets" / rel, f.read_bytes())
    return version


def put_lua(path, data):
    if path.suffix == ".lua":
        data = without_comments(data.decode("utf-8").replace("\r\n", "\n")).encode("utf-8")
    put(path, data)


def ours(to):
    for f in sorted((HERE / "lua").rglob("*")):
        if f.is_file():
            put(to / "lua" / f.relative_to(HERE / "lua"), f.read_bytes())
    framework = to / "lua/jive/ui/Framework.lua"
    text = framework.read_text(encoding="utf-8")
    at = text.index("\tmodule.KEY_REW")
    text = text[:at] + "".join("\tmodule.%s = jive.ui.%s\n" % (k, k) for k in KEYS if "module." + k + " " not in text) + text[at:]
    framework.write_text(text, encoding="utf-8", newline="\n")
    # every category of the log says what goes wrong, and nothing more
    names = {"audio.codec", "audio.decode", "audio.output", "squeezeplay", "squeezeplay.ui", "squeezeplay.ui.draw"}
    for f in (to / "lua").rglob("*.lua"):
        names |= set(re.findall(r"logger\(\"([^\"]+)\"\)", f.read_text(encoding="latin-1")))
    names |= {"applet." + d.name for d in (to / "lua/applets").iterdir()}
    put(to / "lua/logconf.lua", ("-- logconf.lua - what goes into the log\nreturn { appender = { stdout = \"debug\", syslog = \"off\" }, category = {\n%s} }\n"
                                 % "".join("\t[\"%s\"] = \"warn\",\n" % n for n in sorted(names))).encode())


def main(args):
    def option(name):
        return args[args.index(name) + 1] if name in args else None
    package = option("--apps")
    if not package:
        print(__doc__.strip())
        return 2
    sys.path.insert(0, str(HERE))
    from licenses import licenses
    version = re.search(r'^version = "([^"]+)"', (HERE / "Cargo.toml").read_text(encoding="utf-8"), re.M).group(1)
    out = Path(option("--out") or OUT)
    folder = out / NAME
    if folder.exists():
        shutil.rmtree(folder)
    to = folder / "SqueezePlay"
    squeezeplay(to)
    apps_version = apps(to, package, option("--overlay"))
    ours(to)
    copy_clean(Path(option("--sample") or SAMPLE), folder / SAMPLE.name)
    copy_clean(WEATHER, folder / WEATHER.name)
    put(folder / "LICENSES.txt", licenses().encode("utf-8"))
    document = Path(option("--document") or DOCUMENT)
    if document.is_file():
        copy_clean(document, folder / document.name)
        # what it links to
        copy_clean(document.parent / "check_package.py", folder / "check_package.py")
        (folder / "example").mkdir()
        for f in sorted((document.parent / "example").glob("*.zip")):
            shutil.copy(f, folder / "example")
    if "--no-exe" not in args:
        exe = HERE / "target/release/radio-viewer.exe"
        shutil.copyfile(exe, folder / (NAME + ".exe"))
    files = sorted(f for f in folder.rglob("*") if f.is_file())
    package_zip = out / ("radio-viewer-%s.zip" % version)
    with zipfile.ZipFile(package_zip, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        for f in files:
            z.write(f, f.relative_to(out).as_posix())
    data = package_zip.read_bytes()
    print(json.dumps({"version": version, "apps": apps_version, "folder": str(folder), "files": len(files),
                      "bytes": sum(f.stat().st_size for f in files), "zip": str(package_zip), "zip_bytes": len(data),
                      "zip_sha256": sha256(data), "document": str(document) if document.is_file() else "missing"}, indent=1))
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main(sys.argv[1:]))
    except Refused as why:
        sys.exit("REFUSED: %s" % why)
