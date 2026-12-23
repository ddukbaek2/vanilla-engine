//==============================================================================
//! 바깥 갈래 시험. (cfg vanilla_external_platform, 창 없이 도는 가짜 플랫폼)
//! - 가짜 플랫폼은 창 없는 CGL 컨텍스트의 오프스크린 프레임버퍼(RGBA8, 깊이 24, 스텐실 8)를 화면으로 주고, 프레임마다 적어 둔 대본대로 사건을 낸다.
//!   0 번 프레임버퍼가 화면이 아닌 기기가 GL 함수 셋을 감싸 0 번을 돌리는 본보기이기도 하다. (offscreenscreen 모듈)
//! - 대본: 키, 마우스, 손가락, 휠, 포커스, 가려짐, 멈춤과 이어 하기, 화면 바뀜, 끝내기가 온 차례대로 게임에 닿는다. 두 번 돌려 기록과 화면이 바이트까지 같다.
//! - 크기: 캔버스 비 상한과 렌더 배율 상한이 걸린 화면을 가운데에 늘여 내고, 입력 좌표가 캔버스에 맞는다.
//! - 남기기: preserve_drawing_buffer 면 그리지 않은 프레임에 앞 그림이 남는다.
//! - 빠르기: 최대 FPS 를 엔진이 맞춘다.
//! - 실패: 플랫폼을 끼우지 않았거나 화면을 만들지 못하면 run 이 까닭과 함께 Err 로 끝난다.
//! - 엔진은 프로세스에 하나라 시나리오마다 자기 자신을 자식 프로세스로 띄운다. (환경 변수 EXTERNAL_PLATFORM_SCENARIO)
//! - 실행: cargo test --test externalplatform --config 'build.rustflags=["--cfg","vanilla_external_platform"]' --target-dir <따로 둔 폴더>
//!   cfg 를 주지 않은 빌드와 맥이 아닌 운영체제에서는 빈 main 이다. (CGL 이 맥에만 있다)
//==============================================================================
#[cfg(not(all(vanilla_external_platform, target_os = "macos")))]
fn main() {
}

#[cfg(all(vanilla_external_platform, target_os = "macos"))]
fn main() {
	externalplatformtest::run();
}

/// 창 없는 화면. (CGL 컨텍스트와 오프스크린 프레임버퍼, 엔진에 주는 함수 주소)
#[cfg(all(vanilla_external_platform, target_os = "macos"))]
mod offscreenscreen {
	use std::ffi::{c_char, c_int, c_void, CStr};
	use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

	#[link(name = "OpenGL", kind = "framework")]
	extern "C" {
		fn CGLChoosePixelFormat(attributes: *const c_int, pixel_format: *mut *mut c_void, pixel_format_count: *mut c_int) -> c_int;
		fn CGLCreateContext(pixel_format: *mut c_void, share_context: *mut c_void, context: *mut *mut c_void) -> c_int;
		fn CGLSetCurrentContext(context: *mut c_void) -> c_int;
		fn glGenFramebuffers(count: c_int, names: *mut u32);
		fn glGenRenderbuffers(count: c_int, names: *mut u32);
		fn glBindRenderbuffer(target: u32, name: u32);
		fn glRenderbufferStorage(target: u32, internal_format: u32, width: c_int, height: c_int);
		fn glFramebufferRenderbuffer(target: u32, attachment: u32, renderbuffer_target: u32, renderbuffer: u32);
		fn glCheckFramebufferStatus(target: u32) -> u32;
		fn glReadPixels(x: c_int, y: c_int, width: c_int, height: c_int, format: u32, component_type: u32, pixels: *mut c_void);
		fn glGetError() -> u32;
	}

	extern "C" {
		fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
	}

	/// dlsym 의 RTLD_DEFAULT. (맥)
	const RUNTIME_LIBRARY_DEFAULT: isize = -2;
	/// CGL 픽셀 형식: 가속 73, 화면 없는 렌더러 허락 96, 프로필 99 = GL 4 코어 0x4100, 색 8 = 24 비트.
	const PIXEL_FORMAT_ATTRIBUTES: [c_int; 7] = [73, 96, 99, 0x4100, 8, 24, 0];

	/// 0 번 프레임버퍼 자리의 오프스크린 프레임버퍼.
	static SCREEN_FRAMEBUFFER: AtomicU32 = AtomicU32::new(0);
	/// 감싼 GL 함수 셋의 진짜 주소.
	static BIND_FRAMEBUFFER_ADDRESS: AtomicUsize = AtomicUsize::new(0);
	static GET_INTEGER_ADDRESS: AtomicUsize = AtomicUsize::new(0);
	static GET_ATTACHMENT_PARAMETER_ADDRESS: AtomicUsize = AtomicUsize::new(0);

	//==============================================================================
	/// GL 함수 주소 찾기.
	//==============================================================================
	fn find_symbol(name: &CStr) -> *const c_void {
		unsafe {
			dlsym(RUNTIME_LIBRARY_DEFAULT as *mut c_void, name.as_ptr()) as *const c_void
		}
	}

	//==============================================================================
	/// glBindFramebuffer. (0 번을 오프스크린으로 돌린다)
	//==============================================================================
	extern "C" fn bind_framebuffer(target: u32, framebuffer: u32) {
		let original_function: extern "C" fn(u32, u32) = unsafe { std::mem::transmute(BIND_FRAMEBUFFER_ADDRESS.load(Ordering::Relaxed)) };
		if framebuffer == 0 {
			original_function(target, SCREEN_FRAMEBUFFER.load(Ordering::Relaxed));
		}
		else {
			original_function(target, framebuffer);
		}
	}

