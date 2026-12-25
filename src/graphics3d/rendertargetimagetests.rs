//==============================================================================
//! 렌더 타깃을 2D 그림으로 쓰기의 시험. (원본 tests/graphics3d/rendertargetimagechrome.test.mjs 와 같은 장면, 같은 기준, 창 없는 GL 컨텍스트)
//! - 64 x 64 판(색과 깊이 스텐실)에 Graphic 으로 그린다.
//! - 색 칸 넷(왼쪽 위 빨강, 오른쪽 위 초록, 왼쪽 아래 반투명 파랑, 오른쪽 아래 투명)을 32 x 16 타깃에 그려, 같은 픽셀의 보통 그림과 나란히 견준다.
//!   그대로, 전역 알파와 틴트, 섞기 셋, 둥근 자르기, 조각, 나인 슬라이스, 보통 그림과 섞은 묶음, 타일맵, 파티클은 화소가 모두 같고, 늘려 그린 것은 1 안에서 같다.
//! - 스프라이트(기하 캐시)는 타깃에 다시 그리면 새 내용, 같은 크기로 다시 지으면 새 텍스처, 지우면 아무것도 그리지 않는다. 그리는 사이에 타깃을 다시 그리면 앞 것은 앞 내용이다.
//! - 멀티샘플을 푼 흰 세모를 흰 바탕에 얹으면 가장자리에 검은 테가 없다.
//! - 색 0 ~ 255 와 알파 0 ~ 255 의 모든 짝을 구운 그림이 바이트까지 같다. (알파보다 밝은 색은 알파를 올린다) 실수 색 타깃은 0 ~ 1 로 잘라 읽는다.
//! - 투명도 층 안에서 타깃 크기를 바꾸고 그려도 층이 화면으로 새지 않는다.
//! - ToonView3D: 따르지 않으면 부모 투명도와 상관없이 화소가 같다. 따르면 알파 1 에서 화소가 같고, 알파 0.5 에서 바탕과 반씩 섞이며(소수 자리에 놓아도 윤곽이 같은 자리), 틴트가 걸린다.
//==============================================================================
use crate::base::color::Color;
use crate::base::matrix4::Matrix4;
use crate::base::rect::Rect;
use crate::base::vector2::Vector2;
use crate::core::glcontext::GlContext;
use crate::core::graphic::{BlendMode, Graphic};
use crate::core::image::Image;
use crate::core::node::nodetree::NodeTree;
use crate::core::shaderprogram::ShaderProgram;
use crate::effect::particlesystem::{ParticleRenderShape, ParticleSystem};
use crate::experimental::tilemap::{Tilemap, Tileset};
use crate::graphics3d::rendertarget::{RenderTarget, RenderTargetOptions};
use crate::graphics3d::toon::toonview3d::ToonView3D;
use crate::{create_sphere_geometry, MeshBuilder, NodeId, Pivot, ShadowImage, Sprite, ToonDrawOptions, ToonDrawQueue, ToonMesh, ToonPartOptions, Vector3};
use std::rc::Rc;

/// 판 한 변. (픽셀)
const SIZE: i32 = 64;
/// 바탕색. (원본 시험의 #406080)
const BACKGROUND: [u8; 3] = [64, 96, 128];
/// 색 칸 셋. (x, y, 너비, 높이, 왼쪽 위 원점, 색은 미리 곱한 알파 바이트, 나머지 칸은 투명)
const CELL_LIST: [([i32; 4], [u8; 4]); 3] = [([0, 0, 16, 8], [255, 0, 0, 255]), ([16, 0, 16, 8], [0, 255, 0, 255]), ([0, 8, 16, 8], [0, 0, 128, 128])];
/// 보통 그림과 견주는 장면 이름.
const SCENE_NAME_LIST: [&str; 11] = ["그대로", "전역 알파와 틴트", "섞기 lighter", "섞기 multiply", "섞기 overlay", "둥근 자르기", "조각", "나인 슬라이스", "묶음에 섞임", "타일맵", "파티클"];

