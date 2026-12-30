# licenses.py - makes LICENSES.txt of the kit: what is in it, whose it is, and every license text, read from the sources; kit.py uses it
r"""
    python source/viewer/licenses.py [<file>]      writes the text (LICENSES.txt), or prints its size

The texts of SqueezePlay and of the libraries in it are read from its source, squeezeplay\
source_758bc11.zip; those of the Rust libraries in Radio Viewer.exe from the packages that cargo built it from, and for a
package without one the unchanged text of its license from another package. A part without a license text stops the kit.
"""
import re
import subprocess
import sys
import tarfile
import zipfile
from html import unescape
from io import BytesIO
from pathlib import Path

HERE = Path(__file__).resolve().parent
PROJECT = HERE.parent.parent
SOURCE = HERE / "squeezeplay/source_758bc11.zip"
RUST = Path(subprocess.run(["rustc", "--print", "sysroot"], capture_output=True, text=True, check=True, cwd=HERE).stdout.strip())
BASE = PROJECT / "upstream/standalone-base/LICENSE"
SITE = "https://github.com/ralph-irving/squeezeplay"
COMMIT = "758bc110e16de4a61905e19d012a0ad25d97859b"      # of source_758bc11.zip; one commit after the program's, which changed the version and build files only
PROGRAM = "9bad3c1f55f45575d985c37d73c4f1513c5a64d7"     # squeezeplay.exe 9.0.0 r1597
CHANGED = "2026-12-27"      # the day of the changed byte (kit.py)
HOME = "https://github.com/HieronymusFox/ue-smart-radio-toolkit"

# (part, version, where it is in the kit, license, the file with its text in SqueezePlay's source, lines of it when it is part of a file)
PARTS = [
    ("SqueezePlay", "9.0.0 r1597", "squeezeplay.exe, lua", "BSD, 3 clauses", "squeezeplay/LICENSE", None),
    ("libmad", "0.15.1b", "in squeezeplay.exe", "GNU GPL, version 2 or later", "libmad-0.15.1b.tar.gz!libmad-0.15.1b/COPYING", None),
    ("Tremor", "", "in squeezeplay.exe", "GNU GPL, version 2 (the text beside its source)", "Tremor/COPYING", None),
    ("Kiss FFT", "", "in squeezeplay.exe", "BSD, 3 clauses", "squeezeplay/src/audio/kiss_fft.c", (2, 13)),
    ("ALAC decoder of FFmpeg", "", "in squeezeplay.exe", "GNU LGPL, version 2.1 or later", "squeezeplay/src/audio/alac/alac.c", (1, 20)),
    ("tolua++", "1.0.92", "in squeezeplay.exe", "free, see its text", "tolua++-1.0.92/debian/copyright", None),
    ("Fraunhofer FDK AAC", "2.0.3", "fdk-aac-1.dll", "its own", "fdk-aac-2.0.3/NOTICE", None),
    ("FLAC", "1.2.1", "libFLAC_dynamic.dll", "BSD, 3 clauses", "flac-1.2.1/COPYING.Xiph", None),
    ("libogg", "1.2.2", "libogg.dll", "BSD, 3 clauses", "libogg-1.2.2/COPYING", None),
    ("PortAudio", "v19 r1360", "portaudio.dll", "MIT", "portaudio_v19_1360/LICENSE.txt", None),
    ("SDL", "1.2.15", "SDL.dll", "GNU LGPL, version 2.1 or later", "SDL-1.2.15/COPYING", None),
    ("SDL_image", "1.2.5", "SDL_image.dll", "GNU LGPL, version 2.1 or later", "SDL_image-1.2.5/COPYING", None),
    ("SDL_gfx", "2.0.15", "SDL_gfx.dll", "GNU LGPL, version 2.1 or later", "SDL_gfx-2.0.15/LICENSE", None),
    ("SDL_ttf", "2.0.11", "SDL_ttf.dll", "zlib", "SDL_ttf-2.0.11/COPYING", None),
    ("FreeType", "", "in SDL_ttf.dll", "FreeType License", "SDL_ttf-2.0.11/VisualC/external/lib/x86/LICENSE.freetype.txt", None),
    ("libpng", "1.2.10", "libpng12.dll", "libpng", "libpng-1.2.32/LICENSE", None),
    ("libjpeg", "6b", "jpeg.dll", "of the Independent JPEG Group", "jpeg-6b/README", (111, 188)),
    ("zlib", "1.2.3", "zlib1.dll", "zlib", "zlib123/zlib.h", (1, 23)),
    ("Expat", "2.0.1", "libexpat.dll", "MIT", "expat-2.0.1/COPYING", None),
    ("Lua", "5.1.5", "lua.dll", "MIT", "lua-5.1.5/COPYRIGHT", None),
    ("LuaSocket", "2.0.2", "socket, mime, lua/socket.lua, lua/ltn12.lua", "MIT", "luasocket-2.0.2/LICENSE", None),
    ("LuaFileSystem", "1.2", "lfs.dll", "MIT", "luafilesystem-1.2/doc/us/license.html", None),
    ("LuaExpat", "1.0.2", "lxp.dll", "MIT", "luaexpat-1.0.2/doc/us/license.html", None),
    ("luajson", "", "json.dll", "MIT", "luajson/COPYING", None),
    ("luamd5", "", "md5.dll, sha1.dll", "public domain", "luamd5/README", None),
    ("LuaZipFilter", "0.1", "zipfilter.dll", "MIT", "luazipfilter/LICENSE", None),
    ("LOOP", "2.2 alpha", "lua/loop", "\u00a9 2004-2005 Tecgraf, PUC-Rio; its source has no license text", "loop-2.2-alpha/loop/simple.lua", (1, 14)),
    ("GNU FreeFont", "2009-01-04", "fonts", "GNU GPL, version 3 or later, with the font exception", "freefont-20090104/COPYING", None),
    ("The font exception", "", "fonts", "", "freefont-20090104/README", "exception"),
    ("Microsoft Visual C++ 2008 runtime", "9.0", "Microsoft.VC90.CRT", "redistributable file of Microsoft", None, None),
]


