//==============================================================================
//! 메시 꼴 셰이딩 모형의 셰이더. (원본 graphics3d/meshshaders.js 와 같은 글, LitMaterial 의 "vanilla/litMesh", SkinMaterial 의 "vanilla/skinMesh", UnlitMaterial 의 "vanilla/unlit", LegacyLitMaterial 의 "vanilla/legacyLit")
//! - 정점 셰이더는 툰 몸과 같은 글이다. (꼭짓점 꼴, 인스턴싱, 뼈대, 모프, 재질 정점 조각, 해 그림자 자리) 그래서 같은 모형을 어느 재질로 그려도 자리와 깊이가 같다.
//! - 조각 셰이더는 공통 머리(프레임 블록, 재질 블록 MeshDrawMaterial, 색 공간, 표면 읽기, 안개)에 모형의 셈을 잇는다. Lit 은 litshader.rs 의 PBR 셈과 추가 빛, 툰과 같은 그림자 받기를 쓴다.
//!   사람 피부는 skinshader.rs 의 부위 셈에 Lit 과 같은 장면 빛, 추가 빛, 그림자, 모서리 어둠, 간접광, 안개를 잇는다. (HumanSkinRenderer 의 "vanilla/skin" 과 같은 조각이라 부위의 셈이 같다)
//! - 갈래는 켠 키워드의 정의만 넣는다. (쓰지 않는 텍스처와 빛은 프로그램에 없다, 유니티 shader_feature 와 multi_compile 꼴)
//!   장면 키워드: shadow(해 그림자), softShadow 와 shadowCompare(거르기, 툰과 같은 뜻), pointLights, localShadow(점광 그림자, pointLights 와 같이), fillLight, fog, environmentReflection(환경 반사),
//!   reflectionProbe(반사 프로브), reflectionProbeBlending(둘 섞기와 구역 끝에서 옅어지기), reflectionProbeBoxProjection(상자 투영, 둘 다 reflectionProbe 와 같이),
//!   lightmap(라이트맵), lightmapDirection(방향 라이트맵), lightmapBicubic(쌍삼차 읽기, 둘 다 lightmap 과 같이),
//!   characterShadow(캐릭터 칸이 있는 해 그림자 판 받기)와 shadowExtinction(그림자 꿰뚫음, 둘 다 shadow 와 같이, 툰 몸과 같은 글 shadowregion.rs),
//!   ambientOcclusionColor(모서리 어둠의 색, 모서리 어둠을 받는 몸에만, 툰 몸과 같은 글 AMBIENT_OCCLUSION_COLOR_GLSL),
//!   reflectionShare(화면 공간 반사가 바꿀 몫, 이 화소의 밝기 가운데 간접 반사의 몫을 1 에서 뺀 값을 알파에 적는다, 불투명한 몸에만).
//! - 옛 겉모습 Lit(LegacyLitMaterial)은 Lit 과 같은 틀에서 정점 몸통, 표면 읽기, 해 그림자 받기, 색 공간, 바탕빛 줄이기만 legacylitshader.rs 의 조각으로 바꾼다. 장면 키워드는 Lit 과 같고 재질 키워드는 디졸브뿐이다. (텍스처 여덟은 늘 읽는다)
//! - 간접광은 Indirect 하나로 받는다. Lit 은 반구(IndirectMode::Hemisphere), 환경의 구면 조화 함수(SphericalHarmonics), 물체 자리의 라이트 프로브(LightProbe), 두 번째 UV 의 라이트맵(Lightmap, DirectionalLightmap)을 갖췄고, 다른 길은 readIndirect 의 글만 늘린다.
//!   환경 바탕빛과 반사는 그 길을 고르거나 키워드를 켠 요청에서만 readIndirect 를 바꿔 넣는다. (environmentlight.rs, 켜지 않은 몸의 글은 그대로다, 모두 켬을 뜻하는 장면 낱말 None 과 u32::MAX 는 반사와 프로브를 켜지 않는다)
//! - 재질의 셰이더 조각: uniform_chunk 는 유니폼과 함수, vertex_chunk 는 void applyVertex(inout ToonVertex vertex)(툰과 같다),
//!   surface_chunk 는 void applySurface(inout Surface surface)(틴트와 빛 전, baseColor 는 선형), light_chunk 는 void applyLight(Surface surface, inout Lighting lighting)(Lit 만, 빛을 모은 뒤 합치기 전)를 정의한다.
//!   표면의 자리, UV, 노멀, 보는 쪽은 짓는 마지막에 구조체 밖의 전역 변수로 올린다. 조각이 바꾼 값은 뒤의 셈이 그대로 따른다. 표면을 베끼는 조각은 구조체 그대로 짓는다. (surfacefield.rs)
//!   Surface { vec3 baseColor, float alpha, vec3 emission, vec3 normal, vec3 geometryNormal, vec3 localPosition, vec3 worldPosition, vec3 viewDirection, vec2 uv, vec2 uv1, float metallic, float roughness, float occlusion, vec3 specularTint }
//!   Lighting { vec3 direct (해와 추가 빛, 바탕색까지 곱한 것), vec3 indirect (간접광), float shadow (해 그림자 0 ~ 1) }
//==============================================================================
use crate::core::colorspace::{add_color_space_define, read_engine_color_space};
use crate::graphics3d::environmentlight::{read_environment_indirect_glsl, replace_shader_anchor, ProbeFeatures, ENVIRONMENT_INDIRECT_GLSL, ENVIRONMENT_REFLECTION_SAMPLER_NAME, LIGHTMAP_DIRECTION_SAMPLER_NAME, LIGHTMAP_SAMPLER_NAME, REFLECTION_PROBE_SAMPLER_NAME};
use crate::graphics3d::legacylitshader::{insert_legacy_lit_lighting, read_legacy_lit_character_shadow_body, read_legacy_lit_plain_main, read_legacy_lit_plain_vertex, read_legacy_lit_shadow_region_chunk, LEGACY_LIT_CHARACTER_SHADOW_BODY_ANCHOR, LEGACY_LIT_COLOR_CHUNK, LEGACY_LIT_FRAGMENT_INPUT_CHUNK, LEGACY_LIT_PLAIN_DEPTH_VERTEX_CHUNK, LEGACY_LIT_PLAIN_VIEW_DIRECTION_CHUNK, LEGACY_LIT_SHADOW_CHUNK, LEGACY_LIT_SURFACE_CHUNK, LEGACY_LIT_TEXTURE_CHUNK, LEGACY_LIT_VERTEX_BODY};
use crate::graphics3d::litshader::{additional_light_glsl, additional_light_uniform_glsl, additional_lighting_glsl, lit_model_glsl, surface_light_glsl, tangent_normal_glsl};
use crate::graphics3d::renderer3d::{insert_instance_matrix, ATTRIBUTE_LOCATIONS_3D};
use crate::graphics3d::shader::{read_material_chunk, IndirectMode, Shader, ShaderDescription, ShaderPass, ShaderPassSources, ShaderProgramRequest, ShaderSampler};
use crate::graphics3d::shadowmap::{local_shadow_glsl, shadow_pcss_glsl};
use crate::graphics3d::shadowregion::{CHARACTER_SHADOW_VERTEX_BODY_ANCHOR, CHARACTER_SHADOW_VERTEX_BODY_GLSL, CHARACTER_SHADOW_VERTEX_HEAD_ANCHOR, CHARACTER_SHADOW_VERTEX_HEAD_GLSL, SHADOW_REGION_GLSL};
use crate::graphics3d::skinshader::{skin_hair_sway_glsl, skin_surface_glsl, SKIN_SHADING_KEYWORD_DEFINE_TABLE, SKIN_SHADING_KEYWORD_LIST};
use crate::graphics3d::surfacefield::{lift_surface_fields, rewrite_surface_chunks};
use crate::graphics3d::toon::toondissolve::{dissolve_fragment_glsl_source, dissolve_sampler_glsl_source};
use crate::graphics3d::toon::toonrenderer::{insert_instance_fade, insert_lod_fade_dither, INSTANCE_MATRIX_HEAD_ANCHOR, INSTANCE_MATRIX_POSITION, INSTANCE_MATRIX_TEXT, AMBIENT_OCCLUSION_CHUNK, AMBIENT_OCCLUSION_COLOR_GLSL, COLOR_SPACE_CHUNK, DEFAULT_VERTEX_CHUNK, DEPTH_FRAGMENT_SHADER, DEPTH_VERTEX_BODY, FRAME_BLOCK_CHUNK, MORPH_VERTEX_STRUCT_CHUNK, SOLID_VERTEX_BODY, SUN_SHADOW_CHUNK, TOON_DISSOLVE_VERTEX_GLSL, TOON_MORPH_GLSL, VERTEX_COMMON_CHUNK, VERTEX_HEAD_CHUNK, VERTEX_STRUCT_CHUNK, VIEW_DIRECTION_CHUNK};
use std::rc::Rc;

