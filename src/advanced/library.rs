//! Sample sets decoded once and shared by studios, and the files a studio
//! reads supplied by the program (`render-advanced` feature;
//! `docs/library-design.md`).
//!
//! A [`Studio`] opened on its own decodes every sample map its score
//! names and frees them when it closes: two studios of one orchestra hold
//! two copies, and every open pays the decode again. A [`Library`] holds
//! each map's decoded set once, for every studio opened
//! [in it](Studio::open_live_in), for as long as the library lives.
//!
//! The same library can read everything from bytes the program hands it
//! ([`Files`]) instead of the file system, so a shipped binary with the
//! scores, maps and samples embedded plays a rig that exists in no file.

use std::collections::HashMap;
use std::ffi::{c_void, CStr, CString};
use std::os::raw::c_char;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::sync::{Arc, Mutex};

use super::render::{RenderError, LIBRARY};
use super::studio::Studio;

/// `engine/advanced/studio_sampler.h`'s `StSampleSet`: opaque.
#[repr(C)]
pub(crate) struct StSampleSet {
    _private: [u8; 0],
}

/// `engine/advanced/studio_sampler.h`'s `StFileSource`.
pub(crate) type FileSource =
    unsafe extern "C" fn(ctx: *mut c_void, path: *const c_char, len: *mut usize) -> *const u8;

/// `engine/advanced/sonomorph_studio.h`'s `SonoSetSource`.
pub(crate) type SetSource = unsafe extern "C" fn(
    ctx: *mut c_void,
    sfz_path: *const c_char,
    err: *mut c_char,
    errlen: usize,
) -> *const StSampleSet;

/// `engine/advanced/sonomorph_studio.h`'s `SonoSources`.
#[repr(C)]
pub(crate) struct Sources {
    pub files: Option<FileSource>,
    pub files_ctx: *mut c_void,
    pub sets: Option<SetSource>,
    pub sets_ctx: *mut c_void,
}

pub(crate) mod ffi {
    use super::{FileSource, StSampleSet};
    use std::ffi::c_void;
    use std::os::raw::{c_char, c_int};

    extern "C" {
        pub fn st_sfz_load_from(
            sfz_path: *const c_char,
            files: Option<FileSource>,
            files_ctx: *mut c_void,
            err: *mut c_char,
            errlen: usize,
        ) -> *mut StSampleSet;
        pub fn st_sampleset_free(set: *mut StSampleSet);
        pub fn st_sampleset_bytes(set: *const StSampleSet) -> usize;
        pub fn st_sfz_samples(
            sfz_path: *const c_char,
            files: Option<FileSource>,
            files_ctx: *mut c_void,
            each: Option<unsafe extern "C" fn(ctx: *mut c_void, path: *const c_char)>,
            each_ctx: *mut c_void,
            err: *mut c_char,
            errlen: usize,
        ) -> c_int;
    }
}

/// Files by path, supplied by the program: what a [`Library`] opened
/// [from them](Library::open_from) reads in place of the file system.
///
/// A path is asked for exactly as the engine resolves it: the score as it
/// was given to open, an include or a sample map joined to the directory
/// of the file naming it (with `@library/` replaced by the library's
/// directory), and a sample joined to its map's. Those are the strings
/// [`Score::inputs`](super::Score::inputs) and
/// [`Score::samples`](super::Score::samples) report at build time, so a
/// build script that embeds the files under those keys has a table the
/// engine reads back by the same keys wherever the binary runs.
///
/// Nothing falls back to the file system: a path the source answers
/// `None` to fails the open, naming the path.
///
/// Any `Fn(&Path) -> Option<&'static [u8]>` that is `Send + Sync` is a
/// `Files` (the shape of a table of `include_bytes!`); a type that owns
/// its bytes implements the trait itself.
pub trait Files: Send + Sync {
    /// The bytes of the file at `path`, or `None` for a file this source
    /// does not have.
    fn read(&self, path: &Path) -> Option<&[u8]>;
}

impl<F> Files for F
where
    F: Fn(&Path) -> Option<&'static [u8]> + Send + Sync,
{
    fn read(&self, path: &Path) -> Option<&[u8]> {
        self(path)
    }
}

