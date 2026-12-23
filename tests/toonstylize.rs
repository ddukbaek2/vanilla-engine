//==============================================================================
//! 툰 그늘 색 텍스처, 얼굴 그림자 맵, 머리카락 이방성 하이라이트의 찍기 시험. (원본 tests/graphics3d/toonstylizechrome.test.mjs 와 같은 장면, 같은 검사)
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 480 x 200 프레임버퍼(RGBA8, 깊이 24, MSAA 없음)에 UV 가 있는 구 셋, 화면을 바라보는 얇은 판 하나를 그린다.
//! - 세 기능을 주지 않거나(텍스처 None, 세기 0, 다른 꼴만 줌) 같은 프레임에 섞어 그려도 주지 않은 그리기는 화소가 그대로다. (기능 비트로 샘플러와 셈이 프로그램에서 빠짐)
//! - 그늘 색 텍스처: Multiply 와 Replace 가 그늘 쪽만 바꾸고 밝은 면(밝은 다섯째)은 그대로다. Multiply 는 어떤 화소도 밝게 하지 않는다. 두 꼴은 서로 다르다.
//! - 얼굴 그림자 맵: 해를 머리 둘레로 돌리면(앞 30 도에서 뒤 150 도까지) 판의 밝은 화소가 줄고 그늘 경계가 오른쪽으로 옮겨 간다. 옆(90 도)이면 반쯤 밝다.
//!   해가 오른쪽(+60 도)일 때와 왼쪽(-60 도)일 때 화면이 좌우로 뒤집혀 맞는다.
//! - 머리카락 하이라이트: 띠가 생긴다. hair_tangent_axis V 면 띠가 가로로, U 면 세로로 늘어난다. 둘째 겹만 켜도, 이동 텍스처를 줘도, 이동 값을 바꿔도 화면에 반영된다.
//!   컨트롤 텍스처(control_texture)의 R 과 hair_shift_scale 1 은 hair_shift_texture 와 화소까지 같다. hair_shift_scale 을 주지 않으면(0) 이동이 없는 화면과 같고, 0.5 면 둘 다와 다르다.
//! - GL 오류 없음.
//!   SCREEN_DUMP_PATH 를 주면 새 꼴을 하나도 주지 않은 그림 둘(노멀 맵, 마스크, 매트캡, 상자 투영, 하이라이트, 림을 쓴 구 셋과 판)을 .rgba 로 남긴다. (원본 시험의 같은 이름 파일과 화면 견주기)
//! - GL 컨텍스트를 짓지 못하면 실패한다. (말없이 건너뛰지 않는다)
//! - 실행: cargo test --test toonstylize
//==============================================================================
use vanilla::core::graphic::{GlFramebuffer, GlTexture};
use vanilla::{create_box_geometry, create_sphere_geometry, Engine, EngineConfiguration, GlContext, Matrix4, MeshBuilder, ToonDrawOptions, ToonHairTangentAxis, ToonPartOptions, ToonRenderer, ToonShadeColorBlend, ToonTextureOptions, Vector3};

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

//==============================================================================
/// 칸 번호. (칸 0, 1, 2 는 x 0 ~ 179, 180 ~ 299, 300 ~ 479)
//==============================================================================
fn read_column(pixel_x: usize) -> usize {
	if pixel_x < 180 {
		0
	}
	else if pixel_x < 300 {
		1
	}
	else {
		2
	}
}

//==============================================================================
/// 두 그림의 한 화소가 같은지. (RGB)
//==============================================================================
fn is_same_pixel(first: &[u8], second: &[u8], index: usize) -> bool {
	first[index] == second[index] && first[index + 1] == second[index + 1] && first[index + 2] == second[index + 2]
}

//==============================================================================
/// 칸마다 다른 화소 수.
//==============================================================================
fn count_differences(first: &[u8], second: &[u8]) -> [u32; 3] {
	let mut different_counts = [0u32; 3];
	for pixel_y in 0..HEIGHT {
		for pixel_x in 0..WIDTH {
			let index = (pixel_y * WIDTH + pixel_x) * 4;
			if !is_same_pixel(first, second, index) {
				different_counts[read_column(pixel_x)] += 1;
			}
		}
	}
	different_counts
}

/// 그늘 색이 바꾼 화소. (칸 하나의 구 화소 수, 다섯째 크기, 어두운 다섯째와 밝은 다섯째에서 바뀐 수, 바뀐 수, 밝아진 수)
struct ShadeChange {
	sphere_count: usize,
	fifth: usize,
	dark_changed: usize,
	bright_changed: usize,
	changed_count: usize,
	brightened_count: usize,
}

