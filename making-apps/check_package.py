#!/usr/bin/env python3
# check_package.py - checks a 3rd party package for the UE Smart Radio Toolkit, as a folder or as a zip
"""Usage: python check_package.py <package folder or zip>

Prints one line per problem: the place, what is wrong, what to do. Prints a line that begins with PASS when there
is no problem, and a second line as long as the author is the example's. Changes nothing. Requires Python 3.8 or
newer and nothing else.

Exit codes: 0 no problem, 1 problems, 2 wrong use.
The rules are those of MAKING_A_PACKAGE.md.
"""
import os
import re
import stat
import sys
import zipfile
import zlib

# ---- the rules ---------------------------------------------------------------------------------------------------

KIND = "3rd party"
# Every line of package.ini: the first Toolkit that reads it, whether it is required, an example.
LINES = {
    "kind": ("1.1.80", True, "kind = 3rd party"),
    "name": ("1.1.80", True, "name = Example App"),
    "version": ("1.1.80", True, "version = 1.0.0"),
    "author": ("1.1.80", True, "author = Example Author"),
    "toolkit": ("1.1.80", True, "toolkit = 1.1.80"),
}
MAX_FILES = 500                         # files and folders in the app folder
MAX_BYTES = 10 * 1024 * 1024            # everything in the package, unpacked
MAX_ZIP = 12 * 1024 * 1024              # the zip file itself: no zip of 10 MB gets this large
MAX_FILE_NAME = 60
MAX_PATH = 90
MAX_PIXELS = 800 * 600

LETTER = "0-9A-Za-z\u00c0-\u00d6\u00d8-\u00f6\u00f8-\u017f"
SHOWN = {"name": 24, "author": 30}      # the longest name and author
TEXT = re.compile("[%s](?: ?[%s.\\-_'&+])*" % (LETTER, LETTER))
VERSION = re.compile(r"(?:0|[1-9][0-9]{0,3})(?:\.(?:0|[1-9][0-9]{0,3})){2}")
FOLDER = re.compile(r"[A-Z][A-Za-z0-9]{2,29}")
FILE = re.compile(r"[A-Za-z0-9_](?:[A-Za-z0-9._-]*[A-Za-z0-9_-])?")
RESERVED = re.compile(r"(?:con|prn|aux|nul|com[1-9]|lpt[1-9])(?:\..*)?", re.I)       # Windows cannot have such a file
BESIDE = re.compile(r"(?:[^/]+\.(?:txt|md)|LICENSE|COPYING|NOTICE|README)", re.I)
# What a system adds by itself is passed over everywhere; beside package.ini every name that begins with a dot is.
JUNK = re.compile(r"__macosx|\.ds_store|\._.*|thumbs\.db|desktop\.ini", re.I)

# App folder names in use: Community Firmware 9.0.2 r17164, the Apps package 1.0.21, the Toolkit.
APPS_PACKAGE = ("AirPlay Bandcamp IHeartRadio LiveOne Pandora SiriusXM SoundCloud StandaloneBase "
                "StandaloneRadio").split()
TAKEN = APPS_PACKAGE + (
    "AboutJive AlarmSnooze BlankScreen ChooseMusicSource Clock CrashLog CustomizeHomeMenu DebugSkin DebugTouch Demo "
    "Diagnostics Experiments HttpAuth ImageViewer InfoBrowser LineIn LogSettings MacroPlay NowPlaying Playback "
    "QVGAbaseSkin QVGAlandscapeSkin ScreenSavers Screenshot SelectPlayer SelectSkin SetupAppletInstaller "
    "SetupDateTime SetupFactoryReset SetupFirmwareUpgrade SetupLanguage SetupNetTest SetupNetworking SetupSSH "
    "SetupSoundEffects SetupSqueezebox SetupTZ SetupWallpaper SetupWelcome SetupWifiRobustness Shortcuts "
    "SlimBrowser SlimDiscovery SlimMenus Squeezebox SqueezeboxBaby TestAmbient TestAudioRouting TestDisplay "
    "TestKeypad TestTones ToolkitAgent UdapControl").split()
EXAMPLE = ("ExampleApp", "Example App", "Example Author")      # the example's app folder, name and author
# The names of the other packages and of the Toolkit: not for the line `name` either.
PRODUCTS = ["Standalone Radio Apps", "Custom Wi-Fi Package", "Kernels", "Community Firmware", "UE Smart Radio Toolkit"]

