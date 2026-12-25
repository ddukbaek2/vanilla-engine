//==============================================================================
//! 섀도우 맵. (원본 graphics3d/shadowmap.js)
//! - 방향광 실시간 그림자, 깊이 텍스처(하드웨어 비교 샘플링, sampler2DShadow) + 직교 광원 행렬.
//! - begin_render() 로 깊이 패스를 시작하고, 결과 텍스처를 본 패스에서 샘플링한다.
//! - 광원 행렬은 텍셀 단위로 스냅해 이동 시 그림자 가장자리 떨림을 줄인다. 빛이 거의 바로 위나 아래로 나아가면 위쪽을 z 축으로 잡아 행렬이 깨지지 않게 한다.
//! - 지을 때 앞의 텍스처와 프레임버퍼 묶음을 돌린다. (모형을 지은 뒤에 지어도 깊이 텍스처가 텍스처 유닛에 남아 그리기가 INVALID_OPERATION 이 되지 않게)
//! - ShadowAtlas: 점광과 스포트라이트의 그림자를 깊이 텍스처 한 장에 칸으로 나눠 담는다. (원본 ShadowAtlas, 유니티 URP 의 추가 빛 그림자 아틀라스 꼴)
//!   칸 크기는 URP 기본과 같이 정한다. 칸마다 tile_resolution 을 바라고, 아틀라스에 다 들어가지 않으면 다 들어갈 때까지 칸 한 변을 반씩 줄인다. (점광 하나면 512, 스포트라이트 하나면 1024)
//!   툰 셰이더는 받는 자리를 노멀 쪽으로 그 거리의 칸 텍셀 (1 + 3 x (1 - dot(N, L))) 개만큼 밀어 견준다. (빛에 비스듬한 면일수록 크게, 그림자 여드름을 막는다)
//! - 텍셀 스냅의 반올림은 원본 Math.round 와 같이 0.5 를 위로 올린다. (러스트 round 는 0 에서 먼 쪽이라 음수에서 다르다)
//! - 원본 해상도 기본값 인자 2048 은 DEFAULT_SHADOWMAP_RESOLUTION 으로 둔다. (러스트에 기본값 인자가 없다)
//! - 해 그림자 치우침은 set_bias(깊이, 노멀) 의 그림자 텍셀 단위 값이다. (기본 1, 1, 유니티 URP 의 Depth Bias, Normal Bias 와 같은 단위, 받는 쪽 ToonRenderer 가 텍셀 크기와 기울기를 곱해 건다)
//! - 그림자 갱신 방식(원본 ShadowUpdateMode)은 ShadowMap 과 ShadowAtlas 가 하나씩 가진 그림자 깊이 캐시(원본 createShadowCache)에 둔다. ToonDrawQueue 가 견주고 begin_render 가 그 결정대로 묶는다.
//!   begin_render 가 &self 로 캐시를 고치므로 캐시는 RefCell 에 둔다. (원본은 객체 안 값을 바로 고친다)
//! - 카메라 상대 렌더링: 광원 보기의 이동(텍셀 맞춤을 한 것)과 초점을 f64 로 들고(LightBasis), get_relative_light_view_projection_matrix(원점) 가 원점을 뺀 점을 받는 행렬을 짓는다.
//!   아틀라스 칸은 빛의 자리를 원점에 둔 relative_view_projection_matrix 와 빛의 f64 자리 position 을 같이 든다. (ToonRenderer::set_camera_relative_rendering)
//! - 품질 따름: new_from_quality 로 지으면 해상도가 품질 항목(ShadowResolution, LocalShadowResolution, LocalShadowTileResolution)을 따르고 begin_render 가 바뀜 차례 번호를 보고 다시 짓는다.
//!   begin_render 와 ToonDrawQueue 가 &self 로 받으므로 판(프레임버퍼, 깊이 텍스처, 해상도)은 Rc<Cell> 에, 아틀라스 칸 나눔은 RefCell 에 둔다. (원본은 객체 안 값을 바로 고친다)
//!   판을 받은 ToonRenderer 는 같은 Rc 를 들고 begin_frame 에서 새 판으로 바꿔 든다. (원본은 받은 객체를 든다)
//! - 해 그림자 거르기(ShadowFilter)의 셰이더 값과 치우침 반지름, PCSS 셰이더 조각은 여기 두고 ToonRenderer 와 SkinnedModelRenderer 가 같이 쓴다. (read_shadow_filter_settings, read_shadow_filter_radius, SHADOW_PCSS_GLSL)
//==============================================================================
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::base::matrix4::Matrix4;
use crate::base::vector3::Vector3;
use crate::core::graphic::GlTexture;
use crate::core::qualitysettings::{QualityItem, ShadowFilter};
use crate::graphics3d::GlFramebuffer;

//==============================================================================
// 전역 상수 목록.
//==============================================================================
/// 해상도 기본값. (원본 생성자 기본 인자)
pub const DEFAULT_SHADOWMAP_RESOLUTION: i32 = 2048;

/// 그림자 아틀라스 한 변의 기본값. (원본 ShadowAtlas 의 기본값 인자, 유니티 URP 의 추가 빛 그림자 아틀라스 기본 2048)
pub const DEFAULT_SHADOW_ATLAS_RESOLUTION: i32 = 2048;

/// 그림자 아틀라스 칸마다 바라는 한 변의 기본값. (원본 ShadowAtlas 의 기본값 인자, 유니티 URP 의 추가 빛 그림자 해상도 단계 High 기본 1024, 빛의 기본 단계가 High)
pub const DEFAULT_SHADOW_ATLAS_TILE_RESOLUTION: i32 = 1024;

/// 캐릭터 그림자 칸의 처음 해상도와 가장 작은 해상도. (품질 항목 CharacterShadowResolution 을 따르는데 엔진이 없을 때, 높음 단계와 같다, 이보다 작아지면 칸을 두지 않는다)
const DEFAULT_CHARACTER_SHADOW_RESOLUTION: i32 = 1024;
const CHARACTER_SHADOW_RESOLUTION_MINIMUM: i32 = 16;

/// 캐릭터 칸을 맞추는 도우미(fit_character_light_matrix)가 덮는 너비에 곱해 앞뒤로 덮는 깊이의 배수. (깊이가 24 비트라 넓혀도 정밀도가 남고, 캐릭터 아래 땅까지 받는다)
const CHARACTER_SHADOW_DEPTH_SCALE: f64 = 8.0;

/// 그림자 아틀라스가 받는 점광과 스포트라이트 수의 상한. (셰이더의 유니폼 배열 크기)
pub const SHADOW_ATLAS_MAXIMUM_LIGHTS: usize = 4;

/// 해 그림자 치우침의 기본값. (그림자 텍셀 단위, 유니티 URP 애셋의 Depth Bias 1, Normal Bias 1 과 같은 단위와 값)
pub(crate) const DEFAULT_SHADOW_DEPTH_BIAS: f64 = 1.0;
pub(crate) const DEFAULT_SHADOW_NORMAL_BIAS: f64 = 1.0;

/// 해 그림자 거르기의 치우침 반지름. (텍셀, ShadowMap::set_bias 의 텍셀 단위 치우침에 곱한다, read_shadow_filter_radius)
/// - 거르기가 받는 자리에서 멀리 읽을수록 치우침도 키운다. 유니티 URP ShadowUtils.GetShadowBias 는 부드러운 그림자일 때만 깊이와 노멀 치우침에
///   커널 반지름(Low 3x3 1.5, Medium 5x5 2.5, High 7x7 3.5)을 곱하고, 부드러운 그림자를 끄면 곱하지 않는다. (1 배)
/// - hard 는 1, pcf3x3 은 1.5 다. PCSS 는 거르기 반지름이 반그림자 폭을 따라 바뀌어 pcf3x3 과 같은 1.5 를 바탕으로 두고, 기울기 비례 치우침이 나머지를 맡는다.
const SHADOW_FILTER_HARD_RADIUS: f64 = 1.0;
const SHADOW_FILTER_SOFT_RADIUS: f64 = 1.5;

/// 해 그림자의 기울기 비례 치우침의 텍셀 배수와 기울기 상한. (read_shadow_bias)
/// - 기울기 비례 치우침은 텍셀 하나 안에서 면의 깊이가 바뀌는 몫(텍셀 크기 x tan(빛과 노멀 사이 각))에 2.5 를 곱한다. (URP 가 HDRP 기본값과 같다고 적은 slope scale 2.5)
/// - 기울기는 10(약 84 도)에서 자른다. (빛과 거의 나란한 면에서 치우침이 끝없이 커지지 않게, 언리얼의 MaxSlopeDepthBias 와 같은 자리)
const SHADOW_SLOPE_BIAS: f64 = 2.5;
const SHADOW_MAXIMUM_SLOPE: f64 = 10.0;

/// PCSS 빛의 처음 각반지름. (라디안, 0.4.1 설계 C D1 의 기본값, ShadowMap::set_light_angular_radius)
/// - 해는 평행광이라 빛의 크기를 각도로 받는다. 반그림자 폭 = (받는 깊이 - 가린 깊이) x tan(각반지름). (유니티 HDRP 방향광의 Angular Diameter 와 같은 뜻, 그 값의 반)
pub const DEFAULT_SHADOW_LIGHT_ANGULAR_RADIUS: f64 = 0.02;

/// PCSS 가린 것 찾기와 거르기 반지름의 상한. (텍셀, 0.4.1 설계 C D1 의 maximumRadius)
const SHADOW_PCSS_MAXIMUM_RADIUS: f64 = 16.0;

/// 해 그림자 거르기 셈 번호. (read_shadow_filter_settings 의 첫 칸, 셰이더가 읽는 값)
const SHADOW_FILTER_MODE_HARD: f64 = 0.0;
const SHADOW_FILTER_MODE_PCF: f64 = 1.0;
const SHADOW_FILTER_MODE_PCSS: f64 = 2.0;

/// PCSS 셰이더 조각. (툰 렌더러와 스킨 모델 렌더러가 같이 쓴다, 날 깊이를 읽는 highp sampler2D 로 손으로 견준다, 원본 SHADOW_PCSS_GLSL 과 같은 글)
/// - 셈은 Fernando 2005 NVIDIA "Percentage-Closer Soft Shadows" 의 세 걸음이다. 1 가린 것 찾기(받는 깊이보다 앞인 깊이의 평균),
///   2 반그림자 폭 = (받는 깊이 - 가린 깊이) x 깊이 범위 x tan(빛 각반지름) / 텍셀 월드 크기(평행광의 기하), 3 그 폭으로 거르기(손으로 견준 비율).
/// - 표본은 보겔 원판(황금각 나선)이고 화소마다 인터리브드 그래디언트 잡음(Jimenez 2014)으로 돌린다. 표본 수가 16 이든 32 든 원판을 고르게 덮는다. (멈춘 화면은 실행마다 같다)
/// - filterSettings 는 read_shadow_filter_settings 의 값이다. (x 셈 번호, y 표본 수, z 깊이 1 의 반그림자 텍셀, w 반지름 상한 텍셀)
/// - projected 는 0 ~ 1 의 그림자 판 자리와 치우침을 건 받는 깊이다. 판 밖은 부르는 쪽이 거른다.
/// - 셰이더 글을 concat! 으로 붙이는 곳이 쓰게 매크로로 두고, 같은 글을 상수 SHADOW_PCSS_GLSL 로도 내보낸다.
macro_rules! shadow_pcss_glsl {
	() => {
		"float readShadowRotationNoise(vec2 fragmentCoordinate) {
	return fract(52.9829189 * fract(dot(fragmentCoordinate, vec2(0.06711056, 0.00583715))));
}
vec2 readShadowVogelOffset(int sampleIndex, int sampleCount, float rotation) {
	float radius = sqrt((float(sampleIndex) + 0.5) / float(sampleCount));
	float angle = float(sampleIndex) * 2.39996323 + rotation;
	return vec2(cos(angle), sin(angle)) * radius;
}
float readPercentageCloserSoftShadow(highp sampler2D depthTexture, vec3 projected, float texelSize, vec4 filterSettings, vec2 fragmentCoordinate) {
	int sampleCount = int(filterSettings.y);
	float rotation = readShadowRotationNoise(fragmentCoordinate) * 6.28318531;
	float searchRadius = clamp(projected.z * filterSettings.z, 1.0, filterSettings.w) * texelSize;
	float blockerDepthSum = 0.0;
	float blockerCount = 0.0;
	for (int sampleIndex = 0; sampleIndex < 32; ++sampleIndex) {
		if (sampleIndex >= sampleCount) {
			break;
		}
		float depth = texture(depthTexture, projected.xy + readShadowVogelOffset(sampleIndex, sampleCount, rotation) * searchRadius).r;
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
	float lit = 0.0;
	for (int sampleIndex = 0; sampleIndex < 32; ++sampleIndex) {
		if (sampleIndex >= sampleCount) {
			break;
		}
		float depth = texture(depthTexture, projected.xy + readShadowVogelOffset(sampleIndex, sampleCount, rotation) * filterRadius).r;
		lit += projected.z <= depth ? 1.0 : 0.0;
	}
	return lit / float(max(sampleCount, 1));
}
"
	};
}
pub(crate) use shadow_pcss_glsl;
/// PCSS 셰이더 조각 글. (shadow_pcss_glsl 매크로와 같은 글, 게임의 대체 셰이더가 같은 PCSS 를 쓸 때 원본 SHADOW_PCSS_GLSL 처럼 붙인다, 함수 readPercentageCloserSoftShadow(highp sampler2D, vec3, float, vec4, vec2))
pub const SHADOW_PCSS_GLSL: &str = shadow_pcss_glsl!();

/// 점광과 스포트라이트 그림자 받기 셰이더 조각. (readLocalShadow(칸 번호, 월드 자리, 월드 노멀) 는 받는 몫 0 ~ 1, 툰 몸과 Lit 이 같은 글을 쓴다, 원본 LOCAL_SHADOW_GLSL)
/// - 부르는 셰이더가 localShadowTexture(sampler2DShadow)와 칸 자리(localShadowAtlas, localShadowPositions, localShadowForwards, localShadowUps, localShadowTiles)를 먼저 선언한다. (렌더러의 프레임 블록이나 유니폼, 값은 ShadowAtlas::get_lights)
/// - 점광은 큐브 여섯 면 가운데 노멀 쪽으로 민 자리의 가장 큰 축의 면을 고르고, 스포트라이트는 원근 한 칸이다. 거르기는 3x3 PCF 다.
/// - 칸 밖이면 그림자 없음은 스포트라이트만이다. 점광은 고른 면이 늘 맞고, 두 축이 같은 면 모서리에서 나눈 값이 GPU 에 따라 1 을 아주 조금 넘어 빛이 새므로 보지 않는다. (읽는 자리는 칸 안으로 막는다)
macro_rules! local_shadow_glsl {
	() => {
		"float readLocalShadow(int slot, vec3 position, vec3 normal) {
	vec4 lightPosition = localShadowPositions[slot];
	vec4 forwardFar = localShadowForwards[slot];
	vec4 upTangent = localShadowUps[slot];
	float tile = localShadowTiles[slot];
	vec3 toPoint = position - lightPosition.xyz;
	vec3 forward = forwardFar.xyz;
	vec3 up = upTangent.xyz;
	float tangent = upTangent.w;
	float near = lightPosition.w;
	float far = forwardFar.w;
	float tileSize = localShadowAtlas.y;
	float texel = localShadowAtlas.z;
	bool isPointLight = tangent <= 0.0;
	float along = dot(forward, toPoint);
	if (isPointLight) {
		vec3 magnitude = abs(toPoint);
		along = max(magnitude.x, max(magnitude.y, magnitude.z));
		tangent = 1.0;
	}
	if (along <= near || along >= far) {
		return 1.0;
	}
	float slope = 1.0 - clamp(dot(normal, -normalize(toPoint)), 0.0, 1.0);
	vec3 offsetPoint = toPoint + normal * (2.0 * along * tangent * texel / tileSize) * (1.0 + 3.0 * slope);
	if (isPointLight) {
		vec3 magnitude = abs(offsetPoint);
		if (magnitude.x >= magnitude.y && magnitude.x >= magnitude.z) {
			forward = vec3(offsetPoint.x >= 0.0 ? 1.0 : -1.0, 0.0, 0.0);
			up = vec3(0.0, 1.0, 0.0);
			tile += offsetPoint.x >= 0.0 ? 0.0 : 1.0;
		}
		else if (magnitude.y >= magnitude.z) {
			forward = vec3(0.0, offsetPoint.y >= 0.0 ? 1.0 : -1.0, 0.0);
			up = vec3(0.0, 0.0, 1.0);
			tile += offsetPoint.y >= 0.0 ? 2.0 : 3.0;
		}
		else {
			forward = vec3(0.0, 0.0, offsetPoint.z >= 0.0 ? 1.0 : -1.0);
			up = vec3(0.0, 1.0, 0.0);
			tile += offsetPoint.z >= 0.0 ? 4.0 : 5.0;
		}
	}
	along = max(dot(forward, offsetPoint), near);
	vec3 right = cross(forward, up);
	vec2 projected = vec2(dot(right, offsetPoint), dot(up, offsetPoint)) / (along * tangent);
	if (!isPointLight && (abs(projected.x) > 1.0 || abs(projected.y) > 1.0)) {
		return 1.0;
	}
	float depth = ((far + near) / (far - near) - 2.0 * far * near / ((far - near) * along)) * 0.5 + 0.5 - 0.0005;
	float grid = localShadowAtlas.x;
	vec2 origin = vec2(mod(tile, grid), floor(tile / grid)) * tileSize;
	vec2 center = origin + (projected * 0.5 + 0.5) * tileSize;
	vec2 low = origin + vec2(texel * 1.5);
	vec2 high = origin + vec2(tileSize - texel * 1.5);
	float lit = 0.0;
	for (int offsetY = -1; offsetY <= 1; ++offsetY) {
		for (int offsetX = -1; offsetX <= 1; ++offsetX) {
			lit += texture(localShadowTexture, vec3(clamp(center + vec2(float(offsetX), float(offsetY)) * texel, low, high), depth));
		}
	}
	return mix(1.0, lit / 9.0, localShadowAtlas.w);
}
"
	};
}
pub(crate) use local_shadow_glsl;

/// 점광 큐브 여섯 면의 앞쪽과 위쪽. (+x, -x, +y, -y, +z, -z 차례, 오른쪽은 앞쪽 x 위쪽, 셰이더의 면 고르기와 같다)
const CUBE_FACE_FORWARDS: [[f64; 3]; 6] = [[1.0, 0.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, -1.0]];
const CUBE_FACE_UPS: [[f64; 3]; 6] = [[0.0, 1.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0], [0.0, 1.0, 0.0]];

/// 점광과 스포트라이트 그림자의 기본 가까운 거리. (read_point_light_shadow_near)
const POINT_LIGHT_SHADOW_DEFAULT_NEAR: f64 = 0.05;
/// 빛이 닿는 거리가 끝없음(0)일 때의 그림자 먼 거리. (read_point_light_shadow_far)
const POINT_LIGHT_SHADOW_DEFAULT_FAR: f64 = 30.0;

//==============================================================================
/// 점광과 스포트라이트 그림자의 가까운 거리 읽기. (원본 readPointLightShadowNear 와 같다)
/// - 하한은 0.001 과 빛이 닿는 거리 x 0.01 가운데 작은 쪽이다. (그림자 Near Plane 꼴, 아주 작은 빛도 둘레가 잘리지 않는다)
/// - 주지 않으면(None) 0.05 와 빛이 닿는 거리 x 0.05 가운데 작은 쪽이다.
/// - 빛이 닿는 거리가 0 이하(끝없음)면 먼 거리 30 으로 셈한다. 한 번 셈한 값을 다시 넣어도 같은 값이다.
///
/// # 인자
/// - `shadow_near`: 빛이 준 가까운 거리. (없으면 None)
/// - `range`: 빛이 닿는 거리. (0 이면 끝없음)
///
/// # 돌려줌
/// 그림자 칸의 가까운 거리.
///
/// # 예제
/// ```rust
/// use vanilla::read_point_light_shadow_near;
///
/// assert_eq!(read_point_light_shadow_near(None, 8.0), 0.05);
/// assert_eq!(read_point_light_shadow_near(None, 0.0025), 0.000125);
/// assert_eq!(read_point_light_shadow_near(Some(0.0001), 8.0), 0.001);
/// ```
//==============================================================================
pub fn read_point_light_shadow_near(shadow_near: Option<f64>, range: f64) -> f64 {
	let shadow_range = if range > 0.0 { range } else { POINT_LIGHT_SHADOW_DEFAULT_FAR };
	match shadow_near {
		None => POINT_LIGHT_SHADOW_DEFAULT_NEAR.min(shadow_range * 0.05),
		Some(shadow_near) => (0.001f64).min(shadow_range * 0.01).max(shadow_near),
	}
}