/// A decoded sample map, owned by a [`Library`].
struct SampleSet(NonNull<StSampleSet>);

// SAFETY: a set is immutable once loaded and freed only by the library
// that owns it, after every studio reading it has closed.
unsafe impl Send for SampleSet {}
unsafe impl Sync for SampleSet {}

impl Drop for SampleSet {
    fn drop(&mut self) {
        // SAFETY: frees what `st_sfz_load_from` allocated, once.
        unsafe { ffi::st_sampleset_free(self.0.as_ptr()) };
    }
}

/// Sample maps decoded once and shared: every [`Studio`] opened in a
/// library (`Studio::open_in`, [`open_live_in`](Studio::open_live_in),
/// [`open_live_looping_in`](Studio::open_live_looping_in)) reads the
/// library's copy of each map its score names, decoded the first time any
/// studio asks for it and kept until the library is dropped.
///
/// A library is shared by `Arc`: a studio holds a clone for as long as it
/// lives, so a set it reads cannot go away under it. Dropping a studio
/// frees its own state and nothing of the library's; the next studio of
/// the same cue pays a parse, not a decode. The library's memory goes
/// when the last `Arc` does, which the program decides by holding one.
///
/// Decoding happens on the thread that opens, never on the audio thread,
/// and outside the library's lock: the lock is taken only to look a map
/// up and to put a decoded set in, so two threads warming decode at the
/// same time and [`bytes`](Self::bytes) and [`maps`](Self::maps) answer
/// while a decode runs. Two threads that decode one map at once both
/// finish; the first set in wins and the other is freed, so every
/// studio of that map still reads one copy. A studio's blocks read the
/// sets through plain pointers, as they always did.
///
/// ```no_run
/// use sonomorph::advanced::{Library, Studio};
///
/// let library = Library::open();
/// let a = Studio::open_live_looping_in("sector1.score", Some(48_000), &library)?;
/// let b = Studio::open_live_looping_in("sector2.score", Some(48_000), &library)?;
/// // The orchestra both scores play is decoded once.
/// println!("{} MB of samples", library.bytes() / (1024 * 1024));
/// # drop((a, b));
/// # Ok::<(), sonomorph::advanced::RenderError>(())
/// ```
pub struct Library {
    /// The directory `@library/` paths resolve against.
    dir: PathBuf,
    /// Where bytes come from, when not the file system.
    files: Option<Box<dyn Files>>,
    /// Each map decoded, by the path the engine asked for.
    sets: Mutex<HashMap<PathBuf, SampleSet>>,
}

impl std::fmt::Debug for Library {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Library")
            .field("dir", &self.dir)
            .field("from_files", &self.files.is_some())
            .field("maps", &self.maps())
            .field("bytes", &self.bytes())
            .finish()
    }
}

impl Library {
    /// This crate's instrument library ([`LIBRARY`]), read from the file
    /// system, decoding each map the first time a studio asks for it.
    pub fn open() -> Arc<Library> {
        Self::open_at(LIBRARY)
    }

    /// As [`open`](Self::open), with `dir` the directory `@library/`
    /// paths resolve against.
    pub fn open_at(dir: impl AsRef<Path>) -> Arc<Library> {
        Arc::new(Self::new(dir.as_ref().to_owned(), None))
    }

    /// A library that reads everything, scores and includes as well as
    /// maps and samples, from `files` instead of the file system, with
    /// `@library/` paths resolving against [`LIBRARY`]: the same strings
    /// the build that embedded the files saw, if it used this crate's
    /// library.
    ///
    /// A studio opened in such a library touches no file: it is how a
    /// shipped binary plays a rig on a machine that has none of them.
    pub fn open_from(files: impl Files + 'static) -> Arc<Library> {
        Self::open_from_at(LIBRARY, files)
    }

    /// As [`open_from`](Self::open_from), with `dir` the directory
    /// `@library/` paths resolve against (the one the build used).
    pub fn open_from_at(dir: impl AsRef<Path>, files: impl Files + 'static) -> Arc<Library> {
        Arc::new(Self::new(dir.as_ref().to_owned(), Some(Box::new(files))))
    }

