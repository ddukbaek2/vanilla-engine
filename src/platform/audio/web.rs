//==============================================================================
//! 웹 오디오 백엔드. (wasm32, WebAudio 를 web-sys 로 직접 부른다)
//! - 원본 audiomanager.js, audioplayer.js, audioasset.js, beepplayer.js 의 WebAudio 호출을 그대로 옮겼다.
//! - AudioContext: 원본처럼 AudioContext, 없으면 webkitAudioContext. user gesture 뒤에 만든다. (create_audio_player 는 그 전에도 만든다)
//! - resume: "suspended" 나 "interrupted"(iOS WebKit 의 비표준 상태) 일 때만 resume() 하고 거부는 넘긴다.
//!   상태는 문자열로 읽는다. (web-sys 의 AudioContextState 에 "interrupted" 가 없다)
//! - iOS 시계 확인: 원본 verifyContextClock 그대로. (2026-10-22 03:41, iOS 26.6.2 버전업 대응)
//!   복원 뒤 "running" 인데 0.5초 동안 current_time 이 실제 시간의 1/4 보다 덜 흐르면 suspend() 후 resume() 하고 다시 확인한다.
//!   그 resume() 이 거부되면 같은 간격 뒤 resume_context() 로 다시 복원한다. 한 번에 하나만 돈다.
//! - 디코딩: 원본처럼 OfflineAudioContext(1, 1, 44100) 로 한다. 없으면 잠시 쓰는 AudioContext 로 하고 닫는다.
//! - 컨텍스트 멈춤: 원본 SoundSystem.applyContextPause 처럼 "running" 일 때만 suspend() 하고, 거부되면 알리고 넘긴다.
//! - 좌우(pan): 원본 SoundSystem.playEffect 처럼 0 이 아니면 StereoPannerNode 를 GainNode 와 출력 사이에 끼운다. (createStereoPanner 가 없으면 끼우지 않는다)
//! - 버스: 원본 AudioBus 처럼 출력에 이은 GainNode 하나다. 버스로 만든 플레이어는 GainNode 를 출력 대신 버스의 GainNode 에 잇는다.
//! - 플레이어의 내보낼 곳(AudioOutputNode): 원본 AudioPlayer 생성자의 outputNode 처럼 AudioNode 를 받아 플레이어의 GainNode 를 잇는다. (없으면 출력)
//! - fetch 응답이 실패 코드면 원본처럼 디코딩 전에 실패로 친다.
//! - 비동기: 프로미스는 wasm-bindgen-futures 의 spawn_local 과 JsFuture 로 기다린다. (원본 then / await 자리)
//!   콜백은 매니저나 플레이어의 상태를 Weak 로 들어, 그 사이 버려졌으면 아무것도 하지 않는다.
//! - 원본과 다른 점:
//!   플레이어를 버려도 원본처럼 트는 소스 노드는 끝까지 운다. 재개를 기다리던 재생도 재개 뒤에 튼다. (원본은 그 콜백이 플레이어를 붙든다)
//!   onended 를 스스로 풀리는 콜백(Closure::once_into_js)으로 바꿔 버린 클로저를 부르지 않고, 끝나면 GainNode 들을 뗀다.
//! - 한 플레이어는 소리 하나다. 재개를 기다리는 사이 다른 소스가 시작됐으면 원본 startPlayback 처럼 그것을 멈추고 튼다.
//!
//! # 예제
//! fetch 와 디코딩이 끝나기를 기다린 뒤 길이 보기 (웹은 끝나야 버퍼가 생긴다, 데스크탑에서도 같은 코드가 돈다)
//! ```rust,no_run
//! use std::rc::Rc;
//! use vanilla::{AudioAsset, Engine, EngineConfiguration};
//!
//! let engine = Engine::new(EngineConfiguration::new());
//! let audio_asset = Rc::new(AudioAsset::new());
//! let audio_load_handle = audio_asset.load_from_asset(&engine, "tests/assets/audio/wav_s16_stereo.wav");
//! engine.spawn_task(move |_engine_context| async move {
//! 	if audio_load_handle.await.is_ok() {
//! 		assert!(audio_asset.get_duration() > 0.0);
//! 	}
//! });
//! ```
//==============================================================================
use super::pannermath::{DistanceModel, PannerSettings, PanningModel};
use super::{GainAutomation, ListenerParam, PannerParam};
use crate::core::audiomanager::{resume_audio_manager_state, AudioManagerState};
use crate::misc::beepplayer::{BeepEnvelope, BeepWaveform, BEEP_FLOOR_VOLUME};
use crate::resource::audioasset::{AudioAsset, AudioLoadType, AUTOMATIC_STREAMING_BYTE_THRESHOLD};
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::{spawn_local, JsFuture};

/// 공유 오디오 컨텍스트.
pub type AudioContext = web_sys::AudioContext;
/// 디코딩한 소리.
pub type AudioBuffer = web_sys::AudioBuffer;
/// 버스의 GainNode. (원본 AudioBus.getGainNode)
pub type AudioGainNode = web_sys::GainNode;
/// 플레이어가 소리를 내보낼 곳. (원본 AudioPlayer 생성자의 outputNode, 플레이어의 GainNode 를 거기에 잇는다. AudioGainNode 의 as_deref 나 다른 AudioNode)
pub type AudioOutputNode<'a> = &'a web_sys::AudioNode;

/// 브라우저는 첫 user gesture 전에 AudioContext 를 만들면 경고를 띄운다.
pub const HAS_USER_GESTURE_AT_START: bool = false;
/// OfflineAudioContext 로 디코딩할 때의 샘플레이트. (재생하는 AudioContext 의 샘플레이트가 다르면 재생할 때 맞춰진다)
const DECODE_SAMPLE_RATE: f32 = 44100.0;
/// iOS 에서 복원 뒤 시계(current_time)가 흐르는지 보는 간격. (초, 2026-10-22 03:41, iOS 26.6.2 버전업 대응)
const CONTEXT_CLOCK_CHECK_INTERVAL: f64 = 0.5;
/// 그 간격 동안 시계가 이 비율보다 덜 흐르면 멈춘 것으로 본다. (2026-10-22 03:41, iOS 26.6.2 버전업 대응)
const CONTEXT_CLOCK_MINIMUM_RATIO: f64 = 0.25;

//==============================================================================
/// 매니저가 드는 백엔드 상태.
//==============================================================================
pub struct AudioPlatformState {
	/// 리스너 값 아홉. (자리, 앞, 위, 옛 브라우저의 setPosition, setOrientation 에 쓴다, 초안)
	listener_value_list: [f32; 9],
	/// iOS(iPadOS 포함) 인지.
	is_ios: bool,
	/// 시계 확인이 돌고 있는지. (한 번에 하나만)
	is_verifying_context_clock: bool,
}

//==============================================================================
/// 백엔드 상태 생성. (iOS 판별)
//==============================================================================
pub fn create_audio_platform_state() -> AudioPlatformState {
	AudioPlatformState {
		listener_value_list: [0.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, 1.0, 0.0],
		is_ios: detect_ios(),
		is_verifying_context_clock: false,
	}
}

//==============================================================================
/// iOS(iPadOS 포함) 판별. (원본 platform.js 의 platform_name 순서 + 데스크탑 모드 iPad 는 터치 지점 수로)
//==============================================================================
fn detect_ios() -> bool {
	let window = match web_sys::window() {
		Some(window) => {
			window
		}
		None => {
			return false;
		}
	};
	let navigator = window.navigator();
	let user_agent = navigator.user_agent().unwrap_or_default().to_lowercase();
	if user_agent.contains("windows") || user_agent.contains("valve steam gameoverlay") {
		return false;
	}
	if user_agent.contains("ipad") || user_agent.contains("iphone") || user_agent.contains("ipod") {
		return true;
	}
	let is_mac_os = user_agent.contains("macintosh") || user_agent.contains("mac os x");
	is_mac_os && navigator.max_touch_points() > 1
}

//==============================================================================
/// 전역 이름으로 생성자를 불러 객체를 만든다. (webkit 접두 생성자)
//==============================================================================
fn construct_global(global_name: &str, argument_list: &js_sys::Array) -> Option<JsValue> {
	let window = web_sys::window()?;
	let constructor_value = js_sys::Reflect::get(&window, &JsValue::from_str(global_name)).ok()?;
	let constructor_function = constructor_value.dyn_into::<js_sys::Function>().ok()?;
	js_sys::Reflect::construct(&constructor_function, argument_list).ok()
}

//==============================================================================
/// 오디오 컨텍스트 생성. (AudioContext, 없으면 webkitAudioContext)
//==============================================================================
pub fn create_audio_context(_audio_platform_state: &mut AudioPlatformState) -> Option<AudioContext> {
	match web_sys::AudioContext::new() {
		Ok(audio_context) => {
			Some(audio_context)
		}
		Err(_) => {
			let empty_argument_list = js_sys::Array::new();
			let audio_context_value = construct_global("webkitAudioContext", &empty_argument_list)?;
			Some(audio_context_value.unchecked_into::<AudioContext>())
		}
	}
}

