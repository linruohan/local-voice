# local-voice

把 Cindy 客户端里的「本地语音输入」离线识别链路，用 Rust 独立重写了一遍，并把听写链路对齐到 Voxt 的本地识别流程（识别前的声音前级；不接 LLM 整理）。按住说话时 **X-ASR 480ms 流式草稿**边说边刷新，**定稿由离线模型重新识别**：本地模式可选 **sensevoice**（SenseVoice-small int8，默认）或 **qwen3-0.6b**（Qwen3-ASR 0.6B int8）；所选模型被关闭或文件不可用时自动回退到另一个。非流式不加载 X-ASR，只用定稿模型预览；流式模式下若关掉「显示实时草稿」、也没开长篇听写和「停顿时预整理」，同样不加载 X-ASR。可选 silero VAD 断句和 3D-Speaker 声纹门控，推理后端是 sherpa-onnx（onnxruntime，CPU）。全部本地运行，不联网、不上传音频。

```
按住说话（默认）
麦克风 → 重采样到 16 kHz、单声道 → X-ASR 480ms 流式草稿（只做预览）
                              → VAD 断句或松开 → 每段声音优化：80 Hz 高通 → 语音电平归一（目标 -23 dBFS，最多 +12 dB）→ -1 dBFS 限制器
                              → SenseVoice-small (int8) 逐段识别 → 定稿

文件转写 / 非流式
WAV / 麦克风 → 重采样到 16 kHz、单声道 → 声音优化（整段一个增益）
            → silero VAD 断句 (threshold 0.5 / 0.25s 静音 / 0.25s 最短语音 / 最长 20s)
            → 3D-Speaker campplus 声纹比对（可选，低于阈值整段丢弃）
            → 长音频切窗：28s 窗口，在窗尾 10s 内取 0.2s 能量最低处切开
            → SenseVoice-small (int8) 离线识别，CPU 多线程

两条路径之后
清理 <|zh|><|NEUTRAL|> 之类标签 → 中英混排拼接 → 确定性后处理 → 输出
```

- **草稿只是预览**：麦克风音频按块送进 online recognizer，草稿边说边刷新；定稿总是用 SenseVoice 对每一段音频重新识别。X-ASR 未安装或加载失败时草稿改用 SenseVoice 预览，定稿不变。模型仍驻留时默认保持麦克风，并留下按下前约 400 毫秒音频，减少句首被设备打开延迟吃掉。
- **声音优化**（设置页「声音优化」，默认开，参数与 Voxt 的 `internal/dsp` 一致）：4 阶 Butterworth 80 Hz 高通（去掉 50/100 Hz 嗡声和直流，起步用开头 20 ms 均值把滤波器置稳，不打出瞬态）；再按语音帧电平算一个整段增益——目标 −23 dBFS，最多 +12 dB，放大后底噪不超过 −50 dBFS、峰值最多让限制器压 6 dB，说话太响（超过 −12 dBFS）才压低、最多 −6 dB，不到 0.5 dB 不动；最后是 −1 dBFS 峰值限制器（50 ms 释放）。增益按整段只算一次，不会抽吸；声纹门控和 VAD 仍看原始音频，处理的只是送给识别器的那份副本（按住说话逐段、文件转写整段）。
- **语言提示**默认「自动」= 主语言：中文界面按 `zh` 发给识别器，说外语时在设置里选对应语言。
- **热词**：装好 `bpe.model` 后，流式草稿的解码改走 modified beam search，并把术语表、个人词库、候选别名和额外缩写作为本场热词送进当前这条流。热词加分可在识别页调整。若当前是原生 Edit / Rich Edit，还会把光标附近已经出现的词库词、以及「秦海洋老师」这类称呼提前，离光标更近的词排在前面；代码编辑器里再补上词库中的英文术语。每场最多 24 个热词。密码框不会读取。词库还会在识别后做确定性纠偏（详见「个人词库与错词纠偏」）。
- **确定性后处理**：合并拆开的字母、把口语数字收成阿拉伯数字、按个人词库纠偏、收紧中文标点旁的空格。可额外合并未知的大写拼读。实时草稿若以拆开的字母结尾，会先保持原样，等后面还有字或定稿后再合并，避免 `M A` 还没说完就被收成 `MA`。把 `H T M L` 改成 `HTML` 这类拼读修正不会写进词库。带空格的分隔错法（如 ` 杠 ` → `-`）只在英文字母或数字之间生效。中文定稿若结尾没有标点，会补上句号。
- **内存**：流式模式会同时加载 X-ASR 和定稿模型（SenseVoice 约 400 MB；Qwen3-ASR 0.6B 另加约 940 MB）；非流式（或流式但关掉实时草稿、不用长篇听写和停顿时预整理）只加载定稿模型（SenseVoice 约 230 MB，Qwen3-ASR 约 940 MB）。定稿模型可选 `sensevoice` 或 `qwen3-0.6b`，关闭或缺失时自动回退到另一个。

## 与 Cindy 实现的对应关系