MESSAGES = {
    # the zip
    "zip": "{file}: not a zip file, or damaged. Make the zip again.",
    "zip_password": "{file}: protected with a password. Make the zip without a password.",
    "zip_kind": "{file}: this kind of zip is not supported. Make the zip again as in step 5 of MAKING_A_PACKAGE.md.",
    "zip_damaged": "{file}: damaged in the zip. Make the zip again.",
    "zip_twice": "{file}: in the zip twice. Make the zip again.",
    "zip_folders": "The zip holds more than one folder: {list}. Zip one package folder.",
    "outside": "{file}: the path leads out of the package. Use only files inside the package folder.",
    "link": "{file}: a link, not a file. Put the file itself there.",
    # package.ini
    "ini_missing": "package.ini is missing. Put it directly in the package folder.",
    "ini_above": "This is the app folder. Check the folder above it, the one that holds package.ini.",
    "ini_name": "{file}: wrong name. Rename it to package.ini.",
    "ini_deep": "{file}: package.ini is a folder too deep. Check and zip the folder that holds package.ini.",
    "ini_encoding": "package.ini: not saved as UTF-8. Save it again with the encoding UTF-8.",
    "ini_control": "package.ini line {line}: contains a character that is not visible ({code}). Type the line again.",
    "ini_before": "package.ini line {line}: the line [package] must stand above this line.",
    "ini_section": "package.ini line {line}: \"{text}\" is not a known section. Delete it. Only [package] is allowed.",
    "ini_form": "package.ini line {line}: \"{text}\" is not in the form: name = value",
    "ini_unknown": "package.ini line {line}: \"{key}\" is not a known line. Known lines: " + ", ".join(LINES) + ".",
    "ini_twice": "package.ini line {line}: \"{key}\" is there twice. Delete one.",
    "ini_needed": "package.ini: the line \"{key}\" is missing. Add it, for example: {example}",
    "ini_kind": "package.ini line {line}: kind \"{value}\" is not valid. Write: kind = " + KIND,
    "ini_text": "package.ini line {line}: {key} \"{value}\" is not valid. Use 1 to {most} letters, digits, single "
                "spaces and . - _ ' & + and begin with a letter or digit.",
    "ini_dot": "package.ini line {line}: name \"{value}\" is not valid. A dot is allowed only inside a word.",
    "ini_taken": "package.ini line {line}: the name \"{value}\" is used by the radio's software. Choose another name.",
    "example": "{place}: \"{text}\" is a name of the example. Write the name of your own app.",
    "ini_version": "package.ini line {line}: {key} \"{value}\" is not valid. Use three numbers with dots, for "
                   "example 1.0.2.",
    "ini_toolkit": "package.ini line {line}: this package requires Toolkit {first}. Write: toolkit = {first}",
    # the folders and files
    "beside": "{file}: not allowed beside package.ini. Files for the radio go into the app folder.",
    "app_missing": "The app folder is missing. Put the folder with the app's files beside package.ini.",
    "app_several": "More than one folder beside package.ini: {list}. A package has one app folder.",
    "app_name": "{file}: not a valid name for the app folder. Use 3 to 30 letters and digits and begin with a "
                "capital letter, for example ExampleApp.",
    "app_taken": "{file}: this name is used by the radio's software. Choose another name for the folder and its "
                 "files.",
    "file_missing": "{file}: missing. The name is the app folder's name with Meta.lua or Applet.lua, capital letters "
                    "included.",
    "file_rename": "{file}: wrong name. Rename it to {right}.",
    "file_name": "{file}: not a valid name. Use up to 60 letters, digits and . _ - without a dot at the beginning or "
                 "the end.",
    "file_reserved": "{file}: Windows does not allow this name. Choose another name.",
    "file_long": "{file}: the path is longer than 90 characters. Shorten it.",
    "file_case": "{file}: the same name as {other} except for capital letters. Rename one.",
    "file_empty": "{file}: an empty folder. Delete it.",
    "file_priority": "{file}: loadPriority.lua is not allowed. An error in it stops every app on the radio. Delete "
                     "it.",
    "file_settings": "{file}: a name that ends in settings.lua is not allowed. First values go into "
                     "defaultSettings() in the Meta file.",
    "file_kept": "{file}: a folder in the app folder cannot be named etc or root. Rename it.",
    "file_kernel": "{file}: contains a kernel or a kernel module. It cannot be installed. Delete it.",
    "file_program": "{file}: this program does not run on the radio: {reason}. The build command is in section 5 of "
                    "MAKING_A_PACKAGE.md.",
    "file_lines": "{file}: a script with Windows line ends does not run on the radio. Save it with Linux line ends "
                  "(LF).",
    "file_shell": "{file}: the only shell on the radio is /bin/sh. The first line must be: #!/bin/sh",
    "file_picture": "{file}: not a PNG or JPG picture of up to 480000 pixels, for example 800 x 600. Save it again "
                    "or make it smaller.",
    "file_m4a": "{file}: the radio plays an M4A file only with its index at the beginning. Make it again: "
                "ffmpeg -i old.m4a -c copy -movflags +faststart new.m4a",
    "many": "{count} files and folders in the app folder. The limit is 500.",
    "big": "The package holds {size} MB, unpacked. The limit is 10 MB. The largest file is {file}.",
    # the Lua files and strings.txt
    "fence": "{file} line {line}: delete this line. ``` does not belong to the file.",
    "bom": "{file}: saved as UTF-8 with BOM. Save it again with the encoding UTF-8.",
    "encoding": "{file}: not saved as UTF-8. Save it again with the encoding UTF-8.",
    "lua_compiled": "{file}: compiled Lua is not accepted. Put the source text there.",
    "lua_syntax": "{file} line {line}: {error}",
    "lua_module": "{file}: the line module(...) is missing. Add it as in the example.",
    "lua_class": "{file}: the line oo.class(_M, {name}) is missing below module(...). Add it as in the example.",
    "lua_function": "{file}: the function {name} is missing or empty. Add it as in the example.",
    "lua_version": "{file} line {line}: the function jiveVersion must contain only: return 1, 1",
    "lua_id": "{file} line {line}: the id \"{name}\" must begin with the name of the app folder: \"{app}\".",
    "lua_meta": "{file} line {line}: {name} is not allowed in the Meta file. Move it into the Applet file.",
    "lua_name": "{file} line {line}: \"{name}\" does not exist here. This line is missing above module(...): {fix}",
    "lua_unknown": "{file} line {line}: \"{name}\" does not exist here. Correct the name, or define it above this "
                   "line.",
    "lua_log": "{file} line {line}: log exists only inside functions. Move the line into a function.",
    "strings_form": "{file} line {line}: not in the form TAB, language, TAB, text. Use the Tab key, not spaces.",
    "strings_en": "{file} line {line}: \"{name}\" has no English text. Add below it: TAB, EN, TAB, text.",
    "strings_twice": "{file} line {line}: \"{name}\" is there twice. Delete one.",
    "strings_missing": "{file} line {line}: \"{name}\" is not in strings.txt. Add it there.",
}


class Report:
    """The problems found, each as (message id, line of text)."""

    def __init__(self):
        self.problems = []

    def add(self, message, **values):
        text = MESSAGES[message].format(**{k: shown(v) for k, v in values.items()})
        if (message, text) not in self.problems:
            self.problems.append((message, text))


def shown(value):
    """A value as it is printed: control characters visible, long text cut."""
    text = "".join(c if c.isprintable() else "\\x%02x" % ord(c) for c in str(value))
    return text if len(text) <= 120 else text[:117] + "..."


def numbers(version):
    return tuple(int(n) for n in version.split("."))


# ---- reading a folder or a zip ------------------------------------------------------------------------------------

class Size:
    """Counts the bytes of a package, files that are passed over included: the zip holds them too."""

    def __init__(self):
        self.total, self.largest = 0, (0, "")

    def add(self, name, size):
        self.total += size
        self.largest = max(self.largest, (size, name))
        return self.total <= MAX_BYTES

    def judge(self, report):
        if self.total > MAX_BYTES:
            report.add("big", size="%.1f" % (self.total / 1048576), file=self.largest[1])


def is_junk(path):
    return any(JUNK.fullmatch(part) for part in path.split("/"))


def is_link(path):
    info = os.lstat(path)
    return stat.S_ISLNK(info.st_mode) or bool(getattr(info, "st_reparse_tag", 0) in (0xA0000003, 0xA000000C))


def read_folder(folder, report):
    """The folder's files as {path below it: bytes}; a folder in it is {path + "/": None}."""
    files, count = {}, Size()
    for where, folders, names in os.walk(folder):
        for name in list(folders) + names:
            full = os.path.join(where, name)
            rel = os.path.relpath(full, folder).replace(os.sep, "/")
            passed = is_junk(rel) or rel.startswith(".")
            if is_link(full) or not (os.path.isdir(full) or os.path.isfile(full)):
                if not passed:
                    report.add("link", file=rel)
                if name in folders:
                    folders.remove(name)
            elif name in folders:
                if not passed:
                    files[rel + "/"] = None
            else:
                fits = count.add(rel, os.path.getsize(full))
                if not passed:
                    files[rel] = b""
                    if fits:                    # what is over the limit is counted, not read
                        with open(full, "rb") as f:
                            files[rel] = f.read()
    count.judge(report)
    return files if count.total <= MAX_BYTES else None