//==============================================================================
/// 오디오 컨텍스트 상태 문자열. ("suspended", "running", "closed", iOS 의 "interrupted")
//==============================================================================
fn get_audio_context_state_name(audio_context: &AudioContext) -> String {
	match js_sys::Reflect::get(audio_context, &JsValue::from_str("state")) {
		Ok(state_value) => {
			state_value.as_string().unwrap_or_default()
		}
		Err(_) => {
			String::new()
		}
	}
}

//==============================================================================
/// 오디오 컨텍스트 시계. (초, audio_context.currentTime, 컨텍스트가 없으면 0)
//==============================================================================
pub fn get_audio_context_time(state: &AudioManagerState) -> f64 {
	match &state.audio_context {
		Some(audio_context) => {
			audio_context.current_time()
		}
		None => {
			0.0
		}
	}
}

//==============================================================================
/// 오디오 컨텍스트 상태가 "running" 인지.
//==============================================================================
fn is_context_state_running(audio_context: &AudioContext) -> bool {
	get_audio_context_state_name(audio_context) == "running"
}

//==============================================================================
/// 오디오 컨텍스트가 있고 돌고 있는지. (원본 audioContext !== null && state === "running")
//==============================================================================
pub fn is_audio_context_running(state: &AudioManagerState) -> bool {
	match &state.audio_context {
		Some(audio_context) => {
			is_context_state_running(audio_context)
		}
		None => {
			false
		}
	}
}

//==============================================================================
/// 지금 시각. (초, performance.now())
//==============================================================================
fn get_performance_seconds() -> f64 {
	let performance = web_sys::window().and_then(|window| window.performance());
	match performance {
		Some(performance) => {
			performance.now() / 1000.0
		}
		None => {
			0.0
		}
	}
}

//==============================================================================
/// 문서가 보이는지. (document.visibilityState === "visible")
//==============================================================================
fn is_document_visible() -> bool {
	let document = web_sys::window().and_then(|window| window.document());
	match document {
		Some(document) => {
			document.visibility_state() == web_sys::VisibilityState::Visible
		}
		None => {
			false
		}
	}
}

//==============================================================================
/// 몇 초 뒤에 한 번 부른다. (setTimeout)
//==============================================================================
fn set_timeout_seconds(delay_seconds: f64, callback: impl FnOnce() + 'static) {
	let window = match web_sys::window() {
		Some(window) => {
			window
		}
		None => {
			return;
		}
	};
	let callback_function = Closure::once_into_js(callback);
	let delay_milliseconds = (delay_seconds * 1000.0) as i32;
	let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(callback_function.unchecked_ref(), delay_milliseconds);
}

//==============================================================================
/// 오디오 컨텍스트 재개. (user gesture 뒤, 컨텍스트가 있을 때 AudioManager 가 부른다)
/// - "suspended" 나 "interrupted" 일 때만 재개를 시도한다. 거부되면 다음 호출에서 다시 하므로 넘긴다.
/// - iOS 는 복원된 뒤 "running" 이어도 시계가 멈춰 소리가 나지 않는 일이 있어 확인한다.
//==============================================================================
pub fn resume_audio_context(state_cell: &Rc<RefCell<AudioManagerState>>) {
	let (audio_context, is_ios) = {
		let state = state_cell.borrow();
		match &state.audio_context {
			Some(audio_context) => {
				(audio_context.clone(), state.platform_state.is_ios)
			}
			None => {
				return;
			}
		}
	};
	let state_name = get_audio_context_state_name(&audio_context);
	if state_name != "suspended" && state_name != "interrupted" {
		return;
	}
	let resume_promise = match audio_context.resume() {
		Ok(resume_promise) => {
			resume_promise
		}
		Err(_) => {
			return;
		}
	};
	let weak_state_cell = Rc::downgrade(state_cell);
	spawn_local(async move {
		if JsFuture::from(resume_promise).await.is_err() {
			return;
		}
		if is_ios && is_context_state_running(&audio_context) {
			if let Some(state_cell) = weak_state_cell.upgrade() {
				verify_context_clock(&state_cell, audio_context);
			}
		}
	});
}

//==============================================================================
/// 재생하기 전에 멈춘 컨텍스트 깨우기. (웹은 AudioPlayerBackend::start_playback 이 원본처럼 "suspended" 면 resume() 을 기다렸다 틀어 할 일이 없다)
//==============================================================================
pub fn resume_audio_context_before_playback(_state_cell: &Rc<RefCell<AudioManagerState>>) {
}

//==============================================================================
/// 오디오 컨텍스트 멈춤. ("running" 일 때만 suspend(), 거부되면 알린다)
//==============================================================================
pub fn suspend_audio_context(state_cell: &Rc<RefCell<AudioManagerState>>) {
	let audio_context = match &state_cell.borrow().audio_context {
		Some(audio_context) => {
			audio_context.clone()
		}
		None => {
			return;
		}
	};
	if !is_context_state_running(&audio_context) {
		return;
	}
	let suspend_promise = match audio_context.suspend() {
		Ok(suspend_promise) => {
			suspend_promise
		}
		Err(error) => {
			web_sys::console::warn_2(&JsValue::from_str("[sound] AudioContext 를 멈추지 못했습니다."), &error);
			return;
		}
	};
	spawn_local(async move {
		if let Err(error) = JsFuture::from(suspend_promise).await {
			web_sys::console::warn_2(&JsValue::from_str("[sound] AudioContext 를 멈추지 못했습니다."), &error);
		}
	});
}

//==============================================================================
/// 복원 뒤 시계 확인. (iOS 전용, 원본 verifyContextClock)
/// - CONTEXT_CLOCK_CHECK_INTERVAL 동안 current_time 이 흐르는지 보고, 멈춰 있으면 suspend() 후 resume() 하고 다시 확인한다.
/// - 그 resume() 이 거부되면 같은 간격 뒤 resume_context() 로 다시 복원한다.
/// - 페이지가 가려지거나 컨텍스트가 "running" 이 아니게 되면 그만둔다.
//==============================================================================
fn verify_context_clock(state_cell: &Rc<RefCell<AudioManagerState>>, audio_context: AudioContext) {
	{
		let mut state = state_cell.borrow_mut();
		if state.platform_state.is_verifying_context_clock {
			return;
		}
		state.platform_state.is_verifying_context_clock = true;
	}
	let start_time = get_performance_seconds();
	let start_context_time = audio_context.current_time();
	let weak_state_cell = Rc::downgrade(state_cell);
	set_timeout_seconds(CONTEXT_CLOCK_CHECK_INTERVAL, move || {
		let state_cell = match weak_state_cell.upgrade() {
			Some(state_cell) => {
				state_cell
			}
			None => {
				return;
			}
		};
		let is_current_audio_context = {
			let mut state = state_cell.borrow_mut();
			state.platform_state.is_verifying_context_clock = false;
			state.audio_context.as_ref() == Some(&audio_context)
		};
		if !is_current_audio_context || !is_context_state_running(&audio_context) || !is_document_visible() {
			return;
		}
		let elapsed_time = get_performance_seconds() - start_time;
		let context_elapsed_time = audio_context.current_time() - start_context_time;
		if context_elapsed_time >= elapsed_time * CONTEXT_CLOCK_MINIMUM_RATIO {
			return;
		}
		let warning_message = format!("[AudioManager] iOS: 복원 뒤 running 인데 시계가 멈춰 있어 suspend 후 resume 한다. ({:.2}초 동안 {:.2}초)", elapsed_time, context_elapsed_time);
		web_sys::console::warn_1(&JsValue::from_str(&warning_message));
		spawn_local(async move {
			let is_restarted = restart_audio_context(&audio_context).await;
			if is_restarted {
				if is_context_state_running(&audio_context) {
					verify_context_clock(&state_cell, audio_context);
				}
			}
			else {
				// 거부되면 같은 간격 뒤 다시 복원한다. (스스로 멈춘 것이므로)
				let weak_state_cell = Rc::downgrade(&state_cell);
				set_timeout_seconds(CONTEXT_CLOCK_CHECK_INTERVAL, move || {
					if let Some(state_cell) = weak_state_cell.upgrade() {
						resume_audio_manager_state(&state_cell);
					}
				});
			}
		});
	});
}

//==============================================================================
/// suspend() 후 resume(). (둘 다 이루어지면 참)
//==============================================================================
async fn restart_audio_context(audio_context: &AudioContext) -> bool {
	let suspend_promise = match audio_context.suspend() {
		Ok(suspend_promise) => {
			suspend_promise
		}
		Err(_) => {
			return false;
		}
	};
	if JsFuture::from(suspend_promise).await.is_err() {
		return false;
	}
	let resume_promise = match audio_context.resume() {
		Ok(resume_promise) => {
			resume_promise
		}
		Err(_) => {
			return false;
		}
	};
	JsFuture::from(resume_promise).await.is_ok()
}