	//==============================================================================
	/// glGetIntegerv. (묶인 프레임버퍼를 물었을 때 오프스크린이면 0 이라고 답한다)
	//==============================================================================
	extern "C" fn get_integer(parameter: u32, value: *mut c_int) {
		let original_function: extern "C" fn(u32, *mut c_int) = unsafe { std::mem::transmute(GET_INTEGER_ADDRESS.load(Ordering::Relaxed)) };
		original_function(parameter, value);
		let is_framebuffer_binding = parameter == glow::DRAW_FRAMEBUFFER_BINDING || parameter == glow::READ_FRAMEBUFFER_BINDING;
		unsafe {
			if is_framebuffer_binding && *value as u32 == SCREEN_FRAMEBUFFER.load(Ordering::Relaxed) {
				*value = 0;
			}
		}
	}

	//==============================================================================
	/// glGetFramebufferAttachmentParameteriv. (기본 프레임버퍼의 붙임 이름을 오프스크린의 붙임 이름으로 바꾼다)
	//==============================================================================
	extern "C" fn get_attachment_parameter(target: u32, attachment: u32, parameter: u32, value: *mut c_int) {
		let original_function: extern "C" fn(u32, u32, u32, *mut c_int) = unsafe { std::mem::transmute(GET_ATTACHMENT_PARAMETER_ADDRESS.load(Ordering::Relaxed)) };
		let screen_attachment = match attachment {
			glow::BACK_LEFT | glow::BACK => {
				glow::COLOR_ATTACHMENT0
			}
			glow::DEPTH => {
				glow::DEPTH_ATTACHMENT
			}
			glow::STENCIL => {
				glow::STENCIL_ATTACHMENT
			}
			_ => {
				attachment
			}
		};
		original_function(target, screen_attachment, parameter, value);
	}

	/// 창 없는 화면.
	#[derive(Default)]
	pub struct OffscreenScreen {
		color_renderbuffer: u32,
		depth_renderbuffer: u32,
	}

	impl OffscreenScreen {
		//==============================================================================
		/// 컨텍스트와 프레임버퍼를 지어 이 스레드에 걸기.
		//==============================================================================
		pub fn create(&mut self, width: u32, height: u32) -> Result<(), String> {
			unsafe {
				let mut pixel_format = std::ptr::null_mut();
				let mut pixel_format_count = 0;
				let mut context = std::ptr::null_mut();
				if CGLChoosePixelFormat(PIXEL_FORMAT_ATTRIBUTES.as_ptr(), &mut pixel_format, &mut pixel_format_count) != 0 {
					return Err(String::from("CGLChoosePixelFormat"));
				}
				if CGLCreateContext(pixel_format, std::ptr::null_mut(), &mut context) != 0 || CGLSetCurrentContext(context) != 0 {
					return Err(String::from("CGLCreateContext"));
				}
				BIND_FRAMEBUFFER_ADDRESS.store(find_symbol(c"glBindFramebuffer") as usize, Ordering::Relaxed);
				GET_INTEGER_ADDRESS.store(find_symbol(c"glGetIntegerv") as usize, Ordering::Relaxed);
				GET_ATTACHMENT_PARAMETER_ADDRESS.store(find_symbol(c"glGetFramebufferAttachmentParameteriv") as usize, Ordering::Relaxed);
				let mut framebuffer = 0;
				glGenFramebuffers(1, &mut framebuffer);
				SCREEN_FRAMEBUFFER.store(framebuffer, Ordering::Relaxed);
				glGenRenderbuffers(1, &mut self.color_renderbuffer);
				glGenRenderbuffers(1, &mut self.depth_renderbuffer);
				self.resize(width, height);
				bind_framebuffer(glow::FRAMEBUFFER, 0);
				glFramebufferRenderbuffer(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::RENDERBUFFER, self.color_renderbuffer);
				glFramebufferRenderbuffer(glow::FRAMEBUFFER, glow::DEPTH_STENCIL_ATTACHMENT, glow::RENDERBUFFER, self.depth_renderbuffer);
				let framebuffer_status = glCheckFramebufferStatus(glow::FRAMEBUFFER);
				if framebuffer_status != glow::FRAMEBUFFER_COMPLETE {
					return Err(format!("glCheckFramebufferStatus {:#x}", framebuffer_status));
				}
			}
			Ok(())
		}

		//==============================================================================
		/// 화면 크기 바꾸기. (엔진이 묶어 둔 렌더버퍼는 되돌린다)
		//==============================================================================
		pub fn resize(&self, width: u32, height: u32) {
			let mut previous_renderbuffer = 0;
			get_integer(glow::RENDERBUFFER_BINDING, &mut previous_renderbuffer);
			unsafe {
				glBindRenderbuffer(glow::RENDERBUFFER, self.color_renderbuffer);
				glRenderbufferStorage(glow::RENDERBUFFER, glow::RGBA8, width as c_int, height as c_int);
				glBindRenderbuffer(glow::RENDERBUFFER, self.depth_renderbuffer);
				glRenderbufferStorage(glow::RENDERBUFFER, glow::DEPTH24_STENCIL8, width as c_int, height as c_int);
				glBindRenderbuffer(glow::RENDERBUFFER, previous_renderbuffer as u32);
			}
		}