//==============================================================================
/// 칸 하나의 구 화소를 밝기 차례로 놓고 밝은 다섯째와 어두운 다섯째가 바뀐 수, 밝아진 화소 수.
//==============================================================================
fn read_shade_change(plain: &[u8], changed: &[u8], column: usize) -> ShadeChange {
	let background = [plain[0], plain[1], plain[2]];
	let mut sphere_list: Vec<(u32, bool)> = Vec::new();
	let mut changed_count = 0;
	let mut brightened_count = 0;
	for pixel_y in 0..HEIGHT {
		for pixel_x in 0..WIDTH {
			if read_column(pixel_x) != column {
				continue;
			}
			let index = (pixel_y * WIDTH + pixel_x) * 4;
			if plain[index] == background[0] && plain[index + 1] == background[1] && plain[index + 2] == background[2] {
				continue;
			}
			let is_changed = !is_same_pixel(plain, changed, index);
			changed_count += if is_changed { 1 } else { 0 };
			if changed[index] > plain[index] || changed[index + 1] > plain[index + 1] || changed[index + 2] > plain[index + 2] {
				brightened_count += 1;
			}
			sphere_list.push((plain[index] as u32 + plain[index + 1] as u32 + plain[index + 2] as u32, is_changed));
		}
	}
	// 원본 Array.prototype.sort 처럼 같은 밝기는 차례를 지킨다. (sort_by 는 안정 정렬)
	sphere_list.sort_by(|first, second| first.0.cmp(&second.0));
	let fifth = sphere_list.len() / 5;
	let dark_changed = sphere_list[..fifth].iter().filter(|entry| entry.1).count();
	let bright_changed = sphere_list[sphere_list.len() - fifth..].iter().filter(|entry| entry.1).count();
	ShadeChange { sphere_count: sphere_list.len(), fifth, dark_changed, bright_changed, changed_count, brightened_count }
}

/// 판의 밝기. (판 화소 수, 밝은 화소 수, 그늘 경계, 가장 어두운 밝기, 가장 밝은 밝기)
struct PanelLight {
	panel_count: usize,
	lit_count: usize,
	edge: i64,
	darkest: u32,
	brightest: u32,
}

//==============================================================================
/// 판의 밝은 화소 수와 그늘 경계(줄마다 밝은 화소가 시작하는 x 의 가운데값). (판 화소의 가장 어두운 것과 가장 밝은 것의 가운데로 가른다)
//==============================================================================
fn read_panel_light(pixels: &[u8]) -> PanelLight {
	let background = [pixels[0], pixels[1], pixels[2]];
	let mut darkest = 765u32;
	let mut brightest = 0u32;
	for index in (0..pixels.len()).step_by(4) {
		if pixels[index] == background[0] && pixels[index + 1] == background[1] && pixels[index + 2] == background[2] {
			continue;
		}
		let brightness = pixels[index] as u32 + pixels[index + 1] as u32 + pixels[index + 2] as u32;
		darkest = darkest.min(brightness);
		brightest = brightest.max(brightness);
	}
	let middle = (darkest + brightest) as f64 * 0.5;
	let mut panel_count = 0;
	let mut lit_count = 0;
	let mut edge_list: Vec<usize> = Vec::new();
	for pixel_y in 0..HEIGHT {
		let mut row_start: Option<usize> = None;
		let mut row_edge: Option<usize> = None;
		for pixel_x in 0..WIDTH {
			let index = (pixel_y * WIDTH + pixel_x) * 4;
			if pixels[index] == background[0] && pixels[index + 1] == background[1] && pixels[index + 2] == background[2] {
				continue;
			}
			panel_count += 1;
			row_start = row_start.or(Some(pixel_x));
			if (pixels[index] as u32 + pixels[index + 1] as u32 + pixels[index + 2] as u32) as f64 > middle {
				lit_count += 1;
				row_edge = row_edge.or(Some(pixel_x));
			}
		}
		if let (Some(_), Some(row_edge)) = (row_start, row_edge) {
			edge_list.push(row_edge);
		}
	}
	edge_list.sort();
	let edge = if !edge_list.is_empty() { edge_list[edge_list.len() / 2] as i64 } else { -1 };
	PanelLight { panel_count, lit_count, edge, darkest, brightest }
}

//==============================================================================
/// 좌우를 뒤집어 견준 다른 화소 수와 가장 큰 채널 차.
//==============================================================================
fn read_mirror_difference(first: &[u8], second: &[u8]) -> (usize, u8) {
	let mut different_count = 0;
	let mut largest_difference = 0u8;
	for pixel_y in 0..HEIGHT {
		for pixel_x in 0..WIDTH {
			let index = (pixel_y * WIDTH + pixel_x) * 4;
			let mirror_index = (pixel_y * WIDTH + (WIDTH - 1 - pixel_x)) * 4;
			let difference = first[index].abs_diff(second[mirror_index]).max(first[index + 1].abs_diff(second[mirror_index + 1])).max(first[index + 2].abs_diff(second[mirror_index + 2]));
			different_count += if difference > 0 { 1 } else { 0 };
			largest_difference = largest_difference.max(difference);
		}
	}
	(different_count, largest_difference)
}

