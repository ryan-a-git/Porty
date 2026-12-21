use crate::clients::{self, Client, Status};
use crate::install;
use crate::settings::{Mode, Prefs};
use crate::{Row, Snapshot, request, select_folder};
use gpui::{
    AnyElement, BoxShadow, Context, Div, ElementId, FontWeight, Hsla, SharedString, Stateful,
    Window, div, img, prelude::*, px, rgb, rgba,
};
use gpui::{ClipboardItem, ImageSource, StyledImage, WindowAppearance};
use std::time::{Duration, Instant};

// Surfaces, darkest to lightest. Each elevation step is a visibly different tone.
const FOOTER: u32 = 0x121417;
const BASE: u32 = 0x17191d;
const HEADER: u32 = 0x1e2126;
const ROW_HOVER: u32 = 0x1f2227;
const RAISED: u32 = 0x282c33;
const RAISED_HOVER: u32 = 0x333842;
const HAIRLINE: u32 = 0x2a2e35;

const TEXT: u32 = 0xf2f3f5;
const MUTED: u32 = 0x9aa1ab;
const FAINT: u32 = 0x6b727c;

const GREEN: u32 = 0x7ad7a6;

const YELLOW: u32 = 0xf2cf7a;
const RED: u32 = 0xf0a197;

const MONO: &str = "Menlo";

fn ink(hex: u32) -> Hsla {
    rgba(hex).into()
}

/// Raised level: a crisp contact shadow plus a short soft one, with a faint top-edge highlight.
fn raised(rgb: Palette) -> Vec<BoxShadow> {
    if rgb(BASE) == gpui::rgb(0xffffff) {
        return vec![
            BoxShadow::new(px(0.), px(1.), ink(0x14213328)).blur_radius(px(3.)),
            BoxShadow::new(px(0.), px(0.), ink(0x14213320)).spread_radius(px(1.)),
        ];
    }
    vec![
        BoxShadow::new(px(0.), px(1.), ink(0x000000b3)).blur_radius(px(2.)),
        BoxShadow::new(px(0.), px(4.), ink(0x00000066)).blur_radius(px(10.)),
        BoxShadow::new(px(0.), px(1.), ink(0xffffff12)).inset(),
    ]
}

unsafe extern "C" {
    fn porty_height(height: f64);
}

struct Group {
    title: String,
    icon: Option<ImageSource>,
    rows: Vec<(usize, String)>,
}

fn stopped_on_merged_branch(row: &Row) -> bool {
    row.repo.merged && row.ports.is_empty() && !row.managed && !row.stopping
}

fn group_rows(rows: &[Row], show_merged: bool) -> Vec<Group> {
    let mut groups = std::collections::BTreeMap::new();
    for (i, row) in rows.iter().enumerate() {
        if stopped_on_merged_branch(row) && !show_merged {
            continue;
        }
        let group = groups.entry(&row.repo.repository).or_insert_with(|| Group {
            title: row.repo.project.clone(),
            icon: crate::icons::find(&row.repo.root)
                .or_else(|| crate::icons::find(&row.repo.repository)),
            rows: vec![],
        });
        if group.icon.is_none() {
            group.icon = crate::icons::find(&row.path)
        }
        let branch = &row.repo.checkout_label;
        let name = if branch.is_empty() {
            "Local".into()
        } else {
            branch.to_string()
        };
        group.rows.push((i, name));
    }
    for group in groups.values_mut() {
        group.rows.sort_by_key(|(i, name)| {
            (
                rows[*i].repo.merged,
                name.clone(),
                rows[*i].repo.root.clone(),
                rows[*i].path.clone(),
            )
        });
    }
    groups.into_values().collect()
}

pub struct Panel {
    rows: Vec<Row>,
    groups: Vec<Group>,
    message: String,
    shortcut: bool,
    ready: bool,
    show_merged: bool,
    settings_open: bool,
    sweep_targets: Vec<Row>,
    closing: Vec<usize>,
    progress: f32,
    prefs: Prefs,
    notice: String,
    busy: bool,
    exe: String,
    setup: Option<Setup>,
    clients: Vec<(Client, Status)>,
    scanned: bool,
    picked: Vec<Client>,
    results: Vec<(Client, Result<(), String>)>,
}

/// A client action that runs off the main thread.
type Job = fn(Client, &str) -> Result<(), String>;

/// First-launch steps.
pub enum Setup {
    /// Running outside Applications. Carries the bundle to copy.
    Move(std::path::PathBuf),
    Connect,
}
impl Panel {
    pub fn new(
        shortcut: bool,
        stream: async_channel::Receiver<Snapshot>,
        exe: String,
        setup: Option<Setup>,
        cx: &mut Context<Self>,
    ) -> Self {
        if matches!(setup, Some(Setup::Connect)) {
            scan(exe.clone(), cx);
        }
        cx.spawn(async move |view, cx| {
            while let Ok((rows, message)) = stream.recv().await {
                let Ok(animate) = view.update(cx, |panel, cx| {
                    panel.closing = closing_rows(&panel.rows, &rows, panel.show_merged);
                    panel.progress = 0.;
                    cx.notify();
                    !panel.closing.is_empty()
                }) else {
                    return;
                };
                if animate {
                    let start = Instant::now();
                    loop {
                        cx.background_executor()
                            .timer(Duration::from_millis(16))
                            .await;
                        let t = (start.elapsed().as_secs_f32() / 0.24).min(1.);
                        if view
                            .update(cx, |panel, cx| {
                                panel.progress = t * t * (3. - 2. * t);
                                cx.notify()
                            })
                            .is_err()
                        {
                            return;
                        }
                        if t >= 1. {
                            break;
                        }
                    }
                }
                if view
                    .update(cx, |panel, cx| {
                        panel.closing.clear();
                        panel.progress = 0.;
                        panel.groups = group_rows(&rows, panel.show_merged);
                        panel.rows = rows;
                        panel.message = message;
                        panel.ready = true;
                        cx.notify();
                    })
                    .is_err()
                {
                    return;
                }
            }
            cx.update(|app| app.quit());
        })
        .detach();
        Self {
            rows: vec![],
            groups: vec![],
            message: String::new(),
            shortcut,
            ready: false,
            show_merged: false,
            settings_open: false,
            sweep_targets: vec![],
            closing: vec![],
            progress: 0.,
            prefs: Prefs::load(),
            notice: String::new(),
            busy: false,
            exe,
            setup,
            clients: vec![],
            scanned: false,
            picked: vec![],
            results: vec![],
        }
    }
}

