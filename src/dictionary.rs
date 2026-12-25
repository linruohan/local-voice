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
    /// Spellings that bias the decoder and correction suggestions, but are
    /// not rewritten automatically.
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub hits: u64,
    /// Unix seconds of the latest dictation that used this term. 0 means unused.
    #[serde(default)]
    pub last_used: u64,
    /// Times the user undid or ignored an automatic rewrite of this term.
    #[serde(default)]
    pub ignored: u32,
    /// True when the term was created by silent learning rather than by hand.
    #[serde(default)]
    pub auto: bool,
    /// Unix seconds when an automatic variant last became live. 0 means unknown.
    #[serde(default)]
    pub confirmed_at: u64,
}

/// A correction seen once. It becomes a live variant after a second independent edit.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Pending {
    pub from: String,
    pub to: String,
    #[serde(default = "default_seen")]
    pub seen: u32,
    /// Unix seconds of the latest sighting. 0 means an older file with no stamp.
    #[serde(default)]
    pub seen_at: u64,
}

fn default_seen() -> u32 {
    1
}

/// Pre-expanded correction pairs, rebuilt only when the dictionary content
/// changes, so the recognition path stops re-collecting, cloning and sorting
/// all variants on every partial (every ~450 ms while speaking).
#[derive(Debug)]
struct CompiledCorrections {
    data_version: u64,
    /// Sorted longest pattern first, so the longest variant wins.
    pairs: Vec<CompiledPair>,
    terms: Vec<String>,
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
        let terms = entries
            .iter()
            .map(|entry| entry.term.clone())
            .filter(|term| term.chars().count() > 1)
            .collect();
        Self {
            data_version,
            pairs,
            terms,
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Dictionary {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub entries: Vec<Entry>,
    #[serde(default)]
    pub auto_learn: bool,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub pending: Vec<Pending>,
    /// First Han→English name sights. A second same-app sight becomes an alias.
    #[serde(default)]
    pub name_evidence: Vec<NameEvidence>,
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
            pending: self.pending.clone(),
            name_evidence: self.name_evidence.clone(),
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
    let has_separator = input.chars().any(|ch| VARIANT_SEPARATORS.contains(&ch));
    if !has_separator {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }
        // Keep surrounding spaces so ` 杠 ` can match flexible separators.
        if input != trimmed {
            return vec![input.to_string()];
        }
        return vec![trimmed.to_string()];
    }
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
            auto_learn: false,
            enabled: true,
            pending: Vec::new(),
            name_evidence: Vec::new(),
            data_version: 0,
            compiled: RwLock::new(None),
        }
    }
}

