//! Where the GUI keeps saved projects and the autosave: files in the projects folder on native
//! builds, and window.localStorage in the browser build. Both backends expose the same functions.
//! Times are Unix milliseconds.

/// A saved project as the Open lists show it.
#[derive(Clone, Debug, PartialEq)]
pub struct Saved {
    /// The name shown in the list (the file name without `.groovecraft.json`, or the storage name).
    pub name: String,
    /// What `read` takes: a file path on native, a localStorage key on the web.
    pub key: String,
    pub saved_ms: u64,
}

/// The projects folder, ~/Music/GrooveCraft. Only the native build writes files here; the WAV export
/// that uses it is hidden in the browser build.
pub fn projects_dir() -> std::path::PathBuf {
    music_dir().join("GrooveCraft")
}

/// The projects folder from before 0.3.0, when the app was called BeatCraft. It is still read, and
/// nothing in it is moved or renamed: projects save absolute paths to the WAV files they use.
#[cfg(not(target_arch = "wasm32"))]
fn old_projects_dir() -> std::path::PathBuf {
    music_dir().join("BeatCraft")
}

/// Where saved work is looked for: the projects folder, then the old one.
#[cfg(not(target_arch = "wasm32"))]
pub fn projects_dirs() -> [std::path::PathBuf; 2] {
    [projects_dir(), old_projects_dir()]
}

/// Adds `saved` unless `list` has a copy of the same name that is as new or newer; replaces an older one.
fn keep_newest(list: &mut Vec<Saved>, saved: Saved) {
    match list.iter_mut().find(|s| s.name == saved.name) {
        Some(known) if known.saved_ms >= saved.saved_ms => {}
        Some(known) => *known = saved,
        None => list.push(saved),
    }
}

fn music_dir() -> std::path::PathBuf {
    let home = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap_or_else(|_| ".".into());
    std::path::PathBuf::from(home).join("Music")
}

/// The newest explicit save, or None when nothing has been saved yet.
pub fn last_save_ms() -> Option<u64> {
    list().iter().map(|s| s.saved_ms).max()
}

#[cfg(not(target_arch = "wasm32"))]
mod backend {
    use super::{projects_dir, projects_dirs, Saved};
    use std::path::{Path, PathBuf};
    use std::time::UNIX_EPOCH;

    const PROJECT_EXT: &str = ".groovecraft.json";
    /// What saved projects were called before 0.3.0. Still listed and opened; saves use the new name.
    const OLD_PROJECT_EXT: &str = ".beatcraft.json";
    /// Not listed as a saved project: it does not end in `.groovecraft.json`.
    const AUTOSAVE_FILE: &str = "autosave.recovery.json";
    const PREFS_FILE: &str = "settings.json";

    fn modified_ms(path: &Path) -> Option<u64> {
        let modified = std::fs::metadata(path).ok()?.modified().ok()?;
        modified.duration_since(UNIX_EPOCH).ok().map(|d| d.as_millis() as u64)
    }

    /// The saved projects, sorted by name, from the current and the old projects folder.
    pub fn list() -> Vec<Saved> {
        list_in(&projects_dirs())
    }

    /// The projects in `dirs`. When a name turns up more than once, only the newest copy is listed;
    /// on a tie, the earlier folder and the current extension win.
    pub(super) fn list_in(dirs: &[PathBuf]) -> Vec<Saved> {
        let mut v: Vec<Saved> = Vec::new();
        for dir in dirs {
            for ext in [PROJECT_EXT, OLD_PROJECT_EXT] {
                let Ok(entries) = std::fs::read_dir(dir) else { continue };
                for path in entries.filter_map(|e| e.ok().map(|e| e.path())) {
                    let Some(name) = path.file_name().and_then(|n| n.to_string_lossy().strip_suffix(ext).map(str::to_string)) else {
                        continue;
                    };
                    let Some(saved_ms) = modified_ms(&path) else { continue };
                    super::keep_newest(&mut v, Saved { name, key: path.to_string_lossy().into_owned(), saved_ms });
                }
            }
        }
        v.sort_by(|a, b| a.name.cmp(&b.name));
        v
    }

    /// The project text stored under `key` (a path from `list`).
    pub fn read(key: &str) -> Option<String> {
        std::fs::read_to_string(key).ok()
    }

    /// Writes a saved project named `stem`. Returns where it went, for the hint line.
    pub fn write(stem: &str, json: &str) -> Result<String, String> {
        let dir = projects_dir();
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join(format!("{stem}{PROJECT_EXT}"));
        std::fs::write(&file, json).map_err(|e| e.to_string())?;
        Ok(file.display().to_string())
    }

    /// The autosave and its time, if there is one.
    pub fn autosave_read() -> Option<(u64, String)> {
        autosave_in(&projects_dirs())
    }

