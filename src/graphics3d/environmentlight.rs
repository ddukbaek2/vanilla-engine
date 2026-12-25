//==============================================================================
//! 환경광과 환경 반사의 셰이더 조각과 유니폼 블록. (원본 graphics3d/environmentlight.js 와 같은 글)
//! - 환경광 블록(EnvironmentLight)은 구면 조화 함수의 벡터 아홉, 환경의 돌림, 반사의 세기와 밉 수를 담는다. 확산 바탕빛은 텍스처 없이 이 블록만으로 난다. (샘플러를 쓰지 않는다)
//! - 반사는 거칠기마다 거른 큐브맵 하나(environmentReflectionTexture)를 읽는다. 환경 BRDF 는 표 텍스처 대신 근사식이라 샘플러는 하나만 는다.
//! - 여러 번 튕김 보정을 늘 건다. GGX 한 번 튕김만 세면 거친 금속이 빛을 잃는다(거칠기 1 에서 반 남짓만 남는다). 잃은 몫을 바탕빛으로 되돌리면 흰 환경에서 흰 금속과 흰 비금속이 거칠기와 상관없이 환경과 같은 밝기다.
//!   페르난데스 아게라 2019 "A Multiple-Scattering Microfacet Model for Real-Time Image-based Lighting" (JCGT 8-1)
//! - 환경의 빛은 방사 휘도라 화면의 하늘과 같은 단위다. 빛 꼴이 ÷π(energyNormalized)여도 바뀌지 않는다. (하늘과 땅 반구는 해와 같은 단위라 ÷π 를 받는다)
//==============================================================================
use crate::core::glcontext::GlContext;
use crate::core::glstatecache;
use crate::core::graphic::GlBuffer;
use crate::core::shaderprogram::ENVIRONMENT_BLOCK_BINDING;
use crate::graphics3d::lightenvironment::LightEnvironment;
use crate::graphics3d::renderer3d::float_slice_to_bytes;
use std::cell::{Cell, RefCell};

/// 환경광 블록의 실수 수. (vec4 열하나: 확산 벡터 아홉, 돌림, 반사)
const ENVIRONMENT_BLOCK_FLOAT_COUNT: usize = 44;

/// 환경 반사 큐브맵의 텍스처 유닛. (큐브맵만 묶는 유닛이라 2D 샘플러와 겹치지 않는다, 재질의 2D 텍스처는 24 까지 쓴다)
pub(crate) const ENVIRONMENT_REFLECTION_TEXTURE_UNIT: u32 = 25;

/// 환경 반사 큐브맵의 샘플러 이름.
pub(crate) const ENVIRONMENT_REFLECTION_SAMPLER_NAME: &str = "environmentReflectionTexture";

/// 반사 프로브 배열 텍스처의 유닛과 샘플러와 값의 이름. (2D 배열 텍스처만 묶는 유닛, 프로브 둘이 샘플러 하나를 나눠 쓴다)
pub(crate) const REFLECTION_PROBE_TEXTURE_UNIT: u32 = 26;
pub(crate) const REFLECTION_PROBE_SAMPLER_NAME: &str = "reflectionProbeTexture";
pub(crate) const REFLECTION_PROBE_VALUES_NAME: &str = "reflectionProbes[0]";

/// 물체 자리의 라이트 프로브 값 이름. (vec4 아홉, 그리기마다)
pub(crate) const LIGHT_PROBE_VALUES_NAME: &str = "lightProbeIrradiance[0]";

/// 라이트맵과 방향 라이트맵의 유닛과 샘플러와 값의 이름. (아틀라스 안 자리는 그리기마다, 설정은 x RGBM 의 범위(0 이면 실수 텍스처), y 반사가 없을 때 라이트맵을 비추는 세기)
pub(crate) const LIGHTMAP_TEXTURE_UNIT: u32 = 27;
pub(crate) const LIGHTMAP_DIRECTION_TEXTURE_UNIT: u32 = 28;
pub(crate) const LIGHTMAP_SAMPLER_NAME: &str = "lightmapTexture";
pub(crate) const LIGHTMAP_DIRECTION_SAMPLER_NAME: &str = "lightmapDirectionTexture";
pub(crate) const LIGHTMAP_SCALE_OFFSET_NAME: &str = "lightmapScaleOffset";
pub(crate) const LIGHTMAP_SETTINGS_NAME: &str = "lightmapSettings";

/// 블록 버퍼를 쥐는 장면 빛 수의 상한. (넘으면 가장 오래된 것을 지운다)
const BLOCK_BUFFER_MAXIMUM: usize = 16;