		//==============================================================================
		/// 엔진에 줄 함수 찾개. (감싼 셋만 바꿔 준다)
		//==============================================================================
		pub fn find_function(name: &CStr) -> *const c_void {
			match name.to_bytes() {
				b"glBindFramebuffer" => {
					bind_framebuffer as *const c_void
				}
				b"glGetIntegerv" => {
					get_integer as *const c_void
				}
				b"glGetFramebufferAttachmentParameteriv" => {
					get_attachment_parameter as *const c_void
				}
				_ => {
					find_symbol(name)
				}
			}
		}

		//==============================================================================
		/// 화면의 화소 읽기. (RGBA8, 아래 줄부터. 엔진이 묶어 둔 읽기 프레임버퍼는 되돌린다)
		//==============================================================================
		pub fn read_pixels(&self, width: u32, height: u32) -> Vec<u8> {
			let mut pixels = vec![0u8; (width * height * 4) as usize];
			let mut previous_framebuffer = 0;
			get_integer(glow::READ_FRAMEBUFFER_BINDING, &mut previous_framebuffer);
			bind_framebuffer(glow::READ_FRAMEBUFFER, 0);
			unsafe {
				glReadPixels(0, 0, width as c_int, height as c_int, glow::RGBA, glow::UNSIGNED_BYTE, pixels.as_mut_ptr().cast());
			}
			bind_framebuffer(glow::READ_FRAMEBUFFER, previous_framebuffer as u32);
			pixels
		}

		//==============================================================================
		/// 쌓인 GL 오류 하나 꺼내기. (없으면 0)
		//==============================================================================
		pub fn take_error(&self) -> u32 {
			unsafe {
				glGetError()
			}
		}
	}
}

/// 가짜 플랫폼과 시나리오.
#[cfg(all(vanilla_external_platform, target_os = "macos"))]
mod externalplatformtest {
	use crate::offscreenscreen::OffscreenScreen;
	use std::cell::RefCell;
	use std::collections::HashMap;
	use std::rc::Rc;
	use std::time::{Duration, Instant};
	use vanilla::{install_external_platform, Color, Engine, EngineConfiguration, ExternalPlatform, Graphic, InputManager, LocalTime, MouseButton, PageEvent, PageEventListener, PlatformEvent, PlatformGraphicSource, PlatformScreenRequest, PlatformScreenState, PlatformService, PlatformTouchPhase, Rect, Scene, SceneBase, Vector2, WindowMode};

	/// 자식 프로세스가 돌 시나리오의 이름을 넘기는 환경 변수.
	const SCENARIO_VARIABLE_NAME: &str = "EXTERNAL_PLATFORM_SCENARIO";
	/// 씬의 바탕색과 그 8 비트 값.
	const BACKGROUND_COLOR: [f64; 3] = [0.2, 0.4, 0.6];
	const BACKGROUND_PIXEL: [u8; 4] = [51, 102, 153, 255];
	const WHITE_PIXEL: [u8; 4] = [255, 255, 255, 255];
	const BLACK_PIXEL: [u8; 4] = [0, 0, 0, 255];

	/// 대본 한 줄이 하는 일.
	#[derive(Clone, Copy)]
	enum ScriptStep {
		/// 사건 내기.
		Event(PlatformEvent),
		/// 화면을 이 상태로 바꾸고 ScreenChanged 내기.
		Screen(PlatformScreenState),
	}

	/// 넘긴 화면 하나.
	struct PresentedFrame {
		width: u32,
		height: u32,
		pixels: Vec<u8>,
	}

	impl PresentedFrame {
		//==============================================================================
		/// 화소 읽기. (왼쪽 위가 원점)
		//==============================================================================
		fn read_pixel(&self, x: u32, y: u32) -> [u8; 4] {
			let index = (((self.height - 1 - y) * self.width + x) * 4) as usize;
			[self.pixels[index], self.pixels[index + 1], self.pixels[index + 2], self.pixels[index + 3]]
		}

		//==============================================================================
		/// 화소 전체의 해시. (FNV-1a 64 비트)
		//==============================================================================
		fn calculate_hash(&self) -> u64 {
			self.pixels.iter().fold(0xcbf29ce484222325, |hash, byte| (hash ^ *byte as u64).wrapping_mul(0x100000001b3))
		}
	}

	/// 플랫폼, 씬, 시나리오가 나눠 보는 것.
	#[derive(Default)]
	struct TestState {
		/// 씬이 불려 온 뒤의 프레임 번호. (대본이 세는 번호, 그 앞은 0)
		script_frame: u32,
		/// 씬의 initialize 가 불렸는지.
		is_scene_ready: bool,
		/// 일어난 차례대로의 기록.
		log: Vec<String>,
		/// 대본의 프레임마다 넘긴 때.
		presented_instant_list: Vec<Instant>,
		/// 떠 둔 화면.
		presented_frame_table: HashMap<u32, PresentedFrame>,
		/// create_screen 이 불린 수.
		create_screen_count: u32,
	}

	type SharedTestState = Rc<RefCell<TestState>>;

