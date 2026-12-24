//! Keep the platform stream on its own blocking thread. The audio callback
//! downmixes into one bounded in-memory buffer, without allocating per frame.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    SampleFormat,
};
use tauri::ipc::Channel;
use tokio::sync::watch;

use super::{Control, CANCELLED};
use crate::engine::Profile;

const SECONDS: usize = 90;
const UNAVAILABLE: &str =
    "Can’t use the microphone. Check your input device and allow UAW to record in system settings.";
const FAILED: &str = "Microphone disconnected or unavailable. Check the device and try again.";

struct Audio {
    rate: u32,
    bytes: Vec<u8>,
}

impl Audio {
    fn new(rate: u32) -> Self {
        let mut bytes = Vec::with_capacity(44 + rate as usize * SECONDS * 2);
        bytes.resize(44, 0);
        Self { rate, bytes }
    }

    fn push<T: cpal::Sample>(&mut self, data: &[T], channels: usize)
    where
        i16: cpal::FromSample<T>,
    {
        for frame in data.chunks_exact(channels) {
            if self.bytes.len() >= 44 + self.rate as usize * SECONDS * 2 {
                break;
            }
            let sum: i32 = frame.iter().map(|s| i32::from(s.to_sample::<i16>())).sum();
            self.bytes
                .extend_from_slice(&((sum / channels as i32) as i16).to_le_bytes());
        }
    }

    fn wav(mut self) -> Result<Vec<u8>, String> {
        let length = self.bytes.len() as u32 - 44;
        // Some drivers produce only zeroed samples on a denied or muted
        // input. Do not send empty audio to a billable service.
        if length == 0 || self.bytes[44..].iter().all(|&byte| byte == 0) {
            return Err(UNAVAILABLE.into());
        }
        let header = &mut self.bytes[..44];
        header[..4].copy_from_slice(b"RIFF");
        header[4..8].copy_from_slice(&(length + 36).to_le_bytes());
        header[8..16].copy_from_slice(b"WAVEfmt ");
        header[16..20].copy_from_slice(&16u32.to_le_bytes());
        header[20..22].copy_from_slice(&1u16.to_le_bytes()); // PCM
        header[22..24].copy_from_slice(&1u16.to_le_bytes()); // mono
        header[24..28].copy_from_slice(&self.rate.to_le_bytes());
        header[28..32].copy_from_slice(&(self.rate * 2).to_le_bytes());
        header[32..34].copy_from_slice(&2u16.to_le_bytes());
        header[34..36].copy_from_slice(&16u16.to_le_bytes());
        header[36..40].copy_from_slice(b"data");
        header[40..44].copy_from_slice(&length.to_le_bytes());
        Ok(self.bytes)
    }
}

fn microphone(failed: Arc<AtomicBool>) -> Result<(cpal::Stream, Arc<Mutex<Audio>>), String> {
    let device = cpal::default_host()
        .default_input_device()
        .ok_or("No microphone found. Connect one and select it as your default input.")?;
    let format = device.default_input_config().map_err(|_| UNAVAILABLE)?;
    let channels = usize::from(format.channels());
    let rate = format.sample_rate().0;
    let unsupported = "Choose a microphone with a standard sample rate and PCM input.";
    if !(1..=32).contains(&channels)
        || !(8_000..=96_000).contains(&rate)
        || !matches!(
            format.sample_format(),
            SampleFormat::F32 | SampleFormat::I16 | SampleFormat::U16 | SampleFormat::I32
        )
    {
        return Err(unsupported.into());
    }
    let audio = Arc::new(Mutex::new(Audio::new(rate)));
    let samples = audio.clone();
    let stream = device
        .build_input_stream_raw(
            &format.config(),
            format.sample_format(),
            move |data, _| {
                if let Ok(mut buffer) = samples.try_lock() {
                    match data.sample_format() {
                        SampleFormat::F32 => {
                            buffer.push(data.as_slice::<f32>().unwrap_or_default(), channels)
                        }
                        SampleFormat::I16 => {
                            buffer.push(data.as_slice::<i16>().unwrap_or_default(), channels)
                        }
                        SampleFormat::U16 => {
                            buffer.push(data.as_slice::<u16>().unwrap_or_default(), channels)
                        }
                        SampleFormat::I32 => {
                            buffer.push(data.as_slice::<i32>().unwrap_or_default(), channels)
                        }
                        _ => {}
                    }
                }
            },
            move |_| failed.store(true, Ordering::Release),
            None,
        )
        .map_err(|_| UNAVAILABLE)?;
    stream.play().map_err(|_| UNAVAILABLE)?;
    Ok((stream, audio))
}

fn wait(
    control: &watch::Receiver<Control>,
    failed: &AtomicBool,
    started: Channel<()>,
) -> Result<(), String> {
    started.send(()).map_err(|_| CANCELLED)?;
    let deadline = Instant::now() + Duration::from_secs(SECONDS as u64);
    loop {
        if failed.load(Ordering::Acquire) {
            return Err(FAILED.into());
        }
        if Instant::now() >= deadline {
            return Err(
                "90-second limit reached. Recording discarded. Try a shorter prompt.".into(),
            );
        }
        if control.has_changed().is_err() {
            return Err(CANCELLED.into());
        }
        match *control.borrow() {
            Control::Transcribe => return Ok(()),
            Control::Recording => {}
            _ => return Err(CANCELLED.into()),
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

pub(super) fn record(
    _profile: Profile,
    control: watch::Receiver<Control>,
    started: Channel<()>,
) -> Result<Vec<u8>, String> {
    let failed = Arc::new(AtomicBool::new(false));
    if *control.borrow() != Control::Recording {
        return Err(CANCELLED.into());
    }
    #[cfg(debug_assertions)]
    if _profile.is_isolated() {
        // Disposable WebDriver profiles must never open a real microphone.
        wait(&control, &failed, started)?;
        let mut audio = Audio::new(16_000);
        audio.push(&[200i16, -200].repeat(800), 1);
        return audio.wav();
    }
    let (stream, audio) = microphone(failed.clone())?;
    wait(&control, &failed, started)?;
    drop(stream);
    let mut guard = audio.lock().map_err(|_| FAILED)?;
    let samples = std::mem::take(&mut guard.bytes);
    Audio {
        rate: guard.rate,
        bytes: samples,
    }
    .wav()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_in_memory_mono_wav() {
        let mut audio = Audio::new(8_000);
        audio.push(&[10i16, 20, -15, -5], 2);
        let wav = audio.wav().unwrap();
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[24..28], &8_000u32.to_le_bytes());
        assert_eq!(&wav[40..44], &4u32.to_le_bytes());
        assert_eq!(&wav[44..], &[15, 0, 246, 255]);
        let mut short = Audio::new(1);
        short.push(&[0.5f32; 1024], 1);
        assert_eq!(short.wav().unwrap().len(), 44 + SECONDS * 2);
        assert!(Audio::new(16_000).wav().is_err());
        let mut silent = Audio::new(16_000);
        silent.push(&[0i16; 1024], 1);
        assert!(silent.wav().is_err());
    }
}