/// 환경광 블록과 확산 바탕빛 읽기. (원본 ENVIRONMENT_IRRADIANCE_GLSL, 툰과 Lit 이 같이 쓴다)
/// - environmentOrientation 은 x 가 cos, y 가 sin 이고 월드 방향을 환경 공간으로 돌린다. environmentSettings 는 x 반사의 배(세기 x 노출), y 끝 밉, z 반사 세기다.
macro_rules! environment_irradiance_glsl {
	() => {
		"layout(std140) uniform EnvironmentLight {
	vec4 environmentIrradiance[9];
	vec4 environmentOrientation;
	vec4 environmentSettings;
};
vec3 readEnvironmentDirection(vec3 direction) {
	return vec3(direction.x * environmentOrientation.x - direction.z * environmentOrientation.y, direction.y, direction.x * environmentOrientation.y + direction.z * environmentOrientation.x);
}
vec3 readEnvironmentIrradiance(vec3 normal) {
	vec3 direction = readEnvironmentDirection(normal);
	vec3 irradiance = environmentIrradiance[0].rgb + environmentIrradiance[1].rgb * direction.y + environmentIrradiance[2].rgb * direction.z + environmentIrradiance[3].rgb * direction.x;
	irradiance += environmentIrradiance[4].rgb * (direction.x * direction.y) + environmentIrradiance[5].rgb * (direction.y * direction.z) + environmentIrradiance[6].rgb * (3.0 * direction.z * direction.z - 1.0);
	irradiance += environmentIrradiance[7].rgb * (direction.x * direction.z) + environmentIrradiance[8].rgb * (direction.x * direction.x - direction.y * direction.y);
	return max(irradiance, vec3(0.0));
}
"
	};
}
pub(crate) use environment_irradiance_glsl;

/// 거른 큐브맵 읽기. (거칠기 → 밉은 CubeMapFilter::read_level_roughness 의 거꾸로)
const ENVIRONMENT_REFLECTION_GLSL: &str = "uniform highp samplerCube environmentReflectionTexture;
vec3 readEnvironmentReflection(vec3 direction, float roughness) {
	float blend = clamp((roughness - 0.045) / 0.955, 0.0, 1.0);
	float level = blend * (1.7 - 0.7 * blend) * environmentSettings.y;
	return textureLod(environmentReflectionTexture, readEnvironmentDirection(direction), level).rgb * environmentSettings.x;
}
";

/// 물체 자리의 라이트 프로브. (원본 LIGHT_PROBE_IRRADIANCE_GLSL, 격자에서 섞은 확산 벡터 아홉, 월드 방향 그대로, 첫 벡터의 w 는 반사 세기)
macro_rules! light_probe_irradiance_glsl {
	() => {
		"uniform vec4 lightProbeIrradiance[9];
vec3 readLightProbeIrradiance(vec3 normal) {
	vec3 irradiance = lightProbeIrradiance[0].rgb + lightProbeIrradiance[1].rgb * normal.y + lightProbeIrradiance[2].rgb * normal.z + lightProbeIrradiance[3].rgb * normal.x;
	irradiance += lightProbeIrradiance[4].rgb * (normal.x * normal.y) + lightProbeIrradiance[5].rgb * (normal.y * normal.z) + lightProbeIrradiance[6].rgb * (3.0 * normal.z * normal.z - 1.0);
	irradiance += lightProbeIrradiance[7].rgb * (normal.x * normal.z) + lightProbeIrradiance[8].rgb * (normal.x * normal.x - normal.y * normal.y);
	return max(irradiance, vec3(0.0));
}
"
	};
}
pub(crate) use light_probe_irradiance_glsl;

