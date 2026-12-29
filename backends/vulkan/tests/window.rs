//==============================================================================
//! 창에 내기의 시험. (엔진이 지은 창에 장치를 붙이고, 넘긴 버퍼를 화면 텍스처와 견준다)
//! - 창은 주 스레드에서만 지어지므로 시험 틀 없이 main 으로 돈다. 확인은 숨긴 창이고, 셰이더 없이 비우기만으로 그린다.
//! - 환경 변수 VANILLA_WINDOW_TEST_VISIBLE=1 이면 창을 화면에 보이고 크기 바꾸기(연달아 예순 번도), 접기와 되돌리기, 넘긴 수와 기다리는 시간까지 본 뒤, 엔진의 프레임 고리로도 돌린다. 창을 밖에서 만지는 것은 X11 뿐이고, 접기는 창 관리자가 있어야 한다. (tests/common/windowcontrol.rs) (자동 확인 기계에서 켠다. 사람이 쓰는 화면에는 창이 뜬다)
//! - 창이 크기를 정하는 곳(윈도우, X11)에서는 창을 두고 화면의 크기만 바꾸면 버퍼가 따라가지 않는다. 그때는 넘기지 않고 화면은 그대로 그려지는 것을 본다. 맥과 웨이랜드에서는 버퍼가 따라가는 것까지 본다.
//! - 구운 셰이더가 있으면(VANILLA_SHADER_PACK, 맥에서는 그 자리에서 굽는다) 엔진이 도는 도중에 장치를 잃게 하고 두 번 지어지지 않게 한 뒤 같은 창에서 되살아나는지 본다.
//! - Vulkan 에는 장치를 정말로 잃게 하는 물음이 없어 잃은 척하기로 본다.
//! - 창을 짓지 못하거나 이 창에 넘길 수 있는 GPU 가 없는 기계에서는 까닭을 적고 건너뛴다. VANILLA_REQUIRE_WINDOW=1 이면 실패한다.
//==============================================================================
#[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
mod common;

#[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
mod checks {
	use crate::common;
	use crate::common::windowcontrol::WindowControl;
	use std::cell::{Cell, RefCell};
	use std::rc::Rc;
	use std::time::{Duration, Instant};
	use vanilla::graphicsdevice::shaderpack::{ShaderPackLibrary, ShaderTarget};
	use vanilla::graphicsdevice::*;
	use vanilla::{install_graphics_device, Colors, Engine, EngineConfiguration, Graphic, GraphicContextEvent, GraphicContextEventListener, GraphicsDeviceRequest, NativeWindowHandle, Rect, Scene, SceneBase, Vector2};
	use vanilla_vulkan::{VulkanDevice, VulkanMonitor};

	/// 도는 도중에 장치를 잃게 하는 프로세스가 끝나지 않았을 때의 끝 코드.
	const STUCK_EXIT_CODE: i32 = 3;
	const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
	const GREEN: [f32; 4] = [0.0, 1.0, 0.0, 0.6];
	const BLUE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

	//==============================================================================
	/// 환경 변수를 켰는지.
	//==============================================================================
	fn is_enabled(name: &str) -> bool {
		std::env::var(name).is_ok_and(|value| value == "1")
	}

	//==============================================================================
	/// 판의 패스 열기. (색을 주면 비우며, 없으면 이어서)
	//==============================================================================
	fn open_pass(device: &VulkanDevice, target: Option<RenderTargetHandle>, clear_color: Option<[f32; 4]>) {
		let load_action = if clear_color.is_some() { LoadAction::Clear } else { LoadAction::Load };
		let actions = (load_action, StoreAction::Store);
		device.begin_pass(&PassDescriptor {
			label: "Window test",
			target,
			color_actions: [actions; MAXIMUM_COLOR_ATTACHMENT_COUNT],
			clear_colors: [clear_color.unwrap_or_default(); MAXIMUM_COLOR_ATTACHMENT_COUNT],
			depth_actions: actions,
			stencil_actions: actions,
			clear_depth: 1.0,
			clear_stencil: 0,
		});
	}

	//==============================================================================
	/// 넘긴 버퍼의 한 화소. (왼쪽 위에서 잰 자리)
	//==============================================================================
	fn read_presented_pixel(presented: &([u32; 2], Vec<u8>), x: u32, y: u32) -> [u8; 4] {
		let ([width, _], bytes) = presented;
		let index = (y * width + x) as usize * 4;
		[bytes[index], bytes[index + 1], bytes[index + 2], bytes[index + 3]]
	}

