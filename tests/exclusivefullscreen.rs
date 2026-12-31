//==============================================================================
//! 창 방식 시험. (창, 경계 없는 전체 화면, 배타 전체 화면을 실제 창과 모니터로 오간다)
//! - 모니터의 해상도를 정말로 바꾸므로 환경 변수 VANILLA_DISPLAY_TEST=1 을 줄 때만 돈다. 주지 않으면 까닭을 적고 끝난다.
//! - 실행: VANILLA_DISPLAY_TEST=1 cargo test --test exclusivefullscreen
//! - CI 는 platforms 워크플로(.github/workflows/platforms.yml)의 '창 방식' 작업이 윈도우와 리눅스(X11 은 dummy 드라이버, 웨이랜드는 weston)에서 돌린다.
//! - 보는 것: 들어가면 모니터와 창이 고른 해상도가 되는지, 나오면 둘 다 처음으로 돌아오는지, 페이지 이벤트가 한 번씩 오는지, 도는 도중에 끝나도 모니터가 돌아오는지,
//!   다른 창으로 넘어가면 모니터를 돌려놓았다가 돌아오면 다시 들어가는지. (웨이랜드는 모니터를 바꾸지 않아 넘어갈 때 할 일이 없다)
//! - 웨이랜드는 고른 해상도로 그려 전체 화면 창에 채운다. 그래서 창은 모니터의 크기이고 엔진의 화면이 고른 해상도다. 맥에서 다른 프로그램이 해상도를 되돌렸을 때(원격 접속의 가상 화면)도 그렇다.
//==============================================================================

#[cfg(all(not(target_arch = "wasm32"), not(vanilla_external_platform)))]
mod checks {
	use std::cell::RefCell;
	use std::rc::Rc;
	use vanilla::base::vector2::Vector2;
	use vanilla::core::scene::SceneBase;
	use vanilla::{Engine, EngineConfiguration, Graphic, MonitorMode, PageEvent, PageEventListener, Scene, WindowMode};

	/// 걸음이 이 시간 안에 되지 않으면 실패다. (초)
	const STEP_SECONDS: f64 = 15.0;
	/// 걸음이 된 채로 이만큼 이어지면 된 것으로 본다. (초, 창 관리자가 뒤늦게 옮기는 것까지 본다)
	const SETTLE_SECONDS: f64 = 0.5;
	/// 창으로 돌아오며 게임이 정할 창 크기. (물리 픽셀)
	const NEXT_WINDOW_SIZE: (u32, u32) = (600, 400);
	/// 창의 처음 크기.
	const WINDOW_SIZE: [u32; 2] = [480, 320];

	/// 시험의 걸음. (이름, 들어갈 때 하는 일, 되었는지)
	struct Step {
		name: &'static str,
		start: fn(&Engine, &Shared),
		is_done: fn(&Engine, &Shared) -> bool,
	}

	/// 걸음이 같이 보는 것.
	struct Shared {
		/// 처음 모니터 크기.
		monitor_size: (u32, u32),
		/// 처음 화면 배율.
		scale_factor: f64,
		/// 처음 창 크기.
		window_size: (u32, u32),
		/// 처음 창 자리. (웨이랜드는 알려 주지 않아 None)
		window_position: Option<(i32, i32)>,
		/// 골라 들어갈 해상도.
		monitor_mode: MonitorMode,
		/// 배타 전체 화면인 채로 바꿀 해상도.
		next_monitor_mode: MonitorMode,
		event_list: Rc<RefCell<Vec<PageEvent>>>,
	}

	impl Shared {
		//==============================================================================
		/// 받은 전체 화면 이벤트. (들어감 true, 나옴 false)
		//==============================================================================
		fn read_events(&self) -> Vec<bool> {
			self.event_list.borrow().iter().filter(|page_event| matches!(page_event, PageEvent::FullscreenEntered | PageEvent::FullscreenExited)).map(|page_event| *page_event == PageEvent::FullscreenEntered).collect()
		}
	}

	//==============================================================================
	/// 창 안쪽 크기.
	//==============================================================================
	fn read_window_size(engine: &Engine) -> (u32, u32) {
		let size = engine.get_canvas().expect("창").inner_size();
		(size.width, size.height)
	}

