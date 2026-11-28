//! Collects `// DECISION` comments from `src/` into `DESIGN_DECISIONS.md`,
//! one section per module, nested like the module tree. Runs on every
//! `cargo check` / `cargo build` that sees a change under `src/`.
//!
//! Format (continuation lines are `//` plus at least two spaces):
//!
//! ```text
//! // DECISION shields-absorb-all [inferred]: While shields are up the hull takes nothing.
//! //   why: makes shields a resource bar, which pairs with overload.
//! //   alt: shields soak a percentage.
//! ```
//!
//! The name is kebab-case and unique within its module. The status is
//! optional: `deliberate`, `inferred` or `default` (see the generated file's
//! header). A continuation line starting `word:` opens a new sub-point;
//! any other continuation line runs on from the previous one.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

const OUT: &str = "DESIGN_DECISIONS.md";
const MARKER: &str = "// DECISION ";
const STATUSES: [&str; 3] = ["deliberate", "inferred", "default"];

struct Decision {
    name: String,
    status: Option<String>,
    file: String,
    line: usize,
    summary: String,
    points: Vec<(String, String)>,
}

#[derive(Default)]
struct Module {
    file: Option<String>,
    about: Option<String>,
    decisions: Vec<Decision>,
    children: BTreeMap<String, Module>,
}

impl Module {
    fn count(&self) -> usize {
        self.decisions.len() + self.children.values().map(Module::count).sum::<usize>()
    }
    fn all(&self) -> Box<dyn Iterator<Item = &Decision> + '_> {
        Box::new(self.decisions.iter().chain(self.children.values().flat_map(Module::all)))
    }
}

fn main() {
    println!("cargo:rerun-if-changed=src");
    println!("cargo:rerun-if-changed=build.rs");
    let mut files = vec![];
    walk(Path::new("src"), &mut files);
    files.sort();
    let mut root = Module::default();
    let mut warnings = vec![];
    for path in files {
        let Ok(text) = fs::read_to_string(&path) else { continue };
        let file = path.to_string_lossy().replace('\\', "/");
        let mut m = &mut root;
        for seg in module_path(&path) {
            m = m.children.entry(seg).or_default();
        }
        m.file = Some(file.clone());
        m.about = about(&text);
        m.decisions.extend(parse(&file, &text, &mut warnings));
    }
    check(&root, "crate", &mut warnings);
    for w in &warnings {
        println!("cargo:warning={w}");
    }
    let md = render(&root);
    if fs::read_to_string(OUT).ok().as_deref() != Some(md.as_str()) {
        fs::write(OUT, md).expect("write DESIGN_DECISIONS.md");
    }
}

/// The first paragraph of the file's `//!` doc, on one line.
fn about(text: &str) -> Option<String> {
    let para: Vec<&str> = text.lines().map_while(|l| l.trim_start().strip_prefix("//!")).map(str::trim).take_while(|l| !l.is_empty()).collect();
    (!para.is_empty()).then(|| para.join(" "))
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// `src/sim/combat.rs` -> `["sim", "combat"]`; `mod.rs` names its directory;
/// `lib.rs` is the crate root; `main.rs` (the binary) is its own section.
fn module_path(path: &Path) -> Vec<String> {
    let rel = path.strip_prefix("src").unwrap_or(path).with_extension("");
    let mut segs: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    if segs.last().is_some_and(|s| s == "mod") || segs == ["lib"] {
        segs.pop();
    }
    segs
}

fn parse(file: &str, text: &str, warnings: &mut Vec<String>) -> Vec<Decision> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = vec![];
    let mut i = 0;
    while i < lines.len() {
        let Some(head) = lines[i].trim_start().strip_prefix(MARKER) else {
            i += 1;
            continue;
        };
        let line = i + 1;
        let (label, summary) = head.split_once(':').unwrap_or((head, ""));
        let (name, status) = match label.split_once('[') {
            Some((n, s)) => (n.trim(), Some(s.trim_end().trim_end_matches(']').trim().to_string())),
            None => (label.trim(), None),
        };
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') {
            warnings.push(format!("{file}:{line}: decision name `{name}` should be kebab-case"));
        }
        if let Some(s) = &status {
            if !STATUSES.contains(&s.as_str()) {
                warnings.push(format!("{file}:{line}: unknown status `{s}` (use {})", STATUSES.join(", ")));
            }
        }
        let mut d = Decision { name: name.to_string(), status, file: file.to_string(), line, summary: summary.trim().to_string(), points: vec![] };
        i += 1;
        while let Some(rest) = lines.get(i).and_then(|l| l.trim_start().strip_prefix("//")).filter(|r| r.starts_with("  ")) {
            let rest = rest.trim();
            match rest.split_once(": ").filter(|(k, _)| !k.is_empty() && k.len() <= 12 && k.chars().all(|c| c.is_ascii_lowercase())) {
                Some((k, v)) => d.points.push((k.to_string(), v.trim().to_string())),
                None => {
                    let last = d.points.last_mut().map(|p| &mut p.1).unwrap_or(&mut d.summary);
                    if !last.is_empty() {
                        last.push(' ');
                    }
                    last.push_str(rest);
                }
            }
            i += 1;
        }
        out.push(d);
    }
    out
}

