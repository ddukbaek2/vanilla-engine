//==============================================================================
//! 2D 그리기의 CPU 시간. (GL 을 바로 부르는 길, OpenGL 장치를 끼운 길, Metal 장치를 끼운 길)
//! - 장면 셋: 끊긴 묶음(사각형마다 섞기 모드를 바꿔 1500 번 그린다), 낱장(묶기를 끄고 그림 1500 장), 한 묶음(1500 장을 한 번에).
//! - 길마다 컨텍스트를 새로 지어 번갈아 여러 바퀴를 돌고 가운데 값을 적는다. 이 스레드의 시간과, 드라이버의 스레드까지 더한 프로세스의 시간이다.
//! - 실행: `cargo bench -p vanilla-engine-metal --bench drawcost`
//==============================================================================
#[cfg(target_os = "macos")]
#[path = "../tests/common/mod.rs"]
mod common;

#[cfg(target_os = "macos")]
mod cost {
	use super::common::{create_metal, create_opengl};
	use std::rc::Rc;
	use vanilla::core::colorspace::ColorSpace;
	use vanilla::graphicsdevice::installedgraphic::create_installed_graphic;
	use vanilla::graphicsdevice::gldevice::GlDevice;
	use vanilla::graphics3d::rendertarget::{RenderTarget, RenderTargetOptions};
	use vanilla::*;

	/// 판의 한 변.
	const VIEW_SIZE: i32 = 256;
	/// 한 프레임에 그리는 수.
	const DRAW_COUNT: usize = 1500;
	/// 재기 전에 돌리는 프레임.
	const WARM_FRAME_COUNT: usize = 60;
	/// 재는 프레임.
	const FRAME_COUNT: usize = 200;
	/// 번갈아 도는 바퀴.
	const ROUND_COUNT: usize = 5;
	/// 길의 이름.
	const PATH_NAME_LIST: [&str; 3] = ["GL 바로", "opengl-explicit", "Metal"];
	/// 장면의 이름.
	const SCENE_NAME_LIST: [&str; 3] = ["끊긴 묶음 1500", "낱장 1500", "한 묶음 1500"];

	#[repr(C)]
	struct TimeSpecification {
		second: i64,
		nanosecond: i64,
	}

	extern "C" {
		fn clock_gettime(clock: i32, time: *mut TimeSpecification) -> i32;
	}

	//==============================================================================
	/// CPU 시간. (밀리초, 이 스레드와 프로세스 전체)
	//==============================================================================
	fn read_cpu_times() -> [f64; 2] {
		// CLOCK_THREAD_CPUTIME_ID, CLOCK_PROCESS_CPUTIME_ID.
		[16, 12].map(|clock| {
			let mut time = TimeSpecification { second: 0, nanosecond: 0 };
			// SAFETY: 받을 자리를 준다.
			unsafe {
				clock_gettime(clock, &mut time);
			}
			time.second as f64 * 1000.0 + time.nanosecond as f64 / 1_000_000.0
		})
	}

	//==============================================================================
	/// 길마다의 그래픽.
	//==============================================================================
	fn create_graphic(path_index: usize) -> Graphic {
		let screen_size = [VIEW_SIZE as u32; 2];
		match path_index {
			0 => Graphic::new(create_opengl(), false, ColorSpace::Gamma),
			1 => create_installed_graphic(Box::new(GlDevice::new(create_opengl())), screen_size, ColorSpace::Gamma),
			_ => create_installed_graphic(Box::new(create_metal()), screen_size, ColorSpace::Gamma),
		}.expect("그래픽")
	}

	//==============================================================================
	/// 장면 하나의 한 프레임.
	//==============================================================================
	fn draw_scene(graphic: &mut Graphic, scene_index: usize, image_list: &[Rc<Image>; 2]) {
		graphic.set_batching_enabled(scene_index != 1);
		for index in 0..DRAW_COUNT {
			let (x, y) = ((index % 200) as f64, (index / 200) as f64);
			if scene_index == 0 {
				graphic.set_blend_mode(if index & 1 == 0 { BlendMode::Lighter } else { BlendMode::Normal });
				graphic.set_fill_color(Colors::WHITE);
				graphic.draw_rect(Rect::create(x, y, 3.0, 3.0));
			}
			else {
				graphic.draw_image(&image_list[index & usize::from(scene_index == 1)], Vector2::create(x, y * 8.0), Vector2::create(6.0, 6.0));
			}
		}
		graphic.set_blend_mode(BlendMode::Normal);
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
		let mut sample_table: Vec<Vec<[Vec<f64>; 2]>> = (0..3).map(|_| (0..3).map(|_| [Vec::new(), Vec::new()]).collect()).collect();
		for _ in 0..ROUND_COUNT {
			for path_index in 0..3 {
				let mut graphic = create_graphic(path_index);
				let image_list = [40u8, 200].map(|shade| Image::create_from_pixels(16, 16, [shade, 128, 255 - shade, 255].repeat(256)));
				let render_target = RenderTarget::new(graphic.get_gl(), VIEW_SIZE, VIEW_SIZE, true, Some(RenderTargetOptions { use_stencil: true, ..RenderTargetOptions::default() })).expect("판");
				for scene_index in 0..3 {
					for frame in 0..WARM_FRAME_COUNT + FRAME_COUNT {
						render_target.bind(graphic.get_gl());
						let start = read_cpu_times();
						graphic.apply_settings(VIEW_SIZE, VIEW_SIZE);
						draw_scene(&mut graphic, scene_index, &image_list);
						graphic.end_frame();
						unsafe {
							graphic.get_gl().flush();
						}
						let thread_time = read_cpu_times()[0] - start[0];
						unsafe {
							graphic.get_gl().finish();
						}
						let process_time = read_cpu_times()[1] - start[1];
						if frame >= WARM_FRAME_COUNT {
							sample_table[scene_index][path_index][0].push(thread_time);
							sample_table[scene_index][path_index][1].push(process_time);
						}
					}
				}
			}
		}
		println!("| 장면 | 길 | 이 스레드 (ms) | 프로세스 (ms) |");
		println!("|---|---|---|---|");
		for (scene_name, path_table) in SCENE_NAME_LIST.iter().zip(&mut sample_table) {
			for (path_name, sample_list) in PATH_NAME_LIST.iter().zip(path_table) {
				println!("| {} | {} | {:.3} | {:.3} |", scene_name, path_name, read_median(&mut sample_list[0]), read_median(&mut sample_list[1]));
			}
		}
	}
}

//==============================================================================
/// 시작. (맥에서만 뜻이 있다)
//==============================================================================
fn main() {
	#[cfg(target_os = "macos")]
	cost::run();
}
