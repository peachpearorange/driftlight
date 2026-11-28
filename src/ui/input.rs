//! Raw input → messages and flight controls. Pure functions of an input
//! snapshot; the platform layer only records what happened.

use super::msg::Msg;
use crate::sim::combat::hostile;
use crate::sim::world::*;
use glam::{Vec2, Vec3};
use miniquad::KeyCode;
use std::collections::HashSet;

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
}

impl Input {
    pub fn down(&self, k: KeyCode) -> bool {
        self.held.contains(&k)
    }
    fn axis(&self, neg: KeyCode, pos: KeyCode) -> f32 {
        (self.down(pos) as i32 - self.down(neg) as i32) as f32
    }
}

// DECISION key-bindings [inferred]: Controls follow common space-sim habits: WASD to thrust and strafe, Space and Ctrl to lift, Q/E to roll, Shift to boost, C for cruise, Tab/T to target, G for autopilot, F to dock or interact, J to jump, M for the map, Z for shields, X to vent, B to scan, V for TACS, number keys for station tabs.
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
        C if flying => Msg::ToggleCruise,
        H | F1 => Msg::ToggleHelp,
        Z if flying => Msg::ToggleShields,
        V if flying => Msg::Tacs,
        N => Msg::ToggleMouseSteer,
        K => Msg::Showroom(0),
        Escape if matches!(mode, Mode::Map) => Msg::ToggleMap,
        Escape | Enter if matches!(mode, Mode::Docked { .. }) => Msg::Undock,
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

pub fn messages(w: &World, input: &Input) -> Vec<Msg> {
    if w.view.showroom.is_some() {
        let zoom = (input.wheel != 0.0).then(|| Msg::Zoom(-input.wheel.signum() * 0.12));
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
    let keys = input.pressed.iter().filter_map(|&k| key_msg(w.view.mode, k));
    let zoom = (input.wheel != 0.0).then(|| Msg::Zoom(-input.wheel.signum() * 0.12));
    keys.chain(zoom).collect()
}

/// Translate held keys and the mouse into the player ship's controls.
pub fn pilot(w: World, input: &Input) -> World {
    use KeyCode::*;
    let scanning = w.view.mode == Mode::Flight && input.down(B);
    let w = if w.view.scanning != scanning { w.with_view(|v| View { scanning, ..v }) } else { w };
    if w.view.mode != Mode::Flight || w.view.showroom.is_some() {
        return w;
    }
    let Some(me) = w.player_ship().cloned() else { return w };
    let thrust = Vec3::new(input.axis(A, D), input.axis(LeftControl, Space), input.axis(W, S));
    let mut turn = Vec3::new(input.axis(Down, Up), input.axis(Right, Left), input.axis(E, Q));
    // DECISION mouse-steering [deliberate]: By default the mouse steers like a virtual joystick: the offset from screen centre sets the turn rate. Full rate is reached 45% of the screen height from centre, past a dead zone of 5% of that, along an expo curve (25% linear, 75% cubic). N toggles it off for arrow-key steering.
    //   why: the earlier linear curve, saturating at 32% of the height, made small nudges hard turns; the cubic part gives fine aim near the centre while keeping full rate at the edge.
    if w.view.mouse_steer && !input.over_ui && input.screen.y > 0.0 {
        let off = (input.mouse - input.screen * 0.5) / (input.screen.y * 0.45);
        let curve = |x: f32| {
            let a = ((x.abs() - 0.05) / 0.95).clamp(0.0, 1.0);
            (0.25 * a + 0.75 * a * a * a) * x.signum()
        };
        turn.y -= curve(off.x);
        turn.x -= curve(off.y);
    }
    let manual = thrust != Vec3::ZERO || input.axis(Down, Up) != 0.0 || input.axis(Right, Left) != 0.0;
    let threat = w.ships.values().any(|o| o.system == me.system && o.body.pos.distance(me.body.pos) < 1_500.0 && hostile(&w, &me, o));
    // DECISION cruise-cutout [deliberate]: Cruise drops out automatically when a hostile comes within 1.5 km.
    //   why: you can't be ambushed at nine times speed with no way to react, and you can't skip fights by cruising through them.
    let w = if threat && w.view.cruise { w.with_view(|v| View { cruise: false, ..v }).note("Hostiles near: cruise disengaged.", Vec3::new(1.0, 0.5, 0.4)) } else { w };
    // DECISION manual-overrides-autopilot [inferred]: Any thrust or keyboard steering cancels the autopilot.
    let w = if manual && w.view.autopilot { w.with_view(|v| View { autopilot: false, ..v }) } else { w };
    let fire = input.buttons[0] && !input.over_ui;
    let mine = input.buttons[1] && !input.over_ui;
    // DECISION mouse-buttons [inferred]: Left mouse fires guns, right mouse runs the mining beam, middle mouse or R fires missiles; clicks over UI never shoot.
    let fire2 = (input.buttons[2] && !input.over_ui) || input.down(R);
    let (shield, vent) = (w.view.shields, input.down(X));
    if w.view.autopilot {
        let pid = me.id;
        return w.with_ship(pid, |s| Ship { controls: Controls { fire, fire2, mine, shield, vent, ..s.controls }, ..s });
    }
    let cruise = w.view.cruise;
    let controls = Controls {
        thrust: if cruise { Vec3::new(thrust.x, thrust.y, -1.0) } else { thrust },
        turn,
        fire,
        fire2,
        mine,
        shield,
        vent,
        boost: input.down(LeftShift) || input.down(RightShift),
        cruise,
    };
    let pid = me.id;
    w.with_ship(pid, |s| Ship { controls, ..s })
}
