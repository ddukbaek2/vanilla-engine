//==============================================================================
//! 툰 그늘 경계 옮김 텍스처, 밝기 천장, 빛 색 쓰기 몫의 찍기 시험. (원본 tests/graphics3d/toonlightadjustchrome.test.mjs 와 같은 장면, 같은 검사)
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 480 x 200 프레임버퍼(RGBA8, 깊이 24, MSAA 없음)에 UV 가 있는 구를 화면 세 칸에 하나씩 그린다.
//!   바탕빛(하늘, 땅)은 0 이라 몸 색은 해가 주는 확산 몫뿐이다.
//! - 끈 값은 화소가 그대로다: shade_grade_strength 0, 마스크 없는 shade_grade_strength, maximum_brightness 0 은 주지 않은 그리기와 같다.
//! - 그늘 경계 옮김: 마스크 A = 255 와 shade_grade_strength s 는 shade_offset s 와, A = 0 은 shade_offset -s 와 화소가 같다. ((A x 2 - 1) x s)
//! - 밝기 천장: 감마 색 공간에서 확산 몫이 바탕색 c 의 선형 값 x 천장 m 이면 화소는 c x m^(1 / 2.2) 다. 해를 다 받는 가운데 화소를 손으로 셈한 값과 견주고,
//!   minimum_brightness 와 함께 주면 가장 어두운 구 화소가 c x 바닥^(1 / 2.2), 가장 밝은 것이 c x 천장^(1 / 2.2) 이다. 천장은 어떤 화소도 밝게 하지 않는다.
//! - 빛 색 쓰기 몫: 1 은 true, 0 은 false 와 화소가 같다. 바탕 0.5 는 가운데 화소가 c x mix(세기, 해 색, 0.5)^(1 / 2.2), 바깥선 0.5 는 흰 선이 mix(1, 해 색, 0.5) 다.
//!   (세기 = 0.299 R + 0.587 G + 0.114 B)
//! - GL 오류가 없다.
//! - GL 컨텍스트를 짓지 못하면 실패한다. (말없이 건너뛰지 않는다)
//! - 실행: cargo test --test toonlightadjust
//==============================================================================
use vanilla::core::graphic::{GlFramebuffer, GlTexture};
use vanilla::{create_sphere_geometry, Engine, EngineConfiguration, GlContext, Matrix4, MeshBuilder, ToonDrawOptions, ToonLightColorUsage, ToonLightColorUsageAmount, ToonMesh, ToonPartOptions, ToonRenderer, ToonTextureOptions, Vector3};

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
/// 한 화소의 RGB.
//==============================================================================
fn read_pixel(pixels: &[u8], pixel_x: usize, pixel_y: usize) -> [f64; 3] {
	let index = (pixel_y * WIDTH + pixel_x) * 4;
	[pixels[index] as f64, pixels[index + 1] as f64, pixels[index + 2] as f64]
}

/// 가운데 칸 구 화소의 범위. (구 화소 수, 채널마다 가장 작은 값과 큰 값, 밝아진 화소 수)
struct SphereRange {
	sphere_count: usize,
	minimum: [f64; 3],
	maximum: [f64; 3],
	brightened_count: usize,
}

//==============================================================================
/// 가운데 칸 구 화소의 범위와 밝아진 화소 수. (바탕과 같은 화소는 뺀다)
//==============================================================================
fn read_sphere_range(plain: &[u8], adjusted: &[u8]) -> SphereRange {
	let background = [plain[0], plain[1], plain[2]];
	let mut range = SphereRange { sphere_count: 0, minimum: [255.0; 3], maximum: [0.0; 3], brightened_count: 0 };
	for pixel_y in 0..HEIGHT {
		for pixel_x in 180..300 {
			let index = (pixel_y * WIDTH + pixel_x) * 4;
			if plain[index] == background[0] && plain[index + 1] == background[1] && plain[index + 2] == background[2] {
				continue;
			}
			range.sphere_count += 1;
			for channel in 0..3 {
				range.minimum[channel] = range.minimum[channel].min(adjusted[index + channel] as f64);
				range.maximum[channel] = range.maximum[channel].max(adjusted[index + channel] as f64);
			}
			if adjusted[index] > plain[index] || adjusted[index + 1] > plain[index + 1] || adjusted[index + 2] > plain[index + 2] {
				range.brightened_count += 1;
			}
		}
	}
	range
}

