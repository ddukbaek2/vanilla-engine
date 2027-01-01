//==============================================================================
//! 기본값이 아닌 설정으로 그린 것이 창에 바르게 나오는지 보기. (tests/windowsettings.rs 와 백엔드 크레이트마다의 tests/windowsettings.rs 가 같이 쓴다)
//! - 엔진의 찍기(VANILLA_CAPTURE_PATH)는 창이 아니라 엔진의 화면 판을 읽는다. 그래서 판에서 창으로 가는 길의 결함은 찍기로 보이지 않는다. 여기서는 운영체제에 물어 화면에 뜬 것을 읽는다.
//! - 화면에 창이 뜨므로 환경 변수 VANILLA_DISPLAY_TEST=1 을 줄 때만 돈다. 주지 않으면 까닭을 적고 끝난다.
//! - 화면 MSAA 길(ScreenMsaaPath)과 처음 표본 수의 짝마다 프로세스를 따로 띄워(이벤트 루프는 한 프로세스에 하나다) 걸음을 밟는다. 걸음마다 표본 수, 렌더 배율, FXAA, 창 크기, 창 방식을 바꾼다.
//! - 보는 것: 정해 둔 자리의 색(틀린 차례, 뒤집힘, 빈 창, 틀린 크기), 비스듬한 모서리의 중간 밝기(표본 수가 정말로 걸렸는지).
//! - 웨이랜드는 남의 창을 읽게 해 주지 않아 건너뛴다.
//==============================================================================
use std::cell::Cell;
use std::time::{Duration, Instant};
use vanilla::{Color, Engine, EngineConfiguration, Graphic, QualityValue, Rect, RenderTarget, Scene, SceneBase, ScreenMsaaPath, Vector2, WindowMode};

/// 걸음이 이 시간 안에 맞지 않으면 실패다. (초)
const STEP_SECONDS: f64 = 15.0;
/// 걸음을 시작하고 처음 읽을 때까지. (초, 앞 걸음의 화면을 읽지 않게)
const SETTLE_SECONDS: f64 = 0.4;
/// 기준 해상도.
const REFERENCE_SIZE: [f64; 2] = [1280.0, 720.0];
/// 창의 처음 크기. (물리 픽셀)
const WINDOW_SIZE: (u32, u32) = (960, 540);
/// 줄인 창의 크기. (물리 픽셀)
const SMALL_WINDOW_SIZE: (u32, u32) = (800, 450);
/// 색이 이만큼까지 달라도 된다. (모니터의 색 프로필이 조금 바꾼다)
const COLOR_TOLERANCE: i32 = 40;
/// 바탕색.
const BACKGROUND: [f64; 3] = [0.1, 0.12, 0.16];
/// 위에 늘어놓는 색 여덟.
const PATCH_LIST: [[f64; 3]; 8] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.5, 0.5, 0.5], [1.0, 1.0, 1.0], [0.9, 0.7, 0.6], [0.2, 0.4, 0.3], [0.95, 0.85, 0.2]];
/// 창의 제목. (뒤에 프로세스 번호가 붙는다, 윈도우와 X11 은 이것으로 창을 찾는다)
#[cfg_attr(target_os = "macos", allow(dead_code))]
const WINDOW_TITLE: &str = "vanilla-engine window settings";
/// 띄울 프로세스. (화면 MSAA 길, 처음 표본 수, 그린 것을 남길지)
const RUN_LIST: [(ScreenMsaaPath, i32, bool); 5] = [(ScreenMsaaPath::Canvas, 4, false), (ScreenMsaaPath::Canvas, 0, false), (ScreenMsaaPath::Engine, 4, false), (ScreenMsaaPath::Engine, 0, false), (ScreenMsaaPath::Engine, 2, true)];

