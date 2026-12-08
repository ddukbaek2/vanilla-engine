//==============================================================================
//! 툰 구면 노멀 다시 올리기의 찍기 시험. (원본 tests/graphics3d/toonspherenormalchrome.test.mjs 와 같은 장면, 같은 검사)
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 240 x 240 프레임버퍼(RGBA8, 깊이 24, MSAA 없음)에
//!   노멀을 울퉁불퉁하게 흔든 구(잔 굴곡이 많은 얼굴 같은 것)를 해를 옆에서 비춰 그린다.
//! - ToonRenderer::update_mesh_normals 로 blend_sphere_normals(몫 1) 를 올리면 그늘이 바뀌고, 그늘 경계가 매끈해진다. (밝기 쪽이 바뀌는 이웃 화소 짝이 크게 준다)
//!   그 화면은 처음부터 고른 구 노멀로 지은 모형과 거의 같다. (구 하나의 경계선)
//! - 처음 노멀을 다시 올리면 화소가 처음과 바이트까지 같다. (자리, 색 칸이 그대로)
//! - first_vertex 로 앞 절반만 고치면 그 절반만 바뀐다. 자리를 넘으면 Err 다. (원본은 던진다) GL 오류 없음.
//!   SCREEN_DUMP_PATH 를 주면 찍은 그림을 .rgba 로 남긴다. (원본 시험의 같은 이름 파일과 화면 견주기)
//! - GL 컨텍스트를 짓지 못하면 실패한다. (말없이 건너뛰지 않는다)
//! - 실행: cargo test --test toonspherenormal
//==============================================================================
use vanilla::core::graphic::GlFramebuffer;
use vanilla::{blend_sphere_normals, create_sphere_geometry, Engine, EngineConfiguration, GlContext, Matrix4, MeshBuilder, ToonDrawOptions, ToonGeometry, ToonMesh, ToonPartOptions, ToonRenderer, Vector3, VERTEX_FLOAT_COUNT};

/// 찍는 너비. (원본 캔버스와 같다)
const WIDTH: usize = 240;
/// 찍는 높이.
const HEIGHT: usize = 240;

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
/// 화면을 지우고 모형 하나를 그린 뒤 화소를 읽는다.
//==============================================================================
fn read_frame(gl: &GlContext, framebuffer: GlFramebuffer, renderer: &mut ToonRenderer, mesh: &ToonMesh, view_matrix: &Matrix4, projection_matrix: &Matrix4) -> Vec<u8> {
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		gl.viewport(0, 0, WIDTH as i32, HEIGHT as i32);
		gl.clear_color(0.1, 0.12, 0.16, 1.0);
		gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
	}
	renderer.begin_frame_with_matrices(gl, view_matrix, projection_matrix);
	renderer.draw_mesh(gl, mesh, &Matrix4::create_identity(), ToonDrawOptions::default());
	renderer.end_frame(gl);
	let mut pixels = vec![0u8; WIDTH * HEIGHT * 4];
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		gl.read_pixels(0, 0, WIDTH as i32, HEIGHT as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
	}
	pixels
}

//==============================================================================
/// 다른 화소 수와 가장 큰 차이. (RGB)
//==============================================================================
fn compare(first: &[u8], second: &[u8]) -> (u32, u8) {
	let mut different_count = 0;
	let mut largest_difference = 0;
	for index in (0..first.len()).step_by(4) {
		let difference = first[index].abs_diff(second[index]).max(first[index + 1].abs_diff(second[index + 1])).max(first[index + 2].abs_diff(second[index + 2]));
		if difference > 0 {
			different_count += 1;
			largest_difference = largest_difference.max(difference);
		}
	}
	(different_count, largest_difference)
}

/// 몸 화소를 밝은 쪽과 그늘 쪽으로 가르는 셈. (바탕색과 가름 밝기)
struct ShadeSplit {
	background: [u8; 3],
	shade_threshold: f64,
}

impl ShadeSplit {
	//==============================================================================
	/// 바탕 화소인지. (바탕색과 채널마다 2 안)
	//==============================================================================
	fn is_background(&self, pixels: &[u8], index: usize) -> bool {
		pixels[index].abs_diff(self.background[0]) <= 2 && pixels[index + 1].abs_diff(self.background[1]) <= 2 && pixels[index + 2].abs_diff(self.background[2]) <= 2
	}

