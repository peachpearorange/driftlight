//! Raw input → messages and flight controls. Pure functions of an input
//! snapshot; the platform layer only records what happened.

use super::msg::Msg;
use crate::sim::world::*;
use glam::{Vec2, Vec3};
use miniquad::KeyCode;
use std::collections::HashSet;

crate::tweaks! {
    pub struct Tweaks {
        /// How far the aim pip may stray from the screen centre, in screen heights; mouse steering reaches full turn rate at its edge.
        aim_cap: f32 = 0.11,
        /// The guns aim at the target when the ray under the pip passes within this cosine of it.
        aim_snap: f32 = 0.97,
        /// Otherwise they aim this far out along the ray, m.
        aim_range: f32 = 900.0,
        /// Shape of the mouse steering curve inside the aim circle: the curve that would reach full rate this far out, in screen heights, cut off and rescaled at the circle's edge.
        steer_full: f32 = 0.45,
        /// Linear share of the steering curve (the rest is cubic: fine control near the centre).
        steer_linear: f32 = 0.25,
        /// Taking direct control: how hard the ship turns toward the camera's aim (turn rate per radian off).
        catchup_gain: f32 = 3.0,
        /// The slowest the throttle setting moves while holding W or S, share of thrust per second.
        throttle_cut: f32 = 1.0,
        /// A throttle setting under this share of thrust snaps to zero once you let go.
        throttle_snap: f32 = 0.02,
        /// Chase camera zoom per wheel notch (share of the distance).
        zoom_step: f32 = 0.12,
        /// Keyboard pan and lift speed on the map, pixels of drag per frame.
        map_key_pan: f32 = 9.0,
    }
}

#[derive(Clone, Debug, Default)]
pub struct Input {
    pub held: HashSet<KeyCode>,
    pub pressed: Vec<KeyCode>,
    pub mouse: Vec2,
    /// Left, right, middle.
    pub buttons: [bool; 3],
    pub wheel: f32,
    pub screen: Vec2,
    /// Set when the pointer is over a UI widget, so clicks don't shoot.
    pub over_ui: bool,
    /// Pointer travel since last frame, in pixels.
    pub motion: Vec2,
    /// A left click (press and release without a drag) that no widget took.
    pub click: Option<Vec2>,
    /// A button is held and the pointer has moved far enough to be a drag.
    pub dragging: bool,
    /// The right button is held, and went down on space (not on the UI):
    /// direct control.
    pub direct: bool,
}

impl Input {
    pub fn down(&self, k: KeyCode) -> bool {
        self.held.contains(&k)
    }
    fn axis(&self, neg: KeyCode, pos: KeyCode) -> f32 {
        (self.down(pos) as i32 - self.down(neg) as i32) as f32
    }
}

