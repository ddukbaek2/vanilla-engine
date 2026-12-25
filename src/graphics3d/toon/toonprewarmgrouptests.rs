//==============================================================================
//! 장면 미리 짓기 묶음(ShaderProgramPrewarmGroup) 시험. (원본 tests/graphics3d/shaderprewarmgroupchrome.test.mjs 짝)
//! - 창 없는 컨텍스트에서 후처리 효과(블룸, 블룸 해상도 배율 1/4, 글레어, FXAA, 톤매핑 Neutral, 색 표, 모서리 어둠)를 켜고 화면 공간 바깥선을 건 툰 장면을 그린다.
//!   장면에는 재질(셰이더 조각)을 쓴 그리기, 림 빛 묶음 그리기, 그림자 받기를 끈 그리기가 있고 렌더러는 품질 기능 덜기(노멀 맵, 하이라이트, 림)를 건다.
//!   스키닝 렌더러는 거르기 Hard 로 두고 프레임마다 네모 모형을 Hard 와 PCSS 로 그린다.
//! - 미리 짓기 없이 첫 프레임은 프로그램을 짓고, ToonRenderer::prewarm_draw_queue, ToonPostProcess::prewarm, SkinnedModelRenderer::prewarm 을 묶음에 넣어
//!   프레임마다 update(SHADER_PREWARM_TIME_BUDGET) 로 끝낸 뒤 첫 프레임은 프로그램 짓기 0 번이다. 진행률은 0 에서 1 로 가고 끝낸 칸 수가 맡긴 칸 수와 같다. 화면은 바이트까지 같다.
//! - 이 기계(맥 GL)는 병렬 컴파일 확장이 없어 툰 변형을 호출 안에서 짓는 길을, FORCE_DEFERRED_PREWARM 으로 맡기는 길을 둘 다 돌린다.
//==============================================================================

use super::toondrawqueue::ToonDrawQueue;
use super::toonpostprocess::{read_cube_color_lookup, ToonGlare, ToonPostProcess, ToonPostProcessOptions, ToonPostProcessPrewarmOptions, ToonToneMapping};
use super::toonrenderer::{ToonDrawOptions, ToonMesh, ToonRenderer, FORCE_DEFERRED_PREWARM};
use super::toonscreenoutline::{ToonOutlineWidthUnit, ToonScreenOutline};
use crate::base::matrix4::Matrix4;
use crate::core::glcontext::GlContext;
use crate::core::qualitysettings::ShadowFilter;
use crate::core::shaderprogram::BUILT_PROGRAM_COUNT;
use crate::graphics3d::shaderprogramcache::{ShaderProgramPrewarmGroup, SHADER_PREWARM_TIME_BUDGET};
use crate::graphics3d::skinnedmodel::SkinnedModel;
use crate::graphics3d::skinnedmodelrenderer::SkinnedModelRenderer;
use crate::{create_box_geometry, create_sphere_geometry, MeshBuilder, ToonLightSet, ToonMaterial, ToonMaterialChunks, ToonPartOptions, Vector3};
use glow::HasContext;

#[path = "../../../tests/plateglb/mod.rs"]
mod plateglb;

const WIDTH: i32 = 160;
const HEIGHT: i32 = 100;