//==============================================================================
/// 플레이어 하나의 재생 상태. (onended 콜백과 재개 뒤 콜백이 같이 본다)
//==============================================================================
struct PlaybackState {
	audio_source: Option<web_sys::AudioBufferSourceNode>,
	/// 소스가 시작하기 전(컨텍스트를 깨우는 동안)에 받은 stop(when). (시작할 때 건다)
	pending_stop_time: Option<f64>,
	/// 지금 소스의 onended 콜백. (소스를 바꾸거나 멈출 때 떼고 버린다)
	ended_callback: Option<Closure<dyn FnMut()>>,
	is_playing: bool,
	/// 재생 요청 번호. (재생과 정지마다 늘려, 컨텍스트를 깨우는 동안 늦게 끝난 지난 요청이 소리를 내지 않게 한다)
	play_request_id: u64,
	/// 플레이어를 버렸는지. (트는 소리와 재개를 기다리는 재생은 끝까지 간다)
	is_released: bool,
	/// 재개를 기다리는 재생 수.
	waiting_resume_count: u32,
	/// 버린 플레이어의 GainNode 들. (소리가 끝나면 뗀다)
	released_node_list: Vec<web_sys::AudioNode>,
	/// 스트리밍 소리를 트는 미디어 요소. (처음 스트리밍으로 틀 때 만든다)
	media_playback: Option<MediaPlayback>,
}

impl PlaybackState {
	//==============================================================================
	/// 지금 소스를 멈추고 뗀다. (onended 를 먼저 비워 콜백이 오지 않게 한다)
	//==============================================================================
	fn stop_source(&mut self) {
		self.pending_stop_time = None;
		if let Some(audio_source) = self.audio_source.take() {
			let scheduled_source_node: &web_sys::AudioScheduledSourceNode = &audio_source;
			scheduled_source_node.set_onended(None);
			let _ = scheduled_source_node.stop();
		}
		self.ended_callback = None;
		if let Some(media_playback) = self.media_playback.as_mut() {
			media_playback.stop();
		}
	}

	//==============================================================================
	/// 미디어 요소로 트는 중인지.
	//==============================================================================
	fn is_media_playing(&self) -> bool {
		self.media_playback.as_ref().map(|media_playback| media_playback.is_media_playing).unwrap_or(false)
	}

	//==============================================================================
	/// 버린 플레이어의 소리가 다 끝났으면 GainNode 들을 뗀다.
	//==============================================================================
	fn disconnect_released_nodes_if_idle(&mut self) {
		if self.is_released && self.audio_source.is_none() && self.waiting_resume_count == 0 {
			for node in self.released_node_list.drain(..) {
				let _ = node.disconnect();
			}
		}
	}
}

//==============================================================================
/// 버린 플레이어의 소스를 끝까지 울린다. (onended 를 스스로 풀리는 콜백으로 바꾸고, 끝나면 GainNode 들을 뗀다)
///
/// # 인자
/// - `audio_source`: 트는 소스 노드.
/// - `node_list`: 끝나면 뗄 노드들.
//==============================================================================
fn release_source_until_end(audio_source: &web_sys::AudioBufferSourceNode, node_list: Vec<web_sys::AudioNode>) {
	let ended_callback = Closure::once_into_js(move || {
		for node in node_list.iter() {
			let _ = node.disconnect();
		}
	});
	let scheduled_source_node: &web_sys::AudioScheduledSourceNode = audio_source;
	scheduled_source_node.set_onended(Some(ended_callback.unchecked_ref()));
}

//==============================================================================
/// 리스너 값 대입. (audioContext.listener.positionX.value = 값 들, 초안)
/// - positionX 같은 AudioParam 이 없는 옛 브라우저는 setPosition, setOrientation 으로 세 값을 한꺼번에 건다. (state 의 리스너 값을 기억해 둔다)
//==============================================================================
pub fn set_listener_param_value(state: &mut AudioManagerState, param: ListenerParam, value: f32) {
	state.platform_state.listener_value_list[param as usize] = value;
	let Some(audio_context) = &state.audio_context else {
		return;
	};
	let listener = audio_context.listener();
	let name = ["positionX", "positionY", "positionZ", "forwardX", "forwardY", "forwardZ", "upX", "upY", "upZ"][param as usize];
	let audio_param = js_sys::Reflect::get(&listener, &JsValue::from_str(name)).ok().and_then(|value| value.dyn_into::<web_sys::AudioParam>().ok());
	match audio_param {
		Some(audio_param) => {
			audio_param.set_value(value);
		}
		None => {
			let value_list = state.platform_state.listener_value_list;
			if (param as usize) < 3 {
				listener.set_position(value_list[0] as f64, value_list[1] as f64, value_list[2] as f64);
			}
			else {
				listener.set_orientation(value_list[3] as f64, value_list[4] as f64, value_list[5] as f64, value_list[6] as f64, value_list[7] as f64, value_list[8] as f64);
			}
		}
	}
}

//==============================================================================
/// 플레이어 하나의 소리 내는 부분. (원본 AudioPlayer 의 audio_context, gain_node, audio_source)
//==============================================================================
pub struct AudioPlayerBackend {
	audio_context: Option<AudioContext>,
	gain_node: Option<web_sys::GainNode>,
	/// 소리를 내보내는 곳. (출력이나 버스의 GainNode, 좌우 노드를 끼울 때 그 뒤에 잇는다)
	output_node: Option<web_sys::AudioNode>,
	/// 좌우 노드. (StereoPannerNode, 0 이 아닌 좌우를 처음 걸 때 만든다)
	panner_node: Option<web_sys::AudioNode>,
	/// 공간 소리 노드. (PannerNode, 공간 소리를 처음 걸 때 좌우 노드나 GainNode 와 내보낼 곳 사이에 끼운다, 초안)
	spatial_panner_node: Option<web_sys::PannerNode>,
	playback_state: Rc<RefCell<PlaybackState>>,
	playback_rate: f64,
}

impl AudioPlayerBackend {
	//==============================================================================
	/// 생성. (컨텍스트가 있으면 GainNode 를 만들어 내보낼 곳에 잇는다, 내보낼 곳이 없으면 출력. 원본 AudioPlayer 생성자)
	//==============================================================================
	pub fn create(state: &mut AudioManagerState, output_node: Option<AudioOutputNode<'_>>) -> AudioPlayerBackend {
		let audio_context = state.audio_context.clone();
		let output_node = match output_node {
			Some(output_node) => {
				audio_context.as_ref().map(|_| output_node.clone())
			}
			None => {
				audio_context.as_ref().map(|audio_context| {
					let destination: web_sys::AudioNode = audio_context.destination().into();
					destination
				})
			}
		};
		AudioPlayerBackend::create_with_output(audio_context, output_node)
	}

	//==============================================================================
	/// 소리 없는 플레이어 생성. (시험)
	//==============================================================================
	#[cfg(test)]
	pub fn create_silent() -> AudioPlayerBackend {
		AudioPlayerBackend::create_with_output(None, None)
	}

	//==============================================================================
	/// 내보낼 곳을 정해 생성. (컨텍스트와 내보낼 곳이 있으면 GainNode 를 만들어 거기에 잇는다)
	//==============================================================================
	fn create_with_output(audio_context: Option<AudioContext>, output_node: Option<web_sys::AudioNode>) -> AudioPlayerBackend {
		let mut gain_node = None;
		if let (Some(audio_context), Some(output_node)) = (&audio_context, &output_node) {
			if let Ok(created_gain_node) = audio_context.create_gain() {
				let _ = created_gain_node.connect_with_audio_node(output_node);
				gain_node = Some(created_gain_node);
			}
		}
		AudioPlayerBackend {
			audio_context,
			gain_node,
			output_node,
			panner_node: None,
			spatial_panner_node: None,
			playback_state: Rc::new(RefCell::new(PlaybackState {
				pending_stop_time: None,
				audio_source: None,
				ended_callback: None,
				is_playing: false,
				play_request_id: 0,
				is_released: false,
				waiting_resume_count: 0,
				released_node_list: Vec::new(),
				media_playback: None,
			})),
			playback_rate: 1.0,
		}
	}

	//==============================================================================
	/// 소리를 낼 수 있는지. (원본 audioContext && gain_node)
	//==============================================================================
	pub fn is_available(&self) -> bool {
		self.audio_context.is_some() && self.gain_node.is_some()
	}

	//==============================================================================
	/// 재생 중인 소스를 멈춘다. (재생 여부 플래그는 그대로, 원본 play 의 앞부분)
	//==============================================================================
	pub fn stop_source(&mut self) {
		self.playback_state.borrow_mut().stop_source();
	}

	//==============================================================================
	/// 정지.
	//==============================================================================
	pub fn stop(&mut self) {
		let mut playback_state = self.playback_state.borrow_mut();
		// 컨텍스트를 깨우는 중인 재생 요청도 틀지 않게 한다.
		playback_state.play_request_id += 1;
		playback_state.stop_source();
		playback_state.is_playing = false;
	}

