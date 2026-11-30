//==============================================================================
//! 툰 후처리 FXAA 와 대비 적응 샤픈의 찍기 시험. (원본 tests/graphics3d/toonfxaachrome.test.mjs 와 같은 장면, 같은 검사)
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 MSAA 없이 기운 상자를 ToonPostProcess 로 320 x 200 프레임버퍼(RGBA8)에 그린다.
//! - FXAA 를 켜지 않으면 set_fxaa 를 부르지 않은 후처리와 화소가 같고, 켰다 끄면 다시 같다.
//! - FXAA 를 켜면 모서리 둘레 화소만 바뀌고(바탕 한가운데와 상자 면 한가운데는 그대로), 계단의 중간 밝기 화소가 는다.
//! - 샤픈 세기를 주면 FXAA 만 켠 것과 다르다. 출력 사각형(viewport)을 주면 그 밖의 화소는 건드리지 않는다.
//!   SCREEN_DUMP_PATH 를 주면 찍은 그림을 .rgba 로 남긴다. (원본 시험의 같은 이름 파일과 화면 견주기)
//! - GL 컨텍스트를 짓지 못하면 실패한다. (말없이 건너뛰지 않는다)
//! - 실행: cargo test --test toonfxaa
//==============================================================================
use vanilla::core::graphic::GlFramebuffer;
use vanilla::{create_box_geometry, Camera3D, Engine, EngineConfiguration, GlContext, Matrix4, MeshBuilder, ToonDrawOptions, ToonMesh, ToonPartOptions, ToonPostProcess, ToonPostProcessOptions, ToonRenderer, Vector3};

/// 찍는 너비. (원본 캔버스와 같다)
const WIDTH: usize = 320;
/// 찍는 높이.
const HEIGHT: usize = 200;

//==============================================================================
/// 검사 하나. (어기면 글과 함께 멈춘다)
//==============================================================================
fn check(check_count: &mut u32, condition: bool, message: &str) {
	*check_count += 1;
	if !condition {
		panic!("시험 실패: {}", message);
	}
}

//==============================================================================
/// RGB 가 다른 화소 수.
//==============================================================================
fn count_different(first: &[u8], second: &[u8]) -> u32 {
	let mut count = 0;
	for index in (0..first.len()).step_by(4) {
		if first[index] != second[index] || first[index + 1] != second[index + 1] || first[index + 2] != second[index + 2] {
			count += 1;
		}
	}
	count
}

//==============================================================================
/// 둘레 5 x 5 가 모두 자기와 같은 화소인지. (모서리에서 먼 평평한 곳, 원본 isFlat)
//==============================================================================
fn is_flat(pixels: &[u8], pixel_x: usize, pixel_y: usize) -> bool {
	let index = (pixel_y * WIDTH + pixel_x) * 4;
	for offset_y in -2i32..=2 {
		for offset_x in -2i32..=2 {
			let other = (((pixel_y as i32 + offset_y) as usize) * WIDTH + (pixel_x as i32 + offset_x) as usize) * 4;
			if pixels[other] != pixels[index] || pixels[other + 1] != pixels[index + 1] || pixels[other + 2] != pixels[index + 2] {
				return false;
			}
		}
	}
	true
}

/// 한 프레임에 쓰는 장면. (낼 프레임버퍼, 상자, 카메라)
struct Scene {
	framebuffer: GlFramebuffer,
	mesh: ToonMesh,
	camera: Camera3D,
}

