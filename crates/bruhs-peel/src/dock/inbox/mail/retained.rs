use super::*;

struct Held {
    scope: Scope,
    draft: Draft,
    files: Vec<Attachment>,
    error: Option<String>,
}

#[derive(Default)]
pub(in crate::dock::inbox) struct Retained(Vec<Held>);

impl Retained {
    pub(in crate::dock::inbox) fn forget(&mut self, host: &str, mailbox: &str) {
        self.0
            .retain(|e| e.scope.host != host || e.scope.mailbox != mailbox);
    }

    pub(super) fn checkpoints(&self) -> impl Iterator<Item = Checkpoint> + '_ {
        self.0.iter().map(|e| Checkpoint {
            scope: e.scope.clone(),
            client: e.draft.client.clone(),
            local: e.draft.local,
            reply: e.draft.reply.clone(),
            content: e.draft.content.clone(),
            writing: None,
        })
    }

    fn find(&self, scope: &Scope, id: &str) -> Option<usize> {
        self.0
            .iter()
            .position(|e| &e.scope == scope && e.draft.client == id)
    }

    pub(super) fn keep(&mut self, composer: &mut Composer) {
        if !composer.unsaved() {
            return;
        }
        let Some(draft) = composer.draft.take() else {
            return;
        };
        let scope = composer.scope.clone();
        if let Some(i) = self.find(&scope, &draft.client) {
            self.0.remove(i);
        }
        self.0.push(Held {
            scope,
            draft,
            files: std::mem::take(&mut composer.files),
            error: composer.error.take(),
        });
        composer.changed = false;
    }

    pub(super) fn reopen(
        &mut self,
        composer: &mut Composer,
        row: u64,
        cx: &mut Context<Action>,
    ) -> bool {
        if composer.pending.is_some() || composer.draft.is_some() {
            return false;
        }
        let Some(row) = composer
            .rows
            .position(row)
            .and_then(|i| composer.list.as_ref()?.rows.get(i))
        else {
            return false;
        };
        if row.pending {
            return false;
        }
        let Some(i) = self.find(&composer.scope, &row.client) else {
            return false;
        };
        let held = self.0.remove(i);
        composer.generation += 1;
        composer.draft = Some(held.draft);
        composer.files = held.files;
        composer.error = held.error;
        composer.changed = true;
        cx.focus("mail-write-body");
        cx.announce("Unsaved draft restored. Retry saving before review.");
        true
    }

    fn merge(&self, scope: &Scope, rows: &[PageRow]) -> Vec<PageRow> {
        let mut all = Vec::new();
        for held in self.0.iter().rev().filter(|e| &e.scope == scope) {
            let draft = &held.draft;
            if rows
                .iter()
                .any(|row| row.client == draft.client && row.pending)
            {
                continue;
            }
            all.push(PageRow {
                client: draft.client.clone(),
                subject: draft.content.subject.chars().take(500).collect(),
                recipients: draft.content.to.chars().take(500).collect(),
                pending: false,
                device: false,
            });
        }
        all.extend(
            rows.iter()
                .filter(|row| row.pending || self.find(scope, &row.client).is_none())
                .cloned(),
        );
        all
    }
}

impl Composer {
    pub(super) fn unsaved(&self) -> bool {
        self.changed
            && self.pending.is_none()
            && !self.picking
            && self.draft.as_ref().is_some_and(|d| !d.locked())
    }

    pub(super) fn listing(
        &mut self,
        retained: &Retained,
        list: Option<&Listing>,
        visible: bool,
        cx: &mut Context<Action>,
    ) {
        let rows = retained.merge(&self.scope, list.map_or(&[], |l| l.rows.as_slice()));
        self.generation += 1;
        self.rows = Rows::new(rows.iter().enumerate().map(|(i, row)| {
            let title = if row.subject.trim().is_empty() {
                "(No subject)"
            } else {
                &row.subject
            };
            let status = if row.pending {
                "Check send"
            } else if retained.find(&self.scope, &row.client).is_some() {
                "Unsaved in this session"
            } else if row.device {
                "On this device"
            } else {
                "Server"
            };
            Item::new(self.generation + i as u64, title)
                .detail(format!("{status} · {}", row.recipients))
        }))
        .expect("unique draft row");
        self.generation += rows.len() as u64;
        self.list = Some(Listing {
            page: list.map_or(0, |l| l.page),
            revision: list.and_then(|l| l.revision),
            more: list.is_some_and(|l| l.more),
            rows,
        });
        if visible && !self.rows.items().is_empty() {
            cx.focus("mail-draft-list");
        }
    }
}
