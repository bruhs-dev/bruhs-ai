use super::{tool, Action, Content, Context, Live, Review, Sidebar};
use crate::phone::{Dispatch, Outcome};
use bruhs_models::{mobile::*, Uuid};
use sha2::{Digest, Sha256};

pub(super) enum Offer {
    Tool(MobilePermission),
    Question(MobileQuestion),
}

impl Review {
    fn project(&self, generation: u64) -> Option<Box<Offer>> {
        let hash = format!("{:x}", Sha256::digest(Uuid::new_v4().as_bytes()));
        let offer = match &self.content {
            Content::Tool { tool, input, .. } => Offer::Tool(tool::project(
                &self.id,
                generation,
                &hash,
                tool,
                (input.byte_len() <= REQUEST_BYTES)
                    .then(|| input.text())
                    .as_deref(),
            )?),
            Content::Question(form) => {
                Offer::Question(form.phone_question(&self.id, generation, &hash)?)
            }
        };
        Some(Box::new(offer))
    }

    fn accessible(&self, scopes: &MobileScopes) -> bool {
        !self.busy
            && scopes.contains(&MobileScope::Read)
            && scopes.contains(&MobileScope::Approve)
            && (matches!(self.content, Content::Tool { .. })
                || scopes.contains(&MobileScope::Prompt))
    }
}

impl Live {
    pub(crate) fn phone_review(
        &self,
        key: u64,
        scopes: &MobileScopes,
        page: &mut MobileThreadSnapshot,
    ) {
        let Some(state) = self.conversations.get(&key).filter(|s| s.running.is_some()) else {
            return;
        };
        let Some(review) = state.reviews.front().filter(|r| r.accessible(scopes)) else {
            return;
        };
        match review
            .remote
            .get_or_init(|| review.project(state.generation))
            .as_deref()
        {
            Some(Offer::Tool(tool)) => page.permission = Some(tool.clone()),
            Some(Offer::Question(question)) => page.question = Some(question.clone()),
            None => return,
        }
        page.laptop_action_required = false;
    }
}

impl Sidebar {
    pub(crate) fn phone_decide(
        &mut self,
        action: &MobileAction,
        scopes: &MobileScopes,
        cx: &mut Context<Action>,
    ) -> Outcome {
        const STALE: &str = "Reload the request on your phone or answer on the computer.";
        let (id, generation, request, hash) = match action {
            MobileAction::Permission {
                thread_id,
                turn_generation,
                request_id,
                review_hash,
                ..
            }
            | MobileAction::AnswerQuestion {
                thread_id,
                turn_generation,
                request_id,
                review_hash,
                ..
            } => (thread_id, *turn_generation, request_id, review_hash),
            _ => return Err(STALE),
        };
        if !self.phone_visible(id) {
            return Err(STALE);
        }
        let key = self.threads[id].key;
        let review = self
            .live
            .as_mut()
            .and_then(|live| live.conversations.get_mut(&key))
            .filter(|s| s.running.is_some() && s.generation == generation)
            .and_then(|s| s.reviews.front_mut())
            .filter(|r| r.id == *request && r.accessible(scopes))
            .ok_or(STALE)?;
        let offer = review
            .remote
            .get()
            .and_then(Option::as_deref)
            .ok_or(STALE)?;
        let delivery = match (offer, &review.content, action) {
            (
                Offer::Tool(tool),
                Content::Tool { deliver, .. },
                MobileAction::Permission { decision, .. },
            ) if tool.review_hash == *hash => tool::respond(tool, *decision, deliver),
            (
                Offer::Question(q),
                Content::Question(form),
                MobileAction::AnswerQuestion { reply, .. },
            ) if q.review_hash == *hash => form.phone_answer(reply),
            _ => None,
        }
        .ok_or(STALE)?;
        review.begin(key, delivery, cx);
        Ok(Dispatch::Applied)
    }
}
