# local-voice

把 Cindy 客户端里的「本地语音输入」离线识别链路，用 Rust 独立重写了一遍：**SenseVoice 离线 ASR + silero VAD 断句 + 3D-Speaker 声纹门控**，推理后端是 sherpa-onnx（onnxruntime，CPU）。全部本地运行，不联网、不上传音频。

```
WAV / 麦克风
   │  重采样到 16 kHz、单声道
   ▼
silero VAD 断句 (threshold 0.5 / 0.25s 静音 / 0.25s 最短语音 / 最长 20s)
   ▼
3D-Speaker campplus 声纹比对（可选，低于阈值整段丢弃）
   ▼
长音频切窗：28s 窗口，在窗尾 10s 内取 0.2s 能量最低处切开，前后段首尾相接
   ▼
SenseVoice-small (int8) 离线识别，CPU 多线程
   ▼
清理 <|zh|><|NEUTRAL|> 之类标签 → 中英混排拼接 → 输出
```

## 与 Cindy 实现的对应关系

| 环节 | Cindy 里的实现 | 本项目 |
| --- | --- | --- |
| 推理后端 | `resources/app.asar.unpacked/.../sherpa-onnx-win-x64`（sherpa-onnx 1.13.8 + onnxruntime） | 运行时用 `libloading` 加载同一套 C API DLL |
| ASR 配置 | `.vite/build/localAsrWorker.js`：`OfflineRecognizer` + `senseVoice`、16 kHz/80 维、`use_itn=1`、CPU、线程 `min(4, 核数)` | `src/abi.rs` + `src/pipeline.rs`，参数逐项对齐 |
| 长音频切分 | worker 里 28s 窗口、窗尾 10s 内找能量最低切点 | `src/chunker.rs` |
| 文本拼接 | 中日韩字符之间不补空格，其余补空格 | `src/chunker.rs::join_pieces` |
| 标签清理 | `/\<\|[^|>]+\|>/g` + 压缩空白 | `src/chunker.rs::clean_text` |
| VAD / 声纹 | `speakerGateWorker.js`：silero VAD + `SpeakerEmbeddingExtractor`(campplus)，阈值 0.5/0.4，严格度 relaxed 0.42/0.32、strict 0.55/0.45 | `src/gate.rs` |
| 声纹录入 | 3 段、每段 ≥2s、≤30s、自一致度 ≥0.6 | `src/gate.rs::build_enrollment` |
| 模型文件 | `%APPDATA%\Cindy\voice-models\`，按 sha256 命名 + `.verified` 标记 | `src/models.rs`，同名同 sha256 |

Cindy 用 Electron utility process 跑推理以避免阻塞 UI；这里是 CLI，ASR 在主线程，但接口按「可复用的库」组织（`src/lib.rs`），可以放进任意线程或工作进程。

## 快速开始

需要 Rust 1.75+ 和 Windows x64（其它平台换对应 sherpa-onnx 动态库即可）。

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
local-voice models download [--source cdn|hf] [--base-url <url>]
local-voice models search <query> [--limit N]
local-voice models files <repo>
local-voice models pull <repo> <file> [--sha256 <hash>]
local-voice dict list|clear
local-voice dict add <term> [--variant <wrong>]...
local-voice dict remove <term>
local-voice dict learn "<heard>" "<corrected>"
local-voice dict correct "<text>"
local-voice transcribe <wav> [--language auto|zh|en|ja|ko|yue] [--json] [--no-vad] [--no-dict]
                           [--voiceprint <json>] [--strictness relaxed|standard|strict]
local-voice enroll --out <json> <clip1.wav> <clip2.wav> <clip3.wav>
local-voice mic [--device <name>] [--voiceprint <json>] [--strictness ...] [--hold-key F8] [--trigger hold|toggle]
local-voice chunk <wav>
```

全局参数：`--home <dir>`（默认 `%APPDATA%\local-voice`，也就是 `C:\Users\<你>\AppData\Roaming\local-voice`，模型、配置、词库、声纹、日志都在这里）、`--models-dir <dir>`（覆盖模型目录）、`--lib-dir <dir>`（默认 `./libs`，也认 `SHERPA_ONNX_LIB_DIR`）。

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

`mic` 是按住说话：VAD 说话时大约每 1.2 秒用最近 6 秒音频做一次离线解码，显示实时草稿；可用设置或默认配置关掉草稿以降低 CPU。一句结束（VAD 判定静音）后输出最终文本。CLI 的 `mic` 会读取 `settings.json` 里的语言、设备、声纹、严格度、线程数、VAD、草稿开关和空闲卸载秒数，命令行参数再覆盖。空闲超过设定时间后卸载模型，下次按键再加载。文件转写默认不启用声纹，需要时显式传 `--voiceprint`。

