//==============================================================================
//! 데스크탑의 소리 내기. (cpal, 윈도우, 맥, 리눅스)
//! - desktop.rs 의 create_audio_context 가 믹서의 명령 받는 끝과 나눠 보는 값을 넘기면, 관리 스레드가 기본 출력 장치를 열고 소리 스레드에서 믹서(mixer.rs)를 부른다.
//! - 장치가 빠지면(맥이 아니면 기본 장치가 바뀌어도) 같은 믹서로 기본 장치를 다시 연다. (원본 크롬도 기본 장치를 따라간다)
//! - 바깥 갈래는 이 파일 대신 끼운 플랫폼의 start_audio 로 낸다. (platform/external/audiooutput.rs, 같은 이름의 StreamManager)
//==============================================================================
use super::mixer::{MixerCommand, MixerRenderer, MixerShared};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

/// 장치를 살피는 간격. (빠지거나 바뀐 장치로 스트림을 다시 연다)
const STREAM_CHECK_INTERVAL: std::time::Duration = std::time::Duration::from_millis(500);

//==============================================================================
/// 출력 스트림 관리자. (스트림을 든 스레드, 장치가 빠지면(그리고 맥이 아니면 기본 장치가 바뀌면) 같은 믹서로 스트림을 다시 연다)
/// - 원본 크롬도 기본 장치를 따라간다. 컨텍스트를 버리면 스레드가 스트림을 닫고 끝난다.
//==============================================================================
pub(crate) struct StreamManager {
	should_stop: Arc<AtomicBool>,
}

impl StreamManager {
	//==============================================================================
	/// 시작. (스레드에서 첫 스트림을 열고 그 결과를 기다린다)
	//==============================================================================
	pub(crate) fn start(command_receiver: Receiver<MixerCommand>, shared: Arc<MixerShared>) -> Result<StreamManager, String> {
		let should_stop = Arc::new(AtomicBool::new(false));
		let thread_should_stop = should_stop.clone();
		let (result_sender, result_receiver) = channel::<Result<(), String>>();
		std::thread::Builder::new().name(String::from("vanilla-audio-stream")).spawn(move || {
			let renderer = Arc::new(std::sync::Mutex::new(MixerRenderer::new(command_receiver, shared, 0.0)));
			let needs_restart = Arc::new(AtomicBool::new(false));
			let mut running_stream = match open_output_stream(&renderer, &needs_restart) {
				Ok(running_stream) => {
					let _ = result_sender.send(Ok(()));
					running_stream
				}
				Err(error) => {
					let _ = result_sender.send(Err(error));
					return;
				}
			};
			loop {
				std::thread::sleep(STREAM_CHECK_INTERVAL);
				if thread_should_stop.load(Ordering::Acquire) {
					break;
				}
				let should_reopen = needs_restart.swap(false, Ordering::AcqRel) || has_default_device_changed(&running_stream);
				if should_reopen {
					drop(running_stream);
					match open_output_stream(&renderer, &needs_restart) {
						Ok(reopened_stream) => {
							running_stream = reopened_stream;
						}
						Err(error) => {
							eprintln!("AudioManager: 소리 장치를 다시 열지 못했습니다. ({})", error);
							// 다음 간격에 다시 해 본다.
							needs_restart.store(true, Ordering::Release);
							running_stream = RunningStream::empty();
						}
					}
				}
			}
		}).map_err(|error| format!("{}", error))?;
		result_receiver.recv().map_err(|error| format!("{}", error))??;
		Ok(StreamManager {
			should_stop,
		})
	}
}

impl Drop for StreamManager {
	//==============================================================================
	/// 스레드에 멈추라고 알린다. (다음 살피는 간격에 스트림을 닫고 끝난다)
	//==============================================================================
	fn drop(&mut self) {
		self.should_stop.store(true, Ordering::Release);
	}
}

//==============================================================================
/// 열린 스트림. (장치 이름표와 표본율, 스트림을 버리면 닫힌다)
//==============================================================================
struct RunningStream {
	_stream: Option<cpal::Stream>,
	#[cfg_attr(target_os = "macos", allow(dead_code))]
	device_id: String,
	#[cfg_attr(target_os = "macos", allow(dead_code))]
	sample_rate: u32,
}

impl RunningStream {
	//==============================================================================
	/// 스트림 없는 자리. (다시 열지 못한 동안 든다)
	//==============================================================================
	fn empty() -> RunningStream {
		RunningStream {
			_stream: None,
			device_id: String::new(),
			sample_rate: 0,
		}
	}
}

//==============================================================================
/// 기본 출력 장치가 바뀌었는지. (이름표나 표본율, 맥은 재생 중에 장치를 물으면 소리가 튀어 묻지 않고 빠짐 오류로만 다시 연다)
//==============================================================================
#[cfg(not(target_os = "macos"))]
fn has_default_device_changed(running_stream: &RunningStream) -> bool {
	let Some(device) = cpal::default_host().default_output_device() else {
		return false;
	};
	let Ok(supported_config) = device.default_output_config() else {
		return false;
	};
	read_device_id(&device) != running_stream.device_id || supported_config.sample_rate() != running_stream.sample_rate
}

