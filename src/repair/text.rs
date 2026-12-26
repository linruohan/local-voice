use super::GAP;

pub(super) fn edit_distance(left: &str, right: &str) -> usize {
    let left: Vec<char> = left.chars().collect();
    let right: Vec<char> = right.chars().collect();
    let mut prev: Vec<usize> = (0..=right.len()).collect();
    let mut curr = vec![0; right.len() + 1];
    for (i, left_ch) in left.iter().enumerate() {
        curr[0] = i + 1;
        for (j, right_ch) in right.iter().enumerate() {
            let cost = usize::from(left_ch != right_ch);
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[right.len()]
}

pub(super) fn split_last_clause(text: &str) -> (&str, &str) {
    match text.rfind(['，', ',', '。']) {
        Some(index) => {
            let split = index
                + text[index..]
                    .chars()
                    .next()
                    .map(char::len_utf8)
                    .unwrap_or(1);
            (&text[..split], text[split..].trim_start_matches(GAP))
        }
        None => ("", text.trim_start_matches(GAP)),
    }
}

pub(super) fn split_first_clause(text: &str) -> (&str, &str) {
    match text.find(['，', ',', '。']) {
        Some(index) => (&text[..index], &text[index..]),
        None => (text, ""),
    }
}

pub(super) fn shared_prefix<'a>(left: &'a str, right: &str) -> &'a str {
    let mut end = 0usize;
    for ((left_index, left_ch), right_ch) in left.char_indices().zip(right.chars()) {
        if left_ch != right_ch {
            break;
        }
        end = left_index + left_ch.len_utf8();
    }
    &left[..end]
}

pub(super) fn shared_suffix<'a>(left: &'a str, right: &str) -> &'a str {
    let left_chars: Vec<(usize, char)> = left.char_indices().collect();
    let right_chars: Vec<char> = right.chars().collect();
    let mut matched = 0usize;
    while matched < left_chars.len()
        && matched < right_chars.len()
        && left_chars[left_chars.len() - 1 - matched].1
            == right_chars[right_chars.len() - 1 - matched]
    {
        matched += 1;
    }
    if matched == 0 {
        ""
    } else {
        &left[left_chars[left_chars.len() - matched].0..]
    }
}
