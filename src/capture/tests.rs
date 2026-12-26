use super::*;

#[test]
fn ring_roundtrip_and_drops_when_full() {
    let ring = SpscRing::with_capacity(4);
    ring.push_slice(&[1.0, 2.0, 3.0]);
    let mut out = Vec::new();
    ring.pop_into(&mut out);
    assert_eq!(out, vec![1.0, 2.0, 3.0]);
    out.clear();
    ring.pop_into(&mut out);
    assert!(out.is_empty());

    ring.push_slice(&[4.0, 5.0, 6.0, 7.0, 8.0]);
    out.clear();
    ring.pop_into(&mut out);
    assert_eq!(out, vec![4.0, 5.0, 6.0, 7.0]);
    assert_eq!(ring.take_dropped(), 1);
    assert_eq!(ring.take_dropped(), 0);

    ring.push_slice(&[9.0, 10.0, 11.0]);
    out.clear();
    ring.pop_into(&mut out);
    assert_eq!(out, vec![9.0, 10.0, 11.0]);
}
