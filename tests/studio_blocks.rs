//! The studio a block at a time (`advanced::Studio`): the blocks are the
//! offline render, sample for sample, and asking for one is safe where an
//! audio callback runs.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use sonomorph::advanced::{render_score, Studio, BLOCK_FRAMES};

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

fn probe_path(name: &str) -> String {
    format!(
        "{}/tests/studio_probes/{name}.score",
        env!("CARGO_MANIFEST_DIR")
    )
}

/// Every block of a score, interleaved, with the sizes of the blocks.
fn all_blocks(studio: &mut Studio) -> (Vec<f32>, Vec<usize>) {
    let mut frames = Vec::new();
    let mut sizes = Vec::new();
    while let Some((left, right)) = studio.next_block() {
        assert_eq!(left.len(), right.len());
        sizes.push(left.len());
        for (l, r) in left.iter().zip(right) {
            frames.extend([*l, *r]);
        }
    }
    (frames, sizes)
}

/// The probes that are not loops: a loop's render also crossfades a seam,
/// which is the offline render's own work (checked below).
const PIECES: &[&str] = &[
    "studio_tuning",
    "studio_layers",
    "studio_loop",
    "studio_reverb",
    "studio_seating",
    "studio_limiter",
    "studio_sidechain",
    "studio_pattern",
    "studio_kit",
];

#[test]
fn the_blocks_of_a_piece_are_its_offline_render_bit_for_bit() {
    for name in PIECES {
        let render = render_score(probe_path(name), None).unwrap();
        let mut studio = Studio::open(probe_path(name), None).unwrap();
        assert!(!studio.is_loop(), "{name}");
        assert_eq!(studio.sample_rate(), render.sample_rate(), "{name}");
        assert_eq!(studio.length(), render.frame_count(), "{name}");
        assert_eq!(
            studio.total(),
            studio.lead_in() + studio.length(),
            "{name}: a piece is its lead-in and itself"
        );
        let (frames, _) = all_blocks(&mut studio);
        assert_eq!(frames.len(), studio.total() * 2, "{name}");
        let kept = &frames[studio.lead_in() * 2..];
        assert!(
            kept.iter()
                .zip(render.frames())
                .all(|(a, b)| a.to_bits() == b.to_bits()),
            "{name}: the blocks differ from the render"
        );
    }
}

#[test]
fn a_loop_is_its_blocks_but_for_the_seam() {
    let render = render_score(probe_path("studio_seam"), None).unwrap();
    let mut studio = Studio::open(probe_path("studio_seam"), None).unwrap();
    assert!(studio.is_loop());
    assert_eq!(studio.length(), render.frame_count());
    let (frames, _) = all_blocks(&mut studio);
    // Warm-up passes come first, and the seam's overlap after the loop.
    assert!(studio.lead_in() > studio.length());
    let overlap = studio.total() - studio.lead_in() - studio.length();
    assert!(overlap > 0 && overlap <= studio.length() / 4);
    // Past the crossfaded seam, the kept pass is the render exactly.
    let from = (studio.lead_in() + overlap) * 2;
    let to = (studio.lead_in() + studio.length()) * 2;
    assert!(frames[from..to]
        .iter()
        .zip(&render.frames()[overlap * 2..])
        .all(|(a, b)| a.to_bits() == b.to_bits()));
}

#[test]
fn blocks_are_short_and_cut_where_notes_change() {
    // At 44.1 kHz the probe's notes (on half-second beats) do not fall on
    // multiples of 32 frames, as they happen to at 48 kHz.
    let mut studio = Studio::open(probe_path("studio_pattern"), Some(44_100)).unwrap();
    let (_, sizes) = all_blocks(&mut studio);
    assert!(sizes.iter().all(|&n| (1..=BLOCK_FRAMES).contains(&n)));
    assert_eq!(sizes.iter().sum::<usize>(), studio.total());
    assert_eq!(studio.position(), studio.total());
    // Six notes start and six end: some blocks are cut short for them.
    assert!(sizes[..sizes.len() - 1].iter().any(|&n| n < BLOCK_FRAMES));
    // And after the end there is nothing, however often it is asked.
    assert!(studio.next_block().is_none());
    assert!(studio.next_block().is_none());
}

#[test]
fn rendering_a_block_never_allocates() {
    // The densest probe: sampled orchestra, synths, four reverbs, a delay,
    // a compressor and the limiter, with notes starting inside the span.
    let mut studio = Studio::open(probe_path("studio_limiter"), None).unwrap();
    let before = CALLS.with(Cell::get);
    let mut peak = 0.0_f32;
    while let Some((left, right)) = studio.next_block() {
        for sample in left.iter().chain(right) {
            peak = peak.max(sample.abs());
        }
    }
    let calls = CALLS.with(Cell::get) - before;
    assert!(peak > 0.1, "the probe is not silent: {peak}");
    assert_eq!(calls, 0, "allocator calls while rendering blocks");
}

#[test]
fn a_studio_can_be_opened_here_and_rendered_on_another_thread() {
    let mut studio = Studio::open(probe_path("studio_tuning"), None).unwrap();
    let expected = render_score(probe_path("studio_tuning"), None).unwrap();
    let lead_in = studio.lead_in();
    let frames = std::thread::spawn(move || all_blocks(&mut studio).0)
        .join()
        .unwrap();
    assert!(frames[lead_in * 2..] == *expected.frames());
}

#[test]
fn a_bad_score_fails_to_open_and_says_why() {
    let err = Studio::open(probe_path("no_such_probe"), None).unwrap_err();
    assert!(err.to_string().contains("cannot open"), "{err}");
    assert!(Studio::open(probe_path("studio_tuning"), Some(u32::MAX)).is_err());
}