/// One Han spelling rewritten as an English proper name in a given app.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NameEvidence {
    pub from: String,
    pub to: String,
    pub app: String,
    #[serde(default)]
    pub seen_at: u64,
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
    pub pending: Vec<Change>,
    pub undone: Vec<Change>,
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
                    dictionary.prune_stale_pending();
                    dictionary.demote_stale_auto_rules();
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

    /// A shortcut-added term can be removed again when it has no variants.
    pub fn shortcut_removable(&self, term: &str) -> bool {
        self.term(term)
            .is_some_and(|entry| entry.variants.is_empty() && entry.aliases.is_empty())
    }

    /// Undo an auto-learned term or one of its aliases. Hand entries stay put.
    pub fn undo_auto_term(&mut self, term: &str) -> bool {
        let term = term.trim();
        if term.is_empty() {
            return false;
        }
        if self.term(term).is_some_and(|entry| entry.auto) {
            return self.remove(term);
        }
        let Some(index) = self.entries.iter().position(|entry| {
            entry.auto
                && entry
                    .aliases
                    .iter()
                    .any(|alias| alias.eq_ignore_ascii_case(term))
        }) else {
            return false;
        };
        let drop_entry = {
            let entry = &mut self.entries[index];
            let before = entry.aliases.len();
            entry
                .aliases
                .retain(|alias| !alias.eq_ignore_ascii_case(term));
            if entry.aliases.len() == before {
                return false;
            }
            entry.aliases.is_empty() && entry.variants.is_empty()
        };
        if drop_entry {
            let gone = self.entries[index].term.clone();
            self.entries.remove(index);
            self.pending.retain(|item| item.to != gone);
        }
        self.mark_dirty();
        true
    }

    /// Canonical spellings offered to the streaming decoder as hotwords.
    pub fn terms(&self) -> Vec<String> {
        self.compiled_index().terms.clone()
    }

    /// Terms reused by letter joining on the preview path.
    pub fn letter_terms(&self) -> Vec<String> {
        self.terms()
    }

    pub fn add_term(&mut self, term: &str) -> bool {
        let term = term.trim();
        if term.is_empty() || self.term(term).is_some() {
            return false;
        }
        self.entries.push(Entry {
            term: term.to_string(),
            variants: Vec::new(),
            aliases: Vec::new(),
            hits: 0,
            last_used: 0,
            ignored: 0,
            auto: false,
            confirmed_at: 0,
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
        let variant = if variant != variant.trim() && !variant.trim().is_empty() {
            variant
        } else {
            variant.trim()
        };
        if term.is_empty() || variant.trim().is_empty() || term == variant.trim() {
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
        entry
            .aliases
            .retain(|alias| !alias.eq_ignore_ascii_case(variant.trim()));
        self.pending.retain(|item| {
            !(item.to.eq_ignore_ascii_case(term) && item.from.eq_ignore_ascii_case(variant.trim()))
        });
        if entry.auto {
            entry.confirmed_at = unix_secs();
        }
        self.mark_dirty();
        true
    }

    /// Replace the automatic variants of an existing term.
    pub fn replace_variants(&mut self, term: &str, input: &str) -> bool {
        let term = term.trim();
        if term.is_empty() || self.term(term).is_none() {
            return false;
        }
        let next = split_variants(input);
        let Some(entry) = self.entries.iter_mut().find(|entry| entry.term == term) else {
            return false;
        };
        if entry.variants == next {
            return false;
        }
        entry.variants = next;
        self.mark_dirty();
        true
    }

    pub fn add_alias(&mut self, term: &str, alias: &str) -> bool {
        let term = term.trim();
        let alias = alias.trim();
        if term.is_empty() || alias.is_empty() || term.eq_ignore_ascii_case(alias) {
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
            .any(|known| known.eq_ignore_ascii_case(alias))
            || entry
                .aliases
                .iter()
                .any(|known| known.eq_ignore_ascii_case(alias))
        {
            return false;
        }
        entry.aliases.push(alias.to_string());
        self.mark_dirty();
        true
    }

    /// A known wrong spelling near the end of a finished utterance.
    pub fn find_tail_variant(&self, text: &str) -> Option<(String, String)> {
        if !self.enabled || text.is_empty() {
            return None;
        }
        let mut best: Option<(usize, String, String)> = None;
        for entry in &self.entries {
            for wrong in entry.variants.iter().chain(entry.aliases.iter()) {
                let wrong = wrong.trim();
                if wrong.chars().count() < 2 || wrong == entry.term {
                    continue;
                }
                if text.matches(wrong).count() != 1 {
                    continue;
                }
                let Some(index) = text.rfind(wrong) else {
                    continue;
                };
                let tail = &text[index..];
                if tail.encode_utf16().count() > 24 {
                    continue;
                }
                if best.as_ref().is_none_or(|(seen, _, _)| index >= *seen) {
                    best = Some((index, wrong.to_string(), entry.term.clone()));
                }
            }
        }
        if let Some((_, wrong, term)) = best {
            return Some((wrong, term));
        }
        crate::phonetic::recall(text, &self.sound_pairs(), 1)
            .into_iter()
            .next()
    }

    /// Canonical terms plus candidate aliases, for hotwords.
    pub fn hotword_terms(&self) -> Vec<String> {
        let now = unix_secs();
        let mut words = Vec::new();
        for entry in &self.entries {
            if !hotword_live(entry, now) {
                continue;
            }
            if entry.term.chars().count() > 1 {
                words.push(entry.term.clone());
            }
            for alias in &entry.aliases {
                if alias.chars().count() > 1 && !words.iter().any(|word| word == alias) {
                    words.push(alias.clone());
                }
            }
        }
        for pending in &self.pending {
            for word in [&pending.to, &pending.from] {
                if word.chars().count() > 1 && !words.iter().any(|known| known == word) {
                    words.push(word.clone());
                }
            }
        }
        for word in crate::phonetic::builtin_hotwords() {
            if word.chars().count() > 1 && !words.iter().any(|known| known == &word) {
                words.push(word);
            }
        }
        words
    }

    fn sound_pairs(&self) -> Vec<(String, String)> {
        let mut pairs = crate::phonetic::builtin_pairs();
        for entry in &self.entries {
            for alias in entry.variants.iter().chain(entry.aliases.iter()) {
                let alias = alias.trim();
                if alias.chars().count() > 1 {
                    pairs.push((alias.to_string(), entry.term.clone()));
                }
            }
        }
        for pending in &self.pending {
            if pending.from.chars().count() > 1 {
                pairs.push((pending.from.clone(), pending.to.clone()));
            }
        }
        pairs
    }

    /// Term that already owns this variant or spelling, if any.
    pub fn variant_owner(&self, variant: &str) -> Option<&str> {
        let key = variant.trim();
        if key.is_empty() {
            return None;
        }
        self.entries.iter().find_map(|entry| {
            if entry.term.eq_ignore_ascii_case(key)
                || entry
                    .variants
                    .iter()
                    .any(|known| known.trim().eq_ignore_ascii_case(key))
            {
                Some(entry.term.as_str())
            } else {
                None
            }
        })
    }

    /// Move a variant from whichever term currently owns it.
    pub fn move_variant(&mut self, variant: &str, to_term: &str) -> bool {
        let key = variant.trim();
        if key.is_empty() || to_term.trim().is_empty() {
            return false;
        }
        for entry in &mut self.entries {
            entry
                .variants
                .retain(|known| !known.trim().eq_ignore_ascii_case(key));
        }
        self.mark_dirty();
        self.add_variant(to_term, variant)
    }

    /// Automatic variants unused for 180 days drop back to candidates.
    pub fn demote_stale_auto_rules(&mut self) {
        let now = unix_secs();
        let mut demoted = Vec::new();
        for entry in &mut self.entries {
            if !entry.auto || entry.variants.is_empty() {
                continue;
            }
            let active = entry.last_used.max(entry.confirmed_at);
            if active == 0 || now.saturating_sub(active) <= AUTO_RULE_TTL_SECS {
                continue;
            }
            for variant in entry.variants.drain(..) {
                demoted.push(Pending {
                    from: variant,
                    to: entry.term.clone(),
                    seen: 1,
                    seen_at: now,
                });
            }
            entry.confirmed_at = 0;
        }
        if demoted.is_empty() {
            return;
        }
        for item in demoted {
            if !self.pending.iter().any(|known| {
                known.from.eq_ignore_ascii_case(&item.from)
                    && known.to.eq_ignore_ascii_case(&item.to)
            }) {
                self.pending.push(item);
            }
        }
        self.mark_dirty();
    }

    /// Drop first-sight corrections that have not been seen again for 30 days.
    pub fn prune_stale_pending(&mut self) {
        let now = unix_secs();
        let before = self.pending.len();
        self.pending.retain(|item| {
            item.seen_at == 0 || now.saturating_sub(item.seen_at) <= PENDING_TTL_SECS
        });
        if self.pending.len() != before {
            self.mark_dirty();
        }
    }

    /// Suggestions for a selected wrong spelling.
    pub fn suggest(&self, wrong: &str, nearby: &str, limit: usize) -> Vec<String> {
        let wrong = wrong.trim();
        let mut picked = Vec::new();
        let push = |picked: &mut Vec<String>, value: &str| {
            if value.is_empty() || picked.iter().any(|item| item == value) {
                return;
            }
            picked.push(value.to_string());
        };
        for entry in &self.entries {
            if entry.ignored >= IGNORE_HOTWORD_LIMIT {
                continue;
            }
            let hit = entry
                .variants
                .iter()
                .chain(entry.aliases.iter())
                .any(|item| item.trim().eq_ignore_ascii_case(wrong));
            if hit {
                push(&mut picked, &entry.term);
            }
        }
        for pending in &self.pending {
            if pending.from.eq_ignore_ascii_case(wrong) {
                push(&mut picked, &pending.to);
            }
        }
        for (alias, term) in self.sound_pairs() {
            if crate::phonetic::near_sound(wrong, &alias) {
                if self
                    .term(&term)
                    .is_some_and(|entry| entry.ignored >= IGNORE_HOTWORD_LIMIT)
                {
                    continue;
                }
                push(&mut picked, &term);
            }
        }
        let mut nearby_terms: Vec<&Entry> = self
            .entries
            .iter()
            .filter(|entry| {
                entry.term != wrong
                    && nearby.contains(&entry.term)
                    && entry.ignored < IGNORE_HOTWORD_LIMIT
            })
            .collect();
        nearby_terms.sort_by_key(|entry| (entry.ignored, std::cmp::Reverse(entry.hits)));
        for entry in nearby_terms {
            push(&mut picked, &entry.term);
            if picked.len() >= limit {
                break;
            }
        }
        picked.truncate(limit);
        picked
    }

    /// Confirm a first-sight correction immediately.
    pub fn confirm_pending(&mut self, from: &str, to: &str) -> bool {
        let before = self.pending.len();
        self.pending.retain(|item| {
            !(item.from.eq_ignore_ascii_case(from) && item.to.eq_ignore_ascii_case(to))
        });
        let removed = self.pending.len() != before;
        let added = self.add_variant(to, from);
        removed || added
    }

    pub fn drop_pending(&mut self, from: &str, to: &str) -> bool {
        let before = self.pending.len();
        self.pending.retain(|item| {
            !(item.from.eq_ignore_ascii_case(from) && item.to.eq_ignore_ascii_case(to))
        });
        if self.pending.len() != before {
            self.mark_dirty();
            true
        } else {
            false
        }
    }

    /// Remove one wrong spelling from variants, aliases and pending candidates.
    pub fn forget_variant(&mut self, wrong: &str) -> bool {
        let key = wrong.trim();
        if key.is_empty() {
            return false;
        }
        let mut removed = false;
        for entry in &mut self.entries {
            let before = entry.variants.len() + entry.aliases.len();
            entry
                .variants
                .retain(|variant| !variant.trim().eq_ignore_ascii_case(key));
            entry
                .aliases
                .retain(|alias| !alias.eq_ignore_ascii_case(key));
            if entry.variants.len() + entry.aliases.len() != before {
                removed = true;
            }
        }
        let pending_before = self.pending.len();
        self.pending
            .retain(|item| !item.from.eq_ignore_ascii_case(key));
        if self.pending.len() != pending_before {
            removed = true;
        }
        if removed {
            self.mark_dirty();
        }
        removed
    }

    /// Count a later dictation that used a stored term.
    pub fn touch_terms(&mut self, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }
        let folded = text.to_lowercase();
        let mut changed = false;
        for entry in &mut self.entries {
            let hit = text.contains(&entry.term)
                || (entry.term.is_ascii() && folded.contains(&entry.term.to_lowercase()));
            if hit {
                entry.hits = entry.hits.saturating_add(1);
                entry.last_used = unix_secs();
                changed = true;
            }
        }
        if changed {
            self.mark_dirty();
        }
        changed
    }

    /// Copy terms, variants and aliases that this dictionary does not already have.
    pub fn merge_from(&mut self, other: &Dictionary) -> usize {
        let mut added = 0usize;
        for entry in &other.entries {
            if self.add_term(&entry.term) {
                added += 1;
            }
            for variant in &entry.variants {
                if self.add_variant(&entry.term, variant) {
                    added += 1;
                }
            }
            for alias in &entry.aliases {
                if self.add_alias(&entry.term, alias) {
                    added += 1;
                }
            }
        }
        added
    }

    /// Replace terms, variants and aliases with the imported dictionary.
    /// Learning switches on this dictionary stay as they are.
    pub fn replace_from(&mut self, other: &Dictionary) -> usize {
        self.entries = other.entries.clone();
        self.pending = other.pending.clone();
        self.name_evidence = other.name_evidence.clone();
        self.normalize_variants();
        self.mark_dirty();
        self.entries.len()
    }

    pub fn remove(&mut self, term: &str) -> bool {
        let before = self.entries.len();
        self.entries.retain(|entry| entry.term != term);
        let pending_before = self.pending.len();
        self.pending.retain(|item| item.to != term);
        let removed = self.entries.len() != before || self.pending.len() != pending_before;
        if removed {
            self.mark_dirty();
        }
        removed
    }

    pub fn clear(&mut self) {
        let was_empty =
            self.entries.is_empty() && self.pending.is_empty() && self.name_evidence.is_empty();
        self.entries.clear();
        self.pending.clear();
        self.name_evidence.clear();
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

        let (flexed, flex_count) = self.apply_flexible(text);
        let text = flexed.as_str();
        let compiled = self.compiled_index();
        if compiled.pairs.is_empty() {
            return (text.to_string(), flex_count);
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

            (out, replacements + flex_count)
        })
    }

    /// Variants stored with surrounding spaces, such as ` 杠 `, also match
    /// when the spaces are missing, but only between ASCII letters or digits.
    fn apply_flexible(&self, text: &str) -> (String, usize) {
        let mut rules: Vec<(Vec<char>, String)> = Vec::new();
        for entry in &self.entries {
            if !is_separator_term(&entry.term) {
                continue;
            }
            for variant in &entry.variants {
                let core = variant.trim();
                if variant == core || core.is_empty() || core.chars().any(char::is_whitespace) {
                    continue;
                }
                rules.push((core.chars().collect(), entry.term.clone()));
            }
        }
        if rules.is_empty() {
            return (text.to_string(), 0);
        }
        rules.sort_by_key(|rule| std::cmp::Reverse(rule.0.len()));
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
                for (core, term) in &rules {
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
                if matched {
                    continue;
                }
            }
            out.push(chars[index]);
            index += 1;
        }
        (out, replacements)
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
            if self.undo_replacement(&change) {
                outcome.undone.push(change);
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
                continue;
            }
            if let Some(index) = self.pending.iter().position(|item| {
                item.from.eq_ignore_ascii_case(&change.from)
                    && item.to.eq_ignore_ascii_case(&change.to)
            }) {
                self.pending[index].seen = self.pending[index].seen.saturating_add(1);
                self.pending[index].seen_at = unix_secs();
                if self.pending[index].seen >= 2 {
                    if !is_auto_promotable(&change) {
                        self.mark_dirty();
                        outcome.pending.push(change);
                        continue;
                    }
                    if self.add_variant(&change.to, &change.from) {
                        if let Some(entry) = self
                            .entries
                            .iter_mut()
                            .find(|entry| entry.term == change.to)
                        {
                            entry.hits += 1;
                            if entry.auto {
                                entry.confirmed_at = unix_secs();
                            }
                        }
                        outcome.applied.push(change);
                    }
                } else {
                    self.mark_dirty();
                    outcome.pending.push(change);
                }
                continue;
            }
            self.pending.push(Pending {
                from: change.from.clone(),
                to: change.to.clone(),
                seen: 1,
                seen_at: unix_secs(),
            });
            self.mark_dirty();
            outcome.pending.push(change);
        }
        outcome
    }

    /// First field edit becomes a hotword alias. A later independent edit can
    /// still promote the pair when it meets the stricter auto-learn rules.
    pub fn learn_hotword_evidence(&mut self, heard: &str, corrected: &str) -> LearnOutcome {
        self.learn_hotword_evidence_in(heard, corrected, "")
    }

    pub fn learn_hotword_evidence_in(
        &mut self,
        heard: &str,
        corrected: &str,
        app: &str,
    ) -> LearnOutcome {
        if let Some((han, latin)) = han_english_name(heard, corrected) {
            return self.record_name_evidence(&han, &latin, app);
        }
        let outcome = self.learn_outcome(heard, corrected);
        for change in outcome.pending.iter().chain(outcome.applied.iter()) {
            let created = self.term(&change.to).is_none();
            if self.add_alias(&change.to, &change.from) && created {
                if let Some(entry) = self
                    .entries
                    .iter_mut()
                    .find(|entry| entry.term == change.to)
                {
                    entry.auto = true;
                    self.mark_dirty();
                }
            }
        }
        outcome
    }

    fn record_name_evidence(&mut self, han: &str, latin: &str, app: &str) -> LearnOutcome {
        let mut outcome = LearnOutcome::default();
        let change = Change {
            from: han.to_string(),
            to: latin.to_string(),
        };
        let app = app.trim();
        if app.is_empty() {
            outcome.pending.push(change);
            return outcome;
        }
        let now = unix_secs();
        self.name_evidence.retain(|item| {
            item.seen_at == 0 || now.saturating_sub(item.seen_at) <= PENDING_TTL_SECS
        });
        if let Some(index) = self.name_evidence.iter().position(|item| {
            item.from == han
                && item.to.eq_ignore_ascii_case(latin)
                && item.app.eq_ignore_ascii_case(app)
        }) {
            self.name_evidence.remove(index);
            let created = self.term(latin).is_none();
            if self.add_alias(latin, han) && created {
                if let Some(entry) = self.entries.iter_mut().find(|entry| entry.term == latin) {
                    entry.auto = true;
                    self.mark_dirty();
                }
            }
            self.mark_dirty();
            outcome.pending.push(change);
            return outcome;
        }
        self.name_evidence.push(NameEvidence {
            from: han.to_string(),
            to: latin.to_string(),
            app: app.to_string(),
            seen_at: now,
        });
        self.mark_dirty();
        outcome.pending.push(change);
        outcome
    }

    /// If the user turns a confirmed replacement back into the original wording,
    /// drop that variant so a one-off mistake does not keep rewriting later text.
    fn undo_replacement(&mut self, change: &Change) -> bool {
        let Some(entry) = self
            .entries
            .iter_mut()
            .find(|entry| entry.term.eq_ignore_ascii_case(&change.from))
        else {
            return false;
        };
        let before = entry.variants.len();
        entry
            .variants
            .retain(|variant| !variant.eq_ignore_ascii_case(&change.to));
        if entry.variants.len() == before {
            return false;
        }
        entry.ignored = entry.ignored.saturating_add(1);
        if entry.variants.is_empty() {
            let term = entry.term.clone();
            self.entries.retain(|item| item.term != term);
        }
        self.pending.retain(|item| {
            !(item.to.eq_ignore_ascii_case(&change.from)
                && item.from.eq_ignore_ascii_case(&change.to))
        });
        self.mark_dirty();
        true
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
/// First-sight corrections expire if they are not seen again.
const PENDING_TTL_SECS: u64 = 30 * 24 * 60 * 60;
const AUTO_HOTWORD_TTL_SECS: u64 = 30 * 24 * 60 * 60;
const AUTO_RULE_TTL_SECS: u64 = 180 * 24 * 60 * 60;
const IGNORE_HOTWORD_LIMIT: u32 = 3;

fn hotword_live(entry: &Entry, now: u64) -> bool {
    if entry.ignored >= IGNORE_HOTWORD_LIMIT {
        return false;
    }
    if entry.auto
        && entry.last_used > 0
        && now.saturating_sub(entry.last_used) > AUTO_HOTWORD_TTL_SECS
    {
        return false;
    }
    true
}

fn unix_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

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
    if has_meaning_marker(&change.from) || has_meaning_marker(&change.to) {
        return false;
    }
    if crate::letters::abbreviation_pair(&change.from, &change.to) {
        return false;
    }
    let informative = |value: &[char]| value.iter().any(|ch| ch.is_alphanumeric() || is_cjk(*ch));
    informative(&from) && informative(&to)
}

