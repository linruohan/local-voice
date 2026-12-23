use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub term: String,
    #[serde(default)]
    pub variants: Vec<String>,
    #[serde(default)]
    pub hits: u64,
}

/// Pre-expanded correction pairs, rebuilt only when the dictionary content
/// changes, so the recognition path stops re-collecting, cloning and sorting
/// all variants on every partial (every ~450 ms while speaking).
#[derive(Debug)]
struct CompiledCorrections {
    data_version: u64,
    /// Sorted longest pattern first, so the longest variant wins.
    pairs: Vec<CompiledPair>,
}

#[derive(Debug)]
struct CompiledPair {
    /// Variant pre-expanded into chars, avoiding a per-call collect.
    pattern: Box<[char]>,
    term: String,
    /// ASCII variants need the word-boundary check around the match.
    ascii: bool,
}

impl CompiledCorrections {
    fn build(data_version: u64, entries: &[Entry]) -> Self {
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
        Self {
            data_version,
            pairs,
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Dictionary {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub entries: Vec<Entry>,
    #[serde(default = "default_true")]
    pub auto_learn: bool,
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Bumped on every content mutation so the compiled index can detect
    /// staleness without walking all entries.
    #[serde(skip, default)]
    data_version: u64,
    /// Lazily built correction index shared across recognition calls.
    #[serde(skip, default)]
    compiled: RwLock<Option<Arc<CompiledCorrections>>>,
}

impl Clone for Dictionary {
    fn clone(&self) -> Self {
        Self {
            version: self.version,
            entries: self.entries.clone(),
            auto_learn: self.auto_learn,
            enabled: self.enabled,
            data_version: self.data_version,
            // Each copy compiles against its own content; sharing the index
            // across copies would go stale independently.
            compiled: RwLock::new(None),
        }
    }
}

fn default_version() -> u32 {
    1
}

/// Variants are often typed several at a time ("杰森，jason"); these are the
/// separators accepted between them.
const VARIANT_SEPARATORS: [char; 6] = ['，', ',', '、', '；', ';', '.'];

fn split_variants(input: &str) -> Vec<String> {
    input
        .split(VARIANT_SEPARATORS)
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .map(|part| part.to_string())
        .collect()
}

fn default_true() -> bool {
    true
}

impl Default for Dictionary {
    fn default() -> Self {
        Self {
            version: 1,
            entries: Vec::new(),
            auto_learn: true,
            enabled: true,
            data_version: 0,
            compiled: RwLock::new(None),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub from: String,
    pub to: String,
}

/// What a learn pass did: which changes were newly recorded and which the
/// dictionary already knew.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LearnOutcome {
    pub applied: Vec<Change>,
    pub known: Vec<Change>,
}

impl Dictionary {
    pub fn load(path: &Path) -> Self {
        Self::load_reporting(path).0
    }

    /// Load the dictionary, and if the file exists but cannot be parsed, move
    /// it aside so a later save does not overwrite the original terms.
    pub fn load_reporting(path: &Path) -> (Self, Option<String>) {
        match fs::read_to_string(path) {
            Ok(text) => match serde_json::from_str::<Dictionary>(&text) {
                Ok(mut dictionary) => {
                    dictionary.normalize_variants();
                    (dictionary, None)
                }
                Err(error) => {
                    let backup = backup_corrupt(path);
                    (
                        Self::default(),
                        Some(format!(
                            "词库文件无法解析（{error}），已改名为 {}",
                            backup.display()
                        )),
                    )
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (Self::default(), None),
            Err(error) => (Self::default(), Some(format!("无法读取词库文件：{error}"))),
        }
    }

    /// Call after any direct or indirect content mutation so the compiled
    /// index is rebuilt on the next correction.
    fn mark_dirty(&mut self) {
        self.data_version = self.data_version.wrapping_add(1);
    }

    /// Compiled correction pairs, reused across calls until the content
    /// changes; doubles as the lock-up for the recognition thread.
    fn compiled_index(&self) -> Arc<CompiledCorrections> {
        {
            let read = self
                .compiled
                .read()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(index) = read.as_ref() {
                if index.data_version == self.data_version {
                    return Arc::clone(index);
                }
            }
        }
        let index = Arc::new(CompiledCorrections::build(self.data_version, &self.entries));
        let mut write = self
            .compiled
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *write = Some(Arc::clone(&index));
        index
    }

    /// Older versions stored several variants as one string ("杰森，jason");
    /// split those apart so the variants match real text again.
    pub fn normalize_variants(&mut self) {
        for entry in &mut self.entries {
            let mut variants: Vec<String> = Vec::new();
            for variant in &entry.variants {
                for part in split_variants(variant) {
                    if !variants
                        .iter()
                        .any(|known| known.eq_ignore_ascii_case(&part))
                    {
                        variants.push(part);
                    }
                }
            }
            entry.variants = variants;
        }
        self.mark_dirty();
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let text = serde_json::to_string_pretty(self)?;
        crate::fsutil::write_atomic(path, text)
            .with_context(|| format!("cannot write {}", path.display()))?;
        Ok(())
    }

    pub fn path_in(home: &Path) -> PathBuf {
        home.join("dictionary.json")
    }

    pub fn term(&self, term: &str) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.term == term)
    }

    pub fn add_term(&mut self, term: &str) -> bool {
        let term = term.trim();
        if term.is_empty() || self.term(term).is_some() {
            return false;
        }
        self.entries.push(Entry {
            term: term.to_string(),
            variants: Vec::new(),
            hits: 0,
        });
        self.mark_dirty();
        true
    }

    /// Add one or several variants; several can be given separated by commas.
    pub fn add_variants(&mut self, term: &str, input: &str) -> usize {
        let mut added = 0usize;
        for variant in split_variants(input) {
            if self.add_variant(term, &variant) {
                added += 1;
            }
        }
        added
    }

    pub fn add_variant(&mut self, term: &str, variant: &str) -> bool {
        let term = term.trim();
        let variant = variant.trim();
        if term.is_empty() || variant.is_empty() || term == variant {
            return false;
        }
        if self.term(term).is_none() {
            self.add_term(term);
        }
        let Some(entry) = self.entries.iter_mut().find(|entry| entry.term == term) else {
            return false;
        };
        if entry
            .variants
            .iter()
            .any(|known| known.eq_ignore_ascii_case(variant))
        {
            return false;
        }
        entry.variants.push(variant.to_string());
        self.mark_dirty();
        true
    }

    pub fn remove(&mut self, term: &str) -> bool {
        let before = self.entries.len();
        self.entries.retain(|entry| entry.term != term);
        let removed = self.entries.len() != before;
        if removed {
            self.mark_dirty();
        }
        removed
    }

    pub fn clear(&mut self) {
        let was_empty = self.entries.is_empty();
        self.entries.clear();
        if !was_empty {
            self.mark_dirty();
        }
    }

    pub fn variant_count(&self) -> usize {
        self.entries.iter().map(|entry| entry.variants.len()).sum()
    }

    pub fn correct(&self, text: &str) -> String {
        self.correct_counted(text).0
    }

    pub fn correct_counted(&self, text: &str) -> (String, usize) {
        if !self.enabled || text.is_empty() {
            return (text.to_string(), 0);
        }

        let compiled = self.compiled_index();
        if compiled.pairs.is_empty() {
            return (text.to_string(), 0);
        }

        thread_local! {
            static SOURCE: std::cell::RefCell<Vec<char>> = const { std::cell::RefCell::new(Vec::new()) };
        }
        SOURCE.with(|slot| {
            let mut source = slot.borrow_mut();
            source.clear();
            source.extend(text.chars());
            let mut out = String::with_capacity(text.len());
            let mut replacements = 0usize;
            let mut index = 0usize;

            while index < source.len() {
                let mut matched = false;
                for pair in &compiled.pairs {
                    let pattern = &pair.pattern;
                    if index + pattern.len() > source.len() {
                        continue;
                    }
                    let matches = source[index..index + pattern.len()]
                        .iter()
                        .zip(pattern.iter())
                        .all(|(left, right)| left.eq_ignore_ascii_case(right));
                    if !matches {
                        continue;
                    }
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

            (out, replacements)
        })
    }

    pub fn learn(&mut self, heard: &str, corrected: &str) -> Vec<Change> {
        self.learn_outcome(heard, corrected).applied
    }

    pub fn learn_outcome(&mut self, heard: &str, corrected: &str) -> LearnOutcome {
        let heard = heard.trim();
        let corrected = corrected.trim();
        if heard.is_empty() || corrected.is_empty() || heard == corrected {
            return LearnOutcome::default();
        }

        // The LCS table is O(n*m); with the 4000-character UI history an
        // unrestricted diff would allocate tens of MB per edit, so cap the
        // compared text. Unaligned tails simply produce fewer learnable
        // changes after the is_learnable filter.
        let heard = tail_chars(heard, LEARN_MAX_CHARS);
        let corrected = tail_chars(corrected, LEARN_MAX_CHARS);

        let changes = diff_changes(&heard, &corrected);
        let mut outcome = LearnOutcome::default();
        for change in changes {
            if !is_learnable(&change) {
                continue;
            }
            let known = self
                .term(&change.to)
                .map(|entry| {
                    entry
                        .variants
                        .iter()
                        .any(|candidate| candidate.eq_ignore_ascii_case(&change.from))
                })
                .unwrap_or(false);
            if known {
                outcome.known.push(change);
            } else if self.add_variant(&change.to, &change.from) {
                if let Some(entry) = self
                    .entries
                    .iter_mut()
                    .find(|entry| entry.term == change.to)
                {
                    entry.hits += 1;
                }
                outcome.applied.push(change);
            }
        }
        outcome
    }
}

fn backup_corrupt(path: &Path) -> PathBuf {
    let mut backup = path.as_os_str().to_os_string();
    backup.push(".bad");
    let backup = PathBuf::from(backup);
    if backup.exists() {
        let _ = fs::remove_file(&backup);
    }
    let _ = fs::rename(path, &backup);
    backup
}

/// Maximum characters fed into the learning diff per side.
const LEARN_MAX_CHARS: usize = 1_200;

fn tail_chars(value: &str, max: usize) -> String {
    let count = value.chars().count();
    if count <= max {
        return value.to_string();
    }
    value.chars().skip(count - max).collect()
}

fn before(source: &[char], index: usize) -> Option<char> {
    if index == 0 {
        None
    } else {
        source.get(index - 1).copied()
    }
}

/// Only ASCII word characters count as word boundaries: CJK must not block a
/// replacement, because SenseVoice output glues English words directly to
/// Chinese text ("这是一个jason文件").
fn is_word_char(value: Option<char>) -> bool {
    value
        .map(|ch| ch.is_ascii_alphanumeric() || ch == '_')
        .unwrap_or(false)
}

fn is_learnable(change: &Change) -> bool {
    let from: Vec<char> = change.from.chars().collect();
    let to: Vec<char> = change.to.chars().collect();
    if from.is_empty() || to.is_empty() {
        return false;
    }
    if from.len() > 12 || to.len() > 16 {
        return false;
    }
    if change.from == change.to {
        return false;
    }
    if change.to.contains(&change.from) || change.from.contains(&change.to) {
        return false;
    }
    let informative = |value: &[char]| value.iter().any(|ch| ch.is_alphanumeric() || is_cjk(*ch));
    informative(&from) && informative(&to)
}

fn is_cjk(value: char) -> bool {
    matches!(value as u32,
        0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xAC00..=0xD7AF
    )
}

fn diff_changes(heard: &str, corrected: &str) -> Vec<Change> {
    let left: Vec<char> = heard.chars().collect();
    let right: Vec<char> = corrected.chars().collect();
    let rows = left.len() + 1;
    let cols = right.len() + 1;

    let mut table = vec![0u32; rows * cols];
    for i in (0..left.len()).rev() {
        for j in (0..right.len()).rev() {
            table[i * cols + j] = if left[i] == right[j] {
                table[(i + 1) * cols + j + 1] + 1
            } else {
                table[(i + 1) * cols + j].max(table[i * cols + j + 1])
            };
        }
    }

    #[derive(PartialEq)]
    enum Op {
        Same,
        Delete,
        Insert,
    }

    let mut ops: Vec<(Op, char)> = Vec::new();
    let (mut i, mut j) = (0usize, 0usize);
    while i < left.len() && j < right.len() {
        if left[i] == right[j] {
            ops.push((Op::Same, left[i]));
            i += 1;
            j += 1;
        } else if table[(i + 1) * cols + j] >= table[i * cols + j + 1] {
            ops.push((Op::Delete, left[i]));
            i += 1;
        } else {
            ops.push((Op::Insert, right[j]));
            j += 1;
        }
    }
    while i < left.len() {
        ops.push((Op::Delete, left[i]));
        i += 1;
    }
    while j < right.len() {
        ops.push((Op::Insert, right[j]));
        j += 1;
    }

    let mut changes = Vec::new();
    let mut cursor = 0usize;
    while cursor < ops.len() {
        if ops[cursor].0 == Op::Same {
            cursor += 1;
            continue;
        }
        let mut deleted = String::new();
        let mut inserted = String::new();
        while cursor < ops.len() && ops[cursor].0 != Op::Same {
            match ops[cursor].0 {
                Op::Delete => deleted.push(ops[cursor].1),
                Op::Insert => inserted.push(ops[cursor].1),
                Op::Same => {}
            }
            cursor += 1;
        }
        if !deleted.is_empty() && !inserted.is_empty() {
            let from = deleted.trim();
            let to = inserted.trim();
            if !from.is_empty() && !to.is_empty() {
                changes.push(Change {
                    from: from.to_string(),
                    to: to.to_string(),
                });
            }
        }
    }

    changes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn learns_a_homophone_replacement() {
        let mut dictionary = Dictionary::default();
        let changes = dictionary.learn("把这个杰森存一下", "把这个 JSON 存一下");
        assert_eq!(
            changes,
            vec![Change {
                from: "杰森".to_string(),
                to: "JSON".to_string()
            }]
        );
        assert_eq!(dictionary.correct("再把这个杰森拿来"), "再把这个JSON拿来");
    }

    #[test]
    fn applies_longest_variant_and_respects_word_boundaries() {
        let mut dictionary = Dictionary::default();
        dictionary.add_variant("Kubernetes", "库伯内提斯");
        dictionary.add_variant("JSON", "杰森");
        dictionary.add_variant("JSON", "json");
        assert_eq!(dictionary.correct("库伯内提斯和杰森"), "Kubernetes和JSON");
        assert_eq!(dictionary.correct("jsonx 不动"), "jsonx 不动");
        assert_eq!(dictionary.correct("用 json 吧"), "用 JSON 吧");
    }

    #[test]
    fn compiled_index_refreshes_after_mutations() {
        // The correction index is cached; mutations must invalidate it.
        let mut dictionary = Dictionary::default();
        assert_eq!(dictionary.correct("jason"), "jason");
        dictionary.add_variant("JSON", "jason");
        assert_eq!(dictionary.correct("jason"), "JSON");
        // A clone starts from the same content but must rebuild its own index.
        let cloned = dictionary.clone();
        assert_eq!(cloned.correct("这是jason"), "这是JSON");
        dictionary.remove("JSON");
        assert_eq!(dictionary.correct("jason"), "jason");
        // The clone keeps its own content; removing above must not affect it.
        assert_eq!(cloned.correct("jason"), "JSON");
        dictionary.add_variant("JSON", "jason");
        dictionary.clear();
        assert_eq!(dictionary.correct("jason"), "jason");
    }

    #[test]
    fn corrects_english_glued_to_cjk() {
        // SenseVoice often emits English words without surrounding spaces.
        let mut dictionary = Dictionary::default();
        dictionary.add_variant("JSON", "jason");
        dictionary.add_variant("Rust", "拉斯特");
        assert_eq!(dictionary.correct("这是一个jason文件"), "这是一个JSON文件");
        assert_eq!(dictionary.correct("用jason吧"), "用JSON吧");
        assert_eq!(dictionary.correct("这是jasonx文件"), "这是jasonx文件");
    }

    #[test]
    fn ignores_noise_and_duplicates() {
        let mut dictionary = Dictionary::default();
        assert!(dictionary.learn("一样的话", "一样的话").is_empty());
        assert!(!dictionary.add_variant("A", "A"));
        assert!(dictionary.add_variant("OpenAI", "欧朋"));
        assert!(!dictionary.add_variant("OpenAI", "欧朋"));
        assert_eq!(dictionary.variant_count(), 1);
    }

    #[test]
    fn add_variants_splits_comma_separated_input() {
        let mut dictionary = Dictionary::default();
        assert_eq!(dictionary.add_variants("JSON", "杰森，jason、JASON"), 2);
        let entry = dictionary.term("JSON").expect("term");
        assert_eq!(
            entry.variants,
            vec!["杰森".to_string(), "jason".to_string()]
        );
    }

    #[test]
    fn loading_normalizes_legacy_variant_strings() {
        let mut dictionary = Dictionary::default();
        dictionary.entries.push(Entry {
            term: "json".to_string(),
            variants: vec!["杰森.jason".to_string(), "jason,杰森".to_string()],
            hits: 0,
        });
        dictionary.normalize_variants();
        let entry = dictionary.term("json").expect("term");
        assert_eq!(
            entry.variants,
            vec!["杰森".to_string(), "jason".to_string()]
        );
    }

    #[test]
    fn learn_reports_known_changes_separately() {
        let mut dictionary = Dictionary::default();
        let heard = "这是一个jason文件";
        let corrected = "这是一个JSON文件";
        let first = dictionary.learn_outcome(heard, corrected);
        assert_eq!(first.applied.len(), 1);
        assert!(first.known.is_empty());

        let second = dictionary.learn_outcome(heard, corrected);
        assert!(second.applied.is_empty());
        assert_eq!(second.known.len(), 1);
        assert_eq!(second.known[0].from, "jason");
        assert_eq!(second.known[0].to, "JSON");
    }

    #[test]
    fn disabled_dictionary_passes_text_through() {
        let mut dictionary = Dictionary::default();
        dictionary.add_variant("Rust", "拉斯特");
        dictionary.enabled = false;
        assert_eq!(dictionary.correct("拉斯特很好"), "拉斯特很好");
    }

    #[test]
    fn corrupt_dictionary_is_moved_aside() {
        let dir =
            std::env::temp_dir().join(format!("local-voice-dictionary-bad-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("dictionary.json");
        fs::write(&path, "{not json").expect("write");
        let (dictionary, problem) = Dictionary::load_reporting(&path);
        assert!(dictionary.entries.is_empty());
        assert!(problem.is_some());
        assert!(!path.exists());
        assert!(dir.join("dictionary.json.bad").exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
