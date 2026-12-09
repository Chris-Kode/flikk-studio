//! Cohere Transcribe 2 hearing the speech a piece at a time: the
//! stretches voice activity found, the short ones together with their
//! neighbours and the long ones cut where they are quietest, so each piece
//! is one pass of the model ([`PIECE`]), reports progress, and on the GPU
//! takes a turn of its own (`flikk_os::gpu`).

use super::config::{CUT_WITHIN, LANGUAGES, MAX_THREADS, PIECE, QUIET, STEP_MS};
use crate::transcribe;
use crate::transcription::{Progress, Transcribed, Transcriber};
use crate::{ModelFile, SPEECH_RATE};
use anyhow::{Context, Result, anyhow, bail};
use flikk_core::analysis::Word;
use flikk_core::time::{Time, TimeRange};
use flikk_os::gpu;
use flikk_os::sync::lock;
use std::ops::Range;
use std::sync::Mutex;
use transcribe_cpp::{Error, Model, RunOptions, Session, SessionOptions, TimestampKind};

/// The loaded model, shared by every job. Loading takes a moment, so it
/// happens once on first use.
pub struct Cohere {
    file: &'static ModelFile,
    model: Mutex<Option<Model>>,
}

impl Cohere {
    /// Runs the size in `file`, one of [`super::config`]'s.
    pub fn new(file: &'static ModelFile) -> Self {
        Self {
            file,
            model: Mutex::default(),
        }
    }

    fn model(&self) -> Result<Model> {
        let mut model = lock(&self.model);
        // Its file was deleted: let go of it, and fail as if never there.
        if !self.file.is_present() {
            *model = None;
        }
        if let Some(model) = &*model {
            return Ok(model.clone());
        }
        let loaded = transcribe::load(&self.file.locate()?, self.file.what)?;
        *model = Some(loaded.clone());
        Ok(loaded)
    }
}

impl Transcriber for Cohere {
    fn transcribe(
        &self,
        audio: &[f32],
        speech: &[Range<usize>],
        language: Option<&str>,
        progress: Progress,
        unit: gpu::Unit<'_>,
    ) -> Result<Transcribed> {
        let model = self.model()?;
        let options = SessionOptions {
            n_threads: threads(),
            ..SessionOptions::default()
        };
        let mut hearing = Hearing {
            session: model
                .session_with(&options)
                .context("could not start the transcription model")?,
            turns: transcribe::on_gpu(&model).then_some(unit),
        };
        let language = language.and_then(|tag| self.language(tag));
        let pieces = pieces(audio, speech);
        let total = pieces.iter().map(Range::len).sum::<usize>().max(1) as f32;
        let mut written = language;
        let mut done = 0;
        let mut words = Vec::new();
        for piece in pieces {
            if unit.cancelled() {
                bail!("canceled");
            }
            let samples = &audio[piece.clone()];
            let mut heard = hearing.hear(samples, language)?;
            // Left to tell the language, it times writing without spaces a
            // sentence at a time; told it, a character or two at a time.
            if language.is_none()
                && let Some(unspaced) = unspaced_language(&heard)
            {
                heard = hearing.hear(samples, Some(unspaced))?;
                written = written.or(Some(unspaced));
            }
            let at = |sample: usize| Time::from_secs_f64(sample as f64 / SPEECH_RATE as f64);
            let piece_time = TimeRange::new(at(piece.start), at(piece.end));
            words.extend(heard.iter().filter_map(|w| word(w, piece_time)));
            done += piece.len();
            progress(done as f32 / total);
        }
        Ok(Transcribed {
            language: written,
            words,
        })
    }

    fn language(&self, tag: &str) -> Option<&'static str> {
        LANGUAGES.iter().copied().find(|code| *code == tag)
    }
}

/// One item being heard: the model's session, and the GPU turns its
/// pieces take when the model is on the GPU.
struct Hearing<'a> {
    session: Session,
    turns: Option<gpu::Unit<'a>>,
}

