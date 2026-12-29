//==============================================================================
//! 창에 내기의 시험. (엔진이 지은 숨긴 창에 장치를 붙이고, 넘긴 드로어블을 되읽는다)
//! - 창은 주 스레드에서만 지어지므로 시험 틀 없이 main 으로 돈다. 창은 화면에 보이지 않는다.
//! - 셰이더 없이 비우기만으로 그린다. 그래서 굽는 도구가 없는 기계에서도 돈다.
//! - 장치를 잃은 척하게 하고, 버린 뒤 같은 뷰에 새것이 붙는지와 거듭해도 레이어와 메모리가 늘지 않는지 본다.
//==============================================================================
#[cfg(target_os = "macos")]
use std::time::Instant;
#[cfg(target_os = "macos")]
use vanilla::graphicsdevice::shaderpack::{ShaderPackLibrary, ShaderTarget};
#[cfg(target_os = "macos")]
use vanilla::graphicsdevice::*;
#[cfg(target_os = "macos")]
use vanilla::{install_graphics_device, Engine, EngineConfiguration, GraphicsDeviceRequest, NativeWindowHandle, Vector2};
#[cfg(target_os = "macos")]
use vanilla_metal::MetalDevice;

#[cfg(target_os = "macos")]
const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
#[cfg(target_os = "macos")]
const GREEN: [f32; 4] = [0.0, 1.0, 0.0, 0.5];
#[cfg(target_os = "macos")]
const BLUE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

//==============================================================================
/// 판의 패스 열기. (색을 주면 비우며, 없으면 이어서)
//==============================================================================
#[cfg(target_os = "macos")]
fn open_pass(device: &MetalDevice, target: Option<RenderTargetHandle>, clear_color: Option<[f32; 4]>) {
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
/// 넘긴 드로어블의 한 화소. (왼쪽 위에서 잰 자리, 빨강 초록 파랑 알파)
//==============================================================================
#[cfg(target_os = "macos")]
fn read_presented_pixel(presented: &([u32; 2], Vec<u8>), x: u32, y: u32) -> [u8; 4] {
	let ([width, _], bytes) = presented;
	let index = (y * width + x) as usize * 4;
	[bytes[index + 2], bytes[index + 1], bytes[index], bytes[index + 3]]
}

//==============================================================================
/// 화면을 그리는 도중에 옮기고 읽어도 언제나 그때까지 그린 것이 온다. (장치는 앞 프레임을 보고 어느 패스를 닫으면서 풀지 정한다, 프레임의 꼴이 바뀌어도 같은지 본다)
/// - 패스마다 화면을 다른 색으로 덮는다. 프레임의 꼴은 글자의 줄이다: p 는 패스, c 는 같은 크기로 옮기기, s 는 절반으로 줄여 옮기기, r 은 읽기.
//==============================================================================
#[cfg(target_os = "macos")]
fn check_screen_copies(device: &MetalDevice, [width, height]: [u32; 2]) {
	let sampler = SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::ClampToEdge);
	let texture = device.create_texture(&TextureDescriptor::new_target_plane("Window test", TextureFormat::Rgba8Unorm, [width, height], sampler)).unwrap();
	let target = device.create_render_target(&RenderTargetDescriptor { label: "Window test", colors: &[Some(RenderTargetAttachment::new_plane(texture))], depth_stencil: None, resolve_source: None }).unwrap();
	let half = [width as i32 / 2, height as i32 / 2];
	for (frame_index, plan) in ["p", "pcpspc", "pcpspc", "p", "prpcp", "pcpspc", "ppp", "pcpcpcpc", "pcpcpcp", "prs", "p", "cp"].into_iter().enumerate() {
		device.begin_frame([width, height]).unwrap();
		let mut color = [0u8; 4];
		for (step_index, step) in plan.chars().enumerate() {
			let place = format!("프레임 {} ({}) 의 {} 번째", frame_index, plan, step_index);
			let read = |source: Option<RenderTargetHandle>, x: i32, y: i32| {
				let mut bytes = [0u8; 4];
				device.read_target(source, 0, [x, y, 1, 1], TextureFormat::Rgba8Unorm, &mut bytes).unwrap();
				bytes
			};
			match step {
				'p' => {
					color = [step_index as u8 * 20 + 15, frame_index as u8 * 20 + 5, 200, 255];
					open_pass(device, None, (step_index == 0).then_some(BLUE));
					device.clear_rect([0, 0, width as i32, height as i32], &[Some(color.map(|value| f32::from(value) / 255.0))], [true; 4], None, None);
					device.end_pass();
				}
				'r' => {
					assert_eq!(read(None, 7, 9), color, "{}", place);
				}
				_ => {
					let source_rect = [4, 6, 4 + half[0], 6 + half[1]];
					let target_rect = if step == 'c' { source_rect } else { [4, 6, 4 + half[0] / 2, 6 + half[1] / 2] };
					device.blit(&BlitDescriptor::new_color(None, source_rect, Some(target), target_rect));
					// 아직 아무것도 그리지 않은 화면은 정해지지 않은 값이다.
					if step_index > 0 {
						assert_eq!(read(Some(target), 5, 7), color, "{}", place);
					}
				}
			}
		}
		device.end_frame().unwrap();
		let presented = device.read_presented_screen().unwrap();
		assert_eq!(read_presented_pixel(&presented, width / 2, height / 2), color, "프레임 {} ({})", frame_index, plan);
	}
	device.delete_render_target(target);
	device.delete_texture(texture);
}

