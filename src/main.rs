#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::time::{Duration, Instant};

use chrono::Local;
use eframe::egui::{self, Color32, Pos2, Sense, Stroke as EguiStroke, Vec2};
use egui::epaint::QuadraticBezierShape;
use tiny_skia::{LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke as SkiaStroke, Transform};

#[derive(Clone)]
struct Segment {
    from: Pos2,
    control: Pos2,
    to: Pos2,
    width: f32,
    color: Color32,
    rainbow_hue: Option<f32>,
    born: Instant,
    saved: bool,
}

struct TextItem {
    pos: Pos2,
    text: String,
    size: f32,
    color: Color32,
}

#[derive(PartialEq, Clone, Copy)]
enum SaveMode {
    All,
    NewOnly,
}

struct Speedpaint {
    segments: Vec<Segment>,
    text_items: Vec<TextItem>,
    canvas_size: Vec2,
    requested_width: u32,
    requested_height: u32,
    fit_to_window: bool,
    toolbar_visible: bool,
    fullscreen: bool,
    options_visible: bool,
    draw_on_hover: bool,
    input_speed: f32,
    brush_width: f32,
    fade_seconds: f32,
    capture_seconds: f32,
    brush_color: Color32,
    background: Color32,
    rainbow: bool,
    rainbow_hue: f32,
    rainbow_speed: f32,
    clear_together: bool,
    batch_started: Option<Instant>,
    text_mode: bool,
    text: String,
    save_mode: SaveMode,
    last_point: Option<Pos2>,
    last_raw_point: Option<Pos2>,
    curve_start: Option<Pos2>,
    last_snapshot: Instant,
    animation_start: Instant,
    snapshot_number: u64,
    status: String,
}

impl Default for Speedpaint {
    fn default() -> Self {
        Self {
            segments: Vec::new(),
            text_items: Vec::new(),
            canvas_size: Vec2::new(1417.0, 1417.0),
            requested_width: 1417,
            requested_height: 1417,
            fit_to_window: false,
            toolbar_visible: true,
            fullscreen: false,
            options_visible: true,
            draw_on_hover: false,
            input_speed: 1.0,
            brush_width: 2.0,
            fade_seconds: 3.0,
            capture_seconds: 1.0,
            brush_color: Color32::from_rgb(245, 247, 252),
            background: Color32::from_rgb(15, 19, 26),
            rainbow: false,
            rainbow_hue: 0.0,
            rainbow_speed: 0.12,
            clear_together: false,
            batch_started: None,
            text_mode: false,
            text: String::new(),
            save_mode: SaveMode::All,
            last_point: None,
            last_raw_point: None,
            curve_start: None,
            last_snapshot: Instant::now(),
            animation_start: Instant::now(),
            snapshot_number: 0,
            status: "Draw with the left mouse button".into(),
        }
    }
}

