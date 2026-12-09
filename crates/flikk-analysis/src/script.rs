//! A script timed in a recording of it: a voiceover's words, or those of
//! a take a provider read. The transcription model hears the recording,
//! and each word of the script takes the times of the heard word that
//! says it ([`follow`]); without the model, or where what it hears is not
//! the script, the edges are measured on the audio levels instead.

use crate::{Shared, Voice, align, ffmpeg};
use flikk_core::analysis::Word;
use flikk_core::cloud;
use flikk_core::services::{ServiceError, ServiceResult};
use flikk_core::time::{Time, TimeRange};
use flikk_models::Task as ModelTask;
use flikk_models::transcription::Progress;
use flikk_os::gpu;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// A script was followed when at least this share of it was heard.
const FOLLOWED: f32 = 0.5;
/// The most pairs of script and heard units compared: two wordings of
/// three quarters of an hour of speech. Past it the script is not followed.
const MOST_COMPARED: usize = 32_000_000;

/// `script`'s words with where each is said in the file at `path`.
pub(crate) fn time(
    shared: &Shared,
    path: &Path,
    script: &str,
    marks: cloud::DeliveryMarks,
) -> ServiceResult<Vec<Word>> {
    let audio = ffmpeg::extract_audio(path, 0, None, &|_| {}, &|| false)
        .map_err(|e| ServiceError(format!("{e:#}")))?;
    if audio.is_empty() {
        return Err(ServiceError("The take has no sound.".into()));
    }
    let (levels, sound) = align::measure(&audio);
    let voice = Voice::energy(&audio);
    let end = Time::from_secs_f64(audio.len() as f64 / ffmpeg::SAMPLE_RATE as f64);
    let mut words: Vec<Word> = cloud::spoken_words(script, marks)
        .into_iter()
        .map(|text| Word {
            range: TimeRange::new(Time::ZERO, Time::ZERO),
            text,
            confidence: 1.0,
            speaker: None,
        })
        .collect();
    align::spread(&mut words, &voice.speech, Time::ZERO, end);
    // The user waits on it, and has no way to cancel it.
    let never = AtomicBool::new(false);
    let unit = gpu::Unit::Unlisted {
        level: gpu::Level::Asked,
        cancel: &never,
    };
    match follow(shared, &audio, &voice, &mut words, Arc::new(|_| {}), unit) {
        Ok(true) => {}
        _ => align::refine(&mut words, &levels, &sound),
    }
    Ok(words)
}

/// Time a script's `words` (in the order written, roughly timed) by where
/// the transcription model hears them in `audio`, where `voice` reads
/// them; whether it did. It did not when the model can't be had, or when
/// under [`FOLLOWED`] of the script was heard (a language the model does
/// not know, another text): the words then keep their rough times.
pub(crate) fn follow(
    shared: &Shared,
    audio: &[f32],
    voice: &Voice,
    words: &mut [Word],
    progress: Progress,
    unit: gpu::Unit<'_>,
) -> anyhow::Result<bool> {
    if !ModelTask::Transcription.model().is_downloaded() {
        return Ok(false);
    }
    // A script read aloud is clean speech: without Silero's stretches, the
    // energy VAD's are right.
    let sample =
        |t: Time| ((t.as_secs_f64() * ffmpeg::SAMPLE_RATE as f64) as usize).min(audio.len());
    let spoken = |r: &TimeRange| sample(r.start)..sample(r.end);
    let stretches = match &voice.stretches {
        Some(stretches) => stretches.clone(),
        None => voice.speech.iter().map(spoken).collect(),
    };
    let Some(heard) = crate::transcribe(shared, audio, &stretches, None, progress, unit)? else {
        return Ok(false);
    };
    let end = Time::from_secs_f64(audio.len() as f64 / ffmpeg::SAMPLE_RATE as f64);
    Ok(place(words, &heard.words, &voice.speech, end))
}

