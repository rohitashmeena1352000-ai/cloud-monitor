#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod rc;

use eframe::egui::{self, Color32, RichText};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

const DRIVES: [(&str, u16); 3] = [
    ("MEGA 1 (M:)", 5571),
    ("Google Drive 1 (G:)", 5572),
    ("MM_Gdrive (H:)", 5573),
];
const GREEN: Color32 = Color32::from_rgb(80, 190, 120);
const AMBER: Color32 = Color32::from_rgb(225, 165, 60);
const RED: Color32 = Color32::from_rgb(225, 90, 90);
static BEEP: AtomicBool = AtomicBool::new(true);

type Reply = Option<Result<rc::Snapshot, String>>;
type State = Arc<Mutex<Vec<Reply>>>;

struct App {
    state: State,
    on_top: bool,
    title: String,
}

/// config.json is optional. It is only needed if the mounts get a password.
fn load_config() -> rc::Config {
    let beside_exe = std::env::current_exe().ok().map(|p| p.with_file_name("config.json"));
    std::fs::read_to_string("config.json")
        .ok()
        .or_else(|| beside_exe.and_then(|p| std::fs::read_to_string(p).ok()))
        .and_then(|s| serde_json::from_str(s.trim_start_matches('\u{feff}')).ok())
        .unwrap_or_default()
}

/// Adds Windows fonts for Japanese, Chinese, Korean and Hindi file names.
fn load_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    for file in ["msgothic.ttc", "msyh.ttc", "malgun.ttf", "Nirmala.ttc", "Nirmala.ttf"] {
        if let Ok(bytes) = std::fs::read(format!("C:\\Windows\\Fonts\\{file}")) {
            // Leaked once on purpose, so egui does not keep a second copy.
            let data = egui::FontData::from_static(Box::leak(bytes.into_boxed_slice()));
            fonts.font_data.insert(file.into(), data);
            for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                fonts.families.entry(family).or_default().push(file.into());
            }
        }
    }
    ctx.set_fonts(fonts);
}

fn beep() {
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        extern "system" {
            fn MessageBeep(kind: u32) -> i32;
        }
        // SAFETY: MessageBeep only takes an integer.
        unsafe { MessageBeep(0x40) };
    }
}

fn pending(s: &rc::Snapshot) -> u64 {
    s.cache.uploads_queued + s.cache.uploads_in_progress
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut visuals = egui::Visuals::dark();
        visuals.override_text_color = Some(Color32::from_gray(215));
        cc.egui_ctx.set_visuals(visuals);
        load_fonts(&cc.egui_ctx);
        let state: State = Arc::new(Mutex::new(vec![None, None, None]));
        let cfg = load_config();
        for (i, (_, port)) in DRIVES.into_iter().enumerate() {
            let (state, cfg, ctx) = (state.clone(), cfg.clone(), cc.egui_ctx.clone());
            thread::spawn(move || {
                let agent = rc::agent();
                let mut before = 0;
                loop {
                    let result = rc::poll(&agent, &cfg, port);
                    if let Ok(s) = &result {
                        if before > 0 && pending(s) == 0 && BEEP.load(Ordering::Relaxed) {
                            beep();
                        }
                        before = pending(s);
                    }
                    state.lock().unwrap()[i] = Some(result);
                    ctx.request_repaint();
                    thread::sleep(Duration::from_secs(1));
                }
            });
        }
        App { state, on_top: false, title: String::new() }
    }
}

fn size(bytes: f64) -> String {
    if bytes < 0.0 {
        return "unknown".into();
    }
    let units = ["B", "KB", "MB", "GB", "TB"];
    let (mut v, mut u) = (bytes, 0);
    while v >= 1024.0 && u < units.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    format!("{v:.1} {}", units[u])
}

fn time(seconds: Option<f64>) -> String {
    let Some(s) = seconds.filter(|s| *s >= 0.0) else { return "unknown time".into() };
    let s = s as u64;
    match (s / 3600, s % 3600 / 60, s % 60) {
        (0, 0, sec) => format!("{sec}s"),
        (0, min, sec) => format!("{min}m {sec:02}s"),
        (hr, min, _) => format!("{hr}h {min:02}m"),
    }
}

fn rate(a: &rc::Active) -> f64 {
    if a.speed_avg > 0.0 { a.speed_avg } else { a.speed }
}

fn bar(ui: &mut egui::Ui, done: i64, total: i64) {
    let f = if total > 0 { (done as f32 / total as f32).clamp(0.0, 1.0) } else { 0.0 };
    ui.add(egui::ProgressBar::new(f).text(format!("{:.1}%", f * 100.0)));
}