//==============================================================================
/// 점광과 스포트라이트 그림자의 먼 거리 읽기. (원본 readPointLightShadowFar 와 같다, 가까운 거리에 닿아도 빛이 닿는 거리 x 0.01 만큼은 남긴다)
///
/// # 인자
/// - `shadow_near`: read_point_light_shadow_near 의 가까운 거리.
/// - `range`: 빛이 닿는 거리. (0 이면 30)
///
/// # 돌려줌
/// 그림자 칸의 먼 거리.
///
/// # 예제
/// ```rust
/// use vanilla::read_point_light_shadow_far;
///
/// assert_eq!(read_point_light_shadow_far(0.05, 8.0), 8.0);
/// assert_eq!(read_point_light_shadow_far(0.05, 0.0), 30.0);
/// ```
//==============================================================================
pub fn read_point_light_shadow_far(shadow_near: f64, range: f64) -> f64 {
	let shadow_range = if range > 0.0 { range } else { POINT_LIGHT_SHADOW_DEFAULT_FAR };
	(shadow_near + shadow_range * 0.01).max(shadow_range)
}

//==============================================================================
/// 해 그림자 거르기의 치우침 반지름. (텍셀, ShadowMap::set_bias 의 텍셀 단위 치우침에 곱하는 값, 툰 렌더러와 스킨 모델 렌더러가 같이 쓴다, 원본 readShadowFilterRadius)
/// - Hard 는 1(유니티 URP 의 부드러운 그림자를 끈 것), 나머지는 1.5(3x3 PCF 가 가운데에서 1.5 텍셀까지 읽는다, URP Low 3x3 의 커널 반지름)다.
///
/// # 인자
/// - `shadow_filter`: ShadowFilter.
///
/// # 돌려줌
/// 반지름. (텍셀)
///
/// # 예제
/// 거르기마다의 치우침 반지름
/// ```rust
/// use vanilla::{read_shadow_filter_radius, ShadowFilter};
///
/// assert_eq!(read_shadow_filter_radius(ShadowFilter::Hard), 1.0);
/// assert_eq!(read_shadow_filter_radius(ShadowFilter::Pcf3x3), 1.5);
/// ```
//==============================================================================
pub fn read_shadow_filter_radius(shadow_filter: ShadowFilter) -> f64 {
	if shadow_filter == ShadowFilter::Hard {
		SHADOW_FILTER_HARD_RADIUS
	}
	else {
		SHADOW_FILTER_SOFT_RADIUS
	}
}

//==============================================================================
/// 해 그림자 거르기 셰이더 값. (툰 렌더러 프레임 블록의 shadowFilterSettings, 스킨 모델 렌더러의 같은 이름 유니폼, 원본 readShadowFilterSettings)
/// - [셈 번호 (0 Hard, 1 Pcf3x3, 2 PCSS), 표본 수, 깊이 1 의 반그림자 텍셀, 반지름 상한 텍셀].
/// - PCSS 의 반그림자 텍셀은 깊이 범위(깊이 0 ~ 1 의 월드 거리) x tan(빛 각반지름) / 텍셀 월드 크기다. 깊이 범위와 텍셀 크기는 직교 빛 행렬에서 읽는다. (해 그림자 치우침과 같은 셈)
///
/// # 인자
/// - `light_view_projection_matrix`: 빛 보기 투영 행렬. (직교)
/// - `resolution`: 그림자 판 한 변의 텍셀 수.
/// - `shadow_filter`: ShadowFilter.
/// - `light_angular_radius`: 빛 각반지름. (라디안, 0 ~ 0.5 로 자른다, 원본 기본값 인자는 DEFAULT_SHADOW_LIGHT_ANGULAR_RADIUS)
///
/// # 돌려줌
/// [셈 번호, 표본 수, 깊이 1 의 반그림자 텍셀, 반지름 상한 텍셀]
///
/// # 예제
/// PCSS 16 의 셰이더 값
/// ```rust
/// use vanilla::{read_shadow_filter_settings, Matrix4, ShadowFilter, DEFAULT_SHADOW_LIGHT_ANGULAR_RADIUS};
///
/// let light_matrix = Matrix4::create_orthographic(-4.0, 4.0, -4.0, 4.0, 0.5, 20.0);
/// let settings = read_shadow_filter_settings(&light_matrix, 2048, ShadowFilter::Pcss16, DEFAULT_SHADOW_LIGHT_ANGULAR_RADIUS);
/// assert_eq!((settings[0], settings[1], settings[3]), (2.0, 16.0, 16.0));
/// ```
//==============================================================================
pub fn read_shadow_filter_settings(light_view_projection_matrix: &Matrix4, resolution: i32, shadow_filter: ShadowFilter, light_angular_radius: f64) -> [f64; 4] {
	match shadow_filter {
		ShadowFilter::Hard => {
			[SHADOW_FILTER_MODE_HARD, 1.0, 0.0, 0.0]
		}
		ShadowFilter::Pcss16 | ShadowFilter::Pcss32 => {
			let elements = light_view_projection_matrix.read_elements();
			let width_scale = crate::base::trigonometry::hypot_list(&[elements[0], elements[4], elements[8]]);
			let depth_scale = crate::base::trigonometry::hypot_list(&[elements[2], elements[6], elements[10]]) * 0.5;
			let texel_world_size = 2.0 / (width_scale.max(1e-6) * resolution.max(1) as f64);
			let depth_range = 1.0 / depth_scale.max(1e-6);
			let angular_radius = light_angular_radius.clamp(0.0, 0.5);
			let sample_count = if shadow_filter == ShadowFilter::Pcss32 { 32.0 } else { 16.0 };
			[SHADOW_FILTER_MODE_PCSS, sample_count, depth_range * angular_radius.tan() / texel_world_size, SHADOW_PCSS_MAXIMUM_RADIUS]
		}
		ShadowFilter::Pcf3x3 => {
			DEFAULT_SHADOW_FILTER_SETTINGS
		}
	}
}

//==============================================================================
/// 해 그림자 치우침 셈하기. (ShadowMap 의 텍셀 단위 치우침을 셰이더가 쓰는 깊이와 월드 거리로, 원본 readShadowBias)
/// - 텍셀 하나의 월드 크기는 2 / (빛 행렬 첫 줄의 길이 x 해상도), 월드 1 의 깊이(0 ~ 1)는 셋째 줄의 길이 / 2. (직교 빛 행렬, 보기 부분은 강체)
///   유니티 URP 가 방향광의 텍셀 크기를 2 / 투영 m00 / 해상도로 셈하는 것과 같다.
///
/// # 인자
/// - `light_view_projection_matrix`: 빛 보기 투영 행렬.
/// - `resolution`: 그림자 판 한 변의 텍셀 수.
/// - `depth_bias`: 깊이 치우침. (텍셀 단위)
/// - `normal_bias`: 노멀 치우침. (텍셀 단위)
/// - `filter_radius`: 거르기 반지름. (텍셀, 3x3 PCF 는 1.5, read_shadow_filter_radius, 원본은 기본값 인자 SHADOW_FILTER_SOFT_RADIUS)
///
/// # 돌려줌
/// [깊이 치우침 (0 ~ 1 깊이), 노멀 치우침 (월드 거리), 기울기 1 의 치우침 (0 ~ 1 깊이), 기울기 상한]
//==============================================================================
pub(crate) fn read_shadow_bias(light_view_projection_matrix: &Matrix4, resolution: i32, depth_bias: f64, normal_bias: f64, filter_radius: f64) -> [f64; 4] {
	let elements = light_view_projection_matrix.read_elements();
	let width_scale = crate::base::trigonometry::hypot_list(&[elements[0], elements[4], elements[8]]);
	let depth_scale = crate::base::trigonometry::hypot_list(&[elements[2], elements[6], elements[10]]) * 0.5;
	let texel_world_size = 2.0 / (width_scale.max(1e-6) * resolution.max(1) as f64);
	[depth_bias * filter_radius * texel_world_size * depth_scale, normal_bias * filter_radius * texel_world_size, SHADOW_SLOPE_BIAS * texel_world_size * depth_scale, SHADOW_MAXIMUM_SLOPE]
}

//==============================================================================
/// 그림자 칸의 깊이 1 이 담는 월드 거리. (원본 readShadowDepthRange, 직교 빛 행렬 셋째 줄의 길이에서, 그림자 꿰뚫음이 깊이 차이를 두께로 바꾼다)
//==============================================================================
pub(crate) fn read_shadow_depth_range(elements: &[f32; 16]) -> f64 {
	let elements = elements.map(|element| element as f64);
	1.0 / (crate::base::trigonometry::hypot_list(&[elements[2], elements[6], elements[10]]) * 0.5).max(1e-6)
}

/// 3x3 PCF 의 거르기 셰이더 값. (받을 그림자가 없을 때 툰 렌더러가 프레임 블록에 쓰는 값, read_shadow_filter_settings 의 Pcf3x3)
pub(crate) const DEFAULT_SHADOW_FILTER_SETTINGS: [f64; 4] = [SHADOW_FILTER_MODE_PCF, 9.0, 0.0, 0.0];

//==============================================================================
/// 날 깊이 읽기 샘플러 객체 짓기. (비교를 끄고 가장 가까운 텍셀, PCSS 가 비교 깊이 텍스처를 sampler2D 로 읽을 때 그 유닛에 묶는다, 원본 createShadowDepthSampler)
/// - 깊이 형식(DEPTH_COMPONENT24, DEPTH_COMPONENT16)은 비교를 끄면 선형 거르기를 받지 않아 NEAREST 다. (OpenGL ES 3.0 3.8.13, 거르기를 받지 않는 형식에 LINEAR 면 불완전 텍스처)
/// - 샘플러 객체는 텍스처의 비교 설정을 덮어쓴다. 쓴 뒤 bind_sampler(유닛, None) 로 풀어 다른 프로그램의 비교 읽기를 지킨다.
//==============================================================================
pub(crate) fn create_shadow_depth_sampler(gl: &crate::GlContext) -> Result<glow::Sampler, String> {
	unsafe {
		let sampler = gl.create_sampler()?;
		gl.sampler_parameter_i32(sampler, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
		gl.sampler_parameter_i32(sampler, glow::TEXTURE_MAG_FILTER, glow::NEAREST as i32);
		gl.sampler_parameter_i32(sampler, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
		gl.sampler_parameter_i32(sampler, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
		gl.sampler_parameter_i32(sampler, glow::TEXTURE_COMPARE_MODE, glow::NONE as i32);
		Ok(sampler)
	}
}

//==============================================================================
/// 품질 값의 그림자 해상도를 기기 한도로 줄이기. (원본 readQualityShadowResolution 의 readEffectiveValue, 한도는 GL MAX_TEXTURE_SIZE)
//==============================================================================
fn read_limited_shadow_resolution(gl: &crate::GlContext, resolution: i32) -> i32 {
	let maximum_texture_size = unsafe { crate::core::glstatecache::get_parameter_i32(gl, glow::MAX_TEXTURE_SIZE) };
	if maximum_texture_size > 0 {
		resolution.min(maximum_texture_size).max(1)
	}
	else {
		resolution.max(1)
	}
}

//==============================================================================
/// 그림자 판. (프레임버퍼, 깊이 텍스처, 한 변, 아틀라스는 격자와 칸 한 변까지, Rc<Cell> 로 ToonRenderer 와 나눠 든다)
/// - 해상도를 바꿔 다시 지으면 새 판으로 바뀌고, 판을 받은 ToonRenderer 는 begin_frame 에서 다른 것을 보고 새 판으로 바꿔 든다. (원본은 받은 객체를 든다)
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ShadowTarget {
	pub(crate) framebuffer: GlFramebuffer,
	pub(crate) depth_texture: GlTexture,
	pub(crate) resolution: i32,
	/// 아틀라스 격자 한 변. (해 그림자 맵은 1)
	pub(crate) grid_size: i32,
	/// 아틀라스 칸 한 변. (픽셀, 해 그림자 맵은 해상도)
	pub(crate) tile_size: i32,
	/// 장면 칸 오른쪽에 붙인 캐릭터 칸 한 변. (픽셀, 0 이면 칸 없음, 아틀라스는 0)
	pub(crate) character_resolution: i32,
}

impl ShadowTarget {
	//==============================================================================
	/// 두 칸의 텍스처 안 자리. (원본 readShadowRegions, 장면 칸과 캐릭터 칸의 [옮김 x, 옮김 y, 배 x, 배 y], 텍스처 0 ~ 1)
	//==============================================================================
	pub(crate) fn read_shadow_regions(&self) -> [[f64; 4]; 2] {
		let resolution = self.resolution as f64;
		let character_resolution = self.character_resolution as f64;
		let width = resolution + character_resolution;
		let height = resolution.max(character_resolution);
		[[0.0, 0.0, resolution / width, resolution / height], [resolution / width, 0.0, character_resolution / width, character_resolution / height]]
	}
}

//==============================================================================
/// 그림자 깊이를 다시 그리는 방식. (원본 ShadowUpdateMode, ShadowMap 과 ShadowAtlas 의 set_update_mode, ToonDrawQueue::draw_shadows 와 draw_local_shadows 가 따른다)
/// - EveryFrame: 매 프레임 드리우개 전부를 다시 그린다.
/// - OnChange: 빛과 드리우개가 그대로면 다시 그리지 않는다. 오래 그대로인 드리우개는 따로 구워 두고, 움직이는 것만 매 프레임 그 위에 덧그린다. (기본, 화면은 매 프레임 그린 것과 같다)
/// - Interval: N 프레임마다 한 번 전부 다시 그린다. (사이의 프레임은 앞의 그림자를 그대로 써서, 움직이는 것의 그림자가 늦게 따라온다)
///
/// # 예제
/// 해 그림자는 바뀔 때만, 점광 그림자는 네 프레임마다
/// ```rust,no_run
/// use vanilla::{GlContext, ShadowAtlas, ShadowMap, ShadowUpdateMode, DEFAULT_SHADOW_ATLAS_TILE_RESOLUTION};
///
/// fn choose_shadow_updates(gl: &GlContext) {
/// 	let mut shadow_map = ShadowMap::new(gl, 1024).unwrap();
/// 	shadow_map.set_update_mode(ShadowUpdateMode::OnChange, 1);
/// 	let mut shadow_atlas = ShadowAtlas::new(gl, 1024, DEFAULT_SHADOW_ATLAS_TILE_RESOLUTION).unwrap();
/// 	shadow_atlas.set_update_mode(ShadowUpdateMode::Interval, 4);
/// 	println!("{:?} {:?} {}", shadow_map.get_update_mode(), shadow_atlas.get_update_mode(), shadow_atlas.get_update_interval());
/// 	shadow_map.destroy(gl);
/// 	shadow_atlas.destroy(gl);
/// }
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ShadowUpdateMode {
	/// 매 프레임 전부.
	EveryFrame,
	/// 바뀔 때만. (기본)
	#[default]
	OnChange,
	/// N 프레임마다.
	Interval,
}

//==============================================================================
/// 다음 begin_render 가 그릴 곳. (원본 캐시의 renderTarget 글 "live", "cache", "copy")
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ShadowRenderTarget {
	/// 판을 비우고 그린다.
	Live,
	/// 구운 판을 비우고 그린다.
	Cache,
	/// 구운 판을 판에 옮기고 그 위에 덧그린다. (비우지 않는다)
	Copy,
}

//==============================================================================
/// 드리우개 하나의 앞 프레임 기록. (원본 writeCasterRecord 의 기록, ToonDrawQueue 가 쓰고 견준다)
/// - header 는 인스턴스 수, 번호 시작, 번호 수, 거르기, 뒤집기, 관절 행렬 길이, 면 버리기를 정수 그대로 둔다. (원본은 Float32Array 에 fround 로 넣는다, 값이 같으면 판정이 같다)
/// - values 는 모형 행렬이나 인스턴스 행렬마다 16 수와 관절 행렬 값이다. (인스턴스 버퍼로 담은 것은 행렬 대신 그릴 인스턴스 수 하나)
//==============================================================================
#[derive(Clone, Debug, Default)]
pub(crate) struct ShadowCasterRecord {
	/// 모형 번호. (None 은 아직 견준 적 없음)
	pub(crate) mesh_id: Option<u64>,
	/// 재질 번호. (None 은 재질 없음)
	pub(crate) material_id: Option<u32>,
	pub(crate) header: [i64; 7],
	/// 인스턴스 버퍼의 (번호, 고친 횟수). (인스턴스 버퍼로 담은 것만 Some, 고치면 다시 굽는다)
	pub(crate) instance_buffer: Option<(u64, u64)>,
	/// 알파 시험 드리우개의 재질 블록 번호. (0 은 알파 시험 없음, 불투명도와 alpha_cutoff 가 그림자 모양을 바꾸니 블록이 바뀐 것을 본다)
	pub(crate) alpha_test_block: u64,
	/// 알파 시험 드리우개의 바탕 텍스처. (알파 시험이 아니면 None)
	pub(crate) alpha_test_texture: Option<crate::core::graphic::GlTexture>,
	/// 디졸브 드리우개의 마스크 텍스처. (원본 record.dissolveTexture, 디졸브가 아니거나 마스크를 주지 않았으면 None)
	pub(crate) dissolve_texture: Option<crate::core::graphic::GlTexture>,
	pub(crate) values: Vec<f32>,
	/// 그대로였던 프레임 수.
	pub(crate) stable_frame_count: u32,
	/// 구운 판에 들었는지.
	pub(crate) is_static: bool,
	/// f64 월드 옮김. (꼴의 world_offset 셋과 인스턴스마다 셋, 옮김이 하나도 없으면 None, 원본 record.worldOffsets)
	pub(crate) world_offsets: Option<Vec<f64>>,
}

//==============================================================================
/// 그림자 깊이 캐시. (원본 createShadowCache 의 결과, ShadowMap 과 ShadowAtlas 가 하나씩 갖는다, 갱신 방식, 움직이지 않는 드리우개를 구운 판, ToonDrawQueue 가 드리우개를 견준 기록)
/// - 유니티 HDRP 의 빛마다의 그림자 갱신 방식(매 프레임, 요청할 때)과 언리얼의 캐시된 그림자 맵(움직이지 않는 것을 구워 두고 움직이는 것만 매 프레임 덧그린다) 꼴이다.
/// - render_target 은 다음 begin_render 가 그릴 곳이다. begin_render 가 쓰고 Live 로 되돌린다.
/// - 구운 판(cache_target)은 처음 구울 때 짓는다. (EveryFrame 과 Interval 은 짓지 않는다)
//==============================================================================
pub(crate) struct ShadowCache {
	pub(crate) resolution: i32,
	/// 판 안에서 이 칸의 왼쪽 자리. (픽셀, 캐릭터 칸은 장면 칸 한 변)
	pub(crate) origin_x: i32,
	/// 판이 칸으로 나뉘었는지. (참이면 이 칸만 비우고 옮기고 그려 옆 칸을 건드리지 않는다, 구운 판은 칸 크기로 따로 짓는다)
	pub(crate) is_region: bool,
	pub(crate) update_mode: ShadowUpdateMode,
	pub(crate) update_interval: u32,
	pub(crate) is_update_requested: bool,
	pub(crate) frame_count: u64,
	pub(crate) render_target: ShadowRenderTarget,
	/// 구운 판. (프레임버퍼, 깊이 텍스처)
	pub(crate) cache_target: Option<(GlFramebuffer, GlTexture)>,
	/// 앞 프레임의 빛 행렬과 판의 꼴. (다르면 다시 굽는다)
	pub(crate) light_key: Option<Vec<f32>>,
	pub(crate) caster_record_list: Vec<ShadowCasterRecord>,
	/// 구운 판에 구운 것이 있는지.
	pub(crate) has_cache: bool,
	/// 판이 구운 판과 같은지. (움직이는 것을 덧그리지 않은 채)
	pub(crate) is_depth_current: bool,
}

impl ShadowCache {
	//==============================================================================
	/// 생성. (원본 createShadowCache, 기본 OnChange, 처음 그리기는 전부)
	//==============================================================================
	fn new(resolution: i32) -> ShadowCache {
		ShadowCache { resolution, origin_x: 0, is_region: false, update_mode: ShadowUpdateMode::OnChange, update_interval: 1, is_update_requested: true, frame_count: 0, render_target: ShadowRenderTarget::Live, cache_target: None, light_key: None, caster_record_list: Vec::new(), has_cache: false, is_depth_current: false }
	}

	//==============================================================================
	/// 갱신 방식 정하기. (원본 setUpdateMode, interval 은 1 보다 작으면 1, 정하면 다음 그리기에서 전부 다시 그린다)
	//==============================================================================
	fn set_update_mode(&mut self, update_mode: ShadowUpdateMode, update_interval: u32) {
		self.update_mode = update_mode;
		self.update_interval = update_interval.max(1);
		self.frame_count = 0;
		self.is_update_requested = true;
	}

	//==============================================================================
	/// 지우기. (원본 deleteShadowCache, 구운 판의 프레임버퍼와 텍스처)
	//==============================================================================
	fn delete(&mut self, gl: &crate::GlContext) {
		if let Some((framebuffer, depth_texture)) = self.cache_target.take() {
			unsafe {
				crate::core::glstatecache::delete_framebuffer(gl, framebuffer);
				crate::core::glstatecache::delete_texture(gl, depth_texture);
			}
		}
		self.caster_record_list.clear();
		self.light_key = None;
		self.has_cache = false;
		self.is_depth_current = false;
	}
}

//==============================================================================
/// 빛에서 본 깊이 판 짓기. (비교 거르기가 되는 깊이 비트 수로, 원본 createDepthTarget 의 depthBits 기본값)
/// - 깊이는 24 비트다. 24 비트를 비교 거르기(2x2 PCF)로 거르지 못하는 기기(애플 모바일 GPU 의 웹)에서는 16 비트로 짓는다. 거르지 않으면 그림자 가장자리가 텍셀 계단으로 각진다. (read_filterable_depth_bits)
///   해 그림자는 직교 깊이라 40 m 범위의 한 칸이 0.6 mm 이고, 점광과 스포트라이트는 치우침 0.0005 가 한 칸의 33 배라 16 비트로 넉넉하다.
//==============================================================================
pub(crate) fn create_depth_target(gl: &crate::GlContext, width: i32, height: i32) -> Result<(GlFramebuffer, GlTexture), String> {
	create_depth_target_with_bits(gl, width, height, crate::core::browsergraphiclimit::read_filterable_depth_bits(gl))
}

//==============================================================================
/// 깊이 비트 수를 골라 깊이 판 짓기. (하드웨어 비교 샘플링 sampler2DShadow 의 깊이 텍스처와 컬러 없는 프레임버퍼, 앞의 텍스처와 프레임버퍼 묶음은 돌린다)
/// - 깊이 텍스처를 묶은 채로 두면, 그 유닛을 읽는 프로그램이 이 프레임버퍼에 그릴 때 되먹임 고리로 INVALID_OPERATION 이 난다.
//==============================================================================
pub(crate) fn create_depth_target_with_bits(gl: &crate::GlContext, width: i32, height: i32, depth_bits: i32) -> Result<(GlFramebuffer, GlTexture), String> {
	let depth_format = if depth_bits == 16 { glow::DEPTH_COMPONENT16 } else { glow::DEPTH_COMPONENT24 };
	unsafe {
		let previous_texture = crate::graphics3d::read_texture_binding(gl);
		let previous_framebuffer = crate::graphics3d::read_framebuffer_binding(gl);
		let depth_texture = crate::core::glstatecache::create_texture(gl)?;
		crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(depth_texture));
		gl.tex_image_2d(glow::TEXTURE_2D, 0, depth_format as i32, width, height, 0, glow::DEPTH_COMPONENT, glow::UNSIGNED_INT, glow::PixelUnpackData::Slice(None));
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_COMPARE_MODE, glow::COMPARE_REF_TO_TEXTURE as i32);
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_COMPARE_FUNC, glow::LEQUAL as i32);
		let framebuffer = crate::core::glstatecache::create_framebuffer(gl)?;
		crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(framebuffer));
		gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::TEXTURE_2D, Some(depth_texture), 0);
		gl.draw_buffers(&[glow::NONE]);
		gl.read_buffer(glow::NONE);
		crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, previous_framebuffer);
		crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, previous_texture);
		Ok((framebuffer, depth_texture))
	}
}