fn badge(icon: &Option<ImageSource>, title: &str, size: f32) -> AnyElement {
    if let Some(icon) = icon {
        let fallback = title.to_owned();
        return img(icon.clone())
            .with_fallback(move || badge(&None, &fallback, size))
            .size(px(size))
            .rounded(px(size * 0.24))
            .flex_none()
            .into_any_element();
    }
    let initial = title
        .chars()
        .find(|c| c.is_alphanumeric())
        .unwrap_or('?')
        .to_uppercase()
        .to_string();
    let tints = [0x93bbf2, 0xf2cf7a, 0x7ad7a6, 0xf0a197, 0xc5b3f2];
    let tint = tints[title.bytes().map(usize::from).sum::<usize>() % tints.len()];
    div()
        .size(px(size))
        .flex_none()
        .rounded(px(size * 0.24))
        .bg(rgb(tint))
        .text_color(rgb(0x15181c))
        .text_size(px(size * 0.5))
        .font_weight(FontWeight::BOLD)
        .flex()
        .items_center()
        .justify_center()
        .shadow(raised(rgb))
        .child(initial)
        .into_any_element()
}

fn status(row: &Row) -> (&'static str, u32) {
    let active = !row.ports.is_empty();
    if row.stopping {
        ("Stopping…", YELLOW)
    } else if row.managed && !active {
        ("Starting…", YELLOW)
    } else if active {
        ("Running", GREEN)
    } else {
        ("Stopped", FAINT)
    }
}

type Palette = fn(u32) -> gpui::Rgba;
fn light(color: u32) -> gpui::Rgba {
    rgb(match color {
        BASE => 0xffffff,
        HEADER => 0xf6f7fa,
        FOOTER => 0xf1f3f6,
        ROW_HOVER => 0xf2f5f9,
        RAISED => 0xffffff,
        RAISED_HOVER => 0xe9eef3,
        HAIRLINE => 0xdde1e7,
        TEXT => 0x171b22,
        MUTED => 0x505966,
        FAINT => 0x626b77,
        GREEN => 0x087450,
        YELLOW => 0x936000,
        RED => 0xb12e26,
        0x3a3f48 => 0xb6bec8,
        0x3fae80 => 0x16865c,
        0x2a201b => 0xfff0e5,
        0x4a3328 => 0xe2b39b,
        0xf6c3a4 => 0x913915,
        _ => color,
    })
}

fn sweep_button(rows: &[Row], rgb: Palette, cx: &mut Context<Panel>) -> impl IntoElement + use<> {
    let enabled = rows.iter().any(Row::sweepable);
    let stroke = if rgb(BASE) == gpui::rgb(0xffffff) {
        "#333c46"
    } else {
        "#e1e6ed"
    };
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 24 24" fill="none" stroke="{stroke}" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M21 3 13 11M10 8l6 6-2 3-7-7zM7 10c-1 4-2 6-5 7 3 3 7 5 13 4l-1-4M8 16l-3 3m6-1-2 3"/></svg>"#
    );
    let icon = std::sync::Arc::new(gpui::Image::from_bytes(
        gpui::ImageFormat::Svg,
        svg.into_bytes(),
    ));
    div()
        .id("sweep")
        .flex()
        .items_center()
        .justify_center()
        .w(px(32.))
        .h(px(28.))
        .rounded(px(7.))
        .bg(rgb(RAISED))
        .shadow(raised(rgb))
        .child(img(icon).size(px(18.)))
        .when(!enabled, |s| s.opacity(0.35))
        .when(enabled, |s| {
            let targets = rows
                .iter()
                .filter(|r| r.sweepable())
                .cloned()
                .collect::<Vec<_>>();
            s.cursor_pointer()
                .hover(move |s| s.bg(rgb(RAISED_HOVER)))
                .on_click(cx.listener(move |panel, _, _, cx| {
                    panel.sweep_targets = targets.clone();
                    cx.notify()
                }))
        })
}

