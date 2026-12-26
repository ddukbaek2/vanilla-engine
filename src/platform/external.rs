//==============================================================================
//! 바깥 플랫폼. (엔진 밖에서 끼우는 셋째 갈래의 이음매)
//! - 데스크탑과 웹이 아닌 기기는 이 저장소에 구현을 두지 않는다. 따로 둔 크레이트가 ExternalPlatform 을 구현하고, 게임의 시작 파일이 install_external_platform 으로 끼운다.
//! - 켜는 법: 그 기기로 짓는 빌드의 rustflags 에 `--cfg vanilla_external_platform` 을 준다. 그러면 데스크탑 갈래와 그 의존(창, GL 컨텍스트, 클립보드, 게임패드, 소리 장치, 시스템 글꼴과 언어)이 빠지고 이 갈래가 들어간다.
//!   cfg 를 주지 않은 빌드에는 트레이트와 타입만 있고 install_external_platform 은 없다. 데스크탑과 웹은 전과 같다.
//! - 루프는 엔진이 돈다. 플랫폼은 "사건을 달라" 와 "화면을 넘겨라" 에 답만 한다. 프레임 차례, 최대 FPS, 렌더 배율, 캔버스 비 제한은 데스크탑과 같은 코드다. (platform/nativeframe.rs)
//! - 프레임 하나: 최대 FPS 차례 기다리기, poll_events, 사건을 게임에 알리기, 엔진 프레임, present_screen.
//! - 플랫폼의 함수는 모두 플랫폼을 끼운 스레드(주 스레드)에서 불린다. 그 안에서 엔진을 부르지 않는다. (엔진이 플랫폼을 빌린 동안이다)
//! - 시스템 글꼴은 없다. 게임이 글꼴을 넣고(EngineConfiguration 의 기본 글꼴, FontAsset), 올리지 않은 이름의 글은 기본 글꼴로 그린다. 기본 글꼴이 없으면 가장 먼저 올린 글꼴이다.
//! - 계정, 도전 과제, 클라우드 세이브는 여기 없다. PlatformService 가 맡는다. (platform/service/mod.rs)
//! - 애셋은 경로로 읽는 것(그림, 글꼴, 소리와 스트리밍, 있는지 보기)이 모두 get_asset_source 를 지난다. LocalStorage 만 get_storage_directory 의 폴더에 표준 라이브러리로 쓴다.
//!
//! # 예제
//! 화면 없이 사건만 내는 플랫폼의 뼈대
//! ```rust
//! use vanilla::{ExternalPlatform, PlatformEvent, PlatformGraphicSource, PlatformScreenRequest, PlatformScreenState};
//!
//! struct EmptyPlatform;
//!
//! impl ExternalPlatform for EmptyPlatform {
//! 	fn get_name(&self) -> &str {
//! 		"empty"
//! 	}
//!
//! 	fn create_screen(&mut self, _screen_request: &PlatformScreenRequest) -> Result<PlatformGraphicSource, String> {
//! 		Err(String::from("no screen"))
//! 	}
//!
//! 	fn read_screen_state(&self) -> PlatformScreenState {
//! 		PlatformScreenState { width: 1920, height: 1080, ..PlatformScreenState::default() }
//! 	}
//!
//! 	fn poll_events(&mut self, event_list: &mut Vec<PlatformEvent>) {
//! 		event_list.push(PlatformEvent::ExitRequested);
//! 	}
//!
//! 	fn present_screen(&mut self) -> Result<(), String> {
//! 		Ok(())
//! 	}
//! }
//!
//! let mut platform = EmptyPlatform;
//! let mut event_list = Vec::new();
//! platform.poll_events(&mut event_list);
//! assert_eq!(event_list, [PlatformEvent::ExitRequested]);
//! assert_eq!(platform.read_screen_state().scale_factor, 1.0);
//! ```
//==============================================================================
use crate::core::gamepadmanager::Gamepad;
use crate::core::graphicsdevice::GraphicsDevice;
use crate::core::inputmanager::MouseButton;
use crate::platform::audio::mixer::MixerRenderer;
use crate::platform::LocalTime;
use std::ffi::{c_void, CStr};
use std::io::{Read, Seek};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

// 바깥 갈래의 몸. (루프와 플랫폼 층의 함수 묶음, 데스크탑 갈래 대신 들어간다)
#[cfg(vanilla_external_platform)]
pub(crate) mod runner;
#[cfg(vanilla_external_platform)]
pub(crate) mod systemfont;
#[cfg(vanilla_external_platform)]
pub(crate) mod assetfile;
#[cfg(vanilla_external_platform)]
pub(crate) mod audiooutput;
#[cfg(vanilla_external_platform)]
pub(crate) mod gamepadreader;
#[cfg(vanilla_external_platform)]
pub use runner::install_external_platform;