impl Speedpaint {
    fn controls(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(&self.status);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Clear").clicked() {
                        self.clear();
                    }
                    if ui
                        .button(if self.options_visible {
                            "Hide options"
                        } else {
                            "Show options"
                        })
                        .clicked()
                    {
                        self.options_visible = !self.options_visible;
                    }
                });
            });
            if !self.options_visible {
                return;
            }
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.label("Brush");
                ui.add(egui::Slider::new(&mut self.brush_width, 1.0..=20.0));
                ui.add(
                    egui::DragValue::new(&mut self.brush_width)
                        .range(1.0..=20.0)
                        .speed(0.5),
                );
                ui.label("Fade");
                ui.add(egui::Slider::new(&mut self.fade_seconds, 0.1..=1010.0).logarithmic(true));
                ui.add(
                    egui::DragValue::new(&mut self.fade_seconds)
                        .range(0.1..=1010.0)
                        .speed(0.1)
                        .suffix(" s"),
                );
                ui.label("Capture");
                ui.add(
                    egui::DragValue::new(&mut self.capture_seconds)
                        .range(0.1..=120.0)
                        .speed(0.1)
                        .suffix(" s"),
                );
                ui.checkbox(&mut self.draw_on_hover, "Draw on hover");
                ui.checkbox(&mut self.clear_together, "Clear together");
                ui.label("Input speed");
                ui.add(
                    egui::Slider::new(&mut self.input_speed, 0.25..=12.0)
                        .suffix("×")
                        .logarithmic(true),
                );
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Brush color");
                ui.color_edit_button_srgba(&mut self.brush_color);
                ui.label("Background");
                ui.color_edit_button_srgba(&mut self.background);
                ui.checkbox(&mut self.rainbow, "Rainbow");
                ui.label("Rainbow speed");
                ui.add(egui::Slider::new(&mut self.rainbow_speed, 0.0..=1.0));
                ui.checkbox(&mut self.text_mode, "Text");
                ui.add(egui::TextEdit::singleline(&mut self.text).desired_width(180.0));
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Canvas");
                ui.add(egui::DragValue::new(&mut self.requested_width).range(1..=16384));
                ui.label("×");
                ui.add(egui::DragValue::new(&mut self.requested_height).range(1..=16384));
                if ui.button("Apply size").clicked() {
                    self.apply_size();
                }
                ui.checkbox(&mut self.fit_to_window, "Fit to window");
                ui.separator();
                ui.radio_value(&mut self.save_mode, SaveMode::All, "Save all");
                ui.radio_value(&mut self.save_mode, SaveMode::NewOnly, "Save new only");
                if ui.button("Save now").clicked() {
                    self.save_snapshot(true);
                }
            });
        });
    }

    fn canvas(&mut self, ui: &mut egui::Ui) {
        let available = ui.available_size().max(Vec2::splat(1.0));
        let scale = if self.fit_to_window {
            (available.x / self.canvas_size.x)
                .min(available.y / self.canvas_size.y)
                .max(0.001)
        } else {
            1.0
        };
        let shown_size = self.canvas_size * scale;
        let draw = |ui: &mut egui::Ui, this: &mut Self| {
            let (response, painter) = ui.allocate_painter(shown_size, Sense::click_and_drag());
            let rect = response.rect;
            painter.rect_filled(rect, 0.0, this.background);
            painter.rect_stroke(
                rect,
                0.0,
                EguiStroke::new(1.0_f32, Color32::GRAY),
                egui::StrokeKind::Inside,
            );

            let rainbow_shift = this.rainbow_speed * this.animation_start.elapsed().as_secs_f32();
            for segment in &this.segments {
                let color = segment
                    .rainbow_hue
                    .map(|h| hsv((h + rainbow_shift).fract(), 0.85, 1.0))
                    .unwrap_or(segment.color);
                painter.add(QuadraticBezierShape::from_points_stroke(
                    [
                        rect.min + segment.from.to_vec2() * scale,
                        rect.min + segment.control.to_vec2() * scale,
                        rect.min + segment.to.to_vec2() * scale,
                    ],
                    false,
                    Color32::TRANSPARENT,
                    EguiStroke::new((segment.width * scale).max(0.5), color),
                ));
            }
            for item in &this.text_items {
                painter.text(
                    rect.min + item.pos.to_vec2() * scale,
                    egui::Align2::LEFT_BOTTOM,
                    &item.text,
                    egui::FontId::proportional((item.size * scale).max(1.0)),
                    item.color,
                );
            }

            // `Response::interact_pointer_pos` is primarily reliable while an
            // interaction is active. Read passive pointer motion from the
            // context so hover drawing also works inside a ScrollArea.
            let pointer = ui.ctx().pointer_hover_pos().filter(|p| rect.contains(*p));
            let primary_down = ui.input(|i| i.pointer.primary_down());
            if this.text_mode && response.clicked() {
                if let Some(p) = pointer {
                    if !this.text.is_empty() {
                        let v = (p - rect.min) / scale;
                        this.text_items.push(TextItem {
                            pos: Pos2::new(v.x, v.y),
                            text: this.text.clone(),
                            size: (this.brush_width * 4.0).max(12.0),
                            color: this.brush_color,
                        });
                    }
                }
                this.finish_stroke();
            } else if !this.text_mode && (this.draw_on_hover || primary_down) {
                if let Some(p) = pointer {
                    let v = (p - rect.min) / scale;
                    let raw = Pos2::new(v.x, v.y);
                    let logical = if let (Some(previous), Some(previous_raw)) =
                        (this.last_point, this.last_raw_point)
                    {
                        let delta = (raw - previous_raw) * this.input_speed;
                        let accelerated = Pos2::new(
                            (previous.x + delta.x).clamp(0.0, this.canvas_size.x),
                            (previous.y + delta.y).clamp(0.0, this.canvas_size.y),
                        );
                        let delta = accelerated - previous;
                        if delta.length() > 3.0 {
                            // Gently round large, fast pointer jumps while
                            // leaving slow detail work completely untouched.
                            previous + delta * 0.65
                        } else {
                            accelerated
                        }
                    } else {
                        raw
                    };
                    if let Some(previous) = this.last_point {
                        if previous.distance(logical) > 0.05 {
                            let start = this.curve_start.unwrap_or(previous);
                            let end = Pos2::new(
                                (previous.x + logical.x) * 0.5,
                                (previous.y + logical.y) * 0.5,
                            );
                            this.add_segment(start, previous, end);
                            this.curve_start = Some(end);
                        }
                    }
                    this.last_point = Some(logical);
                    this.last_raw_point = Some(raw);
                    this.status = if this.draw_on_hover {
                        "Receiving hover input"
                    } else {
                        "Receiving mouse input"
                    }
                    .into();
                } else {
                    this.finish_stroke();
                }
            } else {
                this.finish_stroke();
            }
        };

        if self.fit_to_window {
            draw(ui, self);
        } else {
            egui::ScrollArea::both()
                .auto_shrink([false, false])
                .show(ui, |ui| draw(ui, self));
        }
    }

    fn add_segment(&mut self, from: Pos2, control: Pos2, to: Pos2) {
        let rainbow_hue = self.rainbow.then_some(self.rainbow_hue);
        if self.rainbow {
            self.rainbow_hue = (self.rainbow_hue + from.distance(to) / 360.0).fract();
        }
        let now = Instant::now();
        self.segments.push(Segment {
            from,
            control,
            to,
            width: self.brush_width,
            color: self.brush_color,
            rainbow_hue,
            born: now,
            saved: false,
        });
        if self.clear_together && self.batch_started.is_none() {
            self.batch_started = Some(now);
        }
    }

    fn finish_stroke(&mut self) {
        if let (Some(start), Some(end)) = (self.curve_start, self.last_point) {
            if start.distance(end) > 0.05 {
                self.add_segment(start, end, end);
            }
        }
        self.last_point = None;
        self.last_raw_point = None;
        self.curve_start = None;
    }

    fn apply_size(&mut self) {
        self.canvas_size = Vec2::new(self.requested_width as f32, self.requested_height as f32);
        for s in &mut self.segments {
            s.from.x = s.from.x.clamp(0.0, self.canvas_size.x);
            s.from.y = s.from.y.clamp(0.0, self.canvas_size.y);
            s.control.x = s.control.x.clamp(0.0, self.canvas_size.x);
            s.control.y = s.control.y.clamp(0.0, self.canvas_size.y);
            s.to.x = s.to.x.clamp(0.0, self.canvas_size.x);
            s.to.y = s.to.y.clamp(0.0, self.canvas_size.y);
        }
        self.status = format!(
            "Canvas resized to {} × {}",
            self.requested_width, self.requested_height
        );
    }

    fn clear(&mut self) {
        self.segments.clear();
        self.text_items.clear();
        self.last_point = None;
        self.last_raw_point = None;
        self.curve_start = None;
        self.batch_started = None;
    }

    fn clear_strokes(&mut self) {
        self.segments.clear();
        self.last_point = None;
        self.last_raw_point = None;
        self.curve_start = None;
        self.batch_started = None;
    }

    fn update_fade(&mut self) {
        let now = Instant::now();
        if self.clear_together {
            if self
                .batch_started
                .is_some_and(|t| now.duration_since(t).as_secs_f32() >= self.fade_seconds)
            {
                self.save_snapshot(true);
                self.clear_strokes();
            }
        } else {
            self.segments
                .retain(|s| now.duration_since(s.born).as_secs_f32() < self.fade_seconds);
        }
    }

    fn snapshot_root() -> PathBuf {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|p| p.join("snapshots")))
            .unwrap_or_else(|| PathBuf::from("snapshots"))
    }

    fn save_snapshot(&mut self, force_all: bool) {
        let selected: Vec<_> = self
            .segments
            .iter()
            .filter(|s| force_all || self.save_mode == SaveMode::All || !s.saved)
            .cloned()
            .collect();
        if selected.is_empty() {
            return;
        }
        let Some(mut pixmap) = Pixmap::new(self.requested_width, self.requested_height) else {
            self.status = "Canvas is too large to save".into();
            return;
        };
        for segment in &selected {
            let mut pb = PathBuilder::new();
            pb.move_to(segment.from.x, segment.from.y);
            pb.quad_to(
                segment.control.x,
                segment.control.y,
                segment.to.x,
                segment.to.y,
            );
            if let Some(path) = pb.finish() {
                let mut paint = Paint::default();
                // Snapshots use a consistent black stroke regardless of the
                // interactive brush color shown on the canvas.
                paint.set_color_rgba8(0, 0, 0, segment.color.a());
                paint.anti_alias = true;
                let stroke = SkiaStroke {
                    width: segment.width,
                    line_cap: LineCap::Round,
                    line_join: LineJoin::Round,
                    ..Default::default()
                };
                pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
            }
        }
        let now = Local::now();
        let directory = Self::snapshot_root()
            .join(now.format("%Y-%m-%d").to_string())
            .join(now.format("%H-00").to_string());
        if std::fs::create_dir_all(&directory).is_err() {
            self.status = "Could not create snapshots folder".into();
            return;
        }
        self.snapshot_number += 1;
        let name = format!(
            "drawing-{}-{:04}.png",
            now.format("%Y%m%d-%H%M%S-%3f"),
            self.snapshot_number
        );
        match pixmap.save_png(directory.join(&name)) {
            Ok(()) => {
                for s in &mut self.segments {
                    if selected.iter().any(|x| x.born == s.born) {
                        s.saved = true;
                    }
                }
                self.status = format!("Saved {}/{name}", now.format("%Y-%m-%d/%H-00"));
            }
            Err(e) => self.status = format!("Snapshot failed: {e}"),
        }
    }
}