//==============================================================================
/// 가운데 줄에서 가운데 칸 구의 오른쪽 바깥선 화소. (오른쪽 끝에서 들어오며 바탕과 다른 첫 화소)
//==============================================================================
fn read_outline_pixel(pixels: &[u8]) -> [f64; 3] {
	let background = read_pixel(pixels, 299, 100);
	for pixel_x in (241..=299).rev() {
		let pixel = read_pixel(pixels, pixel_x, 100);
		if pixel != background {
			return pixel;
		}
	}
	background
}

//==============================================================================
/// 감마 색 공간에서 손으로 셈한 화소. (바탕색 c 를 c^2.2 로 펴서 선형 배를 곱하고 화면에는 ^(1 / 2.2) 로 접는다)
//==============================================================================
fn read_gamma_pixel(linear_scale: [f64; 3]) -> [f64; 3] {
	let base_color = [200.0, 184.0, 160.0];
	[base_color[0] * linear_scale[0].powf(1.0 / 2.2), base_color[1] * linear_scale[1].powf(1.0 / 2.2), base_color[2] * linear_scale[2].powf(1.0 / 2.2)]
}

//==============================================================================
/// 화소가 셈한 값과 채널마다 1 안인지.
//==============================================================================
fn is_near(pixel: [f64; 3], expected: [f64; 3]) -> bool {
	(0..3).all(|channel| (pixel[channel] - expected[channel]).abs() <= 1.0)
}

//==============================================================================
/// 화소를 글로. (소수 한 자리)
//==============================================================================
fn format_pixel(pixel: [f64; 3]) -> String {
	format!("({:.1}, {:.1}, {:.1})", pixel[0], pixel[1], pixel[2])
}

