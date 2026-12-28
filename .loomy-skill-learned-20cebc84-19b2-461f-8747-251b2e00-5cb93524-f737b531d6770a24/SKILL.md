---
name: local-voice 开发与维护
description: 在 local-voice 项目（D:\codehub\local-voice，Rust 本地语音输入应用）中修改代码、修 bug、性能优化、构建测试、提交或分析内存占用时使用。涵盖本机 MSVC 构建环境、声音前级与识别定稿管线约束、纠错词库学习语义、UIPI 提权输入、内存基线和验证/提交/测试约定。
---

# local-voice 项目

## 项目概况
- 全本地语音听写应用：sherpa-onnx + SenseVoice int8（定稿与整段识别）+ X-ASR（流式草稿，仅流式模式加载）+ silero VAD（断句）+ 可选声纹门控；UI 用 cpui / cpui-desktop / cpui-icons 0.4.0 crate（图标取自 IconName 枚举）。
- 代码按目录分模块：src/mic/（listen.rs 采集与 VAD 切段、tail/ 松手尾音、recognize.rs 识别线程、handle.rs 定稿处理、decode.rs 与 stream/ 流式草稿、preview.rs、voicegate.rs、worker.rs、engine.rs、config.rs、consts.rs、session.rs、polish.rs）；src/pipeline/（engine.rs 的 EngineOptions/RecognitionParts、parts.rs 的 transcribe_buffer、transcribe.rs 整段转写、clip.rs、mod.rs 的 VAD 参数与短音频填充）；src/dsp/（声音前级：params/highpass/energy/level）；src/config/（groups/ 扁平 JSON、engine_key.rs 会话重建签名、access.rs 的 language_hint）；src/rewrite/（确定性后处理）；src/long/、src/chunker/、src/audio/（重采样）、src/abi/（sherpa FFI、layout 偏移与断言）、src/models/、src/insert/（上屏、自提权）、src/dictionary/、src/gate/（声纹门控）、src/enroll.rs、src/bin/ui/（设置窗口 + 按键触发的悬浮指示器：45×45、绿色 #22C55E、透明无背景，图标 IconName::Mic 话筒）、src/cli/。
- 数据、模型、配置统一放 %APPDATA%\local-voice（含 dictionary.json、测试录音 sample.wav）；UI 可执行文件是 local-voice-ui.exe（debug / release 各一份）。
- UI 启动建会话前做 ABI 偏移检查：sherpa DLL 结构不匹配时启动即提示且不建会话，属设计行为。

## 构建与验证（本机必读）
- Git Bash 里直接跑 cargo 会 link.exe 失败：先导出 MSVC 环境——PATH 加入 VS BuildTools 18 的 MSVC bin（Hostx64/x64）和 Windows Kits 10.0.26100.0 的 bin/x64，LIB 指向 Windows Kits 10.0.26100.0 的 um/ucrt x64 和 MSVC lib/x64，INCLUDE 指向对应的 ucrt/um/shared 和 MSVC include。当前 MSVC 版本目录是 14.52.37025；VS 升级后版本号路径需相应调整。
- 改动后的验收：cargo fmt --check、cargo test 全绿、cargo clippy --all-targets 新代码不新增告警（仓库原有 too_many_arguments / type_complexity 等告警可保留）；debug 和 release 都要重编（cargo build --release --bins），然后让用户重启应用验证。
- 测试分层：`cargo test` 跑不需要模型的全量测试（含 src/dsp/tests.rs、src/pipeline/tests.rs、src/config/tests.rs、src/mic/handle_tests.rs 的流程状态机、UI 测试）。真实模型测试 `src/mic/flow_tests.rs` 与 `tests/accuracy.rs` 默认 #[ignore]，需设 LV_TEST_HOME 指向应用数据目录（模型 + sample.wav）：`cargo test --lib mic::flow_tests -- --ignored --nocapture`、`cargo test --test accuracy -- --ignored --nocapture`；未设 LV_TEST_HOME 时打印跳过说明并直接通过。新增行为按“无模型单测 +（必要时）忽略的真实模型测试”两层补。
- UI 自提权后进程是管理员权限，会锁住 exe：重编前先结束旧实例，普通权限 taskkill 杀不掉，需用一次提权命令结束，否则 release 构建报「拒绝访问」。