fn check(m: &Module, path: &str, warnings: &mut Vec<String>) {
    let mut seen: BTreeMap<&str, &Decision> = BTreeMap::new();
    for d in &m.decisions {
        if let Some(prev) = seen.insert(&d.name, d) {
            warnings.push(format!("{}:{}: decision `{}` already defined in `{path}` at {}:{}", d.file, d.line, d.name, prev.file, prev.line));
        }
    }
    for (name, c) in &m.children {
        check(c, &format!("{path}::{name}"), warnings);
    }
}

fn render(root: &Module) -> String {
    let mut s = String::new();
    s.push_str("# Design decisions\n\n");
    s.push_str("Every design decision tagged in the code, grouped by module. Each links to its comment.\n");
    s.push_str("Generated by `build.rs` on `cargo check`/`build`; edit the comments, not this file.\n\n");
    s.push_str("Status: **deliberate** - the code or its history shows it was chosen on purpose. ");
    s.push_str("**inferred** - looks intentional, but the reasoning given is a reconstruction. ");
    s.push_str("**default** - looks like the first thing that worked; nobody has really decided it.\n\n");
    let total = root.count();
    let by = |st: &str| root.all().filter(|d| d.status.as_deref() == Some(st)).count();
    s.push_str(&format!("{total} decisions: {} deliberate, {} inferred, {} default", by("deliberate"), by("inferred"), by("default")));
    let unmarked = root.all().filter(|d| d.status.is_none()).count();
    if unmarked > 0 {
        s.push_str(&format!(", {unmarked} unmarked"));
    }
    s.push_str(".\n");
    if !root.decisions.is_empty() {
        s.push_str("\n## crate root\n\n");
        entries(&mut s, root);
    }
    for (name, c) in &root.children {
        section(&mut s, c, name, 2);
    }
    s
}

fn section(s: &mut String, m: &Module, path: &str, depth: usize) {
    if m.count() == 0 {
        return;
    }
    if !s.ends_with("\n\n") {
        s.push('\n');
    }
    s.push_str(&format!("{} `{path}`\n\n", "#".repeat(depth.min(6))));
    match (&m.about, &m.file) {
        (Some(a), Some(f)) => s.push_str(&format!("*{a}* ([{f}]({f}))\n\n")),
        (None, Some(f)) => s.push_str(&format!("[{f}]({f})\n\n")),
        _ => {}
    }
    entries(s, m);
    for (name, c) in &m.children {
        section(s, c, &format!("{path}::{name}"), depth + 1);
    }
}

fn entries(s: &mut String, m: &Module) {
    for d in &m.decisions {
        let status = d.status.as_deref().map(|st| format!(" *({st})*")).unwrap_or_default();
        s.push_str(&format!("- **{}**{status}: {} [L{}]({}#L{})\n", d.name, d.summary, d.line, d.file, d.line));
        for (k, v) in &d.points {
            s.push_str(&format!("  - *{k}:* {v}\n"));
        }
    }
    if !m.decisions.is_empty() {
        s.push('\n');
    }
}
