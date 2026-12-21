//! Finds the MCP clients installed on this Mac and adds, updates or removes
//! Porty's entry in each one's configuration.
//!
//! Failure modes and how each is handled:
//! - Client not installed: it is left out of `scan`, so it is never offered.
//! - Config file missing but the client is installed: the file is created.
//! - Config file isn't JSON, or has a non-object where the entry goes: named
//!   error, file left untouched.
//! - Config file is a symlink (dotfiles repos): the link target is edited.
//! - Write fails (permissions, disk): named error; the atomic rename means the
//!   original file is intact.
//! - Client CLI exits non-zero: named error with its first line of output.
//! - Client CLI hangs: killed after `CLI_TIMEOUT`, named error.
//! - Write reports success but the entry isn't there: named error.

use crate::jsonc;
use serde_json::{Value, json};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc,
    time::Duration,
};

const NAME: &str = "porty";
const CLI_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Client {
    ClaudeCode,
    Codex,
    ClaudeDesktop,
    Cursor,
    Windsurf,
    VsCode,
    Gemini,
    OpenCode,
    Zed,
}

pub const ALL: [Client; 9] = [
    Client::ClaudeCode,
    Client::Codex,
    Client::ClaudeDesktop,
    Client::Cursor,
    Client::Windsurf,
    Client::VsCode,
    Client::Gemini,
    Client::OpenCode,
    Client::Zed,
];

#[derive(Clone, PartialEq, Debug)]
pub enum Status {
    Connected,
    /// Has a Porty entry that runs a different executable, usually an old install location.
    Outdated,
    NotConnected,
    /// The configuration couldn't be read. Carries the reason.
    Unreadable(String),
}

/// Where a client keeps its MCP servers.
enum Store {
    Cli(&'static str),
    File {
        /// Relative to the home folder. Its existence means the client is installed.
        dir: &'static str,
        file: &'static str,
        container: &'static str,
    },
}

impl Client {
    pub fn label(self) -> &'static str {
        match self {
            Client::ClaudeCode => "Claude Code",
            Client::Codex => "Codex",
            Client::ClaudeDesktop => "Claude Desktop",
            Client::Cursor => "Cursor",
            Client::Windsurf => "Windsurf",
            Client::VsCode => "VS Code",
            Client::Gemini => "Gemini CLI",
            Client::OpenCode => "opencode",
            Client::Zed => "Zed",
        }
    }

    fn store(self) -> Store {
        let file = |dir, file, container| Store::File {
            dir,
            file,
            container,
        };
        match self {
            Client::ClaudeCode => Store::Cli("claude"),
            Client::Codex => Store::Cli("codex"),
            Client::ClaudeDesktop => file(
                "Library/Application Support/Claude",
                "claude_desktop_config.json",
                "mcpServers",
            ),
            Client::Cursor => file(".cursor", "mcp.json", "mcpServers"),
            Client::Windsurf => file(".codeium/windsurf", "mcp_config.json", "mcpServers"),
            Client::VsCode => file(
                "Library/Application Support/Code/User",
                "mcp.json",
                "servers",
            ),
            Client::Gemini => file(".gemini", "settings.json", "mcpServers"),
            Client::OpenCode => file(".config/opencode", "opencode.json", "mcp"),
            Client::Zed => file(".config/zed", "settings.json", "context_servers"),
        }
    }

    /// The entry each client expects, in its own schema.
    fn entry(self, exe: &str) -> Value {
        match self {
            Client::VsCode => json!({"type": "stdio", "command": exe, "args": ["mcp"]}),
            Client::OpenCode => json!({"type": "local", "command": [exe, "mcp"], "enabled": true}),
            Client::Zed => json!({"source": "custom", "command": exe, "args": ["mcp"], "env": {}}),
            _ => json!({"command": exe, "args": ["mcp"]}),
        }
    }
}

fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").expect("HOME is set for every macOS login session"))
}

fn which(program: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|dir| dir.join(program))
        .find(|p| fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0))
}

/// The config file for a file-based client. opencode also reads `opencode.jsonc`; edit that when it's the one in use.
fn config_path(dir: &Path, file: &str) -> PathBuf {
    let path = dir.join(file);
    if file == "opencode.json" && !path.exists() && dir.join("opencode.jsonc").exists() {
        return dir.join("opencode.jsonc");
    }
    path
}

/// The executable an entry runs, across the schemas clients use.
fn command_of(entry: &Value) -> Option<&str> {
    entry["command"]
        .as_str()
        .or_else(|| entry["command"][0].as_str())
        .or_else(|| entry["command"]["path"].as_str())
        .or_else(|| entry["transport"]["command"].as_str())
}

fn status_of(entry: Option<Value>, exe: &str) -> Status {
    match entry {
        None => Status::NotConnected,
        Some(e) if command_of(&e) == Some(exe) => Status::Connected,
        Some(_) => Status::Outdated,
    }
}

