use crate::{Request, TX};
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, BufReader, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::Path,
    time::Duration,
};

pub fn listen(listener: UnixListener) {
    for mut conn in listener.incoming().flatten() {
        let _ = conn.set_read_timeout(Some(Duration::from_secs(2)));
        let _ = conn.set_write_timeout(Some(Duration::from_secs(2)));
        let mut line = String::new();
        if BufReader::new(&conn).read_line(&mut line).is_err() {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let op = v["name"].as_str().unwrap_or("");
        if !matches!(op, "list" | "start" | "stop" | "open") {
            continue;
        }
        let args = &v["arguments"];
        let (reply, rx) = std::sync::mpsc::channel();
        if TX
            .get()
            .unwrap()
            .send(Request {
                sweep: None,
                op: op.into(),
                path: args["path"].as_str().unwrap_or("").into(),
                port: args["port"].as_u64().and_then(|p| p.try_into().ok()),
                reply: Some(reply),
            })
            .is_err()
        {
            break;
        }
        if let Ok(result) = rx.recv_timeout(Duration::from_secs(10)) {
            let _ = writeln!(
                conn,
                "{}",
                json!({"isError":result.is_err(),"content":[{"type":"text","text":result.unwrap_or_else(Value::String).to_string()}]})
            );
        }
    }
}

fn call(socket: &Path, params: &Value) -> io::Result<Value> {
    let mut conn = UnixStream::connect(socket)?;
    conn.set_read_timeout(Some(Duration::from_secs(12)))?;
    writeln!(conn, "{params}")?;
    let mut line = String::new();
    BufReader::new(conn).read_line(&mut line)?;
    Ok(serde_json::from_str(&line)?)
}

fn tools() -> Value {
    let mut tools = vec![];
    for (name, desc) in [
        ("list", "List projects, absolute paths, ownership and ports"),
        ("start", "Start a saved project's dev script"),
        ("stop", "Stop a server started by Porty"),
        ("open", "Open a listening port in the default browser"),
    ] {
        let mut schema = json!({"type":"object","properties":{},"additionalProperties":false});
        if name != "list" {
            schema["properties"]["path"] =
                json!({"type":"string","description":"Absolute path from list"});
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
                json!({"protocolVersion":version,"capabilities":{"tools":{}},"serverInfo":{"name":"porty","version":env!("CARGO_PKG_VERSION")}})
            }
            Some("ping")=>json!({}),
            Some("tools/list")=>tools(),
            Some("tools/call")=>call(socket,&v["params"]).unwrap_or_else(|e|json!({"isError":true,"content":[{"type":"text","text":format!("Open Porty and retry. {e}")}]})),
            _=>{println!("{}",json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Unknown method"}}));continue}
        };
        println!("{out}");
    }
}