def read_zip(path, report):
    """The zip's files as {path below the package folder: bytes}; None when it cannot be read."""
    shown_name = os.path.basename(path)
    try:
        with open(path, "rb") as f:
            begins = f.read(4) == b"PK\x03\x04"
        archive = zipfile.ZipFile(path)
    except (zipfile.BadZipFile, OSError, ValueError, NotImplementedError):
        report.add("zip", file=shown_name)
        return None
    files, count, stop = {}, Size(), False
    with archive:
        entries = archive.infolist()
        if not begins or min([info.header_offset for info in entries], default=0) != 0:
            report.add("zip", file=shown_name)  # something else stands before the zip
            return None
        for info in entries:
            name = info.orig_filename.replace("\\", "/")
            fits = count.add(name, info.file_size)
            if is_junk(name):
                continue
            folder = name.endswith("/")
            parts = name.rstrip("/").split("/")
            if name.startswith("/") or ":" in parts[0] or any(p in ("", ".", "..") for p in parts):
                report.add("outside", file=name)
                continue
            mode = info.external_attr >> 16
            if stat.S_IFMT(mode) not in (0, stat.S_IFREG, stat.S_IFDIR):
                report.add("link", file=name)
                continue
            if folder:
                files.setdefault(name, None)
                continue
            if name in files:
                report.add("zip_twice", file=name)
                continue
            files[name] = b""
            if info.flag_bits & 0x1:
                report.add("zip_password", file=shown_name)
                stop = True
            elif info.compress_type not in (zipfile.ZIP_STORED, zipfile.ZIP_DEFLATED) or has_zip64(info.extra):
                report.add("zip_kind", file=shown_name)
                stop = True
            elif fits:
                try:
                    files[name] = archive.read(info)
                except (zipfile.BadZipFile, zlib.error, EOFError, OSError, RuntimeError):
                    report.add("zip_damaged", file=name)
                    stop = True
    count.judge(report)
    if stop or count.total > MAX_BYTES:
        return None
    if os.path.getsize(path) > MAX_ZIP:         # more than its files can take
        report.add("zip", file=shown_name)
        return None
    return below_top(files, report)


def has_zip64(extra):
    """Whether an entry gives its sizes in the 64-bit form, which the Toolkit does not read."""
    while len(extra) >= 4:
        kind, size = int.from_bytes(extra[:2], "little"), int.from_bytes(extra[2:4], "little")
        if kind == 1:
            return True
        extra = extra[4 + size:]
    return False


def below_top(files, report):
    """The files without the zip's one top folder. A zip of the folder's content is accepted too."""
    if any("/" not in name for name in files):
        return files
    tops = sorted({name.split("/")[0] for name in files})
    if len(tops) > 1:
        report.add("zip_folders", list=", ".join(tops))
        return None
    return {name.split("/", 1)[1]: data for name, data in files.items() if name.split("/", 1)[1]}


# ---- package.ini --------------------------------------------------------------------------------------------------

def check_ini(data, report):
    """Reads package.ini. Gives {key: value} of the lines that are in order."""
    try:
        text = data.decode("utf-8-sig")
    except UnicodeDecodeError:
        text = "\0"
    if "\0" in text:
        report.add("ini_encoding")
        return {}
    good, seen, section, said = {}, {}, None, False
    for at, line in enumerate(re.split(r"\r\n|\n", text), 1):
        line = line.strip(" \t")
        hidden = re.search(r"[\x00-\x08\x0a-\x1f\x7f-\x9f\u2028\u2029\ufeff]", line)
        if hidden:
            report.add("ini_control", line=at, code="%02x" % ord(hidden.group()))
            said = True                         # what follows from it is not reported as well
            continue
        if line.startswith("```"):
            report.add("fence", file="package.ini", line=at)
            continue
        if not line or line[0] in ";#":
            continue
        if line.startswith("[") and line.endswith("]"):
            if line[1:-1].strip(" \t") != "package":
                section = line
                report.add("ini_section", line=at, text=line)
            elif section == "package":
                report.add("ini_twice", line=at, key="[package]")
            else:
                section = "package"
            continue
        if section is None:
            if not said:
                report.add("ini_before", line=at)
            said = True
        elif section != "package":
            continue
        key, sign, value = (part.strip(" \t") for part in line.partition("="))
        if not sign or not key:
            report.add("ini_form", line=at, text=line)
        elif key not in LINES:
            report.add("ini_unknown", line=at, key=key)
        elif key in seen:
            report.add("ini_twice", line=at, key=key)
        else:
            seen[key] = at
            if check_value(key, value, at, report):
                good[key] = value
    for key, (_, required, example) in LINES.items():
        if required and key not in seen and not any(p[0] == "ini_control" for p in report.problems):
            report.add("ini_needed", key=key, example=example)
    if "toolkit" in good:
        # a line that came with a later Toolkit requires that Toolkit; nothing requires a newer one
        first = max((LINES[key][0] for key in seen), key=numbers)
        if good["toolkit"] != first:
            report.add("ini_toolkit", line=seen["toolkit"], first=first)
    return dict(good, seen=seen)


def plain(name):
    return re.sub(r"[^0-9a-z]", "", name.lower())


def check_value(key, value, at, report):
    if key == "kind":
        if value != KIND:
            report.add("ini_kind", line=at, value=value)
            return False
    elif key in SHOWN:
        if not TEXT.fullmatch(value) or len(value) > SHOWN[key]:
            report.add("ini_text", line=at, key=key, value=value, most=SHOWN[key])
            return False
        if key == "name" and re.search(r"\.(?: |$)", value):
            report.add("ini_dot", line=at, value=value)
            return False
        if key == "name" and plain(value) in {plain(t) for t in TAKEN + PRODUCTS}:
            report.add("ini_taken", line=at, value=value)
            return False
    elif not VERSION.fullmatch(value):
        report.add("ini_version", line=at, key=key, value=value)
        return False
    return True


# ---- the files ----------------------------------------------------------------------------------------------------

def check_files(files, report):
    """Checks which files there are and what they are called. Gives (app folder, {path below it: bytes}, package.ini)."""
    files = {n: data for n, data in files.items() if not n.startswith(".")}
    ini = files.get("package.ini")
    if ini is None:
        near = sorted(n for n in files if n.rsplit("/", 1)[-1].lower() in ("package.ini", "package.ini.txt")
                      and files[n] is not None)
        if near and "/" not in near[0]:
            report.add("ini_name", file=near[0])
            ini = files.pop(near[0])
        elif near:
            report.add("ini_deep", file=near[0])
            return None, {}, None
        else:
            report.add("ini_missing")
    for name in sorted(n for n in files if "/" not in n and n != "package.ini"):
        if not BESIDE.fullmatch(name):
            report.add("beside", file=name)
    folders = sorted({n.split("/")[0] for n in files if "/" in n})
    if not folders:
        report.add("app_missing")
        return None, {}, ini
    if len(folders) > 1:
        report.add("app_several", list=", ".join(folders))
        return None, {}, ini
    app = folders[0]
    if RESERVED.fullmatch(app):
        report.add("file_reserved", file=app)
    elif not FOLDER.fullmatch(app):
        report.add("app_name", file=app)
    elif app.lower() in (t.lower() for t in TAKEN):
        report.add("app_taken", file=app)
    inside = {n.split("/", 1)[1]: data for n, data in files.items()
              if n.startswith(app + "/") and n != app + "/"}
    check_names(app, inside, report)
    return app, {n: data for n, data in inside.items() if data is not None}, ini


