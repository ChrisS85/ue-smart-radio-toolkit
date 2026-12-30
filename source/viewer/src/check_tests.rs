// check_tests.rs - the check on small folders
use crate::check::{check, shown};
use std::path::PathBuf;

const INI: &str = "[package]\nkind = 3rd party\nname = Egg Timer\nversion = 1.0.0\nauthor = Hieronymus Fox\ntoolkit = 1.1.80\n";
const META: &str = "local oo = require(\"loop.simple\")\nlocal AppletMeta = require(\"jive.AppletMeta\")\nlocal jiveMain = jiveMain\nmodule(...)\noo.class(_M, AppletMeta)\nfunction jiveVersion(self) return 1, 1 end\nfunction registerApplet(self)\n\tjiveMain:addItem(self:menuItem(\"EggTimer\", \"home\", \"Egg Timer\", function(applet) applet:show() end, 80))\nend\n";
const APPLET: &str = "local oo = require(\"loop.simple\")\nlocal Applet = require(\"jive.Applet\")\nlocal Window = require(\"jive.ui.Window\")\nmodule(...)\noo.class(_M, Applet)\nfunction show(self)\n\tself:tieAndShowWindow(Window(\"text_list\", \"Egg Timer\"))\nend\n";

fn folder(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let root = std::env::temp_dir().join(format!("radio-viewer-check-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for (path, text) in [("package.ini", INI), ("EggTimer/EggTimerMeta.lua", META), ("EggTimer/EggTimerApplet.lua", APPLET)].iter().chain(files) {
        let to = root.join(path);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::write(to, text).unwrap();
    }
    root
}

fn problems(name: &str, files: &[(&str, &str)]) -> Vec<String> {
    let root = folder(name, files);
    let out = check(&root);
    std::fs::remove_dir_all(root).unwrap();
    out.problems
}

#[test]
fn a_good_package_passes_with_its_name_and_version() {
    let root = folder("good", &[]);
    let out = check(&root);
    assert_eq!(out.problems, Vec::<String>::new());
    assert_eq!(out.passed.as_deref(), Some("PASS: Egg Timer 1.0.0 by Hieronymus Fox. App folder EggTimer: 2 files, 1 KB."));
    assert_eq!((out.name.as_deref(), out.version.as_deref()), (Some("Egg Timer"), Some("1.0.0")));
    // the app folder in place of the package folder
    assert!(check(&root.join("EggTimer")).problems[0].starts_with("This is the app folder."));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_mistake_names_the_place() {
    let applet = APPLET.replace("function show(self)", "function show(self");
    assert_eq!(problems("syntax", &[("EggTimer/EggTimerApplet.lua", &applet)]), ["EggTimer/EggTimerApplet.lua line 7: \")\" for the \"(\" in line 6 is expected here, not \"self\"."]);
    let applet = APPLET.replace("Window(\"text_list\"", "Label(\"text_list\"");
    assert_eq!(problems("name", &[("EggTimer/EggTimerApplet.lua", &applet)]), ["EggTimer/EggTimerApplet.lua line 7: \"Label\" does not exist here. This line is missing above module(...): local Label = require(\"jive.ui.Label\")"]);
    let ini = INI.replace("1.0.0", "1.0");
    assert_eq!(problems("version", &[("package.ini", &ini)]), ["package.ini line 4: version \"1.0\" is not valid. Use three numbers with dots, for example 1.0.2."]);
    assert_eq!(problems("priority", &[("EggTimer/loadPriority.lua", "loadPriority = 1")]).len(), 1);
}

#[test]
fn long_and_hidden_text_is_shown_as_the_checker_does() {
    assert_eq!(shown("a\u{1b}b\u{a0}"), "a\\x1bb\\xa0");
    assert_eq!(shown(&"x".repeat(200)).chars().count(), 120);
    assert_eq!(shown("Größe"), "Größe");
}
