//==============================================================================
//! 그림자 품질 항목 따름 시험. (원본 tests/graphics3d/shadowqualitychrome.test.mjs 와 같은 차례, 창 없는 GL 컨텍스트)
//! - ShadowMap, ShadowAtlas: new_from_quality 는 ShadowResolution, LocalShadowResolution, LocalShadowTileResolution 을 따르고(판을 다시 짓는다),
//!   해상도를 주거나 set_resolution 을 부르면 따르지 않으며 set_quality_following 으로 다시 따른다.
//! - ToonRenderer: ShadowFilter 가 몸 프로그램 열쇠의 빛 낱말을 바꾸고(Hard 는 softShadow 끔, PCSS 는 shadowCompare 끔, Pcf3x3 은 둘 다 켬),
//!   ShadowEnabled, LocalShadowEnabled 가 꺼지면 ToonDrawQueue 가 드리우개 패스를 건너뛰고, PointLightLimit 이 빛 묶음 한도가 된다. 설정 함수를 부르면 그 항목만 따르지 않는다.
//! - 캐릭터 그림자 칸은 CharacterShadowResolution(낮음과 보통은 0 이라 칸이 없음)을, 그림자 꿰뚫음은 ShadowPenetration 을 따르고, 설정 함수를 부르면 따르지 않는다.
//! - 캐릭터 칸을 켜기 전에 미리 지으면(ToonProgramPrewarmOptions 의 character_shadow, receives_character_shadow 를 준 그리기) 칸을 켠 첫 프레임이 프로그램을 짓지 않는다. (원본 tooncharactershadowchrome.test.mjs 의 미리 짓기 대목 짝)
//! - 보통 단계(Pcf3x3)의 화면은 엔진이 없는 렌더러와 바이트까지 같고, PCSS 몸을 그린 뒤 그림자 유닛의 샘플러 객체가 풀려 있고 GL 오류가 없다.
//! - SkinnedModelRenderer, HumanSkinRenderer: 거르기마다 다른 본 패스 프로그램(정의 SHADOW_FILTER_HARD, SHADOW_FILTER_PCSS)을 쓰고,
//!   변형 이름이 없는 대체 원본은 어느 거르기든 처음 프로그램 그대로이며, ShadowEnabled 를 따른다.
//! - 한 번 건 판과 아틀라스를 따라가는 셈은 바뀐 것이 없는 프레임에 GL 부름을 더하지 않는다. (원본 shadowfollowchrome.test.mjs 의 GL 부름 수 대목 짝, 화면은 tests/shadowfollow.rs)
//==============================================================================
use super::toondrawqueue::ToonDrawQueue;
use super::toonrenderer::{ToonDrawOptions, ToonMesh, ToonProgramPrewarmOptions, ToonRenderer, FORCE_DEFERRED_PREWARM, UPLOAD_COUNTS};
use super::toonlightset::ToonPointLight;
use crate::base::matrix4::Matrix4;
use crate::core::engine::{Engine, EngineConfiguration};
use crate::core::glcontext::GlContext;
use crate::core::shaderprogram::BUILT_PROGRAM_COUNT;
use crate::core::qualitysettings::{QualityItem, QualityLevel, QualityValue, ShadowFilter};
use crate::graphics3d::camera3d::Camera3D;
use crate::graphics3d::humanskinrenderer::HumanSkinRenderer;
use crate::graphics3d::shadowmap::{CharacterShadowBounds, ShadowAtlas, ShadowMap, ShadowUpdateMode};
use crate::graphics3d::skinnedmodelrenderer::SkinnedModelRenderer;
use crate::{create_box_geometry, MeshBuilder, ToonPartOptions, Vector3};
use std::rc::Rc;

const SIZE: i32 = 96;

/// 해 그림자 거르기 빛 낱말 비트. (softShadow, shadowCompare)
const SOFT_SHADOW_BIT: u32 = 1024;
const SHADOW_COMPARE_BIT: u32 = 2048;

/// 시험 장면. (바닥과 상자, 점광 하나)
struct Scene {
	framebuffer: glow::Framebuffer,
	ground_mesh: ToonMesh,
	box_mesh: ToonMesh,
	camera: Camera3D,
}

