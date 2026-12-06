//! wave=pluck (a Karplus-Strong string), pick= (a burst of noise at the
//! start of a note) and a bus's cab= (a guitar cabinet): the string is in
//! tune, rings and dies away, follows a pitch ramp (a bend), and the
//! render is the same every time.
#![cfg(feature = "render-advanced")]

use sonomorph::advanced::render_score;

const RATE: f32 = 48_000.0;

fn render(body: &str) -> Vec<f32> {
    let dir = std::env::temp_dir().join(format!("sono-pluck-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join(format!(
        "{:x}.score",
        body.len() * 7919 + body.bytes().map(u32::from).sum::<u32>() as usize
    ));
    std::fs::write(&f, format!("score 1\nlength 4\ntail 0\n{body}")).unwrap();
    let r = render_score(f.to_str().unwrap(), Some(RATE as u32)).unwrap_or_else(|e| panic!("{e}"));
    r.frames().chunks(2).map(|c| c[0]).collect()
}

/// The frequency of a steady stretch, by counting rising zero crossings
/// with linear interpolation between samples.
fn frequency(x: &[f32]) -> f32 {
    let mut first = None;
    let mut last = 0.0f32;
    let mut count = 0;
    for i in 1..x.len() {
        if x[i - 1] < 0.0 && x[i] >= 0.0 {
            let t = (i - 1) as f32 + x[i - 1] / (x[i - 1] - x[i]);
            if first.is_none() {
                first = Some(t);
            } else {
                count += 1;
            }
            last = t;
        }
    }
    count as f32 * RATE / (last - first.unwrap())
}

fn cents(f: f32, reference: f32) -> f32 {
    1200.0 * (f / reference).log2()
}

/// The amplitude of one frequency (Goertzel).
fn level(x: &[f32], hz: f32) -> f32 {
    let w = 2.0 * std::f32::consts::PI * hz / RATE;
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

/// A dark string (its partials die fast) with a low-pass after it, so the
/// zero crossings are the fundamental's.
const STRING: &str = "inst g synth wave=pluck pluck_decay=6 pluck_bright=0 filter=lp cutoff=600 attack=0.001 sustain=1 release=0.05\n";

#[test]
fn a_plucked_string_is_in_tune() {
    for (note, hz) in [(45, 110.0f32), (57, 220.0), (69, 440.0)] {
        let x = render(&format!("{STRING}note 0 4 g {note} 100\n"));
        let f = frequency(&x[24_000..72_000]);
        assert!(
            cents(f, hz).abs() < 5.0,
            "MIDI {note}: {f} Hz, {:.1} cents",
            cents(f, hz)
        );
    }
}

#[test]
fn a_plucked_string_dies_away_at_its_decay_time() {
    let x = render(
        "inst g synth wave=pluck pluck_decay=1 attack=0.001 sustain=1 release=0.05\nnote 0 4 g 57 100\n",
    );
    let early = rms(&x[2_400..12_000]);
    let later = rms(&x[48_000 + 2_400..48_000 + 12_000]); // one second on
    let fall = 20.0 * (early / later).log10();
    assert!(
        (40.0..90.0).contains(&fall),
        "fell {fall:.1} dB in a second (t60 1 s)"
    );
}

#[test]
fn a_plucked_string_follows_a_bend() {
    // Two semitones up between beats 1 and 1.25 (120 bpm: 0.5 to 0.625 s).
    let x = render(&format!(
        "{STRING}note 0 4 g 57 100\nramp g.pitch 1 1.25 0 200\n"
    ));
    let before = frequency(&x[4_800..22_000]);
    let after = frequency(&x[36_000..90_000]);
    assert!(
        cents(before, 220.0).abs() < 5.0,
        "before the bend: {before} Hz"
    );
    assert!(
        cents(after, 246.94).abs() < 8.0,
        "after the bend: {after} Hz"
    );
}

#[test]
fn a_pick_adds_an_attack_and_the_render_repeats() {
    const PICKED: &str = "inst g synth wave=pluck pluck_decay=6 pluck_bright=0 filter=lp \
        cutoff=600 pick=0.8 pick_time=0.01 attack=0.001 sustain=1 release=0.05\n\
        note 0 2 g 57 100\n";
    let plain = render(&format!("{STRING}note 0 2 g 57 100\n"));
    let picked = render(PICKED);
    assert_ne!(
        plain[..480],
        picked[..480],
        "the pick changes the first 10 ms"
    );
    let again = render(PICKED);
    assert_eq!(picked, again, "a render is deterministic");
    assert!(picked.iter().all(|v| v.abs() < 1.0));
}

#[test]
fn a_cabinet_takes_off_the_fizz() {
    let saw = "inst s synth wave=saw attack=0.001 sustain=1 release=0.01\nnote 0 2 s 57 100\n";
    let open = render(&format!(
        "bus b gain=0\n{}",
        saw.replace("synth", "synth bus=b")
    ));
    let cab = render(&format!(
        "bus b gain=0 cab=4x12\n{}",
        saw.replace("synth", "synth bus=b")
    ));
    // The saw's 37th partial, 8.1 kHz: a 4x12 has fallen far by then.
    let fizz = |x: &[f32]| level(&x[12_000..36_000], 220.0 * 37.0);
    let fall = 20.0 * (fizz(&open) / fizz(&cab)).log10();
    assert!(fall > 20.0, "8 kHz down only {fall:.1} dB");
    let dir = std::env::temp_dir().join(format!("sono-cab-bad-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("bad.score");
    std::fs::write(&f, "score 1\nlength 1\nbus b cab=2x10\n").unwrap();
    assert!(render_score(f.to_str().unwrap(), Some(48_000)).is_err());
}
