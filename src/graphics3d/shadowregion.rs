//==============================================================================
//! 해 그림자 받기의 갈래 셰이더 글. (캐릭터 그림자 칸과 그림자 꿰뚫음, 툰 몸과 메시 꼴 Lit 과 스킨 모형 꼴(SkinnedModelRenderer, HumanSkinRenderer)이 같이 쓴다, 원본 shadowregion.js 와 같은 글)
//! - 두 갈래 가운데 하나라도 켠 몸은 해 그림자 받기 함수(SUN_SHADOW_CHUNK 의 readShadow)를 이 글의 readShadow 로 바꿔 넣는다. 끈 몸의 글은 그대로다.
//!   스킨 모형 꼴은 자기 받기 함수(sampleShadowFactor)를 insert_skinned_shadow_region 이 같은 셈(readShadowRegion)을 부르는 것으로 바꾼다.
//! - 캐릭터 칸(TOON_CHARACTER_SHADOW): 캐릭터만 담는 촘촘한 그림자 칸이 해 그림자와 같은 깊이 텍스처 안에 있다. (ShadowMap::set_character_shadow_enabled, 샘플러가 늘지 않는다)
//!   그 판을 받는 몸은 칸 자리(sceneShadowRegion, characterShadowRegion)로 옮겨 읽는다. 읽는 자리를 칸의 바깥 텍셀 가운데까지로 막아, 거르기가 칸 경계에서 옆 칸의 깊이를 읽지 않는다.
//!   받는 그리기(receives_character_shadow)는 장면 칸과 캐릭터 칸을 모두 읽어 더 어두운 쪽을 쓴다. (겹친 자리가 두 번 어두워지지 않는다)
//!   언리얼 프리미티브의 cast_inset_shadow (<https://dev.epicgames.com/documentation/en-us/unreal-engine/python-api/class/PrimitiveComponent>) 와 같은 자리의 기능이다. "Whether this component should create a per-object shadow that gives higher effective shadow resolution."
//! - 그림자 꿰뚫음(TOON_SHADOW_EXTINCTION): 가린 것을 지난 두께에 따라 그림자가 옅어진다. 받는 몫은 exp(-k x 두께) 이고 k 는 그리기 꼴 shadow_extinction (1 / 월드 거리) 이다.
//!   두께는 받는 면의 깊이(치우침을 걸기 전, 월드 자리에서 다시 셈한다)에서 그림자 판의 깊이를 뺀 월드 거리다. 직교 투영이라 깊이가 거리에 비례한다.
//!   비교를 끈 샘플러로 날 깊이를 읽어 텍셀마다 셈한다. Hard 와 Pcf3x3 은 하드웨어 쌍선형 비교와 같은 무게(2x2, 4x4)를 손으로 걸고, PCSS 는 거르기 표본마다 셈한다.
//!   언리얼 툰 프로필 shadow_extinction_coefficient (<https://dev.epicgames.com/documentation/en-us/unreal-engine/python-api/class/ToonProfileStruct>)
//!   "Defines how deep light will penetrate inside the model for the shadow map occluder distance.", "A value of 1 means that exp(-1)=36% of the energy will remain after 1 meter."
//==============================================================================
use crate::graphics3d::environmentlight::replace_shader_anchor;
use crate::graphics3d::skinshader::{read_skin_shadow_region_glsl, skin_shadow_factor_glsl};
use crate::graphics3d::litshader::{read_skinned_shadow_region_glsl, skinned_shadow_factor_glsl};


//==============================================================================
// 전역 상수 목록.
//==============================================================================
/// 몸 정점 셰이더에서 장면 칸의 치우침을 거는 줄. (글을 concat! 으로 붙이려고 매크로로 둔다)
macro_rules! character_shadow_vertex_body_anchor {
	() => {
		"\tlightSpacePosition.z -= 2.0 * (shadowBias.x + shadowBias.z * shadowSlope) * lightSpacePosition.w;\n"
	};
}

