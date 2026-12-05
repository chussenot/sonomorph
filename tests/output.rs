//! `output::Mix` and `output::Device`: a program's own mix on the device.

#![cfg(feature = "output")]

use sonomorph::advanced;
use sonomorph::chip8::{self, Command, MixerConfig};
use sonomorph::output::{device_names, Device, DeviceConfig, Mix, OutputError};

#[derive(Clone, Copy, PartialEq)]
enum Cue {
    Blip,
}

impl chip8::Sound for Cue {
    fn pcm(self) -> &'static [u8] {
        &[0xFF, 0x80, 0x00, 0x80, 0xFF]
    }
}

impl advanced::Sound for Cue {
    fn clip(self) -> advanced::Clip {
        advanced::Clip::MuLaw(&[0xFF, 0x80, 0x00, 0x80, 0xFF])
    }
}

/// What a program sends: the mixer's commands and its own.
enum Msg {
    Chip8(Command<Cue>),
    Advanced(Command<Cue>),
    Gain(f32),
}

/// Both engines' mixers under one gain, in one callback.
struct Band {
    chip8: chip8::Mixer<Cue>,
    advanced: advanced::Mixer<Cue>,
    gain: f32,
    scratch: Vec<f32>,
}

impl Band {
    fn new(rate: u32) -> Self {
        Self {
            chip8: chip8::Mixer::with_config(MixerConfig::default(), rate),
            advanced: advanced::Mixer::new(rate),
            gain: 1.0,
            scratch: vec![0.0; 8192],
        }
    }
}

impl Mix for Band {
    type Command = Msg;

    fn apply(&mut self, msg: Msg) {
        match msg {
            Msg::Chip8(c) => self.chip8.apply(c),
            Msg::Advanced(c) => self.advanced.apply(c),
            Msg::Gain(g) => self.gain = g,
        }
    }

    fn render(&mut self, out: &mut [f32], channels: usize) {
        self.chip8.render(out, channels);
        let n = out.len().min(self.scratch.len());
        self.advanced.render(&mut self.scratch[..n], channels);
        for (o, s) in out.iter_mut().zip(&self.scratch) {
            *o = (*o + s) * self.gain;
        }
    }
}

#[test]
#[cfg_attr(
    windows,
    ignore = "cpal's WASAPI host faults on the windows-latest runner, which has no working endpoint (sono-3o1.1)"
)]
fn a_program_runs_its_own_mix_on_the_device_or_learns_why_not() {
    // Without a device (CI) the error says so and `make` never runs; with
    // one, the band plays and takes commands.
    let mut made = false;
    let opened: Result<Device<Msg>, OutputError> = Device::open(|rate| {
        made = true;
        assert!(rate > 0);
        Band::new(rate)
    });
    match opened {
        Ok(device) => {
            assert!(made);
            assert!(device.sample_rate() > 0);
            device.send(Msg::Gain(0.5));
            device.send(Msg::Chip8(Command::Play {
                sound: Cue::Blip,
                gain: 1.0,
                pan: 0.0,
                pitch: 1.0,
                duck: 0.0,
            }));
            device.send(Msg::Advanced(Command::Music(Some(Cue::Blip))));
            assert!(device.try_send(Msg::Gain(0.4)).is_ok());
            std::thread::sleep(std::time::Duration::from_millis(50));
            assert_eq!(
                device.dropped(),
                0,
                "a session at play's pace drops nothing"
            );
        }
        Err(OutputError::NoDevice) => assert!(!made, "make is not called without a device"),
        Err(err) => eprintln!("the device refused: {err}"),
    }
}

#[test]
#[cfg_attr(
    windows,
    ignore = "cpal's WASAPI host faults on the windows-latest runner, which has no working endpoint (sono-3o1.1)"
)]
fn try_open_passes_the_mix_builders_own_error_through() {
    #[derive(Debug)]
    enum Why {
        Device(OutputError),
        Score,
    }
    impl From<OutputError> for Why {
        fn from(err: OutputError) -> Self {
            Why::Device(err)
        }
    }
    let opened = Device::<Msg>::try_open(|_rate| Err::<Band, Why>(Why::Score));
    match opened {
        // The builder ran and its own error came back as it is.
        Err(Why::Score) => {}
        // No device, or one that refuses: the builder never ran.
        Err(Why::Device(err)) => eprintln!("no device: {err}"),
        Ok(_) => panic!("opened without a mix"),
    }
}