impl Hearing<'_> {
    /// The words in one piece of at most [`PIECE`] samples, timed from its
    /// start, said in `language` or in the one the model tells.
    fn hear(&mut self, piece: &[f32], language: Option<&str>) -> Result<Vec<transcribe_cpp::Word>> {
        let options = RunOptions {
            timestamps: TimestampKind::Word,
            language: language.map(str::to_owned),
            ..RunOptions::default()
        };
        let _turn = match self.turns {
            Some(unit) => Some(unit.take().ok_or_else(|| anyhow!("canceled"))?),
            None => None,
        };
        match self.session.run(piece, &options) {
            Ok(heard) => Ok(heard.words),
            // It began to repeat itself and was stopped: what it wrote
            // until then stays.
            Err(Error::OutputRepetition {
                partial: Some(heard),
                ..
            }) => Ok(heard.words),
            // It repeated itself all the way to its limit: none of that
            // was said, and the rest of the item still is.
            Err(Error::OutputTruncated { .. }) => Ok(Vec::new()),
            Err(e) => Err(anyhow!("Cohere Transcribe failed: {e}")),
        }
    }
}

/// The pieces the model hears of `speech`, in order: stretches that fit
/// one piece together make one, with the pause between them, so a short
/// phrase is heard with its neighbours (alone, its language is harder to
/// tell); a stretch longer than a piece is cut where it is quietest.
/// Stretches too short to hold a word are left out.
fn pieces(audio: &[f32], speech: &[Range<usize>]) -> Vec<Range<usize>> {
    let mut pieces: Vec<Range<usize>> = Vec::new();
    for stretch in speech {
        let mut rest = stretch.start..stretch.end.min(audio.len());
        if rest.len() < QUIET {
            continue;
        }
        if let Some(last) = pieces.last_mut()
            && rest.end - last.start <= PIECE
        {
            last.end = rest.end;
            continue;
        }
        while rest.len() > PIECE {
            let cut = quietest(audio, rest.start + PIECE - CUT_WITHIN..rest.start + PIECE);
            pieces.push(rest.start..cut);
            rest.start = cut;
        }
        pieces.push(rest);
    }
    pieces
}

/// The middle of the quietest [`QUIET`] samples of `audio` in `within`.
fn quietest(audio: &[f32], within: Range<usize>) -> usize {
    let energy = |from: usize| audio[from..from + QUIET].iter().map(|s| s * s).sum::<f32>();
    within
        .clone()
        .step_by(QUIET)
        .filter(|from| from + QUIET <= within.end)
        .min_by(|a, b| energy(*a).total_cmp(&energy(*b)))
        .map_or(within.end, |from| from + QUIET / 2)
}

/// The language of `words` written without spaces between them, when most
/// of what was heard is: Japanese when any of it is kana, else Chinese.
fn unspaced_language(words: &[transcribe_cpp::Word]) -> Option<&'static str> {
    let (mut kana, mut han, mut other) = (0, 0, 0);
    let letters = words.iter().flat_map(|w| w.text.chars());
    for letter in letters.filter(|c| c.is_alphanumeric()) {
        match letter as u32 {
            0x3040..=0x30FF => kana += 1,
            0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF => han += 1,
            _ => other += 1,
        }
    }
    match (kana, han) {
        _ if kana + han <= other => None,
        (0, _) => Some("zh"),
        _ => Some("ja"),
    }
}

/// A word the model heard in a piece of the audio, which spans `piece`:
/// its times from the start of the audio, kept inside the piece. The model
/// gives no chance of a word being right, so each counts as sure.
fn word(heard: &transcribe_cpp::Word, piece: TimeRange) -> Option<Word> {
    let text = heard.text.trim();
    if text.is_empty() {
        return None;
    }
    let at = |ms: i64| (piece.start + Time::from_millis(ms)).clamp(piece.start, piece.end);
    let end = heard.t1_ms.max(heard.t0_ms + STEP_MS);
    Some(Word {
        range: TimeRange::new(at(heard.t0_ms), at(end)),
        text: text.to_owned(),
        confidence: 1.0,
        speaker: None,
    })
}

fn threads() -> i32 {
    std::thread::available_parallelism()
        .map(|n| n.get().min(MAX_THREADS))
        .unwrap_or(4) as i32
}
