//==============================================================================
//! 툰 여러 줄 램프와 반사 램프의 찍기 시험. (원본 tests/graphics3d/toonramprowschrome.test.mjs 와 같은 장면, 같은 검사)
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 480 x 200 프레임버퍼(RGBA8, 깊이 24, MSAA 없음)에 구를 화면 세 칸에 하나씩 그린다.
//!   해는 앞(카메라 쪽)에서 오고 바탕빛(하늘, 땅)과 채움 빛은 0 이다.
//! - 끈 값은 화소가 그대로다: 램프 텍스처가 없는 빛 묶음의 ramp_row, ramp_row_from_control, specular_ramp_offset_strength, 한 줄 램프 텍스처(row_count 1)의 ramp_row 는 주지 않은 그리기와 같다.
//! - 줄 고르기: 세 줄 램프 텍스처의 ramp_row r 은 그 줄만 한 줄 텍스처로 준 그리기와 화소가 같다. 7 은 마지막 줄로 막는다.
//!   (원본의 0.6 반올림 칸은 러스트에서 타입(u32)이 막으니 1 로 본다) 가운데 화소는 고른 줄의 마지막 텍셀이다. (흰 구, 앞 해의 반 램버트 좌표 1, 감마 색 공간의 왕복)
//! - 컨트롤 텍스처 G 로 줄 고르기: G 0, 128, 255 는 ramp_row 0, 1, 2 와 화소가 같다. (G x (확산 줄 수 - 1) 을 반올림) 컨트롤 텍스처가 없으면 ramp_row 를 쓴다.
//! - 반사 램프 칸: 검은 구의 가운데 화소(블린 퐁 값이 1 에 가깝다)는 마지막 칸 색 c 의 255 x c^(1 / 2.2) 다. 비우면 칸을 주기 전과 같다.
//! - 램프 텍스처의 반사 줄: 확산 두 줄 아래 반사 두 줄의 텍스처에서 검은 구의 가운데 화소는 고른 줄의 반사 줄 색이다. 반사 칸이 같이 있어도 텍스처가 먼저다.
//! - 좌표 옮김: 마스크 A 255 와 세기 -0.5 는 가운데 좌표를 0.5 로 내려 가운데 칸 색이 된다. A 128 은 거의 옮기지 않고, 세기 0 은 마스크만 준 그리기와 같다.
//! - GL 오류가 없다. 탐침 화소는 원본 판과 같은 값이다.
//! - GL 컨텍스트를 짓지 못하면 실패한다. (말없이 건너뛰지 않는다)
//! - 실행: cargo test --test toonramprows
//==============================================================================
use vanilla::core::graphic::{GlFramebuffer, GlTexture};
use vanilla::{create_sphere_geometry, Engine, EngineConfiguration, GlContext, Matrix4, MeshBuilder, ToonDrawOptions, ToonMesh, ToonPartOptions, ToonRampTextureOptions, ToonRenderer, ToonSpecularRamp, ToonTextureOptions, Vector3};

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
/// 칸마다 다른 화소 수. (RGB 가운데 하나라도 다르면 다른 화소)
//==============================================================================
fn count_differences(first: &[u8], second: &[u8]) -> [u32; 3] {
	let mut different_counts = [0u32; 3];
	for pixel_y in 0..HEIGHT {
		for pixel_x in 0..WIDTH {
			let index = (pixel_y * WIDTH + pixel_x) * 4;
			if first[index] != second[index] || first[index + 1] != second[index + 1] || first[index + 2] != second[index + 2] {
				different_counts[read_column(pixel_x)] += 1;
			}
		}
	}
	different_counts
}

//==============================================================================
/// 가운데 화소의 RGB. (x 240, y 100, 읽은 프레임버퍼의 줄 차례, 원본 readCenter 와 같다)
//==============================================================================
fn read_center(pixels: &[u8]) -> [f64; 3] {
	let index = (100 * WIDTH + 240) * 4;
	[pixels[index] as f64, pixels[index + 1] as f64, pixels[index + 2] as f64]
}

//==============================================================================
/// 화소가 셈한 값과 채널마다 1 안인지.
//==============================================================================
fn is_near(pixel: [f64; 3], expected: [f64; 3]) -> bool {
	(0..3).all(|channel| (pixel[channel] - expected[channel]).abs() <= 1.0)
}

//==============================================================================
/// 화소를 글로. (정수면 정수, 아니면 소수 한 자리, 원본 formatPixel 과 같다)
//==============================================================================
fn format_pixel(pixel: [f64; 3]) -> String {
	let format_value = |value: f64| if value.fract() == 0.0 { format!("{}", value) } else { format!("{:.1}", value) };
	format!("({}, {}, {})", format_value(pixel[0]), format_value(pixel[1]), format_value(pixel[2]))
}