## 声音前级（src/dsp）与语言提示
- 识别前的声音优化参数照搬 Voxt `internal/dsp`：4 阶 Butterworth 80 Hz 高通（开头 20 ms 均值置稳）；按语音帧算整段增益的电平归一（目标 −23 dBFS，最多 +12 dB，放大后底噪不超 −50 dBFS、峰值预算 6 dB；> −12 dBFS 才压低最多 −6 dB；差不到 0.5 dB 不动）；−1 dBFS 峰值限制器（50 ms 释放）。动机：小声和 50/100 Hz 嗡声场景下识别明显变好（sample.wav 压到 −25 dB 时开优化识别正确，关掉掉字）。
- 按住说话路径只清洗送给识别的副本：VAD 断出的段和兜底整段经 RecognitionParts::transcribe_buffer（RecognitionParts.clean，来自 EngineOptions.clean）调 dsp::process_file，声纹门控（gate_allows）和 VAD 看原始音频。这是刻意不照搬 Voxt 的“原始+滤波取并集”——local-voice 用 Silero VAD 本身抗噪，且按住说话时声纹打原始音频。
- 文件转写（pipeline/transcribe.rs 的 Engine::transcribe）不同：在 VAD 和声纹门控之前对整个文件做一次 process_file（整段一个增益），所以文件转写的 VAD 和声纹看的是清洗后的音频（声纹分会随滤波略有变化）。
- 设置开关 `sound_clean`（UI「声音优化」）默认开；旧 settings.json 没有该键时默认开。改清洗时不要把它挪进采集线程，也不要让按住说话路径的 VAD/声纹吃滤波音频。
- 语言提示：「自动」/空等于主语言，中文界面按 `zh` 发（Settings::language_hint）；显式选择透传，未知的不发提示；CLI 默认也走这条。动机：无语言提示时中英混合长句会被整段翻成英文。`auto` 与 `zh` 的 engine_key 相同，切换不重建会话。

## 识别管线架构（改 src/mic/ / src/pipeline/ / src/dsp/ 前必读）
- 推理与音频消费分离：音频线程只做重采样、VAD、缓冲和快照投递；partial 推理在常驻识别线程（recognition_worker），partial 通道只保留最新快照不堆积，收尾用 Finish 消息 + done 信号保证 Final 事件先于 Stopped。不要把任何推理挪回音频线程——这是避免"说话越长推理越慢、音频堆积"正反馈的关键设计。
- 定稿一律由 SenseVoice 出，两种模式一样：流式模式下 X-ASR 只画边说边出的草稿，每段说完（或松键）该段音频由 SenseVoice 重新识别出 Final；X-ASR 没装/加载失败时草稿改用 SenseVoice 预览，不报错挡住使用；非流式只用 SenseVoice（草稿也由它预览），省一份 X-ASR 内存（流式同时加载两个模型，模型约 400 MB，非流式约 230 MB）。X-ASR 的补解码静音定稿逻辑和 conservative_tail /「加长解码静音」设置已删（旧 settings.json 里的 conservative_tail 键仍可解析，但不再序列化）；不要把 X-ASR 草稿当 Final。
- 长篇听写（long_dictation）跨 VAD 段累计在 StreamDecode.committed_final，只在 Begin/Finish/Discard 清空（不要放进段间 reset_utterance），结束时只出一个 Final。
- 词库是热替换：Session 持 `RwLock<Dictionary>`，set_dictionary 直接换入，下一次 partial/出段立即生效，不重载 228MB 模型、状态栏不再闪"正在加载模型…"。会话重建只由设置签名触发（设备/语言/线程数/声纹/严格度/VAD 任一变化），词库刻意排除在签名外——保存词库不要走 reset_session。
- Dictionary::correct 用预编译缓存 CompiledCorrections（pairs 按错法长度降序，ASCII 错法带词边界标志），只在词库内容变化时按 data_version 重建。所有 mutate 入口（add/remove/clear/learn/加载清洗）都会标记失效；Dictionary 的 Clone 是手动实现，副本各自重建缓存。新增修改词库的入口时必须接入失效标记，否则识别路径会用旧缓存。
- 音频缓冲（session_audio 30s、partial_buffer 12s）用 TrimBuffer 惰性压缩：超窗样本先记账、累计满 1 秒量才压缩一次，逻辑窗口语义不变（as_slice 永远是有效窗口）。
- 48k→16k 降采样前置 4 阶 Butterworth 低通（两级 biquad）抗混叠，改动重采样时不要退回纯线性插值。
- 节奏参数：partial 每 450ms 推理一次；松键后尾音补采按 VAD `detected()` 判断（关闭 VAD 时按能量阈值），静音 240ms 即结束、硬上限 1.2s——不要退回「每来一块音频就续期」，否则静音也把截止时间往后推，松键后固定白等满上限才出字；相邻 VAD 出段间隔 ≤0.5s 视为同一句话，声纹门控用放宽的 continue_threshold。识别线程优先处理 segment/Finish，Finish 时清空通道里残留的旧 partial 快照，避免过期预览闪过。
- 短语音（单字/短词）三条保护：有效语音不足 1.0 秒（20ms 能量帧计，静音填充不算数）时跳过声纹门控——3dspeaker 对 1 秒以内语音打分过低，会把本人说的 "hi"/"hello"/"claude" 整段当「声纹不匹配」拒掉；录音短于 4 秒时跳过 VAD 切分、整段音频直接识别（VAD 切出来的片段太紧，SenseVoice 会退化）；仍出现的 <1 秒孤立片段在 ASR 前补 0.2s 前导 + 0.5s 尾随静音，长片段零拷贝借用。
- 整段回退识别的判定用音频线程本轮局部标志（是否发过 VAD 段），发过就不再回退，同一段音频不会被转写两次；不要用识别线程的 emitted 计数判断——segment 还在队列里时计数仍为 0，会同时走回退造成重复输入。
- "启用 VAD"开关真实生效：关闭后松开按键一次性识别整段（最长 30 秒）。麦克风流错误会中断本次录音并提示"麦克风流错误"，下次按键自动重新枚举设备（热插拔恢复路径）。识别历史保留最近 4000 字符、学习 diff 输入限 1200 字符，防止全文 LCS 膨胀，均属有意设计。