//==============================================================================
/// 창 없는 컨텍스트에 Graphic 을 짓고 64 x 64 판을 묶는다. (못 지으면 None)
//==============================================================================
fn create_test_graphic() -> Option<Graphic> {
	let gl = crate::core::glstatecache::tests::create_surfaceless_context()?;
	let gl = Rc::try_unwrap(gl).ok()?;
	let mut graphic = Graphic::new(gl, false, crate::core::colorspace::ColorSpace::Gamma).ok()?;
	unsafe {
		let gl = graphic.get_gl();
		let texture = gl.create_texture().unwrap();
		gl.bind_texture(glow::TEXTURE_2D, Some(texture));
		gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, SIZE, SIZE, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
		let renderbuffer = gl.create_renderbuffer().unwrap();
		gl.bind_renderbuffer(glow::RENDERBUFFER, Some(renderbuffer));
		gl.renderbuffer_storage(glow::RENDERBUFFER, glow::DEPTH24_STENCIL8, SIZE, SIZE);
		let framebuffer = gl.create_framebuffer().unwrap();
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(texture), 0);
		gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::DEPTH_STENCIL_ATTACHMENT, glow::RENDERBUFFER, Some(renderbuffer));
		assert_eq!(gl.check_framebuffer_status(glow::FRAMEBUFFER), glow::FRAMEBUFFER_COMPLETE);
	}
	graphic.apply_settings(SIZE, SIZE);
	Some(graphic)
}

//==============================================================================
/// 바탕을 칠한 새 프레임에 그리고 화소를 읽는다. (위 줄부터 RGBA)
//==============================================================================
fn draw_frame(graphic: &mut Graphic, background: [u8; 3], draw_callback: impl FnOnce(&mut Graphic)) -> Vec<u8> {
	graphic.apply_settings(SIZE, SIZE);
	graphic.set_fill_color(Color::create_from_bytes(background[0], background[1], background[2], 255));
	graphic.draw_rect(Rect::create(0.0, 0.0, SIZE as f64, SIZE as f64));
	draw_callback(graphic);
	graphic.flush_batch();
	graphic.read_framebuffer_pixels().2
}

//==============================================================================
/// 화소의 RGB.
//==============================================================================
fn read_pixel(pixels: &[u8], x: usize, y: usize) -> [u8; 3] {
	let index = (y * SIZE as usize + x) * 4;
	[pixels[index], pixels[index + 1], pixels[index + 2]]
}

//==============================================================================
/// 두 화면의 가장 큰 값 차이.
//==============================================================================
fn read_maximum_difference(first: &[u8], second: &[u8]) -> u8 {
	assert_eq!(first.len(), second.len());
	first.iter().zip(second).map(|(first_value, second_value)| first_value.abs_diff(*second_value)).max().unwrap_or(0)
}

//==============================================================================
/// 두 색이 허용 오차 안에서 같은지.
//==============================================================================
fn is_near(first: [u8; 3], second: [u8; 3], tolerance: u8) -> bool {
	first.iter().zip(second).all(|(first_value, second_value)| first_value.abs_diff(second_value) <= tolerance)
}

//==============================================================================
/// 색 칸 셋을 가위로 칠한다. (타깃 높이 16)
//==============================================================================
fn draw_cells(gl: &GlContext) {
	for ([x, y, width, height], color) in CELL_LIST {
		unsafe {
			gl.enable(glow::SCISSOR_TEST);
			gl.scissor(x, 16 - y - height, width, height);
			gl.clear_color(color[0] as f32 / 255.0, color[1] as f32 / 255.0, color[2] as f32 / 255.0, color[3] as f32 / 255.0);
			gl.clear(glow::COLOR_BUFFER_BIT);
			gl.disable(glow::SCISSOR_TEST);
		}
	}
}

//==============================================================================
/// 타깃을 한 색으로 칠한다.
//==============================================================================
fn fill_target(graphic: &mut Graphic, render_target: &RenderTarget, color: [u8; 3]) {
	render_target.render(graphic, Some([color[0] as f32 / 255.0, color[1] as f32 / 255.0, color[2] as f32 / 255.0, 1.0]), |_gl| {});
}

//==============================================================================
/// 왼쪽 위를 (x, y) 에 둔 노드.
//==============================================================================
fn create_node(node_tree: &mut NodeTree, x: f64, y: f64, width: f64, height: f64) -> NodeId {
	let root_id = node_tree.get_root_id();
	let node_id = node_tree.create_child(root_id, "node");
	node_tree[node_id].set_pivot(Pivot::TOP_LEFT);
	node_tree[node_id].set_local_position_xy(x, y);
	node_tree[node_id].set_content_size_xy(width, height);
	node_id
}

