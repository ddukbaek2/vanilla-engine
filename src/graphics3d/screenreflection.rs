//! 화면 공간 반사. (원본 screenreflection.js, PostProcessStack::set_screen_reflection 의 속, 셰이더와 선 번호마다의 반사 표와 판을 쥔다, 게임은 PostProcessStack 과 그리기 꼴로만 쓴다)
//! - 광선 걷기는 McGuire, Mara 2014 "Efficient GPU Screen-Space Ray Tracing"(JCGT 3(4), https://jcgt.org/published/0003/04/04/) 의 꼴이다. 보기 공간의 광선을 화면의 선분으로 내려 화소 걸음으로 걷고, 자리 / w 와 1 / w 를 화면에서 곧게 섞어 깊이를 되찾는다.
//! - 섞는 자리는 유니티 URP 의 화면 공간 반사 기능에서 불투명 뒤에 그리는 길(afterOpaque)과 같다. 몸이 이미 더한 환경 반사를 지우고 그 자리에 놓는다. 섞는 길은 둘이다.
//!   덮기: 씬 x (1 - 덮는 몫) + 비친 색 x 반사율. 세기를 준 그리기와 알파를 나르는 후처리가 쓴다. (URP 의 afterOpaque 와 같은 SrcAlpha, OneMinusSrcAlpha 섞기)
//!   바꾸기: 씬 - 환경 반사 + 비친 색 x 반사율. 재질의 금속과 거칠기로 반사하는 LitMaterial 이 쓴다. 몸이 화소마다 환경 반사의 몫을 씬 판의 알파에 적어 두고(meshshaders.rs 의 reflectionShare), 섞기가 그 몫을 지운 뒤 알파를 1 로 돌린다.
//!   포워드에는 재질의 반사만 따로 둔 판이 없어 그 몫을 알파로 나른다. (URP 와 HDRP 의 보통 길은 앞 프레임의 색으로 몸 앞에 미리 비춰 두고 몸이 환경 반사 대신 읽는다, 앞 프레임의 색과 움직임 벡터가 있어야 한다)
//! - 거칠기, 금속, 스페큘러 텍스처가 있는 재질은 화소마다 반사가 다르다. 그런 것이 있는 프레임만 선의 판이 재질 판(정면 반사율과 거칠기)을 색 판 하나 더로 같이 그리고, 패스들은 표 대신 그 판을 읽는 갈래로 바뀐다.
//!   디퍼드의 재질 판(HDRP 의 노멀과 거칠기 판, 언리얼의 GBuffer)에서 반사에 드는 것만 둔 꼴이다. 텍스처가 없는 장면은 판도 셰이더도 그대로다.
//! - 셰이더 글과 셈은 원본과 글자까지 같다. (시험이 견준다)
use crate::base::matrix4::Matrix4;
use crate::core::fullscreenpass::FullscreenPass;
use crate::core::glcontext::GlContext;
use crate::core::gluniform::GlUniformF64;
use crate::core::graphic::GlTexture;
use crate::core::reachableprogram::ReachablePrograms;
use crate::core::graphicsdevice::{BlitDescriptor, MipmapFilter, RenderTargetAttachment, RenderTargetDescriptor, SamplerDescriptor, TextureData, TextureDescriptor, TextureFormat, TextureRegion, TextureUsage, WrapMode};
use crate::graphics3d::lightbakescene::LightBakeModel;
use crate::graphics3d::rendertarget::RenderTarget;
use crate::graphics3d::screenoutline::{read_reflector_textures, LineTarget, ReflectorTextures, SCREEN_OUTLINE_MAXIMUM_LINE_ID};
use crate::graphics3d::toon::toonrenderer::ToonDrawOptions;
use crate::graphics3d::{read_framebuffer_binding, GlFramebuffer};

/// 걸음 수의 범위. (원본 SCREEN_REFLECTION_MINIMUM_STEPS, SCREEN_REFLECTION_MAXIMUM_STEPS, 품질 항목 ScreenSpaceReflectionStepCount 와 같다)
const SCREEN_REFLECTION_MINIMUM_STEPS: i32 = 1;
const SCREEN_REFLECTION_MAXIMUM_STEPS: i32 = 256;
/// 판 해상도 배율의 범위. (품질 항목 ScreenSpaceReflectionResolutionScale 과 같다)
const SCREEN_REFLECTION_MINIMUM_RESOLUTION_SCALE: f64 = 0.25;
const SCREEN_REFLECTION_MAXIMUM_RESOLUTION_SCALE: f64 = 1.0;
/// 툰 계단 수의 위 끝. (0 이면 끊지 않는다)
const SCREEN_REFLECTION_MAXIMUM_QUANTIZE_STEPS: i32 = 256;
/// 반사 표의 크기. (선 번호 하나에 두 텍셀, 한 줄에 128 번호씩 128 줄)
const REFLECTOR_TABLE_LINE_WIDTH: usize = 128;
const REFLECTOR_TABLE_WIDTH: usize = REFLECTOR_TABLE_LINE_WIDTH * 2;
const REFLECTOR_TABLE_HEIGHT: usize = 128;
/// 반사 표 한 줄의 바이트 수.
const REFLECTOR_TABLE_ROW_BYTE_COUNT: usize = REFLECTOR_TABLE_WIDTH * 4;
/// 번호 하나의 바이트 수.
const REFLECTOR_BYTE_COUNT: usize = 8;
/// 흐린 씬 판을 쓰는 거칠기의 아래 끝. (0 ~ 255, 이보다 매끈하면 비친 그림이 한 화소보다 퍼지지 않는다, Lit 셰이더의 거칠기 아래 끝 0.045)
const REFLECTOR_SHARP_ROUGHNESS: u8 = 12;
/// 흐린 씬 판의 밉 단 수의 위 끝.
const BLUR_MAXIMUM_LEVEL_COUNT: i32 = 7;
/// 비금속의 정면 반사율. (Lit 셰이더의 값)
const DIELECTRIC_REFLECTANCE: f64 = 0.04;
/// 반사 꼴이 재질 판을 읽는 정도. (원본 REFLECTOR_TEXTURE_MODE_NONE, 표의 넷째 칸에 적는다, 표의 값만)
const REFLECTOR_TEXTURE_MODE_NONE: f64 = 0.0;
/// 거칠기만 재질 판에서. (원본 REFLECTOR_TEXTURE_MODE_ROUGHNESS)
const REFLECTOR_TEXTURE_MODE_ROUGHNESS: f64 = 0.5;
/// 반사율과 거칠기를 모두 재질 판에서. (원본 REFLECTOR_TEXTURE_MODE_ALL)
const REFLECTOR_TEXTURE_MODE_ALL: f64 = 1.0;
/// 판을 덮어쓰기 앞에 비울 값.
const ZERO_CLEAR_FLOAT_VALUE: [f32; 4] = [0.0; 4];
const ZERO_CLEAR_INTEGER_VALUE: [u32; 4] = [0; 4];

/// 패스들의 공용 머리. (원본 SCREEN_REFLECTION_COMMON_CHUNK, 선의 판의 노멀과 선 번호, 깊이, 반사 표를 읽는다)
/// - 노멀은 8 비트 팔면체라 축에 나란한 면의 0 이 0.004 로 읽힌다. 양자화 한 칸보다 작은 성분은 0 으로 본다. (평평한 바닥과 벽의 반사가 기울지 않는다)
/// - projectionDepth 는 투영 행렬에서 깊이와 w 를 내는 네 수다. (clip.z = x * z + y, clip.w = z * z + w, 원근과 직교를 함께 받는다)
/// - pixelScale 은 w 가 1 인 곳에서 선의 판 화소 하나의 월드 길이다.
macro_rules! screen_reflection_common_chunk {
	() => {
		"#version 300 es
precision highp float;
precision highp int;
uniform highp sampler2D lineTexture;
uniform highp sampler2D depthTexture;
uniform highp sampler2D reflectorTexture;
uniform mat4 inverseProjectionMatrix;
uniform mat3 viewRotation;
uniform vec4 projectionDepth;
uniform vec2 sourceSize;
uniform vec2 sourceScale;
uniform float pixelScale;
struct Reflector {
	vec3 reflectance;
	float roughness;
	float coverage;
	float grazing;
	bool isExchanged;
};
int readLineId(vec4 line) {
	return int(line.b * 255.0 + 0.5) + (int(line.a * 255.0 + 0.5) & 63) * 256;
}
Reflector readReflector(int id) {
	ivec2 texel = ivec2((id % 128) * 2, id / 128);
	vec4 first = texelFetch(reflectorTexture, texel, 0);
	vec4 second = texelFetch(reflectorTexture, texel + ivec2(1, 0), 0);
	return Reflector(first.rgb, first.a, second.r, second.g, second.b > 0.5);
}
bool isReflecting(Reflector reflector) {
	return max(reflector.coverage, reflector.grazing) > 0.0;
}
vec3 readViewPosition(ivec2 pixel, float depth) {
	vec2 point = (vec2(pixel) + 0.5) / sourceSize;
	vec4 position = inverseProjectionMatrix * vec4(point * 2.0 - 1.0, depth * 2.0 - 1.0, 1.0);
	return position.xyz / position.w;
}
vec3 readViewNormal(vec2 encoded) {
	vec2 folded = encoded * 2.0 - 1.0;
	folded *= step(vec2(0.0045), abs(folded));
	vec3 normal = vec3(folded.x, 1.0 - abs(folded.x) - abs(folded.y), folded.y);
	float fold = max(-normal.y, 0.0);
	normal.x += normal.x >= 0.0 ? -fold : fold;
	normal.z += normal.z >= 0.0 ? -fold : fold;
	return normalize(viewRotation * normal);
}
vec3 readViewDirection(vec3 position) {
	return abs(projectionDepth.z) > 0.5 ? normalize(position) : vec3(0.0, 0.0, -1.0);
}
float readPixelLength(float viewDepth) {
	return (projectionDepth.z * viewDepth + projectionDepth.w) * pixelScale;
}
ivec2 readSourcePixel(ivec2 cell) {
	return min(ivec2(floor(vec2(cell) * sourceScale + 0.5)), ivec2(sourceSize) - 1);
}
"
	};
}

