//! Filling in the roles a theme leaves out, by the design system's rules.
//!
//! Tools that make a theme from a few colors (the editor's two guided
//! colors, an imported VS Code theme) call [`derive()`] so every role reads as
//! one system. A theme file itself may still leave roles out; the renderer
//! then uses the Bruhs family's own color for them.
//!
//! The rules, each from the Bruhs design system:
//!
//! 1. **Tone steps.** Elevation is a tone step plus an inset ring, never a
//!    shadow. Each step of the surface, text and accent ramps keeps the
//!    contrast against the canvas that the same step of the Bruhs family
//!    has against the Bruhs canvas, on the same side (lighter or darker).
//!    Surface and text steps move from the canvas toward the text ink;
//!    accent steps move from the accent fill toward the text ink, or back
//!    toward the canvas when the Bruhs step sits closer to it.
//! 2. **Ring.** The design system mixes every ring from the text ink, so
//!    `ring` is `text`.
//! 3. **Floors.** Text roles keep 4.5:1 against the surface they sit on,
//!    and marks (`accent`, `text-faint`, the terminal cursor and scroll
//!    thumbs) keep 3:1: the design system's contrast checks. A color that
//!    falls short, given or derived, moves toward the readable end until it
//!    clears.
//! 4. **Overlays.** `sidebar-selection` and `terminal-selection` are the
//!    design system `selection` (the accent fill at 24% dark, 18% light);
//!    `field` and `code` are its `fill` (the text ink at 5% dark, 4% light).
//! 5. **Surfaces by job.** The sidebar is a panel (`surface`); a chat bubble
//!    is a card (`surface-card`); a floating panel is one step above a card
//!    in dark (the card with 10% of `surface-raised`) and the lightest
//!    raised tone, `surface`, in light; the terminal sits on the canvas.
//! 6. **Ink by job.** Sidebar labels and placeholders are tertiary text;
//!    terminal and code text is primary text; the cursor is the accent; the
//!    terminal's scroll thumbs use the app's own thumb inks, tertiary and
//!    secondary text.

use super::color::{parse, Rgb};
use super::{Mode, Ramps, Role, Slot, Tokens};
use std::collections::BTreeMap;

/// The design system's overlay strengths for a mode.
struct Alphas {
    selection: f64,
    fill: f64,
    soft: f64,
}

fn alphas(mode: Mode) -> Alphas {
    match mode {
        Mode::Dark => Alphas {
            selection: 0.24,
            fill: 0.05,
            soft: 0.16,
        },
        Mode::Light => Alphas {
            selection: 0.18,
            fill: 0.04,
            soft: 0.14,
        },
    }
}

/// The point on the path canvas → `anchor` → `end` whose contrast against
/// the canvas is `target`, or `end` when nothing on the path reaches it.
fn along(anchor: Rgb, canvas: Rgb, end: Rgb, target: f64) -> Rgb {
    let at = |t: f64| {
        if t < 0. {
            anchor.mix(canvas, -t)
        } else {
            anchor.mix(end, t)
        }
        .rounded()
    };
    if at(1.).contrast(canvas) < target {
        return end.rounded();
    }
    let (mut low, mut high) = (-1., 1.);
    for _ in 0..32 {
        let mid = f64::midpoint(low, high);
        if at(mid).contrast(canvas) >= target {
            high = mid;
        } else {
            low = mid;
        }
    }
    at(high)
}

struct Reference {
    canvas: Rgb,
    ramps: Ramps,
}

impl Reference {
    fn step(&self, slot: Slot) -> Rgb {
        Rgb::hex(match slot {
            Slot::Surface(i) => self.ramps.surface[i],
            Slot::Text(i) => self.ramps.text[i],
            Slot::Accent(i) => self.ramps.accent[i],
        })
    }

