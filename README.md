# Driftlight

A sandbox space sim in Rust, in the spirit of open-ended "fly anywhere, be anyone"
games. You can fly between star systems, trade, mine asteroids, run contracts for
factions, hunt pirates, hire crew and wingmen, buy bigger ships and build your own
production facilities. You can scan down hidden pirate bases and ruins and ride their
acceleration gates into deadspace, join fleet battles on the side you favour, loot
legendary weapons and tune them at the workbench, and freeze time with a targeting
computer to shoot out a ship's engines. You can also just look at things: stars,
ringed gas giants, lumen rays flapping through nebula light.

It runs in the browser (wasm + WebGL2) and natively, and all of it is single-threaded.

Nothing is hand-made. Factions, their ship designs, liveries and planets all grow from
seeds, and there's no end to any of them.

![Ships grown from faction genomes, a few designs from each of many factions](docs/shots/ships.png)

![Close-ups: plates fitted to each hull face with outline borders and trim edging, long shingled shells, truss bays, crisp habitat rings](docs/shots/closeups.png)

![Stations grown by the same rule, upright and radial](docs/shots/structures.png)
![TACS: queueing shots at a pirate's subsystems with time slowed, inside a pirate base's first pocket](docs/shots/tacs.png)
![Planets baked and lit per pixel](docs/shots/planets.png)

More in `docs/shots/`: a deadspace pocket, scanning for signatures, the shipyard and
outfitting tabs, the galaxy map and flight.

```
./build_web.sh && python3 -m http.server -d web 8080   # then open http://localhost:8080
cargo run --release                                     # native window
cargo test --release                                    # 48 tests, incl. 20 min of headless universe
DRIFTLIGHT_DEMO=battle ./build_web.sh                   # start mid-battle (also pocket, tacs, workshop, crew)
```

## Controls

| | |
|---|---|
| N | mouse mode: **command** (the default) or **pilot** (also a button on the HUD) |
| Mouse, command mode | click a marker to fly to it, click empty space to head that way, drag to look around; APPROACH / ATTACK / MINE / DOCK / JUMP / STOP buttons; Esc stops |
| Mouse, pilot mode | the cursor steers, and the guns swivel up to 8° toward it, so shots land under the cursor (arrow keys also pitch/yaw) |
| W / S, A / D | thrust / reverse, strafe |
| Space / Ctrl, Q / E | lift, roll |
| Shift / C | boost / toggle cruise drive (cuts out near hostiles) |
| LMB / RMB | fire guns / mining beam |
| R or MMB | fire guided missiles (uses Munitions from your hold) |
| Z / X | toggle shields / vent flux (fast, but defenceless) |
| Tab / T | cycle targets / target what's under the crosshair (or click the contacts list) |
| G | autopilot to target or along a plotted route |
| F | dock at a station, or crack open a cache beside you (hold still) |
| J | jump through a gate, or ride an acceleration gate |
| B (hold) | scanner: resolve cosmic signatures (fly toward the fuzzy circles) |
| V | TACS: freeze time on your target; 1–4 queue shots at subsystems, V/Space fires |
| Y / U | wingmen: engage my target / form up |
| M | 3D system map; Tab for the 3D galaxy map. Drag to orbit, right-drag or WASD to pan, wheel to zoom, Q/E R/V turn and tilt, F centre on selection, C centre on you. Click anything for APPROACH / ATTACK / PLOT ROUTE / VIEW SYSTEM |
| 1–7, Esc | station tabs (5 assets, 6 outfitting, 7 workshop), undock |
| K | showroom: browse every model in the game |
| P, wheel, H, - / = | pixel size, camera zoom, help, UI size |

## How it's built

### The world is a value

`sim::World` is one immutable value. Its collections are persistent (`im::OrdMap`,
`im::Vector`), so passing a world by value and returning a new one shares all
untouched structure. A frame is a left fold:

