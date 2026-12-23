//==============================================================================
//! 네이티브 오디오 백엔드. (데스크탑과 바깥 갈래, 소리 출력 위의 엔진 믹서)
//! - AudioContext 자리: 소리 출력을 열고 그 표본율로 도는 믹서(mixer.rs). 출력이 없으면 한 번 알리고 다시 열지 않는다.
//!   출력은 데스크탑이 cpal(cpaloutput.rs), 바깥 갈래가 끼운 플랫폼(platform/external/audiooutput.rs)이다. 둘 다 StreamManager 라는 같은 이름이다.
//!   브라우저 자동재생 정책이 없어서 user gesture 는 처음부터 있는 것으로 둔다. sample_rate(), current_time() 은 웹 AudioContext 와 같은 이름이다.
//! - 노드 그래프는 원본 WebAudio 와 같고 셈도 크롬과 같다. (mixer.rs 머리 주석)
//!   AudioPlayer 하나 = 소스 + GainNode (+ 0 이 아닌 좌우를 처음 걸면 StereoPannerNode), 내보낼 곳(AudioOutputNode)을 주면 그 버스로, 없으면 출력으로.
//!   AudioBus 하나 = 출력에 이은 GainNode. (AudioGainNode, 원본 getGainNode) 버스로 만든 플레이어는 버스 손잡이를 들고 있어,
//!   원본 WebAudio 처럼 이어진 플레이어가 있는 동안 버스가 살아 있다. 손잡이가 모두 없어지면 노드를 뺀다.
//! - 컨텍스트 멈춤(SoundSystem 이 음소거 동안 부른다): 믹서가 그리기를 멈춰 소리와 시계가 그 자리에서 선다. (원본 AudioContext.suspend) resume 이 다시 돌린다.
//! - 컨텍스트 시계(get_audio_context_time)는 그린 시간이다. (원본 currentTime, 128 프레임 퀀텀마다 128 / 표본율 초씩 오른다)
//! - AudioBuffer 자리: 푼 소리를 Arc 로 든다. 복제는 값싸다. 해석은 decode 가 원본의 크롬 decodeAudioData 와 같게 한다.
//!   (webm, ogg 의 Opus 와 Vorbis, mp3, wav, flac, m4a 와 aac 의 AAC. 앞뒤 다듬기, 44100Hz, WebAudio 스피커 규칙으로 내린 1 채널이나 2 채널)
//! - AudioStream 자리: 스트리밍으로 읽은 소리. (원본 AudioLoadType.streaming, 압축된 자리(파일 경로나 바이트)와 다듬기 계획만 든다)
//!   틀 때 플레이어마다 풀개 스레드가 조각마다 풀어 링 버퍼(128 KiB)를 채우고 믹서의 스트리밍 소스가 읽는다. (streaming.rs, 표본은 통째로 푼 버퍼와 같다)
//! - 음량, 좌우, 정지는 다음 렌더 퀀텀부터 바로 바뀐다. 재생 빠르기는 다음 재생부터다. (원본과 같다)
//! - 음량은 GainNode 의 AudioParam 이다. 음량 설정은 원본 gain.value 대입, SoundSystem 은 원본처럼 자동화(setValueAtTime 들)와 stop(when)을 건다.
//!   지금 gain.value(get_gain_value)는 소리 스레드가 퀀텀마다 셈한 내재 값이다.
//! - BeepPlayer 의 톤은 원본 playTone 처럼 믹서에 OscillatorNode → GainNode(엔벨로프 자동화) → 출력을 짓는다. (셈은 크롬과 같다, oscillator.rs)
//!   파형의 대역 제한 표(PeriodicWave)는 원본 컨텍스트처럼 표본율마다 한 번 지어 둔다.
//==============================================================================
use super::audioparam::ParamAutomation;
#[cfg(not(vanilla_external_platform))]
use super::cpaloutput::StreamManager;
use super::decode::stream::StreamMedia;
use super::mixer::{AudioBufferData, MixerCommand, MixerShared};
use super::streaming::{create_stream_start, spawn_stream_feeder, AudioStreamData};
use super::oscillator::{OscillatorType, PeriodicWave};
use super::pannermath::PannerSettings;
use super::{GainAutomation, ListenerParam, PannerParam};
use crate::core::audiomanager::AudioManagerState;
use crate::platform::assetfile;
use crate::misc::beepplayer::{BeepEnvelope, BeepWaveform, BEEP_FLOOR_VOLUME};
#[cfg(vanilla_external_platform)]
use crate::platform::external::audiooutput::StreamManager;
use crate::resource::audioasset::{AudioAsset, AudioLoadType, AUTOMATIC_STREAMING_BYTE_THRESHOLD};
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::channel;
use std::sync::mpsc::Sender;
use std::sync::Arc;

//==============================================================================
/// 공유 오디오 컨텍스트. (원본 AudioContext 자리, 장치 스트림과 믹서로 가는 길)
/// - AudioManager 가 하나 들고, get_audio_context 로 빌려 읽는다. (게임 코드가 직접 만들지 않는다)
///
/// # 예제
/// 장치를 열고 표본율과 시계 읽기
/// ```rust,no_run
/// use vanilla::AudioManager;
///
/// let audio_manager = AudioManager::new();
/// audio_manager.resume_context();
/// let audio_context = audio_manager.get_audio_context();
/// if let Some(audio_context) = audio_context.as_deref() {
/// 	assert!(audio_context.sample_rate() > 0.0);
/// 	assert!(audio_context.current_time() >= 0.0);
/// }
/// ```
//==============================================================================
pub struct AudioContext {
	_stream_manager: StreamManager,
	mixer_link: Rc<MixerLink>,
}

impl AudioContext {
	//==============================================================================
	/// 표본율. (원본 audioContext.sampleRate, 장치의 표본율)
	///
	/// # 돌려줌
	/// 지금 연 출력 장치의 표본율. (Hz, 장치가 바뀌면 새 장치의 것)
	//==============================================================================
	pub fn sample_rate(&self) -> f32 {
		self.mixer_link.shared.get_sample_rate() as f32
	}

	//==============================================================================
	/// 시계. (초, 원본 audioContext.currentTime)
	///
	/// # 돌려줌
	/// 컨텍스트를 만든 뒤 그린 시간. (초, 128 프레임 퀀텀마다 오르고 멈춰 둔 동안은 선다)
	//==============================================================================
	pub fn current_time(&self) -> f64 {
		self.mixer_link.get_current_time()
	}
}