//==============================================================================
/// 그림자 깊이 판 묶기. (원본 bindShadowTarget, 캐시의 render_target 대로 판이나 구운 판을 묶고 비우거나, 구운 판을 판에 옮긴다, 뷰포트는 판 전체, 해 그림자 판과 점광 판이 같이 쓴다)
/// - 가위 시험을 끈다. (2D 자르기 안의 바깥 패스에서 불려도 판 전체를 비우고 옮기고 그린다)
/// - 깊이 시험과 깊이 쓰기를 켠다.
/// - 칸을 나눈 판(is_region)은 그 칸만 가위로 잘라 비우고 가위 상자를 앞의 값으로 돌린다.
/// - 구운 판을 짓지 못하면(GL 오류) 판에 그리고 has_cache 를 끈다. (ToonDrawQueue 가 보고 전부를 판에 그린다)
//==============================================================================
fn bind_shadow_target(gl: &crate::GlContext, shadow_cache: &mut ShadowCache, framebuffer: GlFramebuffer) {
	let render_target = shadow_cache.render_target;
	let resolution = shadow_cache.resolution;
	let origin_x = shadow_cache.origin_x;
	shadow_cache.render_target = ShadowRenderTarget::Live;
	shadow_cache.is_depth_current = false;
	if render_target == ShadowRenderTarget::Cache && shadow_cache.cache_target.is_none() {
		shadow_cache.cache_target = create_depth_target(gl, resolution, resolution).ok();
		if shadow_cache.cache_target.is_none() {
			shadow_cache.has_cache = false;
		}
	}
	let cache_framebuffer = shadow_cache.cache_target.map(|(cache_framebuffer, _)| cache_framebuffer);
	unsafe {
		// 비우기와 깊이 옮기기는 가위 시험을 받는다.
		crate::core::glstatecache::disable(gl, glow::SCISSOR_TEST);
		if let (ShadowRenderTarget::Copy, Some(cache_framebuffer)) = (render_target, cache_framebuffer) {
			crate::core::glstatecache::bind_framebuffer(gl, glow::READ_FRAMEBUFFER, Some(cache_framebuffer));
			crate::core::glstatecache::bind_framebuffer(gl, glow::DRAW_FRAMEBUFFER, Some(framebuffer));
			gl.blit_framebuffer(0, 0, resolution, resolution, origin_x, 0, origin_x + resolution, resolution, glow::DEPTH_BUFFER_BIT, glow::NEAREST);
		}
		let (target_framebuffer, is_cache_drawn) = match (render_target, cache_framebuffer) {
			(ShadowRenderTarget::Cache, Some(cache_framebuffer)) => {
				(cache_framebuffer, true)
			}
			_ => {
				(framebuffer, false)
			}
		};
		crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(target_framebuffer));
		crate::core::glstatecache::viewport(gl, if is_cache_drawn { 0 } else { origin_x }, 0, resolution, resolution);
		crate::core::glstatecache::enable(gl, glow::DEPTH_TEST);
		crate::core::glstatecache::depth_mask(gl, true);
		if render_target != ShadowRenderTarget::Copy || cache_framebuffer.is_none() {
			if shadow_cache.is_region && !is_cache_drawn {
				// 칸 하나만 비운다. (옆 칸의 깊이는 그대로)
				let mut scissor_box = [0i32; 4];
				crate::core::glstatecache::get_parameter_i32_slice(gl, glow::SCISSOR_BOX, &mut scissor_box);
				crate::core::glstatecache::enable(gl, glow::SCISSOR_TEST);
				crate::core::glstatecache::scissor(gl, origin_x, 0, resolution, resolution);
				gl.clear(glow::DEPTH_BUFFER_BIT);
				crate::core::glstatecache::scissor(gl, scissor_box[0], scissor_box[1], scissor_box[2], scissor_box[3]);
				crate::core::glstatecache::disable(gl, glow::SCISSOR_TEST);
			}
			else {
				gl.clear(glow::DEPTH_BUFFER_BIT);
			}
		}
	}
}

//==============================================================================
/// 앞쪽, 위쪽, 자리로 보기 행렬 짓기. (오른쪽은 앞쪽 x 위쪽, 카메라는 앞쪽을 본다, 셰이더가 같은 바탕으로 칸 자리를 셈한다)
//==============================================================================
fn create_basis_view_matrix(position: [f64; 3], forward: [f64; 3], up: [f64; 3]) -> Matrix4 {
	let right = [forward[1] * up[2] - forward[2] * up[1], forward[2] * up[0] - forward[0] * up[2], forward[0] * up[1] - forward[1] * up[0]];
	let back = [-forward[0], -forward[1], -forward[2]];
	let dot = |axis: [f64; 3]| axis[0] * position[0] + axis[1] * position[1] + axis[2] * position[2];
	let mut matrix = Matrix4::create_identity();
	let elements = &mut matrix.elements;
	elements[0] = (right[0]) as f32;
	elements[4] = (right[1]) as f32;
	elements[8] = (right[2]) as f32;
	elements[12] = (-dot(right)) as f32;
	elements[1] = (up[0]) as f32;
	elements[5] = (up[1]) as f32;
	elements[9] = (up[2]) as f32;
	elements[13] = (-dot(up)) as f32;
	elements[2] = (back[0]) as f32;
	elements[6] = (back[1]) as f32;
	elements[10] = (back[2]) as f32;
	elements[14] = (-dot(back)) as f32;
	elements[3] = 0.0;
	elements[7] = 0.0;
	elements[11] = 0.0;
	elements[15] = 1.0;
	matrix
}

//==============================================================================
/// f64 로 든 광원 행렬의 바탕. (투영, 보기의 돌림, f64 이동, 초점, 원본 createLightBasis 의 결과)
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub(crate) struct LightBasis {
	/// 광원 투영.
	pub(crate) projection_matrix: Matrix4,
	/// 보기의 돌림 3x3. (열 차례, f32 보기 행렬의 칸 그대로)
	pub(crate) rotation: [f32; 9],
	/// 보기의 이동. (f64, x 와 y 는 텍셀 크기로 맞춘 것)
	pub(crate) translation: [f64; 3],
	/// 초점. (f64)
	pub(crate) focus_position: [f64; 3],
}

//==============================================================================
/// 해 그림자 칸 하나를 받는 쪽이 읽을 빛. (원본 #receivedLight, 깊이를 마지막으로 그린 때의 행렬과 바탕, 판을 지은 뒤 그린 적이 없으면 지금 것)
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub(crate) struct ReceivedLight {
	pub(crate) light_view_projection_matrix: Matrix4,
	pub(crate) light_basis: LightBasis,
	/// 판을 지은 뒤 이 칸에 깊이를 그린 적이 있는지.
	is_drawn: bool,
}

impl ReceivedLight {
	//==============================================================================
	/// 행렬과 바탕 쓰기. (원본 writeReceivedLight, 받는 렌더러가 읽는 값이 하나라도 바뀌었으면 true)
	//==============================================================================
	fn write(&mut self, light_view_projection_matrix: &Matrix4, light_basis: &LightBasis) -> bool {
		let is_same = self.light_view_projection_matrix.elements == light_view_projection_matrix.elements
			&& self.light_basis.translation == light_basis.translation
			&& self.light_basis.rotation == light_basis.rotation
			&& self.light_basis.projection_matrix.elements == light_basis.projection_matrix.elements;
		self.light_view_projection_matrix = *light_view_projection_matrix;
		self.light_basis = *light_basis;
		!is_same
	}
}

//==============================================================================
/// 해 그림자 판을 받는 쪽이 읽는 값. (Rc<RefCell> 로 판을 받은 장면 빛과 렌더러가 나눠 든다, 원본은 받은 ShadowMap 객체에서 읽는다)
/// - version 이 앞서 읽은 것과 다르면 다시 읽는다. 깊이 텍스처와 칸 자리는 ShadowTarget 에 있고, 그것이 바뀌어도 version 이 오른다.
//==============================================================================
#[derive(Clone, Debug)]
pub(crate) struct ReceivedShadowValues {
	/// 값이 바뀔 때마다 오르는 번호.
	pub(crate) version: u64,
	/// 장면 칸의 빛.
	pub(crate) light: ReceivedLight,
	/// 캐릭터 칸의 빛. (칸이 있는지는 ShadowTarget 의 character_resolution)
	pub(crate) character_light: ReceivedLight,
	/// 깊이 치우침. (그림자 텍셀 단위)
	pub(crate) depth_bias: f64,
	/// 노멀 치우침. (그림자 텍셀 단위)
	pub(crate) normal_bias: f64,
	/// PCSS 빛 각반지름. (라디안)
	pub(crate) light_angular_radius: f64,
}

//==============================================================================
/// 그림자 아틀라스를 받는 쪽이 읽는 값. (Rc<RefCell> 로 아틀라스를 받은 장면 빛과 렌더러가 나눠 든다, 원본 #receivedLayout)
/// - 빛과 칸 나눔은 깊이를 마지막으로 그린 때의 것이고, 판을 지은 뒤 그린 적이 없으면 지금 것이다.
//==============================================================================
#[derive(Clone, Debug)]
pub(crate) struct ReceivedAtlasValues {
	/// 값이 바뀔 때마다 오르는 번호. (깊이 텍스처가 바뀌어도 오른다)
	pub(crate) version: u64,
	pub(crate) light_list: Vec<ShadowAtlasLight>,
	pub(crate) grid_size: i32,
	/// 칸 한 변. (픽셀)
	pub(crate) tile_size: i32,
	/// 판을 지은 뒤 깊이를 그린 적이 있는지.
	is_drawn: bool,
}

//==============================================================================
/// 광원 행렬의 바탕 짓기. (투영, 보기의 돌림, f64 이동, 초점)
/// - 보기의 돌림은 f32 보기 행렬의 칸 그대로다. 이동은 눈의 f64 자리와 그 돌림으로 다시 셈하고 x, y 를 텍셀 크기로 맞춘다. (update_light_matrix 의 텍셀 스냅과 같은 셈)
/// - eye 가 None 이면 보기 행렬의 f32 이동을 그대로 쓴다. (update_light_matrix 전)
///
/// # 인자
/// - `projection_matrix`: 광원 투영.
/// - `view_matrix`: 광원 보기. (텍셀 맞춤을 한 것)
/// - `eye`: (눈의 f64 자리, 텍셀 하나의 월드 크기) 나 None.
/// - `focus_position`: 초점.
///
/// # 돌려줌
/// 광원 행렬의 바탕.
//==============================================================================
fn create_light_basis(projection_matrix: &Matrix4, view_matrix: &Matrix4, eye: Option<(Vector3, f64)>, focus_position: [f64; 3]) -> LightBasis {
	let view_elements = &view_matrix.elements;
	let rotation = [view_elements[0], view_elements[1], view_elements[2], view_elements[4], view_elements[5], view_elements[6], view_elements[8], view_elements[9], view_elements[10]];
	let mut translation = [view_elements[12] as f64, view_elements[13] as f64, view_elements[14] as f64];
	if let Some((position, units_per_texel)) = eye {
		let element = |index: usize| rotation[index] as f64;
		let translation_x = -(element(0) * position.x + element(3) * position.y + element(6) * position.z);
		let translation_y = -(element(1) * position.x + element(4) * position.y + element(7) * position.z);
		let translation_z = -(element(2) * position.x + element(5) * position.y + element(8) * position.z);
		translation = [round_half_up(translation_x / units_per_texel) * units_per_texel, round_half_up(translation_y / units_per_texel) * units_per_texel, translation_z];
	}
	LightBasis { projection_matrix: *projection_matrix, rotation, translation, focus_position }
}

//==============================================================================
/// 광원 바탕으로 카메라 상대 뷰 투영 행렬 짓기. (투영 x [돌림 | 이동 + 돌림 x 원점], f64 로 셈하고 f32 행렬에 담는다, 원본 createRelativeLightViewProjectionMatrix)
///
/// # 인자
/// - `light_basis`: create_light_basis 의 결과.
/// - `render_origin`: 원점으로 삼을 월드 자리.
///
/// # 돌려줌
/// 새 행렬.
//==============================================================================
pub(crate) fn create_relative_light_view_projection_matrix(light_basis: &LightBasis, render_origin: [f64; 3]) -> Matrix4 {
	let rotation = light_basis.rotation;
	let translation = light_basis.translation;
	let element = |index: usize| rotation[index] as f64;
	let mut view_matrix = Matrix4::create_identity();
	let view_elements = &mut view_matrix.elements;
	view_elements[0] = rotation[0];
	view_elements[1] = rotation[1];
	view_elements[2] = rotation[2];
	view_elements[4] = rotation[3];
	view_elements[5] = rotation[4];
	view_elements[6] = rotation[5];
	view_elements[8] = rotation[6];
	view_elements[9] = rotation[7];
	view_elements[10] = rotation[8];
	view_elements[12] = (translation[0] + (element(0) * render_origin[0] + element(3) * render_origin[1] + element(6) * render_origin[2])) as f32;
	view_elements[13] = (translation[1] + (element(1) * render_origin[0] + element(4) * render_origin[1] + element(7) * render_origin[2])) as f32;
	view_elements[14] = (translation[2] + (element(2) * render_origin[0] + element(5) * render_origin[1] + element(8) * render_origin[2])) as f32;
	let mut view_projection_matrix = light_basis.projection_matrix;
	view_projection_matrix.multiply(&view_matrix);
	view_projection_matrix
}

//==============================================================================
/// 아틀라스의 두 빛이 같은 깊이를 그리는지. (원본 isSameAtlasLightView, 자리, 보는 쪽, 위쪽, 반각, 가깝고 먼 거리, 빛 목록에서의 차례와 칸 번호는 보지 않는다)
//==============================================================================
fn is_same_atlas_light_view(first: &ShadowAtlasLight, second: &ShadowAtlasLight) -> bool {
	first.tangent == second.tangent && first.near == second.near && first.far == second.far && first.position == second.position && first.forward == second.forward && first.up == second.up
}

//==============================================================================
/// 3 수 벡터 길이를 1 로. (길이 0 이면 아래쪽)
//==============================================================================
fn normalize_direction(direction: [f64; 3]) -> [f64; 3] {
	let length = (direction[0] * direction[0] + direction[1] * direction[1] + direction[2] * direction[2]).sqrt();
	if length <= 0.0 {
		return [0.0, -1.0, 0.0];
	}
	[direction[0] / length, direction[1] / length, direction[2] / length]
}

//==============================================================================
/// 해 그림자 칸의 광원 행렬과 바탕 짓기. (원본 createDirectionalLightMatrix, 초점을 가운데에 둔 직교 투영과 텍셀 맞춤, 장면 칸과 캐릭터 칸이 같은 셈)
/// - eye_distance 는 광원 눈이 초점에서 빛 반대쪽으로 떨어진 거리, resolution 은 칸 한 변의 텍셀 수다.
//==============================================================================
fn create_directional_light_matrix(focus_position: Vector3, light_direction: Vector3, eye_distance: f64, extent: f64, near_distance: f64, far_distance: f64, resolution: i32) -> (Matrix4, LightBasis) {
	let normalized_direction = light_direction.normalize();
	let up_direction = read_light_up_direction(normalized_direction);
	let eye_offset = normalized_direction.multiply_scalar(-eye_distance);
	let eye_position = focus_position.add(eye_offset);
	let mut view_matrix = Matrix4::create_look_at(eye_position, focus_position, up_direction);

	// 텍셀 스냅. (광원 공간 이동 성분을 텍셀 크기로 양자화, 떨림 방지)
	let world_units_per_texel = (extent * 2.0) / resolution as f64;
	let view_elements = &mut view_matrix.elements;
	view_elements[12] = (round_half_up(view_elements[12] as f64 / world_units_per_texel) * world_units_per_texel) as f32;
	view_elements[13] = (round_half_up(view_elements[13] as f64 / world_units_per_texel) * world_units_per_texel) as f32;

	let orthographic_matrix = Matrix4::create_orthographic(-extent, extent, -extent, extent, near_distance, far_distance);
	let mut light_view_projection_matrix = orthographic_matrix;
	light_view_projection_matrix.multiply(&view_matrix);
	(light_view_projection_matrix, create_light_basis(&orthographic_matrix, &view_matrix, Some((eye_position, world_units_per_texel)), [focus_position.x, focus_position.y, focus_position.z]))
}

//==============================================================================
/// 캐릭터 그림자 칸이 덮을 구. (ShadowMap::fit_character_light_matrix 의 목록 하나, 캐릭터 하나의 가운데와 반지름)
///
/// # 예제
/// ```rust
/// use vanilla::CharacterShadowBounds;
///
/// let bounds = CharacterShadowBounds { center: [0.0, 0.9, 0.0], radius: 1.0 };
/// assert_eq!(bounds.radius, 1.0);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CharacterShadowBounds {
	/// 가운데. ([x, y, z], 월드)
	pub center: [f64; 3],
	/// 반지름. (월드 단위)
	pub radius: f64,
}

