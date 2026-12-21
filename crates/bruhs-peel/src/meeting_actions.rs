use bruhs_models::{
    logic::meeting_actions::{Action, Checkpoint, Expected},
    LocalFocusObservation, Meeting, SummaryGenerationRequest,
};

#[derive(Debug)]
pub struct Failure {
    pub message: &'static str,
    pub expected: Option<Box<Expected>>,
}

pub trait Host: Send + Sync {
    fn delete_recording(&self, _: &Meeting) -> Result<(), &'static str> {
        Err("This server does not support verified meeting deletion.")
    }
    fn local_focus(&self, meeting: &Meeting) -> Result<Vec<LocalFocusObservation>, &'static str>;
    fn chat(&self, meeting: &Meeting) -> Result<Meeting, &'static str>;
    fn pending(&self, meeting: &Meeting) -> Result<Option<SummaryGenerationRequest>, &'static str>;
    fn perform(
        &self,
        meeting: &Meeting,
        action: Action,
        checkpoint: &Checkpoint,
        model: Option<String>,
    ) -> Result<Meeting, Failure>;
}
