//==============================================================================
//! 2D 그리기의 CPU 시간. (GL 을 바로 부르는 길, OpenGL 장치를 끼운 길, 아무것도 하지 않는 빈 장치를 끼운 길, DirectX 12 장치를 끼운 길)
//! - 장면 셋은 backends/metal 의 것과 같다: 끊긴 묶음(사각형마다 섞기 모드를 바꿔 1500 번 그린다), 낱장(묶기를 끄고 그림 1500 장), 한 묶음(1500 장을 한 번에).
//! - 길마다 컨텍스트를 새로 지어 번갈아 여러 바퀴를 돌고 가운데 값을 적는다. 이 스레드의 시간, 드라이버의 스레드까지 더한 프로세스의 시간, 이 스레드의 벽시계 시간이다.
//!   빈 장치의 시간은 엔진의 몫이다. DirectX 12 의 시간에서 빼면 이 크레이트와 드라이버의 몫이 남는다.
//! - 이름에 '빼고' 가 든 길은 DirectX 12 장치에서 그 갈래의 Direct3D 함수를 부르지 않고 나머지 일은 그대로 한다. (DirectX12Monitor::skip_calls) '모두 빼고' 에서 빈 장치를 빼면 이 크레이트의 몫이고, 뺀 만큼 줄어든 것이 런타임과 드라이버의 몫이다.
//! - 부른 함수는 한 프레임에 명령 목록과 서술자의 함수를 부른 수다. 그리기의 수로 나누면 그리기 하나의 부름이다.
//! - 셰이더는 구운 꾸러미의 것이다. (VANILLA_SHADER_PACK, 없으면 시험의 기준 폴더) OpenGL 3.3 이 없는 기계에서는 GL 의 두 길을 뺀다.
//! - 소프트웨어 GPU(WARP)로 돌면 프로세스의 시간에 그리는 일이 모두 든다. 그때는 이 스레드의 시간만 뜻이 있다.
//! - 실행: `cargo bench -p vanilla-engine-directx12 --bench drawcost`
//==============================================================================
#[cfg(target_os = "windows")]
#[path = "../tests/common/mod.rs"]
mod common;