//==============================================================================
/// 푼 소리. (원본 AudioBuffer 자리, 복제는 Arc 하나라 값싸다)
/// - AudioAsset 이 들고, get_audio_buffer 로 받는다. 소리 장치 없이도 그 자리에서 푼다.
///
/// # 예제
/// 푼 소리는 44100Hz 이고 5.1 채널도 2 채널로 내린다
/// ```rust
/// use vanilla::{Engine, EngineConfiguration};
///
/// let engine = Engine::new(EngineConfiguration::new());
/// let audio_asset = engine.load_audio_asset("tests/assets/audio/flac_51.flac").unwrap();
/// let audio_buffer = audio_asset.get_audio_buffer().unwrap();
/// assert_eq!(audio_buffer.sample_rate(), 44100.0);
/// assert_eq!(audio_buffer.number_of_channels(), 2);
/// assert_eq!(audio_buffer.duration(), audio_buffer.length() as f64 / 44100.0);
///
/// let mono_asset = engine.load_audio_asset("tests/assets/audio/mp3_mono22.mp3").unwrap();
/// let mono_buffer = mono_asset.get_audio_buffer().unwrap();
/// assert_eq!(mono_buffer.number_of_channels(), 1);
/// assert_eq!(mono_buffer.sample_rate(), 44100.0);
/// ```
//==============================================================================
#[derive(Clone)]
pub struct AudioBuffer {
	data: Arc<AudioBufferData>,
}

impl AudioBuffer {
	//==============================================================================
	/// 재생 시간. (초, 원본 duration)
	///
	/// # 돌려줌
	/// 프레임 수 / 표본율. (초)
	//==============================================================================
	pub fn duration(&self) -> f64 {
		self.data.get_length() as f64 / self.data.sample_rate
	}

	//==============================================================================
	/// 프레임 수. (원본 length)
	///
	/// # 돌려줌
	/// 채널 하나의 표본 수. (첫 채널의 길이)
	//==============================================================================
	pub fn length(&self) -> usize {
		self.data.get_length()
	}

	//==============================================================================
	/// 채널 수. (원본 numberOfChannels, 데스크탑은 스피커 규칙으로 내린 1 이나 2)
	///
	/// # 돌려줌
	/// 1 이나 2.
	//==============================================================================
	pub fn number_of_channels(&self) -> usize {
		self.data.channel_list.len()
	}

	//==============================================================================
	/// 표본율. (원본 sampleRate, 44100)
	///
	/// # 돌려줌
	/// 푼 소리의 표본율. (Hz, 늘 44100)
	//==============================================================================
	pub fn sample_rate(&self) -> f32 {
		self.data.sample_rate as f32
	}
}

//==============================================================================
/// 스트리밍으로 읽은 소리. (데스크탑: 압축된 자리와 머리를 Arc 로 든다, 복제는 값싸다)
//==============================================================================
#[derive(Clone)]
pub(crate) struct AudioStream {
	data: Arc<AudioStreamData>,
}

impl AudioStream {
	//==============================================================================
	/// 길이. (초, 열 때는 컨테이너로 셈한 어림, 끝까지 한 번 풀면 푼 길이)
	//==============================================================================
	pub(crate) fn get_duration(&self) -> f64 {
		self.data.get_frame_count() as f64 / super::decode::DECODE_SAMPLE_RATE as f64
	}

	//==============================================================================
	/// 틀 주소. (파일에서 읽었으면 그 경로, 메모리면 None)
	//==============================================================================
	pub(crate) fn get_stream_url(&self) -> Option<String> {
		match &self.data.stream_media {
			StreamMedia::File(path) => {
				Some(path.to_string_lossy().to_string())
			}
			StreamMedia::Bytes(_) => {
				None
			}
		}
	}
}

//==============================================================================
/// 버스의 GainNode. (원본 AudioBus.getGainNode, 마지막 손잡이가 없어지면 믹서에서 뺀다)
//==============================================================================
pub struct MixerGainNode {
	inner: Rc<MixerGainNodeInner>,
}

struct MixerGainNodeInner {
	mixer_link: Rc<MixerLink>,
	bus_id: u64,
}

impl Drop for MixerGainNodeInner {
	//==============================================================================
	/// 버스 손잡이가 모두 없어지면 믹서에서 버스 노드를 뺀다. (그 버스로 내는 플레이어가 남아 있으면 그것이 빠진 뒤에)
	//==============================================================================
	fn drop(&mut self) {
		self.mixer_link.send(MixerCommand::RemoveBus { bus_id: self.bus_id });
	}
}

/// 버스의 GainNode 자리. (원본 AudioBus.getGainNode, 버스를 나눠 든다)
pub type AudioGainNode = Rc<MixerGainNode>;
/// 플레이어가 소리를 내보낼 곳. (원본 AudioPlayer 생성자의 outputNode 자리, 그 버스로 낸다. AudioGainNode 의 as_deref)
pub type AudioOutputNode<'a> = &'a MixerGainNode;

/// 데스크탑에는 자동재생 정책이 없다.
pub const HAS_USER_GESTURE_AT_START: bool = true;

//==============================================================================
/// 믹서로 가는 길. (명령을 보내고 시계를 읽는다, 노드 번호를 매긴다)
//==============================================================================
struct MixerLink {
	command_sender: Sender<MixerCommand>,
	shared: Arc<MixerShared>,
	next_node_id: Cell<u64>,
}

impl MixerLink {
	//==============================================================================
	/// 믹서에 명령 보내기. (소리 스레드가 끝났으면 버린다)
	//==============================================================================
	fn send(&self, command: MixerCommand) {
		let _ = self.command_sender.send(command);
	}

	//==============================================================================
	/// 새 노드 번호. (1 부터 하나씩 오른다)
	//==============================================================================
	fn create_node_id(&self) -> u64 {
		let node_id = self.next_node_id.get() + 1;
		self.next_node_id.set(node_id);
		node_id
	}

	//==============================================================================
	/// 컨텍스트 시계. (초, 그린 시간)
	//==============================================================================
	fn get_current_time(&self) -> f64 {
		self.shared.get_rendered_seconds()
	}
}

//==============================================================================
/// 매니저가 드는 백엔드 상태.
//==============================================================================
pub struct AudioPlatformState {
	/// 소리 장치를 열지 못했는지. (한 번 실패하면 다시 열지 않는다)
	is_audio_context_failed: bool,
	/// 컨텍스트를 멈춰 두었는지.
	is_audio_context_suspended: bool,
	/// 믹서로 가는 길. (컨텍스트가 있을 때)
	mixer_link: Option<Rc<MixerLink>>,
	/// 비프 파형의 대역 제한 표. (컨텍스트 표본율의 것)
	periodic_wave_list: Vec<Arc<PeriodicWave>>,
}

