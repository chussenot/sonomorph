//! `advanced::score`: a `.score` parsed and not rendered says what the
//! render would use, and lists the files it read.

#![cfg(feature = "render-advanced")]

use std::path::{Path, PathBuf};

use sonomorph::advanced::score::{InputKind, InstrumentKind, Score};
use sonomorph::advanced::{RenderError, Studio, TargetKind, LIBRARY};

fn probe(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/studio_probes")
        .join(name)
}

/// A directory of scores written for one test, removed with it.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "sonomorph-score-view-{name}-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_pattern_score_lists_its_include_once_and_its_notes() {
    let path = probe("studio_pattern.score");
    let score = Score::open(&path).unwrap();
    assert_eq!(score.title(), "");
    assert_eq!(score.sample_rate(), 48_000);
    assert!(!score.is_loop());
    assert_eq!(score.length_beats(), 12.0);
    assert_eq!(score.tail_secs(), 0.5);
    assert_eq!(score.tempo().len(), 1);
    assert_eq!((score.tempo()[0].beat, score.tempo()[0].bpm), (0.0, 120.0));
    assert_eq!(score.note_count(), 6, "two notes, included three times");

    let inputs = score.inputs();
    assert_eq!(inputs.len(), 2, "{inputs:?}");
    assert_eq!(inputs[0].kind, InputKind::Score);
    assert_eq!(inputs[0].path, path);
    assert_eq!(inputs[1].kind, InputKind::Include);
    assert_eq!(
        inputs[1].path,
        probe("patterns/two_notes.inc"),
        "resolved against the score's directory, listed once for three includes"
    );

    assert_eq!(score.instruments().len(), 1);
    assert_eq!(score.instruments()[0].name, "sine");
    assert_eq!(score.instruments()[0].kind, InstrumentKind::Synth);
    assert_eq!(score.buses().len(), 1, "the default bus");
    assert_eq!(score.buses()[0].name, "main");
    assert_eq!(score.instruments()[0].bus, 0);
}

#[test]
fn a_kit_score_resolves_its_library_includes() {
    let path = probe("studio_kit.score");
    let score = Score::open(&path).unwrap();
    let inputs = score.inputs();
    assert_eq!(inputs[0].kind, InputKind::Score);
    let includes: Vec<_> = inputs
        .iter()
        .filter(|i| i.kind == InputKind::Include)
        .collect();
    assert_eq!(includes.len(), 3, "{inputs:?}");
    for include in &includes {
        assert!(
            include.path.starts_with(LIBRARY),
            "{}",
            include.path.display()
        );
        assert!(
            include.path.is_file(),
            "{} is a file the render reads",
            include.path.display()
        );
    }
    assert!(
        inputs.iter().all(|i| i.kind != InputKind::SampleMap),
        "the kit is synthesized: {inputs:?}"
    );
    assert!(score
        .instruments()
        .iter()
        .all(|i| i.kind == InstrumentKind::Synth));
    assert!(
        score.instruments().len() > 4,
        "the desk, the kit and the band"
    );
    assert!(!score.auxes().is_empty(), "the desk declares the room");
}

