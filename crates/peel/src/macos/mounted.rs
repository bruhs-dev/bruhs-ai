use super::list::ListView;
use super::*;

pub(super) enum Widget {
    Divider(Retained<divider::Divider>),
    Editor(editor::Editor),
    Document(document::Document),
    Canvas(metal::Surface),
    Drawing(Retained<drawing::Canvas>),
    #[cfg(feature = "webview")]
    Web(crate::WebSession),
    Unavailable(Retained<NSTextField>),
    Label(Retained<NSTextField>),
    Image(Retained<NSImageView>),
    Button(Retained<NSButton>),
    #[cfg(feature = "reference-appkit")]
    Drawn(Retained<drawn::Surface>),
    Field(
        Retained<NSTextField>,
        Option<Retained<NSView>>,
        std::cell::RefCell<Option<Rc<crate::ControlStyle>>>,
    ),
    List(Retained<NSScrollView>, Retained<NSTableView>),
    Group(Retained<super::group::Group>),
}

pub(super) fn framed_field<A>(control: &Control<A>) -> bool {
    matches!(control, Control::Field { style: Some(style), .. }
        if style.fill.is_some() || style.border.is_some() || style.text_padding.is_some() || style.radius > 0)
}

pub(super) fn is_image<A>(control: &Control<A>) -> bool {
    matches!(control,Control::Label{style:Some(style),..} if style.svg.is_some() || style.row_mark.is_some())
}

define_class!(
    // SAFETY: Decoration belongs to its native button. All pointer input
    // passes through to that button, including presses on the icon.
    #[unsafe(super=NSImageView)]
    #[thread_kind=MainThreadOnly]
    #[name="PeelButtonAccessory"]
    pub(super) struct Accessory;
    impl Accessory {
        #[unsafe(method_id(hitTest:))]
        fn hit(&self,_:NSPoint)->Option<Retained<NSView>>{None}
    }
);

define_class!(
    // SAFETY: A caption belongs to its native button. All pointer input
    // passes through to that button, including presses on the caption.
    #[unsafe(super=NSTextField)]
    #[thread_kind=MainThreadOnly]
    #[name="PeelButtonCaption"]
    pub(super) struct Caption;
    impl Caption {
        #[unsafe(method_id(hitTest:))]
        fn hit(&self,_:NSPoint)->Option<Retained<NSView>>{None}
    }
);

const CAPTION_TEXT_INSET: f64 = 2.;

pub(super) struct Mounted {
    pub(super) presentation: Option<u64>,
    pub(super) hover_area: Option<Retained<NSTrackingArea>>,
    pub(super) accessory: Option<Retained<Accessory>>,
    pub(super) caption: Option<Retained<Caption>>,
    pub(super) binding: Option<crate::ButtonBinding>,
    pub(super) widget: Widget,
    pub(super) target: Retained<Target>,
    pub(super) role: Role,
}

impl Drop for Mounted {
    fn drop(&mut self) {
        if let Some(area) = self.hover_area.take() {
            self.view().removeTrackingArea(&area);
        }
    }
}

