use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

#[derive(Clone, Serialize, PartialEq)]
pub struct Row {
    pub path: PathBuf,
    pub ports: Vec<u16>,
    #[serde(flatten)]
    pub repo: crate::repo::Repo,
    #[serde(skip)]
    pub listeners: Vec<i32>,
    pub managed: bool,
    pub saved: bool,
    pub stopping: bool,
}

impl Row {
    pub fn sweepable(&self) -> bool {
        self.repo.merged && !self.ports.is_empty() && !self.stopping
    }
}

#[derive(Default, serde::Deserialize, Serialize)]
struct Restart {
    ports: BTreeMap<String, u16>,
    direct: Option<(PathBuf, PathBuf, u16)>,
}
struct Job {
    child: Child,
    stopping: Option<Instant>,
}
pub struct Manager {
    dir: PathBuf,
    jobs: HashMap<PathBuf, Job>,
    pending_stops: HashMap<PathBuf, (i32, Instant)>,
    saved: Vec<PathBuf>,
    repos: HashMap<PathBuf, (Instant, crate::repo::Repo)>,
    restart: HashMap<PathBuf, Restart>,
    pub rows: Vec<Row>,
    pub message: String,
}

fn package(path: &Path) -> Result<&'static str, String> {
    let data =
        fs::read(path.join("package.json")).map_err(|_| "Choose a folder with a package.json")?;
    let pkg: Value = serde_json::from_slice(&data).map_err(|_| "Invalid package.json")?;
    if !pkg["scripts"]["dev"].is_string() {
        return Err("This project has no dev script".into());
    }
    for (tool, lock) in [
        ("pnpm", "pnpm-lock.yaml"),
        ("bun", "bun.lock"),
        ("bun", "bun.lockb"),
        ("yarn", "yarn.lock"),
        ("npm", "package-lock.json"),
    ] {
        if pkg["packageManager"]
            .as_str()
            .and_then(|v| v.split('@').next())
            == Some(tool)
        {
            return Ok(tool);
        }
        if pkg["packageManager"].is_null() && path.join(lock).exists() {
            return Ok(tool);
        }
    }
    for parent in path.ancestors().skip(1) {
        for (lock, tool) in [
            ("pnpm-lock.yaml", "pnpm"),
            ("yarn.lock", "yarn"),
            ("bun.lock", "bun"),
            ("package-lock.json", "npm"),
        ] {
            if parent.join(lock).exists() {
                return Ok(tool);
            }
        }
        if parent.join(".git").exists() {
            break;
        }
    }
    Ok("npm")
}

#[derive(Default)]
struct Listeners {
    ports: Vec<u16>,
    pids: Vec<i32>,
}
fn listeners() -> Result<BTreeMap<PathBuf, Listeners>, String> {
    let output = Command::new("/usr/sbin/lsof")
        .args([
            "-nP",
            "-a",
            "-u",
            &unsafe { libc::getuid() }.to_string(),
            "-iTCP",
            "-sTCP:LISTEN",
            "-Fpcn",
        ])
        .output()
        .map_err(|e| e.to_string())?;
    let mut pids = BTreeMap::<String, Vec<u16>>::new();
    let mut pid = "";
    let mut dev = false;
    let data = String::from_utf8_lossy(&output.stdout);
    for line in data.lines() {
        match line.as_bytes().first() {
            Some(b'p') => {
                pid = &line[1..];
                dev = false
            }
            Some(b'c') => {
                dev = [
                    "node",
                    "bun",
                    "deno",
                    "next-server",
                    "vite",
                    "python",
                    "ruby",
                    "php",
                    "uvicorn",
                    "tsx",
                    "nuxt",
                    "astro",
                ]
                .iter()
                .any(|s| line[1..].to_lowercase().starts_with(s))
            }
            Some(b'n') if dev => {
                if let Some((host, port)) = line[1..].rsplit_once(':') {
                    if matches!(host, "*" | "127.0.0.1" | "[::1]" | "[::]" | "0.0.0.0")
                        && let Ok(port) = port.parse::<u16>()
                        && port != 9229
                    {
                        pids.entry(pid.into()).or_default().push(port);
                    }
                }
            }
            _ => {}
        }
    }
    let mut result = BTreeMap::<PathBuf, Listeners>::new();
    if pids.is_empty() {
        return Ok(result);
    }
    let dirs = Command::new("/usr/sbin/lsof")
        .args([
            "-nP",
            "-a",
            "-d",
            "cwd",
            "-p",
            &pids.keys().cloned().collect::<Vec<_>>().join(","),
            "-Fpn",
        ])
        .output()
        .map_err(|e| e.to_string())?;
    let data = String::from_utf8_lossy(&dirs.stdout);
    let mut current = None;
    for line in data.lines() {
        if let Some(id) = line.strip_prefix('p') {
            current = pids.get(id).zip(id.parse::<i32>().ok())
        }
        if let (Some(path), Some((ports, pid))) = (line.strip_prefix('n'), current) {
            let path = PathBuf::from(path);
            if [
                "package.json",
                "pyproject.toml",
                "Gemfile",
                "composer.json",
                ".git",
                "requirements.txt",
            ]
            .iter()
            .any(|f| path.join(f).exists())
            {
                let list = result.entry(path).or_default();
                list.pids.push(pid);
                let list = &mut list.ports;
                list.extend(ports);
                list.sort_unstable();
                list.dedup();
            }
        }
    }
    Ok(result)
}

