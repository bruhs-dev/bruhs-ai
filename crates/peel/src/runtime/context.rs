use super::{
    Context, FilePrompt, FileSelection, Key, Placement, Rect, Request, Slot, FOLDER_PICKER,
};
use std::sync::Arc;

impl<A> Context<A> {
    /// The last control reported by the host. A queued focus request does
    /// not change this key until the host moves focus.
    pub fn focused(&self) -> Option<Key> {
        self.focused
    }

    /// Bounds of the button that started this update, in window points.
    /// Scrolling hosts own the offset inside scroll areas, so those
    /// buttons have no window anchor until the host reports it with
    /// `Session::set_scroll_offset`.
    pub fn button_anchor(&self) -> Option<Rect> {
        self.button_anchor
    }

    /// Visible row that opened a native context menu, in window points.
    /// Only set while delivering the menu action on hosts with row geometry.
    pub fn menu_anchor(&self) -> Option<Rect> {
        self.menu_anchor
    }

    /// Ask the host to open the context menu of row `id` in list `key` once
    /// this update is drawn, as its menu button would. Hosts without row
    /// menus, and rows without commands, ignore the request.
    pub fn open_row_menu(&mut self, key: Key, id: u64) {
        self.row_menu = Some((key, id));
    }

    /// Request a native chooser on macOS, Linux or Windows. The result
    /// belongs to this session even if the user switches views meanwhile.
    #[must_use]
    pub fn pick_files(
        &mut self,
        title: &'static str,
        respond: impl FnOnce(FileSelection) -> A + Send + 'static,
    ) -> bool {
        if self.owners.contains_key(&Slot::FilePrompt) {
            return false;
        }
        let owner = self.owners.entry(Slot::FilePrompt).or_default();
        self.file_prompt = Some(FilePrompt {
            suggested_name: None,
            title,
            folder: false,
            owner: Arc::downgrade(owner),
            respond: Box::new(respond),
        });
        true
    }
    /// Request a destination on hosts supporting save dialogs. Returns false
    /// on unsupported hosts or when another dialog owns the window.
    #[must_use]
    pub fn save_file(
        &mut self,
        name: impl Into<String>,
        respond: impl FnOnce(FileSelection) -> A + Send + 'static,
    ) -> bool {
        if !cfg!(any(
            target_os = "macos",
            target_os = "windows",
            target_os = "linux"
        )) || !self.pick_files("Save", respond)
        {
            return false;
        }
        if let Some(prompt) = &mut self.file_prompt {
            prompt.suggested_name = Some(name.into());
        }
        true
    }

    /// Request one folder from a native chooser. Returns false on hosts
    /// without one or when another dialog owns the window.
    #[must_use]
    pub fn pick_folder(
        &mut self,
        title: &'static str,
        respond: impl FnOnce(FileSelection) -> A + Send + 'static,
    ) -> bool {
        if !FOLDER_PICKER || !self.pick_files(title, respond) {
            return false;
        }
        if let Some(prompt) = &mut self.file_prompt {
            prompt.folder = true;
        }
        true
    }

    /// Deliver after the current action returns, before committing the next view.
    pub fn emit(&mut self, action: A) {
        self.actions.push_back(action);
    }

    /// Request the first enabled control still mounted after this action.
    /// Useful when dismissing a dialog over a responsive workspace.
    pub fn focus_first_available(&mut self, candidates: Vec<Key>) {
        self.focus_candidates = candidates;
        self.focus = None;
        self.placement = None;
    }

    pub fn focus(&mut self, key: Key) {
        self.focus_candidates.clear();
        self.focus = Some(key);
        self.placement = None;
    }

    /// Focus a desktop editor and place the caret at a UTF-8 byte boundary
    /// in the next committed value. Invalid offsets leave selection alone.
    pub fn focus_at(&mut self, key: Key, byte: usize) {
        self.focus_selection(key, byte..byte);
    }

    /// Restore a UTF-8 range in the next committed editor value.
    pub fn focus_selection(&mut self, key: Key, selection: std::ops::Range<usize>) {
        self.focus(key);
        self.placement = Some(Placement::Select(selection));
    }

    /// Restore selection after a user edit made outside the editor. Commit the
    /// resulting text in the model too. A retained host can then apply just
    /// the replacement through its native undo system.
    pub fn focus_after_edit(&mut self, key: Key, edit: crate::edit::TextEdit) {
        self.focus(key);
        self.placement = Some(Placement::Edit(Box::new(edit)));
    }