	//==============================================================================
	/// 재생 시작. (컨텍스트가 일시 중단돼 있으면 재개한 뒤에 튼다)
	/// - 깨우는 동안 stop 이나 다른 재생이 오면 요청 번호가 바뀌어 이 요청은 틀지 않는다. (재개를 거부하면 틀지 않는다)
	//==============================================================================
	pub fn start_playback(&mut self, audio_buffer: &AudioBuffer, is_loop: bool, time: f64) {
		let (audio_context, gain_node) = match (&self.audio_context, &self.gain_node) {
			(Some(audio_context), Some(gain_node)) => {
				(audio_context.clone(), gain_node.clone())
			}
			_ => {
				return;
			}
		};
		let play_request_id = {
			let mut playback_state = self.playback_state.borrow_mut();
			playback_state.play_request_id += 1;
			playback_state.play_request_id
		};
		if get_audio_context_state_name(&audio_context) == "suspended" {
			let resume_promise = match audio_context.resume() {
				Ok(resume_promise) => {
					resume_promise
				}
				Err(_) => {
					return;
				}
			};
			// 원본처럼 재개 콜백이 상태를 붙든다. (그 사이 플레이어를 버려도 재개 뒤에 튼다)
			let playback_state_cell = self.playback_state.clone();
			playback_state_cell.borrow_mut().waiting_resume_count += 1;
			let audio_buffer = audio_buffer.clone();
			let playback_rate = self.playback_rate;
			spawn_local(async move {
				let is_resumed = JsFuture::from(resume_promise).await.is_ok();
				playback_state_cell.borrow_mut().waiting_resume_count -= 1;
				let is_current_request = playback_state_cell.borrow().play_request_id == play_request_id;
				if is_resumed && is_current_request {
					start_source(&playback_state_cell, &audio_context, &gain_node, &audio_buffer, is_loop, time, playback_rate);
				}
				playback_state_cell.borrow_mut().disconnect_released_nodes_if_idle();
			});
			return;
		}
		start_source(&self.playback_state, &audio_context, &gain_node, audio_buffer, is_loop, time, self.playback_rate);
	}

	//==============================================================================
	/// 스트리밍 재생 시작. (미디어 요소를 MediaElementAudioSourceNode 로 이 플레이어의 GainNode 에 잇고 time 초부터 튼다, 원본 startStreamPlayback)
	/// - 컨텍스트가 일시 중단돼 있으면 재개한 뒤에 튼다. (깨우는 동안 stop 이나 다른 재생이 오면 틀지 않는다)
	//==============================================================================
	pub(crate) fn start_stream_playback(&mut self, audio_stream: &AudioStream, is_loop: bool, time: f64) {
		let (audio_context, gain_node) = match (&self.audio_context, &self.gain_node) {
			(Some(audio_context), Some(gain_node)) => {
				(audio_context.clone(), gain_node.clone())
			}
			_ => {
				return;
			}
		};
		let stream_url = match audio_stream.get_stream_url() {
			Some(stream_url) => {
				stream_url
			}
			None => {
				return;
			}
		};
		let play_request_id = {
			let mut playback_state = self.playback_state.borrow_mut();
			playback_state.play_request_id += 1;
			playback_state.play_request_id
		};
		let playback_rate = self.playback_rate;
		if get_audio_context_state_name(&audio_context) == "suspended" {
			let resume_promise = match audio_context.resume() {
				Ok(resume_promise) => {
					resume_promise
				}
				Err(_) => {
					return;
				}
			};
			let playback_state_cell = self.playback_state.clone();
			playback_state_cell.borrow_mut().waiting_resume_count += 1;
			spawn_local(async move {
				let is_resumed = JsFuture::from(resume_promise).await.is_ok();
				playback_state_cell.borrow_mut().waiting_resume_count -= 1;
				let is_current_request = playback_state_cell.borrow().play_request_id == play_request_id;
				if is_resumed && is_current_request {
					start_media_source(&playback_state_cell, &audio_context, &gain_node, &stream_url, is_loop, time, playback_rate);
				}
				playback_state_cell.borrow_mut().disconnect_released_nodes_if_idle();
			});
			return;
		}
		start_media_source(&self.playback_state, &audio_context, &gain_node, &stream_url, is_loop, time, playback_rate);
	}

	//==============================================================================
	/// 스트리밍 소리의 지금 자리. (미디어 요소의 currentTime, 미디어 요소로 트는 중이 아니면 None)
	//==============================================================================
	pub(crate) fn get_stream_time(&self) -> Option<f64> {
		let playback_state = self.playback_state.borrow();
		match playback_state.media_playback.as_ref() {
			Some(media_playback) if media_playback.is_media_playing && playback_state.is_playing => {
				let media: &web_sys::HtmlMediaElement = &media_playback.media_element;
				Some(media.current_time())
			}
			_ => {
				None
			}
		}
	}

	//==============================================================================
	/// 애셋을 바꿀 때 멈춘 미디어 요소가 받아 둔 것을 놓는다. (다른 주소면, 원본 setAudioAsset)
	//==============================================================================
	pub(crate) fn release_idle_stream(&mut self, stream_url: Option<&str>) {
		let mut playback_state = self.playback_state.borrow_mut();
		if let Some(media_playback) = playback_state.media_playback.as_mut() {
			if !media_playback.is_media_playing && media_playback.media_url.is_some() && media_playback.media_url.as_deref() != stream_url {
				release_media_element(&media_playback.media_element);
				media_playback.media_url = None;
			}
		}
	}

	//==============================================================================
	/// 재생 빠르기 설정. (1 이면 그대로, 음 높이도 같이 바뀐다, 다음 재생부터)
	//==============================================================================
	pub fn set_playback_rate(&mut self, playback_rate: f64) {
		self.playback_rate = playback_rate;
	}

	//==============================================================================
	/// 좌우 설정. (-1 왼쪽 ~ 1 오른쪽, 0 이 아니면 GainNode → StereoPannerNode → 출력으로 잇는다)
	//==============================================================================
	pub fn set_pan(&mut self, pan: f32) {
		if self.panner_node.is_none() && pan != 0.0 {
			self.panner_node = self.create_panner_node();
		}
		if let Some(panner_node) = &self.panner_node {
			let pan_parameter = js_sys::Reflect::get(panner_node, &JsValue::from_str("pan")).ok().and_then(|value| value.dyn_into::<web_sys::AudioParam>().ok());
			if let Some(pan_parameter) = pan_parameter {
				pan_parameter.set_value(pan);
			}
		}
	}

	//==============================================================================
	/// StereoPannerNode 를 만들어 GainNode 와 내보낼 곳(출력이나 버스) 사이에 끼운다. (createStereoPanner 가 없으면 None)
	//==============================================================================
	fn create_panner_node(&self) -> Option<web_sys::AudioNode> {
		let audio_context = self.audio_context.as_ref()?;
		let gain_node = self.gain_node.as_ref()?;
		let output_node = self.output_node.as_ref()?;
		let create_function: js_sys::Function = js_sys::Reflect::get(audio_context, &JsValue::from_str("createStereoPanner")).ok()?.dyn_into().ok()?;
		let panner_node: web_sys::AudioNode = create_function.call0(audio_context).ok()?.dyn_into().ok()?;
		let _ = gain_node.disconnect();
		let _ = gain_node.connect_with_audio_node(&panner_node);
		// 공간 소리 노드가 있으면 그 앞에 끼운다. (GainNode → StereoPannerNode → PannerNode → 내보낼 곳)
		match &self.spatial_panner_node {
			Some(spatial_panner_node) => {
				let _ = panner_node.connect_with_audio_node(spatial_panner_node);
			}
			None => {
				let _ = panner_node.connect_with_audio_node(output_node);
			}
		}
		Some(panner_node)
	}

	//==============================================================================
	/// 공간 소리 설정. (처음이면 PannerNode 를 만들어 좌우 노드(없으면 GainNode)와 내보낼 곳 사이에 끼운다, 초안)
	//==============================================================================
	pub fn set_panner_settings(&mut self, settings: PannerSettings) {
		if self.spatial_panner_node.is_none() {
			self.spatial_panner_node = self.create_spatial_panner_node();
		}
		let Some(spatial_panner_node) = &self.spatial_panner_node else {
			return;
		};
		spatial_panner_node.set_panning_model(match settings.panning_model {
			PanningModel::EqualPower => web_sys::PanningModelType::Equalpower,
			PanningModel::Hrtf => web_sys::PanningModelType::Hrtf,
		});
		spatial_panner_node.set_distance_model(match settings.distance_model {
			DistanceModel::Linear => web_sys::DistanceModelType::Linear,
			DistanceModel::Inverse => web_sys::DistanceModelType::Inverse,
			DistanceModel::Exponential => web_sys::DistanceModelType::Exponential,
		});
		spatial_panner_node.set_ref_distance(settings.reference_distance);
		spatial_panner_node.set_max_distance(settings.maximum_distance);
		spatial_panner_node.set_rolloff_factor(settings.rolloff_factor);
		spatial_panner_node.set_cone_inner_angle(settings.cone_inner_angle);
		spatial_panner_node.set_cone_outer_angle(settings.cone_outer_angle);
		spatial_panner_node.set_cone_outer_gain(settings.cone_outer_gain);
	}