	//==============================================================================
	/// 창의 자리. (웨이랜드는 알려 주지 않아 None)
	//==============================================================================
	fn read_window_position(engine: &Engine) -> Option<(i32, i32)> {
		engine.get_canvas().expect("창").outer_position().ok().map(|position| (position.x, position.y))
	}

	//==============================================================================
	/// 웨이랜드의 창인지.
	//==============================================================================
	fn is_wayland(engine: &Engine) -> bool {
		use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
		matches!(engine.get_canvas().expect("창").window_handle().expect("손잡이").as_raw(), RawWindowHandle::Wayland(_))
	}

	//==============================================================================
	/// 고른 해상도를 흉내 내는지. (웨이랜드는 늘, 맥은 다른 프로그램이 해상도를 되돌렸을 때. 창은 모니터의 원래 크기다)
	//==============================================================================
	fn is_emulated(engine: &Engine, shared: &Shared) -> bool {
		is_wayland(engine) || (cfg!(target_os = "macos") && read_window_size(engine) == shared.monitor_size && engine.read_monitor_size() != Some(shared.monitor_size))
	}

	//==============================================================================
	/// 엔진의 화면 크기. (그리는 픽셀)
	//==============================================================================
	fn read_screen_size(engine: &Engine) -> (u32, u32) {
		let size = engine.get_view_manager().get_canvas_pixel_size();
		(size.x as u32, size.y as u32)
	}

	//==============================================================================
	/// 모니터와 창이 고른 해상도인지.
	//==============================================================================
	fn is_exclusive(engine: &Engine, shared: &Shared) -> bool {
		is_exclusive_at(engine, shared, shared.monitor_mode)
	}

	//==============================================================================
	/// 모니터와 창이 준 해상도인지. (엔진의 화면도, 흉내 내는 창은 모니터의 원래 크기)
	//==============================================================================
	fn is_exclusive_at(engine: &Engine, shared: &Shared, monitor_mode: MonitorMode) -> bool {
		let wanted_size = (monitor_mode.width, monitor_mode.height);
		engine.get_window_mode() == WindowMode::ExclusiveFullscreen && engine.read_monitor_size() == Some(wanted_size) && read_screen_size(engine) == wanted_size && read_window_size(engine) == if is_emulated(engine, shared) { shared.monitor_size } else { wanted_size }
	}

	//==============================================================================
	/// 처음의 창으로 돌아왔는지. (크기와 자리)
	//==============================================================================
	fn is_windowed(engine: &Engine, shared: &Shared) -> bool {
		engine.get_window_mode() == WindowMode::Windowed && engine.read_monitor_size() == Some(shared.monitor_size) && read_window_size(engine) == shared.window_size && read_screen_size(engine) == shared.window_size && read_window_position(engine) == shared.window_position
	}

	//==============================================================================
	/// 경계 없는 전체 화면인지.
	//==============================================================================
	fn is_borderless(engine: &Engine, shared: &Shared) -> bool {
		engine.get_window_mode() == WindowMode::Fullscreen && engine.read_monitor_size() == Some(shared.monitor_size) && read_window_size(engine) == shared.monitor_size && read_screen_size(engine) == shared.monitor_size
	}

