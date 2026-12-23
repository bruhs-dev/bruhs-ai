use super::*;

pub(super) fn named_key(code: u16) -> Option<ShortcutKey> {
    Some(match code {
        36 | 76 => ShortcutKey::Enter,
        48 => ShortcutKey::Tab,
        53 => ShortcutKey::Escape,
        51 => ShortcutKey::Backspace,
        115 => ShortcutKey::Home,
        119 => ShortcutKey::End,
        114 => ShortcutKey::Insert,
        117 => ShortcutKey::Delete,
        126 => ShortcutKey::Up,
        125 => ShortcutKey::Down,
        123 => ShortcutKey::Left,
        124 => ShortcutKey::Right,
        116 => ShortcutKey::PageUp,
        121 => ShortcutKey::PageDown,
        122 => ShortcutKey::Function(1),
        120 => ShortcutKey::Function(2),
        99 => ShortcutKey::Function(3),
        118 => ShortcutKey::Function(4),
        96 => ShortcutKey::Function(5),
        97 => ShortcutKey::Function(6),
        98 => ShortcutKey::Function(7),
        100 => ShortcutKey::Function(8),
        101 => ShortcutKey::Function(9),
        109 => ShortcutKey::Function(10),
        103 => ShortcutKey::Function(11),
        111 => ShortcutKey::Function(12),
        105 => ShortcutKey::Function(13),
        107 => ShortcutKey::Function(14),
        113 => ShortcutKey::Function(15),
        106 => ShortcutKey::Function(16),
        64 => ShortcutKey::Function(17),
        79 => ShortcutKey::Function(18),
        80 => ShortcutKey::Function(19),
        90 => ShortcutKey::Function(20),
        _ => return None,
    })
}

pub(super) fn shortcut(event: &NSEvent) -> Option<Shortcut> {
    if event.r#type() != NSEventType::KeyDown {
        return None;
    }
    let flags = event.modifierFlags();
    let named = named_key(event.keyCode());
    let local = matches!(named, Some(ShortcutKey::Tab | ShortcutKey::Backspace));
    if !(local
        || flags.intersects(NSEventModifierFlags::Command | NSEventModifierFlags::Option)
        || matches!(named, Some(ShortcutKey::Function(_))))
        || flags.contains(NSEventModifierFlags::Control)
    {
        return None;
    }
    let primary = flags.contains(NSEventModifierFlags::Command);
    let shift = flags.contains(NSEventModifierFlags::Shift);
    let alt = flags.contains(NSEventModifierFlags::Option);
    let key = if let Some(key) = named {
        key
    } else {
        let chars = event.charactersIgnoringModifiers()?.to_string();
        let mut chars = chars.chars();
        let ch = chars.next()?;
        if chars.next().is_some() || ch.is_control() {
            return None;
        }
        match ch {
            '\u{f704}'..='\u{f71b}' => {
                ShortcutKey::Function(u8::try_from(u32::from(ch) - 0xf704).ok()? + 1)
            }
            '\u{f700}'..='\u{f8ff}' => return None,
            _ => {
                return Some(Shortcut {
                    primary,
                    ..Shortcut::character(ch, shift, alt)
                })
            }
        }
    };
    Some(Shortcut {
        primary,
        key,
        shift,
        alt,
    })
}