## 个人词库与错词纠偏

识别结果出来后按词库做一次确定性的字符串替换，专治同音错词、专有名词被拆开这类问题。

- 词条是「正确写法」，每种错法（variant）都指向它；匹配时**长错法优先**，ASCII 词按词边界判断，所以 `jsonx` 不会被 `json → JSON` 误伤，中文则按子串替换。
- 词库存在 `%APPDATA%\local-voice\dictionary.json`，`enabled` 关掉后原样透传。
- 学习：把识别文本和改好的文本交给 `dict learn`（或界面上的「学习这处修改」），用字符级 LCS 对齐出替换段，只收「两边都有实义字符、长度 ≤ 12、互不包含」的片段，避免把整句改动学成垃圾词条。

```powershell
local-voice dict add JSON --variant 杰森 --variant 杰生
local-voice dict learn "把这个杰森存一下" "把这个 JSON 存一下"   # 学到 杰森→JSON
local-voice dict correct "再把这个杰森拿来"                        # 再把这个JSON拿来
local-voice dict list
```

界面里还能看到词条列表、逐条删除、开关「启用纠偏 / 自动学习」，以及「按词库重写」把当前结果重新过一遍词库。

## 按键触发与光标输出

两种触发方式，设置页「按住说话」里切换：

- **按住说话**：按下开始录音，松开立刻停止并识别（默认）。
- **按一下开关**：按一次开始，再按一次停止并识别，适合长句和边说边想。

听写只由按键触发，设置页和托盘都没有「开始听写」按钮。按键在「按键设置」里改：点「按下新按键」后直接按一个新键（10 秒内捕获），或从「常用按键」下拉里选；全局生效，不用切窗口。

开始录音时，光标右下方会出现一个 45×45 的绿色话筒图标；松开按键（或再按一次）立刻消失。Windows 上用的是 `WH_KEYBOARD_LL` 全局低级键盘钩子（`src/hotkey.rs`），能同时拿到按下和抬起；注册式热键只有按下，做不了「按住说话」。

识别完成后，默认把文本**输入到当前光标位置**（`src/insert.rs`，`SendInput` + `KEYEVENTF_UNICODE`，中文/emoji 都走 UTF-16，换行发回车）。可以在设置里关掉；自己在设置窗口里听写时也会输入到当前焦点控件，属预期行为。

模型按需加载：按下按键先打开麦克风，再加载 SenseVoice + VAD，避免空闲卸载后丢掉句首。默认空闲 180 秒后卸载模型，下次按键再加载；把空闲卸载设为 0 则一直常驻。松开立即关流。快速再按时复用已经打开的麦克风，避免重开设备丢掉下一句的句首。

VAD 每次只喂 512 个采样（silero 的窗长）。不足一窗的尾部留到下次，结束时补零成整窗再 `flush()`，避免 sherpa-onnx 1.13.8 把多窗合成一次状态跳变，也避免尾窗被丢掉。

松开按键后会先收尾再识别：多等一小段让最后的音频进来，静音后提前结束，调用 `vad.flush()` 关掉还开着的语音段；如果整段话太短、VAD 一个完整句子都没凑出来，就用这一段全部音频兜底解码一次。这样「说一句、停 1 秒、再说一句」的第二句不会丢。若收尾过程中已经再次按下，立刻停止收尾，把还在环形缓冲里的音频留给下一轮。

命令行版本：

```powershell
local-voice mic --hold-key F8 --trigger hold     # 按住
local-voice mic --hold-key F8 --trigger toggle   # 按一下开关
```

## HuggingFace 模型

模型可以直接从 HuggingFace 取，仓库里不带 240 MB 权重：

```powershell
local-voice models search sensevoice --limit 10     # 搜模型
local-voice models files csukuangfj/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-2024-07-17
local-voice models download --source hf             # 按内置的 repo/file 映射下载并校验 sha256
local-voice models pull <repo> <file> [--sha256 <hash>]   # 任意模型文件
```

内置映射（都用 sha256 校验过，与 Cindy 的模型文件逐字节一致）：

| 资产 | repo | file |
| --- | --- | --- |
| SenseVoice int8 | `csukuangfj/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-2024-07-17` | `model.int8.onnx` |
| 词表 | 同上 | `tokens.txt` |
| silero VAD | `R4kSo1997/sherpa-onnx-silero-vad-v5` | `silero_vad.onnx` |
| 声纹模型 | —（HF 上没有同 sha256 的镜像） | 用 `models import` 或 `models pull` |

两个环境细节：走系统代理时要读 `HTTPS_PROXY`/`HTTP_PROXY`（ureq 不会自动读），根证书用 Windows 证书库（`rustls-native-certs`），否则公司代理的中间证书会报 `UnknownIssuer`。`HF_ENDPOINT` 可以切到镜像站。下载遇到 429/5xx 或连接中断会自动重试，未完成的文件留在 `.part`，旁边记下当前 sha256 状态，下次从断点续传时不用把已下载部分再读一遍。

