# 发布说明

## v0.8.1

### 性能

- **冷启动并行加载**：X-ASR 流式模型与定稿模型（SenseVoice/Qwen3 + VAD + 声纹）并行加载，冷启动约 3.98s → 2.89s（约 1.37×）
- 精简采集与识别热路径：capture / tail 共用 `ChunkPipeline`，跨按键复用缓冲，定稿优先于流式草稿解码
- DSP 与转写缓冲复用（`dsp::Scratch`、`TranscribeScratch`），减少逐段分配
- 重采样直接写入实时缓冲，`StreamChunker` 懒压缩，文本后处理增加快速路径
- 新增 `examples/bench.rs`：微基准、长录音分段、流式前处理、真实 X-ASR 连续流式解码与冷启动加载基准；README 增加性能一节

### 内存

- 麦克风环形队列 32s → 8s
- 预览音频窗口 12s → 4.5s
- 预览缓冲池只回收小块，大快照不再长期驻留

### 验证

- `cargo test --lib`：183 passed
- `cargo clippy --all-targets`：无警告
- 关键基准：长录音分段 + DSP 清洗约 21.9 ms/210s（约 9,600× 实时），流式解码约 481 ms/7.3s（约 15.1× 实时）

### 基准环境

- CPU：12th Gen Intel Core i5-12600KF（10 核 16 线程）
- 内存：31.8 GB
- 系统：Windows 11 专业版 10.0.26300（build 26300），x64
- 工具链：`rustc 1.103.0-nightly (528ecff3e 2026-12-30)` / `cargo 1.103.0-nightly`
- 命令：`cargo run --release --example bench`（真实音频读取 `%APPDATA%\local-voice` 下 `long.wav` 210.2s / `sample.wav` 7.3s；数值随机器与后台负载略有波动）

**Full Changelog**: https://github.com/linruohan/local-voice/compare/v0.8.0...v0.8.1