//==============================================================================
/// 장면 하나를 받은 그림으로 그린다. (원본 시험의 sceneTable)
//==============================================================================
fn draw_scene(graphic: &mut Graphic, scene_name: &str, image: &Rc<Image>, plain_image: &Rc<Image>) {
	let position = Vector2::create(8.0, 8.0);
	let size = Vector2::create(32.0, 16.0);
	match scene_name {
		"그대로" => {
			graphic.draw_image(image, position, size);
		}
		"전역 알파와 틴트" => {
			graphic.set_global_alpha(0.6);
			graphic.set_image_tint_color(Some(Color::create(1.0, 1.0, 0.0, 0.5)));
			graphic.draw_image(image, position, size);
			graphic.set_image_tint_color(None);
			graphic.set_global_alpha(1.0);
		}
		"섞기 lighter" | "섞기 multiply" | "섞기 overlay" => {
			graphic.set_blend_mode(BlendMode::from_name(scene_name.trim_start_matches("섞기 ")).expect("blend mode"));
			graphic.draw_image(image, position, size);
			graphic.set_blend_mode(BlendMode::Normal);
		}
		"둥근 자르기" => {
			graphic.begin_clip_rect(Rect::create(10.0, 6.0, 24.0, 16.0), 6.0);
			graphic.draw_image(image, position, size);
			graphic.end_clip_rect();
		}
		"조각" => {
			graphic.draw_image_with_image_rect(image, position, Vector2::create(16.0, 8.0), Rect::create(8.0, 4.0, 16.0, 8.0));
		}
		"나인 슬라이스" => {
			graphic.draw_image_with_nine_slice(image, position, Vector2::create(48.0, 40.0), Rect::create(4.0, 4.0, 4.0, 4.0));
		}
		"묶음에 섞임" => {
			graphic.draw_image(plain_image, Vector2::create(0.0, 0.0), size);
			graphic.draw_image(image, Vector2::create(4.0, 4.0), size);
			graphic.draw_image(plain_image, Vector2::create(8.0, 8.0), size);
			graphic.draw_image(image, Vector2::create(12.0, 12.0), size);
		}
		"타일맵" => {
			let mut node_tree = NodeTree::new();
			let map_id = create_node(&mut node_tree, position.x, position.y, size.x, size.y);
			let tilemap = node_tree[map_id].add_component(Tilemap::new());
			tilemap.set_tile_size(8.0, 8.0);
			tilemap.add_tileset(Tileset::create_grid(image.clone(), 8.0, 8.0, 0.0, 0.0), 1);
			let layer = tilemap.create_layer("ground");
			for tile_index in 0..8 {
				layer.set_tile(tile_index % 4, tile_index / 4, tile_index as u32 + 1);
			}
			node_tree.draw_node(map_id, graphic);
		}
		"파티클" => {
			let mut node_tree = NodeTree::new();
			let particle_id = create_node(&mut node_tree, 24.0, 20.0, 0.0, 0.0);
			let particle_system = node_tree[particle_id].add_component(ParticleSystem::new());
			particle_system.set_random_seed(7);
			particle_system.set_world_space(false);
			particle_system.set_shape_radius(0.0);
			particle_system.set_start_speed(0.0, 0.0);
			particle_system.set_start_size(24.0, 24.0);
			particle_system.set_start_lifetime(1.0, 1.0);
			particle_system.set_render_shape(ParticleRenderShape::Image);
			particle_system.set_image(Some(image.clone()));
			particle_system.emit(1, None);
			node_tree.draw_node(particle_id, graphic);
		}
		_ => {
			panic!("모르는 장면 {}", scene_name);
		}
	}
}

//==============================================================================
/// 세모 하나를 섞기와 깊이 시험 없이 그린다.
//==============================================================================
fn draw_with_program(gl: &GlContext, program: &ShaderProgram, vertex_array: glow::VertexArray) {
	program.use_program(gl);
	unsafe {
		gl.bind_vertex_array(Some(vertex_array));
		gl.disable(glow::BLEND);
		gl.disable(glow::DEPTH_TEST);
		gl.draw_arrays(glow::TRIANGLES, 0, 3);
	}
}

//==============================================================================
/// 색 칸 넷의 보통 그림. (타깃에 그린 것과 같은 미리 곱한 픽셀)
//==============================================================================
fn create_plain_image() -> Rc<Image> {
	let mut pixels = vec![0u8; 32 * 16 * 4];
	for ([x, y, width, height], color) in CELL_LIST {
		for row in y..y + height {
			for column in x..x + width {
				let offset = ((row * 32 + column) * 4) as usize;
				pixels[offset..offset + 4].copy_from_slice(&color);
			}
		}
	}
	Image::create_from_premultiplied_pixels(32, 16, pixels)
}