//==============================================================================
/// 시험 장면을 짓는다.
//==============================================================================
fn create_scene(gl: &GlContext, renderer: &mut ToonRenderer) -> Scene {
	use glow::HasContext;
	let raw: &glow::Context = gl.get_glow_context_unchecked();
	let framebuffer = unsafe {
		let color_texture = crate::core::glstatecache::create_texture(gl).unwrap();
		crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(color_texture));
		gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, SIZE, SIZE, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
		let depth = gl.create_renderbuffer().unwrap();
		raw.bind_renderbuffer(glow::RENDERBUFFER, Some(depth));
		gl.renderbuffer_storage(glow::RENDERBUFFER, glow::DEPTH_COMPONENT24, SIZE, SIZE);
		let framebuffer = crate::core::glstatecache::create_framebuffer(gl).unwrap();
		crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(framebuffer));
		raw.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(color_texture), 0);
		raw.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::RENDERBUFFER, Some(depth));
		assert_eq!(raw.check_framebuffer_status(glow::FRAMEBUFFER), glow::FRAMEBUFFER_COMPLETE);
		framebuffer
	};
	let create_mesh = |renderer: &mut ToonRenderer, width: f64, height: f64, depth: f64, color: &str| {
		let mut builder = MeshBuilder::new();
		builder.add_part(&create_box_geometry(width, height, depth), &Matrix4::create_identity(), color, ToonPartOptions::default());
		renderer.create_mesh(gl, &builder.read_arrays()).expect("모형")
	};
	let ground_mesh = create_mesh(renderer, 8.0, 0.2, 8.0, "#a0a0a0");
	let box_mesh = create_mesh(renderer, 1.0, 1.0, 1.0, "#c08060");
	let mut camera = Camera3D::new();
	camera.set_perspective(0.9, 0.1, 50.0);
	camera.set_aspect_ratio(1.0);
	camera.look_at(Vector3::create(0.0, 5.0, 6.0), Vector3::create(0.0, 0.0, 0.0), Vector3::up());
	renderer.set_light([-0.4, -1.0, -0.3], [1.0, 0.95, 0.9], [0.35, 0.4, 0.5], [0.2, 0.18, 0.15]);
	renderer.set_point_lights(&[ToonPointLight { position: [1.5, 2.0, 1.0], color: [1.0, 0.8, 0.6], intensity: 3.0, range: 6.0, casts_shadow: true, ..ToonPointLight::default() }]);
	Scene { framebuffer, ground_mesh, box_mesh, camera }
}

/// 한 프레임의 결과. (화면, 해 그림자와 점광 그림자 드리우개 패스가 돌았는지, 몸 빛 낱말의 그림자 비트, 샘플러 객체가 풀렸는지, GL 오류)
struct FrameOutcome {
	pixels: Vec<u8>,
	is_shadow_drawn: bool,
	is_local_shadow_drawn: bool,
	shadow_bits: u32,
	is_sampler_released: bool,
	error: u32,
}

//==============================================================================
/// 한 프레임 그리기. (해 그림자 판과 아틀라스는 Interval 1 이라 패스가 돌면 frame_count 가 는다)
//==============================================================================
fn draw_frame(gl: &GlContext, renderer: &mut ToonRenderer, scene: &Scene, shadow_map: &ShadowMap, shadow_atlas: &ShadowAtlas) -> FrameOutcome {
	let shadow_count = shadow_map.get_shadow_cache().borrow().frame_count;
	let local_shadow_count = shadow_atlas.get_shadow_cache().borrow().frame_count;
	let mut queue = ToonDrawQueue::new();
	queue.add_mesh(&scene.ground_mesh, &Matrix4::create_translation(0.0, -0.1, 0.0), ToonDrawOptions::default());
	queue.add_mesh(&scene.box_mesh, &Matrix4::create_translation(0.0, 0.5, 0.0), ToonDrawOptions::default());
	queue.draw_shadows(gl, renderer, shadow_map);
	queue.draw_local_shadows(gl, renderer, shadow_atlas);
	let shadow_bits = queue.read_program_requests(gl, renderer, false).request_list.iter().filter(|request| request.feature_mask.is_some()).map(|request| request.light_feature_mask & (SOFT_SHADOW_BIT | SHADOW_COMPARE_BIT)).fold(0, |bits, request_bits| bits | request_bits);
	renderer.set_shadow(Some(shadow_map), 0.7);
	renderer.set_local_shadows(Some(shadow_atlas), 1.0);
	unsafe {
		crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(scene.framebuffer));
		crate::core::glstatecache::viewport(gl, 0, 0, SIZE, SIZE);
		gl.clear_color(0.1, 0.1, 0.12, 1.0);
		gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
	}
	queue.draw(gl, renderer, &scene.camera);
	let mut pixels = vec![0u8; (SIZE * SIZE * 4) as usize];
	let (is_sampler_released, error) = unsafe {
		crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(scene.framebuffer));
		gl.read_pixels(0, 0, SIZE, SIZE, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
		crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + 3);
		let sampler_binding = gl.get_parameter_i32(glow::SAMPLER_BINDING);
		crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
		(sampler_binding == 0, gl.get_error())
	};
	FrameOutcome { pixels, is_shadow_drawn: shadow_map.get_shadow_cache().borrow().frame_count != shadow_count, is_local_shadow_drawn: shadow_atlas.get_shadow_cache().borrow().frame_count != local_shadow_count, shadow_bits, is_sampler_released, error }
}

