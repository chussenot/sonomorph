//! The studio played from outside (`Studio::open_live`, `advanced::live`):
//! notes sound when they are played and at their pitch, parameters move
//! without stepping, and none of it allocates where an audio callback runs.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use sonomorph::advanced::{
    live, render_score, LiveEvent, Param, QueueFull, Refused, Studio, Target, TargetKind,
    BLOCK_FRAMES,
};

/// Counts this thread's allocator calls, as `no_alloc.rs` does.
struct Counting;

thread_local! {
    static CALLS: Cell<usize> = const { Cell::new(0) };
}

// SAFETY: forwards to the system allocator; the counter is thread-local.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = CALLS.try_with(|c| c.set(c.get() + 1));
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        let _ = CALLS.try_with(|c| c.set(c.get() + 1));
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let _ = CALLS.try_with(|c| c.set(c.get() + 1));
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

const RATE: f64 = 48_000.0;
const A4: f32 = 69.0;

fn probe_path(name: &str) -> String {
    format!(
        "{}/tests/studio_probes/{name}.score",
        env!("CARGO_MANIFEST_DIR")
    )
}

fn rig() -> Studio {
    Studio::open_live(probe_path("studio_rig"), None).unwrap()
}

fn inst(studio: &Studio, name: &str) -> u8 {
    match studio.find(TargetKind::Instrument, name) {
        Some(Target::Instrument(index)) => index,
        other => panic!("{name}: {other:?}"),
    }
}

/// The next `seconds` of a studio, as the mean of its channels.
fn play(studio: &mut Studio, seconds: f64) -> Vec<f64> {
    let want = (seconds * RATE) as usize;
    let mut out = Vec::with_capacity(want + 32);
    while out.len() < want {
        let (left, right) = studio.next_block().expect("a live studio never ends");
        out.extend(
            left.iter()
                .zip(right)
                .map(|(l, r)| (f64::from(*l) + f64::from(*r)) * 0.5),
        );
    }
    out
}

fn rms(x: &[f64]) -> f64 {
    (x.iter().map(|v| v * v).sum::<f64>() / x.len().max(1) as f64).sqrt()
}

fn db(v: f64) -> f64 {
    20.0 * v.max(1e-12).log10()
}

fn brightness(x: &[f64]) -> f64 {
    let diff: Vec<f64> = x.windows(2).map(|w| w[1] - w[0]).collect();
    rms(&diff) / rms(x)
}

/// The fundamental in Hz, 50..2000 Hz, by autocorrelation.
fn pitch(x: &[f64]) -> f64 {
    let (lo, hi) = ((RATE / 2_000.0) as usize, (RATE / 50.0) as usize);
    let ac = |lag: usize| -> f64 { x.iter().zip(&x[lag..]).map(|(a, b)| a * b).sum() };
    let best = (lo..hi).max_by(|&a, &b| ac(a).total_cmp(&ac(b))).unwrap();
    let (a, b, c) = (ac(best - 1), ac(best), ac(best + 1));
    RATE / (best as f64 + 0.5 * (a - c) / (a - 2.0 * b + c))
}

fn cents(hz: f64, reference: f64) -> f64 {
    1_200.0 * (hz / reference).log2()
}

#[test]
fn a_rig_is_silent_until_played_and_a_note_sounds_at_once_at_its_pitch() {
    let mut studio = rig();
    assert!(studio.is_live());
    assert_eq!(
        studio.names(TargetKind::Instrument),
        ["sine", "saw", "mono", "violin", "wet"]
    );
    assert_eq!(studio.names(TargetKind::Bus), ["keys"]);
    assert_eq!(studio.lead_in(), 0, "no limiter in the rig: no latency");
    assert_eq!(rms(&play(&mut studio, 0.1)), 0.0);

    let sine = inst(&studio, "sine");
    studio.note_on(sine, A4, 100).unwrap();
    let note = play(&mut studio, 0.5);
    // It starts in the very next block: within a millisecond.
    assert!(note[..48].iter().any(|v| v.abs() > 1e-4), "silent at first");
    let off = cents(pitch(&note[4_800..]), 440.0);
    assert!(off.abs() < 1.0, "A4 is {off:+.2} cents off");

    assert_eq!(studio.note_off(sine, A4), 1);
    assert_eq!(studio.note_off(sine, A4), 0, "already released");
    let tail = play(&mut studio, 0.3);
    assert!(db(rms(&tail[9_600..])) < -100.0, "it stops");
}

#[test]
fn a_studio_counts_the_voices_it_sounds_without_allocating() {
    let mut studio = rig();
    assert_eq!(studio.active_voices(), 0, "a silent rig");
    let sine = inst(&studio, "sine");
    let violin = inst(&studio, "violin");
    let before = CALLS.with(Cell::get);
    // One voice per note, on a synth and on a sampled instrument alike.
    studio.note_on(sine, A4, 100).unwrap();
    assert_eq!(studio.active_voices(), 1);
    studio.note_on(sine, A4 + 7.0, 100).unwrap();
    assert_eq!(studio.active_voices(), 2);
    studio.note_on(violin, A4, 100).unwrap();
    assert_eq!(studio.active_voices(), 3);
    // Held notes stay counted as blocks go by.
    for _ in 0..10 {
        studio.next_block();
    }
    assert_eq!(studio.active_voices(), 3);
    // A release is still a voice until it has faded; then it is free.
    studio.all_notes_off();
    assert_eq!(studio.active_voices(), 3, "releasing, so still sounding");
    assert_eq!(CALLS.with(Cell::get) - before, 0, "allocator calls");
    // The rig's longest release is the violin's 0.2 s.
    play(&mut studio, 0.5);
    assert_eq!(studio.active_voices(), 0, "every release is over");
}

