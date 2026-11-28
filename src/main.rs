//! The platform shell — the only stateful code in the game.
//!
//! It owns exactly one `World` value and replaces it each frame with
//! `ui::frame(world, input, msgs, steps, dt)`. Everything else is pure.

use driftlight::render::Renderer;
use driftlight::sim::{gen, World};
use driftlight::ui::{self, camera::camera, input::Input, view::view, widgets};
use glam::Vec2;
use miniquad::*;

// DECISION fixed-60hz-step [deliberate]: The sim runs at a fixed 60 steps a second, at most 6 per frame, and drops time beyond a quarter second.
//   why: deterministic physics; a slow machine runs the game in slow motion instead of spiralling.
const DT: f32 = 1.0 / 60.0;

struct App {
    world: Option<World>,
    renderer: Renderer,
    input: Input,
    clicks: Vec<Vec2>,
    widgets: Vec<widgets::Widget>,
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
        if cfg!(target_arch = "wasm32") {
            window::show_mouse(false);
        }
        App { world: Some(world), renderer: Renderer::new(), input: Input::default(), clicks: vec![], widgets: vec![], last: date::now(), acc: 0.0 }
    }

    fn screen(&self) -> widgets::Screen {
        let (w, h) = window::screen_size();
        widgets::Screen::new(w.max(1.0), h.max(1.0))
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
        let world = self.world.take().expect("world");
        let mut msgs = ui::input::messages(&world, &self.input);
        msgs.extend(self.clicks.drain(..).filter_map(|p| widgets::hit(&self.widgets, p).cloned()));
        self.world = Some(ui::frame(world, &self.input, msgs, steps.min(6), DT));
        self.input.pressed.clear();
        self.input.wheel = 0.0;
    }

    fn draw(&mut self) {
        let sc = self.screen();
        let w = self.world.as_ref().expect("world");
        let cam = camera(w, sc.w / sc.h);
        self.widgets = view(w, &sc, &cam);
        if cfg!(target_arch = "wasm32") {
            self.widgets.extend(cursor(self.input.mouse, sc.s));
        }
        self.renderer.draw(w, &self.widgets, &sc, self.input.mouse);
    }

    fn mouse_motion_event(&mut self, x: f32, y: f32) {
        self.input.mouse = Vec2::new(x, y);
    }

    fn mouse_wheel_event(&mut self, _x: f32, y: f32) {
        self.input.wheel += y;
    }

    fn mouse_button_down_event(&mut self, b: MouseButton, x: f32, y: f32) {
        self.input.mouse = Vec2::new(x, y);
        match b {
            MouseButton::Left => {
                self.clicks.push(self.input.mouse);
                self.input.buttons[0] = !widgets::over_any(&self.widgets, self.input.mouse);
            }
            MouseButton::Right => self.input.buttons[1] = true,
            MouseButton::Middle => self.input.buttons[2] = true,
            _ => {}
        }
    }

    fn mouse_button_up_event(&mut self, b: MouseButton, _x: f32, _y: f32) {
        match b {
            MouseButton::Left => self.input.buttons[0] = false,
            MouseButton::Right => self.input.buttons[1] = false,
            MouseButton::Middle => self.input.buttons[2] = false,
            _ => {}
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

// DECISION drawn-cursor [deliberate]: On the web the game hides the OS cursor and draws its own arrow, because a click takes pointer lock (and fullscreen), and under lock the browser hides the cursor and stops reporting its position. `web/gl.js` moves a virtual cursor by the raw mouse motion instead.
//   why: mouse look and steering never hit the screen edge, and the cursor looks the same locked or not.
/// A small arrow with its tip at `p`, outlined for contrast.
fn cursor(p: Vec2, s: f32) -> Vec<widgets::Widget> {
    let pts = [p, p + Vec2::new(0.0, 11.0) * s, p + Vec2::new(3.0, 8.0) * s, p + Vec2::new(8.0, 8.0) * s];
    let edges = [(0, 1), (1, 2), (2, 3), (3, 0)];
    let pass = |c: glam::Vec4, wd: f32| edges.map(|(a, b)| widgets::line(pts[a], pts[b], c, wd));
    pass(glam::Vec4::new(0.0, 0.0, 0.0, 0.85), 3.0 * s).into_iter().chain(pass(widgets::TEXT, s)).collect()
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
