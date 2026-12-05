//! Checks on the studio (`engine/advanced/`), made on what it actually
//! renders, as `probes.rs` does for chip8: each `tests/studio_probes/*.score`
//! exercises one property, and each test here measures it. These check what
//! can be measured (pitch, layers, loops, decay, seating, ceiling, seams,
//! sidechain); whether the result is music is for ears, not tests. Ported
//! from BRYX (`src/audio/studio_probes.rs`).

use sonomorph::advanced::render_score;
use std::f64::consts::PI;

const RATE: f64 = 48_000.0;

/// A probe's frames, `[left, right]`, rendered at 48 kHz.
fn probe(name: &str) -> Vec<[f64; 2]> {
    let path = format!(
        "{}/tests/studio_probes/{name}.score",
        env!("CARGO_MANIFEST_DIR")
    );
    let render = render_score(&path, Some(RATE as u32)).unwrap_or_else(|e| panic!("{name}: {e}"));
    render
        .frames()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|[l, r]| [f64::from(*l), f64::from(*r)])
        .collect()
}

/// Seconds `from..to` of a probe, as one channel (`Some(0)` left,
/// `Some(1)` right) or the mid (`None`).
fn span(x: &[[f64; 2]], from: f64, to: f64, channel: Option<usize>) -> Vec<f64> {
    let a = (from * RATE) as usize;
    let b = ((to * RATE) as usize).min(x.len());
    x[a..b]
        .iter()
        .map(|f| channel.map_or((f[0] + f[1]) * 0.5, |c| f[c]))
        .collect()
}

fn rms(x: &[f64]) -> f64 {
    (x.iter().map(|v| v * v).sum::<f64>() / x.len().max(1) as f64).sqrt()
}

fn db(v: f64) -> f64 {
    20.0 * v.max(1e-12).log10()
}

/// How much of a signal is in its fastest changes: rises as it brightens.
fn brightness(x: &[f64]) -> f64 {
    let diff: Vec<f64> = x.windows(2).map(|w| w[1] - w[0]).collect();
    rms(&diff) / rms(x)
}

/// The fundamental of `x` in Hz, 50..2000 Hz: the strongest
/// autocorrelation lag, refined by a parabola through its neighbours.
fn pitch(x: &[f64]) -> f64 {
    let (lo, hi) = ((RATE / 2_000.0) as usize, (RATE / 50.0) as usize);
    let ac = |lag: usize| -> f64 { x.iter().zip(&x[lag..]).map(|(a, b)| a * b).sum() };
    let best = (lo..hi).max_by(|&a, &b| ac(a).total_cmp(&ac(b))).unwrap();
    let (a, b, c) = (ac(best - 1), ac(best), ac(best + 1));
    let shift = 0.5 * (a - c) / (a - 2.0 * b + c);
    RATE / (best as f64 + shift)
}

fn cents(hz: f64, reference: f64) -> f64 {
    1_200.0 * (hz / reference).log2()
}

/// A band-pass (RBJ, constant peak gain) at `hz`.
fn band(x: &[f64], hz: f64, q: f64) -> Vec<f64> {
    let w = std::f64::consts::TAU * hz / RATE;
    let alpha = w.sin() / (2.0 * q);
    let (a0, a1, a2) = (1.0 + alpha, -2.0 * w.cos(), 1.0 - alpha);
    let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
    x.iter()
        .map(|&v| {
            let y = (alpha * v - alpha * x2 - a1 * y1 - a2 * y2) / a0;
            (x2, x1, y2, y1) = (x1, v, y1, y);
            y
        })
        .collect()
}