#[test]
fn chords_are_notes_released_one_by_one() {
    let mut studio = rig();
    let sine = inst(&studio, "sine");
    for key in [A4, A4 + 7.0] {
        studio.note_on(sine, key, 100).unwrap();
    }
    let both = rms(&play(&mut studio, 0.3)[4_800..]);
    assert_eq!(studio.note_off(sine, A4), 1);
    let one = play(&mut studio, 0.3);
    let fifth = cents(pitch(&one[4_800..]), 440.0 * 2f64.powf(7.0 / 12.0));
    assert!(fifth.abs() < 1.0, "the fifth is left: {fifth:+.2} cents");
    assert!(rms(&one[4_800..]) < both * 0.8);
    studio.all_notes_off();
    assert!(db(rms(&play(&mut studio, 0.3)[9_600..])) < -100.0);
}

#[test]
fn a_mono_instrument_glides_and_answers_to_its_last_pitch() {
    let mut studio = rig();
    let mono = inst(&studio, "mono");
    studio.note_on(mono, A4, 100).unwrap();
    play(&mut studio, 0.2);
    studio.note_on(mono, A4 + 12.0, 100).unwrap();
    let after = play(&mut studio, 0.4);
    let level = rms(&after[9_600..]);
    let off = cents(pitch(&after[9_600..]), 880.0);
    assert!(off.abs() < 1.0, "one voice, an octave up: {off:+.2} cents");
    assert_eq!(studio.note_off(mono, A4), 0, "it left A4 behind");
    assert!((rms(&play(&mut studio, 0.1)) / level - 1.0).abs() < 0.05);
    assert_eq!(studio.note_off(mono, A4 + 12.0), 1);
    assert!(db(rms(&play(&mut studio, 0.3)[9_600..])) < -100.0);
}

#[test]
fn parameters_move_what_they_name() {
    let mut studio = rig();
    let saw = inst(&studio, "saw");
    studio.note_on(saw, A4 - 12.0, 100).unwrap();
    let before = play(&mut studio, 0.4)[4_800..].to_vec();

    // Cutoff, in octaves: the filter opens and the saw brightens.
    studio
        .set(Target::Instrument(saw), Param::Cutoff, 3.0)
        .unwrap();
    let open = play(&mut studio, 0.4)[4_800..].to_vec();
    assert!(
        brightness(&open) > brightness(&before) * 2.0,
        "{:.3} vs {:.3}",
        brightness(&open),
        brightness(&before)
    );

    // Pitch, in cents.
    studio
        .set(Target::Instrument(saw), Param::Pitch, 1_200.0)
        .unwrap();
    let up = play(&mut studio, 0.4)[4_800..].to_vec();
    let off = cents(pitch(&up), 440.0);
    assert!(off.abs() < 2.0, "an octave up: {off:+.2} cents");

    // Gain, in dB: on the instrument, its bus and the master alike.
    let bus = studio.find(TargetKind::Bus, "keys").unwrap();
    for target in [Target::Instrument(saw), bus, Target::Master] {
        let was = db(rms(&play(&mut studio, 0.2)[4_800..]));
        studio.set(target, Param::Gain, -12.0).unwrap();
        let now = db(rms(&play(&mut studio, 0.3)[9_600..]));
        assert!(
            (was - now - 12.0).abs() < 0.3,
            "{target:?}: {:.2} dB",
            was - now
        );
        studio.set(target, Param::Gain, 0.0).unwrap();
        play(&mut studio, 0.2);
    }
}

/// The next `seconds` of a studio, each channel.
fn play_stereo(studio: &mut Studio, seconds: f64) -> (Vec<f64>, Vec<f64>) {
    let want = (seconds * RATE) as usize;
    let (mut l, mut r) = (Vec::new(), Vec::new());
    while l.len() < want {
        let (left, right) = studio.next_block().unwrap();
        l.extend(left.iter().map(|v| f64::from(*v)));
        r.extend(right.iter().map(|v| f64::from(*v)));
    }
    (l, r)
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

fn max_step(x: &[f64]) -> f64 {
    x.windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0, f64::max)
}

#[test]
fn pan_moves_a_held_note_across_without_a_step() {
    let mut studio = rig();
    let sine = inst(&studio, "sine");
    let target = Target::Instrument(sine);
    studio.note_on(sine, A4, 100).unwrap();
    let (l, r) = play_stereo(&mut studio, 0.2);
    assert!(
        (db(rms(&l[4_800..])) - db(rms(&r[4_800..]))).abs() < 0.01,
        "centred"
    );
    let steady = max_step(&l[4_800..]);

    studio.set(target, Param::Pan, 1.0).unwrap();
    let (l, r) = play_stereo(&mut studio, 0.2);
    assert!(
        db(rms(&r[4_800..])) - db(rms(&l[4_800..])) > 40.0,
        "hard right"
    );
    // On the way there, neither channel moves faster than the note itself
    // does at its loudest (the right gains 3 dB as the left goes).
    assert!(max_step(&l) <= steady * 1.01, "a step on the left");
    assert!(max_step(&r) <= steady * 1.5, "a step on the right");

    studio.set(target, Param::Pan, -1.0).unwrap();
    let (l, r) = play_stereo(&mut studio, 0.2);
    assert!(
        db(rms(&l[4_800..])) - db(rms(&r[4_800..])) > 40.0,
        "hard left"
    );
    // Past the ends it stays at the end.
    studio.set(target, Param::Pan, -5.0).unwrap();
    let (l, _) = play_stereo(&mut studio, 0.2);
    assert!(rms(&l[4_800..]) > 0.1);
}