//==============================================================================
/// 시험 장면. (후처리, 렌더러, 바깥선, 스키닝 렌더러와 그릴 것)
//==============================================================================
struct Scene {
	post_process: ToonPostProcess,
	renderer: ToonRenderer,
	outline: ToonScreenOutline,
	skinned_renderer: SkinnedModelRenderer,
	skinned_model: SkinnedModel,
	sphere_mesh: ToonMesh,
	floor_mesh: ToonMesh,
	material: ToonMaterial,
	rim_light_set: ToonLightSet,
	view_matrix: Matrix4,
	projection_matrix: Matrix4,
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
	let mut post_process = ToonPostProcess::new_with_options(gl, WIDTH, HEIGHT, ToonPostProcessOptions { depth_bits: 24, ..ToonPostProcessOptions::default() }).expect("후처리");
	post_process.set_bloom(true, 0.6, 0.5, 1.2);
	post_process.set_bloom_resolution_scale(gl, 0.25).expect("블룸 해상도 배율");
	post_process.set_glare(ToonGlare { is_enabled: true, strength: 0.5, ..ToonGlare::default() });
	post_process.set_fxaa(true, 0.5);
	post_process.set_tone_mapping(ToonToneMapping::Neutral, None);
	let color_lookup = read_cube_color_lookup("LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n0.9 0.95 1\n").expect("색 표");
	let color_lookup_texture = post_process.create_color_lookup_texture(gl, &color_lookup).expect("색 표 텍스처");
	post_process.set_color_lookup(Some(color_lookup_texture), 0.5, None).expect("색 표 걸기");
	post_process.set_ambient_occlusion(true, 0.5, 0.5, 0.5, 0.0);
	post_process.set_depth_rim(&crate::DepthRimSettings { is_enabled: true, ..crate::DepthRimSettings::default() });
	post_process.set_screen_reflection(&crate::ScreenReflectionSettings { is_enabled: true, ..crate::ScreenReflectionSettings::default() });
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	renderer.set_hdr_output(post_process.get_use_float_color());
	renderer.set_feature_quality_mask(ToonRenderer::read_feature_quality_mask(&["normalMap", "specular", "rim"]).expect("기능 이름"));
	let mut outline = ToonScreenOutline::new(gl).expect("화면 바깥선");
	outline.set_width(2.0, ToonOutlineWidthUnit::Pixel);
	outline.set_hdr_output(post_process.get_use_float_color());
	let mut sphere_builder = MeshBuilder::new();
	sphere_builder.add_part(&create_sphere_geometry(0.5, 16, 10, std::f64::consts::PI), &Matrix4::create_identity(), "#c8b090", ToonPartOptions::default());
	let sphere_mesh = renderer.create_mesh(gl, &sphere_builder.read_arrays()).expect("공 모형");
	let mut floor_builder = MeshBuilder::new();
	floor_builder.add_part(&create_box_geometry(4.0, 0.2, 4.0), &Matrix4::create_translation(0.0, -0.6, 0.0), "#a0a8b0", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
	let floor_mesh = renderer.create_mesh(gl, &floor_builder.read_arrays()).expect("바닥 모형");
	let material = renderer.create_material(ToonMaterialChunks { name: String::from("tint"), surface_chunk: String::from("void applySurface(inout ToonSurface surface) { surface.baseColor *= vec3(1.1, 0.9, 0.8); }"), ..Default::default() });
	let mut rim_light_set = renderer.create_light_set();
	rim_light_set.set_rim_light([0.6, 0.65, 0.8], 2.5, 0.0, 1.0);
	let mut skinned_renderer = SkinnedModelRenderer::new(gl, None, None).expect("스키닝 렌더러");
	skinned_renderer.set_shadow_filter(ShadowFilter::Hard);
	let mut skinned_model = SkinnedModel::load_from_bytes_without_renderer(gl, &plateglb::build_plate_glb(&[[-1.0, -1.0, 1.0, 1.0, 0.0]])).expect("네모 모형");
	skinned_model.update(0.0);
	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 2.2, 4.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	let projection_matrix = Matrix4::create_perspective(0.8, WIDTH as f64 / HEIGHT as f64, 0.1, 40.0);
	Scene { post_process, renderer, outline, skinned_renderer, skinned_model, sphere_mesh, floor_mesh, material, rim_light_set, view_matrix, projection_matrix }
}

//==============================================================================
/// 그리기 줄에 장면의 넷을 담는다. (바닥, 공, 림 빛 공, 재질을 쓰고 그림자 받기를 끈 공)
//==============================================================================
fn fill_queue<'a>(queue: &mut ToonDrawQueue<'a>, sphere_mesh: &'a ToonMesh, floor_mesh: &'a ToonMesh, material: &'a ToonMaterial, rim_light_set: &'a ToonLightSet) {
	queue.add_mesh(floor_mesh, &Matrix4::create_identity(), ToonDrawOptions { line_id: Some(1), has_screen_outline: false, casts_shadow: false, ..ToonDrawOptions::default() });
	queue.add_mesh(sphere_mesh, &Matrix4::create_translation(-1.0, 0.0, 0.0), ToonDrawOptions { line_id: Some(2), casts_shadow: false, ..ToonDrawOptions::default() });
	queue.add_mesh(sphere_mesh, &Matrix4::create_identity(), ToonDrawOptions { line_id: Some(3), casts_shadow: false, light_set: Some(rim_light_set), ..ToonDrawOptions::default() });
	queue.add_mesh(sphere_mesh, &Matrix4::create_translation(1.0, 0.0, 0.0), ToonDrawOptions { line_id: Some(4), casts_shadow: false, receives_shadow: false, material: Some(material), ..ToonDrawOptions::default() });
}

