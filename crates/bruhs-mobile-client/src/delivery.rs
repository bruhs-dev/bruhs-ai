use crate::host::{Authority, Host};
use bruhs_models::mobile::{
    MobileCommand, MobileCommandOutcome, MobileCommandReceipt, MobileScope, MobileSessionInfo,
};

#[derive(Debug, PartialEq, Eq)]
pub enum Recovery<'a> {
    Clear,
    Receipt(&'a MobileCommandReceipt),
    Retry(&'a MobileCommand),
    Review,
}
impl Recovery<'_> {
    pub fn permits_exact_retry(&self) -> bool {
        matches!(self, Self::Retry(_))
            || matches!(self, Self::Receipt(r) if matches!(r.outcome, MobileCommandOutcome::Pending))
    }
}

pub fn recover_delivery<'a>(
    pending: Option<&'a MobileCommand>,
    session: &'a MobileSessionInfo,
) -> Recovery<'a> {
    let receipt = session.last_command.as_ref();
    let Some(command) = pending else {
        return receipt.map_or(Recovery::Clear, Recovery::Receipt);
    };
    if let Some(r) = receipt {
        if r.id == command.id && r.sequence == command.sequence {
            return Recovery::Receipt(r);
        }
        let conflicting_reservation = r.id == command.id
            || r.sequence >= command.sequence
            || matches!(r.outcome, MobileCommandOutcome::Pending);
        if conflicting_reservation {
            return Recovery::Review;
        }
    }
    if session.next_sequence == command.sequence {
        return Recovery::Retry(command);
    }
    Recovery::Review
}
/// Accepted commands are reflected by the thread itself (including its queue).
pub fn delivery_status(receipt: &MobileCommandReceipt) -> Option<&str> {
    Some(match &receipt.outcome {
        MobileCommandOutcome::Pending => {
            "Reserved on the computer. Check this same command to avoid sending it twice."
        }
        MobileCommandOutcome::Accepted { .. } => return None,
        MobileCommandOutcome::Rejected { reason } => reason,
        MobileCommandOutcome::Unconfirmed => {
            "Delivery is unconfirmed. This command will not be replayed. Check the computer."
        }
    })
}
pub fn can_mutate(
    host: &Host,
    online: bool,
    pending: Option<&MobileCommand>,
    session: Option<&MobileSessionInfo>,
    scope: MobileScope,
    now_ms: i64,
) -> bool {
    online
        && pending.is_none()
        && host.authority == Authority::Desktop
        && session.is_some_and(|s| {
            !s.device.revoked && s.device.expires_at_ms > now_ms && s.device.scopes.contains(&scope)
        })
}
pub fn acknowledge_draft<'a>(
    current: &'a str,
    sent: &str,
    receipt: &MobileCommandReceipt,
) -> &'a str {
    if matches!(receipt.outcome, MobileCommandOutcome::Accepted { .. }) && current.trim() == sent {
        ""
    } else {
        current
    }
}