/// Auto-learn may record a candidate, but a one-character or function-word
/// rewrite stays pending until the user adds it by hand.
fn is_auto_promotable(change: &Change) -> bool {
    let from = change.from.trim();
    let to = change.to.trim();
    if from.chars().count() < 2 || to.chars().count() < 2 {
        return false;
    }
    if has_particle_edge(from) || has_particle_edge(to) {
        return false;
    }
    if is_function_word(from) || is_function_word(to) {
        return false;
    }
    let from_cjk = from.chars().all(is_cjk);
    let to_cjk = to.chars().all(is_cjk);
    if from_cjk && to_cjk {
        let count = from.chars().count();
        if count != to.chars().count() || !(3..=10).contains(&count) {
            return false;
        }
        return crate::phonetic::near_sound(from, to);
    }
    true
}

fn has_meaning_marker(value: &str) -> bool {
    value.chars().any(|ch| {
        ch.is_ascii_digit()
            || matches!(
                ch,
                '零' | '〇'
                    | '一'
                    | '二'
                    | '三'
                    | '四'
                    | '五'
                    | '六'
                    | '七'
                    | '八'
                    | '九'
                    | '十'
                    | '百'
                    | '千'
                    | '万'
                    | '亿'
                    | '两'
                    | '幺'
                    | '不'
                    | '没'
                    | '未'
                    | '无'
            )
    })
}

