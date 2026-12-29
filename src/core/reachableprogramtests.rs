//==============================================================================
//! 나중에 지을 수 있는 셰이더가 처음에 다 적히는지의 시험. (reachableprogram.rs)
//! - GPU 없이 빈 장치(NullDevice)로 엔진의 클래스를 지어 그리고, 그때 적힌 것(지은 것과 나중에 지을 수 있다고 알린 것)을 굳힌다. 그 뒤 품질의 단계와 항목, 창의 크기와 배율을 흔들며 그려,
//!   지은 프로그램이 모두 굳힌 것 안에 드는지 본다. 빠지면 프로그램의 이름과 그때의 상황을 말하고 실패한다.
//! - 적는 품질은 네 단계를 다 해 본다. 낮은 품질로 적은 꾸러미로 높은 품질을 골라도 그려져야 한다.
//! - program_sites_are_listed 는 프로그램을 짓는 자리의 수를 표와 견준다. 위의 시험이 짓지 않는 새 클래스를 더한 사람이 적기를 빠뜨리지 않게 한다.
//! - 실행: cargo test --lib reachableprogram
//==============================================================================
use crate::core::engine::{Engine, EngineConfiguration, EngineRunner};
use crate::core::glcontext::GlContext;
use crate::core::graphic::{BlendMode, Graphic};
use crate::core::graphicsdevice::NullDevice;
use crate::core::image::Image;
use crate::core::qualitysettings::*;
use crate::core::reachableprogram::capture::{self, SourcePair};
use crate::core::scene::{Scene, SceneBase};
use crate::platform::nativeframe::{create_device_graphic, NativeFrame};
use crate::*;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::rc::Rc;

/// 그리는 판의 크기. (픽셀)
const SIZE: [i32; 2] = [96, 64];
/// 무작위로 섞어 보는 품질 값 한 벌의 수. (장면마다)
const MIXED_STATE_COUNT: usize = 24;

//==============================================================================
/// 굳힌 것과 견주는 것.
//==============================================================================
struct CoverageCheck {
	recorded_set: HashSet<SourcePair>,
	missing_table: BTreeMap<String, String>,
	built_count: usize,
}

impl CoverageCheck {
	//==============================================================================
	/// 지금까지 적힌 것을 굳히기. (capture::begin 뒤에 적을 것을 그린 다음, 그 뒤로는 적기를 켜지 않은 게임처럼 돈다)
	//==============================================================================
	fn freeze() -> CoverageCheck {
		let captured = capture::take();
		capture::watch_built();
		let recorded_set = captured.reachable_table.into_keys().chain(captured.built_list.into_iter().map(|(pair, _)| pair)).collect();
		CoverageCheck { recorded_set, missing_table: BTreeMap::new(), built_count: 0 }
	}

	//==============================================================================
	/// 굳힌 뒤에 지은 것 보기. (빠진 것은 이름마다 처음 본 상황을 남긴다)
	//==============================================================================
	fn check(&mut self, situation: &str) {
		for (pair, label) in capture::take().built_list {
			self.built_count += 1;
			if !self.recorded_set.contains(&pair) {
				self.missing_table.entry(label).or_insert_with(|| String::from(situation));
			}
		}
	}

	//==============================================================================
	/// 끝내고 빠진 것의 글 받기. (프로그램의 이름과 처음 본 상황, 받기도 끝낸다)
	//==============================================================================
	fn finish(self, scene_name: &str) -> Vec<String> {
		capture::end();
		println!("{}: 적힌 것 {} 짝, 굳힌 뒤에 지은 것 {} 번", scene_name, self.recorded_set.len(), self.built_count);
		self.missing_table.iter().map(|(label, situation)| format!("  {}\n    장면: {}\n    상황: {}", label, scene_name, situation)).collect()
	}
}

//==============================================================================
/// 빠진 것이 있으면 실패.
//==============================================================================
fn assert_nothing_missing(missing_list: Vec<String>) {
	assert!(missing_list.is_empty(), "적는 실행이 적지 않은 셰이더를 {} 개 지었다. 짓는 클래스에서 reachableprogram::note_once 로 적는다. (core/reachableprogram.rs 머리말)\n{}", missing_list.len(), missing_list.join("\n"));
}

//==============================================================================
/// 되풀이해도 같은 무작위 수. (xorshift)
//==============================================================================
struct Random(u32);

impl Random {
	fn pick(&mut self, count: usize) -> usize {
		self.0 ^= self.0 << 13;
		self.0 ^= self.0 >> 17;
		self.0 ^= self.0 << 5;
		self.0 as usize % count
	}
}

//==============================================================================
/// 품질 항목 하나가 가져 볼 값. (네 단계의 표에 든 것과, 켬과 끔이나 고르는 것이면 그 모두)
//==============================================================================
fn list_item_values(item: QualityItem) -> Vec<QualityValue> {
	let mut value_list: Vec<QualityValue> = QualityLevel::ALL.iter().map(|level| QualityValues::from_level(*level).get_value(item)).collect();
	let mut values = QualityValues::default();
	match values.get_value(item) {
		QualityValue::ShadowFilter(_) => value_list.extend([ShadowFilter::Hard, ShadowFilter::Pcf3x3, ShadowFilter::Pcss16, ShadowFilter::Pcss32].map(QualityValue::ShadowFilter)),
		QualityValue::AmbientOcclusionMethod(_) => value_list.extend([AmbientOcclusionMethod::Standard, AmbientOcclusionMethod::Light].map(QualityValue::AmbientOcclusionMethod)),
		QualityValue::FrontHairShadowPath(_) => value_list.extend([FrontHairShadowPath::Mesh, FrontHairShadowPath::ScreenSpace].map(QualityValue::FrontHairShadowPath)),
		QualityValue::PointLightLimit(_) => value_list.extend((0..=8).map(QualityValue::PointLightLimit)),
		QualityValue::BloomResolutionScale(_) => value_list.extend([0.25, 0.5, 1.0].map(QualityValue::BloomResolutionScale)),
		QualityValue::BackdropBlurResolutionScale(_) => value_list.extend([0.1, 0.25, 0.5, 1.0].map(QualityValue::BackdropBlurResolutionScale)),
		QualityValue::ScreenSpaceReflectionResolutionScale(_) => value_list.extend([0.5, 1.0].map(QualityValue::ScreenSpaceReflectionResolutionScale)),
		QualityValue::GlareStreakCount(_) => value_list.extend([0, 2, 6].map(QualityValue::GlareStreakCount)),
		_ => {}
	}
	// 켜고 끄는 항목은 값의 이름을 다 적지 않아도 두 단계 가운데 하나가 다른 쪽이다. 모두 같은 항목은 뒤집은 것을 더한다.
	value_list.extend(read_flipped_value(value_list[0]));
	let mut known_list: Vec<QualityValue> = Vec::new();
	for value in value_list {
		values.set_value(value);
		if !known_list.contains(&value) {
			known_list.push(value);
		}
	}
	known_list
}