def check_names(app, inside, report):
    needed = [app + "Meta.lua", app + "Applet.lua"]
    by_lower = {n.lower(): n for n in inside}
    for right in needed:
        if right in inside:
            continue
        near = by_lower.get(right.lower()) or by_lower.get(right.lower() + ".txt")
        if near:
            report.add("file_rename", file=app + "/" + near, right=right)
        else:
            report.add("file_missing", file=app + "/" + right)
    paths = {}                                  # every file and folder, in small letters
    names = [n for n in sorted(inside) if inside[n] is not None]
    for name in names:
        full = app + "/" + name
        parts = name.split("/")
        if any(not FILE.fullmatch(p) or len(p) > MAX_FILE_NAME for p in parts):
            report.add("file_name", file=full)
        elif any(RESERVED.fullmatch(p) for p in parts):
            report.add("file_reserved", file=full)
        elif len(full) > MAX_PATH:
            report.add("file_long", file=full)
        elif name.lower().endswith((".lua.txt", ".png.txt", ".txt.txt")) and name.lower()[:-4] not in \
                (n.lower() for n in needed):
            report.add("file_rename", file=full, right=parts[-1][:-4])
        for i in range(1, len(parts) + 1):
            part = "/".join(parts[:i])
            kind = "file" if i == len(parts) else "folder"
            other = paths.setdefault(part.lower(), (part, kind))
            if other != (part, kind):
                report.add("file_case", file=app + "/" + part, other=app + "/" + other[0])
        for i, part in enumerate(parts[:-1], 1):
            if part in ("etc", "root"):         # after a firmware update the radio keeps such files and deletes the rest
                report.add("file_kept", file=app + "/" + "/".join(parts[:i]))
        if parts[-1].lower() == "loadpriority.lua" and len(parts) == 1:
            report.add("file_priority", file=full)
        elif parts[-1].endswith("settings.lua") or parts[-1].lower() == "settings.lua":
            report.add("file_settings", file=full)
    for name in sorted(n for n in inside if inside[n] is None):
        if not any(n.startswith(name) and n != name for n in inside):
            report.add("file_empty", file=app + "/" + name.rstrip("/"))
    if len(paths) > MAX_FILES:
        report.add("many", count=len(paths))


def number(data, at, size):
    return int.from_bytes(data[at:at + size], "little")


def is_kernel(data):
    """A Linux kernel for ARM (as image, zImage or uImage) or a kernel module, also packed with gzip."""
    if data[:2] == b"\x1f\x8b":
        try:
            data = zlib.decompressobj(31).decompress(data, 4 * MAX_BYTES)
        except zlib.error:
            return False
    module = data[:4] == b"\x7fELF" and data[16:18] in (b"\x01\x00", b"\x00\x01") and b".modinfo" in data
    return module or data[:4] in (b"\xd3\xf0\x21\xe3", b"\x27\x05\x19\x56") or data[0x24:0x28] == b"\x18\x28\x6f\x01"


def why_not_a_radio_program(data):
    """For an ELF file: why it does not run on the radio (ARMv5, no hardware floating point, Linux 2.6.26); or None."""
    if data[4:6] != b"\x01\x01" or number(data, 18, 2) != 40:
        return "it is for another system"
    if number(data, 16, 2) == 3 and any(number(data, number(data, 28, 4) + 32 * i, 4) == 3 for i in range(number(data, 44, 2))):
        return "it is not linked statically"
    if number(data, 16, 2) != 2:
        return "it is a library, a part of a program or a position-independent program"
    table, count = number(data, 28, 4), number(data, 44, 2)
    sections, many = number(data, 32, 4), number(data, 48, 2)
    if not count or number(data, 42, 2) != 32 or table + 32 * count > len(data) or sections + 40 * many > len(data):
        return "it is not complete"
    for i in range(count):
        at = table + 32 * i
        kind, start, size = number(data, at, 4), number(data, at + 4, 4), number(data, at + 16, 4)
        if start + size > len(data):
            return "it is not complete"
        if kind == 3:                           # it names a loader
            return "it is not linked statically"
        if kind == 4 and data[start + 12:start + 16] == b"GNU\0" and number(data, start + 8, 4) == 1:
            first = tuple(number(data, start + 20 + 4 * n, 4) for n in range(3))
            if first > (2, 6, 26):
                return "it is for Linux %d.%d.%d or newer" % first
    facts = {}
    for i in range(many):
        at = sections + 40 * i
        if number(data, at + 4, 4) == 0x70000003:
            start = number(data, at + 16, 4)
            facts = processor(data[start:start + number(data, at + 20, 4)])
    if facts.get(6, 0) > 5:
        return "it is for a newer processor than ARMv5"
    if number(data, 36, 4) & 0x400 or facts.get(10, 0):
        return "it uses hardware floating point"
    return None


def processor(data):
    """What the compiler wrote about the processor ("aeabi" attributes): 6 the version of the ARM processor (4 and 5 are
    ARMv5TE), 10 the hardware floating point."""
    facts, at = {}, 1
    while at + 4 < len(data):
        size = number(data, at, 4)
        name, _, rest = data[at + 4:at + size].partition(b"\0")
        at += max(size, 4)
        if name != b"aeabi" or rest[:1] != b"\x01":
            continue
        place = 5

        def value():
            nonlocal place
            total = shift = 0
            while place < len(rest):
                byte = rest[place]
                place += 1
                total |= (byte & 127) << shift
                shift += 7
                if byte < 128:
                    break
            return total

        while place < len(rest):
            tag = value()
            if tag == 32:
                value()
            if tag in (4, 5) or tag >= 32 and (tag % 2 or tag == 32):       # a text
                end = rest.find(b"\0", place)
                place = len(rest) if end < 0 else end + 1
            else:
                facts[tag] = value()
    return facts


def picture_size(data):
    """The width and height of a PNG or JPG picture, or None."""
    if data[:8] == b"\x89PNG\r\n\x1a\n" and data[12:16] == b"IHDR":
        return int.from_bytes(data[16:20], "big"), int.from_bytes(data[20:24], "big")
    at = 2 if data[:2] == b"\xff\xd8" else len(data)
    while at + 9 <= len(data) and data[at] == 0xff:
        mark, size = data[at + 1], int.from_bytes(data[at + 2:at + 4], "big")
        if 0xc0 <= mark <= 0xcf and mark not in (0xc4, 0xc8, 0xcc):
            return int.from_bytes(data[at + 7:at + 9], "big"), int.from_bytes(data[at + 5:at + 7], "big")
        at += 1 if mark == 0xff else 2 + size
    return None


