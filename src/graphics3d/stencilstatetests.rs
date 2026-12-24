//==============================================================================
//! 3D 스텐실과 2D 스텐실 자르기를 같이 쓰는 시험. (원본 tests/graphics3d/stencilstatechrome.test.mjs 의 1 과 16 과 같은 장면, 같은 기준, 창 없는 GL 컨텍스트)
//! - 처음 값인 그리기는 스텐실 함수를 하나도 부르지 않는다. (상태 캐시가 스텐실 함수를 모르는 채로 남는다)
//! - 스텐실이 없는 판과 2D 스텐실 자르기 안의 그리기는 저마다 알린다.
//! - 스킨 모형 렌더러도 처음 값인 재질이면 스텐실 함수를 부르지 않고, 스텐실이 없는 판이면 한 번 알리고, 그린 뒤 부르는 쪽의 깊이와 스텐실 상태로 돌린다.
//! - 3D 뒤의 2D 스텐실 자르기는 3D 가 쓴 값에 걸리지 않고, 다음 3D 도 앞 3D 의 스텐실을 보지 않는다.
//! - 2D 스텐실 자르기 안의 3D 는 자르기만 받고 자르기를 깨지 않는다. 판(RenderTarget, PostProcessStack)에 그리면 제 스텐실을 쓴다. ToonView3D 는 켜면 스스로 판에 그린다.
//! - 화면은 스텐실이 붙은 프레임버퍼와 엔진 화면 판(멀티샘플 4) 둘이다.
//==============================================================================
use crate::base::matrix4::Matrix4;
use crate::base::rect::Rect;
use crate::base::vector2::Vector2;
use crate::core::glstatecache;
use crate::core::graphic::Graphic;
use crate::core::node::nodetree::NodeTree;
use crate::core::qualitysettings::ScreenMsaaPath;
use crate::graphics3d::postprocessstack::{PostProcessStack, PostProcessStackOptions};
use crate::graphics3d::rendertarget::{RenderTarget, RenderTargetOptions};
use crate::graphics3d::stencilstate::{CompareFunction, StencilOperation, StencilState};
use crate::graphics3d::toon::toonview3d::ToonView3D;
use crate::{Color, ColorSpace, GlContext, MeshBuilder, Pivot, ToonDrawOptions, ToonMesh, ToonRenderer, ToonRendererOptions, Vector3};
use crate::{LitMaterial, LitMaterialOptions, SkinnedModel, SkinnedModelRenderer};
use std::rc::Rc;

#[path = "../../tests/plateglb/mod.rs"]
mod plateglb;

const WIDTH: i32 = 320;
const HEIGHT: i32 = 240;

//==============================================================================
/// 창 없는 컨텍스트에 Graphic 을 짓는다. (엔진 화면 판 길이거나 스텐실이 붙은 프레임버퍼, 못 지으면 None)
//==============================================================================
fn create_test_graphic(is_engine_path: bool) -> Option<Graphic> {
	let gl = glstatecache::tests::create_surfaceless_context()?;
	let gl = Rc::try_unwrap(gl).ok()?;
	let mut graphic = Graphic::new(gl, false, ColorSpace::Gamma).ok()?;
	if is_engine_path {
		graphic.set_screen_msaa_path(ScreenMsaaPath::Engine);
		graphic.set_screen_sample_count(4);
		return Some(graphic);
	}
	unsafe {
		let gl = graphic.get_gl();
		let texture = gl.create_texture().unwrap();
		gl.bind_texture(glow::TEXTURE_2D, Some(texture));
		gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, WIDTH, HEIGHT, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
		let renderbuffer = gl.create_renderbuffer().unwrap();
		gl.bind_renderbuffer(glow::RENDERBUFFER, Some(renderbuffer));
		gl.renderbuffer_storage(glow::RENDERBUFFER, glow::DEPTH24_STENCIL8, WIDTH, HEIGHT);
		let framebuffer = gl.create_framebuffer().unwrap();
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(texture), 0);
		gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::DEPTH_STENCIL_ATTACHMENT, glow::RENDERBUFFER, Some(renderbuffer));
		assert_eq!(gl.check_framebuffer_status(glow::FRAMEBUFFER), glow::FRAMEBUFFER_COMPLETE);
	}
	Some(graphic)
}