//==============================================================================
/// 켜고 끄는 항목이면 뒤집은 값. (JSON 의 참과 거짓으로 가른다)
//==============================================================================
fn read_flipped_value(value: QualityValue) -> Option<QualityValue> {
	let item = value.get_item();
	let mut quality_settings = QualitySettings::new(QualityLevel::Medium, &[value]);
	let data: serde_json::Value = serde_json::from_str(&quality_settings.to_json()).ok()?;
	let flag = data["values"][item.as_str()].as_bool()?;
	quality_settings.apply_json(&serde_json::json!({ "values": { item.as_str(): !flag } }).to_string()).ok()?;
	Some(quality_settings.get_value(item))
}

//==============================================================================
/// 품질을 흔들며 그리기. (단계 넷, 항목마다의 값, 무작위로 섞은 값)
///
/// # 인자
/// - `engine`: 전역 엔진.
/// - `check`: 견주는 것.
/// - `random`: 무작위 수.
/// - `draw`: 한 프레임 그리기.
//==============================================================================
fn shake_quality(engine: &Engine, check: &mut CoverageCheck, random: &mut Random, draw: &mut dyn FnMut()) {
	for level in QualityLevel::ALL {
		engine.get_quality_settings_mut().set_level(level);
		draw();
		draw();
		check.check(&format!("품질 단계 {}", level.as_str()));
	}
	for level in [QualityLevel::Low, QualityLevel::High] {
		engine.get_quality_settings_mut().set_level(level);
		for item in QualityItem::ALL {
			for value in list_item_values(item) {
				engine.get_quality_settings_mut().set_value(value);
				draw();
				check.check(&format!("품질 단계 {} 에서 {:?}", level.as_str(), value));
			}
			engine.get_quality_settings_mut().clear_value(item);
		}
	}
	for _ in 0..MIXED_STATE_COUNT {
		engine.get_quality_settings_mut().clear_all_values();
		engine.get_quality_settings_mut().set_level(QualityLevel::ALL[random.pick(4)]);
		let mut situation = String::from("섞은 품질");
		for item in QualityItem::ALL {
			let value_list = list_item_values(item);
			let value = value_list[random.pick(value_list.len())];
			engine.get_quality_settings_mut().set_value(value);
			situation.push_str(&format!(" {:?}", value));
		}
		draw();
		draw();
		check.check(&situation);
	}
	engine.get_quality_settings_mut().clear_all_values();
}

//==============================================================================
/// 2D 를 고루 그리는 씬. (묶어 그리기, 섞기, 파티클이 아닌 모든 2D 와 뒤 흐림)
//==============================================================================
struct PictureScene {
	scene_base: SceneBase,
	image: Rc<Image>,
	draw_count: Rc<Cell<u32>>,
}

impl Scene for PictureScene {
	fn get_scene_base(&self) -> &SceneBase {
		&self.scene_base
	}

	fn get_scene_base_mut(&mut self) -> &mut SceneBase {
		&mut self.scene_base
	}

	fn draw(&mut self, graphic: &mut Graphic) {
		self.draw_count.set(self.draw_count.get() + 1);
		graphic.draw_image(&self.image, Vector2::create(4.0, 4.0), Vector2::create(16.0, 16.0));
		graphic.set_blend_mode(BlendMode::Overlay);
		graphic.draw_circle(Vector2::create(20.0, 20.0), 12.0);
		graphic.set_blend_mode(BlendMode::Normal);
		for (index, sigma) in [0.5, 3.0, 9.0, 40.0].into_iter().enumerate() {
			graphic.draw_backdrop_blur(Rect::create(4.0, 10.0, 40.0, 24.0), if index % 2 == 0 { 5.0 } else { 0.0 }, sigma);
		}
		graphic.set_blend_mode(BlendMode::SourceIn);
		graphic.draw_backdrop_blur(Rect::create(4.0, 10.0, 40.0, 24.0), 5.0, 6.0);
		graphic.set_blend_mode(BlendMode::Normal);
	}
}

//==============================================================================
/// 창 없이 플랫폼의 프레임 고리를 도는 것.
//==============================================================================
struct WindowPlatform {
	engine_runner: EngineRunner,
	native_frame: NativeFrame,
	window_size: [u32; 2],
}

impl WindowPlatform {
	//==============================================================================
	/// 한 프레임. (데스크탑의 update_frame 과 같은 차례)
	//==============================================================================
	fn run_frame(&mut self) {
		let [width, height] = self.window_size;
		if self.native_frame.take_resize_request(&self.engine_runner.engine) {
			self.native_frame.resize(&mut self.engine_runner, width, height, 1.0, 0.0);
		}
		self.native_frame.begin_device_frame(&self.engine_runner, width, height);
		self.native_frame.update_engine(&mut self.engine_runner);
		self.native_frame.present_render_scaled(&self.engine_runner, width, height);
		self.native_frame.end_device_frame(&self.engine_runner);
	}
}

