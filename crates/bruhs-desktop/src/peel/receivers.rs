use bruhs_models::telemetry::{ExportSettings, SetEndpoint};
use bruhs_peel::chat::ReceiverHost;

pub(super) struct Host(pub(super) tokio::runtime::Handle);

impl ReceiverHost for Host {
    fn settings(&self, change: Option<&SetEndpoint>) -> Result<ExportSettings, &'static str> {
        let owner = super::automations::owner()
            .map_err(|_| "Connect to the local owner service to manage receivers.")?;
        self.0.block_on(owner.export_settings(change)).map_err(|_| {
            if change.is_some() {
                "Could not save the receiver. Check the owner connection and try again."
            } else {
                "Could not load receivers from the local owner service."
            }
        })
    }

    fn check(&self, change: &SetEndpoint) -> Result<(), &'static str> {
        let owner = super::automations::owner()
            .map_err(|_| "Connect to the local owner service to check a receiver.")?;
        self.0
            .block_on(owner.check_export_endpoint(change))
            .map_err(|_| "No response from the receiver. Check the URL and try again.")
    }
}