/// 캐릭터 칸의 자리와 치우침을 쓰는 정점 셰이더 줄. (원본 CHARACTER_SHADOW_VERTEX_WRITE_GLSL, 월드 자리는 position, 노멀은 worldNormal)
macro_rules! character_shadow_vertex_write_glsl {
	() => {
		"	// 캐릭터 칸의 자리와 치우침. (장면 칸과 같은 셈을 그 칸의 행렬과 텍셀 크기로)
	vec3 characterLightDirection = normalize(vec3(characterLightViewProjectionMatrix[0][2], characterLightViewProjectionMatrix[1][2], characterLightViewProjectionMatrix[2][2]));
	float characterShadowCosine = clamp(abs(dot(worldNormal, characterLightDirection)), 0.0001, 1.0);
	float characterShadowSlope = min(sqrt(1.0 - characterShadowCosine * characterShadowCosine) / characterShadowCosine, characterShadowBias.w);
	characterLightSpacePosition = characterLightViewProjectionMatrix * vec4(position.xyz + worldNormal * characterShadowBias.y, 1.0);
	characterLightSpacePosition.z -= 2.0 * (characterShadowBias.x + characterShadowBias.z * characterShadowSlope) * characterLightSpacePosition.w;
"
	};
}

/// 칸 하나의 받는 몫 셈. (readShadowRegion, PCSS 갈래는 SHADOW_PCSS_GLSL 의 돌림 잡음과 원판 자리를 쓴다, 원본 SHADOW_REGION_SAMPLE_GLSL)
macro_rules! shadow_region_sample_glsl {
	() => {
		"#ifdef TOON_CHARACTER_SHADOW
// 캐릭터 그림자 칸. (두 칸의 텍스처 안 자리는 xy 옮김, zw 배, 고르기는 x 캐릭터 칸을 받으면 1, y 캐릭터 칸의 텍셀 하나, 거르기 값은 shadowFilterSettings 와 같은 꼴)
in vec4 characterLightSpacePosition;
uniform vec4 sceneShadowRegion;
uniform vec4 characterShadowRegion;
uniform vec2 characterShadowSettings;
uniform vec4 characterShadowFilterSettings;
#endif
#ifdef TOON_SHADOW_EXTINCTION
// 그림자 꿰뚫음. (깊이 1 의 월드 거리 x k, x 장면 칸, y 캐릭터 칸)
uniform vec2 shadowExtinctionScale;
#ifdef TOON_CHARACTER_SHADOW
uniform mat4 characterLightViewProjectionMatrix;
#endif
// 받는 면의 깊이. (치우침을 걸기 전, 0 ~ 1)
float readShadowReceiverDepth(mat4 lightMatrix) {
	return dot(vec4(lightMatrix[0][2], lightMatrix[1][2], lightMatrix[2][2], lightMatrix[3][2]), vec4(worldPosition, 1.0)) * 0.5 + 0.5;
}
#endif
// 칸 안 자리(0 ~ 1)를 그림자 텍스처의 자리로. (칸의 바깥 텍셀 가운데까지로 막아 옆 칸을 읽지 않는다, 칸이 하나인 판은 그대로)
vec2 readShadowRegionCoordinate(vec2 coordinate, vec4 region, float texelSize) {
#ifdef TOON_CHARACTER_SHADOW
	return region.xy + clamp(coordinate, vec2(0.5 * texelSize), vec2(1.0 - 0.5 * texelSize)) * region.zw;
#else
	return coordinate;
#endif
}
#if defined(TOON_NO_SHADOW_COMPARE) || defined(TOON_SHADOW_EXTINCTION)
// 날 깊이 하나의 받는 몫. (가리지 않으면 1, 가리면 꿰뚫음 exp(-k x 두께), 꿰뚫음 갈래가 없으면 0)
float readShadowDepthLight(float depth, float compareDepth, float receiverDepth, float extinctionScale) {
	if (compareDepth <= depth) {
		return 1.0;
	}
#ifdef TOON_SHADOW_EXTINCTION
	return exp(-extinctionScale * max(receiverDepth - depth, 0.0));
#else
	return 0.0;
#endif
}
#endif
// 칸 하나의 받는 몫. (칸 밖이면 1)
float readShadowRegion(vec4 regionPosition, vec4 region, float texelSize, vec4 filterSettings, float receiverDepth, float extinctionScale) {
	vec3 projected = regionPosition.xyz / regionPosition.w * 0.5 + 0.5;
	if (projected.x < 0.0 || projected.x > 1.0 || projected.y < 0.0 || projected.y > 1.0 || projected.z > 1.0) {
		return 1.0;
	}
	float lit = 0.0;
#if defined(TOON_NO_SHADOW_COMPARE)
	// PCSS. (readPercentageCloserSoftShadow 와 같은 세 걸음)
	int sampleCount = int(filterSettings.y);
	float rotation = readShadowRotationNoise(gl_FragCoord.xy) * 6.28318531;
	float searchRadius = clamp(projected.z * filterSettings.z, 1.0, filterSettings.w) * texelSize;
	float blockerDepthSum = 0.0;
	float blockerCount = 0.0;
	for (int sampleIndex = 0; sampleIndex < 32; ++sampleIndex) {
		if (sampleIndex >= sampleCount) {
			break;
		}
		float depth = textureLod(shadowTexture, readShadowRegionCoordinate(projected.xy + readShadowVogelOffset(sampleIndex, sampleCount, rotation) * searchRadius, region, texelSize), 0.0).r;
		if (depth < projected.z) {
			blockerDepthSum += depth;
			blockerCount += 1.0;
		}
	}
	if (blockerCount < 0.5) {
		return 1.0;
	}
	float blockerDepth = blockerDepthSum / blockerCount;
	float filterRadius = clamp((projected.z - blockerDepth) * filterSettings.z, 1.0, filterSettings.w) * texelSize;
	for (int sampleIndex = 0; sampleIndex < 32; ++sampleIndex) {
		if (sampleIndex >= sampleCount) {
			break;
		}
		float depth = textureLod(shadowTexture, readShadowRegionCoordinate(projected.xy + readShadowVogelOffset(sampleIndex, sampleCount, rotation) * filterRadius, region, texelSize), 0.0).r;
		lit += readShadowDepthLight(depth, projected.z, receiverDepth, extinctionScale);
	}
	return lit / float(max(sampleCount, 1));
#elif defined(TOON_SHADOW_EXTINCTION)
	// 날 깊이로 하드웨어 쌍선형 비교와 같은 무게를 건다. (hard 는 2x2, 3x3 PCF 는 쌍선형 비교 아홉을 합친 4x4)
	vec2 texelPosition = projected.xy / texelSize - 0.5;
	vec2 baseTexel = floor(texelPosition);
	vec2 fraction = texelPosition - baseTexel;
	int firstOffset = TOON_USES_SOFT_SHADOW ? -1 : 0;
	int lastOffset = TOON_USES_SOFT_SHADOW ? 2 : 1;
	for (int offsetY = firstOffset; offsetY <= lastOffset; ++offsetY) {
		float weightY = offsetY == firstOffset ? 1.0 - fraction.y : (offsetY == lastOffset ? fraction.y : 1.0);
		for (int offsetX = firstOffset; offsetX <= lastOffset; ++offsetX) {
			float weightX = offsetX == firstOffset ? 1.0 - fraction.x : (offsetX == lastOffset ? fraction.x : 1.0);
			float depth = textureLod(shadowTexture, readShadowRegionCoordinate((baseTexel + vec2(float(offsetX), float(offsetY)) + 0.5) * texelSize, region, texelSize), 0.0).r;
			lit += weightX * weightY * readShadowDepthLight(depth, projected.z, receiverDepth, extinctionScale);
		}
	}
	return TOON_USES_SOFT_SHADOW ? lit / 9.0 : lit;
#else
	if (!TOON_USES_SOFT_SHADOW) {
		return texture(shadowTexture, vec3(readShadowRegionCoordinate(projected.xy, region, texelSize), projected.z));
	}
	for (int offsetY = -1; offsetY <= 1; ++offsetY) {
		for (int offsetX = -1; offsetX <= 1; ++offsetX) {
			lit += textureLod(shadowTexture, vec3(readShadowRegionCoordinate(projected.xy + vec2(float(offsetX), float(offsetY)) * texelSize, region, texelSize), projected.z), 0.0);
		}
	}
	return lit / 9.0;
#endif
}
"
	};
}