/// RT60 from the Schroeder integral's fall from -5 to -35 dB (T30).
fn rt60(x: &[f64]) -> f64 {
    let mut energy: Vec<f64> = x.iter().map(|v| v * v).collect();
    for i in (0..energy.len() - 1).rev() {
        energy[i] += energy[i + 1];
    }
    let level = |i: usize| 10.0 * (energy[i] / energy[0]).log10();
    let a = (0..energy.len()).find(|&i| level(i) < -5.0).unwrap();
    let b = (a..energy.len()).find(|&i| level(i) < -35.0).unwrap();
    (b - a) as f64 / RATE * 2.0
}

#[test]
fn notes_sound_at_their_pitch() {
    let x = probe("studio_tuning");
    // A sampled violin section: its zone, keycenter and measured `tune`.
    // Players breathe, so ±15 cents; a synth sine is exact.
    let violin = cents(pitch(&span(&x, 0.5, 1.0, None)), 440.0);
    assert!(violin.abs() < 15.0, "violin A4 is {violin:+.1} cents off");
    let sine = cents(pitch(&span(&x, 2.5, 3.0, None)), 440.0);
    assert!(sine.abs() < 1.0, "sine A4 is {sine:+.2} cents off");
}

#[test]
fn velocity_picks_a_louder_and_brighter_layer() {
    let x = probe("studio_layers");
    let soft = span(&x, 0.3, 1.6, None);
    let loud = span(&x, 2.3, 3.6, None);
    let louder = db(rms(&loud)) - db(rms(&soft));
    assert!(louder > 12.0, "f over p: {louder:.1} dB");
    assert!(
        brightness(&loud) > brightness(&soft) * 1.05,
        "the f layer is the brighter recording: {:.3} vs {:.3}",
        brightness(&loud),
        brightness(&soft)
    );
}

#[test]
fn a_held_note_outlasts_its_sample_without_a_gap() {
    let x = probe("studio_loop");
    let held = span(&x, 1.0, 9.5, None);
    let windows: Vec<f64> = held.chunks(4_800).map(|w| db(rms(w))).collect();
    let mut sorted = windows.clone();
    sorted.sort_by(f64::total_cmp);
    let median = sorted[sorted.len() / 2];
    for (i, level) in windows.iter().enumerate() {
        assert!(
            (level - median).abs() < 3.0,
            "at {:.1} s the note is {:+.1} dB off its level",
            1.0 + i as f64 * 0.1,
            level - median
        );
    }
}

#[test]
fn the_hall_decays_as_its_preset_says() {
    let x = probe("studio_reverb");
    let tail = span(&x, 0.05, 6.0, None);
    // The hall preset is 2.4 s; damping shortens the top, so measure the
    // body of the band and check the top is the shorter.
    let mid = rt60(&band(&tail, 500.0, 1.41));
    assert!((mid / 2.4 - 1.0).abs() < 0.15, "RT60 at 500 Hz: {mid:.2} s");
    let top = rt60(&band(&tail, 4_000.0, 1.41));
    assert!(top < mid, "highs die first: {top:.2} s at 4 kHz");
}

#[test]
fn the_orchestra_is_seated() {
    let x = probe("studio_seating");
    let side =
        |from, to| db(rms(&span(&x, from, to, Some(0)))) - db(rms(&span(&x, from, to, Some(1))));
    let violins = side(0.3, 1.4);
    let celli = side(2.3, 3.4);
    assert!(violins > 2.0, "violins sit left: L-R {violins:+.1} dB");
    assert!(celli < -2.0, "celli sit right: L-R {celli:+.1} dB");
}

#[test]
fn the_limiter_holds_its_ceiling() {
    let x = probe("studio_limiter");
    let peak = x
        .iter()
        .flat_map(|f| f.iter())
        .fold(0.0f64, |m, v| m.max(v.abs()));
    assert!(
        db(peak) <= -0.99,
        "peak {:.3} dBFS over a -1 dB ceiling",
        db(peak)
    );
    let level = db(rms(&span(&x, 0.5, 3.5, None)));
    assert!(
        level > -16.0,
        "and the tutti is loud, not squashed away: {level:.1} dB"
    );
}

