//==============================================================================
//! 툰 림 그늘, 역광, 매트캡 꼴의 찍기 시험. (원본 tests/graphics3d/toonedgematcapchrome.test.mjs 와 같은 장면, 같은 검사)
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 480 x 200 프레임버퍼(RGBA8, 깊이 24, MSAA 없음)에 구를 화면 세 칸에 하나씩 그리고 가운데 칸을 본다.
//!   바탕빛(하늘, 땅)과 채움 빛, 하이라이트는 0 이다.
//! - 끈 값은 화소가 그대로다: 세기 0 의 림 그늘, 색 0 의 역광, 기본값만 준 매트캡 꼴, 매트캡 텍스처 없이 준 매트캡 전용 노멀 맵은 주지 않은 그리기와 같다.
//! - 림 그늘: 앞 해의 흰 구에서 가장자리만 어두워진다. (가운데 반지름 25 화소 안은 그대로, 밝아진 화소 없음)
//!   범위를 -1 로 내리면 온 면이 그늘이라 가운데 화소는 끈 화소 x mix(1, 색, 세기)^(1 / 2.2) 다.
//! - 역광: 검은 구에 해가 앞이면(지향성 1) 화소가 그대로고, 해가 뒤면 가장자리가 켜진다. 시선 영향도 0 이면 가운데 화소가 역광 색 c 의 255 x c^(1 / 2.2) 다.
//!   지향성 0 이면 해가 앞이어도 켜진다. 안쪽이 보이는 반구(면 가리기를 끈 그리기)의 뒷면은 is_backface_disabled 가 true 면 그대로, false 면 역광 색이다.
//! - 매트캡 꼴: 5 x 5 띠 매트캡(텍셀 (u 띠, v 띠) 의 색이 (u 띠 x 60, v 띠 x 60, 128))을 더하기로 검은 구에 얹어 가운데와 오른쪽(x 276) 탐침의 띠를 본다.
//!   UV 배 2 와 돌림 π 는 오른쪽 탐침의 띠를 바꾸고 가운데는 그대로, 흐림 3 은 8 x 8 바둑판의 마지막 밉(평균 150)을 읽는다.
//!   카메라를 90 도 기울이면 기울임 고정이 매트캡을 월드에 붙여 오른쪽 탐침이 v 쪽 띠가 된다. (기울이지 않은 카메라에서는 그대로)
//!   마스크 반전은 마스크가 없으면 매트캡을 없애고, 마스크 B 0 이면 마스크 없는 매트캡과 같다.
//!   매트캡 전용 노멀 맵은 같은 텍스처를 표면 노멀 맵으로 준 그리기와 같은 매트캡이고(검은 구라 매트캡만 보인다), 배 0 은 노멀 맵 없음, UV 옮김은 읽는 텍셀을 바꾼다.
//! - GL 오류가 없다. 탐침 화소는 원본 판과 같은 값이다.
//! - GL 컨텍스트를 짓지 못하면 실패한다. (말없이 건너뛰지 않는다)
//! - 실행: cargo test --test toonedgematcap
//==============================================================================
use vanilla::core::graphic::{GlFramebuffer, GlTexture};
use vanilla::{create_sphere_geometry, Engine, EngineConfiguration, GlContext, Matrix4, MeshBuilder, ShaderProgram, ToonBacklight, ToonDrawOptions, ToonMatcapBlend, ToonMesh, ToonPartOptions, ToonProgramKind, ToonRenderer, ToonTextureOptions, Vector3};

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

/// 가운데 칸의 다른 화소를 반지름 25 화소 안과 밖으로 나눈 수와 밝아진 화소 수.
struct RingCounts {
	inner: u32,
	outer: u32,
	brighter: u32,
}