	/// 걸음의 차례.
	const STEP_LIST: &[Step] = &[
		Step {
			name: "없는 해상도는 거절",
			start: |engine, _| assert!(!engine.set_exclusive_fullscreen(Some(MonitorMode { width: 12345, height: 6789, refresh_rate: 60.0 }))),
			is_done: is_windowed,
		},
		Step { name: "창에서 배타 전체 화면", start: |engine, shared| assert!(engine.set_exclusive_fullscreen(Some(shared.monitor_mode))), is_done: is_exclusive },
		Step {
			name: "다른 창으로 넘어감",
			start: |engine, _| focus::take(engine),
			is_done: |engine, shared| {
				let is_restored = engine.get_window_mode() == WindowMode::ExclusiveFullscreen && engine.read_monitor_size() == Some(shared.monitor_size);
				// 맥은 창을 접지 않는다. 앱을 바꿔 돌아와도 접은 창은 펴지지 않기 때문이다.
				is_emulated(engine, shared) || (is_restored && (cfg!(target_os = "macos") || engine.get_canvas().expect("창").is_minimized() == Some(true)))
			},
		},
		Step { name: "돌아옴", start: |engine, _| focus::give_back(engine), is_done: is_exclusive },
		Step {
			name: "배타에서 다른 해상도의 배타",
			start: |engine, shared| assert!(engine.set_exclusive_fullscreen(Some(shared.next_monitor_mode))),
			is_done: |engine, shared| is_exclusive_at(engine, shared, shared.next_monitor_mode),
		},
		Step { name: "해상도를 바꾼 뒤 창", start: |engine, _| engine.set_window_mode(WindowMode::Windowed), is_done: is_windowed },
		Step { name: "다시 배타", start: |engine, shared| assert!(engine.set_exclusive_fullscreen(Some(shared.monitor_mode))), is_done: is_exclusive },
		Step { name: "배타에서 경계 없는 전체 화면", start: |engine, _| engine.set_window_mode(WindowMode::Fullscreen), is_done: is_borderless },
		Step { name: "경계 없는 전체 화면에서 배타", start: |engine, shared| assert!(engine.set_exclusive_fullscreen(Some(shared.monitor_mode))), is_done: is_exclusive },
		Step { name: "배타에서 창", start: |engine, _| engine.set_window_mode(WindowMode::Windowed), is_done: is_windowed },
		Step { name: "크기를 정하기 앞의 배타", start: |engine, shared| assert!(engine.set_exclusive_fullscreen(Some(shared.monitor_mode))), is_done: is_exclusive },
		Step {
			name: "창으로 돌아오며 크기 정하기",
			start: |engine, _| {
				engine.set_window_mode(WindowMode::Windowed);
				assert!(engine.set_window_size(NEXT_WINDOW_SIZE.0, NEXT_WINDOW_SIZE.1));
			},
			is_done: |engine, shared| engine.get_window_mode() == WindowMode::Windowed && engine.read_monitor_size() == Some(shared.monitor_size) && read_window_size(engine) == NEXT_WINDOW_SIZE && read_screen_size(engine) == NEXT_WINDOW_SIZE,
		},
		Step { name: "처음 크기로", start: |engine, shared| assert!(engine.set_window_size(shared.window_size.0, shared.window_size.1)), is_done: is_windowed },
		Step {
			name: "지금 해상도로 배타",
			start: |engine, _| engine.set_window_mode(WindowMode::ExclusiveFullscreen),
			is_done: |engine, shared| engine.get_window_mode() == WindowMode::ExclusiveFullscreen && read_window_size(engine) == shared.monitor_size && read_screen_size(engine) == shared.monitor_size && engine.get_canvas().expect("창").scale_factor() == shared.scale_factor,
		},
		Step { name: "다시 창", start: |engine, _| engine.set_window_mode(WindowMode::Windowed), is_done: is_windowed },
		Step { name: "끝내기 앞의 배타", start: |engine, shared| assert!(engine.set_exclusive_fullscreen(Some(shared.monitor_mode))), is_done: is_exclusive },
	];

	/// 걸음을 하나씩 밟는 씬.
	struct TestScene {
		scene_base: SceneBase,
		event_list: Rc<RefCell<Vec<PageEvent>>>,
		shared: Option<Shared>,
		step_index: usize,
		is_started: bool,
		/// 걸음이 된 것을 처음 본 때. (넘어가는 도중의 값에 속지 않게 SETTLE_SECONDS 동안 이어져야 한다)
		done_time: Option<std::time::Instant>,
		start_time: std::time::Instant,
		/// 처음 배타 전체 화면이 되면 패닉으로 끝낼지.
		is_panicking: bool,
	}

	impl Scene for TestScene {
		fn get_scene_base(&self) -> &SceneBase {
			&self.scene_base
		}

		fn get_scene_base_mut(&mut self) -> &mut SceneBase {
			&mut self.scene_base
		}

