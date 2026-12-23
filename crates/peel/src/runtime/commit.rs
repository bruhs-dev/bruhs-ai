use super::{App, Control, Node, Rect, Session};

impl<M: App> Session<M> {
    pub(crate) fn begin_resize(
        &mut self,
        width: f64,
        height: f64,
        full_screen: bool,
    ) -> Option<crate::ButtonBinding> {
        let bounds = Rect {
            width: width.max(0.),
            height: height.max(0.),
            ..Rect::default()
        };
        let transition = full_screen != self.full_screen;
        self.full_screen = full_screen;
        if transition {
            if let Some(bar) = self.title_bar {
                self.model
                    .set_title_bar_inset(if full_screen { 0 } else { bar.leading });
            }
        }
        if bounds != self.bounds || (transition && self.title_bar.is_some()) {
            self.bounds = bounds;
            let anchor = self
                .dialog
                .as_ref()
                .and_then(|_| self.model.dialog_anchor());
            self.commit_layer(anchor.is_none());
            return anchor;
        }
        None
    }

    pub(crate) fn finish_resize(&mut self, binding: &crate::ButtonBinding) {
        let mut matching = self
            .nodes
            .iter()
            .filter(|n| n.control.button_binding() == Some(binding));
        let opener = matching.next().and_then(|node| {
            if matching.next().is_some() {
                return None;
            }
            self.window_rect(node.scroll, node.bounds)
                .map(|rect| (node.key, rect))
        });
        self.model.reanchor_dialog(opener);
        self.commit();
    }

    pub(crate) fn commit(&mut self) {
        self.commit_layer(true);
    }

