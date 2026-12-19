use bruhs_models::{
    ids::ThreadId,
    workbench_handoff::{WorkItemHandoff, WorkItemHandoffRequest},
};
use bruhs_peel::chat::WorkbenchHost;

pub struct Fixture;

impl WorkbenchHost for Fixture {
    fn prepare(&self, _: &WorkItemHandoffRequest) -> Result<WorkItemHandoff, String> {
        Err("Workbench is not running.".into())
    }

    fn latest_run(&self, _: &str) -> Result<Option<(ThreadId, String)>, String> {
        Ok(None)
    }

    fn open(&self, _: &ThreadId) -> Result<(), String> {
        Err("Workbench is not running.".into())
    }
}
