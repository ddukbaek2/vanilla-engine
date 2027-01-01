//==============================================================================
//! 네이티브 프레임. (데스크탑 갈래와 바깥 갈래가 같이 쓰는, 창 라이브러리를 모르는 코드)
//! - 화면 크기 맞추기: 캔버스 비 제한과 렌더 배율로 캔버스 자리와 그리는 크기를 셈해 ViewManager 에 넣고 씬에 알린다. (NativeFrame::resize)
//! - 프레임 머리: 뷰 매니저가 따르는 품질 항목을 걸고, 크기를 다시 맞출 차례인지 본다. (NativeFrame::take_resize_request)
//! - 프레임 몸: 지난 프레임 그림 되살리기, 엔진 프레임, 다 그린 프레임 떠 두기(nativeframe/preserveddrawingbuffer.rs), 줄인 화면 늘이기(nativeframe/renderscaler.rs).
//! - 최대 FPS 의 프레임 차례. (NativeFrame::take_frame_turn)
//! - 잃은 그래픽 장치 되살리기: 끼운 장치를 잃으면 게임에 Lost 를 알리고, 갈래가 준 함수로 새 장치를 지어 끼우고, Restored 를 알린다. 지어지지 않으면 사이를 두고 다시 해 본다. (NativeFrame::recover_device)
//! - 입력을 입력 관리자 꼴로 넣기: 위치, 손가락, 마우스 단추, 휠, 키, 포커스 잃음. 갈래마다 자기 사건을 여기 값으로 바꿔 부른다. 좌표는 화면의 물리 픽셀이다.
//! - 화면을 만들고 넘기는 일, 사건을 받는 일, 커서와 클립보드는 갈래마다 다르다. (platform/desktop.rs, platform/external/runner.rs)
//==============================================================================
#[cfg(not(vanilla_external_platform))]
use crate::base::rect::Rect;
use crate::base::vector2::Vector2;
use crate::core::engine::{Engine, EngineRunner};
use crate::core::glcontext::GlContext;
use crate::core::graphic::Graphic;
use crate::core::graphicsdevice::{gldevice, CheckDevice, GraphicsDevice};
use crate::core::inputmanager::{InputDevice, MouseButton};
use crate::platform::external::PlatformTouchPhase;
use std::time::Duration;
use web_time::Instant;

mod canvascopy;
mod preserveddrawingbuffer;
mod renderscaler;

/// 잃은 그래픽 장치를 다시 지어 보는 사이. (드라이버를 까는 동안은 몇 초에서 몇십 초까지 지어지지 않는다, 시험은 기다리지 않는다)
const DEVICE_RETRY_DURATION: Duration = if cfg!(test) { Duration::ZERO } else { Duration::from_secs(1) };
/// 다시 지어 보는 수의 끝. (2 분 남짓, 시계가 아니라 수로 세어 컴퓨터가 잠든 시간은 들지 않는다)
pub(crate) const DEVICE_RETRY_LIMIT: u32 = 120;
/// 되살린 장치가 이만큼 버텨야 되살아난 것으로 친다. (그 안에 다시 잃으면 사이를 두고 앞의 수를 이어 센다)
const DEVICE_STABLE_DURATION: Duration = Duration::from_secs(5);
/// 그릴 장치가 없는 동안 한 프레임의 시간. (화면이 걸음을 맞춰 주지 않는다)
const LOST_FRAME_DURATION: Duration = if cfg!(test) { Duration::ZERO } else { Duration::from_micros(16_667) };

thread_local! {
	/// 화면 안에서 캔버스의 왼쪽 위. (논리 좌표, 캔버스 비 상한으로 가운데에 둘 때만 0 이 아니다)
	static CANVAS_CLIENT_POSITION: std::cell::Cell<Vector2> = const { std::cell::Cell::new(Vector2::create(0.0, 0.0)) };
	/// 엔진의 화면이 창에 놓인 자리. (해상도를 흉내 내는 배타 전체 화면이 아니면 창 그대로다)
	static SCREEN_PLACEMENT: std::cell::Cell<ScreenPlacement> = const { std::cell::Cell::new(ScreenPlacement::WHOLE_WINDOW) };
}

//==============================================================================
/// 엔진의 화면이 창에 놓인 자리.
/// - 모니터의 해상도를 바꿀 수 없는 화면 서버(웨이랜드)의 배타 전체 화면에서, 고른 해상도로 그린 화면을 비를 지켜 창의 가운데에 채운다. (모니터가 낮은 해상도를 늘여 보이는 것과 같다)
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ScreenPlacement {
	/// 화면의 왼쪽 위. (창의 물리 픽셀)
	position: [f64; 2],
	/// 화면의 한 픽셀이 창에서 차지하는 크기.
	scale: f64,
}

impl ScreenPlacement {
	/// 화면이 창 그대로인 것.
	const WHOLE_WINDOW: ScreenPlacement = ScreenPlacement { position: [0.0, 0.0], scale: 1.0 };

	//==============================================================================
	/// 비를 지켜 창의 가운데에 가득 채우기. (크기가 같거나 0 이면 창 그대로)
	//==============================================================================
	fn fit(screen_size: [u32; 2], window_size: [u32; 2]) -> ScreenPlacement {
		if screen_size == window_size || screen_size.contains(&0) || window_size.contains(&0) {
			return ScreenPlacement::WHOLE_WINDOW;
		}
		let [screen_width, screen_height] = screen_size.map(f64::from);
		let [window_width, window_height] = window_size.map(f64::from);
		let scale = (window_width / screen_width).min(window_height / screen_height);
		ScreenPlacement { position: [((window_width - screen_width * scale) * 0.5).round(), ((window_height - screen_height * scale) * 0.5).round()], scale }
	}

