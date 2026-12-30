use super::super::*;

#[test]
fn loads_shared_runtime_when_libs_are_present() {
    let Ok(dir) = resolve_lib_dir(None) else {
        return;
    };
    let sherpa = Sherpa::shared(&dir).expect("sherpa runtime");
    let version = sherpa.version();
    assert!(
        version.starts_with("1.13."),
        "unexpected sherpa version {version}"
    );
}

#[test]
fn xasr_streams_sample_when_models_are_installed() {
    let Ok(dir) = resolve_lib_dir(None) else {
        return;
    };
    let Ok(store) = crate::models::Store::resolve(None) else {
        return;
    };
    if !store.ready_for_streaming() {
        return;
    }
    let sample = store.home().join("sample.wav");
    if !sample.is_file() {
        return;
    }
    let sherpa = Sherpa::shared(&dir).expect("sherpa runtime");
    let encoder = store.require(crate::models::Role::StreamEncoder).unwrap();
    let decoder = store.require(crate::models::Role::StreamDecoder).unwrap();
    let joiner = store.require(crate::models::Role::StreamJoiner).unwrap();
    let tokens = store.require(crate::models::Role::StreamTokens).unwrap();
    let model = crate::abi::OnlineModel {
        encoder: &encoder,
        decoder: &decoder,
        joiner: &joiner,
        tokens: &tokens,
    };
    let recognizer = OnlineRecognizer::new(&sherpa, &model, 2).expect("x-asr recognizer");
    let stream = recognizer.create_stream().expect("x-asr stream");
    let clip = crate::audio::read_wav(&sample).expect("sample wav");
    let samples = crate::audio::to_target_rate(clip);
    let mut partials = 0usize;
    let mut last = String::new();
    for chunk in samples.chunks(3_200) {
        stream.accept(chunk, SAMPLE_RATE);
        stream.decode_ready();
        let text = stream.text();
        if !text.is_empty() && text != last {
            partials += 1;
            last = text;
        }
    }
    let tail = vec![0.0f32; 8_000];
    stream.accept(&tail, SAMPLE_RATE);
    stream.finish();
    let final_text = stream.text();
    assert!(partials >= 2, "expected incremental drafts, got {partials}");
    assert!(
        final_text.contains("今天天气不错"),
        "unexpected X-ASR text: {final_text}"
    );
}

#[test]
fn xasr_hotword_stream_decodes_sample_when_bpe_is_installed() {
    let Ok(dir) = resolve_lib_dir(None) else {
        return;
    };
    let Ok(store) = crate::models::Store::resolve(None) else {
        return;
    };
    if !store.ready_for_hotwords() {
        return;
    }
    let sample = store.home().join("sample.wav");
    if !sample.is_file() {
        return;
    }
    let vocab = store
        .ensure_bpe_vocab()
        .expect("bpe vocab")
        .expect("bpe vocab path");
    let sherpa = Sherpa::shared(&dir).expect("sherpa runtime");
    let encoder = store.require(crate::models::Role::StreamEncoder).unwrap();
    let decoder = store.require(crate::models::Role::StreamDecoder).unwrap();
    let joiner = store.require(crate::models::Role::StreamJoiner).unwrap();
    let tokens = store.require(crate::models::Role::StreamTokens).unwrap();
    let model = crate::abi::OnlineModel {
        encoder: &encoder,
        decoder: &decoder,
        joiner: &joiner,
        tokens: &tokens,
    };
    let recognizer = OnlineRecognizer::with_hotwords(&sherpa, &model, 2, Some(&vocab), 1.5)
        .expect("x-asr hotword recognizer");
    let stream = recognizer
        .create_stream_with_hotwords(&crate::letters::hotwords(&[]))
        .expect("x-asr hotword stream");
    let clip = crate::audio::read_wav(&sample).expect("sample wav");
    let samples = crate::audio::to_target_rate(clip);
    for chunk in samples.chunks(3_200) {
        stream.accept(chunk, SAMPLE_RATE);
        stream.decode_ready();
    }
    let tail = vec![0.0f32; 8_000];
    stream.accept(&tail, SAMPLE_RATE);
    stream.finish();
    let final_text = stream.text();
    assert!(
        final_text.contains("今天天气不错"),
        "unexpected hotword X-ASR text: {final_text}"
    );
}
