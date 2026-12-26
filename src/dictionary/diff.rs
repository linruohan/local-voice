use super::expand::expand_learn_pair;
use super::Change;

pub(in crate::dictionary) fn diff_changes(heard: &str, corrected: &str) -> Vec<Change> {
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
