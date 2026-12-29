//==============================================================================
//! 씬 파일의 값을 엔진 객체에 걸기. (안쪽용, Scene3D 가 부른다, 원본 src/graphics3d/scene3dsettings.js 와 같은 차례와 처음 값)
//! - 적지 않은 칸은 갓 지은 엔진 객체의 값이다. 그래서 엔진의 처음 값이 바뀌면 씬 파일도 저절로 따라간다.
//! - 품질 항목을 따르는 칸은 파일에 적었을 때만 세터를 부른다. (세터를 부르면 품질을 따르지 않게 되므로)
//==============================================================================
use crate::base::math::pow;
use crate::base::matrix4::Matrix4;
use crate::core::colorspace::ColorSpace;
use crate::core::graphic::GlTexture;
use crate::core::qualitysettings::{AmbientOcclusionMethod, FrontHairShadowPath, QualityItem, ShadowFilter};
use crate::graphics3d::environmentmap::EnvironmentMap;
use crate::graphics3d::hairshadow::HairShadowSettings;
use crate::graphics3d::humanskinrenderer::{SKIN_SHADING_EYE, SKIN_SHADING_FACIALHAIR, SKIN_SHADING_FLUID, SKIN_SHADING_HAIR, SKIN_SHADING_OCCLUSION, SKIN_SHADING_SKIN};
use crate::graphics3d::lightenvironment::{LightBakeMode, LightEnvironment, ToonPointLight, LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS};
use crate::graphics3d::litmaterial::{LitMaterial, LitMaterialOptions};
use crate::graphics3d::materialbase::{CullMode, IndirectSource, MaterialBase, MeshMaterial};
use crate::graphics3d::postprocessstack::{AmbientOcclusionSettings, CapsuleOcclusion, DepthRimSettings, OcclusionCapsule, PostProcessStack, PostProcessStackOptions, ToneMapping};
use crate::graphics3d::proceduralsky::ProceduralSky;
use crate::graphics3d::reflectionprobe::{ReflectionProbeOptions, ReflectionProbeRefresh};
use crate::graphics3d::renderer3d::ToonTextureOptions;
use crate::graphics3d::scene3ddocument::{is_data_texture_name, read_given, read_material_table, read_material_type, read_scene_name, SceneTable, SceneValueType, LIT_MATERIAL_TABLE, MATERIAL_STATE_TABLE};
use crate::graphics3d::screenoutline::{OutlineWidthUnit, ScreenOutline};
use crate::graphics3d::shader::IndirectMode;
use crate::graphics3d::shadowmap::ShadowUpdateMode;
use crate::graphics3d::skinmaterial::{SkinMaterial, SkinMaterialOptions};
use crate::graphics3d::stencilstate::{CompareFunction, StencilOperation, StencilState};
use crate::graphics3d::subsurfacescatteringpass::SubsurfaceScatteringSettings;
use crate::graphics3d::toon::glbmeshreader::create_surface_draw_options;
use crate::graphics3d::toon::meshbuilder::{create_box_geometry, create_capsule_geometry, create_cylinder_geometry, create_doorway_geometry, create_prism_geometry, create_pyramid_geometry, create_rounded_box_geometry, create_sphere_geometry, create_stairs_geometry, create_torus_geometry, create_wedge_geometry, ToonGeometry};
use crate::graphics3d::toon::toonlightresponse::{ToonBacklight, ToonLightModel, ToonLightResponse, ToonRampTextureOptions, ToonRimShade, ToonShade, ToonSpecularRamp};
use crate::graphics3d::toon::toonlightset::ToonLightSet;
use crate::graphics3d::toon::toonmaterial::{ToonBlendMode, ToonDissolveMode, ToonHairTangentAxis, ToonMatcapBlend, ToonMaterial, ToonMaterialChunks, ToonOutlineBaseColorMode, ToonShadeColorBlend, ToonSunDirectionBlend, ToonSunDirectionSpace, ToonVertexDetailChannel};
use crate::graphics3d::toon::toonrenderer::{ToonDrawOptions, ToonRenderer};
use crate::graphics3d::unlitmaterial::{UnlitMaterial, UnlitMaterialOptions};
use crate::GlContext;
use serde_json::Value;
use std::collections::HashMap;
use std::rc::Rc;

//==============================================================================
// 전역 상수 목록.
//==============================================================================
/// 툰 바깥선 껍데기의 처음 값. (ToonRenderer 의 생성 값)
const DEFAULT_OUTLINE_COLOR: [f64; 4] = [0.05, 0.05, 0.08, 1.0];
const DEFAULT_OUTLINE_DISTANCE_SCALE: [f64; 3] = [0.0, 0.5, 4.0];

/// 후처리 칸마다의 처음 값. (원본 PostProcessStack 의 생성 값과 세터의 기본 인자)
const DEFAULT_BLOOM_STRENGTH: f64 = 0.6;
const DEFAULT_BLOOM_THRESHOLD_START: f64 = 0.9;
const DEFAULT_BLOOM_THRESHOLD_END: f64 = 1.6;
const DEFAULT_BLOOM_LEVEL_THRESHOLD: f64 = 1.0;
const DEFAULT_BLOOM_LEVEL_KNEE: f64 = 0.25;
const DEFAULT_CREASE_ANGLE: f64 = 60.0;
const DEFAULT_SCREEN_OUTLINE_WIDTH: f64 = 2.0;

/// 재질의 텍스처. (칸 이름 → 지은 텍스처)
pub(crate) type SceneTextureTable = HashMap<&'static str, GlTexture>;

//==============================================================================
/// 재질을 나눠 든 그리기 꼴. (ToonDrawOptions 는 재질을 빌리기만 해, 씬이 쥔 재질과 짝으로 둔다)
//==============================================================================
#[derive(Clone, Default)]
pub(crate) struct SceneDrawOptions {
	pub(crate) values: ToonDrawOptions<'static>,
	pub(crate) mesh_material: Option<Rc<dyn MeshMaterial>>,
	pub(crate) toon_material: Option<Rc<ToonMaterial>>,
}

impl SceneDrawOptions {
	//==============================================================================
	/// 그리기 줄에 줄 꼴. (재질까지 채운 것)
	//==============================================================================
	pub(crate) fn read_draw_options(&self) -> ToonDrawOptions<'_> {
		ToonDrawOptions { mesh_material: self.mesh_material.as_deref(), material: self.toon_material.as_deref(), ..self.values }
	}

	//==============================================================================
	/// 그림자를 드리우는지. (꼴과 재질이 둘 다 켜야 드리운다, 모형의 재질을 그대로 쓰는 꼴이면 꼴만 본다)
	//==============================================================================
	pub(crate) fn is_shadow_caster(&self) -> bool {
		let material_base = self.mesh_material.as_ref().map(|material| material.get_material_base()).or_else(|| self.toon_material.as_ref().map(|material| material.get_material_base()));
		self.values.casts_shadow && material_base.is_none_or(MaterialBase::get_casts_shadow)
	}
}

//==============================================================================
/// 모형 파일의 재질을 이어받을 자료. (원본 createMaterialOptions 의 followed)
//==============================================================================
pub(crate) struct FollowedMaterial<'a> {
	/// 모형이 지은 재질.
	pub(crate) lit_material: &'a LitMaterial,
	/// glTF 재질. (주지 않은 프리미티브는 Null)
	pub(crate) gltf_material: &'a Value,
	/// 툰과 Unlit 의 색 공간으로 따로 올린 텍스처. (baseColorTexture, normalTexture, emissiveTexture 가운데 있는 것)
	pub(crate) textures: SceneTextureTable,
}

//==============================================================================
/// 재질의 텍스처 칸 하나. (칸 이름, 파일, 올리는 꼴)
//==============================================================================
pub(crate) struct SceneTextureEntry {
	pub(crate) name: &'static str,
	pub(crate) file: String,
	pub(crate) options: ToonTextureOptions,
}

//==============================================================================
// 전역 함수 목록.
//==============================================================================
//==============================================================================
/// 수인 칸 읽기. (적지 않았으면 None)
//==============================================================================
pub(crate) fn read_number(settings: &Value, name: &str) -> Option<f64> {
	settings.get(name).and_then(Value::as_f64)
}

//==============================================================================
/// 정수로 쓰는 칸 읽기. (소수는 버린다, 적지 않았으면 None)
//==============================================================================
pub(crate) fn read_integer(settings: &Value, name: &str) -> Option<i32> {
	read_number(settings, name).map(|value| value as i32)
}

//==============================================================================
/// 참 거짓인 칸 읽기. (적지 않았으면 None)
//==============================================================================
pub(crate) fn read_boolean(settings: &Value, name: &str) -> Option<bool> {
	settings.get(name).and_then(Value::as_bool)
}

//==============================================================================
/// 글인 칸 읽기. (적지 않았으면 None)
//==============================================================================
pub(crate) fn read_text<'v>(settings: &'v Value, name: &str) -> Option<&'v str> {
	settings.get(name).and_then(Value::as_str)
}

//==============================================================================
/// 값을 수 몇 개로. (꼴이 다르면 None)
//==============================================================================
fn read_vector_value<const LENGTH: usize>(value: &Value) -> Option<[f64; LENGTH]> {
	let items = value.as_array()?;
	(items.len() == LENGTH).then(|| std::array::from_fn(|index| items[index].as_f64().unwrap_or(0.0)))
}

//==============================================================================
/// 수 몇 개인 칸 읽기. (적지 않았으면 None)
//==============================================================================
pub(crate) fn read_vector<const LENGTH: usize>(settings: &Value, name: &str) -> Option<[f64; LENGTH]> {
	settings.get(name).and_then(read_vector_value)
}

//==============================================================================
/// 수의 배열인 칸 읽기. (적지 않았으면 None)
//==============================================================================
fn read_number_list(settings: &Value, name: &str) -> Option<Vec<f64>> {
	settings.get(name).and_then(Value::as_array).map(|items| items.iter().filter_map(Value::as_f64).collect())
}

//==============================================================================
/// 색의 배열인 칸 읽기. (적지 않았으면 None)
//==============================================================================
fn read_color_list(settings: &Value, name: &str) -> Option<Vec<[f64; 3]>> {
	settings.get(name).and_then(Value::as_array).map(|items| items.iter().map(|item| read_vector_value(item).unwrap_or([0.0; 3])).collect())
}

//==============================================================================
/// 객체인 칸 읽기. (적지 않았으면 Null 이라 그 안의 칸도 모두 없다)
//==============================================================================
pub(crate) fn read_group<'v>(settings: &'v Value, name: &str) -> &'v Value {
	settings.get(name).unwrap_or(&Value::Null)
}

//==============================================================================
/// 굽기 꼴 읽기.
//==============================================================================
fn read_bake_mode(text: &str) -> LightBakeMode {
	match text {
		"mixed" => LightBakeMode::Mixed,
		"baked" => LightBakeMode::Baked,
		_ => LightBakeMode::Realtime,
	}
}

