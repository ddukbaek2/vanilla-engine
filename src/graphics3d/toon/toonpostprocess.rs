//==============================================================================
//! 툰 HDR 마무리. (vanilla.js graphics3d/toon/toonpostprocess.js 의 ToonPostProcess)
//! - 실수 렌더 타겟에 그린 선형 색을 블룸, 노출, 톤매핑, 감마로 화면에 낸다.
//! - 엔진의 RenderTarget(반정밀 실수 색, 깊이), BloomEffect(또는 MultiLevelBloomEffect), FullscreenPass 를 엮는다.
//! - 사용: ToonRenderer::set_hdr_output(true) 뒤
//!   begin(gl, 바탕 선형 색) → ToonRenderer 로 그리기 → end(gl, 낼 프레임버퍼, 뷰포트)
//!   end 는 (멀티샘플이면 풀고) 블룸을 셈하고 톤매핑한 색을 낼 프레임버퍼(None 이면 화면)에 그린다. 2D 와 섞으려면 그 뒤 Graphic::restore_render_state.
//! - 생성 옵션: new_with_options(gl, 너비, 높이, ToonPostProcessOptions { sample_count, use_float_color, depth_bits, use_depth_texture, color_space }) (원본 생성자의 options, new 는 기본 옵션으로 지금과 같은 RGBA16F, 깊이 16, 멀티샘플 없음)
//!   sample_count 가 2 이상이면 씬을 멀티샘플(MSAA) 렌더버퍼에 그리고 end 앞에서 텍스처로 푼다. 기기가 받는 수로 줄인다. (get_sample_count, set_sample_count)
//!   depth_bits 24 는 깊이 24 비트. (먼 면이 먼 장면) use_depth_texture 는 씬 깊이를 텍스처로 남긴다. (set_lit_area 가 쓴다)
//! - 색 공간: 씬 렌더 타겟에는 선형 색을 쓴다. (ToonRenderer::set_hdr_output(true), ToonScreenOutline::set_hdr_output(true), ToonVfx 색도 선형으로 본다)
//!   감마를 건 색 g 를 실수 판에 쓰고 합성에서 g^2.2 로 되돌리던 게임은 그 값을 미리 선형으로 바꿔 넘긴다. 색은 c^2.2, 감마 쪽에서 곱하던 밝기 배 k 는 선형 k^2.2 다.
//!   (예: 1.37 은 선형 2, 1.6 은 2.81, 2.08 은 5, 밝기 1.6 에 배 1.6 이면 (1.6 x 1.6)^2.2 = 7.9) 블룸 문턱과 무릎은 선형 밝기다.
//!   이 예는 감마 쪽(감마를 건 색 g)에서 곱하던 배일 때만 맞다. 선형 색에 곱하던 배와 블룸 문턱, 무릎처럼 처음부터 선형인 값은 바꾸지 않고 그대로 넘긴다.
//! - 실수 판을 못 쓰는 기기: use_float_color(기본 true)여도 is_float_color_supported 가 false 면 RGBA8 판으로 짓는다. (get_use_float_color 가 false)
//!   그때와 use_float_color: false 는 LDR 길이다. 씬에는 화면 색(감마를 건 색, ToonRenderer::set_hdr_output(false))을 그리고, 합성은 톤매핑과 감마 없이 블룸을 더해 색 보정만 건다.
//! - 캔버스 antialias: 이 후처리가 자기 MSAA 판(sample_count)에 그리므로 쓰는 게임은 EngineConfiguration::antialias 를 false 로 짓는다.
//!   true 면 캔버스 자체가 MSAA 라 화면에 옮기는 패스와 UI 가 표본마다 섞여 값이 더 든다. (맥미니 2560x1440 툰 후처리 장면 GPU 처리량 6.89 → 6.49 ms, 끈 판 6.81 → 5.22 ms, 원본 같은 장면에서 잰 값)
//!   예: engine_configuration.antialias = false;
//! - 블룸: 기본은 반 해상도 9 탭 가우시안(BloomEffect, 문턱 0.9 ~ 1.6, 주고받는 판 RGBA8, set_bloom_float_color 로 RGBA16F).
//!   set_bloom_levels(gl, 단 수, 문턱, 무릎) 로 단 수를 1 이상 주면 MultiLevelBloomEffect(반씩 줄였다 천막 꼴로 키우며 더함, 씬과 같은 정밀도의 판)로 바꾼다. 0 이면 기본으로 돌린다. 세기는 set_bloom 이 둘 다에 쓴다.
//! - 톤매핑은 ACES 근사(Krzysztof Narkowicz 2016, 원문이 CC0 또는 MIT 로 쓰게 함)다. 노출(set_exposure)을 곱한 뒤 매핑하고 sRGB 감마를 건다.
//! - 색 보정: 감마를 건 뒤 밝기(set_brightness, 밝힌 자리 set_lit_area 안은 1 쪽으로), 채도, 색조(밝기 1 로 맞춘 색을 곱함), 안개빛(어두운 곳을 그 색 쪽으로), 대비, 가장자리 어둡게 차례로 건다. (set_color_grade, set_vignette)
//!   기본은 밝기 1, 채도 1, 대비 1, 색조 0, 안개빛 0, 가장자리 0 이라 보정이 없다.
//! - 해상도 배율: set_resolution_scale(gl, 배율) 이면 씬 판을 출력 크기 x 배율로 짓고 end 의 뷰포트로 키워(선형 거르기) 낸다. (3D 만 낮춰 그리고 UI 는 기기 화소 그대로 둘 때, 기본 1)
//! - 노드 사각형 안에 낼 때: resize(사각형 너비, 높이) → begin → 그리기(ToonRenderer 의 화면 사각형은 풀어 둔다) → end(None, [x, 드로잉 버퍼 높이 - y - 높이, 너비, 높이]).
//! - 색 공간: 톤매핑 뒤 화면 색의 곡선은 감마 색 공간(기본)은 pow(1 / 2.2), 선형 색 공간(options.color_space 나 엔진의 ColorSpace::Linear)은 sRGB 표준 곡선(IEC 61966-2-1)이다. (ToonRenderer 의 LDR 출력과 같은 곡선)
//! - 모서리 어둠(화면 공간 AO): set_ambient_occlusion(켬, 세기, 반지름, 해상도 배율, 직접 빛 몫) 로 켠다. (기본 꺼짐, 세기 0.5, 반지름 0.5 월드 길이, 반 해상도, 직접 빛 몫 0)
//!   반 해상도 GTAO(Jimenez 2016) → 가로 흐림 → 세로 흐림과 온 해상도로 키우기, 세 패스다. 흐림은 깊이와 노멀로 가장자리를 지킨다.
//!   노멀과 깊이는 화면 바깥선(ToonScreenOutline)의 선의 판을 다시 쓴다. 바깥선이 없는 장면은 선은 긋지 않고 선의 판만 그리는 get_ambient_occlusion_prepass() 를 쓴다.
//!   ToonDrawQueue::set_post_process(이것) 이면 줄이 선의 판 뒤, 몸 앞에 draw_ambient_occlusion 을 부르고 렌더러에 결과를 건다. 몸 셰이더는 바탕빛(하늘과 땅 빛)에 곱하고, 직접 빛 몫만큼 해, 채움빛, 점광의 확산과 반사광에도 곱한다. (칸을 고른 뒤라 칸 경계는 그대로, 몫 0 이면 바탕빛에만)
//! - FXAA 와 대비 적응 샤픈: set_fxaa(켬, 샤픈 세기) 로 켠다. (기본 꺼짐) 켜면 합성을 마친 화면 색을 출력 크기의 RGBA8 판에 그리고 FXAA 패스가 읽어 출력에 쓴다. 끄면 화면과 비용이 그대로다.
//! - 후처리 뒤 그리기: add_after_post_process_pass(콜백) 로 이번 프레임 end 에서 합성(톤매핑, 블룸, 색 보정)을 마친 화면 위, FXAA 앞에 그린다. (유니티 URP 의 AfterRenderingPostProcessing)
//!   씬 깊이를 붙여 장면에 가리게도, 깊이 시험을 꺼 늘 위에 보이게도 그린다. ToonDrawQueue 는 꼴의 is_drawn_after_post_process 와 단계 ToonDrawStage::AfterPostProcess 로 이 자리에 보낸다.
//! - 원본과 다른 점: GL 객체를 다시 짓는 설정(set_sample_count, set_resolution_scale, set_bloom_levels, set_bloom_float_color)은 gl 을 받고 Result 를 돌려준다.
//!   FXAA 의 판과 패스는 end 가 &self 로 처음 지으므로 RefCell 에 둔다. (원본은 객체 안 값을 바로 고친다) 짓지 못하면 그 프레임은 FXAA 없이 출력에 바로 낸다. (원본은 예외)
//!   후처리 뒤 그리기의 콜백 목록과 판, 패스도 같은 까닭으로 RefCell 과 Cell 에 둔다. 콜백은 (gl, 출력) 을 받는 FnOnce + 'static 이다. (end 가 한 번 부르고 버린다, 후처리는 수명을 갖지 않으니 쓰는 것을 옮겨 담거나 Rc 로 나눠 든다)
//!   출력은 ToonView3D 의 ToonViewOutput 이다. (원본 output 객체 { outputFramebuffer, outputViewport })
//!   그리기 줄은 렌더러와 담은 모형을 빌려 그리므로 콜백을 넣지 않고 자리만 넣고, ToonDrawQueue::end_post_process(gl, 렌더러, 낼 프레임버퍼, 뷰포트) 가 이 end 를 부르며 그 자리에서 그린다.
//!   원본은 붙인 텍스처와 렌더버퍼를 객체로 견준다. GL 이름은 지운 뒤 다시 나올 수 있어 렌더 타겟이 GL 객체를 지을 때마다 받는 번호를 함께 견준다.
//==============================================================================
use std::cell::{Cell, RefCell};

use crate::core::glcontext::GlContext;
use crate::core::gluniform::GlUniformF64;

use crate::base::matrix4::Matrix4;
use crate::core::fullscreenpass::FullscreenPass;
use crate::graphics3d::bloomeffect::BloomEffect;
use crate::graphics3d::multilevelbloomeffect::MultiLevelBloomEffect;
use crate::graphics3d::rendertarget::{RenderTarget, RenderTargetOptions};
use crate::graphics3d::{read_framebuffer_binding, read_texture_binding, GlFramebuffer, GlRenderbuffer};
use crate::core::colorspace::{add_color_space_define, read_engine_color_space, ColorSpace};
use crate::core::graphic::GlTexture;
use crate::graphics3d::toon::toonscreenoutline::{ToonLineTarget, ToonOutlineWidthUnit, ToonScreenOutline, ToonScreenOutlineOptions};
use crate::graphics3d::toon::toonview3d::ToonViewOutput;