impl Mounted {
    pub(super) fn make<A>(
        mtm: MainThreadMarker,
        key: Key,
        control: &Control<A>,
        theme: Option<Theme>,
        scrollbars: Option<crate::ScrollbarStyle>,
    ) -> Self {
        let role = control.role();
        let target = Target::make(mtm, key, theme);
        let widget = match role {
            #[cfg(feature = "webview")]
            Role::WebView => {
                let Control::WebView { session, .. } = control else {
                    unreachable!()
                };
                session.mount(mtm);
                session.view().setAccessibilityHidden(false);
                Widget::Web(session.clone())
            }
            Role::Divider => Widget::Divider(divider::Divider::make(
                mtm,
                key,
                matches!(
                    control,
                    Control::Divider {
                        horizontal: true,
                        ..
                    }
                ),
            )),
            Role::Group => Widget::Group(super::group::Group::make(mtm, key)),
            Role::Editor => Widget::Editor(editor::Editor::new(mtm, key, theme)),
            Role::Document => {
                let doc = document::Document::new(mtm, scrollbars);
                doc.view
                    .setDelegate(Some(ProtocolObject::from_ref(&*target)));
                Widget::Document(doc)
            }
            Role::Canvas
                if matches!(
                    control,
                    Control::Canvas {
                        drawing: Some(_),
                        ..
                    }
                ) =>
            {
                Widget::Drawing(drawing::Canvas::make(mtm, key))
            }
            Role::Canvas => match metal::Surface::new(mtm) {
                Ok(surface) => Widget::Canvas(surface),
                Err(error) => {
                    eprintln!("Peel canvas: {error}");
                    Widget::Unavailable(NSTextField::labelWithString(&NSString::new(), mtm))
                }
            },
            Role::Label if is_image(control) => {
                let image = NSImageView::new(mtm);
                image.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
                Widget::Image(image)
            }
            Role::Label => Widget::Label(NSTextField::labelWithString(&NSString::new(), mtm)),
            Role::Button => {
                // SAFETY: The retained target implements peelPress: for NSButton.
                Widget::Button(unsafe {
                    NSButton::buttonWithTitle_target_action(
                        &NSString::new(),
                        Some(&target),
                        Some(sel!(peelPress:)),
                        mtm,
                    )
                })
            }
            Role::Field => {
                let field = if let Some(clear) = control.secure_clear() {
                    target.ivars().secure.set(Some(clear));
                    let field = if control.secure_shown() {
                        NSTextField::textFieldWithString(&NSString::new(), mtm)
                    } else {
                        Retained::into_super(NSSecureTextField::new(mtm))
                    };
                    if let Some(cell) = field.cell() {
                        cell.setAllowsUndo(false);
                    }
                    field
                } else {
                    NSTextField::textFieldWithString(&NSString::new(), mtm)
                };
                field.setUsesSingleLineMode(true);
                // SAFETY: The target is retained alongside the field.
                unsafe { field.setDelegate(Some(ProtocolObject::from_ref(&*target))) };
                let frame = framed_field(control).then(|| {
                    let frame = NSView::new(mtm);
                    frame.setWantsLayer(true);
                    field.setBezeled(false);
                    field.setDrawsBackground(false);
                    field.setFocusRingType(NSFocusRingType::Exterior);
                    frame.addSubview(&field);
                    frame
                });
                Widget::Field(field, frame, Default::default())
            }
            Role::List => {
                let scroll = NSScrollView::new(mtm);
                let table = ListView::alloc(mtm).set_ivars(target.clone());
                // SAFETY: The allocated subclass has initialized Rust ivars.
                let table: Retained<ListView> =
                    unsafe { msg_send![super(table), initWithFrame: NSRect::default()] };
                let table = Retained::into_super(table);
                let column = NSTableColumn::initWithIdentifier(
                    NSTableColumn::alloc(mtm),
                    &NSString::from_str(key),
                );
                column.setEditable(false);
                table.addTableColumn(&column);
                table.setHeaderView(None);
                table.setRowHeight(28.);
                table.setUsesAutomaticRowHeights(false);
                table.setIntercellSpacing(NSSize::new(0., 2.));
                table.setAllowsMultipleSelection(false);
                table.setUsesAlternatingRowBackgroundColors(true);
                // SAFETY: The target implements the protocols and peelOpen:,
                // and outlives the table's membership in the window.
                unsafe {
                    table.setDataSource(Some(ProtocolObject::from_ref(&*target)));
                    table.setDelegate(Some(ProtocolObject::from_ref(&*target)));
                    table.setTarget(Some(&target));
                    table.setAction(Some(sel!(peelOpen:)));
                }
                scroll.setHasVerticalScroller(scrollbars.is_none());
                scroll.setDocumentView(Some(&table));
                rows::track_rows(&table);
                Widget::List(scroll, table)
            }
        };
        if let Some(theme) = theme {
            let font = style::font(theme.body);
            let surface = style::color(theme.surface);
            match &widget {
                Widget::Button(button) => button.setFont(Some(&font)),
                Widget::Field(field, _, _) => {
                    field.setFont(Some(&font));
                    field.setBackgroundColor(Some(&surface));
                    if let Some(ink) = theme.body.foreground {
                        field.setTextColor(Some(&style::color(ink)));
                    }
                }
                Widget::List(scroll, table) => {
                    scroll.setBackgroundColor(&surface);
                    table.setUsesAlternatingRowBackgroundColors(false);
                    table.setBackgroundColor(&surface);
                    table.setStyle(NSTableViewStyle::Plain);
                }
                _ => {}
            }
        }
        if let Some(style) = scrollbars {
            match &widget {
                Widget::List(scroll, _) => scrollbar::install(scroll, style, false),
                Widget::Document(doc) => scrollbar::install(&doc.scroll, style, true),
                Widget::Editor(editor) => {
                    if let Some(scroll) = editor.view.enclosingScrollView() {
                        scrollbar::install(&scroll, style, false);
                    }
                }
                _ => {}
            }
        }
        let hover_area = if control.is_scrollbar() {
            use objc2::AllocAnyThread;
            use NSTrackingAreaOptions as Options;
            let Widget::Button(button) = &widget else {
                unreachable!()
            };
            // SAFETY: The target implements both selectors. Mounted removes
            // the tracking area before releasing the target and button.
            let area = unsafe {
                NSTrackingArea::initWithRect_options_owner_userInfo(
                    NSTrackingArea::alloc(),
                    NSRect::default(),
                    Options::ActiveInKeyWindow
                        | Options::MouseEnteredAndExited
                        | Options::InVisibleRect,
                    Some(&target),
                    None,
                )
            };
            button.addTrackingArea(&area);
            Some(area)
        } else {
            None
        };
        let mounted = Self {
            presentation: None,
            hover_area,
            accessory: None,
            caption: None,
            binding: control.button_binding().cloned(),
            role,
            widget,
            target,
        };
        mounted
            .responder()
            .setAccessibilityIdentifier(Some(&NSString::from_str(key)));
        mounted
    }