	//==============================================================================
	/// 창의 자리를 화면의 자리로. (물리 픽셀)
	//==============================================================================
	fn convert_to_screen(&self, x: f64, y: f64) -> (f64, f64) {
		((x - self.position[0]) / self.scale, (y - self.position[1]) / self.scale)
	}

	//==============================================================================
	/// 화면의 사각형([왼쪽, 위, 가로, 세로])을 창의 사각형으로. (물리 픽셀, 이웃한 사각형이 벌어지지 않게 모서리를 반올림한다)
	//==============================================================================
	fn convert_rect_to_window(&self, rect: [i32; 4]) -> [i32; 4] {
		let convert = |axis: usize, value: i32| (self.position[axis] + f64::from(value) * self.scale).round() as i32;
		let (left, top) = (convert(0, rect[0]), convert(1, rect[1]));
		[left, top, convert(0, rect[0] + rect[2]) - left, convert(1, rect[1] + rect[3]) - top]
	}
}

//==============================================================================
/// 엔진의 화면을 창에 놓기. (resize 앞에 부른다, 크기가 같으면 창 그대로)
///
/// # 인자
/// - `screen_size`: 엔진의 화면 크기. (물리 픽셀)
/// - `window_size`: 창 안쪽 크기. (물리 픽셀)
//==============================================================================
#[cfg(not(vanilla_external_platform))]
pub(crate) fn place_screen(screen_size: [u32; 2], window_size: [u32; 2]) {
	SCREEN_PLACEMENT.with(|screen_placement| screen_placement.set(ScreenPlacement::fit(screen_size, window_size)));
}

//==============================================================================
/// 화면의 논리 사각형을 창의 논리 사각형으로. (입력기의 후보 창 자리)
///
/// # 인자
/// - `rect`: 화면의 논리 사각형.
/// - `scale_factor`: 화면의 배율.
//==============================================================================
#[cfg(not(vanilla_external_platform))]
pub(crate) fn convert_to_window_rect(rect: Rect, scale_factor: f64) -> Rect {
	let placement = SCREEN_PLACEMENT.with(|screen_placement| screen_placement.get());
	Rect {
		position: Vector2::create(rect.position.x * placement.scale + placement.position[0] / scale_factor, rect.position.y * placement.scale + placement.position[1] / scale_factor),
		size: Vector2::create(rect.size.x * placement.scale, rect.size.y * placement.scale),
	}
}

//==============================================================================
/// 화면(client) 좌표에서 캔버스의 왼쪽 위. (논리 픽셀, 처음은 0, 0)
//==============================================================================
pub(crate) fn read_canvas_client_position() -> Vector2 {
	CANVAS_CLIENT_POSITION.with(|canvas_client_position| canvas_client_position.get())
}

//==============================================================================
/// 페이지 주소의 쿼리 값 자리의 환경 변수 읽기. (VANILLA_ 뒤에 이름을 대문자 뱀꼴로 붙인 것, 없거나 유니코드가 아니면 None)
//==============================================================================
pub(crate) fn read_query_variable(name: &str) -> Option<String> {
	std::env::var(convert_query_name_to_variable_name(name)).ok()
}

//==============================================================================
/// 쿼리 이름을 환경 변수 이름으로. (첫 글자가 아닌 대문자 앞에 밑줄, 모두 대문자, 앞에 VANILLA_)
//==============================================================================
fn convert_query_name_to_variable_name(name: &str) -> String {
	let mut variable_name = String::from("VANILLA_");
	for (character_index, character) in name.chars().enumerate() {
		if character.is_ascii_uppercase() && character_index > 0 {
			variable_name.push('_');
		}
		variable_name.push(character.to_ascii_uppercase());
	}
	variable_name
}

//==============================================================================
/// 화면에 묻는 멀티샘플 표본 수. (품질 항목 screen_msaa_sample_count, 2 보다 작으면 0, 화면 MSAA 길과 상관없이 처음 값으로 짓는다)
/// - 환경 변수 VANILLA_CAPTURE_SAMPLE_COUNT 가 있으면 그 수다. (검증용, 1 이면 멀티샘플을 바라지 않는다) 그림을 견줄 때 쓴다. 표본을 주는지와 표본의 자리가 드라이버마다 달라 모서리의 짙기가 갈린다.
//==============================================================================
pub(crate) fn read_screen_sample_count(engine: &Engine) -> u8 {
	let chosen_sample_count = std::env::var("VANILLA_CAPTURE_SAMPLE_COUNT").ok().and_then(|value| value.trim().parse::<i32>().ok());
	let sample_count = chosen_sample_count.unwrap_or_else(|| engine.get_quality_settings().read_values().screen_msaa_sample_count);
	if sample_count < 2 {
		return 0;
	}
	sample_count.min(u8::MAX as i32) as u8
}