//==============================================================================
/// 창의 크기와 비와 배율, 화면의 표본 수, 2D 의 품질을 흔들어도 새 셰이더가 나오지 않는다.
//==============================================================================
#[test]
fn window_and_picture_stay_inside_the_record() {
	let mut missing_list = Vec::new();
	for (index, level) in QualityLevel::ALL.into_iter().enumerate() {
		capture::begin();
		let draw_count = Rc::new(Cell::new(0));
		let mut engine_configuration = EngineConfiguration::new();
		engine_configuration.quality_level = Some(level);
		engine_configuration.max_canvas_aspect_ratio = 2.0;
		// 화면 MSAA 길 둘. (창이 맡거나 엔진 화면 판이 맡는다)
		engine_configuration.screen_msaa_path = if index % 2 == 0 { ScreenMsaaPath::Canvas } else { ScreenMsaaPath::Engine };
		let scene = PictureScene { scene_base: SceneBase::new(), image: Image::create_from_pixels(4, 4, vec![200; 64]), draw_count: draw_count.clone() };
		let mut engine_runner = EngineRunner::new(Engine::new(engine_configuration), Box::new(scene));
		// 적는 기계의 화면은 멀티샘플이 아니다. 뒤에서 멀티샘플인 화면으로 바꿔 본다.
		let window_size = [96, 64];
		engine_runner.attach_graphic(create_device_graphic(Box::new(NullDevice::new(1)), window_size, false, ColorSpace::Gamma).expect("그래픽"));
		let mut platform = WindowPlatform { engine_runner, native_frame: NativeFrame::new(), window_size };
		platform.native_frame.resize(&mut platform.engine_runner, window_size[0], window_size[1], 1.0, 0.0);
		platform.engine_runner.apply_pending_scenes();
		for _ in 0..200 {
			platform.run_frame();
			if draw_count.get() > 1 {
				break;
			}
			std::thread::sleep(std::time::Duration::from_millis(5));
		}
		assert!(draw_count.get() > 1, "씬이 그려지지 않았다");
		let mut check = CoverageCheck::freeze();
		for (window_size, scale_factor) in [([200, 60], 1.0), ([60, 200], 1.0), ([1, 1], 1.0), ([320, 200], 2.5), ([96, 64], 1.0)] {
			platform.window_size = window_size;
			platform.native_frame.resize(&mut platform.engine_runner, window_size[0], window_size[1], scale_factor, 0.0);
			platform.run_frame();
			platform.run_frame();
			check.check(&format!("창의 크기 {:?} 배율 {}", window_size, scale_factor));
		}
		// 표본 수가 다른 화면의 기계.
		platform.engine_runner.attach_graphic(create_device_graphic(Box::new(NullDevice::new(4)), platform.window_size, false, ColorSpace::Gamma).expect("그래픽"));
		platform.run_frame();
		platform.run_frame();
		check.check("멀티샘플인 화면");
		let engine = platform.engine_runner.engine;
		shake_quality(engine, &mut check, &mut Random(7 + index as u32), &mut || platform.run_frame());
		missing_list.extend(check.finish(&format!("창과 2D, 적은 품질 {}", level.as_str())));
	}
	assert_nothing_missing(missing_list);
}

//==============================================================================
/// 텍스처 칸이 적은 기계에서 적어도, 칸이 많은 기계의 묶어 그리기 셰이더가 적힌다. 뒤에서 짓지 못하는 기계의 미리 짓기도 적힌다.
//==============================================================================
#[test]
fn machine_limits_do_not_hide_programs() {
	capture::begin();
	let mut small_device = NullDevice::new(1);
	small_device.set_limits_for_test(|limits| {
		limits.maximum_fragment_samplers = 8;
		limits.has_parallel_program_build = false;
	});
	let warmed_source: [ShaderWarmerSource; 1] = [("#version 300 es\nvoid main() {}\n", "#version 300 es\nvoid main() {}\n", &[])];
	let mut graphic = Graphic::new_with_context(GlContext::new_installed(Box::new(small_device), [64, 64]), false, ColorSpace::Gamma).expect("그래픽");
	assert!(ShaderWarmer::new(graphic.get_gl(), &warmed_source).is_finished());
	graphic.begin_device_frame(64, 64);
	graphic.draw_rect(Rect::create(0.0, 0.0, 8.0, 8.0));
	graphic.flush_batch();
	let mut check = CoverageCheck::freeze();
	let mut large_device = NullDevice::new(4);
	large_device.set_limits_for_test(|limits| limits.has_parallel_program_build = true);
	let mut graphic = Graphic::new_with_context(GlContext::new_installed(Box::new(large_device), [64, 64]), false, ColorSpace::Gamma).expect("그래픽");
	let _shader_warmer = ShaderWarmer::new(graphic.get_gl(), &warmed_source);
	graphic.begin_device_frame(64, 64);
	graphic.draw_rect(Rect::create(0.0, 0.0, 8.0, 8.0));
	graphic.flush_batch();
	check.check("한도가 큰 기계");
	assert!(check.built_count >= 3, "기본, 묶어 그리기, 미리 짓기를 지었다: {}", check.built_count);
	assert_nothing_missing(check.finish("기계의 한도"));
}

//==============================================================================
/// 3D 장면의 내용. (게임이 고르는 것이라 흔들지 않는다)
//==============================================================================
#[derive(Clone, Copy, Debug)]
struct Content {
	has_environment: bool,
	has_reflection_probes: bool,
	has_light_probes: bool,
	has_lightmap: bool,
	has_character_shadow: bool,
	has_screen_outline: bool,
	has_post_process: bool,
	is_ambient_occlusion_colored: bool,
	is_lod_cross_faded: bool,
	color_space: ColorSpace,
}

