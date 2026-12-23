//==============================================================================
//! 디졸브와 바깥선 갈래의 미리 짓기 시험. (원본 tests/graphics3d/toondissolvechrome.test.mjs 의 미리 짓기 대목 짝, 화면 시험은 tests/toondissolve.rs)
//! - 창 없는 컨텍스트에서 바깥선 갈래 넷(굵기 텍스처, 색 텍스처, 바탕색 섞기, 꼭짓점 깊이 밀기)과 디졸브(몸, 바깥선, 그림자 깊이, 알파 시험 그림자 깊이, 비치는 그리기)를 화면 공간 바깥선을 건 그리기 줄에 담는다.
//! - 진행 0 인 줄로 미리 지은 뒤에는 첫 프레임과 디졸브를 처음 켠 프레임에 프로그램 짓기가 0 번이고, 미리 짓지 않으면 둘 다 짓는다. 화면은 같다.
//! - dissolve_mode 를 주지 않은 줄도 ToonProgramPrewarmOptions 의 dissolve 로 미리 지으면 디졸브를 처음 켠 프레임이 짓지 않는다.
//! - 이 기계(맥 GL)는 병렬 컴파일 확장이 없어 호출 안에서 짓는 길을, FORCE_DEFERRED_PREWARM 으로 맡기는 길을 둘 다 돌린다.
//!   맡기는 길의 디졸브 선의 판은 처음 그리기가 끝내 쓴다. (모프 선의 판과 같다, 새로 짓지는 않는다)
//==============================================================================

use super::toondrawqueue::ToonDrawQueue;
use super::toonrenderer::{ToonDrawOptions, ToonMesh, ToonProgramPrewarmOptions, ToonRenderer, FORCE_DEFERRED_PREWARM};
use super::toonscreenoutline::ToonScreenOutline;
use crate::base::matrix4::Matrix4;
use crate::core::glcontext::GlContext;
use crate::core::graphic::GlTexture;
use crate::core::shaderprogram::BUILT_PROGRAM_COUNT;
use crate::{create_sphere_geometry, MeshBuilder, ShadowMap, ToonDissolveMode, ToonPartOptions, ToonTextureOptions, Vector3};
use glow::HasContext;

const WIDTH: i32 = 320;
const HEIGHT: i32 = 240;

//==============================================================================
/// 시험 장면. (렌더러, 그림자 판, 화면 바깥선, 모형 둘과 흰 텍스처)
//==============================================================================
struct Scene {
	renderer: ToonRenderer,
	shadow_map: ShadowMap,
	screen_outline: ToonScreenOutline,
	mesh: ToonMesh,
	depth_mesh: ToonMesh,
	texture: GlTexture,
}

//==============================================================================
/// 시험 판을 짓는다. (RGBA8 색, 깊이 24)
//==============================================================================
fn create_target(gl: &GlContext) -> glow::Framebuffer {
	let raw: &glow::Context = gl.get_glow_context_unchecked();
	unsafe {
		let color_texture = crate::core::glstatecache::create_texture(gl).unwrap();
		crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(color_texture));
		GlContext::from_context(raw).tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, WIDTH, HEIGHT, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
		let depth = GlContext::from_context(raw).create_renderbuffer().unwrap();
		raw.bind_renderbuffer(glow::RENDERBUFFER, Some(depth));
		GlContext::from_context(raw).renderbuffer_storage(glow::RENDERBUFFER, glow::DEPTH_COMPONENT24, WIDTH, HEIGHT);
		let framebuffer = crate::core::glstatecache::create_framebuffer(gl).unwrap();
		crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(framebuffer));
		raw.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(color_texture), 0);
		raw.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::RENDERBUFFER, Some(depth));
		assert_eq!(raw.check_framebuffer_status(glow::FRAMEBUFFER), glow::FRAMEBUFFER_COMPLETE);
		framebuffer
	}
}