//==============================================================================
/// 지금 컨텍스트로 그래픽 짓기. (GL 3.3 코어가 아니면 실패)
///
/// # 인자
/// - `gl`: 지금 GL 컨텍스트.
/// - `explicit_screen_size`: 있으면 그 화면 크기로 OpenGL 장치를 끼운다. (다른 그래픽 장치와 같은 길로 도는 검증용, None 이면 GL 을 바로 부른다)
/// - `preserve_drawing_buffer`: 다 그린 프레임을 다음 프레임에 남길지.
/// - `color_space`: 3D 색 공간.
//==============================================================================
pub(crate) fn create_graphic(gl: glow::Context, explicit_screen_size: Option<[u32; 2]>, preserve_drawing_buffer: bool, color_space: crate::core::colorspace::ColorSpace) -> Result<Graphic, String> {
	gldevice::check_version(&gl)?;
	// 찍기 모드는 GL 렌더러를 남긴다. (CI 기계가 하드웨어 GL 인지 소프트웨어 GL 인지 기록에서 가른다)
	if std::env::var("VANILLA_CAPTURE_PATH").is_ok() {
		let (renderer, version_text) = gldevice::read_renderer_text(&gl);
		eprintln!("Engine: 찍기 GL 렌더러 {}, 판 {}", renderer, version_text);
	}
	match explicit_screen_size {
		Some(screen_size) => {
			create_device_graphic(Box::new(gldevice::GlDevice::new(gl)), screen_size, preserve_drawing_buffer, color_space)
		}
		None => {
			if is_device_check_requested() {
				eprintln!("Engine: VANILLA_GRAPHICS_DEVICE_CHECK 는 끼운 그래픽 장치에만 걸립니다. VANILLA_GRAPHICS_DEVICE 를 opengl-explicit 이나 null 로 함께 주거나, 끼운 장치로 돌립니다.");
			}
			Graphic::new(gl, preserve_drawing_buffer, color_space)
		}
	}
}

//==============================================================================
/// 끼운 장치를 검사 장치로 감싸라고 했는지. (환경 변수 VANILLA_GRAPHICS_DEVICE_CHECK=1)
//==============================================================================
fn is_device_check_requested() -> bool {
	std::env::var("VANILLA_GRAPHICS_DEVICE_CHECK").is_ok_and(|value| value == "1")
}

//==============================================================================
/// 장치를 끼워 그래픽 짓기. (VANILLA_GRAPHICS_DEVICE_CHECK=1 이면 검사 장치로 감싼다)
///
/// # 인자
/// - `device`: 끼울 장치.
/// - `screen_size`: 화면의 가로와 세로. (물리 픽셀)
/// - `preserve_drawing_buffer`: 다 그린 프레임을 다음 프레임에 남길지.
/// - `color_space`: 3D 색 공간.
//==============================================================================
pub(crate) fn create_device_graphic(device: Box<dyn GraphicsDevice>, screen_size: [u32; 2], preserve_drawing_buffer: bool, color_space: crate::core::colorspace::ColorSpace) -> Result<Graphic, String> {
	Graphic::new_with_context(GlContext::new_installed(wrap_checked_device(device), screen_size), preserve_drawing_buffer, color_space)
}

//==============================================================================
/// 검사를 켰으면 검사 장치로 감싸기.
//==============================================================================
fn wrap_checked_device(device: Box<dyn GraphicsDevice>) -> Box<dyn GraphicsDevice> {
	if is_device_check_requested() { Box::new(CheckDevice::new_reporting(device)) } else { device }
}

//==============================================================================
/// 잃은 그래픽 장치를 되살리는 동안의 기억.
//==============================================================================
struct DeviceRecovery {
	/// 다시 짓지 못한 수.
	failure_count: u32,
	/// 다음에 지어 볼 때.
	next_attempt_instant: Instant,
	/// 앞 프레임의 때. (그리지 않는 동안의 걸음을 맞춘다)
	last_frame_instant: Instant,
	/// 되살린 때. (되살리는 중이면 없다)
	restored_instant: Option<Instant>,
}

//==============================================================================
/// 네이티브 갈래가 프레임마다 드는 것. (화면 배율, 캔버스 자리, 화면 늘이개와 남기개, 다음 프레임 때)
//==============================================================================
pub(crate) struct NativeFrame {
	/// 다음 프레임을 그릴 때. (최대 FPS 제한)
	next_frame_instant: Instant,
	/// 화면의 배율. (입력 좌표를 논리 좌표로 바꿀 때, 렌더 배율 상한과 상관없다)
	screen_scale_factor: f64,
	/// 줄인 렌더 영역을 화면 크기로 늘이개. (처음 쓸 때 만든다)
	render_scaler: Option<renderscaler::RenderScaler>,
	/// 드로잉 버퍼 남기개. (preserve_drawing_buffer 일 때 처음 쓸 때 만든다)
	preserved_drawing_buffer: Option<preserveddrawingbuffer::PreservedDrawingBuffer>,
	/// 마지막으로 맞춘 visualViewport 크기. (ignore_virtual_keyboard_resize 가 견준다, 원본 appliedClientNativeSize)
	applied_client_size: Option<(f64, f64)>,
	/// 화면 안의 캔버스 자리. (물리 픽셀 [왼쪽, 위, 가로, 세로], 위 왼쪽 원점)
	canvas_physical_rect: [i32; 4],
	/// 잃은 그래픽 장치를 되살리는 중이거나 되살린 기억. (한 번도 잃지 않았으면 없다)
	device_recovery: Option<DeviceRecovery>,
}

impl NativeFrame {
	//==============================================================================
	/// 생성. (배율 1, 캔버스 자리는 resize 가 정한다)
	//==============================================================================
	pub(crate) fn new() -> NativeFrame {
		crate::core::reachableprogram::note_once("NativeFrame", renderscaler::RenderScaler::note_reachable_programs);
		NativeFrame {
			next_frame_instant: Instant::now(),
			screen_scale_factor: 1.0,
			render_scaler: None,
			preserved_drawing_buffer: None,
			applied_client_size: None,
			canvas_physical_rect: [0, 0, 0, 0],
			device_recovery: None,
		}
	}

	//==============================================================================
	/// 화면의 배율. (마지막 resize 가 받은 것)
	//==============================================================================
	#[cfg(all(target_os = "windows", not(vanilla_external_platform)))]
	pub(crate) fn get_screen_scale_factor(&self) -> f64 {
		self.screen_scale_factor
	}