/// The true peak of a probe, in dBTP: the largest |value| on an 8x
/// oversampled copy (a 257-tap windowed sinc, independent of the
/// engine's own 4x interpolator) over both channels.
fn true_peak_db(x: &[[f64; 2]]) -> f64 {
    const OVER: usize = 8;
    const HALF: isize = 16; // frames each side
    let taps: Vec<f64> = (-HALF * OVER as isize..=HALF * OVER as isize)
        .map(|i| {
            let t = i as f64 / OVER as f64;
            let sinc = if i == 0 {
                1.0
            } else {
                (PI * t).sin() / (PI * t)
            };
            let w = 0.5 + 0.5 * (PI * i as f64 / (HALF * OVER as isize) as f64).cos();
            sinc * w
        })
        .collect();
    let mut peak = 0.0f64;
    for ch in 0..2 {
        for n in 0..x.len() {
            for p in 0..OVER {
                // the point n + p / OVER
                let mut y = 0.0;
                for k in -HALF..=HALF {
                    let i = n as isize + k;
                    if i < 0 || i >= x.len() as isize {
                        continue;
                    }
                    // tap at distance (k - p / OVER) frames
                    let ti = k * OVER as isize - p as isize + HALF * OVER as isize;
                    if ti < 0 || ti >= taps.len() as isize {
                        continue;
                    }
                    y += x[i as usize][ch] * taps[ti as usize];
                }
                peak = peak.max(y.abs());
            }
        }
    }
    db(peak)
}

#[test]
fn a_true_peak_limiter_holds_its_ceiling_between_samples_too() {
    // The same hats, claps and high lead pushed 24 dB too hot, through
    // `limit=-1` and through `limit_tp=-1`.
    let sample = probe("studio_limiter_tp_sample");
    let x = probe("studio_limiter_tp");
    let sample_tp = true_peak_db(&sample);
    assert!(
        sample_tp > -0.5,
        "the sample-peak limiter lets the peaks between samples through: {sample_tp:.3} dBTP"
    );
    let tp = true_peak_db(&x);
    assert!(
        tp <= -0.99,
        "the true-peak limiter holds them under -1 dBTP: {tp:.3} dBTP (sample-peak limiter: \
         {sample_tp:.3})"
    );
    let level = db(rms(&span(&x, 0.5, 3.5, None)));
    assert!(
        level > -20.0,
        "and the pattern is loud, not squashed away: {level:.1} dB"
    );
}

#[test]
fn a_loop_starts_inside_its_ends_tail_without_a_seam() {
    let x = probe("studio_seam");
    // Nothing plays in the first second: what sounds is the end's reverb.
    let start = db(rms(&span(&x, 0.0, 0.25, None)));
    assert!(start > -30.0, "the tail crosses the seam: {start:.1} dB");
    for c in 0..2 {
        let s: Vec<f64> = x.iter().map(|f| f[c]).collect();
        let n = s.len();
        // The curvature across the wrap (last two frames into the first)
        // against the most anywhere inside: a seam would be a spike.
        let at_seam = (s[0] - 2.0 * s[n - 1] + s[n - 2]).abs();
        let inside = s
            .windows(3)
            .map(|w| (w[2] - 2.0 * w[1] + w[0]).abs())
            .fold(0.0, f64::max);
        assert!(
            at_seam < inside * 0.5,
            "channel {c}: {at_seam:.5} at the seam, {inside:.5} at most inside"
        );
    }
}

#[test]
fn a_keyed_compressor_ducks_the_pad_on_each_kick() {
    let x = probe("studio_sidechain");
    // The kick is low; differencing keeps the pad's saw and drops it.
    let pad = |from, to| {
        let s = span(&x, from, to, None);
        let d: Vec<f64> = s.windows(2).map(|w| w[1] - w[0]).collect();
        db(rms(&d))
    };
    for kick in [1.0, 2.0, 3.0] {
        let before = pad(kick - 0.15, kick - 0.01);
        let under = pad(kick + 0.02, kick + 0.08);
        let after = pad(kick + 0.8, kick + 0.98);
        assert!(
            before - under > 6.0,
            "kick at {kick} s ducks: {before:.1} -> {under:.1} dB"
        );
        assert!(
            (after - before).abs() < 3.0,
            "and the pad comes back: {after:.1} dB"
        );
    }
}

