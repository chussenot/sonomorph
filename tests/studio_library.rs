//! A `Library` shares decoded sample maps between studios and, opened
//! from the program's bytes, lets a studio open with no file on disk
//! (`docs/library-design.md`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sonomorph::advanced::{Files, Library, RenderError, Score, Studio, LIBRARY};

fn probe(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/studio_probes")
        .join(name)
}

/// Every block of a studio, left and right interleaved.
fn all_blocks(studio: &mut Studio) -> Vec<f32> {
    let mut out = Vec::new();
    while let Some((l, r)) = studio.next_block() {
        out.extend(l.iter().zip(r).flat_map(|(a, b)| [*a, *b]));
    }
    out
}

/// `frames` frames of a live studio.
fn play(studio: &mut Studio, frames: usize) -> Vec<f32> {
    let mut out = Vec::new();
    while out.len() < 2 * frames {
        let (l, r) = studio.next_block().expect("a live studio never ends");
        out.extend(l.iter().zip(r).flat_map(|(a, b)| [*a, *b]));
    }
    out
}

#[test]
fn studios_of_one_library_share_their_sets() {
    let library = Library::open();
    assert_eq!(
        (library.maps(), library.bytes()),
        (0, 0),
        "nothing decoded yet"
    );

    let a = Studio::open_live_in(probe("studio_rig.score"), None, &library).unwrap();
    let (maps, bytes) = (library.maps(), library.bytes());
    assert!(maps >= 1 && bytes > 0, "the rig's violins: {library:?}");

    // The same map again, in another studio of another score: no second
    // copy. studio_layers plays the same violins.
    let b = Studio::open_in(probe("studio_layers.score"), None, &library).unwrap();
    assert_eq!(
        (library.maps(), library.bytes()),
        (maps, bytes),
        "{library:?}"
    );

    // Dropping studios frees nothing of the library's.
    drop(a);
    drop(b);
    assert_eq!(
        (library.maps(), library.bytes()),
        (maps, bytes),
        "{library:?}"
    );

    // Two libraries are two copies, as the design says.
    let other = Library::open();
    let _c = Studio::open_in(probe("studio_layers.score"), None, &other).unwrap();
    assert_eq!(other.bytes(), bytes);
}

#[test]
fn a_studio_in_a_library_renders_the_plain_studios_samples() {
    let library = Library::open();
    let path = probe("studio_layers.score");
    let plain = all_blocks(&mut Studio::open(&path, None).unwrap());
    let shared = all_blocks(&mut Studio::open_in(&path, None, &library).unwrap());
    assert!(!plain.is_empty());
    assert_eq!(plain, shared, "bit for bit");

    // And the second studio of the same score, reading the set the first
    // one loaded, too.
    let again = all_blocks(&mut Studio::open_in(&path, None, &library).unwrap());
    assert_eq!(plain, again);
}

#[test]
fn warming_decodes_a_scores_maps_ahead() {
    let library = Library::open();
    library.warm(probe("studio_rig.score")).unwrap();
    let (maps, bytes) = (library.maps(), library.bytes());
    assert!(maps >= 1 && bytes > 0);
    let _studio = Studio::open_live_in(probe("studio_rig.score"), None, &library).unwrap();
    assert_eq!(
        (library.maps(), library.bytes()),
        (maps, bytes),
        "nothing more to decode"
    );

    let missing = library.warm(probe("no_such.score")).unwrap_err();
    assert!(matches!(missing, RenderError::Score(_)), "{missing:?}");
}

/// A table of files read into memory at build time, as a program's
/// `include_bytes!` would hold them.
struct Table(HashMap<PathBuf, Vec<u8>>);

impl Files for Table {
    fn read(&self, path: &Path) -> Option<&[u8]> {
        self.0.get(path).map(Vec::as_slice)
    }
}

/// Everything a studio of `score` reads, keyed as it asks for it.
fn table_of(score: &Path) -> Table {
    let parsed = Score::open(score).unwrap();
    let mut files = HashMap::new();
    for input in parsed.inputs() {
        files.insert(input.path.clone(), std::fs::read(&input.path).unwrap());
    }
    for sample in parsed.samples().unwrap() {
        files.insert(sample.clone(), std::fs::read(&sample).unwrap());
    }
    Table(files)
}