#[test]
fn the_band_renders_both_engines_without_a_device() {
    let mut band = Band::new(48_000);
    band.apply(Msg::Chip8(Command::Play {
        sound: Cue::Blip,
        gain: 1.0,
        pan: 0.0,
        pitch: 1.0,
        duck: 0.0,
    }));
    band.apply(Msg::Gain(0.5));
    let mut out = vec![1.0f32; 2 * 480];
    band.render(&mut out, 2);
    assert!(out.iter().all(|s| s.is_finite() && s.abs() <= 0.5));
    assert!(out.iter().any(|s| *s != 0.0), "the blip sounds");
}

#[test]
#[cfg_attr(
    windows,
    ignore = "cpal's WASAPI host faults on the windows-latest runner, which has no working endpoint (sono-3o1.1)"
)]
fn a_program_that_must_run_anywhere_opens_or_goes_silent() {
    let device = Device::<Msg>::open_or_silent(Band::new);
    assert_eq!(device.is_silent(), Device::<Msg>::open(Band::new).is_err());
    device.send(Msg::Gain(0.0));
    if device.is_silent() {
        assert_eq!(device.sample_rate(), 48_000);
    }
    let output = chip8::Output::<Cue>::open_or_silent(MixerConfig::default());
    assert_eq!(output.is_silent(), device.is_silent());
    output.send(Command::Music(Some(Cue::Blip)));
    let output = advanced::Output::<Cue>::open_or_silent(MixerConfig::default());
    assert_eq!(output.is_silent(), device.is_silent());
    output.send(Command::CutHeld);
}

#[test]
#[cfg_attr(
    windows,
    ignore = "cpal's WASAPI host faults on the windows-latest runner, which has no working endpoint (sono-3o1.1)"
)]
fn a_device_no_host_lists_is_named_in_the_refusal() {
    let names = device_names();
    let mut config = DeviceConfig::default();
    config.device = Some("no such device, surely".into());
    assert!(!names.iter().any(|n| n.contains("no such device")));
    match Device::<Msg>::open_configured(&config, Band::new) {
        Err(OutputError::NoSuchDevice(name)) => assert_eq!(name, "no such device, surely"),
        other => panic!("{other:?}"),
    }
    // And the same through every wrapper.
    assert!(matches!(
        chip8::Output::<Cue>::open_on(MixerConfig::default(), &config),
        Err(OutputError::NoSuchDevice(_))
    ));
    assert!(matches!(
        advanced::Output::<Cue>::open_on(MixerConfig::default(), &config),
        Err(OutputError::NoSuchDevice(_))
    ));
}

#[test]
#[cfg_attr(
    windows,
    ignore = "cpal's WASAPI host faults on the windows-latest runner, which has no working endpoint (sono-3o1.1)"
)]
fn a_named_device_and_a_buffer_open_or_say_why_not() {
    // The first device the host lists, under its own name, with a small
    // buffer: on a machine with sound it opens; without one the refusal
    // names the reason. (A listed device can open where the default does
    // not: a container with ALSA's `null` device and no default.)
    let mut config = DeviceConfig::default();
    config.device = device_names().first().cloned();
    config.buffer_frames = Some(256);
    match Device::<Msg>::open_configured(&config, Band::new) {
        Ok(device) => {
            assert!(device.sample_rate() > 0);
            device.send(Msg::Gain(0.2));
            std::thread::sleep(std::time::Duration::from_millis(50));
            assert_eq!(device.dropped(), 0);
        }
        Err(OutputError::NoDevice) => assert!(config.device.is_none(), "nothing listed"),
        // A device that will not take 256 frames says so and the program
        // falls back to the default; a device that is there but refuses
        // says the same to `open`.
        Err(OutputError::Device(why)) => eprintln!("the device refused: {why}"),
        Err(other) => panic!("{other:?}"),
    }
}