//==============================================================================
/// 그림 방향과 색, 보통 그림과 같은 길, 스프라이트와 기하 캐시, 수명과 크기, 투명도 층.
//==============================================================================
#[test]
fn render_target_image_draws_like_plain_image() {
	let Some(mut graphic) = create_test_graphic() else {
		eprintln!("rendertargetimage: 창 없는 GL 컨텍스트를 짓지 못해 건너뜀");
		return;
	};
	let position = Vector2::create(8.0, 8.0);
	let size = Vector2::create(32.0, 16.0);
	let mut target = RenderTarget::new(graphic.get_gl(), 32, 16, true, None).expect("render target");
	target.render(&mut graphic, Some([0.0; 4]), draw_cells);
	let target_image = target.get_color_image(0).expect("color image");
	assert!(target_image.is_render_target_image() && Rc::ptr_eq(&target_image, &target.get_color_image(0).unwrap()), "살아 있는 그림은 늘 같은 객체다");
	assert_eq!((target_image.get_width(), target_image.get_height()), (32, 16));
	assert!(target.get_color_image(1).is_none(), "어태치먼트 밖은 None");
	let plain_image = create_plain_image();

	// 1. 그림 방향과 색.
	let clear_pixels = draw_frame(&mut graphic, BACKGROUND, |_graphic| {});
	let base_pixels = draw_frame(&mut graphic, BACKGROUND, |graphic| graphic.draw_image(&target_image, position, size));
	assert_eq!((read_pixel(&base_pixels, 10, 10), read_pixel(&base_pixels, 30, 10)), ([255, 0, 0], [0, 255, 0]), "위 줄이 위에 그려진다");
	assert!(is_near(read_pixel(&base_pixels, 10, 20), [32, 48, 192], 1), "반투명 칸은 바탕과 섞인다 {:?}", read_pixel(&base_pixels, 10, 20));
	assert_eq!(read_pixel(&base_pixels, 30, 20), BACKGROUND, "투명 칸은 바탕이 비친다");

	// 2. 보통 그림과 같은 길. (같은 그리기를 두 그림으로)
	for scene_name in SCENE_NAME_LIST {
		let plain_pixels = draw_frame(&mut graphic, BACKGROUND, |graphic| draw_scene(graphic, scene_name, &plain_image, &plain_image));
		let target_pixels = draw_frame(&mut graphic, BACKGROUND, |graphic| draw_scene(graphic, scene_name, &target_image, &plain_image));
		assert_eq!(read_maximum_difference(&plain_pixels, &target_pixels), 0, "{}: 보통 그림과 화소가 같다", scene_name);
		assert!(read_maximum_difference(&target_pixels, &clear_pixels) > 0, "{}: 그려졌다", scene_name);
	}
	let draw_scaled = |graphic: &mut Graphic, image: &Rc<Image>| {
		let image = image.clone();
		draw_frame(graphic, BACKGROUND, move |graphic| graphic.draw_image(&image, Vector2::create(3.0, 5.0), Vector2::create(55.0, 48.0)))
	};
	let (plain_scaled_pixels, target_scaled_pixels) = (draw_scaled(&mut graphic, &plain_image), draw_scaled(&mut graphic, &target_image));
	let scaled_difference = read_maximum_difference(&plain_scaled_pixels, &target_scaled_pixels);
	assert!(scaled_difference <= 1, "늘려 그리기: 보통 그림과 1 안에서 같다 {}", scaled_difference);
	graphic.set_image_smoothing_enabled(false);
	let (plain_point_pixels, target_point_pixels) = (draw_scaled(&mut graphic, &plain_image), draw_scaled(&mut graphic, &target_image));
	graphic.set_image_smoothing_enabled(true);
	assert_eq!(read_maximum_difference(&plain_point_pixels, &target_point_pixels), 0, "스무딩을 끄고 늘려 그리기: 보통 그림과 같다");
	assert!(read_maximum_difference(&target_point_pixels, &target_scaled_pixels) > 0, "스무딩을 끄면 거르기가 바뀐다");

	// 3. 스프라이트와 기하 캐시, 수명과 크기.
	let mut node_tree = NodeTree::new();
	let sprite_id = create_node(&mut node_tree, position.x, position.y, size.x, size.y);
	node_tree[sprite_id].add_component(Sprite::new()).set_image(Some(target_image.clone()));
	draw_frame(&mut graphic, BACKGROUND, |graphic| node_tree.draw_node(sprite_id, graphic));
	let cached_pixels = draw_frame(&mut graphic, BACKGROUND, |graphic| node_tree.draw_node(sprite_id, graphic));
	assert_eq!(read_maximum_difference(&cached_pixels, &base_pixels), 0, "스프라이트도 같은 화소");
	fill_target(&mut graphic, &target, [200, 100, 50]);
	let refilled_pixels = draw_frame(&mut graphic, BACKGROUND, |graphic| node_tree.draw_node(sprite_id, graphic));
	assert_eq!(read_pixel(&refilled_pixels, 30, 20), [200, 100, 50], "타깃에 다시 그리면 스프라이트도 새 내용");
	let order_pixels = draw_frame(&mut graphic, BACKGROUND, |graphic| {
		node_tree.draw_node(sprite_id, graphic);
		fill_target(graphic, &target, [10, 20, 30]);
		graphic.draw_image(&target_image, Vector2::create(8.0, 40.0), size);
	});
	assert_eq!((read_pixel(&order_pixels, 10, 10), read_pixel(&order_pixels, 10, 42)), ([200, 100, 50], [10, 20, 30]), "사이에 다시 그리면 앞 것은 앞 내용, 뒤 것은 새 내용");
	target.destroy(graphic.get_gl());
	assert_eq!((target_image.get_width(), target_image.get_height()), (0, 0), "지우면 크기 0");
	let destroyed_pixels = draw_frame(&mut graphic, BACKGROUND, |graphic| node_tree.draw_node(sprite_id, graphic));
	assert_eq!(read_pixel(&destroyed_pixels, 10, 10), BACKGROUND, "지운 타깃의 그림은 그리지 않는다");
	target.resize(graphic.get_gl(), 32, 16).expect("resize");
	fill_target(&mut graphic, &target, [120, 110, 100]);
	let rebuilt_pixels = draw_frame(&mut graphic, BACKGROUND, |graphic| node_tree.draw_node(sprite_id, graphic));
	assert_eq!(read_pixel(&rebuilt_pixels, 10, 10), [120, 110, 100], "지운 타깃을 다시 지으면 다시 그린다");
	// 앞의 텍스처 이름을 다시 받지 않게 사이에 텍스처를 하나 짓는다.
	target.destroy(graphic.get_gl());
	let _held_target = RenderTarget::new(graphic.get_gl(), 8, 8, false, None).expect("render target");
	target.resize(graphic.get_gl(), 32, 16).expect("resize");
	fill_target(&mut graphic, &target, [90, 80, 70]);
	let rebuilt_pixels = draw_frame(&mut graphic, BACKGROUND, |graphic| node_tree.draw_node(sprite_id, graphic));
	assert_eq!(read_pixel(&rebuilt_pixels, 10, 10), [90, 80, 70], "같은 크기로 다시 지으면 새 텍스처를 그린다");
	target.rebuild_with_sample_count(graphic.get_gl(), 32, 16, 4).expect("rebuild");
	fill_target(&mut graphic, &target, [70, 80, 90]);
	let multisample_pixels = draw_frame(&mut graphic, BACKGROUND, |graphic| node_tree.draw_node(sprite_id, graphic));
	assert_eq!(read_pixel(&multisample_pixels, 10, 10), [70, 80, 90], "표본 수를 바꿔 다시 지어도 살아 있는 그림이 따라간다");
	target.resize(graphic.get_gl(), 16, 16).expect("resize");
	assert_eq!((target_image.get_width(), target_image.get_height()), (16, 16), "크기를 바꾸면 그림 크기도 바뀐다");
	let mut shadow_image = ShadowImage::new();
	shadow_image.set_image(Some(target_image.clone()), None);
	assert!(shadow_image.get_image().is_none(), "ShadowImage 는 렌더 타깃 그림을 받지 않는다");

	// 6. 투명도 층 안에서 크기를 바꾸고 그리기.
	let layer_pixels = draw_frame(&mut graphic, BACKGROUND, |graphic| {
		graphic.set_global_alpha(0.5);
		graphic.begin_opacity_layer();
		target.resize(graphic.get_gl(), 24, 24).expect("resize");
		fill_target(graphic, &target, [255, 0, 0]);
		graphic.draw_image(&target_image, Vector2::create(0.0, 0.0), Vector2::create(24.0, 24.0));
		graphic.set_fill_color(Color::create(1.0, 1.0, 1.0, 1.0));
		graphic.draw_rect(Rect::create(32.0, 32.0, 16.0, 16.0));
		graphic.end_opacity_layer();
		graphic.set_global_alpha(1.0);
	});
	assert!(is_near(read_pixel(&layer_pixels, 10, 10), [160, 48, 64], 1) && is_near(read_pixel(&layer_pixels, 40, 40), [160, 176, 192], 1), "투명도 층 안에서 크기를 바꿔도 층에 그린다 {:?} {:?}", read_pixel(&layer_pixels, 10, 10), read_pixel(&layer_pixels, 40, 40));
	target.destroy(graphic.get_gl());
	assert_eq!(unsafe { graphic.get_gl().get_error() }, glow::NO_ERROR, "GL 오류가 없다");
}

