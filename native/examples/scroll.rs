// Windowed counterpart to the component-only scroll_10_mib benchmark.
#[path = "../src"]
#[allow(dead_code)]
mod app {
    pub mod palettes;
    pub mod picker;
    pub mod response;
    pub mod theme;
    pub mod toast;
}
use app::{palettes, picker, response, theme, toast};
use eframe::egui::*;
use response::{Body, Reply, Viewer};
use std::time::{Duration, Instant};
struct Bench {
    reply: Reply,
    viewer: Viewer,
    last: Instant,
    samples: Vec<Duration>,
    frame: usize,
}
impl eframe::App for Bench {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        let now = Instant::now();
        if self.frame >= 20 {
            self.samples.push(now - self.last);
        }
        self.last = now;
        if self.samples.len() == 200 {
            self.samples.sort();
            println!(
                "200 frames, median {:?}, p95 {:?}",
                self.samples[99], self.samples[189]
            );
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        CentralPanel::default().show(ctx, |ui| {
            let host = response::Host {
                path: None,
                stacked: false,
            };
            self.viewer.scroll_offset = Some(self.frame as f32 * 114.);
            self.viewer.show(ui, &self.reply, host);
        });
        self.frame += 1;
        ctx.request_repaint();
    }
}
fn main() -> eframe::Result {
    let row = r#"{"name":"Bruno","latency":123,"ok":true},"#;
    // Just under Bruno's default 10 MB preview limit, so the body shows
    // without the large response warning.
    let count = (10 * 1024 * 1024 - 8) / row.len();
    let raw = format!("[{}null]", row.repeat(count)).into_bytes();
    let reply = Reply {
        status: 200,
        elapsed: Duration::ZERO,
        headers: vec![],
        reason: None,
        failed: false,
        view: Body::new(&raw).into(),
        raw: raw.into(),
        url: String::new(),
        results: Default::default(),
        logs: vec![],
        errors: vec![],
        script_errors: vec![],
    };
    let options = eframe::NativeOptions {
        vsync: false,
        viewport: ViewportBuilder::default().with_inner_size([900., 650.]),
        ..Default::default()
    };
    eframe::run_native(
        "Bruno response benchmark",
        options,
        Box::new(move |cc| {
            theme::install(&cc.egui_ctx);
            Ok(Box::new(Bench {
                reply,
                viewer: Viewer::default(),
                last: Instant::now(),
                samples: vec![],
                frame: 0,
            }))
        }),
    )
}