//==============================================================================
/// 한 번 건 판과 아틀라스는 바뀐 것이 없으면 같은 값을 다시 정해도 그리기, 텍스처 묶기, 버퍼 올림 수가 그대로다. 바뀌면 받는 값 번호가 오른다.
//==============================================================================
#[test]
fn followed_shadow_adds_no_gl_calls() {
	let Some(glow_context) = crate::core::glstatecache::tests::create_surfaceless_context() else {
		panic!("창 없는 GL 컨텍스트를 짓지 못함");
	};
	let _ = crate::core::glstatecache::attach(&glow_context);
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	renderer.set_async_program_build(false);
	let scene = create_scene(gl, &mut renderer);
	let mut shadow_map = ShadowMap::new(gl, 256).expect("그림자 판");
	shadow_map.set_character_shadow_enabled(gl, true);
	shadow_map.set_character_resolution(gl, 128);
	let mut shadow_atlas = ShadowAtlas::new(gl, 256, 128).expect("그림자 아틀라스");
	renderer.set_shadow(Some(&shadow_map), 0.7);
	renderer.set_local_shadows(Some(&shadow_atlas), 1.0);
	let aim = |shadow_map: &mut ShadowMap, shadow_atlas: &mut ShadowAtlas, renderer: &ToonRenderer, sun_direction: Vector3| {
		shadow_map.set_bias(0.5, 1.5);
		shadow_map.set_light_angular_radius(0.04);
		shadow_map.update_light_matrix(Vector3::zero(), sun_direction, 5.0, 0.5, 30.0);
		shadow_map.fit_character_light_matrix(&[CharacterShadowBounds { center: [0.0, 0.5, 0.0], radius: 1.0 }], sun_direction, 0.1);
		shadow_atlas.update_lights(&renderer.get_light_set().read_shadow_light_sources());
	};
	// 한 프레임의 (보통 그리기 수, 인스턴스 그리기 목록, 텍스처 유닛 고르기와 묶기 수, 올림 수).
	let count_frame = |renderer: &mut ToonRenderer, shadow_map: &ShadowMap, shadow_atlas: &ShadowAtlas| {
		let _ = crate::core::glstatecache::take_draw_record();
		let texture_before = crate::core::glstatecache::read_texture_call_count();
		let upload_before = UPLOAD_COUNTS.with(|counts| counts.get());
		let mut queue = ToonDrawQueue::new();
		queue.add_mesh(&scene.ground_mesh, &Matrix4::create_translation(0.0, -0.1, 0.0), ToonDrawOptions { receives_character_shadow: true, ..ToonDrawOptions::default() });
		queue.add_mesh(&scene.box_mesh, &Matrix4::create_translation(0.0, 0.5, 0.0), ToonDrawOptions { casts_character_shadow: true, ..ToonDrawOptions::default() });
		queue.draw_shadows(gl, renderer, shadow_map);
		queue.draw_local_shadows(gl, renderer, shadow_atlas);
		unsafe {
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(scene.framebuffer));
			crate::core::glstatecache::viewport(gl, 0, 0, SIZE, SIZE);
			gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
		}
		queue.draw(gl, renderer, &scene.camera);
		let texture_after = crate::core::glstatecache::read_texture_call_count();
		let upload_after = UPLOAD_COUNTS.with(|counts| counts.get());
		let upload_list: [u32; 5] = std::array::from_fn(|index| upload_after[index] - upload_before[index]);
		(crate::core::glstatecache::take_draw_record(), (texture_after.0 - texture_before.0, texture_after.1 - texture_before.1), upload_list)
	};
	let first_direction = Vector3::create(-0.4, -1.0, -0.3);
	aim(&mut shadow_map, &mut shadow_atlas, &renderer, first_direction);
	for _ in 0..3 {
		let _ = count_frame(&mut renderer, &shadow_map, &shadow_atlas);
	}
	let version = (shadow_map.get_shared_received().borrow().version, shadow_atlas.get_shared_received().borrow().version);
	let still_counts = count_frame(&mut renderer, &shadow_map, &shadow_atlas);
	aim(&mut shadow_map, &mut shadow_atlas, &renderer, first_direction);
	let repeated_counts = count_frame(&mut renderer, &shadow_map, &shadow_atlas);
	assert_eq!(repeated_counts, still_counts, "같은 값을 다시 정한 프레임은 GL 부름 수가 그대로");
	assert_eq!((shadow_map.get_shared_received().borrow().version, shadow_atlas.get_shared_received().borrow().version), version, "바뀐 것이 없으면 받는 값 번호가 그대로");
	assert!(still_counts.0 .0 > 0, "그리기를 센다");
	aim(&mut shadow_map, &mut shadow_atlas, &renderer, Vector3::create(0.4, -1.0, 0.3));
	assert_eq!(shadow_map.get_shared_received().borrow().version, version.0, "깊이를 다시 그리기 전에는 그린 때의 빛 그대로");
	let _ = count_frame(&mut renderer, &shadow_map, &shadow_atlas);
	assert!(shadow_map.get_shared_received().borrow().version > version.0, "새 빛으로 깊이를 그리면 받는 값 번호가 오른다");
	assert_eq!(unsafe { gl.get_error() }, 0, "GL 오류");
	shadow_map.destroy(gl);
	shadow_atlas.destroy(gl);
}