/// 걸음. (이름, 표본 수, 렌더 배율, FXAA, 창 크기, 전체 화면인지)
type Step = (&'static str, Option<i32>, f64, bool, (u32, u32), bool);

/// 걸음의 차례. (표본 수의 None 은 처음 값 그대로)
const STEP_LIST: [Step; 13] = [
	("처음", None, 1.0, false, WINDOW_SIZE, false),
	("표본 끄기", Some(0), 1.0, false, WINDOW_SIZE, false),
	("표본 2", Some(2), 1.0, false, WINDOW_SIZE, false),
	("표본 4", Some(4), 1.0, false, WINDOW_SIZE, false),
	("배율 0.5", Some(4), 0.5, false, WINDOW_SIZE, false),
	("배율 0.5, 표본 끄기", Some(0), 0.5, false, WINDOW_SIZE, false),
	("배율 1.5", Some(4), 1.5, false, WINDOW_SIZE, false),
	("FXAA", Some(4), 1.0, true, WINDOW_SIZE, false),
	("작은 창", Some(4), 1.0, false, SMALL_WINDOW_SIZE, false),
	("경계 없는 전체 화면", Some(4), 1.0, false, WINDOW_SIZE, true),
	("전체 화면에서 표본 2", Some(2), 1.0, false, WINDOW_SIZE, true),
	("전체 화면에서 배율 0.5", Some(2), 0.5, false, WINDOW_SIZE, true),
	("다시 창", Some(4), 1.0, false, SMALL_WINDOW_SIZE, false),
];

/// 화면에서 읽은 창의 안쪽. (RGB, 위에서 아래로)
struct Picture {
	width: usize,
	height: usize,
	pixels: Vec<[u8; 3]>,
}

impl Picture {
	//==============================================================================
	/// 기준 해상도의 자리를 그림의 자리로. (화면은 비를 지켜 가운데에 맞는다)
	//==============================================================================
	fn read(&self, x: f64, y: f64) -> [u8; 3] {
		let scale = self.read_scale();
		let column = (self.width as f64 - REFERENCE_SIZE[0] * scale) / 2.0 + x * scale;
		let row = (self.height as f64 - REFERENCE_SIZE[1] * scale) / 2.0 + y * scale;
		self.pixels[(row as usize).min(self.height - 1) * self.width + (column as usize).min(self.width - 1)]
	}

	//==============================================================================
	/// 기준 해상도에 견준 배율.
	//==============================================================================
	fn read_scale(&self) -> f64 {
		(self.width as f64 / REFERENCE_SIZE[0]).min(self.height as f64 / REFERENCE_SIZE[1])
	}

	//==============================================================================
	/// 흰 네모의 모서리에 있는 중간 밝기의 가짓수. (멀티샘플이 없으면 0, 표본 N 이면 N - 1 까지)
	//==============================================================================
	fn count_edge_levels(&self) -> usize {
		let step = 1.0 / self.read_scale();
		let mut level_list = [0u32; 32];
		let count = (310.0 / step) as usize;
		for row in 0..count {
			for column in 0..count {
				let color = self.read(845.0 + column as f64 * step, 325.0 + row as f64 * step);
				let brightness = color.iter().map(|component| *component as usize).sum::<usize>();
				if (130..740).contains(&brightness) {
					level_list[brightness / 24] += 1;
				}
			}
		}
		// 한두 화소만 있는 밝기는 세지 않는다. (모서리마다 걸치는 화소가 수십 개다)
		level_list.iter().filter(|count| **count > 8).count()
	}

	//==============================================================================
	/// 정해 둔 자리의 색 견주기. (다르면 까닭)
	//==============================================================================
	fn check_colors(&self) -> Result<(), String> {
		let mix = |first: [f64; 3], second: [f64; 3]| [0, 1, 2].map(|index| (first[index] + second[index]) / 2.0);
		let sky = [0.3, 0.8, 1.0];
		let red = [1.0, 0.0, 0.0];
		let mut spot_list: Vec<(f64, f64, [f64; 3])> = PATCH_LIST.iter().enumerate().map(|(index, patch)| (105.0 + index as f64 * 150.0, 140.0, *patch)).collect();
		spot_list.extend([(20.0, 20.0, BACKGROUND), (1260.0, 20.0, BACKGROUND), (20.0, 700.0, BACKGROUND), (1260.0, 700.0, BACKGROUND)]);
		spot_list.extend([(1000.0, 480.0, [1.0; 3]), (200.0, 420.0, sky), (250.0, 510.0, mix(sky, red)), (380.0, 510.0, mix(BACKGROUND, red))]);
		for (x, y, want) in spot_list {
			let (color, want) = (self.read(x, y), want.map(|component| (component * 255.0).round() as i32));
			if (0..3).any(|index| (color[index] as i32 - want[index]).abs() > COLOR_TOLERANCE) {
				return Err(format!("({x}, {y}) 의 색이 {color:?} 이고 바라는 것은 {want:?}"));
			}
		}
		Ok(())
	}
}

//==============================================================================
/// 창이 모니터 안에 다 있는지. (밖으로 걸치면 안으로 옮기고 까닭을 낸다, 창의 화면 밖은 운영체제가 그려 두지 않아 읽을 수 없다)
//==============================================================================
fn check_inside_monitor(engine: &Engine) -> Result<(), String> {
	let window = engine.get_canvas().expect("창");
	let (Some(monitor), Ok(position)) = (window.current_monitor(), window.inner_position()) else {
		return Ok(());
	};
	let (size, monitor_position, monitor_size) = (window.inner_size(), monitor.position(), monitor.size());
	let is_inside = position.x >= monitor_position.x && position.y >= monitor_position.y && position.x + size.width as i32 <= monitor_position.x + monitor_size.width as i32 && position.y + size.height as i32 <= monitor_position.y + monitor_size.height as i32;
	if is_inside {
		return Ok(());
	}
	window.set_outer_position(monitor_position);
	Err(format!("{size:?} 의 창이 {position:?} 에 있어 모니터 {monitor_size:?} 밖으로 걸친다"))
}

/// 걸음을 밟는 씬.
struct SettingsScene {
	scene_base: SceneBase,
	path: ScreenMsaaPath,
	first_sample_count: i32,
	step_index: usize,
	started_time: Instant,
	checked_time: Instant,
	sample_count: Cell<i32>,
	/// 걸음이 청한 표본 수로 이 기기가 지을 수. (그릴 때 묻는다, 소프트웨어 GPU 는 2 를 청하면 4 로 짓기도 한다)
	wanted_sample_count: Cell<i32>,
}

impl SettingsScene {
	//==============================================================================
	/// 걸음 들어가기.
	//==============================================================================
	fn start_step(&mut self, engine: &Engine) {
		let (_, sample_count, render_scale, is_fxaa, window_size, is_fullscreen) = STEP_LIST[self.step_index];
		{
			let mut quality_settings = engine.get_quality_settings_mut();
			if let Some(sample_count) = sample_count {
				quality_settings.set_value(QualityValue::ScreenMsaaSampleCount(sample_count));
			}
			quality_settings.set_value(QualityValue::RenderScale(render_scale));
			quality_settings.set_value(QualityValue::Fxaa(is_fxaa));
		}
		let window_mode = if is_fullscreen { WindowMode::Fullscreen } else { WindowMode::Windowed };
		if engine.get_window_mode() != window_mode {
			engine.set_window_mode(window_mode);
		}
		else if !is_fullscreen {
			engine.set_window_size(window_size.0, window_size.1);
		}
		self.started_time = Instant::now();
	}

	//==============================================================================
	/// 지금 화면이 걸음에 맞는지. (맞으면 적을 글, 아니면 까닭)
	//==============================================================================
	fn check_step(&self, engine: &Engine) -> Result<String, String> {
		let (_, _, _, _, window_size, is_fullscreen) = STEP_LIST[self.step_index];
		let size = engine.get_canvas().expect("창").inner_size();
		if !is_fullscreen && (size.width, size.height) != window_size {
			return Err(format!("창이 {size:?}"));
		}
		if is_fullscreen && (size.width, size.height) == WINDOW_SIZE {
			return Err(String::from("전체 화면이 아니다"));
		}
		if !is_fullscreen {
			check_inside_monitor(engine)?;
		}
		let picture = screen::read(size.width as usize, size.height as usize)?;
		picture.check_colors()?;
		let edge_level_count = picture.count_edge_levels();
		// 창의 멀티샘플은 기계가 주지 않을 수 있다. 엔진의 화면 판은 정한 수가 바로 걸린다.
		if self.path == ScreenMsaaPath::Engine {
			let wanted_sample_count = self.wanted_sample_count.get();
			if self.sample_count.get() != wanted_sample_count {
				return Err(format!("표본 {} 이고 바라는 것은 {wanted_sample_count}", self.sample_count.get()));
			}
			let is_right = match wanted_sample_count {
				0 => edge_level_count == 0,
				2 => edge_level_count == 1,
				_ => edge_level_count >= 2,
			};
			if !is_right {
				return Err(format!("표본 {wanted_sample_count} 인데 모서리의 중간 밝기가 {edge_level_count} 가지"));
			}
		}
		Ok(format!("{}x{}, 표본 {}, 모서리 {edge_level_count}", picture.width, picture.height, self.sample_count.get()))
	}
}

impl Scene for SettingsScene {
	fn get_scene_base(&self) -> &SceneBase {
		&self.scene_base
	}

	fn get_scene_base_mut(&mut self) -> &mut SceneBase {
		&mut self.scene_base
	}

	fn tick(&mut self, time_delta: f64) {
		self.scene_base.tick(time_delta);
		let engine = Engine::get_engine().expect("엔진");
		let elapsed_seconds = self.started_time.elapsed().as_secs_f64();
		if elapsed_seconds < SETTLE_SECONDS || self.checked_time.elapsed() < Duration::from_millis(200) {
			return;
		}
		let result = self.check_step(&engine);
		self.checked_time = Instant::now();
		match result {
			Ok(text) => {
				println!("  {}: 통과 ({text})", STEP_LIST[self.step_index].0);
				self.step_index += 1;
				if self.step_index == STEP_LIST.len() {
					engine.exit_application();
					// 끝나기까지의 프레임에서 더 보지 않는다.
					self.step_index -= 1;
					self.started_time += Duration::from_secs(3600);
					return;
				}
				self.start_step(&engine);
			}
			Err(reason) => {
				assert!(elapsed_seconds < STEP_SECONDS, "{}: {reason}", STEP_LIST[self.step_index].0);
			}
		}
	}

	fn draw(&mut self, graphic: &mut Graphic) {
		self.sample_count.set(graphic.get_screen_sample_count());
		// 화면 판의 형식. (RGB8, DEPTH24_STENCIL8)
		let requested_sample_count = STEP_LIST[self.step_index].1.unwrap_or(self.first_sample_count);
		self.wanted_sample_count.set(RenderTarget::read_supported_sample_count(graphic.get_gl(), requested_sample_count, &[0x8051, 0x88F0]));
		let create_color = |color: [f64; 3]| Color::create(color[0], color[1], color[2], 1.0);
		graphic.set_fill_color(create_color(BACKGROUND));
		graphic.draw_rect(Rect::create(-4000.0, -4000.0, 10000.0, 10000.0));
		for (index, patch) in PATCH_LIST.iter().enumerate() {
			graphic.set_fill_color(create_color(*patch));
			graphic.draw_rect(Rect::create(40.0 + index as f64 * 150.0, 60.0, 130.0, 160.0));
		}
		graphic.push_state();
		graphic.translate(1000.0, 480.0);
		graphic.rotate(0.21);
		graphic.set_fill_color(create_color([1.0; 3]));
		graphic.draw_rect(Rect::create(-130.0, -130.0, 260.0, 260.0));
		graphic.pop_state();
		graphic.set_fill_color(create_color([0.3, 0.8, 1.0]));
		graphic.draw_circle(Vector2::create(200.0, 480.0), 110.0);
		graphic.set_global_alpha(0.5);
		graphic.set_fill_color(create_color([1.0, 0.0, 0.0]));
		graphic.draw_rect(Rect::create(200.0, 480.0, 200.0, 60.0));
		graphic.set_global_alpha(1.0);
	}
}

/// 화면에 뜬 창 읽기. (맥, 창 하나를 떠 BMP 로 바꿔 읽는다. 부르는 터미널에 화면 기록 권한이 있어야 한다)
#[cfg(target_os = "macos")]
mod screen {
	use super::Picture;
	use std::ffi::{c_char, c_void, CStr};
	use std::process::{Command, Stdio};

	#[link(name = "objc")]
	extern "C" {
		fn objc_getClass(name: *const c_char) -> *mut c_void;
		fn sel_registerName(name: *const c_char) -> *mut c_void;
		fn objc_msgSend();
	}

	//==============================================================================
	/// 보이는 창의 번호. (백엔드 크레이트마다 기대는 것이 달라 런타임을 바로 부른다)
	//==============================================================================
	fn read_window_number() -> isize {
		// SAFETY: 주 스레드에서 AppKit 의 인자 없는 메서드만 부르고, 모두 포인터 크기의 값을 돌려준다.
		unsafe {
			let send: extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
			let call = |target: *mut c_void, name: &CStr| send(target, sel_registerName(name.as_ptr()));
			let application = call(objc_getClass(c"NSApplication".as_ptr()), c"sharedApplication");
			call(call(call(application, c"orderedWindows"), c"firstObject"), c"windowNumber") as isize
		}
	}

	//==============================================================================
	/// 창의 안쪽 읽기. (제목 줄은 위에 있으니 아래에서부터 안쪽 크기만큼)
	//==============================================================================
	pub fn read(width: usize, height: usize) -> Result<Picture, String> {
		let path = std::env::temp_dir().join(format!("vanilla-window-settings-{}", std::process::id()));
		let (shot_path, bitmap_path) = (path.with_extension("png"), path.with_extension("bmp"));
		let is_taken = Command::new("screencapture").args(["-x", "-o", "-l"]).arg(read_window_number().to_string()).arg(&shot_path).stderr(Stdio::null()).status().is_ok_and(|status| status.success());
		let is_converted = is_taken && Command::new("sips").args(["-s", "format", "bmp"]).arg(&shot_path).arg("--out").arg(&bitmap_path).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|status| status.success());
		let bytes = if is_converted { std::fs::read(&bitmap_path).map_err(|error| error.to_string()) } else { Err(String::from("창을 뜨지 못했다")) };
		let _ = (std::fs::remove_file(&shot_path), std::fs::remove_file(&bitmap_path));
		let bytes = bytes?;
		let read_u32 = |offset: usize| u32::from_le_bytes([bytes[offset], bytes[offset + 1], bytes[offset + 2], bytes[offset + 3]]);
		let (pixel_start, shot_width, shot_height, pixel_size) = (read_u32(10) as usize, read_u32(18) as usize, read_u32(22) as i32, (read_u32(26) >> 19) as usize);
		let row_size = (shot_width * pixel_size).next_multiple_of(4);
		if shot_width != width || (shot_height.unsigned_abs() as usize) < height {
			return Err(format!("뜬 창이 {shot_width}x{shot_height}"));
		}
		let pixels = (0..height)
			.flat_map(|row| {
				let bytes = &bytes;
				// 높이가 음수면 위에서 아래로, 양수면 아래에서 위로 적혀 있다.
				let stored_row = if shot_height < 0 { shot_height.unsigned_abs() as usize - height + row } else { height - 1 - row };
				(0..width).map(move |column| {
					let offset = pixel_start + stored_row * row_size + column * pixel_size;
					[bytes[offset + 2], bytes[offset + 1], bytes[offset]]
				})
			})
			.collect();
		Ok(Picture { width, height, pixels })
	}
}

