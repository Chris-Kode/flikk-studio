//! Silero's chance of speech in each window, heard twice (see
//! [`BLOCK`]), read into tight speech ranges and the looser stretches a
//! transcriber hears.

use super::config::{
    BLOCK, DOUBT, FILE, MIN_SILENCE, SPEECH_PAD, THREADS, THRESHOLD, WARM_UP, WINDOW,
};
use crate::transcribe;
use crate::voice_activity::{Speech, VoiceActivity, ranges};
use anyhow::{Context, Result};
use flikk_core::time::{Time, TimeRange};
use flikk_os::sync::lock;
use std::ops::Range;
use std::sync::Mutex;
use transcribe_cpp::{VadOptions, VadSession, VadSessionOptions};

/// The loaded model, shared by every job.
#[derive(Default)]
pub struct Silero {
    /// Hears one item at a time.
    vad: Mutex<Option<VadSession>>,
}

impl VoiceActivity for Silero {
    fn hear(&self, audio: &[f32], progress: &dyn Fn(f32)) -> Result<Speech> {
        let heard = self.probabilities(audio, progress)?;
        Ok(Speech {
            ranges: heard.speech(),
            stretches: heard.stretches(),
        })
    }
}

impl Silero {
    /// Silero's chance of speech through 16 kHz mono `audio`.
    fn probabilities(&self, audio: &[f32], progress: &dyn Fn(f32)) -> Result<Heard> {
        let mut vad = lock(&self.vad);
        // Its files were deleted: let go of it, and fail as if never there.
        if !super::MODEL.is_downloaded() {
            *vad = None;
        }
        if vad.is_none() {
            let options = VadSessionOptions { n_threads: THREADS };
            let loaded = transcribe::load(&FILE.locate()?, FILE.what)?
                .vad_session_with(&options)
                .context("could not start the voice activity model")?;
            *vad = Some(loaded);
        }
        let vad = vad.as_mut().expect("loaded above");
        if audio.is_empty() {
            return Ok(Heard {
                probs: Vec::new(),
                len: 0,
            });
        }
        // Each run starts afresh, and only its chances are read: the
        // ranges are shaped here.
        let mut chances = |audio: &[f32]| {
            vad.run(audio, &VadOptions::default())
                .map(|heard| heard.probs)
                .context("voice activity detection failed")
        };
        let mut probs = chances(audio)?;
        progress(0.5);
        for from in (0..audio.len()).step_by(BLOCK) {
            let warm = from.saturating_sub(WARM_UP);
            let block = chances(&audio[warm..(from + BLOCK).min(audio.len())])?;
            let block = block.get((from - warm) / WINDOW..).unwrap_or_default();
            for (p, &q) in probs.iter_mut().skip(from / WINDOW).zip(block) {
                *p = p.max(q);
            }
            progress(0.5 + 0.5 * (from + BLOCK).min(audio.len()) as f32 / audio.len() as f32);
        }
        Ok(Heard {
            probs,
            len: audio.len(),
        })
    }
}

/// Silero's chance of speech in each window of an item's audio.
struct Heard {
    probs: Vec<f32>,
    /// Samples of audio.
    len: usize,
}

impl Heard {
    /// Speech ranges as tight as the energy VAD's, joined and dropped as
    /// its are. Silero doubts speech a window or two after it ends, so the
    /// ranges need no padding after.
    fn speech(&self) -> Vec<TimeRange> {
        let mut talking = false;
        let voiced: Vec<bool> = self
            .probs
            .iter()
            .map(|&p| {
                talking = p >= THRESHOLD || (talking && p >= DOUBT);
                talking
            })
            .collect();
        ranges(&voiced, WINDOW, self.len, Time::ZERO)
    }

    /// The stretches of speech a transcriber hears, in samples. They are at least
    /// [`MIN_SILENCE`] apart, so their padding never meets.
    fn stretches(&self) -> Vec<Range<usize>> {
        let len = self.len;
        let mut out = Vec::new();
        // Where the current stretch started, and where Silero began to
        // doubt it.
        let mut start = None;
        let mut doubt = None;
        for (i, &p) in self.probs.iter().enumerate() {
            let at = i * WINDOW;
            if p >= THRESHOLD {
                start.get_or_insert(at);
                doubt = None;
            } else if p < DOUBT
                && let Some(s) = start
            {
                let d = *doubt.get_or_insert(at);
                if at - d >= MIN_SILENCE {
                    out.push(s..d);
                    (start, doubt) = (None, None);
                }
            }
        }
        out.extend(start.map(|s| s..len));
        out.into_iter()
            .map(|r| r.start.saturating_sub(SPEECH_PAD)..(r.end + SPEECH_PAD).min(len))
            .collect()
    }
}
