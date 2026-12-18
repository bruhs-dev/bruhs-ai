//! Spotlight the uses of a selected theme role.
use super::*;
use crate::views::theme_regions;
use gpui::{Bounds, Pixels};

#[derive(Default)]
pub(super) struct Inspector {
    pub(super) selected: Option<ColorRole>,
    count: usize,
}

impl Workspace {
    fn inspected_draft(&mut self) -> Option<&mut Draft> {
        let Some(Overlay::ThemeEditor(e)) = &mut self.overlay else {
            return None;
        };
        e.draft.as_mut()
    }
    pub(in crate::views::workspace) fn inspection_frame(
        &self,
        begin: bool,
        cx: &App,
    ) -> Option<AnyElement> {
        let Some(Overlay::ThemeEditor(ThemeEditor { draft: Some(d), .. })) = &self.overlay else {
            return None;
        };
        Some(theme_regions::boundary(d.panel.read(cx).capture.clone(), begin).into_any_element())
    }
    pub(super) fn select_theme_usage(
        &mut self,
        role: ColorRole,
        toggle: bool,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(d) = self.inspected_draft() else {
            return;
        };
        d.panel.update(cx, |p, cx| {
            let selected = if toggle && p.inspector.selected == Some(role) {
                None
            } else {
                Some(role)
            };
            if selected == p.inspector.selected {
                return;
            }
            p.inspector = Inspector {
                selected,
                ..Default::default()
            };
            cx.notify()
        });
    }
}
pub(super) fn status(panel: &panel::Panel, advanced: bool) -> String {
    let inspector = &panel.inspector;
    if let Some(role) = inspector.selected {
        format!(
            "{} ({} {})",
            roles::label(role, advanced),
            inspector.count,
            if inspector.count == 1 { "use" } else { "uses" }
        )
    } else {
        String::new()
    }
}

fn spotlight(viewport: Bounds<Pixels>, boxes: &[Bounds<Pixels>], w: &mut Window) {
    if boxes.is_empty() {
        return;
    }
    let mut shade = vec![viewport];
    for &hole in boxes {
        shade = shade
            .into_iter()
            .flat_map(|r| theme_regions::outside(r, hole))
            .collect();
    }
    for r in shade {
        w.paint_quad(gpui::fill(r, gpui::black().opacity(0.48)));
    }
    for &r in boxes {
        w.paint_quad(gpui::outline(r, theme::persimmon_400(), BorderStyle::Solid));
    }
}

pub(super) fn layer(d: &Draft, cx: &Context<'_, Workspace>) -> Option<AnyElement> {
    let p = d.panel.read(cx);
    let inspector = &p.inspector;
    let role = inspector.selected?;
    let capture = p.capture.clone();
    // In the guided view one color stands for every role that shares it.
    let mut shown = vec![role];
    if !d.advanced {
        if let Some(value) = d.file.colors_for(d.mode).and_then(|c| c.get(&role)) {
            shown.extend(
                d.file
                    .colors_for(d.mode)
                    .into_iter()
                    .flatten()
                    .filter(|(other, v)| **other != role && v.eq_ignore_ascii_case(value))
                    .map(|(other, _)| *other),
            );
        }
    }
    let state = d.panel.clone();
    let drawing = canvas(
        move |_, _, cx| {
            let (count, matched) = capture.borrow().matches(&shown);
            if state.read(cx).inspector.count != count {
                state.update(cx, |p, cx| {
                    p.inspector.count = count;
                    cx.notify()
                });
            }
            matched
        },
        move |viewport, boxes, w, _| spotlight(viewport, &boxes, w),
    )
    .absolute()
    .inset_0();
    Some(drawing.into_any_element())
}