	//==============================================================================
	/// 프레임 차례 받기. (최대 FPS 제한. 차례가 된 프레임만 그린다)
	///
	/// # 인자
	/// - `maximum_frame_per_second`: 최대 FPS. (0 보다 큰 값)
	///
	/// # 돌려줌
	/// 지금이 그릴 차례면 true. (다음 차례를 한 프레임 뒤로 옮긴다)
	//==============================================================================
	pub(crate) fn take_frame_turn(&mut self, maximum_frame_per_second: f64) -> bool {
		// 차례가 된 프레임만 그린다. (한 프레임 넘게 밀렸으면 지금부터 다시 센다)
		let frame_interval = Duration::from_secs_f64(1.0 / maximum_frame_per_second);
		let now = Instant::now();
		if now < self.next_frame_instant {
			return false;
		}
		self.next_frame_instant += frame_interval;
		if self.next_frame_instant + frame_interval < now {
			self.next_frame_instant = now + frame_interval;
		}
		true
	}

	//==============================================================================
	/// 다음 프레임을 그릴 때. (take_frame_turn 이 옮긴다)
	//==============================================================================
	pub(crate) fn get_next_frame_instant(&self) -> Instant {
		self.next_frame_instant
	}

	//==============================================================================
	/// 프레임 머리의 크기 다시 맞추기 차례 받기.
	/// - 뷰 매니저가 따르는 품질 항목(렌더 배율 상한)을 건다. (원본 Engine.updateEngine 의 followQualitySettings, 바뀜 차례 번호가 달라졌을 때만)
	/// - 렌더 배율 상한을 바꿨으면 프레임 머리에서 화면 크기 바뀜과 같은 길로 맞춘다. (원본 Engine 의 isViewRectPending, 그리는 중에 바꾸면 그 프레임이 까맣다)
	///
	/// # 돌려줌
	/// 이번 프레임에 resize 를 불러야 하면 true.
	//==============================================================================
	pub(crate) fn take_resize_request(&self, engine: &Engine) -> bool {
		engine.follow_view_manager_quality_settings();
		if engine.get_view_manager().is_view_rect_pending() || engine.is_resize_requested.get() {
			engine.is_resize_requested.set(false);
			return true;
		}
		false
	}

	//==============================================================================
	/// 해상도 변경됨. (뷰 영역을 다시 계산한 뒤 씬에 알린다)
	///
	/// # 인자
	/// - `engine_runner`: 엔진 실행자.
	/// - `physical_width`, `physical_height`: 화면(창 안쪽) 크기. (물리 픽셀)
	/// - `scale_factor`: 화면의 배율.
	/// - `virtual_keyboard_inset`: 화면 키보드가 가린 아래. (논리 좌표, visualViewport 아래 인셋)
	//==============================================================================
	pub(crate) fn resize(&mut self, engine_runner: &mut EngineRunner, physical_width: u32, physical_height: u32, scale_factor: f64, virtual_keyboard_inset: f64) {
		let client_width = physical_width as f64 / scale_factor;
		let client_height = physical_height as f64 / scale_factor;
		// 폰트 문자열의 뷰포트 단위(vw, vh)는 원본 window.innerWidth / innerHeight 처럼 창의 논리 크기에 댄다. (화면 키보드는 visualViewport 만 줄인다)
		crate::core::textstringtexturecache::set_font_viewport_size(client_width as f32, client_height as f32);
		let engine_configuration = engine_runner.engine.get_engine_configuration();
		let is_auto_resize = engine_configuration.auto_resize_on_window_resize;
		let is_virtual_keyboard_ignored = engine_configuration.ignore_virtual_keyboard_resize;
		let max_canvas_aspect_ratio = engine_configuration.max_canvas_aspect_ratio;
		let min_canvas_aspect_ratio = engine_configuration.min_canvas_aspect_ratio;
		drop(engine_configuration);
		let is_text_field_focused = engine_runner.engine.get_input_manager().get_text_input().get_active_field_state().map(|field_state| field_state.use_dominput).unwrap_or(false);
		let (canvas_left, canvas_top, canvas_width, canvas_height) = if is_auto_resize {
			// 원본 engine.resize: visualViewport 크기에 맞춘다. (창 안쪽에서 화면 키보드가 가린 아래를 뺀 것)
			let viewport_width = client_width;
			let mut viewport_height = (client_height - virtual_keyboard_inset).max(0.0);
			// 화면 키보드: 글자 입력칸이 포커스된 동안 가로가 같고 세로만 줄었으면 크기를 그대로 둔다. (설정으로 켠다)
			if is_virtual_keyboard_ignored && is_text_field_focused {
				if let Some((applied_client_width, applied_client_height)) = self.applied_client_size {
					if (viewport_width - applied_client_width).abs() < 1.0 && viewport_height < applied_client_height {
						viewport_height = applied_client_height;
					}
				}
			}
			self.applied_client_size = Some((viewport_width, viewport_height));
			// 캔버스 비 상한이나 하한이 있으면 원본처럼 캔버스를 줄여 가운데에 둔다. (논리 좌표, 내림)
			if max_canvas_aspect_ratio > 0.0 || min_canvas_aspect_ratio > 0.0 {
				let (canvas_width, canvas_height) = crate::platform::fit_canvas_aspect_ratio(viewport_width, viewport_height, max_canvas_aspect_ratio, min_canvas_aspect_ratio);
				(((viewport_width - canvas_width) * 0.5).floor(), ((viewport_height - canvas_height) * 0.5).floor(), canvas_width, canvas_height)
			}
			else {
				(0.0, 0.0, viewport_width, viewport_height)
			}
		}
		else {
			// 끄면 원본은 페이지가 정한 캔버스 크기를 읽는다. 데스크탑 창은 캔버스가 창을 가득 채운 페이지(CSS 100%)와 같아 창 크기다.
			// (그런 페이지의 캔버스는 화면 키보드에 줄지 않고, 캔버스 비 상한도 원본처럼 걸지 않는다)
			(0.0, 0.0, client_width, client_height)
		};
		CANVAS_CLIENT_POSITION.with(|canvas_client_position| canvas_client_position.set(Vector2::create(canvas_left, canvas_top)));
		self.canvas_physical_rect = [(canvas_left * scale_factor).round() as i32, (canvas_top * scale_factor).round() as i32, (canvas_width * scale_factor).round() as i32, (canvas_height * scale_factor).round() as i32];
		// 렌더 배율 상한을 넘으면 그 배율로 줄인 크기로 그린다. (웹 캔버스 드로잉 버퍼와 같은 셈)
		let mut view_manager = engine_runner.engine.get_view_manager_mut();
		let render_pixel_ratio = view_manager.limit_render_pixel_ratio(scale_factor);
		let render_width = ((canvas_width * render_pixel_ratio).round() as u32).max(1);
		let render_height = ((canvas_height * render_pixel_ratio).round() as u32).max(1);
		view_manager.calculate_view_rect(render_width, render_height, render_pixel_ratio);
		drop(view_manager);
		self.screen_scale_factor = scale_factor;
		engine_runner.notify_scene_resize();
	}

