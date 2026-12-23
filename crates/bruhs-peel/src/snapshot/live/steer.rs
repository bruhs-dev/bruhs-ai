use super::super::{History, StoredMessage};
use bruhs_models::logic::attachments::UploadedFile;

use std::sync::Arc;

impl History {
    #[must_use]
    pub(crate) fn steer(
        &mut self,
        prompt: String,
        files: Vec<UploadedFile>,
    ) -> Option<Arc<StoredMessage>> {
        let index = self
            .messages
            .len()
            .checked_sub(1)
            .filter(|&index| self.messages[index].streaming)?;
        self.messages.insert(
            index,
            StoredMessage {
                role: "user".into(),
                content: prompt,
                files,
                ..StoredMessage::default()
            }
            .into(),
        );
        self.forget_rows_from(index);
        self.invalidate();
        Some(self.messages[index].data.clone())
    }

    pub(crate) fn unsteer(&mut self, inserted: &Arc<StoredMessage>) {
        let Some(index) = self
            .messages
            .iter()
            .rposition(|message| Arc::ptr_eq(&message.data, inserted))
        else {
            return;
        };
        self.messages.remove(index);
        self.forget_rows_from(index);
        self.invalidate();
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::RowKey;
    use super::History;

    fn prompts(history: &History) -> Vec<&str> {
        history
            .messages
            .iter()
            .filter(|message| message.role == "user")
            .map(|message| message.content.as_str())
            .collect()
    }

    #[test]
    fn a_steer_goes_in_only_above_a_streaming_reply() {
        let mut history = History::default();
        history.begin("continue".into(), Vec::new());
        history.finish(false, None);
        assert!(history.steer("continue".into(), Vec::new()).is_none());
        assert_eq!(prompts(&history), ["continue"]);
        history.begin("next 🍊".into(), Vec::new());
        assert!(history.steer("continue".into(), Vec::new()).is_some());
        assert_eq!(prompts(&history), ["continue", "next 🍊", "continue"]);
        assert!(history.messages.last().unwrap().streaming);
    }

    #[test]
    fn a_steer_or_unsteer_forgets_the_rows_of_messages_it_moves() {
        let mut history = History::default();
        history.begin("first".into(), Vec::new());
        history.rows.insert(RowKey::Fold(0), true);
        history.rows.insert(RowKey::Work(1), true);
        let message = history
            .steer("more".into(), Vec::new())
            .expect("inserted steer");
        assert!(!history.rows.contains_key(&RowKey::Work(1)));
        assert_eq!(history.rows.get(&RowKey::Fold(0)), Some(&true));
        history.rows.insert(RowKey::Tool(2, 0), true);
        history.unsteer(&message);
        assert!(!history.rows.contains_key(&RowKey::Tool(2, 0)));
        assert_eq!(history.rows.get(&RowKey::Fold(0)), Some(&true));
    }
}