//==============================================================================
/// 3D 장면이 쥐는 것.
//==============================================================================
struct World {
	content: Content,
	/// 그린 프레임의 수. (적는 두 프레임 뒤로는 LOD 의 단계를 바꾸고 창의 크기를 바꾼다)
	frame_index: usize,
	renderer: ToonRenderer,
	skinned_model_renderer: SkinnedModelRenderer,
	skin_renderer: HumanSkinRenderer,
	mesh: ToonMesh,
	instance_buffer: ToonInstanceBuffer,
	/// 행렬을 정점 조각이 짓는 꼴. (뿌리기)
	composed_instance_buffer: ToonInstanceBuffer,
	texture: GlTexture,
	fox: SkinnedModel,
	shadow_map: ShadowMap,
	shadow_atlas: ShadowAtlas,
	post_process: PostProcessStack,
	screen_outline: ScreenOutline,
	environment_map: Option<EnvironmentMap>,
	reflection_probes: Option<ReflectionProbeGroup>,
	custom_light_set: ToonLightSet,
	toon_material: ToonMaterial,
	lit_material: LitMaterial,
	textured_material: LitMaterial,
	cutout_material: LitMaterial,
	skin_material: SkinMaterial,
	unlit_material: UnlitMaterial,
	legacy_material: LegacyLitMaterial,
}

//==============================================================================
/// 장면 빛의 내용 걸기.
//==============================================================================
fn fill_light_environment(gl: &GlContext, light_environment: &mut LightEnvironment, world_content: &Content, environment_map: Option<&EnvironmentMap>, reflection_probes: Option<&ReflectionProbeGroup>) {
	light_environment.set_light([-0.4, -1.0, -0.3], [1.0; 3], [0.3; 3], [0.2; 3]);
	light_environment.set_fill_light([0.5, -0.2, 0.4], [0.1, 0.1, 0.2]);
	light_environment.set_fog([0.5; 3], 5.0, 20.0);
	// 앞의 것부터 세면 꼴이 하나씩 는다. (점광 수의 한도가 변형을 가른다)
	light_environment.set_point_lights(&[
		ToonPointLight { position: [1.0, 1.0, 1.0], color: [1.0, 0.8, 0.6], casts_shadow: true, ..ToonPointLight::default() },
		ToonPointLight { position: [-1.0, 1.0, 1.0], color: [0.2, 0.8, 0.6], range: 5.0, ..ToonPointLight::default() },
		ToonPointLight { position: [0.0, 1.0, 1.0], color: [0.2, 0.2, 0.6], range: 5.0, decay: 2.0, direction: Some([0.0, -1.0, 0.0]), casts_shadow: true, ..ToonPointLight::default() },
	]);
	light_environment.set_environment_map(environment_map);
	light_environment.set_reflection_probes(reflection_probes);
	if environment_map.is_some() {
		light_environment.set_indirect_mode(IndirectMode::SphericalHarmonics);
		light_environment.set_sky_visible(true);
		// 흐린 배경은 반사를 끈 품질에서도 반사 큐브를 짓게 한다. 짓지 않는 장면도 둔다.
		light_environment.set_sky_blur(if world_content.has_reflection_probes { 0.0 } else { 0.4 });
	}
	if world_content.has_light_probes {
		let light_probes = LightProbeGroup::new(LightProbeGroupOptions { minimum: [-1.0; 3], maximum: [1.0; 3], spacing: [2.0; 3], ..LightProbeGroupOptions::default() });
		light_probes.set_probe_harmonics(0, Some(&SphericalHarmonics::create_from_function(|_| [0.25; 3], 8, 4)));
		light_environment.set_light_probes(Some(&light_probes));
	}
	if world_content.has_lightmap {
		light_environment.set_lightmaps(&[Lightmap::create_from_pixels(gl, 1, 1, &[1.0, 2.0, 0.5, 1.0], Some(&[160, 128, 192, 255])).expect("라이트맵")]);
	}
}

