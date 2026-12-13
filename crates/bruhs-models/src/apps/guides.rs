//! Each connector's guide: model-facing text `list_apps` returns for one
//! app (spec: "a short skill text loaded on demand"). Each names the base
//! address, says Bruhs adds the token, lists common calls, how the app
//! pages results, and which calls need Send as me or Can deliver, and ends
//! "Other endpoints are refused." At most 800 bytes each, and every call a
//! guide names is on its app's allowlist.

pub(super) const GITHUB: &str = "Base address https://api.github.com. Bruhs adds the token and API version headers. Put query parameters in query, not the path. Common calls: GET /repos/{owner}/{repo}/issues (query state, labels), GET /repos/{owner}/{repo}/pulls, GET /repos/{owner}/{repo}/issues/{n}/comments, GET /search/issues (query q), POST /repos/{owner}/{repo}/issues {title, body}, POST /repos/{owner}/{repo}/issues/{n}/comments {body}. Paging: per_page up to 100 and page; the link header names the next page. Issues, comments and reviews post as the owner and need Send as me or approval. Opening and merging pull requests and writing contents or refs count as delivery and need Full access with Can deliver. GraphQL (POST /graphql) takes queries only; make writes with REST. Other endpoints are refused.";

pub(super) const LINEAR: &str = "Base address https://api.linear.app. Bruhs adds the key. Everything is GraphQL: POST /graphql {query, variables}, with nothing in the URL query. Common queries: { viewer { id name } }, { issues(first: 50, filter: {...}) { nodes { identifier title state { name } } } }, { teams { nodes { id key } } }. Common mutations: issueCreate, issueUpdate, commentCreate. Paging: first and after, with pageInfo { hasNextPage endCursor }. Queries are reads. Every mutation is seen as the owner, so it needs Send as me or approval. Other endpoints are refused.";

pub(super) const STRIPE: &str = "Base address https://api.stripe.com. Bruhs adds the key. Stripe reads form fields, not JSON: pass every parameter in query, nested ones as metadata[key], and send no body. Common calls: GET /v1/customers (query email, limit), GET /v1/charges, GET /v1/payment_intents, GET /v1/invoices (query customer, status), GET /v1/balance, POST /v1/customers (query email, name). Paging: limit up to 100; pass the last id as starting_after while has_more is true. Charges, payments, captures, refunds, payouts, transfers, subscriptions, credit notes, invoices and invoice items can move money or email customers and need Send as me or approval. Customer, product and price changes are writes; a customer's balance, and its email once made, are refused. Other endpoints are refused.";

pub(super) const CLOUDFLARE: &str = "Base address https://api.cloudflare.com. Bruhs adds the token. Common calls: GET /client/v4/zones (query name), GET /client/v4/zones/{zone_id}/dns_records (query type, name), POST /client/v4/zones/{zone_id}/dns_records {type, name, content, ttl}, PATCH /client/v4/zones/{zone_id}/dns_records/{id} {content}, DELETE /client/v4/zones/{zone_id}/dns_records/{id}, GET /client/v4/accounts. Paging: page and per_page; result_info gives total_pages. DNS changes can redirect the owner's mail and sites, so they need Send as me or approval. Other endpoints are refused.";

pub(super) const SLACK: &str = "Base address https://slack.com. Bruhs adds the token. Methods live under /api/{method}; send reads as GET with query, writes as POST with a JSON body. Common calls: GET /api/conversations.list (query types, limit), GET /api/conversations.history (query channel, limit), GET /api/conversations.replies (query channel, ts), GET /api/users.info (query user), GET /api/search.messages (query query), POST /api/chat.postMessage {channel, text}. Check ok in every answer. Paging: limit, then pass response_metadata.next_cursor back as cursor. Posting, editing, scheduling and reactions act as the owner and need Send as me or approval; username and icon overrides are refused. Other endpoints are refused.";

pub(super) const FIGMA: &str = "Base address https://api.figma.com. Bruhs adds the token. Common calls: GET /v1/me, GET /v1/files/{key} (query depth, ids), GET /v1/files/{key}/nodes (query ids), GET /v1/images/{key} (query ids, format), GET /v1/files/{key}/comments, GET /v1/projects/{id}/files. Paging: most reads return everything; ask for less with depth or ids. Comments and reactions (POST /v1/files/{key}/comments) post as the owner and need Send as me or approval. Other endpoints are refused.";

#[cfg(test)]
mod tests {
    use super::super::{classify, AppAction, AppCall, APP_METHODS, CONNECTORS};

    /// Every guide's last sentence (ruling A).
    const REFUSED_LINE: &str = "Other endpoints are refused.";
    use serde_json::json;
    use std::collections::BTreeMap;

    #[test]
    fn each_guide_names_its_address_paging_and_what_asks() {
        for connector in &CONNECTORS {
            let base = format!("https://{}", connector.host);
            let guide = connector.guide;
            let id = connector.id;
            assert!(guide.starts_with(&format!("Base address {base}")), "{id}");
            assert!(
                guide.contains("Bruhs adds the") && guide.contains("Paging:"),
                "{id}"
            );
            assert!(guide.ends_with(REFUSED_LINE), "{id}");
            assert!(guide.len() <= 800, "{id} is {} bytes", guide.len());
            let classes: Vec<AppAction> = connector
                .endpoints
                .iter()
                .map(|endpoint| endpoint.action)
                .chain(connector.graphql.and_then(|graphql| graphql.mutation.ok()))
                .collect();
            let sends = classes.contains(&AppAction::SendAsOwner);
            assert_eq!(guide.contains("Send as me or approval"), sends, "{id}");
            let delivers = classes.contains(&AppAction::Delivery);
            assert_eq!(guide.contains("count as delivery"), delivers, "{id}");
        }
    }

    /// Every "METHOD /path" a guide teaches is on its app's allowlist, with
    /// placeholders filled in.
    #[test]
    fn every_call_a_guide_names_is_allowed() {
        for connector in &CONNECTORS {
            let words: Vec<&str> = connector.guide.split_whitespace().collect();
            let mut named = 0;
            for pair in words.windows(2) {
                let [method, path] = pair else { continue };
                if !APP_METHODS.contains(method) || !path.starts_with('/') {
                    continue;
                }
                let path = path.trim_end_matches([',', '.', ')']);
                let filled: String = path
                    .split('/')
                    .map(|segment| match segment.find('{') {
                        Some(open) => {
                            let close = segment.rfind('}').map_or(segment.len(), |close| close + 1);
                            format!("{}app1{}", &segment[..open], &segment[close..])
                        }
                        None => segment.to_string(),
                    })
                    .collect::<Vec<_>>()
                    .join("/");
                let body =
                    (!matches!(*method, "GET" | "DELETE")).then(|| json!({"query": "{ a }"}));
                let call = AppCall {
                    app: connector.id.into(),
                    account: None,
                    method: (*method).into(),
                    path: filled.clone(),
                    query: BTreeMap::new(),
                    body,
                };
                assert!(
                    classify(connector, &call).is_ok(),
                    "{} {method} {filled}",
                    connector.id
                );
                named += 1;
            }
            assert!(
                named >= 3 || connector.id == "linear",
                "{} names {named} calls",
                connector.id
            );
        }
    }
}