/// Runs a client CLI from the home folder with a time limit. Returns its exit status and combined output.
fn run(program: &Path, args: &[&str]) -> Result<(bool, String), String> {
    let child = Command::new(program)
        .args(args)
        .current_dir(home())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("couldn’t run {}: {e}", program.display()))?;
    let pid = child.id() as libc::pid_t;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(child.wait_with_output());
    });
    match rx.recv_timeout(CLI_TIMEOUT) {
        Ok(Ok(out)) => {
            let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
            text.push_str(&String::from_utf8_lossy(&out.stderr));
            Ok((out.status.success(), text))
        }
        Ok(Err(e)) => Err(format!("{} failed: {e}", program.display())),
        Err(_) => {
            unsafe { libc::kill(pid, libc::SIGKILL) };
            Err(format!(
                "{} didn’t respond within {}s",
                program.display(),
                CLI_TIMEOUT.as_secs()
            ))
        }
    }
}

fn first_line(output: &str) -> &str {
    output
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("no output")
}

fn cli_status(client: Client, program: &Path, exe: &str) -> Status {
    match client {
        Client::ClaudeCode => {
            // `claude mcp get` starts the server to check its health. Reading the user config is instant.
            let path = home().join(".claude.json");
            match fs::read_to_string(&path) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Status::NotConnected,
                Err(e) => Status::Unreadable(format!("{}: {e}", path.display())),
                Ok(text) => match jsonc::get(&text, "mcpServers", NAME) {
                    Ok(entry) => status_of(entry, exe),
                    Err(e) => Status::Unreadable(format!("{} {e}", path.display())),
                },
            }
        }
        Client::Codex => match run(program, &["mcp", "get", NAME, "--json"]) {
            Err(e) => Status::Unreadable(e),
            Ok((true, out)) => match serde_json::from_str::<Value>(&out) {
                Ok(entry) => status_of(Some(entry), exe),
                Err(e) => Status::Unreadable(format!("codex returned unexpected output: {e}")),
            },
            Ok((false, out)) if out.contains("No MCP server named") => Status::NotConnected,
            Ok((false, out)) => Status::Unreadable(first_line(&out).into()),
        },
        _ => unreachable!("{client:?} is file-based"),
    }
}

fn file_status(path: &Path, container: &str, exe: &str) -> Status {
    match fs::read_to_string(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Status::NotConnected,
        Err(e) => Status::Unreadable(format!("{}: {e}", path.display())),
        Ok(text) => match jsonc::get(&text, container, NAME) {
            Ok(entry) => status_of(entry, exe),
            Err(e) => Status::Unreadable(format!("{} {e}", path.display())),
        },
    }
}

/// Clients installed on this Mac with Porty's status in each.
pub fn scan(exe: &str) -> Vec<(Client, Status)> {
    let home = home();
    ALL.into_iter()
        .filter_map(|client| match client.store() {
            Store::Cli(program) => {
                let program = which(program)?;
                Some((client, cli_status(client, &program, exe)))
            }
            Store::File {
                dir,
                file,
                container,
            } => {
                let dir = home.join(dir);
                dir.is_dir().then(|| {
                    (
                        client,
                        file_status(&config_path(&dir, file), container, exe),
                    )
                })
            }
        })
        .collect()
}

/// Replaces `path` with `text` atomically, keeping its permissions. Follows a symlink to its target.
fn write_atomic(path: &Path, text: &str) -> Result<(), String> {
    let target = if path.is_symlink() {
        fs::canonicalize(path).map_err(|e| format!("couldn’t follow {}: {e}", path.display()))?
    } else {
        path.to_path_buf()
    };
    let name = target
        .file_name()
        .expect("config paths end in a file name")
        .to_string_lossy();
    let tmp = target.with_file_name(format!(".{name}.porty-tmp"));
    let result = (|| {
        fs::write(&tmp, text)?;
        if let Ok(meta) = fs::metadata(&target) {
            fs::set_permissions(&tmp, meta.permissions())?;
        }
        fs::rename(&tmp, &target)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result.map_err(|e| format!("couldn’t write {}: {e}", target.display()))
}

fn edit_file(
    path: &Path,
    edit: impl FnOnce(&str) -> Result<String, jsonc::Error>,
) -> Result<(), String> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("couldn’t read {}: {e}", path.display())),
    };
    let out =
        edit(&text).map_err(|e| format!("{} {e}. Porty left it unchanged.", path.display()))?;
    if out == text {
        return Ok(());
    }
    write_atomic(path, &out)
}

fn locate(client: Client) -> Result<(Store, Option<PathBuf>), String> {
    match client.store() {
        Store::Cli(program) => {
            let path =
                which(program).ok_or_else(|| format!("{} isn’t installed", client.label()))?;
            Ok((Store::Cli(program), Some(path)))
        }
        store => Ok((store, None)),
    }
}

fn cli(program: &Path, args: &[&str]) -> Result<(), String> {
    match run(program, args)? {
        (true, _) => Ok(()),
        (false, out) => Err(first_line(&out).to_string()),
    }
}

