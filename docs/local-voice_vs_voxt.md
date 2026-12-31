import {
Callout,
Card,
CardBody,
CardHeader,
Divider,
Grid,
H1,
H2,
H3,
Pill,
Row,
Stack,
Stat,
Table,
Text,
useState,
} from "cursor/canvas";

type Tab = "overview" | "dictation" | "models" | "windows" | "choose";

const TABS: { id: Tab; label: string }[] = [
{ id: "overview", label: "总览" },
{ id: "dictation", label: "听写链路" },
{ id: "models", label: "模型与后处理" },
{ id: "windows", label: "Windows" },
{ id: "choose", label: "怎么选" },
];

export default function LocalVoiceVsVoxt() {
const [tab, setTab] = useState<Tab>("overview");

return (
<Stack gap={20}>
<Stack gap={8}>
<H1>local-voice 与 Voxt 对比</H1>
<Text tone="secondary">
对照 D:\codehub\local-voice 与 D:\codehub\sglang-omni\Voxt
的产品文档和实现说明。日期 2026-12-26。两边都是系统级听写工具，没有共享代码。
</Text>
</Stack>

      <Row gap={8} wrap>
        {TABS.map((item) => (
          <Pill
            key={item.id}
            active={tab === item.id}
            onClick={() => setTab(item.id)}
          >
            {item.label}
          </Pill>
        ))}
      </Row>

      {tab === "overview" && <Overview />}
      {tab === "dictation" && <Dictation />}
      {tab === "models" && <Models />}
      {tab === "windows" && <Windows />}
      {tab === "choose" && <Choose />}
    </Stack>

);
}

function Overview() {
return (
<Stack gap={20}>
<Callout tone="info" title="同一类产品，两条路线">
两者都在任意 App 里用快捷键说话、把文字送到光标。local-voice
走 Windows CPU 离线识别加确定性纠偏。Voxt 走本机大模型识别，再用语言模型整理、翻译和改写。
</Callout>

      <Grid columns={4} gap={12}>
        <Stat value="0.5.0" label="local-voice" />
        <Stat value="2.2.0" label="Voxt" />
        <Stat value="Windows" label="local-voice 主平台" />
        <Stat value="macOS" label="Voxt 主平台" />
      </Grid>

      <H2>产品定位</H2>
      <Table
        headers={["维度", "local-voice", "Voxt"]}
        rows={[
          ["一句话", "Cindy 本地语音输入的 Rust 重写", "SGLang-Omni 团队的系统级语音入口"],
          ["主平台", "Windows x64", "macOS 15+，Apple 芯片"],
          ["其它平台", "热键和上屏只做了 Windows", "Windows 有独立安装包和 helper"],
          ["许可", "MIT", "Apache-2.0"],
          ["界面", "托盘 + CPUI 设置页，6 个分区", "Go + MyGo 主窗口，侧栏含历史、会议、笔记等"],
          ["命令行", "完整 CLI：doctor、转写、词库、麦克风", "应用在跑时可 transcribe、导入词典"],
          ["数据目录", "%APPDATA%\\local-voice", "Mac：Application Support；模型另放"],
        ]}
        striped
      />

      <H2>功能覆盖</H2>
      <Table
        headers={["能力", "local-voice", "Voxt"]}
        rows={[
          ["听写到光标", "有", "有"],
          ["说话时出草稿", "差分写入当前光标", "录音浮窗显示实时文字"],
          ["按住说话", "默认", "可改成长按"],
          ["点按开关", "可切换", "默认"],
          ["Esc 取消", "焦点变化或用户操作会停上屏", "默认可取消，取消键可改"],
          ["个人词库", "错法替换 + 热词 + 自动学习", "词条给识别和语言模型；可从改正里建议"],
          ["语音模板", "独立模板键展开口令", "有 Snippets 页"],
          ["声纹", "录入后按阈值丢弃别人的话", "会议里可选 CAM++ 对远端说话人，默认关"],
          ["LLM 润色", "未做", "去口头语、补标点，可按应用换提示词"],
          ["翻译", "无", "22 种目标语言"],
          ["改写助手", "选区纠错窗，改识别错字", "选中文本后口述要求，答案留在卡片"],
          ["会议字幕", "无", "麦克风 + 系统声，会后校对和总结"],
          ["笔记 / 历史重试", "状态栏留最近提示", "完整历史，失败可从录音重试并导出"],
          ["文件转写", "WAV，CLI 与切窗报告", "音频和视频转 SRT 或纯文本"],
          ["云端识别", "无", "OpenAI、豆包、阿里云等"],
        ]}
        striped
        stickyHeader
      />

      <Grid columns={2} gap={12}>
        <Card>
          <CardHeader>local-voice 更重的部分</CardHeader>
          <CardBody>
            <Stack gap={6}>
              <Text>按住说话、预卷、尾音补录、松手后补解码静音。</Text>
              <Text>草稿差分上屏，用户一动键盘鼠标就停。</Text>
              <Text>词库学习规则细：两次确认、虚词不学、字母拼读不入库。</Text>
              <Text>声纹门控、密码框不读、提权窗口提示。</Text>
            </Stack>
          </CardBody>
        </Card>
        <Card>
          <CardHeader>Voxt 更重的部分</CardHeader>
          <CardBody>
            <Stack gap={6}>
              <Text>识别、翻译、改写三套快捷键，录音中可切换模式。</Text>
              <Text>语言模型整理，应用增强可在插入后自动回车。</Text>
              <Text>会议、笔记、历史、答案卡片和语音追问。</Text>
              <Text>本机模型、云 ASR、本机或在线 LLM 可分开选。</Text>
            </Stack>
          </CardBody>
        </Card>
      </Grid>
    </Stack>

);
}

