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

/// Bounded two-operand integer calculator. No evaluation or command dispatch.
pub fn calculate(query: &[u8]) -> Option<i64> {
    if query.len() > 64 {
        return None;
    }
    let s = core::str::from_utf8(query).ok()?.trim();
    let i = s.get(1..)?.find(['+', '-', '*', '/', '%'])? + 1;
    let a = s[..i].trim().parse::<i64>().ok()?;
    let b = s[i + 1..].trim().parse::<i64>().ok()?;
    match s.as_bytes()[i] {
        b'+' => a.checked_add(b),
        b'-' => a.checked_sub(b),
        b'*' => a.checked_mul(b),
        b'/' => a.checked_div(b),
        b'%' => a.checked_rem(b),
        _ => None,
    }
}
#[test]
fn arithmetic_is_data() {
    assert_eq!(calculate(b"12 * -3"), Some(-36));
    assert_eq!(calculate(b"1/0"), None);
    assert_eq!(calculate(b"9223372036854775807+1"), None);
    assert_eq!(calculate(b"1+2; exit"), None);
}
