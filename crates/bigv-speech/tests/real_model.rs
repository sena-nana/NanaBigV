//! 用真实模型核对断句和识别，需要先准备文件，因此默认跳过：
//!
//! `BIGV_SPEECH_DIR=<模型目录> BIGV_SPEECH_WAVS=<16 kHz 单声道 WAV 目录>`
//! `cargo test -p bigv-speech --release -- --ignored --nocapture`

use bigv_speech::{Event, Recognizer, SAMPLE_RATE, installed};
use std::cell::RefCell;
use std::path::PathBuf;
use std::time::Instant;

/// 模拟常见的 48 kHz 麦克风。
const UPSAMPLE: usize = 3;

fn directory(name: &str) -> PathBuf {
    std::env::var_os(name)
        .unwrap_or_else(|| panic!("缺少环境变量 {name}"))
        .into()
}

#[test]
#[ignore = "需要真实模型"]
fn sentences_are_split_and_transcribed() {
    let dir = directory("BIGV_SPEECH_DIR");
    assert!(installed(&dir));
    let mut files: Vec<_> = std::fs::read_dir(directory("BIGV_SPEECH_WAVS"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    files.sort();

    let mut audio = vec![0.0; SAMPLE_RATE as usize];
    for path in &files {
        let bytes = std::fs::read(path).unwrap();
        let data = bytes.windows(4).position(|four| four == b"data").unwrap() + 8;
        audio.extend(
            bytes[data..]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|two| f32::from(i16::from_le_bytes(*two)) / 32_768.0),
        );
        audio.extend(vec![0.0; 2 * SAMPLE_RATE as usize]);
    }
    let input: Vec<f32> = audio
        .iter()
        .flat_map(|sample| [*sample; UPSAMPLE])
        .collect();

    let started = Instant::now();
    let mut recognizer = Recognizer::load(&dir).unwrap();
    println!("载入 {:?}", started.elapsed());
    recognizer
        .set_input_rate(SAMPLE_RATE * UPSAMPLE as u32)
        .unwrap();
    let events = RefCell::new(vec![]);
    let started = Instant::now();
    for chunk in input.chunks(480) {
        recognizer.feed(chunk, &|event| events.borrow_mut().push(event));
    }
    println!(
        "{} 秒音频用时 {:?}",
        audio.len() / SAMPLE_RATE as usize,
        started.elapsed()
    );
    let events = events.into_inner();
    for event in &events {
        println!("{event:?}");
    }
    let sentences = events.iter().filter(|e| matches!(e, Event::Text(_)));
    assert!(sentences.count() >= files.len());
    assert_eq!(events.first(), Some(&Event::Speaking(true)));
}
