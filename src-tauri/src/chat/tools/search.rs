use super::{safe, Citation};
use reqwest::header::{HeaderValue, ACCEPT};
use serde_json::Value;
use std::time::Duration;

const INVALID: &str = "Invalid search response. Check the search API and JSON support.";
const NETWORK: &str = "Search failed. Check the endpoint, API key and connection.";

pub(crate) fn source(url: &str) -> Result<String, String> {
    let err = "This source is not a safe web address.";
    let parsed = url::Url::parse(url).map_err(|_| err)?;
    if url.len() > 2048
        || !matches!(parsed.scheme(), "https" | "http")
        || parsed.host().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || url.chars().any(char::is_control)
        || !safe(url)
    {
        return Err(err.into());
    }
    Ok(parsed.to_string())
}

pub(super) async fn query(
    endpoint: &str,
    key: Option<&str>,
    q: &str,
) -> Result<(String, Vec<Citation>), String> {
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|_| NETWORK)?;
    let mut request = client
        .get(endpoint)
        .header(ACCEPT, "application/json")
        .query(&[("q", q)]);
    if let Some(key) = key {
        let mut auth = HeaderValue::from_str(key).map_err(|_| NETWORK)?;
        auth.set_sensitive(true);
        request = request
            .header("X-Subscription-Token", auth)
            .query(&[("count", "5")]);
    } else {
        request = request.query(&[("format", "json")]);
    }
    let mut response = request.send().await.map_err(|_| NETWORK)?;
    if !response.status().is_success() {
        return Err(NETWORK.into());
    }
    let mut data = vec![];
    while let Some(chunk) = response.chunk().await.map_err(|_| NETWORK)? {
        if data.len() + chunk.len() > 1024 * 1024 {
            return Err("Search exceeded the 1 MiB limit.".into());
        }
        data.extend_from_slice(&chunk);
    }
    let body: Value = crate::strict_json::parse(&data).map_err(|_| INVALID)?;
    let results = if key.is_some() {
        &body["web"]["results"]
    } else {
        &body["results"]
    };
    let mut citations = vec![];
    let mut findings = String::new();
    for item in results.as_array().ok_or(INVALID)?.iter().take(5) {
        // Inspect the full fields before clipping or normalizing URLs. A
        // credential can straddle the excerpt boundary.
        if ["url", "title", "description", "content"]
            .iter()
            .filter_map(|k| item[*k].as_str())
            .any(|field| !safe(field) || key.is_some_and(|secret| field.contains(secret)))
        {
            continue;
        }
        let Ok(url) = source(item["url"].as_str().unwrap_or_default()) else {
            continue;
        };
        let title: String = item["title"]
            .as_str()
            .unwrap_or(&url)
            .chars()
            .take(180)
            .collect();
        let excerpt: String = item[if key.is_some() {
            "description"
        } else {
            "content"
        }]
        .as_str()
        .unwrap_or_default()
        .chars()
        .take(750)
        .collect();
        let entry = format!("{} · {url}\n{excerpt}\n", title);
        if key.is_some_and(|k| entry.contains(k)) || !safe(&entry) {
            continue;
        }
        citations.push(Citation { url, title });
        findings.push_str(&entry);
    }
    if findings.is_empty() {
        findings = "No usable sources found.".into()
    }
    Ok((findings, citations))
}
