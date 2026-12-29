//==============================================================================
//! 창 방식 시험. (창, 경계 없는 전체 화면, 배타 전체 화면을 실제 창과 모니터로 오간다)
//! - 모니터의 해상도를 정말로 바꾸므로 환경 변수 VANILLA_DISPLAY_TEST=1 을 줄 때만 돈다. 주지 않으면 까닭을 적고 끝난다.
//! - 실행: VANILLA_DISPLAY_TEST=1 cargo test --test exclusivefullscreen
//! - CI 는 platforms 워크플로(.github/workflows/platforms.yml)의 '창 방식' 작업이 윈도우와 리눅스(X11, dummy 드라이버)에서 돌린다.
//! - 보는 것: 들어가면 모니터와 창이 고른 해상도가 되는지, 나오면 둘 다 처음으로 돌아오는지, 페이지 이벤트가 한 번씩 오는지, 도는 도중에 끝나도 모니터가 돌아오는지,
//!   윈도우에서 다른 창으로 넘어가면 모니터를 돌려놓고 접었다가 돌아오면 다시 들어가는지.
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
		/// 처음 창 크기.
		window_size: (u32, u32),
		/// 골라 들어갈 해상도.
		monitor_mode: MonitorMode,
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
	/// 모니터와 창이 고른 해상도인지.
	//==============================================================================
	fn is_exclusive(engine: &Engine, shared: &Shared) -> bool {
		let wanted_size = (shared.monitor_mode.width, shared.monitor_mode.height);
		engine.get_window_mode() == WindowMode::ExclusiveFullscreen && engine.read_monitor_size() == Some(wanted_size) && read_window_size(engine) == wanted_size
	}

	//==============================================================================
	/// 처음의 창으로 돌아왔는지.
	//==============================================================================
	fn is_windowed(engine: &Engine, shared: &Shared) -> bool {
		engine.get_window_mode() == WindowMode::Windowed && engine.read_monitor_size() == Some(shared.monitor_size) && read_window_size(engine) == shared.window_size
	}

	//==============================================================================
	/// 경계 없는 전체 화면인지.
	//==============================================================================
	fn is_borderless(engine: &Engine, shared: &Shared) -> bool {
		engine.get_window_mode() == WindowMode::Fullscreen && engine.read_monitor_size() == Some(shared.monitor_size) && read_window_size(engine) == shared.monitor_size
	}

	/// 걸음의 차례.
	const STEP_LIST: &[Step] = &[
		Step {
			name: "없는 해상도는 거절",
			start: |engine, _| assert!(!engine.set_exclusive_fullscreen(Some(MonitorMode { width: 12345, height: 6789, refresh_rate: 60.0 }))),
			is_done: is_windowed,
		},
		Step { name: "창에서 배타 전체 화면", start: |engine, shared| assert!(engine.set_exclusive_fullscreen(Some(shared.monitor_mode))), is_done: is_exclusive },
		#[cfg(target_os = "windows")]
		Step {
			name: "다른 창으로 넘어감",
			start: |_, _| focus::take(),
			is_done: |engine, shared| {
				let is_minimized = engine.get_canvas().expect("창").is_minimized() == Some(true);
				is_minimized && engine.get_window_mode() == WindowMode::ExclusiveFullscreen && engine.read_monitor_size() == Some(shared.monitor_size)
			},
		},
		#[cfg(target_os = "windows")]
		Step { name: "돌아옴", start: |engine, _| focus::give_back(engine), is_done: is_exclusive },
		Step { name: "배타에서 경계 없는 전체 화면", start: |engine, _| engine.set_window_mode(WindowMode::Fullscreen), is_done: is_borderless },
		Step { name: "경계 없는 전체 화면에서 배타", start: |engine, shared| assert!(engine.set_exclusive_fullscreen(Some(shared.monitor_mode))), is_done: is_exclusive },
		Step { name: "배타에서 창", start: |engine, _| engine.set_window_mode(WindowMode::Windowed), is_done: is_windowed },
		Step {
			name: "지금 해상도로 배타",
			start: |engine, _| engine.set_window_mode(WindowMode::ExclusiveFullscreen),
			is_done: |engine, shared| engine.get_window_mode() == WindowMode::ExclusiveFullscreen && read_window_size(engine) == shared.monitor_size,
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
		/// 걸음이 된 채로 지난 프레임. (넘어가는 도중의 값에 속지 않게 열 번 이어져야 한다)
		done_count: u32,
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
				self.done_count = 0;
				self.start_time = std::time::Instant::now();
				(step.start)(engine, shared);
				return;
			}
			self.done_count = if (step.is_done)(engine, shared) { self.done_count + 1 } else { 0 };
			let state_text = format!("{:?}, 모니터 {:?}, 창 {:?}", engine.get_window_mode(), engine.read_monitor_size(), read_window_size(engine));
			if self.done_count == 10 {
				println!("{}: 통과 ({:.2} 초, {})", step.name, elapsed_seconds, state_text);
				assert!(!self.is_panicking || engine.get_window_mode() != WindowMode::ExclusiveFullscreen, "일부러 낸 패닉");
				self.step_index += 1;
				self.is_started = false;
				if self.step_index == STEP_LIST.len() {
					assert_eq!(shared.read_events(), [true, false, true, false, true], "전체 화면 이벤트");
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
		let monitor_mode = monitor_mode_list.into_iter().find(|mode| (mode.width, mode.height) != monitor_size && mode.width >= 640 && mode.width <= monitor_size.0 && mode.height <= monitor_size.1).expect("지금과 다른 해상도");
		Shared { monitor_size, window_size: read_window_size(engine), monitor_mode, event_list: event_list.clone() }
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
		pub fn take() {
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
				engine.run(Box::new(TestScene { scene_base: SceneBase::new(), event_list, shared: None, step_index: 0, is_started: false, done_count: 0, start_time: std::time::Instant::now(), is_panicking: argument == "panic" })).expect("엔진");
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