impl eframe::App for Speedpaint {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Tab)) {
            self.toolbar_visible = !self.toolbar_visible;
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F11)) {
            self.fullscreen = !self.fullscreen;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
        }

        self.update_fade();
        if self.last_snapshot.elapsed().as_secs_f32() >= self.capture_seconds {
            self.save_snapshot(false);
            self.last_snapshot = Instant::now();
        }
        if self.toolbar_visible {
            self.controls(ctx);
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(Color32::from_rgb(45, 48, 53)))
            .show(ctx, |ui| self.canvas(ui));
        ctx.request_repaint_after(Duration::from_millis(16));
    }
}

fn hsv(h: f32, s: f32, v: f32) -> Color32 {
    let i = (h * 6.0).floor() as i32;
    let f = h * 6.0 - i as f32;
    let p = v * (1.0 - s);
    let q = v * (1.0 - f * s);
    let t = v * (1.0 - (1.0 - f) * s);
    let (r, g, b) = match i.rem_euclid(6) {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    Color32::from_rgb((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8)
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport: egui::ViewportBuilder::default()
            .with_title("Speedpaint Tool")
            .with_inner_size([1100.0, 900.0])
            .with_min_inner_size([720.0, 500.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Speedpaint Tool",
        options,
        Box::new(|_| Ok(Box::new(Speedpaint::default()))),
    )
}
