//! `sonomorph-render --measure`: what a preview script reads from it.

#![cfg(feature = "render")]

use std::collections::HashMap;
use std::process::Command;

fn render(args: &[&str]) -> (bool, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_sonomorph-render"))
        .args(args)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("the binary runs");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn parse(report: &str) -> HashMap<String, String> {
    report
        .lines()
        .map(|line| {
            let (key, value) = line.split_once(' ').expect("key value");
            (key.to_owned(), value.to_owned())
        })
        .collect()
}

#[test]
fn a_chip8_loop_is_measured_without_an_output() {
    let (ok, stdout, stderr) = render(&["--measure", "tests/probes/loop.abc"]);
    assert!(ok, "{stderr}");
    let m = parse(&stdout);
    assert_eq!(m["channels"], "1");
    assert_eq!(m["rate"], "22050");
    let frames: usize = m["frames"].parse().unwrap();
    let samples = sonomorph::chip8::render_file("tests/probes/loop.abc", 22_050).unwrap();
    assert_eq!(frames, samples.len());
    let peak: f64 = m["peak_dbfs"].parse().unwrap();
    assert!(peak <= 0.0 && peak > -40.0, "{peak}");
    let rms: f64 = m["rms_dbfs"].parse().unwrap();
    assert!(rms < peak, "{rms} under {peak}");
    assert!(
        !m.contains_key("loop"),
        "chip8 does not say whether it loops"
    );
    assert!(m["seam_jump"].parse::<f64>().unwrap() >= 0.0);
    let quarters = m["rms_dbfs_quarters"].split(',').count();
    assert_eq!(quarters, frames.div_ceil(22_050 / 4));
    assert!(stderr.contains("tests/probes/loop.abc:"), "{stderr}");
}

#[test]
fn a_rate_alone_after_the_input_is_a_rate() {
    let (ok, stdout, stderr) = render(&["--measure", "tests/probes/chord.abc", "44100"]);
    assert!(ok, "{stderr}");
    assert_eq!(parse(&stdout)["rate"], "44100");
}

#[test]
fn measuring_and_writing_go_together() {
    let out = std::env::temp_dir().join(format!("sonomorph-render-cli-{}.wav", std::process::id()));
    let (ok, stdout, stderr) =
        render(&["--measure", "tests/probes/chord.abc", out.to_str().unwrap()]);
    assert!(ok, "{stderr}");
    let frames: usize = parse(&stdout)["frames"].parse().unwrap();
    let written = std::fs::metadata(&out).unwrap().len();
    let _ = std::fs::remove_file(&out);
    assert_eq!(
        written,
        44 + 2 * frames as u64,
        "a 16-bit mono WAV of every frame"
    );
}

#[test]
fn without_the_flag_nothing_is_printed_on_stdout() {
    let out = std::env::temp_dir().join(format!(
        "sonomorph-render-cli-plain-{}.s16",
        std::process::id()
    ));
    let (ok, stdout, _) = render(&["tests/probes/chord.abc", out.to_str().unwrap()]);
    let _ = std::fs::remove_file(&out);
    assert!(ok);
    assert!(stdout.is_empty());
}

#[test]
fn a_missing_input_and_bad_arguments_fail() {
    let (ok, stdout, stderr) = render(&["--measure", "tests/probes/none.abc"]);
    assert!(!ok);
    assert!(stdout.is_empty());
    assert!(!stderr.is_empty());
    let (ok, _, stderr) = render(&["tests/probes/chord.abc"]);
    assert!(!ok);
    assert!(stderr.contains("usage"), "{stderr}");
}

#[cfg(feature = "render-advanced")]
#[test]
fn a_studio_loop_is_reported_from_the_float_render() {
    let score = "tests/studio_probes/studio_seam.score";
    let (ok, stdout, stderr) = render(&["--measure", score]);
    assert!(ok, "{stderr}");
    let m = parse(&stdout);
    assert_eq!(m["channels"], "2");
    assert_eq!(m["loop"], "1");
    let rendered = sonomorph::advanced::render_score(score, None).unwrap();
    assert_eq!(
        m["frames"].parse::<usize>().unwrap(),
        rendered.frame_count()
    );
    assert_eq!(m["rate"].parse::<u32>().unwrap(), rendered.sample_rate());
    // The numbers are the render's, before any quantization.
    let peak = rendered.frames().iter().fold(0.0f32, |m, s| m.max(s.abs()));
    let peak_dbfs: f64 = m["peak_dbfs"].parse().unwrap();
    assert!(
        (peak_dbfs - 20.0 * f64::from(peak).log10()).abs() < 0.01,
        "{peak_dbfs} for {peak}"
    );
    let full_scale = rendered.frames().iter().filter(|s| s.abs() >= 1.0).count();
    assert_eq!(m["full_scale"].parse::<usize>().unwrap(), full_scale);
    assert!(m["seam_jump"].parse::<f64>().unwrap() >= 0.0);
    m["seam_level_db"].parse::<f64>().unwrap();
    assert_eq!(
        m["rms_dbfs_quarters"].split(',').count(),
        rendered
            .frame_count()
            .div_ceil(rendered.sample_rate() as usize / 4)
    );
    let (ok, stdout, _) = render(&["--measure", "tests/studio_probes/studio_kit.score"]);
    assert!(ok);
    assert_eq!(parse(&stdout)["loop"], "0");
}