//==============================================================================
/// 엔진 밖에서 끼우는 플랫폼.
/// - 모든 함수는 플랫폼을 끼운 스레드(주 스레드)에서 불린다.
/// - 이 함수들 안에서 엔진을 부르지 않는다. (엔진이 플랫폼을 빌린 동안이라, 플랫폼에 묻는 엔진 함수가 기본값으로 답한다)
/// - 앞의 다섯은 꼭 구현하고, 나머지는 구현하지 않으면 적힌 기본값으로 돈다.
///
/// # 예제
/// 소리와 게임패드 없이 도는 가장 작은 구현
/// ```rust
/// use std::ffi::{c_void, CStr};
/// use vanilla::{ExternalPlatform, PlatformEvent, PlatformGraphicSource, PlatformScreenRequest, PlatformScreenState};
///
/// struct SmallPlatform {
/// 	is_exit_requested: bool,
/// }
///
/// fn find_function(_name: &CStr) -> *const c_void {
/// 	std::ptr::null()
/// }
///
/// impl ExternalPlatform for SmallPlatform {
/// 	fn get_name(&self) -> &str {
/// 		"small"
/// 	}
///
/// 	fn create_screen(&mut self, _screen_request: &PlatformScreenRequest) -> Result<PlatformGraphicSource, String> {
/// 		// Make an OpenGL 3.3 core context current on this thread, then hand over its function loader.
/// 		Ok(PlatformGraphicSource::OpenGl(Box::new(find_function)))
/// 	}
///
/// 	fn read_screen_state(&self) -> PlatformScreenState {
/// 		PlatformScreenState { width: 1280, height: 720, ..PlatformScreenState::default() }
/// 	}
///
/// 	fn poll_events(&mut self, event_list: &mut Vec<PlatformEvent>) {
/// 		if self.is_exit_requested {
/// 			event_list.push(PlatformEvent::ExitRequested);
/// 		}
/// 	}
///
/// 	fn present_screen(&mut self) -> Result<(), String> {
/// 		Ok(())
/// 	}
/// }
///
/// let mut platform = SmallPlatform { is_exit_requested: false };
/// assert_eq!(platform.get_name(), "small");
/// assert!(!platform.open_url("https://vanillapunch.com"));
/// ```
//==============================================================================
pub trait ExternalPlatform {
	//==============================================================================
	/// 이름. (기록과 진단에 쓴다)
	///
	/// # 돌려줌
	/// 플랫폼 이름.
	//==============================================================================
	fn get_name(&self) -> &str;

	//==============================================================================
	/// 화면 만들기. (Engine::new 가 부른다. 실패하면 Engine::run 이 한 번 더 부르고, 그때도 실패하면 run 이 그 까닭으로 끝난다)
	/// - PlatformGraphicSource::Device 로 준 장치를 잃으면(DeviceError::DeviceLost) 엔진이 그 장치를 버리고 이 함수를 다시 부른다. 같은 화면에 새 장치를 지어 준다. 아직 지을 수 없으면 Err 를 주고, 엔진이 1 초마다 다시 부른다.
	///   게임은 웹에서처럼 GraphicContextEvent::Lost 와 Restored 를 듣는다. 2 분 남짓 되지 않으면 run 이 그 까닭으로 끝난다.
	/// - OpenGL 이면 돌아왔을 때 그리기 컨텍스트가 이 스레드에 걸려 있어야 한다. OpenGL 이 없는 기기는 PlatformGraphicSource::Device 로 제 장치를 준다.
	/// - 엔진은 0 번 프레임버퍼가 화면이라고 보고 그린다. (깊이 24 비트, 스텐실 8 비트) 그렇지 않은 기기는 함수 주소를 줄 때
	///   glBindFramebuffer, glGetIntegerv, glGetFramebufferAttachmentParameteriv 를 감싸 0 번을 자기 프레임버퍼로 돌린다. (tests/externalplatform.rs 가 그렇게 한다)
	///
	/// # 인자
	/// - `screen_request`: 엔진 설정이 바라는 화면. (기기가 정한 크기가 있으면 따르지 않아도 된다, 실제 크기는 read_screen_state 가 준다)
	///
	/// # 돌려줌
	/// 엔진이 그리는 데 쓸 것. 만들지 못했으면 Err(까닭 글).
	//==============================================================================
	fn create_screen(&mut self, screen_request: &PlatformScreenRequest) -> Result<PlatformGraphicSource, String>;

