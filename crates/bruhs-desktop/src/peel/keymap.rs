use bruhs_core::keybinding_file::{sync, ResultState};
use bruhs_models::logic::keybindings::Keybinding;
use bruhs_peel::chat::{self, KeymapChange};
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
    time::SystemTime,
};

type Opener = Box<dyn Fn(&Path) -> bool + Send + Sync>;

pub(super) struct File {
    path: PathBuf,
    known: Mutex<Option<[u8; 32]>>,
    open: Opener,
}

impl File {
    pub(super) fn load_with_rules(path: PathBuf, open: Opener) -> (Self, Option<Vec<Keybinding>>) {
        let (known, rules) = match sync(&path, None, None, false) {
            Ok(ResultState::Data(file)) => (Some(file.revision), Some(file.rules)),
            _ => (None, None),
        };
        let file = Self {
            path,
            known: Mutex::new(known),
            open,
        };
        (file, rules)
    }

    fn known(&self) -> Result<std::sync::MutexGuard<'_, Option<[u8; 32]>>, String> {
        self.known
            .lock()
            .map_err(|_| "Keybindings are unavailable. Restart Bruhs.".to_owned())
    }
}

const CHANGED: &str = "Keybindings changed on disk. Open the file to load it.";

impl File {
    fn change(&self, known: &mut Option<[u8; 32]>) -> Result<Option<KeymapChange>, String> {
        match sync(&self.path, *known, None, false).map_err(|e| e.to_string())? {
            ResultState::Data(file) => {
                *known = Some(file.revision);
                let modified = std::fs::metadata(&self.path)
                    .and_then(|meta| meta.modified())
                    .unwrap_or_else(|_| SystemTime::now());
                Ok(Some(KeymapChange {
                    rules: file.rules,
                    modified,
                }))
            }
            ResultState::NoFile => {
                *known = None;
                Ok(None)
            }
            ResultState::Unchanged | ResultState::Conflict => Ok(None),
        }
    }
}

impl chat::KeymapFile for File {
    fn open(&self, rules: &[Keybinding]) -> Result<Option<KeymapChange>, String> {
        let mut known = self.known()?;
        let disk = match sync(&self.path, None, None, false) {
            Ok(disk) => disk,
            Err(error) => {
                drop(known);
                if self.path.is_file() {
                    (self.open)(&self.path);
                }
                return Err(error.to_string());
            }
        };
        let adopted = match disk {
            ResultState::Data(file) if Some(file.revision) != *known => {
                *known = Some(file.revision);
                let modified = std::fs::metadata(&self.path)
                    .and_then(|meta| meta.modified())
                    .unwrap_or_else(|_| SystemTime::now());
                (file.rules != rules).then_some(KeymapChange {
                    rules: file.rules,
                    modified,
                })
            }
            ResultState::Data(file) if file.rules == rules => None,
            disk => {
                let base = if matches!(disk, ResultState::NoFile) {
                    None
                } else {
                    *known
                };
                match sync(&self.path, base, Some(rules.to_vec()), base.is_none())
                    .map_err(|e| e.to_string())?
                {
                    ResultState::Data(written) => *known = Some(written.revision),
                    ResultState::Conflict => return Err(CHANGED.into()),
                    ResultState::NoFile | ResultState::Unchanged => {}
                }
                None
            }
        };
        drop(known);
        if !(self.open)(&self.path) {
            return Err("Couldn’t open keybindings.json.".into());
        }
        Ok(adopted)
    }

    fn save(&self, rules: &[Keybinding]) -> Result<Option<KeymapChange>, String> {
        let mut known = self.known()?;
        let Some(revision) = *known else {
            return self.change(&mut known);
        };
        let outcome = match sync(&self.path, Some(revision), Some(rules.to_vec()), false)
            .map_err(|e| e.to_string())?
        {
            ResultState::Data(written) => {
                *known = Some(written.revision);
                Ok(None)
            }
            ResultState::Conflict => self.change(&mut known),
            ResultState::NoFile | ResultState::Unchanged => Ok(None),
        };
        drop(known);
        outcome
    }