/// 화면 공간 모서리 어둠(GTAO) 셰이더의 공용 머리. (선의 판의 노멀과 깊이를 읽는다)
/// - 깊이는 역투영 행렬로 보기 공간 자리로 되돌려 원근과 직교를 함께 받는다. 노멀은 선의 판의 팔면체 노멀(월드)을 보기 회전으로 돌린다.
/// - 반 해상도 칸 j 가 읽는 온 해상도 화소는 floor(j x 배 + 0.5) 다. (흐림과 키우기가 같은 화소를 다시 찾는다)
macro_rules! ambient_occlusion_common_chunk {
	() => {
		"#version 300 es
precision highp float;
uniform sampler2D lineTexture;
uniform sampler2D depthTexture;
uniform mat4 inverseProjectionMatrix;
uniform mat3 viewRotation;
uniform vec2 sourceSize;
uniform vec2 sourceScale;
out vec4 fragmentColor;
float readDepth(ivec2 pixel) {
	return texelFetch(depthTexture, pixel, 0).r;
}
vec3 readViewPosition(ivec2 pixel, float depth) {
	vec2 point = (vec2(pixel) + 0.5) / sourceSize;
	vec4 position = inverseProjectionMatrix * vec4(point * 2.0 - 1.0, depth * 2.0 - 1.0, 1.0);
	return position.xyz / position.w;
}
vec3 readViewNormal(ivec2 pixel) {
	vec2 folded = texelFetch(lineTexture, pixel, 0).rg * 2.0 - 1.0;
	vec3 normal = vec3(folded.x, 1.0 - abs(folded.x) - abs(folded.y), folded.y);
	float fold = max(-normal.y, 0.0);
	normal.x += normal.x >= 0.0 ? -fold : fold;
	normal.z += normal.z >= 0.0 ? -fold : fold;
	return normalize(viewRotation * normal);
}
ivec2 readSourcePixel(ivec2 cell) {
	return ivec2(floor(vec2(cell) * sourceScale + 0.5));
}
"
	};
}
/// 반 해상도 GTAO. (Jimenez, Wu, Pesce, Jarabo 2016 "Practical Realtime Strategies for Accurate Indirect Occlusion" 의 지평선 적분)
/// - 칸마다 화면 방향 조각 SLICE_COUNT 개를 돌려 양쪽으로 STEP_COUNT 걸음씩 가장 높은 지평선을 찾고, 투영한 노멀로 코사인 가중 보임을 닫힌 식으로 적분한다.
/// - 조각 각과 걸음 자리는 인터리브드 그래디언트 잡음(Jimenez 2014)으로 칸마다 흩는다. 프레임마다 바꾸지 않으니 멈춘 화면은 그대로다. (뒤의 흐림이 잡음을 지운다)
/// - 반지름 밖 표본은 0.6 반지름부터 반지름까지 줄여 가장 낮은 지평선 쪽으로 보낸다. (먼 벽이 가리지 않게)
/// - 보임을 0.96 으로 나눠 1 에서 자른다. (트인 바닥과 볼록한 면은 정확히 1 이라 화면이 그대로다)
const AMBIENT_OCCLUSION_FRAGMENT_SHADER: &str = concat!(ambient_occlusion_common_chunk!(), "
uniform vec4 projectionRow;
uniform float isPerspective;
uniform float radius;
uniform float pixelsPerUnit;
const int SLICE_COUNT = 4;
const int STEP_COUNT = 6;
const float PI = 3.14159265;
const float HALF_PI = 1.57079633;
// 트인 면의 보임이 이 값 이상이면 1 로 본다. (8 비트 팔면체 노멀과 깊이 정밀도, 조각 넷의 잡음으로 평평하거나 볼록한 면이 0.98 쯤으로 셈해지는 것을 지운다)
const float SELF_OCCLUSION_LIMIT = 0.96;
float readNoise(vec2 pixel) {
	return fract(52.9829189 * fract(dot(pixel, vec2(0.06711056, 0.00583715))));
}
float readArc(float horizon, float normalAngle) {
	return 0.25 * (-cos(2.0 * horizon - normalAngle) + cos(normalAngle) + 2.0 * horizon * sin(normalAngle));
}
void main() {
	ivec2 cell = ivec2(gl_FragCoord.xy);
	ivec2 pixel = readSourcePixel(cell);
	float depth = readDepth(pixel);
	if (depth >= 1.0) {
		fragmentColor = vec4(1.0);
		return;
	}
	vec3 position = readViewPosition(pixel, depth);
	vec3 normal = readViewNormal(pixel);
	vec3 viewVector = isPerspective > 0.5 ? normalize(-position) : vec3(0.0, 0.0, 1.0);
	float radiusPixels = min(radius * pixelsPerUnit / max(dot(projectionRow, vec4(position, 1.0)), 0.0001), sourceSize.y * 0.25);
	if (radiusPixels < 1.0) {
		fragmentColor = vec4(1.0);
		return;
	}
	float sliceNoise = readNoise(gl_FragCoord.xy);
	float stepNoise = readNoise(gl_FragCoord.yx + vec2(23.0, 61.0));
	float falloffScale = 1.0 / (radius * 0.4);
	ivec2 maximumPixel = ivec2(sourceSize) - 1;
	vec2 center = vec2(pixel);
	float visibility = 0.0;
	for (int sliceIndex = 0; sliceIndex < SLICE_COUNT; ++sliceIndex) {
		float angle = (float(sliceIndex) + sliceNoise) * (PI / float(SLICE_COUNT));
		vec2 direction = vec2(cos(angle), sin(angle));
		vec3 directionVector = vec3(direction, 0.0);
		vec3 orthoDirection = directionVector - dot(directionVector, viewVector) * viewVector;
		vec3 axis = normalize(cross(directionVector, viewVector));
		vec3 projectedNormal = normal - axis * dot(normal, axis);
		float projectedLength = length(projectedNormal);
		float cosineNormal = clamp(dot(projectedNormal, viewVector) / max(projectedLength, 0.0001), -1.0, 1.0);
		float normalAngle = (dot(orthoDirection, projectedNormal) >= 0.0 ? 1.0 : -1.0) * acos(cosineNormal);
		float lowCosine0 = cos(normalAngle + HALF_PI);
		float lowCosine1 = cos(normalAngle - HALF_PI);
		float horizonCosine0 = lowCosine0;
		float horizonCosine1 = lowCosine1;
		for (int stepIndex = 0; stepIndex < STEP_COUNT; ++stepIndex) {
			float fraction = (float(stepIndex) + stepNoise) / float(STEP_COUNT);
			vec2 offset = direction * max(fraction * fraction * radiusPixels, float(stepIndex) + 1.0);
			ivec2 samplePixel0 = ivec2(floor(center + offset + 0.5));
			ivec2 samplePixel1 = ivec2(floor(center - offset + 0.5));
			if (all(greaterThanEqual(samplePixel0, ivec2(0))) && all(lessThanEqual(samplePixel0, maximumPixel))) {
				vec3 delta = readViewPosition(samplePixel0, readDepth(samplePixel0)) - position;
				float deltaLength = length(delta);
				float weight = clamp((radius - deltaLength) * falloffScale, 0.0, 1.0);
				horizonCosine0 = max(horizonCosine0, mix(lowCosine0, dot(delta, viewVector) / max(deltaLength, 0.0001), weight));
			}
			if (all(greaterThanEqual(samplePixel1, ivec2(0))) && all(lessThanEqual(samplePixel1, maximumPixel))) {
				vec3 delta = readViewPosition(samplePixel1, readDepth(samplePixel1)) - position;
				float deltaLength = length(delta);
				float weight = clamp((radius - deltaLength) * falloffScale, 0.0, 1.0);
				horizonCosine1 = max(horizonCosine1, mix(lowCosine1, dot(delta, viewVector) / max(deltaLength, 0.0001), weight));
			}
		}
		float horizon0 = normalAngle + min(acos(clamp(horizonCosine0, -1.0, 1.0)) - normalAngle, HALF_PI);
		float horizon1 = normalAngle + max(-acos(clamp(horizonCosine1, -1.0, 1.0)) - normalAngle, -HALF_PI);
		visibility += projectedLength * (readArc(horizon0, normalAngle) + readArc(horizon1, normalAngle));
	}
	fragmentColor = vec4(clamp(visibility / (float(SLICE_COUNT) * SELF_OCCLUSION_LIMIT), 0.0, 1.0), 0.0, 0.0, 1.0);
}
");
/// 가장자리 지키는 흐림의 무게. (탭 자리가 가운데의 접평면에서 떨어진 거리와 두 노멀의 각으로, Kopf 2007 joint bilateral 꼴)
macro_rules! ambient_occlusion_weight_chunk {
	() => {
		"
uniform float planeTolerance;
uniform sampler2D occlusionTexture;
uniform vec2 occlusionSize;
float readTapWeight(vec3 position, vec3 normal, ivec2 cell, out float occlusion) {
	ivec2 clampedCell = clamp(cell, ivec2(0), ivec2(occlusionSize) - 1);
	occlusion = texelFetch(occlusionTexture, clampedCell, 0).r;
	ivec2 pixel = readSourcePixel(clampedCell);
	float depth = readDepth(pixel);
	if (depth >= 1.0) {
		return 0.0;
	}
	vec3 tapPosition = readViewPosition(pixel, depth);
	float planeDistance = abs(dot(tapPosition - position, normal)) / planeTolerance;
	float normalWeight = pow(max(dot(readViewNormal(pixel), normal), 0.0), 8.0);
	return exp(-planeDistance * planeDistance) * normalWeight;
}
"
	};
}
/// 가로, 세로 흐림. (반 해상도, 가우스 7 탭, 방향은 blurDirection)
const AMBIENT_OCCLUSION_BLUR_FRAGMENT_SHADER: &str = concat!(ambient_occlusion_common_chunk!(), ambient_occlusion_weight_chunk!(), "
uniform ivec2 blurDirection;
const float GAUSSIAN_WEIGHTS[4] = float[4](1.0, 0.8, 0.45, 0.2);
void main() {
	ivec2 cell = ivec2(gl_FragCoord.xy);
	ivec2 pixel = readSourcePixel(cell);
	float depth = readDepth(pixel);
	if (depth >= 1.0) {
		fragmentColor = vec4(1.0);
		return;
	}
	vec3 position = readViewPosition(pixel, depth);
	vec3 normal = readViewNormal(pixel);
	float occlusionSum = 0.0;
	float weightSum = 0.0;
	for (int offset = -3; offset <= 3; ++offset) {
		float occlusion;
		float weight = GAUSSIAN_WEIGHTS[abs(offset)] * readTapWeight(position, normal, cell + blurDirection * offset, occlusion);
		occlusionSum += occlusion * weight;
		weightSum += weight;
	}
	fragmentColor = vec4(weightSum > 0.0001 ? occlusionSum / weightSum : 1.0, 0.0, 0.0, 1.0);
}
");
/// 온 해상도로 키우기. (화소에서 가까운 반 해상도 2 x 2 칸을 쌍선형 무게에 화소의 깊이와 노멀로 고른 무게를 곱해 섞는다, 세기를 걸고 깊이 24 비트를 gba 에)
/// - 가로와 세로 흐림은 반 해상도에서 끝났으니 온 해상도 화소는 탭 넷만 읽는다. (유니티 URP 의 SSAO 처럼 흐림은 줄인 판에서, 키울 때는 깊이를 보는 쌍선형)
/// - 몸 셰이더가 제 깊이와 견주어 같은 면일 때만 읽는다. (비치는 것, 선의 판에 없는 것은 어둡히지 않는다)
const AMBIENT_OCCLUSION_UPSAMPLE_FRAGMENT_SHADER: &str = concat!(ambient_occlusion_common_chunk!(), ambient_occlusion_weight_chunk!(), "
uniform float intensity;
vec3 packDepth(float depth) {
	float value = floor(depth * 16777215.0 + 0.5);
	float high = floor(value / 65536.0);
	float middle = floor((value - high * 65536.0) / 256.0);
	return vec3(high, middle, value - high * 65536.0 - middle * 256.0) / 255.0;
}
void main() {
	ivec2 pixel = ivec2(gl_FragCoord.xy);
	float depth = readDepth(pixel);
	if (depth >= 1.0) {
		fragmentColor = vec4(1.0);
		return;
	}
	vec3 position = readViewPosition(pixel, depth);
	vec3 normal = readViewNormal(pixel);
	vec2 point = (gl_FragCoord.xy - 0.5) / sourceScale;
	ivec2 baseCell = ivec2(floor(point));
	vec2 fraction = point - vec2(baseCell);
	float occlusionSum = 0.0;
	float weightSum = 0.0;
	for (int index = 0; index < 4; ++index) {
		ivec2 corner = ivec2(index & 1, index >> 1);
		float bilinear = (corner.x == 1 ? fraction.x : 1.0 - fraction.x) * (corner.y == 1 ? fraction.y : 1.0 - fraction.y);
		float occlusion;
		float weight = (bilinear + 0.0001) * readTapWeight(position, normal, baseCell + corner, occlusion);
		occlusionSum += occlusion * weight;
		weightSum += weight;
	}
	float visibility = weightSum > 0.0001 ? occlusionSum / weightSum : 1.0;
	fragmentColor = vec4(1.0 - intensity * (1.0 - visibility), packDepth(depth));
}
");

// 판을 덮어쓰기 앞에 비울 값. (옛 내용을 읽어 들이지 않게 하는 비우기. invalidate_framebuffer 는 아이패드와 아이폰 사파리에서 프레임마다 수 ~ 수십 ms 가 붙어 쓰지 않는다, 원본 ZERO_CLEAR_FLOAT_VALUE)
const ZERO_CLEAR_FLOAT_VALUE: [f32; 4] = [0.0; 4];
/// 합성 프래그먼트 셰이더. (씬에 블룸을 더해 HDR 길은 노출, 톤매핑, 감마를 걸고 LDR 길은 그대로 자른 뒤, 밝기(밝힌 자리 안은 1 쪽으로), 채도, 색조, 안개빛, 대비, 가장자리 어둡게 차례로 건다)
const COMPOSITE_FRAGMENT_SHADER: &str = "#version 300 es
precision highp float;
in vec2 fragmentTextureCoordinate;
uniform sampler2D sceneTexture;
uniform sampler2D bloomTexture;
uniform sampler2D depthTexture;
uniform float bloomStrength;
uniform float exposure;
uniform float hdrInput;
uniform float brightness;
uniform vec4 litCenter;
uniform float litInnerRadius;
uniform mat4 inverseViewProjectionMatrix;
uniform float saturation;
uniform float contrast;
uniform vec3 toneColor;
uniform float toneAmount;
uniform vec3 hazeColor;
uniform float hazeAmount;
uniform float vignetteStrength;
out vec4 fragmentColor;
vec3 mapTone(vec3 color) {
	color *= exposure;
	return clamp((color * (2.51 * color + 0.03)) / (color * (2.43 * color + 0.59) + 0.14), 0.0, 1.0);
}
#ifdef VANILLA_COLOR_SPACE_LINEAR
vec3 toOutput(vec3 color) {
	return mix(color * 12.92, 1.055 * pow(color, vec3(1.0 / 2.4)) - 0.055, step(vec3(0.0031308), color));
}
#endif
void main() {
	vec3 scene = texture(sceneTexture, fragmentTextureCoordinate).rgb;
	vec3 bloom = texture(bloomTexture, fragmentTextureCoordinate).rgb;
#ifdef VANILLA_COLOR_SPACE_LINEAR
	vec3 color = hdrInput > 0.5 ? toOutput(mapTone(scene + bloom * bloomStrength)) : clamp(scene + bloom * bloomStrength, 0.0, 1.0);
#else
	vec3 color = hdrInput > 0.5 ? pow(mapTone(scene + bloom * bloomStrength), vec3(1.0 / 2.2)) : clamp(scene + bloom * bloomStrength, 0.0, 1.0);
#endif
	float localBrightness = brightness;
	if (litCenter.w > 0.0) {
		float depth = texture(depthTexture, fragmentTextureCoordinate).r;
		vec4 worldPoint = inverseViewProjectionMatrix * vec4(fragmentTextureCoordinate * 2.0 - 1.0, depth * 2.0 - 1.0, 1.0);
		float litDistance = length(worldPoint.xz / worldPoint.w - litCenter.xz);
		localBrightness = mix(brightness, 1.0, 1.0 - smoothstep(litInnerRadius, litCenter.w, litDistance));
	}
	color *= localBrightness;
	float luminance = dot(color, vec3(0.2126, 0.7152, 0.0722));
	color = mix(vec3(luminance), color, saturation);
	color = mix(color, color * toneColor, toneAmount);
	color = mix(color, hazeColor, hazeAmount * (1.0 - luminance));
	color = (color - 0.5) * contrast + 0.5;
	vec2 centered = fragmentTextureCoordinate * 2.0 - 1.0;
	color *= 1.0 - vignetteStrength * smoothstep(0.45, 1.42, length(centered));
	fragmentColor = vec4(clamp(color, 0.0, 1.0), 1.0);
}
";

/// FXAA 와 대비 적응 샤픈 셰이더. (원본 FXAA_FRAGMENT_SHADER, 예제 toonshading 의 FXAA_FRAGMENTSHADER_SOURCE 를 그대로 옮김, 톤매핑과 색 곡선을 마친 화면 색에 건다, 글자까지 원본과 같다)
/// - FXAA 는 휘도 대비로 끝 방향을 찾아 그 방향으로 두 번 섞는다. (NVIDIA FXAA 의 가벼운 꼴, 방향 줄임 1/8, 최소 1/128, 최대 8 텍셀)
/// - sharpenStrength 가 0 보다 크면 FXAA 뒤에 이웃 넷의 대비에 맞춰 날을 세운다. (AMD FidelityFX CAS 와 같은 뜻의 대비 적응 샤픈)
const FXAA_FRAGMENT_SHADER: &str = "#version 300 es
precision highp float;
in vec2 fragmentTextureCoordinate;
uniform sampler2D sourceTexture;
uniform vec2 texelSize;
uniform float sharpenStrength;
out vec4 fragmentColor;

float luminance(vec3 color) {
	return dot(color, vec3(0.299, 0.587, 0.114));
}

vec3 sharpen(vec3 color, vec2 coordinate) {
	vec3 north = texture(sourceTexture, coordinate + vec2(0.0, -1.0) * texelSize).rgb;
	vec3 south = texture(sourceTexture, coordinate + vec2(0.0, 1.0) * texelSize).rgb;
	vec3 west = texture(sourceTexture, coordinate + vec2(-1.0, 0.0) * texelSize).rgb;
	vec3 east = texture(sourceTexture, coordinate + vec2(1.0, 0.0) * texelSize).rgb;
	vec3 minimumColor = min(color, min(min(north, south), min(west, east)));
	vec3 maximumColor = max(color, max(max(north, south), max(west, east)));
	vec3 contrast = min(minimumColor, 1.0 - maximumColor) / max(maximumColor, vec3(0.001));
	vec3 weight = sqrt(clamp(contrast, 0.0, 1.0)) * sharpenStrength;
	vec3 sharpened = (color + (north + south + west + east) * weight) / (1.0 + 4.0 * weight);
	return mix(color, color * 2.0 - sharpened, weight);
}

void main() {
	vec3 colorNorthWest = texture(sourceTexture, fragmentTextureCoordinate + vec2(-1.0, -1.0) * texelSize).rgb;
	vec3 colorNorthEast = texture(sourceTexture, fragmentTextureCoordinate + vec2(1.0, -1.0) * texelSize).rgb;
	vec3 colorSouthWest = texture(sourceTexture, fragmentTextureCoordinate + vec2(-1.0, 1.0) * texelSize).rgb;
	vec3 colorSouthEast = texture(sourceTexture, fragmentTextureCoordinate + vec2(1.0, 1.0) * texelSize).rgb;
	vec3 colorCenter = texture(sourceTexture, fragmentTextureCoordinate).rgb;
	float lumaNorthWest = luminance(colorNorthWest);
	float lumaNorthEast = luminance(colorNorthEast);
	float lumaSouthWest = luminance(colorSouthWest);
	float lumaSouthEast = luminance(colorSouthEast);
	float lumaCenter = luminance(colorCenter);
	float lumaMinimum = min(lumaCenter, min(min(lumaNorthWest, lumaNorthEast), min(lumaSouthWest, lumaSouthEast)));
	float lumaMaximum = max(lumaCenter, max(max(lumaNorthWest, lumaNorthEast), max(lumaSouthWest, lumaSouthEast)));

	vec2 direction;
	direction.x = -((lumaNorthWest + lumaNorthEast) - (lumaSouthWest + lumaSouthEast));
	direction.y = ((lumaNorthWest + lumaSouthWest) - (lumaNorthEast + lumaSouthEast));
	float directionReduce = max((lumaNorthWest + lumaNorthEast + lumaSouthWest + lumaSouthEast) * (0.25 * 0.125), 1.0 / 128.0);
	float reciprocalDirectionMinimum = 1.0 / (min(abs(direction.x), abs(direction.y)) + directionReduce);
	direction = min(vec2(8.0), max(vec2(-8.0), direction * reciprocalDirectionMinimum)) * texelSize;

	vec3 colorA = 0.5 * (texture(sourceTexture, fragmentTextureCoordinate + direction * (1.0 / 3.0 - 0.5)).rgb + texture(sourceTexture, fragmentTextureCoordinate + direction * (2.0 / 3.0 - 0.5)).rgb);
	vec3 colorB = colorA * 0.5 + 0.25 * (texture(sourceTexture, fragmentTextureCoordinate + direction * -0.5).rgb + texture(sourceTexture, fragmentTextureCoordinate + direction * 0.5).rgb);
	float lumaB = luminance(colorB);
	vec3 color = (lumaB < lumaMinimum || lumaB > lumaMaximum) ? colorA : colorB;
	if (sharpenStrength > 0.0) {
		color = sharpen(color, fragmentTextureCoordinate);
	}
	fragmentColor = vec4(color, 1.0);
}
";

/// 후처리 뒤 그리기 자리의 마지막 옮기기 셰이더. (원본 AFTER_POST_PROCESS_COPY_FRAGMENT_SHADER, FXAA 를 끈 때 끝 화면 판을 출력 뷰포트로 선형 거르기로 옮긴다, 알파는 합성처럼 1)
const AFTER_POST_PROCESS_COPY_FRAGMENT_SHADER: &str = "#version 300 es
precision highp float;
in vec2 fragmentTextureCoordinate;
uniform sampler2D sourceTexture;
out vec4 fragmentColor;
void main() {
	fragmentColor = vec4(texture(sourceTexture, fragmentTextureCoordinate).rgb, 1.0);
}
";

//==============================================================================
/// 후처리 뒤 그리기 콜백. (gl, 출력, 원본 addAfterPostProcessPass 의 (webGL2RenderingContext, output) => void)
/// - 출력은 지금 묶인 끝 화면 프레임버퍼와 그 뷰포트 [0, 0, 너비, 높이] 다. (ToonView3D 그리기 함수의 출력과 같은 꼴)
//==============================================================================
pub type ToonAfterPostProcessCallback = Box<dyn FnOnce(&GlContext, ToonViewOutput)>;

//==============================================================================
/// 후처리 뒤 그리기 하나. (원본 #afterPostProcessPassList 의 칸)
//==============================================================================
enum AfterPostProcessPass {
	/// add_after_post_process_pass 로 넣은 콜백.
	Callback(ToonAfterPostProcessCallback),
	/// 그리기 줄의 자리. (ToonDrawQueue::draw 가 넣고 ToonDrawQueue::end_post_process 가 그 자리에서 그린다)
	DrawQueue,
}

//==============================================================================
/// 후처리 뒤 그리기 프레임버퍼에 붙인 깊이. (원본 #afterPostProcessDepthAttachment)
//==============================================================================
#[derive(Clone, Copy, PartialEq, Eq)]
enum AfterPostProcessDepth {
	/// 씬 깊이가 없다. (GL 객체를 짓지 못한 판)
	None,
	/// 씬 깊이 텍스처. (use_depth_texture, 멀티샘플이면 end 앞의 풂이 이미 채웠다)
	Texture(GlTexture),
	/// 씬 판의 깊이 렌더버퍼. (멀티샘플 없음)
	Renderbuffer(GlRenderbuffer),
	/// 멀티샘플 씬 깊이를 푼 렌더버퍼와 [너비, 높이], 내부 포맷.
	Resolved(GlRenderbuffer, [i32; 2], u32),
}

//==============================================================================
/// 후처리 뒤 그리기 프레임버퍼에 붙인 것. (원본 #afterPostProcessColorTexture, #afterPostProcessDepthAttachment, 렌더 타겟이 GL 객체를 지은 번호를 함께 견준다)
//==============================================================================
#[derive(Clone, Copy, PartialEq, Eq)]
struct AfterPostProcessAttachment {
	color_texture: Option<GlTexture>,
	depth: AfterPostProcessDepth,
	finish_resource_serial: u64,
	scene_resource_serial: u64,
}

//==============================================================================
/// 후처리 뒤 그리기의 콜백을 부르는 동안 들고, 끝나면(패닉해도) 넣은 것을 비우고 출력 상태를 되돌리는 가드. (원본 drawAfterPostProcess 의 finally)
//==============================================================================
struct AfterPostProcessRestoreGuard<'a> {
	post_process: &'a ToonPostProcess,
	gl: &'a GlContext,
	output_framebuffer: Option<GlFramebuffer>,
	viewport: [i32; 4],
	/// end 에 들어올 때 가위가 켜져 있었는지. (출력에 다시 건다)
	is_scissor_test_enabled: bool,
}

impl Drop for AfterPostProcessRestoreGuard<'_> {
	//==============================================================================
	/// 넣은 것을 비우고, 출력의 프레임버퍼와 뷰포트를 묶고, 깊이 시험과 섞기를 끄고, 가위를 되돌린다.
	//==============================================================================
	fn drop(&mut self) {
		self.post_process.after_post_process_pass_list.borrow_mut().clear();
		let gl = self.gl;
		let viewport = self.viewport;
		unsafe {
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, self.output_framebuffer);
			crate::core::glstatecache::viewport(gl, viewport[0], viewport[1], viewport[2], viewport[3]);
			crate::core::glstatecache::disable(gl, glow::DEPTH_TEST);
			crate::core::glstatecache::disable(gl, glow::BLEND);
			if self.is_scissor_test_enabled {
				crate::core::glstatecache::enable(gl, glow::SCISSOR_TEST);
			}
		}
	}
}

