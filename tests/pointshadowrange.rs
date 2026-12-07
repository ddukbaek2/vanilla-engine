//==============================================================================
//! 점광 그림자의 가까운 면과 먼 면 시험. (원본 tests/graphics3d/pointshadowrangechrome.test.mjs 와 같은 값, 같은 장면)
//! - 가까운 면의 하한은 0.001 과 빛이 닿는 거리(range, 0 이면 30) x 0.01 가운데 작은 쪽이다. 주지 않으면 0.05 와 range x 0.05 가운데 작은 쪽이다.
//!   먼 면은 range 와 가까운 면 + range x 0.01 가운데 큰 쪽이다.
//! - 1, 2. 보통 장면 값은 예전 그대로이고(비트까지 같다), range 0.0025 빛은 줄어든 값을 받는다. (빛 묶음이 담은 값과 아틀라스가 셈한 값이 같다)
//! - 3. range 0.0025 빛에서 0.0005 둘레의 작은 상자가 바닥에 그림자를 드리운다. (160 x 120, 월드 0.004 x 0.003 을 직교로 내려다봄)
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 그린다. GL 컨텍스트를 짓지 못하면 실패한다.
//! - 실행: cargo test --test pointshadowrange
//==============================================================================
use vanilla::{create_box_geometry, Engine, EngineConfiguration, Matrix4, MeshBuilder, ShadowAtlas, ToonDrawOptions, ToonPartOptions, ToonPointLight, ToonRenderer, Vector3, DEFAULT_SHADOW_ATLAS_TILE_RESOLUTION};

const WIDTH: usize = 160;
const HEIGHT: usize = 120;

