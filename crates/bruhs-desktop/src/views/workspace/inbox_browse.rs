//! The sidebar and list use the same directory. Keep only one page of cards.
use bruhs_models::{
    InboxAccount, InboxAccountRow, InboxCard, InboxConversation, InboxCounts, InboxDirectory,
    InboxFilter,
};
use std::rc::Rc;

pub(super) struct Browse {
    pub(super) directory: InboxDirectory,
    summary: Option<Rc<Summary>>,
    page: Option<Rc<Page>>,
}

pub(super) struct Summary {
    as_of: i64,
    pub(super) accounts: Vec<InboxAccountRow>,
    pub(super) all: InboxCounts,
    pub(super) each: Vec<InboxCounts>,
    pub(super) next_wake: Option<i64>,
}

impl Summary {
    fn valid_at(&self, now: i64) -> bool {
        self.as_of <= now && self.next_wake.is_none_or(|wake| now < wake)
    }

    pub(super) fn selected(&self, account: Option<&InboxAccount>) -> Option<usize> {
        let account = account?;
        self.accounts.iter().position(|row| row.account == *account)
    }

    pub(super) fn counts(&self, selected: Option<usize>) -> InboxCounts {
        selected.map_or(self.all, |index| self.each[index])
    }
}

pub(super) struct Page {
    query: String,
    filter: InboxFilter,
    account: Option<InboxAccount>,
    number: usize,
    pub(super) cards: Vec<InboxCard>,
    pub(super) total: usize,
}

impl Browse {
    pub(super) fn new(directory: InboxDirectory) -> Self {
        Self {
            directory,
            summary: None,
            page: None,
        }
    }

    pub(super) fn mark_read(&mut self, id: &str) {
        self.directory.set_unread(id, false);
        self.summary = None;
        self.page = None;
    }

    pub(super) fn summary(&mut self, records: &[InboxConversation], now: i64) -> Rc<Summary> {
        if let Some(summary) = &self.summary {
            if summary.valid_at(now) {
                return Rc::clone(summary);
            }
        }
        // A snooze expired or the clock moved backwards. The directory is
        // still valid, but both the counts and the filtered page can change.
        self.page = None;
        let accounts = self.directory.accounts();
        let all = self.directory.counts(None, now);
        let each = accounts
            .iter()
            .map(|row| {
                if accounts.len() == 1 {
                    all
                } else {
                    self.directory.counts(Some(&row.account), now)
                }
            })
            .collect();
        let next_wake = records
            .iter()
            .filter_map(|item| item.snoozed_until_ms)
            .filter(|until| *until > now)
            .min();
        let summary = Rc::new(Summary {
            as_of: now,
            accounts,
            all,
            each,
            next_wake,
        });
        self.summary = Some(Rc::clone(&summary));
        summary
    }

    pub(super) fn page(
        &mut self,
        query: &str,
        filter: InboxFilter,
        account: Option<&InboxAccount>,
        page: usize,
        now: i64,
    ) -> Rc<Page> {
        let current = self.summary.as_ref().is_some_and(|s| s.valid_at(now));
        if let Some(cached) = &self.page {
            if cached.number == page
                && cached.filter == filter
                && cached.account.as_ref() == account
                && cached.query == query
                && current
            {
                return Rc::clone(cached);
            }
        }
        let matches = self.directory.matching(query, filter, account, now);
        let result = Rc::new(Page {
            query: query.to_owned(),
            filter,
            account: account.cloned(),
            number: page,
            cards: self.directory.page(&matches, page),
            total: matches.len(),
        });
        self.page = current.then(|| Rc::clone(&result));
        result
    }
}

#[cfg(test)]
mod tests;