//==============================================================================
/// 그림자 판, 아틀라스, 툰 렌더러가 단계마다 그림자 항목을 따른다. (해상도, 받기 켬, 거르기 열쇠, 점광 한도, 패스 건너뛰기)
//==============================================================================
#[test]
fn toon_shadow_follows_quality_settings() {
	let Some(glow_context) = crate::core::glstatecache::tests::create_surfaceless_context() else {
		panic!("창 없는 GL 컨텍스트를 짓지 못함");
	};
	let _ = crate::core::glstatecache::attach(&glow_context);
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let maximum_texture_size = unsafe { glow::HasContext::get_parameter_i32(gl.get_glow_context_unchecked(), glow::MAX_TEXTURE_SIZE) };
	let limit = |resolution: i32| resolution.min(maximum_texture_size);
	// 엔진이 없으면 따르지 않고 처음 값. (그림자 판 2048, 아틀라스 2048 / 1024, 3x3 PCF, 받기 켬, 점광 8)
	let mut free_renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	let free_scene = create_scene(gl, &mut free_renderer);
	let mut free_shadow_map = ShadowMap::new_from_quality(gl).expect("그림자 판");
	free_shadow_map.set_update_mode(ShadowUpdateMode::Interval, 1);
	free_shadow_map.update_light_matrix(Vector3::zero(), Vector3::create(-0.4, -1.0, -0.3), 5.0, 0.5, 30.0);
	let mut free_shadow_atlas = ShadowAtlas::new_from_quality(gl).expect("그림자 아틀라스");
	free_shadow_atlas.set_update_mode(ShadowUpdateMode::Interval, 1);
	free_shadow_atlas.update_lights(&free_renderer.get_light_set().read_shadow_light_sources());
	let free_outcome = draw_frame(gl, &mut free_renderer, &free_scene, &free_shadow_map, &free_shadow_atlas);
	assert_eq!((free_shadow_map.get_resolution(), free_shadow_atlas.get_resolution(), free_shadow_atlas.get_tile_resolution()), (2048, 2048, 1024));
	assert_eq!((free_renderer.get_shadow_filter(), free_renderer.is_shadow_enabled(), free_renderer.is_local_shadow_enabled(), free_renderer.get_light_set().get_point_light_limit()), (ShadowFilter::Pcf3x3, true, true, 8));
	assert!(free_outcome.is_shadow_drawn && free_outcome.is_local_shadow_drawn, "엔진이 없으면 두 패스가 돈다");
	assert_eq!(free_outcome.shadow_bits, SOFT_SHADOW_BIT | SHADOW_COMPARE_BIT, "엔진이 없으면 3x3 PCF 몸");
	assert_eq!(free_outcome.error, 0, "엔진이 없을 때 GL 오류");

	// 엔진 자리에 품질 설정을 건다. (낮음에서 짓는다)
	let engine = Engine::new(EngineConfiguration::new());
	engine.get_quality_settings_mut().set_level(QualityLevel::Low);
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	let scene = create_scene(gl, &mut renderer);
	let mut shadow_map = ShadowMap::new_from_quality(gl).expect("그림자 판");
	shadow_map.set_update_mode(ShadowUpdateMode::Interval, 1);
	shadow_map.update_light_matrix(Vector3::zero(), Vector3::create(-0.4, -1.0, -0.3), 5.0, 0.5, 30.0);
	let mut shadow_atlas = ShadowAtlas::new_from_quality(gl).expect("그림자 아틀라스");
	shadow_atlas.set_update_mode(ShadowUpdateMode::Interval, 1);
	shadow_atlas.update_lights(&renderer.get_light_set().read_shadow_light_sources());
	let fixed_shadow_map = ShadowMap::new(gl, 512).expect("고정 해상도 판");
	assert_eq!((shadow_map.get_resolution(), shadow_atlas.get_resolution(), shadow_atlas.get_tile_resolution()), (1024, 1024, 512), "낮음에서 지은 판");
	assert!(shadow_map.is_quality_following(QualityItem::ShadowResolution) && !fixed_shadow_map.is_quality_following(QualityItem::ShadowResolution));
	// 단계 넷. (낮음은 해와 점광 그림자를 끄고 패스를 건너뛴다, 해상도는 패스가 돌 때 따른다)
	let expected_list = [
		(QualityLevel::Low, ShadowFilter::Hard, false, false, 4, 1024, (1024, 512)),
		(QualityLevel::Medium, ShadowFilter::Pcf3x3, true, true, 8, 2048, (2048, 1024)),
		(QualityLevel::High, ShadowFilter::Pcss16, true, true, 8, 2048, (2048, 1024)),
		(QualityLevel::Ultra, ShadowFilter::Pcss32, true, true, 8, limit(4096), (limit(4096), limit(2048))),
	];
	let mut medium_pixels = Vec::new();
	let mut pixels_list = Vec::new();
	for (level, shadow_filter, is_shadow_enabled, is_local_shadow_enabled, point_light_limit, resolution, atlas_resolution) in expected_list {
		engine.get_quality_settings_mut().set_level(level);
		let outcome = draw_frame(gl, &mut renderer, &scene, &shadow_map, &shadow_atlas);
		let name = format!("{:?}", level);
		assert_eq!((renderer.get_shadow_filter(), renderer.is_shadow_enabled(), renderer.is_local_shadow_enabled(), renderer.get_light_set().get_point_light_limit()), (shadow_filter, is_shadow_enabled, is_local_shadow_enabled, point_light_limit), "{} 렌더러 값", name);
		assert_eq!((outcome.is_shadow_drawn, outcome.is_local_shadow_drawn), (is_shadow_enabled, is_local_shadow_enabled), "{} 드리우개 패스", name);
		if is_shadow_enabled {
			assert_eq!(shadow_map.get_resolution(), resolution, "{} 해 그림자 해상도", name);
			let expected_bits = match shadow_filter {
				ShadowFilter::Hard => SHADOW_COMPARE_BIT,
				ShadowFilter::Pcf3x3 => SOFT_SHADOW_BIT | SHADOW_COMPARE_BIT,
				ShadowFilter::Pcss16 | ShadowFilter::Pcss32 => SOFT_SHADOW_BIT,
			};
			assert_eq!(outcome.shadow_bits, expected_bits, "{} 몸 프로그램 열쇠의 그림자 비트", name);
		}
		else {
			assert_eq!(outcome.shadow_bits, SOFT_SHADOW_BIT | SHADOW_COMPARE_BIT, "{} 받지 않으면 열쇠를 하나로 모은다", name);
		}
		if is_local_shadow_enabled {
			assert_eq!((shadow_atlas.get_resolution(), shadow_atlas.get_tile_resolution()), atlas_resolution, "{} 아틀라스 해상도", name);
		}
		assert!(outcome.is_sampler_released, "{} 그림자 유닛의 샘플러 객체를 풂", name);
		assert_eq!(outcome.error, 0, "{} GL 오류", name);
		assert_eq!(fixed_shadow_map.get_resolution(), 512, "{} 고정 해상도 판은 따르지 않는다", name);
		if level == QualityLevel::Medium {
			medium_pixels = outcome.pixels.clone();
		}
		pixels_list.push(outcome.pixels);
	}
	assert!(medium_pixels == free_outcome.pixels, "보통 단계 화면이 엔진 없는 렌더러(3x3 PCF, 2048)와 바이트까지 같다");
	assert!(pixels_list[0] != pixels_list[1], "낮음(그림자 끔)과 보통 화면이 다르다");
	assert!(pixels_list[2] != pixels_list[1], "PCSS 와 3x3 PCF 화면이 다르다");

	// 낮음에서 해 그림자만 켜면 Hard 거르기 몸. (부드러운 갈래를 지운다, 치우침 반지름 1)
	engine.get_quality_settings_mut().set_level(QualityLevel::Low);
	engine.get_quality_settings_mut().set_value(QualityValue::ShadowEnabled(true));
	let low_hard = draw_frame(gl, &mut renderer, &scene, &shadow_map, &shadow_atlas);
	assert!(low_hard.is_shadow_drawn && !low_hard.is_local_shadow_drawn, "낮음에 해 그림자를 켜면 해 드리우개만 그림");
	assert_eq!((low_hard.shadow_bits, shadow_map.get_resolution(), low_hard.error), (SHADOW_COMPARE_BIT, 1024, 0), "낮음 Hard 몸, 1024");
	assert!(low_hard.pixels != pixels_list[1], "Hard 와 3x3 PCF 화면이 다르다");
	engine.get_quality_settings_mut().clear_value(QualityItem::ShadowEnabled);

	// 설정 함수를 부르면 그 항목만 따르지 않는다.
	renderer.set_shadow_filter(ShadowFilter::Pcss32);
	shadow_map.set_resolution(gl, 512);
	shadow_atlas.set_resolution(gl, 1024, 256);
	renderer.get_light_set_mut().set_point_light_limit(2);
	assert!(!renderer.is_quality_following(QualityItem::ShadowFilter) && renderer.is_quality_following(QualityItem::ShadowEnabled));
	assert!(!shadow_map.is_quality_following(QualityItem::ShadowResolution) && !shadow_atlas.is_quality_following(QualityItem::LocalShadowResolution));
	assert!(!renderer.is_quality_following(QualityItem::PointLightLimit));
	engine.get_quality_settings_mut().set_level(QualityLevel::High);
	let fixed = draw_frame(gl, &mut renderer, &scene, &shadow_map, &shadow_atlas);
	assert_eq!((renderer.get_shadow_filter(), shadow_map.get_resolution(), shadow_atlas.get_resolution(), shadow_atlas.get_tile_resolution(), renderer.get_light_set().get_point_light_limit()), (ShadowFilter::Pcss32, 512, 1024, 256, 2), "따르지 않는 항목은 그대로");
	assert_eq!((fixed.shadow_bits, fixed.error), (SOFT_SHADOW_BIT, 0));
	// 다시 따르게 하면 다음 프레임에 지금 값이 걸린다.
	renderer.set_quality_following(QualityItem::ShadowFilter, true);
	renderer.set_quality_following(QualityItem::PointLightLimit, true);
	shadow_map.set_quality_following(QualityItem::ShadowResolution, true);
	shadow_atlas.set_quality_following(QualityItem::LocalShadowResolution, true);
	shadow_atlas.set_quality_following(QualityItem::LocalShadowTileResolution, true);
	let followed = draw_frame(gl, &mut renderer, &scene, &shadow_map, &shadow_atlas);
	assert_eq!((renderer.get_shadow_filter(), shadow_map.get_resolution(), shadow_atlas.get_resolution(), shadow_atlas.get_tile_resolution(), renderer.get_light_set().get_point_light_limit()), (ShadowFilter::Pcss16, 2048, 2048, 1024, 8), "다시 따름");
	assert!(followed.pixels == pixels_list[2] && followed.error == 0, "다시 따른 높음 화면이 처음 높음 화면과 같다");
	// 툰 기능 덜기: 품질 항목 ToonFeatureMask 를 다음 begin_frame 에 따른다. (덜지 않는 softShadow 는 버린다, 직접 걸면 따름을 끈다)
	let feature_mask_before = renderer.get_feature_quality_mask();
	engine.get_quality_settings_mut().set_value(QualityValue::ToonFeatureMask(ToonRenderer::read_feature_quality_mask(&["matcap", "softShadow"]).expect("기능 이름")));
	let reduced = draw_frame(gl, &mut renderer, &scene, &shadow_map, &shadow_atlas);
	let feature_mask_followed = renderer.get_feature_quality_mask();
	renderer.set_feature_quality_mask(0);
	assert_eq!((feature_mask_before, feature_mask_followed, renderer.get_feature_quality_mask(), renderer.is_quality_following(QualityItem::ToonFeatureMask), reduced.error), (0, (8 + 1048576 + 2097152) * 4194304, 0, false, 0), "툰 기능 덜기가 품질 항목 ToonFeatureMask 를 따름 (매트캡을 덜면 기대는 matcapTransform, matcapNormalTexture 도)");
	engine.get_quality_settings_mut().clear_value(QualityItem::ToonFeatureMask);
	// 받기를 끄는 설정 함수.
	renderer.set_shadow_enabled(false);
	renderer.set_local_shadow_enabled(false);
	let disabled = draw_frame(gl, &mut renderer, &scene, &shadow_map, &shadow_atlas);
	assert!(!disabled.is_shadow_drawn && !disabled.is_local_shadow_drawn && disabled.error == 0, "받기를 끄면 두 패스를 건너뜀");
	assert!(!renderer.is_quality_following(QualityItem::ShadowEnabled) && !renderer.is_quality_following(QualityItem::LocalShadowEnabled));
	shadow_map.destroy(gl);
	shadow_atlas.destroy(gl);
	fixed_shadow_map.destroy(gl);
	free_shadow_map.destroy(gl);
	free_shadow_atlas.destroy(gl);
	renderer.destroy(gl);
	free_renderer.destroy(gl);
}

