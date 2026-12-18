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
            let body = (!matches!(*method, "GET" | "DELETE")).then(|| json!({"query": "{ a }"}));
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