	/// 대본대로 도는 가짜 플랫폼.
	struct FakePlatform {
		test_state: SharedTestState,
		offscreen_screen: OffscreenScreen,
		screen_state: PlatformScreenState,
		script: Vec<(u32, ScriptStep)>,
		/// 화면을 떠 둘 프레임.
		read_frame_list: Vec<u32>,
		/// 화면 만들기를 실패시킬지.
		is_screen_broken: bool,
	}

	impl ExternalPlatform for FakePlatform {
		//==============================================================================
		/// 이름.
		//==============================================================================
		fn get_name(&self) -> &str {
			"fake"
		}

		//==============================================================================
		/// 창 없는 화면 짓기.
		//==============================================================================
		fn create_screen(&mut self, screen_request: &PlatformScreenRequest) -> Result<PlatformGraphicSource, String> {
			let mut test_state = self.test_state.borrow_mut();
			test_state.create_screen_count += 1;
			test_state.log.push(format!("platform create_screen {} {}x{} samples {} sync {}", screen_request.title, screen_request.preferred_width, screen_request.preferred_height, screen_request.sample_count, screen_request.use_vertical_sync));
			drop(test_state);
			if self.is_screen_broken {
				return Err(String::from("broken screen"));
			}
			self.offscreen_screen.create(self.screen_state.width, self.screen_state.height)?;
			Ok(PlatformGraphicSource::OpenGl(Box::new(OffscreenScreen::find_function)))
		}

		//==============================================================================
		/// 화면의 지금 상태.
		//==============================================================================
		fn read_screen_state(&self) -> PlatformScreenState {
			self.screen_state
		}

		//==============================================================================
		/// 이번 프레임의 대본대로 사건 내기. (씬이 불려 온 뒤부터 센다)
		//==============================================================================
		fn poll_events(&mut self, event_list: &mut Vec<PlatformEvent>) {
			assert!(event_list.is_empty());
			let mut test_state = self.test_state.borrow_mut();
			if !test_state.is_scene_ready {
				return;
			}
			test_state.script_frame += 1;
			for (frame_number, script_step) in self.script.iter() {
				if *frame_number != test_state.script_frame {
					continue;
				}
				match script_step {
					ScriptStep::Event(platform_event) => {
						event_list.push(*platform_event);
					}
					ScriptStep::Screen(screen_state) => {
						self.screen_state = *screen_state;
						self.offscreen_screen.resize(screen_state.width, screen_state.height);
						event_list.push(PlatformEvent::ScreenChanged);
					}
				}
			}
		}

		//==============================================================================
		/// 화면 넘기기. (떠 두기로 한 프레임이면 화소를 읽는다)
		//==============================================================================
		fn present_screen(&mut self) -> Result<(), String> {
			let mut test_state = self.test_state.borrow_mut();
			let script_frame = test_state.script_frame;
			if script_frame == 0 {
				return Ok(());
			}
			assert_eq!(self.offscreen_screen.take_error(), 0, "GL 오류 (프레임 {})", script_frame);
			test_state.presented_instant_list.push(Instant::now());
			if self.read_frame_list.contains(&script_frame) {
				let presented_frame = PresentedFrame {
					width: self.screen_state.width,
					height: self.screen_state.height,
					pixels: self.offscreen_screen.read_pixels(self.screen_state.width, self.screen_state.height),
				};
				test_state.log.push(format!("present {} {}x{} {:016x}", script_frame, presented_frame.width, presented_frame.height, presented_frame.calculate_hash()));
				test_state.presented_frame_table.insert(script_frame, presented_frame);
			}
			Ok(())
		}

		//==============================================================================
		/// 멈췄다 이어 하기.
		//==============================================================================
		fn complete_suspend(&mut self) {
			self.test_state.borrow_mut().log.push(String::from("platform complete_suspend"));
		}

		//==============================================================================
		/// 끝.
		//==============================================================================
		fn shutdown(&mut self) {
			self.test_state.borrow_mut().log.push(String::from("platform shutdown"));
		}

		//==============================================================================
		/// 현지 시각. (받은 초가 지금과 가까운지 보고 정해 둔 시각을 준다)
		//==============================================================================
		fn read_local_time(&self, epoch_seconds: i64) -> Option<LocalTime> {
			let now_seconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
			assert!((epoch_seconds - now_seconds - 3600).abs() <= 1);
			Some(LocalTime { year: 2030, month: 1, day: 2, hour: 3, minute: 4, second: 5, weekday: 3 })
		}

		//==============================================================================
		/// 주소 열기. (열지 않고 기록만 한다)
		//==============================================================================
		fn open_url(&mut self, url: &str) -> bool {
			self.test_state.borrow_mut().log.push(format!("platform open_url {}", url));
			true
		}
	}

	/// 끝나는 차례를 보는 플랫폼 서비스.
	struct FakePlatformService {
		test_state: SharedTestState,
	}

	impl PlatformService for FakePlatformService {
		//==============================================================================
		/// 이름.
		//==============================================================================
		fn get_name(&self) -> &str {
			"fake"
		}

		//==============================================================================
		/// 끝.
		//==============================================================================
		fn shutdown(&mut self) {
			self.test_state.borrow_mut().log.push(String::from("service shutdown"));
		}
	}

	/// 알려진 색으로 캔버스를 칠하고 입력을 기록하는 씬.
	struct TestScene {
		scene_base: SceneBase,
		test_state: SharedTestState,
		/// 그리는 마지막 프레임. (그 뒤로는 아무것도 그리지 않는다)
		last_drawn_frame: u32,
	}

