use std::borrow::Cow;

use super::index::CompiledCorrections;
use super::{before, is_ascii_alnum, is_word_char, Dictionary};

impl Dictionary {
    pub fn correct(&self, text: &str) -> String {
        self.correct_counted(text).0
    }

    pub fn correct_counted(&self, text: &str) -> (String, usize) {
        if !self.enabled || text.is_empty() {
            return (text.to_string(), 0);
        }

        let compiled = self.compiled_index();
        let (flexed, flex_count) = self.apply_flexible(&compiled, text);
        if compiled.pairs.is_empty() {
            return (flexed.into_owned(), flex_count);
        }
        let text = flexed.as_ref();

        thread_local! {
            static SOURCE: std::cell::RefCell<Vec<char>> = const { std::cell::RefCell::new(Vec::new()) };
            static MATCHES: std::cell::RefCell<Vec<usize>> = const { std::cell::RefCell::new(Vec::new()) };
            static HIT_NODES: std::cell::RefCell<Vec<usize>> = const { std::cell::RefCell::new(Vec::new()) };
        }
        SOURCE.with(|source_slot| {
            MATCHES.with(|match_slot| {
                HIT_NODES.with(|node_slot| {
                    let mut source = source_slot.borrow_mut();
                    let mut matches = match_slot.borrow_mut();
                    let mut hit_nodes = node_slot.borrow_mut();
                    source.clear();
                    source.extend(text.chars());
                    let mut out = String::with_capacity(text.len());
                    let mut replacements = 0usize;
                    let mut index = 0usize;

                    while index < source.len() {
                        let mut matched = false;
                        compiled
                            .trie
                            .matches_at_into(&source, index, &mut matches, &mut hit_nodes);
                        for &pair_index in matches.iter() {
                            let pair = &compiled.pairs[pair_index];
                            let pattern = &pair.pattern;
                            if pair.ascii
                                && (is_word_char(before(&source, index))
                                    || is_word_char(source.get(index + pattern.len()).copied()))
                            {
                                continue;
                            }
                            out.push_str(&pair.term);
                            index += pattern.len();
                            replacements += 1;
                            matched = true;
                            break;
                        }
                        if !matched {
                            out.push(source[index]);
                            index += 1;
                        }
                    }

                    (out, replacements + flex_count)
                })
            })
        })
    }

    /// Variants stored with surrounding spaces, such as ` 杠 `, also match
    /// when the spaces are missing, but only between ASCII letters or digits.
    /// With no flexible rule the text is borrowed back instead of copied.
    fn apply_flexible<'a>(
        &self,
        compiled: &CompiledCorrections,
        text: &'a str,
    ) -> (Cow<'a, str>, usize) {
        let rules = &compiled.flex;
        if rules.is_empty() {
            return (Cow::Borrowed(text), 0);
        }
        let chars: Vec<char> = text.chars().collect();
        let mut out = String::with_capacity(text.len());
        let mut index = 0usize;
        let mut replacements = 0usize;
        while index < chars.len() {
            let prev = if index == 0 {
                None
            } else {
                Some(chars[index - 1])
            };
            if is_ascii_alnum(prev) {
                let mut cursor = index;
                while cursor < chars.len() && chars[cursor].is_whitespace() {
                    cursor += 1;
                }
                let mut matched = false;
                if let Some(candidates) = chars
                    .get(cursor)
                    .and_then(|ch| compiled.flex_starts.get(ch))
                {
                    for &rule_index in candidates {
                        let (core, term) = &rules[rule_index];
                        if cursor + core.len() > chars.len() {
                            continue;
                        }
                        if chars[cursor..cursor + core.len()] != core[..] {
                            continue;
                        }
                        let mut after = cursor + core.len();
                        while after < chars.len() && chars[after].is_whitespace() {
                            after += 1;
                        }
                        if after < chars.len() && is_ascii_alnum(Some(chars[after])) {
                            out.push_str(term);
                            index = after;
                            replacements += 1;
                            matched = true;
                            break;
                        }
                    }
                }
                if matched {
                    continue;
                }
            }
            out.push(chars[index]);
            index += 1;
        }
        (Cow::Owned(out), replacements)
    }
}
