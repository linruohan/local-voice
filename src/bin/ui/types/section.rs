#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Section {
    Recognition,
    HoldKey,
    Dictionary,
    Snippets,
    Voiceprint,
    Models,
}

impl Section {
    pub(crate) const ALL: [Section; 6] = [
        Section::Recognition,
        Section::HoldKey,
        Section::Dictionary,
        Section::Snippets,
        Section::Voiceprint,
        Section::Models,
    ];

    pub(crate) fn label(&self) -> &'static str {
        match self {
            Section::Recognition => "识别",
            Section::HoldKey => "按键设置",
            Section::Dictionary => "个人词库",
            Section::Snippets => "语音模板",
            Section::Voiceprint => "声纹",
            Section::Models => "模型",
        }
    }
}