//==============================================================================
/// 장면 하나를 짓는다.
//==============================================================================
fn create_scene(gl: &GlContext) -> Scene {
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	let sphere = create_sphere_geometry(0.3, 12, 8, std::f64::consts::PI);
	let part_options = ToonPartOptions { outline_width: 0.03, ..ToonPartOptions::default() };
	let mut builder = MeshBuilder::new();
	builder.add_part(&sphere, &Matrix4::create_identity(), "#c0a080", part_options);
	let mesh = renderer.create_mesh(gl, &builder.read_arrays()).expect("구");
	let mut depth_builder = MeshBuilder::new();
	depth_builder.add_part_with_outline_depth_offsets(&sphere, &Matrix4::create_identity(), "#c0a080", part_options, Some(&vec![0.05; sphere.positions.len() / 3]));
	let depth_mesh = renderer.create_mesh(gl, &depth_builder.read_arrays()).expect("깊이 밀기 구");
	let texture = renderer.create_texture(gl, 1, 1, &[255, 255, 255, 255], ToonTextureOptions { is_mipmapped: false, is_color_data: false, ..ToonTextureOptions::default() }).expect("텍스처");
	let mut shadow_map = ShadowMap::new(gl, 256).expect("그림자 판");
	shadow_map.update_light_matrix(Vector3::create(0.0, 0.0, 0.0), Vector3::create(-0.4, -1.0, -0.3), 4.0, 0.5, 20.0);
	renderer.set_shadow(Some(&shadow_map), 1.0);
	Scene { renderer, shadow_map, screen_outline: ToonScreenOutline::new(gl).expect("화면 바깥선"), mesh, depth_mesh, texture }
}

//==============================================================================
/// 그리기 줄에 장면의 여덟을 담는다. (dissolve_amount 가 None 이면 디졸브 모드를 주지 않는다)
//==============================================================================
fn fill_queue<'a>(queue: &mut ToonDrawQueue<'a>, mesh: &'a ToonMesh, depth_mesh: &'a ToonMesh, texture: GlTexture, dissolve_amount: Option<f64>) {
	let base = ToonDrawOptions::default();
	let dissolve = match dissolve_amount {
		Some(dissolve_amount) => ToonDrawOptions { dissolve_mode: ToonDissolveMode::Position, dissolve_amount, dissolve_origin: [0.0, -0.3, 0.0], dissolve_direction: [0.0, 0.6, 0.0], ..base },
		None => base,
	};
	let mut add = |x: f64, y: f64, target: &'a ToonMesh, options: ToonDrawOptions<'a>| queue.add_mesh(target, &Matrix4::create_translation(x, y, 0.0), options);
	add(-1.5, 0.7, mesh, ToonDrawOptions { outline_width_texture: Some(texture), ..base });
	add(-0.5, 0.7, mesh, ToonDrawOptions { outline_color_texture: Some(texture), ..base });
	add(0.5, 0.7, mesh, ToonDrawOptions { outline_base_color_blend: 0.5, ..base });
	add(1.5, 0.7, depth_mesh, base);
	add(-1.5, -0.7, mesh, dissolve);
	add(-0.5, -0.7, mesh, ToonDrawOptions { alpha_cutoff: 0.5, ..dissolve });
	add(0.5, -0.7, depth_mesh, ToonDrawOptions { outline_base_color_blend: 0.5, ..dissolve });
	add(1.5, -0.7, mesh, ToonDrawOptions { alpha: 0.5, casts_shadow: false, ..dissolve });
}

//==============================================================================
/// 한 프레임 그리기. (그림자, 화면 공간 바깥선, 몸)
/// - 돌려줌: (이 프레임이 지은 프로그램 수, 화면 바이트)
//==============================================================================
fn draw_frame(gl: &GlContext, scene: &mut Scene, framebuffer: glow::Framebuffer, dissolve_amount: f64) -> (u32, Vec<u8>) {
	let raw: &glow::Context = gl.get_glow_context_unchecked();
	let before = BUILT_PROGRAM_COUNT.with(|count| count.get());
	{
		let mut queue = ToonDrawQueue::new();
		queue.set_screen_outline(Some(&mut scene.screen_outline));
		fill_queue(&mut queue, &scene.mesh, &scene.depth_mesh, scene.texture, Some(dissolve_amount));
		queue.draw_shadows(gl, &mut scene.renderer, &scene.shadow_map);
		unsafe {
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(framebuffer));
			crate::core::glstatecache::viewport(gl, 0, 0, WIDTH, HEIGHT);
			raw.clear_color(0.0, 0.0, 0.0, 1.0);
			raw.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
		}
		queue.draw_with_matrices(gl, &mut scene.renderer, &Matrix4::create_look_at(Vector3::create(0.0, 0.0, 10.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0)), &Matrix4::create_orthographic(-2.0, 2.0, -1.5, 1.5, 0.1, 20.0));
	}
	let built = BUILT_PROGRAM_COUNT.with(|count| count.get()) - before;
	let mut pixels = vec![0u8; (WIDTH * HEIGHT * 4) as usize];
	unsafe {
		crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(framebuffer));
		raw.read_pixels(0, 0, WIDTH, HEIGHT, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
	}
	(built, pixels)
}

