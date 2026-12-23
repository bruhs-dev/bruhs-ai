use super::*;
use peel::input;

impl Panel {
    pub(in crate::dock::agenda::history) fn view(&self, compact: bool) -> View<Action> {
        let choice = self.selected();
        let title = match self.page {
            Page::Speakers => "Speakers",
            Page::Name => "Edit speaker",
            Page::Loading | Page::People => "Link to person",
            Page::Review => "Review speaker link",
        };
        let mut body = vec![row([
            heading("speaker-heading", title),
            button(
                BACK,
                if self.page == Page::Speakers {
                    "Done"
                } else {
                    "Cancel"
                },
                event(Edit::Back),
            )
            .width(76)
            .enabled(self.saving.is_none()),
        ])
        .height(32)
        .center_items()];
        body.push(label("speaker-meeting", &self.data.meeting.title).height(24));
        if let Some(message) = self.error {
            body.push(label("speaker-error", message).height(44));
        }
        if self.saving.is_some() {
            body.push(label("speaker-saving", "Saving speaker change…").height(32));
        } else if self.page == Page::Speakers {
            body.push(
                list_box(LIST, "Transcript speakers", self.rows.clone(), |id| {
                    event(Edit::Select(id))
                })
                .initial_selection(self.rows.items()[self.selection].id),
            );
        } else {
            let mut text = TextBuffer::default();
            text.push_styled(&choice.label, appearance::theme().heading);
            text.push("\n");
            text.push(&choice.sample);
            body.push(document("speaker-preview", "Speaker excerpt", text.snapshot()).height(76));
            match self.page {
                Page::Name => {
                    if choice.can_rename {
                        body.push(label("speaker-name-title", "Speaker name").height(22));
                        body.push(
                            input(NAME, "Speaker name", &self.label, |value| {
                                event(Edit::Label(value))
                            })
                            .on_submit(event(Edit::Rename))
                            .on_cancel(event(Edit::Back))
                            .height(32),
                        );
                        body.push(
                            button("speaker-rename", "Save name", event(Edit::Rename))
                                .height(32)
                                .enabled(
                                    valid_label(&self.label) && self.label.trim() != choice.label,
                                ),
                        );
                    }
                    if linkable(&choice.id) {
                        body.push(
                            button(LINK, "Link to person…", event(Edit::Link))
                                .height(32)
                                .enabled(self.label == choice.label),
                        );
                    }
                }
                Page::Loading => body.push(label("speaker-reading", "Reading contacts…")),
                Page::People => {
                    let mut search = input(SEARCH, "Find a person", &self.query, |query| {
                        event(Edit::Filter(query))
                    })
                    .on_cancel(event(Edit::Back));
                    if !self.matches.is_empty() {
                        search = search.navigates(PEOPLE)
                    }
                    body.push(search.height(32));
                    if self.matches.is_empty() {
                        body.push(label(
                            "speaker-empty",
                            if self.contacts.is_empty() {
                                "No profiles yet"
                            } else {
                                "No matching profiles"
                            },
                        ));
                    } else {
                        body.push(
                            list_box(PEOPLE, "Contacts", self.people.clone(), |id| {
                                event(Edit::Choose(id))
                            })
                            .initial_selection(self.people.items()[0].id),
                        );
                    }
                }
                Page::Review => {
                    let person = self.review.as_ref().expect("selected contact");
                    let mut text = TextBuffer::default();
                    text.push_styled(
                        &format!("Link {} to {}?", choice.label, person.display_name),
                        appearance::theme().heading,
                    );
                    text.push("\n");
                    text.push_styled(&person.id, appearance::theme().secondary);
                    text.push("\n\nThis changes the speaker name and contact for all their passages in this meeting.");
                    if self.data.meeting.speakers.iter().any(|s| {
                        s.id == choice.id && s.person_id.as_ref().is_some_and(|id| *id != person.id)
                    }) {
                        text.push(" This will replace the current link.");
                    }
                    body.push(document(
                        "speaker-confirmation",
                        "Review speaker link",
                        text.snapshot(),
                    ));
                    body.push(
                        appearance::controls()
                            .button(
                                "speaker-confirm",
                                "Link speaker",
                                event(Edit::Confirm),
                                bruhs_ui::controls::ButtonStyle::Primary,
                                appearance::theme().surface,
                            )
                            .accessibility(format!("Link to {}", person.display_name))
                            .height(32),
                    );
                }
                Page::Speakers => unreachable!(),
            }
        }
        column(body)
            .gap(8)
            .padding(if compact { 8 } else { 16 })
            .background(appearance::theme().surface)
            .corner_radius(12)
    }
}