fn main() {
	let engine = Engine::new(EngineConfiguration::new());
	let graphic = engine.get_graphic().expect("GL 컨텍스트를 짓지 못함 (화면 서버)");
	let gl = graphic.get_gl();

	// 1, 2. 가까운 면과 먼 면.
	let case_list: [(f64, Option<f64>); 8] = [(8.0, None), (3.5, None), (1.0, None), (0.0, None), (8.0, Some(0.2)), (8.0, Some(0.0001)), (0.0025, None), (0.0025, Some(0.00001))];
	let expected_list: [(f64, f64); 8] = [(0.05, 8.0), (0.05, 3.5), (0.05, 1.0), (0.05, 30.0), (0.2, 8.0), (0.001, 8.0), (0.000125, 0.0025), (0.000025, 0.0025)];
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	let mut range_atlas = ShadowAtlas::new(gl, 512, DEFAULT_SHADOW_ATLAS_TILE_RESOLUTION).expect("그림자 아틀라스");
	for (case_index, (range, shadow_near)) in case_list.iter().enumerate() {
		let point_light = ToonPointLight { position: [0.0, 1.0, 0.0], casts_shadow: true, range: *range, shadow_near: *shadow_near, ..ToonPointLight::default() };
		renderer.set_point_lights(&[point_light]);
		let raw_source = [vanilla::ShadowAtlasLightSource { position: point_light.position, direction: None, outer_cone_angle: point_light.outer_cone_angle, range: *range, shadow_near: *shadow_near, casts_shadow: true }];
		range_atlas.update_lights(&raw_source);
		let raw_light = range_atlas.get_lights()[0];
		range_atlas.update_lights(&renderer.get_light_set().read_shadow_light_sources());
		let stored_light = range_atlas.get_lights()[0];
		let stored_near = renderer.get_light_set().get_point_lights()[0].shadow_near.unwrap();
		let (expected_near, expected_far) = expected_list[case_index];
		// 보통 장면 여섯은 예전 셈과 비트까지 같다.
		let is_exact = case_index < 6;
		let near_list = [("stored_near", stored_near), ("raw_near", raw_light.near), ("near", stored_light.near)];
		let far_list = [("raw_far", raw_light.far), ("far", stored_light.far)];
		for (name, value) in near_list.iter() {
			if is_exact {
				assert_eq!(*value, expected_near, "시험 실패: 빛 {} 가까운 면 {}", case_index, name);
			}
			else {
				assert!((value - expected_near).abs() < 1e-12, "시험 실패: 빛 {} 가까운 면 {} = {}", case_index, name, value);
			}
		}
		for (name, value) in far_list.iter() {
			if is_exact {
				assert_eq!(*value, expected_far, "시험 실패: 빛 {} 먼 면 {}", case_index, name);
			}
			else {
				assert!((value - expected_far).abs() < 1e-12, "시험 실패: 빛 {} 먼 면 {} = {}", case_index, name, value);
			}
		}
	}
	range_atlas.destroy(gl);

	// 3. 아주 작은 빛의 그림자.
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
	let part_options = ToonPartOptions { has_outline: false, ..ToonPartOptions::default() };
	let mut ground_builder = MeshBuilder::new();
	ground_builder.add_part(&create_box_geometry(0.01, 0.0002, 0.01), &Matrix4::create_translation(0.0, -0.0001, 0.0), "#c0c0c0", part_options);
	let ground_mesh = renderer.create_mesh(gl, &ground_builder.read_arrays()).expect("바닥");
	let mut caster_builder = MeshBuilder::new();
	caster_builder.add_part(&create_box_geometry(0.0002, 0.0002, 0.0002), &Matrix4::create_identity(), "#ffffff", part_options);
	let caster_mesh = renderer.create_mesh(gl, &caster_builder.read_arrays()).expect("상자");
	let caster_matrix = Matrix4::create_translation(0.0, 0.0015, 0.0);
	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 0.01, 0.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 0.0, -1.0));
	let projection_matrix = Matrix4::create_orthographic(-0.002, 0.002, -0.0015, 0.0015, 0.001, 1.0);
	let mut shadow_atlas = ShadowAtlas::new(gl, 1024, DEFAULT_SHADOW_ATLAS_TILE_RESOLUTION).expect("그림자 아틀라스");
	renderer.set_light([0.0, -1.0, 0.0], [0.0, 0.0, 0.0], [0.15, 0.15, 0.15], [0.1, 0.1, 0.1]);
	renderer.set_point_lights(&[ToonPointLight { position: [0.0, 0.002, 0.0], color: [1.0, 1.0, 1.0], intensity: 1.0, range: 0.0025, decay: 0.0, casts_shadow: true, ..ToonPointLight::default() }]);
	let mut render_scene = |renderer: &mut ToonRenderer, is_caster_drawn: bool| -> Vec<u8> {
		shadow_atlas.update_lights(&renderer.get_light_set().read_shadow_light_sources());
		renderer.begin_shadow_atlas_pass(gl, &shadow_atlas);
		for tile_index in 0..shadow_atlas.get_tile_count() {
			renderer.set_shadow_atlas_tile(gl, &shadow_atlas, tile_index);
			if is_caster_drawn {
				renderer.draw_mesh(gl, &caster_mesh, &caster_matrix, ToonDrawOptions::default());
			}
		}
		renderer.end_shadow_pass(gl);
		renderer.set_local_shadows(Some(&shadow_atlas), 1.0);
		unsafe {
			gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
			gl.viewport(0, 0, WIDTH as i32, HEIGHT as i32);
			gl.clear_color(0.0, 0.0, 0.0, 1.0);
			gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
		}
		renderer.begin_frame_with_matrices(gl, &view_matrix, &projection_matrix);
		renderer.draw_mesh(gl, &ground_mesh, &Matrix4::create_identity(), ToonDrawOptions::default());
		renderer.end_frame(gl);
		let mut pixels = vec![0u8; WIDTH * HEIGHT * 4];
		unsafe {
			gl.read_pixels(0, 0, WIDTH as i32, HEIGHT as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
		}
		pixels
	};
	let plain_pixels = render_scene(&mut renderer, false);
	let shadow_pixels = render_scene(&mut renderer, true);
	let mut shadow_count = 0usize;
	let mut lit_count = 0usize;
	for index in (0..plain_pixels.len()).step_by(4) {
		let plain_sum = plain_pixels[index] as i32 + plain_pixels[index + 1] as i32 + plain_pixels[index + 2] as i32;
		let shadow_sum = shadow_pixels[index] as i32 + shadow_pixels[index + 1] as i32 + shadow_pixels[index + 2] as i32;
		if plain_sum - shadow_sum > 30 {
			shadow_count += 1;
		}
		if plain_sum > 200 {
			lit_count += 1;
		}
	}
	let center_offset = (60 * WIDTH + 80) * 4;
	let center_sum = shadow_pixels[center_offset] as i32 + shadow_pixels[center_offset + 1] as i32 + shadow_pixels[center_offset + 2] as i32;
	let plain_center_sum = plain_pixels[center_offset] as i32 + plain_pixels[center_offset + 1] as i32 + plain_pixels[center_offset + 2] as i32;
	let error = unsafe { gl.get_error() };
	println!("pointshadowrange 화소 수: shadow {}, lit {}, center {} -> {}", shadow_count, lit_count, plain_center_sum, center_sum);
	assert_eq!(error, 0, "시험 실패: GL 오류");
	assert!(lit_count > 1000, "시험 실패: 작은 점광이 바닥을 비춘다 (밝은 화소 {})", lit_count);
	assert!(shadow_count > 400, "시험 실패: range 0.0025 빛 둘레 0.0005 의 상자가 그림자를 드리운다 (그림자 화소 {})", shadow_count);
	assert!(plain_center_sum - center_sum > 30, "시험 실패: 상자 바로 아래 바닥 가운데가 그림자 ({} -> {})", plain_center_sum, center_sum);
	shadow_atlas.destroy(gl);
	renderer.destroy(gl);
	unsafe {
		gl.delete_framebuffer(framebuffer);
		gl.delete_texture(color_texture);
		gl.delete_renderbuffer(depth_renderbuffer);
	}
}