	//==============================================================================
	/// PannerNode 를 만들어 끼운다. (컨텍스트가 없으면 None)
	//==============================================================================
	fn create_spatial_panner_node(&self) -> Option<web_sys::PannerNode> {
		let audio_context = self.audio_context.as_ref()?;
		let output_node = self.output_node.as_ref()?;
		let spatial_panner_node = audio_context.create_panner().ok()?;
		let previous_node: web_sys::AudioNode = match &self.panner_node {
			Some(panner_node) => {
				panner_node.clone()
			}
			None => {
				self.gain_node.as_ref()?.clone().into()
			}
		};
		let _ = previous_node.disconnect();
		let _ = previous_node.connect_with_audio_node(&spatial_panner_node);
		let _ = spatial_panner_node.connect_with_audio_node(output_node);
		Some(spatial_panner_node)
	}

	//==============================================================================
	/// PannerNode 의 자리나 방향 값 대입. (panner.positionX.value = 값, 초안)
	//==============================================================================
	pub fn set_panner_param_value(&mut self, param: PannerParam, value: f32) {
		let Some(spatial_panner_node) = &self.spatial_panner_node else {
			return;
		};
		let audio_param = match param {
			PannerParam::PositionX => spatial_panner_node.position_x(),
			PannerParam::PositionY => spatial_panner_node.position_y(),
			PannerParam::PositionZ => spatial_panner_node.position_z(),
			PannerParam::OrientationX => spatial_panner_node.orientation_x(),
			PannerParam::OrientationY => spatial_panner_node.orientation_y(),
			PannerParam::OrientationZ => spatial_panner_node.orientation_z(),
		};
		audio_param.set_value(value);
	}

	//==============================================================================
	/// 음량 설정. (gain_node.gain.value)
	//==============================================================================
	pub fn set_gain(&mut self, gain: f32) {
		if let Some(gain_node) = &self.gain_node {
			let gain_parameter = gain_node.gain();
			gain_parameter.set_value(gain);
		}
	}

	//==============================================================================
	/// 음량 자동화. (원본 gain.setValueAtTime 들)
	//==============================================================================
	pub fn apply_gain_automation(&mut self, automation: GainAutomation) {
		if let Some(gain_node) = &self.gain_node {
			apply_gain_automation_to_param(&gain_node.gain(), automation);
		}
	}

	//==============================================================================
	/// 지금 음량. (원본 gain.value 읽기)
	//==============================================================================
	pub fn get_gain_value(&self) -> f32 {
		self.gain_node.as_ref().map(|gain_node| gain_node.gain().value()).unwrap_or(0.0)
	}

	//==============================================================================
	/// 그 시각에 소스를 멈춘다. (원본 source.stop(when), 아직 시작 전이면 시작할 때 건다)
	//==============================================================================
	pub fn stop_source_at_time(&mut self, time: f64) {
		// 미디어 요소는 컨텍스트 시각에 맞춰 멈추게 걸 수 없어, 그 시각에 멈춘다. (원본 SoundSystem.fadeOutMusic 의 setTimeout)
		if self.playback_state.borrow().is_media_playing() {
			if let Some(audio_context) = &self.audio_context {
				let play_request_id = self.playback_state.borrow().play_request_id;
				schedule_media_stop(&self.playback_state, audio_context, time, play_request_id);
			}
			return;
		}
		let mut playback_state = self.playback_state.borrow_mut();
		match &playback_state.audio_source {
			Some(audio_source) => {
				let scheduled_source_node: &web_sys::AudioScheduledSourceNode = audio_source;
				let _ = scheduled_source_node.stop_with_when(time);
			}
			None => {
				playback_state.pending_stop_time = Some(time);
			}
		}
	}

	//==============================================================================
	/// 재생 중인지. (start_playback 에서 참, onended 나 stop 에서 거짓)
	//==============================================================================
	pub fn is_playing(&self) -> bool {
		self.playback_state.borrow().is_playing
	}
}

impl Drop for AudioPlayerBackend {
	//==============================================================================
	/// 버릴 때: 트는 소스는 원본 WebAudio 처럼 끝까지 울리고 끝나면 GainNode 를 뗀다. (소리가 없으면 바로 뗀다)
	//==============================================================================
	fn drop(&mut self) {
		let mut node_list: Vec<web_sys::AudioNode> = Vec::new();
		if let Some(gain_node) = &self.gain_node {
			node_list.push(gain_node.clone().into());
		}
		if let Some(panner_node) = &self.panner_node {
			node_list.push(panner_node.clone());
		}
		let mut playback_state = self.playback_state.borrow_mut();
		playback_state.is_released = true;
		// 미디어 요소는 버릴 때 놓는다. (트는 소리를 끝까지 울리려면 버리기 전에 기다린다, 반복 소리가 남지 않게)
		if let Some(mut media_playback) = playback_state.media_playback.take() {
			media_playback.stop();
			release_media_element(&media_playback.media_element);
		}
		if let Some(audio_source) = playback_state.audio_source.take() {
			release_source_until_end(&audio_source, node_list);
			playback_state.ended_callback = None;
			return;
		}
		playback_state.released_node_list = node_list;
		playback_state.disconnect_released_nodes_if_idle();
	}
}

//==============================================================================
/// 버스 하나의 소리 모으는 부분. (원본 AudioBus 의 audio_context, gain_node. 출력에 이은 GainNode 하나)
//==============================================================================
pub struct AudioBusBackend {
	audio_context: Option<AudioContext>,
	gain_node: Option<web_sys::GainNode>,
}

impl AudioBusBackend {
	//==============================================================================
	/// 생성. (컨텍스트가 있으면 GainNode 를 만들어 출력에 잇는다)
	//==============================================================================
	pub fn create(state: &mut AudioManagerState) -> AudioBusBackend {
		let audio_context = state.audio_context.clone();
		let mut gain_node = None;
		if let Some(audio_context) = &audio_context {
			if let Ok(created_gain_node) = audio_context.create_gain() {
				let destination = audio_context.destination();
				let _ = created_gain_node.connect_with_audio_node(&destination);
				gain_node = Some(created_gain_node);
			}
		}
		AudioBusBackend {
			audio_context,
			gain_node,
		}
	}

	//==============================================================================
	/// 소리를 모을 수 있는지. (원본 audioContext && gain_node)
	//==============================================================================
	pub fn is_available(&self) -> bool {
		self.audio_context.is_some() && self.gain_node.is_some()
	}

	//==============================================================================
	/// 음량 설정. (gain_node.gain.value)
	//==============================================================================
	pub fn set_gain(&mut self, gain: f32) {
		if let Some(gain_node) = &self.gain_node {
			let gain_parameter = gain_node.gain();
			gain_parameter.set_value(gain);
		}
	}

	//==============================================================================
	/// 음량 자동화. (원본 SoundSystem 이 버스 gain 에 거는 setTargetAtTime 들)
	//==============================================================================
	pub fn apply_gain_automation(&mut self, automation: GainAutomation) {
		if let Some(gain_node) = &self.gain_node {
			apply_gain_automation_to_param(&gain_node.gain(), automation);
		}
	}

	//==============================================================================
	/// 이 버스로 트는 플레이어 백엔드 생성. (플레이어의 GainNode 를 버스의 GainNode 에 잇는다, 버스가 소리 없으면 소리 없는 플레이어)
	//==============================================================================
	pub fn create_player_backend(&mut self) -> AudioPlayerBackend {
		let output_node = self.gain_node.clone().map(|gain_node| {
			let output_node: web_sys::AudioNode = gain_node.into();
			output_node
		});
		AudioPlayerBackend::create_with_output(self.audio_context.clone(), output_node)
	}

	//==============================================================================
	/// 버스의 GainNode. (원본 getGainNode, 컨텍스트가 없을 때 만든 버스는 None)
	//==============================================================================
	pub fn get_gain_node(&self) -> Option<&AudioGainNode> {
		self.gain_node.as_ref()
	}
}

impl Drop for AudioBusBackend {
	//==============================================================================
	/// 버릴 때 GainNode 를 출력에서 뗀다.
	//==============================================================================
	fn drop(&mut self) {
		if let Some(gain_node) = &self.gain_node {
			let _ = gain_node.disconnect();
		}
	}
}