/// 광선의 공용 셈. (원본 SCREEN_REFLECTION_RAY_CHUNK, 광선 걷기와 되찾기가 같이 쓴다)
/// - 광선은 구조체가 아니라 행렬(mat4)로 나른다. 열은 (자리, 닿는 몫), (방향, 화소 수), (첫 화소, 화소 차), (1 / w 의 앞뒤, 깊이 / w 의 앞뒤)다.
///   아드레노(갤럭시 Z 폴드3 의 Adreno 660, 크롬 159)는 조각 셰이더의 구조체를 highp 여도 16 비트 실수로 담아 자리와 깊이가 뭉개진다. 벡터와 행렬은 32 비트 그대로다. (Reflector 는 8 비트 표의 0 ~ 1 값뿐이라 구조체로 둔다)
/// - 광선은 클립 공간의 여섯 면 가운데 가까운 면과 화면의 네 변에서 먼저 자른다. 클립 공간의 선분은 곧아서 나누기 없이 자르고, 0 ~ 1 로 나눈 값을 화면 끝과 견주지 않아 GPU 의 나눗셈 오차가 끼지 않는다.
/// - 넘은 자리는 두 화소의 깊이 차로 한 화소 안까지 나눈다. 두 화소가 이어진 면이 아니면(윤곽) 넘은 쪽 화소의 가운데를 읽는다. (뒤의 색이 섞이지 않는다)
/// - 면을 넘은 깊이가 두께보다 크면 그 뒤로 지나간 것이라 맞지 않은 것으로 보고 계속 간다. 한 화소 안에서 광선과 그 면이 움직이는 깊이만큼은 봐주고, 그것을 넘으면 두께 끝까지 옅어진다. (둥근 물체의 가려진 밑에 닿는 광선이 톱니를 내지 않는다) 면의 뒤쪽에 맞은 것도 화면에 없는 면이라 버린다.
/// - 거칠기는 비친 그림을 흐린다. 맞은 거리 x 거칠기 제곱을 반지름으로 보고 그 넓이의 밉을 읽는다. (닿은 곳은 또렷하고 멀수록 흐리다, 반사 로브의 폭으로 본 어림이다)
/// - 맞은 자리의 색은 이웃 화소와 이어 읽고, 멀티샘플을 푼 씬의 윤곽 화소에는 두 면의 색이 섞여 있다. 그래서 광선이 맞은 면의 첫 화소면(앞 화소의 선 번호가 다르면) 한 화소 안쪽의 색을 읽는다. (물체가 바닥에 닿는 선에서 바닥의 색이 도로 비치지 않는다)
macro_rules! screen_reflection_ray_chunk {
	() => {
		"
uniform highp sampler2D sceneTexture;
uniform highp sampler2D blurTexture;
uniform vec4 sceneRect;
uniform mat4 projectionMatrix;
uniform float thickness;
uniform float maximumDistance;
uniform float edgeScale;
uniform float blurScale;
float clipRange(float range, float start, float delta) {
	return delta < 0.0 ? min(range, max(start, 0.0) / -delta) : range;
}
float readSceneDepth(float depth) {
	float clipDepth = depth * 2.0 - 1.0;
	return (projectionDepth.y - clipDepth * projectionDepth.w) / (clipDepth * projectionDepth.z - projectionDepth.x);
}
float readRayDepth(mat4 ray, float offset) {
	float ratio = offset / ray[1].w;
	return mix(ray[3].z, ray[3].w, ratio) / mix(ray[3].x, ray[3].y, ratio);
}
float readRayRatio(mat4 ray, float offset) {
	float ratio = offset / ray[1].w;
	return ratio * ray[3].y / mix(ray[3].x, ray[3].y, ratio);
}
ivec2 readRayPixel(mat4 ray, float offset) {
	return clamp(ivec2(floor(ray[2].xy + ray[2].zw * (offset / ray[1].w))), ivec2(0), ivec2(sourceSize) - 1);
}
float readGap(mat4 ray, float offset) {
	float depth = texelFetch(depthTexture, readRayPixel(ray, offset), 0).r;
	float rayDepth = readRayDepth(ray, offset);
	return depth < 1.0 ? readSceneDepth(depth) - rayDepth - readPixelLength(rayDepth) * 0.05 : -1.0e9;
}
bool createRay(ivec2 pixel, float depth, vec4 line, out mat4 ray) {
	vec3 position = readViewPosition(pixel, depth);
	vec3 normal = readViewNormal(line.rg);
	vec3 direction = reflect(readViewDirection(position), normal);
	if (dot(direction, normal) <= 0.0) {
		return false;
	}
	vec4 startClip = projectionMatrix * vec4(position, 1.0);
	vec4 rangeClip = projectionMatrix * vec4(direction * maximumDistance, 0.0);
	float range = clipRange(1.0, startClip.w + startClip.z, rangeClip.w + rangeClip.z);
	range = clipRange(range, startClip.w + startClip.x, rangeClip.w + rangeClip.x);
	range = clipRange(range, startClip.w - startClip.x, rangeClip.w - rangeClip.x);
	range = clipRange(range, startClip.w + startClip.y, rangeClip.w + rangeClip.y);
	range = clipRange(range, startClip.w - startClip.y, rangeClip.w - rangeClip.y);
	vec4 endClip = startClip + rangeClip * range;
	if (endClip.w <= 0.0) {
		return false;
	}
	vec2 startPixel = vec2(pixel) + 0.5;
	vec2 inverseW = 1.0 / vec2(startClip.w, endClip.w);
	vec2 pixelDelta = (endClip.xy * inverseW.y * 0.5 + 0.5) * sourceSize - startPixel;
	vec2 depthOverW = vec2(position.z, position.z + direction.z * maximumDistance * range) * inverseW;
	float pixelCount = max(abs(pixelDelta.x), abs(pixelDelta.y));
	ray = mat4(vec4(position, range), vec4(direction, pixelCount), vec4(startPixel, pixelDelta), vec4(inverseW, depthOverW));
	return floor(pixelCount) >= 1.0;
}
bool readHit(mat4 ray, float lower, float upper, float upperGap, out float hitOffset, out float confidence) {
	vec3 upperPosition = ray[0].xyz + ray[1].xyz * (maximumDistance * ray[0].w * readRayRatio(ray, upper));
	vec3 upperNormal = readViewNormal(texelFetch(lineTexture, readRayPixel(ray, upper), 0).rg);
	float facing = max(abs(dot(upperNormal, readViewDirection(upperPosition))), 0.2);
	float planeStep = readPixelLength(upperPosition.z) * sqrt(max(1.0 - facing * facing, 0.0)) / facing;
	float rayStep = abs(upperPosition.z - readRayDepth(ray, lower));
	float lowerGap = min(readGap(ray, lower), 0.0);
	float gapStep = upperGap - lowerGap;
	bool isContinuous = gapStep <= 2.0 * (rayStep + planeStep);
	float excess = isContinuous ? 0.0 : upperGap - rayStep;
	hitOffset = isContinuous ? lower + (upper - lower) * clamp(-lowerGap / gapStep, 0.0, 1.0) : upper;
	confidence = excess > 0.0 ? 1.0 - smoothstep(0.0, 1.0, excess / thickness) : 1.0;
	return excess < max(thickness, 0.00001) && dot(upperNormal, ray[1].xyz) < 0.05;
}
int readRayLineId(mat4 ray, float offset) {
	return readLineId(texelFetch(lineTexture, readRayPixel(ray, offset), 0));
}
vec4 readHitColor(mat4 ray, float roughness, float hitOffset, float hitConfidence) {
	float hitDistance = maximumDistance * ray[0].w * readRayRatio(ray, hitOffset);
	vec2 hitCoordinate = (ray[2].xy + ray[2].zw * (hitOffset / ray[1].w)) / sourceSize;
	float confidence = hitConfidence;
	confidence *= 1.0 - smoothstep(0.5, 1.0, hitDistance / maximumDistance);
	if (edgeScale > 0.0) {
		vec2 edge = smoothstep(vec2(0.0), vec2(1.0), min(hitCoordinate, 1.0 - hitCoordinate) * edgeScale);
		confidence *= edge.x * edge.y;
	}
	float upper = ceil(hitOffset);
	int upperId = readRayLineId(ray, upper);
	float colorOffset = hitOffset;
	if (readRayLineId(ray, upper - 1.0) != upperId) {
		colorOffset = readRayLineId(ray, upper + 1.0) == upperId ? upper + 1.0 : upper;
	}
	else if (readRayLineId(ray, upper - 2.0) != upperId) {
		colorOffset = upper;
	}
	hitCoordinate = (ray[2].xy + ray[2].zw * (min(colorOffset, ray[1].w) / ray[1].w)) / sourceSize;
	vec2 sampleCoordinate = clamp(hitCoordinate, 0.5 / sourceSize, 1.0 - 0.5 / sourceSize);
	vec3 color = textureLod(sceneTexture, sceneRect.xy + sampleCoordinate * sceneRect.zw, 0.0).rgb;
	if (blurScale > 0.0) {
		float footprint = 2.0 * hitDistance * roughness * roughness * blurScale / readPixelLength(readRayDepth(ray, hitOffset));
		float level = log2(max(footprint, 1.0));
		if (level > 0.0) {
			color = mix(color, textureLod(blurTexture, sampleCoordinate, max(level - 1.0, 0.0)).rgb, min(level, 1.0));
		}
	}
	return vec4(color * confidence, confidence);
}
"
	};
}

