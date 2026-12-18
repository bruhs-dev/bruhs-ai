//! Reject browser-originated requests before handlers run, including simple
//! requests that CORS alone cannot prevent and loopback DNS rebinding via a
//! foreign Host.
//!
//! No browser talks to the daemon: only native clients holding the daemon
//! token call it, and bruhs-server reads its status for its own pages. So no
//! Origin is allowed at all (there is no CORS layer), and native clients, which send no
//! Origin, must still present the bearer token (see `auth`).
use axum::{
    extract::Request,
    http::{header, HeaderValue, StatusCode},
    middleware::Next,
    response::Response,
};

fn loopback_host(host: &str) -> bool {
    matches!(host, "127.0.0.1" | "localhost" | "[::1]")
        || (host.ends_with(".localhost")
            && host.split('.').all(|label| {
                !label.is_empty()
                    && label
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || c == b'-')
            }))
}

fn local_authority(value: &str) -> bool {
    value
        .parse::<axum::http::uri::Authority>()
        .is_ok_and(|authority| {
            !value.contains('@')
                && loopback_host(authority.host())
                && (authority.as_str() == authority.host() || authority.port_u16().is_some())
        })
}

pub async fn guard(request: Request, next: Next) -> Result<Response, StatusCode> {
    let headers = request.headers();
    let host = headers.get(header::HOST).and_then(|h| h.to_str().ok());
    if !host.is_some_and(local_authority)
        || headers.get_all(header::HOST).iter().count() != 1
        || headers.contains_key(header::ORIGIN)
        || headers
            .get("sec-fetch-site")
            .is_some_and(|v| v == "cross-site" || v == "same-site")
    {
        return Err(StatusCode::FORBIDDEN);
    }
    let mut response = next.run(request).await;
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response)
}

#[cfg(test)]
mod tests;