#[test]
fn a_rig_opens_from_the_programs_bytes_alone() {
    let path = probe("studio_rig.score");
    let table = table_of(&path);
    assert!(
        table.0.len() > 2,
        "score, map and samples: {}",
        table.0.len()
    );
    let library = Library::open_from(table);
    assert_eq!(library.dir(), Path::new(LIBRARY));

    // Opened from bytes, the rig is the rig: the same blocks, the same
    // names, the same violins.
    let mut from_disk = Studio::open_live(&path, Some(48_000)).unwrap();
    let mut from_bytes = Studio::open_live_in(&path, Some(48_000), &library).unwrap();
    let violin = from_bytes
        .find(sonomorph::advanced::TargetKind::Instrument, "violin")
        .expect("in the rig");
    let sonomorph::advanced::Target::Instrument(violin) = violin else {
        unreachable!()
    };
    from_disk.note_on(violin, 64.0, 100).unwrap();
    from_bytes.note_on(violin, 64.0, 100).unwrap();
    let a = play(&mut from_disk, 48_000);
    let b = play(&mut from_bytes, 48_000);
    assert!(a.iter().any(|s| s.abs() > 0.01), "the violin sounds");
    assert_eq!(a, b, "bit for bit");
    assert!(library.bytes() > 0);
}

#[test]
fn a_file_the_source_lacks_fails_the_open_naming_it() {
    let path = probe("studio_rig.score");

    // No sample at all: the map is there, its first sample is not.
    let mut table = table_of(&path);
    let sample = Score::open(&path).unwrap().samples().unwrap()[0].clone();
    table.0.remove(&sample);
    let library = Library::open_from(table);
    let err = Studio::open_live_in(&path, None, &library).expect_err("refused");
    let why = err.to_string();
    assert!(
        why.contains("not among the program's files") && why.contains(sample.to_str().unwrap()),
        "{why}"
    );

    // The score itself missing: nothing is read from disk instead.
    let library = Library::open_from(|_: &Path| -> Option<&'static [u8]> { None });
    let why = Studio::open_live_in(&path, None, &library)
        .expect_err("refused")
        .to_string();
    assert!(
        why.contains("not among the program's files") && why.contains("studio_rig.score"),
        "{why}"
    );

    // An include missing, through a closure table.
    let full = table_of(&path);
    let score = Score::open(&path).unwrap();
    let map = score
        .inputs()
        .iter()
        .find(|i| i.kind == sonomorph::advanced::score::InputKind::SampleMap)
        .unwrap()
        .path
        .clone();
    let leaked: &'static HashMap<PathBuf, Vec<u8>> = Box::leak(Box::new(full.0));
    let without_map = move |p: &Path| -> Option<&'static [u8]> {
        (p != map)
            .then(|| leaked.get(p).map(Vec::as_slice))
            .flatten()
    };
    let library = Library::open_from(without_map);
    let why = Studio::open_live_in(&path, None, &library)
        .expect_err("refused")
        .to_string();
    assert!(
        why.contains("cannot load sample map") && why.contains(".sfz"),
        "{why}"
    );
}

#[test]
fn a_source_that_panics_is_an_error_not_a_crash() {
    let path = probe("studio_rig.score");
    let library = Library::open_from(|p: &Path| -> Option<&'static [u8]> {
        panic!("no file for {}", p.display())
    });
    let why = Studio::open_live_in(&path, None, &library)
        .expect_err("refused")
        .to_string();
    assert!(why.contains("not among the program's files"), "{why}");
    assert_eq!(library.bytes(), 0);
}

#[test]
fn a_library_is_shared_across_threads() {
    let library = Library::open();
    let path = probe("studio_layers.score");
    let reference = all_blocks(&mut Studio::open(&path, None).unwrap());
    let outputs: Vec<Vec<f32>> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..4)
            .map(|_| {
                let library = Arc::clone(&library);
                let path = path.clone();
                s.spawn(move || all_blocks(&mut Studio::open_in(&path, None, &library).unwrap()))
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    for out in &outputs {
        assert_eq!(out, &reference);
    }
    assert_eq!(library.maps(), 1, "decoded once for four openers");
}