//==============================================================================
/// 구 여럿을 덮는 구 하나. (원본 readEnclosingSphere, 모두를 덮는 상자의 가운데에서 가장 먼 구의 끝까지, 구가 둘 이상이면 반지름을 두 배마다 여덟 걸음으로 올려 캐릭터가 움직여도 텍셀 크기가 떨리지 않게)
//==============================================================================
fn read_enclosing_sphere(bounds_list: &[CharacterShadowBounds]) -> CharacterShadowBounds {
	let mut minimum = [f64::INFINITY; 3];
	let mut maximum = [f64::NEG_INFINITY; 3];
	for bounds in bounds_list {
		for axis in 0..3 {
			minimum[axis] = minimum[axis].min(bounds.center[axis] - bounds.radius);
			maximum[axis] = maximum[axis].max(bounds.center[axis] + bounds.radius);
		}
	}
	let center = [(minimum[0] + maximum[0]) * 0.5, (minimum[1] + maximum[1]) * 0.5, (minimum[2] + maximum[2]) * 0.5];
	let mut radius = 0.0f64;
	for bounds in bounds_list {
		let offset_x = bounds.center[0] - center[0];
		let offset_y = bounds.center[1] - center[1];
		let offset_z = bounds.center[2] - center[2];
		radius = radius.max((offset_x * offset_x + offset_y * offset_y + offset_z * offset_z).sqrt() + bounds.radius);
	}
	radius = radius.max(0.001);
	if bounds_list.len() > 1 {
		let mut octave = 0.001;
		while octave * 2.0 <= radius {
			octave *= 2.0;
		}
		let step = octave / 8.0;
		radius = (radius / step).ceil() * step;
	}
	CharacterShadowBounds { center, radius }
}

//==============================================================================
/// 섀도우 맵.
/// - 깊이 텍스처는 정사각형 DEPTH_COMPONENT24(24 비트를 비교 거르기로 거르지 못하는 기기의 웹은 DEPTH_COMPONENT16)이고 비교 모드(LEQUAL)라 셰이더에서 sampler2DShadow 로 읽는다.
/// - 캐릭터 그림자 칸(set_character_shadow_enabled, 처음 꺼짐): 캐릭터만 담는 촘촘한 칸을 장면 칸 오른쪽에 붙인다. 장면 전체를 덮는 칸은 텍셀 하나가 커서 캐릭터의 그림자가 계단지는데, 캐릭터 둘레만 덮는 칸은 같은 해상도로 훨씬 촘촘하다.
///   언리얼 프리미티브의 cast_inset_shadow (<https://dev.epicgames.com/documentation/en-us/unreal-engine/python-api/class/PrimitiveComponent>, 물체마다의 그림자로 해상도를 올린다) 와 같은 자리의 기능이다. 깊이 텍스처 하나에 같이 두어 받는 셰이더의 샘플러가 늘지 않는다.
///   칸마다 빛 행렬(update_light_matrix, update_character_light_matrix 나 fit_character_light_matrix)과 드리우개, 구운 판이 따로라 한 칸이 바뀌어도 다른 칸은 다시 그리지 않는다. (갱신 방식은 같이 쓴다)
///   드리우기는 그리기 꼴 casts_character_shadow, 받기는 receives_character_shadow 다. (DrawQueue3D::draw_shadows 가 두 칸을 그린다, 줄 없이는 ToonRenderer::begin_character_shadow_pass)
///   칸 크기는 품질 항목 CharacterShadowResolution 을 따른다. (낮음과 보통은 0 이라 칸이 없다, set_character_resolution 으로 정하면 그 값)
///   칸을 켠 판은 ToonRenderer 로 그리는 툰과 LitMaterial, SkinnedModelRenderer 와 HumanSkinRenderer 가 set_shadow(이 객체)로 받는다. 깊이 텍스처를 직접 넘기는 SkinnedModelRenderer::set_shadow_map 은 텍스처 전체를 한 칸으로 읽으므로 칸을 켜지 않은 판에만 쓴다.
/// - 받는 쪽 따라가기: set_shadow 는 한 번만 걸면 된다. 판의 값(빛 행렬, 치우침, 빛 각반지름, 해상도, 캐릭터 칸)을 바꾸면 받는 렌더러가 다음 프레임을 시작할 때 따라간다.
///   빛 행렬은 깊이를 마지막으로 그린 때(begin_render, begin_character_render)의 것으로 읽는다. 빛을 옮기고 깊이를 다시 그리지 않은 프레임(ShadowUpdateMode::Interval 의 사이 프레임 같은)에도 깊이 판과 읽는 자리가 어긋나지 않는다.
///   판을 지은 뒤(해상도를 바꾼 뒤도) 깊이를 그린 적이 없으면 지금 빛 행렬로 읽는다.
///
/// # 예제
/// 한 프레임의 그림자 깊이 패스를 그리고 본 패스 렌더러에 섀도우 맵 넘기기
/// ```rust,no_run
/// use vanilla::graphics3d::shadowmap::DEFAULT_SHADOWMAP_RESOLUTION;
/// use vanilla::{Matrix4, ShadowMap, SkinnedModel, SkinnedModelRenderer, Vector3};
///
/// fn create_shadow_map(gl: &vanilla::GlContext) -> Result<ShadowMap, String> {
/// 	ShadowMap::new(gl, DEFAULT_SHADOWMAP_RESOLUTION)
/// }
///
/// fn render_shadow_pass(gl: &vanilla::GlContext, shadow_map: &mut ShadowMap, skinned_model_renderer: &mut SkinnedModelRenderer, skinned_model: &mut SkinnedModel) {
/// 	let light_direction = Vector3::create(-0.5, -0.8, -0.35);
/// 	shadow_map.update_light_matrix(Vector3::zero(), light_direction, 4.0, 0.5, 30.0);
/// 	let light_view_projection_elements = *shadow_map.get_light_view_projection_matrix().get_elements();
/// 	let model_matrix = Matrix4::create_identity();
/// 	shadow_map.begin_render(gl);
/// 	skinned_model_renderer.draw_depth(gl, skinned_model, &light_view_projection_elements, model_matrix.get_elements());
/// 	let texel_size = 1.0 / shadow_map.get_resolution() as f64;
/// 	skinned_model_renderer.set_shadow_map(Some(shadow_map.get_depth_texture()), Some(&light_view_projection_elements), texel_size);
/// }
/// ```
//==============================================================================
pub struct ShadowMap {
	/// 판. (프레임버퍼, 깊이 텍스처, 해상도, 받은 ToonRenderer 와 나눠 든다)
	target: Rc<Cell<ShadowTarget>>,
	light_view_projection_matrix: Matrix4,
	/// f64 로 든 광원 행렬의 바탕. (원본 #lightBasis, 카메라 상대 렌더링)
	light_basis: LightBasis,
	/// 받는 쪽이 읽는 값. (두 칸의 빛, 치우침, 빛 각반지름, 받은 장면 빛과 렌더러와 나눠 든다)
	received: Rc<RefCell<ReceivedShadowValues>>,
	/// 초점을 끊어 옮기는 월드 칸. (원본 focusStep, 0 이면 끊지 않고 텍셀 맞춤만)
	focus_step: f64,
	/// 갱신 방식과 구운 판. (원본 createShadowCache)
	shadow_cache: RefCell<ShadowCache>,
	/// 해상도가 품질 항목 ShadowResolution 을 따르는지. (new_from_quality 로 지으면 따름, set_resolution 을 부르면 끈다)
	is_resolution_quality_following: Cell<bool>,
	/// 마지막으로 건 품질 설정의 바뀜 차례 번호. (None 이면 다음에 건다)
	applied_quality_change_serial: Cell<Option<u64>>,
	/// 캐릭터 칸을 쓸지. (처음 거짓)
	is_character_shadow_enabled: Cell<bool>,
	/// 바라는 캐릭터 칸 한 변. (0 이면 칸 없음)
	character_requested_resolution: Cell<i32>,
	/// 캐릭터 칸이 품질 항목 CharacterShadowResolution 을 따르는지. (처음 참, set_character_resolution 을 부르면 끈다)
	is_character_resolution_quality_following: Cell<bool>,
	/// 캐릭터 칸에 마지막으로 건 품질 설정의 바뀜 차례 번호. (None 이면 다음에 건다)
	applied_character_quality_change_serial: Cell<Option<u64>>,
	/// 캐릭터 칸의 갱신 방식과 구운 판.
	character_shadow_cache: RefCell<ShadowCache>,
	/// 캐릭터 칸의 빛 행렬.
	character_light_view_projection_matrix: Matrix4,
	/// f64 로 든 캐릭터 칸 빛 행렬의 바탕.
	character_light_basis: LightBasis,
}

impl ShadowMap {
	//==============================================================================
	/// 생성. (깊이 텍스처 + 컬러 없는 프레임버퍼, 앞의 텍스처와 프레임버퍼 묶음은 돌린다)
	/// - 광원 행렬은 단위 행렬로 시작한다. (update_light_matrix 로 채운다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트. (Graphic::get_gl 로 꺼낸다)
	/// - `resolution`: 깊이 텍스처 한 변의 텍셀 수. (정사각형, 원본 기본값은 DEFAULT_SHADOWMAP_RESOLUTION = 2048)
	///
	/// # 돌려줌
	/// 새 섀도우 맵. 텍스처나 프레임버퍼를 못 만들면 Err(GL 의 오류 글).
	//==============================================================================
	pub fn new(gl: &crate::GlContext, resolution: i32) -> Result<ShadowMap, String> {
		let (framebuffer, depth_texture) = create_depth_target(gl, resolution, resolution)?;
		let identity_matrix = Matrix4::create_identity();
		let light_basis = create_light_basis(&identity_matrix, &identity_matrix, None, [0.0; 3]);
		let received_light = ReceivedLight { light_view_projection_matrix: identity_matrix, light_basis, is_drawn: false };
		let received = ReceivedShadowValues { version: 0, light: received_light, character_light: received_light, depth_bias: DEFAULT_SHADOW_DEPTH_BIAS, normal_bias: DEFAULT_SHADOW_NORMAL_BIAS, light_angular_radius: DEFAULT_SHADOW_LIGHT_ANGULAR_RADIUS };
		Ok(ShadowMap { target: Rc::new(Cell::new(ShadowTarget { framebuffer, depth_texture, resolution, grid_size: 1, tile_size: resolution, character_resolution: 0 })), light_view_projection_matrix: identity_matrix, light_basis, received: Rc::new(RefCell::new(received)), focus_step: 0.0, shadow_cache: RefCell::new(ShadowCache::new(resolution)), is_resolution_quality_following: Cell::new(false), applied_quality_change_serial: Cell::new(None), is_character_shadow_enabled: Cell::new(false), character_requested_resolution: Cell::new(DEFAULT_CHARACTER_SHADOW_RESOLUTION), is_character_resolution_quality_following: Cell::new(true), applied_character_quality_change_serial: Cell::new(None), character_shadow_cache: RefCell::new(ShadowCache::new(0)), character_light_view_projection_matrix: identity_matrix, character_light_basis: light_basis })
	}

	//==============================================================================
	/// 품질 항목을 따르는 생성. (원본 new ShadowMap(gl) 처럼 해상도를 주지 않은 것, 러스트는 기본값 인자가 없어 따로 둔다)
	/// - 해상도는 품질 항목 ShadowResolution(기기 MAX_TEXTURE_SIZE 로 줄인 값)이고, begin_render 가 품질 단계가 바뀐 다음 프레임에 다시 짓는다.
	/// - 엔진이 없으면 DEFAULT_SHADOWMAP_RESOLUTION(2048)으로 짓고 따르지 않는다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	///
	/// # 돌려줌
	/// 새 섀도우 맵. 텍스처나 프레임버퍼를 못 만들면 Err(GL 의 오류 글).
	///
	/// # 예제
	/// 품질 단계를 따르는 해 그림자 맵
	/// ```rust,no_run
	/// use vanilla::{QualityItem, ShadowMap};
	///
	/// fn create_shadow_map(gl: &vanilla::GlContext) -> Result<ShadowMap, String> {
	/// 	let shadow_map = ShadowMap::new_from_quality(gl)?;
	/// 	println!("{} {}", shadow_map.get_resolution(), shadow_map.is_quality_following(QualityItem::ShadowResolution));
	/// 	Ok(shadow_map)
	/// }
	/// ```
	//==============================================================================
	pub fn new_from_quality(gl: &crate::GlContext) -> Result<ShadowMap, String> {
		let quality_snapshot = crate::core::engine::read_global_quality_snapshot();
		let resolution = match &quality_snapshot {
			Some((_, quality_values)) => {
				read_limited_shadow_resolution(gl, quality_values.shadow_resolution)
			}
			None => {
				DEFAULT_SHADOWMAP_RESOLUTION
			}
		};
		let shadow_map = ShadowMap::new(gl, resolution)?;
		shadow_map.is_resolution_quality_following.set(true);
		shadow_map.applied_quality_change_serial.set(quality_snapshot.map(|(change_serial, _)| change_serial));
		Ok(shadow_map)
	}

	//==============================================================================
	/// 광원 행렬 갱신. (초점 주변을 덮는 직교 투영, 텍셀 스냅, 빛이 거의 바로 위나 아래로 나아가면 위쪽을 z 축으로)
	/// - light_direction 은 빛이 나아가는 방향, extent 는 초점 기준 절반 커버 범위다.
	/// - 광원 눈은 초점에서 빛 반대쪽으로 (near_distance + far_distance) / 2 만큼 떨어지고, 위쪽은 Vector3::up() 이다.
	///   빛 방향의 y 성분 절댓값이 0.99 를 넘으면(거의 바로 위나 아래로) 위쪽을 z 축(0, 0, 1)으로 바꾼다.
	/// - 이 판을 받는 렌더러(ToonRenderer::set_shadow, SkinnedModelRenderer::set_shadow, LightEnvironment::set_shadow_map)는 다시 걸지 않아도 된다. 이 행렬로 깊이를 그린 다음 프레임부터 스스로 따라간다.
	/// - 깊이를 그리기(DrawQueue3D::draw_shadows, ToonRenderer::begin_shadow_pass, begin_render) 전에 부른다.
	///
	/// # 인자
	/// - `focus_position`: 그림자를 덮을 가운데. (월드, [x, y, z] 배열이면 `into()` 로 넘긴다)
	/// - `light_direction`: 빛이 나아가는 방향. (월드, 길이는 상관없다, 안에서 정규화, LightEnvironment::get_sun_direction 의 배열은 `into()` 로 넘긴다)
	/// - `extent`: 초점에서 가로와 세로로 덮는 절반 범위. (월드 단위, 직교 상자는 -extent ~ extent)
	/// - `near_distance`: 광원 직교 투영의 가까운 거리. (월드 단위)
	/// - `far_distance`: 광원 직교 투영의 먼 거리. (월드 단위)
	///
	/// # 예제
	/// 해가 비스듬히 비출 때 원점 둘레 반지름 4 를 덮기
	/// ```rust,no_run
	/// use vanilla::{ShadowMap, Vector3};
	///
	/// fn aim_sun(shadow_map: &mut ShadowMap) {
	/// 	let sun_direction = Vector3::create(0.5, 0.8, 0.35).normalize();
	/// 	let light_travel_direction = sun_direction.multiply_scalar(-1.0);
	/// 	shadow_map.update_light_matrix(Vector3::zero(), light_travel_direction, 4.0, 0.5, 30.0);
	/// }
	/// ```
	//==============================================================================
	pub fn update_light_matrix(&mut self, focus_position: Vector3, light_direction: Vector3, extent: f64, near_distance: f64, far_distance: f64) {
		// 초점 끊어 옮기기. (focus_step > 0 일 때만, 초점을 월드 칸의 배수로 옮겨 칸 안에서는 행렬을 그대로 둔다. 어긋남은 축마다 칸의 절반이라 빛 공간으로는 칸의 0.87 배 안, 덮는 너비와 깊이에 칸만큼 여유)
		// 광원 눈의 거리는 넓히기 전의 가깝고 먼 거리로 셈한다. (원본과 같은 차례, 눈은 끊은 초점에서 늘 받은 거리만큼, 깊이 판은 넓힌 만큼 앞뒤로)
		let eye_distance = (near_distance + far_distance) * 0.5;
		let focus_step = self.focus_step;
		let mut focus_position = focus_position;
		let mut extent = extent;
		let mut near_distance = near_distance;
		let mut far_distance = far_distance;
		if focus_step > 0.0 {
			focus_position = Vector3::create(
				round_half_up(focus_position.x / focus_step) * focus_step,
				round_half_up(focus_position.y / focus_step) * focus_step,
				round_half_up(focus_position.z / focus_step) * focus_step,
			);
			extent += focus_step;
			far_distance += focus_step;
			near_distance = (near_distance - focus_step).max(near_distance * 0.1);
		}
		(self.light_view_projection_matrix, self.light_basis) = create_directional_light_matrix(focus_position, light_direction, eye_distance, extent, near_distance, far_distance, self.target.get().resolution);
		self.follow_received_lights();
	}

	//==============================================================================
	/// 캐릭터 칸의 광원 행렬 갱신. (update_light_matrix 와 같은 셈을 캐릭터 칸의 텍셀 크기로, 초점 끊어 옮기기 set_focus_step 은 걸지 않는다)
	/// - 빛 방향은 장면 칸과 달라도 된다. (얼굴에 그림자가 예쁘게 지게 카메라를 따라 돌린 빛으로 드리우는 연출)
	/// - 캐릭터 둘레에 저절로 맞추려면 fit_character_light_matrix 를 쓴다.
	///
	/// # 인자
	/// - `focus_position`: 덮을 가운데. (월드, 캐릭터의 가운데, [x, y, z] 배열이면 `into()` 로 넘긴다)
	/// - `light_direction`: 빛이 나아가는 방향. (월드, [x, y, z] 배열이면 `into()` 로 넘긴다)
	/// - `extent`: 초점에서 가로와 세로로 덮는 절반 범위. (작을수록 텍셀이 촘촘하다)
	/// - `near_distance`: 광원 직교 투영의 가까운 거리. (월드 단위)
	/// - `far_distance`: 광원 직교 투영의 먼 거리. (월드 단위, 광원 눈은 초점에서 빛 반대쪽으로 (near_distance + far_distance) / 2 만큼 떨어진다)
	///
	/// # 예제
	/// 장면은 40 미터, 캐릭터는 1.2 미터 둘레를 덮기
	/// ```rust,no_run
	/// use vanilla::{ShadowMap, Vector3};
	///
	/// fn aim_sun(gl: &vanilla::GlContext) -> Result<ShadowMap, String> {
	/// 	let mut shadow_map = ShadowMap::new(gl, 2048)?;
	/// 	shadow_map.set_character_shadow_enabled(gl, true);
	/// 	shadow_map.set_character_resolution(gl, 1024);
	/// 	let sun_direction = Vector3::create(-0.4, -1.0, -0.3);
	/// 	shadow_map.update_light_matrix(Vector3::zero(), sun_direction, 40.0, 0.5, 200.0);
	/// 	shadow_map.update_character_light_matrix(Vector3::create(2.0, 0.9, 1.0), sun_direction, 1.2, 0.1, 20.0);
	/// 	println!("{:?}", shadow_map.get_character_focus_position());
	/// 	Ok(shadow_map)
	/// }
	/// ```
	//==============================================================================
	pub fn update_character_light_matrix(&mut self, focus_position: Vector3, light_direction: Vector3, extent: f64, near_distance: f64, far_distance: f64) {
		let character_resolution = self.target.get().character_resolution;
		let resolution = if character_resolution > 0 { character_resolution } else { DEFAULT_CHARACTER_SHADOW_RESOLUTION };
		(self.character_light_view_projection_matrix, self.character_light_basis) = create_directional_light_matrix(focus_position, light_direction, (near_distance + far_distance) * 0.5, extent, near_distance, far_distance, resolution);
		self.follow_received_lights();
	}

	//==============================================================================
	/// 캐릭터 칸을 캐릭터 둘레에 맞추기. (주어진 구들을 모두 덮는 둘레와 앞뒤 깊이로 update_character_light_matrix 를 부른다, 프레임마다 캐릭터 자리로 부른다)
	/// - 구 하나는 캐릭터 하나의 가운데와 반지름이다. (키 1.8 이면 허리 자리와 1 쯤) 칸에 드리울 것(casts_character_shadow)을 모두 덮게 준다. 밖으로 나간 몫은 그림자가 잘린다.
	/// - 여럿을 주면 모두를 덮는다. 멀리 떨어질수록 텍셀이 커지니 주인공처럼 크게 보이는 것만 준다.
	/// - 깊이는 덮는 너비의 8 배씩 앞뒤로 둔다. 그보다 멀리 떨어진 받는 면(아주 높이 뛴 캐릭터 아래의 땅)은 이 칸의 그림자를 받지 않는다.
	/// - 이 판을 받는 렌더러는 다시 걸지 않아도 된다. 옮긴 칸에 깊이를 그린 다음 프레임부터 스스로 따라간다. (update_light_matrix 와 같다)
	///
	/// # 인자
	/// - `bounds_list`: 덮을 구 목록. (비었으면 아무것도 하지 않는다)
	/// - `light_direction`: 빛이 나아가는 방향. (월드, [x, y, z] 배열이면 `into()` 로 넘긴다)
	/// - `margin`: 반지름에 더할 여유의 비율. (0 이상, 원본 기본값 인자는 0.1)
	///
	/// # 예제
	/// 주인공과 상대를 같이 덮기
	/// ```rust,no_run
	/// use vanilla::{CharacterShadowBounds, ShadowMap, Vector3};
	///
	/// fn follow_characters(shadow_map: &mut ShadowMap) {
	/// 	let hero = CharacterShadowBounds { center: [0.0, 0.9, 0.0], radius: 1.0 };
	/// 	let rival = CharacterShadowBounds { center: [1.5, 0.9, 0.4], radius: 1.0 };
	/// 	shadow_map.fit_character_light_matrix(&[hero, rival], Vector3::create(-0.4, -1.0, -0.3), 0.1);
	/// 	let clip_point = shadow_map.get_character_light_view_projection_matrix().transform_point(0.0, 0.9, 0.0);
	/// 	assert!(clip_point.x.abs() < 1.0 && clip_point.y.abs() < 1.0);
	/// }
	/// ```
	//==============================================================================
	pub fn fit_character_light_matrix(&mut self, bounds_list: &[CharacterShadowBounds], light_direction: Vector3, margin: f64) {
		if bounds_list.is_empty() {
			return;
		}
		let sphere = read_enclosing_sphere(bounds_list);
		let extent = sphere.radius * (1.0 + margin.max(0.0));
		let near_distance = extent * 0.1;
		self.update_character_light_matrix(Vector3::create(sphere.center[0], sphere.center[1], sphere.center[2]), light_direction, extent, near_distance, near_distance + extent * 2.0 * CHARACTER_SHADOW_DEPTH_SCALE);
	}

