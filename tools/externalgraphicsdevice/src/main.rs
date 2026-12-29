//==============================================================================
//! 엔진 밖의 크레이트가 그래픽 장치를 끼우는 확인. (tools/checkexternalplatform.sh 가 돌린다)
//! - 데스크탑으로 지으면 install_graphics_device 로, 바깥 플랫폼(cfg vanilla_external_platform)으로 지으면 PlatformGraphicSource::Device 로 끼운다.
//! - 다섯 프레임을 그리고 끝내며, 장치가 받은 차례가 약속과 같은지 본다. 어긋나면 멈추고, 맞으면 센 것을 한 줄로 적는다.
//! - 쓰는 법: externalgraphicsdevice [install | fail | ignore] (바깥 플랫폼은 인자가 없다)
//!   - install: 끼운 장치로 돈다.
//!   - fail: 장치를 짓지 못한다고 답한다. 엔진은 OpenGL 로 물러서서 끝까지 돈다.
//!   - ignore: 환경 변수 VANILLA_GRAPHICS_DEVICE=opengl 과 함께 준다. 끼운 것이 있어도 부르지 않는다.
//! - 환경 변수 VANILLA_GRAPHICS_DEVICE_LOSE_FRAME 을 주면 그 프레임에서 장치를 잃고, 같은 창(화면)으로 새 장치를 청받아 끝까지 도는지 본다.
//==============================================================================
mod countingdevice;

use countingdevice::{CountingDevice, SharedCallRecord};
use vanilla::{Colors, Engine, EngineConfiguration, Graphic, Rect, RenderTarget, Scene, SceneBase, Vector2};

/// 그릴 프레임의 수.
const FRAME_COUNT: u32 = 5;

//==============================================================================
/// 네모와 렌더 타깃을 그리는 씬.
//==============================================================================
struct CheckScene {
	scene_base: SceneBase,
	render_target: Option<RenderTarget>,
	frame_count: u32,
}

impl Scene for CheckScene {
	fn get_scene_base(&self) -> &SceneBase {
		&self.scene_base
	}

	fn get_scene_base_mut(&mut self) -> &mut SceneBase {
		&mut self.scene_base
	}

	fn tick(&mut self, _time_delta: f64) {
		self.frame_count += 1;
		if self.frame_count >= FRAME_COUNT {
			Engine::get_engine().expect("엔진").exit_application();
		}
	}

	fn draw(&mut self, graphic: &mut Graphic) {
		let render_target = self.render_target.get_or_insert_with(|| RenderTarget::new(graphic.get_gl(), 64, 64, false, None).expect("렌더 타깃"));
		render_target.render(graphic, Some([1.0, 0.3, 0.1, 1.0]), |gl| {
			assert!(!gl.is_opengl() || std::env::args().nth(1).is_some_and(|mode| mode != "install"), "끼운 장치로 그리지 않는다");
		});
		graphic.set_fill_color(Colors::WHITE);
		graphic.draw_rect(Rect::create(10.0, 10.0, 200.0, 100.0));
		graphic.draw_circle(Vector2::create(300.0, 200.0), 40.0);
	}
}

//==============================================================================
/// 엔진을 지어 끝까지 돌리기.
//==============================================================================
fn run_engine() {
	let mut engine_configuration = EngineConfiguration::new();
	engine_configuration.title = String::from("externalgraphicsdevice");
	engine_configuration.reference_resolution_size = Vector2::create(640.0, 360.0);
	engine_configuration.use_dev_tools = false;
	let engine = Engine::new(engine_configuration);
	engine.run(Box::new(CheckScene { scene_base: SceneBase::new(), render_target: None, frame_count: 0 })).expect("엔진 돌리기");
}

//==============================================================================
/// 장치가 받은 것 보기. (프레임을 겹치지 않고 여닫고, 화면에 그리고, 화면의 크기가 받은 것과 같은지)
///
/// # 인자
/// - `record`: 장치의 기록.
/// - `size_list`: 화면의 크기로 온 적이 있어야 하는 것. ("640x360" 꼴)
//==============================================================================
fn check_record(record: &SharedCallRecord, size_list: &[String]) {
	let record = record.borrow();
	let mut is_frame_open = false;
	let mut is_pass_open = false;
	for step in &record.step_list {
		match step.split(' ').next().unwrap_or_default() {
			"begin_frame" => {
				assert!(!is_frame_open, "프레임을 겹쳐 열었다");
				is_frame_open = true;
			}
			"end_frame" => {
				assert!(is_frame_open && !is_pass_open, "열지 않은 프레임을 닫거나 패스를 연 채 닫았다");
				is_frame_open = false;
			}
			"begin_pass" => {
				assert!(is_frame_open && !is_pass_open, "프레임 밖에서 패스를 열거나 겹쳐 열었다");
				is_pass_open = true;
			}
			_ => {
				assert!(is_pass_open, "열지 않은 패스를 닫았다");
				is_pass_open = false;
			}
		}
	}
	assert!(!is_frame_open, "프레임을 닫지 않고 끝났다");
	let present_count = record.step_list.iter().filter(|step| step.as_str() == "end_frame present").count();
	assert!(present_count >= FRAME_COUNT as usize - 1, "화면을 넘긴 프레임이 {} 뿐이다", present_count);
	for size in size_list {
		assert!(record.step_list.iter().any(|step| *step == format!("begin_frame {}", size)), "{} 인 프레임이 오지 않았다", size);
	}
	assert!(record.draw_count >= FRAME_COUNT as usize - 1, "그리기가 {} 번뿐이다", record.draw_count);
	assert!(record.step_list.iter().any(|step| step.starts_with("begin_pass ") && step != "begin_pass Screen"), "렌더 타깃의 패스가 오지 않았다");
	assert!(record.program_name_list.iter().all(|name| !name.is_empty()), "이름 없는 프로그램이 있다. {:?}", record.program_name_list);
	let expected_device_count = if std::env::var_os("VANILLA_GRAPHICS_DEVICE_LOSE_FRAME").is_some() { 2 } else { 1 };
	assert_eq!(record.device_count, expected_device_count, "장치를 지은 수");
	println!("OK: 장치 {}, 화면을 넘긴 프레임 {}, 그리기 {}, 프로그램 {}", record.device_count, present_count, record.draw_count, record.program_name_list.len());
}