//==============================================================================
/// 패스 가운데에 GPU 시간 재기를 끝내고 더 그리지 않은 채 닫아도, 그 프레임에 그린 것이 넘어간다. (프레임 프로파일러가 프레임의 끝에서 그렇게 부른다)
/// - 프레임마다 다른 색으로 덮는다. 앞 프레임에서 푼 그림이 남아 보이면 색이 어긋난다.
///
/// # 인자
/// - `pass_count`: 프레임의 화면 패스 수. (마지막 것에서 재기를 끝낸다)
//==============================================================================
#[cfg(target_os = "macos")]
fn check_timed_screen(device: &MetalDevice, [width, height]: [u32; 2], pass_count: u8) {
	let mut timer = None;
	for frame_index in 0..5u8 {
		device.begin_frame([width, height]).unwrap();
		timer = device.begin_timer(timer);
		let mut color = [0u8; 4];
		for pass_index in 0..pass_count {
			color = [frame_index * 40 + 15, pass_index * 60 + 5, 200, 255];
			open_pass(device, None, (pass_index == 0).then_some(BLUE));
			device.clear_rect([0, 0, width as i32, height as i32], &[Some(color.map(|value| f32::from(value) / 255.0))], [true; 4], None, None);
			if pass_index + 1 == pass_count {
				device.end_timer();
			}
			device.end_pass();
		}
		device.end_frame().unwrap();
		let presented = device.read_presented_screen().unwrap();
		assert_eq!(read_presented_pixel(&presented, width / 2, height / 2), color, "재는 프레임 {}, 패스 {} 개", frame_index, pass_count);
	}
	device.delete_timer(timer.expect("재기"));
}

