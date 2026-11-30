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
    Fit(u8, WeaponKind),
    Strip(u8),
    FitModule(ModuleKind),
    StripModule(u8),
    ToggleAutopilot,
    /// Direct control: the right button is held on space (true) or let go.
    Direct(bool),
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
    /// Autopilot: circle the target at this range (metres off its surface).
    Orbit(Target, f32),
    /// Autopilot: hold this range off the target.
    KeepRange(Target, f32),
    /// Warp to within this range of the target's surface.
    WarpTo(Target, f32),
    /// Press hotbar slot `n` (0-based) with the current target.
    Activate(u8),
    /// Show this overview tab.
    OverviewTab(u8),
    /// Fly to a station and dock there.
    DockAt(Target),
    /// Swing the command camera round to look at it.
    LookAt(Target),
    /// Leave your body for another ship's pilot's.
    MindSwap(Id),
    /// Open the map on it.
    ShowOnMap(Target),
    /// Open a radial menu at this screen point.
    RadialOpen(glam::Vec2, Subject),
    /// Show this inner item's outer ring.
    RadialExpand(Option<u8>),
    RadialClose,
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
    /// Map camera: raise or lower the focus off the plane (pixels; up is up).
    MapLift(f32),
    MapZoom(f32),
    UiScale(i8),
    /// Open or close the tweak panel.
    ToggleTweaks,
    /// Fold or unfold a group of tweaks.
    TweakFold(Rc<str>),
    /// Scroll the tweak panel by this many lines.
    TweakScroll(i32),
    // The rest are carried out by the platform shell, which owns the tweak table.
    /// Set knob `i` to a value.
    TweakSet(u32, f32),
    /// Put knob `i` back to its default.
    TweakReset(u32),
    /// Done adjusting: rebuild what's stale and save.
    TweakCommit,
    /// A new galaxy from the same seed, with the current tweaks.
    Regenerate,
}
