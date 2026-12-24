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

按住说话时走 X-ASR 480ms 流式模型：麦克风音频按块送入 online recognizer，草稿边说边刷新；一句结束时再补 1.2 秒解码静音，用同一条流给出最终文本。模型仍驻留时默认保持麦克风，并留下按下前约 400 毫秒音频，减少句首被设备打开延迟吃掉。X-ASR 未安装时，最终文本仍由 SenseVoice 识别。
装好 `bpe.model` 后，流式解码改走 modified beam search，并把术语表、个人词库、候选别名和额外缩写作为本场热词送进当前这条流。热词加分可在识别页调整。若当前是原生 Edit / Rich Edit，还会把光标附近已经出现的词库词、以及「秦海洋老师」这类称呼提前，离光标更近的词排在前面；代码编辑器里再补上词库中的英文术语。每场最多 24 个热词。密码框不会读取。
识别之后还有一层确定性后处理：合并拆开的字母、把口语数字收成阿拉伯数字、按个人词库纠偏、收紧中文标点旁的空格。可额外合并未知的大写拼读。实时草稿若以拆开的字母结尾，会先保持原样，等后面还有字或定稿后再合并，避免 `M A` 还没说完就被收成 `MA`。把 `H T M L` 改成 `HTML` 这类拼读修正不会写进词库。带空格的分隔错法（如 ` 杠 ` → `-`）只在英文字母或数字之间生效。中文定稿若结尾没有标点，会补上句号。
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

`mic` 是按住说话：X-ASR 边说边出草稿，VAD 断句或松开按键后补 1.2 秒解码静音，再用同一条流给出最终文本。X-ASR 未安装时，草稿和最终文本都退回 SenseVoice。可用设置关掉草稿；关掉后若 X-ASR 仍在，最终文本继续走流式模型。CLI 的 `mic` 会读取 `settings.json` 里的语言、设备、声纹、严格度、线程数、VAD、草稿开关和空闲卸载秒数，命令行参数再覆盖。空闲超过设定时间后卸载模型，下次按键再加载。文件转写默认不启用声纹，需要时显式传 `--voiceprint`。

## 个人词库与错词纠偏

识别结果出来后按词库做一次确定性的字符串替换，专治同音错词、专有名词被拆开这类问题。

- 词条是「正确写法」，每种错法（variant）都指向它；匹配时**长错法优先**，ASCII 词按词边界判断，所以 `jsonx` 不会被 `json → JSON` 误伤，中文则按子串替换。
- 词库存在 `%APPDATA%\local-voice\dictionary.json`，`enabled` 关掉后原样透传。
- 学习分两级：第一次改动只记成候选，同样的改法再出现一次才写入替换；如果后来把已生效的替换改回原词，这条规则会撤销。单字和「的 / 了 / the」这类虚词即使改了两次也只停在候选，避免把口头禅学成全局替换。带数字或「不 / 没」的改动不进入学习；以「的 / 了」等语气字开头或结尾的片段也不会自动生效。字母被拆开后再拼回去的改动也不学习，交给字母拼读处理。`dict add` 手动添加仍然立刻生效。
- 候选别名只进入热词和纠错建议，不会自动改写正文。`dict alias`、界面「添加候选」都可以写入。
- 定稿打进原生输入框后，接下来约 12 秒内如果只改了刚打上的那一段，会先记成改字候选，保留一分钟。确认后才写入词库；改动前后文、或整段删掉，都不会提议。托盘会出现「查看这次改字候选」。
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

界面里还能看到词条列表、编辑错法、逐条删除、开关「启用纠偏 / 自动学习」，以及「按词库重写」把当前结果重新过一遍词库。选中错词按 **F9** 会打开个人词库，并列出词库里已有的候选写法；附近词条按使用次数排序。原生输入框可以「仅改这次」或「改这次并记住」，其它控件至少能把纠错记住。读不到选区时，默认可临时复制文字；剪贴板里若有图片、文件或未知格式，会保留原内容。临时复制前若组合键仍按着、或焦点已经离开目标窗口，会放弃这次读取。复制结果最多取 1024 字，随后把原来的文字、HTML 和 RTF 一并写回，并且只接受来自当前目标窗口的复制结果。词库页也可以先试一句，看定稿、命中次数，或导入导出词库。设置、词库和模板文件在空闲时若被外部改过，会自动重新载入。