//==============================================================================
/// 견주기 읽기.
//==============================================================================
fn read_compare_function(text: &str) -> CompareFunction {
	match text {
		"never" => CompareFunction::Never,
		"less" => CompareFunction::Less,
		"equal" => CompareFunction::Equal,
		"lessEqual" => CompareFunction::LessEqual,
		"greater" => CompareFunction::Greater,
		"notEqual" => CompareFunction::NotEqual,
		"greaterEqual" => CompareFunction::GreaterEqual,
		_ => CompareFunction::Always,
	}
}

//==============================================================================
/// 스텐실 바꾸기 읽기.
//==============================================================================
fn read_stencil_operation(text: &str) -> StencilOperation {
	match text {
		"zero" => StencilOperation::Zero,
		"replace" => StencilOperation::Replace,
		"increment" => StencilOperation::Increment,
		"decrement" => StencilOperation::Decrement,
		"invert" => StencilOperation::Invert,
		"incrementWrap" => StencilOperation::IncrementWrap,
		"decrementWrap" => StencilOperation::DecrementWrap,
		_ => StencilOperation::Keep,
	}
}

//==============================================================================
/// 스텐실 읽기. (적은 칸만, 나머지는 처음 값)
//==============================================================================
fn read_stencil_state(settings: &Value) -> StencilState {
	let defaults = StencilState::default();
	let read_operation = |name: &str, default_operation: StencilOperation| read_text(settings, name).map_or(default_operation, read_stencil_operation);
	StencilState {
		reference: read_integer(settings, "reference").map_or(defaults.reference, |value| value as _),
		compare: read_text(settings, "compare").map_or(defaults.compare, read_compare_function),
		pass_operation: read_operation("passOperation", defaults.pass_operation),
		fail_operation: read_operation("failOperation", defaults.fail_operation),
		depth_fail_operation: read_operation("depthFailOperation", defaults.depth_fail_operation),
		read_mask: read_integer(settings, "readMask").map_or(defaults.read_mask, |value| value as _),
		write_mask: read_integer(settings, "writeMask").map_or(defaults.write_mask, |value| value as _),
	}
}

//==============================================================================
/// 면 버리기 읽기.
//==============================================================================
fn read_cull_mode(text: &str) -> CullMode {
	match text {
		"front" => CullMode::Front,
		"off" => CullMode::Off,
		_ => CullMode::Back,
	}
}

//==============================================================================
/// 섞는 방식 읽기.
//==============================================================================
fn read_blend_mode(text: &str) -> ToonBlendMode {
	match text {
		"premultiplied" => ToonBlendMode::Premultiplied,
		"additive" => ToonBlendMode::Additive,
		_ => ToonBlendMode::Alpha,
	}
}

//==============================================================================
/// 꼭짓점 무늬 칸의 채널 읽기.
//==============================================================================
fn read_vertex_channel(text: &str) -> ToonVertexDetailChannel {
	match text {
		"y" => ToonVertexDetailChannel::Y,
		"z" => ToonVertexDetailChannel::Z,
		"w" => ToonVertexDetailChannel::W,
		_ => ToonVertexDetailChannel::X,
	}
}

//==============================================================================
/// 간접광을 받는 꼴 읽기.
//==============================================================================
fn read_indirect_source(text: &str) -> IndirectSource {
	match text {
		"hemisphere" => IndirectSource::Hemisphere,
		"environment" => IndirectSource::Environment,
		"probe" => IndirectSource::Probe,
		"lightmap" => IndirectSource::Lightmap,
		_ => IndirectSource::Auto,
	}
}

//==============================================================================
/// 그림자 거르기 읽기.
//==============================================================================
pub(crate) fn read_shadow_filter(text: &str) -> ShadowFilter {
	match text {
		"hard" => ShadowFilter::Hard,
		"pcss16" => ShadowFilter::Pcss16,
		"pcss32" => ShadowFilter::Pcss32,
		_ => ShadowFilter::Pcf3x3,
	}
}

//==============================================================================
/// 그림자를 다시 그리는 때 읽기.
//==============================================================================
pub(crate) fn read_shadow_update_mode(text: &str) -> ShadowUpdateMode {
	match text {
		"onChange" => ShadowUpdateMode::OnChange,
		"interval" => ShadowUpdateMode::Interval,
		_ => ShadowUpdateMode::EveryFrame,
	}
}

//==============================================================================
/// 톤 매핑 곡선 읽기.
//==============================================================================
fn read_tone_mapping(text: &str) -> ToneMapping {
	match text {
		"neutral" => ToneMapping::Neutral,
		"hable" => ToneMapping::Hable,
		"reinhard" => ToneMapping::Reinhard,
		"linear" => ToneMapping::Linear,
		_ => ToneMapping::Aces,
	}
}

//==============================================================================
/// 색 공간 읽기. (적지 않았으면 Gamma)
//==============================================================================
pub(crate) fn read_scene_color_space(text: Option<&str>) -> ColorSpace {
	if text == Some("linear") { ColorSpace::Linear } else { ColorSpace::Gamma }
}

//==============================================================================
/// 장면 빛 걸기. (해, 바탕빛, 채움 빛, 점광과 스포트라이트, 안개)
///
/// # 인자
/// - `light_set`: 렌더러의 기본 빛 묶음.
/// - `settings`: light 구역. (적지 않았으면 Null)
/// - `fog`: fog 구역. (적지 않았으면 Null)
/// - `object_light_list`: 물체에 단 점광과 스포트라이트. (create_object_light)
//==============================================================================
pub(crate) fn apply_light_settings(light_set: &mut ToonLightSet, settings: &Value, fog: &Value, object_light_list: &[ToonPointLight]) {
	let defaults = LightEnvironment::new();
	let light_environment = light_set.get_light_environment_mut();
	light_environment.set_light(read_vector(settings, "sunDirection").unwrap_or(defaults.get_sun_direction()), read_vector(settings, "sunColor").unwrap_or(defaults.get_sun_color()), read_vector(settings, "skyColor").unwrap_or(defaults.get_sky_color()), read_vector(settings, "groundColor").unwrap_or(defaults.get_ground_color()));
	let (default_fill_direction, default_fill_color) = defaults.get_fill_light();
	light_environment.set_fill_light(read_vector(settings, "fillDirection").unwrap_or(default_fill_direction), read_vector(settings, "fillColor").unwrap_or(default_fill_color));
	apply_point_lights(light_environment, settings, object_light_list);
	light_environment.set_point_light_limit(read_number(settings, "pointLightLimit").map_or(LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS, |value| value.max(0.0) as usize));
	light_environment.set_quality_following(QualityItem::PointLightLimit, read_given(settings, "pointLightLimit").is_none());
	light_environment.set_sun_bake_mode(read_text(settings, "sunBakeMode").map_or(defaults.get_sun_bake_mode(), read_bake_mode));
	light_environment.set_fill_bake_mode(read_text(settings, "fillBakeMode").map_or(defaults.get_fill_bake_mode(), read_bake_mode));
	light_environment.set_lightmap_directional(read_boolean(settings, "isLightmapDirectional").unwrap_or(defaults.is_lightmap_directional()));
	light_environment.set_quality_following(QualityItem::LightmapDirectional, read_given(settings, "isLightmapDirectional").is_none());
	light_environment.set_lightmap_bicubic(read_boolean(settings, "isLightmapBicubic").unwrap_or(defaults.is_lightmap_bicubic()));
	light_environment.set_quality_following(QualityItem::LightmapBicubic, read_given(settings, "isLightmapBicubic").is_none());
	if fog.is_object() && read_boolean(fog, "isEnabled") != Some(false) {
		light_environment.set_fog(read_vector(fog, "color").unwrap_or([0.0; 3]), read_number(fog, "startDistance").unwrap_or(0.0), read_number(fog, "endDistance").unwrap_or(0.0));
	}
	else {
		light_environment.clear_fog();
	}
	light_set.get_light_response_mut().set_light_model(ToonLightModel { is_energy_normalized: read_boolean(settings, "isEnergyNormalized") == Some(true) });
}

//==============================================================================
/// 점광과 스포트라이트 걸기. (light 구역의 pointLights, 그 뒤에 물체에 단 것)
///
/// # 인자
/// - `light_environment`: 장면 빛.
/// - `settings`: light 구역. (적지 않았으면 Null)
/// - `object_light_list`: 물체에 단 점광과 스포트라이트. (create_object_light)
//==============================================================================
pub(crate) fn apply_point_lights(light_environment: &mut LightEnvironment, settings: &Value, object_light_list: &[ToonPointLight]) {
	let mut point_light_list: Vec<ToonPointLight> = read_group(settings, "pointLights").as_array().map_or(Vec::new(), |items| items.iter().map(read_point_light).collect());
	point_light_list.extend_from_slice(object_light_list);
	light_environment.set_point_lights(&point_light_list);
}

//==============================================================================
/// 물체에 단 빛의 월드 값. (자리는 물체의 자리, 스포트라이트는 물체의 -Z 쪽, 물체의 크기는 범위를 바꾸지 않는다)
///
/// # 인자
/// - `settings`: 물체의 light 칸.
/// - `world_matrix`: 물체의 월드 행렬.
//==============================================================================
pub(crate) fn create_object_light(settings: &Value, world_matrix: &Matrix4) -> ToonPointLight {
	let elements = world_matrix.get_elements();
	let read_column = |column: usize| [elements[column * 4] as f64, elements[column * 4 + 1] as f64, elements[column * 4 + 2] as f64];
	let is_spot = read_text(settings, "type") == Some("spot");
	let defaults = ToonPointLight::default();
	let point_light = read_point_light(settings);
	ToonPointLight {
		position: read_column(3),
		direction: is_spot.then(|| read_column(2).map(|value| -value)),
		inner_cone_angle: if is_spot { point_light.inner_cone_angle } else { defaults.inner_cone_angle },
		outer_cone_angle: if is_spot { point_light.outer_cone_angle } else { defaults.outer_cone_angle },
		..point_light
	}
}

//==============================================================================
/// 점광 하나 읽기. (적은 칸만, 나머지는 처음 값)
//==============================================================================
fn read_point_light(settings: &Value) -> ToonPointLight {
	let defaults = ToonPointLight::default();
	ToonPointLight {
		position: read_vector(settings, "position").unwrap_or(defaults.position),
		color: read_vector(settings, "color").unwrap_or(defaults.color),
		intensity: read_number(settings, "intensity").unwrap_or(defaults.intensity),
		range: read_number(settings, "range").unwrap_or(defaults.range),
		decay: read_number(settings, "decay").unwrap_or(defaults.decay),
		range_exponent: read_number(settings, "rangeExponent").unwrap_or(defaults.range_exponent),
		wrap: read_number(settings, "wrap").unwrap_or(defaults.wrap),
		direction: read_vector(settings, "direction"),
		inner_cone_angle: read_number(settings, "innerConeAngle").unwrap_or(defaults.inner_cone_angle),
		outer_cone_angle: read_number(settings, "outerConeAngle").unwrap_or(defaults.outer_cone_angle),
		bake_mode: read_text(settings, "bakeMode").map_or(defaults.bake_mode, read_bake_mode),
		casts_shadow: read_boolean(settings, "castsShadow").unwrap_or(defaults.casts_shadow),
		shadow_near: read_number(settings, "shadowNear"),
	}
}

