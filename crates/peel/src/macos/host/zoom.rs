use super::*;

pub(in crate::macos) fn factor(model: &impl App) -> f64 {
    let scale = model.window_zoom();
    if (0.5..=4.).contains(&scale) {
        scale
    } else {
        1.
    }
}

pub(in crate::macos) fn scale(content: &Content, factor: f64) -> NSSize {
    let frame = content.frame().size;
    let logical = NSSize::new(frame.width / factor, frame.height / factor);
    if content.bounds().size != logical {
        content.setBoundsSize(logical);
    }
    content.bounds().size
}

impl<M: App> Host<M> {
    pub(super) fn report_scroll_offsets(&mut self) {
        for (key, area) in &self.areas {
            self.ui.set_scroll_offset(key, area.offset());
        }
    }

    pub(super) fn sync_window_size(&mut self, resized: bool) {
        let factor = factor(self.ui.model());
        if !resized && self.zoom == factor {
            return;
        }
        self.zoom = factor;
        let root = self.covered.as_ref().map_or(&self.content, |c| &c.content);
        let size = scale(root, factor);
        if self.covered.is_some() && self.content.frame() != root.bounds() {
            self.content.setFrame(root.bounds());
        }
        if let Some(bar) = root.ivars().bar {
            chrome::layout(&self.window, bar, factor);
        }
        if let Some(binding) = self.ui.begin_resize(
            size.width,
            size.height,
            self.window
                .styleMask()
                .contains(NSWindowStyleMask::FullScreen),
        ) {
            let first = self.window.firstResponder();
            let focused = self
                .mounted
                .iter()
                .find_map(|(&key, control)| control.focused(first.as_deref()).then_some(key));
            self.sync_dialog();
            self.sync_controls();
            self.ui.finish_resize(&binding);
            if let Some(key) = focused {
                self.ui.restore_dialog_focus(key);
            }
        }
    }
}