## 按键触发与光标输出

两种触发方式，设置页「按住说话」里切换：

- **按住说话**：按下开始录音，松开立刻停止并识别（默认）。
- **按一下开关**：按一次开始，再按一次停止并识别，适合长句和边说边想。

听写只由按键或鼠标侧键触发，设置页和托盘都没有「开始听写」按钮。按键在「按键设置」里改：听写键、纠错键和模板键都可以点「按下新按键」后直接按一个新键或侧键（10 秒内捕获），或从「常用按键」下拉里选 `F1`–`F12`、`RightCtrl`、`Mouse4` / `Mouse5`；全局生效，不用切窗口。触发键会被吞掉，避免 F8 之类写进当前窗口，侧键也不会再触发浏览器前进后退。

开始录音时，光标右下方默认会出现一个 45×45 的暖橙色话筒图标，并轻微脉动，录音期间跟着鼠标移动；松开按键（或再按一次）立刻消失。可在按键设置里关掉这个提示，并把透明度调到 30%–100%，默认 70%。Windows 上用的是 `WH_KEYBOARD_LL` 全局低级键盘钩子（`src/hotkey.rs`），能同时拿到按下和抬起；注册式热键只有按下，做不了「按住说话」。

默认识别过程中就把草稿**差分写到当前光标位置**：保留相同前缀，退格删掉旧尾巴，再补上新尾巴。草稿只往后追加时立刻上屏；末尾改写会等 550ms 稳住再改。最终文本跳过这段等待，再对齐一次。上屏前会把控制字符收成空格。若修订会碰到表情或组合字符，就保留已经打出的文字。`SendInput` 必须整批送出，少送就停。焦点窗口变了，或听写过程中用户自己按键/点击，就停止改写，避免误删别处文字。Shift、Ctrl、Alt 或 Win 仍按着时也会停，避免把上屏变成快捷键。自己注入的 `SendInput` 不算用户操作。实现见 `src/insert.rs`（`SendInput` + `KEYEVENTF_UNICODE`）。可以在设置里关掉上屏。

定稿后若焦点仍在原处，按住 **Shift + 听写键** 可以重说上一段；松手后用新定稿替换。重说只在原生 Edit / Rich Edit 里进行，并且要能核对上一段原文。重说期间原稿留在原处。焦点变了、用户又动了键盘鼠标，或原生输入框里已经找不到上一段，就保留原稿。

模板键默认关闭。在「语音模板」页写好口令和正文后，按住模板键说整句口令才会展开；普通听写说同一句不会插入模板。口令匹配会把全角字母数字收成半角，正文可以换行，但不能夹其它控制字符。已有模板可以点「编辑」再保存覆盖。

流式草稿还要过一道能量门：按 40ms 窗口看最近 3 段，至少 2 段超过语音能量才刷新预览。音频仍送进解码器，最终文本不受这道门影响。

模型按需加载：按下按键先打开麦克风，再加载 SenseVoice + VAD，避免空闲卸载后丢掉句首。默认空闲 180 秒后卸载模型，下次按键再加载；把空闲卸载设为 0 则一直常驻。松开立即关流。快速再按时复用已经打开的麦克风，避免重开设备丢掉下一句的句首。

VAD 每次只喂 512 个采样（silero 的窗长）。不足一窗的尾部留到下次，结束时补零成整窗再 `flush()`，避免 sherpa-onnx 1.13.8 把多窗合成一次状态跳变，也避免尾窗被丢掉。

松开按键后会先收尾再识别：短按最多再收尾音，默认 800ms，可调到 5000ms；长按再收约 160ms 取回设备里尚未交出的帧。短句补录时状态栏和托盘都会提示正在补录尾音。安静按本场最大音量的比例判断，连续约 300ms 安静就提前结束。随后给 X-ASR 补 1.2 秒解码静音（不是墙上时钟空等），再取最终文本。调用 `vad.flush()` 关掉还开着的语音段；如果整段话太短、VAD 一个完整句子都没凑出来，就用这一段全部音频兜底。若收尾过程中已经再次按下，立刻停止收尾，把还在环形缓冲里的音频留给下一轮。

