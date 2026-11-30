//! The tweak table and its panel.

use driftlight::tweak::{self, Tweaks};
use driftlight::ui::tweaks::{lines, view, Line, TweakPanel};
use driftlight::ui::widgets::{Screen, Widget};

#[test]
fn tweaks_round_trip_through_ron() {
    let mut t = Tweaks::default();
    t.look.bloom = 0.5;
    let text = ron::ser::to_string_pretty(&t, Default::default()).unwrap();
    assert_eq!(ron::from_str::<Tweaks>(&text).unwrap(), t);
    // Missing fields keep their defaults; unknown ones are ignored.
    let partial: Tweaks = ron::from_str("(look: (bloom: 0.5, gone: 3.0))").unwrap();
    assert_eq!(partial, t);
}

#[test]
fn every_knob_has_a_unique_path() {
    let paths: std::collections::BTreeSet<&str> = tweak::layout().iter().map(|s| s.path.as_str()).collect();
    assert_eq!(paths.len(), tweak::layout().len());
}

#[test]
fn panel_folds_into_groups() {
    let closed = TweakPanel::default();
    assert!(lines(&closed).iter().all(|l| matches!(l, Line::Group { depth: 0, .. })));
    let open = TweakPanel { open: ["look".into()].into(), scroll: 0 };
    let knobs = lines(&open).iter().filter(|l| matches!(l, Line::Knob { .. })).count();
    // Its own knobs show; its sub-groups stay folded.
    assert_eq!(knobs, tweak::layout().iter().filter(|s| s.path.strip_prefix("look.").is_some_and(|rest| !rest.contains('.'))).count());
    let sc = Screen::new(1280.0, 720.0);
    assert!(view(&open, &sc).iter().any(|w| matches!(w, Widget::Knob { .. })));
}
