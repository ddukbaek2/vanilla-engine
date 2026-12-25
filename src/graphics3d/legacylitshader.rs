//==============================================================================
//! 옛 겉모습 Lit(LegacyLitMaterial, "vanilla/legacyLit")의 셰이더 조각. (원본 graphics3d/legacylitshader.js 와 같은 글)
//! - 메시 꼴 Lit("vanilla/litMesh")과 같은 공통 틀(프레임 블록, 재질 블록, 꼭짓점 꼴, 뼈대, 모프, 인스턴싱, 빛, 점광 그림자, 환경과 프로브와 라이트맵, 모서리 어둠, 디졸브, LOD 디더)에
//!   다른 자리만 이 조각으로 갈아 끼운다. (meshshaders.rs 의 compose_mesh_shader_sources) 셈의 바탕(GGX, 추가 빛)은 litshader.rs 의 것 그대로다.
//! - Lit 과 다른 것은 SkinnedModelRenderer 가 그려 온 화면의 것이다.
//!   1. 색 공간을 바꾸지 않는다. 바탕색, 빛남, 틴트를 받은 값 그대로 셈하고 셈한 색을 그대로 내보낸다. (LEGACY_LIT_COLOR_CHUNK)
//!   2. 바탕빛은 해 그림자 안에서 0.6 배다. (insert_legacy_lit_lighting)
//!   3. 해 그림자의 치우침은 판의 set_bias 가 아니라 깊이 상수(3x3 과 PCSS 0.0018, hard 0.0012)다. 캐릭터 칸은 그 칸의 치우침이다. (LEGACY_LIT_SHADOW_CHUNK)
//!   4. 뒷면은 감기가 아니라 보는 쪽으로 노멀을 뒤집는다. 텍스처 여덟을 늘 읽고(비운 자리는 1x1 텍스처) 노멀 맵을 늘 건다. 오파시티 맵만 알파 시험에 든다. (LEGACY_LIT_SURFACE_CHUNK)
//!   5. 노멀은 모형 행렬 그대로 옮긴다. (LEGACY_LIT_VERTEX_BODY, 메시 꼴은 역전치)
//! - 꼴 없는 그리기(장면 키워드 plainDraw, 정의 MESH_PLAIN_DRAW): SkinnedModelRenderer 가 꼴과 모서리 어둠 없이 스킨 모형 하나를 그릴 때의 갈래다.
//!   인스턴스, 틴트, 빛남, UV 옮김, 직교 카메라, 빛 꼴(÷π)의 갈래가 없고 모프 글은 늘 든다. 넘기는 값도 전용 셰이더의 것뿐이다. 전용 셰이더("vanilla/lit")와 셈과 차례가 같고 화면도 바이트까지 같다.
//!   갈래가 남거나 셈의 차례가 다르면 값이 같아도 GPU 컴파일러가 셈을 달리 묶어 마지막 비트가 달라지고, 윤곽과 그림자 경계의 화소 몇이 갈린다.
//==============================================================================
use crate::graphics3d::environmentlight::replace_shader_anchor;
use crate::graphics3d::jointblock::joint_block_glsl_source;
use crate::graphics3d::litshader::{morph_glsl_source, skinned_shadow_factor_glsl, SKINNED_ENVIRONMENT_INDIRECT_GLSL, SKINNED_INDIRECT_ANCHOR, SKINNED_LIGHTMAP_INDIRECT_GLSL, SKINNED_SHADOW_BIAS_GLSL};
use crate::graphics3d::shadowregion::{compose_shadow_region_factor_glsl, CHARACTER_SHADOW_VERTEX_WRITE_GLSL};