//==============================================================================
/// 기본 출력 장치가 바뀌었는지. (맥은 묻지 않고 늘 false, 빠짐 오류로만 다시 연다)
//==============================================================================
#[cfg(target_os = "macos")]
fn has_default_device_changed(_running_stream: &RunningStream) -> bool {
	false
}

//==============================================================================
/// 장치 이름표 문자열. (읽지 못하면 빈 문자열)
//==============================================================================
fn read_device_id(device: &cpal::Device) -> String {
	device.id().map(|device_id| format!("{}", device_id)).unwrap_or_default()
}

//==============================================================================
/// 기본 출력 장치를 열어 스트림 짓기. (장치의 표본 꼴마다 실수 믹서 출력을 그 꼴로 바꿔 낸다, 표본율이 바뀌었으면 믹서에 알린다)
//==============================================================================
fn open_output_stream(renderer: &Arc<std::sync::Mutex<MixerRenderer>>, needs_restart: &Arc<AtomicBool>) -> Result<RunningStream, String> {
	let host = cpal::default_host();
	let device = host.default_output_device().ok_or_else(|| String::from("기본 출력 장치가 없습니다"))?;
	let supported_config = device.default_output_config().map_err(|error| format!("{}", error))?;
	let sample_format = supported_config.sample_format();
	let stream_config = supported_config.config();
	let sample_rate = stream_config.sample_rate;
	if let Ok(mut renderer) = renderer.lock() {
		renderer.set_sample_rate(sample_rate as f64);
	}
	let stream = match sample_format {
		cpal::SampleFormat::F32 => build_output_stream::<f32>(&device, stream_config, renderer, needs_restart),
		cpal::SampleFormat::F64 => build_output_stream::<f64>(&device, stream_config, renderer, needs_restart),
		cpal::SampleFormat::I16 => build_output_stream::<i16>(&device, stream_config, renderer, needs_restart),
		cpal::SampleFormat::I32 => build_output_stream::<i32>(&device, stream_config, renderer, needs_restart),
		cpal::SampleFormat::U16 => build_output_stream::<u16>(&device, stream_config, renderer, needs_restart),
		cpal::SampleFormat::U8 => build_output_stream::<u8>(&device, stream_config, renderer, needs_restart),
		cpal::SampleFormat::I8 => build_output_stream::<i8>(&device, stream_config, renderer, needs_restart),
		other => {
			return Err(format!("표본 꼴 {} 은 받지 않습니다", other));
		}
	}?;
	stream.play().map_err(|error| format!("{}", error))?;
	Ok(RunningStream {
		_stream: Some(stream),
		device_id: read_device_id(&device),
		sample_rate,
	})
}

//==============================================================================
/// 꼴 하나로 스트림 짓기. (믹서가 실수로 채운 것을 장치 꼴로 바꾼다. 장치가 빠지면 다시 열라고 알리고, 그 밖의 오류는 한 번만 알린다)
/// - 믹서는 스트림을 다시 열 때만 잠깐 잠긴다. 소리 스레드는 기다리지 않고 그 동안 0 을 낸다.
/// - 콜백 스레드의 첫 부름에서 크롬의 소리 스레드와 같은 우선순위로 올린다. (threadpriority.rs)
//==============================================================================
fn build_output_stream<T>(device: &cpal::Device, stream_config: cpal::StreamConfig, renderer: &Arc<std::sync::Mutex<MixerRenderer>>, needs_restart: &Arc<AtomicBool>) -> Result<cpal::Stream, String>
where
	T: cpal::SizedSample + cpal::FromSample<f32>,
{
	let channel_count = stream_config.channels as usize;
	let mut float_output: Vec<f32> = Vec::new();
	let is_error_reported = Arc::new(AtomicBool::new(false));
	let callback_renderer = renderer.clone();
	let error_needs_restart = needs_restart.clone();
	let sample_rate = stream_config.sample_rate;
	let mut is_thread_promoted = false;
	device.build_output_stream::<T, _, _>(
		stream_config,
		move |output: &mut [T], _: &cpal::OutputCallbackInfo| {
			if !is_thread_promoted {
				is_thread_promoted = true;
				super::threadpriority::promote_current_thread(output.len() / channel_count.max(1), sample_rate);
			}
			if float_output.len() < output.len() {
				float_output.resize(output.len(), 0.0);
			}
			let float_slice = &mut float_output[..output.len()];
			match callback_renderer.try_lock() {
				Ok(mut renderer) => {
					renderer.render_interleaved(float_slice, channel_count);
				}
				Err(_) => {
					float_slice.fill(0.0);
				}
			}
			for (sample, value) in output.iter_mut().zip(float_slice.iter()) {
				*sample = T::from_sample(*value);
			}
		},
		move |error| {
			match error.kind() {
				cpal::ErrorKind::DeviceNotAvailable | cpal::ErrorKind::StreamInvalidated => {
					error_needs_restart.store(true, Ordering::Release);
				}
				_ => {
					if !is_error_reported.swap(true, Ordering::Relaxed) {
						eprintln!("AudioManager: 소리 장치 오류. ({})", error);
					}
				}
			}
		},
		None,
	).map_err(|error| format!("{}", error))
}
