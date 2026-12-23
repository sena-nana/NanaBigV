//! 本地 JSON 持久化。
//!
//! 文件名、顶层键和 camelCase 字段沿用 Tauri 版，同一应用标识解析到同一个数据
//! 目录，旧数据可以直接读取。读取失败时把坏文件改名保留，不用默认值覆盖。

use crate::clock::now_ms;
use crate::config::{
    AppSettings, GenerationRecord, LiveAssistConfig, MAX_GENERATION_RECORDS, default_config,
};
use crate::memory::{MemoryStoreSnapshot, empty_memory};
use crate::provider::ProviderConfig;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const CONFIG: (&str, &str) = ("live-assist.json", "liveAssistConfig");
const RECORDS: (&str, &str) = ("generation-records.json", "records");
const MEMORY: (&str, &str) = ("memory.json", "memory");
const PROVIDER: (&str, &str) = ("provider-settings.json", "provider");
const SETTINGS: (&str, &str) = ("app-settings.json", "settings");

pub struct Storage {
    dir: PathBuf,
}

/// 启动时读到的全部数据，以及需要告诉操作者的问题。
pub struct Loaded {
    pub config: LiveAssistConfig,
    pub records: Vec<GenerationRecord>,
    pub memory: MemoryStoreSnapshot,
    pub provider: ProviderConfig,
    pub settings: AppSettings,
    pub problems: Vec<String>,
}

impl Storage {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn load(&self) -> Loaded {
        let mut problems = Vec::new();
        let mut config: LiveAssistConfig = self
            .read(CONFIG, &mut problems)
            .unwrap_or_else(default_config);
        let legacy_records = config.normalize();

        let mut records: Vec<GenerationRecord> =
            self.read(RECORDS, &mut problems).unwrap_or_else(|| {
                legacy_records
                    .into_iter()
                    .filter(|record| !record.id.starts_with("record-default-"))
                    .collect()
            });
        records.truncate(MAX_GENERATION_RECORDS);

        let mut memory: MemoryStoreSnapshot = self
            .read(MEMORY, &mut problems)
            .unwrap_or_else(empty_memory);
        if memory.has_sample_data() {
            // 旧版首次启动会写入虚构的主播和观众画像；备份后剔除，避免污染生成。
            let source = self.dir.join(MEMORY.0);
            match fs::copy(&source, self.dir.join("memory.sample-backup.json")) {
                Ok(_) => {
                    memory.remove_sample_data();
                    if let Err(error) = self.save_memory(&memory) {
                        problems.push(format!("清理旧版示例记忆失败：{error}"));
                    }
                }
                Err(error) => problems.push(format!("备份旧版示例记忆失败：{error}")),
            }
        }

        Loaded {
            config,
            records,
            memory,
            provider: self.read(PROVIDER, &mut problems).unwrap_or_default(),
            settings: self.read(SETTINGS, &mut problems).unwrap_or_default(),
            problems,
        }
    }

    pub fn save_config(&self, config: &LiveAssistConfig) -> io::Result<()> {
        self.write(CONFIG, config)
    }

    pub fn save_records(&self, records: &[GenerationRecord]) -> io::Result<()> {
        self.write(RECORDS, &records)
    }

    pub fn save_memory(&self, memory: &MemoryStoreSnapshot) -> io::Result<()> {
        self.write(MEMORY, memory)
    }

    pub fn save_provider(&self, provider: &ProviderConfig) -> io::Result<()> {
        self.write(PROVIDER, provider)
    }

    pub fn save_settings(&self, settings: &AppSettings) -> io::Result<()> {
        self.write(SETTINGS, settings)
    }

    fn read<T: DeserializeOwned>(
        &self,
        (file, key): (&str, &str),
        problems: &mut Vec<String>,
    ) -> Option<T> {
        let path = self.dir.join(file);
        let raw = match fs::read(&path) {
            Ok(raw) => raw,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return None,
            Err(error) => {
                problems.push(format!("读取 {file} 失败：{error}"));
                return None;
            }
        };
        let parsed = serde_json::from_slice::<Map<String, Value>>(&raw)
            .map_err(|error| error.to_string())
            .and_then(|mut root| match root.remove(key) {
                None => Ok(None),
                Some(value) => serde_json::from_value(value)
                    .map(Some)
                    .map_err(|error| error.to_string()),
            });
        match parsed {
            Ok(value) => value,
            Err(error) => {
                let kept = format!("{file}.unreadable-{}", now_ms());
                problems.push(match fs::rename(&path, self.dir.join(&kept)) {
                    Ok(()) => {
                        format!("{file} 无法解析，已改用默认值，原文件保留为 {kept}（{error}）")
                    }
                    Err(rename) => format!("{file} 无法解析（{error}），且无法备份：{rename}"),
                });
                None
            }
        }
    }

