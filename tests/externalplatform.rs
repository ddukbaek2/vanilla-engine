//==============================================================================
//! 바깥 갈래 시험. (cfg vanilla_external_platform, 창 없이 도는 가짜 플랫폼)
//! - 가짜 플랫폼은 창 없는 CGL 컨텍스트의 오프스크린 프레임버퍼(RGBA8, 깊이 24, 스텐실 8)를 화면으로 주고, 프레임마다 적어 둔 대본대로 사건을 낸다.
//!   0 번 프레임버퍼가 화면이 아닌 기기가 GL 함수 셋을 감싸 0 번을 돌리는 본보기이기도 하다. (offscreenscreen 모듈)
//! - 대본: 키, 마우스, 손가락, 휠, 포커스, 가려짐, 멈춤과 이어 하기, 화면 바뀜, 끝내기가 온 차례대로 게임에 닿는다. 두 번 돌려 기록과 화면이 바이트까지 같다.
//! - 크기: 캔버스 비 상한과 렌더 배율 상한이 걸린 화면을 가운데에 늘여 내고, 입력 좌표가 캔버스에 맞는다.
//! - 남기기: preserve_drawing_buffer 면 그리지 않은 프레임에 앞 그림이 남는다.
//! - 게임패드: 대본대로 붙고, 눌리고, 떨어지고, 떨림 부탁이 플랫폼에 닿는다.
//! - 소리: 플랫폼이 받은 손잡이로 비프가 들리고, 끝날 때 shutdown 앞에 stop_audio 가 불린다. (표본이 믹서와 같은지는 platform/audio/desktop.rs 의 시험이 본다)
//! - 글자: 게임이 넣은 글꼴로 한글, 영어, 아랍어가 그려지고, 올리지 않은 이름은 엔진 기본 글꼴(없으면 가장 먼저 올린 글꼴)로 그린다. 글꼴이 하나도 없으면 한 번 알리고 죽지 않는다.
//! - 언어: 끼운 플랫폼이 준 차례가 엔진의 시스템 언어다.
//! - 파일: 메모리에만 있는 애셋으로 그림, 글꼴, 글, 스트리밍 소리가 돌고, 애셋 소스가 센 읽기에 그것이 모두 든다. LocalStorage 는 플랫폼이 준 폴더에 쓰고, 폴더가 없으면 메모리에 둔다.
//! - 멈춤: Hidden, 소리 멈춤, complete_suspend, Visible, 두 복원 함수의 차례. 멈춘 동안 GL 부름과 소리가 없고, 멈춘 사이 720 에서 1080 으로 바뀐 화면에 맞춰 그린다. 사용자가 바뀌면 UserChanged 가 온다.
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

	/// 엔진이 부른 GL 함수의 수. (아래 감싼 것만 센다)
	pub static GL_CALL_COUNT: AtomicUsize = AtomicUsize::new(0);

	/// 부른 수를 세고 그대로 넘기는 GL 함수들. (프레임마다 부르는 것들)
	macro_rules! define_counted_functions {
		($(($name:ident, $symbol:literal, ($($argument:ident: $argument_type:ty),*))),* $(,)?) => {
			$(
				//==============================================================================
				/// 세고 넘기기.
				//==============================================================================
				extern "C" fn $name($($argument: $argument_type),*) {
					static ADDRESS: AtomicUsize = AtomicUsize::new(0);
					if ADDRESS.load(Ordering::Relaxed) == 0 {
						ADDRESS.store(find_symbol($symbol) as usize, Ordering::Relaxed);
					}
					GL_CALL_COUNT.fetch_add(1, Ordering::Relaxed);
					let original_function: extern "C" fn($($argument_type),*) = unsafe { std::mem::transmute(ADDRESS.load(Ordering::Relaxed)) };
					original_function($($argument),*);
				}
			)*

			//==============================================================================
			/// 세는 함수의 주소. (세지 않는 이름이면 None)
			//==============================================================================
			fn find_counted_function(name: &CStr) -> Option<*const c_void> {
				$(
					if name == $symbol {
						return Some($name as *const c_void);
					}
				)*
				None
			}
		};
	}

	define_counted_functions!(
		(use_program, c"glUseProgram", (program: u32)),
		(bind_texture, c"glBindTexture", (target: u32, texture: u32)),
		(bind_buffer, c"glBindBuffer", (target: u32, buffer: u32)),
		(bind_vertex_array, c"glBindVertexArray", (vertex_array: u32)),
		(viewport, c"glViewport", (x: c_int, y: c_int, width: c_int, height: c_int)),
		(clear, c"glClear", (mask: u32)),
		(draw_arrays, c"glDrawArrays", (mode: u32, first: c_int, count: c_int)),
		(draw_elements, c"glDrawElements", (mode: u32, count: c_int, index_type: u32, offset: *const c_void)),
	);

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
		GL_CALL_COUNT.fetch_add(1, Ordering::Relaxed);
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
					find_counted_function(name).unwrap_or_else(|| find_symbol(name))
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
	use crate::offscreenscreen::{OffscreenScreen, GL_CALL_COUNT};
	use std::cell::RefCell;
	use std::collections::HashMap;
	use std::io::{Cursor, Read, Seek, SeekFrom};
	use std::path::{Path, PathBuf};
	use std::rc::Rc;
	use std::sync::atomic::Ordering;
	use std::sync::{Arc, Mutex};
	use std::time::{Duration, Instant};
	use vanilla::{install_external_platform, AudioAsset, AudioLoadType, AudioPlayer, BeepPlayer, BeepWaveform, Color, Engine, EngineConfiguration, ExternalPlatform, FontAsset, Gamepad, GamepadAnalogStickCode, GamepadButton, GamepadButtonCode, Graphic, Image, InputManager, Localization, LocalStorage, LocalTime, MouseButton, PageEvent, PageEventListener, PlatformAssetFile, PlatformAssetSource, PlatformAudioRenderer, PlatformEvent, PlatformGraphicSource, PlatformScreenRequest, PlatformScreenState, PlatformService, PlatformTouchPhase, PlatformType, Rect, Scene, SceneBase, StandardAssetSource, TextAsset, TextBaseline, Vector2, WindowMode};

	/// 자식 프로세스가 돌 시나리오의 이름을 넘기는 환경 변수.
	const SCENARIO_VARIABLE_NAME: &str = "EXTERNAL_PLATFORM_SCENARIO";
	/// 씬의 바탕색과 그 8 비트 값.
	const BACKGROUND_COLOR: [f64; 3] = [0.2, 0.4, 0.6];
	const BACKGROUND_PIXEL: [u8; 4] = [51, 102, 153, 255];
	const WHITE_PIXEL: [u8; 4] = [255, 255, 255, 255];
	const BLACK_PIXEL: [u8; 4] = [0, 0, 0, 255];
	/// 가짜 소리 장치의 표본율과, 화면을 한 번 넘길 때 채우는 프레임 수.
	const AUDIO_SAMPLE_RATE: f64 = 44100.0;
	const AUDIO_FRAMES_PER_PRESENT: usize = 735;
	/// 게임이 넣는 글꼴. (한글, 영어와 아랍어. 시스템 글꼴로 찾지 않고 파일을 준다)
	const KOREAN_FONT_PATH: &str = "/System/Library/Fonts/AppleSDGothicNeo.ttc";
	const LATIN_FONT_PATH: &str = "/System/Library/Fonts/Supplemental/Arial.ttf";

	/// 대본 한 줄이 하는 일.
	enum ScriptStep {
		/// 사건 내기.
		Event(PlatformEvent),
		/// 화면을 이 상태로 바꾸고 ScreenChanged 내기.
		Screen(PlatformScreenState),
		/// 붙은 게임패드를 이 목록으로 바꾸기.
		Gamepads(Vec<Option<Gamepad>>),
		/// 다음에 멈춰 있는 동안 화면을 이 상태로 바꾸기. (사건은 내지 않는다)
		ScreenDuringSuspend(PlatformScreenState),
		/// 플랫폼 서비스의 사용자가 바뀜.
		UserChange,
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
		/// 가로줄 묶음의 화소. (위에서부터 센 줄, 그 줄들의 화소를 이어 붙인 것)
		//==============================================================================
		fn read_rows(&self, y: u32, row_count: u32) -> Vec<[u8; 4]> {
			(y..y + row_count).flat_map(|row| (0..self.width).map(move |x| (x, row))).map(|(x, row)| self.read_pixel(x, row)).collect()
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
		/// 씬이 지난 프레임에 본 게임패드 목록의 글.
		gamepad_text: String,
		/// 씬이 비프를 낼 프레임. (0 이면 내지 않는다)
		beep_frame: u32,
		/// 비프의 길이. (초, 0 이면 0.03)
		beep_seconds: f64,
		/// 멈춰 있는 동안 바뀔 화면.
		suspended_screen_state: Option<PlatformScreenState>,
		/// 플랫폼 서비스가 아직 꺼내지 않은 사용자 바뀜.
		is_user_changed: bool,
		/// 대본을 읽은 때의 GL 부름 수.
		polled_gl_call_count: usize,
		/// 씬이 그릴 글. (폰트 문자열, 글, 위 자리)
		text_line_list: Vec<(&'static str, &'static str, f64)>,
		/// 글마다 잰 너비.
		text_width_list: Vec<f64>,
		/// 씬이 (20, 60) 에 40x40 으로 그릴 그림.
		image: Option<Rc<Image>>,
		/// 플랫폼이 줄 애셋 소스. (없으면 표준 파일)
		asset_source: Option<Arc<MemoryAssetSource>>,
		/// 플랫폼이 줄 저장 폴더.
		storage_directory: Option<PathBuf>,
		/// 들고 있는 글꼴. (버리면 내린다)
		font_asset_list: Vec<FontAsset>,
	}

	type SharedTestState = Rc<RefCell<TestState>>;

	//==============================================================================
	/// 메모리에만 든 애셋. (부른 것을 센다)
	//==============================================================================
	#[derive(Default)]
	struct MemoryAssetSource {
		file_table: HashMap<PathBuf, Vec<u8>>,
		call_list: Mutex<Vec<String>>,
	}

	impl MemoryAssetSource {
		//==============================================================================
		/// 부른 이름 적기.
		//==============================================================================
		fn record(&self, call_name: &str, path: &Path) {
			self.call_list.lock().unwrap().push(format!("{} {}", call_name, path.display()));
		}

		//==============================================================================
		/// 부른 수.
		//==============================================================================
		fn count_calls(&self, call_text: &str) -> usize {
			self.call_list.lock().unwrap().iter().filter(|line| *line == call_text).count()
		}
	}

	impl PlatformAssetSource for MemoryAssetSource {
		//==============================================================================
		/// 있는지.
		//==============================================================================
		fn has_file(&self, path: &Path) -> bool {
			self.record("has", path);
			self.file_table.contains_key(path)
		}

		//==============================================================================
		/// 통째로 읽기.
		//==============================================================================
		fn read_file(&self, path: &Path) -> std::io::Result<Vec<u8>> {
			self.record("read", path);
			self.file_table.get(path).cloned().ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))
		}

		//==============================================================================
		/// 조금씩 읽을 파일 열기.
		//==============================================================================
		fn open_file(&self, path: &Path) -> std::io::Result<Box<dyn PlatformAssetFile>> {
			self.record("open", path);
			self.file_table.get(path).map(|bytes| Box::new(MemoryAssetFile(Cursor::new(bytes.clone()))) as Box<dyn PlatformAssetFile>).ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))
		}
	}

	//==============================================================================
	/// 메모리에 든 파일 하나.
	//==============================================================================
	struct MemoryAssetFile(Cursor<Vec<u8>>);

	impl Read for MemoryAssetFile {
		//==============================================================================
		/// 읽기.
		//==============================================================================
		fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
			self.0.read(buffer)
		}
	}

	impl Seek for MemoryAssetFile {
		//==============================================================================
		/// 자리 옮기기.
		//==============================================================================
		fn seek(&mut self, position: SeekFrom) -> std::io::Result<u64> {
			self.0.seek(position)
		}
	}

	impl PlatformAssetFile for MemoryAssetFile {
		//==============================================================================
		/// 길이.
		//==============================================================================
		fn get_byte_length(&self) -> Option<u64> {
			Some(self.0.get_ref().len() as u64)
		}
	}

	/// 대본대로 도는 가짜 플랫폼.
	struct FakePlatform {
		test_state: SharedTestState,
		offscreen_screen: OffscreenScreen,
		screen_state: PlatformScreenState,
		script: Vec<(u32, ScriptStep)>,
		/// 지금 붙은 게임패드.
		gamepad_list: Vec<Option<Gamepad>>,
		/// 엔진 믹서의 손잡이. (소리를 시작한 뒤)
		audio_renderer: Option<PlatformAudioRenderer>,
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
			test_state.polled_gl_call_count = GL_CALL_COUNT.load(Ordering::Relaxed);
			let script_frame = test_state.script_frame;
			for (frame_number, script_step) in self.script.iter() {
				if *frame_number != script_frame {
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
					ScriptStep::Gamepads(gamepad_list) => {
						self.gamepad_list = gamepad_list.clone();
					}
					ScriptStep::ScreenDuringSuspend(screen_state) => {
						test_state.suspended_screen_state = Some(*screen_state);
					}
					ScriptStep::UserChange => {
						test_state.is_user_changed = true;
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
			if let Some(audio_renderer) = &self.audio_renderer {
				// 소리 스레드 대신 프레임마다 정해진 만큼 채운다. (돌릴 때마다 같게)
				let mut output = vec![9.0f32; AUDIO_FRAMES_PER_PRESENT * 2];
				audio_renderer.render_interleaved(&mut output, 2);
				let peak = output.iter().fold(0.0f32, |peak, sample| peak.max(sample.abs()));
				test_state.log.push(format!("audio {} {}", script_frame, if peak > 0.05 { "sound" } else { "silence" }));
			}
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
			let mut test_state = self.test_state.borrow_mut();
			test_state.log.push(String::from("platform complete_suspend"));
			// 사건을 받은 뒤 여기까지 엔진은 그리지 않았다.
			assert_eq!(GL_CALL_COUNT.load(Ordering::Relaxed), test_state.polled_gl_call_count, "멈추기 앞에 GL 을 불렀다");
			if let Some(audio_renderer) = &self.audio_renderer {
				// 소리 스레드가 멈추기 전에 부르는 것들. 이미 그린 퀀텀(128 프레임)의 나머지 뒤로는 조용하다.
				let mut output = vec![9.0f32; AUDIO_FRAMES_PER_PRESENT * 2];
				audio_renderer.render_interleaved(&mut output, 2);
				let is_silent = output[128 * 2..].iter().all(|sample| *sample == 0.0);
				test_state.log.push(format!("audio suspended {}", if is_silent { "silence" } else { "sound" }));
			}
			if let Some(screen_state) = test_state.suspended_screen_state.take() {
				self.screen_state = screen_state;
				self.offscreen_screen.resize(screen_state.width, screen_state.height);
			}
		}

		//==============================================================================
		/// 끝.
		//==============================================================================
		fn shutdown(&mut self) {
			self.test_state.borrow_mut().log.push(String::from("platform shutdown"));
		}

		//==============================================================================
		/// 지금 붙은 게임패드.
		//==============================================================================
		fn read_gamepad_list(&mut self) -> Vec<Option<Gamepad>> {
			self.gamepad_list.clone()
		}

		//==============================================================================
		/// 소리 시작. (손잡이를 들어 두고, 표본은 화면을 넘길 때 채운다)
		//==============================================================================
		fn start_audio(&mut self, audio_renderer: PlatformAudioRenderer) -> Result<(), String> {
			audio_renderer.set_sample_rate(AUDIO_SAMPLE_RATE);
			self.audio_renderer = Some(audio_renderer);
			self.test_state.borrow_mut().log.push(String::from("platform start_audio"));
			Ok(())
		}

		//==============================================================================
		/// 소리 끝.
		//==============================================================================
		fn stop_audio(&mut self) {
			self.audio_renderer = None;
			self.test_state.borrow_mut().log.push(String::from("platform stop_audio"));
		}

		//==============================================================================
		/// 선호하는 언어.
		//==============================================================================
		fn read_language_tag_list(&self) -> Vec<String> {
			vec![String::from("ja-JP"), String::from("ko_KR.UTF-8"), String::from("en-US")]
		}

		//==============================================================================
		/// 애셋을 읽는 곳.
		//==============================================================================
		fn get_asset_source(&self) -> Arc<dyn PlatformAssetSource> {
			match &self.test_state.borrow().asset_source {
				Some(asset_source) => {
					asset_source.clone()
				}
				None => {
					Arc::new(StandardAssetSource)
				}
			}
		}

		//==============================================================================
		/// 저장 폴더.
		//==============================================================================
		fn get_storage_directory(&self) -> Option<PathBuf> {
			self.test_state.borrow().storage_directory.clone()
		}

		//==============================================================================
		/// 떨림 부탁 기록.
		//==============================================================================
		fn vibrate_gamepads(&mut self, strong_magnitude: f64, weak_magnitude: f64, duration_milliseconds: u32) {
			self.test_state.borrow_mut().log.push(format!("platform vibrate_gamepads {} {} {}", strong_magnitude, weak_magnitude, duration_milliseconds));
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
		/// 사용자가 바뀌었는지 꺼내기.
		//==============================================================================
		fn take_user_changed(&mut self) -> bool {
			std::mem::take(&mut self.test_state.borrow_mut().is_user_changed)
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
			self.tick_gamepads();
			self.tick_beep();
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
			if let Some(image) = self.test_state.borrow().image.clone() {
				graphic.draw_image(&image, Vector2::create(20.0, 60.0), Vector2::create(40.0, 40.0));
			}
			let text_line_list = self.test_state.borrow().text_line_list.clone();
			graphic.set_text_baseline(TextBaseline::Top);
			graphic.set_fill_color(Color::create(1.0, 1.0, 1.0, 1.0));
			let mut text_width_list = Vec::new();
			for (font_string, text, y) in text_line_list {
				graphic.set_font_string(font_string);
				text_width_list.push(graphic.measure_text(text).width);
				graphic.draw_fill_text(text, 20.0, y);
			}
			self.test_state.borrow_mut().text_width_list = text_width_list;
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

	impl TestScene {
		//==============================================================================
		/// 정해 둔 프레임에 비프 하나 내기. (0.03 초)
		//==============================================================================
		fn tick_beep(&mut self) {
			let test_state = self.test_state.borrow();
			if test_state.beep_frame == 0 || test_state.beep_frame != test_state.script_frame {
				return;
			}
			let beep_seconds = test_state.beep_seconds;
			drop(test_state);
			let engine = Engine::get_engine().unwrap();
			BeepPlayer::new(&engine.get_audio_manager(), 0.5).play_tone(880.0, if beep_seconds > 0.0 { beep_seconds } else { 0.03 }, BeepWaveform::Square, 0.0, 1.0);
		}

		//==============================================================================
		/// 게임패드 기록. (목록이 바뀐 프레임과 A 단추, 왼쪽 스틱이 움직인 프레임만) A 를 누르면 떤다.
		//==============================================================================
		fn tick_gamepads(&mut self) {
			let mut input_manager = Engine::get_engine().unwrap().get_input_manager_mut();
			let gamepad_manager = input_manager.get_gamepad_manager_mut();
			let script_frame = self.test_state.borrow().script_frame;
			let connected_gamepad_list = gamepad_manager.get_all_connected_gamepads();
			let gamepad_text = connected_gamepad_list.iter().map(|gamepad| format!("{}:{}", gamepad.index, gamepad.id)).collect::<Vec<String>>().join(", ");
			let mut line_list = Vec::new();
			if gamepad_text != self.test_state.borrow().gamepad_text {
				line_list.push(format!("gamepads {} [{}]", script_frame, gamepad_text));
				self.test_state.borrow_mut().gamepad_text = gamepad_text;
			}
			let mut is_vibration_wanted = false;
			for gamepad in connected_gamepad_list.iter() {
				let stick_x = gamepad_manager.get_axis_value(gamepad.index, GamepadAnalogStickCode::LEFT_X);
				if gamepad_manager.is_button_just_pressed(gamepad.index, GamepadButtonCode::A_CROSS) {
					line_list.push(format!("gamepad {} {} +A {}", script_frame, gamepad.index, stick_x));
					is_vibration_wanted = true;
				}
				if gamepad_manager.is_button_just_released(gamepad.index, GamepadButtonCode::A_CROSS) {
					line_list.push(format!("gamepad {} {} -A {}", script_frame, gamepad.index, stick_x));
				}
			}
			self.test_state.borrow_mut().log.extend(line_list);
			if is_vibration_wanted {
				gamepad_manager.vibrate(1.0, 0.5, 0.2);
			}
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
		run_scenario_with_state(TestState::default(), screen_state, script, read_frame_list, last_drawn_frame, is_screen_broken, configure, prepare)
	}

	//==============================================================================
	/// 처음 상태를 주고 가짜 플랫폼을 끼워 엔진을 끝까지 돌리기.
	//==============================================================================
	#[allow(clippy::too_many_arguments)]
	fn run_scenario_with_state(test_state: TestState, screen_state: PlatformScreenState, script: Vec<(u32, ScriptStep)>, read_frame_list: Vec<u32>, last_drawn_frame: u32, is_screen_broken: bool, configure: impl FnOnce(&mut EngineConfiguration), prepare: impl FnOnce(&'static Engine, &SharedTestState)) -> ScenarioResult {
		let test_state: SharedTestState = Rc::new(RefCell::new(test_state));
		install_external_platform(Box::new(FakePlatform {
			test_state: test_state.clone(),
			offscreen_screen: OffscreenScreen::default(),
			screen_state,
			script,
			gamepad_list: Vec::new(),
			audio_renderer: None,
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
			assert_eq!(engine.get_platform().get_platform_name(), PlatformType::Console);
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
		let event_log: Vec<&str> = test_state.log.iter().map(|line| line.as_str()).filter(|line| !line.starts_with("present ") && !line.starts_with("audio ")).collect();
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
			"platform start_audio",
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
			"platform stop_audio",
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
	/// 게임패드 시나리오: 둘째 자리에 붙고, A 와 스틱이 눌리고(떨림을 부탁한다), 첫 자리로 하나 더 붙고, 같은 자리의 패드가 바뀌고, 모두 떨어진다. 번호는 목록의 자리이고, 붙은 목록은 붙은 차례다.
	//==============================================================================
	fn run_gamepad_scenario() {
		let resting_gamepad = Gamepad::create(9, "Pad One");
		let mut pressed_gamepad = resting_gamepad.clone();
		pressed_gamepad.buttons[GamepadButtonCode::A_CROSS] = GamepadButton { pressed: true, value: 1.0 };
		pressed_gamepad.axes[GamepadAnalogStickCode::LEFT_X] = 0.5;
		let mut disconnected_gamepad = Gamepad::create(2, "Pad Four");
		disconnected_gamepad.connected = false;
		let script = vec![
			(2, ScriptStep::Gamepads(vec![None, Some(resting_gamepad.clone())])),
			(3, ScriptStep::Gamepads(vec![None, Some(pressed_gamepad)])),
			(5, ScriptStep::Gamepads(vec![None, Some(resting_gamepad.clone())])),
			(6, ScriptStep::Gamepads(vec![Some(Gamepad::create(0, "Pad Two")), Some(resting_gamepad), Some(disconnected_gamepad)])),
			(7, ScriptStep::Gamepads(vec![Some(Gamepad::create(0, "Pad Three"))])),
			(8, ScriptStep::Gamepads(Vec::new())),
			at(9, PlatformEvent::ExitRequested),
		];
		let scenario_result = run_scenario(create_screen_state(320, 180), script, vec![], u32::MAX, false, |_engine_configuration| {
		}, |_engine, _test_state| {
		});
		assert_eq!(scenario_result.run_result, Ok(()));
		let test_state = scenario_result.test_state.borrow();
		let gamepad_log: Vec<&str> = test_state.log.iter().map(|line| line.as_str()).filter(|line| line.contains("gamepad")).collect();
		assert_eq!(gamepad_log, [
			"gamepads 2 [1:Pad One]",
			"gamepad 3 1 +A 0.5",
			"platform vibrate_gamepads 1 0.5 200",
			"gamepad 5 1 -A 0",
			"gamepads 6 [1:Pad One, 0:Pad Two]",
			"gamepads 7 [0:Pad Three]",
			"gamepads 8 []",
		]);
		for line in test_state.log.iter() {
			println!("{}", line);
		}
	}

	//==============================================================================
	/// 소리 시나리오: 처음 소리를 낼 때 플랫폼이 시작하고, 표본율이 엔진에 닿고, 비프가 울렸다 그치고, 서비스 뒤 shutdown 앞에 끝난다.
	//==============================================================================
	fn run_audio_scenario() {
		let scenario_result = run_scenario(create_screen_state(320, 180), vec![at(8, PlatformEvent::ExitRequested)], vec![], u32::MAX, false, |_engine_configuration| {
		}, |engine, test_state| {
			test_state.borrow_mut().beep_frame = 2;
			engine.set_platform_service(Box::new(FakePlatformService { test_state: test_state.clone() })).unwrap();
		});
		assert_eq!(scenario_result.run_result, Ok(()));
		assert_eq!(Engine::get_engine().unwrap().get_audio_manager().get_audio_context().as_deref().map(|audio_context| audio_context.sample_rate()), Some(AUDIO_SAMPLE_RATE as f32));
		let test_state = scenario_result.test_state.borrow();
		let audio_log: Vec<&str> = test_state.log.iter().map(|line| line.as_str()).filter(|line| line.contains("audio") || line.contains("shutdown")).collect();
		assert_eq!(audio_log, [
			"platform start_audio",
			"audio 2 sound",
			"audio 3 sound",
			"audio 4 silence",
			"audio 5 silence",
			"audio 6 silence",
			"audio 7 silence",
			"service shutdown",
			"platform stop_audio",
			"platform shutdown",
		]);
	}

	//==============================================================================
	/// 글자 줄 하나가 그려졌는지. (바탕색이 아닌 화소가 넉넉하고 흰 화소가 있다)
	//==============================================================================
	fn assert_text_drawn(row_pixel_list: &[[u8; 4]], name: &str) {
		let ink_count = row_pixel_list.iter().filter(|pixel| **pixel != BACKGROUND_PIXEL).count();
		assert!(ink_count > 200, "{}: 잉크 화소 {}", name, ink_count);
		assert!(row_pixel_list.contains(&WHITE_PIXEL), "{}: 흰 화소가 없다", name);
	}

	//==============================================================================
	/// 글자 시나리오: 기본 글꼴(영어, 아랍어)과 올린 글꼴(한글). 올리지 않은 이름과 일반 이름은 기본 글꼴과 화소까지 같고, 올린 글꼴에 없는 아랍어도 기본 글꼴로 그린다. 언어는 플랫폼의 차례다.
	//==============================================================================
	fn run_text_scenario() {
		let scenario_result = run_scenario(create_screen_state(640, 480), vec![at(4, PlatformEvent::ExitRequested)], vec![3], u32::MAX, false, |engine_configuration| {
			engine_configuration.default_font_paths = vec![std::path::PathBuf::from(LATIN_FONT_PATH)];
		}, |engine, test_state| {
			let mut font_asset = FontAsset::new();
			font_asset.load_font(engine, "Korean", KOREAN_FONT_PATH);
			test_state.borrow_mut().font_asset_list.push(font_asset);
			test_state.borrow_mut().text_line_list = vec![
				("30px Korean", "한글 글자", 200.0),
				("30px default", "Hello World", 240.0),
				("30px NoSuchFont", "Hello World", 280.0),
				("30px sans-serif", "Hello World", 320.0),
				("30px default", "مرحبا", 360.0),
				("30px Korean", "مرحبا", 400.0),
			];
			assert_eq!(vanilla::platform::find_family_font_file("Arial", 400, false), None);
			assert_eq!(Localization::detect_language(&["ko", "en"], "en"), "ko");
		});
		assert_eq!(scenario_result.run_result, Ok(()));
		let test_state = scenario_result.test_state.borrow();
		assert!(test_state.text_width_list.iter().all(|width| *width > 40.0), "{:?}", test_state.text_width_list);
		let presented_frame = &test_state.presented_frame_table[&3];
		let row_pixel_table: Vec<Vec<[u8; 4]>> = [200, 240, 280, 320, 360, 400].iter().map(|y| presented_frame.read_rows(*y, 40)).collect();
		for (row_index, name) in ["한글", "영어", "올리지 않은 이름", "일반 이름", "아랍어", "올린 글꼴에 없는 아랍어"].iter().enumerate() {
			assert_text_drawn(&row_pixel_table[row_index], name);
		}
		assert!(row_pixel_table[1] == row_pixel_table[2] && row_pixel_table[1] == row_pixel_table[3], "올리지 않은 이름의 글이 기본 글꼴과 다르다");
		assert_eq!(test_state.text_width_list[4], test_state.text_width_list[5], "올린 글꼴에 없는 글자가 기본 글꼴과 다르다");
	}

	//==============================================================================
	/// 올린 글꼴 시나리오: 기본 글꼴 없이 둘을 올리면, 올리지 않은 이름은 먼저 올린 글꼴로 그린다.
	//==============================================================================
	fn run_registered_font_scenario() {
		let scenario_result = run_scenario(create_screen_state(640, 480), vec![at(4, PlatformEvent::ExitRequested)], vec![3], u32::MAX, false, |_engine_configuration| {
		}, |engine, test_state| {
			for (family, font_path) in [("First", LATIN_FONT_PATH), ("Second", KOREAN_FONT_PATH)] {
				let mut font_asset = FontAsset::new();
				font_asset.load_font(engine, family, font_path);
				test_state.borrow_mut().font_asset_list.push(font_asset);
			}
			test_state.borrow_mut().text_line_list = vec![("30px First", "Hello World", 240.0), ("30px NoSuchFont", "Hello World", 280.0), ("30px default", "Hello World", 320.0), ("30px Second", "Hello World", 360.0)];
		});
		assert_eq!(scenario_result.run_result, Ok(()));
		let test_state = scenario_result.test_state.borrow();
		let presented_frame = &test_state.presented_frame_table[&3];
		let row_pixel_table: Vec<Vec<[u8; 4]>> = [240, 280, 320, 360].iter().map(|y| presented_frame.read_rows(*y, 40)).collect();
		assert_text_drawn(&row_pixel_table[0], "먼저 올린 글꼴");
		assert!(row_pixel_table[0] == row_pixel_table[1] && row_pixel_table[0] == row_pixel_table[2], "올리지 않은 이름의 글이 먼저 올린 글꼴과 다르다");
		assert!(row_pixel_table[0] != row_pixel_table[3], "두 글꼴의 그림이 같다");
	}

	//==============================================================================
	/// 글꼴 없는 시나리오: 글은 너비 0 으로 아무것도 그리지 않고 끝까지 돈다. (알림이 한 번인지는 부모가 표준 오류로 본다)
	//==============================================================================
	fn run_fontless_scenario() {
		let scenario_result = run_scenario(create_screen_state(640, 480), vec![at(4, PlatformEvent::ExitRequested)], vec![3], u32::MAX, false, |_engine_configuration| {
		}, |_engine, test_state| {
			test_state.borrow_mut().text_line_list = vec![("30px default", "Hello World", 240.0), ("30px NoSuchFont", "한글", 280.0)];
		});
		assert_eq!(scenario_result.run_result, Ok(()));
		let test_state = scenario_result.test_state.borrow();
		assert_eq!(test_state.text_width_list, [0.0, 0.0]);
		assert!(test_state.presented_frame_table[&3].read_rows(240, 80).iter().all(|pixel| *pixel == BLACK_PIXEL || *pixel == BACKGROUND_PIXEL));
	}

	//==============================================================================
	/// 파일 시나리오: 디스크에 없는 자리의 애셋만으로 그림, 글꼴, 글, 스트리밍 소리가 돈다. (읽기는 모두 애셋 소스를 지난다)
	//==============================================================================
	fn run_asset_scenario() {
		let asset_directory = Path::new("/memory-only-assets");
		assert!(!asset_directory.exists());
		let repository_directory = Path::new(env!("CARGO_MANIFEST_DIR"));
		let file_table = HashMap::from([
			(asset_directory.join("icons.png"), std::fs::read(repository_directory.join("examples/assets/atlas/icons.png")).unwrap()),
			(asset_directory.join("font.ttf"), std::fs::read(LATIN_FONT_PATH).unwrap()),
			(asset_directory.join("hello.txt"), b"hello".to_vec()),
			(asset_directory.join("music.ogg"), std::fs::read(repository_directory.join("tests/assets/audio/vorbis_stereo.ogg")).unwrap()),
		]);
		let asset_source = Arc::new(MemoryAssetSource { file_table, call_list: Mutex::new(Vec::new()) });
		let audio_player_cell: Rc<RefCell<Option<AudioPlayer>>> = Rc::new(RefCell::new(None));
		let audio_player_slot = audio_player_cell.clone();
		let test_state = TestState { asset_source: Some(asset_source.clone()), ..TestState::default() };
		let scenario_result = run_scenario_with_state(test_state, create_screen_state(640, 480), vec![at(40, PlatformEvent::ExitRequested)], vec![3], u32::MAX, false, |engine_configuration| {
			engine_configuration.asset_directory_paths = vec![asset_directory.to_path_buf()];
			engine_configuration.default_font_paths = vec![asset_directory.join("font.ttf")];
			engine_configuration.maximum_frame_per_second = 60.0;
		}, |engine, test_state| {
			test_state.borrow_mut().image = Some(engine.load_image("icons.png").unwrap());
			assert!(engine.load_image("missing.png").is_err());
			test_state.borrow_mut().text_line_list = vec![("30px default", "Hello World", 240.0)];
			let mut text_asset = TextAsset::new();
			text_asset.load(engine, "hello.txt");
			assert_eq!(text_asset.get_text(), Some("hello"));
			let audio_asset = Rc::new(AudioAsset::new());
			audio_asset.set_load_type(AudioLoadType::Streaming);
			assert_eq!(audio_asset.load_from_asset(engine, "music.ogg").get_load_error(), None);
			assert!(audio_asset.is_streaming());
			let mut audio_player = AudioPlayer::new(&engine.get_audio_manager(), None);
			audio_player.set_audio_asset(audio_asset);
			audio_player.play(true);
			*audio_player_slot.borrow_mut() = Some(audio_player);
		});
		assert_eq!(scenario_result.run_result, Ok(()));
		drop(audio_player_cell);
		let test_state = scenario_result.test_state.borrow();
		let presented_frame = &test_state.presented_frame_table[&3];
		assert_text_drawn(&presented_frame.read_rows(240, 40), "애셋 소스의 글꼴");
		let image_ink_count = (62..98).flat_map(|y| (22..58).map(move |x| (x, y))).filter(|(x, y)| presented_frame.read_pixel(*x, *y) != BACKGROUND_PIXEL).count();
		assert!(image_ink_count > 100, "그림 화소 {}", image_ink_count);
		assert!(test_state.log.iter().any(|line| line.starts_with("audio ") && line.ends_with(" sound")), "스트리밍 소리가 나지 않았다");
		for (call_text, minimum_count) in [("has /memory-only-assets/icons.png", 1), ("read /memory-only-assets/icons.png", 1), ("has /memory-only-assets/font.ttf", 1), ("read /memory-only-assets/font.ttf", 1), ("read /memory-only-assets/hello.txt", 1), ("read /memory-only-assets/music.ogg", 1), ("open /memory-only-assets/music.ogg", 1)] {
			assert!(asset_source.count_calls(call_text) >= minimum_count, "{} 이 없다: {:?}", call_text, asset_source.call_list.lock().unwrap());
		}
	}

	//==============================================================================
	/// 저장 시나리오: 플랫폼이 준 폴더에 쓰고 다시 읽는다. 폴더를 주지 않으면 메모리에 두고 그렇다고 답한다.
	//==============================================================================
	fn run_storage_scenario() {
		let storage_directory = std::env::temp_dir().join(format!("externalplatform-{}", std::process::id()));
		let test_state = TestState { storage_directory: Some(storage_directory.clone()), ..TestState::default() };
		let scenario_result = run_scenario_with_state(test_state, create_screen_state(320, 180), vec![at(2, PlatformEvent::ExitRequested)], vec![], u32::MAX, false, |_engine_configuration| {
		}, |_engine, test_state| {
			assert_eq!(LocalStorage::get_storage_file_path(), Some(storage_directory.join("localstorage.json")));
			LocalStorage::set_string("name", "vanilla");
			assert!(!LocalStorage::is_memory_fallback());
			assert!(std::fs::read_to_string(storage_directory.join("localstorage.json")).unwrap().contains("vanilla"));
			LocalStorage::set_storage_directory(None);
			assert_eq!(LocalStorage::get_string("name", ""), "vanilla");
			test_state.borrow_mut().storage_directory = None;
			LocalStorage::set_storage_directory(None);
			assert_eq!(LocalStorage::get_storage_file_path(), None);
			assert_eq!(LocalStorage::get_string("name", "none"), "none");
			LocalStorage::set_string("name", "memory");
			assert!(LocalStorage::is_memory_fallback());
			assert_eq!(LocalStorage::get_string("name", ""), "memory");
		});
		assert_eq!(scenario_result.run_result, Ok(()));
		assert!(std::fs::read_to_string(storage_directory.join("localstorage.json")).unwrap().contains("vanilla"));
		std::fs::remove_dir_all(storage_directory).unwrap();
	}

	//==============================================================================
	/// 멈춤 시나리오: 소리가 나는 1280x720 에서 멈추고, 멈춘 사이 1920x1080 이 되고, 이어 하면 소리와 화면이 돌아온다. 사용자가 바뀐 프레임에 UserChanged 가 온다.
	//==============================================================================
	fn run_lifecycle_scenario() {
		let script = vec![
			(4, ScriptStep::ScreenDuringSuspend(create_screen_state(1920, 1080))),
			at(4, PlatformEvent::SuspendRequested),
			(6, ScriptStep::UserChange),
			at(8, PlatformEvent::ExitRequested),
		];
		let scenario_result = run_scenario(create_screen_state(1280, 720), script, vec![3, 4], u32::MAX, false, |_engine_configuration| {
		}, |engine, test_state| {
			test_state.borrow_mut().beep_frame = 2;
			test_state.borrow_mut().beep_seconds = 5.0;
			engine.set_platform_service(Box::new(FakePlatformService { test_state: test_state.clone() })).unwrap();
		});
		assert_eq!(scenario_result.run_result, Ok(()));
		assert_eq!(Engine::get_engine().unwrap().read_monitor_size(), Some((1920, 1080)));
		assert!(GL_CALL_COUNT.load(Ordering::Relaxed) > 100, "GL 부름을 세지 못했다");
		let test_state = scenario_result.test_state.borrow();
		for (script_frame, width, height) in [(3, 1280, 720), (4, 1920, 1080)] {
			let presented_frame = &test_state.presented_frame_table[&script_frame];
			assert_eq!((presented_frame.width, presented_frame.height), (width, height));
			assert_eq!(presented_frame.read_pixel(20, 20), WHITE_PIXEL);
			assert_eq!(presented_frame.read_pixel(width - 5, height - 5), BACKGROUND_PIXEL);
		}
		let event_log: Vec<&str> = test_state.log.iter().map(|line| line.as_str()).filter(|line| !line.starts_with("present ") && !line.starts_with("platform create_screen")).collect();
		assert_eq!(event_log, [
			"scene resize 1280 720",
			"platform start_audio",
			"audio 2 sound",
			"audio 3 sound",
			"page Hidden",
			"platform complete_suspend",
			"audio suspended silence",
			"page Visible",
			"scene on_page_visibility_restored",
			"scene on_page_process_restored",
			"scene resize 1920 1080",
			"audio 4 sound",
			"audio 5 sound",
			"page UserChanged",
			"audio 6 sound",
			"audio 7 sound",
			"service shutdown",
			"platform stop_audio",
			"platform shutdown",
		]);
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
		if scenario_name == "fontless" {
			assert_eq!(error_text.matches("글자를 그릴 글꼴이 없습니다").count(), 1, "{}", error_text);
		}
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
				for scenario_name in ["scaled", "preserved", "gamepad", "audio", "text", "registeredfont", "fontless", "asset", "storage", "lifecycle", "framerate", "broken", "missing"] {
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
			"gamepad" => {
				run_gamepad_scenario();
			}
			"audio" => {
				run_audio_scenario();
			}
			"text" => {
				run_text_scenario();
			}
			"registeredfont" => {
				run_registered_font_scenario();
			}
			"fontless" => {
				run_fontless_scenario();
			}
			"asset" => {
				run_asset_scenario();
			}
			"storage" => {
				run_storage_scenario();
			}
			"lifecycle" => {
				run_lifecycle_scenario();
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
