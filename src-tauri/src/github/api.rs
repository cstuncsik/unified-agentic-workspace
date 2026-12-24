//! Read-only REST adapter. Endpoints are assembled from validated identifiers,
//! never from a remote URL, a Link header or an API-supplied browser URL.
use super::{Part, Pull, Target};
use crate::{
    checkouts::{git, Checkout},
    strict_json,
    util::now_rfc3339,
};
use reqwest::{Client, StatusCode};
use serde_json::Value;
use std::{collections::HashMap, time::Duration};

const INVALID: &str = "Unexpected GitHub response. Refresh to try again.";
const OFFLINE: &str = "Offline. Couldn’t reach GitHub.";
const TOO_LARGE: &str = "Too many results to summarize. Check GitHub.";
const AMBIGUOUS: &str = "Multiple possible pull requests. Paste a pull request URL.";
const NO_REMOTE: &str = "GitHub remote unavailable. Paste a pull request URL.";
const URL_ERROR: &str = "Use a URL like https://github.com/owner/repo/pull/42.";

pub(super) struct Api {
    client: Client,
    origin: String,
    pub token: String,
}

fn name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 100
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}

fn repository(s: &str) -> bool {
    s.split_once('/').is_some_and(|(owner, repo)| {
        name(owner)
            && repo.len() <= 100
            && !matches!(repo, "" | "." | "..")
            && repo
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.'))
    })
}

impl Target {
    pub fn parse(url: &str) -> Result<Self, String> {
        let suffix = url.strip_prefix("https://github.com/").ok_or(URL_ERROR)?;
        let (repo, number) = suffix
            .strip_suffix('/')
            .unwrap_or(suffix)
            .rsplit_once("/pull/")
            .ok_or(URL_ERROR)?;
        let number = number
            .parse::<i64>()
            .ok()
            .filter(|n| n.to_string() == number)
            .ok_or(URL_ERROR)?;
        Self::new(repo.to_string(), number)
    }
    pub fn new(repo: String, number: i64) -> Result<Self, String> {
        if !repository(&repo) || !(1..=i32::MAX.into()).contains(&number) {
            return Err(URL_ERROR.into());
        }
        Ok(Self {
            repository: repo.to_ascii_lowercase(),
            number,
        })
    }
    pub fn url(&self) -> String {
        format!(
            "https://github.com/{}/pull/{}",
            self.repository, self.number
        )
    }
}

fn remote(url: &str) -> Result<String, String> {
    let raw = [
        "git@github.com:",
        "ssh://git@github.com/",
        "https://github.com/",
    ]
    .iter()
    .find_map(|prefix| url.strip_prefix(prefix))
    .ok_or(NO_REMOTE)?;
    let raw = raw.strip_suffix('/').unwrap_or(raw);
    let repo = raw.strip_suffix(".git").unwrap_or(raw);
    repository(repo)
        .then(|| repo.to_ascii_lowercase())
        .ok_or_else(|| NO_REMOTE.into())
}

#[derive(Debug, PartialEq)]
pub(super) struct Branch {
    base: String,
    head: String,
    name: String,
}
impl Branch {
    pub fn read(c: &Checkout) -> Result<Self, String> {
        let url = |key| git(c, &["config", "--local", "--no-includes", "--get-all", key]);
        let head = remote(
            url("remote.origin.url")
                .map_err(|_| NO_REMOTE)?
                .trim_end_matches(['\n', '\r']),
        )?;
        let base = match url("remote.upstream.url") {
            Ok(v) => remote(v.trim_end_matches(['\n', '\r']))?,
            Err(_) => head.clone(),
        };
        let name = git(c, &["symbolic-ref", "--quiet", "HEAD"])
            .ok()
            .and_then(|s| {
                s.trim_end_matches(['\n', '\r'])
                    .strip_prefix("refs/heads/")
                    .map(str::to_owned)
            })
            .filter(|s| !s.is_empty() && s.len() <= 1024 && !s.chars().any(char::is_control))
            .ok_or("No live branch. Paste a pull request URL.")?;
        Ok(Self { base, head, name })
    }
    fn matches(&self, item: &Value) -> bool {
        let repo = |side: &str| item[side]["repo"]["full_name"].as_str().unwrap_or("");
        repo("base").eq_ignore_ascii_case(&self.base)
            && repo("head").eq_ignore_ascii_case(&self.head)
            && item["head"]["ref"] == self.name
    }
}