//==============================================================================
/// 백엔드 상태 생성.
//==============================================================================
pub fn create_audio_platform_state() -> AudioPlatformState {
	AudioPlatformState {
		is_audio_context_failed: false,
		is_audio_context_suspended: false,
		mixer_link: None,
		periodic_wave_list: Vec::new(),
	}
}

//==============================================================================
/// 오디오 컨텍스트 생성. (소리 출력을 열고 믹서를 소리 스레드에 넘긴다)
//==============================================================================
pub fn create_audio_context(audio_platform_state: &mut AudioPlatformState) -> Option<AudioContext> {
	if audio_platform_state.is_audio_context_failed {
		return None;
	}
	let (command_sender, command_receiver) = channel();
	let shared = Arc::new(MixerShared::new(0.0));
	match StreamManager::start(command_receiver, shared.clone()) {
		Ok(stream_manager) => {
			let mixer_link = Rc::new(MixerLink {
				command_sender,
				shared,
				next_node_id: Cell::new(0),
			});
			audio_platform_state.is_audio_context_suspended = false;
			audio_platform_state.mixer_link = Some(mixer_link.clone());
			Some(AudioContext {
				_stream_manager: stream_manager,
				mixer_link,
			})
		}
		Err(error) => {
			eprintln!("AudioManager: 소리 장치를 열지 못했습니다. 소리 없이 계속합니다. ({})", error);
			audio_platform_state.is_audio_context_failed = true;
			None
		}
	}
}

//==============================================================================
/// 오디오 컨텍스트 재개. (suspend_audio_context 로 멈춰 둔 것만 다시 돌린다)
//==============================================================================
pub fn resume_audio_context(state_cell: &Rc<RefCell<AudioManagerState>>) {
	let state = &mut *state_cell.borrow_mut();
	let platform_state = &mut state.platform_state;
	if state.audio_context.is_none() || !platform_state.is_audio_context_suspended {
		return;
	}
	if let Some(mixer_link) = &platform_state.mixer_link {
		mixer_link.send(MixerCommand::Resume);
	}
	platform_state.is_audio_context_suspended = false;
}

//==============================================================================
/// 오디오 컨텍스트 멈춤. (돌고 있을 때만 그리기와 시계를 세운다, 원본 audioContext.suspend() 자리)
//==============================================================================
pub fn suspend_audio_context(state_cell: &Rc<RefCell<AudioManagerState>>) {
	let state = &mut *state_cell.borrow_mut();
	let platform_state = &mut state.platform_state;
	if state.audio_context.is_none() || platform_state.is_audio_context_suspended {
		return;
	}
	if let Some(mixer_link) = &platform_state.mixer_link {
		mixer_link.send(MixerCommand::Suspend);
		// 원본 suspend() 는 약속이 풀린 뒤(소리 스레드가 멈춘 뒤)에 currentTime 이 선다. 소리 스레드가 멈춤을 받을 때까지 기다린다. (다음 퀀텀 경계까지, 장치가 콜백을 안 주면 바로 포기)
		let deadline = std::time::Instant::now() + std::time::Duration::from_millis(200);
		while !mixer_link.shared.is_suspended_acknowledged() && std::time::Instant::now() < deadline {
			std::thread::sleep(std::time::Duration::from_millis(1));
		}
	}
	platform_state.is_audio_context_suspended = true;
}

//==============================================================================
/// 재생하기 전에 멈춘 컨텍스트 깨우기. (원본 AudioPlayer.play 가 "suspended" 면 resume() 뒤에 트는 자리, 데스크탑은 그 자리에서 돈다)
//==============================================================================
pub fn resume_audio_context_before_playback(state_cell: &Rc<RefCell<AudioManagerState>>) {
	resume_audio_context(state_cell);
}

//==============================================================================
/// 오디오 컨텍스트가 있고 돌고 있는지. (멈춰 둔 동안은 거짓)
//==============================================================================
pub fn is_audio_context_running(state: &AudioManagerState) -> bool {
	state.audio_context.is_some() && !state.platform_state.is_audio_context_suspended
}

//==============================================================================
/// 오디오 컨텍스트 시계. (초, 원본 audioContext.currentTime 자리, 그린 프레임 수 / 표본율, 없으면 0)
//==============================================================================
pub fn get_audio_context_time(state: &AudioManagerState) -> f64 {
	state.platform_state.mixer_link.as_ref().map(|mixer_link| mixer_link.get_current_time()).unwrap_or(0.0)
}

//==============================================================================
/// 리스너 값 대입. (원본 audioContext.listener.positionX.value = 값 들, 컨텍스트가 없으면 아무것도 하지 않는다, 초안)
//==============================================================================
pub fn set_listener_param_value(state: &mut AudioManagerState, param: ListenerParam, value: f32) {
	if let Some(mixer_link) = &state.platform_state.mixer_link {
		mixer_link.send(MixerCommand::ListenerAutomation { param, automation: ParamAutomation::SetValue { value } });
	}
}

//==============================================================================
/// 플레이어 하나의 소리 내는 부분. (믹서의 플레이어 노드, 지금 소스의 세대)
//==============================================================================
pub struct AudioPlayerBackend {
	mixer_link: Option<Rc<MixerLink>>,
	player_id: u64,
	/// 내보내는 버스. (원본처럼 이어진 동안 버스를 살려 둔다)
	_output_gain_node: Option<Rc<MixerGainNodeInner>>,
	/// 시작한 소스의 세대와 믹서가 끝냈다고 알린 세대.
	started_generation: u64,
	ended_generation: Arc<AtomicU64>,
	/// GainNode 의 gain 내재 값. (원본 gain.value 가 읽는 값, 소리 스레드가 퀀텀마다 쓴다)
	gain_value: Arc<AtomicU32>,
	is_source_active: bool,
	playback_rate: f64,
}

//==============================================================================
/// 자동화를 믹서의 AudioParam 호출로.
//==============================================================================
fn to_param_automation(automation: GainAutomation) -> ParamAutomation {
	match automation {
		GainAutomation::SetValueAtTime { value, time } => {
			ParamAutomation::SetValueAtTime { value, time }
		}
		GainAutomation::LinearRampToValueAtTime { value, time } => {
			ParamAutomation::LinearRampToValueAtTime { value, time }
		}
		GainAutomation::ExponentialRampToValueAtTime { value, time } => {
			ParamAutomation::ExponentialRampToValueAtTime { value, time }
		}
		GainAutomation::SetTargetAtTime { target, time, time_constant } => {
			ParamAutomation::SetTargetAtTime { target, time, time_constant }
		}
		GainAutomation::CancelScheduledValues { time } => {
			ParamAutomation::CancelScheduledValues { time }
		}
	}
}