//==============================================================================
/// 가운데 칸의 다른 화소를 (240, 100) 에서 반지름 25 화소 안과 밖으로 나눠 센다. 밝아진 화소(RGB 합이 큰 것)도 센다. (원본 countRing 과 같다)
//==============================================================================
fn count_ring(first: &[u8], second: &[u8]) -> RingCounts {
	let mut counts = RingCounts { inner: 0, outer: 0, brighter: 0 };
	for pixel_y in 0..HEIGHT {
		for pixel_x in 180..300 {
			let index = (pixel_y * WIDTH + pixel_x) * 4;
			let first_sum = first[index] as u32 + first[index + 1] as u32 + first[index + 2] as u32;
			let second_sum = second[index] as u32 + second[index + 1] as u32 + second[index + 2] as u32;
			if first[index] != second[index] || first[index + 1] != second[index + 1] || first[index + 2] != second[index + 2] {
				let distance = (pixel_x as f64 + 0.5 - 240.0).hypot(pixel_y as f64 + 0.5 - 100.0);
				if distance < 25.0 {
					counts.inner += 1;
				}
				else {
					counts.outer += 1;
				}
				if second_sum > first_sum {
					counts.brighter += 1;
				}
			}
		}
	}
	counts
}

//==============================================================================
/// 화소의 RGB. (읽은 프레임버퍼의 줄 차례, 원본 readPixel 과 같다)
//==============================================================================
fn read_pixel(pixels: &[u8], pixel_x: usize, pixel_y: usize) -> [f64; 3] {
	let index = (pixel_y * WIDTH + pixel_x) * 4;
	[pixels[index] as f64, pixels[index + 1] as f64, pixels[index + 2] as f64]
}

//==============================================================================
/// 가운데 탐침 (240, 100).
//==============================================================================
fn read_center(pixels: &[u8]) -> [f64; 3] {
	read_pixel(pixels, 240, 100)
}

//==============================================================================
/// 오른쪽 탐침 (276, 100).
//==============================================================================
fn read_right(pixels: &[u8]) -> [f64; 3] {
	read_pixel(pixels, 276, 100)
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
/// 안과 밖, 밝아진 화소 수를 글로. (원본 formatRing 과 같다)
//==============================================================================
fn format_ring(counts: &RingCounts) -> String {
	format!("안 {}, 밖 {}, 밝아짐 {}", counts.inner, counts.outer, counts.brighter)
}

//==============================================================================
/// 선형 색 c 의 감마 화소. (255 x c^(1 / 2.2))
//==============================================================================
fn read_gamma_pixel(color: [f64; 3]) -> [f64; 3] {
	color.map(|value| 255.0 * value.powf(1.0 / 2.2))
}

//==============================================================================
/// 띠 매트캡 텍셀 (u 띠, v 띠) 의 화소.
//==============================================================================
fn read_band_pixel(u_band: u32, v_band: u32) -> [f64; 3] {
	[u_band as f64 * 60.0, v_band as f64 * 60.0, 128.0]
}

//==============================================================================
/// 세 칸에 같은 꼴. (원본 readSame 의 꼴 목록)
//==============================================================================
fn same(options: ToonDrawOptions) -> [ToonDrawOptions; 3] {
	[options, options, options]
}

/// 프레임 하나를 찍는 데 쓰는 것. (GL, 프레임버퍼, 투영)
struct FrameTarget<'a> {
	gl: &'a GlContext,
	framebuffer: GlFramebuffer,
	projection_matrix: Matrix4,
}

//==============================================================================
/// 한 프레임을 찍는다. (같은 모형을 칸마다 꼴 하나씩)
//==============================================================================
fn read_frame(target: &FrameTarget, renderer: &mut ToonRenderer, mesh: &ToonMesh, options_list: [ToonDrawOptions; 3], view_matrix: &Matrix4) -> Vec<u8> {
	let gl = target.gl;
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target.framebuffer));
		gl.viewport(0, 0, WIDTH as i32, HEIGHT as i32);
		gl.clear_color(0.2, 0.25, 0.3, 1.0);
		gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
	}
	renderer.begin_frame_with_matrices(gl, view_matrix, &target.projection_matrix);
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
/// 텍스처 짓기. (텍셀 줄, 원본 createTexture 와 같다)
//==============================================================================
fn create_texture(renderer: &ToonRenderer, gl: &GlContext, texture_width: u32, row_list: &[Vec<[u8; 4]>], options: ToonTextureOptions) -> GlTexture {
	let data: Vec<u8> = row_list.iter().flat_map(|row| row.iter().flat_map(|texel| texel.iter().copied())).collect();
	renderer.create_texture(gl, texture_width, row_list.len() as u32, &data, options).expect("텍스처")
}

