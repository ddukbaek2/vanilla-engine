//==============================================================================
//! 창에 내기의 시험. (엔진이 지은 창에 장치를 붙이고, 넘긴 버퍼를 화면 텍스처와 견준다)
//! - 창은 주 스레드에서만 지어지므로 시험 틀 없이 main 으로 돈다. 처음의 확인은 숨긴 창이고, 셰이더 없이 비우기만으로 그린다.
//! - 환경 변수 VANILLA_WINDOW_TEST_VISIBLE=1 이면 창을 화면에 보이고 크기 바꾸기, 접기, 되돌리기, 기다리는 시간까지 본다. (윈도우의 자동 확인 기계에서 켠다. 사람이 쓰는 화면에는 창이 뜬다)
//!   이어서 구운 셰이더가 있으면(VANILLA_SHADER_PACK) 엔진의 프레임 고리로 몇 초 돌리며 같은 것을 한다.
//! - 구운 셰이더가 있으면 창을 보이든 아니든, 엔진이 도는 도중에 장치를 잃게 하고 두 번 지어지지 않게 한 뒤 같은 창에서 되살아나는지 본다.
//! - 장치는 윈도우의 물음(RemoveDevice)으로 진짜로 잃는다. 그것을 받지 않는 기계(와인)에서는 장치가 잃은 척한다.
//! - 스왑체인을 짓지 못하는 기계(창 없는 와인)에서는 까닭을 적고 건너뛴다. VANILLA_REQUIRE_WINDOW=1 이면 실패한다.
//==============================================================================
#[cfg(target_os = "windows")]
mod checks {
	use std::cell::{Cell, RefCell};
	use std::rc::Rc;
	use std::time::{Duration, Instant};
	use vanilla::graphicsdevice::shaderpack::{ShaderPackLibrary, ShaderTarget};
	use vanilla::graphicsdevice::*;
	use vanilla::{install_graphics_device, Colors, Engine, EngineConfiguration, Graphic, GraphicContextEvent, GraphicContextEventListener, GraphicsDeviceRequest, NativeWindowHandle, Rect, Scene, SceneBase, Vector2};
	use vanilla_directx12::{DirectX12Device, DirectX12Monitor};
	use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
	use windows::Win32::UI::WindowsAndMessaging::*;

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
	fn open_pass(device: &DirectX12Device, target: Option<RenderTargetHandle>, clear_color: Option<[f32; 4]>) {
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
	fn draw_pattern_frame(device: &DirectX12Device, size: [u32; 2], step: u32) -> bool {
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
	/// 창에 붙는 장치. (스왑체인을 짓지 못하는 기계면 None)
	//==============================================================================
	fn create_window_device(request: &GraphicsDeviceRequest) -> Option<DirectX12Device> {
		match DirectX12Device::new_for_window_with_library(request, ShaderPackLibrary::new(ShaderTarget::Dxil)) {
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
		for expected_sample_count in [4u32, 2, 1] {
			let mut request = request.clone();
			request.sample_count = expected_sample_count;
			let device = create_window_device(&request).expect("앞서 지었다");
			println!("{}, 화면의 표본 {}", device.get_adapter_name(), expected_sample_count);
			assert_eq!(u32::from(device.read_target_signature(None).sample_count), expected_sample_count, "화면의 표본 수");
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
				assert!(draw_pattern_frame(&device, size, step as u32), "크기를 바꾼 뒤 넘기지 않았다. {:?}", size);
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
		// 넘기지 않는 프레임은 수직 동기를 껐어도 주사율만큼 쉰다.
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
			assert_eq!(device.read_window_values().map(|(_, count)| count), Some(0), "숨긴 창에 넘겼다");
			assert!(second_count < 3.0, "숨긴 창에서 화면을 기다렸다");
			assert!(second_count > 0.08, "넘기지 않는 프레임이 쉬지 않고 돌았다");
		}

		// 윈도우의 창이 아니면 까닭을 준다.
		let mut request = request.clone();
		request.window_handle = NativeWindowHandle::Wayland { display: std::ptr::null_mut(), surface: std::ptr::null_mut() };
		assert!(DirectX12Device::new_for_window_with_library(&request, ShaderPackLibrary::new(ShaderTarget::Dxil)).err().is_some_and(|error| error.contains("윈도우의 창이 아닙니다")));
	}

	//==============================================================================
	/// 창 안쪽의 크기.
	//==============================================================================
	fn read_client_size(window: HWND) -> [u32; 2] {
		let mut rect = RECT::default();
		// SAFETY: 엔진이 쥔 창이다.
		unsafe {
			GetClientRect(window, &mut rect).expect("창의 크기");
		}
		[(rect.right - rect.left).max(0) as u32, (rect.bottom - rect.top).max(0) as u32]
	}

	//==============================================================================
	/// 보이는 창의 확인. (크기 바꾸기, 접기, 되돌리기, 화면을 기다리는 시간)
	//==============================================================================
	fn check_visible_window(request: &GraphicsDeviceRequest, window: HWND) {
		// SAFETY: 엔진이 쥔 창이고 이 스레드가 지었다.
		let show = |command: SHOW_WINDOW_CMD| unsafe {
			let _ = ShowWindow(window, command);
		};
		for use_vertical_sync in [true, false] {
			let mut request = request.clone();
			request.use_vertical_sync = use_vertical_sync;
			request.screen_size = read_client_size(window);
			let device = create_window_device(&request).expect("보이는 창");
			let run = |title: &str, frame_count: u32| {
				let size = read_client_size(window);
				let start = Instant::now();
				let mut presented_count = 0;
				let mut longest = Duration::ZERO;
				for _ in 0..frame_count {
					let frame_start = Instant::now();
					device.begin_frame(if size.contains(&0) { request.screen_size } else { size }).unwrap();
					open_pass(&device, None, Some(BLUE));
					device.end_pass();
					let previous_count = device.read_window_values().map_or(0, |(_, count)| count);
					device.end_frame().unwrap();
					presented_count += u32::from(device.read_window_values().is_some_and(|(_, count)| count != previous_count));
					longest = longest.max(frame_start.elapsed());
				}
				println!("보이는 창, 수직 동기 {}, {} {:?}: {} 프레임 가운데 {} 을 넘김, {:.3} 초, 가장 긴 것 {:.1} ms", use_vertical_sync, title, size, frame_count, presented_count, start.elapsed().as_secs_f64(), longest.as_secs_f64() * 1000.0);
				assert!(longest < Duration::from_millis(900), "화면을 기다리다 섰다");
				presented_count
			};
			// 첫 프레임부터 넘어간다.
			assert_eq!(run("처음", 1), 1);
			assert!(run("그대로", 120) >= 118);
			for size in [[500, 400], [900, 300], [300, 600]] {
				// SAFETY: 위와 같다.
				unsafe {
					SetWindowPos(window, None, 0, 0, size[0], size[1], SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE).expect("크기 바꾸기");
				}
				assert!(run("크기를 바꾼 뒤", 30) >= 28);
			}
			// 창의 모서리를 끌 때처럼 거의 프레임마다 바뀌어도 버퍼가 따라온다.
			let error_count = device.get_monitor().read_error_count();
			for index in 0..60 {
				// SAFETY: 위와 같다.
				unsafe {
					SetWindowPos(window, None, 0, 0, 400 + index * 7, 300 + index % 9 * 11, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE).expect("크기 바꾸기");
				}
				run("끄는 동안", 1 + index as u32 % 3);
			}
			assert_eq!(device.get_monitor().read_error_count(), error_count, "크기를 바꾸다 오류가 났다");
			show(SW_SHOWMINNOACTIVE);
			assert_eq!(run("접은 동안", 30), 0, "접은 창에 넘겼다");
			show(SW_SHOWNOACTIVATE);
			assert!(run("되돌린 뒤", 30) >= 28);
			device.keep_presented_screen();
			assert!(draw_pattern_frame(&device, read_client_size(window), 3), "보이는 창에 넘기지 않았다");
			device.wait_idle();
			assert_eq!(device.get_monitor().read_error_count(), 0, "GPU 나 검사 층의 오류");
		}
	}

	//==============================================================================
	/// 장치를 잃으면 그 프레임을 끝까지 받고 닫을 때 알리며, 같은 창에 새 장치를 붙일 수 있다.
	//==============================================================================
	fn check_lost_device(request: &GraphicsDeviceRequest) {
		for is_inside_frame in [false, true] {
			let device = create_window_device(request).expect("앞서 지었다");
			device.keep_presented_screen();
			// 지우지 않은 채 장치를 버리는 고정 버퍼. (하나라도 남으면 잃은 장치를 붙들어 새 장치를 짓지 못한다)
			for kind in [BufferKind::Vertex, BufferKind::Index] {
				device.create_buffer(&BufferDescriptor { label: "Window test", kind, update: BufferUpdate::Rarely, byte_count: 1024, initial_bytes: Some(&[7; 1024]) }).expect("고정 버퍼");
			}
			draw_pattern_frame(&device, request.screen_size, 1);
			if is_inside_frame {
				device.begin_frame(request.screen_size).unwrap();
				open_pass(&device, None, Some(RED));
			}
			let is_removed = device.remove_device();
			assert!(is_removed || !is_enabled("VANILLA_REQUIRE_WINDOW"), "장치를 진짜로 잃게 하지 못했다");
			if !is_removed {
				assert!(device.lose_device());
			}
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
			println!("장치를 잃음 (프레임 안 {}, {}): 알렸고, 같은 창에 새 장치를 붙였다", is_inside_frame, if is_removed { "진짜로" } else { "척하기로" });
		}
	}

	//==============================================================================
	/// 받은 창 하나의 확인 모두. (숨긴 채의 것을 먼저 보고, 켰으면 창을 보인 채 나머지를 본다)
	//==============================================================================
	fn check_given_window(request: &GraphicsDeviceRequest, window: HWND, is_visible: bool) -> Result<(), String> {
		if create_window_device(request).is_none() {
			return Err(String::from("스왑체인을 짓지 못하는 기계다"));
		}
		check_hidden_window(request);
		// SAFETY: 엔진이 쥔 창이고 이 스레드가 지었다.
		let show = |command: SHOW_WINDOW_CMD| unsafe {
			let _ = ShowWindow(window, command);
		};
		if is_visible {
			show(SW_SHOWNOACTIVATE);
		}
		check_presented_buffers(request);
		if is_visible {
			check_visible_window(request, window);
		}
		check_lost_device(request);
		show(SW_HIDE);
		Ok(())
	}

	/// 엔진의 프레임 고리로 돌 때의 씬.
	struct TestScene {
		scene_base: SceneBase,
	}

	impl Scene for TestScene {
		fn get_scene_base(&self) -> &SceneBase {
			&self.scene_base
		}

		fn get_scene_base_mut(&mut self) -> &mut SceneBase {
			&mut self.scene_base
		}

		fn draw(&mut self, graphic: &mut Graphic) {
			graphic.set_fill_color(Colors::WHITE);
			graphic.draw_rect(Rect::create(20.0, 20.0, 200.0, 120.0));
		}
	}

	//==============================================================================
	/// 다른 스레드에서 창을 만지기. (엔진의 프레임 고리가 도는 동안, 차례대로 하나씩 하고 끝에 닫으라고 한다)
	//==============================================================================
	fn drive_window(window_address: usize) {
		let window = HWND(window_address as *mut std::ffi::c_void);
		// SAFETY: 손잡이로 부탁만 한다. 창이 먼저 닫혔으면 실패하고 그만이다.
		unsafe {
			let resize = |width: i32, height: i32| {
				let _ = SetWindowPos(window, None, 0, 0, width, height, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
			};
			let pause = || std::thread::sleep(Duration::from_millis(700));
			pause();
			resize(640, 480);
			pause();
			let _ = ShowWindowAsync(window, SW_SHOWMINNOACTIVE);
			pause();
			let _ = ShowWindowAsync(window, SW_SHOWNOACTIVATE);
			pause();
			let _ = ShowWindowAsync(window, SW_MAXIMIZE);
			pause();
			let _ = ShowWindowAsync(window, SW_RESTORE);
			pause();
			resize(400, 700);
			pause();
			let _ = PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0));
		}
	}

	//==============================================================================
	/// 시작. (엔진이 창을 지으면 받은 창으로 확인하고, 할 수 있으면 그 창에 장치를 끼워 엔진을 돌린다)
	//==============================================================================
	pub fn run() {
		// 끼운 장치를 보는 시험이라 OpenGL 로 그리라는 환경 변수를 듣지 않는다.
		std::env::remove_var("VANILLA_GRAPHICS_DEVICE");
		let is_visible = is_enabled("VANILLA_WINDOW_TEST_VISIBLE");
		if std::env::args().any(|argument| argument == "lose") {
			return run_losing_engine(is_visible);
		}
		if !is_visible {
			// 찍기 모드는 창을 숨긴다. (찍지는 않는다)
			std::env::set_var("VANILLA_CAPTURE_PATH", std::env::temp_dir().join("vanilla-directx12-window.png"));
		}
		let is_checked = Rc::new(Cell::new(false));
		let monitor_slot: Rc<RefCell<Option<(DirectX12Monitor, usize)>>> = Rc::default();
		let (shared_is_checked, shared_monitor_slot) = (is_checked.clone(), monitor_slot.clone());
		install_graphics_device(move |request| {
			let NativeWindowHandle::Windows { window, .. } = request.window_handle else {
				panic!("윈도우의 창이 아니다");
			};
			shared_is_checked.set(true);
			check_given_window(request, HWND(window), is_visible)?;
			if !is_visible {
				return Err(String::from("확인이 끝나 장치를 끼우지 않는다"));
			}
			let device = DirectX12Device::new_for_window(request)?;
			*shared_monitor_slot.borrow_mut() = Some((device.get_monitor(), window as usize));
			Ok(Box::new(device))
		});
		let engine = Engine::new(EngineConfiguration { window_size: Vector2::create(320.0, 200.0), auto_resize_on_window_resize: true, ..EngineConfiguration::new() });
		assert!(is_checked.get(), "엔진이 맡긴 함수를 부르지 않았다");
		let Some((monitor, window_address)) = monitor_slot.borrow().clone() else {
			check_losing_engine();
			println!("창에 내기: 통과 (보이는 창의 프레임 고리로는 돌리지 않음)");
			return;
		};
		let driver = std::thread::spawn(move || drive_window(window_address));
		engine.run(Box::new(TestScene { scene_base: SceneBase::new() })).expect("엔진");
		driver.join().expect("창을 만지는 스레드");
		let counts = monitor.read_call_counts();
		println!("엔진의 프레임 고리: 그리기 {}, 명령 목록 {}, 오류 {}", counts.draw_count, counts.command_list_count, monitor.read_error_count());
		// 와인의 창 없는 드라이버는 다시 그리라는 알림을 가끔 주지 않는다.
		assert!(counts.draw_count > 60 || !is_enabled("VANILLA_REQUIRE_WINDOW"), "엔진이 그리지 않았다");
		assert_eq!(monitor.read_error_count(), 0, "GPU 나 검사 층의 오류");

		check_losing_engine();
		println!("창에 내기: 통과");
	}

	//==============================================================================
	/// 엔진이 도는 도중에 장치를 잃으면 같은 창에서 되살아나는지 보기. (다른 프로세스에서, 이벤트 루프는 한 프로세스에 하나다)
	//==============================================================================
	fn check_losing_engine() {
		if std::env::var_os("VANILLA_SHADER_PACK").is_none() {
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
			std::env::set_var("VANILLA_CAPTURE_PATH", std::env::temp_dir().join("vanilla-directx12-lose.png"));
			std::env::set_var("VANILLA_CAPTURE_FRAMES", "100000");
		}
		// 프레임이 오지 않아도 부른 쪽이 영영 기다리지 않게 한다. (와인의 창 없는 드라이버는 다시 그리라는 알림을 가끔 주지 않는다)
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
			Ok(Box::new(DirectX12Device::new_for_window(request)?))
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
/// 시작. (윈도우가 아니면 볼 것이 없다)
//==============================================================================
fn main() {
	#[cfg(target_os = "windows")]
	checks::run();
}
