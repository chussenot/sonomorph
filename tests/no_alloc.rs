//! The mixers' contract: nothing on the audio callback's path touches the
//! heap. A busy stretch of play (music starting, crossfading and waiting on
//! a stinger, more effects than there are voices, a cut, the sound modes)
//! makes not one allocator call, in either engine.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use sonomorph::advanced;
use sonomorph::chip8::{self, mulaw, Command};

/// Counts allocator calls made on a thread while it is armed. The count is
/// the thread's own: tests run in parallel, and another test's allocations
/// must not land in this one's count.
struct Counting;

thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
    static CALLS: Cell<usize> = const { Cell::new(0) };
}

fn note() {
    if ARMED.with(Cell::get) {
        CALLS.with(|c| c.set(c.get() + 1));
    }
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note();
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        note();
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        note();
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// Allocator calls made by `f` on this thread.
fn calls_in(f: impl FnOnce()) -> usize {
    let before = CALLS.with(Cell::get);
    ARMED.with(|a| a.set(true));
    f();
    ARMED.with(|a| a.set(false));
    CALLS.with(Cell::get) - before
}

fn tone(secs: f32, hz: f32) -> &'static [u8] {
    let rate = chip8::MixerConfig::default().sample_rate;
    let bytes: Vec<u8> = (0..(secs * rate) as usize)
        .map(|i| {
            let s = (i as f32 / rate * hz * std::f32::consts::TAU).sin() * 0.8;
            mulaw::encode((s * 32_767.0) as i16)
        })
        .collect();
    Box::leak(bytes.into_boxed_slice())
}

/// 12,000 stereo frames of QOA at 48 kHz.
const REF_QOA: &[u8] = include_bytes!("../src/advanced/testdata/ref.qoa");

#[derive(Debug, Clone, Copy, PartialEq)]
enum Cue {
    Effect,
    Fanfare,
    TrackA,
    TrackB,
}

/// Made before counting starts: in a game they are `include_bytes!`.
static CLIPS: std::sync::OnceLock<[&'static [u8]; 4]> = std::sync::OnceLock::new();

fn clips() -> [&'static [u8]; 4] {
    *CLIPS.get_or_init(|| {
        [
            tone(0.3, 880.0),
            tone(1.0, 440.0),
            tone(2.0, 220.0),
            tone(2.0, 330.0),
        ]
    })
}

impl chip8::Sound for Cue {
    fn pcm(self) -> &'static [u8] {
        clips()[self as usize]
    }
    fn holds_music(self) -> bool {
        self == Cue::Fanfare
    }
}

impl advanced::Sound for Cue {
    fn clip(self) -> advanced::Clip {
        match self {
            Cue::Effect => advanced::Clip::MuLaw(clips()[0]),
            Cue::Fanfare | Cue::TrackA => advanced::Clip::Qoa(REF_QOA),
            Cue::TrackB => advanced::Clip::MuLaw(clips()[3]),
        }
    }
    fn holds_music(self) -> bool {
        self == Cue::Fanfare
    }
}

/// The busy stretch, against any mixer.
fn busy(mut apply: impl FnMut(Command<Cue>), mut render: impl FnMut()) {
    apply(Command::Music(Some(Cue::TrackA)));
    for block in 0..600 {
        match block {
            40 => apply(Command::Music(Some(Cue::TrackB))),
            60 => apply(Command::Music(Some(Cue::TrackA))),
            100..=160 => apply(Command::Play {
                sound: Cue::Effect,
                gain: 0.6,
                pan: -0.3,
                pitch: 1.5,
                duck: 0.0,
            }),
            200 => apply(Command::Play {
                sound: Cue::Fanfare,
                gain: 0.7,
                pan: 0.0,
                pitch: 1.0,
                duck: 2.7,
            }),
            210 => apply(Command::Music(Some(Cue::TrackB))),
            260 => apply(Command::CutHeld),
            300 => apply(Command::MusicLevel(0.3)),
            340 => apply(Command::Enable {
                effects: false,
                music: true,
            }),
            380 => apply(Command::Enable {
                effects: true,
                music: true,
            }),
            420 => apply(Command::Music(None)),
            _ => {}
        }
        render();
    }
}

#[test]
fn the_chip8_callback_path_never_touches_the_heap() {
    clips();
    let mut mixer = chip8::Mixer::<Cue>::new(44_100);
    let mut out = vec![0.0f32; 2 * 512];
    let mixer = std::cell::RefCell::new(&mut mixer);
    let calls = calls_in(|| {
        busy(
            |c| mixer.borrow_mut().apply(c),
            || mixer.borrow_mut().render(&mut out, 2),
        )
    });
    assert_eq!(calls, 0, "allocator calls on the callback's path");
}