/// 몸 정점 셰이더(SOLID_VERTEX_BODY)의 닻과 캐릭터 칸 글. (칸 자리와 치우침을 장면 칸과 같은 셈으로 낸다)
pub(crate) const CHARACTER_SHADOW_VERTEX_HEAD_ANCHOR: &str = "out vec4 lightSpacePosition;\n";
pub(crate) const CHARACTER_SHADOW_VERTEX_HEAD_GLSL: &str = "out vec4 lightSpacePosition;
// 캐릭터 그림자 칸. (빛 보기 투영 행렬, 치우침은 x 깊이, y 노멀 월드 거리, z 기울기 깊이, w 기울기 상한)
uniform mat4 characterLightViewProjectionMatrix;
uniform vec4 characterShadowBias;
out vec4 characterLightSpacePosition;
";
pub(crate) const CHARACTER_SHADOW_VERTEX_BODY_ANCHOR: &str = character_shadow_vertex_body_anchor!();
pub(crate) const CHARACTER_SHADOW_VERTEX_BODY_GLSL: &str = concat!(character_shadow_vertex_body_anchor!(), character_shadow_vertex_write_glsl!());
pub(crate) const CHARACTER_SHADOW_VERTEX_WRITE_GLSL: &str = character_shadow_vertex_write_glsl!();

