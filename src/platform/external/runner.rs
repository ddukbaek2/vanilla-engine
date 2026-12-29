//==============================================================================
//! 바깥 갈래의 몸. (cfg vanilla_external_platform 일 때 데스크탑 갈래 대신 들어간다)
//! - 데스크탑, 웹과 같은 이름의 함수를 낸다. 몸은 끼워 둔 ExternalPlatform 하나에 묻는 것이 전부이고, 창에만 있는 일(커서, 제목, 창 크기, 클립보드)은 아무것도 하지 않는다.
//! - 그래픽은 OpenGL 의 함수 주소나 플랫폼이 지은 그래픽 장치로 짓는다. (PlatformGraphicSource) 장치를 주면 프레임을 열 때 화면의 크기를 넘기고(begin_frame), 닫을 때(end_frame) 장치가 화면을 넘긴다. present_screen 은 그 뒤에 부른다.
//! - 끼운 장치를 잃으면 create_screen 을 다시 불러 새 장치를 받는다. 그동안 게임이 받는 알림과 다시 해 보는 사이는 데스크탑과 같다. (NativeFrame::recover_device)
//! - 루프: 최대 FPS 차례 기다리기 → 사건 받기 → 게임에 알리기 → 엔진 프레임 → 화면 넘기기. 크기 맞추기와 입력 넣기, 화면 늘이기는 데스크탑과 같은 코드다. (platform/nativeframe.rs)
//! - 끝: 끼운 그래픽 장치가 뒤에서 하던 일을 멈추고(GraphicsDevice::prepare_exit) 플랫폼 서비스를 끝내고(Engine::remove_platform_service) 내고 있던 소리를 끝내고(stop_audio) 플랫폼의 shutdown 을 부른다. 화면을 만들지 못해 끝날 때도 같다.
//!
//! # 예제
//! 끼운 플랫폼에 화면을 묻기 (어느 갈래에서나 같은 이름이다)
//! ```rust
//! use vanilla::platform;
//!
//! let safe_area_insets = platform::read_safe_area_insets();
//! let is_touch_first = platform::is_coarse_pointer();
//! println!("{:?} {}", safe_area_insets, is_touch_first);
//! ```
//==============================================================================
use crate::base::vector2::Vector2;
use crate::core::asset::AssetLoadHandle;
use crate::core::engine::{Engine, EngineRunner, MonitorMode, PageEvent, WindowMode};
use crate::core::graphic::Graphic;
use crate::core::graphicsdevice::GraphicsDevice;
use crate::core::inputmanager::InputDevice;
use crate::core::pointercursor::CursorValue;
use crate::platform::external::{assetfile, audiooutput, ExternalPlatform, PlatformEvent, PlatformGraphicSource, PlatformScreenRequest, PlatformScreenState, PlatformTouchPhase};
use crate::platform::nativeframe::{self, NativeFrame};
use crate::platform::LocalTime;
use std::cell::RefCell;

//==============================================================================
/// 엔진이 들고 있는 창 손잡이 자리. (이 갈래에는 창이 없어 빈 구조체이고, 엔진은 늘 None 을 든다)
///
/// # 예제
/// 창이 없으니 크기도 없다
/// ```rust
/// use vanilla::platform::PlatformWindow;
///
/// assert_eq!(std::mem::size_of::<PlatformWindow>(), 0);
/// ```
//==============================================================================
pub struct PlatformWindow;

thread_local! {
	/// 끼워 둔 플랫폼. (끼운 스레드에서만 보인다)
	static EXTERNAL_PLATFORM: RefCell<Option<Box<dyn ExternalPlatform>>> = const { RefCell::new(None) };
}

