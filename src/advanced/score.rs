//! A parsed `.score`, for a program that asks about one without rendering
//! it (`render-advanced` feature): its tempo map, its instruments, buses
//! and aux returns, and the files it reads.
//!
//! The view is read through structs Sonomorph owns
//! (`engine/advanced/sonomorph_score.h`), never through the parser's own
//! layout, and copied into plain Rust data at [`Score::open`]: a `Score`
//! holds no C state. Parsing reads the score and its includes and stops
//! there: no sample is decoded, no effect is built, no note is scheduled,
//! so it costs what reading the text costs.
//!
//! Two needs shaped it. A player that drives a rig wants the tempo as the
//! render would use it, includes and all, without reading the text by
//! hand ([`Score::bpm_at`]). A build that caches renders wants the exact
//! list of files a score depends on, to key the cache on their contents
//! instead of hashing every file in sight ([`Score::inputs`]).

use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int};
use std::path::{Path, PathBuf};

use super::render::{RenderError, LIBRARY};
use super::studio::StStudio;

mod ffi {
    use super::StStudio;
    use std::os::raw::{c_char, c_int};

    #[repr(C)]
    pub struct ScoreInfo {
        pub title: [u8; 128],
        pub rate: c_int,
        pub looped: c_int,
        pub length: f64,
        pub tail: f64,
        pub tempo_count: c_int,
        pub instrument_count: c_int,
        pub bus_count: c_int,
        pub aux_count: c_int,
        pub note_count: c_int,
        pub ramp_count: c_int,
        pub input_count: c_int,
        pub has_limit: c_int,
        pub limit_db: f32,
        pub limit_true_peak: c_int,
        pub master_gain_db: f32,
    }

    #[repr(C)]
    pub struct TempoInfo {
        pub beat: f64,
        pub bpm: f64,
    }

    #[repr(C)]
    pub struct InstrumentInfo {
        pub name: [u8; 32],
        pub kind: c_int,
        pub bus: c_int,
        pub gain_db: f32,
        pub pan: f32,
        pub polyphony: c_int,
        pub send_count: c_int,
        pub sample_map: [u8; 512],
    }

    #[repr(C)]
    pub struct BusInfo {
        pub name: [u8; 32],
        pub gain_db: f32,
        pub eq_count: c_int,
        pub has_comp: c_int,
        pub key: c_int,
        pub send_count: c_int,
    }

    #[repr(C)]
    pub struct AuxInfo {
        pub name: [u8; 32],
        pub kind: c_int,
        pub gain_db: f32,
    }

    extern "C" {
        pub fn sono_score_parse(
            path: *const c_char,
            library: *const c_char,
            err: *mut c_char,
            errlen: usize,
        ) -> *mut StStudio;
        pub fn st_studio_close(st: *mut StStudio);
        pub fn sono_score_info(st: *const StStudio, out: *mut ScoreInfo);
        pub fn sono_score_tempo(st: *const StStudio, index: c_int, out: *mut TempoInfo) -> c_int;
        pub fn sono_score_instrument(
            st: *const StStudio,
            index: c_int,
            out: *mut InstrumentInfo,
        ) -> c_int;
        pub fn sono_score_bus(st: *const StStudio, index: c_int, out: *mut BusInfo) -> c_int;
        pub fn sono_score_aux(st: *const StStudio, index: c_int, out: *mut AuxInfo) -> c_int;
        pub fn sono_score_input(
            st: *const StStudio,
            index: c_int,
            kind: *mut c_int,
        ) -> *const c_char;
        #[cfg(test)]
        pub fn sono_score_view_size(which: c_int) -> std::os::raw::c_long;
    }
}

/// A `tempo <beat> <bpm>` line, placed by its include's `at=`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TempoChange {
    /// From this beat on.
    pub beat: f64,
    /// Beats per minute.
    pub bpm: f64,
}

/// What an instrument is.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum InstrumentKind {
    /// `synth`: the analog-style voice.
    Synth,
    /// `sfz=`: the sampler, over this map, resolved as the render reads
    /// it.
    Sampler {
        /// The resolved path of the `.sfz` map.
        sample_map: PathBuf,
    },
}

/// An `inst` line.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Instrument {
    /// Its name.
    pub name: String,
    /// What it is.
    pub kind: InstrumentKind,
    /// The bus it plays into, as an index into [`Score::buses`].
    pub bus: usize,
    /// `gain=`, in dB.
    pub gain_db: f32,
    /// `pan=`, -1 to 1.
    pub pan: f32,
    /// `poly=`: how many voices it may hold.
    pub polyphony: usize,
    /// How many `send=` it declares.
    pub sends: usize,
}

