//! The platform shell — the only stateful code in the game.
//!
//! It owns exactly one `World` value and replaces it each frame with
//! `ui::frame(world, input, msgs, steps, dt)`. Everything else is pure.

use driftlight::render::Renderer;
use driftlight::sim::world::{Mode, Subject};
use driftlight::sim::{gen, World};
use driftlight::ui::{self, camera::camera, input::Input, msg::Msg, radial, view::view, widgets};
use glam::Vec2;
use miniquad::*;

// DECISION fixed-60hz-step [deliberate]: The sim runs at a fixed 60 steps a second, at most 6 per frame, and drops time beyond a quarter second.
//   why: deterministic physics; a slow machine runs the game in slow motion instead of spiralling.
const DT: f32 = 1.0 / 60.0;
/// Pointer travel (pixels) before a held button counts as a drag, not a click.
const DRAG_PX: f32 = 5.0;

struct App {
    world: Option<World>,
    renderer: Renderer,
    input: Input,
    /// Button presses, hit-tested against buttons straight away.
    clicks: Vec<Vec2>,
    /// Left clicks (press + release without dragging), for click targets.
    releases: Vec<Vec2>,
    /// Where a held button went down, and how far the pointer has wandered.
    press: Option<(Vec2, f32)>,
    /// The left button went down here, at this time: held long enough
    /// without dragging, it opens a radial menu.
    hold: Option<(Vec2, f64)>,
    /// The radial menu was opened by the hold in progress.
    radial_hold: bool,
    /// The left button went down on an open radial menu.
    radial_press: bool,
    /// Messages from the event handlers, for the next frame.
    pending: Vec<Msg>,
    widgets: Vec<widgets::Widget>,
    cursor: CursorIcon,
    last: f64,
    acc: f64,
}

impl App {
    fn new() -> App {
        // DECISION new-galaxy-every-launch [default]: Each launch generates a fresh galaxy from the clock; there is no saving. The seed and demo stage can only be fixed at build time.
        //   alt: save and load the `World`, which is a plain value and would serialise easily.
        let seed = (date::now() * 1000.0) as u64 % 1_000_000;
        let seed = option_env!("DRIFTLIGHT_SEED").and_then(|s| s.parse().ok()).unwrap_or(seed);
        let world = gen::new_world(seed);
        let world = match option_env!("DRIFTLIGHT_DEMO") {
            Some(stage) => driftlight::sim::demo::stage(world, stage),
            None => world,
        };
        App {
            world: Some(world),
            renderer: Renderer::new(),
            input: Input::default(),
            clicks: vec![],
            releases: vec![],
            press: None,
            hold: None,
            radial_hold: false,
            radial_press: false,
            pending: vec![],
            widgets: vec![],
            cursor: CursorIcon::Default,
            last: date::now(),
            acc: 0.0,
        }
    }

    fn screen(&self) -> widgets::Screen {
        let (w, h) = window::screen_size();
        let bias = self.world.as_ref().map_or(0, |w| w.view.ui_scale);
        widgets::Screen { mouse: self.input.mouse, ..widgets::Screen::scaled(w.max(1.0), h.max(1.0), bias) }
    }

    /// The OS cursor costs no frames of latency, so it's never drawn by the
    /// game: a crosshair under direct control, a hand over anything clickable.
    fn update_cursor(&mut self) {
        let Some(w) = self.world.as_ref() else { return };
        let p = self.input.mouse;
        let clickable = w.view.radial.is_some() || widgets::over_any(&self.widgets, p) || widgets::hot(&self.widgets, p).is_some();
        let icon = if self.input.dragging && !w.view.mouse_steer {
            CursorIcon::Move
        } else if w.view.mode == Mode::Flight && w.view.mouse_steer {
            CursorIcon::Crosshair
        } else if clickable {
            CursorIcon::Pointer
        } else {
            CursorIcon::Default
        };
        if icon != self.cursor {
            self.cursor = icon;
            window::set_mouse_cursor(icon);
        }
    }

    /// What holding the left button at `p` would open a menu on, and how
    /// long it must be held: things quickly, open space (in flight) only
    /// after a longer, deliberate hold, so a pause before a drag doesn't.
    fn hold_subject(&self, p: Vec2) -> Option<(Subject, f64)> {
        let w = self.world.as_ref()?;
        if let Some(subject) = widgets::hot(&self.widgets, p).and_then(radial::subject_of) {
            return Some((subject, radial::HOLD));
        }
        if w.view.mode != Mode::Flight || w.view.showroom.is_some() || widgets::over_any(&self.widgets, p) {
            return None;
        }
        let sc = self.screen();
        let cam = camera(w, sc.w / sc.h);
        Some((Subject::Space(cam.ray(p, sc.size())), radial::HOLD * 2.0))
    }
}