//==============================================================================
/// 받은 창마다의 확인. (표본 수마다 새 장치를 붙였다 뗀다)
//==============================================================================
#[cfg(target_os = "macos")]
fn check_window(request: &GraphicsDeviceRequest) {
	let [width, height] = request.screen_size;
	for expected_sample_count in [4u32, 2, 1] {
		let mut request = request.clone();
		request.sample_count = expected_sample_count;
		let device = MetalDevice::new_for_window_with_library(&request, ShaderPackLibrary::new(ShaderTarget::Msl)).expect("창에 붙는 장치");
		let signature = device.read_target_signature(None);
		assert_eq!(u32::from(signature.sample_count), expected_sample_count, "화면의 표본 수");
		device.keep_presented_screen();

		// 화면에 그리지 않은 프레임은 넘기지 않는다.
		device.begin_frame([width, height]).unwrap();
		device.end_frame().unwrap();
		assert!(device.read_presented_screen().is_none(), "그리지 않은 프레임을 넘겼다");

		// 비우고, 왼쪽 아래를 칠하고, 읽고, 이어서 오른쪽 위를 칠한다.
		device.begin_frame([width, height]).unwrap();
		open_pass(&device, None, Some(RED));
		device.clear_rect([0, 0, 40, 30], &[Some(GREEN)], [true; 4], None, None);
		device.end_pass();
		let mut bytes = [0u8; 4];
		device.read_target(None, 0, [39, 29, 1, 1], TextureFormat::Rgba8Unorm, &mut bytes).unwrap();
		assert_eq!(bytes, [0, 255, 0, 128], "화면 읽기는 왼쪽 아래에서 잰다");
		open_pass(&device, None, None);
		device.clear_rect([width as i32 - 20, height as i32 - 10, 20, 10], &[Some(BLUE)], [true; 4], None, None);
		device.end_pass();
		device.end_frame().unwrap();
		let presented = device.read_presented_screen().expect("넘긴 드로어블");
		assert_eq!(presented.0, [width, height], "드로어블의 크기");
		for (x, y, expected_pixel, place) in [
			(0, 0, [255, 0, 0, 255], "왼쪽 위"),
			(0, height - 1, [0, 255, 0, 255], "왼쪽 아래"),
			(39, height - 30, [0, 255, 0, 255], "왼쪽 아래 네모의 끝"),
			(40, height - 30, [255, 0, 0, 255], "네모의 오른쪽 밖"),
			(39, height - 31, [255, 0, 0, 255], "네모의 위쪽 밖"),
			(width - 1, 0, [0, 0, 255, 255], "오른쪽 위"),
			(width - 20, 9, [0, 0, 255, 255], "오른쪽 위 네모의 끝"),
			(width - 21, 9, [255, 0, 0, 255], "오른쪽 위 네모의 왼쪽 밖"),
		] {
			assert_eq!(read_presented_pixel(&presented, x, y), expected_pixel, "표본 {}, {}", expected_sample_count, place);
		}

		// 앞 프레임의 화면은 남지 않는다. 비우지 않은 자리는 늘 검정이다.
		device.begin_frame([width, height]).unwrap();
		open_pass(&device, None, None);
		device.clear_rect([0, 0, 40, 30], &[Some(GREEN)], [true; 4], None, None);
		device.end_pass();
		device.end_frame().unwrap();
		let presented = device.read_presented_screen().expect("넘긴 드로어블");
		assert_eq!([read_presented_pixel(&presented, 10, 10), read_presented_pixel(&presented, 10, height - 10)], [[0, 0, 0, 255], [0, 255, 0, 255]]);

		// 레이어는 창의 크기와 배율과 색 공간을 따르고, 화면의 크기가 바뀌면 드로어블도 바뀐다.
		let (drawable_size, scale_factor, frame, is_window_color_space) = device.read_layer_values().expect("레이어");
		assert_eq!(drawable_size, [f64::from(width), f64::from(height)]);
		assert_eq!(scale_factor, request.scale_factor);
		assert_eq!(frame, [0.0, 0.0, f64::from(width) / scale_factor, f64::from(height) / scale_factor]);
		assert!(is_window_color_space, "레이어의 색 공간이 창의 것이 아니다");
		// 뷰의 크기가 바뀌면 다음 프레임 머리에서 레이어도 바뀐다. (창 라이브러리가 받은 크기와 같이 온다)
		let NativeWindowHandle::MacOs { view } = request.window_handle else {
			panic!("맥의 창이 아니다");
		};
		// SAFETY: 엔진이 쥔 창의 뷰이고 주 스레드다.
		let view = unsafe { &*view.cast::<objc2_app_kit::NSView>() };
		let first_size = view.frame().size;
		view.setFrameSize(objc2_core_foundation::CGSize { width: 100.0, height: 50.0 });
		device.begin_frame([(100.0 * scale_factor) as u32, (50.0 * scale_factor) as u32]).unwrap();
		device.end_frame().unwrap();
		let (drawable_size, _, frame, _) = device.read_layer_values().expect("레이어");
		assert_eq!((drawable_size, frame), ([100.0 * scale_factor, 50.0 * scale_factor], [0.0, 0.0, 100.0, 50.0]), "뷰의 크기를 따르지 않는다");
		view.setFrameSize(first_size);
		for size in [[200, 100], [64, 300], [width, height]] {
			device.begin_frame(size).unwrap();
			open_pass(&device, None, Some(BLUE));
			device.end_pass();
			device.end_frame().unwrap();
			let presented = device.read_presented_screen().expect("크기를 바꾼 뒤의 드로어블");
			assert_eq!(presented.0, size);
			assert_eq!(read_presented_pixel(&presented, size[0] - 1, size[1] - 1), [0, 0, 255, 255]);
		}

		// 표본 하나인 판에서 화면으로 옮긴 프레임도 넘긴다.
		if expected_sample_count == 1 {
			let surface = device.create_surface(&SurfaceDescriptor { label: "Window test", format: TextureFormat::Rgba8Unorm, size: [width, height], sample_count: 1 }).unwrap();
			let target = device.create_render_target(&RenderTargetDescriptor { label: "Window test", colors: &[Some(RenderTargetAttachment::Surface(surface))], depth_stencil: None, resolve_source: None }).unwrap();
			device.begin_frame([width, height]).unwrap();
			open_pass(&device, Some(target), Some(GREEN));
			device.end_pass();
			let rect = [0, 0, width as i32, height as i32];
			device.blit(&BlitDescriptor { source: Some(target), source_attachment_index: 0, target: None, target_attachment_index: 0, source_rect: rect, target_rect: rect, is_color: true, is_depth: false, is_stencil: false, is_linear: false });
			device.end_frame().unwrap();
			assert_eq!(read_presented_pixel(&device.read_presented_screen().unwrap(), 3, 3), [0, 255, 0, 255]);
		}
		check_screen_copies(&device, [width, height]);
		check_timed_screen(&device, [width, height], 1);
		check_timed_screen(&device, [width, height], 2);
		assert_eq!(device.read_error_count(), 0, "GPU 의 오류");
	}

	// 보이지 않는 창에는 넘기지 않고, 드로어블을 기다리며 서지도 않는다. 수직 동기를 켰으면 주사율만큼 쉰다.
	for use_vertical_sync in [true, false] {
		let mut request = request.clone();
		request.use_vertical_sync = use_vertical_sync;
		let device = MetalDevice::new_for_window_with_library(&request, ShaderPackLibrary::new(ShaderTarget::Msl)).expect("창에 붙는 장치");
		let start_instant = Instant::now();
		for _ in 0..30 {
			device.begin_frame([width, height]).unwrap();
			open_pass(&device, None, Some(RED));
			device.end_pass();
			device.end_frame().unwrap();
		}
		let second_count = start_instant.elapsed().as_secs_f64();
		eprintln!("숨긴 창 30 프레임, 수직 동기 {}: {:.3} 초", use_vertical_sync, second_count);
		assert!(second_count < 2.0, "숨긴 창에서 드로어블을 기다렸다");
		assert!(!use_vertical_sync || second_count > 0.08, "넘기지 않는 프레임이 쉬지 않고 돌았다");
	}

	// 맥의 창이 아니면 까닭을 준다.
	let mut request = request.clone();
	request.window_handle = NativeWindowHandle::Wayland { display: std::ptr::null_mut(), surface: std::ptr::null_mut() };
	assert!(MetalDevice::new_for_window_with_library(&request, ShaderPackLibrary::new(ShaderTarget::Msl)).err().is_some_and(|error| error.contains("맥의 창이 아닙니다")));
}

