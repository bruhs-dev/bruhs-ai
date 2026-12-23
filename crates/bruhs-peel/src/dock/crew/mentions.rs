use super::*;

#[derive(Default)]
pub(super) struct Mentions {
    first: u64,
    rows: Rows,
    hits: Vec<String>,
    at: usize,
    caret: usize,
    selected: usize,
}

impl Mentions {
    pub(super) fn clear(&mut self) {
        self.first += self.hits.len() as u64 + 1;
        self.rows = Rows::default();
        self.hits.clear();
        self.selected = 0;
    }

    pub(super) fn visible(&self) -> bool {
        !self.hits.is_empty()
    }

    pub(super) fn move_by(&mut self, down: bool, cx: &mut Context<Action>) {
        let n = self.hits.len();
        if n > 0 {
            self.selected = (self.selected + if down { 1 } else { n - 1 }) % n;
            cx.select("crew-mentions", self.first + self.selected as u64);
        }
    }

    pub(super) fn bind(&self, field: View<Action>) -> View<Action> {
        let field = field.on_edit_selection(
            |text| text.contains('@'),
            |text, range| {
                let caret = range.filter(|r| r.is_empty()).map(|r| r.start);
                edit(Edit::Draft(text, caret))
            },
        );
        if !self.visible() {
            return field;
        }
        field
            .guard_suggestions(self.caret, edit(Edit::HideMentions))
            .on_arrows(
                edit(Edit::MoveMention(false)),
                edit(Edit::MoveMention(true)),
            )
            .on_submit(edit(Edit::Mention(self.first + self.selected as u64)))
    }

    pub(super) fn view(&self) -> View<Action> {
        list_box(
            "crew-mentions",
            "Mention a room member",
            self.rows.clone(),
            |id| edit(Edit::Mention(id)),
        )
        .wrap_navigation()
        .initial_selection(self.first + self.selected as u64)
        .height(match self.hits.len() {
            0 | 1 => 36,
            2 => 72,
            _ => 108,
        })
    }
}

impl Crew {
    pub(super) fn suggest(&mut self, caret: Option<usize>) {
        self.mentions.clear();
        let Some(room) = self.room() else { return };
        let text = self.draft();
        let Some(caret) = caret else { return };
        let Some((at, query)) = mention_query(text, caret) else {
            return;
        };
        let hits = member_hits(room, &self.snapshot.bruhs, &query);
        let mut names = Vec::with_capacity(hits.len());
        let mut rows = Vec::with_capacity(hits.len());
        for b in hits {
            let Some(name) = [&b.name, &b.agent_id].into_iter().find(|name| {
                let ids = service::addressed(room, &format!("@{name} "), &self.snapshot);
                ids.len() == 1 && ids[0] == b.agent_id
            }) else {
                continue;
            };
            let id = self.mentions.first + names.len() as u64;
            rows.push(Item::new(id, b.name.as_str()).trailing(format!("@{name}")));
            names.push(name.clone());
        }
        self.mentions.at = at;
        self.mentions.caret = caret;
        self.mentions.hits = names;
        self.mentions.rows =
            Rows::new(rows)
                .expect("unique mention rows")
                .with_cells(32, |item, theme| {
                    row([
                        label("crew-mention-name", item.label.to_string()),
                        label(
                            "crew-mention-address",
                            item.trailing.as_deref().unwrap_or_default().to_string(),
                        )
                        .control_style(ControlStyle {
                            text: theme.secondary,
                            ..Default::default()
                        }),
                    ])
                    .padding(6)
                });
    }

    pub(super) fn mention(&mut self, id: u64, cx: &mut Context<Action>) {
        let Some(i) = id
            .checked_sub(self.mentions.first)
            .and_then(|n| usize::try_from(n).ok())
        else {
            return;
        };
        let Some(name) = self.mentions.hits.get(i) else {
            return;
        };
        let Some(target @ Target::Room(_)) = self.selected.as_ref() else {
            return;
        };
        let Some(prefix) = self.draft().get(..self.mentions.at) else {
            return;
        };
        let Some(suffix) = self.draft().get(self.mentions.caret..) else {
            return;
        };
        let prefix = format!("{prefix}@{name} ");
        self.drafts
            .insert(target.clone(), format!("{prefix}{suffix}"));
        self.mentions.clear();
        self.rev += 1;
        cx.focus_at(WRITE, prefix.len());
    }
}