//==============================================================================
/// 캐릭터 그림자 칸과 그림자 꿰뚫음이 단계마다 품질 항목을 따르고, 설정 함수를 부르면 따르지 않는다.
//==============================================================================
#[test]
fn character_shadow_follows_quality_settings() {
	let Some(glow_context) = crate::core::glstatecache::tests::create_surfaceless_context() else {
		panic!("창 없는 GL 컨텍스트를 짓지 못함");
	};
	let _ = crate::core::glstatecache::attach(&glow_context);
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let maximum_texture_size = unsafe { glow::HasContext::get_parameter_i32(gl.get_glow_context_unchecked(), glow::MAX_TEXTURE_SIZE) };
	// 엔진이 없으면 켰을 때 1024.
	let mut free_shadow_map = ShadowMap::new(gl, 256).expect("그림자 판");
	assert_eq!(free_shadow_map.get_character_resolution(), 0, "캐릭터 칸은 처음 꺼짐");
	free_shadow_map.set_character_shadow_enabled(gl, true);
	assert_eq!(free_shadow_map.get_character_resolution(), 1024, "엔진이 없으면 1024");
	free_shadow_map.destroy(gl);
	let engine = Engine::new(EngineConfiguration::new());
	engine.get_quality_settings_mut().set_level(QualityLevel::Medium);
	let mut shadow_map = ShadowMap::new(gl, 256).expect("그림자 판");
	shadow_map.set_character_shadow_enabled(gl, true);
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	assert!(shadow_map.is_quality_following(QualityItem::CharacterShadowResolution) && renderer.is_quality_following(QualityItem::ShadowPenetration), "처음에 품질 항목을 따름");
	let read_state = |renderer: &mut ToonRenderer, shadow_map: &ShadowMap| {
		renderer.follow_quality_settings();
		shadow_map.follow_quality_settings(gl);
		(shadow_map.get_resolution(), shadow_map.get_character_resolution(), renderer.is_shadow_extinction_enabled())
	};
	let mut state_list = Vec::new();
	for level in [QualityLevel::Low, QualityLevel::Medium, QualityLevel::High, QualityLevel::Ultra] {
		engine.get_quality_settings_mut().set_level(level);
		state_list.push(read_state(&mut renderer, &shadow_map));
	}
	assert_eq!(state_list, [(256, 0, false), (256, 0, true), (256, 1024, true), (256, 2048, true)], "단계마다의 장면 칸, 캐릭터 칸, 꿰뚫음");
	shadow_map.set_character_resolution(gl, 512);
	renderer.set_shadow_extinction_enabled(true);
	engine.get_quality_settings_mut().set_level(QualityLevel::Low);
	assert_eq!(read_state(&mut renderer, &shadow_map), (256, 512, true), "설정 함수로 정한 값은 단계를 따르지 않음");
	assert!(!shadow_map.is_quality_following(QualityItem::CharacterShadowResolution) && !renderer.is_quality_following(QualityItem::ShadowPenetration), "설정 함수는 따름을 끔");
	shadow_map.set_quality_following(QualityItem::CharacterShadowResolution, true);
	renderer.set_quality_following(QualityItem::ShadowPenetration, true);
	assert_eq!(read_state(&mut renderer, &shadow_map), (256, 0, false), "다시 따르면 낮음의 값");
	shadow_map.set_character_resolution(gl, 8);
	assert_eq!(shadow_map.get_character_resolution(), 0, "16 보다 작은 칸은 두지 않음");
	shadow_map.set_character_resolution(gl, 100000);
	assert!(shadow_map.get_character_resolution() > 0 && shadow_map.get_character_resolution() + shadow_map.get_resolution() <= maximum_texture_size, "두 칸의 합은 기기 텍스처 한도 안");
	shadow_map.set_character_shadow_enabled(gl, false);
	assert_eq!(shadow_map.get_character_resolution(), 0, "끄면 칸이 없음");
	shadow_map.destroy(gl);
	renderer.destroy(gl);
	assert_eq!(unsafe { glow::HasContext::get_error(gl.get_glow_context_unchecked()) }, 0, "GL 오류");
}