	//==============================================================================
	/// 색이 다른 칸으로 채운 한 프레임. (넘긴 버퍼가 화면 텍스처를 위아래로 돌린 것과 바이트까지 같은지 본다)
	///
	/// # 돌려줌
	/// 넘겼으면 true.
	//==============================================================================
	fn draw_pattern_frame(device: &VulkanDevice, size: [u32; 2], step: u32) -> bool {
		let previous_count = device.read_window_values().map_or(0, |(_, count)| count);
		device.begin_frame(size).expect("프레임 열기");
		open_pass(device, None, Some([0.1, 0.2, 0.3, 1.0]));
		for index in 0..64u32 {
			let place = [(index % 8 * size[0] / 8) as i32, (index / 8 * size[1] / 8) as i32, (size[0] / 8) as i32, (size[1] / 8) as i32];
			let color = [index as f32 / 63.0, ((index * 7 + step * 5) % 64) as f32 / 63.0, (step % 64) as f32 / 63.0, 1.0];
			device.clear_rect(place, &[Some(color)], [true; 4], None, None);
		}
		device.end_pass();
		let row_byte_count = size[0] as usize * 4;
		let mut screen_bytes = vec![0; row_byte_count * size[1] as usize];
		device.read_target(None, 0, [0, 0, size[0] as i32, size[1] as i32], TextureFormat::Rgba8Unorm, &mut screen_bytes).expect("화면 읽기");
		device.end_frame().expect("프레임 닫기");
		let is_presented = device.read_window_values().is_some_and(|(_, count)| count != previous_count);
		if is_presented {
			let (presented_size, presented_bytes) = device.read_presented_screen().expect("넘긴 버퍼");
			assert_eq!(presented_size, size, "넘긴 버퍼의 크기");
			assert_eq!(device.read_window_values().map(|(buffer_size, _)| buffer_size), Some(size), "스왑체인의 크기");
			let flipped_bytes: Vec<u8> = screen_bytes.chunks_exact(row_byte_count).rev().flatten().copied().collect();
			let different_count = flipped_bytes.chunks_exact(4).zip(presented_bytes.chunks_exact(4)).filter(|(expected, actual)| expected != actual).count();
			assert_eq!(different_count, 0, "넘긴 버퍼가 화면과 다르다. (화소 수, {:?})", size);
		}
		is_presented
	}

	//==============================================================================
	/// 버퍼가 화면의 크기를 따라가는 창인지. (윈도우와 X11 은 창의 크기가 이긴다)
	//==============================================================================
	fn follows_screen_size(request: &GraphicsDeviceRequest) -> bool {
		matches!(request.window_handle, NativeWindowHandle::MacOs { .. } | NativeWindowHandle::Wayland { .. })
	}

	//==============================================================================
	/// 창에 붙는 장치. (창에 넘길 수 없는 기계면 None)
	//==============================================================================
	fn create_window_device(request: &GraphicsDeviceRequest) -> Option<VulkanDevice> {
		match VulkanDevice::new_for_window_with_library(request, ShaderPackLibrary::new(ShaderTarget::Spirv)) {
			Ok(device) => {
				Some(device)
			}
			Err(error) => {
				assert!(!is_enabled("VANILLA_REQUIRE_WINDOW"), "창에 붙이지 못했다. {}", error);
				println!("건너뜀: {}", error);
				None
			}
		}
	}