```rust
pub const SYSTEMS: &[(&str, System)] = &[
    ("autopilot", autopilot), ("ai", ai::think), ("flight", flight::fly),
    ("guns", combat::fire), ("bolts", combat::projectiles), ("mining", combat::mining),
    ("salvage", salvage::salvage), ("economy", economy::economy), ("industry", industry::run),
    ("population", spawn::populate), ("sites", sites::tick), ("fleets", fleets::tick),
    ("tacs", tacs::tick), ("fauna", life::creatures), ("effects", life::effects), ("contracts", missions::tick),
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
hire crew, build a facility, die and respawn, scan down a base and fight through its
pockets to the strongbox, loot a legendary, tune a gun, shoot out an engine with TACS,
fly with wingmen, join a battle and fend off a raid. One test runs ten minutes of the full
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

### Exploration: signatures, acceleration gates, deadspace

Every system holds **sites** (`sim/sites.rs`). *Anomalies* (pirate hideouts, battle
wreckage) show up on the contact list. *Cosmic signatures* (pirate bases, ancient ruins)
have to be scanned down. Hold **B** and every unresolved signature firms up, faster the
closer you are: the HUD draws a fuzzy circle where the scanner thinks each one is,
shrinking as the scan converges, so you triangulate by flying toward it. A Survey
Scanner (mid slot) doubles the strength.

A resolved base can be targeted like anything else. Its **acceleration gate** flings
you, and your wingmen, into a deadspace pocket 160 km above the ecliptic. Pirate bases
are three pockets deep. Each gate out stays locked until its pocket's guards are dead,
and the last pocket holds a **legendary** commander and his strongbox. This is the
ratting loop: bounties for every kill, then the spoils. Ruins hold **relic and data
caches**: park beside one and hold F to crack it, but security spikes wear down its
integrity and can slag the contents (a Relic Analyzer and engineers help). Battle
wreckage is full of hulks to cut apart for components.

### Fleets and battles

Patrols and raiders fly as **squads**: a leader and escorts holding a wedge formation
off its quarters (`ai::formation` matches the leader's velocity, closes the gap and
cruises or boosts with it), and the escorts fight whatever the leader fights. Every few
minutes two factions with a quarrel (a border feud, or pirates raiding a lawful system)
bring **fleets** to a system: flagships, line ships and fighter screens, twenty-odd
hulls each. Battle lines override peacetime relations for the duration. You can join
in: every kill on one side pays a combat bounty from the other, and if your side wins
they reward you and remember it. The dead are left behind as a wreckage site.

### Fallout in space

Some loops are borrowed from Fallout 4:

* **Legendaries.** One pirate in twenty, and every base commander, is legendary: a gold
  halo, two and a half times the hull, and guns with a legendary effect (Twinned,
  Vampiric, Explosive, Overcharged, Rapid, Lucky). The first time one nearly dies it
  *mutates*, its hull knitting and its shields flaring back. Kill it and its weapon
  drops, legendary effect and all.
* **Scrap and the workshop.** Wrecks, hulks and caches break down into components
  (steel, circuits, optics, plasma, polymer, exotics). At the workbench (tab 7) they
  become weapon tunes: long barrels, capacitor coils, coolant jackets, rapid loaders,
  gyro mounts. Looted weapons wait in the stash until you bolt them onto a mount or
  break them down.
* **TACS** (VATS, in a cockpit). Press V on a target and time slows to a crawl. Each
  subsystem shows its hit chance (range, the target's speed and size, your gunners).
  Spend action points queueing shots, then let the computer fire. Shooting out
  engines strands a ship, weapons silences it, shields strips them, and a cracked
  reactor overloads it and makes every hit count half again. Damage control patches
  subsystems once the shooting stops.
* **Companions.** Wingmen hired at the bar fly their own ships in formation, follow
  you through gates and pockets, and take orders (Y engage, U form up). Each has a
  persona with *affinity*: the Mercenary likes bounties, the Idealist likes standing by
  allies and hates it when you shoot traders, the Scavenger loves salvage and cracked
  caches. "Ryn liked that." At full affinity their perk wakes (+25% bounties, +15%
  damage against pirates, +50% components). Knocked out, they eject and rejoin later.
* **Settlements need your help.** Pirates raid your facilities. Fly to their defence,
  or fortify them with turret batteries; a wrecked facility produces nothing until
  repaired.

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
* a **genome** that every hull it builds grows from (see below), a fondness for bare
  metal, and hot or cold engines;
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
* The design's genome is read as a **hull form** (keel, twin-hull, ring, delta, block,
  spindle, saucer or cluster) and one to three **motifs** (sleek, armoured,
  industrial, spined, winged, podded, ringed, organic, monolithic, chromed, ceramic,
  asymmetric, stacked, trussed, bulbous, hammerhead or crystalline).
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

#### One growth rule, no ship types

There are no ship types or style categories in the generator. A design carries a
**genome**: eighteen numbers in [0,1] for proportions, nose and tail taper, where the
hull bulges, how faceted and how square its cross-sections are, how many things grow
off a body, how deep that goes and how much smaller each level gets, how far children
stand off on struts, pods versus blades, sweep, mirror versus radial symmetry, surface
detail, rounding, a field ring, and licence to be lopsided. A faction has one genome,
leaned softly by temperament (navies toward sharp flat hulls, traders toward smooth long
ones, miners toward boxy sprawl, raiders toward lopsided junk, collectives toward round
radial growths). Each of its designs is a small mutation of that genome, bent by its job:
haulers grow pods, fighters blades, capitals depth.

`content/shipgen.rs` grows every hull from those numbers with one rule:

1. **Body.** Loft along an axis through six sections whose widths follow the nose,
   bulge and tail genes. Each section is a superellipse with the genome's facet count
   and squareness, so the same code makes diamonds, octagons, ellipses and boxes. Top
   and bottom differ, as on a real hull: the crown narrows into a deck and the belly
   into a keel. Unless the hull is round, the section also changes along it, from a
   knife-edged prow to a boxier stern, and the profile swells ahead of or behind the
   plan view. Long spines arch or sag, with each section tilted square to the curve.
   Big bodies are a **dark chassis under a few long armour shells**, each running
   unbroken over several stations. They meet at the neck and, on detailed hulls, once
   more. Square genomes shingle them, so the forward shell's skirt flares over the
   next; others part them over a trench where the chassis shows. Each shell splits
   along the waist (and on wide hulls down the spine), and on some genomes the lower
   shells take a darker shade of the paint. Very spread hulls fork at the bow deep
   enough to leave daylight through the slot, and a high detail gene opens one aft
   segment into a **truss bay** of X-braced longerons round its tanks.
2. **Grow.** Pick sites on the body's surface by casting rays against the hull just
   built, so nothing floats. At each site, attach a child: a smaller *pod* running
   alongside on a tapered pylon if the spread gene stands it off, or a *blade*
   reaching out from a root fairing. Blades sweep back, or forward like pincers on
   low-sweep genomes. Blade-heavy genomes crank them at an elbow into a gull or an
   anhedral, with a knuckle at the joint. Low-sweep cores push their forward pods out
   past the bow like mandibles. Mirror it, or repeat it round the axis if the symmetry
   gene runs radial. Dorsal and ventral fins stay short and grow nothing.
3. **Recurse** on each child, smaller at each level, while depth and a part budget
   last. Blade tips grow pods, and pods can grow blades.
4. **Dress** by function, not by type. Aft-facing bodies get engines, their glow set
   back inside the bell. The core gets a canopy or a terraced bridge, both lofted from
   the hull's own section. Guns go along the dorsal and ventral lines, big bodies get a
   deck of small windows above the waist, the ring gene grows armoured arcs on pylons,
   and miners get a drill.

Needles, arrowheads, saucers, catamarans, trussed haulers, winged fighters and radial
blooms all fall out of the numbers. The design's **form and motifs are read off the
genome** ("spindle", "winged, trussed"), so the spec sheet describes the shape rather
than choosing it, and the stats follow from it.

What steers the rule toward good-looking results is in its constraints rather than in
special cases:

* a clear size hierarchy, with each level markedly smaller than its parent;
* strict symmetry;
* children either parallel or perpendicular to their parents;
* a **60/30/10 palette**. Faction paint covers the bodies, one structural material
  (read off the genome too) takes struts, engine blocks and machinery, and the trim
  colour goes on nose bands, racing stripes and blade tips through a *paint layer*, a
  band in which the shader swaps a part's livery to its secondary colour.

**Up close**, hulls carry layered detail that only resolves when you get near:

* two scales of greebles in the structural material, clustered where the machinery is
  (bare chassis, the aft half and top of the plates) while forward armour stays clean,
  so big smooth plate reads against busy machinery;
* **livery drawn around the shape.** Every flat face of a part gets its own texture
  frame, running along the part's long axis (`gfx/facet.rs`). Each vertex stores its
  distance to the face's four bounding edges, which interpolates exactly, so the
  shader can lay an integer grid of plates that fills the face edge to edge, with
  seams parallel to its edges even on trapezoids. It frames every face with a border
  band that follows its outline, chips its rims back to bare metal in patches, insets
  a hatch on the odd plate, and stencils a serial on a few, squared to the plate.
  Plates mirror about the face's centre line, so symmetric faces read as designed.
  Angular genomes rim their decks in the trim colour. The baked tile keeps only what
  has no edges of its own: mottle, grime streaking aft along the part, scratches;
* close up, each plate breaks into a fine staggered grid with one-pixel hairline
  seams;
* contact shading baked per vertex: a short probe off each vertex into neighbouring
  parts darkens joints, sockets and greeble feet;
* a rim of sky light on the shadow side keeps dark hulls from vanishing into space.

Scale comes from contrast: big clean plates against small window slits, thin masts and
small nav lights. Faction paint is muted and mid-to-dark, with saturation spent on the
trim. Bevels are spent on a fixed triangle budget, biggest parts first, which keeps
ships between about 2k and 31k triangles (median about 6.5k).

**Stations** grow by the same rule from their owner's genome, upright, radial and a
level deeper, standing off on struts. A turning habitat ring is added if the genes run
that way, plus the works their trade needs (refinery tanks, shipyard gantries, farm
domes, foundries) and a docking arm. Liveries are finishes rather than colour schemes
(navy plate, showroom gloss, workhorse grime, battered raider plate). They are baked as masks,
so any faction can wear any of them in its own colours.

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
src/content/             procedural ships & stations (one growth rule), gates, caches, asteroids, planets, stars, creatures, greebles
src/sim/                 world, generation, factions, ship designs & fitting, AI, flight, combat, economy, missions, crew,
                         industry, sites & scanning, fleets & battles, wingmen, raids, TACS, workshop, demo stages
src/ui/                  Elm-style view / update / input, camera math
src/render/              miniquad renderer (HDR, sky bake, shadows, bloom), planet bake & shading, GLSL, 5×7 pixel font, icons
src/main.rs              the one stateful shell
```
