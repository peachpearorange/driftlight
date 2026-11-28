//! Procedural names from syllables. Deterministic in the generator.

use crate::rng::Gen;

const START: &[&str] = &["Ka", "Ve", "Or", "Tal", "Su", "Mir", "Dra", "El", "Ny", "Qua", "Ise", "Ro", "Ath", "Bel", "Cy", "Zan", "Hel", "Ul", "Pra", "Ost"];
const MID: &[&str] = &["ra", "ne", "li", "ssa", "dor", "ve", "mo", "the", "ri", "ka", "lu", "ze", "an", "o", "ti"];
const END: &[&str] = &["n", "s", "x", "th", "ra", "ion", "is", "ar", "el", "um", "ae", "or", "ys", ""];

// DECISION syllable-names [inferred]: Places are named from made-up syllables, people get a short given name and a syllable surname, and ships two evocative words ("Patient Lantern", "Salt Debt").
pub fn place(g: &mut Gen) -> String {
    let mid = if g.chance(0.5) { *g.pick(MID) } else { "" };
    format!("{}{}{}", g.pick(START), mid, g.pick(END))
}

const GIVEN: &[&str] = &["Ada", "Bram", "Cass", "Dov", "Esk", "Fen", "Gil", "Hana", "Ivo", "Jun", "Kit", "Lio", "Mara", "Nils", "Oona", "Pell", "Quin", "Rhea", "Sol", "Tamsin", "Ulla", "Vash", "Wren", "Yara", "Zed"];

pub fn person(g: &mut Gen) -> String {
    format!("{} {}", g.pick(GIVEN), place(g))
}

const SHIP_A: &[&str] = &["Quiet", "Iron", "Long", "Bright", "Patient", "Sable", "Distant", "Lucky", "Grey", "Salt", "Ember", "Hollow"];
const SHIP_B: &[&str] = &["Heron", "Promise", "Margin", "Lantern", "Debt", "Tide", "Anvil", "Comet", "Verse", "Thistle", "Harbor", "Wake"];

pub fn ship(g: &mut Gen) -> String {
    format!("{} {}", g.pick(SHIP_A), g.pick(SHIP_B))
}