    fn new(dir: PathBuf, files: Option<Box<dyn Files>>) -> Self {
        Self {
            dir,
            files,
            sets: Mutex::new(HashMap::new()),
        }
    }

    /// The directory `@library/` paths resolve against.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Decodes every map `score` names, now, on this thread, so a studio
    /// of it opened later pays only its parse. The score and its includes
    /// are read as a studio of it would read them.
    ///
    /// # Errors
    ///
    /// As [`Studio::open_live`]: a score that does not parse, or a map
    /// or a sample that cannot be read or decoded.
    pub fn warm(self: &Arc<Self>, score: impl AsRef<Path>) -> Result<(), RenderError> {
        // A live open is the cheapest that loads the maps: no length is
        // needed and nothing is rendered. What it builds besides the sets
        // (a few effects) is dropped at once.
        Studio::open_live_in(score, None, self).map(drop)
    }

    /// The sample audio the library holds, in bytes, so a program can
    /// budget.
    pub fn bytes(&self) -> usize {
        self.lock()
            .values()
            // SAFETY: a set the library holds is live.
            .map(|set| unsafe { ffi::st_sampleset_bytes(set.0.as_ptr()) })
            .sum()
    }

    /// How many maps are decoded.
    pub fn maps(&self) -> usize {
        self.lock().len()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<PathBuf, SampleSet>> {
        // A panic while holding the lock leaves the map as it was: every
        // set in it is whole, so the poisoned lock can be used.
        self.sets.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The sources a studio opened in this library passes to C. The
    /// contexts point at `self`, which the studio keeps alive through its
    /// `Arc` for as long as the pointers can be used.
    pub(crate) fn sources(self: &Arc<Self>) -> Sources {
        let ctx = Arc::as_ptr(self) as *mut c_void;
        Sources {
            files: self.files.as_ref().map(|_| file_source as FileSource),
            files_ctx: ctx,
            sets: Some(set_source),
            sets_ctx: ctx,
        }
    }

    /// The decoded set for the map at `path`, loading it if the library
    /// has not yet. The pointer stays valid for as long as the library
    /// lives.
    ///
    /// The lock is held to look the map up and to insert it, never
    /// across the decode: a decode takes hundreds of milliseconds a map,
    /// and holding the lock through it would serialize every thread that
    /// warms and stall `bytes` and `maps` on the thread that asks.
    fn set(&self, path: &Path) -> Result<*const StSampleSet, String> {
        if let Some(set) = self.lock().get(path) {
            return Ok(set.0.as_ptr());
        }
        let set = self.decode(path)?;
        // Another thread may have decoded the same map meanwhile: the
        // first set in stays, and the later one is dropped here, freed,
        // with nothing pointing at it yet.
        let mut sets = self.lock();
        let set = sets.entry(path.to_owned()).or_insert(set);
        Ok(set.0.as_ptr())
    }

    /// Decodes the map at `path`, on this thread, holding no lock.
    fn decode(&self, path: &Path) -> Result<SampleSet, String> {
        let c_path = path
            .to_str()
            .and_then(|text| CString::new(text).ok())
            .ok_or_else(|| format!("{}: not a path C can read", path.display()))?;
        let mut err = [0 as c_char; 512];
        let ctx = self as *const Library as *mut c_void;
        // SAFETY: the path is NUL-terminated for the call; `err` is a
        // buffer of the length given; the file source, if any, reads
        // `self`, which outlives the call.
        let raw = unsafe {
            ffi::st_sfz_load_from(
                c_path.as_ptr(),
                self.files.as_ref().map(|_| file_source as FileSource),
                ctx,
                err.as_mut_ptr(),
                err.len(),
            )
        };
        let set = NonNull::new(raw).ok_or_else(|| {
            // SAFETY: the loader writes a NUL-terminated message on failure,
            // and the buffer started zeroed.
            unsafe { CStr::from_ptr(err.as_ptr()) }
                .to_string_lossy()
                .into_owned()
        })?;
        Ok(SampleSet(set))
    }
}

/// Writes `msg` into C's error buffer, truncated and NUL-terminated.
unsafe fn report(err: *mut c_char, errlen: usize, msg: &str) {
    if err.is_null() || errlen == 0 {
        return;
    }
    let bytes = msg.as_bytes();
    let n = bytes.len().min(errlen - 1);
    // SAFETY: `err` is a buffer of `errlen` bytes, by the C contract.
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), err as *mut u8, n);
        *err.add(n) = 0;
    }
}

