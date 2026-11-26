use driftlight::sim::{gen, step, world::*};
fn main() {
    let w = gen::new_world(29);
    let w = driftlight::ui::update::update(w, driftlight::ui::msg::Msg::Undock);
    let mut w = World { timers: Timers { battle: 1_000.0, ..w.timers }, ..w };
    for round in 0..6 {
        let t = std::time::Instant::now();
        for _ in 0..600 { w = step::step(w, 1.0 / 60.0); }
        let per = t.elapsed().as_secs_f64() * 1000.0 / 600.0;
        println!("round {round}: {:.2} ms/step, ships {}, projectiles {}", per, w.ships.len(), w.projectiles.len());
    }
    let names: Vec<&str> = step::SYSTEMS.iter().map(|s| s.0).collect();
    for (i, (n, f)) in step::SYSTEMS.iter().enumerate() {
        let t = std::time::Instant::now();
        let mut x = w.clone();
        for _ in 0..200 { x = f(x, 1.0 / 60.0); }
        println!("{:>12}: {:.3} ms", n, t.elapsed().as_secs_f64() * 1000.0 / 200.0);
        let _ = (i, &names);
    }
}
