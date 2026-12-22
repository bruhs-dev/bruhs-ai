use super::{
    send,
    style::{color, font},
    Event,
};
use crate::{Control, Input, Key, Node, Role, Rows, TextSnapshot, Theme};
use objc2::{
    define_class, msg_send, rc::Retained, runtime::ProtocolObject, sel, DefinedClass,
    MainThreadOnly, Message,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{MainThreadMarker, NSIndexPath, NSObject, NSObjectProtocol, NSString};
use objc2_foundation::{NSArray, NSRange, NSValue};
use objc2_ui_kit::*;
use std::cell::{Cell, RefCell};
mod anchors;
mod copy;
mod field;
mod jump;
mod snippets;

fn transcript_button(button: &UIButton) {
    let mtm = button.mtm();
    button.setIsAccessibilityElement(true, mtm);
    // SAFETY: UIKit's button trait lives for the process.
    let role = unsafe { UIAccessibilityTraitButton };
    button.setAccessibilityTraits(button.accessibilityTraits(mtm) | role, mtm);
}

fn padding(
    v: &UITextView,
    style: Option<&crate::ControlStyle>,
    buttons: bool,
    first_before: u16,
) -> (f64, f64) {
    let (x, y) = style.and_then(|s| s.text_padding).unwrap_or((5, 8));
    let (x, y) = (f64::from(x), f64::from(y));
    let container = v.textContainer();
    if container.lineFragmentPadding() != x {
        container.setLineFragmentPadding(x);
    }
    let insets = UIEdgeInsets {
        left: 0.,
        right: 0.,
        top: y + f64::from(first_before),
        bottom: if buttons && v.bounds().size.height < 120. {
            0.
        } else if buttons {
            y.max(24.)
        } else {
            y
        },
    };
    if v.textContainerInset() != insets {
        v.setTextContainerInset(insets);
    }
    (x, y)
}

struct State {
    key: Key,
    rows: RefCell<Rows>,
    shows_selection: Cell<bool>,
    jump: RefCell<Option<jump::Jump>>,
    commands: super::editor::Commands,
    theme: Cell<Option<Theme>>,
    secure: Cell<Option<u64>>,
}

fn focus_changed() {
    dispatch2::DispatchQueue::main().exec_async(|| {
        send(Event::Focus);
    });
}

define_class!(
    // SAFETY: Each mounted control retains one delegate on the main thread.
    #[unsafe(super=NSObject)]
    #[thread_kind=MainThreadOnly]
    #[name="PeelUIKitControl"]
    #[ivars=State]
    struct Target;

    // SAFETY: Inherited NSObject protocol implementation.
    unsafe impl NSObjectProtocol for Target {}
    // SAFETY: The main-thread delegate only updates its own button.
    unsafe impl UIScrollViewDelegate for Target {
        #[unsafe(method(scrollViewDidScroll:))]
        fn did_scroll(&self,view:&UIScrollView) {
            self.position_jump(view);
        }
    }
    // SAFETY: UITextView invokes editing callbacks only on editable controls.
    unsafe impl UITextViewDelegate for Target {
        #[unsafe(method(textView:shouldChangeTextInRange:replacementText:))]
        fn single(&self, view: &UITextView, range: NSRange, text: &NSString) -> bool {
            self.ivars().commands.should_change(self.ivars().key, view, range, text)
        }

        #[unsafe(method(textView:shouldChangeTextInRanges:replacementText:))]
        fn multiple(&self, view: &UITextView, ranges: &NSArray<NSValue>, text: &NSString) -> bool {
            ranges.count() != 1 || {
                // SAFETY: UIKit supplies NSValue instances containing NSRange for this delegate method.
                let range = unsafe { ranges.objectAtIndex(0).rangeValue() };
                self.ivars().commands.should_change(self.ivars().key, view, range, text)
            }
        }

        #[unsafe(method(textViewDidChange:))]
        fn edit(&self, editor: &UITextView) {
            super::send_edit(self.ivars().key, editor, editor.text().to_string());
        }

        #[unsafe(method(textViewDidBeginEditing:))]
        fn began(&self, _: &UITextView) {
            focus_changed();
        }

        #[unsafe(method(textViewDidEndEditing:))]
        fn ended(&self, _: &UITextView) {
            focus_changed();
        }
    }
    // SAFETY: UITextField calls this on the main thread before committing Return.
    unsafe impl UITextFieldDelegate for Target {
        #[unsafe(method(textFieldShouldReturn:))]
        fn activate(&self, field:&UITextField)->bool {
            field.markedTextRange().is_some() || !send(Event::Input(self.ivars().key,Input::Activate))
        }

        #[unsafe(method(textFieldDidBeginEditing:))]
        fn field_began(&self, _: &UITextField) {
            focus_changed();
        }

        #[unsafe(method(textFieldDidEndEditing:))]
        fn field_ended(&self, _: &UITextField) {
            focus_changed();
        }
    }
    // SAFETY: The data source owns a snapshot for the full reload and draw.
    unsafe impl UITableViewDataSource for Target {
        #[unsafe(method(tableView:numberOfRowsInSection:))]
        fn count(&self,_:&UITableView,_:isize)->isize{
            isize::try_from(self.ivars().rows.borrow().items().len()).expect("table row count")
        }
        #[unsafe(method_id(tableView:cellForRowAtIndexPath:))]
        fn cell(&self,table:&UITableView, path:&NSIndexPath)->Retained<UITableViewCell> {
            self.render_cell(table, path)
        }
    }
    // SAFETY: Resolve the index against the displayed snapshot before dispatch.
    unsafe impl UITableViewDelegate for Target {
        #[unsafe(method(tableView:heightForRowAtIndexPath:))]
        fn height(&self,table:&UITableView,path:&NSIndexPath) -> f64 {
            if let Ok(index) = usize::try_from(path.row()) {
                let rows = self.ivars().rows.borrow();
                if self.ivars().theme.get().is_some() {
                    if let Some(height) = rows.cell_height_at(index) {
                        return rows.scaled_cell_height(height,super::text_scale());
                    }
                }
                if rows.disclosure_at(index).is_some() {
                    return rows.disclosure_style().map_or(44., |style| f64::from(style.row_height()));
                }
            }
            table.rowHeight()
        }
        #[unsafe(method_id(tableView:willSelectRowAtIndexPath:))]
        fn will_select(&self,_:&UITableView,path:&NSIndexPath) -> Option<Retained<NSIndexPath>> {
            self.selectable_id(path).map(|_| path.retain())
        }
        #[unsafe(method(tableView:didSelectRowAtIndexPath:))]
        fn select(&self,_:&UITableView,path:&NSIndexPath) {
            if let Some(id) = self.selectable_id(path) {
                send(Event::Input(self.ivars().key, Input::Open(id)));
            }
        }
    }
    impl Target {
        #[unsafe(method(peelDivider:))]
        fn divider(&self, pan: &UIPanGestureRecognizer) {
            use crate::DividerEvent::*;
            let emit = |event| send(Event::Input(self.ivars().key, Input::Divider(event)));
            let state = pan.state();
            if state == UIGestureRecognizerState::Began {
                emit(Press(0));
            }
            if matches!(state, UIGestureRecognizerState::Began | UIGestureRecognizerState::Changed | UIGestureRecognizerState::Ended) {
                #[expect(clippy::cast_possible_truncation,reason="Round logical points and saturate at the supported coordinate limits")]
                let dx = pan.translationInView(None).x.round() as i32;
                emit(Move(dx));
                if state == UIGestureRecognizerState::Ended {
                    emit(Release);
                }
            } else {
                emit(Cancel);
            }
        }
        #[unsafe(method(peelScrollToEnd:))]
        fn scroll_to_end(&self,button:&UIButton) {
            let Some(view) = button.superview().and_then(|v| v.downcast::<UITextView>().ok()) else { return };
            let bottom = (view.contentSize().height - view.bounds().size.height).max(0.);
            view.setContentOffset(CGPoint::new(0., bottom));
        }
        #[unsafe(method(peelTextPress:))]
        fn text_press(&self, button:&UIButton) {
            if let Ok(id) = u64::try_from(button.tag()) {
                send(Event::Input(self.ivars().key, Input::Open(id)));
            }
        }
        #[unsafe(method(peelCheck:))]
        fn check(&self, button: &UIButton) {
            let id = u64::from_ne_bytes(button.tag().to_ne_bytes());
            send(Event::Input(self.ivars().key, Input::Check(id, !button.isSelected())));
        }
        #[unsafe(method(peelPress:))]
        fn press(&self,_:&UIButton) {send(Event::Input(self.ivars().key,Input::Activate));}
        #[unsafe(method(peelChange:))]
        fn change(&self,field:&UITextField) {
            let value=field.text().map(|s|s.to_string()).unwrap_or_default();
            let input=if self.ivars().secure.get().is_some() {Input::Secret(crate::SecretText::new(value))} else {Input::Edit(value)};
            send(Event::Input(self.ivars().key,input));
        }
    }
);

impl Target {
    fn selectable_id(&self, path: &NSIndexPath) -> Option<u64> {
        let index = usize::try_from(path.row()).ok()?;
        let rows = self.ivars().rows.borrow();
        let item = rows.items().get(index)?;
        (!item.heading).then_some(item.id)
    }

    fn render_header(
        &self,
        table: &UITableView,
        item: &crate::Item,
        style: Option<crate::DisclosureStyle>,
        theme: Theme,
    ) -> Retained<UITableViewCell> {
        let key = NSString::from_str("PeelHeaderRow");
        let cell = table
            .dequeueReusableCellWithIdentifier(&key)
            .unwrap_or_else(|| {
                UITableViewCell::initWithStyle_reuseIdentifier(
                    UITableViewCell::alloc(self.mtm()),
                    UITableViewCellStyle::Default,
                    Some(&key),
                )
            });
        let content = cell.defaultContentConfiguration();
        content.setText(Some(&NSString::from_str(&item.primary_text())));
        let text = style.map_or(theme.secondary, |style| style.label);
        content.textProperties().setFont(&font(text));
        if let Some(ink) = text.foreground {
            content.textProperties().setColor(&color(ink));
        }
        cell.setBackgroundColor(Some(&color(theme.surface)));
        cell.setSelectionStyle(UITableViewCellSelectionStyle::None);
        cell.setAccessoryView(None);
        cell.setContentConfiguration(Some(ProtocolObject::from_ref(&*content)));
        super::cells::accessibility(&cell, item);
        cell
    }

    fn render_cell(&self, table: &UITableView, path: &NSIndexPath) -> Retained<UITableViewCell> {
        if let (Some(theme), Ok(index)) = (self.ivars().theme.get(), usize::try_from(path.row())) {
            let rows = self.ivars().rows.borrow();
            if let (Some(layout), Some(height)) =
                (rows.cell(index, theme), rows.cell_height_at(index))
            {
                return super::cells::render(
                    table,
                    layout,
                    &rows.items()[index],
                    theme,
                    rows.scaled_cell_height(height, super::text_scale()),
                    self.ivars().shows_selection.get(),
                    rows.selection_style(),
                );
            }
            if rows.items().get(index).is_some_and(crate::Item::is_header) {
                return self.render_header(
                    table,
                    &rows.items()[index],
                    rows.disclosure_style(),
                    theme,
                );
            }
        }
        let key = NSString::from_str("PeelRow");
        let cell = table
            .dequeueReusableCellWithIdentifier(&key)
            .unwrap_or_else(|| {
                UITableViewCell::initWithStyle_reuseIdentifier(
                    UITableViewCell::alloc(self.mtm()),
                    UITableViewCellStyle::Default,
                    Some(&key),
                )
            });
        let content = cell.defaultContentConfiguration();
        let rows = self.ivars().rows.borrow();
        if let Some(item) = usize::try_from(path.row())
            .ok()
            .and_then(|n| rows.items().get(n))
        {
            content.setText(Some(&NSString::from_str(&item.title_with_note())));
            if let Some(checked) = item.checked {
                let button = cell
                    .accessoryView()
                    .and_then(|v| v.downcast::<UIButton>().ok())
                    .unwrap_or_else(|| {
                        let button = UIButton::buttonWithType(UIButtonType::Custom, self.mtm());
                        button.setFrame(CGRect::new(CGPoint::new(0., 0.), CGSize::new(44., 44.)));
                        button.setTitle_forState(
                            Some(&NSString::from_str("☐")),
                            UIControlState::Normal,
                        );
                        button.setTitle_forState(
                            Some(&NSString::from_str("☑")),
                            UIControlState::Selected,
                        );
                        button.setTitleColor_forState(
                            Some(&UIColor::labelColor()),
                            UIControlState::Normal,
                        );
                        // SAFETY: Each list retains its delegate, which implements peelCheck:.
                        unsafe {
                            button.addTarget_action_forControlEvents(
                                Some(self),
                                sel!(peelCheck:),
                                UIControlEvents::TouchUpInside,
                            )
                        };
                        cell.setAccessoryView(Some(&button));
                        button
                    });
                button.setTag(isize::from_ne_bytes(item.id.to_ne_bytes()));
                button.setAccessibilityLabel(Some(&NSString::from_str(&item.label)), self.mtm());
                button.setSelected(checked);
            } else {
                cell.setAccessoryView(None);
            }
            if let Some(detail) = item.secondary_text() {
                content.setSecondaryText(Some(&NSString::from_str(&detail)));
            }
        }
        if let Some(t) = self.ivars().theme.get() {
            content.textProperties().setFont(&font(t.body));
            if let Some(ink) = t.body.foreground {
                content.textProperties().setColor(&color(ink));
            }
            content
                .secondaryTextProperties()
                .setFont(&font(t.secondary));
            if let Some(ink) = t.secondary.foreground {
                content.secondaryTextProperties().setColor(&color(ink));
            }
            cell.setBackgroundColor(Some(&color(t.surface)));
            let selected = cell
                .selectedBackgroundView()
                .unwrap_or_else(|| UIView::new(self.mtm()));
            selected.setBackgroundColor(Some(&color(t.selection)));
            cell.setSelectedBackgroundView(Some(&selected));
        }
        cell.setContentConfiguration(Some(ProtocolObject::from_ref(&*content)));
        cell
    }
}

define_class!(
    // SAFETY: UIKit constructs the base text system on the main thread. Keep
    // the command target alive for the full lifetime of the editing session.
    #[unsafe(super=UITextView)]
    #[name="PeelDraftView"]
    #[ivars=Retained<Target>]
    struct DraftView;

    impl DraftView {
        #[unsafe(method(insertText:))]
        fn insert(&self, text: &NSString) {
            if self.forward_insertion(text) {
                // SAFETY: Forward ordinary and composing input to UITextView unchanged.
                let _: () = unsafe { msg_send![super(self), insertText: text] };
            }
        }
    }
);

impl DraftView {
    fn forward_insertion(&self, text: &NSString) -> bool {
        if text.length() != 1 {
            return true;
        }
        let Some(selection) = self.selectedTextRange() else {
            return true;
        };
        let start = self.beginningOfDocument();
        let Ok(location) =
            usize::try_from(self.offsetFromPosition_toPosition(&start, &selection.start()))
        else {
            return true;
        };
        let Ok(length) = usize::try_from(
            self.offsetFromPosition_toPosition(&selection.start(), &selection.end()),
        ) else {
            return true;
        };
        let state = self.ivars().ivars();
        state
            .commands
            .should_change(state.key, self, NSRange::new(location, length), text)
    }
}

enum Widget {
    Image(Retained<UIImageView>),
    Label(Retained<UILabel>),
    Button(Retained<UIButton>, Option<crate::ButtonBinding>),
    Field(Retained<field::Field>),
    List(Retained<UITableView>),
    Editor(Retained<UITextView>, u64, Retained<UILabel>),
    Document(
        Retained<UITextView>,
        RefCell<Option<TextSnapshot>>,
        Box<anchors::Anchors>,
    ),
    Divider(Retained<UIView>),
    Canvas(Retained<UIView>),
    Drawing(Retained<super::drawing::Canvas>),
    Group(Retained<UIView>),
}
pub(super) struct Mounted {
    target: Retained<Target>,
    role: Role,
    styled: bool,
    widget: Widget,
}
impl Mounted {
    pub fn matches<A>(&self, control: &Control<A>) -> bool {
        match (&self.widget, control) {
            (Widget::Image(_), Control::Label { style, .. }) => {
                style.as_ref().is_some_and(|s| s.image.is_some())
            }
            (Widget::Label(_), Control::Label { style, rich, .. }) => {
                self.styled == (style.is_some() || rich.is_some())
                    && style.as_ref().is_none_or(|s| s.image.is_none())
            }
            (Widget::Button(_, current), Control::Button { style, binding, .. }) => {
                self.styled == style.is_some() && current == binding
            }
            (Widget::Editor(_, id, _), Control::Editor { document_id, .. }) => id == document_id,
            (Widget::Document(_, shown, _), Control::Document { text, .. }) => shown
                .borrow()
                .as_ref()
                .is_none_or(|old| text.same_document(old) || text.same_text(old)),
            (Widget::Field(_), Control::Field { .. }) => {
                self.target.ivars().secure.get().is_some() == control.is_secure()
            }
            (Widget::Drawing(_) | Widget::Canvas(_), Control::Canvas { drawing, .. }) => {
                drawing.is_some() == matches!(self.widget, Widget::Drawing(_))
            }
            _ => self.role == control.role(),
        }
    }
    pub fn view(&self) -> &UIView {
        match &self.widget {
            Widget::Label(v) => v,
            Widget::Image(v) => v,
            Widget::Button(v, _) => v,
            Widget::Field(v) => v,
            Widget::List(v) => v,
            Widget::Drawing(v) => v,
            Widget::Document(v, ..) | Widget::Editor(v, ..) => v,
            Widget::Divider(v) | Widget::Canvas(v) | Widget::Group(v) => v,
        }
    }
    pub fn new<A>(mtm: MainThreadMarker, key: Key, control: &Control<A>) -> Self {
        let this = Target::alloc(mtm).set_ivars(State {
            key,
            rows: RefCell::default(),
            shows_selection: Cell::new(false),
            jump: RefCell::default(),
            commands: super::editor::Commands::default(),
            theme: Cell::new(None),
            secure: Cell::new(control.secure_clear()),
        });
        // SAFETY: Initialize the NSObject subclass with its declared ivars.
        let target: Retained<Target> = unsafe { msg_send![super(this), init] };
        let widget = match control {
            Control::Label {
                style: Some(style), ..
            } if style.image.is_some() => {
                let v = UIImageView::new(mtm);
                v.setContentMode(UIViewContentMode::ScaleAspectFit);
                Widget::Image(v)
            }
            Control::Label { .. } => Widget::Label(UILabel::new(mtm)),
            Control::Button { binding, .. } => {
                let view = UIButton::buttonWithType(UIButtonType::System, mtm);
                // SAFETY: Target implements peelPress: and is retained while the button is mounted.
                unsafe {
                    view.addTarget_action_forControlEvents(
                        Some(&target),
                        sel!(peelPress:),
                        UIControlEvents::TouchUpInside,
                    )
                };
                Widget::Button(view, binding.clone())
            }
            Control::Field { .. } => {
                let view = field::Field::create(mtm, key);
                if control.is_secure() {
                    view.setSecureTextEntry(true);
                    view.setAutocorrectionType(UITextAutocorrectionType::No);
                    view.setAutocapitalizationType(UITextAutocapitalizationType::None);
                }
                view.setDelegate(Some(ProtocolObject::from_ref(&*target)));
                // SAFETY: peelChange: is registered on the retained target for UITextField.
                unsafe {
                    view.addTarget_action_forControlEvents(
                        Some(&target),
                        sel!(peelChange:),
                        UIControlEvents::EditingChanged,
                    )
                };
                Widget::Field(view)
            }
            Control::Editor { document_id, .. } => {
                let this = DraftView::alloc(mtm).set_ivars(target.clone());
                // SAFETY: The subclass inherits UITextView's default initializer.
                let draft: Retained<DraftView> = unsafe { msg_send![super(this), init] };
                let view = draft.into_super();
                // SAFETY: The delegate is retained alongside the view, on the main thread.
                unsafe { view.setDelegate(Some(ProtocolObject::from_ref(&*target))) };
                let hint = UILabel::new(mtm);
                hint.setUserInteractionEnabled(false);
                hint.setIsAccessibilityElement(false, mtm);
                hint.setHidden(true);
                view.addSubview(&hint);
                Widget::Editor(view, *document_id, hint)
            }
            Control::List { .. } => {
                let view = UITableView::new(mtm);
                view.setRowHeight(44.);
                view.setDataSource(Some(ProtocolObject::from_ref(&*target)));
                // SAFETY: The delegate remains live until the table is detached.
                unsafe { view.setDelegate(Some(ProtocolObject::from_ref(&*target))) };
                Widget::List(view)
            }
            Control::Document { .. } => {
                let view = copy::DocumentView::create(mtm);
                // SAFETY: Mounted retains the delegate while the document is live.
                unsafe { view.setDelegate(Some(ProtocolObject::from_ref(&*target))) };
                view.setEditable(false);
                view.setSelectable(true);
                Widget::Document(view, RefCell::default(), Box::default())
            }
            Control::Divider { .. } => {
                let view = UIView::new(mtm);
                // SAFETY: Target implements peelDivider: and lives with the recognizer's view.
                let pan = unsafe {
                    UIPanGestureRecognizer::initWithTarget_action(
                        UIPanGestureRecognizer::alloc(mtm),
                        Some(&target),
                        Some(sel!(peelDivider:)),
                    )
                };
                view.addGestureRecognizer(&pan);
                Widget::Divider(view)
            }
            Control::Canvas {
                drawing: Some(_), ..
            } => Widget::Drawing(super::drawing::Canvas::new_view(mtm, key)),
            Control::Canvas { .. } => Widget::Canvas(UIView::new(mtm)),
            Control::Group(_) => Widget::Group(super::groups::view(mtm)),
        };
        let mounted = Self {
            target,
            role: control.role(),
            styled: matches!(
                control,
                Control::Button { style: Some(_), .. }
                    | Control::Label { style: Some(_), .. }
                    | Control::Label { rich: Some(_), .. }
            ),
            widget,
        };
        mounted
            .view()
            .setAccessibilityIdentifier(Some(&NSString::from_str(key)));
        mounted
    }
    pub fn suspend(&self, id: &crate::DocumentId) -> Option<super::style::Suspended> {
        let Widget::Document(view, shown, _) = &self.widget else {
            return None;
        };
        let shown = shown.borrow();
        let text = shown.as_ref()?;
        id.same(&text.identity())
            .then(|| super::style::Suspended::detach(view, text))
    }
    pub fn sync<A>(
        &self,
        node: &Node<A>,
        offset: CGPoint,
        theme: Option<Theme>,
        rescale: bool,
        returning: Option<&super::style::Suspended>,
    ) {
        let b = node.bounds;
        let bounds = CGRect::new(
            CGPoint::new(b.x + offset.x, b.y + offset.y),
            CGSize::new(b.width, b.height),
        );
        let view = self.view();
        let resized = view.frame().size.width != bounds.size.width;
        let size_changed = view.frame().size != bounds.size;
        let follow_resize = match (&self.widget, &node.control) {
            (Widget::Document(v, shown, _), Control::Document { text, style, .. })
                if view.frame().size.height != bounds.size.height && !text.starts_at_top() =>
            {
                shown
                    .borrow()
                    .as_ref()
                    .is_some_and(|old| text.appended_since(old).is_some())
                    && super::style::follows_end(v, style.as_deref())
            }
            _ => false,
        };
        if view.frame() != bounds {
            view.setFrame(bounds);
        }
        let previous = self.target.ivars().theme.replace(theme);
        let restyle = rescale || previous != theme;
        if restyle {
            if let Some(t) = theme {
                if let Widget::Editor(v, ..) = &self.widget {
                    v.setTextColor(t.body.foreground.map(color).as_deref());
                    v.setFont(Some(&font(t.body)));
                }
                if !matches!(
                    node.control,
                    Control::Divider { .. }
                        | Control::Label { .. }
                        | Control::Button { .. }
                        | Control::Group(_)
                ) {
                    self.view().setBackgroundColor(Some(&color(t.surface)));
                }
            }
        }
        let name = NSString::from_str(node.control.name());
        if !matches!(
            node.control,
            Control::List { .. } | Control::Document { .. }
        ) {
            let alternate = node.control.accessibility_label().map(NSString::from_str);
            view.setAccessibilityLabel(Some(alternate.as_deref().unwrap_or(&name)), view.mtm());
        }
        if let Control::Label { heading, .. } = &node.control {
            // SAFETY: UIKit's accessibility traits are process-lifetime constants.
            let (header, text) =
                unsafe { (UIAccessibilityTraitHeader, UIAccessibilityTraitStaticText) };
            view.setIsAccessibilityElement(!node.control.name().is_empty(), view.mtm());
            view.setAccessibilityTraits(if *heading { header | text } else { text }, view.mtm());
        }
        if let Widget::Button(v, _) = &self.widget {
            v.setIsAccessibilityElement(true, v.mtm());
            // SAFETY: UIKit's trait constants live for the process.
            let (button, selected) =
                unsafe { (UIAccessibilityTraitButton, UIAccessibilityTraitSelected) };
            super::cells::set_expansion(v, node.control.expanded());
            let traits = v.accessibilityTraits(v.mtm());
            let next = match node.control.toggled() {
                Some(true) => button | selected,
                Some(false) => button,
                None => (traits | button) & !selected,
            };
            if next != traits {
                v.setAccessibilityTraits(next, v.mtm());
            }
        }
        match (&self.widget, &node.control) {
            (
                Widget::Image(v),
                Control::Label {
                    style: Some(style), ..
                },
            ) => {
                let image = style.image.and_then(super::style::image);
                if let Some(ink) = style.text.foreground {
                    let template = image
                        .map(|i| i.imageWithRenderingMode(UIImageRenderingMode::AlwaysTemplate));
                    v.setImage(template.as_deref());
                    // SAFETY: UIImageView retains the color for template rendering.
                    unsafe { v.setTintColor(Some(&color(ink))) };
                } else {
                    v.setImage(image.as_deref());
                }
            }
            (Widget::Label(v), Control::Label { style, rich, .. }) if self.styled => {
                super::style::label(
                    v,
                    &name,
                    rich.as_ref(),
                    style.as_deref().unwrap_or(&Default::default()),
                    theme,
                );
            }
            (Widget::Label(v), Control::Label { heading, .. }) => {
                v.setText(Some(&name));
                if let Some(t) = theme {
                    let style = if *heading { t.heading } else { t.body };
                    // SAFETY: The label receives live, non-null font and color objects.
                    unsafe {
                        v.setFont(Some(&font(style)));
                        if let Some(c) = style.foreground {
                            v.setTextColor(Some(&color(c)));
                        }
                    }
                }
            }
            (
                Widget::Button(v, _),
                Control::Button {
                    enabled,
                    style: Some(style),
                    title,
                    ..
                },
            ) => {
                super::style::button(v, title, style);
                v.setEnabled(*enabled);
            }
            (Widget::Button(v, _), Control::Button { enabled, .. }) => {
                v.setTitle_forState(Some(&name), UIControlState::Normal);
                v.setEnabled(*enabled);
            }
            (
                Widget::Field(v),
                Control::Field {
                    value,
                    target,
                    cancel,
                    style,
                    ..
                },
            ) => {
                v.bind(target.is_some(), cancel.is_some());
                v.setEnabled(node.control.is_enabled());
                v.appearance(&name, style.as_deref(), theme, restyle);
                if let Some(clear) = node.control.secure_clear() {
                    if self.target.ivars().secure.replace(Some(clear)) != Some(clear) {
                        v.setText(None);
                        if let Some(undo) = v.undoManager() {
                            undo.removeAllActions();
                        }
                    }
                    let masked = !node.control.secure_shown();
                    if v.isSecureTextEntry() != masked {
                        v.setSecureTextEntry(masked);
                        if masked {
                            let typed = v.text();
                            v.setText(Some(&NSString::new()));
                            v.setText(typed.as_deref());
                        }
                    }
                } else if v.markedTextRange().is_none()
                    && v.text().map(|s| s.to_string()).unwrap_or_default() != *value
                {
                    v.setText(Some(&NSString::from_str(value)));
                }
            }
            (
                Widget::Editor(v, _, hint),
                Control::Editor {
                    value,
                    command,
                    style,
                    ..
                },
            ) => {
                self.target.ivars().commands.handler.set(*command);
                let (x, y) = padding(v, style.as_deref(), false, 0);
                if v.markedTextRange().is_none() && v.text().to_string() != *value {
                    v.setText(Some(&NSString::from_str(value)));
                }
                hint.setHidden(
                    style.is_none() || !value.is_empty() || v.markedTextRange().is_some(),
                );
                if let Some(style) = style {
                    super::style::surface(v, style);
                    let face = font(style.text);
                    if v.markedTextRange().is_none() {
                        v.setFont(Some(&face));
                        v.setTextColor(style.text.foreground.map(color).as_deref());
                    }
                    if value.is_empty() {
                        // SAFETY: UIKit retains the live font and colors. Measure
                        // the same face used by this editor on the main thread.
                        unsafe {
                            hint.setFont(Some(&face));
                            hint.setText(Some(&name));
                            hint.setTextColor(
                                theme
                                    .and_then(|t| t.secondary.foreground)
                                    .map(color)
                                    .as_deref(),
                            );
                            hint.setFrame(CGRect::new(
                                CGPoint::new(x, y),
                                CGSize::new((b.width - 2. * x).max(0.), face.lineHeight().ceil()),
                            ));
                        }
                    }
                } else if let Some(t) = theme {
                    v.setBackgroundColor(Some(&color(t.surface)));
                    v.layer().setCornerRadius(0.);
                }
                super::editor::reveal_caret_after_resize(v, size_changed);
                v.setClipsToBounds(true);
            }
            (Widget::List(v), Control::List { rows, active, .. }) => {
                let changed = self
                    .target
                    .ivars()
                    .shows_selection
                    .replace(active.is_some())
                    != active.is_some();
                let custom = rows.cell_height().filter(|_| theme.is_some());
                if changed
                    || restyle
                    || resized
                    || !self.target.ivars().rows.borrow().same_snapshot(rows)
                {
                    v.setRowHeight(
                        custom.map_or(if rows.has_details() { 70. } else { 44. }, |height| {
                            rows.scaled_cell_height(height, super::text_scale())
                        }),
                    );
                    v.setSeparatorStyle(if custom.is_some() {
                        UITableViewCellSeparatorStyle::None
                    } else {
                        UITableViewCellSeparatorStyle::SingleLine
                    });
                    if let Some(t) = theme {
                        v.setBackgroundColor(Some(&color(if custom.is_some() {
                            t.window
                        } else {
                            t.surface
                        })));
                    }
                    self.target.ivars().rows.replace(rows.clone());
                    v.reloadData();
                }
                if custom.is_some() && active.is_none() {
                    return;
                }
                let path = node
                    .selected
                    .and_then(|id| rows.position(id))
                    .and_then(|i| isize::try_from(i).ok())
                    .map(|row| NSIndexPath::indexPathForRow_inSection(row, 0));
                v.selectRowAtIndexPath_animated_scrollPosition(
                    path.as_deref(),
                    false,
                    UITableViewScrollPosition::None,
                );
            }
            (
                Widget::Document(v, shown, buttons),
                Control::Document {
                    text,
                    header_height,
                    style,
                    actions,
                    reveals,
                    ..
                },
            ) => {
                copy::set_reveals(v, reveals);
                if let Some(style) = style {
                    super::style::surface(v, style);
                } else if let Some(t) = theme {
                    v.setBackgroundColor(Some(&color(t.surface)));
                    v.layer().setCornerRadius(0.);
                }
                v.setClipsToBounds(true);
                let before = text
                    .suffix_runs(0)
                    .first()
                    .and_then(|r| r.paragraph)
                    .map_or(0, |paragraph| paragraph.before);
                let history_anchor = shown
                    .borrow()
                    .as_ref()
                    .filter(|old| {
                        text.starts_at_top()
                            && text.utf16_len() > old.utf16_len()
                            && text.same_document(old)
                    })
                    .filter(|_| {
                        (style.as_ref().is_some_and(|s| s.scroll_to_end.is_some())
                            && v.contentOffset().y > 1.)
                            || v.selectedTextRange().is_some_and(|s| !s.isEmpty())
                    })
                    .map(|old| super::style::Suspended::capture(v, old));
                let old_top = v.textContainerInset().top;
                padding(
                    v,
                    style.as_deref(),
                    !actions.is_empty(),
                    before.saturating_add(*header_height),
                );
                let shifted = old_top != v.textContainerInset().top;
                let changed = shown.borrow().as_ref().is_none_or(|old| {
                    text.appended_since(old).is_none()
                        || old.utf16_len() != text.utf16_len()
                        || old.final_snippets_before != text.final_snippets_before
                });
                super::style::document(
                    v,
                    text,
                    &mut shown.borrow_mut(),
                    theme,
                    restyle || (resized && !actions.is_empty()),
                    rescale,
                    style.as_deref(),
                );
                if style.as_ref().is_some_and(|s| s.fit_document) {
                    let mut frame = bounds;
                    frame.size.height = v
                        .sizeThatFits(bounds.size)
                        .height
                        .ceil()
                        .min(bounds.size.height);
                    if frame != bounds {
                        v.setFrame(frame);
                    }
                }
                if follow_resize {
                    v.layoutIfNeeded();
                    let bottom = (v.contentSize().height - v.bounds().size.height).max(0.);
                    v.setContentOffset(CGPoint::new(0., bottom));
                }
                buttons.sync(
                    v,
                    &self.target,
                    actions,
                    text,
                    changed || resized || restyle || shifted,
                );
                if let Some(anchor) = history_anchor {
                    anchor.restore(v, text);
                    buttons.sync(v, &self.target, actions, text, true);
                }
                if let Some(saved) = returning {
                    saved.restore(v, text);
                }
                self.target
                    .sync_jump(v, style.as_ref().and_then(|s| s.scroll_to_end), restyle);
            }
            (Widget::Divider(_), Control::Divider { .. }) => {}
            (Widget::Group(_), Control::Group(_)) => {}
            (
                Widget::Drawing(v),
                Control::Canvas {
                    drawing: Some(layer),
                    name,
                    ..
                },
            ) => v.sync(&layer.drawing, name, layer.adjustable_value.as_deref()),
            (Widget::Canvas(v), Control::Canvas { scene, .. }) => {
                v.setBackgroundColor(Some(&color(scene.background)));
                for old in v.subviews().to_vec() {
                    old.removeFromSuperview();
                }
                v.setClipsToBounds(true);
                for &[x, y, w, h, r, g, blue, a] in scene.instances() {
                    let quad = UIView::new(view.mtm());
                    quad.setFrame(CGRect::new(
                        CGPoint::new(f64::from(x) * b.width, f64::from(y) * b.height),
                        CGSize::new(f64::from(w) * b.width, f64::from(h) * b.height),
                    ));
                    quad.setBackgroundColor(Some(&UIColor::colorWithRed_green_blue_alpha(
                        r.into(),
                        g.into(),
                        blue.into(),
                        a.into(),
                    )));
                    v.addSubview(&quad);
                }
            }
            _ => unreachable!("changed UIKit control without remount"),
        }
    }
}