/// 바뀐 화소의 자리 퍼짐. (화소 수, x 와 y 의 분산, y 의 평균)
struct Spread {
	count: usize,
	variance_x: f64,
	variance_y: f64,
	mean_y: f64,
}

//==============================================================================
/// 바뀐 화소의 자리 퍼짐. (칸 하나에서 x, y 의 분산과 y 의 평균)
//==============================================================================
fn read_spread(plain: &[u8], changed: &[u8], column: usize) -> Spread {
	let mut point_list: Vec<(f64, f64)> = Vec::new();
	for pixel_y in 0..HEIGHT {
		for pixel_x in 0..WIDTH {
			let index = (pixel_y * WIDTH + pixel_x) * 4;
			if read_column(pixel_x) == column && !is_same_pixel(plain, changed, index) {
				point_list.push((pixel_x as f64, pixel_y as f64));
			}
		}
	}
	let count = point_list.len().max(1) as f64;
	let mean_x = point_list.iter().fold(0.0, |sum, point| sum + point.0) / count;
	let mean_y = point_list.iter().fold(0.0, |sum, point| sum + point.1) / count;
	let variance_x = point_list.iter().fold(0.0, |sum, point| sum + (point.0 - mean_x) * (point.0 - mean_x)) / count;
	let variance_y = point_list.iter().fold(0.0, |sum, point| sum + (point.1 - mean_y) * (point.1 - mean_y)) / count;
	Spread { count: point_list.len(), variance_x, variance_y, mean_y }
}

//==============================================================================
/// 화면을 지우고 그린 뒤 화소를 읽는다. (그리기는 draw 가 한다)
//==============================================================================
fn read_frame(gl: &GlContext, framebuffer: GlFramebuffer, renderer: &mut ToonRenderer, view_matrix: &Matrix4, projection_matrix: &Matrix4, draw: &mut dyn FnMut(&mut ToonRenderer)) -> Vec<u8> {
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		gl.viewport(0, 0, WIDTH as i32, HEIGHT as i32);
		gl.clear_color(0.2, 0.25, 0.3, 1.0);
		gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
	}
	renderer.begin_frame_with_matrices(gl, view_matrix, projection_matrix);
	draw(renderer);
	renderer.end_frame(gl);
	let mut pixels = vec![0u8; WIDTH * HEIGHT * 4];
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		gl.read_pixels(0, 0, WIDTH as i32, HEIGHT as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
	}
	pixels
}