/// 광선 걷기 패스. (원본 SCREEN_REFLECTION_TRACE_FRAGMENT_SHADER, 판의 칸마다 광선 하나, 온 해상도면 미리 곱한 색과 맞은 몫을, 줄인 판이면 맞은 화소의 자리만 낸다)
/// - 걸음은 화소의 정수배다. (긴 축의 자리가 늘 화소 가운데라 바닥에서 떠난 광선이 자기 바닥에 다시 맞지 않는다) 광선이 걸음 수보다 길면 보폭을 늘려 끝까지 가고, 면을 넘은 걸음 안을 반씩 나눠 한 화소까지 좁힌다.
/// - 줄인 판의 것은 REFLECTION_HIT_PIXEL 을 정의한 같은 글이다. (원본 SCREEN_REFLECTION_HIT_FRAGMENT_SHADER, read_hit_fragment_shader)
const SCREEN_REFLECTION_TRACE_FRAGMENT_SHADER: &str = concat!(screen_reflection_common_chunk!(), screen_reflection_ray_chunk!(), "
uniform int maximumSteps;
#ifdef REFLECTION_HIT_PIXEL
out uvec4 fragmentHit;
#else
out vec4 fragmentColor;
#endif
void main() {
#ifdef REFLECTION_HIT_PIXEL
	fragmentHit = uvec4(0u);
#else
	fragmentColor = vec4(0.0);
#endif
	ivec2 pixel = readSourcePixel(ivec2(gl_FragCoord.xy));
	float depth = texelFetch(depthTexture, pixel, 0).r;
	if (depth >= 1.0) {
		return;
	}
	vec4 line = texelFetch(lineTexture, pixel, 0);
	Reflector reflector = readReflector(readLineId(line));
	if (!isReflecting(reflector)) {
#ifdef REFLECTION_HIT_PIXEL
		fragmentHit = uvec4(0u, 1u, 0u, 0u);
#endif
		return;
	}
	mat4 ray;
	if (!createRay(pixel, depth, line, ray)) {
		return;
	}
	float lastOffset = floor(ray[1].w);
	float stride = max(1.0, ceil(ray[1].w / float(maximumSteps)));
	float offset = 0.0;
	float hitOffset = -1.0;
	float confidence = 0.0;
	bool isBehind = false;
	for (int stepIndex = 0; stepIndex < maximumSteps && offset < lastOffset; ++stepIndex) {
		float nextOffset = min(offset + stride, lastOffset);
		float gap = readGap(ray, nextOffset);
		if (gap > 0.0 && !isBehind) {
			float lower = offset;
			float upper = nextOffset;
			float upperGap = gap;
			for (int splitIndex = 0; splitIndex < 12 && upper - lower > 1.0; ++splitIndex) {
				float middle = floor((lower + upper) * 0.5);
				float middleGap = readGap(ray, middle);
				if (middleGap > 0.0) {
					upper = middle;
					upperGap = middleGap;
				}
				else {
					lower = middle;
				}
			}
			float foundOffset;
			float foundConfidence;
			if (readHit(ray, lower, upper, upperGap, foundOffset, foundConfidence)) {
				hitOffset = foundOffset;
				confidence = foundConfidence;
				break;
			}
		}
		isBehind = gap > 0.0;
		offset = nextOffset;
	}
	if (hitOffset < 0.0) {
		return;
	}
#ifdef REFLECTION_HIT_PIXEL
	fragmentHit = uvec4(uvec2(readRayPixel(ray, ceil(hitOffset))) + 1u, 0u, 0u);
#else
	fragmentColor = readHitColor(ray, reflector.roughness, hitOffset, confidence);
#endif
}
");

/// 되찾기 패스. (원본 SCREEN_REFLECTION_RESOLVE_FRAGMENT_SHADER, 줄인 판이 찾은 맞은 화소로 온 해상도의 화소마다 제 광선이 맞은 자리를 다시 찾아 색을 읽는다)
/// - 광선은 줄인 판에서 걷고 색은 온 해상도에서 읽는 꼴이다. 유니티 HDRP 의 화면 공간 반사도 맞은 자리의 판(_SsrHitPointTexture)을 따로 두고 다음 패스가 색을 읽는다.
///   (https://github.com/Unity-Technologies/Graphics/blob/master/Packages/com.unity.render-pipelines.high-definition/Runtime/Lighting/ScreenSpaceLighting/ScreenSpaceReflections.compute)
///   반 해상도로 걷고 온 해상도 화소가 둘레 칸의 맞은 자리를 다시 쓰는 것은 EA SEED 2018 "DD18 - SEED - Raytracing in Hybrid Real-Time Rendering" 의 "For every full-res pixel, use 16 half-res ray hits" 와 같은 생각이다.
///   (https://media.contentapi.ea.com/content/dam/ea/seed/presentations/dd18-seed-raytracing-in-hybrid-real-time-rendering.pdf)
/// - 둘레 네 칸이 맞은 화소의 면(깊이와 노멀)을 평면으로 보고 이 화소의 광선과 만나는 자리를 셈한 뒤, 그 앞뒤 몇 화소의 깊이로 광선이 정말 면을 넘는지 본다. 넘지 않으면 그 칸의 것은 버린다.
///   그래서 비친 윤곽이 칸이 아니라 화소마다 갈린다. 네 칸이 서로 먼 자리에 맞았으면 (비친 물체의 윤곽) 저마다 보고 가까운 것을 쓴다.
/// - 맞은 칸이 하나도 없는데 둘레에 반사하지 않는 칸이 있으면 닿은 물체 바로 옆의 화소다. (그 물체에 맞을 광선의 칸이 물체 위에 놓였다) 그 화소는 제 광선의 처음 몇 화소를 본다.
const SCREEN_REFLECTION_RESOLVE_FRAGMENT_SHADER: &str = concat!(screen_reflection_common_chunk!(), screen_reflection_ray_chunk!(), "
uniform highp usampler2D hitTexture;
uniform vec2 cellCount;
out vec4 fragmentColor;
float readPlaneOffset(mat4 ray, ivec2 hitPixel) {
	vec3 hitPosition = readViewPosition(hitPixel, texelFetch(depthTexture, hitPixel, 0).r);
	vec3 hitNormal = readViewNormal(texelFetch(lineTexture, hitPixel, 0).rg);
	vec3 between = hitPosition - ray[0].xyz;
	float facing = dot(hitNormal, ray[1].xyz);
	float hitDistance = facing < -0.05 ? dot(hitNormal, between) / facing : dot(between, ray[1].xyz);
	float ratio = clamp(hitDistance / (maximumDistance * ray[0].w), 0.0, 1.0);
	return ratio * ray[3].x / mix(ray[3].y, ray[3].x, ratio) * ray[1].w;
}
bool findHit(mat4 ray, float planeOffset, out float hitOffset, out float confidence) {
	float lastOffset = floor(ray[1].w);
	float lower = clamp(floor(planeOffset) - 1.0, 0.0, lastOffset - 1.0);
	float upper = min(lower + 3.0, lastOffset);
	float upperGap = readGap(ray, upper);
	float reach = 2.0;
	for (int index = 0; index < 3 && upperGap <= 0.0 && upper < lastOffset; ++index) {
		lower = upper;
		upper = min(upper + reach, lastOffset);
		upperGap = readGap(ray, upper);
		reach *= 2.0;
	}
	if (upperGap <= 0.0) {
		return false;
	}
	for (int index = 0; index < 3 && lower > 0.0; ++index) {
		float lowerGap = readGap(ray, lower);
		if (lowerGap <= 0.0) {
			break;
		}
		upper = lower;
		upperGap = lowerGap;
		lower = max(lower - reach, 0.0);
		reach *= 2.0;
	}
	for (int splitIndex = 0; splitIndex < 5 && upper - lower > 1.0; ++splitIndex) {
		float middle = floor((lower + upper) * 0.5);
		float middleGap = readGap(ray, middle);
		if (middleGap > 0.0) {
			upper = middle;
			upperGap = middleGap;
		}
		else {
			lower = middle;
		}
	}
	return readHit(ray, lower, upper, upperGap, hitOffset, confidence);
}
void main() {
	fragmentColor = vec4(0.0);
	ivec2 pixel = ivec2(gl_FragCoord.xy);
	ivec2 baseCell = ivec2(floor(vec2(pixel) / sourceScale));
	ivec2 hitPixels[4];
	int hitCount = 0;
	bool isBorder = false;
	for (int index = 0; index < 4; ++index) {
		uvec2 hit = texelFetch(hitTexture, clamp(baseCell + ivec2(index & 1, index >> 1), ivec2(0), ivec2(cellCount) - 1), 0).rg;
		if (hit.x > 0u) {
			hitPixels[hitCount] = ivec2(hit) - 1;
			hitCount += 1;
		}
		else if (hit.y > 0u) {
			isBorder = true;
		}
	}
	if (hitCount == 0 && !isBorder) {
		return;
	}
	float depth = texelFetch(depthTexture, pixel, 0).r;
	vec4 line = texelFetch(lineTexture, pixel, 0);
	Reflector reflector = readReflector(readLineId(line));
	mat4 ray;
	if (depth >= 1.0 || !isReflecting(reflector) || !createRay(pixel, depth, line, ray)) {
		return;
	}
	float hitOffset = -1.0;
	float confidence = 0.0;
	ivec2 foundPixel = ivec2(-1000);
	if (hitCount == 0 && !findHit(ray, 0.0, hitOffset, confidence)) {
		return;
	}
	for (int index = 0; index < hitCount; ++index) {
		ivec2 between = abs(hitPixels[index] - foundPixel);
		if (max(between.x, between.y) <= 8) {
			continue;
		}
		float foundOffset;
		float foundConfidence;
		if (findHit(ray, readPlaneOffset(ray, hitPixels[index]), foundOffset, foundConfidence)) {
			foundPixel = hitPixels[index];
			if (hitOffset < 0.0 || foundOffset < hitOffset) {
				hitOffset = foundOffset;
				confidence = foundConfidence;
			}
		}
	}
	if (hitOffset >= 0.0) {
		fragmentColor = readHitColor(ray, reflector.roughness, hitOffset, confidence);
	}
}
");

/// 섞기 패스. (원본 SCREEN_REFLECTION_BLEND_FRAGMENT_SHADER, 한 프로그램을 blendStep 으로 세 번까지 그린다, 저마다 제 길의 화소만 칠한다)
/// - 0 은 덮기다. (색 = 비친 색 x 반사율, 알파 = 덮는 몫, 섞기 ONE, ONE_MINUS_SRC_ALPHA)
/// - 1 과 2 는 바꾸기다. 1 은 알파만 칠해 몸이 적은 남길 몫 a 를 맞은 몫 c 로 (1 - c) + a x c 로 바꾸고(섞기 ONE, ONE_MINUS_SRC_ALPHA), 2 는 씬에 그 알파를 곱하며 비친 색을 더하고 알파를 1 로 돌린다. (섞기 ONE, DST_ALPHA)
///   맞지 않은 화소도 그려 알파를 돌린다. 표본마다 섞이니 멀티샘플 가장자리도 맞는다.
/// - 세기와 프레넬은 화소마다 선의 판에서 다시 읽는다.
/// - 깊이는 한 화소 안에서 그 면이 움직이는 만큼 앞으로 당겨 쓰고 깊이 시험(LEQUAL)을 켠다. 선의 판에 없는 것이 앞에 있으면 그 위에 덮이지 않는다.
/// - 멀티샘플 윤곽: 선의 판은 화소마다 값이 하나라, 가운데를 반사하지 않는 것이 덮은 화소의 나머지 표본(바닥 같은 반사하는 면)에는 반사가 걸리지 않고 원래 하늘 반사가 남는다. (물체가 바닥에 닿는 선에 밝은 한 화소 줄로 보인다)
///   그런 화소는 0 에서 이웃한 반사하는 화소의 것을 그 면이 덮은 몫만큼 섞는다. 몫은 푼 씬의 이 화소 색(과 알파)이 두 면의 색 사이 어디인지로 잰다. (가운데를 덮은 면이 적어도 사분의 일은 덮은 것으로 본다) 이웃이 여럿이면 두 면의 색이 가장 다른 쪽을 고른다. (윤곽을 가로지르는 쪽이다) 표본을 하나씩 고르는 길은 WebGL2 에 없어 화소의 평균이 맞게 모든 표본에 같이 섞는다.
///   반대로 가운데가 반사하는 면인 화소의 나머지 표본에 닿은 물체가 있으면(깊이가 이어져 깊이 시험이 가르지 못한다) 바꾸기의 더하는 색을 그 면이 덮은 몫으로 줄인다. (0 ~ 1 로 자르는 판이면 닿은 물체의 표본이 잘리는 만큼 덜 줄인다)
const SCREEN_REFLECTION_BLEND_FRAGMENT_SHADER: &str = concat!(screen_reflection_common_chunk!(), "
in vec2 fragmentTextureCoordinate;
uniform highp sampler2D reflectionTexture;
uniform highp sampler2D sceneTexture;
uniform vec4 sceneRect;
uniform float quantizeSteps;
uniform int blendStep;
uniform bool isMultisampled;
uniform bool isAlphaOutput;
uniform bool isColorClamped;
out vec4 fragmentColor;
float readNearDepth(vec3 position, float facing) {
	float slopeFacing = max(facing, 0.05);
	float nearDepth = position.z + readPixelLength(position.z) * (1.0 + sqrt(max(1.0 - slopeFacing * slopeFacing, 0.0)) / slopeFacing);
	float nearW = projectionDepth.z * nearDepth + projectionDepth.w;
	return nearW > 0.0 ? clamp((projectionDepth.x * nearDepth + projectionDepth.y) / nearW * 0.5 + 0.5, 0.0, 1.0) : 0.0;
}
vec4 readReflection(ivec2 pixel, float depth, vec4 line, Reflector reflector, out float nearDepth) {
	vec4 traced = texelFetch(reflectionTexture, pixel, 0);
	vec3 color = traced.rgb / max(traced.a, 0.00001);
	float confidence = traced.a;
	if (quantizeSteps > 0.0) {
		float luminance = dot(color, vec3(0.2126, 0.7152, 0.0722));
		color *= floor(luminance * quantizeSteps + 0.5) / quantizeSteps / max(luminance, 0.00001);
	}
	vec3 position = readViewPosition(pixel, depth);
	float facing = clamp(-dot(readViewDirection(position), readViewNormal(line.rg)), 0.0, 1.0);
	float fresnel = pow(1.0 - facing, 5.0);
	vec3 reflectance = mix(reflector.reflectance, vec3(reflector.grazing), fresnel);
	float coverage = reflector.isExchanged ? reflector.coverage : mix(reflector.coverage, max(reflector.grazing, reflector.coverage), fresnel);
	nearDepth = readNearDepth(position, facing);
	return vec4(color * reflectance * confidence, coverage * confidence);
}
vec4 readScene(ivec2 side) {
	return textureLod(sceneTexture, sceneRect.xy + clamp(fragmentTextureCoordinate + vec2(side) / sourceSize, 0.5 / sourceSize, 1.0 - 0.5 / sourceSize) * sceneRect.zw, 0.0);
}
int readPixelLineId(ivec2 pixel) {
	return readLineId(texelFetch(lineTexture, clamp(pixel, ivec2(0), ivec2(sourceSize) - 1), 0));
}
vec4 readColorWeight(vec4 color, vec4 other) {
	vec3 largest = max(max(color.rgb, other.rgb), vec3(0.0001));
	return vec4(vec3(1.0 / max(max(largest.r, largest.g), largest.b)), 2.0);
}
float readSurfaceShare(vec4 mixedColor, vec4 surfaceColor, vec4 otherColor) {
	vec4 weight = readColorWeight(surfaceColor, otherColor);
	vec4 difference = (surfaceColor - otherColor) * weight;
	float lengthSquared = dot(difference, difference);
	return lengthSquared > 0.0001 ? clamp(dot((mixedColor - otherColor) * weight, difference) / lengthSquared, 0.0, 1.0) : 0.0;
}
float readContrast(vec4 surfaceColor, vec4 otherColor) {
	vec4 difference = (surfaceColor - otherColor) * readColorWeight(surfaceColor, otherColor);
	return dot(difference, difference);
}
vec4 readOtherColor(ivec2 pixel, ivec2 side, int id, vec4 surfaceColor) {
	vec4 otherColor = readScene(side);
	float largest = -1.0;
	for (int index = -1; index <= 1; ++index) {
		ivec2 step = side * 2 + side.yx * index * 2;
		if (readPixelLineId(pixel + step) == id) {
			vec4 color = readScene(step);
			float contrast = readContrast(surfaceColor, color);
			if (contrast > largest) {
				largest = contrast;
				otherColor = color;
			}
		}
	}
	return otherColor;
}
vec4 shareReflection(vec4 reflection, float lostShare, vec4 mixedColor, vec4 surfaceColor, float share) {
	vec3 lost = surfaceColor.rgb * (reflection.a * lostShare * share);
	vec3 lostRatio = lost / max(mixedColor.rgb, vec3(0.00001));
	float alpha = clamp(max(max(lostRatio.r, lostRatio.g), lostRatio.b), 0.0, 1.0);
	return vec4(max(reflection.rgb * share + mixedColor.rgb * alpha - lost, vec3(0.0)), alpha);
}
ivec2 readSide(int index) {
	return index < 2 ? ivec2(0, index * 2 - 1) : ivec2(index * 2 - 5, 0);
}
void drawEdge(ivec2 pixel, float depth, vec4 line, int id) {
	vec4 mixedColor = readScene(ivec2(0));
	vec4 surfaceColor = vec4(0.0);
	vec4 otherColor = vec4(0.0);
	ivec2 surfacePixel = pixel;
	float largest = 0.0;
	for (int index = 0; index < 4; ++index) {
		ivec2 side = readSide(index);
		int sideId = readPixelLineId(pixel + side);
		if (sideId == id || !isReflecting(readReflector(sideId)) || readPixelLineId(pixel - side) != id) {
			continue;
		}
		vec4 sideColor = readScene(readPixelLineId(pixel + side * 2) == sideId ? side * 2 : side);
		vec4 oppositeColor = readScene(-side);
		float contrast = readContrast(sideColor, oppositeColor);
		if (contrast > largest) {
			largest = contrast;
			surfaceColor = sideColor;
			otherColor = oppositeColor;
			surfacePixel = clamp(pixel + side, ivec2(0), ivec2(sourceSize) - 1);
		}
	}
	if (largest <= 0.0 || texelFetch(reflectionTexture, surfacePixel, 0).a <= 0.0) {
		discard;
	}
	vec4 surfaceLine = texelFetch(lineTexture, surfacePixel, 0);
	Reflector surfaceReflector = readReflector(readLineId(surfaceLine));
	float nearDepth;
	vec4 reflection = readReflection(surfacePixel, texelFetch(depthTexture, surfacePixel, 0).r, surfaceLine, surfaceReflector, nearDepth);
	gl_FragDepth = nearDepth;
	if (depth < 1.0) {
		vec3 position = readViewPosition(pixel, depth);
		gl_FragDepth = min(nearDepth, readNearDepth(position, clamp(-dot(readViewDirection(position), readViewNormal(line.rg)), 0.0, 1.0)));
	}
	else if (isAlphaOutput) {
		fragmentColor = reflection;
		return;
	}
	float share = min(readSurfaceShare(mixedColor, surfaceColor, otherColor), 0.75);
	fragmentColor = shareReflection(reflection, surfaceReflector.isExchanged ? 1.0 - surfaceColor.a : 1.0, mixedColor, surfaceColor, share);
}
vec4 drawSurface(ivec2 pixel, int id, vec4 reflection, float nearDepth) {
	for (int index = 0; index < 4 && isMultisampled && blendStep != 1 && reflection.a > 0.0; ++index) {
		ivec2 side = readSide(index);
		ivec2 otherPixel = clamp(pixel + side, ivec2(0), ivec2(sourceSize) - 1);
		int otherId = readPixelLineId(otherPixel);
		if (otherId == id || otherId == 0 || texelFetch(depthTexture, otherPixel, 0).r < nearDepth || readPixelLineId(pixel - side) != id) {
			continue;
		}
		vec4 mixedColor = readScene(ivec2(0));
		vec4 surfaceColor = readScene(-side);
		vec4 otherColor = readOtherColor(pixel, side, otherId, surfaceColor);
		float share = max(readSurfaceShare(mixedColor, surfaceColor, otherColor), 0.25);
		if (blendStep == 0) {
			return shareReflection(reflection, 1.0, mixedColor, surfaceColor, share);
		}
		vec3 color = reflection.rgb * share;
		if (isColorClamped) {
			color = max(color, reflection.rgb - (1.0 - otherColor.rgb) * (1.0 - share) / share);
		}
		return vec4(color, reflection.a);
	}
	return reflection;
}
void main() {
	ivec2 pixel = clamp(ivec2(fragmentTextureCoordinate * sourceSize), ivec2(0), ivec2(sourceSize) - 1);
	bool isEdgePossible = false;
	if (blendStep == 0 && texelFetch(reflectionTexture, pixel, 0).a <= 0.0) {
		for (int index = 0; index < 4 && isMultisampled; ++index) {
			isEdgePossible = isEdgePossible || texelFetch(reflectionTexture, clamp(pixel + readSide(index), ivec2(0), ivec2(sourceSize) - 1), 0).a > 0.0;
		}
		if (!isEdgePossible) {
			discard;
		}
	}
	float depth = texelFetch(depthTexture, pixel, 0).r;
	vec4 line = texelFetch(lineTexture, pixel, 0);
	int id = readLineId(line);
	Reflector reflector = readReflector(id);
	if (!isReflecting(reflector)) {
		if (!isEdgePossible) {
			discard;
		}
		drawEdge(pixel, depth, line, id);
		return;
	}
	if (isEdgePossible || reflector.isExchanged != (blendStep > 0)) {
		discard;
	}
	float nearDepth;
	vec4 reflection = readReflection(pixel, depth, line, reflector, nearDepth);
	gl_FragDepth = nearDepth;
	vec4 drawn = drawSurface(pixel, id, reflection, nearDepth);
	fragmentColor = vec4(drawn.rgb, blendStep == 0 ? drawn.a : (blendStep == 1 ? 1.0 - drawn.a : 1.0));
}
");

//==============================================================================
/// 줄인 판의 광선 걷기 셰이더. (원본 SCREEN_REFLECTION_HIT_FRAGMENT_SHADER, 색 대신 맞은 화소의 자리를 낸다)
//==============================================================================
fn read_hit_fragment_shader() -> String {
	SCREEN_REFLECTION_TRACE_FRAGMENT_SHADER.replacen("#version 300 es\n", "#version 300 es\n#define REFLECTION_HIT_PIXEL\n", 1)
}

/// 재질 판을 읽는 갈래가 바꿀 반사 꼴 읽기의 끝. (원본 TEXTURED_REFLECTOR_ANCHOR)
const TEXTURED_REFLECTOR_ANCHOR: &str = "	return Reflector(first.rgb, first.a, second.r, second.g, second.b > 0.5);
}
";
/// 재질 판을 읽는 갈래의 반사 꼴 읽기. (원본 TEXTURED_REFLECTOR_GLSL, 표의 둘째 텍셀 a 가 0 이면 표 그대로, 0.5 면 거칠기만, 1 이면 반사율과 거칠기를 모두 재질 판에서 읽는다)
/// - 재질 판에서 읽는 번호의 표에는 반사율과 두 몫 자리에 보이는 몫(LOD 교차 페이드)만 들어 있다. 셈은 read_draw_reflector 와 같다.
const TEXTURED_REFLECTOR_GLSL: &str = "	Reflector reflector = Reflector(first.rgb, first.a, second.r, second.g, second.b > 0.5);
	if (second.a > 0.25) {
		vec4 material = texelFetch(materialTexture, pixel, 0);
		int packedRoughness = int(material.a * 255.0 + 0.5);
		reflector.roughness = float(packedRoughness & 127) / 127.0;
		if (second.a > 0.75) {
			float fade = clamp(2.0 - 2.0 * reflector.roughness / max(maximumRoughness, 0.0001), 0.0, 1.0);
			reflector.reflectance *= material.rgb * fade;
			reflector.coverage *= fade * (reflector.isExchanged || packedRoughness > 127 ? 1.0 : 0.04);
			reflector.grazing *= fade * max(1.0 - reflector.roughness, max(max(material.r, material.g), material.b));
		}
	}
	return reflector;
}
";

//==============================================================================
/// 재질 판을 읽는 갈래의 셰이더 글 짓기. (원본 composeTexturedShader, 반사 꼴을 화소마다 읽게 바꾼다, 바탕 글은 그대로 둔다)
/// - 바꾸기 길의 화소가 거칠기 때문에 비추지 않아도 섞기는 그 화소를 그려야 한다. (몸이 알파에 적은 몫을 1 로 돌린다)
//==============================================================================
pub(crate) fn compose_textured_shader(source: &str) -> String {
	source.replacen("uniform highp sampler2D reflectorTexture;\n", "uniform highp sampler2D reflectorTexture;\nuniform highp sampler2D materialTexture;\nuniform float maximumRoughness;\n", 1)
		.replacen("Reflector readReflector(int id) {", "Reflector readReflector(int id, ivec2 pixel) {", 1)
		.replacen(TEXTURED_REFLECTOR_ANCHOR, TEXTURED_REFLECTOR_GLSL, 1)
		.replacen("readReflector(readLineId(line))", "readReflector(readLineId(line), pixel)", 1)
		.replacen("readReflector(sideId)", "readReflector(sideId, clamp(pixel + side, ivec2(0), ivec2(sourceSize) - 1))", 1)
		.replacen("readReflector(readLineId(surfaceLine))", "readReflector(readLineId(surfaceLine), surfacePixel)", 1)
		.replacen("readReflector(id)", "readReflector(id, pixel)", 1)
		.replacen("	if (!isReflecting(reflector)) {\n		if (!isEdgePossible) {", "	if (!isReflecting(reflector) && !reflector.isExchanged) {\n		if (!isEdgePossible) {", 1)
}

//==============================================================================
/// 화면 공간 반사 설정. (원본 setScreenReflection, getScreenReflection 의 { isEnabled, resolutionScale, maximumSteps, thickness, maximumDistance, quantizeSteps, edgeFade, maximumRoughness })
/// - 수가 아닌 칸(NaN 이나 무한)은 기본값이고, 범위 밖은 자른다.
///
/// # 예제
/// 기본값 읽기
/// ```rust
/// use vanilla::ScreenReflectionSettings;
///
/// let screen_reflection = ScreenReflectionSettings::default();
/// assert!(!screen_reflection.is_enabled);
/// assert_eq!((screen_reflection.resolution_scale, screen_reflection.maximum_steps, screen_reflection.thickness, screen_reflection.maximum_distance), (0.5, 48, 0.1, 10.0));
/// assert_eq!((screen_reflection.quantize_steps, screen_reflection.edge_fade, screen_reflection.maximum_roughness), (0, 0.1, 0.6));
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScreenReflectionSettings {
	/// 켰는지. (기본 false)
	pub is_enabled: bool,
	/// 광선을 걷는 판의 해상도 배율. (0.25 ~ 1, 선의 판에 대한 몫, 기본 0.5, 줄여도 비친 윤곽과 색은 온 해상도의 화소마다 다시 찾는다)
	pub resolution_scale: f64,
	/// 광선마다의 걸음 수. (1 ~ 256, 기본 48, 적으면 얇은 것을 건너뛴다)
	pub maximum_steps: i32,
	/// 맞은 것으로 볼 면 뒤의 깊이. (월드 길이, 기본 0.1)
	pub thickness: f64,
	/// 광선의 길이. (월드 길이, 기본 10, 0 이면 그리지 않음)
	pub maximum_distance: f64,
	/// 비친 색의 밝기 계단 수. (0 ~ 256, 기본 0 이면 끊지 않음)
	pub quantize_steps: i32,
	/// 화면 끝에서 옅어지는 폭. (화면 크기에 대한 몫 0 ~ 0.5, 기본 0.1, 0 이면 옅어지지 않음)
	pub edge_fade: f64,
	/// 재질의 반사가 사라지는 거칠기. (0 ~ 1, 기본 0.6, screen_reflection 을 준 그리기에는 걸지 않는다)
	pub maximum_roughness: f64,
}

impl Default for ScreenReflectionSettings {
	//==============================================================================
	/// 기본 설정. (꺼짐, 반 해상도, 걸음 48, 두께 0.1, 길이 10, 계단 없음, 끝에서 0.1, 거칠기 0.6 까지)
	//==============================================================================
	fn default() -> ScreenReflectionSettings {
		ScreenReflectionSettings { is_enabled: false, resolution_scale: 0.5, maximum_steps: 48, thickness: 0.1, maximum_distance: 10.0, quantize_steps: 0, edge_fade: 0.1, maximum_roughness: 0.6 }
	}
}

//==============================================================================
/// 화면 공간 반사 설정 다듬기. (원본 readScreenReflectionSettings, 수가 아닌 칸은 기본값, 범위 밖은 자른다)
//==============================================================================
pub(crate) fn read_screen_reflection_settings(screen_reflection: &ScreenReflectionSettings) -> ScreenReflectionSettings {
	let default_settings = ScreenReflectionSettings::default();
	let read_number = |value: f64, default_value: f64, minimum: f64, maximum: f64| (if value.is_finite() { value } else { default_value }).clamp(minimum, maximum);
	ScreenReflectionSettings {
		is_enabled: screen_reflection.is_enabled,
		resolution_scale: read_number(screen_reflection.resolution_scale, default_settings.resolution_scale, SCREEN_REFLECTION_MINIMUM_RESOLUTION_SCALE, SCREEN_REFLECTION_MAXIMUM_RESOLUTION_SCALE),
		maximum_steps: screen_reflection.maximum_steps.clamp(SCREEN_REFLECTION_MINIMUM_STEPS, SCREEN_REFLECTION_MAXIMUM_STEPS),
		thickness: read_number(screen_reflection.thickness, default_settings.thickness, 0.0, f64::MAX),
		maximum_distance: read_number(screen_reflection.maximum_distance, default_settings.maximum_distance, 0.0, f64::MAX),
		quantize_steps: screen_reflection.quantize_steps.clamp(0, SCREEN_REFLECTION_MAXIMUM_QUANTIZE_STEPS),
		edge_fade: read_number(screen_reflection.edge_fade, default_settings.edge_fade, 0.0, 0.5),
		maximum_roughness: read_number(screen_reflection.maximum_roughness, default_settings.maximum_roughness, 0.0, 1.0),
	}
}

/// 그리기 하나의 반사 꼴. (원본 createStrengthReflector, readDrawReflector 의 { reflectance, roughness, coverage, grazing, fade, isExchanged, textureMode })
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ScreenReflector {
	/// 정면 반사율. (채널마다)
	pub(crate) reflectance: [f64; 3],
	/// 거칠기. (비친 그림을 흐리는 데 쓴다)
	pub(crate) roughness: f64,
	/// 덮는 몫이나, 바꾸기 길이면 환경 반사를 지울 몫.
	pub(crate) coverage: f64,
	/// 비스듬한 끝의 반사율.
	pub(crate) grazing: f64,
	/// 바꾸기 길에서 환경 반사를 지울 몫. (세기를 준 것은 0)
	pub(crate) fade: f64,
	/// 바꾸기 길인지.
	pub(crate) is_exchanged: bool,
	/// 재질 판을 읽는 정도. (REFLECTOR_TEXTURE_MODE_ 셋 가운데 하나)
	pub(crate) texture_mode: f64,
}

//==============================================================================
/// 준 세기로 반사 꼴 짓기. (원본 createStrengthReflector, 보는 각과 상관없이 그 몫으로 섞는다)
//==============================================================================
pub(crate) fn create_strength_reflector(strength: f64, roughness: f64) -> ScreenReflector {
	ScreenReflector { reflectance: [strength; 3], roughness, coverage: strength, grazing: strength, fade: 0.0, is_exchanged: false, texture_mode: REFLECTOR_TEXTURE_MODE_NONE }
}

//==============================================================================
/// 그리기 하나의 반사 꼴 읽기. (원본 readDrawReflector, 꼴의 screen_reflection 을 주었으면 그 세기, 아니면 Lit 재질의 금속과 거칠기, 반사하지 않으면 None)
/// - 재질에서 정하는 셈은 Lit 셰이더와 같다. 정면 반사율은 비금속 0.04, 금속은 바탕색이고 비스듬할수록 1 - 거칠기까지 오른다. (슐릭)
///   덮는 몫(coverage)은 비금속이면 그 반사율, 금속이면 1 이다. 금속은 화면 색이 다 비친 빛이라 다 덮고, 비금속은 확산 빛이 남는다. fade 는 바꾸기 길에서 환경 반사를 지울 몫이다. (그리기 줄이 길을 고른다)
/// - 거칠기가 maximum_roughness 의 반부터 옅어져 그 값에서 사라진다. (언리얼 화면 공간 반사의 Max Roughness 자리, 기본 0.6)
/// - 반사에 드는 텍스처(금속과 거칠기, 글로시니스, 스페큘러, 금속의 바탕색)가 있으면 이 셈을 셰이더가 화소마다 한다. (texture_mode, 표에는 1 만 적는다) 거칠기는 텍스처가 재질의 값보다 줄이기만 하니 표의 거칠기는 가장 거친 값이다.
///   세기를 준 그리기는 비친 그림의 흐림만 거칠기 텍스처를 따른다.
//==============================================================================
pub(crate) fn read_draw_reflector(options: &ToonDrawOptions, maximum_roughness: f64) -> Option<ScreenReflector> {
	let given_strength = options.screen_reflection.filter(|strength| !strength.is_nan());
	if given_strength.is_some_and(|strength| strength <= 0.0) {
		return None;
	}
	let surface = options.mesh_material.map(|mesh_material| mesh_material.read_light_bake_material()).filter(|surface| surface.model == LightBakeModel::Lit);
	let textures = options.mesh_material.filter(|_| surface.is_some()).map_or(ReflectorTextures::default(), read_reflector_textures);
	if let Some(strength) = given_strength {
		let texture_mode = if textures.is_roughness_textured { REFLECTOR_TEXTURE_MODE_ROUGHNESS } else { REFLECTOR_TEXTURE_MODE_NONE };
		return Some(ScreenReflector { texture_mode, ..create_strength_reflector(strength.min(1.0), surface.map_or(0.0, |surface| surface.roughness)) });
	}
	let surface = surface?;
	let roughness = surface.roughness.clamp(0.0, 1.0);
	let fade = if maximum_roughness > 0.0 { (2.0 - 2.0 * roughness / maximum_roughness).clamp(0.0, 1.0) } else { 0.0 };
	if maximum_roughness <= 0.0 || (fade <= 0.0 && !textures.is_roughness_textured) {
		return None;
	}
	if textures.is_textured {
		return Some(ScreenReflector { reflectance: [1.0; 3], roughness, coverage: 1.0, grazing: 1.0, fade: 1.0, is_exchanged: false, texture_mode: REFLECTOR_TEXTURE_MODE_ALL });
	}
	let metallic = surface.metallic.clamp(0.0, 1.0);
	let reflectance = surface.base_color.map(|value| (DIELECTRIC_REFLECTANCE + (value.clamp(0.0, 1.0) - DIELECTRIC_REFLECTANCE) * metallic) * fade);
	Some(ScreenReflector { reflectance, roughness, coverage: (DIELECTRIC_REFLECTANCE + (1.0 - DIELECTRIC_REFLECTANCE) * metallic) * fade, grazing: ((1.0 - roughness) * fade).max(reflectance[0]).max(reflectance[1]).max(reflectance[2]), fade, is_exchanged: false, texture_mode: REFLECTOR_TEXTURE_MODE_NONE })
}

/// 색 판 하나. (원본 createTarget 의 { texture, framebuffer, width, height, useFloatColor })
struct ReflectionTarget {
	texture: GlTexture,
	framebuffer: GlFramebuffer,
	width: i32,
	height: i32,
	use_float_color: bool,
}

/// 패스 한 벌. (원본 #passes, #texturedPasses, 처음 그릴 때 쓰는 것만 짓는다)
#[derive(Default)]
struct ReflectionPasses {
	/// 온 해상도의 광선 걷기 패스. (원본 tracePass)
	trace_pass: Option<FullscreenPass>,
	/// 줄인 판에서 맞은 화소를 찾는 패스. (원본 hitPass)
	hit_pass: Option<FullscreenPass>,
	/// 온 해상도에서 되찾는 패스. (원본 resolvePass)
	resolve_pass: Option<FullscreenPass>,
	/// 섞기 패스. (원본 blendPass)
	blend_pass: Option<FullscreenPass>,
}

//==============================================================================
/// 화면 공간 반사 효과. (원본 ScreenReflectionEffect, 패스, 선 번호마다의 반사 표, 판, PostProcessStack 이 하나를 쥔다)
//==============================================================================
pub(crate) struct ScreenReflectionEffect {
	/// 패스. (원본 #passes)
	passes: ReflectionPasses,
	/// 재질 판을 읽는 갈래의 같은 패스. (원본 #texturedPasses, 반사에 드는 텍스처가 있는 것을 처음 그릴 때 짓는다)
	textured_passes: ReflectionPasses,
	/// 비친 색의 판. (원본 #target, 선의 판과 같은 크기)
	target: Option<ReflectionTarget>,
	/// 줄인 판이 찾은 맞은 화소의 판. (원본 #hitTarget, RG16UI, 배율이 1 보다 작을 때만 짓는다)
	hit_target: Option<ReflectionTarget>,
	/// 흐린 씬 판. (원본 #blurTarget, 거친 것이 있을 때만 짓는다)
	blur_target: Option<ReflectionTarget>,
	/// 선 번호마다 여덟 바이트. (원본 #table, 반사율 r, g, b, 거칠기, 덮거나 지울 몫, 비스듬한 끝의 반사율, 바꾸기 길이면 255, 재질 판을 읽는 정도 0 이나 128 이나 255)
	table: Vec<u8>,
	/// 텍스처에 올린 표. (원본 #uploadedWords)
	uploaded_table: Option<Vec<u8>>,
	/// 표의 텍스처. (원본 #tableTexture, RGBA8, 256 x 128)
	table_texture: Option<GlTexture>,
	/// 바뀐 줄의 처음과 끝. (원본 #dirtyRowStart, #dirtyRowEnd, 바뀐 것이 없으면 None)
	dirty_rows: Option<(usize, usize)>,
	/// 반사하는 번호 수. (원본 #lineCount)
	line_count: usize,
	/// 그 가운데 흐린 씬 판을 읽는 번호 수. (원본 #roughLineCount)
	rough_line_count: usize,
	/// 그 가운데 바꾸기 길의 번호 수. (원본 #exchangedLineCount)
	exchanged_line_count: usize,
	/// 그 가운데 재질 판을 읽는 번호 수. (원본 #texturedLineCount)
	textured_line_count: usize,
	/// 그리기 줄이 덮어쓴 번호와 앞의 값. (원본 #heldValues)
	held_values: Vec<(u32, [u8; REFLECTOR_BYTE_COUNT])>,
}

impl ScreenReflectionEffect {
	//==============================================================================
	/// 지을 수 있는 패스를 모두 셰이더 적기에 알리기. (켬과 해상도 배율은 품질이, 재질의 텍스처를 따르는지는 그 프레임에 담긴 것이 정한다, ensure_passes 가 짓는 글 그대로)
	//==============================================================================
	pub(crate) fn note_reachable_programs(programs: &ReachablePrograms) {
		let hit_fragment_shader = read_hit_fragment_shader();
		for (name, fragment_shader) in [("hit", hit_fragment_shader.as_str()), ("resolve", SCREEN_REFLECTION_RESOLVE_FRAGMENT_SHADER), ("trace", SCREEN_REFLECTION_TRACE_FRAGMENT_SHADER), ("blend", SCREEN_REFLECTION_BLEND_FRAGMENT_SHADER)] {
			programs.add_fullscreen(&format!("ScreenReflection/{}", name), fragment_shader);
			programs.add_fullscreen(&format!("ScreenReflection/{} textured", name), &compose_textured_shader(fragment_shader));
		}
	}

	//==============================================================================
	/// 생성. (GL 객체는 처음 그릴 때 짓는다)
	//==============================================================================
	pub(crate) fn new() -> ScreenReflectionEffect {
		ScreenReflectionEffect { passes: ReflectionPasses::default(), textured_passes: ReflectionPasses::default(), target: None, hit_target: None, blur_target: None, table: vec![0; REFLECTOR_TABLE_ROW_BYTE_COUNT * REFLECTOR_TABLE_HEIGHT], uploaded_table: None, table_texture: None, dirty_rows: None, line_count: 0, rough_line_count: 0, exchanged_line_count: 0, textured_line_count: 0, held_values: Vec::new() }
	}

	//==============================================================================
	/// 선 번호 하나의 반사 꼴 적기. (원본 setLineReflector, None 이면 반사하지 않는다, 범위 밖이면 하지 않는다)
	//==============================================================================
	pub(crate) fn set_line_reflector(&mut self, line_id: u32, reflector: Option<ScreenReflector>) {
		if !(1..=SCREEN_OUTLINE_MAXIMUM_LINE_ID).contains(&line_id) {
			return;
		}
		let read_byte = |value: f64| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
		self.write_line(line_id, reflector.map_or([0; REFLECTOR_BYTE_COUNT], |reflector| [read_byte(reflector.reflectance[0]), read_byte(reflector.reflectance[1]), read_byte(reflector.reflectance[2]), read_byte(reflector.roughness), read_byte(reflector.coverage), read_byte(reflector.grazing), if reflector.is_exchanged { 255 } else { 0 }, read_byte(reflector.texture_mode)]));
	}

	//==============================================================================
	/// 번호 하나의 여덟 바이트 쓰기. (센 수와 바뀐 줄을 고친다)
	//==============================================================================
	fn write_line(&mut self, line_id: u32, bytes: [u8; REFLECTOR_BYTE_COUNT]) {
		let previous_bytes = self.read_line(line_id);
		if previous_bytes == bytes {
			return;
		}
		self.count_line(previous_bytes, false);
		self.count_line(bytes, true);
		let byte_index = line_id as usize * REFLECTOR_BYTE_COUNT;
		self.table[byte_index..byte_index + REFLECTOR_BYTE_COUNT].copy_from_slice(&bytes);
		let row = line_id as usize / REFLECTOR_TABLE_LINE_WIDTH;
		self.dirty_rows = Some(self.dirty_rows.map_or((row, row), |(row_start, row_end)| (row_start.min(row), row_end.max(row))));
	}

	//==============================================================================
	/// 번호 하나의 여덟 바이트 읽기.
	//==============================================================================
	fn read_line(&self, line_id: u32) -> [u8; REFLECTOR_BYTE_COUNT] {
		let byte_index = line_id as usize * REFLECTOR_BYTE_COUNT;
		let mut bytes = [0; REFLECTOR_BYTE_COUNT];
		bytes.copy_from_slice(&self.table[byte_index..byte_index + REFLECTOR_BYTE_COUNT]);
		bytes
	}

	//==============================================================================
	/// 번호 하나를 센 수에 더하거나 빼기. (원본 countLine, 반사하는 수와 흐린 씬 판을 읽는 수와 바꾸기 길의 수)
	//==============================================================================
	fn count_line(&mut self, bytes: [u8; REFLECTOR_BYTE_COUNT], is_added: bool) {
		if bytes[4] == 0 && bytes[5] == 0 {
			return;
		}
		let change = |count: &mut usize| *count = if is_added { *count + 1 } else { *count - 1 };
		change(&mut self.line_count);
		if bytes[3] > REFLECTOR_SHARP_ROUGHNESS {
			change(&mut self.rough_line_count);
		}
		if bytes[6] != 0 {
			change(&mut self.exchanged_line_count);
		}
		if bytes[7] != 0 {
			change(&mut self.textured_line_count);
		}
	}

	//==============================================================================
	/// 그리기 줄이 이번 프레임에만 적기. (원본 holdLineReflector, 앞의 값을 적어 두고 release_held_lines 가 되돌린다)
	//==============================================================================
	pub(crate) fn hold_line_reflector(&mut self, line_id: u32, reflector: Option<ScreenReflector>) {
		if !(1..=SCREEN_OUTLINE_MAXIMUM_LINE_ID).contains(&line_id) {
			return;
		}
		self.held_values.push((line_id, self.read_line(line_id)));
		self.set_line_reflector(line_id, reflector);
	}

	//==============================================================================
	/// 그리기 줄이 적은 것 되돌리기. (원본 releaseHeldLines, 나중에 적은 것부터)
	//==============================================================================
	pub(crate) fn release_held_lines(&mut self) {
		while let Some((line_id, bytes)) = self.held_values.pop() {
			self.write_line(line_id, bytes);
		}
	}

	//==============================================================================
	/// 선 번호 하나의 세기 읽기. (원본 getLineStrength, 정면에서 덮는 몫, 8 비트로 담은 값, 범위 밖이면 0)
	//==============================================================================
	pub(crate) fn get_line_strength(&self, line_id: u32) -> f64 {
		if (1..=SCREEN_OUTLINE_MAXIMUM_LINE_ID).contains(&line_id) { self.read_line(line_id)[4] as f64 / 255.0 } else { 0.0 }
	}

	//==============================================================================
	/// 모든 번호 비우기. (원본 clearLines)
	//==============================================================================
	pub(crate) fn clear_lines(&mut self) {
		self.held_values.clear();
		if self.line_count == 0 {
			return;
		}
		self.table.fill(0);
		self.line_count = 0;
		self.rough_line_count = 0;
		self.exchanged_line_count = 0;
		self.textured_line_count = 0;
		self.dirty_rows = Some((0, REFLECTOR_TABLE_HEIGHT - 1));
	}

	//==============================================================================
	/// 반사하는 번호 수 반환. (원본 getLineCount, 0 이면 그리지 않는다)
	//==============================================================================
	pub(crate) fn get_line_count(&self) -> usize {
		self.line_count
	}

	//==============================================================================
	/// 쓸 패스를 다 지었는지. (원본 isBuilt, 미리 짓기가 본다)
	///
	/// # 인자
	/// - `is_reduced`: 광선을 줄인 판에서 걷는지. (배율이 1 보다 작음)
	/// - `is_textured`: 재질 판을 읽는 갈래인지.
	//==============================================================================
	pub(crate) fn is_built(&self, is_reduced: bool, is_textured: bool) -> bool {
		let passes = if is_textured { &self.textured_passes } else { &self.passes };
		passes.blend_pass.is_some() && if is_reduced { passes.hit_pass.is_some() && passes.resolve_pass.is_some() } else { passes.trace_pass.is_some() }
	}

	//==============================================================================
	/// 쓸 패스가 있게 하기. (원본 readPasses, 처음 부를 때 짓는다, 줄인 판에서 걸으면 맞은 화소를 찾는 것과 되찾기, 아니면 색까지 내는 광선 걷기 하나, 섞기는 늘) 짓지 못하면 알리고 false.
	///
	/// # 인자
	/// - `gl`: 후처리와 같은 컨텍스트.
	/// - `is_reduced`: 광선을 줄인 판에서 걷는지.
	/// - `is_textured`: 재질 판을 읽는 갈래인지.
	//==============================================================================
	pub(crate) fn ensure_passes(&mut self, gl: &GlContext, is_reduced: bool, is_textured: bool) -> bool {
		let build = |slot: &mut Option<FullscreenPass>, name: &str, fragment_shader: &str| {
			if slot.is_none() {
				let pass = if is_textured { FullscreenPass::new(gl, &compose_textured_shader(fragment_shader)) } else { FullscreenPass::new(gl, fragment_shader) };
				match pass {
					Ok(pass) => {
						*slot = Some(pass);
					}
					Err(error) => {
						eprintln!("[PostProcessStack] 화면 공간 반사의 {} 셰이더를 짓지 못했다. {}", name, error);
					}
				}
			}
			slot.is_some()
		};
		let passes = if is_textured { &mut self.textured_passes } else { &mut self.passes };
		let is_ray_built = if is_reduced {
			build(&mut passes.hit_pass, "맞은 화소 찾기", &read_hit_fragment_shader()) && build(&mut passes.resolve_pass, "되찾기", SCREEN_REFLECTION_RESOLVE_FRAGMENT_SHADER)
		}
		else {
			build(&mut passes.trace_pass, "광선 걷기", SCREEN_REFLECTION_TRACE_FRAGMENT_SHADER)
		};
		is_ray_built && build(&mut passes.blend_pass, "섞기", SCREEN_REFLECTION_BLEND_FRAGMENT_SHADER)
	}

	//==============================================================================
	/// 판 하나 짓기. (원본 createTarget, 텍스처와 프레임버퍼, 묶음은 부르는 쪽이 되돌린다, 짓지 못했으면 None)
	///
	/// # 인자
	/// - `gl`: 후처리와 같은 컨텍스트.
	/// - `width`, `height`: 크기.
	/// - `use_float_color`: RGBA16F 인지. (아니면 RGBA8)
	/// - `level_count`: 밉 단 수. (1 이면 가장 가까운 텍셀로만 읽는다)
	/// - `is_hit_pixel`: 맞은 화소의 자리를 담는 RG16UI 판인지. (use_float_color 는 보지 않는다)
	//==============================================================================
	fn create_target(gl: &GlContext, width: i32, height: i32, use_float_color: bool, level_count: i32, is_hit_pixel: bool) -> Option<ReflectionTarget> {
		let format = match (is_hit_pixel, use_float_color) {
			(true, _) => {
				TextureFormat::Rg16Uint
			}
			(false, true) => {
				TextureFormat::Rgba16Float
			}
			(false, false) => {
				TextureFormat::Rgba8Unorm
			}
		};
		let is_mipmapped = level_count > 1;
		let sampler = SamplerDescriptor { level_range: [0, (level_count - 1) as u8], ..SamplerDescriptor::new(is_mipmapped, if is_mipmapped { MipmapFilter::Linear } else { MipmapFilter::None }, WrapMode::ClampToEdge) };
		let texture = gl
			.create_device_texture(&TextureDescriptor {
				// 한 화소짜리 판은 읽을 단계의 끝이 1 이어도 단계가 하나뿐이다.
				level_count: (level_count as u32).min(width.max(height).max(1).ilog2() + 1),
				usage: TextureUsage { is_sampled: true, is_render_target: true, is_copied: false, is_mipmap_generated: is_mipmapped },
				..TextureDescriptor::new_plane("ScreenReflection", format, [width as u32, height as u32], sampler)
			})
			.ok()?;
		let Ok(framebuffer) = gl.create_device_render_target(&RenderTargetDescriptor { label: "ScreenReflection", colors: &[Some(RenderTargetAttachment::new_plane(texture))], depth_stencil: None, resolve_source: None }) else {
			gl.delete_device_texture(texture);
			return None;
		};
		let target = ReflectionTarget { texture, framebuffer, width, height, use_float_color };
		if gl.check_device_render_target(framebuffer).is_err() {
			ScreenReflectionEffect::delete_target(gl, Some(target));
			return None;
		}
		Some(target)
	}

	//==============================================================================
	/// 판 하나 지우기. (원본 deleteTarget)
	//==============================================================================
	fn delete_target(gl: &GlContext, target: Option<ReflectionTarget>) {
		if let Some(target) = target {
			gl.delete_device_texture(target.texture);
			gl.delete_device_render_target(target.framebuffer);
		}
	}

	//==============================================================================
	/// 있던 판을 그대로 쓰거나 다시 짓기. (원본 isTargetReusable 과 createTarget, 크기와 색 꼴이 같으면 그대로)
	//==============================================================================
	fn update_target(gl: &GlContext, slot: &mut Option<ReflectionTarget>, width: i32, height: i32, use_float_color: bool, level_count: i32, is_hit_pixel: bool) {
		if slot.as_ref().is_some_and(|target| target.width == width && target.height == height && target.use_float_color == use_float_color) {
			return;
		}
		ScreenReflectionEffect::delete_target(gl, slot.take());
		*slot = ScreenReflectionEffect::create_target(gl, width, height, use_float_color, level_count, is_hit_pixel);
	}

	//==============================================================================
	/// 바뀐 줄을 표의 텍스처에 올리기. (원본 uploadTable, 유닛 2 에 묶은 채로 둔다, 그리기 줄이 프레임마다 적고 되돌려도 올린 것과 같은 줄은 올리지 않는다)
	///
	/// # 돌려줌
	/// 표의 텍스처. (짓지 못했으면 None)
	//==============================================================================
	fn upload_table(&mut self, gl: &GlContext) -> Option<GlTexture> {
		unsafe {
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE2);
			let unpack_alignment = crate::core::glstatecache::get_parameter_i32(gl, glow::UNPACK_ALIGNMENT);
			let (Some(texture), Some(uploaded_table)) = (self.table_texture, self.uploaded_table.as_mut()) else {
				crate::core::glstatecache::pixel_store_i32(gl, glow::UNPACK_ALIGNMENT, 4);
				let sampler = SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::ClampToEdge);
				let initial_data = Some(TextureData { format: TextureFormat::Rgba8Unorm, image_list: &[&self.table] });
				self.table_texture = gl.create_device_texture(&TextureDescriptor { initial_data, ..TextureDescriptor::new_plane("ScreenReflectionTable", TextureFormat::Rgba8Unorm, [REFLECTOR_TABLE_WIDTH as u32, REFLECTOR_TABLE_HEIGHT as u32], sampler) }).ok();
				crate::core::glstatecache::pixel_store_i32(gl, glow::UNPACK_ALIGNMENT, unpack_alignment);
				if self.table_texture.is_some() {
					self.uploaded_table = Some(self.table.clone());
					self.dirty_rows = None;
				}
				return self.table_texture;
			};
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(texture));
			let dirty_rows = self.dirty_rows.take();
			let Some((row_start, row_end)) = dirty_rows else {
				return Some(texture);
			};
			let read_row = |row: usize| row * REFLECTOR_TABLE_ROW_BYTE_COUNT..(row + 1) * REFLECTOR_TABLE_ROW_BYTE_COUNT;
			let is_row_changed = |row: &usize| self.table[read_row(*row)] != uploaded_table[read_row(*row)];
			let Some(row_start) = (row_start..=row_end).find(is_row_changed) else {
				return Some(texture);
			};
			let row_end = (row_start..=row_end).rev().find(is_row_changed).unwrap_or(row_start);
			let byte_range = row_start * REFLECTOR_TABLE_ROW_BYTE_COUNT..(row_end + 1) * REFLECTOR_TABLE_ROW_BYTE_COUNT;
			uploaded_table[byte_range.clone()].copy_from_slice(&self.table[byte_range.clone()]);
			crate::core::glstatecache::pixel_store_i32(gl, glow::UNPACK_ALIGNMENT, 4);
			gl.write_device_texture(texture, &TextureRegion { level: 0, layer: 0, origin: [0, row_start as u32], size: [REFLECTOR_TABLE_WIDTH as u32, (row_end - row_start + 1) as u32] }, TextureFormat::Rgba8Unorm, &self.table[byte_range], REFLECTOR_TABLE_ROW_BYTE_COUNT);
			crate::core::glstatecache::pixel_store_i32(gl, glow::UNPACK_ALIGNMENT, unpack_alignment);
			Some(texture)
		}
	}

	//==============================================================================
	/// 그리기. (원본 draw, 씬 판을 풀고, 거친 것이 있으면 흐린 씬 판을 짓고, 광선을 걷고, 지금 묶인 씬 판에 섞는다)
	/// - 프레임버퍼, 뷰포트, 프로그램, 버텍스 어레이, 고른 유닛, 섞기, 깊이, 면 버리기, 가위 상태는 부르기 전으로 돌린다. 유닛 0 ~ 6 의 2D 텍스처 묶음은 푼다.
	///
	/// # 돌려줌
	/// 그렸으면 true.
	//==============================================================================
	#[allow(clippy::too_many_arguments)]
	pub(crate) fn draw(&mut self, gl: &GlContext, line_target: &LineTarget, view_matrix: &Matrix4, projection_matrix: &Matrix4, scene_render_target: &RenderTarget, settings: &ScreenReflectionSettings, is_alpha_output_enabled: bool) -> bool {
		let width = line_target.width;
		let height = line_target.height;
		let cell_width = ((width as f64 * settings.resolution_scale).ceil() as i32).max(1);
		let cell_height = ((height as f64 * settings.resolution_scale).ceil() as i32).max(1);
		let is_reduced = cell_width != width || cell_height != height;
		// 재질 판을 읽는 번호가 있으면 그 갈래의 패스를 쓴다.
		let material_texture = line_target.material_texture.filter(|_| self.textured_line_count > 0 && line_target.is_material_drawn);
		let is_textured = material_texture.is_some();
		if !self.ensure_passes(gl, is_reduced, is_textured) {
			return false;
		}
		let use_float_color = scene_render_target.get_use_float_color();
		unsafe {
			let previous_framebuffer = read_framebuffer_binding(gl);
			let mut viewport = [0i32; 4];
			crate::core::glstatecache::get_parameter_i32_slice(gl, glow::VIEWPORT, &mut viewport);
			let previous_program = crate::graphics3d::read_program_binding(gl);
			let previous_vertex_array = crate::graphics3d::read_vertex_array_binding(gl);
			let previous_active_texture = crate::core::glstatecache::get_parameter_i32(gl, glow::ACTIVE_TEXTURE) as u32;
			let previous_depth_mask = crate::core::glstatecache::get_parameter_bool(gl, glow::DEPTH_WRITEMASK);
			let previous_depth_function = crate::core::glstatecache::get_parameter_i32(gl, glow::DEPTH_FUNC) as u32;
			let previous_blend_function = [glow::BLEND_SRC_RGB, glow::BLEND_DST_RGB, glow::BLEND_SRC_ALPHA, glow::BLEND_DST_ALPHA].map(|name| crate::core::glstatecache::get_parameter_i32(gl, name) as u32);
			let capability_list = [glow::DEPTH_TEST, glow::BLEND, glow::CULL_FACE, glow::SCISSOR_TEST].map(|capability| (capability, crate::core::glstatecache::is_enabled(gl, capability)));
			let set_capability = |capability: u32, is_enabled: bool| {
				if is_enabled {
					crate::core::glstatecache::enable(gl, capability);
				}
				else {
					crate::core::glstatecache::disable(gl, capability);
				}
			};
			for (capability, _) in capability_list {
				crate::core::glstatecache::disable(gl, capability);
			}
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);

			// 1. 판. (비친 색은 선의 판 크기, 맞은 화소는 선의 판 x 해상도 배율, 짓지 못하면 그리지 않는다)
			ScreenReflectionEffect::update_target(gl, &mut self.target, width, height, use_float_color, 1, false);
			if is_reduced {
				ScreenReflectionEffect::update_target(gl, &mut self.hit_target, cell_width, cell_height, false, 1, true);
			}
			// 2. 지금까지 그린 씬. (멀티샘플이면 푼다, 이어 그리니 멀티샘플 판을 버리지 않는다)
			let is_target_ready = self.target.is_some() && (!is_reduced || self.hit_target.is_some());
			if is_target_ready {
				scene_render_target.resolve_with_attachment_kept(gl, true);
			}
			let is_multisampled = scene_render_target.get_sample_count() > 1;
			let blur_texture = if is_target_ready && self.rough_line_count > 0 { self.draw_blur(gl, scene_render_target, viewport, use_float_color) } else { None };
			let table_texture = if is_target_ready { self.upload_table(gl) } else { None };
			let passes = if is_textured { &self.textured_passes } else { &self.passes };
			let is_drawn = match (self.target.as_ref().filter(|_| is_target_ready), passes.blend_pass.as_ref(), table_texture) {
				(Some(target), Some(blend_pass), Some(table_texture)) => {
					// 3. 광선 걷기. (줄인 판이면 맞은 화소만 찾고, 온 해상도의 되찾기가 색을 읽는다)
					let view_elements = view_matrix.get_elements();
					let projection_elements = projection_matrix.get_elements();
					let inverse_projection_matrix = Matrix4::create_inverse(projection_matrix);
					let scene_texture = scene_render_target.get_color_texture(0);
					let scene_width = scene_render_target.get_width() as f64;
					let scene_height = scene_render_target.get_height() as f64;
					let bind_common = |pass: &FullscreenPass, texture_list: &[(&str, Option<GlTexture>)]| {
						pass.use_program(gl);
						let material_list = [("materialTexture", material_texture)];
						for (unit, (name, texture)) in [("lineTexture", Some(line_target.line_texture)), ("depthTexture", Some(line_target.depth_texture)), ("reflectorTexture", Some(table_texture))].iter().chain(texture_list.iter()).chain(material_list.iter().filter(|_| is_textured)).enumerate() {
							crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + unit as u32);
							crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, *texture);
							gl.uniform_1_i32(pass.get_uniform_location(gl, name).as_ref(), unit as i32);
						}
						if is_textured {
							gl.uniform_1_f64(pass.get_uniform_location(gl, "maximumRoughness").as_ref(), settings.maximum_roughness);
						}
						gl.uniform_matrix_4_f32_slice(pass.get_uniform_location(gl, "inverseProjectionMatrix").as_ref(), false, &inverse_projection_matrix.elements);
						gl.uniform_matrix_3_f32_slice(pass.get_uniform_location(gl, "viewRotation").as_ref(), false, &[view_elements[0], view_elements[1], view_elements[2], view_elements[4], view_elements[5], view_elements[6], view_elements[8], view_elements[9], view_elements[10]]);
						gl.uniform_4_f32(pass.get_uniform_location(gl, "projectionDepth").as_ref(), projection_elements[10], projection_elements[14], projection_elements[11], projection_elements[15]);
						gl.uniform_2_f64(pass.get_uniform_location(gl, "sourceSize").as_ref(), width as f64, height as f64);
						gl.uniform_2_f64(pass.get_uniform_location(gl, "sourceScale").as_ref(), width as f64 / cell_width as f64, height as f64 / cell_height as f64);
						gl.uniform_1_f64(pass.get_uniform_location(gl, "pixelScale").as_ref(), 2.0 / ((projection_elements[0] as f64).abs().max(0.000001) * width as f64));
						gl.uniform_4_f64(pass.get_uniform_location(gl, "sceneRect").as_ref(), viewport[0] as f64 / scene_width, viewport[1] as f64 / scene_height, viewport[2] as f64 / scene_width, viewport[3] as f64 / scene_height);
					};
					let bind_ray = |pass: &FullscreenPass, hit_texture: Option<GlTexture>| {
						let texture_list = [("sceneTexture", scene_texture), ("blurTexture", blur_texture.or(scene_texture)), ("hitTexture", hit_texture)];
						bind_common(pass, if hit_texture.is_some() { &texture_list } else { &texture_list[..2] });
						gl.uniform_matrix_4_f32_slice(pass.get_uniform_location(gl, "projectionMatrix").as_ref(), false, projection_elements);
						gl.uniform_1_i32(pass.get_uniform_location(gl, "maximumSteps").as_ref(), settings.maximum_steps);
						gl.uniform_1_f64(pass.get_uniform_location(gl, "thickness").as_ref(), settings.thickness.min(1000000.0));
						gl.uniform_1_f64(pass.get_uniform_location(gl, "maximumDistance").as_ref(), settings.maximum_distance.min(1000000.0));
						gl.uniform_1_f64(pass.get_uniform_location(gl, "edgeScale").as_ref(), if settings.edge_fade > 0.0 { 1.0 / settings.edge_fade } else { 0.0 });
						gl.uniform_1_f64(pass.get_uniform_location(gl, "blurScale").as_ref(), if blur_texture.is_some() { viewport[2] as f64 / width as f64 } else { 0.0 });
					};
					let hit_target = self.hit_target.as_ref().filter(|_| is_reduced);
					if let (Some(hit_target), Some(hit_pass)) = (hit_target, passes.hit_pass.as_ref()) {
						crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(hit_target.framebuffer));
						gl.clear_buffer_u32_slice(glow::COLOR, 0, &ZERO_CLEAR_INTEGER_VALUE);
						crate::core::glstatecache::viewport(gl, 0, 0, cell_width, cell_height);
						bind_ray(hit_pass, None);
						hit_pass.draw(gl);
					}
					crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(target.framebuffer));
					gl.clear_buffer_f32_slice(glow::COLOR, 0, &ZERO_CLEAR_FLOAT_VALUE);
					crate::core::glstatecache::viewport(gl, 0, 0, width, height);
					if let (Some(hit_target), Some(resolve_pass)) = (hit_target, passes.resolve_pass.as_ref()) {
						bind_ray(resolve_pass, Some(hit_target.texture));
						gl.uniform_2_f64(resolve_pass.get_uniform_location(gl, "cellCount").as_ref(), cell_width as f64, cell_height as f64);
						resolve_pass.draw(gl);
					}
					else if let Some(trace_pass) = passes.trace_pass.as_ref() {
						bind_ray(trace_pass, None);
						trace_pass.draw(gl);
					}

					// 4. 씬 판에 섞기. (덮는 번호나 멀티샘플 윤곽이 있으면 덮기, 바꾸는 번호가 있으면 바꾸기 두 걸음)
					crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, previous_framebuffer);
					crate::core::glstatecache::viewport(gl, viewport[0], viewport[1], viewport[2], viewport[3]);
					crate::core::glstatecache::active_texture(gl, glow::TEXTURE5);
					crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, None);
					// 씬은 멀티샘플 윤곽에서만 읽는다. (멀티샘플이 아니면 그 텍스처가 지금 그리는 판이라 묶지 않는다)
					bind_common(blend_pass, &[("reflectionTexture", Some(target.texture)), ("sceneTexture", if is_multisampled { scene_texture } else { Some(line_target.line_texture) })]);
					gl.uniform_1_f64(blend_pass.get_uniform_location(gl, "quantizeSteps").as_ref(), settings.quantize_steps as f64);
					gl.uniform_1_i32(blend_pass.get_uniform_location(gl, "isMultisampled").as_ref(), is_multisampled as i32);
					gl.uniform_1_i32(blend_pass.get_uniform_location(gl, "isAlphaOutput").as_ref(), is_alpha_output_enabled as i32);
					gl.uniform_1_i32(blend_pass.get_uniform_location(gl, "isColorClamped").as_ref(), !use_float_color as i32);
					set_capability(glow::SCISSOR_TEST, capability_list[3].1);
					crate::core::glstatecache::enable(gl, glow::DEPTH_TEST);
					crate::core::glstatecache::depth_func(gl, glow::LEQUAL);
					crate::core::glstatecache::depth_mask(gl, false);
					crate::core::glstatecache::enable(gl, glow::BLEND);
					let blend_step_location = blend_pass.get_uniform_location(gl, "blendStep");
					if self.line_count > self.exchanged_line_count || is_multisampled {
						// 알파를 나르면 덮은 몫을 곱한다. (빈 곳과 멀티샘플 가장자리의 빈 표본에는 더하지 않는다) 알파는 그대로다.
						gl.uniform_1_i32(blend_step_location.as_ref(), 0);
						crate::core::glstatecache::blend_func_separate(gl, if is_alpha_output_enabled { glow::DST_ALPHA } else { glow::ONE }, glow::ONE_MINUS_SRC_ALPHA, glow::ZERO, glow::ONE);
						blend_pass.draw(gl);
					}
					if self.exchanged_line_count > 0 {
						gl.uniform_1_i32(blend_step_location.as_ref(), 1);
						crate::core::glstatecache::blend_func_separate(gl, glow::ZERO, glow::ONE, glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
						blend_pass.draw(gl);
						gl.uniform_1_i32(blend_step_location.as_ref(), 2);
						crate::core::glstatecache::blend_func_separate(gl, glow::ONE, glow::DST_ALPHA, glow::ONE, glow::ZERO);
						blend_pass.draw(gl);
					}
					true
				}
				_ => {
					false
				}
			};

			// 5. 되돌리기.
			for unit in (0..7u32).rev() {
				crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + unit);
				crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, None);
			}
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, previous_framebuffer);
			crate::core::glstatecache::viewport(gl, viewport[0], viewport[1], viewport[2], viewport[3]);
			crate::core::glstatecache::blend_func_separate(gl, previous_blend_function[0], previous_blend_function[1], previous_blend_function[2], previous_blend_function[3]);
			crate::core::glstatecache::depth_mask(gl, previous_depth_mask);
			crate::core::glstatecache::depth_func(gl, previous_depth_function);
			for (capability, is_enabled) in capability_list {
				set_capability(capability, is_enabled);
			}
			crate::core::glstatecache::use_program(gl, previous_program);
			gl.set_device_vertex_input(previous_vertex_array);
			crate::core::glstatecache::active_texture(gl, previous_active_texture);
			is_drawn
		}
	}

	//==============================================================================
	/// 흐린 씬 판 짓기. (원본 drawBlur, 씬 판의 그리는 영역을 반으로 줄여 옮기고 밉을 짓는다, 짓지 못하면 None 이고 흐리지 않는다)
	//==============================================================================
	fn draw_blur(&mut self, gl: &GlContext, scene_render_target: &RenderTarget, viewport: [i32; 4], use_float_color: bool) -> Option<GlTexture> {
		let width = (viewport[2] / 2).max(1);
		let height = (viewport[3] / 2).max(1);
		let level_count = (width.max(height).ilog2() as i32 + 1).clamp(2, BLUR_MAXIMUM_LEVEL_COUNT);
		ScreenReflectionEffect::update_target(gl, &mut self.blur_target, width, height, use_float_color, level_count, false);
		let blur_target = self.blur_target.as_ref()?;
		let scene_framebuffer = scene_render_target.get_resolve_framebuffer();
		unsafe {
			crate::core::glstatecache::bind_framebuffer(gl, glow::READ_FRAMEBUFFER, scene_framebuffer);
			crate::core::glstatecache::bind_framebuffer(gl, glow::DRAW_FRAMEBUFFER, Some(blur_target.framebuffer));
		}
		let viewport_rect = [viewport[0], viewport[1], viewport[0] + viewport[2], viewport[1] + viewport[3]];
		gl.blit_device_target(&BlitDescriptor { is_linear: true, ..BlitDescriptor::new_color(scene_framebuffer, viewport_rect, Some(blur_target.framebuffer), [0, 0, width, height]) });
		gl.generate_device_texture_mipmap(blur_target.texture);
		Some(blur_target.texture)
	}

	//==============================================================================
	/// 지우기. (원본 destroy)
	//==============================================================================
	pub(crate) fn destroy(&mut self, gl: &GlContext) {
		for passes in [&mut self.passes, &mut self.textured_passes] {
			for pass in [passes.trace_pass.take(), passes.hit_pass.take(), passes.resolve_pass.take(), passes.blend_pass.take()].into_iter().flatten() {
				pass.destroy(gl);
			}
		}
		ScreenReflectionEffect::delete_target(gl, self.target.take());
		ScreenReflectionEffect::delete_target(gl, self.hit_target.take());
		ScreenReflectionEffect::delete_target(gl, self.blur_target.take());
		if let Some(table_texture) = self.table_texture.take() {
			gl.delete_device_texture(table_texture);
			self.uploaded_table = None;
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	//==============================================================================
	/// 셰이더 글은 원본 screenreflection.js 와 글자까지 같다. (원본 저장소가 옆에 없으면 건너뛴다)
	//==============================================================================
	#[test]
	fn screen_reflection_shaders_match_original() {
		assert_eq!((SCREEN_OUTLINE_MAXIMUM_LINE_ID + 1) as usize, REFLECTOR_TABLE_LINE_WIDTH * REFLECTOR_TABLE_HEIGHT);
		let original_path = std::env::var("VANILLA_JS_PATH").unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/../vanilla.js").to_string());
		let Ok(source) = std::fs::read_to_string(std::path::Path::new(&original_path).join("src/graphics3d/screenreflection.js")) else {
			println!("(원본 저장소가 없어 셰이더 글자 견주기는 건너뜀)");
			return;
		};
		let read_template = |name: &str, after: &str| -> String {
			let start = source.find(&format!("const {} = ", name)).expect("원본 상수");
			let text_start = start + source[start..].find(after).expect("원본 글의 처음") + after.len();
			let text_end = text_start + source[text_start..].find("`;").expect("원본 글의 끝");
			source[text_start..text_end].replace("${REFLECTOR_TABLE_LINE_WIDTH}", "128")
		};
		let common_chunk = read_template("SCREEN_REFLECTION_COMMON_CHUNK", "`");
		let ray_chunk = common_chunk.clone() + &read_template("SCREEN_REFLECTION_RAY_CHUNK", "`");
		assert_eq!(screen_reflection_common_chunk!(), common_chunk, "공용 머리가 원본과 다름");
		assert_eq!(SCREEN_REFLECTION_TRACE_FRAGMENT_SHADER, ray_chunk.clone() + &read_template("SCREEN_REFLECTION_TRACE_BODY_CHUNK", "`"), "광선 걷기 셰이더가 원본과 다름");
		assert_eq!(SCREEN_REFLECTION_RESOLVE_FRAGMENT_SHADER, ray_chunk + &read_template("SCREEN_REFLECTION_RESOLVE_FRAGMENT_SHADER", "CHUNK + `"), "되찾기 셰이더가 원본과 다름");
		assert!(source.contains("const SCREEN_REFLECTION_HIT_FRAGMENT_SHADER = SCREEN_REFLECTION_TRACE_FRAGMENT_SHADER.replace(\"#version 300 es\\n\", \"#version 300 es\\n#define REFLECTION_HIT_PIXEL\\n\");"), "줄인 판의 셰이더를 짓는 법이 원본과 다름");
		assert!(read_hit_fragment_shader().starts_with("#version 300 es\n#define REFLECTION_HIT_PIXEL\nprecision"));
		assert_eq!(SCREEN_REFLECTION_BLEND_FRAGMENT_SHADER, common_chunk + &read_template("SCREEN_REFLECTION_BLEND_FRAGMENT_SHADER", "CHUNK + `"), "섞기 셰이더가 원본과 다름");
		assert_eq!(TEXTURED_REFLECTOR_ANCHOR, read_template("TEXTURED_REFLECTOR_ANCHOR", "`"), "바꿀 자리가 원본과 다름");
		assert_eq!(TEXTURED_REFLECTOR_GLSL, read_template("TEXTURED_REFLECTOR_GLSL", "`").replace("${DIELECTRIC_REFLECTANCE}", "0.04"), "재질 판을 읽는 반사 꼴이 원본과 다름");
	}

	//==============================================================================
	/// 재질 판을 읽는 갈래는 네 셰이더 모두 반사 꼴을 화소 자리로 읽는다. (한 인자로 부르는 곳이 남지 않는다)
	//==============================================================================
	#[test]
	fn textured_shaders_read_reflector_by_pixel() {
		for source in [SCREEN_REFLECTION_TRACE_FRAGMENT_SHADER, &read_hit_fragment_shader(), SCREEN_REFLECTION_RESOLVE_FRAGMENT_SHADER, SCREEN_REFLECTION_BLEND_FRAGMENT_SHADER] {
			let textured = compose_textured_shader(source);
			assert!(textured.contains(TEXTURED_REFLECTOR_GLSL) && !textured.contains(TEXTURED_REFLECTOR_ANCHOR));
			assert_eq!(textured.matches("readReflector(").count(), source.matches("readReflector(").count());
			for call in ["readReflector(readLineId(line))", "readReflector(id)", "readReflector(sideId)", "readReflector(readLineId(surfaceLine))"] {
				assert!(!textured.contains(call), "{} 가 남음", call);
			}
		}
		assert!(compose_textured_shader(SCREEN_REFLECTION_BLEND_FRAGMENT_SHADER).contains("if (!isReflecting(reflector) && !reflector.isExchanged) {"));
	}

	//==============================================================================
	/// 번호마다의 표: 센 수, 프레임에만 적은 것 되돌리기, 비우기.
	//==============================================================================
	#[test]
	fn reflector_table_counts_and_releases() {
		let mut effect = ScreenReflectionEffect::new();
		effect.set_line_reflector(0, Some(create_strength_reflector(1.0, 0.0)));
		effect.set_line_reflector(SCREEN_OUTLINE_MAXIMUM_LINE_ID + 1, Some(create_strength_reflector(1.0, 0.0)));
		assert_eq!(effect.get_line_count(), 0);
		effect.set_line_reflector(300, Some(create_strength_reflector(0.5, 0.4)));
		assert_eq!((effect.line_count, effect.rough_line_count, effect.exchanged_line_count, effect.dirty_rows), (1, 1, 0, Some((2, 2))));
		assert_eq!(effect.get_line_strength(300), 128.0 / 255.0);
		effect.hold_line_reflector(300, None);
		effect.hold_line_reflector(5, Some(ScreenReflector { is_exchanged: true, ..create_strength_reflector(1.0, 0.0) }));
		effect.hold_line_reflector(5, Some(create_strength_reflector(0.25, 0.0)));
		assert_eq!((effect.line_count, effect.rough_line_count, effect.exchanged_line_count), (1, 0, 0));
		effect.release_held_lines();
		assert_eq!((effect.line_count, effect.rough_line_count, effect.exchanged_line_count), (1, 1, 0));
		assert_eq!((effect.get_line_strength(300), effect.get_line_strength(5)), (128.0 / 255.0, 0.0));
		effect.clear_lines();
		assert_eq!((effect.line_count, effect.rough_line_count, effect.get_line_strength(300)), (0, 0, 0.0));
	}
}
