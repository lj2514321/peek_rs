mod interop_spike;
mod mpv_probe;
mod telemetry;

use std::time::Instant;

use iced::mouse;
use iced::widget::shader::{self, Shader};
use iced::widget::{button, column, container, row, text, text_input, Space};
use iced::{window, Alignment, Background, Border, Color, Element, Length, Rectangle, Size, Subscription, Task, Theme};
use peek_gpu::ShowcasePrimitive;

use mpv_probe::{probe_libmpv, MpvProbeResult};
use telemetry::{compute_frame_stats, log_line, sample_memory};

fn main() -> iced::Result {
    let start = Instant::now();
    if std::env::args().any(|a| a == "--interop-bench") {
        let code = interop_spike::run_interop_spike();
        std::process::exit(code);
    }
    let auto_bench = std::env::args().any(|a| a == "--auto-bench");

    iced::application(
        move || SpikeApp::boot(start, auto_bench),
        SpikeApp::update,
        SpikeApp::view,
    )
    .title(|_: &SpikeApp| String::from("PEeK Phase 0 Spike (iced_wgpu + WGSL)"))
    .theme(|_: &SpikeApp| Theme::Dark)
    .subscription(SpikeApp::subscription)
    .window(window::Settings {
        size: Size::new(1120.0, 720.0),
        min_size: Some(Size::new(760.0, 500.0)),
        ..Default::default()
    })
    .run()
}

struct SpikeApp {
    start_instant: Instant,
    auto_bench: bool,
    bench_phase: u8,
    bench_exit_sent: bool,

    ime_query: String,
    active_tab: usize,
    lens_pos: f32,
    lens_vel: f32,
    lens_lift: f32,

    progress: f32,
    target_progress: f32,
    direction: f32,
    is_radial: bool,
    origin: [f32; 2],
    press_glow: f32,

    animating: bool,
    last_tick: Instant,
    frame_deltas_ms: Vec<f32>,
    mem_ws_mb: f64,
    mem_priv_mb: f64,
    mpv: MpvProbeResult,
}

#[derive(Debug, Clone)]
enum Message {
    ImeChanged(String),
    SelectTab(usize),
    ToggleDome(bool),
    CanvasClicked([f32; 2]),
    Tick(Instant),
}