    /// Read plain text on explicit paste. Headless hosts provide no clipboard by default.
    pub fn paste_text(&self) -> Option<String> {
        self.read_clipboard.as_ref()?()
    }

    /// Read files or an image on explicit paste, before falling back to
    /// [`Self::paste_text`]. Files come first, and an image only when the
    /// clipboard holds no text; see [`crate::Transfer`]. Hosts without a
    /// rich clipboard reader return an empty transfer.
    pub fn paste_transfer(&self) -> crate::Transfer {
        self.read_transfer
            .as_ref()
            .map(|read| read())
            .unwrap_or_default()
    }

    /// Copy plain text during an explicit user action. Returns false when
    /// the host has no clipboard or cannot acquire it.
    #[must_use]
    pub fn copy_text(&self, value: &str) -> bool {
        !value.contains('\0') && self.clipboard.as_ref().is_some_and(|write| write(value))
    }

    /// Restore a row by stable key when the next view mounts the list.
    pub fn select(&mut self, list: Key, id: u64) {
        self.selections.insert(list, (id, false));
    }

    /// Keep the selected row of `list`, by stable key and in place, when
    /// the next view replaces its rows for reasons unrelated to selection.
    pub fn keep_selection(&mut self, list: Key) {
        self.kept.push(list);
    }

    /// Select without revealing the row while it keeps its position.
    /// Remounting, moving the row or using arrow keys still reveals it.
    pub fn select_in_place(&mut self, list: Key, id: u64) {
        self.selections.insert(list, (id, true));
    }

    /// Only the latest result in this slot can update the model. Running jobs
    /// may finish, so reserve this for read-only work.
    pub fn latest(&mut self, key: Key, work: impl FnOnce() -> A + Send + 'static) {
        self.cancel(key);
        self.queue(Slot::Read(key), None, None, work);
    }

    /// Deliver a single action after a delay. Scheduling a new read or
    /// timer with the same key, or calling cancel, invalidates the old one.
    pub fn after(&mut self, key: Key, delay: std::time::Duration, action: A)
    where
        A: Send + 'static,
    {
        self.timer(key, delay, None, action);
    }

    /// Skip the delayed action if a control has focus when the timer fires.
    /// Use this for automatic navigation that must yield to native editing,
    /// even before the first keystroke or during uncommitted composition.
    pub fn after_unless_focused(
        &mut self,
        key: Key,
        delay: std::time::Duration,
        control: Key,
        action: A,
    ) where
        A: Send + 'static,
    {
        self.timer(key, delay, Some(control), action);
    }

    fn timer(
        &mut self,
        key: Key,
        delay: std::time::Duration,
        unless_focused: Option<Key>,
        action: A,
    ) where
        A: Send + 'static,
    {
        self.cancel(key);
        let delay = delay.min(std::time::Duration::from_secs(u32::MAX.into()));
        self.queue(Slot::Read(key), Some(delay), unless_focused, move || action);
    }

    /// Accept one explicit submission at a time per key. Unlike a replaceable
    /// read, this slot remains occupied through delivery of the completion.
    /// No automatic retry or rollback is implied if the window closes.
    #[must_use]
    pub fn submit(&mut self, key: Key, work: impl FnOnce() -> A + Send + 'static) -> bool {
        self.submit_with(key, || work)
    }

    /// Build a worker only when the submission slot is free. The factory runs
    /// immediately on the UI thread and may borrow the model. Only the returned
    /// job crosses threads. A busy slot drops the factory without calling it.
    /// As with [Self::submit], delivery frees the slot. No retry is scheduled.
    #[must_use]
    pub fn submit_with<W>(&mut self, key: Key, prepare: impl FnOnce() -> W) -> bool
    where
        W: FnOnce() -> A + Send + 'static,
    {
        let slot = Slot::Submission(key);
        if self.owners.contains_key(&slot) {
            return false;
        }
        self.queue(slot, None, None, prepare());
        true
    }

    fn queue(
        &mut self,
        key: Slot,
        delay: Option<std::time::Duration>,
        unless_focused: Option<Key>,
        work: impl FnOnce() -> A + Send + 'static,
    ) {
        let token = self.owners.entry(key).or_default();
        self.work.push(Request {
            key,
            delay,
            unless_focused,
            owner: Arc::downgrade(token),
            work: Box::new(work),
        });
    }

    /// Discard only replaceable reads. An accepted submission is independent.
    pub fn cancel(&mut self, key: Key) {
        self.local.remove(&(key, None));
        let key = Slot::Read(key);
        self.owners.remove(&key);
        self.work.retain(|request| request.key != key);
    }
}