//==============================================================================
// 전역 상수 목록.
//==============================================================================
/// 환경 반사의 장면 키워드.
pub(crate) const ENVIRONMENT_REFLECTION_KEYWORD: &str = "environmentReflection";
/// 반사 프로브의 장면 키워드 셋.
pub(crate) const REFLECTION_PROBE_KEYWORD: &str = "reflectionProbe";
pub(crate) const REFLECTION_PROBE_BLENDING_KEYWORD: &str = "reflectionProbeBlending";
pub(crate) const REFLECTION_PROBE_BOX_PROJECTION_KEYWORD: &str = "reflectionProbeBoxProjection";
/// 라이트맵의 장면 키워드 셋.
pub(crate) const LIGHTMAP_KEYWORD: &str = "lightmap";
pub(crate) const LIGHTMAP_DIRECTION_KEYWORD: &str = "lightmapDirection";
pub(crate) const LIGHTMAP_BICUBIC_KEYWORD: &str = "lightmapBicubic";
/// 캐릭터 칸이 있는 해 그림자 판을 받는 장면 키워드. (shadow 와 같이, 툰 몸과 같은 글 shadowregion.rs)
pub(crate) const CHARACTER_SHADOW_KEYWORD: &str = "characterShadow";
/// 모서리 어둠의 색을 받는 장면 키워드. (모서리 어둠을 받는 몸에만 켠다)
pub(crate) const AMBIENT_OCCLUSION_COLOR_KEYWORD: &str = "ambientOcclusionColor";
/// 화면 공간 반사가 바꿀 몫을 알파에 적는 장면 키워드. (그리기 줄이 반사하는 불투명한 그리기에만 켠다)
pub(crate) const REFLECTION_SHARE_KEYWORD: &str = "reflectionShare";
/// 그림자 꿰뚫음을 거는 장면 키워드. (shadow 와 같이, 툰 몸과 같은 글 shadowregion.rs)
pub(crate) const SHADOW_EXTINCTION_KEYWORD: &str = "shadowExtinction";
/// 선형 색 공간에서 값 그대로 올린 sRGB 색 텍스처를 푸는 재질 키워드. (재질 낱말에 그 비트를 적었을 때만 켠다)
pub(crate) const ENCODED_COLOR_TEXTURE_KEYWORD: &str = "encodedColorTexture";
/// 모형 파일의 꼭짓점 색(glTF COLOR_0)을 바탕색에 곱하는 재질 키워드. (그 색을 가진 모형만 렌더러가 켠다)
pub(crate) const VERTEX_COLOR_KEYWORD: &str = "vertexColor";
/// 바탕색 텍스처와 꼭짓점 색의 알파를 읽지 않는 재질 키워드. (모형 파일이 불투명으로 정한 재질, Lit 만)
pub(crate) const OPAQUE_ALPHA_KEYWORD: &str = "opaqueAlpha";
/// 디졸브를 받는 재질 키워드. (그리기 꼴이 디졸브를 켠 그리기만 렌더러가 켠다, 툰 몸과 같은 조각 toondissolve.rs)
pub(crate) const DISSOLVE_KEYWORD: &str = "dissolve";
/// 옛 겉모습 Lit 의 꼴 없는 그리기의 장면 키워드. (스킨 모형 렌더러가 꼴과 모서리 어둠 없이 그릴 때만 켠다, legacylitshader.rs)
pub(crate) const PLAIN_DRAW_KEYWORD: &str = "plainDraw";
/// 재질 낱말에 그 비트를 적었을 때만 켜는 키워드. (모두 켬을 뜻하는 None 과 u32::MAX 는 켜지 않는다)
const EXPLICIT_MATERIAL_KEYWORD_LIST: [&str; 4] = [ENCODED_COLOR_TEXTURE_KEYWORD, VERTEX_COLOR_KEYWORD, OPAQUE_ALPHA_KEYWORD, DISSOLVE_KEYWORD];
/// 장면 낱말에 그 비트를 적었을 때만 켜는 키워드. (모두 켬은 켜지 않는다)
const LIT_EXPLICIT_KEYWORD_LIST: [&str; 12] = [PLAIN_DRAW_KEYWORD, ENVIRONMENT_REFLECTION_KEYWORD, REFLECTION_PROBE_KEYWORD, REFLECTION_PROBE_BLENDING_KEYWORD, REFLECTION_PROBE_BOX_PROJECTION_KEYWORD, LIGHTMAP_KEYWORD, LIGHTMAP_DIRECTION_KEYWORD, LIGHTMAP_BICUBIC_KEYWORD, CHARACTER_SHADOW_KEYWORD, SHADOW_EXTINCTION_KEYWORD, AMBIENT_OCCLUSION_COLOR_KEYWORD, REFLECTION_SHARE_KEYWORD];
/// 재질 키워드와 장면 키워드. (차례가 소스의 정의 차례, 원본과 같다)
const LIT_MATERIAL_KEYWORD_LIST: [&str; 13] = ["baseTexture", "metallicRoughnessTexture", "normalMap", "occlusionTexture", "emissiveTexture", "glossinessTexture", "specularTexture", "opacityTexture", "alphaTest", ENCODED_COLOR_TEXTURE_KEYWORD, VERTEX_COLOR_KEYWORD, OPAQUE_ALPHA_KEYWORD, DISSOLVE_KEYWORD];
const UNLIT_MATERIAL_KEYWORD_LIST: [&str; 4] = ["baseTexture", "alphaTest", VERTEX_COLOR_KEYWORD, DISSOLVE_KEYWORD];
const LIT_SCENE_KEYWORD_LIST: [&str; 18] = ["shadow", "softShadow", "shadowCompare", "pointLights", "localShadow", "fillLight", "fog", ENVIRONMENT_REFLECTION_KEYWORD, REFLECTION_PROBE_KEYWORD, REFLECTION_PROBE_BLENDING_KEYWORD, REFLECTION_PROBE_BOX_PROJECTION_KEYWORD, LIGHTMAP_KEYWORD, LIGHTMAP_DIRECTION_KEYWORD, LIGHTMAP_BICUBIC_KEYWORD, CHARACTER_SHADOW_KEYWORD, SHADOW_EXTINCTION_KEYWORD, AMBIENT_OCCLUSION_COLOR_KEYWORD, REFLECTION_SHARE_KEYWORD];
const UNLIT_SCENE_KEYWORD_LIST: [&str; 1] = ["fog"];
/// 부위의 가닥 좌표나 겹 노멀 텍스처의 재질 키워드. (머리카락의 정점 셰이더도 읽는다)
const SKIN_LAYER_NORMAL_KEYWORD: &str = "skinLayerNormal";
/// 머리카락 부위의 재질 키워드. (정점 셰이더가 흔들림도 건다)
const SKIN_HAIR_KEYWORD: &str = "skinHair";
/// 피부의 재질 키워드. (skinDetail 부터 skinLayerColor 는 부위의 추가 텍스처, 그 뒤는 부위 SKIN_SHADING_KEYWORD_LIST 이고 부위는 재질 낱말에 그 비트를 적었을 때만 켠다, 모두 켬을 뜻하는 None 과 u32::MAX 는 피부다)
const SKIN_MATERIAL_KEYWORD_LIST: [&str; 22] = ["baseTexture", "metallicRoughnessTexture", "normalMap", "occlusionTexture", "specularTexture", "opacityTexture", "alphaTest", ENCODED_COLOR_TEXTURE_KEYWORD, VERTEX_COLOR_KEYWORD, OPAQUE_ALPHA_KEYWORD, DISSOLVE_KEYWORD, "skinDetail", "skinMicro", "skinWrinkle", SKIN_LAYER_NORMAL_KEYWORD, "skinLayerColor", SKIN_SHADING_KEYWORD_LIST[0], SKIN_SHADING_KEYWORD_LIST[1], SKIN_SHADING_KEYWORD_LIST[2], SKIN_SHADING_KEYWORD_LIST[3], SKIN_SHADING_KEYWORD_LIST[4], SKIN_SHADING_KEYWORD_LIST[5]];
/// 피부의 장면 키워드. (Lit 의 것에서 화면 공간 반사가 바꿀 몫을 뺀 것)
const SKIN_SCENE_KEYWORD_LIST: [&str; 17] = ["shadow", "softShadow", "shadowCompare", "pointLights", "localShadow", "fillLight", "fog", ENVIRONMENT_REFLECTION_KEYWORD, REFLECTION_PROBE_KEYWORD, REFLECTION_PROBE_BLENDING_KEYWORD, REFLECTION_PROBE_BOX_PROJECTION_KEYWORD, LIGHTMAP_KEYWORD, LIGHTMAP_DIRECTION_KEYWORD, LIGHTMAP_BICUBIC_KEYWORD, CHARACTER_SHADOW_KEYWORD, SHADOW_EXTINCTION_KEYWORD, AMBIENT_OCCLUSION_COLOR_KEYWORD];
/// 키워드 → 정의 이름. (피부의 부위는 SKIN_SHADING_KEYWORD_DEFINE_TABLE)
const KEYWORD_DEFINE_TABLE: [(&str, &str); 37] = [
	("baseTexture", "MESH_BASE_TEXTURE"),
	("metallicRoughnessTexture", "MESH_METALLIC_ROUGHNESS_TEXTURE"),
	("normalMap", "MESH_NORMAL_MAP"),
	("occlusionTexture", "MESH_OCCLUSION_TEXTURE"),
	("emissiveTexture", "MESH_EMISSIVE_TEXTURE"),
	("glossinessTexture", "MESH_GLOSSINESS_TEXTURE"),
	("specularTexture", "MESH_SPECULAR_TEXTURE"),
	("opacityTexture", "MESH_OPACITY_TEXTURE"),
	("alphaTest", "MESH_ALPHA_TEST"),
	(ENCODED_COLOR_TEXTURE_KEYWORD, "MESH_ENCODED_COLOR_TEXTURE"),
	(VERTEX_COLOR_KEYWORD, "MESH_VERTEX_COLOR"),
	(OPAQUE_ALPHA_KEYWORD, "MESH_OPAQUE_ALPHA"),
	(DISSOLVE_KEYWORD, "MESH_DISSOLVE"),
	("shadow", "MESH_SHADOW"),
	("softShadow", "MESH_SOFT_SHADOW"),
	("shadowCompare", "MESH_SHADOW_COMPARE"),
	("pointLights", "LIT_POINT_LIGHTS"),
	("localShadow", "LIT_LOCAL_SHADOW"),
	("fillLight", "LIT_FILL_LIGHT"),
	("fog", "MESH_FOG"),
	(ENVIRONMENT_REFLECTION_KEYWORD, "MESH_ENVIRONMENT_REFLECTION"),
	(REFLECTION_PROBE_KEYWORD, "MESH_REFLECTION_PROBE"),
	(REFLECTION_PROBE_BLENDING_KEYWORD, "MESH_REFLECTION_PROBE_BLENDING"),
	(REFLECTION_PROBE_BOX_PROJECTION_KEYWORD, "REFLECTION_PROBE_BOX_PROJECTION"),
	(LIGHTMAP_KEYWORD, "MESH_LIGHTMAP"),
	(LIGHTMAP_DIRECTION_KEYWORD, "MESH_LIGHTMAP_DIRECTION"),
	(LIGHTMAP_BICUBIC_KEYWORD, "MESH_LIGHTMAP_BICUBIC"),
	(CHARACTER_SHADOW_KEYWORD, "TOON_CHARACTER_SHADOW"),
	(SHADOW_EXTINCTION_KEYWORD, "TOON_SHADOW_EXTINCTION"),
	(AMBIENT_OCCLUSION_COLOR_KEYWORD, "TOON_AMBIENT_OCCLUSION_COLOR"),
	(REFLECTION_SHARE_KEYWORD, "MESH_REFLECTION_SHARE"),
	(PLAIN_DRAW_KEYWORD, "MESH_PLAIN_DRAW"),
	("skinDetail", "SKIN_DETAIL"),
	("skinMicro", "SKIN_MICRO"),
	("skinWrinkle", "SKIN_WRINKLE"),
	(SKIN_LAYER_NORMAL_KEYWORD, "SKIN_LAYER_NORMAL"),
	("skinLayerColor", "SKIN_LAYER_COLOR"),
];

/// 키워드가 켜면 쓰는 내장 샘플러. (모서리 어둠은 요청의 is_ambient_occlusion 이 켠다)
const LIT_SAMPLER_LIST: [ShaderSampler; 15] = [
	ShaderSampler { name: "baseColorTexture", keyword: "baseTexture", requires: None },
	ShaderSampler { name: "metallicRoughnessTexture", keyword: "metallicRoughnessTexture", requires: None },
	ShaderSampler { name: "normalMapTexture", keyword: "normalMap", requires: None },
	ShaderSampler { name: "occlusionTexture", keyword: "occlusionTexture", requires: None },
	ShaderSampler { name: "emissiveTexture", keyword: "emissiveTexture", requires: None },
	ShaderSampler { name: "glossinessTexture", keyword: "glossinessTexture", requires: None },
	ShaderSampler { name: "specularTexture", keyword: "specularTexture", requires: None },
	ShaderSampler { name: "opacityTexture", keyword: "opacityTexture", requires: None },
	ShaderSampler { name: "shadowTexture", keyword: "shadow", requires: None },
	ShaderSampler { name: "localShadowTexture", keyword: "localShadow", requires: Some("pointLights") },
	ShaderSampler { name: ENVIRONMENT_REFLECTION_SAMPLER_NAME, keyword: ENVIRONMENT_REFLECTION_KEYWORD, requires: None },
	ShaderSampler { name: REFLECTION_PROBE_SAMPLER_NAME, keyword: REFLECTION_PROBE_KEYWORD, requires: None },
	ShaderSampler { name: LIGHTMAP_SAMPLER_NAME, keyword: LIGHTMAP_KEYWORD, requires: None },
	ShaderSampler { name: LIGHTMAP_DIRECTION_SAMPLER_NAME, keyword: LIGHTMAP_DIRECTION_KEYWORD, requires: Some(LIGHTMAP_KEYWORD) },
	DISSOLVE_SAMPLER,
];
/// 피부가 쓰는 내장 샘플러. (그림자부터는 Lit 과 같다)
const SKIN_SAMPLER_LIST: [ShaderSampler; 18] = [
	ShaderSampler { name: "baseColorTexture", keyword: "baseTexture", requires: None },
	ShaderSampler { name: "metallicRoughnessTexture", keyword: "metallicRoughnessTexture", requires: None },
	ShaderSampler { name: "normalMapTexture", keyword: "normalMap", requires: None },
	ShaderSampler { name: "occlusionTexture", keyword: "occlusionTexture", requires: None },
	ShaderSampler { name: "specularTexture", keyword: "specularTexture", requires: None },
	ShaderSampler { name: "opacityAlphaTexture", keyword: "opacityTexture", requires: None },
	ShaderSampler { name: "detailHeightTexture", keyword: "skinDetail", requires: None },
	ShaderSampler { name: "microTexture", keyword: "skinMicro", requires: None },
	ShaderSampler { name: "maskAtlasTexture", keyword: "skinWrinkle", requires: None },
	ShaderSampler { name: "layerNormalTexture", keyword: SKIN_LAYER_NORMAL_KEYWORD, requires: None },
	ShaderSampler { name: "layerColorTexture", keyword: "skinLayerColor", requires: None },
	LIT_SAMPLER_LIST[8],
	LIT_SAMPLER_LIST[9],
	LIT_SAMPLER_LIST[10],
	LIT_SAMPLER_LIST[11],
	LIT_SAMPLER_LIST[12],
	LIT_SAMPLER_LIST[13],
	DISSOLVE_SAMPLER,
];
const UNLIT_SAMPLER_LIST: [ShaderSampler; 2] = [ShaderSampler { name: "baseColorTexture", keyword: "baseTexture", requires: None }, DISSOLVE_SAMPLER];
/// 디졸브 마스크. (컨트롤 텍스처 A, 모드는 유니폼이라 마스크가 아니어도 선언된다)
const DISSOLVE_SAMPLER: ShaderSampler = ShaderSampler { name: "controlTexture", keyword: DISSOLVE_KEYWORD, requires: None };

