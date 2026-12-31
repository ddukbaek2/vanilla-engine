//==============================================================================
//! 3D 씬 파일의 꼴. (.scene3d.json, GL 없이 글을 읽고 살피고 쓴다, 원본 src/graphics3d/scene3ddocument.js 와 같은 표)
//! - 맨 위에 kind 와 version 이 있는 JSON 이다. 칸 이름은 원본 엔진 세터의 이름에서 set 을 뗀 것(camelCase)이고, 인자가 여럿인 세터는 객체 하나로 묶는다. (set_bloom → bloom { isEnabled, strength, ... })
//! - 적지 않은 칸은 엔진의 처음 값이다. null 은 적지 않은 것과 같다.
//! - 아래 표가 아는 칸의 이름과 꼴이다. 아는 칸의 꼴이 틀리면 자리(objects[2].position)를 적은 Err 다. 모르는 칸은 살피지 않고 읽은 차례 그대로 들고 있다가 저장할 때 그대로 쓴다.
//!   (칸이 늘어난 새 파일을 옛 도구로 고쳐도 새 칸이 사라지지 않게, 유니티의 직렬화와 glTF 의 extras 가 모르는 값을 지키는 것과 같은 뜻)
//! - 파일 경로는 씬 파일이 든 폴더에서의 자리다. 마디는 / 로 나누고 퍼센트 표기를 쓰지 않는다. (공백과 한글을 그대로 적는다)
//! - 저장한 글은 원본 toJsonText 와 바이트까지 같다. 수는 JS 의 글(1.0 은 1, 1e-7)이고, 칸의 차례는 JS 객체의 차례(배열 번호 꼴 이름이 먼저)다. (misc/storagetext.rs 와 같은 셈)
//!
//! # 예제
//! 구역 이름으로 씬의 값을 읽고 고치기
//! ```rust,no_run
//! use serde_json::json;
//! use vanilla::{GlContext, Scene3D, Scene3DOptions, SceneSection3D};
//!
//! fn edit_shadow(gl: &GlContext) -> Result<(), String> {
//! 	let scene = Scene3D::new(gl, Scene3DOptions::default())?;
//! 	scene.set_settings(gl, SceneSection3D::Shadow, json!({ "resolution": 1024, "strength": 0.7 }))?;
//! 	let section_list: Vec<SceneSection3D> = SceneSection3D::ALL.into_iter().filter(|section| scene.get_settings(*section).is_some()).collect();
//! 	assert_eq!(section_list, [SceneSection3D::Shadow]);
//! 	scene.destroy(gl);
//! 	Ok(())
//! }
//! ```
//==============================================================================
use crate::graphics3d::foliagedata::{FOLIAGE_MAXIMUM_LEVELS, FOLIAGE_MAXIMUM_TYPES};
use crate::graphics3d::sceneerror3d::create_scene_error;
use crate::graphics3d::terraindata::TERRAIN_MAXIMUM_LAYERS;
use crate::misc::storagetext::{self, read_array_index_key, JsonSurrogateTable};
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};

//==============================================================================
// 전역 상수 목록.
//==============================================================================
pub(crate) const SCENE3D_KIND: &str = "scene3d";
pub(crate) const SCENE3D_VERSION: u32 = 1;

//==============================================================================
/// 씬 설정의 구역. (Scene3D::get_settings 와 set_settings 가 받는 이름, 씬 파일의 맨 위 칸 이름과 같다)
///
/// # 예제
/// 씬 파일의 칸 이름과 오가기
/// ```rust
/// use vanilla::SceneSection3D;
///
/// assert_eq!(SceneSection3D::PostProcess.get_name(), "postProcess");
/// assert_eq!(SceneSection3D::from_name("fog"), Some(SceneSection3D::Fog));
/// assert_eq!(SceneSection3D::from_name("sound"), None);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SceneSection3D {
	/// 장면 빛. (LightEnvironment)
	Light,
	/// 환경과 배경. (EnvironmentMap, ProceduralSky)
	Environment,
	/// 거리 안개.
	Fog,
	/// 해 그림자와 점광 그림자. (ShadowMap, ShadowAtlas)
	Shadow,
	/// 툰의 빛 반응. (ToonLightResponse, 툰 렌더러의 바깥선 색)
	Toon,
	/// 후처리. (PostProcessStack)
	PostProcess,
	/// 화면 바깥선. (ScreenOutline)
	ScreenOutline,
	/// 앞머리 그림자. (DrawQueue3D::set_hair_shadow)
	HairShadow,
	/// 구운 폴더의 lightmap.json 경로. (LightmapBake)
	Lightmap,
	/// 라이트 프로브 자료의 경로. (LightProbeGroup)
	LightProbes,
	/// 반사 프로브 목록. (ReflectionProbeGroup)
	ReflectionProbes,
}

impl SceneSection3D {
	/// 모든 구역. (거는 차례, 원본 Object.values(SceneSection3D))
	pub const ALL: [SceneSection3D; 11] = [SceneSection3D::Light, SceneSection3D::Environment, SceneSection3D::Fog, SceneSection3D::Shadow, SceneSection3D::Toon, SceneSection3D::PostProcess, SceneSection3D::ScreenOutline, SceneSection3D::HairShadow, SceneSection3D::Lightmap, SceneSection3D::LightProbes, SceneSection3D::ReflectionProbes];

	//==============================================================================
	/// 이름 반환. (씬 파일의 맨 위 칸 이름, 원본 SceneSection3D 의 값)
	///
	/// # 돌려줌
	/// "light" 같은 칸 이름.
	//==============================================================================
	pub fn get_name(self) -> &'static str {
		match self {
			SceneSection3D::Light => "light",
			SceneSection3D::Environment => "environment",
			SceneSection3D::Fog => "fog",
			SceneSection3D::Shadow => "shadow",
			SceneSection3D::Toon => "toon",
			SceneSection3D::PostProcess => "postProcess",
			SceneSection3D::ScreenOutline => "screenOutline",
			SceneSection3D::HairShadow => "hairShadow",
			SceneSection3D::Lightmap => "lightmap",
			SceneSection3D::LightProbes => "lightProbes",
			SceneSection3D::ReflectionProbes => "reflectionProbes",
		}
	}

	//==============================================================================
	/// 이름으로 찾기.
	///
	/// # 인자
	/// - `name`: 씬 파일의 맨 위 칸 이름.
	///
	/// # 돌려줌
	/// 구역. (구역의 이름이 아니면 None)
	//==============================================================================
	pub fn from_name(name: &str) -> Option<SceneSection3D> {
		SceneSection3D::ALL.into_iter().find(|section| section.get_name() == name)
	}
}

//==============================================================================
/// 칸의 꼴. (원본 표의 값: 이름이나 { choice }, { table }, { list })
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum SceneValueType {
	/// 수.
	Number,
	/// 참 거짓.
	Boolean,
	/// 글.
	Text,
	/// 씬 파일에서 본 파일 경로.
	File,
	/// 0 ~ 1 의 수나 참 거짓.
	Amount,
	/// 드로어블의 이름이나 번호.
	Drawable,
	/// 수의 배열.
	Numbers,
	/// 이름마다 수인 객체.
	Weights,
	/// 이름마다 글.
	Names,
	/// 게임의 값인 객체. (안은 살피지 않는다, glTF 의 extras 와 같은 뜻)
	Record,
	/// 그림 파일의 경로나 { file, isRepeated, ... }.
	Texture,
	/// 재질 하나. (type 마다 표가 다르다)
	Material,
	/// 수 몇 개의 배열.
	Vector(usize),
	/// 고르는 글.
	Choice(&'static [&'static str]),
	/// 객체.
	Table(SceneTable),
	/// 배열.
	List(&'static SceneValueType),
}

/// 칸 이름 → 꼴.
pub(crate) type SceneTable = &'static [(&'static str, SceneValueType)];

use SceneValueType::{Amount, Boolean, Choice, Drawable, File, List, Material, Number, Numbers, Record, Table, Text, Texture, Vector, Weights, Names};

/// 고르는 글의 목록. (엔진의 열거 값과 같은 글)
const COLOR_SPACE_LIST: &[&str] = &["gamma", "linear"];
const BAKE_MODE_LIST: &[&str] = &["realtime", "mixed", "baked"];
const COMPARE_FUNCTION_LIST: &[&str] = &["never", "less", "equal", "lessEqual", "greater", "notEqual", "greaterEqual", "always"];
const STENCIL_OPERATION_LIST: &[&str] = &["keep", "zero", "replace", "increment", "decrement", "invert", "incrementWrap", "decrementWrap"];
const CULL_MODE_LIST: &[&str] = &["back", "front", "off"];
const BLEND_MODE_LIST: &[&str] = &["alpha", "premultiplied", "additive"];
const MATERIAL_TYPE_LIST: &[&str] = &["lit", "toon", "unlit", "skin"];