def is_index_first(data):
    """Whether an M4A or MP4 file has its index ("moov") before the sound ("mdat")."""
    at = 0
    while at + 8 <= len(data):
        size, kind = int.from_bytes(data[at:at + 4], "big"), data[at + 4:at + 8]
        if size == 1:                           # the size is in the 8 bytes behind the name
            size = int.from_bytes(data[at + 8:at + 16], "big")
        if kind in (b"moov", b"mdat") or size < 8:
            return kind == b"moov"
        at += size
    return False


def check_example(app, inside, ini, report):
    """An app made from the example has none of the example's names left. The example itself keeps them all."""
    name = ini.get("name")
    if app == EXAMPLE[0]:
        if name and name != EXAMPLE[1]:
            report.add("example", place="The app folder and its files", text=app)
        return
    if name == EXAMPLE[1]:
        report.add("example", place="package.ini line %d" % ini["seen"]["name"], text=name)
    for file in (app + "Meta.lua", app + "Applet.lua", "strings.txt"):
        data = inside.get(file, b"")
        if file.endswith(".lua"):               # the words of the file: comments are not among them
            try:
                shown_texts = [(value, line) for _, value, line in Lua(data.decode("utf-8-sig")).tokens]
            except (UnicodeDecodeError, LuaError):
                continue                        # said by check_lua
        else:
            shown_texts = [(line, at) for at, line in enumerate(data.decode("utf-8", "replace").splitlines(), 1)
                           if line.startswith("\t")]
        for value, line in shown_texts:
            if EXAMPLE[1] in value:
                report.add("example", place="%s/%s line %d" % (app, file, line), text=EXAMPLE[1])


def check_content(app, inside, ini, report):
    names = None
    if "strings.txt" in inside:
        names = check_strings(app + "/strings.txt", inside["strings.txt"], report)
    for name in sorted(inside):
        full, data = app + "/" + name, inside[name]
        begin = data[:3] == b"\xef\xbb\xbf" and data[3:5] or data[:2]
        size = picture_size(data)
        if is_kernel(data):
            report.add("file_kernel", file=full)
        elif data[:4] == b"\x7fELF":
            reason = why_not_a_radio_program(data)
            if reason:
                report.add("file_program", file=full, reason=reason)
        elif data[:2] == b"MZ" or data[:4] in (b"\xfe\xed\xfa\xce", b"\xfe\xed\xfa\xcf", b"\xce\xfa\xed\xfe",
                                               b"\xcf\xfa\xed\xfe", b"\xca\xfe\xba\xbe"):
            report.add("file_program", file=full, reason="it is for another system")
        elif size or name.lower().endswith((".png", ".jpg", ".jpeg")):
            if not size or not 0 < size[0] * size[1] <= MAX_PIXELS:
                report.add("file_picture", file=full)
        elif name.lower().endswith((".m4a", ".mp4")):
            if not is_index_first(data):
                report.add("file_m4a", file=full)
        elif name.lower().endswith(".lua"):
            check_lua(app, name, data, names, report)
        elif begin == b"#!" or name.lower().endswith(".sh"):
            check_script(full, data, report)


def check_script(full, data, report):
    if data[:3] == b"\xef\xbb\xbf":
        report.add("bom", file=full)
        data = data[3:]
    if b"\r" in data:
        report.add("file_lines", file=full)
    if not re.match(rb"#! ?/bin/sh\b", data):
        report.add("file_shell", file=full)


def as_text(full, data, report):
    """The text of a Lua file or of strings.txt; None when it is not plain UTF-8."""
    if data[:3] == b"\xef\xbb\xbf":
        report.add("bom", file=full)
        data = data[3:]
    try:
        text = data.decode("utf-8")
    except UnicodeDecodeError:
        text = None
    if text is None or "\0" in text:
        report.add("encoding", file=full)
        return None
    fences = [at for at, line in enumerate(text.split("\n"), 1) if line.startswith("```")]
    for at in fences:
        report.add("fence", file=full, line=at)
    return None if fences else text


def check_strings(full, data, report):
    """Checks strings.txt and gives the names in it."""
    names = {}
    text = as_text(full, data, report)
    if text is None:
        return None
    token, token_at, english = None, 0, True

    def done():
        if token and not english:
            report.add("strings_en", file=full, line=token_at, name=token)

    for at, line in enumerate(re.split(r"\r\n|\n|\r", text), 1):
        line = line.rstrip()
        if not line or line.startswith("#"):
            continue
        if re.match(r"[A-Z]", line):
            done()
            token, token_at, english = line, at, False
            if names.setdefault(token, at) != at:
                report.add("strings_twice", file=full, line=at, name=token)
            continue
        found = re.match(r"\t+(\S+)\t+(.+)", line)
        if not found or token is None:
            report.add("strings_form", file=full, line=at)
            english = True                      # one message for one mistake
        elif found.group(1) == "EN":
            english = True
    done()
    return names


# ---- the Lua files ------------------------------------------------------------------------------------------------

# Names the radio gives a file after module(...): the functions of jive.Applet and jive.AppletMeta.
INHERITED = set("init free tieWindow tieAndShowWindow readdir setSettings getSettings getDefaultSettings storeSettings "
                "registerService jiveVersion registerApplet configureApplet defaultSettings upgradeSettings "
                "menuItem".split())
# How a file gets a name of the radio or of Lua above module(...).
FIX = {name: "local %s = %s" % (name, name) for name in (
    "pairs ipairs next tostring tonumber type print error pcall xpcall select unpack setmetatable getmetatable rawget "
    "rawset rawequal assert require load loadfile loadstring dofile setfenv getfenv collectgarbage package coroutine "
    "jive jiveMain appletManager jnt").split()}
FIX.update({name: "local %s = require(\"%s\")" % (name, name) for name in "string table math os io debug json lfs".split()})
FIX["oo"] = "local oo = require(\"loop.simple\")"
PARTS = {name: "jive.ui." + name for name in (
    "Audio Button Canvas Checkbox Choice ContextMenuWindow Event Font Framework Group Icon Keyboard Label Menu Popup "
    "RadioButton RadioGroup ScrollAccel Scrollbar SimpleMenu Slider SnapshotWindow StickyMenu Surface Task Textarea Textinput Tile "
    "Timeinput Timer Widget Window").split()}
PARTS.update({name: "jive.net." + name for name in "RequestHttp SocketHttp SocketTcp SocketUdp DNS Process".split()})
PARTS.update({"Applet": "jive.Applet", "AppletMeta": "jive.AppletMeta", "System": "jive.System"})
FIX.update({name: "local %s = require(\"%s\")" % (name, path) for name, path in PARTS.items()})



STRING_NAME = re.compile(r"[A-Z][A-Z0-9]*(?:_[A-Z0-9]+)+")