    /// 先写临时文件再替换，避免写到一半退出留下半个文件。
    fn write<T: Serialize + ?Sized>(&self, (file, key): (&str, &str), value: &T) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        let mut root = Map::new();
        root.insert(key.to_string(), serde_json::to_value(value)?);
        let staged = self.dir.join(format!("{file}.tmp"));
        fs::write(&staged, serde_json::to_vec_pretty(&root)?)?;
        fs::rename(staged, self.dir.join(file))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    fn storage() -> Storage {
        let dir = std::env::temp_dir().join(format!(
            "bigv-storage-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        Storage::new(dir)
    }

    #[test]
    fn missing_files_load_defaults_without_problems() {
        let loaded = storage().load();
        assert!(loaded.problems.is_empty());
        assert!(loaded.records.is_empty());
        assert!(loaded.memory.audience_profiles.is_empty());
    }

    #[test]
    fn unreadable_file_is_kept_and_reported() {
        let storage = storage();
        fs::write(storage.dir.join(CONFIG.0), b"{ broken").unwrap();

        let loaded = storage.load();

        assert_eq!(loaded.problems.len(), 1);
        assert_eq!(loaded.config, default_config());
        let kept = fs::read_dir(&storage.dir)
            .unwrap()
            .filter_map(Result::ok)
            .any(|entry| entry.file_name().to_string_lossy().contains("unreadable"));
        assert!(kept);
    }

    #[test]
    fn settings_saved_before_voice_input_still_load() {
        let settings: AppSettings = serde_json::from_str(
            r#"{"appearance":"light","echoLiveUrl":"ws://x","echoLiveAutoConnect":true}"#,
        )
        .unwrap();
        assert_eq!(
            settings,
            AppSettings {
                appearance: crate::config::Appearance::Light,
                echo_live_url: "ws://x".into(),
                echo_live_auto_connect: true,
                ..AppSettings::default()
            }
        );
        assert!(settings.voice_input);
    }

    #[test]
    fn legacy_tauri_store_is_read_and_migrated() {
        let storage = storage();
        fs::write(
            storage.dir.join(CONFIG.0),
            include_bytes!("../testdata/legacy-live-assist.json"),
        )
        .unwrap();
        fs::write(
            storage.dir.join(MEMORY.0),
            include_bytes!("../testdata/legacy-memory.json"),
        )
        .unwrap();

        let loaded = storage.load();

        assert_eq!(loaded.problems, Vec::<String>::new());
        // 停用的观众组不再单独存开关，而是从方案里移除。
        assert_eq!(loaded.config.plans[0].audience_group_ids, ["group-support"]);
        assert!(
            loaded
                .config
                .meme_library
                .disabled_memes
                .contains(&"过期梗".to_string())
        );
        // 旧的生成记录搬到独立文件，示例记录不保留。
        assert_eq!(loaded.records.len(), 1);
        assert_eq!(loaded.records[0].id, "record-real");
        // 当时还没有场次和话轮。
        assert_eq!((loaded.records[0].session, loaded.records[0].turn), (0, 0));
        assert!(loaded.records[0].quote.is_empty());
        // 示例画像被剔除，自己写入的事实保留，原文件有备份。
        assert!(loaded.memory.audience_profiles.is_empty());
        assert_eq!(loaded.memory.long_term_facts.len(), 1);
        assert_eq!(loaded.memory.long_term_facts[0].id, "mem-write-1");
        assert!(storage.dir.join("memory.sample-backup.json").exists());
    }

    #[test]
    fn saved_data_round_trips() {
        let storage = storage();
        let mut config = default_config();
        config.plans[0].title = "改过的标题".into();
        storage.save_config(&config).unwrap();
        assert_eq!(storage.load().config, config);
    }
}