//==============================================================================
/// 그림자 판을 걸기 전에 미리 지으면 캐릭터 칸을 켠 첫 프레임이 프로그램을 짓지 않는다. (호출 안에서 짓는 길과 맡기는 길)
//==============================================================================
#[test]
fn prewarm_builds_character_shadow_variants() {
	let Some(glow_context) = crate::core::glstatecache::tests::create_surfaceless_context() else {
		panic!("창 없는 GL 컨텍스트를 짓지 못함");
	};
	let _ = crate::core::glstatecache::attach(&glow_context);
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let mut shadow_map = ShadowMap::new(gl, 256).expect("그림자 판");
	shadow_map.set_character_shadow_enabled(gl, true);
	shadow_map.set_character_resolution(gl, 256);
	shadow_map.update_light_matrix(Vector3::zero(), Vector3::create(-0.4, -1.0, -0.3), 5.0, 0.5, 30.0);
	shadow_map.update_character_light_matrix(Vector3::zero(), Vector3::create(-0.4, -1.0, -0.3), 1.0, 0.5, 30.0);
	for (is_prewarmed, is_forced_deferred) in [(false, false), (true, false), (true, true)] {
		let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
		renderer.set_async_program_build(false);
		let scene = create_scene(gl, &mut renderer);
		renderer.set_point_lights(&[]);
		let mut queue = ToonDrawQueue::new();
		queue.add_mesh(&scene.ground_mesh, &Matrix4::create_translation(0.0, -0.1, 0.0), ToonDrawOptions { receives_character_shadow: true, shadow_extinction: 3.0, ..ToonDrawOptions::default() });
		queue.add_mesh(&scene.box_mesh, &Matrix4::create_translation(0.0, 0.5, 0.0), ToonDrawOptions { casts_shadow: false, casts_character_shadow: true, ..ToonDrawOptions::default() });
		if is_prewarmed {
			FORCE_DEFERRED_PREWARM.with(|flag| flag.set(is_forced_deferred));
			let mut prewarm = renderer.prewarm_draw_queue_with_options(gl, &queue, &ToonProgramPrewarmOptions { character_shadow: true, ..ToonProgramPrewarmOptions::default() }).expect("미리 짓기");
			prewarm.wait(gl, &mut renderer);
			FORCE_DEFERRED_PREWARM.with(|flag| flag.set(false));
		}
		let before = BUILT_PROGRAM_COUNT.with(|count| count.get());
		renderer.set_shadow(Some(&shadow_map), 0.8);
		queue.draw_shadows(gl, &mut renderer, &shadow_map);
		unsafe {
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(scene.framebuffer));
			crate::core::glstatecache::viewport(gl, 0, 0, SIZE, SIZE);
		}
		queue.draw(gl, &mut renderer, &scene.camera);
		let built = BUILT_PROGRAM_COUNT.with(|count| count.get()) - before;
		assert_eq!(built == 0, is_prewarmed, "미리 짓기 {} (맡기는 길 {}) 뒤 캐릭터 칸을 켠 첫 프레임의 짓기 {}", is_prewarmed, is_forced_deferred, built);
		renderer.destroy(gl);
	}
	// 판을 먼저 걸고 칸을 켠 뒤 미리 지어도 첫 프레임이 짓지 않는다. (character_shadow 없이)
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	renderer.set_async_program_build(false);
	let scene = create_scene(gl, &mut renderer);
	renderer.set_point_lights(&[]);
	let mut late_shadow_map = ShadowMap::new(gl, 256).expect("그림자 판");
	renderer.set_shadow(Some(&late_shadow_map), 0.8);
	late_shadow_map.set_character_shadow_enabled(gl, true);
	late_shadow_map.set_character_resolution(gl, 256);
	let mut queue = ToonDrawQueue::new();
	queue.add_mesh(&scene.ground_mesh, &Matrix4::create_translation(0.0, -0.1, 0.0), ToonDrawOptions::default());
	queue.add_mesh(&scene.box_mesh, &Matrix4::create_translation(0.0, 0.5, 0.0), ToonDrawOptions { casts_shadow: false, casts_character_shadow: true, ..ToonDrawOptions::default() });
	let mut prewarm = renderer.prewarm_draw_queue(gl, &queue);
	prewarm.wait(gl, &mut renderer);
	let before = BUILT_PROGRAM_COUNT.with(|count| count.get());
	queue.draw_shadows(gl, &mut renderer, &late_shadow_map);
	unsafe {
		crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(scene.framebuffer));
		crate::core::glstatecache::viewport(gl, 0, 0, SIZE, SIZE);
	}
	queue.draw(gl, &mut renderer, &scene.camera);
	assert_eq!(BUILT_PROGRAM_COUNT.with(|count| count.get()) - before, 0, "건 뒤에 칸을 켜고 미리 지은 첫 프레임은 짓지 않는다");
	renderer.destroy(gl);
	late_shadow_map.destroy(gl);
	shadow_map.destroy(gl);
	assert_eq!(unsafe { glow::HasContext::get_error(gl.get_glow_context_unchecked()) }, 0, "GL 오류");
}