	//==============================================================================
	/// 잃은 그래픽 장치 되살리기. (프레임 머리에서 begin_device_frame 앞에 늘 부른다, 잃지 않았으면 하는 일이 없다)
	/// - 처음 알았을 때 게임에 GraphicContextEvent::Lost 를 알리고 바로 한 번 지어 본다. 지어지면 엔진의 자원을 다시 짓고 Restored 를 알린다. 지어지지 않으면 DEVICE_RETRY_DURATION 마다 다시 해 본다.
	/// - 그동안 창과 입력과 소리와 씬의 갱신은 그대로 돌고 그리지만 않는다. (웹에서 컨텍스트를 잃은 동안과 같다)
	/// - 지어지기는 해도 곧바로 다시 잃는 장치(DEVICE_STABLE_DURATION)는 되살아난 것으로 치지 않는다. 쉬지 않고 짓고 잃기를 되풀이하지 않게 사이를 두고 이어 센다.
	/// - DEVICE_RETRY_LIMIT 번을 넘게 되지 않으면 까닭을 준다. 부르는 쪽이 게임을 끝낸다. OpenGL 로 물러서지 않는 까닭은 둘이다. 같은 드라이버의 OpenGL 도 그때 되지 않고, 화면 판을 한 번 붙인 창에는 OpenGL 이 다시 그리지 못하는 API 가 있다. (DirectX 12 의 flip 모델)
	///
	/// # 인자
	/// - `engine_runner`: 엔진 실행자.
	/// - `create_device`: 같은 화면에 새 장치를 짓는 함수. (잃은 장치를 버린 뒤에 부른다)
	///
	/// # 돌려줌
	/// 끝내 짓지 못했으면 까닭. (그 앞의 실패는 Ok 이고 다음 프레임이 이어 한다)
	//==============================================================================
	pub(crate) fn recover_device(&mut self, engine_runner: &EngineRunner, create_device: impl FnOnce() -> Result<Box<dyn GraphicsDevice>, String>) -> Result<(), String> {
		if !engine_runner.get_graphic().is_some_and(|graphic| graphic.is_context_lost()) {
			return Ok(());
		}
		let now = Instant::now();
		let is_recovering = self.device_recovery.as_ref().is_some_and(|device_recovery| device_recovery.restored_instant.is_none());
		if !is_recovering {
			engine_runner.handle_context_lost();
			// 늘이개와 남기개의 GPU 자원도 사라졌다. 쓸 때 다시 짓는다.
			self.render_scaler = None;
			self.preserved_drawing_buffer = None;
			let unstable_recovery = self.device_recovery.take().filter(|device_recovery| device_recovery.restored_instant.is_some_and(|restored_instant| now.duration_since(restored_instant) < DEVICE_STABLE_DURATION));
			let failure_count = unstable_recovery.map_or(0, |device_recovery| device_recovery.failure_count + 1);
			if failure_count >= DEVICE_RETRY_LIMIT {
				return Err(format!("그래픽 장치를 {} 번 되살려 보았으나 곧바로 다시 잃었습니다.", failure_count));
			}
			let next_attempt_instant = if failure_count == 0 { now } else { now + DEVICE_RETRY_DURATION };
			self.device_recovery = Some(DeviceRecovery { failure_count, next_attempt_instant, last_frame_instant: now, restored_instant: None });
		}
		let device_recovery = self.device_recovery.as_mut().expect("위에서 넣은 기억");
		if now >= device_recovery.next_attempt_instant {
			engine_runner.discard_lost_device();
			let Err(error) = create_device().and_then(|device| engine_runner.replace_lost_device(wrap_checked_device(device))) else {
				device_recovery.restored_instant = Some(Instant::now());
				return Ok(());
			};
			device_recovery.failure_count += 1;
			device_recovery.next_attempt_instant = Instant::now() + DEVICE_RETRY_DURATION;
			if device_recovery.failure_count >= DEVICE_RETRY_LIMIT {
				return Err(format!("잃은 그래픽 장치를 {} 번 다시 지어 보았으나 되지 않았습니다. {}", device_recovery.failure_count, error));
			}
			if device_recovery.failure_count == 1 {
				eprintln!("Engine: 그래픽 장치를 아직 다시 짓지 못했습니다. {} 초마다 다시 해 봅니다. {}", DEVICE_RETRY_DURATION.as_secs(), error);
			}
		}
		std::thread::sleep((device_recovery.last_frame_instant + LOST_FRAME_DURATION).saturating_duration_since(Instant::now()));
		device_recovery.last_frame_instant = Instant::now();
		Ok(())
	}

