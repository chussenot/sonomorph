//! `sonomorph-render`: renders a score, to audition it without writing a program
//! around it, or to measure it from a script.
//!
//! ```text
//! sonomorph-render <in.abc> <out.wav|out.s16> [sample_rate, default 22050]
//! sonomorph-render <in.score> <out.wav|out.qoa|out.f32|out.s16> [sample_rate]
//! sonomorph-render --measure <in> [<out>] [sample_rate]
//! ```
//!
//! An `.abc` score renders with chip8 (the `render` feature) to mono; a
//! `.score` with the studio (`render-advanced`) to stereo, at the score's
//! own rate unless one is given. `.wav` writes a 16-bit WAV; `.qoa` the
//! QOA a program embeds; `.f32` the raw float frames; any other extension the
//! raw signed 16-bit little-endian samples, with nothing around them (the
//! interface of BRYX's old `audio/render.c`, which its scripts call).
//!
//! `--measure` prints what a preview script would otherwise compute from
//! the file, one `key value` a line on stdout, from the render itself
//! before any quantization: the frame count, rate and length; the sample
//! peak and the integrated RMS in dBFS; how many samples reach full
//! scale; how long the sound lasts (to -60 dBFS); the loop seam, as the
//! jump from the last frame to the first against the piece's own steps and
//! the level step across the wrap; and the RMS of every quarter second.
//! The output file is optional with it.
//!
//! ```text
//! cargo install --git https://github.com/chussenot/sonomorph --features render,render-advanced sonomorph-render
//! sonomorph-render tests/probes/chord.abc chord.wav
//! sonomorph-render --measure theme.score
//! ```