//==============================================================================
/// 장치를 잃으면 그 프레임을 끝까지 받고 닫을 때 알리며, 버리면 레이어가 떨어져 같은 뷰에 새 장치가 붙는다. (쉰 번)
//==============================================================================
#[cfg(target_os = "macos")]
fn check_lost_device(request: &GraphicsDeviceRequest) {
	let NativeWindowHandle::MacOs { view } = request.window_handle else {
		panic!("맥의 창이 아니다");
	};
	// SAFETY: 엔진이 쥔 창의 뷰이고 주 스레드다. layer 와 sublayers 는 받는 것이 없다.
	let count_layers = || unsafe {
		let view = &*view.cast::<objc2_app_kit::NSView>();
		let root_layer: Option<objc2::rc::Retained<objc2_quartz_core::CALayer>> = objc2::msg_send![view, layer];
		let layer_list: Option<objc2::rc::Retained<objc2_foundation::NSObject>> = objc2::msg_send![&root_layer.expect("뿌리 레이어"), sublayers];
		layer_list.map_or(0usize, |layer_list| objc2::msg_send![&layer_list, count])
	};
	let mut request = request.clone();
	request.use_vertical_sync = false;
	let first_layer_count = count_layers();
	let mut byte_count_list = Vec::new();
	// 엔진의 프레임 고리처럼 한 번마다 자동으로 놓이는 물건을 비운다.
	(0..50).for_each(|index| objc2::rc::autoreleasepool(|_| {
		let device = MetalDevice::new_for_window_with_library(&request, ShaderPackLibrary::new(ShaderTarget::Msl)).expect("잃은 뒤 같은 뷰에 새 장치를 붙이지 못했다");
		device.keep_presented_screen();
		assert_eq!(count_layers(), first_layer_count + 1, "레이어는 하나만 붙는다");
		device.begin_frame(request.screen_size).unwrap();
		open_pass(&device, None, Some(if index % 2 == 0 { RED } else { BLUE }));
		assert!(device.lose_device());
		// 잃은 줄 모르는 게임의 나머지 프레임. 멈추지 않고 받는다.
		device.clear_rect([0, 0, 10, 10], &[Some(GREEN)], [true; 4], None, None);
		device.end_pass();
		device.flush();
		assert_eq!(device.end_frame(), Err(DeviceError::DeviceLost), "프레임을 닫을 때 알리지 않았다");
		assert_eq!(device.begin_frame(request.screen_size), Err(DeviceError::DeviceLost), "프레임을 열 때 알리지 않았다");
		byte_count_list.push(device.read_allocated_byte_count());
		drop(device);
		assert_eq!(count_layers(), first_layer_count, "버린 장치의 레이어가 남았다");
		// 떼어 낸 레이어의 드로어블은 트랜잭션이 나갈 때 놓인다. 엔진에서는 이벤트 루프가 한 바퀴마다 내보낸다.
		objc2_quartz_core::CATransaction::flush();
	}));
	eprintln!("쉰 번 잃음: 장치가 잡은 바이트 {} -> {}", byte_count_list[4], byte_count_list[49]);
	assert!(byte_count_list[49] <= byte_count_list[4] + 1024 * 1024, "거듭 잃으면 메모리가 는다: {:?}", byte_count_list);
}