/// 재질 블록. (원본 MATERIAL_BLOCK_CHUNK, 바인딩 MATERIAL_BLOCK_BINDING, 툰 재질 블록과 같은 버퍼 꼴이라 그리기 꼴이 정하는 칸(틴트, 빛남, UV 옮김, 틴트 섞기, 알파, 색 배, 소프트 엣지, 알파 시험, 미리 곱한 출력)은 같은 자리다)
/// - baseColorFactor.w 는 노멀 맵의 xy 배, emissiveFactor.w 는 두 채널 노멀 맵인지, surfaceFactors 는 금속, 거칠기, 바탕색 텍스처를 풀지, 빛남 텍스처를 풀지다.
macro_rules! mesh_material_block_head_chunk {
	() => {
		"layout(std140) uniform MeshDrawMaterial {
	vec4 tintColor;
	vec4 emissiveColor;
	vec4 uvTransform;
	vec4 baseColorFactor;
	vec4 emissiveFactor;
	vec4 surfaceFactors;
	vec3 reservedFactors;
	float tintAmount;
	vec3 reservedSettings;
	float alpha;
	vec4 reservedColor;
	vec2 reservedScale;
	float colorScale;
	float softEdge;
	float alphaCutoff;
	float premultipliedOutput;
	float reservedShadow;
	float reservedOffset;
"
	};
}
macro_rules! mesh_material_block_chunk {
	() => {
		concat!(mesh_material_block_head_chunk!(), "};\n")
	};
}
/// 재질 텍스처의 선언. (켠 키워드의 것만, 원본 MATERIAL_TEXTURE_CHUNK)
macro_rules! mesh_material_texture_chunk {
	() => {
		"#ifdef MESH_BASE_TEXTURE
uniform sampler2D baseColorTexture;
#endif
#ifdef MESH_METALLIC_ROUGHNESS_TEXTURE
uniform sampler2D metallicRoughnessTexture;
#endif
#ifdef MESH_NORMAL_MAP
uniform sampler2D normalMapTexture;
#endif
#ifdef MESH_OCCLUSION_TEXTURE
uniform sampler2D occlusionTexture;
#endif
#ifdef MESH_EMISSIVE_TEXTURE
uniform sampler2D emissiveTexture;
#endif
#ifdef MESH_GLOSSINESS_TEXTURE
uniform sampler2D glossinessTexture;
#endif
#ifdef MESH_SPECULAR_TEXTURE
uniform sampler2D specularTexture;
#endif
#ifdef MESH_OPACITY_TEXTURE
uniform sampler2D opacityTexture;
#endif
"
	};
}

const MATERIAL_BLOCK_CHUNK: &str = mesh_material_block_chunk!();
const MATERIAL_TEXTURE_CHUNK: &str = mesh_material_texture_chunk!();

/// 몸 조각 셰이더의 유니폼과 넘겨받는 값. (프레임 블록 뒤에 둔다)
const FRAGMENT_INPUT_CHUNK: &str = "in vec3 worldPosition;
in vec3 localPosition;
in vec3 worldNormal;
in vec3 surfaceColor;
in vec2 surfaceUv;
in vec2 surfaceUv1;
in vec4 surfaceTint;
in vec4 surfaceEmissive;
in vec4 lightSpacePosition;
#ifdef MESH_FOG
uniform vec3 fogColor;
uniform vec2 fogRange;
#endif
out vec4 fragmentColor;
const float RECIPROCAL_PI = 0.3183098862;
";

/// 선형 색 공간에서 값 그대로 올린 sRGB 색 텍스처를 푸는 글. (재질 키워드 encodedColorTexture, 재질의 텍스처 풀기 값이 2 인 것만, 1 은 GPU 가 푼 것이라 그대로)
const ENCODED_COLOR_TEXEL_ANCHOR: &str = "#ifdef VANILLA_COLOR_SPACE_LINEAR
	return color;
";
const ENCODED_COLOR_TEXEL_GLSL: &str = "#ifdef VANILLA_COLOR_SPACE_LINEAR
	return isEncoded > 1.5 ? toLinear(color) : color;
";

/// 표면 읽기. (꼭짓점 색 x 인스턴스 틴트 x 재질 바탕색 x 텍스처, 모두 선형, 빛남은 재질과 그리기와 인스턴스 것을 더한다)
/// - 색 텍스처는 선형 색 공간이면 GPU 가 풀어 준 값이고, 감마 색 공간이면 여기서 푼다. (재질이 이미 풀린 텍스처를 쥐었으면 그대로)
/// - 뒷면(gl_FrontFacing 이 거짓)은 노멀을 뒤집는다. (면 버리기를 끈 재질의 뒷면도 제 빛을 받는다)
const SURFACE_CHUNK: &str = "vec3 readColorTexel(vec3 color, float isEncoded) {
#ifdef VANILLA_COLOR_SPACE_LINEAR
	return color;
#else
	return isEncoded > 0.5 ? toLinear(color) : color;
#endif
}
Surface readSurface() {
	Surface surface;
	vec2 uv = surfaceUv * uvTransform.zw + uvTransform.xy;
	surface.baseColor = toLinear(surfaceColor) * toLinear(surfaceTint.rgb) * baseColorFactor.rgb;
	surface.alpha = alpha * tintColor.a * surfaceTint.a;
#ifdef MESH_BASE_TEXTURE
	vec4 baseColorTexel = texture(baseColorTexture, uv);
	surface.baseColor *= readColorTexel(baseColorTexel.rgb, surfaceFactors.z);
	surface.alpha *= baseColorTexel.a;
#endif
#ifdef MESH_OPACITY_TEXTURE
	surface.alpha *= texture(opacityTexture, uv).r;
#endif
	surface.emission = emissiveFactor.rgb;
#ifdef MESH_EMISSIVE_TEXTURE
	surface.emission *= readColorTexel(texture(emissiveTexture, uv).rgb, surfaceFactors.w);
#endif
	surface.emission += toLinear(emissiveColor.rgb) * emissiveColor.a + toLinear(surfaceEmissive.rgb) * surfaceEmissive.a;
	surface.localPosition = localPosition;
	surface.worldPosition = worldPosition;
	surface.viewDirection = readViewDirection();
	surface.uv = surfaceUv;
	surface.uv1 = surfaceUv1;
	surface.geometryNormal = normalize(gl_FrontFacing ? worldNormal : -worldNormal);
	surface.normal = surface.geometryNormal;
	surface.metallic = surfaceFactors.x;
	surface.roughness = surfaceFactors.y;
	surface.occlusion = 1.0;
	surface.specularTint = vec3(1.0);
#ifdef MESH_GLOSSINESS_TEXTURE
	surface.roughness *= 1.0 - texture(glossinessTexture, uv).r;
#endif
#ifdef MESH_METALLIC_ROUGHNESS_TEXTURE
	vec4 metallicRoughnessTexel = texture(metallicRoughnessTexture, uv);
	surface.roughness *= metallicRoughnessTexel.g;
	surface.metallic *= metallicRoughnessTexel.b;
#endif
	surface.roughness = clamp(surface.roughness, 0.045, 1.0);
#ifdef MESH_OCCLUSION_TEXTURE
	surface.occlusion = texture(occlusionTexture, uv).r;
#endif
#ifdef MESH_SPECULAR_TEXTURE
	surface.specularTint = texture(specularTexture, uv).rgb;
#endif
#ifdef MESH_NORMAL_MAP
	vec3 tangentNormal = texture(normalMapTexture, uv).xyz * 2.0 - 1.0;
	// 두 채널(BC5) 노멀 맵이면 xy 에서 z 를 되살린다.
	if (emissiveFactor.w > 0.5) {
		tangentNormal.z = sqrt(max(0.0, 1.0 - dot(tangentNormal.xy, tangentNormal.xy)));
	}
	surface.normal = applyTangentNormal(surface.geometryNormal, vec3(tangentNormal.xy * baseColorFactor.w, tangentNormal.z), worldPosition, uv);
#endif
	return surface;
}
";

/// 모형 파일의 꼭짓점 색(glTF COLOR_0)을 받는 글. (재질 키워드 vertexColor, 그 색을 가진 모형만 렌더러가 켠다)
/// - 꼭짓점 색 칸은 sRGB 로 담은 값이라 정점 셰이더가 선형으로 풀어 넘긴다. 그래서 꼭짓점 사이가 선형으로 이어진다. (명세의 꼭짓점 색은 바탕색에 곱하는 선형 값)
/// - 넷째 칸은 알파다. 인스턴스 틴트의 알파에 곱해 불투명도에 든다. opaqueAlpha 를 같이 켜면 곱하지 않는다.
const VERTEX_COLOR_HEAD_ANCHOR: &str = "in vec3 vertexColor;\n";
const VERTEX_COLOR_HEAD_GLSL: &str = "in vec4 vertexColor;\n";
const VERTEX_COLOR_READ_ANCHOR: &str = "	vertex.color = vertexColor;\n";
const VERTEX_COLOR_READ_GLSL: &str = "	vertex.color = vertexColor.rgb;\n";
const VERTEX_COLOR_ALPHA_ANCHOR: &str = "	vertex.tint = readInstanceTint();\n";
const VERTEX_COLOR_ALPHA_GLSL: &str = "	vertex.tint = readInstanceTint();\n	vertex.tint.a *= vertexColor.a;\n";
const VERTEX_COLOR_OUTPUT_ANCHOR: &str = "	surfaceColor = vertex.color;\n";
const VERTEX_COLOR_OUTPUT_GLSL: &str = "	surfaceColor = toLinear(vertex.color);\n";
const VERTEX_COLOR_SURFACE_ANCHOR: &str = "surface.baseColor = toLinear(surfaceColor) * ";
const VERTEX_COLOR_SURFACE_GLSL: &str = "surface.baseColor = surfaceColor * ";

/// 바탕색 텍스처의 알파를 읽지 않는 글. (재질 키워드 opaqueAlpha, 모형 파일이 불투명으로 정한 재질)
const OPAQUE_ALPHA_ANCHOR: &str = "	surface.alpha *= baseColorTexel.a;\n";

/// 디졸브를 받는 글. (재질 키워드 dissolve, 툰 몸과 같은 조각 toondissolve.rs, 그리기 꼴이 디졸브를 켠 그리기만 렌더러가 켠다)
/// - 차례는 툰 몸과 같다. 알파 시험은 디졸브를 곱하기 앞의 불투명도로 보고, 경계 색은 틴트 뒤에 바탕색에 섞고 빛남에 더한다.
const DISSOLVE_SURFACE_ANCHOR: &str = "	surface.baseColor = tintAmount < 0.0 ? surface.baseColor * tintLinear : mix(surface.baseColor, tintLinear, tintAmount);\n";
const DISSOLVE_SURFACE_GLSL: &str = "	float dissolveValue = readDissolveValue();
	surface.alpha *= applyDissolve(dissolveValue);
	float dissolveEdge = readDissolveEdge(dissolveValue);
	vec3 dissolveEdgeColor = toLinear(dissolveColor.rgb);
	surface.baseColor = mix(surface.baseColor, dissolveEdgeColor, dissolveEdge);
	surface.emission += dissolveEdgeColor * (dissolveColor.a * dissolveEdge);
";
const DISSOLVE_HEAD_GLSL: &str = concat!(dissolve_sampler_glsl_source!(), dissolve_fragment_glsl_source!());
const DISSOLVE_DEPTH_ANCHOR: &str = "void main() {\n";
const DISSOLVE_DEPTH_GLSL: &str = concat!(dissolve_sampler_glsl_source!(), dissolve_fragment_glsl_source!(), "void main() {\n	applyDissolve(readDissolveValue());\n");

/// 피부의 재질 블록. (원본 SKIN_MATERIAL_BLOCK_CHUNK, 앞의 열한 줄은 Lit 과 같고 뒤의 여덟 줄이 피부 값이다, 툰 재질 블록과 같은 크기, SkinMaterial 의 write_mesh_material_block)
macro_rules! skin_material_block_chunk {
	() => {
		concat!(mesh_material_block_head_chunk!(), "	vec4 skinDetailFactors;
	vec4 skinSpecularFactors;
	vec4 skinMicroFactors;
	vec4 skinEyeFactors;
	vec4 skinHairLobeFactors;
	vec4 skinHairFactors;
	vec4 skinSwayFactors;
	vec4 reservedSkinFactors;
};
")
	};
}
const SKIN_MATERIAL_BLOCK_CHUNK: &str = skin_material_block_chunk!();

