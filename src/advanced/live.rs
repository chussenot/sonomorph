//! Playing a live [`Studio`] from another thread (`render-advanced`
//! feature): a bounded queue of events on one side, a renderer that fills
//! any buffer on the other.

use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};

use super::studio::{Param, Studio, Target, BLOCK_FRAMES};

/// Something to tell a studio that is playing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LiveEvent {
    /// Start a note ([`Studio::note_on`]).
    NoteOn {
        /// The instrument's index.
        instrument: u8,
        /// A MIDI note number; may be fractional.
        pitch: f32,
        /// 1 to 127.
        velocity: u8,
    },
    /// Release the notes of that pitch ([`Studio::note_off`]).
    NoteOff {
        /// The instrument's index.
        instrument: u8,
        /// The pitch the note was started with.
        pitch: f32,
    },
    /// Release every live note.
    AllNotesOff,
    /// Move a parameter ([`Studio::set`]).
    Set {
        /// Whose.
        target: Target,
        /// Which.
        param: Param,
        /// Where to, in the parameter's unit.
        value: f32,
    },
}

/// The queue is full: the player is not keeping up, or was dropped. The
/// event was not delivered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QueueFull;

impl std::fmt::Display for QueueFull {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the live queue is full or its player is gone")
    }
}

impl std::error::Error for QueueFull {}

/// The playing side's handle: cheap to clone, usable from any thread.
#[derive(Debug, Clone)]
pub struct LiveControl {
    events: SyncSender<LiveEvent>,
}

impl LiveControl {
    /// Hands an event to the player. Never blocks.
    ///
    /// # Errors
    ///
    /// [`QueueFull`] when the queue has no room (the event is dropped: a
    /// caller that must not lose a note-off should try again) or the
    /// player is gone.
    pub fn send(&self, event: LiveEvent) -> Result<(), QueueFull> {
        self.events.try_send(event).map_err(|e| match e {
            TrySendError::Full(_) | TrySendError::Disconnected(_) => QueueFull,
        })
    }
}

/// The audio side: owns the studio and renders it, taking events as they
/// come. Give it to the audio callback.
#[derive(Debug)]
pub struct LivePlayer {
    studio: Studio,
    events: Receiver<LiveEvent>,
    /// What is left of the last block, interleaved, and where it starts.
    carry: [f32; BLOCK_FRAMES * 2],
    carry_at: usize,
    carry_len: usize,
    refused: u64,
}

/// Splits a live studio into the two ends of a queue of `capacity` events:
/// a [`LiveControl`] to play it with, and the [`LivePlayer`] that renders.
/// The queue is allocated here, once.
///
/// # Panics
///
/// If `studio` was not opened with [`Studio::open_live`].
pub fn live(studio: Studio, capacity: usize) -> (LiveControl, LivePlayer) {
    assert!(
        studio.is_live(),
        "live() needs a studio opened with Studio::open_live"
    );
    let (tx, rx) = sync_channel(capacity.max(1));
    (
        LiveControl { events: tx },
        LivePlayer {
            studio,
            events: rx,
            carry: [0.0; BLOCK_FRAMES * 2],
            carry_at: 0,
            carry_len: 0,
            refused: 0,
        },
    )
}

impl LivePlayer {
    /// Fills `out`, interleaved with `channels` channels a frame: left and
    /// right on the first two (their mean on a single one), silence on any
    /// others. Events are taken before every block of at most
    /// [`BLOCK_FRAMES`] frames, so a note starts within a millisecond of
    /// its turn, wherever the buffer's edges fall.
    ///
    /// Does not allocate, lock or block: for an audio callback.
    pub fn render(&mut self, out: &mut [f32], channels: usize) {
        if channels == 0 {
            return;
        }
        for frame in out.chunks_exact_mut(channels) {
            if self.carry_at == self.carry_len {
                self.refill();
            }
            let (l, r) = (self.carry[self.carry_at], self.carry[self.carry_at + 1]);
            self.carry_at += 2;
            match frame {
                [mono] => *mono = (l + r) * 0.5,
                [left, right, rest @ ..] => {
                    *left = l;
                    *right = r;
                    rest.fill(0.0);
                }
                [] => {}
            }
        }
    }

    fn refill(&mut self) {
        while let Ok(event) = self.events.try_recv() {
            let ok = match event {
                LiveEvent::NoteOn {
                    instrument,
                    pitch,
                    velocity,
                } => self.studio.note_on(instrument, pitch, velocity).is_ok(),
                LiveEvent::NoteOff { instrument, pitch } => {
                    self.studio.note_off(instrument, pitch);
                    true
                }
                LiveEvent::AllNotesOff => {
                    self.studio.all_notes_off();
                    true
                }
                LiveEvent::Set {
                    target,
                    param,
                    value,
                } => self.studio.set(target, param, value).is_ok(),
            };
            if !ok {
                self.refused += 1;
            }
        }
        self.carry_at = 0;
        self.carry_len = 0;
        if let Some((left, right)) = self.studio.next_block() {
            for (i, (l, r)) in left.iter().zip(right).enumerate() {
                self.carry[i * 2] = *l;
                self.carry[i * 2 + 1] = *r;
            }
            self.carry_len = left.len() * 2;
        } else {
            // A live studio never ends; if it did, play silence.
            self.carry[..2].fill(0.0);
            self.carry_len = 2;
        }
    }

    /// The studio being played, to read its names and rate.
    pub fn studio(&self) -> &Studio {
        &self.studio
    }

    /// Events the studio refused so far (no such instrument, a value out
    /// of range): a mapping's mistake, counted and not hidden.
    pub fn refused(&self) -> u64 {
        self.refused
    }
}
