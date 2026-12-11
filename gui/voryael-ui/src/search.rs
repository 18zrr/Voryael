//! ASCII query ranking for bounded launcher and desktop catalogs.

/// Lower scores rank first. Ties retain catalog order.
pub fn score(label: &str, query: &[u8]) -> Option<u16> {
    let name = label.as_bytes();
    if query.is_empty() {
        return Some(0);
    }
    if name.eq_ignore_ascii_case(query) {
        return Some(0);
    }
    if name
        .get(..query.len())
        .is_some_and(|s| s.eq_ignore_ascii_case(query))
    {
        return Some(1);
    }
    if let Some(offset) = name
        .windows(query.len())
        .position(|s| s.eq_ignore_ascii_case(query))
    {
        return Some(2 + offset.min(250) as u16);
    }
    let mut matched = 0;
    for (i, c) in name.iter().enumerate() {
        if c.eq_ignore_ascii_case(&query[matched]) {
            matched += 1;
            if matched == query.len() {
                return Some(256 + i.min(255) as u16);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn match_order_and_misses() {
        let q = b"TERM";
        let scores =
            ["Term", "Terminal", "Open terminal", "Timer room"].map(|s| score(s, q).unwrap());
        assert!(scores.windows(2).all(|s| s[0] < s[1]));
        assert_eq!(score("Time", q), None);
        assert_eq!(score("", b""), Some(0));
    }
}