impl World {
	//==============================================================================
	/// 짓기. (적는 실행과 흔드는 동안 같은 것을 쓴다)
	//==============================================================================
	fn new(gl: &GlContext, content: Content) -> World {
		let color_space = content.color_space;
		let mut renderer = ToonRenderer::new_with_options(gl, ToonRendererOptions { color_space }).expect("툰 렌더러");
		renderer.set_hdr_output(true);
		let mut builder = MeshBuilder::new();
		builder.add_part(&create_box_geometry(1.0, 1.0, 1.0), &Matrix4::create_identity(), "#ffffff", ToonPartOptions::default());
		let mesh = renderer.create_mesh(gl, &builder.read_arrays()).expect("상자");
		let instance_layout = renderer.create_instance_layout(&[("instanceMatrix", 16), ("instanceTint", 4)]).expect("인스턴스 꼴");
		let instance_data: Vec<f32> = Matrix4::create_identity().elements.into_iter().chain([1.0; 4]).collect();
		let instance_buffer = renderer.create_instance_buffer(gl, &instance_layout, &instance_data, ToonBufferUsage::Static).expect("인스턴스 버퍼");
		let composed_layout = InstanceLayout3D::new_with_matrix_chunk(&[("instancePlacement", 4)], String::from("mat4 readInstanceMatrix(mat4 objectMatrix, vec3 localPosition) {\n\tinstanceFade = 1.0;\n\treturn mat4(vec4(1.0, 0.0, 0.0, 0.0), vec4(0.0, 1.0, 0.0, 0.0), vec4(0.0, 0.0, 1.0, 0.0), vec4(objectMatrix[3].xyz + instancePlacement.xyz, 1.0));\n}\n")).expect("행렬 조각이 있는 꼴");
		let composed_instance_buffer = renderer.create_instance_buffer(gl, &composed_layout, &[0.0; 4], ToonBufferUsage::Static).expect("인스턴스 버퍼");
		let texture = renderer.create_texture(gl, 1, 1, &[255; 4], ToonTextureOptions::default()).expect("텍스처");
		let environment_map = content.has_environment.then(|| EnvironmentMap::create_from_sky(gl, ProceduralSky::new(), EnvironmentMapOptions { resolution: 16, ..EnvironmentMapOptions::default() }).expect("환경맵"));
		let reflection_probes = content.has_reflection_probes.then(|| {
			let reflection_probes = ReflectionProbeGroup::new(gl, 16).expect("프로브 무리");
			reflection_probes.add_probe(ReflectionProbeOptions { position: [0.0; 3], minimum: [-2.0; 3], maximum: [2.0; 3], blend_distance: 0.5, ..ReflectionProbeOptions::default() });
			reflection_probes
		});
		fill_light_environment(gl, renderer.get_light_set_mut().get_light_environment_mut(), &content, environment_map.as_ref(), reflection_probes.as_ref());
		let light_response = renderer.get_light_set_mut().get_light_response_mut();
		light_response.set_rim_light([0.3; 3], 4.0, 0.4, 0.5);
		if content.has_environment {
			light_response.set_environment_diffuse(true);
		}
		if content.has_light_probes {
			light_response.set_light_probe_diffuse(true);
		}
		if content.has_lightmap {
			light_response.set_lightmap_diffuse(true);
		}
		let mut custom_light_set = ToonLightSet::new();
		custom_light_set.get_light_environment_mut().set_point_lights(&[ToonPointLight { position: [0.0, 2.0, 0.0], color: [1.0; 3], decay: 1.0, ..ToonPointLight::default() }]);
		let mut shadow_map = ShadowMap::new(gl, 64).expect("그림자 판");
		shadow_map.set_character_shadow_enabled(gl, content.has_character_shadow);
		renderer.set_shadow(Some(&shadow_map), 0.8);
		let shadow_atlas = ShadowAtlas::new(gl, 64, 16).expect("아틀라스");
		renderer.set_local_shadows(Some(&shadow_atlas), 1.0);
		let mut skinned_model_renderer = SkinnedModelRenderer::new(gl, None, None).expect("스킨 모형 렌더러");
		skinned_model_renderer.set_shadow(Some(&shadow_map), 0.8);
		fill_light_environment(gl, skinned_model_renderer.get_light_environment_mut(), &content, environment_map.as_ref(), reflection_probes.as_ref());
		let mut skin_renderer = HumanSkinRenderer::new(gl).expect("사람 피부 렌더러");
		skin_renderer.set_shadow(Some(&shadow_map), 0.8);
		let fox_bytes = std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/assets/ancientmountain/fox.glb")).expect("모형 파일");
		let fox = SkinnedModel::load_from_bytes_with_color_space(gl, &fox_bytes, None, color_space).expect("모형");
		let mut post_process = PostProcessStack::new_with_options(gl, SIZE[0], SIZE[1], PostProcessStackOptions { color_space, use_stencil: true, ..PostProcessStackOptions::default() }).expect("후처리");
		post_process.set_bloom(true, 0.5, 0.8, 1.4);
		post_process.set_glare(GlareSettings { is_enabled: true, ..post_process.get_glare() });
		post_process.set_depth_rim(&DepthRimSettings { is_enabled: true, ..DepthRimSettings::default() });
		post_process.set_screen_reflection(&ScreenReflectionSettings { is_enabled: true, ..post_process.get_screen_reflection() });
		if content.is_ambient_occlusion_colored {
			post_process.set_ambient_occlusion_color([0.2, 0.1, 0.0]);
		}
		if content.is_lod_cross_faded {
			LodGroup::new().set_fade_mode(LodFadeMode::CrossFade);
		}
		let lit_material = LitMaterial::new_with_options(LitMaterialOptions { metallic_factor: 0.9, roughness_factor: 0.2, ..LitMaterialOptions::default() });
		let textured_material = LitMaterial::new_with_options(LitMaterialOptions { base_color_texture: Some(texture), normal_texture: Some(texture), metallic_roughness_texture: Some(texture), occlusion_texture: Some(texture), emissive_texture: Some(texture), shadow_extinction: 0.5, ..LitMaterialOptions::default() });
		let cutout_material = LitMaterial::new_with_options(LitMaterialOptions { base_color_texture: Some(texture), cull_mode: CullMode::Off, ..LitMaterialOptions::default() });
		cutout_material.get_material_base().set_alpha_cutoff(0.5);
		World {
			content,
			frame_index: 0,
			mesh,
			instance_buffer,
			composed_instance_buffer,
			texture,
			fox,
			shadow_map,
			shadow_atlas,
			post_process,
			screen_outline: ScreenOutline::new_with_options(gl, ScreenOutlineOptions { color_space }).expect("바깥선"),
			environment_map,
			reflection_probes,
			custom_light_set,
			toon_material: ToonMaterial::new(ToonMaterialChunks { surface_chunk: String::from("void applySurface(inout ToonSurface surface) {\n\tsurface.color *= 0.5;\n}\n"), vertex_chunk: String::from("void applyVertex(inout ToonVertex vertex) {\n}\n"), ..ToonMaterialChunks::default() }),
			lit_material,
			textured_material,
			cutout_material,
			skin_material: SkinMaterial::new(SkinMaterialOptions { shadow_extinction: 0.5, ..SkinMaterialOptions::default() }),
			unlit_material: UnlitMaterial::new(UnlitMaterialOptions::default()),
			legacy_material: LegacyLitMaterial::new_with_options(LegacyLitMaterial::read_default_options()),
			renderer,
			skinned_model_renderer,
			skin_renderer,
		}
	}