		fn draw(&mut self, _graphic: &mut Graphic) {
			let engine = Engine::get_engine().expect("엔진");
			let elapsed_seconds = self.start_time.elapsed().as_secs_f64();
			let Some(shared) = &self.shared else {
				if elapsed_seconds > 1.0 {
					self.shared = Some(create_shared(engine, &self.event_list));
				}
				return;
			};
			let Some(step) = STEP_LIST.get(self.step_index) else {
				engine.exit_application();
				return;
			};
			if !self.is_started {
				self.is_started = true;
				self.done_time = None;
				self.start_time = std::time::Instant::now();
				(step.start)(engine, shared);
				return;
			}
			self.done_time = (step.is_done)(engine, shared).then(|| self.done_time.unwrap_or_else(std::time::Instant::now));
			let state_text = format!("{:?}, 모니터 {:?}, 창 {:?}, 자리 {:?}, 배율 {}", engine.get_window_mode(), engine.read_monitor_size(), read_window_size(engine), read_window_position(engine), engine.get_canvas().expect("창").scale_factor());
			if self.done_time.is_some_and(|done_time| done_time.elapsed().as_secs_f64() >= SETTLE_SECONDS) {
				println!("{}: 통과 ({:.2} 초, {})", step.name, elapsed_seconds, state_text);
				assert!(!self.is_panicking || engine.get_window_mode() != WindowMode::ExclusiveFullscreen, "일부러 낸 패닉");
				self.step_index += 1;
				self.is_started = false;
				if self.step_index == STEP_LIST.len() {
					assert_eq!(shared.read_events(), [true, false, true, false, true, false, true, false, true], "전체 화면 이벤트");
				}
			}
			assert!(elapsed_seconds < STEP_SECONDS, "{}: 되지 않았다. {}", step.name, state_text);
		}
	}

	//==============================================================================
	/// 처음 상태를 읽고 바꿀 해상도 고르기. (지금과 크기가 다른 것 가운데 가장 큰 것)
	//==============================================================================
	fn create_shared(engine: &Engine, event_list: &Rc<RefCell<Vec<PageEvent>>>) -> Shared {
		let monitor_size = engine.read_monitor_size().expect("모니터 크기");
		let monitor_mode_list = engine.read_monitor_mode_list();
		println!("모니터 {:?}, 받는 해상도 {} 개: {:?}", monitor_size, monitor_mode_list.len(), monitor_mode_list.iter().map(|mode| format!("{}x{}@{:.2}", mode.width, mode.height, mode.refresh_rate)).collect::<Vec<_>>());
		assert!(monitor_mode_list.windows(2).all(|pair| (pair[0].width, pair[0].height, pair[0].refresh_rate) > (pair[1].width, pair[1].height, pair[1].refresh_rate)), "차례");
		// VANILLA_DISPLAY_TEST_SIZES=1280x720,1024x768 처럼 주면 그 해상도에서 고른다. (윈도우는 해상도마다 배율이 다를 수 있다)
		let wanted_text = std::env::var("VANILLA_DISPLAY_TEST_SIZES").unwrap_or_default();
		let is_wanted = |mode: &MonitorMode| wanted_text.is_empty() || wanted_text.split(',').any(|size_text| size_text == format!("{}x{}", mode.width, mode.height));
		let mut smaller_mode_list = monitor_mode_list.into_iter().filter(|mode| is_wanted(mode) && (mode.width, mode.height) != monitor_size && mode.width >= 640 && mode.width <= monitor_size.0 && mode.height <= monitor_size.1);
		let monitor_mode = smaller_mode_list.next().expect("지금과 다른 해상도");
		// 다른 크기가 하나뿐인 모니터에서는 처음의 해상도로 바꾼다.
		let next_monitor_mode = smaller_mode_list.find(|mode| (mode.width, mode.height) != (monitor_mode.width, monitor_mode.height)).unwrap_or(MonitorMode { width: monitor_size.0, height: monitor_size.1, refresh_rate: 0.0 });
		Shared { monitor_size, scale_factor: engine.get_canvas().expect("창").scale_factor(), window_size: read_window_size(engine), window_position: read_window_position(engine), monitor_mode, next_monitor_mode, event_list: event_list.clone() }
	}

	/// 다른 앱으로 넘어갔다 돌아오기. (맥)
	#[cfg(target_os = "macos")]
	mod focus {
		use vanilla::Engine;

		//==============================================================================
		/// 파인더로 넘어가기.
		//==============================================================================
		pub fn take(_engine: &Engine) {
			assert!(std::process::Command::new("open").args(["-a", "Finder"]).status().expect("open").success());
		}

