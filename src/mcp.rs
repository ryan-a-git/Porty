use crate::{Request, TX};
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, BufReader, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::Path,
    time::{Duration, Instant},
};

const INSTRUCTIONS: &str = "Porty runs local dev servers for this Mac. Use it instead of a shell whenever you start, stop, restart or check a dev server: never run `npm run dev`, `pnpm dev`, `yarn dev`, `bun dev` or similar as a background shell command. Call `start` with the project's absolute folder (the one holding package.json); Porty saves the project, runs its dev script and returns the ports once the server listens. Call `restart` after changes that need a fresh server, `stop` when you're done, and `list` to see every server, its branch and ports. Server output goes to ~/Library/Application Support/Porty/porty.log.";

const LOG: &str = "~/Library/Application Support/Porty/porty.log";

fn send(op: &str, path: &Path, port: Option<u16>) -> Result<Value, String> {
    let (reply, rx) = std::sync::mpsc::channel();
    TX.get()
        .unwrap()
        .send(Request {
            sweep: None,
            op: op.into(),
            path: path.into(),
            port,
            reply: Some(reply),
        })
        .map_err(|_| "Porty is quitting".to_string())?;
    rx.recv_timeout(Duration::from_secs(10))
        .map_err(|_| "Porty didn't answer in time".to_string())?
}

fn row(path: &Path) -> Result<Option<Value>, String> {
    let rows = send("list", path, None)?;
    Ok(rows.as_array().and_then(|rows| {
        rows.iter()
            .find(|r| r["path"].as_str() == path.to_str())
            .cloned()
    }))
}

/// Waits until the server Porty launched listens, or reports why it didn't.
fn wait_listening(path: &Path) -> Result<Value, String> {
    let deadline = Instant::now() + Duration::from_secs(25);
    while Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(300));
        let Some(row) = row(path)? else { continue };
        let ports = &row["ports"];
        if ports.as_array().is_some_and(|p| !p.is_empty()) {
            let urls: Vec<String> = ports
                .as_array()
                .unwrap()
                .iter()
                .map(|p| format!("http://localhost:{p}"))
                .collect();
            return Ok(json!({"running":true,"ports":ports,"urls":urls}));
        }
        if row["managed"] == false {
            return Err(format!(
                "The dev server exited before it listened on a port. Read {LOG}."
            ));
        }
    }
    Ok(
        json!({"running":true,"ports":[],"note":format!("Still starting after 25 seconds. Call list to see its port, or read {LOG}.")}),
    )
}

/// Stops a dev server, whether Porty launched it or not, and waits for it to exit.
/// A server started elsewhere is adopted, so `start` brings it back the same way.
fn stop_and_wait(path: &Path) -> Result<(), String> {
    let current = row(path)?.ok_or("Unknown project")?;
    let external =
        current["managed"] == false && current["ports"].as_array().is_some_and(|p| !p.is_empty());
    send(if external { "stop_external" } else { "stop" }, path, None)?;
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(200));
        match row(path)? {
            Some(r)
                if r["managed"] == true || r["ports"].as_array().is_some_and(|p| !p.is_empty()) => {
            }
            _ => return Ok(()),
        }
    }
    Err("The server didn't stop within 10 seconds".into())
}

fn handle(op: &str, args: &Value) -> Result<Value, String> {
    if op == "list" {
        return send("list", Path::new(""), None);
    }
    let raw = args["path"].as_str().unwrap_or("");
    let path = Path::new(raw)
        .canonicalize()
        .map_err(|e| format!("Can't open {raw}: {e}"))?;
    let port = args["port"].as_u64().and_then(|p| p.try_into().ok());
    match op {
        "start" => {
            let accepted = send("start", &path, None)?;
            if accepted["already_running"] == true {
                return Ok(accepted);
            }
            wait_listening(&path)
        }
        "restart" => {
            let current = row(&path)?;
            if current.is_some_and(|r| {
                r["managed"] == true || r["ports"].as_array().is_some_and(|p| !p.is_empty())
            }) {
                stop_and_wait(&path)?;
            }
            send("start", &path, None)?;
            wait_listening(&path)
        }
        "stop" => {
            stop_and_wait(&path)?;
            Ok(json!({"stopped":true}))
        }
        "open" => send("open", &path, port),
        _ => Err("Unknown tool".into()),
    }
}