//==============================================================================
/// 미리 지은 장면. (dissolve_amount 가 None 이면 모드를 주지 않은 줄에 dissolve 를 켠 옵션으로)
//==============================================================================
fn create_prewarmed_scene(gl: &GlContext, is_paired: bool) -> Scene {
	let mut scene = create_scene(gl);
	let mut queue = ToonDrawQueue::new();
	queue.set_screen_outline(Some(&mut scene.screen_outline));
	fill_queue(&mut queue, &scene.mesh, &scene.depth_mesh, scene.texture, if is_paired { None } else { Some(0.0) });
	let mut prewarm = scene.renderer.prewarm_draw_queue_with_options(gl, &queue, &ToonProgramPrewarmOptions { dissolve: is_paired, ..ToonProgramPrewarmOptions::default() }).expect("미리 짓기");
	prewarm.wait(gl, &mut scene.renderer);
	assert!(prewarm.is_ready(), "미리 짓기가 끝났다");
	drop(queue);
	scene
}

//==============================================================================
/// 미리 지은 뒤에는 바깥선 갈래를 쓰는 첫 프레임과 디졸브를 처음 켠 프레임이 프로그램을 짓지 않고, 화면이 미리 짓지 않은 것과 같다.
//==============================================================================
#[test]
fn prewarm_builds_outline_and_dissolve_variants() {
	let Some(glow_context) = crate::core::glstatecache::tests::create_surfaceless_context() else {
		panic!("창 없는 GL 컨텍스트를 짓지 못함");
	};
	let _ = crate::core::glstatecache::attach(&glow_context);
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let framebuffer = create_target(gl);
	let mut cold_scene = create_scene(gl);
	cold_scene.renderer.set_async_program_build(false);
	let (cold_first, cold_first_pixels) = draw_frame(gl, &mut cold_scene, framebuffer, 0.0);
	let (cold_dissolve, cold_dissolve_pixels) = draw_frame(gl, &mut cold_scene, framebuffer, 0.5);
	assert!(cold_first > 0 && cold_dissolve > 0, "미리 짓지 않으면 첫 프레임과 디졸브를 켠 프레임에 짓기가 있다 ({}, {})", cold_first, cold_dissolve);
	assert!(cold_first_pixels != cold_dissolve_pixels, "디졸브가 화면을 바꾼다");
	for is_forced_deferred in [false, true] {
		FORCE_DEFERRED_PREWARM.with(|flag| flag.set(is_forced_deferred));
		let mut warm_scene = create_prewarmed_scene(gl, false);
		let mut paired_scene = create_prewarmed_scene(gl, true);
		FORCE_DEFERRED_PREWARM.with(|flag| flag.set(false));
		let (warm_first, warm_first_pixels) = draw_frame(gl, &mut warm_scene, framebuffer, 0.0);
		let (warm_dissolve, warm_dissolve_pixels) = draw_frame(gl, &mut warm_scene, framebuffer, 0.5);
		let (paired_dissolve, paired_dissolve_pixels) = draw_frame(gl, &mut paired_scene, framebuffer, 0.5);
		eprintln!("디졸브 미리 짓기(맡기는 길 {}): 미리 짓지 않은 첫 프레임 {}, 디졸브 프레임 {}, 미리 지은 뒤 {}, {}, dissolve 옵션 {}", is_forced_deferred, cold_first, cold_dissolve, warm_first, warm_dissolve, paired_dissolve);
		assert_eq!(warm_first, 0, "미리 지은 뒤 바깥선 갈래를 쓰는 첫 프레임의 짓기");
		assert_eq!(warm_dissolve, 0, "미리 지은 뒤 디졸브를 처음 켠 프레임의 짓기");
		assert_eq!(paired_dissolve, 0, "dissolve 옵션으로 미리 지은 뒤 디졸브를 처음 켠 프레임의 짓기");
		assert!(warm_first_pixels == cold_first_pixels && warm_dissolve_pixels == cold_dissolve_pixels && paired_dissolve_pixels == cold_dissolve_pixels, "화면은 미리 짓지 않은 것과 같다");
		assert_eq!(warm_scene.renderer.get_pending_build_count(), 0, "맡긴 채 남은 것이 없다");
		warm_scene.renderer.destroy(gl);
		warm_scene.screen_outline.destroy(gl);
		paired_scene.renderer.destroy(gl);
		paired_scene.screen_outline.destroy(gl);
	}
	assert_eq!(unsafe { glow_context.get_error() }, 0, "GL 오류");
}