/// 3D 를 그릴 것. (렌더러와 1 x 1 흰 판, 직교 보기, 월드 1 이 80 화소)
struct Scene {
	renderer: ToonRenderer,
	plate: ToonMesh,
	view_matrix: Matrix4,
	projection_matrix: Matrix4,
}

impl Scene {
	//==============================================================================
	/// 렌더러와 판 짓기.
	//==============================================================================
	fn new(gl: &GlContext) -> Scene {
		let mut renderer = ToonRenderer::new_with_options(gl, ToonRendererOptions { color_space: ColorSpace::Gamma }).expect("툰 렌더러");
		renderer.set_async_program_build(false);
		let mut builder = MeshBuilder::new();
		builder.add_triangles(&[-0.5, -0.5, 0.0, 0.5, -0.5, 0.0, 0.5, 0.5, 0.0, -0.5, 0.5, 0.0], &[0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0], &[0, 1, 2, 0, 2, 3], &Matrix4::create_identity(), [1.0; 3], 0.0, true, None, None);
		let plate = renderer.create_mesh(gl, &builder.read_arrays()).expect("판");
		Scene {
			renderer,
			plate,
			view_matrix: Matrix4::create_look_at(Vector3::create(0.0, 0.0, 10.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0)),
			projection_matrix: Matrix4::create_orthographic(-2.0, 2.0, -1.5, 1.5, 0.1, 20.0),
		}
	}

	//==============================================================================
	/// 가운데에 놓은 판들 그리기. (너비, 높이, 색, 스텐실)
	//==============================================================================
	fn draw(&mut self, gl: &GlContext, draw_list: &[(f64, f64, [f64; 4], Option<StencilState>)]) {
		self.renderer.begin_frame_with_matrices(gl, &self.view_matrix, &self.projection_matrix);
		for (width, height, tint_color, stencil_state) in draw_list {
			let options = ToonDrawOptions { has_outline: false, tint_color: *tint_color, stencil_state: *stencil_state, ..ToonDrawOptions::default() };
			self.renderer.draw_mesh(gl, &self.plate, &Matrix4::create_scale(*width, *height, 1.0), options);
		}
		self.renderer.end_frame(gl);
	}
}

const RED: [f64; 4] = [1.0, 0.0, 0.0, 1.0];
const GREEN: [f64; 4] = [0.0, 1.0, 0.0, 1.0];

//==============================================================================
/// 기준값을 남기는 스텐실.
//==============================================================================
fn replace_stencil(reference: u8) -> Option<StencilState> {
	Some(StencilState { reference, pass_operation: StencilOperation::Replace, ..StencilState::default() })
}

//==============================================================================
/// 기준값이 아닌 자리만 지나는 스텐실.
//==============================================================================
fn not_equal_stencil(reference: u8) -> Option<StencilState> {
	Some(StencilState { reference, compare: CompareFunction::NotEqual, ..StencilState::default() })
}

//==============================================================================
/// 바탕을 칠한 새 프레임에 그리고 화소를 읽는다. (위 줄부터 RGBA)
//==============================================================================
fn draw_frame(graphic: &mut Graphic, draw_callback: impl FnOnce(&mut Graphic)) -> Vec<u8> {
	if graphic.get_screen_msaa_path() == ScreenMsaaPath::Engine {
		graphic.begin_screen_frame(WIDTH, HEIGHT);
	}
	graphic.apply_settings(WIDTH, HEIGHT);
	graphic.set_fill_color(Color::create_from_bytes(32, 64, 96, 255));
	graphic.draw_rect(Rect::create(0.0, 0.0, WIDTH as f64, HEIGHT as f64));
	draw_callback(graphic);
	graphic.flush_batch();
	graphic.read_framebuffer_pixels().2
}