fn controls(row: &Row, index: usize, rgb: Palette) -> impl IntoElement {
    let path = row.path.clone();
    let active = !row.ports.is_empty();
    let mut out = div().flex().flex_none().items_center().gap_2();
    for &port in &row.ports {
        let target = path.clone();
        out = out.child(
            div()
                .id(format!("open-{index}-{port}"))
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(px(5.))
                .pl(px(8.))
                .pr(px(7.))
                .h(px(24.))
                .rounded(px(6.))
                .bg(rgb(RAISED))
                .shadow(raised(rgb))
                .hover(move |s| s.bg(rgb(RAISED_HOVER)))
                .child(
                    div()
                        .font_family(MONO)
                        .text_size(px(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(
                            div()
                                .flex()
                                .child(div().text_color(rgb(status(row).1)).child(":"))
                                .text_color(rgb(status(row).1))
                                .child(port.to_string()),
                        ),
                )
                .child(div().text_size(px(11.)).text_color(rgb(MUTED)).child("↗"))
                .on_click(move |_, _, _| request("open", target.clone(), Some(port))),
        );
    }
    if row.saved && !active && !row.managed {
        let target = path.clone();
        out = out.child(
            div()
                .id(("remove", index))
                .cursor_pointer()
                .px(px(6.))
                .h(px(24.))
                .flex()
                .items_center()
                .rounded(px(6.))
                .text_size(px(12.))
                .text_color(rgb(FAINT))
                .hover(move |s| s.text_color(rgb(RED)).bg(rgb(RAISED)))
                .child("Remove")
                .on_click(move |_, _, _| request("remove", target.clone(), None)),
        );
    }
    {
        let on = row.managed || active;
        let op = if row.managed {
            "stop"
        } else if active {
            "stop_external"
        } else {
            "start"
        };
        let mut toggle = div()
            .id(("toggle", index))
            .flex()
            .flex_none()
            .items_center()
            .w(px(34.))
            .h(px(20.))
            .p(px(2.))
            .rounded_full()
            .bg(rgb(if on { 0x3fae80 } else { 0x3a3f48 }))
            .shadow(vec![
                BoxShadow::new(px(0.), px(1.), ink(0x00000080))
                    .blur_radius(px(2.))
                    .inset(),
            ])
            .when(on, |s| s.justify_end())
            .when(row.stopping, |s| s.opacity(0.5))
            .child(
                div()
                    .size(px(16.))
                    .rounded_full()
                    .bg(rgb(0xffffff))
                    .shadow(vec![
                        BoxShadow::new(px(0.), px(1.), ink(0x00000099)).blur_radius(px(3.)),
                    ]),
            );
        if !row.stopping {
            toggle = toggle
                .cursor_pointer()
                .on_click(move |_, _, _| request(op, path.clone(), None));
        }
        out = out.child(toggle);
    }
    out
}

fn closing_rows(before: &[Row], after: &[Row], show_merged: bool) -> Vec<usize> {
    before
        .iter()
        .enumerate()
        .filter_map(|(i, old)| {
            let gone = after
                .iter()
                .find(|r| r.path == old.path)
                .is_none_or(|r| !show_merged && stopped_on_merged_branch(r));
            (old.stopping && gone).then_some(i)
        })
        .collect()
}

fn spinner(color: gpui::Rgba) -> impl IntoElement {
    gpui::canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            static CLOCK: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
            let angle = CLOCK.get_or_init(Instant::now).elapsed().as_secs_f32() * 8.;
            let mut arc = gpui::PathBuilder::stroke(px(1.7));
            for i in 0..=26 {
                let a = angle + i as f32 * 0.18;
                let p = bounds.center() + gpui::point(px(a.cos() * 5.), px(a.sin() * 5.));
                if i == 0 {
                    arc.move_to(p)
                } else {
                    arc.line_to(p)
                }
            }
            if let Ok(path) = arc.build() {
                window.paint_path(path, color);
            }
            window.request_animation_frame();
        },
    )
    .size(px(14.))
    .flex_none()
}

fn grouped(
    group: &Group,
    rows: &[Row],
    key: usize,
    rgb: Palette,
    closing: &[usize],
    progress: f32,
) -> impl IntoElement {
    let heading = div()
        .flex()
        .items_center()
        .gap(px(10.))
        .px_4()
        .pt(px(12.))
        .pb(px(4.))
        .child(badge(&group.icon, &group.title, 24.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_baseline()
                .gap_2()
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_ellipsis_middle()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(group.title.clone()),
                ),
        );
    let mut section = div()
        .id(("group", key))
        .flex()
        .flex_col()
        .pb(px(6.))
        .child(heading);
    for services in group.rows.chunk_by(|(a, _), (b, _)| {
        rows[*a].repo.root == rows[*b].repo.root && rows[*a].repo.branch == rows[*b].repo.branch
    }) {
        let (first, branch) = &services[0];
        let shared = services.len() > 1;
        if shared {
            let collapse = services.iter().all(|(i, _)| closing.contains(i));
            let first_color = status(&rows[*first]).1;
            let color = if services
                .iter()
                .all(|(i, _)| status(&rows[*i]).1 == first_color)
            {
                first_color
            } else {
                TEXT
            };
            section = section.child(
                div()
                    .pl_4()
                    .pr_4()
                    .pt_2()
                    .pb_1()
                    .when(collapse, |s| {
                        s.overflow_hidden()
                            .opacity(1. - progress)
                            .py_0()
                            .h(px(32. * (1. - progress)))
                    })
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(color))
                    .truncate()
                    .text_ellipsis_middle()
                    .child(if rows[*first].repo.merged {
                        format!("{branch} · Merged")
                    } else {
                        branch.clone()
                    }),
            );
        }
        for (index, _) in services {
            let row = &rows[*index];
            let (label, color) = status(row);
            let relative = row.path.strip_prefix(&row.repo.root).unwrap_or(&row.path);
            let service = relative
                .file_name()
                .map(|n| n.to_string_lossy().into_owned());
            let mut details = vec![];
            let title = if shared {
                match service {
                    Some(name)
                        if services
                            .iter()
                            .any(|(i, _)| i != index && rows[*i].path.ends_with(&name)) =>
                    {
                        relative.display().to_string()
                    }
                    Some(name) => name,
                    None => row.repo.project.clone(),
                }
            } else {
                if let Some(name) = service {
                    details.push(name)
                }
                if row.repo.merged {
                    details.push("Merged".into())
                }
                branch.clone()
            };
            if color != GREEN && !row.stopping {
                details.push(label.into())
            }
            section = section.child(
                div()
                    .id(("row", *index))
                    .flex()
                    .items_center()
                    .gap_3()
                    .mx_2()
                    .pl(px(if shared { 24. } else { 8. }))
                    .pr_2()
                    .py(px(if shared { 4. } else { 6. }))
                    .rounded(px(8.))
                    .when(closing.contains(index), |s| {
                        s.overflow_hidden()
                            .opacity(1. - progress)
                            .py_0()
                            .h(px((if shared {
                                32.
                            } else if details.is_empty() {
                                36.
                            } else {
                                48.
                            }) * (1. - progress)))
                    })
                    .hover(move |s| s.bg(rgb(ROW_HOVER)))
                    .when(row.stopping, |s| s.child(spinner(rgb(YELLOW))))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .truncate()
                                    .text_ellipsis_middle()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(if shared && color == GREEN {
                                        TEXT
                                    } else {
                                        color
                                    }))
                                    .child(title),
                            )
                            .when(!details.is_empty(), |s| {
                                s.child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(rgb(MUTED))
                                        .child(details.join(" · ")),
                                )
                            }),
                    )
                    .child(controls(row, *index, rgb)),
            );
        }
    }
    section
}