//==============================================================================
/// 소스 노드를 만들어 튼다. (원본 startPlayback)
//==============================================================================
fn start_source(playback_state_cell: &Rc<RefCell<PlaybackState>>, audio_context: &AudioContext, gain_node: &web_sys::GainNode, audio_buffer: &AudioBuffer, is_loop: bool, time: f64, playback_rate: f64) {
	let audio_source = match audio_context.create_buffer_source() {
		Ok(audio_source) => {
			audio_source
		}
		Err(_) => {
			return;
		}
	};
	audio_source.set_buffer(Some(audio_buffer));
	audio_source.set_loop(is_loop);
	audio_source.playback_rate().set_value(playback_rate as f32);
	if audio_source.connect_with_audio_node(gain_node).is_err() {
		return;
	}

	// 끝나면 재생 여부를 내린다. (콜백 안에서는 자기 클로저를 버리지 않는다. 다음 stop_source 가 버린다)
	let weak_playback_state = Rc::downgrade(playback_state_cell);
	let ended_callback: Closure<dyn FnMut()> = Closure::new(move || {
		if let Some(playback_state_cell) = weak_playback_state.upgrade() {
			let mut playback_state = playback_state_cell.borrow_mut();
			playback_state.is_playing = false;
			playback_state.audio_source = None;
		}
	});
	let scheduled_source_node: &web_sys::AudioScheduledSourceNode = &audio_source;
	scheduled_source_node.set_onended(Some(ended_callback.as_ref().unchecked_ref()));

	let mut playback_state = playback_state_cell.borrow_mut();
	let pending_stop_time = playback_state.pending_stop_time.take();
	playback_state.stop_source();
	if audio_source.start_with_when_and_grain_offset(0.0, time).is_err() {
		scheduled_source_node.set_onended(None);
		return;
	}
	if let Some(stop_time) = pending_stop_time {
		let _ = scheduled_source_node.stop_with_when(stop_time);
	}
	if playback_state.is_released {
		// 버린 플레이어: 손잡이 없이 끝까지 울린다. (onended 를 바꾼 뒤에 앞 클로저를 버린다)
		let node_list = std::mem::take(&mut playback_state.released_node_list);
		release_source_until_end(&audio_source, node_list);
		drop(ended_callback);
		return;
	}
	playback_state.audio_source = Some(audio_source);
	playback_state.ended_callback = Some(ended_callback);
	playback_state.is_playing = true;
}

//==============================================================================
/// 스트리밍으로 읽은 소리. (원본 AudioAsset 의 streamUrl 과 길이, 이 애셋이 만든 blob: 주소면 버릴 때 놓는다)
//==============================================================================
#[derive(Clone)]
pub(crate) struct AudioStream {
	inner: Rc<WebAudioStream>,
}

struct WebAudioStream {
	stream_url: String,
	duration: f64,
	is_stream_url_owned: bool,
}

impl Drop for WebAudioStream {
	//==============================================================================
	/// 이 애셋이 만든 blob: 주소를 놓는다. (원본 unload)
	//==============================================================================
	fn drop(&mut self) {
		if self.is_stream_url_owned {
			let _ = web_sys::Url::revoke_object_url(&self.stream_url);
		}
	}
}

impl AudioStream {
	//==============================================================================
	/// 길이. (초, 미디어 요소의 메타데이터 길이)
	//==============================================================================
	pub(crate) fn get_duration(&self) -> f64 {
		self.inner.duration
	}

	//==============================================================================
	/// 틀 주소. (파일 주소나 blob: 주소)
	//==============================================================================
	pub(crate) fn get_stream_url(&self) -> Option<String> {
		Some(self.inner.stream_url.clone())
	}
}

//==============================================================================
/// 스트리밍 소리를 틀 미디어 요소 만들기. (페이지에 붙이지 않는다, 원본 createStreamMediaElement)
/// - 음 높이는 재생 빠르기를 따라 바뀐다. (AudioBufferSourceNode.playbackRate 와 같게, 미디어 요소의 기본은 음 높이를 지킨다)
//==============================================================================
fn create_stream_media_element() -> Option<web_sys::HtmlAudioElement> {
	let document = web_sys::window()?.document()?;
	let media_element = document.create_element("audio").ok()?.dyn_into::<web_sys::HtmlAudioElement>().ok()?;
	let _ = js_sys::Reflect::set(&media_element, &JsValue::from_str("preservesPitch"), &JsValue::FALSE);
	let _ = js_sys::Reflect::set(&media_element, &JsValue::from_str("webkitPreservesPitch"), &JsValue::FALSE);
	Some(media_element)
}

//==============================================================================
/// 미디어 요소에 스트리밍 주소 걸기. (원본 setStreamMediaElementUrl)
/// - 다른 출처의 파일은 CORS 로 받는다. (MediaElementAudioSourceNode 는 CORS 없이 받은 다른 출처의 소리를 0 으로 낸다, blob: 과 data: 는 같은 출처)
//==============================================================================
fn set_stream_media_element_url(media_element: &web_sys::HtmlMediaElement, stream_url: &str) {
	let is_local_url = stream_url.starts_with("blob:") || stream_url.starts_with("data:");
	media_element.set_cross_origin(if is_local_url { None } else { Some("anonymous") });
	media_element.set_src(stream_url);
}

//==============================================================================
/// 미디어 요소 놓기. (멈추고 src 를 비워 받던 것과 푼 것을 놓게 한다, HTML 표준의 미디어 요소 버리기, 원본 releaseMediaElement)
//==============================================================================
fn release_media_element(media_element: &web_sys::HtmlMediaElement) {
	let _ = media_element.pause();
	let _ = media_element.remove_attribute("src");
	media_element.load();
}

//==============================================================================
/// 스트리밍으로 열기. (미디어 요소로 메타데이터만 읽어 길이를 안다, 원본 openStream)
//==============================================================================
async fn open_stream(stream_url: String, is_stream_url_owned: bool) -> Result<AudioStream, String> {
	let media_element = create_stream_media_element().ok_or_else(|| String::from("HTMLAudioElement is not supported."))?;
	let media: &web_sys::HtmlMediaElement = &media_element;
	media.set_preload("metadata");
	let metadata_promise = js_sys::Promise::new(&mut |resolve, reject| {
		let options = web_sys::AddEventListenerOptions::new();
		options.set_once(true);
		let _ = media.add_event_listener_with_callback_and_add_event_listener_options("loadedmetadata", &resolve, &options);
		let _ = media.add_event_listener_with_callback_and_add_event_listener_options("error", &reject, &options);
		set_stream_media_element_url(media, &stream_url);
	});
	let metadata_result = JsFuture::from(metadata_promise).await;
	let duration = media.duration();
	release_media_element(media);
	if metadata_result.is_err() {
		let error_code = media.error().map(|media_error| media_error.code()).unwrap_or(0);
		if is_stream_url_owned {
			let _ = web_sys::Url::revoke_object_url(&stream_url);
		}
		return Err(format!("MediaError {}", error_code));
	}
	Ok(AudioStream {
		inner: Rc::new(WebAudioStream {
			stream_url,
			duration: if duration.is_finite() { duration } else { 0.0 },
			is_stream_url_owned,
		}),
	})
}

//==============================================================================
/// 플레이어의 미디어 요소. (원본 AudioPlayer 의 mediaElement, mediaSource, 처음 스트리밍으로 틀 때 만들고 플레이어가 끝까지 쓴다)
//==============================================================================
struct MediaPlayback {
	media_element: web_sys::HtmlAudioElement,
	_media_source: web_sys::MediaElementAudioSourceNode,
	media_url: Option<String>,
	is_media_playing: bool,
	ended_callback: Option<Closure<dyn FnMut()>>,
	/// 컨텍스트가 멈추고 도는 것을 따르는 콜백. (스트리밍으로 트는 동안만 건다)
	state_change_callback: Option<(AudioContext, Closure<dyn FnMut()>)>,
}

impl MediaPlayback {
	//==============================================================================
	/// 미디어 요소 끊기. (멈춰 두고 다음에 다시 쓴다, 원본 stopSource 의 미디어 쪽)
	//==============================================================================
	fn stop(&mut self) {
		if self.is_media_playing {
			self.is_media_playing = false;
			let media: &web_sys::HtmlMediaElement = &self.media_element;
			media.set_onended(None);
			let _ = media.pause();
		}
		self.ended_callback = None;
		self.unwatch_context_state();
	}

	//==============================================================================
	/// 컨텍스트 상태 그만 듣기.
	//==============================================================================
	fn unwatch_context_state(&mut self) {
		if let Some((audio_context, state_change_callback)) = self.state_change_callback.take() {
			let _ = audio_context.remove_event_listener_with_callback("statechange", state_change_callback.as_ref().unchecked_ref());
		}
	}
}

//==============================================================================
/// 미디어 요소 틀기. (브라우저가 거부하면 재생을 끝낸 것으로 둔다, 그 사이 다른 요청이 왔으면 건드리지 않는다, 원본 playMediaElement)
//==============================================================================
fn play_media_element(playback_state_cell: &Rc<RefCell<PlaybackState>>, play_request_id: u64) {
	let play_promise = {
		let playback_state = playback_state_cell.borrow();
		match playback_state.media_playback.as_ref() {
			Some(media_playback) => {
				let media: &web_sys::HtmlMediaElement = &media_playback.media_element;
				media.play().ok()
			}
			None => {
				None
			}
		}
	};
	let play_promise = match play_promise {
		Some(play_promise) => {
			play_promise
		}
		None => {
			return;
		}
	};
	let weak_playback_state = Rc::downgrade(playback_state_cell);
	spawn_local(async move {
		let error = match JsFuture::from(play_promise).await {
			Ok(_) => {
				return;
			}
			Err(error) => {
				error
			}
		};
		let playback_state_cell = match weak_playback_state.upgrade() {
			Some(playback_state_cell) => {
				playback_state_cell
			}
			None => {
				return;
			}
		};
		let mut playback_state = playback_state_cell.borrow_mut();
		let is_media_playing = playback_state.media_playback.as_ref().map(|media_playback| media_playback.is_media_playing).unwrap_or(false);
		if playback_state.play_request_id != play_request_id || !is_media_playing {
			return;
		}
		let error_name = js_sys::Reflect::get(&error, &JsValue::from_str("name")).ok().and_then(|name| name.as_string()).unwrap_or_default();
		if error_name == "AbortError" {
			return;
		}
		web_sys::console::warn_2(&JsValue::from_str("[audio] 스트리밍 소리를 틀지 못했습니다."), &error);
		playback_state.is_playing = false;
		if let Some(media_playback) = playback_state.media_playback.as_mut() {
			media_playback.stop();
		}
	});
}