	//==============================================================================
	/// 한 프레임. (줄로 그림자와 몸과 후처리를, 줄 밖에서 툰 렌더러와 스킨 모형 렌더러를 바로, 그리고 미리 짓기)
	//==============================================================================
	fn draw(&mut self, gl: &GlContext) {
		let World { content, frame_index, renderer, skinned_model_renderer, skin_renderer, mesh, instance_buffer, composed_instance_buffer, texture, fox, shadow_map, shadow_atlas, post_process, screen_outline, environment_map, reflection_probes, custom_light_set, toon_material, lit_material, textured_material, cutout_material, skin_material, unlit_material, legacy_material } = self;
		let texture = Some(*texture);
		let lightmap_index = content.has_lightmap.then_some(0);
		// 품질이 바뀌면 단계가 바뀌는 거리와 창의 크기가 달라진다.
		*frame_index += 1;
		let is_shaken = *frame_index > 2;
		let base = ToonDrawOptions { lightmap_index, lod_fade: if is_shaken && content.is_lod_cross_faded && *frame_index % 2 == 0 { 0.4 } else { 1.0 }, ..ToonDrawOptions::default() };
		if is_shaken {
			post_process.resize(gl, SIZE[0] + (*frame_index % 5) as i32 * 16, SIZE[1] + (*frame_index % 3) as i32 * 16).expect("후처리의 크기");
		}
		let options_list = [
			base,
			ToonDrawOptions { base_color_texture: texture, normal_texture: texture, matcap_texture: texture, mask_texture: texture, shadow_extinction: 0.5, receives_character_shadow: true, casts_character_shadow: true, is_hair_shadow_caster: true, ..base },
			ToonDrawOptions { base_color_texture: texture, alpha_cutoff: 0.5, cull_mode: Some(CullMode::Off), receives_hair_shadow: true, outline_width_texture: texture, ..base },
			ToonDrawOptions { dissolve_mode: ToonDissolveMode::Position, dissolve_amount: 0.4, receives_shadow: false, ..base },
			ToonDrawOptions { material: Some(toon_material), light_set: Some(custom_light_set), emissive_texture: texture, ..base },
			ToonDrawOptions { base_color_texture: texture, alpha: 0.5, has_outline: false, ..base },
			// 그림자만 드리우는 것.
			ToonDrawOptions { base_color_texture: texture, alpha_cutoff: 0.3, material: Some(toon_material), is_body_drawn: false, has_outline: false, ..base },
			ToonDrawOptions { mesh_material: Some(lit_material), ..base },
			ToonDrawOptions { mesh_material: Some(textured_material), receives_character_shadow: true, ..base },
			ToonDrawOptions { mesh_material: Some(cutout_material), is_hair_shadow_caster: true, receives_hair_shadow: true, ..base },
			ToonDrawOptions { mesh_material: Some(lit_material), light_set: Some(custom_light_set), alpha: 0.5, ..base },
			ToonDrawOptions { mesh_material: Some(skin_material), dissolve_mode: ToonDissolveMode::Position, dissolve_amount: 0.4, ..base },
			ToonDrawOptions { mesh_material: Some(unlit_material), ..base },
			ToonDrawOptions { mesh_material: Some(legacy_material), ..base },
		];
		let mut camera = Camera3D::new();
		camera.set_perspective(0.8, 0.1, 50.0);
		camera.look_at(Vector3::create(0.0, 1.0, 6.0), Vector3::zero(), Vector3::up());
		shadow_map.update_light_matrix(Vector3::zero(), Vector3::create(-0.4, -1.0, -0.3), 4.0, 0.5, 20.0);
		shadow_atlas.update_lights(&renderer.get_light_set().get_light_environment().read_shadow_light_sources());
		let mut queue = DrawQueue3D::new();
		for options in options_list {
			queue.add_mesh(mesh, &Matrix4::create_identity(), options);
		}
		queue.add_mesh_instance_buffer(mesh, instance_buffer, 1, options_list[1]);
		queue.add_mesh_instance_buffer(mesh, instance_buffer, 1, options_list[8]);
		for options in [options_list[2], options_list[8], options_list[9]] {
			queue.add_mesh_instance_buffer(mesh, composed_instance_buffer, 1, ToonDrawOptions { casts_shadow: false, ..options });
			queue.add_mesh_instance_buffer(mesh, composed_instance_buffer, 1, ToonDrawOptions { is_shadow_only: true, ..options });
		}
		queue.add_skinned_model(fox, &Matrix4::create_scale(0.01, 0.01, 0.01), base, &[]);
		if let Some(reflection_probes) = reflection_probes.as_ref() {
			reflection_probes.update(gl, renderer, |renderer, view| queue.draw_probe_view(gl, renderer, view), usize::MAX);
		}
		renderer.prewarm_draw_queue(gl, &queue).wait(gl, renderer);
		queue.draw_shadows(gl, renderer, shadow_map);
		queue.draw_local_shadows(gl, renderer, shadow_atlas);
		if content.has_screen_outline {
			queue.set_screen_outline(Some(screen_outline));
		}
		if content.has_post_process {
			post_process.begin(gl, [0.1, 0.2, 0.3]);
			queue.set_post_process(Some(post_process));
			queue.draw(gl, renderer, &camera);
			queue.end_post_process(gl, renderer, None, [0, 0, SIZE[0], SIZE[1]]);
		}
		else {
			queue.draw(gl, renderer, &camera);
		}
		drop(queue);
		// 줄 없이.
		renderer.prepare_mesh_material(gl, textured_material, None, false);
		renderer.begin_frame_with_camera(gl, &camera);
		if environment_map.is_some() {
			renderer.draw_sky(gl);
		}
		renderer.draw_mesh(gl, mesh, &Matrix4::create_identity(), options_list[1]);
		renderer.draw_mesh(gl, mesh, &Matrix4::create_identity(), options_list[8]);
		renderer.end_frame(gl);
		let view_projection_matrix = camera.get_view_projection_matrix();
		let model_matrix = Matrix4::create_scale(0.01, 0.01, 0.01);
		skinned_model_renderer.set_lightmap(lightmap_index, [1.0, 1.0, 0.0, 0.0]);
		skinned_model_renderer.prewarm(&[ShadowFilter::Pcss16]).wait(gl, skinned_model_renderer);
		skinned_model_renderer.draw(gl, fox, view_projection_matrix.get_elements(), model_matrix.get_elements(), 0.0, 1.0, 6.0);
		let _reference_program = skinned_model_renderer.get_active_shader_program(gl);
		skinned_model_renderer.draw(gl, fox, view_projection_matrix.get_elements(), model_matrix.get_elements(), 0.0, 1.0, 6.0);
		skin_renderer.draw(gl, fox, view_projection_matrix.get_elements(), model_matrix.get_elements(), 0.0, 1.0, 6.0);
	}
}

