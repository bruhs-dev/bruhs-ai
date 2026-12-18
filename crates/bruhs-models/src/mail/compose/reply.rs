//! Suggestions from a cached envelope remain editable and are checked again at
//! review. Bcc is never inferred from received mail.
use super::*;
use crate::{mail::MailMessageDetail, MessageDirection};

pub fn reply_content(
    detail: &MailMessageDetail,
    direction: MessageDirection,
    own_address: &str,
    all: bool,
) -> MailComposeContent {
    let envelope = &detail.envelope;
    let primary = if direction == MessageDirection::Outgoing {
        &envelope.to
    } else if envelope.reply_to.is_empty() {
        &envelope.from
    } else {
        &envelope.reply_to
    };
    let mut seen = HashSet::new();
    let mut keep = |address: &MailAddress| -> Option<String> {
        if address.address.eq_ignore_ascii_case(own_address) {
            return None;
        }
        let content = MailComposeContent {
            to: address.address.clone(),
            ..Default::default()
        };
        let parsed = content.validate_send().ok()?;
        let parsed = parsed.to.first()?;
        if parsed.address != address.address || !parsed.name.is_empty() {
            return None;
        }
        let (local, domain) = parsed.address.rsplit_once('@')?;
        seen.insert(format!("{local}@{}", domain.to_ascii_lowercase()))
            .then(|| parsed.address.clone())
    };
    let mut to = primary.iter().filter_map(&mut keep).collect::<Vec<_>>();
    let mut cc = Vec::new();
    if all {
        to.extend(envelope.to.iter().filter_map(&mut keep));
        cc.extend(envelope.cc.iter().filter_map(&mut keep));
    }
    MailComposeContent {
        to: to.join(", "),
        cc: cc.join(", "),
        subject: envelope.subject.clone(),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests;