/// A `bus` line, or the default `main` bus where a score declares none.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Bus {
    /// Its name.
    pub name: String,
    /// `gain=`, in dB.
    pub gain_db: f32,
    /// How many `eq` bands it has.
    pub eq_bands: usize,
    /// Whether it has a compressor.
    pub compressor: bool,
    /// The instrument keying the compressor (a sidechain), as an index
    /// into [`Score::instruments`].
    pub sidechain: Option<usize>,
    /// How many `send=` it declares.
    pub sends: usize,
}

/// What an aux return is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum AuxKind {
    /// A reverb.
    Reverb,
    /// A delay.
    Delay,
}

/// An `aux` line.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Aux {
    /// Its name.
    pub name: String,
    /// What it is.
    pub kind: AuxKind,
    /// Its return level, in dB.
    pub gain_db: f32,
}

/// What a file the score reads is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum InputKind {
    /// The score itself.
    Score,
    /// A file an `include` names, at any depth.
    Include,
    /// A sample map an `sfz=` names. The samples the map names are not
    /// listed: they are the library's, read when the score is opened.
    SampleMap,
    /// A recorded cabinet a bus's `cab_ir=` names (FLAC), read when the
    /// score is opened.
    ImpulseResponse,
}

/// A file the parse read, as the render would read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Input {
    /// Its path, resolved: against the including file's directory, or
    /// against the library for `@library/`.
    pub path: PathBuf,
    /// What it is.
    pub kind: InputKind,
}

/// A `.score` parsed and not rendered: what it declares.
///
/// ```no_run
/// use sonomorph::advanced::score::{InputKind, Score};
///
/// let score = Score::open("theme.score")?;
/// println!("{} at {} bpm, {} beats", score.title(), score.bpm_at(0.0), score.length_beats());
/// for input in score.inputs().iter().filter(|i| i.kind == InputKind::Include) {
///     println!("includes {}", input.path.display());
/// }
/// # Ok::<(), sonomorph::advanced::RenderError>(())
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct Score {
    title: String,
    rate: u32,
    looped: bool,
    length_beats: f64,
    tail_secs: f64,
    tempo: Vec<TempoChange>,
    instruments: Vec<Instrument>,
    buses: Vec<Bus>,
    auxes: Vec<Aux>,
    inputs: Vec<Input>,
    notes: usize,
    ramps: usize,
    limit_db: Option<f32>,
    limit_true_peak: bool,
    master_gain_db: f32,
}

