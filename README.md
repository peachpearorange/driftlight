# Driftlight

A sandbox space sim in Rust, in the spirit of open-ended "fly anywhere, be anyone"
games. You can fly between star systems, trade, mine asteroids, run contracts for
factions, hunt pirates, hire crew, buy bigger ships and build your own production
facilities. You can also just look at things: stars, ringed gas giants, lumen rays
flapping through nebula light.

It runs in the browser (wasm + WebGL2) and natively, and all of it is single-threaded.

Nothing is hand-made. Factions, their ship designs, liveries and planets all grow from
seeds, and there's no end to any of them.

![Generated ship designs from sixteen generated factions](docs/shots/ships.png)
![Planets baked and lit per pixel](docs/shots/planets.png)

More in `docs/shots/`: stations, the shipyard and outfitting tabs, the galaxy map and
flight.

```
./build_web.sh && python3 -m http.server -d web 8080   # then open http://localhost:8080
cargo run --release                                     # native window
cargo test --release                                    # 33 tests, incl. 10 min of headless universe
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
and energy pulse lasers sit in between.

Fitting works the way EVE's does. Every hull has a **powergrid** (MW), **CPU** (tf),
internal **volume** (m³) and **high / mid / low slots**. Weapons go in the highs.
Utility modules go in the mids (shield booster, flux capacitor, afterburner, mining
laser) and the lows (armour plate, heat sink, cargo expander, gyrostabilizer, nanofiber
frame, power relay). Every fitting draws power and CPU, and its volume comes out of the
cargo hold. Repeated modules suffer stacking penalties (100%, 87%, 57%, 28%...). The
outfitting tab (6) shows the grid and CPU gauges and refuses fits that don't fit; resale
is half price. Each yard-fresh design comes with a stock fit chosen for its role and
trimmed to its grid. Missiles home on your target and burn one unit of Munitions per four shots.
Destroyed ships spill cargo pods (salvage), which your tractor scoops when you fly close.

### Models are convex hulls

Each model is a list of parts. A part is a point cloud (`geom::Shape`) whose surface is
its convex hull (`geom::hull`, an incremental 3D hull), plus one material and the bone
it rides on. Shapes compose as values:

```rust
Model::new()
    .with(part(Shape::cylinder(8, 1.1, 6.0).taper(0.35), Livery(k)))
    .with(part(Shape::sphere(24, 0.9).scale(vec3(0.75, 0.55, 1.5)).at_xyz(0.0, 0.55, -1.4), Glass))
    .symmetric([part(Shape::wedge(3.0, 0.25, 2.4, 0.08).shear(vec2(-0.25, 0.0)).at_xyz(2.1, -0.2, 1.6), Trim(k))])
    .glow(glow(Engine, vec3(0.0, 0.0, 4.9), HOT, 2.2))
    .liveried(paint, trim)