impl SpikeApp {
    fn boot(start_instant: Instant, auto_bench: bool) -> (Self, Task<Message>) {
        let mpv = probe_libmpv();
        let mem = sample_memory();
        let boot_ms = start_instant.elapsed().as_secs_f32() * 1000.0;
        log_line(&format!(
            "{{\"event\":\"spike_boot\",\"auto_bench\":{},\"boot_ms\":{:.2},\"working_set_mb\":{:.1},\"private_mb\":{:.1},\"mpv_api\":\"{}\",\"mpv_create_ok\":{},\"mpv_dll\":\"{}\",\"mpv_err\":\"{}\"}}",
            auto_bench,
            boot_ms,
            mem.working_set_mb,
            mem.private_mb,
            mpv.api_version.as_deref().unwrap_or("none"),
            mpv.create_ok,
            mpv.dll_path
                .as_ref()
                .map(|p| p.display().to_string().replace('\\', "/"))
                .unwrap_or_default(),
            mpv.error.as_deref().unwrap_or("")
        ));

        let app = Self {
            start_instant,
            auto_bench,
            bench_phase: 0,
            bench_exit_sent: false,
            ime_query: String::new(),
            active_tab: 0,
            lens_pos: 0.0,
            lens_vel: 0.0,
            lens_lift: 0.0,
            progress: 0.0,
            target_progress: if auto_bench { 1.0 } else { 0.0 },
            direction: 1.0,
            is_radial: false,
            origin: [0.5, 0.5],
            press_glow: 0.0,
            animating: auto_bench,
            last_tick: Instant::now(),
            frame_deltas_ms: Vec::with_capacity(240),
            mem_ws_mb: mem.working_set_mb,
            mem_priv_mb: mem.private_mb,
            mpv,
        };
        (app, Task::none())
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::ImeChanged(s) => {
                log_line(&format!(
                    "{{\"event\":\"ime_input\",\"chars\":{},\"bytes\":{},\"text\":\"{}\"}}",
                    s.chars().count(),
                    s.len(),
                    s.replace('\\', "\\\\").replace('"', "\\\"")
                ));
                self.ime_query = s;
            }
            Message::SelectTab(idx) => {
                let target = idx as f32 / 4.0;
                self.direction = if idx >= self.active_tab { 1.0 } else { -1.0 };
                self.active_tab = idx;
                self.press_glow = 0.85;
                self.is_radial = false;
                self.target_progress = if self.target_progress < 0.5 { 1.0 } else { 0.0 };
                self.start_anim();
                let _ = target;
            }
            Message::ToggleDome(radial) => {
                self.is_radial = radial;
                self.origin = [0.5, 0.48];
                self.direction = if self.target_progress < 0.5 { 1.0 } else { -1.0 };
                self.target_progress = if self.target_progress < 0.5 { 1.0 } else { 0.0 };
                self.press_glow = 0.9;
                self.start_anim();
            }
            Message::CanvasClicked(origin) => {
                self.is_radial = true;
                self.origin = origin;
                self.target_progress = if self.target_progress < 0.5 { 1.0 } else { 0.0 };
                self.press_glow = 1.0;
                self.start_anim();
            }
            Message::Tick(now) => {
                let dt_ms = (now - self.last_tick).as_secs_f32() * 1000.0;
                let dt = (dt_ms / 1000.0).clamp(0.001, 0.05);
                self.last_tick = now;

                if dt_ms > 0.5 && dt_ms < 250.0 {
                    self.frame_deltas_ms.push(dt_ms);
                }

                // Spring glide for dock droplet lens.
                let lens_target = self.active_tab as f32 / 4.0;
                let force = (lens_target - self.lens_pos) * 180.0 - self.lens_vel * 20.0;
                self.lens_vel += force * dt;
                self.lens_pos = (self.lens_pos + self.lens_vel * dt).clamp(0.0, 1.0);
                let speed = self.lens_vel.abs();
                let desired_lift = (speed * 0.9).clamp(0.0, 1.0);
                self.lens_lift += (desired_lift - self.lens_lift) * (dt * 12.0).min(1.0);

                // Linear dome transition (~620ms).
                let step = dt / 0.62;
                if (self.target_progress - self.progress).abs() <= step {
                    self.progress = self.target_progress;
                } else if self.target_progress > self.progress {
                    self.progress += step;
                } else {
                    self.progress -= step;
                }

                self.press_glow = (self.press_glow - dt * 1.8).max(0.0);

                let settled = (self.target_progress - self.progress).abs() < 0.001
                    && (lens_target - self.lens_pos).abs() < 0.001
                    && self.lens_vel.abs() < 0.005
                    && self.press_glow < 0.01;

                if settled {
                    if self.auto_bench {
                        self.bench_phase += 1;
                        match self.bench_phase {
                            1 => {
                                // Phase 1: glide dock + trigger radial dome transition
                                self.active_tab = 4;
                                self.is_radial = true;
                                self.origin = [0.72, 0.35];
                                self.target_progress = 0.0;
                                self.press_glow = 0.9;
                            }
                            _ => {
                                if !self.bench_exit_sent {
                                    self.bench_exit_sent = true;
                                    let mem = sample_memory();
                                    self.mem_ws_mb = mem.working_set_mb;
                                    self.mem_priv_mb = mem.private_mb;
                                    let stats = compute_frame_stats(&self.frame_deltas_ms);
                                    let total_ms = self.start_instant.elapsed().as_secs_f32() * 1000.0;
                                    log_line(&format!(
                                        "{{\"event\":\"auto_bench_done\",\"total_ms\":{:.1},\"frames\":{},\"frame_p50_ms\":{:.2},\"frame_p95_ms\":{:.2},\"frame_p99_ms\":{:.2},\"frame_max_ms\":{:.2},\"working_set_mb\":{:.1},\"private_mb\":{:.1},\"mpv_api\":\"{}\",\"mpv_create_ok\":{}}}",
                                        total_ms,
                                        stats.count,
                                        stats.p50_ms,
                                        stats.p95_ms,
                                        stats.p99_ms,
                                        stats.max_ms,
                                        mem.working_set_mb,
                                        mem.private_mb,
                                        self.mpv.api_version.as_deref().unwrap_or("none"),
                                        self.mpv.create_ok
                                    ));
                                    self.animating = false;
                                    return iced::exit();
                                }
                            }
                        }
                    } else {
                        let mem = sample_memory();
                        self.mem_ws_mb = mem.working_set_mb;
                        self.mem_priv_mb = mem.private_mb;
                        self.animating = false;
                    }
                }
            }
        }
        Task::none()
    }

    fn start_anim(&mut self) {
        self.last_tick = Instant::now();
        self.animating = true;
    }

    fn subscription(&self) -> Subscription<Message> {
        if self.animating {
            window::frames().map(Message::Tick)
        } else {
            Subscription::none()
        }
    }

    fn view(&self) -> Element<'_, Message> {
        let stats = compute_frame_stats(&self.frame_deltas_ms);
        let accent = if self.target_progress > 0.5 {
            [0.42, 0.72, 1.0]
        } else {
            [0.92, 0.76, 0.52]
        };

        let header = row![
            text("PEeK Phase 0 Spike").size(20).color(Color::WHITE),
            Space::new().width(16),
            text(format!(
                "RAM: {:.1} MB WS / {:.1} MB Priv  |  libmpv: {} ({})",
                self.mem_ws_mb,
                self.mem_priv_mb,
                self.mpv.api_version.as_deref().unwrap_or("missing"),
                if self.mpv.create_ok { "OK" } else { "FAIL" }
            ))
            .size(12)
            .color(Color::from_rgb(0.75, 0.79, 0.86)),
            Space::new().width(Length::Fill),
            text(format!(
                "Frames({}) p50 {:.1} / p95 {:.1} / p99 {:.1} ms",
                stats.count, stats.p50_ms, stats.p95_ms, stats.p99_ms
            ))
            .size(12)
            .color(Color::from_rgb(0.92, 0.78, 0.55)),
        ]
        .align_y(Alignment::Center)
        .padding([10, 16]);

        let ime_row = row![
            text("中文 IME 测试:").size(13).color(Color::from_rgb(0.82, 0.85, 0.90)),
            text_input("在此切换微软拼音输入中文测试...", &self.ime_query)
                .on_input(Message::ImeChanged)
                .width(Length::Fixed(320.0)),
            text(format!(
                "chars={} bytes={}",
                self.ime_query.chars().count(),
                self.ime_query.len()
            ))
            .size(12)
            .color(Color::from_rgb(0.66, 0.72, 0.80)),
            Space::new().width(Length::Fill),
            button("水平穹顶").on_press(Message::ToggleDome(false)),
            button("径向穹顶").on_press(Message::ToggleDome(true)),
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .padding([0, 16]);

        let dock_controls = row![
            tab_btn("首页", 0, self.active_tab),
            tab_btn("媒体库", 1, self.active_tab),
            tab_btn("收藏", 2, self.active_tab),
            tab_btn("本地", 3, self.active_tab),
            tab_btn("设置", 4, self.active_tab),
            Space::new().width(Length::Fill),
            text("点击下方画布任意位置触发径向穹顶转场（观察浮岛真实 Snell 折射）")
                .size(12)
                .color(Color::from_rgb(0.65, 0.70, 0.78)),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .padding([4, 16]);

        let canvas = Shader::new(ShowcaseProgram {
            progress: self.progress,
            direction: self.direction,
            is_radial: self.is_radial,
            origin: self.origin,
            lens_center_ratio: self.lens_pos,
            lens_lift: self.lens_lift,
            press_glow: self.press_glow,
            accent,
        })
        .width(Length::Fill)
        .height(Length::Fill);

        container(
            column![
                header,
                ime_row,
                dock_controls,
                container(canvas)
                    .padding(12)
                    .width(Length::Fill)
                    .height(Length::Fill),
            ]
            .spacing(8),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .style(|_| container::Style {
            background: Some(Background::Color(Color::from_rgb(0.035, 0.04, 0.055))),
            ..Default::default()
        })
        .into()
    }
}

fn tab_btn<'a>(label: &'a str, idx: usize, active: usize) -> Element<'a, Message> {
    let selected = idx == active;
    button(text(label).size(13))
        .on_press(Message::SelectTab(idx))
        .style(move |_, _| button::Style {
            background: Some(Background::Color(if selected {
                Color::from_rgba(0.92, 0.76, 0.52, 0.25)
            } else {
                Color::from_rgba(1.0, 1.0, 1.0, 0.06)
            })),
            text_color: Color::WHITE,
            border: Border {
                color: Color::from_rgba(1.0, 1.0, 1.0, if selected { 0.45 } else { 0.14 }),
                width: 1.0,
                radius: 8.0.into(),
            },
            ..Default::default()
        })
        .into()
}