## 桌面界面（CPUI 0.4）

除了命令行，同一套离线链路还提供了一个常驻托盘的图形程序，界面用 [CPUI](https://github.com/DEEIX-AI/cpui)（CPU 渲染的即时模式 UI）写成：

```powershell
cargo run --bin local-voice-ui
```

- **不显示控制台**：二进制带 `windows_subsystem = "windows"`，双击或从终端启动都只留托盘图标。
- **启动即后台**：只创建托盘和全局按键监听，不开窗口；从托盘菜单「打开设置」或再启动一次程序（单实例会把激活转过来）才显示设置页。
- **左右布局**：左边是固定导航（识别 / 按键设置 / 个人词库 / 声纹 / 模型），右边是当前分区的主视图，底部状态栏。听写只由按键触发，界面里没有开始按钮。识别页可改语言、麦克风、线程数、VAD、实时草稿和空闲卸载，并显示当前草稿与最近一次识别。
- **声纹录入**：和 Cindy 一样给出 3 段朗读文字（「今天上午我先整理一下这周的工作安排…」等），每段最多 30 秒、≥2 秒，可重录；点「生成并保存声纹」后复用会话里已加载的 VAD / 声纹模型，抽语音 → campplus 提特征 → 自一致校验 → 写 `voiceprint.json`，成功后自动打开声纹门控并把路径填好。严格度也在这一页。
- **设备列表**：识别页用 `cpal` 枚举出来的输入设备下拉框，默认「系统默认」，可刷新。声纹录音共用当前麦克风设置。
- **模型目录**：可在界面里改成任意路径；启动时先在配置的目录（默认 `%APPDATA%\local-voice\models`）找，缺哪个就点「下载缺失模型」从 HuggingFace 拉，下载过程显示百分比，失败会重试并从 `.part` 续传，边下边做 sha256 校验。声纹模型没有同校验和镜像，可填导入目录（本机若有 Cindy 的 `voice-models` 会自动填上）再点「从目录导入」。「检测模型」在后台重新算哈希，不卡住设置页。
- 托盘菜单：打开设置 / 退出。关掉窗口只收起界面，程序继续留在托盘。
- 设置改动即时写盘（`settings.json`）。
- 没有控制台可看，诊断写进 `%APPDATA%\local-voice\app.log`：托盘就绪、按键注册、按键按下/抬起、录音开始/结束、错误。

听写在后台线程里跑：按下先开麦克风，再按需加载模型；麦克风采集（cpal）、VAD 断句、约每 1.2 秒用最近 6 秒音频出一次草稿（可关）、句子结束后按声纹门控决定是否采纳，结果通过 channel + `Waker` 回到 UI 线程，界面不阻塞。空闲超时后卸载模型。

界面结构：

```text
src/bin/ui/main.rs     App 状态、自动保存、测试
src/bin/ui/view.rs     左导航 + 右主视图
src/bin/ui/session.rs  会话启停、空闲卸载
src/bin/ui/tray.rs     托盘菜单
src/enroll.rs          输入设备枚举、录制到 16k PCM、生成声纹
src/config.rs          Settings（serde），settings.json 读写
src/mic.rs             Session::start(config, emit) 后台听写会话，CLI 与 UI 共用
src/capture.rs         麦克风 SPSC 环形缓冲
```

CPUI 是即时模式：`ui()` 每帧重新声明界面，控件直接写状态。布局上有个容易踩的点——`ui.scroll()` 在滚动方向上的尺寸不由内容决定，必须配 `.fill()`（只写 `.w_fill()` 会得到一个 0 高的滚动区，窗口里只剩标题）。

界面测试用官方 `cpui-test` 无窗口运行，按无障碍角色和名字查找控件：

```powershell
cargo test --bin local-voice-ui
```

覆盖：左侧 5 个导航项（没有「测试 / 关于」）、识别页没有「识别结果」、没有「开始听写」和「保存设置」按钮、识别页有设备和草稿开关、声纹朗读文字、词条用逗号分隔的列表、模型「检测模型」与错误态、切分区后的控件、添加词条落盘、改动自动落盘、声纹开关落盘。

## 模型清单

| 角色 | 文件 | 大小 | sha256 |
| --- | --- | --- | --- |
| ASR | `sensevoice-small-int8.onnx` | 239,233,841 | `c71f0ce0…cd51` |
| 词表 | `sensevoice-small-tokens.txt` | 315,894 | `f449eb28…a1dc` |
| VAD | `silero_vad.onnx` | 643,854 | `9e2449e1…1fd6` |
| 声纹 | `3dspeaker_campplus_zh_en_16k_advanced.onnx` | 28,281,164 | `aa3cfc16…ceba2` |

本地文件名是 `<sha256 前 16 位>-<原文件名>`，与 Cindy 的命名一致，所以 `models import` 可以直接按校验和命中。导入/下载后写 `.verified` 标记，`models verify` 会重新算一遍 sha256。

## 实现要点

**为什么用 libloading 而不是绑定 crate**：sherpa-onnx 的 Rust 绑定要么现编译整套 C++（cmake + MSVC，很慢），要么版本对不上。直接按 C ABI 加载官方动态库，十几毫秒就绪，也和 Cindy 用的是同一份 `sherpa-onnx-c-api.dll` 1.13.8。

**结构体布局不靠猜**：`SherpaOnnxOfflineRecognizerConfig`（608 字节）和 `SherpaOnnxVadModelConfig`（88 字节）字段极多，这里按字节偏移写入，偏移量由真实头文件 `third_party/sherpa-onnx/c-api.h` 经 `gcc -offsetof` 打印确认，并在单元测试里断言结构体大小（`abi::tests`），`doctor` 里再跑一次 `abi_offsets_ok()`。写错的后果是创建 recognizer 直接返回 NULL，不会静默出错。

**onnxruntime 先按绝对路径预加载**：Windows 会优先从 `system32` 找依赖 DLL，而 `system32\onnxruntime.dll` 往往是别的软件留下的 1.17（API 版本不够，报 `requested API version [28]`）。所以先 `LoadLibrary` 自己目录下那个 1.28.2，再加载 c-api。

**重采样**：文件输入和麦克风输入在降采样前都会先做抗混叠低通，再做立方插值。麦克风路径用带相位的流式重采样，并复用输出缓冲。

## 已验证

在同一台机器上用 Cindy 自带的 1.13.8 动态库和四个模型实测：

- `doctor`：`sherpa 1.13.8`，`abi ok`，四个模型 `ok`。
- 7.25s 中文语音：`今天天气不错。我们下午3点开会。记得带上笔记本、电脑。`，逐段声纹分约 0.85 / 0.93 / 0.94；JSON 时间戳按原 WAV 位置给出。
- 换一个发音人（同一段声纹库）：声纹分 0.35，整段被丢弃，`rejected_seconds` 3.39。
- `cargo test` 覆盖切分、拼接、标签清理、重采样抗混叠、余弦、ABI 尺寸、采集环和界面自动保存。
- 桌面版：启动后只有托盘，再次启动会单实例转发并弹出设置页；左侧 5 项导航；设置改动自动写入 `settings.json`。
- 后台按键：无窗口状态下按配置键开始/停止采集；`toggle` 模式下第二次按下变成停止。
- 连续两段：先说长句、松开后再说短句，两条都能出结果。
- 按键捕获：界面里点「按下新按键」后按下目标键即可改全局热键。
- 数据目录：默认 `%APPDATA%\local-voice`；首次启动时若发现旧的 `%LOCALAPPDATA%\local-voice`，会整体搬过去。
- 光标话筒：按住按键时在光标右下方出现绿色话筒指示，松开即消失。
- 自动保存：改线程数后直接读 `settings.json` 即可看到新值。
- 光标输出：识别完成默认把文字输入到当前光标（`type_at_cursor` 开关控制）。
- HuggingFace：`models search` / `models files` 可用；`models download --source hf` 会下载并校验 SenseVoice、词表和 VAD，声纹模型需 `models import` 或 `models pull`。

## 限制

- 只做了 Windows x64 的动态库加载；macOS 上 Cindy 用的是系统 `SFSpeechRecognizer`，本项目不涉及。
- 没有做 Cindy 里的 LLM 润色（`refinementEnabled`）和个人词库学习——那两步依赖云端模型和会话状态，属于识别之后的产品逻辑。
- 声纹是「打分 + 阈值」的粗门控，不做真正的说话人分离/聚类（Cindy 也是同一套 campplus embedding）。
- 声纹模型没有 HuggingFace 同 sha256 镜像，`models download --source hf` 会跳过它，需要 `models import` 或 `models pull`。
- 按住说话的全局钩子只在 Windows 实现；其它平台 `HoldListener::start` 直接返回错误。
- 光标输入用 `SendInput`（`KEYEVENTF_UNICODE`）。提权窗口（管理员终端、管理员 IDE 等）只有同等级进程才能注入输入，所以 UI 启动时若未提权会自动用 `runas` 以管理员身份重启；UAC 被拒时继续以普通权限运行，托盘菜单也提供「以管理员身份重启」，输入到提权窗口时会提示。
- 模型需要自己提供下载地址：`models download` 按 `<base>/voice-models/<sha256>.<ext>` 取文件，仓库不附带 240MB 权重。
