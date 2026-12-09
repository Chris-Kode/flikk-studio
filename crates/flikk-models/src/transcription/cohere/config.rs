//! Cohere Transcribe 2's files, one per size, and how they are run.

use crate::{ModelFile, SPEECH_RATE};

/// `$FLIKK_TRANSCRIPTION_MODEL` stands in for whichever size is picked: a
/// path, or a GGUF file name in `paths::models()`.
const ENV: Option<&str> = Some("FLIKK_TRANSCRIPTION_MODEL");

/// Nano, its weights stored as 8-bit blocks. Smaller blocks write the same
/// words but move a word's times now and then, and cuts go by them.
pub const NANO: ModelFile = ModelFile {
    name: "cohere-transcribe-2.0-nano-Q8_0.gguf",
    url: "https://huggingface.co/handy-computer/cohere-transcribe-2.0-nano-gguf/resolve/e964315c3683c5c767418452ccce0819f455ac11/cohere-transcribe-2.0-nano-Q8_0.gguf",
    env: ENV,
    what: "Cohere Transcribe 2 Nano model",
    size: 527_797_280,
    sha256: "2afb16bce03e75f2c25aefc3dbc0eaba8734a98a6ddb3bba50147d6b6fcbcd89",
};

/// The full model, its weights stored as 8-bit blocks.
pub const FULL: ModelFile = ModelFile {
    name: "cohere-transcribe-2.0-Q8_0.gguf",
    url: "https://huggingface.co/handy-computer/cohere-transcribe-2.0-gguf/resolve/c5ee570b152bafdede71a08da15a10526d889209/cohere-transcribe-2.0-Q8_0.gguf",
    env: ENV,
    what: "Cohere Transcribe 2 model",
    size: 2_352_361_856,
    sha256: "5541edf296d1c2eac72aa299d653ad750dc1161c8986e1a3df560c3f1507d9ca",
};

/// The languages it knows, as ISO 639-1 codes.
pub const LANGUAGES: [&str; 14] = [
    "en", "fr", "de", "it", "es", "pt", "el", "nl", "pl", "zh", "ja", "ko", "vi", "ar",
];

/// Threads at most; more stop paying off, and leave none to the rest of
/// analysis.
pub const MAX_THREADS: usize = 8;

/// The longest piece of audio it hears at once, 35 s, as it was trained
/// to: past that it stops early or repeats itself.
pub const PIECE: usize = 35 * SPEECH_RATE as usize;
/// Longer speech is cut at its quietest tenth of a second in the last 5 s
/// of a piece, as Cohere's own code cuts it.
pub const CUT_WITHIN: usize = 5 * SPEECH_RATE as usize;
pub const QUIET: usize = SPEECH_RATE as usize / 10;
/// Its times come in steps of 10 ms; no word is shorter.
pub const STEP_MS: i64 = 10;