/// 해 그림자 받기. (SUN_SHADOW_CHUNK 를 대신한다, readShadow)
pub(crate) const SHADOW_REGION_GLSL: &str = concat!(shadow_region_sample_glsl!(), "float readShadow() {
	if (shadowEnabled < 0.5) {
		return 1.0;
	}
	vec4 region = vec4(0.0, 0.0, 1.0, 1.0);
	float receiverDepth = 0.0;
	float extinctionScale = 0.0;
#ifdef TOON_CHARACTER_SHADOW
	region = sceneShadowRegion;
#endif
#ifdef TOON_SHADOW_EXTINCTION
	receiverDepth = readShadowReceiverDepth(lightViewProjectionMatrix);
	extinctionScale = shadowExtinctionScale.x;
#endif
	float lit = readShadowRegion(lightSpacePosition, region, shadowTexelSize, shadowFilterSettings, receiverDepth, extinctionScale);
#ifdef TOON_CHARACTER_SHADOW
	// 캐릭터 칸. (두 칸 가운데 더 어두운 쪽, 겹친 자리가 두 번 어두워지지 않는다)
	if (characterShadowSettings.x > 0.5) {
#ifdef TOON_SHADOW_EXTINCTION
		receiverDepth = readShadowReceiverDepth(characterLightViewProjectionMatrix);
		extinctionScale = shadowExtinctionScale.y;
#endif
		lit = min(lit, readShadowRegion(characterLightSpacePosition, characterShadowRegion, characterShadowSettings.y, characterShadowFilterSettings, receiverDepth, extinctionScale));
	}
#endif
	return mix(1.0, lit, shadowStrength);
}
");

/// 스킨 모형 꼴이 바꾸는 자리. (정점은 빛 자리를 쓴 줄 뒤, 조각은 비교 샘플러 선언, 원본 SKINNED_LIGHT_SPACE_ANCHOR, SKINNED_SHADOW_SAMPLER_ANCHOR)
const SKINNED_LIGHT_SPACE_ANCHOR: &str = "\tlightSpacePosition = lightViewProjectionMatrix * skinnedPosition;\n";
const SKINNED_SHADOW_SAMPLER_ANCHOR: &str = "uniform highp sampler2DShadow shadowMapTexture;\n";

/// 스킨 모형 꼴의 이름을 칸 셈의 이름으로 잇는 정의. (거르기 갈래는 SHADOW_FILTER_HARD, SHADOW_FILTER_PCSS 다, 원본 SKINNED_SHADOW_REGION_HEAD_GLSL)
const SKINNED_SHADOW_REGION_HEAD_GLSL: &str = "#define shadowTexture shadowMapTexture
#ifdef SHADOW_FILTER_PCSS
#define TOON_NO_SHADOW_COMPARE
#endif
#ifdef SHADOW_FILTER_HARD
#define TOON_USES_SOFT_SHADOW false
#else
#define TOON_USES_SOFT_SHADOW true
#endif
#ifdef TOON_SHADOW_EXTINCTION
uniform mat4 lightViewProjectionMatrix;
#endif
";


//==============================================================================
/// 스킨 모형 꼴의 조각 셰이더가 갖춘 받기 함수와 그것을 대신할 글. (엔진 셰이더 "vanilla/lit" 과 "vanilla/skin" 이 하나씩, 원본 registerSkinnedShadowRegion 이 담는 칸)
//==============================================================================
#[derive(Clone, Copy)]
pub(crate) struct SkinnedShadowRegion {
	/// 셰이더에 든 받기 함수의 글.
	shadow_factor_glsl: &'static str,
	/// 칸이나 꿰뚫음을 받을 때 대신할 글을 짓는 함수. (compose_skinned_shadow_region_glsl)
	read_region_glsl: fn() -> String,
}