	//==============================================================================
	/// 끼운 그래픽 장치의 프레임 열기. (update_engine 앞에, OpenGL 이면 하는 일이 없다)
	/// - 최소화해 크기가 0 인 창이면 앞의 크기로 연다. (InstalledDevice::begin_frame)
	///
	/// # 인자
	/// - `engine_runner`: 엔진 실행자.
	/// - `screen_width`, `screen_height`: 지금 화면(창 안쪽) 크기. (물리 픽셀)
	//==============================================================================
	pub(crate) fn begin_device_frame(&self, engine_runner: &EngineRunner, screen_width: u32, screen_height: u32) {
		if let Some(graphic) = engine_runner.get_graphic() {
			graphic.begin_device_frame(screen_width, screen_height);
		}
	}

	//==============================================================================
	/// 끼운 그래픽 장치의 프레임 닫기. (present_render_scaled 뒤, 화면을 넘기기 앞에, OpenGL 이면 창의 기본 프레임 버퍼를 묶어 둔다)
	//==============================================================================
	pub(crate) fn end_device_frame(&self, engine_runner: &EngineRunner) {
		if let Some(graphic) = engine_runner.get_graphic() {
			graphic.end_device_frame();
		}
	}

	//==============================================================================
	/// 끼운 그래픽 장치에 프로그램이 끝난다고 알리기. (프레임 고리가 끝날 때, 뒤에서 짓던 셰이더를 멈춘다)
	//==============================================================================
	pub(crate) fn prepare_device_exit(&self, engine_runner: &EngineRunner) {
		if let Some(graphic) = engine_runner.get_graphic() {
			graphic.prepare_device_exit();
		}
	}

	//==============================================================================
	/// 엔진 프레임 하나 돌기. (preserve_drawing_buffer 면 앞에 지난 프레임 그림을 되그리고 뒤에 떠 둔다)
	//==============================================================================
	pub(crate) fn update_engine(&mut self, engine_runner: &mut EngineRunner) {
		self.restore_preserved_drawing_buffer(engine_runner);
		engine_runner.update_engine();
		self.save_preserved_drawing_buffer(engine_runner);
	}

	//==============================================================================
	/// 지난 프레임 그림 되살리기. (preserve_drawing_buffer 일 때 엔진 프레임 첫머리, nativeframe/preserveddrawingbuffer.rs)
	//==============================================================================
	fn restore_preserved_drawing_buffer(&mut self, engine_runner: &EngineRunner) {
		let graphic = match engine_runner.get_graphic() {
			Some(graphic) => {
				graphic
			}
			None => {
				return;
			}
		};
		if !graphic.is_drawing_buffer_preserved() || graphic.is_context_lost() {
			return;
		}
		let canvas_pixel_size = engine_runner.engine.get_view_manager().get_canvas_pixel_size();
		let gl = graphic.get_tracked_gl();
		if self.preserved_drawing_buffer.is_none() {
			match preserveddrawingbuffer::PreservedDrawingBuffer::new(gl) {
				Ok(preserved_drawing_buffer) => {
					self.preserved_drawing_buffer = Some(preserved_drawing_buffer);
				}
				Err(error) => {
					eprintln!("Engine: 드로잉 버퍼 남기개 생성 실패: {}", error);
					return;
				}
			}
		}
		if let Some(preserved_drawing_buffer) = &self.preserved_drawing_buffer {
			preserved_drawing_buffer.restore(gl, canvas_pixel_size.x as i32, canvas_pixel_size.y as i32);
		}
	}

	//==============================================================================
	/// 다 그린 프레임 떠 두기. (preserve_drawing_buffer 일 때 엔진 프레임 뒤, 늘이개가 늘이기 전)
	//==============================================================================
	fn save_preserved_drawing_buffer(&mut self, engine_runner: &EngineRunner) {
		let canvas_pixel_size = engine_runner.engine.get_view_manager().get_canvas_pixel_size();
		let graphic = match engine_runner.get_graphic() {
			Some(graphic) => {
				graphic
			}
			None => {
				return;
			}
		};
		if let Some(preserved_drawing_buffer) = self.preserved_drawing_buffer.as_mut().filter(|_| !graphic.is_context_lost()) {
			preserved_drawing_buffer.save(graphic.get_tracked_gl(), canvas_pixel_size.x as i32, canvas_pixel_size.y as i32);
		}
	}