	//==============================================================================
	/// 화면의 지금 상태. (create_screen 뒤에 부르고, 크기와 배율은 ScreenChanged 를 받으면 다시 읽는다)
	///
	/// # 돌려줌
	/// 화면의 크기, 배율, 세이프 에어리어.
	//==============================================================================
	fn read_screen_state(&self) -> PlatformScreenState;

	//==============================================================================
	/// 사건 받기. (프레임마다 한 번, 엔진 프레임 앞에. 기다리지 않는다)
	///
	/// # 인자
	/// - `event_list`: 지난 부름 뒤의 사건을 온 차례대로 넣을 목록. (늘 빈 채로 온다)
	//==============================================================================
	fn poll_events(&mut self, event_list: &mut Vec<PlatformEvent>);

	//==============================================================================
	/// 다 그린 화면 넘기기. (수직 동기는 여기서 기다린다)
	/// - PlatformGraphicSource::Device 를 준 플랫폼은 장치가 GraphicsDevice::end_frame 에서 이미 넘겼다. 그래도 프레임마다 불리니, 할 일이 없으면 Ok 를 돌려준다.
	///
	/// # 돌려줌
	/// 넘겼으면 Ok. 실패하면 Err(까닭 글)이고, 엔진은 기록만 남기고 다음 프레임을 그린다.
	//==============================================================================
	fn present_screen(&mut self) -> Result<(), String>;

	//==============================================================================
	/// 멈춤 끝내기. (SuspendRequested 를 받은 엔진이 게임에 Hidden 을 알리고 믹서를 멈춘 뒤 부른다)
	/// - 멈춰도 된다고 운영체제에 알리고, 다시 돌게 된 뒤에 돌아온다. 그동안 엔진은 그리기 함수를 부르지 않고, 소리 손잡이는 조용한 소리를 채운다.
	/// - 돌아오면 엔진이 화면 상태를 다시 읽는다. (멈춘 사이 바뀐 크기는 ScreenChanged 를 내지 않아도 된다)
	/// - 구현하지 않으면 바로 돌아온다.
	//==============================================================================
	fn complete_suspend(&mut self) {
	}

	//==============================================================================
	/// 끝. (루프가 끝나고 플랫폼 서비스와 소리를 끝낸 뒤 한 번. 구현하지 않으면 아무것도 하지 않는다)
	//==============================================================================
	fn shutdown(&mut self) {
	}

	//==============================================================================
	/// 게임패드 읽기. (프레임마다 한 번, GamepadManager 의 갱신이 부른다. 패드 목록을 읽는 함수도 그 자리에서 부른다)
	/// - 지금 붙은 패드의 지금 상태만 준다. 연결과 해제는 엔진이 지난 목록과 견줘 안다.
	/// - 패드의 index 는 엔진이 목록의 자리로 맞춘다. 패드가 붙어 있는 동안 자리를 바꾸지 않는다.
	///
	/// # 돌려줌
	/// 번호가 패드 자리인 목록. (비어 있는 자리는 None, 단추와 축은 W3C Standard Gamepad 차례) 구현하지 않으면 빈 목록.
	//==============================================================================
	fn read_gamepad_list(&mut self) -> Vec<Option<Gamepad>> {
		Vec::new()
	}

	//==============================================================================
	/// 붙은 게임패드를 모두 떨기. (GamepadManager::vibrate. 구현하지 않으면 떨지 않는다)
	///
	/// # 인자
	/// - `strong_magnitude`: 센 모터의 세기. (0 에서 1)
	/// - `weak_magnitude`: 약한 모터의 세기. (0 에서 1)
	/// - `duration_milliseconds`: 떠는 시간. (밀리초, 0 이면 앞 진동을 멈춘다)
	//==============================================================================
	fn vibrate_gamepads(&mut self, strong_magnitude: f64, weak_magnitude: f64, duration_milliseconds: u32) {
		let _ = (strong_magnitude, weak_magnitude, duration_milliseconds);
	}

	//==============================================================================
	/// 소리 시작. (엔진이 소리를 처음 쓸 때 한 번. 가려졌다 다시 보일 때도 소리를 깨우느라 부른다)
	/// - 장치의 표본율을 PlatformAudioRenderer::set_sample_rate 로 알리고, 소리 스레드를 띄워 거기서 render_interleaved 를 부른다.
	///   표본율은 이 함수가 돌아오기 전에 알린다. (알리지 않으면 48000 으로 본다)
	/// - 소리 스레드의 우선순위는 플랫폼이 정한다.
	///
	/// # 인자
	/// - `audio_renderer`: 엔진 믹서를 부르는 손잡이.
	///
	/// # 돌려줌
	/// 소리를 내기 시작했으면 Ok. 구현하지 않으면 Err 이고 게임은 소리 없이 돈다.
	//==============================================================================
	fn start_audio(&mut self, audio_renderer: PlatformAudioRenderer) -> Result<(), String> {
		let _ = audio_renderer;
		Err(String::from("이 플랫폼은 소리를 내지 않는다"))
	}