//==============================================================================
/// 환경의 값 걸기. (환경맵은 부르는 쪽이 지어 준다)
///
/// # 인자
/// - `light_environment`: 장면 빛.
/// - `settings`: environment 구역. (적지 않았으면 Null)
/// - `environment_map`: 받을 환경맵.
//==============================================================================
pub(crate) fn apply_environment_settings(light_environment: &mut LightEnvironment, settings: &Value, environment_map: Option<&EnvironmentMap>) {
	let defaults = LightEnvironment::new();
	if light_environment.get_environment_map().map(EnvironmentMap::get_id) != environment_map.map(EnvironmentMap::get_id) {
		light_environment.set_environment_map(environment_map);
	}
	light_environment.set_indirect_mode(match read_text(settings, "indirectMode") {
		Some("sphericalHarmonics") => IndirectMode::SphericalHarmonics,
		Some(_) => IndirectMode::Hemisphere,
		None => defaults.get_indirect_mode(),
	});
	light_environment.set_environment_rotation(read_number(settings, "rotation").unwrap_or(defaults.get_environment_rotation()));
	light_environment.set_environment_exposure(read_number(settings, "exposure").unwrap_or(defaults.get_environment_exposure()));
	light_environment.set_reflection_intensity(read_number(settings, "reflectionIntensity").unwrap_or(defaults.get_reflection_intensity()));
	light_environment.set_reflection_enabled(read_boolean(settings, "isReflectionEnabled").unwrap_or(defaults.is_reflection_enabled()));
	light_environment.set_quality_following(QualityItem::EnvironmentReflection, read_given(settings, "isReflectionEnabled").is_none());
	light_environment.set_reflection_probe_blending(read_boolean(settings, "isReflectionProbeBlending").unwrap_or(defaults.is_reflection_probe_blending()));
	light_environment.set_quality_following(QualityItem::ReflectionProbeBlending, read_given(settings, "isReflectionProbeBlending").is_none());
	light_environment.set_reflection_probe_box_projection(read_boolean(settings, "isReflectionProbeBoxProjection").unwrap_or(defaults.is_reflection_probe_box_projection()));
	light_environment.set_quality_following(QualityItem::ReflectionProbeBoxProjection, read_given(settings, "isReflectionProbeBoxProjection").is_none());
	light_environment.set_sky_visible(read_boolean(settings, "isSkyVisible").unwrap_or(defaults.is_sky_visible()));
	light_environment.set_sky_blur(read_number(settings, "skyBlur").unwrap_or(defaults.get_sky_blur()));
}

//==============================================================================
/// 절차 하늘의 값 걸기. (해 방향을 적지 않으면 장면 빛의 해를 따른다)
///
/// # 인자
/// - `sky`: 하늘.
/// - `settings`: environment.sky.
//==============================================================================
pub(crate) fn apply_sky_settings(sky: &mut ProceduralSky, settings: &Value) {
	let defaults = ProceduralSky::new();
	sky.set_zenith_color(read_vector(settings, "zenithColor").unwrap_or(defaults.get_zenith_color()));
	sky.set_horizon_color(read_vector(settings, "horizonColor").unwrap_or(defaults.get_horizon_color()));
	sky.set_ground_color(read_vector(settings, "groundColor").unwrap_or(defaults.get_ground_color()));
	sky.set_sunset_color(read_vector(settings, "sunsetColor").unwrap_or(defaults.get_sunset_color()));
	let sun_settings = read_group(settings, "sun");
	let mut sun = defaults.get_sun();
	sun.color = read_vector(sun_settings, "color").unwrap_or(sun.color);
	sun.radius = read_number(sun_settings, "radius").unwrap_or(sun.radius);
	sun.brightness = read_number(sun_settings, "brightness").unwrap_or(sun.brightness);
	sun.glow_strength = read_number(sun_settings, "glowStrength").unwrap_or(sun.glow_strength);
	sky.set_sun(sun);
	match read_vector(settings, "sunDirection") {
		Some(sun_direction) => {
			sky.set_sun_direction(sun_direction);
		}
		None => {
			sky.set_sun_following(true);
		}
	}
}

//==============================================================================
/// 툰의 빛 반응 걸기. (그늘은 하나만 산다: 램프 텍스처, 그늘 램프, 회색 칸, 고른 칸, 그늘 셋의 차례로 앞엣것이 이긴다)
///
/// # 인자
/// - `renderer`: 툰 렌더러.
/// - `settings`: toon 구역. (적지 않았으면 Null)
/// - `ramp_texture`: rampTexture.file 로 지은 텍스처.
//==============================================================================
pub(crate) fn apply_toon_settings(renderer: &mut ToonRenderer, settings: &Value, ramp_texture: Option<GlTexture>) {
	let defaults = ToonLightResponse::new();
	let light_response = renderer.get_light_set_mut().get_light_response_mut();
	let rim_light = defaults.get_rim_light();
	let rim_settings = read_group(settings, "rimLight");
	light_response.set_rim_light(read_vector(rim_settings, "color").unwrap_or(rim_light.color), read_number(rim_settings, "power").unwrap_or(rim_light.power), read_number(rim_settings, "feather").unwrap_or(rim_light.feather), read_number(rim_settings, "lightMask").unwrap_or(rim_light.light_mask));
	light_response.set_rim_lift(read_number(rim_settings, "lift").unwrap_or(defaults.get_rim_lift()));
	let shade_rim_light = defaults.get_shade_rim_light();
	let shade_rim_settings = read_group(settings, "shadeRimLight");
	light_response.set_shade_rim_light(read_vector(shade_rim_settings, "color").unwrap_or(shade_rim_light.color), read_number(shade_rim_settings, "power").unwrap_or(shade_rim_light.power));
	let ToonRimShade { color, strength, border, feather, fresnel_power, normal_strength } = defaults.get_rim_shade();
	let rim_shade_settings = read_group(settings, "rimShade");
	light_response.set_rim_shade(read_vector(rim_shade_settings, "color").unwrap_or(color), read_number(rim_shade_settings, "strength").unwrap_or(strength), read_number(rim_shade_settings, "border").unwrap_or(border), read_number(rim_shade_settings, "feather").unwrap_or(feather), read_number(rim_shade_settings, "fresnelPower").unwrap_or(fresnel_power), read_number(rim_shade_settings, "normalStrength").unwrap_or(normal_strength));
	let backlight = defaults.get_backlight();
	let backlight_settings = read_group(settings, "backlight");
	light_response.set_backlight(ToonBacklight {
		color: read_vector(backlight_settings, "color").unwrap_or(backlight.color),
		border: read_number(backlight_settings, "border").unwrap_or(backlight.border),
		feather: read_number(backlight_settings, "feather").unwrap_or(backlight.feather),
		directivity: read_number(backlight_settings, "directivity").unwrap_or(backlight.directivity),
		view_influence: read_number(backlight_settings, "viewInfluence").unwrap_or(backlight.view_influence),
		receives_shadow: read_boolean(backlight_settings, "receivesShadow").unwrap_or(backlight.receives_shadow),
		is_backface_disabled: read_boolean(backlight_settings, "isBackfaceDisabled").unwrap_or(backlight.is_backface_disabled),
	});
	let usage_settings = read_group(settings, "lightColorUsage");
	let read_amount = |name: &str, default_amount: f64| read_given(usage_settings, name).map_or(default_amount, |value| value.as_f64().unwrap_or(if value.as_bool() == Some(true) { 1.0 } else { 0.0 }));
	let mut usage_amount = defaults.get_light_color_usage_amount();
	usage_amount.base = read_amount("base", usage_amount.base);
	usage_amount.shade = read_amount("shade", usage_amount.shade);
	usage_amount.highlight = read_amount("highlight", usage_amount.highlight);
	usage_amount.rim = read_amount("rim", usage_amount.rim);
	usage_amount.shade_rim = read_amount("shadeRim", usage_amount.shade_rim);
	usage_amount.matcap = read_amount("matcap", usage_amount.matcap);
	usage_amount.angel_ring = read_amount("angelRing", usage_amount.angel_ring);
	usage_amount.outline = read_amount("outline", usage_amount.outline);
	light_response.set_light_color_usage_amount(usage_amount);
	light_response.set_light_intensity_limited(read_boolean(settings, "isLightIntensityLimited").unwrap_or(defaults.is_light_intensity_limited()));
	light_response.set_environment_diffuse(read_boolean(settings, "isEnvironmentDiffuse").unwrap_or(defaults.is_environment_diffuse()));
	light_response.set_light_probe_diffuse(read_boolean(settings, "isLightProbeDiffuse").unwrap_or(defaults.is_light_probe_diffuse()));
	light_response.set_lightmap_diffuse(read_boolean(settings, "isLightmapDiffuse").unwrap_or(defaults.is_lightmap_diffuse()));
	let specular = defaults.get_specular();
	let specular_settings = read_group(settings, "specular");
	light_response.set_specular(read_number(specular_settings, "strength").unwrap_or(specular.strength), read_number(specular_settings, "exponent").unwrap_or(specular.exponent), read_number(specular_settings, "feather").unwrap_or(specular.feather), read_vector(specular_settings, "color").unwrap_or(specular.color));
	let specular_ramp_settings = read_group(settings, "specularRamp");
	light_response.set_specular_ramp(ToonSpecularRamp { positions: read_number_list(specular_ramp_settings, "positions").unwrap_or_default(), colors: read_color_list(specular_ramp_settings, "colors").unwrap_or_default(), feathers: read_number_list(specular_ramp_settings, "feathers").unwrap_or_default() });
	match ramp_texture {
		Some(ramp_texture) => {
			let ramp_settings = read_group(settings, "rampTexture");
			let ramp_defaults = ToonRampTextureOptions::default();
			light_response.set_ramp_texture_with_options(Some(ramp_texture), read_boolean(ramp_settings, "isHalfLambert").unwrap_or(true), ToonRampTextureOptions { row_count: read_integer(ramp_settings, "rowCount").map_or(ramp_defaults.row_count, |value| value.max(1) as u32), has_specular_rows: read_boolean(ramp_settings, "hasSpecularRows").unwrap_or(ramp_defaults.has_specular_rows) });
		}
		None => {
			if light_response.get_ramp_texture().is_some() {
				light_response.set_ramp_texture(None, true);
			}
			apply_shade_settings(light_response, settings);
		}
	}
	renderer.set_outline_color(read_vector(settings, "outlineColor").unwrap_or(DEFAULT_OUTLINE_COLOR));
	let distance_settings = read_group(settings, "outlineDistanceScale");
	renderer.set_outline_distance_scale(read_number(distance_settings, "referenceDistance").unwrap_or(DEFAULT_OUTLINE_DISTANCE_SCALE[0]), read_number(distance_settings, "minimumScale").unwrap_or(DEFAULT_OUTLINE_DISTANCE_SCALE[1]), read_number(distance_settings, "maximumScale").unwrap_or(DEFAULT_OUTLINE_DISTANCE_SCALE[2]));
	let fade_settings = read_group(settings, "outlineFadeDistance");
	renderer.set_outline_fade_distance(read_number(fade_settings, "nearDistance").unwrap_or(0.0), read_number(fade_settings, "farDistance").unwrap_or(0.0));
}