	//==============================================================================
	/// 줄인 렌더 크기로 그렸거나 캔버스를 가운데에 두었으면 화면의 캔버스 자리로 늘여 그리기. (렌더 크기가 화면 크기와 같으면 하지 않는다)
	///
	/// # 인자
	/// - `engine_runner`: 엔진 실행자.
	/// - `screen_width`, `screen_height`: 지금 화면(창 안쪽) 크기. (물리 픽셀)
	//==============================================================================
	pub(crate) fn present_render_scaled(&mut self, engine_runner: &EngineRunner, screen_width: u32, screen_height: u32) {
		let canvas_pixel_size = engine_runner.engine.get_view_manager().get_canvas_pixel_size();
		let render_width = canvas_pixel_size.x as i32;
		let render_height = canvas_pixel_size.y as i32;
		let screen_width = screen_width as i32;
		let screen_height = screen_height as i32;
		if render_width <= 0 || render_height <= 0 || (render_width == screen_width && render_height == screen_height) {
			return;
		}
		// GL 은 왼쪽 아래 원점이라 위에서 잰 캔버스 자리를 뒤집는다.
		let canvas_physical_rect = SCREEN_PLACEMENT.with(|screen_placement| screen_placement.get()).convert_rect_to_window(self.canvas_physical_rect);
		let destination_rect = [canvas_physical_rect[0], screen_height - canvas_physical_rect[1] - canvas_physical_rect[3], canvas_physical_rect[2], canvas_physical_rect[3]];
		let graphic = match engine_runner.get_graphic() {
			Some(graphic) => {
				graphic
			}
			None => {
				return;
			}
		};
		if graphic.is_context_lost() {
			return;
		}
		let gl = graphic.get_tracked_gl();
		// 최소화한 창은 낼 화면이 없다. (끼운 장치에는 앞의 크기로 프레임을 열어 두었다)
		if (screen_width <= 0 || screen_height <= 0) && !gl.is_opengl() {
			return;
		}
		if self.render_scaler.is_none() {
			match renderscaler::RenderScaler::new(gl) {
				Ok(render_scaler) => {
					self.render_scaler = Some(render_scaler);
				}
				Err(error) => {
					eprintln!("Engine: 렌더 배율 늘이개 생성 실패: {}", error);
					return;
				}
			}
		}
		if let Some(render_scaler) = &mut self.render_scaler {
			render_scaler.present(gl, render_width, render_height, destination_rect, screen_width, screen_height);
		}
	}

	//==============================================================================
	/// 화면 물리 좌표 → 캔버스 논리 좌표.
	//==============================================================================
	fn convert_to_canvas_position(&self, physical_x: f64, physical_y: f64) -> Vector2 {
		let (physical_x, physical_y) = SCREEN_PLACEMENT.with(|screen_placement| screen_placement.get()).convert_to_screen(physical_x, physical_y);
		let canvas_client_position = read_canvas_client_position();
		Vector2::create(physical_x / self.screen_scale_factor - canvas_client_position.x, physical_y / self.screen_scale_factor - canvas_client_position.y)
	}

	//==============================================================================
	/// 화면 물리 좌표 → 입력 위치 갱신.
	//==============================================================================
	pub(crate) fn update_input_position(&self, engine: &Engine, physical_x: f64, physical_y: f64) {
		let canvas_native_input_position = self.convert_to_canvas_position(physical_x, physical_y);
		let view_input_position = engine.get_view_manager().canvas_position_to_view_position(canvas_native_input_position);
		let mut input_manager = engine.get_input_manager_mut();
		input_manager.set_canvas_native_input_position(canvas_native_input_position);
		input_manager.set_view_input_position(view_input_position);
	}

	//==============================================================================
	/// 손가락. (손가락마다 닿음, 움직임, 뗌을 적고, 첫 손가락은 마우스 왼쪽 단추처럼 터치로 넘긴다)
	///
	/// # 인자
	/// - `engine`: 엔진.
	/// - `identifier`: 손가락 번호. (닿아 있는 동안 같다)
	/// - `phase`: 손가락 사건의 갈래.
	/// - `physical_x`, `physical_y`: 손가락 자리. (화면 물리 좌표)
	//==============================================================================
	pub(crate) fn handle_touch(&self, engine: &Engine, identifier: i64, phase: PlatformTouchPhase, physical_x: f64, physical_y: f64) {
		let canvas_native_position = self.convert_to_canvas_position(physical_x, physical_y);
		let view_position = engine.get_view_manager().canvas_position_to_view_position(canvas_native_position);
		let input_manager = engine.get_input_manager();
		let touch_points = input_manager.get_touch_points();
		let is_first_finger = touch_points.is_empty() || touch_points[0].identifier == identifier;
		drop(input_manager);
		if is_first_finger {
			self.update_input_position(engine, physical_x, physical_y);
		}
		let mut input_manager = engine.get_input_manager_mut();
		match phase {
			PlatformTouchPhase::Started => {
				input_manager.begin_touch_point(identifier, canvas_native_position, view_position);
			}
			PlatformTouchPhase::Moved => {
				input_manager.move_touch_point(identifier, canvas_native_position, view_position);
			}
			PlatformTouchPhase::Ended => {
				input_manager.end_touch_point(identifier, canvas_native_position, view_position, false);
			}
			PlatformTouchPhase::Cancelled => {
				input_manager.end_touch_point(identifier, canvas_native_position, view_position, true);
			}
		}
		input_manager.set_touch_input(true);
		input_manager.set_last_input_device(InputDevice::Touch);
		if !is_first_finger {
			return;
		}
		match phase {
			PlatformTouchPhase::Started => {
				input_manager.set_touch_pressed(true);
				input_manager.set_touch_moved(true);
				input_manager.set_touch_down(true);
			}
			PlatformTouchPhase::Moved => {
			}
			PlatformTouchPhase::Ended => {
				input_manager.set_touch_moved(false);
				input_manager.set_touch_released(true);
				input_manager.set_touch_down(false);
			}
			PlatformTouchPhase::Cancelled => {
				input_manager.set_touch_moved(false);
				input_manager.set_touch_cancelled(true);
				input_manager.set_touch_down(false);
			}
		}
	}

