//! Transcription: the words said in the stretches voice activity found,
//! each with where it starts and ends.

pub mod cohere;

use crate::Model;
use anyhow::Result;
use flikk_core::analysis::Word;
use flikk_os::gpu;
use std::ops::Range;
use std::sync::Arc;

/// The models that can do it, the default first.
pub const MODELS: &[&Model] = &cohere::SIZES;

/// Turns speech into words.
pub trait Transcriber: Send + Sync {
    /// The words in the stretches `speech` (in samples, in order) of
    /// [`SPEECH_RATE`](crate::SPEECH_RATE) mono `audio`. `language` is an
    /// ISO 639-1 hint; without one, or with one the model does not know,
    /// the model tells the language on its own. On the GPU the speech is
    /// heard in turns of `unit` (`flikk_os::gpu`), and it fails with
    /// "canceled" once that is cancelled.
    fn transcribe(
        &self,
        audio: &[f32],
        speech: &[Range<usize>],
        language: Option<&str>,
        progress: Progress,
        unit: gpu::Unit<'_>,
    ) -> Result<Transcribed>;

    /// The model's code for the two-letter language `tag`, if it knows it.
    fn language(&self, tag: &str) -> Option<&'static str>;
}

/// Takes 0..1, from whichever thread the model reports on.
pub type Progress = Arc<dyn Fn(f32) + Send + Sync>;

/// Recognized words, and their language when it is known.
pub struct Transcribed {
    /// The language given, or the one the words are plainly written in.
    /// `None` when the model told it on its own: it does not say which.
    pub language: Option<&'static str>,
    pub words: Vec<Word>,
}

/// The runner of `model`, one of [`MODELS`].
#[cfg(feature = "speech")]
pub fn runner(model: &Model) -> Box<dyn Transcriber> {
    match model.id {
        id if cohere::SIZES.iter().any(|m| m.id == id) => {
            Box::new(cohere::Cohere::new(&model.files[0]))
        }
        id => unreachable!("{id} is not a transcription model"),
    }
}