/// `SonoSetSource` for a library: the set for a map, loading it on the
/// opening thread. A panic in the library's file source is reported as an
/// error, never unwound into C.
unsafe extern "C" fn set_source(
    ctx: *mut c_void,
    sfz_path: *const c_char,
    err: *mut c_char,
    errlen: usize,
) -> *const StSampleSet {
    // SAFETY: `ctx` is the `Library` whose `sources` built this call, kept
    // alive by the opening `Arc`; `sfz_path` is NUL-terminated.
    let library = unsafe { &*(ctx as *const Library) };
    let path = PathBuf::from(
        unsafe { CStr::from_ptr(sfz_path) }
            .to_string_lossy()
            .into_owned(),
    );
    match catch_unwind(AssertUnwindSafe(|| library.set(&path))) {
        Ok(Ok(set)) => set,
        Ok(Err(why)) => {
            unsafe { report(err, errlen, &why) };
            std::ptr::null()
        }
        Err(_) => {
            unsafe { report(err, errlen, "the library's file source panicked") };
            std::ptr::null()
        }
    }
}

/// `StFileSource` for a library opened from files. A panic in the
/// program's source reads as a file it does not have.
unsafe extern "C" fn file_source(
    ctx: *mut c_void,
    path: *const c_char,
    len: *mut usize,
) -> *const u8 {
    // SAFETY: as `set_source`; `len` is the C caller's out-parameter.
    let library = unsafe { &*(ctx as *const Library) };
    let Some(files) = library.files.as_deref() else {
        return std::ptr::null();
    };
    let path = PathBuf::from(
        unsafe { CStr::from_ptr(path) }
            .to_string_lossy()
            .into_owned(),
    );
    match catch_unwind(AssertUnwindSafe(|| files.read(&path))) {
        Ok(Some(bytes)) => {
            unsafe { *len = bytes.len() };
            bytes.as_ptr()
        }
        _ => std::ptr::null(),
    }
}

/// The samples the map at `sfz` names, resolved, each once, in the order
/// the map first names them ([`Score::samples`](super::Score::samples)).
pub(crate) fn samples_of(sfz: &Path) -> Result<Vec<PathBuf>, RenderError> {
    unsafe extern "C" fn each(ctx: *mut c_void, path: *const c_char) {
        // SAFETY: `ctx` is the `Vec` below, for the duration of the call;
        // `path` is NUL-terminated.
        let out = unsafe { &mut *(ctx as *mut Vec<PathBuf>) };
        let path = PathBuf::from(
            unsafe { CStr::from_ptr(path) }
                .to_string_lossy()
                .into_owned(),
        );
        if !out.contains(&path) {
            out.push(path);
        }
    }
    let c_path = sfz
        .to_str()
        .and_then(|text| CString::new(text).ok())
        .ok_or_else(|| RenderError::Path(sfz.to_owned()))?;
    let mut out: Vec<PathBuf> = Vec::new();
    let mut err = [0 as c_char; 512];
    // SAFETY: every pointer is valid for the call; `each` only touches
    // `out`.
    let status = unsafe {
        ffi::st_sfz_samples(
            c_path.as_ptr(),
            None,
            std::ptr::null_mut(),
            Some(each),
            &mut out as *mut Vec<PathBuf> as *mut c_void,
            err.as_mut_ptr(),
            err.len(),
        )
    };
    if status != 0 {
        // SAFETY: the lister writes a NUL-terminated message on failure.
        let why = unsafe { CStr::from_ptr(err.as_ptr()) }
            .to_string_lossy()
            .into_owned();
        return Err(RenderError::Score(why));
    }
    Ok(out)
}