/// 반사 프로브 읽기. (원본 REFLECTION_PROBE_GLSL, 프로브 하나에 vec4 다섯: 구역의 작은 구석과 1 / 섞는 거리, 큰 구석과 층, 투영 상자의 작은 구석과 투영 여부, 큰 구석과 세기, 찍은 자리와 끝 밉)
/// - 층은 팔면체 판이다. (위가 가운데, 둘레의 한 텍셀은 접힌 자리라 밉마다 안쪽만 쓴다) 밉 사이는 두 번 읽어 섞는다. 거칠기 → 밉은 환경 반사와 같은 셈이다.
/// - 상자 투영(REFLECTION_PROBE_BOX_PROJECTION 정의)은 비친 방향이 투영 상자의 벽에 닿는 자리를 찍은 자리에서 본 방향으로 바꾼다. 화소가 상자 밖이면 닿는 거리를 0 아래로 내리지 않는다.
/// - 섞기는 구역의 끝에서 안쪽으로 짙어지는 몫이다. 뒤의 프로브는 앞의 프로브가 남긴 몫까지만 받고, 둘이 남긴 몫이 환경이다.
const REFLECTION_PROBE_GLSL: &str = "uniform highp sampler2DArray reflectionProbeTexture;
uniform vec4 reflectionProbes[10];
vec3 readReflectionProbeLayer(vec3 direction, float layer, float level, float lastLevel) {
	vec3 octahedron = direction / (abs(direction.x) + abs(direction.y) + abs(direction.z));
	vec2 position = octahedron.xz;
	if (octahedron.y < 0.0) {
		position = (1.0 - abs(octahedron.zx)) * vec2(octahedron.x >= 0.0 ? 1.0 : -1.0, octahedron.z >= 0.0 ? 1.0 : -1.0);
	}
	position = position * 0.5 + 0.5;
	float lowerLevel = floor(level);
	float upperLevel = min(lowerLevel + 1.0, lastLevel);
	vec2 levelSize = float(textureSize(reflectionProbeTexture, 0).x) * exp2(-vec2(lowerLevel, upperLevel));
	vec3 lowerColor = textureLod(reflectionProbeTexture, vec3((position * (levelSize.x - 2.0) + 1.0) / levelSize.x, layer), lowerLevel).rgb;
	vec3 upperColor = textureLod(reflectionProbeTexture, vec3((position * (levelSize.y - 2.0) + 1.0) / levelSize.y, layer), upperLevel).rgb;
	return mix(lowerColor, upperColor, level - lowerLevel);
}
vec3 readReflectionProbe(int offset, vec3 direction, vec3 position, float roughness) {
	vec3 probeDirection = direction;
#ifdef REFLECTION_PROBE_BOX_PROJECTION
	if (reflectionProbes[offset + 2].w > 0.5) {
		vec3 safeDirection = mix(direction, vec3(0.000001), lessThan(abs(direction), vec3(0.000001)));
		vec3 firstPlanes = (reflectionProbes[offset + 2].xyz - position) / safeDirection;
		vec3 secondPlanes = (reflectionProbes[offset + 3].xyz - position) / safeDirection;
		vec3 farPlanes = max(firstPlanes, secondPlanes);
		probeDirection = position + direction * max(min(farPlanes.x, min(farPlanes.y, farPlanes.z)), 0.0) - reflectionProbes[offset + 4].xyz;
	}
#endif
	float blend = clamp((roughness - 0.045) / 0.955, 0.0, 1.0);
	float lastLevel = reflectionProbes[offset + 4].w;
	return readReflectionProbeLayer(probeDirection, reflectionProbes[offset + 1].w, blend * (1.7 - 0.7 * blend) * lastLevel, lastLevel) * reflectionProbes[offset + 3].w;
}
float readReflectionProbeWeight(int offset, vec3 position) {
	vec3 inside = min(position - reflectionProbes[offset].xyz, reflectionProbes[offset + 1].xyz - position);
	return clamp(min(inside.x, min(inside.y, inside.z)) * reflectionProbes[offset].w, 0.0, 1.0);
}
";

/// 라이트맵 읽기의 머리. (원본 LIGHTMAP_HEAD_GLSL, 두 번째 UV 를 아틀라스 안 자리로 옮겨 읽는다, 값은 확산 바탕빛이라 바탕색만 곱하면 된다)
/// - 텍셀은 반 정밀도 실수이거나 RGBM(색 = rgb x 알파 x 범위)이다. 거르기는 두 꼴 모두 GPU 의 쌍선형이다.
macro_rules! lightmap_head_glsl {
	() => {
		"uniform highp sampler2D lightmapTexture;
uniform vec4 lightmapScaleOffset;
uniform vec2 lightmapSettings;
vec3 readLightmapTexel(vec2 uv) {
	vec4 texel = texture(lightmapTexture, uv);
	return lightmapSettings.x > 0.0 ? texel.rgb * (texel.a * lightmapSettings.x) : texel.rgb;
}
"
	};
}
pub(crate) use lightmap_head_glsl;

/// 쌍삼차 읽기. (원본 LIGHTMAP_BICUBIC_GLSL, 삼차 B 스플라인의 열여섯 텍셀을 쌍선형 네 번으로, GPU Gems 2 의 20 장 "Fast Third-Order Texture Filtering" 의 셈)
const LIGHTMAP_BICUBIC_GLSL: &str = "vec3 readLightmapColor(vec2 uv) {
	vec2 lightmapSize = vec2(textureSize(lightmapTexture, 0));
	vec2 texelPosition = uv * lightmapSize - 0.5;
	vec2 cell = floor(texelPosition);
	vec2 blend = texelPosition - cell;
	vec2 inverseBlend = 1.0 - blend;
	vec2 firstWeight = inverseBlend * inverseBlend * inverseBlend / 6.0;
	vec2 secondWeight = (4.0 - 6.0 * blend * blend + 3.0 * blend * blend * blend) / 6.0;
	vec2 lastWeight = blend * blend * blend / 6.0;
	vec2 lowerWeight = firstWeight + secondWeight;
	vec2 upperWeight = 1.0 - lowerWeight;
	vec2 lowerUv = (cell - 0.5 + secondWeight / lowerWeight) / lightmapSize;
	vec2 upperUv = (cell + 1.5 + lastWeight / upperWeight) / lightmapSize;
	vec3 lowerRow = readLightmapTexel(lowerUv) * lowerWeight.x + readLightmapTexel(vec2(upperUv.x, lowerUv.y)) * upperWeight.x;
	vec3 upperRow = readLightmapTexel(vec2(lowerUv.x, upperUv.y)) * lowerWeight.x + readLightmapTexel(upperUv) * upperWeight.x;
	return lowerRow * lowerWeight.y + upperRow * upperWeight.y;
}
";