//==============================================================================
/// 그늘 걸기. (램프 텍스처가 없을 때)
//==============================================================================
fn apply_shade_settings(light_response: &mut ToonLightResponse, settings: &Value) {
	if let Some(ramp_settings) = read_given(settings, "shadeRamp") {
		let positions = read_number_list(ramp_settings, "positions").unwrap_or_default();
		let feathers = read_number_list(ramp_settings, "feathers").unwrap_or_else(|| vec![0.0; positions.len()]);
		light_response.set_shade_ramp(&positions, &read_color_list(ramp_settings, "colors").unwrap_or_default(), &feathers, read_boolean(ramp_settings, "isHalfLambert").unwrap_or(true));
		return;
	}
	if let Some(ramp_settings) = read_given(settings, "bandRamp") {
		light_response.set_band_ramp(&read_number_list(ramp_settings, "thresholds").unwrap_or_default(), &read_number_list(ramp_settings, "values").unwrap_or_default(), read_boolean(ramp_settings, "isHalfLambert").unwrap_or(true));
		return;
	}
	if let Some(band_count) = read_integer(settings, "bandCount") {
		light_response.set_band_count(band_count.max(0) as u32);
		return;
	}
	let shade_settings = read_group(settings, "shade");
	let defaults = ToonShade::default();
	light_response.set_shade(ToonShade {
		step: read_number(shade_settings, "step").unwrap_or(defaults.step),
		feather: read_number(shade_settings, "feather").unwrap_or(defaults.feather),
		color: read_vector(shade_settings, "color").unwrap_or(defaults.color),
		second_step: read_number(shade_settings, "secondStep").unwrap_or(defaults.second_step),
		second_feather: read_number(shade_settings, "secondFeather").unwrap_or(defaults.second_feather),
		second_color: read_vector(shade_settings, "secondColor").unwrap_or(defaults.second_color),
		is_half_lambert: read_boolean(shade_settings, "isHalfLambert").unwrap_or(defaults.is_half_lambert),
	});
}

//==============================================================================
/// 앞머리 그림자 설정 읽기. (적은 칸만, 나머지는 처음 값)
//==============================================================================
pub(crate) fn read_hair_shadow(settings: &Value) -> HairShadowSettings {
	let defaults = HairShadowSettings::default();
	HairShadowSettings {
		offset: read_number(settings, "offset").unwrap_or(defaults.offset),
		color: read_vector(settings, "color").unwrap_or(defaults.color),
		strength: read_number(settings, "strength").unwrap_or(defaults.strength),
		softness: read_number(settings, "softness").unwrap_or(defaults.softness),
		resolution_scale: read_number(settings, "resolutionScale").unwrap_or(defaults.resolution_scale),
		light_direction: read_vector(settings, "lightDirection"),
		path: read_text(settings, "path").map(|path| if path == "screenSpace" { FrontHairShadowPath::ScreenSpace } else { FrontHairShadowPath::Mesh }),
	}
}

//==============================================================================
/// 반사 프로브의 값 읽기. (구역을 적지 않으면 자리 둘레의 한 변 10 상자)
//==============================================================================
pub(crate) fn read_reflection_probe_options(settings: &Value, default_extent: f64) -> ReflectionProbeOptions {
	let position: [f64; 3] = read_vector(settings, "position").unwrap_or([0.0; 3]);
	let defaults = ReflectionProbeOptions { position, minimum: position.map(|value| value - default_extent), maximum: position.map(|value| value + default_extent), ..ReflectionProbeOptions::default() };
	ReflectionProbeOptions {
		position,
		minimum: read_vector(settings, "minimum").unwrap_or(defaults.minimum),
		maximum: read_vector(settings, "maximum").unwrap_or(defaults.maximum),
		blend_distance: read_number(settings, "blendDistance").unwrap_or(defaults.blend_distance),
		priority: read_number(settings, "priority").unwrap_or(defaults.priority),
		intensity: read_number(settings, "intensity").unwrap_or(defaults.intensity),
		is_box_projected: read_boolean(settings, "isBoxProjected").unwrap_or(defaults.is_box_projected),
		projection_minimum: read_vector(settings, "projectionMinimum"),
		projection_maximum: read_vector(settings, "projectionMaximum"),
		near_distance: read_number(settings, "nearDistance").unwrap_or(defaults.near_distance),
		far_distance: read_number(settings, "farDistance").unwrap_or(defaults.far_distance),
		refresh: match read_text(settings, "refresh") {
			Some("manual") => ReflectionProbeRefresh::Manual,
			Some("continuous") => ReflectionProbeRefresh::Continuous,
			_ => ReflectionProbeRefresh::Once,
		},
	}
}

//==============================================================================
/// 후처리 짓기. (생성 옵션은 바꿀 수 없어 그 칸이 바뀌거나 적었던 칸을 지우면 다시 짓는다)
///
/// # 인자
/// - `gl`: GL 컨텍스트.
/// - `width`: 출력 너비.
/// - `height`: 출력 높이.
/// - `settings`: postProcess 구역.
/// - `color_space`: 색 공간.
///
/// # 돌려줌
/// 후처리. (짓지 못하면 Err)
//==============================================================================
pub(crate) fn create_post_process(gl: &GlContext, width: i32, height: i32, settings: &Value, color_space: ColorSpace) -> Result<PostProcessStack, String> {
	PostProcessStack::new_with_options(gl, width, height, PostProcessStackOptions {
		sample_count: read_integer(settings, "sampleCount").unwrap_or(0),
		use_float_color: read_boolean(settings, "useFloatColor").unwrap_or(true),
		depth_bits: read_integer(settings, "depthBits").unwrap_or(16),
		// set_lit_area 가 씬 깊이로 월드 자리를 되짚는다.
		use_depth_texture: read_given(settings, "litArea").is_some(),
		use_stencil: read_boolean(settings, "useStencil").unwrap_or(false),
		color_space,
		..PostProcessStackOptions::default()
	})
}