//==============================================================================
// 전역 상수 목록.
//==============================================================================
/// 꼴 없는 그리기의 정점 셰이더의 입력. (정점 머리 VERTEX_HEAD_CHUNK 와 프레임 블록 뒤에 둔다, 모프 글이 늘 든다, 글을 concat! 으로 붙이려고 매크로로 둔다)
macro_rules! legacy_lit_plain_vertex_input_glsl {
	() => {
		concat!("in vec4 vertexJoints;
in vec4 vertexWeights;
uniform mat4 modelMatrix;
", joint_block_glsl_source!(), "\n", morph_glsl_source!())
	};
}

/// 꼴 없는 그리기의 뼈대 행렬. (전용 셰이더와 같은 셈, 같은 차례)
macro_rules! legacy_lit_plain_skin_glsl {
	() => {
		"	mat4 skinMatrix = vertexWeights.x * jointMatrices[int(vertexJoints.x)]
		+ vertexWeights.y * jointMatrices[int(vertexJoints.y)]
		+ vertexWeights.z * jointMatrices[int(vertexJoints.z)]
		+ vertexWeights.w * jointMatrices[int(vertexJoints.w)];
"
	};
}

/// 꼴 없는 그리기의 정점 셰이더.
const LEGACY_LIT_PLAIN_VERTEX_CHUNK: &str = concat!(legacy_lit_plain_vertex_input_glsl!(), "out vec3 worldPosition;
out vec3 worldNormal;
out vec2 surfaceUv;
out vec4 lightSpacePosition;
void main() {
	// 노멀이 없는 모형은 위쪽으로 본다. (비활성 어트리뷰트는 영벡터)
	vec3 safeNormal = dot(vertexNormal, vertexNormal) < 0.0001 ? vec3(0.0, 1.0, 0.0) : vertexNormal;
	vec3 morphedPosition = vertexPosition;
	vec3 morphedNormal = safeNormal;
	applyMorphTargets(morphedPosition, morphedNormal);
", legacy_lit_plain_skin_glsl!(), "	vec4 position = modelMatrix * skinMatrix * vec4(morphedPosition, 1.0);
	worldPosition = position.xyz;
	worldNormal = normalize(mat3(modelMatrix) * mat3(skinMatrix) * normalize(morphedNormal));
	surfaceUv = vertexUv.xy;
	lightSpacePosition = lightViewProjectionMatrix * position;
	gl_Position = viewProjectionMatrix * position;
}
");
/// 꼴 없는 그리기의 그림자 깊이 정점 셰이더.
pub(crate) const LEGACY_LIT_PLAIN_DEPTH_VERTEX_CHUNK: &str = concat!(legacy_lit_plain_vertex_input_glsl!(), "void main() {
	vec3 morphedPosition = vertexPosition;
	vec3 morphedNormal = vec3(0.0, 1.0, 0.0);
	applyMorphTargets(morphedPosition, morphedNormal);
", legacy_lit_plain_skin_glsl!(), "	gl_Position = viewProjectionMatrix * modelMatrix * skinMatrix * vec4(morphedPosition, 1.0);
}
");

/// 꼴 없는 그리기가 라이트맵을 받을 때 두 번째 UV 를 넘기는 자리. (쓰지 않는 넘김은 넣지 않는다, 넘김이 늘면 같은 셈도 달리 묶인다)
const LEGACY_LIT_PLAIN_UV_OUTPUT_ANCHOR: &str = "out vec2 surfaceUv;\n";
const LEGACY_LIT_PLAIN_UV_WRITE_ANCHOR: &str = "	surfaceUv = vertexUv.xy;\n";

/// 정점 셰이더의 몸통. (해 그림자 자리는 치우치지 않은 것, 인스턴스마다 같은 칸은 flat 으로 넘겨 1 이 1 그대로다)
pub(crate) const LEGACY_LIT_VERTEX_BODY: &str = "out vec3 worldPosition;
out vec3 localPosition;
out vec3 worldNormal;
out vec2 surfaceUv;
out vec2 surfaceUv1;
flat out vec4 surfaceTint;
flat out vec4 surfaceEmissive;
out vec4 lightSpacePosition;
void main() {
	ToonVertex vertex = readVertex();
	applyVertex(vertex);
	// 노멀이 없는 모형은 위쪽으로 본다. (비활성 어트리뷰트는 영벡터)
	vec3 localNormal = dot(vertexNormal, vertexNormal) < 0.0001 ? vertex.localNormal + vec3(0.0, 1.0, 0.0) : vertex.localNormal;
	mat4 skinMatrix = readSkinMatrix();
	mat4 objectMatrix = vertex.modelMatrix;
	vec4 position = objectMatrix * skinMatrix * vec4(vertex.localPosition, 1.0);
	worldPosition = position.xyz;
	localPosition = vertex.localPosition;
	worldNormal = normalize(mat3(objectMatrix) * mat3(skinMatrix) * normalize(localNormal));
	surfaceUv = vertex.uv;
	surfaceUv1 = vertex.uv1;
	surfaceTint = vertex.tint;
	surfaceEmissive = vertex.emissive;
	lightSpacePosition = lightViewProjectionMatrix * position;
	gl_Position = viewProjectionMatrix * position;
}
";

/// 캐릭터 그림자 칸의 자리를 넣는 닻. (넣는 글은 read_legacy_lit_character_shadow_body)
pub(crate) const LEGACY_LIT_CHARACTER_SHADOW_BODY_ANCHOR: &str = "	lightSpacePosition = lightViewProjectionMatrix * position;\n";

/// 몸 조각 셰이더의 유니폼과 넘겨받는 값.
pub(crate) const LEGACY_LIT_FRAGMENT_INPUT_CHUNK: &str = "in vec3 worldPosition;
in vec3 worldNormal;
in vec2 surfaceUv;
in vec4 lightSpacePosition;
#ifndef MESH_PLAIN_DRAW
in vec3 localPosition;
flat in vec4 surfaceTint;
flat in vec4 surfaceEmissive;
#endif
#if !defined(MESH_PLAIN_DRAW) || defined(MESH_LIGHTMAP)
in vec2 surfaceUv1;
#endif
#ifdef MESH_FOG
uniform vec3 fogColor;
uniform vec2 fogRange;
#endif
out vec4 fragmentColor;
const float RECIPROCAL_PI = 0.3183098862;
";

/// 재질 텍스처의 선언. (늘 여덟, 비운 자리에는 재질이 1x1 텍스처를 준다)
pub(crate) const LEGACY_LIT_TEXTURE_CHUNK: &str = "uniform sampler2D baseColorTexture;
uniform sampler2D metallicRoughnessTexture;
uniform sampler2D normalMapTexture;
uniform sampler2D occlusionTexture;
uniform sampler2D emissiveTexture;
uniform sampler2D glossinessTexture;
uniform sampler2D specularTexture;
uniform sampler2D opacityTexture;
";

/// 색 공간. (바꾸지 않는다, 공통 조각이 부르는 이름은 그대로)
pub(crate) const LEGACY_LIT_COLOR_CHUNK: &str = "vec3 toLinear(vec3 color) {
	return color;
}
vec3 toSurfaceColor(vec3 color) {
	return color;
}
vec3 toOutput(vec3 color) {
	return color;
}
";

/// 표면 읽기. (surfaceFactors 는 금속, 거칠기, 글로시니스 맵을 읽을지, 재질 블록의 자리는 Lit 과 같다)
/// - 알파 시험은 오파시티 맵을 알파 문턱과 견준다. 문턱이 0 이면 버리지 않는다. (유니폼으로 가른 갈래 안에 버리기 문을 두지 않는다)
pub(crate) const LEGACY_LIT_SURFACE_CHUNK: &str = "Surface readSurface() {
	Surface surface;
#ifdef MESH_PLAIN_DRAW
	vec2 uv = surfaceUv;
#else
	vec2 uv = surfaceUv * uvTransform.zw + uvTransform.xy;
#endif
	if (texture(opacityTexture, uv).r < alphaCutoff) {
		discard;
	}
	surface.baseColor = texture(baseColorTexture, uv).rgb * baseColorFactor.rgb;
	surface.alpha = 1.0;
#ifndef MESH_PLAIN_DRAW
	surface.baseColor *= surfaceTint.rgb;
	surface.alpha = alpha * tintColor.a * surfaceTint.a;
#endif
	surface.metallic = surfaceFactors.x;
	if (surfaceFactors.z > 0.5) {
		float glossiness = texture(glossinessTexture, uv).r;
		surface.roughness = clamp(surfaceFactors.y * (1.0 - glossiness), 0.045, 1.0);
	}
	else {
		vec4 metallicRoughnessTexel = texture(metallicRoughnessTexture, uv);
		surface.roughness = clamp(surfaceFactors.y * metallicRoughnessTexel.g, 0.045, 1.0);
		surface.metallic = surfaceFactors.x * metallicRoughnessTexel.b;
	}
	surface.occlusion = texture(occlusionTexture, uv).r;
	surface.emission = texture(emissiveTexture, uv).rgb * emissiveFactor.rgb;
#ifndef MESH_PLAIN_DRAW
	surface.emission += emissiveColor.rgb * emissiveColor.a + surfaceEmissive.rgb * surfaceEmissive.a;
#endif
	surface.specularTint = texture(specularTexture, uv).rgb;
	surface.localPosition = worldPosition;
	surface.worldPosition = worldPosition;
	surface.uv = surfaceUv;
	surface.uv1 = surfaceUv;
#ifndef MESH_PLAIN_DRAW
	surface.localPosition = localPosition;
#endif
#if !defined(MESH_PLAIN_DRAW) || defined(MESH_LIGHTMAP)
	surface.uv1 = surfaceUv1;
#endif
	surface.geometryNormal = normalize(worldNormal);
	surface.viewDirection = readViewDirection();
	if (dot(surface.geometryNormal, surface.viewDirection) < 0.0) {
		surface.geometryNormal = -surface.geometryNormal;
	}
	vec3 tangentNormal = texture(normalMapTexture, uv).xyz * 2.0 - 1.0;
	// 두 채널(BC5) 노멀 맵이면 xy 에서 z 를 되살린다.
	if (emissiveFactor.w > 0.5) {
		tangentNormal.z = sqrt(max(0.0, 1.0 - dot(tangentNormal.xy, tangentNormal.xy)));
	}
	surface.normal = applyTangentNormal(surface.geometryNormal, tangentNormal, worldPosition, uv);
	return surface;
}
";

