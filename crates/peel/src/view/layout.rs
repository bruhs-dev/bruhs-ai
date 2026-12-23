use super::{
    scrollbar, Background, Band, Control, Key, Kind, Placement, Rect, ScrollArea, View, WheelTarget,
};
#[derive(Clone, Copy)]
pub(super) enum Extent {
    Height(f64),
    Width {
        minimum: f64,
        wrap: usize,
        supported: bool,
    },
}

impl ScrollArea {
    pub(crate) fn horizontal(self) -> bool {
        self.content_width > self.viewport.width
    }

    pub(crate) fn limit(self) -> f64 {
        (self.content_width - self.viewport.width)
            .max(self.content_height - self.viewport.height)
            .max(0.)
    }
}

impl<A> View<A> {
    /// Keep the row at least `width` points wide in a horizontal scroll area.
    /// On hosts without horizontal scrolling and inside another scroll area,
    /// wrap a narrower row after `wrap` children. A row that fits stays flat.
    pub fn scroll_x_or_wrap(self, key: Key, width: u16, wrap: usize) -> Self {
        self.column_strip(key, width, wrap, cfg!(target_os = "macos"))
    }

    pub(super) fn column_strip(
        mut self,
        key: Key,
        width: u16,
        wrap: usize,
        supported: bool,
    ) -> Self {
        assert!(
            wrap > 0
                && matches!(
                    self.kind,
                    Kind::Stack {
                        horizontal: true,
                        ..
                    }
                ),
            "scroll_x_or_wrap requires a row and a nonzero column count"
        );
        self.scroll = Some((
            key,
            Extent::Width {
                minimum: width.into(),
                wrap,
                supported,
            },
            "",
        ));
        self
    }

    fn wrap_row(&mut self, wrap: usize) {
        let Kind::Stack {
            horizontal,
            children,
        } = &mut self.kind
        else {
            unreachable!()
        };
        *horizontal = false;
        let mut items = std::mem::take(children).into_iter();
        while !items.as_slice().is_empty() {
            let mut row = super::row(items.by_ref().take(wrap));
            row.gap = self.gap;
            children.push(row);
        }
    }

    /// Height that lays out a column without scaling its children: vertical
    /// padding, gaps and each child's fixed height, or for a flexible child
    /// the larger of its flex basis and its own natural height. Rows and
    /// leaves report their fixed height, or their vertical padding when it
    /// is unset.
    pub fn natural_height(&self) -> f64 {
        if let Some(height) = self.height {
            return height;
        }
        let padding = self.padding.1 * 2.;
        let Kind::Stack {
            horizontal: false,
            children,
        } = &self.kind
        else {
            return padding;
        };
        let gaps = u32::try_from(children.len().saturating_sub(1)).unwrap_or(u32::MAX);
        children
            .iter()
            .map(|child| {
                child
                    .height
                    .unwrap_or_else(|| child.natural_height().max(f64::from(child.flex_basis)))
            })
            .sum::<f64>()
            + self.gap * f64::from(gaps)
            + padding
    }

    /// Place controls before a list or document in keyboard order, outside
    /// the selectable text. The header scrolls with AppKit list rows and
    /// UIKit documents. Other hosts reserve a fixed band above the viewport.
    ///
    /// # Panics
    /// Requires a document or a list with variable cells.
    pub fn scroll_header(self, header: View<A>, height: u16) -> Self {
        let scrolls = match &self.kind {
            Kind::Leaf(_, Control::Document { .. }) => {
                cfg!(all(feature = "native", target_os = "ios"))
            }
            _ => super::SCROLLING_HEADERS,
        };
        self.header_band(header, height, scrolls)
    }

    pub(crate) fn header_band(mut self, header: View<A>, height: u16, scrolls: bool) -> Self {
        match &mut self.kind {
            Kind::Leaf(_, Control::Document { header_height, .. }) => {
                *header_height = if scrolls { height } else { 0 };
            }
            Kind::Leaf(_, Control::List { rows, .. }) => {
                assert!(
                    rows.has_variable_cells(),
                    "scroll_header needs variable cells"
                );
                if scrolls {
                    *rows = rows.clone().with_leading(height);
                }
            }
            _ => panic!("scroll_header requires a list or document"),
        }
        self.header = Some(Box::new(Band {
            view: header.height(height),
            scrolls,
        }));
        self
    }

    /// Attach controls below the document, outside its selectable text.
    /// On AppKit they scroll with the last line. Other hosts reserve a
    /// fixed band below the text viewport.
    pub fn scroll_footer(self, footer: View<A>, height: u16) -> Self {
        self.footer_band(footer, height, super::SCROLLING_HEADERS)
    }

    pub(super) fn footer_band(mut self, footer: View<A>, height: u16, scrolls: bool) -> Self {
        let Kind::Leaf(_, Control::Document { footer_height, .. }) = &mut self.kind else {
            panic!("scroll_footer requires a document")
        };
        *footer_height = if scrolls { height } else { 0 };
        self.footer = Some(Box::new(Band {
            view: footer.height(height),
            scrolls,
        }));
        self
    }