	//==============================================================================
	/// 마우스 단추. (원본처럼 어느 단추든 터치로도 넘기고, 오른쪽 단추 누름은 입력 필드 문맥 메뉴 요청이다)
	///
	/// # 인자
	/// - `engine`: 엔진.
	/// - `mouse_button`: 단추.
	/// - `is_pressed`: 눌렀으면 true, 뗐으면 false.
	//==============================================================================
	pub(crate) fn handle_mouse_button(&self, engine: &Engine, mouse_button: MouseButton, is_pressed: bool) {
		let mut input_manager = engine.get_input_manager_mut();
		input_manager.set_mouse_button_down(mouse_button, is_pressed);
		input_manager.set_touch_input(false);
		input_manager.set_last_input_device(InputDevice::Mouse);
		// 원본처럼 어느 단추든 터치다. (set_touch_from_left_button_only 면 왼쪽만)
		if input_manager.is_touch_button(mouse_button) {
			if is_pressed {
				input_manager.set_touch_pressed(true);
				input_manager.set_touch_moved(true);
				input_manager.set_touch_down(true);
			}
			else if input_manager.is_touch_down() {
				input_manager.set_touch_moved(false);
				input_manager.set_touch_released(true);
				input_manager.set_touch_down(false);
			}
		}
		// 오른쪽 단추는 입력 필드 문맥 메뉴 요청이다.
		if mouse_button == MouseButton::Right && is_pressed {
			let view_input_position = input_manager.get_view_input_position();
			input_manager.get_text_input_mut().set_context_menu_request_position(Some(view_input_position));
		}
	}

	//==============================================================================
	/// 휠. (컨트롤을 누른 채인지 적고 이동량을 쌓는다)
	///
	/// # 인자
	/// - `engine`: 엔진.
	/// - `delta_x`, `delta_y`: 이동량. (픽셀, 브라우저 WheelEvent 와 같은 방향)
	//==============================================================================
	pub(crate) fn handle_mouse_wheel(&self, engine: &Engine, delta_x: f64, delta_y: f64) {
		let mut input_manager = engine.get_input_manager_mut();
		let is_ctrl_pressed = input_manager.is_key_pressed("ControlLeft") || input_manager.is_key_pressed("ControlRight");
		input_manager.set_wheel_with_ctrl(is_ctrl_pressed);
		input_manager.set_last_input_device(InputDevice::Mouse);
		input_manager.add_wheel_delta(delta_x, delta_y);
	}

	//==============================================================================
	/// 키.
	///
	/// # 인자
	/// - `engine`: 엔진.
	/// - `code`: 키 이름. (W3C KeyboardEvent.code)
	/// - `is_pressed`: 눌렀으면 true, 뗐으면 false.
	//==============================================================================
	pub(crate) fn handle_key(&self, engine: &Engine, code: &str, is_pressed: bool) {
		let mut input_manager = engine.get_input_manager_mut();
		if is_pressed {
			input_manager.push_key(code);
			input_manager.set_last_input_device(InputDevice::Keyboard);
		}
		else {
			input_manager.pop_key(code);
		}
	}

	//==============================================================================
	/// 포커스를 잃음. (원본처럼 누르던 것을 뗀 것으로 넘긴다)
	//==============================================================================
	pub(crate) fn release_pressed_input(&self, engine: &Engine) {
		let mut input_manager = engine.get_input_manager_mut();
		input_manager.clear();
		input_manager.set_touch_released(true);
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	//==============================================================================
	/// 쿼리 이름은 VANILLA_ 뒤 대문자 뱀꼴 환경 변수로 읽는다.
	//==============================================================================
	#[test]
	fn query_name_becomes_variable_name() {
		assert_eq!(convert_query_name_to_variable_name("safeArea"), "VANILLA_SAFE_AREA");
		assert_eq!(convert_query_name_to_variable_name("quality"), "VANILLA_QUALITY");
	}

	//==============================================================================
	/// 창과 크기가 다른 화면은 비를 지켜 가운데에 놓이고, 창의 자리는 화면의 자리로 바뀐다. 크기가 같으면 창 그대로다.
	//==============================================================================
	#[test]
	fn screen_is_placed_in_window() {
		assert_eq!(ScreenPlacement::fit([1920, 1080], [1920, 1080]), ScreenPlacement::WHOLE_WINDOW);
		assert_eq!(ScreenPlacement::fit([1280, 720], [0, 0]), ScreenPlacement::WHOLE_WINDOW);
		let wide = ScreenPlacement::fit([1280, 720], [1920, 1080]);
		assert_eq!(wide, ScreenPlacement { position: [0.0, 0.0], scale: 1.5 });
		assert_eq!(wide.convert_to_screen(960.0, 540.0), (640.0, 360.0));
		assert_eq!(wide.convert_rect_to_window([0, 0, 1280, 720]), [0, 0, 1920, 1080]);
		let narrow = ScreenPlacement::fit([800, 600], [1920, 1080]);
		assert_eq!(narrow.convert_rect_to_window([0, 0, 800, 600]), [240, 0, 1440, 1080]);
		assert_eq!(narrow.convert_to_screen(240.0, 0.0), (0.0, 0.0));
		assert_eq!(narrow.convert_to_screen(1680.0, 1080.0), (800.0, 600.0));
	}

	//==============================================================================
	/// 최대 FPS 의 차례: 처음은 바로, 다음은 한 프레임 간격 뒤, 한 프레임 넘게 밀렸으면 지금부터 다시 센다.
	//==============================================================================
	#[test]
	fn frame_turn_follows_maximum_frame_rate() {
		let mut native_frame = NativeFrame::new();
		let start_instant = native_frame.get_next_frame_instant();
		assert!(native_frame.take_frame_turn(1.0));
		assert_eq!(native_frame.get_next_frame_instant(), start_instant + Duration::from_secs(1));
		assert!(!native_frame.take_frame_turn(1.0));
		let late_instant = Instant::now() - Duration::from_millis(500);
		native_frame.next_frame_instant = late_instant;
		assert!(native_frame.take_frame_turn(100.0));
		assert!(native_frame.get_next_frame_instant() > late_instant + Duration::from_millis(500));
	}
}