/// 카메라. (Camera3D, 각은 라디안이고 fieldOfView 는 세로 시야각이다)
const CAMERA_TABLE: SceneTable = &[
	("name", Text), ("isOrthographic", Boolean), ("fieldOfView", Number), ("orthographicHeight", Number), ("nearDistance", Number), ("farDistance", Number), ("eyePosition", Vector(3)), ("targetPosition", Vector(3)),
	("upDirection", Vector(3)), ("parent", Text), ("fit", Table(&[("object", Text), ("margin", Number)])),
];
/// 장면 빛. (LightEnvironment 의 해, 채움 빛, 바탕빛, 점광과 스포트라이트)
const POINT_LIGHT_TABLE: SceneTable = &[
	("position", Vector(3)), ("color", Vector(3)), ("intensity", Number), ("range", Number), ("decay", Number), ("rangeExponent", Number), ("wrap", Number), ("direction", Vector(3)), ("innerConeAngle", Number),
	("outerConeAngle", Number), ("bakeMode", Choice(BAKE_MODE_LIST)), ("castsShadow", Boolean), ("shadowNear", Number),
];
const LIGHT_TABLE: SceneTable = &[
	("sunDirection", Vector(3)), ("sunColor", Vector(3)), ("skyColor", Vector(3)), ("groundColor", Vector(3)), ("fillDirection", Vector(3)), ("fillColor", Vector(3)), ("pointLights", List(&Table(POINT_LIGHT_TABLE))),
	("pointLightLimit", Number), ("isEnergyNormalized", Boolean), ("sunBakeMode", Choice(BAKE_MODE_LIST)), ("fillBakeMode", Choice(BAKE_MODE_LIST)), ("isLightmapDirectional", Boolean), ("isLightmapBicubic", Boolean),
];
/// 환경과 배경.
const SKY_TABLE: SceneTable = &[
	("sunDirection", Vector(3)), ("zenithColor", Vector(3)), ("horizonColor", Vector(3)), ("groundColor", Vector(3)), ("sunsetColor", Vector(3)),
	("sun", Table(&[("color", Vector(3)), ("radius", Number), ("brightness", Number), ("glowStrength", Number)])),
];
const ENVIRONMENT_TABLE: SceneTable = &[
	("file", File), ("faceFiles", List(&File)), ("sky", Table(SKY_TABLE)), ("reflectionResolution", Number), ("rotation", Number), ("exposure", Number), ("reflectionIntensity", Number),
	("indirectMode", Choice(&["hemisphere", "sphericalHarmonics"])), ("isReflectionEnabled", Boolean), ("isSkyVisible", Boolean), ("skyBlur", Number), ("backgroundColor", Vector(3)), ("backgroundAlpha", Number),
	("isReflectionProbeBlending", Boolean), ("isReflectionProbeBoxProjection", Boolean), ("reflectionProbeResolution", Number),
];
const FOG_TABLE: SceneTable = &[
	("isEnabled", Boolean), ("color", Vector(3)), ("startDistance", Number), ("endDistance", Number),
];
/// 그림자.
const SHADOW_TABLE: SceneTable = &[
	("isEnabled", Boolean), ("resolution", Number), ("characterResolution", Number), ("filter", Choice(&["hard", "pcf3x3", "pcss16", "pcss32"])), ("strength", Number), ("depthBias", Number), ("normalBias", Number),
	("lightAngularRadius", Number), ("focusPosition", Vector(3)), ("extent", Number), ("nearDistance", Number), ("farDistance", Number), ("margin", Number), ("focusStep", Number),
	("updateMode", Choice(&["everyFrame", "onChange", "interval"])), ("updateInterval", Number), ("atlas", Table(&[("resolution", Number), ("tileResolution", Number), ("strength", Number)])),
];
/// 툰의 빛 반응.
const LIGHT_COLOR_USAGE_TABLE: SceneTable = &[
	("base", Amount), ("shade", Amount), ("highlight", Amount), ("rim", Amount), ("shadeRim", Amount), ("matcap", Amount), ("angelRing", Amount), ("outline", Amount),
];
const TOON_TABLE: SceneTable = &[
	("shade", Table(&[("step", Number), ("feather", Number), ("color", Vector(3)), ("secondStep", Number), ("secondFeather", Number), ("secondColor", Vector(3)), ("isHalfLambert", Boolean)])), ("bandCount", Number),
	("bandRamp", Table(&[("thresholds", Numbers), ("values", Numbers), ("isHalfLambert", Boolean)])),
	("shadeRamp", Table(&[("positions", Numbers), ("colors", List(&Vector(3))), ("feathers", Numbers), ("isHalfLambert", Boolean)])),
	("rampTexture", Table(&[("file", File), ("isHalfLambert", Boolean), ("rowCount", Number), ("hasSpecularRows", Boolean), ("isFiltered", Boolean)])),
	("specular", Table(&[("strength", Number), ("exponent", Number), ("feather", Number), ("color", Vector(3))])), ("specularRamp", Table(&[("positions", Numbers), ("colors", List(&Vector(3))), ("feathers", Numbers)])),
	("rimLight", Table(&[("color", Vector(3)), ("power", Number), ("feather", Number), ("lightMask", Number), ("lift", Number)])), ("shadeRimLight", Table(&[("color", Vector(3)), ("power", Number)])),
	("rimShade", Table(&[("color", Vector(3)), ("strength", Number), ("border", Number), ("feather", Number), ("fresnelPower", Number), ("normalStrength", Number)])),
	("backlight", Table(&[("color", Vector(3)), ("border", Number), ("feather", Number), ("directivity", Number), ("viewInfluence", Number), ("receivesShadow", Boolean), ("isBackfaceDisabled", Boolean)])),
	("lightColorUsage", Table(LIGHT_COLOR_USAGE_TABLE)), ("isLightIntensityLimited", Boolean), ("isEnvironmentDiffuse", Boolean), ("isLightProbeDiffuse", Boolean), ("isLightmapDiffuse", Boolean), ("outlineColor", Vector(4)),
	("outlineDistanceScale", Table(&[("referenceDistance", Number), ("minimumScale", Number), ("maximumScale", Number)])), ("outlineFadeDistance", Table(&[("nearDistance", Number), ("farDistance", Number)])),
];
/// 후처리. (PostProcessStack 의 생성 옵션과 세터)
const POST_PROCESS_TABLE: SceneTable = &[
	("isEnabled", Boolean), ("sampleCount", Number), ("useFloatColor", Boolean), ("depthBits", Number), ("useStencil", Boolean), ("resolutionScale", Number), ("isMultisampleDiscardedAfterResolve", Boolean),
	("exposure", Number), ("toneMapping", Choice(&["aces", "neutral", "hable", "reinhard", "linear"])), ("whitePoint", Number),
	("bloom", Table(&[("isEnabled", Boolean), ("strength", Number), ("thresholdStart", Number), ("thresholdEnd", Number), ("isFloatColor", Boolean), ("levelCount", Number), ("threshold", Number), ("knee", Number), ("resolutionScale", Number), ("maximumIterationCount", Number)])),
	("glare", Table(&[("isEnabled", Boolean), ("streakCount", Number), ("passCount", Number), ("attenuation", Number), ("strength", Number), ("rotation", Number)])), ("brightness", Number),
	("litArea", Table(&[("center", Vector(3)), ("innerRadius", Number), ("outerRadius", Number)])),
	("colorGrade", Table(&[("saturation", Number), ("contrast", Number), ("toneColor", Vector(3)), ("toneAmount", Number), ("hazeColor", Vector(3)), ("hazeAmount", Number)])), ("vignetteStrength", Number),
	("colorLookup", Table(&[("file", File), ("strength", Number), ("isBottomUp", Boolean)])), ("fxaa", Table(&[("isEnabled", Boolean), ("sharpenStrength", Number)])),
	("ambientOcclusion", Table(&[("isEnabled", Boolean), ("intensity", Number), ("radius", Number), ("resolutionScale", Number), ("directLightingStrength", Number), ("method", Choice(&["standard", "light"])), ("color", Vector(3)), ("isMultiBounce", Boolean)])),
	("capsuleOcclusion", Table(&[("capsules", List(&Table(&[("start", Vector(3)), ("end", Vector(3)), ("radius", Number)]))), ("strength", Number), ("maximumDistance", Number)])),
	("depthRim", Table(&[("isEnabled", Boolean), ("width", Number), ("threshold", Number), ("color", Vector(3)), ("strength", Number), ("lightDirectionAmount", Number), ("lightDirection", Vector(3))])),
	("subsurfaceScattering", Table(&[("isEnabled", Boolean), ("scatterWidth", Number), ("falloffColor", Vector(3)), ("strengthColor", Vector(3))])),
	("screenReflection", Table(&[("isEnabled", Boolean), ("resolutionScale", Number), ("maximumSteps", Number), ("thickness", Number), ("maximumDistance", Number), ("quantizeSteps", Number), ("edgeFade", Number), ("maximumRoughness", Number)])),
];
/// 화면 바깥선과 앞머리 그림자.
const SCREEN_OUTLINE_TABLE: SceneTable = &[
	("isEnabled", Boolean), ("color", Vector(4)), ("lineColors", List(&Table(&[("lineId", Number), ("color", Vector(4))]))), ("width", Number), ("unit", Choice(&["pixel", "world"])),
	("crease", Table(&[("angle", Number), ("width", Number), ("opacity", Number)])), ("focusDistance", Number), ("depthThreshold", Number), ("depthMargin", Number), ("resolutionScale", Number),
];
const HAIR_SHADOW_TABLE: SceneTable = &[
	("offset", Number), ("color", Vector(3)), ("strength", Number), ("softness", Number), ("resolutionScale", Number), ("lightDirection", Vector(3)), ("path", Choice(&["mesh", "screenSpace"])),
];
/// 반사 프로브. (ReflectionProbe 의 값, faceFiles 를 주면 찍지 않고 그 그림으로 채운다)
const REFLECTION_PROBE_TABLE: SceneTable = &[
	("name", Text), ("parent", Text), ("position", Vector(3)), ("minimum", Vector(3)), ("maximum", Vector(3)), ("blendDistance", Number), ("priority", Number), ("intensity", Number), ("isBoxProjected", Boolean),
	("projectionMinimum", Vector(3)), ("projectionMaximum", Vector(3)), ("nearDistance", Number), ("farDistance", Number), ("refresh", Choice(&["once", "manual", "continuous"])), ("faceFiles", List(&File)),
];
/// 재질 상태. (MaterialBase, 모든 재질)
const STENCIL_TABLE: SceneTable = &[
	("reference", Number), ("compare", Choice(COMPARE_FUNCTION_LIST)), ("passOperation", Choice(STENCIL_OPERATION_LIST)), ("failOperation", Choice(STENCIL_OPERATION_LIST)),
	("depthFailOperation", Choice(STENCIL_OPERATION_LIST)), ("readMask", Number), ("writeMask", Number),
];
pub(crate) const MATERIAL_STATE_TABLE: SceneTable = &[
	("renderQueue", Number), ("blendMode", Choice(BLEND_MODE_LIST)), ("cullMode", Choice(CULL_MODE_LIST)), ("depthTest", Boolean), ("depthWrite", Boolean), ("depthCompare", Choice(COMPARE_FUNCTION_LIST)),
	("stencilState", Table(STENCIL_TABLE)), ("alphaCutoff", Number), ("castsShadow", Boolean), ("receivesShadow", Boolean), ("receivesIndirect", Choice(&["auto", "hemisphere", "environment", "probe", "lightmap"])),
	("receivesFog", Boolean),
];
/// 재질의 값. (LitMaterial, SkinMaterial, UnlitMaterial)
pub(crate) const LIT_MATERIAL_TABLE: SceneTable = &[
	("baseColorFactor", Vector(3)), ("opacity", Number), ("metallicFactor", Number), ("roughnessFactor", Number), ("emissiveFactor", Vector(3)), ("normalScale", Number), ("shadowExtinction", Number),
	("subsurfaceFactor", Number), ("baseColorTexture", Texture), ("normalTexture", Texture), ("metallicRoughnessTexture", Texture), ("occlusionTexture", Texture), ("emissiveTexture", Texture), ("specularTexture", Texture),
	("opacityTexture", Texture),
];
const SKIN_MATERIAL_TABLE: SceneTable = &[
	("baseColorFactor", Vector(3)), ("opacity", Number), ("metallicFactor", Number), ("roughnessFactor", Number), ("emissiveFactor", Vector(3)), ("normalScale", Number), ("shadowExtinction", Number),
	("subsurfaceFactor", Number), ("baseColorTexture", Texture), ("normalTexture", Texture), ("metallicRoughnessTexture", Texture), ("occlusionTexture", Texture), ("emissiveTexture", Texture), ("specularTexture", Texture),
	("opacityTexture", Texture), ("shading", Choice(&["skin", "eye", "hair", "occlusion", "fluid", "facialHair"])), ("detailTexture", Texture), ("detailStrength", Number), ("detailTexelSize", Number),
	("cavityStrength", Number), ("roughnessRange", Vector(2)), ("specularStrength", Number), ("sheenStrength", Number), ("subsurfaceAmount", Number), ("microTexture", Texture), ("microTiling", Number),
	("microStrength", Number), ("irisColorTexture", Texture), ("irisNormalTexture", Texture), ("eyeParameters", Table(&[("irisRadius", Number), ("pupilRadius", Number), ("irisDepth", Number)])), ("eyeClosure", Number),
	("hairTangentTexture", Texture), ("hairSwayAmplitude", Number), ("hairSwayFrequency", Number), ("isHairFringeUsed", Boolean),
	("hairParameters", Table(&[("specularShift", Vector(2)), ("specularPower", Vector(2)), ("specularIntensity", Vector(3)), ("rootShade", Number)])),
];
const UNLIT_MATERIAL_TABLE: SceneTable = &[
	("baseColorFactor", Vector(3)), ("opacity", Number), ("emissiveFactor", Vector(3)), ("baseColorTexture", Texture),
];
/// 그리기 꼴의 자주 쓰는 칸. (ToonRenderer::draw_mesh 와 DrawQueue3D::add_mesh 의 꼴, 물체의 drawOptions)
pub(crate) const COMMON_DRAW_OPTION_TABLE: SceneTable = &[
	("castsShadow", Boolean), ("receivesShadow", Boolean), ("castsCharacterShadow", Boolean), ("receivesCharacterShadow", Boolean), ("shadowExtinction", Number), ("tintColor", Vector(4)), ("tintAmount", Number),
	("alpha", Number), ("alphaCutoff", Number), ("isAlphaIgnored", Boolean), ("blendMode", Choice(BLEND_MODE_LIST)), ("cullMode", Choice(CULL_MODE_LIST)), ("renderQueue", Number), ("depthWrite", Boolean),
	("depthCompare", Choice(COMPARE_FUNCTION_LIST)), ("stencilState", Table(STENCIL_TABLE)), ("isDepthPrepassed", Boolean), ("isCulled", Boolean), ("isDrawnAfterPostProcess", Boolean), ("lineId", Number),
	("hasOutline", Boolean), ("hasScreenOutline", Boolean), ("hasCreaseLine", Boolean), ("depthRimStrength", Number), ("screenReflection", Number), ("isHairShadowCaster", Boolean), ("receivesHairShadow", Boolean),
	("uvTransform", Vector(4)), ("normalScale", Number), ("boxProjectionScale", Number), ("colorScale", Number), ("glowScale", Number), ("emissiveColor", Vector(3)), ("emissiveIntensity", Number), ("softEdge", Number),
	("shadeOffset", Number), ("specularScale", Number), ("rimScale", Number), ("dissolveMode", Choice(&["none", "mask", "uv", "position"])), ("dissolveAmount", Number), ("dissolveFeather", Number),
	("dissolveOrigin", Vector(3)), ("dissolveDirection", Vector(3)), ("dissolveNoiseStrength", Number), ("dissolveNoiseScale", Number), ("dissolveEdgeWidth", Number), ("dissolveColor", Vector(3)),
	("dissolveEmission", Number), ("isFakeShadow", Boolean), ("fakeShadowDirection", Vector(3)), ("fakeShadowOffset", Number), ("fakeShadowColor", Vector(3)),
];
/// 툰 재질의 값. (툰은 재질의 값을 그리기 꼴로 준다)
pub(crate) const TOON_MATERIAL_TABLE: SceneTable = &[
	("castsShadow", Boolean), ("receivesShadow", Boolean), ("castsCharacterShadow", Boolean), ("receivesCharacterShadow", Boolean), ("shadowExtinction", Number), ("tintColor", Vector(4)), ("tintAmount", Number),
	("alpha", Number), ("alphaCutoff", Number), ("isAlphaIgnored", Boolean), ("blendMode", Choice(BLEND_MODE_LIST)), ("cullMode", Choice(CULL_MODE_LIST)), ("renderQueue", Number), ("depthWrite", Boolean),
	("depthCompare", Choice(COMPARE_FUNCTION_LIST)), ("stencilState", Table(STENCIL_TABLE)), ("isDepthPrepassed", Boolean), ("isCulled", Boolean), ("isDrawnAfterPostProcess", Boolean), ("lineId", Number),
	("hasOutline", Boolean), ("hasScreenOutline", Boolean), ("hasCreaseLine", Boolean), ("depthRimStrength", Number), ("screenReflection", Number), ("isHairShadowCaster", Boolean), ("receivesHairShadow", Boolean),
	("uvTransform", Vector(4)), ("normalScale", Number), ("boxProjectionScale", Number), ("colorScale", Number), ("glowScale", Number), ("emissiveColor", Vector(3)), ("emissiveIntensity", Number), ("softEdge", Number),
	("shadeOffset", Number), ("specularScale", Number), ("rimScale", Number), ("dissolveMode", Choice(&["none", "mask", "uv", "position"])), ("dissolveAmount", Number), ("dissolveFeather", Number),
	("dissolveOrigin", Vector(3)), ("dissolveDirection", Vector(3)), ("dissolveNoiseStrength", Number), ("dissolveNoiseScale", Number), ("dissolveEdgeWidth", Number), ("dissolveColor", Vector(3)),
	("dissolveEmission", Number), ("isFakeShadow", Boolean), ("fakeShadowDirection", Vector(3)), ("fakeShadowOffset", Number), ("fakeShadowColor", Vector(3)), ("baseColorTexture", Texture), ("emissiveTexture", Texture),
	("normalTexture", Texture), ("maskTexture", Texture), ("controlTexture", Texture), ("decalTexture", Texture), ("decalColor", Numbers), ("decalEmission", Number), ("decalUvTransform", Vector(4)),
	("minimumBrightness", Number), ("maximumBrightness", Number), ("shadeGradeStrength", Number), ("shadeColorTexture", Texture), ("shadeColorBlend", Choice(&["multiply", "replace"])), ("faceShadowTexture", Texture),
	("faceForward", Vector(3)), ("faceRight", Vector(3)), ("faceShadowSoftness", Number), ("hairHighlightStrength", Number), ("hairHighlightColor", Vector(3)), ("hairHighlightExponent", Number),
	("hairHighlightShift", Number), ("hairHighlightFeather", Number), ("hairHighlightSecondaryStrength", Number), ("hairHighlightSecondaryColor", Vector(3)), ("hairHighlightSecondaryExponent", Number),
	("hairHighlightSecondaryShift", Number), ("hairTangentAxis", Choice(&["u", "v"])), ("hairShiftTexture", Texture), ("hairShiftScale", Number), ("rampRow", Number), ("rampRowFromControl", Boolean),
	("specularRampOffsetStrength", Number), ("vertexShadeOffsetChannel", Choice(&["x", "y", "z", "w"])), ("vertexShadeOffsetScale", Number), ("vertexDiffuseChannel", Choice(&["x", "y", "z", "w"])),
	("vertexDiffuseStrength", Number), ("sunDirectionOverride", Vector(3)), ("sunDirectionSpace", Choice(&["object", "view", "world"])), ("sunDirectionBlend", Choice(&["replace", "add"])), ("matcapTexture", Texture),
	("matcapStrength", Number), ("matcapBlend", Choice(&["multiply", "add"])), ("matcapBlur", Number), ("matcapUvScale", Number), ("matcapUvRotation", Number), ("isMatcapRollStabilized", Boolean),
	("isMatcapMaskInverted", Boolean), ("matcapNormalTexture", Texture), ("matcapNormalScale", Number), ("matcapNormalUvTransform", Vector(4)), ("angelRingTexture", Texture), ("angelRingColor", Vector(3)),
	("angelRingOffsetU", Number), ("angelRingOffsetV", Number), ("isAngelRingAlpha", Boolean), ("hatchingTexture", Texture), ("hatchingScale", Number), ("hatchingStrength", Number), ("hatchingLevels", Numbers),
	("parallaxScale", Number), ("parallaxOffset", Number), ("isParallaxHeightFromControl", Boolean), ("emissionScroll", Vector(2)), ("emissionRotationSpeed", Number), ("isEmissionPingPong", Boolean),
	("emissionColorShift", Vector(3)), ("emissionColorShiftSpeed", Number), ("emissionViewShift", Vector(3)), ("emissionViewShiftAmount", Number), ("outlineColor", Vector(4)), ("outlineWidthScale", Number),
	("outlineOffsetZ", Number), ("outlineVertexDepthScale", Number), ("outlineWidthTexture", Texture), ("outlineColorTexture", Texture), ("outlineBaseColorBlend", Number),
	("outlineBaseColorMode", Choice(&["multiply", "replace"])), ("outlineBaseColorScale", Number),
];
/// 재질마다 있는 칸.
const MATERIAL_HEAD_TABLE: SceneTable = &[
	("name", Text), ("type", Choice(MATERIAL_TYPE_LIST)), ("isMaterialFollowed", Boolean),
];
/// 기본 도형. (만드는 함수의 인자 이름)
const MESH_TABLE: SceneTable = &[
	("type", Choice(&["box", "roundedBox", "sphere", "cylinder", "capsule", "torus", "plane", "wedge", "prism", "pyramid", "stairs", "doorway"])), ("width", Number), ("height", Number), ("depth", Number), ("radius", Number), ("segments", Number), ("widthSegments", Number),
	("heightSegments", Number), ("radiusTop", Number), ("radiusBottom", Number), ("radialSegments", Number), ("length", Number), ("capSegments", Number), ("tube", Number), ("tubularSegments", Number),
	("outlineWidth", Number),
	("stepCount", Number), ("openingWidth", Number), ("openingHeight", Number), ("openingBottom", Number), ("archHeight", Number), ("archSegments", Number),
];
/// 지형. (Terrain3D, 높이와 레이어 무게는 file 의 TerrainData 이고 레이어의 값과 그림은 여기 적는다)
const TERRAIN_LAYER_TABLE: SceneTable = &[
	("name", Text), ("tileSize", Number), ("color", Vector(3)), ("roughness", Number), ("metallic", Number), ("normalScale", Number), ("baseColorTexture", File), ("heightTexture", File), ("normalTexture", File),
	("occlusionRoughnessTexture", File),
];
const TERRAIN_TABLE: SceneTable = &[
	("file", File), ("layers", List(&Table(TERRAIN_LAYER_TABLE))), ("materialType", Choice(&["lit", "toon"])), ("isTriplanar", Boolean), ("triplanarSharpness", Number), ("isHeightBlended", Boolean),
	("heightTransition", Number), ("textureSize", Number), ("anisotropy", Number), ("pixelError", Number), ("patchSize", Number),
];
/// 지형 레이어의 그림 칸. (파일 경로)
pub(crate) const TERRAIN_LAYER_TEXTURE_NAME_LIST: [&str; 4] = ["baseColorTexture", "heightTexture", "normalTexture", "occlusionRoughnessTexture"];
/// 뿌리기. (심은 것과 종류의 심는 값, 단계의 거리는 file 에 있고, 여기는 종류마다 그릴 것과 바람을 적는다)
const FOLIAGE_MESH_TABLE: SceneTable = &[
	("type", Choice(&["grassTuft", "crossPlane"])), ("height", Number), ("groundNormal", Number), ("segmentCount", Number),
	("bladeCount", Number), ("bladeWidth", Number), ("radius", Number), ("bend", Number), ("rootColor", Text), ("tipColor", Text), ("seed", Number),
	("width", Number), ("planeCount", Number), ("color", Text),
];
const FOLIAGE_LEVEL_TABLE: SceneTable = &[
	("model", File), ("mesh", Table(FOLIAGE_MESH_TABLE)), ("material", Text),
];
const FOLIAGE_TABLE: SceneTable = &[
	("file", File), ("surface", Text), ("wind", Table(&[("direction", Number), ("strength", Number), ("speed", Number)])), ("types", List(&Table(&[("levels", List(&Table(FOLIAGE_LEVEL_TABLE))), ("collider", Table(FOLIAGE_COLLIDER_TABLE))]))),
];
/// 물체에 단 점광이나 스포트라이트. (자리는 물체의 자리, 스포트라이트는 물체의 -Z 쪽을 비춘다, glTF 의 KHR_lights_punctual 과 같은 뜻)
const OBJECT_LIGHT_TABLE: SceneTable = &[
	("type", Choice(&["point", "spot"])), ("color", Vector(3)), ("intensity", Number), ("range", Number), ("decay", Number), ("rangeExponent", Number), ("wrap", Number),
	("innerConeAngle", Number), ("outerConeAngle", Number), ("bakeMode", Choice(BAKE_MODE_LIST)), ("castsShadow", Boolean), ("shadowNear", Number),
];
/// 충돌 모양. (유니티의 Collider 자리, 적은 물체만 충돌을 만든다. 종류의 이름은 ShapeType3D 와 같고 none 은 값을 둔 채 끈다)
const COLLIDER_TABLE: SceneTable = &[
	("type", Choice(&["box", "sphere", "capsule", "convexHull", "triangleMesh", "heightField", "none"])), ("center", Vector(3)), ("size", Vector(3)), ("radius", Number), ("height", Number), ("axis", Choice(&["x", "y", "z"])), ("maximumVertices", Number), ("isDoubleSided", Boolean),
	("friction", Number), ("restitution", Number), ("categoryBits", Number), ("maskBits", Number), ("groupIndex", Number), ("isSensor", Boolean),
];
/// 심은 것의 충돌 모양. (종류마다 하나, 뿌리에서 선 상자나 공이나 캡슐)
const FOLIAGE_COLLIDER_TABLE: SceneTable = &[
	("type", Choice(&["box", "sphere", "capsule", "none"])), ("center", Vector(3)), ("size", Vector(3)), ("radius", Number), ("height", Number),
	("friction", Number), ("restitution", Number), ("categoryBits", Number), ("maskBits", Number), ("groupIndex", Number), ("isSensor", Boolean),
];
/// 물체의 길 찾기. (구역과 빼기)
const OBJECT_NAVIGATION_TABLE: SceneTable = &[
	("area", Number), ("isIgnored", Boolean),
];
/// 물체의 구역 상자.
const NAVIGATION_VOLUME_TABLE: SceneTable = &[
	("center", Vector(3)), ("size", Vector(3)), ("area", Number),
];
/// 씬의 길 찾기. (구운 파일, 굽는 설정, 구역)
const NAVIGATION_TABLE: SceneTable = &[
	("file", File), ("sourceHash", Text), ("agentRadius", Number), ("agentHeight", Number), ("stepHeight", Number), ("slopeLimit", Number), ("cellSize", Number), ("tileSize", Number),
	("minimumRegionArea", Number), ("edgeMaximumError", Number), ("detailSampleDistance", Number), ("detailMaximumError", Number),
	("areas", List(&Table(&[("index", Number), ("name", Text), ("cost", Number), ("isBlocked", Boolean)]))),
];
/// 물체의 라이트맵 굽기.
const OBJECT_LIGHT_BAKING_TABLE: SceneTable = &[
	("isStatic", Boolean), ("lightmapScale", Number), ("receivesLightmap", Boolean), ("stitchesLightmapSeams", Boolean),
];
/// 씬의 라이트맵 굽기. (이름은 LightBakeSettings, LightBakeLightOptions, LightBakeProbeOptions 의 칸과 같다)
const LIGHT_BAKING_TABLE: SceneTable = &[
	("texelsPerUnit", Number), ("maximumSize", Number), ("padding", Number), ("sampleCount", Number), ("bounceCount", Number), ("seed", Number), ("isDenoised", Boolean), ("isDirectional", Boolean), ("probeSampleCount", Number),
	("sunAngularRadius", Number), ("pointLightRadius", Number), ("lightProbes", Table(&[("minimum", Vector(3)), ("maximum", Vector(3)), ("spacing", Number), ("blockedThreshold", Number)])),
];
/// 구역 값의 수. (NAVIGATION3D_MAXIMUM_AREAS 와 같다, 이 층은 길 찾기를 모른다)
const NAVIGATION_AREA_COUNT: usize = 64;
/// 나눠 읽기. (프리팹을 놓은 물체를 가까울 때만 읽는 거리와 구역 상자, 상자는 물체의 좌표이고 적지 않으면 물체의 자리)
const STREAMING_TABLE: SceneTable = &[
	("loadDistance", Number), ("unloadDistance", Number), ("center", Vector(3)), ("size", Vector(3)),
];
/// 값의 범위까지 살피는 도형. (맵용 도형)
const MAP_MESH_TYPE_LIST: [&str; 5] = ["wedge", "prism", "pyramid", "stairs", "doorway"];
/// 물체.
const OBJECT_TABLE: SceneTable = &[
	("name", Text), ("parent", Text), ("position", Vector(3)), ("rotation", Vector(4)), ("scale", Vector(3)), ("isVisible", Boolean), ("isSlot", Boolean), ("tag", Text), ("userData", Record), ("prefab", File), ("streaming", Table(STREAMING_TABLE)), ("terrain", Table(TERRAIN_TABLE)), ("foliage", Table(FOLIAGE_TABLE)), ("model", File), ("isMtoonFollowed", Boolean), ("mesh", Table(MESH_TABLE)),
	("fit", Table(&[("size", Number), ("axis", Choice(&["largest", "height"]))])), ("material", Text), ("drawableMaterials", List(&Table(&[("drawable", Drawable), ("material", Text), ("isVisible", Boolean)]))),
	("animation", Table(&[("clip", Text), ("time", Number), ("timeScale", Number), ("isPlaying", Boolean), ("isLoop", Boolean)])), ("morphWeights", Weights), ("lightmapName", Text), ("lightmapNames", Names), ("lightBaking", Table(OBJECT_LIGHT_BAKING_TABLE)), ("drawOptions", Table(COMMON_DRAW_OPTION_TABLE)),
	("light", Table(OBJECT_LIGHT_TABLE)),
	("collider", Table(COLLIDER_TABLE)), ("navigation", Table(OBJECT_NAVIGATION_TABLE)), ("navigationVolume", Table(NAVIGATION_VOLUME_TABLE)),
];
/// 프리팹을 놓은 물체가 함께 적지 못하는 칸. (안의 물체는 원본 파일이 정한다)
const PREFAB_EXCLUDED_NAME_LIST: [&str; 13] = ["terrain", "foliage", "model", "isMtoonFollowed", "mesh", "fit", "material", "drawableMaterials", "animation", "morphWeights", "drawOptions", "isSlot", "light"];
/// 지형인 물체가 함께 적지 못하는 칸. (모양과 재질은 terrain 이 정한다)
const TERRAIN_EXCLUDED_NAME_LIST: [&str; 11] = ["foliage", "model", "isMtoonFollowed", "mesh", "fit", "material", "drawableMaterials", "animation", "morphWeights", "isSlot", "light"];
/// 뿌리기인 물체가 함께 적지 못하는 칸. (모양과 재질은 foliage 가 정한다)
const FOLIAGE_EXCLUDED_NAME_LIST: [&str; 10] = ["model", "isMtoonFollowed", "mesh", "fit", "material", "drawableMaterials", "animation", "morphWeights", "isSlot", "light"];
/// 맨 위. (materials 는 type 마다 표가 달라 따로 살핀다)
pub(crate) const SCENE_TABLE: SceneTable = &[
	("kind", Text), ("version", Number), ("name", Text), ("colorSpace", Choice(COLOR_SPACE_LIST)), ("activeCamera", Text), ("cameras", List(&Table(CAMERA_TABLE))), ("light", Table(LIGHT_TABLE)),
	("environment", Table(ENVIRONMENT_TABLE)), ("fog", Table(FOG_TABLE)), ("shadow", Table(SHADOW_TABLE)), ("toon", Table(TOON_TABLE)), ("postProcess", Table(POST_PROCESS_TABLE)),
	("screenOutline", Table(SCREEN_OUTLINE_TABLE)), ("hairShadow", Table(HAIR_SHADOW_TABLE)), ("lightmap", File), ("lightProbes", File), ("reflectionProbes", List(&Table(REFLECTION_PROBE_TABLE))),
	("materials", List(&Material)), ("objects", List(&Table(OBJECT_TABLE))),
	("navigation", Table(NAVIGATION_TABLE)), ("lightBaking", Table(LIGHT_BAKING_TABLE)),
];
/// 텍스처를 객체로 적은 꼴.
const TEXTURE_TABLE: SceneTable = &[
	("file", File), ("isMipmapped", Boolean), ("isRepeated", Boolean), ("isFiltered", Boolean), ("anisotropy", Number),
];
/// 색이 아니라 자료인 텍스처의 칸. (선형 색 공간에서도 풀지 않고 올린다, create_texture 의 is_color_data false)
const DATA_TEXTURE_NAME_LIST: &[&str] = &["normalTexture", "metallicRoughnessTexture", "occlusionTexture", "opacityTexture", "specularTexture", "detailTexture", "microTexture", "irisNormalTexture", "hairTangentTexture", "maskTexture", "controlTexture", "faceShadowTexture", "hairShiftTexture", "matcapNormalTexture", "hatchingTexture", "outlineWidthTexture"];
//==============================================================================
// 전역 함수 목록.
//==============================================================================
//==============================================================================
/// 재질의 셰이딩 모형마다의 값 표. (원본 MATERIAL_TABLE_BY_TYPE)
//==============================================================================
pub(crate) fn read_material_table(material_type: &str) -> SceneTable {
	match material_type {
		"toon" => TOON_MATERIAL_TABLE,
		"unlit" => UNLIT_MATERIAL_TABLE,
		"skin" => SKIN_MATERIAL_TABLE,
		_ => LIT_MATERIAL_TABLE,
	}
}