#[test]
fn the_advanced_callback_path_never_touches_the_heap() {
    clips();
    let mut mixer = advanced::Mixer::<Cue>::new(44_100);
    let mut out = vec![0.0f32; 2 * 512];
    let mixer = std::cell::RefCell::new(&mut mixer);
    let calls = calls_in(|| {
        busy(
            |c| mixer.borrow_mut().apply(c),
            || mixer.borrow_mut().render(&mut out, 2),
        )
    });
    assert_eq!(calls, 0, "allocator calls on the callback's path");
}

/// The device's callback around the mixer: draining the command queue,
/// rendering into the reserved scratch and converting into the device's
/// format make no allocator call either, a flood of commands included.
/// `output::Callback` is the audio thread's step with no stream around it.
#[cfg(feature = "output")]
#[test]
fn the_device_callback_never_touches_the_heap() {
    use sonomorph::output::{Callback, COMMAND_QUEUE};
    clips();
    let (tx, inbox) = std::sync::mpsc::sync_channel(COMMAND_QUEUE);
    let mixer = chip8::Mixer::<Cue>::new(44_100);
    let mut callback = Callback::new(mixer, inbox, 2, 512);
    // The device's format need not be f32: the conversion is on the path.
    let mut out = vec![0i16; 2 * 512];
    let callback = std::cell::RefCell::new(&mut callback);
    let calls = calls_in(|| {
        busy(
            |c| tx.try_send(c).expect("room in the queue"),
            || callback.borrow_mut().run(&mut out),
        );
        // A flood: twenty commands a buffer for a hundred buffers, more
        // than the mixer has voices for.
        for _ in 0..100 {
            for _ in 0..20 {
                let play = Command::Play {
                    sound: Cue::Effect,
                    gain: 0.5,
                    pan: 0.0,
                    pitch: 1.0,
                    duck: 0.0,
                };
                tx.try_send(play).expect("room in the queue");
            }
            callback.borrow_mut().run(&mut out);
        }
    });
    assert_eq!(calls, 0, "allocator calls on the device callback's path");
    assert!(out.iter().any(|&s| s != 0), "the flood sounds");
}

#[cfg(feature = "render-advanced")]
#[test]
fn a_looping_live_studio_crosses_its_seam_without_touching_the_heap() {
    // studio_seam: 4 s a pass, a chord at its end held across the seam.
    let path = format!(
        "{}/tests/studio_probes/studio_seam.score",
        env!("CARGO_MANIFEST_DIR")
    );
    let mut studio = advanced::Studio::open_live_looping(path, Some(48_000)).unwrap();
    assert!(studio.is_loop());
    let pass = studio.length();
    // Up to just before the first seam, then across it and the next.
    while studio.position() + 1_024 < studio.lead_in() + pass {
        studio.next_block().unwrap();
    }
    let studio = std::cell::RefCell::new(&mut studio);
    let calls = calls_in(|| {
        let mut studio = studio.borrow_mut();
        let until = studio.position() + 2 * pass;
        while studio.position() < until {
            std::hint::black_box(studio.next_block().unwrap());
        }
    });
    assert_eq!(calls, 0, "allocator calls across two seams");
}

/// A studio opened in a library reads the library's sets through the same
/// pointers: nothing on its block path touches the heap or the library's
/// lock.
#[cfg(feature = "render-advanced")]
#[test]
fn a_studio_in_a_library_crosses_its_seam_without_touching_the_heap() {
    let path = format!(
        "{}/tests/studio_probes/studio_seam.score",
        env!("CARGO_MANIFEST_DIR")
    );
    let library = advanced::Library::open();
    let mut studio = advanced::Studio::open_live_looping_in(path, Some(48_000), &library).unwrap();
    let pass = studio.length();
    while studio.position() + 1_024 < studio.lead_in() + pass {
        studio.next_block().unwrap();
    }
    let studio = std::cell::RefCell::new(&mut studio);
    let calls = calls_in(|| {
        let mut studio = studio.borrow_mut();
        let until = studio.position() + 2 * pass;
        while studio.position() < until {
            std::hint::black_box(studio.next_block().unwrap());
        }
    });
    assert_eq!(calls, 0, "allocator calls across two seams");
}

#[test]
fn the_counter_counts() {
    let calls = calls_in(|| drop(std::hint::black_box(vec![1u8; 64])));
    assert!(calls >= 2, "an allocation and a free: {calls}");
}
