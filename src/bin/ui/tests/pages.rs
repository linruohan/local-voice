use super::{harness, temp_home};
use cpui_test::{Harness, Role, Setup};
use local_voice::config::settings_path;

use super::super::*;

#[test]
fn models_show_error_state_and_verify_detail() {
    let mut harness = harness("modelstate");
    harness.app.section = Section::Models;
    harness.frame();
    let missing = harness
        .all(Role::Label)
        .iter()
        .filter(|element| element.name() == Some("缺失"))
        .count();
    assert!(missing >= 1, "expected at least one missing badge");
    harness.app.verify_models();
    for _ in 0..80 {
        harness.frame();
        if !harness.app.verifying() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    assert!(harness
        .app
        .jobs
        .model_problem
        .as_deref()
        .unwrap_or("")
        .contains("模型不完整"));
}

#[test]
fn models_offer_a_verify_button() {
    let mut harness = harness("verify");
    harness.app.section = Section::Models;
    harness.frame();
    assert!(harness.find(Role::Button, "检测模型").is_some());
}

#[test]
fn dictation_is_key_only_and_no_microphone_nav() {
    let harness = harness("controls");
    assert!(harness.find(Role::Button, "开始听写").is_none());
    assert!(harness.find(Role::Link, "麦克风").is_none());
}

#[test]
fn dictionary_lists_terms_with_comma_separated_variants() {
    let home = temp_home("commas");
    let mut harness = Harness::with(
        Setup::new().size(920, 700),
        VoiceApp::new(home.clone(), None),
    );
    harness.app.dictionary.add_variant("JSON", "杰森");
    harness.app.dictionary.add_variant("JSON", "杰生");
    harness.app.rebuild_dictionary_rows();
    harness.app.section = Section::Dictionary;
    harness.frame();
    assert!(harness.find(Role::Label, "杰森，杰生").is_some());
}

#[test]
fn voiceprint_shows_the_reading_passages() {
    let mut harness = harness("passages");
    harness.app.section = Section::Voiceprint;
    harness.frame();
    assert!(harness.find(Role::Label, PASSAGES[0]).is_some());
    assert!(harness.find(Role::Label, "第 1 / 3 段").is_some());
}

#[test]
fn settings_persist_without_pressing_save() {
    let home = temp_home("autosave");
    let mut harness = Harness::with(
        Setup::new().size(920, 700),
        VoiceApp::new(home.clone(), None),
    );
    harness.app.settings.engine.threads = 3;
    harness.app.saved = false;
    harness.frame();
    let text = std::fs::read_to_string(settings_path(&home)).unwrap_or_default();
    assert!(text.contains("\"threads\": 3"));
}

#[test]
fn sidebar_sits_at_the_top_of_the_window() {
    let harness = harness("align");
    let link = harness.find(Role::Link, "识别").expect("navigation item");
    let rect = link.rect();
    assert!(rect.y < 80.0, "sidebar starts too low: y={}", rect.y);
    assert!(rect.x < 200.0, "sidebar is not on the left: x={}", rect.x);
}

#[test]
fn switching_section_shows_dictionary() {
    let mut harness = harness("switch");
    harness.app.section = Section::Dictionary;
    harness.frame();
    assert!(harness.find(Role::Button, "添加").is_some());
    assert!(harness.find(Role::Switch, "启用纠偏").is_some());
    assert!(harness.find(Role::Label, "词库管理").is_some());
    assert!(harness.find(Role::Label, "学习与纠错").is_some());
    assert!(harness.find(Role::Label, "试句").is_some());
    assert!(harness.find(Role::Label, "文本替换").is_some());
    assert!(harness.find(Role::Label, "词条").is_some());
    assert!(harness.find(Role::Button, "试句预览").is_some());
    assert!(harness.find(Role::Button, "学习这处修改").is_some());
}

#[test]
fn snippets_page_splits_add_and_list() {
    let mut harness = harness("snippets");
    harness.app.section = Section::Snippets;
    harness.frame();
    assert!(harness.find(Role::Label, "添加模板").is_some());
    assert!(harness.find(Role::Label, "已有模板").is_some());
    assert!(harness.find(Role::Button, "添加模板").is_some());
}

#[test]
fn voiceprint_section_explains_enrollment() {
    let mut harness = harness("voiceprint");
    harness.app.section = Section::Voiceprint;
    harness.frame();
    assert!(harness.find(Role::Button, "生成并保存声纹").is_some());
    assert!(harness.find(Role::Label, "声纹门控").is_some());
    assert!(harness.find(Role::Label, "朗读录音").is_some());
    let record_buttons = harness
        .all(Role::Button)
        .iter()
        .filter(|element| element.name() == Some("开始朗读"))
        .count();
    assert_eq!(record_buttons, 3);
}

#[test]
fn models_section_offers_download() {
    let mut harness = harness("models");
    harness.app.section = Section::Models;
    harness.frame();
    let has_model_download = harness.all(Role::Button).iter().any(|element| {
        element
            .name()
            .map(|name| name.starts_with("下载") || name.starts_with("继续下载"))
            .unwrap_or(false)
    });
    assert!(has_model_download, "per-model download button is shown");
    assert!(harness.find(Role::Button, "从目录导入").is_some());
    assert!(harness.find(Role::Label, "模型下载与选择").is_some());
    assert!(harness.find(Role::Label, "模型目录与导入").is_some());
    assert!(harness.find(Role::TextInput, "模型目录").is_some());
    assert!(harness.find(Role::TextInput, "导入目录").is_some());
}

#[test]
fn trigger_mode_and_cursor_output_are_configured() {
    let home = temp_home("trigger");
    let mut harness = Harness::with(
        Setup::new().size(920, 700),
        VoiceApp::new(home.clone(), None),
    );
    harness.app.section = Section::HoldKey;
    harness.frame();
    assert!(harness.find(Role::Switch, "按键触发听写").is_some());
    assert!(harness.find(Role::Switch, "输入到光标位置").is_some());
    assert!(harness.find(Role::Switch, "按停顿切段").is_some());
    assert!(harness.find(Role::Label, "听写行为").is_some());
    assert!(harness.find(Role::Label, "输入与提示").is_some());
    harness.app.settings.keys.trigger_mode = "toggle".to_string();
    harness.app.saved = false;
    harness.frame();
    let text = std::fs::read_to_string(settings_path(&home)).unwrap_or_default();
    assert!(text.contains("\"trigger_mode\": \"toggle\""));
    assert!(text.contains("\"type_at_cursor\": true"));
}

#[test]
fn deleting_a_model_while_recording_waits_until_capture_ends() {
    use local_voice::models::{asset, Role};
    let mut harness = harness("defer-delete");
    for role in [Role::AsrModel, Role::AsrTokens] {
        let path = harness.app.jobs.store.path(asset(role));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"x").unwrap();
    }
    let model_path = harness.app.jobs.store.path(asset(Role::AsrModel));
    assert!(model_path.is_file());

    harness.app.runtime.recording = true;
    harness.app.delete_catalog_model("sensevoice");
    harness.frame();
    assert!(model_path.is_file(), "model stays while recording");
    assert_eq!(
        harness.app.jobs.pending_deletes,
        vec!["sensevoice".to_string()]
    );

    harness.app.runtime.recording = false;
    harness.app.flush_pending_model_deletes();
    harness.frame();
    assert!(!model_path.exists(), "model is removed after recording");
    assert!(harness.app.jobs.pending_deletes.is_empty());
    assert!(harness
        .app
        .jobs
        .models
        .iter()
        .any(|(file, installed, _)| *file == "sensevoice-small-int8.onnx" && !*installed));
}