/// 화면에 뜬 창 읽기. (윈도우, 합성기가 들고 있는 창의 그림을 받는다)
#[cfg(target_os = "windows")]
mod screen {
	use super::{Picture, WINDOW_TITLE};
	use std::ffi::c_void;

	/// BITMAPINFOHEADER.
	#[repr(C)]
	struct BitmapHeader {
		size: u32,
		width: i32,
		height: i32,
		planes: u16,
		bit_count: u16,
		compression: u32,
		image_size: u32,
		resolution: [i32; 2],
		colors: [u32; 2],
	}

	#[link(name = "user32")]
	extern "system" {
		fn FindWindowW(class_name: *const u16, window_name: *const u16) -> *mut c_void;
		fn PrintWindow(window: *mut c_void, device_context: *mut c_void, flags: u32) -> i32;
	}

	#[link(name = "gdi32")]
	extern "system" {
		fn CreateCompatibleDC(device_context: *mut c_void) -> *mut c_void;
		fn CreateDIBSection(device_context: *mut c_void, header: *const BitmapHeader, usage: u32, bits: *mut *mut c_void, section: *mut c_void, offset: u32) -> *mut c_void;
		fn SelectObject(device_context: *mut c_void, object: *mut c_void) -> *mut c_void;
		fn DeleteObject(object: *mut c_void) -> i32;
		fn DeleteDC(device_context: *mut c_void) -> i32;
		fn GdiFlush() -> i32;
	}