    /// The contrast the reference step has, and whether it is lighter than
    /// the reference canvas.
    fn target(&self, slot: Slot) -> (f64, bool) {
        let step = self.step(slot);
        (
            step.contrast(self.canvas),
            step.luminance() > self.canvas.luminance(),
        )
    }
}

/// Every role, from the ones `given` sets. Given colors are kept as written
/// unless a floor moves them.
#[must_use]
pub fn derive(mode: Mode, given: &Tokens, reference: &Ramps) -> Tokens {
    let reference = Reference {
        canvas: Rgb::hex(reference.surface[0]),
        ramps: *reference,
    };
    let alpha = alphas(mode);
    let literal = |role: Role| given.get(&role).and_then(|l| Some((parse(l)?, l)));
    let mut out = Tokens::new();
    // Resolved opaque colors, as painted on the canvas.
    let mut seen: BTreeMap<Role, Rgb> = BTreeMap::new();

    let canvas = literal(Role::Canvas).map_or(reference.canvas, |((rgb, a), _)| {
        reference.canvas.mix(rgb, a).rounded()
    });
    let side = |lighter: bool, text: Option<Rgb>| {
        let ink = if lighter { Rgb::WHITE } else { Rgb::BLACK };
        text.filter(|t| (t.luminance() > canvas.luminance()) == lighter)
            .unwrap_or(ink)
    };

    // Rule 1: the ramps.
    let ramp = |role: Role, anchor: Rgb, text: Option<Rgb>, seen: &mut BTreeMap<_, _>| {
        let slot = role.slot().unwrap_or(Slot::Surface(0));
        let rgb = if let Some(((rgb, a), _)) = literal(role) {
            canvas.mix(rgb, a).rounded()
        } else {
            let (target, lighter) = reference.target(slot);
            along(anchor, canvas, side(lighter, text), target)
        };
        seen.insert(role, rgb);
        rgb
    };
    seen.insert(Role::Canvas, canvas);
    // The primary ink meets its floor before anything is mixed from it.
    let text = ramp(Role::Text, canvas, None, &mut seen).contrasting(canvas, 4.5);
    seen.insert(Role::Text, text);
    for role in [
        Role::Surface,
        Role::SurfaceCard,
        Role::SurfaceRaised,
        Role::SurfaceStrong,
        Role::TextBody,
        Role::TextSoft,
        Role::TextSecondary,
        Role::TextTertiary,
        Role::TextFaint,
    ] {
        ramp(role, canvas, Some(text), &mut seen);
    }
    let fill = literal(Role::AccentFill).map_or_else(
        || Rgb::hex(reference.ramps.accent[4]),
        |((rgb, a), _)| canvas.mix(rgb, a).rounded(),
    );
    seen.insert(Role::AccentFill, fill);
    for role in [
        Role::AccentTextStrong,
        Role::AccentSoftText,
        Role::AccentText,
        Role::Accent,
        Role::AccentFillActive,
    ] {
        ramp(role, fill, Some(text), &mut seen);
    }

    // Rules 2, 4 and 5: roles that name a job.
    let get = |seen: &BTreeMap<Role, Rgb>, role| seen.get(&role).copied().unwrap_or(canvas);
    let card = get(&seen, Role::SurfaceCard);
    let raised = get(&seen, Role::SurfaceRaised);
    let floating = match mode {
        Mode::Dark => card.mix(raised, 0.1).rounded(),
        Mode::Light => get(&seen, Role::Surface),
    };
    let jobs: [(Role, Rgb, f64); 8] = [
        (Role::Ring, text, 1.),
        (Role::SurfaceFloating, floating, 1.),
        (Role::Sidebar, get(&seen, Role::Surface), 1.),
        (Role::SidebarSelection, fill, alpha.selection),
        (Role::Field, text, alpha.fill),
        (Role::ChatBubble, card, 1.),
        (Role::Code, text, alpha.fill),
        (Role::Terminal, canvas, 1.),
    ];
    let mut written: BTreeMap<Role, (Rgb, f64)> = BTreeMap::new();
    for (role, rgb, a) in jobs {
        written.insert(role, literal(role).map_or((rgb, a), |(pair, _)| pair));
    }
    written.insert(
        Role::TerminalSelection,
        literal(Role::TerminalSelection).map_or((fill, alpha.selection), |(pair, _)| pair),
    );
    let under = |written: &BTreeMap<Role, (Rgb, f64)>, role: Role, base: Rgb| {
        written
            .get(&role)
            .map_or(base, |(rgb, a)| base.mix(*rgb, *a).rounded())
    };
    let sidebar = under(&written, Role::Sidebar, canvas);
    let field = under(&written, Role::Field, canvas);
    let code = under(&written, Role::Code, canvas);
    let terminal = under(&written, Role::Terminal, canvas);
    let soft = canvas.mix(fill, alpha.soft).rounded();

    // Rules 3 and 6: inks and their floors.
    let tertiary = get(&seen, Role::TextTertiary);
    let secondary = get(&seen, Role::TextSecondary);
    let accent = get(&seen, Role::Accent);
    let inks: [(Role, Rgb, Rgb, f64); 22] = [
        (Role::Text, text, canvas, 4.5),
        (Role::TextBody, get(&seen, Role::TextBody), canvas, 4.5),
        (Role::TextSoft, get(&seen, Role::TextSoft), canvas, 4.5),
        (Role::TextSecondary, secondary, canvas, 4.5),
        (Role::TextTertiary, tertiary, canvas, 4.5),
        (Role::TextFaint, get(&seen, Role::TextFaint), canvas, 3.),
        (
            Role::AccentTextStrong,
            get(&seen, Role::AccentTextStrong),
            canvas,
            4.5,
        ),
        (
            Role::AccentSoftText,
            get(&seen, Role::AccentSoftText),
            soft,
            4.5,
        ),
        (Role::AccentText, get(&seen, Role::AccentText), canvas, 4.5),
        (Role::Accent, accent, canvas, 3.),
        (Role::SidebarLabel, tertiary, sidebar, 4.5),
        (Role::FieldPlaceholder, tertiary, field, 4.5),
        (Role::CodeText, text, code, 4.5),
        (Role::TerminalText, text, terminal, 4.5),
        (Role::TerminalCursor, accent, terminal, 3.),
        (Role::TerminalScrollbar, tertiary, terminal, 3.),
        (Role::TerminalScrollbarHover, secondary, terminal, 3.),
        // Ramp steps without a floor still come out here, as derived.
        (Role::Surface, get(&seen, Role::Surface), canvas, 1.),
        (Role::SurfaceCard, card, canvas, 1.),
        (Role::SurfaceRaised, raised, canvas, 1.),
        (
            Role::SurfaceStrong,
            get(&seen, Role::SurfaceStrong),
            canvas,
            1.,
        ),
        (
            Role::AccentFillActive,
            get(&seen, Role::AccentFillActive),
            canvas,
            1.,
        ),
    ];
    for (role, derived, background, floor) in inks {
        let shown = literal(role).map_or(derived, |((rgb, a), _)| background.mix(rgb, a).rounded());
        let readable = shown.contrasting(background, floor);
        let value = match literal(role) {
            Some((_, written)) if readable == shown.rounded() => written.clone(),
            _ => readable.css(),
        };
        out.insert(role, value);
    }
    for (role, (rgb, a)) in written {
        let value = literal(role).map_or_else(|| rgb.css_alpha(a), |(_, l)| l.clone());
        out.insert(role, value);
    }
    out.insert(
        Role::Canvas,
        literal(Role::Canvas).map_or_else(|| canvas.css(), |(_, l)| l.clone()),
    );
    out.insert(
        Role::AccentFill,
        literal(Role::AccentFill).map_or_else(|| fill.css(), |(_, l)| l.clone()),
    );
    out
}