//==============================================================================
/// 화소 견주기. (왼쪽 위 원점, 채널마다 1 까지 봐준다)
//==============================================================================
fn check_point(pixels: &[u8], x: usize, y: usize, expected: [u8; 3], message: &str) {
	let index = (y * WIDTH as usize + x) * 4;
	let found = &pixels[index..index + 3];
	assert!(found.iter().zip(expected).all(|(value, expected_value)| value.abs_diff(expected_value) <= 1), "{}: {:?} (기대 {:?})", message, found, expected);
}

//==============================================================================
/// 다른 화소 수.
//==============================================================================
fn count_difference(first: &[u8], second: &[u8]) -> usize {
	first.chunks(4).zip(second.chunks(4)).filter(|(left, right)| left[0..3] != right[0..3]).count()
}

//==============================================================================
/// 처음 값인 그리기는 스텐실 함수를 부르지 않고, 스텐실이 없는 판은 한 번 알리는지.
//==============================================================================
#[test]
fn default_draw_does_not_touch_stencil() {
	let Some(gl) = glstatecache::tests::create_surfaceless_context() else {
		return;
	};
	let state_cache = glstatecache::attach(&gl);
	state_cache.reset();
	let gl = GlContext::from_context(&gl);
	let mut scene = Scene::new(gl);
	let target = RenderTarget::new(gl, WIDTH, HEIGHT, true, None).expect("렌더 타겟");
	target.bind(gl);
	scene.draw(gl, &[(1.0, 1.0, RED, None), (1.0, 1.0, RED, Some(StencilState::default()))]);
	assert!(!glstatecache::is_capability_set(gl, glow::STENCIL_TEST, true) && !glstatecache::is_capability_set(gl, glow::STENCIL_TEST, false), "처음 값은 스텐실 시험을 켜거나 끄지 않는다");
	assert!(!glstatecache::is_stencil_known(gl), "처음 값은 스텐실 함수, 연산, 마스크를 부르지 않는다");
	assert_eq!(scene.renderer.get_stencil_warning_counts(), (0, 0));
	scene.draw(gl, &[(1.0, 1.0, RED, replace_stencil(1)), (1.0, 1.0, RED, replace_stencil(1))]);
	assert_eq!(scene.renderer.get_stencil_warning_counts(), (1, 0), "스텐실이 없는 판은 알린다");
	assert!(!glstatecache::is_stencil_known(gl), "스텐실이 없는 판에는 스텐실을 걸지 않는다");
	let stencil_target = RenderTarget::new(gl, WIDTH, HEIGHT, true, Some(RenderTargetOptions { use_stencil: true, ..RenderTargetOptions::default() })).expect("렌더 타겟");
	stencil_target.bind(gl);
	scene.draw(gl, &[(1.0, 1.0, RED, replace_stencil(1))]);
	assert!(glstatecache::is_stencil_known(gl) && glstatecache::is_stencil_mask(gl, 0xFF) && glstatecache::is_capability_set(gl, glow::STENCIL_TEST, false));
	unsafe {
		assert_eq!(gl.get_error(), glow::NO_ERROR);
	}
}