fn drive(ui: &mut egui::Ui, name: &str, port: u16, result: &Reply) {
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(name).size(17.0).strong());
        let s = match result {
            Some(Ok(s)) => s,
            Some(Err(e)) => {
                ui.colored_label(RED, e);
                return;
            }
            None => {
                ui.label("Connecting…");
                return;
            }
        };
        ui.colored_label(GREEN, "Online");
        ui.label(format!(
            "Waiting: {}   Uploading: {}   Cache: {}",
            s.cache.uploads_queued,
            s.cache.uploads_in_progress,
            size(s.cache.bytes_used as f64)
        ));
        if s.cache.out_of_space {
            ui.colored_label(RED, "Cache disk is full. Free some space.");
        }
        if s.cache.errored_files > 0 {
            ui.colored_label(RED, format!("Files with errors: {}", s.cache.errored_files));
        }

        if s.active.is_empty() {
            ui.label(if pending(s) > 0 { "Waiting to upload" } else { "Idle" });
        } else if s.active.len() > 1 {
            let done: i64 = s.active.iter().map(|a| a.bytes).sum();
            let total: i64 = s.active.iter().map(|a| a.size.max(0)).sum();
            let speed: f64 = s.active.iter().map(rate).sum();
            let eta = (speed > 0.0).then(|| (total - done).max(0) as f64 / speed);
            ui.label(format!(
                "All {} files: {} of {} at {}/s, {} left",
                s.active.len(), size(done as f64), size(total as f64), size(speed), time(eta)
            ));
            bar(ui, done, total);
        }
        for a in &s.active {
            let kind = if s.queue.iter().any(|q| q.name == a.name) {
                "Upload"
            } else if s.cache.uploads_in_progress == 0 {
                "Download"
            } else {
                "Transfer"
            };
            ui.add_space(4.0);
            ui.label(format!("{kind}: {}", a.name));
            bar(ui, a.bytes, a.size);
            ui.small(format!(
                "{} of {} at {}/s, {} left",
                size(a.bytes as f64), size(a.size as f64), size(rate(a)), time(a.eta)
            ));
        }

        let waiting: Vec<_> = s.queue.iter().filter(|q| !q.uploading).collect();
        if !waiting.is_empty() {
            egui::CollapsingHeader::new(format!("Waiting files ({})", waiting.len()))
                .id_salt(("queue", port))
                .show(ui, |ui| {
                    for q in waiting {
                        let retry = if q.tries > 0 { format!(", tried {} times", q.tries) } else { String::new() };
                        ui.label(format!("{} ({}{retry})", q.name, size(q.size as f64)));
                    }
                });
        }

        egui::CollapsingHeader::new(format!("History ({})", s.done.len()))
            .id_salt(("history", port))
            .show(ui, |ui| {
                egui::ScrollArea::vertical().id_salt(port).max_height(160.0).show(ui, |ui| {
                    for d in &s.done {
                        let at = d.completed_at.get(11..19).unwrap_or("");
                        ui.label(format!("{at}  {} ({})", d.name, size(d.size as f64)));
                        if !d.error.is_empty() {
                            ui.colored_label(RED, &d.error);
                        }
                    }
                });
            });
    });
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        let results = self.state.lock().unwrap().clone();
        let snaps: Vec<_> = results.iter().filter_map(|r| r.as_ref()?.as_ref().ok()).collect();
        let uploads: u64 = snaps.iter().map(|s| pending(s)).sum();
        let speed: f64 = snaps.iter().flat_map(|s| &s.active).map(rate).sum();
        let (color, text) = if uploads > 0 {
            (AMBER, "Uploading. Don't shut down yet.")
        } else if snaps.len() < DRIVES.len() {
            (AMBER, "Unknown. Not all drives are replying.")
        } else if snaps.iter().any(|s| s.cache.errored_files > 0) {
            (RED, "Check errors before shutting down.")
        } else if snaps.iter().any(|s| !s.active.is_empty()) {
            (GREEN, "Uploads done. Downloads still running.")
        } else {
            (GREEN, "Safe to shut down")
        };

        let title = if uploads > 0 {
            format!("{uploads} uploading - Cloud Monitor")
        } else {
            format!("{text} - Cloud Monitor")
        };
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }

        egui::TopBottomPanel::top("status").show(ctx, |ui| {
            ui.add_space(6.0);
            ui.label(RichText::new(text).size(18.0).strong().color(color));
            ui.label(format!("Total speed: {}/s", size(speed)));
            ui.small("Finish copying and close your files first.");
            ui.horizontal(|ui| {
                if ui.checkbox(&mut self.on_top, "Always on top").changed() {
                    let level = if self.on_top {
                        egui::WindowLevel::AlwaysOnTop
                    } else {
                        egui::WindowLevel::Normal
                    };
                    ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(level));
                }
                let mut sound = BEEP.load(Ordering::Relaxed);
                if ui.checkbox(&mut sound, "Beep when uploads finish").changed() {
                    BEEP.store(sound, Ordering::Relaxed);
                }
            });
            ui.add_space(4.0);
        });
        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                for ((name, port), result) in DRIVES.into_iter().zip(&results) {
                    drive(ui, name, port, result);
                    ui.add_space(8.0);
                }
            });
        });
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([440.0, 640.0]),
        ..Default::default()
    };
    eframe::run_native("Cloud Monitor", options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}