    /// The newest autosave in `dirs`.
    pub(super) fn autosave_in(dirs: &[PathBuf]) -> Option<(u64, String)> {
        let found = dirs.iter().rev().filter_map(|dir| {
            let path = dir.join(AUTOSAVE_FILE);
            Some((modified_ms(&path)?, std::fs::read_to_string(&path).ok()?))
        });
        found.max_by_key(|(ms, _)| *ms)
    }

    /// Replaces the autosave. The text goes to a temporary file first, so a crash mid-write
    /// leaves the previous autosave in place.
    pub fn autosave_write(json: &str) -> Result<(), String> {
        let dir = projects_dir();
        let _ = std::fs::create_dir_all(&dir);
        let tmp = dir.join(format!("{AUTOSAVE_FILE}.tmp"));
        std::fs::write(&tmp, json).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, dir.join(AUTOSAVE_FILE)).map_err(|e| e.to_string())
    }

    /// Removes the autosave (the user chose Discard), the old folder's too, or it would be offered next.
    pub fn autosave_discard() {
        for dir in projects_dirs() {
            let _ = std::fs::remove_file(dir.join(AUTOSAVE_FILE));
        }
    }

    /// The app preferences text, if any were saved. Not a project: the name does not end in
    /// `.groovecraft.json`, so it is never listed.
    pub fn prefs_read() -> Option<String> {
        projects_dirs().iter().find_map(|dir| std::fs::read_to_string(dir.join(PREFS_FILE)).ok())
    }

    /// Replaces the app preferences, through a temporary file like the autosave.
    pub fn prefs_write(json: &str) -> Result<(), String> {
        let dir = projects_dir();
        let _ = std::fs::create_dir_all(&dir);
        let tmp = dir.join(format!("{PREFS_FILE}.tmp"));
        std::fs::write(&tmp, json).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, dir.join(PREFS_FILE)).map_err(|e| e.to_string())
    }
}

#[cfg(target_arch = "wasm32")]
mod backend {
    use super::Saved;
    use web_time::{SystemTime, UNIX_EPOCH};

    /// The project JSON, one key per saved project.
    const PROJECT_PREFIX: &str = "groovecraft:project:";
    /// The save time of each project, in its own small key so listing never parses project JSON.
    const STAMP_PREFIX: &str = "groovecraft:saved-at:";
    const AUTOSAVE_KEY: &str = "groovecraft:autosave";
    const AUTOSAVE_AT_KEY: &str = "groovecraft:autosave-at";
    const PREFS_KEY: &str = "groovecraft:settings";
    /// The same keys from before 0.3.0, when the app was called BeatCraft. The browser keeps storage
    /// per site, not per page, so the old build's projects are still here; they are read, not moved.
    const OLD_PROJECT_PREFIX: &str = "beatcraft:project:";
    const OLD_STAMP_PREFIX: &str = "beatcraft:saved-at:";
    const OLD_AUTOSAVE_KEY: &str = "beatcraft:autosave";
    const OLD_AUTOSAVE_AT_KEY: &str = "beatcraft:autosave-at";
    const OLD_PREFS_KEY: &str = "beatcraft:settings";

    fn storage() -> Option<web_sys::Storage> {
        web_sys::window()?.local_storage().ok().flatten()
    }

    fn get(key: &str) -> Option<String> {
        storage()?.get_item(key).ok().flatten()
    }

    fn stamp_of(key: &str) -> Option<u64> {
        get(key)?.parse().ok()
    }

    fn now_ms() -> u64 {
        SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
    }

    /// Stores `json` and its time under `key` and `stamp_key`. The stamp is written last, so a
    /// failed write never shows as newer than the save it replaced.
    fn put(key: &str, stamp_key: &str, json: &str) -> Result<(), String> {
        let s = storage().ok_or("browser storage is not available")?;
        s.set_item(key, json).map_err(|_| "browser storage is full".to_string())?;
        s.set_item(stamp_key, &now_ms().to_string()).map_err(|_| "browser storage is full".to_string())
    }

    /// The saved projects, sorted by name.
    pub fn list() -> Vec<Saved> {
        let Some(s) = storage() else { return Vec::new() };
        let keys: Vec<String> = (0..s.length().unwrap_or(0)).filter_map(|i| s.key(i).ok().flatten()).collect();
        let mut v: Vec<Saved> = Vec::new();
        for (prefix, stamp) in [(PROJECT_PREFIX, STAMP_PREFIX), (OLD_PROJECT_PREFIX, OLD_STAMP_PREFIX)] {
            for key in &keys {
                let Some(name) = key.strip_prefix(prefix) else { continue };
                let saved_ms = stamp_of(&format!("{stamp}{name}")).unwrap_or(0);
                super::keep_newest(&mut v, Saved { name: name.to_string(), key: key.clone(), saved_ms });
            }
        }
        v.sort_by(|a, b| a.name.cmp(&b.name));
        v
    }

