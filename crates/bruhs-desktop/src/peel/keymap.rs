use bruhs_core::keybinding_file::{sync, ResultState};
use bruhs_models::logic::keybindings::Keybinding;
use bruhs_peel::chat::{self, KeymapDisk};
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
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

    fn read(&self, known: &mut Option<[u8; 32]>) -> Result<KeymapDisk, String> {
        match sync(&self.path, *known, None, false).map_err(|e| e.to_string())? {
            ResultState::Data(file) => {
                *known = Some(file.revision);
                Ok(KeymapDisk::Changed(file.rules))
            }
            ResultState::NoFile => {
                *known = None;
                Ok(KeymapDisk::Current)
            }
            ResultState::Unchanged | ResultState::Conflict => Ok(KeymapDisk::Current),
        }
    }

    fn show_file(&self) -> Result<(), String> {
        if (self.open)(&self.path) {
            Ok(())
        } else {
            Err("Couldn’t open keybindings.json.".into())
        }
    }
}

impl chat::KeymapFile for File {
    fn open(&self, rules: &[Keybinding]) -> Result<KeymapDisk, String> {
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
        let found = match disk {
            ResultState::Data(file) if Some(file.revision) != *known => {
                *known = Some(file.revision);
                if file.rules == rules {
                    KeymapDisk::Current
                } else {
                    KeymapDisk::Changed(file.rules)
                }
            }
            ResultState::Data(file) if file.rules == rules => KeymapDisk::Current,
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
                    ResultState::Conflict => return Ok(KeymapDisk::Conflict),
                    ResultState::NoFile | ResultState::Unchanged => {}
                }
                KeymapDisk::Current
            }
        };
        drop(known);
        self.show_file()?;
        Ok(found)
    }

    fn show(&self) -> Result<(), String> {
        self.show_file()
    }

    fn save(&self, rules: &[Keybinding]) -> Result<KeymapDisk, String> {
        let mut known = self.known()?;
        let outcome = match *known {
            None if self.path.exists() => Ok(KeymapDisk::Conflict),
            None => Ok(KeymapDisk::Current),
            Some(revision) => match sync(&self.path, Some(revision), Some(rules.to_vec()), false) {
                Err(error) => Err(error.to_string()),
                Ok(ResultState::Data(written)) => {
                    *known = Some(written.revision);
                    Ok(KeymapDisk::Current)
                }
                Ok(ResultState::Conflict) => Ok(KeymapDisk::Conflict),
                Ok(ResultState::NoFile | ResultState::Unchanged) => Ok(KeymapDisk::Current),
            },
        };
        drop(known);
        outcome
    }

    fn reload(&self) -> Result<KeymapDisk, String> {
        self.read(&mut *self.known()?)
    }

    fn load(&self) -> Result<KeymapDisk, String> {
        let mut known = self.known()?;
        *known = None;
        let outcome = self.read(&mut known);
        drop(known);
        outcome
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bruhs_models::logic::keybindings::default_keybindings;
    use bruhs_peel::chat::KeymapFile;
    use std::{
        sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        },
        time::SystemTime,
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
        assert_eq!(keymap.save(&pinned("mod+r")).unwrap(), KeymapDisk::Current);
        assert!(!path.exists(), "an unused file is not created by an edit");
        assert_eq!(keymap.open(&pinned("mod+r")).unwrap(), KeymapDisk::Current);
        assert_eq!(opened.load(Ordering::SeqCst), 1);
        assert_eq!(keymap.save(&pinned("mod+u")).unwrap(), KeymapDisk::Current);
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
    fn an_edit_never_overwrites_an_unread_outside_edit_and_loading_reads_it() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let path = dir.path().join("keybindings.json");
        write(&path, &pinned("mod+r"));
        let (keymap, loaded, opened) = file(path.clone());
        assert_eq!(loaded, Some(pinned("mod+r")));
        write(&path, &pinned("mod+t"));
        assert_eq!(keymap.save(&pinned("mod+u")).unwrap(), KeymapDisk::Conflict);
        assert_eq!(read(&path), pinned("mod+t"), "an unread edit stays");
        assert_eq!(keymap.save(&pinned("mod+u")).unwrap(), KeymapDisk::Conflict);
        keymap.show().unwrap();
        assert_eq!(opened.load(Ordering::SeqCst), 1);
        assert_eq!(read(&path), pinned("mod+t"), "showing never writes");
        assert_eq!(keymap.load().unwrap(), KeymapDisk::Changed(pinned("mod+t")));
        assert_eq!(keymap.save(&pinned("mod+y")).unwrap(), KeymapDisk::Current);
        assert_eq!(read(&path), pinned("mod+y"));
        assert_eq!(
            keymap.load().unwrap(),
            KeymapDisk::Changed(pinned("mod+y")),
            "loading sets aside the last read"
        );
        write(&path, &pinned("mod+v"));
        assert_eq!(
            keymap.open(&pinned("mod+y")).unwrap(),
            KeymapDisk::Changed(pinned("mod+v"))
        );
        assert_eq!(
            read(&path),
            pinned("mod+v"),
            "opening reads an outside edit"
        );
        assert_eq!(keymap.open(&pinned("mod+v")).unwrap(), KeymapDisk::Current);
    }

    #[test]
    fn a_file_created_outside_the_app_is_never_overwritten_unread() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let path = dir.path().join("keybindings.json");
        let (keymap, _, _) = file(path.clone());
        write(&path, &pinned("mod+r"));
        assert_eq!(keymap.save(&pinned("mod+u")).unwrap(), KeymapDisk::Conflict);
        assert_eq!(read(&path), pinned("mod+r"));
    }

    #[test]
    fn reloading_reports_each_outside_write_once_whatever_its_time() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let path = dir.path().join("keybindings.json");
        let (keymap, _, opened) = file(path.clone());
        assert_eq!(keymap.reload().unwrap(), KeymapDisk::Current, "no file yet");
        let old = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_500_000_000);
        stamp(&path, &pinned("mod+r"), old);
        assert_eq!(
            keymap.reload().unwrap(),
            KeymapDisk::Changed(pinned("mod+r")),
            "a file created outside the app is read"
        );
        assert_eq!(keymap.reload().unwrap(), KeymapDisk::Current);
        assert_eq!(keymap.save(&pinned("mod+u")).unwrap(), KeymapDisk::Current);
        assert_eq!(
            keymap.reload().unwrap(),
            KeymapDisk::Current,
            "the app's own write"
        );
        assert_eq!(read(&path), pinned("mod+u"));
        stamp(&path, &pinned("mod+r"), old);
        assert_eq!(
            keymap.reload().unwrap(),
            KeymapDisk::Changed(pinned("mod+r")),
            "a restore older than the app's write is still read"
        );
        std::fs::write(&path, b"[{").unwrap();
        assert!(keymap.reload().is_err());
        std::fs::remove_file(&path).unwrap();
        assert_eq!(keymap.reload().unwrap(), KeymapDisk::Current);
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