//==============================================================================
/// 플랫폼 끼우기. (Engine::new 보다 먼저, 같은 스레드에서 한 번 부른다)
/// - 끼우지 않고 Engine::run 을 부르면 Err 로 끝난다. 앞에 끼운 것이 있으면 그것을 버린다.
/// - cfg vanilla_external_platform 을 준 빌드에만 있다.
///
/// # 인자
/// - `external_platform`: 끼울 플랫폼.
///
/// # 예제
/// 그 기기의 시작 파일 (cfg 를 준 빌드에만 있는 함수라 다른 빌드에서는 컴파일되지 않는다)
/// ```rust,ignore
/// fn main() {
/// 	vanilla::install_external_platform(Box::new(my_platform::MyPlatform::new()));
/// 	my_game::run(Some(Box::new(my_platform::MyPlatformService::new())));
/// }
/// ```
//==============================================================================
pub fn install_external_platform(external_platform: Box<dyn ExternalPlatform>) {
	assetfile::set_asset_source(external_platform.get_asset_source());
	EXTERNAL_PLATFORM.with(|platform_slot| {
		*platform_slot.borrow_mut() = Some(external_platform);
	});
}

//==============================================================================
/// 끼워 둔 플랫폼에 묻기. (끼운 것이 없거나 플랫폼의 함수 안에서 다시 물으면 None)
//==============================================================================
pub(super) fn with_external_platform<R>(platform_function: impl FnOnce(&mut dyn ExternalPlatform) -> R) -> Option<R> {
	EXTERNAL_PLATFORM.with(|platform_slot| {
		let mut external_platform = platform_slot.try_borrow_mut().ok()?;
		external_platform.as_mut().map(|external_platform| platform_function(external_platform.as_mut()))
	})
}

//==============================================================================
/// 화면의 지금 상태 읽기. (배율이 0 이하거나 유한하지 않으면 1 로 고친다, 끼운 것이 없으면 None)
//==============================================================================
fn read_screen_state() -> Option<PlatformScreenState> {
	let mut screen_state = with_external_platform(|external_platform| external_platform.read_screen_state())?;
	if !screen_state.scale_factor.is_finite() || screen_state.scale_factor <= 0.0 {
		screen_state.scale_factor = 1.0;
	}
	Some(screen_state)
}

//==============================================================================
/// 엔진을 만들 때 그래픽 짓기. (Engine::new 가 부른다. 못 지으면 까닭을 남기고 None 이고, run 이 한 번 더 짓는다)
//==============================================================================
pub(crate) fn prepare_graphic(engine: &Engine) -> Option<Graphic> {
	match create_graphic(engine) {
		Ok(graphic) => {
			Some(graphic)
		}
		Err(error) => {
			eprintln!("Engine: {}", error);
			None
		}
	}
}

//==============================================================================
/// 플랫폼에 화면을 청해 그래픽 짓기.
///
/// # 돌려줌
/// 지은 그래픽. 끼운 플랫폼이 없거나, 플랫폼이 화면을 만들지 못했거나, OpenGL 3.3 코어가 아니거나, 준 장치로 엔진의 기본 자원을 짓지 못하면 Err(까닭 글).
//==============================================================================
fn create_graphic(engine: &Engine) -> Result<Graphic, String> {
	let engine_configuration = engine.get_engine_configuration();
	match create_screen(engine)? {
		PlatformGraphicSource::OpenGl(find_function) => {
			let gl = unsafe {
				glow::Context::from_loader_function_cstr(find_function)
			};
			nativeframe::create_graphic(gl, None, engine_configuration.preserve_drawing_buffer, engine_configuration.color_space)
		}
		PlatformGraphicSource::Device(device) => {
			let screen_state = read_screen_state().unwrap_or_default();
			nativeframe::create_device_graphic(device, [screen_state.width, screen_state.height], engine_configuration.preserve_drawing_buffer, engine_configuration.color_space)
		}
	}
}

