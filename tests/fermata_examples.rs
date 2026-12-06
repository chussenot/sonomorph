//! The scores under `examples/fermata/` were sampled from a symbolic-music
//! model and written by `scripts/fermata2score.py` (`docs/fermata.md`).
//! They play the library's palettes, so they are rendered here: a change
//! to an instrument's name or to the parser shows up as a failure.

use sonomorph::advanced::render_score;

#[test]
fn the_fermata_examples_render() {
    for name in ["orchestral", "rock"] {
        let path = format!(
            "{}/examples/fermata/{name}.score",
            env!("CARGO_MANIFEST_DIR")
        );
        let render = render_score(&path, Some(22_050)).unwrap_or_else(|e| panic!("{path}: {e}"));
        assert!(
            render.frames().iter().any(|s| s.abs() > 0.01),
            "{path} renders silence"
        );
    }
}

/// The rock piece through sonosamples' recorded cabinets, where a
/// sonosamples checkout sits next to this repository (as the score
/// expects); skipped otherwise.
#[test]
fn the_rock_piece_renders_through_recorded_cabinets() {
    let root = env!("CARGO_MANIFEST_DIR");
    let cabinets = format!("{root}/../sonosamples/instruments/guitar_cabinets.inc");
    if !std::path::Path::new(&cabinets).exists() {
        eprintln!("no sonosamples next to this repository: rock_cabinets not checked");
        return;
    }
    let path = format!("{root}/examples/fermata/rock_cabinets.score");
    let render = render_score(&path, Some(48_000)).unwrap_or_else(|e| panic!("{path}: {e}"));
    let peak = render.frames().iter().fold(0.0f32, |m, s| m.max(s.abs()));
    assert!(peak > 0.01 && peak < 1.0, "{path}: peak {peak}");
}
