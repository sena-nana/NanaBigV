//! 四层长期记忆：主播设定、长期互动事实、观众画像、场次摘要。
//!
//! 写入只有三个入口：主播在长期记忆页填写、练习时把某位 Agent 观众记为熟客、
//! 正式直播结束时写一条场次摘要。练习内容和真实观众都不会自动写入。

use serde::{Deserialize, Serialize};

const MAX_WRITE_RECORDS: usize = 80;
const MAX_SESSION_RECAPS: usize = 50;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MemoryLayer {
    HostProfile,
    LongTermFact,
    AudienceProfile,
    SessionRecap,
}

impl MemoryLayer {
    pub fn label(self) -> &'static str {
        match self {
            Self::HostProfile => "主播设定",
            Self::LongTermFact => "长期互动事实",
            Self::AudienceProfile => "观众画像",
            Self::SessionRecap => "场次摘要",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemoryStability {
    SingleObservation,
    Repeated,
    StreamerConfirmed,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MemoryWriteStatus {
    Accepted,
    Quarantined,
    Rejected,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MemoryRecord {
    pub id: String,
    pub layer: MemoryLayer,
    pub summary: String,
    pub updated_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audience_id: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct HostProfile {
    pub streamer_name: String,
    pub persona_summary: String,
    pub language_style: String,
    pub stable_topics: Vec<String>,
    pub taboo_topics: Vec<String>,
    pub memories: Vec<MemoryRecord>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct AudienceProfile {
    pub id: String,
    pub name: String,
    pub summary: String,
    pub activity_level: Level,
    pub spending_tier: Level,
    pub relationship: Relationship,
    pub language_style: String,
    pub memories: Vec<MemoryRecord>,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    #[default]
    Low,
    Medium,
    High,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Relationship {
    #[default]
    New,
    Regular,
    Core,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SessionRecap {
    pub id: String,
    pub date_label: String,
    pub title: String,
    pub summary: String,
    #[serde(default)]
    pub memories: Vec<MemoryRecord>,
}

/// 每次写回的结论，隔离中的条目等待操作者确认。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MemoryWriteRecord {
    pub id: String,
    pub layer: MemoryLayer,
    pub status: MemoryWriteStatus,
    pub summary: String,
    pub reason: String,
    pub updated_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audience_id: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub risk_flags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MemoryStoreSnapshot {
    pub host_profile: HostProfile,
    pub long_term_facts: Vec<MemoryRecord>,
    pub audience_profiles: Vec<AudienceProfile>,
    pub session_recaps: Vec<SessionRecap>,
    pub write_records: Vec<MemoryWriteRecord>,
}

pub struct MemoryWrite {
    pub layer: MemoryLayer,
    pub summary: String,
    pub evidence: Vec<String>,
    pub confidence: f64,
    pub stability: MemoryStability,
    pub pollution_risks: Vec<String>,
    pub audience_id: Option<String>,
    /// 场次摘要的标题。
    pub title: Option<String>,
}

pub fn empty_memory() -> MemoryStoreSnapshot {
    MemoryStoreSnapshot {
        host_profile: HostProfile::default(),
        long_term_facts: vec![],
        audience_profiles: vec![],
        session_recaps: vec![],
        write_records: vec![],
    }
}

const SAMPLE_HOST: &str = "主播：青栀";
const SAMPLE_AUDIENCES: [&str; 4] = ["a-li", "bei-jie-zhou", "tang-shuang", "jing-dao"];
const SAMPLE_RECAPS: [&str; 3] = ["session-1", "session-2", "session-3"];
const SAMPLE_RECORDS: [&str; 6] = [
    "host-memory-1",
    "fact-a-li-chain",
    "fact-jing-dao-close",
    "profile-a-li-humor",
    "profile-bei-review",
    "profile-tang-unstable",
];

fn is_sample(record: &MemoryRecord) -> bool {
    SAMPLE_RECORDS.contains(&record.id.as_str())
}

/// 示例观众只要被真实写入过内容，就当作用户数据保留。
fn is_sample_audience(profile: &AudienceProfile) -> bool {
    SAMPLE_AUDIENCES.contains(&profile.id.as_str()) && profile.memories.iter().all(is_sample)
}

impl MemoryStoreSnapshot {
    pub fn has_sample_data(&self) -> bool {
        let mut cleaned = self.clone();
        cleaned.remove_sample_data();
        cleaned != *self
    }

    pub fn remove_sample_data(&mut self) {
        if self.host_profile.streamer_name == SAMPLE_HOST {
            self.host_profile = HostProfile {
                memories: std::mem::take(&mut self.host_profile.memories),
                ..HostProfile::default()
            };
        }
        self.host_profile
            .memories
            .retain(|record| !is_sample(record));
        self.long_term_facts.retain(|record| !is_sample(record));
        self.audience_profiles
            .retain(|profile| !is_sample_audience(profile));
        self.session_recaps
            .retain(|recap| !SAMPLE_RECAPS.contains(&recap.id.as_str()));
    }

    /// 受控写回：判定后接受、隔离或拒绝，并留下写回记录。
    pub fn write(&mut self, input: MemoryWrite, now_label: &str) -> MemoryWriteStatus {
        let summary = input.summary.trim().to_string();
        let (status, reason) = self.evaluate(&input, &summary);
        let id = self.next_id(now_label);
        self.write_records.insert(
            0,
            MemoryWriteRecord {
                id: id.clone(),
                layer: input.layer,
                status,
                summary: summary.clone(),
                reason: reason.to_string(),
                updated_at: now_label.to_string(),
                audience_id: input.audience_id.clone(),
                risk_flags: input.pollution_risks,
            },
        );
        self.write_records.truncate(MAX_WRITE_RECORDS);
        if status == MemoryWriteStatus::Accepted {
            self.store(
                MemoryRecord {
                    id: format!("mem-{id}"),
                    layer: input.layer,
                    summary,
                    updated_at: now_label.to_string(),
                    audience_id: input.audience_id,
                    evidence: input.evidence,
                },
                input.title.as_deref(),
            );
        }
        status
    }

    /// 操作者处理一条隔离中的候选。
    pub fn resolve_quarantined(&mut self, id: &str, accept: bool) {
        let Some(record) = self
            .write_records
            .iter_mut()
            .find(|record| record.id == id && record.status == MemoryWriteStatus::Quarantined)
        else {
            return;
        };
        if !accept {
            record.status = MemoryWriteStatus::Rejected;
            record.reason = "操作者已拒绝。".into();
            return;
        }
        record.status = MemoryWriteStatus::Accepted;
        record.reason = "操作者已确认。".into();
        let memory = MemoryRecord {
            id: format!("mem-{id}"),
            layer: record.layer,
            summary: record.summary.clone(),
            updated_at: record.updated_at.clone(),
            audience_id: record.audience_id.clone(),
            evidence: vec!["操作者确认".into()],
        };
        self.store(memory, None);
    }

    /// 把一位 Agent 观众固定为熟客，之后的练习会再出现。
    pub fn remember_audience(&mut self, name: &str, style: &str, now_label: &str) -> bool {
        if self
            .audience_profiles
            .iter()
            .any(|profile| profile.name == name)
        {
            return false;
        }
        let id = format!("audience-{}", self.next_id(now_label));
        self.audience_profiles.push(AudienceProfile {
            id,
            name: name.to_string(),
            summary: style.to_string(),
            activity_level: Level::Medium,
            spending_tier: Level::Low,
            relationship: Relationship::Regular,
            language_style: style.to_string(),
            memories: vec![],
        });
        true
    }

    /// 删除一条记忆、一位熟客或一场摘要。
    pub fn forget(&mut self, id: &str) {
        self.host_profile.memories.retain(|record| record.id != id);
        self.long_term_facts.retain(|record| record.id != id);
        self.session_recaps.retain(|recap| recap.id != id);
        self.audience_profiles.retain(|profile| profile.id != id);
        for profile in &mut self.audience_profiles {
            profile.memories.retain(|record| record.id != id);
        }
    }

    fn next_id(&self, now_label: &str) -> String {
        let stamp = now_label.replace([' ', ':'], "-");
        (1..)
            .map(|sequence| format!("{stamp}-{sequence}"))
            .find(|id| {
                !self.write_records.iter().any(|record| &record.id == id)
                    && !self
                        .audience_profiles
                        .iter()
                        .any(|profile| profile.id.strip_prefix("audience-") == Some(id))
            })
            .unwrap_or(stamp)
    }

    fn evaluate(&self, input: &MemoryWrite, summary: &str) -> (MemoryWriteStatus, &'static str) {
        use MemoryWriteStatus::{Accepted, Quarantined, Rejected};
        if summary.is_empty() {
            return (Rejected, "写回内容为空。");
        }
        let clean = input.pollution_risks.is_empty();
        match input.layer {
            MemoryLayer::SessionRecap => (Accepted, "单场事实，写入场次摘要。"),
            MemoryLayer::LongTermFact => {
                if input.stability == MemoryStability::SingleObservation || input.confidence < 0.7 {
                    (Rejected, "长期互动事实只接受重复出现或操作者确认的内容。")
                } else if !clean {
                    (Rejected, "存在污染风险，未写入长期互动事实。")
                } else {
                    (Accepted, "稳定事实，写入长期互动事实。")
                }
            }
            MemoryLayer::AudienceProfile => {
                let known = input.audience_id.as_ref().is_some_and(|id| {
                    self.audience_profiles
                        .iter()
                        .any(|profile| &profile.id == id)
                });
                if !known {
                    (Rejected, "观众画像写回的目标不存在。")
                } else if self.write_records.iter().any(|record| {
                    record.audience_id == input.audience_id && record.summary == summary
                }) {
                    (Rejected, "同一位观众已有相同内容，不再重复确认。")
                } else if input.evidence.is_empty() {
                    (Rejected, "观众画像写回必须保留证据。")
                } else if !clean || input.confidence < 0.55 {
                    (Quarantined, "来自单场归纳，等待确认。")
                } else {
                    (Accepted, "证据充分，写入观众画像。")
                }
            }
            MemoryLayer::HostProfile => {
                if input.stability != MemoryStability::StreamerConfirmed || !clean {
                    (Rejected, "主播设定只接受操作者确认的内容。")
                } else {
                    (Accepted, "操作者确认，写入主播设定。")
                }
            }
        }
    }

    fn store(&mut self, memory: MemoryRecord, title: Option<&str>) {
        match memory.layer {
            MemoryLayer::HostProfile => self.host_profile.memories.insert(0, memory),
            MemoryLayer::LongTermFact => self.long_term_facts.insert(0, memory),
            MemoryLayer::AudienceProfile => {
                if let Some(profile) = self
                    .audience_profiles
                    .iter_mut()
                    .find(|profile| Some(&profile.id) == memory.audience_id.as_ref())
                {
                    profile.memories.insert(0, memory);
                }
            }
            MemoryLayer::SessionRecap => {
                self.session_recaps.insert(
                    0,
                    SessionRecap {
                        id: format!("recap-{}", memory.id),
                        date_label: memory.updated_at.clone(),
                        title: title.unwrap_or("未命名场次").to_string(),
                        summary: memory.summary.clone(),
                        memories: vec![memory],
                    },
                );
                self.session_recaps.truncate(MAX_SESSION_RECAPS);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(layer: MemoryLayer) -> MemoryWrite {
        MemoryWrite {
            layer,
            summary: "每周五固定联动".into(),
            evidence: vec!["操作者".into()],
            confidence: 0.9,
            stability: MemoryStability::StreamerConfirmed,
            pollution_risks: vec![],
            audience_id: None,
            title: None,
        }
    }

    #[test]
    fn single_observation_never_reaches_long_term_layers() {
        let mut memory = empty_memory();
        for layer in [MemoryLayer::LongTermFact, MemoryLayer::HostProfile] {
            let status = memory.write(
                MemoryWrite {
                    stability: MemoryStability::SingleObservation,
                    ..write(layer)
                },
                "12-23 20:00:00",
            );
            assert_eq!(status, MemoryWriteStatus::Rejected);
        }
        assert!(memory.long_term_facts.is_empty());
        assert!(memory.host_profile.memories.is_empty());
        assert_eq!(memory.write_records.len(), 2);
    }

    #[test]
    fn confirmed_content_is_stored_and_can_be_forgotten() {
        let mut memory = empty_memory();
        memory.write(write(MemoryLayer::LongTermFact), "12-23 20:00:00");
        let id = memory.long_term_facts[0].id.clone();
        memory.forget(&id);
        assert!(memory.long_term_facts.is_empty());
    }

    #[test]
    fn risky_audience_observation_waits_for_confirmation() {
        let mut memory = empty_memory();
        assert!(memory.remember_audience("小满", "短句接梗", "12-23 20:00:00"));
        assert!(!memory.remember_audience("小满", "短句接梗", "12-23 20:00:01"));
        let audience_id = Some(memory.audience_profiles[0].id.clone());
        let status = memory.write(
            MemoryWrite {
                audience_id,
                pollution_risks: vec!["单场归纳".into()],
                ..write(MemoryLayer::AudienceProfile)
            },
            "12-23 20:10:00",
        );
        assert_eq!(status, MemoryWriteStatus::Quarantined);
        assert!(memory.audience_profiles[0].memories.is_empty());

        let id = memory.write_records[0].id.clone();
        memory.resolve_quarantined(&id, true);
        memory.resolve_quarantined(&id, true);
        assert_eq!(memory.audience_profiles[0].memories.len(), 1);

        let audience_id = Some(memory.audience_profiles[0].id.clone());
        let again = memory.write(
            MemoryWrite {
                audience_id,
                pollution_risks: vec!["单场归纳".into()],
                ..write(MemoryLayer::AudienceProfile)
            },
            "12-24 20:10:00",
        );
        assert_eq!(again, MemoryWriteStatus::Rejected);
    }

    #[test]
    fn unknown_audience_is_rejected() {
        let mut memory = empty_memory();
        let status = memory.write(write(MemoryLayer::AudienceProfile), "12-23 20:00:00");
        assert_eq!(status, MemoryWriteStatus::Rejected);
    }
}