function Dictation() {
return (
<Stack gap={20}>
<H2>一次听写怎么走</H2>
<Grid columns={2} gap={12}>
<Stack gap={8}>
<H3>local-voice</H3>
<Text>
按下听写键 → 先开麦克风并留下约 400 ms 预卷 → 加载 X-ASR →
480 ms 流式草稿差分上屏 → 松开或 VAD 断句 → 补尾音和静音解码 →
规则后处理 → 定稿对齐光标。
</Text>
<Text tone="secondary">
默认识别过程就把草稿写进当前输入框。关掉草稿后，最终文本仍可走流式模型。
</Text>
</Stack>
<Stack gap={8}>
<H3>Voxt</H3>
<Text>
点按快捷键 → 录音浮窗 → 本机 MLX 服务或云 ASR → 可选语言模型整理 →
粘贴到当时前台 App。长录音边说边识别已经说完的部分。
</Text>
<Text tone="secondary">
没有可编辑光标时，结果进答案卡片并复制到剪贴板。有选区时先等用户点替换。
</Text>
</Stack>
</Grid>

      <H2>交互细节</H2>
      <Table
        headers={["项目", "local-voice", "Voxt"]}
        rows={[
          ["默认快捷键", "F8，可改成 F1–F12、RightCtrl、鼠标侧键", "Mac 默认右 Option；可改 fn、组合键、鼠标键"],
          ["触发键是否吞掉", "吞掉，避免 F8 写进窗口", "点按修饰键通常不吞；组合键和鼠标键会吞"],
          ["实时文字位置", "直接改当前输入框", "浮窗一行预览，定稿后再插入"],
          ["上屏方式", "SendInput Unicode，按前缀差分退格重打", "helper 粘贴，Windows 用 Ctrl+V 并核对 UIA"],
          ["重说上一段", "Shift + 听写键，仅原生 Edit / Rich Edit", "历史可重试；⌃⌥V 再贴上一条"],
          ["空闲卸载", "默认 180 秒", "闲置 10 分钟"],
          ["模型预热", "桌面启动后后台预热一次", "启动和改模型时先加载"],
          ["失败处理", "写 app.log，状态栏提示", "保留录音，历史里重试"],
        ]}
        striped
      />

      <H2>插入与安全</H2>
      <Table
        headers={["项目", "local-voice", "Voxt"]}
        rows={[
          ["焦点变化", "停止改写，避免删别处文字", "仍在原 App 则宽松插入；换了 App 则严格判断"],
          ["密码框", "不读取", "任何 App 都不插入"],
          ["用户自己打字", "停止上屏", "录音中 Return 可结束；Esc 可取消"],
          ["剪贴板", "纠错读取选区后还原文字、HTML、RTF", "粘贴后还原；图片和延迟渲染有专门处理"],
          ["管理员窗口", "普通权限无法注入，可提权重启", "Windows helper 走 UIA 与粘贴"],
        ]}
        striped
      />
    </Stack>

);
}