def of_source(z, path):
    top = next(n for n in z.namelist() if n.endswith("src/")) if any(n.endswith("src/") for n in z.namelist()) else "src/"
    if "!" in path:
        outer, inner = path.split("!")
        with tarfile.open(fileobj=BytesIO(z.read(top + outer))) as t:
            return t.extractfile(inner).read()
    return z.read(top + path)


def text_of(z, path, lines):
    data = of_source(z, path)
    try:
        text = data.decode("utf-8")
    except UnicodeDecodeError:
        text = data.decode("latin-1")
    text = text.replace("\r\n", "\n").replace("\x0c", "")
    if path.endswith(".html"):
        text = re.sub(r"(?s)<(script|style).*?</\1>|<[^>]+>", "", text)
        text = unescape(re.sub(r"\n\s*\n+", "\n\n", text))
        text = text[text.index("Copyright") :] if "Copyright" in text else text
        text = re.split(r"\n\s*(?:\$Id|Last modified)", text)[0]
    if lines == "exception":
        at = text.index("As a special exception")
        text = text[at:text.index("Files and their suffixes")]
    elif lines:
        text = "\n".join(text.split("\n")[lines[0] - 1:lines[1]])
    return "\n".join(x.rstrip() for x in text.strip("\n").split("\n"))