fn has_particle_edge(value: &str) -> bool {
    let mut chars = value.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    let last = chars.next_back().unwrap_or(first);
    is_particle(first) || is_particle(last)
}

fn is_particle(ch: char) -> bool {
    matches!(
        ch,
        '的' | '得'
            | '地'
            | '着'
            | '了'
            | '过'
            | '吗'
            | '呢'
            | '吧'
            | '啊'
            | '呀'
            | '哦'
            | '嗯'
            | '嘛'
    )
}

fn is_function_word(value: &str) -> bool {
    matches!(
        value,
        "的" | "了"
            | "是"
            | "在"
            | "和"
            | "与"
            | "或"
            | "就"
            | "都"
            | "也"
            | "还"
            | "很"
            | "不"
            | "没"
            | "这"
            | "那"
            | "我"
            | "你"
            | "他"
            | "她"
            | "它"
            | "们"
            | "个"
            | "着"
            | "过"
            | "把"
            | "被"
            | "让"
            | "给"
            | "对"
            | "从"
            | "到"
            | "上"
            | "下"
            | "里"
            | "中"
            | "啊"
            | "吧"
            | "呢"
            | "吗"
            | "呀"
            | "哦"
            | "嗯"
            | "the"
            | "a"
            | "an"
            | "to"
            | "of"
            | "in"
            | "on"
            | "for"
            | "and"
            | "or"
            | "is"
            | "are"
            | "was"
            | "be"
    )
}