		//==============================================================================
		/// 돌아오기. (앱을 앞으로 가져온다)
		//==============================================================================
		pub fn give_back(engine: &Engine) {
			engine.get_canvas().expect("창").focus_window();
		}
	}

	/// 다른 창으로 넘어갔다 돌아오기. (X11, 웨이랜드에서는 아무것도 하지 않는다)
	#[cfg(all(unix, not(target_os = "macos")))]
	mod focus {
		use std::os::raw::{c_long, c_ulong};
		use vanilla::Engine;
		use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
		use x11_dl::xlib;

		//==============================================================================
		/// 엔진의 X11 창 번호. (웨이랜드면 None)
		//==============================================================================
		fn read_window(engine: &Engine) -> Option<c_ulong> {
			match engine.get_canvas().expect("창").window_handle().expect("손잡이").as_raw() {
				RawWindowHandle::Xlib(handle) => Some(handle.window),
				RawWindowHandle::Xcb(handle) => Some(c_ulong::from(handle.window.get())),
				_ => None,
			}
		}

		//==============================================================================
		/// 창 관리자에게 창을 앞으로 가져와 달라고 하기. (_NET_ACTIVE_WINDOW, 작업 표시줄에서 누른 것과 같다)
		//==============================================================================
		fn activate(library: &xlib::Xlib, display: *mut xlib::Display, window: c_ulong) {
			const FROM_PAGER: c_long = 2;
			// SAFETY: 살아 있는 화면 연결과 창 번호이고, 사건은 XSendEvent 가 베껴 간다.
			unsafe {
				let root_window = (library.XDefaultRootWindow)(display);
				let message_type = (library.XInternAtom)(display, c"_NET_ACTIVE_WINDOW".as_ptr(), xlib::False);
				let mut data = xlib::ClientMessageData::new();
				data.set_long(0, FROM_PAGER);
				let mut event = xlib::XEvent { client_message: xlib::XClientMessageEvent { type_: xlib::ClientMessage, serial: 0, send_event: xlib::True, display, window, message_type, format: 32, data } };
				(library.XSendEvent)(display, root_window, xlib::False, xlib::SubstructureRedirectMask | xlib::SubstructureNotifyMask, &mut event);
				(library.XFlush)(display);
			}
		}

		//==============================================================================
		/// 새 창을 열고 넘어가기. (연결을 닫지 않아 시험이 끝날 때까지 남는다)
		//==============================================================================
		pub fn take(engine: &Engine) {
			if read_window(engine).is_none() {
				return;
			}
			let library = xlib::Xlib::open().expect("libX11");
			// SAFETY: 방금 연 연결로 창을 지어 보인다.
			unsafe {
				let display = (library.XOpenDisplay)(std::ptr::null());
				assert!(!display.is_null(), "X11 화면");
				let window = (library.XCreateSimpleWindow)(display, (library.XDefaultRootWindow)(display), 0, 0, 200, 150, 0, 0, 0);
				(library.XMapRaised)(display, window);
				(library.XSync)(display, xlib::False);
				std::thread::sleep(std::time::Duration::from_millis(300));
				activate(&library, display, window);
			}
		}

		//==============================================================================
		/// 접힌 창을 펴고 돌아오기.
		//==============================================================================
		pub fn give_back(engine: &Engine) {
			let Some(window) = read_window(engine) else {
				return;
			};
			let library = xlib::Xlib::open().expect("libX11");
			// SAFETY: 방금 연 연결이고 살아 있는 엔진의 창이다.
			unsafe {
				let display = (library.XOpenDisplay)(std::ptr::null());
				assert!(!display.is_null(), "X11 화면");
				activate(&library, display, window);
			}
		}
	}

	/// 다른 창으로 넘어갔다 돌아오기.
	#[cfg(target_os = "windows")]
	mod focus {
		use vanilla::Engine;
		use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

		#[link(name = "user32")]
		extern "system" {
			fn GetDesktopWindow() -> isize;
			fn GetShellWindow() -> isize;
			fn SetForegroundWindow(window: isize) -> i32;
			fn ShowWindow(window: isize, command: i32) -> i32;
		}