impl AudioPlayerBackend {
	//==============================================================================
	/// 생성. (내보낼 버스를 주면 그 버스로, 없으면 출력으로. 컨텍스트가 없으면 소리 없는 플레이어)
	//==============================================================================
	pub fn create(state: &mut AudioManagerState, output_node: Option<AudioOutputNode<'_>>) -> AudioPlayerBackend {
		let output_gain_node = output_node.map(|output_node| output_node.inner.clone());
		let mixer_link = match &output_gain_node {
			Some(output_gain_node) => {
				Some(output_gain_node.mixer_link.clone())
			}
			None => {
				state.platform_state.mixer_link.clone()
			}
		};
		AudioPlayerBackend::create_with_output(mixer_link, output_gain_node)
	}

	//==============================================================================
	/// 소리 없는 플레이어 생성. (시험)
	//==============================================================================
	#[cfg(test)]
	pub fn create_silent() -> AudioPlayerBackend {
		AudioPlayerBackend::create_with_output(None, None)
	}

	//==============================================================================
	/// 믹서에 플레이어 노드를 더하고 생성. (믹서가 없으면 소리 없는 플레이어)
	//==============================================================================
	fn create_with_output(mixer_link: Option<Rc<MixerLink>>, output_gain_node: Option<Rc<MixerGainNodeInner>>) -> AudioPlayerBackend {
		let ended_generation = Arc::new(AtomicU64::new(0));
		let gain_value = Arc::new(AtomicU32::new(1.0f32.to_bits()));
		let player_id = match &mixer_link {
			Some(mixer_link) => {
				let player_id = mixer_link.create_node_id();
				mixer_link.send(MixerCommand::AddPlayer {
					player_id,
					output_bus_id: output_gain_node.as_ref().map(|output_gain_node| output_gain_node.bus_id),
					ended_generation: ended_generation.clone(),
					gain_value: gain_value.clone(),
				});
				player_id
			}
			None => {
				0
			}
		};
		AudioPlayerBackend {
			mixer_link,
			player_id,
			_output_gain_node: output_gain_node,
			started_generation: 0,
			ended_generation,
			gain_value,
			is_source_active: false,
			playback_rate: 1.0,
		}
	}

	//==============================================================================
	/// 믹서에 명령 보내기. (소리 없는 플레이어면 버린다)
	//==============================================================================
	fn send(&self, command: MixerCommand) {
		if let Some(mixer_link) = &self.mixer_link {
			mixer_link.send(command);
		}
	}

	//==============================================================================
	/// 소리를 낼 수 있는지. (원본 audioContext && gain_node)
	//==============================================================================
	pub fn is_available(&self) -> bool {
		self.mixer_link.is_some()
	}

	//==============================================================================
	/// 재생 중인 소스를 멈춘다. (원본 source.stop())
	//==============================================================================
	pub fn stop_source(&mut self) {
		if self.is_source_active {
			self.send(MixerCommand::StopSource { player_id: self.player_id, time: 0.0 });
			self.is_source_active = false;
		}
	}

	//==============================================================================
	/// 그 시각에 소스를 멈춘다. (원본 source.stop(when), 끝나면 is_playing 이 거짓이 된다)
	//==============================================================================
	pub fn stop_source_at_time(&mut self, time: f64) {
		if self.is_source_active {
			self.send(MixerCommand::StopSource { player_id: self.player_id, time });
		}
	}

	//==============================================================================
	/// 정지.
	//==============================================================================
	pub fn stop(&mut self) {
		self.stop_source();
	}

	//==============================================================================
	/// 재생 시작. (버퍼를 time 초부터, 루프면 버퍼 전체를 되풀이. 원본 createBufferSource + start(0, time))
	//==============================================================================
	pub fn start_playback(&mut self, audio_buffer: &AudioBuffer, is_loop: bool, time: f64) {
		if self.mixer_link.is_none() {
			return;
		}
		self.started_generation += 1;
		self.send(MixerCommand::StartSource {
			player_id: self.player_id,
			audio_buffer: audio_buffer.data.clone(),
			is_loop,
			offset_seconds: time,
			playback_rate: self.playback_rate,
			generation: self.started_generation,
		});
		self.is_source_active = true;
	}

	//==============================================================================
	/// 스트리밍 재생 시작. (time 초부터, 루프면 끝에서 처음으로 이어 튼다. 원본 미디어 요소 currentTime = time, play())
	/// - 시작 자리는 버퍼와 같게 잡는다. (빠르기 1 이면 TimeToSampleFrame, 아니면 소수 자리) 정수 부분까지는 풀개가 처음부터 풀어 버린다.
	/// - 처음부터 틀면 링을 그 자리에서 한 번 채워 첫 퀀텀부터 소리가 난다. 앞으로 건너뛰면 풀개 스레드가 건너뛰는 동안 소리가 늦을 수 있다. (자리는 컨텍스트 시계를 따른다)
	//==============================================================================
	pub(crate) fn start_stream_playback(&mut self, audio_stream: &AudioStream, is_loop: bool, time: f64) {
		if self.mixer_link.is_none() {
			return;
		}
		let (mut stream_feeder, stream_ring_reader, start_virtual_read_index, skip_frame_count) = create_stream_start(audio_stream.data.clone(), is_loop, time, self.playback_rate);
		if time <= 0.0 {
			stream_feeder.pump();
		}
		self.started_generation += 1;
		self.send(MixerCommand::StartStream {
			player_id: self.player_id,
			stream_ring_reader,
			start_virtual_read_index,
			skip_frame_count,
			is_loop,
			playback_rate: self.playback_rate,
			generation: self.started_generation,
		});
		spawn_stream_feeder(stream_feeder);
		self.is_source_active = true;
	}

	//==============================================================================
	/// 스트리밍 소리의 지금 자리. (웹은 미디어 요소의 currentTime, 데스크탑은 컨텍스트 시계로 셈하므로 None)
	//==============================================================================
	pub(crate) fn get_stream_time(&self) -> Option<f64> {
		None
	}

