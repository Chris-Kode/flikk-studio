//! Cohere Transcribe 2 (Apache-2.0, Cohere) as GGUF, run by
//! transcribe.cpp, in two sizes, both with 8-bit weights: Nano (450M
//! parameters) by default, and the full model (2B) for fewer mistakes,
//! most of all where languages mix or the sound is hard, at four and a
//! half times the size.
//!
//! It writes what is said as it is said, fillers and repeats included,
//! and times each word to 10 ms from the same pass that hears it, so
//! nothing aligns its words afterwards. It knows 14 languages
//! ([`config::LANGUAGES`]) and tells which is spoken on its own, without
//! saying which. Given music or silence it writes next to nothing, but it
//! still hears only the speech voice activity found: that is where the
//! time goes.

pub mod config;
#[cfg(feature = "speech")]
mod runner;

use crate::Model;
#[cfg(feature = "speech")]
pub use runner::Cohere;

pub const NANO: Model = Model {
    id: "cohere-transcribe-2.0-nano-q8",
    name: "Cohere Transcribe 2 Nano",
    files: &[config::NANO],
};

pub const FULL: Model = Model {
    id: "cohere-transcribe-2.0-q8",
    name: "Cohere Transcribe 2",
    files: &[config::FULL],
};

/// Every size, smallest first.
pub const SIZES: [&Model; 2] = [&NANO, &FULL];