// DECISION key-bindings [deliberate]: W/S throttle up and brake (ships thrust only forward along the keel), A/D and the arrows turn, Q/E roll, Space runs the mining beam, 1-9 press hotbar slots in flight (station tabs when docked), Tab/T target, G autopilot, F dock or interact, J jump, M map, Z shields, X vent, B scan, V TACS. No cruise or boost keys: boosting is the afterburner module and long trips are warps.
//   why: with no strafing or lift, A/D and Space are freed for turning and mining; the number row is EVE's module rack.
pub fn key_msg(mode: Mode, k: KeyCode) -> Option<Msg> {
    use KeyCode::*;
    let flying = matches!(mode, Mode::Flight);
    Some(match k {
        F if flying => Msg::Interact,
        Y if flying => Msg::Order(Orders::Engage),
        U if flying => Msg::Order(Orders::FormUp),
        J if flying => Msg::Jump,
        M if matches!(mode, Mode::Flight | Mode::Map) => Msg::ToggleMap,
        Tab if flying => Msg::CycleTarget,
        T if flying => Msg::TargetAhead,
        G => Msg::ToggleAutopilot,
        H | F1 => Msg::ToggleHelp,
        V if flying => Msg::Tacs,
        K => Msg::Showroom(0),
        Escape if matches!(mode, Mode::Map) => Msg::ToggleMap,
        Escape | Enter if matches!(mode, Mode::Docked { .. }) => Msg::Undock,
        Key1 if flying => Msg::Activate(0),
        Key2 if flying => Msg::Activate(1),
        Key3 if flying => Msg::Activate(2),
        Key4 if flying => Msg::Activate(3),
        Key5 if flying => Msg::Activate(4),
        Key6 if flying => Msg::Activate(5),
        Key7 if flying => Msg::Activate(6),
        Key8 if flying => Msg::Activate(7),
        Key9 if flying => Msg::Activate(8),
        Key1 if !flying => Msg::Tab(crate::sim::world::Tab::Market),
        Key2 if !flying => Msg::Tab(crate::sim::world::Tab::Shipyard),
        Key3 if !flying => Msg::Tab(crate::sim::world::Tab::Missions),
        Key4 if !flying => Msg::Tab(crate::sim::world::Tab::Crew),
        Key5 if !flying => Msg::Tab(crate::sim::world::Tab::Industry),
        Key6 if !flying => Msg::Tab(crate::sim::world::Tab::Outfit),
        Key7 if !flying => Msg::Tab(crate::sim::world::Tab::Workshop),
        _ => return None,
    })
}

fn showroom_msg(k: KeyCode) -> Option<Msg> {
    match k {
        KeyCode::K | KeyCode::Escape => Some(Msg::CloseShowroom),
        KeyCode::RightBracket | KeyCode::Period | KeyCode::Right => Some(Msg::Showroom(1)),
        KeyCode::LeftBracket | KeyCode::Comma | KeyCode::Left => Some(Msg::Showroom(-1)),
        _ => None,
    }
}

fn ui_scale_msg(k: KeyCode) -> Option<Msg> {
    match k {
        KeyCode::Minus | KeyCode::KpSubtract => Some(Msg::UiScale(-1)),
        KeyCode::Equal | KeyCode::KpAdd => Some(Msg::UiScale(1)),
        _ => None,
    }
}

/// The 3D map: drag to orbit (left) or pan (right / middle), wheel zooms,
/// keys pan and turn.
fn map_messages(w: &World, input: &Input) -> Vec<Msg> {
    use KeyCode::*;
    let mut out: Vec<Msg> = input
        .pressed
        .iter()
        .filter_map(|&k| match k {
            M | Escape => Some(Msg::ToggleMap),
            Tab => Some(Msg::MapScope(if w.view.map.scope == MapScope::System { MapScope::Galaxy } else { MapScope::System })),
            F => Some(Msg::MapFocus),
            C | Home => Some(Msg::MapHome),
            H | F1 => Some(Msg::ToggleHelp),
            k => ui_scale_msg(k),
        })
        .collect();
    if input.wheel != 0.0 {
        out.push(Msg::MapZoom(input.wheel.signum()));
    }
    let shift = input.down(LeftShift) || input.down(RightShift);
    if input.dragging && input.motion != Vec2::ZERO {
        if (shift && (input.buttons[0] || input.buttons[1])) || input.buttons[2] {
            out.push(Msg::MapLift(-input.motion.y));
        } else if input.buttons[0] {
            out.push(Msg::MapOrbit(input.motion));
        } else if input.buttons[1] {
            out.push(Msg::MapPan(input.motion));
        }
    }
    let key_pan = crate::tweak::tweaks().input.map_key_pan;
    let lift = input.axis(X, Space);
    if lift != 0.0 {
        out.push(Msg::MapLift(lift * key_pan));
    }
    // Keyboard flying round the map.
    let pan = Vec2::new(input.axis(A, D) + input.axis(Left, Right), input.axis(W, S) + input.axis(Up, Down));
    if pan != Vec2::ZERO {
        out.push(Msg::MapPan(-pan * key_pan));
    }
    if input.click.is_some() {
        out.push(Msg::MapSelect(None));
    }
    out
}