#[test]
fn the_patch_moves_under_notes_that_are_held() {
    let mut studio = rig();
    let saw = inst(&studio, "saw");
    let target = Target::Instrument(saw);
    // A2 through a low-pass at 300 Hz: its third harmonic, 330 Hz, sits
    // on the filter's corner, where resonance makes a peak.
    studio.note_on(saw, A4 - 24.0, 100).unwrap();
    let corner = |x: &[f64]| db(rms(&band(x, 330.0, 8.0)[9_600..]));
    let flat = corner(&play(&mut studio, 0.5));
    studio.set(target, Param::Resonance, 0.8).unwrap();
    let peaked = corner(&play(&mut studio, 0.5));
    assert!(
        peaked > flat + 6.0,
        "resonance: {:.1} dB at the corner",
        peaked - flat
    );
    studio.set(target, Param::Resonance, 0.0).unwrap();
    let back = corner(&play(&mut studio, 0.5));
    assert!((back - flat).abs() < 0.5, "and back: {:.2} dB", back - flat);

    // Sustain, on the note already held: half the level is 6 dB.
    let before = db(rms(&play(&mut studio, 0.3)[4_800..]));
    studio.set(target, Param::Sustain, -0.5).unwrap();
    let after = db(rms(&play(&mut studio, 0.5)[14_400..]));
    assert!(
        (before - after - 6.0).abs() < 0.5,
        "sustain: {:.2} dB",
        before - after
    );
    studio.set(target, Param::Sustain, 0.0).unwrap();

    // Drive squares the saw off: more level, more harmonics.
    let clean = play(&mut studio, 0.4)[9_600..].to_vec();
    studio.set(target, Param::Drive, 1.0).unwrap();
    let driven = play(&mut studio, 0.4)[9_600..].to_vec();
    assert!(rms(&driven) > rms(&clean) * 1.1, "drive");
    studio.set(target, Param::Drive, 0.0).unwrap();

    // The sub: a sine an octave down, 55 Hz under the 110 Hz saw.
    let under = |x: &[f64]| db(rms(&band(x, 55.0, 8.0)[9_600..]));
    let without = under(&play(&mut studio, 0.5));
    studio.set(target, Param::Sub, 1.0).unwrap();
    let with = under(&play(&mut studio, 0.5));
    assert!(
        with > without + 20.0,
        "sub: {:.1} dB at 55 Hz",
        with - without
    );
}

#[test]
fn envelopes_take_their_new_times() {
    // Release: the note outlasts its key by what was added.
    let ring = |extra: f32| {
        let mut studio = rig();
        let sine = inst(&studio, "sine");
        studio
            .set(Target::Instrument(sine), Param::Release, extra)
            .unwrap();
        studio.note_on(sine, A4, 100).unwrap();
        play(&mut studio, 0.2);
        studio.note_off(sine, A4);
        db(rms(&play(&mut studio, 0.3)[9_600..]))
    };
    assert!(ring(0.0) < -100.0, "20 ms of release is over in 200 ms");
    assert!(
        ring(2.0) > -30.0,
        "two seconds more is not: {:.1} dB",
        ring(2.0)
    );

    // Attack: the note is slower to arrive.
    let arrive = |extra: f32| {
        let mut studio = rig();
        let sine = inst(&studio, "sine");
        studio
            .set(Target::Instrument(sine), Param::Attack, extra)
            .unwrap();
        play(&mut studio, 0.1); // let the move settle before the note
        studio.note_on(sine, A4, 100).unwrap();
        let note = play(&mut studio, 1.2);
        (db(rms(&note[..2_400])), db(rms(&note[48_000..])))
    };
    let (fast_start, fast_full) = arrive(0.0);
    let (slow_start, slow_full) = arrive(0.5);
    assert!(
        fast_start - slow_start > 6.0,
        "{fast_start:.1} vs {slow_start:.1} dB"
    );
    assert!(
        (fast_full - slow_full).abs() < 1.0,
        "it gets there all the same"
    );
}

#[test]
fn a_sampled_instrument_has_pan_and_an_envelope_and_no_filter_to_turn() {
    let mut studio = rig();
    let violin = inst(&studio, "violin");
    let target = Target::Instrument(violin);
    for param in [
        Param::Pan,
        Param::Attack,
        Param::Decay,
        Param::Sustain,
        Param::Release,
    ] {
        assert_eq!(studio.set(target, param, 0.1), Ok(()), "{param:?}");
    }
    for param in [
        Param::Resonance,
        Param::Drive,
        Param::Sub,
        Param::Lfo1Rate,
        Param::Glide,
    ] {
        assert_eq!(studio.set(target, param, 0.1), Err(Refused), "{param:?}");
    }
    // Its envelope is read when a note starts: a longer release is heard
    // on the next note.
    studio.set(target, Param::Release, 3.0).unwrap();
    play(&mut studio, 0.1);
    studio.note_on(violin, A4, 100).unwrap();
    play(&mut studio, 0.4);
    studio.note_off(violin, A4);
    assert!(db(rms(&play(&mut studio, 0.6)[14_400..])) > -45.0);
}