	//==============================================================================
	/// 소리 끝. (start_audio 가 된 뒤에만, 루프가 끝나고 shutdown 앞에 한 번. 돌아온 뒤로는 render_interleaved 를 부르지 않는다. 구현하지 않으면 아무것도 하지 않는다)
	//==============================================================================
	fn stop_audio(&mut self) {
	}

	//==============================================================================
	/// 애셋 파일을 읽는 곳. (플랫폼을 끼울 때 한 번 묻고, 그 뒤로 애셋을 경로로 읽는 것이 모두 여기를 지난다)
	///
	/// # 돌려줌
	/// 애셋 소스. 구현하지 않으면 표준 라이브러리의 파일이다. (StandardAssetSource)
	//==============================================================================
	fn get_asset_source(&self) -> Arc<dyn PlatformAssetSource> {
		Arc::new(StandardAssetSource)
	}

	//==============================================================================
	/// LocalStorage 의 파일을 둘 폴더. (LocalStorage 를 처음 읽을 때와 쓸 때마다 묻는다)
	/// - 이 폴더에 바로 localstorage.json 을 둔다. 없으면 만든다. 게임이 LocalStorage::set_storage_directory 로 정했으면 그 폴더가 먼저다.
	///
	/// # 돌려줌
	/// 폴더. None 이면 메모리에만 두어 끝나면 사라진다. (LocalStorage::is_memory_fallback 이 true) 구현하지 않으면 None.
	//==============================================================================
	fn get_storage_directory(&self) -> Option<PathBuf> {
		None
	}

	//==============================================================================
	/// 사용자가 선호하는 언어. (Localization 의 언어 찾기와 Format 의 시스템 언어가 읽는다. 읽을 때마다 부른다)
	///
	/// # 돌려줌
	/// 앞선 것부터의 언어 목록. ("ko-KR" 꼴) 구현하지 않으면 빈 목록이고 게임의 기본 언어다.
	//==============================================================================
	fn read_language_tag_list(&self) -> Vec<String> {
		Vec::new()
	}

	//==============================================================================
	/// 현지 시각 읽기. (Engine::read_local_time)
	///
	/// # 인자
	/// - `epoch_seconds`: 1970-01-01 0 시(협정 세계시)부터의 초.
	///
	/// # 돌려줌
	/// 그때를 이 기기의 시간대로 본 달력 시각. None 이면 협정 세계시로 본다. 구현하지 않으면 None.
	//==============================================================================
	fn read_local_time(&self, epoch_seconds: i64) -> Option<LocalTime> {
		let _ = epoch_seconds;
		None
	}

	//==============================================================================
	/// 바깥 주소 열기. (Engine::open_url. http, https, mailto, tel 만 온다)
	///
	/// # 인자
	/// - `url`: 열 주소.
	///
	/// # 돌려줌
	/// 열기를 넘겼으면 true. 구현하지 않으면 false.
	//==============================================================================
	fn open_url(&mut self, url: &str) -> bool {
		let _ = url;
		false
	}
}

//==============================================================================
/// 엔진 설정이 바라는 화면. (ExternalPlatform::create_screen 이 받는다)
///
/// # 예제
/// 받은 바람에서 화면 크기 정하기
/// ```rust
/// use vanilla::PlatformScreenRequest;
///
/// let screen_request = PlatformScreenRequest {
/// 	title: String::from("Game"),
/// 	preferred_width: 1920,
/// 	preferred_height: 1080,
/// 	sample_count: 4,
/// 	use_vertical_sync: true,
/// };
/// assert_eq!(screen_request.preferred_width * 9, screen_request.preferred_height * 16);
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq)]
pub struct PlatformScreenRequest {
	/// 게임 제목. (EngineConfiguration::title)
	pub title: String,
	/// 바라는 너비. (EngineConfiguration::window_size, 정하지 않았으면 기준 해상도)
	pub preferred_width: u32,
	/// 바라는 높이.
	pub preferred_height: u32,
	/// 화면의 멀티샘플 표본 수. (품질 항목 screen_msaa_sample_count 의 처음 값, 0 이면 멀티샘플 없음)
	pub sample_count: u8,
	/// 수직 동기를 쓸지. (EngineConfiguration::use_vertical_sync, 켜면 present_screen 이 기다린다)
	pub use_vertical_sync: bool,
}