//==============================================================================
/// 한 프레임 그리기. (후처리 시작, 그리기 줄, 후처리 끝, 스키닝 렌더러로 네모 모형을 거르기 Hard 와 PCSS 로 그림)
/// - 돌려줌: (이 프레임이 지은 프로그램 수, 화면 해시)
//==============================================================================
fn draw_frame(gl: &GlContext, scene: &mut Scene, framebuffer: glow::Framebuffer) -> (u32, u64) {
	let before = BUILT_PROGRAM_COUNT.with(|count| count.get());
	scene.post_process.begin(gl, [0.1, 0.12, 0.16]);
	{
		let mut queue = ToonDrawQueue::new();
		queue.set_screen_outline(Some(&mut scene.outline));
		queue.set_post_process(Some(&mut scene.post_process));
		fill_queue(&mut queue, &scene.sphere_mesh, &scene.floor_mesh, &scene.material, &scene.rim_light_set);
		queue.draw_with_matrices(gl, &mut scene.renderer, &scene.view_matrix, &scene.projection_matrix);
	}
	scene.post_process.end(gl, Some(framebuffer), [0, 0, WIDTH, HEIGHT]);
	unsafe {
		crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(framebuffer));
	}
	for shadow_filter in [ShadowFilter::Pcss16, ShadowFilter::Hard] {
		scene.skinned_renderer.set_shadow_filter(shadow_filter);
		scene.skinned_renderer.draw(gl, &mut scene.skinned_model, &Matrix4::create_scale(0.2, 0.2, 0.2).elements, &Matrix4::create_identity().elements, 0.0, 0.0, 1.0);
	}
	let built = BUILT_PROGRAM_COUNT.with(|count| count.get()) - before;
	let raw: &glow::Context = gl.get_glow_context_unchecked();
	let mut pixels = vec![0u8; (WIDTH * HEIGHT * 4) as usize];
	unsafe {
		crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(framebuffer));
		raw.read_pixels(0, 0, WIDTH, HEIGHT, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
	}
	let hash = pixels.iter().fold(0xcbf29ce484222325u64, |hash, &byte| (hash ^ byte as u64).wrapping_mul(0x100000001b3));
	(built, hash)
}

