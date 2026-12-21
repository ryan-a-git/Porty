mod clients;
mod icons;
mod install;
mod jsonc;
mod mcp;
mod repo;
mod servers;
mod settings;
mod ui;
use gpui::{App, Bounds, WindowBounds, WindowOptions, prelude::*, px, size};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use serde_json::Value;
use servers::{Manager, Row};
use std::{
    ffi::{CStr, c_char, c_void},
    fs,
    os::unix::{fs::PermissionsExt, net::UnixListener},
    path::PathBuf,
    sync::{
        OnceLock,
        mpsc::{self, Sender},
    },
    thread,
    time::Duration,
};

unsafe extern "C" {
    fn install_status(view: *mut c_void) -> bool;
    fn select_folder();
    fn show_panel();
}
struct Request {
    sweep: Option<Vec<Row>>,
    op: String,
    path: PathBuf,
    port: Option<u16>,
    reply: Option<Sender<Result<Value, String>>>,
}
static TX: OnceLock<Sender<Request>> = OnceLock::new();

fn request(op: &str, path: PathBuf, port: Option<u16>) {
    let _ = TX.get().unwrap().send(Request {
        sweep: None,
        op: op.into(),
        path,
        port,
        reply: None,
    });
}
#[unsafe(no_mangle)]
unsafe extern "C" fn add_folder(path: *const c_char) {
    if !path.is_null() {
        request(
            "add",
            PathBuf::from(unsafe { CStr::from_ptr(path) }.to_string_lossy().as_ref()),
            None,
        )
    }
}

fn submit_sweep(targets: Vec<Row>) {
    if !targets.is_empty() {
        let _ = TX.get().unwrap().send(Request {
            sweep: Some(targets),
            op: "sweep".into(),
            path: Default::default(),
            port: None,
            reply: None,
        });
    }
}

type Snapshot = (Vec<Row>, String);
fn worker(
    mut state: Manager,
    rx: mpsc::Receiver<Request>,
    updates: async_channel::Sender<Snapshot>,
) {
    let mut previous = None;
    loop {
        state.refresh();
        let snapshot = (state.rows.clone(), state.message.clone());
        if previous.as_ref() != Some(&snapshot) {
            if updates.send_blocking(snapshot.clone()).is_err() {
                break;
            }
            previous = Some(snapshot);
        }
        let interval = if state.rows.iter().any(|r| r.stopping) {
            Duration::from_millis(180)
        } else {
            Duration::from_secs(3)
        };
        match rx.recv_timeout(interval) {
            Ok(req) => {
                if let Some(targets) = req.sweep {
                    let mut preview = state.rows.clone();
                    for row in &mut preview {
                        if targets.contains(row) {
                            row.stopping = true;
                        }
                    }
                    let _ = updates.send_blocking((preview, String::new()));
                    previous = None;
                    state.sweep(targets);
                    continue;
                }
                if req.op == "quit" {
                    for row in state.rows.clone().into_iter().filter(|r| r.managed) {
                        let _ = state.action("stop", &row.path, None);
                    }
                    for _ in 0..60 {
                        if state.reap() {
                            break;
                        }
                        thread::sleep(Duration::from_millis(100));
                    }
                    updates.close();
                    break;
                }
                if matches!(req.op.as_str(), "stop" | "stop_external") {
                    let mut preview = state.rows.clone();
                    if let Some(row) = preview.iter_mut().find(|r| r.path == req.path) {
                        row.stopping = true;
                        let _ = updates.send_blocking((preview, String::new()));
                    }
                    previous = None;
                }
                let result = state.action(&req.op, &req.path, req.port);
                if let Some(reply) = req.reply {
                    let _ = reply.send(result);
                } else if let Err(e) = result {
                    state.message = e;
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            _ => {}
        }
    }
}

/// `porty agents [connect|remove]`: lists, connects or removes every detected MCP client.
fn agents(action: Option<&str>) -> i32 {
    let exe = std::env::current_exe().expect("the running binary has a path");
    let exe = exe.to_string_lossy();
    let job: fn(clients::Client, &str) -> Result<(), String> = match action {
        None => {
            for (client, status) in clients::scan(&exe) {
                println!("{}: {status:?}", client.label());
            }
            return 0;
        }
        Some("connect") => clients::connect,
        Some("remove") => clients::disconnect,
        Some(other) => {
            eprintln!("Unknown action “{other}”. Use: porty agents [connect|remove]");
            return 2;
        }
    };
    let mut failed = 0;
    for (client, _) in clients::scan(&exe) {
        match job(client, &exe) {
            Ok(()) => println!("{}: done", client.label()),
            Err(e) => {
                failed += 1;
                eprintln!("{}: {e}", client.label());
            }
        }
    }
    i32::from(failed > 0)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let home = std::env::var("HOME")?;
    let dir = PathBuf::from(&home).join("Library/Application Support/Porty");
    let socket = dir.join("porty.sock");
    if std::env::args().nth(1).as_deref() == Some("mcp") {
        mcp::run(&socket);
        return Ok(());
    }
    if std::env::args().nth(1).as_deref() == Some("agents") {
        std::process::exit(agents(std::env::args().nth(2).as_deref()));
    }
    fs::create_dir_all(&dir)?;
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
    let lock = fs::File::create(dir.join("app.lock"))?;
    lock.try_lock().map_err(|_| "Porty is already running")?;
    let _ = fs::remove_file(&socket);
    let listener = UnixListener::bind(&socket)?;
    let path = std::env::var("PATH").unwrap_or_default();
    // Finder launches with a minimal PATH. Set it before spawning threads.
    unsafe {
        std::env::set_var(
            "PATH",
            format!(
                "{path}:/opt/homebrew/bin:/usr/local/bin:{home}/.bun/bin:{home}/Library/pnpm:{home}/.volta/bin:{home}/.local/bin"
            ),
        )
    }
    let state = Manager::new(dir)?;
    let (tx, rx) = mpsc::channel();
    TX.set(tx).ok().unwrap();
    let (updates, stream) = async_channel::unbounded();
    thread::spawn(move || worker(state, rx, updates));
    thread::spawn(move || mcp::listen(listener));
    let exe = std::env::current_exe()?;
    let location = install::location(&exe);
    let exe = exe.to_string_lossy().into_owned();
    if matches!(location, install::Location::Installed) {
        // Porty moved or was reinstalled: point clients that already use it at this copy.
        let exe = exe.clone();
        thread::spawn(move || {
            for (client, result) in clients::repair(&exe) {
                if let Err(e) = result {
                    eprintln!("Couldn’t update Porty in {}: {e}", client.label());
                }
            }
        });
    }
    let setup = (!settings::Prefs::load().setup_done).then_some(match location {
        install::Location::Elsewhere(bundle) => ui::Setup::Move(bundle),
        _ => ui::Setup::Connect,
    });
    gpui_platform::application().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(400.), px(500.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: None,
                kind: gpui::WindowKind::PopUp,
                show: false,
                focus: false,
                is_resizable: false,
                is_movable: false,
                ..Default::default()
            },
            move |window, cx| {
                let RawWindowHandle::AppKit(handle) =
                    HasWindowHandle::window_handle(window).unwrap().as_raw()
                else {
                    unreachable!()
                };
                let shortcut = unsafe { install_status(handle.ns_view.as_ptr()) };
                if setup.is_some() {
                    unsafe { show_panel() };
                }
                cx.new(move |cx| ui::Panel::new(shortcut, stream, exe, setup, cx))
            },
        )
        .detach_and_log_err(cx);
    });
    Ok(())
}