/// Move `words` onto the `heard` words that say them; whether enough of
/// them were found. The words heard in the order written keep the times
/// they were heard at. Those between two of them (written one way and
/// heard another, or not said at all) share the `speech` in between by how
/// long each is written, up to `end` after the last one heard.
fn place(words: &mut [Word], heard: &[Word], speech: &[TimeRange], end: Time) -> bool {
    let written = units(words);
    let said = units(heard);
    let Some(pairs) = in_common(&written, &said) else {
        return false;
    };
    if pairs.is_empty() || (pairs.len() as f32) < FOLLOWED * written.len() as f32 {
        return false;
    }
    // Where each word is heard: from its first unit found to its last.
    let mut found: Vec<Option<TimeRange>> = vec![None; words.len()];
    for (w, s) in pairs {
        let at = said[s].time(heard);
        let range = &mut found[written[w].word];
        *range = Some(range.map_or(at, |r| {
            TimeRange::new(r.start.min(at.start), r.end.max(at.end))
        }));
    }
    let (mut next, mut after) = (0, Time::ZERO);
    for (word, range) in found.into_iter().enumerate() {
        let Some(range) = range else { continue };
        align::spread(&mut words[next..word], speech, after, range.start);
        words[word].range = range;
        (next, after) = (word + 1, range.end);
    }
    align::spread(&mut words[next..], speech, after, end);
    true
}

/// What two wordings of the same speech are compared by: a word without
/// its case and punctuation, or each character of one written without
/// spaces (Chinese, Japanese), which one wording may split where the
/// other doesn't.
struct Unit {
    /// The word it is, or is part of.
    word: usize,
    text: String,
    /// The part of its word it is, from 0 to 1.
    part: (f64, f64),
}

impl Unit {
    /// When it is said, in a word of `words` said evenly.
    fn time(&self, words: &[Word]) -> TimeRange {
        let range = words[self.word].range;
        let at =
            |part: f64| range.start + Time::from_secs_f64(range.duration().as_secs_f64() * part);
        TimeRange::new(at(self.part.0), at(self.part.1))
    }
}

/// The units of `words`, in order. A word of punctuation alone has none.
fn units(words: &[Word]) -> Vec<Unit> {
    let unspaced = |c: &char| matches!(*c as u32, 0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF);
    let mut units = Vec::new();
    for (word, w) in words.iter().enumerate() {
        let text: String = w
            .text
            .chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect();
        if text.chars().any(|c| unspaced(&c)) {
            let count = text.chars().count() as f64;
            units.extend(text.chars().enumerate().map(|(i, c)| Unit {
                word,
                text: c.to_string(),
                part: (i as f64 / count, (i + 1) as f64 / count),
            }));
        } else if !text.is_empty() {
            units.push(Unit {
                word,
                text,
                part: (0.0, 1.0),
            });
        }
    }
    units
}

/// The longest run of units `written` and `said` share, in order, as
/// positions in each; `None` when there are too many to compare
/// ([`MOST_COMPARED`]).
fn in_common(written: &[Unit], said: &[Unit]) -> Option<Vec<(usize, usize)>> {
    let (rows, columns) = (written.len() + 1, said.len() + 1);
    if rows.saturating_mul(columns) > MOST_COMPARED || rows.min(columns) > u16::MAX as usize {
        return None;
    }
    // The longest run shared by what follows each pair of positions.
    let mut longest = vec![0u16; rows * columns];
    let at = |w: usize, s: usize| w * columns + s;
    for w in (0..written.len()).rev() {
        for s in (0..said.len()).rev() {
            longest[at(w, s)] = if written[w].text == said[s].text {
                longest[at(w + 1, s + 1)] + 1
            } else {
                longest[at(w + 1, s)].max(longest[at(w, s + 1)])
            };
        }
    }
    let mut pairs = Vec::with_capacity(longest[0] as usize);
    let (mut w, mut s) = (0, 0);
    while w < written.len() && s < said.len() {
        if written[w].text == said[s].text {
            pairs.push((w, s));
            (w, s) = (w + 1, s + 1);
        } else if longest[at(w + 1, s)] >= longest[at(w, s + 1)] {
            w += 1;
        } else {
            s += 1;
        }
    }
    Some(pairs)
}
