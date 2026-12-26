use super::{harness, temp_home};
use cpui_test::{Harness, Role, Setup};
use local_voice::config::settings_path;

use super::super::*;

#[test]
fn saving_writes_settings_json() {
    let home = temp_home("save");
    let mut harness = Harness::with(
        Setup::new().size(920, 700),
        VoiceApp::new(home.clone(), None),
    );
    harness.app.settings.models.models_dir = home.join("custom-models").display().to_string();
    harness.app.saved = false;
    harness.frame();
    let text = std::fs::read_to_string(settings_path(&home)).unwrap_or_default();
    assert!(text.contains("hold_key"));
    assert!(text.contains("custom-models"));
}

#[test]
fn voiceprint_switch_persists_without_pressing_save() {
    let home = temp_home("voiceprint-save");
    let mut harness = Harness::with(
        Setup::new().size(920, 700),
        VoiceApp::new(home.clone(), None),
    );
    harness.app.section = Section::Voiceprint;
    harness.frame();
    harness.click(Role::Switch, "启用声纹门控");
    harness.frame();
    let text = std::fs::read_to_string(settings_path(&home)).unwrap_or_default();
    assert!(
        text.contains("\"use_voiceprint\": true"),
        "voiceprint switch was not saved: {text}"
    );
}

#[test]
fn recognition_page_shows_device_and_preview_controls() {
    let mut harness = harness("recog-controls");
    assert!(harness.find(Role::Switch, "显示实时草稿").is_some());
    assert_eq!(harness.app.settings.engine.asr_mode, "streaming");
    harness.app.settings.engine.asr_mode = "offline".to_string();
    harness.app.saved = false;
    harness.frame();
    let text = std::fs::read_to_string(settings_path(&harness.app.home)).unwrap_or_default();
    assert!(text.contains("\"asr_mode\": \"offline\""));
    assert!(harness.find(Role::Button, "刷新设备").is_some());
    assert!(harness.find(Role::Button, "保存设置").is_none());
    assert!(harness.find(Role::Label, "引擎设置").is_some());
    assert!(harness.find(Role::Label, "运行预览").is_some());
}

#[test]
fn sound_cleaning_switch_is_present_and_persists_off() {
    let mut harness = harness("sound-clean");
    assert!(harness.find(Role::Switch, "启用声音优化").is_some());
    assert!(harness.app.settings.engine.sound_clean, "default is on");
    harness.click(Role::Switch, "启用声音优化");
    harness.frame();
    assert!(!harness.app.settings.engine.sound_clean);
    let text = std::fs::read_to_string(settings_path(&harness.app.home)).unwrap_or_default();
    assert!(
        text.contains("\"sound_clean\": false"),
        "sound cleaning switch was not saved: {text}"
    );
}

#[test]
fn adding_a_dictionary_term_persists_it() {
    let home = temp_home("dict");
    let mut harness = Harness::with(
        Setup::new().size(920, 700),
        VoiceApp::new(home.clone(), None),
    );
    harness.app.section = Section::Dictionary;
    harness.frame();
    assert!(harness.find(Role::Switch, "启用选词快捷键").is_some());
    harness.app.learn.new_term = "JSON".to_string();
    harness.app.learn.new_variant = "杰森，jason".to_string();
    harness.click(Role::Button, "添加");
    let saved = Dictionary::load(&Dictionary::path_in(&home));
    assert_eq!(saved.entries.len(), 1);
    assert_eq!(saved.entries[0].term, "JSON");
    assert_eq!(saved.entries[0].variants, vec!["杰森", "jason"]);
}

#[test]
fn correction_overlay_stays_on_the_current_section() {
    let mut harness = harness("f9overlay");
    harness.app.learn.correction = Some(CorrectionTarget {
        hwnd: 0,
        start: 0,
        end: 0,
        native: false,
        original: "杰森".to_string(),
    });
    harness.app.runtime.corrected = "杰森".to_string();
    harness.frame();
    assert_eq!(harness.app.section, Section::Recognition);
    assert!(harness.find(Role::Button, "仅改这次").is_some());
    assert!(harness.find(Role::Button, "改这次并记住").is_some());
    assert!(harness.find(Role::Label, "选区纠错：杰森").is_some());
    harness.app.status = "已停止".to_string();
    harness.frame();
    harness.app.status = "焦点已离开，停止改写已上屏的草稿".to_string();
    harness.frame();
    assert!(harness.find(Role::Label, "已停止").is_some());
}