#[test]
fn every_parameter_is_a_synths_and_only_gain_is_a_buss() {
    let mut studio = rig();
    let saw = inst(&studio, "saw");
    let bus = studio.find(TargetKind::Bus, "keys").unwrap();
    assert_eq!(Param::ALL.len(), 27);
    for (place, param) in Param::ALL.into_iter().enumerate() {
        assert_eq!(
            param as usize, place,
            "{param:?} is out of the studio's order"
        );
        assert_eq!(
            studio.set(Target::Instrument(saw), param, 0.0),
            Ok(()),
            "{param:?}"
        );
        let on_a_bus = studio.set(bus, param, 0.0);
        assert_eq!(on_a_bus.is_ok(), param == Param::Gain, "{param:?} on a bus");
    }
    // Offsets of zero change nothing: the rig is still silent.
    assert_eq!(rms(&play(&mut studio, 0.1)), 0.0);
    // Out of range, the patch is held to its key's limits: resonance far
    // past 1 does not blow the filter up.
    studio
        .set(Target::Instrument(saw), Param::Resonance, 50.0)
        .unwrap();
    studio.note_on(saw, A4 - 12.0, 127).unwrap();
    let loud = play(&mut studio, 0.5);
    assert!(loud.iter().all(|v| v.is_finite() && v.abs() < 8.0));
}

#[test]
fn a_send_opens_and_closes_and_must_exist() {
    let mut studio = rig();
    let wet = inst(&studio, "wet");
    let Some(Target::Aux(hall)) = studio.find(TargetKind::Aux, "hall") else {
        panic!("no hall");
    };
    // The hall's tail, half a second after a short note has gone. A sine
    // into a modulated reverb: the tail's level wanders a couple of dB
    // from take to take, so the comparisons below allow 3.
    let tail = |studio: &mut Studio| {
        studio.note_on(wet, A4, 100).unwrap();
        play(studio, 0.2);
        studio.note_off(wet, A4);
        let after = play(studio, 1.0);
        let level = db(rms(&after[24_000..]));
        play(studio, 6.0); // let the hall empty
        level
    };
    let low = tail(&mut studio);
    studio
        .set_send(Target::Instrument(wet), hall, 30.0)
        .unwrap();
    play(&mut studio, 0.1);
    let open = tail(&mut studio);
    assert!(
        (open - low - 30.0).abs() < 3.0,
        "30 dB more send: {:.1} dB",
        open - low
    );
    studio.set_send(Target::Instrument(wet), hall, 0.0).unwrap();
    play(&mut studio, 0.1);
    assert!((tail(&mut studio) - low).abs() < 3.0, "and back");

    // No send in the score, nothing to move.
    let sine = inst(&studio, "sine");
    assert_eq!(
        studio.set_send(Target::Instrument(sine), hall, 0.0),
        Err(Refused)
    );
    let bus = studio.find(TargetKind::Bus, "keys").unwrap();
    assert_eq!(studio.set_send(bus, hall, 0.0), Err(Refused));
    assert_eq!(studio.set_send(Target::Master, hall, 0.0), Err(Refused));
    assert_eq!(
        studio.set_send(Target::Instrument(wet), 7, 0.0),
        Err(Refused)
    );
}

#[test]
fn a_tap_receives_what_the_player_rendered() {
    let (control, mut player) = live(rig(), 16);
    let sine = inst(player.studio(), "sine");
    let mut tap = player.tap(64);
    control
        .send(LiveEvent::NoteOn {
            instrument: sine,
            pitch: A4,
            velocity: 100,
        })
        .unwrap();
    let mut buffer = vec![0.0_f32; 1_000];
    player.render(&mut buffer, 2);
    let mut taken = Vec::new();
    tap.drain(&mut taken);
    // Whole blocks: everything asked for, and the rest of the last block.
    assert!(taken.len() >= buffer.len() && taken.len() < buffer.len() + BLOCK_FRAMES * 2);
    assert!(taken[..buffer.len()] == buffer[..]);
    assert_eq!(tap.dropped(), 0);
    assert_eq!(tap.drain(&mut taken), 0, "nothing new");

    // A tap nobody drains loses blocks, counts them, and holds nothing up.
    let mut big = vec![0.0_f32; 64 * BLOCK_FRAMES * 2 * 2];
    player.render(&mut big, 2);
    assert!(tap.dropped() > 0);
    assert!(big.iter().any(|v| v.abs() > 0.1));
}