//==============================================================================
/// 후처리의 값 걸기. (적은 칸만, 갓 지은 후처리나 적은 칸이 줄지 않은 후처리에)
///
/// # 인자
/// - `gl`: GL 컨텍스트.
/// - `post_process`: 후처리.
/// - `settings`: postProcess 구역. (litArea 는 카메라가 있어야 해 Scene3D 가 그릴 때 건다)
/// - `color_lookup`: colorLookup.file 을 읽은 색 표. (텍스처, 입력 범위의 두 끝)
///
/// # 돌려줌
/// 판을 다시 짓지 못하면 Err.
//==============================================================================
pub(crate) fn apply_post_process_settings(gl: &GlContext, post_process: &mut PostProcessStack, settings: &Value, color_lookup: Option<(GlTexture, ([f64; 3], [f64; 3]))>) -> Result<(), String> {
	if let Some(sample_count) = read_integer(settings, "sampleCount").filter(|sample_count| *sample_count != 0) {
		post_process.set_sample_count(gl, sample_count)?;
	}
	if let Some(resolution_scale) = read_number(settings, "resolutionScale") {
		post_process.set_resolution_scale(gl, resolution_scale)?;
	}
	if let Some(is_discarded) = read_boolean(settings, "isMultisampleDiscardedAfterResolve") {
		post_process.set_multisample_discarded_after_resolve(is_discarded);
	}
	if let Some(exposure) = read_number(settings, "exposure") {
		post_process.set_exposure(exposure);
	}
	if read_given(settings, "toneMapping").is_some() || read_given(settings, "whitePoint").is_some() {
		post_process.set_tone_mapping(read_text(settings, "toneMapping").map_or(post_process.get_tone_mapping(), read_tone_mapping), read_number(settings, "whitePoint"));
	}
	if let Some(bloom_settings) = read_given(settings, "bloom") {
		apply_bloom_settings(gl, post_process, bloom_settings)?;
	}
	if let Some(glare_settings) = read_given(settings, "glare") {
		// 줄 수와 패스 수는 품질 항목을 따르는 칸이라, 적지 않으면 지금 값으로 둔다. (같은 값이면 따름을 풀지 않는다)
		let current_glare = post_process.get_glare();
		let mut glare = crate::graphics3d::postprocessstack::GlareSettings { streak_count: current_glare.streak_count, pass_count: current_glare.pass_count, ..Default::default() };
		let read_rounded = |name: &str| read_number(glare_settings, name).map(|value| (value + 0.5).floor() as i32);
		glare.is_enabled = read_boolean(glare_settings, "isEnabled").unwrap_or(glare.is_enabled);
		glare.streak_count = read_rounded("streakCount").unwrap_or(glare.streak_count);
		glare.pass_count = read_rounded("passCount").unwrap_or(glare.pass_count);
		glare.attenuation = read_number(glare_settings, "attenuation").unwrap_or(glare.attenuation);
		glare.strength = read_number(glare_settings, "strength").unwrap_or(glare.strength);
		glare.rotation = read_number(glare_settings, "rotation").unwrap_or(glare.rotation);
		post_process.set_glare(glare);
	}
	if let Some(brightness) = read_number(settings, "brightness") {
		post_process.set_brightness(brightness);
	}
	if let Some(grade_settings) = read_given(settings, "colorGrade") {
		post_process.set_color_grade(read_number(grade_settings, "saturation").unwrap_or(1.0), read_number(grade_settings, "contrast").unwrap_or(1.0), read_vector(grade_settings, "toneColor").unwrap_or([1.0; 3]), read_number(grade_settings, "toneAmount").unwrap_or(0.0), read_vector(grade_settings, "hazeColor").unwrap_or([0.0; 3]), read_number(grade_settings, "hazeAmount").unwrap_or(0.0));
	}
	if let Some(vignette_strength) = read_number(settings, "vignetteStrength") {
		post_process.set_vignette(vignette_strength);
	}
	if let Some((texture, domain)) = color_lookup {
		post_process.set_color_lookup(Some(texture), read_number(read_group(settings, "colorLookup"), "strength").unwrap_or(1.0), Some(domain))?;
	}
	if let Some(fxaa_settings) = read_given(settings, "fxaa") {
		post_process.set_fxaa(read_boolean(fxaa_settings, "isEnabled").unwrap_or(true), read_number(fxaa_settings, "sharpenStrength").unwrap_or(0.0));
	}
	if let Some(occlusion_settings) = read_given(settings, "ambientOcclusion") {
		apply_ambient_occlusion_settings(post_process, occlusion_settings);
	}
	if let Some(capsule_settings) = read_given(settings, "capsuleOcclusion") {
		let defaults = CapsuleOcclusion::default();
		let capsules = read_group(capsule_settings, "capsules").as_array().map_or(Vec::new(), |items| items.iter().map(|item| OcclusionCapsule { start: read_vector(item, "start").unwrap_or([0.0; 3]), end: read_vector(item, "end").unwrap_or([0.0; 3]), radius: read_number(item, "radius").unwrap_or(0.0) }).collect());
		post_process.set_capsule_occlusion(Some(&CapsuleOcclusion { capsules, strength: read_number(capsule_settings, "strength").unwrap_or(defaults.strength), maximum_distance: read_number(capsule_settings, "maximumDistance") }));
	}
	if let Some(rim_settings) = read_given(settings, "depthRim") {
		let defaults = DepthRimSettings::default();
		post_process.set_depth_rim(&DepthRimSettings {
			is_enabled: read_boolean(rim_settings, "isEnabled").unwrap_or(defaults.is_enabled),
			width: read_number(rim_settings, "width").unwrap_or(defaults.width),
			threshold: read_number(rim_settings, "threshold").unwrap_or(defaults.threshold),
			color: read_vector(rim_settings, "color").unwrap_or(defaults.color),
			strength: read_number(rim_settings, "strength").unwrap_or(defaults.strength),
			light_direction_amount: read_number(rim_settings, "lightDirectionAmount").unwrap_or(defaults.light_direction_amount),
			light_direction: read_vector(rim_settings, "lightDirection"),
		});
		// 적은 것은 낮은 품질 단계가 끄지 않는다. (어디서 열어도 같은 화면)
		post_process.set_quality_following(QualityItem::DepthRim, false);
	}
	if let Some(scattering_settings) = read_given(settings, "subsurfaceScattering") {
		let defaults = SubsurfaceScatteringSettings::default();
		post_process.set_subsurface_scattering(&SubsurfaceScatteringSettings {
			is_enabled: read_boolean(scattering_settings, "isEnabled").unwrap_or(defaults.is_enabled),
			scatter_width: read_number(scattering_settings, "scatterWidth").unwrap_or(defaults.scatter_width),
			falloff_color: read_vector(scattering_settings, "falloffColor").unwrap_or(defaults.falloff_color),
			strength_color: read_vector(scattering_settings, "strengthColor").unwrap_or(defaults.strength_color),
		});
	}
	if let Some(reflection_settings) = read_given(settings, "screenReflection") {
		// 해상도 배율과 걸음 수는 품질 항목을 따르는 칸이라, 적지 않으면 지금 값으로 둔다.
		let current_reflection = post_process.get_screen_reflection();
		let defaults = crate::graphics3d::screenreflection::ScreenReflectionSettings::default();
		post_process.set_screen_reflection(&crate::graphics3d::screenreflection::ScreenReflectionSettings {
			is_enabled: read_boolean(reflection_settings, "isEnabled").unwrap_or(defaults.is_enabled),
			resolution_scale: read_number(reflection_settings, "resolutionScale").unwrap_or(current_reflection.resolution_scale),
			maximum_steps: read_integer(reflection_settings, "maximumSteps").unwrap_or(current_reflection.maximum_steps),
			thickness: read_number(reflection_settings, "thickness").unwrap_or(defaults.thickness),
			maximum_distance: read_number(reflection_settings, "maximumDistance").unwrap_or(defaults.maximum_distance),
			quantize_steps: read_integer(reflection_settings, "quantizeSteps").unwrap_or(defaults.quantize_steps),
			edge_fade: read_number(reflection_settings, "edgeFade").unwrap_or(defaults.edge_fade),
			maximum_roughness: read_number(reflection_settings, "maximumRoughness").unwrap_or(defaults.maximum_roughness),
		});
		post_process.set_quality_following(QualityItem::ScreenSpaceReflection, false);
	}
	Ok(())
}

//==============================================================================
/// 블룸 걸기. (levelCount 를 적으면 다단 블룸)
//==============================================================================
fn apply_bloom_settings(gl: &GlContext, post_process: &mut PostProcessStack, settings: &Value) -> Result<(), String> {
	post_process.set_bloom(read_boolean(settings, "isEnabled").unwrap_or(true), read_number(settings, "strength").unwrap_or(DEFAULT_BLOOM_STRENGTH), read_number(settings, "thresholdStart").unwrap_or(DEFAULT_BLOOM_THRESHOLD_START), read_number(settings, "thresholdEnd").unwrap_or(DEFAULT_BLOOM_THRESHOLD_END));
	if let Some(level_count) = read_integer(settings, "levelCount") {
		post_process.set_bloom_levels(gl, level_count.max(0) as usize, read_number(settings, "threshold").unwrap_or(DEFAULT_BLOOM_LEVEL_THRESHOLD), read_number(settings, "knee").unwrap_or(DEFAULT_BLOOM_LEVEL_KNEE))?;
	}
	if let Some(is_float_color) = read_boolean(settings, "isFloatColor") {
		post_process.set_bloom_float_color(gl, is_float_color)?;
	}
	if let Some(resolution_scale) = read_number(settings, "resolutionScale") {
		post_process.set_bloom_resolution_scale(gl, resolution_scale)?;
	}
	if let Some(maximum_iteration_count) = read_integer(settings, "maximumIterationCount") {
		post_process.set_bloom_maximum_iteration_count(gl, maximum_iteration_count)?;
	}
	Ok(())
}

//==============================================================================
/// 모서리 어둠 걸기. (isEnabled 를 적지 않으면 켤지와 해상도는 품질 단계의 몫이다)
//==============================================================================
fn apply_ambient_occlusion_settings(post_process: &mut PostProcessStack, settings: &Value) {
	let defaults = AmbientOcclusionSettings::default();
	let intensity = read_number(settings, "intensity").unwrap_or(defaults.intensity);
	let radius = read_number(settings, "radius").unwrap_or(defaults.radius);
	let direct_lighting_strength = read_number(settings, "directLightingStrength").unwrap_or(defaults.direct_lighting_strength);
	match read_boolean(settings, "isEnabled") {
		Some(is_enabled) => {
			post_process.set_ambient_occlusion(is_enabled, intensity, radius, read_number(settings, "resolutionScale").unwrap_or(defaults.resolution_scale), direct_lighting_strength);
		}
		None => {
			post_process.set_ambient_occlusion_parameters(intensity, radius, direct_lighting_strength);
		}
	}
	if let Some(method) = read_text(settings, "method") {
		post_process.set_ambient_occlusion_method(if method == "light" { AmbientOcclusionMethod::Light } else { AmbientOcclusionMethod::Standard });
	}
	if let Some(color) = read_vector(settings, "color") {
		post_process.set_ambient_occlusion_color(color);
	}
	if let Some(is_multi_bounce) = read_boolean(settings, "isMultiBounce") {
		post_process.set_ambient_occlusion_multi_bounce(is_multi_bounce);
	}
}

//==============================================================================
/// 화면 바깥선의 값 걸기. (적은 칸만)
///
/// # 인자
/// - `screen_outline`: 화면 바깥선.
/// - `settings`: screenOutline 구역.
//==============================================================================
pub(crate) fn apply_screen_outline_settings(screen_outline: &mut ScreenOutline, settings: &Value) {
	if let Some(color) = read_vector(settings, "color") {
		screen_outline.set_color(color);
	}
	screen_outline.clear_line_colors();
	for entry in read_group(settings, "lineColors").as_array().map_or(&[][..], Vec::as_slice) {
		if let (Some(line_id), Some(color)) = (read_integer(entry, "lineId"), read_vector(entry, "color")) {
			screen_outline.set_line_color(line_id.max(0) as u32, color);
		}
	}
	if read_given(settings, "width").is_some() || read_given(settings, "unit").is_some() {
		screen_outline.set_width(read_number(settings, "width").unwrap_or(DEFAULT_SCREEN_OUTLINE_WIDTH), if read_text(settings, "unit") == Some("world") { OutlineWidthUnit::World } else { OutlineWidthUnit::Pixel });
	}
	if let Some(crease_settings) = read_given(settings, "crease") {
		screen_outline.set_crease(read_number(crease_settings, "angle").unwrap_or(DEFAULT_CREASE_ANGLE), read_number(crease_settings, "width").unwrap_or(1.0), read_number(crease_settings, "opacity").unwrap_or(1.0));
	}
	if let Some(focus_distance) = read_number(settings, "focusDistance") {
		screen_outline.set_focus_distance(focus_distance);
	}
	if let Some(depth_threshold) = read_number(settings, "depthThreshold") {
		screen_outline.set_depth_threshold(depth_threshold);
	}
	if let Some(depth_margin) = read_number(settings, "depthMargin") {
		screen_outline.set_depth_margin(depth_margin);
	}
	if let Some(resolution_scale) = read_number(settings, "resolutionScale") {
		screen_outline.set_resolution_scale(resolution_scale);
	}
}

//==============================================================================
/// 적었던 칸이 지워졌는지. (안쪽 객체까지, 지워진 칸은 처음 값으로 돌아가야 해 객체를 다시 짓는다)
///
/// # 인자
/// - `previous`: 앞의 값.
/// - `next`: 지금 값.
///
/// # 돌려줌
/// 지워진 칸이 있으면 true.
//==============================================================================
pub(crate) fn has_removed_setting(previous: Option<&Value>, next: Option<&Value>) -> bool {
	let Some(previous) = previous.filter(|previous| !previous.is_null()) else {
		return false;
	};
	let Some(next) = next.filter(|next| !next.is_null()) else {
		return true;
	};
	previous.as_object().is_some_and(|record| record.iter().any(|(name, value)| has_removed_setting(Some(value), next.get(name))))
}

