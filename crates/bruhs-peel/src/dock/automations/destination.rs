use super::*;

pub(super) const LIST: Key = "automation-destinations";
const OPEN: Key = "automation-destination";

fn hint(mode: TaskConversation) -> &'static str {
    match mode {
        TaskConversation::NewThread => "Open a new thread with this model and workspace.",
        TaskConversation::Continue => "The first run creates a thread. Later runs continue it.",
        TaskConversation::FreshSession => "Each run starts a fresh session in the same thread.",
        TaskConversation::Agent => "Use the agent’s conversation in the project folder.",
    }
}

impl Editor {
    pub(super) fn destination_fields(&self, children: &mut Vec<View<Action>>) {
        let title = format!("Destination · {}", self.destination.label());
        if self.can_change_destination {
            children.push(button(OPEN, title, edit(Edit::ChooseDestination)).height(32));
            if self.can_pick_thread() {
                self.thread_fields(children);
            } else {
                children.push(
                    view::note("automation-destination-hint", hint(self.destination)).height(38),
                );
            }
        } else {
            children.push(view::note("automation-destination-fixed", title).height(38));
        }
        if self.destination.has_destination() && self.delete_with_thread {
            children.push(
                view::note(
                    "automation-destination-delete",
                    "Deleting this thread also removes its scheduled task.",
                )
                .height(38),
            );
        }
    }

    pub(super) fn destination_dialog(&self, bounds: Rect) -> Dialog<Action> {
        let width = (bounds.width - 24.).clamp(0., 540.);
        let height = (bounds.height - 24.).clamp(0., 420.);
        let rows = Rows::new(
            (0..)
                .zip(TaskConversation::ALL)
                .map(|(id, mode)| Item::new(id, mode.label()).detail(hint(mode))),
        )
        .expect("one row per destination");
        let selected = TaskConversation::ALL
            .iter()
            .position(|mode| *mode == self.destination)
            .unwrap_or_default() as u64;
        let cancel = edit(Edit::Cancel);
        Dialog {
            bounds: Rect {
                x: (bounds.width - width) * 0.5,
                y: (bounds.height - height) * 0.5,
                width,
                height,
            },
            body: column([
                heading("automation-destination-title", "Destination").height(28),
                list_box(LIST, "Task thread", rows, |id| {
                    edit(Edit::SetDestination(id))
                })
                .initial_selection(selected)
                .wrap_navigation(),
                row([
                    spacer(),
                    button("automation-destination-cancel", "Cancel", cancel.clone()).width(96),
                ])
                .height(32),
            ])
            .gap(9)
            .padding(18)
            .background(appearance::theme().surface)
            .corner_radius(14),
            dismiss: cancel,
        }
    }

    pub(super) fn destination_event(&mut self, event: Edit, cx: &mut Context<Action>) {
        match event {
            Edit::Cancel => {}
            Edit::SetDestination(id) if self.can_change_destination => {
                let Some(&mode) = usize::try_from(id)
                    .ok()
                    .and_then(|i| TaskConversation::ALL.get(i))
                else {
                    return;
                };
                self.dirty |= self.destination != mode;
                self.destination = mode;
                if !mode.is_agent() && self.workspace.is_none() {
                    self.workspace = Some(checkout::Workspace::new(
                        &self.original.subscription.task_checkout,
                    ));
                }
                self.error = None;
            }
            _ => return,
        }
        self.choosing_destination = false;
        cx.focus(OPEN);
    }
}