impl Manager {
    pub fn new(dir: PathBuf) -> Result<Self, String> {
        let saved = match fs::read(dir.join("projects.json")) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| e.to_string())?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => vec![],
            Err(e) => return Err(e.to_string()),
        };
        Ok(Self {
            dir: dir.clone(),
            jobs: HashMap::new(),
            pending_stops: HashMap::new(),
            saved,
            repos: Default::default(),
            restart: fs::read(dir.join("ports.json"))
                .ok()
                .and_then(|v| serde_json::from_slice(&v).ok())
                .unwrap_or_default(),
            rows: vec![],
            message: String::new(),
        })
    }
    pub fn reap(&mut self) -> bool {
        self.jobs.retain(|path, job| {
            if let Ok(Some(status)) = job.child.try_wait() {
                if !status.success() && job.stopping.is_none() {
                    self.message = format!(
                        "{} exited. Check porty.log",
                        path.file_name().unwrap_or_default().to_string_lossy()
                    )
                }
                return false;
            }
            if job
                .stopping
                .is_some_and(|at| at.elapsed() > Duration::from_secs(5))
            {
                unsafe {
                    libc::kill(-(job.child.id() as i32), libc::SIGKILL);
                }
            }
            true
        });
        self.jobs.is_empty()
    }
    pub fn refresh(&mut self) {
        self.reap();
        let mut found = match listeners() {
            Ok(v) => v,
            Err(e) => {
                self.message = e;
                return;
            }
        };
        self.pending_stops.retain(|path, (pid, start)| {
            if !found.get(path).is_some_and(|l| l.pids.contains(pid)) {
                return false;
            }
            if start.elapsed() > Duration::from_secs(5) {
                self.message = "A server is still running. Check its terminal.".into();
                return false;
            }
            true
        });
        for path in &self.saved {
            found.entry(path.clone()).or_default();
        }
        self.rows = found
            .into_iter()
            .map(|(path, found)| {
                let root = crate::repo::root(&path);
                let entry = self
                    .repos
                    .entry(root.clone())
                    .or_insert_with(|| (Instant::now(), crate::repo::inspect(&root)));
                if entry.0.elapsed() > Duration::from_secs(30) {
                    *entry = (Instant::now(), crate::repo::inspect(&root));
                }
                Row {
                    repo: entry.1.clone(),
                    listeners: found.pids,
                    managed: self.jobs.contains_key(&path),
                    saved: self.saved.contains(&path),
                    stopping: self.pending_stops.contains_key(&path)
                        || self.jobs.get(&path).is_some_and(|j| j.stopping.is_some()),
                    path,
                    ports: found.ports,
                }
            })
            .collect();
    }
    pub fn sweep(&mut self, targets: Vec<Row>) {
        self.repos.clear();
        self.refresh();
        let mut skipped = 0;
        for target in targets {
            // The sheet may have stayed open while a branch or listener changed.
            if !target.sweepable()
                || !self.rows.contains(&target)
                || crate::repo::inspect(&crate::repo::root(&target.path)) != target.repo
            {
                skipped += 1;
                continue;
            }
            let op = if target.managed {
                "stop"
            } else {
                "stop_external"
            };
            if self.action(op, &target.path, None).is_err() {
                skipped += 1;
            }
        }
        self.message = match skipped {
            0 => String::new(),
            1 => "Skipped 1 server. Its status changed or it couldn’t be stopped safely.".into(),
            n => format!(
                "Skipped {n} servers. Their status changed or they couldn’t be stopped safely."
            ),
        };
    }
    pub fn action(&mut self, op: &str, path: &Path, port: Option<u16>) -> Result<Value, String> {
        self.message.clear();
        if op == "list" {
            return Ok(json!(self.rows));
        }
        if matches!(op, "add" | "adopt" | "remove") {
            // Saved paths are already canonical, so a project whose folder was deleted can still be removed.
            let path = match path.canonicalize() {
                Err(_) if op == "remove" => path.to_path_buf(),
                found => found.map_err(|e| e.to_string())?,
            };
            let mut next = self.saved.clone();
            if op != "remove" {
                if op == "add" {
                    package(&path)?;
                }
                if !next.contains(&path) {
                    next.push(path)
                }
            } else if self.jobs.contains_key(&path) {
                return Err("Stop the server first".into());
            } else {
                next.retain(|p| p != &path)
            }
            fs::write(self.dir.join("projects.tmp"), json!(next).to_string())
                .and_then(|_| {
                    fs::rename(
                        self.dir.join("projects.tmp"),
                        self.dir.join("projects.json"),
                    )
                })
                .map_err(|e| e.to_string())?;
            self.saved = next;
            return Ok(json!("Saved"));
        }
        if op == "start" && !self.saved.iter().any(|p| p == path) {
            // Starting a folder Porty doesn't know yet saves it first, so agents need no setup step.
            self.action("add", path, None)?;
            self.refresh();
        }
        let row = self
            .rows
            .iter()
            .find(|r| r.path == path)
            .ok_or("Unknown project")?;
        if op == "start" && !row.ports.is_empty() {
            let ports = row
                .ports
                .iter()
                .map(u16::to_string)
                .collect::<Vec<_>>()
                .join(", ");
            return if row.managed {
                Ok(json!({"already_running":true,"ports":row.ports}))
            } else {
                Err(format!(
                    "A server started outside Porty is already listening on port {ports}. Stop it where it was started, then call start again."
                ))
            };
        }
        if op == "start" && row.managed {
            return Err("The server is starting or stopping. Call list, then try again.".into());
        }
        if op == "stop_external" && !row.managed {
            let pid = *row.listeners.first().ok_or("Server already stopped")?;
            // One process may listen on several ports (an app plus its HMR or API socket).
            if row.listeners.len() != 1 {
                return Err(
                    "Multiple listeners share this folder. Stop them in your terminal.".into(),
                );
            }
            let ports = row.ports.clone();
            let plan = restart_plan(pid, path, &ports);
            let live = listeners()?.remove(path).ok_or("Server already stopped")?;
            if live.pids != [pid] || live.ports != ports {
                return Err("Server changed. Try again.".into());
            }
            if plan.direct.is_none() {
                package(path).map_err(
                    |_| "Porty couldn't identify a restart command. The server is still running.",
                )?;
            }
            self.restart.insert(path.into(), plan);
            fs::write(self.dir.join("ports.json"), json!(self.restart).to_string())
                .map_err(|e| e.to_string())?;
            self.action("adopt", path, None)?;
            if unsafe { libc::kill(pid, libc::SIGTERM) } != 0 {
                return Err(std::io::Error::last_os_error().to_string());
            }
            self.pending_stops
                .insert(path.into(), (pid, Instant::now()));
            return Ok(json!({"accepted":true}));
        }
        match op {
            "open" => {
                let port = port
                    .or_else(|| row.ports.first().copied())
                    .filter(|p| row.ports.contains(p))
                    .ok_or("Port unavailable")?;
                if !Command::new("/usr/bin/open")
                    .arg(format!("http://localhost:{port}"))
                    .status()
                    .map_err(|e| e.to_string())?
                    .success()
                {
                    return Err("Could not open browser".into());
                }
            }
            "start" if row.saved && !row.managed && row.ports.is_empty() => {
                let mut command = if let Some((exe, script, port)) =
                    self.restart.get(path).and_then(|r| r.direct.as_ref())
                {
                    let mut cmd = Command::new(exe);
                    cmd.arg(script).arg(format!("--port={port}"));
                    cmd
                } else {
                    let mut cmd = Command::new(package(path)?);
                    cmd.args(["run", "dev"]);
                    cmd
                };
                let log = fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(self.dir.join("porty.log"))
                    .map_err(|e| e.to_string())?;

                if let Some(vars) = self.restart.get(path) {
                    command.envs(vars.ports.iter().map(|(k, v)| (k, v.to_string())));
                }
                let child = command
                    .current_dir(path)
                    .process_group(0)
                    .stdin(Stdio::null())
                    .stdout(log.try_clone().map_err(|e| e.to_string())?)
                    .stderr(log)
                    .spawn()
                    .map_err(|e| format!("Could not start server: {e}"))?;
                self.jobs.insert(
                    path.into(),
                    Job {
                        child,
                        stopping: None,
                    },
                );
            }
            "stop" => {
                let job = self.jobs.get_mut(path).ok_or("Started outside Porty")?;
                if job.child.try_wait().map_err(|e| e.to_string())?.is_none() {
                    if unsafe { libc::kill(-(job.child.id() as i32), libc::SIGTERM) } != 0 {
                        return Err(std::io::Error::last_os_error().to_string());
                    }
                    job.stopping = Some(Instant::now());
                }
            }
            _ => return Err("Add the project and stop any external server first".into()),
        }
        Ok(json!({"accepted":true}))
    }
}