fn keycap(label: &'static str, rgb: Palette) -> impl IntoElement {
    div()
        .min_w(px(18.))
        .h(px(18.))
        .px(px(4.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .bg(rgb(RAISED))
        .shadow(raised(rgb))
        .text_size(px(11.))
        .text_color(rgb(MUTED))
        .child(label)
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rgb: Palette = match self.prefs.mode {
            Mode::Light => light,
            Mode::System
                if matches!(
                    window.appearance(),
                    WindowAppearance::Light | WindowAppearance::VibrantLight
                ) =>
            {
                light
            }
            _ => gpui::rgb,
        };
        if !self.sweep_targets.is_empty() {
            return self.sweep_view(rgb, cx).into_any_element();
        }
        if self.setup.is_some() {
            unsafe {
                porty_height(620.);
            }

            return self.setup_view(rgb, cx).into_any_element();
        }
        if self.settings_open {
            unsafe {
                porty_height(560.);
            }
            return self.settings_view(rgb, cx).into_any_element();
        }
        let running = self.rows.iter().filter(|r| !r.ports.is_empty()).count();
        let mut list = div().flex_none().flex().flex_col().py(px(6.));
        if self.groups.is_empty() {
            list = list.child(
                div()
                    .h(px(150.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .px_6()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(if self.ready {
                                "No active projects"
                            } else {
                                "Looking for dev servers…"
                            }),
                    )
                    .when(self.ready, |s| {
                        s.child(
                            div()
                                .text_size(px(12.))
                                .text_color(rgb(MUTED))
                                .child("Add a project to start its dev script from here."),
                        )
                    }),
            );
        }
        for (key, group) in self.groups.iter().enumerate() {
            if key > 0 {
                list = list.child(div().mx_4().my(px(4.)).h(px(1.)).bg(rgb(HAIRLINE)));
            }
            list = list.child(grouped(
                group,
                &self.rows,
                key,
                rgb,
                &self.closing,
                self.progress,
            ));
        }
        let hidden = self
            .rows
            .iter()
            .filter(|r| stopped_on_merged_branch(r))
            .count();
        let stopping = self.rows.iter().filter(|r| r.stopping).count();
        let summary: SharedString = match running {
            _ if stopping == 1 => "Stopping 1 server…".into(),
            _ if stopping > 1 => format!("Stopping {stopping} servers…").into(),
            0 => "Nothing running".into(),
            1 => "1 server running".into(),
            n => format!("{n} servers running").into(),
        };
        let measured = std::rc::Rc::new(std::cell::Cell::new(0.0_f32));
        let inner = measured.clone();
        let viewport = div()
            .on_children_prepainted(move |children, _, _| {
                if let Some(content) = children.first() {
                    inner.set(content.size.height.into());
                }
            })
            .id("projects")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(list);
        div()
            .on_children_prepainted(move |children, _, _| {
                let chrome: f32 = children
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| *i != 1)
                    .map(|(_, bounds)| f32::from(bounds.size.height))
                    .sum();
                if measured.get() > 0. {
                    unsafe {
                        porty_height((chrome + measured.get() + 2.) as f64);
                    }
                }
            })
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(BASE))
            .text_color(rgb(TEXT))
            .text_size(px(14.))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_3()
                    .px_4()
                    .pt(px(14.))
                    .pb(px(12.))
                    .bg(rgb(HEADER))
                    .border_b_1()
                    .border_color(rgb(HAIRLINE))
                    .shadow(vec![
                        BoxShadow::new(px(0.), px(1.), ink(0xffffff14)).inset(),
                        BoxShadow::new(px(0.), px(2.), ink(0x00000059)).blur_radius(px(6.)),
                    ])
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .font_weight(FontWeight::BOLD)
                                    .text_size(px(17.))
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child("Porty")
                                    .child(
                                        div()
                                            .id("settings")
                                            .cursor_pointer()
                                            .text_color(rgb(MUTED))
                                            .text_size(px(19.))
                                            .hover(move |s| s.text_color(rgb(TEXT)))
                                            .child("⚙︎")
                                            .on_click(cx.listener(|panel, _, _, cx| {
                                                panel.settings_open = true;
                                                panel.notice.clear();
                                                panel.rescan(cx);
                                                cx.notify()
                                            })),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(if stopping > 0 {
                                        YELLOW
                                    } else if running > 0 {
                                        GREEN
                                    } else {
                                        MUTED
                                    }))
                                    .child(summary),
                            ),
                    )
                    .child(sweep_button(&self.rows, rgb, cx))
                    .child(
                        div()
                            .id("add")
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .h(px(28.))
                            .px(px(11.))
                            .rounded(px(7.))
                            .bg(rgb(RAISED))
                            .shadow(raised(rgb))
                            .hover(move |s| s.bg(rgb(RAISED_HOVER)))
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .child(
                                div()
                                    .text_color(rgb(GREEN))
                                    .font_weight(FontWeight::BOLD)
                                    .child("+"),
                            )
                            .child("Add project")
                            .on_click(|_, _, _| unsafe { select_folder() }),
                    ),
            )
            .child(viewport)
            .when(hidden > 0, |s| {
                s.child(
                    div()
                        .id("merged")
                        .cursor_pointer()
                        .px_4()
                        .py_2()
                        .text_size(px(12.))
                        .text_color(rgb(MUTED))
                        .hover(move |s| s.text_color(rgb(TEXT)))
                        .child(if self.show_merged {
                            "Hide stopped servers on merged branches".to_string()
                        } else {
                            format!("Show stopped servers on merged branches ({hidden})")
                        })
                        .on_click(cx.listener(|panel, _, _, cx| {
                            panel.show_merged = !panel.show_merged;
                            panel.groups = group_rows(&panel.rows, panel.show_merged);
                            cx.notify()
                        })),
                )
            })
            .when(!self.message.is_empty(), |s| {
                s.child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(8.))
                        .px_4()
                        .py(px(9.))
                        .bg(rgb(0x2a201b))
                        .border_t_1()
                        .border_color(rgb(0x4a3328))
                        .text_size(px(12.))
                        .text_color(rgb(0xf6c3a4))
                        .child(div().flex_1().min_w_0().child(self.message.clone())),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .px_4()
                    .py(px(9.))
                    .bg(rgb(FOOTER))
                    .border_t_1()
                    .border_color(rgb(HAIRLINE))
                    .text_color(rgb(FAINT))
                    .text_size(px(12.))
                    .child(if self.shortcut {
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .child(keycap("⌃", rgb))
                            .child(keycap("⌥", rgb))
                            .child(keycap("P", rgb))
                            .child(div().ml(px(4.)).child("Show/Hide"))
                            .into_any_element()
                    } else {
                        div().child("Shortcut unavailable").into_any_element()
                    })
                    .child(
                        div()
                            .id("quit")
                            .cursor_pointer()
                            .px(px(6.))
                            .py(px(3.))
                            .rounded(px(5.))
                            .hover(move |s| s.text_color(rgb(TEXT)).bg(rgb(RAISED)))
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(div().text_size(px(16.)).child("×"))
                            .child("Quit")
                            .on_click(|_, _, _| request("quit", Default::default(), None)),
                    ),
            )
            .into_any_element()
    }
}