	//==============================================================================
	/// 창의 안쪽 읽기. (PW_CLIENTONLY | PW_RENDERFULLCONTENT, 스왑체인이 낸 것까지 담긴다)
	//==============================================================================
	pub fn read(width: usize, height: usize) -> Result<Picture, String> {
		let title: Vec<u16> = format!("{WINDOW_TITLE} {}\0", std::process::id()).encode_utf16().collect();
		let header = BitmapHeader { size: 40, width: width as i32, height: -(height as i32), planes: 1, bit_count: 32, compression: 0, image_size: 0, resolution: [0; 2], colors: [0; 2] };
		// SAFETY: 비트맵은 가로 x 세로 x 4 바이트이고, 지우기 전에 다 베낀다.
		unsafe {
			let window = FindWindowW(std::ptr::null(), title.as_ptr());
			if window.is_null() {
				return Err(String::from("창을 찾지 못했다"));
			}
			let device_context = CreateCompatibleDC(std::ptr::null_mut());
			let mut bits = std::ptr::null_mut();
			let bitmap = CreateDIBSection(device_context, &header, 0, &mut bits, std::ptr::null_mut(), 0);
			if bitmap.is_null() {
				DeleteDC(device_context);
				return Err(String::from("비트맵을 짓지 못했다"));
			}
			let previous = SelectObject(device_context, bitmap);
			let is_printed = PrintWindow(window, device_context, 3) != 0;
			GdiFlush();
			let pixels = std::slice::from_raw_parts(bits as *const [u8; 4], width * height).iter().map(|pixel| [pixel[2], pixel[1], pixel[0]]).collect();
			SelectObject(device_context, previous);
			DeleteObject(bitmap);
			DeleteDC(device_context);
			if is_printed { Ok(Picture { width, height, pixels }) } else { Err(String::from("창을 뜨지 못했다")) }
		}
	}
}

