## 已验证

在同一台机器上用 Cindy 自带的 1.13.8 动态库和四个模型实测：

- `doctor`：`sherpa 1.13.8`，`abi ok`，四个模型 `ok`。
- 7.25s 中文语音：`今天天气不错。我们下午3点开会。记得带上笔记本、电脑。`，逐段声纹分约 0.85 / 0.93 / 0.94；JSON 时间戳按原 WAV 位置给出。
- 换一个发音人（同一段声纹库）：声纹分 0.35，整段被丢弃，`rejected_seconds` 3.39。
- `cargo test` 覆盖切分、拼接、标签清理、重采样抗混叠、余弦、ABI 尺寸、采集环和界面自动保存。
- 声音优化前后对比（同一台机器、同一份 SenseVoice 模型、两个 `--home` 只差 `sound_clean` 且都没有词库）：
  - `sample.wav`（7.25s）开、关都是 `今天天气不错。我们下午3点开会。记得带上笔记本、电脑。`；`other.wav`（英语 4.2s）开、关都是 `This is a different speaker talking about the weather and the weekend plan.`。
  - 把 `sample.wav` 压到 −25 dB 另存 WAV：开着是 `今天天气不错。我们下午3点开会。…`，关掉掉成 `天天气不错…`（各跑三遍都稳定）。
  - 叠 −35 dBFS 的 50 Hz 嗡声（含 100 Hz 二次谐波）：开着仍认出 `今天天气不错`、`我们下午3点开会` 两句；这一档下关掉也能认出前两句，差别只在第三句的顿号（开着 `笔记本电脑`，关掉 `笔记本、电脑`）。
  - `long.wav`（210s、57 段）开、关只有 3 段不同：段 5 和 36 是同一句的逗号有无互换，段 47 的「长音频」两种都没认对、错法不同；其余 54 段逐字一致。
  - 开、关声音优化，逐段声纹分完全相同（0.1233 / 0.0741 / 0.1099）：门控读的是原始音频。
- 流式模式定稿：`mic::flow_tests` 里 VAD 段交给识别线程，Final 由定稿模型（SenseVoice / Qwen3-ASR 0.6B）重新识别出那一条；长篇听写两段只出一个 Final，中途不出字。
- 桌面版：启动后只有托盘，再次启动会单实例转发并弹出设置页；左侧 6 项导航；设置改动自动写入 `settings.json`。
- 后台按键：无窗口状态下按配置键开始/停止采集；`toggle` 模式下第二次按下变成停止。
- 连续两段：先说长句、松开后再说短句，两条都能出结果。
- 按键捕获：界面里点「按下新按键」后按下目标键即可改全局热键。
- 数据目录：默认 `%APPDATA%\local-voice`；首次启动时若发现旧的 `%LOCALAPPDATA%\local-voice`，会整体搬过去。
- 光标话筒：按住按键时在光标右下方出现暖橙色话筒指示，松开即消失。
- 自动保存：改线程数后直接读 `settings.json` 即可看到新值。
- 光标输出：识别完成默认把文字输入到当前光标（`type_at_cursor` 开关控制）。
- HuggingFace：`models search` / `models files` 可用；`models download --source hf`（或 `models download --model qwen3-0.6b` 等单模型）会下载并校验 SenseVoice、Qwen3-ASR 0.6B、VAD 和 X-ASR 流式模型（含 `bpe.model`），自动回退 `hf-mirror.com`；声纹模型需 `models import` 或 `models pull`。