//==============================================================================
/// 칸마다 다른 화소 수를 글로.
//==============================================================================
fn format_counts(counts: [u32; 3]) -> String {
	format!("{}, {}, {}", counts[0], counts[1], counts[2])
}

//==============================================================================
/// 선형 색 c 의 감마 화소. (255 x c^(1 / 2.2))
//==============================================================================
fn read_gamma_pixel(color: [f64; 3]) -> [f64; 3] {
	color.map(|value| 255.0 * value.powf(1.0 / 2.2))
}

/// 프레임 하나를 찍는 데 쓰는 것. (GL, 프레임버퍼, 보기, 투영)
struct FrameTarget<'a> {
	gl: &'a GlContext,
	framebuffer: GlFramebuffer,
	view_matrix: Matrix4,
	projection_matrix: Matrix4,
}

//==============================================================================
/// 한 프레임을 찍는다. (같은 모형을 칸마다 꼴 하나씩)
//==============================================================================
fn read_frame(target: &FrameTarget, renderer: &mut ToonRenderer, mesh: &ToonMesh, options_list: [ToonDrawOptions; 3]) -> Vec<u8> {
	let gl = target.gl;
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target.framebuffer));
		gl.viewport(0, 0, WIDTH as i32, HEIGHT as i32);
		gl.clear_color(0.2, 0.25, 0.3, 1.0);
		gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
	}
	renderer.begin_frame_with_matrices(gl, &target.view_matrix, &target.projection_matrix);
	for (index, options) in options_list.iter().enumerate() {
		renderer.draw_mesh(gl, mesh, &Matrix4::create_translation(-1.6 + 1.6 * index as f64, 0.0, 0.0), *options);
	}
	renderer.end_frame(gl);
	let mut pixels = vec![0u8; WIDTH * HEIGHT * 4];
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target.framebuffer));
		gl.read_pixels(0, 0, WIDTH as i32, HEIGHT as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
	}
	pixels
}

