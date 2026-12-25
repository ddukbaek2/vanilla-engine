//==============================================================================
//! 툰 밝기 바닥과 마스크 텍스처의 찍기 시험. (원본 tests/graphics3d/toonsurfacechrome.test.mjs 와 같은 장면, 같은 검사)
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 480 x 200 프레임버퍼(RGBA8, 깊이 24, MSAA 없음)에 UV 가 있는 구를 화면 세 칸에 하나씩 그린다. (하이라이트, 림, 매트캡을 켬)
//! - minimum_brightness 0 은 주지 않은 그리기와 화소가 같다. 0.6 이면 그늘 쪽만 밝아지고 밝은 면은 그대로다. (어두워지는 화소 없음)
//! - 마스크 텍스처의 R = 0 은 specular_scale 0, G = 0 은 rim_scale 0, B = 0 은 matcap_strength 0 과 화소가 같다. 모두 255 면 마스크를 주지 않은 그리기와 같다.
//! - 줄무늬 마스크는 텍셀마다 하이라이트를 막아 마스크 없음과도, 하이라이트 없음과도 다르다.
//! - 마스크를 주지 않은 그리기는 기능 비트로 샘플러와 셈이 프로그램에서 빠진다. (같은 프레임에 섞어 그려도 화소 그대로, GL 오류 없음)
//!   SCREEN_DUMP_PATH 를 주면 아무 꼴도 주지 않은 그림을 .rgba 로 남긴다. (원본 시험의 같은 이름 파일과 화면 견주기)
//! - GL 컨텍스트를 짓지 못하면 실패한다. (말없이 건너뛰지 않는다)
//! - 실행: cargo test --test toonsurface
//==============================================================================
use vanilla::core::graphic::{GlFramebuffer, GlTexture};
use vanilla::{create_sphere_geometry, Engine, EngineConfiguration, GlContext, Matrix4, MeshBuilder, ToonDrawOptions, ToonMesh, ToonPartOptions, ToonRenderer, ToonTextureOptions, Vector3};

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
/// 칸 번호. (칸 0, 1, 2 는 x 0 ~ 179, 180 ~ 299, 300 ~ 479, 원근으로 옆 칸 구의 가장자리가 160 을 넘으니 구 사이의 가운데에서 가른다)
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

/// 밝기 바닥이 바꾼 화소. (칸 0 의 구 화소 수, 다섯째 크기, 어두운 다섯째와 밝은 다섯째에서 바뀐 수, 바뀐 수, 어두워진 수)
struct BrightnessChange {
	sphere_count: usize,
	fifth: usize,
	dark_changed: usize,
	bright_changed: usize,
	changed_count: usize,
	darkened_count: usize,
}

