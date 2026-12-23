use super::{App, Control, Key, Session, Shortcut, ShortcutKey};
use std::{
    ops::Range,
    time::{Duration, Instant},
};

/// Focused control at the time of the key press. An input-capable document
/// such as a terminal accepts text. A selectable read-only document does not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShortcutFocus {
    pub key: Key,
    pub accepts_text: bool,
}

impl<A> From<&super::Node<A>> for ShortcutFocus {
    fn from(node: &super::Node<A>) -> Self {
        Self {
            key: node.key,
            accepts_text: node.control.accepts_text(),
        }
    }
}

/// Most shortcuts are instantaneous. A held command owns its release even if
/// pressing it opens a dialog. Capture the logical request ID in the callback.
pub enum ShortcutPress<A> {
    Action(A),
    Hold {
        action: A,
        release: Box<dyn FnOnce(Duration) -> Option<A>>,
    },
}

/// Release by physical key, independent of layout and current modifiers.
#[derive(Clone, Copy)]
pub enum ShortcutRelease {
    Key(u16),
    Primary,
    Shift,
    Alt,
    Deactivated,
}

pub(super) struct Pressed<A> {
    code: u16,
    chord: Shortcut,
    started: Instant,
    release: Box<dyn FnOnce(Duration) -> Option<A>>,
}

impl<M: App> Session<M> {
    pub(super) fn editor_range(
        &self,
        key: Key,
        read: impl FnOnce(Key) -> Option<(String, Range<usize>)>,
    ) -> Option<Range<usize>> {
        let Control::Editor { value, .. } = &self.node(key)?.control else {
            return None;
        };
        let (source, range) = read(key)?;
        (source == *value && value.get(range.clone()).is_some()).then_some(range)
    }

    fn resolve_shortcut(
        &self,
        shortcut: Shortcut,
        key: Option<Key>,
        selection: &dyn Fn(Key) -> Option<Range<usize>>,
    ) -> Option<ShortcutPress<M::Action>> {
        let focus = key.and_then(|key| self.node(key)).map(ShortcutFocus::from);
        if let Some(Control::Field {
            enabled: true,
            field_keys,
            ..
        }) = key.and_then(|key| self.node(key)).map(|node| &node.control)
        {
            if let Some((_, action)) = field_keys.iter().find(|(bound, _)| *bound == shortcut) {
                return Some(ShortcutPress::Action(action.clone()));
            }
        }
        let vertical = matches!(shortcut.key, ShortcutKey::Up | ShortcutKey::Down);
        if !shortcut.primary
            && !matches!(shortcut.key, ShortcutKey::Function(_))
            && (!shortcut.alt || !vertical && key.is_some() && focus.is_none_or(|f| f.accepts_text))
        {
            return None;
        }
        let press = self.model.shortcut_press(shortcut, focus, selection);
        if self.dialog.is_some()
            && matches!(&press, Some(ShortcutPress::Action(action)) if self.model.page_only(action))
        {
            return None;
        }
        press.or_else(|| {
            let (_, dismiss) = self.dialog.as_ref()?;
            self.model
                .dismiss_shortcut(shortcut, focus)
                .then(|| ShortcutPress::Action(dismiss.clone()))
        })
    }

    #[cfg(all(feature = "native", target_os = "macos"))]
    pub(crate) fn control_return(&mut self, focus: Option<Key>, repeat: bool) -> bool {
        if self.dialog.is_some() {
            return false;
        }
        let Some(action) = focus
            .and_then(|key| self.node(key))
            .and_then(|node| self.model.control_return(node.key))
        else {
            return false;
        };
        if !repeat && self.pressed.is_none() {
            self.dispatch(action);
        }
        true
    }

    /// Simulate a tap, with the caret at the end for headless editors.
    pub fn shortcut(&mut self, shortcut: Shortcut, focus: Option<Key>) -> bool {
        let selection = |key| {
            let Control::Editor { value, .. } = &self.node(key)?.control else {
                return None;
            };
            Some(value.len()..value.len())
        };
        match self.resolve_shortcut(shortcut, focus, &selection) {
            Some(ShortcutPress::Action(action)) => self.dispatch(action),
            Some(ShortcutPress::Hold { action, release }) if self.pressed.is_none() => {
                self.dispatch(action);
                if let Some(action) = release(Duration::ZERO) {
                    self.dispatch(action);
                }
            }
            _ => return false,
        }
        true
    }

    /// Pass the physical key code through unchanged on key up. Ordinary
    /// navigation keeps its native repeat behavior. Held commands fire once.
    pub fn press_shortcut(
        &mut self,
        chord: Shortcut,
        focus: Option<Key>,
        code: u16,
        repeat: bool,
        read: impl Fn(Key) -> Option<(String, Range<usize>)>,
    ) -> bool {
        if self
            .pressed
            .as_ref()
            .is_some_and(|press| press.code == code)
        {
            return true;
        }
        let selection = |key| self.editor_range(key, &read);
        match self.resolve_shortcut(chord, focus, &selection) {
            Some(ShortcutPress::Action(action)) => self.dispatch(action),
            Some(ShortcutPress::Hold { action, release }) => {
                if !repeat && self.pressed.is_none() {
                    self.pressed = Some(Pressed {
                        code,
                        chord,
                        started: Instant::now(),
                        release,
                    });
                    self.dispatch(action);
                }
            }
            None => return false,
        }
        true
    }

    /// The Edit menu and context menu Paste command, routed as the primary+V
    /// chord the model already handles. Returns false to let the host paste.
    pub fn paste_command(
        &mut self,
        focus: Option<Key>,
        read: impl Fn(Key) -> Option<(String, Range<usize>)>,
    ) -> bool {
        let chord = Shortcut::character('v', false, false);
        let selection = |key| self.editor_range(key, &read);
        match self.resolve_shortcut(chord, focus, &selection) {
            Some(ShortcutPress::Action(action)) => self.dispatch(action),
            Some(ShortcutPress::Hold { action, release }) if self.pressed.is_none() => {
                self.dispatch(action);
                if let Some(action) = release(Duration::ZERO) {
                    self.dispatch(action);
                }
            }
            _ => return false,
        }
        true
    }

    /// A release never consumes native input. Return whether the host must sync.
    pub fn release_shortcut(&mut self, event: ShortcutRelease) -> bool {
        let Some(held) = &self.pressed else {
            return false;
        };
        let matches = match event {
            ShortcutRelease::Key(code) => code == held.code,
            ShortcutRelease::Primary => held.chord.primary,
            ShortcutRelease::Deactivated => true,
            ShortcutRelease::Shift => held.chord.shift,
            ShortcutRelease::Alt => held.chord.alt,
        };
        if !matches {
            return false;
        }
        let held = self.pressed.take().expect("matching press");
        let Some(action) = (held.release)(held.started.elapsed()) else {
            return false;
        };
        self.dispatch(action);
        true
    }
}

impl Shortcut {
    /// Construct a primary shortcut, normalizing shifted letters and brackets.
    pub fn character(ch: char, shift: bool, alt: bool) -> Self {
        let key = match ch {
            '{' if shift => '[',
            '}' if shift => ']',
            _ => ch.to_ascii_lowercase(),
        };
        Self {
            primary: true,
            key: ShortcutKey::Character(key),
            shift,
            alt,
        }
    }
}