/// 쌍선형 읽기. (원본 LIGHTMAP_BILINEAR_GLSL)
macro_rules! lightmap_bilinear_glsl {
	() => {
		"vec3 readLightmapColor(vec2 uv) {
	return readLightmapTexel(uv);
}
"
	};
}
pub(crate) use lightmap_bilinear_glsl;

/// 방향 라이트맵. (원본 LIGHTMAP_DIRECTION_GLSL, 텍셀은 빛이 오는 쪽의 평균 벡터다, 방향이 주된 쪽이고 길이가 그쪽에 몰린 몫이다)
/// - 바탕빛을 방향의 일차식(1 + 2 x 노멀 . 벡터)으로 보고, 모형 노멀에서 구운 값을 노멀 맵을 건 노멀의 값으로 옮긴다. 노멀 맵이 없으면 1 배라 구운 값 그대로다.
/// - 여덟 비트의 128 이 정확히 0 이다. (255 로 나눈 값을 127 칸으로 되돌린다)
macro_rules! lightmap_direction_glsl {
	() => {
		"uniform highp sampler2D lightmapDirectionTexture;
vec3 readLightmapIrradiance(vec2 secondUv, vec3 normal, vec3 geometryNormal) {
	vec2 uv = secondUv * lightmapScaleOffset.xy + lightmapScaleOffset.zw;
	vec3 direction = (texture(lightmapDirectionTexture, uv).xyz * 255.0 - 128.0) / 127.0;
	return readLightmapColor(uv) * (max(1.0 + 2.0 * dot(normal, direction), 0.0) / max(1.0 + 2.0 * dot(geometryNormal, direction), 0.5));
}
"
	};
}
pub(crate) use lightmap_direction_glsl;

/// 방향을 읽지 않는 라이트맵. (원본 LIGHTMAP_PLAIN_GLSL)
macro_rules! lightmap_plain_glsl {
	() => {
		"vec3 readLightmapIrradiance(vec2 secondUv, vec3 normal, vec3 geometryNormal) {
	return readLightmapColor(secondUv * lightmapScaleOffset.xy + lightmapScaleOffset.zw);
}
"
	};
}
pub(crate) use lightmap_plain_glsl;

