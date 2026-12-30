# rules.py - writes src\rules.rs: the messages, names and limits of making-apps/check_package.py, for the same check inside Radio Viewer
r"""
    python source/viewer/rules.py            writes src\rules.rs
    python source/viewer/rules.py --check    says whether it is up to date (exit 1 when not)

The way the check works is written by hand in src\check.rs and src\lua.rs.
"""
import sys
from pathlib import Path

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent.parent / "making-apps"))
import check_package as c  # noqa: E402


def text(s):
    return '"' + s.replace("\\", "\\\\").replace('"', '\\"').replace("\t", "\\t") + '"'


def pairs(name, items):
    return "pub const %s: &[(&str, &str)] = &[\n%s];\n" % (name, "".join("    (%s, %s),\n" % (text(a), text(b)) for a, b in items))


def words(name, items):
    return "pub const %s: &[&str] = &[%s];\n" % (name, ", ".join(text(i) for i in items))


out = "// rules.rs - written by rules.py from check_package.py: the messages, names and limits of the check; not changed by hand\n"
out += "#![cfg_attr(rustfmt, rustfmt::skip)]\n\n"
out += "pub const KIND: &str = %s;\n" % text(c.KIND)
out += "/// Every line of package.ini: its name, the first Toolkit that reads it, whether it is required, an example.\n"
out += "pub const LINES: &[(&str, &str, bool, &str)] = &[\n%s];\n" % "".join(
    "    (%s, %s, %s, %s),\n" % (text(k), text(v[0]), str(v[1]).lower(), text(v[2])) for k, v in c.LINES.items())
for name in ("MAX_FILES", "MAX_BYTES", "MAX_FILE_NAME", "MAX_PATH", "MAX_PIXELS", "MAX_LOCALS", "MAX_OUTER", "MAX_LEVELS"):
    out += "pub const %s: usize = %d;\n" % (name, getattr(c, name))
out += "pub const MAX_NAME: usize = %d;\npub const MAX_AUTHOR: usize = %d;\n" % (c.SHOWN["name"], c.SHOWN["author"])
out += "pub const EXAMPLE: [&str; 3] = [%s];\n" % ", ".join(text(e) for e in c.EXAMPLE)
out += words("TAKEN", c.TAKEN) + words("PRODUCTS", c.PRODUCTS) + words("INHERITED", sorted(c.INHERITED))
out += words("KEYWORDS", sorted(c.KEYWORDS))
out += words("PARTS", sorted(c.PARTS)) + pairs("FIX", sorted(c.FIX.items())) + pairs("MESSAGES", c.MESSAGES.items())

to = HERE / "src/rules.rs"
if "--check" in sys.argv:
    same = to.exists() and to.read_text(encoding="utf-8") == out
    print("rules.rs is", "up to date" if same else "OLD: run rules.py")
    sys.exit(0 if same else 1)
to.write_text(out, encoding="utf-8", newline="\n")
print("written", to, len(out))