| 环节 | Cindy 里的实现 | 本项目 |
| --- | --- | --- |
| 推理后端 | `resources/app.asar.unpacked/.../sherpa-onnx-win-x64`（sherpa-onnx 1.13.8 + onnxruntime） | 运行时用 `libloading` 加载同一套 C API DLL |
| ASR 配置 | `.vite/build/localAsrWorker.js`：`OfflineRecognizer` + `senseVoice`、16 kHz/80 维、`use_itn=1`、CPU、线程 `min(4, 核数)` | `src/abi/` + `src/pipeline/`，参数逐项对齐 |
| 长音频切分 | worker 里 28s 窗口、窗尾 10s 内找能量最低切点 | `src/chunker/mod.rs` |
| 文本拼接 | 中日韩字符之间不补空格，其余补空格 | `src/chunker/join.rs::join_pieces` |
| 标签清理 | `/\<\|[^|>]+\|>/g` + 压缩空白 | `src/chunker/join.rs::clean_text` |
| VAD / 声纹 | `speakerGateWorker.js`：silero VAD + `SpeakerEmbeddingExtractor`(campplus)，阈值 0.5/0.4，严格度 relaxed 0.42/0.32、strict 0.55/0.45 | `src/abi/vad/` + `src/gate/` |
| 声纹录入 | 3 段、每段 ≥2s、≤30s、自一致度 ≥0.6 | `src/gate/speech.rs::build_enrollment` |
| 模型文件 | `%APPDATA%\Cindy\voice-models\`，按 sha256 命名 + `.verified` 标记 | `src/models/`，按模型分目录（`sensevoice/`、`qwen3/`、`qwen3/tokenizer/`、`x-asr/`、`vad/`、`speaker/`，缓存放 `cache/`），同名同 sha256 |

Cindy 用 Electron utility process 跑推理以避免阻塞 UI。本项目把识别放进独立线程：采集线程做重采样和 VAD，识别线程跑定稿模型识别（`sensevoice` 或 `qwen3-0.6b`，流式模式下流式草稿也在同一线程），CLI 与桌面共用 `Session`。

## 与 Voxt 本地链路的对齐

对照 `D:\codehub\sglang-omni\Voxt`（SGLang-Omni 团队的 macOS 语音输入应用）的本地识别链路：用户实际跑的是 Voxt + SenseVoice small、关掉语言模型整理，所以默认对齐的是这一档——定稿默认 SenseVoice，也可切到 Qwen3-ASR 0.6B；流程和声音前级照 Voxt 来，不引入 LLM 整理层，全部本地离线。

| 环节 | Voxt（本地、关掉整理） | 本项目 | 说明 |
| --- | --- | --- | --- |
| 定稿模型 | 推荐 Qwen3-ASR 0.6B / 1.7B 本地运行；用户这档设成了 SenseVoice small | 可选 SenseVoice-small int8（默认）或 Qwen3-ASR 0.6B int8，关闭/缺失自动回退 | 两种定稿模型均离线可用 |
| 识别前的声音前级 | `internal/dsp`：80 Hz 4 阶 Butterworth 高通、语音电平增益（目标 −23 dBFS、最多 +12 dB、底噪 −50 dBFS 封顶、峰值预算 6 dB）、−1 dBFS 限制器 | `src/dsp`，参数逐项照抄，开关为设置项「声音优化」 | 只处理送给识别器的那份副本；声纹门控与 VAD 仍读原始音频 |
| 草稿与定稿分开 | 实时预览走流式模型，停止时取消实时会话，用整段录音重跑 Final | X-ASR 480ms 只出草稿；每段 / 整段由所选定稿模型（sensevoice / qwen3-0.6b）重新识别出 Final | 流式模式不再拿 X-ASR 的流文本定稿 |
| 语言提示 | 主语言始终作为提示发（中文界面就是 `zh`）；不发提示时 104 秒中英混合长句被整段翻成英文（其评测 60.5% → 2.9%） | 语言「自动」= 主语言 `zh`，CLI 默认同 | 说外语时在识别页选对应语言 |
| 词库进识别 | 词典词条作为 context 进 Qwen3（1.7B 500 条、0.6B 30 条），并做回显防护 | SenseVoice 不吃 context：词库走 X-ASR 热词（24 条）+ 识别后确定性纠偏 + 改字学习 | 模型能力差异，不改 |
| VAD | 能量型 VAD 听滤波后的音频，原始与滤波结果取并集 | silero VAD 直接听原始音频 | Silero 本身抗噪；并集是给能量 VAD 补的 |
| 长听写 | 边说边分段识别，松键只识别尾巴 | 停顿分段识别后攒起来，整轮结束后一次给出一个 Final | 分段思路一致，输出时机沿用原来的 |
| LLM 整理层 | 2.1 起只接远端 OpenAI 兼容服务（清理口头语、改口、标点、数字等） | 不做 | 保持全离线、不联网 |

已接入 Qwen3-ASR 0.6B int8 作为可选定稿模型（模型 id `qwen3-0.6b`），与 `sensevoice` 都设为本地可选模型；两个都启用时按首选使用，关闭或缺失自动回退另一个。更大的 Qwen3-ASR 1.7B 未引入。

相关设置项（`settings.json`）：

- `language`：`"auto"`（默认）= 主语言提示 `zh`；`zh` / `en` / `ja` / `ko` / `yue` 直接透传；其它未知值不发提示。
- `asr_mode`：`streaming`（默认，加载 X-ASR + 定稿模型，X-ASR 只画草稿）/ `offline`（不加载 X-ASR，草稿也由定稿模型预览）。`streaming` 下若 `live_preview` 关掉且 `long_dictation`、`pause_precompute` 都没开，没有人读草稿，会话也不加载 X-ASR，模型检查不再要求它的文件。
- `asr_model`：定稿模型，`"sensevoice"`（默认）或 `"qwen3-0.6b"`。
- `disabled_models`：关闭的模型 id（`sensevoice` / `qwen3-0.6b` / `x-asr`）；被关闭或缺失的定稿模型自动回退到另一个。
- `pending_deletes`：录音中确认删除的模型队列，持久化在 settings 中，重启后继续删除。
- `sound_clean`：声音优化开关，默认 `true`；旧版本写下的 `settings.json` 缺这个键时按 `true` 处理。
- 已删掉 `conservative_tail`（「保守尾音 / 加长解码静音」）：只有 X-ASR 定稿才需要它，现在用不上了。旧配置里还留着也能照常读取。

## 快速开始

需要 Rust 1.89+ 和 Windows x64（其它平台换对应 sherpa-onnx 动态库即可）。

```powershell
# 1. 取 sherpa-onnx 1.13.8 官方 Windows 动态库到 .\libs
powershell -ExecutionPolicy Bypass -File scripts\fetch-sherpa.ps1

# 2. 取模型（两种方式任选）
#    a) 从已装好的 Cindy 里按校验和导入，最省流量
cargo run -- models import "$env:APPDATA\Cindy\voice-models"
#    b) 从自己的镜像下载（目录结构 <base>/voice-models/<sha256>.<ext>）
$env:LOCAL_VOICE_CDN = "https://example.com/cindy-assets"
cargo run -- models download

# 3. 自检
cargo run -- doctor
```

`doctor` 会打印动态库路径、sherpa-onnx 版本、ABI 校验、四个模型的安装状态。

## 命令

```text
local-voice doctor [--json]
local-voice models status|verify|import <dir>
local-voice models install-zip <zip>          # 解压模型 zip 到对应目录并校验
local-voice models download-zip [--base-url <url>] [--model sensevoice|qwen3-0.6b|x-asr|silero-vad|speaker]
local-voice models download [--source cdn|hf] [--base-url <url>] [--model sensevoice|qwen3-0.6b|x-asr|vad]
local-voice models search <query> [--limit N]
local-voice models files <repo>
local-voice models pull <repo> <file> [--sha256 <hash>]
local-voice dict list|clear
local-voice dict add <term> [--variant <wrong>]...
local-voice dict alias <term> <alias>
local-voice dict forget <wrong>
local-voice dict remove <term>
local-voice dict learn "<heard>" "<corrected>"
local-voice dict correct "<text>"
local-voice dict export <path>
local-voice dict import <path>
local-voice transcribe <wav> [--language auto|zh|en|ja|ko|yue] [--json] [--no-vad] [--no-dict]
                           [--voiceprint <json>] [--strictness relaxed|standard|strict]
