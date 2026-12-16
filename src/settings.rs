use std::{
    fs,
    path::PathBuf,
    process::{Command, Stdio},
};

#[derive(Clone, Copy, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub enum Mode {
    #[default]
    System,
    Light,
    Dark,
}

fn file() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap())
        .join("Library/Application Support/Porty/settings.json")
}
impl Mode {
    pub fn load() -> Self {
        fs::read(file())
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }
    pub fn save(self) -> std::io::Result<()> {
        let tmp = file().with_extension("tmp");
        fs::write(&tmp, serde_json::to_vec(&self)?)?;
        fs::rename(tmp, file())
    }
}

pub fn config() -> std::io::Result<String> {
    let exe = std::env::current_exe()?;
    Ok(serde_json::to_string_pretty(
        &serde_json::json!({"mcpServers":{"porty":{"command":exe,"args":["mcp"]}}}),
    )?)
}

pub fn connect(client: &str) -> String {
    let Ok(exe) = std::env::current_exe() else {
        return "Couldn’t locate Porty.".into();
    };
    let (tool, label, args) = match client {
        "codex" => ("codex", "Codex", vec!["mcp", "add", "porty", "--"]),
        "claude" => (
            "claude",
            "Claude Code",
            vec!["mcp", "add", "--scope", "user", "porty", "--"],
        ),
        _ => return "Unknown client.".into(),
    };
    let run = |args: &[&str], add: bool| {
        let mut cmd = Command::new(tool);
        cmd.current_dir(std::env::var_os("HOME").unwrap())
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if add {
            cmd.arg(&exe).arg("mcp");
        }
        cmd.status().map(|s| s.success())
    };
    match run(&["mcp", "get", "porty"], false) {
        Ok(true) => format!("{label} already has a Porty entry."),
        Err(_) => format!("Couldn’t run {label}. Copy the config instead."),
        Ok(false) => {
            if run(&args, true).unwrap_or(false)
                && run(&["mcp", "get", "porty"], false).unwrap_or(false)
            {
                format!("Added to {label}. Restart the client to load Porty.")
            } else {
                format!("Couldn’t add Porty to {label}. Try copying the config.")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn config_uses_current_binary() {
        let value: serde_json::Value = serde_json::from_str(&config().unwrap()).unwrap();
        assert_eq!(
            value["mcpServers"]["porty"]["command"],
            std::env::current_exe().unwrap().to_str().unwrap()
        );
        assert_eq!(value["mcpServers"]["porty"]["args"][0], "mcp");
    }
    #[test]
    #[ignore = "requires isolated client profiles and installed CLIs"]
    fn client_setup() {
        assert_eq!(std::env::var("PORTY_ISOLATED_TEST").as_deref(), Ok("1"));
        for client in ["codex", "claude"] {
            let notice = connect(client);
            assert!(notice.starts_with("Added"), "{notice}");
            assert!(connect(client).contains("already"));
        }
    }
}