	//==============================================================================
	/// 애셋을 바꿀 때 멈춘 스트리밍이 받아 둔 것을 놓는다. (데스크탑은 멈추면 링과 풀개 스레드를 바로 놓아 할 일이 없다, 웹은 미디어 요소)
	//==============================================================================
	pub(crate) fn release_idle_stream(&mut self, _stream_url: Option<&str>) {}

	//==============================================================================
	/// 재생 빠르기 설정. (1 이면 그대로, 음 높이도 같이 바뀐다, 다음 재생부터)
	//==============================================================================
	pub fn set_playback_rate(&mut self, playback_rate: f64) {
		self.playback_rate = playback_rate;
	}

	//==============================================================================
	/// 좌우 설정. (-1 왼쪽 ~ 1 오른쪽, 0 이 아니면 GainNode 와 내보낼 곳 사이에 StereoPannerNode 를 끼운다. 원본 SoundSystem.playEffect, 웹 백엔드와 같다)
	//==============================================================================
	pub fn set_pan(&mut self, pan: f32) {
		self.send(MixerCommand::SetPlayerPan { player_id: self.player_id, pan });
	}

	//==============================================================================
	/// 공간 소리 설정. (처음이면 GainNode(와 StereoPannerNode) 뒤에 PannerNode 를 끼운다, 초안)
	//==============================================================================
	pub fn set_panner_settings(&mut self, settings: PannerSettings) {
		self.send(MixerCommand::SetPlayerPanner { player_id: self.player_id, settings });
	}

	//==============================================================================
	/// PannerNode 의 자리나 방향 값 대입. (원본 panner.positionX.value = 값, 초안)
	//==============================================================================
	pub fn set_panner_param_value(&mut self, param: PannerParam, value: f32) {
		self.send(MixerCommand::PlayerPannerAutomation { player_id: self.player_id, param, automation: ParamAutomation::SetValue { value } });
	}

	//==============================================================================
	/// 음량 설정. (GainNode 의 값, 0 ~ 1)
	//==============================================================================
	pub fn set_gain(&mut self, gain: f32) {
		// 원본 gain.value 대입: 읽는 값은 바로 바뀌고 믹서에는 setValueAtTime(값, 지금)이 들어간다.
		self.gain_value.store(gain.to_bits(), Ordering::Release);
		self.send(MixerCommand::PlayerGainAutomation { player_id: self.player_id, automation: ParamAutomation::SetValue { value: gain } });
	}

	//==============================================================================
	/// 음량 자동화. (원본 gain.setValueAtTime 들)
	//==============================================================================
	pub fn apply_gain_automation(&mut self, automation: GainAutomation) {
		self.send(MixerCommand::PlayerGainAutomation { player_id: self.player_id, automation: to_param_automation(automation) });
	}

	//==============================================================================
	/// 지금 음량. (원본 gain.value 읽기)
	//==============================================================================
	pub fn get_gain_value(&self) -> f32 {
		f32::from_bits(self.gain_value.load(Ordering::Acquire))
	}

	//==============================================================================
	/// 재생 중인지. (시작한 소스를 믹서가 아직 끝내지 않았으면 참, 원본 onended 전)
	//==============================================================================
	pub fn is_playing(&self) -> bool {
		self.is_source_active && self.ended_generation.load(Ordering::Acquire) < self.started_generation
	}
}

impl Drop for AudioPlayerBackend {
	//==============================================================================
	/// 믹서에 플레이어를 놓는다고 알린다. (원본 WebAudio 소스 노드처럼 트는 소리는 끝까지 울고, 끝나면 믹서가 노드를 뺀다)
	//==============================================================================
	fn drop(&mut self) {
		self.send(MixerCommand::RemovePlayer { player_id: self.player_id });
	}
}

//==============================================================================
/// 버스 하나의 소리 모으는 부분. (출력에 이은 GainNode)
//==============================================================================
pub struct AudioBusBackend {
	gain_node: Option<AudioGainNode>,
}

impl AudioBusBackend {
	//==============================================================================
	/// 생성. (컨텍스트가 있으면 믹서에 버스 노드를 더한다. 없으면 소리 없는 버스)
	//==============================================================================
	pub fn create(state: &mut AudioManagerState) -> AudioBusBackend {
		let gain_node = state.platform_state.mixer_link.as_ref().map(|mixer_link| {
			let bus_id = mixer_link.create_node_id();
			mixer_link.send(MixerCommand::AddBus { bus_id });
			Rc::new(MixerGainNode {
				inner: Rc::new(MixerGainNodeInner {
					mixer_link: mixer_link.clone(),
					bus_id,
				}),
			})
		});
		AudioBusBackend {
			gain_node,
		}
	}

	//==============================================================================
	/// 소리를 모을 수 있는지. (원본 audioContext && gain_node)
	//==============================================================================
	pub fn is_available(&self) -> bool {
		self.gain_node.is_some()
	}

	//==============================================================================
	/// 음량 설정. (버스 GainNode 의 값, 0 ~ 1)
	//==============================================================================
	pub fn set_gain(&mut self, gain: f32) {
		if let Some(gain_node) = &self.gain_node {
			gain_node.inner.mixer_link.send(MixerCommand::BusGainAutomation { bus_id: gain_node.inner.bus_id, automation: ParamAutomation::SetValue { value: gain } });
		}
	}

	//==============================================================================
	/// 음량 자동화. (원본 SoundSystem 이 버스 gain 에 거는 setTargetAtTime 들)
	//==============================================================================
	pub fn apply_gain_automation(&mut self, automation: GainAutomation) {
		if let Some(gain_node) = &self.gain_node {
			gain_node.inner.mixer_link.send(MixerCommand::BusGainAutomation { bus_id: gain_node.inner.bus_id, automation: to_param_automation(automation) });
		}
	}

	//==============================================================================
	/// 이 버스로 트는 플레이어 백엔드 생성. (버스가 소리 없으면 소리 없는 플레이어)
	//==============================================================================
	pub fn create_player_backend(&mut self) -> AudioPlayerBackend {
		match &self.gain_node {
			Some(gain_node) => {
				AudioPlayerBackend::create_with_output(Some(gain_node.inner.mixer_link.clone()), Some(gain_node.inner.clone()))
			}
			None => {
				AudioPlayerBackend::create_with_output(None, None)
			}
		}
	}

	//==============================================================================
	/// 버스 GainNode. (원본 getGainNode 자리, 소리 없는 버스는 None)
	//==============================================================================
	pub fn get_gain_node(&self) -> Option<&AudioGainNode> {
		self.gain_node.as_ref()
	}
}

