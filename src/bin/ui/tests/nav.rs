use super::harness;
use cpui_test::Role;

use super::super::*;

#[test]
fn sidebar_and_default_section_render() {
    let harness = harness("nav");
    for section in Section::ALL {
        assert!(
            harness.find(Role::Link, section.label()).is_some(),
            "missing nav item {}",
            section.label()
        );
    }
    assert!(harness.find(Role::Switch, "启用 VAD").is_some());
    assert!(harness.find(Role::Label, "X-ASR · 全本地").is_some());
}

#[test]
fn sections_are_six_without_test_or_about() {
    let harness = harness("nav2");
    for label in ["识别", "按键设置", "个人词库", "语音模板", "声纹", "模型"] {
        assert!(harness.find(Role::Link, label).is_some(), "missing {label}");
    }
    assert!(harness.find(Role::Link, "测试").is_none());
    assert!(harness.find(Role::Link, "关于").is_none());
    assert!(harness.find(Role::Label, "识别结果").is_none());
}