//==============================================================================
/// 한 프레임을 찍는다. (같은 모형을 x -1.6, 0, 1.6 에 꼴마다 하나씩, 칸마다 하이라이트, 림, 바깥선 없이 확산 몫만인 꼴 위에 덮는다)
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
	sphere_builder.add_part(&create_sphere_geometry(0.62, 48, 24, std::f64::consts::PI), &Matrix4::create_identity(), "#c8b8a0", ToonPartOptions { has_outline: true, ..ToonPartOptions::default() });
	let sphere_mesh = renderer.create_mesh(gl, &sphere_builder.read_arrays()).expect("구 모형");
	let mask_options = ToonTextureOptions { is_mipmapped: false, is_color_data: false, ..ToonTextureOptions::default() };
	let create_mask = |renderer: &ToonRenderer, alpha: u8| -> GlTexture {
		renderer.create_texture(gl, 1, 1, &[255, 255, 255, alpha], mask_options).expect("마스크")
	};
	let bright_mask = create_mask(&renderer, 255);
	let dark_mask = create_mask(&renderer, 0);
	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 0.0, 4.4), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	let projection_matrix = Matrix4::create_perspective(0.6, WIDTH as f64 / HEIGHT as f64, 0.1, 50.0);
	// 하이라이트, 림, 바깥선 없이 확산 몫만. (칸마다 꼴을 덮어 준다)
	let plain_options = ToonDrawOptions { specular_scale: 0.0, rim_scale: 0.0, has_outline: false, ..ToonDrawOptions::default() };
	let grade = |mask_texture: GlTexture, shade_grade_strength: f64| ToonDrawOptions { mask_texture: Some(mask_texture), shade_grade_strength, ..plain_options };
	let offset = |mask_texture: GlTexture, shade_offset: f64| ToonDrawOptions { mask_texture: Some(mask_texture), shade_offset, ..plain_options };
	let mask_only = ToonDrawOptions { mask_texture: Some(bright_mask), ..plain_options };
	let clamp = |minimum_brightness: f64, maximum_brightness: f64| ToonDrawOptions { minimum_brightness, maximum_brightness, ..plain_options };
	let outline_options = ToonDrawOptions { has_outline: true, outline_color: Some([1.0, 1.0, 1.0, 1.0]), ..plain_options };
	// 해는 오른쪽 옆에서. (가운데 화소가 그늘 경계, 바탕빛 없음)
	renderer.set_light([-1.0, 0.0, 0.0], [1.0, 1.0, 1.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]);
	let read = |renderer: &mut ToonRenderer, options_list: &[ToonDrawOptions]| read_frame(gl, framebuffer, renderer, &sphere_mesh, &view_matrix, &projection_matrix, options_list);
	let side_plain = read(&mut renderer, &[plain_options, plain_options, plain_options]);
	let grade_off = read(&mut renderer, &[mask_only, grade(bright_mask, 0.0), ToonDrawOptions { shade_grade_strength: 0.3, ..plain_options }]);
	let grade_mask_only = read(&mut renderer, &[mask_only, mask_only, plain_options]);
	let grade_bright = read(&mut renderer, &[grade(bright_mask, 0.3), grade(dark_mask, 0.3), plain_options]);
	let grade_reference = read(&mut renderer, &[offset(bright_mask, 0.3), offset(dark_mask, -0.3), plain_options]);
	let maximum_off = read(&mut renderer, &[plain_options, clamp(0.0, 0.0), plain_options]);
	let maximum_capped = read(&mut renderer, &[plain_options, clamp(0.0, 0.5), plain_options]);
	let clamp_both = read(&mut renderer, &[plain_options, clamp(0.8, 0.9), plain_options]);
	// 해는 카메라 쪽에서. (가운데 화소가 해를 다 받는다)
	renderer.set_light([0.0, 0.0, -1.0], [1.0, 1.0, 1.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]);
	let front_plain = read(&mut renderer, &[plain_options, plain_options, plain_options]);
	let front_capped = read(&mut renderer, &[plain_options, clamp(0.0, 0.5), plain_options]);
	renderer.set_light([0.0, 0.0, -1.0], [1.0, 0.5, 0.25], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]);
	let usage_options = [plain_options, outline_options, plain_options];
	renderer.set_light_color_usage(ToonLightColorUsage::default());
	let usage_true = read(&mut renderer, &usage_options);
	renderer.set_light_color_usage_amount(ToonLightColorUsageAmount { base: 1.0, outline: 1.0, ..ToonLightColorUsageAmount::default() });
	let usage_one = read(&mut renderer, &usage_options);
	renderer.set_light_color_usage(ToonLightColorUsage { base: false, outline: false, ..ToonLightColorUsage::default() });
	let usage_false = read(&mut renderer, &usage_options);
	renderer.set_light_color_usage_amount(ToonLightColorUsageAmount { base: 0.0, outline: 0.0, ..ToonLightColorUsageAmount::default() });
	let usage_zero = read(&mut renderer, &usage_options);
	renderer.set_light_color_usage_amount(ToonLightColorUsageAmount { base: 0.5, outline: 0.5, ..ToonLightColorUsageAmount::default() });
	let usage_half = read(&mut renderer, &usage_options);
	renderer.set_light_color_usage_amount(ToonLightColorUsageAmount { base: 0.25, outline: 0.0, ..ToonLightColorUsageAmount::default() });
	let amount = renderer.get_light_set().get_light_color_usage_amount();
	let usage = renderer.get_light_set().get_light_color_usage();
	let error = unsafe { gl.get_error() };
	check(&mut check_count, error == 0, &format!("GL 오류 없음 ({})", error));

	let grade_off_counts = count_differences(&grade_mask_only, &grade_off);
	let grade_off_plain = count_differences(&side_plain, &grade_off)[2];
	println!("  그늘 경계 옮김 끔 (세기 0, 마스크 없는 세기): 칸마다 다른 화소 {:?}, 마스크 없는 칸 대 꼴 없음 {}", grade_off_counts, grade_off_plain);
	check(&mut check_count, grade_off_counts[0] == 0 && grade_off_counts[1] == 0, "shade_grade_strength 0 은 마스크만 준 그리기와 화소가 같음");
	check(&mut check_count, grade_off_plain == 0, "마스크 없는 shade_grade_strength 는 꼴 없는 그리기와 화소가 같음");
	let grade_visible = count_differences(&grade_mask_only, &grade_bright);
	let grade_reference_counts = count_differences(&grade_reference, &grade_bright);
	println!("  그늘 경계 옮김 0.3: 마스크만과 다른 화소 {:?}, shade_offset 견줌 다른 화소 {:?}", grade_visible, grade_reference_counts);
	check(&mut check_count, grade_visible[0] > 200 && grade_visible[1] > 200, &format!("그늘 경계 옮김이 그늘 경계를 옮김 ({:?})", grade_visible));
	check(&mut check_count, grade_reference_counts[0] == 0, "마스크 A = 255, 세기 0.3 은 shade_offset 0.3 과 화소가 같음 ((1 x 2 - 1) x 0.3)");
	check(&mut check_count, grade_reference_counts[1] == 0, "마스크 A = 0, 세기 0.3 은 shade_offset -0.3 과 화소가 같음 ((0 x 2 - 1) x 0.3)");

	let maximum_off_counts = count_differences(&side_plain, &maximum_off);
	println!("  밝기 천장 0: 칸마다 다른 화소 {:?}", maximum_off_counts);
	check(&mut check_count, maximum_off_counts.iter().all(|count| *count == 0), "maximum_brightness 0 은 주지 않은 그리기와 화소가 같음");
	let capped = read_gamma_pixel([0.5; 3]);
	let floor = read_gamma_pixel([0.8; 3]);
	let ceiling = read_gamma_pixel([0.9; 3]);
	let plain_lit = read_gamma_pixel([1.0; 3]);
	let maximum_capped_counts = count_differences(&side_plain, &maximum_capped);
	let maximum_range = read_sphere_range(&side_plain, &maximum_capped);
	let front_plain_center = read_pixel(&front_plain, 240, 100);
	let front_capped_center = read_pixel(&front_capped, 240, 100);
	println!("  밝기 천장 0.5: 다른 화소 {:?}, 밝아진 화소 {}, 해를 다 받는 가운데 화소 {} → {} (셈 {} → {})", maximum_capped_counts, maximum_range.brightened_count, format_pixel(front_plain_center), format_pixel(front_capped_center), format_pixel(plain_lit), format_pixel(capped));
	check(&mut check_count, maximum_capped_counts[0] == 0 && maximum_capped_counts[2] == 0, "천장을 주지 않은 칸은 화소가 같음");
	check(&mut check_count, maximum_capped_counts[1] > 300, &format!("천장이 밝은 면을 누름 ({})", maximum_capped_counts[1]));
	check(&mut check_count, maximum_range.brightened_count == 0, &format!("천장은 어떤 화소도 밝게 하지 않음 ({})", maximum_range.brightened_count));
	check(&mut check_count, is_near(front_plain_center, plain_lit), &format!("천장 없이 해를 다 받는 화소는 바탕색 그대로 ({})", format_pixel(front_plain_center)));
	check(&mut check_count, is_near(front_capped_center, capped), &format!("해를 다 받는 화소는 c x 0.5^(1 / 2.2) {} ({})", format_pixel(capped), format_pixel(front_capped_center)));
	check(&mut check_count, (0..3).all(|channel| maximum_range.maximum[channel] <= capped[channel].round() + 1.0), &format!("모든 구 화소가 천장 아래 (가장 밝은 {})", format_pixel(maximum_range.maximum)));
	let clamp_range = read_sphere_range(&side_plain, &clamp_both);
	println!("  바닥 0.8 과 천장 0.9 (그늘 쪽 빛은 기본 램프의 그늘 단): 구 화소 {} 의 범위 {} ~ {} (셈 {} ~ {})", clamp_range.sphere_count, format_pixel(clamp_range.minimum), format_pixel(clamp_range.maximum), format_pixel(floor), format_pixel(ceiling));
	check(&mut check_count, clamp_range.sphere_count > 2000, &format!("구가 그려짐 ({})", clamp_range.sphere_count));
	check(&mut check_count, is_near(clamp_range.minimum, floor), &format!("가장 어두운 구 화소는 c x 0.8^(1 / 2.2) ({})", format_pixel(clamp_range.minimum)));
	check(&mut check_count, is_near(clamp_range.maximum, ceiling), &format!("가장 밝은 구 화소는 c x 0.9^(1 / 2.2) ({})", format_pixel(clamp_range.maximum)));

	let sun_color = [1.0, 0.5, 0.25];
	let intensity = 0.299 * sun_color[0] + 0.587 * sun_color[1] + 0.114 * sun_color[2];
	let half_light = [intensity + (sun_color[0] - intensity) * 0.5, intensity + (sun_color[1] - intensity) * 0.5, intensity + (sun_color[2] - intensity) * 0.5];
	let expected_true = read_gamma_pixel(sun_color);
	let expected_false = read_gamma_pixel([intensity; 3]);
	let expected_half = read_gamma_pixel(half_light);
	let usage_one_counts = count_differences(&usage_true, &usage_one);
	let usage_zero_counts = count_differences(&usage_false, &usage_zero);
	let usage_half_counts = count_differences(&usage_true, &usage_half);
	println!("  빛 색 쓰기 1 대 true, 0 대 false: 다른 화소 {:?} / {:?}, 0.5 대 true {:?}", usage_one_counts, usage_zero_counts, usage_half_counts);
	check(&mut check_count, usage_one_counts.iter().all(|count| *count == 0), "빛 색 쓰기 1 은 true 와 화소가 같음");
	check(&mut check_count, usage_zero_counts.iter().all(|count| *count == 0), "빛 색 쓰기 0 은 false 와 화소가 같음");
	check(&mut check_count, usage_half_counts.iter().all(|count| *count > 300), &format!("빛 색 쓰기 0.5 는 true 와 다름 ({:?})", usage_half_counts));
	let usage_true_center = read_pixel(&usage_true, 240, 100);
	let usage_false_center = read_pixel(&usage_false, 240, 100);
	let usage_half_center = read_pixel(&usage_half, 240, 100);
	println!("  가운데 화소 true {} (셈 {}), false {} (셈 {}), 0.5 {} (셈 {})", format_pixel(usage_true_center), format_pixel(expected_true), format_pixel(usage_false_center), format_pixel(expected_false), format_pixel(usage_half_center), format_pixel(expected_half));
	check(&mut check_count, is_near(usage_true_center, expected_true), "빛 색 쓰기 true 의 가운데 화소는 c x 해 색^(1 / 2.2)");
	check(&mut check_count, is_near(usage_false_center, expected_false), "빛 색 쓰기 false 의 가운데 화소는 c x 세기^(1 / 2.2)");
	check(&mut check_count, is_near(usage_half_center, expected_half), "빛 색 쓰기 0.5 의 가운데 화소는 c x mix(세기, 해 색, 0.5)^(1 / 2.2)");
	let outline_true = [sun_color[0] * 255.0, sun_color[1] * 255.0, sun_color[2] * 255.0];
	let outline_half = [(0.5 + sun_color[0] * 0.5) * 255.0, (0.5 + sun_color[1] * 0.5) * 255.0, (0.5 + sun_color[2] * 0.5) * 255.0];
	let outline_true_pixel = read_outline_pixel(&usage_true);
	let outline_false_pixel = read_outline_pixel(&usage_false);
	let outline_half_pixel = read_outline_pixel(&usage_half);
	println!("  흰 바깥선 true {} (셈 {}), false {}, 0.5 {} (셈 {})", format_pixel(outline_true_pixel), format_pixel(outline_true), format_pixel(outline_false_pixel), format_pixel(outline_half_pixel), format_pixel(outline_half));
	check(&mut check_count, is_near(outline_true_pixel, outline_true), "바깥선 빛 색 쓰기 true 는 해 색");
	check(&mut check_count, is_near(outline_false_pixel, [255.0; 3]), "바깥선 빛 색 쓰기 false 는 흰색");
	check(&mut check_count, is_near(outline_half_pixel, outline_half), "바깥선 빛 색 쓰기 0.5 는 mix(1, 해 색, 0.5)");
	println!("  몫 반환: {:?}, 참 거짓 반환: {:?}", amount, usage);
	check(&mut check_count, amount.base == 0.25 && amount.outline == 0.0 && amount.shade == 1.0, "get_light_color_usage_amount 는 몫 (base 0.25, outline 0, shade 1)");
	check(&mut check_count, usage.base && !usage.outline, "get_light_color_usage 는 몫이 0 보다 크면 true (base 0.25 는 true, outline 0 은 false)");
	for texture in [bright_mask, dark_mask] {
		renderer.delete_texture(gl, texture);
	}
	renderer.delete_mesh(gl, sphere_mesh);
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, None);
		gl.delete_framebuffer(framebuffer);
		gl.delete_renderbuffer(depth_renderbuffer);
		gl.delete_texture(color_texture);
	}
	println!("툰 그늘 경계 옮김, 밝기 천장, 빛 색 쓰기 몫 찍기 시험 통과 ({} 검사)", check_count);
}
