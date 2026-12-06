//! A bus's `amp=`: the summed bus is distorted, so a sine comes out with
//! harmonics it did not have, two notes distort together, and the level
//! stays near a clean bus's. A bus without it is untouched (the render
//! fingerprints elsewhere hold that).
#![cfg(feature = "render-advanced")]

use sonomorph::advanced::render_score;

fn render(bus: &str, notes: &str) -> Vec<f32> {
    let dir = std::env::temp_dir().join(format!("sono-amp-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join(format!("{}.score", bus.len() * 1000 + notes.len()));
    std::fs::write(
        &f,
        format!(
            "score 1\nlength 2\ntail 0\nbus b gain=0 {bus}\n\
             inst s synth bus=b gain=-12 wave=sine attack=0.001 sustain=1 release=0.01\n{notes}"
        ),
    )
    .unwrap();
    let r = render_score(f.to_str().unwrap(), Some(48_000)).unwrap();
    r.frames().chunks(2).map(|c| c[0]).collect()
}

/// The amplitude of one frequency (Goertzel), over a steady stretch.
fn level(x: &[f32], hz: f32) -> f32 {
    let w = 2.0 * std::f32::consts::PI * hz / 48_000.0;
    let (mut s1, mut s2) = (0.0f32, 0.0f32);
    for &v in x {
        let s = v + 2.0 * w.cos() * s1 - s2;
        s2 = s1;
        s1 = s;
    }
    (s1 * s1 + s2 * s2 - 2.0 * w.cos() * s1 * s2).sqrt() / x.len() as f32
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
}

#[test]
fn an_amp_adds_harmonics_and_keeps_the_level() {
    let note = "note 0 2 s 57 100\n"; // A3, 220 Hz
    let clean = render("", note);
    let amp = render("amp=0.8", note);
    let (c, a) = (&clean[12_000..36_000], &amp[12_000..36_000]);
    for h in [2.0, 3.0] {
        assert!(
            level(a, 220.0 * h) > 20.0 * level(c, 220.0 * h) + 1e-4,
            "harmonic {h}: amp {} clean {}",
            level(a, 220.0 * h),
            level(c, 220.0 * h)
        );
    }
    let ratio = 20.0 * (rms(a) / rms(c)).log10();
    assert!(ratio.abs() < 12.0, "amp level {ratio:.1} dB from clean");
    assert!(amp.iter().all(|v| v.abs() < 1.0), "amp clips");
}

#[test]
fn an_amp_distorts_a_chord_as_one_signal() {
    // A3 and E3 (220 and 164.8 Hz): through an amp they beat against
    // each other, so their difference tone appears; a clean bus is
    // linear and has none.
    let chord = "note 0 2 s 57 100\nnote 0 2 s 52 100\n";
    let clean = render("", chord);
    let amp = render("amp=0.8", chord);
    let d = 220.0 - 164.81;
    let (c, a) = (&clean[12_000..36_000], &amp[12_000..36_000]);
    assert!(
        level(a, d) > 10.0 * level(c, d) + 1e-4,
        "no intermodulation: {} vs {}",
        level(a, d),
        level(c, d)
    );
}

#[test]
fn an_amp_out_of_range_is_refused() {
    let dir = std::env::temp_dir().join(format!("sono-amp-bad-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("bad.score");
    std::fs::write(&f, "score 1\nlength 1\nbus b amp=2\n").unwrap();
    assert!(render_score(f.to_str().unwrap(), Some(48_000)).is_err());
}