#[test]
fn a_parameter_gets_there_smoothly_not_in_one_step() {
    let mut studio = rig();
    let sine = inst(&studio, "sine");
    studio.note_on(sine, A4, 100).unwrap();
    let steady = play(&mut studio, 0.2);
    let peak = steady[4_800..].iter().fold(0.0_f64, |m, v| m.max(v.abs()));
    studio.set(Target::Master, Param::Gain, -60.0).unwrap();
    let fall = play(&mut studio, 0.2);
    // A millisecond in, most of the level is still there; 100 ms in, none.
    let early = fall[..48].iter().fold(0.0_f64, |m, v| m.max(v.abs()));
    assert!(
        early > peak * 0.5,
        "it dropped at once: {early:.3} of {peak:.3}"
    );
    assert!(db(rms(&fall[4_800..])) < db(rms(&steady[4_800..])) - 55.0);
    // No sample jumps by more than the sine itself moves at full level.
    let slope = |x: &[f64]| {
        x.windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f64::max)
    };
    assert!(slope(&fall) <= slope(&steady) * 1.05, "a step in the fall");
}

#[test]
fn what_cannot_be_is_refused_and_changes_nothing() {
    let mut studio = rig();
    let sine = inst(&studio, "sine");
    assert_eq!(
        studio.note_on(200, A4, 100),
        Err(Refused),
        "no such instrument"
    );
    assert_eq!(studio.note_on(sine, A4, 0), Err(Refused), "velocity 0");
    assert_eq!(studio.note_on(sine, A4, 128), Err(Refused));
    assert_eq!(studio.note_on(sine, -1.0, 100), Err(Refused));
    assert_eq!(studio.note_on(sine, f32::NAN, 100), Err(Refused));
    let bus = studio.find(TargetKind::Bus, "keys").unwrap();
    assert_eq!(
        studio.set(bus, Param::Cutoff, 1.0),
        Err(Refused),
        "a bus has no filter"
    );
    assert_eq!(studio.set(Target::Master, Param::Pitch, 1.0), Err(Refused));
    assert_eq!(studio.set(Target::Bus(9), Param::Gain, 1.0), Err(Refused));
    assert_eq!(
        studio.set(Target::Master, Param::Gain, f32::NAN),
        Err(Refused)
    );
    assert_eq!(studio.find(TargetKind::Instrument, "tuba"), None);
    assert_eq!(rms(&play(&mut studio, 0.1)), 0.0);

    // A studio opened to render a piece is not an instrument.
    let mut piece = Studio::open(probe_path("studio_tuning"), None).unwrap();
    assert!(!piece.is_live());
    assert_eq!(piece.note_on(0, A4, 100), Err(Refused));
    assert_eq!(piece.set(Target::Master, Param::Gain, -6.0), Err(Refused));
    // And a rig is not a piece: it has no length to render to.
    let err = render_score(probe_path("studio_rig"), None).unwrap_err();
    assert!(err.to_string().contains("missing length"), "{err}");
}

#[test]
fn the_same_performance_sounds_the_same() {
    let perform = || {
        let mut studio = rig();
        let (saw, violin) = (inst(&studio, "saw"), inst(&studio, "violin"));
        let mut out = Vec::new();
        studio.note_on(violin, A4, 90).unwrap();
        out.extend(play(&mut studio, 0.2));
        studio.note_on(saw, A4 - 24.0, 110).unwrap();
        studio
            .set(Target::Instrument(saw), Param::Cutoff, 2.0)
            .unwrap();
        out.extend(play(&mut studio, 0.2));
        studio.note_off(violin, A4);
        out.extend(play(&mut studio, 0.2));
        out
    };
    let (a, b) = (perform(), perform());
    assert!(rms(&a) > 0.01);
    assert!(a.iter().zip(&b).all(|(x, y)| x.to_bits() == y.to_bits()));
}

#[test]
fn a_score_with_notes_is_a_backing_that_plays_once_and_never_ends() {
    // studio_tuning: a violin A4 for 3.5 beats, then a sine; 4.5 s in all.
    let piece = render_score(probe_path("studio_tuning"), None).unwrap();
    let mut studio = Studio::open_live(probe_path("studio_tuning"), None).unwrap();
    let backing = play(&mut studio, 1.0);
    assert!(
        db(rms(&backing[24_000..])) > -40.0,
        "the score's violin plays"
    );
    // Play over it.
    let sine = inst(&studio, "sine");
    studio.note_on(sine, A4 + 12.0, 100).unwrap();
    play(&mut studio, 0.2);
    assert_eq!(studio.note_off(sine, A4 + 12.0), 1);
    // Long past the piece's end it is still rendering: silence, not `None`.
    play(&mut studio, 6.0);
    assert!(studio.position() > piece.frame_count());
    assert_eq!(rms(&play(&mut studio, 0.1)), 0.0);
}