//==============================================================================
/// 장면 미리 짓기 묶음: 묶음으로 미리 지은 뒤 첫 프레임은 프로그램을 짓지 않고(미리 짓기 없이는 짓는다), 진행률이 0 에서 1 로 가며, 화면이 바이트까지 같다.
//==============================================================================
#[test]
fn prewarm_group_removes_first_frame_builds_with_post_effects() {
	let Some(glow_context) = crate::core::glstatecache::tests::create_surfaceless_context() else {
		panic!("창 없는 GL 컨텍스트를 짓지 못함");
	};
	let _ = crate::core::glstatecache::attach(&glow_context);
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let framebuffer = create_target(gl);
	let is_parallel = crate::ShaderProgram::is_parallel_compile_supported(gl);
	let mut plain_scene = create_scene(gl);
	plain_scene.renderer.set_async_program_build(false);
	let (plain_built, plain_hash) = draw_frame(gl, &mut plain_scene, framebuffer);
	let (plain_second_built, plain_second_hash) = draw_frame(gl, &mut plain_scene, framebuffer);
	assert!(plain_built > 0, "미리 짓기 없이는 첫 프레임에 프로그램을 짓는다 ({})", plain_built);
	assert_eq!(plain_second_built, 0, "미리 짓기 없이도 둘째 프레임은 짓지 않는다");
	assert!(plain_hash == plain_second_hash, "두 프레임 화면이 같다");
	for is_forced_deferred in [false, true] {
		FORCE_DEFERRED_PREWARM.with(|flag| flag.set(is_forced_deferred));
		let mut scene = create_scene(gl);
		let before = BUILT_PROGRAM_COUNT.with(|count| count.get());
		let mut group = ShaderProgramPrewarmGroup::new();
		{
			let mut queue = ToonDrawQueue::new();
			queue.set_screen_outline(Some(&mut scene.outline));
			queue.set_post_process(Some(&mut scene.post_process));
			fill_queue(&mut queue, &scene.sphere_mesh, &scene.floor_mesh, &scene.material, &scene.rim_light_set);
			assert_eq!(group.add(scene.renderer.prewarm_draw_queue(gl, &queue)), 0);
		}
		assert_eq!(group.add(scene.post_process.prewarm(gl, ToonPostProcessPrewarmOptions::default())), 1);
		assert_eq!(group.add(scene.skinned_renderer.prewarm(&[ShadowFilter::Pcss16])), 2);
		let total_count = group.get_total_count();
		let mut progress_list = vec![group.get_progress()];
		let mut frame_count = 0;
		while !group.update(gl, SHADER_PREWARM_TIME_BUDGET, &mut [&mut scene.renderer, &mut scene.post_process, &mut scene.skinned_renderer]) && frame_count < 600 {
			frame_count += 1;
			progress_list.push(group.get_progress());
		}
		progress_list.push(group.get_progress());
		FORCE_DEFERRED_PREWARM.with(|flag| flag.set(false));
		let prewarm_built = BUILT_PROGRAM_COUNT.with(|count| count.get()) - before;
		let (warmed_built, warmed_hash) = draw_frame(gl, &mut scene, framebuffer);
		eprintln!("장면 미리 짓기 묶음(병렬 확장 {}, 맡기는 길 {}): 미리 짓기 없이 첫 프레임 짓기 {}, 묶음 칸 {}/{}, 진행률 {:?}, 묶음이 지은 것 {}, 미리 짓기 뒤 첫 프레임 {}", is_parallel, is_forced_deferred, plain_built, group.get_finished_count(), total_count, progress_list, prewarm_built, warmed_built);
		assert!(group.is_ready(), "묶음이 다 지었다");
		assert_eq!(group.get_progress(), 1.0, "진행률 1");
		assert_eq!(group.get_finished_count(), total_count, "끝낸 칸 수가 맡긴 칸 수와 같다");
		assert!(total_count > 0, "후처리와 스키닝 렌더러가 칸을 맡겼다");
		assert!(progress_list.windows(2).all(|pair| pair[0] <= pair[1]), "진행률이 줄지 않는다");
		assert!(prewarm_built > 0, "미리 짓기가 프로그램을 지었다");
		assert_eq!(warmed_built, 0, "미리 짓기 뒤 첫 프레임에 프로그램 짓기 0 번");
		assert!(warmed_hash == plain_hash, "미리 지은 화면이 미리 짓기 없는 화면과 바이트까지 같다");
		scene.renderer.destroy(gl);
		scene.post_process.destroy(gl);
	}
	plain_scene.renderer.destroy(gl);
	plain_scene.post_process.destroy(gl);
	assert_eq!(unsafe { glow_context.get_error() }, 0, "GL 오류");
}