```

Hulls can be **rounded**. A rounded part is the Minkowski sum of an inset hull with a
small sphere, so it keeps its flat faces while every edge and corner becomes a bevel. It
is still exactly one convex hull. Each surface point is `core + r·d` for a known sphere
direction `d`, and `d` is the exact bevel normal, so shading is smooth without guesswork
(`geom/round.rs`). Domes can instead use radial normals, and moulded organic hulls use
normals averaged across their facets.

The primitive vocabulary covers cuboids, n-gon prisms and frustums, cones, Fibonacci
spheres, wedges, ring segments, lofts of any 2D outline (superellipses from round to
boxy), capsules, gems (bipyramids), knife-edged lenses, chamfered boxes and teardrops.
Station rings and gate cores ride animated bones.

### Worlds are drawn per pixel

Planets don't use the hull pipeline (`render/planets.rs`, `render/planet_glsl.rs`). On
entering a system, each planet's surface, a pure function of direction and its seed, is
**baked once on the GPU** into two 2048×1024 equirectangular maps with full mip chains:
albedo plus elevation, and water / cloud / emission / roughness. Recipes differ by kind:

* **Terran and ocean worlds**: domain-warped continents, ridged mountain ranges, biomes
  from temperature and moisture (desert, steppe, forest, jungle, tundra), beaches,
  snowlines, polar caps, and city lights clustered on temperate coasts.
* **Desert**: strata, dune seas and canyons. **Ice**: crossing lineae and craters.
  **Barren**: maria and four scales of craters with rims and ejecta. **Lava**: crust
  plates whose cracks glow and molten lowland seas.
* **Gas giants, ice giants and toxic cloud worlds**: turbulent zonal bands, filaments,
  cyclones, and a great storm oval with a pale collar.

A dense UV sphere (with a duplicated seam column, so mip selection never jumps) is
then lit per pixel. It gets bump mapping from elevation, a GGX sun glint on water,
clouds that drift and cast offset shadows, night-side lights and limb scattering. Ring
shadows land on the globe, and a mip bias near the poles undoes equirect pinching. Up
close, where the camera outruns the map, four octaves of procedural micro-relief fade
in. An atmosphere shell adds a halo integrated along the view ray. Rings are a lit
annulus with a baked radial profile of ringlets and gaps, forward-scattering from
behind and shadowed by the planet. The star uses the same mesh with animated
granulation, supergranules, sunspots, faculae and limb darkening.

### Factions are generated

Any `FactionId` (a `u16`) names a faction: `Faction::of(id)` grows it from the id alone
and memoizes it (`sim/faction.rs`). A faction gets:

* an **ethos**: mercantile, industrial, military, pirate or collective. The ethos sets
  where it settles (hubs and farms, outposts and refineries, shipyards, dens), what it
  flies and how belligerent it is;
* a **name** grown from syllables and temperament ("Mercantile Guild of Iseen",
  "Ashen Knives", "Vesar Admiralty") and a short code;
* **colours**: UI colour, livery paint and trim, a lamp colour for running lights and
  lasers, and one of the baked livery patterns;
* a **design language**: cross-section sides and squareness, rounding, proportions,
  fondness for wings, pods and fins, bare metal versus paint, hot or cold engines. It
  also carries weights over the hull forms and motifs, with a couple of signature
  favourites and leanings from its ethos;
* **relations** to every other faction, pure and symmetric: temperament sets the
  baseline (everyone hates pirates, navies and traders get along) and a seeded rivalry
  or friendship adds the rest.

A galaxy just picks which factions live in it: one of each ethos the economy needs plus
a wildcard or two, drawn from 65,535 possibilities. Systems, stations, patrols, pirates,
bounties, the map legend and reputation ripples all work from ethos rather than from
fixed names.

### Ships are designed

As in Limit Theory, no ship is hand-modelled, and there's no fixed list of classes. A
**design** is named by `DesignKey { faction, role, tier, seed }` and everything else is a
pure function of it (`sim/design.rs`):

* **Role and tier** (courier, fighter, gunship, hauler, miner, capital; light / standard
  / heavy) set size and baseline stats: hull, flux, shields, speed, agility, hold,
  slots, powergrid, CPU, crew, price and the standing needed to buy.
* The faction's language picks a **hull form**: keel, twin-hull, ring, delta, block,
  spindle, saucer or cluster. It also picks two to four **motifs**: sleek, armoured,
  industrial, spined, winged, podded, ringed, organic, monolithic, chromed, ceramic,
  asymmetric, stacked, trussed, bulbous, hammerhead or crystalline. Some pairings
  clash, and a rare wildcard keeps catalogues surprising.
* Form and motifs **change the numbers**. Armoured hulls are tough and slow, trussed
  ones roomy and fragile, winged ones turn, podded ones accelerate, ringed ones store
  flux, crystalline ones run hot reactors, and chromed ones shed shield load. Spined
  hulls may gain a high slot, stacked ones a low, monolithic ones a mid.
* A **model name** ("Halberd Mk III", "Vexith-47", "Sparrow") and a spec-sheet blurb.

Each faction's bureaus keep a few design lines per role and tier, and each **design
generation** (every few game days) renews one line. New hulls appear in yards and
traffic while older ones keep flying, so the supply of designs never runs out. The
showroom (K) shows the current fleets of this galaxy's factions, then a parade of
designs from factions that live in other galaxies.

`content/shipgen.rs` turns a design into hulls. First it bends the faction's language
by the motifs into a per-design `Style`. The cross-section profile is an n-gon,
superellipse, keel, lens or diamond, with rounding from razor-sharp (crystalline) to
moulded (organic, with soft normals). A form-specific **body builder** lays down the
main hull and leaves an attachment spine behind. Then comes a fold of *features*, each
`fn(&Ctx, Model) -> Model`:

armour plates and hammerhead prows · bridge towers or canopies (domes, teardrops, gems) ·
wings (swept slabs, forward blades, biplanes, with tip pods) · nacelles (frustum, capsule
or box pods, one or two pairs) · engines (nozzle clusters, slot exhausts or ring
exhausts) · fins · spines and dorsal blades · field hoops · spherical tanks · glowing
crystal growths · trusses with strapped-on tanks and cross-bracing · role equipment
(cargo pods, tanks or spheres; drills and claw arms; sponsons and hangars) · one weapon
hardpoint per **high slot** (fixed guns on fighters, turrets of three kinds on bigger
hulls) · greebles · lights.

Each feature draws from its own forked RNG, so tweaking one never reshuffles the
others. Plating mixes paint with the faction's preferred bare metals: brushed steel,
heat-tinted titanium, gunmetal, chrome or brass, plus ceramic tiles on ceramic designs.

Liveries are generated too, and **paint-swappable**. Twelve patterns (panel grids,
rivets, chips, grime, gloss and a motif: stripes, chevrons, camo or tiger slashes) are
baked as masks: shade, trim and bare metal. Each part carries its faction's two paint
colours in the vertex stream, and the shader mixes them, so any number of factions can
share the atlas.

### Materials are functions

A material is `point -> Texel { albedo, rough, metal, emit, ao, height }`. It is
authored on a 32×32 design grid and baked at 128×128, with a full mip chain per tile,
into two atlases. One expression drives every PBR channel, so features stay
coherent: a paint chip is also shinier and metallic underneath. The library
(`gfx/materials.rs`) has about 40 materials plus 24 livery masks, including riveted
plating, chipped liveries, chrome, brushed steel, heat-tinted titanium, gunmetal, brass, crinkled gold foil, patinated copper, framed glass, lit windows,
carbon weave, rust, solar cells, hazard stripes, basalt, ore veins, cracked ice,
emissive crystal, granulated starfire, bioluminescent skin, chitin and veined membrane.

### Layers: windows where windows belong

A part can carry one **layer**: a second material plus a placement rule saying where
it lands. The rule is data — an axis, a band along it, which faces qualify (`Side`,
`Caps`, `Out`, `In`, `Toward(dir)`), and how the along-band coordinate is measured
(`Planar`, or arc length `Around` an axis so panes keep their pitch round a ring):

```rust
part(ring_segment, Hull)
    .layer(Layer::windows(Vec3::Y).around(Vec3::ZERO).facing(Facing::Side).band(0.14, 0.86).rows(6).pitch(1.25))