/// 환경 BRDF 와 간접광 합치기. (Lit 모형)
/// - 근사식은 사람 피부 셰이더의 environmentBrdf 와 같은 맞춤(GGX, Smith k = alpha / 2, Schlick, 거칠기 41 x N.V 41 칸의 최소 제곱)이고, 고리와 배열 없이 풀어 적었다. x 는 F0 에 곱할 크기, y 는 치우침이다.
/// - 확산은 금속이 아닌 몫 가운데 반사(여러 번 튕김까지)로 나가지 않은 것이다.
pub(crate) const ENVIRONMENT_INDIRECT_GLSL: &str = "vec2 readEnvironmentBrdf(float roughness, float normalDotView) {
	float r = clamp(roughness, 0.0, 1.0);
	float grazing = 1.0 - normalDotView;
	float grazingSquared = grazing * grazing;
	float fresnelTerm = grazingSquared * grazingSquared * grazing;
	vec2 result = vec2(1.01699, 0.255199) + r * (vec2(-0.462087, -7.48498) + r * (vec2(-4.78649, 49.5645) + r * (vec2(10.9375, -116.779) + r * (vec2(-13.0907, 111.03) + r * vec2(8.23938, -37.5437)))));
	result += normalDotView * (vec2(-0.0482927, -0.647375) + r * (vec2(1.36293, 19.0528) + r * (vec2(8.33234, -127.332) + r * (vec2(-24.4386, 306.515) + r * (vec2(23.2876, -301.688) + r * vec2(-10.5187, 105.404))))));
	result += normalDotView * normalDotView * (vec2(0.0336012, 0.39846) + r * (vec2(-0.970407, -11.7169) + r * (vec2(-3.42552, 78.5122) + r * (vec2(14.9976, -190.809) + r * (vec2(-17.5714, 190.983) + r * vec2(7.66053, -67.8913))))));
	result += fresnelTerm * (vec2(-1.07537, 0.263929) + r * (vec2(2.77434, 20.7049) + r * (vec2(-12.4562, -128.3) + r * (vec2(31.4601, 269.923) + r * (vec2(-31.45, -244.066) + r * vec2(11.1884, 81.3211))))));
	result += fresnelTerm * fresnelTerm * (vec2(0.133159, 0.773071) + r * (vec2(-5.46128, -19.3793) + r * (vec2(30.5112, 86.5221) + r * (vec2(-65.0372, -162.018) + r * (vec2(60.8288, 140.409) + r * vec2(-21.0635, -46.3276))))));
	result += exp(-normalDotView / (0.03 + 0.5 * r * r)) * (vec2(-0.110087, -0.368092) + r * (vec2(3.88285, 1.32691) + r * (vec2(-4.01684, 8.47847) + r * (vec2(-3.5935, -23.211) + r * (vec2(9.59612, 23.5474) + r * vec2(-7.3835, -8.63813))))));
	return max(result, vec2(0.0));
}
Indirect composeEnvironmentIndirect(Surface surface, vec3 irradiance, vec3 radiance, float diffuseVisibility, float specularVisibility) {
	Indirect indirect;
	vec2 brdf = readEnvironmentBrdf(surface.roughness, clamp(dot(surface.normal, surface.viewDirection), 0.0, 1.0));
	float reflectedAmount = min(brdf.x + brdf.y, 1.0);
	vec3 fresnelBase = mix(vec3(0.04) * surface.specularTint, surface.baseColor, surface.metallic);
	vec3 singleScatter = min(fresnelBase * brdf.x + brdf.y, vec3(1.0));
	vec3 averageFresnel = fresnelBase + (vec3(1.0) - fresnelBase) / 21.0;
	vec3 multipleScatter = singleScatter * averageFresnel * (1.0 - reflectedAmount) / (vec3(1.0) - averageFresnel * (1.0 - reflectedAmount));
	vec3 specularShare = singleScatter + multipleScatter;
	indirect.specular = (radiance * singleScatter + irradiance * multipleScatter) * specularVisibility;
	indirect.diffuse = irradiance * ((1.0 - surface.metallic) * (1.0 - clamp(max(specularShare.r, max(specularShare.g, specularShare.b)), 0.0, 1.0)));
	indirect.visibility = diffuseVisibility;
	return indirect;
}
";

//==============================================================================
/// 라이트맵 읽기 조각 짓기. (원본 readLightmapGlsl, readLightmapIrradiance(두 번째 UV, 노멀, 모형 노멀)를 정의한다)
//==============================================================================
pub(crate) fn read_lightmap_glsl(is_directional: bool, is_bicubic: bool) -> String {
	let color_chunk = if is_bicubic { LIGHTMAP_BICUBIC_GLSL } else { lightmap_bilinear_glsl!() };
	let direction_chunk = if is_directional { lightmap_direction_glsl!() } else { lightmap_plain_glsl!() };
	format!("{}{}{}", lightmap_head_glsl!(), color_chunk, direction_chunk)
}

//==============================================================================
/// Lit 의 환경 간접광 조각 짓기. (원본 readEnvironmentIndirectGlsl, 환경광 길과 반사를 고른 만큼만 넣는다, surface_light_glsl 뒤에 둔다)
/// - readEnvironmentIndirect(surface, hemisphere, 확산 가림, 반사 가림)를 정의한다. hemisphere 는 하늘과 땅 반구의 바탕빛이고, 환경광 길이 반구일 때만 읽는다.
/// - 반사를 끄면 반사 방향의 확산 빛으로 대신한다. (품질 낮음, 유니티가 반사를 끄면 바탕빛 색 하나로 대신하는 자리)
//==============================================================================
pub(crate) fn read_environment_indirect_glsl(is_harmonics: bool, is_reflection: bool, probe_features: Option<ProbeFeatures>) -> String {
	if let Some(probe_features) = probe_features {
		return read_probe_indirect_glsl(is_harmonics, is_reflection, probe_features);
	}
	let irradiance = if is_harmonics { "readEnvironmentIrradiance(surface.normal)" } else { "hemisphere" };
	let radiance = if is_reflection { "readEnvironmentReflection(reflection, surface.roughness)" } else { "readEnvironmentIrradiance(reflection) * environmentSettings.z" };
	format!(
		"{}{}{}Indirect readEnvironmentIndirect(Surface surface, vec3 hemisphere, float diffuseVisibility, float specularVisibility) {{
	vec3 reflection = reflect(-surface.viewDirection, surface.normal);
	return composeEnvironmentIndirect(surface, {}, {}, diffuseVisibility, specularVisibility);
}}
",
		environment_irradiance_glsl!(),
		if is_reflection { ENVIRONMENT_REFLECTION_GLSL } else { "" },
		ENVIRONMENT_INDIRECT_GLSL,
		irradiance,
		radiance
	)
}