/// 꼴 없는 그리기의 보는 쪽. (늘 원근, 눈의 자리는 부르는 쪽이 준 것)
pub(crate) const LEGACY_LIT_PLAIN_VIEW_DIRECTION_CHUNK: &str = "vec3 readViewDirection() {
	return normalize(cameraPosition.xyz - worldPosition);
}
";

/// 꼴 없는 그리기의 main 의 앞과 뒤. (전용 셰이더의 main 과 같은 차례이고 사이에 간접광이 든다, 해의 빛은 장면 빛의 해 색 x π 를 CPU 가 곱해 넘긴 것, 알파는 늘 1)
/// - 해의 빛을 셰이더에서 곱하면 확산의 ÷π 와 접혀 반올림이 달라진다.
const LEGACY_LIT_PLAIN_MAIN_HEAD_GLSL: &str = "uniform vec3 sunRadiance;
void main() {
	Surface surface = readSurface();
	float shadowFactor = 1.0;
#ifdef MESH_SHADOW
	if (shadowStrength > 0.001) {
		shadowFactor = mix(1.0, sampleShadowFactor(), shadowStrength);
	}
#endif
	Light sun;
	sun.direction = normalize(-sunDirection);
	sun.color = sunRadiance;
	sun.shadow = shadowFactor;
	vec3 color = evaluateDirect(surface, sun);
#if defined(LIT_FILL_LIGHT) || defined(LIT_POINT_LIGHTS)
	color += readAdditionalLighting(surface, LIT_PI);
#endif
";
const LEGACY_LIT_PLAIN_MAIN_TAIL_GLSL: &str = "	color = color + evaluateIndirect(surface, indirect) + surface.emission;
#ifdef MESH_FOG
	color = mix(color, fogColor, smoothstep(fogRange.x, fogRange.y, distance(cameraPosition.xyz, worldPosition)));
#endif
	fragmentColor = vec4(color, 1.0);
}
";