	//==============================================================================
	/// 캐릭터 칸의 광원 뷰 투영 행렬 반환.
	///
	/// # 돌려줌
	/// 캐릭터 칸의 광원 뷰 투영 행렬. (update_character_light_matrix 전에는 단위 행렬, 칸 안을 -1 ~ 1 로 잰다)
	//==============================================================================
	pub fn get_character_light_view_projection_matrix(&self) -> &Matrix4 {
		&self.character_light_view_projection_matrix
	}

	//==============================================================================
	/// 캐릭터 칸의 카메라 상대 광원 뷰 투영 행렬 반환. (get_relative_light_view_projection_matrix 와 같은 꼴)
	///
	/// # 인자
	/// - `render_origin`: 원점으로 삼을 월드 자리. ([x, y, z], f64)
	///
	/// # 돌려줌
	/// 카메라 상대 행렬. (새 행렬)
	//==============================================================================
	pub fn get_relative_character_light_view_projection_matrix(&self, render_origin: [f64; 3]) -> Matrix4 {
		create_relative_light_view_projection_matrix(&self.character_light_basis, render_origin)
	}

	//==============================================================================
	/// 캐릭터 칸의 초점 자리 반환. (마지막 update_character_light_matrix 의 초점, f64)
	///
	/// # 돌려줌
	/// [x, y, z].
	//==============================================================================
	pub fn get_character_focus_position(&self) -> [f64; 3] {
		self.character_light_basis.focus_position
	}

	//==============================================================================
	/// f64 로 든 캐릭터 칸 광원 행렬의 바탕 반환. (DrawQueue3D 가 빛 열쇠를 지을 때 읽는다)
	//==============================================================================
	pub(crate) fn get_character_light_basis(&self) -> &LightBasis {
		&self.character_light_basis
	}

	//==============================================================================
	/// 초점 자리 반환. (마지막 update_light_matrix 의 초점, 칸으로 끊어 옮겼으면 옮긴 자리, f64)
	///
	/// # 돌려줌
	/// [x, y, z]. (update_light_matrix 전에는 원점)
	//==============================================================================
	pub fn get_focus_position(&self) -> [f64; 3] {
		self.light_basis.focus_position
	}

	//==============================================================================
	/// 카메라 상대 광원 뷰 투영 행렬 반환. (월드 자리에서 render_origin 을 뺀 점을 받는다, f64 로 셈한다)
	/// - 광원 보기의 이동(텍셀 맞춤을 한 것)을 f64 로 들고 render_origin 만큼 옮긴 뒤 f32 행렬로 짓는다.
	///   원점에서 먼 장면에서도 get_light_view_projection_matrix 처럼 이동 칸이 f32 걸음으로 끊기지 않는다. (ToonRenderer 의 카메라 상대 렌더링)
	///
	/// # 인자
	/// - `render_origin`: 원점으로 삼을 월드 자리. (f64)
	///
	/// # 돌려줌
	/// 카메라 상대 광원 뷰 투영 행렬.
	///
	/// # 예제
	/// 원점에서 백만 떨어진 초점의 광원 행렬을 초점 상대로
	/// ```rust,no_run
	/// use vanilla::{ShadowMap, Vector3};
	///
	/// fn aim_far_sun(gl: &vanilla::GlContext) {
	/// 	let mut shadow_map = ShadowMap::new(gl, 1024).unwrap();
	/// 	shadow_map.update_light_matrix(Vector3::create(1000000.0, 0.0, 1000000.0), Vector3::create(-0.4, -1.0, -0.3), 20.0, 0.5, 100.0);
	/// 	let focus_position = shadow_map.get_focus_position();
	/// 	let relative_matrix = shadow_map.get_relative_light_view_projection_matrix(focus_position);
	/// 	let clip_point = relative_matrix.transform_point(0.5, 0.0, 0.0);
	/// 	println!("{} {} {}", clip_point.x, clip_point.y, clip_point.z);
	/// 	shadow_map.destroy(gl);
	/// }
	/// ```
	//==============================================================================
	pub fn get_relative_light_view_projection_matrix(&self, render_origin: [f64; 3]) -> Matrix4 {
		create_relative_light_view_projection_matrix(&self.light_basis, render_origin)
	}

	//==============================================================================
	/// f64 로 든 광원 행렬의 바탕 반환. (DrawQueue3D 가 빛 열쇠를 지을 때 읽는다)
	//==============================================================================
	pub(crate) fn get_light_basis(&self) -> &LightBasis {
		&self.light_basis
	}

	//==============================================================================
	/// 받은 장면 빛과 렌더러가 나눠 드는 받는 값. (원본 getReceivedLight, getReceivedCharacterLight, getReceivedVersion)
	//==============================================================================
	pub(crate) fn get_shared_received(&self) -> Rc<RefCell<ReceivedShadowValues>> {
		self.received.clone()
	}

	//==============================================================================
	/// 깊이를 그린 적이 없는 칸의 받는 빛을 지금 빛으로 맞추기. (원본 followReceivedLights, 빛 행렬을 정한 때와 판을 다시 지은 때, 그린 적이 있는 칸은 다음 깊이 패스까지 그대로 둔다)
	/// - 캐릭터 칸이 없는 동안의 캐릭터 빛은 아무도 읽지 않으므로 번호를 올리지 않는다.
	//==============================================================================
	fn follow_received_lights(&self) {
		let mut received = self.received.borrow_mut();
		if !received.light.is_drawn && received.light.write(&self.light_view_projection_matrix, &self.light_basis) {
			received.version += 1;
		}
		if !received.character_light.is_drawn && received.character_light.write(&self.character_light_view_projection_matrix, &self.character_light_basis) && self.target.get().character_resolution > 0 {
			received.version += 1;
		}
	}

	//==============================================================================
	/// 깊이 패스 시작. (프레임버퍼 바인드 + 뷰포트 + 깊이 클리어, ToonDrawQueue 가 캐시를 쓸 때는 구운 판에 그리거나 구운 판을 옮겨 그 위에 덧그린다)
	/// - 가위 시험을 끄고 깊이 시험과 깊이 쓰기를 켠다. 끝나면 부르는 쪽이 다음 패스의 프레임버퍼와 뷰포트를 다시 잡는다.
	/// - 이 판을 받는 렌더러는 이때의 빛 행렬로 깊이를 읽는다. update_light_matrix 를 먼저 부르고 이 함수를 부른다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	//==============================================================================
	pub fn begin_render(&self, gl: &crate::GlContext) {
		self.follow_quality_settings(gl);
		bind_shadow_target(gl, &mut self.shadow_cache.borrow_mut(), self.target.get().framebuffer);
		let mut received = self.received.borrow_mut();
		received.light.is_drawn = true;
		if received.light.write(&self.light_view_projection_matrix, &self.light_basis) {
			received.version += 1;
		}
	}

	//==============================================================================
	/// 캐릭터 칸의 깊이 패스 시작. (begin_render 와 같은 일을 캐릭터 칸에만, 장면 칸의 깊이는 그대로, 칸이 없으면 아무것도 하지 않는다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	///
	/// # 돌려줌
	/// 시작했으면 true. (캐릭터 칸이 없으면 false)
	//==============================================================================
	pub fn begin_character_render(&self, gl: &crate::GlContext) -> bool {
		self.follow_quality_settings(gl);
		if self.target.get().character_resolution <= 0 {
			return false;
		}
		bind_shadow_target(gl, &mut self.character_shadow_cache.borrow_mut(), self.target.get().framebuffer);
		let mut received = self.received.borrow_mut();
		received.character_light.is_drawn = true;
		if received.character_light.write(&self.character_light_view_projection_matrix, &self.character_light_basis) {
			received.version += 1;
		}
		true
	}