//==============================================================================
/// 엔진이 그리는 데 쓸 것. (ExternalPlatform::create_screen 이 돌려준다. 그래픽 백엔드가 늘면 값이 는다)
///
/// # 예제
/// OpenGL 함수 주소를 주는 함수 넘기기
/// ```rust
/// use std::ffi::{c_void, CStr};
/// use vanilla::PlatformGraphicSource;
///
/// fn find_function(_name: &CStr) -> *const c_void {
/// 	std::ptr::null()
/// }
///
/// let graphic_source = PlatformGraphicSource::OpenGl(Box::new(find_function));
/// assert!(matches!(graphic_source, PlatformGraphicSource::OpenGl(_)));
/// ```
///
/// OpenGL 이 없는 기기에서 제 그래픽 장치 넘기기
/// ```rust
/// use vanilla::graphicsdevice::{GraphicsDevice, NullDevice};
/// use vanilla::PlatformGraphicSource;
///
/// let device: Box<dyn GraphicsDevice> = Box::new(NullDevice::new(4));
/// let graphic_source = PlatformGraphicSource::Device(device);
/// assert!(matches!(graphic_source, PlatformGraphicSource::Device(device) if device.get_name() == "null"));
/// ```
//==============================================================================
#[non_exhaustive]
pub enum PlatformGraphicSource {
	/// OpenGL 3.3 코어. 함수 이름을 주면 주소를 돌려준다. (없는 함수는 널, 엔진이 그래픽을 지을 때 한 번만 묻는다)
	OpenGl(Box<dyn FnMut(&CStr) -> *const c_void>),
	/// 플랫폼이 지은 그래픽 장치. (OpenGL 이 없는 기기, 화면 판을 이미 붙여 둔 것)
	/// - 화면의 크기는 read_screen_state 가 준 것을 begin_frame 이 프레임마다 받는다. 크기가 바뀌었으면 장치가 화면 판을 다시 짓는다.
	/// - 화면은 장치가 end_frame 에서 넘긴다. 그 뒤에 present_screen 도 그대로 불리므로, 넘길 것이 없으면 Ok 만 돌려준다.
	/// - 장치를 잃으면(DeviceError::DeviceLost) 엔진이 이 장치를 버리고 create_screen 을 다시 부른다. 장치를 버리면 화면 판이 떨어져, 새 장치가 같은 화면에 붙을 수 있어야 한다.
	Device(Box<dyn GraphicsDevice>),
}

//==============================================================================
/// 화면의 지금 상태. (ExternalPlatform::read_screen_state 가 돌려준다)
///
/// # 예제
/// 텔레비전의 1080p 화면
/// ```rust
/// use vanilla::PlatformScreenState;
///
/// let screen_state = PlatformScreenState { width: 1920, height: 1080, ..PlatformScreenState::default() };
/// assert_eq!(screen_state.scale_factor, 1.0);
/// assert_eq!(screen_state.safe_area_insets, [0.0, 0.0, 0.0, 0.0]);
/// assert!(!screen_state.is_touch_first);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlatformScreenState {
	/// 그리는 화면의 너비. (물리 픽셀)
	pub width: u32,
	/// 그리는 화면의 높이. (물리 픽셀)
	pub height: u32,
	/// 논리 좌표 1 이 차지하는 물리 픽셀. (텔레비전은 1, 0 이하나 유한하지 않은 값은 1 로 본다)
	pub scale_factor: f64,
	/// 세이프 에어리어 인셋. (위, 오른쪽, 아래, 왼쪽, 논리 좌표)
	pub safe_area_insets: [f64; 4],
	/// 주된 손이 손가락인지. (Engine::is_coarse_pointer)
	pub is_touch_first: bool,
}

impl Default for PlatformScreenState {
	//==============================================================================
	/// 크기 0, 배율 1, 인셋 0, 손가락이 아님.
	//==============================================================================
	fn default() -> PlatformScreenState {
		PlatformScreenState {
			width: 0,
			height: 0,
			scale_factor: 1.0,
			safe_area_insets: [0.0, 0.0, 0.0, 0.0],
			is_touch_first: false,
		}
	}
}