//==============================================================================
/// 플랫폼에 화면 청하기. (그래픽을 지을 때와, 잃은 그래픽 장치를 되살릴 때)
//==============================================================================
fn create_screen(engine: &Engine) -> Result<PlatformGraphicSource, String> {
	let engine_configuration = engine.get_engine_configuration();
	let window_size = engine_configuration.window_size;
	let preferred_size = if window_size.x > 0.0 && window_size.y > 0.0 {
		window_size
	}
	else {
		engine_configuration.reference_resolution_size
	};
	let screen_request = PlatformScreenRequest {
		title: engine_configuration.title.clone(),
		preferred_width: preferred_size.x.round() as u32,
		preferred_height: preferred_size.y.round() as u32,
		sample_count: nativeframe::read_screen_sample_count(engine),
		use_vertical_sync: engine_configuration.use_vertical_sync,
	};
	with_external_platform(|external_platform| {
		external_platform.create_screen(&screen_request).map_err(|error| format!("플랫폼 {} 이 화면을 만들지 못했다: {}", external_platform.get_name(), error))
	}).ok_or_else(|| String::from("끼운 플랫폼이 없다. Engine::new 보다 먼저 같은 스레드에서 install_external_platform 을 부른다"))?
}

//==============================================================================
/// 잃은 그래픽 장치 자리에 끼울 새 장치를 플랫폼에 청하기.
//==============================================================================
fn recreate_device(engine: &Engine) -> Result<Box<dyn GraphicsDevice>, String> {
	match create_screen(engine)? {
		PlatformGraphicSource::Device(device) => {
			Ok(device)
		}
		PlatformGraphicSource::OpenGl(_) => {
			Err(String::from("그래픽 장치를 준 플랫폼이 잃은 뒤에는 OpenGL 을 주었다. 같은 꼴의 새 장치를 준다"))
		}
	}
}

//==============================================================================
/// 시작. (끝내기를 청할 때까지 돌아오지 않는다)
///
/// # 인자
/// - `engine_runner`: 엔진 실행자. (Engine::run 이 엔진과 첫 씬으로 만들어 넘긴다)
///
/// # 돌려줌
/// 끝내기로 루프가 끝나면 Ok. 끼운 플랫폼이 없거나 화면을 만들지 못했으면 Err(까닭 글).
//==============================================================================
pub fn run(engine_runner: EngineRunner) -> Result<(), String> {
	let engine = engine_runner.engine;
	let result = run_frames(engine_runner);
	engine.remove_platform_service();
	audiooutput::stop_audio();
	with_external_platform(|external_platform| external_platform.shutdown());
	result
}

//==============================================================================
/// 화면을 만들고 끝내기를 청할 때까지 프레임 돌기.
//==============================================================================
fn run_frames(mut engine_runner: EngineRunner) -> Result<(), String> {
	let engine = engine_runner.engine;
	if engine_runner.get_graphic().is_none() {
		let graphic = create_graphic(engine)?;
		engine_runner.attach_graphic(graphic);
	}
	let mut external_application = ExternalApplication {
		engine_runner,
		native_frame: NativeFrame::new(),
		screen_state: PlatformScreenState::default(),
		is_page_hidden: false,
		fatal_error: None,
	};
	external_application.resize();
	external_application.engine_runner.apply_pending_scenes();
	let mut event_list: Vec<PlatformEvent> = Vec::new();
	while !engine.is_exit_requested() {
		external_application.wait_frame_turn();
		with_external_platform(|external_platform| external_platform.poll_events(&mut event_list));
		for platform_event in event_list.drain(..) {
			external_application.handle_event(platform_event);
		}
		if engine.is_exit_requested() {
			break;
		}
		external_application.update_frame();
	}
	external_application.native_frame.prepare_device_exit(&external_application.engine_runner);
	external_application.fatal_error.map_or(Ok(()), Err)
}

//==============================================================================
/// 바깥 갈래의 실행자. (데스크탑의 DesktopApplication 자리)
//==============================================================================
struct ExternalApplication {
	engine_runner: EngineRunner,
	native_frame: NativeFrame,
	/// 마지막 resize 가 읽은 화면 상태.
	screen_state: PlatformScreenState,
	/// 엔진에 알린 페이지 가려짐.
	is_page_hidden: bool,
	/// 루프를 끝낼 까닭. (잃은 그래픽 장치를 끝내 되살리지 못했을 때)
	fatal_error: Option<String>,
}