//==============================================================================
/// 스킨 모형 렌더러가 처음 값인 재질이면 스텐실 함수를 부르지 않고, 스텐실이 없는 판이면 한 번 알리고, 그린 뒤 부르는 쪽의 상태로 돌리는지.
//==============================================================================
#[test]
fn skinned_model_draw_follows_material_render_state() {
	let Some(gl) = glstatecache::tests::create_surfaceless_context() else {
		return;
	};
	let state_cache = glstatecache::attach(&gl);
	state_cache.reset();
	let gl = GlContext::from_context(&gl);
	let renderer = SkinnedModelRenderer::new(gl, None, None).expect("스킨 모형 렌더러");
	let mut model = SkinnedModel::load_from_bytes(gl, &plateglb::build_plate_glb(&[[-1.0, -1.0, 1.0, 1.0, 0.0]]), &renderer).expect("네모 모형");
	let material = Rc::new(LitMaterial::new_with_options(LitMaterialOptions::default()));
	model.set_material(0, material.clone()).expect("재질 걸기");
	model.update(0.0);
	let identity_elements = Matrix4::create_identity().elements;
	let target = RenderTarget::new(gl, WIDTH, HEIGHT, true, None).expect("렌더 타겟");
	target.bind(gl);
	renderer.draw(gl, &mut model, &identity_elements, &identity_elements, 0.0, 0.0, 1.0);
	assert!(!glstatecache::is_stencil_known(gl) && !glstatecache::is_capability_set(gl, glow::STENCIL_TEST, true) && !glstatecache::is_capability_set(gl, glow::STENCIL_TEST, false), "처음 값인 재질은 스텐실을 건드리지 않는다");
	assert_eq!(renderer.get_stencil_warning_counts(), (0, 0));
	material.get_material_base().set_stencil_state(replace_stencil(1));
	material.get_material_base().set_depth_compare(CompareFunction::Greater);
	material.get_material_base().set_depth_write(false);
	for _ in 0..2 {
		renderer.draw(gl, &mut model, &identity_elements, &identity_elements, 0.0, 0.0, 1.0);
	}
	assert_eq!(renderer.get_stencil_warning_counts(), (1, 0), "스텐실이 없는 판은 알린다");
	let stencil_target = RenderTarget::new(gl, WIDTH, HEIGHT, true, Some(RenderTargetOptions { use_stencil: true, ..RenderTargetOptions::default() })).expect("렌더 타겟");
	stencil_target.bind(gl);
	unsafe {
		gl.depth_func(glow::LESS);
		gl.stencil_func(glow::GREATER, 9, 0x3F);
		gl.stencil_op(glow::INCR, glow::DECR, glow::INVERT);
		gl.stencil_mask(0x0F);
	}
	renderer.draw(gl, &mut model, &identity_elements, &identity_elements, 0.0, 0.0, 1.0);
	assert!(glstatecache::is_stencil_function(gl, glow::GREATER, 9, 0x3F) && glstatecache::is_stencil_operation(gl, glow::INCR, glow::DECR, glow::INVERT) && glstatecache::is_stencil_mask(gl, 0x0F), "그린 뒤 부르는 쪽의 스텐실로 돌린다");
	unsafe {
		assert!(gl.get_parameter_i32(glow::DEPTH_FUNC) as u32 == glow::LESS && gl.get_parameter_bool(glow::DEPTH_WRITEMASK) && !gl.is_enabled(glow::STENCIL_TEST), "그린 뒤 부르는 쪽의 깊이 상태로 돌린다");
		assert_eq!(gl.get_error(), glow::NO_ERROR);
	}
}

