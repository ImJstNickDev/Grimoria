use std::error::Error;
use std::f32::consts::TAU;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, DeviceId, FromSample, SampleFormat, SizedSample, Stream, StreamConfig};

const PLAY_SECONDS: u32 = 3;
const USAGE: &str =
    "Usage: grimoria-native-output --list | --play <program-device-id> <monitor-device-id>";

fn main() -> ExitCode {
    if let Err(error) = run() {
        eprintln!("{error}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn run() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [flag] if flag == "--list" => {
            for device in cpal::default_host().output_devices()? {
                println!("{}\t{}", device.id()?, device.description()?.name());
            }
        }
        [flag, program, monitor] if flag == "--play" => {
            let program: DeviceId = program.parse()?;
            let monitor: DeviceId = monitor.parse()?;
            if program == monitor {
                return Err("Program and Monitor require distinct device IDs".into());
            }

            let host = cpal::default_host();
            let program_device = host
                .device_by_id(&program)
                .ok_or_else(|| format!("Program device unavailable: {program}"))?;
            let monitor_device = host
                .device_by_id(&monitor)
                .ok_or_else(|| format!("Monitor device unavailable: {monitor}"))?;

            let failed = Arc::new(AtomicBool::new(false));
            let program_stream = tone(&program_device, 440.0, &failed)?;
            let monitor_stream = tone(&monitor_device, 997.0, &failed)?;
            program_stream.play()?;
            monitor_stream.play()?;
            println!("Playing Program at 440 Hz via {program} and Monitor at 997 Hz via {monitor}");
            std::thread::sleep(Duration::from_millis(u64::from(PLAY_SECONDS) * 1000 + 500));
            drop((program_stream, monitor_stream));
            if failed.load(Ordering::Relaxed) {
                return Err("An output stream reported an error".into());
            }
        }
        [flag] if flag == "--help" => println!("{USAGE}"),
        _ => return Err(USAGE.into()),
    }
    Ok(())
}

fn tone(device: &Device, hz: f32, failed: &Arc<AtomicBool>) -> Result<Stream, Box<dyn Error>> {
    let supported = device.default_output_config()?;
    let format = supported.sample_format();
    let config = supported.config();
    #[cfg(target_os = "linux")]
    let config = StreamConfig {
        buffer_size: cpal::BufferSize::Fixed(512),
        ..config
    };
    eprintln!(
        "{}: {hz} Hz, {} Hz sample rate, {} channels, {format}",
        device.id()?,
        config.sample_rate,
        config.channels
    );
    let failed = Arc::clone(failed);
    let on_error = move |error| {
        failed.store(true, Ordering::Relaxed);
        eprintln!("{hz} Hz stream: {error}");
    };
    let stream = match format {
        SampleFormat::F32 => build_tone::<f32>(device, &config, hz, on_error)?,
        SampleFormat::I16 => build_tone::<i16>(device, &config, hz, on_error)?,
        SampleFormat::U16 => build_tone::<u16>(device, &config, hz, on_error)?,
        SampleFormat::I32 => build_tone::<i32>(device, &config, hz, on_error)?,
        _ => return Err(format!("Unsupported fixture sample format: {format}").into()),
    };
    Ok(stream)
}

fn build_tone<S: SizedSample + FromSample<f32>>(
    device: &Device,
    config: &StreamConfig,
    hz: f32,
    on_error: impl FnMut(cpal::StreamError) + Send + 'static,
) -> Result<Stream, cpal::BuildStreamError> {
    let channels = usize::from(config.channels);
    let frame_count = config.sample_rate * PLAY_SECONDS;
    let fade_frames = (config.sample_rate / 30).max(1);
    let phase_step = TAU * hz / config.sample_rate as f32;
    let mut frame_index = 0;
    device.build_output_stream(
        config,
        move |samples: &mut [S], _| {
            for frame in samples.chunks_exact_mut(channels) {
                let fade = frame_index.min(frame_count - frame_index).min(fade_frames) as f32
                    / fade_frames as f32;
                let signal = 0.1 * fade * (phase_step * frame_index as f32).sin();
                frame.fill(S::from_sample(signal));
                frame_index = (frame_index + 1).min(frame_count);
            }
        },
        on_error,
        None,
    )
}