// Retain numeric port settings and narrowly recognized launch arguments only.
fn restart_plan(pid: i32, path: &Path, ports: &[u16]) -> Restart {
    let mut result = Restart::default();
    let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
    let mut data = vec![0u8; 1024 * 1024];
    let mut size = data.len();
    if unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            3,
            data.as_mut_ptr().cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    } != 0
        || size < 4
    {
        return result;
    }
    let argc = u32::from_ne_bytes(data[..4].try_into().unwrap()) as usize;
    let mut parts = data[4..size].split(|&b| b == 0);
    parts.next();
    let mut parts = parts.skip_while(|s| s.is_empty());
    let args = parts
        .by_ref()
        .take(argc)
        .map(String::from_utf8_lossy)
        .collect::<Vec<_>>();
    if let [exe, script, flag] = args.as_slice()
        && let Some(&port) = ports
            .iter()
            .find(|p| flag.as_ref() == format!("--port={p}"))
    {
        let exe = PathBuf::from(exe.as_ref());
        if exe.is_absolute()
            && exe.file_name().is_some_and(|n| n == "node" || n == "bun")
            && let Ok(script) = path.join(script.as_ref()).canonicalize()
            && script.starts_with(path)
        {
            result.direct = Some((exe, script, port));
        }
    }
    for bytes in parts.take_while(|s| !s.is_empty()) {
        if let Ok(pair) = std::str::from_utf8(bytes)
            && let Some((k, v)) = pair.split_once('=')
            && (k == "PORT" || k.ends_with("_PORT"))
            && let Ok(n) = v.parse::<u16>()
        {
            result.ports.insert(k.to_owned(), n);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sweep_rechecks_branch_and_listener() {
        let base = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("porty-sweep-{}", std::process::id()));
        let path = base.join("project");
        fs::create_dir_all(&path).unwrap();
        let git = |args: &[&str]| {
            assert!(
                Command::new("git")
                    .args([
                        "-c",
                        "user.name=Porty",
                        "-c",
                        "user.email=porty@example.invalid",
                        "-c",
                        "commit.gpgsign=false",
                        "-c",
                        "core.hooksPath=/dev/null"
                    ])
                    .args(args)
                    .current_dir(&path)
                    .output()
                    .unwrap()
                    .status
                    .success()
            );
        };
        git(&["init", "-b", "main"]);
        fs::write(
            path.join("package.json"),
            r#"{"scripts":{"dev":"node server.js"}}"#,
        )
        .unwrap();
        fs::write(
            path.join("server.js"),
            "require('http').createServer().listen(0,'127.0.0.1')",
        )
        .unwrap();
        git(&["add", "."]);
        git(&["commit", "-m", "base"]);
        git(&["switch", "-c", "feature"]);
        git(&["commit", "--allow-empty", "-m", "feature"]);
        git(&["switch", "main"]);
        git(&["merge", "--no-ff", "feature", "-m", "merge"]);
        git(&["switch", "feature"]);
        let mut child = Command::new("node")
            .current_dir(&path)
            .arg("server.js")
            .spawn()
            .unwrap();
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut manager = Manager::new(base.clone()).unwrap();
            for _ in 0..30 {
                if listeners().unwrap().contains_key(&path) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            manager.refresh();
            let target = manager
                .rows
                .iter()
                .find(|r| r.path == path)
                .unwrap()
                .clone();
            assert!(target.sweepable());
            let mut changed = target.clone();
            changed.listeners.clear();
            manager.sweep(vec![changed]);
            assert!(child.try_wait().unwrap().is_none());
            fs::write(path.join("dirty"), "work").unwrap();
            manager.sweep(vec![target.clone()]);
            assert!(
                !manager
                    .rows
                    .iter()
                    .find(|r| r.path == path)
                    .unwrap()
                    .sweepable()
            );
            assert!(child.try_wait().unwrap().is_none());
            fs::remove_file(path.join("dirty")).unwrap();
            manager.sweep(vec![target]);
            for _ in 0..30 {
                if child.try_wait().unwrap().is_some() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            assert!(child.try_wait().unwrap().is_some());
            manager.refresh();
            assert!(
                !manager
                    .rows
                    .iter()
                    .find(|r| r.path == path)
                    .unwrap()
                    .sweepable()
            );
        }));
        let _ = child.kill();
        let _ = child.wait();
        fs::remove_dir_all(base).unwrap();
        if let Err(e) = outcome {
            std::panic::resume_unwind(e)
        }
    }
    #[test]
    fn remove_project_whose_folder_was_deleted() {
        let base = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("porty-remove-{}", std::process::id()));
        let path = base.join("project");
        fs::create_dir_all(&path).unwrap();
        fs::write(
            path.join("package.json"),
            r#"{"scripts":{"dev":"node x.js"}}"#,
        )
        .unwrap();
        let mut manager = Manager::new(base.clone()).unwrap();
        manager.action("add", &path, None).unwrap();
        fs::remove_dir_all(&path).unwrap();
        manager.action("remove", &path, None).unwrap();
        assert!(manager.saved.is_empty());
        fs::remove_dir_all(base).unwrap();
    }
    #[test]
    fn external_server_round_trip() {
        let path = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("porty-test-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        fs::write(
            path.join("package.json"),
            r#"{"scripts":{"dev":"node server.js"}}"#,
        )
        .unwrap();
        fs::write(
            path.join("server.js"),
            // A second socket in the same process, like a dev server's HMR port.
            "const h=require('http');h.createServer().listen(+process.env.TEST_PORT,'127.0.0.1');h.createServer().listen(0,'127.0.0.1')",
        )
        .unwrap();
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let mut child = Command::new("node")
            .current_dir(&path)
            .arg("server.js")
            .env("TEST_PORT", port.to_string())
            .spawn()
            .unwrap();
        let mut manager = Manager::new(path.clone()).unwrap();
        let wait = |manager: &mut Manager, active: bool| {
            for _ in 0..30 {
                manager.refresh();
                if manager.rows.iter().any(|r| {
                    r.path == path
                        && if active {
                            r.ports.len() == 2 && r.ports.contains(&port)
                        } else {
                            r.ports.is_empty()
                        }
                }) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            panic!("fixture did not reach expected state");
        };
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            wait(&mut manager, true);
            assert!(manager.action("stop", &path, None).is_err());
            manager.action("stop_external", &path, None).unwrap();
            wait(&mut manager, false);
            manager.action("start", &path, None).unwrap();
            wait(&mut manager, true);
            manager.action("stop", &path, None).unwrap();
            wait(&mut manager, false);
        }));
        let _ = child.kill();
        let _ = child.wait();
        for job in manager.jobs.values_mut() {
            if job.child.try_wait().unwrap().is_none() {
                unsafe {
                    libc::kill(-(job.child.id() as i32), libc::SIGTERM);
                }
            }
        }
        fs::remove_dir_all(path).unwrap();
        if let Err(e) = outcome {
            std::panic::resume_unwind(e)
        }
    }
}