//==============================================================================
/// 파일 읽기. (그 자리에서 읽고 디코딩한다, 읽은 파일은 리소스 사용량에 적는다)
//==============================================================================
pub fn load_audio_file(audio_asset: &Rc<AudioAsset>, asset_path: &Path, load_type: AudioLoadType) -> Result<(), String> {
	// 스트리밍이거나 자동인데 문턱보다 크면 머리만 읽는다. (원본은 자동이면 받는 머리의 Content-Length 로 가린다)
	let is_streamed = match load_type {
		AudioLoadType::Streaming => {
			true
		}
		AudioLoadType::Automatic => {
			assetfile::read_file_length(asset_path).map(|byte_length| byte_length > AUTOMATIC_STREAMING_BYTE_THRESHOLD).unwrap_or(false)
		}
		AudioLoadType::DecompressOnLoad => {
			false
		}
	};
	if is_streamed {
		return match AudioStreamData::open(StreamMedia::File(asset_path.to_path_buf())) {
			Ok(audio_stream_data) => {
				crate::base::platform::record_loaded_file(&asset_path.to_string_lossy(), assetfile::read_file_length(asset_path).unwrap_or(0));
				audio_asset.set_audio_stream(AudioStream { data: Arc::new(audio_stream_data) });
				Ok(())
			}
			Err(error) => {
				let load_error = format!("Error loading sound: {} ({})", asset_path.display(), error);
				audio_asset.set_load_error(load_error.clone());
				Err(load_error)
			}
		};
	}
	let decode_result = assetfile::read_file(asset_path).map_err(|error| format!("{}", error)).and_then(|bytes| {
		crate::base::platform::record_loaded_file(&asset_path.to_string_lossy(), bytes.len() as u64);
		create_audio_buffer(&bytes)
	});
	match decode_result {
		Ok(audio_buffer) => {
			audio_asset.set_audio_buffer(audio_buffer);
			Ok(())
		}
		Err(error) => {
			let load_error = format!("Error loading sound: {} ({})", asset_path.display(), error);
			audio_asset.set_load_error(load_error.clone());
			Err(load_error)
		}
	}
}

//==============================================================================
/// 메모리에서 읽기. (그 자리에서 디코딩한다)
//==============================================================================
pub fn load_audio_bytes(audio_asset: &Rc<AudioAsset>, bytes: Vec<u8>, load_type: AudioLoadType) -> Result<(), String> {
	// 스트리밍이거나 자동인데 문턱보다 크면 압축된 바이트를 그대로 든다. (원본 blob: 주소)
	let is_streamed = load_type == AudioLoadType::Streaming || (load_type == AudioLoadType::Automatic && bytes.len() as u64 > AUTOMATIC_STREAMING_BYTE_THRESHOLD);
	if is_streamed {
		return match AudioStreamData::open(StreamMedia::Bytes(Arc::from(bytes))) {
			Ok(audio_stream_data) => {
				audio_asset.set_audio_stream(AudioStream { data: Arc::new(audio_stream_data) });
				Ok(())
			}
			Err(error) => {
				let load_error = format!("Error loading sound from memory ({})", error);
				audio_asset.set_load_error(load_error.clone());
				Err(load_error)
			}
		};
	}
	match create_audio_buffer(&bytes) {
		Ok(audio_buffer) => {
			audio_asset.set_audio_buffer(audio_buffer);
			Ok(())
		}
		Err(error) => {
			let load_error = format!("Error loading sound from memory ({})", error);
			audio_asset.set_load_error(load_error.clone());
			Err(load_error)
		}
	}
}

//==============================================================================
/// 소리 파일 바이트를 버퍼로. (decode 가 크롬 decodeAudioData 처럼 푼 1 채널이나 2 채널)
//==============================================================================
fn create_audio_buffer(bytes: &[u8]) -> Result<AudioBuffer, String> {
	let decoded_audio = super::decode::decode_audio_data(bytes)?;
	Ok(AudioBuffer {
		data: Arc::new(AudioBufferData {
			sample_rate: decoded_audio.sample_rate as f64,
			channel_list: decoded_audio.channel_data,
		}),
	})
}

//==============================================================================
/// 버퍼의 재생 시간. (초)
//==============================================================================
pub fn get_audio_buffer_duration(audio_buffer: &AudioBuffer) -> f64 {
	audio_buffer.duration()
}

//==============================================================================
/// 비프 톤 하나 재생. (원본 playTone 의 그래프를 믹서에: OscillatorNode → GainNode → 출력, 시각은 지금 컨텍스트 시계 + 지연)
//==============================================================================
pub fn play_beep_tone(state: &mut AudioManagerState, beep_envelope: &BeepEnvelope) {
	let platform_state = &mut state.platform_state;
	let Some(mixer_link) = platform_state.mixer_link.clone() else {
		return;
	};
	let sample_rate = mixer_link.shared.get_sample_rate() as f32;
	let periodic_wave = get_periodic_wave(&mut platform_state.periodic_wave_list, to_oscillator_type(beep_envelope.waveform), sample_rate);
	if let Some(command) = create_beep_command(beep_envelope, periodic_wave, mixer_link.get_current_time()) {
		mixer_link.send(command);
	}
}

//==============================================================================
/// 비프 명령. (current_time: 부른 때의 컨텍스트 시계)
/// - 원본처럼 frequency.setValueAtTime(frequency, start), gain 의 setValueAtTime(바닥, start), linearRamp(최고, attack 끝),
///   setValueAtTime(최고, release 시작), exponentialRamp(바닥, 끝), start(start), stop(끝 + 0.01).
/// - 시각이 음수면 원본 AudioParam, start 가 RangeError 를 던져 아무것도 틀지 않는 것처럼 보내지 않는다.
/// - start 는 크롬처럼 부른 때의 시계보다 앞으로 두지 않고, stop 은 0 보다 앞으로 두지 않는다.
//==============================================================================
fn create_beep_command(beep_envelope: &BeepEnvelope, periodic_wave: Arc<PeriodicWave>, current_time: f64) -> Option<MixerCommand> {
	let beep_schedule = beep_envelope.get_schedule(current_time);
	let time_list = [beep_schedule.start_time, beep_schedule.attack_end_time, beep_schedule.release_start_time, beep_schedule.end_time, beep_schedule.stop_time];
	if time_list.iter().any(|time| !(*time >= 0.0) || !time.is_finite()) {
		return None;
	}
	Some(MixerCommand::PlayBeep {
		periodic_wave,
		frequency: beep_envelope.frequency as f32,
		gain_automation_list: [
			ParamAutomation::SetValueAtTime { value: BEEP_FLOOR_VOLUME as f32, time: beep_schedule.start_time },
			ParamAutomation::LinearRampToValueAtTime { value: beep_envelope.peak_volume as f32, time: beep_schedule.attack_end_time },
			ParamAutomation::SetValueAtTime { value: beep_envelope.peak_volume as f32, time: beep_schedule.release_start_time },
			ParamAutomation::ExponentialRampToValueAtTime { value: BEEP_FLOOR_VOLUME as f32, time: beep_schedule.end_time },
		],
		call_time: current_time,
		start_time: beep_schedule.start_time.max(current_time),
		stop_time: beep_schedule.stop_time,
	})
}

