//! The sampled palettes of the sonosamples repository (keys, mallets,
//! woodwinds, drums, hand percussion, soloists, electric keys, reeds,
//! world): every instrument parses, sounds, and stays under full scale.
//! Runs only where SONOSAMPLES names a checkout (with its LFS files
//! pulled); skipped otherwise, so CI without the samples still passes.
#![cfg(feature = "render-advanced")]

use sonomorph::advanced::{render_score, Score};

const PALETTES: [&str; 9] = [
    "keys",
    "mallets",
    "woodwinds",
    "drums",
    "hand_percussion",
    "soloists",
    "electric_keys",
    "reeds",
    "world",
];

/// The middle key an instrument's map covers, read from its regions.
fn middle_key(sfz: &std::path::Path) -> u8 {
    let text = std::fs::read_to_string(sfz).unwrap_or_default();
    let keys: Vec<u8> = text
        .split_whitespace()
        .filter_map(|t| {
            t.strip_prefix("pitch_keycenter=")
                .or_else(|| t.strip_prefix("key="))
        })
        .filter_map(|v| v.parse().ok())
        .collect();
    if keys.is_empty() {
        60
    } else {
        keys[keys.len() / 2]
    }
}

#[test]
fn every_sampled_palette_instrument_sounds_without_clipping() {
    let Ok(root) = std::env::var("SONOSAMPLES") else {
        eprintln!("SONOSAMPLES unset: sampled palettes not checked");
        return;
    };
    let desk = concat!(env!("CARGO_MANIFEST_DIR"), "/library/instruments/desk.inc");
    let dir = std::env::temp_dir().join(format!("sono-sampled-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for p in PALETTES {
        let inc = format!("{root}/instruments/{p}.inc");
        let head = format!("score 1\nlength 4\ntail 1\ninclude {desk}\ninclude {inc}\n");
        let view = dir.join(format!("{p}_view.score"));
        std::fs::write(&view, &head).unwrap();
        let names: Vec<String> = Score::open(view)
            .unwrap_or_else(|e| panic!("{p}: {e}"))
            .instruments()
            .iter()
            .map(|i| i.name.clone())
            .collect();
        assert!(!names.is_empty(), "{p}: no instruments");
        let text = std::fs::read_to_string(&inc).unwrap();
        for name in names {
            // The sfz this instrument plays, for a key it maps.
            let key = text
                .lines()
                .find(|l| {
                    l.starts_with("inst ") && l.split_whitespace().nth(1) == Some(name.as_str())
                })
                .and_then(|l| l.split_whitespace().find_map(|t| t.strip_prefix("sfz=")))
                .map(|s| middle_key(&std::path::Path::new(&root).join("instruments").join(s)))
                .unwrap_or(36);
            let f = dir.join(format!("{p}_{name}.score"));
            std::fs::write(
                &f,
                format!("{head}note 0 1 {name} {key} 110\nnote 1.5 1 {name} {key} 70\n"),
            )
            .unwrap();
            let r = render_score(f.to_str().unwrap(), Some(48_000))
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            let fr = r.frames();
            let peak = fr.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            let rms = (fr.iter().map(|v| v * v).sum::<f32>() / fr.len() as f32).sqrt();
            eprintln!(
                "{p:16} {name:18} key {key:3} peak {:6.1} dB rms {:6.1} dB",
                20.0 * peak.log10(),
                20.0 * rms.log10()
            );
            assert!(peak > 0.003, "{p}/{name} is silent: peak {peak}");
            assert!(peak < 1.0, "{p}/{name} clips: peak {peak}");
        }
    }
}

/// guitar_cabinets.inc re-voices guitars.inc's amp bus with a recorded
/// cabinet: the power chord still sounds, stays under full scale, and is
/// no longer the modelled cabinet's.
#[test]
fn the_recorded_cabinet_re_voices_the_guitars() {
    let Ok(root) = std::env::var("SONOSAMPLES") else {
        eprintln!("SONOSAMPLES unset: recorded cabinets not checked");
        return;
    };
    let lib = concat!(env!("CARGO_MANIFEST_DIR"), "/library/instruments");
    let dir = std::env::temp_dir().join(format!("sono-cabinets-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let render = |name: &str, extra: &str| {
        let f = dir.join(format!("{name}.score"));
        std::fs::write(
            &f,
            format!(
                "score 1\nlength 2\ntail 0.5\ninclude {lib}/desk.inc\ninclude {lib}/guitars.inc\n\
                 {extra}note 0 2 gtr_power 40 110\nnote 0 2 gtr_power 47 100\n"
            ),
        )
        .unwrap();
        render_score(f.to_str().unwrap(), Some(48_000))
            .unwrap_or_else(|e| panic!("{name}: {e}"))
            .frames()
            .to_vec()
    };
    let model = render("model", "");
    let ir = render(
        "ir",
        &format!("include {root}/instruments/guitar_cabinets.inc\n"),
    );
    let peak = ir.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(peak > 0.01, "silent: peak {peak}");
    assert!(peak < 1.0, "clips: peak {peak}");
    assert_ne!(model, ir, "the recorded cabinet changed nothing");
}
