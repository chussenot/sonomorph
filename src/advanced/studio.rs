//! The studio a block at a time (`render-advanced` feature).

use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int, c_long};
use std::path::Path;
use std::ptr::NonNull;

use super::render::{RenderError, LIBRARY};

/// The most frames one block holds (`engine/advanced/studio.h`'s
/// `ST_BLOCK`).
pub const BLOCK_FRAMES: usize = 32;

/// `engine/advanced/studio.h`'s `StStudio`: opaque.
#[repr(C)]
struct StStudio {
    _private: [u8; 0],
}

mod ffi {
    use super::StStudio;
    use std::os::raw::{c_char, c_int, c_long};

    extern "C" {
        pub fn st_studio_open(
            path: *const c_char,
            rate: c_int,
            library: *const c_char,
            err: *mut c_char,
            errlen: usize,
        ) -> *mut StStudio;
        pub fn st_studio_close(st: *mut StStudio);
        pub fn st_studio_block(
            st: *mut StStudio,
            left: *mut *const f32,
            right: *mut *const f32,
        ) -> c_int;
        pub fn st_studio_rate(st: *const StStudio) -> c_int;
        pub fn st_studio_is_loop(st: *const StStudio) -> c_int;
        pub fn st_studio_total(st: *const StStudio) -> c_long;
        pub fn st_studio_position(st: *const StStudio) -> c_long;
        pub fn st_studio_lead_in(st: *const StStudio) -> c_long;
        pub fn st_studio_length(st: *const StStudio) -> c_long;
    }
}

/// A score opened in the studio, rendered a block at a time.
///
/// [`render_score`](super::render_score) is this, run to its end: it drops
/// the [lead-in](Self::lead_in), keeps the [length](Self::length), and
/// closes a loop's seam. A program that wants the audio as it is made asks
/// for the blocks itself.
///
/// Opening does all the slow work (reading files, decoding samples,
/// building reverbs, scheduling notes). After that,
/// [`next_block`](Self::next_block) neither allocates nor locks nor touches
/// a file, so it can be called from an audio callback.
///
/// ```no_run
/// use sonomorph::advanced::Studio;
///
/// let mut studio = Studio::open("theme.score", None)?;
/// let mut frames = 0;
/// while let Some((left, right)) = studio.next_block() {
///     assert_eq!(left.len(), right.len());
///     frames += left.len();
/// }
/// assert_eq!(frames, studio.total());
/// # Ok::<(), sonomorph::advanced::RenderError>(())
/// ```
#[derive(Debug)]
pub struct Studio {
    raw: NonNull<StStudio>,
}

// SAFETY: the studio's state is one heap block with no thread affinity and
// no shared statics (`engine/advanced/PROVENANCE.md`, "Reentrant"); moving
// it to another thread, such as an audio callback's, is sound. It is not
// `Sync`: every call that renders takes `&mut self`.
unsafe impl Send for Studio {}

impl Studio {
    /// Opens the score at `path` with this crate's instrument library, at
    /// `rate` Hz or at the score's own rate when `rate` is `None`.
    ///
    /// # Errors
    ///
    /// As [`render_score`](super::render_score).
    pub fn open(path: impl AsRef<Path>, rate: Option<u32>) -> Result<Self, RenderError> {
        Self::open_with(path, rate, Some(Path::new(LIBRARY)))
    }