//==============================================================================
/// 파형의 대역 제한 표. (원본 컨텍스트가 표본율마다 한 번 짓는 PeriodicWave 처럼 지어 둔다, 표본율이 바뀌면 새로)
//==============================================================================
fn get_periodic_wave(periodic_wave_list: &mut Vec<Arc<PeriodicWave>>, oscillator_type: OscillatorType, sample_rate: f32) -> Arc<PeriodicWave> {
	if let Some(periodic_wave) = periodic_wave_list.iter().find(|periodic_wave| periodic_wave.get_oscillator_type() == oscillator_type && periodic_wave.get_sample_rate() == sample_rate) {
		return periodic_wave.clone();
	}
	periodic_wave_list.retain(|periodic_wave| periodic_wave.get_sample_rate() == sample_rate);
	let periodic_wave = Arc::new(PeriodicWave::create_basic_waveform(sample_rate, oscillator_type));
	periodic_wave_list.push(periodic_wave.clone());
	periodic_wave
}

//==============================================================================
/// 비프 파형을 오실레이터 종류로.
//==============================================================================
fn to_oscillator_type(beep_waveform: BeepWaveform) -> OscillatorType {
	match beep_waveform {
		BeepWaveform::Sine => {
			OscillatorType::Sine
		}
		BeepWaveform::Square => {
			OscillatorType::Square
		}
		BeepWaveform::Sawtooth => {
			OscillatorType::Sawtooth
		}
		BeepWaveform::Triangle => {
			OscillatorType::Triangle
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::platform::audio::mixer::MixerRenderer;
	use std::sync::mpsc::channel;

	//==============================================================================
	/// base64 풀기. (시험 기대값)
	//==============================================================================
	fn decode_base64(text: &str) -> Vec<u8> {
		let mut byte_list = Vec::with_capacity(text.len() / 4 * 3);
		let mut buffer = 0u32;
		let mut bit_count = 0;
		for character in text.bytes() {
			let value = match character {
				b'A'..=b'Z' => character - b'A',
				b'a'..=b'z' => character - b'a' + 26,
				b'0'..=b'9' => character - b'0' + 52,
				b'+' => 62,
				b'/' => 63,
				_ => continue,
			};
			buffer = (buffer << 6) | value as u32;
			bit_count += 6;
			if bit_count >= 8 {
				bit_count -= 8;
				byte_list.push((buffer >> bit_count) as u8);
			}
		}
		byte_list
	}

	//==============================================================================
	/// 크롬(158) OfflineAudioContext 의 원본 playTone 그래프와 표본마다 견준다. (tests/assets/mixer/chromebeep.cjs 가 찍은 chrome_beep.json)
	/// - 네 파형, 프리셋 시퀀스, 표본 사이 시작, 그리는 도중 부르기, 표본율 22050(표 2048 칸), 96000(표 16384 칸), 3 점과 5 점 보간, 나이퀴스트 가까이.
	/// - 크롬의 오실레이터 커널은 CPU 마다 다르다. 기대값을 찍은 CPU 와 같으면 1e-6, 다르면 1e-4 안으로 본다.
	//==============================================================================
	#[test]
	fn beep_matches_chrome_offline_rendering() {
		let json: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/assets/mixer/chrome_beep.json")).expect("chrome_beep.json")).expect("json");
		let chrome_architecture = json["architecture"].as_str().unwrap();
		let architecture = if cfg!(target_arch = "aarch64") {
			"arm64"
		}
		else if cfg!(target_arch = "x86_64") {
			"x64"
		}
		else {
			"ia32"
		};
		let tolerance = if architecture == chrome_architecture { 1e-6 } else { 1e-4 };
		let case_list = json["cases"].as_array().unwrap();
		assert_eq!(case_list.len(), 9);
		for test_case in case_list {
			let name = test_case["name"].as_str().unwrap();
			let context_rate = test_case["contextRate"].as_f64().unwrap();
			let render_length = test_case["renderLength"].as_u64().unwrap() as usize;
			let volume = test_case["volume"].as_f64().unwrap() as f32;
			let expected_list: Vec<f32> = decode_base64(test_case["samples"].as_str().unwrap()).chunks(4).map(|bytes| f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])).collect();
			assert_eq!(expected_list.len(), render_length);
			let (command_sender, command_receiver) = channel();
			let mut renderer = MixerRenderer::new(command_receiver, Arc::new(MixerShared::new(context_rate)), context_rate);
			let mut periodic_wave_list = Vec::new();
			let mut output = vec![0.0f32; render_length * 2];
			let mut rendered_frame_count = 0usize;
			for call in test_case["callList"].as_array().unwrap() {
				let call_time = call["callTime"].as_f64().unwrap();
				let call_frame = (call_time * context_rate).round() as usize;
				renderer.render_interleaved(&mut output[rendered_frame_count * 2..call_frame * 2], 2);
				rendered_frame_count = call_frame;
				for tone in call["toneList"].as_array().unwrap() {
					let beep_waveform = match tone["waveform"].as_str().unwrap() {
						"square" => BeepWaveform::Square,
						"sawtooth" => BeepWaveform::Sawtooth,
						"triangle" => BeepWaveform::Triangle,
						_ => BeepWaveform::Sine,
					};
					let beep_envelope = BeepEnvelope::create((tone["frequency"].as_f64().unwrap() as f32) as f64, tone["duration"].as_f64().unwrap(), beep_waveform, tone["delay"].as_f64().unwrap(), volume as f64, (tone["volumeScale"].as_f64().unwrap() as f32) as f64);
					let periodic_wave = get_periodic_wave(&mut periodic_wave_list, to_oscillator_type(beep_waveform), context_rate as f32);
					command_sender.send(create_beep_command(&beep_envelope, periodic_wave, call_time).unwrap()).unwrap();
				}
			}
			renderer.render_interleaved(&mut output[rendered_frame_count * 2..], 2);
			let mut maximum_difference = 0.0f64;
			for (frame_index, expected) in expected_list.iter().enumerate() {
				let left = output[frame_index * 2];
				assert_eq!(left, output[frame_index * 2 + 1], "{} 자리 {}: 왼쪽과 오른쪽", name, frame_index);
				let difference = (left as f64 - *expected as f64).abs();
				maximum_difference = maximum_difference.max(difference);
				assert!(difference < tolerance, "{} 자리 {}: {} / {}", name, frame_index, left, expected);
			}
			println!("{}: 가장 큰 차이 {:e}", name, maximum_difference);
		}
	}

	//==============================================================================
	/// 바깥 갈래: 끼운 플랫폼의 손잡이로 받은 표본이, 같은 비프를 믹서로 바로 그린 표본과 비트까지 같다. 매니저를 버리면 소리를 끝낸다.
	//==============================================================================
	#[cfg(vanilla_external_platform)]
	#[test]
	fn external_platform_receives_mixer_samples() {
		use crate::{install_external_platform, AudioManager, BeepPlayer, ExternalPlatform, PlatformAudioRenderer, PlatformEvent, PlatformGraphicSource, PlatformScreenRequest, PlatformScreenState};

		#[derive(Default)]
		struct SoundState {
			audio_renderer: Option<PlatformAudioRenderer>,
			stop_count: u32,
		}

		struct SoundPlatform(Rc<RefCell<SoundState>>);

		impl ExternalPlatform for SoundPlatform {
			fn get_name(&self) -> &str {
				"sound"
			}

			fn create_screen(&mut self, _screen_request: &PlatformScreenRequest) -> Result<PlatformGraphicSource, String> {
				Err(String::from("no screen"))
			}

			fn read_screen_state(&self) -> PlatformScreenState {
				PlatformScreenState::default()
			}

			fn poll_events(&mut self, _event_list: &mut Vec<PlatformEvent>) {
			}

			fn present_screen(&mut self) -> Result<(), String> {
				Ok(())
			}

			fn start_audio(&mut self, audio_renderer: PlatformAudioRenderer) -> Result<(), String> {
				audio_renderer.set_sample_rate(44100.0);
				self.0.borrow_mut().audio_renderer = Some(audio_renderer);
				Ok(())
			}

			fn stop_audio(&mut self) {
				self.0.borrow_mut().stop_count += 1;
			}
		}

		const CONTEXT_RATE: f64 = 44100.0;
		const FIRST_FRAME_COUNT: usize = 1000;
		const SECOND_FRAME_COUNT: usize = 6000;
		let sound_state = Rc::new(RefCell::new(SoundState::default()));
		install_external_platform(Box::new(SoundPlatform(sound_state.clone())));
		let audio_manager = AudioManager::new();
		audio_manager.resume_context();
		assert_eq!(audio_manager.get_audio_context().as_deref().map(|audio_context| audio_context.sample_rate()), Some(CONTEXT_RATE as f32));
		let second_audio_manager = AudioManager::new();
		second_audio_manager.resume_context();
		assert!(second_audio_manager.get_audio_context().is_none(), "소리는 한 번에 하나만 낸다");
		let audio_renderer = sound_state.borrow().audio_renderer.clone().unwrap();
		let mut output = vec![9.0f32; (FIRST_FRAME_COUNT + SECOND_FRAME_COUNT) * 2];
		audio_renderer.render_interleaved(&mut output[..FIRST_FRAME_COUNT * 2], 2);
		let call_time = audio_manager.get_audio_context().as_deref().unwrap().current_time();
		BeepPlayer::new(&audio_manager, 0.5).play_tone(660.0, 0.05, BeepWaveform::Square, 0.01, 1.0);
		audio_renderer.render_interleaved(&mut output[FIRST_FRAME_COUNT * 2..], 2);

		let (command_sender, command_receiver) = channel();
		let mut renderer = MixerRenderer::new(command_receiver, Arc::new(MixerShared::new(CONTEXT_RATE)), CONTEXT_RATE);
		let mut expected_output = vec![9.0f32; output.len()];
		renderer.render_interleaved(&mut expected_output[..FIRST_FRAME_COUNT * 2], 2);
		let beep_envelope = BeepEnvelope::create(660.0, 0.05, BeepWaveform::Square, 0.01, 0.5, 1.0);
		let periodic_wave = get_periodic_wave(&mut Vec::new(), OscillatorType::Square, CONTEXT_RATE as f32);
		command_sender.send(create_beep_command(&beep_envelope, periodic_wave, call_time).unwrap()).unwrap();
		renderer.render_interleaved(&mut expected_output[FIRST_FRAME_COUNT * 2..], 2);
		assert_eq!(output.iter().map(|sample| sample.to_bits()).collect::<Vec<u32>>(), expected_output.iter().map(|sample| sample.to_bits()).collect::<Vec<u32>>());
		assert!(output[..FIRST_FRAME_COUNT * 2].iter().all(|sample| *sample == 0.0));
		assert!(output.iter().any(|sample| sample.abs() > 0.1));

		assert_eq!(sound_state.borrow().stop_count, 0);
		drop(audio_manager);
		assert_eq!(sound_state.borrow().stop_count, 1);
	}

	//==============================================================================
	/// 시각이 음수면 보내지 않고, 시작은 부른 때의 시계보다 앞으로 두지 않는다.
	//==============================================================================
	#[test]
	fn beep_command_follows_original_time_rules() {
		let periodic_wave = Arc::new(PeriodicWave::create_basic_waveform(48000.0, OscillatorType::Sine));
		let negative_envelope = BeepEnvelope::create(440.0, 0.05, BeepWaveform::Sine, -1.0, 0.35, 1.0);
		assert!(create_beep_command(&negative_envelope, periodic_wave.clone(), 0.5).is_none());
		let beep_envelope = BeepEnvelope::create(440.0, 0.05, BeepWaveform::Sine, 0.25, 0.35, 1.0);
		match create_beep_command(&beep_envelope, periodic_wave, 0.5) {
			Some(MixerCommand::PlayBeep { call_time, start_time, stop_time, frequency, .. }) => {
				assert_eq!(call_time, 0.5);
				assert_eq!(start_time, 0.75);
				assert_eq!(stop_time, (0.75 + 0.05) + 0.01);
				assert_eq!(frequency, 440.0);
			}
			_ => {
				panic!("비프 명령");
			}
		}
	}
}
