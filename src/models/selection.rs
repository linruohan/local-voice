//! Selectable model set and the download catalogue shown in the UI and CLI.

use super::{asset, Asset, Role, Store, ASSETS};

/// Offline ASR model used for final text. X-ASR only draws the live draft.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AsrModel {
    SenseVoice,
    Qwen3,
}

impl AsrModel {
    pub const ALL: [AsrModel; 2] = [AsrModel::SenseVoice, AsrModel::Qwen3];

    pub fn id(self) -> &'static str {
        match self {
            AsrModel::SenseVoice => "sensevoice",
            AsrModel::Qwen3 => "qwen3-0.6b",
        }
    }

    pub fn label(self) -> &'static str {
        self.id()
    }

    /// Canonical model id for a settings value. Accepts legacy spellings
    /// (old display labels, "qwen3", uppercase) so a reload never depends on
    /// a name that was saved by an older build; unknown values return None.
    pub fn canonical(id: &str) -> Option<&'static str> {
        let key = id.trim().to_ascii_lowercase();
        let compact: String = key
            .chars()
            .filter(|ch| !ch.is_whitespace() && *ch != '_')
            .collect();
        match compact.as_str() {
            "sensevoice"
            | "sensevoice-small"
            | "sensevoice-small(int8)"
            | "sensevoice-small-int8" => Some("sensevoice"),
            "qwen3-0.6b"
            | "qwen3"
            | "qwen3-asr"
            | "qwen3-asr0.6b"
            | "qwen3-asr0.6b(int8)"
            | "qwen3-asr-0.6b"
            | "qwen3-0.6b(int8)" => Some("qwen3-0.6b"),
            "x-asr" | "xasr" | "x-asr480ms" | "x-asr480ms流式草稿(int8)" => Some("x-asr"),
            _ => None,
        }
    }

    pub fn from_id(id: &str) -> Self {
        match Self::canonical(id) {
            Some("qwen3-0.6b") => AsrModel::Qwen3,
            _ => AsrModel::SenseVoice,
        }
    }

    pub fn roles(self) -> &'static [Role] {
        match self {
            AsrModel::SenseVoice => &[Role::AsrModel, Role::AsrTokens],
            AsrModel::Qwen3 => &[
                Role::Qwen3Conv,
                Role::Qwen3Encoder,
                Role::Qwen3Decoder,
                Role::Qwen3Vocab,
                Role::Qwen3Merges,
                Role::Qwen3TokenizerConfig,
            ],
        }
    }

    pub fn assets(self) -> impl Iterator<Item = &'static Asset> {
        ASSETS
            .iter()
            .filter(move |item| self.roles().contains(&item.role))
    }

    pub fn bytes(self) -> u64 {
        self.assets().map(|item| item.bytes).sum()
    }

    pub fn installed(self, store: &Store) -> bool {
        self.assets().all(|item| store.is_installed(item))
    }

    pub fn other(self) -> AsrModel {
        match self {
            AsrModel::SenseVoice => AsrModel::Qwen3,
            AsrModel::Qwen3 => AsrModel::SenseVoice,
        }
    }

    /// Usable model for local dictation: the preferred one when it is enabled
    /// and installed, otherwise the other one. `None` when neither can run.
    pub fn effective(store: &Store, preferred: &str, disabled: &[String]) -> Option<AsrModel> {
        let first = AsrModel::from_id(preferred);
        for model in [first, first.other()] {
            let off = disabled.iter().any(|id| id == model.id());
            if !off && model.installed(store) {
                return Some(model);
            }
        }
        None
    }

    pub fn disabled(id: &str, disabled: &[String]) -> bool {
        disabled.iter().any(|item| item == id)
    }
}

/// Groups of models the download page lists, Voxt-style: each entry names
/// the files it covers and whether a button can fetch it.
pub struct CatalogModel {
    pub id: &'static str,
    pub label: &'static str,
    pub detail: &'static str,
    pub roles: &'static [Role],
    pub download: bool,
    pub needs_vad: bool,
}

pub const CATALOG: &[CatalogModel] = &[
    CatalogModel {
        id: "sensevoice",
        label: "sensevoice",
        detail: "SenseVoice-small (int8)，离线定稿识别模型，中英日韩粤，约 228 MB",
        roles: &[Role::AsrModel, Role::AsrTokens],
        download: true,
        needs_vad: true,
    },
    CatalogModel {
        id: "qwen3-0.6b",
        label: "qwen3-0.6b",
        detail: "Qwen3-ASR 0.6B (int8)，可选离线定稿模型，更强中英混说和方言，约 940 MB",
        roles: &[
            Role::Qwen3Conv,
            Role::Qwen3Encoder,
            Role::Qwen3Decoder,
            Role::Qwen3Vocab,
            Role::Qwen3Merges,
            Role::Qwen3TokenizerConfig,
        ],
        download: true,
        needs_vad: true,
    },
    CatalogModel {
        id: "x-asr",
        label: "x-asr",
        detail: "X-ASR 480ms 流式草稿 (int8)，只画实时草稿，定稿走上面的离线模型，约 163 MB",
        roles: &[
            Role::StreamEncoder,
            Role::StreamDecoder,
            Role::StreamJoiner,
            Role::StreamTokens,
            Role::StreamBpe,
        ],
        download: true,
        needs_vad: false,
    },
    CatalogModel {
        id: "vad",
        label: "silero VAD",
        detail: "断句和语音活动检测，约 0.6 MB",
        roles: &[Role::Vad],
        download: true,
        needs_vad: false,
    },
    CatalogModel {
        id: "speaker",
        label: "3D-Speaker campplus 声纹",
        detail: "声纹门控和录入用，约 27 MB，无 HuggingFace 镜像",
        roles: &[Role::Speaker],
        download: false,
        needs_vad: false,
    },
];

impl CatalogModel {
    pub fn assets(&self) -> impl Iterator<Item = &'static Asset> {
        let roles = self.roles;
        ASSETS.iter().filter(move |item| roles.contains(&item.role))
    }

    pub fn bytes(&self) -> u64 {
        self.assets().map(|item| item.bytes).sum()
    }

    pub fn installed(&self, store: &Store) -> bool {
        self.assets().all(|item| store.is_installed(item))
    }

    pub fn partial(&self, store: &Store) -> bool {
        !self.installed(store) && self.assets().any(|item| store.is_present(item))
    }

    pub fn missing_names(&self, store: &Store) -> usize {
        self.assets()
            .filter(|item| !store.is_installed(item))
            .count()
    }
}

pub fn catalog_model(id: &str) -> Option<&'static CatalogModel> {
    CATALOG.iter().find(|entry| entry.id == id)
}

pub fn catalog_bytes(store: &Store, entry: &CatalogModel) -> u64 {
    entry
        .assets()
        .filter(|item| !store.is_installed(item))
        .map(|item| item.bytes)
        .sum()
}

/// Assets of one catalogue entry (VAD included for ASR entries that need it).
pub fn entry_assets(entry: &CatalogModel) -> Vec<&'static Asset> {
    let mut list: Vec<&'static Asset> = entry.assets().collect();
    if entry.needs_vad {
        let vad = asset(Role::Vad);
        if !list.iter().any(|item| item.file == vad.file) {
            list.push(vad);
        }
    }
    list
}