/// 피부의 재질 텍스처 선언. (켠 키워드의 것만, 머리카락의 카드 탄젠트는 정점 셰이더도 읽어 정밀도를 적지 않는다)
const SKIN_MATERIAL_TEXTURE_CHUNK: &str = "#ifdef MESH_BASE_TEXTURE
uniform sampler2D baseColorTexture;
#endif
#ifdef MESH_METALLIC_ROUGHNESS_TEXTURE
uniform sampler2D metallicRoughnessTexture;
#endif
#ifdef MESH_NORMAL_MAP
uniform sampler2D normalMapTexture;
#endif
#ifdef MESH_OCCLUSION_TEXTURE
uniform sampler2D occlusionTexture;
#endif
#ifdef MESH_SPECULAR_TEXTURE
uniform sampler2D specularTexture;
#endif
#ifdef MESH_OPACITY_TEXTURE
uniform sampler2D opacityAlphaTexture;
#endif
#ifdef SKIN_DETAIL
uniform sampler2D detailHeightTexture;
#endif
#ifdef SKIN_MICRO
uniform sampler2D microTexture;
#endif
#ifdef SKIN_WRINKLE
uniform sampler2D maskAtlasTexture;
uniform vec3 wrinkleChannelWeights[64];
#endif
#ifdef SKIN_LAYER_NORMAL
uniform sampler2D layerNormalTexture;
#endif
#ifdef SKIN_LAYER_COLOR
uniform sampler2D layerColorTexture;
#endif
";

/// 머리카락 흔들림의 정점 조각. (재질의 정점 조각 뒤에 모형 공간의 자리를 옮긴다, 몸과 그림자 깊이가 같다, 시각은 프레임 블록의 frameTime)
const SKIN_HAIR_SWAY_VERTEX_CHUNK: &str = concat!(skin_material_block_chunk!(), "#ifdef SKIN_LAYER_NORMAL
uniform sampler2D layerNormalTexture;
#endif
", skin_hair_sway_glsl!(), "void applyHairSway(inout ToonVertex vertex) {
	if (skinSwayFactors.x > 0.0) {
		float strandCoordinate = clamp(vertex.uv.y, 0.0, 1.0);
#ifdef SKIN_LAYER_NORMAL
		strandCoordinate = textureLod(layerNormalTexture, vertex.uv, 0.0).a;
#endif
		vertex.localPosition += readHairSwayOffset(vertex.localPosition, strandCoordinate, skinSwayFactors.x, frameTime * skinSwayFactors.y);
	}
}
");

const SKIN_HAIR_SWAY_VERTEX_ANCHOR: &str = "	applyVertex(vertex);\n";
const SKIN_HAIR_SWAY_VERTEX_GLSL: &str = "	applyVertex(vertex);\n	applyHairSway(vertex);\n";

/// 피부의 텍스처와 값과 표면 읽기. (원본 SKIN_SURFACE_CHUNK, 부위의 셈 skin_surface_glsl! 이 읽는 함수와 이름, 주지 않은 텍스처는 셈이 그대로인 값)
/// - 뒷면이든 앞면이든 노멀을 보는 쪽으로 뒤집는다. (양면인 머리카락 카드의 모형 노멀이 카드 면과 어긋난 자리도 빛을 받게, "vanilla/skin" 과 같다)
const SKIN_SURFACE_CHUNK: &str = concat!("#define normalStrength baseColorFactor.w
#define roughnessFactor surfaceFactors.y
#define detailStrength skinDetailFactors.x
#define detailTexelSize skinDetailFactors.y
#define cavityStrength skinDetailFactors.z
#define roughnessRange skinSpecularFactors.xy
#define specularStrength skinSpecularFactors.z
#define sheenStrength skinSpecularFactors.w
#define microTiling skinMicroFactors.x
#define microStrength skinMicroFactors.y
#define wrinkleNormalStrength skinMicroFactors.z
#define wrinkleColorStrength skinMicroFactors.w
#define wrinkleTileMask int(skinSwayFactors.z + 0.5)
#define eyeIrisRadius skinEyeFactors.x
#define eyePupilRadius skinEyeFactors.y
#define eyeIrisDepth skinEyeFactors.z
#define eyeClosure skinEyeFactors.w
#define hairSpecularShift skinHairLobeFactors.xy
#define hairSpecularPower skinHairLobeFactors.zw
#define hairSpecularIntensity skinHairFactors.xyz
#define hairRootShade skinHairFactors.w
vec3 readSkinColorTexel(vec3 color, float isEncoded) {
#ifndef VANILLA_COLOR_SPACE_LINEAR
	return isEncoded > 0.5 ? toLinear(color) : color;
#elif defined(MESH_ENCODED_COLOR_TEXTURE)
	return isEncoded > 1.5 ? toLinear(color) : color;
#else
	return color;
#endif
}
vec3 decodeSkinBaseColor(vec3 color) {
	return readSkinColorTexel(color, surfaceFactors.z);
}
vec3 decodeSkinLayerColor(vec3 color) {
	return readSkinColorTexel(color, 1.0);
}
vec3 readSkinTint() {
#ifdef MESH_VERTEX_COLOR
	return surfaceColor * toLinear(surfaceTint.rgb) * baseColorFactor.rgb;
#else
	return toLinear(surfaceColor) * toLinear(surfaceTint.rgb) * baseColorFactor.rgb;
#endif
}
vec4 readSkinBaseColorTexel(vec2 uv) {
#ifdef MESH_BASE_TEXTURE
	return texture(baseColorTexture, uv);
#else
	return vec4(1.0);
#endif
}
vec3 readSkinNormalMap(vec2 uv) {
#ifdef MESH_NORMAL_MAP
	vec3 tangentNormal = texture(normalMapTexture, uv).xyz * 2.0 - 1.0;
	// 두 채널(BC5) 노멀 맵이면 xy 에서 z 를 되살린다.
	if (emissiveFactor.w > 0.5) {
		tangentNormal.z = sqrt(max(0.0, 1.0 - dot(tangentNormal.xy, tangentNormal.xy)));
	}
	return tangentNormal;
#else
	return vec3(0.0, 0.0, 1.0);
#endif
}
float readSkinSpecularMap(vec2 uv) {
#ifdef MESH_SPECULAR_TEXTURE
	return texture(specularTexture, uv).r;
#else
	return 1.0;
#endif
}
float readSkinRoughnessMap(vec2 uv) {
#ifdef MESH_METALLIC_ROUGHNESS_TEXTURE
	return texture(metallicRoughnessTexture, uv).g;
#else
	return 1.0;
#endif
}
float readSkinOcclusionMap(vec2 uv) {
#ifdef MESH_OCCLUSION_TEXTURE
	return texture(occlusionTexture, uv).r;
#else
	return 1.0;
#endif
}
float readSkinDetailHeight(vec2 uv) {
#ifdef SKIN_DETAIL
	return texture(detailHeightTexture, uv).r;
#else
	return 0.0;
#endif
}
float readSkinDetailHeightAverage(vec2 uv) {
#ifdef SKIN_DETAIL
	return textureLod(detailHeightTexture, uv, 4.0).r;
#else
	return 0.0;
#endif
}
vec4 readSkinMicro(vec2 uv) {
#ifdef SKIN_MICRO
	return texture(microTexture, uv);
#else
	return vec4(0.5, 0.5, 1.0, 1.0);
#endif
}
vec4 readSkinLayerNormal(vec2 uv) {
#ifdef SKIN_LAYER_NORMAL
	return texture(layerNormalTexture, uv);
#elif defined(SKIN_HAIR) || defined(SKIN_FACIAL_HAIR)
	return vec4(0.5, 1.0, 0.5, clamp(uv.y, 0.0, 1.0));
#else
	return vec4(0.5, 0.5, 1.0, 1.0);
#endif
}
vec4 readSkinLayerColor(vec2 uv) {
#ifdef SKIN_LAYER_COLOR
	return texture(layerColorTexture, uv);
#else
	return vec4(1.0);
#endif
}
bool isSkinWrinkled() {
	return wrinkleTileMask != 0;
}
", skin_surface_glsl!(), "SkinSurface skinSurface;
SkinLighting skinLighting;
vec3 skinIrradiance;
Surface readSurface() {
	Surface surface;
	vec2 uv = surfaceUv * uvTransform.zw + uvTransform.xy;
	surface.localPosition = localPosition;
	surface.worldPosition = worldPosition;
	surface.viewDirection = readViewDirection();
	surface.uv = surfaceUv;
	surface.uv1 = surfaceUv1;
	surface.geometryNormal = normalize(worldNormal);
	if (dot(surface.geometryNormal, surface.viewDirection) < 0.0) {
		surface.geometryNormal = -surface.geometryNormal;
	}
	mat3 tangentFrame = computeSkinTangentFrame(surface.geometryNormal, worldPosition, uv);
	skinSurface = readSkinSurface(uv, surface.geometryNormal, surface.viewDirection, tangentFrame);
	surface.alpha = alpha * tintColor.a * surfaceTint.a;
#ifndef MESH_OPAQUE_ALPHA
	surface.alpha *= skinSurface.coverage;
#endif
#ifdef MESH_OPACITY_TEXTURE
	surface.alpha *= texture(opacityAlphaTexture, uv).a;
#endif
#if defined(SKIN_HAIR_MODEL)
	surface.baseColor = skinSurface.albedo;
#elif defined(SKIN_OCCLUSION) || defined(SKIN_FLUID)
	// 차폐와 유체의 짙기는 바탕색 인자의 빨강이다. (차폐는 검게 섞고, 유체는 반짝임을 반만 얹는다)
	surface.baseColor = vec3(0.0);
	surface.alpha *= baseColorFactor.r;
#ifdef SKIN_FLUID
	surface.alpha *= 0.5;
#endif
#else
	surface.baseColor = skinSurface.albedo * readSkinTint();
#endif
	surface.emission = emissiveFactor.rgb + toLinear(emissiveColor.rgb) * emissiveColor.a + toLinear(surfaceEmissive.rgb) * surfaceEmissive.a;
	surface.normal = skinNormal;
	surface.metallic = 0.0;
	surface.roughness = skinSurface.roughness;
	surface.occlusion = skinSurface.occlusion;
	surface.specularTint = vec3(skinSurface.fresnelBase / 0.04);
#ifdef SKIN_FRINGE
	// 컷아웃이 버린 옅은 가장자리만 섞는다.
	if (skinSurface.coverage >= 0.5 || skinSurface.coverage < 0.03) {
		discard;
	}
	surface.alpha *= 2.0;
#endif
	return surface;
}
// 추가 빛의 고리(readAdditionalLighting)가 빛마다 부른다. (피부의 조도와 반사는 나눠 모아 돌려주는 값은 0 이다, 빛의 감싸기 값은 부위의 셈이 스스로 감싸서 읽지 않는다)
vec3 evaluateDirectWithCosine(Surface surface, vec3 lightDirection, vec3 lightColor, float lightShadow, float normalDotLight) {
	addSkinLight(skinLighting, skinSurface, lightDirection, lightColor, lightShadow);
	return vec3(0.0);
}
vec3 evaluateDirect(Surface surface, vec3 lightDirection, vec3 lightColor, float lightShadow) {
	return evaluateDirectWithCosine(surface, lightDirection, lightColor, lightShadow, 0.0);
}
");

/// 환경을 받지 않는 피부의 간접광. (하늘과 땅 반구를 바탕빛으로 받고 비춘다)
const SKIN_HEMISPHERE_CHUNK: &str = "vec3 readSkinHemisphere(vec3 direction) {
	return mix(groundColor, skyColor, direction.y * 0.5 + 0.5) * (energyNormalized > 0.5 ? RECIPROCAL_PI : 1.0);
}
";
const SKIN_HEMISPHERE_INDIRECT_CHUNK: &str = "Indirect readEnvironmentIndirect(Surface surface, vec3 hemisphere, float diffuseVisibility, float specularVisibility) {
	return composeEnvironmentIndirect(surface, hemisphere, readSkinHemisphere(reflect(-surface.viewDirection, surface.normal)), diffuseVisibility, specularVisibility);
}
";

