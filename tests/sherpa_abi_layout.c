#include <stddef.h>
#include <stdio.h>

#include "c-api.h"

int main(void) {
    printf("recognizer_size %zu\n", sizeof(SherpaOnnxOfflineRecognizerConfig));
    printf("feat_sample_rate %zu\n",
           offsetof(SherpaOnnxOfflineRecognizerConfig, feat_config.sample_rate));
    printf("feat_dim %zu\n",
           offsetof(SherpaOnnxOfflineRecognizerConfig, feat_config.feature_dim));
    printf("tokens %zu\n",
           offsetof(SherpaOnnxOfflineRecognizerConfig, model_config.tokens));
    printf("num_threads %zu\n",
           offsetof(SherpaOnnxOfflineRecognizerConfig, model_config.num_threads));
    printf("debug %zu\n",
           offsetof(SherpaOnnxOfflineRecognizerConfig, model_config.debug));
    printf("provider %zu\n",
           offsetof(SherpaOnnxOfflineRecognizerConfig, model_config.provider));
    printf("sense_model %zu\n",
           offsetof(SherpaOnnxOfflineRecognizerConfig, model_config.sense_voice.model));
    printf("sense_lang %zu\n",
           offsetof(SherpaOnnxOfflineRecognizerConfig, model_config.sense_voice.language));
    printf("sense_itn %zu\n",
           offsetof(SherpaOnnxOfflineRecognizerConfig, model_config.sense_voice.use_itn));
    printf("decoding %zu\n",
           offsetof(SherpaOnnxOfflineRecognizerConfig, decoding_method));

    printf("vad_size %zu\n", sizeof(SherpaOnnxVadModelConfig));
    printf("vad_model %zu\n", offsetof(SherpaOnnxVadModelConfig, silero_vad.model));
    printf("vad_threshold %zu\n",
           offsetof(SherpaOnnxVadModelConfig, silero_vad.threshold));
    printf("vad_min_silence %zu\n",
           offsetof(SherpaOnnxVadModelConfig, silero_vad.min_silence_duration));
    printf("vad_min_speech %zu\n",
           offsetof(SherpaOnnxVadModelConfig, silero_vad.min_speech_duration));
    printf("vad_window %zu\n",
           offsetof(SherpaOnnxVadModelConfig, silero_vad.window_size));
    printf("vad_max_speech %zu\n",
           offsetof(SherpaOnnxVadModelConfig, silero_vad.max_speech_duration));
    printf("vad_sample_rate %zu\n", offsetof(SherpaOnnxVadModelConfig, sample_rate));
    printf("vad_threads %zu\n", offsetof(SherpaOnnxVadModelConfig, num_threads));
    printf("vad_provider %zu\n", offsetof(SherpaOnnxVadModelConfig, provider));
    printf("vad_debug %zu\n", offsetof(SherpaOnnxVadModelConfig, debug));

    printf("speaker_size %zu\n", sizeof(SherpaOnnxSpeakerEmbeddingExtractorConfig));
    printf("speaker_model %zu\n",
           offsetof(SherpaOnnxSpeakerEmbeddingExtractorConfig, model));
    printf("speaker_threads %zu\n",
           offsetof(SherpaOnnxSpeakerEmbeddingExtractorConfig, num_threads));
    printf("speaker_debug %zu\n",
           offsetof(SherpaOnnxSpeakerEmbeddingExtractorConfig, debug));
    printf("speaker_provider %zu\n",
           offsetof(SherpaOnnxSpeakerEmbeddingExtractorConfig, provider));

    printf("segment_size %zu\n", sizeof(SherpaOnnxSpeechSegment));
    printf("segment_samples %zu\n", offsetof(SherpaOnnxSpeechSegment, samples));
    printf("segment_n %zu\n", offsetof(SherpaOnnxSpeechSegment, n));

    printf("result_size %zu\n", sizeof(SherpaOnnxOfflineRecognizerResult));
    printf("result_text %zu\n", offsetof(SherpaOnnxOfflineRecognizerResult, text));
    printf("result_lang %zu\n", offsetof(SherpaOnnxOfflineRecognizerResult, lang));

    printf("online_config_size %zu\n", sizeof(SherpaOnnxOnlineRecognizerConfig));
    printf("online_encoder %zu\n",
           offsetof(SherpaOnnxOnlineRecognizerConfig, model_config.transducer.encoder));
    printf("online_decoder %zu\n",
           offsetof(SherpaOnnxOnlineRecognizerConfig, model_config.transducer.decoder));
    printf("online_joiner %zu\n",
           offsetof(SherpaOnnxOnlineRecognizerConfig, model_config.transducer.joiner));
    printf("online_tokens %zu\n",
           offsetof(SherpaOnnxOnlineRecognizerConfig, model_config.tokens));
    printf("online_threads %zu\n",
           offsetof(SherpaOnnxOnlineRecognizerConfig, model_config.num_threads));
    printf("online_provider %zu\n",
           offsetof(SherpaOnnxOnlineRecognizerConfig, model_config.provider));
    printf("online_debug %zu\n",
           offsetof(SherpaOnnxOnlineRecognizerConfig, model_config.debug));
    printf("online_decoding %zu\n",
           offsetof(SherpaOnnxOnlineRecognizerConfig, decoding_method));
    printf("online_modeling_unit %zu\n",
           offsetof(SherpaOnnxOnlineRecognizerConfig, model_config.modeling_unit));
    printf("online_bpe_vocab %zu\n",
           offsetof(SherpaOnnxOnlineRecognizerConfig, model_config.bpe_vocab));
    printf("online_max_active_paths %zu\n",
           offsetof(SherpaOnnxOnlineRecognizerConfig, max_active_paths));
    printf("online_enable_endpoint %zu\n",
           offsetof(SherpaOnnxOnlineRecognizerConfig, enable_endpoint));
    printf("online_rule1 %zu\n",
           offsetof(SherpaOnnxOnlineRecognizerConfig, rule1_min_trailing_silence));
    printf("online_rule2 %zu\n",
           offsetof(SherpaOnnxOnlineRecognizerConfig, rule2_min_trailing_silence));
    printf("online_rule3 %zu\n",
           offsetof(SherpaOnnxOnlineRecognizerConfig, rule3_min_utterance_length));
    printf("online_hotwords_score %zu\n",
           offsetof(SherpaOnnxOnlineRecognizerConfig, hotwords_score));
    printf("qwen_model_type %zu\n", offsetof(SherpaOnnxOfflineRecognizerConfig, model_config.model_type));
    printf("qwen_conv %zu\n", offsetof(SherpaOnnxOfflineRecognizerConfig, model_config.qwen3_asr.conv_frontend));
    printf("qwen_encoder %zu\n", offsetof(SherpaOnnxOfflineRecognizerConfig, model_config.qwen3_asr.encoder));
    printf("qwen_decoder %zu\n", offsetof(SherpaOnnxOfflineRecognizerConfig, model_config.qwen3_asr.decoder));
    printf("qwen_tokenizer %zu\n", offsetof(SherpaOnnxOfflineRecognizerConfig, model_config.qwen3_asr.tokenizer));
    printf("qwen_max_total_len %zu\n", offsetof(SherpaOnnxOfflineRecognizerConfig, model_config.qwen3_asr.max_total_len));
    printf("qwen_max_new_tokens %zu\n", offsetof(SherpaOnnxOfflineRecognizerConfig, model_config.qwen3_asr.max_new_tokens));
    printf("qwen_temperature %zu\n", offsetof(SherpaOnnxOfflineRecognizerConfig, model_config.qwen3_asr.temperature));
    printf("qwen_top_p %zu\n", offsetof(SherpaOnnxOfflineRecognizerConfig, model_config.qwen3_asr.top_p));
    printf("qwen_seed %zu\n", offsetof(SherpaOnnxOfflineRecognizerConfig, model_config.qwen3_asr.seed));
    printf("qwen_hotwords %zu\n", offsetof(SherpaOnnxOfflineRecognizerConfig, model_config.qwen3_asr.hotwords));    return 0;
}

