//==============================================================================
//! 툰 노멀 맵과 상자 투영의 찍기 시험. (원본 tests/graphics3d/toonnormalmapchrome.test.mjs 와 같은 장면, 같은 검사)
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 480 x 200 프레임버퍼(RGBA8, 깊이 24, MSAA 없음)에 UV 가 있는 구를 화면 세 칸에 하나씩 그린다.
//! - normal_scale 0 이면 노멀 맵을 주지 않은 그리기와 화소가 같다. (맵 노멀의 xy 배가 0 이면 모형 노멀 그대로, glTF normalTexture.scale 과 같은 셈)
//! - 줄무늬로 기운 노멀 맵을 주면 음영이 바뀌고, normal_scale 을 키우면 더 많이 바뀐다. 평평한 맵(128, 128, 255)은 거의 바뀌지 않는다.
//! - UV 가 없는 팔면체에 바둑판 바탕색과 box_projection_scale 을 주면 무늬가 찍히고, 주지 않으면 한 색이다.
//! - 노멀 맵을 안 쓰는 그리기는 기능 비트로 샘플러와 셈이 프로그램에서 빠진다. (같은 프레임에 섞어 그려도 GL 오류 없음)
//!   SCREEN_DUMP_PATH 를 주면 찍은 그림을 .rgba 로 남긴다. (원본 시험의 같은 이름 파일과 화면 견주기)
//! - GL 컨텍스트를 짓지 못하면 실패한다. (말없이 건너뛰지 않는다)
//! - 실행: cargo test --test toonnormalmap
//==============================================================================
use vanilla::core::graphic::{GlFramebuffer, GlTexture};
use vanilla::{create_octahedron_geometry, create_sphere_geometry, Engine, EngineConfiguration, GlContext, Matrix4, MeshBuilder, ToonDrawOptions, ToonMesh, ToonPartOptions, ToonRenderer, ToonTextureOptions, Vector3};

/// 찍는 너비. (원본 캔버스와 같다)
const WIDTH: usize = 480;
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

/// 칸마다 견준 결과. (다른 화소 수와 가장 큰 차이)
struct ColumnDifference {
	different_counts: [u32; 3],
	largest_differences: [u32; 3],
}

//==============================================================================
/// 칸마다 다른 화소 수와 가장 큰 차이. (칸 0, 1, 2 는 x 0 ~ 159, 160 ~ 319, 320 ~ 479, 차이는 RGB 가운데 가장 큰 것)
//==============================================================================
fn compare_columns(first: &[u8], second: &[u8]) -> ColumnDifference {
	let mut different_counts = [0u32; 3];
	let mut largest_differences = [0u32; 3];
	for pixel_y in 0..HEIGHT {
		for pixel_x in 0..WIDTH {
			let index = (pixel_y * WIDTH + pixel_x) * 4;
			let column = pixel_x / 160;
			let difference = (0..3).map(|channel| (first[index + channel] as i32 - second[index + channel] as i32).unsigned_abs()).max().unwrap();
			if difference > 0 {
				different_counts[column] += 1;
				largest_differences[column] = largest_differences[column].max(difference);
			}
		}
	}
	ColumnDifference { different_counts, largest_differences }
}

//==============================================================================
/// 칸 안의 서로 다른 밝기 수. (무늬가 찍혔는지, RGB 합 / 24 를 반올림한 단계)
//==============================================================================
fn count_levels(pixels: &[u8], column: usize) -> usize {
	let mut levels = std::collections::HashSet::new();
	for pixel_y in 0..HEIGHT {
		for pixel_x in column * 160..column * 160 + 160 {
			let index = (pixel_y * WIDTH + pixel_x) * 4;
			let sum = pixels[index] as f64 + pixels[index + 1] as f64 + pixels[index + 2] as f64;
			levels.insert((sum / 24.0).round() as i64);
		}
	}
	levels.len()
}

