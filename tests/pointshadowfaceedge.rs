//==============================================================================
//! 점광 그림자의 면 경계 시험. (원본 tests/graphics3d/pointshadowfaceedgechrome.test.mjs 와 같은 값, 같은 장면)
//! - 점광 (0, 2.4, 0) 바로 위 0.1 을 판(2.4 x 2.4)으로 막고, 그 위 y 3.2 의 천장을 아래에서 직교로 올려다본다. (240 x 240, 월드 2.4 x 2.4)
//!   천장은 다 그림자다. 위 면과 옆 면 넷이 만나는 네 줄(x, z 가 -0.8, 0.8)에서도 밝은 화소가 없어야 한다.
//!   (예전에는 노멀로 밀기 전의 자리로 면을 고르고 민 자리로 읽어, 면 끝의 점이 판 밖으로 나가 그림자 없음이 되었다)
//! - 판을 드리우지 않으면 천장이 밝은지도 본다. (아무것도 그리지 않은 화면끼리 견주지 않게)
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 그린다. GL 컨텍스트를 짓지 못하면 실패한다.
//! - 실행: cargo test --test pointshadowfaceedge
//==============================================================================
use vanilla::{create_box_geometry, Engine, EngineConfiguration, Matrix4, MeshBuilder, ShadowAtlas, ToonDrawOptions, ToonPartOptions, ToonPointLight, ToonRenderer, Vector3, DEFAULT_SHADOW_ATLAS_TILE_RESOLUTION};

const WIDTH: usize = 240;
const HEIGHT: usize = 240;

fn main() {
	let engine = Engine::new(EngineConfiguration::new());
	let graphic = engine.get_graphic().expect("GL 컨텍스트를 짓지 못함 (화면 서버)");
	let gl = graphic.get_gl();
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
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
	let mut ceiling_builder = MeshBuilder::new();
	ceiling_builder.add_part(&create_box_geometry(6.0, 0.02, 6.0), &Matrix4::create_translation(0.0, 3.21, 0.0), "#c0c0c0", part_options);
	let ceiling_mesh = renderer.create_mesh(gl, &ceiling_builder.read_arrays()).expect("천장");
	let mut blocker_builder = MeshBuilder::new();
	blocker_builder.add_part(&create_box_geometry(2.4, 0.01, 2.4), &Matrix4::create_translation(0.0, 2.5, 0.0), "#ffffff", part_options);
	let blocker_mesh = renderer.create_mesh(gl, &blocker_builder.read_arrays()).expect("판");
	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0), Vector3::create(0.0, 0.0, 1.0));
	let projection_matrix = Matrix4::create_orthographic(-1.2, 1.2, -1.2, 1.2, 0.1, 10.0);
	let mut shadow_atlas = ShadowAtlas::new(gl, 1024, DEFAULT_SHADOW_ATLAS_TILE_RESOLUTION).expect("그림자 아틀라스");
	renderer.set_light([0.0, -1.0, 0.0], [0.0, 0.0, 0.0], [0.15, 0.15, 0.15], [0.1, 0.1, 0.1]);
	renderer.set_point_lights(&[ToonPointLight { position: [0.0, 2.4, 0.0], color: [1.0, 1.0, 1.0], intensity: 1.0, range: 8.0, decay: 0.0, casts_shadow: true, ..ToonPointLight::default() }]);
	let mut render_scene = |renderer: &mut ToonRenderer, is_blocker_drawn: bool| -> Vec<i32> {
		shadow_atlas.update_lights(&renderer.get_light_set().read_shadow_light_sources());
		renderer.begin_shadow_atlas_pass(gl, &shadow_atlas);
		for tile_index in 0..shadow_atlas.get_tile_count() {
			renderer.set_shadow_atlas_tile(gl, &shadow_atlas, tile_index);
			if is_blocker_drawn {
				renderer.draw_mesh(gl, &blocker_mesh, &Matrix4::create_identity(), ToonDrawOptions::default());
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
		renderer.draw_mesh(gl, &ceiling_mesh, &Matrix4::create_identity(), ToonDrawOptions::default());
		renderer.end_frame(gl);
		let mut pixels = vec![0u8; WIDTH * HEIGHT * 4];
		unsafe {
			gl.read_pixels(0, 0, WIDTH as i32, HEIGHT as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
		}
		pixels.chunks_exact(4).map(|pixel| i32::from(pixel[0]) + i32::from(pixel[1]) + i32::from(pixel[2])).collect()
	};
	let plain_sum_list = render_scene(&mut renderer, false);
	let shadow_sum_list = render_scene(&mut renderer, true);
	let shadow_center_sum = shadow_sum_list[HEIGHT / 2 * WIDTH + WIDTH / 2];
	let lit_count = plain_sum_list.iter().filter(|sum| **sum - shadow_center_sum > 60).count();
	let leak_count = shadow_sum_list.iter().filter(|sum| **sum - shadow_center_sum > 10).count();
	let error = unsafe { gl.get_error() };
	println!("pointshadowfaceedge 화소 수: 판 없이 밝은 {}, 그림자 안에 새는 {}", lit_count, leak_count);
	assert_eq!(error, 0, "시험 실패: GL 오류");
	assert_eq!(lit_count, WIDTH * HEIGHT, "시험 실패: 판이 없으면 점광이 천장을 다 비춘다");
	assert_eq!(leak_count, 0, "시험 실패: 판에 가린 천장의 면 경계에 빛이 샌다");
	shadow_atlas.destroy(gl);
	renderer.destroy(gl);
	unsafe {
		gl.delete_framebuffer(framebuffer);
		gl.delete_texture(color_texture);
		gl.delete_renderbuffer(depth_renderbuffer);
	}
}