/// 피부의 빛. (장면 빛의 단위는 툰과 같다, 확산이 바탕색 x 색 x N.L 이 되는 꼴로 모은다, 표면 조각과 틴트가 바꾼 바탕색과 노멀과 거칠기를 쓴다)
const SKIN_LIGHTING_CHUNK: &str = "Lighting readLighting(Surface surface) {
	Lighting lighting;
	lighting.shadow = 1.0;
	lighting.direct = vec3(0.0);
	lighting.indirect = vec3(0.0);
	skinIrradiance = vec3(0.0);
#ifndef SKIN_OCCLUSION
	skinSurface.albedo = surface.baseColor;
	skinNormal = surface.normal;
	skinSurface.roughness = surface.roughness;
	skinSurface.occlusion = surface.occlusion;
	float lightColorScale = energyNormalized > 0.5 ? RECIPROCAL_PI : 1.0;
	float ambientOcclusion = readAmbientOcclusion();
#ifdef TOON_AMBIENT_OCCLUSION_COLOR
	vec3 occlusionColor = readAmbientOcclusionColor(ambientOcclusion, surface.baseColor);
#else
	vec3 occlusionColor = vec3(ambientOcclusion);
#endif
	vec3 directOcclusion = 1.0 - ambientOcclusionDirectLightingStrength * (1.0 - occlusionColor);
#ifdef MESH_SHADOW
	lighting.shadow = readShadow();
#endif
	skinLighting = SkinLighting(vec3(0.0), vec3(0.0));
	addSkinLight(skinLighting, skinSurface, -normalize(sunDirection), sunColor * lightColorScale, lighting.shadow);
#if defined(LIT_FILL_LIGHT) || defined(LIT_POINT_LIGHTS)
	readAdditionalLighting(surface, lightColorScale);
#endif
	skinLighting.irradiance *= directOcclusion;
	skinLighting.specular *= directOcclusion;
	addSkinIndirect(skinLighting, skinSurface, vec3(0.0), vec3(0.0));
	Indirect indirect = readEnvironmentIndirect(surface, readSkinHemisphere(skinSurface.diffuseNormal), 1.0, ambientOcclusion);
	SkinLighting indirectLighting = SkinLighting(vec3(0.0), vec3(0.0));
	addSkinIndirect(indirectLighting, skinSurface, indirect.diffuse * occlusionColor, indirect.specular);
	skinIrradiance = skinLighting.irradiance + indirectLighting.irradiance;
	lighting.direct = skinLighting.irradiance * skinSurface.albedo + skinLighting.specular;
	lighting.indirect = indirectLighting.irradiance * skinSurface.albedo + indirectLighting.specular;
#endif
	return lighting;
}
";

/// 표면 아래 흐림 패스의 내보내기. (0 확산 조도와 흐림의 몫, 1 바탕색 x 이 화소에 남는 몫, subsurfacescatteringpass.rs 가 흐려 씬에 더한다)
const FRAGMENT_COLOR_OUTPUT: &str = "out vec4 fragmentColor;\n";
const SKIN_SUBSURFACE_OUTPUT: &str = "layout(location = 0) out vec4 irradianceOutput;\nlayout(location = 1) out vec4 albedoOutput;\n";
const SKIN_SUBSURFACE_MAIN_CHUNK: &str = "	readLighting(surface);
	float remainder = colorScale;
#ifdef MESH_FOG
	remainder *= (applyFog(vec3(1.0), surface.worldPosition) - applyFog(vec3(0.0), surface.worldPosition)).x;
#endif
	irradianceOutput = vec4(skinIrradiance, clamp(skinDetailFactors.w, 0.0, 1.0));
	albedoOutput = vec4(surface.baseColor * remainder, 1.0);
}
";

/// 피부의 알파 시험 그림자 깊이. (바탕색 텍스처의 알파와 오파시티 맵의 알파)
const SKIN_DEPTH_ALPHA_TEST_FRAGMENT_CHUNK: &str = concat!("precision highp float;
in vec2 surfaceUv;
in float surfaceTintAlpha;
", skin_material_block_chunk!(), "#ifdef MESH_BASE_TEXTURE
uniform sampler2D baseColorTexture;
#endif
#ifdef MESH_OPACITY_TEXTURE
uniform sampler2D opacityAlphaTexture;
#endif
void main() {
	vec2 uv = surfaceUv * uvTransform.zw + uvTransform.xy;
	float opacity = alpha * tintColor.a * surfaceTintAlpha;
#ifdef MESH_BASE_TEXTURE
	opacity *= texture(baseColorTexture, uv).a;
#endif
#ifdef MESH_OPACITY_TEXTURE
	opacity *= texture(opacityAlphaTexture, uv).a;
#endif
	if (opacity < alphaCutoff) {
		discard;
	}
}
");

/// Lit 의 유니폼. (해, 바탕빛, 빛 꼴, 모서리 어둠과 해 그림자 샘플러)
const LIT_UNIFORM_CHUNK: &str = concat!("uniform vec3 sunDirection;
uniform vec3 sunColor;
uniform vec3 skyColor;
uniform vec3 groundColor;
uniform float energyNormalized;
#ifdef TOON_AMBIENT_OCCLUSION
uniform sampler2D ambientOcclusionTexture;
#endif
#ifdef MESH_SHADOW
#ifdef MESH_SHADOW_COMPARE
uniform sampler2DShadow shadowTexture;
#else
#define TOON_NO_SHADOW_COMPARE
uniform highp sampler2D shadowTexture;
", shadow_pcss_glsl!(), "#endif
#ifdef MESH_SOFT_SHADOW
#define TOON_USES_SOFT_SHADOW true
#else
#define TOON_USES_SOFT_SHADOW false
#endif
#endif
");

/// Lit 의 빛. (장면 빛의 단위는 툰과 같다: 빛 꼴이 ÷π(energyNormalized)가 아니면 색에 π 를 곱해 확산이 바탕색 x 색 x N.L 이 되게 한다)
/// - 해 그림자와 모서리 어둠은 툰 몸과 같은 글과 같은 뜻이다. 모서리 어둠은 간접광에, 그 직접 빛 몫은 직접 빛에 곱한다.
const LIT_LIGHTING_CHUNK: &str = "Indirect readIndirect(Surface surface, float visibility) {
	Indirect indirect;
	indirect.diffuse = mix(groundColor, skyColor, surface.normal.y * 0.5 + 0.5);
	indirect.specular = vec3(0.0);
	indirect.visibility = visibility;
	return indirect;
}
Lighting readLighting(Surface surface) {
	Lighting lighting;
	bool isEnergyNormalized = energyNormalized > 0.5;
	float lightColorScale = isEnergyNormalized ? 1.0 : LIT_PI;
	float ambientOcclusion = readAmbientOcclusion();
	float directOcclusion = 1.0 - ambientOcclusionDirectLightingStrength * (1.0 - ambientOcclusion);
	float sunShadow = 1.0;
#ifdef MESH_SHADOW
	sunShadow = readShadow();
#endif
	lighting.shadow = sunShadow;
	lighting.direct = evaluateDirect(surface, -normalize(sunDirection), sunColor * lightColorScale, sunShadow);
#if defined(LIT_FILL_LIGHT) || defined(LIT_POINT_LIGHTS)
	lighting.direct += readAdditionalLighting(surface, lightColorScale);
#endif
	lighting.direct *= directOcclusion;
	lighting.indirect = evaluateIndirect(surface, readIndirect(surface, ambientOcclusion)) * (isEnergyNormalized ? RECIPROCAL_PI : 1.0);
	return lighting;
}
";

/// 환경 바탕빛이나 반사를 켠 몸의 readIndirect. (반구의 바탕빛은 해와 같은 단위라 빛 꼴이 ÷π 면 여기서 나누고, 환경의 빛은 방사 휘도라 나누지 않는다)
const LIT_INDIRECT_SCALE_ANCHOR: &str = " * (isEnergyNormalized ? RECIPROCAL_PI : 1.0);\n	return lighting;";
const LIT_ENVIRONMENT_INDIRECT_CHUNK: &str = "Indirect readIndirect(Surface surface, float visibility) {
	vec3 hemisphere = mix(groundColor, skyColor, surface.normal.y * 0.5 + 0.5) * (energyNormalized > 0.5 ? RECIPROCAL_PI : 1.0);
	return readEnvironmentIndirect(surface, hemisphere, visibility, visibility);
}
";

//==============================================================================
/// Lit 의 빛 조각 고르기. (원본 readLitLightingChunk, 환경 바탕빛과 반사와 프로브를 모두 켜지 않았으면 LIT_LIGHTING_CHUNK 그대로)
//==============================================================================
fn read_lit_lighting_chunk(is_harmonics: bool, is_reflection: bool, probe_features: Option<ProbeFeatures>) -> String {
	if !is_harmonics && !is_reflection && probe_features.is_none() {
		return String::from(LIT_LIGHTING_CHUNK);
	}
	let indirect_length = LIT_LIGHTING_CHUNK.find("Lighting readLighting(").unwrap_or(0);
	let lighting_chunk = format!("{}{}{}", read_environment_indirect_glsl(is_harmonics, is_reflection, probe_features), LIT_ENVIRONMENT_INDIRECT_CHUNK, &LIT_LIGHTING_CHUNK[indirect_length..]);
	replace_shader_anchor(&lighting_chunk, LIT_INDIRECT_SCALE_ANCHOR, ";\n	return lighting;")
}

/// 모서리 어둠의 색을 받는 몸의 빛. (원본 LIT_OCCLUSION_*, 확산 바탕빛에는 채널마다의 보임을, 간접 반사광에는 지금처럼 보임 하나를 곱한다)
const LIT_OCCLUSION_DIRECT_ANCHOR: &str = "	float directOcclusion = 1.0 - ambientOcclusionDirectLightingStrength * (1.0 - ambientOcclusion);\n";
const LIT_OCCLUSION_DIRECT_GLSL: &str = "	vec3 occlusionColor = readAmbientOcclusionColor(ambientOcclusion, surface.baseColor);\n	vec3 directOcclusion = 1.0 - ambientOcclusionDirectLightingStrength * (1.0 - occlusionColor);\n";
const LIT_OCCLUSION_INDIRECT_ANCHOR: &str = "	lighting.indirect = evaluateIndirect(surface, readIndirect(surface, ambientOcclusion))";
const LIT_OCCLUSION_INDIRECT_GLSL: &str = "	Indirect occludedIndirect = readIndirect(surface, ambientOcclusion);\n	occludedIndirect.diffuse *= occlusionColor;\n	occludedIndirect.visibility = 1.0;\n	lighting.indirect = evaluateIndirect(surface, occludedIndirect)";

//==============================================================================
/// Lit 의 빛 조각에 모서리 어둠의 색 넣기. (원본 insertLitOcclusionColor)
//==============================================================================
fn insert_lit_occlusion_color(lighting_chunk: &str) -> String {
	replace_shader_anchor(&replace_shader_anchor(lighting_chunk, LIT_OCCLUSION_DIRECT_ANCHOR, LIT_OCCLUSION_DIRECT_GLSL), LIT_OCCLUSION_INDIRECT_ANCHOR, LIT_OCCLUSION_INDIRECT_GLSL)
}

/// 재질에 조각이 없을 때의 빈 함수.
const DEFAULT_SURFACE_CHUNK: &str = "void applySurface(inout Surface surface) {
}
";

const DEFAULT_LIGHT_CHUNK: &str = "void applyLight(Surface surface, inout Lighting lighting) {
}
";