//==============================================================================
/// 모형 짓기. (반지름 0.62, 가로 48 조각의 구나 그 윗부분 한 조각, 바깥선 없음, sphere_shape 는 (세로 조각 수, 위에서 잰 각 길이))
//==============================================================================
fn create_mesh(renderer: &mut ToonRenderer, gl: &GlContext, sphere_shape: (u32, f64), color: &str, transform: &Matrix4) -> ToonMesh {
	let (height_segments, theta_length) = sphere_shape;
	let mut builder = MeshBuilder::new();
	builder.add_part(&create_sphere_geometry(0.62, 48, height_segments, theta_length), transform, color, ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
	renderer.create_mesh(gl, &builder.read_arrays()).expect("모형")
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
	let full_sphere = (24, std::f64::consts::PI);
	let white_mesh = create_mesh(&mut renderer, gl, full_sphere, "#ffffff", &Matrix4::create_identity());
	let black_mesh = create_mesh(&mut renderer, gl, full_sphere, "#000000", &Matrix4::create_identity());
	// 위쪽 반구를 X 축으로 -π/2 돌려 열린 쪽이 카메라(+Z)를 본다. (가운데 화소는 안쪽 뒷면)
	let bowl_mesh = create_mesh(&mut renderer, gl, (12, std::f64::consts::FRAC_PI_2), "#000000", &Matrix4::create_rotation_x(-std::f64::consts::FRAC_PI_2));
	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 0.0, 4.4), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	// 90 도 기울인 카메라. (화면 위가 월드 +X, 화면 오른쪽이 월드 -Y)
	let rolled_view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 0.0, 4.4), Vector3::create(0.0, 0.0, 0.0), Vector3::create(1.0, 0.0, 0.0));
	let target = FrameTarget { gl, framebuffer, projection_matrix: Matrix4::create_perspective(0.6, WIDTH as f64 / HEIGHT as f64, 0.1, 50.0) };
	// 텍스처 짓기.
	let nearest_color = ToonTextureOptions { is_mipmapped: false, is_repeated: false, is_filtered: false, is_color_data: true, ..ToonTextureOptions::default() };
	let nearest_data = ToonTextureOptions { is_mipmapped: false, is_repeated: true, is_filtered: false, is_color_data: false, ..ToonTextureOptions::default() };
	let band_rows: Vec<Vec<[u8; 4]>> = (0..5u8).map(|v_band| (0..5u8).map(|u_band| [u_band * 60, v_band * 60, 128, 255]).collect()).collect();
	let band_texture = create_texture(&renderer, gl, 5, &band_rows, nearest_color);
	let checker_rows: Vec<Vec<[u8; 4]>> = (0..8u32).map(|row| (0..8u32).map(|column| if (row + column) % 2 == 0 { [240, 240, 240, 255] } else { [60, 60, 60, 255] }).collect()).collect();
	let checker_texture = create_texture(&renderer, gl, 8, &checker_rows, ToonTextureOptions { is_mipmapped: true, is_repeated: true, is_filtered: true, is_color_data: true, ..ToonTextureOptions::default() });
	let mask_texture = create_texture(&renderer, gl, 1, &[vec![[255, 255, 0, 255]]], nearest_data);
	// 접선 공간 노멀 (0.4, 0, 0.917) 과 (-0.4, 0, 0.917). (가운데 화소의 u 는 0 근처라 넷 가운데 첫 텍셀을 읽는다)
	let tilt_positive = [179u8, 128, 244, 255];
	let tilt_negative = [77u8, 128, 244, 255];
	let tilt_texture = create_texture(&renderer, gl, 1, &[vec![tilt_positive]], nearest_data);
	let strip_texture = create_texture(&renderer, gl, 4, &[vec![tilt_positive, tilt_negative, tilt_positive, tilt_positive]], nearest_data);
	let base = ToonDrawOptions { rim_scale: 0.0, has_outline: false, ..ToonDrawOptions::default() };
	renderer.set_specular(0.0, 16.0, 0.0, [1.0, 1.0, 1.0]);
	renderer.set_rim_light([0.0, 0.0, 0.0], 0.0, 1.0, 0.0);
	// 림 그늘. (앞 해, 흰 구, 림 마스크를 쓰니 rim_scale 1)
	renderer.set_light([0.0, 0.0, -1.0], [1.0, 1.0, 1.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]);
	let rim_options = ToonDrawOptions { rim_scale: 1.0, ..base };
	let rim_plain = read_frame(&target, &mut renderer, &white_mesh, same(rim_options), &view_matrix);
	renderer.set_rim_shade([0.3, 0.5, 0.8], 0.0, 0.5, 0.1, 1.0, 1.0);
	let rim_shade_zero = read_frame(&target, &mut renderer, &white_mesh, same(rim_options), &view_matrix);
	renderer.set_rim_shade([0.3, 0.5, 0.8], 1.0, 0.5, 0.1, 1.0, 1.0);
	let rim_shade_edge = read_frame(&target, &mut renderer, &white_mesh, same(rim_options), &view_matrix);
	renderer.set_rim_shade([0.3, 0.5, 0.8], 0.5, -1.0, 0.1, 1.0, 1.0);
	let rim_shade_all = read_frame(&target, &mut renderer, &white_mesh, same(rim_options), &view_matrix);
	renderer.set_rim_shade([0.5, 0.5, 0.5], 0.0, 0.5, 0.1, 1.0, 1.0);
	// 역광. (검은 구, 역광은 림에 더하니 rim_scale 1)
	let backlight_color = [0.9, 0.6, 0.3];
	let back_plain = read_frame(&target, &mut renderer, &black_mesh, same(rim_options), &view_matrix);
	renderer.set_backlight(ToonBacklight { color: [0.0, 0.0, 0.0], ..ToonBacklight::default() });
	let back_zero = read_frame(&target, &mut renderer, &black_mesh, same(rim_options), &view_matrix);
	renderer.set_backlight(ToonBacklight { color: backlight_color, ..ToonBacklight::default() });
	let back_front = read_frame(&target, &mut renderer, &black_mesh, same(rim_options), &view_matrix);
	renderer.set_backlight(ToonBacklight { color: backlight_color, directivity: 0.0, ..ToonBacklight::default() });
	let back_front_undirected = read_frame(&target, &mut renderer, &black_mesh, same(rim_options), &view_matrix);
	renderer.set_light([0.0, 0.0, 1.0], [1.0, 1.0, 1.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]);
	renderer.set_backlight(ToonBacklight::default());
	let back_behind_plain = read_frame(&target, &mut renderer, &black_mesh, same(rim_options), &view_matrix);
	renderer.set_backlight(ToonBacklight { color: backlight_color, ..ToonBacklight::default() });
	let back_behind = read_frame(&target, &mut renderer, &black_mesh, same(rim_options), &view_matrix);
	renderer.set_backlight(ToonBacklight { color: backlight_color, view_influence: 0.0, ..ToonBacklight::default() });
	let back_behind_flat = read_frame(&target, &mut renderer, &black_mesh, same(rim_options), &view_matrix);
	// 안쪽 뒷면. (면 가리기를 끈 그리기, 범위 -1 은 모든 자리가 범위 안)
	let disable_cull_face = |_program: &ShaderProgram, gl: &GlContext, _kind: ToonProgramKind| {
		unsafe {
			gl.disable(glow::CULL_FACE);
		}
	};
	let bowl_options = ToonDrawOptions { on_before_draw: Some(&disable_cull_face), ..rim_options };
	renderer.set_backlight(ToonBacklight::default());
	let bowl_plain = read_frame(&target, &mut renderer, &bowl_mesh, same(bowl_options), &view_matrix);
	renderer.set_backlight(ToonBacklight { color: backlight_color, border: -1.0, ..ToonBacklight::default() });
	let bowl_disabled = read_frame(&target, &mut renderer, &bowl_mesh, same(bowl_options), &view_matrix);
	renderer.set_backlight(ToonBacklight { color: backlight_color, border: -1.0, is_backface_disabled: false, ..ToonBacklight::default() });
	let bowl_enabled = read_frame(&target, &mut renderer, &bowl_mesh, same(bowl_options), &view_matrix);
	renderer.set_backlight(ToonBacklight::default());
	// 매트캡 꼴. (앞 해, 검은 구에 더하기)
	renderer.set_light([0.0, 0.0, -1.0], [1.0, 1.0, 1.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]);
	let matcap_options = ToonDrawOptions { matcap_texture: Some(band_texture), matcap_blend: ToonMatcapBlend::Add, ..base };
	let checker_options = ToonDrawOptions { matcap_texture: Some(checker_texture), matcap_blend: ToonMatcapBlend::Add, ..base };
	let matcap_none = read_frame(&target, &mut renderer, &black_mesh, same(base), &view_matrix);
	let matcap_normal_only = read_frame(&target, &mut renderer, &black_mesh, same(ToonDrawOptions { matcap_normal_texture: Some(tilt_texture), ..base }), &view_matrix);
	let matcap_plain = read_frame(&target, &mut renderer, &black_mesh, same(matcap_options), &view_matrix);
	let matcap_defaults = read_frame(&target, &mut renderer, &black_mesh, same(ToonDrawOptions { matcap_blur: 0.0, matcap_uv_scale: 1.0, matcap_uv_rotation: 0.0, is_matcap_roll_stabilized: false, is_matcap_mask_inverted: false, matcap_normal_scale: 1.0, matcap_normal_uv_transform: [0.0, 0.0, 1.0, 1.0], ..matcap_options }), &view_matrix);
	let matcap_scale = read_frame(&target, &mut renderer, &black_mesh, same(ToonDrawOptions { matcap_uv_scale: 2.0, ..matcap_options }), &view_matrix);
	let matcap_rotation = read_frame(&target, &mut renderer, &black_mesh, same(ToonDrawOptions { matcap_uv_rotation: std::f64::consts::PI, ..matcap_options }), &view_matrix);
	let matcap_blur_zero = read_frame(&target, &mut renderer, &black_mesh, same(checker_options), &view_matrix);
	let matcap_blur = read_frame(&target, &mut renderer, &black_mesh, same(ToonDrawOptions { matcap_blur: 3.0, ..checker_options }), &view_matrix);
	let matcap_stable_unrolled = read_frame(&target, &mut renderer, &black_mesh, same(ToonDrawOptions { is_matcap_roll_stabilized: true, ..matcap_options }), &view_matrix);
	let matcap_rolled = read_frame(&target, &mut renderer, &black_mesh, same(matcap_options), &rolled_view_matrix);
	let matcap_rolled_stable = read_frame(&target, &mut renderer, &black_mesh, same(ToonDrawOptions { is_matcap_roll_stabilized: true, ..matcap_options }), &rolled_view_matrix);
	let matcap_invert_no_mask = read_frame(&target, &mut renderer, &black_mesh, same(ToonDrawOptions { is_matcap_mask_inverted: true, ..matcap_options }), &view_matrix);
	let matcap_invert_mask_zero = read_frame(&target, &mut renderer, &black_mesh, same(ToonDrawOptions { is_matcap_mask_inverted: true, mask_texture: Some(mask_texture), ..matcap_options }), &view_matrix);
	let matcap_normal = read_frame(&target, &mut renderer, &black_mesh, same(ToonDrawOptions { matcap_normal_texture: Some(tilt_texture), ..matcap_options }), &view_matrix);
	let matcap_surface_normal = read_frame(&target, &mut renderer, &black_mesh, same(ToonDrawOptions { normal_texture: Some(tilt_texture), ..matcap_options }), &view_matrix);
	let matcap_normal_scale_zero = read_frame(&target, &mut renderer, &black_mesh, same(ToonDrawOptions { matcap_normal_texture: Some(tilt_texture), matcap_normal_scale: 0.0, ..matcap_options }), &view_matrix);
	let matcap_strip = read_frame(&target, &mut renderer, &black_mesh, same(ToonDrawOptions { matcap_normal_texture: Some(strip_texture), ..matcap_options }), &view_matrix);
	let matcap_strip_shift = read_frame(&target, &mut renderer, &black_mesh, same(ToonDrawOptions { matcap_normal_texture: Some(strip_texture), matcap_normal_uv_transform: [0.375, 0.0, 1.0, 1.0], ..matcap_options }), &view_matrix);
	let error = unsafe { gl.get_error() };
	check(&mut check_count, error == 0, &format!("GL 오류 없음 ({})", error));

	let rim_shade_zero_counts = count_differences(&rim_plain, &rim_shade_zero);
	let rim_shade_edge_counts = count_ring(&rim_plain, &rim_shade_edge);
	println!("  림 그늘: 세기 0 과 끔 {}, 가장자리 {}", format_counts(rim_shade_zero_counts), format_ring(&rim_shade_edge_counts));
	check(&mut check_count, rim_shade_zero_counts.iter().all(|count| *count == 0), "세기 0 의 림 그늘은 화소가 그대로");
	check(&mut check_count, rim_shade_edge_counts.inner == 0 && rim_shade_edge_counts.outer > 500 && rim_shade_edge_counts.brighter == 0, "림 그늘은 가장자리만 어둡게 함");
	let rim_plain_center = read_center(&rim_plain);
	let rim_shade_all_center = read_center(&rim_shade_all);
	let rim_shade_color: [f64; 3] = [0.3, 0.5, 0.8];
	let rim_shade_expected: [f64; 3] = std::array::from_fn(|channel| rim_plain_center[channel] * (1.0 + (rim_shade_color[channel] - 1.0) * 0.5).powf(1.0 / 2.2));
	println!("  림 그늘 범위 -1 세기 0.5 가운데 {} (셈 {}, 끈 가운데 {})", format_pixel(rim_shade_all_center), format_pixel(rim_shade_expected), format_pixel(rim_plain_center));
	check(&mut check_count, is_near(rim_plain_center, [255.0, 255.0, 255.0]), "끈 흰 구 가운데는 흰색");
	check(&mut check_count, is_near(rim_shade_all_center, rim_shade_expected), "온 면 림 그늘의 가운데 화소는 끈 화소 x mix(1, 색, 세기)^(1 / 2.2)");

	let backlight_expected = read_gamma_pixel(backlight_color);
	let back_zero_counts = count_differences(&back_plain, &back_zero);
	let back_front_counts = count_differences(&back_plain, &back_front);
	let back_front_undirected_counts = count_ring(&back_plain, &back_front_undirected);
	let back_behind_counts = count_ring(&back_behind_plain, &back_behind);
	let back_behind_flat_center = read_center(&back_behind_flat);
	println!("  역광: 색 0 과 끔 {}, 해 앞 {}, 해 앞 지향성 0 {}, 해 뒤 {}, 시선 영향도 0 가운데 {} (셈 {})", format_counts(back_zero_counts), format_counts(back_front_counts), format_ring(&back_front_undirected_counts), format_ring(&back_behind_counts), format_pixel(back_behind_flat_center), format_pixel(backlight_expected));
	check(&mut check_count, back_zero_counts.iter().all(|count| *count == 0), "색 0 의 역광은 화소가 그대로");
	check(&mut check_count, back_front_counts.iter().all(|count| *count == 0), "지향성 1 이면 해가 앞일 때 역광이 없음");
	check(&mut check_count, back_front_undirected_counts.inner == 0 && back_front_undirected_counts.outer > 500 && back_front_undirected_counts.brighter > 500, "지향성 0 이면 해가 앞이어도 가장자리에 역광");
	check(&mut check_count, back_behind_counts.inner == 0 && back_behind_counts.outer > 500 && back_behind_counts.brighter > 500, "해가 뒤면 가장자리에 역광");
	check(&mut check_count, is_near(back_behind_flat_center, backlight_expected), "시선 영향도 0 의 가운데 화소는 역광 색");
	let bowl_disabled_counts = count_differences(&bowl_plain, &bowl_disabled);
	let bowl_enabled_counts = count_differences(&bowl_plain, &bowl_enabled);
	let bowl_plain_center = read_center(&bowl_plain);
	let bowl_disabled_center = read_center(&bowl_disabled);
	let bowl_enabled_center = read_center(&bowl_enabled);
	println!("  뒷면: 끔과 견줌 is_backface_disabled true {}, false {}, 가운데 {} {} {}", format_counts(bowl_disabled_counts), format_counts(bowl_enabled_counts), format_pixel(bowl_plain_center), format_pixel(bowl_disabled_center), format_pixel(bowl_enabled_center));
	check(&mut check_count, is_near(bowl_plain_center, [0.0, 0.0, 0.0]) && is_near(bowl_disabled_center, [0.0, 0.0, 0.0]), "뒷면을 끄면 안쪽 가운데는 그대로 검정");
	check(&mut check_count, is_near(bowl_enabled_center, backlight_expected), "뒷면을 켜면 안쪽 가운데는 역광 색");
	check(&mut check_count, bowl_enabled_counts[1] > bowl_disabled_counts[1] + 1000, "뒷면을 켜면 안쪽이 바뀜");

	let matcap_defaults_counts = count_differences(&matcap_plain, &matcap_defaults);
	let matcap_normal_only_counts = count_differences(&matcap_none, &matcap_normal_only);
	println!("  매트캡 끔: 기본값만 준 꼴 {}, 매트캡 없는 전용 노멀 맵 {}", format_counts(matcap_defaults_counts), format_counts(matcap_normal_only_counts));
	check(&mut check_count, matcap_defaults_counts.iter().all(|count| *count == 0), "기본값만 준 매트캡 꼴은 화소가 그대로");
	check(&mut check_count, matcap_normal_only_counts.iter().all(|count| *count == 0), "매트캡 텍스처 없는 전용 노멀 맵은 화소가 그대로");
	let plain_center = read_center(&matcap_plain);
	let plain_right = read_right(&matcap_plain);
	let scale_center = read_center(&matcap_scale);
	let scale_right = read_right(&matcap_scale);
	let rotation_center = read_center(&matcap_rotation);
	let rotation_right = read_right(&matcap_rotation);
	let matcap_scale_counts = count_differences(&matcap_plain, &matcap_scale);
	let matcap_rotation_counts = count_differences(&matcap_plain, &matcap_rotation);
	println!("  매트캡 가운데, 오른쪽: 그대로 {} {}, UV 배 2 {} {} (다른 화소 {}), 돌림 π {} {} (다른 화소 {})", format_pixel(plain_center), format_pixel(plain_right), format_pixel(scale_center), format_pixel(scale_right), format_counts(matcap_scale_counts), format_pixel(rotation_center), format_pixel(rotation_right), format_counts(matcap_rotation_counts));
	check(&mut check_count, is_near(plain_center, read_band_pixel(2, 2)) && is_near(plain_right, read_band_pixel(4, 2)), "매트캡 띠: 가운데 (2, 2), 오른쪽 (4, 2)");
	check(&mut check_count, is_near(scale_center, read_band_pixel(2, 2)) && is_near(scale_right, read_band_pixel(3, 2)) && matcap_scale_counts[1] > 500, "UV 배 2: 가운데 그대로, 오른쪽 (3, 2)");
	check(&mut check_count, is_near(rotation_center, read_band_pixel(2, 2)) && is_near(rotation_right, read_band_pixel(0, 2)) && matcap_rotation_counts[1] > 500, "돌림 π: 가운데 그대로, 오른쪽 (0, 2)");
	let blur_center = read_center(&matcap_blur);
	let matcap_blur_counts = count_differences(&matcap_blur_zero, &matcap_blur);
	println!("  흐림 3: 가운데 {} (셈 (150, 150, 150)), 흐림 0 과 다른 화소 {}", format_pixel(blur_center), format_counts(matcap_blur_counts));
	check(&mut check_count, is_near(blur_center, [150.0, 150.0, 150.0]) && matcap_blur_counts[1] > 500, "흐림 3 은 바둑판의 마지막 밉(평균)");
	let matcap_stable_unrolled_counts = count_differences(&matcap_plain, &matcap_stable_unrolled);
	let rolled_right = read_right(&matcap_rolled);
	let rolled_stable_right = read_right(&matcap_rolled_stable);
	let matcap_rolled_stable_counts = count_differences(&matcap_rolled, &matcap_rolled_stable);
	println!("  기울임 고정: 기울이지 않은 카메라 {}, 90 도 기울인 오른쪽 {} 고정 {} (다른 화소 {})", format_counts(matcap_stable_unrolled_counts), format_pixel(rolled_right), format_pixel(rolled_stable_right), format_counts(matcap_rolled_stable_counts));
	check(&mut check_count, matcap_stable_unrolled_counts.iter().all(|count| *count == 0), "기울이지 않은 카메라에서 기울임 고정은 화소가 그대로");
	check(&mut check_count, is_near(rolled_right, read_band_pixel(4, 2)) && is_near(rolled_stable_right, read_band_pixel(2, 4)) && matcap_rolled_stable_counts[1] > 500, "기울임 고정은 매트캡을 월드에 붙임: 오른쪽 (4, 2) 가 (2, 4)");
	let matcap_invert_no_mask_counts = count_differences(&matcap_none, &matcap_invert_no_mask);
	let matcap_invert_mask_zero_counts = count_differences(&matcap_plain, &matcap_invert_mask_zero);
	println!("  마스크 반전: 마스크 없음과 매트캡 없음 {}, 마스크 B 0 과 마스크 없는 매트캡 {}", format_counts(matcap_invert_no_mask_counts), format_counts(matcap_invert_mask_zero_counts));
	check(&mut check_count, matcap_invert_no_mask_counts.iter().all(|count| *count == 0), "마스크 없이 반전하면 매트캡이 없음");
	check(&mut check_count, matcap_invert_mask_zero_counts.iter().all(|count| *count == 0), "마스크 B 0 을 반전하면 마스크 없는 매트캡");
	let normal_center = read_center(&matcap_normal);
	let normal_scale_zero_center = read_center(&matcap_normal_scale_zero);
	let strip_center = read_center(&matcap_strip);
	let strip_shift_center = read_center(&matcap_strip_shift);
	let matcap_surface_normal_counts = count_differences(&matcap_normal, &matcap_surface_normal);
	println!("  전용 노멀 맵: 가운데 {}, 표면 노멀 맵과 다른 화소 {}, 배 0 {}, 띠 텍스처 {} UV 옮김 {}", format_pixel(normal_center), format_counts(matcap_surface_normal_counts), format_pixel(normal_scale_zero_center), format_pixel(strip_center), format_pixel(strip_shift_center));
	check(&mut check_count, is_near(normal_center, read_band_pixel(3, 2)), "전용 노멀 맵 (0.4, 0, 0.917) 은 가운데를 (3, 2) 로");
	check(&mut check_count, matcap_surface_normal_counts.iter().all(|count| *count == 0), "전용 노멀 맵의 매트캡은 같은 텍스처를 표면 노멀 맵으로 준 것과 같음");
	check(&mut check_count, is_near(normal_scale_zero_center, read_band_pixel(2, 2)), "배 0 은 노멀 맵 없음");
	check(&mut check_count, is_near(strip_center, read_band_pixel(3, 2)) && is_near(strip_shift_center, read_band_pixel(1, 2)), "UV 옮김 0.375 는 둘째 텍셀 (-0.4, 0, 0.917) 을 읽음");
	let matcap_probe_list = [plain_right, scale_right, rotation_right, blur_center, rolled_stable_right, normal_center, strip_shift_center];
	println!("  두 엔진 견줄 화소: 림 그늘 {}, 역광 {} {}, 매트캡 {}", format_pixel(rim_shade_all_center), format_pixel(back_behind_flat_center), format_pixel(bowl_enabled_center), matcap_probe_list.iter().map(|pixel| format_pixel(*pixel)).collect::<Vec<String>>().join(" "));
	for mesh in [white_mesh, black_mesh, bowl_mesh] {
		renderer.delete_mesh(gl, mesh);
	}
	unsafe {
		for texture in [band_texture, checker_texture, mask_texture, tilt_texture, strip_texture] {
			gl.delete_texture(texture);
		}
		gl.bind_framebuffer(glow::FRAMEBUFFER, None);
		gl.delete_framebuffer(framebuffer);
		gl.delete_renderbuffer(depth_renderbuffer);
		gl.delete_texture(color_texture);
	}
	println!("툰 림 그늘, 역광, 매트캡 꼴 찍기 시험 통과 ({} 검사)", check_count);
}