/// 해 그림자 받기의 머리. (메시 꼴의 거르기 정의를 스킨 모형 꼴 받기 함수의 이름으로 잇는다)
macro_rules! legacy_lit_shadow_head_glsl {
	() => {
		"#ifdef TOON_NO_SHADOW_COMPARE
#define SHADOW_FILTER_PCSS
#endif
#ifndef MESH_SOFT_SHADOW
#define SHADOW_FILTER_HARD
#endif
"
	};
}
macro_rules! legacy_lit_shadow_read_glsl {
	() => {
		"float readShadow() {
	if (shadowEnabled < 0.5 || shadowStrength <= 0.001) {
		return 1.0;
	}
	return mix(1.0, sampleShadowFactor(), shadowStrength);
}
"
	};
}

/// 해 그림자 받기. (칸이 하나인 판, 스킨 모형 꼴과 같은 함수)
pub(crate) const LEGACY_LIT_SHADOW_CHUNK: &str = concat!(legacy_lit_shadow_head_glsl!(), "#define shadowMapTexture shadowTexture\n", skinned_shadow_factor_glsl!(), legacy_lit_shadow_read_glsl!());

/// 바탕빛을 해 그림자 안에서 줄이는 자리. (반구만 받는 것과 환경, 프로브, 라이트맵을 받는 것, 구운 라이트맵은 가림을 이미 담아 줄이지 않는다)
const LEGACY_LIT_SHADOW_ANCHOR: &str = "	lighting.shadow = sun.shadow;\n";
const LEGACY_LIT_SHADOW_GLSL: &str = "	lighting.shadow = sun.shadow;\n	indirectVisibilityScale = 0.6 + 0.4 * sun.shadow;\n";
const LEGACY_LIT_HEMISPHERE_ANCHOR: &str = "	indirect.visibility = visibility;\n";
const LEGACY_LIT_HEMISPHERE_GLSL: &str = "	indirect.visibility = indirectVisibilityScale * visibility;\n";
const LEGACY_LIT_ENVIRONMENT_ANCHOR: &str = "	return readEnvironmentIndirect(surface, hemisphere, visibility, visibility);\n";
const LEGACY_LIT_ENVIRONMENT_GLSL: &str = "	return readEnvironmentIndirect(surface, hemisphere, indirectVisibilityScale * visibility, visibility);\n";

