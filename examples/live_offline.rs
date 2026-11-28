//! The eight bars of the `live` example, played into a file instead of a
//! sound card: the same events, at their exact frames, through the same
//! player. No audio device and no clock, so it runs anywhere and renders
//! the same file every time.
//!
//! ```text
//! cargo run --release --example live_offline --features render-advanced -- groove.wav
//! cargo run --release --example live_offline --features render-advanced -- groove.wav my_rig.score
//! ```
//!
//! Compare it with `live --record`: the notes there arrive when a sleeping
//! thread wakes, here on the grid.

#[path = "shared/groove.rs"]
mod groove;

use std::process::ExitCode;

use sonomorph::advanced::{live, Studio, Target, TargetKind};

const RATE: u32 = 48_000;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let Some(out) = args.next() else {
        eprintln!("usage: live_offline <out.wav> [rig.score]");
        return ExitCode::from(2);
    };
    let path = args
        .next()
        .unwrap_or_else(|| concat!(env!("CARGO_MANIFEST_DIR"), "/examples/rig.score").to_owned());
    let studio = match Studio::open_live(&path, Some(RATE)) {
        Ok(studio) => studio,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::FAILURE;
        }
    };
    let band = groove::Band::find(|name| match studio.find(TargetKind::Instrument, name) {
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
    let (control, mut player) = live(studio, 1024);

    let frames_a_step = f64::from(RATE) * 60.0 / groove::BPM / 4.0;
    let mut take: Vec<f32> = Vec::new();
    let mut held = groove::Held::new();
    let mut refused = 0_u32;
    for at in 0..=groove::STEPS {
        groove::step(&band, at, &mut held, &mut |event| {
            if control.send(event).is_err() {
                refused += 1;
            }
        });
        // Render up to where the next step falls, to the frame.
        let until = if at == groove::STEPS {
            take.len() / 2 + (groove::TAIL_SECS * f64::from(RATE)) as usize
        } else {
            (f64::from(at + 1) * frames_a_step).round() as usize
        };
        let from = take.len();
        take.resize(until * 2, 0.0);
        player.render(&mut take[from..], 2);
    }
    if refused > 0 || player.refused() > 0 {
        eprintln!(
            "{refused} events did not fit the queue, {} were refused by the studio",
            player.refused()
        );
    }
    match groove::write_wav(&out, RATE, &take) {
        Ok(()) => {
            println!(
                "{out}: {:.1} s at {RATE} Hz",
                take.len() as f64 / 2.0 / f64::from(RATE)
            );
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("{out}: {err}");
            ExitCode::FAILURE
        }
    }
}