/// 화면에 뜬 창 읽기. (X11)
#[cfg(target_os = "linux")]
mod screen {
	use super::{Picture, WINDOW_TITLE};
	use std::ffi::CStr;
	use x11_dl::xlib::{Display, Window, Xlib, ZPixmap};

	//==============================================================================
	/// 제목으로 창 찾기. (창 관리자가 창을 제 창으로 감싸므로 안쪽까지)
	//==============================================================================
	unsafe fn find_window(xlib: &Xlib, display: *mut Display, parent: Window, title: &str) -> Option<Window> {
		let (mut root, mut owner, mut child_list, mut child_count) = (0, 0, std::ptr::null_mut(), 0);
		if (xlib.XQueryTree)(display, parent, &mut root, &mut owner, &mut child_list, &mut child_count) == 0 || child_list.is_null() {
			return None;
		}
		let children = std::slice::from_raw_parts(child_list, child_count as usize).to_vec();
		(xlib.XFree)(child_list.cast());
		for child in children {
			let mut name = std::ptr::null_mut();
			if (xlib.XFetchName)(display, child, &mut name) != 0 && !name.is_null() {
				let is_same = CStr::from_ptr(name).to_bytes() == title.as_bytes();
				(xlib.XFree)(name.cast());
				if is_same {
					return Some(child);
				}
			}
			if let Some(window) = find_window(xlib, display, child, title) {
				return Some(window);
			}
		}
		None
	}

