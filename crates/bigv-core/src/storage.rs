//! 本地 JSON 持久化。
//!
//! 文件名、顶层键和 camelCase 字段沿用 Tauri 版，同一应用标识解析到同一个数据
//! 目录，旧数据可以直接读取。读取失败时把坏文件改名保留，不用默认值覆盖。

use crate::analysis::{MAX_PRACTICES, Practice};
use crate::bilibili::Credentials;
use crate::clock::now_ms;
use crate::config::{AppSettings, LiveAssistConfig, default_config};
use crate::memory::{MemoryStoreSnapshot, empty_memory};
use crate::provider::ProviderConfig;
use crate::vault::Vault;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const CONFIG: (&str, &str) = ("live-assist.json", "liveAssistConfig");
/// 旧版的互动记录。不再读写，只把混在配置里的那份搬出来保留。
const LEGACY_RECORDS: (&str, &str) = ("generation-records.json", "records");
const PRACTICES: (&str, &str) = ("practice-sessions.json", "practices");
const MEMORY: (&str, &str) = ("memory.json", "memory");
const PROVIDER: (&str, &str) = ("provider-settings.json", "provider");
const BILIBILI: (&str, &str) = ("bilibili-settings.json", "bilibili");
const SETTINGS: (&str, &str) = ("app-settings.json", "settings");

/// 放进系统凭据库的密钥；对应的文件里留空。
const MODEL_KEY: &str = "model-api-key";
const BILIBILI_SECRET: &str = "bilibili-access-key-secret";
const BILIBILI_CODE: &str = "bilibili-auth-code";

pub struct Storage {
    dir: PathBuf,
    vault: Option<Box<dyn Vault>>,
}

/// 启动时读到的全部数据，以及需要告诉操作者的问题。
pub struct Loaded {
    pub config: LiveAssistConfig,
    /// 新的在前。
    pub practices: Vec<Practice>,
    pub memory: MemoryStoreSnapshot,
    pub provider: ProviderConfig,
    pub bilibili: Credentials,
    pub settings: AppSettings,
    pub problems: Vec<String>,
}