	//==============================================================================
	/// 캐릭터 그림자 칸 켜고 끄기. (처음 꺼짐, 켜면 판을 다시 지어 장면 칸 오른쪽에 캐릭터 칸을 붙인다)
	/// - 칸 한 변은 품질 항목 CharacterShadowResolution 을 따른다. (낮음과 보통은 0 이라 켜도 칸이 없다, 높음 1024, 최고 2048, 엔진이 없으면 1024)
	///   단계와 상관없이 쓰려면 set_character_resolution 으로 정한다. 칸이 없는 동안 receives_character_shadow 는 장면 칸만 받는다.
	/// - 켜고 끄면 깊이 텍스처가 새것이 된다. 이 판을 받는 렌더러는 다음 프레임을 시작할 때 새 텍스처와 칸 자리로 바꿔 든다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `is_enabled`: 켤지.
	///
	/// # 예제
	/// 캐릭터만 촘촘한 칸에 드리우고 받기
	/// ```rust,no_run
	/// use vanilla::{Camera3D, CharacterShadowBounds, DrawQueue3D, GlContext, Matrix4, ShadowMap, ToonDrawOptions, ToonMesh, ToonRenderer, Vector3};
	///
	/// fn draw_scene(gl: &GlContext, renderer: &mut ToonRenderer, camera: &Camera3D, ground: &ToonMesh, character: &ToonMesh) -> Result<(), String> {
	/// 	let sun_direction = Vector3::create(-0.4, -1.0, -0.3);
	/// 	let mut shadow_map = ShadowMap::new(gl, 1024)?;
	/// 	shadow_map.set_character_shadow_enabled(gl, true);
	/// 	shadow_map.set_character_resolution(gl, 1024);
	/// 	shadow_map.update_light_matrix(Vector3::zero(), sun_direction, 14.0, 0.5, 60.0);
	/// 	shadow_map.fit_character_light_matrix(&[CharacterShadowBounds { center: [0.0, 0.8, 0.0], radius: 0.5 }], sun_direction, 0.1);
	/// 	renderer.set_shadow(Some(&shadow_map), 0.8);
	/// 	let mut queue = DrawQueue3D::new();
	/// 	queue.add_mesh(ground, &Matrix4::create_identity(), ToonDrawOptions { receives_character_shadow: true, ..ToonDrawOptions::default() });
	/// 	queue.add_mesh(character, &Matrix4::create_identity(), ToonDrawOptions { casts_shadow: false, casts_character_shadow: true, receives_character_shadow: true, ..ToonDrawOptions::default() });
	/// 	queue.draw_shadows(gl, renderer, &shadow_map);
	/// 	queue.draw(gl, renderer, camera);
	/// 	println!("{} {}", shadow_map.is_character_shadow_enabled(), shadow_map.get_character_resolution());
	/// 	shadow_map.destroy(gl);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn set_character_shadow_enabled(&mut self, gl: &crate::GlContext, is_enabled: bool) {
		self.is_character_shadow_enabled.set(is_enabled);
		self.applied_character_quality_change_serial.set(None);
		self.follow_quality_settings(gl);
		self.apply_resolution(gl, self.target.get().resolution);
	}

	//==============================================================================
	/// 캐릭터 그림자 칸을 켰는지 반환. (칸 크기가 0 이면 켜도 칸이 없다, get_character_resolution)
	///
	/// # 돌려줌
	/// 켰으면 true.
	//==============================================================================
	pub fn is_character_shadow_enabled(&self) -> bool {
		self.is_character_shadow_enabled.get()
	}

	//==============================================================================
	/// 캐릭터 칸 해상도 정하기. (부르면 품질 항목 CharacterShadowResolution 을 따르지 않고 이 값을 쓴다, 다시 따르게 하려면 set_quality_following)
	/// - 16 보다 작으면 칸을 두지 않는다. 장면 칸과 나란히 두므로 두 칸의 합이 기기의 텍스처 한도를 넘으면 한도까지 줄인다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `resolution`: 캐릭터 칸 한 변의 크기. (픽셀, 0 이면 칸 없음)
	///
	/// # 예제
	/// 품질 단계와 상관없이 캐릭터 칸 512
	/// ```rust,no_run
	/// use vanilla::ShadowMap;
	///
	/// fn create_shadow_map(gl: &vanilla::GlContext) -> Result<ShadowMap, String> {
	/// 	let mut shadow_map = ShadowMap::new(gl, 1024)?;
	/// 	shadow_map.set_character_shadow_enabled(gl, true);
	/// 	shadow_map.set_character_resolution(gl, 512);
	/// 	println!("{} {}", shadow_map.get_resolution(), shadow_map.get_character_resolution());
	/// 	Ok(shadow_map)
	/// }
	/// ```
	//==============================================================================
	pub fn set_character_resolution(&mut self, gl: &crate::GlContext, resolution: i32) {
		self.is_character_resolution_quality_following.set(false);
		self.character_requested_resolution.set(resolution.max(0));
		self.apply_resolution(gl, self.target.get().resolution);
	}

	//==============================================================================
	/// 지금 판에 있는 캐릭터 칸의 해상도 반환.
	///
	/// # 돌려줌
	/// 캐릭터 칸 한 변의 크기. (픽셀, 칸이 없으면 0)
	//==============================================================================
	pub fn get_character_resolution(&self) -> i32 {
		self.target.get().character_resolution
	}

	//==============================================================================
	/// 켜기와 바라는 크기, 기기 한도로 정한 캐릭터 칸 한 변. (원본 readCharacterRegionResolution, 0 이면 칸 없음)
	//==============================================================================
	fn read_character_region_resolution(&self, gl: &crate::GlContext, resolution: i32) -> i32 {
		let requested_resolution = self.character_requested_resolution.get();
		if !self.is_character_shadow_enabled.get() || requested_resolution < CHARACTER_SHADOW_RESOLUTION_MINIMUM {
			return 0;
		}
		let maximum_texture_size = unsafe { crate::core::glstatecache::get_parameter_i32(gl, glow::MAX_TEXTURE_SIZE) };
		let limited_resolution = requested_resolution.min(maximum_texture_size - resolution);
		if limited_resolution >= CHARACTER_SHADOW_RESOLUTION_MINIMUM { limited_resolution } else { 0 }
	}

	//==============================================================================
	/// 해상도 바꾸기. (깊이 판과 구운 판을 지운 뒤 새 크기로 다시 짓고, 다음 그리기에서 전부 다시 그린다, 갱신 방식은 그대로, 원본 setResolution)
	/// - 부르면 품질 항목 ShadowResolution 을 따르지 않고 이 값을 쓴다. (다시 따르게 하려면 set_quality_following)
	/// - 깊이 텍스처가 새것이 된다. set_shadow 로 이 판을 받은 렌더러는 다음 프레임을 시작할 때 새 텍스처로 바꿔 든다. 텍스처를 직접 넘긴 곳(SkinnedModelRenderer::set_shadow_map)은 다시 넘긴다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `resolution`: 깊이 텍스처 한 변의 크기. (픽셀, 1 이상)
	///
	/// # 예제
	/// 그림자 판을 1024 로 줄이기
	/// ```rust,no_run
	/// use vanilla::ShadowMap;
	///
	/// fn shrink_shadow_map(gl: &vanilla::GlContext) {
	/// 	let mut shadow_map = ShadowMap::new(gl, 2048).unwrap();
	/// 	shadow_map.set_resolution(gl, 1024);
	/// 	println!("{}", shadow_map.get_resolution());
	/// 	shadow_map.destroy(gl);
	/// }
	/// ```
	//==============================================================================
	pub fn set_resolution(&mut self, gl: &crate::GlContext, resolution: i32) {
		self.is_resolution_quality_following.set(false);
		self.apply_resolution(gl, resolution);
	}

	//==============================================================================
	/// 해상도 걸기. (따름을 건드리지 않는다, set_resolution 과 품질 따름이 같이 쓴다, 판을 못 지으면 앞의 판을 그대로 두고 알린다)
	//==============================================================================
	fn apply_resolution(&self, gl: &crate::GlContext, resolution: i32) {
		let next_resolution = resolution.max(1);
		let target = self.target.get();
		let next_character_resolution = self.read_character_region_resolution(gl, next_resolution);
		if next_resolution == target.resolution && next_character_resolution == target.character_resolution {
			return;
		}
		// 칸을 나눈 판은 장면 칸 오른쪽에 캐릭터 칸을 붙인다. (칸이 하나면 전과 같은 정사각형)
		let (framebuffer, depth_texture) = match create_depth_target(gl, next_resolution + next_character_resolution, next_resolution.max(next_character_resolution)) {
			Ok(depth_target) => {
				depth_target
			}
			Err(error) => {
				eprintln!("[ShadowMap] 해상도 {} 의 판을 짓지 못했다: {}", next_resolution, error);
				return;
			}
		};
		unsafe {
			crate::core::glstatecache::delete_framebuffer(gl, target.framebuffer);
			crate::core::glstatecache::delete_texture(gl, target.depth_texture);
		}
		for (shadow_cache, region_resolution, origin_x) in [(&self.shadow_cache, next_resolution, 0), (&self.character_shadow_cache, next_character_resolution, next_resolution)] {
			let mut shadow_cache = shadow_cache.borrow_mut();
			shadow_cache.delete(gl);
			shadow_cache.resolution = region_resolution;
			shadow_cache.origin_x = origin_x;
			shadow_cache.is_region = next_character_resolution > 0;
			shadow_cache.is_update_requested = true;
		}
		self.target.set(ShadowTarget { framebuffer, depth_texture, resolution: next_resolution, grid_size: 1, tile_size: next_resolution, character_resolution: next_character_resolution });
		// 새 텍스처에는 그린 깊이가 없다. 받는 쪽은 다음 깊이 패스까지 지금 빛으로 읽는다.
		{
			let mut received = self.received.borrow_mut();
			received.light.is_drawn = false;
			received.character_light.is_drawn = false;
			received.version += 1;
		}
		self.follow_received_lights();
	}

	//==============================================================================
	/// 품질 항목을 따를지 설정. (원본 setQualityFollowing, 유니티 빛의 'Use settings from Render Pipeline Asset' 꼴)
	/// - 해 그림자 맵이 따르는 항목은 ShadowResolution 과 CharacterShadowResolution(캐릭터 칸) 둘이다. 다른 항목은 무시한다.
	/// - true 면 다음 begin_render 에서 품질 설정의 지금 값을 다시 건다. false 면 지금 값을 그대로 둔다. 엔진이 없으면 따르지 않고 지금 값을 쓴다.
	///
	/// # 인자
	/// - `item`: 품질 항목. (QualityItem::ShadowResolution, CharacterShadowResolution)
	/// - `is_following`: 따를지.
	///
	/// # 예제
	/// 해상도를 품질 단계에 다시 맡기기
	/// ```rust,no_run
	/// use vanilla::{QualityItem, ShadowMap};
	///
	/// fn follow_quality(gl: &vanilla::GlContext) {
	/// 	let mut shadow_map = ShadowMap::new(gl, 1024).unwrap();
	/// 	shadow_map.set_quality_following(QualityItem::ShadowResolution, true);
	/// 	println!("{}", shadow_map.is_quality_following(QualityItem::ShadowResolution));
	/// 	shadow_map.destroy(gl);
	/// }
	/// ```
	//==============================================================================
	pub fn set_quality_following(&mut self, item: QualityItem, is_following: bool) {
		if item == QualityItem::CharacterShadowResolution {
			self.is_character_resolution_quality_following.set(is_following);
			self.applied_character_quality_change_serial.set(None);
			return;
		}
		if item != QualityItem::ShadowResolution {
			return;
		}
		self.is_resolution_quality_following.set(is_following);
		if is_following {
			self.applied_quality_change_serial.set(None);
		}
	}

	//==============================================================================
	/// 품질 항목을 따르는지 반환. (원본 isQualityFollowing)
	///
	/// # 인자
	/// - `item`: 품질 항목.
	///
	/// # 돌려줌
	/// 따르면 true. (해 그림자 맵이 따르지 않는 항목이면 false)
	//==============================================================================
	pub fn is_quality_following(&self, item: QualityItem) -> bool {
		(item == QualityItem::ShadowResolution && self.is_resolution_quality_following.get()) || (item == QualityItem::CharacterShadowResolution && self.is_character_resolution_quality_following.get())
	}

	//==============================================================================
	/// 품질 설정 따르기. (원본 followQualitySettings, 그리기 입구에서 부른다, 엔진이 있고 바뀜 차례 번호가 달라졌을 때만 건다, ToonDrawQueue::draw_shadows 와 begin_render 가 부른다)
	//==============================================================================
	pub(crate) fn follow_quality_settings(&self, gl: &crate::GlContext) {
		let is_character_following = self.is_character_shadow_enabled.get() && self.is_character_resolution_quality_following.get();
		if !self.is_resolution_quality_following.get() && !is_character_following {
			return;
		}
		let Some((change_serial, quality_values)) = crate::core::engine::read_global_quality_snapshot() else {
			return;
		};
		let is_resolution_due = self.is_resolution_quality_following.get() && self.applied_quality_change_serial.get() != Some(change_serial);
		let is_character_due = is_character_following && self.applied_character_quality_change_serial.get() != Some(change_serial);
		if !is_resolution_due && !is_character_due {
			return;
		}
		if is_character_due {
			self.applied_character_quality_change_serial.set(Some(change_serial));
			self.character_requested_resolution.set(quality_values.character_shadow_resolution.max(0));
		}
		if is_resolution_due {
			self.applied_quality_change_serial.set(Some(change_serial));
		}
		self.apply_resolution(gl, if is_resolution_due { read_limited_shadow_resolution(gl, quality_values.shadow_resolution) } else { self.target.get().resolution });
	}

	//==============================================================================
	/// PCSS 빛 각반지름 설정. (라디안, 해의 겉보기 크기의 반, 클수록 가린 것에서 멀어질수록 그림자가 넓게 흐려진다, 원본 setLightAngularRadius)
	/// - 품질 항목 ShadowFilter 가 Pcss16, Pcss32 일 때만 쓴다. 0 ~ 0.5 로 자른다. (기본 DEFAULT_SHADOW_LIGHT_ANGULAR_RADIUS, 수가 아니면 기본값)
	///
	/// # 인자
	/// - `light_angular_radius`: 각반지름. (라디안)
	///
	/// # 예제
	/// 해를 조금 더 크게
	/// ```rust,no_run
	/// use vanilla::ShadowMap;
	///
	/// fn widen_sun(shadow_map: &mut ShadowMap) {
	/// 	shadow_map.set_light_angular_radius(0.04);
	/// 	println!("{}", shadow_map.get_light_angular_radius());
	/// }
	/// ```
	//==============================================================================
	pub fn set_light_angular_radius(&mut self, light_angular_radius: f64) {
		let next_light_angular_radius = if light_angular_radius.is_finite() { light_angular_radius.clamp(0.0, 0.5) } else { DEFAULT_SHADOW_LIGHT_ANGULAR_RADIUS };
		let mut received = self.received.borrow_mut();
		if next_light_angular_radius != received.light_angular_radius {
			received.light_angular_radius = next_light_angular_radius;
			received.version += 1;
		}
	}

	//==============================================================================
	/// PCSS 빛 각반지름 반환. (원본 getLightAngularRadius)
	///
	/// # 돌려줌
	/// 각반지름. (라디안)
	//==============================================================================
	pub fn get_light_angular_radius(&self) -> f64 {
		self.received.borrow().light_angular_radius
	}

	//==============================================================================
	/// 받은 ToonRenderer 가 나눠 드는 판. (해상도를 바꿔 다시 지으면 바뀐다)
	//==============================================================================
	pub(crate) fn get_shared_target(&self) -> Rc<Cell<ShadowTarget>> {
		self.target.clone()
	}

	//==============================================================================
	/// 그림자를 다시 그리는 방식 정하기. (원본 setUpdateMode, ToonDrawQueue 가 따른다, 기본 ShadowUpdateMode::OnChange, 정하면 다음 그리기에서 전부 다시 그린다)
	/// - 원본의 updateInterval 기본값 인자 1 은 러스트에 기본값 인자가 없어 늘 준다. (Interval 이 아니면 쓰지 않는다)
	///
	/// # 인자
	/// - `update_mode`: ShadowUpdateMode.
	/// - `update_interval`: Interval 일 때 몇 프레임마다 그릴지. (1 보다 작으면 1)
	///
	/// # 예제
	/// 그림자를 세 프레임마다 그리기
	/// ```rust,no_run
	/// use vanilla::{GlContext, ShadowMap, ShadowUpdateMode};
	///
	/// fn draw_shadow_every_third_frame(gl: &GlContext) {
	/// 	let mut shadow_target = ShadowMap::new(gl, 1024).unwrap();
	/// 	shadow_target.set_update_mode(ShadowUpdateMode::Interval, 3);
	/// 	println!("{:?} {}", shadow_target.get_update_mode(), shadow_target.get_update_interval());
	/// 	shadow_target.set_update_mode(ShadowUpdateMode::EveryFrame, 1);
	/// 	shadow_target.destroy(gl);
	/// }
	/// ```
	//==============================================================================
	pub fn set_update_mode(&mut self, update_mode: ShadowUpdateMode, update_interval: u32) {
		self.shadow_cache.get_mut().set_update_mode(update_mode, update_interval);
		self.character_shadow_cache.get_mut().set_update_mode(update_mode, update_interval);
	}

	//==============================================================================
	/// 그림자를 다시 그리는 방식 반환. (원본 getUpdateMode)
	///
	/// # 돌려줌
	/// ShadowUpdateMode. (기본 OnChange)
	//==============================================================================
	pub fn get_update_mode(&self) -> ShadowUpdateMode {
		self.shadow_cache.borrow().update_mode
	}

	//==============================================================================
	/// Interval 의 프레임 수 반환. (원본 getUpdateInterval)
	///
	/// # 돌려줌
	/// 몇 프레임마다 그리는지. (1 이상, 기본 1)
	//==============================================================================
	pub fn get_update_interval(&self) -> u32 {
		self.shadow_cache.borrow().update_interval
	}

	//==============================================================================
	/// 다음 그리기에서 전부 다시 그리게 하기. (원본 requestUpdate, 드리우개 기록이 못 보는 바뀜, 예를 들어 모형의 꼭짓점을 고쳤을 때)
	//==============================================================================
	pub fn request_update(&mut self) {
		self.shadow_cache.get_mut().is_update_requested = true;
		self.character_shadow_cache.get_mut().is_update_requested = true;
	}

	//==============================================================================
	/// 그림자 깊이 캐시 반환. (원본 getShadowCache, ToonDrawQueue 가 쓴다, 공개 API 가 아니다)
	//==============================================================================
	pub(crate) fn get_shadow_cache(&self) -> &RefCell<ShadowCache> {
		&self.shadow_cache
	}

	//==============================================================================
	/// 캐릭터 칸의 그림자 깊이 캐시 반환. (DrawQueue3D 가 쓴다, 장면 칸과 따로라 한 칸이 바뀌어도 다른 칸을 다시 그리지 않는다)
	//==============================================================================
	pub(crate) fn get_character_shadow_cache(&self) -> &RefCell<ShadowCache> {
		&self.character_shadow_cache
	}

	//==============================================================================
	/// 프레임버퍼 반환.
	///
	/// # 돌려줌
	/// 깊이 전용 프레임버퍼. (컬러 어태치먼트 없음)
	//==============================================================================
	pub fn get_framebuffer(&self) -> GlFramebuffer {
		self.target.get().framebuffer
	}

	//==============================================================================
	/// 깊이 텍스처 반환.
	///
	/// # 돌려줌
	/// 비교 샘플링(sampler2DShadow)용 깊이 텍스처. (DEPTH_COMPONENT24, 24 비트를 비교 거르기로 거르지 못하는 기기의 웹은 DEPTH_COMPONENT16)
	//==============================================================================
	pub fn get_depth_texture(&self) -> GlTexture {
		self.target.get().depth_texture
	}

	//==============================================================================
	/// 해상도 반환.
	///
	/// # 돌려줌
	/// 깊이 텍스처 한 변의 텍셀 수.
	//==============================================================================
	pub fn get_resolution(&self) -> i32 {
		self.target.get().resolution
	}

	//==============================================================================
	/// 광원 뷰 투영 행렬 반환.
	///
	/// # 돌려줌
	/// 광원 뷰 투영 행렬. (월드 → 광원 클립, update_light_matrix 전에는 단위 행렬)
	//==============================================================================
	pub fn get_light_view_projection_matrix(&self) -> &Matrix4 {
		&self.light_view_projection_matrix
	}

	//==============================================================================
	/// 그림자 치우침 정하기. (그림자 텍셀 단위, 기본 깊이 1, 노멀 1, 받는 쪽이 읽을 때 쓴다)
	/// - 텍셀 하나의 월드 크기(빛 행렬의 가로 폭 / 해상도)를 곱해 월드 거리로 바꾸므로 extent 와 해상도가 바뀌어도 같은 몫으로 걸린다. (유니티 URP 의 Depth Bias, Normal Bias 와 같은 단위)
	/// - 깊이 치우침은 빛 쪽으로 견줄 깊이를 당긴다. 노멀 치우침은 받는 점을 면의 노멀 쪽으로 밀어 읽는다. 둘 다 3x3 PCF 의 반지름 1.5 텍셀을 곱한다.
	/// - ToonRenderer 는 여기에 기울기 비례 치우침(빛과 면이 스칠수록 커짐, 텍셀 2.5 x 기울기, 기울기는 10 까지)을 더한다.
	/// - 줄이면 그림자가 붙고 제 그림자 여드름이 생기기 쉽다. 늘리면 여드름은 없어지고 그림자가 떠 보인다(피터 패닝).
	///
	/// # 인자
	/// - `depth_bias`: 깊이 치우침. (텍셀 단위, 0 이상)
	/// - `normal_bias`: 노멀 치우침. (텍셀 단위, 0 이상)
	///
	/// # 예제
	/// 텍셀 단위로 그림자 치우침 정하기
	/// ```rust,no_run
	/// use vanilla::{GlContext, ShadowMap, Vector3};
	///
	/// fn soften_shadow(gl: &GlContext) {
	/// 	let mut shadow_map = ShadowMap::new(gl, 1024).unwrap();
	/// 	shadow_map.update_light_matrix(Vector3::create(0.0, 0.0, 0.0), Vector3::create(-0.3, -1.0, -0.2), 20.0, 1.0, 100.0);
	/// 	shadow_map.set_bias(0.5, 1.5);
	/// 	println!("{} {}", shadow_map.get_depth_bias(), shadow_map.get_normal_bias());
	/// 	shadow_map.destroy(gl);
	/// }
	/// ```
	//==============================================================================
	pub fn set_bias(&mut self, depth_bias: f64, normal_bias: f64) {
		let next_depth_bias = depth_bias.max(0.0);
		let next_normal_bias = normal_bias.max(0.0);
		let mut received = self.received.borrow_mut();
		if next_depth_bias != received.depth_bias || next_normal_bias != received.normal_bias {
			received.depth_bias = next_depth_bias;
			received.normal_bias = next_normal_bias;
			received.version += 1;
		}
	}

	//==============================================================================
	/// 깊이 치우침 반환.
	///
	/// # 돌려줌
	/// 깊이 치우침. (그림자 텍셀 단위, 기본 1)
	//==============================================================================
	pub fn get_depth_bias(&self) -> f64 {
		self.received.borrow().depth_bias
	}

	//==============================================================================
	/// 노멀 치우침 반환.
	///
	/// # 돌려줌
	/// 노멀 치우침. (그림자 텍셀 단위, 기본 1)
	//==============================================================================
	pub fn get_normal_bias(&self) -> f64 {
		self.received.borrow().normal_bias
	}

	//==============================================================================
	/// 초점을 끊어 옮기는 월드 칸 정하기. (해 그림자 캐시용, 기본 0 은 끊지 않고 텍셀 맞춤만)
	/// - 카메라를 따라 초점이 움직이면 텍셀 하나만 넘어도 빛 행렬이 바뀌어 ShadowUpdateMode::OnChange 캐시가 프레임마다 다시 그린다.
	/// - 칸을 주면 초점을 월드 칸(x, y, z 각각)의 배수에 맞춰 옮겨, 한 칸 안에서는 행렬이 같아 구운 판을 다시 쓴다. 덮는 너비와 깊이에 칸만큼 여유를 더해 초점 둘레가 판 밖으로 나가지 않는다.
	/// - 유니티와 언리얼의 캐시드 섀도, 가상 섀도 맵의 고정 칸에 초점을 붙이는 꼴과 같은 생각이다. (원문은 읽지 못해 짐작)
	/// - 텍셀 맞춤은 그 위에 그대로 걸린다. 여유가 늘어 텍셀 하나의 월드 크기는 조금 커진다.
	///
	/// # 인자
	/// - `world_step`: 월드 칸. (월드 단위, 0 이하면 끔)
	///
	/// # 예제
	/// 초점을 1 미터 칸으로 끊어 옮기기
	/// ```rust,no_run
	/// use vanilla::{GlContext, ShadowMap, Vector3};
	///
	/// fn snap_focus(gl: &GlContext) {
	/// 	let mut shadow_map = ShadowMap::new(gl, 1024).unwrap();
	/// 	shadow_map.set_focus_step(1.0);
	/// 	shadow_map.update_light_matrix(Vector3::create(0.2, 0.0, 0.0), Vector3::create(-0.4, -1.0, -0.3), 20.0, 0.5, 100.0);
	/// 	println!("{}", shadow_map.get_focus_step());
	/// 	shadow_map.destroy(gl);
	/// }
	/// ```
	//==============================================================================
	pub fn set_focus_step(&mut self, world_step: f64) {
		self.focus_step = if world_step > 0.0 { world_step } else { 0.0 };
	}

	//==============================================================================
	/// 초점을 끊어 옮기는 월드 칸 반환.
	///
	/// # 돌려줌
	/// 월드 칸. (0 이면 끔)
	//==============================================================================
	pub fn get_focus_step(&self) -> f64 {
		self.focus_step
	}

	//==============================================================================
	/// 파괴. (GL 리소스 해제, 프레임버퍼와 깊이 텍스처, 구운 판을 지운다)
	///
	/// # 인자
	/// - `gl`: 만들 때 쓴 GL 컨텍스트.
	//==============================================================================
	pub fn destroy(&self, gl: &crate::GlContext) {
		unsafe {
			crate::core::glstatecache::delete_framebuffer(gl, self.target.get().framebuffer);
			crate::core::glstatecache::delete_texture(gl, self.target.get().depth_texture);
		}
		self.shadow_cache.borrow_mut().delete(gl);
		self.character_shadow_cache.borrow_mut().delete(gl);
	}
}

//==============================================================================
/// 그림자 아틀라스의 빛 하나. (셰이더에 올릴 값)
///
/// # 예제
/// 아틀라스가 고른 빛과 그 첫 칸 읽기
/// ```rust,no_run
/// use vanilla::ShadowAtlas;
///
/// fn print_shadow_lights(shadow_atlas: &ShadowAtlas) {
/// 	for light in shadow_atlas.get_lights() {
/// 		let tile_count = if light.tangent > 0.0 {
/// 			1
/// 		}
/// 		else {
/// 			6
/// 		};
/// 		println!("light {} uses tiles {}..{}", light.light_index, light.first_tile, light.first_tile + tile_count);
/// 	}
/// }
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowAtlasLight {
	/// 빛 목록에서의 차례. (ToonRenderer 가 그 점광에 이 그림자를 붙인다)
	pub light_index: usize,
	/// 빛의 자리.
	pub position: [f64; 3],
	/// 보는 쪽. (스포트라이트만)
	pub forward: [f64; 3],
	/// 위쪽. (스포트라이트만)
	pub up: [f64; 3],
	/// 반각의 탄젠트. (0 이면 점광)
	pub tangent: f64,
	/// 가까운 거리.
	pub near: f64,
	/// 먼 거리.
	pub far: f64,
	/// 첫 칸 번호.
	pub first_tile: usize,
}

//==============================================================================
/// 그림자 아틀라스의 칸 하나.
///
/// # 예제
/// 칸마다 뷰포트 자리 읽기
/// ```rust,no_run
/// use vanilla::ShadowAtlas;
///
/// fn print_tiles(shadow_atlas: &ShadowAtlas) {
/// 	for tile_index in 0..shadow_atlas.get_tile_count() {
/// 		let tile = shadow_atlas.get_tile(tile_index);
/// 		println!("tile {} at ({}, {}) size {}", tile_index, tile.x, tile.y, tile.size);
/// 	}
/// }
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub struct ShadowAtlasTile {
	/// 칸의 보기와 투영.
	pub view_projection_matrix: Matrix4,
	/// 빛의 자리를 원점에 둔 칸의 보기와 투영. (월드 자리에서 position 을 뺀 점을 받는다, 카메라 상대 렌더링)
	pub relative_view_projection_matrix: Matrix4,
	/// 빛의 자리. (f64)
	pub position: [f64; 3],
	/// 칸의 왼쪽 아래 x. (픽셀)
	pub x: i32,
	/// 칸의 왼쪽 아래 y. (픽셀)
	pub y: i32,
	/// 칸 한 변. (픽셀)
	pub size: i32,
}

//==============================================================================
/// 그림자 아틀라스가 받는 빛 꼴. (원본 updateLights 의 객체 하나, ToonPointLight 에서 짓는다)
///
/// # 예제
/// 점광 하나와 스포트라이트 하나
/// ```rust
/// use vanilla::ShadowAtlasLightSource;
///
/// let point_light = ShadowAtlasLightSource {
/// 	position: [0.0, 2.0, 0.0],
/// 	direction: None,
/// 	outer_cone_angle: 0.0,
/// 	range: 10.0,
/// 	shadow_near: Some(0.05),
/// 	casts_shadow: true,
/// };
/// let spot_light = ShadowAtlasLightSource {
/// 	position: [3.0, 4.0, 0.0],
/// 	direction: Some([0.0, -1.0, 0.0]),
/// 	outer_cone_angle: std::f64::consts::FRAC_PI_4,
/// 	..point_light
/// };
/// assert!(point_light.direction.is_none());
/// assert!(spot_light.direction.is_some());
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowAtlasLightSource {
	/// 빛의 자리.
	pub position: [f64; 3],
	/// 빛이 나아가는 쪽. (Some 이면 스포트라이트)
	pub direction: Option<[f64; 3]>,
	/// 스포트라이트 바깥 원뿔 반각. (라디안)
	pub outer_cone_angle: f64,
	/// 먼 거리. (0 이면 30)
	pub range: f64,
	/// 가까운 거리. (None 이면 0.05 와 range x 0.05 가운데 작은 쪽, 하한은 0.001 과 range x 0.01 가운데 작은 쪽, read_point_light_shadow_near)
	pub shadow_near: Option<f64>,
	/// 그림자를 드리울지.
	pub casts_shadow: bool,
}

//==============================================================================
/// 그림자 아틀라스. (점광과 스포트라이트의 실시간 그림자를 깊이 텍스처 한 장에 칸으로 나눠 담는다, 원본 ShadowAtlas)
/// - 스포트라이트는 원근 그림자 맵 한 칸, 점광은 큐브 여섯 면을 칸 여섯에 (면마다 90 도 원근) 그린다.
/// - update_lights(빛 목록) 이 casts_shadow 가 true 인 빛을 SHADOW_ATLAS_MAXIMUM_LIGHTS 까지 골라 칸을 나누고 칸마다 보기와 투영을 셈한다.
/// - 칸은 한 변 grid_size 의 격자다. (grid_size = 올림(칸 수의 제곱근), 칸 한 변 = 내림(해상도 / grid_size))
/// - 그리기: begin_render 로 판을 비우고, 칸마다 begin_tile 로 뷰포트를 건 뒤 그 칸의 보기와 투영으로 깊이를 그린다. (ToonRenderer::begin_shadow_atlas_pass, set_shadow_atlas_tile)
/// - 받는 쪽 따라가기: 아틀라스도 ShadowMap 처럼 한 번만 걸면 된다. update_lights 로 빛을 옮기면 받는 렌더러가 그 칸에 깊이를 그린 다음 프레임부터 따라간다.
///   빛의 자리와 칸 나눔은 깊이를 마지막으로 그린 때의 것으로 읽고, 빛 목록에서의 차례(light_index)는 지금 목록을 따른다.
///   빛의 수나 종류가 바뀌어 칸 나눔이 달라지면 갱신 방식과 상관없이 다음 그리기에서 다시 그린다. 그때까지는 자리가 그대로인 빛의 그림자만 읽는다.
///
/// # 예제
/// 빛 목록으로 칸을 나누고 칸마다 깊이 그리기
/// ```rust,no_run
/// use vanilla::{ShadowAtlas, ShadowAtlasLightSource};
///
/// fn render_shadows(gl: &vanilla::GlContext, shadow_atlas: &mut ShadowAtlas, light_source_list: &[ShadowAtlasLightSource]) {
/// 	shadow_atlas.update_lights(light_source_list);
/// 	shadow_atlas.begin_render(gl);
/// 	for tile_index in 0..shadow_atlas.get_tile_count() {
/// 		shadow_atlas.begin_tile(gl, tile_index);
/// 		let _view_projection_matrix = shadow_atlas.get_tile(tile_index).view_projection_matrix;
/// 	}
/// }
/// ```
//==============================================================================
pub struct ShadowAtlas {
	/// 판. (프레임버퍼, 깊이 텍스처, 한 변, 격자 한 변, 칸 한 변, 받은 ToonRenderer 와 나눠 든다)
	target: Rc<Cell<ShadowTarget>>,
	/// 칸마다 바라는 한 변. (픽셀)
	tile_resolution: Cell<i32>,
	light_list: Vec<ShadowAtlasLight>,
	/// 칸 목록. (begin_render 의 품질 따름이 &self 로 다시 나누므로 RefCell)
	tile_list: RefCell<Vec<ShadowAtlasTile>>,
	/// 받는 쪽이 읽는 값. (빛과 칸 나눔, 받은 장면 빛과 렌더러와 나눠 든다)
	received: Rc<RefCell<ReceivedAtlasValues>>,
	/// 갱신 방식과 구운 판. (원본 createShadowCache)
	shadow_cache: RefCell<ShadowCache>,
	/// 한 변이 품질 항목 LocalShadowResolution 을 따르는지. (new_from_quality 로 지으면 따름, set_resolution 을 부르면 끈다)
	is_resolution_quality_following: Cell<bool>,
	/// 칸 한 변이 품질 항목 LocalShadowTileResolution 을 따르는지.
	is_tile_resolution_quality_following: Cell<bool>,
	/// 마지막으로 건 품질 설정의 바뀜 차례 번호. (None 이면 다음에 건다)
	applied_quality_change_serial: Cell<Option<u64>>,
}

