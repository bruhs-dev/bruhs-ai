use super::super::{History, StoredMessage};
use bruhs_models::logic::attachments::UploadedFile;

impl History {
    pub(crate) fn steer(&mut self, prompt: String, files: Vec<UploadedFile>) {
        let Some(index) = self
            .messages
            .len()
            .checked_sub(1)
            .filter(|&index| self.messages[index].streaming)
        else {
            return;
        };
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
        self.invalidate();
    }

    pub(crate) fn unsteer(&mut self, prompt: &str) {
        let Some(index) = self
            .messages
            .iter()
            .rposition(|message| message.role == "user" && message.content == prompt)
        else {
            return;
        };
        self.messages.remove(index);
        self.invalidate();
    }
}