fn button(id: impl Into<ElementId>, label: impl Into<SharedString>, rgb: Palette) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .px_3()
        .h(px(30.))
        .rounded(px(7.))
        .bg(rgb(RAISED))
        .shadow(raised(rgb))
        .text_size(px(13.))
        .hover(move |s| s.bg(rgb(RAISED_HOVER)))
        .child(label.into())
}

fn primary(button: Stateful<Div>, rgb: Palette, enabled: bool) -> Stateful<Div> {
    let b = button
        .bg(rgb(GREEN))
        .text_color(rgb(BASE))
        .font_weight(FontWeight::SEMIBOLD)
        .hover(move |s| s.bg(rgb(GREEN)));
    if enabled {
        b
    } else {
        b.opacity(0.5).cursor_default()
    }
}

fn checkbox(checked: bool, rgb: Palette) -> Div {
    div()
        .flex_none()
        .size(px(16.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .text_size(px(11.))
        .font_weight(FontWeight::BOLD)
        .map(|s| {
            if checked {
                s.bg(rgb(GREEN)).text_color(rgb(BASE)).child("✓")
            } else {
                s.bg(rgb(RAISED)).shadow(raised(rgb))
            }
        })
}

/// The status line under a client: what happened on the last action, else its current state.
fn client_state(status: &Status, result: Option<&Result<(), String>>) -> Option<(String, u32)> {
    match result {
        Some(Ok(())) => return Some(("Connected".into(), GREEN)),
        Some(Err(e)) => return Some((e.clone(), RED)),
        None => {}
    }
    match status {
        Status::Connected => Some(("Connected".into(), GREEN)),
        Status::Outdated => Some(("Old location".into(), YELLOW)),
        Status::NotConnected => None,
        Status::Unreadable(e) => Some((e.clone(), RED)),
    }
}

/// A client's name with its state beside it. Errors are long, so they go on their own line.
fn client_text(label: &'static str, state: Option<(String, u32)>, rgb: Palette) -> Div {
    let (inline, below) = match state {
        Some((text, RED)) => (None, Some(text)),
        other => (other, None),
    };
    let small =
        |text: String, color: u32| div().text_size(px(12.)).text_color(rgb(color)).child(text);
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(label)
                .when_some(inline, |s, (text, color)| s.child(small(text, color))),
        )
        .when_some(below, |s, text| s.child(small(text, RED)))
}

fn header(title: &'static str, rgb: Palette) -> Div {
    div()
        .flex()
        .flex_none()
        .justify_between()
        .items_center()
        .px_4()
        .h(px(58.))
        .bg(rgb(HEADER))
        .border_b_1()
        .border_color(rgb(HAIRLINE))
        .child(
            div()
                .text_size(px(17.))
                .font_weight(FontWeight::BOLD)
                .child(title),
        )
}

fn scan(exe: String, cx: &mut Context<Panel>) {
    let task = cx
        .background_executor()
        .spawn(async move { clients::scan(&exe) });
    cx.spawn(async move |view, cx| {
        let found = task.await;
        let _ = view.update(cx, |panel, cx| {
            if !panel.scanned {
                panel.picked = found
                    .iter()
                    .filter(|(_, s)| matches!(s, Status::NotConnected | Status::Outdated))
                    .map(|(c, _)| *c)
                    .collect();
            }
            panel.clients = found;
            panel.scanned = true;
            cx.notify()
        });
    })
    .detach();
}

impl Panel {
    fn rescan(&mut self, cx: &mut Context<Self>) {
        scan(self.exe.clone(), cx);
    }

    /// Runs `job` for each client off the main thread, then records the results and rescans.
    fn apply(&mut self, targets: Vec<Client>, job: Job, cx: &mut Context<Self>) {
        if self.busy || targets.is_empty() {
            return;
        }
        self.busy = true;
        self.notice.clear();
        cx.notify();
        let exe = self.exe.clone();
        let task = cx.background_executor().spawn(async move {
            targets
                .into_iter()
                .map(|c| (c, job(c, &exe)))
                .collect::<Vec<_>>()
        });
        cx.spawn(async move |view, cx| {
            let results = task.await;
            let _ = view.update(cx, |panel, cx| {
                panel.busy = false;
                for (client, result) in results {
                    panel.results.retain(|(c, _)| *c != client);
                    panel.results.push((client, result));
                }
                panel.rescan(cx);
                cx.notify()
            });
        })
        .detach();
    }

    fn finish_setup(&mut self, cx: &mut Context<Self>) {
        self.prefs.setup_done = true;
        self.setup = None;
        self.results.clear();
        self.notice = match self.prefs.save() {
            Ok(()) => String::new(),
            Err(e) => format!("Couldn’t save settings: {e}"),
        };
        cx.notify();
    }

    fn copy_config(&mut self, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(clients::config(&self.exe)));
        self.notice = "Copied the config for other MCP clients.".into();
        cx.notify();
    }

    fn setup_view(&self, rgb: Palette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let shell = div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(BASE))
            .text_color(rgb(TEXT))
            .text_size(px(14.));
        let body = div().flex_1().min_h_0().flex().flex_col().gap_3().p_4();
        let text = |t: &'static str| div().text_size(px(13.)).text_color(rgb(MUTED)).child(t);
        let footer = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_end()
            .gap_2()
            .px_4()
            .py_3()
            .bg(rgb(FOOTER))
            .border_t_1()
            .border_color(rgb(HAIRLINE));
        let notice = div()
            .text_size(px(12.))
            .text_color(rgb(RED))
            .child(self.notice.clone());
        match self.setup.as_ref().expect("setup_view runs during setup") {
            Setup::Move(bundle) => {
                let bundle = bundle.clone();
                let busy = self.busy;
                shell
                    .child(header("Welcome to Porty", rgb))
                    .child(
                        body.child(div().font_weight(FontWeight::SEMIBOLD).child("Move Porty to Applications"))
                            .child(text("Your agents save the path to Porty when you connect them, so Porty needs a permanent home first. Porty copies itself to Applications and reopens from there."))
                            .child(notice),
                    )
                    .child(
                        footer
                            .child(button("later", "Not now", rgb).on_click(cx.listener(|panel, _, _, cx| {
                                panel.setup = Some(Setup::Connect);
                                panel.notice.clear();
                                panel.rescan(cx);
                                cx.notify()
                            })))
                            .child(
                                primary(button("move", if busy { "Moving…" } else { "Move to Applications" }, rgb), rgb, !busy)
                                    .on_click(cx.listener(move |panel, _, _, cx| {
                                        if panel.busy {
                                            return;
                                        }
                                        panel.busy = true;
                                        cx.notify();
                                        let bundle = bundle.clone();
                                        let task = cx.background_executor().spawn(async move {
                                            let app = install::move_to_applications(&bundle)?;
                                            install::relaunch_after_exit(&app)
                                        });
                                        cx.spawn(async move |view, cx| {
                                            let result = task.await;
                                            let _ = view.update(cx, |panel, cx| match result {
                                                Ok(()) => request("quit", Default::default(), None),
                                                Err(e) => {
                                                    panel.busy = false;
                                                    panel.notice = e;
                                                    cx.notify()
                                                }
                                            });
                                        })
                                        .detach();
                                    })),
                            ),
                    )
                    .into_any_element()
            }
            Setup::Connect => {
                let done = !self.results.is_empty();
                let mut list = div().flex().flex_col().gap(px(2.));
                for (i, (client, status)) in self.clients.iter().enumerate() {
                    let client = *client;
                    let result = self
                        .results
                        .iter()
                        .find(|(c, _)| *c == client)
                        .map(|(_, r)| r);
                    let connected = *status == Status::Connected;
                    let checked = connected || self.picked.contains(&client);
                    let selectable =
                        !done && !connected && !matches!(status, Status::Unreadable(_));
                    let state = client_state(status, result);
                    list = list.child(
                        div()
                            .id(("client", i))
                            .flex()
                            .items_start()
                            .gap_3()
                            .px_2()
                            .py(px(6.))
                            .rounded(px(7.))
                            .when(selectable, |s| {
                                s.cursor_pointer()
                                    .hover(move |s| s.bg(rgb(ROW_HOVER)))
                                    .on_click(cx.listener(move |panel, _, _, cx| {
                                        if let Some(at) =
                                            panel.picked.iter().position(|c| *c == client)
                                        {
                                            panel.picked.remove(at);
                                        } else {
                                            panel.picked.push(client);
                                        }
                                        cx.notify()
                                    }))
                            })
                            .child(div().mt(px(2.)).child(
                                checkbox(checked, rgb).when(!selectable, |s| s.opacity(0.6)),
                            ))
                            .child(client_text(client.label(), state, rgb)),
                    );
                }
                let picked = self
                    .picked
                    .iter()
                    .filter(|c| {
                        self.clients
                            .iter()
                            .any(|(k, s)| k == *c && *s != Status::Connected)
                    })
                    .count();
                let found = if !self.scanned {
                    text("Looking for agents…").into_any_element()
                } else if self.clients.is_empty() {
                    div()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(text("Porty didn’t find a supported agent. Paste this config into your MCP client’s settings."))
                        .child(button("copy", "Copy MCP config", rgb).on_click(cx.listener(|panel, _, _, cx| panel.copy_config(cx))))
                        .into_any_element()
                } else {
                    list.into_any_element()
                };
                let mut footer = footer;
                let nothing_to_do = self.scanned
                    && self
                        .clients
                        .iter()
                        .all(|(_, s)| matches!(s, Status::Connected | Status::Unreadable(_)));
                if done || nothing_to_do {
                    footer = footer
                        .when(done, |s| {
                            s.child(
                                div()
                                    .flex_1()
                                    .text_size(px(12.))
                                    .text_color(rgb(MUTED))
                                    .child("Restart open agents to load Porty."),
                            )
                        })
                        .child(
                            primary(button("finish", "Done", rgb), rgb, true)
                                .on_click(cx.listener(|panel, _, _, cx| panel.finish_setup(cx))),
                        );
                } else {
                    let ready = !self.busy && picked > 0;
                    let label = match (self.busy, picked) {
                        (true, _) => "Connecting…".to_string(),
                        (false, 1) => "Connect 1 agent".to_string(),
                        (false, n) => format!("Connect {n} agents"),
                    };
                    footer = footer
                        .child(
                            button("skip", "Skip", rgb)
                                .on_click(cx.listener(|panel, _, _, cx| panel.finish_setup(cx))),
                        )
                        .child(
                            primary(button("connect-all", label, rgb), rgb, ready).on_click(
                                cx.listener(|panel, _, _, cx| {
                                    let targets = panel.picked.clone();
                                    panel.apply(targets, clients::connect, cx)
                                }),
                            ),
                        );
                }
                shell
                    .child(header("Connect your agents", rgb))
                    .child(
                        body.child(text("Porty adds itself to each agent’s MCP settings. Your agents can then list, open, start, restart and stop your dev servers while Porty runs."))
                            .child(div().id("found").flex_1().min_h_0().overflow_y_scroll().child(found))
                            .child(notice),
                    )
                    .child(footer)
                    .into_any_element()
            }
        }
    }

    fn settings_view(&self, rgb: Palette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let mut modes = div().flex().gap_2();
        for (mode, name) in [
            (Mode::System, "System"),
            (Mode::Light, "Light"),
            (Mode::Dark, "Dark"),
        ] {
            modes = modes.child(
                button(name, name, rgb)
                    .flex_1()
                    .when(self.prefs.mode == mode, |s| {
                        s.bg(rgb(GREEN))
                            .text_color(rgb(BASE))
                            .hover(move |s| s.bg(rgb(GREEN)))
                    })
                    .on_click(cx.listener(move |panel, _, _, cx| {
                        panel.prefs.mode = mode;
                        panel.notice = match panel.prefs.save() {
                            Ok(()) => String::new(),
                            Err(e) => format!("Couldn’t save appearance: {e}"),
                        };
                        cx.notify();
                    })),
            );
        }
        let mut list = div().flex().flex_col().gap_3();
        if !self.scanned {
            list = list.child(
                div()
                    .text_size(px(13.))
                    .text_color(rgb(MUTED))
                    .child("Looking for agents…"),
            );
        } else if self.clients.is_empty() {
            list = list.child(
                div()
                    .text_size(px(13.))
                    .text_color(rgb(MUTED))
                    .child("No supported agents found."),
            );
        }
        for (i, (client, status)) in self.clients.iter().enumerate() {
            let client = *client;
            let result = self
                .results
                .iter()
                .find(|(c, _)| *c == client)
                .map(|(_, r)| r);
            let action: Option<(&str, Job)> = match status {
                Status::NotConnected => Some(("Connect", clients::connect)),
                Status::Outdated => Some(("Update", clients::connect)),
                Status::Connected => Some(("Remove", clients::disconnect)),
                Status::Unreadable(_) => None,
            };
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(client_text(
                        client.label(),
                        client_state(status, result),
                        rgb,
                    ))
                    .when_some(action, |s, (label, job)| {
                        let busy = self.busy;
                        s.child(
                            button(("client-action", i), label, rgb)
                                .when(busy, |b| b.opacity(0.5))
                                .on_click(cx.listener(move |panel, _, _, cx| {
                                    panel.apply(vec![client], job, cx)
                                })),
                        )
                    }),
            );
        }
        div().size_full().flex().flex_col().bg(rgb(BASE)).text_color(rgb(TEXT)).text_size(px(14.))
            .child(header("Settings", rgb).child(button("done", "Done", rgb).on_click(cx.listener(|panel, _, _, cx| {
                panel.settings_open = false;
                panel.results.clear();
                cx.notify()
            }))))
            .child(
                div().id("settings-body").flex_1().min_h_0().overflow_y_scroll().child(
                    div().flex().flex_col().p_4().gap_3()
                        .child(div().font_weight(FontWeight::SEMIBOLD).child("Appearance"))
                        .child(modes)
                        .child(div().my_1().h(px(1.)).bg(rgb(HAIRLINE)))
                        .child(div().font_weight(FontWeight::SEMIBOLD).child("MCP connections"))
                        .child(div().text_size(px(13.)).text_color(rgb(MUTED)).child("Let your agents list, open, start, restart and stop servers while Porty is running. Restart an agent after connecting it."))
                        .child(list)
                        .child(button("copy", "Copy MCP config for another client", rgb).on_click(cx.listener(|panel, _, _, cx| panel.copy_config(cx))))
                        .child(div().text_size(px(12.)).text_color(rgb(MUTED)).child(self.notice.clone())),
                ),
            )
    }
}