/// 화면 공간 반사가 바꿀 몫을 적는 몸. (원본 LIT_REFLECTED_LIGHT_*, LIT_REFLECTION_SHARE_*, 이 화소의 밝기 가운데 간접 반사의 몫을 1 에서 뺀 값을 알파에 적는다, screenreflection.rs 의 섞기가 그 몫을 지우고 비친 색을 놓는다)
/// - 환경 반사, 반사 프로브, 라이트맵의 반사는 간접광의 specular 다. 반구 바탕빛만 받는 몸은 specular 가 없고 금속의 바탕빛이 반사를 대신하고 있어 그것을 센다.
/// - 안개를 받으면 안개빛 가운데 반사율만큼도 바꿀 몫이다. (비친 색이 제 안개를 들고 와 그 자리에 놓인다) 반사율은 섞기 셰이더와 같은 슐릭 식이다.
const LIT_REFLECTED_LIGHT_ANCHOR: &str = "vec3 evaluateIndirect(Surface surface, Indirect indirect) {\n";
const LIT_REFLECTED_LIGHT_GLSL: &str = "vec3 reflectedLight = vec3(0.0);\nvec3 evaluateIndirect(Surface surface, Indirect indirect) {\n	reflectedLight = indirect.specular * surface.occlusion;\n";
const LIT_REFLECTION_SHARE_FOG_ANCHOR: &str = "#ifdef MESH_FOG\n	color = applyFog(color, surface.worldPosition);\n#endif\n";
const LIT_REFLECTION_SHARE_FOG_GLSL: &str = "#ifdef MESH_FOG
	vec3 reflectanceBase = mix(vec3(0.04) * surface.specularTint, surface.baseColor, surface.metallic);
	vec3 reflectance = reflectanceBase + (max(vec3(1.0 - surface.roughness), reflectanceBase) - reflectanceBase) * pow(1.0 - clamp(dot(surface.normal, surface.viewDirection), 0.0, 1.0), 5.0);
	reflectedColor = applyFog(reflectedColor, surface.worldPosition) - applyFog(vec3(0.0), surface.worldPosition) * (1.0 - reflectance);
	color = applyFog(color, surface.worldPosition);
#endif
";
const LIT_REFLECTION_SHARE_OUTPUT_ANCHOR: &str = "	fragmentColor = vec4(outputColor, opacity);\n";
const LIT_REFLECTION_SHARE_OUTPUT_GLSL: &str = "	const vec3 luminanceWeight = vec3(0.2126, 0.7152, 0.0722);\n	fragmentColor = vec4(outputColor, 1.0 - clamp(dot(reflectedColor, luminanceWeight) / max(dot(color, luminanceWeight), 0.00001), 0.0, 1.0));\n";

//==============================================================================
/// 몸의 main 뒷부분에 화면 공간 반사가 바꿀 몫 넣기. (원본 readReflectionShareTail, is_hemisphere 는 반구 바탕빛만 받는 몸인지)
//==============================================================================
fn read_reflection_share_tail(is_hemisphere: bool) -> String {
	let reflected_color = format!("	vec3 reflectedColor = {};\n{}", if is_hemisphere { "lighting.indirect * surface.metallic" } else { "reflectedLight" }, LIT_REFLECTION_SHARE_FOG_GLSL);
	replace_shader_anchor(&replace_shader_anchor(FRAGMENT_MAIN_TAIL_CHUNK, LIT_REFLECTION_SHARE_FOG_ANCHOR, &reflected_color), LIT_REFLECTION_SHARE_OUTPUT_ANCHOR, LIT_REFLECTION_SHARE_OUTPUT_GLSL)
}

/// 몸의 main. (표면 → 표면 조각 → 알파 시험 → 틴트 → 모형의 색 → 안개 → 내보내기)
const FRAGMENT_MAIN_HEAD_CHUNK: &str = "#ifdef MESH_FOG
vec3 applyFog(vec3 color, vec3 position) {
	if (cameraPosition.w < 0.5) {
		return color;
	}
	return mix(color, fogColor, smoothstep(fogRange.x, fogRange.y, distance(cameraPosition.xyz, position)));
}
#endif
void main() {
	Surface surface = readSurface();
	applySurface(surface);
#ifdef MESH_ALPHA_TEST
	if (surface.alpha < alphaCutoff) {
		discard;
	}
#endif
	vec3 tintLinear = toLinear(tintColor.rgb);
	surface.baseColor = tintAmount < 0.0 ? surface.baseColor * tintLinear : mix(surface.baseColor, tintLinear, tintAmount);
";

const LIT_MAIN_CHUNK: &str = "	Lighting lighting = readLighting(surface);
	applyLight(surface, lighting);
	vec3 color = lighting.direct + lighting.indirect + surface.emission;
";

const UNLIT_MAIN_CHUNK: &str = "	vec3 color = surface.baseColor + surface.emission;
";

const FRAGMENT_MAIN_TAIL_CHUNK: &str = "#ifdef MESH_FOG
	color = applyFog(color, surface.worldPosition);
#endif
	float opacity = surface.alpha;
	if (softEdge > 0.0) {
		opacity *= pow(abs(dot(surface.normal, surface.viewDirection)), softEdge);
	}
	vec3 outputColor = toOutput(color * colorScale);
	if (premultipliedOutput > 0.5) {
		outputColor *= opacity;
	}
	fragmentColor = vec4(outputColor, opacity);
}
";

/// 알파 시험 그림자 깊이. (몸과 같은 불투명도를 alphaCutoff 로 버린다, 재질 표면 조각이 바꾼 알파는 들지 않는다)
const DEPTH_ALPHA_TEST_VERTEX_BODY: &str = "out vec2 surfaceUv;
out float surfaceTintAlpha;
void main() {
	ToonVertex vertex = readVertex();
	applyVertex(vertex);
	surfaceUv = vertex.uv;
	surfaceTintAlpha = vertex.tint.a;
	gl_Position = viewProjectionMatrix * vertex.modelMatrix * readSkinMatrix() * vec4(vertex.localPosition, 1.0);
}
";