impl ExternalApplication {
	//==============================================================================
	/// 최대 FPS 의 차례 기다리기. (제한이 없으면 바로 돌아온다, 수직 동기는 present_screen 이 기다린다)
	//==============================================================================
	fn wait_frame_turn(&mut self) {
		let maximum_frame_per_second = self.engine_runner.engine.get_engine_configuration().maximum_frame_per_second;
		if maximum_frame_per_second <= 0.0 {
			return;
		}
		while !self.native_frame.take_frame_turn(maximum_frame_per_second) {
			std::thread::sleep(self.native_frame.get_next_frame_instant().saturating_duration_since(web_time::Instant::now()));
		}
	}

	//==============================================================================
	/// 해상도 변경됨. (화면 상태를 다시 읽어 크기를 맞추고 씬에 알린다)
	//==============================================================================
	fn resize(&mut self) {
		if let Some(screen_state) = read_screen_state() {
			self.screen_state = screen_state;
		}
		self.native_frame.resize(&mut self.engine_runner, self.screen_state.width, self.screen_state.height, self.screen_state.scale_factor, 0.0);
	}

	//==============================================================================
	/// 한 프레임 돌고 화면 넘기기.
	//==============================================================================
	fn update_frame(&mut self) {
		if self.native_frame.take_resize_request(self.engine_runner.engine) {
			self.resize();
		}
		let engine = self.engine_runner.engine;
		if let Err(error) = self.native_frame.recover_device(&self.engine_runner, || recreate_device(engine)) {
			eprintln!("Engine: {}", error);
			self.fatal_error = Some(error);
			engine.exit_application();
		}
		self.native_frame.begin_device_frame(&self.engine_runner, self.screen_state.width, self.screen_state.height);
		self.native_frame.update_engine(&mut self.engine_runner);
		self.native_frame.present_render_scaled(&self.engine_runner, self.screen_state.width, self.screen_state.height);
		self.native_frame.end_device_frame(&self.engine_runner);
		if let Some(Err(error)) = with_external_platform(|external_platform| external_platform.present_screen()) {
			eprintln!("Engine: 화면 넘기기 실패: {}", error);
		}
	}

	//==============================================================================
	/// 페이지 가려짐 알리기. (바뀔 때만. 가려지면 Hidden, 보이면 Visible 과 on_page_visibility_restored)
	//==============================================================================
	fn update_page_visibility(&mut self, is_page_hidden: bool) {
		if is_page_hidden == self.is_page_hidden {
			return;
		}
		self.is_page_hidden = is_page_hidden;
		if is_page_hidden {
			self.engine_runner.engine.dispatch_page_event(PageEvent::Hidden);
		}
		else {
			self.engine_runner.engine.dispatch_page_event(PageEvent::Visible);
			self.engine_runner.notify_page_visibility_restored();
		}
	}

	//==============================================================================
	/// 멈췄다 이어 하기. (Hidden 을 알리고 소리를 멈춘 뒤 플랫폼의 complete_suspend 를 부른다. 돌아오면 Visible 과 두 복원 함수를 알리고 화면 상태를 다시 읽는다. 멈춘 동안 그리지 않는다)
	/// - 소리는 두 복원 함수의 엔진 복구가 되살린다. (EngineRunner 의 recover_engine_state)
	//==============================================================================
	fn suspend(&mut self) {
		self.update_page_visibility(true);
		crate::platform::audio::suspend_audio_context(&self.engine_runner.engine.get_audio_manager().get_shared_state());
		with_external_platform(|external_platform| external_platform.complete_suspend());
		self.update_page_visibility(false);
		self.engine_runner.notify_page_process_restored();
		self.resize();
	}

