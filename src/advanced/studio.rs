//! The studio a block at a time (`render-advanced` feature).

use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int, c_long};
use std::path::Path;
use std::ptr::NonNull;
use std::sync::Arc;

use super::library::{Library, Sources};
use super::render::{RenderError, LIBRARY};

/// The most frames one block holds (`engine/advanced/studio.h`'s
/// `ST_BLOCK`).
pub const BLOCK_FRAMES: usize = 32;

/// `engine/advanced/studio.h`'s `StStudio`: opaque.
#[repr(C)]
pub(crate) struct StStudio {
    _private: [u8; 0],
}

mod ffi {
    use super::{Sources, StStudio};
    use std::os::raw::{c_char, c_int, c_long};

    extern "C" {
        pub fn sono_studio_open_ex(
            path: *const c_char,
            rate: c_int,
            library: *const c_char,
            how: c_int,
            sources: *const Sources,
            err: *mut c_char,
            errlen: usize,
        ) -> *mut StStudio;
        pub fn st_studio_close(st: *mut StStudio);
        pub fn st_studio_count(st: *const StStudio, target: c_int) -> c_int;
        pub fn st_studio_name(st: *const StStudio, target: c_int, index: c_int) -> *const c_char;
        pub fn st_studio_note_on(
            st: *mut StStudio,
            inst: c_int,
            pitch: f32,
            velocity: c_int,
        ) -> c_int;
        pub fn st_studio_note_off(st: *mut StStudio, inst: c_int, pitch: f32) -> c_int;
        pub fn st_studio_all_off(st: *mut StStudio);
        pub fn st_studio_set(
            st: *mut StStudio,
            target: c_int,
            index: c_int,
            param: c_int,
            value: f32,
        ) -> c_int;
        pub fn st_studio_set_send(
            st: *mut StStudio,
            target: c_int,
            index: c_int,
            aux: c_int,
            db: f32,
        ) -> c_int;
        pub fn st_studio_block(
            st: *mut StStudio,
            left: *mut *const f32,
            right: *mut *const f32,
        ) -> c_int;
        pub fn st_studio_rate(st: *const StStudio) -> c_int;
        pub fn st_studio_is_loop(st: *const StStudio) -> c_int;
        pub fn st_studio_active_voices(st: *const StStudio) -> c_int;
        pub fn st_studio_total(st: *const StStudio) -> c_long;
        pub fn st_studio_position(st: *const StStudio) -> c_long;
        pub fn st_studio_lead_in(st: *const StStudio) -> c_long;
        pub fn st_studio_length(st: *const StStudio) -> c_long;
    }
}

/// What a name or a parameter belongs to: an instrument, a bus, an aux
/// return (each by its place in the score, as [`Studio::find`] gives it),
/// or the master.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Target {
    /// An `inst` of the score.
    Instrument(u8),
    /// A `bus`.
    Bus(u8),
    /// An `aux` return.
    Aux(u8),
    /// The master.
    Master,
}

/// A kind of [`Target`], to look names up in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TargetKind {
    /// Instruments.
    Instrument,
    /// Buses.
    Bus,
    /// Aux returns.
    Aux,
}

impl TargetKind {
    /// The target of this kind whose name is `name`, in `names` as
    /// [`Studio::names`] lists them.
    pub(crate) fn find(self, names: &[String], name: &str) -> Option<Target> {
        let index = u8::try_from(names.iter().position(|n| n == name)?).ok()?;
        Some(match self {
            TargetKind::Instrument => Target::Instrument(index),
            TargetKind::Bus => Target::Bus(index),
            TargetKind::Aux => Target::Aux(index),
        })
    }
}

impl Target {
    fn raw(self) -> (c_int, c_int) {
        match self {
            Target::Instrument(i) => (0, c_int::from(i)),
            Target::Bus(i) => (1, c_int::from(i)),
            Target::Aux(i) => (2, c_int::from(i)),
            Target::Master => (3, 0),
        }
    }
}