//==============================================================================
/// 스키닝 렌더러와 사람 피부 렌더러가 거르기마다 본 패스 프로그램을 바꾸고 받기 켬을 따른다. (대체 원본은 그대로)
//==============================================================================
#[test]
fn skinned_shadow_follows_quality_settings() {
	let Some(glow_context) = crate::core::glstatecache::tests::create_surfaceless_context() else {
		panic!("창 없는 GL 컨텍스트를 짓지 못함");
	};
	let _ = crate::core::glstatecache::attach(&glow_context);
	let gl: &GlContext = GlContext::from_context(&glow_context);
	const FLAT_FRAGMENTSHADER_SOURCE: &str = "#version 300 es
precision highp float;
out vec4 outputColor;
void main() {
	outputColor = vec4(1.0, 0.5, 0.2, 1.0);
}";
	let engine = Engine::new(EngineConfiguration::new());
	engine.get_quality_settings_mut().set_level(QualityLevel::Medium);
	let mut skinned_renderer = SkinnedModelRenderer::new(gl, None, None).expect("스키닝 렌더러");
	let flat_renderer = SkinnedModelRenderer::new(gl, Some(FLAT_FRAGMENTSHADER_SOURCE), None).expect("대체 원본 렌더러");
	let human_skin_renderer = HumanSkinRenderer::new(gl).expect("사람 피부 렌더러");
	let read_active = |renderer: &SkinnedModelRenderer| {
		renderer.follow_quality_settings();
		renderer.get_active_shader_program(gl)
	};
	// 보통: 기본 프로그램 그대로.
	let medium_program = read_active(&skinned_renderer);
	assert!(Rc::ptr_eq(&medium_program, &skinned_renderer.get_shader_program()), "보통은 기본 프로그램");
	assert!(skinned_renderer.is_shadow_enabled() && skinned_renderer.get_shadow_filter() == ShadowFilter::Pcf3x3);
	// 낮음: Hard 변형, 받기 끔.
	engine.get_quality_settings_mut().set_level(QualityLevel::Low);
	let hard_program = read_active(&skinned_renderer);
	assert!(!Rc::ptr_eq(&hard_program, &skinned_renderer.get_shader_program()), "낮음은 Hard 변형");
	assert!(!skinned_renderer.is_shadow_enabled(), "낮음은 받기 끔");
	assert_eq!(skinned_renderer.get_shadow_filter_radius(), 1.0);
	// 높음과 매우 높음: 같은 PCSS 변형.
	engine.get_quality_settings_mut().set_level(QualityLevel::High);
	let pcss_program = read_active(&skinned_renderer);
	engine.get_quality_settings_mut().set_level(QualityLevel::Ultra);
	let ultra_program = read_active(&skinned_renderer);
	assert!(!Rc::ptr_eq(&pcss_program, &hard_program) && !Rc::ptr_eq(&pcss_program, &skinned_renderer.get_shader_program()), "높음은 PCSS 변형");
	assert!(Rc::ptr_eq(&pcss_program, &ultra_program), "PCSS 16 과 32 는 같은 변형");
	assert!(skinned_renderer.is_shadow_enabled() && skinned_renderer.get_shadow_filter_radius() == 1.5);
	// 변형 이름이 없는 대체 원본은 어느 거르기든 처음 프로그램.
	assert!(Rc::ptr_eq(&read_active(&flat_renderer), &flat_renderer.get_shader_program()), "대체 원본은 그대로");
	// 사람 피부 렌더러도 같은 거르기를 따른다.
	human_skin_renderer.follow_quality_settings();
	let human_program = human_skin_renderer.get_active_shader_program(gl);
	assert!(!Rc::ptr_eq(&human_program, &human_skin_renderer.get_shader_program()), "사람 피부도 PCSS 변형");
	assert!(human_skin_renderer.is_quality_following(QualityItem::ShadowFilter) && human_skin_renderer.is_quality_following(QualityItem::SkinShadowSampleCount));
	// 설정 함수를 부르면 따르지 않고, 다시 따르면 지금 값.
	skinned_renderer.set_shadow_filter(ShadowFilter::Hard);
	engine.get_quality_settings_mut().set_level(QualityLevel::Medium);
	assert!(Rc::ptr_eq(&read_active(&skinned_renderer), &hard_program), "설정한 거르기는 단계를 따르지 않는다");
	skinned_renderer.set_quality_following(QualityItem::ShadowFilter, true);
	assert!(Rc::ptr_eq(&read_active(&skinned_renderer), &skinned_renderer.get_shader_program()), "다시 따르면 보통의 기본 프로그램");
	assert_eq!(unsafe { glow::HasContext::get_error(gl.get_glow_context_unchecked()) }, 0, "GL 오류");
}