function Models() {
return (
<Stack gap={20}>
<H2>识别模型</H2>
<Table
headers={["项目", "local-voice", "Voxt"]}
rows={[
["默认听写模型", "X-ASR 480ms 流式 Zipformer int8", "Qwen3-ASR 1.7B 8bit，含草稿约 3.2 GB"],
["备选", "SenseVoice-small int8，约 239 MB", "0.6B Qwen、Whisper、Parakeet、SenseVoice、Nemotron、MOSS 等"],
["运行时", "sherpa-onnx 1.13.8 + CPU onnxruntime", "SGLang-Omni MLX 原生服务，不用 Python"],
["热词", "有 bpe.model 时 modified beam search，每场最多 24 个", "Qwen3-ASR 使用词典；其它本地模型多半不用词典"],
["投机解码", "无", "Qwen3-ASR、MOSS、Whisper Large v3 可加草稿模型"],
["VAD", "silero，512 采样一窗", "silero；另有能量门"],
["语言", "zh / en / ja / ko / yue", "随模型变化；Qwen3-ASR 含 30 种语言和中文方言"],
]}
striped
/>

      <H2>local-voice 模型体积</H2>
      <Text tone="secondary" size="small">
        来源：local-voice README 模型清单。仓库不附带权重。
      </Text>
      <Table
        headers={["角色", "大约体积"]}
        columnAlign={["left", "right"]}
        rows={[
          ["X-ASR 编码器 int8", "148 MB"],
          ["X-ASR 解码器", "11 MB"],
          ["X-ASR joiner int8", "2.5 MB"],
          ["SenseVoice int8", "228 MB"],
          ["silero VAD", "0.6 MB"],
          ["campplus 声纹", "27 MB"],
        ]}
      />

      <H2>识别之后</H2>
      <Grid columns={2} gap={12}>
        <Card>
          <CardHeader>local-voice：规则后处理</CardHeader>
          <CardBody>
            <Stack gap={6}>
              <Text>清理 SenseVoice 语言和情绪标签，中英混排拼接。</Text>
              <Text>合并拆开的字母，口语数字收成阿拉伯数字。</Text>
              <Text>按词库长错法优先替换；中文定稿可补句号。</Text>
              <Text>改字观察约 12 秒，确认后才写入词库。</Text>
              <Text>口述更正、近音召回、字面替换都在本地完成。</Text>
            </Stack>
          </CardBody>
        </Card>
        <Card>
          <CardHeader>Voxt：词典加语言模型</CardHeader>
          <CardBody>
            <Stack gap={6}>
              <Text>词典让识别提前知道人名和术语，并约束输出写法。</Text>
              <Text>语言模型去掉口头语和半截话，补标点。</Text>
              <Text>应用增强可按 App 或网站换提示词。</Text>
              <Text>从历史和用户改正里建议新词；部分英文拼写可自动加入。</Text>
              <Text>没有语言模型时，转录直接插入识别原文。</Text>
            </Stack>
          </CardBody>
        </Card>
      </Grid>

      <Divider />

      <H2>词库差异</H2>
      <Table
        headers={["项目", "local-voice", "Voxt"]}
        rows={[
          ["存储", "dictionary.json", "SQLite 资料库，可导入 CSV / TXT / 旧版 JSON"],
          ["错法", "每个词条挂多种 variant，长错法优先", "aliases；个人词典 Markdown 进入 LLM 提示词"],
          ["学习", "同一改法出现两次才生效；单字和虚词停在候选", "建议为主；高置信英文产品名可自动加入"],
          ["热词来源", "术语表、词库、候选别名、光标附近用词", "已启用词条；远程 MOSS 最多送 20 个热词"],
          ["开关", "可关纠偏和自动学习", "词条可单独启用"],
        ]}
        striped
      />
    </Stack>

);
}