pub fn listen(listener: UnixListener) {
    for mut conn in listener.incoming().flatten() {
        std::thread::spawn(move || {
            let _ = conn.set_read_timeout(Some(Duration::from_secs(2)));
            let _ = conn.set_write_timeout(Some(Duration::from_secs(2)));
            let mut line = String::new();
            if BufReader::new(&conn).read_line(&mut line).is_err() {
                return;
            }
            let Ok(v) = serde_json::from_str::<Value>(&line) else {
                return;
            };
            let op = v["name"].as_str().unwrap_or("");
            if !matches!(op, "list" | "start" | "stop" | "restart" | "open") {
                return;
            }
            let result = handle(op, &v["arguments"]);
            let _ = writeln!(
                conn,
                "{}",
                json!({"isError":result.is_err(),"content":[{"type":"text","text":result.unwrap_or_else(Value::String).to_string()}]})
            );
        });
    }
}

fn call(socket: &Path, params: &Value) -> io::Result<Value> {
    let mut conn = UnixStream::connect(socket)?;
    conn.set_read_timeout(Some(Duration::from_secs(60)))?;
    writeln!(conn, "{params}")?;
    let mut line = String::new();
    BufReader::new(conn).read_line(&mut line)?;
    Ok(serde_json::from_str(&line)?)
}

fn tools() -> Value {
    let mut tools = vec![];
    for (name, desc) in [
        (
            "list",
            "List every local dev server and saved project: absolute path, git branch, ports, and whether Porty runs it",
        ),
        (
            "start",
            "Start a project's dev server (its package.json dev script). Use this instead of running the dev script in a shell. Any folder with a package.json works; Porty saves it. Returns the ports and URLs once it listens.",
        ),
        (
            "restart",
            "Restart a dev server, including one started outside Porty, or start it if it isn't running. Use this instead of killing and relaunching it in a shell. Returns the ports and URLs once it listens.",
        ),
        (
            "stop",
            "Stop a dev server, including one started outside Porty, and wait for it to exit",
        ),
        ("open", "Open a listening port in the default browser"),
    ] {
        let mut schema = json!({"type":"object","properties":{},"additionalProperties":false});
        if name != "list" {
            schema["properties"]["path"] = json!({"type":"string","description":"Absolute path of the project folder (the one holding package.json), as list returns it"});
            schema["required"] = json!(["path"]);
        }
        if name == "open" {
            schema["properties"]["port"] = json!({"type":"integer","minimum":1,"maximum":65535})
        }
        tools.push(json!({"name":name,"description":desc,"inputSchema":schema}));
    }
    json!({"tools":tools})
}

pub fn run(socket: &Path) {
    for line in io::stdin().lock().lines().map_while(Result::ok) {
        let Ok(v) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let Some(id) = v.get("id") else { continue };
        let mut out = json!({"jsonrpc":"2.0","id":id});
        out["result"]=match v["method"].as_str(){
            Some("initialize")=>{
                let version=match v["params"]["protocolVersion"].as_str(){
                    Some(s @ ("2024-11-05"|"2025-03-26"|"2025-06-18"|"2025-11-25"))=>s,
                    _=>"2025-11-25"
                };
                json!({"protocolVersion":version,"capabilities":{"tools":{}},"serverInfo":{"name":"porty","version":env!("CARGO_PKG_VERSION")},"instructions":INSTRUCTIONS})
            }
            Some("ping")=>json!({}),
            Some("tools/list")=>tools(),
            Some("tools/call")=>call(socket,&v["params"]).unwrap_or_else(|e|json!({"isError":true,"content":[{"type":"text","text":format!("Open Porty and retry. {e}")}]})),
            _=>{println!("{}",json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Unknown method"}}));continue}
        };
        println!("{out}");
    }
}