	//==============================================================================
	/// 넘긴 버퍼의 확인. (표본 수마다 새 장치를 붙였다 뗀다, 숨긴 창에도 넘기게 하고 본다)
	//==============================================================================
	fn check_presented_buffers(request: &GraphicsDeviceRequest) {
		let [width, height] = request.screen_size;
		let given_request = request;
		for expected_sample_count in [4u32, 2, 1] {
			let mut request = given_request.clone();
			request.sample_count = expected_sample_count;
			let device = create_window_device(&request).expect("앞서 지었다");
			let sample_count = u32::from(device.read_target_signature(None).sample_count);
			println!("{}, 화면의 표본 {} (바란 것 {})", device.get_adapter_name(), sample_count, expected_sample_count);
			// 1 과 4 는 모든 GPU 가 받는다. 2 를 받지 않으면 그보다 작은 1 로 짓는다.
			assert!(sample_count == expected_sample_count || expected_sample_count == 2 && sample_count == 1, "화면의 표본 수");
			device.keep_presented_screen();

			// 화면에 그리지 않은 프레임은 넘기지 않는다.
			device.begin_frame([width, height]).unwrap();
			device.end_frame().unwrap();
			assert_eq!(device.read_window_values(), Some(([width, height], 0)), "그리지 않은 프레임을 넘겼다");

			// 비우고, 왼쪽 아래를 칠하고, 읽고, 이어서 오른쪽 위를 칠한다.
			device.begin_frame([width, height]).unwrap();
			open_pass(&device, None, Some(RED));
			device.clear_rect([0, 0, 40, 30], &[Some(GREEN)], [true; 4], None, None);
			device.end_pass();
			let mut bytes = [0u8; 4];
			device.read_target(None, 0, [39, 29, 1, 1], TextureFormat::Rgba8Unorm, &mut bytes).unwrap();
			assert_eq!(bytes, [0, 255, 0, 153], "화면 읽기는 왼쪽 아래에서 잰다");
			// 화면에서 텍스처로 옮기는 것과 판으로 옮기는 것도 푼 색을 읽는다.
			let sampler = SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::ClampToEdge);
			let texture = device.create_texture(&TextureDescriptor::new_target_plane("Window test", TextureFormat::Rgba8Unorm, [8, 8], sampler)).unwrap();
			let copy_target = device.create_render_target(&RenderTargetDescriptor { label: "Window test", colors: &[Some(RenderTargetAttachment::new_plane(texture))], depth_stencil: None, resolve_source: None }).unwrap();
			device.copy_target_to_texture(None, [36, 26], texture, &TextureRegion { level: 0, layer: 0, origin: [0, 0], size: [8, 8] });
			let read_copies = || [[3, 3], [4, 3], [3, 4]].map(|[x, y]| {
				let mut bytes = [0u8; 4];
				device.read_target(Some(copy_target), 0, [x, y, 1, 1], TextureFormat::Rgba8Unorm, &mut bytes).unwrap();
				bytes
			});
			let expected_copies = [[0, 255, 0, 153], [255, 0, 0, 255], [255, 0, 0, 255]];
			assert_eq!(read_copies(), expected_copies, "화면에서 텍스처로 옮기기");
			open_pass(&device, Some(copy_target), Some(BLUE));
			device.end_pass();
			device.blit(&BlitDescriptor::new_color(None, [36, 26, 44, 34], Some(copy_target), [0, 0, 8, 8]));
			assert_eq!(read_copies(), expected_copies, "화면에서 판으로 옮기기");
			device.delete_render_target(copy_target);
			device.delete_texture(texture);
			open_pass(&device, None, None);
			device.clear_rect([width as i32 - 20, height as i32 - 10, 20, 10], &[Some(BLUE)], [true; 4], None, None);
			device.end_pass();
			device.end_frame().unwrap();
			let presented = device.read_presented_screen().expect("넘긴 버퍼");
			assert_eq!(presented.0, [width, height], "버퍼의 크기");
			for (x, y, expected_pixel, place) in [
				(0, 0, [255, 0, 0, 255], "왼쪽 위"),
				(0, height - 1, [0, 255, 0, 153], "왼쪽 아래"),
				(39, height - 30, [0, 255, 0, 153], "왼쪽 아래 네모의 끝"),
				(40, height - 30, [255, 0, 0, 255], "네모의 오른쪽 밖"),
				(39, height - 31, [255, 0, 0, 255], "네모의 위쪽 밖"),
				(width - 1, 0, [0, 0, 255, 255], "오른쪽 위"),
				(width - 20, 9, [0, 0, 255, 255], "오른쪽 위 네모의 끝"),
				(width - 21, 9, [255, 0, 0, 255], "오른쪽 위 네모의 왼쪽 밖"),
			] {
				assert_eq!(read_presented_pixel(&presented, x, y), expected_pixel, "표본 {}, {}", expected_sample_count, place);
			}

			// 앞 프레임의 화면은 남지 않는다. 비우지 않은 자리는 늘 0 이다.
			device.begin_frame([width, height]).unwrap();
			open_pass(&device, None, None);
			device.clear_rect([0, 0, 40, 30], &[Some(GREEN)], [true; 4], None, None);
			device.end_pass();
			device.end_frame().unwrap();
			let presented = device.read_presented_screen().expect("넘긴 버퍼");
			assert_eq!([read_presented_pixel(&presented, 10, 10), read_presented_pixel(&presented, 10, height - 10)], [[0, 0, 0, 0], [0, 255, 0, 153]]);

			// 화면의 크기가 바뀌면 버퍼도 바뀐다.
			for (step, size) in [[200, 100], [64, 300], [1000, 700], [width, height]].into_iter().enumerate() {
				let is_followed = follows_screen_size(given_request) || size == [width, height];
				assert_eq!(draw_pattern_frame(&device, size, step as u32), is_followed, "크기를 바꾼 뒤의 넘기기. {:?}", size);
			}

			// 표본 하나인 판에서 화면으로 옮긴 프레임도 넘긴다.
			if expected_sample_count == 1 {
				let surface = device.create_surface(&SurfaceDescriptor { label: "Window test", format: TextureFormat::Rgba8Unorm, size: [width, height], sample_count: 1 }).unwrap();
				let target = device.create_render_target(&RenderTargetDescriptor { label: "Window test", colors: &[Some(RenderTargetAttachment::Surface(surface))], depth_stencil: None, resolve_source: None }).unwrap();
				device.begin_frame([width, height]).unwrap();
				open_pass(&device, Some(target), Some(GREEN));
				device.end_pass();
				device.blit(&BlitDescriptor::new_color(Some(target), [0, 0, width as i32, height as i32], None, [0, 0, width as i32, height as i32]));
				device.end_frame().unwrap();
				assert_eq!(read_presented_pixel(&device.read_presented_screen().unwrap(), 3, 3), [0, 255, 0, 153]);
			}
			device.wait_idle();
			assert_eq!(device.get_monitor().read_error_count(), 0, "GPU 나 검사 층의 오류");
		}
	}

	//==============================================================================
	/// 숨긴 창의 확인. (넘기지 않고 서지도 않는다)
	//==============================================================================
	fn check_hidden_window(request: &GraphicsDeviceRequest) {
		let [width, height] = request.screen_size;
		// 수직 동기를 켰으면 주사율만큼 쉰다.
		for use_vertical_sync in [true, false] {
			let mut request = request.clone();
			request.use_vertical_sync = use_vertical_sync;
			let device = create_window_device(&request).expect("앞서 지었다");
			let start = Instant::now();
			for _ in 0..30 {
				device.begin_frame([width, height]).unwrap();
				open_pass(&device, None, Some(RED));
				device.end_pass();
				device.end_frame().unwrap();
			}
			let second_count = start.elapsed().as_secs_f64();
			println!("숨긴 창 30 프레임, 수직 동기 {}: {:.3} 초", use_vertical_sync, second_count);
			// 리눅스에서는 창이 숨은 것을 알 길이 없어 그대로 넘긴다.
			if !cfg!(target_os = "linux") {
				assert_eq!(device.read_window_values().map(|(_, count)| count), Some(0), "숨긴 창에 넘겼다");
			}
			assert!(second_count < 3.0, "숨긴 창에서 화면을 기다렸다");
			// 넘긴 프레임의 걸음은 화면 서버가 맞춘다. 소프트웨어 GPU 의 X11 에서는 기다리지 않는다.
			let is_presented = device.read_window_values().is_some_and(|(_, count)| count > 0);
			assert!(!use_vertical_sync || is_presented || second_count > 0.08, "넘기지 않는 프레임이 쉬지 않고 돌았다");
		}

		// 이 운영체제의 창이 아니거나 손잡이가 비었으면 까닭을 준다.
		let filled = std::ptr::dangling_mut();
		let other_handle = if cfg!(target_os = "windows") { NativeWindowHandle::Wayland { display: filled, surface: filled } } else { NativeWindowHandle::Windows { window: filled, instance: filled } };
		for (window_handle, reason) in [(other_handle, "이 운영체제의 창이 아닙니다"), (NativeWindowHandle::Wayland { display: std::ptr::null_mut(), surface: std::ptr::null_mut() }, "비어 있습니다")] {
			let mut request = request.clone();
			request.window_handle = window_handle;
			assert!(VulkanDevice::new_for_window_with_library(&request, ShaderPackLibrary::new(ShaderTarget::Spirv)).err().is_some_and(|error| error.contains(reason)), "{}", reason);
		}
	}

	//==============================================================================
	/// 보이는 창의 확인. (크기 바꾸기, 접기, 되돌리기, 넘긴 수와 화면을 기다리는 시간)
	/// - X11 은 창을 밖에서 만지고, 웨이랜드와 맥은 화면의 크기만 바꾼다. (버퍼가 따라간다) 윈도우에서는 크기를 바꾸지 않는다.
	//==============================================================================
	fn check_visible_window(request: &GraphicsDeviceRequest) {
		let control = WindowControl::open(request.window_handle);
		for use_vertical_sync in [true, false] {
			let mut request = request.clone();
			request.use_vertical_sync = use_vertical_sync;
			let screen_size = Cell::new(control.as_ref().map_or(request.screen_size, WindowControl::read_size));
			request.screen_size = screen_size.get();
			let device = create_window_device(&request).expect("보이는 창");
			let run = |title: &str, frame_count: u32| {
				if let Some(control) = &control {
					screen_size.set(control.read_size());
				}
				let start = Instant::now();
				let previous_count = device.read_window_values().map_or(0, |(_, count)| count);
				let mut longest = Duration::ZERO;
				for _ in 0..frame_count {
					let frame_start = Instant::now();
					device.begin_frame(screen_size.get()).unwrap();
					open_pass(&device, None, Some(BLUE));
					device.end_pass();
					device.end_frame().unwrap();
					longest = longest.max(frame_start.elapsed());
				}
				let presented_count = device.read_window_values().map_or(0, |(_, count)| count) - previous_count;
				println!("보이는 창, 수직 동기 {}, {} {:?}: {} 프레임 가운데 {} 을 넘김, {:.3} 초, 가장 긴 것 {:.1} ms", use_vertical_sync, title, screen_size.get(), frame_count, presented_count, start.elapsed().as_secs_f64(), longest.as_secs_f64() * 1000.0);
				assert!(longest < Duration::from_millis(900), "화면을 기다리다 섰다");
				presented_count
			};
			// 첫 프레임부터 넘어간다.
			assert_eq!(run("처음", 1), 1);
			assert!(run("그대로", 120) >= 118);
			if control.is_some() || follows_screen_size(&request) {
				for size in [[500, 400], [900, 300], [300, 600]] {
					match &control {
						Some(control) => {
							control.resize(size);
						}
						None => {
							screen_size.set(size);
						}
					}
					assert!(run("크기를 바꾼 뒤", 30) >= 28);
				}
				// 창의 모서리를 끌 때처럼 거의 프레임마다 바뀌어도 버퍼가 따라온다.
				let (mut frame_count, mut presented_count) = (0, 0);
				for index in 0..60 {
					let size = [400 + index * 7, 300 + index % 9 * 11];
					match &control {
						Some(control) => {
							control.request_size(size);
						}
						None => {
							screen_size.set(size);
						}
					}
					frame_count += 1 + index % 3;
					presented_count += run("끄는 동안", 1 + index % 3);
				}
				println!("끄는 동안 모두 {} 프레임 가운데 {} 을 넘김", frame_count, presented_count);
				// 창 관리자가 있으면 크기가 조금 뒤에 바뀌어, 잰 크기와 창의 크기가 어긋난 프레임은 넘어가지 않는다. 멈춘 뒤에는 모두 넘어간다.
				assert!(presented_count >= frame_count / if control.as_ref().is_some_and(WindowControl::has_window_manager) { 10 } else { 2 }, "끄는 동안 화면이 멈췄다");
				if let Some(control) = &control {
					control.resize([500, 400]);
				}
				assert!(run("끌기를 멈춘 뒤", 30) >= 28);
				assert_eq!(device.get_monitor().read_error_count(), 0, "크기를 바꾸다 오류가 났다");
			}
			match &control {
				Some(control) if control.has_window_manager() => {
					// 리눅스에서는 창이 접힌 것을 묻지 않으므로 넘긴 수는 보지 않는다. 서지 않으면 된다.
					assert!(control.minimize(), "창이 접히지 않았다");
					run("접은 동안", 30);
					assert!(control.restore(), "창이 되돌아오지 않았다");
					assert!(run("되돌린 뒤", 30) >= 28);
				}
				Some(_) => {
					println!("건너뜀: 창 관리자가 없어 접지 못한다");
				}
				None => {
					println!("건너뜀: 이 창은 밖에서 접고 되돌릴 길이 없다");
				}
			}
			device.keep_presented_screen();
			assert!(draw_pattern_frame(&device, screen_size.get(), 3), "보이는 창에 넘기지 않았다");
			device.wait_idle();
			assert_eq!(device.get_monitor().read_error_count(), 0, "GPU 나 검사 층의 오류");
		}
		// 다음 확인이 처음 크기로 이어지게 한다.
		if let Some(control) = &control {
			control.resize(request.screen_size);
		}
	}

	//==============================================================================
	/// 다른 스레드에서 창을 만지기. (엔진의 프레임 고리가 도는 동안, 차례대로 하나씩 하고 끝에 닫으라고 한다)
	//==============================================================================
	fn drive_window(window: NativeWindowHandle) {
		let control = WindowControl::open(window).expect("만질 수 있는 창");
		let pause = || std::thread::sleep(Duration::from_millis(700));
		pause();
		control.request_size([640, 480]);
		pause();
		if control.has_window_manager() {
			assert!(control.minimize() && control.restore(), "접고 되돌리지 못했다");
			pause();
			control.set_maximized(true);
			pause();
			println!("가장 크게 한 창 {:?}", control.read_size());
			control.set_maximized(false);
			pause();
		}
		control.request_size([400, 700]);
		pause();
		control.close();
	}

	//==============================================================================
	/// 장치를 잃으면 그 프레임을 끝까지 받고 닫을 때 알리며, 같은 창에 새 장치를 붙일 수 있다.
	//==============================================================================
	fn check_lost_device(request: &GraphicsDeviceRequest) {
		for is_inside_frame in [false, true] {
			let device = create_window_device(request).expect("앞서 지었다");
			device.keep_presented_screen();
			draw_pattern_frame(&device, request.screen_size, 1);
			if is_inside_frame {
				device.begin_frame(request.screen_size).unwrap();
				open_pass(&device, None, Some(RED));
			}
			assert!(device.lose_device());
			if is_inside_frame {
				// 잃은 줄 모르는 게임의 나머지 프레임. 멈추지 않고 받는다.
				device.clear_rect([0, 0, 10, 10], &[Some(GREEN)], [true; 4], None, None);
				device.end_pass();
				device.flush();
				open_pass(&device, None, None);
				device.end_pass();
				assert_eq!(device.end_frame(), Err(DeviceError::DeviceLost), "프레임을 닫을 때 알리지 않았다");
			}
			let start = Instant::now();
			assert_eq!(device.begin_frame(request.screen_size), Err(DeviceError::DeviceLost), "프레임을 열 때 알리지 않았다");
			device.wait_idle();
			drop(device);
			assert!(start.elapsed() < Duration::from_secs(2), "잃은 장치를 기다렸다");
			let device = create_window_device(request).expect("잃은 뒤 같은 창에 새 장치를 붙이지 못했다");
			device.keep_presented_screen();
			assert!(draw_pattern_frame(&device, request.screen_size, 2), "새 장치가 넘기지 않았다");
			assert_eq!(device.get_monitor().read_error_count(), 0);
			println!("장치를 잃음 (프레임 안 {}): 알렸고, 같은 창에 새 장치를 붙였다", is_inside_frame);
		}
	}

	#[cfg(target_os = "windows")]
	#[link(name = "user32")]
	unsafe extern "system" {
		fn ShowWindow(window: *mut std::ffi::c_void, command: i32) -> i32;
	}

	//==============================================================================
	/// 창을 보이거나 숨기기. (엔진은 장치를 다 지은 뒤에 창을 보이므로 받은 창은 아직 숨어 있다. 윈도우의 장치는 숨은 창에 넘기지 않는다, 다른 운영체제에서는 아무것도 하지 않는다)
	//==============================================================================
	#[cfg_attr(not(target_os = "windows"), allow(unused_variables))]
	fn show_window(request: &GraphicsDeviceRequest, is_shown: bool) {
		#[cfg(target_os = "windows")]
		if let NativeWindowHandle::Windows { window, .. } = request.window_handle {
			// SW_SHOWNOACTIVATE 와 SW_HIDE.
			// SAFETY: 엔진이 쥔 창이고 이 스레드가 지었다.
			unsafe {
				ShowWindow(window, if is_shown { 4 } else { 0 });
			}
		}
	}

	//==============================================================================
	/// 받은 창 하나의 확인 모두. (숨긴 채의 것을 먼저 보고, 창이 보이면 보이는 창의 것도 본다)
	//==============================================================================
	fn check_given_window(request: &GraphicsDeviceRequest, is_visible: bool) -> Result<(), String> {
		if create_window_device(request).is_none() {
			return Err(String::from("창에 넘길 수 없는 기계다"));
		}
		if !is_visible {
			check_hidden_window(request);
		}
		show_window(request, is_visible);
		check_presented_buffers(request);
		if is_visible {
			check_visible_window(request);
		}
		check_lost_device(request);
		show_window(request, false);
		Ok(())
	}

	/// 다른 스레드에 넘기는 창의 손잡이. (그 스레드는 창의 번호만 쓴다)
	struct SentWindow(NativeWindowHandle);

	// SAFETY: 엔진의 이음(Display)은 쓰지 않고 번호로 새로 잇는다.
	unsafe impl Send for SentWindow {}

	impl SentWindow {
		//==============================================================================
		/// 손잡이 꺼내기.
		//==============================================================================
		fn take(self) -> NativeWindowHandle {
			self.0
		}
	}

	/// 엔진의 프레임 고리로 그리는 씬. (정한 수를 그리면 끝난다)
	struct TestScene {
		scene_base: SceneBase,
		last_draw_count: u32,
		draw_count: u32,
	}

	impl Scene for TestScene {
		fn get_scene_base(&self) -> &SceneBase {
			&self.scene_base
		}

		fn get_scene_base_mut(&mut self) -> &mut SceneBase {
			&mut self.scene_base
		}

		fn draw(&mut self, graphic: &mut Graphic) {
			self.draw_count += 1;
			if self.draw_count == self.last_draw_count {
				Engine::get_engine().expect("엔진").exit_application();
			}
			graphic.set_fill_color(Colors::WHITE);
			graphic.draw_rect(Rect::create(20.0, 20.0, 200.0, 120.0));
		}
	}

	//==============================================================================
	/// 엔진을 돌릴 장치. (구운 셰이더가 없으면 맥에서는 그 자리에서 굽는다)
	//==============================================================================
	fn create_engine_device(request: &GraphicsDeviceRequest) -> Result<VulkanDevice, String> {
		if std::env::var_os("VANILLA_SHADER_PACK").is_some() {
			VulkanDevice::new_for_window(request)
		}
		else {
			VulkanDevice::new_for_window_with_library(request, common::create_library())
		}
	}

	//==============================================================================
	/// 엔진을 돌릴 셰이더가 있는지.
	//==============================================================================
	fn has_shaders() -> bool {
		std::env::var_os("VANILLA_SHADER_PACK").is_some() || cfg!(target_os = "macos") && common::open_reference().is_some()
	}

	//==============================================================================
	/// 시작. (엔진이 창을 지으면 받은 창으로 확인하고, 할 수 있으면 그 창에 장치를 끼워 엔진을 돌린다)
	//==============================================================================
	pub fn run() {
		let _turn = common::take_turn();
		// 끼운 장치를 보는 시험이라 OpenGL 로 그리라는 환경 변수를 듣지 않는다.
		std::env::remove_var("VANILLA_GRAPHICS_DEVICE");
		let is_visible = is_enabled("VANILLA_WINDOW_TEST_VISIBLE");
		if std::env::args().any(|argument| argument == "lose") {
			return run_losing_engine(is_visible);
		}
		if !is_visible {
			// 찍기 모드는 창을 숨긴다. (찍지는 않는다)
			std::env::set_var("VANILLA_CAPTURE_PATH", std::env::temp_dir().join("vanilla-vulkan-window.png"));
		}
		let is_checked = Rc::new(Cell::new(false));
		let monitor_slot: Rc<RefCell<Option<(VulkanMonitor, NativeWindowHandle)>>> = Rc::default();
		let (shared_is_checked, shared_monitor_slot) = (is_checked.clone(), monitor_slot.clone());
		install_graphics_device(move |request| {
			shared_is_checked.set(true);
			check_given_window(request, is_visible)?;
			if !is_visible || !has_shaders() {
				return Err(String::from("확인이 끝나 장치를 끼우지 않는다"));
			}
			let device = create_engine_device(request)?;
			*shared_monitor_slot.borrow_mut() = Some((device.get_monitor(), request.window_handle));
			Ok(Box::new(device))
		});
		let engine = Engine::new(EngineConfiguration { window_size: Vector2::create(320.0, 200.0), auto_resize_on_window_resize: true, ..EngineConfiguration::new() });
		assert!(is_checked.get(), "엔진이 맡긴 함수를 부르지 않았다");
		let monitor = monitor_slot.borrow_mut().take();
		if let Some((monitor, window)) = monitor {
			// 만질 수 있는 창이면 닫으라고 할 때까지, 아니면 이백 번 그린다.
			let is_driven = WindowControl::open(window).is_some();
			let window_address = SentWindow(window);
			let driver = is_driven.then(|| std::thread::spawn(move || drive_window(window_address.take())));
			let start = Instant::now();
			engine.run(Box::new(TestScene { scene_base: SceneBase::new(), last_draw_count: if is_driven { u32::MAX } else { 200 }, draw_count: 0 })).expect("엔진");
			let second_count = start.elapsed().as_secs_f64();
			if let Some(driver) = driver {
				driver.join().expect("창을 만지는 스레드");
			}
			let counts = monitor.read_call_counts();
			println!("엔진의 프레임 고리: {:.3} 초, 그리기 {}, 명령 버퍼 {}, 오류 {}", second_count, counts.draw_count, counts.command_buffer_count, monitor.read_error_count());
			assert!(counts.draw_count > 60, "엔진이 그리지 않았다");
			assert_eq!(monitor.read_error_count(), 0, "GPU 나 검사 층의 오류");
		}
		check_losing_engine();
		println!("창에 내기: 통과{}", if is_visible { "" } else { " (보이는 창의 확인은 하지 않음)" });
	}

	//==============================================================================
	/// 엔진이 도는 도중에 장치를 잃으면 같은 창에서 되살아나는지 보기. (다른 프로세스에서, 이벤트 루프는 한 프로세스에 하나다)
	//==============================================================================
	fn check_losing_engine() {
		if !has_shaders() {
			println!("건너뜀: 구운 셰이더가 없어 엔진을 돌리지 못한다 (VANILLA_SHADER_PACK)");
			return;
		}
		let output = std::process::Command::new(std::env::current_exe().expect("실행 파일")).arg("lose").output().expect("다시 돌리기");
		let text = String::from_utf8_lossy(&output.stderr).into_owned();
		println!("도는 도중에 장치를 잃게 한 엔진의 글:\n{}", text);
		if output.status.code() == Some(STUCK_EXIT_CODE) && !is_enabled("VANILLA_REQUIRE_WINDOW") {
			println!("건너뜀: 이 기계의 창에는 다시 그리라는 알림이 오지 않았다");
			return;
		}
		assert!(output.status.success() && text.contains("같은 창에서 되살아났다"), "엔진이 되살아나지 않았다");
	}

	//==============================================================================
	/// 서른 번째 프레임에서 장치를 잃고, 두 번 지어지지 않다가 되살아나는 엔진. (check_losing_engine 이 띄운 프로세스)
	//==============================================================================
	fn run_losing_engine(is_visible: bool) {
		std::env::set_var("VANILLA_GRAPHICS_DEVICE_LOSE_FRAME", "30");
		if !is_visible {
			std::env::set_var("VANILLA_CAPTURE_PATH", std::env::temp_dir().join("vanilla-vulkan-lose.png"));
			std::env::set_var("VANILLA_CAPTURE_FRAMES", "100000");
		}
		// 프레임이 오지 않아도 부른 쪽이 영영 기다리지 않게 한다.
		std::thread::spawn(|| {
			std::thread::sleep(Duration::from_secs(40));
			eprintln!("40 초 동안 끝나지 않았다");
			std::process::exit(STUCK_EXIT_CODE);
		});
		let window_list: Rc<RefCell<Vec<NativeWindowHandle>>> = Rc::default();
		let event_list: Rc<RefCell<Vec<GraphicContextEvent>>> = Rc::default();
		let shared_window_list = window_list.clone();
		install_graphics_device(move |request| {
			let mut window_list = shared_window_list.borrow_mut();
			window_list.push(request.window_handle);
			if [2, 3].contains(&window_list.len()) {
				return Err(String::from("드라이버가 아직 없는 척한다"));
			}
			Ok(Box::new(create_engine_device(request)?))
		});
		let engine = Engine::new(EngineConfiguration { window_size: Vector2::create(320.0, 200.0), ..EngineConfiguration::new() });
		let received_list = event_list.clone();
		let event_listener: GraphicContextEventListener = Rc::new(RefCell::new(move |event| received_list.borrow_mut().push(event)));
		engine.add_graphic_context_event_listener(&event_listener);
		engine.run(Box::new(LosingScene { scene_base: SceneBase::new(), event_list: event_list.clone(), restored_draw_count: 0 })).expect("엔진");
		assert_eq!(*event_list.borrow(), [GraphicContextEvent::Lost, GraphicContextEvent::Restored]);
		let window_list = window_list.borrow();
		assert!(window_list.len() == 4 && window_list.iter().all(|window| *window == window_list[0]), "{:?}", window_list);
		eprintln!("같은 창에서 되살아났다");
	}

	/// 되살아난 뒤 서른 번 그리고 끝나는 씬.
	struct LosingScene {
		scene_base: SceneBase,
		event_list: Rc<RefCell<Vec<GraphicContextEvent>>>,
		restored_draw_count: u32,
	}

	impl Scene for LosingScene {
		fn get_scene_base(&self) -> &SceneBase {
			&self.scene_base
		}

		fn get_scene_base_mut(&mut self) -> &mut SceneBase {
			&mut self.scene_base
		}

		fn draw(&mut self, graphic: &mut Graphic) {
			if self.event_list.borrow().last() == Some(&GraphicContextEvent::Restored) {
				self.restored_draw_count += 1;
				if self.restored_draw_count == 30 {
					Engine::get_engine().expect("엔진").exit_application();
				}
			}
			graphic.set_fill_color(Colors::WHITE);
			graphic.draw_rect(Rect::create(20.0, 20.0, 200.0, 120.0));
		}
	}
}

//==============================================================================
/// 시작. (로더가 있는 데스크탑이 아니면 볼 것이 없다)
//==============================================================================
fn main() {
	#[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
	checks::run();
}