def rust_parts():
    """(name, version, license, [texts]) of every library that is in Radio Viewer.exe."""
    out = subprocess.run(["cargo", "metadata", "--offline", "--format-version", "1", "--filter-platform", "x86_64-pc-windows-msvc"],
                         capture_output=True, text=True, encoding="utf-8", cwd=HERE).stdout
    import json
    data = json.loads(out[out.index('{"packages"'):])
    packages = {p["id"]: p for p in data["packages"]}
    nodes = {n["id"]: n for n in data["resolve"]["nodes"]}
    todo, seen = [data["resolve"]["root"]], set()
    while todo:
        i = todo.pop()
        if i not in seen:
            seen.add(i)
            todo += [d["pkg"] for d in nodes[i]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
    for i in sorted(seen - {data["resolve"]["root"]}, key=lambda i: (packages[i]["name"], packages[i]["version"])):
        p = packages[i]
        folder = Path(p["manifest_path"]).parent
        files = [f for f in sorted(folder.rglob("*")) if f.is_file() and len(f.relative_to(folder).parts) <= 3
                 and re.match(r"(?i)(licen[sc]e|copying|copyright|notice|ofl|ufl|unlicense)", f.name) and f.suffix.lower() not in (".rs", ".ttf", ".py")]
        yield p["name"], p["version"], p["license"] or "see its text", [f.read_text(encoding="utf-8", errors="replace").replace("\r\n", "\n").strip() for f in files]


def fill(own, name, license_):
    """A package without a text: its license is one whose text is the same for everybody, taken from another package."""
    wanted = "Apache License" if "Apache-2.0" in license_ else "Boost Software License" if license_ == "BSL-1.0" else None
    whole = [t for t in own if wanted and t.lstrip().startswith(wanted) and (wanted[0] == "B" or "END OF TERMS AND CONDITIONS" in t)]
    if not whole:
        raise SystemExit("REFUSED: no license text of %s (%s)" % (name, license_))
    own[max(whole, key=lambda t: len(own[t]))].append(name)


def licenses():
    texts, table = [], []
    with zipfile.ZipFile(SOURCE) as z:
        if z.comment.decode() != COMMIT:
            raise SystemExit("REFUSED: %s is not the source of %s" % (SOURCE.name, COMMIT))
        for name, version, where, license_, path, lines in PARTS:
            table.append("%-34s %-12s %-46s %s" % (name, version, where, license_))
            if path:
                text = text_of(z, path, lines)
                if len(text) < 200:
                    raise SystemExit("REFUSED: no license text of %s in %s" % (name, path))
                texts.append((name, text))
    table.append("%-34s %-12s %-46s %s" % ("StandaloneBase", "", "lua/applets/StandaloneBase, changed", "MIT"))
    texts.append(("StandaloneBase", BASE.read_text(encoding="utf-8").strip()))
    version = subprocess.run([str(RUST / "bin/rustc.exe"), "--version"], capture_output=True, text=True).stdout.split()[1]
    rust = ["%-34s %-12s %s" % ("Rust standard library", version, "MIT OR Apache-2.0")]
    own, bare = {next(f for f in [RUST / "LICENSE-MIT", *sorted((RUST / "share/doc").rglob("LICENSE-MIT"))] if f.is_file()).read_text(encoding="utf-8").strip(): ["Rust standard library"]}, []
    for name, version, license_, found in rust_parts():
        rust.append("%-34s %-12s %s" % (name, version, license_))
        for text in found:
            own.setdefault(text, []).append(name)
        if not found:
            bare.append((name, license_))
    for name, license_ in bare:
        fill(own, name, license_)
    out = ["LICENSES.txt - the parts of Radio Viewer and their licenses\n",
           "Radio Viewer and the Lua files in SqueezePlay/lua/viewer: \u00a9 2026 Hieronymus Fox.\n"
           "The apps in SqueezePlay/lua/applets that are not SqueezePlay's own are those of Standalone Radio Apps:\n" + HOME + "\n",
           "In squeezeplay.exe one byte was changed on " + CHANGED + " (at 31E4, 08 is 10): in decode_portaudio.c, line 341,\n"
           "decode_mix_effects gets 32 in place of 24. Lua files of Standalone Radio Apps take the place of SqueezePlay's of the\n"
           "same name, and lua/jive/ui/Framework.lua has three more names of keys.\n",
           "The source of squeezeplay.exe, with libmad, Tremor and the other libraries in it:\n" + SITE + "\n"
           "squeezeplay.exe is its 9.0.0 r1597, commit\n" + PROGRAM + ".\n",
           "== In the folder SqueezePlay\n", "\n".join(x.rstrip() for x in table) + "\n", "== In Radio Viewer.exe\n", "\n".join(rust) + "\n"]
    same = {}
    for name, text in texts:
        same.setdefault(text, []).append(name)
    for text, names in list(same.items()) + list(own.items()):
        head = ", ".join(sorted(set(names), key=names.index))
        out.append("\n" + "=" * 100 + "\n" + head + "\n" + "=" * 100 + "\n\n" + text + "\n")
    return "\n".join(out)


if __name__ == "__main__":
    made = licenses()
    if len(sys.argv) > 1:
        Path(sys.argv[1]).write_text(made, encoding="utf-8", newline="\n")
    print(len(made), "characters")