//==============================================================================
/// 그리기가 받는 프로브와 라이트맵. (원본 probeFeatures)
//==============================================================================
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ProbeFeatures {
	/// 확산 바탕빛을 물체 자리의 라이트 프로브에서 받는지.
	pub(crate) is_light_probe: bool,
	/// 반사 프로브를 비추는지.
	pub(crate) is_reflection_probe: bool,
	/// 반사 프로브 둘과 환경을 화소마다 섞는지.
	pub(crate) is_blending: bool,
	/// 확산 바탕빛을 라이트맵에서 받는지.
	pub(crate) is_lightmap: bool,
	/// 방향 라이트맵도 읽는지.
	pub(crate) is_lightmap_directional: bool,
	/// 라이트맵을 쌍삼차로 읽는지.
	pub(crate) is_lightmap_bicubic: bool,
}

impl ProbeFeatures {
	//==============================================================================
	/// 프로브를 받는 그리기가 환경광 블록도 읽는지. (원본 isProbeEnvironmentBlockUsed, 글과 묶기가 같은 셈을 본다)
	//==============================================================================
	pub(crate) fn is_environment_block_used(&self, is_harmonics: bool, is_reflection: bool) -> bool {
		let is_environment_radiance = !self.is_reflection_probe || self.is_blending;
		let is_baked = self.is_light_probe || self.is_lightmap; // 바탕빛을 환경이 아닌 데서 받는다.
		(is_harmonics && !is_baked) || (is_environment_radiance && (is_reflection || !is_baked))
	}
}

//==============================================================================
/// 프로브를 받는 Lit 의 간접광 조각 짓기. (원본 readEnvironmentIndirectGlsl 의 프로브 갈래)
/// - 라이트맵이면 확산 바탕빛을 라이트맵에서 받는다. 환경 반사가 없으면 그 자리의 라이트맵을 비춘다. (닫힌 방의 물체가 바깥 하늘을 비추지 않는다)
/// - 라이트 프로브면 확산 바탕빛을 물체 자리의 프로브에서 받는다. 반사 프로브를 섞으면 두 프로브가 남긴 몫만 환경에서 받고, 섞지 않으면 프로브 하나만 비춘다.
//==============================================================================
fn read_probe_indirect_glsl(is_harmonics: bool, is_reflection: bool, probe_features: ProbeFeatures) -> String {
	let ProbeFeatures { is_light_probe, is_reflection_probe, is_blending, is_lightmap, .. } = probe_features;
	let is_environment_reflection = is_reflection && (!is_reflection_probe || is_blending);
	let mut glsl = String::new();
	if probe_features.is_environment_block_used(is_harmonics, is_reflection) {
		glsl.push_str(environment_irradiance_glsl!());
		if is_environment_reflection {
			glsl.push_str(ENVIRONMENT_REFLECTION_GLSL);
		}
	}
	if is_lightmap {
		glsl.push_str(&read_lightmap_glsl(probe_features.is_lightmap_directional, probe_features.is_lightmap_bicubic));
	}
	if is_light_probe {
		glsl.push_str(light_probe_irradiance_glsl!());
	}
	if is_reflection_probe {
		glsl.push_str(REFLECTION_PROBE_GLSL);
	}
	let irradiance = if is_lightmap {
		"readLightmapIrradiance(surface.uv1, surface.normal, surface.geometryNormal)"
	}
	else if is_light_probe {
		"readLightProbeIrradiance(surface.normal)"
	}
	else if is_harmonics {
		"readEnvironmentIrradiance(surface.normal)"
	}
	else {
		"hemisphere"
	};
	let environment_radiance = if is_environment_reflection {
		"readEnvironmentReflection(reflection, surface.roughness)"
	}
	else if is_lightmap {
		"readLightmapIrradiance(surface.uv1, surface.normal, surface.geometryNormal) * lightmapSettings.y"
	}
	else if is_light_probe {
		"readLightProbeIrradiance(reflection) * lightProbeIrradiance[0].w"
	}
	else {
		"readEnvironmentIrradiance(reflection) * environmentSettings.z"
	};
	let radiance = if !is_reflection_probe {
		environment_radiance
	}
	else if is_blending {
		"readBlendedReflection(surface, reflection)"
	}
	else {
		"readReflectionProbe(0, reflection, surface.worldPosition, surface.roughness)"
	};
	if is_reflection_probe && is_blending {
		glsl.push_str("vec3 readBlendedReflection(Surface surface, vec3 reflection) {
	float firstWeight = readReflectionProbeWeight(0, surface.worldPosition);
	float secondWeight = min(readReflectionProbeWeight(5, surface.worldPosition), 1.0 - firstWeight);
	float environmentWeight = 1.0 - firstWeight - secondWeight;
	vec3 radiance = vec3(0.0);
	if (firstWeight > 0.0) {
		radiance += readReflectionProbe(0, reflection, surface.worldPosition, surface.roughness) * firstWeight;
	}
	if (secondWeight > 0.0) {
		radiance += readReflectionProbe(5, reflection, surface.worldPosition, surface.roughness) * secondWeight;
	}
	if (environmentWeight > 0.0) {
		radiance += ");
		glsl.push_str(environment_radiance);
		glsl.push_str(" * environmentWeight;
	}
	return radiance;
}
");
	}
	glsl.push_str(ENVIRONMENT_INDIRECT_GLSL);
	if is_lightmap && !is_reflection_probe && !is_environment_reflection {
		// 라이트맵 하나로 바탕빛과 반사를 모두 받는다. (한 번만 읽는다)
		glsl.push_str(&format!(
			"Indirect readEnvironmentIndirect(Surface surface, vec3 hemisphere, float diffuseVisibility, float specularVisibility) {{
	vec3 irradiance = {};
	return composeEnvironmentIndirect(surface, irradiance, irradiance * lightmapSettings.y, diffuseVisibility, specularVisibility);
}}
",
			irradiance
		));
		return glsl;
	}
	glsl.push_str(&format!(
		"Indirect readEnvironmentIndirect(Surface surface, vec3 hemisphere, float diffuseVisibility, float specularVisibility) {{
	vec3 reflection = reflect(-surface.viewDirection, surface.normal);
	return composeEnvironmentIndirect(surface, {}, {}, diffuseVisibility, specularVisibility);
}}
",
		irradiance, radiance
	));
	glsl
}

