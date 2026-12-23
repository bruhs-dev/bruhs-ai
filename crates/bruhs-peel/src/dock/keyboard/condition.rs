use super::*;
use bruhs_models::logic::keybindings::{
    condition::{change_node, default_node, Change},
    condition_variables, parse_when, WhenExpr,
};
const WHEN: Key = "keyboard-when";
const FILTER_VARIABLES: Key = "keyboard-variable-search";
const VARIABLES: Key = "keyboard-variables";
const VARIABLE: &str = "keyboard-when-variable-";
const DONE: Key = "keyboard-condition-done";

#[derive(Clone)]
pub(crate) enum Event {
    Change(Vec<bool>, Change),
    Pick(Vec<bool>, usize),
    Filter(String),
    Variable(u64),
}

fn send(event: Event) -> Action {
    change(Edit::Condition(Box::new(event)))
}

struct Picker {
    path: Vec<bool>,
    index: usize,
    query: String,
}

impl Picker {
    fn variables(&self) -> impl Iterator<Item = (u64, &'static str)> + '_ {
        let query = self.query.trim().to_lowercase();
        condition_variables()
            .enumerate()
            .filter(move |(_, name)| name.to_lowercase().contains(&query))
            .map(|(i, name)| (i as u64, name))
    }
    fn view(&self) -> View<Action> {
        let rows = Rows::new(self.variables().map(|(id, name)| Item::new(id, name)))
            .expect("unique condition variables");
        let mut parts = vec![
            row([
                heading("keyboard-variable-title", "Choose a condition"),
                button("keyboard-variable-back", "Back", change(Edit::Cancel)).width(72),
            ])
            .height(34)
            .center_items(),
            input(
                FILTER_VARIABLES,
                "Search conditions",
                &self.query,
                |value| send(Event::Filter(value)),
            )
            .navigates(VARIABLES)
            .height(32),
        ];
        if rows.items().is_empty() {
            parts.push(label("keyboard-variables-empty", "No matching conditions").height(28));
            parts.push(spacer());
        } else {
            parts.push(
                list_box(VARIABLES, "Conditions", rows, |id| {
                    send(Event::Variable(id))
                })
                .wrap_navigation(),
            );
        }
        column(parts).gap(8)
    }
}

#[derive(Default)]
pub(super) struct Builder {
    picker: Option<Picker>,
}

fn parsed(when: &str) -> Option<WhenExpr> {
    if when.trim().len() > 1024 {
        return None;
    }
    parse_when(when.trim())
}

fn apply(when: &mut String, path: &[bool], edit: Change) {
    let next = if when.trim().is_empty() {
        if !path.is_empty() || !matches!(edit, Change::Condition | Change::Group) {
            return;
        }
        Some(default_node(matches!(edit, Change::Group)))
    } else if let Some(tree) = parsed(when) {
        change_node(tree, path, edit)
    } else {
        return;
    };
    *when = next.map_or_else(String::new, |expr| expr.to_string());
}

impl Builder {
    pub(super) fn update(
        &mut self,
        edit: &Edit,
        when: &mut String,
        cx: &mut Context<Action>,
    ) -> bool {
        if matches!(edit, Edit::Cancel) {
            if let Some(picker) = self.picker.take() {
                cx.focus(menu_key(VARIABLE, picker.index));
                return false;
            }
            return true;
        }
        if let Some(picker) = &mut self.picker {
            if let Edit::Condition(event) = edit {
                match &**event {
                    Event::Filter(query) => {
                        picker.query.clone_from(query);
                        if let Some((id, _)) = picker.variables().next() {
                            cx.select(VARIABLES, id);
                        }
                    }
                    Event::Variable(id) => {
                        let name = picker
                            .variables()
                            .find(|(key, _)| key == id)
                            .map(|(_, name)| name);
                        if let Some(name) = name {
                            apply(when, &picker.path, Change::Variable(name.into()));
                            cx.focus(menu_key(VARIABLE, picker.index));
                            self.picker = None;
                        }
                    }
                    _ => {}
                }
            }
            return false;
        }
        match edit {
            Edit::When(value) => when.clone_from(value),
            Edit::Condition(event) => match &**event {
                Event::Pick(path, index) => {
                    self.picker = Some(Picker {
                        path: path.clone(),
                        index: *index,
                        query: String::new(),
                    });
                    cx.focus(FILTER_VARIABLES);
                }
                Event::Change(path, edit) => {
                    apply(when, path, edit.clone());
                    if matches!(edit, Change::Remove) {
                        cx.focus(WHEN)
                    }
                }
                _ => {}
            },
            _ => {}
        }
        false
    }