    /// As [`open`](Self::open), with `library` the directory `@library/`
    /// paths resolve against (`None`: no library).
    ///
    /// # Errors
    ///
    /// As [`render_score`](super::render_score).
    pub fn open_with(
        path: impl AsRef<Path>,
        rate: Option<u32>,
        library: Option<&Path>,
    ) -> Result<Self, RenderError> {
        let path = path.as_ref();
        let rate = match rate {
            None => 0,
            Some(rate) => c_int::try_from(rate)
                .ok()
                .filter(|&r| r > 0)
                .ok_or(RenderError::SampleRate(rate))?,
        };
        let c_text = |p: &Path| {
            p.to_str()
                .and_then(|text| CString::new(text).ok())
                .ok_or_else(|| RenderError::Path(p.to_owned()))
        };
        let c_path = c_text(path)?;
        let c_library = library.map(c_text).transpose()?;
        let mut err = [0 as c_char; 512];
        // SAFETY: every pointer is valid for the call; `err` is a buffer of
        // the length given.
        let raw = unsafe {
            ffi::st_studio_open(
                c_path.as_ptr(),
                rate,
                c_library.as_ref().map_or(std::ptr::null(), |l| l.as_ptr()),
                err.as_mut_ptr(),
                err.len(),
            )
        };
        NonNull::new(raw).map(|raw| Studio { raw }).ok_or_else(|| {
            // SAFETY: the studio writes a NUL-terminated message on failure,
            // and the buffer started zeroed.
            let why = unsafe { CStr::from_ptr(err.as_ptr()) }
                .to_string_lossy()
                .into_owned();
            RenderError::Score(if why.is_empty() {
                format!("{}: the studio could not open it", path.display())
            } else {
                why
            })
        })
    }

    /// Renders the next block: the left and the right channel, 1 to
    /// [`BLOCK_FRAMES`] frames each (fewer where a note starts or ends
    /// inside the block, so every note is sample-accurate). `None` once
    /// [`total`](Self::total) frames have been rendered.
    ///
    /// Does not allocate, lock or block.
    pub fn next_block(&mut self) -> Option<(&[f32], &[f32])> {
        let mut left = std::ptr::null();
        let mut right = std::ptr::null();
        // SAFETY: `raw` is a live studio; the out-pointers are valid.
        let frames = unsafe { ffi::st_studio_block(self.raw.as_ptr(), &mut left, &mut right) };
        let frames = usize::try_from(frames).ok().filter(|&n| n > 0)?;
        debug_assert!(frames <= BLOCK_FRAMES);
        // SAFETY: the studio returned `frames` valid samples at each
        // pointer, inside its own state, untouched until the next call to
        // `st_studio_block`, which the borrow of `self` rules out.
        Some(unsafe {
            (
                std::slice::from_raw_parts(left, frames),
                std::slice::from_raw_parts(right, frames),
            )
        })
    }

    /// The rate the blocks are rendered at, in Hz.
    pub fn sample_rate(&self) -> u32 {
        // SAFETY: `raw` is a live studio (as in every getter below).
        u32::try_from(unsafe { ffi::st_studio_rate(self.raw.as_ptr()) }).unwrap_or(0)
    }

    /// Whether the score is a loop (`loop on`).
    pub fn is_loop(&self) -> bool {
        unsafe { ffi::st_studio_is_loop(self.raw.as_ptr()) != 0 }
    }

    /// The frames [`next_block`](Self::next_block) renders in all.
    pub fn total(&self) -> usize {
        frames(unsafe { ffi::st_studio_total(self.raw.as_ptr()) })
    }

    /// The frames rendered so far.
    pub fn position(&self) -> usize {
        frames(unsafe { ffi::st_studio_position(self.raw.as_ptr()) })
    }

    /// The frames before the score proper: the master limiter's latency
    /// and, for a loop, its warm-up passes.
    /// [`render_score`](super::render_score) drops them.
    pub fn lead_in(&self) -> usize {
        frames(unsafe { ffi::st_studio_lead_in(self.raw.as_ptr()) })
    }

    /// The frames of the piece and its tail, or of one pass of a loop:
    /// what [`render_score`](super::render_score) keeps, from
    /// [`lead_in`](Self::lead_in) on. A loop renders a little more after
    /// them, for its seam.
    pub fn length(&self) -> usize {
        frames(unsafe { ffi::st_studio_length(self.raw.as_ptr()) })
    }
}

fn frames(count: c_long) -> usize {
    usize::try_from(count).unwrap_or(0)
}

impl Drop for Studio {
    fn drop(&mut self) {
        // SAFETY: frees what `st_studio_open` allocated, once.
        unsafe { ffi::st_studio_close(self.raw.as_ptr()) };
    }
}