//==============================================================================
/// 시작.
//==============================================================================
#[cfg(target_os = "macos")]
fn main() {
	// 끼운 장치를 보는 시험이라 OpenGL 로 그리라는 환경 변수를 듣지 않는다.
	std::env::remove_var("VANILLA_GRAPHICS_DEVICE");
	// 찍기 모드는 창을 숨기고 독 아이콘과 포커스를 가져가지 않는다. (찍지는 않는다)
	std::env::set_var("VANILLA_CAPTURE_PATH", std::env::temp_dir().join("vanilla-metal-window.png"));
	let is_checked = std::rc::Rc::new(std::cell::Cell::new(false));
	let shared_is_checked = is_checked.clone();
	install_graphics_device(move |request| {
		check_window(request);
		check_lost_device(request);
		shared_is_checked.set(true);
		Err(String::from("확인이 끝나 장치를 끼우지 않는다"))
	});
	let _engine = Engine::new(EngineConfiguration { window_size: Vector2::create(320.0, 200.0), ..EngineConfiguration::new() });
	assert!(is_checked.get(), "엔진이 맡긴 함수를 부르지 않았다");
	println!("창에 내기: 통과");
}

//==============================================================================
/// 맥이 아니면 볼 것이 없다.
//==============================================================================
#[cfg(not(target_os = "macos"))]
fn main() {}
