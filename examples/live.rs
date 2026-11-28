//! Plays the studio live on the default audio device: eight bars of a
//! groove, every note sent as it is due, while a filter opens under it.
//! Nothing is rendered ahead; this is the engine as an instrument.
//!
//! ```text
//! cargo run --release --example live --features render-advanced,output
//! cargo run --release --example live --features render-advanced,output -- --record take.wav
//! cargo run --release --example live --features render-advanced,output -- my_rig.score
//! ```
//!
//! `--record` also writes what the studio rendered to a 32-bit float WAV.
//! That is the engine's output, not the sound card's: a dropout the device
//! made is not in it. `live_offline` renders the same eight bars with no
//! device at all; the two files should be the same music.
//!
//! A rig of your own needs the instruments in `shared/groove.rs`'s `NAMES`.

#[path = "shared/groove.rs"]
mod groove;

use std::process::ExitCode;
use std::time::{Duration, Instant};

use sonomorph::advanced::{LiveOutput, Target, TargetKind};

fn main() -> ExitCode {
    let mut record = None;
    let mut path = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/rig.score").to_owned();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--record" {
            let Some(file) = args.next() else {
                eprintln!("usage: live [--record <out.wav>] [rig.score]");
                return ExitCode::from(2);
            };
            record = Some(file);
        } else {
            path = arg;
        }
    }
    // A tap of 30 seconds of blocks: far more than is ever waiting, since
    // it is drained every sixteenth.
    let opened = LiveOutput::open_tapped(&path, 1024, 45_000);
    let (rig, mut tap) = match opened {
        Ok(opened) => opened,
        Err(err) => {
            eprintln!("{path}: {err}");
            return ExitCode::FAILURE;
        }
    };
    let band = groove::Band::find(|name| match rig.find(TargetKind::Instrument, name) {
        Some(Target::Instrument(index)) => Some(index),
        _ => None,
    });
    let band = match band {
        Ok(band) => band,
        Err(name) => {
            eprintln!("{path}: the rig has no instrument `{name}`");
            return ExitCode::FAILURE;
        }
    };
    println!(
        "playing {path} at {} Hz: {} bars at {} BPM, every note live",
        rig.sample_rate(),
        groove::BARS,
        groove::BPM
    );

    let step = Duration::from_secs_f64(60.0 / groove::BPM / 4.0);
    let start = Instant::now() + Duration::from_millis(100);
    let mut dropped = 0_u32;
    let mut held = groove::Held::new();
    let mut take = Vec::new();
    for at in 0..=groove::STEPS {
        let due = start + step * at;
        std::thread::sleep(due.saturating_duration_since(Instant::now()));
        groove::step(&band, at, &mut held, &mut |event| {
            if rig.send(event).is_err() {
                dropped += 1;
            }
        });
        tap.drain(&mut take);
    }
    // Let the reverbs and echoes finish.
    let end = Instant::now() + Duration::from_secs_f64(groove::TAIL_SECS);
    while Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
        tap.drain(&mut take);
    }
    if dropped > 0 {
        eprintln!("{dropped} events did not fit the queue");
    }
    if let Some(file) = record {
        if tap.dropped() > 0 {
            eprintln!("{} blocks are missing from the recording", tap.dropped());
        }
        match groove::write_wav(&file, rig.sample_rate(), &take) {
            Ok(()) => println!(
                "recorded {:.1} s to {file}",
                take.len() as f64 / 2.0 / f64::from(rig.sample_rate())
            ),
            Err(err) => {
                eprintln!("{file}: {err}");
                return ExitCode::FAILURE;
            }
        }
    }
    ExitCode::SUCCESS
}