//==============================================================================
/// 플랫폼이 엔진에 알리는 사건. (ExternalPlatform::poll_events 가 넣는다. 좌표는 화면의 물리 픽셀이고 왼쪽 위가 원점이다)
///
/// # 예제
/// 프레임 하나에 온 사건
/// ```rust
/// use vanilla::{PlatformEvent, PlatformTouchPhase};
///
/// let event_list = vec![
/// 	PlatformEvent::FocusChanged { is_focused: true },
/// 	PlatformEvent::KeyChanged { code: "Enter", is_pressed: true },
/// 	PlatformEvent::TouchChanged { identifier: 1, phase: PlatformTouchPhase::Started, x: 640.0, y: 360.0 },
/// ];
/// assert_eq!(event_list.len(), 3);
/// ```
//==============================================================================
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PlatformEvent {
	/// 화면의 크기, 배율, 세이프 에어리어가 바뀌었다. (엔진이 read_screen_state 를 다시 읽고 씬의 resize 를 부른다)
	ScreenChanged,
	/// 화면이 가려졌거나 다시 보인다. (PageEvent::Hidden, Visible 과 씬의 on_page_visibility_restored. 바뀔 때만 알린다)
	VisibilityChanged {
		/// 보이면 true.
		is_visible: bool,
	},
	/// 입력 포커스를 받았거나 잃었다. (PageEvent::Focused, Blurred. 잃으면 누르던 입력을 뗀 것으로 넘긴다)
	FocusChanged {
		/// 받았으면 true.
		is_focused: bool,
	},
	/// 운영체제가 멈추려 한다. (엔진이 Hidden 을 알리고 소리를 멈추고 complete_suspend 를 부른다. 게임은 Hidden 안에서 저장을 끝낸다, 그 뒤로 프레임이 돌지 않는다. 돌아오면 Visible 과 씬의 두 복원 함수를 알린다)
	SuspendRequested,
	/// 끝내기를 바란다. (Engine::exit_application 과 같다)
	ExitRequested,
	/// 키.
	KeyChanged {
		/// 키 이름. (W3C KeyboardEvent.code)
		code: &'static str,
		/// 눌렀으면 true.
		is_pressed: bool,
	},
	/// 마우스 커서가 옮겨졌다. (위치만 바꾼다, 이동량은 MouseDelta 로 따로 낸다)
	MouseMoved {
		/// 가로 자리.
		x: f64,
		/// 세로 자리.
		y: f64,
	},
	/// 마우스 상대 이동량. (물리 픽셀, 오른쪽과 아래가 양수. 엔진이 배율로 나눠 InputManager 의 이동량에 쌓는다)
	MouseDelta {
		/// 가로 이동량.
		x: f64,
		/// 세로 이동량.
		y: f64,
	},
	/// 마우스 단추. (원본처럼 터치로도 넘어간다)
	MouseButtonChanged {
		/// 단추.
		button: MouseButton,
		/// 눌렀으면 true.
		is_pressed: bool,
	},
	/// 휠. (InputManager::add_wheel_delta 에 그대로 넣는 값, 브라우저 WheelEvent 와 같은 방향)
	MouseWheel {
		/// 가로 이동량.
		x: f64,
		/// 세로 이동량.
		y: f64,
	},
	/// 손가락.
	TouchChanged {
		/// 손가락 번호. (닿아 있는 동안 같다)
		identifier: i64,
		/// 갈래.
		phase: PlatformTouchPhase,
		/// 가로 자리.
		x: f64,
		/// 세로 자리.
		y: f64,
	},
}

//==============================================================================
/// 손가락 사건의 갈래. (PlatformEvent::TouchChanged)
///
/// # 예제
/// 손가락이 떨어졌는지
/// ```rust
/// use vanilla::PlatformTouchPhase;
///
/// let phase = PlatformTouchPhase::Cancelled;
/// assert!(matches!(phase, PlatformTouchPhase::Ended | PlatformTouchPhase::Cancelled));
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlatformTouchPhase {
	/// 닿았다.
	Started,
	/// 움직였다.
	Moved,
	/// 떨어졌다.
	Ended,
	/// 운영체제가 끊었다.
	Cancelled,
}

//==============================================================================
/// 엔진 믹서를 부르는 손잡이. (ExternalPlatform::start_audio 가 받는다. 소리 스레드로 넘기고 복제할 수 있다)
///
/// # 예제
/// 소리 스레드의 콜백 하나
/// ```rust
/// use vanilla::PlatformAudioRenderer;
///
/// fn fill_stereo_buffer(audio_renderer: &PlatformAudioRenderer, output: &mut [f32]) {
/// 	audio_renderer.render_interleaved(output, 2);
/// }
/// ```
//==============================================================================
#[derive(Clone)]
pub struct PlatformAudioRenderer {
	renderer: Arc<Mutex<MixerRenderer>>,
}