    /// The project JSON stored under `key` (a key from `list`).
    pub fn read(key: &str) -> Option<String> {
        get(key)
    }

    /// Saves a project named `stem` in this browser. Returns a description for the hint line.
    pub fn write(stem: &str, json: &str) -> Result<String, String> {
        put(&format!("{PROJECT_PREFIX}{stem}"), &format!("{STAMP_PREFIX}{stem}"), json)?;
        Ok(format!("browser storage as {stem}"))
    }

    /// The autosave and its time, if there is one.
    pub fn autosave_read() -> Option<(u64, String)> {
        let stored = [(OLD_AUTOSAVE_AT_KEY, OLD_AUTOSAVE_KEY), (AUTOSAVE_AT_KEY, AUTOSAVE_KEY)];
        stored.iter().filter_map(|(at, text)| Some((stamp_of(at)?, get(text)?))).max_by_key(|(ms, _)| *ms)
    }

    pub fn autosave_write(json: &str) -> Result<(), String> {
        put(AUTOSAVE_KEY, AUTOSAVE_AT_KEY, json)
    }

    pub fn prefs_read() -> Option<String> {
        get(PREFS_KEY).or_else(|| get(OLD_PREFS_KEY))
    }

    pub fn prefs_write(json: &str) -> Result<(), String> {
        storage().ok_or("browser storage is not available")?.set_item(PREFS_KEY, json).map_err(|_| "browser storage is full".to_string())
    }

    pub fn autosave_discard() {
        if let Some(s) = storage() {
            for key in [AUTOSAVE_KEY, AUTOSAVE_AT_KEY, OLD_AUTOSAVE_KEY, OLD_AUTOSAVE_AT_KEY] {
                let _ = s.remove_item(key);
            }
        }
    }
}

pub use backend::*;

#[cfg(test)]
mod tests {
    use super::backend::{autosave_in, list_in};
    use std::path::{Path, PathBuf};
    use std::time::{Duration, SystemTime};

    /// A temporary folder with `files`, each as (name, age in minutes); a file's text is its own name.
    fn folder(name: &str, files: &[(&str, u64)]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("groovecraft-store-tests-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (f, age) in files {
            std::fs::write(dir.join(f), f).unwrap();
            let file = std::fs::File::options().write(true).open(dir.join(f)).unwrap();
            file.set_modified(SystemTime::now() - Duration::from_secs(age * 60)).unwrap();
        }
        dir
    }

    /// Projects from when the app was called BeatCraft stay listed. A name that exists more than once
    /// shows its newest copy, whichever version of the app wrote it.
    #[test]
    fn old_projects_are_listed_and_the_newest_copy_of_a_name_wins() {
        let new = folder(
            "new",
            &[
                ("fresh.groovecraft.json", 5),
                ("resaved.groovecraft.json", 5),
                ("went-back.groovecraft.json", 9),
                ("both.beatcraft.json", 9),
                ("both.groovecraft.json", 5),
                ("settings.json", 1),
            ],
        );
        let old = folder("old", &[("resaved.beatcraft.json", 9), ("went-back.beatcraft.json", 5), ("only-old.beatcraft.json", 9), ("autosave.recovery.json", 1)]);
        let list = list_in(&[new.clone(), old.clone()]);
        let shown: Vec<_> = list.iter().map(|s| (s.name.as_str(), Path::new(&s.key).file_name().unwrap().to_str().unwrap())).collect();
        let expected = [
            ("both", "both.groovecraft.json"),
            ("fresh", "fresh.groovecraft.json"),
            ("only-old", "only-old.beatcraft.json"),
            ("resaved", "resaved.groovecraft.json"),
            ("went-back", "went-back.beatcraft.json"),
        ];
        assert_eq!(shown, expected);
        let _ = std::fs::remove_dir_all(new);
        let _ = std::fs::remove_dir_all(old);
    }

    #[test]
    fn the_newest_autosave_is_offered() {
        let older = folder("autosave-older", &[("autosave.recovery.json", 9)]);
        let newer = folder("autosave-newer", &[("autosave.recovery.json", 5)]);
        let missing = std::env::temp_dir().join("groovecraft-no-such-folder");
        let newest = autosave_in(std::slice::from_ref(&newer)).unwrap();
        assert_eq!(autosave_in(&[older.clone(), newer.clone()]), Some(newest.clone()));
        assert_eq!(autosave_in(&[newer.clone(), older.clone()]), Some(newest.clone()));
        assert_eq!(autosave_in(&[missing.clone(), newer.clone()]), Some(newest));
        assert_eq!(autosave_in(std::slice::from_ref(&missing)), None);
        assert!(list_in(&[missing]).is_empty());
        let _ = std::fs::remove_dir_all(older);
        let _ = std::fs::remove_dir_all(newer);
    }
}