/// While a radial menu is open it has the pointer: hovering unfolds rings,
/// Esc or the right button closes it. Keys still work.
fn radial_messages(w: &World, input: &Input) -> Vec<Msg> {
    let sc = super::widgets::Screen { mouse: input.mouse, ..super::widgets::Screen::scaled(input.screen.x, input.screen.y, w.view.ui_scale) };
    let close = input.pressed.contains(&KeyCode::Escape) || input.buttons[1] || !matches!(w.view.mode, Mode::Flight | Mode::Map);
    let keys = input.pressed.iter().filter(|&&k| k != KeyCode::Escape && k != KeyCode::Tab).filter_map(|&k| key_msg(w.view.mode, k).or_else(|| ui_scale_msg(k)));
    if close {
        return std::iter::once(Msg::RadialClose).chain(keys).collect();
    }
    super::radial::hover(w, &sc, input.mouse).into_iter().chain(keys).collect()
}

/// F2 opens the tweak panel anywhere, and the wheel scrolls it while the
/// pointer is over it; everything else goes on to the screen underneath.
pub fn messages(w: &World, input: &Input) -> Vec<Msg> {
    let sc = super::widgets::Screen::scaled(input.screen.x, input.screen.y, w.view.ui_scale);
    let toggle = input.pressed.contains(&KeyCode::F2).then_some(Msg::ToggleTweaks);
    let scroll = (input.wheel != 0.0 && super::tweaks::over(w.view.tweaks.as_ref(), &sc, input.mouse)).then(|| Msg::TweakScroll(-input.wheel.signum() as i32 * 3));
    let rest = match scroll {
        Some(_) => screen_messages(w, &Input { wheel: 0.0, ..input.clone() }),
        None => screen_messages(w, input),
    };
    toggle.into_iter().chain(scroll).chain(rest).collect()
}

fn screen_messages(w: &World, input: &Input) -> Vec<Msg> {
    if w.view.radial.is_some() {
        return radial_messages(w, input);
    }
    if w.view.mode == Mode::Map && w.view.showroom.is_none() {
        return map_messages(w, input);
    }
    let zoom_step = crate::tweak::tweaks().input.zoom_step;
    if w.view.showroom.is_some() {
        let zoom = (input.wheel != 0.0).then(|| Msg::Zoom(-input.wheel.signum() * zoom_step));
        return input.pressed.iter().filter_map(|&k| showroom_msg(k)).chain(zoom).collect();
    }
    // While TACS is up the number keys queue shots.
    if w.view.tacs.is_some() {
        let tacs = input.pressed.iter().filter_map(|&k| match k {
            KeyCode::Key1 => Some(Msg::TacsQueue(Subsystem::Engines)),
            KeyCode::Key2 => Some(Msg::TacsQueue(Subsystem::Weapons)),
            KeyCode::Key3 => Some(Msg::TacsQueue(Subsystem::Shields)),
            KeyCode::Key4 => Some(Msg::TacsQueue(Subsystem::Reactor)),
            KeyCode::V | KeyCode::Space | KeyCode::Enter => Some(Msg::Tacs),
            KeyCode::Escape => Some(Msg::TacsCancel),
            _ => None,
        });
        return tacs.collect();
    }
    let keys = input.pressed.iter().filter_map(|&k| key_msg(w.view.mode, k).or_else(|| ui_scale_msg(k)));
    let zoom = (input.wheel != 0.0).then(|| Msg::Zoom(-input.wheel.signum() * zoom_step));
    let mut out: Vec<Msg> = keys.chain(zoom).collect();
    // DECISION direct-control [deliberate]: The cursor is free and clicks give orders (command mode) until you hold the right button down on space: while it's held you fly the ship directly, the cursor steering like a virtual stick and aiming the guns, LMB firing. Let go and it's back to clicking. In command mode a click on a marker flies there, a click on space holds that heading, a left drag looks round a camera fixed to the ship, and Esc stops.
    //   why: the player asked for direct control only while the right button is held, instead of a toggle; the cursor stays the OS's own, so it never lags.
    //   alt: a toggle between pilot and command modes, with pointer lock in pilot mode (the previous scheme).
    let flying = w.view.mode == Mode::Flight && w.view.showroom.is_none();
    let direct = flying && input.direct;
    if direct != w.view.mouse_steer {
        out.push(Msg::Direct(direct));
    }
    if flying && !direct && input.screen.y > 0.0 {
        if let Some(p) = input.click {
            let cam = super::camera::camera(w, input.screen.x / input.screen.y);
            out.push(Msg::FlyToward(cam.ray(p, input.screen)));
        }
        if input.dragging && (input.buttons[0] || input.buttons[2]) && input.motion != Vec2::ZERO {
            out.push(Msg::CamOrbit(input.motion));
        }
        if input.pressed.contains(&KeyCode::Escape) && (w.view.autopilot || w.player_ship().is_some_and(|s| s.body.vel.length() > 1.0)) {
            out.push(Msg::Stop);
        }
    }
    out
}