//==============================================================================
/// 텍스처 짓기. (텍셀 줄, 거르지 않음, 원본 createTexture 와 같다)
//==============================================================================
fn create_texture(renderer: &ToonRenderer, gl: &GlContext, texture_width: u32, row_list: &[Vec<[u8; 4]>], is_color_data: bool) -> GlTexture {
	let data: Vec<u8> = row_list.iter().flat_map(|row| row.iter().flat_map(|texel| texel.iter().copied())).collect();
	renderer.create_texture(gl, texture_width, row_list.len() as u32, &data, ToonTextureOptions { is_mipmapped: false, is_repeated: false, is_filtered: false, is_color_data, ..ToonTextureOptions::default() }).expect("텍스처")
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
	let geometry = create_sphere_geometry(0.62, 48, 24, std::f64::consts::PI);
	let mut white_builder = MeshBuilder::new();
	white_builder.add_part(&geometry, &Matrix4::create_identity(), "#ffffff", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
	let white_mesh = renderer.create_mesh(gl, &white_builder.read_arrays()).expect("흰 구 모형");
	let mut black_builder = MeshBuilder::new();
	black_builder.add_part(&geometry, &Matrix4::create_identity(), "#000000", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
	let black_mesh = renderer.create_mesh(gl, &black_builder.read_arrays()).expect("검은 구 모형");
	let target = FrameTarget {
		gl,
		framebuffer,
		view_matrix: Matrix4::create_look_at(Vector3::create(0.0, 0.0, 4.4), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0)),
		projection_matrix: Matrix4::create_perspective(0.6, WIDTH as f64 / HEIGHT as f64, 0.1, 50.0),
	};
	// 확산 줄: 왼쪽이 어둡고 오른쪽이 밝다. (마지막 텍셀이 줄마다 다르다, 밝기 범위가 있어야 해의 받는 몫이 1 이 된다)
	let diffuse_row_list: Vec<Vec<[u8; 4]>> = vec![
		vec![[20, 20, 20, 255], [80, 70, 60, 255], [160, 140, 120, 255], [255, 200, 150, 255]],
		vec![[20, 20, 20, 255], [60, 80, 90, 255], [120, 160, 190, 255], [150, 220, 255, 255]],
		vec![[20, 20, 20, 255], [70, 90, 60, 255], [140, 180, 120, 255], [200, 255, 180, 255]],
	];
	let rows_texture = create_texture(&renderer, gl, 4, &diffuse_row_list, true);
	let single_row_texture_list: Vec<GlTexture> = diffuse_row_list.iter().map(|row| create_texture(&renderer, gl, 4, std::slice::from_ref(row), true)).collect();
	// 반사 줄: 확산 두 줄 아래 같은 수. (줄마다 한 색)
	let specular_rows_texture = create_texture(&renderer, gl, 4, &[diffuse_row_list[0].clone(), diffuse_row_list[1].clone(), vec![[200, 120, 60, 255]; 4], vec![[60, 160, 230, 255]; 4]], true);
	let control_texture_list: Vec<GlTexture> = [0u8, 128, 255].iter().map(|green| create_texture(&renderer, gl, 1, &[vec![[0, *green, 0, 255]]], false)).collect();
	let mask_full = create_texture(&renderer, gl, 1, &[vec![[255, 255, 255, 255]]], false);
	let mask_half = create_texture(&renderer, gl, 1, &[vec![[255, 255, 255, 128]]], false);
	let base = ToonDrawOptions { rim_scale: 0.0, has_outline: false, ..ToonDrawOptions::default() };
	let row = |ramp_row: u32| ToonDrawOptions { ramp_row, ..base };
	let control = |control_texture: Option<GlTexture>| ToonDrawOptions { ramp_row_from_control: true, control_texture, ..base };
	let masked = |mask_texture: GlTexture, specular_ramp_offset_strength: f64| ToonDrawOptions { mask_texture: Some(mask_texture), specular_ramp_offset_strength, ..base };
	renderer.set_light([0.0, 0.0, -1.0], [1.0, 1.0, 1.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]);
	renderer.set_specular(0.0, 16.0, 0.0, [1.0, 1.0, 1.0]);
	// 끈 값: 램프 텍스처가 없는 빛 묶음.
	let plain = read_frame(&target, &mut renderer, &white_mesh, [base, base, ToonDrawOptions { mask_texture: Some(mask_full), ..base }]);
	let off_draw = read_frame(&target, &mut renderer, &white_mesh, [row(2), control(Some(control_texture_list[2])), masked(mask_full, 0.7)]);
	// 끈 값: 한 줄 램프 텍스처.
	renderer.set_ramp_texture(Some(single_row_texture_list[0]), true);
	let one_row = read_frame(&target, &mut renderer, &white_mesh, [base, base, base]);
	renderer.set_ramp_texture_with_options(Some(single_row_texture_list[0]), true, ToonRampTextureOptions { row_count: 1, has_specular_rows: false });
	let one_row_options = read_frame(&target, &mut renderer, &white_mesh, [row(1), control(Some(control_texture_list[2])), row(2)]);
	// 줄 고르기.
	renderer.set_ramp_texture_with_options(Some(rows_texture), true, ToonRampTextureOptions { row_count: 3, has_specular_rows: false });
	let rows = read_frame(&target, &mut renderer, &white_mesh, [row(0), row(1), row(2)]);
	let rows_round = read_frame(&target, &mut renderer, &white_mesh, [base, row(1), row(7)]);
	let control_frame = read_frame(&target, &mut renderer, &white_mesh, [control(Some(control_texture_list[0])), control(Some(control_texture_list[1])), control(Some(control_texture_list[2]))]);
	let control_missing = read_frame(&target, &mut renderer, &white_mesh, [control(None), ToonDrawOptions { ramp_row: 1, ..control(None) }, ToonDrawOptions { control_texture: Some(control_texture_list[0]), ramp_row: 2, ..base }]);
	let mut row_reference_list = Vec::new();
	for texture in single_row_texture_list.iter() {
		renderer.set_ramp_texture(Some(*texture), true);
		row_reference_list.push(read_frame(&target, &mut renderer, &white_mesh, [base, base, base]));
	}
	// 반사 램프 칸. (검은 구라 가운데 화소는 하이라이트뿐)
	renderer.set_ramp_texture(None, true);
	renderer.set_specular(1.0, 16.0, 0.0, [1.0, 1.0, 1.0]);
	let specular_plain = read_frame(&target, &mut renderer, &black_mesh, [base, base, base]);
	renderer.set_specular_ramp(ToonSpecularRamp { positions: vec![0.0, 0.3, 0.8], colors: vec![[0.0, 0.0, 0.0], [0.05, 0.2, 0.6], [0.25, 0.5, 1.0]], feathers: vec![0.0, 0.0, 0.0] });
	let specular_stops = read_frame(&target, &mut renderer, &black_mesh, [base, base, base]);
	// 좌표 옮김. (마스크 R 1 은 하이라이트 그대로)
	let mask_only = read_frame(&target, &mut renderer, &black_mesh, [base, ToonDrawOptions { mask_texture: Some(mask_full), ..base }, base]);
	let offset_zero = read_frame(&target, &mut renderer, &black_mesh, [base, masked(mask_full, 0.0), base]);
	let offset_down = read_frame(&target, &mut renderer, &black_mesh, [base, masked(mask_full, -0.5), base]);
	let offset_half = read_frame(&target, &mut renderer, &black_mesh, [base, masked(mask_half, -0.5), base]);
	// 램프 텍스처의 반사 줄. (반사 칸이 남아 있어도 텍스처가 먼저)
	renderer.set_ramp_texture_with_options(Some(specular_rows_texture), true, ToonRampTextureOptions { row_count: 2, has_specular_rows: true });
	let specular_rows_first = read_frame(&target, &mut renderer, &black_mesh, [base, row(0), base]);
	let specular_rows_second = read_frame(&target, &mut renderer, &black_mesh, [base, row(1), base]);
	renderer.clear_specular_ramp();
	let specular_rows_no_stops = read_frame(&target, &mut renderer, &black_mesh, [base, row(1), base]);
	renderer.set_ramp_texture(None, true);
	let specular_cleared = read_frame(&target, &mut renderer, &black_mesh, [base, base, base]);
	let error = unsafe { gl.get_error() };
	check(&mut check_count, error == 0, &format!("GL 오류 없음 ({})", error));

	let off_draw_counts = count_differences(&plain, &off_draw);
	let one_row_counts = count_differences(&one_row, &one_row_options);
	println!("  끈 값 (램프 텍스처 없는 빛 묶음의 ramp_row, G 줄 고르기, 좌표 옮김): 칸마다 다른 화소 {}, 한 줄 텍스처 row_count 1 {}", format_counts(off_draw_counts), format_counts(one_row_counts));
	check(&mut check_count, off_draw_counts.iter().all(|count| *count == 0), "램프 텍스처가 없는 빛 묶음에서 세 꼴은 주지 않은 그리기와 화소가 같음");
	check(&mut check_count, one_row_counts.iter().all(|count| *count == 0), "한 줄 램프 텍스처는 row_count 1 옵션과 ramp_row 에도 화소가 같음");

	let row_visible = count_differences(&one_row, &rows);
	let row_reference: Vec<u32> = (0..3).map(|index| count_differences(&row_reference_list[index], &rows)[index]).collect();
	let rows_round_counts = count_differences(&rows, &rows_round);
	println!("  줄 고르기: 한 줄 텍스처와 다른 화소 {}, 줄마다 한 줄 텍스처 견줌 {}, {}, {}, 1 과 7 {}", format_counts(row_visible), row_reference[0], row_reference[1], row_reference[2], format_counts(rows_round_counts));
	check(&mut check_count, row_visible[0] == 0 && row_visible[1] > 2000 && row_visible[2] > 2000, "줄 0 은 첫 줄 텍스처와 같고 줄 1, 2 는 다름");
	check(&mut check_count, row_reference.iter().all(|count| *count == 0), "ramp_row r 은 그 줄만 준 한 줄 텍스처와 화소가 같음");
	check(&mut check_count, rows_round_counts.iter().all(|count| *count == 0), "ramp_row 7 은 마지막 줄 2");
	let row_expected = [150.0, 220.0, 255.0];
	let row_center = read_center(&rows);
	println!("  줄 1 가운데 화소 {} (셈 {})", format_pixel(row_center), format_pixel(row_expected));
	check(&mut check_count, is_near(row_center, row_expected) && is_near(read_center(&rows_round), row_expected), "줄 1 의 가운데 화소는 그 줄의 마지막 텍셀");

	let control_counts = count_differences(&rows, &control_frame);
	let control_missing_counts = count_differences(&rows, &control_missing);
	println!("  컨트롤 텍스처 G (0, 128, 255): ramp_row 0, 1, 2 견줌 {}, 컨트롤 텍스처 없음과 끈 꼴 {}", format_counts(control_counts), format_counts(control_missing_counts));
	check(&mut check_count, control_counts.iter().all(|count| *count == 0), "G x (확산 줄 수 - 1) 을 반올림한 줄과 화소가 같음");
	check(&mut check_count, control_missing_counts.iter().all(|count| *count == 0), "컨트롤 텍스처가 없거나 ramp_row_from_control 을 끄면 ramp_row 를 씀");

	let stop_expected = read_gamma_pixel([0.25, 0.5, 1.0]);
	let middle_expected = read_gamma_pixel([0.05, 0.2, 0.6]);
	let specular_stops_visible = count_differences(&specular_plain, &specular_stops);
	let specular_cleared_counts = count_differences(&specular_plain, &specular_cleared);
	let specular_stops_center = read_center(&specular_stops);
	let specular_plain_center = read_center(&specular_plain);
	println!("  반사 램프 칸: 칸 없는 하이라이트와 다른 화소 {}, 비운 뒤 {}, 가운데 {} (셈 {}), 칸 없음 가운데 {}", format_counts(specular_stops_visible), format_counts(specular_cleared_counts), format_pixel(specular_stops_center), format_pixel(stop_expected), format_pixel(specular_plain_center));
	check(&mut check_count, specular_stops_visible[1] > 500, "반사 램프 칸이 하이라이트 색과 띠를 바꿈");
	check(&mut check_count, specular_cleared_counts.iter().all(|count| *count == 0), "clear_specular_ramp 뒤에는 칸을 주기 전과 같음");
	check(&mut check_count, is_near(specular_stops_center, stop_expected), "가운데 화소는 마지막 칸 색");
	check(&mut check_count, is_near(specular_plain_center, [255.0, 255.0, 255.0]), "칸 없는 가운데 화소는 흰 하이라이트");

	let mask_only_counts = count_differences(&specular_stops, &mask_only);
	let offset_zero_counts = count_differences(&mask_only, &offset_zero);
	let offset_down_visible = count_differences(&mask_only, &offset_down);
	let offset_down_center = read_center(&offset_down);
	let offset_half_center = read_center(&offset_half);
	println!("  좌표 옮김: 마스크만과 칸 견줌 {}, 세기 0 {}, 세기 -0.5 와 다른 화소 {}, 가운데 {} (셈 {}), A 128 가운데 {}", format_counts(mask_only_counts), format_counts(offset_zero_counts), format_counts(offset_down_visible), format_pixel(offset_down_center), format_pixel(middle_expected), format_pixel(offset_half_center));
	check(&mut check_count, mask_only_counts.iter().all(|count| *count == 0), "마스크 R 1 은 하이라이트 그대로");
	check(&mut check_count, offset_zero_counts.iter().all(|count| *count == 0), "세기 0 은 마스크만 준 그리기와 같음");
	check(&mut check_count, offset_down_visible[1] > 500, "세기 -0.5 가 램프 좌표를 옮김");
	check(&mut check_count, is_near(offset_down_center, middle_expected), "A 255 세기 -0.5 의 가운데 화소는 가운데 칸 색");
	check(&mut check_count, is_near(offset_half_center, stop_expected), "A 128 은 거의 옮기지 않아 가운데 화소는 마지막 칸 색");

	let specular_rows_first_center = read_center(&specular_rows_first);
	let specular_rows_second_center = read_center(&specular_rows_second);
	let specular_rows_no_stops_counts = count_differences(&specular_rows_second, &specular_rows_no_stops);
	println!("  램프 텍스처 반사 줄: 줄 0 가운데 {} (셈 (200, 120, 60)), 줄 1 가운데 {} (셈 (60, 160, 230)), 칸을 비운 것과 견줌 {}", format_pixel(specular_rows_first_center), format_pixel(specular_rows_second_center), format_counts(specular_rows_no_stops_counts));
	check(&mut check_count, is_near(specular_rows_first_center, [200.0, 120.0, 60.0]) && is_near(specular_rows_second_center, [60.0, 160.0, 230.0]), "가운데 화소는 고른 줄의 반사 줄 색");
	check(&mut check_count, specular_rows_no_stops_counts.iter().all(|count| *count == 0), "반사 칸이 있어도 램프 텍스처의 반사 줄이 먼저");
	println!("  두 엔진 견줄 화소: 줄 1 {}, 반사 칸 {}, 옮김 {}, 반사 줄 {} {}", format_pixel(row_center), format_pixel(specular_stops_center), format_pixel(offset_down_center), format_pixel(specular_rows_first_center), format_pixel(specular_rows_second_center));
	for mesh in [white_mesh, black_mesh] {
		renderer.delete_mesh(gl, mesh);
	}
	unsafe {
		let mut texture_list = vec![rows_texture, specular_rows_texture, mask_full, mask_half];
		texture_list.extend(single_row_texture_list.iter().copied());
		texture_list.extend(control_texture_list.iter().copied());
		for texture in texture_list {
			gl.delete_texture(texture);
		}
		gl.bind_framebuffer(glow::FRAMEBUFFER, None);
		gl.delete_framebuffer(framebuffer);
		gl.delete_renderbuffer(depth_renderbuffer);
		gl.delete_texture(color_texture);
	}
	println!("툰 여러 줄 램프와 반사 램프 찍기 시험 통과 ({} 검사)", check_count);
}