//==============================================================================
/// 생성 옵션. (원본 생성자의 options, 기본값은 멀티샘플 없음 / 실수 판 / 깊이 16 / 깊이 텍스처 없음)
///
/// # 예제
/// 멀티샘플 넷에 깊이 24 비트 옵션
/// ```rust
/// use vanilla::ToonPostProcessOptions;
///
/// let options = ToonPostProcessOptions { sample_count: 4, depth_bits: 24, ..ToonPostProcessOptions::default() };
/// assert!(options.use_float_color);
/// assert!(!options.use_depth_texture);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToonPostProcessOptions {
	/// 멀티샘플 표본 수. (2 밑이면 없음)
	pub sample_count: i32,
	/// 실수 판을 쓸지. (기기가 못 쓰면 false 로 짓는다)
	pub use_float_color: bool,
	/// 깊이 렌더버퍼 비트 수. (16 이나 24)
	pub depth_bits: i32,
	/// 씬 깊이를 텍스처로 남길지. (set_lit_area)
	pub use_depth_texture: bool,
	/// 색 공간. (원본 colorSpace, 기본은 엔진의 색 공간, ToonRenderer 와 같은 값)
	pub color_space: ColorSpace,
}

impl Default for ToonPostProcessOptions {
	//==============================================================================
	/// 기본 옵션. (멀티샘플 없음, 실수 판, 깊이 16, 깊이 텍스처 없음, 엔진의 색 공간)
	//==============================================================================
	fn default() -> ToonPostProcessOptions {
		ToonPostProcessOptions { sample_count: 0, use_float_color: true, depth_bits: 16, use_depth_texture: false, color_space: read_engine_color_space() }
	}
}

//==============================================================================
/// 밝힌 자리. (가운데, 안쪽과 바깥 반지름, 보기와 투영의 역행렬)
//==============================================================================
#[derive(Clone, Copy, Debug)]
struct LitArea {
	center: [f64; 3],
	inner_radius: f64,
	outer_radius: f64,
	inverse_view_projection_matrix: Matrix4,
}

//==============================================================================
/// 툰 HDR 마무리. (머리말 참고)
///
/// # 예제
/// 툰 장면을 실수 판에 그리고 블룸과 톤매핑으로 내기
/// ```rust,no_run
/// use vanilla::{create_sphere_geometry, Camera3D, Matrix4, MeshBuilder, ToonDrawOptions, ToonPartOptions, ToonPostProcess, ToonPostProcessOptions, ToonRenderer, Vector3};
///
/// fn draw_glowing_ball(gl: &vanilla::GlContext, width: i32, height: i32) -> Result<(), String> {
/// 	let mut post_process = ToonPostProcess::new_with_options(gl, width, height, ToonPostProcessOptions { sample_count: 4, ..ToonPostProcessOptions::default() })?;
/// 	post_process.set_exposure(1.2);
/// 	post_process.set_bloom(true, 0.8, 0.9, 1.6);
/// 	let mut renderer = ToonRenderer::new(gl)?;
/// 	renderer.set_hdr_output(post_process.get_use_float_color());
/// 	let mut builder = MeshBuilder::new();
/// 	builder.add_part(&create_sphere_geometry(0.5, 32, 20, std::f64::consts::PI), &Matrix4::create_identity(), "#ffd080", ToonPartOptions { glow: 2.0, ..ToonPartOptions::default() });
/// 	let mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("mesh failed")?;
/// 	let mut camera = Camera3D::new();
/// 	camera.set_perspective(0.8, 0.1, 100.0);
/// 	camera.set_aspect_ratio(width as f64 / height as f64);
/// 	camera.look_at(Vector3::create(0.0, 1.0, 3.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
/// 	post_process.begin(gl, [0.02, 0.02, 0.04]);
/// 	renderer.begin_frame_with_camera(gl, &camera);
/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_identity(), ToonDrawOptions::default());
/// 	renderer.end_frame(gl);
/// 	post_process.end(gl, None, [0, 0, width, height]);
/// 	Ok(())
/// }
/// ```
//==============================================================================
pub struct ToonPostProcess {
	/// 씬을 그리는 렌더 타겟. (출력 크기 x 해상도 배율, 멀티샘플이면 end 앞에서 푼다)
	scene_render_target: RenderTarget,
	bloom_effect: BloomEffect,
	/// 단 수를 주면 쓰는 다단 블룸.
	multi_level_bloom_effect: Option<MultiLevelBloomEffect>,
	composite_pass: FullscreenPass,
	/// 씬 판이 실수인지. (HDR 길)
	use_float_color: bool,
	/// 요청한 멀티샘플 표본 수. (실제 수는 씬 판의 get_sample_count)
	requested_sample_count: i32,
	depth_bits: i32,
	use_depth_texture: bool,
	/// resize 로 받은 출력 크기.
	output_width: i32,
	output_height: i32,
	resolution_scale: f64,
	exposure: f64,
	bloom_strength: f64,
	is_bloom_enabled: bool,
	/// 다단 블룸의 문턱과 무릎.
	bloom_threshold: f64,
	bloom_knee: f64,
	brightness: f64,
	/// 밝힌 자리. (깊이 텍스처가 있을 때만 쓴다)
	lit_area: Option<LitArea>,
	saturation: f64,
	contrast: f64,
	/// 밝기 1 로 맞춘 색조 곱.
	tone_color: [f64; 3],
	tone_amount: f64,
	haze_color: [f64; 3],
	haze_amount: f64,
	vignette_strength: f64,
	/// 합성 뒤 FXAA 를 거는지. (원본 #isFxaaEnabled)
	is_fxaa_enabled: bool,
	/// FXAA 뒤 대비 적응 샤픈 세기. (0 이면 없음)
	sharpen_strength: f64,
	/// FXAA 패스. (처음 켜고 낼 때 짓는다)
	fxaa_pass: RefCell<Option<FullscreenPass>>,
	/// FXAA 가 읽는 합성 결과 판. (출력 크기 RGBA8, 깊이 없음, 처음 켜고 낼 때 짓는다)
	finish_render_target: RefCell<Option<RenderTarget>>,
	/// 모서리 어둠 설정. (원본 #ambientOcclusion)
	ambient_occlusion: ToonAmbientOcclusion,
	/// 모서리 어둠의 세 패스. (모으기, 가로 흐림, 세로 흐림과 키우기, 처음 셀 때 짓는다)
	ambient_occlusion_passes: Option<[FullscreenPass; 3]>,
	/// 모서리 어둠 판. (반 해상도 둘, 온 해상도 하나)
	ambient_occlusion_target: Option<AmbientOcclusionTarget>,
	/// 바깥선이 없는 장면의 노멀과 깊이 미리 그리기. (선은 긋지 않는다)
	ambient_occlusion_prepass: Option<ToonScreenOutline>,
	/// 색 공간. (원본 #colorSpace, 생성 때 정함, 톤매핑 뒤 화면 색의 곡선, Gamma 는 pow 1 / 2.2, Linear 는 sRGB 표준 곡선)
	color_space: ColorSpace,
	/// 이번 프레임의 후처리 뒤 그리기. (원본 #afterPostProcessPassList, end 가 넣은 차례로 부르고 비운다)
	after_post_process_pass_list: RefCell<Vec<AfterPostProcessPass>>,
	/// 끝 화면 판의 색과 씬 깊이를 붙인 프레임버퍼. (원본 #afterPostProcessFramebuffer, 처음 쓸 때 짓고, 붙인 것이 바뀌면 다시 짓는다)
	after_post_process_framebuffer: Cell<Option<GlFramebuffer>>,
	/// 그 프레임버퍼에 붙인 것. (원본 #afterPostProcessColorTexture, #afterPostProcessDepthAttachment)
	after_post_process_attachment: Cell<Option<AfterPostProcessAttachment>>,
	/// 멀티샘플 씬 깊이를 푸는 렌더버퍼와 [너비, 높이], 내부 포맷. (원본 #afterPostProcessDepthRenderbuffer, #afterPostProcessDepthFormat, 깊이 텍스처 없이 멀티샘플일 때만)
	after_post_process_depth_renderbuffer: Cell<Option<(GlRenderbuffer, [i32; 2], u32)>>,
	/// FXAA 를 끈 때 끝 화면 판을 출력에 옮기는 패스. (원본 #afterPostProcessCopyPass, 처음 쓸 때 짓는다)
	after_post_process_copy_pass: RefCell<Option<FullscreenPass>>,
}

//==============================================================================
/// 모서리 어둠 설정. (원본 getAmbientOcclusion 의 { isEnabled, intensity, radius, resolutionScale, directLightingStrength })
///
/// # 예제
/// 기본값 읽기
/// ```rust
/// use vanilla::ToonAmbientOcclusion;
///
/// let ambient_occlusion = ToonAmbientOcclusion::default();
/// assert!(!ambient_occlusion.is_enabled);
/// assert_eq!((ambient_occlusion.intensity, ambient_occlusion.radius, ambient_occlusion.resolution_scale, ambient_occlusion.direct_lighting_strength), (0.5, 0.5, 0.5, 0.0));
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToonAmbientOcclusion {
	/// 켰는지.
	pub is_enabled: bool,
	/// 세기. (0 ~ 1, 0 이면 어둡히지 않는다)
	pub intensity: f64,
	/// 가리는 것을 찾는 반지름. (월드 길이)
	pub radius: f64,
	/// 셈하는 판의 해상도 배율. (0.25 ~ 1, 선의 판 크기에 곱한다)
	pub resolution_scale: f64,
	/// 직접 빛에 미치는 몫. (0 ~ 1, URP 의 Direct Lighting Strength)
	pub direct_lighting_strength: f64,
}

impl Default for ToonAmbientOcclusion {
	//==============================================================================
	/// 기본값. (꺼짐, 세기 0.5, 반지름 0.5, 반 해상도, 직접 빛 몫 0)
	//==============================================================================
	fn default() -> Self {
		ToonAmbientOcclusion { is_enabled: false, intensity: 0.5, radius: 0.5, resolution_scale: 0.5, direct_lighting_strength: 0.0 }
	}
}

//==============================================================================
/// 모서리 어둠 판. (원본 #ambientOcclusionTarget)
//==============================================================================
struct AmbientOcclusionTarget {
	occlusion_texture: GlTexture,
	occlusion_framebuffer: GlFramebuffer,
	blur_texture: GlTexture,
	blur_framebuffer: GlFramebuffer,
	result_texture: GlTexture,
	result_framebuffer: GlFramebuffer,
	width: i32,
	height: i32,
	cell_width: i32,
	cell_height: i32,
}

/// 밝기의 무게. (Rec. 709)
const LUMINANCE_WEIGHTS: [f64; 3] = [0.2126, 0.7152, 0.0722];

impl ToonPostProcess {
	//==============================================================================
	/// 생성. (화면 픽셀 크기, 기본 옵션)
	///
	/// # 인자
	/// - `gl`: 툰 렌더러와 같은 컨텍스트.
	/// - `width`: 출력 너비. (픽셀)
	/// - `height`: 출력 높이. (픽셀)
	///
	/// # 돌려줌
	/// 새 툰 HDR 마무리. 씬 렌더 타겟, 블룸, 합성 셰이더를 못 지으면 Err(오류 글).
	//==============================================================================
	pub fn new(gl: &GlContext, width: i32, height: i32) -> Result<ToonPostProcess, String> {
		ToonPostProcess::new_with_options(gl, width, height, ToonPostProcessOptions::default())
	}