//==============================================================================
/// 표에서 칸의 꼴 찾기.
//==============================================================================
pub(crate) fn find_scene_type(table: SceneTable, name: &str) -> Option<SceneValueType> {
	table.iter().find(|(field_name, _)| *field_name == name).map(|(_, value_type)| *value_type)
}

//==============================================================================
/// 색이 아니라 자료인 텍스처의 칸인지.
//==============================================================================
pub(crate) fn is_data_texture_name(name: &str) -> bool {
	DATA_TEXTURE_NAME_LIST.contains(&name)
}

//==============================================================================
/// 적은 칸 읽기. (없거나 null 이면 None, 원본 isGiven)
//==============================================================================
pub(crate) fn read_given<'v>(record: &'v Value, name: &str) -> Option<&'v Value> {
	record.get(name).filter(|value| !value.is_null())
}

//==============================================================================
/// 유한한 수의 배열인지.
//==============================================================================
fn is_number_list(value: &Value) -> bool {
	value.as_array().is_some_and(|items| items.iter().all(Value::is_number))
}

//==============================================================================
/// 칸의 바란 꼴. (SceneError3D 의 코드와 글과 이름들을 낸다)
//==============================================================================
#[derive(Clone, Copy)]
enum SceneExpectation {
	Number,
	Boolean,
	Text,
	/// 파일의 경로. (글)
	File(&'static str),
	Amount,
	Drawable,
	Array,
	Object,
	Numbers,
	Weights,
	/// 이름마다 글.
	Names,
	Texture,
	/// 수의 배열. (개수)
	Vector(usize),
	/// 정해진 글 가운데 하나.
	Choice(&'static [&'static str]),
	FoliageMeshType,
	Positive,
	/// 가장 작은 값.
	Minimum(f64),
	/// 가장 작은 값과 큰 값, 단위의 글.
	Range(f64, f64, &'static str),
	/// 가장 작은 정수와 큰 정수.
	Integer(f64, f64),
	/// 가장 작은 정수와 큰 정수, 글.
	IntegerAs(f64, f64, &'static str),
	PositiveVector,
	/// 배열의 것의 이름과 가장 많은 수.
	Count(&'static str, usize),
	Color,
	FoliageCollider,
	FoliageLevel,
}

impl SceneExpectation {
	//==============================================================================
	/// 코드, 글, 이름들.
	//==============================================================================
	fn describe(self) -> (&'static str, String, Vec<String>) {
		let describe_text = |code: &'static str, text: &str| (code, String::from(text), Vec::new());
		let describe_range = |code: &'static str, minimum: f64, maximum: f64, text: String| (code, text, vec![minimum.to_string(), maximum.to_string()]);
		match self {
			SceneExpectation::Number => describe_text("numberExpected", "수"),
			SceneExpectation::Boolean => describe_text("booleanExpected", "true 나 false"),
			SceneExpectation::Text => describe_text("textExpected", "글"),
			SceneExpectation::File(text) => describe_text("fileExpected", text),
			SceneExpectation::Amount => describe_text("amountExpected", "0 ~ 1 의 수나 true, false"),
			SceneExpectation::Drawable => describe_text("drawableExpected", "드로어블의 이름이나 번호"),
			SceneExpectation::Array => describe_text("arrayExpected", "배열"),
			SceneExpectation::Object => describe_text("objectExpected", "객체"),
			SceneExpectation::Numbers => describe_text("numberArrayExpected", "수의 배열"),
			SceneExpectation::Weights => describe_text("weightsExpected", "이름마다 수인 객체"),
			SceneExpectation::Names => describe_text("namesExpected", "이름마다 글인 객체"),
			SceneExpectation::Texture => describe_text("textureExpected", "그림 파일의 경로나 { file, isRepeated, isMipmapped, isFiltered, anisotropy }"),
			SceneExpectation::Vector(length) => ("vectorExpected", format!("수 {} 개의 배열", length), vec![length.to_string()]),
			SceneExpectation::Choice(choice_list) => {
				let choice_text = choice_list.iter().map(|choice| format!("\"{}\"", choice)).collect::<Vec<String>>().join(", ");
				("choiceExpected", format!("{} 가운데 하나", choice_text), choice_list.iter().copied().map(String::from).collect())
			}
			SceneExpectation::FoliageMeshType => ("choiceExpected", String::from("\"grassTuft\" 나 \"crossPlane\""), vec![String::from("grassTuft"), String::from("crossPlane")]),
			SceneExpectation::Positive => describe_text("positiveNumberExpected", "0 보다 큰 수"),
			SceneExpectation::Minimum(minimum) => ("minimumNumberExpected", format!("{} 이상의 수", minimum), vec![minimum.to_string()]),
			SceneExpectation::Range(minimum, maximum, unit_text) => describe_range("numberRangeExpected", minimum, maximum, format!("{} ~ {} 의 {}", minimum, maximum, unit_text)),
			SceneExpectation::Integer(minimum, maximum) => describe_range("integerRangeExpected", minimum, maximum, format!("{} ~ {} 의 정수", minimum, maximum)),
			SceneExpectation::IntegerAs(minimum, maximum, text) => describe_range("integerRangeExpected", minimum, maximum, String::from(text)),
			SceneExpectation::PositiveVector => ("positiveVectorExpected", String::from("0 보다 큰 수 3 개의 배열"), vec![String::from("3")]),
			SceneExpectation::Count(item_text, maximum) => ("itemCountExpected", format!("{} {} 개까지의 배열", item_text, maximum), vec![maximum.to_string()]),
			SceneExpectation::Color => describe_text("colorExpected", "\"#rrggbb\" 꼴의 글"),
			SceneExpectation::FoliageCollider => describe_text("foliageColliderExpected", "size 를 적은 box, radius 를 적은 sphere, radius 와 height 를 적은 capsule, none 가운데 하나"),
			SceneExpectation::FoliageLevel => describe_text("foliageLevelExpected", "model 이나 mesh 하나를 적은 객체"),
		}
	}
}

//==============================================================================
/// 틀린 칸의 글. (자리와 바란 꼴)
//==============================================================================
fn create_invalid_error(path: &str, expectation: SceneExpectation) -> String {
	let (code, expectation_text, name_list) = expectation.describe();
	create_scene_error(code, format!("Scene3D: {} 은(는) {} 이어야 한다.", path, expectation_text), &name_list.iter().map(String::as_str).collect::<Vec<&str>>(), &[path])
}

//==============================================================================
/// 값 하나 살피기. (null 은 적지 않은 것이라 통과한다)
///
/// # 인자
/// - `value`: 살필 값.
/// - `value_type`: 꼴.
/// - `path`: 알림 글에 쓸 자리.
///
/// # 돌려줌
/// 맞으면 Ok, 틀리면 자리와 바란 꼴을 적은 Err.
//==============================================================================
pub(crate) fn check_scene_value(value: &Value, value_type: SceneValueType, path: &str) -> Result<(), String> {
	if value.is_null() {
		return Ok(());
	}
	let (is_valid, expectation) = match value_type {
		Choice(choice_list) => {
			let is_valid = value.as_str().is_some_and(|text| choice_list.contains(&text));
			if !is_valid {
				return Err(create_invalid_error(path, SceneExpectation::Choice(choice_list)));
			}
			return Ok(());
		}
		List(item_type) => {
			let Some(items) = value.as_array() else {
				return Err(create_invalid_error(path, SceneExpectation::Array));
			};
			for (index, item) in items.iter().enumerate() {
				check_scene_value(item, *item_type, &format!("{}[{}]", path, index))?;
			}
			return Ok(());
		}
		Table(table) => {
			let Some(record) = value.as_object() else {
				return Err(create_invalid_error(path, SceneExpectation::Object));
			};
			check_scene_record(record, table, path)?;
			return Ok(());
		}
		Number => (value.is_number(), SceneExpectation::Number),
		Boolean => (value.is_boolean(), SceneExpectation::Boolean),
		Text => (value.is_string(), SceneExpectation::Text),
		File => (value.as_str().is_some_and(|text| !text.is_empty()), SceneExpectation::File("씬 파일에서 본 파일 경로")),
		Amount => (value.is_number() || value.is_boolean(), SceneExpectation::Amount),
		Drawable => (value.is_string() || value.as_f64().is_some_and(|number| number >= 0.0 && number.fract() == 0.0), SceneExpectation::Drawable),
		Numbers => (is_number_list(value), SceneExpectation::Numbers),
		Weights => (value.as_object().is_some_and(|record| record.values().all(Value::is_number)), SceneExpectation::Weights),
		Names => (value.as_object().is_some_and(|record| record.values().all(Value::is_string)), SceneExpectation::Names),
		Record => (value.is_object(), SceneExpectation::Object),
		Texture => {
			let is_valid = match value {
				Value::Object(record) => {
					check_scene_record(record, TEXTURE_TABLE, path)?;
					record.get("file").is_some_and(Value::is_string)
				}
				_ => {
					value.as_str().is_some_and(|text| !text.is_empty())
				}
			};
			(is_valid, SceneExpectation::Texture)
		}
		Material => {
			check_scene_material(value, path)?;
			return Ok(());
		}
		Vector(length) => {
			if !is_number_list(value) || value.as_array().map_or(0, Vec::len) != length {
				return Err(create_invalid_error(path, SceneExpectation::Vector(length)));
			}
			return Ok(());
		}
	};
	if is_valid { Ok(()) } else { Err(create_invalid_error(path, expectation)) }
}

//==============================================================================
/// 객체의 아는 칸 살피기. (모르는 칸은 지나친다)
//==============================================================================
pub(crate) fn check_scene_record(record: &Map<String, Value>, table: SceneTable, path: &str) -> Result<(), String> {
	for (name, value) in record {
		if let Some(value_type) = find_scene_type(table, name) {
			let value_path = if path.is_empty() { name.clone() } else { format!("{}.{}", path, name) };
			check_scene_value(value, value_type, &value_path)?;
		}
	}
	Ok(())
}

//==============================================================================
/// 재질 하나 살피기. (type 마다 아는 칸이 다르다)
//==============================================================================
pub(crate) fn check_scene_material(material: &Value, path: &str) -> Result<(), String> {
	let Some(record) = material.as_object() else {
		return Err(create_invalid_error(path, SceneExpectation::Object));
	};
	check_scene_record(record, MATERIAL_HEAD_TABLE, path)?;
	check_scene_record(record, MATERIAL_STATE_TABLE, path)?;
	check_scene_record(record, read_material_table(read_material_type(material)), path)
}

//==============================================================================
/// 재질의 셰이딩 모형 읽기. (적지 않으면 lit)
//==============================================================================
pub(crate) fn read_material_type(material: &Value) -> &str {
	material.get("type").and_then(Value::as_str).unwrap_or("lit")
}

//==============================================================================
/// 물체 하나 살피기.
//==============================================================================
pub(crate) fn check_scene_object(object: &Value, path: &str) -> Result<(), String> {
	check_scene_value(object, Table(OBJECT_TABLE), path)?;
	if object.get("model").is_some_and(Value::is_string) && object.get("mesh").is_some_and(Value::is_object) {
		return Err(create_scene_error("meshWithModel", format!("Scene3D: {} 에 model 과 mesh 가 같이 있다. 하나만 적는다.", path), &[], &[path]));
	}
	check_scene_mesh(object, path)?;
	if object.get("prefab").is_some_and(Value::is_string) {
		if let Some(excluded_name) = PREFAB_EXCLUDED_NAME_LIST.into_iter().find(|name| read_given(object, name).is_some()) {
			return Err(create_scene_error("excludedWithPrefab", format!("Scene3D: {} 에 prefab 과 {} 이(가) 같이 있다. 프리팹을 놓은 물체에는 자리와 보임, tag, userData 만 적는다.", path, excluded_name), &[excluded_name], &[path]));
		}
	}
	check_scene_streaming(object, path)?;
	if let Some(terrain) = object.get("terrain").filter(|terrain| terrain.is_object()) {
		check_scene_terrain(object, terrain, path)?;
	}
	if let Some(foliage) = object.get("foliage").filter(|foliage| foliage.is_object()) {
		check_scene_foliage(object, foliage, path)?;
	}
	check_scene_collider(object, path)?;
	if let Some(light_baking) = object.get("lightBaking") {
		check_range(light_baking, "lightmapScale", &format!("{}.lightBaking", path), &|value| value > 0.0, SceneExpectation::Positive)?;
	}
	check_scene_object_navigation(object, path)
}

//==============================================================================
/// 나눠 읽기 칸 살피기. (프리팹을 놓은 물체에만, 내려놓는 거리는 읽는 거리보다 짧을 수 없다)
//==============================================================================
fn check_scene_streaming(object: &Value, path: &str) -> Result<(), String> {
	let Some(streaming) = object.get("streaming").filter(|streaming| streaming.is_object()) else {
		return Ok(());
	};
	let streaming_path = format!("{}.streaming", path);
	if !object.get("prefab").is_some_and(Value::is_string) {
		return Err(create_scene_error("streamingWithoutPrefab", format!("Scene3D: {} 은(는) prefab 이 있는 물체에만 적는다.", streaming_path), &[], &[&streaming_path]));
	}
	let Some(load_distance) = streaming.get("loadDistance").and_then(Value::as_f64) else {
		return Err(create_invalid_error(&format!("{}.loadDistance", streaming_path), SceneExpectation::Minimum(0.0)));
	};
	check_range(streaming, "loadDistance", &streaming_path, &|value| value >= 0.0, SceneExpectation::Minimum(0.0))?;
	check_range(streaming, "unloadDistance", &streaming_path, &|value| value >= load_distance, SceneExpectation::Minimum(load_distance))?;
	check_size(streaming, &streaming_path)
}

//==============================================================================
/// 맵용 도형의 값 살피기. (크기와 단과 마디의 수)
//==============================================================================
fn check_scene_mesh(object: &Value, path: &str) -> Result<(), String> {
	let Some(mesh) = object.get("mesh").filter(|mesh| mesh.get("type").and_then(Value::as_str).is_some_and(|mesh_type| MAP_MESH_TYPE_LIST.contains(&mesh_type))) else {
		return Ok(());
	};
	let mesh_path = format!("{}.mesh", path);
	for name in ["width", "height", "depth", "openingWidth", "openingHeight"] {
		check_range(mesh, name, &mesh_path, &|value| value > 0.0, SceneExpectation::Positive)?;
	}
	for name in ["openingBottom", "archHeight"] {
		check_range(mesh, name, &mesh_path, &|value| value >= 0.0, SceneExpectation::Minimum(0.0))?;
	}
	check_range(mesh, "stepCount", &mesh_path, &|value| value.fract() == 0.0 && (1.0..=256.0).contains(&value), SceneExpectation::Integer(1.0, 256.0))?;
	check_range(mesh, "archSegments", &mesh_path, &|value| value.fract() == 0.0 && (1.0..=64.0).contains(&value), SceneExpectation::Integer(1.0, 64.0))
}

//==============================================================================
/// 물체의 충돌 칸 살피기. (모양이 되는 물체인지, 값의 범위)
//==============================================================================
fn check_scene_collider(object: &Value, path: &str) -> Result<(), String> {
	let Some(collider) = object.get("collider").filter(|collider| collider.is_object()) else {
		return Ok(());
	};
	let collider_path = format!("{}.collider", path);
	let collider_type = collider.get("type").and_then(Value::as_str).unwrap_or("");
	let fail = |code: &str, reason: &str| Err(create_scene_error(code, format!("Scene3D: {} 을(를) 쓸 수 없다. {}", collider_path, reason), &[], &[&collider_path]));
	let is_table = |name: &str| object.get(name).is_some_and(Value::is_object);
	check_collider_values(collider, &collider_path)?;
	check_range(collider, "maximumVertices", &collider_path, &|value| value.fract() == 0.0 && (4.0..=64.0).contains(&value), SceneExpectation::Integer(4.0, 64.0))?;
	if collider_type == "none" {
		return Ok(());
	}
	if object.get("prefab").is_some_and(Value::is_string) {
		return fail("colliderOnPrefab", "프리팹을 놓은 물체에는 type 이 none 인 것(안의 충돌을 모두 끄기)만 적는다. 모양은 원본 파일이 정한다.");
	}
	if is_table("foliage") {
		return fail("colliderOnFoliage", "뿌리기의 충돌은 foliage.types 의 종류마다 collider 로 적는다.");
	}
	if is_table("terrain") {
		if !collider_type.is_empty() && collider_type != "heightField" {
			return fail("colliderOnTerrain", "지형의 충돌은 heightField 뿐이다.");
		}
		return Ok(());
	}
	if collider_type == "heightField" {
		return fail("heightFieldWithoutTerrain", "heightField 는 terrain 이 있는 물체에만 적는다.");
	}
	if object.get("model").is_some_and(Value::is_string) || is_table("mesh") || object.get("isSlot").and_then(Value::as_bool) == Some(true) {
		return Ok(());
	}
	// 모형도 도형도 없는 물체. (모양을 잴 것이 없어 크기를 모두 적어야 한다)
	if !is_collider_sized(collider, collider_type) {
		return fail("colliderSizeMissing", "모형도 도형도 없는 물체에는 size 를 적은 box, radius 를 적은 sphere, radius 와 height 를 적은 capsule 만 된다.");
	}
	Ok(())
}

//==============================================================================
/// 모형을 재지 않고 지을 만큼 크기를 적었는지. (상자, 공, 캡슐)
//==============================================================================
fn is_collider_sized(collider: &Value, collider_type: &str) -> bool {
	let is_number = |name: &str| collider.get(name).is_some_and(Value::is_number);
	match collider_type {
		"box" => collider.get("size").is_some_and(Value::is_array),
		"sphere" => is_number("radius"),
		"capsule" => is_number("radius") && is_number("height"),
		_ => false,
	}
}

//==============================================================================
/// 세 수가 모두 0 보다 큰지 살피기.
//==============================================================================
fn check_size(record: &Value, record_path: &str) -> Result<(), String> {
	match record.get("size").and_then(Value::as_array) {
		Some(values) if !values.iter().all(|value| value.as_f64().is_some_and(|value| value > 0.0)) => Err(create_invalid_error(&format!("{}.size", record_path), SceneExpectation::PositiveVector)),
		_ => Ok(()),
	}
}

//==============================================================================
/// 충돌 칸의 값의 범위 살피기. (물체와 심은 것이 같이 쓴다)
//==============================================================================
fn check_collider_values(collider: &Value, path: &str) -> Result<(), String> {
	let is_bits = |value: f64| value.fract() == 0.0 && (0.0..=f64::from(u32::MAX)).contains(&value);
	check_size(collider, path)?;
	check_range(collider, "radius", path, &|value| value > 0.0, SceneExpectation::Positive)?;
	check_range(collider, "height", path, &|value| value > 0.0, SceneExpectation::Positive)?;
	check_range(collider, "friction", path, &|value| value >= 0.0, SceneExpectation::Minimum(0.0))?;
	check_range(collider, "restitution", path, &|value| value >= 0.0, SceneExpectation::Minimum(0.0))?;
	check_range(collider, "categoryBits", path, &is_bits, SceneExpectation::Integer(0.0, 4294967295.0))?;
	check_range(collider, "maskBits", path, &is_bits, SceneExpectation::Integer(0.0, 4294967295.0))?;
	check_range(collider, "groupIndex", path, &|value| value.fract() == 0.0 && (f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&value), SceneExpectation::IntegerAs(f64::from(i32::MIN), f64::from(i32::MAX), "32 비트 정수"))
}

//==============================================================================
/// 심은 것의 충돌 칸 살피기. (뿌리기의 그림은 잎까지 커서 크기를 저절로 재지 않는다)
//==============================================================================
fn check_foliage_collider(collider: &Value, path: &str) -> Result<(), String> {
	let collider_type = collider.get("type").and_then(Value::as_str).unwrap_or("");
	check_collider_values(collider, path)?;
	if collider_type != "none" && !is_collider_sized(collider, collider_type) {
		return Err(create_invalid_error(path, SceneExpectation::FoliageCollider));
	}
	Ok(())
}

//==============================================================================
/// 물체의 길 찾기 칸 살피기. (구역과 구역 상자)
//==============================================================================
fn check_scene_object_navigation(object: &Value, path: &str) -> Result<(), String> {
	let is_area = |value: f64| value.fract() == 0.0 && (0.0..NAVIGATION_AREA_COUNT as f64).contains(&value);
	let area_expectation = SceneExpectation::Integer(0.0, (NAVIGATION_AREA_COUNT - 1) as f64);
	if let Some(navigation) = object.get("navigation") {
		check_range(navigation, "area", &format!("{}.navigation", path), &is_area, area_expectation)?;
	}
	if let Some(volume) = object.get("navigationVolume").filter(|volume| volume.is_object()) {
		let volume_path = format!("{}.navigationVolume", path);
		if !volume.get("size").is_some_and(Value::is_array) {
			return Err(create_invalid_error(&format!("{}.size", volume_path), SceneExpectation::PositiveVector));
		}
		check_size(volume, &volume_path)?;
		check_range(volume, "area", &volume_path, &is_area, area_expectation)?;
	}
	Ok(())
}

//==============================================================================
/// 씬의 길 찾기 칸 살피기. (굽는 설정의 범위, 구역의 번호와 비용)
///
/// # 인자
/// - `navigation`: 맨 위의 navigation. (적지 않았으면 Null)
//==============================================================================
pub(crate) fn check_scene_navigation(navigation: &Value) -> Result<(), String> {
	check_scene_value(navigation, Table(NAVIGATION_TABLE), "navigation")?;
	for name in ["agentHeight", "cellSize"] {
		check_range(navigation, name, "navigation", &|value| value > 0.0, SceneExpectation::Positive)?;
	}
	for name in ["agentRadius", "stepHeight", "minimumRegionArea", "edgeMaximumError", "detailSampleDistance", "detailMaximumError"] {
		check_range(navigation, name, "navigation", &|value| value >= 0.0, SceneExpectation::Minimum(0.0))?;
	}
	check_range(navigation, "slopeLimit", "navigation", &|value| (0.0..=std::f64::consts::FRAC_PI_2).contains(&value), SceneExpectation::Range(0.0, std::f64::consts::FRAC_PI_2, "라디안"))?;
	check_range(navigation, "tileSize", "navigation", &|value| value.fract() == 0.0 && (16.0..=256.0).contains(&value), SceneExpectation::Integer(16.0, 256.0))?;
	let mut index_set: HashSet<u64> = HashSet::new();
	for (position, area) in navigation.get("areas").and_then(Value::as_array).into_iter().flatten().enumerate() {
		let area_path = format!("navigation.areas[{}]", position);
		let index = area.get("index").and_then(Value::as_f64).filter(|index| index.fract() == 0.0 && (1.0..NAVIGATION_AREA_COUNT as f64).contains(index));
		let index = index.ok_or_else(|| create_invalid_error(&format!("{}.index", area_path), SceneExpectation::Integer(1.0, (NAVIGATION_AREA_COUNT - 1) as f64)))? as u64;
		if !index_set.insert(index) {
			return Err(create_scene_error("areaRepeated", format!("Scene3D: navigation.areas 에 구역 {} 이(가) 겹친다.", index), &[&index.to_string()], &["navigation.areas"]));
		}
		check_range(area, "cost", &area_path, &|value| value > 0.0, SceneExpectation::Positive)?;
	}
	Ok(())
}

//==============================================================================
/// 라이트맵 굽기의 값 살피기.
///
/// # 인자
/// - `light_baking`: 맨 위의 lightBaking. (적지 않았으면 Null)
//==============================================================================
pub(crate) fn check_scene_light_baking(light_baking: &Value) -> Result<(), String> {
	check_scene_value(light_baking, Table(LIGHT_BAKING_TABLE), "lightBaking")?;
	check_range(light_baking, "texelsPerUnit", "lightBaking", &|value| value > 0.0, SceneExpectation::Positive)?;
	for (name, minimum, maximum) in [("maximumSize", 16.0, 8192.0), ("padding", 0.0, 64.0), ("sampleCount", 1.0, 65536.0), ("bounceCount", 0.0, 64.0), ("seed", 0.0, 4294967295.0), ("probeSampleCount", 1.0, 1048576.0)] {
		check_range(light_baking, name, "lightBaking", &|value| value.fract() == 0.0 && (minimum..=maximum).contains(&value), SceneExpectation::Integer(minimum, maximum))?;
	}
	for name in ["sunAngularRadius", "pointLightRadius"] {
		check_range(light_baking, name, "lightBaking", &|value| value >= 0.0, SceneExpectation::Minimum(0.0))?;
	}
	if let Some(light_probes) = light_baking.get("lightProbes").filter(|light_probes| light_probes.is_object()) {
		for name in ["minimum", "maximum"] {
			if !light_probes.get(name).is_some_and(Value::is_array) {
				return Err(create_invalid_error(&format!("lightBaking.lightProbes.{}", name), SceneExpectation::Vector(3)));
			}
		}
		if !light_probes.get("spacing").and_then(Value::as_f64).is_some_and(|spacing| spacing > 0.0) {
			return Err(create_invalid_error("lightBaking.lightProbes.spacing", SceneExpectation::Positive));
		}
	}
	Ok(())
}

//==============================================================================
/// 지형인 물체 살피기. (파일, 레이어 수, 값의 범위, 돌리거나 늘리지 않는 것)
//==============================================================================
fn check_scene_terrain(object: &Value, terrain: &Value, path: &str) -> Result<(), String> {
	let terrain_path = format!("{}.terrain", path);
	if let Some(excluded_name) = TERRAIN_EXCLUDED_NAME_LIST.into_iter().find(|name| read_given(object, name).is_some()) {
		return Err(create_scene_error("excludedWithTerrain", format!("Scene3D: {} 에 terrain 과 {} 이(가) 같이 있다. 지형의 모양과 재질은 terrain 에만 적는다.", path, excluded_name), &[excluded_name], &[path]));
	}
	if !terrain.get("file").is_some_and(Value::is_string) {
		return Err(create_invalid_error(&format!("{}.file", terrain_path), SceneExpectation::File("지형 자료 파일의 경로")));
	}
	check_scene_upright(object, path, "terrain", "지형은", "크기는 지형 자료의 가로와 세로로 정한다")?;
	let is_unit = |value: f64| (0.0..=1.0).contains(&value);
	let layers = read_terrain_layers(terrain);
	if layers.len() > TERRAIN_MAXIMUM_LAYERS {
		return Err(create_invalid_error(&format!("{}.layers", terrain_path), SceneExpectation::Count("레이어", TERRAIN_MAXIMUM_LAYERS)));
	}
	check_range(terrain, "textureSize", &terrain_path, &|value| value.fract() == 0.0 && (1.0..=4096.0).contains(&value), SceneExpectation::Integer(1.0, 4096.0))?;
	check_range(terrain, "patchSize", &terrain_path, &|value| value >= 1.0, SceneExpectation::Minimum(1.0))?;
	check_range(terrain, "anisotropy", &terrain_path, &|value| value >= 1.0, SceneExpectation::Minimum(1.0))?;
	check_range(terrain, "pixelError", &terrain_path, &|value| value >= 0.0, SceneExpectation::Minimum(0.0))?;
	check_range(terrain, "heightTransition", &terrain_path, &is_unit, SceneExpectation::Range(0.0, 1.0, "수"))?;
	check_range(terrain, "triplanarSharpness", &terrain_path, &|value| (1.0..=16.0).contains(&value), SceneExpectation::Range(1.0, 16.0, "수"))?;
	for (index, layer) in layers.iter().enumerate() {
		let layer_path = format!("{}.layers[{}]", terrain_path, index);
		if !layer.is_object() {
			return Err(create_invalid_error(&layer_path, SceneExpectation::Object));
		}
		check_range(layer, "tileSize", &layer_path, &|value| value > 0.0, SceneExpectation::Positive)?;
		check_range(layer, "roughness", &layer_path, &is_unit, SceneExpectation::Range(0.0, 1.0, "수"))?;
		check_range(layer, "metallic", &layer_path, &is_unit, SceneExpectation::Range(0.0, 1.0, "수"))?;
	}
	Ok(())
}

//==============================================================================
/// 옮기기만 하는 물체의 돌림과 크기 살피기. (지형, 뿌리기)
//==============================================================================
fn check_scene_upright(object: &Value, path: &str, kind: &str, subject: &str, size_text: &str) -> Result<(), String> {
	let is_every_number = |name: &str, count: usize, expected: f64| object.get(name).and_then(Value::as_array).is_none_or(|values| values.iter().take(count).all(|value| value.as_f64() == Some(expected)));
	if !is_every_number("rotation", 3, 0.0) {
		return Err(create_scene_error(&format!("{}Rotated", kind), format!("Scene3D: {}.rotation 이 돌아 있다. {} 옮기기만 하고 돌리지 못한다.", path, subject), &[], &[&format!("{}.rotation", path)]));
	}
	if !is_every_number("scale", 3, 1.0) {
		return Err(create_scene_error(&format!("{}Scaled", kind), format!("Scene3D: {}.scale 이 1 이 아니다. {} 늘리지 못한다. ({})", path, subject, size_text), &[], &[&format!("{}.scale", path)]));
	}
	Ok(())
}

//==============================================================================
/// 적은 칸의 값이 되는 범위인지 살피기.
//==============================================================================
fn check_range(record: &Value, name: &str, record_path: &str, is_valid: &dyn Fn(f64) -> bool, expectation: SceneExpectation) -> Result<(), String> {
	match record.get(name).and_then(Value::as_f64) {
		Some(value) if !is_valid(value) => Err(create_invalid_error(&format!("{}.{}", record_path, name), expectation)),
		_ => Ok(()),
	}
}

//==============================================================================
/// 뿌리기 물체 살피기. (함께 적지 못하는 칸, 옮기기만 하는 자리, 단계마다 모형이나 도형 하나, 값의 범위)
//==============================================================================
fn check_scene_foliage(object: &Value, foliage: &Value, path: &str) -> Result<(), String> {
	let foliage_path = format!("{}.foliage", path);
	if let Some(excluded_name) = FOLIAGE_EXCLUDED_NAME_LIST.into_iter().find(|name| read_given(object, name).is_some()) {
		return Err(create_scene_error("excludedWithFoliage", format!("Scene3D: {} 에 foliage 와 {} 이(가) 같이 있다. 뿌리기의 모양과 재질은 foliage 에만 적는다.", path, excluded_name), &[excluded_name], &[path]));
	}
	if !foliage.get("file").is_some_and(Value::is_string) {
		return Err(create_invalid_error(&format!("{}.file", foliage_path), SceneExpectation::File("뿌리기 자료 파일의 경로")));
	}
	check_scene_upright(object, path, "foliage", "뿌리기는", "크기는 심은 것마다 정한다")?;
	if let Some(wind) = foliage.get("wind") {
		check_range(wind, "strength", &format!("{}.wind", foliage_path), &|value| (0.0..=1.0).contains(&value), SceneExpectation::Range(0.0, 1.0, "수"))?;
	}
	let types = read_foliage_types(foliage);
	if types.len() > FOLIAGE_MAXIMUM_TYPES {
		return Err(create_invalid_error(&format!("{}.types", foliage_path), SceneExpectation::Count("종류", FOLIAGE_MAXIMUM_TYPES)));
	}
	for (type_index, foliage_type) in types.iter().enumerate() {
		let type_path = format!("{}.types[{}]", foliage_path, type_index);
		if !foliage_type.is_object() {
			return Err(create_invalid_error(&type_path, SceneExpectation::Object));
		}
		if let Some(collider) = foliage_type.get("collider").filter(|collider| collider.is_object()) {
			check_foliage_collider(collider, &format!("{}.collider", type_path))?;
		}
		let levels = read_foliage_levels(foliage_type);
		if levels.len() > FOLIAGE_MAXIMUM_LEVELS {
			return Err(create_invalid_error(&format!("{}.levels", type_path), SceneExpectation::Count("단계", FOLIAGE_MAXIMUM_LEVELS)));
		}
		for (level_index, level) in levels.iter().enumerate() {
			let level_path = format!("{}.levels[{}]", type_path, level_index);
			let mesh = level.get("mesh").filter(|mesh| mesh.is_object());
			if level.get("model").is_some_and(Value::is_string) == mesh.is_some() {
				return Err(create_invalid_error(&level_path, SceneExpectation::FoliageLevel));
			}
			if let Some(mesh) = mesh {
				check_foliage_mesh(mesh, &format!("{}.mesh", level_path))?;
			}
		}
	}
	Ok(())
}

//==============================================================================
/// 뿌리는 풀과 판의 값 살피기.
//==============================================================================
fn check_foliage_mesh(mesh: &Value, path: &str) -> Result<(), String> {
	let Some(mesh_type) = mesh.get("type").and_then(Value::as_str) else {
		return Err(create_invalid_error(&format!("{}.type", path), SceneExpectation::FoliageMeshType));
	};
	for name in ["height", "bladeWidth", "width"] {
		check_range(mesh, name, path, &|value| value > 0.0, SceneExpectation::Positive)?;
	}
	for name in ["radius", "bend"] {
		check_range(mesh, name, path, &|value| value >= 0.0, SceneExpectation::Minimum(0.0))?;
	}
	for (name, maximum) in [("bladeCount", 256.0), ("planeCount", 8.0), ("segmentCount", if mesh_type == "grassTuft" { 8.0 } else { 16.0 })] {
		check_range(mesh, name, path, &|value| value.fract() == 0.0 && (1.0..=maximum).contains(&value), SceneExpectation::Integer(1.0, maximum))?;
	}
	check_range(mesh, "groundNormal", path, &|value| (0.0..=1.0).contains(&value), SceneExpectation::Range(0.0, 1.0, "수"))?;
	check_range(mesh, "seed", path, &|value| value.fract() == 0.0 && (0.0..=f64::from(i32::MAX)).contains(&value), SceneExpectation::IntegerAs(0.0, f64::from(i32::MAX), "0 이상의 정수"))?;
	for name in ["rootColor", "tipColor", "color"] {
		let is_color = |color: &str| color.len() == 7 && color.starts_with('#') && color[1..].bytes().all(|digit| digit.is_ascii_hexdigit());
		if mesh.get(name).and_then(Value::as_str).is_some_and(|color| !is_color(color)) {
			return Err(create_invalid_error(&format!("{}.{}", path, name), SceneExpectation::Color));
		}
	}
	Ok(())
}

//==============================================================================
/// 뿌리기의 종류 목록. (뿌리기 자료의 종류와 같은 차례, 적지 않았으면 빈 목록)
//==============================================================================
pub(crate) fn read_foliage_types(foliage: &Value) -> &[Value] {
	foliage.get("types").and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

//==============================================================================
/// 종류의 단계 목록. (뿌리기 자료의 단계와 같은 차례, 적지 않았으면 빈 목록)
//==============================================================================
pub(crate) fn read_foliage_levels(foliage_type: &Value) -> &[Value] {
	foliage_type.get("levels").and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

//==============================================================================
/// 지형의 레이어 목록. (적지 않았으면 빈 목록)
//==============================================================================
pub(crate) fn read_terrain_layers(terrain: &Value) -> &[Value] {
	terrain.get("layers").and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

//==============================================================================
/// 카메라 하나 살피기.
//==============================================================================
pub(crate) fn check_scene_camera(camera: &Value, path: &str) -> Result<(), String> {
	check_scene_value(camera, Table(CAMERA_TABLE), path)
}

//==============================================================================
/// 구역 하나 살피기.
///
/// # 인자
/// - `section`: 구역.
/// - `values`: 구역의 값. (적지 않았으면 Null)
//==============================================================================
pub(crate) fn check_scene_section(section: SceneSection3D, values: &Value) -> Result<(), String> {
	if let Some(value_type) = find_scene_type(SCENE_TABLE, section.get_name()) {
		check_scene_value(values, value_type, section.get_name())?;
	}
	if section == SceneSection3D::Fog && values.is_object() {
		for name in ["color", "startDistance", "endDistance"] {
			if read_given(values, name).is_none() {
				return Err(create_scene_error("fogIncomplete", format!("Scene3D: fog.{} 이(가) 없다. 안개는 color, startDistance, endDistance 를 모두 적는다.", name), &[name], &[&format!("fog.{}", name)]));
			}
		}
	}
	Ok(())
}

//==============================================================================
/// 이름 있는 목록 살피기. (이름이 비었거나 겹치면 Err, 부모와 재질과 카메라를 이름으로 가리킨다)
//==============================================================================
fn check_names(list: &[Value], path: &str) -> Result<(), String> {
	let mut name_set: HashSet<&str> = HashSet::new();
	for (index, item) in list.iter().enumerate() {
		let name = item.get("name").and_then(Value::as_str).unwrap_or("");
		if name.is_empty() {
			return Err(create_scene_error("nameMissing", format!("Scene3D: {}[{}].name 이(가) 없다.", path, index), &[], &[&format!("{}[{}].name", path, index)]));
		}
		if !name_set.insert(name) {
			return Err(create_scene_error("nameRepeated", format!("Scene3D: {} 에 이름 \"{}\" 이(가) 겹친다.", path, name), &[name], &[&format!("{}[{}].name", path, index)]));
		}
	}
	Ok(())
}

//==============================================================================
/// 이름 읽기. (살핀 물체와 재질과 카메라, 없으면 빈 글)
//==============================================================================
pub(crate) fn read_scene_name(record: &Value) -> &str {
	record.get("name").and_then(Value::as_str).unwrap_or("")
}

//==============================================================================
/// 물체의 부모 살피기. (없는 부모, 돌고 도는 부모)
///
/// # 인자
/// - `object_list`: 살필 물체 목록.
/// - `find_object`: 이름 → 물체. (부모가 바뀐 물체만 살필 때도 모든 물체에서 찾는다)
//==============================================================================
pub(crate) fn check_scene_parents<'v>(object_list: &[&'v Value], find_object: impl Fn(&str) -> Option<&'v Value>) -> Result<(), String> {
	// 맨 위까지 이어지는 것을 본 물체. (위는 다시 보지 않는다)
	let mut checked_set: HashSet<&str> = HashSet::new();
	for object in object_list {
		let mut visited_set: HashSet<&str> = HashSet::from([read_scene_name(object)]);
		let mut current: &Value = object;
		while let Some(parent_name) = current.get("parent").and_then(Value::as_str) {
			if checked_set.contains(read_scene_name(current)) {
				break;
			}
			let Some(parent) = find_object(parent_name) else {
				return Err(create_scene_error("parentMissing", format!("Scene3D: 물체 \"{}\" 의 부모 \"{}\" 이(가) 없다.", read_scene_name(current), parent_name), &[parent_name], &[&format!("objects \"{}\".parent", read_scene_name(current))]));
			};
			if !visited_set.insert(parent_name) {
				return Err(create_scene_error("parentCycle", format!("Scene3D: 물체 \"{}\" 의 부모가 돌고 돈다.", read_scene_name(object)), &[read_scene_name(object)], &[&format!("objects \"{}\".parent", read_scene_name(object))]));
			}
			current = parent;
		}
		checked_set.extend(visited_set);
	}
	Ok(())
}

//==============================================================================
/// 카메라와 반사 프로브가 달린 물체 살피기. (없는 물체면 Err)
///
/// # 인자
/// - `list`: 카메라나 반사 프로브의 목록.
/// - `list_name`: 알림 글에 쓸 목록의 이름.
/// - `has_object`: (이름) → 그 물체가 있으면 true.
//==============================================================================
pub(crate) fn check_scene_attachments(list: &[Value], list_name: &str, has_object: impl Fn(&str) -> bool) -> Result<(), String> {
	for (index, item) in list.iter().enumerate() {
		if let Some(parent_name) = item.get("parent").and_then(Value::as_str).filter(|parent_name| !has_object(parent_name)) {
			return Err(create_scene_error("parentMissing", format!("Scene3D: {}[{}] 의 부모 \"{}\" 이(가) objects 에 없다.", list_name, index, parent_name), &[parent_name], &[&format!("{}[{}].parent", list_name, index)]));
		}
	}
	Ok(())
}

//==============================================================================
/// 문서의 목록 읽기. (없으면 빈 목록)
//==============================================================================
pub(crate) fn read_scene_list<'v>(data: &'v Map<String, Value>, name: &str) -> &'v [Value] {
	data.get(name).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

//==============================================================================
/// 씬 글 읽기. (꼴을 살핀 문서를 돌려준다, 모르는 칸은 그대로 든다)
///
/// # 인자
/// - `json_text`: .scene3d.json 의 글. (앞의 BOM 은 버린다)
///
/// # 돌려줌
/// 씬 문서. (글이 JSON 이 아니거나, 3D 씬이 아니거나, 이 엔진보다 새 판이거나, 아는 칸의 꼴이 틀리면 Err)
//==============================================================================
pub(crate) fn parse_scene_text(json_text: &str) -> Result<Map<String, Value>, String> {
	let data: Value = serde_json::from_str(json_text.strip_prefix('\u{feff}').unwrap_or(json_text)).map_err(|error| create_scene_error("fileNotJson", format!("Scene3D: 씬 파일이 JSON 이 아니다. ({})", error), &[&error.to_string()], &[]))?;
	let data = match data {
		Value::Object(data) if data.get("kind").and_then(Value::as_str) == Some(SCENE3D_KIND) => {
			data
		}
		_ => {
			return Err(create_scene_error("fileNotScene", format!("Scene3D: 3D 씬 파일이 아니다. (맨 위의 kind 가 \"{}\" 여야 한다)", SCENE3D_KIND), &[], &["kind"]));
		}
	};
	let version = data.get("version").and_then(Value::as_f64).filter(|version| version.fract() == 0.0 && *version >= 1.0).ok_or_else(|| create_scene_error("versionInvalid", String::from("Scene3D: version 은 1 이상의 정수여야 한다."), &[], &["version"]))?;
	if version > SCENE3D_VERSION as f64 {
		return Err(create_scene_error("versionTooNew", format!("Scene3D: 이 엔진이 읽는 씬 파일은 {} 판까지다. (파일은 {} 판)", SCENE3D_VERSION, version), &[&SCENE3D_VERSION.to_string(), &version.to_string()], &["version"]));
	}
	check_scene_record(&data, SCENE_TABLE, "")?;
	for section in SceneSection3D::ALL {
		check_scene_section(section, data.get(section.get_name()).unwrap_or(&Value::Null))?;
	}
	check_scene_navigation(data.get("navigation").unwrap_or(&Value::Null))?;
	check_scene_light_baking(data.get("lightBaking").unwrap_or(&Value::Null))?;
	let camera_list = read_scene_list(&data, "cameras");
	check_names(camera_list, "cameras")?;
	if let Some(active_name) = data.get("activeCamera").and_then(Value::as_str) {
		if !camera_list.iter().any(|camera| read_scene_name(camera) == active_name) {
			return Err(create_scene_error("cameraMissing", format!("Scene3D: activeCamera \"{}\" 이(가) cameras 에 없다.", active_name), &[active_name], &["activeCamera"]));
		}
	}
	let material_list = read_scene_list(&data, "materials");
	check_names(material_list, "materials")?;
	let object_list = read_scene_list(&data, "objects");
	check_names(object_list, "objects")?;
	let material_name_set: HashSet<&str> = material_list.iter().map(read_scene_name).collect();
	for (index, object) in object_list.iter().enumerate() {
		check_scene_object(object, &format!("objects[{}]", index))?;
		for material_name in read_object_material_names(object) {
			if !material_name_set.contains(material_name) {
				return Err(create_scene_error("materialMissing", format!("Scene3D: 물체 \"{}\" 의 재질 \"{}\" 이(가) materials 에 없다.", read_scene_name(object), material_name), &[material_name], &[&format!("objects \"{}\"", read_scene_name(object))]));
			}
		}
	}
	let object_table: HashMap<&str, &Value> = object_list.iter().map(|object| (read_scene_name(object), object)).collect();
	check_scene_parents(&object_list.iter().collect::<Vec<&Value>>(), |name| object_table.get(name).copied())?;
	for list_name in ["cameras", "reflectionProbes"] {
		check_scene_attachments(read_scene_list(&data, list_name), list_name, |name| object_table.contains_key(name))?;
	}
	Ok(data)
}

//==============================================================================
/// 프리팹 파일의 물체와 재질을 씬에서 본 것으로. (파일의 경로는 프리팹의 폴더에서 풀고, 재질의 이름은 파일마다 따로인 "파일#이름" 이 된다)
/// - 카메라와 빛, 환경, 후처리 같은 구역은 읽지 않는다. 빈 자리(isSlot)와 구울 때의 이름은 그 파일의 것이라 뺀다.
///
/// # 인자
/// - `data`: parse_scene_text 가 돌려준 문서.
/// - `file`: 프리팹 파일의 경로. (씬 파일의 폴더에서 본 자리)
///
/// # 돌려줌
/// 재질과 물체. (물체의 이름과 부모는 파일의 것 그대로)
//==============================================================================
pub(crate) fn read_scene_prefab(data: &Map<String, Value>, file: &str) -> (Vec<Value>, Vec<Value>) {
	let directory = read_scene_directory(file);
	let join_file = |record: &mut Value, name: &str| {
		if let Some(path) = record.get(name).and_then(Value::as_str).map(|path| join_scene_path(directory, path)) {
			record[name] = Value::from(path);
		}
	};
	let join_material_name = |record: &mut Value, name: &str| {
		if let Some(material_name) = record.get(name).and_then(Value::as_str).map(|material_name| format!("{}#{}", file, material_name)) {
			record[name] = Value::from(material_name);
		}
	};
	let mut material_list = read_scene_list(data, "materials").to_vec();
	for material in &mut material_list {
		join_material_name(material, "name");
		let table = read_material_table(read_material_type(material));
		for (name, _) in table.iter().filter(|(_, value_type)| *value_type == Texture) {
			join_file(material, name);
			if let Some(texture) = material.get_mut(name).filter(|texture| texture.is_object()) {
				join_file(texture, "file");
			}
		}
	}
	let mut object_list = read_scene_list(data, "objects").to_vec();
	for object in &mut object_list {
		if let Some(record) = object.as_object_mut() {
			record.shift_remove("isSlot");
			record.shift_remove("lightmapName");
			record.shift_remove("lightmapNames");
		}
		join_file(object, "model");
		join_file(object, "prefab");
		if let Some(terrain) = object.get_mut("terrain").filter(|terrain| terrain.is_object()) {
			join_file(terrain, "file");
			for layer in terrain.get_mut("layers").and_then(Value::as_array_mut).into_iter().flatten() {
				TERRAIN_LAYER_TEXTURE_NAME_LIST.into_iter().for_each(|name| join_file(layer, name));
			}
		}
		if let Some(foliage) = object.get_mut("foliage").filter(|foliage| foliage.is_object()) {
			join_file(foliage, "file");
			for foliage_type in foliage.get_mut("types").and_then(Value::as_array_mut).into_iter().flatten() {
				for level in foliage_type.get_mut("levels").and_then(Value::as_array_mut).into_iter().flatten() {
					join_file(level, "model");
					join_material_name(level, "material");
				}
			}
		}
		join_material_name(object, "material");
		for entry in object.get_mut("drawableMaterials").and_then(Value::as_array_mut).into_iter().flatten() {
			join_material_name(entry, "material");
		}
	}
	(material_list, object_list)
}

//==============================================================================
/// 물체가 쓰는 재질의 이름들. (겹칠 수 있다)
//==============================================================================
pub(crate) fn read_object_material_names(object: &Value) -> Vec<&str> {
	let mut name_list: Vec<&str> = object.get("material").and_then(Value::as_str).into_iter().collect();
	if let Some(entries) = object.get("drawableMaterials").and_then(Value::as_array) {
		name_list.extend(entries.iter().filter_map(|entry| entry.get("material").and_then(Value::as_str)));
	}
	if let Some(foliage) = object.get("foliage") {
		name_list.extend(read_foliage_types(foliage).iter().flat_map(read_foliage_levels).filter_map(|level| level.get("material").and_then(Value::as_str)));
	}
	name_list
}

//==============================================================================
/// 그리는 차례가 화면을 바꾸는 꼴인지. (재질이나 물체의 drawOptions, 스텐실, 깊이를 쓰지 않거나 견주는 법을 바꾼 것, 이런 물체는 같은 모형끼리 묶어 차례를 바꾸지 않는다)
//==============================================================================
pub(crate) fn is_draw_order_fixed(settings: &Value) -> bool {
	settings.get("stencilState").is_some_and(Value::is_object)
		|| settings.get("depthWrite") == Some(&Value::Bool(false))
		|| settings.get("depthTest") == Some(&Value::Bool(false))
		|| settings.get("depthCompare").and_then(Value::as_str).is_some_and(|depth_compare| depth_compare != "lessEqual")
}

//==============================================================================
/// 객체의 칸을 JS 객체의 차례로. (배열 번호 꼴 이름이 수 차례로 먼저, 나머지는 넣은 차례)
//==============================================================================
fn read_ordered_entries(record: &Map<String, Value>) -> Vec<(&String, &Value)> {
	let mut entry_list: Vec<(&String, &Value)> = record.iter().collect();
	// 안정 정렬이라 번호 꼴이 아닌 이름은 넣은 차례 그대로다.
	entry_list.sort_by_key(|(name, _)| read_array_index_key(name).map_or(u64::MAX, u64::from));
	entry_list
}

//==============================================================================
/// 값 하나를 글로. (열쇠와 값의 객체는 줄마다 한 칸, 수와 글만 든 배열은 한 줄, 그 밖의 배열은 줄마다 하나)
//==============================================================================
fn write_scene_value(text: &mut String, value: &Value, depth: usize) {
	let write_line = |text: &mut String, depth: usize| {
		text.push('\n');
		text.extend(std::iter::repeat_n('\t', depth));
	};
	match value {
		Value::Array(items) if items.iter().any(|item| item.is_array() || item.is_object()) => {
			text.push('[');
			for (index, item) in items.iter().enumerate() {
				if index > 0 {
					text.push(',');
				}
				write_line(text, depth + 1);
				write_scene_value(text, item, depth + 1);
			}
			write_line(text, depth);
			text.push(']');
		}
		Value::Array(items) => {
			text.push('[');
			for (index, item) in items.iter().enumerate() {
				if index > 0 {
					text.push_str(", ");
				}
				write_scene_value(text, item, depth);
			}
			text.push(']');
		}
		Value::Object(record) if !record.is_empty() => {
			text.push('{');
			for (index, (name, item)) in read_ordered_entries(record).into_iter().enumerate() {
				if index > 0 {
					text.push(',');
				}
				write_line(text, depth + 1);
				text.push_str(&storagetext::quote_json_text(name));
				text.push_str(": ");
				write_scene_value(text, item, depth + 1);
			}
			write_line(text, depth);
			text.push('}');
		}
		_ => {
			text.push_str(&storagetext::stringify_json(value, &JsonSurrogateTable::new()));
		}
	}
}

//==============================================================================
/// 씬 문서를 글로. (칸의 차례는 문서의 차례 그대로라, 읽은 파일을 고쳐 쓰면 고친 줄만 달라진다)
///
/// # 인자
/// - `data`: 씬 문서.
///
/// # 돌려줌
/// 탭으로 들여쓴 JSON 글. (끝에 줄바꿈 하나, 같은 문서면 바이트까지 같다)
//==============================================================================
pub(crate) fn write_scene_text(data: &Value) -> String {
	let mut text = String::new();
	write_scene_value(&mut text, data, 0);
	text.push('\n');
	text
}

//==============================================================================
/// 준 칸만 고친 사본. (안쪽 객체도 준 칸만, 배열과 값은 통째로 바꾸고, null 은 그 칸을 지운다)
///
/// # 인자
/// - `record`: 지금 값. (객체가 아니면 빈 객체에서 시작한다)
/// - `changes`: 고칠 칸.
///
/// # 돌려줌
/// 고친 새 객체. (있던 칸의 차례는 그대로, 새 칸은 뒤에)
//==============================================================================
pub(crate) fn merge_scene_record(record: Option<&Value>, changes: &Map<String, Value>) -> Value {
	let mut result = record.and_then(Value::as_object).cloned().unwrap_or_default();
	for (name, value) in changes {
		match value {
			Value::Null => {
				// swap_remove 는 뒤의 칸을 당겨 차례를 바꾼다.
				result.shift_remove(name);
			}
			Value::Object(inner_changes) => {
				let merged = merge_scene_record(result.get(name), inner_changes);
				result.insert(name.clone(), merged);
			}
			_ => {
				result.insert(name.clone(), value.clone());
			}
		}
	}
	Value::Object(result)
}

//==============================================================================
/// 두 문서 값이 같은지. (칸의 차례는 보지 않는다, 없는 칸과 null 은 같다)
//==============================================================================
pub(crate) fn is_same_scene_value(value: Option<&Value>, other: Option<&Value>) -> bool {
	match (value.filter(|value| !value.is_null()), other.filter(|other| !other.is_null())) {
		(None, None) => true,
		(Some(Value::Number(value)), Some(Value::Number(other))) => value.as_f64() == other.as_f64(),
		(Some(Value::Array(items)), Some(Value::Array(other_items))) => items.len() == other_items.len() && items.iter().zip(other_items).all(|(item, other_item)| is_same_scene_value(Some(item), Some(other_item))),
		(Some(Value::Object(record)), Some(Value::Object(other_record))) => record.iter().all(|(name, item)| is_same_scene_value(Some(item), other_record.get(name))) && other_record.iter().all(|(name, item)| record.contains_key(name) || item.is_null()),
		(Some(value), Some(other)) => value == other,
		_ => false,
	}
}

//==============================================================================
/// 주소틀이 있거나 / 로 시작하는 경로인지. (씬 파일의 폴더에 잇지 않는다)
//==============================================================================
pub(crate) fn is_absolute_path(path: &str) -> bool {
	path.starts_with('/') || read_url_scheme(path).is_some()
}

//==============================================================================
/// 주소틀 읽기. ("https:" 같은 것, 없으면 None)
//==============================================================================
fn read_url_scheme(path: &str) -> Option<&str> {
	let colon_index = path.find(':')?;
	let mut characters = path[..colon_index].chars();
	let is_scheme = characters.next().is_some_and(|character| character.is_ascii_alphabetic()) && characters.all(|character| character.is_ascii_alphanumeric() || matches!(character, '+' | '.' | '-'));
	is_scheme.then(|| &path[..colon_index + 1])
}

//==============================================================================
/// 폴더에 경로 잇기. (역슬래시를 / 로, "." 과 ".." 마디를 풀고 빈 마디를 줄인다, 위로 넘치는 ".." 은 남긴다)
///
/// # 인자
/// - `directory`: 폴더. (빈 글이면 씬 파일의 폴더)
/// - `path`: 그 폴더에서 본 경로. (주소틀이 있거나 / 로 시작하면 그대로)
///
/// # 돌려줌
/// 씬 파일의 폴더에서 본 경로.
//==============================================================================
pub(crate) fn join_scene_path(directory: &str, path: &str) -> String {
	let slashed_path = path.replace('\\', "/");
	if is_absolute_path(&slashed_path) {
		return slashed_path;
	}
	let mut part_list: Vec<&str> = Vec::new();
	for part in directory.split('/').chain(slashed_path.split('/')) {
		if part.is_empty() || part == "." {
			continue;
		}
		if part == ".." && part_list.last().is_some_and(|last_part| *last_part != "..") {
			part_list.pop();
			continue;
		}
		part_list.push(part);
	}
	part_list.join("/")
}

//==============================================================================
/// 파일이 든 폴더. (마디가 하나면 빈 글)
//==============================================================================
pub(crate) fn read_scene_directory(path: &str) -> &str {
	path.rfind(['/', '\\']).map_or("", |slash_index| &path[..slash_index])
}

//==============================================================================
/// 주소의 마디 하나로 적기. (원본 encodeURIComponent, 글자 그대로 두는 것은 영문자와 숫자와 - _ . ! ~ * ' ( ) 뿐)
//==============================================================================
fn encode_url_part(text: &str) -> String {
	let mut encoded = String::new();
	for byte in text.bytes() {
		if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
			encoded.push(byte as char);
		}
		else {
			encoded.push_str(&format!("%{:02X}", byte));
		}
	}
	encoded
}

//==============================================================================
/// 씬 파일의 주소에서 본 파일의 주소. (원본 readSceneFileUrl, 경로의 마디는 글자 그대로라 #, ?, % 도 이름의 글자로 본다)
/// - 주소틀이 없는 씬 주소는 애셋 폴더에서 본 경로다. 데스크탑은 파일 이름이라 글자 그대로 잇고, 웹은 fetch 의 주소라 마디를 주소의 꼴로 적는다.
///
/// # 인자
/// - `scene_url`: 씬 파일의 주소나 애셋 경로.
/// - `path`: 씬 파일에서 본 경로.
/// - `is_url_encoded`: 주소틀이 없는 씬 주소에서도 마디를 주소의 꼴로 적을지. (웹이면 true)
///
/// # 돌려줌
/// 받을 주소.
//==============================================================================
pub(crate) fn read_scene_file_url(scene_url: &str, path: &str, is_url_encoded: bool) -> String {
	let scheme = read_url_scheme(scene_url);
	let base_url = match scheme {
		Some(_) => {
			&scene_url[..scene_url.find(['?', '#']).unwrap_or(scene_url.len())]
		}
		None if is_url_encoded => {
			&scene_url[..scene_url.find(['?', '#']).unwrap_or(scene_url.len())]
		}
		None => {
			scene_url
		}
	};
	// 주소의 뿌리. ("https://example.com", 없으면 빈 글)
	let origin_end = match scheme {
		Some(scheme) if base_url[scheme.len()..].starts_with("//") => {
			let host_start = scheme.len() + 2;
			base_url[host_start..].find('/').map_or(base_url.len(), |slash_index| host_start + slash_index)
		}
		Some(scheme) => {
			scheme.len()
		}
		None => {
			0
		}
	};
	let (origin, base_path) = base_url.split_at(origin_end);
	if is_absolute_path(path) {
		return if path.starts_with('/') { format!("{}{}", origin, path) } else { String::from(path) };
	}
	let encoded_path = if scheme.is_some() || is_url_encoded { path.split('/').map(encode_url_part).collect::<Vec<String>>().join("/") } else { String::from(path) };
	let joined_path = join_scene_path(read_scene_directory(base_path), &encoded_path);
	if origin.is_empty() && !base_path.starts_with('/') {
		return joined_path;
	}
	// 주소는 뿌리 위로 넘치는 ".." 을 버린다. (WHATWG URL)
	format!("{}/{}", origin, joined_path.trim_start_matches("../"))
}