//==============================================================================
/// 셰이더 글의 한 자리 바꾸기. (원본 replaceShaderAnchor, 자리가 하나가 아니면 멈춘다, 켠 변형만 부르고 글은 엔진의 상수다)
//==============================================================================
pub(crate) fn replace_shader_anchor(source: &str, anchor: &str, text: &str) -> String {
	assert!(source.matches(anchor).count() == 1, "environment shader has no single anchor: {}", anchor);
	source.replacen(anchor, text, 1)
}

//==============================================================================
/// 장면 빛 하나의 블록 버퍼와 올린 판.
//==============================================================================
struct EnvironmentBlockEntry {
	light_environment_id: u32,
	buffer: GlBuffer,
	environment_version: Option<u64>,
	/// 올린 환경맵의 번호. (0 은 환경맵 없이 하늘과 땅 반구를 올린 것)
	environment_map_id: u32,
	map_version: u64,
	light_version: u64,
	hemisphere_scale: f64,
}

//==============================================================================
/// 환경광 블록의 버퍼. (원본 EnvironmentBlockBuffer, 장면 빛마다 버퍼 하나, 값이 바뀌었을 때만 올린다)
/// - 바인딩 자리는 ENVIRONMENT_BLOCK_BINDING 이고 ShaderProgram 이 링크 뒤에 이름으로 묶는다.
//==============================================================================
#[derive(Default)]
pub(crate) struct EnvironmentBlockBuffer {
	/// 오래된 차례의 버퍼.
	entry_list: RefCell<Vec<EnvironmentBlockEntry>>,
	/// 지금 바인딩 자리에 묶은 장면 빛의 번호. (0 이면 모름, forget_binding 이 잊는다)
	bound_light_environment_id: Cell<u32>,
	/// 지금 반사 유닛에 묶은 환경맵의 번호와 판. (None 이면 모름)
	bound_reflection: Cell<Option<(u32, u64)>>,
}

impl EnvironmentBlockBuffer {
	//==============================================================================
	/// 지우기.
	//==============================================================================
	pub(crate) fn destroy(&self, gl: &GlContext) {
		for entry in self.entry_list.borrow_mut().drain(..) {
			unsafe {
				glstatecache::delete_buffer(gl, entry.buffer);
			}
		}
		self.forget_binding();
	}

	//==============================================================================
	/// 묶음 잊기. (프레임 시작과 단계 콜백 뒤, 다른 코드가 같은 자리에 묶었을 수 있다)
	//==============================================================================
	pub(crate) fn forget_binding(&self) {
		self.bound_light_environment_id.set(0);
		self.bound_reflection.set(None);
	}