impl ShadowAtlas {
	//==============================================================================
	/// 생성. (깊이 텍스처와 컬러 없는 프레임버퍼, 앞의 묶음은 돌린다)
	/// - 칸이 없는 상태로 시작한다. (격자 한 변 1, 칸 한 변은 해상도, update_lights 로 나눈다)
	/// - resolution 은 아틀라스 한 변, tile_resolution 은 칸마다 바라는 한 변이다. (원본 기본값은 DEFAULT_SHADOW_ATLAS_RESOLUTION, DEFAULT_SHADOW_ATLAS_TILE_RESOLUTION)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `resolution`: 깊이 텍스처 한 변의 텍셀 수. (정사각형)
	/// - `tile_resolution`: 칸마다 바라는 한 변. (픽셀, 1 ~ resolution 으로 자르고, 다 들어가지 않으면 반씩 줄인다)
	///
	/// # 돌려줌
	/// 새 그림자 아틀라스. 텍스처나 프레임버퍼를 못 만들면 Err(GL 의 오류 글).
	//==============================================================================
	pub fn new(gl: &crate::GlContext, resolution: i32, tile_resolution: i32) -> Result<ShadowAtlas, String> {
		let (framebuffer, depth_texture) = create_depth_target(gl, resolution, resolution)?;
		Ok(ShadowAtlas { target: Rc::new(Cell::new(ShadowTarget { framebuffer, depth_texture, resolution, grid_size: 1, tile_size: resolution, character_resolution: 0 })), tile_resolution: Cell::new(tile_resolution.min(resolution).max(1)), light_list: Vec::new(), tile_list: RefCell::new(Vec::new()), received: Rc::new(RefCell::new(ReceivedAtlasValues { version: 0, light_list: Vec::new(), grid_size: 1, tile_size: resolution, is_drawn: false })), shadow_cache: RefCell::new(ShadowCache::new(resolution)), is_resolution_quality_following: Cell::new(false), is_tile_resolution_quality_following: Cell::new(false), applied_quality_change_serial: Cell::new(None) })
	}

	//==============================================================================
	/// 품질 항목을 따르는 생성. (원본 new ShadowAtlas(gl) 처럼 한 변과 칸 한 변을 주지 않은 것, 러스트는 기본값 인자가 없어 따로 둔다)
	/// - 한 변과 칸 한 변은 품질 항목 LocalShadowResolution, LocalShadowTileResolution(기기 MAX_TEXTURE_SIZE 로 줄인 값)이고, begin_render 가 품질 단계가 바뀐 다음 프레임에 다시 짓는다.
	/// - 엔진이 없으면 DEFAULT_SHADOW_ATLAS_RESOLUTION, DEFAULT_SHADOW_ATLAS_TILE_RESOLUTION 으로 짓고 따르지 않는다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	///
	/// # 돌려줌
	/// 새 그림자 아틀라스. 텍스처나 프레임버퍼를 못 만들면 Err(GL 의 오류 글).
	///
	/// # 예제
	/// 품질 단계를 따르는 점광 그림자 아틀라스
	/// ```rust,no_run
	/// use vanilla::{QualityItem, ShadowAtlas};
	///
	/// fn create_shadow_atlas(gl: &vanilla::GlContext) -> Result<ShadowAtlas, String> {
	/// 	let shadow_atlas = ShadowAtlas::new_from_quality(gl)?;
	/// 	println!("{} {}", shadow_atlas.get_resolution(), shadow_atlas.is_quality_following(QualityItem::LocalShadowResolution));
	/// 	Ok(shadow_atlas)
	/// }
	/// ```
	//==============================================================================
	pub fn new_from_quality(gl: &crate::GlContext) -> Result<ShadowAtlas, String> {
		let quality_snapshot = crate::core::engine::read_global_quality_snapshot();
		let (resolution, tile_resolution) = match &quality_snapshot {
			Some((_, quality_values)) => {
				(read_limited_shadow_resolution(gl, quality_values.local_shadow_resolution), read_limited_shadow_resolution(gl, quality_values.local_shadow_tile_resolution))
			}
			None => {
				(DEFAULT_SHADOW_ATLAS_RESOLUTION, DEFAULT_SHADOW_ATLAS_TILE_RESOLUTION)
			}
		};
		let shadow_atlas = ShadowAtlas::new(gl, resolution, tile_resolution)?;
		shadow_atlas.is_resolution_quality_following.set(true);
		shadow_atlas.is_tile_resolution_quality_following.set(true);
		shadow_atlas.applied_quality_change_serial.set(quality_snapshot.map(|(change_serial, _)| change_serial));
		Ok(shadow_atlas)
	}

	//==============================================================================
	/// 빛 목록으로 칸 나누기. (casts_shadow 가 true 인 것을 SHADOW_ATLAS_MAXIMUM_LIGHTS 까지, 스포트라이트 한 칸, 점광 여섯 칸)
	/// - 가까운 거리의 하한은 0.001 과 range x 0.01 가운데 작은 쪽, 주지 않으면 0.05 와 range x 0.05 가운데 작은 쪽, 먼 거리는 range 와 가까운 거리 + range x 0.01 가운데 큰 쪽이다. (range 가 0 이하면 30, read_point_light_shadow_near, read_point_light_shadow_far)
	/// - 스포트라이트의 원근 반각은 바깥 원뿔 반각(0.01 이상)에 0.05 라디안을 더하고 1.45 라디안에서 자른다.
	/// - 이 아틀라스를 받는 렌더러(ToonRenderer::set_local_shadows, LightEnvironment::set_shadow_atlas)는 다시 걸지 않아도 된다. 이 칸에 깊이를 그린 다음 프레임부터 스스로 따라간다.
	/// - 깊이를 그리기(DrawQueue3D::draw_local_shadows, ToonRenderer::begin_shadow_atlas_pass, begin_render) 전에 부른다.
	///
	/// # 인자
	/// - `light_source_list`: 빛 목록. (차례가 ShadowAtlasLight::light_index 가 된다, ToonLightSet::read_shadow_light_sources 로 짓는다)
	//==============================================================================
	pub fn update_lights(&mut self, light_source_list: &[ShadowAtlasLightSource]) {
		self.light_list.clear();
		let mut tile_count = 0usize;
		for (light_index, light_source) in light_source_list.iter().enumerate() {
			if !light_source.casts_shadow || self.light_list.len() >= SHADOW_ATLAS_MAXIMUM_LIGHTS {
				continue;
			}
			let near = read_point_light_shadow_near(light_source.shadow_near, light_source.range);
			let far = read_point_light_shadow_far(near, light_source.range);
			let mut light = ShadowAtlasLight { light_index, position: light_source.position, forward: [0.0, 0.0, 1.0], up: [0.0, 1.0, 0.0], tangent: 0.0, near, far, first_tile: tile_count };
			match light_source.direction {
				Some(direction) => {
					let direction = normalize_direction(direction);
					let helper = if direction[1].abs() < 0.99 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
					let along = helper[0] * direction[0] + helper[1] * direction[1] + helper[2] * direction[2];
					light.forward = direction;
					light.up = normalize_direction([helper[0] - direction[0] * along, helper[1] - direction[1] * along, helper[2] - direction[2] * along]);
					light.tangent = (light_source.outer_cone_angle.max(0.01) + 0.05).min(1.45).tan();
					tile_count += 1;
				}
				None => {
					tile_count += 6;
				}
			}
			self.light_list.push(light);
		}
		self.layout_tiles();
	}

	//==============================================================================
	/// 빛 목록으로 칸 크기와 자리 셈하기. (원본 layoutTiles, update_lights 와 해상도를 바꿀 때)
	//==============================================================================
	fn layout_tiles(&self) {
		let mut tile_count = 0usize;
		for light in &self.light_list {
			tile_count += if light.tangent > 0.0 { 1 } else { 6 };
		}
		let mut target = self.target.get();
		target.tile_size = read_shadow_atlas_tile_size(target.resolution, self.tile_resolution.get(), tile_count);
		target.grid_size = (target.resolution / target.tile_size).max(1);
		self.target.set(target);
		let mut tile_list = self.tile_list.borrow_mut();
		tile_list.clear();
		for light in &self.light_list {
			if light.tangent > 0.0 {
				let tile = create_tile(&target, tile_list.len(), light.position, light.forward, light.up, light.tangent, light.near, light.far);
				tile_list.push(tile);
				continue;
			}
			for face_index in 0..6 {
				let tile = create_tile(&target, tile_list.len(), light.position, CUBE_FACE_FORWARDS[face_index], CUBE_FACE_UPS[face_index], 1.0, light.near, light.far);
				tile_list.push(tile);
			}
		}
		drop(tile_list);
		self.follow_received_layout();
	}

	//==============================================================================
	/// 칸을 다시 나눈 뒤 받는 빛 맞추기. (원본 followReceivedLayout, 깊이를 그린 적이 없으면 지금 칸 나눔 그대로, 있으면 그린 때의 자리를 두고 빛 목록에서의 차례만 지금 것으로)
	/// - 칸 나눔이 같으면 같은 차례의 칸이 같은 빛이다. 다르면 자리와 꼴이 그대로인 빛만 남기고 다음 그리기에서 다시 그리게 한다. (옛 깊이를 다른 빛의 그림자로 읽지 않게)
	//==============================================================================
	fn follow_received_layout(&self) {
		if !self.received.borrow().is_drawn {
			self.write_received_layout();
			return;
		}
		let target = self.target.get();
		let light_list = &self.light_list;
		let mut received = self.received.borrow_mut();
		let is_same_layout = received.grid_size == target.grid_size && received.tile_size == target.tile_size && received.light_list.len() == light_list.len() && received.light_list.iter().zip(light_list).all(|(drawn_light, light)| drawn_light.first_tile == light.first_tile && (drawn_light.tangent > 0.0) == (light.tangent > 0.0));
		let mut is_changed = false;
		if is_same_layout {
			for (drawn_light, light) in received.light_list.iter_mut().zip(light_list) {
				is_changed = is_changed || drawn_light.light_index != light.light_index;
				drawn_light.light_index = light.light_index;
			}
		}
		else {
			self.shadow_cache.borrow_mut().is_update_requested = true;
			received.light_list.retain_mut(|drawn_light| {
				let Some(light) = light_list.iter().find(|light| is_same_atlas_light_view(drawn_light, light)) else {
					is_changed = true;
					return false;
				};
				is_changed = is_changed || drawn_light.light_index != light.light_index;
				drawn_light.light_index = light.light_index;
				true
			});
		}
		if is_changed {
			received.version += 1;
		}
	}

	//==============================================================================
	/// 받는 쪽이 읽는 빛과 칸 나눔을 지금 것으로 쓰기. (바뀐 것이 있을 때만 번호를 올린다)
	//==============================================================================
	fn write_received_layout(&self) {
		let target = self.target.get();
		let mut received = self.received.borrow_mut();
		if received.grid_size == target.grid_size && received.tile_size == target.tile_size && received.light_list == self.light_list {
			return;
		}
		received.light_list.clone_from(&self.light_list);
		received.grid_size = target.grid_size;
		received.tile_size = target.tile_size;
		received.version += 1;
	}

	//==============================================================================
	/// 깊이 패스 시작. (프레임버퍼를 묶고 판 전체를 비운다, 칸마다 begin_tile, ToonDrawQueue 가 캐시를 쓸 때는 구운 판에 그리거나 구운 판을 옮겨 그 위에 덧그린다)
	/// - 뷰포트를 판 전체로, 가위 시험을 끄고, 깊이 시험과 깊이 쓰기를 켠다.
	/// - 이 아틀라스를 받는 렌더러는 이때의 빛 자리와 칸 나눔으로 깊이를 읽는다. update_lights 를 먼저 부르고 이 함수를 부른다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	//==============================================================================
	pub fn begin_render(&self, gl: &crate::GlContext) {
		self.follow_quality_settings(gl);
		bind_shadow_target(gl, &mut self.shadow_cache.borrow_mut(), self.target.get().framebuffer);
		self.write_received_layout();
		self.received.borrow_mut().is_drawn = true;
	}

	//==============================================================================
	/// 받은 장면 빛과 렌더러가 나눠 드는 받는 값. (원본 getReceivedLayout, getReceivedVersion)
	//==============================================================================
	pub(crate) fn get_shared_received(&self) -> Rc<RefCell<ReceivedAtlasValues>> {
		self.received.clone()
	}

	//==============================================================================
	/// 한 변과 칸 한 변 바꾸기. (깊이 판과 구운 판을 지운 뒤 새 크기로 다시 짓고 지금 빛 목록으로 칸을 다시 나눈다, 다음 그리기에서 전부 다시 그린다, 원본 setResolution)
	/// - 부르면 품질 항목 LocalShadowResolution, LocalShadowTileResolution 을 따르지 않고 이 값을 쓴다. (다시 따르게 하려면 set_quality_following)
	/// - 깊이 텍스처가 새것이 된다. 이 아틀라스를 받는 렌더러는 다음 프레임을 시작할 때 새 텍스처와 칸으로 바꿔 든다.
	/// - 원본의 tileResolution 기본값 인자(지금 값)는 러스트에 기본값 인자가 없어 늘 준다. (get_tile_resolution 으로 지금 값을 줄 수 있다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `resolution`: 아틀라스 한 변의 크기. (픽셀, 1 이상)
	/// - `tile_resolution`: 칸마다 바라는 한 변. (픽셀, 한 변을 넘으면 한 변)
	///
	/// # 예제
	/// 점광 그림자 아틀라스를 1024 와 512 로 줄이기
	/// ```rust,no_run
	/// use vanilla::{ShadowAtlas, ShadowAtlasLightSource};
	///
	/// fn shrink_shadow_atlas(gl: &vanilla::GlContext) {
	/// 	let mut shadow_atlas = ShadowAtlas::new(gl, 2048, 1024).unwrap();
	/// 	shadow_atlas.update_lights(&[ShadowAtlasLightSource { position: [0.0, 3.0, 0.0], direction: None, outer_cone_angle: 0.0, range: 8.0, shadow_near: None, casts_shadow: true }]);
	/// 	shadow_atlas.set_resolution(gl, 1024, 512);
	/// 	println!("{} {} {}", shadow_atlas.get_resolution(), shadow_atlas.get_tile_resolution(), shadow_atlas.get_tile_size());
	/// 	shadow_atlas.destroy(gl);
	/// }
	/// ```
	//==============================================================================
	pub fn set_resolution(&mut self, gl: &crate::GlContext, resolution: i32, tile_resolution: i32) {
		self.is_resolution_quality_following.set(false);
		self.is_tile_resolution_quality_following.set(false);
		self.apply_resolution(gl, resolution, tile_resolution);
	}

	//==============================================================================
	/// 한 변과 칸 한 변 걸기. (따름을 건드리지 않는다, set_resolution 과 품질 따름이 같이 쓴다, 판을 못 지으면 앞의 판을 그대로 두고 알린다)
	//==============================================================================
	fn apply_resolution(&self, gl: &crate::GlContext, resolution: i32, tile_resolution: i32) {
		let next_resolution = resolution.max(1);
		let next_tile_resolution = tile_resolution.min(next_resolution).max(1);
		let target = self.target.get();
		if next_resolution == target.resolution && next_tile_resolution == self.tile_resolution.get() {
			return;
		}
		if next_resolution != target.resolution {
			let (framebuffer, depth_texture) = match create_depth_target(gl, next_resolution, next_resolution) {
				Ok(depth_target) => {
					depth_target
				}
				Err(error) => {
					eprintln!("[ShadowAtlas] 한 변 {} 의 판을 짓지 못했다: {}", next_resolution, error);
					return;
				}
			};
			unsafe {
				crate::core::glstatecache::delete_framebuffer(gl, target.framebuffer);
				crate::core::glstatecache::delete_texture(gl, target.depth_texture);
			}
			let mut shadow_cache = self.shadow_cache.borrow_mut();
			shadow_cache.delete(gl);
			shadow_cache.resolution = next_resolution;
			self.target.set(ShadowTarget { framebuffer, depth_texture, resolution: next_resolution, grid_size: target.grid_size, tile_size: target.tile_size, character_resolution: 0 });
			// 새 텍스처에는 그린 깊이가 없다. 받는 쪽은 다음 깊이 패스까지 지금 칸 나눔으로 읽는다.
			let mut received = self.received.borrow_mut();
			received.is_drawn = false;
			received.version += 1;
		}
		self.tile_resolution.set(next_tile_resolution);
		self.shadow_cache.borrow_mut().is_update_requested = true;
		self.layout_tiles();
	}

	//==============================================================================
	/// 품질 항목을 따를지 설정. (원본 setQualityFollowing, 유니티 빛의 'Use settings from Render Pipeline Asset' 꼴)
	/// - 점광 그림자 아틀라스가 따르는 항목은 LocalShadowResolution, LocalShadowTileResolution 둘이다. 다른 항목은 무시한다.
	/// - true 면 다음 begin_render 에서 품질 설정의 지금 값을 다시 건다. false 면 지금 값을 그대로 둔다. 엔진이 없으면 따르지 않고 지금 값을 쓴다.
	///
	/// # 인자
	/// - `item`: 품질 항목. (QualityItem::LocalShadowResolution, QualityItem::LocalShadowTileResolution)
	/// - `is_following`: 따를지.
	///
	/// # 예제
	/// 아틀라스 크기를 품질 단계에 다시 맡기기
	/// ```rust,no_run
	/// use vanilla::{QualityItem, ShadowAtlas};
	///
	/// fn follow_quality(gl: &vanilla::GlContext) {
	/// 	let mut shadow_atlas = ShadowAtlas::new(gl, 1024, 512).unwrap();
	/// 	shadow_atlas.set_quality_following(QualityItem::LocalShadowResolution, true);
	/// 	shadow_atlas.set_quality_following(QualityItem::LocalShadowTileResolution, true);
	/// 	println!("{}", shadow_atlas.is_quality_following(QualityItem::LocalShadowResolution));
	/// 	shadow_atlas.destroy(gl);
	/// }
	/// ```
	//==============================================================================
	pub fn set_quality_following(&mut self, item: QualityItem, is_following: bool) {
		match item {
			QualityItem::LocalShadowResolution => {
				self.is_resolution_quality_following.set(is_following);
			}
			QualityItem::LocalShadowTileResolution => {
				self.is_tile_resolution_quality_following.set(is_following);
			}
			_ => {
				return;
			}
		}
		if is_following {
			self.applied_quality_change_serial.set(None);
		}
	}

	//==============================================================================
	/// 품질 항목을 따르는지 반환. (원본 isQualityFollowing)
	///
	/// # 인자
	/// - `item`: 품질 항목.
	///
	/// # 돌려줌
	/// 따르면 true. (아틀라스가 따르지 않는 항목이면 false)
	//==============================================================================
	pub fn is_quality_following(&self, item: QualityItem) -> bool {
		match item {
			QualityItem::LocalShadowResolution => {
				self.is_resolution_quality_following.get()
			}
			QualityItem::LocalShadowTileResolution => {
				self.is_tile_resolution_quality_following.get()
			}
			_ => {
				false
			}
		}
	}