fn is_ascii_alnum(value: Option<char>) -> bool {
    value.map(|ch| ch.is_ascii_alphanumeric()).unwrap_or(false)
}

fn is_separator_term(term: &str) -> bool {
    !term.is_empty()
        && term
            .chars()
            .all(|ch| !ch.is_alphanumeric() && !is_cjk(ch) && !ch.is_whitespace())
}

fn is_cjk(value: char) -> bool {
    matches!(value as u32,
        0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xAC00..=0xD7AF
    )
}

/// Isolated Han span rewritten as an English proper name.
fn han_english_name(original: &str, edited: &str) -> Option<(String, String)> {
    let original = original.trim();
    let edited = edited.trim();
    let prefix = original
        .chars()
        .zip(edited.chars())
        .take_while(|(left, right)| left == right)
        .count();
    let left: Vec<char> = original.chars().skip(prefix).collect();
    let right: Vec<char> = edited.chars().skip(prefix).collect();
    let tail = left
        .iter()
        .rev()
        .zip(right.iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    if left.len() < tail || right.len() < tail {
        return None;
    }
    let wrong: String = left[..left.len() - tail].iter().collect();
    let name: String = right[..right.len() - tail].iter().collect();
    if !(2..=8).contains(&wrong.chars().count())
        || !wrong.chars().all(is_cjk)
        || wrong.chars().any(is_name_function_char)
        || !(3..=18).contains(&name.len())
        || !name.as_bytes()[0].is_ascii_uppercase()
        || !name.chars().all(|ch| ch.is_ascii_alphabetic())
        || original.matches(&wrong).count() != 1
    {
        return None;
    }
    Some((wrong, name))
}

fn is_name_function_char(ch: char) -> bool {
    matches!(
        ch,
        '的' | '了'
            | '是'
            | '在'
            | '和'
            | '与'
            | '或'
            | '就'
            | '都'
            | '也'
            | '把'
            | '被'
            | '吗'
            | '呢'
            | '吧'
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
    let mut heard_pos = 0usize;
    let mut corr_pos = 0usize;
    while cursor < ops.len() {
        if ops[cursor].0 == Op::Same {
            heard_pos += 1;
            corr_pos += 1;
            cursor += 1;
            continue;
        }
        let heard_start = heard_pos;
        let corr_start = corr_pos;
        let mut deleted = String::new();
        let mut inserted = String::new();
        while cursor < ops.len() && ops[cursor].0 != Op::Same {
            match ops[cursor].0 {
                Op::Delete => {
                    deleted.push(ops[cursor].1);
                    heard_pos += 1;
                }
                Op::Insert => {
                    inserted.push(ops[cursor].1);
                    corr_pos += 1;
                }
                Op::Same => {}
            }
            cursor += 1;
        }
        if !deleted.is_empty() && !inserted.is_empty() {
            let from = deleted.trim();
            let to = inserted.trim();
            if !from.is_empty() && !to.is_empty() {
                let (from, to) = expand_learn_pair(
                    &left,
                    &right,
                    heard_start,
                    heard_pos,
                    corr_start,
                    corr_pos,
                    from,
                    to,
                );
                changes.push(Change { from, to });
            }
        }
    }

    changes
}

/// Grow a one- or two-character Han edit with matching content characters so
/// `剑` → `健` inside `三剑客` is learned as `剑客` → `健客`.
fn expand_learn_pair(
    heard: &[char],
    corrected: &[char],
    heard_start: usize,
    heard_end: usize,
    corr_start: usize,
    corr_end: usize,
    from: &str,
    to: &str,
) -> (String, String) {
    let from_len = from.chars().count();
    let to_len = to.chars().count();
    if from_len == 0
        || to_len == 0
        || from_len > 2
        || to_len > 2
        || !from.chars().all(is_han)
        || !to.chars().all(is_han)
    {
        return (from.to_string(), to.to_string());
    }
    let mut left = 0usize;
    while left < 2
        && heard_start > left
        && corr_start > left
        && heard[heard_start - left - 1] == corrected[corr_start - left - 1]
        && is_content_han(heard[heard_start - left - 1])
    {
        left += 1;
    }
    let mut right = 0usize;
    while right < 2
        && heard_end + right < heard.len()
        && corr_end + right < corrected.len()
        && heard[heard_end + right] == corrected[corr_end + right]
        && is_content_han(heard[heard_end + right])
    {
        right += 1;
    }
    let (use_left, use_right) = if right >= 2 {
        (0, 2)
    } else if left >= 2 {
        (2, 0)
    } else if right >= 1 {
        (0, right)
    } else {
        (left, 0)
    };
    if use_left == 0 && use_right == 0 {
        return (from.to_string(), to.to_string());
    }
    let expanded_from: String = heard[heard_start - use_left..heard_end + use_right]
        .iter()
        .collect();
    let expanded_to: String = corrected[corr_start - use_left..corr_end + use_right]
        .iter()
        .collect();
    if expanded_from.chars().count() <= 8 && expanded_from != expanded_to {
        (expanded_from, expanded_to)
    } else {
        (from.to_string(), to.to_string())
    }
}

fn is_han(ch: char) -> bool {
    ('\u{3400}'..='\u{9fff}').contains(&ch)
}

fn is_content_han(ch: char) -> bool {
    is_han(ch) && !is_learn_boundary(ch) && !has_meaning_marker(&ch.to_string())
}

fn is_learn_boundary(ch: char) -> bool {
    is_particle(ch)
        || matches!(
            ch,
            '我' | '你'
                | '他'
                | '它'
                | '她'
                | '这'
                | '那'
                | '在'
                | '再'
                | '也'
                | '都'
                | '是'
                | '有'
                | '和'
                | '与'
                | '及'
                | '或'
                | '把'
                | '被'
                | '将'
                | '从'
                | '向'
                | '为'
                | '就'
                | '才'
                | '又'
                | '却'
                | '之'
                | '其'
                | '此'
                | '每'
                | '各'
                | '该'
                | '谁'
                | '啥'
                | '怎'
                | '哪'
                | '么'
                | '还'
                | '并'
                | '即'
                | '若'
                | '虽'
                | '但'
                | '而'
                | '因'
                | '故'
                | '且'
                | '既'
                | '说'
                | '打'
                | '去'
                | '来'
                | '很'
                | '要'
                | '会'
                | '能'
                | '想'
                | '看'
                | '听'
                | '做'
                | '给'
                | '用'
                | '写'
                | '请'
                | '跟'
                | '个'
                | '份'
                | '条'
                | '种'
                | '件'
                | '次'
                | '位'
                | '真'
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn learns_a_homophone_replacement() {
        let mut dictionary = Dictionary::default();
        let first = dictionary.learn("把这个杰森存一下", "把这个 JSON 存一下");
        assert!(first.is_empty());
        assert_eq!(dictionary.correct("再把这个杰森拿来"), "再把这个杰森拿来");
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
    fn first_field_edit_records_hotword_alias_only() {
        let mut dictionary = Dictionary::default();
        let outcome = dictionary.learn_hotword_evidence("请问秦海阳来了", "请问秦海洋来了");
        assert!(outcome.applied.is_empty());
        assert_eq!(dictionary.correct("请问秦海阳来了"), "请问秦海阳来了");
        assert!(dictionary
            .hotword_terms()
            .iter()
            .any(|term| term == "秦海洋" || term == "秦海阳"));
        let second = dictionary.learn_hotword_evidence("请问秦海阳来了", "请问秦海洋来了");
        assert_eq!(second.applied.len(), 1);
        assert_eq!(dictionary.correct("请问秦海阳来了"), "请问秦海洋来了");
        assert!(dictionary.undo_auto_term("秦海洋") || dictionary.undo_auto_term("秦海阳"));
    }

    #[test]
    fn han_english_name_needs_two_same_app_sights() {
        let mut dictionary = Dictionary::default();
        let first =
            dictionary.learn_hotword_evidence_in("正在用希罗测试", "正在用Hero测试", "notepad.exe");
        assert!(first.applied.is_empty());
        assert!(dictionary.term("Hero").is_none());
        assert_eq!(dictionary.correct("正在用希罗测试"), "正在用希罗测试");
        let other =
            dictionary.learn_hotword_evidence_in("正在用希罗测试", "正在用Hero测试", "word.exe");
        assert!(other.applied.is_empty());
        assert!(dictionary.term("Hero").is_none());
        let second =
            dictionary.learn_hotword_evidence_in("正在用希罗测试", "正在用Hero测试", "notepad.exe");
        assert!(second.applied.is_empty());
        assert_eq!(dictionary.correct("正在用希罗测试"), "正在用希罗测试");
        assert!(dictionary
            .hotword_terms()
            .iter()
            .any(|term| term == "Hero" || term == "希罗"));
        assert!(dictionary.undo_auto_term("Hero"));
        assert!(dictionary.term("Hero").is_none());
    }

    #[test]
    fn stale_auto_terms_leave_hotword_list() {
        let mut dictionary = Dictionary::default();
        dictionary.add_term("旧自动词");
        if let Some(entry) = dictionary
            .entries
            .iter_mut()
            .find(|entry| entry.term == "旧自动词")
        {
            entry.auto = true;
            entry.last_used = 1;
        }
        assert!(!dictionary
            .hotword_terms()
            .iter()
            .any(|term| term == "旧自动词"));
        dictionary.add_term("手动词");
        assert!(dictionary
            .hotword_terms()
            .iter()
            .any(|term| term == "手动词"));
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
            aliases: Vec::new(),
            hits: 0,
            last_used: 0,
            ignored: 0,
            auto: false,
            confirmed_at: 0,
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
        assert!(first.applied.is_empty());
        assert_eq!(first.pending.len(), 1);
        assert!(first.known.is_empty());

        let second = dictionary.learn_outcome(heard, corrected);
        assert_eq!(second.applied.len(), 1);
        assert!(second.known.is_empty());

        let third = dictionary.learn_outcome(heard, corrected);
        assert!(third.applied.is_empty());
        assert_eq!(third.known.len(), 1);
        assert_eq!(third.known[0].from, "jason");
        assert_eq!(third.known[0].to, "JSON");
    }

    #[test]
    fn one_character_and_function_words_stay_pending() {
        let mut dictionary = Dictionary::default();
        let first = dictionary.learn_outcome("把这个的存一下", "把这个地存一下");
        assert!(first.applied.is_empty());
        let second = dictionary.learn_outcome("把这个的存一下", "把这个地存一下");
        assert!(second.applied.is_empty());
        assert_eq!(dictionary.correct("把这个的存一下"), "把这个的存一下");
        assert!(dictionary.add_variant("地", "的"));
        assert_eq!(dictionary.correct("把这个的存一下"), "把这个地存一下");
    }

    #[test]
    fn undoing_a_confirmed_replacement_drops_the_variant() {
        let mut dictionary = Dictionary::default();
        dictionary.add_variant("JSON", "jason");
        let outcome = dictionary.learn_outcome("这是一个JSON文件", "这是一个jason文件");
        assert_eq!(outcome.undone.len(), 1);
        assert_eq!(dictionary.correct("jason"), "jason");
    }

    #[test]
    fn disabled_dictionary_passes_text_through() {
        let mut dictionary = Dictionary::default();
        dictionary.add_variant("Rust", "拉斯特");
        dictionary.enabled = false;
        assert_eq!(dictionary.correct("拉斯特很好"), "拉斯特很好");
    }

    #[test]
    fn spaced_separator_matches_between_ascii() {
        let mut dictionary = Dictionary::default();
        assert!(dictionary.add_variant("-", " 杠 "));
        assert_eq!(dictionary.correct("A 杠 B"), "A-B");
        assert_eq!(dictionary.correct("A杠B"), "A-B");
        assert_eq!(dictionary.correct("杠杆"), "杠杆");
    }

    #[test]
    fn aliases_suggest_without_rewriting() {
        let mut dictionary = Dictionary::default();
        assert!(dictionary.add_alias("秦海洋", "秦海阳"));
        assert_eq!(dictionary.correct("秦海阳来了"), "秦海阳来了");
        assert_eq!(
            dictionary.suggest("秦海阳", "前文提到秦海洋", 5),
            vec!["秦海洋".to_string()]
        );
        assert!(dictionary.add_alias("Redis", "瑞迪斯"));
        assert_eq!(dictionary.correct("请打开瑞迪思"), "请打开瑞迪思");
        assert!(dictionary
            .suggest("瑞迪思", "", 5)
            .iter()
            .any(|term| term == "Redis"));
        assert!(dictionary
            .hotword_terms()
            .iter()
            .any(|word| word == "秦海阳"));
    }

    #[test]
    fn merge_keeps_existing_terms() {
        let mut left = Dictionary::default();
        left.add_variant("JSON", "杰森");
        let mut right = Dictionary::default();
        right.add_variant("JSON", "杰生");
        right.add_alias("Redis", "瑞迪斯");
        assert!(left.merge_from(&right) >= 2);
        assert_eq!(left.correct("杰森"), "JSON");
        assert_eq!(left.correct("杰生"), "JSON");
        assert!(left.term("Redis").is_some());
        let mut replaced = Dictionary::default();
        replaced.add_term("旧词");
        replaced.auto_learn = true;
        assert_eq!(replaced.replace_from(&right), right.entries.len());
        assert!(replaced.term("旧词").is_none());
        assert!(replaced.auto_learn);
    }

    #[test]
    fn auto_learn_defaults_off_and_keeps_saved_true() {
        assert!(!Dictionary::default().auto_learn);
        let omitted: Dictionary = serde_json::from_str(r#"{"entries":[]}"#).expect("json");
        assert!(!omitted.auto_learn);
        let saved: Dictionary =
            serde_json::from_str(r#"{"auto_learn":true,"entries":[]}"#).expect("json");
        assert!(saved.auto_learn);
    }

    #[test]
    fn pending_corrections_become_hotwords_until_they_expire() {
        let mut dictionary = Dictionary::default();
        dictionary.learn_outcome("把这个杰森存一下", "把这个 JSON 存一下");
        let words = dictionary.hotword_terms();
        assert!(words.iter().any(|word| word == "JSON"));
        assert!(words.iter().any(|word| word == "杰森"));
        dictionary.pending[0].seen_at = 1;
        dictionary.prune_stale_pending();
        assert!(dictionary.pending.is_empty());
    }

    #[test]
    fn variant_can_move_to_another_term() {
        let mut dictionary = Dictionary::default();
        dictionary.add_variant("JSON", "杰森");
        assert_eq!(dictionary.variant_owner("杰森"), Some("JSON"));
        assert!(dictionary.move_variant("杰森", "JS"));
        assert_eq!(dictionary.variant_owner("杰森"), Some("JS"));
        assert_eq!(dictionary.correct("杰森"), "JS");
    }

    #[test]
    fn meaning_changes_and_particle_edges_stay_out_of_rules() {
        let mut dictionary = Dictionary::default();
        let numbers = dictionary.learn_outcome("下午三点开会", "下午四点开会");
        assert!(numbers.pending.is_empty());
        assert!(numbers.applied.is_empty());
        let first = dictionary.learn_outcome("把请的留下", "把请地留下");
        assert_eq!(first.pending.len(), 1);
        let second = dictionary.learn_outcome("把请的留下", "把请地留下");
        assert!(second.applied.is_empty());
        assert_eq!(dictionary.correct("把请的留下"), "把请的留下");
    }

    #[test]
    fn pending_can_be_confirmed_or_forgotten() {
        let mut dictionary = Dictionary::default();
        dictionary.learn_outcome("把这个杰森存一下", "把这个 JSON 存一下");
        assert!(dictionary.confirm_pending("杰森", "JSON"));
        assert_eq!(dictionary.correct("杰森"), "JSON");
        assert!(dictionary.forget_variant("杰森"));
        assert_eq!(dictionary.correct("杰森"), "杰森");
    }

    #[test]
    fn short_han_edits_expand_to_the_surrounding_word() {
        let changes = diff_changes("干饭三剑客", "干饭三健客");
        assert_eq!(
            changes,
            vec![Change {
                from: "剑客".to_string(),
                to: "健客".to_string()
            }]
        );
    }

    #[test]
    fn spelled_letter_rewrites_are_not_learned() {
        let mut dictionary = Dictionary::default();
        let outcome = dictionary.learn_outcome("我用 H T M L 写页面", "我用 HTML 写页面");
        assert!(outcome.pending.is_empty());
        assert!(outcome.applied.is_empty());
        assert!(dictionary.pending.is_empty());
    }

    #[test]
    fn nearby_suggestions_prefer_frequent_terms() {
        let mut dictionary = Dictionary::default();
        dictionary.add_term("Redis");
        dictionary.add_term("JSON");
        if let Some(entry) = dictionary
            .entries
            .iter_mut()
            .find(|entry| entry.term == "JSON")
        {
            entry.hits = 4;
        }
        let picked = dictionary.suggest("错词", "附近有 Redis 和 JSON", 2);
        assert_eq!(picked, vec!["JSON".to_string(), "Redis".to_string()]);
        if let Some(entry) = dictionary
            .entries
            .iter_mut()
            .find(|entry| entry.term == "JSON")
        {
            entry.ignored = 3;
        }
        let picked = dictionary.suggest("错词", "附近有 Redis 和 JSON", 2);
        assert_eq!(picked, vec!["Redis".to_string()]);
    }

    #[test]
    fn stale_auto_rules_drop_back_to_pending() {
        let mut dictionary = Dictionary::default();
        dictionary.add_term("秦海洋");
        if let Some(entry) = dictionary
            .entries
            .iter_mut()
            .find(|entry| entry.term == "秦海洋")
        {
            entry.auto = true;
            entry.variants.push("秦海阳".to_string());
            entry.confirmed_at = 1;
            entry.last_used = 1;
        }
        dictionary.demote_stale_auto_rules();
        assert_eq!(dictionary.correct("请问秦海阳来了"), "请问秦海阳来了");
        assert!(dictionary
            .pending
            .iter()
            .any(|item| item.from == "秦海阳" && item.to == "秦海洋"));
    }

    #[test]
    fn replace_variants_rewrites_the_saved_spellings() {
        let mut dictionary = Dictionary::default();
        dictionary.add_variant("JSON", "杰森");
        dictionary.add_variant("JSON", "杰生");
        assert!(dictionary.replace_variants("JSON", "杰森，json"));
        assert_eq!(dictionary.correct("杰森"), "JSON");
        assert_eq!(dictionary.correct("杰生"), "杰生");
        assert_eq!(dictionary.correct("json"), "JSON");
    }

    #[test]
    fn tail_variant_finds_a_known_wrong_spelling() {
        let mut dictionary = Dictionary::default();
        dictionary.add_variant("JSON", "杰森");
        assert_eq!(
            dictionary.find_tail_variant("把这个杰森"),
            Some(("杰森".to_string(), "JSON".to_string()))
        );
        assert!(dictionary
            .find_tail_variant("杰森后面还有很多很多字要说完才结束并且继续往下写一段更长的话")
            .is_none());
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
