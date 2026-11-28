//! Messages: everything the player can *ask for*, as data.

use crate::sim::data::*;
use crate::sim::world::*;
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    Dock,
    Undock,
    Jump,
    ToggleMap,
    ToggleHelp,
    ToggleShields,
    Fit(u8, WeaponKind),
    Strip(u8),
    FitModule(ModuleKind),
    StripModule(u8),
    ToggleCruise,
    ToggleAutopilot,
    ToggleMouseSteer,
    CycleTarget,
    TargetAhead,
    SetTarget(Target),
    Tab(Tab),
    Buy(Commodity, u32),
    Sell(Commodity, u32),
    BuyShip(DesignKey),
    Accept(u8),
    Abandon(Id),
    Hire(Rc<str>),
    Dismiss(Rc<str>),
    Build(FacilityKind),
    PlotRoute(SysId),
    PixelScale,
    Zoom(f32),
    Showroom(i32),
    CloseShowroom,
    /// [F]: crack a cache in reach, else dock.
    Interact,
    /// TACS: bring it up, or fire the queue.
    Tacs,
    TacsQueue(Subsystem),
    TacsCancel,
    Order(Orders),
    Craft(u8, Tune),
    Equip(u8, u8),
    ScrapItem(u8),
    Unmount(u8),
    RepairFacility(Id),
    Fortify(Id),
    HireWing(Rc<str>),
    DismissWing(Rc<str>),
    /// Command mode: target it and let the autopilot fly there.
    Approach(Target),
    /// Target it and let the autopilot fight it (or mine it).
    Engage(Target),
    /// Command mode: hold this world heading.
    FlyToward(glam::Vec3),
    /// All stop: autopilot off, heading cleared.
    Stop,
    /// Drag the command-mode camera (pixels).
    CamOrbit(glam::Vec2),
    MapScope(MapScope),
    MapSelect(Option<MapSel>),
    /// Open the system map on this system.
    MapShow(SysId),
    /// Centre the map camera on the selection.
    MapFocus,
    /// Centre the map camera on your ship / system.
    MapHome,
    /// Map camera: rotate (pixels), pan (pixels), zoom (wheel notches).
    MapOrbit(glam::Vec2),
    MapPan(glam::Vec2),
    MapZoom(f32),
    UiScale(i8),
}
