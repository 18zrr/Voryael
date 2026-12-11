//! Exercise the same bounded HCI command/event decoder used by xHCI.
#[path = "../../../kernel/src/xhci/bluetooth/discovery.rs"]
mod discovery;
use discovery::Discovery;

const VERSION: [u8; 14] = [14, 12, 1, 1, 16, 0, 9, 0, 0, 9, 2, 0, 0, 0];

#[test]
fn passive_scan_requires_user_request_and_matching_completions() {
    let mut d = Discovery::new();
    assert_eq!(d.next_command(1), Some((0x1001, &[][..])));
    d.event(&VERSION, 2);
    assert!(d.can_scan() && d.next_command(5000).is_none());
    d.request().unwrap();
    for op in [0x0c01u16, 0x2001, 0x2041, 0x2042] {
        let (actual, params) = d.next_command(5001).unwrap();
        assert_eq!(actual, op);
        if op == 0x2041 {
            assert_eq!(params[3], 0);
        }
        if op == 0x2042 {
            assert_eq!(params, &[1, 1, 0xf4, 1, 0, 0]);
        }
        assert!(d.next_command(5002).is_none());
        d.event(&[14, 4, 1, op as u8, (op >> 8) as u8, 0], 5003);
    }
    let mut report = vec![0x3e, 26, 0x0d, 1];
    report.resize(28, 0);
    report[27] = 1; // claimed data length overflows this report
    d.event(&report, 5004);
    assert_eq!(d.reports, 0);
    report[27] = 0;
    d.event(&report, 5005);
    assert_eq!(d.reports, 1);
    assert!(d.request().is_err());
    d.event(&[0x3e, 1, 0x11], 5503);
    d.request().unwrap();
    assert_eq!(d.reports, 0);
}

#[test]
fn refuse_unmatched_failed_truncated_and_expired_commands() {
    for response in [&VERSION[..6], &[14, 4, 1, 1, 16, 1], &[14, 4, 1, 2, 16, 0]] {
        let mut d = Discovery::new();
        d.next_command(0).unwrap();
        d.event(response, 1);
        assert!(d.next_command(201).is_none() && d.request().is_err());
        assert_eq!(d.status(), "HCI unavailable");
    }
}