//==============================================================================
/// 미디어 요소를 GainNode 에 잇고 그 자리부터 튼다. (원본 startStreamPlayback)
//==============================================================================
fn start_media_source(playback_state_cell: &Rc<RefCell<PlaybackState>>, audio_context: &AudioContext, gain_node: &web_sys::GainNode, stream_url: &str, is_loop: bool, time: f64, playback_rate: f64) {
	let play_request_id = {
		let mut playback_state = playback_state_cell.borrow_mut();
		// 시작 전(컨텍스트를 깨우는 동안)에 받은 stop(when) 은 시작한 뒤에 건다. 앞의 소리가 남아 있으면 멈춘다. (한 플레이어는 소리 하나)
		let pending_stop_time = playback_state.pending_stop_time.take();
		playback_state.stop_source();
		// 컨텍스트를 깨우는 동안 플레이어를 버렸으면 틀지 않는다. (미디어 요소는 버릴 때 놓았다, 반복 소리가 남지 않게)
		if playback_state.is_released {
			return;
		}
		if playback_state.media_playback.is_none() {
			let media_element = match create_stream_media_element() {
				Some(media_element) => {
					media_element
				}
				None => {
					return;
				}
			};
			let media: &web_sys::HtmlMediaElement = &media_element;
			media.set_preload("auto");
			// 미디어 요소를 이을 수 없는 컨텍스트는 스트리밍 소리를 내지 않는다.
			let media_source = match audio_context.create_media_element_source(media) {
				Ok(media_source) => {
					media_source
				}
				Err(_) => {
					return;
				}
			};
			let _ = media_source.connect_with_audio_node(gain_node);
			playback_state.media_playback = Some(MediaPlayback {
				media_element,
				_media_source: media_source,
				media_url: None,
				is_media_playing: false,
				ended_callback: None,
				state_change_callback: None,
			});
		}
		let play_request_id = playback_state.play_request_id;
		let weak_playback_state = Rc::downgrade(playback_state_cell);
		let ended_callback: Closure<dyn FnMut()> = Closure::new(move || {
			if let Some(playback_state_cell) = weak_playback_state.upgrade() {
				let mut playback_state = playback_state_cell.borrow_mut();
				playback_state.is_playing = false;
				if let Some(media_playback) = playback_state.media_playback.as_mut() {
					media_playback.is_media_playing = false;
					media_playback.unwatch_context_state();
				}
			}
		});
		// 컨텍스트가 돌면 멈춰 둔 미디어 요소를 이어 틀고, 멈추면 미디어 요소도 멈춘다. (원본 followContextState)
		let weak_playback_state = Rc::downgrade(playback_state_cell);
		let followed_audio_context = audio_context.clone();
		let state_change_callback: Closure<dyn FnMut()> = Closure::new(move || {
			let playback_state_cell = match weak_playback_state.upgrade() {
				Some(playback_state_cell) => {
					playback_state_cell
				}
				None => {
					return;
				}
			};
			let (is_paused, request_id) = {
				let playback_state = playback_state_cell.borrow();
				match playback_state.media_playback.as_ref() {
					Some(media_playback) if media_playback.is_media_playing => {
						let media: &web_sys::HtmlMediaElement = &media_playback.media_element;
						(media.paused(), playback_state.play_request_id)
					}
					_ => {
						return;
					}
				}
			};
			if is_context_state_running(&followed_audio_context) {
				if is_paused {
					play_media_element(&playback_state_cell, request_id);
				}
			}
			else if !is_paused {
				if let Some(media_playback) = playback_state_cell.borrow().media_playback.as_ref() {
					let media: &web_sys::HtmlMediaElement = &media_playback.media_element;
					let _ = media.pause();
				}
			}
		});
		let _ = audio_context.add_event_listener_with_callback("statechange", state_change_callback.as_ref().unchecked_ref());
		let media_playback = match playback_state.media_playback.as_mut() {
			Some(media_playback) => {
				media_playback
			}
			None => {
				return;
			}
		};
		let media: &web_sys::HtmlMediaElement = &media_playback.media_element;
		if media_playback.media_url.as_deref() != Some(stream_url) {
			set_stream_media_element_url(media, stream_url);
			media_playback.media_url = Some(String::from(stream_url));
		}
		media.set_loop(is_loop);
		media.set_playback_rate(playback_rate);
		media.set_current_time(time);
		media.set_onended(Some(ended_callback.as_ref().unchecked_ref()));
		media_playback.ended_callback = Some(ended_callback);
		media_playback.state_change_callback = Some((audio_context.clone(), state_change_callback));
		media_playback.is_media_playing = true;
		playback_state.is_playing = true;
		if let Some(stop_time) = pending_stop_time {
			schedule_media_stop(playback_state_cell, audio_context, stop_time, play_request_id);
		}
		play_request_id
	};
	play_media_element(playback_state_cell, play_request_id);
}

//==============================================================================
/// 그 컨텍스트 시각에 미디어 요소 멈추기. (미디어 요소는 컨텍스트 시각에 맞춰 멈추게 걸 수 없어 setTimeout 으로, 원본 SoundSystem.fadeOutMusic)
//==============================================================================
fn schedule_media_stop(playback_state_cell: &Rc<RefCell<PlaybackState>>, audio_context: &AudioContext, stop_time: f64, play_request_id: u64) {
	let delay_seconds = (stop_time - audio_context.current_time()).max(0.0);
	let weak_playback_state = Rc::downgrade(playback_state_cell);
	set_timeout_seconds(delay_seconds, move || {
		if let Some(playback_state_cell) = weak_playback_state.upgrade() {
			let mut playback_state = playback_state_cell.borrow_mut();
			if playback_state.play_request_id == play_request_id {
				playback_state.stop_source();
				playback_state.is_playing = false;
			}
		}
	});
}

//==============================================================================
/// AudioParam 에 자동화 걸기. (원본 setValueAtTime 들, 거부는 넘긴다)
//==============================================================================
fn apply_gain_automation_to_param(gain_parameter: &web_sys::AudioParam, automation: GainAutomation) {
	let _ = match automation {
		GainAutomation::SetValueAtTime { value, time } => {
			gain_parameter.set_value_at_time(value, time)
		}
		GainAutomation::LinearRampToValueAtTime { value, time } => {
			gain_parameter.linear_ramp_to_value_at_time(value, time)
		}
		GainAutomation::ExponentialRampToValueAtTime { value, time } => {
			gain_parameter.exponential_ramp_to_value_at_time(value, time)
		}
		GainAutomation::SetTargetAtTime { target, time, time_constant } => {
			gain_parameter.set_target_at_time(target, time, time_constant)
		}
		GainAutomation::CancelScheduledValues { time } => {
			gain_parameter.cancel_scheduled_values(time)
		}
	};
}

//==============================================================================
/// 경로를 주소 글로. (애셋 폴더 기준 상대 주소, 역슬래시는 슬래시로)
//==============================================================================
fn path_to_url(asset_path: &Path) -> String {
	asset_path.to_string_lossy().replace('\\', "/")
}

//==============================================================================
/// 자바스크립트 오류를 글로.
//==============================================================================
fn describe_js_error(error: JsValue) -> String {
	format!("{:?}", error)
}

//==============================================================================
/// 파일 읽기. (fetch 와 디코딩을 걸어 두고 바로 돌아온다. 끝나면 애셋이 채워진다)
//==============================================================================
pub fn load_audio_file(audio_asset: &Rc<AudioAsset>, asset_path: &Path, load_type: AudioLoadType) -> Result<(), String> {
	let asset_url = path_to_url(asset_path);
	let audio_asset = audio_asset.clone();
	// 스트리밍이면 받지 않고 미디어 요소가 그 주소에서 조금씩 받는다. (원본 load)
	if load_type == AudioLoadType::Streaming {
		spawn_local(async move {
			match open_stream(asset_url.clone(), false).await {
				Ok(audio_stream) => {
					audio_asset.set_audio_stream(audio_stream);
				}
				Err(error) => {
					let load_error = format!("Error loading sound: {} ({})", asset_url, error);
					web_sys::console::error_1(&JsValue::from_str(&load_error));
					audio_asset.set_load_error(load_error);
				}
			}
		});
		return Ok(());
	}
	let window = web_sys::window().ok_or_else(|| String::from("window 없음"))?;
	let fetch_promise = window.fetch_with_str(&asset_url);
	spawn_local(async move {
		match fetch_audio_buffer_or_stream(fetch_promise, &asset_url, load_type == AudioLoadType::Automatic).await {
			Ok(FetchedAudio::Buffer(audio_buffer)) => {
				audio_asset.set_audio_buffer(audio_buffer);
			}
			Ok(FetchedAudio::Stream(audio_stream)) => {
				audio_asset.set_audio_stream(audio_stream);
			}
			Err(error) => {
				let load_error = format!("Error loading sound: {} ({})", asset_url, error);
				web_sys::console::error_1(&JsValue::from_str(&load_error));
				audio_asset.set_load_error(load_error);
			}
		}
	});
	Ok(())
}