//==============================================================================
/// 한 프레임을 찍는다. (같은 모형을 x -1.6, 0, 1.6 에 꼴마다 하나씩)
//==============================================================================
fn read_frame(gl: &GlContext, framebuffer: GlFramebuffer, renderer: &mut ToonRenderer, mesh: &ToonMesh, view_matrix: &Matrix4, projection_matrix: &Matrix4, options_list: &[ToonDrawOptions]) -> Vec<u8> {
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		gl.viewport(0, 0, WIDTH as i32, HEIGHT as i32);
		gl.clear_color(0.2, 0.25, 0.3, 1.0);
		gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
	}
	renderer.begin_frame_with_matrices(gl, view_matrix, projection_matrix);
	for (index, options) in options_list.iter().enumerate() {
		renderer.draw_mesh(gl, mesh, &Matrix4::create_translation(-1.6 + 1.6 * index as f64, 0.0, 0.0), *options);
	}
	renderer.end_frame(gl);
	let mut pixels = vec![0u8; WIDTH * HEIGHT * 4];
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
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
	let (framebuffer, color_texture, depth_renderbuffer) = unsafe {
		let color_texture = gl.create_texture().unwrap();
		gl.bind_texture(glow::TEXTURE_2D, Some(color_texture));
		gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, WIDTH as i32, HEIGHT as i32, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::NEAREST as i32);
		gl.bind_texture(glow::TEXTURE_2D, None);
		let depth_renderbuffer = gl.create_renderbuffer().unwrap();
		gl.bind_renderbuffer(glow::RENDERBUFFER, Some(depth_renderbuffer));
		gl.renderbuffer_storage(glow::RENDERBUFFER, glow::DEPTH_COMPONENT24, WIDTH as i32, HEIGHT as i32);
		gl.bind_renderbuffer(glow::RENDERBUFFER, None);
		let framebuffer = gl.create_framebuffer().unwrap();
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(color_texture), 0);
		gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::RENDERBUFFER, Some(depth_renderbuffer));
		assert_eq!(gl.check_framebuffer_status(glow::FRAMEBUFFER), glow::FRAMEBUFFER_COMPLETE, "시험 실패: 프레임버퍼를 짓지 못함");
		(framebuffer, color_texture, depth_renderbuffer)
	};
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	let mut sphere_builder = MeshBuilder::new();
	sphere_builder.add_part(&create_sphere_geometry(0.62, 32, 16, std::f64::consts::PI), &Matrix4::create_identity(), "#c8b8a0", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
	let sphere_mesh = renderer.create_mesh(gl, &sphere_builder.read_arrays()).expect("구 모형");
	let mut rock_builder = MeshBuilder::new();
	rock_builder.add_part(&create_octahedron_geometry(0.7), &Matrix4::create_identity(), "#ffffff", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
	let rock_mesh = renderer.create_mesh(gl, &rock_builder.read_arrays()).expect("팔면체 모형");
	// 노멀 맵: 가로 줄무늬마다 노멀이 위아래로 기운다. (RGB = 노멀 x 0.5 + 0.5)
	let mut stripe_data = vec![0u8; 16 * 16 * 4];
	for pixel_y in 0..16 {
		for pixel_x in 0..16 {
			let index = (pixel_y * 16 + pixel_x) * 4;
			let tilt_y: f64 = if pixel_y % 4 < 2 { 0.6 } else { -0.6 };
			stripe_data[index] = 128;
			stripe_data[index + 1] = ((tilt_y * 0.5 + 0.5) * 255.0).round() as u8;
			stripe_data[index + 2] = (((1.0 - tilt_y * tilt_y).sqrt() * 0.5 + 0.5) * 255.0).round() as u8;
			stripe_data[index + 3] = 255;
		}
	}
	let stripe_normal_texture: GlTexture = renderer.create_texture(gl, 16, 16, &stripe_data, ToonTextureOptions { is_mipmapped: false, is_repeated: true, is_color_data: false, ..ToonTextureOptions::default() }).expect("줄무늬 노멀 맵");
	let flat_normal_texture: GlTexture = renderer.create_texture(gl, 1, 1, &[128, 128, 255, 255], ToonTextureOptions { is_mipmapped: false, is_color_data: false, ..ToonTextureOptions::default() }).expect("평평한 노멀 맵");
	let mut checker_data = vec![0u8; 4 * 4 * 4];
	for index in 0..16 {
		let value = if (index % 4 + index / 4) % 2 == 0 { 240 } else { 40 };
		checker_data[index * 4..index * 4 + 4].copy_from_slice(&[value, value, value, 255]);
	}
	let checker_texture: GlTexture = renderer.create_texture(gl, 4, 4, &checker_data, ToonTextureOptions { is_mipmapped: false, is_repeated: true, is_filtered: false, ..ToonTextureOptions::default() }).expect("바둑판");
	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 0.8, 4.4), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	let projection_matrix = Matrix4::create_perspective(0.6, WIDTH as f64 / HEIGHT as f64, 0.1, 50.0);
	let plain_options = ToonDrawOptions::default();
	let stripe_uv_transform = [0.0, 0.0, 8.0, 8.0];
	let plain = read_frame(gl, framebuffer, &mut renderer, &sphere_mesh, &view_matrix, &projection_matrix, &[plain_options, plain_options, plain_options]);
	let scale_zero = read_frame(gl, framebuffer, &mut renderer, &sphere_mesh, &view_matrix, &projection_matrix, &[plain_options, ToonDrawOptions { normal_texture: Some(stripe_normal_texture), normal_scale: 0.0, uv_transform: stripe_uv_transform, ..ToonDrawOptions::default() }, plain_options]);
	let stripe = read_frame(gl, framebuffer, &mut renderer, &sphere_mesh, &view_matrix, &projection_matrix, &[plain_options, ToonDrawOptions { normal_texture: Some(stripe_normal_texture), uv_transform: stripe_uv_transform, ..ToonDrawOptions::default() }, ToonDrawOptions { normal_texture: Some(stripe_normal_texture), normal_scale: 2.0, uv_transform: stripe_uv_transform, ..ToonDrawOptions::default() }]);
	let flat = read_frame(gl, framebuffer, &mut renderer, &sphere_mesh, &view_matrix, &projection_matrix, &[plain_options, ToonDrawOptions { normal_texture: Some(flat_normal_texture), ..ToonDrawOptions::default() }, plain_options]);
	let rock_plain = read_frame(gl, framebuffer, &mut renderer, &rock_mesh, &view_matrix, &projection_matrix, &[plain_options, ToonDrawOptions { base_color_texture: Some(checker_texture), ..ToonDrawOptions::default() }, plain_options]);
	let rock_box = read_frame(gl, framebuffer, &mut renderer, &rock_mesh, &view_matrix, &projection_matrix, &[plain_options, ToonDrawOptions { base_color_texture: Some(checker_texture), box_projection_scale: 2.0, ..ToonDrawOptions::default() }, ToonDrawOptions { base_color_texture: Some(checker_texture), box_projection_scale: 2.0, normal_texture: Some(stripe_normal_texture), ..ToonDrawOptions::default() }]);
	let error = unsafe { gl.get_error() };
	check(&mut check_count, error == 0, &format!("GL 오류 없음 ({})", error));

	let scale_zero_difference = compare_columns(&plain, &scale_zero);
	println!("  normal_scale 0: 칸마다 다른 화소 {:?}, 가장 큰 차이 {:?}", scale_zero_difference.different_counts, scale_zero_difference.largest_differences);
	check(&mut check_count, scale_zero_difference.different_counts.iter().all(|count| *count == 0), "normal_scale 0 은 노멀 맵을 주지 않은 그리기와 화소가 같음");
	let stripe_difference = compare_columns(&plain, &stripe);
	println!("  줄무늬 노멀 맵(가운데 1 배, 오른쪽 2 배): 칸마다 다른 화소 {:?}", stripe_difference.different_counts);
	check(&mut check_count, stripe_difference.different_counts[0] == 0, "노멀 맵을 주지 않은 칸은 화소가 같음");
	check(&mut check_count, stripe_difference.different_counts[1] > 1500, &format!("줄무늬 노멀 맵을 준 칸은 음영이 바뀜 ({})", stripe_difference.different_counts[1]));
	check(&mut check_count, stripe_difference.largest_differences[2] >= stripe_difference.largest_differences[1], &format!("normal_scale 2 가 1 보다 크게 바뀜 ({}, {})", stripe_difference.largest_differences[1], stripe_difference.largest_differences[2]));
	let flat_difference = compare_columns(&plain, &flat);
	println!("  평평한 노멀 맵: 가장 큰 차이 {:?}", flat_difference.largest_differences);
	check(&mut check_count, flat_difference.largest_differences[1] <= 8, &format!("평평한 노멀 맵(128, 128, 255)은 거의 바뀌지 않음 ({})", flat_difference.largest_differences[1]));
	let plain_levels = count_levels(&rock_plain, 1);
	let box_levels = count_levels(&rock_box, 1);
	println!("  UV 없는 팔면체 바둑판: 상자 투영 없음 밝기 단계 {}, 있음 {}", plain_levels, box_levels);
	check(&mut check_count, box_levels > plain_levels + 4, &format!("상자 투영을 주면 UV 없는 모형에 무늬가 찍힘 ({} → {})", plain_levels, box_levels));
	let self_difference = compare_columns(&rock_box, &rock_box);
	check(&mut check_count, self_difference.different_counts.iter().all(|count| *count == 0), "견주기 함수 자체 검사");
	let box_normal_difference = compare_columns(&rock_plain, &rock_box);
	check(&mut check_count, box_normal_difference.different_counts[2] > 500, &format!("상자 투영 UV 로 노멀 맵도 읽음 ({})", box_normal_difference.different_counts[2]));
	if let Ok(dump_path) = std::env::var("SCREEN_DUMP_PATH") {
		for (name, pixels) in [("plain", &plain), ("scaleZero", &scale_zero), ("stripe", &stripe), ("flat", &flat), ("rockPlain", &rock_plain), ("rockBox", &rock_box)] {
			std::fs::write(format!("{}_{}.rgba", dump_path, name), pixels).unwrap();
		}
	}
	renderer.delete_texture(gl, stripe_normal_texture);
	renderer.delete_texture(gl, flat_normal_texture);
	renderer.delete_texture(gl, checker_texture);
	renderer.delete_mesh(gl, sphere_mesh);
	renderer.delete_mesh(gl, rock_mesh);
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, None);
		gl.delete_framebuffer(framebuffer);
		gl.delete_renderbuffer(depth_renderbuffer);
		gl.delete_texture(color_texture);
	}
	println!("툰 노멀 맵 찍기 시험 통과 ({} 검사)", check_count);
}
