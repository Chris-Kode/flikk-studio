//! A byte-level BPE tokenizer in GPT-2's scheme: RoBERTa's, for the text
//! of a sound search (`sound_search::clap`). Its pre-tokenizer reduces to
//! a few rules instead of a regex.

use anyhow::{Context, Result};
use std::collections::HashMap;
use std::path::Path;
use unicode_normalization::UnicodeNormalization;

pub struct Bpe {
    ids: HashMap<String, i64>,
    /// Merge rank of each pair, keyed `"left right"` (pieces never hold a
    /// plain space; byte-level text writes it as `Ġ`).
    ranks: HashMap<String, u32>,
    /// The character each byte is written as.
    bytes: [char; 256],
}

impl Bpe {
    /// From the tokenizer's `vocab.json` and `merges.txt`.
    pub fn load(vocab: &Path, merges: &Path) -> Result<Self> {
        let ids: HashMap<String, i64> = serde_json::from_slice(
            &std::fs::read(vocab).with_context(|| format!("could not read {}", vocab.display()))?,
        )
        .with_context(|| format!("{} is not a vocabulary", vocab.display()))?;
        let merges = std::fs::read_to_string(merges)
            .with_context(|| format!("could not read {}", merges.display()))?;
        let ranks = merges
            .lines()
            .filter(|l| !l.starts_with("#version") && !l.is_empty())
            .enumerate()
            .map(|(rank, l)| (l.to_string(), rank as u32))
            .collect();
        Ok(Self {
            ids,
            ranks,
            bytes: byte_chars(),
        })
    }

    /// Token ids of `text` as RoBERTa's tokenizer splits it, without the
    /// `<s>` and `</s>` around it.
    pub fn encode_text(&self, text: &str) -> Vec<i64> {
        let text: String = text.nfc().collect();
        spaced_pieces(&text)
            .into_iter()
            .flat_map(|piece| self.merge(piece))
            .collect()
    }

    fn merge(&self, piece: &str) -> Vec<i64> {
        let mut parts: Vec<String> = piece
            .bytes()
            .map(|b| self.bytes[b as usize].to_string())
            .collect();
        // Always the lowest-ranked pair next, everywhere it occurs.
        while let Some((_, i)) = (0..parts.len().saturating_sub(1))
            .filter_map(|i| {
                let pair = format!("{} {}", parts[i], parts[i + 1]);
                self.ranks.get(&pair).map(|&rank| (rank, i))
            })
            .min()
        {
            let (a, b) = (parts[i].clone(), parts[i + 1].clone());
            let mut merged = Vec::with_capacity(parts.len());
            let mut k = 0;
            while k < parts.len() {
                if k + 1 < parts.len() && parts[k] == a && parts[k + 1] == b {
                    merged.push(format!("{a}{b}"));
                    k += 2;
                } else {
                    merged.push(std::mem::take(&mut parts[k]));
                    k += 1;
                }
            }
            parts = merged;
        }
        parts
            .iter()
            .filter_map(|p| self.ids.get(p).copied())
            .collect()
    }
}

/// GPT-2's pre-tokenizer, `'s|'t|'re|'ve|'m|'ll|'d| ?\p{L}+| ?\p{N}+| ?[^\s\p{L}\p{N}]+|\s+(?!\S)|\s+`.
fn spaced_pieces(text: &str) -> Vec<&str> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let class = |i: usize| -> u8 {
        match chars.get(i).map(|c| c.1) {
            None => 0,
            Some(c) if c.is_whitespace() => 1,
            Some(c) if c.is_alphabetic() => 2,
            Some(c) if c.is_numeric() => 3,
            Some(_) => 4,
        }
    };
    let run = |mut j: usize, k: u8| {
        while class(j) == k {
            j += 1;
        }
        j
    };
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i].1;
        let ahead: String = chars[i + 1..].iter().take(2).map(|c| c.1).collect();
        let next = if c == '\'' && ["re", "ve", "ll"].iter().any(|s| ahead.starts_with(s)) {
            i + 3
        } else if c == '\'' && ahead.starts_with(['s', 't', 'm', 'd']) {
            i + 2
        } else if c == ' ' && class(i + 1) >= 2 {
            run(i + 1, class(i + 1))
        } else if class(i) >= 2 {
            run(i, class(i))
        } else {
            // Whitespace, leaving the last space for the word after it.
            let end = run(i, 1);
            if end < chars.len() && end - i > 1 {
                end - 1
            } else {
                end
            }
        };
        let end = chars.get(next).map_or(text.len(), |c| c.0);
        out.push(&text[chars[i].0..end]);
        i = next;
    }
    out
}

/// GPT-2's printable stand-ins for the 256 byte values.
fn byte_chars() -> [char; 256] {
    let mut table = ['\0'; 256];
    let mut extra = 0;
    for b in 0..256u32 {
        let printable =
            (0x21..=0x7e).contains(&b) || (0xa1..=0xac).contains(&b) || (0xae..=0xff).contains(&b);
        let code = if printable {
            b
        } else {
            extra += 1;
            255 + extra
        };
        table[b as usize] = char::from_u32(code).expect("valid code point");
    }
    table
}
