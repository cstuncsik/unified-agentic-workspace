//! Rehearsal helpers. Never linked into UAW, exposed over IPC or installed.
use base64::{engine::general_purpose::STANDARD, Engine as _};
use minisign_verify::{PublicKey, Signature};
use rusqlite::Connection;
use serde_json::json;
use std::{env, error::Error, fs, io::Read, path::Path};
use uaw_lib::engine::{Engine, Profile, KEYCHAIN_SERVICE};

type Result = std::result::Result<(), Box<dyn Error>>;

fn decode(path: &str) -> std::result::Result<String, Box<dyn Error>> {
    Ok(String::from_utf8(
        STANDARD.decode(fs::read_to_string(path)?.trim())?,
    )?)
}

fn verify(public: &str, file: &str, signature: &str) -> Result {
    let public = PublicKey::decode(&decode(public)?)?;
    let signature = Signature::decode(&decode(signature)?)?;
    let mut verifier = public.verify_stream(&signature)?;
    let mut file = fs::File::open(file)?;
    let mut buffer = [0; 65536];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        verifier.update(&buffer[..read]);
    }
    verifier.finalize()?;
    Ok(())
}

// This runs after a clean GUI boot on a disposable hosted runner. Bind the
// fixture to the just-created database, and refuse to populate any other one.
fn seed(path: &str, port: u16) -> Result {
    assert_eq!(env::var("RUNNER_ENVIRONMENT")?, "github-hosted");
    assert_eq!(env::var("GITHUB_ACTIONS")?, "true");
    let profile = Profile::resolve()?;
    assert_eq!(
        profile.database().canonicalize()?,
        Path::new(path).canonicalize()?
    );
    assert_eq!(KEYCHAIN_SERVICE, "io.n8n.uaw.v1");
    let db = Connection::open(path)?;
    let empty: bool = db.query_row(
        "SELECT NOT EXISTS(SELECT id FROM accounts UNION ALL SELECT id FROM conversations
         UNION ALL SELECT id FROM schedules)",
        [],
        |row| row.get(0),
    )?;
    assert!(empty);
    let desktop = Engine::open(profile)?;
    let endpoint = format!("http://127.0.0.1:{port}/v1");
    db.execute(
        "INSERT INTO accounts VALUES('a','ollama','Local',?1,1,NULL,'[\"qwen3\"]','[]')",
        [endpoint],
    )?;
    let plan = serde_json::from_value(json!({
        "name":"Morning","prompt":"Brief me","append":false,
        "accountId":"a","revision":1,"model":"qwen3","mode":"readOnly","sources":[],"rules":[],
        "timing":{"zone":"UTC","time":"07:00","weekdays":[1,2,3,4,5],"skipMissed":false},
        "tools":{"delegate":false,"mcp":false,"limits":{"seconds":30,"requests":1,"concurrency":1,"children":0,"depth":0}},
        "notification":{"enabled":false}
    }))?;
    let review = desktop.inspect_automation(&plan)?;
    desktop.create_automation(plan, review, false)?;
    db.execute("UPDATE schedules SET next=unixepoch()+86400", [])?;
    Ok(())
}

fn main() -> Result {
    let args: Vec<_> = env::args().skip(1).collect();
    match args.as_slice() {
        [mode, key, file, signature] if mode == "verify" => verify(key, file, signature),
        [mode, path, port] if mode == "seed" => seed(path, port.parse()?),
        _ => {
            Err("Expected verify <public key> <file> <signature> or seed <database> <port>".into())
        }
    }
}