    #[cfg(feature = "reference-appkit")]
    pub(super) fn replace_button(&self, window: &NSWindow) -> bool {
        let focused = self.focused(window.firstResponder().as_deref());
        self.unmount();
        focused
    }

    pub(super) fn unmount(&self) {
        match &self.widget {
            Widget::Button(button) => button.setEnabled(false),
            Widget::Group(group) => group.detach(),
            Widget::Document(doc) => doc.remember_position(),
            #[cfg(feature = "reference-appkit")]
            Widget::Drawn(view) => view.detach(),
            _ => {}
        }
        self.view().removeFromSuperview();
    }

    pub(super) fn view(&self) -> &NSView {
        match &self.widget {
            Widget::Divider(v) => v,
            Widget::Drawing(v) => v,
            #[cfg(feature = "webview")]
            Widget::Web(session) => session.view(),
            Widget::Canvas(s) => &s.view,
            Widget::Editor(e) => &e.frame,
            Widget::Document(d) => &d.scroll,
            Widget::Unavailable(v) => v,
            Widget::Button(v) => v,
            #[cfg(feature = "reference-appkit")]
            Widget::Drawn(v) => v,
            Widget::Image(v) => v,
            Widget::Field(_, Some(frame), _) => frame,
            Widget::Field(v, None, _) | Widget::Label(v) => v,
            Widget::List(v, _) => v,
            Widget::Group(v) => v,
        }
    }
    pub(super) fn responder(&self) -> &NSView {
        match &self.widget {
            Widget::Field(field, _, _) => field,
            Widget::List(_, table) => table,
            Widget::Editor(e) => &e.view,
            Widget::Document(d) => &d.view,
            _ => self.view(),
        }
    }

    pub(super) fn focused(&self, first: Option<&NSResponder>) -> bool {
        #[cfg(feature = "webview")]
        if let Widget::Web(session) = &self.widget {
            return first
                .and_then(|responder| responder.downcast_ref::<NSView>())
                .is_some_and(|view| view == session.view() || view.isDescendantOf(session.view()));
        }
        let responder: &NSResponder = self.responder();
        first == Some(responder)
            || matches!(&self.widget, Widget::Field(field, _, _) if field.currentEditor().is_some())
    }

    pub(super) fn select(
        table: &NSTableView,
        rows: &Rows,
        selected: Option<u64>,
        changed: bool,
        preserve_scroll: bool,
    ) {
        if let Some(position) = selected.and_then(|id| rows.position(id)) {
            let index = isize::try_from(position).expect("valid table index");
            if changed || table.selectedRow() != index {
                table.selectRowIndexes_byExtendingSelection(
                    &NSIndexSet::indexSetWithIndex(position),
                    false,
                );
                if !preserve_scroll {
                    table.scrollRowToVisible(index);
                }
            }
        } else if table.selectedRow() >= 0 {
            // SAFETY: This mounted table is on the main thread. There is no sender.
            unsafe { table.deselectAll(None) };
        }
    }

