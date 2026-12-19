use super::{open_browser, server_client::ServerClient};
use bruhs_models::{
    ids::ThreadId,
    workbench_handoff::{WorkItemHandoff, WorkItemHandoffRequest},
};
use bruhs_peel::chat::WorkbenchHost;
use tokio::runtime::Handle;

pub(super) struct Host(pub Handle);

pub(super) fn handoff_url(base: &str, id: &ThreadId) -> String {
    format!(
        "{}/api/workbench/ui#handoff={id}",
        base.trim_end_matches('/')
    )
}

impl WorkbenchHost for Host {
    fn prepare(&self, request: &WorkItemHandoffRequest) -> Result<WorkItemHandoff, String> {
        self.0
            .block_on(ServerClient::workbench_client().prepare_work_item_handoff(request))
            .map_err(|error| error.to_string())
    }

    fn latest_run(&self, item_id: &str) -> Result<Option<(ThreadId, String)>, String> {
        self.0
            .block_on(ServerClient::workbench_client().latest_work_item_run(item_id))
            .map_err(|error| error.to_string())
    }

    fn open(&self, id: &ThreadId) -> Result<(), String> {
        let base = std::env::var("BRUHS_SERVER_URL")
            .unwrap_or_else(|_| super::server_client::DEFAULT_SERVER_URL.into());
        if self.0.block_on(open_browser(&handoff_url(&base, id))) {
            Ok(())
        } else {
            Err("Could not open Workbench in the browser.".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handoff_links_open_the_server_workbench_page() {
        let id = ThreadId::try_from("01J0000000000000000000000A".to_owned()).unwrap();
        assert_eq!(
            handoff_url("http://127.0.0.1:3001/", &id),
            "http://127.0.0.1:3001/api/workbench/ui#handoff=01J0000000000000000000000A"
        );
    }
}