	impl Scene for TestScene {
		//==============================================================================
		/// 씬 공통 상태.
		//==============================================================================
		fn get_scene_base(&self) -> &SceneBase {
			&self.scene_base
		}

		//==============================================================================
		/// 씬 공통 상태. (변경용)
		//==============================================================================
		fn get_scene_base_mut(&mut self) -> &mut SceneBase {
			&mut self.scene_base
		}

		//==============================================================================
		/// 불려 옴. (대본이 여기부터 센다)
		//==============================================================================
		fn initialize(&mut self, _engine: &Engine) {
			self.test_state.borrow_mut().is_scene_ready = true;
		}

		//==============================================================================
		/// 이번 프레임에 온 입력 기록.
		//==============================================================================
		fn tick(&mut self, _time_delta: f64) {
			let mut test_state = self.test_state.borrow_mut();
			let input_text = describe_input(&Engine::get_engine().unwrap().get_input_manager());
			if !input_text.is_empty() {
				let script_frame = test_state.script_frame;
				test_state.log.push(format!("tick {}{}", script_frame, input_text));
			}
		}

		//==============================================================================
		/// 바탕색과 흰 네모, 프레임마다 옮겨 가는 비치는 둥근 네모. (캔버스 논리 좌표)
		//==============================================================================
		fn pre_draw(&mut self, graphic: &mut Graphic) {
			let script_frame = self.test_state.borrow().script_frame;
			if script_frame > self.last_drawn_frame {
				return;
			}
			let engine = Engine::get_engine().unwrap();
			let view_manager = engine.get_view_manager();
			let canvas_native_size = view_manager.get_canvas_native_size();
			view_manager.apply_canvas_native_rect(graphic);
			graphic.set_fill_color(Color::create(BACKGROUND_COLOR[0], BACKGROUND_COLOR[1], BACKGROUND_COLOR[2], 1.0));
			graphic.draw_rect(Rect::create(0.0, 0.0, canvas_native_size.x, canvas_native_size.y));
			graphic.set_fill_color(Color::create(1.0, 1.0, 1.0, 1.0));
			graphic.draw_rect(Rect::create(10.0, 10.0, 20.0, 20.0));
			graphic.set_fill_color(Color::create(1.0, 0.5, 0.1, 0.6));
			graphic.draw_round_rect(Rect::create(60.0 + script_frame as f64, 100.0, 120.0, 80.0), 24.0);
			view_manager.apply_view_rect(graphic);
		}

		//==============================================================================
		/// 화면 크기가 바뀜.
		//==============================================================================
		fn resize(&mut self, canvas_native_size: Vector2) {
			self.test_state.borrow_mut().log.push(format!("scene resize {} {}", canvas_native_size.x, canvas_native_size.y));
		}

		//==============================================================================
		/// 다시 보임.
		//==============================================================================
		fn on_page_visibility_restored(&mut self) {
			self.test_state.borrow_mut().log.push(String::from("scene on_page_visibility_restored"));
		}

		//==============================================================================
		/// 멈췄다 돌아옴.
		//==============================================================================
		fn on_page_process_restored(&mut self) {
			self.test_state.borrow_mut().log.push(String::from("scene on_page_process_restored"));
		}
	}

	//==============================================================================
	/// 이번 프레임의 입력을 글로. (온 것만, 없으면 빈 글)
	//==============================================================================
	fn describe_input(input_manager: &InputManager) -> String {
		let mut input_text = String::new();
		for key in ["KeyA", "KeyB"] {
			if input_manager.is_key_just_pressed(key) {
				input_text.push_str(&format!(" +{}", key));
			}
			if input_manager.is_key_just_released(key) {
				input_text.push_str(&format!(" -{}", key));
			}
		}
		if input_manager.has_mouse_delta() {
			input_text.push_str(&format!(" delta {} {}", input_manager.get_mouse_delta_x(), input_manager.get_mouse_delta_y()));
		}
		if input_manager.has_wheel_delta() {
			input_text.push_str(&format!(" wheel {} {}", input_manager.get_wheel_delta_x(), input_manager.get_wheel_delta_y()));
		}
		if input_manager.is_touch_pressed() {
			input_text.push_str(" pressed");
		}
		if input_manager.is_touch_released() {
			input_text.push_str(" released");
		}
		if input_manager.is_touch_cancelled() {
			input_text.push_str(" cancelled");
		}
		if input_manager.is_touch_down() {
			input_text.push_str(" down");
		}
		if !input_text.is_empty() {
			let input_position = input_manager.get_canvas_native_input_position();
			input_text.push_str(&format!(" at {} {} {:?}", input_position.x, input_position.y, input_manager.get_last_input_device()));
		}
		input_text
	}

	//==============================================================================
	/// 시나리오가 끝난 뒤 볼 것.
	//==============================================================================
	struct ScenarioResult {
		run_result: Result<(), String>,
		test_state: SharedTestState,
	}

	impl ScenarioResult {
		//==============================================================================
		/// 넘긴 화면의 화소.
		//==============================================================================
		fn read_pixel(&self, script_frame: u32, x: u32, y: u32) -> [u8; 4] {
			self.test_state.borrow().presented_frame_table[&script_frame].read_pixel(x, y)
		}
	}