	//==============================================================================
	/// 플랫폼이 알린 사건 하나를 게임에 알리기.
	//==============================================================================
	fn handle_event(&mut self, platform_event: PlatformEvent) {
		let engine = self.engine_runner.engine;
		match platform_event {
			PlatformEvent::ScreenChanged => {
				self.resize();
			}
			PlatformEvent::VisibilityChanged { is_visible } => {
				self.update_page_visibility(!is_visible);
			}
			PlatformEvent::FocusChanged { is_focused } => {
				if is_focused {
					engine.dispatch_page_event(PageEvent::Focused);
				}
				else {
					self.native_frame.release_pressed_input(engine);
					engine.dispatch_page_event(PageEvent::Blurred);
				}
			}
			PlatformEvent::SuspendRequested => {
				self.suspend();
			}
			PlatformEvent::ExitRequested => {
				engine.exit_application();
			}
			PlatformEvent::KeyChanged { code, is_pressed } => {
				self.native_frame.handle_key(engine, code, is_pressed);
			}
			PlatformEvent::MouseMoved { x, y } => {
				self.native_frame.update_input_position(engine, x, y);
				let mut input_manager = engine.get_input_manager_mut();
				input_manager.set_touch_input(false);
				input_manager.set_last_input_device(InputDevice::Mouse);
			}
			PlatformEvent::MouseDelta { x, y } => {
				let scale_factor = self.screen_state.scale_factor;
				let mut input_manager = engine.get_input_manager_mut();
				input_manager.add_mouse_delta(x / scale_factor, y / scale_factor);
				input_manager.set_last_input_device(InputDevice::Mouse);
			}
			PlatformEvent::MouseButtonChanged { button, is_pressed } => {
				if is_pressed {
					engine.dispatch_page_event(PageEvent::PointerDown);
				}
				self.native_frame.handle_mouse_button(engine, button, is_pressed);
			}
			PlatformEvent::MouseWheel { x, y } => {
				self.native_frame.handle_mouse_wheel(engine, x, y);
			}
			PlatformEvent::TouchChanged { identifier, phase, x, y } => {
				if phase == PlatformTouchPhase::Started {
					engine.dispatch_page_event(PageEvent::PointerDown);
				}
				self.native_frame.handle_touch(engine, identifier, phase, x, y);
			}
		}
	}
}

//==============================================================================
/// 커서 보이기 설정. (커서가 없어 아무것도 하지 않는다)
///
/// # 인자
/// - `_platform_window`: 창 손잡이 자리. (이 갈래에서는 늘 None)
/// - `_is_visible`: 보이려면 true.
//==============================================================================
pub fn set_cursor_visible(_platform_window: Option<&PlatformWindow>, _is_visible: bool) {
}

//==============================================================================
/// 커서 모양 설정. (커서가 없어 아무것도 하지 않는다)
///
/// # 인자
/// - `_platform_window`: 창 손잡이 자리. (이 갈래에서는 늘 None)
/// - `_cursor_value`: 커서 값.
//==============================================================================
pub fn set_cursor(_platform_window: Option<&PlatformWindow>, _cursor_value: &CursorValue) {
}

//==============================================================================
/// 포인터 잠금 설정. (잠글 커서가 없어 늘 false, 상대 이동량은 PlatformEvent::MouseDelta 로 온다)
///
/// # 인자
/// - `_platform_window`: 창 손잡이 자리. (이 갈래에서는 늘 None)
/// - `_is_locked`: true 면 잠그고, false 면 푼다.
///
/// # 돌려줌
/// 늘 false. (잠기지 않는다)
//==============================================================================
pub fn set_pointer_locked(_platform_window: Option<&PlatformWindow>, _is_locked: bool) -> bool {
	false
}

