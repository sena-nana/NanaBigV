//! 麦克风采集，输出单声道采样。

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, ErrorKind, FromSample, SampleFormat, SizedSample, Stream, StreamConfig};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

type Chunk = Result<Vec<f32>, String>;

pub struct Capture {
    /// 只能留在打开它的线程里；丢弃时释放设备。
    _stream: Stream,
    chunks: Receiver<Chunk>,
    sample_rate: u32,
}

/// 可选的麦克风名称。
pub fn microphones() -> Vec<String> {
    let mut names: Vec<String> = cpal::default_host()
        .input_devices()
        .map(|devices| devices.filter_map(|device| name(&device)).collect())
        .unwrap_or_default();
    names.sort();
    names.dedup();
    names
}

fn name(device: &Device) -> Option<String> {
    let description = device.description().ok()?;
    Some(description.name().to_string())
}

impl Capture {
    pub fn open(microphone: &str) -> Result<Self, String> {
        let host = cpal::default_host();
        let device = if microphone.is_empty() {
            host.default_input_device().ok_or("没有找到麦克风")?
        } else {
            host.input_devices()
                .ok()
                .and_then(|mut devices| {
                    devices.find(|device| name(device).as_deref() == Some(microphone))
                })
                .ok_or_else(|| format!("找不到麦克风“{microphone}”，请重新选择"))?
        };
        let failed = |error: cpal::Error| {
            eprintln!("打开麦克风失败：{error}");
            "无法打开麦克风，可能被其他程序占用，或没有系统权限".to_string()
        };
        let config = device.default_input_config().map_err(failed)?;
        let format = config.sample_format();
        let sample_rate = config.sample_rate();
        let config = StreamConfig::from(config);
        let (send, chunks) = channel();
        let stream = match format {
            SampleFormat::F32 => open::<f32>(&device, config, send),
            SampleFormat::I16 => open::<i16>(&device, config, send),
            SampleFormat::I32 => open::<i32>(&device, config, send),
            SampleFormat::U8 => open::<u8>(&device, config, send),
            SampleFormat::U16 => open::<u16>(&device, config, send),
            _ => return Err(format!("不支持麦克风的采样格式 {format}")),
        }
        .map_err(failed)?;
        stream.play().map_err(failed)?;
        Ok(Self {
            _stream: stream,
            chunks,
            sample_rate,
        })
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn receive(&self, timeout: Duration) -> Result<Chunk, RecvTimeoutError> {
        self.chunks.recv_timeout(timeout)
    }
}

fn open<T>(
    device: &Device,
    config: StreamConfig,
    send: Sender<Chunk>,
) -> Result<Stream, cpal::Error>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let channels = usize::from(config.channels).max(1);
    let errors = send.clone();
    device.build_input_stream(
        config,
        move |data: &[T], _: &_| {
            let _ = send.send(Ok(mono(data, channels)));
        },
        move |error: cpal::Error| {
            // 这几种情况采集仍在继续。
            let harmless = matches!(
                error.kind(),
                ErrorKind::Xrun | ErrorKind::RealtimeDenied | ErrorKind::DeviceChanged
            );
            if !harmless {
                eprintln!("麦克风中断：{error}");
                let _ = errors.send(Err("麦克风已断开".into()));
            }
        },
        None,
    )
}

fn mono<T>(data: &[T], channels: usize) -> Vec<f32>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    data.chunks(channels)
        .map(|frame| {
            let sum: f32 = frame.iter().map(|sample| sample.to_sample::<f32>()).sum();
            sum / frame.len() as f32
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channels_are_mixed_down() {
        assert_eq!(mono(&[1.0f32, 0.0, 0.5, 0.5], 2), [0.5, 0.5]);
        assert_eq!(mono(&[i16::MIN, 0], 1), [-1.0, 0.0]);
    }
}