#[test]
fn the_player_fills_any_buffer_with_what_the_studio_renders() {
    // Reference: the studio's own blocks, one note from the first frame.
    let mut direct = rig();
    let sine = inst(&direct, "sine");
    direct.note_on(sine, A4, 100).unwrap();
    let mut expected = Vec::new();
    while expected.len() < 4_000 {
        let (l, r) = direct.next_block().unwrap();
        for (l, r) in l.iter().zip(r) {
            expected.extend([*l, *r]);
        }
    }
    // The player, asked in buffers that share no edge with a block.
    let (control, mut player) = live(rig(), 16);
    control
        .send(LiveEvent::NoteOn {
            instrument: sine,
            pitch: A4,
            velocity: 100,
        })
        .unwrap();
    let mut got = Vec::new();
    for frames in [1, 7, 100, 33, 500, 64, 31, 1_000].iter().cycle() {
        let mut buffer = vec![9.0_f32; frames * 2];
        player.render(&mut buffer, 2);
        got.extend(buffer);
        if got.len() >= 4_000 {
            break;
        }
    }
    assert!(got[..4_000]
        .iter()
        .zip(&expected)
        .all(|(a, b)| a.to_bits() == b.to_bits()));
    assert_eq!(player.refused(), 0);

    // One channel is the mean; channels past the second are silent.
    let (control, mut player) = live(rig(), 16);
    control
        .send(LiveEvent::NoteOn {
            instrument: sine,
            pitch: A4,
            velocity: 100,
        })
        .unwrap();
    let mut mono = vec![9.0_f32; 500];
    player.render(&mut mono, 1);
    assert!(mono
        .iter()
        .zip(expected.chunks(2))
        .all(|(m, lr)| *m == (lr[0] + lr[1]) * 0.5));
    let mut quad = vec![9.0_f32; 400];
    player.render(&mut quad, 4);
    assert!(quad.chunks(4).all(|f| f[2] == 0.0 && f[3] == 0.0));
    assert!(quad.chunks(4).any(|f| f[0] != 0.0));
}

#[test]
fn events_cross_threads_through_a_queue_that_never_blocks() {
    let (control, mut player) = live(rig(), 2);
    let sine = inst(player.studio(), "sine");
    let note = LiveEvent::NoteOn {
        instrument: sine,
        pitch: A4,
        velocity: 100,
    };
    // A full queue says so at once.
    assert_eq!(control.send(note), Ok(()));
    assert_eq!(control.send(LiveEvent::AllNotesOff), Ok(()));
    assert_eq!(control.send(note), Err(QueueFull));
    let mut buffer = vec![0.0_f32; 9_600];
    player.render(&mut buffer, 2);
    // The player drained it: there is room again, from any thread.
    let remote = control.clone();
    std::thread::spawn(move || {
        remote.send(note).unwrap();
        remote
            .send(LiveEvent::Set {
                target: Target::Master,
                param: Param::Gain,
                value: -6.0,
            })
            .unwrap();
    })
    .join()
    .unwrap();
    player.render(&mut buffer, 2);
    assert!(buffer.iter().any(|s| s.abs() > 0.05));
    // A mistake in a mapping is counted, and nothing else happens.
    control
        .send(LiveEvent::NoteOn {
            instrument: 99,
            pitch: A4,
            velocity: 100,
        })
        .unwrap();
    player.render(&mut buffer, 2);
    assert_eq!(player.refused(), 1);
    // With the player gone, sending fails instead of piling up.
    drop(player);
    assert_eq!(control.send(note), Err(QueueFull));
}

#[test]
fn playing_never_allocates() {
    let (control, mut player) = live(rig(), 64);
    let studio = player.studio();
    let (saw, violin, mono) = (
        inst(studio, "saw"),
        inst(studio, "violin"),
        inst(studio, "mono"),
    );
    let wet = inst(studio, "wet");
    // A tap, drained into a buffer that already has its room.
    let mut tap = player.tap(256);
    let mut taken: Vec<f32> = Vec::with_capacity(96_000);
    let mut buffer = vec![0.0_f32; 512];
    player.render(&mut buffer, 2); // the first call, like every other
    let before = CALLS.with(Cell::get);
    let mut peak = 0.0_f32;
    for round in 0..40_u8 {
        let key = A4 - 12.0 + f32::from(round % 12);
        // Synth and sampled notes, a mono glide, parameters, releases.
        for event in [
            LiveEvent::NoteOn {
                instrument: saw,
                pitch: key,
                velocity: 100,
            },
            LiveEvent::NoteOn {
                instrument: violin,
                pitch: key,
                velocity: 60 + round,
            },
            LiveEvent::NoteOn {
                instrument: mono,
                pitch: key + 12.0,
                velocity: 90,
            },
            LiveEvent::Set {
                target: Target::Instrument(saw),
                param: Param::Cutoff,
                value: f32::from(round) * 0.1,
            },
            LiveEvent::Set {
                target: Target::Master,
                param: Param::Gain,
                value: -6.0,
            },
            LiveEvent::Set {
                target: Target::Instrument(saw),
                param: Param::Resonance,
                value: f32::from(round) * 0.02,
            },
            LiveEvent::Set {
                target: Target::Instrument(violin),
                param: Param::Pan,
                value: f32::from(round) * 0.05 - 1.0,
            },
            LiveEvent::Set {
                target: Target::Instrument(violin),
                param: Param::Release,
                value: 0.1,
            },
            LiveEvent::NoteOn {
                instrument: wet,
                pitch: key,
                velocity: 80,
            },
            LiveEvent::SetSend {
                from: Target::Instrument(wet),
                aux: 0,
                db: f32::from(round),
            },
        ] {
            control.send(event).unwrap();
        }
        player.render(&mut buffer, 2);
        tap.drain(&mut taken);
        if round % 3 == 2 {
            control.send(LiveEvent::AllNotesOff).unwrap();
        }
        peak = buffer.iter().fold(peak, |m, s| m.max(s.abs()));
    }
    let calls = CALLS.with(Cell::get) - before;
    assert!(peak > 0.05, "it played: {peak}");
    assert_eq!(player.refused(), 0);
    assert_eq!(calls, 0, "allocator calls while playing");
}

