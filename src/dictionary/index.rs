use std::collections::HashMap;
use std::sync::Arc;

use super::{is_separator_term, Entry};

/// Pre-expanded correction pairs, rebuilt only when the dictionary content
/// changes, so the recognition path stops re-collecting, cloning and sorting
/// all variants on every preview and final polish.
#[derive(Debug)]
pub(in crate::dictionary) struct CompiledCorrections {
    pub(in crate::dictionary) data_version: u64,
    /// Sorted longest pattern first, so the longest variant wins.
    pub(in crate::dictionary) pairs: Vec<CompiledPair>,
    pub(in crate::dictionary) trie: CorrectTrie,
    pub(in crate::dictionary) terms: Arc<Vec<String>>,
    pub(in crate::dictionary) flex: Vec<(Box<[char]>, String)>,
    pub(in crate::dictionary) flex_starts: HashMap<char, Vec<usize>>,
}

#[derive(Debug)]
pub(in crate::dictionary) struct CompiledPair {
    /// Variant pre-expanded into chars, avoiding a per-call collect.
    pub(in crate::dictionary) pattern: Box<[char]>,
    pub(in crate::dictionary) term: String,
    /// ASCII variants need the word-boundary check around the match.
    pub(in crate::dictionary) ascii: bool,
}

#[derive(Debug, Default)]
pub(in crate::dictionary) struct CorrectTrie {
    nodes: Vec<TrieNode>,
}

#[derive(Debug, Default)]
struct TrieNode {
    /// Most nodes have one or two children, so a small inline vector beats a
    /// per-node HashMap in both build time and memory.
    next: Vec<(char, usize)>,
    hits: Vec<usize>,
}

impl CorrectTrie {
    fn build(pairs: &[CompiledPair]) -> Self {
        let mut trie = Self {
            nodes: vec![TrieNode::default()],
        };
        for (index, pair) in pairs.iter().enumerate() {
            trie.insert(&pair.pattern, index);
        }
        trie
    }

    fn insert(&mut self, pattern: &[char], pair_index: usize) {
        let mut node = 0usize;
        for &ch in pattern {
            let key = fold_key(ch);
            let next = match self.nodes[node]
                .next
                .iter()
                .find(|(stored, _)| *stored == key)
                .map(|(_, child)| *child)
            {
                Some(child) => child,
                None => {
                    let child = self.nodes.len();
                    self.nodes.push(TrieNode::default());
                    self.nodes[node].next.push((key, child));
                    child
                }
            };
            node = next;
        }
        if !self.nodes[node].hits.contains(&pair_index) {
            self.nodes[node].hits.push(pair_index);
        }
    }

    /// Pair indices whose pattern matches `source[start..]`, longest first.
    pub(in crate::dictionary) fn matches_at_into(
        &self,
        source: &[char],
        start: usize,
        out: &mut Vec<usize>,
        hit_nodes: &mut Vec<usize>,
    ) {
        out.clear();
        hit_nodes.clear();
        let mut node = 0usize;
        for &ch in &source[start..] {
            let key = fold_key(ch);
            let Some(next) = self.nodes[node]
                .next
                .iter()
                .find(|(stored, _)| *stored == key)
                .map(|(_, child)| *child)
            else {
                break;
            };
            node = next;
            if !self.nodes[node].hits.is_empty() {
                hit_nodes.push(node);
            }
        }
        for &node in hit_nodes.iter().rev() {
            out.extend_from_slice(&self.nodes[node].hits);
        }
    }
}

pub(in crate::dictionary) fn fold_key(ch: char) -> char {
    if ch.is_ascii() {
        ch.to_ascii_lowercase()
    } else {
        ch
    }
}

impl CompiledCorrections {
    pub(in crate::dictionary) fn build(data_version: u64, entries: &[Entry]) -> Self {
        let mut pairs: Vec<CompiledPair> = Vec::new();
        for entry in entries {
            for variant in &entry.variants {
                if variant.is_empty() || variant == &entry.term {
                    continue;
                }
                pairs.push(CompiledPair {
                    pattern: variant.chars().collect(),
                    term: entry.term.clone(),
                    ascii: variant.is_ascii(),
                });
            }
        }
        pairs.sort_by_key(|pair| std::cmp::Reverse(pair.pattern.len()));
        let trie = CorrectTrie::build(&pairs);
        let terms = Arc::new(
            entries
                .iter()
                .map(|entry| entry.term.clone())
                .filter(|term| term.chars().count() > 1)
                .collect(),
        );
        let mut flex: Vec<(Box<[char]>, String)> = Vec::new();
        for entry in entries {
            if !is_separator_term(&entry.term) {
                continue;
            }
            for variant in &entry.variants {
                let core = variant.trim();
                if variant == core || core.is_empty() || core.chars().any(char::is_whitespace) {
                    continue;
                }
                flex.push((core.chars().collect(), entry.term.clone()));
            }
        }
        flex.sort_by_key(|rule| std::cmp::Reverse(rule.0.len()));
        let mut flex_starts: HashMap<char, Vec<usize>> = HashMap::new();
        for (index, (core, _)) in flex.iter().enumerate() {
            if let Some(&first) = core.first() {
                flex_starts.entry(first).or_default().push(index);
            }
        }
        Self {
            data_version,
            pairs,
            trie,
            terms,
            flex,
            flex_starts,
        }
    }

    /// Identity of this compiled snapshot, used by polish caches.
    pub(in crate::dictionary) fn stamp(this: &Arc<Self>) -> usize {
        Arc::as_ptr(this) as usize
    }
}
