# Driftlight

A sandbox space sim in Rust, in the spirit of open-ended "fly anywhere, be anyone"
games. You can fly between star systems, trade, mine asteroids, run contracts for
factions, hunt pirates, hire crew, buy bigger ships and build your own production
facilities. You can also just look at things: stars, ringed gas giants, lumen rays
flapping through nebula light.

It runs in the browser (wasm + WebGL2) and natively, and all of it is single-threaded.

```
./build_web.sh && python3 -m http.server -d web 8080   # then open http://localhost:8080
cargo run --release                                     # native window
cargo test --release                                    # 27 tests, incl. 10 min of headless universe
```

## Controls

| | |
|---|---|
| Mouse | steer (V toggles mouse steering; arrow keys also pitch/yaw) |
| W / S, A / D | thrust / reverse, strafe |
| Space / Ctrl, Q / E | lift, roll |
| Shift / C | boost / toggle cruise drive (cuts out near hostiles) |
| LMB / RMB | fire guns / mining beam |
| R or MMB | fire guided missiles (uses Munitions from your hold) |
| Z / X | toggle shields / vent flux (fast, but defenceless) |
| Tab / T | cycle targets / target what's under the crosshair (or click the contacts list) |
| G | autopilot to target or along a plotted route |
| F / J | dock / jump (near a station / inside a gate) |
| M | galaxy map: click a system to plot a route |
| 1–6, Esc | station tabs (6 = outfitting), undock |
| K | showroom: browse every model in the game |
| P, wheel, H | pixel size, camera zoom, help |

## How it's built

### The world is a value

`sim::World` is one immutable value. Its collections are persistent (`im::OrdMap`,
`im::Vector`), so passing a world by value and returning a new one shares all
untouched structure. A frame is a left fold:

```rust
pub const SYSTEMS: &[(&str, System)] = &[
    ("autopilot", autopilot), ("ai", ai::think), ("flight", flight::fly),
    ("guns", combat::fire), ("bolts", combat::projectiles), ("mining", combat::mining),
    ("economy", economy::economy), ("industry", industry::run), ("population", spawn::populate),
    ("fauna", life::creatures), ("effects", life::effects), ("contracts", missions::tick),
    ("wages", crew::wages), ("respawn", respawn), ("camera", camera), ("clock", clock),
];

pub fn step(w: World, dt: f32) -> World {
    SYSTEMS.iter().fold(w, |w, (_, sys)| sys(w, dt))
}
```

Systems that make decisions follow **decide → events → apply**. A pure function reads
`&World` and returns `Vec<Event>`, and `events::apply` folds them back in. NPC brains
(`Brain::Trader(TradeStage::Buy { .. })`, …) are plain data stored in the ship, so an
NPC's whole mental state can be inspected and tested.

Randomness is a pure, splittable `Rng` (`next_u64(self) -> (u64, Rng)`). Dense
generation code uses `rng.run(|g| ...)`, an ST-monad-style escape hatch where mutation
stays inside a closure and the advanced generator comes back out. Job boards and bar
patrons are pure functions of `(station, day)`, so nothing is stored until you act.

The UI is Elm-shaped: `view(&World) -> Vec<Widget>`, `update(World, Msg) -> World`,
and `input` turns raw key and mouse snapshots into `Msg`s. The only mutable variable in
the program is the `Option<World>` in `main.rs`, which is replaced once per frame.

Because the core is pure, the tests drive whole player journeys without a window: dock,
jump, autopilot across several systems, mine, kill a pirate for a bounty, buy a ship,
hire crew, build a facility, die and respawn. One test runs ten minutes of the full
universe and checks that the markets moved and that ships traded and jumped.

### Combat: flux, shields and fittings

Combat borrows Starsector's flux model. Raising shields (Z) turns incoming damage into
*flux* instead of hull loss, and firing guns adds flux too. The hull sheds flux every
second, more slowly while shields are up and three times faster while venting (X), but a
venting ship has no shields. At the flux cap you overload: shields drop and weapons go
cold for four seconds. The NPC AI follows the same rules. It raises shields in a knife
fight, holds fire near the cap, and backs off to vent.

Weapons are data (`WeaponKind::stats`), and each damage type trades shield damage against
hull damage. Kinetic autocannons and railguns strip shields, explosive missiles gut hulls,
and energy pulse lasers sit in between. Every hull has a number of mounts. You fit them
at the outfitting tab of shipyards, foundries, hubs and pirate dens, and resale is half
price. Missiles home on your target and burn one unit of Munitions per four shots.
Destroyed ships spill cargo pods (salvage), which your tractor scoops when you fly close.

### Models are convex hulls

Each model is a list of parts. A part is a point cloud (`geom::Shape`) whose surface is
its convex hull (`geom::hull`, an incremental 3D hull), plus one material and the bone
it rides on. Shapes compose as values:

```rust
Model::new()
    .with(part(Shape::cylinder(8, 1.1, 6.0).taper(0.35), Paint(f)))
    .with(part(Shape::sphere(24, 0.9).scale(vec3(0.75, 0.55, 1.5)).at_xyz(0.0, 0.55, -1.4), Glass))
    .symmetric([part(Shape::wedge(3.0, 0.25, 2.4, 0.08).shear(vec2(-0.25, 0.0)).at_xyz(2.1, -0.2, 1.6), Accent(f))])
    .glow(glow(Engine, vec3(0.0, 0.0, 4.9), HOT, 2.2))
```

Hulls can be **rounded**. A rounded part is the Minkowski sum of an inset hull with a
small sphere, so it keeps its flat faces while every edge and corner becomes a bevel. It
is still exactly one convex hull. Each surface point is `core + r·d` for a known sphere
direction `d`, and `d` is the exact bevel normal, so shading is smooth without guesswork
(`geom/round.rs`). Domes and planets can instead use radial normals.

Planets are a single hull of 1,400 points, coloured per face by a spatial field
(continents, ice caps, wet oceans that catch the sun, gas bands). Station rings and gate
cores ride animated bones.

### Ships are generated

As in Limit Theory, no ship is hand-modelled. `content/shipgen.rs` makes each design
from `(class, faction, variant)`:

- The class gives the role and size. Haulers grow cargo racks, miners grow drills and ore
  hoppers, gunships and capitals grow turret batteries, bridge towers and sponsons.
- The faction gives a design language (`Style`): cross-section sides, rounding,
  proportions, and whether it tends toward wings, nacelles, fins, spikes, exposed
  scaffolding or asymmetry. Combine ships are sleek and pod-engined. Prospector ships are
  scaffolded slabs. Navy ships are tall angular wedges. Drift ships are spiked, with
  forward-swept blades.
- The variant seeds everything else.

A design is a fold of *features*, each `fn(&Ctx, Model) -> Model`: hull lofts between
spine sections, bridge, wings, nacelles, engines, fins, struts, greebles, equipment and
lights. Each feature draws from its own forked RNG, so tweaking one feature never
reshuffles the others.

Liveries are generated too. Each faction's paint is a `Livery` (panel grid, rivets, chip
and grime levels, gloss, and a motif: stripes, chevrons, camo or tiger slashes), rolled
from a seed within the faction's temperament.

### Materials are functions

A material is `point -> Texel { albedo, rough, metal, emit, ao, height }`. It is
authored on a 32×32 design grid and baked at 128×128, with a full mip chain per tile,
into two atlases. One expression drives every PBR channel, so features stay
coherent: a paint chip is also shinier and metallic underneath. The library
(`gfx/materials.rs`) has about 30 materials, including riveted plating, chipped faction
liveries, chrome, crinkled gold foil, patinated copper, framed glass, lit windows,
carbon weave, rust, solar cells, hazard stripes, basalt, ore veins, cracked ice,
emissive crystal, granulated starfire, bioluminescent skin, chitin and veined membrane.

The shader is Cook-Torrance (GGX, Smith-Schlick, Schlick Fresnel), with ambient taken
from the system's nebula gradient. Each mip level is stored with a one-texel wrapped
border, so hardware bilinear filtering tiles seamlessly. The shader blends two levels
(trilinear), choosing the level per vertex from the texel footprint on screen. Bump
mapping comes from the `height` channel. P switches to a chunky low-resolution
pixel-art render.

The HUD uses gradient-shaded text and panels, plus a set of multi-colour 9×9 pixel icons
for commodities, weapons, shields, flux, factions, missions and places.

### Animation

Rigid skinning suits convex parts, so each hull belongs to exactly one bone. A pose is a
per-bone rotation and offset. Animations are pure `phase -> Pose` functions: the lumen
ray flaps with a phase lag from inner to outer wing, and the void eel swims with a
travelling S-wave down 11 vertebrae. `gfx::anim::skin` is one fold over a parent-first
bone list.

### Built for wasm

Everything is single-threaded with a fixed-step loop. Rendering is camera-relative, so
coordinates far from the origin keep their precision near the viewer. The depth buffer
is 32-bit float, and `web/gl.js` is miniquad's loader with two small patches: WebGL2
needs `DEPTH_COMPONENT32F`, and `uniformMatrix4fv` must honour `count` so bone palettes
upload.

## Layout

```
src/fp.rs, rng.rs        functional helpers, pure RNG
src/geom/                convex hull, shape DSL, 3D noise
src/gfx/                 texel DSL, materials, atlas, models, mesh baking, skinning
src/content/             procedural ships, stations, gates, asteroids, planets, stars, creatures
src/sim/                 world, generation, AI, flight, combat, economy, missions, crew, industry
src/ui/                  Elm-style view / update / input, camera math
src/render/              miniquad renderer, GLSL, hand-drawn 5×7 pixel font, pixel icons
src/main.rs              the one stateful shell
```