//==============================================================================
/// 3D 스텐실과 2D 스텐실 자르기가 부딪히지 않는지. (스텐실이 붙은 프레임버퍼와 엔진 화면 판)
//==============================================================================
#[test]
fn stencil_draw_does_not_break_two_dimensional_clip() {
	for is_engine_path in [false, true] {
		let Some(mut graphic) = create_test_graphic(is_engine_path) else {
			return;
		};
		let graphic = &mut graphic;
		let mut scene = Scene::new(graphic.get_gl());
		let name = if is_engine_path { "엔진 화면 판" } else { "프레임버퍼" };
		let white = Color::create_from_bytes(255, 255, 255, 255);
		let clip_rect = Rect::create(100.0, 60.0, 120.0, 120.0);

		// 3D 뒤의 2D 둥근 자르기.
		let mut draw_then_clip = |graphic: &mut Graphic, stencil_state: Option<StencilState>| {
			draw_frame(graphic, |graphic| {
				graphic.run_external_pass(true, |gl| scene.draw(gl, &[(1.0, 1.0, RED, stencil_state)]));
				graphic.begin_clip_rect(clip_rect, 24.0);
				graphic.set_fill_color(white);
				graphic.draw_rect(Rect::create(80.0, 40.0, 160.0, 100.0));
				graphic.end_clip_rect();
			})
		};
		let plain_pixels = draw_then_clip(graphic, None);
		let stencil_pixels = draw_then_clip(graphic, replace_stencil(51));
		assert_eq!(count_difference(&plain_pixels, &stencil_pixels), 0, "{} 3D 스텐실 뒤의 2D 자르기가 그대로", name);
		check_point(&stencil_pixels, 160, 100, [255, 255, 255], "자르기 안의 2D");
		check_point(&stencil_pixels, 60, 50, [32, 64, 96], "자르기 밖의 바탕");
		check_point(&stencil_pixels, 160, 150, [255, 0, 0], "2D 가 덮지 않은 3D");

		// 두 번째 3D 는 앞 3D 의 스텐실을 보지 않는다. (깊이를 비울 때 같이 비운다)
		let second_pixels = draw_frame(graphic, |graphic| {
			graphic.run_external_pass(true, |gl| scene.draw(gl, &[(1.0, 1.0, RED, replace_stencil(51))]));
			graphic.run_external_pass(true, |gl| scene.draw(gl, &[(2.0, 2.0, GREEN, not_equal_stencil(51))]));
		});
		check_point(&second_pixels, 160, 120, [0, 255, 0], "두 번째 3D 는 앞 3D 의 스텐실을 보지 않음");
		check_point(&second_pixels, 95, 120, [0, 255, 0], "두 번째 3D 의 나머지");
		assert_eq!(scene.renderer.get_stencil_warning_counts(), (0, 0), "{} 화면에는 스텐실이 있다", name);

		// 2D 스텐실 자르기 안의 3D. (화면에 바로 그리면 스텐실 없이 자르기만)
		let draw_inside_clip = |graphic: &mut Graphic, callback: &mut dyn FnMut(&mut Graphic)| {
			draw_frame(graphic, |graphic| {
				graphic.begin_clip_rect(clip_rect, 24.0);
				assert!(graphic.is_clipped());
				callback(graphic);
				graphic.set_fill_color(white);
				graphic.draw_rect(Rect::create(80.0, 160.0, 160.0, 60.0));
				graphic.end_clip_rect();
				assert!(!graphic.is_clipped());
			})
		};
		let clipped_plain = draw_inside_clip(graphic, &mut |graphic| graphic.run_external_pass(true, |gl| scene.draw(gl, &[(4.0, 3.0, RED, None)])));
		let clipped_stencil = draw_inside_clip(graphic, &mut |graphic| graphic.run_external_pass(true, |gl| scene.draw(gl, &[(4.0, 3.0, RED, replace_stencil(51))])));
		assert_eq!(count_difference(&clipped_plain, &clipped_stencil), 0, "{} 2D 스텐실 자르기 안의 3D 는 자르기만 받음", name);
		assert_eq!(scene.renderer.get_stencil_warning_counts(), (0, 1), "{} 2D 스텐실 자르기 안의 그리기는 알린다", name);

		// 판에 그리면 스텐실까지.
		let inner_list = [(0.5, 4.0, RED, replace_stencil(51)), (4.0, 3.0, GREEN, not_equal_stencil(51))];
		let check_inner = |pixels: &[u8], message: &str| {
			check_point(pixels, 160, 100, [255, 0, 0], message);
			check_point(pixels, 120, 100, [0, 255, 0], message);
			check_point(pixels, 60, 100, [32, 64, 96], message);
			check_point(pixels, 160, 170, [255, 255, 255], message);
			check_point(pixels, 102, 62, [32, 64, 96], message);
		};
		let target = RenderTarget::new(graphic.get_gl(), WIDTH, HEIGHT, true, Some(RenderTargetOptions { use_stencil: true, ..RenderTargetOptions::default() })).expect("렌더 타겟");
		let clipped_target = draw_inside_clip(graphic, &mut |graphic| {
			target.render(graphic, Some([0.0; 4]), |gl| scene.draw(gl, &inner_list));
			graphic.draw_image(&target.get_color_image(0).expect("그림"), Vector2::create(0.0, 0.0), Vector2::create(WIDTH as f64, HEIGHT as f64));
		});
		check_inner(&clipped_target, "자르기 안의 렌더 타겟");
		let mut post_process = PostProcessStack::new_with_options(graphic.get_gl(), WIDTH, HEIGHT, PostProcessStackOptions { use_float_color: false, use_stencil: true, color_space: ColorSpace::Gamma, ..PostProcessStackOptions::default() }).expect("후처리");
		post_process.set_bloom(false, 0.0, 1.0, 2.0);
		for is_after_pass in [false, true] {
			let clipped_stack = draw_inside_clip(graphic, &mut |graphic| {
				graphic.run_external_pass(true, |gl| {
					let framebuffer = crate::graphics3d::read_framebuffer_binding(gl);
					post_process.begin(gl, [0.0; 3]);
					scene.draw(gl, &inner_list);
					if is_after_pass {
						post_process.add_after_post_process_pass(|_, _| {});
					}
					post_process.end(gl, framebuffer, [0, 0, WIDTH, HEIGHT]);
				})
			});
			check_inner(&clipped_stack, "자르기 안의 후처리");
		}
		assert_eq!(scene.renderer.get_stencil_warning_counts(), (0, 1));

		// ToonView3D 는 켜면 자르기 안에서 스스로 판에 그린다.
		let view_matrix = scene.view_matrix;
		let projection_matrix = scene.projection_matrix;
		let plate = Rc::new(scene.plate);
		for is_stencil_enabled in [true, false] {
			let mut node_tree = NodeTree::new();
			let root_id = node_tree.get_root_id();
			let view_id = node_tree.create_child(root_id, "view");
			node_tree[view_id].set_pivot(Pivot::TOP_LEFT);
			node_tree[view_id].set_local_position_xy(0.0, 0.0);
			node_tree[view_id].set_content_size_xy(WIDTH as f64, HEIGHT as f64);
			let mut view = ToonView3D::new();
			view.set_stencil_enabled(is_stencil_enabled);
			let view_plate = plate.clone();
			view.set_draw_callback(Some(Box::new(move |renderer, _camera, _screen_rect, gl, _output| {
				renderer.begin_frame_with_matrices(gl, &view_matrix, &projection_matrix);
				for (width, height, tint_color, stencil_state) in inner_list {
					renderer.draw_mesh(gl, &view_plate, &Matrix4::create_scale(width, height, 1.0), ToonDrawOptions { has_outline: false, tint_color, stencil_state, ..ToonDrawOptions::default() });
				}
				renderer.end_frame(gl);
			})));
			node_tree[view_id].add_component(view);
			let pixels = draw_inside_clip(graphic, &mut |graphic| node_tree.draw_node(view_id, graphic));
			// 켜지 않은 뷰는 스텐실 없이 그려 가운데까지 초록이 덮는다.
			check_point(&pixels, 160, 100, if is_stencil_enabled { [255, 0, 0] } else { [0, 255, 0] }, "자르기 안의 3D 뷰 가운데");
			check_point(&pixels, 120, 100, [0, 255, 0], "자르기 안의 3D 뷰 옆");
			check_point(&pixels, 60, 100, [32, 64, 96], "자르기 밖");
		}
		unsafe {
			assert_eq!(graphic.get_gl().get_error(), glow::NO_ERROR, "{} GL 오류 없음", name);
		}
	}
}
