use std::sync::atomic::Ordering;

use crate::rewrite::{self, PolishOptions};

use super::{read_dictionary, SharedDictionary, LAST_FINAL_REPAIRED};

pub(in crate::mic) fn polish_text(
    dictionary: &SharedDictionary,
    options: &PolishOptions,
    raw: &str,
    final_text: bool,
) -> String {
    let dictionary = read_dictionary(dictionary);
    if final_text {
        rewrite::polish(raw, &dictionary, options)
    } else {
        rewrite::polish_preview(raw, &dictionary, options)
    }
}

pub(in crate::mic) fn finish_text(
    dictionary: &SharedDictionary,
    options: &PolishOptions,
    raw: &str,
) -> String {
    let dictionary = read_dictionary(dictionary);
    let mut without = options.clone();
    without.speech_repair = false;
    let base = rewrite::polish(raw, &dictionary, &without);
    let (text, repaired) = if options.speech_repair {
        match crate::repair::retract(&base) {
            Some(repaired) if repaired != base => (repaired, true),
            _ => (base, false),
        }
    } else {
        (base, false)
    };
    LAST_FINAL_REPAIRED.store(repaired, Ordering::Relaxed);
    rewrite::finish_sentence(&text, options.final_punctuation)
}