// DECISION aim-cap [deliberate]: Under direct control the green aim pip follows the cursor exactly out to 11% of the screen height from the centre (about the guns' swivel) and stops there; the guns aim through the pip, and steering is at full rate there, so the cursor beyond it changes nothing. (tweak: input.aim_cap)
//   why: the pip used to show the gimbal's true aim, which kept creeping outward past its limit as the chase camera lagged a hard turn; the player wanted a plain cap.
/// The cursor held within `input.aim_cap` of the screen centre.
pub fn aim_point(mouse: Vec2, screen: Vec2) -> Vec2 {
    let c = screen * 0.5;
    c + (mouse - c).clamp_length_max(screen.y * crate::tweak::tweaks().input.aim_cap)
}

// DECISION cursor-aim [deliberate]: Under direct control the guns aim along the ray under the aim pip (the capped cursor), out to the target's range if the ray passes within about 14 degrees of it, else 900 m (tweaks: input.aim_snap, input.aim_range); mounts swivel up to the gimbal (tweak: world.gimbal) toward that.
//   why: what's under the cursor is what gets hit, so the aim never waits on the ship (or the camera) to finish turning.
/// Where the pointer aims the guns under direct control: along the ray under the
/// cursor, out to the target if the ray passes near it, else a set range.
fn cursor_aim(w: &World, me: &Ship, input: &Input) -> Vec3 {
    let tw = crate::tweak::tweaks();
    let cam = super::camera::camera(w, input.screen.x / input.screen.y);
    let ray = cam.ray(aim_point(input.mouse, input.screen), input.screen);
    let range = w
        .view
        .target
        .and_then(|t| w.target_pos(t))
        .filter(|p| (*p - cam.eye).normalize_or_zero().dot(ray) > tw.input.aim_snap)
        .map_or(tw.input.aim_range, |p| p.distance(cam.eye));
    (cam.eye + ray * range - me.body.pos).normalize_or_zero()
}