	//==============================================================================
	/// 창의 안쪽 읽기.
	//==============================================================================
	pub fn read(width: usize, height: usize) -> Result<Picture, String> {
		// SAFETY: 읽는 동안만 여는 접속이고, 그림은 XGetImage 가 준 크기 안에서만 읽는다.
		unsafe {
			let xlib = Xlib::open().map_err(|error| error.to_string())?;
			let display = (xlib.XOpenDisplay)(std::ptr::null());
			if display.is_null() {
				return Err(String::from("X 서버에 붙지 못했다"));
			}
			let window = find_window(&xlib, display, (xlib.XDefaultRootWindow)(display), &format!("{WINDOW_TITLE} {}", std::process::id()));
			let image = window.map_or(std::ptr::null_mut(), |window| (xlib.XGetImage)(display, window, 0, 0, width as u32, height as u32, !0, ZPixmap));
			let result = if image.is_null() || (*image).bits_per_pixel != 32 {
				Err(String::from("창을 뜨지 못했다"))
			}
			else {
				let pixels = (0..width * height)
					.map(|index| {
						let pixel = (*image).data.add(index / width * (*image).bytes_per_line as usize + index % width * 4) as *const u8;
						[*pixel.add(2), *pixel.add(1), *pixel]
					})
					.collect();
				Ok(Picture { width, height, pixels })
			};
			if !image.is_null() {
				(xlib.XDestroyImage)(image);
			}
			(xlib.XCloseDisplay)(display);
			result
		}
	}
}