//==============================================================================
/// 캐릭터 칸이 있는 판이나 그림자 꿰뚫음을 받는 해 그림자 글. (원본 LEGACY_LIT_SHADOW_REGION_CHUNK, 장면 칸의 치우침은 칸을 켜지 않은 판과 같은 상수)
//==============================================================================
pub(crate) fn read_legacy_lit_shadow_region_chunk() -> String {
	format!("{}{}{}", legacy_lit_shadow_head_glsl!(), compose_shadow_region_factor_glsl("float sampleShadowFactor()", SKINNED_SHADOW_BIAS_GLSL, "readShadowRegion", ""), legacy_lit_shadow_read_glsl!())
}

//==============================================================================
/// 캐릭터 그림자 칸의 자리와 치우침을 쓰는 줄. (원본 LEGACY_LIT_CHARACTER_SHADOW_BODY_GLSL, 칸 자리와 치우침은 메시 꼴과 같은 셈)
//==============================================================================
pub(crate) fn read_legacy_lit_character_shadow_body() -> String {
	format!("{}{}", LEGACY_LIT_CHARACTER_SHADOW_BODY_ANCHOR, CHARACTER_SHADOW_VERTEX_WRITE_GLSL)
}

//==============================================================================
/// Lit 의 빛 조각을 옛 겉모습의 것으로 바꾸기. (원본 insertLegacyLitLighting, 해 그림자 안의 바탕빛 0.6 배, 반사는 줄이지 않는다)
///
/// # 인자
/// - `lighting_chunk`: Lit 의 빛 조각. (meshshaders.rs 의 read_lit_lighting_chunk)
/// - `is_environment`: 환경이나 프로브나 라이트맵을 받는 조각인지.
/// - `is_lightmap`: 라이트맵을 받는 조각인지.
//==============================================================================
pub(crate) fn insert_legacy_lit_lighting(lighting_chunk: &str, is_environment: bool, is_lightmap: bool) -> String {
	if is_lightmap {
		return String::from(lighting_chunk);
	}
	let scaled_chunk = if is_environment { replace_shader_anchor(lighting_chunk, LEGACY_LIT_ENVIRONMENT_ANCHOR, LEGACY_LIT_ENVIRONMENT_GLSL) } else { replace_shader_anchor(lighting_chunk, LEGACY_LIT_HEMISPHERE_ANCHOR, LEGACY_LIT_HEMISPHERE_GLSL) };
	format!("float indirectVisibilityScale = 1.0;\n{}", replace_shader_anchor(&scaled_chunk, LEGACY_LIT_SHADOW_ANCHOR, LEGACY_LIT_SHADOW_GLSL))
}

//==============================================================================
/// 꼴 없는 그리기의 정점 셰이더 읽기. (원본 readLegacyLitPlainVertex, 정점 머리와 프레임 블록 뒤에 둔다, 라이트맵을 받으면 두 번째 UV 를 넘긴다)
//==============================================================================
pub(crate) fn read_legacy_lit_plain_vertex(is_lightmap: bool) -> String {
	if !is_lightmap {
		return String::from(LEGACY_LIT_PLAIN_VERTEX_CHUNK);
	}
	let output_chunk = replace_shader_anchor(LEGACY_LIT_PLAIN_VERTEX_CHUNK, LEGACY_LIT_PLAIN_UV_OUTPUT_ANCHOR, &format!("{}out vec2 surfaceUv1;\n", LEGACY_LIT_PLAIN_UV_OUTPUT_ANCHOR));
	replace_shader_anchor(&output_chunk, LEGACY_LIT_PLAIN_UV_WRITE_ANCHOR, &format!("{}	surfaceUv1 = vertexUv.zw;\n", LEGACY_LIT_PLAIN_UV_WRITE_ANCHOR))
}

//==============================================================================
/// 꼴 없는 그리기의 main 읽기. (원본 readLegacyLitPlainMain, 환경이나 프로브나 라이트맵을 받으면 그 간접광으로, 전용 셰이더의 변형과 같은 글)
//==============================================================================
pub(crate) fn read_legacy_lit_plain_main(is_environment: bool, is_lightmap: bool) -> String {
	let indirect_glsl = if !is_environment { SKINNED_INDIRECT_ANCHOR } else if is_lightmap { SKINNED_LIGHTMAP_INDIRECT_GLSL } else { SKINNED_ENVIRONMENT_INDIRECT_GLSL };
	format!("{}{}{}", LEGACY_LIT_PLAIN_MAIN_HEAD_GLSL, indirect_glsl, LEGACY_LIT_PLAIN_MAIN_TAIL_GLSL)
}
