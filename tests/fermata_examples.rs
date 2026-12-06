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
