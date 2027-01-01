//! Deterministic post-process after recognition: letters, numbers, dictionary, punctuation.

use std::cell::RefCell;
use std::sync::Arc;

use crate::dictionary::Dictionary;
use crate::letters;
use crate::literal;
use crate::numbers;
use crate::repair;

mod options;
pub use options::PolishOptions;

pub fn polish(text: &str, dictionary: &Dictionary, options: &PolishOptions) -> String {
    polish_stage(text, dictionary, options, true, options.speech_repair)
}

/// Same pipeline as [`polish`], without the speech-repair pass (used to get
/// the base text before repairing, so callers do not clone the options).
pub fn polish_base(text: &str, dictionary: &Dictionary, options: &PolishOptions) -> String {
    polish_stage(text, dictionary, options, true, false)
}

/// Same pipeline as [`polish`], but a trailing spelled-letter run stays open
/// so a live draft can still grow (`M A` → `M A S`).
pub fn polish_preview(text: &str, dictionary: &Dictionary, options: &PolishOptions) -> String {
    polish_stage(text, dictionary, options, false, false)
}

thread_local! {
    static LETTER_EXTRA: RefCell<Option<LetterExtraCache>> = const { RefCell::new(None) };
    static PREVIEW_CACHE: RefCell<Option<PreviewCache>> = const { RefCell::new(None) };
}

struct PreviewCache {
    raw: String,
    stamp: (usize, bool),
    options: PolishOptions,
    polished: String,
}

/// The combined letter word list (`letter_words` + dictionary letter terms)
/// and the two inputs it was built from.
struct LetterExtraCache {
    terms: Arc<Vec<String>>,
    words: Vec<String>,
    extra: Arc<Vec<String>>,
}

fn cached_letter_extra(dictionary: &Dictionary, letter_words: &[String]) -> Arc<Vec<String>> {
    let terms = dictionary.letter_terms_shared();
    LETTER_EXTRA.with(|slot| {
        let mut slot = slot.borrow_mut();
        if let Some(cache) = slot.as_ref() {
            if Arc::ptr_eq(&cache.terms, &terms) && cache.words == letter_words {
                return Arc::clone(&cache.extra);
            }
        }
        let mut extra = letter_words.to_vec();
        extra.extend(terms.iter().cloned());
        let extra = Arc::new(extra);
        *slot = Some(LetterExtraCache {
            terms,
            words: letter_words.to_vec(),
            extra: Arc::clone(&extra),
        });
        extra
    })
}

fn polish_stage(
    text: &str,
    dictionary: &Dictionary,
    options: &PolishOptions,
    final_text: bool,
    speech_repair: bool,
) -> String {
    if text.is_empty() {
        return String::new();
    }
    let raw = text;
    if !final_text {
        let stamp = dictionary.polish_stamp();
        let cached = PREVIEW_CACHE.with(|slot| {
            slot.borrow().as_ref().and_then(|cache| {
                if cache.raw == raw && cache.stamp == stamp && cache.options == *options {
                    Some(cache.polished.clone())
                } else {
                    None
                }
            })
        });
        if let Some(polished) = cached {
            return polished;
        }
    }
    let extra = cached_letter_extra(dictionary, &options.letter_words);
    let mut text = if final_text {
        letters::join(raw, &options.join_letters, extra.as_slice())
    } else {
        letters::join_preview(raw, &options.join_letters, extra.as_slice())
    };
    if options.join_spaced_uppercase {
        text = if final_text {
            letters::join_spaced_uppercase(&text)
        } else {
            letters::join_spaced_uppercase_preview(&text)
        };
    }
    match options.number_style.as_str() {
        "off" => {}
        "arabic" => text = numbers::to_arabic(&text, false),
        _ => text = numbers::to_arabic(&text, true),
    }
    text = dictionary.correct(&text);
    text = literal::apply(&text, &options.literals);
    let mut text = tidy(&text);
    if final_text && options.remove_fillers {
        text = remove_isolated_fillers(&text);
    }
    if final_text && speech_repair {
        if let Some(repaired) = repair::retract(&text) {
            text = repaired;
        }
    }
    if !final_text {
        PREVIEW_CACHE.with(|slot| {
            *slot.borrow_mut() = Some(PreviewCache {
                raw: raw.to_string(),
                stamp: dictionary.polish_stamp(),
                options: options.clone(),
                polished: text.clone(),
            });
        });
    }
    text
}

mod tidy;
pub use tidy::{finish_sentence, remove_isolated_fillers, speech_repair_changed, tidy};

#[cfg(test)]
mod tests;