	//==============================================================================
	/// 그늘 쪽 화소인지. (밝기 합이 가름 밝기보다 작음)
	//==============================================================================
	fn is_shade(&self, pixels: &[u8], index: usize) -> bool {
		(brightness(pixels, index) as f64) < self.shade_threshold
	}

	//==============================================================================
	/// 쪽이 바뀌는 이웃 화소 짝 수. (가로와 세로, 몸끼리만, 그늘 경계의 길이)
	//==============================================================================
	fn count_edges(&self, pixels: &[u8]) -> u32 {
		let mut edge_count = 0;
		for pixel_y in 0..HEIGHT - 1 {
			for pixel_x in 0..WIDTH - 1 {
				let index = (pixel_y * WIDTH + pixel_x) * 4;
				if self.is_background(pixels, index) {
					continue;
				}
				for neighbor_index in [index + 4, index + WIDTH * 4] {
					if !self.is_background(pixels, neighbor_index) && self.is_shade(pixels, index) != self.is_shade(pixels, neighbor_index) {
						edge_count += 1;
					}
				}
			}
		}
		edge_count
	}

	//==============================================================================
	/// 가로줄마다 쪽이 바뀌는 자리 수의 가장 큰 값. (구 하나의 경계선이면 줄마다 한두 번)
	//==============================================================================
	fn read_largest_row_crossings(&self, pixels: &[u8]) -> u32 {
		let mut largest = 0;
		for pixel_y in 0..HEIGHT {
			let mut crossings = 0;
			for pixel_x in 0..WIDTH - 1 {
				let index = (pixel_y * WIDTH + pixel_x) * 4;
				if !self.is_background(pixels, index) && !self.is_background(pixels, index + 4) && self.is_shade(pixels, index) != self.is_shade(pixels, index + 4) {
					crossings += 1;
				}
			}
			largest = largest.max(crossings);
		}
		largest
	}
}

//==============================================================================
/// 화소 밝기. (RGB 합)
//==============================================================================
fn brightness(pixels: &[u8], index: usize) -> u32 {
	pixels[index] as u32 + pixels[index + 1] as u32 + pixels[index + 2] as u32
}