//==============================================================================
/// 멀티샘플 가장자리의 미리 곱한 알파, 모든 색과 알파 짝의 굽기, 실수 색 읽기, bake_image.
//==============================================================================
#[test]
fn baked_image_matches_render_target_pixels() {
	let Some(mut graphic) = create_test_graphic() else {
		eprintln!("rendertargetimage: 창 없는 GL 컨텍스트를 짓지 못해 건너뜀");
		return;
	};
	let vertex_array = unsafe { graphic.get_gl().create_vertex_array().unwrap() };

	// 4. 멀티샘플 가장자리. (흰 세모를 흰 바탕에)
	let triangle_program = ShaderProgram::new(
		graphic.get_gl(),
		"#version 300 es\nvoid main() {\n\tvec2 corners[3] = vec2[3](vec2(-0.9, -0.8), vec2(0.8, -0.3), vec2(-0.2, 0.9));\n\tgl_Position = vec4(corners[gl_VertexID], 0.0, 1.0);\n}\n",
		"#version 300 es\nprecision highp float;\nout vec4 outputColor;\nvoid main() {\n\toutputColor = vec4(1.0);\n}\n",
	)
	.expect("triangle program");
	let mut multisample_target = RenderTarget::new(graphic.get_gl(), 32, 32, true, Some(RenderTargetOptions { sample_count: 4, ..RenderTargetOptions::default() })).expect("multisample target");
	multisample_target.render(&mut graphic, Some([0.0; 4]), |gl| draw_with_program(gl, &triangle_program, vertex_array));
	let (_width, _height, triangle_pixels) = multisample_target.read_pixels(graphic.get_gl(), 0);
	let edge_pixel_count = triangle_pixels.chunks_exact(4).filter(|pixel| pixel[3] > 0 && pixel[3] < 255).count();
	assert!(edge_pixel_count > 10 && triangle_pixels.chunks_exact(4).all(|pixel| pixel[0] == pixel[3]), "푼 가장자리는 미리 곱한 알파다 {}", edge_pixel_count);
	let triangle_image = multisample_target.get_color_image(0).expect("color image");
	let white_pixels = draw_frame(&mut graphic, [255, 255, 255], |graphic| graphic.draw_image(&triangle_image, Vector2::create(16.0, 16.0), Vector2::create(32.0, 32.0)));
	assert!(white_pixels.iter().all(|value| *value >= 254), "흰 바탕에 얹은 흰 세모에 검은 테가 없다");
	multisample_target.destroy(graphic.get_gl());

	// 5. 굽기. (색 0 ~ 255 와 알파 0 ~ 255 의 모든 짝)
	let pair_program = ShaderProgram::new(
		graphic.get_gl(),
		"#version 300 es\nvoid main() {\n\tgl_Position = vec4(vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2)) * 2.0 - 1.0, 0.0, 1.0);\n}\n",
		"#version 300 es\nprecision highp float;\nout vec4 outputColor;\nvoid main() {\n\tvec2 cell = floor(gl_FragCoord.xy);\n\toutputColor = vec4(cell.x, 255.0 - cell.x, 0.0, cell.y) / 255.0;\n}\n",
	)
	.expect("pair program");
	let mut pair_target = RenderTarget::new(graphic.get_gl(), 256, 256, false, None).expect("pair target");
	pair_target.render(&mut graphic, Some([0.0; 4]), |gl| draw_with_program(gl, &pair_program, vertex_array));
	let (width, height, pair_pixels) = pair_target.read_pixels(graphic.get_gl(), 0);
	assert_eq!((width, height), (256, 256));
	let pair_image = pair_target.read_image(graphic.get_gl(), 0).expect("pair image");
	assert!(!pair_image.is_render_target_image());
	let baked_pixels = pair_image.get_pixels().to_vec();
	for y in 0..256usize {
		for x in 0..256usize {
			let offset = (y * 256 + x) * 4;
			let (red, green, alpha) = (x as u8, 255 - x as u8, 255 - y as u8);
			assert_eq!(pair_pixels[offset..offset + 4], [red, green, 0, alpha], "read_pixels 는 그린 바이트를 위 줄부터 준다 {} {}", x, y);
			assert_eq!(baked_pixels[offset..offset + 4], [red, green, 0, alpha.max(red).max(green)], "구운 그림은 바이트까지 같다 {} {}", x, y);
		}
	}
	pair_target.destroy(graphic.get_gl());
	let mut float_target = RenderTarget::new(graphic.get_gl(), 2, 2, false, Some(RenderTargetOptions { use_float_color: true, ..RenderTargetOptions::default() })).expect("float target");
	float_target.render(&mut graphic, Some([0.5, 1.5, -1.0, 0.25]), |_gl| {});
	assert_eq!(float_target.read_pixels(graphic.get_gl(), 0).2[0..4], [128, 255, 0, 64], "실수 색은 0 ~ 1 로 잘라 읽는다");
	assert!(float_target.read_image(graphic.get_gl(), 1).is_none(), "없는 어태치먼트는 None");
	float_target.destroy(graphic.get_gl());
	assert!(float_target.read_image(graphic.get_gl(), 0).is_none(), "지운 타깃은 None");
	assert!(float_target.render(&mut graphic, None, |_gl| {}).is_none(), "지운 타깃에는 그리지 않는다");

	let position = Vector2::create(8.0, 8.0);
	let size = Vector2::create(32.0, 16.0);
	let previous_framebuffer = graphic.get_current_framebuffer();
	let mut viewport = [0i32; 4];
	let baked_image = RenderTarget::bake_image(&mut graphic, 32, 16, None, |gl| {
		unsafe {
			crate::core::glstatecache::get_parameter_i32_slice(gl, glow::VIEWPORT, &mut viewport);
		}
		draw_cells(gl);
	})
	.expect("baked image");
	assert_eq!((viewport, graphic.get_current_framebuffer()), ([0, 0, 32, 16], previous_framebuffer), "bake_image 는 뷰포트를 그림에 맞추고 앞의 프레임버퍼로 돌린다");
	let plain_image = create_plain_image();
	let plain_pixels = draw_frame(&mut graphic, BACKGROUND, |graphic| graphic.draw_image(&plain_image, position, size));
	let baked_pixels = draw_frame(&mut graphic, BACKGROUND, |graphic| graphic.draw_image(&baked_image, position, size));
	assert_eq!(read_maximum_difference(&plain_pixels, &baked_pixels), 0, "구운 그림은 살아 있는 그림과 화소가 같다");
	assert_eq!(unsafe { graphic.get_gl().get_error() }, glow::NO_ERROR, "GL 오류가 없다");
}