//==============================================================================
/// 엔진 하나를 띄워 걸음 밟기. (run 이 띄운 프로세스)
//==============================================================================
fn run_steps(run_index: usize) {
	let (path, sample_count, is_preserving) = RUN_LIST[run_index];
	let engine = Engine::new(EngineConfiguration {
		title: format!("{WINDOW_TITLE} {}", std::process::id()),
		reference_resolution_size: Vector2::create(REFERENCE_SIZE[0], REFERENCE_SIZE[1]),
		window_size: Vector2::create(WINDOW_SIZE.0 as f64, WINDOW_SIZE.1 as f64),
		is_window_size_physical: true,
		auto_resize_on_window_resize: true,
		screen_msaa_path: path,
		preserve_drawing_buffer: is_preserving,
		quality_values: vec![QualityValue::ScreenMsaaSampleCount(sample_count)],
		..EngineConfiguration::new()
	});
	let now = Instant::now();
	let scene = SettingsScene { scene_base: SceneBase::new(), path, first_sample_count: sample_count, step_index: 0, started_time: now, checked_time: now, sample_count: Cell::new(-1), wanted_sample_count: Cell::new(-1) };
	engine.run(Box::new(scene)).expect("엔진");
}

//==============================================================================
/// 시험 돌리기.
///
/// # 인자
/// - `install`: 볼 그래픽 장치 끼우기. (OpenGL 이면 빈 함수)
/// - `is_native`: 끼운 장치로 도는지. (OpenGL 로 물러서면 실패다)
//==============================================================================
pub fn run(install: fn(), is_native: bool) {
	if let Some(run_index) = std::env::args().skip_while(|argument| argument != "steps").nth(1) {
		install();
		run_steps(run_index.parse().expect("차례"));
		return;
	}
	if !std::env::var("VANILLA_DISPLAY_TEST").is_ok_and(|value| value == "1") {
		println!("건너뜀: 화면에 창을 띄우는 시험이다 (VANILLA_DISPLAY_TEST=1)");
		return;
	}
	if std::env::var_os("WAYLAND_DISPLAY").is_some_and(|value| !value.is_empty()) {
		println!("건너뜀: 웨이랜드는 화면에 뜬 것을 읽게 해 주지 않는다");
		return;
	}
	let mut failure_count = 0;
	for (run_index, (path, sample_count, is_preserving)) in RUN_LIST.iter().enumerate() {
		println!("{path:?}, 표본 {sample_count}, 남기기 {is_preserving}");
		let output = std::process::Command::new(std::env::current_exe().expect("실행 파일")).args(["steps", &run_index.to_string()]).output().expect("다시 돌리기");
		let error_text = String::from_utf8_lossy(&output.stderr);
		print!("{}", String::from_utf8_lossy(&output.stdout));
		let is_replaced = is_native && error_text.contains("OpenGL 로 그립니다");
		if !output.status.success() || is_replaced {
			failure_count += 1;
			println!("  실패 ({}){}\n{error_text}", output.status, if is_replaced { ", 끼운 장치로 돌지 않았다" } else { "" });
		}
	}
	assert_eq!(failure_count, 0, "창에 나온 것이 다르다");
	println!("기본값이 아닌 설정: 통과");
}
