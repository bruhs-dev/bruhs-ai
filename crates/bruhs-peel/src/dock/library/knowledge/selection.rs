use super::*;

impl Detail {
    pub(super) fn render(data: &Documents, target: &Target, row: u64) -> Option<Self> {
        let (text, has_history, has_files) = snapshot(data, target)?;
        let original = if cfg!(target_os = "macos") && target.kind == Kind::Sources {
            data.sources
                .iter()
                .find(|s| s.id == target.id)
                .map(|s| s.source_url.trim())
                .filter(|url| crate::panel::valid_preview_url(url))
                .map(Arc::from)
        } else {
            None
        };
        Some(Self {
            original,
            link_error: None,
            target: target.clone(),
            row,
            text,
            has_history,
            has_files,
        })
    }
}

impl State {
    pub(super) fn refine(&mut self, cx: &mut Context<Action>) {
        let selected = if self.split_visible.get() {
            self.detail.take()
        } else {
            None
        };
        self.refresh();
        if let Some(mut detail) = selected {
            if let Some(item) = self
                .targets
                .iter()
                .position(|target| *target == detail.target)
                .and_then(|index| self.rows.as_ref()?.items().get(index))
            {
                detail.row = item.id;
                cx.select(LIST, item.id);
            }
            self.detail = Some(detail);
        }
    }

    pub(super) fn refresh_hidden(
        &mut self,
        content: &Arc<Content>,
        cx: &mut Context<Action>,
    ) -> bool {
        let (Some(detail), Content::Knowledge(data)) = (&self.detail, content.as_ref()) else {
            return false;
        };
        if self.related.is_some()
            || self
                .rows
                .as_ref()
                .is_some_and(|rows| rows.position(detail.row).is_some())
        {
            return false;
        }
        let target = detail.target.clone();
        let old_row = detail.row;
        self.index_content(content.clone(), None);
        if let Some(index) = self.targets.iter().position(|item| *item == target) {
            self.open(index, cx);
        } else {
            self.detail = Detail::render(data, &target, old_row);
            cx.focus(self.focus_after_edit());
        }
        true
    }
}