impl Storage {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            vault: None,
        }
    }

    /// 密钥改存到凭据库；没有凭据库时留在文件里。
    pub fn with_vault(mut self, vault: Option<Box<dyn Vault>>) -> Self {
        self.vault = vault;
        self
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

        if !legacy_records.is_empty()
            && !self.dir.join(LEGACY_RECORDS.0).exists()
            && let Err(error) = self.write(LEGACY_RECORDS, &legacy_records)
        {
            problems.push(format!("保留旧版互动记录失败：{error}"));
        }
        let mut practices: Vec<Practice> = self.read(PRACTICES, &mut problems).unwrap_or_default();
        practices.truncate(MAX_PRACTICES);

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

        let mut provider: ProviderConfig = self.read(PROVIDER, &mut problems).unwrap_or_default();
        if self.unlock([(MODEL_KEY, &mut provider.api_key)], &mut problems)
            && let Err(error) = self.save_provider(&provider)
        {
            problems.push(format!("把模型密钥移入系统凭据库失败：{error}"));
        }
        let mut bilibili: Credentials = self.read(BILIBILI, &mut problems).unwrap_or_default();
        let secrets = [
            (BILIBILI_SECRET, &mut bilibili.access_key_secret),
            (BILIBILI_CODE, &mut bilibili.auth_code),
        ];
        if self.unlock(secrets, &mut problems)
            && let Err(error) = self.save_bilibili(&bilibili)
        {
            problems.push(format!("把 B 站密钥移入系统凭据库失败：{error}"));
        }

        Loaded {
            config,
            practices,
            memory,
            provider,
            bilibili,
            settings: self.read(SETTINGS, &mut problems).unwrap_or_default(),
            problems,
        }
    }

    pub fn save_config(&self, config: &LiveAssistConfig) -> io::Result<()> {
        self.write(CONFIG, config)
    }

    pub fn save_practices(&self, practices: &[Practice]) -> io::Result<()> {
        self.write(PRACTICES, practices)
    }

    pub fn save_memory(&self, memory: &MemoryStoreSnapshot) -> io::Result<()> {
        self.write(MEMORY, memory)
    }

    pub fn save_provider(&self, provider: &ProviderConfig) -> io::Result<()> {
        let mut kept = provider.clone();
        let locked = self.lock([(MODEL_KEY, &mut kept.api_key)]);
        self.write(PROVIDER, &kept).and(locked)
    }

    pub fn save_bilibili(&self, credentials: &Credentials) -> io::Result<()> {
        let mut kept = credentials.clone();
        let locked = self.lock([
            (BILIBILI_SECRET, &mut kept.access_key_secret),
            (BILIBILI_CODE, &mut kept.auth_code),
        ]);
        self.write(BILIBILI, &kept).and(locked)
    }

    pub fn save_settings(&self, settings: &AppSettings) -> io::Result<()> {
        self.write(SETTINGS, settings)
    }

    /// 从凭据库补上密钥。返回 `true` 表示文件里还有明文，需要重新保存一次。
    fn unlock<const N: usize>(
        &self,
        secrets: [(&str, &mut String); N],
        problems: &mut Vec<String>,
    ) -> bool {
        let Some(vault) = &self.vault else {
            return false;
        };
        let mut plain = false;
        for (name, secret) in secrets {
            // 文件里有值时以文件为准：来自旧版，或上次没能写进凭据库。
            if !secret.is_empty() {
                plain = true;
                continue;
            }
            match vault.get(name) {
                Ok(value) => *secret = value.unwrap_or_default(),
                Err(error) => {
                    problems.push(format!("读取系统凭据库失败，需要重新填写密钥：{error}"))
                }
            }
        }
        plain
    }

    /// 把密钥写进凭据库，并从要落盘的内容里清掉；写不进去的留在文件里，不丢。
    fn lock<const N: usize>(&self, secrets: [(&str, &mut String); N]) -> io::Result<()> {
        let Some(vault) = &self.vault else {
            return Ok(());
        };
        let mut result = Ok(());
        for (name, secret) in secrets {
            match vault.set(name, secret) {
                Ok(()) => secret.clear(),
                Err(error) => {
                    result = Err(io::Error::other(format!(
                        "系统凭据库不可用，密钥暂时明文存在数据目录：{error}"
                    )));
                }
            }
        }
        result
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
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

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
        assert!(loaded.practices.is_empty());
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
        // 旧的互动记录搬到独立文件原样保留，保存配置后不会丢。
        storage.save_config(&loaded.config).unwrap();
        let kept = fs::read_to_string(storage.dir.join(LEGACY_RECORDS.0)).unwrap();
        assert!(kept.contains("record-real") && kept.contains("riskTags"));
        assert_eq!(storage.load().config, loaded.config);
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

    #[derive(Clone, Default)]
    struct FakeVault {
        entries: Arc<Mutex<HashMap<String, String>>>,
        broken: bool,
    }

    impl Vault for FakeVault {
        fn get(&self, name: &str) -> Result<Option<String>, String> {
            Ok(self.entries.lock().unwrap().get(name).cloned())
        }

        fn set(&self, name: &str, secret: &str) -> Result<(), String> {
            if self.broken {
                return Err("拒绝访问".into());
            }
            let mut entries = self.entries.lock().unwrap();
            match secret {
                "" => entries.remove(name),
                _ => entries.insert(name.into(), secret.into()),
            };
            Ok(())
        }
    }

    fn secrets(dir: &Path) -> String {
        [PROVIDER, BILIBILI]
            .map(|(file, _)| fs::read_to_string(dir.join(file)).unwrap_or_default())
            .concat()
    }

    #[test]
    fn plain_keys_move_into_the_vault() {
        let old = storage();
        let provider = ProviderConfig {
            api_key: "sk-old".into(),
            ..ProviderConfig::default()
        };
        let bilibili = Credentials {
            access_key_id: "id".into(),
            access_key_secret: "ak-old".into(),
            auth_code: "code-old".into(),
            ..Credentials::default()
        };
        old.save_provider(&provider).unwrap();
        old.save_bilibili(&bilibili).unwrap();
        assert!(secrets(old.dir()).contains("sk-old"));

        let vault = FakeVault::default();
        let storage = Storage::new(old.dir()).with_vault(Some(Box::new(vault.clone())));
        for _ in 0..2 {
            let loaded = storage.load();
            assert_eq!(loaded.problems, Vec::<String>::new());
            assert_eq!(loaded.provider, provider);
            assert!(loaded.bilibili == bilibili);
            assert!(!secrets(old.dir()).contains("-old"), "文件里不留密钥");
        }
        // 清空密钥后，凭据库里也没有了。
        storage.save_provider(&ProviderConfig::default()).unwrap();
        assert_eq!(vault.entries.lock().unwrap().len(), 2);
    }

    #[test]
    fn a_broken_vault_never_loses_the_key() {
        let storage = storage().with_vault(Some(Box::new(FakeVault {
            broken: true,
            ..FakeVault::default()
        })));
        let provider = ProviderConfig {
            api_key: "sk-new".into(),
            ..ProviderConfig::default()
        };
        assert!(storage.save_provider(&provider).is_err());
        let loaded = storage.load();
        assert_eq!(loaded.provider, provider);
        assert_eq!(loaded.problems.len(), 1);
    }
}