//==============================================================================
/// 한 프레임을 찍는다. (낼 판을 자홍으로 비우고, 후처리로 기운 상자를 그려 viewport 에 낸다)
//==============================================================================
fn read_frame(gl: &GlContext, renderer: &mut ToonRenderer, scene: &Scene, post_process: &ToonPostProcess, viewport: [i32; 4]) -> Vec<u8> {
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(scene.framebuffer));
		gl.viewport(0, 0, WIDTH as i32, HEIGHT as i32);
		gl.clear_color(1.0, 0.0, 1.0, 1.0);
		gl.clear(glow::COLOR_BUFFER_BIT);
	}
	renderer.set_hdr_output(post_process.get_use_float_color());
	post_process.begin(gl, [0.15, 0.18, 0.24]);
	renderer.begin_frame_with_camera(gl, &scene.camera);
	renderer.draw_mesh(gl, &scene.mesh, &Matrix4::create_rotation_y(0.37), ToonDrawOptions::default());
	renderer.end_frame(gl);
	post_process.end(gl, Some(scene.framebuffer), viewport);
	let mut pixels = vec![0u8; WIDTH * HEIGHT * 4];
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(scene.framebuffer));
		gl.read_pixels(0, 0, WIDTH as i32, HEIGHT as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
	}
	pixels
}