function Windows() {
return (
<Stack gap={20}>
<Callout tone="warning" title="当前这台机器是 Windows">
local-voice 按 Windows CPU 听写来做。Voxt 的公开下载和安装文档仍以
macOS 为主；Windows 包在仓库里，本机识别依赖 NVIDIA GPU。
</Callout>

      <H2>Windows 上门槛</H2>
      <Table
        headers={["项目", "local-voice", "Voxt Windows"]}
        rows={[
          ["安装", "cargo 构建，或自行取 DLL 和模型", "NSIS，装到 %LOCALAPPDATA%\\Programs\\Voxt"],
          ["推理设备", "CPU", "NVIDIA GPU，计算能力 ≥ 7.5，CUDA 13 驱动"],
          ["本机运行时", "sherpa-onnx DLL，体积小", "omni 目录约 960 MB，含 MLX CUDA"],
          ["无 GPU 时", "照常识别", "服务加载失败，提示没有可用 NVIDIA GPU"],
          ["首次加载", "doctor 显示十几毫秒级 DLL 就绪，模型随后加载", "冷启动编译 kernel，文档写 Qwen3-ASR 约 1.5 分钟"],
          ["本机 ASR 名单", "X-ASR、SenseVoice", "Qwen3-ASR、Silero、Whisper Turbo、Parakeet、SenseVoice、Cohere、Nemotron、MOSS"],
          ["Windows 未打包", "LLM、TTS 本来就没有", "声纹编码器和语音合成运行时未构建"],
          ["签名", "本地构建", "当前 Windows 安装包未签名，SmartScreen 可能拦截"],
          ["远程识别备选", "无", "可把语音服务指到本机 WSL 里的 sgl-omni，或任意兼容端点"],
        ]}
        striped
      />

      <H2>Windows 实现对照</H2>
      <Table
        headers={["层", "local-voice", "Voxt"]}
        rows={[
          ["采集", "cpal", "helper-windows WASAPI"],
          ["热键", "WH_KEYBOARD_LL 低级钩子", "helper 热键识别，支持点按和长按"],
          ["读焦点", "Win32 原生控件，必要时临时复制", "UI Automation"],
          ["插入", "SendInput 逐字，适合差分改草稿", "粘贴后用 UIA 核对是否写入"],
          ["系统声", "不录系统播放", "会议可录对方声音"],
        ]}
        striped
      />

      <Text tone="secondary">
        Voxt Windows 细节来自 Voxt/docs/windows-packaging.md 和
        helper-windows。公开 README 仍写「Voxt for Mac」。
      </Text>
    </Stack>

);
}

function Choose() {
return (
<Stack gap={20}>
<H2>按目标选择</H2>
<Table
headers={["目标", "更贴近"]}
rows={[
["Windows 无独立显卡，只要离线听写", "local-voice"],
["对齐 Cindy 的模型和识别参数", "local-voice"],
["识别结果要可预期，不想经过语言模型", "local-voice"],
["只要自己的声音被写成字", "local-voice 声纹门控"],
["Mac 上要更高识别准确率和实时大模型", "Voxt"],
["听写后还要翻译、改写、开会记字幕", "Voxt"],
["接受 GPU，并希望换 Qwen3-ASR 等更大模型", "Voxt"],
["识别失败后要从录音重试", "Voxt"],
]}
/>

      <H2>可以互相借鉴的点</H2>
      <Grid columns={2} gap={12}>
        <Card>
          <CardHeader>local-voice 可看 Voxt 的</CardHeader>
          <CardBody>
            <Stack gap={6}>
              <Text>完整历史、失败保留录音、从录音重试。</Text>
              <Text>长录音边说边定稿，缩短松手后等待。</Text>
              <Text>没有光标时把结果留在卡片里，避免丢字。</Text>
              <Text>文件转写覆盖更多音频和视频格式。</Text>
            </Stack>
          </CardBody>
        </Card>
        <Card>
          <CardHeader>Voxt 可看 local-voice 的</CardHeader>
          <CardBody>
            <Stack gap={6}>
              <Text>Windows CPU 离线链路，不绑 NVIDIA。</Text>
              <Text>草稿直接差分进输入框，少一次粘贴。</Text>
              <Text>中文错词学习规则更保守，减少误替换。</Text>
              <Text>声纹门控可挡住别人对着麦克风说话。</Text>
            </Stack>
          </CardBody>
        </Card>
      </Grid>

      <Callout tone="neutral" title="结论">
        在这台 Windows 机器上，local-voice 是能直接跑起来的离线听写。Voxt
        是功能更完整的语音入口，主战场在 Mac；Windows 版要 NVIDIA GPU，并且公开文档仍按
        Mac 产品来写。
      </Callout>
    </Stack>

);
}