//==============================================================================
/// 조각 소스가 갖춘 받기 함수 찾기. (원본 findSkinnedShadowRegion, 엔진 셰이더의 글을 그대로 가진 소스만, 게임이 바꾼 소스는 None)
//==============================================================================
pub(crate) fn find_skinned_shadow_region(fragment_shader_source: &str) -> Option<SkinnedShadowRegion> {
	let region_list = [
		SkinnedShadowRegion { shadow_factor_glsl: skinned_shadow_factor_glsl!(), read_region_glsl: read_skinned_shadow_region_glsl },
		SkinnedShadowRegion { shadow_factor_glsl: skin_shadow_factor_glsl!(), read_region_glsl: read_skin_shadow_region_glsl },
	];
	region_list.into_iter().find(|region| fragment_shader_source.contains(region.shadow_factor_glsl) && fragment_shader_source.contains(SKINNED_SHADOW_SAMPLER_ANCHOR))
}

//==============================================================================
/// 스킨 모형 꼴의 해 그림자 받기 글. (원본 composeSkinnedShadowRegionGlsl, sampleShadowFactor 를 대신한다, 장면 칸과 캐릭터 칸 가운데 더 어두운 쪽)
/// - 장면 칸의 치우침은 칸을 켜지 않은 판의 것(bias_glsl)이라 그림자가 같은 자리에 진다. 캐릭터 칸의 치우침은 메시 꼴과 같다. (정점 셰이더가 텍셀 크기와 기울기로 건다)
///
/// # 인자
/// - `signature`: 받기 함수의 머리. (바꿀 함수와 같은 이름과 인자)
/// - `bias_glsl`: 장면 칸의 치우침 줄. (float bias 를 정한다, 0 ~ 1 깊이)
/// - `region_function_name`: 칸 하나의 받는 몫 함수 이름. (readShadowRegion 이나 region_function_glsl 이 정한 것)
/// - `region_function_glsl`: 그 함수의 글. (readShadowRegion 이면 빈 글)
//==============================================================================
pub(crate) fn compose_skinned_shadow_region_glsl(signature: &str, bias_glsl: &str, region_function_name: &str, region_function_glsl: &str) -> String {
	format!("{}{}", SKINNED_SHADOW_REGION_HEAD_GLSL, compose_shadow_region_factor_glsl(signature, bias_glsl, region_function_name, region_function_glsl))
}

//==============================================================================
/// 장면 칸의 치우침이 상수인 해 그림자 받기 글. (원본 composeShadowRegionFactorGlsl, compose_skinned_shadow_region_glsl 에서 이름 잇기를 뺀 것, 공통 이름을 쓰는 메시 꼴의 옛 겉모습 Lit 도 쓴다)
/// - 거르기 갈래는 SHADOW_FILTER_HARD, SHADOW_FILTER_PCSS 이고 칸 셈의 정의(TOON_NO_SHADOW_COMPARE, TOON_USES_SOFT_SHADOW)는 부르는 쪽이 앞에 둔다.
///
/// # 인자
/// - `signature`: 받기 함수의 머리.
/// - `bias_glsl`: 장면 칸의 치우침 줄. (float bias 를 정한다, 0 ~ 1 깊이)
/// - `region_function_name`: 칸 하나의 받는 몫 함수 이름.
/// - `region_function_glsl`: 그 함수의 글. (readShadowRegion 이면 빈 글)
//==============================================================================
pub(crate) fn compose_shadow_region_factor_glsl(signature: &str, bias_glsl: &str, region_function_name: &str, region_function_glsl: &str) -> String {
	let factor_glsl = "@SIGNATURE@ {
	vec4 region = vec4(0.0, 0.0, 1.0, 1.0);
	vec4 filterSettings = vec4(0.0);
	float receiverDepth = 0.0;
	float extinctionScale = 0.0;
#ifdef TOON_CHARACTER_SHADOW
	region = sceneShadowRegion;
#endif
#ifdef SHADOW_FILTER_PCSS
	filterSettings = shadowFilterSettings;
#endif
#ifdef TOON_SHADOW_EXTINCTION
	receiverDepth = readShadowReceiverDepth(lightViewProjectionMatrix);
	extinctionScale = shadowExtinctionScale.x;
#endif
@BIAS@	float lit = 1.0;
	if (lightSpacePosition.z <= lightSpacePosition.w) {
		lit = @REGION@(vec4(lightSpacePosition.xy, lightSpacePosition.z - 2.0 * bias * lightSpacePosition.w, lightSpacePosition.w), region, shadowTexelSize, filterSettings, receiverDepth, extinctionScale);
	}
#ifdef TOON_CHARACTER_SHADOW
	// 캐릭터 칸. (두 칸 가운데 더 어두운 쪽, 겹친 자리가 두 번 어두워지지 않는다)
	if (characterShadowSettings.x > 0.5) {
#ifdef TOON_SHADOW_EXTINCTION
		receiverDepth = readShadowReceiverDepth(characterLightViewProjectionMatrix);
		extinctionScale = shadowExtinctionScale.y;
#endif
		lit = min(lit, @REGION@(characterLightSpacePosition, characterShadowRegion, characterShadowSettings.y, characterShadowFilterSettings, receiverDepth, extinctionScale));
	}
#endif
	return lit;
}
".replace("@SIGNATURE@", signature).replace("@BIAS@", bias_glsl).replace("@REGION@", region_function_name);
	format!("{}{}{}", shadow_region_sample_glsl!(), region_function_glsl, factor_glsl)
}

