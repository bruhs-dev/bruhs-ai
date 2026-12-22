use super::*;
use crate::ScrollbarStyle;

pub(in crate::macos) fn apply_theme(window: &NSWindow, theme: Option<Theme>) {
    if let Some(theme) = theme {
        // SAFETY: Both immutable AppKit appearance names exist on supported macOS releases.
        let appearance = unsafe {
            if theme.dark {
                NSAppearanceNameDarkAqua
            } else {
                NSAppearanceNameAqua
            }
        };
        let appearance = NSAppearance::appearanceNamed(appearance);
        window.setAppearance(appearance.as_deref());
        window.setBackgroundColor(Some(&style::color(theme.window)));
    } else {
        window.setAppearance(None);
        window.setBackgroundColor(None);
    }
}

impl<M: App> Host<M> {
    pub(super) fn sync_theme(&mut self) {
        let theme = self.ui.model().theme();
        let bars = self.ui.model().scrollbar_style();
        if self.theme == theme && self.scrollbars == bars {
            return;
        }
        self.theme = theme;
        self.scrollbars = bars;
        apply_theme(&self.window, theme);
        if let Some(page) = &mut self.covered {
            page.refresh_theme = true;
        }
        self.refresh_controls();
    }

    pub(super) fn refresh_controls(&mut self) {
        self.content.setNeedsDisplay(true);
        for control in self.mounted.values_mut() {
            control.refresh_theme(self.theme, self.scrollbars);
        }
        if let Some(style) = self.scrollbars {
            for area in self.areas.values() {
                scrollbar::recolor(area.view(), style);
            }
        }
    }
}

impl Mounted {
    pub(super) fn refresh_theme(&mut self, theme: Option<Theme>, bars: Option<ScrollbarStyle>) {
        self.presentation = None;
        self.target.ivars().theme.set(theme);
        match &mut self.widget {
            Widget::Editor(editor) => {
                editor.theme(theme);
                if let (Some(scroll), Some(style)) = (editor.view.enclosingScrollView(), bars) {
                    scrollbar::recolor(&scroll, style);
                }
            }
            Widget::Document(doc) => {
                doc.refresh_theme(bars);
                if let Some(style) = bars {
                    scrollbar::recolor(&doc.scroll, style);
                }
            }
            Widget::List(scroll, table) => {
                if let Some(style) = bars {
                    scrollbar::recolor(scroll, style);
                }
                let surface =
                    theme.map_or_else(NSColor::controlBackgroundColor, |t| style::color(t.surface));
                scroll.setBackgroundColor(&surface);
                table.setBackgroundColor(&surface);
            }
            _ => {}
        }
    }
}
