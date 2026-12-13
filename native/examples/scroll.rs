// Windowed counterpart to the component-only scroll_10_mib benchmark.
#[path = "../src/response.rs"]
#[allow(dead_code)]
mod response;
#[path = "../src/theme.rs"]
#[allow(dead_code)]
mod theme;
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
            self.viewer.show(ui, &self.reply);
            let id = ui.make_persistent_id(Id::new("scroll_area"));
            let mut scroll = scroll_area::State::load(ctx, id).expect("response scroll area");
            scroll.offset.y = self.frame as f32 * 114.;
            scroll.store(ctx, id);
        });
        self.frame += 1;
        ctx.request_repaint();
    }
}
fn main() -> eframe::Result {
    let row = r#"{"name":"Bruno","latency":123,"ok":true},"#;
    let count = 10 * 1024 * 1024 / row.len() + 1;
    let raw = format!("[{}null]", row.repeat(count)).into_bytes();
    let reply = Reply {
        status: 200,
        elapsed: Duration::ZERO,
        headers: vec![],
        report: String::new(),
        failed: false,
        view: Body::new(&raw).into(),
        raw,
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