/// A parameter that can be moved while the studio plays.
///
/// Every value is an offset, added to what the score wrote. The first
/// three are the ones a `ramp` line automates. The rest are an
/// instrument's: its pan, and values of its patch, each in the unit of its
/// patch key (`docs/advanced.md`) and held to that key's range.
///
/// A synth's voices read their patch as they sound, so a move is heard on
/// the notes already held. A sampled instrument has only pan and the four
/// envelope values, and its envelope is taken when a note starts: a move
/// is heard from the next note.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Param {
    /// Level, in dB. Every target has it.
    Gain,
    /// Filter cutoff, in octaves.
    Cutoff,
    /// Pitch, in cents.
    Pitch,
    /// Stereo position: -1 left to 1 right in all, after the offset.
    Pan,
    /// Filter resonance (`res`), 0 to 1.
    Resonance,
    /// Amplitude envelope attack, in seconds.
    Attack,
    /// Amplitude envelope decay, in seconds.
    Decay,
    /// Amplitude envelope sustain level, 0 to 1.
    Sustain,
    /// Amplitude envelope release, in seconds.
    Release,
    /// Filter envelope depth (`fenv`), in octaves.
    FilterEnv,
    /// Filter envelope attack (`fattack`), in seconds.
    FilterAttack,
    /// Filter envelope decay (`fdecay`), in seconds.
    FilterDecay,
    /// Filter envelope sustain (`fsustain`), 0 to 1.
    FilterSustain,
    /// Filter envelope release (`frelease`), in seconds.
    FilterRelease,
    /// Saturation before the filter (`drive`), 0 to 1.
    Drive,
    /// The sine an octave down (`sub`), 0 to 1.
    Sub,
    /// White noise (`noise`), 0 to 1.
    Noise,
    /// Pulse width (`pw`), 0.05 to 0.95.
    PulseWidth,
    /// LFO 1's rate, in Hz.
    Lfo1Rate,
    /// LFO 1 to pitch (`lfo1_pitch`), in cents.
    Lfo1Pitch,
    /// LFO 1 to cutoff (`lfo1_cutoff`), in octaves.
    Lfo1Cutoff,
    /// LFO 1 to level (`lfo1_amp`), 0 to 1.
    Lfo1Amp,
    /// LFO 2's rate, in Hz.
    Lfo2Rate,
    /// LFO 2 to pitch, in cents.
    Lfo2Pitch,
    /// LFO 2 to cutoff, in octaves.
    Lfo2Cutoff,
    /// LFO 2 to level, 0 to 1.
    Lfo2Amp,
    /// Glide time (`glide`), in seconds.
    Glide,
}

impl Param {
    /// Every parameter, in the studio's order.
    pub const ALL: [Param; 27] = [
        Param::Gain,
        Param::Cutoff,
        Param::Pitch,
        Param::Pan,
        Param::Resonance,
        Param::Attack,
        Param::Decay,
        Param::Sustain,
        Param::Release,
        Param::FilterEnv,
        Param::FilterAttack,
        Param::FilterDecay,
        Param::FilterSustain,
        Param::FilterRelease,
        Param::Drive,
        Param::Sub,
        Param::Noise,
        Param::PulseWidth,
        Param::Lfo1Rate,
        Param::Lfo1Pitch,
        Param::Lfo1Cutoff,
        Param::Lfo1Amp,
        Param::Lfo2Rate,
        Param::Lfo2Pitch,
        Param::Lfo2Cutoff,
        Param::Lfo2Amp,
        Param::Glide,
    ];
}

/// A note or a parameter change was refused: the studio is not live, the
/// target does not exist or has no such parameter, or a value is out of
/// range.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refused;

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the studio refused: not live, no such target or parameter, or out of range")
    }
}

impl std::error::Error for Refused {}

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
    live: bool,
    /// The library whose sets the studio reads, if it was opened in one:
    /// held so that they outlive it.
    library: Option<Arc<Library>>,
}