// SONOMORPH: the probes below are Sonomorph's own, not ported from BRYX.

#[test]
fn an_include_places_and_transposes_a_pattern() {
    let x = probe("studio_pattern");
    // The pattern is A4 at its beat 0 and E5 at its beat 2.
    for (at, a4, what) in [
        (0.0, 440.0, "as written"),
        (2.0, 440.0, "at=4"),
        (4.0, 220.0, "at=8 transpose=-12"),
    ] {
        let first = cents(pitch(&span(&x, at + 0.1, at + 0.4, None)), a4);
        assert!(first.abs() < 1.0, "{what}: first note {first:+.2} cents");
        let second = cents(pitch(&span(&x, at + 1.1, at + 1.4, None)), a4 * 1.5);
        assert!(second.abs() < 3.0, "{what}: second note {second:+.2} cents");
        let gap = db(rms(&span(&x, at + 0.6, at + 0.95, None)));
        assert!(gap < -80.0, "{what}: {gap:.1} dB between its notes");
    }
}

#[test]
fn the_drum_machine_sounds_like_its_parts() {
    let x = probe("studio_kit");
    let kick = span(&x, 0.0, 0.25, None);
    let hat = span(&x, 1.0, 1.1, None);
    let snare = span(&x, 2.0, 2.2, None);
    let bass = span(&x, 3.3, 3.9, None);
    for (name, part) in [("kick", &kick), ("hat", &hat), ("snare", &snare)] {
        let peak = part.iter().fold(0.0_f64, |m, v| m.max(v.abs()));
        assert!(db(peak) > -30.0, "the {name} peaks at {:.1} dB", db(peak));
    }
    // Low to high: the kick is nearly all body, the hat nearly all air.
    assert!(
        brightness(&hat) > brightness(&snare) && brightness(&snare) > brightness(&kick) * 5.0,
        "kick {:.3}, snare {:.3}, hat {:.3}",
        brightness(&kick),
        brightness(&snare),
        brightness(&hat)
    );
    // The kick's sweep is over in a few tens of ms; then it rings low.
    let ring = span(&x, 0.08, 0.2, None);
    assert!(
        brightness(&ring) < 0.02,
        "the kick's tail: {:.4}",
        brightness(&ring)
    );
    // The bass plays its note: A1 is 55 Hz.
    let off = cents(pitch(&bass), 55.0);
    assert!(off.abs() < 5.0, "bass A1 is {off:+.1} cents off");
    // And the kit is done by the time the bass enters.
    let between = db(rms(&span(&x, 2.7, 2.95, None)));
    assert!(between < -45.0, "{between:.1} dB before the bass");
}

#[test]
fn a_trim_adds_to_a_declared_gain() {
    let x = probe("studio_trim");
    // Four sines a beat apart, each measured over its steady middle.
    let level = |beat: f64| db(rms(&span(&x, beat + 0.1, beat + 0.4, None)));
    let plain = level(0.0);
    // The master is declared 40 dB down and trimmed back up: an untrimmed
    // sine is well above -40 dBFS.
    assert!(
        plain > -30.0,
        "plain: {plain:.1} dBFS, as if the master trim were ignored"
    );
    for (beat, trim, what) in [
        (1.0, -6.0, "an instrument trimmed -6"),
        (2.0, -12.0, "a bus trimmed -12"),
        (3.0, -6.0, "an instrument trimmed -3 twice"),
    ] {
        let got = level(beat) - plain;
        assert!(
            (got - trim).abs() < 0.2,
            "{what}: {got:+.2} dB against plain"
        );
    }
}