impl Api {
    pub fn new(origin: String, token: String) -> Result<Self, String> {
        if token.is_empty() || token.len() > 4096 || !token.bytes().all(|b| b.is_ascii_graphic()) {
            return Err("Enter a GitHub token without spaces.".into());
        }
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .no_proxy()
            .timeout(Duration::from_secs(12))
            .user_agent("Unified-Agentic-Workspace")
            .build()
            .map_err(|_| OFFLINE)?;
        Ok(Self {
            client,
            origin,
            token,
        })
    }
    async fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<(Value, bool), String> {
        let mut req = self.client.get(format!("{}{path}", self.origin));
        if !query.is_empty() {
            req = req.query(query);
        }
        let mut response = req
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2026-03-10")
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(|_| OFFLINE)?;
        match response.status() {
            StatusCode::OK => {}
            StatusCode::TOO_MANY_REQUESTS | StatusCode::FORBIDDEN
                if response.status() == StatusCode::TOO_MANY_REQUESTS
                    || response
                        .headers()
                        .get("x-ratelimit-remaining")
                        .is_some_and(|v| v == "0") =>
            {
                return Err("GitHub rate limit reached. Try again later.".into())
            }
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
                return Err("Unauthorized. Check your GitHub token and repository access.".into())
            }
            StatusCode::NOT_FOUND => {
                return Err("Missing or private. Check the URL and GitHub access.".into())
            }
            status if status.is_server_error() => {
                return Err("GitHub unavailable. Try again later.".into())
            }
            _ => return Err(INVALID.into()),
        }
        let more = response
            .headers()
            .get_all("link")
            .iter()
            .any(|h| h.to_str().is_ok_and(|s| s.contains("rel=\"next\"")));
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| OFFLINE)? {
            if bytes.len() + chunk.len() > 4 * 1024 * 1024 {
                return Err(TOO_LARGE.into());
            }
            bytes.extend_from_slice(&chunk);
        }
        let value = strict_json::parse(&bytes).map_err(|_| INVALID)?;
        if strict_json::echoes(&value, &self.token) {
            return Err(INVALID.into());
        }
        Ok((value, more))
    }
    pub async fn login(&self) -> Result<String, String> {
        self.get("/user", &[]).await?.0["login"]
            .as_str()
            .filter(|v| name(v))
            .map(str::to_owned)
            .ok_or_else(|| INVALID.into())
    }
    pub async fn discover(&self, branch: &Branch) -> Result<Pull, String> {
        let owner = branch.head.split_once('/').ok_or(NO_REMOTE)?.0;
        let head = format!("{owner}:{}", branch.name);
        let (value, more) = self
            .get(
                &format!("/repos/{}/pulls", branch.base),
                &[("head", &head), ("state", "all"), ("per_page", "100")],
            )
            .await?;
        if more {
            return Err(AMBIGUOUS.into());
        }
        let mut found = value
            .as_array()
            .ok_or(INVALID)?
            .iter()
            .filter(|item| branch.matches(item));
        let item = found.next().ok_or("No matching pull request.")?;
        if found.next().is_some() {
            return Err(AMBIGUOUS.into());
        }
        let target = Target::new(branch.base.clone(), item["number"].as_i64().ok_or(INVALID)?)?;
        pull(item, target)
    }
    pub async fn details(&self, target: Target) -> Result<Pull, String> {
        let (value, _) = self
            .get(
                &format!("/repos/{}/pulls/{}", target.repository, target.number),
                &[],
            )
            .await?;
        pull(&value, target)
    }
    pub async fn summary(&self, part: Part, pull: &Pull) -> Result<String, String> {
        let repo = &pull.target.repository;
        let path = match part {
            Part::Reviews => format!("/repos/{repo}/pulls/{}/reviews", pull.target.number),
            Part::Checks => format!("/repos/{repo}/commits/{}/check-runs", pull.head),
            Part::Pull => return Err(INVALID.into()),
        };
        let (value, more) = self.get(&path, &[("per_page", "100")]).await?;
        if more {
            return Err(TOO_LARGE.into());
        }
        if matches!(part, Part::Checks) {
            checks(&value, &pull.head)
        } else {
            reviews(&value, &pull.head)
        }
    }
}