#[test]
fn pending_model_delete_survives_restart_and_finishes() {
    use local_voice::config::{settings_path, Settings};
    use local_voice::models::{asset, Role};
    let home = temp_home("pending-restart");
    let mut harness = Harness::with(
        Setup::new().size(920, 700),
        VoiceApp::new(home.clone(), None),
    );
    let model_path = harness.app.jobs.store.path(asset(Role::AsrModel));
    std::fs::create_dir_all(model_path.parent().unwrap()).unwrap();
    std::fs::write(&model_path, b"x").unwrap();

    harness.app.runtime.recording = true;
    harness.app.delete_catalog_model("sensevoice");
    harness.app.saved = false;
    harness.frame();
    assert!(
        settings_path(&home).is_file(),
        "settings.json saved while recording"
    );
    let saved = Settings::load(&settings_path(&home));
    assert_eq!(saved.models.pending_deletes, vec!["sensevoice".to_string()]);
    assert!(model_path.is_file());

    // Restart: the new app picks the queue up from settings and finishes it.
    let mut restarted = Harness::with(
        Setup::new().size(920, 700),
        VoiceApp::new(home.clone(), None),
    );
    assert_eq!(
        restarted.app.jobs.pending_deletes,
        vec!["sensevoice".to_string()]
    );
    restarted.app.flush_pending_model_deletes();
    restarted.frame();
    assert!(!model_path.exists());
    let saved = Settings::load(&settings_path(&home));
    assert!(saved.models.pending_deletes.is_empty());
}