#[test]
fn a_rig_score_names_the_sample_maps_its_instruments_read() {
    let path = probe("studio_rig.score");
    let score = Score::open(&path).unwrap();
    let inputs = score.inputs();
    let maps: Vec<_> = inputs
        .iter()
        .filter(|i| i.kind == InputKind::SampleMap)
        .collect();
    assert!(!maps.is_empty(), "{inputs:?}");
    for input in inputs {
        assert!(
            input.path.is_file(),
            "{} is a file the render reads",
            input.path.display()
        );
    }
    let samplers = score
        .instruments()
        .iter()
        .filter_map(|i| match &i.kind {
            InstrumentKind::Sampler { sample_map } => Some(sample_map.clone()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert!(!samplers.is_empty());
    for map in &samplers {
        assert!(map.starts_with(LIBRARY), "{}", map.display());
        assert!(
            maps.iter().any(|m| &m.path == map),
            "{} is listed",
            map.display()
        );
    }
    // Every path is listed once: an instrument naming a map already named
    // adds nothing.
    let mut paths: Vec<_> = inputs.iter().map(|i| &i.path).collect();
    paths.sort();
    paths.dedup();
    assert_eq!(paths.len(), inputs.len());
}

#[test]
fn a_scores_samples_are_the_maps_flac_files_each_once() {
    let score = Score::open(probe("studio_rig.score")).unwrap();
    let samples = score.samples().unwrap();
    assert!(!samples.is_empty());
    for sample in &samples {
        assert!(sample.is_absolute(), "{}", sample.display());
        assert!(sample.starts_with(LIBRARY), "{}", sample.display());
        assert_eq!(sample.extension().and_then(|e| e.to_str()), Some("flac"));
        assert!(sample.is_file(), "{}", sample.display());
    }
    let mut unique = samples.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), samples.len(), "each once");

    // A synthesized score names no sample.
    let kit = Score::open(probe("studio_kit.score")).unwrap();
    assert_eq!(kit.samples().unwrap(), Vec::<PathBuf>::new());
}

#[test]
fn the_view_names_what_the_studio_names_in_the_same_order() {
    for name in [
        "studio_kit.score",
        "studio_rig.score",
        "studio_sidechain.score",
    ] {
        let path = probe(name);
        let score = Score::open(&path).unwrap();
        let studio = Studio::open_live(&path, None).unwrap();
        let names = |kind| studio.names(kind).to_vec();
        let view: Vec<_> = score.instruments().iter().map(|i| i.name.clone()).collect();
        assert_eq!(view, names(TargetKind::Instrument), "{name}");
        let view: Vec<_> = score.buses().iter().map(|b| b.name.clone()).collect();
        assert_eq!(view, names(TargetKind::Bus), "{name}");
        let view: Vec<_> = score.auxes().iter().map(|a| a.name.clone()).collect();
        assert_eq!(view, names(TargetKind::Aux), "{name}");
        assert_eq!(score.sample_rate(), studio.sample_rate(), "{name}");
    }
}

#[test]
fn the_tempo_map_includes_the_includes_placed_in_time() {
    let dir = Scratch::new("tempo");
    dir.write(
        "parts/faster.inc",
        "tempo 0 150\ninst lead synth\nnote 0 1 lead 60 100\nnote 1 1 lead 64 100\n",
    );
    let path = dir.write(
        "piece.score",
        "score 1\ntitle  Two  tempos, one include\ntempo 0 100\nlength 16\n\
         include parts/faster.inc at=8\n",
    );
    let score = Score::open_with(&path, None).unwrap();
    assert_eq!(score.title(), "Two tempos, one include");
    let map: Vec<_> = score.tempo().iter().map(|t| (t.beat, t.bpm)).collect();
    assert_eq!(
        map,
        [(0.0, 100.0), (8.0, 150.0)],
        "the include's tempo is placed at its at="
    );
    assert_eq!(score.bpm_at(0.0), 100.0);
    assert_eq!(score.bpm_at(7.99), 100.0);
    assert_eq!(score.bpm_at(8.0), 150.0);
    assert!(
        (score.seconds_at(8.0) - 4.8).abs() < 1e-9,
        "{}",
        score.seconds_at(8.0)
    );
    assert!(
        (score.seconds_at(10.0) - 5.6).abs() < 1e-9,
        "{}",
        score.seconds_at(10.0)
    );
    assert_eq!(score.note_count(), 2);
    assert_eq!(score.length_beats(), 16.0);
}

#[test]
fn a_rig_has_no_length_and_still_parses() {
    let dir = Scratch::new("rig");
    let path = dir.write("rig.score", "score 1\ninst keys synth\nbus keys gain=-3\n");
    let score = Score::open_with(&path, None).unwrap();
    assert_eq!(score.length_beats(), 0.0);
    assert_eq!(score.tempo().len(), 1, "the default tempo");
    assert_eq!(score.bpm_at(100.0), 120.0);
    assert_eq!(score.buses().len(), 1);
    assert_eq!(score.buses()[0].name, "keys");
    assert_eq!(score.buses()[0].gain_db, -3.0);
}

#[test]
fn a_library_path_without_a_library_is_listed_as_written_and_fails_to_open() {
    let dir = Scratch::new("nolib");
    let path = dir.write(
        "lib.score",
        "score 1\nlength 1\ninclude @library/instruments/desk.inc\n",
    );
    match Score::open_with(&path, None) {
        Err(RenderError::Score(why)) => assert!(why.contains("cannot open"), "{why}"),
        other => panic!("{other:?}"),
    }
    let score = Score::open(&path).unwrap();
    assert_eq!(
        score.inputs()[1].path,
        Path::new(LIBRARY).join("instruments/desk.inc")
    );
}

#[test]
fn a_bad_score_is_an_error_naming_the_line() {
    let dir = Scratch::new("bad");
    let path = dir.write(
        "bad.score",
        "score 1\nlength 4\ninst a synth\ninst a synth\n",
    );
    match Score::open(&path) {
        Err(RenderError::Score(why)) => {
            assert!(why.contains(":4:"), "{why}");
            assert!(why.contains("declared twice"), "{why}");
        }
        other => panic!("{other:?}"),
    }
    match Score::open(dir.0.join("missing.score")) {
        Err(RenderError::Score(why)) => assert!(why.contains("cannot open"), "{why}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_trim_is_in_the_view_and_needs_its_target_declared() {
    let score = Score::open(probe("studio_trim.score")).unwrap();
    let inst = |name: &str| {
        score
            .instruments()
            .iter()
            .find(|i| i.name == name)
            .unwrap_or_else(|| panic!("no instrument {name}"))
            .gain_db
    };
    assert_eq!(inst("plain"), 0.0);
    assert_eq!(inst("quiet"), -6.0);
    assert_eq!(inst("twice"), -6.0, "two trims add up");
    assert_eq!(score.buses()[1].gain_db, -12.0, "group, after main");
    assert_eq!(score.master_gain_db(), 0.0, "declared -40, trimmed +40");

    let dir = Scratch::new("trim");
    let path = dir.write(
        "early.score",
        "score 1\nlength 1\ntrim lead gain=-3\ninst lead synth\n",
    );
    match Score::open(&path) {
        Err(RenderError::Score(why)) => {
            assert!(why.contains(":3:"), "{why}");
            assert!(why.contains("unknown trim target"), "{why}");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_repeated_include_counts_its_notes_per_repeat_and_lists_the_file_once() {
    let score = Score::open(probe("studio_repeat.score")).unwrap();
    assert_eq!(score.note_count(), 6, "two notes, three times");
    let includes = score
        .inputs()
        .iter()
        .filter(|i| i.kind == InputKind::Include)
        .count();
    assert_eq!(includes, 1);

    let dir = Scratch::new("repeat");
    let pattern = probe("patterns/two_notes.inc");
    let pattern = pattern.display();
    for (keys, expect) in [
        ("times=3", "times needs every"),
        ("times=0 every=4", "times needs a count"),
        ("times=2 every=0", "every needs beats"),
    ] {
        let text = format!("score 1\nlength 8\ninst sine synth\ninclude {pattern} {keys}\n");
        let path = dir.write("bad.score", &text);
        match Score::open(&path) {
            Err(RenderError::Score(why)) => assert!(why.contains(expect), "{why}"),
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn an_include_substitution_needs_its_instrument_and_a_whole_velocity() {
    let score = Score::open(probe("studio_subst.score")).unwrap();
    assert_eq!(score.note_count(), 6, "two notes, three times");

    let dir = Scratch::new("subst");
    let pattern = probe("patterns/two_notes.inc");
    let pattern = pattern.display();
    for (keys, expect) in [
        ("inst=sine:organ", "unknown instrument"),
        ("inst=sine", "inst needs <from>:<to>"),
        ("vel=1.5", "vel needs a whole number"),
    ] {
        let text = format!("score 1\nlength 8\ninst sine synth\ninclude {pattern} {keys}\n");
        let path = dir.write("bad.score", &text);
        match Score::open(&path) {
            Err(RenderError::Score(why)) => assert!(why.contains(expect), "{why}"),
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn a_swing_ratio_is_between_0_and_1_on_a_grid_above_0() {
    let score = Score::open(probe("studio_swing.score")).unwrap();
    assert_eq!(score.note_count(), 8);

    let dir = Scratch::new("swing");
    for (line, expect) in [
        ("swing 0 1", "between 0 and 1"),
        ("swing 0 0", "between 0 and 1"),
        ("swing 0 0.6 0", "grid must be above 0"),
        ("swing 0", "swing <beat> <ratio>"),
    ] {
        let text = format!("score 1\nlength 8\ninst sine synth\n{line}\nnote 0 1 sine A4 100\n");
        let path = dir.write("bad.score", &text);
        match Score::open(&path) {
            Err(RenderError::Score(why)) => assert!(why.contains(expect), "{why}"),
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn a_score_may_declare_64_instruments_and_12_buses_and_no_more() {
    let dir = Scratch::new("limits");
    let score_with = |inst: usize, bus: usize| {
        let mut text = String::from("score 1\nlength 4\n");
        for b in 0..bus {
            text.push_str(&format!("bus b{b}\n"));
        }
        for i in 0..inst {
            text.push_str(&format!("inst i{i} synth\n"));
        }
        text
    };
    let full = Score::open(dir.write("full.score", &score_with(64, 12))).unwrap();
    assert_eq!(full.instruments().len(), 64);
    assert_eq!(full.buses().len(), 12);
    match Score::open(dir.write("inst.score", &score_with(65, 1))) {
        Err(RenderError::Score(why)) => assert!(why.contains("too many instruments"), "{why}"),
        other => panic!("{other:?}"),
    }
    match Score::open(dir.write("bus.score", &score_with(1, 13))) {
        Err(RenderError::Score(why)) => assert!(why.contains("too many buses"), "{why}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_whole_library_fits_in_one_score() {
    let dir = Scratch::new("library");
    let path = dir.write(
        "all.score",
        "score 1\nlength 4\n\
         include @library/instruments/desk.inc\n\
         include @library/instruments/orchestra.inc\n\
         include @library/instruments/electronic.inc\n\
         include @library/instruments/drumkit.inc\n\
         include @library/instruments/band.inc\n",
    );
    let score = Score::open(&path).unwrap();
    // The five palettes: the Limits section of docs/score-language.md
    // quotes this count, so a palette that grows updates both.
    assert_eq!(score.instruments().len(), 47);
}

#[test]
fn a_master_limiter_is_sample_peak_or_true_peak_and_the_last_key_wins() {
    let sample = Score::open(probe("studio_limiter.score")).unwrap();
    assert_eq!(sample.limit_db(), Some(-1.0));
    assert!(!sample.limit_true_peak());
    let tp = Score::open(probe("studio_limiter_tp.score")).unwrap();
    assert_eq!(tp.limit_db(), Some(-1.0));
    assert!(tp.limit_true_peak());
    let dir = Scratch::new("limit-keys");
    let both = Score::open(dir.write(
        "both.score",
        "score 1\nlength 4\nmaster limit=-1 limit_tp=-2\n",
    ))
    .unwrap();
    assert_eq!(both.limit_db(), Some(-2.0));
    assert!(both.limit_true_peak());
    let none = Score::open(dir.write("none.score", "score 1\nlength 4\n")).unwrap();
    assert_eq!(none.limit_db(), None);
    assert!(!none.limit_true_peak());
}