		//==============================================================================
		/// 바탕 화면으로 넘어가기.
		//==============================================================================
		pub fn take(_engine: &Engine) {
			// SAFETY: 운영체제가 준 창의 번호를 그대로 돌려준다.
			unsafe {
				let shell_window = GetShellWindow();
				SetForegroundWindow(if shell_window != 0 { shell_window } else { GetDesktopWindow() });
			}
		}

		//==============================================================================
		/// 접힌 창을 펴고 돌아오기. (작업 표시줄에서 누른 것과 같다)
		//==============================================================================
		pub fn give_back(engine: &Engine) {
			let window = match engine.get_canvas().expect("창").window_handle().expect("손잡이").as_raw() {
				RawWindowHandle::Win32(handle) => handle.hwnd.get(),
				_ => panic!("윈도우의 창이 아니다"),
			};
			const RESTORE: i32 = 9;
			// SAFETY: 살아 있는 엔진의 창이다.
			unsafe {
				ShowWindow(window, RESTORE);
				SetForegroundWindow(window);
			}
		}
	}

	//==============================================================================
	/// 이 시험을 다른 프로세스로 다시 돌리기.
	//==============================================================================
	fn run_process(argument: &str) -> std::process::Output {
		let output = std::process::Command::new(std::env::current_exe().expect("실행 파일")).arg(argument).stderr(std::process::Stdio::inherit()).output().expect("다시 돌리기");
		print!("{}", String::from_utf8_lossy(&output.stdout));
		output
	}

	//==============================================================================
	/// 모니터의 지금 크기. (엔진이 모니터를 기억해 둘 수 있어 늘 새 프로세스로 읽는다)
	//==============================================================================
	fn read_monitor_text() -> String {
		let output = run_process("size");
		assert!(output.status.success(), "모니터 크기를 읽지 못했다");
		String::from_utf8_lossy(&output.stdout).trim().to_string()
	}

	//==============================================================================
	/// 시작. (걸음은 따로 띄운 프로세스가 밟고 배타 전체 화면인 채로 끝난다. 그 뒤 모니터가 처음 크기로 돌아왔는지 본다)
	//==============================================================================
	pub fn run() {
		if std::env::var("VANILLA_DISPLAY_TEST").map_or(true, |value| value != "1") {
			println!("건너뜀: 모니터의 해상도를 바꾸는 시험이다 (VANILLA_DISPLAY_TEST=1)");
			return;
		}
		let engine_configuration = EngineConfiguration { window_size: Vector2::create(f64::from(WINDOW_SIZE[0]), f64::from(WINDOW_SIZE[1])), auto_resize_on_window_resize: true, ..EngineConfiguration::new() };
		match std::env::args().nth(1).as_deref() {
			Some("size") => {
				println!("{:?}", Engine::new(engine_configuration).read_monitor_size().expect("모니터 크기"));
			}
			Some(argument) if argument == "steps" || argument == "panic" => {
				let engine = Engine::new(engine_configuration);
				let event_list: Rc<RefCell<Vec<PageEvent>>> = Rc::default();
				let shared_event_list = event_list.clone();
				let listener: PageEventListener = Rc::new(RefCell::new(move |page_event| shared_event_list.borrow_mut().push(page_event)));
				engine.add_page_event_listener(&listener);
				engine.run(Box::new(TestScene { scene_base: SceneBase::new(), event_list, shared: None, step_index: 0, is_started: false, done_time: None, start_time: std::time::Instant::now(), is_panicking: argument == "panic" })).expect("엔진");
			}
			_ => {
				let monitor_text = read_monitor_text();
				let is_steps_passed = run_process("steps").status.success();
				assert_eq!(read_monitor_text(), monitor_text, "배타 전체 화면인 채로 끝나자 모니터가 돌아오지 않았다");
				assert!(is_steps_passed, "걸음이 실패했다");
				assert!(!run_process("panic").status.success(), "패닉이 나지 않았다");
				assert_eq!(read_monitor_text(), monitor_text, "패닉으로 끝나자 모니터가 돌아오지 않았다");
				println!("exclusivefullscreen 통과");
			}
		}
	}
}

//==============================================================================
/// 시작.
//==============================================================================
fn main() {
	#[cfg(all(not(target_arch = "wasm32"), not(vanilla_external_platform)))]
	checks::run();
}