    pub(crate) fn place(
        mut self,
        bounds: Rect,
        backgrounds: &mut Vec<Background>,
        mut areas: Option<&mut Vec<ScrollArea>>,
        mut parent: Placement,
        targets: &mut Vec<WheelTarget<A>>,
        emit: &mut impl FnMut(Key, Control<A>, Rect, Placement),
    ) {
        if let Some((key, group)) = self.take_group() {
            emit(key, group, bounds, parent);
            parent.group = Some(key);
        }
        let mut bounds = bounds;
        let mut scroll = parent.scroll;
        let content = self.scroll.and_then(|(key, extent, label)| {
            let size = match extent {
                Extent::Width { minimum, .. } if bounds.width >= minimum => return None,
                Extent::Width {
                    wrap, supported, ..
                } if !supported || areas.is_none() || scroll.is_some() => {
                    self.wrap_row(wrap);
                    return None;
                }
                Extent::Width { minimum, .. } => (minimum, bounds.height),
                Extent::Height(height) => (bounds.width, bounds.height.max(height)),
            };
            Some((key, size, label))
        });
        if let (Some((key, (content_width, content_height), label)), Some(areas), None) =
            (content, areas.as_deref_mut(), scroll)
        {
            assert!(
                !areas.iter().any(|a| a.key == key),
                "duplicate scroll area: {key}"
            );
            areas.push(ScrollArea {
                key,
                viewport: bounds,
                content_width,
                content_height,
                label,
            });
            scroll = Some(key);
            bounds = Rect {
                width: content_width,
                height: content_height,
                ..Default::default()
            };
        }
        parent.scroll = scroll;
        if let Some(color) = self.background {
            parent.background = Some(color);
            let state = self.state_fill.place(color, &mut parent, backgrounds.len());
            let track = Background {
                scroll,
                bounds: bounds.inset(self.background_inset.into()),
                color,
                radius: self.radius,
                drop_list: self.drop_list,
                ring: None,
                square: self.square,
                header_of: parent.header_of,
                state,
            };
            backgrounds.push(track);
            if let Some((color, percent @ 1..)) = self.meter {
                let bounds = Rect {
                    width: track.bounds.width * f64::from(percent) / 100.,
                    ..track.bounds
                };
                backgrounds.push(Background {
                    bounds,
                    color,
                    state: None,
                    drop_list: None,
                    ..track
                });
            }
        }
        let (x, y) = self.padding;
        let area = if x == y {
            bounds.inset(x)
        } else {
            let dx = x.min(bounds.width / 2.);
            let dy = y.min(bounds.height / 2.);
            Rect {
                x: bounds.x + dx,
                y: bounds.y + dy,
                width: bounds.width - dx * 2.,
                height: bounds.height - dy * 2.,
            }
        };
        if let Kind::Overlay(layers) = self.kind {
            for layer in *layers {
                layer.place(
                    area,
                    backgrounds,
                    areas.as_deref_mut(),
                    parent,
                    targets,
                    emit,
                );
            }
            return;
        }
        if let Kind::Viewport(viewport) = self.kind {
            let limit = (viewport.height - area.height).max(0.);
            let mut offset = viewport.offset.clamp(0., limit);
            if let Some(range) = viewport.reveal {
                offset = offset
                    .max(range.end - area.height)
                    .min(range.start)
                    .clamp(0., limit);
            }
            let mut clip_width = area.width;
            if scroll.is_none() {
                let mut target = WheelTarget {
                    bar: None,
                    bounds: area,
                    limit,
                    offset,
                    change: viewport.change,
                    drop_targets: viewport.drop_targets,
                };
                if let Some(style) = viewport.scrollbar {
                    target.bar = scrollbar::Bar::layout(style, &target, backgrounds, emit);
                    clip_width = target.content_bounds().width;
                }
                targets.push(target);
            }
            let visible = Rect {
                x: 0.,
                y: offset,
                width: area.width,
                height: area.height.min(viewport.height),
            };
            for (rect, child) in (viewport.content)(visible) {
                let x = rect.x.max(0.);
                let y = rect.y.max(offset);
                let width = (rect.x + rect.width).min(clip_width) - x;
                let height = (rect.y + rect.height).min(offset + visible.height) - y;
                if width > 0. && height > 0. {
                    let frame = Rect {
                        x: area.x + x,
                        y: area.y + y - offset,
                        width,
                        height,
                    };
                    child.place(
                        frame,
                        backgrounds,
                        areas.as_deref_mut(),
                        parent,
                        targets,
                        emit,
                    );
                }
            }
            return;
        }
        let Kind::Stack {
            horizontal,
            children,
        } = self.kind
        else {
            if let Kind::Leaf(key, control) = self.kind {
                let mut area = area;
                if let Some(header) = self.header {
                    let Band {
                        view: header,
                        scrolls,
                    } = *header;
                    let height = header.height.unwrap_or_default().min(area.height);
                    header.place(
                        Rect { height, ..area },
                        backgrounds,
                        areas.as_deref_mut(),
                        Placement {
                            header_of: scrolls.then_some(key),
                            ..parent
                        },
                        targets,
                        emit,
                    );
                    if !scrolls {
                        area = Rect {
                            y: area.y + height,
                            height: area.height - height,
                            ..area
                        };
                    }
                }
                if let Some(footer) = self.footer {
                    let Band {
                        view: footer,
                        scrolls,
                    } = *footer;
                    let height = footer.height.unwrap_or_default().min(area.height);
                    if !scrolls {
                        area.height -= height;
                    }
                    emit(key, control, area, parent);
                    let y = if scrolls {
                        area.y
                    } else {
                        area.y + area.height
                    };
                    footer.place(
                        Rect { y, height, ..area },
                        backgrounds,
                        areas,
                        Placement {
                            header_of: scrolls.then_some(key),
                            ..parent
                        },
                        targets,
                        emit,
                    );
                    return;
                }
                let hit = match &control {
                    Control::Divider {
                        horizontal: true, ..
                    } => Rect {
                        y: area.y - 4.,
                        height: area.height + 8.,
                        ..area
                    },
                    Control::Divider {
                        horizontal: false, ..
                    } => Rect {
                        x: area.x - 4.,
                        width: area.width + 8.,
                        ..area
                    },
                    _ => area,
                };
                if let Control::Button {
                    style: Some(style), ..
                } = &control
                {
                    if let Some(bars) = style.level_bars.filter(|_| control.hit_label().is_some()) {
                        bars.paint(area, parent, backgrounds);
                    }
                }
                emit(key, control, hit, parent);
            }
            return;
        };
        let extent = if horizontal { area.width } else { area.height };
        let main = |child: &View<A>| {
            if horizontal {
                child.width
            } else {
                child.height
            }
        };
        let gaps = children.len().saturating_sub(1);
        let gap_count = f64::from(u32::try_from(gaps).expect("control count exceeds u32"));
        let gap = self.gap.min(extent / gap_count.max(1.0_f64));
        let available = (extent - gap * gap_count).max(0.);
        let mut reserved = 0.;
        let mut kept = 0.;
        let mut flexible = 0.0_f64;
        for child in &children {
            if let Some(size) = main(child) {
                reserved += size;
                if child.rigid {
                    kept += size;
                }
            } else {
                reserved += f64::from(child.flex_basis);
                flexible += 1.;
            }
        }
        let (scale, kept_scale) = if reserved <= available {
            (1., 1.)
        } else if kept < available {
            ((available - kept) / (reserved - kept), 1.)
        } else {
            (available / reserved, available / reserved)
        };
        let share = (available - reserved).max(0.) / flexible.max(1.);
        let mut cursor = 0.;
        for child in children {
            let size = main(&child).map_or_else(
                || f64::from(child.flex_basis) * scale + share,
                |n| n * if child.rigid { kept_scale } else { scale },
            );
            let mut frame = if horizontal {
                Rect {
                    x: area.x + cursor,
                    width: size,
                    height: child.height.unwrap_or(area.height).min(area.height),
                    ..area
                }
            } else {
                Rect {
                    y: area.y + cursor,
                    height: size,
                    width: child.width.unwrap_or(area.width).min(area.width),
                    ..area
                }
            };
            if !horizontal && child.flush_right && child.width.is_none() {
                frame.width = (bounds.x + bounds.width - frame.x).max(0.);
            } else if self.center_items {
                if horizontal {
                    frame.y += (area.height - frame.height) * 0.5;
                } else {
                    frame.x += (area.width - frame.width) * 0.5;
                }
            }
            child.place(
                frame,
                backgrounds,
                areas.as_deref_mut(),
                parent,
                targets,
                emit,
            );
            cursor += size + gap;
        }
    }
}