```

Faces are accepted or rejected when the mesh is baked; the band test and the pattern
run per pixel. Layer kinds are `Overlay` (another atlas material, e.g. hazard paint on
a docking collar), `Windows` (procedural panes, lit in clusters that switch on and off
slowly, fading to their average brightness once they shrink below a pixel) and `Strip`
(dashed running lights in the faction's lamp colour). Stations put windows on habitat
walls and light strips on collars and spokes; capital ships and haulers get rows of
windows along their flanks.

Faction liveries are painted *metal*, not plastic: a metallic-flake finish whose sheen
varies plate to plate, some panels left as bare gunmetal, big panels split into
smaller plates with hairline seams and rivet rows, edges worn back to bright metal,
grime streaks, stencilled markings and vent plates.

**Greebles** use the same rules for geometry: `content::greeble` scatters boxes, pipe
runs, vents, tanks, dishes and antennae over the matching faces of a host part, aligned
to the band axis, keeping only those whose footprint sits flat on the host. Stations
use an industrial kit; ships use a ship kit (armour plates in the hull's own paint,
sensor blisters, conduits, vents, antennae) scaled to the hull, a few hundred pieces on
a capital ship.

Asteroid fields are filled out with **debris clusters**: dozens of small rocks baked
into one model, scattered through each field as scenery so a field is dense without a
draw call per pebble.

### Lighting and post

The scene renders in linear HDR into a half-float target:

* **Sky.** Each system's nebula — domain-warped gas, dark dust lanes, a brighter
  galactic band — is baked once into an equirectangular map, plus two low-detail bakes
  that serve as blurred environment light. Stars are drawn per frame as round points
  from a jittered lattice, so they stay crisp at any resolution.
* **Shading.** Cook-Torrance (GGX, Smith-Schlick, Schlick Fresnel) for the sun;
  image-based light from the baked sky for ambient and reflections (roughness picks the
  blur level, with an analytic split-sum BRDF). Planets with air get a day-side rim of
  scattered light.
* **Shadows.** One orthographic sun shadow map around whatever the camera is looking
  at, snapped to whole texels in world space so it doesn't shimmer, back faces only,
  3×3 PCF. Depth is packed into RGBA8 so it works on every WebGL2 target.
* **Post.** A 6-level bloom chain (13-tap downsample with a soft-knee threshold, tent
  upsample), then exposure, ACES, a touch of saturation, vignette and dither.

Each atlas mip level is stored with a one-texel wrapped border, so hardware bilinear
filtering tiles seamlessly; the shader blends two levels, choosing per vertex from the
texel footprint on screen. Bump mapping comes from the `height` channel. P switches to
a chunky low-resolution pixel-art render (the composite snaps to scene texels; bloom
stays smooth).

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
is 32-bit float, and `web/gl.js` is miniquad's loader with three small patches: WebGL2
needs `DEPTH_COMPONENT32F`, `uniformMatrix4fv` must honour `count` so bone palettes
upload, and `EXT_color_buffer_float` is enabled for the half-float HDR targets.

## Layout

```
src/fp.rs, rng.rs        functional helpers, pure RNG
src/geom/                convex hull, shape DSL, 3D noise
src/gfx/                 texel DSL, materials, atlas, models, mesh baking, skinning
src/content/             procedural ships, stations, gates, asteroids, planets, stars, creatures, greebles
src/sim/                 world, generation, factions, ship designs & fitting, AI, flight, combat, economy, missions, crew, industry
src/ui/                  Elm-style view / update / input, camera math
src/render/              miniquad renderer (HDR, sky bake, shadows, bloom), planet bake & shading, GLSL, 5×7 pixel font, icons
src/main.rs              the one stateful shell
```