	//==============================================================================
	/// 가짜 플랫폼을 끼우고 엔진을 끝까지 돌리기.
	//==============================================================================
	fn run_scenario(screen_state: PlatformScreenState, script: Vec<(u32, ScriptStep)>, read_frame_list: Vec<u32>, last_drawn_frame: u32, is_screen_broken: bool, configure: impl FnOnce(&mut EngineConfiguration), prepare: impl FnOnce(&'static Engine, &SharedTestState)) -> ScenarioResult {
		let test_state: SharedTestState = Rc::new(RefCell::new(TestState::default()));
		install_external_platform(Box::new(FakePlatform {
			test_state: test_state.clone(),
			offscreen_screen: OffscreenScreen::default(),
			screen_state,
			script,
			read_frame_list,
			is_screen_broken,
		}));
		let mut engine_configuration = EngineConfiguration::new();
		engine_configuration.title = String::from("externalplatform");
		engine_configuration.antialias = false;
		configure(&mut engine_configuration);
		let engine = Engine::new(engine_configuration);
		prepare(engine, &test_state);
		let page_event_state = test_state.clone();
		let page_event_listener: PageEventListener = Rc::new(RefCell::new(move |page_event: PageEvent| {
			page_event_state.borrow_mut().log.push(format!("page {:?}", page_event));
		}));
		engine.add_page_event_listener(&page_event_listener);
		let run_result = engine.run(Box::new(TestScene { scene_base: SceneBase::new(), test_state: test_state.clone(), last_drawn_frame }));
		ScenarioResult {
			run_result,
			test_state,
		}
	}

	//==============================================================================
	/// 배율 1 의 화면 상태.
	//==============================================================================
	fn create_screen_state(width: u32, height: u32) -> PlatformScreenState {
		PlatformScreenState { width, height, ..PlatformScreenState::default() }
	}

	//==============================================================================
	/// 사건 하나의 대본 줄.
	//==============================================================================
	fn at(frame_number: u32, platform_event: PlatformEvent) -> (u32, ScriptStep) {
		(frame_number, ScriptStep::Event(platform_event))
	}

	//==============================================================================
	/// 대본 시나리오: 사건이 온 차례대로 게임에 닿고, 창이 없는 함수는 적힌 값을 준다. 기록은 표준 출력으로 낸다. (부모가 두 번 견준다)
	//==============================================================================
	fn run_script_scenario() {
		let script = vec![
			at(1, PlatformEvent::KeyChanged { code: "KeyA", is_pressed: true }),
			at(2, PlatformEvent::KeyChanged { code: "KeyA", is_pressed: false }),
			at(3, PlatformEvent::MouseMoved { x: 320.0, y: 180.0 }),
			at(3, PlatformEvent::MouseDelta { x: 4.0, y: -2.0 }),
			at(4, PlatformEvent::MouseButtonChanged { button: MouseButton::Left, is_pressed: true }),
			at(5, PlatformEvent::MouseButtonChanged { button: MouseButton::Left, is_pressed: false }),
			at(6, PlatformEvent::MouseWheel { x: 0.0, y: 40.0 }),
			at(7, PlatformEvent::TouchChanged { identifier: 7, phase: PlatformTouchPhase::Started, x: 100.0, y: 50.0 }),
			at(8, PlatformEvent::TouchChanged { identifier: 7, phase: PlatformTouchPhase::Moved, x: 110.0, y: 60.0 }),
			at(9, PlatformEvent::TouchChanged { identifier: 7, phase: PlatformTouchPhase::Ended, x: 120.0, y: 70.0 }),
			at(10, PlatformEvent::KeyChanged { code: "KeyB", is_pressed: true }),
			at(11, PlatformEvent::FocusChanged { is_focused: false }),
			at(12, PlatformEvent::FocusChanged { is_focused: true }),
			at(13, PlatformEvent::VisibilityChanged { is_visible: false }),
			at(14, PlatformEvent::VisibilityChanged { is_visible: false }),
			at(15, PlatformEvent::VisibilityChanged { is_visible: true }),
			at(16, PlatformEvent::SuspendRequested),
			(17, ScriptStep::Screen(PlatformScreenState { width: 1280, height: 720, scale_factor: 2.0, safe_area_insets: [1.0, 2.0, 3.0, 4.0], is_touch_first: true })),
			at(18, PlatformEvent::VisibilityChanged { is_visible: false }),
			at(18, PlatformEvent::SuspendRequested),
			at(20, PlatformEvent::ExitRequested),
		];
		let scenario_result = run_scenario(create_screen_state(640, 360), script, vec![1, 12, 19], u32::MAX, false, |engine_configuration| {
			engine_configuration.window_size = Vector2::create(640.0, 360.0);
		}, |engine, test_state| {
			assert!(engine.get_graphic().is_some(), "Engine::new 뒤에 그래픽이 없다");
			assert_eq!(engine.get_window_mode(), WindowMode::Fullscreen);
			assert_eq!(engine.read_monitor_size(), Some((640, 360)));
			assert!(!engine.set_window_size(320, 180));
			engine.set_pointer_locked(true);
			assert!(!engine.is_pointer_locked());
			assert!(!engine.is_coarse_pointer());
			engine.write_clipboard_text("vanilla");
			assert_eq!(engine.read_clipboard_text(), None);
			assert_eq!(engine.read_local_time(60.0).year, 2030);
			assert!(engine.open_url("https://vanillapunch.com"));
			assert!(!engine.open_url("file:///etc/hosts"));
			engine.set_platform_service(Box::new(FakePlatformService { test_state: test_state.clone() })).unwrap();
		});
		assert_eq!(scenario_result.run_result, Ok(()));
		let engine = Engine::get_engine().unwrap();
		assert_eq!(engine.read_monitor_size(), Some((1280, 720)));
		assert!(engine.is_coarse_pointer());
		assert_eq!(vanilla::platform::read_safe_area_insets(), [1.0, 2.0, 3.0, 4.0]);
		assert!(engine.with_platform_service(|service| service.get_name().to_string()).is_none(), "플랫폼 서비스를 끝내지 않았다");
		// 배율 2 로 커진 화면은 같은 캔버스 자리를 두 배로 그린다.
		for (script_frame, scale) in [(1, 1), (12, 1), (19, 2)] {
			assert_eq!(scenario_result.read_pixel(script_frame, 5 * scale, 5 * scale), BACKGROUND_PIXEL);
			assert_eq!(scenario_result.read_pixel(script_frame, 20 * scale, 20 * scale), WHITE_PIXEL);
			assert_eq!(scenario_result.read_pixel(script_frame, 635 * scale, 355 * scale), BACKGROUND_PIXEL);
		}
		let test_state = scenario_result.test_state.borrow();
		assert_eq!(test_state.create_screen_count, 1);
		let event_log: Vec<&str> = test_state.log.iter().map(|line| line.as_str()).filter(|line| !line.starts_with("present ")).collect();
		let expected_event_log = [
			"platform create_screen externalplatform 640x360 samples 0 sync true",
			"platform open_url https://vanillapunch.com",
			"scene resize 640 360",
			"tick 1 +KeyA at 0 0 Keyboard",
			"tick 2 -KeyA at 0 0 Keyboard",
			"tick 3 delta 4 -2 at 320 180 Mouse",
			"page PointerDown",
			"tick 4 pressed down at 320 180 Mouse",
			"tick 5 released at 320 180 Mouse",
			"tick 6 wheel 0 40 at 320 180 Mouse",
			"page PointerDown",
			"tick 7 pressed down at 100 50 Touch",
			"tick 8 down at 110 60 Touch",
			"tick 9 released at 120 70 Touch",
			"tick 10 +KeyB at 120 70 Keyboard",
			"page Blurred",
			"tick 11 released at 120 70 Keyboard",
			"page Focused",
			"page Hidden",
			"page Visible",
			"scene on_page_visibility_restored",
			"page Hidden",
			"platform complete_suspend",
			"page Visible",
			"scene on_page_visibility_restored",
			"scene on_page_process_restored",
			"scene resize 640 360",
			"scene resize 640 360",
			"page Hidden",
			"platform complete_suspend",
			"page Visible",
			"scene on_page_visibility_restored",
			"scene on_page_process_restored",
			"scene resize 640 360",
			"service shutdown",
			"platform shutdown",
		];
		assert_eq!(event_log, expected_event_log);
		for line in test_state.log.iter() {
			println!("{}", line);
		}
	}

	//==============================================================================
	/// 크기 시나리오: 캔버스 비 상한 1 과 렌더 배율 상한 1 이 걸린 800x600(배율 2) 화면. 캔버스 300x300 을 가운데에 두 배로 늘이고 양옆은 검다.
	//==============================================================================
	fn run_scaled_scenario() {
		let script = vec![
			at(1, PlatformEvent::MouseMoved { x: 140.0, y: 40.0 }),
			at(1, PlatformEvent::MouseDelta { x: 8.0, y: -4.0 }),
			at(2, PlatformEvent::ExitRequested),
		];
		let screen_state = PlatformScreenState { width: 800, height: 600, scale_factor: 2.0, ..PlatformScreenState::default() };
		let scenario_result = run_scenario(screen_state, script, vec![1], u32::MAX, false, |engine_configuration| {
			engine_configuration.auto_resize_on_window_resize = true;
			engine_configuration.max_canvas_aspect_ratio = 1.0;
		}, |engine, _test_state| {
			engine.get_view_manager_mut().set_max_render_pixel_ratio(1.0);
		});
		assert_eq!(scenario_result.run_result, Ok(()));
		assert_eq!(Engine::get_engine().unwrap().get_view_manager().get_canvas_pixel_size(), Vector2::create(300.0, 300.0));
		assert_eq!(vanilla::platform::read_canvas_client_position(), Vector2::create(50.0, 0.0));
		for (x, y, expected_pixel) in [(50, 300, BLACK_PIXEL), (750, 300, BLACK_PIXEL), (110, 10, BACKGROUND_PIXEL), (690, 590, BACKGROUND_PIXEL), (140, 40, WHITE_PIXEL), (140, 80, BACKGROUND_PIXEL)] {
			assert_eq!(scenario_result.read_pixel(1, x, y), expected_pixel, "화소 {} {}", x, y);
		}
		let test_state = scenario_result.test_state.borrow();
		assert!(test_state.log.iter().any(|line| line == "scene resize 300 300"), "{:?}", test_state.log);
		assert!(test_state.log.iter().any(|line| line == "tick 1 delta 4 -2 at 20 20 Mouse"), "{:?}", test_state.log);
	}

	//==============================================================================
	/// 남기기 시나리오: 첫 프레임만 그려도 뒤 프레임에 그 그림이 바이트까지 남는다. (preserve_drawing_buffer)
	//==============================================================================
	fn run_preserved_scenario() {
		let scenario_result = run_scenario(create_screen_state(320, 180), vec![at(5, PlatformEvent::ExitRequested)], vec![1, 4], 1, false, |engine_configuration| {
			engine_configuration.preserve_drawing_buffer = true;
		}, |_engine, _test_state| {
		});
		assert_eq!(scenario_result.run_result, Ok(()));
		assert_eq!(scenario_result.read_pixel(4, 20, 20), WHITE_PIXEL);
		let test_state = scenario_result.test_state.borrow();
		assert_eq!(test_state.presented_frame_table[&4].pixels, test_state.presented_frame_table[&1].pixels);
	}

	//==============================================================================
	/// 빠르기 시나리오: 최대 FPS 50 이면 열한 프레임에 여덟 간격(160 밀리초)이 넘게 든다. (밀린 차례를 메우는 두 프레임까지는 바로 그린다)
	//==============================================================================
	fn run_frame_rate_scenario() {
		let scenario_result = run_scenario(create_screen_state(320, 180), vec![at(12, PlatformEvent::ExitRequested)], vec![], u32::MAX, false, |engine_configuration| {
			engine_configuration.maximum_frame_per_second = 50.0;
		}, |_engine, _test_state| {
		});
		assert_eq!(scenario_result.run_result, Ok(()));
		let test_state = scenario_result.test_state.borrow();
		assert_eq!(test_state.presented_instant_list.len(), 11);
		let elapsed = test_state.presented_instant_list[10].duration_since(test_state.presented_instant_list[0]);
		assert!(elapsed >= Duration::from_millis(155), "{:?}", elapsed);
	}

	//==============================================================================
	/// 실패 시나리오: 화면을 만들지 못하면 run 이 한 번 더 청하고, 그 까닭으로 끝나며, 플랫폼과 서비스는 끝낸다.
	//==============================================================================
	fn run_broken_scenario() {
		let scenario_result = run_scenario(create_screen_state(320, 180), vec![], vec![], u32::MAX, true, |_engine_configuration| {
		}, |engine, test_state| {
			assert!(engine.get_graphic().is_none());
			engine.set_platform_service(Box::new(FakePlatformService { test_state: test_state.clone() })).unwrap();
		});
		let error = scenario_result.run_result.clone().unwrap_err();
		assert!(error.contains("fake") && error.contains("broken screen"), "{}", error);
		let test_state = scenario_result.test_state.borrow();
		assert_eq!(test_state.create_screen_count, 2);
		assert_eq!(test_state.log[test_state.log.len() - 2..], ["service shutdown", "platform shutdown"]);
	}

	//==============================================================================
	/// 빈 시나리오: 플랫폼을 끼우지 않으면 run 이 끼우는 함수의 이름을 적은 Err 로 끝난다.
	//==============================================================================
	fn run_missing_scenario() {
		let engine = Engine::new(EngineConfiguration::new());
		assert!(engine.get_graphic().is_none());
		assert_eq!(engine.read_monitor_size(), None);
		assert!(!engine.open_url("https://vanillapunch.com"));
		let test_state: SharedTestState = Rc::new(RefCell::new(TestState::default()));
		let error = engine.run(Box::new(TestScene { scene_base: SceneBase::new(), test_state, last_drawn_frame: 0 })).unwrap_err();
		assert!(error.contains("install_external_platform"), "{}", error);
	}

	//==============================================================================
	/// 시나리오 하나를 자식 프로세스로 돌리기. (실패하면 멈춘다, 표준 출력을 돌려준다)
	//==============================================================================
	fn run_child(scenario_name: &str) -> String {
		let output = std::process::Command::new(std::env::current_exe().unwrap()).env(SCENARIO_VARIABLE_NAME, scenario_name).output().unwrap();
		let error_text = String::from_utf8_lossy(&output.stderr);
		assert!(output.status.success(), "시나리오 {} 실패 ({}):\n{}", scenario_name, output.status, error_text);
		println!("externalplatform {}: ok", scenario_name);
		String::from_utf8(output.stdout).unwrap()
	}

	//==============================================================================
	/// 시작. (환경 변수가 있으면 그 시나리오를, 없으면 모든 시나리오를 자식으로 돈다)
	//==============================================================================
	pub fn run() {
		let scenario_name = match std::env::var(SCENARIO_VARIABLE_NAME) {
			Ok(scenario_name) => {
				scenario_name
			}
			Err(_) => {
				let first_output = run_child("script");
				assert!(first_output.contains("present 19 1280x720"), "{}", first_output);
				assert_eq!(first_output, run_child("script"), "두 번 돌린 기록과 화면이 다르다");
				for scenario_name in ["scaled", "preserved", "framerate", "broken", "missing"] {
					run_child(scenario_name);
				}
				return;
			}
		};
		match scenario_name.as_str() {
			"script" => {
				run_script_scenario();
			}
			"scaled" => {
				run_scaled_scenario();
			}
			"preserved" => {
				run_preserved_scenario();
			}
			"framerate" => {
				run_frame_rate_scenario();
			}
			"broken" => {
				run_broken_scenario();
			}
			"missing" => {
				run_missing_scenario();
			}
			_ => {
				panic!("모르는 시나리오: {}", scenario_name);
			}
		}
	}
}