    pub(super) fn sync<A>(
        &mut self,
        node: &Node<A>,
        frame: NSRect,
        theme: Option<Theme>,
        fills: &[crate::Background],
        fills_changed: bool,
    ) {
        if let (
            Widget::Document(d),
            Control::Document {
                text,
                style,
                actions,
                reveals,
                footer_height,
                ..
            },
        ) = (&self.widget, &node.control)
        {
            d.set_footer(*footer_height, node.key, node.bounds, fills, fills_changed);
            let edited = d.sync(
                &NSString::from_str(node.control.name()),
                text,
                actions,
                theme,
                style.as_deref(),
                frame,
            );
            d.set_reveals(reveals, edited);
            return;
        }
        #[cfg(feature = "webview")]
        if let (
            Widget::Web(_),
            Control::WebView {
                session,
                url,
                revision,
                name,
            },
        ) = (&self.widget, &node.control)
        {
            session
                .view()
                .setAccessibilityLabel(Some(&NSString::from_str(name)));
            session.place(frame);
            session.sync(url, *revision);
            return;
        }
        let resized = self.view().frame() != frame;
        if !resized
            && self.presentation == Some(node.presentation_revision)
            && matches!(
                node.control,
                Control::Label { rich: None, .. } | Control::Button { .. }
            )
        {
            return;
        }
        let restyled = self.presentation.is_none();
        self.presentation = Some(node.presentation_revision);
        if resized {
            self.view().setFrame(frame);
        }
        let name = NSString::from_str(node.control.name());
        match (&self.widget, &node.control) {
            (
                Widget::Editor(e),
                Control::Editor {
                    style,
                    value,
                    document_id,
                    command,
                    presentation,
                    cursor,
                    ..
                },
            ) => {
                e.observe_cursor(cursor.is_some());
                e.sync(
                    &name,
                    *document_id,
                    value,
                    *command,
                    style.as_deref(),
                    *presentation,
                );
            }
            (Widget::Group(view), Control::Group(group)) => view.sync(group),
            (Widget::Divider(view), Control::Divider { .. }) => {
                view.setAccessibilityElement(true);
                // SAFETY: AppKit declares this process-lifetime accessibility role.
                view.setAccessibilityRole(Some(unsafe { NSAccessibilitySplitterRole }));
                view.setAccessibilityLabel(Some(&name));
            }
            (
                Widget::Drawing(view),
                Control::Canvas {
                    drawing: Some(layer),
                    ..
                },
            ) => {
                view.setAccessibilityLabel(Some(&name));
                view.adjustable(layer.adjustable_value.as_deref());
                view.sync(&layer.drawing, layer.font);
            }
            (Widget::Canvas(surface), Control::Canvas { scene, .. }) => {
                surface.view.setAccessibilityElement(true);
                // SAFETY: This immutable AppKit role is available on every supported macOS.
                surface
                    .view
                    .setAccessibilityRole(Some(unsafe { NSAccessibilityImageRole }));
                surface.view.setAccessibilityLabel(Some(&name));
                if let Err(error) = surface.paint(scene) {
                    eprintln!("Peel draw: {error}");
                }
            }
            (Widget::Unavailable(fallback), Control::Canvas { .. }) => {
                fallback.setStringValue(&name)
            }
            (
                Widget::Image(widget),
                Control::Label {
                    style: Some(hints), ..
                },
            ) => {
                let tint = hints
                    .text
                    .foreground
                    .filter(|_| hints.row_mark.is_none())
                    .map(style::color);
                let image = hints.row_mark.as_ref().map(style::mark).or_else(|| {
                    hints
                        .svg
                        .and_then(|bytes| style::svg(bytes, tint.is_some(), 16, 0, 0))
                });
                widget.setImage(image.as_deref());
                widget.setContentTintColor(tint.as_deref());
                widget.setAccessibilityElement(!name.is_empty());
                widget.setAccessibilityLabel(Some(&name));
            }
            (
                Widget::Label(widget),
                Control::Label {
                    heading,
                    style: hints,
                    rich,
                    ..
                },
            ) => {
                let fallback = theme.map(|t| if *heading { t.heading } else { t.body });
                let wrap = hints.as_ref().is_some_and(|s| s.wrap_label);
                widget.setLineBreakMode(if wrap {
                    NSLineBreakMode::ByWordWrapping
                } else if hints.as_ref().is_some_and(|s| s.truncate_tail) {
                    NSLineBreakMode::ByTruncatingTail
                } else {
                    NSLineBreakMode::ByClipping
                });
                widget.setAlignment(if hints.as_ref().is_some_and(|s| s.centered) {
                    NSTextAlignment::Center
                } else if hints.as_ref().is_some_and(|s| s.trailing) {
                    NSTextAlignment::Right
                } else {
                    NSTextAlignment::Natural
                });
                let label = hints.as_ref().map(|s| s.text).or(fallback);
                let ink = label
                    .and_then(|s| s.foreground)
                    .or_else(|| fallback.and_then(|s| s.foreground))
                    .map(style::color);
                widget.setTextColor(ink.as_deref());
                let font = if let Some(label) = label {
                    style::font(label)
                } else if *heading {
                    NSFont::boldSystemFontOfSize(19.)
                } else {
                    NSFont::systemFontOfSize(13.)
                };
                widget.setFont(Some(&font));
                if let Some(height) = hints
                    .as_ref()
                    .and_then(|s| s.line_height)
                    .filter(|_| rich.is_none())
                {
                    let text = style::spaced(&name, &font, ink.as_deref(), height, widget);
                    if !widget
                        .attributedStringValue()
                        .isEqualToAttributedString(&text)
                    {
                        widget.setAttributedStringValue(&text);
                    }
                } else if widget.stringValue() != name {
                    widget.setStringValue(&name);
                }
                let description = node.control.accessibility_label().map(NSString::from_str);
                widget.setToolTip(description.as_deref());
                widget.setAccessibilityLabel(description.as_deref());
            }
            (
                Widget::Button(widget),
                Control::Button {
                    enabled,
                    icon,
                    radio,
                    style: hints,
                    ..
                },
            ) => {
                widget.setRefusesFirstResponder(matches!(radio, Some((_, false))));
                if let Some(open) = node.control.expanded() {
                    widget.setAccessibilityExpanded(open);
                } else if widget.isAccessibilityExpanded() {
                    widget.setAccessibilityExpanded(false);
                }
                // SAFETY: AppKit owns the role constants and retains the numeric radio or toggle value.
                unsafe {
                    let toggled = node.control.toggled().filter(|_| radio.is_none());
                    widget.setAccessibilityRole(Some(match (radio, toggled) {
                        (Some(_), _) => NSAccessibilityRadioButtonRole,
                        (None, Some(_)) => NSAccessibilityCheckBoxRole,
                        (None, None) => NSAccessibilityButtonRole,
                    }));
                    widget.setAccessibilitySubrole(
                        toggled
                            .filter(|_| !node.control.is_checkbox())
                            .map(|_| NSAccessibilityToggleSubrole),
                    );
                    let value = radio
                        .map(|(_, selected)| selected)
                        .or(toggled)
                        .map(objc2_foundation::NSNumber::numberWithBool);
                    widget.setAccessibilityValue(value.as_deref().map(|v| v.as_ref()));
                }
                let (leading, trailing) = style::button_insets(hints.as_deref());
                let image = if let Some(bytes) = icon {
                    style::template(bytes)
                } else {
                    hints.as_ref().and_then(|style| {
                        if let Some(mark) = &style.row_mark {
                            return Some(style::mark(mark));
                        }
                        let bytes = style.svg?;
                        let template = style.text.foreground.is_some() && !style.preserve_svg_color;
                        let size =
                            style
                                .svg_size
                                .unwrap_or(if template { 16 } else { style.text.size });
                        let spacing = if style.icon_only {
                            0
                        } else {
                            style.svg_spacing
                        };
                        style::svg(bytes, template, size, spacing, leading)
                    })
                };
                let compact = image.is_some()
                    && (icon.is_some() || hints.as_ref().is_some_and(|s| s.icon_only));
                if compact {
                    widget.setTitle(&NSString::new());
                } else {
                    widget.setTitle(&name);
                }
                widget.setAlignment(if !compact && hints.as_ref().is_some_and(|s| s.leading) {
                    NSTextAlignment::Left
                } else {
                    NSTextAlignment::Center
                });
                widget.setImage(image.as_deref());
                widget.setImageHugsTitle(hints.as_ref().is_some_and(|s| s.centered && !s.leading));
                widget.setImagePosition(if compact {
                    NSCellImagePosition::ImageOnly
                } else if image.is_some() && hints.as_ref().is_some_and(|s| s.svg_above_title) {
                    NSCellImagePosition::ImageAbove
                } else if image.is_some() {
                    NSCellImagePosition::ImageLeft
                } else {
                    NSCellImagePosition::NoImage
                });
                widget.setBordered(image.is_none() && hints.is_none());
                let description = node.control.accessibility_label().map(NSString::from_str);
                let accessible = description.as_deref().unwrap_or(&name);
                widget.setToolTip((image.is_some() || description.is_some()).then_some(accessible));
                widget.setAccessibilityLabel(Some(accessible));
                if let Some(cell) = widget.cell() {
                    cell.setAccessibilityLabel(Some(accessible));
                }
                if let Some(text) = hints
                    .as_ref()
                    .map(|s| s.text)
                    .or_else(|| theme.map(|t| t.body))
                {
                    widget.setFont(Some(&style::font(text)));
                }
                widget.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
                let tint = hints
                    .as_ref()
                    .and_then(|s| s.text.foreground)
                    .or_else(|| image.as_ref().and_then(|_| theme?.secondary.foreground))
                    .map(style::color);
                widget.setContentTintColor(tint.as_deref());
                let accessory = hints.as_ref().and_then(|s| s.accessory);
                let subtitle = hints.as_ref().and_then(|s| s.button_subtitle.as_ref());
                if (leading > 0 || subtitle.is_some())
                    && image.is_none()
                    && hints.as_ref().is_some_and(|s| s.leading)
                {
                    let reserved = accessory.map_or(0, |(_, size)| size.saturating_add(4));
                    style::button_title(
                        widget,
                        leading,
                        trailing.saturating_add(reserved),
                        tint.as_deref(),
                        subtitle,
                    );
                }
                if let Some((bytes, size)) = accessory {
                    let accessory=self.accessory.get_or_insert_with(||{
                        // SAFETY: Accessory inherits the designated NSImageView initializer.
                        let icon:Retained<Accessory>=unsafe{
                            msg_send![super(Accessory::alloc(widget.mtm()).set_ivars(())),initWithFrame:NSRect::default()]
                        };
                        icon.setAccessibilityElement(false);
                        widget.addSubview(&icon);
                        icon
                    });
                    let side = f64::from(size);
                    let x = frame.size.width - f64::from(trailing) - side;
                    accessory.setFrame(NSRect::new(
                        NSPoint::new(x, (frame.size.height - side) * 0.5),
                        NSSize::new(side, side),
                    ));
                    let template = !hints.as_ref().is_some_and(|s| s.preserve_svg_color);
                    accessory.setImage(style::svg(bytes, template, size, 0, 0).as_deref());
                    accessory.setContentTintColor(tint.as_deref().filter(|_| template));
                } else if let Some(icon) = self.accessory.take() {
                    icon.removeFromSuperview();
                }
                if let Some((text, look)) = hints.as_ref().and_then(|s| s.trailing_caption.as_ref())
                {
                    let caption = self.caption.get_or_insert_with(|| {
                        // SAFETY: Caption inherits the designated NSTextField initializer.
                        let caption: Retained<Caption> = unsafe {
                            msg_send![super(Caption::alloc(widget.mtm()).set_ivars(())), initWithFrame: NSRect::default()]
                        };
                        caption.setEditable(false);
                        caption.setSelectable(false);
                        caption.setBordered(false);
                        caption.setBezeled(false);
                        caption.setDrawsBackground(false);
                        caption.setAccessibilityElement(false);
                        widget.addSubview(&caption);
                        caption
                    });
                    caption.setFont(Some(&style::font(*look)));
                    caption.setTextColor(look.foreground.map(style::color).as_deref());
                    caption.setStringValue(&NSString::from_str(text));
                    caption.sizeToFit();
                    let size = caption.frame().size;
                    caption.setFrame(NSRect::new(
                        NSPoint::new(
                            frame.size.width - f64::from(trailing) - size.width
                                + CAPTION_TEXT_INSET,
                            (frame.size.height - size.height) * 0.5,
                        ),
                        size,
                    ));
                } else if let Some(caption) = self.caption.take() {
                    caption.removeFromSuperview();
                }
                if let Some(stroke) = hints.as_ref().and_then(|s| s.border) {
                    widget.setWantsLayer(true);
                    if let Some(layer) = widget.layer() {
                        layer.setCornerRadius(f64::from(hints.as_ref().map_or(0, |s| s.radius)));
                        layer.setBorderColor(Some(&style::color(stroke).CGColor()));
                        layer.setBorderWidth(1.);
                    }
                } else if let Some(layer) = widget.layer() {
                    if layer.borderWidth() != 0. {
                        layer.setBorderWidth(0.);
                    }
                }
                widget.setEnabled(*enabled);
            }
            (
                Widget::Field(widget, wrapper, applied),
                Control::Field {
                    value,
                    plain,
                    style: hints,
                    ..
                },
            ) => {
                let enabled = node.control.is_enabled();
                if widget.isEnabled() != enabled {
                    if !enabled && widget.currentEditor().is_some() {
                        widget.abortEditing();
                    }
                    widget.setEnabled(enabled);
                }
                let restyle = restyled || *applied.borrow() != *hints;
                if restyle {
                    applied.borrow_mut().clone_from(hints);
                    let text = hints
                        .as_ref()
                        .map(|s| s.text)
                        .or_else(|| theme.map(|t| t.body))
                        .unwrap_or_default();
                    widget.setFont(Some(&style::font(text)));
                    let ink = text
                        .foreground
                        .or_else(|| theme.and_then(|t| t.body.foreground))
                        .map_or_else(NSColor::textColor, style::color);
                    widget.setTextColor(Some(&ink));
                    self.target
                        .ivars()
                        .field_caret
                        .set(hints.as_ref().and_then(|s| s.caret));
                    self.target
                        .ivars()
                        .field_selection
                        .set(hints.as_ref().and_then(|s| s.selection));
                    self.target.sync_caret(widget);
                }
                if let (Some(style), Some(wrapper)) = (hints, wrapper) {
                    if restyle || resized {
                        let (x, y) = style.text_padding.unwrap_or_default();
                        let (x, y) = (f64::from(x), f64::from(y));
                        let y = y.min(
                            ((frame.size.height - widget.intrinsicContentSize().height) / 2.)
                                .max(0.),
                        );
                        let inner = NSRect::new(
                            NSPoint::new(x, y),
                            NSSize::new(
                                (frame.size.width - 2. * x).max(0.),
                                (frame.size.height - 2. * y).max(0.),
                            ),
                        );
                        if widget.frame() != inner {
                            widget.setFrame(inner);
                        }
                        if let Some(layer) = wrapper.layer() {
                            let fill = style.fill.map(|color| style::color(color).CGColor());
                            layer.setBackgroundColor(fill.as_deref());
                            layer.setCornerRadius(style.radius.into());
                            layer.setMasksToBounds(style.radius != 0);
                            layer.setBorderWidth(if style.border.is_some() { 1. } else { 0. });
                            if let Some(stroke) = style.border {
                                layer.setBorderColor(Some(&style::color(stroke).CGColor()));
                            }
                        }
                    }
                } else if widget.isBezeled() == *plain {
                    widget.setBezeled(!*plain);
                    widget.setDrawsBackground(!*plain);
                }
                if restyle || widget.placeholderString().as_deref() != Some(&*name) {
                    if let Some(ink) = hints.as_ref().and_then(|s| s.placeholder).or_else(|| {
                        theme
                            .and_then(|t| t.secondary.foreground)
                            .filter(|_| *plain)
                    }) {
                        use objc2::AnyThread;
                        use objc2_foundation::{NSMutableAttributedString, NSRange};
                        let hint = NSMutableAttributedString::initWithString(
                            NSMutableAttributedString::alloc(),
                            &name,
                        );
                        // SAFETY: The color and font use their declared AppKit types.
                        // The range covers the entire UTF-16 placeholder.
                        unsafe {
                            if let Some(font) = widget.font() {
                                hint.addAttribute_value_range(
                                    NSFontAttributeName,
                                    &font,
                                    NSRange::new(0, name.length()),
                                );
                            }
                            hint.addAttribute_value_range(
                                NSForegroundColorAttributeName,
                                &style::color(ink),
                                NSRange::new(0, name.length()),
                            );
                        }
                        widget.setPlaceholderAttributedString(Some(&hint));
                    } else {
                        widget.setPlaceholderString(Some(&name));
                    }
                }
                let description = node.control.accessibility_label().map(NSString::from_str);
                widget.setAccessibilityLabel(Some(description.as_deref().unwrap_or(&name)));
                if let Some(clear) = node.control.secure_clear() {
                    if self.target.ivars().secure.replace(Some(clear)) != Some(clear) {
                        widget.setStringValue(&NSString::new());
                        if let Some(editor) = widget.currentEditor() {
                            editor.setString(&NSString::new());
                            if let Some(undo) = editor.undoManager() {
                                undo.removeAllActions();
                            }
                        }
                    }
                } else if widget.stringValue().to_string() != *value {
                    widget.setStringValue(&NSString::from_str(value));
                }
            }
            (
                Widget::List(scroll, table),
                Control::List {
                    rows,
                    viewport,
                    wrap,
                    transfer,
                    ..
                },
            ) => {
                self.target.ivars().transfer.set(transfer.is_some());
                let within = transfer.as_ref().is_some_and(|t| t.within);
                self.target.ivars().within.set(within);
                if resized || fills_changed {
                    let b = node.bounds;
                    let header = fills
                        .iter()
                        .filter(|fill| fill.header_of == Some(node.key))
                        .map(|fill| crate::Background {
                            bounds: crate::Rect {
                                x: fill.bounds.x - b.x,
                                y: fill.bounds.y - b.y,
                                ..fill.bounds
                            },
                            header_of: None,
                            ..*fill
                        })
                        .collect::<Vec<_>>();
                    if *self.target.ivars().header_fills.borrow() != header {
                        self.target.ivars().header_fills.replace(header);
                        NSView::setNeedsDisplay(table, true);
                    }
                    let painted = fills.iter().rev().any(|fill| {
                        let r = fill.bounds;
                        fill.header_of.is_none()
                            && fill.scroll == node.scroll
                            && r.x <= b.x
                            && r.y <= b.y
                            && r.x + r.width >= b.x + b.width
                            && r.y + r.height >= b.y + b.height
                    });
                    if scroll.drawsBackground() == painted {
                        scroll.setDrawsBackground(!painted);
                        let color = if painted {
                            NSColor::clearColor()
                        } else {
                            scroll.backgroundColor()
                        };
                        table.setBackgroundColor(&color);
                        table.setUsesAlternatingRowBackgroundColors(
                            !painted && theme.is_none() && !rows.has_details(),
                        );
                    }
                }
                self.target.ivars().wrap.set(*wrap);
                table.setAccessibilityLabel(Some(&name));
                if resized {
                    table.sizeLastColumnToFit();
                }
                let changed = restyled || !self.target.ivars().rows.borrow().same_snapshot(rows);
                let refreshing = changed
                    && viewport.as_ref().is_some_and(|v| v.above.is_some())
                    && rows.shares_rows_with(&self.target.ivars().rows.borrow());
                let anchor = refreshing
                    .then(|| self.target.row_anchor(table, rows))
                    .flatten();
                let template = rows.cell_height().filter(|_| theme.is_some());
                if changed {
                    let height = if let Some(height) = template {
                        f64::from(height)
                    } else if rows.has_details() {
                        68.
                    } else if rows.check_style.is_some() {
                        f64::from(crate::Rows::CHECK_ROW_HEIGHT) - table.intercellSpacing().height
                    } else {
                        28.
                    };
                    let spacing = if rows.has_cards() { 0. } else { 2. };
                    if table.intercellSpacing().height != spacing {
                        table.setIntercellSpacing(NSSize::new(0., spacing));
                    }
                    let height_changed = table.rowHeight() != height;
                    if height_changed {
                        table.setRowHeight(height);
                        table.setUsesAlternatingRowBackgroundColors(
                            theme.is_none() && scroll.drawsBackground() && !rows.has_details(),
                        );
                    }
                    self.target
                        .sync_rows(table, rows, height_changed || restyled);
                }
                Self::select(
                    table,
                    rows,
                    node.selected,
                    changed,
                    node.preserve_scroll || refreshing,
                );
                if let Some(anchor) = anchor {
                    self.target.restore_anchor(table, anchor);
                }
            }
            _ => unreachable!("control kind changed without remount"),
        }
    }
}