//==============================================================================
/// 스킨 모형 꼴의 정점 셰이더가 캐릭터 칸을 받을 수 있는지. (원본 isSkinnedCharacterShadowSupported, 엔진 정점 셰이더의 빛 자리를 그대로 가진 소스)
//==============================================================================
pub(crate) fn is_skinned_character_shadow_supported(vertex_shader_source: &str) -> bool {
	vertex_shader_source.contains(CHARACTER_SHADOW_VERTEX_HEAD_ANCHOR) && vertex_shader_source.contains(SKINNED_LIGHT_SPACE_ANCHOR)
}

//==============================================================================
/// 스킨 모형 꼴의 정점 셰이더에 캐릭터 칸의 자리와 치우침 넣기. (원본 insertSkinnedCharacterShadow, is_skinned_character_shadow_supported 가 참인 소스)
//==============================================================================
pub(crate) fn insert_skinned_character_shadow(vertex_shader_source: &str) -> String {
	let source = replace_shader_anchor(vertex_shader_source, CHARACTER_SHADOW_VERTEX_HEAD_ANCHOR, CHARACTER_SHADOW_VERTEX_HEAD_GLSL);
	replace_shader_anchor(&source, SKINNED_LIGHT_SPACE_ANCHOR, &format!("{}\tvec3 position = skinnedPosition.xyz;\n{}", SKINNED_LIGHT_SPACE_ANCHOR, CHARACTER_SHADOW_VERTEX_WRITE_GLSL))
}

//==============================================================================
/// 스킨 모형 꼴의 조각 셰이더의 받기 함수를 칸을 읽는 것으로 바꾸기. (원본 insertSkinnedShadowRegion, 그림자 꿰뚫음을 켜면 비교 샘플러 선언도 날 깊이 샘플러로)
//==============================================================================
pub(crate) fn insert_skinned_shadow_region(fragment_shader_source: &str, region: &SkinnedShadowRegion, is_shadow_extinction: bool) -> String {
	let source = replace_shader_anchor(fragment_shader_source, region.shadow_factor_glsl, &(region.read_region_glsl)());
	if is_shadow_extinction { replace_shader_anchor(&source, SKINNED_SHADOW_SAMPLER_ANCHOR, "uniform highp sampler2D shadowMapTexture;\n") } else { source }
}

//==============================================================================
/// 칸 하나를 텍스처 전체로 읽는 셰이더에 줄 빛 행렬. (원본 readRegionLightElements, 판의 칸 자리로 옮긴 행렬, 칸을 모르는 대체 소스가 장면 칸을 바르게 읽게)
/// - 칸 밖의 자리는 옆 칸을 읽을 수 있다. (셰이더의 밖 판정은 텍스처 전체의 0 ~ 1 이다)
///
/// # 인자
/// - `light_view_projection_elements`: 빛 행렬 원소. (열 우선 4x4)
/// - `region`: 칸 자리. (ShadowTarget::read_shadow_regions 의 장면 칸)
//==============================================================================
pub(crate) fn read_region_light_elements(light_view_projection_elements: &[f32; 16], region: [f64; 4]) -> [f32; 16] {
	let mut elements = *light_view_projection_elements;
	for column in 0..4 {
		let weight = elements[column * 4 + 3] as f64;
		elements[column * 4] = (elements[column * 4] as f64 * region[2] + weight * (2.0 * region[0] + region[2] - 1.0)) as f32;
		elements[column * 4 + 1] = (elements[column * 4 + 1] as f64 * region[3] + weight * (2.0 * region[1] + region[3] - 1.0)) as f32;
	}
	elements
}
