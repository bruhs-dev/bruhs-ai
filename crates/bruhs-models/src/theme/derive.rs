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
//!    thumbs) keep 3:1: the design system's contrast checks. Brand text on
//!    plain surfaces (`accent-text`, `accent-text-strong`) sits on cards as
//!    well as the canvas, so it keeps 4.5:1 against both. A color that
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

const TEXT_FLOOR: f64 = 4.5;
const MARK_FLOOR: f64 = 3.;
const RAMP_STEP_WITHOUT_FLOOR: f64 = 1.;
const ACCENT_TEXT_ALSO_READ_ON_CARDS: [Role; 2] = [Role::AccentTextStrong, Role::AccentText];

struct DesignSystemOverlayStrengths {
    selection: f64,
    fill: f64,
    soft: f64,
}

fn overlay_strengths(mode: Mode) -> DesignSystemOverlayStrengths {
    match mode {
        Mode::Dark => DesignSystemOverlayStrengths {
            selection: 0.24,
            fill: 0.05,
            soft: 0.16,
        },
        Mode::Light => DesignSystemOverlayStrengths {
            selection: 0.18,
            fill: 0.04,
            soft: 0.14,
        },
    }
}

fn point_on_canvas_anchor_end_path_with_contrast_or_end(
    anchor: Rgb,
    canvas: Rgb,
    end: Rgb,
    target: f64,
) -> Rgb {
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

fn readable_on_the_canvas_and_on_cards_when_both_can_hold(
    ink: Rgb,
    canvas: Rgb,
    card: Rgb,
    floor: f64,
) -> Rgb {
    let on_canvas = ink.contrasting(canvas, floor);
    let on_both = on_canvas.contrasting(card, floor);
    if on_both.contrast(canvas.rounded()) >= floor {
        on_both
    } else {
        on_canvas
    }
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

    fn contrast_and_whether_lighter_than_canvas(&self, slot: Slot) -> (f64, bool) {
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
    let alpha = overlay_strengths(mode);
    let literal = |role: Role| given.get(&role).and_then(|l| Some((parse(l)?, l)));
    let mut out = Tokens::new();
    let mut painted_on_canvas: BTreeMap<Role, Rgb> = BTreeMap::new();

    let canvas = literal(Role::Canvas).map_or(reference.canvas, |((rgb, a), _)| {
        reference.canvas.mix(rgb, a).rounded()
    });
    let side = |lighter: bool, text: Option<Rgb>| {
        let ink = if lighter { Rgb::WHITE } else { Rgb::BLACK };
        text.filter(|t| (t.luminance() > canvas.luminance()) == lighter)
            .unwrap_or(ink)
    };

    let rule_1_ramp_step =
        |role: Role, anchor: Rgb, text: Option<Rgb>, painted_on_canvas: &mut BTreeMap<_, _>| {
            let slot = role.slot().unwrap_or(Slot::Surface(0));
            let rgb = if let Some(((rgb, a), _)) = literal(role) {
                canvas.mix(rgb, a).rounded()
            } else {
                let (target, lighter) = reference.contrast_and_whether_lighter_than_canvas(slot);
                point_on_canvas_anchor_end_path_with_contrast_or_end(
                    anchor,
                    canvas,
                    side(lighter, text),
                    target,
                )
            };
            painted_on_canvas.insert(role, rgb);
            rgb
        };
    painted_on_canvas.insert(Role::Canvas, canvas);
    let text = rule_1_ramp_step(Role::Text, canvas, None, &mut painted_on_canvas)
        .contrasting(canvas, TEXT_FLOOR);
    painted_on_canvas.insert(Role::Text, text);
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
        rule_1_ramp_step(role, canvas, Some(text), &mut painted_on_canvas);
    }
    let fill = literal(Role::AccentFill).map_or_else(
        || Rgb::hex(reference.ramps.accent[4]),
        |((rgb, a), _)| canvas.mix(rgb, a).rounded(),
    );
    painted_on_canvas.insert(Role::AccentFill, fill);
    for role in [
        Role::AccentTextStrong,
        Role::AccentSoftText,
        Role::AccentText,
        Role::Accent,
        Role::AccentFillActive,
    ] {
        rule_1_ramp_step(role, fill, Some(text), &mut painted_on_canvas);
    }

    let get = |painted_on_canvas: &BTreeMap<Role, Rgb>, role| {
        painted_on_canvas.get(&role).copied().unwrap_or(canvas)
    };
    let card = get(&painted_on_canvas, Role::SurfaceCard);
    let raised = get(&painted_on_canvas, Role::SurfaceRaised);
    let floating = match mode {
        Mode::Dark => card.mix(raised, 0.1).rounded(),
        Mode::Light => get(&painted_on_canvas, Role::Surface),
    };
    let rules_2_4_5_roles_by_job: [(Role, Rgb, f64); 8] = [
        (Role::Ring, text, 1.),
        (Role::SurfaceFloating, floating, 1.),
        (Role::Sidebar, get(&painted_on_canvas, Role::Surface), 1.),
        (Role::SidebarSelection, fill, alpha.selection),
        (Role::Field, text, alpha.fill),
        (Role::ChatBubble, card, 1.),
        (Role::Code, text, alpha.fill),
        (Role::Terminal, canvas, 1.),
    ];
    let mut written: BTreeMap<Role, (Rgb, f64)> = BTreeMap::new();
    for (role, rgb, a) in rules_2_4_5_roles_by_job {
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

    let tertiary = get(&painted_on_canvas, Role::TextTertiary);
    let secondary = get(&painted_on_canvas, Role::TextSecondary);
    let accent = get(&painted_on_canvas, Role::Accent);
    let rules_3_6_inks_and_floors: [(Role, Rgb, Rgb, f64); 22] = [
        (Role::Text, text, canvas, TEXT_FLOOR),
        (
            Role::TextBody,
            get(&painted_on_canvas, Role::TextBody),
            canvas,
            TEXT_FLOOR,
        ),
        (
            Role::TextSoft,
            get(&painted_on_canvas, Role::TextSoft),
            canvas,
            TEXT_FLOOR,
        ),
        (Role::TextSecondary, secondary, canvas, TEXT_FLOOR),
        (Role::TextTertiary, tertiary, canvas, TEXT_FLOOR),
        (
            Role::TextFaint,
            get(&painted_on_canvas, Role::TextFaint),
            canvas,
            MARK_FLOOR,
        ),
        (
            Role::AccentTextStrong,
            get(&painted_on_canvas, Role::AccentTextStrong),
            canvas,
            TEXT_FLOOR,
        ),
        (
            Role::AccentSoftText,
            get(&painted_on_canvas, Role::AccentSoftText),
            soft,
            TEXT_FLOOR,
        ),
        (
            Role::AccentText,
            get(&painted_on_canvas, Role::AccentText),
            canvas,
            TEXT_FLOOR,
        ),
        (Role::Accent, accent, canvas, MARK_FLOOR),
        (Role::SidebarLabel, tertiary, sidebar, TEXT_FLOOR),
        (Role::FieldPlaceholder, tertiary, field, TEXT_FLOOR),
        (Role::CodeText, text, code, TEXT_FLOOR),
        (Role::TerminalText, text, terminal, TEXT_FLOOR),
        (Role::TerminalCursor, accent, terminal, MARK_FLOOR),
        (Role::TerminalScrollbar, tertiary, terminal, MARK_FLOOR),
        (
            Role::TerminalScrollbarHover,
            secondary,
            terminal,
            MARK_FLOOR,
        ),
        (
            Role::Surface,
            get(&painted_on_canvas, Role::Surface),
            canvas,
            RAMP_STEP_WITHOUT_FLOOR,
        ),
        (Role::SurfaceCard, card, canvas, RAMP_STEP_WITHOUT_FLOOR),
        (Role::SurfaceRaised, raised, canvas, RAMP_STEP_WITHOUT_FLOOR),
        (
            Role::SurfaceStrong,
            get(&painted_on_canvas, Role::SurfaceStrong),
            canvas,
            RAMP_STEP_WITHOUT_FLOOR,
        ),
        (
            Role::AccentFillActive,
            get(&painted_on_canvas, Role::AccentFillActive),
            canvas,
            RAMP_STEP_WITHOUT_FLOOR,
        ),
    ];
    for (role, derived, background, floor) in rules_3_6_inks_and_floors {
        let shown = literal(role).map_or(derived, |((rgb, a), _)| background.mix(rgb, a).rounded());
        let readable = if ACCENT_TEXT_ALSO_READ_ON_CARDS.contains(&role) {
            readable_on_the_canvas_and_on_cards_when_both_can_hold(shown, background, card, floor)
        } else {
            shown.contrasting(background, floor)
        };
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
