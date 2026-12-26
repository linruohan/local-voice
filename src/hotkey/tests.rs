use super::*;

#[test]
fn parses_common_keys() {
    assert_eq!(KeySpec::parse("F8").unwrap().code, 0x77);
    assert_eq!(KeySpec::parse("f12").unwrap().code, 0x7B);
    assert_eq!(KeySpec::parse("RightCtrl").unwrap().code, 0xA3);
    assert_eq!(KeySpec::parse("a").unwrap().code, 'A' as u32);
    assert_eq!(KeySpec::parse("Mouse5").unwrap().code, 0x06);
    assert_eq!(KeySpec::parse("mouse4").unwrap().label(), "Mouse4");
    assert!(KeySpec::parse("HyperKey").is_err());
}

#[test]
fn default_key_is_f8() {
    assert_eq!(KeySpec::default().label(), "F8");
}