local-voice enroll --out <json> <clip1.wav> <clip2.wav> <clip3.wav>
local-voice mic [--device <name>] [--voiceprint <json>] [--strictness ...] [--hold-key F8] [--trigger hold|toggle]
local-voice chunk <wav>
```

全局参数：`--home <dir>`（默认 `%APPDATA%\local-voice`，也就是 `C:\Users\<你>\AppData\Roaming\local-voice`，模型、配置、词库、声纹、日志都在这里）、`--models-dir <dir>`（覆盖模型目录）、`--lib-dir <dir>`（默认 `./libs`，也认 `SHERPA_ONNX_LIB_DIR`）。

`transcribe` 和 `mic` 不传 `--language` 时用 `settings.json` 里的语言：「自动」按主语言提示 `zh` 发（和桌面版一致），不会交给模型自己猜。

`transcribe --json` 输出逐段结果，带每段的起止时间、语言、声纹分和被丢弃的秒数：

```json
{
  "text": "今天天气不错。我们下午3点开会。记得带上笔记本、电脑。",
  "duration": 7.252,
  "segments": [
    { "start": 0.166, "end": 1.606, "text": "今天天气不错。", "lang": "zh", "speaker_score": null, "rejected": false }
  ],
  "rejected_seconds": 0.0
}
```

`mic` 是按住说话：X-ASR 边说边出草稿；VAD 断句或松开按键后，每段音频做完声音优化由 SenseVoice 识别并定稿（每段一个 Final；长篇听写则整轮结束后一次给出）。整段话太短、VAD 没凑出整句时，用这一段全部音频兜底，同样走 SenseVoice。X-ASR 未安装时草稿改用 SenseVoice 预览。可用设置关掉草稿。CLI 的 `mic` 会读取 `settings.json` 里的语言、设备、声纹、严格度、线程数、VAD、草稿开关、声音优化和空闲卸载秒数，命令行参数再覆盖。空闲超过设定时间后卸载模型，下次按键再加载。文件转写默认不启用声纹，需要时显式传 `--voiceprint`。

## 个人词库与错词纠偏

识别结果出来后按词库做一次确定性的字符串替换，专治同音错词、专有名词被拆开这类问题。

- 词条是「正确写法」，每种错法（variant）都指向它；匹配时**长错法优先**，ASCII 词按词边界判断，所以 `jsonx` 不会被 `json → JSON` 误伤，中文则按子串替换。
- 词库存在 `%APPDATA%\local-voice\dictionary.json`，`enabled` 关掉后原样透传。
- 学习分两级：第一次改动只记成候选，同样的改法再出现一次才写入替换；如果后来把已生效的替换改回原词，这条规则会撤销。单字和「的 / 了 / the」这类虚词即使改了两次也只停在候选，避免把口头禅学成全局替换。带数字或「不 / 没」的改动不进入学习；以「的 / 了」等语气字开头或结尾的片段也不会自动生效。字母被拆开后再拼回去的改动也不学习，交给字母拼读处理。`dict add` 手动添加仍然立刻生效。
- 候选别名只进入热词和纠错建议，不会自动改写正文。`dict alias`、界面「添加候选」都可以写入。
- 定稿打进原生输入框后，接下来约 12 秒内如果只改了刚打上的那一段，会先记成改字候选，保留一分钟。确认后才写入词库；改动前后文、或整段删掉，都不会提议。候选出现在词库页，确认或丢掉即可。
- 定稿末尾若出现词库里已有的错法，词库页会提示改这次或记住。
- 词库可用 `dict export` / `dict import` 或界面按钮合并到另一份 JSON。导入后若还没有新的词库改动，可以撤销这次导入。
- 第一次改动记下的候选也会进入本场热词，但不会自动改字。30 天内没有再见到的候选会清掉。词库页列出待确认候选，可立刻确认或丢掉；`dict forget` 可删掉一条错法。
- 同一错法已经属于另一个词条时，界面会提示冲突，确认后可以移过来。
- 学习对齐：把识别文本和改好的文本交给 `dict learn`（或界面上的「学习这处修改」），用字符级 LCS 对齐出替换段，只收「两边都有实义字符、长度 ≤ 12、互不包含」的片段，避免把整句改动学成垃圾词条。一两字的汉字改动会向两侧补上相同的实义字，例如「三剑客」改成「三健客」会记成「剑客 → 健客」。

```powershell
local-voice dict add JSON --variant 杰森 --variant 杰生
local-voice dict learn "把这个杰森存一下" "把这个 JSON 存一下"   # 先记候选
local-voice dict learn "把这个杰森存一下" "把这个 JSON 存一下"   # 第二次确认，杰森→JSON
local-voice dict correct "再把这个杰森拿来"                        # 再把这个JSON拿来
local-voice dict list
```

界面里还能看到词条列表、编辑错法、逐条删除、开关「启用纠偏 / 自动学习」，以及「按词库重写」把当前结果重新过一遍词库。选中错词按 **F9** 会打开独立的纠错小窗，并列出词库里已有的候选写法；附近词条按使用次数排序。设置窗保持在原来的页面，不会被拉到前台。原生输入框可以「仅改这次」或「改这次并记住」，其它控件至少能把纠错记住。读不到选区时，默认可临时复制文字；剪贴板里若有图片、文件或未知格式，会保留原内容。临时复制前若组合键仍按着、或焦点已经离开目标窗口，会放弃这次读取。复制结果最多取 1024 字，随后把原来的文字、HTML 和 RTF 一并写回，并且只接受来自当前目标窗口的复制结果。词库页也可以先试一句，看定稿、命中次数，或导入导出词库。设置、词库和模板文件在空闲时若被外部改过，会自动重新载入。

## 按键触发与光标输出

两种触发方式，设置页「按住说话」里切换：

- **按住说话**：按下开始录音，松开立刻停止并识别（默认）。
- **按一下开关**：按一次开始，再按一次停止并识别，适合长句和边说边想。

听写只由按键或鼠标侧键触发，设置页和托盘都没有「开始听写」按钮。按键在「按键设置」里改：听写键、纠错键和模板键都可以点「按下新按键」后直接按一个新键或侧键（10 秒内捕获），或从「常用按键」下拉里选 `F1`–`F12`、`RightCtrl`、`Mouse4` / `Mouse5`；全局生效，不用切窗口。触发键会被吞掉，避免 F8 之类写进当前窗口，侧键也不会再触发浏览器前进后退。

开始录音时，光标右下方默认会出现一个 45×45 的暖橙色话筒图标，并轻微脉动，录音期间跟着鼠标移动；松开按键（或再按一次）立刻消失。可在按键设置里关掉这个提示，并把透明度调到 30%–100%，默认 70%。Windows 上用的是 `WH_KEYBOARD_LL` 全局低级键盘钩子（`src/hotkey/mod.rs`），能同时拿到按下和抬起；注册式热键只有按下，做不了「按住说话」。

默认识别过程中就把草稿**差分写到当前光标位置**：保留相同前缀，退格删掉旧尾巴，再补上新尾巴。草稿只往后追加时立刻上屏；末尾改写会等 550ms 稳住再改。最终文本跳过这段等待，再对齐一次。上屏前会把控制字符收成空格。若修订会碰到表情或组合字符，就保留已经打出的文字。`SendInput` 必须整批送出，少送就停。焦点窗口变了，或听写过程中用户自己按键/点击，就停止改写，避免误删别处文字。Shift、Ctrl、Alt 或 Win 仍按着时也会停，避免把上屏变成快捷键。自己注入的 `SendInput` 不算用户操作。实现见 `src/insert/mod.rs`（`SendInput` + `KEYEVENTF_UNICODE`）。可以在设置里关掉上屏。

定稿后若焦点仍在原处，按住 **Shift + 听写键** 可以重说上一段；松手后用新定稿替换。重说只在原生 Edit / Rich Edit 里进行，并且要能核对上一段原文。重说期间原稿留在原处。焦点变了、用户又动了键盘鼠标，或原生输入框里已经找不到上一段，就保留原稿。

模板键默认关闭。在「语音模板」页写好口令和正文后，按住模板键说整句口令才会展开；普通听写说同一句不会插入模板。口令匹配会把全角字母数字收成半角，正文可以换行，但不能夹其它控制字符。已有模板可以点「编辑」再保存覆盖。

流式草稿还要过一道能量门：按 40ms 窗口看最近 3 段，至少 2 段超过语音能量才刷新预览。音频仍送进流式草稿解码器，定稿不受这道门影响。

模型按需加载：按下按键先打开麦克风，再按当前识别方式加载模型（流式加载 X-ASR 和 SenseVoice，非流式只加载 SenseVoice），并带上 VAD，避免空闲卸载后丢掉句首。桌面启动后会在后台预热一次模型；默认空闲 180 秒后卸载，下次按键再加载。把空闲卸载设为 0 则一直常驻。松开立即关流。快速再按时复用已经打开的麦克风，避免重开设备丢掉下一句的句首。

VAD 每次只喂 512 个采样（silero 的窗长）。不足一窗的尾部留到下次，结束时补零成整窗再 `flush()`，避免 sherpa-onnx 1.13.8 把多窗合成一次状态跳变，也避免尾窗被丢掉。

松开按键后会先收尾再识别：短按最多再收尾音，默认 800ms，可调到 5000ms；长按再收约 160ms 取回设备里尚未交出的帧。若松手前已经连续约 300ms 安静，只再排空约 80ms 设备缓冲；这期间若又听到声音，仍按原来的尾音窗口收。短句补录时状态栏和托盘都会提示正在补录尾音。安静按本场最大音量的比例判断，连续约 300ms 安静就提前结束。随后调用 `vad.flush()` 关掉还开着的语音段，把剩下的语音段连同整段音频一并交给识别线程，由 SenseVoice 逐段定稿；如果整段话太短、VAD 一个完整句子都没凑出来，就用这一段全部音频兜底。若收尾过程中已经再次按下，立刻停止收尾，把还在环形缓冲里的音频留给下一轮。

「按一下开关」模式可以打开静音自动停止：先确认有说话，再按本场最大音量的比例判断安静，静音达到设定毫秒就结束本轮，可设 800–10000 毫秒。自动停止后只再排空约 160ms 设备缓冲。默认关闭。

命令行版本：

```powershell
local-voice mic --hold-key F8 --trigger hold     # 按住
local-voice mic --hold-key F8 --trigger toggle   # 按一下开关
```

## 离线模型包（GitHub Releases）

不想在线下载模型时，可直接从 GitHub Release 下载打包好的模型 zip，解压即用（仓库本身不带权重）。

**解压路径（Windows）**：把 zip 内容解压到

```text
%APPDATA%\local-voice\models
```

（即 `C:\Users\<你>\AppData\Roaming\local-voice\models`；若在应用「模型」页改过「模型目录」，解压到那个目录。保留压缩包内的子目录结构，不要改哈希文件名。每个 zip 根目录都带一份 `README.txt`，写明同样的路径、文件清单和依赖。）

当前模型目录按模型分文件夹：`sensevoice/`、`qwen3/`（含 `qwen3/tokenizer/` 规范名文件）、`x-asr/`（含 `bpe.vocab`）、`vad/`、`speaker/`，缓存与临时下载放在 `cache/`。旧版扁平的 `asr/`、根目录散放与 `asr/qwen3-tokenizer/` 布局会在启动时自动迁移过来（旧 zip 解压后也会被自动整理），无需手工挪文件。

| Release 资源（v0.7.1） | 包含内容（zip 内旧布局，解压后自动整理） | 大小 |
| --- | --- | --- |
| `local-voice-models-sensevoice.zip` | `asr\c71f0ce00bec95b0-sensevoice-small-int8.onnx`、`asr\f449eb28dc567533-sensevoice-small-tokens.txt`（各含 `.verified`）→ 迁移到 `sensevoice\` | 约 157 MB |
| `local-voice-models-qwen3-0.6b.zip` | `asr\qwen3\` 下 `d22dc4423e0940e4-conv_frontend.onnx`、`60748d3e6744a57c-encoder.int8.onnx`、`4f6885be5959ae26-decoder.int8.onnx`、`ca10d7e9fb3ed185-vocab.json`、`8831e4f1a0444713-merges.txt`、`4942d00560426680-tokenizer_config.json`（各含 `.verified`），以及 `asr\qwen3-tokenizer\{vocab.json,merges.txt,tokenizer_config.json}` → 迁移到 `qwen3\` 与 `qwen3\tokenizer\` | 约 815 MB |
| `local-voice-models-x-asr.zip` | `asr\908596dcc137a73b-x-asr-encoder.int8.onnx`、`asr\a1cbc9eac2d5e3fb-x-asr-decoder.onnx`、`asr\aedb7fa697b2ab43-x-asr-joiner.int8.onnx`、`asr\b818a60878b9aae9-x-asr-tokens.txt`、`asr\f87a38025a5fdd1e-x-asr-bpe.model`（各含 `.verified`），以及 `asr\x-asr-bpe.vocab` → 迁移到 `x-asr\` | 约 126 MB |
| `local-voice-models-silero-vad.zip` | `9e2449e1087496d8-silero_vad.onnx`（含 `.verified`）→ 迁移到 `vad\` | 约 0.5 MB |
| `local-voice-models-speaker.zip` | `aa3cfc16963a1058-3dspeaker_campplus_zh_en_16k_advanced.onnx`（含 `.verified`）→ 迁移到 `speaker\` | 约 25 MB |

依赖：任一 ASR 包（sensevoice / qwen3-0.6b）都要配 `silero-vad`；声纹门控另需 `speaker`（也可从 `%APPDATA%\Cindy\voice-models` 用「从目录导入」）；`x-asr` 只是流式草稿，可不装或关闭。解压后重启应用，模型页应显示「已安装/当前使用」；若显示未校验，点「校验」按 sha256 重新校验即可。删除模型文件前如有录音，会等录完再卸载并回退到可用模型。

## HuggingFace 模型

模型也可以直接从 HuggingFace 取（应用模型页也支持按模型单独下载，自动回退 `hf-mirror.com`）：

```powershell
local-voice models search sensevoice --limit 10     # 搜模型
local-voice models files csukuangfj/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-2024-07-17
local-voice models download --source hf             # 按内置的 repo/file 映射下载并校验 sha256
local-voice models download --model qwen3-0.6b     # 只下某一个模型：sensevoice / qwen3-0.6b / x-asr / vad
local-voice models pull <repo> <file> [--sha256 <hash>]   # 任意模型文件
```

内置映射（都用 sha256 校验过，与 Cindy 的模型文件逐字节一致）：

| 资产 | repo | file |
| --- | --- | --- |
| SenseVoice int8 | `csukuangfj/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-2024-07-17` | `model.int8.onnx` |
| 词表 | 同上 | `tokens.txt` |
| silero VAD | `R4kSo1997/sherpa-onnx-silero-vad-v5` | `silero_vad.onnx` |
| 声纹模型 | —（HF 上没有同 sha256 的镜像） | 用 `models import` 或 `models pull` |
| Qwen3-ASR 0.6B int8 | `csukuangfj2/sherpa-onnx-qwen3-asr-0.6B-int8-2026-03-25` | `conv_frontend.onnx`、`encoder.int8.onnx`、`decoder.int8.onnx`、`tokenizer/{vocab.json,merges.txt,tokenizer_config.json}` |
| X-ASR 480ms int8 | 官方包 `sherpa-onnx-x-asr-480ms-streaming-zipformer-transducer-zh-en-punct-int8-2026-06-05.tar.bz2` | `models download --model x-asr` 会下载并解出 encoder / decoder / joiner / tokens / bpe.model |

两个环境细节：走系统代理时要读 `HTTPS_PROXY`/`HTTP_PROXY`（ureq 不会自动读），根证书用 Windows 证书库（`rustls-native-certs`），否则公司代理的中间证书会报 `UnknownIssuer`。`HF_ENDPOINT` 可以切到镜像站。下载遇到 429/5xx 或连接中断会自动重试，未完成的文件留在 `.part`，旁边记下当前 sha256 状态，下次从断点续传时不用把已下载部分再读一遍。

## 桌面界面（CPUI 0.4）

除了命令行，同一套离线链路还提供了一个常驻托盘的图形程序，界面用 [CPUI](https://github.com/DEEIX-AI/cpui)（CPU 渲染的即时模式 UI）写成：

```powershell
cargo run --bin local-voice-ui
```

- **不显示控制台**：二进制带 `windows_subsystem = "windows"`，双击或从终端启动都只留托盘图标。
- **启动即后台**：只创建托盘和全局按键监听，不开窗口；从托盘菜单「打开设置」或再启动一次程序（单实例会把激活转过来）才显示设置页。
- **左右布局**：左边是固定导航（识别 / 按键设置 / 个人词库 / 语音模板 / 声纹 / 模型），右边是当前分区的主视图，底部状态栏。听写只由按键或鼠标侧键触发，界面里没有开始按钮。识别页可改语言、麦克风、线程数、VAD、声音优化、数字写法、字母拼读、大写拼读、额外缩写、热词强度、实时草稿和空闲卸载，并显示当前草稿与最近一次识别。按键设置页可改预卷时长、缩写热词、选区备用读取、话筒提示、提示透明度和短句补录。
- **声纹录入**：和 Cindy 一样给出 3 段朗读文字（「今天上午我先整理一下这周的工作安排…」等），每段最多 30 秒、≥2 秒，可重录；点「生成并保存声纹」后复用会话里已加载的 VAD / 声纹模型，抽语音 → campplus 提特征 → 自一致校验 → 写 `voiceprint.json`，成功后自动打开声纹门控并把路径填好。严格度也在这一页。
- **设备列表**：识别页用 `cpal` 枚举出来的输入设备下拉框，默认「系统默认」，可刷新。声纹录音共用当前麦克风设置。
- **模型页**：只列三个模型选项 `sensevoice` / `qwen3-0.6b` / `x-asr`，每张卡可单独「下载/继续下载」（`.part` 断点续传、HF→hf-mirror 自动回退、sha256 校验）、「校验」和「删除」（删除前确认；录音中删除会等录完再卸载并切到生效模型，队列写入 `pending_deletes` 重启后继续）；`sensevoice` / `qwen3-0.6b` 可一键设为定稿并立即重载，关闭或缺失自动回退到另一个；`x-asr` 可启用/停用流式草稿。模型目录默认 `%APPDATA%\local-voice\models`，可改成任意路径；页面不再逐个文件罗列模型目录，只保留选择、下载与校验；声纹模型可用「从目录导入」补齐。
- 托盘菜单：打开设置 / 暂停听写 / 退出。暂停后听写键暂时放行，再点「继续听写」恢复。听写、重说、听取模板口令和补录尾音时，托盘图标改成暖橙色并带声波，提示文字同步变化。普通权限下若前台是管理员窗口，状态栏会提示从托盘以管理员身份重启。关掉窗口只收起界面，程序继续留在托盘。选中文字后按纠错键会打开置顶的纠错小窗，不打开设置页。状态栏会留下最近几条提示。
- 设置改动即时写盘（`settings.json`）。
- 没有控制台可看，诊断写进 `%APPDATA%\local-voice\app.log`：托盘就绪、按键注册、按键按下/抬起、录音开始/结束、错误。

听写在后台线程里跑：按下先开麦克风，再按需加载模型；麦克风采集（cpal）、X-ASR 流式草稿、VAD 断句、句子结束后按声纹门控决定是否采纳，结果通过 channel + `Waker` 回到 UI 线程，界面不阻塞。托盘空闲时会定期唤醒：模型仍驻留或正在录音时每 400 毫秒一次，完全空闲后改为 2 秒一次，用来卸载模型、重载外部改过的设置，并在改字停顿后自动学习。

界面结构：

```text
src/bin/ui/main.rs     App 状态（runtime / typing / learn / jobs）
src/bin/ui/shell.rs    主窗口绘制和关闭
src/bin/ui/types/mod.rs 界面枚举和提示状态
src/bin/ui/types/menu.rs 托盘菜单和朗读段落
src/bin/ui/types/section.rs 侧栏分区
src/bin/ui/types/fresh.rs 听写和输入的默认状态
src/bin/ui/types/fresh_learn.rs 学习和任务的默认状态
src/bin/ui/types/state.rs 听写和输入状态
src/bin/ui/types/state_learn.rs 学习状态
src/bin/ui/types/state_jobs.rs 任务状态
src/bin/ui/boot.rs     启动装配
src/bin/ui/counts.rs   设备选项和模型计数
src/bin/ui/hotkeys.rs  热键注册和重试
src/bin/ui/files.rs    自动保存和运行时设置
src/bin/ui/files_poll.rs 外部设置和词库重载
src/bin/ui/runtime.rs  暂停、取消和改键捕获
src/bin/ui/poll.rs     桌面、草稿稳住和用户操作轮询
src/bin/ui/heartbeat.rs 心跳、指示灯和改字观察脉冲
src/bin/ui/support/mod.rs 日志、历史截断和图标入口
src/bin/ui/support/history.rs 历史截断和文件时间戳
src/bin/ui/support/log.rs 应用日志
src/bin/ui/support/icon.rs 话筒图标着色
src/bin/ui/update.rs   空闲唤醒和界面刷新
src/bin/ui/update_hotkeys.rs 热键按下、松开和快捷键
src/bin/ui/update_tray.rs 托盘菜单动作
src/bin/ui/events.rs   识别事件和草稿上屏
src/bin/ui/finale.rs   定稿上屏、重说和模板
src/bin/ui/finale_history.rs 定稿后的历史和最近用词
src/bin/ui/view.rs     状态栏
src/bin/ui/correction_ui.rs 选区纠错窗
src/bin/ui/recognition.rs 识别设置页
src/bin/ui/recognition_polish.rs 数字、拼读和热词设置
src/bin/ui/recognition_preview.rs 识别页草稿和最近结果
src/bin/ui/snippets.rs 模板页
src/bin/ui/voiceprint.rs 声纹页开关和文件
src/bin/ui/voiceprint_record.rs 声纹朗读录音
src/bin/ui/models.rs   模型页
src/dictionary/mod.rs  词库结构
src/dictionary/types.rs 词条、候选和学习结果
src/dictionary/compile.rs 纠偏索引和词条规范化
src/dictionary/alias.rs 候选别名和错法迁移
src/dictionary/helpers.rs 词库文本辅助和时限
src/dictionary/index.rs 编译后的纠偏索引
src/dictionary/merge.rs 词库合并、替换和删除
src/dictionary/persist.rs 词库读写
src/dictionary/api.rs  词库增删
src/dictionary/api_variant.rs 词库错法写入和替换
src/dictionary/pending.rs 候选确认、遗忘和用词计数
src/dictionary/pending_stale.rs 过期规则和候选清理
src/dictionary/query.rs 词库查询
src/dictionary/suggest.rs 选词建议
src/dictionary/suggest_tail.rs 句尾错法和错法归属
src/dictionary/hotwords.rs 热词和近音对照
src/dictionary/correct.rs 词库纠偏
src/dictionary/learn.rs 从改字学习错法、候选
src/dictionary/learn_undo.rs 撤销已确认的错法
src/dictionary/names.rs 汉字英名证据和热词别名
src/dictionary/rules.rs 学习判定
src/dictionary/rules_name.rs 汉字英名判定
src/dictionary/words.rs 虚词、助词和功能词
src/dictionary/diff.rs 改字差异比较
src/dictionary/expand.rs 短汉字改动扩词
src/dictionary/boundary.rs 学习扩词的边界字
src/dictionary/tests/mod.rs 词库单元测试
src/mic/tests.rs       采集、预览队列和定稿边界测试
src/bin/ui/hold.rs     按键设置页
src/bin/ui/hold_keys.rs 按键卡片
src/bin/ui/hold_extra.rs 常用按键、纠错键和模板键
src/bin/ui/hold_talk.rs 听写行为卡片
src/bin/ui/hold_timing.rs 预卷、短句补录和静音停止
src/bin/ui/hold_type.rs 输入与提示卡片
src/bin/ui/dict.rs     个人词库页
src/bin/ui/dict_manage.rs 词库开关和学习设置
src/bin/ui/dict_edit.rs 词条添加和候选别名
src/bin/ui/dict_io.rs  词库导入导出
src/bin/ui/dict_learn.rs 学习与纠错卡片
src/bin/ui/dict_trial.rs 试句卡片
src/bin/ui/dict_literal.rs 文本替换卡片
src/bin/ui/dict_terms.rs 词条和待确认候选
src/bin/ui/session.rs  会话启停
src/bin/ui/session_idle.rs 空闲卸载模型
src/bin/ui/session_config.rs 听写会话配置
src/bin/ui/press.rs    按下听写
src/bin/ui/press_focus.rs 按下时的焦点和原文
src/bin/ui/press_terms.rs 按下时的热词和附近词
src/bin/ui/release.rs  松开、重说和模板口令
src/bin/ui/typing.rs   草稿上屏
src/bin/ui/typing_thread.rs 输入线程
src/bin/ui/typewrite.rs 焦点核对和原生改写
src/bin/ui/typewrite_native.rs 原生输入框观察
src/bin/ui/learn.rs    最近用词和学习开关
src/bin/ui/learn_save.rs 词库、模板和字面替换保存
src/bin/ui/watch.rs    改字观察
src/bin/ui/watch_learn.rs 停顿后自动学习
src/bin/ui/correct.rs  选区纠错和选词快捷键
src/bin/ui/last.rs     上一句纠正
src/bin/ui/jobs.rs     模型导入和改键捕获
src/bin/ui/jobs_download.rs 模型下载任务
src/bin/ui/verify.rs   模型检测和结果汇总
src/bin/ui/jobpoll.rs  导入、改键、上屏和检测轮询
src/bin/ui/job_download.rs 模型下载结果
src/bin/ui/job_enroll.rs 声纹生成结果
src/bin/ui/enroll.rs   声纹录音收尾
src/bin/ui/enroll_build.rs 声纹生成
src/bin/ui/tray.rs     托盘菜单
src/bin/ui/indicator/mod.rs 光标旁话筒提示
src/bin/ui/indicator/pixels.rs 话筒像素
src/bin/ui/indicator/overlay.rs 透明提示窗
src/bin/ui/tests/mod.rs 界面无窗口测试
src/cli/main.rs        命令行入口
src/cli/run.rs         命令行分发
src/cli/args.rs        命令行参数
src/cli/commands.rs    模型、词库和字面替换子命令
src/cli/support.rs     设置、词库加载和下载进度
src/cli/doctor.rs      环境检查
src/cli/doctor_text.rs 环境检查的文字报告
src/cli/models.rs      模型状态、导入和检测
src/cli/models_download.rs 模型下载命令
src/cli/browse.rs      模型搜索、文件列表和单文件拉取
src/cli/dict.rs        词库列出、添加和删除
src/cli/dict_more.rs   词库学习、导入导出和别名
src/cli/literal.rs     字面替换命令
src/cli/speech/mod.rs  转写、声纹录入和麦克风听写
src/cli/speech/mic.rs  命令行麦克风听写
src/cli/speech/mic_listen.rs 命令行按键监听
src/cli/speech/mic_event.rs 命令行识别事件
src/cli/speech/mic_idle.rs 命令行空闲卸载
src/cli/eval/mod.rs    润色对照
src/cli/eval/hotwords.rs 热词回放
src/cli/eval/chunk.rs  长音频切分报告
src/hf/mod.rs          HuggingFace 入口和仓库检查
src/hf/search.rs       HuggingFace 搜索和文件列表
src/hf/http.rs         HuggingFace 请求和代理
src/hf/retry.rs        HuggingFace 重试间隔
src/chunker/mod.rs     长音频切窗
src/chunker/join.rs    文本拼接、清理和语言规范化
src/enroll/mod.rs      输入设备枚举和生成声纹
src/enroll/record.rs   朗读录音控制
src/enroll/capture.rs  录音采集和重采样
src/bpe/mod.rs         BPE 词表写出
src/bpe/parse.rs       SentencePiece 解析
src/literal/mod.rs     字面替换
src/long/mod.rs        长听写原文拼接
src/pause/mod.rs       停顿预计算草稿
src/phonetic/mod.rs    近音召回
src/phonetic/reading.rs 拼音表和音节
src/phonetic/glossary.rs 内置术语和热词
src/snippets/mod.rs    语音模板
src/stability/mod.rs   草稿稳定上屏
src/words/mod.rs       临时词
src/fsutil/mod.rs      原子写盘
src/eval/mod.rs        润色对照
src/eval/hits.rs       热词命中计数
src/eval/cases/mod.rs  润色对照例句入口
src/eval/cases/builtin.rs 内置例句
src/eval/cases/jsonl.rs eval_cases.jsonl 读取
src/eval/cases/jsonl_write.rs eval_cases.jsonl 追加
src/gate/mod.rs        声纹阈值和有效语音时长
src/gate/voiceprint.rs 声纹文件和相似度
src/gate/speech.rs     语音切段和短片段合并
src/gate/enroll.rs     声纹录入和自一致度
src/letters/mod.rs     拼读字母合并
src/letters/case.rs    大写拼读和拼读判定
src/letters/glossary.rs 字母词表和热词
src/repair/mod.rs      口述更正修复
src/repair/cues.rs     更正口令和重复主语
src/repair/overlay.rs  更正对齐
src/repair/text.rs     分句、前后缀和编辑距离
src/rewrite/mod.rs     识别后润色
src/rewrite/options.rs 润色选项
src/rewrite/tidy.rs    标点整理、语气词和句末句号
src/capture/mod.rs     麦克风采集
src/capture/stream.rs  采集回调混音
src/capture/ring.rs    SPSC 环形缓冲
src/config/mod.rs      Settings（serde），settings.json 读写
src/config/groups/mod.rs 设置分组入口
src/config/groups/engine.rs 引擎设置
src/config/groups/keys.rs 按键设置
src/config/groups/polish.rs 润色设置
src/config/groups/typing.rs 输入设置
src/config/groups/learn.rs 学习设置
src/config/groups/models.rs 模型目录设置
src/config/engine_key.rs 需要重建会话的引擎键
src/config/access.rs   设置查询
src/config/access_engine.rs 引擎键和听写模式
src/config/clamp.rs    设置范围夹取
src/field/mod.rs       焦点文本读取、选区和附近上下文
src/field/snapshot.rs  焦点快照
src/field/select.rs    选词确认
src/field/code.rs      代码编辑器进程名
src/field/write.rs     原生选区改写核对
src/field/windows/mod.rs Windows 消息和控件判定
src/field/windows/read.rs 原生控件读取
src/field/windows/write.rs 原生选区改写
src/field/windows/clipboard.rs 选区复制和剪贴板还原
src/field/span.rs      改字指纹
src/field/text.rs      改字稳定观察
src/field/utf16.rs     UTF-16 切片和附近文字
src/field/names.rs     称呼、附近词和英文术语
src/models/mod.rs      模型仓库入口
src/models/store.rs    分模型目录路径（sensevoice/qwen3/x-asr/vad/speaker）、规范文件名与文件检查
src/models/layout.rs   旧扁平布局（asr/、根目录散放、asr/qwen3-tokenizer/、旧缓存）到分模型目录的幂等迁移
src/models/ready.rs    听写就绪、热词模型、qwen3/tokenizer 目录与 bpe 词表路径
src/models/catalog.rs  模型角色、模型 id 规范化与本地文件名规则
src/models/assets.rs   模型清单（各资产所属模型子目录）
src/models/selection.rs 模型目录、可选 ASR 模型（sensevoice/qwen3-0.6b/x-asr）与回退
src/models/remove.rs   单模型删除（含 tokenizer 目录、x-asr 缓存与词表清理）
src/models/files.rs    旧数据目录迁移、解压和文件收集
src/models/install.rs  导入和 BPE 词表
src/models/verify.rs   模型校验和听写所需文件
src/models/fetch.rs    模型下载
src/models/stream.rs   X-ASR 压缩包安装（下载/解压缓存在 models/cache/x-asr/）
src/models/pull.rs     HuggingFace 单文件拉取
src/models/prune.rs    安装缓存清理
src/models/download/mod.rs 断点下载重试
src/models/download/body.rs 下载读写
src/models/download/body_resume.rs 下载哈希续传
src/models/download/http.rs 下载跳转、长度和响应
src/models/download/retry.rs 下载重试、跳转和长度
src/models/hash.rs     文件 SHA-256
src/models/state.rs    下载哈希更新
src/models/state_checkpoint.rs 下载哈希检查点读写
src/models/sha256.rs   SHA-256 分块压缩
src/abi/mod.rs         sherpa-onnx 辅助函数
src/abi/libdir.rs      sherpa 动态库路径
src/abi/runtime/mod.rs 动态库运行时和共享缓存
src/abi/runtime/load.rs 动态库符号绑定
src/abi/symbols.rs     C API 函数类型
src/abi/layout/mod.rs  C API 结构尺寸核对
src/abi/layout/offsets.rs C API 字段偏移
src/abi/layout/config.rs C API 配置缓冲
src/abi/offline.rs     SenseVoice 离线识别
src/abi/online/mod.rs  X-ASR 流式识别器
src/abi/online/create.rs 流式识别流创建
src/abi/online/stream.rs X-ASR 流解码
src/abi/vad/mod.rs     语音活动检测
src/abi/vad/types.rs   VAD 参数和语音段
src/abi/vad/window.rs  VAD 整窗投喂
src/abi/speaker.rs     声纹特征提取
src/hotkey/mod.rs      按住说话和全局快捷键
src/hotkey/listener.rs 按键监听线程
src/hotkey/keys.rs     按键名称解析
src/hotkey/keys_code.rs 按键码还原名称
src/hotkey/windows.rs  Windows 低级键盘和鼠标钩子
src/audio/mod.rs       WAV 读写
src/audio/resample.rs  文件重采样和低通
src/audio/stream.rs    流式重采样
src/dsp/mod.rs         识别前的声音优化入口和参数
src/dsp/highpass.rs    80 Hz 高通和峰值限制器
src/dsp/level.rs       整段增益、限制器和处理报告
src/dsp/energy.rs      整段能量语音分析（算语音电平和底噪）
src/dsp/params.rs      默认参数和增益规则
src/dsp/tests.rs       声音优化的频率响应、增益和限制器测试
src/insert/mod.rs      光标上屏
src/insert/refuse.rs   上屏前的安全和长度检查
src/insert/focus.rs    焦点核对和重试
src/insert/plan.rs     上屏文本清理和修订计划
src/insert/windows/mod.rs Windows 上屏入口
src/insert/windows/typing.rs SendInput 上屏和退格
src/insert/windows/elevate.rs 管理员权限和 UAC
src/insert/windows/focus.rs 前台窗口和焦点控件
src/numbers/mod.rs     口语数字入口
src/numbers/chars.rs   数字用字和保留说法
src/numbers/parse.rs   数字读音和渲染
src/numbers/numeral.rs 口语句式和量词
src/numbers/numeral_rewrite.rs 数字改写和小数
src/numbers/math.rs    加减乘除口算
src/numbers/rewrite.rs 空格数字和读音别名
src/numbers/forms.rs   百分数
src/numbers/forms_more.rs 年份和门牌
src/numbers/digits.rs  连续数字、时刻、小数和口语句式
src/mic/mod.rs         Session::start(config, emit) 后台听写会话，CLI 与 UI 共用
src/mic/consts.rs      采集时限和草稿刷新间隔
src/mic/config.rs      会话配置
src/mic/polish.rs      识别后润色和定稿收尾
src/mic/worker.rs      会话工作线程
src/mic/engine.rs      模型加载、识别线程启动和预卷
src/mic/session.rs     Session 启停
src/mic/listen.rs      按键期间的采集和 VAD 切段
src/mic/tail/mod.rs    松手尾音和切段转发
src/mic/tail/buffer.rs 滑动窗口、能量和会话录音
src/mic/stream/mod.rs  流式分块和草稿门控
src/mic/stream/hotwords.rs 本场热词和开流
src/mic/stream/chunk.rs 启动分块和草稿能量门
src/mic/stream/decode.rs 流式草稿状态和预览音频读取
src/mic/recognize.rs   识别线程循环
src/mic/handle.rs      识别请求处理和定稿
src/mic/handle_tests.rs 无模型的识别流程测试（长篇听写、收尾、预览丢弃、错误上报）
src/mic/flow_tests.rs  真实模型流程测试（默认忽略，需 LV_TEST_HOME）
src/mic/decode.rs      流式草稿解码和流重开
src/mic/voicegate.rs   声纹门控判定
src/mic/preview.rs     有界预览队列
src/pipeline/mod.rs    识别引擎参数、短音频填充和线程数
src/pipeline/engine.rs 模型加载和引擎拆分
src/pipeline/transcribe.rs 整段转写和 VAD 切段
src/pipeline/clip.rs   单段识别和声纹过滤
src/pipeline/parts.rs  识别线程可搬走的模型和声纹
```

CPUI 是即时模式：`ui()` 每帧重新声明界面，控件直接写状态。布局上有个容易踩的点——`ui.scroll()` 在滚动方向上的尺寸不由内容决定，必须配 `.fill()`（只写 `.w_fill()` 会得到一个 0 高的滚动区，窗口里只剩标题）。

界面测试用官方 `cpui-test` 无窗口运行，按无障碍角色和名字查找控件：

```powershell
cargo test --bin local-voice-ui
```

覆盖：左侧 6 个导航项（没有「测试 / 关于」）、识别页没有「识别结果」、没有「开始听写」和「保存设置」按钮、识别页有设备、草稿和声音优化开关（声音优化开关默认开，拨到关会写进 `settings.json`）、声纹朗读文字、词条用逗号分隔的列表、模型「检测模型」与错误态、切分区后的控件、添加词条落盘、改动自动落盘、声纹开关落盘、选区纠错停在当前页、状态栏留下上一条提示。

### 测试

```powershell
cargo test                       # 不需要模型：声音优化、配置、识别流程状态机、界面
```

不需要模型的单元测试：`src/dsp/tests.rs`（高通频响/分块一致/直流置稳、增益规则、限制器、安静与嗡声音频的前后对比、能量分析与底噪）；`src/pipeline/tests.rs`（声音优化开关的升降、长度与幅度，`raw_under` 按时间段从原始波形切回门控片段且越界返回 `None`）；`src/config/tests.rs`（语言「自动」= 主语言、旧设置默认开声音优化、会话字段变更触发重建）；`src/mic/handle_tests.rs`（长篇听写跨段累计与只出一个 Final、Begin/Discard 清空、短段忽略、缺少 SenseVoice 的报错与兜底路径、预览队列在 Reset 边界停止且不阻塞）；`src/mic/tests.rs`（采集门控、尾音、预览队列）；UI 测试同上。

真实模型（SenseVoice、X-ASR、silero）的流程与识别准确率回归默认标记忽略，需要已安装的模型和样例录音 `sample.wav`，用 `LV_TEST_HOME` 指向应用数据目录再跑：

```powershell
$env:LV_TEST_HOME="$env:APPDATA\local-voice"
cargo test --lib mic::flow_tests -- --ignored --nocapture
cargo test --test accuracy -- --ignored --nocapture
```

- `mic::flow_tests`：流式模式下逐段 Segment 的 Final 来自 SenseVoice；整段兜底音频由 SenseVoice 识别；长篇听写两段只出一个 Final。
- `tests/accuracy.rs`：干净样例逐字等于「今天天气不错。我们下午3点开会。记得带上笔记本、电脑。」；把样例压到 −25 dB 后，开声音优化仍能认出前两句、且与关掉的结果不同；叠 −35 dBFS 的 50 Hz 嗡声后开声音优化仍能认出前两句；默认设置（语言提示 `zh`、声音优化开、流式模式）转录结果一致；开、关声音优化逐段声纹分完全相同（`voiceprint.json` 在 `LV_TEST_HOME` 里才跑，没有就打印跳过说明）。
- 没有设置 `LV_TEST_HOME` 时这些测试打印跳过说明并直接通过。

## 模型清单

| 角色 | 分模型目录 | 文件 | 大小 | sha256 |
| --- | --- | --- | --- | --- |
| ASR（sensevoice） | `sensevoice/` | `sensevoice-small-int8.onnx` | 239,233,841 | `c71f0ce0…cd51` |
| 词表（sensevoice） | `sensevoice/` | `sensevoice-small-tokens.txt` | 315,894 | `f449eb28…a1dc` |
| Qwen3 conv frontend | `qwen3/` | `conv_frontend.onnx` | 44,148,281 | `d22dc442…ef9e` |
| Qwen3 encoder | `qwen3/` | `encoder.int8.onnx` | 182,491,662 | `60748d3e…a9d9` |
| Qwen3 decoder | `qwen3/` | `decoder.int8.onnx` | 755,914,231 | `4f6885be…5771` |
| Qwen3 tokenizer | `qwen3/tokenizer/` | `vocab.json`（规范名） | 2,776,833 | `ca10d7e9…0910` |
| Qwen3 tokenizer | `qwen3/tokenizer/` | `merges.txt`（规范名） | 1,671,853 | `8831e4f1…d04d5` |
| Qwen3 tokenizer | `qwen3/tokenizer/` | `tokenizer_config.json`（规范名） | 12,487 | `4942d005…c4c` |
| VAD | `vad/` | `silero_vad.onnx` | 643,854 | `9e2449e1…1fd6` |
| 声纹 | `speaker/` | `3dspeaker_campplus_zh_en_16k_advanced.onnx` | 28,281,164 | `aa3cfc16…ceba2` |
| 流式编码器 | `x-asr/` | `x-asr-encoder.int8.onnx` | 155,278,641 | `908596dc…eb1e` |
| 流式解码器 | `x-asr/` | `x-asr-decoder.onnx` | 11,309,084 | `a1cbc9ea…c257` |
| 流式 joiner | `x-asr/` | `x-asr-joiner.int8.onnx` | 2,581,422 | `aedb7fa6…63b3` |
| 流式词表 | `x-asr/` | `x-asr-tokens.txt` | 58,806 | `b818a608…a27c` |
| 流式 BPE | `x-asr/` | `x-asr-bpe.model` | 119,265 | `f87a3802…ca5f` |
| 流式派生词表 | `x-asr/` | `bpe.vocab` | — | 运行时从 bpe.model 生成 |

除 `qwen3/tokenizer/` 下三个运行时要求规范名的文件外，本地文件名是 `<sha256 前 16 位>-<原文件名>`，与 Cindy 的命名一致，所以 `models import` 可以直接按校验和命中。导入/下载后写 `.verified` 标记，`models verify` 会重新算一遍 sha256。

## 实现要点

**为什么用 libloading 而不是绑定 crate**：sherpa-onnx 的 Rust 绑定要么现编译整套 C++（cmake + MSVC，很慢），要么版本对不上。直接按 C ABI 加载官方动态库，十几毫秒就绪，也和 Cindy 用的是同一份 `sherpa-onnx-c-api.dll` 1.13.8。

**结构体布局不靠猜**：`SherpaOnnxOfflineRecognizerConfig`（608 字节）和 `SherpaOnnxVadModelConfig`（88 字节）字段极多，这里按字节偏移写入，偏移量由真实头文件 `third_party/sherpa-onnx/c-api.h` 经 `gcc -offsetof` 打印确认，并在单元测试里断言结构体大小（`abi::tests`），`doctor` 里再跑一次 `abi_offsets_ok()`。写错的后果是创建 recognizer 直接返回 NULL，不会静默出错。

**onnxruntime 先按绝对路径预加载**：Windows 会优先从 `system32` 找依赖 DLL，而 `system32\onnxruntime.dll` 往往是别的软件留下的 1.17（API 版本不够，报 `requested API version [28]`）。所以先 `LoadLibrary` 自己目录下那个 1.28.2，再加载 c-api。

**重采样**：文件输入和麦克风输入在降采样前都会先做抗混叠低通，再做立方插值。麦克风路径用带相位的流式重采样，并复用输出缓冲。

**声音优化只碰送识别的那份副本**：按住说话时每段音频在 `RecognitionParts::transcribe_buffer` 里经 `dsp::process_file`（高通 → 整段增益 → 限制器）后再送定稿模型（SenseVoice 或 Qwen3-ASR 0.6B），文件转写同样在 `Engine::transcribe` 里先处理整段（VAD 也听处理后的，句首句尾更稳）。声纹门控始终拿原始音频：按住说话的 `gate_allows` 用 VAD 切出来的原始段，文件转写用 `raw_under` 按同一时间段从原始波形切回来再打分。长度不变是这层的前提（滤波和增益都逐样本），切回来的片段才能和识别片段一一对应。

**流式草稿和定稿分开**：X-ASR 只接预览队列里的音频（`PreviewBus`），刷新草稿文字，不再产出 Final；VAD 断句或松键时由所选定稿模型（sensevoice / qwen3-0.6b）对这段音频重识别，`RecognitionParts::transcribe_buffer` 出定稿。原来 X-ASR 那套补解码静音、文本稳定判定、整段兜底都删了：定稿不再依赖流式解码器的状态，松键后的延迟从「补 1.2–1.6 秒解码静音」变成一次定稿模型推理（SenseVoice 7 秒话约 0.3–0.6 秒）。X-ASR 没装或加载失败时草稿改用定稿模型预览，定稿路径不变。

## 性能

基准在以下环境用 `cargo run --release --example bench` 测得（数值随机器、后台负载和模型缓存略有波动）：

- CPU：12th Gen Intel Core i5-12600KF（10 核 16 线程）
- 内存：31.8 GB
- 系统：Windows 11 专业版 10.0.26300（build 26300），x64
- 工具链：`rustc 1.103.0-nightly (528ecff3e 2026-12-30)` / `cargo 1.103.0-nightly`
- 模型与样例：`%APPDATA%\local-voice\models`、`long.wav`（210.2 秒）、`sample.wav`（7.3 秒）

| 场景 | 耗时 | 分配 | 说明 |
| --- | --- | --- | --- |
| `dsp::process_file` 5 秒语音 | 0.90 ms/次 | 19 次 / 636 KB | 每次新建滤波、输出与能量分析缓冲 |
| `dsp::process_file_with_scratch` 5 秒语音 | 0.90 ms/次 | 1 次 / 0.1 KB | 复用 `dsp::Scratch`（`RecognitionParts` 实际路径） |
| `dsp::energy::analyze` 5 秒语音 | 0.086 ms/次 | 10 次 / 7.0 KB | 整段能量分析 |
| `StreamResampler` 48 kHz → 16 kHz，10 秒音频 | 3.89 ms/次 | 0 次 | 带抗混叠滤波的流式重采样 |
| `rewrite::polish` 一句中文定稿 | 0.005 ms/句 | 96 次 / 5.8 KB | 确定性后处理整条链 |
| 长录音分段 `chunker::split`（210.2 秒 → 9 段） | 1.18 ms/次 | 3 次 / 0.4 KB | 28 秒窗口、10 秒重叠、最低能量切点 |
| 长录音分段 + 每段 DSP 清洗（210.2 秒 → 9 段） | 21.9 ms/次 | 47 次 | 约 9,600× 实时 |
| 连续流式前处理（30 秒，80 Hz 高通 + 40 ms 分块） | 1.4 ms/次 | 0 次 | 约 21,800× 实时 |
| 连续流式解码（X-ASR，`sample.wav` 7.3 秒，195 块） | 481 ms/次 | 163 次 | `modified_beam_search`、4 线程，约 15.1× 实时 |
| 冷启动模型加载（串行：X-ASR 后加载定稿模型） | 3975 ms/次 | — | 2 轮最快值 |
| 冷启动模型加载（并行：X-ASR 与定稿模型同时加载） | 2892 ms/次 | — | 3 轮最快值，约 1.37× 加速；并行验证离线/在线均输出 26 字 |

说明：`StreamResampler` 和 `dsp::Scratch` 路径按“一轮听写只创建一次、跨数据块/跨分段复用”设计；分段与流式前处理都不含模型推理，瓶颈仍在定稿模型和 X-ASR 解码上。冷启动并行加载先创建一次 `Store` 避免并发布局迁移，X-ASR 在后台线程创建，定稿模型、VAD 和声纹留在主线程。

## 已验证

详细的实测记录与历史对比见 `docs/VERIFICATION.md`（界面、模型、语气与性能实测）。

## 限制

- 只做了 Windows x64 的动态库加载；macOS 上 Cindy 用的是系统 `SFSpeechRecognizer`，本项目不涉及。
- 没有做 Cindy 里的 LLM 润色（`refinementEnabled`）。本地已实现个人词库、自动学习和选区纠错。
- 声纹是「打分 + 阈值」的粗门控，不做真正的说话人分离/聚类（Cindy 也是同一套 campplus embedding）。
- 声纹模型没有 HuggingFace 同 sha256 镜像，`models download --source hf` 会跳过它，需要 `models import` 或 `models pull`。
- 按住说话的全局钩子只在 Windows 实现；其它平台 `HoldListener::start` 直接返回错误。
- 光标输入用 `SendInput`（`KEYEVENTF_UNICODE`）。提权窗口（管理员终端、管理员 IDE 等）只有同等级进程才能注入输入，所以 UI 启动时若未提权会自动用 `runas` 以管理员身份重启；UAC 被拒时继续以普通权限运行，托盘菜单也提供「以管理员身份重启」，输入到提权窗口时会提示。
- 模型需要自己提供下载地址：`models download` 按 `<base>/voice-models/<sha256>.<ext>` 取文件（也支持 `--model` 单模型；应用模型页从 HuggingFace / hf-mirror 下载），仓库不附带模型权重（SenseVoice + Qwen3-ASR 0.6B + X-ASR 合计约 1.3 GB）。
- 定稿模型可选 SenseVoice-small（默认）或 Qwen3-ASR 0.6B；更大的 Qwen3-ASR 1.7B 未引入，口音/人名/中英混说的上限取决于所选模型，可在两者之间切换并自动回退。
- 按「保持本地识别」的原则没有做 Voxt 的 LLM 整理层（口头语、改口、语义级标点的清理）：只有确定性规则（数字、拼读、词库纠偏、显式改口修复）。
- 声音优化没有照搬 Voxt 那套「原始 + 滤波取并集」给 VAD：silero VAD 本身抗噪，直接听原始音频。
