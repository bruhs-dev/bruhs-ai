use bruhs_models::{agent_extensions::UsageLimitSnapshot, Uuid};
use bruhs_peel::chat::LimitHost;

pub(super) struct Host(pub(super) tokio::runtime::Handle);

impl LimitHost for Host {
    fn read(
        &self,
        environment: Option<&str>,
        provider: Option<&str>,
    ) -> Result<UsageLimitSnapshot, String> {
        let owner = super::automations::owner()?;
        self.0
            .block_on(owner.usage_limits(environment, provider))
            .map_err(|_| {
                "Unable to read subscription limits. Check the desktop connection and retry.".into()
            })
    }

    fn redeem(&self, handle: Uuid) -> Result<String, String> {
        let owner = super::automations::owner()?;
        self.0
            .block_on(owner.redeem_usage_credit(handle))
            .map_err(|_| "Could not confirm the reset. Refresh limits before trying again.".into())
    }

    fn manage(&self, url: &str) -> bool {
        self.0.block_on(super::open_browser(url))
    }
}