//==============================================================================
/// 주된 손이 손가락인지. (화면 상태의 is_touch_first)
///
/// # 돌려줌
/// 주된 손이 손가락이면 true. 끼운 플랫폼이 없으면 false.
//==============================================================================
pub fn is_coarse_pointer() -> bool {
	read_screen_state().map(|screen_state| screen_state.is_touch_first).unwrap_or(false)
}

//==============================================================================
/// 문서의 초점이 글자 입력칸에 있는지. (문서가 없어 늘 false)
///
/// # 돌려줌
/// 늘 false.
//==============================================================================
pub fn is_text_field_focused() -> bool {
	false
}

//==============================================================================
/// 창 제목 설정. (창이 없어 아무것도 하지 않는다)
///
/// # 인자
/// - `_platform_window`: 창 손잡이 자리. (이 갈래에서는 늘 None)
/// - `_title`: 제목 글.
//==============================================================================
pub fn set_title(_platform_window: Option<&PlatformWindow>, _title: &str) {
}

//==============================================================================
/// 창 방식 설정. (창이 없어 바꾸지 않는다, 늘 전체 화면이다)
///
/// # 인자
/// - `_platform_window`: 창 손잡이 자리. (이 갈래에서는 늘 None)
/// - `_window_mode`: 바꿀 창 방식.
///
/// # 돌려줌
/// 부른 뒤의 실제 창 방식. (늘 전체 화면)
//==============================================================================
pub fn set_window_mode(_platform_window: Option<&PlatformWindow>, _window_mode: WindowMode) -> Option<WindowMode> {
	Some(WindowMode::Fullscreen)
}

//==============================================================================
/// 창 방식. (늘 전체 화면)
///
/// # 인자
/// - `_platform_window`: 창 손잡이 자리. (이 갈래에서는 늘 None)
///
/// # 돌려줌
/// 늘 전체 화면.
//==============================================================================
pub fn get_window_mode(_platform_window: Option<&PlatformWindow>) -> Option<WindowMode> {
	Some(WindowMode::Fullscreen)
}

//==============================================================================
/// 배타 전체 화면 설정. (창이 없어 바꾸지 않는다, 늘 전체 화면이다)
///
/// # 인자
/// - `_platform_window`: 창 손잡이 자리. (이 갈래에서는 늘 None)
/// - `_monitor_mode`: 바꿀 해상도와 주사율.
///
/// # 돌려줌
/// 부른 뒤의 실제 창 방식. (늘 전체 화면)
//==============================================================================
pub fn set_exclusive_fullscreen(_platform_window: Option<&PlatformWindow>, _monitor_mode: Option<MonitorMode>) -> Option<WindowMode> {
	Some(WindowMode::Fullscreen)
}

//==============================================================================
/// 모니터가 받는 해상도와 주사율. (배타 전체 화면이 없어 늘 빈 목록)
///
/// # 인자
/// - `_platform_window`: 창 손잡이 자리. (이 갈래에서는 늘 None)
///
/// # 돌려줌
/// 늘 빈 목록.
//==============================================================================
pub fn read_monitor_mode_list(_platform_window: Option<&PlatformWindow>) -> Vec<MonitorMode> {
	Vec::new()
}

//==============================================================================
/// 창 안쪽 크기 설정. (창이 없어 늘 false)
///
/// # 인자
/// - `_platform_window`: 창 손잡이 자리. (이 갈래에서는 늘 None)
/// - `_width`: 너비. (물리 픽셀)
/// - `_height`: 높이. (물리 픽셀)
///
/// # 돌려줌
/// 늘 false. (바꾸지 않는다)
//==============================================================================
pub fn set_window_size(_platform_window: Option<&PlatformWindow>, _width: u32, _height: u32) -> bool {
	false
}

