use std::cell::RefCell;

use anyhow::Result;

use crate::abi::{OnlineRecognizer, OnlineStream};

use crate::mic::{read_dictionary, SharedContext, SharedDictionary};

struct HotwordCache {
    stamp: (usize, bool),
    context: Vec<String>,
    extra: Vec<String>,
    letter_hotwords: bool,
    words: Vec<String>,
}

thread_local! {
    static HOTWORD_CACHE: RefCell<Option<HotwordCache>> = const { RefCell::new(None) };
}

pub(in crate::mic) fn session_hotwords(
    dictionary: &SharedDictionary,
    context: &SharedContext,
    extra: &[String],
    letter_hotwords: bool,
) -> Vec<String> {
    let dictionary = read_dictionary(dictionary);
    let stamp = dictionary.polish_stamp();
    let context_words = context
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    HOTWORD_CACHE.with(|slot| {
        if let Some(cache) = slot.borrow().as_ref() {
            if cache.stamp == stamp
                && cache.context == context_words
                && cache.extra == extra
                && cache.letter_hotwords == letter_hotwords
            {
                return cache.words.clone();
            }
        }
        let words = build_session_hotwords(&dictionary, &context_words, extra, letter_hotwords);
        *slot.borrow_mut() = Some(HotwordCache {
            stamp,
            context: context_words,
            extra: extra.to_vec(),
            letter_hotwords,
            words: words.clone(),
        });
        words
    })
}

fn build_session_hotwords(
    dictionary: &crate::dictionary::Dictionary,
    context: &[String],
    extra: &[String],
    letter_hotwords: bool,
) -> Vec<String> {
    let mut words = context.to_vec();
    words.truncate(8);
    let mut offered = extra.to_vec();
    offered.extend(dictionary.hotword_terms_shared().iter().cloned());
    let offered = if letter_hotwords {
        crate::letters::hotwords(&offered)
    } else {
        offered
            .into_iter()
            .filter(|word| word.chars().count() > 1)
            .collect()
    };
    for word in offered {
        if words.len() >= 24 {
            break;
        }
        if !words.iter().any(|existing| existing == &word) {
            words.push(word);
        }
    }
    words
}

pub(in crate::mic) fn open_stream(
    recognizer: &OnlineRecognizer,
    dictionary: &SharedDictionary,
    context: &SharedContext,
    extra: &[String],
    letter_hotwords: bool,
) -> Result<OnlineStream> {
    recognizer.create_stream_with_hotwords(&session_hotwords(
        dictionary,
        context,
        extra,
        letter_hotwords,
    ))
}