def check_lua(app, name, data, names, report):
    full = app + "/" + name
    if data[:4] == b"\x1bLua":
        report.add("lua_compiled", file=full)
        return
    text = as_text(full, data, report)
    if text is None:
        return
    meta = name == app + "Meta.lua"
    main = meta or name == app + "Applet.lua"
    try:
        lua = Lua(text)
    except LuaError as problem:
        report.add("lua_syntax", file=full, line=problem.line, error=problem.text)
        return
    if main and lua.module_line is None:
        report.add("lua_module", file=full)
    elif main and not lua.has_class:
        report.add("lua_class", file=full, name="AppletMeta" if meta else "Applet")
    if meta:
        body = {name: words for name, (_, words) in lua.functions.items()}
        if not body.get("jiveVersion"):
            report.add("lua_function", file=full, name="jiveVersion")
        if "registerApplet" not in body or not body["registerApplet"] and not body.get("configureApplet"):
            report.add("lua_function", file=full, name="registerApplet")
        line, words = lua.functions.get("jiveVersion", (0, []))
        if words and [w for w in words if w != ";"] != ["return", "1", ",", "1"]:
            report.add("lua_version", file=full, line=line)
    check_words(app, full, meta, lua, names, report)
    # what is read above module(...) and is not there: only the names that need require
    said = set()
    for word, line in lua.before:
        if word in PARTS and word not in said:
            said.add(word)
            report.add("lua_name", file=full, line=line, name=word, fix=FIX[word])
    if lua.module_line is not None and not lua.other_names:
        given = {"_M", "_NAME", "_PACKAGE"} | (INHERITED if main else set())
        for word, line, inside_function in lua.read:
            if word in given or word in lua.written or word in said or main and word == "log" and inside_function:
                continue
            said.add(word)
            if word == "log":
                if main:
                    report.add("lua_log", file=full, line=line)
                    continue
                fix = "local log = require(\"jive.utils.log\").logger(\"applet.%s\")" % app
            else:
                fix = FIX.get(word)
            report.add("lua_name" if fix else "lua_unknown", file=full, line=line, name=word, fix=fix)


def check_words(app, full, meta, lua, names, report):
    """The checks that look at a few words in a row."""
    kinds = [t[0] for t in lua.tokens]
    words = [t[1] for t in lua.tokens]
    for at, (kind, word, line) in enumerate(lua.tokens):
        if kind != "name":
            continue
        after = kinds[at + 1:at + 7]
        if word == "menuItem" and after[:2] == ["(", "string"]:
            if meta and not words[at + 2].startswith(app):
                report.add("lua_id", file=full, line=line, name=words[at + 2], app=app)
            text = words[at + 6] if after[2:] == [",", "string", ",", "string"] else ""
            if STRING_NAME.fullmatch(text) and text not in (names or ()):
                report.add("strings_missing", file=full, line=line, name=text)
        elif word == "string" and at and kinds[at - 1] == ":" and after[:2] == ["(", "string"]:
            if after[2] in (")", ",") and words[at + 2] not in (names or ()):
                report.add("strings_missing", file=full, line=line, name=words[at + 2])
        elif meta and word in ("os", "io") and after[:2] == [".", "name"] and words[at + 2] in ("execute", "popen"):
            report.add("lua_meta", file=full, line=line, name=word + "." + words[at + 2])


class LuaError(Exception):
    def __init__(self, line, text):
        super().__init__(text)
        self.line, self.text = line, text


KEYWORDS = set("and break do else elseif end false for function if in local nil not or repeat return then true until "
               "while".split())
# != & | << >> are not in standard Lua 5.1. The radio's Lua has them.
SIGN = re.compile(r"\.\.\.|\.\.|==|~=|!=|<=|>=|<<|>>|[-+*/%^#<>=(){}\[\];:,.&|]")
NUMBER = re.compile(r"0[xX][0-9a-fA-F]+|(?:[0-9]+\.?[0-9]*|\.[0-9]+)(?:[eE][-+]?[0-9]+)?")
WORD = re.compile(r"[A-Za-z_][A-Za-z0-9_]*")
LONG = re.compile(r"\[(=*)\[")
ESCAPE = re.compile(r"\\([0-9]{1,3}|.)", re.S)
# How strongly an operator holds what is left and right of it, as in Lua 5.1.
LEFT = {"or": 1, "and": 2, "<": 3, ">": 3, "<=": 3, ">=": 3, "~=": 3, "!=": 3, "==": 3, "|": 3, "&": 3, "<<": 3,
        ">>": 3, "..": 5, "+": 6, "-": 6, "*": 7, "/": 7, "%": 7, "^": 10}
RIGHT = dict(LEFT, **{"..": 4, "^": 9})
MAX_LOCALS, MAX_OUTER, MAX_LEVELS = 200, 60, 150        # Lua: 200, 60, and 200 levels less those the radio has used


