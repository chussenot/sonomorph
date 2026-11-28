//! Plays the studio live on the default audio device: eight bars of a
//! groove, every note sent as it is due, while a filter opens under it.
//! Nothing is rendered ahead; this is the engine as an instrument.
//!
//! ```text
//! cargo run --release --example live --features render-advanced,output
//! cargo run --release --example live --features render-advanced,output -- my_rig.score
//! ```
//!
//! A rig of your own needs the instruments this plays: `kit_kick`,
//! `kit_hat`, `kit_snare`, `kit_snare_wires`, `band_bass`, `synth_sequence`.

use std::process::ExitCode;
use std::time::{Duration, Instant};

use sonomorph::advanced::{LiveEvent, LiveOutput, Param, Target, TargetKind};

const BPM: f64 = 114.0;
const BARS: u32 = 8;

/// The bass line, a bar of sixteenths each: (step, MIDI note, steps held).
const BASS: [&[(u32, f32, u32)]; 4] = [
    &[
        (0, 29.0, 3),
        (3, 41.0, 1),
        (4, 29.0, 2),
        (6, 41.0, 2),
        (8, 29.0, 2),
        (11, 41.0, 1),
        (12, 41.0, 2),
        (14, 36.0, 2),
    ],
    &[
        (0, 38.0, 3),
        (3, 50.0, 1),
        (4, 38.0, 2),
        (6, 50.0, 2),
        (8, 38.0, 2),
        (11, 50.0, 1),
        (12, 45.0, 2),
        (14, 36.0, 2),
    ],
    &[
        (0, 34.0, 3),
        (3, 46.0, 1),
        (4, 34.0, 2),
        (6, 46.0, 2),
        (8, 34.0, 2),
        (11, 46.0, 1),
        (12, 41.0, 2),
        (14, 35.0, 2),
    ],
    &[
        (0, 36.0, 3),
        (3, 48.0, 1),
        (4, 36.0, 2),
        (6, 48.0, 2),
        (8, 36.0, 2),
        (11, 48.0, 1),
        (12, 43.0, 2),
        (14, 40.0, 2),
    ],
];
/// The sequence's notes over each bar's chord: F, Dm, Bb, C.
const ARP: [[f32; 4]; 4] = [
    [65.0, 69.0, 72.0, 76.0],
    [62.0, 65.0, 69.0, 72.0],
    [58.0, 62.0, 65.0, 69.0],
    [60.0, 64.0, 67.0, 70.0],
];

fn main() -> ExitCode {
    let path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| concat!(env!("CARGO_MANIFEST_DIR"), "/examples/rig.score").to_owned());
    let rig = match LiveOutput::open(&path, 1024) {
        Ok(rig) => rig,
        Err(err) => {
            eprintln!("{path}: {err}");
            return ExitCode::FAILURE;
        }
    };
    let inst = |name: &str| match rig.find(TargetKind::Instrument, name) {
        Some(Target::Instrument(index)) => Ok(index),
        _ => Err(format!("{path}: the rig has no instrument `{name}`")),
    };
    let names = [
        "kit_kick",
        "kit_hat",
        "kit_snare",
        "kit_snare_wires",
        "band_bass",
        "synth_sequence",
    ];
    let found: Result<Vec<u8>, String> = names.iter().map(|name| inst(name)).collect();
    let [kick, hat, snare, wires, bass, seq] = match found.as_deref() {
        Ok(&[a, b, c, d, e, f]) => [a, b, c, d, e, f],
        Ok(_) => unreachable!("six names, six instruments"),
        Err(why) => {
            eprintln!("{why}");
            return ExitCode::FAILURE;
        }
    };
    println!(
        "playing {path} at {} Hz: {BARS} bars at {BPM} BPM, every note live",
        rig.sample_rate()
    );

    let step = Duration::from_secs_f64(60.0 / BPM / 4.0);
    let start = Instant::now() + Duration::from_millis(100);
    let mut dropped = 0_u32;
    let mut send = |event: LiveEvent| {
        if rig.send(event).is_err() {
            dropped += 1;
        }
    };
    // Notes to release, as (the step they end on, instrument, pitch).
    let mut held: Vec<(u32, u8, f32)> = Vec::new();
    let steps = BARS * 16;
    for at in 0..=steps {
        let due = start + step * at;
        std::thread::sleep(due.saturating_duration_since(Instant::now()));
        held.retain(|&(end, instrument, pitch)| {
            if end <= at {
                send(LiveEvent::NoteOff { instrument, pitch });
            }
            end > at
        });
        if at == steps {
            break;
        }
        let (bar, s) = ((at / 16) as usize, at % 16);
        let mut note = |instrument: u8, pitch: f32, velocity: u8, length: u32| {
            send(LiveEvent::NoteOn {
                instrument,
                pitch,
                velocity,
            });
            held.push((at + length, instrument, pitch));
        };
        // Drums: four on the floor, hats off the beat, a backbeat from bar 3.
        if s % 4 == 0 {
            note(kick, 33.0, 120, 1);
        }
        if s % 4 == 2 {
            note(hat, 60.0, 90, 1);
        }
        if bar >= 2 && (s == 4 || s == 12) {
            note(snare, 55.0, 108, 1);
            note(wires, 60.0, 108, 1);
        }
        // Bass from bar 2, the sequence from bar 3.
        if bar >= 1 {
            for &(_, pitch, length) in BASS[bar % 4].iter().filter(|n| n.0 == s) {
                note(bass, pitch, 108, length);
            }
        }
        if bar >= 2 {
            let chord = ARP[bar % 4];
            let velocity = if matches!(s, 0 | 3 | 6 | 8 | 11 | 14) {
                104
            } else {
                78
            };
            note(
                seq,
                chord[[0, 1, 2, 3, 2, 1, 2, 3][(s % 8) as usize]],
                velocity,
                1,
            );
        }
        // The hand on the filter: the sequence opens two octaves by the end,
        // and the bass a little with it. One move a step; the studio
        // smooths between them.
        let turn = at as f32 / steps as f32;
        send(LiveEvent::Set {
            target: Target::Instrument(seq),
            param: Param::Cutoff,
            value: -1.0 + 3.0 * turn,
        });
        send(LiveEvent::Set {
            target: Target::Instrument(bass),
            param: Param::Cutoff,
            value: turn,
        });
    }
    send(LiveEvent::AllNotesOff);
    // Let the reverbs and echoes finish.
    std::thread::sleep(Duration::from_secs(3));
    if dropped > 0 {
        eprintln!("{dropped} events did not fit the queue");
    }
    ExitCode::SUCCESS
}