//==============================================================================
/// 3D 렌더러와 후처리를 지어 품질을 흔들어도 새 셰이더가 나오지 않는다. (적는 품질 넷과 내용 여럿)
//==============================================================================
#[test]
fn quality_changes_stay_inside_the_record() {
	let plain = Content { has_environment: false, has_reflection_probes: false, has_light_probes: false, has_lightmap: false, has_character_shadow: false, has_screen_outline: false, has_post_process: true, is_ambient_occlusion_colored: false, is_lod_cross_faded: false, color_space: ColorSpace::Gamma };
	let content_list = [
		(QualityLevel::Medium, plain),
		(QualityLevel::Low, Content { has_environment: true, has_character_shadow: true, is_ambient_occlusion_colored: true, color_space: ColorSpace::Linear, ..plain }),
		(QualityLevel::Low, Content { has_environment: true, has_reflection_probes: true, has_screen_outline: true, ..plain }),
		(QualityLevel::Medium, Content { has_reflection_probes: true, has_light_probes: true, has_character_shadow: true, ..plain }),
		(QualityLevel::High, Content { has_lightmap: true, has_environment: true, is_lod_cross_faded: true, ..plain }),
		(QualityLevel::Ultra, Content { has_post_process: false, has_light_probes: true, ..plain }),
	];
	let mut missing_list = Vec::new();
	for (index, (level, content)) in content_list.into_iter().enumerate() {
		capture::begin();
		let mut engine_configuration = EngineConfiguration::new();
		engine_configuration.quality_level = Some(level);
		let engine = Engine::new(engine_configuration);
		// 툰의 기능을 더는 값은 네 단계의 표에 든 것까지 적힌다.
		engine.get_quality_settings_mut().set_level_values(QualityLevel::Low, &[QualityValue::ToonFeatureMask(((8u64 | 64) << 22) | 4)]);
		let gl = GlContext::new_installed(Box::new(NullDevice::new(1)), [SIZE[0] as u32, SIZE[1] as u32]);
		crate::core::glstatecache::attach(&gl);
		let mut world = World::new(&gl, content);
		world.draw(&gl);
		world.draw(&gl);
		let mut check = CoverageCheck::freeze();
		shake_quality(engine, &mut check, &mut Random(101 + index as u32), &mut || world.draw(&gl));
		missing_list.extend(check.finish(&format!("3D {:?}, 적은 품질 {}", content, level.as_str())));
	}
	assert_nothing_missing(missing_list);
}

//==============================================================================
/// 적기를 켜지 않으면 적지도 기억하지도 않는다.
//==============================================================================
#[test]
fn nothing_is_noted_without_recording() {
	use crate::core::reachableprogram::{is_first_note, is_recording, mark_reachable_feature, note_once, read_reachable_feature_mask, ReachableFeature};
	assert!(!is_recording(), "시험은 VANILLA_SHADER_RECORD_PATH 없이 돌린다");
	note_once("nothing", |_| panic!("적기를 켜지 않았는데 불렀다"));
	assert!(!is_first_note(&"nothing"));
	mark_reachable_feature(ReachableFeature::AmbientOcclusion);
	assert_eq!(read_reachable_feature_mask(), 0);
}

/// 프로그램을 짓는 부름. (엔진 안의 이름)
const PROGRAM_CALL_LIST: [&str; 9] = ["ShaderProgram::new(", "ShaderProgram::create_with_attribute_locations(", "ShaderProgram::create_deferred(", "ShaderProgram::create_named(", "FullscreenPass::new(", "FullscreenPass::create_named(", "ShaderProgramCache::start_program(", ".resolve_shader_program(", ".create_device_program("];

/// 프로그램을 짓는 자리의 수와, 품질이나 창이나 기계가 가르는 것을 적는 곳.
/// - 짓는 자리를 더하면 셋 가운데 무엇인지 보고 표를 고친다. 가 지을 때 함께 짓는다(저절로 적힌다), 나 게임의 내용이 고른다(쓸 때 적힌다), 다 품질이나 창이나 기계가 가른다(note_once 로 적는다).
const PROGRAM_SITE_LIST: [(&str, usize, &str); 28] = [
	("core/backdropblurrenderer.rs", 5, "다. BackdropBlurRenderer::note_reachable_programs"),
	("core/graphicsdevice/shadertext.rs", 1, "시험이 글을 견줄 때"),
	("core/fullscreenpass.rs", 2, "부르는 쪽의 몫"),
	("core/graphic.rs", 6, "기본 하나는 가, 나머지는 다. Graphic::note_reachable_programs (resolve_shader_program 은 나)"),
	("core/screenframebuffer.rs", 1, "다. ScreenFramebuffer::note_reachable_programs"),
	("core/shaderprogram.rs", 4, "부르는 쪽의 몫"),
	("core/shaderwarmer.rs", 1, "다. 뒤에서 짓지 못하는 기계에서도 ShaderWarmer::new 가 적는다"),
	("effect/screeneffect.rs", 1, "나. 켠 효과"),
	("effect/shadersprite.rs", 1, "나. 고른 효과"),
	("graphics3d/ambientocclusioneffect.rs", 2, "가"),
	("graphics3d/bloomeffect.rs", 3, "둘은 가, 넓은 것은 다. BloomEffect::new"),
	("graphics3d/cubemapfilter.rs", 1, "다. CubeMapFilter::new"),
	("graphics3d/humanskinrenderer.rs", 1, "가"),
	("graphics3d/multilevelbloomeffect.rs", 3, "가. 다단 블룸은 게임이 켠다"),
	("graphics3d/postprocessstack.rs", 14, "기본 합성은 가, 합성의 갈래는 나, 나머지는 다. PostProcessStack::note_reachable_programs"),
	("graphics3d/screenoutline.rs", 12, "아홉은 가, 선의 판 변형은 다. ScreenOutline::note_reachable_programs 와 note_reachable_instance_programs"),
	("graphics3d/screenreflection.rs", 2, "다. ScreenReflectionEffect::note_reachable_programs"),
	("graphics3d/shaderprogramcache.rs", 1, "부르는 쪽의 몫"),
	("graphics3d/skinnedmodelrenderer.rs", 4, "셋은 가, 본 패스 변형은 다. SkinnedModelRenderer::note_reachable_variants"),
	("graphics3d/skyrenderer.rs", 1, "다. SkyRenderer::new"),
	("graphics3d/subsurfacescatteringeffect.rs", 1, "나. 표면 아래 흐림은 게임이 켠다"),
	("graphics3d/subsurfacescatteringpass.rs", 1, "나. 표면 아래 흐림은 게임이 켠다"),
	("graphics3d/toon/toonrenderer.rs", 8, "다. toonrenderer/reachablevariants.rs"),
	("graphics3d/toon/toonvfx.rs", 1, "가"),
	("platform/nativeframe/preserveddrawingbuffer.rs", 1, "가. 첫 프레임에 짓는다"),
	("platform/nativeframe/renderscaler.rs", 1, "다. RenderScaler::note_reachable_programs"),
	("core/glcontext.rs", 0, "장치로 넘기는 곳. (여기서 지은 것이 적힌다)"),
	("core/reachableprogram.rs", 0, "적는 곳"),
];