class Lua:
    """Reads one Lua 5.1 file to its end: raises LuaError at the first mistake, and notes the names it uses."""

    def __init__(self, text):
        self.before = []            # (name read above module(...) that is not local, line)
        self.read = []              # (global name called or looked into after module(...), line, inside a function)
        self.written = set()        # global names set anywhere
        self.functions = {}         # {name of a function of the file: (line, the words of its body)}
        self.has_class = False      # whether a line oo.class(_M, ...) is there
        self.module_line = None
        self.other_names = False    # names come from elsewhere: package.seeall, or a class made from another applet's
        self.tokens = list(self.split(text))
        self.at = 0
        self.scopes = [(0, {})]     # for each open block: its function's level, {local name: its number}
        self.dots = [True]          # for each open function: does it take "..."
        self.loops = [0]
        self.locals = [0]           # for each open function: its local names at this place
        self.outer = [set()]        # for each open function: the local names of outer functions that it uses
        self.count = 0
        self.depth = 0
        self.block()
        if self.kind != "eof":
            self.fail("%s is not expected here" % self.found())

    # -- the words of the file

    def split(self, text):
        at, line = 0, 1
        if text.startswith("#"):    # the first line may be a comment that begins with #
            at = len(text.split("\n", 1)[0])
        size = len(text)
        while at < size:
            c = text[at]
            if c == "\n":
                line += 1
                at += 1
            elif c in " \t\r\f\v":
                at += 1
            elif text.startswith("--", at):
                long = LONG.match(text, at + 2)
                if long:
                    end = self.long_end(text, long, line, "comment")
                    line += text.count("\n", at, end)
                    at = end + len(long.group(1)) + 2
                else:
                    end = text.find("\n", at)
                    at = size if end < 0 else end
            elif c in "\"'":
                end = at + 1
                while end < size and text[end] != c and text[end] != "\n":
                    end += 3 if text.startswith("\\\r\n", end) else 2 if text[end] == "\\" else 1
                if end >= size or text[end] != c:
                    raise LuaError(line, "the text that begins here with %s has no closing %s." % (c, c))
                for number_ in ESCAPE.findall(text, at + 1, end):
                    if number_.isdigit() and int(number_) > 255:
                        raise LuaError(line, "\\%s is not a character. The highest number is 255." % number_)
                yield "string", text[at + 1:end], line
                line += text.count("\n", at, end)
                at = end + 1
            elif LONG.match(text, at):
                long = LONG.match(text, at)
                end = self.long_end(text, long, line, "text")
                yield "string", text[long.end():end], line
                line += text.count("\n", at, end)
                at = end + len(long.group(1)) + 2
            elif c.isascii() and (c.isdigit() or c == "." and text[at + 1:at + 2].isascii()
                                  and text[at + 1:at + 2].isdigit()):
                found = NUMBER.match(text, at)
                end = found.end()
                if end < size and (text[end].isalnum() or text[end] in "_."):
                    raise LuaError(line, "\"%s\" is not a valid number." % re.compile(r"[\w.]+").match(text, at).group())
                yield "number", found.group(), line
                at = end
            else:
                found = WORD.match(text, at)
                if found:
                    word = found.group()
                    yield (word if word in KEYWORDS else "name"), word, line
                else:
                    found = SIGN.match(text, at)
                    if not found:
                        raise LuaError(line, "the character \"%s\" is not allowed here." % shown(c))
                    yield found.group(), found.group(), line
                at = found.end()
        yield "eof", "", line

    @staticmethod
    def long_end(text, long, line, what):
        """Where the text or comment that begins with [[ or [=[ ends."""
        end = text.find("]" + long.group(1) + "]", long.end())
        if end < 0:
            raise LuaError(line, "the %s that begins here with %s has no end. Add %s." %
                           (what, long.group(), long.group().replace("[", "]")))
        if not long.group(1) and "[[" in text[long.end():end]:
            raise LuaError(line, "the %s that begins here with [[ holds another [[. Write [=[ and ]=] around it." % what)
        return end

    @property
    def kind(self):
        return self.tokens[self.at][0]

    @property
    def value(self):
        return self.tokens[self.at][1]

    @property
    def line(self):
        return self.tokens[self.at][2]

    def found(self):
        if self.kind == "eof":
            return "the end of the file"
        return "\"%s\"" % shown(self.value)

    def fail(self, text):
        before = self.tokens[self.at - 1] if self.at else ("", "", 0)
        if "string" in (before[0], self.kind) and before[0] in ("string", "name") and before[2] == self.line:
            text += ". For a quotation mark inside a text write \\\""
        raise LuaError(self.line, text + ".")

    def take(self, kind):
        if self.kind == kind:
            self.at += 1
            return True
        return False

    def need(self, kind, opened=None):
        """The next word must be `kind`; `opened` is (word, line) of what it closes."""
        if self.kind == kind:
            value = self.value
            self.at += 1
            return value
        wanted = "a name" if kind == "name" else "\"%s\"" % kind
        if opened and opened[1] != self.line:
            wanted += " for the \"%s\" in line %d" % opened
        self.fail("%s is expected here, not %s" % (wanted, self.found()))

    # -- names

    def is_local(self, name):
        """Whether the name is local. A local name of an outer function is counted for the functions between."""
        for level, scope in reversed(self.scopes):
            if name in scope:
                for outer in self.outer[level + 1:]:
                    outer.add(scope[name])
                    if len(outer) > MAX_OUTER:
                        self.fail("this function uses more than %d local names from outside it" % MAX_OUTER)
                return True
        return False

    def add_locals(self, names, hidden=0):
        level, scope = self.scopes[-1]
        for name in names:
            self.count += 1
            scope[name] = self.count
        self.locals[-1] += len(names) + hidden
        if self.locals[-1] > MAX_LOCALS:
            self.fail("more than %d local names in one function" % MAX_LOCALS)

    def use(self, name, line, looked_into):
        """A name is read. When it is called or looked into and has no value, that is an error on the radio."""
        if self.is_local(name):
            return
        if self.module_line is None:
            self.before.append((name, line))
        elif looked_into:
            self.read.append((name, line, len(self.dots) > 1))

    # -- statements

    def block(self):
        self.deeper()
        self.statements()
        self.depth -= 1

    def deeper(self):
        self.depth += 1
        if self.depth > MAX_LEVELS:
            self.fail("too many blocks, brackets or operators inside each other")

    def statements(self):
        while True:
            if self.kind in ("eof", "end", "else", "elseif", "until"):
                return
            if self.kind == "return":
                self.at += 1
                if self.kind not in ("eof", "end", "else", "elseif", "until", ";"):
                    self.expressions()
                self.take(";")
                self.last("return")
                return
            if self.kind == "break":
                if not self.loops[-1]:
                    self.fail("\"break\" stands outside a loop")
                self.at += 1
                self.take(";")
                self.last("break")
                return
            self.statement()
            self.take(";")

    def last(self, word):
        if self.kind not in ("eof", "end", "else", "elseif", "until"):
            self.fail("%s after \"%s\" is not allowed: \"%s\" must be the last statement of its block"
                      % (self.found(), word, word))

    def inner(self, names=(), loop=False, hidden=0):
        """A block with its own local names; `hidden` are the ones that Lua adds."""
        there = self.locals[-1]
        self.scopes.append((len(self.dots) - 1, {}))
        self.add_locals(names, hidden)
        self.loops[-1] += loop
        self.block()
        self.loops[-1] -= loop
        self.scopes.pop()
        self.locals[-1] = there

    def statement(self):
        kind, opened = self.kind, (self.value, self.line)
        if kind == "if":
            self.at += 1
            self.expression()
            self.need("then")
            self.inner()
            while self.kind == "elseif":
                self.at += 1
                self.expression()
                self.need("then")
                self.inner()
            if self.take("else"):
                self.inner()
            self.need("end", opened)
        elif kind == "while":
            self.at += 1
            self.expression()
            self.need("do")
            self.inner(loop=True)
            self.need("end", opened)
        elif kind == "do":
            self.at += 1
            self.inner()
            self.need("end", opened)
        elif kind == "for":
            self.at += 1
            names = [self.need("name")]
            if self.take("="):
                self.expression()
                self.need(",")
                self.expression()
                if self.take(","):
                    self.expression()
            else:
                while self.take(","):
                    names.append(self.need("name"))
                self.need("in")
                self.expressions()
            self.need("do")
            self.inner(names, loop=True, hidden=3)
            self.need("end", opened)
        elif kind == "repeat":
            self.at += 1
            there = self.locals[-1]
            self.scopes.append((len(self.dots) - 1, {}))
            self.loops[-1] += 1
            self.block()
            self.loops[-1] -= 1
            self.need("until", opened)
            self.expression()       # sees the names of the block
            self.scopes.pop()
            self.locals[-1] = there
        elif kind == "function":
            self.at += 1
            line, name, method, whole = self.line, self.need("name"), False, True
            while self.kind in (".", ":"):
                method = self.kind == ":"
                whole = False
                self.at += 1
                self.need("name")
                if method:
                    break
            if not whole:
                self.use(name, line, True)
            elif not self.is_local(name):
                self.written.add(name)
            start = self.at
            self.body(method, opened)
            if whole and len(self.dots) == 1:
                words = [t[1] for t in self.tokens[start:self.at - 1]]
                self.functions[name] = (line, words[words.index(")") + 1:])
        elif kind == "local":
            self.at += 1
            if self.take("function"):
                self.add_locals([self.need("name")])
                self.body(False, ("function", opened[1]))
            else:
                names = [self.need("name")]
                while self.take(","):
                    names.append(self.need("name"))
                if self.take("="):
                    self.expressions()
                self.add_locals(names)
        else:
            self.call_or_set()

    def call_or_set(self):
        start = self.at
        what = self.suffixed(True)
        if self.kind in ("=", ","):
            targets = [(what, start)]
            while self.take(","):
                start = self.at
                targets.append((self.suffixed(True), start))
            for (what, name), start in targets:
                if what == "call" or what == "group":
                    self.fail("a value cannot be given to this")
                if what == "name" and not self.is_local(name):
                    self.written.add(name)
            self.need("=")
            self.expressions()
        elif what[0] != "call":
            self.fail("%s is not expected here" % self.found())
        elif self.tokens[start][1] == "module" and self.module_line is None and self.tokens[start + 1][0] in ("(", "string"):
            self.module_line = self.tokens[start][2]
            self.other_names |= "seeall" in [t[1] for t in self.tokens[start:self.at]]
        else:
            words = [t[1] for t in self.tokens[start:self.at]]
            if words[1:6] == [".", "class", "(", "_M", ","]:
                self.has_class = True
                self.other_names |= words[6] not in ("Applet", "AppletMeta")

    def body(self, method, opened):
        paren = ("(", self.line)
        self.need("(")
        names, open_end = ["self"] if method else [], False
        if self.kind != ")":
            while True:
                if self.take("..."):
                    open_end = True
                    break
                names.append(self.need("name"))
                if not self.take(","):
                    break
        self.need(")", paren)
        self.dots.append(open_end)
        self.loops.append(0)
        self.locals.append(0)
        self.outer.append(set())
        self.inner(names + (["arg"] if open_end else []))
        self.outer.pop()
        self.locals.pop()
        self.loops.pop()
        self.dots.pop()
        self.need("end", opened)

    # -- expressions

    def expressions(self):
        self.expression()
        while self.take(","):
            self.expression()

    def expression(self, limit=0):
        self.deeper()
        if self.kind in ("not", "-", "#"):
            self.at += 1
            self.expression(8)
        else:
            self.simple()
        while LEFT.get(self.kind, 0) > limit:
            power = RIGHT[self.kind]
            self.at += 1
            self.expression(power)
        self.depth -= 1

    def simple(self):
        kind = self.kind
        if kind in ("number", "nil", "true", "false"):
            self.at += 1
        elif kind == "string":
            self.at += 1
        elif kind == "...":
            if not self.dots[-1]:
                self.fail("\"...\" is only allowed in a function that has ... in its brackets")
            self.at += 1
        elif kind == "{":
            self.table()
        elif kind == "function":
            opened = ("function", self.line)
            self.at += 1
            self.body(False, opened)
        else:
            self.suffixed()

    def table(self):
        opened = ("{", self.line)
        self.need("{")
        while self.kind != "}":
            if self.kind == "name" and self.tokens[self.at + 1][0] == "=":
                self.at += 2
                self.expression()
            elif self.kind == "[":
                inner = ("[", self.line)
                self.at += 1
                self.expression()
                self.need("]", inner)
                self.need("=")
                self.expression()
            else:
                self.expression()
            if not self.take(",") and not self.take(";"):
                break
        self.need("}", opened)

    def suffixed(self, target=False):
        """A name or a value in brackets with what follows it. Gives (what it is, the name). `target`: it begins a
        statement, so that a "=" or "," after a name sets the name."""
        if self.kind == "name":
            name, line = self.value, self.line
            what = ("name", name)
            self.at += 1
            if not target or self.kind not in ("=", ","):
                self.use(name, line, self.kind in (".", "[", ":", "(", "{", "string"))
            else:
                self.is_local(name)
        elif self.kind == "(":
            opened = ("(", self.line)
            self.at += 1
            self.expression()
            self.need(")", opened)
            what = ("group", None)
        else:
            self.fail("%s is not expected here" % self.found())
        while True:
            kind = self.kind
            if kind == ".":
                self.at += 1
                self.need("name")
                what = ("field", None)
            elif kind == "[":
                opened = ("[", self.line)
                self.at += 1
                self.expression()
                self.need("]", opened)
                what = ("field", None)
            elif kind == ":":
                self.at += 1
                self.need("name")
                if self.kind not in ("(", "{", "string"):
                    self.fail("\"(\" is expected here, not %s" % self.found())
                self.arguments()
                what = ("call", None)
            elif kind in ("(", "{", "string"):
                self.arguments()
                what = ("call", None)
            else:
                return what

    def arguments(self):
        if self.kind == "string":
            self.at += 1
        elif self.kind == "{":
            self.table()
        else:
            if self.line != self.tokens[self.at - 1][2]:
                self.fail("a \"(\" at the beginning of a line is not clear. Put it at the end of the line before")
            opened = ("(", self.line)
            self.at += 1
            if self.kind != ")":
                self.expressions()
            self.need(")", opened)


