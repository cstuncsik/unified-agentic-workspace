use super::*;
use std::{
    fs::{self, File},
    path::PathBuf,
    time::Duration,
};

// A clock jump, suspended laptop or temporarily busy database cannot turn a
// live owner into a dead one. Only the kernel releasing its lock can do that.
struct Owner {
    id: String,
    path: PathBuf,
    file: File,
}
impl Owner {
    fn new(profile: &Profile) -> Result<Self, String> {
        let id = new_id();
        let path = profile
            .database()
            .with_file_name(format!("worker-{id}.lock"));
        let file = File::options()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|_| DB)?;
        file.try_lock().map_err(|_| DB)?;
        Ok(Self { id, path, file })
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        let _ = self.file.unlock();
        let _ = fs::remove_file(&self.path);
    }
}

pub(crate) fn recover(profile: &Profile, db: &mut Connection) -> Result<(), String> {
    let owners = db
        .prepare("SELECT id,owner FROM occurrences WHERE status='running'")
        .map_err(sql)?
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(sql)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql)?;
    for (id, owner) in owners {
        let key = uuid::Uuid::parse_str(&owner).map_err(|_| DB)?;
        let path = profile
            .database()
            .with_file_name(format!("worker-{key}.lock"));
        match File::options().read(true).write(true).open(&path) {
            Ok(file) if file.try_lock().is_err() => continue,
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => continue,
            _ => {}
        }
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(sql)?;
        if tx.query_row("SELECT EXISTS(SELECT 1 FROM occurrences WHERE id=?1 AND owner=?2 AND status='running')",params![id,owner],|r|r.get(0)).map_err(sql)? {
            scheduled::finish(&tx,&id,"uncertain",Some("Worker interrupted. A request or external action may have completed. Check before retrying."))?;
        }
        tx.commit().map_err(sql)?;
        let _ = fs::remove_file(path);
    }
    Ok(())
}

fn poll(engine: &Engine, id: &str, heartbeat: bool) -> Result<bool, String> {
    let db = engine.connection()?;
    if heartbeat {
        db.execute(
            "UPDATE occurrences SET heartbeat=unixepoch() WHERE id=?1",
            [id],
        )
        .map_err(sql)?;
    }
    let stop: bool = db
        .query_row(
            "SELECT stop_requested OR deadline<=unixepoch() FROM occurrences WHERE id=?1",
            [id],
            |r| r.get(0),
        )
        .map_err(sql)?;
    if stop {
        return Ok(true);
    }
    let mut children=db.prepare_cached("SELECT id FROM runs WHERE occurrence=?1 AND stop_requested AND status IN ('pending','streaming')").map_err(sql)?;
    for child in children
        .query_map([id], |r| r.get::<_, String>(0))
        .map_err(sql)?
    {
        engine.stop_chat(&child.map_err(sql)?)?;
    }
    Ok(false)
}

async fn run(engine: &Engine, job: &queue::Job) -> Result<(), String> {
    let mut timer = tokio::time::interval(Duration::from_millis(125));
    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let task = scheduled::execute(engine, job);
    tokio::pin!(task);
    let deadline = std::time::Instant::now() + Duration::from_secs(job.seconds.into());
    let mut ticks = 0;
    loop {
        tokio::select! {
            result=&mut task=>return result,
            _=timer.tick()=>{
                ticks+=1;
                if std::time::Instant::now()>=deadline || poll(engine,&job.id,ticks%16==0).unwrap_or(true){
                    // Never drop a process-owning future. It must reap the tree
                    // and either release or quarantine the checkout.
                    engine.stop_chat(&job.id)?;
                }
            }
        }
    }
}

fn complete(engine: &Engine, job: &queue::Job, result: Result<(), String>) -> Result<(), String> {
    let mut db = engine.connection()?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql)?;
    let (stopped, time): (bool, i64) = tx
        .query_row(
            "SELECT stop_requested,deadline-unixepoch() FROM occurrences WHERE id=?1",
            [&job.id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(sql)?;
    let message = result.as_ref().err().map(String::as_str);
    if message.is_some_and(|m| m.contains("cleanup unconfirmed")) {
        scheduled::finish(&tx, &job.id, "uncertain", message)?;
    } else if stopped {
        scheduled::finish(&tx, &job.id, "stopped", None)?;
    } else if time <= 0 && result.is_err() {
        scheduled::finish(&tx, &job.id, "failed", Some("Time limit reached."))?;
    } else if message == Some(scheduled::BUSY) {
        tx.execute("UPDATE occurrences SET status='waiting',owner=NULL,started=NULL,deadline=NULL WHERE id=?1",[&job.id]).map_err(sql)?;
    } else if message == Some(scheduled::PAUSED) {
        tx.execute("UPDATE occurrences SET status=CASE WHEN EXISTS(SELECT 1 FROM actions WHERE run_id=?1 AND status='approval' AND decision IS NULL) THEN 'approval' ELSE 'waiting' END,remaining=?2,owner=NULL,deadline=NULL WHERE id=?1",params![job.id,time.min(job.seconds as i64)]).map_err(sql)?;
    } else {
        scheduled::finish(&tx, &job.id, "failed", message)?;
    }
    tx.commit().map_err(sql)?;
    drop(db);
    if message != Some(scheduled::BUSY) {
        job.plan
            .notification
            .send(engine.profile(), &job.plan.timing.zone)
    }
    Ok(())
}

pub(super) fn drain(engine: &Engine) -> Result<(), String> {
    let queued=engine.connection()?.query_row("SELECT EXISTS(SELECT 1 FROM schedules WHERE state='enabled' AND next<=unixepoch()) OR EXISTS(SELECT 1 FROM occurrences WHERE status='waiting')",[],|r|r.get::<_,bool>(0)).map_err(sql)?;
    if !queued {
        return Ok(());
    }
    engine.recover_idle_desktop()?;
    let owner = Owner::new(engine.profile())?;
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| DB)?;
    while let Some(job) = queue::claim(engine, &owner.id, now())? {
        let result = rt.block_on(run(engine, &job));
        complete(engine, &job, result)?;
    }
    Ok(())
}