use std::io::Write;
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let measure = args.first().is_some_and(|a| a == "--measure");
    if measure {
        args.remove(0);
    }
    // With --measure the output is optional: a last argument that is a
    // number is the rate.
    let rate = match args.last().and_then(|a| a.parse::<u32>().ok()) {
        Some(rate) if measure || args.len() == 3 => {
            args.pop();
            Some(rate)
        }
        _ => None,
    };
    let (input, output) = match args.as_slice() {
        [input, output] => (input.as_str(), Some(output.as_str())),
        [input] if measure => (input.as_str(), None),
        _ => return usage(),
    };
    let result = if input.ends_with(".score") {
        studio(input, output, rate)
    } else {
        chip8(input, output, rate.unwrap_or(22_050))
    };
    match result {
        Ok((summary, measured)) => {
            if measure {
                print!("{}", measured.report());
            }
            eprintln!("{}: {summary}", output.unwrap_or(input));
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

fn usage() -> ExitCode {
    eprintln!(
        "usage: sonomorph-render <in.abc|in.score> <out.wav|out.qoa|out.f32|out.s16> [sample_rate]\n\
         \x20      sonomorph-render --measure <in.abc|in.score> [<out>] [sample_rate]"
    );
    ExitCode::from(2)
}

fn chip8(input: &str, output: Option<&str>, rate: u32) -> Result<(String, Measured), String> {
    let samples = sonomorph::chip8::render_file(input, rate).map_err(|e| e.to_string())?;
    if let Some(output) = output {
        let written = if output.ends_with(".wav") {
            write_wav(output, rate, 1, &samples)
        } else {
            write_raw(output, &samples)
        };
        written.map_err(|e| format!("{output}: {e}"))?;
    }
    let frames: Vec<f32> = samples.iter().map(|&s| f32::from(s) / 32_768.0).collect();
    Ok((
        format!(
            "{} samples, {:.2} s at {rate} Hz, mono",
            samples.len(),
            samples.len() as f64 / f64::from(rate)
        ),
        Measured::of(&frames, 1, rate, None),
    ))
}

#[cfg(feature = "render-advanced")]
fn studio(
    input: &str,
    output: Option<&str>,
    rate: Option<u32>,
) -> Result<(String, Measured), String> {
    let render = sonomorph::advanced::render_score(input, rate).map_err(|e| e.to_string())?;
    if let Some(output) = output {
        let written = if output.ends_with(".qoa") {
            std::fs::write(output, render.to_qoa())
        } else if output.ends_with(".f32") {
            let bytes: Vec<u8> = render
                .frames()
                .iter()
                .flat_map(|s| s.to_le_bytes())
                .collect();
            std::fs::write(output, bytes)
        } else if output.ends_with(".wav") {
            write_wav(output, render.sample_rate(), 2, &render.to_s16())
        } else {
            write_raw(output, &render.to_s16())
        };
        written.map_err(|e| format!("{output}: {e}"))?;
    }
    Ok((
        format!(
            "{} frames, {:.2} s at {} Hz, stereo{}",
            render.frame_count(),
            render.frame_count() as f64 / f64::from(render.sample_rate()),
            render.sample_rate(),
            if render.is_loop() { ", a loop" } else { "" }
        ),
        Measured::of(
            render.frames(),
            2,
            render.sample_rate(),
            Some(render.is_loop()),
        ),
    ))
}

#[cfg(not(feature = "render-advanced"))]
fn studio(
    _input: &str,
    _output: Option<&str>,
    _rate: Option<u32>,
) -> Result<(String, Measured), String> {
    Err("rendering a .score needs the `render-advanced` feature".into())
}

/// What `--measure` reports: the numbers a preview script computes from
/// the written file, taken from the render itself.
struct Measured {
    frames: usize,
    channels: usize,
    rate: u32,
    peak_dbfs: f64,
    rms_dbfs: f64,
    /// Samples at or past full scale: what a 16-bit file would clip.
    full_scale: usize,
    /// Until the last sample above -60 dBFS.
    sounding_secs: f64,
    /// `Some` where the render knows whether it is a loop.
    looped: Option<bool>,
    /// The wrap, last frame to first: the largest jump on a channel
    /// against the 99.9th percentile of the piece's own frame-to-frame
    /// steps. Around 1 is a step the piece takes anyway; far above it, a
    /// click.
    seam_jump: f64,
    /// The level of the first second against the last, in dB.
    seam_level_db: f64,
    /// The RMS of every quarter second, in dBFS.
    quarters_dbfs: Vec<f64>,
}

fn dbfs(power: f64) -> f64 {
    10.0 * power.max(1e-20).log10()
}

impl Measured {
    fn of(frames: &[f32], channels: usize, rate: u32, looped: Option<bool>) -> Self {
        let channels = channels.max(1);
        let count = frames.len() / channels;
        let power = |window: &[f32]| {
            if window.is_empty() {
                0.0
            } else {
                window
                    .iter()
                    .map(|&s| f64::from(s) * f64::from(s))
                    .sum::<f64>()
                    / window.len() as f64
            }
        };
        let peak = frames
            .iter()
            .fold(0.0f64, |m, &s| m.max(f64::from(s.abs())));
        let full_scale = frames.iter().filter(|s| s.abs() >= 1.0).count();
        let floor = 1e-3; // -60 dBFS
        let sounding = frames
            .iter()
            .rposition(|s| f64::from(s.abs()) > floor)
            .map_or(0.0, |i| (i / channels + 1) as f64 / f64::from(rate.max(1)));
        // The seam, as a preview script measures it on the file.
        let (seam_jump, seam_level_db) = if count >= 2 {
            let first = &frames[..channels];
            let last = &frames[(count - 1) * channels..];
            let jump = first
                .iter()
                .zip(last)
                .fold(0.0f64, |m, (&a, &b)| m.max(f64::from((a - b).abs())));
            let mut steps: Vec<f64> = frames
                .chunks(channels)
                .zip(frames.chunks(channels).skip(1))
                .map(|(a, b)| {
                    a.iter()
                        .zip(b)
                        .fold(0.0f64, |m, (&x, &y)| m.max(f64::from((x - y).abs())))
                })
                .collect();
            steps.sort_by(|a, b| a.total_cmp(b));
            let typical = steps[((steps.len() - 1) as f64 * 0.999).round() as usize];
            let second = (rate as usize).clamp(1, count) * channels;
            let level =
                dbfs(power(&frames[..second])) - dbfs(power(&frames[frames.len() - second..]));
            (jump / typical.max(1e-9), level)
        } else {
            (0.0, 0.0)
        };
        let quarter = (rate as usize / 4).max(1) * channels;
        let quarters_dbfs = frames.chunks(quarter).map(|w| dbfs(power(w))).collect();
        Self {
            frames: count,
            channels,
            rate,
            peak_dbfs: 20.0 * peak.max(1e-10).log10(),
            rms_dbfs: dbfs(power(frames)),
            full_scale,
            sounding_secs: sounding,
            looped,
            seam_jump,
            seam_level_db,
            quarters_dbfs,
        }
    }

    /// One `key value` a line; a script reads it with a split.
    fn report(&self) -> String {
        use std::fmt::Write;
        let mut out = String::new();
        let _ = writeln!(out, "frames {}", self.frames);
        let _ = writeln!(out, "channels {}", self.channels);
        let _ = writeln!(out, "rate {}", self.rate);
        let _ = writeln!(
            out,
            "seconds {:.3}",
            self.frames as f64 / f64::from(self.rate.max(1))
        );
        let _ = writeln!(out, "peak_dbfs {:.2}", self.peak_dbfs);
        let _ = writeln!(out, "rms_dbfs {:.2}", self.rms_dbfs);
        let _ = writeln!(out, "full_scale {}", self.full_scale);
        let _ = writeln!(out, "sounding_secs {:.3}", self.sounding_secs);
        if let Some(looped) = self.looped {
            let _ = writeln!(out, "loop {}", u8::from(looped));
        }
        let _ = writeln!(out, "seam_jump {:.2}", self.seam_jump);
        let _ = writeln!(out, "seam_level_db {:.2}", self.seam_level_db);
        let quarters: Vec<String> = self
            .quarters_dbfs
            .iter()
            .map(|q| format!("{q:.1}"))
            .collect();
        let _ = writeln!(out, "rms_dbfs_quarters {}", quarters.join(","));
        out
    }
}

/// A canonical 44-byte RIFF header, then the samples, little-endian.
fn write_wav(path: &str, rate: u32, channels: u16, samples: &[i16]) -> std::io::Result<()> {
    let data_len = u32::try_from(samples.len() * 2).expect("under 4 GiB");
    let block = 2 * channels;
    let mut out = std::io::BufWriter::new(std::fs::File::create(path)?);
    out.write_all(b"RIFF")?;
    out.write_all(&(36 + data_len).to_le_bytes())?;
    out.write_all(b"WAVEfmt ")?;
    out.write_all(&16u32.to_le_bytes())?; // fmt chunk size
    out.write_all(&1u16.to_le_bytes())?; // PCM
    out.write_all(&channels.to_le_bytes())?;
    out.write_all(&rate.to_le_bytes())?;
    out.write_all(&(rate * u32::from(block)).to_le_bytes())?; // bytes per second
    out.write_all(&block.to_le_bytes())?; // block align
    out.write_all(&16u16.to_le_bytes())?; // bits per sample
    out.write_all(b"data")?;
    out.write_all(&data_len.to_le_bytes())?;
    for sample in samples {
        out.write_all(&sample.to_le_bytes())?;
    }
    out.flush()
}

/// The samples alone: signed 16-bit little-endian.
fn write_raw(path: &str, samples: &[i16]) -> std::io::Result<()> {
    let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
    std::fs::write(path, bytes)
}

#[cfg(test)]
mod tests {
    use super::Measured;

    #[test]
    fn a_full_scale_square_measures_as_one() {
        let frames: Vec<f32> = (0..48_000)
            .map(|i| if i % 2 == 0 { 1.0 } else { -1.0 })
            .collect();
        let m = Measured::of(&frames, 1, 48_000, Some(true));
        assert_eq!(m.frames, 48_000);
        assert!(m.peak_dbfs.abs() < 1e-9, "{}", m.peak_dbfs);
        assert!(m.rms_dbfs.abs() < 1e-9, "{}", m.rms_dbfs);
        assert_eq!(m.full_scale, 48_000);
        assert!((m.sounding_secs - 1.0).abs() < 1e-9);
        assert_eq!(m.quarters_dbfs.len(), 4);
        // The wrap steps 2.0 like every other frame: a jump of exactly 1.
        assert!((m.seam_jump - 1.0).abs() < 1e-9, "{}", m.seam_jump);
        assert!(m.seam_level_db.abs() < 1e-9);
        assert!(m.report().contains("loop 1\n"));
    }

    #[test]
    fn silence_and_a_click_at_the_seam_are_told_apart() {
        let silence = vec![0.0f32; 2 * 1_000];
        let m = Measured::of(&silence, 2, 1_000, None);
        assert_eq!(m.sounding_secs, 0.0);
        assert_eq!(m.full_scale, 0);
        assert!(m.peak_dbfs <= -200.0);
        assert!(!m.report().contains("loop"));

        // Four seconds of a smooth ramp whose end does not meet its start.
        let ramp: Vec<f32> = (0..4_000).map(|i| i as f32 / 4_000.0 * 0.5).collect();
        let m = Measured::of(&ramp, 1, 1_000, Some(true));
        assert!(m.seam_jump > 100.0, "{}", m.seam_jump);
        assert!(m.seam_level_db < -3.0, "{}", m.seam_level_db);
    }
}
