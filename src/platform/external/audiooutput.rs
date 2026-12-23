//==============================================================================
//! 바깥 갈래의 소리 내기.
//! - 데스크탑의 cpal 출력(platform/audio/cpaloutput.rs) 자리다. 믹서를 지어 끼운 플랫폼의 start_audio 에 손잡이로 넘기고, 플랫폼의 소리 스레드가 그 손잡이로 표본을 채운다.
//! - 끝: 엔진 루프가 끝날 때(runner.rs) 플랫폼의 stop_audio 를 부른다. 엔진은 지워지지 않아 버리는 때를 기다릴 수 없다.
//==============================================================================
use super::runner::with_external_platform;
use super::PlatformAudioRenderer;
use crate::platform::audio::mixer::{MixerCommand, MixerRenderer, MixerShared};
use std::cell::Cell;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};

/// 플랫폼이 표본율을 알리지 않았을 때의 표본율. (헤르츠)
const DEFAULT_SAMPLE_RATE: f64 = 48000.0;

thread_local! {
	/// 플랫폼이 소리를 내고 있는지. (start_audio 가 된 뒤부터 stop_audio 를 부를 때까지)
	static IS_AUDIO_STARTED: Cell<bool> = const { Cell::new(false) };
}

//==============================================================================
/// 출력 스트림 관리자 자리. (버리면 소리를 끝낸다)
//==============================================================================
pub(crate) struct StreamManager;

impl StreamManager {
	//==============================================================================
	/// 시작. (플랫폼에 믹서의 손잡이를 넘긴다. 소리는 한 번에 하나만 낸다)
	//==============================================================================
	pub(crate) fn start(command_receiver: Receiver<MixerCommand>, shared: Arc<MixerShared>) -> Result<StreamManager, String> {
		if IS_AUDIO_STARTED.get() {
			return Err(String::from("플랫폼이 이미 소리를 내고 있습니다"));
		}
		let mut renderer = MixerRenderer::new(command_receiver, shared, 0.0);
		renderer.set_sample_rate(DEFAULT_SAMPLE_RATE);
		let audio_renderer = PlatformAudioRenderer {
			renderer: Arc::new(Mutex::new(renderer)),
		};
		with_external_platform(|external_platform| external_platform.start_audio(audio_renderer)).ok_or_else(|| String::from("끼운 플랫폼이 없습니다"))??;
		IS_AUDIO_STARTED.set(true);
		Ok(StreamManager)
	}
}

impl Drop for StreamManager {
	//==============================================================================
	/// 소리 끝내기.
	//==============================================================================
	fn drop(&mut self) {
		stop_audio();
	}
}

//==============================================================================
/// 플랫폼의 소리 끝내기. (내고 있을 때만)
//==============================================================================
pub(super) fn stop_audio() {
	if IS_AUDIO_STARTED.replace(false) {
		with_external_platform(|external_platform| external_platform.stop_audio());
	}
}