#[cfg(target_os = "windows")]
mod cost {
	use super::common::create_device;
	use std::ffi::{c_void, CStr};
	use std::time::{Duration, Instant};
	use testscenes::graphics::{create_cost_images, draw_cost_scene, COST_SCENE_NAME_LIST};
	use vanilla::core::colorspace::ColorSpace;
	use vanilla::graphics3d::rendertarget::{RenderTarget, RenderTargetOptions};
	use vanilla::graphicsdevice::gldevice::GlDevice;
	use vanilla::graphicsdevice::installedgraphic::create_installed_graphic;
	use vanilla::graphicsdevice::shaderpack::{ShaderPackLibrary, ShaderTarget};
	use vanilla::graphicsdevice::NullDevice;
	use vanilla::Graphic;
	use vanilla_directx12::{DirectX12Device, DirectX12Monitor};
	use windows::core::{s, w, PCSTR};
	use windows::Win32::Graphics::Gdi::{GetDC, HDC};
	use windows::Win32::Graphics::OpenGL::*;
	use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
	use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentThread};
	use windows::Win32::System::WindowsProgramming::{QueryProcessCycleTime, QueryThreadCycleTime};
	use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, WINDOW_EX_STYLE, WS_OVERLAPPEDWINDOW};

	/// 판의 한 변.
	const VIEW_SIZE: i32 = 256;
	/// 재기 전에 돌리는 프레임.
	const WARM_FRAME_COUNT: usize = 40;
	/// 재는 프레임.
	const FRAME_COUNT: usize = 100;
	/// 번갈아 도는 바퀴.
	const ROUND_COUNT: usize = 4;
	/// 갈래를 뺀 길이 도는 바퀴.
	const SKIPPED_ROUND_COUNT: usize = 2;
	/// 길의 이름과, DirectX 12 에서 부르지 않는 갈래. (첫 넷은 견주는 길이고 나머지는 몫을 가르는 길이다)
	const PATH_LIST: [(&str, &[&str]); 9] = [
		("GL 바로", &[]),
		("opengl-explicit", &[]),
		("빈 장치", &[]),
		("DirectX 12", &[]),
		("그리기 빼고", &["draws"]),
		("그리기, 파이프라인 빼고", &["draws", "pipelines"]),
		("그리기, 뿌리 인자 빼고", &["draws", "arguments"]),
		("그리기, 정점 빼고", &["draws", "vertices"]),
		("모두 빼고", &["draws", "pipelines", "arguments", "vertices", "states"]),
	];
	/// 견주는 길의 수.
	const MAIN_PATH_COUNT: usize = 4;

	//==============================================================================
	/// CPU 의 바퀴 수. (이 스레드와 프로세스 전체)
	/// - 스레드의 시간을 초로 주는 물음(GetThreadTimes)은 약 16 ms 마다 한 번씩만 늘어 한 프레임을 재지 못한다.
	//==============================================================================
	fn read_cycles() -> [u64; 2] {
		let mut cycles = [0u64; 2];
		// SAFETY: 받을 자리를 준다.
		unsafe {
			let _ = QueryThreadCycleTime(GetCurrentThread(), &mut cycles[0]);
			let _ = QueryProcessCycleTime(GetCurrentProcess(), &mut cycles[1]);
		}
		cycles
	}

	//==============================================================================
	/// 1 밀리초의 바퀴 수. (이 스레드를 쉬지 않고 돌려 벽시계와 견준다, 가장 큰 값이 끊기지 않은 때다. 세지 못하는 기계면 0)
	//==============================================================================
	fn measure_cycles_per_millisecond() -> f64 {
		(0..10).map(|_| {
			let (start, start_cycles) = (Instant::now(), read_cycles()[0]);
			while start.elapsed() < Duration::from_millis(20) {
				std::hint::spin_loop();
			}
			(read_cycles()[0] - start_cycles) as f64 / (start.elapsed().as_secs_f64() * 1000.0)
		}).fold(0.0, f64::max)
	}

	//==============================================================================
	/// 숨긴 창의 GL 3.3 코어 컨텍스트. (이 스레드의 것으로 건다, 없는 기계면 None)
	//==============================================================================
	fn create_opengl() -> Option<glow::Context> {
		type CreateContextWithAttributes = unsafe extern "system" fn(HDC, HGLRC, *const i32) -> HGLRC;
		// SAFETY: 이 스레드의 창과 컨텍스트다. 프로세스가 끝날 때까지 둔다.
		unsafe {
			let window = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("vanilla-engine drawcost"), WS_OVERLAPPEDWINDOW, 0, 0, 64, 64, None, None, None, None).ok()?;
			let device_context = GetDC(Some(window));
			let descriptor = PIXELFORMATDESCRIPTOR { nSize: std::mem::size_of::<PIXELFORMATDESCRIPTOR>() as u16, nVersion: 1, dwFlags: PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL | PFD_DOUBLEBUFFER, iPixelType: PFD_TYPE_RGBA, cColorBits: 32, cAlphaBits: 8, cDepthBits: 24, cStencilBits: 8, ..Default::default() };
			let pixel_format = ChoosePixelFormat(device_context, &descriptor);
			SetPixelFormat(device_context, pixel_format, &descriptor).ok()?;
			let first_context = wglCreateContext(device_context).ok()?;
			wglMakeCurrent(device_context, first_context).ok()?;
			let create_context: CreateContextWithAttributes = std::mem::transmute(wglGetProcAddress(s!("wglCreateContextAttribsARB"))?);
			// WGL_CONTEXT_MAJOR_VERSION_ARB, MINOR_VERSION, PROFILE_MASK, CORE_PROFILE_BIT.
			let context = create_context(device_context, HGLRC::default(), [0x2091, 3, 0x2092, 3, 0x9126, 1, 0].as_ptr());
			if context.is_invalid() {
				return None;
			}
			wglMakeCurrent(device_context, context).ok()?;
			let _ = wglDeleteContext(first_context);
			let library = GetModuleHandleW(w!("opengl32.dll")).ok()?;
			Some(glow::Context::from_loader_function_cstr(|symbol_name: &CStr| {
				let name = PCSTR(symbol_name.as_ptr().cast());
				// 1.1 의 함수는 opengl32.dll 이 바로 내준다.
				wglGetProcAddress(name).map(|function| function as *const c_void).or_else(|| GetProcAddress(library, name).map(|function| function as *const c_void)).unwrap_or(std::ptr::null())
			}))
		}
	}

	//==============================================================================
	/// 재는 장치. (꾸러미가 있으면 그것, 없으면 기준 폴더의 것)
	//==============================================================================
	fn create_directx12() -> DirectX12Device {
		match ShaderPackLibrary::find_installed(ShaderTarget::Dxil) {
			Ok(library) => DirectX12Device::new_with_library(library).expect("DirectX 12 장치"),
			Err(_) => create_device(),
		}
	}

	//==============================================================================
	/// 길마다의 그래픽과, DirectX 12 면 부름을 세는 손잡이. (그 길이 없는 기계면 None)
	//==============================================================================
	fn create_graphic(path_index: usize) -> Option<(Graphic, Option<DirectX12Monitor>)> {
		let screen_size = [VIEW_SIZE as u32; 2];
		let mut monitor = None;
		let graphic = match path_index {
			0 => Graphic::new(create_opengl()?, false, ColorSpace::Gamma),
			1 => create_installed_graphic(Box::new(GlDevice::new(create_opengl()?)), screen_size, ColorSpace::Gamma),
			2 => create_installed_graphic(Box::new(NullDevice::new(1)), screen_size, ColorSpace::Gamma),
			_ => {
				let device = create_directx12();
				monitor = Some(device.get_monitor());
				create_installed_graphic(Box::new(device), screen_size, ColorSpace::Gamma)
			}
		};
		Some((graphic.expect("그래픽"), monitor))
	}

	//==============================================================================
	/// 가운데 값.
	//==============================================================================
	fn read_median(value_list: &mut [f64]) -> f64 {
		value_list.sort_by(f64::total_cmp);
		value_list[value_list.len() / 2]
	}

	//==============================================================================
	/// 재고 표로 적기.
	//==============================================================================
	pub fn run() {
		let cycles_per_millisecond = measure_cycles_per_millisecond();
		println!("GPU: {}, 1 ms 의 바퀴 수: {:.0}", create_directx12().get_adapter_name(), cycles_per_millisecond);
		// 장면, 길, 재는 것(스레드, 프로세스, 벽시계)마다의 값.
		let mut sample_table: Vec<Vec<[Vec<f64>; 3]>> = (0..3).map(|_| PATH_LIST.iter().map(|_| [Vec::new(), Vec::new(), Vec::new()]).collect()).collect();
		// 장면과 길마다 한 프레임에 부른 함수의 수와 그리기의 수.
		let mut call_table = vec![[None; PATH_LIST.len()]; 3];
		for round in 0..ROUND_COUNT {
			for (path_index, (_, skipped_list)) in PATH_LIST.iter().enumerate().take(if round < SKIPPED_ROUND_COUNT { PATH_LIST.len() } else { MAIN_PATH_COUNT }) {
				let Some((mut graphic, monitor)) = create_graphic(path_index) else {
					continue;
				};
				let image_list = create_cost_images();
				let render_target = RenderTarget::new(graphic.get_gl(), VIEW_SIZE, VIEW_SIZE, true, Some(RenderTargetOptions { use_stencil: true, ..RenderTargetOptions::default() })).expect("판");
				for scene_index in 0..3 {
					for frame in 0..WARM_FRAME_COUNT + FRAME_COUNT {
						// 처음 프레임은 텍스처와 표가 자리를 잡으므로 그대로 부른다.
						if let (Some(monitor), 0 | 1) = (&monitor, frame) {
							monitor.skip_calls(if frame == 0 { &[] } else { skipped_list });
						}
						let start_counts = monitor.as_ref().map(DirectX12Monitor::read_call_counts);
						render_target.bind(graphic.get_gl());
						let (start, start_cycles) = (Instant::now(), read_cycles());
						graphic.apply_settings(VIEW_SIZE, VIEW_SIZE);
						draw_cost_scene(&mut graphic, scene_index, &image_list);
						graphic.end_frame();
						// SAFETY: 이 스레드의 그래픽이다.
						unsafe {
							graphic.get_gl().flush();
						}
						let (thread_cycles, wall_time) = (read_cycles()[0] - start_cycles[0], start.elapsed());
						// SAFETY: 위와 같다.
						unsafe {
							graphic.get_gl().finish();
						}
						let process_cycles = read_cycles()[1] - start_cycles[1];
						if let (Some(monitor), Some(start_counts)) = (&monitor, start_counts) {
							let counts = monitor.read_call_counts();
							call_table[scene_index][path_index] = Some((counts.function_count - start_counts.function_count, counts.draw_count - start_counts.draw_count));
						}
						if frame >= WARM_FRAME_COUNT {
							let sample_list = &mut sample_table[scene_index][path_index];
							sample_list[0].push(thread_cycles as f64 / cycles_per_millisecond.max(1.0));
							sample_list[1].push(process_cycles as f64 / cycles_per_millisecond.max(1.0));
							sample_list[2].push(wall_time.as_secs_f64() * 1000.0);
						}
					}
				}
			}
		}
		println!("| 장면 | 길 | 이 스레드 (ms) | 프로세스 (ms) | 벽시계 (ms) | 부른 함수 | 그리기 |");
		println!("|---|---|---|---|---|---|---|");
		for ((scene_name, path_table), call_list) in COST_SCENE_NAME_LIST.iter().zip(&mut sample_table).zip(&call_table) {
			for (((path_name, _), sample_list), calls) in PATH_LIST.iter().zip(path_table).zip(call_list) {
				if sample_list[0].is_empty() {
					println!("| {} | {} | 이 기계에 없음 | | | | |", scene_name, path_name);
					continue;
				}
				let [thread_time, process_time, wall_time] = sample_list.each_mut().map(|value_list| read_median(value_list));
				let [function_text, draw_text] = calls.map_or_else(Default::default, |(function_count, draw_count)| [function_count, draw_count].map(|count| count.to_string()));
				println!("| {} | {} | {:.3} | {:.3} | {:.3} | {} | {} |", scene_name, path_name, thread_time, process_time, wall_time, function_text, draw_text);
			}
		}
	}
}

//==============================================================================
/// 시작. (윈도우에서만 뜻이 있다)
//==============================================================================
fn main() {
	#[cfg(target_os = "windows")]
	cost::run();
}
