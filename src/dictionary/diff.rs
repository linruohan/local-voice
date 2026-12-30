use std::collections::HashMap;

use super::expand::{expand_learn_pair, LearnSpan};
use super::Change;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Op {
    Same,
    Delete,
    Insert,
}

pub(in crate::dictionary) fn diff_changes(heard: &str, corrected: &str) -> Vec<Change> {
    let left: Vec<char> = heard.chars().collect();
    let right: Vec<char> = corrected.chars().collect();
    let ops = edit_ops(&left, &right);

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
                let (from, to) = expand_learn_pair(&LearnSpan {
                    heard: &left,
                    corrected: &right,
                    heard_start,
                    heard_end: heard_pos,
                    corr_start,
                    corr_end: corr_pos,
                    from,
                    to,
                });
                changes.push(Change { from, to });
            }
        }
    }

    changes
}

/// Suffix-based LCS traceback with the same tie-break the whole-text table
/// walk used (a delete wins ties), so edits group exactly as before.
///
/// The LCS rows are kept as the bit-parallel state of the reversed strings:
/// one bit per column, `m` bits per row. A 1200-character input needs about
/// 180 KB of row storage instead of a 5.8 MB u32 table, and each row costs
/// O(m/64) word operations instead of O(m).
fn edit_ops(left: &[char], right: &[char]) -> Vec<(Op, char)> {
    let n = left.len();
    let m = right.len();
    let mut ops: Vec<(Op, char)> = Vec::with_capacity(n + m);
    if n == 0 || m == 0 {
        ops.extend(left.iter().map(|&ch| (Op::Delete, ch)));
        ops.extend(right.iter().map(|&ch| (Op::Insert, ch)));
        return ops;
    }

    let words = m.div_ceil(64);
    // Match masks over the reversed right side: bit `m - 1 - j` stands for
    // `right[j]`.
    let mut masks: HashMap<char, Vec<u64>> = HashMap::new();
    for (j, ch) in right.iter().enumerate() {
        let bit = m - 1 - j;
        masks.entry(*ch).or_insert_with(|| vec![0u64; words])[bit / 64] |= 1u64 << (bit % 64);
    }
    // `rows[k]` is the LCS state after feeding the last `k` characters of
    // `left` against the reversed right side, so `suffix(i, j)` — the LCS of
    // `left[i..]` and `right[j..]` — is the popcount of the first `m - j`
    // bits of `rows[n - i]`.
    let mut rows = vec![0u64; (n + 1) * words];
    let mut state = vec![0u64; words];
    for k in 1..=n {
        if let Some(mask) = masks.get(&left[n - k]) {
            update_state(&mut state, mask);
        }
        rows[k * words..(k + 1) * words].copy_from_slice(&state);
    }

    let suffix = |i: usize, j: usize| -> u32 {
        let row = &rows[(n - i) * words..(n - i + 1) * words];
        let bits = m - j;
        let full = bits / 64;
        let rest = bits % 64;
        let mut count: u32 = row[..full].iter().map(|word| word.count_ones()).sum();
        if rest > 0 {
            count += (row[full] & ((1u64 << rest) - 1)).count_ones();
        }
        count
    };

    let (mut i, mut j) = (0usize, 0usize);
    while i < n && j < m {
        if left[i] == right[j] {
            ops.push((Op::Same, left[i]));
            i += 1;
            j += 1;
        } else if suffix(i + 1, j) >= suffix(i, j + 1) {
            ops.push((Op::Delete, left[i]));
            i += 1;
        } else {
            ops.push((Op::Insert, right[j]));
            j += 1;
        }
    }
    while i < n {
        ops.push((Op::Delete, left[i]));
        i += 1;
    }
    while j < m {
        ops.push((Op::Insert, right[j]));
        j += 1;
    }
    ops
}

/// One bit-parallel LCS row update (Crochemore et al.):
/// `x = S | M`, `S = x & ~(x - ((S << 1) | 1))`, with the shift and the
/// subtraction carried across the words. A character that does not occur in
/// the other text leaves the state unchanged and is not passed here.
fn update_state(state: &mut [u64], mask: &[u64]) {
    let mut carry = 0u64;
    let mut borrow = 0u64;
    for (index, (word, mask)) in state.iter_mut().zip(mask).enumerate() {
        let old = *word;
        let x = old | *mask;
        let y = (old << 1) | carry | u64::from(index == 0);
        carry = old >> 63;
        let (diff, borrow_high) = x.overflowing_sub(y);
        let (diff, borrow_low) = diff.overflowing_sub(borrow);
        borrow = u64::from(borrow_high) + u64::from(borrow_low);
        *word = x & !diff;
    }
}