impl crate::LevelBars {
    fn paint(self, area: Rect, parent: Placement, backgrounds: &mut Vec<Background>) {
        let width = f64::from(self.natural_width());
        let height = f64::from(self.first_height)
            + f64::from(self.count.saturating_sub(1)) * f64::from(self.rise);
        if width == 0. || height == 0. || self.width == 0 {
            return;
        }
        let scale = (area.width / width).min(area.height / height).min(1.);
        if scale <= 0. {
            return;
        }
        let left = area.x + (area.width - width * scale) / 2.;
        let bottom = area.y + (area.height + height * scale) / 2.;
        for i in 0..self.count {
            let height =
                (f64::from(self.first_height) + f64::from(self.rise) * f64::from(i)) * scale;
            let x = left + f64::from(i) * (f64::from(self.width) + f64::from(self.gap)) * scale;
            backgrounds.push(Background {
                bounds: Rect {
                    x,
                    y: bottom - height,
                    width: f64::from(self.width) * scale,
                    height,
                },
                color: if i < self.filled {
                    self.active
                } else {
                    self.inactive
                },
                radius: u16::from(self.radius),
                scroll: parent.scroll,
                header_of: parent.header_of,
                drop_list: None,
                ring: None,
                square: Default::default(),
                state: None,
            });
        }
    }
}
