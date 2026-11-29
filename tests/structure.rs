//! Rules about how the code is laid out, checked by reading the source.

use std::fs;
use std::path::Path;

fn rust_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    for e in fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// Everything about a weapon lives in its record in `sim/data.rs` (decision
/// weapons-in-one-place). Elsewhere, code asks about a weapon's properties and
/// never names one; only the demo stages, which hand out specific guns, may.
#[test]
fn no_code_outside_the_weapon_table_names_a_weapon() {
    let mut files = Vec::new();
    rust_files(Path::new("src"), &mut files);
    let allowed = ["src/sim/data.rs", "src/sim/demo.rs"];
    let mut found = Vec::new();
    for f in files {
        let name = f.to_string_lossy().replace('\\', "/");
        if allowed.iter().any(|a| name.ends_with(a)) {
            continue;
        }
        for (n, line) in fs::read_to_string(&f).unwrap().lines().enumerate() {
            let mut rest = line;
            while let Some(i) = rest.find("WeaponKind::") {
                rest = &rest[i + "WeaponKind::".len()..];
                // `WeaponKind::ALL`, `WeaponKind::stock(..)` and friends are fine; a variant name isn't.
                let mut cs = rest.chars();
                if cs.next().is_some_and(|c| c.is_ascii_uppercase()) && cs.next().is_some_and(|c| c.is_ascii_lowercase()) {
                    found.push(format!("{name}:{}: {}", n + 1, line.trim()));
                }
            }
        }
    }
    assert!(found.is_empty(), "weapons named outside the weapon table:\n{}", found.join("\n"));
}