fn text(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

fn count(n: c_int) -> usize {
    usize::try_from(n).unwrap_or(0)
}

impl Score {
    /// Parses the score at `path`, with `@library/` paths resolving
    /// against this crate's instrument library ([`LIBRARY`]).
    ///
    /// # Errors
    ///
    /// [`RenderError::Score`] for a file that cannot be read or parsed
    /// (with its file and line); [`RenderError::Path`] for a path that
    /// cannot reach C. A missing `length` is not an error here: a rig has
    /// none.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, RenderError> {
        Self::open_with(path, Some(Path::new(LIBRARY)))
    }

    /// As [`open`](Self::open), with `library` the directory `@library/`
    /// paths resolve against (`None`: no library, and such a path is
    /// listed as written).
    ///
    /// # Errors
    ///
    /// As [`open`](Self::open).
    pub fn open_with(path: impl AsRef<Path>, library: Option<&Path>) -> Result<Self, RenderError> {
        let c_text = |p: &Path| {
            p.to_str()
                .and_then(|text| CString::new(text).ok())
                .ok_or_else(|| RenderError::Path(p.to_owned()))
        };
        let c_path = c_text(path.as_ref())?;
        let c_library = library.map(c_text).transpose()?;
        let mut err = [0 as c_char; 512];
        // SAFETY: the strings are NUL-terminated and outlive the call; `err`
        // is a buffer of the length given.
        let raw = unsafe {
            ffi::sono_score_parse(
                c_path.as_ptr(),
                c_library.as_ref().map_or(std::ptr::null(), |l| l.as_ptr()),
                err.as_mut_ptr(),
                err.len(),
            )
        };
        if raw.is_null() {
            // SAFETY: C wrote a NUL-terminated message into `err`.
            let why = unsafe { CStr::from_ptr(err.as_ptr()) };
            return Err(RenderError::Score(why.to_string_lossy().into_owned()));
        }
        let score = Self::read(raw);
        // SAFETY: `raw` came from `sono_score_parse` and is closed once.
        unsafe { ffi::st_studio_close(raw) };
        Ok(score)
    }

    /// Copies everything out of the parsed score.
    fn read(raw: *const StStudio) -> Self {
        // SAFETY (throughout): `raw` is a parsed score, valid for the
        // whole of this function; every `out` is a view struct of the size
        // the C side writes (`the_rust_views_have_the_c_views_sizes`), and
        // every index is below the count the C side reported.
        let info = unsafe {
            let mut out = std::mem::MaybeUninit::<ffi::ScoreInfo>::uninit();
            ffi::sono_score_info(raw, out.as_mut_ptr());
            out.assume_init()
        };
        let tempo = (0..info.tempo_count)
            .filter_map(|i| unsafe {
                let mut out = std::mem::MaybeUninit::<ffi::TempoInfo>::uninit();
                (ffi::sono_score_tempo(raw, i, out.as_mut_ptr()) == 0).then(|| {
                    let t = out.assume_init();
                    TempoChange {
                        beat: t.beat,
                        bpm: t.bpm,
                    }
                })
            })
            .collect();
        let instruments = (0..info.instrument_count)
            .filter_map(|i| unsafe {
                let mut out = std::mem::MaybeUninit::<ffi::InstrumentInfo>::uninit();
                (ffi::sono_score_instrument(raw, i, out.as_mut_ptr()) == 0).then(|| {
                    let v = out.assume_init();
                    Instrument {
                        name: text(&v.name),
                        kind: if v.kind == 1 {
                            InstrumentKind::Sampler {
                                sample_map: PathBuf::from(text(&v.sample_map)),
                            }
                        } else {
                            InstrumentKind::Synth
                        },
                        bus: count(v.bus),
                        gain_db: v.gain_db,
                        pan: v.pan,
                        polyphony: count(v.polyphony),
                        sends: count(v.send_count),
                    }
                })
            })
            .collect();
        let buses = (0..info.bus_count)
            .filter_map(|i| unsafe {
                let mut out = std::mem::MaybeUninit::<ffi::BusInfo>::uninit();
                (ffi::sono_score_bus(raw, i, out.as_mut_ptr()) == 0).then(|| {
                    let v = out.assume_init();
                    Bus {
                        name: text(&v.name),
                        gain_db: v.gain_db,
                        eq_bands: count(v.eq_count),
                        compressor: v.has_comp != 0,
                        sidechain: usize::try_from(v.key).ok(),
                        sends: count(v.send_count),
                    }
                })
            })
            .collect();
        let auxes = (0..info.aux_count)
            .filter_map(|i| unsafe {
                let mut out = std::mem::MaybeUninit::<ffi::AuxInfo>::uninit();
                (ffi::sono_score_aux(raw, i, out.as_mut_ptr()) == 0).then(|| {
                    let v = out.assume_init();
                    Aux {
                        name: text(&v.name),
                        kind: if v.kind == 1 {
                            AuxKind::Delay
                        } else {
                            AuxKind::Reverb
                        },
                        gain_db: v.gain_db,
                    }
                })
            })
            .collect();
        let inputs = (0..info.input_count)
            .filter_map(|i| unsafe {
                let mut kind: c_int = 0;
                let path = ffi::sono_score_input(raw, i, &mut kind);
                (!path.is_null()).then(|| Input {
                    path: PathBuf::from(CStr::from_ptr(path).to_string_lossy().into_owned()),
                    kind: match kind {
                        0 => InputKind::Score,
                        1 => InputKind::Include,
                        3 => InputKind::ImpulseResponse,
                        _ => InputKind::SampleMap,
                    },
                })
            })
            .collect();
        Self {
            title: text(&info.title),
            rate: u32::try_from(info.rate).unwrap_or(0),
            looped: info.looped != 0,
            length_beats: info.length,
            tail_secs: info.tail,
            tempo,
            instruments,
            buses,
            auxes,
            inputs,
            notes: count(info.note_count),
            ramps: count(info.ramp_count),
            limit_db: (info.has_limit != 0).then_some(info.limit_db),
            limit_true_peak: info.limit_true_peak != 0,
            master_gain_db: info.master_gain_db,
        }
    }

    /// `title <words>`, or empty.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// The rate the score renders at by default, in Hz: its `rate`, or
    /// 48,000.
    pub fn sample_rate(&self) -> u32 {
        self.rate
    }

    /// `loop on`.
    pub fn is_loop(&self) -> bool {
        self.looped
    }

    /// `length`, in beats: the piece, or the loop. 0 where the score has
    /// none (a rig).
    pub fn length_beats(&self) -> f64 {
        self.length_beats
    }

    /// `tail`, in seconds.
    pub fn tail_secs(&self) -> f64 {
        self.tail_secs
    }

    /// The tempo map, sorted by beat, as the render uses it: at least one
    /// change, at beat 0 and 120 bpm where the score writes none. An
    /// include's `at=` is already added to its changes' beats.
    pub fn tempo(&self) -> &[TempoChange] {
        &self.tempo
    }

    /// The tempo at `beat`: the last change at or before it, or the first
    /// change's before any.
    pub fn bpm_at(&self, beat: f64) -> f64 {
        let mut bpm = self.tempo.first().map_or(120.0, |t| t.bpm);
        for change in &self.tempo {
            if change.beat <= beat {
                bpm = change.bpm;
            }
        }
        bpm
    }

    /// Seconds from beat 0 to `beat`, through the tempo map.
    pub fn seconds_at(&self, beat: f64) -> f64 {
        let mut secs = 0.0;
        let mut from = 0.0;
        let mut bpm = self.tempo.first().map_or(120.0, |t| t.bpm);
        for change in &self.tempo {
            if change.beat <= from {
                bpm = change.bpm;
                continue;
            }
            if change.beat >= beat {
                break;
            }
            secs += (change.beat - from) * 60.0 / bpm;
            from = change.beat;
            bpm = change.bpm;
        }
        secs + (beat - from) * 60.0 / bpm
    }

    /// The instruments, in the score's order: the order
    /// [`Studio::names`](super::Studio::names) lists them in.
    pub fn instruments(&self) -> &[Instrument] {
        &self.instruments
    }

    /// The buses, in the score's order; `main` alone where it declares
    /// none.
    pub fn buses(&self) -> &[Bus] {
        &self.buses
    }

    /// The aux returns, in the score's order.
    pub fn auxes(&self) -> &[Aux] {
        &self.auxes
    }

    /// Every file the parse read, in the order it first met them: the
    /// score first, then each include, sample map and `cab_ir=` file once, however many
    /// times it is named. A render depends on these and on the samples
    /// the maps name.
    pub fn inputs(&self) -> &[Input] {
        &self.inputs
    }

    /// The samples the score's sample maps name, resolved as a studio
    /// reads them, each once, in the order the maps first name them:
    /// with [`inputs`](Self::inputs), every file a studio of the score
    /// opens. Read from the maps when called, without decoding anything.
    ///
    /// # Errors
    ///
    /// [`RenderError::Score`] for a map that cannot be read or parsed;
    /// [`RenderError::Path`] for a path that cannot reach C.
    pub fn samples(&self) -> Result<Vec<PathBuf>, RenderError> {
        let mut out = Vec::new();
        for map in self
            .inputs
            .iter()
            .filter(|i| i.kind == InputKind::SampleMap)
        {
            for sample in super::library::samples_of(&map.path)? {
                if !out.contains(&sample) {
                    out.push(sample);
                }
            }
        }
        Ok(out)
    }

    /// How many notes the score and its includes hold.
    pub fn note_count(&self) -> usize {
        self.notes
    }

    /// How many `ramp` lines.
    pub fn ramp_count(&self) -> usize {
        self.ramps
    }

    /// The master limiter's ceiling, if the score has one: in dBFS for
    /// `limit=`, in dBTP for `limit_tp=` (see [`Self::limit_true_peak`]).
    pub fn limit_db(&self) -> Option<f32> {
        self.limit_db
    }

    /// Whether the master limiter holds the true peak (`limit_tp=`, the
    /// peak between samples too) rather than the sample peak (`limit=`).
    /// `false` where the score has no limiter.
    pub fn limit_true_peak(&self) -> bool {
        self.limit_true_peak
    }

    /// The master's gain, in dB.
    pub fn master_gain_db(&self) -> f32 {
        self.master_gain_db
    }
}

#[cfg(test)]
mod tests {
    use super::ffi;
    use std::mem::size_of;

    /// The mirrors above and the C views must agree, or `Score::read`
    /// reads past what C wrote. Same order as `sono_score_view_size`.
    #[test]
    fn the_rust_views_have_the_c_views_sizes() {
        let rust = [
            size_of::<ffi::ScoreInfo>(),
            size_of::<ffi::TempoInfo>(),
            size_of::<ffi::InstrumentInfo>(),
            size_of::<ffi::BusInfo>(),
            size_of::<ffi::AuxInfo>(),
        ];
        for (which, rust) in rust.into_iter().enumerate() {
            // SAFETY: a pure function of its argument.
            let c = unsafe { ffi::sono_score_view_size(which as _) };
            assert_eq!(usize::try_from(c).ok(), Some(rust), "view {which}");
        }
        // SAFETY: as above.
        assert_eq!(unsafe { ffi::sono_score_view_size(5) }, -1);
    }
}