//==============================================================================
/// 정해진 잡음. (꼭짓점 번호와 씨앗마다 -1 ~ 1, 원본 noise 와 같은 셈)
//==============================================================================
fn noise(vertex_index: usize, seed: f64) -> f64 {
	let value = (vertex_index as f64 * 12.9898 + seed * 78.233).sin() * 43758.5453;
	(value - value.floor()) * 2.0 - 1.0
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
	renderer.set_sun_direction([-1.0, -0.3, -0.5]);
	let sphere = create_sphere_geometry(0.8, 64, 48, std::f64::consts::PI);
	// 노멀을 꼭짓점마다 정해진 잡음으로 흔든다. (잔 굴곡이 많은 면)
	let mut bumpy_normals = Vec::with_capacity(sphere.normals.len());
	for vertex_index in 0..sphere.normals.len() / 3 {
		let x = sphere.normals[vertex_index * 3] + noise(vertex_index, 1.0) * 0.45;
		let y = sphere.normals[vertex_index * 3 + 1] + noise(vertex_index, 2.0) * 0.45;
		let z = sphere.normals[vertex_index * 3 + 2] + noise(vertex_index, 3.0) * 0.45;
		let length = (x * x + y * y + z * z).sqrt();
		bumpy_normals.extend_from_slice(&[x / length, y / length, z / length]);
	}
	let part_options = ToonPartOptions { has_outline: false, ..ToonPartOptions::default() };
	let mut bumpy_builder = MeshBuilder::new();
	bumpy_builder.add_part(&ToonGeometry { positions: sphere.positions.clone(), normals: bumpy_normals, indices: sphere.indices.clone(), ..ToonGeometry::default() }, &Matrix4::create_identity(), "#f0d8c0", part_options);
	let bumpy_arrays = bumpy_builder.read_arrays();
	let bumpy_mesh = renderer.create_mesh(gl, &bumpy_arrays).expect("흔든 구 모형");
	let mut smooth_builder = MeshBuilder::new();
	smooth_builder.add_part(&sphere, &Matrix4::create_identity(), "#f0d8c0", part_options);
	let smooth_mesh = renderer.create_mesh(gl, &smooth_builder.read_arrays()).expect("고른 구 모형");
	// 지은 배열에서 자리와 처음 노멀을 읽어 둔다.
	let vertex_count = bumpy_arrays.vertex_data.len() / VERTEX_FLOAT_COUNT;
	let mut positions: Vec<f64> = Vec::with_capacity(vertex_count * 3);
	let mut original_normals: Vec<f64> = Vec::with_capacity(vertex_count * 3);
	for vertex in bumpy_arrays.vertex_data.chunks(VERTEX_FLOAT_COUNT) {
		positions.extend(vertex[0..3].iter().map(|value| *value as f64));
		original_normals.extend(vertex[3..6].iter().map(|value| *value as f64));
	}
	let original_normals_float32: Vec<f32> = original_normals.iter().map(|value| *value as f32).collect();
	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 0.0, 3.2), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	let projection_matrix = Matrix4::create_perspective(0.7, WIDTH as f64 / HEIGHT as f64, 0.1, 50.0);

	let before = read_frame(gl, framebuffer, &mut renderer, &bumpy_mesh, &view_matrix, &projection_matrix);
	let reference = read_frame(gl, framebuffer, &mut renderer, &smooth_mesh, &view_matrix, &projection_matrix);
	renderer.update_mesh_normals(gl, &bumpy_mesh, &blend_sphere_normals(&positions, Some(&original_normals), [0.0, 0.0, 0.0], 1.0), 0).expect("구면 노멀 올리기");
	let baked = read_frame(gl, framebuffer, &mut renderer, &bumpy_mesh, &view_matrix, &projection_matrix);
	renderer.update_mesh_normals(gl, &bumpy_mesh, &original_normals_float32, 0).expect("처음 노멀 올리기");
	let restored = read_frame(gl, framebuffer, &mut renderer, &bumpy_mesh, &view_matrix, &projection_matrix);
	// 앞 절반만 구 노멀로. (first_vertex 0, 꼭짓점 수의 절반)
	let half_count = vertex_count / 2;
	renderer.update_mesh_normals(gl, &bumpy_mesh, &blend_sphere_normals(&positions[..half_count * 3], Some(&original_normals[..half_count * 3]), [0.0, 0.0, 0.0], 1.0), 0).expect("앞 절반 올리기");
	let half_front = read_frame(gl, framebuffer, &mut renderer, &bumpy_mesh, &view_matrix, &projection_matrix);
	renderer.update_mesh_normals(gl, &bumpy_mesh, &original_normals_float32, 0).expect("처음 노멀 올리기");
	// 뒤 절반만 구 노멀로. (first_vertex 로 자리를 줌)
	renderer.update_mesh_normals(gl, &bumpy_mesh, &blend_sphere_normals(&positions[half_count * 3..], Some(&original_normals[half_count * 3..]), [0.0, 0.0, 0.0], 1.0), half_count).expect("뒤 절반 올리기");
	let half_back = read_frame(gl, framebuffer, &mut renderer, &bumpy_mesh, &view_matrix, &projection_matrix);
	renderer.update_mesh_normals(gl, &bumpy_mesh, &original_normals_float32, 0).expect("처음 노멀 올리기");
	let restored_again = read_frame(gl, framebuffer, &mut renderer, &bumpy_mesh, &view_matrix, &projection_matrix);
	let is_overflow_error = renderer.update_mesh_normals(gl, &bumpy_mesh, &[0.0; 6], vertex_count - 1).is_err();
	let error = unsafe { gl.get_error() };
	renderer.delete_mesh(gl, bumpy_mesh);
	renderer.delete_mesh(gl, smooth_mesh);

	check(&mut check_count, error == 0, &format!("GL 오류 없음 ({})", error));
	// 몸 화소를 밝은 쪽과 그늘 쪽으로 가르는 밝기. (굽기 전 몸 밝기의 10 번째와 90 번째 백분위의 가운데, 그늘 경계는 번짐이 있어 이웃 차이 대신 쪽이 바뀌는 자리를 센다)
	let mut split = ShadeSplit { background: [before[0], before[1], before[2]], shade_threshold: 0.0 };
	let mut body_brightness_list: Vec<u32> = Vec::new();
	for index in (0..before.len()).step_by(4) {
		if !split.is_background(&before, index) {
			body_brightness_list.push(brightness(&before, index));
		}
	}
	body_brightness_list.sort();
	let body_count = body_brightness_list.len() as f64;
	split.shade_threshold = (body_brightness_list[(body_count * 0.1).floor() as usize] + body_brightness_list[(body_count * 0.9).floor() as usize]) as f64 / 2.0;

	let bake_change = compare(&before, &baked);
	println!("  굽기 전과 뒤: 다른 화소 {}, 가장 큰 차이 {}", bake_change.0, bake_change.1);
	check(&mut check_count, bake_change.0 > 1500, &format!("구면 노멀을 올리면 그늘이 바뀜 ({})", bake_change.0));
	let before_edges = split.count_edges(&before);
	let baked_edges = split.count_edges(&baked);
	let reference_edges = split.count_edges(&reference);
	println!("  그늘 쪽 가름 밝기 {}, 그늘 경계 이웃 짝: 굽기 전 {}, 굽기 뒤 {}, 고른 구 {}", split.shade_threshold, before_edges, baked_edges, reference_edges);
	check(&mut check_count, reference_edges > 50, &format!("고른 구에도 그늘 경계가 있음 ({})", reference_edges));
	check(&mut check_count, baked_edges * 3 < before_edges, &format!("굽기 뒤 그늘 경계가 매끈해짐 ({} → {})", before_edges, baked_edges));
	let baked_rows = split.read_largest_row_crossings(&baked);
	let before_rows = split.read_largest_row_crossings(&before);
	println!("  가로줄마다 경계를 건너는 가장 많은 수: 굽기 전 {}, 굽기 뒤 {}", before_rows, baked_rows);
	check(&mut check_count, baked_rows <= 3, &format!("굽기 뒤 줄마다 경계를 건너는 수가 구 하나의 경계 꼴 ({})", baked_rows));
	let reference_change = compare(&reference, &baked);
	println!("  굽기 뒤와 고른 구: 다른 화소 {}, 가장 큰 차이 {}", reference_change.0, reference_change.1);
	check(&mut check_count, reference_change.0 < 200, &format!("굽기 뒤 화면이 고른 구와 거의 같음 ({})", reference_change.0));
	let restored_change = compare(&before, &restored);
	check(&mut check_count, restored_change.0 == 0, &format!("처음 노멀을 다시 올리면 화소가 처음과 같음 ({})", restored_change.0));
	let restored_again_change = compare(&before, &restored_again);
	check(&mut check_count, restored_again_change.0 == 0, &format!("절반씩 고친 뒤 되돌려도 화소가 처음과 같음 ({})", restored_again_change.0));
	let half_front_change = compare(&before, &half_front);
	let half_back_change = compare(&before, &half_back);
	println!("  절반만 고침: 앞 절반 다른 화소 {}, 뒤 절반 {}", half_front_change.0, half_back_change.0);
	check(&mut check_count, half_front_change.0 > 300 && half_front_change.0 < bake_change.0, &format!("앞 절반만 고치면 일부만 바뀜 ({})", half_front_change.0));
	check(&mut check_count, half_back_change.0 > 300 && half_back_change.0 < bake_change.0, &format!("뒤 절반만 고치면 일부만 바뀜 ({})", half_back_change.0));
	let half_overlap = compare(&half_front, &half_back);
	check(&mut check_count, half_overlap.0 > 300, &format!("앞 절반과 뒤 절반이 다른 자리를 고침 ({})", half_overlap.0));
	check(&mut check_count, is_overflow_error, "몸 꼭짓점 수를 넘는 자리는 Err");
	if let Ok(dump_path) = std::env::var("SCREEN_DUMP_PATH") {
		for (name, pixels) in [("before", &before), ("reference", &reference), ("baked", &baked), ("restored", &restored), ("halfFront", &half_front), ("halfBack", &half_back)] {
			std::fs::write(format!("{}_{}.rgba", dump_path, name), pixels).unwrap();
		}
	}
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, None);
		gl.delete_framebuffer(framebuffer);
		gl.delete_texture(color_texture);
		gl.delete_renderbuffer(depth_renderbuffer);
	}
	println!("툰 구면 노멀 찍기 시험 통과 ({} 검사)", check_count);
}