#[test]
fn a_repeated_include_places_its_pattern_every_so_many_beats() {
    let x = probe("studio_repeat");
    // From beat 1 (0.5 s), the pattern every 4 beats (2 s): A4 then E5.
    for k in 0..3 {
        let at = 0.5 + 2.0 * k as f64;
        let first = cents(pitch(&span(&x, at + 0.1, at + 0.4, None)), 440.0);
        assert!(
            first.abs() < 1.0,
            "repeat {k}: first note {first:+.2} cents"
        );
        let second = cents(pitch(&span(&x, at + 1.1, at + 1.4, None)), 660.0);
        assert!(
            second.abs() < 3.0,
            "repeat {k}: second note {second:+.2} cents"
        );
        let gap = db(rms(&span(&x, at + 0.6, at + 0.95, None)));
        assert!(gap < -80.0, "repeat {k}: {gap:.1} dB between its notes");
    }
    let before = db(rms(&span(&x, 0.0, 0.45, None)));
    assert!(before < -80.0, "{before:.1} dB before the first repeat");
    let after = db(rms(&span(&x, 6.6, 6.95, None)));
    assert!(after < -80.0, "{after:.1} dB after the last");
}

#[test]
fn an_include_plays_its_pattern_on_another_instrument_at_another_velocity() {
    let x = probe("studio_subst");
    // The pattern's first note, over its steady middle, at each placement.
    let first = |beat: f64| span(&x, beat + 0.1, beat + 0.4, None);
    let sine = first(0.0);
    let softer = first(2.0);
    let louder = first(4.0);
    for (name, s) in [
        ("as written", &sine),
        ("vel=-40", &softer),
        ("vel=+60", &louder),
    ] {
        let off = cents(pitch(s), 440.0);
        assert!(off.abs() < 1.0, "{name}: {off:+.2} cents off A4");
    }
    assert!(
        brightness(&softer) > 2.0 * brightness(&sine),
        "inst=sine:square: {:.3} against the sine's {:.3}",
        brightness(&softer),
        brightness(&sine)
    );
    let drop = db(rms(&softer)) - db(rms(&louder));
    assert!(drop < -6.0, "velocity 60 against 127: {drop:+.1} dB");
    let silence = db(rms(&span(&x, 2.6, 2.95, None)));
    assert!(silence < -80.0, "{silence:.1} dB between the notes");
}

#[test]
fn a_swing_line_plays_straight_eighths_as_the_hand_writes_them() {
    let x = probe("studio_swing");
    // Straight, E5 would start at beat 0.5 (0.25 s); swung, the A4 holds
    // to beat 0.67 (0.335 s) and E5 follows. From beat 2 on, straight
    // again: E5 from beat 2.5 (1.25 s).
    for (secs, hz, what) in [
        (
            0.26,
            440.0,
            "beats 0.52 to 0.66: the on-beat A4 still holds",
        ),
        (
            0.37,
            660.0,
            "beats 0.74 to 0.88: the off-beat E5 has started",
        ),
        (
            1.30,
            660.0,
            "beats 2.6 to 2.74, straight again: E5 on the half beat",
        ),
    ] {
        let off = cents(pitch(&span(&x, secs, secs + 0.07, None)), hz);
        assert!(off.abs() < 5.0, "{what}: {off:+.1} cents");
    }

    // And to the sample what the same music written swung by hand renders.
    let hand = probe("studio_swing_hand");
    assert_eq!(x.len(), hand.len(), "lengths");
    let worst = x
        .iter()
        .zip(&hand)
        .map(|(a, b)| (a[0] - b[0]).abs().max((a[1] - b[1]).abs()))
        .fold(0.0, f64::max);
    assert!(
        worst == 0.0,
        "the swung render differs from the hand-written one by {worst:e}"
    );
}
