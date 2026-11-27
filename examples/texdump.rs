// Dump a material's baked tile as PPM: albedo, roughness, height side by side.
fn main() {
    use driftlight::gfx::materials::Mat;
    let arg = std::env::args().nth(1).unwrap_or("0".into());
    let k: u8 = arg.parse().unwrap_or(0);
    let def = Mat::Livery(k).def();
    let n = 128;
    let mut out = format!("P3\n{} {}\n255\n", n * 3, n);
    for y in 0..n {
        for x in 0..n * 3 {
            let t = (def.surface)(glam::Vec2::new((x % n) as f32 + 0.5, y as f32 + 0.5));
            let v = match x / n { 0 => t.albedo, 1 => glam::Vec3::splat(t.rough), _ => glam::Vec3::splat(if t.height.is_nan() { t.ao } else { t.height }) };
            out += &format!("{} {} {} ", (v.x.clamp(0.0, 1.0) * 255.0) as u8, (v.y.clamp(0.0, 1.0) * 255.0) as u8, (v.z.clamp(0.0, 1.0) * 255.0) as u8);
        }
        out += "\n";
    }
    print!("{out}");
}
