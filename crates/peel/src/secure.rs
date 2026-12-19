use crate::{Control, Key, View};

/// Text typed into a [`secure_input`]. Its buffer is overwritten when it is
/// dropped, and `Debug` never prints it.
///
/// A secure input never carries its value in the view. Each host masks it
/// natively, keeps it out of accessibility values and undo, and reports
/// every edit once as a `SecretText`. The app clears the native field by
/// advancing the input's clear count.
#[derive(Default, PartialEq, Eq)]
pub struct SecretText(String);

impl SecretText {
    /// Take ownership of typed text without copying it.
    pub fn new(text: String) -> Self {
        Self(text)
    }

    /// Borrow the value for one use. Do not keep a copy.
    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Move the value out for a consumer that wipes it itself.
    pub fn into_unprotected(mut self) -> String {
        std::mem::take(&mut self.0)
    }
}

impl Clone for SecretText {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl Drop for SecretText {
    fn drop(&mut self) {
        wipe(&mut self.0);
    }
}

impl std::fmt::Debug for SecretText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SecretText(..)")
    }
}

impl From<&str> for SecretText {
    fn from(text: &str) -> Self {
        Self(text.to_owned())
    }
}

pub(crate) fn wipe(text: &mut String) {
    zero(&mut std::mem::take(text).into_bytes());
}

fn zero(bytes: &mut Vec<u8>) {
    let capacity = bytes.capacity();
    bytes.resize(capacity, 0);
    for byte in bytes {
        // SAFETY: `byte` is a valid, aligned, exclusive reference into the
        // live buffer. The volatile write keeps the store from being elided.
        unsafe { std::ptr::write_volatile(byte, 0) };
    }
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
}

/// How a field reports edits to the app.
pub enum FieldChange<A> {
    /// The field mirrors the view's value and reports each edit as text.
    Text(fn(String) -> A),
    /// The host owns the value. `clear` advances to empty the native field.
    /// `shown` displays the typed text instead of the mask.
    Secret {
        clear: u64,
        change: fn(SecretText) -> A,
        shown: bool,
    },
}

impl<A> Control<A> {
    /// Whether a field masks its value and reports [`SecretText`].
    pub fn is_secure(&self) -> bool {
        matches!(
            self,
            Self::Field {
                change: FieldChange::Secret { .. },
                ..
            }
        )
    }

    /// The clear count of a secure field. A host empties its native field,
    /// and that field's undo history, whenever this changes.
    pub fn secure_clear(&self) -> Option<u64> {
        match self {
            Self::Field {
                change: FieldChange::Secret { clear, .. },
                ..
            } => Some(*clear),
            _ => None,
        }
    }

    /// Whether a secure field shows its typed text instead of the mask.
    pub fn secure_shown(&self) -> bool {
        matches!(
            self,
            Self::Field {
                change: FieldChange::Secret { shown: true, .. },
                ..
            }
        )
    }
}

impl<A> View<A> {
    /// Show a secure input's typed text in place of its mask, as a reveal
    /// button does. Hosts keep the typed value, caret and focus across the
    /// change, and the field still reports edits only as [`SecretText`].
    /// While masked the value stays out of accessibility.
    pub fn show_secret(mut self, shown: bool) -> Self {
        let Some(Control::Field {
            change: FieldChange::Secret { shown: current, .. },
            ..
        }) = self.control_mut()
        else {
            panic!("show_secret requires a secure input")
        };
        *current = shown;
        self
    }
}

/// A masked single-line input. Its view carries no value. Advance `clear`
/// after reading the value to empty the native field.
pub fn secure_input<A>(
    key: Key,
    name: impl Into<String>,
    clear: u64,
    change: fn(SecretText) -> A,
) -> View<A> {
    crate::view::secure_field(
        key,
        name.into(),
        FieldChange::Secret {
            clear,
            change,
            shown: false,
        },
    )
}

#[cfg(test)]
mod tests;