impl PlatformAudioRenderer {
	//==============================================================================
	/// 장치의 표본율 알리기. (소리를 내기 전에 한 번, 장치가 바뀌어 표본율이 달라지면 다시)
	///
	/// # 인자
	/// - `sample_rate`: 표본율. (헤르츠, 0 이하나 유한하지 않은 값은 무시한다)
	//==============================================================================
	pub fn set_sample_rate(&self, sample_rate: f64) {
		if !sample_rate.is_finite() || sample_rate <= 0.0 {
			return;
		}
		if let Ok(mut renderer) = self.renderer.lock() {
			renderer.set_sample_rate(sample_rate);
		}
	}

	//==============================================================================
	/// 소리 채우기. (소리 스레드에서 부른다. 기다리지 않는다, 엔진이 잠깐 쥐고 있으면 조용한 소리를 채운다)
	///
	/// # 인자
	/// - `output`: 채널을 섞어 놓은 실수 표본을 채울 곳.
	/// - `channel_count`: 채널 수.
	//==============================================================================
	pub fn render_interleaved(&self, output: &mut [f32], channel_count: usize) {
		match self.renderer.try_lock() {
			Ok(mut renderer) => {
				renderer.render_interleaved(output, channel_count);
			}
			Err(_) => {
				output.fill(0.0);
			}
		}
	}
}

//==============================================================================
/// 애셋 파일을 읽는 곳. (ExternalPlatform::get_asset_source 가 돌려준다. 소리 스트리밍 스레드도 부르므로 Send 와 Sync 다)
/// - 구현하지 않은 함수는 표준 라이브러리의 파일로 돈다. 파일이 아닌 곳에 든 애셋이면 셋을 모두 구현한다.
///
/// # 예제
/// 메모리에 든 애셋
/// ```rust
/// use std::collections::HashMap;
/// use std::path::{Path, PathBuf};
/// use vanilla::PlatformAssetSource;
///
/// struct MemoryAssetSource {
/// 	file_table: HashMap<PathBuf, Vec<u8>>,
/// }
///
/// impl PlatformAssetSource for MemoryAssetSource {
/// 	fn has_file(&self, path: &Path) -> bool {
/// 		self.file_table.contains_key(path)
/// 	}
///
/// 	fn read_file(&self, path: &Path) -> std::io::Result<Vec<u8>> {
/// 		self.file_table.get(path).cloned().ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))
/// 	}
/// }
///
/// let asset_source = MemoryAssetSource { file_table: HashMap::from([(PathBuf::from("logo.png"), vec![1, 2, 3])]) };
/// assert!(asset_source.has_file(Path::new("logo.png")));
/// assert_eq!(asset_source.read_file(Path::new("logo.png")).unwrap(), [1, 2, 3]);
/// assert!(asset_source.read_file(Path::new("missing.png")).is_err());
/// ```
//==============================================================================
pub trait PlatformAssetSource: Send + Sync {
	//==============================================================================
	/// 파일이 있는지.
	///
	/// # 인자
	/// - `path`: 애셋 경로. (엔진이 애셋 폴더를 앞에 붙인 것)
	///
	/// # 돌려줌
	/// 있으면 true.
	//==============================================================================
	fn has_file(&self, path: &Path) -> bool {
		path.exists()
	}

	//==============================================================================
	/// 파일 통째로 읽기.
	///
	/// # 인자
	/// - `path`: 애셋 경로.
	///
	/// # 돌려줌
	/// 바이트. 못 읽으면 Err(입출력 오류).
	//==============================================================================
	fn read_file(&self, path: &Path) -> std::io::Result<Vec<u8>> {
		std::fs::read(path)
	}

	//==============================================================================
	/// 조금씩 읽을 파일 열기. (소리 스트리밍)
	///
	/// # 인자
	/// - `path`: 애셋 경로.
	///
	/// # 돌려줌
	/// 연 파일. 못 열면 Err(입출력 오류).
	//==============================================================================
	fn open_file(&self, path: &Path) -> std::io::Result<Box<dyn PlatformAssetFile>> {
		std::fs::File::open(path).map(|file| Box::new(file) as Box<dyn PlatformAssetFile>)
	}
}

