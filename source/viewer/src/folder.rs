// folder.rs - the folder of the maker: which part of it is the app, a copy of the app for the radio, and what was changed
use crate::rules::MAX_BYTES;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Debug, Clone, PartialEq)]
pub struct Package {
    /// The folder that holds package.ini.
    pub folder: PathBuf,
    /// The app folder in it, by name; None when there is none, or when it is larger than an app may be.
    pub app: Option<PathBuf>,
}

/// Whether the folder has the Meta file of an app of its own name.
fn is_app(folder: &Path) -> bool {
    folder.file_name().is_some_and(|n| folder.join(format!("{}Meta.lua", n.to_string_lossy())).is_file())
}

fn folders_in(folder: &Path) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()).collect();
    all.retain(|p| p.is_dir() && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(['.', '_'])));
    all.sort();
    all
}

/// Whether a folder has no more than an app may have, by far.
fn is_small(folder: &Path) -> bool {
    let files = state(folder);
    files.len() < MOST_LOOKED_AT && files.values().map(|(size, _)| size).sum::<u64>() <= MAX_BYTES as u64
}

/// The package in the folder that was chosen. Any folder can be chosen: an app that is too large is left out, because
/// the app is copied.
pub fn package(chosen: &Path) -> Package {
    let mut package = find(chosen);
    package.app = package.app.filter(|a| is_small(a));
    package
}

/// The folder that was chosen, the one above it when it is the app folder, or the only one in it when a zip was unpacked
/// into a folder of its own.
fn find(chosen: &Path) -> Package {
    let mut folder = chosen.to_path_buf();
    if !folder.join("package.ini").is_file() {
        if let Some(above) = chosen.parent().filter(|_| is_app(chosen)) {
            if above.join("package.ini").is_file() {
                return Package { folder: above.to_path_buf(), app: Some(chosen.to_path_buf()) };
            }
            return Package { folder, app: Some(chosen.to_path_buf()) };
        }
        let inside: Vec<PathBuf> = folders_in(chosen).into_iter().filter(|f| f.join("package.ini").is_file()).collect();
        if let [only] = &inside[..] {
            folder = only.clone();
        }
    }
    let all = folders_in(&folder);
    // one folder without a Meta file is the app only in a package
    let only = all.first().filter(|_| all.len() == 1 && folder.join("package.ini").is_file());
    let app = all.iter().find(|f| is_app(f)).or(only).cloned();
    Package { folder, app }
}

/// No further folder is opened after so many files.
const MOST_LOOKED_AT: usize = 5000;

/// Every file of a folder with its size and time.
pub type State = BTreeMap<PathBuf, (u64, Option<SystemTime>)>;

pub fn state(folder: &Path) -> State {
    let (mut out, mut open) = (State::new(), vec![folder.to_path_buf()]);
    while let Some(here) = open.pop() {
        for entry in std::fs::read_dir(&here).into_iter().flatten().flatten() {
            match entry.metadata() {
                Ok(m) if m.is_dir() && out.len() < MOST_LOOKED_AT => open.push(entry.path()),
                Ok(m) if m.is_file() => {
                    out.insert(entry.path(), (m.len(), m.modified().ok()));
                }
                _ => {}
            }
        }
    }
    out
}

/// Copies a folder; `to` is emptied first.
pub fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
    if to.exists() {
        std::fs::remove_dir_all(to)?;
    }
    copy_into(from, to)
}

fn copy_into(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy_into(&entry.path(), &target)?;
        } else if kind.is_file() {
            // the bytes alone: a file that is protected against writing would be so in the copy too
            std::fs::write(&target, std::fs::read(entry.path())?)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("radio-viewer-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn file(path: PathBuf, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn the_package_is_found_from_every_folder_of_it() {
        let root = new("find");
        let (p, app) = (root.join("egg-1.0.0"), root.join("egg-1.0.0").join("EggTimer"));
        file(p.join("package.ini"), "[package]");
        file(app.join("EggTimerMeta.lua"), "");
        let right = Package { folder: p.clone(), app: Some(app.clone()) };
        assert_eq!(package(&p), right);
        assert_eq!(package(&app), right);
        assert_eq!(package(&root), right);
        // a second folder beside the app folder: the one with the Meta file is the app
        file(p.join("Aaa").join("notes.txt"), "");
        assert_eq!(package(&p), right);
        // an app folder alone, without package.ini anywhere
        file(root.join("Lone").join("LoneMeta.lua"), "");
        assert_eq!(package(&root.join("Lone")), Package { folder: root.join("Lone"), app: Some(root.join("Lone")) });
        // nothing of an app
        file(root.join("Empty").join("a.txt"), "");
        assert_eq!(package(&root.join("Empty")).app, None);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_folder_that_is_no_app_is_not_taken_for_one() {
        let root = new("other");
        file(root.join("Films").join("film.txt"), "x");
        assert_eq!(package(&root).app, None);
        // in a package the only folder is the app, also when its Meta file is missing
        file(root.join("package.ini"), "[package]");
        assert_eq!(package(&root).app, Some(root.join("Films")));
        // larger than an app may be: not copied
        let big = std::fs::File::create(root.join("Films").join("film.mp4")).unwrap();
        big.set_len(MAX_BYTES as u64).unwrap();
        assert_eq!(package(&root).app, None);
        drop(big);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_copy_is_the_folder_as_it_is_now() {
        let root = new("copy");
        let (from, to) = (root.join("a"), root.join("b"));
        file(from.join("x.lua"), "one");
        file(from.join("sub").join("y.png"), "two");
        file(to.join("old.lua"), "gone");
        copy(&from, &to).unwrap();
        assert!(!to.join("old.lua").exists());
        assert_eq!(std::fs::read(to.join("sub").join("y.png")).unwrap(), b"two");
        let before = state(&from);
        file(from.join("x.lua"), "three");
        assert_ne!(state(&from), before);
        std::fs::remove_dir_all(root).unwrap();
    }
}
