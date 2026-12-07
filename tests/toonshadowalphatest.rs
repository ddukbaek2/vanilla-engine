//==============================================================================
//! 알파 시험(alpha_cutoff) 재질의 그림자 시험. (원본 tests/graphics3d/toonshadowalphatestchrome.test.mjs 와 같은 장면, 같은 검사, 같은 화소 수)
//! - 판 하나(2 x 2, 높이 1)를 그림자 판에만 그리고 바닥(받기)만 160 x 120 프레임버퍼(RGBA8, 깊이 24, MSAA 없음)에 그린다.
//!   판의 바탕 텍스처는 u < 0.5 가 알파 0, 나머지가 알파 1 이다. (바닥 x < 0 쪽이 오려진다)
//! - 해 그림자(ShadowMap, 해는 바로 위)와 점광 그림자(ShadowAtlas, 점광은 높이 3 의 판 위)를 같은 틀로 본다. 그림자 화소는 판 없이 그린 화면보다 RGB 합이 30 넘게 어두운 화소다. (월드 1 이 40 화소)
//! - 1. alpha_cutoff 0 은 텍스처 알파와 상관없이 판 모양 그대로 네모난 그림자다. 2. alpha_cutoff 0.5 면 오린 모양을 따른다. 3. 텍스처 없이 틴트 알파만 0.4 면 그림자가 없고 0.6 이면 판 전체다.
//! - 4. alpha_cutoff 0 그리기의 그림자 깊이 조각 셰이더에는 discard 가 없다. (read_program_sources 의 셋째)
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 그린다. GL 컨텍스트를 짓지 못하면 실패한다.
//! - 실행: cargo test --test toonshadowalphatest
//==============================================================================
use vanilla::{create_box_geometry, Engine, EngineConfiguration, Matrix4, MeshBuilder, ShadowAtlas, ShadowMap, ToonDrawOptions, ToonGeometry, ToonPartOptions, ToonPointLight, ToonRenderer, ToonTextureOptions, Vector3, DEFAULT_SHADOW_ATLAS_TILE_RESOLUTION};

const WIDTH: usize = 160;
const HEIGHT: usize = 120;

/// 그림자 화소 세기의 결과. (월드 x 범위도)
struct Measure {
	count: usize,
	minimum_x: Option<f64>,
	maximum_x: Option<f64>,
}

