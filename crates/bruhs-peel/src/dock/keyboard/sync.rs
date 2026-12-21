use super::*;

impl Sidebar {
    pub(crate) fn watch_keymap(&mut self, cx: &mut Context<Action>) {
        if self.dock.keymap.is_some() {
            cx.after(FILE_POLL, POLL_INTERVAL, change(Edit::Poll));
        }
    }

    pub(super) fn sync_keymap(&mut self, cx: &mut Context<Action>) {
        let Some(file) = self.dock.keymap.clone() else {
            return;
        };
        let sync = &mut self.dock.keymap_sync;
        if sync.busy {
            sync.again = true;
            return;
        }
        let job = if std::mem::take(&mut sync.load) {
            sync.again |= sync.open;
            KeymapJob::Load
        } else if sync.conflict {
            if !std::mem::take(&mut sync.open) {
                return;
            }
            KeymapJob::Show
        } else if std::mem::take(&mut sync.open) {
            KeymapJob::Open
        } else if sync.dirty {
            KeymapJob::Save
        } else {
            KeymapJob::Reload
        };
        let edits = sync.edits;
        let rules = self.keybindings.rules.clone();
        sync.busy = cx.submit(FILE_SYNC, move || {
            let result = match job {
                KeymapJob::Open => file.open(&rules),
                KeymapJob::Show => file.show().map(|()| KeymapDisk::Current),
                KeymapJob::Save => file.save(&rules),
                KeymapJob::Reload => file.reload(),
                KeymapJob::Load => file.load(),
            };
            change(Edit::Synced {
                job,
                edits,
                local: rules,
                result,
            })
        });
        if !sync.busy {
            match job {
                KeymapJob::Open | KeymapJob::Show => sync.open = true,
                KeymapJob::Load => sync.load = true,
                KeymapJob::Save | KeymapJob::Reload => {}
            }
            sync.again = true;
        }
    }

    pub(super) fn keymap_synced(
        &mut self,
        job: KeymapJob,
        edits: u64,
        local: &[Keybinding],
        result: Result<KeymapDisk, String>,
        cx: &mut Context<Action>,
    ) {
        let sync = &mut self.dock.keymap_sync;
        sync.busy = false;
        let current = sync.edits == edits;
        let wrote = matches!(job, KeymapJob::Open | KeymapJob::Save);
        match result {
            Err(error) => sync.error = Some(error),
            Ok(KeymapDisk::Current) => {
                sync.error = None;
                sync.dirty &= !(wrote && current);
            }
            Ok(KeymapDisk::Conflict) => sync.conflict = true,
            Ok(KeymapDisk::Changed(rules)) if rules == *self.keybindings.rules => {
                sync.error = None;
                sync.dirty &= !current;
            }
            Ok(KeymapDisk::Changed(rules)) if current && !sync.dirty => {
                sync.error = None;
                sync.dirty = false;
                let removed = (0..self.keybindings.rules.len()).rev();
                self.keybindings = Shortcuts::custom(rules);
                if let Some(page) = &mut self.dock.keyboard {
                    page.reloaded(&self.keybindings);
                }
                self.shortcuts_saved(removed, false, cx);
            }
            Ok(KeymapDisk::Changed(rules)) => {
                sync.error = None;
                sync.conflict |= rules != local;
            }
        }
        if std::mem::take(&mut self.dock.keymap_sync.again) {
            self.sync_keymap(cx);
        }
    }
}
