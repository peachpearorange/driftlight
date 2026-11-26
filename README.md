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
cargo test --release                                    # 23 tests, incl. 10 min of headless universe
```

## Controls

| | |
|---|---|
| Mouse | steer (V toggles mouse steering; arrow keys also pitch/yaw) |
| W / S, A / D | thrust / reverse, strafe |
| Space / Ctrl, Q / E | lift, roll |
| Shift / C | boost / toggle cruise drive (cuts out near hostiles) |
| LMB / RMB | fire / mining beam |
| Tab / T | cycle targets / target what's under the crosshair (or click the contacts list) |
| G | autopilot to target or along a plotted route |
| F / J | dock / jump (near a station / inside a gate) |
| M | galaxy map: click a system to plot a route |
| 1–5, Esc | station tabs, undock |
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

Planets are a single hull of 1,400 points, coloured per face by a spatial field
(continents, ice caps, wet oceans that catch the sun, gas bands). Station rings and gate
cores ride animated bones.

### Materials are functions

A material is `pixel -> Texel { albedo, rough, metal, emit, ao }`, evaluated once into
32×32 tiles of two atlases. One expression drives every PBR channel, so features stay
coherent: a paint chip is also shinier and metallic underneath. The library
(`gfx/materials.rs`) has about 30 materials, including riveted plating, chipped faction
liveries, chrome, crinkled gold foil, patinated copper, framed glass, lit windows,
carbon weave, rust, solar cells, hazard stripes, basalt, ore veins, cracked ice,
emissive crystal, granulated starfire, bioluminescent skin, chitin and veined membrane.

The shader is Cook-Torrance (GGX, Smith-Schlick, Schlick Fresnel), with ambient taken
from the system's nebula gradient. It does pixel-exact texel lookups inside each tile.
The scene renders to a low-resolution target and is upscaled with nearest filtering,
and P changes the pixel size.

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
src/content/             ships, stations, gates, asteroids, planets, stars, creatures
src/sim/                 world, generation, AI, flight, combat, economy, missions, crew, industry
src/ui/                  Elm-style view / update / input, camera math
src/render/              miniquad renderer, GLSL, hand-drawn 5×7 pixel font
src/main.rs              the one stateful shell
```