//==============================================================================
/// 열어 둔 애셋 파일. (PlatformAssetSource::open_file 이 돌려준다)
///
/// # 예제
/// 메모리에 든 파일
/// ```rust
/// use std::io::{Cursor, Read, Seek, SeekFrom};
/// use vanilla::PlatformAssetFile;
///
/// struct MemoryAssetFile(Cursor<Vec<u8>>);
///
/// impl Read for MemoryAssetFile {
/// 	fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
/// 		self.0.read(buffer)
/// 	}
/// }
///
/// impl Seek for MemoryAssetFile {
/// 	fn seek(&mut self, position: SeekFrom) -> std::io::Result<u64> {
/// 		self.0.seek(position)
/// 	}
/// }
///
/// impl PlatformAssetFile for MemoryAssetFile {
/// 	fn get_byte_length(&self) -> Option<u64> {
/// 		Some(self.0.get_ref().len() as u64)
/// 	}
/// }
///
/// let file = MemoryAssetFile(Cursor::new(vec![1, 2, 3]));
/// assert_eq!(file.get_byte_length(), Some(3));
/// ```
//==============================================================================
pub trait PlatformAssetFile: Read + Seek + Send + Sync {
	//==============================================================================
	/// 파일 길이.
	///
	/// # 돌려줌
	/// 바이트 수. 모르면 None.
	//==============================================================================
	fn get_byte_length(&self) -> Option<u64>;
}

impl PlatformAssetFile for std::fs::File {
	//==============================================================================
	/// 파일 길이. (운영체제가 적어 둔 크기)
	//==============================================================================
	fn get_byte_length(&self) -> Option<u64> {
		self.metadata().ok().map(|metadata| metadata.len())
	}
}

//==============================================================================
/// 표준 라이브러리의 파일로 읽는 애셋 소스. (ExternalPlatform::get_asset_source 의 기본값)
///
/// # 예제
/// 없는 파일은 없다고 한다
/// ```rust
/// use std::path::Path;
/// use vanilla::{PlatformAssetSource, StandardAssetSource};
///
/// assert!(!StandardAssetSource.has_file(Path::new("missing/file.png")));
/// assert!(StandardAssetSource.open_file(Path::new("missing/file.png")).is_err());
/// ```
//==============================================================================
pub struct StandardAssetSource;

impl PlatformAssetSource for StandardAssetSource {
}

#[cfg(test)]
mod tests {
	use super::*;

	/// 꼭 구현할 것만 구현한 플랫폼.
	struct MinimalPlatform;

	impl ExternalPlatform for MinimalPlatform {
		//==============================================================================
		/// 이름.
		//==============================================================================
		fn get_name(&self) -> &str {
			"minimal"
		}

		//==============================================================================
		/// 화면을 만들지 않는다.
		//==============================================================================
		fn create_screen(&mut self, _screen_request: &PlatformScreenRequest) -> Result<PlatformGraphicSource, String> {
			Err(String::from("no screen"))
		}

		//==============================================================================
		/// 처음 상태.
		//==============================================================================
		fn read_screen_state(&self) -> PlatformScreenState {
			PlatformScreenState::default()
		}

		//==============================================================================
		/// 사건 없음.
		//==============================================================================
		fn poll_events(&mut self, _event_list: &mut Vec<PlatformEvent>) {
		}

		//==============================================================================
		/// 넘길 것 없음.
		//==============================================================================
		fn present_screen(&mut self) -> Result<(), String> {
			Ok(())
		}
	}

	//==============================================================================
	/// 구현하지 않은 함수는 문서에 적힌 기본값이다.
	//==============================================================================
	#[test]
	fn unimplemented_functions_return_documented_defaults() {
		let mut platform = MinimalPlatform;
		platform.complete_suspend();
		platform.shutdown();
		platform.vibrate_gamepads(1.0, 1.0, 100);
		platform.stop_audio();
		assert!(platform.read_gamepad_list().is_empty());
		assert_eq!(platform.get_storage_directory(), None);
		assert!(platform.read_language_tag_list().is_empty());
		assert_eq!(platform.read_local_time(0), None);
		assert!(!platform.open_url("https://vanillapunch.com"));
	}

	//==============================================================================
	/// 기본 애셋 소스는 디스크의 파일을 읽고, 연 파일의 길이가 읽은 바이트 수와 같다.
	//==============================================================================
	#[test]
	fn standard_asset_source_reads_disk_files() {
		let asset_source = MinimalPlatform.get_asset_source();
		let manifest_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
		assert!(asset_source.has_file(&manifest_path));
		let bytes = asset_source.read_file(&manifest_path).unwrap();
		let mut file = asset_source.open_file(&manifest_path).unwrap();
		assert_eq!(file.get_byte_length(), Some(bytes.len() as u64));
		let mut streamed_bytes = Vec::new();
		file.read_to_end(&mut streamed_bytes).unwrap();
		assert_eq!(streamed_bytes, bytes);
		assert!(asset_source.read_file(Path::new("missing/file.png")).is_err());
	}
}
