//! 断句与识别：Silero VAD 切出每句话，SenseVoice 转成文字。

use crate::{Event, model};
use sherpa_onnx::{
    LinearResampler, OfflineModelConfig, OfflineRecognizer, OfflineRecognizerConfig,
    OfflineSenseVoiceModelConfig, SileroVadModelConfig, VadModelConfig, VoiceActivityDetector,
};
use std::collections::VecDeque;
use std::path::Path;

/// 模型要求的采样率。
pub const SAMPLE_RATE: u32 = 16_000;
/// VAD 每次处理的采样数，由模型决定。
const WINDOW: usize = 512;
/// 停顿多久算一句说完。
const PAUSE_SECONDS: f32 = 0.7;
/// 一直不停顿时，最长多久也要断开一次。
const MAX_SENTENCE_SECONDS: f32 = 15.0;
/// 断句会切掉句首的辅音，识别时往前多带一点原声。
const LEAD_IN: usize = SAMPLE_RATE as usize * 3 / 10;
/// 保留多少近期声音用来补句首，要盖得住最长的一句。
const HISTORY: usize = SAMPLE_RATE as usize * MAX_SENTENCE_SECONDS as usize * 2;
/// 与直播软件和游戏同机运行，只占少量 CPU。
const THREADS: i32 = 2;

pub struct Recognizer {
    vad: VoiceActivityDetector,
    asr: OfflineRecognizer,
    resampler: Option<LinearResampler>,
    waiting: Vec<f32>,
    heard: Heard,
    speaking: bool,
}

impl Recognizer {
    pub fn load(dir: &Path) -> Result<Self, String> {
        if !model::installed(dir) {
            return Err("还没有下载识别模型".into());
        }
        let path = |name| Some(model::file(dir, name).to_string_lossy().into_owned());
        let asr = OfflineRecognizer::create(&OfflineRecognizerConfig {
            model_config: OfflineModelConfig {
                sense_voice: OfflineSenseVoiceModelConfig {
                    model: path(model::ASR),
                    language: Some("zh".into()),
                    use_itn: true,
                },
                tokens: path(model::TOKENS),
                num_threads: THREADS,
                provider: Some("cpu".into()),
                ..Default::default()
            },
            ..Default::default()
        });
        let vad = VoiceActivityDetector::create(
            &VadModelConfig {
                silero_vad: SileroVadModelConfig {
                    model: path(model::VAD),
                    threshold: 0.5,
                    min_silence_duration: PAUSE_SECONDS,
                    min_speech_duration: 0.25,
                    window_size: WINDOW as i32,
                    max_speech_duration: MAX_SENTENCE_SECONDS,
                },
                sample_rate: SAMPLE_RATE as i32,
                num_threads: 1,
                provider: Some("cpu".into()),
                ..Default::default()
            },
            MAX_SENTENCE_SECONDS * 2.0,
        );
        match (asr, vad) {
            (Some(asr), Some(vad)) => Ok(Self {
                vad,
                asr,
                resampler: None,
                waiting: Vec::new(),
                heard: Heard::default(),
                speaking: false,
            }),
            _ => Err("识别模型无法载入，请删除后重新下载".into()),
        }
    }

    /// 输入不是 16 kHz 时先重采样。
    pub fn set_input_rate(&mut self, rate: u32) -> Result<(), String> {
        self.resampler = if rate == SAMPLE_RATE {
            None
        } else {
            let resampler = LinearResampler::create(rate as i32, SAMPLE_RATE as i32);
            Some(resampler.ok_or_else(|| format!("不支持麦克风的采样率 {rate}"))?)
        };
        Ok(())
    }

    /// 送入一段单声道采样；说完一句就给出文字。
    pub fn feed(&mut self, samples: &[f32], emit: &impl Fn(Event)) {
        match &self.resampler {
            Some(resampler) => self.waiting.extend(resampler.resample(samples, false)),
            None => self.waiting.extend_from_slice(samples),
        }
        let ready = self.waiting.len() - self.waiting.len() % WINDOW;
        for window in self.waiting[..ready].chunks(WINDOW) {
            self.heard.push(window);
            self.vad.accept_waveform(window);
            let speaking = self.vad.detected();
            if speaking != self.speaking {
                self.speaking = speaking;
                emit(Event::Speaking(speaking));
            }
            while let Some(sentence) = self.vad.front() {
                self.vad.pop();
                let start = sentence.start() as usize;
                let samples = self.heard.sentence(start, start + sentence.n() as usize);
                let text = self.transcribe(&samples);
                if meaningful(&text) {
                    emit(Event::Text(text));
                }
            }
        }
        self.waiting.drain(..ready);
    }

    fn transcribe(&self, samples: &[f32]) -> String {
        let stream = self.asr.create_stream();
        stream.accept_waveform(SAMPLE_RATE as i32, samples);
        self.asr.decode(&stream);
        stream
            .get_result()
            .map(|result| result.text.trim().to_string())
            .unwrap_or_default()
    }
}

/// 近期送进断句的声音，位置从打开麦克风算起。
#[derive(Default)]
struct Heard {
    samples: VecDeque<f32>,
    /// `samples` 第一个采样的位置。
    start: usize,
    /// 上一句的结尾，补句首时不越过它，避免重复上一句的字。
    last_end: usize,
}

impl Heard {
    fn push(&mut self, window: &[f32]) {
        self.samples.extend(window);
        let extra = self.samples.len().saturating_sub(HISTORY);
        self.samples.drain(..extra);
        self.start += extra;
    }

    fn sentence(&mut self, start: usize, end: usize) -> Vec<f32> {
        let from = start.saturating_sub(LEAD_IN).max(self.last_end.min(start));
        self.last_end = end;
        self.samples
            .iter()
            .skip(from.saturating_sub(self.start))
            .take(end - from)
            .copied()
            .collect()
    }
}

/// 咳嗽、单个语气词和纯标点不算一句话，否则每声“嗯”都会引出弹幕。
pub fn meaningful(text: &str) -> bool {
    const FILLERS: [char; 10] = ['嗯', '啊', '呃', '哦', '唔', '额', '诶', '欸', '哎', '呀'];
    let mut spoken = text.chars().filter(|c| c.is_alphanumeric());
    text.chars().filter(|c| c.is_alphanumeric()).count() >= 2
        && spoken.any(|c| !FILLERS.contains(&c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sentences_get_a_lead_in_without_repeating_the_last_one() {
        let mut heard = Heard::default();
        let position = |at: usize| at as f32;
        for start in (0..HISTORY + WINDOW * 4).step_by(WINDOW) {
            let window: Vec<f32> = (start..start + WINDOW).map(position).collect();
            heard.push(&window);
        }
        assert_eq!(heard.samples.len(), HISTORY);
        assert_eq!(heard.samples[0], position(heard.start));

        let first = heard.sentence(20_000, 30_000);
        assert_eq!(first.first(), Some(&position(20_000 - LEAD_IN)));
        assert_eq!(first.last(), Some(&position(29_999)));
        // 说得太长被强行断开时，两句紧挨着。
        let next = heard.sentence(30_100, 40_000);
        assert_eq!(next.first(), Some(&position(30_000)));
        assert_eq!(next.len(), 10_000);
    }

    #[test]
    fn fillers_and_noise_are_not_sentences() {
        for text in ["", "。", "嗯。", "嗯，啊。", "I"] {
            assert!(!meaningful(text), "{text}");
        }
        for text in ["好的。", "嗯，这关不难", "OK", "诶等一下"] {
            assert!(meaningful(text), "{text}");
        }
    }
}