    fn reload(&self) -> Result<Option<KeymapChange>, String> {
        self.change(&mut *self.known()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bruhs_models::logic::keybindings::default_keybindings;
    use bruhs_peel::chat::KeymapFile;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    fn pinned(key: &str) -> Vec<Keybinding> {
        default_keybindings()
            .into_iter()
            .map(|rule| {
                if rule.command == "thread.pin" {
                    Keybinding {
                        key: key.into(),
                        ..rule
                    }
                } else {
                    rule
                }
            })
            .collect()
    }

    fn write(path: &Path, rules: &[Keybinding]) {
        std::fs::write(path, serde_json::to_vec(rules).unwrap()).unwrap();
    }

    fn file(path: PathBuf) -> (File, Option<Vec<Keybinding>>, Arc<AtomicUsize>) {
        let opened = Arc::new(AtomicUsize::new(0));
        let count = opened.clone();
        let (file, rules) = File::load_with_rules(
            path,
            Box::new(move |_| {
                count.fetch_add(1, Ordering::SeqCst);
                true
            }),
        );
        (file, rules, opened)
    }

    #[test]
    fn opening_creates_the_file_from_the_app_and_later_edits_follow() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let path = dir.path().join("keybindings.json");
        let (keymap, loaded, opened) = file(path.clone());
        assert!(loaded.is_none());
        keymap.save(&pinned("mod+r")).unwrap();
        assert!(!path.exists(), "an unused file is not created by an edit");
        assert_eq!(keymap.open(&pinned("mod+r")).unwrap(), None);
        assert_eq!(opened.load(Ordering::SeqCst), 1);
        keymap.save(&pinned("mod+u")).unwrap();
        let (_, reloaded, _) = file(path);
        assert_eq!(reloaded, Some(pinned("mod+u")));
    }

    fn stamp(path: &Path, rules: &[Keybinding], at: SystemTime) {
        write(path, rules);
        std::fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(at)
            .unwrap();
    }

    fn read(path: &Path) -> Vec<Keybinding> {
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
    }

    #[test]
    fn opening_loads_outside_edits_and_an_edit_never_overwrites_them_unread() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let path = dir.path().join("keybindings.json");
        write(&path, &pinned("mod+r"));
        let (keymap, loaded, _) = file(path.clone());
        assert_eq!(loaded, Some(pinned("mod+r")));
        write(&path, &pinned("mod+t"));
        let change = keymap.save(&pinned("mod+u")).unwrap().unwrap();
        assert_eq!(change.rules, pinned("mod+t"));
        assert_eq!(read(&path), pinned("mod+t"), "an unread edit stays");
        write(&path, &pinned("mod+v"));
        let opened = keymap.open(&pinned("mod+u")).unwrap().unwrap();
        assert_eq!(opened.rules, pinned("mod+v"));
        keymap.save(&pinned("mod+y")).unwrap();
        assert_eq!(keymap.open(&pinned("mod+y")).unwrap(), None);
        let (_, reloaded, _) = file(path);
        assert_eq!(reloaded, Some(pinned("mod+y")));
    }

    #[test]
    fn reloading_reports_each_outside_write_once_with_its_time() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let path = dir.path().join("keybindings.json");
        let (keymap, _, opened) = file(path.clone());
        assert_eq!(keymap.reload().unwrap(), None, "no file yet");
        let at = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_800_000_000);
        stamp(&path, &pinned("mod+r"), at);
        assert_eq!(
            keymap.reload().unwrap(),
            Some(KeymapChange {
                rules: pinned("mod+r"),
                modified: at,
            }),
            "a file created outside the app is read"
        );
        assert_eq!(keymap.reload().unwrap(), None);
        keymap.save(&pinned("mod+u")).unwrap();
        assert_eq!(keymap.reload().unwrap(), None, "the app's own write");
        assert_eq!(read(&path), pinned("mod+u"));
        std::fs::write(&path, b"[{").unwrap();
        assert!(keymap.reload().is_err());
        std::fs::remove_file(&path).unwrap();
        assert_eq!(keymap.reload().unwrap(), None);
        assert_eq!(opened.load(Ordering::SeqCst), 0, "polling never opens");
    }

    #[test]
    fn a_malformed_file_still_opens_and_reports_where_it_broke() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let path = dir.path().join("keybindings.json");
        std::fs::write(&path, b"[{").unwrap();
        let (keymap, _, opened) = file(path);
        assert!(keymap.open(&pinned("mod+r")).is_err());
        assert_eq!(opened.load(Ordering::SeqCst), 1);
    }
}