	//==============================================================================
	/// 품질 설정 따르기. (원본 followQualitySettings, 그리기 입구에서 부른다, 엔진이 있고 바뀜 차례 번호가 달라졌을 때만 건다, ToonDrawQueue::draw_local_shadows 와 begin_render 가 부른다)
	//==============================================================================
	pub(crate) fn follow_quality_settings(&self, gl: &crate::GlContext) {
		if !self.is_resolution_quality_following.get() && !self.is_tile_resolution_quality_following.get() {
			return;
		}
		let Some((change_serial, quality_values)) = crate::core::engine::read_global_quality_snapshot() else {
			return;
		};
		if self.applied_quality_change_serial.get() == Some(change_serial) {
			return;
		}
		self.applied_quality_change_serial.set(Some(change_serial));
		let resolution = if self.is_resolution_quality_following.get() { read_limited_shadow_resolution(gl, quality_values.local_shadow_resolution) } else { self.target.get().resolution };
		let tile_resolution = if self.is_tile_resolution_quality_following.get() { read_limited_shadow_resolution(gl, quality_values.local_shadow_tile_resolution) } else { self.tile_resolution.get() };
		self.apply_resolution(gl, resolution, tile_resolution);
	}

	//==============================================================================
	/// 받은 ToonRenderer 가 나눠 드는 판. (해상도를 바꾸거나 칸을 다시 나누면 바뀐다)
	//==============================================================================
	pub(crate) fn get_shared_target(&self) -> Rc<Cell<ShadowTarget>> {
		self.target.clone()
	}

	//==============================================================================
	/// 그림자를 다시 그리는 방식 정하기. (원본 setUpdateMode, ToonDrawQueue 가 따른다, 기본 ShadowUpdateMode::OnChange, 정하면 다음 그리기에서 전부 다시 그린다)
	/// - 원본의 updateInterval 기본값 인자 1 은 러스트에 기본값 인자가 없어 늘 준다. (Interval 이 아니면 쓰지 않는다)
	///
	/// # 인자
	/// - `update_mode`: ShadowUpdateMode.
	/// - `update_interval`: Interval 일 때 몇 프레임마다 그릴지. (1 보다 작으면 1)
	///
	/// # 예제
	/// 그림자를 세 프레임마다 그리기
	/// ```rust,no_run
	/// use vanilla::{GlContext, ShadowAtlas, ShadowUpdateMode, DEFAULT_SHADOW_ATLAS_TILE_RESOLUTION};
	///
	/// fn draw_shadow_every_third_frame(gl: &GlContext) {
	/// 	let mut shadow_target = ShadowAtlas::new(gl, 1024, DEFAULT_SHADOW_ATLAS_TILE_RESOLUTION).unwrap();
	/// 	shadow_target.set_update_mode(ShadowUpdateMode::Interval, 3);
	/// 	println!("{:?} {}", shadow_target.get_update_mode(), shadow_target.get_update_interval());
	/// 	shadow_target.set_update_mode(ShadowUpdateMode::EveryFrame, 1);
	/// 	shadow_target.destroy(gl);
	/// }
	/// ```
	//==============================================================================
	pub fn set_update_mode(&mut self, update_mode: ShadowUpdateMode, update_interval: u32) {
		self.shadow_cache.get_mut().set_update_mode(update_mode, update_interval);
	}

	//==============================================================================
	/// 그림자를 다시 그리는 방식 반환. (원본 getUpdateMode)
	///
	/// # 돌려줌
	/// ShadowUpdateMode. (기본 OnChange)
	//==============================================================================
	pub fn get_update_mode(&self) -> ShadowUpdateMode {
		self.shadow_cache.borrow().update_mode
	}

	//==============================================================================
	/// Interval 의 프레임 수 반환. (원본 getUpdateInterval)
	///
	/// # 돌려줌
	/// 몇 프레임마다 그리는지. (1 이상, 기본 1)
	//==============================================================================
	pub fn get_update_interval(&self) -> u32 {
		self.shadow_cache.borrow().update_interval
	}

	//==============================================================================
	/// 다음 그리기에서 전부 다시 그리게 하기. (원본 requestUpdate, 드리우개 기록이 못 보는 바뀜, 예를 들어 모형의 꼭짓점을 고쳤을 때)
	//==============================================================================
	pub fn request_update(&mut self) {
		self.shadow_cache.get_mut().is_update_requested = true;
	}

	//==============================================================================
	/// 그림자 깊이 캐시 반환. (원본 getShadowCache, ToonDrawQueue 가 쓴다, 공개 API 가 아니다)
	//==============================================================================
	pub(crate) fn get_shadow_cache(&self) -> &RefCell<ShadowCache> {
		&self.shadow_cache
	}

	//==============================================================================
	/// 칸 하나에 뷰포트 걸기.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `tile_index`: 칸 번호. (0 ~ get_tile_count() - 1, 밖이면 패닉)
	//==============================================================================
	pub fn begin_tile(&self, gl: &crate::GlContext, tile_index: usize) {
		let tile = self.tile_list.borrow()[tile_index];
		unsafe {
			crate::core::glstatecache::viewport(gl, tile.x, tile.y, tile.size, tile.size);
		}
	}

	//==============================================================================
	/// 그림자를 받는 빛 반환.
	///
	/// # 돌려줌
	/// 마지막 update_lights 가 고른 빛 목록. (SHADOW_ATLAS_MAXIMUM_LIGHTS 개까지)
	//==============================================================================
	pub fn get_lights(&self) -> &[ShadowAtlasLight] {
		&self.light_list
	}

	//==============================================================================
	/// 그림자를 받는 빛 개수 반환. (원본 getLightCount, get_lights 의 길이)
	///
	/// # 돌려줌
	/// 마지막 update_lights 가 고른 빛 개수. (0 ~ SHADOW_ATLAS_MAXIMUM_LIGHTS)
	///
	/// # 예제
	/// ```rust
	/// use vanilla::ShadowAtlas;
	///
	/// fn has_shadow_lights(shadow_atlas: &ShadowAtlas) -> bool {
	/// 	shadow_atlas.get_light_count() > 0
	/// }
	/// ```
	//==============================================================================
	pub fn get_light_count(&self) -> usize {
		self.light_list.len()
	}

	//==============================================================================
	/// 칸마다 바라는 한 변 반환. (픽셀, 생성 때 준 값)
	///
	/// # 돌려줌
	/// 칸마다 바라는 한 변. (픽셀)
	//==============================================================================
	pub fn get_tile_resolution(&self) -> i32 {
		self.tile_resolution.get()
	}

	//==============================================================================
	/// 칸 수 반환.
	///
	/// # 돌려줌
	/// 칸 수. (스포트라이트 1, 점광 6 씩 더한 것)
	//==============================================================================
	pub fn get_tile_count(&self) -> usize {
		self.tile_list.borrow().len()
	}

	//==============================================================================
	/// 칸 반환.
	///
	/// # 인자
	/// - `tile_index`: 칸 번호. (0 ~ get_tile_count() - 1, 밖이면 패닉)
	///
	/// # 돌려줌
	/// 그 칸의 보기와 투영, 빛의 자리를 원점에 둔 보기와 투영, 빛의 f64 자리, 칸 자리, 크기. (값으로 돌려준다, 칸 나눔은 begin_render 의 품질 따름이 &self 로 다시 짓는다)
	//==============================================================================
	pub fn get_tile(&self, tile_index: usize) -> ShadowAtlasTile {
		self.tile_list.borrow()[tile_index]
	}

	//==============================================================================
	/// 격자 한 변의 칸 수 반환.
	///
	/// # 돌려줌
	/// 격자 한 변의 칸 수.
	//==============================================================================
	pub fn get_grid_size(&self) -> i32 {
		self.target.get().grid_size
	}

	//==============================================================================
	/// 칸 한 변 반환. (픽셀)
	///
	/// # 돌려줌
	/// 칸 한 변. (픽셀)
	//==============================================================================
	pub fn get_tile_size(&self) -> i32 {
		self.target.get().tile_size
	}

	//==============================================================================
	/// 해상도 반환.
	///
	/// # 돌려줌
	/// 깊이 텍스처 한 변의 텍셀 수.
	//==============================================================================
	pub fn get_resolution(&self) -> i32 {
		self.target.get().resolution
	}

	//==============================================================================
	/// 깊이 텍스처 반환. (비교 샘플링 sampler2DShadow)
	///
	/// # 돌려줌
	/// 아틀라스 깊이 텍스처의 GL 손잡이.
	//==============================================================================
	pub fn get_depth_texture(&self) -> GlTexture {
		self.target.get().depth_texture
	}

	//==============================================================================
	/// 프레임버퍼 반환.
	///
	/// # 돌려줌
	/// 깊이만 붙은 프레임버퍼의 GL 손잡이.
	//==============================================================================
	pub fn get_framebuffer(&self) -> GlFramebuffer {
		self.target.get().framebuffer
	}

	//==============================================================================
	/// 파괴. (GL 리소스 해제, 프레임버퍼와 깊이 텍스처, 구운 판을 지운다)
	///
	/// # 인자
	/// - `gl`: 이 아틀라스를 지은 GL 컨텍스트.
	//==============================================================================
	pub fn destroy(&self, gl: &crate::GlContext) {
		unsafe {
			crate::core::glstatecache::delete_framebuffer(gl, self.target.get().framebuffer);
			crate::core::glstatecache::delete_texture(gl, self.target.get().depth_texture);
		}
		self.shadow_cache.borrow_mut().delete(gl);
	}
}

//==============================================================================
/// 칸 하나 짓기. (칸 번호로 격자 자리를 정하고, 바탕 보기 행렬과 원근 투영을 곱한다)
//==============================================================================
fn create_tile(target: &ShadowTarget, tile_index: usize, position: [f64; 3], forward: [f64; 3], up: [f64; 3], tangent: f64, near: f64, far: f64) -> ShadowAtlasTile {
	let tile_index = tile_index as i32;
	let projection_matrix = Matrix4::create_perspective(2.0 * tangent.atan(), 1.0, near, far);
	let mut view_projection_matrix = projection_matrix;
	view_projection_matrix.multiply(&create_basis_view_matrix(position, forward, up));
	let mut relative_view_projection_matrix = projection_matrix;
	relative_view_projection_matrix.multiply(&create_basis_view_matrix([0.0; 3], forward, up));
	ShadowAtlasTile { view_projection_matrix, relative_view_projection_matrix, position, x: (tile_index % target.grid_size) * target.tile_size, y: (tile_index / target.grid_size) * target.tile_size, size: target.tile_size }
}

//==============================================================================
/// 아틀라스 칸 한 변 읽기. (칸마다 바라는 한 변에서 시작해, 칸이 다 들어가지 않으면 다 들어갈 때까지 반씩 줄인다, 유니티 URP 의 shadowSlicesScaleFactor 를 두 배씩)
//==============================================================================
fn read_shadow_atlas_tile_size(resolution: i32, tile_resolution: i32, tile_count: usize) -> i32 {
	let mut tile_size = tile_resolution.min(resolution).max(1);
	while tile_size > 1 && tile_count as i32 > (resolution / tile_size) * (resolution / tile_size) {
		tile_size /= 2;
	}
	tile_size
}

//==============================================================================
/// 광원 보기의 위쪽 읽기. (빛이 거의 바로 위나 아래로 나아가면 위쪽이 빛과 나란해 보기 행렬이 깨지므로 z 축)
//==============================================================================
fn read_light_up_direction(normalized_direction: Vector3) -> Vector3 {
	if normalized_direction.y.abs() > 0.99 {
		Vector3::create(0.0, 0.0, 1.0)
	}
	else {
		Vector3::up()
	}
}

//==============================================================================
/// 반올림. (원본 Math.round 와 같이 x.5 는 위쪽 정수로)
//==============================================================================
fn round_half_up(value: f64) -> f64 {
	(value + 0.5).floor()
}

#[cfg(test)]
mod tests {
	use super::*;

	//==============================================================================
	/// 아틀라스 칸 한 변과 큐브 면 보기. (URP 기본처럼 1024 에서 반씩, 칸 7 개면 512, 보기 행렬이 앞쪽을 -z 로)
	//==============================================================================
	#[test]
	fn shadow_atlas_tiles_cover_lights() {
		assert_eq!(read_shadow_atlas_tile_size(2048, 1024, 1), 1024);
		assert_eq!(read_shadow_atlas_tile_size(2048, 1024, 4), 1024);
		assert_eq!(read_shadow_atlas_tile_size(2048, 1024, 6), 512);
		assert_eq!(read_shadow_atlas_tile_size(2048, 1024, 7), 512);
		assert_eq!(read_shadow_atlas_tile_size(2048, 1024, 24), 256);
		assert_eq!(read_shadow_atlas_tile_size(1024, 4096, 1), 1024);
		let view_matrix = create_basis_view_matrix([1.0, 2.0, 3.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
		let point = view_matrix.transform_point(2.0, 2.0, 3.0);
		assert!((point.z + 1.0).abs() < 0.0001);
		assert!(point.x.abs() < 0.0001 && point.y.abs() < 0.0001);
	}

	//==============================================================================
	/// 빛이 바로 아래를 볼 때 광원 보기가 깨지지 않는지. (위쪽이 빛과 나란하면 NaN)
	//==============================================================================
	#[test]
	fn vertical_light_keeps_view_matrix() {
		let direction = Vector3::create(0.0, -1.0, 0.0).normalize();
		let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 10.0, 0.0), Vector3::create(0.0, 0.0, 0.0), read_light_up_direction(direction));
		assert!(view_matrix.elements.iter().all(|value| value.is_finite()));
		let point = view_matrix.transform_point(0.0, 0.0, 0.0);
		assert!((point.z + 10.0).abs() < 0.0001);
		assert_eq!(read_light_up_direction(Vector3::create(0.6, -0.8, 0.0)).y, 1.0);
	}

	//==============================================================================
	/// 반올림이 원본 Math.round 와 같은지. (Math.round(-2.5) = -2, Math.round(2.5) = 3)
	//==============================================================================
	#[test]
	fn round_half_up_matches_java_script_round() {
		assert_eq!(round_half_up(2.5), 3.0);
		assert_eq!(round_half_up(-2.5), -2.0);
		assert_eq!(round_half_up(-2.6), -3.0);
		assert_eq!(round_half_up(1.49), 1.0);
	}

	//==============================================================================
	/// 해 그림자 초점 칸. (원본 shadowfocusstepchrome 시험과 같은 내용: 기본 0, 정한 칸이 getter 에 보임, 칸 안에서는 행렬이 같고 칸을 넘으면 바뀜,
	/// 칸 0 은 끊지 않고 텍셀 맞춤만, 칸을 준 행렬이 초점 둘레를 판 안에 덮음, 0 이하는 끔)
	//==============================================================================
	#[cfg(target_os = "macos")]
	#[test]
	fn focus_step_keeps_matrix_inside_a_cell() {
		let Some(gl) = crate::core::glstatecache::tests::create_surfaceless_context() else {
			eprintln!("shadowmap: 창 없는 GL 컨텍스트를 짓지 못해 건너뜀");
			return;
		};
		let gl: &crate::GlContext = crate::GlContext::from_context(&gl);
		let mut every_map = ShadowMap::new(gl, 1024).unwrap();
		let mut step_map = ShadowMap::new(gl, 1024).unwrap();
		assert_eq!(every_map.get_focus_step(), 0.0, "기본 칸은 0");
		step_map.set_focus_step(2.0);
		assert_eq!(step_map.get_focus_step(), 2.0);
		step_map.set_focus_step(-1.0);
		assert_eq!(step_map.get_focus_step(), 0.0, "0 이하는 끔");
		step_map.set_focus_step(2.0);
		let sun_direction = Vector3::create(-0.5, -1.0, -0.4);
		let mut matrix_list: Vec<[f32; 16]> = Vec::new();
		let mut zero_matrix_list: Vec<[f32; 16]> = Vec::new();
		for frame in 0..120 {
			let focus = Vector3::create(-3.0 + frame as f64 * 0.05, 0.0, 0.0);
			step_map.update_light_matrix(focus, sun_direction, 4.0, 0.1, 30.0);
			matrix_list.push(*step_map.get_light_view_projection_matrix().get_elements());
			every_map.update_light_matrix(focus, sun_direction, 4.0, 0.1, 30.0);
			zero_matrix_list.push(*every_map.get_light_view_projection_matrix().get_elements());
		}
		let changed_count = (1..matrix_list.len()).filter(|index| matrix_list[*index] != matrix_list[*index - 1]).count();
		let zero_changed_count = (1..zero_matrix_list.len()).filter(|index| zero_matrix_list[*index] != zero_matrix_list[*index - 1]).count();
		assert!(changed_count <= 4, "칸 2 는 초점이 6 미터 걷는 동안 칸을 넘을 때만 바뀐다 ({})", changed_count);
		assert!(zero_changed_count > 60, "칸 0 은 따라 움직일 때 거의 매 프레임 바뀐다 ({})", zero_changed_count);
		// 칸을 준 행렬은 초점(칸에 맞춘 자리와 반 칸 어긋난 실제 자리)을 모두 판 안(-1 ~ 1)에 둔다.
		let focus = Vector3::create(0.9, 0.0, 0.0);
		step_map.update_light_matrix(focus, sun_direction, 4.0, 0.1, 30.0);
		let step_matrix = step_map.get_light_view_projection_matrix();
		let point = step_matrix.transform_point(0.9, 0.0, 0.0);
		assert!(point.x.abs() < 0.5 && point.y.abs() < 0.5 && point.z.abs() < 1.0, "초점이 판 안: {} {} {}", point.x, point.y, point.z);
		// 칸에 맞춘 초점이 같으면(0.9 와 1.1 은 둘 다 칸 2 에서 2 쪽이 아니라 0 쪽, 0.9 와 1.0 은 반올림 경계 1.0 앞뒤) 같은 행렬이다.
		step_map.update_light_matrix(Vector3::create(0.5, 0.0, 0.0), sun_direction, 4.0, 0.1, 30.0);
		let first_elements = *step_map.get_light_view_projection_matrix().get_elements();
		step_map.update_light_matrix(Vector3::create(-0.9, 0.0, 0.0), sun_direction, 4.0, 0.1, 30.0);
		assert_eq!(first_elements, *step_map.get_light_view_projection_matrix().get_elements(), "같은 칸 안은 같은 행렬");
		step_map.update_light_matrix(Vector3::create(1.1, 0.0, 0.0), sun_direction, 4.0, 0.1, 30.0);
		assert_ne!(first_elements, *step_map.get_light_view_projection_matrix().get_elements(), "칸을 넘으면 다른 행렬");
		// 칸 0 은 끊지 않고 텍셀 맞춤만: 같은 인자로 칸 없는 판을 새로 만들어도 같다.
		let mut plain_map = ShadowMap::new(gl, 1024).unwrap();
		plain_map.update_light_matrix(Vector3::create(0.2, 0.0, 0.0), sun_direction, 4.0, 0.1, 30.0);
		every_map.set_focus_step(0.0);
		every_map.update_light_matrix(Vector3::create(0.2, 0.0, 0.0), sun_direction, 4.0, 0.1, 30.0);
		assert_eq!(*plain_map.get_light_view_projection_matrix().get_elements(), *every_map.get_light_view_projection_matrix().get_elements());
		every_map.destroy(gl);
		step_map.destroy(gl);
		plain_map.destroy(gl);
	}

	//==============================================================================
	/// 가위 시험을 켠 채(2D 자르기 안의 바깥 패스처럼) begin_render 를 불러도 해 그림자 판과 점광 판 모두 가위를 끄는지. (원본 61f4793, 진짜 GL, 맥 CGL)
	//==============================================================================
	#[cfg(target_os = "macos")]
	#[test]
	fn begin_render_disables_scissor() {
		let Some(gl) = crate::core::glstatecache::tests::create_surfaceless_context() else {
			eprintln!("shadowmap: 창 없는 GL 컨텍스트를 짓지 못해 건너뜀");
			return;
		};
		let gl: &crate::GlContext = crate::GlContext::from_context(&gl);
		let shadow_map = ShadowMap::new(gl, 16).unwrap();
		let shadow_atlas = ShadowAtlas::new(gl, 16, 8).unwrap();
		let mut scissor_result_list = Vec::new();
		for is_atlas in [false, true] {
			unsafe {
				crate::core::glstatecache::enable(gl, glow::SCISSOR_TEST);
				crate::core::glstatecache::scissor(gl, 0, 0, 8, 8);
			}
			if is_atlas {
				shadow_atlas.begin_render(gl);
			}
			else {
				shadow_map.begin_render(gl);
			}
			scissor_result_list.push(unsafe { glow::HasContext::is_enabled(gl.get_glow_context_unchecked(), glow::SCISSOR_TEST) });
		}
		assert_eq!(scissor_result_list, vec![false, false], "begin_render 가 가위 시험을 끄지 않았다 (ShadowMap, ShadowAtlas)");
	}
}