//==============================================================================
/// 기본 도형의 배열. (MeshBuilder::add_part 에 넘기는 도형, 적지 않은 칸은 원본 MESH_PARAMETER_TABLE 의 처음 값)
///
/// # 인자
/// - `settings`: 물체의 mesh.
///
/// # 돌려줌
/// 도형.
//==============================================================================
pub(crate) fn create_scene_geometry(settings: &Value) -> ToonGeometry {
	let read_size = |name: &str, default_value: f64| read_number(settings, name).unwrap_or(default_value);
	let read_count = |name: &str, default_value: u32| read_number(settings, name).map_or(default_value, |value| value.max(0.0) as u32);
	match read_text(settings, "type").unwrap_or("box") {
		"roundedBox" => {
			create_rounded_box_geometry(read_size("width", 1.0), read_size("height", 1.0), read_size("depth", 1.0), read_count("segments", 4), read_size("radius", 0.1))
		}
		"sphere" => {
			create_sphere_geometry(read_size("radius", 0.5), read_count("widthSegments", 48), read_count("heightSegments", 32), std::f64::consts::PI)
		}
		"cylinder" => {
			create_cylinder_geometry(read_size("radiusTop", 0.5), read_size("radiusBottom", 0.5), read_size("height", 1.0), read_count("radialSegments", 48))
		}
		"capsule" => {
			create_capsule_geometry(read_size("radius", 0.25), read_size("length", 0.5), read_count("capSegments", 12), read_count("radialSegments", 32))
		}
		"torus" => {
			create_torus_geometry(read_size("radius", 0.4), read_size("tube", 0.1), read_count("radialSegments", 20), read_count("tubularSegments", 48), std::f64::consts::TAU)
		}
		"plane" => {
			// 위(+Y)를 보는 네모 한 장. (u 는 +X, v 는 +Z 로 커진다, 상자의 윗면과 같은 자리)
			let half_width = read_size("width", 1.0) * 0.5;
			let half_depth = read_size("depth", 1.0) * 0.5;
			ToonGeometry {
				positions: vec![-half_width, 0.0, -half_depth, -half_width, 0.0, half_depth, half_width, 0.0, half_depth, half_width, 0.0, -half_depth],
				normals: [0.0, 1.0, 0.0].repeat(4),
				indices: vec![0, 1, 2, 0, 2, 3],
				uvs: vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 0.0],
				uvs1: Vec::new(),
			}
		}
		"wedge" => {
			create_wedge_geometry(read_size("width", 1.0), read_size("height", 1.0), read_size("depth", 1.0))
		}
		"prism" => {
			create_prism_geometry(read_size("width", 1.0), read_size("height", 1.0), read_size("depth", 1.0))
		}
		"pyramid" => {
			create_pyramid_geometry(read_size("width", 1.0), read_size("height", 1.0), read_size("depth", 1.0))
		}
		"stairs" => {
			create_stairs_geometry(read_size("width", 1.0), read_size("height", 1.0), read_size("depth", 1.0), read_count("stepCount", 5))
		}
		"doorway" => {
			create_doorway_geometry(read_size("width", 2.0), read_size("height", 2.5), read_size("depth", 0.2), read_size("openingWidth", 1.0), read_size("openingHeight", 2.0), read_size("openingBottom", 0.0), read_size("archHeight", 0.0), read_count("archSegments", 12))
		}
		_ => {
			create_box_geometry(read_size("width", 1.0), read_size("height", 1.0), read_size("depth", 1.0))
		}
	}
}

//==============================================================================
/// 선형 색 하나를 그리기 꼴의 sRGB 색으로. (툰의 틴트와 빛남 색, 렌더러가 색 공간의 곡선으로 되돌린다)
//==============================================================================
fn encode_color_channel(value: f64, color_space: ColorSpace) -> f64 {
	let amount = value.max(0.0);
	if color_space != ColorSpace::Linear {
		return pow(amount, 1.0 / 2.2);
	}
	if amount <= 0.0031308 { amount * 12.92 } else { 1.055 * pow(amount, 1.0 / 2.4) - 0.055 }
}

//==============================================================================
/// 선형 색을 화면 색으로. (후처리 없이 화면에 바로 그릴 때의 바탕색)
//==============================================================================
pub(crate) fn encode_display_color(color: [f64; 3], color_space: ColorSpace) -> [f64; 3] {
	color.map(|value| encode_color_channel(value, color_space).min(1.0))
}

//==============================================================================
/// 모형 파일의 재질을 툰의 그리기 꼴로. (바탕색, 바탕 그림, 노멀 맵, 빛남, 면과 알파)
///
/// # 인자
/// - `followed`: 이어받을 모형의 재질.
/// - `color_space`: 색 공간.
///
/// # 돌려줌
/// 그리기 꼴.
//==============================================================================
fn read_followed_toon_options(followed: &FollowedMaterial, color_space: ColorSpace) -> ToonDrawOptions<'static> {
	let gltf_material = followed.gltf_material;
	let base_color: [f64; 4] = read_vector(read_group(gltf_material, "pbrMetallicRoughness"), "baseColorFactor").unwrap_or([1.0; 4]);
	let emissive_factor: [f64; 3] = read_vector(gltf_material, "emissiveFactor").unwrap_or([0.0; 3]);
	// 번호 범위와 바깥선은 스킨 모형의 드로어블이 정해 처음 값으로 둔다.
	let mut options = ToonDrawOptions { has_outline: true, ..create_surface_draw_options(gltf_material, 0, 0).read_draw_options() };
	options.base_color_texture = followed.textures.get("baseColorTexture").copied();
	options.normal_texture = followed.textures.get("normalTexture").copied();
	options.emissive_texture = followed.textures.get("emissiveTexture").copied();
	if base_color[..3] != [1.0; 3] {
		options.tint_color = [encode_color_channel(base_color[0], color_space), encode_color_channel(base_color[1], color_space), encode_color_channel(base_color[2], color_space), 1.0];
	}
	if emissive_factor.iter().any(|value| *value > 0.0) {
		options.emissive_color = emissive_factor.map(|value| encode_color_channel(value, color_space));
	}
	if options.normal_texture.is_some() {
		options.normal_scale = read_number(read_group(gltf_material, "normalTexture"), "scale").unwrap_or(options.normal_scale);
	}
	options
}

//==============================================================================
/// 그리기 꼴의 칸 걸기. (표에 있는 적은 칸만, 텍스처 칸은 지은 텍스처로, 스텐실은 StencilState 로)
///
/// # 인자
/// - `options`: 고칠 꼴.
/// - `settings`: 씬 파일의 값.
/// - `table`: 아는 칸의 표.
/// - `textures`: 칸 이름 → 텍스처.
//==============================================================================
pub(crate) fn apply_draw_options(options: &mut ToonDrawOptions<'static>, settings: &Value, table: SceneTable, textures: &SceneTextureTable) {
	for (name, value_type) in table {
		let Some(value) = read_given(settings, name) else {
			continue;
		};
		if *value_type == SceneValueType::Texture {
			if let Some(texture) = textures.get(name) {
				apply_draw_texture(options, name, *texture);
			}
		}
		else {
			apply_draw_value(options, name, value);
		}
	}
}

//==============================================================================
/// 그리기 꼴의 텍스처 칸 하나 걸기.
///
/// # 돌려줌
/// 아는 칸이면 true. (표의 텍스처 칸을 다 아는지 시험이 본다)
//==============================================================================
pub(crate) fn apply_draw_texture(options: &mut ToonDrawOptions<'static>, name: &str, texture: GlTexture) -> bool {
	let field = match name {
		"baseColorTexture" => &mut options.base_color_texture,
		"emissiveTexture" => &mut options.emissive_texture,
		"normalTexture" => &mut options.normal_texture,
		"maskTexture" => &mut options.mask_texture,
		"controlTexture" => &mut options.control_texture,
		"decalTexture" => &mut options.decal_texture,
		"shadeColorTexture" => &mut options.shade_color_texture,
		"faceShadowTexture" => &mut options.face_shadow_texture,
		"hairShiftTexture" => &mut options.hair_shift_texture,
		"matcapTexture" => &mut options.matcap_texture,
		"matcapNormalTexture" => &mut options.matcap_normal_texture,
		"angelRingTexture" => &mut options.angel_ring_texture,
		"hatchingTexture" => &mut options.hatching_texture,
		"outlineWidthTexture" => &mut options.outline_width_texture,
		"outlineColorTexture" => &mut options.outline_color_texture,
		_ => {
			return false;
		}
	};
	*field = Some(texture);
	true
}