//==============================================================================
/// 모니터 크기 읽기. (화면 상태의 크기, 물리 픽셀. 끼운 플랫폼이 없거나 크기가 0 이면 None)
///
/// # 인자
/// - `_platform_window`: 창 손잡이 자리. (이 갈래에서는 늘 None)
///
/// # 돌려줌
/// (너비, 높이). 끼운 플랫폼이 없거나 크기가 0 이면 None.
//==============================================================================
pub fn read_monitor_size(_platform_window: Option<&PlatformWindow>) -> Option<(u32, u32)> {
	read_screen_state().filter(|screen_state| screen_state.width > 0 && screen_state.height > 0).map(|screen_state| (screen_state.width, screen_state.height))
}

//==============================================================================
/// 애셋 바이트 읽기. (끼운 플랫폼의 애셋 소스에서 그 자리에서 읽고 끝낸다, 읽은 파일은 리소스 사용량에 적는다)
///
/// # 인자
/// - `asset_location`: 읽을 파일 경로. (엔진이 애셋 경로로 만든 것)
/// - `load_handle`: 다 읽으면 바이트나 오류 글로 끝낼 손잡이.
/// - `_is_no_cache`: 캐시를 거르지 않고 읽을지. (늘 거르지 않아 보지 않아도 같다)
//==============================================================================
pub fn request_asset_bytes(asset_location: String, load_handle: AssetLoadHandle, _is_no_cache: bool) {
	let result = assetfile::read_file(std::path::Path::new(&asset_location)).map_err(|error| format!("애셋 읽기 실패 ({}): {}", asset_location, error));
	if let Ok(bytes) = &result {
		crate::base::platform::record_loaded_file(&asset_location, bytes.len() as u64);
	}
	load_handle.finish(result);
}

//==============================================================================
/// 시스템 클립보드에 글 쓰기. (클립보드가 없어 아무것도 하지 않는다)
///
/// # 인자
/// - `_text`: 쓸 글.
//==============================================================================
pub fn write_clipboard_text(_text: &str) {
}

//==============================================================================
/// 시스템 클립보드 글 읽기. (클립보드가 없어 늘 None)
///
/// # 돌려줌
/// 늘 None.
//==============================================================================
pub fn read_clipboard_text() -> Option<String> {
	None
}

//==============================================================================
/// 시스템 클립보드 글을 읽어 콜백에 넘기기. (클립보드가 없어 그 자리에서 빈 글로 부른다)
///
/// # 인자
/// - `callback`: 글을 받을 함수.
//==============================================================================
pub fn read_clipboard_text_with_callback(callback: Box<dyn FnOnce(String)>) {
	callback(String::new());
}

//==============================================================================
/// 시스템 클립보드 글을 읽어 콜백에 넘기기. (클립보드가 없어 그 자리에서 None 으로 부른다)
//==============================================================================
pub(crate) fn read_optional_clipboard_text_with_callback(callback: Box<dyn FnOnce(Option<String>)>) {
	callback(None);
}

//==============================================================================
/// 페이지 주소의 쿼리 값. (데스크탑처럼 환경 변수 VANILLA_ 뒤에 이름을 대문자 뱀꼴로 붙인 것을 읽는다, 없으면 None)
///
/// # 인자
/// - `name`: 쿼리 이름. (낙타꼴, safeArea 같은)
///
/// # 돌려줌
/// 그 환경 변수의 값. 없거나 유니코드가 아니면 None.
//==============================================================================
pub fn read_page_query_value(name: &str) -> Option<String> {
	nativeframe::read_query_variable(name)
}

//==============================================================================
/// 세이프 에어리어 인셋. (화면 상태의 safe_area_insets, 위, 오른쪽, 아래, 왼쪽)
///
/// # 돌려줌
/// [위, 오른쪽, 아래, 왼쪽]. (논리 좌표) 끼운 플랫폼이 없으면 모두 0.
//==============================================================================
pub fn read_safe_area_insets() -> [f64; 4] {
	read_screen_state().map(|screen_state| screen_state.safe_area_insets).unwrap_or([0.0, 0.0, 0.0, 0.0])
}