//==============================================================================
/// 하이라이트와 림을 끈 꼴. (밝기가 확산 몫만이다)
//==============================================================================
fn diffuse(options: ToonDrawOptions) -> ToonDrawOptions {
	ToonDrawOptions { specular_scale: 0.0, rim_scale: 0.0, ..options }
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
	sphere_builder.add_part(&create_sphere_geometry(0.62, 48, 24, std::f64::consts::PI), &Matrix4::create_identity(), "#c8b8a0", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
	let sphere_mesh = renderer.create_mesh(gl, &sphere_builder.read_arrays()).expect("구 모형");
	let mut panel_builder = MeshBuilder::new();
	panel_builder.add_part(&create_box_geometry(1.4, 1.4, 0.01), &Matrix4::create_identity(), "#e0d0c0", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
	let panel_mesh = renderer.create_mesh(gl, &panel_builder.read_arrays()).expect("판 모형");
	let create_texture = |renderer: &ToonRenderer, texture_width: u32, texture_height: u32, data: &[u8], is_color_data: bool| -> GlTexture {
		renderer.create_texture(gl, texture_width, texture_height, data, ToonTextureOptions { is_mipmapped: false, is_repeated: true, is_color_data, ..ToonTextureOptions::default() }).expect("텍스처")
	};
	// 그늘 색 둘. (곱할 붉은 기, 바꿀 푸른 색)
	let tint_texture = create_texture(&renderer, 1, 1, &[230, 140, 160, 255], true);
	let blue_texture = create_texture(&renderer, 1, 1, &[90, 140, 255, 255], true);
	// 얼굴 그림자 맵: u 가 커질수록 문턱이 커지는 기울기. (빛이 오른쪽에서 올 때 오른쪽부터 밝다)
	let mut face_data = vec![0u8; 64 * 4];
	for index in 0..64 {
		let threshold = (index as f64 / 63.0 * 255.0).round() as u8;
		face_data[index * 4..index * 4 + 4].copy_from_slice(&[threshold, threshold, threshold, 255]);
	}
	let face_texture = renderer.create_texture(gl, 64, 1, &face_data, ToonTextureOptions { is_mipmapped: false, is_repeated: false, is_color_data: false, ..ToonTextureOptions::default() }).expect("얼굴 그림자 맵");
	// 머리카락 이동 텍스처: u 쪽으로 넉 줄마다 0 과 255. (결마다 띠가 엇갈림)
	let mut shift_data = vec![0u8; 16 * 4];
	for index in 0..16 {
		let shift = if (index / 2) % 2 == 0 { 0 } else { 255 };
		shift_data[index * 4..index * 4 + 4].copy_from_slice(&[shift, shift, shift, 255]);
	}
	let shift_texture = renderer.create_texture(gl, 16, 1, &shift_data, ToonTextureOptions { is_mipmapped: false, is_repeated: true, is_filtered: false, is_color_data: false, ..ToonTextureOptions::default() }).expect("이동 텍스처");
	// 새 꼴을 주지 않은 그림의 재료. (노멀 맵, 마스크, 매트캡, 상자 투영)
	let mut normal_data = vec![0u8; 4 * 4 * 4];
	for index in 0..16 {
		let texel: [u8; 4] = if (index / 4) % 2 == 0 { [128, 204, 230, 255] } else { [128, 52, 230, 255] };
		normal_data[index * 4..index * 4 + 4].copy_from_slice(&texel);
	}
	let normal_texture = create_texture(&renderer, 4, 4, &normal_data, false);
	let mut mask_data = vec![0u8; 4 * 4 * 4];
	for index in 0..16 {
		let red = if (index / 4) % 2 == 0 { 255 } else { 0 };
		mask_data[index * 4..index * 4 + 4].copy_from_slice(&[red, 255, 255, 0]);
	}
	let mask_texture = renderer.create_texture(gl, 4, 4, &mask_data, ToonTextureOptions { is_mipmapped: false, is_repeated: true, is_filtered: false, is_color_data: false, ..ToonTextureOptions::default() }).expect("마스크");
	let matcap_texture = renderer.create_texture(gl, 2, 2, &[60, 60, 70, 255, 255, 255, 255, 255, 60, 60, 70, 255, 160, 160, 180, 255], ToonTextureOptions { is_mipmapped: false, is_repeated: false, ..ToonTextureOptions::default() }).expect("매트캡");
	let checker_texture = renderer.create_texture(gl, 2, 2, &[240, 240, 240, 255, 40, 40, 40, 255, 40, 40, 40, 255, 240, 240, 240, 255], ToonTextureOptions { is_mipmapped: false, is_repeated: true, is_filtered: false, ..ToonTextureOptions::default() }).expect("체커");
	let sphere_view = Matrix4::create_look_at(Vector3::create(0.0, 0.8, 4.4), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	let panel_view = Matrix4::create_look_at(Vector3::create(0.0, 0.0, 3.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	let projection_matrix = Matrix4::create_perspective(0.6, WIDTH as f64 / HEIGHT as f64, 0.1, 50.0);
	// 구의 이음매(u = 0)를 뒤로 돌린다.
	let sphere_turn = Matrix4::create_rotation_y(std::f64::consts::PI);
	let sphere_matrix_list: Vec<Matrix4> = [-1.6, 0.0, 1.6].iter().map(|offset_x| {
		let mut matrix = Matrix4::create_translation(*offset_x, 0.0, 0.0);
		matrix.multiply(&sphere_turn);
		matrix
	}).collect();
	let read_sphere_frame = |renderer: &mut ToonRenderer, options_list: &[ToonDrawOptions]| -> Vec<u8> {
		read_frame(gl, framebuffer, renderer, &sphere_view, &projection_matrix, &mut |renderer: &mut ToonRenderer| {
			for (index, options) in options_list.iter().enumerate() {
				renderer.draw_mesh(gl, &sphere_mesh, &sphere_matrix_list[index], *options);
			}
		})
	};
	let read_panel_frame = |renderer: &mut ToonRenderer, options: ToonDrawOptions| -> Vec<u8> {
		read_frame(gl, framebuffer, renderer, &panel_view, &projection_matrix, &mut |renderer: &mut ToonRenderer| {
			renderer.draw_mesh(gl, &panel_mesh, &Matrix4::create_identity(), options);
		})
	};
	let plain_options = ToonDrawOptions::default();
	// 1. 새 꼴을 주지 않은 그림. (기존 기능을 많이 켬, 판끼리 견주기의 화면)
	renderer.set_specular(0.6, 64.0, 0.0, [1.0, 1.0, 1.0]);
	renderer.set_rim_light([0.5, 0.55, 0.7], 3.0, 0.2, 0.0);
	let legacy_options_list = [
		ToonDrawOptions { normal_texture: Some(normal_texture), normal_scale: 1.5, uv_transform: [0.0, 0.0, 6.0, 6.0], ..ToonDrawOptions::default() },
		ToonDrawOptions { mask_texture: Some(mask_texture), matcap_texture: Some(matcap_texture), matcap_strength: 0.6, uv_transform: [0.0, 0.0, 8.0, 8.0], ..ToonDrawOptions::default() },
		ToonDrawOptions { base_color_texture: Some(checker_texture), box_projection_scale: 2.0, normal_texture: Some(normal_texture), ..ToonDrawOptions::default() },
	];
	let legacy = read_sphere_frame(&mut renderer, &legacy_options_list);
	let legacy_panel = read_panel_frame(&mut renderer, plain_options);
	let plain = read_sphere_frame(&mut renderer, &[plain_options, plain_options, plain_options]);
	// 2. 기능을 켜지 않은 꼴. (텍스처 None, 세기 0, 다른 칸만 줌)
	let off_null = read_sphere_frame(&mut renderer, &[ToonDrawOptions { shade_color_texture: None, ..ToonDrawOptions::default() }, ToonDrawOptions { face_shadow_texture: None, ..ToonDrawOptions::default() }, ToonDrawOptions { hair_highlight_strength: 0.0, hair_highlight_secondary_strength: 0.0, ..ToonDrawOptions::default() }]);
	let off_other = read_sphere_frame(&mut renderer, &[
		ToonDrawOptions { shade_color_blend: ToonShadeColorBlend::Replace, ..ToonDrawOptions::default() },
		ToonDrawOptions { face_forward: [1.0, 0.0, 0.0], face_right: [0.0, 0.0, -1.0], face_shadow_softness: 0.3, ..ToonDrawOptions::default() },
		ToonDrawOptions { hair_highlight_color: [1.0, 0.0, 0.0], hair_tangent_axis: ToonHairTangentAxis::U, hair_shift_texture: Some(shift_texture), hair_highlight_exponent: 4.0, ..ToonDrawOptions::default() },
	]);
	let legacy_off_list: Vec<ToonDrawOptions> = legacy_options_list.iter().map(|options| ToonDrawOptions { shade_color_texture: None, face_shadow_texture: None, hair_highlight_strength: 0.0, ..*options }).collect();
	let legacy_off = read_sphere_frame(&mut renderer, &legacy_off_list);
	// 3. 같은 프레임에 섞어 그리기. (칸 0 은 그늘 색, 칸 1 은 꼴 없음, 칸 2 는 머리카락)
	let mixed = read_sphere_frame(&mut renderer, &[ToonDrawOptions { shade_color_texture: Some(blue_texture), shade_color_blend: ToonShadeColorBlend::Replace, ..ToonDrawOptions::default() }, plain_options, ToonDrawOptions { hair_highlight_strength: 0.8, ..ToonDrawOptions::default() }]);
	let mixed_face = read_sphere_frame(&mut renderer, &[plain_options, ToonDrawOptions { face_shadow_texture: Some(face_texture), ..ToonDrawOptions::default() }, plain_options]);
	// 4. 그늘 색 텍스처. (하이라이트와 림을 끈 그림으로, 밝기가 확산 몫만이다)
	let diffuse_plain = read_sphere_frame(&mut renderer, &[diffuse(plain_options), diffuse(plain_options), diffuse(plain_options)]);
	let shade_multiply = read_sphere_frame(&mut renderer, &[
		diffuse(ToonDrawOptions { shade_color_texture: Some(tint_texture), ..ToonDrawOptions::default() }),
		diffuse(ToonDrawOptions { shade_color_texture: Some(tint_texture), shade_color_blend: ToonShadeColorBlend::Multiply, ..ToonDrawOptions::default() }),
		diffuse(ToonDrawOptions { shade_color_texture: Some(blue_texture), shade_color_blend: ToonShadeColorBlend::Replace, ..ToonDrawOptions::default() }),
	]);
	let shade_explicit = read_sphere_frame(&mut renderer, &[diffuse(ToonDrawOptions { shade_color_texture: Some(tint_texture), shade_color_blend: ToonShadeColorBlend::Multiply, ..ToonDrawOptions::default() }), diffuse(plain_options), diffuse(plain_options)]);
	// 5. 머리카락 하이라이트. (해를 앞 위에, 하이라이트와 림은 끄고 띠만 본다)
	renderer.set_specular(0.0, 64.0, 0.0, [1.0, 1.0, 1.0]);
	renderer.set_rim_light([0.0, 0.0, 0.0], 0.0, 0.2, 0.0);
	renderer.set_sun_direction([-0.3, -0.5, -1.0]);
	let hair_plain = read_sphere_frame(&mut renderer, &[plain_options, plain_options, plain_options]);
	let hair_axis = read_sphere_frame(&mut renderer, &[
		ToonDrawOptions { hair_highlight_strength: 1.0, hair_tangent_axis: ToonHairTangentAxis::V, ..ToonDrawOptions::default() },
		ToonDrawOptions { hair_highlight_strength: 1.0, hair_tangent_axis: ToonHairTangentAxis::U, ..ToonDrawOptions::default() },
		ToonDrawOptions { hair_highlight_secondary_strength: 1.0, ..ToonDrawOptions::default() },
	]);
	let hair_layers = read_sphere_frame(&mut renderer, &[
		ToonDrawOptions { hair_highlight_strength: 1.0, hair_highlight_secondary_strength: 1.0, ..ToonDrawOptions::default() },
		ToonDrawOptions { hair_highlight_strength: 1.0, hair_shift_texture: Some(shift_texture), uv_transform: [0.0, 0.0, 4.0, 1.0], ..ToonDrawOptions::default() },
		ToonDrawOptions { hair_highlight_strength: 1.0, hair_highlight_shift: -0.3, ..ToonDrawOptions::default() },
	]);
	let hair_shift_reference = read_sphere_frame(&mut renderer, &[
		ToonDrawOptions { hair_highlight_strength: 1.0, ..ToonDrawOptions::default() },
		ToonDrawOptions { hair_highlight_strength: 1.0, uv_transform: [0.0, 0.0, 4.0, 1.0], ..ToonDrawOptions::default() },
		ToonDrawOptions { hair_highlight_strength: 1.0, ..ToonDrawOptions::default() },
	]);
	let hair_control = read_sphere_frame(&mut renderer, &[
		ToonDrawOptions { hair_highlight_strength: 1.0, hair_highlight_secondary_strength: 1.0, ..ToonDrawOptions::default() },
		ToonDrawOptions { hair_highlight_strength: 1.0, control_texture: Some(shift_texture), hair_shift_scale: 1.0, uv_transform: [0.0, 0.0, 4.0, 1.0], ..ToonDrawOptions::default() },
		ToonDrawOptions { hair_highlight_strength: 1.0, hair_highlight_shift: -0.3, ..ToonDrawOptions::default() },
	]);
	let hair_control_off = read_sphere_frame(&mut renderer, &[
		ToonDrawOptions { hair_highlight_strength: 1.0, ..ToonDrawOptions::default() },
		ToonDrawOptions { hair_highlight_strength: 1.0, control_texture: Some(shift_texture), uv_transform: [0.0, 0.0, 4.0, 1.0], ..ToonDrawOptions::default() },
		ToonDrawOptions { hair_highlight_strength: 1.0, ..ToonDrawOptions::default() },
	]);
	let hair_control_half = read_sphere_frame(&mut renderer, &[
		ToonDrawOptions { hair_highlight_strength: 1.0, hair_highlight_secondary_strength: 1.0, ..ToonDrawOptions::default() },
		ToonDrawOptions { hair_highlight_strength: 1.0, control_texture: Some(shift_texture), hair_shift_scale: 0.5, uv_transform: [0.0, 0.0, 4.0, 1.0], ..ToonDrawOptions::default() },
		ToonDrawOptions { hair_highlight_strength: 1.0, hair_highlight_shift: -0.3, ..ToonDrawOptions::default() },
	]);
	// 6. 얼굴 그림자 맵. (판을 정면에서, 해를 머리 둘레 수평으로 돌린다, 각은 앞에서 오른쪽으로)
	let face_options = ToonDrawOptions { face_shadow_texture: Some(face_texture), face_forward: [0.0, 0.0, 1.0], face_right: [1.0, 0.0, 0.0], face_shadow_softness: 0.02, ..ToonDrawOptions::default() };
	let read_face_frame = |renderer: &mut ToonRenderer, degree: f64| -> Vec<u8> {
		let radian = degree * std::f64::consts::PI / 180.0;
		renderer.set_sun_direction([-radian.sin(), 0.0, -radian.cos()]);
		read_panel_frame(renderer, face_options)
	};
	let face_degree_list = [30.0, 60.0, 90.0, 120.0, 150.0];
	let face_light_list: Vec<PanelLight> = face_degree_list.iter().map(|degree| read_panel_light(&read_face_frame(&mut renderer, *degree))).collect();
	let face_right = read_face_frame(&mut renderer, 60.0);
	let face_left = read_face_frame(&mut renderer, -60.0);
	let face_side_right = read_face_frame(&mut renderer, 90.0);
	let face_side_left = read_face_frame(&mut renderer, -90.0);
	renderer.set_sun_direction([-1.0, 0.0, 0.0]);
	let face_plain_side = read_panel_frame(&mut renderer, plain_options);
	let error = unsafe { gl.get_error() };
	check(&mut check_count, error == 0, &format!("GL 오류 없음 ({})", error));

	let off_null_counts = count_differences(&plain, &off_null);
	let off_other_counts = count_differences(&plain, &off_other);
	let legacy_off_counts = count_differences(&legacy, &legacy_off);
	println!("  끈 꼴(텍스처 None, 세기 0): 칸마다 다른 화소 {:?}, 다른 칸만 준 꼴: {:?}, 기존 기능에 끈 꼴을 더함: {:?}", off_null_counts, off_other_counts, legacy_off_counts);
	check(&mut check_count, off_null_counts.iter().all(|count| *count == 0), "텍스처 None, 세기 0 은 주지 않은 그리기와 화소가 같음");
	check(&mut check_count, off_other_counts.iter().all(|count| *count == 0), "텍스처나 세기 없이 다른 칸만 준 꼴은 주지 않은 그리기와 화소가 같음");
	check(&mut check_count, legacy_off_counts.iter().all(|count| *count == 0), "노멀 맵, 마스크, 매트캡, 상자 투영 그리기에 끈 꼴을 더해도 화소가 같음");
	let mixed_plain = count_differences(&plain, &mixed);
	let mixed_face_plain = count_differences(&plain, &mixed_face);
	println!("  섞어 그린 프레임: 꼴 없는 칸 대 그대로 {}, 얼굴 맵 옆 칸 {}, {}, 켠 칸 {}, {}, {}", mixed_plain[1], mixed_face_plain[0], mixed_face_plain[2], mixed_plain[0], mixed_plain[2], mixed_face_plain[1]);
	check(&mut check_count, mixed_plain[1] == 0 && mixed_face_plain[0] == 0 && mixed_face_plain[2] == 0, "같은 프레임의 꼴 없는 그리기는 화소 그대로");
	check(&mut check_count, mixed_plain[0] > 300 && mixed_plain[2] > 50 && mixed_face_plain[1] > 300, &format!("같은 프레임의 켠 그리기는 바뀜 ({}, {}, {})", mixed_plain[0], mixed_plain[2], mixed_face_plain[1]));
	let shade_multiply_default = read_shade_change(&diffuse_plain, &shade_multiply, 0);
	let shade_multiply_change = read_shade_change(&diffuse_plain, &shade_multiply, 1);
	let shade_replace = read_shade_change(&diffuse_plain, &shade_multiply, 2);
	for (name, change) in [("Multiply 기본", &shade_multiply_default), ("Multiply", &shade_multiply_change), ("Replace", &shade_replace)] {
		println!("  그늘 색 {}: 구 화소 {} 가운데 바뀐 것 {}, 어두운 다섯째 {} 가운데 {}, 밝은 다섯째 가운데 {}, 밝아진 것 {}", name, change.sphere_count, change.changed_count, change.fifth, change.dark_changed, change.bright_changed, change.brightened_count);
		check(&mut check_count, change.sphere_count > 2000, &format!("구가 그려짐 ({})", change.sphere_count));
		check(&mut check_count, change.changed_count > 500, &format!("그늘 색 {} 은 그늘 쪽을 바꿈 ({})", name, change.changed_count));
		check(&mut check_count, change.dark_changed == change.fifth, &format!("그늘 색 {} 은 어두운 다섯째를 모두 바꿈 ({} / {})", name, change.dark_changed, change.fifth));
		check(&mut check_count, change.bright_changed == 0, &format!("그늘 색 {} 은 밝은 면(밝은 다섯째)을 그대로 둠 ({})", name, change.bright_changed));
	}
	check(&mut check_count, shade_multiply_default.brightened_count == 0 && shade_multiply_change.brightened_count == 0, "Multiply 는 어떤 화소도 밝게 하지 않음");
	check(&mut check_count, shade_replace.brightened_count > 300, &format!("Replace 는 그늘 쪽을 텍셀 색(밝은 파랑)으로 바꿈 ({})", shade_replace.brightened_count));
	let shade_default = count_differences(&shade_multiply, &shade_explicit);
	check(&mut check_count, shade_default[0] == 0, &format!("shade_color_blend 를 주지 않으면 Multiply 와 화소가 같음 ({})", shade_default[0]));
	let vertical = read_spread(&hair_plain, &hair_axis, 0);
	let horizontal = read_spread(&hair_plain, &hair_axis, 1);
	println!("  머리카락 띠 v 결: 화소 {}, 분산 x {:.1}, y {:.1} / u 결: 화소 {}, 분산 x {:.1}, y {:.1}", vertical.count, vertical.variance_x, vertical.variance_y, horizontal.count, horizontal.variance_x, horizontal.variance_y);
	check(&mut check_count, vertical.count > 150 && horizontal.count > 150, &format!("머리카락 하이라이트 띠가 생김 ({}, {})", vertical.count, horizontal.count));
	check(&mut check_count, vertical.variance_x > vertical.variance_y * 2.0, "hair_tangent_axis V 면 띠가 가로로 늘어남");
	check(&mut check_count, horizontal.variance_y > horizontal.variance_x * 2.0, "hair_tangent_axis U 면 띠가 세로로 늘어남");
	let hair_secondary = read_spread(&hair_plain, &hair_axis, 2);
	let hair_layer_counts = count_differences(&hair_axis, &hair_layers);
	let hair_shift_texture_counts = count_differences(&hair_shift_reference, &hair_layers);
	let hair_shift_moved = read_spread(&hair_plain, &hair_layers, 2);
	let hair_shift_original = read_spread(&hair_plain, &hair_shift_reference, 2);
	println!("  둘째 겹만: 화소 {}, 두 겹 대 첫째 겹 다른 화소 {}, 이동 텍스처 대 없음 {}, 이동 -0.3 띠 y 평균 {:.1} 대 0.1 {:.1}", hair_secondary.count, hair_layer_counts[0], hair_shift_texture_counts[1], hair_shift_moved.mean_y, hair_shift_original.mean_y);
	check(&mut check_count, hair_secondary.count > 150, &format!("둘째 겹만 켜도 띠가 생김 ({})", hair_secondary.count));
	check(&mut check_count, hair_layer_counts[0] > 50, &format!("둘째 겹을 더하면 화면이 바뀜 ({})", hair_layer_counts[0]));
	check(&mut check_count, hair_shift_texture_counts[1] > 50, &format!("이동 텍스처가 띠를 바꿈 ({})", hair_shift_texture_counts[1]));
	check(&mut check_count, (hair_shift_moved.mean_y - hair_shift_original.mean_y).abs() > 3.0, "hair_highlight_shift 가 띠를 옮김");
	let hair_control_same = count_differences(&hair_layers, &hair_control);
	let hair_control_off_counts = count_differences(&hair_shift_reference, &hair_control_off);
	let hair_control_half_counts = [count_differences(&hair_layers, &hair_control_half)[1], count_differences(&hair_shift_reference, &hair_control_half)[1]];
	check(&mut check_count, hair_control_same.iter().all(|count| *count == 0), &format!("control_texture R 과 hair_shift_scale 1 은 hair_shift_texture 와 화소까지 같음 ({:?})", hair_control_same));
	check(&mut check_count, hair_control_off_counts.iter().all(|count| *count == 0), &format!("hair_shift_scale 을 주지 않은 control_texture 는 이동이 없는 화면과 같음 ({:?})", hair_control_off_counts));
	check(&mut check_count, hair_control_half_counts[0] > 0 && hair_control_half_counts[1] > 0, &format!("hair_shift_scale 0.5 는 배 1 과도, 이동 없음과도 다름 ({:?})", hair_control_half_counts));
	let face_summary: Vec<String> = face_light_list.iter().map(|light| format!("{:.1}% (경계 x {})", light.lit_count as f64 / light.panel_count as f64 * 100.0, light.edge)).collect();
	println!("  얼굴 그림자 맵 해 30, 60, 90, 120, 150 도: 밝은 화소 {}", face_summary.join(", "));
	for index in 0..face_light_list.len() {
		check(&mut check_count, face_light_list[index].panel_count > 15000, &format!("판이 그려짐 ({})", face_light_list[index].panel_count));
		if index > 0 {
			check(&mut check_count, face_light_list[index].lit_count < face_light_list[index - 1].lit_count, "해가 뒤로 돌수록 밝은 화소가 줆");
			check(&mut check_count, face_light_list[index].edge > face_light_list[index - 1].edge, "해가 뒤로 돌수록 그늘 경계가 오른쪽으로 옮겨 감");
		}
	}
	let face_side_light = read_panel_light(&face_side_right);
	let face_plain_side_light = read_panel_light(&face_plain_side);
	let side_fraction = face_side_light.lit_count as f64 / face_side_light.panel_count as f64;
	check(&mut check_count, side_fraction > 0.45 && side_fraction < 0.55, &format!("해가 옆(90 도)이면 판이 반쯤 밝음 ({:.1}%)", side_fraction * 100.0));
	check(&mut check_count, face_plain_side_light.brightest - face_plain_side_light.darkest < 3, &format!("얼굴 맵을 주지 않은 판은 해가 옆이어도 고른 밝기 ({} ~ {})", face_plain_side_light.darkest, face_plain_side_light.brightest));
	let face_mirror = read_mirror_difference(&face_right, &face_left);
	let face_side_mirror = read_mirror_difference(&face_side_right, &face_side_left);
	println!("  좌우 거울: 해 +60 도 대 -60 도 다른 화소 {} (가장 큰 차 {}), +90 도 대 -90 도 {} (가장 큰 차 {})", face_mirror.0, face_mirror.1, face_side_mirror.0, face_side_mirror.1);
	// 실수 셈의 차례가 좌우에서 달라 반올림이 GPU 에 따라 한 단계 갈린다.
	check(&mut check_count, face_mirror.1 <= 1 && face_side_mirror.1 <= 1, "해가 오른쪽일 때와 왼쪽일 때 화면이 좌우로 뒤집혀 맞음");
	if let Ok(dump_path) = std::env::var("SCREEN_DUMP_PATH") {
		std::fs::write(format!("{}_legacy.rgba", dump_path), &legacy).unwrap();
		std::fs::write(format!("{}_legacypanel.rgba", dump_path), &legacy_panel).unwrap();
	}
	for texture in [tint_texture, blue_texture, face_texture, shift_texture, normal_texture, mask_texture, matcap_texture, checker_texture] {
		renderer.delete_texture(gl, texture);
	}
	renderer.delete_mesh(gl, sphere_mesh);
	renderer.delete_mesh(gl, panel_mesh);
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, None);
		gl.delete_framebuffer(framebuffer);
		gl.delete_renderbuffer(depth_renderbuffer);
		gl.delete_texture(color_texture);
	}
	println!("툰 그늘 색 텍스처, 얼굴 그림자 맵, 머리카락 하이라이트 찍기 시험 통과 ({} 검사)", check_count);
}