/// How a studio is opened (`sonomorph_studio.h`'s `SONO_OPEN_*`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Open {
    /// To render: `st_studio_open`.
    Render = 0,
    /// To be played, its notes once: `st_studio_open_live`.
    Live = 1,
    /// To be played, a `loop on` score's notes every pass:
    /// `st_studio_open_live_loop`.
    LiveLooping = 2,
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
        Self::open_as(path, rate, library, Open::Render)
    }

    /// As [`open`](Self::open), in a [`Library`]: the sample maps the
    /// score names are the library's, decoded once for every studio
    /// opened in it, and the files are read as the library reads them
    /// (from the program's bytes, for a library opened
    /// [from files](Library::open_from)). The blocks are the same.
    ///
    /// # Errors
    ///
    /// As [`open`](Self::open), and a file the library's source does not
    /// have is an error naming it.
    pub fn open_in(
        path: impl AsRef<Path>,
        rate: Option<u32>,
        library: &Arc<Library>,
    ) -> Result<Self, RenderError> {
        Self::open_in_as(path, rate, library, Open::Render)
    }

    /// Opens the score at `path` to be played: its instruments, buses and
    /// effects are the rig, and [`note_on`](Self::note_on),
    /// [`note_off`](Self::note_off) and [`set`](Self::set) play it.
    ///
    /// A live studio needs no `length`, never ends
    /// ([`next_block`](Self::next_block) is always `Some`) and does not
    /// loop. The notes the score holds, if any, play once from the start,
    /// under the player's; [`open_live_looping`](Self::open_live_looping)
    /// plays a `loop on` score's again every pass.
    ///
    /// ```no_run
    /// use sonomorph::advanced::{Param, Studio, Target, TargetKind};
    ///
    /// let mut studio = Studio::open_live("rig.score", None)?;
    /// let bass = studio.find(TargetKind::Instrument, "band_bass").expect("in the rig");
    /// let Target::Instrument(bass_index) = bass else { unreachable!() };
    /// studio.note_on(bass_index, 33.0, 110)?;       // A1
    /// studio.set(bass, Param::Cutoff, 1.5)?;        // open the filter
    /// let (left, _right) = studio.next_block().expect("a live studio never ends");
    /// # let _ = left;
    /// studio.note_off(bass_index, 33.0);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    ///
    /// As [`render_score`](super::render_score), but for a missing
    /// `length`.
    pub fn open_live(path: impl AsRef<Path>, rate: Option<u32>) -> Result<Self, RenderError> {
        Self::open_as(path, rate, Some(Path::new(LIBRARY)), Open::Live)
    }

    /// As [`open_live`](Self::open_live), with `library` the directory
    /// `@library/` paths resolve against (`None`: no library).
    ///
    /// # Errors
    ///
    /// As [`open_live`](Self::open_live).
    pub fn open_live_with(
        path: impl AsRef<Path>,
        rate: Option<u32>,
        library: Option<&Path>,
    ) -> Result<Self, RenderError> {
        Self::open_as(path, rate, library, Open::Live)
    }

    /// As [`open_live`](Self::open_live), in a [`Library`]
    /// ([`open_in`](Self::open_in) says what that changes).
    ///
    /// # Errors
    ///
    /// As [`open_live`](Self::open_live) and [`open_in`](Self::open_in).
    pub fn open_live_in(
        path: impl AsRef<Path>,
        rate: Option<u32>,
        library: &Arc<Library>,
    ) -> Result<Self, RenderError> {
        Self::open_in_as(path, rate, library, Open::Live)
    }

    /// As [`open_live`](Self::open_live), but a `loop on` score repeats
    /// without end: every pass plays its notes again, with the same seeds
    /// and round robins as the passes of
    /// [`render_score`](super::render_score), and the effects run on
    /// across the seam, so a reverb's tail or an echo lands in the next
    /// pass exactly as it does in the rendered loop. From the pass the
    /// render keeps on, the blocks are the render's, sample for sample.
    ///
    /// Such a score needs its `length`: [`length`](Self::length) is one
    /// pass, [`is_loop`](Self::is_loop) is `true`, and the passes start
    /// [`lead_in`](Self::lead_in) frames in, one `length` apart. The
    /// player's own notes and [`set`](Self::set) work as in any live
    /// studio. A score without `loop on` plays as
    /// [`open_live`](Self::open_live)'s: once, from the start.
    ///
    /// # Errors
    ///
    /// As [`open_live`](Self::open_live), and a `loop on` score without a
    /// `length` is refused.
    pub fn open_live_looping(
        path: impl AsRef<Path>,
        rate: Option<u32>,
    ) -> Result<Self, RenderError> {
        Self::open_as(path, rate, Some(Path::new(LIBRARY)), Open::LiveLooping)
    }

    /// As [`open_live_looping`](Self::open_live_looping), with `library`
    /// the directory `@library/` paths resolve against (`None`: no
    /// library).
    ///
    /// # Errors
    ///
    /// As [`open_live_looping`](Self::open_live_looping).
    pub fn open_live_looping_with(
        path: impl AsRef<Path>,
        rate: Option<u32>,
        library: Option<&Path>,
    ) -> Result<Self, RenderError> {
        Self::open_as(path, rate, library, Open::LiveLooping)
    }

    /// As [`open_live_looping`](Self::open_live_looping), in a
    /// [`Library`] ([`open_in`](Self::open_in) says what that changes):
    /// a theme that loops for as long as it plays, sharing its orchestra
    /// with the next.
    ///
    /// # Errors
    ///
    /// As [`open_live_looping`](Self::open_live_looping) and
    /// [`open_in`](Self::open_in).
    pub fn open_live_looping_in(
        path: impl AsRef<Path>,
        rate: Option<u32>,
        library: &Arc<Library>,
    ) -> Result<Self, RenderError> {
        Self::open_in_as(path, rate, library, Open::LiveLooping)
    }

    fn open_as(
        path: impl AsRef<Path>,
        rate: Option<u32>,
        library: Option<&Path>,
        how: Open,
    ) -> Result<Self, RenderError> {
        Self::open_raw(path.as_ref(), rate, library, how, None)
    }

    fn open_in_as(
        path: impl AsRef<Path>,
        rate: Option<u32>,
        library: &Arc<Library>,
        how: Open,
    ) -> Result<Self, RenderError> {
        let sources = library.sources();
        let mut studio = Self::open_raw(
            path.as_ref(),
            rate,
            Some(library.dir()),
            how,
            Some(&sources),
        )?;
        studio.library = Some(Arc::clone(library));
        Ok(studio)
    }

    /// The one open: `sources`, if any, outlive the call, and their
    /// contexts outlive the studio (the caller keeps the `Arc`).
    fn open_raw(
        path: &Path,
        rate: Option<u32>,
        library: Option<&Path>,
        how: Open,
        sources: Option<&Sources>,
    ) -> Result<Self, RenderError> {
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
        let live = how != Open::Render;
        // SAFETY: every pointer is valid for the call; `err` is a buffer of
        // the length given; the sources' contexts outlive the studio.
        let raw = unsafe {
            ffi::sono_studio_open_ex(
                c_path.as_ptr(),
                rate,
                c_library.as_ref().map_or(std::ptr::null(), |l| l.as_ptr()),
                how as c_int,
                sources.map_or(std::ptr::null(), |s| s as *const Sources),
                err.as_mut_ptr(),
                err.len(),
            )
        };
        NonNull::new(raw)
            .map(|raw| Studio {
                raw,
                live,
                library: None,
            })
            .ok_or_else(|| {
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

    /// The names of the score's instruments, buses or aux returns, in
    /// order: a name's place is its index in a [`Target`].
    pub fn names(&self, kind: TargetKind) -> Vec<String> {
        let target = kind as c_int;
        // SAFETY: `raw` is a live studio.
        let count = unsafe { ffi::st_studio_count(self.raw.as_ptr(), target) };
        (0..count)
            .map(|index| {
                // SAFETY: `index` is below the count, so the studio returns
                // a NUL-terminated name inside its own state.
                unsafe { CStr::from_ptr(ffi::st_studio_name(self.raw.as_ptr(), target, index)) }
                    .to_string_lossy()
                    .into_owned()
            })
            .collect()
    }

    /// The instrument, bus or aux return of that name.
    pub fn find(&self, kind: TargetKind, name: &str) -> Option<Target> {
        kind.find(&self.names(kind), name)
    }

    /// Starts a note on an instrument, from the next block: `pitch` is a
    /// MIDI note number, 0 to 127, and may be fractional; `velocity` is 1
    /// to 127. Polyphony, voice stealing and a mono instrument's legato
    /// are the score's. Does not allocate.
    ///
    /// # Errors
    ///
    /// [`Refused`] when the studio is not live, there is no such
    /// instrument, or the pitch or velocity is out of range.
    pub fn note_on(&mut self, instrument: u8, pitch: f32, velocity: u8) -> Result<(), Refused> {
        // SAFETY: `raw` is a live studio; the studio checks every argument.
        let status = unsafe {
            ffi::st_studio_note_on(
                self.raw.as_ptr(),
                c_int::from(instrument),
                pitch,
                c_int::from(velocity),
            )
        };
        if status == 0 {
            Ok(())
        } else {
            Err(Refused)
        }
    }

    /// Releases the live notes of that pitch on that instrument, and says
    /// how many there were. A mono instrument answers to the pitch it was
    /// last given.
    pub fn note_off(&mut self, instrument: u8, pitch: f32) -> usize {
        // SAFETY: as `note_on`.
        let found =
            unsafe { ffi::st_studio_note_off(self.raw.as_ptr(), c_int::from(instrument), pitch) };
        usize::try_from(found).unwrap_or(0)
    }

    /// Releases every live note.
    pub fn all_notes_off(&mut self) {
        // SAFETY: `raw` is a live studio.
        unsafe { ffi::st_studio_all_off(self.raw.as_ptr()) };
    }

    /// Moves a parameter: an offset added to what the score says, as a
    /// `ramp` line would add it ([`Param`] gives the units and what an
    /// instrument of each kind has). It gets there over a few
    /// milliseconds, so a turned knob does not step.
    ///
    /// # Errors
    ///
    /// [`Refused`] when the studio is not live, the target does not exist
    /// or has no such parameter (everything but gain is an instrument's,
    /// and most of a patch is a synth's), or the value is not a number
    /// within a million of zero.
    pub fn set(&mut self, target: Target, param: Param, value: f32) -> Result<(), Refused> {
        let (kind, index) = target.raw();
        // SAFETY: `raw` is a live studio; the studio checks every argument.
        let status =
            unsafe { ffi::st_studio_set(self.raw.as_ptr(), kind, index, param as c_int, value) };
        if status == 0 {
            Ok(())
        } else {
            Err(Refused)
        }
    }

    /// Moves a send's level: `db` is added to the level the score gave
    /// the send from `from` (an instrument or a bus) to the aux return
    /// `aux`. Smoothed like every parameter.
    ///
    /// # Errors
    ///
    /// [`Refused`] when the studio is not live, `from` is not an
    /// instrument or a bus, or the score has no such send: a rig that
    /// wants a send to open up declares it, however low (`send=hall:-60`).
    pub fn set_send(&mut self, from: Target, aux: u8, db: f32) -> Result<(), Refused> {
        let (kind, index) = from.raw();
        // SAFETY: `raw` is a live studio; the studio checks every argument.
        let status = unsafe {
            ffi::st_studio_set_send(self.raw.as_ptr(), kind, index, c_int::from(aux), db)
        };
        if status == 0 {
            Ok(())
        } else {
            Err(Refused)
        }
    }

    /// The rate the blocks are rendered at, in Hz.
    pub fn sample_rate(&self) -> u32 {
        // SAFETY: `raw` is a live studio (as in every getter below).
        u32::try_from(unsafe { ffi::st_studio_rate(self.raw.as_ptr()) }).unwrap_or(0)
    }

    /// Whether the studio was opened to be played
    /// ([`open_live`](Self::open_live)).
    pub fn is_live(&self) -> bool {
        self.live
    }

    /// Whether the score is a loop (`loop on`). A live studio loops only
    /// when opened with [`open_live_looping`](Self::open_live_looping).
    pub fn is_loop(&self) -> bool {
        unsafe { ffi::st_studio_is_loop(self.raw.as_ptr()) != 0 }
    }

    /// The voices sounding now: every note held, releasing or fading out
    /// after being stolen, on every instrument, out of the 256 the studio
    /// holds. The cost of a block is close to linear in it (the voices'
    /// work dominates; the buses, auxes and master are a constant), so a
    /// program reads it to see the load coming and hold a cue or lower
    /// its polyphony before a block overruns, not after. Counted over a
    /// fixed array: allocates nothing, so it may be read where a block
    /// is rendered.
    pub fn active_voices(&self) -> usize {
        usize::try_from(unsafe { ffi::st_studio_active_voices(self.raw.as_ptr()) }).unwrap_or(0)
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
    /// them, for its seam. A live studio that does not loop has no end,
    /// and answers with all the frames it will ever render.
    pub fn length(&self) -> usize {
        frames(unsafe { ffi::st_studio_length(self.raw.as_ptr()) })
    }
}

fn frames(count: c_long) -> usize {
    usize::try_from(count).unwrap_or(0)
}

impl Drop for Studio {
    fn drop(&mut self) {
        // SAFETY: frees what the open allocated, once. A set lent by a
        // library is left to it, and `library` is released after this.
        unsafe { ffi::st_studio_close(self.raw.as_ptr()) };
    }
}