fn main() {
	let mut check_count = 0u32;
	let engine = Engine::new(EngineConfiguration::new());
	let graphic = engine.get_graphic();
	check(&mut check_count, graphic.is_some(), "GL 컨텍스트를 짓지 못함 (화면 서버)");
	let graphic = graphic.unwrap();
	let gl = graphic.get_gl();
	let (framebuffer, color_texture) = unsafe {
		let color_texture = gl.create_texture().unwrap();
		gl.bind_texture(glow::TEXTURE_2D, Some(color_texture));
		gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, WIDTH as i32, HEIGHT as i32, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::NEAREST as i32);
		gl.bind_texture(glow::TEXTURE_2D, None);
		let framebuffer = gl.create_framebuffer().unwrap();
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(color_texture), 0);
		assert_eq!(gl.check_framebuffer_status(glow::FRAMEBUFFER), glow::FRAMEBUFFER_COMPLETE, "시험 실패: 프레임버퍼를 짓지 못함");
		(framebuffer, color_texture)
	};
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	let mut builder = MeshBuilder::new();
	builder.add_part(&create_box_geometry(1.0, 1.0, 1.0), &Matrix4::create_identity(), "#e0a050", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
	let mesh = renderer.create_mesh(gl, &builder.read_arrays()).expect("상자 모형");
	let mut camera = Camera3D::new();
	camera.set_perspective(0.7, 0.1, 50.0);
	camera.set_aspect_ratio(WIDTH as f64 / HEIGHT as f64);
	camera.look_at(Vector3::create(1.6, 1.1, 2.6), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	let scene = Scene { framebuffer, mesh, camera };
	let full = [0, 0, WIDTH as i32, HEIGHT as i32];
	let no_sample = ToonPostProcessOptions { sample_count: 0, ..ToonPostProcessOptions::default() };
	let mut plain_post_process = ToonPostProcess::new_with_options(gl, WIDTH as i32, HEIGHT as i32, no_sample).expect("후처리");
	let plain = read_frame(gl, &mut renderer, &scene, &plain_post_process, full);
	let mut post_process = ToonPostProcess::new_with_options(gl, WIDTH as i32, HEIGHT as i32, no_sample).expect("후처리");
	post_process.set_fxaa(false, 0.5);
	let off = read_frame(gl, &mut renderer, &scene, &post_process, full);
	post_process.set_fxaa(true, 0.0);
	let fxaa = read_frame(gl, &mut renderer, &scene, &post_process, full);
	let state = (post_process.is_fxaa_enabled(), post_process.get_sharpen_strength());
	post_process.set_fxaa(true, 0.5);
	let sharpen = read_frame(gl, &mut renderer, &scene, &post_process, full);
	let sharpen_state = (post_process.is_fxaa_enabled(), post_process.get_sharpen_strength());
	post_process.set_fxaa(false, 0.0);
	let off_again = read_frame(gl, &mut renderer, &scene, &post_process, full);
	let mut small_post_process = ToonPostProcess::new_with_options(gl, 160, 100, no_sample).expect("작은 후처리");
	small_post_process.set_fxaa(true, 0.5);
	let viewport = read_frame(gl, &mut renderer, &scene, &small_post_process, [80, 50, 160, 100]);
	post_process.destroy(gl);
	plain_post_process.destroy(gl);
	small_post_process.destroy(gl);
	let error = unsafe { gl.get_error() };
	check(&mut check_count, error == 0, &format!("GL 오류 없음 ({})", error));

	check(&mut check_count, count_different(&plain, &off) == 0, "FXAA 를 켜지 않으면 set_fxaa 를 부르지 않은 후처리와 화소가 같음");
	check(&mut check_count, count_different(&off, &off_again) == 0, "켰다 끄면 다시 같음");
	check(&mut check_count, state.0 && state.1 == 0.0 && sharpen_state.1 == 0.5, "is_fxaa_enabled, get_sharpen_strength 값");
	let fxaa_difference = count_different(&off, &fxaa);
	let mut flat_changed = 0u32;
	let mut flat_count = 0u32;
	let mut changed_near_edge = 0u32;
	for pixel_y in 2..HEIGHT - 2 {
		for pixel_x in 2..WIDTH - 2 {
			let index = (pixel_y * WIDTH + pixel_x) * 4;
			let is_changed = off[index] != fxaa[index] || off[index + 1] != fxaa[index + 1] || off[index + 2] != fxaa[index + 2];
			if is_flat(&off, pixel_x, pixel_y) {
				flat_count += 1;
				if is_changed {
					flat_changed += 1;
				}
			}
			else if is_changed {
				changed_near_edge += 1;
			}
		}
	}
	println!("  FXAA: 바뀐 화소 {} (모서리 둘레 {}, 평평한 곳 {} / {})", fxaa_difference, changed_near_edge, flat_changed, flat_count);
	check(&mut check_count, changed_near_edge > 100, &format!("FXAA 를 켜면 모서리 둘레 화소가 바뀜 ({})", changed_near_edge));
	check(&mut check_count, flat_changed == 0, &format!("평평한 곳(바탕과 면 한가운데)은 그대로 ({})", flat_changed));
	let sharpen_difference = count_different(&fxaa, &sharpen);
	println!("  샤픈 0.5: FXAA 만 켠 것과 다른 화소 {}", sharpen_difference);
	check(&mut check_count, sharpen_difference > 50, &format!("샤픈 세기를 주면 FXAA 만 켠 것과 다름 ({})", sharpen_difference));
	let mut outside_touched = 0u32;
	let mut inside_magenta = 0u32;
	for pixel_y in 0..HEIGHT {
		for pixel_x in 0..WIDTH {
			let index = (pixel_y * WIDTH + pixel_x) * 4;
			let is_magenta = viewport[index] == 255 && viewport[index + 1] == 0 && viewport[index + 2] == 255;
			let is_inside = (80..240).contains(&pixel_x) && (50..150).contains(&pixel_y);
			if !is_inside && !is_magenta {
				outside_touched += 1;
			}
			if is_inside && is_magenta {
				inside_magenta += 1;
			}
		}
	}
	check(&mut check_count, outside_touched == 0 && inside_magenta == 0, &format!("출력 사각형 밖은 그대로, 안은 모두 그림 ({}, {})", outside_touched, inside_magenta));
	if let Ok(dump_path) = std::env::var("SCREEN_DUMP_PATH") {
		for (name, pixels) in [("off", &off), ("fxaa", &fxaa), ("sharpen", &sharpen), ("viewport", &viewport)] {
			std::fs::write(format!("{}_{}.rgba", dump_path, name), pixels).unwrap();
		}
	}
	renderer.delete_mesh(gl, scene.mesh);
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, None);
		gl.delete_framebuffer(framebuffer);
		gl.delete_texture(color_texture);
	}
	println!("툰 FXAA 찍기 시험 통과 ({} 검사)", check_count);
}
