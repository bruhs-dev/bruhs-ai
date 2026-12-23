use super::*;

fn direct_client() -> Result<reqwest::Client, ServerError> {
    http_client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(REQUEST_TIMEOUT)
        .build()
        .map_err(|error| ServerError::Client(Arc::new(error)))
}

impl ServerClient {
    pub fn local_owner_client(mut self) -> Result<Self, ServerError> {
        self.local_owner_base()?;
        self.http = Ok(direct_client()?);
        Ok(self)
    }

    pub(crate) fn local_owner_base(&self) -> Result<reqwest::Url, ServerError> {
        Self::local_base(&self.base)
    }

    pub(super) fn local_base(base: &str) -> Result<reqwest::Url, ServerError> {
        let url = reqwest::Url::parse(base)
            .map_err(|_| ServerError::Invalid("Invalid local server URL"))?;
        if url.scheme() != "http"
            || !matches!(url.host_str(), Some("127.0.0.1" | "[::1]"))
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || url.path() != "/"
            || url.port().is_none()
        {
            return Err(ServerError::Invalid("Local app context requires an HTTP server on 127.0.0.1 or [::1] with an explicit port."));
        }
        Ok(url)
    }

    pub(crate) async fn local_owner_http(&self) -> Result<ServerHttp<'_>, ServerError> {
        let client = self
            .local_context_http
            .get_or_try_init(|| async { direct_client() })
            .await?;
        Ok(self.server_http(client))
    }
}