//==============================================================================
/// 그리기 꼴의 값 칸 하나 걸기. (칸 이름 → 꼴의 칸)
///
/// # 돌려줌
/// 아는 칸이면 true. (표의 칸을 다 아는지 시험이 본다)
//==============================================================================
pub(crate) fn apply_draw_value(options: &mut ToonDrawOptions<'static>, name: &str, value: &Value) -> bool {
	let number = value.as_f64().unwrap_or(0.0);
	let is_true = value.as_bool() == Some(true);
	let text = value.as_str().unwrap_or("");
	let color: [f64; 3] = read_vector_value(value).unwrap_or([0.0; 3]);
	let vector: [f64; 4] = read_vector_value(value).unwrap_or([0.0; 4]);
	match name {
		"castsShadow" => options.casts_shadow = is_true,
		"receivesShadow" => options.receives_shadow = is_true,
		"castsCharacterShadow" => options.casts_character_shadow = is_true,
		"receivesCharacterShadow" => options.receives_character_shadow = is_true,
		"shadowExtinction" => options.shadow_extinction = number,
		"tintColor" => options.tint_color = vector,
		"tintAmount" => options.tint_amount = Some(number),
		"alpha" => options.alpha = number,
		"alphaCutoff" => options.alpha_cutoff = number,
		"isAlphaIgnored" => options.is_alpha_ignored = is_true,
		"blendMode" => options.blend_mode = read_blend_mode(text),
		"cullMode" => options.cull_mode = Some(read_cull_mode(text)),
		"renderQueue" => options.render_queue = number as i32,
		"depthWrite" => options.depth_write = Some(is_true),
		"depthCompare" => options.depth_compare = Some(read_compare_function(text)),
		"stencilState" => options.stencil_state = Some(read_stencil_state(value)),
		"isDepthPrepassed" => options.is_depth_prepassed = is_true,
		"isCulled" => options.is_culled = is_true,
		"isDrawnAfterPostProcess" => options.is_drawn_after_post_process = is_true,
		"lineId" => options.line_id = Some(number.max(0.0) as u32),
		"hasOutline" => options.has_outline = is_true,
		"hasScreenOutline" => options.has_screen_outline = is_true,
		"hasCreaseLine" => options.has_crease_line = is_true,
		"depthRimStrength" => options.depth_rim_strength = number,
		"screenReflection" => options.screen_reflection = Some(number),
		"isHairShadowCaster" => options.is_hair_shadow_caster = is_true,
		"receivesHairShadow" => options.receives_hair_shadow = is_true,
		"uvTransform" => options.uv_transform = vector,
		"normalScale" => options.normal_scale = number,
		"boxProjectionScale" => options.box_projection_scale = number,
		"colorScale" => options.color_scale = number,
		"glowScale" => options.glow_scale = number,
		"emissiveColor" => options.emissive_color = color,
		"emissiveIntensity" => options.emissive_intensity = number,
		"softEdge" => options.soft_edge = number,
		"shadeOffset" => options.shade_offset = number,
		"specularScale" => options.specular_scale = number,
		"rimScale" => options.rim_scale = number,
		"dissolveMode" => {
			options.dissolve_mode = match text {
				"mask" => ToonDissolveMode::Mask,
				"uv" => ToonDissolveMode::Uv,
				"position" => ToonDissolveMode::Position,
				_ => ToonDissolveMode::None,
			};
		}
		"dissolveAmount" => options.dissolve_amount = number,
		"dissolveFeather" => options.dissolve_feather = number,
		"dissolveOrigin" => options.dissolve_origin = color,
		"dissolveDirection" => options.dissolve_direction = color,
		"dissolveNoiseStrength" => options.dissolve_noise_strength = number,
		"dissolveNoiseScale" => options.dissolve_noise_scale = number,
		"dissolveEdgeWidth" => options.dissolve_edge_width = number,
		"dissolveColor" => options.dissolve_color = color,
		"dissolveEmission" => options.dissolve_emission = number,
		"isFakeShadow" => options.is_fake_shadow = is_true,
		"fakeShadowDirection" => options.fake_shadow_direction = color,
		"fakeShadowOffset" => options.fake_shadow_offset = number,
		"fakeShadowColor" => options.fake_shadow_color = color,
		"decalColor" => {
			let items = value.as_array().map_or(&[][..], Vec::as_slice);
			options.decal_color = std::array::from_fn(|index| items.get(index).and_then(Value::as_f64).unwrap_or(options.decal_color[index]));
		}
		"decalEmission" => options.decal_emission = number,
		"decalUvTransform" => options.decal_uv_transform = vector,
		"minimumBrightness" => options.minimum_brightness = number,
		"maximumBrightness" => options.maximum_brightness = number,
		"shadeGradeStrength" => options.shade_grade_strength = number,
		"shadeColorBlend" => options.shade_color_blend = if text == "replace" { ToonShadeColorBlend::Replace } else { ToonShadeColorBlend::Multiply },
		"faceForward" => options.face_forward = color,
		"faceRight" => options.face_right = color,
		"faceShadowSoftness" => options.face_shadow_softness = number,
		"hairHighlightStrength" => options.hair_highlight_strength = number,
		"hairHighlightColor" => options.hair_highlight_color = color,
		"hairHighlightExponent" => options.hair_highlight_exponent = number,
		"hairHighlightShift" => options.hair_highlight_shift = number,
		"hairHighlightFeather" => options.hair_highlight_feather = number,
		"hairHighlightSecondaryStrength" => options.hair_highlight_secondary_strength = number,
		"hairHighlightSecondaryColor" => options.hair_highlight_secondary_color = color,
		"hairHighlightSecondaryExponent" => options.hair_highlight_secondary_exponent = number,
		"hairHighlightSecondaryShift" => options.hair_highlight_secondary_shift = number,
		"hairTangentAxis" => options.hair_tangent_axis = if text == "u" { ToonHairTangentAxis::U } else { ToonHairTangentAxis::V },
		"hairShiftScale" => options.hair_shift_scale = number,
		"rampRow" => options.ramp_row = number.max(0.0) as u32,
		"rampRowFromControl" => options.ramp_row_from_control = is_true,
		"specularRampOffsetStrength" => options.specular_ramp_offset_strength = number,
		"vertexShadeOffsetChannel" => options.vertex_shade_offset_channel = Some(read_vertex_channel(text)),
		"vertexShadeOffsetScale" => options.vertex_shade_offset_scale = number,
		"vertexDiffuseChannel" => options.vertex_diffuse_channel = Some(read_vertex_channel(text)),
		"vertexDiffuseStrength" => options.vertex_diffuse_strength = number,
		"sunDirectionOverride" => options.sun_direction_override = Some(color),
		"sunDirectionSpace" => {
			options.sun_direction_space = match text {
				"view" => ToonSunDirectionSpace::View,
				"world" => ToonSunDirectionSpace::World,
				_ => ToonSunDirectionSpace::Object,
			};
		}
		"sunDirectionBlend" => options.sun_direction_blend = if text == "add" { ToonSunDirectionBlend::Add } else { ToonSunDirectionBlend::Replace },
		"matcapStrength" => options.matcap_strength = number,
		"matcapBlend" => options.matcap_blend = if text == "add" { ToonMatcapBlend::Add } else { ToonMatcapBlend::Multiply },
		"matcapBlur" => options.matcap_blur = number,
		"matcapUvScale" => options.matcap_uv_scale = number,
		"matcapUvRotation" => options.matcap_uv_rotation = number,
		"isMatcapRollStabilized" => options.is_matcap_roll_stabilized = is_true,
		"isMatcapMaskInverted" => options.is_matcap_mask_inverted = is_true,
		"matcapNormalScale" => options.matcap_normal_scale = number,
		"matcapNormalUvTransform" => options.matcap_normal_uv_transform = vector,
		"angelRingColor" => options.angel_ring_color = color,
		"angelRingOffsetU" => options.angel_ring_offset_u = number,
		"angelRingOffsetV" => options.angel_ring_offset_v = number,
		"isAngelRingAlpha" => options.is_angel_ring_alpha = is_true,
		"hatchingScale" => options.hatching_scale = number,
		"hatchingStrength" => options.hatching_strength = number,
		"hatchingLevels" => {
			let items = value.as_array().map_or(&[][..], Vec::as_slice);
			options.hatching_levels = std::array::from_fn(|index| items.get(index).and_then(Value::as_f64).unwrap_or(options.hatching_levels[index]));
		}
		"parallaxScale" => options.parallax_scale = number,
		"parallaxOffset" => options.parallax_offset = number,
		"isParallaxHeightFromControl" => options.is_parallax_height_from_control = is_true,
		"emissionScroll" => options.emission_scroll = read_vector_value(value).unwrap_or([0.0; 2]),
		"emissionRotationSpeed" => options.emission_rotation_speed = number,
		"isEmissionPingPong" => options.is_emission_ping_pong = is_true,
		"emissionColorShift" => options.emission_color_shift = color,
		"emissionColorShiftSpeed" => options.emission_color_shift_speed = number,
		"emissionViewShift" => options.emission_view_shift = color,
		"emissionViewShiftAmount" => options.emission_view_shift_amount = number,
		"outlineColor" => options.outline_color = Some(vector),
		"outlineWidthScale" => options.outline_width_scale = number,
		"outlineOffsetZ" => options.outline_offset_z = number,
		"outlineVertexDepthScale" => options.outline_vertex_depth_scale = number,
		"outlineBaseColorBlend" => options.outline_base_color_blend = number,
		"outlineBaseColorMode" => options.outline_base_color_mode = if text == "replace" { ToonOutlineBaseColorMode::Replace } else { ToonOutlineBaseColorMode::Multiply },
		"outlineBaseColorScale" => options.outline_base_color_scale = number,
		_ => {
			return false;
		}
	}
	true
}

//==============================================================================
/// 재질 상태 걸기. (MaterialBase, 적은 칸만)
//==============================================================================
fn apply_material_state(material_base: &MaterialBase, settings: &Value) {
	for (name, _) in MATERIAL_STATE_TABLE {
		if let Some(value) = read_given(settings, name) {
			apply_material_state_value(material_base, name, value);
		}
	}
}

//==============================================================================
/// 재질 상태의 칸 하나 걸기.
///
/// # 돌려줌
/// 아는 칸이면 true. (표의 칸을 다 아는지 시험이 본다)
//==============================================================================
pub(crate) fn apply_material_state_value(material_base: &MaterialBase, name: &str, value: &Value) -> bool {
	let number = value.as_f64().unwrap_or(0.0);
	let is_true = value.as_bool() == Some(true);
	let text = value.as_str().unwrap_or("");
	match name {
		"renderQueue" => material_base.set_render_queue(number as i32),
		"blendMode" => material_base.set_blend_mode(Some(read_blend_mode(text))),
		"cullMode" => material_base.set_cull_mode(read_cull_mode(text)),
		"depthTest" => material_base.set_depth_test(is_true),
		"depthWrite" => material_base.set_depth_write(is_true),
		"depthCompare" => material_base.set_depth_compare(read_compare_function(text)),
		"stencilState" => material_base.set_stencil_state(Some(read_stencil_state(value))),
		"alphaCutoff" => material_base.set_alpha_cutoff(number),
		"castsShadow" => material_base.set_casts_shadow(is_true),
		"receivesShadow" => material_base.set_receives_shadow(is_true),
		"receivesIndirect" => material_base.set_receives_indirect(read_indirect_source(text)),
		"receivesFog" => material_base.set_receives_fog(is_true),
		_ => {
			return false;
		}
	}
	true
}

//==============================================================================
/// 툰 재질 꺼내기. (그리기 꼴로 줄 수 없는 상태 셋이 같으면 하나를 나눠 쓴다, 툰 재질마다 셰이더 프로그램을 따로 짓기 때문)
///
/// # 인자
/// - `settings`: 씬 파일의 재질.
/// - `toon_material_table`: 지어 둔 것. (없으면 지어 넣는다)
///
/// # 돌려줌
/// 툰 재질.
//==============================================================================
fn read_toon_material(settings: &Value, toon_material_table: &mut HashMap<String, Rc<ToonMaterial>>) -> Rc<ToonMaterial> {
	let state_list: Vec<(&str, &Value)> = ["depthTest", "receivesIndirect", "receivesFog"].into_iter().filter_map(|name| read_given(settings, name).map(|value| (name, value))).collect();
	let key = state_list.iter().map(|(name, value)| format!("{}:{}", name, value)).collect::<Vec<String>>().join(",");
	toon_material_table.entry(key).or_insert_with(|| {
		let toon_material = ToonMaterial::new(ToonMaterialChunks { name: String::from("sceneToon"), ..ToonMaterialChunks::default() });
		for (name, value) in state_list {
			apply_material_state_value(toon_material.get_material_base(), name, value);
		}
		Rc::new(toon_material)
	}).clone()
}