/// Translate held keys and the mouse into the player ship's controls.
pub fn pilot(w: World, input: &Input, dt: f32) -> World {
    use KeyCode::*;
    let scanning = w.view.mode == Mode::Flight && input.down(B);
    let w = if w.view.scanning != scanning { w.with_view(|v| View { scanning, ..v }) } else { w };
    if w.view.mode != Mode::Flight || w.view.showroom.is_some() {
        return w;
    }
    let Some(me) = w.player_ship().cloned() else { return w };
    let tw = crate::tweak::tweaks();
    let k = &tw.input;
    let thrust = Vec3::new(0.0, 0.0, input.axis(W, S));
    let mut turn = Vec3::new(input.axis(Down, Up), input.axis(Right, Left) + input.axis(D, A), input.axis(E, Q));
    let direct = w.view.mouse_steer;
    let aim = if direct && input.screen.y > 0.0 { cursor_aim(&w, &me, input) } else { Vec3::ZERO };
    // DECISION mouse-steering [deliberate]: Under direct control the mouse steers like a virtual stick: the aim pip's offset from screen centre sets the turn rate, reaching the ship's full rate at the pip's cap (11% of the screen height, input.aim_cap); pushing the cursor further out turns no harder. Inside, the curve keeps the shape of the old one (25% linear, 75% cubic, as if it reached full rate 45% of the screen height out), rescaled so the edge is full rate; no dead zone. (tweaks: input.steer_full, input.aim_cap, input.steer_linear)
    //   why: the player asked for no steering deadzone; the cubic part still gives fine aim near the centre while keeping full rate at the edge.
    //   why: the cursor used to steer harder out past where the pip stopped (full rate at 45% of the screen height); the player wanted the turn to top out where the pip does, at the rate the old curve gave there, and then for that rate to be every ship's full turn rate (see hull-turn-rates).
    if direct && input.screen.y > 0.0 {
        let off = (aim_point(input.mouse, input.screen) - input.screen * 0.5) / (input.screen.y * k.steer_full);
        let expo = |a: f32| k.steer_linear * a + (1.0 - k.steer_linear) * a * a * a;
        // Scaled so the circle's edge is full rate.
        let edge = expo((k.aim_cap / k.steer_full).min(1.0)).max(1e-6);
        let curve = |x: f32| (expo(x.abs().min(1.0)) / edge).min(1.0) * x.signum();
        turn.y -= curve(off.x);
        turn.x -= curve(off.y);
    }
    // DECISION direct-catchup [deliberate]: Taking direct control (holding the right button) doesn't swing the camera round behind the ship: the camera holds where it's looking and the ship turns to face that way first, rolling to the camera's up as it goes (keys still work), then the camera follows the ship as usual.
    //   why: the player wanted the ship to catch up to the camera, not the view to jump to the ship, and then for the ship to roll to the camera's up rather than the camera snapping to the ship's.
    let (turn, w) = if direct && w.view.catchup {
        let want = me.body.rot.inverse() * (w.view.cam.rot * Vec3::NEG_Z);
        // Right behind: just turn (right) until it comes round.
        let yaw = if want.z > 0.0 && want.x.abs() < 0.2 { -1.0 } else { (-want.x * k.catchup_gain).clamp(-1.0, 1.0) };
        let pitch = (want.y * k.catchup_gain).clamp(-1.0, 1.0);
        // Roll the ship's up onto the camera's, so nothing snaps at the end.
        let up = me.body.rot.inverse() * (w.view.cam.rot * Vec3::Y);
        let tilt = (-up.x).atan2(up.y);
        let roll = (tilt * k.catchup_gain).clamp(-1.0, 1.0);
        // Done once it's on the line, upright to the camera, and has stopped
        // turning (spin coasts).
        let done = want.z < -0.999 && tilt.abs() < 0.03 && me.body.spin.length() < 0.05;
        let w = if done { w.with_view(|v| View { catchup: false, ..v }) } else { w };
        (if done { turn } else { Vec3::new(pitch, yaw, roll) }, w)
    } else {
        (turn, w)
    };
    let manual = thrust != Vec3::ZERO || turn != Vec3::ZERO;
    // DECISION warp-helm [deliberate]: Any helm input while aligning for warp cancels the warp; in warp the helm does nothing until the ship drops out.
    //   why: as in EVE, the align can be aborted but the warp itself can't.
    let warping = me.warp.is_some_and(|wp| matches!(wp.stage, WarpStage::Warp { .. }));
    let aligning = me.warp.is_some() && !warping;
    let w = if manual && aligning { w.with_ship(me.id, |s| Ship { warp: None, ..s }).note("Warp cancelled.", Vec3::new(0.7, 0.9, 1.0)) } else { w };
    // DECISION manual-overrides-autopilot [inferred]: Any thrust or steering (keys, or the mouse under direct control) cancels the autopilot (and a heading, orbit, engagement or all-stop).
    let w = if manual && (w.view.autopilot || w.view.halt) { w.with_view(|v| View { autopilot: false, heading: None, engage: false, keep: None, halt: false, dock_on_arrival: false, ..v }) } else { w };
    // DECISION mouse-buttons [deliberate]: Under direct control the left button fires the guns; the middle button or R fires missiles; Space runs the mining beam. Without direct control the left button gives orders and opens radial menus.
    let fire = direct && input.buttons[0] && !input.over_ui;
    let mine = input.down(Space);
    let fire2 = (direct && input.buttons[2] && !input.over_ui) || input.down(R);
    let (shield, vent) = (true, input.down(X));
    if w.view.autopilot || w.view.halt {
        let pid = me.id;
        let w = if w.view.set_speed.is_some() { w.with_view(|v| View { set_speed: None, ..v }) } else { w };
        if w.view.halt {
            return w.with_ship(pid, |s| Ship { controls: Controls { fire, fire2, mine, shield, vent, aim, brake: true, thrust: Vec3::ZERO, turn, ..Controls::default() }, ..s });
        }
        return w.with_ship(pid, |s| Ship { controls: Controls { fire, fire2, mine, shield, vent, aim, ..s.controls }, ..s });
    }
    // DECISION hold-speed [deliberate]: The throttle is a setting, a share of the drive's thrust (a lit afterburner multiplies the thrust, not the setting); there's no speed limit, so the ship speeds up until space friction matches the push, and half throttle makes about 70% of top speed. Holding W raises the setting, and S lowers it, about as fast as the drive could gain speed in clear space but never slower than full in a second (tweak: input.throttle_cut); with S the ship coasts down; let go and the helm holds the setting, in either control mode, until W or S (or an all stop) changes it. Bumping into something or carving a turn doesn't change it, so the engines keep burning to get back up to speed.
    //   why: the player asked for no hard speed cap, top speed coming from thrust, mass and friction, and for the throttle to be a share of thrust; before that, why the ship crept to a halt after letting go of W, then for the thrusters not to die when the ship hit something, then for W to reach full throttle against an obstacle and for the throttle to stay where they put it with the afterburner lit.
    //   alt: the setting read off the speed when W or S is let go (the previous version: against an obstacle that read near zero, and with the afterburner lit anything over normal top speed read as full).
    let push = crate::sim::flight::push(&w, &me);
    let top = crate::sim::flight::top_speed(&w, &me).max(1.0);
    let set = w.view.set_speed.unwrap_or_else(|| crate::sim::flight::hold_throttle(push, me.body.vel.dot(me.body.forward())));
    // W and S move the throttle about as fast as the drive could gain speed
    // in clear space, but never slower than a crisp floor; with S the ship
    // itself still coasts via space friction.
    let gain = push / top;
    let cut = gain.max(k.throttle_cut);
    let set = if thrust.z < 0.0 {
        (set + dt * cut).min(1.0)
    } else if thrust.z > 0.0 {
        (set - dt * cut).max(0.0)
    } else {
        set
    };
    let set = if thrust.z == 0.0 && set < k.throttle_snap { 0.0 } else { set };
    let w = if w.view.set_speed != Some(set) { w.with_view(|v| View { set_speed: Some(set), ..v }) } else { w };
    let hold = if thrust.z == 0.0 { -set } else { thrust.z };
    let controls = Controls {
        thrust: Vec3::new(0.0, 0.0, hold),
        brake: false,
        turn,
        fire,
        fire2,
        mine,
        shield,
        vent,
        boost: false,
        coast: true,
        aim,
    };
    let pid = me.id;
    w.with_ship(pid, |s| Ship { controls, ..s })
}