//==============================================================================
/// 소스 하나에서 프로그램을 짓는 부름 세기. (주석과 시험 모듈은 빼고)
//==============================================================================
fn count_program_calls(source: &str) -> usize {
	let mut count = 0;
	let mut is_test_next = false;
	for line in source.lines() {
		let text = line.trim_start();
		if text.starts_with("#[cfg(") && text.contains("test") && !text.contains("not(test)") {
			is_test_next = true;
			continue;
		}
		if is_test_next && text.contains("mod ") && text.ends_with('{') {
			break;
		}
		is_test_next = is_test_next && text.starts_with("#[");
		if !text.starts_with("//") {
			count += PROGRAM_CALL_LIST.iter().map(|call| text.matches(call).count()).sum::<usize>();
		}
	}
	count
}

//==============================================================================
/// 폴더의 러스트 소스마다 세기.
//==============================================================================
fn collect_program_sites(folder: &std::path::Path, root: &std::path::Path, site_table: &mut BTreeMap<String, usize>) {
	for entry in std::fs::read_dir(folder).expect("폴더").map(|entry| entry.expect("항목").path()) {
		if entry.is_dir() {
			collect_program_sites(&entry, root, site_table);
			continue;
		}
		let path = entry.strip_prefix(root).expect("뿌리 안").to_string_lossy().replace('\\', "/");
		if !path.ends_with(".rs") || path.ends_with("tests.rs") {
			continue;
		}
		let count = count_program_calls(&std::fs::read_to_string(&entry).expect("소스"));
		if count > 0 {
			site_table.insert(path, count);
		}
	}
}

//==============================================================================
/// 프로그램을 짓는 자리가 표에 있는 것과 같다. (자리를 더한 사람이 적기를 빠뜨리지 않게)
//==============================================================================
#[test]
fn program_sites_are_listed() {
	let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
	let mut site_table = BTreeMap::new();
	collect_program_sites(&root, &root, &mut site_table);
	let listed_table: BTreeMap<String, usize> = PROGRAM_SITE_LIST.iter().filter(|(_, count, _)| *count > 0).map(|(path, count, _)| (String::from(*path), *count)).collect();
	let changed_list: BTreeSet<String> = site_table.iter().filter(|(path, count)| listed_table.get(*path) != Some(count)).map(|(path, count)| format!("  {} 에 {} 자리 (표는 {})", path, count, listed_table.get(path).copied().unwrap_or(0)))
		.chain(listed_table.keys().filter(|path| !site_table.contains_key(*path)).map(|path| format!("  {} 에 없다", path))).collect();
	assert!(changed_list.is_empty(), "셰이더 프로그램을 짓는 자리가 표와 다르다. 품질 설정이나 창의 크기나 기계의 한도를 보고 짓거나 늦게 짓는 것이면 reachableprogram::note_once 로 적고(core/reachableprogram.rs 머리말), 그다음 PROGRAM_SITE_LIST 를 고친다.\n{}", changed_list.into_iter().collect::<Vec<_>>().join("\n"));
}

//==============================================================================
/// 툰 렌더러를 스레드 하나에서 적은 뒤에도 앞의 품질 값과 받는 것이 그대로다. (값을 걸어 보고 되돌린다)
//==============================================================================
#[test]
fn noting_leaves_the_renderer_unchanged() {
	let content = Content { has_environment: true, has_reflection_probes: true, has_light_probes: false, has_lightmap: true, has_character_shadow: true, has_screen_outline: false, has_post_process: true, is_ambient_occlusion_colored: true, is_lod_cross_faded: true, color_space: ColorSpace::Gamma };
	let draw_frames = |is_recorded: bool| {
		if is_recorded {
			capture::begin();
		}
		let mut engine_configuration = EngineConfiguration::new();
		engine_configuration.quality_level = Some(QualityLevel::High);
		let _engine = Engine::new(engine_configuration);
		let gl = GlContext::new_installed(Box::new(NullDevice::new(1)), [SIZE[0] as u32, SIZE[1] as u32]);
		crate::core::glstatecache::attach(&gl);
		let built_log = RefCell::new(Vec::new());
		crate::core::shaderprogram::BUILT_SOURCE_LOG.with(|log| log.borrow_mut().clear());
		let mut world = World::new(&gl, content);
		for _ in 0..3 {
			world.draw(&gl);
			let light_environment = world.renderer.get_light_set().get_light_environment();
			built_log.borrow_mut().push(format!("{:?} {} {} {} {:?}", world.renderer.get_shadow_filter(), world.renderer.is_shadow_enabled(), world.renderer.is_local_shadow_enabled(), light_environment.get_point_light_limit(), (light_environment.is_reflection_enabled(), light_environment.is_lightmap_bicubic(), light_environment.is_reflection_probe_blending())));
		}
		if is_recorded {
			capture::end();
		}
		(built_log.into_inner(), crate::core::shaderprogram::BUILT_SOURCE_LOG.with(|log| std::mem::take(&mut *log.borrow_mut())))
	};
	let (plain_state_list, plain_source_list) = draw_frames(false);
	let (recorded_state_list, recorded_source_list) = draw_frames(true);
	assert_eq!(plain_state_list, recorded_state_list);
	assert_eq!(plain_source_list.len(), recorded_source_list.len(), "지은 프로그램의 수");
	assert!(plain_source_list == recorded_source_list, "적기를 켜도 짓는 프로그램과 그 차례가 같다");
}