struct ShowcaseProgram {
    progress: f32,
    direction: f32,
    is_radial: bool,
    origin: [f32; 2],
    lens_center_ratio: f32,
    lens_lift: f32,
    press_glow: f32,
    accent: [f32; 3],
}

impl shader::Program<Message> for ShowcaseProgram {
    type State = ();
    type Primitive = ShowcasePrimitive;

    fn update(
        &self,
        _state: &mut Self::State,
        event: &iced::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<shader::Action<Message>> {
        if let iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) = event {
            if let Some(pos) = cursor.position_in(bounds) {
                let u = (pos.x / bounds.width.max(1.0)).clamp(0.0, 1.0);
                let v = (pos.y / bounds.height.max(1.0)).clamp(0.0, 1.0);
                return Some(shader::Action::publish(Message::CanvasClicked([u, v])));
            }
        }
        None
    }

    fn draw(
        &self,
        _state: &Self::State,
        _cursor: mouse::Cursor,
        bounds: Rectangle,
    ) -> Self::Primitive {
        ShowcasePrimitive {
            progress: self.progress,
            direction: self.direction,
            is_radial: self.is_radial,
            origin: self.origin,
            lens_center_ratio: self.lens_center_ratio,
            lens_lift: self.lens_lift,
            press_glow: self.press_glow,
            accent: self.accent,
            viewport_size: Size::new(bounds.width, bounds.height),
            bounds_origin: [bounds.x, bounds.y],
            bounds_size: [bounds.width, bounds.height],
        }
    }
}