	//==============================================================================
	/// 옵션을 주어 생성. (원본 new ToonPostProcess(gl, 너비, 높이, options))
	///
	/// # 인자
	/// - `gl`: 툰 렌더러와 같은 컨텍스트.
	/// - `width`: 출력 너비. (픽셀)
	/// - `height`: 출력 높이. (픽셀)
	/// - `options`: 생성 옵션. (멀티샘플 표본 수, 실수 판, 깊이 비트 16 이나 24, 깊이 텍스처, 색 공간)
	///
	/// # 돌려줌
	/// 새 툰 HDR 마무리. 씬 렌더 타겟, 블룸, 합성 셰이더를 못 지으면 Err(오류 글).
	//==============================================================================
	pub fn new_with_options(gl: &GlContext, width: i32, height: i32, options: ToonPostProcessOptions) -> Result<ToonPostProcess, String> {
		let use_float_color = options.use_float_color && ToonPostProcess::is_float_color_supported(gl);
		let depth_bits = if options.depth_bits == 24 {
			24
		}
		else {
			16
		};
		let scene_options = RenderTargetOptions { color_attachment_count: 1, use_float_color, use_depth_texture: options.use_depth_texture, sample_count: options.sample_count.max(0), depth_bits };
		let scene_render_target = RenderTarget::new(gl, width.max(1), height.max(1), true, Some(scene_options))?;
		let mut bloom_effect = BloomEffect::new(gl)?;
		bloom_effect.resize(gl, width.max(1), height.max(1))?;
		bloom_effect.set_threshold(0.9, 1.6);
		let composite_pass = FullscreenPass::new(gl, &add_color_space_define(COMPOSITE_FRAGMENT_SHADER, options.color_space))?;
		Ok(ToonPostProcess {
			scene_render_target,
			bloom_effect,
			multi_level_bloom_effect: None,
			composite_pass,
			use_float_color,
			requested_sample_count: options.sample_count.max(0),
			depth_bits,
			use_depth_texture: options.use_depth_texture,
			output_width: width.max(1),
			output_height: height.max(1),
			resolution_scale: 1.0,
			exposure: 1.0,
			bloom_strength: 0.6,
			is_bloom_enabled: true,
			bloom_threshold: 1.0,
			bloom_knee: 0.25,
			brightness: 1.0,
			lit_area: None,
			saturation: 1.0,
			contrast: 1.0,
			tone_color: [1.0; 3],
			tone_amount: 0.0,
			haze_color: [0.0; 3],
			haze_amount: 0.0,
			vignette_strength: 0.0,
			is_fxaa_enabled: false,
			sharpen_strength: 0.0,
			fxaa_pass: RefCell::new(None),
			finish_render_target: RefCell::new(None),
			ambient_occlusion: ToonAmbientOcclusion::default(),
			ambient_occlusion_passes: None,
			ambient_occlusion_target: None,
			ambient_occlusion_prepass: None,
			color_space: options.color_space,
			after_post_process_pass_list: RefCell::new(Vec::new()),
			after_post_process_framebuffer: Cell::new(None),
			after_post_process_attachment: Cell::new(None),
			after_post_process_depth_renderbuffer: Cell::new(None),
			after_post_process_copy_pass: RefCell::new(None),
		})
	}