//==============================================================================
/// 화면 좌표에서 캔버스의 왼쪽 위. (논리 픽셀, 캔버스 비 상한으로 가운데에 둘 때만 0 이 아니다)
///
/// # 돌려줌
/// 화면 안에서 캔버스의 왼쪽 위 자리. (논리 픽셀, 처음은 0, 0)
//==============================================================================
pub fn read_canvas_client_position() -> Vector2 {
	nativeframe::read_canvas_client_position()
}

//==============================================================================
/// 페이지 전체 크기. (페이지가 없어 늘 None)
///
/// # 돌려줌
/// 늘 None.
//==============================================================================
pub fn read_client_native_size() -> Option<Vector2> {
	None
}

//==============================================================================
/// 검증용 화면 저장. (파일로 쓴다)
///
/// # 인자
/// - `output_path`: 쓸 파일 경로. (있으면 덮어쓴다)
/// - `png_bytes`: PNG 파일 바이트.
///
/// # 돌려줌
/// 썼으면 Ok. 파일을 쓰지 못했으면 Err(입출력 오류 글).
//==============================================================================
pub fn save_capture_file(output_path: &str, png_bytes: &[u8]) -> Result<(), String> {
	std::fs::write(output_path, png_bytes).map_err(|error| error.to_string())
}

//==============================================================================
/// 힙 사용량. (읽지 않아 늘 None)
///
/// # 돌려줌
/// 늘 None.
//==============================================================================
pub fn read_heap_usage() -> Option<(f64, f64)> {
	None
}

//==============================================================================
/// 힙 한도. (읽지 않아 늘 None)
///
/// # 돌려줌
/// 늘 None.
//==============================================================================
pub fn read_heap_size_limit() -> Option<f64> {
	None
}

//==============================================================================
/// 응용 프로그램 종료. (엔진의 종료 요청을 보고 루프가 끝나므로 따로 할 일이 없다)
//==============================================================================
pub fn exit_application() {
}

//==============================================================================
/// 바깥 주소 열기. (열 수 있는 주소만 플랫폼에 넘긴다)
///
/// # 인자
/// - `url`: 열 주소. (http, https, mailto, tel 꼴)
///
/// # 돌려줌
/// 플랫폼이 열기를 넘겼으면 true.
//==============================================================================
pub fn open_url(url: &str) -> bool {
	crate::platform::is_openable_url(url) && with_external_platform(|external_platform| external_platform.open_url(url)).unwrap_or(false)
}

//==============================================================================
/// 현지 시각 읽기. (플랫폼이 모르면 협정 세계시)
///
/// # 인자
/// - `minute_offset`: 지금에 더할 분. (음수는 과거, 0 이면 지금)
///
/// # 돌려줌
/// 더한 때를 이 기기의 시간대로 본 달력 시각.
//==============================================================================
pub fn read_local_time(minute_offset: f64) -> LocalTime {
	let now_milliseconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|duration| duration.as_millis() as i64).unwrap_or(0);
	let epoch_seconds = (now_milliseconds + (minute_offset * 60000.0).round() as i64).div_euclid(1000);
	with_external_platform(|external_platform| external_platform.read_local_time(epoch_seconds)).flatten().unwrap_or_else(|| crate::platform::civil_from_epoch_seconds(epoch_seconds))
}

//==============================================================================
/// 사용자가 선호하는 언어 목록. (끼운 플랫폼이 준 것, 앞선 것부터. 끼운 플랫폼이 없으면 빈 목록)
//==============================================================================
pub(crate) fn read_language_tag_list() -> Vec<String> {
	with_external_platform(|external_platform| external_platform.read_language_tag_list()).unwrap_or_default()
}

//==============================================================================
/// LocalStorage 의 파일을 둘 폴더. (플랫폼이 정하지 않았거나 끼운 플랫폼이 없으면 None)
//==============================================================================
pub(crate) fn read_storage_directory() -> Option<std::path::PathBuf> {
	with_external_platform(|external_platform| external_platform.get_storage_directory()).flatten()
}