	//==============================================================================
	/// 장면 빛의 환경광 블록 묶기. (값이 바뀌었으면 먼저 올린다, is_reflection 이면 반사 큐브맵도 묶는다)
	/// - 환경맵이 없는 장면 빛(반사 프로브가 남긴 몫을 받을 때)은 하늘과 땅 반구에 hemisphere_scale(빛 꼴이 ÷π 면 1 / π)을 곱한 것을 환경으로 올린다.
	//==============================================================================
	pub(crate) fn bind(&self, gl: &GlContext, light_environment: &LightEnvironment, is_reflection: bool, hemisphere_scale: f64) {
		let light_environment_id = light_environment.get_id();
		let mut entry_list = self.entry_list.borrow_mut();
		let entry_index = match entry_list.iter().position(|entry| entry.light_environment_id == light_environment_id) {
			Some(entry_index) => {
				entry_index
			}
			None => {
				unsafe {
					if entry_list.len() >= BLOCK_BUFFER_MAXIMUM {
						let oldest_entry = entry_list.remove(0);
						glstatecache::delete_buffer(gl, oldest_entry.buffer);
						self.bound_light_environment_id.set(0);
					}
					let Ok(buffer) = glstatecache::create_buffer(gl) else {
						return;
					};
					glstatecache::bind_buffer(gl, glow::UNIFORM_BUFFER, Some(buffer));
					gl.buffer_data_size(glow::UNIFORM_BUFFER, (ENVIRONMENT_BLOCK_FLOAT_COUNT * 4) as i32, glow::DYNAMIC_DRAW);
					glstatecache::bind_buffer(gl, glow::UNIFORM_BUFFER, None);
					entry_list.push(EnvironmentBlockEntry { light_environment_id, buffer, environment_version: None, environment_map_id: 0, map_version: 0, light_version: 0, hemisphere_scale: 0.0 });
				}
				entry_list.len() - 1
			}
		};
		let entry = &mut entry_list[entry_index];
		let environment_version = Some(light_environment.get_environment_version());
		let environment = light_environment.get_environment_map().and_then(|environment_map| environment_map.get_spherical_harmonics().map(|harmonics| (environment_map, harmonics)));
		let environment_map_id = environment.as_ref().map_or(0, |(environment_map, _)| environment_map.get_id());
		let map_version = environment.as_ref().map_or(0, |(environment_map, _)| environment_map.get_version());
		let is_hemisphere_changed = environment.is_none() && (entry.light_version != light_environment.get_version() || entry.hemisphere_scale != hemisphere_scale);
		if entry.environment_version != environment_version || entry.environment_map_id != environment_map_id || entry.map_version != map_version || is_hemisphere_changed {
			entry.environment_version = environment_version;
			entry.environment_map_id = environment_map_id;
			entry.map_version = map_version;
			entry.light_version = light_environment.get_version();
			entry.hemisphere_scale = hemisphere_scale;
			let mut values = [0f32; ENVIRONMENT_BLOCK_FLOAT_COUNT];
			let mut exposure = 1.0;
			let mut rotation = 0.0f64;
			match environment.as_ref() {
				Some((environment_map, harmonics)) => {
					exposure = light_environment.get_environment_exposure();
					rotation = light_environment.get_environment_rotation();
					values[..36].copy_from_slice(&harmonics.read_irradiance_vectors(exposure));
					values[41] = (environment_map.get_reflection_level_count() - 1) as f32;
				}
				None => {
					for (value, ambient_value) in values.iter_mut().zip(light_environment.read_ambient_irradiance_vectors(hemisphere_scale)) {
						*value = ambient_value as f32;
					}
				}
			}
			values[36] = rotation.cos() as f32;
			values[37] = rotation.sin() as f32;
			values[40] = (light_environment.get_reflection_intensity() * exposure) as f32;
			values[42] = light_environment.get_reflection_intensity() as f32;
			unsafe {
				glstatecache::bind_buffer(gl, glow::UNIFORM_BUFFER, Some(entry.buffer));
				gl.buffer_sub_data_u8_slice(glow::UNIFORM_BUFFER, 0, float_slice_to_bytes(&values));
				glstatecache::bind_buffer(gl, glow::UNIFORM_BUFFER, None);
			}
		}
		if self.bound_light_environment_id.get() != light_environment_id {
			unsafe {
				gl.bind_buffer_base(glow::UNIFORM_BUFFER, ENVIRONMENT_BLOCK_BINDING, Some(entry.buffer));
			}
			self.bound_light_environment_id.set(light_environment_id);
		}
		let Some(environment_map) = light_environment.get_environment_map().filter(|_| is_reflection) else {
			return;
		};
		let reflection_key = Some((environment_map.get_id(), environment_map.get_version()));
		if self.bound_reflection.get() != reflection_key {
			self.bound_reflection.set(reflection_key);
			unsafe {
				let active_texture = glstatecache::get_parameter_i32(gl, glow::ACTIVE_TEXTURE) as u32;
				glstatecache::active_texture(gl, glow::TEXTURE0 + ENVIRONMENT_REFLECTION_TEXTURE_UNIT);
				glstatecache::bind_texture(gl, glow::TEXTURE_CUBE_MAP, environment_map.get_reflection_texture());
				glstatecache::active_texture(gl, active_texture);
			}
		}
	}
}