//==============================================================================
/// ToonView3D 의 전역 알파와 틴트.
//==============================================================================
#[test]
fn toon_view_follows_alpha_and_tint() {
	let Some(mut graphic) = create_test_graphic() else {
		eprintln!("rendertargetimage: 창 없는 GL 컨텍스트를 짓지 못해 건너뜀");
		return;
	};
	let mut node_tree = NodeTree::new();
	let view_id = create_node(&mut node_tree, 8.25, 4.5, 44.0, 48.0);
	let view = node_tree[view_id].add_component(ToonView3D::new());
	view.get_camera_mut().set_perspective(0.8, 0.1, 100.0);
	view.get_camera_mut().look_at(Vector3::create(0.0, 0.0, 3.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	let mut builder = MeshBuilder::new();
	builder.add_part(&create_sphere_geometry(0.8, 32, 20, std::f64::consts::PI), &Matrix4::create_identity(), "#f0b080", ToonPartOptions::default());
	let arrays = builder.read_arrays();
	let mut mesh: Option<ToonMesh> = None;
	view.set_draw_callback(Some(Box::new(move |renderer, camera, _screen_rect, gl, _output| {
		if mesh.is_none() {
			mesh = renderer.create_mesh(gl, &arrays);
		}
		if let Some(mesh) = mesh.as_ref() {
			let mut queue = ToonDrawQueue::new();
			queue.add_mesh(mesh, &Matrix4::create_identity(), ToonDrawOptions::default());
			queue.draw(gl, renderer, camera);
		}
	})));
	let draw_view = |graphic: &mut Graphic, node_tree: &mut NodeTree, opacity: f64, tint_color: Option<Color>| {
		node_tree[view_id].set_local_opacity(opacity);
		draw_frame(graphic, BACKGROUND, |graphic| {
			graphic.set_image_tint_color(tint_color);
			node_tree.draw_node(view_id, graphic);
			graphic.set_image_tint_color(None);
		})
	};
	let empty_pixels = draw_frame(&mut graphic, BACKGROUND, |_graphic| {});
	assert!(!node_tree[view_id].get_component::<ToonView3D>().unwrap().is_alpha_and_tint_following(), "처음에는 따르지 않는다");
	let view_pixels = draw_view(&mut graphic, &mut node_tree, 1.0, None);
	assert_ne!(read_pixel(&view_pixels, 30, 28), BACKGROUND, "공이 그려진다");
	assert_eq!(read_maximum_difference(&draw_view(&mut graphic, &mut node_tree, 0.5, None), &view_pixels), 0, "따르지 않으면 투명도와 상관없이 화소가 같다");
	node_tree[view_id].get_component_mut::<ToonView3D>().unwrap().set_alpha_and_tint_following(true);
	assert_eq!(read_maximum_difference(&draw_view(&mut graphic, &mut node_tree, 1.0, None), &view_pixels), 0, "따라도 알파 1 에서는 화소가 같다");
	let half_pixels = draw_view(&mut graphic, &mut node_tree, 0.5, None);
	// 판의 크기가 화면과 달라 정점 자리의 반올림이 갈린다. 음영 경계의 몇 화소만 조금 다르고, 윤곽이 어긋나면 차이가 수십이다.
	let half_difference_list: Vec<f64> = (0..half_pixels.len()).map(|index| (half_pixels[index] as f64 - (view_pixels[index] as f64 + empty_pixels[index] as f64) * 0.5).abs()).collect();
	let half_difference = half_difference_list.iter().copied().fold(0.0, f64::max);
	let half_different_count = half_difference_list.iter().filter(|difference| **difference > 1.0).count();
	assert!(half_difference <= 8.0 && half_different_count <= 40, "알파 0.5 는 바탕과 반씩 섞이고 윤곽이 같은 자리다 {} {}", half_difference, half_different_count);
	assert_eq!(read_maximum_difference(&draw_view(&mut graphic, &mut node_tree, 0.0, None), &empty_pixels), 0, "알파 0 은 그리지 않는다");
	let tint_pixels = draw_view(&mut graphic, &mut node_tree, 1.0, Some(Color::create(1.0, 0.0, 1.0, 1.0)));
	for y in 0..SIZE as usize {
		for x in 0..SIZE as usize {
			let expected = if read_pixel(&view_pixels, x, y) == BACKGROUND {
				BACKGROUND
			}
			else {
				[255, 0, 255]
			};
			assert_eq!(read_pixel(&tint_pixels, x, y), expected, "틴트는 3D 의 실루엣 안쪽만 덮는다 {} {}", x, y);
		}
	}
	node_tree[view_id].get_component_mut::<ToonView3D>().unwrap().set_render_scale(0.5);
	let scaled_half_pixels = draw_view(&mut graphic, &mut node_tree, 0.5, None);
	node_tree[view_id].get_component_mut::<ToonView3D>().unwrap().set_alpha_and_tint_following(false);
	let scaled_pixels = draw_view(&mut graphic, &mut node_tree, 0.5, None);
	let (scaled_color, empty_color) = (read_pixel(&scaled_pixels, 30, 28), read_pixel(&empty_pixels, 30, 28));
	let mixed_color = [0, 1, 2].map(|channel| ((scaled_color[channel] as u32 + empty_color[channel] as u32) / 2) as u8);
	assert!(is_near(read_pixel(&scaled_half_pixels, 30, 28), mixed_color, 1), "렌더 스케일 0.5 에서도 알파가 걸린다 {:?}", read_pixel(&scaled_half_pixels, 30, 28));
	assert_eq!(unsafe { graphic.get_gl().get_error() }, glow::NO_ERROR, "GL 오류가 없다");
}
