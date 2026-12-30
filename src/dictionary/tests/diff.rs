use super::super::diff::diff_changes;
use super::super::Change;

/// The original whole-text u32 table walk, kept as the reference the
/// bit-parallel diff must match exactly: same tie-break, same grouping.
fn reference_changes(heard: &str, corrected: &str) -> Vec<Change> {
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

    #[derive(PartialEq, Clone, Copy)]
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
        let from = deleted.trim();
        let to = inserted.trim();
        if !from.is_empty() && !to.is_empty() {
            changes.push(Change {
                from: from.to_string(),
                to: to.to_string(),
            });
        }
    }
    changes
}

fn pseudo_random(seed: &mut u64) -> u64 {
    *seed = seed
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    *seed >> 33
}

#[test]
fn bit_parallel_diff_matches_the_table_walk() {
    let alphabet: Vec<char> = "abcdefg".chars().collect();
    let mut seed = 7u64;
    for _ in 0..500 {
        let left_len = (pseudo_random(&mut seed) % 90) as usize;
        let right_len = (pseudo_random(&mut seed) % 90) as usize;
        let left: String = (0..left_len)
            .map(|_| alphabet[(pseudo_random(&mut seed) as usize) % alphabet.len()])
            .collect();
        let right: String = (0..right_len)
            .map(|_| alphabet[(pseudo_random(&mut seed) as usize) % alphabet.len()])
            .collect();
        assert_eq!(
            diff_changes(&left, &right),
            reference_changes(&left, &right),
            "left={left:?} right={right:?}"
        );
    }
}

#[test]
fn bit_parallel_diff_matches_the_table_walk_past_one_word() {
    // Lengths above 64 bits exercise the shift and borrow carry between
    // words, and an edit in the middle keeps both sides long.
    let mut seed = 11u64;
    let alphabet: Vec<char> = "abcdefghij".chars().collect();
    let left: String = (0..200)
        .map(|_| alphabet[(pseudo_random(&mut seed) as usize) % alphabet.len()])
        .collect();
    let mut right: Vec<char> = left.chars().collect();
    right[60] = 'Z';
    right[150] = 'Z';
    right.insert(120, 'Q');
    let right: String = right.into_iter().collect();
    assert_eq!(
        diff_changes(&left, &right),
        reference_changes(&left, &right)
    );
}
