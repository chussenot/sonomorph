//! A bus's `cab_ir=`: the bus is convolved with a recorded cabinet (a
//! FLAC impulse response), scaled to unit energy, ST_CONV_B (64) samples
//! late. Checked against a direct convolution, across partitions.
#![cfg(feature = "render-advanced")]

use sonomorph::advanced::render_score;
use sonomorph::advanced::score::{InputKind, Score};

const LATENCY: usize = 64;

fn dir() -> String {
    concat!(env!("CARGO_MANIFEST_DIR"), "/tests/cab_ir").to_string()
}

fn write(name: &str, bus: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("sono-cabir-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let f = d.join(name);
    std::fs::write(
        &f,
        format!(
            "score 1\nlength 2\ntail 0\nbus b gain=0 {bus}\n\
             inst s synth bus=b gain=-12 wave=saw attack=0.001 sustain=1 release=0.01\n\
             note 0 1 s 57 100\nnote 0.5 1.5 s 64 90\n"
        ),
    )
    .unwrap();
    f
}

fn left(path: &std::path::Path) -> Vec<f32> {
    let r = render_score(path.to_str().unwrap(), Some(48_000)).unwrap_or_else(|e| panic!("{e}"));
    r.frames().chunks(2).map(|c| c[0]).collect()
}

/// The decaying response the fixture holds, as the engine scales it.
fn decay_ir() -> Vec<f64> {
    let h: Vec<f64> = (0..5000)
        .map(|i| 0.9 * (-(i as f64) / 800.0).exp() * (i as f64 * 0.37).sin())
        .collect();
    let e = h.iter().map(|v| v * v).sum::<f64>().sqrt();
    h.iter().map(|v| v / e).collect()
}

#[test]
fn a_click_response_is_a_delay_of_one_partition() {
    let dry = left(&write("dry.score", ""));
    let wet = left(&write(
        "click.score",
        &format!("cab_ir={}/click.flac", dir()),
    ));
    assert!(wet[..LATENCY].iter().all(|v| *v == 0.0));
    let err = dry[..dry.len() - LATENCY]
        .iter()
        .zip(&wet[LATENCY..])
        .map(|(d, w)| (d - w).abs())
        .fold(0.0f32, f32::max);
    assert!(err < 1e-5, "max error {err}");
}

#[test]
fn a_long_response_matches_a_direct_convolution() {
    let dry = left(&write("dry2.score", ""));
    let wet = left(&write(
        "decay.score",
        &format!("cab_ir={}/decay.flac", dir()),
    ));
    let h = decay_ir();
    let peak = dry.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    // Every 997th sample over the first second, past the response's length.
    for n in (6_000..48_000).step_by(997) {
        let want: f64 = h
            .iter()
            .enumerate()
            .filter(|(k, _)| *k <= n)
            .map(|(k, hk)| hk * dry[n - k] as f64)
            .sum();
        let got = wet[n + LATENCY] as f64;
        assert!(
            (got - want).abs() < 1e-4 * peak as f64,
            "sample {n}: {got} vs {want}"
        );
    }
}

#[test]
fn the_response_is_an_input_and_a_missing_one_is_an_error() {
    let f = write("view.score", &format!("cab_ir={}/decay.flac", dir()));
    let score = Score::open(&f).unwrap();
    assert!(score
        .inputs()
        .iter()
        .any(|i| i.kind == InputKind::ImpulseResponse && i.path.ends_with("decay.flac")));
    let bad = write("missing.score", "cab_ir=nowhere.flac");
    assert!(render_score(bad.to_str().unwrap(), Some(48_000)).is_err());
}