#[test]
fn the_example_rig_plays_what_the_example_asks_of_it() {
    let path = format!("{}/examples/rig.score", env!("CARGO_MANIFEST_DIR"));
    let mut studio = Studio::open_live(path, None).unwrap();
    // The rig has the desk's limiter: its lookahead is the only latency.
    assert_eq!(studio.lead_in(), 240, "5 ms at 48 kHz");
    for name in [
        "kit_kick",
        "kit_hat",
        "kit_snare",
        "kit_snare_wires",
        "band_bass",
        "synth_sequence",
    ] {
        let instrument = inst(&studio, name);
        let before = db(rms(&play(&mut studio, 0.5)[12_000..]));
        assert!(
            before < -150.0,
            "{name}: {before:.0} dB before it is played"
        );
        studio.note_on(instrument, 45.0, 110).unwrap();
        let note = play(&mut studio, 0.1);
        assert!(db(rms(&note)) > -60.0, "{name}: {:.1} dB", db(rms(&note)));
        studio.note_off(instrument, 45.0);
        // Dry signal and its room are gone in three seconds; the echo
        // (feedback 0.35) is far below hearing by then.
        play(&mut studio, 3.0);
        studio.set(Target::Master, Param::Gain, -200.0).unwrap();
        play(&mut studio, 0.5);
        studio.set(Target::Master, Param::Gain, 0.0).unwrap();
    }
}

/// On a machine with no sound (CI), the device is what fails, and it says
/// so; with one, the score does. Either way opening returns, and a rig
/// that opens can be sent to.
#[cfg(feature = "output")]
#[test]
fn a_rig_on_the_audio_device_opens_or_says_why_not() {
    use sonomorph::advanced::{LiveOutput, LiveOutputError};

    match LiveOutput::open(probe_path("no_such_rig"), 16) {
        Err(LiveOutputError::Output(err)) => println!("no device here: {err}"),
        Err(LiveOutputError::Score(err)) => assert!(err.to_string().contains("cannot open")),
        Err(other) => panic!("{other}"),
        Ok(_) => panic!("a score that does not exist opened"),
    }
    match LiveOutput::open(probe_path("studio_rig"), 16) {
        Err(LiveOutputError::Output(err)) => println!("no device here: {err}"),
        Err(LiveOutputError::Score(err)) => panic!("the rig did not open: {err}"),
        Err(other) => panic!("{other}"),
        Ok(rig) => {
            assert_eq!(
                rig.names(TargetKind::Instrument),
                ["sine", "saw", "mono", "violin", "wet"]
            );
            assert_eq!(rig.latency_frames(), 0);
            let Some(Target::Instrument(sine)) = rig.find(TargetKind::Instrument, "sine") else {
                panic!("no sine");
            };
            rig.send(LiveEvent::NoteOn {
                instrument: sine,
                pitch: A4,
                velocity: 1,
            })
            .unwrap();
            rig.control().send(LiveEvent::AllNotesOff).unwrap();
        }
    }
}

/// Not a check: prints how long a block takes under a heavy chord, to read
/// with `cargo test --release ... -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement, not a test"]
fn how_long_a_block_takes() {
    let path = format!(
        "{}/tests/studio_probes/studio_limiter.score",
        env!("CARGO_MANIFEST_DIR")
    );
    let mut studio = Studio::open_live(path, None).unwrap();
    let names = studio.names(TargetKind::Instrument);
    let pad = names.iter().position(|n| n == "synth_pad").unwrap() as u8;
    let strings = names.iter().position(|n| n == "strings_high").unwrap() as u8;
    for k in 0..12_u8 {
        studio.note_on(pad, 48.0 + f32::from(k) * 2.0, 110).unwrap();
        studio.note_on(strings, 60.0 + f32::from(k), 110).unwrap();
    }
    let mut times = Vec::new();
    let mut frames = 0;
    while frames < 48_000 * 4 {
        let start = std::time::Instant::now();
        let n = studio.next_block().unwrap().0.len();
        times.push(start.elapsed().as_secs_f64() / n as f64 * 32.0);
        frames += n;
    }
    let worst_at = (0..times.len())
        .max_by(|&a, &b| times[a].total_cmp(&times[b]))
        .unwrap();
    println!(
        "{} voices sounding; worst block is number {worst_at} of {}; the first took {:.0} us",
        studio.active_voices(),
        times.len(),
        times[0] * 1e6
    );
    times.sort_by(f64::total_cmp);
    let budget = 32.0 / 48_000.0;
    let at = |q: f64| times[((times.len() - 1) as f64 * q) as usize];
    println!(
        "32 frames are {:.0} us of audio. Per 32 frames: median {:.0} us, 99% {:.0} us, worst {:.0} us ({:.0}% of real time at worst)",
        budget * 1e6,
        at(0.5) * 1e6,
        at(0.99) * 1e6,
        at(1.0) * 1e6,
        at(1.0) / budget * 100.0
    );
}

/// Stereo frames `from..from + count` of what `studio` renders, in its
/// own frame count ([`Studio::position`]).
fn frames_at(studio: &mut Studio, from: usize, count: usize) -> Vec<(f32, f32)> {
    let mut out = Vec::with_capacity(count);
    while out.len() < count {
        let at = studio.position();
        let (left, right) = studio.next_block().expect("a live studio never ends");
        for (k, (l, r)) in left.iter().zip(right).enumerate() {
            if at + k >= from && out.len() < count {
                out.push((*l, *r));
            }
        }
    }
    out
}