//==============================================================================
/// 칸 0 의 구 화소를 밝기 차례로 놓고 밝은 다섯째와 어두운 다섯째가 바뀐 수, 어두워진 화소 수. (하이라이트와 림을 끈 그림으로, 밝기가 확산 몫만이다)
//==============================================================================
fn read_brightness_change(plain: &[u8], raised: &[u8]) -> BrightnessChange {
	let background = [plain[0], plain[1], plain[2]];
	let mut sphere_list: Vec<(u32, bool)> = Vec::new();
	let mut darkened_count = 0;
	let mut changed_count = 0;
	for pixel_y in 0..HEIGHT {
		for pixel_x in 0..180 {
			let index = (pixel_y * WIDTH + pixel_x) * 4;
			if plain[index] == background[0] && plain[index + 1] == background[1] && plain[index + 2] == background[2] {
				continue;
			}
			let is_changed = plain[index] != raised[index] || plain[index + 1] != raised[index + 1] || plain[index + 2] != raised[index + 2];
			changed_count += if is_changed { 1 } else { 0 };
			if raised[index] < plain[index] || raised[index + 1] < plain[index + 1] || raised[index + 2] < plain[index + 2] {
				darkened_count += 1;
			}
			sphere_list.push((plain[index] as u32 + plain[index + 1] as u32 + plain[index + 2] as u32, is_changed));
		}
	}
	// 원본 Array.prototype.sort 처럼 같은 밝기는 차례를 지킨다. (sort_by 는 안정 정렬)
	sphere_list.sort_by(|first, second| first.0.cmp(&second.0));
	let fifth = sphere_list.len() / 5;
	let dark_changed = sphere_list[..fifth].iter().filter(|entry| entry.1).count();
	let bright_changed = sphere_list[sphere_list.len() - fifth..].iter().filter(|entry| entry.1).count();
	BrightnessChange { sphere_count: sphere_list.len(), fifth, dark_changed, bright_changed, changed_count, darkened_count }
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
	renderer.set_specular(0.6, 64.0, 0.0, [1.0, 1.0, 1.0]);
	renderer.set_rim_light([0.5, 0.55, 0.7], 3.0, 0.2, 0.0);
	let mut sphere_builder = MeshBuilder::new();
	sphere_builder.add_part(&create_sphere_geometry(0.62, 32, 16, std::f64::consts::PI), &Matrix4::create_identity(), "#c8b8a0", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
	let sphere_mesh = renderer.create_mesh(gl, &sphere_builder.read_arrays()).expect("구 모형");
	let mask_options = ToonTextureOptions { is_mipmapped: false, is_color_data: false, ..ToonTextureOptions::default() };
	let create_mask = |renderer: &ToonRenderer, red: u8, green: u8, blue: u8| -> GlTexture {
		renderer.create_texture(gl, 1, 1, &[red, green, blue, 0], mask_options).expect("마스크")
	};
	let white_mask = create_mask(&renderer, 255, 255, 255);
	let red_zero_mask = create_mask(&renderer, 0, 255, 255);
	let green_zero_mask = create_mask(&renderer, 255, 0, 255);
	let blue_zero_mask = create_mask(&renderer, 255, 255, 0);
	// 줄무늬 마스크: 가로 두 줄마다 하이라이트를 막는다.
	let mut stripe_data = vec![0u8; 4 * 4 * 4];
	for index in 0..16 {
		let red = if (index / 4) % 2 == 0 { 255 } else { 0 };
		stripe_data[index * 4..index * 4 + 4].copy_from_slice(&[red, 255, 255, 0]);
	}
	let stripe_mask = renderer.create_texture(gl, 4, 4, &stripe_data, ToonTextureOptions { is_mipmapped: false, is_repeated: true, is_filtered: false, is_color_data: false, anisotropy: 0, ..ToonTextureOptions::default() }).expect("줄무늬 마스크");
	let matcap_texture = renderer.create_texture(gl, 2, 2, &[60, 60, 70, 255, 255, 255, 255, 255, 60, 60, 70, 255, 160, 160, 180, 255], ToonTextureOptions { is_mipmapped: false, is_repeated: false, ..ToonTextureOptions::default() }).expect("매트캡");
	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 0.8, 4.4), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	let projection_matrix = Matrix4::create_perspective(0.6, WIDTH as f64 / HEIGHT as f64, 0.1, 50.0);
	let plain_options = ToonDrawOptions::default();
	let matcap_options = ToonDrawOptions { matcap_texture: Some(matcap_texture), matcap_strength: 0.6, ..ToonDrawOptions::default() };
	let mut read = |options_list: &[ToonDrawOptions]| read_frame(gl, framebuffer, &mut renderer, &sphere_mesh, &view_matrix, &projection_matrix, options_list);
	let plain = read(&[plain_options, plain_options, plain_options]);
	let minimum_zero = read(&[ToonDrawOptions { minimum_brightness: 0.0, ..ToonDrawOptions::default() }, plain_options, plain_options]);
	let minimum_raised = read(&[ToonDrawOptions { minimum_brightness: 0.6, ..ToonDrawOptions::default() }, plain_options, plain_options]);
	let diffuse_plain = read(&[ToonDrawOptions { specular_scale: 0.0, rim_scale: 0.0, ..ToonDrawOptions::default() }, plain_options, plain_options]);
	let diffuse_raised = read(&[ToonDrawOptions { specular_scale: 0.0, rim_scale: 0.0, minimum_brightness: 0.6, ..ToonDrawOptions::default() }, plain_options, plain_options]);
	let mask_base = read(&[matcap_options, matcap_options, matcap_options]);
	let mask_reference = read(&[ToonDrawOptions { specular_scale: 0.0, ..matcap_options }, ToonDrawOptions { rim_scale: 0.0, ..matcap_options }, ToonDrawOptions { matcap_strength: 0.0, ..matcap_options }]);
	let mask_zero = read(&[ToonDrawOptions { mask_texture: Some(red_zero_mask), ..matcap_options }, ToonDrawOptions { mask_texture: Some(green_zero_mask), ..matcap_options }, ToonDrawOptions { mask_texture: Some(blue_zero_mask), ..matcap_options }]);
	let mask_full = read(&[ToonDrawOptions { mask_texture: Some(white_mask), ..matcap_options }, ToonDrawOptions { mask_texture: Some(white_mask), ..matcap_options }, matcap_options]);
	let mask_mixed = read(&[ToonDrawOptions { mask_texture: Some(red_zero_mask), ..matcap_options }, matcap_options, plain_options]);
	let mask_stripe = read(&[ToonDrawOptions { mask_texture: Some(stripe_mask), uv_transform: [0.0, 0.0, 8.0, 8.0], ..matcap_options }, matcap_options, plain_options]);
	let error = unsafe { gl.get_error() };
	check(&mut check_count, error == 0, &format!("GL 오류 없음 ({})", error));

	let minimum_zero_counts = count_differences(&plain, &minimum_zero);
	println!("  minimum_brightness 0: 칸마다 다른 화소 {:?}", minimum_zero_counts);
	check(&mut check_count, minimum_zero_counts.iter().all(|count| *count == 0), "minimum_brightness 0 은 주지 않은 그리기와 화소가 같음");
	let minimum_raised_counts = count_differences(&plain, &minimum_raised);
	let change = read_brightness_change(&diffuse_plain, &diffuse_raised);
	println!("  minimum_brightness 0.6: 칸마다 다른 화소 {:?}, 구 화소 {} 가운데 바뀐 것 {}, 어두운 다섯째 {} 가운데 {}, 밝은 다섯째 가운데 {}, 어두워진 것 {}", minimum_raised_counts, change.sphere_count, change.changed_count, change.fifth, change.dark_changed, change.bright_changed, change.darkened_count);
	check(&mut check_count, minimum_raised_counts[1] == 0 && minimum_raised_counts[2] == 0, "밝기 바닥을 주지 않은 칸은 화소가 같음");
	check(&mut check_count, change.sphere_count > 2000, &format!("구가 그려짐 ({})", change.sphere_count));
	check(&mut check_count, change.changed_count > 300, &format!("밝기 바닥 0.6 은 그늘 쪽을 밝힘 ({})", change.changed_count));
	check(&mut check_count, change.dark_changed == change.changed_count, &format!("바뀐 화소는 모두 어두운 다섯째 안 ({} / {})", change.dark_changed, change.changed_count));
	check(&mut check_count, change.bright_changed == 0, &format!("밝기 바닥 0.6 은 밝은 면(밝은 다섯째)을 그대로 둠 ({})", change.bright_changed));
	check(&mut check_count, change.darkened_count == 0, &format!("밝기 바닥은 어떤 화소도 어둡게 하지 않음 ({})", change.darkened_count));
	let mask_visible = count_differences(&mask_base, &mask_reference);
	println!("  하이라이트, 림, 매트캡을 끈 칸이 켠 칸과 다른 화소 {:?}", mask_visible);
	check(&mut check_count, mask_visible.iter().all(|count| *count > 100), &format!("시험 장면에 하이라이트, 림, 매트캡이 보임 ({:?})", mask_visible));
	let mask_zero_counts = count_differences(&mask_reference, &mask_zero);
	println!("  마스크 R, G, B = 0 과 specular_scale, rim_scale, matcap_strength 0: 칸마다 다른 화소 {:?}", mask_zero_counts);
	check(&mut check_count, mask_zero_counts[0] == 0, "마스크 R = 0 은 하이라이트를 없앰 (specular_scale 0 과 화소 같음)");
	check(&mut check_count, mask_zero_counts[1] == 0, "마스크 G = 0 은 림을 없앰 (rim_scale 0 과 화소 같음)");
	check(&mut check_count, mask_zero_counts[2] == 0, "마스크 B = 0 은 매트캡을 없앰 (matcap_strength 0 과 화소 같음)");
	let mask_full_counts = count_differences(&mask_base, &mask_full);
	println!("  마스크 255 와 마스크 없음: 칸마다 다른 화소 {:?}", mask_full_counts);
	check(&mut check_count, mask_full_counts.iter().all(|count| *count == 0), "마스크가 모두 255 면 마스크를 주지 않은 그리기와 화소가 같음");
	let mixed_masked = count_differences(&mask_reference, &mask_mixed);
	let mixed_base = count_differences(&mask_base, &mask_mixed);
	let mixed_plain = count_differences(&plain, &mask_mixed);
	println!("  섞어 그린 프레임: 마스크 칸 대 하이라이트 없음 {}, 마스크 없는 칸 대 그대로 {}, 꼴 없는 칸 대 그대로 {}", mixed_masked[0], mixed_base[1], mixed_plain[2]);
	check(&mut check_count, mixed_masked[0] == 0, "같은 프레임에서도 마스크 칸은 하이라이트 없음과 같음");
	check(&mut check_count, mixed_base[1] == 0, "같은 프레임의 마스크를 주지 않은 그리기는 화소 그대로");
	check(&mut check_count, mixed_plain[2] == 0, "같은 프레임의 꼴 없는 그리기는 화소 그대로");
	let stripe_base = count_differences(&mask_base, &mask_stripe);
	let stripe_reference = count_differences(&mask_reference, &mask_stripe);
	println!("  줄무늬 마스크: 마스크 없음과 다른 화소 {}, 하이라이트 없음과 다른 화소 {}", stripe_base[0], stripe_reference[0]);
	check(&mut check_count, stripe_base[0] > 20 && stripe_reference[0] > 20, &format!("줄무늬 마스크는 텍셀마다 하이라이트를 막음 ({}, {})", stripe_base[0], stripe_reference[0]));
	if let Ok(dump_path) = std::env::var("SCREEN_DUMP_PATH") {
		std::fs::write(format!("{}_plain.rgba", dump_path), &plain).unwrap();
	}
	for texture in [white_mask, red_zero_mask, green_zero_mask, blue_zero_mask, stripe_mask, matcap_texture] {
		renderer.delete_texture(gl, texture);
	}
	renderer.delete_mesh(gl, sphere_mesh);
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, None);
		gl.delete_framebuffer(framebuffer);
		gl.delete_renderbuffer(depth_renderbuffer);
		gl.delete_texture(color_texture);
	}
	println!("툰 밝기 바닥과 마스크 텍스처 찍기 시험 통과 ({} 검사)", check_count);
}
