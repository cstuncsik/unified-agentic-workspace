//! One ledger per root. Descendants draw from *all* enclosing request budgets.
//! Keep the whole reservation even on ambiguous failures. Never infer a refund.
use super::{sql, Engine, DATABASE};
use crate::{accounts::Account, providers};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::{watch, Semaphore};

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Limits {
    pub seconds: u32,
    pub requests: u32,
    pub concurrency: u32,
    pub depth: u32,
    pub children: u32,
    pub spend_usd: Option<f64>,
}
const CAP:&str="Cannot guarantee this spending limit. Use gpt-4o-mini at the standard OpenAI endpoint without external tools, or explicitly choose time and request limits only.";
const EXHAUSTED: &str =
    "The shared request or spending limit was reached. No further request was sent.";

impl Limits {
    pub fn validate(&self, account: &Account, model: &str, external: bool) -> Result<(), String> {
        if !(5..=3600).contains(&self.seconds)
            || !(1..=64).contains(&self.requests)
            || !(1..=8).contains(&self.concurrency)
            || self.depth > 5
            || self.children > 24
        {
            return Err("Check the time, request and delegation limits.".into());
        }
        if let Some(usd) = self.spend_usd {
            if !usd.is_finite()
                || usd <= 0.
                || usd > 100000.
                || external
                || providers::max_cost_micros(account, model).is_none()
            {
                return Err(CAP.into());
            }
            if usd * 1e6 < providers::max_cost_micros(account, model).unwrap_or_default() as f64 {
                return Err("This cap is too small to reserve one full model request.".into());
            }
        }
        Ok(())
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Budget {
    seconds: u32,
    request_limit: u32,
    limits: Limits,
    requests: u32,
    children: u32,
    depth: u32,
    deadline: String,
    reserved_usd: f64,
}

#[derive(Default)]
struct Ledger {
    requests: u32,
    children: u32,
    micros: u64,
    remaining: HashMap<String, u32>,
}
struct Tree {
    root: String,
    limits: Limits,
    ledger: Mutex<Ledger>,
    slots: Semaphore,
}
#[derive(Clone)]
pub(crate) struct Share {
    seconds: u32,
    request_limit: u32,
    tree: Arc<Tree>,
    lineage: Vec<String>,
    until: tokio::time::Instant,
    deadline: DateTime<Utc>,
}

impl Share {
    pub fn new(run: &str, limits: Limits) -> Self {
        let time = Duration::from_secs(limits.seconds.into());
        let slots = Semaphore::new(limits.concurrency as usize);
        Self {
            seconds: limits.seconds,
            request_limit: limits.requests,
            tree: Arc::new(Tree {
                root: run.into(),
                limits,
                ledger: Mutex::default(),
                slots,
            }),
            lineage: vec![],
            until: tokio::time::Instant::now() + time,
            deadline: Utc::now() + time,
        }
    }
    pub fn restore(&mut self, engine: &Engine, seconds: u32) -> Result<(), String> {
        let raw = engine
            .connection()?
            .query_row(
                "SELECT budget FROM runs WHERE id=?1",
                [&self.tree.root],
                |r| r.get::<_, String>(0),
            )
            .map_err(sql)?;
        let budget: Budget = serde_json::from_str(&raw).map_err(|_| DATABASE)?;
        if self.limits() != &budget.limits || seconds == 0 {
            return Err(EXHAUSTED.into());
        }
        let left = Duration::from_secs(seconds.into());
        self.until = tokio::time::Instant::now() + left;
        self.deadline = Utc::now() + left;
        let mut ledger = self.tree.ledger.lock().map_err(|_| DATABASE)?;
        ledger.requests = budget.requests;
        ledger.children = budget.children;
        ledger.micros = (budget.reserved_usd * 1e6).round() as u64;
        Ok(())
    }
    pub fn depth(&self) -> u32 {
        self.lineage.len() as u32
    }
    pub fn live(&self) -> bool {
        tokio::time::Instant::now() < self.until
    }
    pub fn timer(&self, tx: watch::Sender<bool>) -> tokio::task::JoinHandle<()> {
        let until = self.until;
        tokio::spawn(async move {
            tokio::time::sleep_until(until).await;
            tx.send_replace(true);
        })
    }
    pub fn limits(&self) -> &Limits {
        &self.tree.limits
    }
    pub fn child(
        &self,
        engine: &Engine,
        id: &str,
        seconds: u32,
        requests: u32,
        begin: impl FnOnce(&rusqlite::Transaction<'_>) -> Result<(), String>,
    ) -> Result<Option<Self>, String> {
        let mut ledger = self.tree.ledger.lock().map_err(|_| DATABASE)?;
        if !self.live()
            || self.depth() >= self.limits().depth
            || ledger.children >= self.limits().children
            || ledger.requests >= self.limits().requests
            || self
                .lineage
                .iter()
                .any(|p| ledger.remaining.get(p) == Some(&0))
        {
            return Ok(None);
        }
        // Keep the same lock order as reserve and attach. Publish the new
        // count only if the approved child was created in this transaction.
        let mut db = engine.connection()?;
        let tx = db.transaction().map_err(sql)?;
        begin(&tx)?;
        tx.execute(
            "UPDATE runs SET budget=json_set(budget,'$.children',?2) WHERE root_run=?1",
            rusqlite::params![self.tree.root, ledger.children + 1],
        )
        .map_err(sql)?;
        tx.commit().map_err(sql)?;
        ledger.children += 1;
        ledger.remaining.insert(id.into(), requests);
        let mut child = self.clone();
        child.seconds = seconds.min(self.seconds);
        child.request_limit = requests.min(self.request_limit);
        child.lineage.push(id.into());
        let time = Duration::from_secs(seconds.into());
        child.until = self.until.min(tokio::time::Instant::now() + time);
        child.deadline = self.deadline.min(Utc::now() + time);
        Ok(Some(child))
    }
    fn take(
        &self,
        account: &Account,
        model: &str,
    ) -> Result<std::sync::MutexGuard<'_, Ledger>, String> {
        let mut ledger = self.tree.ledger.lock().map_err(|_| DATABASE)?;
        if !self.live()
            || ledger.requests >= self.limits().requests
            || self
                .lineage
                .iter()
                .any(|id| ledger.remaining.get(id).copied().unwrap_or_default() == 0)
        {
            return Err(EXHAUSTED.into());
        }
        if let Some(cap) = self.limits().spend_usd {
            let total = ledger.micros + providers::max_cost_micros(account, model).ok_or(CAP)?;
            if total > (cap * 1e6).floor() as u64 {
                return Err(EXHAUSTED.into());
            }
            ledger.micros = total;
        }
        ledger.requests += 1;
        for id in &self.lineage {
            if let Some(n) = ledger.remaining.get_mut(id) {
                *n -= 1
            }
        }
        Ok(ledger)
    }
    pub fn reserve(&self, engine: &Engine, account: &Account, model: &str) -> Result<(), String> {
        let ledger = self.take(account, model)?;
        self.record(engine, &ledger)
    }
    pub async fn slot(
        &self,
        mut cancel: watch::Receiver<bool>,
    ) -> Result<tokio::sync::SemaphorePermit<'_>, String> {
        tokio::select! {biased;
            _=cancel.wait_for(|v|*v)=>Err("Stopped.".into()),
            slot=self.tree.slots.acquire()=>slot.map_err(|_|DATABASE.into())
        }
    }
    fn record(&self, engine: &Engine, ledger: &Ledger) -> Result<(), String> {
        engine.connection()?.execute(
            "UPDATE runs SET budget=json_set(budget,'$.requests',?2,'$.children',?3,'$.reservedUsd',?4)
            WHERE root_run=?1",rusqlite::params![self.tree.root,ledger.requests,ledger.children,ledger.micros as f64/1e6]).map_err(sql)?;
        Ok(())
    }
    pub fn attach(&self, engine: &Engine, id: &str) -> Result<(), String> {
        let ledger = self.tree.ledger.lock().map_err(|_| DATABASE)?;
        let budget = Budget {
            seconds: self.seconds,
            request_limit: self.request_limit,
            limits: self.limits().clone(),
            requests: ledger.requests,
            children: ledger.children,
            depth: self.depth(),
            deadline: self.deadline.to_rfc3339(),
            reserved_usd: ledger.micros as f64 / 1e6,
        };
        engine
            .connection()?
            .execute(
                "UPDATE runs SET budget=?2,root_run=?3,activity='waiting' WHERE id=?1",
                rusqlite::params![
                    id,
                    serde_json::to_string(&budget).map_err(|_| DATABASE)?,
                    self.tree.root
                ],
            )
            .map_err(sql)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{accounts::Provider, engine::Profile};
    use std::sync::Barrier;

    fn limits() -> Limits {
        Limits {
            seconds: 30,
            requests: 8,
            concurrency: 1,
            depth: 2,
            children: 3,
            spend_usd: Some(0.06),
        }
    }
    fn account() -> Account {
        Account {
            id: "example".into(),
            provider: Provider::OpenAi,
            endpoint: "https://api.openai.com/v1".into(),
            name: "Test".into(),
            revision: 1,
            models: vec![],
            manual_models: vec![],
            has_key: false,
        }
    }

    #[test]
    fn worst_case_reservations_are_atomic_across_racing_descendants() {
        let dir = tempfile::tempdir().unwrap();
        let engine = Engine::open(Profile::isolated(dir.path()).unwrap()).unwrap();
        let root = Share::new("root", limits());
        let a = root
            .child(&engine, "alpha", 9, 4, |_| Ok(()))
            .unwrap()
            .unwrap();
        let b = root
            .child(&engine, "beta", 12, 4, |_| Ok(()))
            .unwrap()
            .unwrap();
        let barrier = Barrier::new(8);
        let provider = account();
        std::thread::scope(|scope| {
            let attempts: Vec<_> = (0..8)
                .map(|i| {
                    let share = if i % 2 == 0 { &a } else { &b };
                    let gate = &barrier;
                    let account = &provider;
                    scope.spawn(move || {
                        gate.wait();
                        share.take(account, "gpt-4o-mini").is_ok()
                    })
                })
                .collect();
            assert_eq!(
                attempts
                    .into_iter()
                    .map(|t| t.join().unwrap())
                    .filter(|&v| v)
                    .count(),
                2
            );
        });
        let ledger = root.tree.ledger.lock().unwrap();
        assert_eq!((ledger.requests, ledger.micros), (2, 58062));
    }
    #[test]
    fn hard_cap_never_degrades_to_an_estimate() {
        let mut provider = account();
        assert!(limits().validate(&provider, "gpt-4o-mini", false).is_ok());
        assert!(limits().validate(&provider, "gpt-4o-mini", true).is_err());
        assert!(limits().validate(&provider, "gpt-4o", false).is_err());
        provider.endpoint = "http://127.0.0.1:2345/v1".into();
        assert!(limits().validate(&provider, "gpt-4o-mini", false).is_err());
        assert!(Share::new("root", limits())
            .take(&provider, "gpt-4o-mini")
            .is_err());
    }
    #[tokio::test]
    async fn descendants_cannot_reset_parent_slots_deadline_turns_or_recursion() {
        let dir = tempfile::tempdir().unwrap();
        let engine = Engine::open(Profile::isolated(dir.path()).unwrap()).unwrap();
        let root = Share::new("root", limits());
        let a = root
            .child(&engine, "alpha", 10, 1, |_| Ok(()))
            .unwrap()
            .unwrap();
        let b = a
            .child(&engine, "beta", 60, 8, |_| Ok(()))
            .unwrap()
            .unwrap();
        let c = root
            .child(&engine, "gamma", 45, 3, |_| Ok(()))
            .unwrap()
            .unwrap();
        assert_eq!(b.until, a.until);
        assert_eq!(c.until, root.until);
        assert!(b
            .child(&engine, "too-deep", 1, 1, |_| Ok(()))
            .unwrap()
            .is_none());
        assert!(root
            .child(&engine, "too-many", 1, 1, |_| Ok(()))
            .unwrap()
            .is_none());
        let (stop, rx) = watch::channel(false);
        let permit = a.slot(rx.clone()).await.unwrap();
        assert!(b.tree.slots.try_acquire().is_err());
        stop.send_replace(true);
        assert!(b.slot(rx).await.is_err());
        drop(permit);
        assert!(c.tree.slots.try_acquire().is_ok());
        assert!(b.take(&account(), "gpt-4o-mini").is_ok());
        assert!(a.take(&account(), "gpt-4o-mini").is_err());
        assert!(b.take(&account(), "gpt-4o-mini").is_err());
        assert!(c.take(&account(), "gpt-4o-mini").is_ok());
    }
}