## 纠错词库与学习（业务约定）
- 错法（variants）按逗号、顿号、分号、句点拆分存储，旧词库加载时自动清洗脏数据，去重不区分大小写；添加纠错应能修改已添加的条目。
- 学习框里手改的纠偏文本不能被新识别结果覆盖（新句子追加，不整框重置）。纠偏框改动停顿 2 秒后自动学习进词库，提示与手动按钮一致——新差别报"已自动学习 X→Y"，已学过的报"词库已记录过"（不是失败），只改标点则静默同步不弹提示。
- 词边界保护只认 ASCII 词符 [A-Za-z0-9_]：SenseVoice 输出中英紧贴无空格（如"这是一个jason文件"），汉字不算词字符，否则紧贴的 ASCII 错法会被保护规则跳过、不替换。此 bug 已修复并有回归测试 corrects_english_glued_to_cjk，改动纠错匹配时勿退回 is_alphanumeric。

## 输入到光标（UIPI / 提权）
- 用户要求「所有有输入的地方都可以输入」，包括管理员终端、管理员 IDE 等提权窗口。Windows UIPI 会静默丢弃低权限进程注入到提权窗口的 SendInput（不报错、无日志，字就是不出现）。
- 方案是运行时自提权：UI `main()` 启动时若未提权，用 ShellExecuteW `runas` 重启自己，成功则原进程退出；UAC 被拒就继续以普通权限运行（本机实测 UAC 免提示，可静默提权）。非提权运行时，Final 前检查前台窗口进程是否提权，是则状态栏提示「目标窗口以管理员身份运行，请在托盘菜单选择「以管理员身份重启」」；托盘菜单提供「以管理员身份重启」兜底，重启前先释放 SingleInstance 单例。权限探测用 OpenProcessToken + TokenElevation。
- 不要改用嵌入 requireAdministrator manifest：cargo test 的 UI 测试 exe 也会被要求管理员（os error 740）；直接链接还踩坑——SDK 的 mt.exe 不在 PATH 报 LNK1158，与链接器默认 asInvoker manifest 冲突 LNK1327。
- 改这块时同步 README 里的 UIPI 说明。

## 内存基线（按设计常驻，非泄漏）
- 此前实测工作集约 420MB 属正常水位（SenseVoice 单模型链路）：SenseVoice int8 权重约 228MB 常驻 + 声纹模型约 27MB（启用声纹门控时）+ silero VAD 0.6MB + ORT/sherpa DLL 约 20MB；ORT arena 在识别时继续增长；音频缓冲有 30s/12s 上限（约 2MB）。流式模式同时加载 X-ASR 与 SenseVoice（模型约 400MB，非流式约 230MB），常驻会更高；想省内存可切非流式，定稿质量相同。降内存选项：跑 release 版、关闭声纹门控（省约 30MB）；大幅下降需实现"空闲自动卸载模型"（未实现，代价是下次按键重新加载几秒）。

## 提交约定
用户说"提交"时，按仓库一贯的英文 conventional 风格提交当前全部改动（fix: / feat: / test: / ci:，可带 scope 如 (ui)、(mic)），正文用要点列出各项改动。