const DEPTH_ALPHA_TEST_FRAGMENT_CHUNK: &str = concat!("precision highp float;
in vec2 surfaceUv;
in float surfaceTintAlpha;
", mesh_material_block_chunk!(), mesh_material_texture_chunk!(), "void main() {
	vec2 uv = surfaceUv * uvTransform.zw + uvTransform.xy;
	float opacity = alpha * tintColor.a * surfaceTintAlpha;
#ifdef MESH_BASE_TEXTURE
	opacity *= texture(baseColorTexture, uv).a;
#endif
#ifdef MESH_OPACITY_TEXTURE
	opacity *= texture(opacityTexture, uv).r;
#endif
	if (opacity < alphaCutoff) {
		discard;
	}
}
");

//==============================================================================
/// 피부의 간접광 조각 고르기. (원본 readSkinIndirectChunk, 환경 바탕빛, 반사, 프로브, 라이트맵을 고른 만큼만, 없으면 하늘과 땅 반구)
/// - 바탕빛은 확산 노멀로, 반사는 디테일까지 건 노멀로 받는다. (살갗의 바탕빛은 모공보다 부드럽다)
//==============================================================================
fn read_skin_indirect_chunk(is_harmonics: bool, is_reflection: bool, probe_features: Option<ProbeFeatures>) -> String {
	if !is_harmonics && !is_reflection && probe_features.is_none() {
		return format!("{}{}{}", ENVIRONMENT_INDIRECT_GLSL, SKIN_HEMISPHERE_CHUNK, SKIN_HEMISPHERE_INDIRECT_CHUNK);
	}
	let environment_chunk = read_environment_indirect_glsl(is_harmonics, is_reflection, probe_features);
	format!("{}{}", SKIN_HEMISPHERE_CHUNK, environment_chunk.replace("Irradiance(surface.normal)", "Irradiance(skinSurface.diffuseNormal)").replace("Irradiance(surface.uv1, surface.normal,", "Irradiance(surface.uv1, skinSurface.diffuseNormal,"))
}

//==============================================================================
/// 메시 꼴 셰이더의 패스 하나 소스 짓기. (원본 composeMeshShaderSources, Shader::read_program_sources 가 푼 요청)
/// - 깊이와 노멀 판은 재질과 상관없는 선의 판 프로그램이라 툰 셰이더의 것을 그대로 준다.
///
/// # 인자
/// - `is_lit`: 빛을 받는 모형(Lit, 피부)인지.
/// - `is_skin`: 사람 피부 모형인지.
/// - `is_legacy`: 옛 겉모습 Lit 인지. (legacylitshader.rs 의 조각으로 바꾼다)
//==============================================================================
fn compose_mesh_shader_sources(request: &ShaderProgramRequest, shader: &Shader, is_lit: bool, is_skin: bool, is_legacy: bool) -> Option<ShaderPassSources> {
	let pass = request.pass?;
	if pass == ShaderPass::DepthNormals {
		return Some(crate::graphics3d::screenoutline::read_depth_normals_program_sources(request.is_morphed, false, request.is_alpha_tested, false));
	}
	let is_subsurface = is_skin && pass == ShaderPass::Subsurface;
	if pass != ShaderPass::Forward && pass != ShaderPass::ShadowCaster && !is_subsurface {
		return None;
	}
	let color_space = request.color_space.unwrap_or_else(read_engine_color_space);
	let material = request.material;
	let vertex_chunk = read_material_chunk(material.map(|material| material.get_vertex_chunk()), DEFAULT_VERTEX_CHUNK);
	let instance_chunk = request.instance_layout.map(|instance_layout| instance_layout.read_declaration_source()).unwrap_or_default();
	// 값 그대로 올린 색 텍스처의 풀기, 꼭짓점 색, 알파 읽지 않기, 디졸브는 재질 낱말에 그 비트가 있을 때만 켠다. (모두 켬을 뜻하는 None 과 u32::MAX 는 켜지 않는다)
	let is_material_keyword_enabled = |name: &str| request.material_keyword_mask.is_some_and(|material_keyword_mask| material_keyword_mask != u32::MAX && material_keyword_mask & shader.read_material_keyword_bit(name) != 0);
	let is_encoded_color_texture = is_material_keyword_enabled(ENCODED_COLOR_TEXTURE_KEYWORD);
	let is_vertex_color = is_material_keyword_enabled(VERTEX_COLOR_KEYWORD);
	let is_opaque_alpha = is_material_keyword_enabled(OPAQUE_ALPHA_KEYWORD);
	let is_dissolved = is_material_keyword_enabled(DISSOLVE_KEYWORD);
	// 피부의 머리카락은 정점 셰이더가 흔들림도 건다.
	let is_hair_swayed = is_skin && is_material_keyword_enabled(SKIN_HAIR_KEYWORD);
	let vertex_head_chunk = if is_vertex_color { replace_shader_anchor(VERTEX_HEAD_CHUNK, VERTEX_COLOR_HEAD_ANCHOR, VERTEX_COLOR_HEAD_GLSL) } else { String::from(VERTEX_HEAD_CHUNK) };
	let mut vertex_struct_chunk = String::from(if request.is_morphed { MORPH_VERTEX_STRUCT_CHUNK } else { VERTEX_STRUCT_CHUNK });
	if is_vertex_color {
		vertex_struct_chunk = replace_shader_anchor(&vertex_struct_chunk, VERTEX_COLOR_READ_ANCHOR, VERTEX_COLOR_READ_GLSL);
		if !is_opaque_alpha {
			vertex_struct_chunk = replace_shader_anchor(&vertex_struct_chunk, VERTEX_COLOR_ALPHA_ANCHOR, VERTEX_COLOR_ALPHA_GLSL);
		}
	}
	let vertex_struct_chunk = insert_instance_matrix(vertex_struct_chunk, request.instance_layout, INSTANCE_MATRIX_HEAD_ANCHOR, INSTANCE_MATRIX_TEXT, INSTANCE_MATRIX_POSITION);
	let vertex_head = format!("{}{}{}{}{}{}{}{}", vertex_head_chunk, FRAME_BLOCK_CHUNK, VERTEX_COMMON_CHUNK, instance_chunk, if request.is_morphed { TOON_MORPH_GLSL } else { "" }, vertex_struct_chunk, vertex_chunk, if is_hair_swayed { SKIN_HAIR_SWAY_VERTEX_CHUNK } else { "" });
	let mut attribute_locations: Vec<(String, u32)> = ATTRIBUTE_LOCATIONS_3D.iter().map(|(name, location)| (String::from(*name), *location)).collect();
	if let Some(instance_layout) = request.instance_layout {
		for attribute in instance_layout.get_attributes() {
			if let Some(location) = attribute.location {
				attribute_locations.push((attribute.name.clone(), location));
			}
		}
	}
	let read_fragment = |fragment_shader: &str| -> String {
		let faded_shader = if request.is_lod_faded { insert_lod_fade_dither(fragment_shader) } else { String::from(fragment_shader) };
		add_color_space_define(&insert_instance_fade(faded_shader, request.instance_layout), color_space)
	};
	let disabled_keyword_list = shader.read_disabled_keyword_list(request.material_keyword_mask.unwrap_or(u32::MAX), request.scene_keyword_mask.unwrap_or(u32::MAX));
	// 환경 반사와 프로브와 화면 공간 반사가 바꿀 몫은 장면 낱말에 그 비트가 있을 때만 켠다. (모두 켬을 뜻하는 None 과 u32::MAX 는 켜지 않는다) 모서리 어둠의 색은 모서리 어둠을 받는 몸에만 켠다.
	let is_scene_keyword_enabled = |name: &str| is_lit && (name != AMBIENT_OCCLUSION_COLOR_KEYWORD || request.is_ambient_occlusion) && request.scene_keyword_mask.is_some_and(|scene_keyword_mask| scene_keyword_mask != u32::MAX && scene_keyword_mask & shader.read_scene_keyword_bit(name) != 0);
	let is_reflection = is_scene_keyword_enabled(ENVIRONMENT_REFLECTION_KEYWORD);
	let is_lightmap = is_scene_keyword_enabled(LIGHTMAP_KEYWORD);
	let is_character_shadow = is_scene_keyword_enabled(CHARACTER_SHADOW_KEYWORD);
	let is_shadow_extinction = is_scene_keyword_enabled(SHADOW_EXTINCTION_KEYWORD);
	let is_occlusion_color = is_scene_keyword_enabled(AMBIENT_OCCLUSION_COLOR_KEYWORD);
	let is_reflection_share = is_scene_keyword_enabled(REFLECTION_SHARE_KEYWORD);
	let is_plain = is_legacy && is_scene_keyword_enabled(PLAIN_DRAW_KEYWORD);
	let is_harmonics = is_lit && !is_lightmap && request.indirect_mode == IndirectMode::SphericalHarmonics;
	let probe_features = ProbeFeatures { is_light_probe: is_lit && !is_lightmap && request.indirect_mode == IndirectMode::LightProbe, is_reflection_probe: is_scene_keyword_enabled(REFLECTION_PROBE_KEYWORD), is_blending: is_scene_keyword_enabled(REFLECTION_PROBE_BLENDING_KEYWORD), is_lightmap, is_lightmap_directional: is_scene_keyword_enabled(LIGHTMAP_DIRECTION_KEYWORD), is_lightmap_bicubic: is_scene_keyword_enabled(LIGHTMAP_BICUBIC_KEYWORD) };
	let probe_features = Some(probe_features).filter(|probe_features| probe_features.is_light_probe || probe_features.is_reflection_probe || probe_features.is_lightmap);
	let is_keyword_defined = |name: &str| !disabled_keyword_list.contains(&name) && (!LIT_EXPLICIT_KEYWORD_LIST.contains(&name) || is_scene_keyword_enabled(name)) && ((!EXPLICIT_MATERIAL_KEYWORD_LIST.contains(&name) && !SKIN_SHADING_KEYWORD_LIST.contains(&name)) || is_material_keyword_enabled(name));
	let define_list: Vec<&str> = shader.get_material_keyword_list().iter().chain(shader.get_scene_keyword_list().iter()).filter(|name| is_keyword_defined(name.as_str())).filter_map(|name| KEYWORD_DEFINE_TABLE.iter().chain(SKIN_SHADING_KEYWORD_DEFINE_TABLE.iter()).find(|(keyword, _)| keyword == name).map(|(_, define_name)| *define_name)).collect();
	let write_defines = |define_list: &[&str]| -> String { define_list.iter().map(|define_name| format!("#define {}\n", define_name)).collect() };
	// 디졸브: 정점 셰이더는 모형의 처음 자리와 텍스처 좌표를 넘기고, 그림자 깊이는 녹은 자리를 버린다. (툰과 같은 글)
	let read_vertex_body = |body: &str| -> String {
		let vertex_body = if is_dissolved { replace_shader_anchor(body, TOON_DISSOLVE_VERTEX_GLSL.1, TOON_DISSOLVE_VERTEX_GLSL.2) } else { String::from(body) };
		if is_hair_swayed { replace_shader_anchor(&vertex_body, SKIN_HAIR_SWAY_VERTEX_ANCHOR, SKIN_HAIR_SWAY_VERTEX_GLSL) } else { vertex_body }
	};
	// 머리카락의 정점 셰이더는 가닥 좌표 텍스처를 읽을지를 정의로 안다. (그 밖의 정점 셰이더에는 넣지 않는다)
	let read_vertex = |vertex_shader: &str| -> String {
		if is_hair_swayed && is_material_keyword_enabled(SKIN_LAYER_NORMAL_KEYWORD) {
			return add_color_space_define(&vertex_shader.replacen("#version 300 es\n", "#version 300 es\n#define SKIN_LAYER_NORMAL\n", 1), color_space);
		}
		add_color_space_define(vertex_shader, color_space)
	};
	let read_depth_fragment = |body: &str| -> String { if is_dissolved { read_fragment(&replace_shader_anchor(body, DISSOLVE_DEPTH_ANCHOR, DISSOLVE_DEPTH_GLSL)) } else { read_fragment(body) } };
	if pass == ShaderPass::ShadowCaster {
		if is_plain {
			return Some(ShaderPassSources { vertex_shader: format!("{}{}{}", VERTEX_HEAD_CHUNK, FRAME_BLOCK_CHUNK, LEGACY_LIT_PLAIN_DEPTH_VERTEX_CHUNK), fragment_shader: String::from(DEPTH_FRAGMENT_SHADER), attribute_locations });
		}
		if !request.is_alpha_tested {
			return Some(ShaderPassSources { vertex_shader: read_vertex(&format!("{}{}", vertex_head, read_vertex_body(DEPTH_VERTEX_BODY))), fragment_shader: read_depth_fragment(DEPTH_FRAGMENT_SHADER), attribute_locations });
		}
		let depth_define_list: Vec<&str> = if is_legacy { vec!["MESH_OPACITY_TEXTURE"] } else { define_list.iter().copied().filter(|define_name| *define_name == "MESH_BASE_TEXTURE" || *define_name == "MESH_OPACITY_TEXTURE").collect() };
		let fragment_shader = format!("#version 300 es\n{}{}", write_defines(&depth_define_list), if is_skin { SKIN_DEPTH_ALPHA_TEST_FRAGMENT_CHUNK } else { DEPTH_ALPHA_TEST_FRAGMENT_CHUNK });
		return Some(ShaderPassSources { vertex_shader: read_vertex(&format!("{}{}", vertex_head, read_vertex_body(DEPTH_ALPHA_TEST_VERTEX_BODY))), fragment_shader: read_depth_fragment(&fragment_shader), attribute_locations });
	}
	// 표면의 자리와 UV 와 노멀은 전역 변수로 올린다. (조각이 표면을 베껴 쓰면 구조체 그대로, surfacefield.rs)
	let material_chunks = [
		read_material_chunk(material.map(|material| material.get_uniform_chunk()), ""),
		read_material_chunk(material.map(|material| material.get_surface_chunk()), DEFAULT_SURFACE_CHUNK),
		read_material_chunk(material.filter(|_| is_lit).map(|material| material.get_light_chunk()), DEFAULT_LIGHT_CHUNK),
	];
	let exact_chunks = rewrite_surface_chunks(&material_chunks, "Surface", "Lighting");
	let is_surface_lifted = exact_chunks.is_some();
	let [uniform_chunk, surface_chunk, light_chunk] = exact_chunks.unwrap_or(material_chunks);
	let read_surface_fragment = |fragment_shader: &str| -> String { if is_surface_lifted { read_fragment(&lift_surface_fields(fragment_shader, "Surface")) } else { read_fragment(fragment_shader) } };
	let mut fragment_shader = String::from("#version 300 es\n");
	if request.is_ambient_occlusion && is_lit {
		fragment_shader.push_str("#define TOON_AMBIENT_OCCLUSION\n");
	}
	fragment_shader.push_str(&write_defines(&define_list));
	fragment_shader.push_str("precision highp float;\nprecision highp sampler2DShadow;\n");
	let input_chunk = if is_legacy { LEGACY_LIT_FRAGMENT_INPUT_CHUNK } else { FRAGMENT_INPUT_CHUNK };
	let input_chunk = if is_subsurface { replace_shader_anchor(input_chunk, FRAGMENT_COLOR_OUTPUT, SKIN_SUBSURFACE_OUTPUT) } else { String::from(input_chunk) };
	let (material_block_chunk, material_texture_chunk) = match (is_skin, is_legacy) {
		(true, _) => (SKIN_MATERIAL_BLOCK_CHUNK, SKIN_MATERIAL_TEXTURE_CHUNK),
		(false, true) => (MATERIAL_BLOCK_CHUNK, LEGACY_LIT_TEXTURE_CHUNK),
		(false, false) => (MATERIAL_BLOCK_CHUNK, MATERIAL_TEXTURE_CHUNK),
	};
	for chunk in [FRAME_BLOCK_CHUNK, &input_chunk, material_block_chunk, material_texture_chunk, if is_legacy { LEGACY_LIT_COLOR_CHUNK } else { COLOR_SPACE_CHUNK }, if is_plain { LEGACY_LIT_PLAIN_VIEW_DIRECTION_CHUNK } else { VIEW_DIRECTION_CHUNK }, surface_light_glsl!()] {
		fragment_shader.push_str(chunk);
	}
	let mut surface_read_chunk = String::from(if is_legacy { LEGACY_LIT_SURFACE_CHUNK } else { SURFACE_CHUNK });
	for (is_enabled, anchor, replacement) in [(is_encoded_color_texture, ENCODED_COLOR_TEXEL_ANCHOR, ENCODED_COLOR_TEXEL_GLSL), (is_vertex_color, VERTEX_COLOR_SURFACE_ANCHOR, VERTEX_COLOR_SURFACE_GLSL), (is_opaque_alpha, OPAQUE_ALPHA_ANCHOR, "")] {
		if is_enabled {
			surface_read_chunk = replace_shader_anchor(&surface_read_chunk, anchor, replacement);
		}
	}
	let main_head_chunk = if is_dissolved { format!("{}{}", DISSOLVE_HEAD_GLSL, replace_shader_anchor(FRAGMENT_MAIN_HEAD_CHUNK, DISSOLVE_SURFACE_ANCHOR, &format!("{}{}", DISSOLVE_SURFACE_ANCHOR, DISSOLVE_SURFACE_GLSL))) } else { String::from(FRAGMENT_MAIN_HEAD_CHUNK) };
	let lit_uniform_chunk = if is_shadow_extinction { replace_shader_anchor(LIT_UNIFORM_CHUNK, "uniform sampler2DShadow shadowTexture;\n", "uniform highp sampler2D shadowTexture;\n") } else { String::from(LIT_UNIFORM_CHUNK) };
	let sun_shadow_chunk = if is_character_shadow || is_shadow_extinction { SHADOW_REGION_GLSL } else { SUN_SHADOW_CHUNK };
	let occlusion_color_chunk = if is_occlusion_color { AMBIENT_OCCLUSION_COLOR_GLSL } else { "" };
	if is_skin {
		let indirect_chunk = read_skin_indirect_chunk(is_harmonics, is_reflection, probe_features);
		for chunk in [lit_uniform_chunk.as_str(), "#ifdef MESH_SHADOW\n", sun_shadow_chunk, "#endif\n", AMBIENT_OCCLUSION_CHUNK, occlusion_color_chunk, SKIN_SURFACE_CHUNK, additional_lighting_glsl!(), &indirect_chunk, SKIN_LIGHTING_CHUNK, &uniform_chunk, &surface_chunk, &light_chunk, &main_head_chunk] {
			fragment_shader.push_str(chunk);
		}
		for chunk in if is_subsurface { [SKIN_SUBSURFACE_MAIN_CHUNK, ""] } else { [LIT_MAIN_CHUNK, FRAGMENT_MAIN_TAIL_CHUNK] } {
			fragment_shader.push_str(chunk);
		}
	}
	else if is_lit {
		let is_environment = is_harmonics || is_reflection || probe_features.is_some();
		let lit_lighting_chunk = read_lit_lighting_chunk(is_harmonics, is_reflection, probe_features);
		let plain_lighting_chunk = if is_legacy { insert_legacy_lit_lighting(&lit_lighting_chunk, is_environment, is_lightmap) } else { lit_lighting_chunk };
		let legacy_shadow_region_chunk = if is_legacy && (is_character_shadow || is_shadow_extinction) { read_legacy_lit_shadow_region_chunk() } else { String::new() };
		let shadow_chunk = match (is_legacy, legacy_shadow_region_chunk.is_empty()) {
			(true, false) => legacy_shadow_region_chunk.as_str(),
			(true, true) => LEGACY_LIT_SHADOW_CHUNK,
			(false, _) => sun_shadow_chunk,
		};
		let lighting_chunk = if is_plain {
			// 꼴 없는 그리기는 전용 셰이더의 main 이 빛을 모은다. (환경이나 프로브나 라이트맵을 받을 때만 그 간접광의 글)
			if is_environment { read_environment_indirect_glsl(is_harmonics, is_reflection, probe_features) } else { String::new() }
		}
		else if is_occlusion_color {
			insert_lit_occlusion_color(&plain_lighting_chunk)
		}
		else {
			plain_lighting_chunk
		};
		let lit_model_chunk = if is_reflection_share { replace_shader_anchor(lit_model_glsl!(), LIT_REFLECTED_LIGHT_ANCHOR, LIT_REFLECTED_LIGHT_GLSL) } else { String::from(lit_model_glsl!()) };
		let tail_chunk = if is_reflection_share { read_reflection_share_tail(!is_environment) } else { String::from(FRAGMENT_MAIN_TAIL_CHUNK) };
		for chunk in [tangent_normal_glsl!(), &lit_uniform_chunk, "#ifdef MESH_SHADOW\n", shadow_chunk, "#endif\n", AMBIENT_OCCLUSION_CHUNK, occlusion_color_chunk, &lit_model_chunk, additional_lighting_glsl!(), &lighting_chunk] {
			fragment_shader.push_str(chunk);
		}
		if is_plain {
			fragment_shader.push_str(&surface_read_chunk);
			fragment_shader.push_str(&read_legacy_lit_plain_main(is_environment, is_lightmap));
		}
		else {
			for chunk in [uniform_chunk.as_str(), &surface_read_chunk, &surface_chunk, &light_chunk, &main_head_chunk, LIT_MAIN_CHUNK, &tail_chunk] {
				fragment_shader.push_str(chunk);
			}
		}
	}
	else {
		for chunk in [uniform_chunk.as_str(), &surface_read_chunk, &surface_chunk, &main_head_chunk, UNLIT_MAIN_CHUNK, FRAGMENT_MAIN_TAIL_CHUNK] {
			fragment_shader.push_str(chunk);
		}
	}
	if is_legacy {
		let legacy_vertex_body = if is_plain { read_legacy_lit_plain_vertex(is_lightmap) } else { read_vertex_body(LEGACY_LIT_VERTEX_BODY) };
		let legacy_vertex_body = if is_character_shadow { replace_shader_anchor(&replace_shader_anchor(&legacy_vertex_body, CHARACTER_SHADOW_VERTEX_HEAD_ANCHOR, CHARACTER_SHADOW_VERTEX_HEAD_GLSL), LEGACY_LIT_CHARACTER_SHADOW_BODY_ANCHOR, &read_legacy_lit_character_shadow_body()) } else { legacy_vertex_body };
		let legacy_vertex_head = if is_plain { format!("{}{}", VERTEX_HEAD_CHUNK, FRAME_BLOCK_CHUNK) } else { vertex_head };
		return Some(ShaderPassSources { vertex_shader: add_color_space_define(&format!("{}{}", legacy_vertex_head, legacy_vertex_body), color_space), fragment_shader: read_surface_fragment(&fragment_shader), attribute_locations });
	}
	let solid_vertex_body = if is_vertex_color { format!("{}{}", COLOR_SPACE_CHUNK, replace_shader_anchor(SOLID_VERTEX_BODY, VERTEX_COLOR_OUTPUT_ANCHOR, VERTEX_COLOR_OUTPUT_GLSL)) } else { String::from(SOLID_VERTEX_BODY) };
	let solid_vertex_body = read_vertex_body(&solid_vertex_body);
	let vertex_body = if is_character_shadow { replace_shader_anchor(&replace_shader_anchor(&solid_vertex_body, CHARACTER_SHADOW_VERTEX_HEAD_ANCHOR, CHARACTER_SHADOW_VERTEX_HEAD_GLSL), CHARACTER_SHADOW_VERTEX_BODY_ANCHOR, CHARACTER_SHADOW_VERTEX_BODY_GLSL) } else { solid_vertex_body };
	Some(ShaderPassSources { vertex_shader: read_vertex(&format!("{}{}", vertex_head, vertex_body)), fragment_shader: read_surface_fragment(&fragment_shader), attribute_locations })
}

//==============================================================================
/// 메시 꼴 Lit 셰이더의 소스 짓기. (LIT_MESH_SHADER)
//==============================================================================
fn compose_lit_mesh_shader_sources(request: &ShaderProgramRequest) -> Option<ShaderPassSources> {
	compose_mesh_shader_sources(request, &read_lit_mesh_shader(), true, false, false)
}

//==============================================================================
/// 메시 꼴 사람 피부 셰이더의 소스 짓기. (SKIN_MESH_SHADER)
//==============================================================================
fn compose_skin_mesh_shader_sources(request: &ShaderProgramRequest) -> Option<ShaderPassSources> {
	compose_mesh_shader_sources(request, &read_skin_mesh_shader(), true, true, false)
}

//==============================================================================
/// Unlit 셰이더의 소스 짓기. (UNLIT_SHADER)
//==============================================================================
fn compose_unlit_shader_sources(request: &ShaderProgramRequest) -> Option<ShaderPassSources> {
	compose_mesh_shader_sources(request, &read_unlit_shader(), false, false, false)
}

//==============================================================================
/// 옛 겉모습 Lit 셰이더의 소스 짓기. (LEGACY_LIT_SHADER)
//==============================================================================
fn compose_legacy_lit_shader_sources(request: &ShaderProgramRequest) -> Option<ShaderPassSources> {
	compose_mesh_shader_sources(request, &read_legacy_lit_shader(), true, false, true)
}

//==============================================================================
/// 옛 겉모습 Lit 의 내장 샘플러. (원본 LEGACY_LIT_SAMPLER_LIST, 재질 텍스처 여덟은 늘 쓴다, 장면 샘플러와 디졸브는 Lit 과 같다)
//==============================================================================
fn read_legacy_lit_sampler_list() -> Vec<ShaderSampler<'static>> {
	LIT_SAMPLER_LIST.iter().map(|sampler| if LIT_MATERIAL_KEYWORD_LIST.contains(&sampler.keyword) && sampler.keyword != DISSOLVE_KEYWORD { ShaderSampler { name: sampler.name, keyword: "", requires: None } } else { *sampler }).collect()
}