//==============================================================================
/// 메모리에서 읽기. (디코딩을 걸어 두고 바로 돌아온다)
//==============================================================================
pub fn load_audio_bytes(audio_asset: &Rc<AudioAsset>, bytes: Vec<u8>, load_type: AudioLoadType) -> Result<(), String> {
	let byte_array = js_sys::Uint8Array::from(bytes.as_slice());
	let array_buffer = byte_array.buffer();
	let audio_asset = audio_asset.clone();
	// 스트리밍이거나 자동인데 문턱보다 크면 blob: 주소로 흘려 튼다. (원본 openBytes)
	let is_streamed = load_type == AudioLoadType::Streaming || (load_type == AudioLoadType::Automatic && bytes.len() as u64 > AUTOMATIC_STREAMING_BYTE_THRESHOLD);
	if is_streamed {
		let blob_part_list = js_sys::Array::of1(&array_buffer);
		let blob_url = web_sys::Blob::new_with_buffer_source_sequence(&blob_part_list).and_then(|blob| web_sys::Url::create_object_url_with_blob(&blob)).map_err(describe_js_error)?;
		spawn_local(async move {
			match open_stream(blob_url, true).await {
				Ok(audio_stream) => {
					audio_asset.set_audio_stream(audio_stream);
				}
				Err(error) => {
					let load_error = format!("Error loading sound from memory ({})", error);
					web_sys::console::error_1(&JsValue::from_str(&load_error));
					audio_asset.set_load_error(load_error);
				}
			}
		});
		return Ok(());
	}
	spawn_local(async move {
		match decode_array_buffer(&array_buffer).await {
			Ok(audio_buffer) => {
				audio_asset.set_audio_buffer(audio_buffer);
			}
			Err(error) => {
				let load_error = format!("Error loading sound from memory ({})", error);
				web_sys::console::error_1(&JsValue::from_str(&load_error));
				audio_asset.set_load_error(load_error);
			}
		}
	});
	Ok(())
}

//==============================================================================
/// 받은 소리. (통째로 푼 버퍼나 스트리밍)
//==============================================================================
enum FetchedAudio {
	Buffer(AudioBuffer),
	Stream(AudioStream),
}

//==============================================================================
/// fetch 응답을 받아 디코딩한다. (자동이면 머리의 Content-Length 로 먼저 가려, 문턱보다 크면 몸을 받지 않고 그 주소를 흘려 튼다, 원본 load)
//==============================================================================
async fn fetch_audio_buffer_or_stream(fetch_promise: js_sys::Promise, asset_url: &str, is_automatic: bool) -> Result<FetchedAudio, String> {
	let response_value = JsFuture::from(fetch_promise).await.map_err(describe_js_error)?;
	let response = response_value.dyn_into::<web_sys::Response>().map_err(describe_js_error)?;
	if !crate::platform::web::is_fetch_response_success(&response, asset_url) {
		return Err(format!("HTTP {}", response.status()));
	}
	if is_automatic {
		let content_length = response.headers().get("Content-Length").ok().flatten().and_then(|value| value.trim().parse::<u64>().ok()).unwrap_or(0);
		if content_length > AUTOMATIC_STREAMING_BYTE_THRESHOLD {
			if let Some(body) = response.body() {
				let _ = body.cancel();
			}
			return open_stream(String::from(asset_url), false).await.map(FetchedAudio::Stream);
		}
	}
	let array_buffer_promise = response.array_buffer().map_err(describe_js_error)?;
	let array_buffer_value = JsFuture::from(array_buffer_promise).await.map_err(describe_js_error)?;
	let array_buffer = array_buffer_value.dyn_into::<js_sys::ArrayBuffer>().map_err(describe_js_error)?;
	decode_array_buffer(&array_buffer).await.map(FetchedAudio::Buffer)
}

//==============================================================================
/// 디코딩. (OfflineAudioContext 로. 스피커를 잡지 않고, user gesture 전에 만들어도 경고가 없으며,
///  여러 애셋을 한꺼번에 받아도 실시간 AudioContext 의 개수 제한에 걸리지 않는다. 없으면 잠시 쓰는 AudioContext 로 하고 닫는다)
//==============================================================================
async fn decode_array_buffer(array_buffer: &js_sys::ArrayBuffer) -> Result<AudioBuffer, String> {
	if let Ok(offline_audio_context) = web_sys::OfflineAudioContext::new_with_number_of_channels_and_length_and_sample_rate(1, 1, DECODE_SAMPLE_RATE) {
		let decode_promise = offline_audio_context.decode_audio_data(array_buffer).map_err(describe_js_error)?;
		let audio_buffer_value = JsFuture::from(decode_promise).await.map_err(describe_js_error)?;
		return audio_buffer_value.dyn_into::<AudioBuffer>().map_err(describe_js_error);
	}
	let temporary_audio_context = web_sys::AudioContext::new().map_err(|_| String::from("AudioContext is not supported."))?;
	let decode_result = match temporary_audio_context.decode_audio_data(array_buffer) {
		Ok(decode_promise) => {
			JsFuture::from(decode_promise).await.map_err(describe_js_error)
		}
		Err(error) => {
			Err(describe_js_error(error))
		}
	};
	if let Ok(close_promise) = temporary_audio_context.close() {
		let _ = JsFuture::from(close_promise).await;
	}
	let audio_buffer_value = decode_result?;
	audio_buffer_value.dyn_into::<AudioBuffer>().map_err(describe_js_error)
}

//==============================================================================
/// 버퍼의 재생 시간. (초)
//==============================================================================
pub fn get_audio_buffer_duration(audio_buffer: &AudioBuffer) -> f64 {
	audio_buffer.duration()
}

//==============================================================================
/// 파형을 오실레이터 타입으로.
//==============================================================================
fn to_oscillator_type(beep_waveform: BeepWaveform) -> web_sys::OscillatorType {
	match beep_waveform {
		BeepWaveform::Sine => {
			web_sys::OscillatorType::Sine
		}
		BeepWaveform::Square => {
			web_sys::OscillatorType::Square
		}
		BeepWaveform::Sawtooth => {
			web_sys::OscillatorType::Sawtooth
		}
		BeepWaveform::Triangle => {
			web_sys::OscillatorType::Triangle
		}
	}
}

//==============================================================================
/// 비프 톤 하나 재생. (원본 playTone 의 OscillatorNode + GainNode 스케줄링)
//==============================================================================
pub fn play_beep_tone(state: &mut AudioManagerState, beep_envelope: &BeepEnvelope) {
	let audio_context = match &state.audio_context {
		Some(audio_context) => {
			audio_context
		}
		None => {
			return;
		}
	};
	let beep_schedule = beep_envelope.get_schedule(audio_context.current_time());
	let start_time = beep_schedule.start_time;

	let oscillator_node = match audio_context.create_oscillator() {
		Ok(oscillator_node) => {
			oscillator_node
		}
		Err(_) => {
			return;
		}
	};
	let oscillator_type = to_oscillator_type(beep_envelope.waveform);
	oscillator_node.set_type(oscillator_type);
	let frequency_parameter = oscillator_node.frequency();
	let _ = frequency_parameter.set_value_at_time(beep_envelope.frequency as f32, start_time);

	let gain_node = match audio_context.create_gain() {
		Ok(gain_node) => {
			gain_node
		}
		Err(_) => {
			return;
		}
	};
	let gain_parameter = gain_node.gain();
	let _ = gain_parameter.set_value_at_time(BEEP_FLOOR_VOLUME as f32, start_time);
	let _ = gain_parameter.linear_ramp_to_value_at_time(beep_envelope.peak_volume as f32, beep_schedule.attack_end_time);
	let _ = gain_parameter.set_value_at_time(beep_envelope.peak_volume as f32, beep_schedule.release_start_time);
	let _ = gain_parameter.exponential_ramp_to_value_at_time(BEEP_FLOOR_VOLUME as f32, beep_schedule.end_time);

	let destination = audio_context.destination();
	let _ = oscillator_node.connect_with_audio_node(&gain_node);
	let _ = gain_node.connect_with_audio_node(&destination);
	let _ = oscillator_node.start_with_when(start_time);
	let _ = oscillator_node.stop_with_when(beep_schedule.stop_time);

	// 끝나면 노드를 뗀다. (한 번 불리고 스스로 풀리는 콜백)
	let oscillator_node_for_ended = oscillator_node.clone();
	let ended_callback = Closure::once_into_js(move || {
		let _ = oscillator_node_for_ended.disconnect();
		let _ = gain_node.disconnect();
	});
	oscillator_node.set_onended(Some(ended_callback.unchecked_ref()));
}