# ---- the check ----------------------------------------------------------------------------------------------------

def check(path):
    """Checks the package at `path`. Gives ([(message id, text)], the PASS line or None)."""
    report = Report()
    files = read_folder(path, report) if os.path.isdir(path) else read_zip(path, report)
    if files is None:
        return report.problems, None
    if os.path.isdir(path) and "package.ini" not in files and os.path.isfile(os.path.join(path, "..", "package.ini")):
        report.add("ini_above")
        return report.problems, None
    app, inside, data = check_files(files, report)
    ini = check_ini(data, report) if data is not None else {}
    if app:
        check_example(app, inside, ini, report)
        check_content(app, inside, ini, report)
    if report.problems:
        return report.problems, None
    size = sum(len(d) for d in inside.values())
    return [], "PASS: %s %s by %s. App folder %s: %d files, %d KB." % (
        ini["name"], ini["version"], ini["author"], app, len(inside), (size + 1023) // 1024)


def main(arguments):
    if len(arguments) != 1 or arguments[0] in ("-h", "--help"):
        print(__doc__.strip())
        return 2
    if not os.path.exists(arguments[0]):
        print("%s: does not exist here. Type the name of your folder or zip. Open the terminal in the folder that holds "
              "it." % arguments[0])
        return 2
    sys.setrecursionlimit(5000)                 # the Lua reader goes 150 levels deep
    problems, passed = check(arguments[0])
    # a console that cannot show a letter shows a mark in its place
    sys.stdout.reconfigure(errors="backslashreplace")
    for _, text in problems:
        print(text)
    if passed:
        print(passed)
        if " by %s. App folder " % EXAMPLE[2] in passed and " App folder %s:" % EXAMPLE[0] not in passed:
            print("package.ini: the author is still \"%s\". Write your name before you give the package to anyone."
                  % EXAMPLE[2])
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