    fn commit_layer(&mut self, foreground: bool) {
        #[cfg(all(feature = "native", target_os = "macos"))]
        let _anchor = crate::edit::measure::Anchor::enter(self.editor_anchor);
        self.model.prepare_view(self.bounds);
        let mut selections = std::mem::take(&mut self.context.selections);
        for key in std::mem::take(&mut self.context.kept) {
            if let Some(id) = self.node(key).and_then(|node| node.retained) {
                selections.entry(key).or_insert((id, true));
            }
        }
        let dialog = if foreground {
            self.model.dialog(self.bounds)
        } else {
            None
        };
        if self.dialog.is_some() != dialog.is_some() {
            if dialog.is_some() {
                self.covered_selections.extend(
                    self.nodes
                        .iter()
                        .filter_map(|n| n.retained.map(|id| (n.key, id))),
                );
            } else {
                for (key, id) in self.covered_selections.drain() {
                    selections.entry(key).or_insert((id, false));
                }
            }
            self.nodes.clear();
            self.positions.clear();
        }
        let (view, bounds) = if let Some(dialog) = dialog {
            self.dialog = Some((dialog.bounds, dialog.dismiss));
            (dialog.body, dialog.bounds)
        } else {
            self.dialog = None;
            (self.model.view_for(self.bounds), self.bounds)
        };
        let mut next = std::mem::take(&mut self.spare_nodes);
        next.reserve(self.nodes.len());
        let mut backgrounds = std::mem::take(&mut self.backgrounds);
        backgrounds.clear();
        let mut scrolls = self.scrolls.take();
        if let Some(areas) = scrolls.as_mut() {
            areas.clear();
        }
        let mut viewports = std::mem::take(&mut self.viewports);
        viewports.clear();
        let mut checks = None;
        view.place(
            bounds,
            &mut backgrounds,
            scrolls.as_mut(),
            Default::default(),
            &mut viewports,
            &mut |key, mut control, bounds, parent| {
                let scroll = parent.scroll;
                let header_of = parent.header_of;
                let focus_group = parent.focus;
                let drop_zone = parent.zone;
                let group = parent.group;
                self.input_styles.apply(&mut control, parent.background, &self.model);
                if let Control::List { rows, transfer, .. } = &mut control {
                    rows.inherit_checks(transfer.as_ref().is_some_and(|t| t.action.is_some()), || *checks.get_or_insert_with(|| {
                        self.model.theme().and_then(|theme| theme.checks)
                    }));
                }
                let mut preserve_scroll = false;
                let mut preview_id = None;
                let retained = if let Control::List {
                    viewport,
                    retain_on_replace,
                    rows,
                    initial,
                    auto_select,
                    active,
                    ..
                } = &control
                {
                    let current = self.node(key);
                    let same_rows = matches!(
                        current.map(|n| &n.control),
                        Some(Control::List { rows: old, .. }) if old.same_snapshot(rows)
                    );
                    let choice = selections.get(key);
                    let unmoved = |id: u64| match current.map(|n| &n.control) {
                        Some(Control::List { rows: old, .. }) => {
                            same_rows || old.position(id) == rows.position(id)
                        }
                        _ => false,
                    };
                    preserve_scroll = choice.is_some_and(|&(id, keep)| {
                        keep && rows.position(id).is_some() && unmoved(id)
                    });
                    let explicit = choice.map(|&(id, _)| id);
                    let retained = current.and_then(|node| node.retained);
                    let visible = |id: &u64| rows.selectable(*id);
                    if let Some(id) = viewport.as_ref().and_then(|v| v.preview).filter(visible) {
                        let overridden = same_rows && current.is_some_and(|old| {
                            matches!(&old.control, Control::List { viewport: Some(previous), .. } if previous.preview == Some(id))
                                && old.selected != Some(id)
                        });
                        if !overridden && explicit.is_none() {
                            preview_id = Some(id);
                        }
                    }
                    if let Some(id) = active {
                        let prior = if same_rows {
                            retained
                        } else if *retain_on_replace {
                            retained.filter(visible)
                        } else {
                            None
                        };
                        explicit.or(prior).or(Some(*id))
                            .filter(visible)
                    } else {
                        explicit
                            .or(retained)
                            .filter(visible)
                            .or_else(|| {
                                if explicit.is_some() || same_rows {
                                    return None;
                                }
                                let Control::List { rows: old, .. } = &current?.control else {
                                    return None;
                                };
                                rows.selection_from(old, retained?).filter(visible)
                            })
                            .or_else(|| {
                                if viewport.as_ref()?.above.is_none() || explicit.is_some() || self.focused() != Some(key) {
                                    return None;
                                }
                                let Control::List { rows: old, viewport: Some(before), .. } = &current?.control else {
                                    return None;
                                };
                                before.above?;
                                let index = old.position(retained?)?;
                                if !rows.shares_rows_with(old) { return None; }
                                let row = rows.items().get(index).or_else(|| rows.items().last())?;
                                Some(row.id).filter(visible)
                            })
                            .or_else(|| initial.filter(visible))
                            .or_else(|| auto_select.then(|| rows.first_selectable()).flatten())
                    }
                } else {
                    None
                };
                let presentation_revision = self.nodes.get(next.len())
                    .filter(|n| n.key == key)
                    .or_else(|| self.node(key))
                    .filter(|n| control.same_presentation(&n.control))
                    .map_or(self.revision + 1, |n| n.presentation_revision);
                next.push(Node {
                    presentation_revision,
                    scroll,
                    header_of,
                    group,
                    key,
                    control,
                    bounds,
                    selected: preview_id.or(retained),
                    retained,
                    focus_group,
                    drop_zone,
                    preserve_scroll,
                });
            },
        );
        self.input_styles.finish();
        let areas = scrolls.as_deref().unwrap_or_default();
        self.scroll_offsets.retain(|key, (horizontal, offset)| {
            let Some(area) = areas.iter().find(|area| area.key == *key) else {
                return false;
            };
            *offset = offset.min(area.limit());
            *horizontal == area.horizontal()
        });
        self.scrolls = scrolls;
        self.viewports = viewports;
        self.backgrounds = backgrounds;
        if next.len() != self.nodes.len()
            || !next.iter().zip(&self.nodes).all(|(a, b)| a.key == b.key)
        {
            self.positions.clear();
            if next.len() <= 8 {
                for (i, node) in next.iter().enumerate() {
                    let key = node.key;
                    assert!(
                        !next[..i].iter().any(|n| n.key == key),
                        "duplicate Peel control key: {key}"
                    );
                }
            } else {
                self.positions.reserve(next.len());
                for (i, node) in next.iter().enumerate() {
                    let key = node.key;
                    assert!(
                        self.positions.insert(key, i).is_none(),
                        "duplicate Peel control key: {key}"
                    );
                }
            }
        }
        std::mem::swap(&mut self.nodes, &mut next);
        if !self.context.focus_candidates.is_empty() {
            self.context.focus = std::mem::take(&mut self.context.focus_candidates)
                .into_iter()
                .find(|key| {
                    self.node(key).is_some_and(|node| {
                        node.control.is_enabled()
                            && node.bounds.width > 0.
                            && node.bounds.height > 0.
                    })
                });
        }
        if self.dialog.is_some()
            && self
                .context
                .focus
                .is_some_and(|key| self.node(key).is_none())
        {
            self.context.focus = None;
        }
        next.clear();
        if next.capacity() <= self.nodes.len().saturating_mul(4).max(32) {
            self.spare_nodes = next;
        }
        self.validate_drag();
        self.validate_range();
        self.update_hover_fill();
        self.paint_fills();
        self.revision += 1;
    }
}