//==============================================================================
/// 재질을 그리기 꼴로 짓기. (씬 파일의 재질 하나, 모형의 재질을 이어받으면 드로어블마다)
/// - 툰은 재질의 값을 그리기 꼴로 준다. 그래서 재질과 값이 함께 든 꼴을 돌려준다.
///
/// # 인자
/// - `settings`: 씬 파일의 재질.
/// - `textures`: 칸 이름 → 텍스처.
/// - `followed`: 이어받을 모형의 재질. (이어받지 않으면 None)
/// - `color_space`: 색 공간.
/// - `toon_material_table`: 나눠 쓰는 툰 재질.
///
/// # 돌려줌
/// 그리기 꼴. (재질이 들어 있다)
//==============================================================================
pub(crate) fn create_material_options(settings: &Value, textures: &SceneTextureTable, followed: Option<&FollowedMaterial>, color_space: ColorSpace, toon_material_table: &mut HashMap<String, Rc<ToonMaterial>>) -> SceneDrawOptions {
	let material_type = read_material_type(settings);
	let table = read_material_table(material_type);
	if material_type == "toon" {
		let mut values = followed.map_or(ToonDrawOptions::default(), |followed| read_followed_toon_options(followed, color_space));
		apply_draw_options(&mut values, settings, table, textures);
		return SceneDrawOptions { values, mesh_material: None, toon_material: Some(read_toon_material(settings, toon_material_table)) };
	}
	let name = String::from(read_scene_name(settings));
	let mesh_material: Rc<dyn MeshMaterial> = match material_type {
		"unlit" => {
			let material = UnlitMaterial::new(UnlitMaterialOptions { name, ..UnlitMaterialOptions::default() });
			if let Some(followed) = followed {
				apply_followed_unlit(&material, followed);
			}
			for (field_name, value_type) in table {
				let Some(value) = read_given(settings, field_name) else {
					continue;
				};
				let texture = textures.get(field_name).copied();
				if *value_type != SceneValueType::Texture || texture.is_some() {
					apply_unlit_value(&material, field_name, value, texture);
				}
			}
			apply_material_state(material.get_material_base(), settings);
			Rc::new(material)
		}
		"skin" => {
			let shading = match read_text(settings, "shading") {
				Some("eye") => SKIN_SHADING_EYE,
				Some("hair") => SKIN_SHADING_HAIR,
				Some("occlusion") => SKIN_SHADING_OCCLUSION,
				Some("fluid") => SKIN_SHADING_FLUID,
				Some("facialHair") => SKIN_SHADING_FACIALHAIR,
				_ => SKIN_SHADING_SKIN,
			};
			let material = match followed {
				Some(followed) => {
					SkinMaterial::create_from_lit_material(followed.lit_material, shading)
				}
				None => {
					SkinMaterial::new(SkinMaterialOptions { name, shading, ..SkinMaterialOptions::default() })
				}
			};
			apply_skin_values(&material, settings, textures);
			apply_lit_values(material.get_lit_material(), settings, textures);
			apply_material_state(material.get_lit_material().get_material_base(), settings);
			Rc::new(material)
		}
		_ => {
			let material = match followed {
				Some(followed) => {
					followed.lit_material.create_instance()
				}
				None => {
					LitMaterial::new_with_options(LitMaterialOptions { name, ..LitMaterialOptions::default() })
				}
			};
			apply_lit_values(&material, settings, textures);
			apply_material_state(material.get_material_base(), settings);
			Rc::new(material)
		}
	};
	SceneDrawOptions { values: ToonDrawOptions::default(), mesh_material: Some(mesh_material), toon_material: None }
}

//==============================================================================
/// Lit 의 값 걸기. (적은 칸만, 텍스처 칸은 지은 것이 있을 때만)
//==============================================================================
fn apply_lit_values(material: &LitMaterial, settings: &Value, textures: &SceneTextureTable) {
	for (name, value_type) in LIT_MATERIAL_TABLE {
		let Some(value) = read_given(settings, name) else {
			continue;
		};
		let texture = textures.get(name).copied();
		if *value_type != SceneValueType::Texture || texture.is_some() {
			apply_lit_value(material, name, value, texture);
		}
	}
}

//==============================================================================
/// Lit 의 칸 하나 걸기.
///
/// # 돌려줌
/// 아는 칸이면 true. (표의 칸을 다 아는지 시험이 본다)
//==============================================================================
pub(crate) fn apply_lit_value(material: &LitMaterial, name: &str, value: &Value, texture: Option<GlTexture>) -> bool {
	let number = value.as_f64().unwrap_or(0.0);
	let color: [f64; 3] = read_vector_value(value).unwrap_or([0.0; 3]);
	match name {
		"baseColorFactor" => material.set_base_color_factor(color),
		"opacity" => material.set_opacity(number),
		"metallicFactor" => material.set_metallic_factor(number),
		"roughnessFactor" => material.set_roughness_factor(number),
		"emissiveFactor" => material.set_emissive_factor(color),
		"normalScale" => material.set_normal_scale(number),
		"shadowExtinction" => material.set_shadow_extinction(number),
		"subsurfaceFactor" => material.set_subsurface_factor(number),
		"baseColorTexture" => material.set_base_color_texture(texture),
		"normalTexture" => material.set_normal_texture(texture),
		"metallicRoughnessTexture" => material.set_metallic_roughness_texture(texture),
		"occlusionTexture" => material.set_occlusion_texture(texture),
		"emissiveTexture" => material.set_emissive_texture(texture),
		"specularTexture" => material.set_specular_texture(texture),
		"opacityTexture" => material.set_opacity_texture(texture),
		_ => {
			return false;
		}
	}
	true
}

//==============================================================================
/// Unlit 의 칸 하나 걸기.
///
/// # 돌려줌
/// 아는 칸이면 true. (표의 칸을 다 아는지 시험이 본다)
//==============================================================================
pub(crate) fn apply_unlit_value(material: &UnlitMaterial, name: &str, value: &Value, texture: Option<GlTexture>) -> bool {
	match name {
		"baseColorFactor" => material.set_base_color_factor(read_vector_value(value).unwrap_or([0.0; 3])),
		"opacity" => material.set_opacity(value.as_f64().unwrap_or(0.0)),
		"emissiveFactor" => material.set_emissive_factor(read_vector_value(value).unwrap_or([0.0; 3])),
		"baseColorTexture" => material.set_base_color_texture(texture),
		_ => {
			return false;
		}
	}
	true
}

//==============================================================================
/// 모형의 재질을 Unlit 으로 이어받기. (바탕색, 바탕 그림, 면과 알파)
//==============================================================================
fn apply_followed_unlit(material: &UnlitMaterial, followed: &FollowedMaterial) {
	let lit_material = followed.lit_material;
	material.set_base_color_factor(lit_material.get_base_color_factor());
	material.set_opacity(lit_material.get_opacity());
	let material_base = material.get_material_base();
	material_base.set_cull_mode(lit_material.get_material_base().get_cull_mode());
	material_base.set_blend_mode(lit_material.get_material_base().get_blend_mode());
	material_base.set_alpha_cutoff(lit_material.read_mesh_alpha_cutoff());
	if let Some(base_color_texture) = followed.textures.get("baseColorTexture") {
		material.set_base_color_texture(Some(*base_color_texture));
	}
}

//==============================================================================
/// 피부 재질의 값 걸기. (여럿을 한 번에 받는 세터는 적지 않은 칸을 지금 값으로 채운다)
//==============================================================================
fn apply_skin_values(material: &SkinMaterial, settings: &Value, textures: &SceneTextureTable) {
	let read_texture = |name: &str| textures.get(name).copied();
	if read_given(settings, "detailTexture").is_some() {
		material.set_detail_texture(read_texture("detailTexture"));
	}
	let (detail_strength, detail_texel_size, cavity_strength) = material.get_detail();
	material.set_detail(read_number(settings, "detailStrength").unwrap_or(detail_strength), read_number(settings, "detailTexelSize").unwrap_or(detail_texel_size), read_number(settings, "cavityStrength").unwrap_or(cavity_strength));
	if let Some([minimum_roughness, maximum_roughness]) = read_vector(settings, "roughnessRange") {
		material.set_roughness_range(minimum_roughness, maximum_roughness);
	}
	if let Some(specular_strength) = read_number(settings, "specularStrength") {
		material.set_specular_strength(specular_strength);
	}
	if let Some(sheen_strength) = read_number(settings, "sheenStrength") {
		material.set_sheen_strength(sheen_strength);
	}
	if let Some(subsurface_amount) = read_number(settings, "subsurfaceAmount") {
		material.set_subsurface_amount(subsurface_amount);
	}
	if read_given(settings, "microTexture").is_some() {
		material.set_micro_texture(read_texture("microTexture"));
	}
	let (micro_tiling, micro_strength) = material.get_micro_detail();
	material.set_micro_detail(read_number(settings, "microTiling").unwrap_or(micro_tiling), read_number(settings, "microStrength").unwrap_or(micro_strength));
	if read_given(settings, "irisColorTexture").is_some() || read_given(settings, "irisNormalTexture").is_some() {
		material.set_iris_textures(read_texture("irisColorTexture"), read_texture("irisNormalTexture"));
	}
	if read_given(settings, "hairTangentTexture").is_some() {
		material.set_hair_tangent_texture(read_texture("hairTangentTexture"));
	}
	if read_given(settings, "hairSwayAmplitude").is_some() || read_given(settings, "hairSwayFrequency").is_some() {
		material.set_hair_sway(read_number(settings, "hairSwayAmplitude").unwrap_or(0.0), read_number(settings, "hairSwayFrequency").unwrap_or(material.get_hair_sway().1));
	}
	if let Some(eye_settings) = read_given(settings, "eyeParameters") {
		let (iris_radius, pupil_radius, iris_depth) = material.get_eye_parameters();
		material.set_eye_parameters(read_number(eye_settings, "irisRadius").unwrap_or(iris_radius), read_number(eye_settings, "pupilRadius").unwrap_or(pupil_radius), read_number(eye_settings, "irisDepth").unwrap_or(iris_depth));
	}
	if let Some(eye_closure) = read_number(settings, "eyeClosure") {
		material.set_eye_closure(eye_closure);
	}
	if let Some(hair_settings) = read_given(settings, "hairParameters") {
		let (specular_shift, specular_power, specular_intensity, root_shade) = material.get_hair_parameters();
		material.set_hair_parameters(read_vector(hair_settings, "specularShift").unwrap_or(specular_shift), read_vector(hair_settings, "specularPower").unwrap_or(specular_power), read_vector(hair_settings, "specularIntensity").unwrap_or(specular_intensity), read_number(hair_settings, "rootShade").unwrap_or(root_shade));
	}
	if let Some(is_hair_fringe_used) = read_boolean(settings, "isHairFringeUsed") {
		material.set_hair_fringe(is_hair_fringe_used);
	}
}

//==============================================================================
/// 재질의 텍스처 칸 목록. (칸 이름, 파일, 올리는 꼴)
///
/// # 인자
/// - `settings`: 씬 파일의 재질.
///
/// # 돌려줌
/// 텍스처마다 하나. (표의 차례)
//==============================================================================
pub(crate) fn read_material_texture_entries(settings: &Value) -> Vec<SceneTextureEntry> {
	read_material_table(read_material_type(settings)).iter().filter(|(_, value_type)| *value_type == SceneValueType::Texture).filter_map(|(name, _)| {
		let value = read_given(settings, name)?;
		let file = value.as_str().or_else(|| read_text(value, "file"))?;
		let options = ToonTextureOptions {
			is_mipmapped: read_boolean(value, "isMipmapped").unwrap_or(true),
			is_repeated: read_boolean(value, "isRepeated").unwrap_or(true),
			is_filtered: read_boolean(value, "isFiltered").unwrap_or(true),
			anisotropy: read_integer(value, "anisotropy").unwrap_or(0),
			is_color_data: !is_data_texture_name(name),
			..ToonTextureOptions::default()
		};
		Some(SceneTextureEntry { name, file: String::from(file), options })
	}).collect()
}