fn cli_remove(client: Client, program: &Path) -> Result<(), String> {
    match client {
        Client::ClaudeCode => cli(program, &["mcp", "remove", NAME, "--scope", "user"]),
        Client::Codex => cli(program, &["mcp", "remove", NAME]),
        _ => unreachable!("{client:?} is file-based"),
    }
}

/// Adds Porty to the client, or points its existing entry at `exe`.
pub fn connect(client: Client, exe: &str) -> Result<(), String> {
    match locate(client)? {
        (Store::Cli(_), Some(program)) => {
            match cli_status(client, &program, exe) {
                Status::Connected => return Ok(()),
                Status::NotConnected => {}
                Status::Outdated => cli_remove(client, &program)?,
                Status::Unreadable(e) => return Err(e),
            }
            let mut args = vec!["mcp", "add"];
            if client == Client::ClaudeCode {
                args.extend(["--scope", "user"]);
            }
            args.extend([NAME, "--", exe, "mcp"]);
            cli(&program, &args)?;
            match cli_status(client, &program, exe) {
                Status::Connected => Ok(()),
                other => Err(format!(
                    "{} didn’t keep the entry ({other:?})",
                    client.label()
                )),
            }
        }
        (
            Store::File {
                dir,
                file,
                container,
            },
            _,
        ) => {
            let path = config_path(&home().join(dir), file);
            edit_file(&path, |text| {
                jsonc::set(text, container, NAME, &client.entry(exe))
            })?;
            match file_status(&path, container, exe) {
                Status::Connected => Ok(()),
                other => Err(format!(
                    "{} didn’t keep the entry ({other:?})",
                    path.display()
                )),
            }
        }
        (Store::Cli(_), None) => unreachable!("locate returns the program for CLI clients"),
    }
}

/// Removes Porty from the client. A client without an entry is left as it is.
pub fn disconnect(client: Client, exe: &str) -> Result<(), String> {
    match locate(client)? {
        (Store::Cli(_), Some(program)) => match cli_status(client, &program, exe) {
            Status::NotConnected => Ok(()),
            Status::Unreadable(e) => Err(e),
            Status::Connected | Status::Outdated => cli_remove(client, &program),
        },
        (
            Store::File {
                dir,
                file,
                container,
            },
            _,
        ) => {
            let path = config_path(&home().join(dir), file);
            edit_file(&path, |text| jsonc::remove(text, container, NAME))
        }
        (Store::Cli(_), None) => unreachable!("locate returns the program for CLI clients"),
    }
}

/// Points every outdated entry at `exe`. Run after Porty moves or updates.
pub fn repair(exe: &str) -> Vec<(Client, Result<(), String>)> {
    scan(exe)
        .into_iter()
        .filter(|(_, status)| *status == Status::Outdated)
        .map(|(client, _)| (client, connect(client, exe)))
        .collect()
}

/// The generic configuration, for clients Porty doesn't know.
pub fn config(exe: &str) -> String {
    serde_json::to_string_pretty(&json!({"mcpServers": {NAME: {"command": exe, "args": ["mcp"]}}}))
        .expect("a serde_json::Value always serializes")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_command_from_every_schema() {
        for client in ALL {
            assert_eq!(command_of(&client.entry("/x")), Some("/x"), "{client:?}");
        }
        assert_eq!(command_of(&json!({"command": {"path": "/x"}})), Some("/x"));
        assert_eq!(
            status_of(Some(json!({"command": "/old"})), "/x"),
            Status::Outdated
        );
        assert_eq!(status_of(None, "/x"), Status::NotConnected);
    }

    #[test]
    fn edits_through_symlinks_and_keeps_permissions() {
        let dir = std::env::temp_dir().join(format!("porty-clients-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let real = dir.join("real.json");
        let link = dir.join("mcp.json");
        fs::write(&real, "{\n  \"mcpServers\": {}\n}\n").unwrap();
        fs::set_permissions(&real, fs::Permissions::from_mode(0o600)).unwrap();
        let _ = fs::remove_file(&link);
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let entry = Client::Cursor.entry("/x");
        edit_file(&link, |t| jsonc::set(t, "mcpServers", NAME, &entry)).unwrap();
        assert!(link.is_symlink());
        assert_eq!(file_status(&link, "mcpServers", "/x"), Status::Connected);
        assert_eq!(
            fs::metadata(&real).unwrap().permissions().mode() & 0o777,
            0o600
        );
        edit_file(&link, |t| jsonc::remove(t, "mcpServers", NAME)).unwrap();
        assert_eq!(
            fs::read_to_string(&real).unwrap(),
            "{\n  \"mcpServers\": {}\n}\n"
        );
        fs::write(&real, "{ nope").unwrap();
        let err = edit_file(&link, |t| jsonc::set(t, "mcpServers", NAME, &entry)).unwrap_err();
        assert!(err.contains("left it unchanged"), "{err}");
        assert_eq!(fs::read_to_string(&real).unwrap(), "{ nope");
        for f in [&link, &real] {
            fs::remove_file(f).unwrap();
        }
        fs::remove_dir(&dir).unwrap();
    }
}