impl EventHandler for App {
    fn update(&mut self) {
        let now = date::now();
        self.acc = (self.acc + (now - self.last)).min(0.25);
        self.last = now;
        let steps = (self.acc / DT as f64) as usize;
        self.acc -= steps as f64 * DT as f64;

        let sc = self.screen();
        self.input.screen = sc.size();
        self.input.over_ui = widgets::over_any(&self.widgets, self.input.mouse);
        // A click no widget wants is a click in the world (or on the map).
        let mut hot_msgs = vec![];
        for p in self.releases.drain(..) {
            match widgets::hot(&self.widgets, p) {
                Some(m) => hot_msgs.push(m.clone()),
                None if !widgets::over_any(&self.widgets, p) => self.input.click = Some(p),
                None => {}
            }
        }
        // A long enough hold, without dragging, opens a radial menu.
        if let Some((p, t0)) = self.hold {
            let open = self.world.as_ref().is_some_and(|w| w.view.radial.is_some());
            if !self.input.buttons[0] || self.input.dragging || self.input.buttons[1] || open {
                self.hold = None;
            } else if let Some((subject, wait)) = self.hold_subject(p) {
                if now - t0 >= wait {
                    // Keep the whole ring (and its labels) on screen.
                    let m = Vec2::new(110.0, 95.0) * sc.s;
                    let at = p.clamp(m, (sc.size() - m).max(m));
                    self.pending.push(Msg::RadialOpen(at, subject));
                    self.radial_hold = true;
                    self.hold = None;
                }
            } else {
                self.hold = None;
            }
        }
        let world = self.world.take().expect("world");
        let mut msgs = std::mem::take(&mut self.pending);
        msgs.extend(ui::input::messages(&world, &self.input));
        msgs.extend(self.clicks.drain(..).filter_map(|p| widgets::hit(&self.widgets, p).cloned()));
        msgs.extend(hot_msgs);
        self.world = Some(ui::frame(world, &self.input, msgs, steps.min(6), DT));
        self.input.pressed.clear();
        self.input.wheel = 0.0;
        self.input.motion = Vec2::ZERO;
        self.input.click = None;
        self.update_cursor();
    }

    fn draw(&mut self) {
        let sc = self.screen();
        let w = self.world.as_ref().expect("world");
        let cam = camera(w, sc.w / sc.h);
        self.widgets = view(w, &sc, &cam);
        self.renderer.draw(w, &self.widgets, &sc, self.input.mouse);
    }

    fn mouse_motion_event(&mut self, x: f32, y: f32) {
        let p = Vec2::new(x, y);
        self.input.motion += p - self.input.mouse;
        if let Some((_, moved)) = &mut self.press {
            *moved += p.distance(self.input.mouse);
            if *moved > DRAG_PX {
                self.input.dragging = true;
            }
        }
        self.input.mouse = p;
    }

    fn mouse_wheel_event(&mut self, _x: f32, y: f32) {
        self.input.wheel += y;
    }

    fn mouse_button_down_event(&mut self, b: MouseButton, x: f32, y: f32) {
        self.input.mouse = Vec2::new(x, y);
        let p = self.input.mouse;
        let menu = self.world.as_ref().is_some_and(|w| w.view.radial.is_some());
        if self.press.is_none() {
            self.press = Some((p, 0.0));
            self.input.dragging = false;
        }
        let over_ui = widgets::over_any(&self.widgets, p);
        match b {
            // An open radial menu has the left button to itself.
            MouseButton::Left if menu => self.radial_press = true,
            MouseButton::Left => {
                self.clicks.push(p);
                self.input.buttons[0] = !over_ui;
                if !over_ui && !self.input.buttons[1] {
                    self.hold = Some((p, date::now()));
                }
            }
            MouseButton::Right => {
                self.input.buttons[1] = true;
                self.input.direct = !over_ui && !menu;
            }
            MouseButton::Middle => self.input.buttons[2] = true,
            _ => {}
        }
    }

    fn mouse_button_up_event(&mut self, b: MouseButton, x: f32, y: f32) {
        let p = Vec2::new(x, y);
        match b {
            MouseButton::Left => self.input.buttons[0] = false,
            MouseButton::Right => {
                self.input.buttons[1] = false;
                self.input.direct = false;
            }
            MouseButton::Middle => self.input.buttons[2] = false,
            _ => {}
        }
        if b == MouseButton::Left {
            self.hold = None;
            if self.radial_hold || self.radial_press {
                let first = self.radial_hold;
                (self.radial_hold, self.radial_press) = (false, false);
                if let Some(w) = self.world.as_ref() {
                    let sc = widgets::Screen { mouse: p, ..self.screen() };
                    self.pending.extend(radial::release(w, &sc, p, first));
                }
            } else if !self.input.dragging {
                self.releases.push(p);
            }
        }
        if !self.input.buttons.iter().any(|&d| d) {
            self.press = None;
            self.input.dragging = false;
        }
    }

    fn key_down_event(&mut self, k: KeyCode, _m: KeyMods, repeat: bool) {
        self.input.held.insert(k);
        if !repeat {
            self.input.pressed.push(k);
        }
    }

    fn key_up_event(&mut self, k: KeyCode, _m: KeyMods) {
        self.input.held.remove(&k);
    }
}

fn main() {
    let conf = conf::Conf {
        window_title: "Driftlight".to_owned(),
        window_width: 1280,
        window_height: 720,
        // DECISION native-resolution [deliberate]: The game renders at the display's full physical resolution, high-DPI included.
        //   why: the look is high-definition; nothing is meant to be pixelly.
        //   alt: render the 3D scene at a fraction of the resolution on slow machines and upscale smoothly.
        high_dpi: true,
        window_resizable: true,
        platform: conf::Platform { webgl_version: conf::WebGLVersion::WebGL2, ..Default::default() },
        ..Default::default()
    };
    miniquad::start(conf, || Box::new(App::new()));
}