    pub(super) fn view(&self, when: &str, top: u16, inset: u16) -> View<Action> {
        if let Some(picker) = &self.picker {
            return column([picker.view().width(PAGE_WIDTH)])
                .center_items()
                .padding_xy(inset, top);
        }
        let theme = appearance::theme();
        let mut parts = vec![
            row([
                heading("keyboard-condition-title", "Shortcut conditions"),
                button(DONE, "Done", change(Edit::Cancel))
                    .width(72)
                    .background(theme.selection)
                    .corner_radius(7),
            ])
            .height(34)
            .center_items(),
            input(WHEN, "When expression", when, |value| {
                change(Edit::When(value))
            })
            .on_submit(change(Edit::Cancel))
            .on_cancel(change(Edit::Cancel))
            .height(34),
        ];
        if when.trim().is_empty() {
            parts.push(label("keyboard-condition-always", "Always").height(22));
            parts.push(add_controls(0, &[]));
        } else if let Some(node) = parsed(when) {
            render_node(&node, &mut Vec::new(), &mut 0, &mut parts);
        } else {
            parts.push(
                label(
                    "keyboard-invalid-condition",
                    if when.trim().len() > 1024 {
                        "The condition cannot exceed 1024 bytes."
                    } else {
                        "Use variables with !, &&, || and parentheses."
                    },
                )
                .height(44)
                .control_style(ControlStyle {
                    wrap_label: true,
                    text: theme.body,
                    ..Default::default()
                }),
            );
        }
        column([column(parts).gap(10).width(PAGE_WIDTH)])
            .center_items()
            .padding_xy(inset, top)
            .scroll_y_fit("keyboard-builder-scroll")
            .scroll_label("Shortcut conditions")
    }
}

fn add_controls(index: usize, path: &[bool]) -> View<Action> {
    row([
        button(
            menu_key("keyboard-when-condition-", index),
            "+ Condition",
            send(Event::Change(path.to_vec(), Change::Condition)),
        ),
        button(
            menu_key("keyboard-when-group-", index),
            "+ Group",
            send(Event::Change(path.to_vec(), Change::Group)),
        ),
    ])
    .height(32)
    .gap(8)
}

fn render_node(
    node: &WhenExpr,
    path: &mut Vec<bool>,
    index: &mut usize,
    parts: &mut Vec<View<Action>>,
) {
    use WhenExpr::{And, Flag, Not, Or};
    let id = *index;
    *index += 1;
    let mut node = node;
    let negated = matches!(node, Not(_));
    if let Not(inner) = node {
        node = inner
    }
    let action = |edit| send(Event::Change(path.clone(), edit));
    let theme = appearance::theme();
    let level = u16::try_from(path.len().min(6)).unwrap_or_default();
    let indent = level * 8;
    let mut unknown = None;
    let choice = match node {
        Flag(name) => {
            if !condition_variables().any(|known| known == name) {
                unknown = Some(name);
            }
            button(
                menu_key(VARIABLE, id),
                name.as_str(),
                send(Event::Pick(path.clone(), id)),
            )
            .control_style(appearance::outline(&theme, theme.surface))
            .accessibility(format!("Choose condition, {name}"))
        }
        And(..) | Or(..) => {
            let label = if matches!(node, And(..)) { "And" } else { "Or" };
            button(
                menu_key("keyboard-when-operator-", id),
                label,
                action(Change::Operator),
            )
            .accessibility(format!("{label}, change group operator"))
        }
        Not(_) => label(menu_key("keyboard-when-nested-", id), node.to_string()),
    };
    let mut negate = button(
        menu_key("keyboard-when-negate-", id),
        if negated { "Undo Not" } else { "Not" },
        action(Change::Negate),
    )
    .width(76);
    if negated {
        negate = negate.background(theme.selection).corner_radius(7)
    }
    let line = row([
        negate,
        choice,
        button(
            menu_key("keyboard-when-remove-", id),
            "Remove",
            action(Change::Remove),
        )
        .width(70),
    ])
    .gap(5)
    .height(32);
    let mut controls = vec![line];
    let mut height = 44;
    if let Some(name) = unknown {
        height += 28;
        controls.push(
            label(
                menu_key("keyboard-unknown-", id),
                format!("Unknown condition: {name}"),
            )
            .height(22),
        );
    }
    let children = match node {
        And(l, r) | Or(l, r) => Some((l, r)),
        _ => None,
    };
    if path.is_empty() || children.is_some() {
        height += 38;
        controls.push(add_controls(id, path));
    }
    let card = column(controls)
        .padding(6)
        .gap(6)
        .background(theme.surface)
        .corner_radius(9);
    parts.push(row([spacer().width(indent), card]).gap(0).height(height));
    if let Some((l, r)) = children {
        for (right, child) in [(false, l), (true, r)] {
            path.push(right);
            render_node(child, path, index, parts);
            path.pop();
        }
    }
}