fn main() {
	let engine = Engine::new(EngineConfiguration::new());
	let graphic = engine.get_graphic().expect("GL 컨텍스트를 짓지 못함 (화면 서버)");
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
	let part_options = ToonPartOptions { has_outline: false, ..ToonPartOptions::default() };
	let mut ground_builder = MeshBuilder::new();
	ground_builder.add_part(&create_box_geometry(8.0, 0.2, 8.0), &Matrix4::create_translation(0.0, -0.1, 0.0), "#c0c0c0", part_options);
	let ground_mesh = renderer.create_mesh(gl, &ground_builder.read_arrays()).expect("바닥");
	// 위를 보는 판 하나. (u 는 x 를 따라 0 ~ 1)
	let plate_geometry = ToonGeometry {
		positions: vec![-1.0, 0.0, -1.0, 1.0, 0.0, -1.0, 1.0, 0.0, 1.0, -1.0, 0.0, 1.0],
		normals: vec![0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0],
		indices: vec![0, 2, 1, 0, 3, 2],
		uvs: vec![0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0],
		uvs1: Vec::new(),
	};
	let mut plate_builder = MeshBuilder::new();
	plate_builder.add_part(&plate_geometry, &Matrix4::create_identity(), "#ffffff", part_options);
	let plate_mesh = renderer.create_mesh(gl, &plate_builder.read_arrays()).expect("판");
	let cut_pixels: [u8; 16] = [255, 255, 255, 0, 255, 255, 255, 0, 255, 255, 255, 255, 255, 255, 255, 255];
	let cut_texture = renderer.create_texture(gl, 4, 1, &cut_pixels, ToonTextureOptions { is_mipmapped: false, ..ToonTextureOptions::default() }).expect("텍스처");
	let plate_matrix = Matrix4::create_translation(0.0, 1.0, 0.0);
	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 6.0, 0.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 0.0, -1.0));
	let projection_matrix = Matrix4::create_orthographic(-2.0, 2.0, -1.5, 1.5, 0.1, 20.0);
	let mut shadow_map = ShadowMap::new(gl, 1024).expect("그림자 판");
	let mut shadow_atlas = ShadowAtlas::new(gl, 1024, DEFAULT_SHADOW_ATLAS_TILE_RESOLUTION).expect("그림자 아틀라스");

	// 화면 그리기. (바닥만, 해 그림자나 점광 그림자를 받는다)
	let render_ground = |renderer: &mut ToonRenderer| -> Vec<u8> {
		unsafe {
			gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
			gl.viewport(0, 0, WIDTH as i32, HEIGHT as i32);
			gl.clear_color(0.0, 0.0, 0.0, 1.0);
			gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
		}
		renderer.begin_frame_with_matrices(gl, &view_matrix, &projection_matrix);
		renderer.draw_mesh(gl, &ground_mesh, &Matrix4::create_identity(), ToonDrawOptions { has_outline: false, ..ToonDrawOptions::default() });
		renderer.end_frame(gl);
		let mut pixels = vec![0u8; WIDTH * HEIGHT * 4];
		unsafe {
			gl.read_pixels(0, 0, WIDTH as i32, HEIGHT as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
		}
		pixels
	};
	// 해 그림자 판 그리기. (plate_options 가 None 이면 판 없이 비우기만)
	let draw_sun_shadow = |renderer: &mut ToonRenderer, shadow_map: &mut ShadowMap, _shadow_atlas: &mut ShadowAtlas, plate_options: Option<ToonDrawOptions>| {
		renderer.set_light([0.0, -1.0, 0.0], [1.0, 1.0, 1.0], [0.15, 0.15, 0.15], [0.1, 0.1, 0.1]);
		renderer.set_point_lights(&[]);
		renderer.set_local_shadows(None, 1.0);
		shadow_map.update_light_matrix(Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, -1.0, 0.0), 3.0, 0.1, 20.0);
		renderer.begin_shadow_pass(gl, shadow_map);
		if let Some(plate_options) = plate_options {
			renderer.draw_mesh(gl, &plate_mesh, &plate_matrix, plate_options);
		}
		renderer.end_shadow_pass(gl);
		renderer.set_shadow(Some(shadow_map), 1.0);
	};
	// 점광 그림자 판 그리기. (해는 끄고 점광 하나)
	let draw_point_shadow = |renderer: &mut ToonRenderer, _shadow_map: &mut ShadowMap, shadow_atlas: &mut ShadowAtlas, plate_options: Option<ToonDrawOptions>| {
		renderer.set_shadow(None, 1.0);
		renderer.set_light([0.0, -1.0, 0.0], [0.0, 0.0, 0.0], [0.15, 0.15, 0.15], [0.1, 0.1, 0.1]);
		renderer.set_point_lights(&[ToonPointLight { position: [0.0, 3.0, 0.0], color: [1.0, 1.0, 1.0], intensity: 1.0, range: 8.0, decay: 0.0, casts_shadow: true, ..ToonPointLight::default() }]);
		shadow_atlas.update_lights(&renderer.get_light_set().read_shadow_light_sources());
		renderer.begin_shadow_atlas_pass(gl, shadow_atlas);
		for tile_index in 0..shadow_atlas.get_tile_count() {
			renderer.set_shadow_atlas_tile(gl, shadow_atlas, tile_index);
			if let Some(plate_options) = plate_options {
				renderer.draw_mesh(gl, &plate_mesh, &plate_matrix, plate_options);
			}
		}
		renderer.end_shadow_pass(gl);
		renderer.set_local_shadows(Some(shadow_atlas), 1.0);
	};
	// 그림자 화소 세기. (판 없이 그린 화면보다 RGB 합이 30 넘게 어두운 화소, 월드 x 범위도)
	let mut measure = |renderer: &mut ToonRenderer, draw_shadow: &dyn Fn(&mut ToonRenderer, &mut ShadowMap, &mut ShadowAtlas, Option<ToonDrawOptions>), plate_options: ToonDrawOptions| -> Measure {
		draw_shadow(renderer, &mut shadow_map, &mut shadow_atlas, None);
		let plain_pixels = render_ground(renderer);
		draw_shadow(renderer, &mut shadow_map, &mut shadow_atlas, Some(plate_options));
		let shadow_pixels = render_ground(renderer);
		let mut count = 0usize;
		let mut minimum_x = 1000i32;
		let mut maximum_x = -1000i32;
		for y in 0..HEIGHT {
			for x in 0..WIDTH {
				let offset = (y * WIDTH + x) * 4;
				let plain_sum = plain_pixels[offset] as i32 + plain_pixels[offset + 1] as i32 + plain_pixels[offset + 2] as i32;
				let shadow_sum = shadow_pixels[offset] as i32 + shadow_pixels[offset + 1] as i32 + shadow_pixels[offset + 2] as i32;
				if plain_sum - shadow_sum > 30 {
					count += 1;
					minimum_x = minimum_x.min(x as i32);
					maximum_x = maximum_x.max(x as i32);
				}
			}
		}
		Measure { count, minimum_x: if count > 0 { Some((minimum_x - 80) as f64 / 40.0) } else { None }, maximum_x: if count > 0 { Some((maximum_x + 1 - 80) as f64 / 40.0) } else { None } }
	};
	let plain_plate = ToonDrawOptions { has_outline: false, base_color_texture: Some(cut_texture), ..ToonDrawOptions::default() };
	let sun_full = measure(&mut renderer, &draw_sun_shadow, plain_plate);
	let sun_cut = measure(&mut renderer, &draw_sun_shadow, ToonDrawOptions { alpha_cutoff: 0.5, ..plain_plate });
	let sun_tint_low = measure(&mut renderer, &draw_sun_shadow, ToonDrawOptions { has_outline: false, tint_color: [1.0, 1.0, 1.0, 0.4], alpha_cutoff: 0.5, ..ToonDrawOptions::default() });
	let sun_tint_high = measure(&mut renderer, &draw_sun_shadow, ToonDrawOptions { has_outline: false, tint_color: [1.0, 1.0, 1.0, 0.6], alpha_cutoff: 0.5, ..ToonDrawOptions::default() });
	let point_full = measure(&mut renderer, &draw_point_shadow, plain_plate);
	let point_cut = measure(&mut renderer, &draw_point_shadow, ToonDrawOptions { alpha_cutoff: 0.5, ..plain_plate });
	let depth_fragment_shader = ToonRenderer::read_program_sources()[2].1.clone();
	let error = unsafe { gl.get_error() };
	println!("toonshadowalphatest 화소 수: sun_full {}, sun_cut {} (x {:?} ~ {:?}), sun_tint_low {}, sun_tint_high {}, point_full {}, point_cut {}", sun_full.count, sun_cut.count, sun_cut.minimum_x, sun_cut.maximum_x, sun_tint_low.count, sun_tint_high.count, point_full.count, point_cut.count);
	assert_eq!(error, 0, "시험 실패: GL 오류");
	// 1. alpha_cutoff 0 은 판 모양 그대로.
	assert!(sun_full.count as f64 >= 6400.0 * 0.9 && sun_full.count as f64 <= 6400.0 * 1.1, "시험 실패: 해 그림자 alpha_cutoff 0 이면 판 전체 ({})", sun_full.count);
	assert_eq!(sun_full.minimum_x, Some(-1.0), "시험 실패: 해 그림자 alpha_cutoff 0 이면 왼쪽 끝이 x -1");
	assert!(point_full.count as f64 >= 14400.0 * 0.9 && point_full.count as f64 <= 14400.0 * 1.1, "시험 실패: 점광 그림자 alpha_cutoff 0 이면 판 전체 ({})", point_full.count);
	// 2. alpha_cutoff 0.5 는 오린 모양.
	assert!(sun_cut.count as f64 >= sun_full.count as f64 * 0.45 && sun_cut.count as f64 <= sun_full.count as f64 * 0.55, "시험 실패: 해 그림자 alpha_cutoff 0.5 면 오린 절반만 ({} / {})", sun_cut.count, sun_full.count);
	assert!(sun_cut.minimum_x.is_some_and(|minimum_x| minimum_x.abs() <= 0.05), "시험 실패: 해 그림자 왼쪽 끝이 x 0 ({:?})", sun_cut.minimum_x);
	assert_eq!(sun_cut.maximum_x, sun_full.maximum_x, "시험 실패: 오린 그림자의 오른쪽 끝은 판 그대로");
	assert!(point_cut.count as f64 >= point_full.count as f64 * 0.45 && point_cut.count as f64 <= point_full.count as f64 * 0.55, "시험 실패: 점광 그림자 alpha_cutoff 0.5 면 오린 절반만 ({} / {})", point_cut.count, point_full.count);
	assert!(point_cut.minimum_x.is_some_and(|minimum_x| minimum_x.abs() <= 0.05), "시험 실패: 점광 그림자 왼쪽 끝이 x 0 ({:?})", point_cut.minimum_x);
	// 3. 틴트 알파만.
	assert_eq!(sun_tint_low.count, 0, "시험 실패: 틴트 알파 0.4 < alpha_cutoff 0.5 면 그림자 없음");
	assert!(sun_tint_high.count as f64 >= sun_full.count as f64 * 0.98 && sun_tint_high.count as f64 <= sun_full.count as f64 * 1.02, "시험 실패: 틴트 알파 0.6 이면 판 전체 ({} / {})", sun_tint_high.count, sun_full.count);
	// 4. 알파 시험 없는 그림자 깊이 프로그램은 그대로.
	assert!(!depth_fragment_shader.contains("discard"), "시험 실패: alpha_cutoff 0 의 그림자 깊이 조각 셰이더에 discard 없음");
	shadow_map.destroy(gl);
	shadow_atlas.destroy(gl);
	renderer.destroy(gl);
	unsafe {
		gl.delete_framebuffer(framebuffer);
		gl.delete_texture(color_texture);
		gl.delete_renderbuffer(depth_renderbuffer);
	}
}