「按一下开关」模式可以打开静音自动停止：先确认有说话，再按本场最大音量的比例判断安静，静音达到设定毫秒就结束本轮，可设 800–10000 毫秒。自动停止后只再排空约 160ms 设备缓冲。默认关闭。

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
| X-ASR 480ms int8 | 官方包 `sherpa-onnx-x-asr-480ms-streaming-zipformer-transducer-zh-en-punct-int8-2026-06-05.tar.bz2` | `models download` 会下载并解出 encoder / decoder / joiner / tokens / bpe.model |

两个环境细节：走系统代理时要读 `HTTPS_PROXY`/`HTTP_PROXY`（ureq 不会自动读），根证书用 Windows 证书库（`rustls-native-certs`），否则公司代理的中间证书会报 `UnknownIssuer`。`HF_ENDPOINT` 可以切到镜像站。下载遇到 429/5xx 或连接中断会自动重试，未完成的文件留在 `.part`，旁边记下当前 sha256 状态，下次从断点续传时不用把已下载部分再读一遍。

## 桌面界面（CPUI 0.4）

除了命令行，同一套离线链路还提供了一个常驻托盘的图形程序，界面用 [CPUI](https://github.com/DEEIX-AI/cpui)（CPU 渲染的即时模式 UI）写成：

```powershell
cargo run --bin local-voice-ui
```

- **不显示控制台**：二进制带 `windows_subsystem = "windows"`，双击或从终端启动都只留托盘图标。
- **启动即后台**：只创建托盘和全局按键监听，不开窗口；从托盘菜单「打开设置」或再启动一次程序（单实例会把激活转过来）才显示设置页。
- **左右布局**：左边是固定导航（识别 / 按键设置 / 个人词库 / 语音模板 / 声纹 / 模型），右边是当前分区的主视图，底部状态栏。听写只由按键或鼠标侧键触发，界面里没有开始按钮。识别页可改语言、麦克风、线程数、VAD、数字写法、字母拼读、大写拼读、额外缩写、热词强度、实时草稿和空闲卸载，并显示当前草稿与最近一次识别。按键设置页可改预卷时长、缩写热词、选区备用读取、话筒提示、提示透明度和短句补录。
- **声纹录入**：和 Cindy 一样给出 3 段朗读文字（「今天上午我先整理一下这周的工作安排…」等），每段最多 30 秒、≥2 秒，可重录；点「生成并保存声纹」后复用会话里已加载的 VAD / 声纹模型，抽语音 → campplus 提特征 → 自一致校验 → 写 `voiceprint.json`，成功后自动打开声纹门控并把路径填好。严格度也在这一页。
- **设备列表**：识别页用 `cpal` 枚举出来的输入设备下拉框，默认「系统默认」，可刷新。声纹录音共用当前麦克风设置。
- **模型目录**：可在界面里改成任意路径；启动时先在配置的目录（默认 `%APPDATA%\local-voice\models`）找，缺哪个就点「下载缺失模型」从 HuggingFace 拉，下载过程显示百分比，失败会重试并从 `.part` 续传，边下边做 sha256 校验。声纹模型没有同校验和镜像，可填导入目录（本机若有 Cindy 的 `voice-models` 会自动填上）再点「从目录导入」。「检测模型」在后台重新算哈希，不卡住设置页。
- 托盘菜单：打开设置 / 暂停听写 / 退出。有未确认的改字候选时，还会出现「查看这次改字候选」。暂停后听写键暂时放行，再点「继续听写」恢复。听写、重说、听取模板口令和补录尾音时，托盘图标改成暖橙色并带声波，提示文字同步变化。普通权限下若前台是管理员窗口，状态栏会提示从托盘以管理员身份重启。关掉窗口只收起界面，程序继续留在托盘。
- 设置改动即时写盘（`settings.json`）。
- 没有控制台可看，诊断写进 `%APPDATA%\local-voice\app.log`：托盘就绪、按键注册、按键按下/抬起、录音开始/结束、错误。

听写在后台线程里跑：按下先开麦克风，再按需加载模型；麦克风采集（cpal）、X-ASR 流式草稿、VAD 断句、句子结束后按声纹门控决定是否采纳，结果通过 channel + `Waker` 回到 UI 线程，界面不阻塞。空闲超时后卸载模型。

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

覆盖：左侧 6 个导航项（没有「测试 / 关于」）、识别页没有「识别结果」、没有「开始听写」和「保存设置」按钮、识别页有设备和草稿开关、声纹朗读文字、词条用逗号分隔的列表、模型「检测模型」与错误态、切分区后的控件、添加词条落盘、改动自动落盘、声纹开关落盘。

## 模型清单

| 角色 | 文件 | 大小 | sha256 |
| --- | --- | --- | --- |
| ASR | `sensevoice-small-int8.onnx` | 239,233,841 | `c71f0ce0…cd51` |
| 词表 | `sensevoice-small-tokens.txt` | 315,894 | `f449eb28…a1dc` |
| VAD | `silero_vad.onnx` | 643,854 | `9e2449e1…1fd6` |
| 声纹 | `3dspeaker_campplus_zh_en_16k_advanced.onnx` | 28,281,164 | `aa3cfc16…ceba2` |
| 流式编码器 | `x-asr-encoder.int8.onnx` | 155,278,641 | `908596dc…eb1e` |
| 流式解码器 | `x-asr-decoder.onnx` | 11,309,084 | `a1cbc9ea…c257` |
| 流式 joiner | `x-asr-joiner.int8.onnx` | 2,581,422 | `aedb7fa6…63b3` |
| 流式词表 | `x-asr-tokens.txt` | 58,806 | `b818a608…a27c` |
| 流式 BPE | `x-asr-bpe.model` | 119,265 | `f87a3802…ca5f` |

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
- 桌面版：启动后只有托盘，再次启动会单实例转发并弹出设置页；左侧 6 项导航；设置改动自动写入 `settings.json`。
- 后台按键：无窗口状态下按配置键开始/停止采集；`toggle` 模式下第二次按下变成停止。
- 连续两段：先说长句、松开后再说短句，两条都能出结果。
- 按键捕获：界面里点「按下新按键」后按下目标键即可改全局热键。
- 数据目录：默认 `%APPDATA%\local-voice`；首次启动时若发现旧的 `%LOCALAPPDATA%\local-voice`，会整体搬过去。
- 光标话筒：按住按键时在光标右下方出现绿色话筒指示，松开即消失。
- 自动保存：改线程数后直接读 `settings.json` 即可看到新值。
- 光标输出：识别完成默认把文字输入到当前光标（`type_at_cursor` 开关控制）。
- HuggingFace：`models search` / `models files` 可用；`models download --source hf` 会下载并校验 SenseVoice、词表、VAD 和 X-ASR 流式模型（含 `bpe.model`），声纹模型需 `models import` 或 `models pull`。

## 限制

- 只做了 Windows x64 的动态库加载；macOS 上 Cindy 用的是系统 `SFSpeechRecognizer`，本项目不涉及。
- 没有做 Cindy 里的 LLM 润色（`refinementEnabled`）和个人词库学习——那两步依赖云端模型和会话状态，属于识别之后的产品逻辑。
- 声纹是「打分 + 阈值」的粗门控，不做真正的说话人分离/聚类（Cindy 也是同一套 campplus embedding）。
- 声纹模型没有 HuggingFace 同 sha256 镜像，`models download --source hf` 会跳过它，需要 `models import` 或 `models pull`。
- 按住说话的全局钩子只在 Windows 实现；其它平台 `HoldListener::start` 直接返回错误。
- 光标输入用 `SendInput`（`KEYEVENTF_UNICODE`）。提权窗口（管理员终端、管理员 IDE 等）只有同等级进程才能注入输入，所以 UI 启动时若未提权会自动用 `runas` 以管理员身份重启；UAC 被拒时继续以普通权限运行，托盘菜单也提供「以管理员身份重启」，输入到提权窗口时会提示。
- 模型需要自己提供下载地址：`models download` 按 `<base>/voice-models/<sha256>.<ext>` 取文件，仓库不附带 240MB 权重。
