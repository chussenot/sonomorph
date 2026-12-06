//! The synth palettes (sfx, chip, beats, guitars, voices): every
//! instrument parses, sounds, and stays under full scale.
#![cfg(feature = "render-advanced")]

use sonomorph::advanced::{render_score, Score};

const PALETTES: [&str; 5] = ["sfx", "chip", "beats", "guitars", "voices"];

#[test]
fn every_synth_palette_instrument_sounds_without_clipping() {
    let lib = concat!(env!("CARGO_MANIFEST_DIR"), "/library/instruments");
    let dir = std::env::temp_dir().join(format!("sono-palettes-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for p in PALETTES {
        let head =
            format!("score 1\nlength 4\ntail 1\ninclude {lib}/desk.inc\ninclude {lib}/{p}.inc\n");
        let names: Vec<String> = Score::open({
            let f = dir.join(format!("{p}_view.score"));
            std::fs::write(&f, &head).unwrap();
            f
        })
        .unwrap_or_else(|e| panic!("{p}: {e}"))
        .instruments()
        .iter()
        .map(|i| i.name.clone())
        .collect();
        assert!(!names.is_empty(), "{p}: no instruments");
        for name in names {
            let f = dir.join(format!("{p}_{name}.score"));
            std::fs::write(
                &f,
                format!("{head}note 0 1 {name} C4 110\nnote 1.5 1 {name} G4 70\n"),
            )
            .unwrap();
            let r = render_score(f.to_str().unwrap(), Some(48_000))
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            let peak = r.frames().iter().fold(0.0f32, |m, v| m.max(v.abs()));
            assert!(peak > 0.003, "{p}/{name} is silent: peak {peak}");
            assert!(peak < 1.0, "{p}/{name} clips: peak {peak}");
        }
    }
    let _ = std::fs::remove_dir_all(dir);
}