//==============================================================================
/// 데스크탑. (창을 지은 뒤 불리는 함수로 끼운다, 장치를 잃으면 다시 불린다)
//==============================================================================
#[cfg(not(vanilla_external_platform))]
fn main() {
	use std::cell::RefCell;
	use std::rc::Rc;
	use vanilla::{install_graphics_device, GraphicsDeviceRequest, NativeWindowHandle};
	let mode = std::env::args().nth(1).unwrap_or_else(|| String::from("install"));
	let record = SharedCallRecord::default();
	let request_list: Rc<RefCell<Vec<GraphicsDeviceRequest>>> = Rc::default();
	{
		let (mode, record, request_list) = (mode.clone(), record.clone(), request_list.clone());
		install_graphics_device(move |request| {
			request_list.borrow_mut().push(request.clone());
			if mode == "fail" {
				return Err(String::from("확인하려고 짓지 않았다"));
			}
			Ok(Box::new(CountingDevice::new(request.sample_count, record.clone())))
		});
	}
	run_engine();
	let request_list = request_list.borrow();
	if mode == "ignore" {
		assert!(request_list.is_empty(), "OpenGL 을 골랐는데 끼운 함수를 불렀다");
		println!("OK: 환경 변수가 끼운 장치를 이긴다");
		return;
	}
	assert!(request_list.iter().all(|request| *request == request_list[0]), "장치를 다시 지을 때 받은 것이 처음과 다르다. {:?}", request_list);
	let GraphicsDeviceRequest { window_handle, screen_size: [width, height], scale_factor, use_vertical_sync, .. } = &request_list[0];
	let is_handle_present = match window_handle {
		NativeWindowHandle::MacOs { view } => !view.is_null(),
		NativeWindowHandle::Windows { window, .. } => !window.is_null(),
		NativeWindowHandle::X11 { window, .. } => *window != 0,
		NativeWindowHandle::Wayland { surface, .. } => !surface.is_null(),
		_ => false,
	};
	assert!(is_handle_present && *use_vertical_sync, "{:?}", request_list[0]);
	assert_eq!((*width as f64, *height as f64), (640.0 * scale_factor, 360.0 * scale_factor));
	if mode == "fail" {
		assert!(record.borrow().step_list.is_empty());
		println!("OK: 짓지 못한 장치 대신 OpenGL 로 끝까지 돌았다");
		return;
	}
	check_record(&record, &[format!("{}x{}", width, height)]);
}

//==============================================================================
/// 바깥 플랫폼. (화면을 지을 때 장치를 함께 준다)
//==============================================================================
#[cfg(vanilla_external_platform)]
fn main() {
	use vanilla::{install_external_platform, ExternalPlatform, PlatformEvent, PlatformGraphicSource, PlatformScreenRequest, PlatformScreenState};

	/// 화면 없이 도는 플랫폼. (세 번째 프레임에 화면의 크기가 바뀐다)
	struct CheckPlatform {
		record: SharedCallRecord,
		poll_count: u32,
	}

	impl ExternalPlatform for CheckPlatform {
		fn get_name(&self) -> &str {
			"check"
		}

		fn create_screen(&mut self, screen_request: &PlatformScreenRequest) -> Result<PlatformGraphicSource, String> {
			Ok(PlatformGraphicSource::Device(Box::new(CountingDevice::new(u32::from(screen_request.sample_count), self.record.clone()))))
		}

		fn read_screen_state(&self) -> PlatformScreenState {
			let (width, height) = if self.poll_count < 3 { (1280, 720) } else { (1920, 1080) };
			PlatformScreenState { width, height, ..PlatformScreenState::default() }
		}

		fn poll_events(&mut self, event_list: &mut Vec<PlatformEvent>) {
			self.poll_count += 1;
			if self.poll_count == 3 {
				event_list.push(PlatformEvent::ScreenChanged);
			}
		}

		fn present_screen(&mut self) -> Result<(), String> {
			// 화면은 장치가 프레임을 닫으면서 이미 넘겼다.
			assert!(self.record.borrow().step_list.last().is_some_and(|step| step.starts_with("end_frame")), "프레임을 닫기 전에 불렀다");
			Ok(())
		}
	}

	let record = SharedCallRecord::default();
	install_external_platform(Box::new(CheckPlatform { record: record.clone(), poll_count: 0 }));
	run_engine();
	check_record(&record, &[String::from("1280x720"), String::from("1920x1080")]);
}
