fn main() {
    let w = driftlight::sim::gen::new_world(7);
    for (i, (_, n)) in driftlight::content::gallery(&w.galaxy, w.here()).iter().enumerate() {
        println!("{i:3} {n}");
    }
}