pub(super) fn valid_sha(s: &str) -> bool {
    matches!(s.len(), 40 | 64) && s.bytes().all(|c| c.is_ascii_hexdigit())
}

fn pull(item: &Value, target: Target) -> Result<Pull, String> {
    if item["number"] != target.number
        || !item["base"]["repo"]["full_name"]
            .as_str()
            .is_some_and(|r| r.eq_ignore_ascii_case(&target.repository))
    {
        return Err(INVALID.into());
    }
    let title=item["title"].as_str().filter(|s|s.len()<=2048).ok_or(INVALID)?
        .replace(|c:char|c.is_control()||matches!(c,'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')," ");
    let head = item["head"]["sha"]
        .as_str()
        .filter(|s| valid_sha(s))
        .ok_or(INVALID)?;
    let state = match item["state"].as_str() {
        Some("closed") if item["merged"] == true || item["merged_at"].is_string() => "merged",
        Some("closed") => "closed",
        Some("open") if item["draft"] == true => "draft",
        Some("open") => "open",
        _ => return Err(INVALID.into()),
    };
    Ok(Pull {
        target,
        title,
        state: state.into(),
        head: head.into(),
        updated: now_rfc3339(),
        checks: None,
        reviews: None,
    })
}

fn checks(value: &Value, head: &str) -> Result<String, String> {
    let runs = value["check_runs"].as_array().ok_or(INVALID)?;
    if value["total_count"].as_u64() != Some(runs.len() as u64) {
        return Err(TOO_LARGE.into());
    }
    if runs.is_empty() {
        return Ok("None reported".into());
    }
    let (mut failed, mut pending, mut skipped) = (0, 0, 0);
    for run in runs {
        if run.get("head_sha").is_some_and(|sha| sha != head) {
            return Err(INVALID.into());
        }
        match (run["status"].as_str(), run["conclusion"].as_str()) {
            (Some("completed"), Some("success")) => {}
            (Some("completed"), Some("neutral" | "skipped")) => skipped += 1,
            (Some("completed"), Some(_)) => failed += 1,
            (Some(_), None) => pending += 1,
            _ => return Err(INVALID.into()),
        }
    }
    let mut labels = vec![];
    for (n, text) in [
        (runs.len() - failed - pending - skipped, "passed"),
        (failed, "failed"),
        (pending, "pending"),
        (skipped, "neutral or skipped"),
    ] {
        if n > 0 {
            labels.push(format!("{n} {text}"))
        }
    }
    Ok(labels.join(" · "))
}

// This is a summary of submitted reviews on this head, not a merge decision.
fn reviews(value: &Value, head: &str) -> Result<String, String> {
    let mut decisions = HashMap::new();
    for review in value.as_array().ok_or(INVALID)? {
        if review["commit_id"] != head {
            continue;
        }
        let Some(user) = review["user"]["id"].as_u64() else {
            continue;
        };
        match review["state"].as_str() {
            Some("APPROVED") => {
                decisions.insert(user, true);
            }
            Some("CHANGES_REQUESTED") => {
                decisions.insert(user, false);
            }
            Some("DISMISSED") => {
                decisions.remove(&user);
            }
            _ => {}
        }
    }
    let approved = decisions.values().filter(|&&v| v).count();
    let changes = decisions.len() - approved;
    Ok(match (approved, changes) {
        (0, 0) => "No decisions on this head".into(),
        (_, 0) => format!("{approved} approved"),
        _ => format!("{approved} approved · {changes} requested changes"),
    })
}