//==============================================================================
/// 옛 겉모습 Lit 의 장면 키워드. (원본 LEGACY_LIT_SCENE_KEYWORD_LIST, Lit 의 것 뒤에 꼴 없는 그리기)
//==============================================================================
fn read_legacy_lit_scene_keyword_list() -> Vec<&'static str> {
	LIT_SCENE_KEYWORD_LIST.iter().copied().chain([PLAIN_DRAW_KEYWORD]).collect()
}

thread_local! {
	/// 메시 꼴 Lit 셰이더. (원본 LIT_MESH_SHADER, ShaderLibrary 의 "vanilla/litMesh", LitMaterial 이 쓴다)
	static LIT_MESH_SHADER: Rc<Shader> = Rc::new(Shader::new(ShaderDescription {
		name: "vanilla/litMesh",
		pass_list: &[ShaderPass::Forward, ShaderPass::ShadowCaster, ShaderPass::DepthNormals],
		material_keyword_list: &LIT_MATERIAL_KEYWORD_LIST,
		scene_keyword_list: &LIT_SCENE_KEYWORD_LIST,
		sampler_list: &LIT_SAMPLER_LIST,
		indirect_mode_list: &[IndirectMode::Hemisphere, IndirectMode::SphericalHarmonics, IndirectMode::LightProbe, IndirectMode::Lightmap, IndirectMode::DirectionalLightmap],
		compose_sources: Some(compose_lit_mesh_shader_sources),
		..ShaderDescription::default()
	}));
	/// 메시 꼴 사람 피부 셰이더. (원본 SKIN_MESH_SHADER, ShaderLibrary 의 "vanilla/skinMesh", SkinMaterial 이 쓴다)
	/// - 부위는 재질 키워드 skinEye, skinHair, skinOcclusion, skinFluid, skinFacialHair 다. (아무것도 없으면 피부) skinFringe 는 머리카락의 옅은 가장자리를 섞는 패스다.
	/// - Subsurface 패스는 확산 조도와 바탕색을 나눠 낸다. (PostProcessStack::set_subsurface_scattering 이 켠 표면 아래 흐림)
	static SKIN_MESH_SHADER: Rc<Shader> = Rc::new(Shader::new(ShaderDescription {
		name: "vanilla/skinMesh",
		pass_list: &[ShaderPass::Forward, ShaderPass::ShadowCaster, ShaderPass::DepthNormals, ShaderPass::Subsurface],
		material_keyword_list: &SKIN_MATERIAL_KEYWORD_LIST,
		scene_keyword_list: &SKIN_SCENE_KEYWORD_LIST,
		sampler_list: &SKIN_SAMPLER_LIST,
		indirect_mode_list: &[IndirectMode::Hemisphere, IndirectMode::SphericalHarmonics, IndirectMode::LightProbe, IndirectMode::Lightmap, IndirectMode::DirectionalLightmap],
		compose_sources: Some(compose_skin_mesh_shader_sources),
		..ShaderDescription::default()
	}));
	/// 옛 겉모습 Lit 셰이더. (원본 LEGACY_LIT_SHADER, ShaderLibrary 의 "vanilla/legacyLit", LegacyLitMaterial 이 쓴다, SkinnedModelRenderer 가 그려 온 화면)
	static LEGACY_LIT_SHADER: Rc<Shader> = Rc::new(Shader::new(ShaderDescription {
		name: "vanilla/legacyLit",
		pass_list: &[ShaderPass::Forward, ShaderPass::ShadowCaster, ShaderPass::DepthNormals],
		material_keyword_list: &[DISSOLVE_KEYWORD],
		scene_keyword_list: &read_legacy_lit_scene_keyword_list(),
		sampler_list: &read_legacy_lit_sampler_list(),
		indirect_mode_list: &[IndirectMode::Hemisphere, IndirectMode::SphericalHarmonics, IndirectMode::LightProbe, IndirectMode::Lightmap, IndirectMode::DirectionalLightmap],
		compose_sources: Some(compose_legacy_lit_shader_sources),
		..ShaderDescription::default()
	}));
	/// Unlit 셰이더. (원본 UNLIT_SHADER, ShaderLibrary 의 "vanilla/unlit", UnlitMaterial 이 쓴다, 빛과 그림자를 받지 않는다)
	static UNLIT_SHADER: Rc<Shader> = Rc::new(Shader::new(ShaderDescription {
		name: "vanilla/unlit",
		pass_list: &[ShaderPass::Forward, ShaderPass::ShadowCaster, ShaderPass::DepthNormals],
		material_keyword_list: &UNLIT_MATERIAL_KEYWORD_LIST,
		scene_keyword_list: &UNLIT_SCENE_KEYWORD_LIST,
		sampler_list: &UNLIT_SAMPLER_LIST,
		compose_sources: Some(compose_unlit_shader_sources),
		..ShaderDescription::default()
	}));
}

//==============================================================================
/// 메시 꼴 Lit 셰이더. (ShaderLibrary 가 엔진 셰이더를 넣을 때와 LitMaterial 이 부른다)
//==============================================================================
pub(crate) fn read_lit_mesh_shader() -> Rc<Shader> {
	LIT_MESH_SHADER.with(Rc::clone)
}

//==============================================================================
/// 메시 꼴 사람 피부 셰이더. (ShaderLibrary 가 엔진 셰이더를 넣을 때와 SkinMaterial 이 부른다)
//==============================================================================
pub(crate) fn read_skin_mesh_shader() -> Rc<Shader> {
	SKIN_MESH_SHADER.with(Rc::clone)
}

//==============================================================================
/// 옛 겉모습 Lit 셰이더. (ShaderLibrary 가 엔진 셰이더를 넣을 때와 LegacyLitMaterial 이 부른다)
//==============================================================================
pub(crate) fn read_legacy_lit_shader() -> Rc<Shader> {
	LEGACY_LIT_SHADER.with(Rc::clone)
}

//==============================================================================
/// Unlit 셰이더. (ShaderLibrary 가 엔진 셰이더를 넣을 때와 UnlitMaterial 이 부른다)
//==============================================================================
pub(crate) fn read_unlit_shader() -> Rc<Shader> {
	UNLIT_SHADER.with(Rc::clone)
}