#[test]
fn a_looping_live_studio_plays_the_pass_the_render_keeps() {
    // studio_seam: `loop on`, 4 s, a long-reverb chord at its end that
    // rings into its start. The render warms up for a few passes and keeps
    // the next one; the live loop gets there by playing those passes, the
    // same events in the same blocks, so from that pass on the two agree
    // sample for sample (but for the render's seam crossfade, its first
    // 0.1 s).
    let rendered = render_score(probe_path("studio_seam"), None).unwrap();
    let reference = Studio::open(probe_path("studio_seam"), None).unwrap();
    let mut live = Studio::open_live_looping(probe_path("studio_seam"), None).unwrap();
    assert!(live.is_live());
    assert!(live.is_loop());
    let pass = live.length();
    assert_eq!(pass, reference.length(), "one pass");
    assert_eq!(pass, rendered.frame_count());
    assert!(reference.lead_in() >= live.lead_in());
    let warm_up = (reference.lead_in() - live.lead_in()) / pass;
    assert!(warm_up >= 2, "the render warms up: {warm_up} passes");
    let kept = live.lead_in() + warm_up * pass;
    let got = frames_at(&mut live, kept, pass);
    let seam = (RATE * 0.1) as usize + 1;
    let mut worst = 0.0f32;
    for (k, ((l, r), want)) in got.iter().zip(rendered.frames().chunks(2)).enumerate() {
        if k < seam {
            continue;
        }
        worst = worst.max((l - want[0]).abs()).max((r - want[1]).abs());
    }
    assert!(
        worst <= 1e-6,
        "the live loop's kept pass is the render's: worst {worst}"
    );
    // And it goes on: the next pass still plays.
    let next = play(&mut live, 4.0);
    assert!(
        db(rms(&next[3 * 48_000..])) > -40.0,
        "the chord plays again"
    );
}

#[test]
fn a_looping_live_studio_plays_its_notes_again_every_pass_and_is_still_played_over() {
    let mut studio = Studio::open_live_looping(probe_path("studio_seam"), None).unwrap();
    // The chord is at beats 6..7.5 of 8: the last quarter of every pass.
    let chord = |pass: &[f64]| db(rms(&pass[pass.len() * 3 / 4..]));
    let first = play(&mut studio, 4.0);
    let second = play(&mut studio, 4.0);
    let third = play(&mut studio, 4.0);
    assert!(chord(&first) > -40.0, "pass 1: {}", chord(&first));
    assert!(chord(&second) > -40.0, "pass 2: {}", chord(&second));
    assert!(chord(&third) > -40.0, "pass 3: {}", chord(&third));
    assert!(
        (chord(&second) - chord(&third)).abs() < 1.0,
        "the passes settle: {} vs {}",
        chord(&second),
        chord(&third)
    );
    // Its start is not silent any more: the chord's tail rings across the
    // seam, where a once-only live studio would have started from nothing.
    let seam_in = db(rms(&third[..4_800]));
    let seam_out = db(rms(&second[second.len() - 4_800..]));
    assert!(seam_in > -60.0, "the tail crosses the seam: {seam_in} dB");
    assert!(
        (seam_in - seam_out).abs() < 6.0,
        "and flows: {seam_out} -> {seam_in} dB"
    );
    // Played over, like any live studio.
    let pad = inst(&studio, "pad");
    studio.note_on(pad, A4, 100).unwrap();
    let played = play(&mut studio, 0.5);
    assert!(db(rms(&played)) > -30.0, "the player's note sounds");
    assert_eq!(studio.note_off(pad, A4), 1);
    assert_eq!(
        studio.set(Target::Instrument(pad), Param::Gain, -6.0),
        Ok(())
    );
    assert!(studio.next_block().is_some(), "and it never ends");
}

#[test]
fn without_loop_on_a_looping_live_studio_plays_once() {
    // studio_tuning has no `loop on`: as open_live.
    let piece = render_score(probe_path("studio_tuning"), None).unwrap();
    let mut studio = Studio::open_live_looping(probe_path("studio_tuning"), None).unwrap();
    assert!(!studio.is_loop());
    let backing = play(&mut studio, 1.0);
    assert!(
        db(rms(&backing[24_000..])) > -40.0,
        "the score's violin plays"
    );
    // Twice the piece's length on: silence, where a loop would play again.
    play(&mut studio, 9.0);
    assert!(studio.position() >= 2 * piece.frame_count());
    assert_eq!(rms(&play(&mut studio, 0.1)), 0.0, "and does not play again");
}

#[test]
fn a_looping_live_score_needs_its_length() {
    let dir = std::env::temp_dir().join(format!("sonomorph-loop-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("endless.score");
    std::fs::write(
        &path,
        "score 1\ntempo 0 120\nloop on\ninst sine synth wave=sine\nnote 0 1 sine A4 100\n",
    )
    .unwrap();
    let err = Studio::open_live_looping(&path, None)
        .unwrap_err()
        .to_string();
    assert!(err.contains("length"), "{err}");
    // The same score plays once in a live studio that does not loop.
    assert!(Studio::open_live(&path, None).is_ok());
    std::fs::remove_dir_all(&dir).unwrap();
}