impl Panel {
    fn sweep_view(&self, rgb: Palette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let count = self.sweep_targets.len();
        let mut list = div().flex().flex_col().flex_none().px_4().py_2();
        let mut last = None;
        let mut headings = 0;
        for row in &self.sweep_targets {
            if last != Some(&row.repo.root) {
                last = Some(&row.repo.root);
                headings += 1;
                let branch = row
                    .repo
                    .branch
                    .strip_prefix("t3/")
                    .unwrap_or(&row.repo.branch);
                list = list.child(
                    div()
                        .h(px(32.))
                        .pt_2()
                        .truncate()
                        .text_ellipsis_middle()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format!("{} / {branch}", row.repo.project)),
                );
            }
            let service = row.path.strip_prefix(&row.repo.root).unwrap_or(&row.path);
            let name = if service.as_os_str().is_empty() {
                row.repo.project.clone()
            } else {
                service.display().to_string()
            };
            let ports = row
                .ports
                .iter()
                .map(|port| format!(":{port}"))
                .collect::<Vec<_>>()
                .join(", ");
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .h(px(26.))
                    .pl_3()
                    .gap_2()
                    .text_color(rgb(MUTED))
                    .child(div().flex_1().min_w_0().truncate().child(name))
                    .child(div().font_family(MONO).text_size(px(12.)).child(ports)),
            );
        }
        unsafe {
            porty_height((158 + headings * 32 + count * 26) as f64);
        }
        let valid = self.sweep_targets.iter().all(|row| self.rows.contains(row));
        let mut confirm = div()
            .id("confirm-sweep")
            .py_2()
            .px_3()
            .rounded_md()
            .bg(rgb(RED))
            .text_color(rgb(BASE))
            .font_weight(FontWeight::SEMIBOLD)
            .child(if count == 1 {
                "Stop server"
            } else {
                "Stop servers"
            });
        if valid {
            confirm = confirm
                .cursor_pointer()
                .hover(|s| s.opacity(0.86))
                .on_click(cx.listener(|panel, _, _, cx| {
                    if panel
                        .sweep_targets
                        .iter()
                        .all(|row| panel.rows.contains(row))
                    {
                        let targets = std::mem::take(&mut panel.sweep_targets);
                        for row in &mut panel.rows {
                            if targets.contains(row) {
                                row.stopping = true;
                            }
                        }
                        crate::submit_sweep(targets);
                        cx.notify();
                    }
                }));
        } else {
            confirm = confirm.opacity(0.4);
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(BASE))
            .text_color(rgb(TEXT))
            .text_size(px(13.))
            .child(
                div()
                    .flex_none()
                    .bg(rgb(HEADER))
                    .border_b_1()
                    .border_color(rgb(HAIRLINE))
                    .p_4()
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_weight(FontWeight::BOLD)
                            .child(if count == 1 {
                                "Stop 1 server on a merged branch?".into()
                            } else {
                                format!("Stop {count} servers on merged branches?")
                            }),
                    )
                    .child(div().text_color(rgb(MUTED)).mt_1().child(if valid {
                        "Only the servers below will stop."
                    } else {
                        "Servers changed. Cancel and review the list again."
                    })),
            )
            .child(
                div()
                    .id("sweep-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(list),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_end()
                    .gap_3()
                    .bg(rgb(FOOTER))
                    .border_t_1()
                    .border_color(rgb(HAIRLINE))
                    .px_4()
                    .py_3()
                    .child(
                        div()
                            .id("cancel-sweep")
                            .cursor_pointer()
                            .rounded_md()
                            .px_3()
                            .py_2()
                            .hover(move |s| s.bg(rgb(RAISED)))
                            .child("Cancel")
                            .on_click(cx.listener(|panel, _, _, cx| {
                                panel.sweep_targets.clear();
                                cx.notify()
                            })),
                    )
                    .child(confirm),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_collapse_confirmed_stops_that_leave_the_list() {
        let pending = Row {
            path: "/fixture".into(),
            ports: vec![5220],
            listeners: vec![42],
            saved: true,
            managed: false,
            stopping: true,
            repo: crate::repo::Repo {
                merged: true,
                ..Default::default()
            },
        };
        let before = std::slice::from_ref(&pending);
        let mut current = pending.clone();
        current.stopping = false;
        assert!(closing_rows(before, std::slice::from_ref(&current), false).is_empty());
        current.ports.clear();
        assert_eq!(
            closing_rows(before, std::slice::from_ref(&current), false),
            vec![0]
        );
        assert!(closing_rows(before, std::slice::from_ref(&current), true).is_empty());
        current.repo.merged = false;
        assert!(closing_rows(before, &[current], false).is_empty());
        assert_eq!(closing_rows(before, &[], false), vec![0]);
    }
}