	//==============================================================================
	/// 실수 컬러 판을 그릴 수 있는지. (웹은 EXT_color_buffer_float 나 EXT_color_buffer_half_float 가 있어야, 1 x 1 RGBA16F 를 붙인 프레임버퍼가 완성되는지)
	///
	/// # 인자
	/// - `gl`: 알아볼 컨텍스트.
	///
	/// # 돌려줌
	/// RGBA16F 판에 그릴 수 있으면 true.
	//==============================================================================
	pub fn is_float_color_supported(gl: &GlContext) -> bool {
		#[cfg(target_arch = "wasm32")]
		{
			let supported_extensions = gl.supported_extensions();
			if !supported_extensions.contains("EXT_color_buffer_float") && !supported_extensions.contains("EXT_color_buffer_half_float") {
				return false;
			}
		}
		let previous_framebuffer = read_framebuffer_binding(gl);
		let previous_texture = read_texture_binding(gl);
		unsafe {
			let Ok(test_texture) = crate::core::glstatecache::create_texture(gl) else {
				return false;
			};
			let Ok(test_framebuffer) = crate::core::glstatecache::create_framebuffer(gl) else {
				crate::core::glstatecache::delete_texture(gl, test_texture);
				return false;
			};
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(test_texture));
			gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA16F as i32, 1, 1, 0, glow::RGBA, glow::HALF_FLOAT, glow::PixelUnpackData::Slice(None));
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(test_framebuffer));
			gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(test_texture), 0);
			let is_complete = gl.check_framebuffer_status(glow::FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE;
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, previous_framebuffer);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, previous_texture);
			crate::core::glstatecache::delete_framebuffer(gl, test_framebuffer);
			crate::core::glstatecache::delete_texture(gl, test_texture);
			is_complete
		}
	}

	//==============================================================================
	/// 씬 렌더 타겟 짓기. (출력 크기 x 해상도 배율, 지금 옵션으로)
	//==============================================================================
	fn create_scene_render_target(&self, gl: &GlContext) -> Result<RenderTarget, String> {
		let options = RenderTargetOptions { color_attachment_count: 1, use_float_color: self.use_float_color, use_depth_texture: self.use_depth_texture, sample_count: self.requested_sample_count, depth_bits: self.depth_bits };
		RenderTarget::new(gl, self.read_scene_width(), self.read_scene_height(), true, Some(options))
	}

	//==============================================================================
	/// 씬 판의 너비. (출력 너비 x 해상도 배율, 1 이상)
	//==============================================================================
	fn read_scene_width(&self) -> i32 {
		((self.output_width as f64 * self.resolution_scale).round() as i32).max(1)
	}

	//==============================================================================
	/// 씬 판의 높이. (출력 높이 x 해상도 배율, 1 이상)
	//==============================================================================
	fn read_scene_height(&self) -> i32 {
		((self.output_height as f64 * self.resolution_scale).round() as i32).max(1)
	}

	//==============================================================================
	/// 크기 바꾸기. (출력 크기, 씬 판은 해상도 배율을 곱함, 같으면 그대로)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `width`: 출력 너비. (픽셀)
	/// - `height`: 출력 높이. (픽셀)
	///
	/// # 돌려줌
	/// 판을 맞췄으면 Ok. 다시 짓다 GL 객체를 못 만들면 Err(GL 의 오류 글).
	//==============================================================================
	pub fn resize(&mut self, gl: &GlContext, width: i32, height: i32) -> Result<(), String> {
		self.output_width = width.max(1);
		self.output_height = height.max(1);
		let scene_width = self.read_scene_width();
		let scene_height = self.read_scene_height();
		if self.scene_render_target.get_width() == scene_width && self.scene_render_target.get_height() == scene_height {
			return Ok(());
		}
		self.scene_render_target.resize(gl, scene_width, scene_height)?;
		self.bloom_effect.resize(gl, scene_width, scene_height)?;
		if let Some(multi_level_bloom_effect) = self.multi_level_bloom_effect.as_mut() {
			multi_level_bloom_effect.resize(gl, scene_width, scene_height)?;
		}
		Ok(())
	}

	//==============================================================================
	/// 해상도 배율 설정. (씬 판 = 출력 크기 x 배율, 0.05 ~ 4, 기본 1)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `resolution_scale`: 씬 판의 배율. (0.05 ~ 4)
	///
	/// # 돌려줌
	/// 판을 맞췄으면 Ok. 다시 짓다 GL 객체를 못 만들면 Err(GL 의 오류 글).
	//==============================================================================
	pub fn set_resolution_scale(&mut self, gl: &GlContext, resolution_scale: f64) -> Result<(), String> {
		self.resolution_scale = resolution_scale.clamp(0.05, 4.0);
		self.resize(gl, self.output_width, self.output_height)
	}

	//==============================================================================
	/// 해상도 배율 반환.
	///
	/// # 돌려줌
	/// 씬 판의 배율.
	//==============================================================================
	pub fn get_resolution_scale(&self) -> f64 {
		self.resolution_scale
	}

	//==============================================================================
	/// 멀티샘플 표본 수 설정. (2 밑이면 없음, 바뀌면 씬 판을 다시 짓는다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `sample_count`: 멀티샘플 표본 수. (2 밑이면 멀티샘플 없음)
	///
	/// # 돌려줌
	/// 같은 수거나 씬 판을 다시 지었으면 Ok. 새 판을 못 지으면 Err(GL 의 오류 글, 앞의 판은 그대로 둔다).
	//==============================================================================
	pub fn set_sample_count(&mut self, gl: &GlContext, sample_count: i32) -> Result<(), String> {
		let safe_sample_count = sample_count.max(0);
		if safe_sample_count == self.requested_sample_count {
			return Ok(());
		}
		self.requested_sample_count = safe_sample_count;
		let scene_render_target = self.create_scene_render_target(gl)?;
		self.scene_render_target.destroy(gl);
		self.scene_render_target = scene_render_target;
		Ok(())
	}

	//==============================================================================
	/// 실제로 쓰는 멀티샘플 표본 수 반환. (0 이면 없음)
	///
	/// # 돌려줌
	/// 씬 판이 실제로 쓰는 표본 수. (기기가 받는 수로 줄인 것, 0 이면 없음)
	//==============================================================================
	pub fn get_sample_count(&self) -> i32 {
		self.scene_render_target.get_sample_count()
	}

	//==============================================================================
	/// 씬 판이 실수인지 반환. (false 면 LDR 길)
	///
	/// # 돌려줌
	/// 씬 판이 실수면 true. (ToonRenderer::set_hdr_output 에 그대로 넘긴다)
	//==============================================================================
	pub fn get_use_float_color(&self) -> bool {
		self.use_float_color
	}

	//==============================================================================
	/// 씬 그리기 시작. (씬 렌더 타겟을 묶고 바탕 색과 깊이로 비운다, HDR 길은 선형 색, LDR 길은 화면 색)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `clear_color`: [r, g, b] 바탕 색. (HDR 길은 선형 색, LDR 길은 화면 색)
	//==============================================================================
	pub fn begin(&self, gl: &GlContext, clear_color: [f64; 3]) {
		self.scene_render_target.bind(gl);
		unsafe {
			crate::core::glstatecache::viewport(gl, 0, 0, self.scene_render_target.get_width(), self.scene_render_target.get_height());
			crate::core::glstatecache::depth_mask(gl, true);
			crate::core::glstatecache::clear_color(gl, (clear_color[0]) as f32, (clear_color[1]) as f32, (clear_color[2]) as f32, 1.0);
			gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
		}
	}

	//==============================================================================
	/// 마무리. (멀티샘플이면 풂 → 블룸 → 톤매핑해 낼 프레임버퍼에, viewport 는 [x, y, 너비, 높이])
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `output_framebuffer`: 낼 프레임버퍼. (None 이면 화면)
	/// - `viewport`: [x, y, 너비, 높이] 낼 자리. (드로잉 버퍼 픽셀, 왼쪽 아래가 원점)
	//==============================================================================
	pub fn end(&self, gl: &GlContext, output_framebuffer: Option<GlFramebuffer>, viewport: [i32; 4]) {
		self.end_with_draw_queue_pass(gl, output_framebuffer, viewport, None);
	}

	//==============================================================================
	/// 마무리하며 그리기 줄의 자리 채우기. (end 의 몸통, ToonDrawQueue::end_post_process 가 그리기 줄의 후처리 뒤 그리기를 넘긴다)
	/// - draw_queue_pass 가 None 이면 그리기 줄이 넣은 자리는 그리지 않고 알린다. (그 줄의 end_post_process 없이 end 로 마친 것)
	//==============================================================================
	pub(crate) fn end_with_draw_queue_pass(&self, gl: &GlContext, output_framebuffer: Option<GlFramebuffer>, viewport: [i32; 4], draw_queue_pass: Option<&mut dyn FnMut(&GlContext, ToonViewOutput)>) {
		self.scene_render_target.resolve(gl);
		let scene_texture = self.scene_render_target.get_color_texture(0);
		let mut bloom_texture = scene_texture;
		if self.is_bloom_enabled {
			if let Some(multi_level_bloom_effect) = self.multi_level_bloom_effect.as_ref() {
				multi_level_bloom_effect.render(gl, scene_texture);
				bloom_texture = multi_level_bloom_effect.get_result_texture();
			}
			else {
				self.bloom_effect.render(gl, scene_texture);
				bloom_texture = self.bloom_effect.get_result_texture();
			}
		}
		// 후처리 뒤 그리기가 있으면 합성을 씬 판 크기의 끝 화면 판에 그리고, 그 위에 그린 뒤 마지막 패스(FXAA 나 옮기기)가 출력 크기로 키워 쓴다.
		// (유니티 URP 의 UberPost → AfterRenderingPostProcessing → FinalPost 차례) 가위는 출력의 것이라 판에는 걸지 않는다. (판이나 패스를 짓지 못하면 넣은 것을 버리고 알린다)
		let has_after_post_process_pass = !self.after_post_process_pass_list.borrow().is_empty();
		let is_after_post_process_drawn = has_after_post_process_pass && self.read_finish_render_target(gl, self.scene_render_target.get_width(), self.scene_render_target.get_height());
		if has_after_post_process_pass && !is_after_post_process_drawn {
			eprintln!("[ToonPostProcess] 후처리 뒤 그리기 판을 짓지 못해 넣은 것을 그리지 않았다.");
			self.after_post_process_pass_list.borrow_mut().clear();
		}
		let is_scissor_test_enabled = is_after_post_process_drawn && unsafe { crate::core::glstatecache::is_enabled(gl, glow::SCISSOR_TEST) };
		// FXAA 를 켜면 합성을 출력 크기의 판에 그리고, FXAA 패스가 그 판을 읽어 출력에 쓴다. (판이나 패스를 짓지 못하면 출력에 바로 낸다)
		let is_fxaa_enabled = !is_after_post_process_drawn && self.is_fxaa_enabled && self.read_finish_render_target(gl, viewport[2], viewport[3]);
		if is_after_post_process_drawn {
			unsafe {
				crate::core::glstatecache::disable(gl, glow::SCISSOR_TEST);
			}
			if let Some(finish_render_target) = self.finish_render_target.borrow().as_ref() {
				finish_render_target.bind(gl);
			}
			unsafe {
				gl.clear_buffer_f32_slice(glow::COLOR, 0, &ZERO_CLEAR_FLOAT_VALUE);
			}
		}
		else if is_fxaa_enabled {
			if let Some(finish_render_target) = self.finish_render_target.borrow().as_ref() {
				finish_render_target.bind(gl);
			}
			unsafe {
				gl.clear_buffer_f32_slice(glow::COLOR, 0, &ZERO_CLEAR_FLOAT_VALUE);
			}
		}
		else {
			unsafe {
				crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, output_framebuffer);
				crate::core::glstatecache::viewport(gl, viewport[0], viewport[1], viewport[2], viewport[3]);
			}
		}
		unsafe {
			crate::core::glstatecache::disable(gl, glow::DEPTH_TEST);
			crate::core::glstatecache::disable(gl, glow::BLEND);
		}
		let composite_pass = &self.composite_pass;
		composite_pass.use_program(gl);
		let depth_texture = self.scene_render_target.get_depth_texture();
		let applied_lit_area = if depth_texture.is_some() {
			self.lit_area
		}
		else {
			None
		};
		unsafe {
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, scene_texture);
			gl.uniform_1_i32(composite_pass.get_uniform_location(gl, "sceneTexture").as_ref(), 0);
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE1);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, bloom_texture);
			gl.uniform_1_i32(composite_pass.get_uniform_location(gl, "bloomTexture").as_ref(), 1);
			// 깊이 칸. (밝힌 자리를 쓰지 않으면 읽지 않지만 빈 칸이면 드라이버가 알리므로 씬 텍스처를 묶어 둔다)
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE2);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, if applied_lit_area.is_some() { depth_texture } else { scene_texture });
			gl.uniform_1_i32(composite_pass.get_uniform_location(gl, "depthTexture").as_ref(), 2);
			gl.uniform_1_f64(composite_pass.get_uniform_location(gl, "bloomStrength").as_ref(), if self.is_bloom_enabled { self.bloom_strength } else { 0.0 });
			gl.uniform_1_f64(composite_pass.get_uniform_location(gl, "exposure").as_ref(), self.exposure);
			gl.uniform_1_f64(composite_pass.get_uniform_location(gl, "hdrInput").as_ref(), if self.use_float_color { 1.0 } else { 0.0 });
			gl.uniform_1_f64(composite_pass.get_uniform_location(gl, "brightness").as_ref(), self.brightness);
			if let Some(lit_area) = applied_lit_area {
				let center = lit_area.center;
				gl.uniform_4_f64(composite_pass.get_uniform_location(gl, "litCenter").as_ref(), center[0], center[1], center[2], lit_area.outer_radius);
				gl.uniform_1_f64(composite_pass.get_uniform_location(gl, "litInnerRadius").as_ref(), lit_area.inner_radius);
				gl.uniform_matrix_4_f32_slice(composite_pass.get_uniform_location(gl, "inverseViewProjectionMatrix").as_ref(), false, &lit_area.inverse_view_projection_matrix.elements);
			}
			else {
				gl.uniform_4_f64(composite_pass.get_uniform_location(gl, "litCenter").as_ref(), 0.0, 0.0, 0.0, 0.0);
			}
			let tone_color = self.tone_color;
			let haze_color = self.haze_color;
			gl.uniform_1_f64(composite_pass.get_uniform_location(gl, "saturation").as_ref(), self.saturation);
			gl.uniform_1_f64(composite_pass.get_uniform_location(gl, "contrast").as_ref(), self.contrast);
			gl.uniform_3_f64(composite_pass.get_uniform_location(gl, "toneColor").as_ref(), tone_color[0], tone_color[1], tone_color[2]);
			gl.uniform_1_f64(composite_pass.get_uniform_location(gl, "toneAmount").as_ref(), self.tone_amount);
			gl.uniform_3_f64(composite_pass.get_uniform_location(gl, "hazeColor").as_ref(), haze_color[0], haze_color[1], haze_color[2]);
			gl.uniform_1_f64(composite_pass.get_uniform_location(gl, "hazeAmount").as_ref(), self.haze_amount);
			gl.uniform_1_f64(composite_pass.get_uniform_location(gl, "vignetteStrength").as_ref(), self.vignette_strength);
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
		}
		composite_pass.draw(gl);
		unsafe {
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE2);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, None);
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
		}
		if is_after_post_process_drawn {
			self.draw_after_post_process(gl, output_framebuffer, viewport, is_scissor_test_enabled, draw_queue_pass);
		}
		else if is_fxaa_enabled {
			let finish_render_target = self.finish_render_target.borrow();
			let fxaa_pass = self.fxaa_pass.borrow();
			if let (Some(finish_render_target), Some(fxaa_pass)) = (finish_render_target.as_ref(), fxaa_pass.as_ref()) {
				unsafe {
					crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, output_framebuffer);
					crate::core::glstatecache::viewport(gl, viewport[0], viewport[1], viewport[2], viewport[3]);
				}
				fxaa_pass.use_program(gl);
				unsafe {
					crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, finish_render_target.get_color_texture(0));
					gl.uniform_1_i32(fxaa_pass.get_uniform_location(gl, "sourceTexture").as_ref(), 0);
					gl.uniform_2_f64(fxaa_pass.get_uniform_location(gl, "texelSize").as_ref(), 1.0 / finish_render_target.get_width() as f64, 1.0 / finish_render_target.get_height() as f64);
					gl.uniform_1_f64(fxaa_pass.get_uniform_location(gl, "sharpenStrength").as_ref(), self.sharpen_strength);
				}
				fxaa_pass.draw(gl);
				unsafe {
					crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, None);
				}
			}
		}
	}

	//==============================================================================
	/// FXAA 가 읽는 합성 결과 판이 그 크기로 있게 하기. (원본 readFinishRenderTarget, 출력 크기 RGBA8, 깊이 없음, 처음에 짓고 크기가 바뀌면 고친다, FXAA 패스도 처음에 짓는다)
	/// - 후처리 뒤 그리기(add_after_post_process_pass)가 있는 프레임은 씬 판 크기로 꺼내 그 위에 그린 뒤 마지막 패스가 읽는다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `width`: 출력 너비. (픽셀)
	/// - `height`: 출력 높이. (픽셀)
	///
	/// # 돌려줌
	/// 판과 패스가 있으면 true. 짓지 못하면 false.
	//==============================================================================
	fn read_finish_render_target(&self, gl: &GlContext, width: i32, height: i32) -> bool {
		let target_width = width.max(1);
		let target_height = height.max(1);
		let mut finish_render_target = self.finish_render_target.borrow_mut();
		if let Some(render_target) = finish_render_target.as_mut() {
			if (render_target.get_width() != target_width || render_target.get_height() != target_height) && render_target.resize(gl, target_width, target_height).is_err() {
				return false;
			}
		}
		else {
			let options = RenderTargetOptions { color_attachment_count: 1, use_float_color: false, sample_count: 0, ..RenderTargetOptions::default() };
			let Ok(render_target) = RenderTarget::new(gl, target_width, target_height, false, Some(options)) else {
				return false;
			};
			*finish_render_target = Some(render_target);
		}
		let mut fxaa_pass = self.fxaa_pass.borrow_mut();
		if fxaa_pass.is_none() {
			let Ok(pass) = FullscreenPass::new(gl, FXAA_FRAGMENT_SHADER) else {
				return false;
			};
			*fxaa_pass = Some(pass);
		}
		true
	}

	//==============================================================================
	/// 후처리 뒤 그리기 넣기. (이번 프레임 end 에서 톤매핑, 블룸, 색 보정을 마친 화면 위에 그리고, FXAA 와 출력 앞에 부른다, 원본 addAfterPostProcessPass)
	/// - 유니티 URP 의 RenderPassEvent.AfterRenderingPostProcessing, HDRP 의 사용자 패스 AfterPostProcess 와 같은 자리다.
	///   차례: 씬 → (풂) → 블룸 → 합성(톤매핑, 감마, 색 보정, 가장자리) → 후처리 뒤 그리기 → FXAA(set_fxaa) 나 옮기기 → 출력.
	///   FXAA 는 마지막에 걸어 여기 그린 것의 계단도 줄인다. (URP 는 FXAA 를 사용자 패스 뒤의 FinalPost 에서 건다)
	/// - 쓰임: 톤매핑과 블룸을 거치지 않고 정한 색 그대로 내야 하는 3D(화면 표시, 아이콘, 표정, 선택 표시, 화면 공간 효과)를 HDR 장면 위에 그린다.
	/// - 판: 합성 결과를 담은 끝 화면 판(RGBA8, 씬 판 크기 = 출력 x 해상도 배율)에 씬 깊이를 붙인 프레임버퍼를 묶고, 뷰포트를 판 전체로 둔 채 부른다.
	///   색은 화면 색(감마를 건 색)이다. ToonRenderer 로 그릴 때는 set_hdr_output(false) 로 화면 색을 내고 다시 돌린다. (ToonDrawQueue 의 후처리 뒤 그리기는 스스로 한다)
	///   깊이는 씬을 그린 그 깊이라 깊이 시험을 켜면 장면에 가리고(ToonRenderer::begin_frame 은 스스로 켠다), 끄면 늘 위에 보인다.
	///   멀티샘플이면 씬 깊이를 단일 표본으로 풀어 붙인다. 여기 그린 것은 멀티샘플을 받지 않고 FXAA 를 켜면 그것으로 계단을 줄인다. (HDRP 의 AfterPostProcess 와 같다)
	///   깊이를 쓰면 씬 깊이 텍스처(use_depth_texture)에도 남는다. 붙인 깊이 텍스처를 이 자리의 셰이더가 읽으면 되먹임이라 GL 오류다.
	/// - 콜백: (gl, output). output 은 지금 묶인 끝 화면 프레임버퍼와 그 뷰포트 [0, 0, 너비, 높이] 다. (ToonView3D 그리기 함수의 ToonViewOutput 과 같은 꼴)
	///   깊이 시험과 섞기는 꺼진 채로 부른다. 다른 프레임버퍼를 묶었으면 output 의 것으로 돌려 둔다. 콜백 뒤 프레임버퍼, 뷰포트, 깊이 시험, 섞기는 후처리가 다시 건다.
	/// - 이번 프레임만이다. end 가 넣은 차례로 부르고 비우므로 프레임마다 다시 넣는다. (URP 의 EnqueuePass 처럼) 넣지 않은 프레임은 화면과 비용이 그대로다.
	/// - 해상도 배율이 1 이 아니면 합성과 이 자리는 씬 판 크기에서 하고 마지막 패스가 키운다. (넣지 않은 프레임은 합성이 바로 출력 크기로 키운다)
	/// - 콜백은 'static 이다. 렌더러나 모형을 쓰려면 Rc 로 나눠 들거나 옮겨 담는다. ToonDrawQueue 로 담은 것은 꼴의 is_drawn_after_post_process 와 ToonDrawQueue::end_post_process 로 보낸다.
	///
	/// # 인자
	/// - `callback`: (gl, output) 을 받는 함수. (end 가 한 번 부르고 버린다)
	///
	/// # 예제
	/// 톤매핑을 거치지 않은 색으로 장면 깊이에 가리는 표시 그리기
	/// ```rust,no_run
	/// use std::cell::RefCell;
	/// use std::rc::Rc;
	/// use vanilla::{create_box_geometry, create_sphere_geometry, Camera3D, GlContext, Matrix4, MeshBuilder, ToonDrawOptions, ToonPartOptions, ToonPostProcess, ToonPostProcessOptions, ToonRenderer, ToonViewOutput, Vector3};
	///
	/// fn draw_marker(gl: &GlContext, width: i32, height: i32) -> Result<(), String> {
	/// 	let mut post_process = ToonPostProcess::new_with_options(gl, width, height, ToonPostProcessOptions { sample_count: 4, ..ToonPostProcessOptions::default() })?;
	/// 	post_process.set_exposure(1.4);
	/// 	post_process.set_fxaa(true, 0.0);
	/// 	let renderer = Rc::new(RefCell::new(ToonRenderer::new(gl)?));
	/// 	let is_hdr_output = post_process.get_use_float_color();
	/// 	let mut box_builder = MeshBuilder::new();
	/// 	box_builder.add_part(&create_box_geometry(1.0, 1.0, 1.0), &Matrix4::create_identity(), "#80a0c0", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
	/// 	let box_mesh = renderer.borrow_mut().create_mesh(gl, &box_builder.read_arrays()).ok_or("box mesh")?;
	/// 	let mut marker_builder = MeshBuilder::new();
	/// 	marker_builder.add_part(&create_sphere_geometry(0.2, 16, 12, std::f64::consts::PI), &Matrix4::create_identity(), "#ffcc00", ToonPartOptions { has_outline: false, glow: 1.0, ..ToonPartOptions::default() });
	/// 	let marker_mesh = renderer.borrow_mut().create_mesh(gl, &marker_builder.read_arrays()).ok_or("marker mesh")?;
	/// 	let mut camera = Camera3D::new();
	/// 	camera.set_perspective(0.8, 0.1, 50.0);
	/// 	camera.set_aspect_ratio(width as f64 / height as f64);
	/// 	camera.look_at(Vector3::create(1.5, 1.2, 2.5), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	/// 	renderer.borrow_mut().set_hdr_output(is_hdr_output);
	/// 	post_process.begin(gl, [0.1, 0.12, 0.16]);
	/// 	{
	/// 		let mut renderer = renderer.borrow_mut();
	/// 		renderer.begin_frame_with_camera(gl, &camera);
	/// 		renderer.draw_mesh(gl, &box_mesh, &Matrix4::create_identity(), ToonDrawOptions::default());
	/// 		renderer.end_frame(gl);
	/// 	}
	/// 	let pass_renderer = renderer.clone();
	/// 	let view_projection_matrix = camera.get_view_projection_matrix();
	/// 	post_process.add_after_post_process_pass(move |pass_gl: &GlContext, _output: ToonViewOutput| {
	/// 		let mut renderer = pass_renderer.borrow_mut();
	/// 		renderer.set_hdr_output(false);
	/// 		renderer.begin_frame(pass_gl, &view_projection_matrix);
	/// 		renderer.draw_mesh(pass_gl, &marker_mesh, &Matrix4::create_translation(0.4, 0.8, 0.2), ToonDrawOptions::default());
	/// 		renderer.end_frame(pass_gl);
	/// 		renderer.set_hdr_output(is_hdr_output);
	/// 	});
	/// 	post_process.end(gl, None, [0, 0, width, height]);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn add_after_post_process_pass(&self, callback: impl FnOnce(&GlContext, ToonViewOutput) + 'static) {
		self.after_post_process_pass_list.borrow_mut().push(AfterPostProcessPass::Callback(Box::new(callback)));
	}

	//==============================================================================
	/// 이번 프레임에 넣은 후처리 뒤 그리기 수 반환. (end 가 부르고 0 으로 비운다, 원본 getAfterPostProcessPassCount)
	/// - ToonDrawQueue 가 넣은 자리도 하나로 센다.
	///
	/// # 돌려줌
	/// 넣은 콜백 수.
	//==============================================================================
	pub fn get_after_post_process_pass_count(&self) -> usize {
		self.after_post_process_pass_list.borrow().len()
	}

	//==============================================================================
	/// 그리기 줄의 자리 넣기. (ToonDrawQueue::draw 가 후처리 뒤로 보낸 것이 있을 때 부른다, 원본은 그리기 줄이 addAfterPostProcessPass 로 콜백을 넣는다)
	//==============================================================================
	pub(crate) fn add_draw_queue_pass(&self) {
		self.after_post_process_pass_list.borrow_mut().push(AfterPostProcessPass::DrawQueue);
	}

	//==============================================================================
	/// 그리기 줄의 자리가 이번 프레임에 들었는지. (원본 그리기 줄의 #afterPostProcessRenderer 가 null 이 아닌지와 같은 뜻, 같은 프레임에 두 번 넣지 않게)
	//==============================================================================
	pub(crate) fn has_draw_queue_pass(&self) -> bool {
		self.after_post_process_pass_list.borrow().iter().any(|pass| matches!(pass, AfterPostProcessPass::DrawQueue))
	}

	//==============================================================================
	/// 후처리 뒤 그리기와 마지막 패스. (end 가 합성을 끝 화면 판에 그린 뒤 부른다, 원본 drawAfterPostProcess)
	/// - 끝 화면 판에 씬 깊이를 붙여 묶고 넣은 콜백을 차례로 부른 뒤 비운다. 그 뒤 출력에 FXAA(켰으면)나 옮기기로 쓴다.
	/// - 콜백이 패닉해도 넣은 것을 비우고 출력의 프레임버퍼, 뷰포트, 깊이 시험, 섞기, 가위를 되돌린다. (원본 finally)
	//==============================================================================
	fn draw_after_post_process(&self, gl: &GlContext, output_framebuffer: Option<GlFramebuffer>, viewport: [i32; 4], is_scissor_test_enabled: bool, mut draw_queue_pass: Option<&mut dyn FnMut(&GlContext, ToonViewOutput)>) {
		let finish_render_target = self.finish_render_target.borrow();
		let Some(finish_render_target) = finish_render_target.as_ref() else {
			self.after_post_process_pass_list.borrow_mut().clear();
			return;
		};
		let width = finish_render_target.get_width();
		let height = finish_render_target.get_height();
		let framebuffer = self.read_after_post_process_framebuffer(gl, finish_render_target);
		unsafe {
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, framebuffer);
			crate::core::glstatecache::viewport(gl, 0, 0, width, height);
		}
		let output = ToonViewOutput { output_framebuffer: framebuffer, output_viewport: [0, 0, width, height] };
		{
			let _restore_guard = AfterPostProcessRestoreGuard { post_process: self, gl, output_framebuffer, viewport, is_scissor_test_enabled };
			// 콜백 안에서 넣은 것도 같은 end 에서 부른다. (원본은 목록 길이를 매번 다시 본다)
			loop {
				let pass_list = std::mem::take(&mut *self.after_post_process_pass_list.borrow_mut());
				if pass_list.is_empty() {
					break;
				}
				for pass in pass_list {
					match pass {
						AfterPostProcessPass::Callback(callback) => {
							callback(gl, output);
						}
						AfterPostProcessPass::DrawQueue => {
							match draw_queue_pass.as_mut() {
								Some(draw_queue_pass) => {
									draw_queue_pass(gl, output);
								}
								None => {
									eprintln!("[ToonPostProcess] ToonDrawQueue 가 후처리 뒤로 보낸 것을 그리지 않았다. (그 줄의 end_post_process 로 마친다)");
								}
							}
						}
					}
				}
			}
		}
		let finish_texture = finish_render_target.get_color_texture(0);
		unsafe {
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
		}
		if self.is_fxaa_enabled {
			if let Some(fxaa_pass) = self.fxaa_pass.borrow().as_ref() {
				fxaa_pass.use_program(gl);
				unsafe {
					crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, finish_texture);
					gl.uniform_1_i32(fxaa_pass.get_uniform_location(gl, "sourceTexture").as_ref(), 0);
					gl.uniform_2_f64(fxaa_pass.get_uniform_location(gl, "texelSize").as_ref(), 1.0 / width as f64, 1.0 / height as f64);
					gl.uniform_1_f64(fxaa_pass.get_uniform_location(gl, "sharpenStrength").as_ref(), self.sharpen_strength);
				}
				fxaa_pass.draw(gl);
			}
		}
		else {
			let mut copy_pass = self.after_post_process_copy_pass.borrow_mut();
			if copy_pass.is_none() {
				match FullscreenPass::new(gl, AFTER_POST_PROCESS_COPY_FRAGMENT_SHADER) {
					Ok(pass) => {
						*copy_pass = Some(pass);
					}
					Err(error) => {
						eprintln!("[ToonPostProcess] 후처리 뒤 그리기의 옮기기 패스를 짓지 못했다. {}", error);
					}
				}
			}
			if let Some(copy_pass) = copy_pass.as_ref() {
				copy_pass.use_program(gl);
				unsafe {
					crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, finish_texture);
					gl.uniform_1_i32(copy_pass.get_uniform_location(gl, "sourceTexture").as_ref(), 0);
				}
				copy_pass.draw(gl);
			}
		}
		unsafe {
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, None);
		}
	}

	//==============================================================================
	/// 후처리 뒤 그리기 프레임버퍼 꺼내기. (끝 화면 판의 색과 씬 깊이를 붙인 것, 붙인 것이 바뀌면 다시 짓는다, 원본 readAfterPostProcessFramebuffer)
	/// - 씬 깊이: 깊이 텍스처가 있으면 그것(멀티샘플이면 end 앞의 풂이 이미 채웠다), 멀티샘플이 없으면 씬 판의 깊이 렌더버퍼를 그대로 붙인다.
	///   깊이 텍스처 없이 멀티샘플이면 같은 포맷의 단일 표본 렌더버퍼에 깊이를 푼다. (blit_framebuffer, 프레임마다)
	/// - 묶인 프레임버퍼는 이 프레임버퍼로 바뀐다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `finish_render_target`: 합성 결과를 담은 끝 화면 판. (씬 판 크기)
	///
	/// # 돌려줌
	/// 색과 깊이를 붙인 프레임버퍼. GL 객체를 짓지 못하면 None. (기본 프레임버퍼가 묶인다)
	//==============================================================================
	fn read_after_post_process_framebuffer(&self, gl: &GlContext, finish_render_target: &RenderTarget) -> Option<GlFramebuffer> {
		let scene_render_target = &self.scene_render_target;
		let width = finish_render_target.get_width();
		let height = finish_render_target.get_height();
		let color_texture = finish_render_target.get_color_texture(0);
		let depth_texture = scene_render_target.get_depth_texture();
		let mut resolved_depth_renderbuffer = None;
		let depth = match depth_texture {
			Some(depth_texture) => {
				AfterPostProcessDepth::Texture(depth_texture)
			}
			None if scene_render_target.get_sample_count() == 0 => {
				match scene_render_target.get_depth_renderbuffer() {
					Some(depth_renderbuffer) => {
						AfterPostProcessDepth::Renderbuffer(depth_renderbuffer)
					}
					None => {
						AfterPostProcessDepth::None
					}
				}
			}
			None => {
				let internal_format = if scene_render_target.get_depth_bits() == 24 {
					glow::DEPTH_COMPONENT24
				}
				else {
					glow::DEPTH_COMPONENT16
				};
				match self.read_after_post_process_depth_renderbuffer(gl, width, height, internal_format) {
					Some(depth_renderbuffer) => {
						resolved_depth_renderbuffer = Some(depth_renderbuffer);
						AfterPostProcessDepth::Resolved(depth_renderbuffer, [width, height], internal_format)
					}
					None => {
						AfterPostProcessDepth::None
					}
				}
			}
		};
		let attachment = AfterPostProcessAttachment { color_texture, depth, finish_resource_serial: finish_render_target.get_resource_serial(), scene_resource_serial: scene_render_target.get_resource_serial() };
		let mut framebuffer = self.after_post_process_framebuffer.get();
		if framebuffer.is_none() || self.after_post_process_attachment.get() != Some(attachment) {
			unsafe {
				if let Some(previous_framebuffer) = framebuffer.take() {
					crate::core::glstatecache::delete_framebuffer(gl, previous_framebuffer);
				}
				match crate::core::glstatecache::create_framebuffer(gl) {
					Ok(created_framebuffer) => {
						crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(created_framebuffer));
						gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, color_texture, 0);
						match depth {
							AfterPostProcessDepth::Texture(depth_texture) => {
								gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::TEXTURE_2D, Some(depth_texture), 0);
							}
							AfterPostProcessDepth::Renderbuffer(depth_renderbuffer) | AfterPostProcessDepth::Resolved(depth_renderbuffer, _, _) => {
								gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::RENDERBUFFER, Some(depth_renderbuffer));
							}
							AfterPostProcessDepth::None => {
							}
						}
						framebuffer = Some(created_framebuffer);
					}
					Err(error) => {
						eprintln!("[ToonPostProcess] 후처리 뒤 그리기 프레임버퍼를 짓지 못했다. {}", error);
					}
				}
			}
			self.after_post_process_framebuffer.set(framebuffer);
			self.after_post_process_attachment.set(framebuffer.map(|_| attachment));
		}
		unsafe {
			if let (Some(_), Some(framebuffer)) = (resolved_depth_renderbuffer, framebuffer) {
				crate::core::glstatecache::bind_framebuffer(gl, glow::READ_FRAMEBUFFER, scene_render_target.get_framebuffer());
				crate::core::glstatecache::bind_framebuffer(gl, glow::DRAW_FRAMEBUFFER, Some(framebuffer));
				gl.blit_framebuffer(0, 0, width, height, 0, 0, width, height, glow::DEPTH_BUFFER_BIT, glow::NEAREST);
			}
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, framebuffer);
		}
		framebuffer
	}

	//==============================================================================
	/// 멀티샘플 씬 깊이를 푸는 렌더버퍼 꺼내기. (크기나 포맷이 바뀌면 다시 짓는다, 원본 readAfterPostProcessDepthRenderbuffer)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `width`: 너비. (픽셀)
	/// - `height`: 높이. (픽셀)
	/// - `internal_format`: 깊이 포맷. (씬 판의 멀티샘플 깊이와 같은 DEPTH_COMPONENT16 이나 DEPTH_COMPONENT24)
	///
	/// # 돌려줌
	/// 깊이 렌더버퍼. 짓지 못하면 None.
	//==============================================================================
	fn read_after_post_process_depth_renderbuffer(&self, gl: &GlContext, width: i32, height: i32, internal_format: u32) -> Option<GlRenderbuffer> {
		if let Some((depth_renderbuffer, size, format)) = self.after_post_process_depth_renderbuffer.get() {
			if size == [width, height] && format == internal_format {
				return Some(depth_renderbuffer);
			}
		}
		unsafe {
			if let Some((depth_renderbuffer, _, _)) = self.after_post_process_depth_renderbuffer.take() {
				gl.delete_renderbuffer(depth_renderbuffer);
			}
			let depth_renderbuffer = match gl.create_renderbuffer() {
				Ok(depth_renderbuffer) => {
					depth_renderbuffer
				}
				Err(error) => {
					eprintln!("[ToonPostProcess] 후처리 뒤 그리기의 깊이 렌더버퍼를 짓지 못했다. {}", error);
					return None;
				}
			};
			gl.bind_renderbuffer(glow::RENDERBUFFER, Some(depth_renderbuffer));
			gl.renderbuffer_storage(glow::RENDERBUFFER, internal_format, width, height);
			gl.bind_renderbuffer(glow::RENDERBUFFER, None);
			self.after_post_process_depth_renderbuffer.set(Some((depth_renderbuffer, [width, height], internal_format)));
			Some(depth_renderbuffer)
		}
	}

	//==============================================================================
	/// 노출 설정. (톤매핑 전에 곱한다, 1 이 기본)
	///
	/// # 인자
	/// - `exposure`: 노출 배. (0 이상, 1 이 기본)
	//==============================================================================
	pub fn set_exposure(&mut self, exposure: f64) {
		self.exposure = exposure.max(0.0);
	}

	//==============================================================================
	/// 블룸 설정. (켜기, 세기, 밝은 곳을 뽑는 문턱의 시작과 끝, 문턱은 기본 9 탭 블룸에만 쓴다)
	///
	/// # 인자
	/// - `is_bloom_enabled`: 블룸을 켤지.
	/// - `bloom_strength`: 블룸 세기. (씬 색에 더하는 배, 기본 0.6)
	/// - `threshold_start`: 밝은 곳을 뽑기 시작하는 선형 밝기. (기본 0.9)
	/// - `threshold_end`: 다 뽑는 선형 밝기. (기본 1.6)
	//==============================================================================
	pub fn set_bloom(&mut self, is_bloom_enabled: bool, bloom_strength: f64, threshold_start: f64, threshold_end: f64) {
		self.is_bloom_enabled = is_bloom_enabled;
		self.bloom_strength = bloom_strength.max(0.0);
		self.bloom_effect.set_threshold(threshold_start, threshold_end);
	}

	//==============================================================================
	/// 블룸 단 수 설정. (0 이면 기본 9 탭 블룸, 1 이상이면 그 단 수의 다단 블룸, 문턱과 무릎은 다단 블룸의 선형 밝기)
	/// - 다단 블룸 판은 씬 판과 같은 정밀도다. (HDR 길은 RGBA16F)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `level_count`: 단 수. (0 이면 기본 9 탭 블룸으로 돌린다)
	/// - `threshold`: 다단 블룸의 문턱. (선형 밝기)
	/// - `knee`: 문턱 둘레를 부드럽게 넘기는 폭. (선형 밝기)
	///
	/// # 돌려줌
	/// 바꿨으면 Ok. 다단 블룸의 셰이더나 판을 못 지으면 Err(오류 글).
	//==============================================================================
	pub fn set_bloom_levels(&mut self, gl: &GlContext, level_count: usize, threshold: f64, knee: f64) -> Result<(), String> {
		self.bloom_threshold = threshold.max(0.0);
		self.bloom_knee = knee.max(0.0);
		if level_count == 0 {
			if let Some(mut multi_level_bloom_effect) = self.multi_level_bloom_effect.take() {
				multi_level_bloom_effect.destroy(gl);
			}
			return Ok(());
		}
		if self.multi_level_bloom_effect.is_none() {
			let mut multi_level_bloom_effect = MultiLevelBloomEffect::new(gl, level_count, self.use_float_color)?;
			multi_level_bloom_effect.resize(gl, self.read_scene_width(), self.read_scene_height())?;
			self.multi_level_bloom_effect = Some(multi_level_bloom_effect);
		}
		if let Some(multi_level_bloom_effect) = self.multi_level_bloom_effect.as_mut() {
			multi_level_bloom_effect.set_level_count(gl, level_count)?;
			multi_level_bloom_effect.set_threshold(self.bloom_threshold, self.bloom_knee);
		}
		Ok(())
	}

	//==============================================================================
	/// 블룸 단 수 반환. (0 이면 기본 9 탭 블룸)
	///
	/// # 돌려줌
	/// 다단 블룸의 단 수. (0 이면 기본 9 탭 블룸)
	//==============================================================================
	pub fn get_bloom_level_count(&self) -> usize {
		self.multi_level_bloom_effect.as_ref().map_or(0, |multi_level_bloom_effect| multi_level_bloom_effect.get_level_count())
	}

	//==============================================================================
	/// 기본 9 탭 블룸의 주고받는 판을 실수로. (true 면 RGBA16F, 기본 false 는 RGBA8, 씬 판이 실수가 아니면 무시)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `is_float_color`: true 면 RGBA16F, false 면 RGBA8.
	///
	/// # 돌려줌
	/// 바꿨거나 이미 같으면 Ok. 새 판을 못 지으면 Err(GL 의 오류 글, 앞의 판은 그대로 둔다).
	//==============================================================================
	pub fn set_bloom_float_color(&mut self, gl: &GlContext, is_float_color: bool) -> Result<(), String> {
		let use_float_color = is_float_color && self.use_float_color;
		self.bloom_effect.set_use_float_color(gl, use_float_color)
	}

	//==============================================================================
	/// 밝기 설정. (색 보정 맨 앞에서 곱한다, 1 이 그대로)
	///
	/// # 인자
	/// - `brightness`: 밝기 배. (0 이상, 1 이 그대로)
	//==============================================================================
	pub fn set_brightness(&mut self, brightness: f64) {
		self.brightness = brightness.max(0.0);
	}

	//==============================================================================
	/// 밝힌 자리 설정. (그 자리에서 수평 거리 inner_radius 안은 밝기 1, outer_radius 밖은 set_brightness 의 밝기, 사이는 부드럽게)
	/// - 씬 깊이 텍스처(옵션 use_depth_texture)와 그 프레임의 보기와 투영의 역행렬로 화소마다 월드 자리를 되짚는다. 깊이 텍스처가 없으면 무시한다.
	/// - 카메라가 움직이면 프레임마다 다시 준다. 아무것도 그리지 않은 바탕은 먼 면의 자리로 셈한다.
	///
	/// # 인자
	/// - `center`: 밝힐 자리. ([x, y, z] 월드 자리, 수평 거리는 x 와 z 로 잰다)
	/// - `inner_radius`: 밝기 1 인 수평 반지름. (월드 길이)
	/// - `outer_radius`: 이 밖은 set_brightness 의 밝기인 수평 반지름. (월드 길이)
	/// - `inverse_view_projection_matrix`: 이번 프레임 보기와 투영의 역행렬.
	//==============================================================================
	pub fn set_lit_area(&mut self, center: [f64; 3], inner_radius: f64, outer_radius: f64, inverse_view_projection_matrix: &Matrix4) {
		let safe_outer_radius = outer_radius.max(0.0001);
		self.lit_area = Some(LitArea { center, inner_radius: inner_radius.min(safe_outer_radius).max(0.0), outer_radius: safe_outer_radius, inverse_view_projection_matrix: *inverse_view_projection_matrix });
	}

	//==============================================================================
	/// 밝힌 자리 풀기.
	//==============================================================================
	pub fn clear_lit_area(&mut self) {
		self.lit_area = None;
	}

	//==============================================================================
	/// 색 보정 설정. (채도와 대비는 1 이 그대로, 색조와 안개빛은 sRGB [r, g, b] 0 ~ 1 과 섞는 양 0 ~ 1)
	/// - 색조 색은 밝기(Rec. 709)를 1 로 맞춰 곱하므로 밝기는 그대로 두고 빛깔만 물든다.
	/// - 안개빛은 어두운 곳일수록 그 색 쪽으로 끌어올린다. (양 x (1 - 밝기))
	///
	/// # 인자
	/// - `saturation`: 채도. (1 이 그대로, 0 이면 흑백)
	/// - `contrast`: 대비. (1 이 그대로)
	/// - `tone_color`: [r, g, b] 색조 색. (sRGB 0 ~ 1, 밝기를 1 로 맞춰 곱한다)
	/// - `tone_amount`: 색조를 섞는 양. (0 ~ 1)
	/// - `haze_color`: [r, g, b] 안개빛 색. (sRGB 0 ~ 1)
	/// - `haze_amount`: 안개빛을 섞는 양. (0 ~ 1, 어두운 곳일수록 세다)
	//==============================================================================
	pub fn set_color_grade(&mut self, saturation: f64, contrast: f64, tone_color: [f64; 3], tone_amount: f64, haze_color: [f64; 3], haze_amount: f64) {
		let tone_luminance = tone_color[0] * LUMINANCE_WEIGHTS[0] + tone_color[1] * LUMINANCE_WEIGHTS[1] + tone_color[2] * LUMINANCE_WEIGHTS[2];
		let tone_scale = if tone_luminance > 0.0 { 1.0 / tone_luminance } else { 1.0 };
		self.saturation = saturation.max(0.0);
		self.contrast = contrast.max(0.0);
		self.tone_color = [tone_color[0] * tone_scale, tone_color[1] * tone_scale, tone_color[2] * tone_scale];
		self.tone_amount = tone_amount.clamp(0.0, 1.0);
		self.haze_color = haze_color;
		self.haze_amount = haze_amount.clamp(0.0, 1.0);
	}

	//==============================================================================
	/// 가장자리 어둡게 설정. (0 이 없음, 1 이면 구석이 까맣게)
	///
	/// # 인자
	/// - `vignette_strength`: 가장자리를 어둡게 하는 세기. (0 이 없음, 1 이면 구석이 까맣게)
	//==============================================================================
	pub fn set_vignette(&mut self, vignette_strength: f64) {
		self.vignette_strength = vignette_strength.max(0.0);
	}

	//==============================================================================
	/// FXAA 와 대비 적응 샤픈 설정. (합성을 마친 화면 색에 거는 빠른 근사 안티에일리어싱, 처음은 꺼짐)
	/// - 유니티 URP 카메라의 Fast Approximate Anti-aliasing (FXAA) 와 같은 자리다. MSAA(sample_count)와 함께 써도 되고, MSAA 를 못 쓰거나 끈 기기에서 계단을 줄인다.
	/// - sharpen_strength 는 FXAA 뒤 이웃 넷의 대비에 맞춘 샤픈 세기다. (0 이면 없음, 0.5 가 예제 값, AMD FidelityFX CAS 와 같은 뜻)
	/// - 켜면 출력 크기의 RGBA8 판 하나와 전체 화면 패스 하나가 더 든다. (처음 켜고 낼 때 짓는다) 끄면 화면과 비용이 그대로다.
	///
	/// # 인자
	/// - `is_fxaa_enabled`: FXAA 를 걸지.
	/// - `sharpen_strength`: FXAA 뒤 대비 적응 샤픈 세기. (0 이상, 원본 기본값 0)
	///
	/// # 예제
	/// MSAA 없이 FXAA 와 샤픈으로 계단 줄이기
	/// ```rust,no_run
	/// use vanilla::{create_box_geometry, Camera3D, Matrix4, MeshBuilder, ToonDrawOptions, ToonPartOptions, ToonPostProcess, ToonPostProcessOptions, ToonRenderer, Vector3};
	///
	/// fn draw_box_with_fxaa(gl: &vanilla::GlContext, width: i32, height: i32) -> Result<(), String> {
	/// 	let mut post_process = ToonPostProcess::new_with_options(gl, width, height, ToonPostProcessOptions { sample_count: 0, ..ToonPostProcessOptions::default() })?;
	/// 	post_process.set_fxaa(true, 0.5);
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	renderer.set_hdr_output(post_process.get_use_float_color());
	/// 	let mut builder = MeshBuilder::new();
	/// 	builder.add_part(&create_box_geometry(1.0, 1.0, 1.0), &Matrix4::create_identity(), "#d0a070", ToonPartOptions { has_outline: true, ..ToonPartOptions::default() });
	/// 	let mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("mesh failed")?;
	/// 	let mut camera = Camera3D::new();
	/// 	camera.set_perspective(0.8, 0.1, 100.0);
	/// 	camera.set_aspect_ratio(width as f64 / height as f64);
	/// 	camera.look_at(Vector3::create(1.5, 1.2, 2.5), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	/// 	post_process.begin(gl, [0.1, 0.12, 0.16]);
	/// 	renderer.begin_frame_with_camera(gl, &camera);
	/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_rotation_y(0.4), ToonDrawOptions::default());
	/// 	renderer.end_frame(gl);
	/// 	post_process.end(gl, None, [0, 0, width, height]);
	/// 	println!("{} {}", post_process.is_fxaa_enabled(), post_process.get_sharpen_strength());
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn set_fxaa(&mut self, is_fxaa_enabled: bool, sharpen_strength: f64) {
		self.is_fxaa_enabled = is_fxaa_enabled;
		self.sharpen_strength = sharpen_strength.max(0.0);
	}

	//==============================================================================
	/// FXAA 를 거는지. (set_fxaa 의 값)
	///
	/// # 돌려줌
	/// FXAA 를 걸면 true.
	//==============================================================================
	pub fn is_fxaa_enabled(&self) -> bool {
		self.is_fxaa_enabled
	}

	//==============================================================================
	/// 대비 적응 샤픈 세기. (set_fxaa 의 둘째 값, 0 이면 없음)
	///
	/// # 돌려줌
	/// 샤픈 세기.
	//==============================================================================
	pub fn get_sharpen_strength(&self) -> f64 {
		self.sharpen_strength
	}

	//==============================================================================
	/// 씬 렌더 타겟. (다른 후처리를 끼울 때)
	///
	/// # 돌려줌
	/// 씬을 그리는 렌더 타겟. (해상도 배율이나 표본 수를 바꾸면 다시 지어질 수 있다)
	//==============================================================================
	pub fn get_scene_render_target(&self) -> &RenderTarget {
		&self.scene_render_target
	}

	//==============================================================================
	/// 지우기.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	//==============================================================================
	pub fn destroy(&mut self, gl: &GlContext) {
		self.scene_render_target.destroy(gl);
		self.bloom_effect.destroy(gl);
		if let Some(mut multi_level_bloom_effect) = self.multi_level_bloom_effect.take() {
			multi_level_bloom_effect.destroy(gl);
		}
		self.composite_pass.destroy(gl);
		if let Some(fxaa_pass) = self.fxaa_pass.get_mut().take() {
			fxaa_pass.destroy(gl);
		}
		if let Some(mut finish_render_target) = self.finish_render_target.get_mut().take() {
			finish_render_target.destroy(gl);
		}
		self.delete_ambient_occlusion_target(gl);
		if let Some(passes) = self.ambient_occlusion_passes.take() {
			for pass in passes.iter() {
				pass.destroy(gl);
			}
		}
		if let Some(mut prepass) = self.ambient_occlusion_prepass.take() {
			prepass.destroy(gl);
		}
		unsafe {
			if let Some(framebuffer) = self.after_post_process_framebuffer.take() {
				crate::core::glstatecache::delete_framebuffer(gl, framebuffer);
			}
			self.after_post_process_attachment.set(None);
			if let Some((depth_renderbuffer, _, _)) = self.after_post_process_depth_renderbuffer.take() {
				gl.delete_renderbuffer(depth_renderbuffer);
			}
		}
		if let Some(copy_pass) = self.after_post_process_copy_pass.get_mut().take() {
			copy_pass.destroy(gl);
		}
		self.after_post_process_pass_list.get_mut().clear();
	}

	//==============================================================================
	/// 색 공간 반환. (원본 getColorSpace, 생성 때 정한 값, 톤매핑 뒤 화면 색을 내는 곡선을 가른다)
	///
	/// # 돌려줌
	/// ColorSpace::Gamma 나 ColorSpace::Linear.
	//==============================================================================
	pub fn get_color_space(&self) -> ColorSpace {
		self.color_space
	}

	//==============================================================================
	/// 모서리 어둠(화면 공간 AO) 설정. (원본 setAmbientOcclusion, 기본 꺼짐, 켜면 draw_ambient_occlusion 이 셈하고 몸 셰이더가 바탕빛에 곱한다)
	///
	/// # 인자
	/// - `is_enabled`: 켤지.
	/// - `intensity`: 세기. (0 ~ 1 로 자름, 원본 기본 0.5)
	/// - `radius`: 가리는 것을 찾는 반지름. (월드 길이, 0.0001 이상, 원본 기본 0.5)
	/// - `resolution_scale`: 셈하는 판의 해상도 배율. (0.25 ~ 1 로 자름, 원본 기본 0.5)
	/// - `direct_lighting_strength`: 직접 빛(해, 채움빛, 점광의 확산과 반사광)에 미치는 몫. (0 ~ 1 로 자름, 원본 기본 0 이면 바탕빛에만)
	///
	/// # 예제
	/// 바깥선 없는 장면에 모서리 어둠을 켜고 그리기 줄에 맡기기
	/// ```rust,no_run
	/// use vanilla::{Matrix4, ToonDrawOptions, ToonDrawQueue, ToonMesh, ToonPostProcess, ToonRenderer};
	///
	/// fn draw_room(gl: &vanilla::GlContext, renderer: &mut ToonRenderer, post_process: &mut ToonPostProcess, room_mesh: &ToonMesh, view_matrix: &Matrix4, projection_matrix: &Matrix4) {
	/// 	post_process.set_ambient_occlusion(true, 0.5, 0.5, 0.5, 0.5);
	/// 	assert_eq!(post_process.get_ambient_occlusion_direct_lighting_strength(), 0.5);
	/// 	post_process.begin(gl, [0.1, 0.1, 0.12]);
	/// 	{
	/// 		let mut queue = ToonDrawQueue::new();
	/// 		queue.set_post_process(Some(&mut *post_process));
	/// 		queue.add_mesh(room_mesh, &Matrix4::create_identity(), ToonDrawOptions::default());
	/// 		queue.draw_with_matrices(gl, renderer, view_matrix, projection_matrix);
	/// 	}
	/// 	post_process.end(gl, None, [0, 0, 640, 360]);
	/// }
	/// ```
	//==============================================================================
	pub fn set_ambient_occlusion(&mut self, is_enabled: bool, intensity: f64, radius: f64, resolution_scale: f64, direct_lighting_strength: f64) {
		self.ambient_occlusion = ToonAmbientOcclusion {
			is_enabled,
			intensity: intensity.clamp(0.0, 1.0),
			radius: radius.max(0.0001),
			resolution_scale: resolution_scale.clamp(0.25, 1.0),
			direct_lighting_strength: direct_lighting_strength.clamp(0.0, 1.0),
		};
	}

	//==============================================================================
	/// 모서리 어둠 설정 반환. (원본 getAmbientOcclusion)
	///
	/// # 돌려줌
	/// 설정. (ToonAmbientOcclusion, 베낀 것)
	//==============================================================================
	pub fn get_ambient_occlusion(&self) -> ToonAmbientOcclusion {
		self.ambient_occlusion
	}

	//==============================================================================
	/// 모서리 어둠이 직접 빛에 미치는 몫 반환. (원본 getAmbientOcclusionDirectLightingStrength, set_ambient_occlusion 의 다섯째 인자, 그리기 줄이 렌더러에 건다)
	///
	/// # 돌려줌
	/// 0 ~ 1.
	//==============================================================================
	pub fn get_ambient_occlusion_direct_lighting_strength(&self) -> f64 {
		self.ambient_occlusion.direct_lighting_strength
	}

	//==============================================================================
	/// 모서리 어둠을 켰는지. (원본 isAmbientOcclusionEnabled)
	///
	/// # 돌려줌
	/// set_ambient_occlusion 으로 켰으면 true.
	//==============================================================================
	pub fn is_ambient_occlusion_enabled(&self) -> bool {
		self.ambient_occlusion.is_enabled
	}

	//==============================================================================
	/// 바깥선이 없는 장면의 미리 그리기 반환. (원본 getAmbientOcclusionPrepass, 선 굵기 0 의 화면 바깥선, 처음 부를 때 짓는다)
	///
	/// # 인자
	/// - `gl`: 툰 렌더러와 같은 컨텍스트.
	///
	/// # 돌려줌
	/// 선의 판만 그리는 화면 바깥선. (begin_line_ids, draw_mesh, end_line_ids 로 그리고 get_line_target 을 draw_ambient_occlusion 에 준다) 짓지 못하면 Err(오류 글).
	//==============================================================================
	pub fn get_ambient_occlusion_prepass(&mut self, gl: &GlContext) -> Result<&mut ToonScreenOutline, String> {
		if self.ambient_occlusion_prepass.is_none() {
			let mut prepass = ToonScreenOutline::new_with_options(gl, ToonScreenOutlineOptions { color_space: self.color_space })?;
			prepass.set_width(0.0, ToonOutlineWidthUnit::Pixel);
			prepass.set_crease(180.0, 0.0, 1.0);
			self.ambient_occlusion_prepass = Some(prepass);
		}
		match self.ambient_occlusion_prepass.as_mut() {
			Some(prepass) => {
				Ok(prepass)
			}
			None => {
				unreachable!("바로 앞에서 지었다")
			}
		}
	}

	//==============================================================================
	/// 미리 그리기의 선의 판으로 모서리 어둠 셈하기. (draw_ambient_occlusion 에 get_ambient_occlusion_prepass 의 선의 판을 준 것과 같다, 미리 그리기가 없거나 꺼졌으면 None)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `view_matrix`: 선의 판을 그린 보기 행렬.
	/// - `projection_matrix`: 선의 판을 그린 투영 행렬.
	///
	/// # 돌려줌
	/// 결과 텍스처. (draw_ambient_occlusion 과 같다)
	//==============================================================================
	pub fn draw_ambient_occlusion_with_prepass(&mut self, gl: &GlContext, view_matrix: &Matrix4, projection_matrix: &Matrix4) -> Option<GlTexture> {
		let prepass = self.ambient_occlusion_prepass.take()?;
		let texture = match prepass.get_line_target() {
			Some(line_target) => {
				self.draw_ambient_occlusion(gl, line_target, view_matrix, projection_matrix)
			}
			None => {
				None
			}
		};
		self.ambient_occlusion_prepass = Some(prepass);
		texture
	}

	//==============================================================================
	/// 모서리 어둠 셈하기. (원본 drawAmbientOcclusion, 선의 판의 노멀과 깊이로 반 해상도 GTAO → 가로 흐림 → 세로 흐림과 키우기, 꺼졌으면 None)
	/// - 결과 텍스처는 선의 판 크기의 RGBA8 이다. (r 세기를 건 보임, gba 깊이 24 비트) ToonRenderer::set_ambient_occlusion_texture 에 준다.
	/// - 프레임버퍼, 뷰포트, 프로그램, 버텍스 어레이, 고른 텍스처 유닛, 깊이 시험, 섞기, 가위, 면 가리기를 되돌린다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `line_target`: 이번 프레임의 선의 판. (ToonScreenOutline::get_line_target)
	/// - `view_matrix`: 선의 판을 그린 보기 행렬.
	/// - `projection_matrix`: 선의 판을 그린 투영 행렬.
	///
	/// # 돌려줌
	/// 결과 텍스처. 꺼졌거나 판이나 셰이더를 짓지 못하면 None.
	//==============================================================================
	pub fn draw_ambient_occlusion(&mut self, gl: &GlContext, line_target: &ToonLineTarget, view_matrix: &Matrix4, projection_matrix: &Matrix4) -> Option<GlTexture> {
		let ambient_occlusion = self.ambient_occlusion;
		if !ambient_occlusion.is_enabled {
			return None;
		}
		let width = line_target.width;
		let height = line_target.height;
		let cell_width = ((width as f64 * ambient_occlusion.resolution_scale).ceil() as i32).max(1);
		let cell_height = ((height as f64 * ambient_occlusion.resolution_scale).ceil() as i32).max(1);
		if !self.ensure_ambient_occlusion_target(gl, width, height, cell_width, cell_height) {
			return None;
		}
		if self.ambient_occlusion_passes.is_none() {
			let occlusion_pass = FullscreenPass::new(gl, AMBIENT_OCCLUSION_FRAGMENT_SHADER);
			let blur_pass = FullscreenPass::new(gl, AMBIENT_OCCLUSION_BLUR_FRAGMENT_SHADER);
			let upsample_pass = FullscreenPass::new(gl, AMBIENT_OCCLUSION_UPSAMPLE_FRAGMENT_SHADER);
			match (occlusion_pass, blur_pass, upsample_pass) {
				(Ok(occlusion_pass), Ok(blur_pass), Ok(upsample_pass)) => {
					self.ambient_occlusion_passes = Some([occlusion_pass, blur_pass, upsample_pass]);
				}
				(occlusion_pass, blur_pass, upsample_pass) => {
					for pass in [occlusion_pass, blur_pass, upsample_pass] {
						match pass {
							Ok(pass) => {
								pass.destroy(gl);
							}
							Err(error) => {
								eprintln!("[ToonPostProcess] 모서리 어둠 셰이더를 짓지 못했다. {}", error);
							}
						}
					}
					return None;
				}
			}
		}
		let (target, passes) = match (self.ambient_occlusion_target.as_ref(), self.ambient_occlusion_passes.as_ref()) {
			(Some(target), Some(passes)) => {
				(target, passes)
			}
			_ => {
				return None;
			}
		};
		unsafe {
			let previous_framebuffer = read_framebuffer_binding(gl);
			let mut previous_viewport = [0i32; 4];
			crate::core::glstatecache::get_parameter_i32_slice(gl, glow::VIEWPORT, &mut previous_viewport);
			let previous_program = crate::graphics3d::read_program_binding(gl);
			let previous_vertex_array = crate::graphics3d::read_vertex_array_binding(gl);
			let previous_active_texture = crate::core::glstatecache::get_parameter_i32(gl, glow::ACTIVE_TEXTURE) as u32;
			let is_depth_test_enabled = crate::core::glstatecache::is_enabled(gl, glow::DEPTH_TEST);
			let is_blend_enabled = crate::core::glstatecache::is_enabled(gl, glow::BLEND);
			let is_scissor_test_enabled = crate::core::glstatecache::is_enabled(gl, glow::SCISSOR_TEST);
			let is_cull_face_enabled = crate::core::glstatecache::is_enabled(gl, glow::CULL_FACE);
			crate::core::glstatecache::disable(gl, glow::DEPTH_TEST);
			crate::core::glstatecache::disable(gl, glow::BLEND);
			crate::core::glstatecache::disable(gl, glow::SCISSOR_TEST);
			crate::core::glstatecache::disable(gl, glow::CULL_FACE);
			let view_elements = view_matrix.get_elements();
			let projection_elements = projection_matrix.get_elements();
			let inverse_projection_matrix = Matrix4::create_inverse(projection_matrix);
			let view_rotation = [view_elements[0], view_elements[1], view_elements[2], view_elements[4], view_elements[5], view_elements[6], view_elements[8], view_elements[9], view_elements[10]];
			let source_scale_x = width as f64 / cell_width as f64;
			let source_scale_y = height as f64 / cell_height as f64;
			let bind_common = |pass: &FullscreenPass, occlusion_texture: GlTexture| {
				pass.use_program(gl);
				crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
				crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(line_target.line_texture));
				gl.uniform_1_i32(pass.get_uniform_location(gl, "lineTexture").as_ref(), 0);
				crate::core::glstatecache::active_texture(gl, glow::TEXTURE1);
				crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(line_target.depth_texture));
				gl.uniform_1_i32(pass.get_uniform_location(gl, "depthTexture").as_ref(), 1);
				crate::core::glstatecache::active_texture(gl, glow::TEXTURE2);
				crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(occlusion_texture));
				gl.uniform_1_i32(pass.get_uniform_location(gl, "occlusionTexture").as_ref(), 2);
				gl.uniform_matrix_4_f32_slice(pass.get_uniform_location(gl, "inverseProjectionMatrix").as_ref(), false, &inverse_projection_matrix.elements);
				gl.uniform_matrix_3_f32_slice(pass.get_uniform_location(gl, "viewRotation").as_ref(), false, &view_rotation);
				gl.uniform_2_f64(pass.get_uniform_location(gl, "sourceSize").as_ref(), width as f64, height as f64);
				gl.uniform_2_f64(pass.get_uniform_location(gl, "sourceScale").as_ref(), source_scale_x, source_scale_y);
				gl.uniform_2_f64(pass.get_uniform_location(gl, "occlusionSize").as_ref(), cell_width as f64, cell_height as f64);
				gl.uniform_1_f64(pass.get_uniform_location(gl, "planeTolerance").as_ref(), ambient_occlusion.radius * 0.1);
			};

			// 1. 반 해상도 GTAO. (빈 칸 유닛 2 에는 결과 판이 아닌 흐림 판을 묶어 둔다)
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(target.occlusion_framebuffer));
			gl.clear_buffer_f32_slice(glow::COLOR, 0, &ZERO_CLEAR_FLOAT_VALUE);
			crate::core::glstatecache::viewport(gl, 0, 0, cell_width, cell_height);
			let occlusion_pass = &passes[0];
			bind_common(occlusion_pass, target.blur_texture);
			gl.uniform_4_f64(occlusion_pass.get_uniform_location(gl, "projectionRow").as_ref(), projection_elements[3] as f64, projection_elements[7] as f64, projection_elements[11] as f64, projection_elements[15] as f64);
			gl.uniform_1_f64(occlusion_pass.get_uniform_location(gl, "isPerspective").as_ref(), if projection_elements[11].abs() > 0.5 { 1.0 } else { 0.0 });
			gl.uniform_1_f64(occlusion_pass.get_uniform_location(gl, "radius").as_ref(), ambient_occlusion.radius);
			gl.uniform_1_f64(occlusion_pass.get_uniform_location(gl, "pixelsPerUnit").as_ref(), 0.5 * (projection_elements[0] as f64).abs() * width as f64);
			occlusion_pass.draw(gl);

			// 2. 가로 흐림. (반 해상도, GTAO 판에서 흐림 판으로)
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(target.blur_framebuffer));
			gl.clear_buffer_f32_slice(glow::COLOR, 0, &ZERO_CLEAR_FLOAT_VALUE);
			bind_common(&passes[1], target.occlusion_texture);
			gl.uniform_2_i32(passes[1].get_uniform_location(gl, "blurDirection").as_ref(), 1, 0);
			passes[1].draw(gl);

			// 3. 세로 흐림. (반 해상도, 흐림 판에서 GTAO 판으로, 판 둘을 돌려 쓴다)
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(target.occlusion_framebuffer));
			gl.clear_buffer_f32_slice(glow::COLOR, 0, &ZERO_CLEAR_FLOAT_VALUE);
			bind_common(&passes[1], target.blur_texture);
			gl.uniform_2_i32(passes[1].get_uniform_location(gl, "blurDirection").as_ref(), 0, 1);
			passes[1].draw(gl);

			// 4. 키우기. (선의 판 해상도, 세기를 건다)
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(target.result_framebuffer));
			gl.clear_buffer_f32_slice(glow::COLOR, 0, &ZERO_CLEAR_FLOAT_VALUE);
			crate::core::glstatecache::viewport(gl, 0, 0, width, height);
			let upsample_pass = &passes[2];
			bind_common(upsample_pass, target.occlusion_texture);
			gl.uniform_1_f64(upsample_pass.get_uniform_location(gl, "intensity").as_ref(), ambient_occlusion.intensity);
			upsample_pass.draw(gl);

			for unit in [2u32, 1, 0] {
				crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + unit);
				crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, None);
			}
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, previous_framebuffer);
			crate::core::glstatecache::viewport(gl, previous_viewport[0], previous_viewport[1], previous_viewport[2], previous_viewport[3]);
			crate::core::glstatecache::use_program(gl, previous_program);
			crate::core::glstatecache::bind_vertex_array(gl, previous_vertex_array);
			crate::core::glstatecache::active_texture(gl, previous_active_texture);
			for (capability, is_enabled) in [(glow::DEPTH_TEST, is_depth_test_enabled), (glow::BLEND, is_blend_enabled), (glow::SCISSOR_TEST, is_scissor_test_enabled), (glow::CULL_FACE, is_cull_face_enabled)] {
				if is_enabled {
					crate::core::glstatecache::enable(gl, capability);
				}
			}
		}
		Some(target.result_texture)
	}

	//==============================================================================
	/// 모서리 어둠 결과 텍스처 반환. (원본 getAmbientOcclusionTexture, 아직 셈하지 않았거나 꺼졌으면 None)
	///
	/// # 돌려줌
	/// 결과 텍스처. (RGBA8, r 보임, gba 깊이)
	//==============================================================================
	pub fn get_ambient_occlusion_texture(&self) -> Option<GlTexture> {
		match (self.ambient_occlusion.is_enabled, self.ambient_occlusion_target.as_ref()) {
			(true, Some(target)) => {
				Some(target.result_texture)
			}
			_ => {
				None
			}
		}
	}

	//==============================================================================
	/// 모서리 어둠 판이 그 크기로 있게 하기. (원본 readAmbientOcclusionTarget, 크기가 같으면 있던 것, 다르면 다시 짓는다, 짓지 못하면 false)
	//==============================================================================
	fn ensure_ambient_occlusion_target(&mut self, gl: &GlContext, width: i32, height: i32, cell_width: i32, cell_height: i32) -> bool {
		if let Some(target) = self.ambient_occlusion_target.as_ref() {
			if target.width == width && target.height == height && target.cell_width == cell_width && target.cell_height == cell_height {
				return true;
			}
		}
		self.delete_ambient_occlusion_target(gl);
		unsafe {
			let previous_texture = read_texture_binding(gl);
			let previous_framebuffer = read_framebuffer_binding(gl);
			let mut is_complete = true;
			let mut create_layer = |texture_width: i32, texture_height: i32| -> Option<(GlTexture, GlFramebuffer)> {
				let texture = crate::core::glstatecache::create_texture(gl).ok()?;
				crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(texture));
				gl.tex_storage_2d(glow::TEXTURE_2D, 1, glow::RGBA8, texture_width, texture_height);
				gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
				gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::NEAREST as i32);
				gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
				gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
				let framebuffer = match crate::core::glstatecache::create_framebuffer(gl) {
					Ok(framebuffer) => {
						framebuffer
					}
					Err(_) => {
						crate::core::glstatecache::delete_texture(gl, texture);
						is_complete = false;
						return None;
					}
				};
				crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(framebuffer));
				gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(texture), 0);
				is_complete = is_complete && gl.check_framebuffer_status(glow::FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE;
				Some((texture, framebuffer))
			};
			let occlusion_layer = create_layer(cell_width, cell_height);
			let blur_layer = create_layer(cell_width, cell_height);
			let result_layer = create_layer(width, height);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, previous_texture);
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, previous_framebuffer);
			let layers = [occlusion_layer, blur_layer, result_layer];
			if !is_complete || layers.iter().any(|layer| layer.is_none()) {
				for (texture, framebuffer) in layers.into_iter().flatten() {
					crate::core::glstatecache::delete_texture(gl, texture);
					crate::core::glstatecache::delete_framebuffer(gl, framebuffer);
				}
				return false;
			}
			let [occlusion_layer, blur_layer, result_layer] = layers.map(|layer| layer.unwrap_or_else(|| unreachable!("앞에서 걸렀다")));
			self.ambient_occlusion_target = Some(AmbientOcclusionTarget {
				occlusion_texture: occlusion_layer.0,
				occlusion_framebuffer: occlusion_layer.1,
				blur_texture: blur_layer.0,
				blur_framebuffer: blur_layer.1,
				result_texture: result_layer.0,
				result_framebuffer: result_layer.1,
				width,
				height,
				cell_width,
				cell_height,
			});
		}
		true
	}

	//==============================================================================
	/// 모서리 어둠 판 지우기. (원본 deleteAmbientOcclusionTarget)
	//==============================================================================
	fn delete_ambient_occlusion_target(&mut self, gl: &GlContext) {
		if let Some(target) = self.ambient_occlusion_target.take() {
			unsafe {
				for texture in [target.occlusion_texture, target.blur_texture, target.result_texture] {
					crate::core::glstatecache::delete_texture(gl, texture);
				}
				for framebuffer in [target.occlusion_framebuffer, target.blur_framebuffer, target.result_framebuffer] {
					crate::core::glstatecache::delete_framebuffer(gl, framebuffer);
				}
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	/// 원본 파일에서 `const 이름 = ...` 뒤 첫 백틱 문자열을 읽는다. (원본 뿌리 ../vanilla.js, 없으면 None 이라 견주기를 건너뛴다)
	fn read_original_template(name: &str, after: &str) -> Option<String> {
		let path = std::env::var("VANILLA_JS_PATH").unwrap_or_else(|_| format!("{}/../vanilla.js", env!("CARGO_MANIFEST_DIR")));
		let source = std::fs::read_to_string(format!("{}/src/graphics3d/toon/toonpostprocess.js", path)).ok()?;
		let start = source.find(&format!("const {} = ", name))?;
		let tail_start = start + source[start..].find(after)? + after.len();
		let tail_end = tail_start + source[tail_start..].find("`;")?;
		Some(source[tail_start..tail_end].to_string())
	}

	//==============================================================================
	/// AO 흐림은 방향 유니폼 하나로 가로와 세로를 같이 하고, 키우기는 반 해상도 칸 2 x 2 쌍선형 네 탭이다. (원본 394f5af, 셰이더 글자까지 같다)
	//==============================================================================
	#[test]
	fn ambient_occlusion_blur_and_upsample_match_original() {
		assert!(AMBIENT_OCCLUSION_BLUR_FRAGMENT_SHADER.contains("uniform ivec2 blurDirection;"));
		assert!(AMBIENT_OCCLUSION_BLUR_FRAGMENT_SHADER.contains("cell + blurDirection * offset"));
		assert!(AMBIENT_OCCLUSION_UPSAMPLE_FRAGMENT_SHADER.contains("ivec2 baseCell = ivec2(floor(point));"));
		assert!(!AMBIENT_OCCLUSION_UPSAMPLE_FRAGMENT_SHADER.contains("GAUSSIAN_WEIGHTS"));
		assert!(!AMBIENT_OCCLUSION_UPSAMPLE_FRAGMENT_SHADER.contains("nearestCell"));
		let Some(blur) = read_original_template("AMBIENT_OCCLUSION_BLUR_FRAGMENT_SHADER", "AMBIENT_OCCLUSION_WEIGHT_CHUNK + `") else {
			println!("(원본 저장소가 없어 셰이더 글자 견주기는 건너뜀)");
			return;
		};
		assert!(AMBIENT_OCCLUSION_BLUR_FRAGMENT_SHADER.ends_with(&blur), "흐림 셰이더가 원본과 다름");
		let upsample = read_original_template("AMBIENT_OCCLUSION_UPSAMPLE_FRAGMENT_SHADER", "AMBIENT_OCCLUSION_WEIGHT_CHUNK + `").expect("원본 키우기");
		assert!(AMBIENT_OCCLUSION_UPSAMPLE_FRAGMENT_SHADER.ends_with(&upsample), "키우기 셰이더가 원본과 다름");
	}

	//==============================================================================
	/// FXAA 와 대비 적응 샤픈 셰이더는 원본 FXAA_FRAGMENT_SHADER 와 글자까지 같다. (원본 b2bf1a9)
	//==============================================================================
	#[test]
	fn fxaa_shader_matches_original() {
		assert!(FXAA_FRAGMENT_SHADER.contains("uniform float sharpenStrength;"));
		assert!(FXAA_FRAGMENT_SHADER.contains("vec3 sharpen(vec3 color, vec2 coordinate)"));
		let Some(fxaa) = read_original_template("FXAA_FRAGMENT_SHADER", "`") else {
			println!("(원본 저장소가 없어 셰이더 글자 견주기는 건너뜀)");
			return;
		};
		assert_eq!(FXAA_FRAGMENT_SHADER, fxaa, "FXAA 셰이더가 원본과 다름");
	}
}
