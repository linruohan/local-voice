use std::sync::Arc;

use super::index;
use super::{split_variants, Dictionary};

impl Dictionary {
    /// Call after any direct or indirect content mutation so the compiled
    /// index is rebuilt on the next correction.
    pub(in crate::dictionary) fn mark_dirty(&mut self) {
        self.data_version = self.data_version.wrapping_add(1);
    }

    /// Compiled correction pairs, reused across calls until the content
    /// changes; doubles as the lock-up for the recognition thread.
    pub(in crate::dictionary) fn compiled_index(&self) -> Arc<index::CompiledCorrections> {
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
        let index = Arc::new(index::CompiledCorrections::build(
            self.data_version,
            &self.entries,
        ));
        let mut write = self
            .compiled
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *write = Some(Arc::clone(&index));
        index
    }

    /// Snapshot identity for polish caches: compiled pointer plus the enabled flag.
    pub(crate) fn polish_stamp(&self) -> (usize, bool) {
        let index = self.compiled_index();
        (index::CompiledCorrections::stamp(&index), self.enabled)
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
}
