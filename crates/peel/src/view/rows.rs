use super::{Control, Key, Kind, RowTransfer, View};

pub struct RowViewport<A> {
    pub(crate) preview: Option<u64>,
    pub(crate) submit: Option<Box<A>>,
    pub(crate) above: Option<fn(u64, usize) -> A>,
}

impl<A> Default for RowViewport<A> {
    fn default() -> Self {
        Self {
            preview: None,
            submit: None,
            above: None,
        }
    }
}

impl<A> View<A> {
    pub fn on_rows_above(mut self, action: fn(u64, usize) -> A) -> Self {
        let Kind::Leaf(_, Control::List { viewport, .. }) = &mut self.kind else {
            panic!("on_rows_above requires a list")
        };
        viewport.get_or_insert_default().above = Some(action);
        self
    }

    /// Deliver a command from an item's menu without selecting or opening it.
    pub fn on_context_menu(mut self, action: impl Fn(u64, Key) -> A + 'static) -> Self {
        let Kind::Leaf(_, Control::List { context, .. }) = &mut self.kind else {
            panic!("on_context_menu requires a list")
        };
        *context = Some(Box::new(action));
        self
    }

    /// Allow desktop row-title drags between lists in the same group.
    /// The source receives its stable row ID and the destination list key.
    pub fn on_row_drop(mut self, group: Key, action: fn(u64, Key) -> A) -> Self {
        let Kind::Leaf(_, Control::List { transfer, .. }) = &mut self.kind else {
            panic!("on_row_drop requires a list")
        };
        let within = transfer.as_ref().is_some_and(|t| t.within);
        *transfer = Some(Box::new(RowTransfer {
            group,
            action: Some(action),
            within,
        }));
        self
    }

    /// Let desktop row-title drags move a row within this list. While the
    /// pointer is over the list, [`crate::App::move_row`] decides where the
    /// row may go, and the host marks the accepted spot.
    pub fn movable_rows(mut self) -> Self {
        let Kind::Leaf(key, Control::List { transfer, .. }) = &mut self.kind else {
            panic!("movable_rows requires a list")
        };
        match transfer {
            Some(binding) => binding.within = true,
            None => {
                *transfer = Some(Box::new(RowTransfer {
                    group: key,
                    action: None,
                    within: true,
                }));
            }
        }
        self
    }

    /// Include this background (e.g. an empty column or its heading) in
    /// the named list's drop area. Uses window coordinates outside scroll areas.
    pub fn drop_zone(mut self, list: Key) -> Self {
        self.drop_list = Some(list);
        self
    }

    /// Deliver the desired checked state for a stable row, separately
    /// from activating its title. Space toggles the current row.
    pub fn on_check(mut self, action: fn(u64, bool) -> A) -> Self {
        let Kind::Leaf(_, Control::List { check, .. }) = &mut self.kind else {
            panic!("on_check requires a list")
        };
        *check = Some(action);
        self
    }

    /// Route Shift-Return or a shifted row activation to a different action.
    pub fn on_extend(mut self, action: fn(u64) -> A) -> Self {
        let Kind::Leaf(_, Control::List { extend, .. }) = &mut self.kind else {
            panic!("on_extend requires a list")
        };
        *extend = Some(action);
        self
    }

    /// Let navigation from a search field wrap at the ends of a menu.
    /// Lists with section headers stop at the ends instead.
    pub fn wrap_navigation(mut self) -> Self {
        let Kind::Leaf(_, Control::List { wrap, .. }) = &mut self.kind else {
            panic!("wrap_navigation requires a list")
        };
        *wrap = true;
        self
    }

    /// Leave the selection empty until a row is chosen. Useful when
    /// several lists share one selection, as on a board. Keyboard navigation
    /// still starts at the first row.
    pub fn without_default_selection(mut self) -> Self {
        let Kind::Leaf(_, Control::List { auto_select, .. }) = &mut self.kind else {
            panic!("without_default_selection requires a list")
        };
        *auto_select = false;
        self
    }

    /// Prefer this row when a list mounts without retained selection.
    /// Explicit selections and keyboard navigation take precedence.
    pub fn initial_selection(mut self, id: u64) -> Self {
        let Kind::Leaf(_, Control::List { initial, .. }) = &mut self.kind else {
            panic!("initial_selection requires a list")
        };
        *initial = Some(id);
        self
    }

    /// On mount or replacement of the rows, select only the active item.
    /// A filter that hides it leaves the list unselected. Navigation still
    /// works and Return can open the first match.
    pub fn active_row(mut self, id: u64) -> Self {
        let Kind::Leaf(_, Control::List { active, .. }) = &mut self.kind else {
            panic!("active_row requires a list")
        };
        *active = Some(id);
        self
    }

    /// Temporarily reveal a row, for example a file-name match. Removing
    /// the preview restores the user's selection. Direct row input wins.
    /// While previewing, preserve surviving row IDs across list updates.
    /// Pass None when the preview is inside the document instead.
    pub fn preview_row(mut self, id: Option<u64>) -> Self {
        let Kind::Leaf(
            _,
            Control::List {
                viewport,
                retain_on_replace,
                ..
            },
        ) = &mut self.kind
        else {
            panic!("preview_row requires a list")
        };
        viewport.get_or_insert_default().preview = id;
        *retain_on_replace = true;
        self
    }
}
