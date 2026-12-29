//==============================================================================
//! 그래픽.
//! - GL 컨텍스트로 출력하는 렌더러. 원본(WebGL2)과 같은 셰이더와 같은 상태 모델을 쓴다.
//! - Canvas2D 시절의 좌표계(좌상 원점, 픽셀 단위)와 상태 모델(변환/알파 스택)을 그대로 재현한다.
//! - 모든 드로우는 draw_vertices() 한 지점으로 수렴한다. 단색 도형도 1x1 흰색 텍스처로 텍스처 경로와 통일.
//! - 클리핑은 스텐실 버퍼 기반. 텍스트는 문자열 텍스처로 구워 출력.
//! - 묶어 그리기(기본 켬): 같은 텍스처를 잇달아 그리면 정점을 CPU 에서 변환해 모았다가 한 번에 그린다.
//!   원본과 같은 묶음 셰이더로 정점마다 색과 틴트를 실어, 틴트가 걸린 그리기도 묶는다. 클립 영역 기록은 묶지 않는다.
//!   블렌드, 클립, 파티클 그리기, 프레임 끝에서 모은 것을 먼저 내보낸다(flush_batch). 원본도 기본으로 켠다. (setSpriteBatchingEnabled)
//! - 화면 밖 거르기(기본 켬): NodeTree 가 노드를 그리기 전에 is_local_rect_visible 로 묻는다. 원본도 기본으로 켜고 WorldNode 가 같은 함수로 묻는다. (setCullingEnabled)
//! - 셰이더 바꿔 끼우기(set_shader_program_override): ShaderSprite 같은 효과가 기본 프로그램 대신 제 프로그램으로 그린다. 바꿔 끼운 동안은 묶지 않는다.
//!   바꿔 끼울 프로그램은 resolve_shader_program 이 이름으로 담아 두고, 어트리뷰트 위치를 기본 프로그램과 같게 고정해 기본 버텍스 어레이를 같이 쓴다.
//! - 마지막으로 건 셰이더 프로그램과 텍스처 유닛 0 의 텍스처를 기억해, 같은 것을 다시 거는 GL 호출을 건너뛴다. (원본도 같다)
//!   restore_render_state 와 프레임의 시작과 끝에는 잊고 다음에 다시 건다.
//! - 밉맵 단계 보정(set_image_mipmap_bias)은 기본, 묶음, 파티클 셰이더의 textureLodBias 유니폼으로 건다. 바꿔 끼운 셰이더는 그 유니폼이 있으면 받는다. (원본과 같음)
//! - 글자 방향(set_text_direction, 원본 setTextDirection)은 상태에 들고, 구운 문자열을 그 문단 방향으로 모양 짓는다. (textshaping.rs 의 양방향 정렬과 모양 짓기)
//! - 블렌드 모드 26 가지(원본과 같음): 13 가지는 고정 블렌딩, 13 가지는 그릴 영역 아래를 지금 프레임버퍼에서 떠 와 W3C 공식대로 셰이더로 섞는다.
//!   Multiply 는 기본 프레임버퍼에서는 고정 블렌딩, 렌더 타겟에 그릴 때는 셰이더로 섞는다. (바탕이 반투명하면 고정 블렌딩이 W3C 식과 달라서, 원본과 같음)
//!   셰이더 글은 원본과 한 글자도 다르지 않다. 바꿔 끼운 셰이더는 덧그림 칸(데스크탑은 늘 RGBA16F, 웹은 원본처럼 EXT_color_buffer_float 가 있을 때 RGBA16F)에 먼저 그리고 섞어 옮긴다.
//! - 기본 프레임버퍼에 그릴 때는 알파를 쓰지 않는다(apply_color_mask). 원본과 웹은 캔버스가 alpha: false 라 화면 알파가 늘 1 인데, 데스크탑 기본 프레임버퍼는 알파가 있어
//!   알파를 낮추는 모드 뒤에 DST_ALPHA 를 쓰는 모드와 셰이더 섞기가 웹과 달랐다. 렌더 타겟에는 알파도 쓴다.
//==============================================================================
use crate::core::glcontext::{GlContext, ReadSource};
use crate::core::graphicsdevice::{BlitDescriptor, BufferDescriptor, BufferKind, BufferUpdate, MipmapFilter, RenderTargetAttachment, RenderTargetDescriptor, SamplerDescriptor, SurfaceDescriptor, SurfaceHandle, TextureData, TextureDescriptor, TextureFormat, VertexFormat, VertexInputBuilder, WrapMode};
use crate::base::color::Color;
use crate::base::lineargradient::LinearGradient;
use crate::base::math;
use crate::base::rect::Rect;
use crate::base::transformmatrix::TransformMatrix;
use crate::base::vector2::Vector2;
use crate::core::dynamicatlas::{read_atlas_minimum_scale, read_atlas_padding, DynamicAtlas, DynamicAtlasEntry};
use crate::core::image::Image;
use crate::core::imagetexturecache::ImageTextureCache;
use crate::core::polylinestroke::PolylineStroke;
use crate::core::reachableprogram::{self, ReachablePrograms};
use crate::core::backdropblurrenderer::{BackdropBlurRenderer, BackdropBlurSource, BACKDROP_BLUR_IDENTITY_SIGMA};
use crate::core::shaderprogram::ShaderProgram;
use crate::core::textshaping::ShapingDirection;
use crate::core::textstringtexturecache::{TextDrawKind, TextEntry, TextMetrics, TextStringTextureCache};
use glow::HasContext;
use crate::core::gluniform::GlUniformF64;
use std::any::Any;
use std::collections::HashMap;
use std::rc::Rc;
use crate::core::component::Component;
use crate::core::node::worldnode::NodeTransform;

/// GL 객체 타입. (데스크탑은 glow::Native*, 웹은 WebGL 객체. glow 컨텍스트가 정한 것을 그대로 쓴다)
pub type GlTexture = <glow::Context as glow::HasContext>::Texture;
/// GL 버퍼 객체. (버텍스 버퍼 같은 것)
pub type GlBuffer = <glow::Context as glow::HasContext>::Buffer;
/// GL 버텍스 어레이 객체.
pub type GlVertexArray = <glow::Context as glow::HasContext>::VertexArray;
/// GL 셰이더 프로그램 객체.
pub type GlProgram = <glow::Context as glow::HasContext>::Program;
/// GL 셰이더 객체. (버텍스나 프래그먼트 셰이더 하나)
pub type GlShader = <glow::Context as glow::HasContext>::Shader;
/// GL 유니폼 위치. (데스크탑은 정수 하나를 감싼 값, 웹은 WebGL 위치 객체)
pub type GlUniformLocation = <glow::Context as glow::HasContext>::UniformLocation;
/// GL 프레임버퍼 객체. (렌더 타겟)
pub type GlFramebuffer = <glow::Context as glow::HasContext>::Framebuffer;

//==============================================================================
// 전역 상수 목록.
//==============================================================================
/// 거리장 글자를 뜻하는 틴트 알파. (셰이더는 -1.5 보다 작은지로 가른다. -1 은 묶음 셰이더의 정점 색 쿼드. 가장자리를 더 부드럽게 하는 폭은 여기서 뺀다)
const DISTANCE_FIELD_TINT_ALPHA: f64 = -2.0;

/// 거리장 글자의 덮인 정도 함수. (기본, 묶음, 셰이더 섞기 프래그먼트 셰이더가 같이 쓴다, 원본과 같은 글)
/// - distanceValue 는 거리장 텍셀 값(윤곽이 0.5), distanceParameter 는 틴트 자리에 실은 네 값이다. (write_distance_field_text_quads)
///   빨강과 초록은 0 에서 1 까지의 거리를 텍스처 좌표로 적은 것, 파랑은 가장자리를 바깥으로 옮기는 거리, 알파는 -2 에서 부드러운 폭을 뺀 것. (둘 다 거리장 값)
/// - 화면 화소 하나가 거리장에서 얼마인지를 텍스처 좌표의 미분으로 셈해(넓이의 제곱근이라 회전해도 같다), 옮긴 윤곽 둘레 화소 하나와 부드러운 폭으로 가장자리를 세운다.
/// - 가장자리 폭의 바깥 끝이 거리장이 담는 거리를 넘으면 칸이 네모로 드러난다. 그래서 옮기는 거리를 먼저 그 안으로 자르고, 부드러운 폭은 남은 거리까지만 쓴다.
/// - 셰이더 글에 concat! 으로 끼우려고 글자 그대로 내는 매크로로 둔다.
macro_rules! distance_field_function_source {
	() => {
"float calculateDistanceFieldCoverage(float distanceValue, vec4 distanceParameter, vec2 horizontalDelta, vec2 verticalDelta) {
	vec2 horizontalStep = horizontalDelta / distanceParameter.rg;
	vec2 verticalStep = verticalDelta / distanceParameter.rg;
	float pixelStep = clamp(sqrt(abs(horizontalStep.x * verticalStep.y - horizontalStep.y * verticalStep.x)), 0.0001, 1.0);
	float offsetLimit = 0.5 - pixelStep * 0.5;
	float edgeOffset = clamp(distanceParameter.b, -offsetLimit, offsetLimit);
	float softness = max(-2.0 - distanceParameter.a, 0.0);
	float screenRange = 1.0 / min(pixelStep + softness, 1.0 - abs(edgeOffset) * 2.0);
	return clamp((distanceValue - 0.5 + edgeOffset) * screenRange + 0.5, 0.0, 1.0);
}
"
	};
}

/// 버텍스 셰이더. (픽셀 좌표 → 클립 좌표)
const VERTEXSHADER_SOURCE: &str = "#version 300 es
in vec2 vertexPosition;
in vec2 vertexTextureCoordinate;
uniform mat3 projectionMatrix;
uniform mat3 modelMatrix;
out vec2 fragmentTextureCoordinate;
void main() {
	vec3 transformedPosition = projectionMatrix * (modelMatrix * vec3(vertexPosition, 1.0));
	gl_Position = vec4(transformedPosition.xy, 0.0, 1.0);
	fragmentTextureCoordinate = vertexTextureCoordinate;
}
";

/// 프래그먼트 셰이더. (프리멀티플라이드 알파 출력)
/// - 단색 도형은 1x1 흰색 텍스처를 바인드해 같은 경로로 처리한다.
/// - tintColor 는 이미지 실루엣(알파) 안쪽에만 색을 덮는 틴트. (alpha 0 이면 비활성)
/// - tintColor 의 알파가 -2 이하면 거리장 글자다. (네 칸의 뜻은 distance_field_function_source, 틴트는 mainColor 에 미리 곱해 둔다)
const FRAGMENTSHADER_SOURCE: &str = concat!("#version 300 es
precision highp float;
in vec2 fragmentTextureCoordinate;
uniform sampler2D mainTexture;
uniform vec4 mainColor;
uniform vec4 tintColor;
uniform float globalAlpha;
uniform float textureLodBias;
out vec4 outputColor;
", distance_field_function_source!(), "
void main() {
	vec4 textureColor = texture(mainTexture, fragmentTextureCoordinate, textureLodBias);
	vec2 horizontalDelta = dFdx(fragmentTextureCoordinate);
	vec2 verticalDelta = dFdy(fragmentTextureCoordinate);
	vec3 tintedColor = mix(textureColor.rgb, tintColor.rgb * textureColor.a, tintColor.a);
	if (tintColor.a < -1.5) {
		textureColor = vec4(calculateDistanceFieldCoverage(textureColor.a, tintColor, horizontalDelta, verticalDelta));
		tintedColor = textureColor.rgb;
	}
	float finalAlpha = textureColor.a * mainColor.a * globalAlpha;
	vec3 finalColor = tintedColor * mainColor.rgb * mainColor.a * globalAlpha;
	outputColor = vec4(finalColor, finalAlpha);
}
");

/// 파티클 배치 버텍스 셰이더. (정점마다 색을 실어 한 번의 드로우로 수백 개를 그린다)
const PARTICLE_VERTEXSHADER_SOURCE: &str = "#version 300 es
in vec2 vertexPosition;
in vec2 vertexTextureCoordinate;
in vec4 vertexColor;
uniform mat3 projectionMatrix;
uniform mat3 modelMatrix;
out vec2 fragmentTextureCoordinate;
out vec4 fragmentColor;
void main() {
	vec3 transformedPosition = projectionMatrix * (modelMatrix * vec3(vertexPosition, 1.0));
	gl_Position = vec4(transformedPosition.xy, 0.0, 1.0);
	fragmentTextureCoordinate = vertexTextureCoordinate;
	fragmentColor = vertexColor;
}
";

/// 파티클 배치 프래그먼트 셰이더. (프리멀티플라이드 알파 출력)
const PARTICLE_FRAGMENTSHADER_SOURCE: &str = "#version 300 es
precision highp float;
in vec2 fragmentTextureCoordinate;
in vec4 fragmentColor;
uniform sampler2D mainTexture;
uniform float globalAlpha;
uniform float textureLodBias;
out vec4 outputColor;
void main() {
	vec4 textureColor = texture(mainTexture, fragmentTextureCoordinate, textureLodBias);
	float finalAlpha = textureColor.a * fragmentColor.a * globalAlpha;
	vec3 finalColor = textureColor.rgb * fragmentColor.rgb * fragmentColor.a * globalAlpha;
	outputColor = vec4(finalColor, finalAlpha);
}
";

/// 묶어 그리기의 자르기 사각형 표 칸 수. (0 번은 자르지 않는 칸, 차면 그때까지 쌓인 것을 그린다, 원본과 같음)
const BATCH_CLIP_SLOT_CAPACITY: usize = 32;

/// 묶어 그리기의 텍스처 칸 수 상한. (기기의 MAX_TEXTURE_IMAGE_UNITS 와 이 값 가운데 작은 것, PixiJS 와 같은 16, 원본과 같음)
const BATCH_TEXTURE_SLOT_LIMIT: usize = 16;
/// 묶음에 남겨 둘 수 있는 UI 뒤 흐림 결과 수. (넘으면 묶음을 먼저 그린다, 결과 칸이 끝없이 늘지 않게, 원본 BACKDROP_BLUR_PENDING_RESULT_LIMIT)
const BACKDROP_BLUR_PENDING_RESULT_LIMIT: u32 = 16;

/// 자르지 않는 칸의 사각형 끝. (디바이스 픽셀, f32 로 정확한 2^24)
const BATCH_UNCLIPPED_EXTENT: f32 = 16777216.0;

/// 셰이더 자르기 경계가 화소 경계(또는 화소 가운데)에 놓였다고 보는 차이. (디바이스 픽셀, 변환 셈의 오차만 받는다)
const CLIP_EDGE_EPSILON: f64 = 1.0 / 256.0;

//==============================================================================
/// 자르기 경계가 화소 가운데(정수 + 0.5)에 걸쳤는지. (래스터 동점 규칙이 기기마다 다를 수 있는 자리)
//==============================================================================
fn is_clip_edge_on_pixel_center(edge: f64) -> bool {
	let fraction = edge - edge.floor();
	(fraction - 0.5).abs() < CLIP_EDGE_EPSILON
}

//==============================================================================
/// 둥근 흐림 판 가리기의 덮임이 0 이 되는 화소 거리. (덮임 1 - smoothstep(-0.75, 0.75, 거리), 이 거리 이상인 화소는 깔지 않는다, 원본 BACKDROP_BLUR_COVERAGE_EDGE_DISTANCE)
//==============================================================================
const BACKDROP_BLUR_COVERAGE_EDGE_DISTANCE: f64 = 0.75;

//==============================================================================
/// 둥근 흐림 판 가리기의 화소 거리. (BackdropBlurRenderer 가 셰이더에서 재는 둥근 네모 덮임과 같은 셈, 덮임은 1 - smoothstep(-0.75, 0.75, 거리), 원본 measureRoundRectPixelDistance)
///
/// # 인자
/// - `mask_shape_list`: 가리기 값 11 개. (localFromPixel 행렬 가로 행 둘, localOffset 둘, 둥근 네모 가운데 둘과 반 크기 둘, 모서리 반지름)
/// - `pixel_x`, `pixel_y`: 화소 가운데의 영역 텍셀 자리. (아래 줄이 0)
///
/// # 돌려줌
/// 화소 거리. (둥근 네모 밖이 양수, BACKDROP_BLUR_COVERAGE_EDGE_DISTANCE 이상이면 덮임 0)
//==============================================================================
fn measure_round_rect_pixel_distance(mask_shape_list: &[f64; 11], pixel_x: f64, pixel_y: f64) -> f64 {
	let local_x = mask_shape_list[0] * pixel_x + mask_shape_list[1] * pixel_y + mask_shape_list[4];
	let local_y = mask_shape_list[2] * pixel_x + mask_shape_list[3] * pixel_y + mask_shape_list[5];
	let center_offset_x = local_x - mask_shape_list[6];
	let center_offset_y = local_y - mask_shape_list[7];
	let radius = mask_shape_list[10];
	let corner_offset_x = center_offset_x.abs() - (mask_shape_list[8] - radius);
	let corner_offset_y = center_offset_y.abs() - (mask_shape_list[9] - radius);
	let outside_x = corner_offset_x.max(0.0);
	let outside_y = corner_offset_y.max(0.0);
	let local_distance = (outside_x * outside_x + outside_y * outside_y).sqrt() + corner_offset_x.max(corner_offset_y).min(0.0) - radius;
	let mut normal_x = 0.0;
	let mut normal_y = 1.0;
	if corner_offset_x > 0.0 && corner_offset_y > 0.0 {
		let corner_length = (corner_offset_x * corner_offset_x + corner_offset_y * corner_offset_y).sqrt();
		normal_x = corner_offset_x / corner_length;
		normal_y = corner_offset_y / corner_length;
	}
	else if corner_offset_x > corner_offset_y {
		normal_x = 1.0;
		normal_y = 0.0;
	}
	if center_offset_x < 0.0 {
		normal_x = -normal_x;
	}
	if center_offset_y < 0.0 {
		normal_y = -normal_y;
	}
	let gradient_x = mask_shape_list[0] * normal_x + mask_shape_list[2] * normal_y;
	let gradient_y = mask_shape_list[1] * normal_x + mask_shape_list[3] * normal_y;
	local_distance / (gradient_x * gradient_x + gradient_y * gradient_y).sqrt()
}

//==============================================================================
/// 직선과 축에 맞는 상자의 교차 구간. (직선은 기준 + t x 방향, 구간은 t 로, 원본 intersectLineWithBox)
///
/// # 인자
/// - `base_x`, `base_y`: 기준.
/// - `direction_x`, `direction_y`: 방향.
/// - `minimum_x`, `minimum_y`, `maximum_x`, `maximum_y`: 상자.
///
/// # 돌려줌
/// 만나면 (처음 t, 끝 t).
//==============================================================================
fn intersect_line_with_box(base_x: f64, base_y: f64, direction_x: f64, direction_y: f64, minimum_x: f64, minimum_y: f64, maximum_x: f64, maximum_y: f64) -> Option<(f64, f64)> {
	let mut start_t = f64::NEG_INFINITY;
	let mut end_t = f64::INFINITY;
	if direction_x == 0.0 {
		if base_x < minimum_x || base_x > maximum_x {
			return None;
		}
	}
	else {
		let first_t = (minimum_x - base_x) / direction_x;
		let second_t = (maximum_x - base_x) / direction_x;
		start_t = start_t.max(first_t.min(second_t));
		end_t = end_t.min(first_t.max(second_t));
	}
	if direction_y == 0.0 {
		if base_y < minimum_y || base_y > maximum_y {
			return None;
		}
	}
	else {
		let first_t = (minimum_y - base_y) / direction_y;
		let second_t = (maximum_y - base_y) / direction_y;
		start_t = start_t.max(first_t.min(second_t));
		end_t = end_t.min(first_t.max(second_t));
	}
	if !(start_t <= end_t) {
		return None;
	}
	Some((start_t, end_t))
}

//==============================================================================
/// 둥근 흐림 판이 덮는 화소 구간 찾기. (영역 한 줄에서 가리기 덮임이 0 보다 큰 화소, 곧 화소 거리가 BACKDROP_BLUR_COVERAGE_EDGE_DISTANCE 보다 작은 화소의 처음과 끝, 원본 findRoundRectCoveredSpan)
/// - 둥근 네모를 그 거리만큼 넉넉히 넓힌 꼴(가로로 넓힌 상자, 세로로 넓힌 상자, 귀퉁이 원 넷, 덮임이 0 보다 큰 화소를 모두 품는다)과 줄이 만나는 구간에서 시작해
///   양 끝에서 안으로 화소마다 거리를 재며 좁힌다. (축에 맞고 축 배율이 같은 판은 거의 좁힐 일이 없다)
/// - 두 엔진이 같은 64 비트 셈으로 같은 구간을 얻는다.
///
/// # 인자
/// - `mask_shape_list`: 가리기 값 11 개. (measure_round_rect_pixel_distance)
/// - `region_width`: 영역 폭. (화소)
/// - `pixel_y`: 줄 가운데의 영역 텍셀 세로 자리. (아래 줄이 0)
///
/// # 돌려줌
/// (처음 화소, 끝 화소 다음). 없으면 둘이 같다.
//==============================================================================
fn find_round_rect_covered_span(mask_shape_list: &[f64; 11], region_width: i32, pixel_y: f64) -> (i32, i32) {
	let direction_x = mask_shape_list[0];
	let direction_y = mask_shape_list[2];
	let base_x = mask_shape_list[1] * pixel_y + mask_shape_list[4];
	let base_y = mask_shape_list[3] * pixel_y + mask_shape_list[5];
	let center_x = mask_shape_list[6];
	let center_y = mask_shape_list[7];
	let half_width = mask_shape_list[8];
	let half_height = mask_shape_list[9];
	let radius = mask_shape_list[10];
	let inner_half_width = half_width - radius;
	let inner_half_height = half_height - radius;
	// 화소 거리 한도를 그리는 좌표로 바꾼 넓힘. (가로 변, 세로 변은 그 축의 배율, 귀퉁이는 배율의 가장 큰 값을 넘는 행렬 크기)
	let expand_x = BACKDROP_BLUR_COVERAGE_EDGE_DISTANCE * (mask_shape_list[0] * mask_shape_list[0] + mask_shape_list[1] * mask_shape_list[1]).sqrt();
	let expand_y = BACKDROP_BLUR_COVERAGE_EDGE_DISTANCE * (mask_shape_list[2] * mask_shape_list[2] + mask_shape_list[3] * mask_shape_list[3]).sqrt();
	let expand_corner = BACKDROP_BLUR_COVERAGE_EDGE_DISTANCE * (mask_shape_list[0] * mask_shape_list[0] + mask_shape_list[1] * mask_shape_list[1] + mask_shape_list[2] * mask_shape_list[2] + mask_shape_list[3] * mask_shape_list[3]).sqrt();
	let mut start_t = f64::INFINITY;
	let mut end_t = f64::NEG_INFINITY;
	if let Some((first_t, second_t)) = intersect_line_with_box(base_x, base_y, direction_x, direction_y, center_x - half_width - expand_x, center_y - inner_half_height, center_x + half_width + expand_x, center_y + inner_half_height) {
		start_t = start_t.min(first_t);
		end_t = end_t.max(second_t);
	}
	if let Some((first_t, second_t)) = intersect_line_with_box(base_x, base_y, direction_x, direction_y, center_x - inner_half_width, center_y - half_height - expand_y, center_x + inner_half_width, center_y + half_height + expand_y) {
		start_t = start_t.min(first_t);
		end_t = end_t.max(second_t);
	}
	let corner_radius = radius + expand_corner;
	let direction_length_squared = direction_x * direction_x + direction_y * direction_y;
	for corner_index in 0..4 {
		let offset_x = base_x - (if corner_index % 2 == 0 { center_x - inner_half_width } else { center_x + inner_half_width });
		let offset_y = base_y - (if corner_index < 2 { center_y - inner_half_height } else { center_y + inner_half_height });
		let half_linear = offset_x * direction_x + offset_y * direction_y;
		let constant = offset_x * offset_x + offset_y * offset_y - corner_radius * corner_radius;
		let discriminant = half_linear * half_linear - direction_length_squared * constant;
		if discriminant > 0.0 {
			let root = discriminant.sqrt();
			start_t = start_t.min((-half_linear - root) / direction_length_squared);
			end_t = end_t.max((-half_linear + root) / direction_length_squared);
		}
	}
	if !(start_t <= end_t) {
		return (0, 0);
	}
	let mut first_column = (start_t - 0.5).ceil().max(0.0);
	let mut last_column = (end_t - 0.5).floor().min((region_width - 1) as f64);
	while first_column <= last_column && measure_round_rect_pixel_distance(mask_shape_list, first_column + 0.5, pixel_y) >= BACKDROP_BLUR_COVERAGE_EDGE_DISTANCE {
		first_column += 1.0;
	}
	while last_column >= first_column && measure_round_rect_pixel_distance(mask_shape_list, last_column + 0.5, pixel_y) >= BACKDROP_BLUR_COVERAGE_EDGE_DISTANCE {
		last_column -= 1.0;
	}
	if first_column > last_column {
		return (0, 0);
	}
	(first_column as i32, last_column as i32 + 1)
}

//==============================================================================
/// 묶음 정점 배열의 삼각형이 사각형에 닿는지. (정점은 BATCH_FLOATS_PER_VERTEX 간격, 앞 둘이 화면 화소 자리, 삼각형마다 경계 상자로 본다, 원본 isVertexDataOverlappingRect)
/// - 경계 상자가 사각형과 변만 맞닿으면 닿지 않는다고 본다. (그 삼각형은 사각형 안의 화소 표본을 덮지 않는다)
/// - 셋으로 나누어떨어지지 않는 남은 정점은 닿는다고 본다.
//==============================================================================
fn is_vertex_data_overlapping_rect(vertex_data: &[f32], vertex_offset: usize, vertex_count: usize, left_x: f32, top_y: f32, right_x: f32, bottom_y: f32) -> bool {
	let triangle_count = vertex_count / 3;
	if triangle_count * 3 != vertex_count {
		return true;
	}
	let mut offset = vertex_offset * BATCH_FLOATS_PER_VERTEX;
	for _ in 0..triangle_count {
		let first_x = vertex_data[offset];
		let first_y = vertex_data[offset + 1];
		let second_x = vertex_data[offset + BATCH_FLOATS_PER_VERTEX];
		let second_y = vertex_data[offset + BATCH_FLOATS_PER_VERTEX + 1];
		let third_x = vertex_data[offset + BATCH_FLOATS_PER_VERTEX * 2];
		let third_y = vertex_data[offset + BATCH_FLOATS_PER_VERTEX * 2 + 1];
		offset += BATCH_FLOATS_PER_VERTEX * 3;
		let minimum_x = first_x.min(second_x).min(third_x);
		let maximum_x = first_x.max(second_x).max(third_x);
		let minimum_y = first_y.min(second_y).min(third_y);
		let maximum_y = first_y.max(second_y).max(third_y);
		if maximum_x > left_x && minimum_x < right_x && maximum_y > top_y && minimum_y < bottom_y {
			return true;
		}
	}
	false
}

/// 묶어 그리기 버텍스 셰이더. (정점은 쌓을 때 이미 디바이스 픽셀 좌표로 바꿔 둔다, 원본과 같음)
/// - vertexSlot.x 는 텍스처 칸 번호, vertexSlot.y 는 자르기 사각형 표의 칸 번호다. (텍스처와 축에 맞는 자르기가 바뀌어도 묶음이 이어진다)
/// - 표 칸 수는 BATCH_CLIP_SLOT_CAPACITY 와 같다.
const BATCH_VERTEXSHADER_SOURCE: &str = "#version 300 es
in vec2 vertexPosition;
in vec2 vertexTextureCoordinate;
in vec4 vertexColor;
in vec4 vertexTintColor;
in vec2 vertexSlot;
uniform mat3 projectionMatrix;
uniform vec4 clipRectList[32];
out vec2 fragmentTextureCoordinate;
out vec4 fragmentColor;
out vec4 fragmentTintColor;
flat out int fragmentTextureSlot;
flat out vec4 fragmentClipRect;
flat out float fragmentParticleAlpha;
void main() {
	vec3 transformedPosition = projectionMatrix * vec3(vertexPosition, 1.0);
	gl_Position = vec4(transformedPosition.xy, 0.0, 1.0);
	fragmentTextureCoordinate = vertexTextureCoordinate;
	fragmentColor = vertexColor;
	fragmentTintColor = vertexTintColor;
	fragmentTextureSlot = int(vertexSlot.x + 0.5);
	fragmentClipRect = clipRectList[int(vertexSlot.y + 0.5)];
	fragmentParticleAlpha = vertexTintColor.a < 0.0 && vertexTintColor.a > -1.5 ? vertexTintColor.r : -1.0;
}
";

//==============================================================================
/// 묶어 그리기 프래그먼트 셰이더 글 짓기. (기본 셰이더와 같은 셈. 정점 색은 mainColor.rgb * mainColor.a * globalAlpha 와 mainColor.a * globalAlpha, 원본 createBatchFragmentShaderSource 와 같은 글)
/// - 텍스처는 칸 수만큼의 샘플러 배열에 묶고 칸 번호로 고른다. (GLSL ES 3.00 은 샘플러 배열을 상수로만 짚을 수 있어 칸마다 갈래를 둔다, PixiJS 와 같은 꼴)
/// - 자르기는 화소 가운데(gl_FragCoord)를 디바이스 픽셀로 옮겨 사각형 [왼쪽, 오른쪽) x [위, 아래) 밖이면 버린다. (스텐실에 사각형을 그려 자른 것과 화소까지 같다)
/// - 틴트 알파가 -1 인 정점은 정점 색 쿼드(draw_colored_quads)다. 정점 색은 곱하지 않은 색 그대로, 틴트 빨강 칸에 전역 알파를 싣고 파티클 셰이더와 같은 식으로 셈한다.
/// - 틴트 알파가 -2 이하인 정점은 거리장 글자다. 틴트 네 칸에 거리장이 담는 거리와 굵기, 부드러움을 싣는다. (distance_field_function_source)
//==============================================================================
fn create_batch_fragment_shader_source(texture_slot_count: usize) -> String {
	let mut texture_sample_source = String::new();
	for slot_index in 0..texture_slot_count {
		let branch_source = if slot_index == 0 {
			format!("if (fragmentTextureSlot == {})", slot_index)
		}
		else if slot_index == texture_slot_count - 1 {
			String::from("else")
		}
		else {
			format!("else if (fragmentTextureSlot == {})", slot_index)
		};
		texture_sample_source.push_str(&format!("\t{} {{\n\t\ttextureColor = texture(mainTextureList[{}], fragmentTextureCoordinate, textureLodBias);\n\t}}\n", branch_source, slot_index));
	}
	format!(
		"#version 300 es
precision highp float;
in vec2 fragmentTextureCoordinate;
in vec4 fragmentColor;
in vec4 fragmentTintColor;
flat in int fragmentTextureSlot;
flat in vec4 fragmentClipRect;
flat in float fragmentParticleAlpha;
uniform sampler2D mainTextureList[{}];
uniform float textureLodBias;
uniform float framebufferHeight;
out vec4 outputColor;
{}
void main() {{
	vec2 horizontalDelta = dFdx(fragmentTextureCoordinate);
	vec2 verticalDelta = dFdy(fragmentTextureCoordinate);
	vec2 devicePosition = vec2(gl_FragCoord.x, framebufferHeight - gl_FragCoord.y);
	if (devicePosition.x < fragmentClipRect.x || devicePosition.y < fragmentClipRect.y || devicePosition.x >= fragmentClipRect.z || devicePosition.y >= fragmentClipRect.w) {{
		discard;
	}}
	vec4 textureColor = vec4(0.0);
{}	if (fragmentTintColor.a < -1.5) {{
		outputColor = fragmentColor * calculateDistanceFieldCoverage(textureColor.a, fragmentTintColor, horizontalDelta, verticalDelta);
		return;
	}}
	if (fragmentParticleAlpha >= 0.0) {{
		float finalAlpha = textureColor.a * fragmentColor.a * fragmentParticleAlpha;
		vec3 finalColor = textureColor.rgb * fragmentColor.rgb * fragmentColor.a * fragmentParticleAlpha;
		outputColor = vec4(finalColor, finalAlpha);
		return;
	}}
	vec3 tintedColor = mix(textureColor.rgb, fragmentTintColor.rgb * textureColor.a, fragmentTintColor.a);
	outputColor = vec4(tintedColor * fragmentColor.rgb, textureColor.a * fragmentColor.a);
}}
",
		texture_slot_count, distance_field_function_source!(), texture_sample_source
	)
}

/// 셰이더 섞기 함수. (고정 블렌딩으로 안 되는 블렌드 모드에서 그릴 영역 아래와 섞는다, 원본과 같은 글)
/// - backdropTexture 는 그리기 직전에 지금 프레임버퍼에서 그릴 영역만 떠 온 것이다. (프레임버퍼와 같은 크기와 형식, 프리멀티플라이드)
/// - 공식은 W3C Compositing and Blending Level 1 (https://www.w3.org/TR/compositing-1/, 2024-03-21 후보 권고안) 그대로다.
///   10.1 분리 섞기: multiply = Cb x Cs, overlay = HardLight(Cs, Cb), darken = min, lighten = max, color-dodge, color-burn, hard-light, soft-light (D(Cb) 포함), difference, exclusion.
///   10.2 비분리 섞기: hue, saturation, color, luminosity. (Lum = 0.3 R + 0.59 G + 0.11 B, ClipColor, SetLum, Sat, SetSat)
///   섞은 색은 범위로 자른다. (10 장 "The result of the mixing formula must be clamped")
/// - 6 장 일반식대로 Cs' = (1 - αb) x Cs + αb x B(Cb, Cs) 로 섞은 색을 (Cs' x αs, αs) 로 내보내고,
///   그 뒤 source-over 합성 co = cs' + cb x (1 - αs) 는 고정 블렌딩(ONE, ONE_MINUS_SRC_ALPHA)이 한다.
/// - blendModeIndex 는 BlendMode::get_shader_blend_mode_index 의 번호다. Multiply 는 렌더 타겟에 그릴 때만 MULTIPLY_SHADER_BLEND_MODE_INDEX 로 섞는다.
/// - 아래 두 셰이더 글에 concat! 으로 끼우려고 글자 그대로 내는 매크로로 둔다.
macro_rules! blend_function_source {
	() => {
"uniform highp sampler2D backdropTexture;
uniform int blendModeIndex;

float blendColorDodge(float backdropValue, float sourceValue) {
	if (backdropValue == 0.0) {
		return 0.0;
	}
	if (sourceValue == 1.0) {
		return 1.0;
	}
	return min(1.0, backdropValue / (1.0 - sourceValue));
}

float blendColorBurn(float backdropValue, float sourceValue) {
	if (backdropValue == 1.0) {
		return 1.0;
	}
	if (sourceValue == 0.0) {
		return 0.0;
	}
	return 1.0 - min(1.0, (1.0 - backdropValue) / sourceValue);
}

float blendHardLight(float backdropValue, float sourceValue) {
	if (sourceValue <= 0.5) {
		return backdropValue * 2.0 * sourceValue;
	}
	float screenValue = 2.0 * sourceValue - 1.0;
	return backdropValue + screenValue - backdropValue * screenValue;
}

float blendSoftLight(float backdropValue, float sourceValue) {
	if (sourceValue <= 0.5) {
		return backdropValue - (1.0 - 2.0 * sourceValue) * backdropValue * (1.0 - backdropValue);
	}
	float darkenedValue = sqrt(backdropValue);
	if (backdropValue <= 0.25) {
		darkenedValue = ((16.0 * backdropValue - 12.0) * backdropValue + 4.0) * backdropValue;
	}
	return backdropValue + (2.0 * sourceValue - 1.0) * (darkenedValue - backdropValue);
}

float getLuminosity(vec3 color) {
	return 0.3 * color.r + 0.59 * color.g + 0.11 * color.b;
}

vec3 clipColor(vec3 color) {
	float luminosity = getLuminosity(color);
	float minimumValue = min(min(color.r, color.g), color.b);
	float maximumValue = max(max(color.r, color.g), color.b);
	vec3 clippedColor = color;
	if (minimumValue < 0.0) {
		clippedColor = luminosity + (clippedColor - luminosity) * luminosity / (luminosity - minimumValue);
	}
	if (maximumValue > 1.0) {
		clippedColor = luminosity + (clippedColor - luminosity) * (1.0 - luminosity) / (maximumValue - luminosity);
	}
	return clippedColor;
}

vec3 setLuminosity(vec3 color, float luminosity) {
	float luminosityDelta = luminosity - getLuminosity(color);
	return clipColor(color + luminosityDelta);
}

float getSaturation(vec3 color) {
	return max(max(color.r, color.g), color.b) - min(min(color.r, color.g), color.b);
}

vec3 setSaturation(vec3 color, float saturation) {
	float minimumValue = min(min(color.r, color.g), color.b);
	float maximumValue = max(max(color.r, color.g), color.b);
	if (maximumValue > minimumValue) {
		return (color - minimumValue) * saturation / (maximumValue - minimumValue);
	}
	return vec3(0.0);
}

vec3 blendColors(vec3 backdropColor, vec3 sourceColor) {
	if (blendModeIndex == 1) {
		return min(backdropColor, sourceColor);
	}
	if (blendModeIndex == 2) {
		return max(backdropColor, sourceColor);
	}
	if (blendModeIndex == 3) {
		return vec3(blendHardLight(sourceColor.r, backdropColor.r), blendHardLight(sourceColor.g, backdropColor.g), blendHardLight(sourceColor.b, backdropColor.b));
	}
	if (blendModeIndex == 4) {
		return vec3(blendColorDodge(backdropColor.r, sourceColor.r), blendColorDodge(backdropColor.g, sourceColor.g), blendColorDodge(backdropColor.b, sourceColor.b));
	}
	if (blendModeIndex == 5) {
		return vec3(blendColorBurn(backdropColor.r, sourceColor.r), blendColorBurn(backdropColor.g, sourceColor.g), blendColorBurn(backdropColor.b, sourceColor.b));
	}
	if (blendModeIndex == 6) {
		return vec3(blendHardLight(backdropColor.r, sourceColor.r), blendHardLight(backdropColor.g, sourceColor.g), blendHardLight(backdropColor.b, sourceColor.b));
	}
	if (blendModeIndex == 7) {
		return vec3(blendSoftLight(backdropColor.r, sourceColor.r), blendSoftLight(backdropColor.g, sourceColor.g), blendSoftLight(backdropColor.b, sourceColor.b));
	}
	if (blendModeIndex == 8) {
		return abs(backdropColor - sourceColor);
	}
	if (blendModeIndex == 9) {
		return backdropColor + sourceColor - 2.0 * backdropColor * sourceColor;
	}
	if (blendModeIndex == 10) {
		return setLuminosity(setSaturation(sourceColor, getSaturation(backdropColor)), getLuminosity(backdropColor));
	}
	if (blendModeIndex == 11) {
		return setLuminosity(setSaturation(backdropColor, getSaturation(sourceColor)), getLuminosity(backdropColor));
	}
	if (blendModeIndex == 12) {
		return setLuminosity(sourceColor, getLuminosity(backdropColor));
	}
	if (blendModeIndex == 13) {
		return setLuminosity(backdropColor, getLuminosity(sourceColor));
	}
	if (blendModeIndex == 14) {
		return backdropColor * sourceColor;
	}
	return sourceColor;
}

vec4 blendWithBackdrop(vec4 sourceColor) {
	vec4 backdropColor = texelFetch(backdropTexture, ivec2(gl_FragCoord.xy), 0);
	float sourceAlpha = clamp(sourceColor.a, 0.0, 1.0);
	float backdropAlpha = clamp(backdropColor.a, 0.0, 1.0);
	vec3 straightSourceColor = vec3(0.0);
	if (sourceAlpha > 0.0) {
		straightSourceColor = clamp(sourceColor.rgb / sourceAlpha, 0.0, 1.0);
	}
	vec3 straightBackdropColor = vec3(0.0);
	if (backdropAlpha > 0.0) {
		straightBackdropColor = clamp(backdropColor.rgb / backdropAlpha, 0.0, 1.0);
	}
	vec3 mixedColor = clamp(blendColors(straightBackdropColor, straightSourceColor), 0.0, 1.0);
	vec3 blendedColor = (1.0 - backdropAlpha) * straightSourceColor + backdropAlpha * mixedColor;
	return vec4(blendedColor * sourceAlpha, sourceAlpha);
}
"
	};
}

/// 셰이더 섞기 프래그먼트 셰이더. (기본 셰이더와 같은 색 셈 뒤 그릴 영역 아래와 섞는다, 원본과 같은 글)
const BLEND_FRAGMENTSHADER_SOURCE: &str = concat!("#version 300 es
precision highp float;
in vec2 fragmentTextureCoordinate;
uniform sampler2D mainTexture;
uniform vec4 mainColor;
uniform vec4 tintColor;
uniform float globalAlpha;
uniform float textureLodBias;
out vec4 outputColor;
", distance_field_function_source!(), "
", blend_function_source!(), "
void main() {
	vec4 textureColor = texture(mainTexture, fragmentTextureCoordinate, textureLodBias);
	vec2 horizontalDelta = dFdx(fragmentTextureCoordinate);
	vec2 verticalDelta = dFdy(fragmentTextureCoordinate);
	vec3 tintedColor = mix(textureColor.rgb, tintColor.rgb * textureColor.a, tintColor.a);
	if (tintColor.a < -1.5) {
		textureColor = vec4(calculateDistanceFieldCoverage(textureColor.a, tintColor, horizontalDelta, verticalDelta));
		tintedColor = textureColor.rgb;
	}
	float finalAlpha = textureColor.a * mainColor.a * globalAlpha;
	vec3 finalColor = tintedColor * mainColor.rgb * mainColor.a * globalAlpha;
	outputColor = blendWithBackdrop(vec4(finalColor, finalAlpha));
}
");

/// 파티클 셰이더 섞기 프래그먼트 셰이더. (파티클 셰이더와 같은 색 셈 뒤 그릴 영역 아래와 섞는다, 원본과 같은 글)
const PARTICLE_BLEND_FRAGMENTSHADER_SOURCE: &str = concat!("#version 300 es
precision highp float;
in vec2 fragmentTextureCoordinate;
in vec4 fragmentColor;
uniform sampler2D mainTexture;
uniform float globalAlpha;
uniform float textureLodBias;
out vec4 outputColor;
", blend_function_source!(), "
void main() {
	vec4 textureColor = texture(mainTexture, fragmentTextureCoordinate, textureLodBias);
	float finalAlpha = textureColor.a * fragmentColor.a * globalAlpha;
	vec3 finalColor = textureColor.rgb * fragmentColor.rgb * fragmentColor.a * globalAlpha;
	outputColor = blendWithBackdrop(vec4(finalColor, finalAlpha));
}
");

/// Multiply 를 셰이더로 섞을 때의 번호. (blend_function_source 의 blendModeIndex, 원본 MULTIPLY_SHADER_BLEND_MODE_INDEX)
/// - Multiply 고정 블렌딩(DST_COLOR, ONE_MINUS_SRC_ALPHA)은 바탕이 불투명할 때만 W3C 식과 같다. 바탕 알파가 1 보다 작으면 cs x (1 - αb) 항이 빠지고
///   알파가 바탕 알파로 남는다. 기본 프레임버퍼는 바탕 알파가 늘 1 이라(apply_color_mask) 고정 블렌딩으로 그리고, 렌더 타겟에 그릴 때만 이 번호로 셰이더로 섞는다.
const MULTIPLY_SHADER_BLEND_MODE_INDEX: i32 = 14;

/// 셰이더 섞기로 파티클을 그릴 때 한 번에 그리는 쿼드 수 상한. (서로 겹치지 않는 쿼드끼리 한 번 떠 와 함께 그린다, 겹침을 따질 때 견주는 수)
const SHADER_BLEND_PARTICLE_GROUP_CAPACITY: usize = 32;

/// 버텍스 1개당 float 수. (x, y, u, v)
pub const FLOATS_PER_VERTEX: usize = 4;
/// 파티클 버텍스 1개당 float 수. (x, y, u, v, r, g, b, a)
pub const PARTICLE_FLOATS_PER_VERTEX: usize = 8;
const PARTICLE_VERTEX_CAPACITY: usize = 8192;
/// 묶어 그리기 버텍스 1개당 float 수. (x, y, u, v, r, g, b, a, 틴트 r, g, b, a, 텍스처 칸, 자르기 칸)
const BATCH_FLOATS_PER_VERTEX: usize = 14;

/// 스크래치 버텍스 버퍼 용량. (버텍스 수)
const VERTEX_CAPACITY: usize = 4096;

/// 묶어 그리기 버퍼 용량. (버텍스 수, 넘으면 내보내고 다시 모은다)
const BATCH_VERTEX_CAPACITY: usize = 6 * 8192;
/// 묶음 CPU 배열을 처음 지을 때의 정점 수. (사각형 512 개, 모자라면 BATCH_VERTEX_CAPACITY 까지 두 배씩 늘린다, 원본 BATCH_INITIAL_VERTEX_CAPACITY)
const BATCH_INITIAL_VERTEX_CAPACITY: usize = 6 * 512;
/// 남긴 묶음에서 바뀐 범위 사이가 이 정점 수 이하면 한 범위로 합쳐 올린다. (원본 BATCH_RETAINED_MERGE_GAP_VERTEX_COUNT)
const BATCH_RETAINED_MERGE_GAP_VERTEX_COUNT: usize = 256;
/// 남긴 묶음 하나를 고쳐 올리는 buffer_sub_data 수 한도. (넘으면 첫 범위부터 끝 범위까지 한 번에 올린다, 원본 BATCH_RETAINED_RANGE_LIMIT)
const BATCH_RETAINED_RANGE_LIMIT: usize = 4;

/// 묶음을 GPU 버퍼에 남겨 두는 프레임당 그리기 차례 수. (넘는 차례는 남기지 않고 늘 올린다, 원본 BATCH_RETAINED_FLUSH_CAPACITY)
const BATCH_RETAINED_FLUSH_CAPACITY: usize = 32;

/// 라운드 사각형의 코너 아크 분할 수. (화면에서 반지름이 작은 모서리, 큰 모서리는 read_corner_segment_count 가 늘린다)
const CORNER_SEGMENT_COUNT: usize = 8;
/// 코너 아크 분할 수 한도. (원본 CORNER_MAXIMUM_SEGMENT_COUNT)
const CORNER_MAXIMUM_SEGMENT_COUNT: usize = 64;
/// 코너 아크의 현과 호 사이에 받아들이는 가장 먼 거리. (화면 픽셀, 이보다 벌어지면 더 나눈다, 원본 CORNER_SEGMENT_TOLERANCE)
const CORNER_SEGMENT_TOLERANCE: f64 = 0.15;
const ROUND_RECT_POSITION_COUNT: usize = 4 * (CORNER_SEGMENT_COUNT + 1);
const ROUND_RECT_MAXIMUM_POSITION_COUNT: usize = 4 * (CORNER_MAXIMUM_SEGMENT_COUNT + 1);

/// 폴리라인에서 이 거리(제곱)보다 가까운 이웃 점은 한 점으로 본다. (라운드 사각형의 이웃 모서리가 맞닿을 때의 셈 오차, 원본 POLYLINE_MINIMUM_SQUARED_DISTANCE)
const POLYLINE_MINIMUM_SQUARED_DISTANCE: f64 = 1e-12;

/// 선형 그러데이션 판의 점 수 한도. (둥근 사각형의 점에 색 멈춤 선 둘로 자를 때 늘어나는 둘을 더한 것, 원본 GRADIENT_POLYGON_CAPACITY)
const GRADIENT_POLYGON_CAPACITY: usize = ROUND_RECT_MAXIMUM_POSITION_COUNT + 2;
/// 선형 그러데이션 판을 한 번에 그리는 정점 수 한도. (차면 그때까지 적은 것을 그리고 이어 적는다, 원본 GRADIENT_VERTEX_CHUNK)
const GRADIENT_VERTEX_CHUNK: usize = 6 * 256;
/// 그러데이션 자리가 판 끝과 이만큼 안에서 같으면 그 쪽은 자르지 않는다. (셈의 오차로 너비 0 의 조각을 짓지 않게, 원본 GRADIENT_OFFSET_EPSILON)
const GRADIENT_OFFSET_EPSILON: f64 = 1e-9;

//==============================================================================
/// 볼록 다각형을 그러데이션 자리의 한쪽만 남기고 자르기. (Sutherland-Hodgman, 점마다 x, y, 그러데이션 자리, 원본 clipGradientPolygon)
/// - 자른 변 위의 새 점은 자리를 경계 값 그대로 둔다. (띠 끝의 색이 멈춤 색과 같게)
///
/// # 인자
/// - `source_data`: 자를 다각형. (점마다 x, y, 자리)
/// - `source_count`: 자를 다각형의 점 수.
/// - `target_data`: 자른 다각형을 적을 칸. (점이 source_count + 1 개까지 들어가야 한다)
/// - `bound`: 자르는 자리.
/// - `is_keeping_above`: true 면 자리가 bound 이상인 쪽, false 면 이하인 쪽을 남긴다.
///
/// # 돌려줌
/// 자른 다각형의 점 수.
//==============================================================================
fn clip_gradient_polygon(source_data: &[f64], source_count: usize, target_data: &mut [f64], bound: f64, is_keeping_above: bool) -> usize {
	let mut target_count = 0;
	for point_index in 0..source_count {
		let mut next_index = point_index + 1;
		if next_index == source_count {
			next_index = 0;
		}
		let current_x = source_data[point_index * 3];
		let current_y = source_data[point_index * 3 + 1];
		let current_offset = source_data[point_index * 3 + 2];
		let next_x = source_data[next_index * 3];
		let next_y = source_data[next_index * 3 + 1];
		let next_offset = source_data[next_index * 3 + 2];
		let is_current_inside = if is_keeping_above {
			current_offset >= bound
		}
		else {
			current_offset <= bound
		};
		let is_next_inside = if is_keeping_above {
			next_offset >= bound
		}
		else {
			next_offset <= bound
		};
		if is_current_inside {
			target_data[target_count * 3] = current_x;
			target_data[target_count * 3 + 1] = current_y;
			target_data[target_count * 3 + 2] = current_offset;
			target_count += 1;
		}
		if is_current_inside != is_next_inside {
			let ratio = (bound - current_offset) / (next_offset - current_offset);
			target_data[target_count * 3] = current_x + (next_x - current_x) * ratio;
			target_data[target_count * 3 + 1] = current_y + (next_y - current_y) * ratio;
			target_data[target_count * 3 + 2] = bound;
			target_count += 1;
		}
	}
	target_count
}

/// 둥근 사각형 꼭짓점의 단위 원 좌표 표. (코너 4 개 x 분할 9 개, 우상 → 우하 → 좌하 → 좌상)
fn build_round_rect_unit_table() -> [(f64, f64); ROUND_RECT_POSITION_COUNT] {
	let start_radian_list: [f64; 4] = [-math::PI / 2.0, 0.0, math::PI / 2.0, math::PI];
	let mut unit_table = [(0.0, 0.0); ROUND_RECT_POSITION_COUNT];
	for (corner_index, start_radian) in start_radian_list.into_iter().enumerate() {
		for segment_index in 0..=CORNER_SEGMENT_COUNT {
			let radian = start_radian + (math::PI / 2.0) * (segment_index as f64 / CORNER_SEGMENT_COUNT as f64);
			unit_table[corner_index * (CORNER_SEGMENT_COUNT + 1) + segment_index] = (radian.cos(), radian.sin());
		}
	}
	unit_table
}

//==============================================================================
/// 라운드 사각형 코너 아크의 분할 수. (현과 호 사이가 CORNER_SEGMENT_TOLERANCE 픽셀을 넘지 않게, 8 ~ 64, 원본 readCornerSegmentCount)
/// - 화면에서 반지름이 31 픽셀쯤까지는 8 이라 작은 모서리는 늘 같은 점이다.
///
/// # 인자
/// - `device_radius`: 화면에서의 모서리 반지름. (픽셀)
///
/// # 돌려줌
/// 분할 수.
//==============================================================================
fn read_corner_segment_count(device_radius: f64) -> usize {
	// 수가 아닌 값도 여기서 거른다.
	if device_radius.is_nan() || device_radius <= CORNER_SEGMENT_TOLERANCE {
		return CORNER_SEGMENT_COUNT;
	}
	let half_step_radian = (1.0 - CORNER_SEGMENT_TOLERANCE / device_radius).acos();
	let segment_count = ((math::PI / 4.0) / half_step_radian).ceil();
	segment_count.clamp(CORNER_SEGMENT_COUNT as f64, CORNER_MAXIMUM_SEGMENT_COUNT as f64) as usize
}

/// 텍스트 베이크 스케일 상한. (과도한 확대 굽기 방지)
const MAXIMUM_TEXT_BAKE_SCALE: f64 = 8.0;
const DEFAULT_TEXT_BAKE_SCALE_STEP: f64 = 0.25;

/// 부드러운 원 텍스처 크기.
const SOFT_DISC_TEXTURE_SIZE: usize = 64;

/// 원본 이미지가 사라진 텍스처를 치우는 간격. (프레임)
const IMAGE_TEXTURE_SWEEP_INTERVAL: u64 = 600;

//==============================================================================
/// 블렌드 모드. (원본 SpriteBlendMode, Canvas2D globalCompositeOperation 대응)
/// - 26 가지 모두 그린다. 13 가지(포터 더프 연산자, Lighter, Multiply, Screen)는 고정 블렌딩, 나머지 13 가지는 그릴 영역 아래를 떠 와 셰이더로 섞는다. (원본과 같음)
/// - Canvas2D 는 SourceIn, SourceOut, DestinationIn, DestinationAtop, Copy 가 그린 도형 밖(자르기 안 전체)도 지우지만, Graphic 은 그린 도형 안만 바꾼다. (원본과 같음)
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BlendMode {
	/// 기본 알파 합성. ("source-over", 고정 블렌딩)
	Normal,
	/// 바탕과 겹친 곳만 그린다. ("source-in", 바탕 알파를 마스크로, 고정 블렌딩)
	SourceIn,
	/// 바탕과 겹치지 않은 곳만 그린다. ("source-out", 고정 블렌딩)
	SourceOut,
	/// 바탕 위의 겹친 곳에만 합성한다. ("source-atop", 고정 블렌딩)
	SourceAtop,
	/// 바탕 아래에 합성한다. ("destination-over", 고정 블렌딩)
	DestinationOver,
	/// 바탕에서 겹친 곳만 남긴다. ("destination-in", 고정 블렌딩)
	DestinationIn,
	/// 바탕에서 겹치지 않은 곳만 남긴다. ("destination-out", 고정 블렌딩)
	DestinationOut,
	/// 겹친 곳은 바탕을 남기고, 바탕이 없는 곳은 그린 것을 둔다. ("destination-atop", 고정 블렌딩)
	DestinationAtop,
	/// 색을 더한다. ("lighter", 고정 블렌딩)
	Lighter,
	/// 바탕을 보지 않고 그린 것만 둔다. ("copy", 고정 블렌딩)
	Copy,
	/// 겹친 곳을 빼고 둘 다 둔다. ("xor", 고정 블렌딩)
	Xor,
	/// 곱하기 합성. ("multiply", 어두워진다, 기본 프레임버퍼는 고정 블렌딩, 렌더 타겟은 셰이더 섞기)
	Multiply,
	/// 스크린 합성. ("screen", 밝아진다, 고정 블렌딩)
	Screen,
	/// 오버레이. ("overlay", 명암을 키운다, 셰이더 섞기)
	Overlay,
	/// 어두운 쪽을 고른다. ("darken", 셰이더 섞기)
	Darken,
	/// 밝은 쪽을 고른다. ("lighten", 셰이더 섞기)
	Lighten,
	/// 컬러 닷지. ("color-dodge", 밝아진다, 셰이더 섞기)
	ColorDodge,
	/// 컬러 번. ("color-burn", 어두워진다, 셰이더 섞기)
	ColorBurn,
	/// 하드 라이트. ("hard-light", 셰이더 섞기)
	HardLight,
	/// 소프트 라이트. ("soft-light", 셰이더 섞기)
	SoftLight,
	/// 차이 합성. ("difference", 셰이더 섞기)
	Difference,
	/// 대비가 낮은 차이 합성. ("exclusion", 셰이더 섞기)
	Exclusion,
	/// 그린 것의 색조에 바탕의 채도와 밝기. ("hue", 셰이더 섞기)
	Hue,
	/// 그린 것의 채도에 바탕의 색조와 밝기. ("saturation", 셰이더 섞기)
	Saturation,
	/// 그린 것의 색조와 채도에 바탕의 밝기. ("color", 셰이더 섞기)
	Color,
	/// 그린 것의 밝기에 바탕의 색조와 채도. ("luminosity", 셰이더 섞기)
	Luminosity,
}

/// 블렌드 모드와 원본 이름(globalCompositeOperation 문자열)의 짝. (선언 차례)
const BLEND_MODE_NAME_TABLE: [(BlendMode, &str); 26] = [
	(BlendMode::Normal, "source-over"),
	(BlendMode::SourceIn, "source-in"),
	(BlendMode::SourceOut, "source-out"),
	(BlendMode::SourceAtop, "source-atop"),
	(BlendMode::DestinationOver, "destination-over"),
	(BlendMode::DestinationIn, "destination-in"),
	(BlendMode::DestinationOut, "destination-out"),
	(BlendMode::DestinationAtop, "destination-atop"),
	(BlendMode::Lighter, "lighter"),
	(BlendMode::Copy, "copy"),
	(BlendMode::Xor, "xor"),
	(BlendMode::Multiply, "multiply"),
	(BlendMode::Screen, "screen"),
	(BlendMode::Overlay, "overlay"),
	(BlendMode::Darken, "darken"),
	(BlendMode::Lighten, "lighten"),
	(BlendMode::ColorDodge, "color-dodge"),
	(BlendMode::ColorBurn, "color-burn"),
	(BlendMode::HardLight, "hard-light"),
	(BlendMode::SoftLight, "soft-light"),
	(BlendMode::Difference, "difference"),
	(BlendMode::Exclusion, "exclusion"),
	(BlendMode::Hue, "hue"),
	(BlendMode::Saturation, "saturation"),
	(BlendMode::Color, "color"),
	(BlendMode::Luminosity, "luminosity"),
];

// 블렌드 모드의 반사 값. (원본 globalCompositeOperation 글, 원본 SpriteBlendMode 값)
crate::core::reflection::impl_reflect_names!(BlendMode, BLEND_MODE_NAME_TABLE);

impl BlendMode {
	//==============================================================================
	/// 원본 이름 반환. ("source-over" 같은 문자열)
	///
	/// # 돌려줌
	/// 원본 globalCompositeOperation 이름. (Normal 은 "source-over")
	//==============================================================================
	pub fn get_name(&self) -> &'static str {
		BLEND_MODE_NAME_TABLE[*self as usize].1
	}

	//==============================================================================
	/// 원본 이름으로 찾기. (모르는 이름이면 None. 타임라인, 파티클 서술처럼 JSON 에서 읽을 때 쓴다)
	///
	/// # 인자
	/// - `name`: 원본 globalCompositeOperation 이름. ("multiply" 처럼 소문자와 하이픈, 대소문자를 가린다)
	///
	/// # 돌려줌
	/// 이름에 맞는 블렌드 모드. 모르는 이름이면 None.
	///
	/// # 예제
	/// JSON 의 이름 글을 블렌드 모드로
	/// ```rust
	/// use vanilla::BlendMode;
	///
	/// assert_eq!(BlendMode::from_name("multiply"), Some(BlendMode::Multiply));
	/// assert_eq!(BlendMode::from_name("source-over"), Some(BlendMode::Normal));
	/// assert_eq!(BlendMode::from_name("unknown"), None);
	/// assert_eq!(BlendMode::ColorDodge.get_name(), "color-dodge");
	/// ```
	//==============================================================================
	pub fn from_name(name: &str) -> Option<BlendMode> {
		BLEND_MODE_NAME_TABLE.iter().find(|(_, blend_mode_name)| *blend_mode_name == name).map(|(blend_mode, _)| *blend_mode)
	}

	//==============================================================================
	/// 고정 블렌딩 계수. ((소스 계수, 대상 계수), 프리멀티플라이드 알파 기준. 셰이더로 섞는 모드는 None)
	/// - 포터 더프 연산자는 W3C Compositing and Blending Level 1 의 9.1 장 Fa, Fb 를 그대로 계수로 쓴다. (co = cs x Fa + cb x Fb, 알파도 같은 계수라 blend_func 하나로 된다)
	///   SourceOut: Fa = 1 - αb, Fb = 0 / SourceAtop: Fa = αb, Fb = 1 - αs / DestinationAtop: Fa = 1 - αb, Fb = αs / Xor: Fa = 1 - αb, Fb = 1 - αs
	//==============================================================================
	fn get_blend_function(&self) -> Option<(u32, u32)> {
		match self {
			BlendMode::Normal => {
				Some((glow::ONE, glow::ONE_MINUS_SRC_ALPHA))
			}
			BlendMode::Lighter => {
				Some((glow::ONE, glow::ONE))
			}
			BlendMode::Multiply => {
				Some((glow::DST_COLOR, glow::ONE_MINUS_SRC_ALPHA))
			}
			BlendMode::Screen => {
				Some((glow::ONE, glow::ONE_MINUS_SRC_COLOR))
			}
			BlendMode::DestinationOver => {
				Some((glow::ONE_MINUS_DST_ALPHA, glow::ONE))
			}
			BlendMode::DestinationOut => {
				Some((glow::ZERO, glow::ONE_MINUS_SRC_ALPHA))
			}
			BlendMode::SourceIn => {
				Some((glow::DST_ALPHA, glow::ZERO))
			}
			BlendMode::DestinationIn => {
				Some((glow::ZERO, glow::SRC_ALPHA))
			}
			BlendMode::Copy => {
				Some((glow::ONE, glow::ZERO))
			}
			BlendMode::SourceOut => {
				Some((glow::ONE_MINUS_DST_ALPHA, glow::ZERO))
			}
			BlendMode::SourceAtop => {
				Some((glow::DST_ALPHA, glow::ONE_MINUS_SRC_ALPHA))
			}
			BlendMode::DestinationAtop => {
				Some((glow::ONE_MINUS_DST_ALPHA, glow::SRC_ALPHA))
			}
			BlendMode::Xor => {
				Some((glow::ONE_MINUS_DST_ALPHA, glow::ONE_MINUS_SRC_ALPHA))
			}
			_ => {
				None
			}
		}
	}

	//==============================================================================
	/// 셰이더 섞기 번호. (BLEND_FUNCTION_SOURCE 의 blendModeIndex, 고정 블렌딩이면 0. 원본 SHADER_BLEND_MODE_INDEX_TABLE)
	/// - Darken, Lighten 도 셰이더로 섞는다. blend_equation MIN / MAX 는 계수 없이 min(cs, cb), max(cs, cb) 를 내는데,
	///   W3C 식을 프리멀티플라이드로 풀면 darken 은 cs + cb - max(cs x αb, cb x αs), lighten 은 cs + cb - min(cs x αb, cb x αs) 라서 소스나 바탕이 반투명이면 같지 않다.
	///   (불투명한 바탕 cb = 0.2 에 검정을 알파 0.5 로 그리면 W3C darken 은 0.1, MIN 은 0. 흰색을 알파 0.5 로 그리면 W3C lighten 은 0.6, MAX 는 0.5)
	//==============================================================================
	fn get_shader_blend_mode_index(&self) -> i32 {
		match self {
			BlendMode::Darken => {
				1
			}
			BlendMode::Lighten => {
				2
			}
			BlendMode::Overlay => {
				3
			}
			BlendMode::ColorDodge => {
				4
			}
			BlendMode::ColorBurn => {
				5
			}
			BlendMode::HardLight => {
				6
			}
			BlendMode::SoftLight => {
				7
			}
			BlendMode::Difference => {
				8
			}
			BlendMode::Exclusion => {
				9
			}
			BlendMode::Hue => {
				10
			}
			BlendMode::Saturation => {
				11
			}
			BlendMode::Color => {
				12
			}
			BlendMode::Luminosity => {
				13
			}
			_ => {
				0
			}
		}
	}
}

//==============================================================================
/// 오프스크린 칸의 색 텍스처 형식. (셰이더 섞기에서 그릴 영역 아래를 떠 올 칸과 덧그림 칸)
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum OffscreenFormat {
	Rgb8,
	Rgba8,
	Rgba16Float,
	Rgba32Float,
}

impl OffscreenFormat {
	//==============================================================================
	/// 텍스처 형식.
	//==============================================================================
	fn get_texture_format(&self) -> TextureFormat {
		match self {
			OffscreenFormat::Rgb8 => {
				TextureFormat::Rgb8Unorm
			}
			OffscreenFormat::Rgba8 => {
				TextureFormat::Rgba8Unorm
			}
			OffscreenFormat::Rgba16Float => {
				TextureFormat::Rgba16Float
			}
			OffscreenFormat::Rgba32Float => {
				TextureFormat::Rgba32Float
			}
		}
	}
}

//==============================================================================
/// 오프스크린 칸. (색 텍스처 하나를 붙인 프레임버퍼)
//==============================================================================
#[derive(Clone, Copy)]
struct OffscreenTarget {
	texture: GlTexture,
	framebuffer: GlFramebuffer,
	width: i32,
	height: i32,
}

//==============================================================================
/// 투명도 층 칸. (화면과 같은 크기의 RGBA8 색 텍스처와 스텐실, begin_opacity_layer 가 쓰고 다 쓰면 모아 두었다 다시 쓴다)
//==============================================================================
struct OpacityLayerTarget {
	texture: GlTexture,
	framebuffer: GlFramebuffer,
	stencil_renderbuffer: SurfaceHandle,
	width: i32,
	height: i32,
}

//==============================================================================
/// 쌓인 투명도 층 하나. (end_opacity_layer 가 꺼내 앞 프레임버퍼에 얹는다)
//==============================================================================
struct OpacityLayer {
	/// 층 칸. (못 지었으면 None 이고, 그동안은 층 없이 그대로 그린다)
	target: Option<OpacityLayerTarget>,
	/// 층을 열기 전에 그리던 프레임버퍼.
	previous_framebuffer: Option<GlFramebuffer>,
	/// 층을 얹을 투명도. (층을 열 때의 전역 알파)
	global_alpha: f64,
}

//==============================================================================
/// 떠 올 영역. (GL 픽셀, 왼쪽 아래 원점)
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
struct BackdropRect {
	x: i32,
	y: i32,
	width: i32,
	height: i32,
}

impl BackdropRect {
	//==============================================================================
	/// 다른 영역과 겹치는지. (변을 맞댄 것은 겹치지 않는다)
	//==============================================================================
	fn is_overlapping(&self, other: &BackdropRect) -> bool {
		self.x < other.x + other.width && other.x < self.x + self.width && self.y < other.y + other.height && other.y < self.y + self.height
	}

	//==============================================================================
	/// 다른 영역까지 덮는 경계 상자.
	//==============================================================================
	fn union(&self, other: &BackdropRect) -> BackdropRect {
		let left_x = self.x.min(other.x);
		let bottom_y = self.y.min(other.y);
		let right_x = (self.x + self.width).max(other.x + other.width);
		let top_y = (self.y + self.height).max(other.y + other.height);
		BackdropRect {
			x: left_x,
			y: bottom_y,
			width: right_x - left_x,
			height: top_y - bottom_y,
		}
	}
}

//==============================================================================
/// 가로 정렬.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAlign {
	/// 왼쪽 맞춤. (x 가 글의 왼쪽 끝)
	Left,
	/// 가운데 맞춤. (x 가 글의 가로 가운데)
	Center,
	/// 오른쪽 맞춤. (x 가 글의 오른쪽 끝)
	Right,
	/// 글 방향의 시작 쪽 맞춤. (Ltr 은 왼쪽, Rtl 은 오른쪽, Graphic 의 처음 값)
	Start,
	/// 글 방향의 끝 쪽 맞춤. (Ltr 은 오른쪽, Rtl 은 왼쪽)
	End,
}

// 가로 정렬의 반사 값. (원본 TextAlign 글)
crate::core::reflection::impl_reflect_names!(TextAlign, [
	(TextAlign::Left, "left"),
	(TextAlign::Center, "center"),
	(TextAlign::Right, "right"),
	(TextAlign::Start, "start"),
	(TextAlign::End, "end"),
]);

//==============================================================================
/// 세로 기준선.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextBaseline {
	/// 위 끝 기준. (y 가 글꼴 어센트의 위 끝)
	Top,
	/// 가운데 기준. (y 가 어센트 위 끝과 디센트 아래 끝의 가운데)
	Middle,
	/// 아래 끝 기준. (y 가 글꼴 디센트의 아래 끝)
	Bottom,
	/// 표의 문자 기준선. (Bottom 과 같이 y 가 디센트의 아래 끝)
	Ideographic,
	/// 매달린 기준선. (y 가 기준선에서 어센트의 0.8 배 위)
	Hanging,
	/// 알파벳 기준선. (y 가 기준선, Graphic 의 처음 값)
	Alphabetic,
}

// 세로 기준선의 반사 값. (원본 TextBaseline 글)
crate::core::reflection::impl_reflect_names!(TextBaseline, [
	(TextBaseline::Top, "top"),
	(TextBaseline::Middle, "middle"),
	(TextBaseline::Bottom, "bottom"),
	(TextBaseline::Ideographic, "ideographic"),
	(TextBaseline::Hanging, "hanging"),
	(TextBaseline::Alphabetic, "alphabetic"),
]);

//==============================================================================
/// 글자를 그리는 방식. (Graphic::set_text_render_mode, Text::set_text_render_mode, UILabel::set_text_render_mode 의 값, 원본 TextRenderMode)
/// - Bitmap 은 화면 배율로 구운 글자 그림을 그대로 찍는다. 운영체제의 글자 다듬기(힌팅, 번짐)가 든 꼴이라 브라우저 글자와 같다.
/// - DistanceField 는 글자 윤곽까지의 거리를 구워 두고 셰이더가 화면 화소 기준으로 가장자리를 세운다. (유니티 TextMeshPro 와 같은 방식)
///   배율, 회전, 소수 자리에 상관없이 가장자리가 화소 하나 폭으로 또렷하고, 크기가 움직이는 글자도 다시 굽는 일이 적다.
//==============================================================================
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextRenderMode {
	/// 물려받기. (글자 컴포넌트의 처음 값, 그리는 때의 Graphic 방식을 따른다. Graphic 에 주면 바꾸지 않는다)
	#[default]
	Inherit,
	/// 구운 글자 그림. (Graphic 의 처음 값)
	Bitmap,
	/// 거리장.
	DistanceField,
}

// 글자를 그리는 방식의 반사 값. (원본 글)
crate::core::reflection::impl_reflect_names!(TextRenderMode, [
	(TextRenderMode::Inherit, "inherit"),
	(TextRenderMode::Bitmap, "bitmap"),
	(TextRenderMode::DistanceField, "distanceField"),
]);

//==============================================================================
/// 글자 방향. (원본 "inherit" | "ltr" | "rtl" | "auto", Canvas2D direction)
/// - Inherit 는 Graphic 에서는 왼쪽에서 오른쪽으로 본다. 글자 컴포넌트에서는 그리는 때의 Graphic 방향을 따른다는 뜻이다.
/// - Auto 는 문자열마다 처음 나오는 방향이 강한 글자로 정한다. (HTML 의 dir="auto", 없으면 왼쪽에서 오른쪽)
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextDirection {
	/// 물려받기. (Graphic 의 처음 값, Graphic 에서는 Ltr 로 본다)
	Inherit,
	/// 왼쪽에서 오른쪽.
	Ltr,
	/// 오른쪽에서 왼쪽.
	Rtl,
	/// 문자열마다 처음 나오는 방향이 강한 글자로 정한다. (없으면 Ltr)
	Auto,
}

// 글자 방향의 반사 값. (원본 글)
crate::core::reflection::impl_reflect_names!(TextDirection, [
	(TextDirection::Inherit, "inherit"),
	(TextDirection::Ltr, "ltr"),
	(TextDirection::Rtl, "rtl"),
	(TextDirection::Auto, "auto"),
]);

impl TextDirection {
	//==============================================================================
	/// 원본 글로 읽기. ("ltr", "rtl", "auto", 그 밖은 Inherit)
	///
	/// # 인자
	/// - `name`: 원본 글. ("inherit", "ltr", "rtl", "auto", 대소문자를 가린다)
	///
	/// # 돌려줌
	/// 읽은 방향. 모르는 글이면 Inherit.
	//==============================================================================
	pub fn from_name(name: &str) -> TextDirection {
		match name {
			"ltr" => {
				TextDirection::Ltr
			}
			"rtl" => {
				TextDirection::Rtl
			}
			"auto" => {
				TextDirection::Auto
			}
			_ => {
				TextDirection::Inherit
			}
		}
	}

	//==============================================================================
	/// 원본 글. ("inherit", "ltr", "rtl", "auto")
	///
	/// # 돌려줌
	/// 원본 글. ("inherit", "ltr", "rtl", "auto" 가운데 하나)
	//==============================================================================
	pub fn get_name(&self) -> &'static str {
		match self {
			TextDirection::Inherit => {
				"inherit"
			}
			TextDirection::Ltr => {
				"ltr"
			}
			TextDirection::Rtl => {
				"rtl"
			}
			TextDirection::Auto => {
				"auto"
			}
		}
	}

	//==============================================================================
	/// 모양 짓기 방향. (Rtl 만 오른쪽에서 왼쪽, 실제 방향으로 푼 뒤에 쓴다)
	///
	/// # 돌려줌
	/// Rtl 이면 `ShapingDirection::RightToLeft`, 그 밖(Inherit, Auto 포함)은 `ShapingDirection::LeftToRight`.
	//==============================================================================
	pub fn to_shaping_direction(&self) -> ShapingDirection {
		if *self == TextDirection::Rtl {
			ShapingDirection::RightToLeft
		}
		else {
			ShapingDirection::LeftToRight
		}
	}
}

//==============================================================================
/// 오른쪽에서 왼쪽으로 쓰는 글자인지. (원본 RIGHT_TO_LEFT_CHARACTER_PATTERN: 히브리어, 아랍어, 시리아어, 타나, 은코 등과 그 표현형)
///
/// # 인자
/// - `character`: 볼 글자.
///
/// # 돌려줌
/// 코드 포인트가 U+0590 ~ U+08FF, U+FB1D ~ U+FDFF, U+FE70 ~ U+FEFF, U+10800 ~ U+10FFF, U+1E800 ~ U+1EFFF 안이면 true.
//==============================================================================
pub fn is_right_to_left_character(character: char) -> bool {
	let code_point = character as u32;
	(0x0590..=0x08FF).contains(&code_point) || (0xFB1D..=0xFDFF).contains(&code_point) || (0xFE70..=0xFEFF).contains(&code_point) || (0x10800..=0x10FFF).contains(&code_point) || (0x1E800..=0x1EFFF).contains(&code_point)
}

//==============================================================================
/// 글의 첫 강한 방향. (원본 resolveTextDirection 의 "auto": 글자 갈래 문자와 LRM, RLM, ALM 가운데 처음 것, 없으면 Ltr)
///
/// # 인자
/// - `text`: 볼 문자열.
///
/// # 돌려줌
/// 처음 나오는 강한 글자(글자 갈래 문자와 LRM, RLM, ALM)가 오른쪽에서 왼쪽 글자나 RLM(U+200F), ALM(U+061C)이면 Rtl, 그 밖이면 Ltr. 강한 글자가 없으면 Ltr.
///
/// # 예제
/// 숫자와 기호는 건너뛰고 첫 글자로 정한다
/// ```rust
/// use vanilla::{detect_text_direction, TextDirection};
///
/// assert_eq!(detect_text_direction("Hello"), TextDirection::Ltr);
/// assert_eq!(detect_text_direction("123 \u{05E9}\u{05DC}\u{05D5}\u{05DD}"), TextDirection::Rtl);
/// assert_eq!(detect_text_direction("\u{200F}abc"), TextDirection::Rtl);
/// assert_eq!(detect_text_direction("2024!"), TextDirection::Ltr);
/// ```
//==============================================================================
pub fn detect_text_direction(text: &str) -> TextDirection {
	for character in text.chars() {
		let is_strong = character.is_alphabetic() || character == '\u{200E}' || character == '\u{200F}' || character == '\u{061C}';
		if !is_strong {
			continue;
		}
		if character == '\u{200E}' {
			return TextDirection::Ltr;
		}
		if is_right_to_left_character(character) || character == '\u{200F}' || character == '\u{061C}' {
			return TextDirection::Rtl;
		}
		return TextDirection::Ltr;
	}
	TextDirection::Ltr
}

//==============================================================================
/// push_state 로 저장하는 상태. (Canvas2D save 대응)
//==============================================================================
#[derive(Clone)]
struct GraphicState {
	transform_matrix: TransformMatrix,
	global_alpha: f64,
	blend_mode: BlendMode,
	fill_color: Color,
	stroke_color: Color,
	image_tint_color: Option<Color>,
	font_string: String,
	text_align: TextAlign,
	text_baseline: TextBaseline,
	text_direction: TextDirection,
	/// 글자를 그리는 방식. (Bitmap 이나 DistanceField)
	text_render_mode: TextRenderMode,
	text_weight: f64,
	text_softness: f64,
}

//==============================================================================
// 노드 하위 트리가 보이는 사각형에 놓인 꼴. (원본 NODE_VISIBILITY_UNKNOWN, OUTSIDE, INSIDE)
//==============================================================================
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum NodeVisibility {
	/// 모른다, 또는 걸친다. (자손을 저마다 본다)
	Unknown,
	/// 다 밖이다. (건너뛴다)
	Outside,
	/// 다 안이다. (그 아래 자손은 견주지 않고 그린다)
	Inside,
}

//==============================================================================
/// 클립 스택 항목.
//==============================================================================
struct ClipEntry {
	rect: Rect,
	round_size: f64,
	transform_matrix: TransformMatrix,
	/// 이 자르기를 셰이더로 자르는지. (false 면 스텐실)
	is_shader_clip: bool,
	/// 이 칸이 맨 위일 때 셰이더 자르기가 걸리는지. (이 자르기나 바깥 자르기가 셰이더 자르기)
	is_shader_clip_active: bool,
	/// 걸린 셰이더 자르기를 모두 겹친 사각형. (디바이스 픽셀, 왼쪽, 위, 오른쪽, 아래)
	shader_clip_rect: [f32; 4],
	/// 셰이더 자르기의 표 칸 번호와 그 칸을 적은 묶음 세대. (세대가 지금 묶음이 아니면 다시 적는다)
	shader_clip_slot: usize,
	shader_clip_slot_generation: i64,
	/// 걸린 자르기(겹친 것 모두)의 디바이스 픽셀 경계 상자. (거르기가 쓴다)
	cull_minimum_x: f64,
	cull_minimum_y: f64,
	cull_maximum_x: f64,
	cull_maximum_y: f64,
	/// 이 자르기를 걸기 전의 자르기 상태 번호. (풀면 돌아간다)
	previous_clip_state_serial: u64,
}

//==============================================================================
/// 기하 캐시 열쇠에 적은 값 하나. (수는 비트로, 글은 글자로, 객체는 가리키는 자리로 견준다)
//==============================================================================
#[derive(Clone, Debug)]
enum GeometryKeyEntry {
	Number(u64),
	Text(String),
	Object(Rc<dyn Any>),
}

//==============================================================================
/// 기하 캐시 열쇠. (Component::write_geometry_key 가 그리기 입력을 적는 곳, 원본 GeometryKey)
/// - add 로 적은 값을 지난번에 적은 값과 차례대로 견준다. 하나라도 다르거나 수가 다르면 바뀐 것으로 본다.
/// - 견주며 바로 덮어 적으므로 프레임마다 배열을 새로 만들지 않는다. (글은 바뀐 때만 새로 담는다)
///
/// # 예제
/// 그리기 입력을 적고 바뀌었는지 보기
/// ```rust
/// use vanilla::GeometryKey;
///
/// let mut geometry_key = GeometryKey::new();
/// geometry_key.begin();
/// geometry_key.add(10.0);
/// geometry_key.add("#ff0000");
/// println!("{}", geometry_key.end());
/// geometry_key.begin();
/// geometry_key.add(10.0);
/// geometry_key.add("#ff0000");
/// println!("{}", geometry_key.end());
/// geometry_key.begin();
/// geometry_key.add(12.0);
/// geometry_key.add("#ff0000");
/// println!("{}", geometry_key.end());
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct GeometryKey {
	/// 지난번에 적은 값.
	value_list: Vec<GeometryKeyEntry>,
	/// 이번에 적은 값 수.
	value_count: usize,
	/// 이번에 적은 값이 지난번과 다른지.
	is_changed: bool,
}

impl GeometryKey {
	//==============================================================================
	/// 생성.
	///
	/// # 돌려줌
	/// 빈 열쇠. (처음 end 는 false)
	//==============================================================================
	pub fn new() -> GeometryKey {
		GeometryKey {
			value_list: Vec::new(),
			value_count: 0,
			is_changed: true,
		}
	}

	//==============================================================================
	/// 적기 시작. (Graphic 이 write_geometry_key 앞에 부른다)
	//==============================================================================
	pub fn begin(&mut self) {
		self.value_count = 0;
		self.is_changed = false;
	}

	//==============================================================================
	/// 값 하나 적기. (수, 참거짓, 글, 색, 벡터, 사각형, 공유 객체(Rc), Option)
	///
	/// # 인자
	/// - `value`: 그리기가 읽는 값. (Rc 는 가리키는 자리로 견준다, 원본의 객체 참조 견주기)
	//==============================================================================
	pub fn add(&mut self, value: impl GeometryKeyValue) {
		value.add_to_geometry_key(self);
	}

	//==============================================================================
	/// 적기 끝. (지난번과 같으면 true)
	///
	/// # 돌려줌
	/// 이번에 적은 값이 지난번과 모두 같으면 true. (처음 적은 때는 false)
	//==============================================================================
	pub fn end(&mut self) -> bool {
		if self.value_list.len() != self.value_count {
			self.value_list.truncate(self.value_count);
			self.is_changed = true;
		}
		!self.is_changed
	}

	//==============================================================================
	/// 수 하나를 비트로 적기. (0 과 -0 은 원본 === 처럼 같게 본다)
	//==============================================================================
	fn add_number_bits(&mut self, value: f64) {
		let bits = if value == 0.0 { 0 } else { value.to_bits() };
		let value_index = self.value_count;
		if value_index >= self.value_list.len() {
			self.value_list.push(GeometryKeyEntry::Number(bits));
			self.is_changed = true;
		}
		else if !matches!(self.value_list[value_index], GeometryKeyEntry::Number(old_bits) if old_bits == bits) {
			self.value_list[value_index] = GeometryKeyEntry::Number(bits);
			self.is_changed = true;
		}
		self.value_count = value_index + 1;
	}

	//==============================================================================
	/// 글 하나 적기. (같으면 담지 않는다)
	//==============================================================================
	fn add_text(&mut self, text: &str) {
		let value_index = self.value_count;
		if value_index >= self.value_list.len() {
			self.value_list.push(GeometryKeyEntry::Text(text.to_string()));
			self.is_changed = true;
		}
		else {
			match &mut self.value_list[value_index] {
				GeometryKeyEntry::Text(old_text) => {
					if old_text != text {
						old_text.clear();
						old_text.push_str(text);
						self.is_changed = true;
					}
				}
				other => {
					*other = GeometryKeyEntry::Text(text.to_string());
					self.is_changed = true;
				}
			}
		}
		self.value_count = value_index + 1;
	}

	//==============================================================================
	/// 공유 객체 하나 적기. (가리키는 자리로 견준다, 다르면 새 것을 쥔다)
	//==============================================================================
	fn add_object(&mut self, object: Rc<dyn Any>) {
		let value_index = self.value_count;
		let object_address = Rc::as_ptr(&object) as *const ();
		if value_index >= self.value_list.len() {
			self.value_list.push(GeometryKeyEntry::Object(object));
			self.is_changed = true;
		}
		else if !matches!(&self.value_list[value_index], GeometryKeyEntry::Object(old_object) if Rc::as_ptr(old_object) as *const () == object_address) {
			self.value_list[value_index] = GeometryKeyEntry::Object(object);
			self.is_changed = true;
		}
		self.value_count = value_index + 1;
	}
}

impl Default for GeometryKey {
	//==============================================================================
	/// 생성. (GeometryKey::new 와 같다)
	//==============================================================================
	fn default() -> GeometryKey {
		GeometryKey::new()
	}
}

//==============================================================================
/// GeometryKey::add 로 적을 수 있는 값. (원본 add 가 받는 수, 글, 참거짓, 객체 참조, null)
///
/// # 예제
/// 수와 참거짓을 적어 지난번과 같은지 보기
/// ```rust
/// use vanilla::GeometryKey;
///
/// let mut geometry_key = GeometryKey::new();
/// geometry_key.begin();
/// geometry_key.add(1.5_f64);
/// geometry_key.add(true);
/// geometry_key.end();
/// geometry_key.begin();
/// geometry_key.add(1.5_f64);
/// geometry_key.add(true);
/// assert!(geometry_key.end());
/// ```
//==============================================================================

pub trait GeometryKeyValue {
	//==============================================================================
	/// 열쇠에 이 값을 적기.
	///
	/// # 인자
	/// - `geometry_key`: 적을 열쇠.
	//==============================================================================
	fn add_to_geometry_key(self, geometry_key: &mut GeometryKey);
}

impl GeometryKeyValue for f64 {
	//==============================================================================
	/// 이 값을 도형 캐시 열쇠에 더한다.
	//==============================================================================
	fn add_to_geometry_key(self, geometry_key: &mut GeometryKey) {
		geometry_key.add_number_bits(self);
	}
}

impl GeometryKeyValue for f32 {
	//==============================================================================
	/// 이 값을 도형 캐시 열쇠에 더한다.
	//==============================================================================
	fn add_to_geometry_key(self, geometry_key: &mut GeometryKey) {
		geometry_key.add_number_bits(self as f64);
	}
}

impl GeometryKeyValue for i32 {
	//==============================================================================
	/// 이 값을 도형 캐시 열쇠에 더한다.
	//==============================================================================
	fn add_to_geometry_key(self, geometry_key: &mut GeometryKey) {
		geometry_key.add_number_bits(self as f64);
	}
}

impl GeometryKeyValue for u32 {
	//==============================================================================
	/// 이 값을 도형 캐시 열쇠에 더한다.
	//==============================================================================
	fn add_to_geometry_key(self, geometry_key: &mut GeometryKey) {
		geometry_key.add_number_bits(self as f64);
	}
}

impl GeometryKeyValue for u64 {
	//==============================================================================
	/// 이 값을 도형 캐시 열쇠에 더한다.
	//==============================================================================
	fn add_to_geometry_key(self, geometry_key: &mut GeometryKey) {
		geometry_key.add_number_bits(f64::from_bits(self));
	}
}

impl GeometryKeyValue for usize {
	//==============================================================================
	/// 이 값을 도형 캐시 열쇠에 더한다.
	//==============================================================================
	fn add_to_geometry_key(self, geometry_key: &mut GeometryKey) {
		geometry_key.add_number_bits(f64::from_bits(self as u64));
	}
}

impl GeometryKeyValue for bool {
	//==============================================================================
	/// 이 값을 도형 캐시 열쇠에 더한다.
	//==============================================================================
	fn add_to_geometry_key(self, geometry_key: &mut GeometryKey) {
		geometry_key.add_number_bits(if self { 1.0 } else { 2.0 });
	}
}

impl GeometryKeyValue for &str {
	//==============================================================================
	/// 이 값을 도형 캐시 열쇠에 더한다.
	//==============================================================================
	fn add_to_geometry_key(self, geometry_key: &mut GeometryKey) {
		geometry_key.add_text(self);
	}
}

impl GeometryKeyValue for &String {
	//==============================================================================
	/// 이 값을 도형 캐시 열쇠에 더한다.
	//==============================================================================
	fn add_to_geometry_key(self, geometry_key: &mut GeometryKey) {
		geometry_key.add_text(self);
	}
}

impl GeometryKeyValue for Color {
	//==============================================================================
	/// 이 값을 도형 캐시 열쇠에 더한다.
	//==============================================================================
	fn add_to_geometry_key(self, geometry_key: &mut GeometryKey) {
		geometry_key.add_number_bits(self.red);
		geometry_key.add_number_bits(self.green);
		geometry_key.add_number_bits(self.blue);
		geometry_key.add_number_bits(self.alpha);
	}
}

impl GeometryKeyValue for Vector2 {
	//==============================================================================
	/// 이 값을 도형 캐시 열쇠에 더한다.
	//==============================================================================
	fn add_to_geometry_key(self, geometry_key: &mut GeometryKey) {
		geometry_key.add_number_bits(self.x);
		geometry_key.add_number_bits(self.y);
	}
}

impl GeometryKeyValue for Rect {
	//==============================================================================
	/// 이 값을 도형 캐시 열쇠에 더한다.
	//==============================================================================
	fn add_to_geometry_key(self, geometry_key: &mut GeometryKey) {
		geometry_key.add_number_bits(self.position.x);
		geometry_key.add_number_bits(self.position.y);
		geometry_key.add_number_bits(self.size.x);
		geometry_key.add_number_bits(self.size.y);
	}
}

// 렌더 타깃 그림은 같은 객체라도 타깃을 다시 지으면 텍스처가 바뀌므로 지은 번호를 함께 적는다.
impl<T: Any> GeometryKeyValue for &Rc<T> {
	//==============================================================================
	/// 이 값을 도형 캐시 열쇠에 더한다.
	//==============================================================================
	fn add_to_geometry_key(self, geometry_key: &mut GeometryKey) {
		let object: Rc<dyn Any> = self.clone();
		let render_target_serial = object.downcast_ref::<Image>().filter(|image| image.is_render_target_image()).map(|image| image.get_render_target_serial());
		geometry_key.add_object(object);
		if let Some(render_target_serial) = render_target_serial {
			geometry_key.add_number_bits(f64::from_bits(render_target_serial));
		}
	}
}

impl<T: GeometryKeyValue> GeometryKeyValue for Option<T> {
	//==============================================================================
	/// 이 값을 도형 캐시 열쇠에 더한다.
	//==============================================================================
	fn add_to_geometry_key(self, geometry_key: &mut GeometryKey) {
		match self {
			Some(value) => {
				geometry_key.add_number_bits(1.0);
				value.add_to_geometry_key(geometry_key);
			}
			None => {
				geometry_key.add_number_bits(2.0);
			}
		}
	}
}

//==============================================================================
/// 기하 캐시 명령 종류. (원본 GEOMETRY_COMMAND_SPRITE, GEOMETRY_COMMAND_TEXT)
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GeometryCommandType {
	/// 스크래치 정점을 묶음에 넣은 것. (지역 정점, 색, 틴트)
	Sprite,
	/// 글 배치 엔트리를 그린 것. (엔트리, 자리, 색, 정렬)
	Text,
}

//==============================================================================
/// 묶음에 넣은 디바이스 정점 조각 하나. (칸 번호까지 그대로 떠 둔다)
//==============================================================================
#[derive(Debug)]
struct GeometrySubAppend {
	texture: GlTexture,
	vertex_count: usize,
	/// 떠 둔 디바이스 정점. (묶음 정점 꼴, 미뤄 둔 묶음이 함께 쥔다)
	world_vertex_data: Rc<Vec<f32>>,
	texture_slot: usize,
	clip_slot: usize,
	/// 정점을 고쳐 쓸 때마다 새로 받는 번호. (남긴 묶음이 견준다)
	version: u64,
	/// 이 조각을 미뤄 둔 묶음 번호. (-1 이면 없음)
	segment_batch_generation: i64,
}

//==============================================================================
/// 기하 캐시 명령 하나. (그림 명령이나 글 명령)
//==============================================================================
#[derive(Debug)]
struct GeometryCommand {
	command_type: GeometryCommandType,
	texture: Option<GlTexture>,
	vertex_count: usize,
	/// 그림 명령의 지역 정점. (x, y, u, v)
	local_vertex_data: Vec<f32>,
	/// 행렬 곱의 앞부분. (a * x + c * y, b * x + d * y, 이동만 바뀌는 동안 쓴다)
	linear_position_data: Vec<f64>,
	is_linear_position_valid: bool,
	color: Option<Color>,
	tint_color: Option<Color>,
	entry: Option<TextEntry>,
	position_x: f64,
	position_y: f64,
	text_direction: TextDirection,
	text_align: TextAlign,
	text_baseline: TextBaseline,
	text_weight: f64,
	text_softness: f64,
	sub_append_list: Vec<GeometrySubAppend>,
	sub_append_count: usize,
	/// 그림 명령이 읽는 실행 중 아틀라스의 자리. (다시 그릴 때 쓴 것으로 적는다)
	atlas_entry: Option<Rc<DynamicAtlasEntry>>,
}

//==============================================================================
/// 컴포넌트 하나의 기하 캐시. (Graphic::draw_component 가 컴포넌트마다 하나 둔다)
//==============================================================================
#[derive(Debug)]
pub(crate) struct GeometryCache {
	key: GeometryKey,
	is_valid: bool,
	is_broken: bool,
	is_translatable: bool,
	is_world_vertex_stale: bool,
	generation: u64,
	matrix: TransformMatrix,
	global_alpha: f64,
	blend_mode: BlendMode,
	text_direction: TextDirection,
	/// 글자를 그리는 방식. (Bitmap 이나 DistanceField)
	text_render_mode: TextRenderMode,
	text_weight: f64,
	text_softness: f64,
	is_text_bake_scale_moving: bool,
	tint_color: Option<Color>,
	command_list: Vec<GeometryCommand>,
	command_count: usize,
	end_fill_color: Color,
	end_stroke_color: Color,
	end_image_tint_color: Option<Color>,
	end_font_string: String,
	end_text_align: TextAlign,
	end_text_baseline: TextBaseline,
	end_text_direction: TextDirection,
	end_text_render_mode: TextRenderMode,
	end_text_weight: f64,
	end_text_softness: f64,
}

impl GeometryCache {
	//==============================================================================
	/// 빈 기하 캐시. (원본 createGeometryCache)
	//==============================================================================
	fn new() -> GeometryCache {
		GeometryCache {
			key: GeometryKey::new(),
			is_valid: false,
			is_broken: false,
			is_translatable: true,
			is_world_vertex_stale: false,
			generation: u64::MAX,
			matrix: TransformMatrix::identity(),
			global_alpha: 0.0,
			blend_mode: BlendMode::Normal,
			text_direction: TextDirection::Ltr,
			text_render_mode: TextRenderMode::Bitmap,
			text_weight: 0.0,
			text_softness: 0.0,
			is_text_bake_scale_moving: false,
			tint_color: None,
			command_list: Vec::new(),
			command_count: 0,
			end_fill_color: Color::white(),
			end_stroke_color: Color::white(),
			end_image_tint_color: None,
			end_font_string: String::new(),
			end_text_align: TextAlign::Left,
			end_text_baseline: TextBaseline::Alphabetic,
			end_text_direction: TextDirection::Ltr,
			end_text_render_mode: TextRenderMode::Bitmap,
			end_text_weight: 0.0,
			end_text_softness: 0.0,
		}
	}

	//==============================================================================
	/// 다음 명령 칸 받기. (지난번 칸을 다시 쓴다, 원본 acquireGeometryCommand)
	///
	/// # 돌려줌
	/// 받은 명령의 번호.
	//==============================================================================
	fn acquire_command(&mut self, command_type: GeometryCommandType) -> usize {
		let command_index = self.command_count;
		if command_index >= self.command_list.len() {
			self.command_list.push(GeometryCommand {
				command_type,
				texture: None,
				vertex_count: 0,
				local_vertex_data: Vec::new(),
				linear_position_data: Vec::new(),
				is_linear_position_valid: false,
				color: None,
				tint_color: None,
				entry: None,
				position_x: 0.0,
				position_y: 0.0,
				text_direction: TextDirection::Ltr,
				text_align: TextAlign::Left,
				text_baseline: TextBaseline::Alphabetic,
				text_weight: 0.0,
				text_softness: 0.0,
				sub_append_list: Vec::new(),
				sub_append_count: 0,
				atlas_entry: None,
			});
		}
		let geometry_command = &mut self.command_list[command_index];
		geometry_command.command_type = command_type;
		geometry_command.entry = None;
		geometry_command.atlas_entry = None;
		geometry_command.sub_append_count = 0;
		self.command_count = command_index + 1;
		command_index
	}
}

//==============================================================================
/// 컴포넌트가 쥐는 기하 캐시 자리. (복제한 컴포넌트는 빈 자리로 시작한다)
//==============================================================================
#[derive(Default)]
pub(crate) struct GeometryCacheSlot {
	pub(crate) geometry_cache: Option<Box<GeometryCache>>,
}

impl Clone for GeometryCacheSlot {
	//==============================================================================
	/// 도형 캐시 칸을 복제한다.
	//==============================================================================
	fn clone(&self) -> GeometryCacheSlot {
		GeometryCacheSlot::default()
	}
}

impl std::fmt::Debug for GeometryCacheSlot {
	//==============================================================================
	/// 도형 캐시 칸을 디버그 글자로 적는다.
	//==============================================================================
	fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		formatter.write_str(if self.geometry_cache.is_some() { "GeometryCacheSlot(Some)" } else { "GeometryCacheSlot(None)" })
	}
}

//==============================================================================
/// 프레임의 그리기 차례 하나에 남겨 둔 묶음. (버텍스 어레이와 버퍼, 담은 조각의 판)
//==============================================================================
struct RetainedFlush {
	vertex_array: Option<GlVertexArray>,
	vertex_buffer: Option<GlBuffer>,
	/// GPU 버퍼에 든 지난 조각 목록. (정점 수, 판, 판 0 은 바로 쓴 구간)
	previous_segment_list: Vec<(usize, u64)>,
	/// 지난 프레임 바로 쓴 구간의 정점을 이어 붙여 떠 둔 것. (이번 프레임에 같은 자리의 구간과 값을 견준다)
	previous_direct_data: Vec<f32>,
	/// 조각마다 previous_direct_data 안의 시작 자리. (float 수)
	previous_direct_offset_list: Vec<usize>,
	/// GPU 버퍼 저장소의 정점 수.
	buffer_vertex_count: usize,
	is_valid: bool,
}

//==============================================================================
/// 지금 묶음에 적은 조각 하나. (캐시 조각이거나 캐시 없이 바로 쓴 구간)
//==============================================================================
struct BatchSegment {
	/// 조각의 정점 수.
	vertex_count: usize,
	/// 캐시 조각의 판. (0 이면 바로 쓴 구간, 판은 1 부터 올라간다)
	version: u64,
	/// 묶음 배열에 옮기지 않고 미룬 정점. (캐시를 적으며 이미 쓴 조각과 바로 쓴 구간은 None)
	deferred_vertex_data: Option<Rc<Vec<f32>>>,
}

//==============================================================================
/// 이미지 스무딩 퀄리티. (원본 setImageSmoothingQuality 의 "low", "medium", "high")
/// - GL 은 LINEAR / NEAREST 둘뿐이라 원본처럼 보관만 한다.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageSmoothingQuality {
	/// 낮음. ("low")
	Low,
	/// 중간. ("medium")
	Medium,
	/// 높음. ("high", Graphic 의 처음 값)
	High,
}

//==============================================================================
/// 그래픽. (원본 Graphic, GL 컨텍스트에 Canvas2D 처럼 그리는 2D 렌더러)
/// - 엔진이 하나 들어 씬과 노드의 그리기 함수에 `&mut Graphic` 으로 넘기고, 그리기 밖에서는 `engine.get_graphic()`, `get_graphic_mut()` 로 꺼낸다. 좌표는 좌상 원점, 픽셀 단위다.
/// - 상태(변환, 전역 투명도, 블렌드 모드, 색, 글꼴, 정렬, 글자 방향)는 push_state, pop_state 로 쌓고 되돌린다. 프레임 첫머리(apply_settings)에 변환, 전역 투명도, 틴트, 블렌드 모드가 처음 값으로 돌아간다.
///
/// # 예제
/// 씬의 draw 에서 도형과 글자 그리기
/// ```rust,no_run
/// use vanilla::{Colors, Engine, EngineConfiguration, Graphic, Rect, Scene, SceneBase, TextAlign, TextBaseline, Vector2};
///
/// struct MainScene {
/// 	scene_base: SceneBase,
/// }
///
/// impl Scene for MainScene {
/// 	fn get_scene_base(&self) -> &SceneBase {
/// 		&self.scene_base
/// 	}
///
/// 	fn get_scene_base_mut(&mut self) -> &mut SceneBase {
/// 		&mut self.scene_base
/// 	}
///
/// 	fn draw(&mut self, graphic: &mut Graphic) {
/// 		graphic.push_state();
/// 		graphic.translate(640.0, 360.0);
/// 		graphic.rotate(0.25);
/// 		graphic.set_fill_color(Colors::WHITE);
/// 		graphic.draw_rect(Rect::create(-100.0, -60.0, 200.0, 120.0));
/// 		graphic.pop_state();
/// 		graphic.set_stroke_color("#ff8800");
/// 		graphic.draw_stroke_circle(Vector2::create(200.0, 200.0), 50.0, 4.0);
/// 		graphic.set_font_string("24px sans-serif");
/// 		graphic.set_text_align(TextAlign::Center);
/// 		graphic.set_text_baseline(TextBaseline::Middle);
/// 		graphic.set_fill_color(Colors::VANILLA);
/// 		graphic.draw_fill_text("Hello", 640.0, 620.0);
/// 	}
/// }
///
/// fn main() {
/// 	let mut engine_configuration = EngineConfiguration::new();
/// 	engine_configuration.reference_resolution_size = Vector2::create(1280.0, 720.0);
/// 	let engine = Engine::new(engine_configuration);
/// 	let main_scene = MainScene {
/// 		scene_base: SceneBase::new(),
/// 	};
/// 	if let Err(error) = engine.run(Box::new(main_scene)) {
/// 		eprintln!("{}", error);
/// 	}
/// }
/// ```
//==============================================================================
pub struct Graphic {
	gl: Rc<GlContext>,
	is_force_gizmos_visible: bool,
	is_image_smoothing_enabled: bool,
	image_smoothing_quality: ImageSmoothingQuality,
	is_image_mipmap_enabled: bool,
	image_mipmap_bias: f64,
	is_dynamic_atlas_enabled: bool,
	dynamic_atlas_page_size: u32,
	dynamic_atlas_maximum_image_size: u32,
	/// 실행 중 아틀라스. (켜고 처음 모을 때 짓는다)
	dynamic_atlas: Option<DynamicAtlas>,
	/// 지금 그리는 그림의 아틀라스 자리. (기하 캐시가 다시 그릴 때 쓴 것으로 적으려고 함께 적는다)
	dynamic_atlas_draw_entry: Option<Rc<DynamicAtlasEntry>>,
	shader_program: ShaderProgram,
	/// 드로우에 잠시 바꿔 끼우는 프로그램. (ShaderSprite 등)
	shader_program_override: Option<Rc<ShaderProgram>>,
	/// 이름으로 담아 둔 바꿔 끼울 프로그램. ((묶음 이름, 프로그램 이름) → 프로그램, 만들기에 실패했으면 None)
	shader_program_cache_table: HashMap<(&'static str, &'static str), Option<Rc<ShaderProgram>>>,
	/// 아래 유니폼 자리를 찾아 둔 셰이더 프로그램.
	uniform_location_program: Option<GlProgram>,
	model_matrix_location: Option<GlUniformLocation>,
	main_color_location: Option<GlUniformLocation>,
	tint_color_location: Option<GlUniformLocation>,
	global_alpha_location: Option<GlUniformLocation>,
	/// 기본 프로그램에 마지막으로 올린 틴트와 전역 투명도를 알고 있는지.
	is_uploaded_uniform_known: bool,
	/// 기본 프로그램에 마지막으로 올린 틴트. (r, g, b, a)
	uploaded_tint_color_value_list: [f64; 4],
	/// 기본 프로그램에 마지막으로 올린 전역 투명도.
	uploaded_global_alpha: f64,
	vertex_array: GlVertexArray,
	vertex_buffer: GlBuffer,
	vertex_data: Vec<f32>,
	/// draw_polyline 이 선마다 고쳐 쓰는 정점 짓기. (원본 POLYLINE_STROKE)
	polyline_stroke: PolylineStroke,
	white_texture: GlTexture,
	particle_shader_program: Option<ShaderProgram>,
	particle_vertex_array: Option<GlVertexArray>,
	particle_vertex_buffer: Option<GlBuffer>,
	particle_vertex_data: Vec<f32>,
	soft_disc_texture: Option<GlTexture>,
	batch_shader_program: Option<ShaderProgram>,
	/// 묶음 셰이더의 유니폼 자리와 마지막에 올린 값.
	batch_uniform_memory: BatchUniformMemory,
	batch_vertex_array: Option<GlVertexArray>,
	batch_vertex_buffer: Option<GlBuffer>,
	image_texture_cache: ImageTextureCache,
	text_string_texture_cache: TextStringTextureCache,
	transform_matrix: TransformMatrix,
	/// 상태 스택. (앞의 state_stack_depth 개가 쓰는 칸, 뒤 칸은 폰트 문자열 저장소를 다시 쓰려고 남겨 둔다)
	state_stack: Vec<GraphicState>,
	state_stack_depth: usize,
	global_alpha: f64,
	blend_mode: BlendMode,
	/// 지금 블렌드 모드의 셰이더 섞기 번호. (0 이면 고정 블렌딩)
	shader_blend_mode_index: i32,
	/// 셰이더 섞기 프로그램과 파티클 셰이더 섞기 프로그램. (처음 쓸 때 만든다)
	blend_shader_program: Option<ShaderProgram>,
	particle_blend_shader_program: Option<ShaderProgram>,
	/// 그릴 영역 아래를 떠 올 칸. (텍스처 형식마다 하나)
	backdrop_target_table: HashMap<OffscreenFormat, OffscreenTarget>,
	/// 프레임버퍼마다 색 텍스처 형식. (None 은 기본 프레임버퍼, 프레임마다 잊는다)
	framebuffer_format_table: HashMap<Option<GlFramebuffer>, OffscreenFormat>,
	/// 창(캔버스)을 RGB8 칸으로 옮길 수 있는지. (처음 떠 올 때 한 번 옮겨 보고 컨텍스트가 사는 동안 기억한다, None 이면 아직)
	is_canvas_blit_to_rgb8_allowed: Option<bool>,
	/// 바꿔 끼운 셰이더로 먼저 그려 둘 덧그림 칸. (처음 쓸 때 만든다)
	layer_target: Option<OffscreenTarget>,
	/// 열린 투명도 층. (begin_opacity_layer 가 쌓는다)
	opacity_layer_stack: Vec<OpacityLayer>,
	/// 다 쓴 투명도 층 칸. (다시 쓴다)
	opacity_layer_target_pool: Vec<OpacityLayerTarget>,
	/// 셰이더 섞기로 함께 그릴 파티클 쿼드의 영역. (저장소를 다시 쓴다)
	particle_group_rect_list: Vec<BackdropRect>,
	/// UI 뒤 흐림을 그리는지. (set_backdrop_blur_enabled, 처음 참)
	is_backdrop_blur_enabled: bool,
	/// UI 뒤 흐림의 해상도 배율. (set_backdrop_blur_resolution_scale, 처음 1)
	backdrop_blur_resolution_scale: f64,
	/// UI 뒤 흐림 켜기가 품질 항목 BackdropBlurEnabled 를 따르는지. (처음 따름, set_backdrop_blur_enabled 를 부르면 끈다)
	is_backdrop_blur_enabled_quality_following: bool,
	/// UI 뒤 흐림 해상도 배율이 품질 항목 BackdropBlurResolutionScale 을 따르는지. (처음 따름, set_backdrop_blur_resolution_scale 을 부르면 끈다)
	is_backdrop_blur_resolution_scale_quality_following: bool,
	/// 마지막으로 건 품질 설정 바뀜 차례 번호. (None 이면 다음 프레임 머리에 다시 건다)
	applied_backdrop_blur_quality_change_serial: Option<u64>,
	/// UI 뒤 흐림 그리개. (GL 자원은 처음 흐릴 때 짓는다)
	backdrop_blur_renderer: BackdropBlurRenderer,
	/// 흐림 결과를 묶음에 넣었을 때의 묶음 번호. (batch_generation 과 다르면 그 결과는 이미 그렸다)
	backdrop_blur_result_generation: i64,
	/// 그 묶음에 넣은 흐림 결과 칸 번호의 다음 번호.
	backdrop_blur_result_count: u32,
	fill_color: Color,
	stroke_color: Color,
	white_color: Color,
	image_tint_color: Option<Color>,
	font_string: String,
	text_align: TextAlign,
	text_baseline: TextBaseline,
	text_direction: TextDirection,
	/// 글자를 그리는 방식. (Bitmap 이나 DistanceField)
	text_render_mode: TextRenderMode,
	/// 거리장 글자의 획 굵기에 더하는 폭. (글자 크기에 대한 비율, 0 이면 글꼴 그대로)
	text_weight: f64,
	/// 거리장 글자의 가장자리 폭에 더하는 폭. (글자 크기에 대한 비율, 0 이면 화소 하나 폭)
	text_softness: f64,
	clip_stack: Vec<ClipEntry>,
	projection_matrix_array: [f32; 9],
	model_matrix_array: [f32; 9],
	applied_viewport_width: i32,
	applied_viewport_height: i32,
	text_bake_scale_step: f64,
	/// 배율이 움직이는 노드의 텍스트 베이크 스케일 양자화 단위. (text_bake_scale_step 이 0 일 때만 쓴다)
	text_bake_motion_scale_step: f64,
	/// 지금 그리는 노드의 배율이 지난 프레임과 달라 움직이는 중인지.
	is_text_bake_scale_moving: bool,
	is_text_pixel_snap_enabled: bool,
	draw_call_count: u32,
	draw_vertex_count: u32,
	last_frame_draw_call_count: u32,
	last_frame_draw_vertex_count: u32,
	culled_node_count: u32,
	last_frame_culled_node_count: u32,
	/// 이번 프레임에 화면 밖이라 그리기를 통째로 건너뛴 하위 트리 수.
	culled_subtree_count: u32,
	last_frame_culled_subtree_count: u32,
	/// 하위 트리째 그리기 건너뛰기. (기본 켬)
	is_subtree_culling_enabled: bool,
	/// 그리기 프레임 번호. (begin_frame_statistics 마다 하나씩 오른다, 노드가 지난 프레임에 그려졌는지 본다)
	draw_frame_number: u64,
	/// 보이는 사각형을 지역 좌표로 옮긴 경계 상자의 열쇠. (변환 a~f, 보이는 디바이스 사각형 넷)
	local_visible_key_list: [f64; 10],
	/// 지역 좌표의 보이는 경계 상자. (최소 x, 최소 y, 최대 x, 최대 y)
	local_visible_bounds: [f64; 4],
	is_local_visible_bounds_known: bool,
	/// 보이는 사각형을 한 디바이스 픽셀 좁혀 지금 변환의 지역 좌표로 옮긴 사각형. (최소 x, 최소 y, 최대 x, 최대 y, 이 안에 다 든 것은 보이는 사각형 안에 다 든다)
	local_inner_bounds: [f64; 4],
	/// 안쪽 사각형을 셈했는지. (변환이 축에 맞을 때만, 돌림이나 기울임이 있으면 false)
	is_local_inner_bounds_known: bool,
	/// 지금 자르기 상태의 번호. (자르기를 걸면 새 번호, 풀면 걸기 전 번호로 돌아간다, 자르기가 없으면 0)
	clip_state_serial: u64,
	/// 자르기를 걸 때마다 하나씩 오르는 수.
	clip_state_serial_counter: u64,
	/// 하위 트리가 보이는 사각형 안에 다 든 노드를 그리는 동안 그 때의 자르기 상태 번호와 뷰포트 크기. (None 이면 없음)
	inside_visible_state: Option<(u64, i32, i32)>,
	frame_number: u64,
	round_rect_unit_table: [(f64, f64); ROUND_RECT_POSITION_COUNT],
	is_batching_enabled: bool,
	batch_suspend_depth: u32,
	batch_vertex_data: Vec<f32>,
	batch_vertex_count: usize,
	/// 쌓인 정점이 쓰는 텍스처. (칸 번호 차례, 앞의 batch_texture_count 칸)
	batch_texture_list: [Option<GlTexture>; BATCH_TEXTURE_SLOT_LIMIT],
	batch_texture_count: usize,
	/// 텍스처 칸 수. (기기의 MAX_TEXTURE_IMAGE_UNITS 와 BATCH_TEXTURE_SLOT_LIMIT 가운데 작은 것, 묶음 자원을 지을 때 정한다)
	batch_texture_slot_count: usize,
	/// 자르기 사각형 표. (칸마다 왼쪽, 위, 오른쪽, 아래 디바이스 픽셀)
	batch_clip_rect_data: [f32; BATCH_CLIP_SLOT_CAPACITY * 4],
	/// 표에 적은 칸 수. (0 번 자르지 않는 칸 포함)
	batch_clip_rect_count: usize,
	/// 묶음을 그릴 때마다 늘어나는 번호. (자르기 칸 번호가 지금 묶음 것인지 견준다)
	batch_generation: i64,
	/// 축에 맞는 자르기(셰이더로 자르기)가 걸렸는지.
	is_shader_clip_active: bool,
	/// 걸린 셰이더 자르기를 모두 겹친 사각형. (디바이스 픽셀, 왼쪽, 위, 오른쪽, 아래)
	shader_clip_rect: [f32; 4],
	/// 지금 셰이더 자르기의 표 칸 번호. (shader_clip_slot_generation 이 지금 묶음이 아니면 다시 적는다)
	shader_clip_slot: usize,
	shader_clip_slot_generation: i64,
	/// 스텐실에 적은 자르기 수. (돌아간 자르기, 둥근 자르기)
	stencil_clip_depth: i32,
	/// 묶지 않는 그리기에 셰이더 자르기를 가위로 걸어 두었는지.
	is_clip_scissor_enabled: bool,
	/// 기본 프레임버퍼가 멀티샘플인지. (-1 모름, 0 아님, 1 멀티샘플)
	framebuffer_sample_state: i32,
	/// 화면 MSAA 길. (원본 #screenMsaaPath, 엔진이 붙일 때 엔진 설정의 screen_msaa_path 로 정한다, 따로 지은 Graphic 은 Canvas)
	screen_msaa_path: crate::core::qualitysettings::ScreenMsaaPath,
	/// 엔진 화면 판. (원본 #screenFramebuffer, Engine 길일 때만)
	screen_framebuffer: Option<crate::core::screenframebuffer::ScreenFramebuffer>,
	/// 창(캔버스) 기본 프레임 버퍼의 표본 수. (원본 #canvasSampleCount, 생성 때 읽음, 멀티샘플이 아니면 0)
	canvas_sample_count: i32,
	/// 바라는 화면 표본 수. (원본 #requestedScreenSampleCount, Canvas 길에서는 다음 실행부터 걸린다)
	requested_screen_sample_count: i32,
	is_culling_enabled: bool,
	/// 프레임이 끝난 뒤에도 그린 것을 남기는지. (원본 생성 인자 preserveDrawingBuffer, 켜면 프레임 첫머리에 색을 비우지 않는다)
	is_drawing_buffer_preserved: bool,
	/// 3D 색 공간. (원본 #colorSpace, 생성 때 정함, 2D 묶음은 어느 값이든 감마 공간에서 합성한다)
	color_space: crate::core::colorspace::ColorSpace,
	/// 컴포넌트가 그린 정점을 캐시해 두고 바뀐 것만 다시 셈할지. (기본 켜짐)
	is_geometry_caching_enabled: bool,
	/// 지금 적는 기하 캐시. (draw_component 가 컴포넌트의 draw 를 부르는 동안만)
	geometry_active_cache: Option<Box<GeometryCache>>,
	/// 정점을 적을 명령. (글 명령 안이나 이동만 다시 걸며 떠 두는 동안의 명령 번호)
	geometry_capture_target: Option<usize>,
	/// 정점 셈을 바꾸는 설정이 바뀔 때마다 늘린다. (다르면 캐시를 다시 적는다)
	geometry_cache_generation: u64,
	/// 기하 캐시가 마지막으로 본 글꼴 등록 수. (늘면 세대를 올린다)
	geometry_font_registration_count: u64,
	geometry_cache_hit_count: u32,
	last_frame_geometry_cache_hit_count: u32,
	geometry_rebuild_count: u32,
	last_frame_geometry_rebuild_count: u32,
	/// 캐시 조각의 디바이스 정점을 고쳐 쓸 때마다 올리는 수.
	geometry_version_counter: u64,
	/// 이번 프레임에 그린 묶음 수. (남김 칸 번호)
	batch_flush_index: usize,
	/// 그리기 차례마다의 남김 칸.
	batch_retained_flush_list: Vec<RetainedFlush>,
	/// 지금 묶음이 쓰는 남김 칸 번호. (None 이면 남기지 않는 묶음)
	batch_retained_flush: Option<usize>,
	/// 지금 묶음의 조각. (캐시 조각과 바로 쓴 구간)
	batch_segment_list: Vec<BatchSegment>,
	batch_deferred_segment_count: usize,
	/// 남긴 묶음에서 고쳐 올릴 정점 범위. ((시작, 끝), 묶음을 그릴 때마다 다시 쓴다)
	batch_dirty_range_list: Vec<(usize, usize)>,
	/// 이번 묶음 바로 쓴 구간의 정점을 이어 붙인 것과 조각마다의 시작 자리. (그린 뒤 남김 칸의 지난 값과 맞바꾼다)
	batch_direct_data: Vec<f32>,
	batch_direct_offset_list: Vec<usize>,
	/// 묶음 GPU 버퍼로 올린 바이트의 누적. (시험이 프레임 앞뒤 차이로 읽는다)
	batch_upload_byte_count: u64,
	/// 캐시 조각의 정점을 묶음 배열에 옮기지 않고 미루는지. (지난 프레임 같은 차례가 조각만으로 찼을 때만)
	is_batch_segment_deferring: bool,
	retained_batch_count: u32,
	last_frame_retained_batch_count: u32,
}

//==============================================================================
/// run_external_pass 가 끝나면(패닉해도) 2D 상태를 되돌리는 가드.
//==============================================================================
struct ExternalPassGuard<'a> {
	graphic: &'a mut Graphic,
	/// 패스 앞에서 스텐실에 적어 둔 셰이더 자르기 수. (되돌릴 때 지운다)
	shader_clip_count: usize,
}

impl Drop for ExternalPassGuard<'_> {
	//==============================================================================
	/// 2D 상태 되돌리기.
	//==============================================================================
	fn drop(&mut self) {
		// pass 가 받은 GlContext 는 상태 캐시를 거치므로 잊지 않고 되돌린다. (원본 runExternalPass 와 같음)
		self.graphic.restore_render_state();
		if self.shader_clip_count > 0 {
			self.graphic.write_shader_clips_to_stencil(false);
		}
		else {
			self.graphic.restore_stencil_clip_state();
		}
	}
}

impl Graphic {
	//==============================================================================
	/// 생성. (preserve_drawing_buffer 는 원본 생성 인자 preserveDrawingBuffer, 엔진 설정의 같은 이름 값을 넘긴다)
	///
	/// # 인자
	/// - `gl`: 그릴 GL 컨텍스트. (Graphic 이 가진다)
	/// - `preserve_drawing_buffer`: 프레임이 끝난 뒤에도 그린 것을 남길지. (켜면 프레임 첫머리에 색을 비우지 않는다)
	/// - `color_space`: 3D 색 공간. (원본 생성 인자 colorSpace, 엔진 설정의 color_space 를 넘긴다, 2D 는 어느 값이든 감마 공간)
	///
	/// # 돌려줌
	/// 만든 그래픽. 기본 셰이더의 컴파일이나 링크, GL 객체(버텍스 어레이, 버퍼, 텍스처) 만들기에 실패하면 그 오류 글을 담은 Err.
	//==============================================================================
	pub fn new(gl: glow::Context, preserve_drawing_buffer: bool, color_space: crate::core::colorspace::ColorSpace) -> Result<Graphic, String> {
		Graphic::new_with_context(Rc::new(GlContext::new(gl)), preserve_drawing_buffer, color_space)
	}

	//==============================================================================
	/// 엔진 GL 컨텍스트로 생성. (OpenGL 이나 끼운 그래픽 장치, 나머지는 new 와 같다)
	//==============================================================================
	pub(crate) fn new_with_context(gl: Rc<GlContext>, preserve_drawing_buffer: bool, color_space: crate::core::colorspace::ColorSpace) -> Result<Graphic, String> {
		// 그림 텍스처를 되읽는 쪽(Canvas2D 의 drawImage)도 같은 컨텍스트를 쓴다.
		crate::core::imagetexturecache::register_pixel_read_context(&gl);
		// 상태 캐시. (원본 WebGLStateCache.attach, 엔진의 상태 함수가 이것을 거쳐 부르고, 그리는 중 상태 읽기는 기억한 값으로 답한다)
		crate::core::glstatecache::attach(&gl);
		// 읽은 그림을 미리 올릴 수 있는 주인으로 알린다. (원본 DecodedImageStore.registerOwner)
		crate::core::decodedimagestore::register_owner(&gl);
		// 기본 셰이더, 버텍스 어레이, 버텍스 버퍼, 흰 텍스처, 고정 렌더 상태.
		let vertex_data = vec![0.0f32; VERTEX_CAPACITY * FLOATS_PER_VERTEX];
		let (shader_program, vertex_array, vertex_buffer, white_texture) = Graphic::create_core_resources(&gl, &vertex_data)?;
		reachableprogram::note_once("Graphic", Graphic::note_reachable_programs);
		// 창(캔버스) 기본 프레임 버퍼의 표본 수. (원본 #canvasSampleCount, 멀티샘플이 아니면 0)
		let canvas_sample_count = unsafe { crate::core::glstatecache::get_parameter_i32(&gl, glow::SAMPLES) }.max(0);

		Ok(Graphic {
			gl,
			is_force_gizmos_visible: false,
			is_image_smoothing_enabled: true,
			image_smoothing_quality: ImageSmoothingQuality::High,
			is_image_mipmap_enabled: false,
			image_mipmap_bias: 0.0,
			is_dynamic_atlas_enabled: false,
			dynamic_atlas_page_size: 2048,
			dynamic_atlas_maximum_image_size: 256,
			dynamic_atlas: None,
			dynamic_atlas_draw_entry: None,
			shader_program,
			shader_program_override: None,
			shader_program_cache_table: HashMap::new(),
			uniform_location_program: None,
			model_matrix_location: None,
			main_color_location: None,
			tint_color_location: None,
			global_alpha_location: None,
			is_uploaded_uniform_known: false,
			uploaded_tint_color_value_list: [0.0; 4],
			uploaded_global_alpha: 1.0,
			vertex_array,
			vertex_buffer,
			vertex_data,
			polyline_stroke: PolylineStroke::new(),
			white_texture,
			particle_shader_program: None,
			particle_vertex_array: None,
			particle_vertex_buffer: None,
			particle_vertex_data: Vec::new(),
			soft_disc_texture: None,
			batch_shader_program: None,
			batch_uniform_memory: BatchUniformMemory::default(),
			batch_vertex_array: None,
			batch_vertex_buffer: None,
			image_texture_cache: ImageTextureCache::new(),
			text_string_texture_cache: TextStringTextureCache::new(),
			transform_matrix: TransformMatrix::identity(),
			state_stack: Vec::new(),
			state_stack_depth: 0,
			global_alpha: 1.0,
			blend_mode: BlendMode::Normal,
			shader_blend_mode_index: 0,
			blend_shader_program: None,
			particle_blend_shader_program: None,
			backdrop_target_table: HashMap::new(),
			framebuffer_format_table: HashMap::new(),
			is_canvas_blit_to_rgb8_allowed: None,
			layer_target: None,
			opacity_layer_stack: Vec::new(),
			opacity_layer_target_pool: Vec::new(),
			particle_group_rect_list: Vec::with_capacity(SHADER_BLEND_PARTICLE_GROUP_CAPACITY),
			is_backdrop_blur_enabled: true,
			backdrop_blur_resolution_scale: 1.0,
			is_backdrop_blur_enabled_quality_following: true,
			is_backdrop_blur_resolution_scale_quality_following: true,
			applied_backdrop_blur_quality_change_serial: None,
			backdrop_blur_renderer: BackdropBlurRenderer::new(),
			backdrop_blur_result_generation: -1,
			backdrop_blur_result_count: 0,
			fill_color: Color::black(),
			stroke_color: Color::black(),
			white_color: Color::white(),
			image_tint_color: None,
			font_string: String::from("10px sans-serif"),
			text_align: TextAlign::Start,
			text_baseline: TextBaseline::Alphabetic,
			text_direction: TextDirection::Inherit,
			text_render_mode: TextRenderMode::Bitmap,
			text_weight: 0.0,
			text_softness: 0.0,
			clip_stack: Vec::new(),
			projection_matrix_array: [0.0; 9],
			model_matrix_array: [0.0; 9],
			applied_viewport_width: 0,
			applied_viewport_height: 0,
			text_bake_scale_step: DEFAULT_TEXT_BAKE_SCALE_STEP,
			text_bake_motion_scale_step: DEFAULT_TEXT_BAKE_SCALE_STEP,
			is_text_bake_scale_moving: false,
			is_text_pixel_snap_enabled: false,
			draw_call_count: 0,
			draw_vertex_count: 0,
			last_frame_draw_call_count: 0,
			last_frame_draw_vertex_count: 0,
			culled_node_count: 0,
			last_frame_culled_node_count: 0,
			culled_subtree_count: 0,
			last_frame_culled_subtree_count: 0,
			is_subtree_culling_enabled: true,
			draw_frame_number: 0,
			local_visible_key_list: [f64::NAN; 10],
			local_visible_bounds: [0.0; 4],
			is_local_visible_bounds_known: false,
			local_inner_bounds: [0.0; 4],
			is_local_inner_bounds_known: false,
			clip_state_serial: 0,
			clip_state_serial_counter: 0,
			inside_visible_state: None,
			frame_number: 0,
			round_rect_unit_table: build_round_rect_unit_table(),
			is_batching_enabled: true,
			batch_suspend_depth: 0,
			batch_vertex_data: vec![0.0; BATCH_INITIAL_VERTEX_CAPACITY * BATCH_FLOATS_PER_VERTEX],
			batch_vertex_count: 0,
			batch_texture_list: [None; BATCH_TEXTURE_SLOT_LIMIT],
			batch_texture_count: 0,
			batch_texture_slot_count: 1,
			batch_clip_rect_data: create_batch_clip_rect_data(),
			batch_clip_rect_count: 1,
			batch_generation: 0,
			is_shader_clip_active: false,
			shader_clip_rect: [0.0; 4],
			shader_clip_slot: 0,
			shader_clip_slot_generation: -1,
			stencil_clip_depth: 0,
			is_clip_scissor_enabled: false,
			framebuffer_sample_state: -1,
			screen_msaa_path: crate::core::qualitysettings::ScreenMsaaPath::Canvas,
			screen_framebuffer: None,
			canvas_sample_count,
			requested_screen_sample_count: canvas_sample_count,
			is_culling_enabled: true,
			is_drawing_buffer_preserved: preserve_drawing_buffer,
			color_space,
			is_geometry_caching_enabled: true,
			geometry_active_cache: None,
			geometry_capture_target: None,
			geometry_cache_generation: 0,
			geometry_font_registration_count: 0,
			geometry_cache_hit_count: 0,
			last_frame_geometry_cache_hit_count: 0,
			geometry_rebuild_count: 0,
			last_frame_geometry_rebuild_count: 0,
			geometry_version_counter: 0,
			batch_flush_index: 0,
			batch_retained_flush_list: Vec::new(),
			batch_retained_flush: None,
			batch_segment_list: Vec::new(),
			batch_deferred_segment_count: 0,
			batch_dirty_range_list: Vec::new(),
			batch_direct_data: Vec::new(),
			batch_direct_offset_list: Vec::new(),
			batch_upload_byte_count: 0,
			is_batch_segment_deferring: false,
			retained_batch_count: 0,
			last_frame_retained_batch_count: 0,
		})
	}

	//==============================================================================
	/// 처음 쓸 때 짓는 프로그램을 셰이더 적기에 알리기. (어느 게임에서나 쓸 수 있고 열 남짓한 작은 것이라 그래픽을 지을 때 모두 적는다)
	/// - 뒤 흐림은 품질 항목 BackdropBlurEnabled 가 끄고, 패스의 갈래는 시그마와 화면의 배율과 해상도 배율이 정한다.
	/// - 묶어 그리기의 글은 텍스처 칸 수가 정한다. 적는 기계의 칸이 모자라도 다른 기계는 한도까지 쓰므로 가장 많은 것을 적는다. (적는 기계의 것은 지을 때 적힌다)
	//==============================================================================
	fn note_reachable_programs(programs: &ReachablePrograms) {
		programs.add("Graphic/batch", BATCH_VERTEXSHADER_SOURCE, &create_batch_fragment_shader_source(BATCH_TEXTURE_SLOT_LIMIT));
		programs.add("Graphic/blend", VERTEXSHADER_SOURCE, BLEND_FRAGMENTSHADER_SOURCE);
		programs.add("Graphic/particle", PARTICLE_VERTEXSHADER_SOURCE, PARTICLE_FRAGMENTSHADER_SOURCE);
		programs.add("Graphic/particle blend", PARTICLE_VERTEXSHADER_SOURCE, PARTICLE_BLEND_FRAGMENTSHADER_SOURCE);
		BackdropBlurRenderer::note_reachable_programs(programs);
		crate::core::screenframebuffer::ScreenFramebuffer::note_reachable_programs(programs);
	}

	//==============================================================================
	/// 기본 자원 짓기. (기본 셰이더, 버텍스 어레이와 버퍼, 흰 텍스처, 고정 렌더 상태. 생성과 컨텍스트 되살림이 같은 길로 짓는다, 원본 createCoreResources)
	///
	/// # 인자
	/// - `gl`: 그릴 GL 컨텍스트.
	/// - `vertex_data`: 버텍스 버퍼 크기를 정하는 버텍스 배열.
	///
	/// # 돌려줌
	/// (기본 셰이더, 버텍스 어레이, 버텍스 버퍼, 흰 텍스처). 짓지 못하면 그 오류 글.
	//==============================================================================
	fn create_core_resources(gl: &GlContext, vertex_data: &[f32]) -> Result<(ShaderProgram, GlVertexArray, GlBuffer, GlTexture), String> {
		// 셰이더 프로그램.
		let shader_program = ShaderProgram::new(gl, VERTEXSHADER_SOURCE, FRAGMENTSHADER_SOURCE)?;

		// 버텍스 어레이 / 버텍스 버퍼. (스트리밍, 인터리브 x/y/u/v)
		let (vertex_array, vertex_buffer) = create_stream_vertex_input(gl, &shader_program, "GraphicVertices", vertex_data.len() * 4, FLOATS_PER_VERTEX * 4, &[("vertexPosition", VertexFormat::Float2, 0), ("vertexTextureCoordinate", VertexFormat::Float2, 8)])?;

		// 단색 도형용 1x1 흰색 텍스처.
		let white_texture = gl.create_device_texture(&TextureDescriptor {
			initial_data: Some(TextureData { format: TextureFormat::Rgba8Unorm, image_list: &[&[255, 255, 255, 255]] }),
			..TextureDescriptor::new_plane("GraphicWhite", TextureFormat::Rgba8Unorm, [1, 1], SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::Repeat))
		})?;

		// 고정 렌더 상태.
		unsafe {
			crate::core::glstatecache::enable(gl, glow::BLEND);
			crate::core::glstatecache::blend_func(gl, glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
			crate::core::glstatecache::disable(gl, glow::DEPTH_TEST);
			crate::core::glstatecache::disable(gl, glow::CULL_FACE);
		}

		// 텍스처 유닛 고정.
		shader_program.use_program(gl);
		let main_texture_location = shader_program.get_uniform_location(gl, "mainTexture");
		let texture_lod_bias_location = shader_program.get_uniform_location(gl, "textureLodBias");
		unsafe {
			gl.uniform_1_i32(main_texture_location.as_ref(), 0);
			gl.uniform_1_f64(texture_lod_bias_location.as_ref(), 0.0);
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
		}

		Ok((shader_program, vertex_array, vertex_buffer, white_texture))
	}

	//==============================================================================
	/// 끼운 그래픽 장치의 프레임 열기. (플랫폼의 프레임 고리가 그리기 앞에 부른다, OpenGL 은 하는 일이 없다)
	///
	/// # 인자
	/// - `screen_width`, `screen_height`: 화면(창 안쪽) 크기. (물리 픽셀)
	//==============================================================================
	#[cfg(not(target_arch = "wasm32"))]
	pub(crate) fn begin_device_frame(&self, screen_width: u32, screen_height: u32) {
		self.gl.begin_device_frame([screen_width, screen_height]);
	}

	//==============================================================================
	/// 끼운 그래픽 장치의 프레임 닫기. (플랫폼의 프레임 고리가 화면을 넘기기 앞에 부른다)
	/// - OpenGL 은 창의 기본 프레임 버퍼를 묶어 둔다. 맥의 OpenGL 은 다른 판이 묶인 채로 넘기면 창에 아무것도 내지 않는다.
	///   (엔진 화면 판은 다음 프레임의 begin_screen_frame 이 다시 묶는다)
	//==============================================================================
	#[cfg(not(target_arch = "wasm32"))]
	pub(crate) fn end_device_frame(&self) {
		if self.gl.is_opengl() && !self.is_context_lost() {
			unsafe {
				crate::core::glstatecache::bind_exact_framebuffer(&self.gl, glow::FRAMEBUFFER, None);
			}
		}
		self.gl.end_device_frame();
	}

	//==============================================================================
	/// 끼운 그래픽 장치에 프로그램이 끝난다고 알리기. (플랫폼의 프레임 고리가 끝날 때 부른다, OpenGL 은 하는 일이 없다)
	//==============================================================================
	#[cfg(not(target_arch = "wasm32"))]
	pub(crate) fn prepare_device_exit(&self) {
		self.gl.prepare_device_exit();
	}

	//==============================================================================
	/// 프레임이 끝난 뒤에도 그린 것을 남기는지. (원본 preserveDrawingBuffer)
	///
	/// # 돌려줌
	/// 생성 인자 preserve_drawing_buffer 의 값.
	//==============================================================================
	pub fn is_drawing_buffer_preserved(&self) -> bool {
		self.is_drawing_buffer_preserved
	}

	//==============================================================================
	/// 설정 반영. (매 프레임 시작 시 엔진이 호출)
	/// - 드로잉 버퍼 크기 변화 감지 및 뷰포트/프로젝션 갱신.
	/// - 프레임 시작 기준 상태로 리셋.
	/// - 브라우저는 preserveDrawingBuffer 가 꺼져 있으면 화면에 낸 뒤 드로잉 버퍼를 비워 준다. 창은 화면을 넘긴 뒤의 뒷 버퍼가 정해져 있지 않아 여기서 직접 비운다.
	///   켜져 있으면 원본처럼 색을 비우지 않는다. (원본 applySettings 는 스텐실만 비운다. 지난 프레임 그림 위에 그리고, 데스크탑은 플랫폼이 지난 프레임 그림을 되살려 둔다)
	///
	/// # 인자
	/// - `drawing_buffer_width`: 드로잉 버퍼 너비. (픽셀, 뷰포트와 프로젝션에 쓴다)
	/// - `drawing_buffer_height`: 드로잉 버퍼 높이. (픽셀)
	//==============================================================================
	pub fn apply_settings(&mut self, drawing_buffer_width: i32, drawing_buffer_height: i32) {
		self.frame_number += 1;
		self.text_string_texture_cache.begin_frame();
		self.shader_program_override = None;

		// 뷰포트/프로젝션 갱신.
		if drawing_buffer_width != self.applied_viewport_width || drawing_buffer_height != self.applied_viewport_height {
			unsafe {
				crate::core::glstatecache::viewport(&self.gl, 0, 0, drawing_buffer_width, drawing_buffer_height);
			}
			let safe_width = drawing_buffer_width.max(1) as f64;
			let safe_height = drawing_buffer_height.max(1) as f64;
			self.projection_matrix_array = [(2.0 / safe_width) as f32, 0.0, 0.0, 0.0, (-2.0 / safe_height) as f32, 0.0, -1.0, 1.0, 1.0];
			self.applied_viewport_width = drawing_buffer_width;
			self.applied_viewport_height = drawing_buffer_height;
		}

		// 프로그램/버퍼 바인딩 및 프로젝션 업로드. (바깥 GL 이 바꾼 묶음은 상태 캐시가 알므로 따로 잊지 않는다)
		self.use_shader_program(&self.shader_program);
		let projection_matrix_location = self.shader_program.get_uniform_location(&self.gl, "projectionMatrix");
		unsafe {
			self.gl.set_device_vertex_input(Some(self.vertex_array));
			self.gl.uniform_matrix_3_f32_slice(projection_matrix_location.as_ref(), false, &self.projection_matrix_array);
		}

		// 프레임 시작 기준 상태로 리셋. (프레임버퍼의 색 형식은 프레임 사이에 렌더 타겟을 다시 만들었을 수 있어 잊는다)
		self.state_stack_depth = 0;
		self.is_uploaded_uniform_known = false;
		self.batch_uniform_memory.forget_values();
		self.framebuffer_format_table.clear();
		self.backdrop_blur_renderer.begin_frame(&self.gl);
		self.transform_matrix.set_identity();
		self.global_alpha = 1.0;
		self.image_tint_color = None;
		self.batch_vertex_count = 0;
		self.clear_batch_textures();
		self.batch_clip_rect_count = 1;
		self.apply_blend_mode(BlendMode::Normal);

		// 기본 프레임버퍼가 멀티샘플인지 처음 한 번 읽어 둔다. (프레임 첫머리는 기본 프레임버퍼를 칠한다, 엔진 화면 판을 묶은 동안은 읽지 않고 판의 표본 수를 따른다)
		let is_screen_framebuffer_bound = self.screen_framebuffer.as_ref().map(|screen_framebuffer| screen_framebuffer.has_framebuffer()).unwrap_or(false);
		if self.framebuffer_sample_state < 0 && !is_screen_framebuffer_bound {
			if let Some(is_multisampled) = read_default_framebuffer_multisampled(&self.gl) {
				self.framebuffer_sample_state = if is_multisampled {
					1
				}
				else {
					0
				};
			}
		}

		// 클리핑 상태 리셋. (비정상 종료로 스택이 남아 있어도 복구)
		unsafe {
			if !self.clip_stack.is_empty() {
				self.clip_stack.clear();
				crate::core::glstatecache::disable(&self.gl, glow::STENCIL_TEST);
			}
			self.clip_state_serial = 0;
			self.inside_visible_state = None;
			self.stencil_clip_depth = 0;
			self.is_shader_clip_active = false;
			self.shader_clip_slot = 0;
			if self.is_clip_scissor_enabled {
				crate::core::glstatecache::disable(&self.gl, glow::SCISSOR_TEST);
				self.is_clip_scissor_enabled = false;
			}
			crate::core::glstatecache::color_mask(&self.gl, true, true, true, true);
			self.gl.clear_stencil(0);
			if self.is_drawing_buffer_preserved {
				self.gl.clear(glow::STENCIL_BUFFER_BIT);
			}
			else {
				crate::core::glstatecache::clear_color(&self.gl, 0.0, 0.0, 0.0, 1.0);
				self.gl.clear(glow::COLOR_BUFFER_BIT | glow::STENCIL_BUFFER_BIT);
			}
		}
		crate::core::glstatecache::take_stencil_written(&self.gl, || crate::graphics3d::read_framebuffer_binding(&self.gl));
	}

	//==============================================================================
	/// 프레임 마무리. (엔진이 화면을 넘기기 전에 호출)
	//==============================================================================
	pub fn end_frame(&mut self) {
		self.flush_batch();
		self.gl.delete_settled_programs();
		if self.frame_number.is_multiple_of(IMAGE_TEXTURE_SWEEP_INTERVAL) {
			self.image_texture_cache.sweep(&self.gl);
			if self.dynamic_atlas.as_mut().is_some_and(|dynamic_atlas| dynamic_atlas.sweep(&self.gl)) {
				self.geometry_cache_generation += 1;
			}
		}
		self.release_color_mask();
	}

	//==============================================================================
	/// 셰이더 프로그램을 사용 중으로 건다. (원본 useShaderProgram, 상태 캐시가 이미 이 프로그램을 쓴다고 기억하면 ShaderProgram::use_program 이 건너뛴다)
	/// - Graphic 은 쓰게 한 프로그램을 따로 기억하지 않는다. 게임이 같은 컨텍스트로 다른 프로그램을 쓰게 해도 다음 그리기가 제 프로그램을 다시 건다.
	//==============================================================================
	fn use_shader_program(&self, shader_program: &ShaderProgram) {
		shader_program.use_program(&self.gl);
	}

	//==============================================================================
	/// 텍스처 유닛 0 에 텍스처를 바인드한다. (원본 bindTexture, 상태 캐시가 이미 묶였다고 기억하면 다시 묶지 않는다)
	/// - 활성 유닛이 0 번이 아니면 0 번으로 돌린다. (게임이 다른 유닛을 활성으로 두고 돌아와도 0 번에 묶는다)
	//==============================================================================
	fn bind_main_texture(&self, texture: GlTexture) {
		unsafe {
			if !crate::core::glstatecache::is_active_texture(&self.gl, glow::TEXTURE0) {
				crate::core::glstatecache::active_texture(&self.gl, glow::TEXTURE0);
			}
			if crate::core::glstatecache::is_texture_bound(&self.gl, glow::TEXTURE0, glow::TEXTURE_2D, Some(texture)) {
				return;
			}
			crate::core::glstatecache::bind_texture(&self.gl, glow::TEXTURE_2D, Some(texture));
		}
	}

	//==============================================================================
	/// 2D 그리기 상태 맞추기. (원본 applyDrawState, 그리기 바로 앞에서 부른다)
	/// - 섞기(켬, FUNC_ADD, 지금 블렌드 모드의 인자), 깊이 시험과 면 가리기 끔, 드로잉 버퍼 전체 뷰포트, 자르기 가위가 아니면 가위 끔.
	/// - 상태 캐시가 이미 그렇다고 기억하는 것은 다시 걸지 않는다. (바뀌지 않은 프레임에는 GL 을 더 부르지 않는다)
	///   게임이 run_external_pass 밖에서 같은 컨텍스트로 이것들을 바꿔 두고 돌아와도 다음 2D 그리기가 맞게 된다.
	//==============================================================================
	fn apply_draw_state(&self) {
		let gl: &GlContext = &self.gl;
		let (source_factor, destination_factor) = self.blend_mode.get_blend_function().unwrap_or((glow::ONE, glow::ONE_MINUS_SRC_ALPHA));
		// 흔한 때. (섞기 인자만 바뀌거나 아무것도 바뀌지 않은 그리기)
		if crate::core::glstatecache::is_flat_draw_state(gl, !self.is_clip_scissor_enabled, [0, 0, self.applied_viewport_width, self.applied_viewport_height]) {
			if !crate::core::glstatecache::is_blend_function(gl, source_factor, destination_factor) {
				unsafe {
					crate::core::glstatecache::blend_func(gl, source_factor, destination_factor);
				}
			}
			return;
		}
		unsafe {
			if !crate::core::glstatecache::is_capability_set(gl, glow::BLEND, true) {
				crate::core::glstatecache::enable(gl, glow::BLEND);
			}
			if !crate::core::glstatecache::is_capability_set(gl, glow::DEPTH_TEST, false) {
				crate::core::glstatecache::disable(gl, glow::DEPTH_TEST);
			}
			if !crate::core::glstatecache::is_capability_set(gl, glow::CULL_FACE, false) {
				crate::core::glstatecache::disable(gl, glow::CULL_FACE);
			}
			if !self.is_clip_scissor_enabled && !crate::core::glstatecache::is_capability_set(gl, glow::SCISSOR_TEST, false) {
				crate::core::glstatecache::disable(gl, glow::SCISSOR_TEST);
			}
			if !crate::core::glstatecache::is_blend_equation(gl, glow::FUNC_ADD) {
				crate::core::glstatecache::blend_equation(gl, glow::FUNC_ADD);
			}
			if !crate::core::glstatecache::is_blend_function(gl, source_factor, destination_factor) {
				crate::core::glstatecache::blend_func(gl, source_factor, destination_factor);
			}
			if !crate::core::glstatecache::is_viewport(gl, 0, 0, self.applied_viewport_width, self.applied_viewport_height) {
				crate::core::glstatecache::viewport(gl, 0, 0, self.applied_viewport_width, self.applied_viewport_height);
			}
		}
	}

	//==============================================================================
	/// 기본 경로의 버텍스 어레이 묶기. (원본 bindDefaultVertexArray, 상태 캐시가 이미 묶였다고 기억하면 다시 묶지 않는다, 정점 버퍼는 올리는 함수가 스스로 묶는다)
	//==============================================================================
	fn bind_default_vertex_array(&self) {
		if !crate::core::glstatecache::is_vertex_array_bound(&self.gl, Some(self.vertex_array)) {
			self.gl.set_device_vertex_input(Some(self.vertex_array));
		}
	}

	//==============================================================================
	/// 색 쓰기 마스크를 모든 채널로 되돌리기. (GL 을 밖에 내줄 때와 프레임 끝, 상태 캐시가 이미 그렇다고 기억하면 부르지 않는다)
	/// - apply_color_mask 가 데스크탑 기본 프레임버퍼에서 알파를 끈다. 밖의 GL 코드(렌더 타겟에 그리는 3D 같은 것)는 모든 채널을 쓰는 마스크를 기대한다.
	///   (원본과 웹은 기본 프레임버퍼에 알파가 없어 마스크를 바꾸지 않는다)
	//==============================================================================
	fn release_color_mask(&self) {
		if crate::core::glstatecache::is_color_mask(&self.gl, true, true, true, true) {
			return;
		}
		unsafe {
			crate::core::glstatecache::color_mask(&self.gl, true, true, true, true);
		}
	}

	//==============================================================================
	/// 색 쓰기 마스크 걸기. (기본 프레임버퍼에 그릴 때는 알파를 쓰지 않는다, 그리기 직전에 부른다)
	/// - 원본과 웹은 캔버스가 alpha: false 라 화면의 알파가 늘 1 이다. 데스크탑 기본 프레임버퍼는 알파 8 비트가 있어,
	///   알파를 낮추는 모드(source-out, xor, destination-out 같은 것) 뒤에 DST_ALPHA 를 쓰는 모드와 셰이더 섞기가 웹과 다르게 나왔다.
	///   프레임 첫머리에 알파를 1 로 비우고 기본 프레임버퍼에는 알파를 쓰지 않아 웹과 같게 한다. (웹 기본 프레임버퍼는 알파가 없어 걸어도 그대로다)
	/// - 렌더 타겟에 그릴 때는 알파도 쓴다. 지금 프레임버퍼와 마스크는 상태 캐시에 견주어, 이미 맞으면 GL 을 부르지 않는다. (따로 기억하지 않는다)
	/// - 스텐실에 클립 영역을 적는 동안은 색을 쓰지 않는 마스크가 걸려 있으므로 건드리지 않는다.
	//==============================================================================
	fn apply_color_mask(&self) {
		if self.batch_suspend_depth > 0 {
			return;
		}
		let is_alpha_written = read_framebuffer_binding(&self.gl).is_some();
		if crate::core::glstatecache::is_color_mask(&self.gl, true, true, true, is_alpha_written) {
			return;
		}
		unsafe {
			crate::core::glstatecache::color_mask(&self.gl, true, true, true, is_alpha_written);
		}
	}

	//==============================================================================
	/// 깊이 버퍼 비우기. (원본 clearDepthBuffer, 2D 그리기 사이에 3D 를 끼우기 전에)
	/// - 자르기(begin_clip_rect, 스텐실)를 건 뒤 그리는 도중에 깊이를 비우면 갤럭시 폴드3(Adreno 660)의 드라이버가 3D 를 하나도 그리지 못한 일이 있다. (원본 게임)
	///   자르기 안에 3D 를 그릴 노드는 begin_clip_rect 앞에서 이것을 부르고, run_external_pass 에는 is_depth_cleared 를 false 로 준다.
	//==============================================================================
	pub fn clear_depth_buffer(&mut self) {
		self.flush_batch();
		unsafe {
			crate::core::glstatecache::depth_mask(&self.gl, true);
			self.gl.clear(glow::DEPTH_BUFFER_BIT);
		}
		self.clear_written_stencil();
	}

	//==============================================================================
	/// 3D 가 쓴 스텐실 비우기. (원본 clearWrittenStencil, 스텐실 자르기가 걸리지 않은 때 자르기를 적기 앞과 깊이를 비울 때, 3D 가 쓴 값이 없으면 아무것도 하지 않는다)
	/// - 3D 렌더러는 스텐실에 쓴 판을 상태 캐시에 적어 둔다. (glstatecache::mark_stencil_written) 자르기는 0 에서 하나씩 더해 적으므로 남은 값이 있으면 어긋난다.
	/// - 스텐실 자르기 안에서는 3D 가 스텐실을 쓰지 않으니 비울 것이 없다. (Renderer3D::is_stencil_drawable)
	//==============================================================================
	fn clear_written_stencil(&mut self) {
		if self.stencil_clip_depth != 0 || !crate::core::glstatecache::take_stencil_written(&self.gl, || crate::graphics3d::read_framebuffer_binding(&self.gl)) {
			return;
		}
		unsafe {
			let is_scissor_test_enabled = crate::core::glstatecache::is_enabled(&self.gl, glow::SCISSOR_TEST);
			if is_scissor_test_enabled {
				crate::core::glstatecache::disable(&self.gl, glow::SCISSOR_TEST);
			}
			crate::core::glstatecache::stencil_mask(&self.gl, 0xFF);
			self.gl.clear_buffer_i32_slice(glow::STENCIL, 0, &[0]);
			if is_scissor_test_enabled {
				crate::core::glstatecache::enable(&self.gl, glow::SCISSOR_TEST);
			}
		}
	}

	//==============================================================================
	/// 자르기가 걸려 있는지 반환. (begin_clip_rect 와 end_clip_rect 사이)
	///
	/// # 돌려줌
	/// 걸린 자르기가 하나라도 있으면 true.
	//==============================================================================
	pub fn is_clipped(&self) -> bool {
		!self.clip_stack.is_empty()
	}

	//==============================================================================
	/// 2D 그리기 사이에 GL 패스 끼우기. (원본 runExternalPass)
	/// - 앞의 2D 묶음을 내보내고, is_depth_cleared 면 깊이를 비운 뒤 pass 를 부르고, 끝나면 restore_render_state 를 부른다.
	/// - pass 는 GL 컨텍스트를 받아 프로그램, 버텍스 어레이, 뷰포트, 섞기, 깊이, 면 가리기를 바꿔도 된다. (스텐실 자르기는 그대로 걸려 있고, 끝나면 스텐실 자르기 상태를 되돌린다)
	/// - 3D 렌더러의 스텐실(StencilState)은 렌더러가 그리기마다 풀고, 쓴 값은 다음 2D 스텐실 자르기나 다음 3D 의 깊이 비우기가 비운다. 스텐실 자르기가 걸려 있으면 렌더러가 스텐실을 쓰지 않는다.
	/// - 받은 컨텍스트(GlContext)의 상태 함수는 GL 상태 캐시를 거치므로, pass 안에서 상태를 바꾼 뒤 엔진 그리기를 이어 불러도 엔진이 바뀐 상태를 안다.
	/// - 이 함수 밖에서 같은 컨텍스트로 GL 을 써도 다음 2D 그리기가 프로그램, 버텍스 어레이, 정점 버퍼, 텍스처 유닛, 섞기, 깊이, 면 가리기, 가위, 뷰포트를 상태 캐시에 견주어 다시 건다.
	///   남는 약속은 둘이다. 2D 는 지금 묶인 프레임 버퍼에 그리므로 게임 프레임 버퍼를 묶었으면 들어올 때 것으로 돌려 두고, 스텐실 상태는 바꾸지 않는다.
	/// - pass 가 돌려준 값을 그대로 돌려준다. pass 가 패닉해도 풀리는 동안 가드가 restore_render_state 를 부른다. (원본은 던져도 되돌린다)
	///
	/// # 인자
	/// - `is_depth_cleared`: pass 앞에서 깊이 버퍼를 비울지. (자르기 안에 3D 를 그릴 때는 false 로 주고 begin_clip_rect 앞에서 clear_depth_buffer 를 부른다)
	/// - `pass`: GL 컨텍스트를 받아 그리는 함수.
	///
	/// # 돌려줌
	/// pass 가 돌려준 값.
	///
	/// # 예제
	/// GL 로 직접 그리고 값 돌려받기
	/// ```rust,no_run
	/// use vanilla::Graphic;
	///
	/// fn draw(graphic: &mut Graphic) {
	/// 	let maximum_texture_size = graphic.run_external_pass(true, |gl| {
	/// 		unsafe {
	/// 			gl.enable(glow::DEPTH_TEST);
	/// 			gl.get_parameter_i32(glow::MAX_TEXTURE_SIZE)
	/// 		}
	/// 	});
	/// 	assert!(maximum_texture_size > 0);
	/// }
	/// ```
	//==============================================================================
	pub fn run_external_pass<R>(&mut self, is_depth_cleared: bool, pass: impl FnOnce(&GlContext) -> R) -> R {
		self.break_geometry_record();
		self.flush_batch();
		if is_depth_cleared {
			self.clear_depth_buffer();
		}

		// 셰이더 자르기는 바깥 패스가 모르므로 그동안 스텐실에 적어 둔다.
		let shader_clip_count = self.write_shader_clips_to_stencil(true);
		self.release_color_mask();
		let guard = ExternalPassGuard { graphic: self, shader_clip_count };
		pass(&guard.graphic.gl)
	}

	//==============================================================================
	/// 이미지 스무딩 활성화 여부 설정.
	/// - 도트(픽셀) 스프라이트 게임은 false 로 설정해 선명하게 렌더링.
	///
	/// # 인자
	/// - `value`: true 면 LINEAR 로 부드럽게, false 면 NEAREST 로 픽셀 그대로. (처음 true)
	//==============================================================================
	pub fn set_image_smoothing_enabled(&mut self, value: bool) {
		self.geometry_cache_generation += 1;
		self.is_image_smoothing_enabled = value;
	}

	//==============================================================================
	/// 이미지 스무딩 활성화 여부 반환.
	///
	/// # 돌려줌
	/// 스무딩이 켜져 있으면 true.
	//==============================================================================
	pub fn is_image_smoothing_enabled(&self) -> bool {
		self.is_image_smoothing_enabled
	}

	//==============================================================================
	/// 이미지 스무딩 퀄리티 설정. (GL 은 LINEAR / NEAREST 이분법이라 보관만 한다, 처음은 High)
	///
	/// # 인자
	/// - `value`: 스무딩 퀄리티. (보관만 하고 그리기에는 쓰지 않는다)
	//==============================================================================
	pub fn set_image_smoothing_quality(&mut self, value: ImageSmoothingQuality) {
		self.geometry_cache_generation += 1;
		self.image_smoothing_quality = value;
	}

	//==============================================================================
	/// 이미지 스무딩 퀄리티 반환.
	///
	/// # 돌려줌
	/// 설정한 퀄리티. (처음 High)
	//==============================================================================
	pub fn get_image_smoothing_quality(&self) -> ImageSmoothingQuality {
		self.image_smoothing_quality
	}

	//==============================================================================
	/// 이미지 밉맵 사용 여부 설정. (크게 줄여 그리는 이미지의 자글거림을 줄인다)
	///
	/// # 인자
	/// - `value`: true 면 이미지 텍스처를 줄일 때 밉맵 필터를 쓴다. (처음 false)
	//==============================================================================
	pub fn set_image_mipmap_enabled(&mut self, value: bool) {
		self.geometry_cache_generation += 1;
		self.is_image_mipmap_enabled = value;
	}

	//==============================================================================
	/// 이미지 밉맵 사용 여부 반환.
	///
	/// # 돌려줌
	/// 밉맵을 쓰면 true.
	//==============================================================================
	pub fn is_image_mipmap_enabled(&self) -> bool {
		self.is_image_mipmap_enabled
	}

	//==============================================================================
	/// 실행 중 아틀라스 켜고 끄기. (기본 false, 코코스의 Dynamic Atlas, 유니티 UI Toolkit 의 동적 아틀라스와 같은 자리, 원본 setDynamicAtlasEnabled)
	/// - 켜면 따로따로 읽은 작은 그림들을 텍스처 몇 장에 모아, 그림이 바뀔 때마다 끊기던 그리기 묶음을 잇는다. 화면은 끈 것과 같다. (늘려 그릴 때 보간의 끝자리만 다를 수 있다)
	/// - 그림 그리기(draw_image 와 그 형제들, Sprite, UIImageView, 나인 슬라이스)가 처음 그릴 때 저절로 모은다. 파티클과 타일맵처럼 텍스처를 직접 받는 곳은 그대로다.
	/// - 모으지 않는 것: 스무딩을 끈 그리기, 이미지 밉맵을 켠 그리기, 캔버스가 준 그림, 렌더 타깃 그림, 압축 그림, 한도(set_dynamic_atlas_maximum_image_size)보다 큰 그림,
	///   그림 밖까지 나간 조각, 아주 작게 줄인 그리기, 바꿔 끼운 셰이더. 이것들은 지금처럼 제 텍스처로 그린다.
	/// - 자리가 모자라면 사라진 그림과 한동안 그리지 않은 그림을 놓고, 그래도 모자라면 새 장을 짓는다. (많아야 4 장, 그 뒤로는 모으지 않는다)
	/// - 모은 그림은 CPU 픽셀을 놓지 않는다. 끄면 모은 텍스처를 모두 지운다.
	///
	/// # 인자
	/// - `is_dynamic_atlas_enabled`: 켤지.
	///
	/// # 예제
	/// 작은 그림을 모아 그리고 그리기 호출 수 보기
	/// ```rust,no_run
	/// use std::rc::Rc;
	/// use vanilla::{Graphic, Image, Vector2};
	///
	/// fn draw_icons(graphic: &mut Graphic, icon_list: &[Rc<Image>]) {
	/// 	graphic.set_dynamic_atlas_enabled(true);
	/// 	for (index, icon) in icon_list.iter().enumerate() {
	/// 		graphic.draw_image(icon, Vector2::create(index as f64 * 40.0, 20.0), Vector2::create(32.0, 32.0));
	/// 	}
	/// 	println!("{} {}", graphic.get_dynamic_atlas_image_count(), graphic.get_last_frame_draw_call_count());
	/// }
	/// ```
	//==============================================================================
	pub fn set_dynamic_atlas_enabled(&mut self, is_dynamic_atlas_enabled: bool) {
		if self.is_dynamic_atlas_enabled == is_dynamic_atlas_enabled {
			return;
		}
		self.is_dynamic_atlas_enabled = is_dynamic_atlas_enabled;
		self.destroy_dynamic_atlas();
		self.geometry_cache_generation += 1;
	}

	//==============================================================================
	/// 실행 중 아틀라스를 켰는지.
	///
	/// # 돌려줌
	/// 켰으면 true.
	//==============================================================================
	pub fn is_dynamic_atlas_enabled(&self) -> bool {
		self.is_dynamic_atlas_enabled
	}

	//==============================================================================
	/// 실행 중 아틀라스 한 장의 크기 설정. (기본 2048, RGBA8 한 장이 16 MiB)
	/// - 64 보다 작으면 64 로, 기기 한도보다 크면 한도로 자른다. 이미 모은 것이 있으면 지우고 새 크기로 다시 모은다.
	///
	/// # 인자
	/// - `page_size`: 한 변의 화소 수.
	//==============================================================================
	pub fn set_dynamic_atlas_page_size(&mut self, page_size: u32) {
		self.dynamic_atlas_page_size = page_size.max(64);
		self.destroy_dynamic_atlas();
	}

	//==============================================================================
	/// 실행 중 아틀라스 한 장의 크기 반환.
	///
	/// # 돌려줌
	/// 한 변의 화소 수. (설정한 값, 기기 한도로 자르기 전)
	//==============================================================================
	pub fn get_dynamic_atlas_page_size(&self) -> u32 {
		self.dynamic_atlas_page_size
	}

	//==============================================================================
	/// 실행 중 아틀라스가 모을 그림의 가장 큰 크기 설정. (기본 256, 너비와 높이가 모두 이 안이어야 모은다)
	///
	/// # 인자
	/// - `maximum_image_size`: 긴 쪽의 화소 수. (이미 모은 그림은 그대로 둔다)
	//==============================================================================
	pub fn set_dynamic_atlas_maximum_image_size(&mut self, maximum_image_size: u32) {
		self.dynamic_atlas_maximum_image_size = maximum_image_size;
		self.geometry_cache_generation += 1;
	}

	//==============================================================================
	/// 실행 중 아틀라스가 모을 그림의 가장 큰 크기 반환.
	///
	/// # 돌려줌
	/// 긴 쪽의 화소 수.
	//==============================================================================
	pub fn get_dynamic_atlas_maximum_image_size(&self) -> u32 {
		self.dynamic_atlas_maximum_image_size
	}

	//==============================================================================
	/// 실행 중 아틀라스의 장 수 반환.
	///
	/// # 돌려줌
	/// 장 수. (꺼졌거나 아직 모은 것이 없으면 0)
	//==============================================================================
	pub fn get_dynamic_atlas_page_count(&self) -> usize {
		self.dynamic_atlas.as_ref().map_or(0, |dynamic_atlas| dynamic_atlas.get_page_count())
	}

	//==============================================================================
	/// 실행 중 아틀라스가 모은 그림 수 반환.
	///
	/// # 돌려줌
	/// 그림 수. (꺼졌거나 아직 모은 것이 없으면 0)
	//==============================================================================
	pub fn get_dynamic_atlas_image_count(&self) -> usize {
		self.dynamic_atlas.as_ref().map_or(0, |dynamic_atlas| dynamic_atlas.get_image_count())
	}

	//==============================================================================
	/// 실행 중 아틀라스 지우기. (쌓인 묶음을 먼저 그린다, 켜져 있으면 다음에 그릴 때 다시 모은다)
	//==============================================================================
	fn destroy_dynamic_atlas(&mut self) {
		let Some(mut dynamic_atlas) = self.dynamic_atlas.take()
		else {
			return;
		};
		self.flush_batch();
		self.geometry_cache_generation += 1;
		dynamic_atlas.destroy(&self.gl);
	}

	//==============================================================================
	/// 지금 상태로 그리는 그림을 실행 중 아틀라스에서 그려도 되는지. (스무딩을 켜고 밉맵을 끄고 묶어 그리는 보통 그리기만)
	//==============================================================================
	fn is_dynamic_atlas_drawable(&self, image: &Image) -> bool {
		self.is_dynamic_atlas_enabled && self.is_image_smoothing_enabled && !self.is_image_mipmap_enabled && self.is_batching_enabled && self.shader_program_override.is_none() && DynamicAtlas::is_atlas_image(image, self.dynamic_atlas_maximum_image_size)
	}

	//==============================================================================
	/// 그림의 아틀라스 자리 반환. (없으면 모은다, 자리가 없거나 픽셀을 얻지 못하면 None)
	//==============================================================================
	fn read_dynamic_atlas_entry(&mut self, image: &Rc<Image>) -> Option<Rc<DynamicAtlasEntry>> {
		let frame_number = self.draw_frame_number;
		if self.dynamic_atlas.is_none() {
			self.dynamic_atlas = Some(DynamicAtlas::new(&self.gl, self.dynamic_atlas_page_size));
		}
		let dynamic_atlas = self.dynamic_atlas.as_ref()?;
		if let Some(atlas_entry) = dynamic_atlas.find_entry(image, frame_number) {
			return Some(atlas_entry);
		}
		if !dynamic_atlas.is_insertable(image, frame_number) || !self.restore_image_pixels(image) {
			return None;
		}
		let mut dynamic_atlas = self.dynamic_atlas.take()?;
		let (slot, is_released) = dynamic_atlas.allocate_slot(&self.gl, image, frame_number);
		if is_released {
			// 놓은 자리를 읽는 정점이 쌓여 있을 수 있어 먼저 그리고, 옛 자리를 적은 기하 캐시를 잊는다.
			self.flush_batch();
			self.geometry_cache_generation += 1;
		}
		let atlas_entry = slot.map(|slot| dynamic_atlas.upload(&self.gl, slot, image, frame_number));
		self.dynamic_atlas = Some(dynamic_atlas);
		atlas_entry
	}

	//==============================================================================
	/// 이미지 밉맵 단계 보정 설정. (기본 0, 원본 setImageMipmapBias)
	/// - 밉맵 단계를 고를 때 더하는 값. 음수면 한 단계 큰 그림 쪽을 골라 또렷해지고, 너무 작으면 다시 자글거린다. (-0.5 안팎)
	/// - 기본 셰이더(낱장, 묶어 그리기, 파티클)에 적용한다. 바꿔 끼운 셰이더는 textureLodBias 유니폼이 있으면 받는다.
	///
	/// # 인자
	/// - `value`: 밉맵 단계에 더할 값. (음수면 또렷하게, 0 이면 보정 없음)
	//==============================================================================
	pub fn set_image_mipmap_bias(&mut self, value: f64) {
		self.flush_batch();
		self.image_mipmap_bias = value;
		let shader_program_list: [Option<&ShaderProgram>; 6] = [Some(&self.shader_program), self.batch_shader_program.as_ref(), self.particle_shader_program.as_ref(), self.blend_shader_program.as_ref(), self.particle_blend_shader_program.as_ref(), self.shader_program_override.as_deref()];
		for shader_program in shader_program_list.into_iter().flatten() {
			self.use_shader_program(shader_program);
			self.apply_image_mipmap_bias(shader_program);
		}
		self.use_shader_program(self.get_shader_program());
	}

	//==============================================================================
	/// 이미지 밉맵 단계 보정 반환.
	///
	/// # 돌려줌
	/// 설정한 보정 값. (처음 0)
	//==============================================================================
	pub fn get_image_mipmap_bias(&self) -> f64 {
		self.image_mipmap_bias
	}

	//==============================================================================
	/// 사용 중인 셰이더 프로그램에 밉맵 단계 보정 적용. (유니폼이 없는 프로그램은 넘어간다)
	//==============================================================================
	fn apply_image_mipmap_bias(&self, shader_program: &ShaderProgram) {
		let texture_lod_bias_location = match shader_program.get_uniform_location(&self.gl, "textureLodBias") {
			Some(texture_lod_bias_location) => {
				texture_lod_bias_location
			}
			None => {
				return;
			}
		};
		unsafe {
			self.gl.uniform_1_f64(Some(&texture_lod_bias_location), self.image_mipmap_bias);
		}
	}

	//==============================================================================
	/// 모든 노드의 기즈모를 강제로 보일지 설정.
	///
	/// # 인자
	/// - `is_force_gizmos_visible`: true 면 노드마다 기즈모 보이기 설정과 상관없이 그린다. (처음 false)
	//==============================================================================
	pub fn set_force_gizmos_visible(&mut self, is_force_gizmos_visible: bool) {
		self.is_force_gizmos_visible = is_force_gizmos_visible;
	}

	//==============================================================================
	/// 모든 노드의 기즈모를 강제로 보일지 반환.
	///
	/// # 돌려줌
	/// 강제로 보이게 했으면 true.
	//==============================================================================
	pub fn is_force_gizmos_visible(&self) -> bool {
		self.is_force_gizmos_visible
	}

	//==============================================================================
	/// 상태 저장. (Canvas2D save 대응)
	/// - 한 번 쓴 칸은 남겨 두고 다시 쓴다. 폰트 문자열은 칸의 저장소에 옮겨 적어 매번 새로 잡지 않는다.
	//==============================================================================
	pub fn push_state(&mut self) {
		if self.state_stack_depth < self.state_stack.len() {
			let state_snapshot = &mut self.state_stack[self.state_stack_depth];
			state_snapshot.transform_matrix = self.transform_matrix;
			state_snapshot.global_alpha = self.global_alpha;
			state_snapshot.blend_mode = self.blend_mode;
			state_snapshot.fill_color = self.fill_color;
			state_snapshot.stroke_color = self.stroke_color;
			state_snapshot.image_tint_color = self.image_tint_color;
			state_snapshot.font_string.clear();
			state_snapshot.font_string.push_str(&self.font_string);
			state_snapshot.text_align = self.text_align;
			state_snapshot.text_baseline = self.text_baseline;
			state_snapshot.text_direction = self.text_direction;
			state_snapshot.text_render_mode = self.text_render_mode;
			state_snapshot.text_weight = self.text_weight;
			state_snapshot.text_softness = self.text_softness;
		}
		else {
			self.state_stack.push(GraphicState {
				transform_matrix: self.transform_matrix,
				global_alpha: self.global_alpha,
				blend_mode: self.blend_mode,
				fill_color: self.fill_color,
				stroke_color: self.stroke_color,
				image_tint_color: self.image_tint_color,
				font_string: self.font_string.clone(),
				text_align: self.text_align,
				text_baseline: self.text_baseline,
				text_direction: self.text_direction,
				text_render_mode: self.text_render_mode,
				text_weight: self.text_weight,
				text_softness: self.text_softness,
			});
		}
		self.state_stack_depth += 1;
	}

	//==============================================================================
	/// 상태 복원. (Canvas2D restore 대응)
	/// - 폰트 문자열은 칸의 저장소와 맞바꾼다.
	//==============================================================================
	pub fn pop_state(&mut self) {
		if self.state_stack_depth == 0 {
			return;
		}
		self.state_stack_depth -= 1;
		let state_snapshot = &mut self.state_stack[self.state_stack_depth];
		self.transform_matrix = state_snapshot.transform_matrix;
		self.global_alpha = state_snapshot.global_alpha;
		self.fill_color = state_snapshot.fill_color;
		self.stroke_color = state_snapshot.stroke_color;
		self.image_tint_color = state_snapshot.image_tint_color;
		std::mem::swap(&mut self.font_string, &mut state_snapshot.font_string);
		self.text_align = state_snapshot.text_align;
		self.text_baseline = state_snapshot.text_baseline;
		self.text_direction = state_snapshot.text_direction;
		self.text_render_mode = state_snapshot.text_render_mode;
		self.text_weight = state_snapshot.text_weight;
		self.text_softness = state_snapshot.text_softness;
		let blend_mode = state_snapshot.blend_mode;
		if self.blend_mode != blend_mode {
			self.set_blend_mode(blend_mode);
		}
	}

	//==============================================================================
	/// 이동 변환 누적.
	///
	/// # 인자
	/// - `x`: 가로 이동. (지금 좌표계 단위, 픽셀)
	/// - `y`: 세로 이동. (아래가 +)
	//==============================================================================
	pub fn translate(&mut self, x: f64, y: f64) {
		self.transform_matrix.translate(x, y);
	}

	//==============================================================================
	/// 회전 변환 누적.
	///
	/// # 인자
	/// - `radian`: 회전 각도. (라디안, 화면에서 시계 방향이 +)
	//==============================================================================
	pub fn rotate(&mut self, radian: f64) {
		self.transform_matrix.rotate(radian);
	}

	//==============================================================================
	/// 크기 변환 누적.
	///
	/// # 인자
	/// - `x`: 가로 배율. (1 이면 그대로, 음수면 뒤집힌다)
	/// - `y`: 세로 배율.
	//==============================================================================
	pub fn scale(&mut self, x: f64, y: f64) {
		self.transform_matrix.scale(x, y);
	}

	//==============================================================================
	/// 변환 행렬 직접 설정. (Canvas2D setTransform(a, b, c, d, e, f) 대응)
	/// - 지금 행렬에 곱하지 않고 바꿔 넣는다. 점 (x, y) 는 (a x + c y + e, b x + d y + f) 로 옮겨진다.
	///
	/// # 인자
	/// - `a`: 가로 배율. (x 에 곱해 새 x 에 더한다)
	/// - `b`: 세로 기울임. (x 에 곱해 새 y 에 더한다)
	/// - `c`: 가로 기울임. (y 에 곱해 새 x 에 더한다)
	/// - `d`: 세로 배율. (y 에 곱해 새 y 에 더한다)
	/// - `e`: 가로 이동. (픽셀)
	/// - `f`: 세로 이동. (픽셀)
	//==============================================================================
	pub fn set_transform(&mut self, a: f64, b: f64, c: f64, d: f64, e: f64, f: f64) {
		self.transform_matrix.set_transform(a, b, c, d, e, f);
	}

	//==============================================================================
	/// 변환 행렬 초기화.
	//==============================================================================
	pub fn reset_transform(&mut self) {
		self.transform_matrix.set_identity();
	}

	//==============================================================================
	/// 현재 변환 행렬 반환.
	///
	/// # 돌려줌
	/// 지금 변환 행렬의 복사본.
	//==============================================================================
	pub fn get_transform_matrix(&self) -> TransformMatrix {
		self.transform_matrix
	}

	//==============================================================================
	/// 전역 투명도 설정.
	///
	/// # 인자
	/// - `value`: 전역 투명도. (0 ~ 1 로 자른다, 처음 1)
	//==============================================================================
	pub fn set_global_alpha(&mut self, value: f64) {
		self.global_alpha = math::clamp01(value);
	}

	//==============================================================================
	/// 전역 투명도 반환.
	///
	/// # 돌려줌
	/// 지금 전역 투명도. (0 ~ 1)
	//==============================================================================
	pub fn get_global_alpha(&self) -> f64 {
		self.global_alpha
	}

	//==============================================================================
	/// 전역 투명도 곱셈 누적. (노드 트리의 투명도 상속용)
	///
	/// # 인자
	/// - `value`: 지금 전역 투명도에 곱할 값. (곱한 결과를 0 ~ 1 로 자른다)
	//==============================================================================
	pub fn multiply_global_alpha(&mut self, value: f64) {
		self.global_alpha = math::clamp01(self.global_alpha * value);
	}

	//==============================================================================
	/// 블렌드 모드 설정. (원본 setBlendMode)
	/// - 고정 블렌딩으로 되는 13 가지는 blend_func 로 건다.
	/// - 나머지 13 가지(Overlay, Darken, Lighten, ColorDodge, ColorBurn, HardLight, SoftLight, Difference, Exclusion, Hue, Saturation, Color, Luminosity)는
	///   그리기마다 그릴 영역 아래를 떠 와 셰이더로 섞는다. 이 모드에서는 묶어 그리지 않고, 그리기 하나에 영역 복사 한 번과 드로우 콜 한 번이 든다.
	///   (바꿔 끼운 셰이더로 그릴 때는 덧그림 칸에 먼저 그리고 옮기므로 드로우 콜이 두 번)
	/// - Multiply 는 렌더 타겟(기본 프레임버퍼가 아닌 것)에 그릴 때만 셰이더로 섞는다. (get_draw_shader_blend_mode_index)
	///
	/// # 인자
	/// - `blend_mode`: 다음 그리기부터 쓸 블렌드 모드. (지금과 같으면 아무것도 하지 않는다, 바뀌면 모아 둔 묶음을 먼저 내보낸다)
	//==============================================================================
	pub fn set_blend_mode(&mut self, blend_mode: BlendMode) {
		if blend_mode == self.blend_mode {
			return;
		}
		self.break_geometry_record();
		self.flush_batch();
		self.apply_blend_mode(blend_mode);
	}

	//==============================================================================
	/// 블렌드 모드를 GL 에 건다. (같은 모드여도 건다)
	//==============================================================================
	fn apply_blend_mode(&mut self, blend_mode: BlendMode) {
		// 셰이더로 섞은 색은 source-over 로 합성한다.
		let (source_factor, destination_factor) = blend_mode.get_blend_function().unwrap_or((glow::ONE, glow::ONE_MINUS_SRC_ALPHA));
		self.blend_mode = blend_mode;
		self.shader_blend_mode_index = blend_mode.get_shader_blend_mode_index();
		unsafe {
			crate::core::glstatecache::blend_func(&self.gl, source_factor, destination_factor);
		}
	}

	//==============================================================================
	/// 블렌드 모드 반환.
	///
	/// # 돌려줌
	/// 지금 블렌드 모드. (프레임 첫머리에 Normal)
	//==============================================================================
	pub fn get_blend_mode(&self) -> BlendMode {
		self.blend_mode
	}

	//==============================================================================
	/// 이번 그리기의 셰이더 섞기 번호. (0 이면 고정 블렌딩, 원본 getDrawShaderBlendModeIndex)
	/// - Multiply 는 기본 프레임버퍼에서는 고정 블렌딩으로 그리고(묶어 그리기도 그대로), 렌더 타겟에 그릴 때만 셰이더로 섞는다. (MULTIPLY_SHADER_BLEND_MODE_INDEX)
	//==============================================================================
	fn get_draw_shader_blend_mode_index(&self) -> i32 {
		if self.blend_mode != BlendMode::Multiply {
			return self.shader_blend_mode_index;
		}
		if read_framebuffer_binding(&self.gl).is_none() {
			return 0;
		}
		MULTIPLY_SHADER_BLEND_MODE_INDEX
	}

	//==============================================================================
	/// 셰이더 섞기의 합성 계수로 바꾸거나 되돌리기. (셰이더로 섞은 색은 source-over 로 합성한다, 원본 applyShaderBlendCompositeFunction)
	/// - 셰이더로만 섞는 13 가지는 apply_blend_mode 가 이미 source-over 계수를 걸어 두므로 그대로 둔다.
	///   Multiply 는 고정 블렌딩 계수가 걸려 있어, 렌더 타겟에서 셰이더로 섞는 동안만 source-over 로 바꾸고(is_shader_blending 이 참) 다 그린 뒤 되돌린다.
	//==============================================================================
	fn apply_shader_blend_composite_function(&self, is_shader_blending: bool) {
		if self.blend_mode != BlendMode::Multiply {
			return;
		}
		let blend_function = if is_shader_blending {
			BlendMode::Normal.get_blend_function()
		}
		else {
			self.blend_mode.get_blend_function()
		};
		if let Some((source_factor, destination_factor)) = blend_function {
			unsafe {
				crate::core::glstatecache::blend_func(&self.gl, source_factor, destination_factor);
			}
		}
	}

	//==============================================================================
	/// 이미지 틴트 색상 설정. (None 이면 해제)
	/// - 이미지 실루엣(알파) 안쪽에만 tint.alpha 비율로 색을 덮는다.
	///
	/// # 인자
	/// - `color`: 덮을 색. (알파가 덮는 비율, None 이면 틴트를 끈다, 프레임 첫머리에 None)
	//==============================================================================
	pub fn set_image_tint_color(&mut self, color: Option<Color>) {
		self.image_tint_color = color;
	}

	//==============================================================================
	/// 이미지 틴트 색상 반환.
	///
	/// # 돌려줌
	/// 지금 틴트 색. 걸려 있지 않으면 None.
	//==============================================================================
	pub fn get_image_tint_color(&self) -> Option<Color> {
		self.image_tint_color
	}

	//==============================================================================
	/// 채우기 색상 설정. (Color 또는 "#rrggbb" 같은 문자열)
	///
	/// # 인자
	/// - `color`: 채우기 색. (Color 나 "#rrggbb" 같은 글, 처음 검정)
	//==============================================================================
	pub fn set_fill_color(&mut self, color: impl Into<Color>) {
		self.fill_color = color.into();
	}

	//==============================================================================
	/// 채우기 색상 반환.
	///
	/// # 돌려줌
	/// 지금 채우기 색.
	//==============================================================================
	pub fn get_fill_color(&self) -> Color {
		self.fill_color
	}

	//==============================================================================
	/// 선 색상 설정. (Color 또는 "#rrggbb" 같은 문자열)
	///
	/// # 인자
	/// - `color`: 선 색. (Color 나 "#rrggbb" 같은 글, 처음 검정)
	//==============================================================================
	pub fn set_stroke_color(&mut self, color: impl Into<Color>) {
		self.stroke_color = color.into();
	}

	//==============================================================================
	/// 선 색상 반환.
	///
	/// # 돌려줌
	/// 지금 선 색.
	//==============================================================================
	pub fn get_stroke_color(&self) -> Color {
		self.stroke_color
	}

	//==============================================================================
	/// 버텍스 데이터에 쿼드(삼각형 2개, 버텍스 6개) 기록.
	/// - 기록 후의 오프셋(플로트 단위)을 반환.
	/// - 스크래치 배열(get_vertex_data, 정점 4096 개, 플로트 16384 개)을 넘게 쓰면 패닉한다.
	///
	/// # 인자
	/// - `offset`: 기록을 시작할 자리. (스크래치 배열의 플로트 번호, 정점 하나에 x, y, u, v 플로트 4 개)
	/// - `left_x`: 왼쪽 x. (지금 변환 전의 좌표, 픽셀)
	/// - `top_y`: 위쪽 y. (픽셀)
	/// - `right_x`: 오른쪽 x. (픽셀)
	/// - `bottom_y`: 아래쪽 y. (픽셀)
	/// - `left_u`: 왼쪽 텍스처 좌표. (0 ~ 1)
	/// - `top_v`: 위쪽 텍스처 좌표. (0 ~ 1, 0 이 그림의 위)
	/// - `right_u`: 오른쪽 텍스처 좌표. (0 ~ 1)
	/// - `bottom_v`: 아래쪽 텍스처 좌표. (0 ~ 1)
	///
	/// # 돌려줌
	/// 기록한 뒤의 오프셋. (offset + 24, 4 로 나누면 그때까지의 정점 수)
	//==============================================================================
	pub fn write_quad(&mut self, offset: usize, left_x: f64, top_y: f64, right_x: f64, bottom_y: f64, left_u: f64, top_v: f64, right_u: f64, bottom_v: f64) -> usize {
		let quad_values: [f32; 24] = [
			left_x as f32, top_y as f32, left_u as f32, top_v as f32,
			right_x as f32, top_y as f32, right_u as f32, top_v as f32,
			left_x as f32, bottom_y as f32, left_u as f32, bottom_v as f32,
			left_x as f32, bottom_y as f32, left_u as f32, bottom_v as f32,
			right_x as f32, top_y as f32, right_u as f32, top_v as f32,
			right_x as f32, bottom_y as f32, right_u as f32, bottom_v as f32,
		];
		self.vertex_data[offset..offset + 24].copy_from_slice(&quad_values);
		offset + 24
	}

	//==============================================================================
	/// 기록된 버텍스 출력. (모든 드로우가 수렴하는 단일 지점)
	///
	/// # 인자
	/// - `vertex_count`: 그릴 정점 수. (스크래치 배열 앞에서부터, 삼각형마다 3 개, 0 이면 아무것도 하지 않는다)
	/// - `texture`: 입힐 텍스처. (단색은 get_white_texture)
	/// - `color`: 텍스처 색에 곱할 색. (그림 그대로는 get_white_color)
	///
	/// # 예제
	/// 쿼드 두 개를 써서 한 번에 그리기
	/// ```rust,no_run
	/// use vanilla::core::graphic::FLOATS_PER_VERTEX;
	/// use vanilla::{Color, Graphic};
	///
	/// fn draw(graphic: &mut Graphic) {
	/// 	let mut offset = graphic.write_quad(0, 10.0, 10.0, 110.0, 60.0, 0.0, 0.0, 1.0, 1.0);
	/// 	offset = graphic.write_quad(offset, 10.0, 80.0, 110.0, 130.0, 0.0, 0.0, 1.0, 1.0);
	/// 	let white_texture = graphic.get_white_texture();
	/// 	graphic.draw_vertices(offset / FLOATS_PER_VERTEX, white_texture, Color::create(1.0, 0.5, 0.0, 1.0));
	/// }
	/// ```
	//==============================================================================
	pub fn draw_vertices(&mut self, vertex_count: usize, texture: GlTexture, color: Color) {
		if vertex_count == 0 {
			return;
		}

		// 셰이더 섞기 모드는 그리기마다 그 아래를 떠 와 섞으므로 묶지 않는다. (클립 영역을 스텐실에 적을 때는 색을 쓰지 않으므로 그냥 그린다)
		let shader_blend_mode_index = if self.batch_suspend_depth == 0 { self.get_draw_shader_blend_mode_index() } else { 0 };
		let is_shader_blend_draw = shader_blend_mode_index > 0;

		// 묶어 그리기. (클립 영역 기록 중이 아니고 바꿔 끼운 셰이더가 없을 때. 바꿔 끼운 셰이더는 제 유니폼을 쓰므로 바로 그린다)
		let is_batchable = self.is_batching_enabled && self.batch_suspend_depth == 0 && self.shader_program_override.is_none() && !is_shader_blend_draw;
		if is_batchable && self.prepare_batch_resources() {
			self.append_batch_vertices(vertex_count, texture, color);
			return;
		}
		self.break_geometry_record();
		self.flush_batch();
		self.apply_draw_state();
		self.bind_default_vertex_array();

		// 묶지 않고 그리는 것에는 셰이더 자르기를 가위로 건다. (화소 가운데 기준이 같아 결과가 같다)
		self.apply_clip_scissor();
		if is_shader_blend_draw {
			self.apply_shader_blend_composite_function(true);
			self.draw_vertices_with_shader_blend(vertex_count, texture, color, shader_blend_mode_index);
			self.apply_shader_blend_composite_function(false);
			self.release_clip_scissor();
			return;
		}

		// 버텍스 업로드. (쓸 만큼만 새 저장소를 잡으며 올린다. 지난 드로우와 저장소가 겹치지 않는다)
		let float_count = vertex_count * FLOATS_PER_VERTEX;
		self.gl.write_device_buffer(self.vertex_buffer, 0, float_slice_to_bytes(&self.vertex_data[..float_count]), true);

		// 유니폼 업로드. (묶음을 내보낸 뒤에는 묶음 프로그램이 걸려 있을 수 있어 지금 쓰는 프로그램을 건다)
		self.use_shader_program(self.get_shader_program());
		self.upload_draw_uniforms(color, false);

		// 텍스처 바인드 및 출력.
		self.bind_main_texture(texture);
		self.apply_color_mask();
		unsafe {
			crate::core::glstatecache::draw_arrays(&self.gl, glow::TRIANGLES, 0, vertex_count as i32);
		}
		self.draw_call_count += 1;
		self.draw_vertex_count += vertex_count as u32;
		self.release_clip_scissor();
	}

	//==============================================================================
	/// 묶음 자원 준비. (처음 쓸 때 짓는다. 지을 수 없으면 알리고 묶어 그리기를 꺼 낱장으로 그린다)
	///
	/// # 돌려줌
	/// 묶음에 쌓을 수 있으면 true.
	//==============================================================================
	fn prepare_batch_resources(&mut self) -> bool {
		if self.batch_shader_program.is_some() {
			return true;
		}
		match self.ensure_batch_resources() {
			Ok(()) => {
				true
			}
			Err(error) => {
				eprintln!("Graphic: batch resources failed: {}", error);
				self.is_batching_enabled = false;
				false
			}
		}
	}

	//==============================================================================
	/// 드로우 콜 하나의 유니폼 업로드. (draw_vertices 가 부른다)
	/// - 유니폼 자리는 셰이더 프로그램이 바뀔 때만 다시 찾는다.
	/// - 기본 프로그램의 틴트와 전역 투명도는 지난번에 올린 값과 같으면 다시 올리지 않는다. (프레임 시작과 프로그램이 바뀔 때 잊는다)
	/// - 바꿔 끼운 셰이더 프로그램과 섞기 셰이더 프로그램(is_blend_program)에는 늘 올린다.
	//==============================================================================
	fn upload_draw_uniforms(&mut self, color: Color, is_blend_program: bool) {
		let is_default_program = self.shader_program_override.is_none() && !is_blend_program;
		let shader_program = match (&self.blend_shader_program, &self.shader_program_override) {
			(Some(blend_shader_program), _) if is_blend_program => {
				blend_shader_program
			}
			(_, Some(shader_program_override)) => {
				shader_program_override.as_ref()
			}
			_ => {
				&self.shader_program
			}
		};
		let program = shader_program.get_program();
		if self.uniform_location_program != Some(program) {
			let model_matrix_location = shader_program.get_uniform_location(&self.gl, "modelMatrix");
			let main_color_location = shader_program.get_uniform_location(&self.gl, "mainColor");
			let tint_color_location = shader_program.get_uniform_location(&self.gl, "tintColor");
			let global_alpha_location = shader_program.get_uniform_location(&self.gl, "globalAlpha");
			self.uniform_location_program = Some(program);
			self.model_matrix_location = model_matrix_location;
			self.main_color_location = main_color_location;
			self.tint_color_location = tint_color_location;
			self.global_alpha_location = global_alpha_location;
			self.is_uploaded_uniform_known = false;
		}

		self.transform_matrix.write_to_float32_array(&mut self.model_matrix_array);

		// 틴트. (없으면 0, 0, 0, 0)
		let tint_color_value_list = match self.image_tint_color {
			Some(image_tint_color) => {
				[image_tint_color.red, image_tint_color.green, image_tint_color.blue, image_tint_color.alpha]
			}
			None => {
				[0.0, 0.0, 0.0, 0.0]
			}
		};
		let global_alpha = self.global_alpha;

		let is_uploaded_uniform_known = is_default_program && self.is_uploaded_uniform_known;
		let is_same_tint_color = is_uploaded_uniform_known && self.uploaded_tint_color_value_list == tint_color_value_list;
		let is_same_global_alpha = is_uploaded_uniform_known && self.uploaded_global_alpha == global_alpha;
		unsafe {
			self.gl.uniform_matrix_3_f32_slice(self.model_matrix_location.as_ref(), false, &self.model_matrix_array);
			self.gl.uniform_4_f64(self.main_color_location.as_ref(), color.red, color.green, color.blue, color.alpha);
			if !is_same_tint_color {
				self.gl.uniform_4_f64(self.tint_color_location.as_ref(), tint_color_value_list[0], tint_color_value_list[1], tint_color_value_list[2], tint_color_value_list[3]);
			}
			if !is_same_global_alpha {
				self.gl.uniform_1_f64(self.global_alpha_location.as_ref(), global_alpha);
			}
		}

		if is_default_program {
			self.uploaded_tint_color_value_list = tint_color_value_list;
			self.uploaded_global_alpha = global_alpha;
			self.is_uploaded_uniform_known = true;
		}
	}

	//==============================================================================
	/// 기록된 버텍스를 셰이더 섞기로 출력. (draw_vertices 가 셰이더 섞기 모드에서 부른다, 원본 drawVerticesWithShaderBlend)
	/// - 그릴 영역(정점의 경계 상자)만 지금 프레임버퍼에서 떠 온 뒤 섞기 셰이더로 그린다.
	/// - 바꿔 끼운 셰이더(ShaderSprite 등)는 섞기 함수를 모르므로, 그 셰이더로 덧그림 칸에 먼저 그리고 그 칸을 섞기 셰이더로 옮긴다.
	///   덧그림 칸에는 스텐실이 없어 자르기는 옮겨 그릴 때 걸린다.
	//==============================================================================
	fn draw_vertices_with_shader_blend(&mut self, vertex_count: usize, texture: GlTexture, color: Color, shader_blend_mode_index: i32) {
		let float_count = vertex_count * FLOATS_PER_VERTEX;
		let backdrop_rect = match measure_backdrop_rect(&self.vertex_data[..float_count], FLOATS_PER_VERTEX, self.transform_matrix, self.applied_viewport_width, self.applied_viewport_height) {
			Some(backdrop_rect) => {
				backdrop_rect
			}
			None => {
				return;
			}
		};
		let framebuffer = read_framebuffer_binding(&self.gl);
		if let Err(error) = self.copy_backdrop(framebuffer, backdrop_rect) {
			eprintln!("Graphic: backdrop copy failed: {}", error);
			return;
		}
		self.gl.write_device_buffer(self.vertex_buffer, 0, float_slice_to_bytes(&self.vertex_data[..float_count]), true);
		if self.shader_program_override.is_none() {
			self.draw_with_blend_shader_program(vertex_count, texture, color, shader_blend_mode_index);
			return;
		}

		// 바꿔 끼운 셰이더로 덧그림 칸의 그릴 영역을 비우고 그린다.
		let layer_target = match self.ensure_layer_target(framebuffer) {
			Ok(layer_target) => {
				layer_target
			}
			Err(error) => {
				eprintln!("Graphic: layer target failed: {}", error);
				return;
			}
		};
		unsafe {
			crate::core::glstatecache::bind_framebuffer(&self.gl, glow::FRAMEBUFFER, Some(layer_target.framebuffer));
			crate::core::glstatecache::color_mask(&self.gl, true, true, true, true);
			crate::core::glstatecache::enable(&self.gl, glow::SCISSOR_TEST);
			crate::core::glstatecache::scissor(&self.gl, backdrop_rect.x, backdrop_rect.y, backdrop_rect.width, backdrop_rect.height);
			self.gl.clear_buffer_f32_slice(glow::COLOR, 0, &[0.0, 0.0, 0.0, 0.0]);
			crate::core::glstatecache::disable(&self.gl, glow::SCISSOR_TEST);
		}
		// 비운 가위를 셰이더 자르기 가위로 되돌린다. (자르기가 없으면 가위를 끈다)
		// 떠 오기는 가위에 잘려 자르기 안만 떠 왔으므로, 옮겨 섞을 때 가위가 없으면 자르기 밖을 낡은 떠 온 값으로 덮는다.
		self.is_clip_scissor_enabled = false;
		self.apply_clip_scissor();
		self.use_shader_program(self.get_shader_program());
		self.upload_draw_uniforms(color, false);
		self.bind_main_texture(texture);
		unsafe {
			crate::core::glstatecache::draw_arrays(&self.gl, glow::TRIANGLES, 0, vertex_count as i32);
			crate::core::glstatecache::bind_framebuffer(&self.gl, glow::FRAMEBUFFER, framebuffer);
		}
		self.draw_call_count += 1;
		self.draw_vertex_count += vertex_count as u32;

		// 덧그림 칸의 그릴 영역을 단위 행렬, 흰색, 틴트 없이 섞어 옮긴다. (칸은 화면과 같은 크기라 디바이스 픽셀 그대로 짚는다)
		let viewport_width = self.applied_viewport_width as f64;
		let viewport_height = self.applied_viewport_height as f64;
		let left_x = backdrop_rect.x as f64;
		let right_x = (backdrop_rect.x + backdrop_rect.width) as f64;
		let top_y = viewport_height - (backdrop_rect.y + backdrop_rect.height) as f64;
		let bottom_y = viewport_height - backdrop_rect.y as f64;
		let layer_vertex_count = self.write_quad(0, left_x, top_y, right_x, bottom_y, left_x / viewport_width, (viewport_height - top_y) / viewport_height, right_x / viewport_width, (viewport_height - bottom_y) / viewport_height) / FLOATS_PER_VERTEX;
		self.gl.write_device_buffer(self.vertex_buffer, 0, float_slice_to_bytes(&self.vertex_data[..layer_vertex_count * FLOATS_PER_VERTEX]), true);
		let transform_matrix = self.transform_matrix;
		let global_alpha = self.global_alpha;
		let image_tint_color = self.image_tint_color;
		self.transform_matrix = TransformMatrix::identity();
		self.global_alpha = 1.0;
		self.image_tint_color = None;
		let white_color = self.white_color;
		self.draw_with_blend_shader_program(layer_vertex_count, layer_target.texture, white_color, shader_blend_mode_index);
		self.transform_matrix = transform_matrix;
		self.global_alpha = global_alpha;
		self.image_tint_color = image_tint_color;
	}

	//==============================================================================
	/// 올려 둔 버텍스를 섞기 셰이더로 그리기. (그릴 영역 아래는 이미 떠 와 유닛 1 에 바인드되어 있다)
	//==============================================================================
	fn draw_with_blend_shader_program(&mut self, vertex_count: usize, texture: GlTexture, color: Color, shader_blend_mode_index: i32) {
		if let Err(error) = self.ensure_blend_shader_program() {
			eprintln!("Graphic: blend shader program failed: {}", error);
			return;
		}
		let blend_shader_program = match &self.blend_shader_program {
			Some(blend_shader_program) => {
				blend_shader_program
			}
			None => {
				return;
			}
		};
		self.use_shader_program(blend_shader_program);
		let projection_matrix_location = blend_shader_program.get_uniform_location(&self.gl, "projectionMatrix");
		let blend_mode_index_location = blend_shader_program.get_uniform_location(&self.gl, "blendModeIndex");
		unsafe {
			self.gl.uniform_matrix_3_f32_slice(projection_matrix_location.as_ref(), false, &self.projection_matrix_array);
			self.gl.uniform_1_i32(blend_mode_index_location.as_ref(), shader_blend_mode_index);
		}
		self.upload_draw_uniforms(color, true);
		self.bind_main_texture(texture);
		self.apply_color_mask();
		unsafe {
			crate::core::glstatecache::draw_arrays(&self.gl, glow::TRIANGLES, 0, vertex_count as i32);
		}
		self.draw_call_count += 1;
		self.draw_vertex_count += vertex_count as u32;
	}

	//==============================================================================
	/// 그릴 영역 아래 떠 오기. (지금 프레임버퍼의 그 영역을 같은 형식, 같은 자리의 칸에 옮기고 유닛 1 에 바인드한다)
	/// - 같은 자리로 옮기므로 멀티샘플 기본 프레임버퍼(데스크탑의 멀티샘플 4, 웹의 안티에일리어싱)에서도 된다. 판에서 텍스처로 옮기기는 멀티샘플에서 안 된다.
	/// - 렌더 타겟에 그리는 중이어도 그 색 텍스처를 바로 읽지 않고 떠 온다. 그리는 대상의 텍스처를 셰이더가 읽으면 피드백 루프라 GL 이 그리기를 막거나 결과가 정해지지 않는다.
	//==============================================================================
	fn copy_backdrop(&mut self, framebuffer: Option<GlFramebuffer>, backdrop_rect: BackdropRect) -> Result<(), String> {
		let backdrop_target = self.ensure_backdrop_target(framebuffer)?;
		let left_x = backdrop_rect.x;
		let bottom_y = backdrop_rect.y;
		let right_x = backdrop_rect.x + backdrop_rect.width;
		let top_y = backdrop_rect.y + backdrop_rect.height;
		unsafe {
			crate::core::glstatecache::bind_framebuffer(&self.gl, glow::READ_FRAMEBUFFER, framebuffer);
			crate::core::glstatecache::bind_framebuffer(&self.gl, glow::DRAW_FRAMEBUFFER, Some(backdrop_target.framebuffer));
			self.gl.blit_device_target(&BlitDescriptor::new_color(framebuffer, [left_x, bottom_y, right_x, top_y], Some(backdrop_target.framebuffer), [left_x, bottom_y, right_x, top_y]));
			crate::core::glstatecache::bind_framebuffer(&self.gl, glow::FRAMEBUFFER, framebuffer);
			if !crate::core::glstatecache::is_texture_bound(&self.gl, glow::TEXTURE1, glow::TEXTURE_2D, Some(backdrop_target.texture)) {
				crate::core::glstatecache::active_texture(&self.gl, glow::TEXTURE1);
				crate::core::glstatecache::bind_texture(&self.gl, glow::TEXTURE_2D, Some(backdrop_target.texture));
				crate::core::glstatecache::active_texture(&self.gl, glow::TEXTURE0);
			}
		}
		Ok(())
	}

	//==============================================================================
	/// 묶인 프레임버퍼의 색 텍스처 형식 읽기. (웹 기본 프레임버퍼는 alpha: false 라 RGB8, 데스크탑 기본 프레임버퍼와 렌더 타겟은 RGBA8 이나 실수 RGBA16F / RGBA32F)
	//==============================================================================
	fn read_framebuffer_format(&self, framebuffer: Option<GlFramebuffer>) -> OffscreenFormat {
		match self.gl.read_current_color_format(framebuffer) {
			TextureFormat::Rgba32Float => {
				OffscreenFormat::Rgba32Float
			}
			TextureFormat::Rgba16Float | TextureFormat::Rgb16Float => {
				OffscreenFormat::Rgba16Float
			}
			TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb | TextureFormat::Rgb10A2Unorm | TextureFormat::Rgba16Uint => {
				OffscreenFormat::Rgba8
			}
			_ => {
				OffscreenFormat::Rgb8
			}
		}
	}

	//==============================================================================
	/// 그릴 영역 아래를 떠 올 칸 준비. (지금 프레임버퍼와 같은 형식, 화면과 같은 크기. 형식마다 하나, 크기가 바뀌면 다시 만든다)
	//==============================================================================
	fn ensure_backdrop_target(&mut self, framebuffer: Option<GlFramebuffer>) -> Result<OffscreenTarget, String> {
		let offscreen_format = match self.framebuffer_format_table.get(&framebuffer) {
			Some(offscreen_format) => {
				*offscreen_format
			}
			None => {
				let mut offscreen_format = self.read_framebuffer_format(framebuffer);
				// 알파 없는 창(캔버스)이라도 RGB8 칸으로 옮기기를 막는 기기가 있어 처음 한 번 옮겨 보고 막히면 RGBA8 로 떠 온다. (원본과 같음)
				// 형식 표는 프레임마다 잊지만 이 답은 창이 바뀌지 않으니 기억한다. (get_error 는 GPU 를 기다린다) 엔진 화면 판과 렌더 타겟은 형식이 같은 칸이라 늘 된다.
				if offscreen_format == OffscreenFormat::Rgb8 && framebuffer.is_none() && crate::core::glstatecache::read_screen_framebuffer(&self.gl).is_none() {
					let is_allowed = match self.is_canvas_blit_to_rgb8_allowed {
						Some(is_allowed) => {
							is_allowed
						}
						None => {
							let is_allowed = self.is_blit_to_format_allowed(framebuffer, offscreen_format)?;
							self.is_canvas_blit_to_rgb8_allowed = Some(is_allowed);
							is_allowed
						}
					};
					if !is_allowed {
						offscreen_format = OffscreenFormat::Rgba8;
					}
				}
				self.framebuffer_format_table.insert(framebuffer, offscreen_format);
				offscreen_format
			}
		};
		let viewport_width = self.applied_viewport_width;
		let viewport_height = self.applied_viewport_height;
		if let Some(backdrop_target) = self.backdrop_target_table.get(&offscreen_format).copied() {
			if backdrop_target.width == viewport_width && backdrop_target.height == viewport_height {
				return Ok(backdrop_target);
			}
			self.destroy_offscreen_target(backdrop_target);
		}
		let backdrop_target = self.create_offscreen_target(framebuffer, offscreen_format, viewport_width, viewport_height)?;
		self.backdrop_target_table.insert(offscreen_format, backdrop_target);
		Ok(backdrop_target)
	}

	//==============================================================================
	/// 프레임버퍼를 그 형식의 칸으로 옮길 수 있는지. (원본 isBlitToFormatAllowed, 1 화소 칸에 옮겨 보고 GL 오류를 읽는다, 컨텍스트마다 처음 한 번)
	/// - 알파 없는 멀티샘플 기본 프레임버퍼(웹 alpha: false, antialias)를 RGB8 칸으로 푸는 옮기기를 맥 인텔 GPU 의 ANGLE Metal(크롬 159, UHD Graphics 630)이
	///   INVALID_OPERATION 으로 막는다. (RGBA8 칸은 된다) 막히면 칸이 비어 뒤 흐림이 검은 판을 흐렸다.
	//==============================================================================
	fn is_blit_to_format_allowed(&self, framebuffer: Option<GlFramebuffer>, offscreen_format: OffscreenFormat) -> Result<bool, String> {
		unsafe {
			for _ in 0..8 {
				// 앞서 쌓인 오류를 비운다.
				if self.gl.get_error() == glow::NO_ERROR {
					break;
				}
			}
		}
		let probe_target = self.create_offscreen_target(framebuffer, offscreen_format, 1, 1)?;
		let is_allowed = unsafe {
			crate::core::glstatecache::bind_framebuffer(&self.gl, glow::READ_FRAMEBUFFER, framebuffer);
			crate::core::glstatecache::bind_framebuffer(&self.gl, glow::DRAW_FRAMEBUFFER, Some(probe_target.framebuffer));
			self.gl.blit_device_target(&BlitDescriptor::new_color(framebuffer, [0, 0, 1, 1], Some(probe_target.framebuffer), [0, 0, 1, 1]));
			let is_allowed = self.gl.get_error() == glow::NO_ERROR;
			crate::core::glstatecache::bind_framebuffer(&self.gl, glow::FRAMEBUFFER, framebuffer);
			is_allowed
		};
		self.destroy_offscreen_target(probe_target);
		Ok(is_allowed)
	}

	//==============================================================================
	/// 바꿔 끼운 셰이더로 먼저 그려 둘 덧그림 칸 준비. (화면과 같은 크기, 크기가 바뀌면 다시 만든다)
	/// - 실수 색을 그릴 수 있으면 RGBA16F 로 만든다. (데스크탑 GL 3.3 은 늘, 웹은 EXT_color_buffer_float 가 있을 때)
	///   RGBA8 이면 옮길 때 프리멀티플라이드를 되돌리며 알파가 작은 가장자리의 색이 8 비트로 뭉개져,
	///   color-dodge, color-burn, hue 처럼 나눗셈이 든 섞기가 바꿔 끼우지 않은 그리기와 15 단계까지 달라졌다. (원본 시험, RGBA16F 는 거의 2 단계 안)
	//==============================================================================
	fn ensure_layer_target(&mut self, framebuffer: Option<GlFramebuffer>) -> Result<OffscreenTarget, String> {
		let viewport_width = self.applied_viewport_width;
		let viewport_height = self.applied_viewport_height;
		if let Some(layer_target) = self.layer_target {
			if layer_target.width == viewport_width && layer_target.height == viewport_height {
				return Ok(layer_target);
			}
			self.destroy_offscreen_target(layer_target);
			self.layer_target = None;
		}
		// 32 비트 실수 판까지 그리는 기기에서만 반 정밀도 실수로 짓는다. (웹에서 EXT_color_buffer_float 가 있는지와 같다, 반 정밀도 판만 그리는 기기는 RGBA8)
		let offscreen_format = if self.gl.read_format_support(TextureFormat::Rgba32Float).is_render_target {
			OffscreenFormat::Rgba16Float
		}
		else {
			OffscreenFormat::Rgba8
		};
		let layer_target = self.create_offscreen_target(framebuffer, offscreen_format, viewport_width, viewport_height)?;
		self.layer_target = Some(layer_target);
		Ok(layer_target)
	}

	//==============================================================================
	/// 오프스크린 칸 만들기. (색 텍스처 하나를 붙인 프레임버퍼, 거르기 NEAREST. 만든 뒤 framebuffer 를 다시 바인드한다)
	//==============================================================================
	fn create_offscreen_target(&self, framebuffer: Option<GlFramebuffer>, offscreen_format: OffscreenFormat, width: i32, height: i32) -> Result<OffscreenTarget, String> {
		let texture = self.create_offscreen_texture("GraphicOffscreen", offscreen_format.get_texture_format(), width, height)?;
		let target_framebuffer = self.gl.create_device_render_target(&RenderTargetDescriptor { label: "GraphicOffscreen", colors: &[Some(RenderTargetAttachment::new_plane(texture))], depth_stencil: None, resolve_source: None })?;
		unsafe {
			crate::core::glstatecache::bind_framebuffer(&self.gl, glow::FRAMEBUFFER, framebuffer);
		}
		Ok(OffscreenTarget {
			texture,
			framebuffer: target_framebuffer,
			width,
			height,
		})
	}

	//==============================================================================
	/// 오프스크린 칸의 색 텍스처 짓기. (화면과 같은 자리를 그대로 읽는 가까운 텍셀, 유닛 0 에 묶은 채 둔다)
	//==============================================================================
	fn create_offscreen_texture(&self, label: &str, format: TextureFormat, width: i32, height: i32) -> Result<GlTexture, String> {
		if !crate::core::glstatecache::is_active_texture(&self.gl, glow::TEXTURE0) {
			unsafe {
				crate::core::glstatecache::active_texture(&self.gl, glow::TEXTURE0);
			}
		}
		self.gl.create_device_texture(&TextureDescriptor::new_target_plane(label, format, [width as u32, height as u32], SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::ClampToEdge)))
	}

	//==============================================================================
	/// 오프스크린 칸 지우기. (지운 텍스처의 묶음 기억은 상태 캐시가 잊는다. 데스크탑은 지운 이름을 다시 쓰므로 남으면 새 텍스처를 묶지 않게 된다)
	//==============================================================================
	fn destroy_offscreen_target(&self, offscreen_target: OffscreenTarget) {
		self.gl.delete_device_render_target(offscreen_target.framebuffer);
		self.gl.delete_device_texture(offscreen_target.texture);
	}

	//==============================================================================
	/// 섞기 셰이더 프로그램 준비. (기본 버텍스 셰이더, 어트리뷰트 위치를 기본 프로그램과 같게 고정해 기본 버텍스 어레이를 같이 쓴다)
	//==============================================================================
	fn ensure_blend_shader_program(&mut self) -> Result<(), String> {
		if self.blend_shader_program.is_some() {
			return Ok(());
		}
		let mut attribute_location_list: Vec<(&str, u32)> = Vec::new();
		for attribute_name in ["vertexPosition", "vertexTextureCoordinate"] {
			if let Some(attribute_location) = self.shader_program.get_attribute_location(&self.gl, attribute_name) {
				attribute_location_list.push((attribute_name, attribute_location));
			}
		}
		let blend_shader_program = ShaderProgram::create_with_attribute_locations(&self.gl, VERTEXSHADER_SOURCE, BLEND_FRAGMENTSHADER_SOURCE, &attribute_location_list)?;
		self.use_shader_program(&blend_shader_program);
		self.apply_blend_texture_units(&blend_shader_program);
		self.blend_shader_program = Some(blend_shader_program);
		Ok(())
	}

	//==============================================================================
	/// 파티클 섞기 셰이더 프로그램 준비. (파티클 버텍스 셰이더, 어트리뷰트 위치를 파티클 프로그램과 같게 고정해 파티클 버텍스 어레이를 같이 쓴다)
	//==============================================================================
	fn ensure_particle_blend_shader_program(&mut self) -> Result<(), String> {
		if self.particle_blend_shader_program.is_some() {
			return Ok(());
		}
		let particle_shader_program = match &self.particle_shader_program {
			Some(particle_shader_program) => {
				particle_shader_program
			}
			None => {
				return Err(String::from("파티클 프로그램이 없습니다"));
			}
		};
		let mut attribute_location_list: Vec<(&str, u32)> = Vec::new();
		for attribute_name in ["vertexPosition", "vertexTextureCoordinate", "vertexColor"] {
			if let Some(attribute_location) = particle_shader_program.get_attribute_location(&self.gl, attribute_name) {
				attribute_location_list.push((attribute_name, attribute_location));
			}
		}
		let particle_blend_shader_program = ShaderProgram::create_with_attribute_locations(&self.gl, PARTICLE_VERTEXSHADER_SOURCE, PARTICLE_BLEND_FRAGMENTSHADER_SOURCE, &attribute_location_list)?;
		self.use_shader_program(&particle_blend_shader_program);
		self.apply_blend_texture_units(&particle_blend_shader_program);
		self.particle_blend_shader_program = Some(particle_blend_shader_program);
		Ok(())
	}

	//==============================================================================
	/// 사용 중인 섞기 셰이더 프로그램에 텍스처 유닛(그릴 그림 0 번, 떠 온 아래 1 번)과 밉맵 단계 보정 걸기.
	//==============================================================================
	fn apply_blend_texture_units(&self, shader_program: &ShaderProgram) {
		let main_texture_location = shader_program.get_uniform_location(&self.gl, "mainTexture");
		let backdrop_texture_location = shader_program.get_uniform_location(&self.gl, "backdropTexture");
		unsafe {
			self.gl.uniform_1_i32(main_texture_location.as_ref(), 0);
			self.gl.uniform_1_i32(backdrop_texture_location.as_ref(), 1);
		}
		self.apply_image_mipmap_bias(shader_program);
	}

	//==============================================================================
	/// 묶음에 정점 더하기. (현재 변환을 CPU 에서 곱하고, 기본 셰이더와 같은 색 셈을 정점 색 하나로 미리 곱해 틴트와 함께 정점마다 싣는다)
	//==============================================================================
	fn append_batch_vertices(&mut self, vertex_count: usize, texture: GlTexture, color: Color) {
		let texture_slot_index = self.prepare_batch(vertex_count, texture);
		let clip_slot_index = self.shader_clip_slot;
		let texture_slot = texture_slot_index as f32;
		let clip_slot = clip_slot_index as f32;
		// 기하 캐시를 적는 쓰기는 조각으로, 그 밖의 바로 쓰기는 바로 쓴 구간으로 적는다. (바로 쓰기가 껴도 묶음의 나머지는 남긴다)
		let is_capturing = self.geometry_active_cache.is_some();
		if self.batch_vertex_count == 0 {
			self.begin_batch_segments();
		}
		let matrix = self.transform_matrix;
		let color_alpha = color.alpha * self.global_alpha;
		let color_red = color.red * color_alpha;
		let color_green = color.green * color_alpha;
		let color_blue = color.blue * color_alpha;
		let tint_color_value_list = match self.image_tint_color {
			Some(image_tint_color) => {
				[image_tint_color.red, image_tint_color.green, image_tint_color.blue, image_tint_color.alpha]
			}
			None => {
				[0.0, 0.0, 0.0, 0.0]
			}
		};
		let mut write_offset = self.batch_vertex_count * BATCH_FLOATS_PER_VERTEX;
		for vertex_index in 0..vertex_count {
			let read_offset = vertex_index * FLOATS_PER_VERTEX;
			let position_x = self.vertex_data[read_offset];
			let position_y = self.vertex_data[read_offset + 1];
			let batch_vertex = &mut self.batch_vertex_data[write_offset..write_offset + BATCH_FLOATS_PER_VERTEX];
			batch_vertex[0] = (matrix.a * position_x as f64 + matrix.c * position_y as f64 + matrix.e) as f32;
			batch_vertex[1] = (matrix.b * position_x as f64 + matrix.d * position_y as f64 + matrix.f) as f32;
			batch_vertex[2] = self.vertex_data[read_offset + 2];
			batch_vertex[3] = self.vertex_data[read_offset + 3];
			batch_vertex[4] = color_red as f32;
			batch_vertex[5] = color_green as f32;
			batch_vertex[6] = color_blue as f32;
			batch_vertex[7] = color_alpha as f32;
			batch_vertex[8..12].copy_from_slice(&tint_color_value_list.map(|value| value as f32));
			batch_vertex[12] = texture_slot;
			batch_vertex[13] = clip_slot;
			write_offset += BATCH_FLOATS_PER_VERTEX;
		}
		// 기하 캐시를 적는 중이면 넣은 정점을 캐시에도 적는다.
		if is_capturing {
			self.capture_geometry_append(vertex_count, texture, color, texture_slot_index, clip_slot_index);
		}
		else if self.batch_retained_flush.is_some() {
			self.add_batch_direct_span(vertex_count);
		}
		self.batch_vertex_count += vertex_count;
	}

	//==============================================================================
	/// 묶음에 정점을 쌓을 자리 마련. (텍스처 칸 번호를 돌려준다, 원본 prepareSpriteBatch)
	/// - 텍스처가 묶음에 없으면 빈 칸에 넣는다. 칸이 다 찼거나, 셰이더 자르기의 새 표 칸이 없거나, 정점 자리가 모자라면 그때까지 쌓인 것을 먼저 그린다.
	/// - 셰이더 자르기의 표 칸 번호는 shader_clip_slot 에 맞춰 둔다. (자르기가 걸리지 않았으면 0)
	/// - 묶음 자원은 부르는 쪽(draw_vertices, draw_colored_quads)이 먼저 지어 둔다.
	//==============================================================================
	fn prepare_batch(&mut self, vertex_count: usize, texture: GlTexture) -> usize {
		let mut texture_slot = self.find_batch_texture_slot(texture);
		let is_texture_slot_missing = texture_slot.is_none() && self.batch_texture_count >= self.batch_texture_slot_count;
		let is_clip_slot_missing = self.is_shader_clip_active && self.shader_clip_slot_generation != self.batch_generation && self.batch_clip_rect_count >= BATCH_CLIP_SLOT_CAPACITY;
		let is_vertex_capacity_missing = self.batch_vertex_count + vertex_count > BATCH_VERTEX_CAPACITY;
		if is_texture_slot_missing || is_clip_slot_missing || is_vertex_capacity_missing {
			self.flush_batch();
			texture_slot = None;
		}
		self.ensure_batch_vertex_capacity(self.batch_vertex_count + vertex_count);
		let texture_slot = match texture_slot {
			Some(texture_slot) => {
				texture_slot
			}
			None => {
				let texture_slot = self.batch_texture_count;
				self.batch_texture_list[texture_slot] = Some(texture);
				self.batch_texture_count += 1;
				texture_slot
			}
		};
		if !self.is_shader_clip_active {
			self.shader_clip_slot = 0;
		}
		else if self.shader_clip_slot_generation != self.batch_generation {
			let clip_slot = self.batch_clip_rect_count;
			self.batch_clip_rect_data[clip_slot * 4..clip_slot * 4 + 4].copy_from_slice(&self.shader_clip_rect);
			self.batch_clip_rect_count += 1;
			self.shader_clip_slot = clip_slot;
			self.shader_clip_slot_generation = self.batch_generation;

			// 맨 위 자르기 칸에도 적어, 안쪽 자르기를 마치고 돌아올 때 같은 묶음이면 표 칸을 다시 쓴다.
			if let Some(top_entry) = self.clip_stack.last_mut() {
				top_entry.shader_clip_slot = clip_slot;
				top_entry.shader_clip_slot_generation = self.batch_generation;
			}
		}
		texture_slot
	}

	//==============================================================================
	/// 묶음에서 텍스처의 칸 번호 찾기. (없으면 None, 원본 findSpriteBatchTextureSlot)
	//==============================================================================
	fn find_batch_texture_slot(&self, texture: GlTexture) -> Option<usize> {
		(0..self.batch_texture_count).rev().find(|&slot_index| self.batch_texture_list[slot_index] == Some(texture))
	}

	//==============================================================================
	/// 묶음의 텍스처 칸 비우기.
	//==============================================================================
	fn clear_batch_textures(&mut self) {
		for slot_index in 0..self.batch_texture_count {
			self.batch_texture_list[slot_index] = None;
		}
		self.batch_texture_count = 0;
	}

	//==============================================================================
	/// 정점 색 쿼드(x, y, u, v, r, g, b, a)를 묶음에 쌓기. (draw_colored_quads 가 고정 블렌딩일 때 부른다, 원본 appendColoredQuadsToSpriteBatch)
	/// - 정점 색은 그대로 싣고 틴트 칸에 (전역 알파, 0, 0, -1) 을 적어, 묶음 셰이더가 파티클 셰이더와 같은 식으로 셈하게 한다. (화소까지 같게)
	//==============================================================================
	fn append_batch_colored_quads(&mut self, vertex_count: usize, texture: GlTexture) {
		let texture_slot = self.prepare_batch(vertex_count, texture) as f32;
		let clip_slot = self.shader_clip_slot as f32;
		if self.batch_vertex_count == 0 {
			self.begin_batch_segments();
		}
		if self.batch_retained_flush.is_some() {
			self.add_batch_direct_span(vertex_count);
		}
		let global_alpha = self.global_alpha as f32;
		let matrix = self.transform_matrix;
		let mut write_offset = self.batch_vertex_count * BATCH_FLOATS_PER_VERTEX;
		for vertex_index in 0..vertex_count {
			let read_offset = vertex_index * PARTICLE_FLOATS_PER_VERTEX;
			let particle_vertex = &self.particle_vertex_data[read_offset..read_offset + PARTICLE_FLOATS_PER_VERTEX];
			let position_x = particle_vertex[0] as f64;
			let position_y = particle_vertex[1] as f64;
			let batch_vertex = &mut self.batch_vertex_data[write_offset..write_offset + BATCH_FLOATS_PER_VERTEX];
			batch_vertex[0] = (matrix.a * position_x + matrix.c * position_y + matrix.e) as f32;
			batch_vertex[1] = (matrix.b * position_x + matrix.d * position_y + matrix.f) as f32;
			batch_vertex[2..8].copy_from_slice(&particle_vertex[2..8]);
			batch_vertex[8] = global_alpha;
			batch_vertex[9] = 0.0;
			batch_vertex[10] = 0.0;
			batch_vertex[11] = -1.0;
			batch_vertex[12] = texture_slot;
			batch_vertex[13] = clip_slot;
			write_offset += BATCH_FLOATS_PER_VERTEX;
		}
		self.batch_vertex_count += vertex_count;
	}

	//==============================================================================
	/// 묶음 셰이더의 버텍스 어레이와 정점 버퍼 짓기. (묶음 버퍼와 남김 칸 버퍼가 같은 꼴을 쓴다, 저장소는 첫 올리기가 잡는다)
	//==============================================================================
	fn create_batch_vertex_input(&self, batch_shader_program: &ShaderProgram) -> Result<(GlVertexArray, GlBuffer), String> {
		let attribute_layout = [("vertexPosition", VertexFormat::Float2, 0), ("vertexTextureCoordinate", VertexFormat::Float2, 8), ("vertexColor", VertexFormat::Float4, 16), ("vertexTintColor", VertexFormat::Float4, 32), ("vertexSlot", VertexFormat::Float2, 48)];
		create_stream_vertex_input(&self.gl, batch_shader_program, "GraphicBatchVertices", 0, BATCH_FLOATS_PER_VERTEX * 4, &attribute_layout)
	}

	//==============================================================================
	/// 빈 묶음에 캐시 조각을 미뤄 쌓기 시작. (이번 프레임 그리기 차례의 남김 칸을 고른다, 원본 beginBatchSegments)
	/// - 묶음이 캐시 조각만으로 차면 정점을 묶음 배열에 옮기지 않고 조각 목록만 적는다. 그릴 때 지난 프레임 같은 차례의 조각과 모두 같으면 남긴 GPU 버퍼를 그대로 그린다.
	///   (유니티 UGUI Canvas 가 바뀐 것이 없으면 지난 묶음 메시를 다시 짓지 않고 그대로 그리는 꼴)
	//==============================================================================
	fn begin_batch_segments(&mut self) {
		let flush_index = self.batch_flush_index;
		self.batch_segment_list.clear();
		self.batch_deferred_segment_count = 0;
		if flush_index >= BATCH_RETAINED_FLUSH_CAPACITY {
			self.batch_retained_flush = None;
			return;
		}
		while self.batch_retained_flush_list.len() <= flush_index {
			self.batch_retained_flush_list.push(RetainedFlush {
				vertex_array: None,
				vertex_buffer: None,
				previous_segment_list: Vec::new(),
				previous_direct_data: Vec::new(),
				previous_direct_offset_list: Vec::new(),
				buffer_vertex_count: 0,
				is_valid: false,
			});
		}
		let is_valid = self.batch_retained_flush_list[flush_index].is_valid;
		self.batch_retained_flush = Some(flush_index);
		// 지난 프레임 같은 차례를 남기지 못했으면(GPU 버퍼에 쓸 것이 없다) 미루지 않고 옮기며 조각만 적는다.
		self.is_batch_segment_deferring = is_valid;
	}

	//==============================================================================
	/// 지금 묶음에 캐시 조각 하나 적기. (지난 프레임 같은 차례 같은 자리의 조각 판과 견준다, 원본 addBatchSegment)
	///
	/// # 인자
	/// - `version`: 조각의 판.
	/// - `vertex_count`: 조각의 정점 수.
	/// - `deferred_vertex_data`: 묶음 배열에 옮기지 않고 미룬 정점. (캐시를 적으며 이미 쓴 조각은 None)
	//==============================================================================
	fn add_batch_segment(&mut self, version: u64, vertex_count: usize, deferred_vertex_data: Option<Rc<Vec<f32>>>) {
		if self.batch_retained_flush.is_none() {
			return;
		}
		if deferred_vertex_data.is_some() {
			self.batch_deferred_segment_count += 1;
		}
		self.batch_segment_list.push(BatchSegment {
			vertex_count,
			version,
			deferred_vertex_data,
		});
	}

	//==============================================================================
	/// 지금 묶음에 캐시 없이 바로 쓴 정점 적기. (바로 앞 조각도 바로 쓴 구간이면 그 구간을 늘린다, 그릴 때 지난 프레임 같은 자리의 값과 견준다, 원본 addBatchDirectSpan)
	//==============================================================================
	fn add_batch_direct_span(&mut self, vertex_count: usize) {
		if self.batch_retained_flush.is_none() {
			return;
		}
		if let Some(last_segment) = self.batch_segment_list.last_mut() {
			if last_segment.version == 0 {
				last_segment.vertex_count += vertex_count;
				return;
			}
		}
		self.batch_segment_list.push(BatchSegment {
			vertex_count,
			version: 0,
			deferred_vertex_data: None,
		});
	}

	//==============================================================================
	/// 묶음 CPU 배열이 정점 수만큼 들 수 있게 늘리기. (두 배씩, BATCH_VERTEX_CAPACITY 까지, 쌓인 정점은 그대로 둔다, 원본 ensureBatchVertexCapacity)
	//==============================================================================
	fn ensure_batch_vertex_capacity(&mut self, vertex_count: usize) {
		let current_vertex_capacity = self.batch_vertex_data.len() / BATCH_FLOATS_PER_VERTEX;
		if vertex_count <= current_vertex_capacity {
			return;
		}
		let mut vertex_capacity = current_vertex_capacity;
		while vertex_capacity < vertex_count {
			vertex_capacity *= 2;
		}
		vertex_capacity = vertex_capacity.min(BATCH_VERTEX_CAPACITY);
		self.batch_vertex_data.resize(vertex_capacity * BATCH_FLOATS_PER_VERTEX, 0.0);
	}

	//==============================================================================
	/// 남긴 묶음에서 지난번과 달라 고쳐 올릴 정점 범위 모으기. (batch_dirty_range_list 에 적고 범위 수를 돌려준다, None 이면 지난번과 견주지 않고 모두 올린다, 원본 collectBatchDirtyRanges)
	/// - 같은 자리에 같은 판의 캐시 조각(같은 정점 수)이 있으면 GPU 버퍼에 이미 있다. 바로 쓴 구간은 지난 프레임 같은 자리의 바로 쓴 구간과 정점 값을 견준다.
	///   앞 조각의 정점 수가 달라 자리가 밀린 뒤로는 모두 바뀐 것이다.
	/// - 바로 쓴 구간의 정점은 다음 프레임에 견주게 떠 두고 조각 목록과 함께 남김 칸의 지난 값으로 넘긴다.
	/// - 사이가 BATCH_RETAINED_MERGE_GAP_VERTEX_COUNT 이하인 범위는 합치고, 범위가 BATCH_RETAINED_RANGE_LIMIT 개를 넘으면 첫 범위부터 끝 범위까지 하나로 합친다.
	//==============================================================================
	fn collect_batch_dirty_ranges(&mut self, retained_index: usize, is_comparable: bool) -> Option<usize> {
		self.batch_dirty_range_list.clear();
		self.batch_direct_data.clear();
		self.batch_direct_offset_list.clear();
		let retained_flush = &mut self.batch_retained_flush_list[retained_index];
		let mut is_layout_same = is_comparable;
		let mut start_vertex = 0;
		for (segment_index, segment) in self.batch_segment_list.iter().enumerate() {
			let vertex_count = segment.vertex_count;
			if is_layout_same {
				match retained_flush.previous_segment_list.get(segment_index) {
					Some((previous_count, _)) if *previous_count == vertex_count => {}
					_ => {
						is_layout_same = false;
					}
				}
			}
			let mut is_dirty = !is_layout_same || retained_flush.previous_segment_list[segment_index].1 != segment.version;
			let float_start = start_vertex * BATCH_FLOATS_PER_VERTEX;
			let float_count = vertex_count * BATCH_FLOATS_PER_VERTEX;
			let direct_offset = self.batch_direct_data.len();
			if segment.version == 0 {
				if !is_dirty {
					let previous_offset = retained_flush.previous_direct_offset_list[segment_index];
					is_dirty = self.batch_vertex_data[float_start..float_start + float_count] != retained_flush.previous_direct_data[previous_offset..previous_offset + float_count];
				}
				self.batch_direct_data.extend_from_slice(&self.batch_vertex_data[float_start..float_start + float_count]);
			}
			self.batch_direct_offset_list.push(direct_offset);
			let end_vertex = start_vertex + vertex_count;
			if is_dirty && is_comparable {
				match self.batch_dirty_range_list.last_mut() {
					Some(last_range) if start_vertex - last_range.1 <= BATCH_RETAINED_MERGE_GAP_VERTEX_COUNT => {
						last_range.1 = end_vertex;
					}
					_ => {
						self.batch_dirty_range_list.push((start_vertex, end_vertex));
					}
				}
			}
			start_vertex = end_vertex;
		}
		retained_flush.previous_segment_list.clear();
		retained_flush.previous_segment_list.extend(self.batch_segment_list.iter().map(|segment| (segment.vertex_count, segment.version)));
		std::mem::swap(&mut retained_flush.previous_direct_data, &mut self.batch_direct_data);
		std::mem::swap(&mut retained_flush.previous_direct_offset_list, &mut self.batch_direct_offset_list);
		if !is_comparable {
			return None;
		}
		if self.batch_dirty_range_list.len() > BATCH_RETAINED_RANGE_LIMIT {
			let last_end = self.batch_dirty_range_list[self.batch_dirty_range_list.len() - 1].1;
			self.batch_dirty_range_list[0].1 = last_end;
			self.batch_dirty_range_list.truncate(1);
		}
		Some(self.batch_dirty_range_list.len())
	}

	//==============================================================================
	/// 고쳐 올릴 범위에 드는 미룬 조각의 정점만 묶음 배열의 제자리에 옮겨 쓰기. (범위 밖의 미룬 조각은 GPU 버퍼에 이미 있어 옮기지 않는다, 원본 writeBatchSegmentsInRanges)
	//==============================================================================
	fn write_batch_segments_in_ranges(&mut self) {
		if self.batch_deferred_segment_count == 0 {
			return;
		}
		let mut range_index = 0;
		let mut start_vertex = 0;
		for segment in self.batch_segment_list.iter_mut() {
			if range_index >= self.batch_dirty_range_list.len() {
				break;
			}
			// 범위는 조각 경계로 지었으므로 조각은 범위 안에 통째로 들거나 밖에 있다.
			while range_index < self.batch_dirty_range_list.len() && self.batch_dirty_range_list[range_index].1 <= start_vertex {
				range_index += 1;
			}
			if range_index < self.batch_dirty_range_list.len() && start_vertex >= self.batch_dirty_range_list[range_index].0 {
				if let Some(world_vertex_data) = segment.deferred_vertex_data.take() {
					let float_start = start_vertex * BATCH_FLOATS_PER_VERTEX;
					let float_count = segment.vertex_count * BATCH_FLOATS_PER_VERTEX;
					self.batch_vertex_data[float_start..float_start + float_count].copy_from_slice(&world_vertex_data[..float_count]);
				}
			}
			start_vertex += segment.vertex_count;
		}
		self.batch_deferred_segment_count = 0;
	}

	//==============================================================================
	/// 미뤄 둔 캐시 조각의 디바이스 정점을 묶음 배열의 제자리에 옮겨 쓰기. (캐시를 적으며 이미 쓴 조각은 건너뛴다, 원본 writeBatchSegments)
	//==============================================================================
	fn write_batch_segments(&mut self) {
		if self.batch_deferred_segment_count == 0 {
			return;
		}
		let mut target_offset = 0;
		for segment in self.batch_segment_list.iter_mut() {
			let float_count = segment.vertex_count * BATCH_FLOATS_PER_VERTEX;
			if let Some(world_vertex_data) = segment.deferred_vertex_data.take() {
				self.batch_vertex_data[target_offset..target_offset + float_count].copy_from_slice(&world_vertex_data[..float_count]);
			}
			target_offset += float_count;
		}
		self.batch_deferred_segment_count = 0;
	}

	//==============================================================================
	/// 미뤄 쌓던 묶음에 정점을 바로 쓰는 그리기가 끼면, 미뤄 둔 조각을 옮겨 쓰고 이 묶음은 남기지 않는다. (원본 endBatchSegments)
	//==============================================================================
	fn end_batch_segments(&mut self) {
		self.write_batch_segments();
		if let Some(retained_index) = self.batch_retained_flush {
			self.batch_retained_flush_list[retained_index].is_valid = false;
		}
		self.batch_retained_flush = None;
		self.batch_segment_list.clear();
	}

	//==============================================================================
	/// 기하 캐시 켜기 / 끄기. (기본 켜짐, 원본 setGeometryCachingEnabled)
	/// - 켜져 있으면 write_geometry_key 로 그리기 입력을 알리는 컴포넌트(Paint, UIView, Text, Sprite 등)가 그린 정점을 컴포넌트마다 캐시해 둔다.
	///   입력, 변환, 투명도가 그대로면 draw 를 부르지 않고 캐시를 묶음에 옮기고, 이동(스크롤 등)만 바뀌면 캐시한 지역 정점에 새 행렬만 곱한다.
	/// - 캐시 조각만으로 찬 묶음은 프레임의 그리기 차례마다 GPU 버퍼에 남겨, 바뀐 것이 없으면 정점을 올리지 않고 드로 콜만 낸다.
	/// - 끄면 늘 draw 를 부른다. (화면은 같다)
	///
	/// # 인자
	/// - `is_geometry_caching_enabled`: 켤지.
	///
	/// # 예제
	/// 기하 캐시를 켜고 지난 프레임에 캐시로 그린 수 보기
	/// ```rust,no_run
	/// use vanilla::Graphic;
	///
	/// fn draw(graphic: &mut Graphic) {
	/// 	graphic.set_geometry_caching_enabled(true);
	/// 	println!("{} {}", graphic.is_geometry_caching_enabled(), graphic.get_last_frame_geometry_cache_hit_count());
	/// }
	/// ```
	//==============================================================================
	pub fn set_geometry_caching_enabled(&mut self, is_geometry_caching_enabled: bool) {
		if self.is_geometry_caching_enabled == is_geometry_caching_enabled {
			return;
		}
		self.is_geometry_caching_enabled = is_geometry_caching_enabled;
		self.geometry_cache_generation += 1;
	}

	//==============================================================================
	/// 기하 캐시가 켜져 있는지.
	///
	/// # 돌려줌
	/// 켜져 있으면 true. (처음 true)
	//==============================================================================
	pub fn is_geometry_caching_enabled(&self) -> bool {
		self.is_geometry_caching_enabled
	}

	//==============================================================================
	/// 지난 프레임에 기하 캐시로 그린 컴포넌트 수. (draw 를 부르지 않은 것)
	///
	/// # 돌려줌
	/// 캐시한 정점을 옮기거나 행렬만 다시 걸어 그린 컴포넌트 수.
	//==============================================================================
	pub fn get_last_frame_geometry_cache_hit_count(&self) -> u32 {
		self.last_frame_geometry_cache_hit_count
	}

	//==============================================================================
	/// 지난 프레임에 기하 캐시를 다시 적은 컴포넌트 수. (캐시하는 컴포넌트 가운데 draw 를 부른 것)
	///
	/// # 돌려줌
	/// 입력이나 배율, 회전 등이 바뀌어 draw 를 다시 부른 컴포넌트 수.
	//==============================================================================
	pub fn get_last_frame_geometry_rebuild_count(&self) -> u32 {
		self.last_frame_geometry_rebuild_count
	}

	//==============================================================================
	/// 지난 프레임에 정점을 다시 올리지 않고 GPU 에 남겨 둔 버퍼로 그린 묶음 수.
	/// - 기하 캐시 조각만으로 찬 묶음이 지난 프레임 같은 차례의 묶음과 조각까지 같으면 정점을 옮기지도 올리지도 않고 드로 콜만 낸다.
	///
	/// # 돌려줌
	/// 남긴 버퍼로 그린 묶음 수.
	///
	/// # 예제
	/// 멈춘 UI 가 남긴 묶음으로 그려지는지 보기
	/// ```rust,no_run
	/// use vanilla::Graphic;
	///
	/// fn draw(graphic: &mut Graphic) {
	/// 	println!("{} {}", graphic.get_last_frame_retained_batch_count(), graphic.get_last_frame_draw_call_count());
	/// }
	/// ```
	//==============================================================================
	pub fn get_last_frame_retained_batch_count(&self) -> u32 {
		self.last_frame_retained_batch_count
	}

	//==============================================================================
	/// 컴포넌트 그리기. (노드가 컴포넌트마다 부른다, 기하 캐시를 거친다, 원본 drawComponent)
	/// - 컴포넌트가 write_geometry_key 로 입력을 알리지 않거나, 캐시가 꺼졌거나, 묶어 그리지 않는 상태면 draw 를 그대로 부른다.
	/// - 입력과 그리는 상태(배율, 회전, 섞기, 틴트, 글 방향)가 지난번과 같으면:
	///   이동과 투명도도 같으면 캐시한 디바이스 정점을 묶음에 그대로 옮기고, 다르면 캐시한 지역 정점에 지금 행렬과 투명도를 다시 건다.
	///   (스크롤은 부모의 이동만 바뀌므로 자식 컴포넌트는 draw 없이 행렬 곱만 한다, 글은 픽셀 스냅까지 같게 다시 셈한다)
	/// - 그 밖에는 draw 를 불러 캐시를 다시 적는다. 그리기 중에 자르기, 층, 섞기 바꾸기 등 묶음 밖의 일을 하면 그 컴포넌트는 캐시하지 않는다.
	///
	/// # 인자
	/// - `component`: 그릴 컴포넌트. (캐시는 컴포넌트가 쥔다)
	/// - `transform`: 컴포넌트가 붙은 노드의 트랜스폼.
	//==============================================================================
	pub fn draw_component(&mut self, component: &mut dyn Component, transform: &NodeTransform) {
		if !self.is_geometry_caching_enabled || self.geometry_active_cache.is_some() || !self.is_batching_enabled || self.shader_program_override.is_some() || self.batch_suspend_depth > 0 {
			component.draw(transform, self);
			return;
		}
		// 글꼴이 새로 들어오면 글 배치가 바뀔 수 있어 모두 다시 적는다.
		let font_registration_count = self.text_string_texture_cache.get_font_registration_count();
		if font_registration_count != self.geometry_font_registration_count {
			self.geometry_font_registration_count = font_registration_count;
			self.geometry_cache_generation += 1;
		}
		let mut geometry_cache = match component.get_component_base_mut().take_geometry_cache() {
			Some(geometry_cache) => {
				geometry_cache
			}
			None => {
				Box::new(GeometryCache::new())
			}
		};
		geometry_cache.key.begin();
		let is_key_written = component.write_geometry_key(transform, &mut geometry_cache.key);
		let is_input_same = geometry_cache.key.end();
		if !is_key_written {
			component.get_component_base_mut().put_geometry_cache(geometry_cache);
			component.draw(transform, self);
			return;
		}

		let matrix = self.transform_matrix;
		let mut is_state_same = is_input_same && geometry_cache.is_valid && geometry_cache.generation == self.geometry_cache_generation;
		is_state_same = is_state_same && geometry_cache.blend_mode == self.blend_mode && geometry_cache.text_direction == self.text_direction && geometry_cache.text_render_mode == self.text_render_mode && geometry_cache.is_text_bake_scale_moving == self.is_text_bake_scale_moving;
		is_state_same = is_state_same && geometry_cache.text_weight == self.text_weight && geometry_cache.text_softness == self.text_softness;
		is_state_same = is_state_same && geometry_cache.matrix.a == matrix.a && geometry_cache.matrix.b == matrix.b && geometry_cache.matrix.c == matrix.c && geometry_cache.matrix.d == matrix.d;
		if is_state_same {
			is_state_same = match (geometry_cache.tint_color, self.image_tint_color) {
				(None, None) => {
					true
				}
				(Some(cached_tint_color), Some(image_tint_color)) => {
					cached_tint_color.red == image_tint_color.red && cached_tint_color.green == image_tint_color.green && cached_tint_color.blue == image_tint_color.blue && cached_tint_color.alpha == image_tint_color.alpha
				}
				_ => {
					false
				}
			};
		}
		if is_state_same {
			// 묶음 밖의 일을 해 캐시하지 못한 컴포넌트는 입력이 그대로인 동안 적지 않고 그린다.
			if geometry_cache.is_broken {
				component.get_component_base_mut().put_geometry_cache(geometry_cache);
				component.draw(transform, self);
				return;
			}
			// 이동이 바뀌는 동안(스크롤 등)은 정점을 떠 두지 않고 셈만 하고, 멈춘 첫 프레임에 한 번 떠 둔 뒤로는 그대로 옮긴다.
			let is_placement_same = geometry_cache.matrix.e == matrix.e && geometry_cache.matrix.f == matrix.f && geometry_cache.global_alpha == self.global_alpha;
			let mut is_replayed = false;
			if is_placement_same && !geometry_cache.is_world_vertex_stale {
				is_replayed = self.replay_geometry_cache(&mut geometry_cache);
			}
			else if geometry_cache.is_translatable {
				let (retranslated_cache, is_retranslated) = self.retranslate_geometry_cache(geometry_cache, is_placement_same);
				geometry_cache = retranslated_cache;
				is_replayed = is_retranslated;
			}
			if is_replayed {
				self.restore_geometry_end_state(&geometry_cache);
				self.geometry_cache_hit_count += 1;
				component.get_component_base_mut().put_geometry_cache(geometry_cache);
				return;
			}
		}
		let geometry_cache = self.record_geometry_cache(geometry_cache, component, transform);
		component.get_component_base_mut().put_geometry_cache(geometry_cache);
	}

	//==============================================================================
	/// 컴포넌트의 draw 를 불러 기하 캐시를 다시 적기. (원본 recordGeometryCache)
	//==============================================================================
	fn record_geometry_cache(&mut self, mut geometry_cache: Box<GeometryCache>, component: &mut dyn Component, transform: &NodeTransform) -> Box<GeometryCache> {
		geometry_cache.is_valid = false;
		geometry_cache.is_broken = false;
		geometry_cache.is_translatable = true;
		geometry_cache.is_world_vertex_stale = false;
		geometry_cache.command_count = 0;
		geometry_cache.generation = self.geometry_cache_generation;
		geometry_cache.matrix = self.transform_matrix;
		geometry_cache.global_alpha = self.global_alpha;
		geometry_cache.blend_mode = self.blend_mode;
		geometry_cache.text_direction = self.text_direction;
		geometry_cache.text_render_mode = self.text_render_mode;
		geometry_cache.text_weight = self.text_weight;
		geometry_cache.text_softness = self.text_softness;
		geometry_cache.is_text_bake_scale_moving = self.is_text_bake_scale_moving;
		geometry_cache.tint_color = self.image_tint_color;
		self.geometry_rebuild_count += 1;
		self.geometry_active_cache = Some(geometry_cache);
		component.draw(transform, self);
		self.geometry_capture_target = None;
		let mut geometry_cache = match self.geometry_active_cache.take() {
			Some(geometry_cache) => {
				geometry_cache
			}
			None => {
				Box::new(GeometryCache::new())
			}
		};

		// 그리기가 변환, 투명도, 섞기를 되돌리지 않았으면 자식에게도 번지므로 캐시하지 않는다.
		let end_matrix = self.transform_matrix;
		let begin_matrix = geometry_cache.matrix;
		let is_state_restored = end_matrix.a == begin_matrix.a && end_matrix.b == begin_matrix.b && end_matrix.c == begin_matrix.c && end_matrix.d == begin_matrix.d && end_matrix.e == begin_matrix.e && end_matrix.f == begin_matrix.f && self.global_alpha == geometry_cache.global_alpha && self.blend_mode == geometry_cache.blend_mode;
		if !is_state_restored {
			geometry_cache.is_broken = true;
		}
		geometry_cache.end_fill_color = self.fill_color;
		geometry_cache.end_stroke_color = self.stroke_color;
		geometry_cache.end_image_tint_color = self.image_tint_color;
		if geometry_cache.end_font_string != self.font_string {
			geometry_cache.end_font_string.clear();
			geometry_cache.end_font_string.push_str(&self.font_string);
		}
		geometry_cache.end_text_align = self.text_align;
		geometry_cache.end_text_baseline = self.text_baseline;
		geometry_cache.end_text_direction = self.text_direction;
		geometry_cache.end_text_render_mode = self.text_render_mode;
		geometry_cache.end_text_weight = self.text_weight;
		geometry_cache.end_text_softness = self.text_softness;
		geometry_cache.is_valid = true;
		geometry_cache
	}

	//==============================================================================
	/// 그리기가 남긴 상태(채우기 색, 글꼴, 정렬 등) 되돌려 적기. (캐시로 그렸을 때 draw 가 남겼을 상태와 같게, 원본 restoreGeometryEndState)
	//==============================================================================
	fn restore_geometry_end_state(&mut self, geometry_cache: &GeometryCache) {
		self.fill_color = geometry_cache.end_fill_color;
		self.stroke_color = geometry_cache.end_stroke_color;
		self.image_tint_color = geometry_cache.end_image_tint_color;
		if self.font_string != geometry_cache.end_font_string {
			self.font_string.clear();
			self.font_string.push_str(&geometry_cache.end_font_string);
		}
		self.text_align = geometry_cache.end_text_align;
		self.text_baseline = geometry_cache.end_text_baseline;
		self.text_direction = geometry_cache.end_text_direction;
		self.text_render_mode = geometry_cache.end_text_render_mode;
		self.text_weight = geometry_cache.end_text_weight;
		self.text_softness = geometry_cache.end_text_softness;
	}

	//==============================================================================
	/// 기하 캐시를 적는 중이면 캐시하지 못하는 것으로 표시. (자르기, 층, 섞기 바꾸기, 묶지 않는 그리기 등, 원본 breakGeometryRecord)
	//==============================================================================
	fn break_geometry_record(&mut self) {
		if let Some(geometry_cache) = self.geometry_active_cache.as_mut() {
			geometry_cache.is_broken = true;
		}
	}

	//==============================================================================
	/// 지금 행렬과 투명도가 캐시를 적기 시작한 때와 다르면 이동만으로 다시 옮길 수 없는 것으로 표시. (그리기가 제 변환을 건 때, 원본 checkGeometryTranslatable)
	//==============================================================================
	fn check_geometry_translatable(geometry_cache: &mut GeometryCache, matrix: TransformMatrix, global_alpha: f64) {
		let begin_matrix = geometry_cache.matrix;
		let is_begin_state = matrix.a == begin_matrix.a && matrix.b == begin_matrix.b && matrix.c == begin_matrix.c && matrix.d == begin_matrix.d && matrix.e == begin_matrix.e && matrix.f == begin_matrix.f && global_alpha == geometry_cache.global_alpha;
		if !is_begin_state {
			geometry_cache.is_translatable = false;
		}
	}

	//==============================================================================
	/// 묶음에 넣은 정점을 기하 캐시에 적기. (append_batch_vertices 가 적는 중에 부른다, 원본 captureGeometryAppend)
	/// - 글 명령 안이면 그 명령에, 아니면 새 그림 명령을 열어 지역 정점, 색, 틴트와 함께 적는다.
	/// - 지금 묶음을 남기는 중이면 적은 조각을 묶음의 조각 목록에도 적는다.
	//==============================================================================
	fn capture_geometry_append(&mut self, vertex_count: usize, texture: GlTexture, color: Color, texture_slot: usize, clip_slot: usize) {
		let matrix = self.transform_matrix;
		let global_alpha = self.global_alpha;
		let image_tint_color = self.image_tint_color;
		let geometry_cache = match self.geometry_active_cache.as_mut() {
			Some(geometry_cache) => {
				geometry_cache
			}
			None => {
				return;
			}
		};
		let command_index = match self.geometry_capture_target {
			Some(command_index) => {
				command_index
			}
			None => {
				let command_index = geometry_cache.acquire_command(GeometryCommandType::Sprite);
				let local_float_count = vertex_count * FLOATS_PER_VERTEX;
				let geometry_command = &mut geometry_cache.command_list[command_index];
				geometry_command.texture = Some(texture);
				geometry_command.vertex_count = vertex_count;
				geometry_command.local_vertex_data.clear();
				geometry_command.local_vertex_data.extend_from_slice(&self.vertex_data[..local_float_count]);
				geometry_command.is_linear_position_valid = false;
				geometry_command.color = Some(color);
				geometry_command.tint_color = image_tint_color;
				geometry_command.atlas_entry = self.dynamic_atlas_draw_entry.clone();
				Graphic::check_geometry_translatable(geometry_cache, matrix, global_alpha);
				command_index
			}
		};

		// 지금 묶음이 이 조각을 미뤄 두었으면(한 묶음에 같은 컴포넌트를 두 번 그림) 덮어쓰기 전에 옮겨 쓴다.
		let sub_append_index = geometry_cache.command_list[command_index].sub_append_count;
		let is_deferred_here = match geometry_cache.command_list[command_index].sub_append_list.get(sub_append_index) {
			Some(sub_append) => {
				self.batch_retained_flush.is_some() && sub_append.segment_batch_generation == self.batch_generation
			}
			None => {
				false
			}
		};
		if is_deferred_here {
			self.end_batch_segments();
		}
		let geometry_cache = match self.geometry_active_cache.as_mut() {
			Some(geometry_cache) => {
				geometry_cache
			}
			None => {
				return;
			}
		};
		let geometry_command = &mut geometry_cache.command_list[command_index];
		if sub_append_index >= geometry_command.sub_append_list.len() {
			geometry_command.sub_append_list.push(GeometrySubAppend {
				texture,
				vertex_count: 0,
				world_vertex_data: Rc::new(Vec::new()),
				texture_slot: 0,
				clip_slot: 0,
				version: 0,
				segment_batch_generation: -1,
			});
		}

		// 넣은 디바이스 정점을 칸 번호까지 그대로 떠 둔다.
		let world_float_count = vertex_count * BATCH_FLOATS_PER_VERTEX;
		let start_offset = self.batch_vertex_count * BATCH_FLOATS_PER_VERTEX;
		let sub_append = &mut geometry_command.sub_append_list[sub_append_index];
		let world_vertex_data = Rc::make_mut(&mut sub_append.world_vertex_data);
		world_vertex_data.clear();
		world_vertex_data.extend_from_slice(&self.batch_vertex_data[start_offset..start_offset + world_float_count]);
		sub_append.texture = texture;
		sub_append.vertex_count = vertex_count;
		sub_append.texture_slot = texture_slot;
		sub_append.clip_slot = clip_slot;
		self.geometry_version_counter += 1;
		let version = self.geometry_version_counter;
		sub_append.version = version;
		let is_retained = self.batch_retained_flush.is_some();
		if is_retained {
			sub_append.segment_batch_generation = self.batch_generation;
		}
		geometry_command.sub_append_count = sub_append_index + 1;

		// 캐시를 적는 쓰기는 떠 둔 조각과 같으므로 묶음을 남길 수 있다. (이미 쓴 조각이라 미루지 않는다)
		if is_retained {
			self.add_batch_segment(version, vertex_count, None);
		}
	}

	//==============================================================================
	/// 글 명령의 엔트리를 글 캐시에서 다시 쓴 것으로 적기. (draw 가 엔트리를 찾았을 때와 같게 LRU 를 갱신한다, 원본 touchGeometryTextEntries)
	///
	/// # 돌려줌
	/// 모든 엔트리가 아직 글 캐시에 있으면 true. (버려졌으면 다시 적어야 한다)
	//==============================================================================
	fn touch_geometry_text_entries(&mut self, geometry_cache: &GeometryCache) -> bool {
		if self.text_string_texture_cache.has_pending_deleted_textures() {
			return false;
		}
		for geometry_command in &geometry_cache.command_list[..geometry_cache.command_count] {
			if geometry_command.command_type != GeometryCommandType::Text {
				continue;
			}
			let is_touched = match &geometry_command.entry {
				Some(entry) => {
					self.text_string_texture_cache.touch_entry(entry)
				}
				None => {
					false
				}
			};
			if !is_touched {
				return false;
			}
		}
		true
	}

	//==============================================================================
	/// 그림 명령이 읽는 아틀라스 자리를 쓴 것으로 적기. (기하 캐시로만 그리는 그림의 자리를 놓지 않게)
	//==============================================================================
	fn touch_atlas_entry(&self, geometry_command: &GeometryCommand) {
		if let Some(atlas_entry) = &geometry_command.atlas_entry {
			atlas_entry.last_used_frame.set(self.draw_frame_number);
		}
	}

	//==============================================================================
	/// 기하 캐시의 디바이스 정점을 묶음에 그대로 옮기기. (변환과 투명도가 적은 때와 같을 때, 원본 replayGeometryCache)
	///
	/// # 돌려줌
	/// 옮겼으면 true.
	//==============================================================================
	fn replay_geometry_cache(&mut self, geometry_cache: &mut GeometryCache) -> bool {
		if !self.touch_geometry_text_entries(geometry_cache) {
			return false;
		}
		let command_count = geometry_cache.command_count;
		for geometry_command in &mut geometry_cache.command_list[..command_count] {
			self.touch_atlas_entry(geometry_command);
			let sub_append_count = geometry_command.sub_append_count;
			for sub_append in &mut geometry_command.sub_append_list[..sub_append_count] {
				let vertex_count = sub_append.vertex_count;
				let texture_slot = self.prepare_batch(vertex_count, sub_append.texture);
				let clip_slot = self.shader_clip_slot;
				if sub_append.texture_slot != texture_slot || sub_append.clip_slot != clip_slot {
					if self.batch_retained_flush.is_some() && sub_append.segment_batch_generation == self.batch_generation {
						self.end_batch_segments();
					}
					let world_vertex_data = Rc::make_mut(&mut sub_append.world_vertex_data);
					for vertex_index in 0..vertex_count {
						world_vertex_data[vertex_index * BATCH_FLOATS_PER_VERTEX + 12] = texture_slot as f32;
						world_vertex_data[vertex_index * BATCH_FLOATS_PER_VERTEX + 13] = clip_slot as f32;
					}
					sub_append.texture_slot = texture_slot;
					sub_append.clip_slot = clip_slot;
					self.geometry_version_counter += 1;
					sub_append.version = self.geometry_version_counter;
				}
				if self.batch_vertex_count == 0 {
					self.begin_batch_segments();
				}
				let is_retained = self.batch_retained_flush.is_some();
				let is_deferred = is_retained && self.is_batch_segment_deferring;
				if is_retained {
					// 미뤄 쌓는 묶음이면 정점을 옮기지 않고 조각만 적는다.
					let deferred_vertex_data = if is_deferred { Some(sub_append.world_vertex_data.clone()) } else { None };
					self.add_batch_segment(sub_append.version, vertex_count, deferred_vertex_data);
					sub_append.segment_batch_generation = self.batch_generation;
				}
				if !is_deferred {
					let float_count = vertex_count * BATCH_FLOATS_PER_VERTEX;
					let start_offset = self.batch_vertex_count * BATCH_FLOATS_PER_VERTEX;
					self.batch_vertex_data[start_offset..start_offset + float_count].copy_from_slice(&sub_append.world_vertex_data[..float_count]);
				}
				self.batch_vertex_count += vertex_count;
			}
		}
		true
	}

	//==============================================================================
	/// 기하 캐시의 지역 정점에 지금 행렬과 투명도를 다시 걸어 묶음에 넣기. (배율과 회전은 같고 이동이나 투명도만 바뀐 때, 스크롤 등, 원본 retranslateGeometryCache)
	/// - 그림 명령은 적어 둔 지역 정점으로 append_batch_vertices 를, 글 명령은 적어 둔 엔트리로 글리프 쿼드 그리기를 다시 부른다. (draw 를 부른 것과 셈이 같다)
	///
	/// # 인자
	/// - `geometry_cache`: 다시 넣을 캐시.
	/// - `is_capturing`: 넣은 디바이스 정점을 캐시에 떠 둘지. (이동이 멈춘 첫 프레임만, 움직이는 동안은 셈만 한다)
	///
	/// # 돌려줌
	/// 캐시와, 넣었으면 true.
	//==============================================================================
	fn retranslate_geometry_cache(&mut self, mut geometry_cache: Box<GeometryCache>, is_capturing: bool) -> (Box<GeometryCache>, bool) {
		if !self.touch_geometry_text_entries(&geometry_cache) {
			return (geometry_cache, false);
		}
		let command_count = geometry_cache.command_count;
		if is_capturing {
			self.geometry_active_cache = Some(geometry_cache);
			for command_index in 0..command_count {
				let (command_type, vertex_count, texture, color, tint_color, entry, position_x, position_y, text_direction, text_align, text_baseline, text_weight, text_softness) = {
					let geometry_command = match self.geometry_active_cache.as_mut() {
						Some(geometry_cache) => {
							&mut geometry_cache.command_list[command_index]
						}
						None => {
							break;
						}
					};
					if let Some(atlas_entry) = &geometry_command.atlas_entry {
						atlas_entry.last_used_frame.set(self.draw_frame_number);
					}
					geometry_command.sub_append_count = 0;
					if geometry_command.command_type == GeometryCommandType::Sprite {
						let local_float_count = geometry_command.vertex_count * FLOATS_PER_VERTEX;
						self.vertex_data[..local_float_count].copy_from_slice(&geometry_command.local_vertex_data[..local_float_count]);
					}
					(geometry_command.command_type, geometry_command.vertex_count, geometry_command.texture, geometry_command.color, geometry_command.tint_color, geometry_command.entry.clone(), geometry_command.position_x, geometry_command.position_y, geometry_command.text_direction, geometry_command.text_align, geometry_command.text_baseline, geometry_command.text_weight, geometry_command.text_softness)
				};
				self.geometry_capture_target = Some(command_index);
				self.image_tint_color = tint_color;
				match command_type {
					GeometryCommandType::Sprite => {
						if let (Some(texture), Some(color)) = (texture, color) {
							self.append_batch_vertices(vertex_count, texture, color);
						}
					}
					GeometryCommandType::Text => {
						self.text_align = text_align;
						self.text_baseline = text_baseline;
						self.text_weight = text_weight;
						self.text_softness = text_softness;
						if let Some(entry) = entry {
							self.write_text_entry_quads(&entry, position_x, position_y, color, text_direction);
						}
					}
				}
			}
			self.geometry_capture_target = None;
			geometry_cache = match self.geometry_active_cache.take() {
				Some(geometry_cache) => {
					geometry_cache
				}
				None => {
					return (Box::new(GeometryCache::new()), false);
				}
			};
		}
		else {
			let begin_matrix = geometry_cache.matrix;
			for geometry_command in &mut geometry_cache.command_list[..command_count] {
				self.touch_atlas_entry(geometry_command);
				self.image_tint_color = geometry_command.tint_color;
				match geometry_command.command_type {
					GeometryCommandType::Sprite => {
						self.append_translated_geometry_command(geometry_command, begin_matrix);
					}
					GeometryCommandType::Text => {
						self.text_align = geometry_command.text_align;
						self.text_baseline = geometry_command.text_baseline;
						self.text_weight = geometry_command.text_weight;
						self.text_softness = geometry_command.text_softness;
						if let Some(entry) = &geometry_command.entry {
							self.write_text_entry_quads(entry, geometry_command.position_x, geometry_command.position_y, geometry_command.color, geometry_command.text_direction);
						}
					}
				}
			}
		}
		geometry_cache.matrix.e = self.transform_matrix.e;
		geometry_cache.matrix.f = self.transform_matrix.f;
		geometry_cache.global_alpha = self.global_alpha;
		geometry_cache.is_world_vertex_stale = !is_capturing;
		(geometry_cache, true)
	}

	//==============================================================================
	/// 그림 명령을 지금 이동과 투명도로 묶음에 넣기. (이동만 바뀌는 동안 부른다, 원본 appendTranslatedGeometryCommand)
	/// - 행렬 곱의 앞부분(a * x + c * y, b * x + d * y)을 f64 로 떠 두고 이동만 더한다.
	///   append_batch_vertices 와 셈 차례가 같아((a * x + c * y) + e 를 배정밀도로 셈한 뒤 f32 로 적음) 결과가 비트까지 같다.
	//==============================================================================
	fn append_translated_geometry_command(&mut self, geometry_command: &mut GeometryCommand, begin_matrix: TransformMatrix) {
		let (texture, color) = match (geometry_command.texture, geometry_command.color) {
			(Some(texture), Some(color)) => {
				(texture, color)
			}
			_ => {
				return;
			}
		};
		let vertex_count = geometry_command.vertex_count;
		if !geometry_command.is_linear_position_valid {
			geometry_command.linear_position_data.clear();
			for vertex_index in 0..vertex_count {
				let position_x = geometry_command.local_vertex_data[vertex_index * FLOATS_PER_VERTEX] as f64;
				let position_y = geometry_command.local_vertex_data[vertex_index * FLOATS_PER_VERTEX + 1] as f64;
				geometry_command.linear_position_data.push(begin_matrix.a * position_x + begin_matrix.c * position_y);
				geometry_command.linear_position_data.push(begin_matrix.b * position_x + begin_matrix.d * position_y);
			}
			geometry_command.is_linear_position_valid = true;
		}
		let texture_slot = self.prepare_batch(vertex_count, texture) as f32;
		let clip_slot = self.shader_clip_slot as f32;
		if self.batch_vertex_count == 0 {
			self.begin_batch_segments();
		}
		if self.batch_retained_flush.is_some() {
			self.add_batch_direct_span(vertex_count);
		}

		// append_batch_vertices 와 같은 색 셈.
		let color_alpha = color.alpha * self.global_alpha;
		let color_red = color.red * color_alpha;
		let color_green = color.green * color_alpha;
		let color_blue = color.blue * color_alpha;
		let tint_color_value_list = match geometry_command.tint_color {
			Some(tint_color) => {
				[tint_color.red as f32, tint_color.green as f32, tint_color.blue as f32, tint_color.alpha as f32]
			}
			None => {
				[0.0, 0.0, 0.0, 0.0]
			}
		};
		let matrix_e = self.transform_matrix.e;
		let matrix_f = self.transform_matrix.f;
		let mut write_offset = self.batch_vertex_count * BATCH_FLOATS_PER_VERTEX;
		for vertex_index in 0..vertex_count {
			let read_offset = vertex_index * FLOATS_PER_VERTEX;
			let batch_vertex = &mut self.batch_vertex_data[write_offset..write_offset + BATCH_FLOATS_PER_VERTEX];
			batch_vertex[0] = (geometry_command.linear_position_data[vertex_index * 2] + matrix_e) as f32;
			batch_vertex[1] = (geometry_command.linear_position_data[vertex_index * 2 + 1] + matrix_f) as f32;
			batch_vertex[2] = geometry_command.local_vertex_data[read_offset + 2];
			batch_vertex[3] = geometry_command.local_vertex_data[read_offset + 3];
			batch_vertex[4] = color_red as f32;
			batch_vertex[5] = color_green as f32;
			batch_vertex[6] = color_blue as f32;
			batch_vertex[7] = color_alpha as f32;
			batch_vertex[8..12].copy_from_slice(&tint_color_value_list);
			batch_vertex[12] = texture_slot;
			batch_vertex[13] = clip_slot;
			write_offset += BATCH_FLOATS_PER_VERTEX;
		}
		self.batch_vertex_count += vertex_count;
	}

	//==============================================================================
	/// 모아 둔 묶음 내보내기. (GL 상태를 바꾸기 전, 프레임 끝, GL 을 직접 쓰기 전에 부른다)
	/// - 묶음의 텍스처를 0 번부터의 유닛에 묶는다. 쓰지 않는 칸의 유닛에는 흰 텍스처를 묶어, 지난 그리기의 텍스처가 지금 그리는 칸(렌더 타겟)이어도 되먹임이 생기지 않게 한다. (원본과 같음)
	//==============================================================================
	pub fn flush_batch(&mut self) {
		if self.batch_vertex_count == 0 {
			return;
		}
		let vertex_count = self.batch_vertex_count;
		let texture_count = self.batch_texture_count;
		let batch_texture_list = self.batch_texture_list;
		let first_texture = batch_texture_list[0];
		self.batch_vertex_count = 0;
		self.clear_batch_textures();
		let clip_rect_count = self.batch_clip_rect_count;
		self.batch_clip_rect_count = 1;
		self.batch_generation += 1;

		// 조각을 적은 묶음은 이 차례의 남김 칸 버퍼로 그린다. 지난번과 같은 자리의 같은 조각은 올리지 않고 바뀐 범위만 고쳐 올린다.
		let flush_index = self.batch_flush_index;
		self.batch_flush_index += 1;
		let retained_index = self.batch_retained_flush.take();
		// 남긴 묶음의 올리기 계획. (None 이면 모두 올린다, Some(0) 이면 바뀐 것이 없다, 그 밖에는 batch_dirty_range_list 의 범위만 올린다)
		let mut dirty_range_count: Option<usize> = None;
		let mut is_full_upload = true;
		match retained_index {
			Some(retained_index) => {
				let retained_flush = &self.batch_retained_flush_list[retained_index];
				let is_partial_uploadable = retained_flush.is_valid && retained_flush.buffer_vertex_count >= vertex_count && retained_flush.vertex_array.is_some() && retained_flush.vertex_buffer.is_some();
				dirty_range_count = self.collect_batch_dirty_ranges(retained_index, is_partial_uploadable);
				is_full_upload = match dirty_range_count {
					None => {
						true
					}
					Some(range_count) => {
						range_count == 1 && self.batch_dirty_range_list[0] == (0, vertex_count)
					}
				};
				if is_full_upload {
					self.write_batch_segments();
				}
				else if dirty_range_count != Some(0) {
					self.write_batch_segments_in_ranges();
				}
				self.batch_retained_flush_list[retained_index].is_valid = false;
			}
			None => {
				// 정점을 바로 쓴 묶음은 남기지 않는다. (이 차례의 남김 칸은 다음 프레임에 다시 올리게 한다)
				if flush_index < self.batch_retained_flush_list.len() {
					self.batch_retained_flush_list[flush_index].is_valid = false;
				}
			}
		}
		self.batch_segment_list.clear();
		self.batch_deferred_segment_count = 0;
		let first_texture = match first_texture {
			Some(first_texture) if texture_count > 0 => {
				first_texture
			}
			_ => {
				return;
			}
		};
		self.release_clip_scissor();
		self.apply_draw_state();
		let batch_shader_program = match &self.batch_shader_program {
			Some(batch_shader_program) => {
				batch_shader_program
			}
			None => {
				return;
			}
		};
		self.use_shader_program(batch_shader_program);
		let vertex_bytes = float_slice_to_bytes(&self.batch_vertex_data[..vertex_count * BATCH_FLOATS_PER_VERTEX]);
		match retained_index {
			Some(retained_index) => {
				let (vertex_array, vertex_buffer) = match (self.batch_retained_flush_list[retained_index].vertex_array, self.batch_retained_flush_list[retained_index].vertex_buffer) {
					(Some(vertex_array), Some(vertex_buffer)) => {
						(Some(vertex_array), Some(vertex_buffer))
					}
					_ => {
						self.create_batch_vertex_input(batch_shader_program).ok().unzip()
					}
				};
				self.gl.set_device_vertex_input(vertex_array);
				let retained_flush = &mut self.batch_retained_flush_list[retained_index];
				retained_flush.vertex_array = vertex_array;
				retained_flush.vertex_buffer = vertex_buffer;
				if dirty_range_count == Some(0) {
					self.retained_batch_count += 1;
				}
				else if let Some(vertex_buffer) = vertex_buffer {
					if is_full_upload {
						// 처음이거나, 지난번보다 정점이 많거나, 모두 바뀌었으면 새 저장소를 잡으며 모두 올린다.
						self.gl.write_device_buffer(vertex_buffer, 0, vertex_bytes, true);
						retained_flush.buffer_vertex_count = vertex_count;
						self.batch_upload_byte_count += vertex_bytes.len() as u64;
					}
					else {
						// 바뀐 범위만 고쳐 올린다.
						let stride_bytes = BATCH_FLOATS_PER_VERTEX * 4;
						for (start_vertex, end_vertex) in self.batch_dirty_range_list.iter() {
							let range_bytes = &vertex_bytes[start_vertex * stride_bytes..end_vertex * stride_bytes];
							self.gl.write_device_buffer(vertex_buffer, start_vertex * stride_bytes, range_bytes, false);
							self.batch_upload_byte_count += range_bytes.len() as u64;
						}
					}
				}
				self.batch_retained_flush_list[retained_index].is_valid = vertex_array.is_some() && vertex_buffer.is_some();
			}
			None => {
				self.gl.set_device_vertex_input(self.batch_vertex_array);
				if let Some(batch_vertex_buffer) = self.batch_vertex_buffer {
					self.gl.write_device_buffer(batch_vertex_buffer, 0, vertex_bytes, true);
				}
				self.batch_upload_byte_count += vertex_bytes.len() as u64;
			}
		}
		self.batch_uniform_memory.upload(&self.gl, &self.projection_matrix_array, self.applied_viewport_height, &self.batch_clip_rect_data[..clip_rect_count * 4]);

		// 텍스처 묶기. (상태 캐시가 이미 묶였다고 기억하는 유닛은 건너뛴다, 1 번 유닛은 셰이더 섞기의 떠 온 아래와 같이 쓴다)
		// 데스크탑 GL 은 지운 텍스처 이름을 다시 쓰지만(글자 캐시가 프레임 중에 지운다) 지울 때 상태 캐시가 그 묶음을 잊으므로, 같은 이름의 새 텍스처는 다시 묶는다.
		self.bind_main_texture(first_texture);
		let mut binding_list = [(0u32, None); BATCH_TEXTURE_SLOT_LIMIT];
		for (slot_index, binding) in binding_list.iter_mut().enumerate() {
			*binding = (slot_index as u32, if slot_index < texture_count { batch_texture_list[slot_index] } else { Some(self.white_texture) });
		}
		let binding_list = &binding_list[1..self.batch_texture_slot_count.max(1)];
		let mut unbound_mask = crate::core::glstatecache::read_unbound_texture_mask(&self.gl, binding_list);
		let is_texture_unit_changed = unbound_mask != 0;
		while unbound_mask != 0 {
			let (unit, texture) = binding_list[unbound_mask.trailing_zeros() as usize];
			unbound_mask &= unbound_mask - 1;
			unsafe {
				crate::core::glstatecache::active_texture(&self.gl, glow::TEXTURE0 + unit);
				crate::core::glstatecache::bind_texture(&self.gl, glow::TEXTURE_2D, texture);
			}
		}
		if is_texture_unit_changed {
			unsafe {
				crate::core::glstatecache::active_texture(&self.gl, glow::TEXTURE0);
			}
		}
		self.apply_color_mask();
		unsafe {
			crate::core::glstatecache::draw_arrays(&self.gl, glow::TRIANGLES, 0, vertex_count as i32);

			// 기본 버텍스 어레이로 복귀. (프로그램은 다음에 낱장으로 그릴 때 건다)
			self.gl.set_device_vertex_input(Some(self.vertex_array));
		}
		self.draw_call_count += 1;
		self.draw_vertex_count += vertex_count as u32;
	}

	//==============================================================================
	/// 묶어 그리기 켜고 끄기. (기본 켬. 끄면 원본처럼 그리기 하나에 드로우 콜 하나)
	/// - 켜면 연이은 드로우(이미지, 도형, 글자, 정점 색 쿼드)를 정점에 변환과 색을 실어 쌓아 두었다가 한 번의 드로우 콜로 그린다.
	/// - 텍스처는 한 묶음에 여러 장(기기 텍스처 유닛 수와 16 가운데 작은 것)까지 묶어 텍스처가 바뀌어도 이어진다. (PixiJS 와 같은 꼴)
	/// - 축에 맞고 화소 경계에 놓인 자르기(begin_clip_rect)는 정점의 자르기 사각형으로 셰이더가 잘라 묶음을 끊지 않는다. (돌아갔거나 둥근 자르기는 스텐실)
	/// - 텍스처 칸이 차거나, 블렌드, 스텐실 자르기, 바꿔 끼운 셰이더가 바뀌거나 버퍼가 차면 그때까지 쌓인 것을 그리고, 프레임 끝에 엔진이 남은 것을 그린다.
	///
	/// # 인자
	/// - `is_batching_enabled`: true 면 연이은 그리기를 모아 한 번에 그린다. (끌 때 모아 둔 것을 먼저 내보낸다)
	//==============================================================================
	pub fn set_batching_enabled(&mut self, is_batching_enabled: bool) {
		if !is_batching_enabled {
			self.flush_batch();
		}
		self.is_batching_enabled = is_batching_enabled;
	}

	//==============================================================================
	/// 묶어 그리기 여부.
	///
	/// # 돌려줌
	/// 묶어 그리기가 켜져 있으면 true. (처음 true)
	//==============================================================================
	pub fn is_batching_enabled(&self) -> bool {
		self.is_batching_enabled
	}

	//==============================================================================
	/// 화면 밖 거르기 켜고 끄기. (기본 켬)
	///
	/// # 인자
	/// - `is_culling_enabled`: true 면 화면 밖 노드의 그리기를 건너뛴다.
	//==============================================================================
	pub fn set_culling_enabled(&mut self, is_culling_enabled: bool) {
		self.is_culling_enabled = is_culling_enabled;
	}

	//==============================================================================
	/// 화면 밖 거르기 여부.
	///
	/// # 돌려줌
	/// 화면 밖 거르기가 켜져 있으면 true. (처음 true)
	//==============================================================================
	pub fn is_culling_enabled(&self) -> bool {
		self.is_culling_enabled
	}

	//==============================================================================
	/// 현재 변환 기준의 사각형이 화면(드로잉 버퍼)과 걸린 자르기 안에 걸치는지. (네 꼭짓점을 변환한 경계 상자로 본다)
	/// - begin_clip_rect 로 건 자르기(겹친 것 모두)의 경계 상자 밖이면 보이지 않는 것으로 본다. (유니티 RectMask2D 처럼 스크롤 칸 밖 줄을 그리지 않는다)
	///
	/// # 인자
	/// - `rect`: 지금 변환 기준의 사각형. (로컬 좌표, 픽셀)
	///
	/// # 돌려줌
	/// 변환한 네 꼭짓점의 경계 상자가 드로잉 버퍼(0, 0 에서 너비, 높이까지)와 걸린 자르기의 경계 상자 안에 걸치면 true. (경계에 닿기만 해도 true)
	//==============================================================================
	pub fn is_local_rect_visible(&self, rect: Rect) -> bool {
		self.read_local_rect_visibility(rect) != NodeVisibility::Outside
	}

	//==============================================================================
	/// 현재 변환 기준의 사각형이 화면과 걸린 자르기에 다 밖인지, 다 안인지(한 디바이스 픽셀 안쪽), 걸치는지. (원본 #readLocalRectVisibility, 뷰포트가 없으면 모름)
	//==============================================================================
	pub(crate) fn read_local_rect_visibility(&self, rect: Rect) -> NodeVisibility {
		let matrix = self.transform_matrix;
		let left_x = rect.position.x;
		let top_y = rect.position.y;
		let right_x = rect.position.x + rect.size.x;
		let bottom_y = rect.position.y + rect.size.y;
		let corner_list: [(f64, f64); 4] = [(left_x, top_y), (right_x, top_y), (left_x, bottom_y), (right_x, bottom_y)];
		let mut minimum_x = f64::MAX;
		let mut minimum_y = f64::MAX;
		let mut maximum_x = f64::MIN;
		let mut maximum_y = f64::MIN;
		for (corner_x, corner_y) in corner_list {
			let transformed_x = matrix.a * corner_x + matrix.c * corner_y + matrix.e;
			let transformed_y = matrix.b * corner_x + matrix.d * corner_y + matrix.f;
			minimum_x = minimum_x.min(transformed_x);
			minimum_y = minimum_y.min(transformed_y);
			maximum_x = maximum_x.max(transformed_x);
			maximum_y = maximum_y.max(transformed_y);
		}
		let viewport_width = self.applied_viewport_width as f64;
		let viewport_height = self.applied_viewport_height as f64;

		// 걸린 자르기의 경계 상자도 본다. (자르기 밖은 보이지 않는다, 유니티 RectMask2D 와 같다)
		let mut visible_minimum_x = 0.0;
		let mut visible_minimum_y = 0.0;
		let mut visible_maximum_x = viewport_width;
		let mut visible_maximum_y = viewport_height;
		if let Some(clip_entry) = self.clip_stack.last() {
			visible_minimum_x = clip_entry.cull_minimum_x.max(visible_minimum_x);
			visible_minimum_y = clip_entry.cull_minimum_y.max(visible_minimum_y);
			visible_maximum_x = clip_entry.cull_maximum_x.min(visible_maximum_x);
			visible_maximum_y = clip_entry.cull_maximum_y.min(visible_maximum_y);
		}
		if !(maximum_x >= visible_minimum_x && maximum_y >= visible_minimum_y && minimum_x <= visible_maximum_x && minimum_y <= visible_maximum_y) {
			return NodeVisibility::Outside;
		}
		if minimum_x >= visible_minimum_x + 1.0 && minimum_y >= visible_minimum_y + 1.0 && maximum_x <= visible_maximum_x - 1.0 && maximum_y <= visible_maximum_y - 1.0 {
			return NodeVisibility::Inside;
		}
		NodeVisibility::Unknown
	}

	//==============================================================================
	/// 하위 트리째 그리기 건너뛰기 켜고 끄기. (기본 켬, 원본 setSubtreeCullingEnabled)
	/// - 켜면 노드와 자손이 그리는 곳을 모두 품는 하위 트리 그리기 경계(NodeTree::read_subtree_draw_bounds)가 화면과 걸린 자르기 밖일 때 그 노드와 자손의 그리기를 통째로 건너뛴다. tick 은 그대로 돈다.
	/// - 화면 밖 거르기(set_culling_enabled)가 꺼져 있으면 이것도 하지 않는다. 기즈모를 모두 그리게 했으면 건너뛰지 않는다.
	///
	/// # 인자
	/// - `is_subtree_culling_enabled`: true 면 화면 밖 하위 트리를 통째로 건너뛴다.
	///
	/// # 예제
	/// 끄고 켜기
	/// ```rust,no_run
	/// use vanilla::Graphic;
	///
	/// fn compare_culling(graphic: &mut Graphic) {
	/// 	assert!(graphic.is_subtree_culling_enabled());
	/// 	graphic.set_subtree_culling_enabled(false);
	/// 	assert!(!graphic.is_subtree_culling_enabled());
	/// 	let culled_subtree_count = graphic.get_last_frame_culled_subtree_count();
	/// 	assert!(culled_subtree_count < u32::MAX);
	/// }
	/// ```
	//==============================================================================
	pub fn set_subtree_culling_enabled(&mut self, is_subtree_culling_enabled: bool) {
		self.is_subtree_culling_enabled = is_subtree_culling_enabled;
	}

	//==============================================================================
	/// 하위 트리째 그리기 건너뛰기 여부. (원본 isSubtreeCullingEnabled)
	///
	/// # 돌려줌
	/// 켜져 있으면 true. (처음 true)
	//==============================================================================
	pub fn is_subtree_culling_enabled(&self) -> bool {
		self.is_subtree_culling_enabled
	}

	//==============================================================================
	/// 지난 프레임에 화면 밖이라 그리기를 통째로 건너뛴 하위 트리 수. (원본 getLastFrameCulledSubtreeCount)
	///
	/// # 돌려줌
	/// 지난 프레임에 건너뛴 하위 트리 수. (begin_frame_statistics 가 넘겨 둔 값, 건너뛴 노드의 자손은 세지 않는다)
	//==============================================================================
	pub fn get_last_frame_culled_subtree_count(&self) -> u32 {
		self.last_frame_culled_subtree_count
	}

	//==============================================================================
	/// 이번 프레임에 화면 밖이라 그리기를 통째로 건너뛴 하위 트리 수 더하기. (원본 addCulledSubtreeCount, NodeTree::draw_children 이 보이는 범위 밖 자식을 한꺼번에 건너뛰고 부른다)
	///
	/// # 인자
	/// - `culled_subtree_count`: 더할 하위 트리 수.
	//==============================================================================
	pub fn add_culled_subtree_count(&mut self, culled_subtree_count: u32) {
		self.culled_subtree_count += culled_subtree_count;
	}

	//==============================================================================
	/// 보이는 사각형(화면과 걸린 자르기, is_local_rect_visible 과 같은 것)을 지금 변환의 지역 좌표로 거꾸로 옮긴 경계 상자 읽기. (원본 readLocalVisibleBounds)
	/// - 돌림이나 기울임이 있으면 넉넉하다(네 꼭짓점의 경계 상자, 디바이스 사각형을 한 픽셀씩 넓혀 옮김). 이 사각형 밖에 그리는 것은 보이지 않는다.
	/// - 노드가 많은 자식 가운데 보이는 범위를 찾을 때 쓴다(NodeTree::draw_children). 변환과 자르기가 같으면 다시 셈하지 않는다.
	///
	/// # 돌려줌
	/// 지역 좌표의 보이는 경계 상자. 화면 밖 거르기나 하위 트리 거르기가 꺼졌거나, 기즈모를 모두 그리거나, 뷰포트를 아직 정하지 않았거나, 변환을 거꾸로 걸 수 없으면(배율 0) None.
	///
	/// # 예제
	/// 두 배로 키운 변환에서는 보이는 사각형이 반이 된다
	/// ```rust,no_run
	/// use vanilla::Graphic;
	///
	/// fn read_scaled(graphic: &mut Graphic) {
	/// 	if let Some(visible_rect) = graphic.read_local_visible_bounds() {
	/// 		graphic.push_state();
	/// 		graphic.scale(2.0, 2.0);
	/// 		let scaled_rect = graphic.read_local_visible_bounds().expect("visible");
	/// 		assert!((scaled_rect.size.x * 2.0 - visible_rect.size.x).abs() < 1e-9);
	/// 		graphic.pop_state();
	/// 	}
	/// }
	/// ```
	//==============================================================================
	pub fn read_local_visible_bounds(&mut self) -> Option<Rect> {
		if !self.is_culling_enabled || !self.is_subtree_culling_enabled || self.is_force_gizmos_visible() || !self.update_local_visible_bounds() {
			return None;
		}
		let bounds = self.local_visible_bounds;
		Some(Rect::create(bounds[0], bounds[1], bounds[2] - bounds[0], bounds[3] - bounds[1]))
	}

	//==============================================================================
	/// 보이는 사각형을 지금 변환의 지역 좌표로 거꾸로 옮긴 경계 상자 셈하기. (셈할 수 있으면 true)
	/// - 변환과 보이는 디바이스 사각형이 지난번과 같으면 다시 셈하지 않는다. (한 부모의 자식들을 그리는 동안은 같다)
	//==============================================================================
	fn update_local_visible_bounds(&mut self) -> bool {
		let viewport_width = self.applied_viewport_width as f64;
		let viewport_height = self.applied_viewport_height as f64;
		if viewport_width <= 0.0 || viewport_height <= 0.0 {
			return false;
		}
		let mut visible_minimum_x = 0.0;
		let mut visible_minimum_y = 0.0;
		let mut visible_maximum_x = viewport_width;
		let mut visible_maximum_y = viewport_height;
		if let Some(clip_entry) = self.clip_stack.last() {
			visible_minimum_x = clip_entry.cull_minimum_x.max(visible_minimum_x);
			visible_minimum_y = clip_entry.cull_minimum_y.max(visible_minimum_y);
			visible_maximum_x = clip_entry.cull_maximum_x.min(visible_maximum_x);
			visible_maximum_y = clip_entry.cull_maximum_y.min(visible_maximum_y);
		}
		let matrix = self.transform_matrix;
		let key_list = [matrix.a, matrix.b, matrix.c, matrix.d, matrix.e, matrix.f, visible_minimum_x, visible_minimum_y, visible_maximum_x, visible_maximum_y];
		if key_list == self.local_visible_key_list {
			return self.is_local_visible_bounds_known;
		}
		self.local_visible_key_list = key_list;

		// 거꾸로 건다. (지역 = 역행렬 x (디바이스 - 옮김))
		let determinant = matrix.a * matrix.d - matrix.b * matrix.c;
		self.is_local_inner_bounds_known = false;
		if determinant == 0.0 || !determinant.is_finite() {
			self.is_local_visible_bounds_known = false;
			return false;
		}
		let inverse_determinant = 1.0 / determinant;
		let left_x = visible_minimum_x - 1.0 - matrix.e;
		let top_y = visible_minimum_y - 1.0 - matrix.f;
		let right_x = visible_maximum_x + 1.0 - matrix.e;
		let bottom_y = visible_maximum_y + 1.0 - matrix.f;
		let corner_list: [(f64, f64); 4] = [(left_x, top_y), (right_x, top_y), (left_x, bottom_y), (right_x, bottom_y)];
		let mut minimum_x = f64::INFINITY;
		let mut minimum_y = f64::INFINITY;
		let mut maximum_x = f64::NEG_INFINITY;
		let mut maximum_y = f64::NEG_INFINITY;
		for (corner_x, corner_y) in corner_list {
			let local_x = (matrix.d * corner_x - matrix.c * corner_y) * inverse_determinant;
			let local_y = (matrix.a * corner_y - matrix.b * corner_x) * inverse_determinant;
			minimum_x = minimum_x.min(local_x);
			minimum_y = minimum_y.min(local_y);
			maximum_x = maximum_x.max(local_x);
			maximum_y = maximum_y.max(local_y);
		}
		let is_finite = minimum_x.is_finite() && minimum_y.is_finite() && maximum_x.is_finite() && maximum_y.is_finite();
		self.local_visible_bounds = [minimum_x, minimum_y, maximum_x, maximum_y];
		self.is_local_visible_bounds_known = is_finite;

		// 축에 맞는 변환이면 한 디바이스 픽셀 좁힌 안쪽 사각형도 옮겨 둔다. (부모 좌표에서 '다 안' 을 볼 때 쓴다)
		if is_finite && matrix.b == 0.0 && matrix.c == 0.0 && visible_maximum_x - visible_minimum_x > 2.0 && visible_maximum_y - visible_minimum_y > 2.0 {
			let inner_left_x = (visible_minimum_x + 1.0 - matrix.e) / matrix.a;
			let inner_right_x = (visible_maximum_x - 1.0 - matrix.e) / matrix.a;
			let inner_top_y = (visible_minimum_y + 1.0 - matrix.f) / matrix.d;
			let inner_bottom_y = (visible_maximum_y - 1.0 - matrix.f) / matrix.d;
			self.local_inner_bounds = [inner_left_x.min(inner_right_x), inner_top_y.min(inner_bottom_y), inner_left_x.max(inner_right_x), inner_top_y.max(inner_bottom_y)];
			self.is_local_inner_bounds_known = self.local_inner_bounds.iter().all(|value| value.is_finite());
		}
		is_finite
	}

	//==============================================================================
	/// 지역 좌표의 보이는 사각형 안쪽 사각형. (read_local_visible_bounds 를 부른 뒤, 변환이 축에 맞을 때만, 최소 x, 최소 y, 최대 x, 최대 y)
	//==============================================================================
	pub(crate) fn read_local_inner_bounds(&self) -> Option<[f64; 4]> {
		if !self.is_local_inner_bounds_known {
			return None;
		}
		Some(self.local_inner_bounds)
	}

	//==============================================================================
	/// 하위 트리가 보이는 사각형(화면과 걸린 자르기) 안에 다 든 노드를 그리는 중인지. (원본 Graphic.isInsideVisibleBounds)
	/// - 참이면 그 노드의 자손은 화면 밖 견주기 없이 그려도 된다. 그 아래에서 자르기를 새로 걸면 그 자르기 안에서는 거짓이다(다시 견준다).
	/// - 화면 밖 거르기나 하위 트리 거르기가 꺼졌거나 기즈모를 모두 그리면 거짓.
	///
	/// # 돌려줌
	/// 다 안이면 true.
	///
	/// # 예제
	/// 그리는 컴포넌트에서 '다 안' 인지 보기
	/// ```rust,no_run
	/// use vanilla::Graphic;
	///
	/// fn draw_marker(graphic: &mut Graphic) {
	/// 	if graphic.is_inside_visible_bounds() {
	/// 		assert!(graphic.is_subtree_culling_enabled());
	/// 	}
	/// }
	/// ```
	//==============================================================================
	pub fn is_inside_visible_bounds(&self) -> bool {
		match self.inside_visible_state {
			Some(inside_visible_state) => {
				inside_visible_state == (self.clip_state_serial, self.applied_viewport_width, self.applied_viewport_height) && self.is_culling_enabled && self.is_subtree_culling_enabled && !self.is_force_gizmos_visible()
			}
			None => {
				false
			}
		}
	}

	//==============================================================================
	/// 지금 노드의 하위 트리가 보이는 사각형 안에 다 들었다고 적는다. (NodeTree::draw_node 가 부른다, 지난 상태를 돌려주니 그 노드를 다 그린 뒤 restore_inside_visible_state 로 돌린다)
	//==============================================================================
	pub(crate) fn begin_inside_visible_state(&mut self) -> Option<(u64, i32, i32)> {
		let previous_state = self.inside_visible_state;
		self.inside_visible_state = Some((self.clip_state_serial, self.applied_viewport_width, self.applied_viewport_height));
		previous_state
	}

	//==============================================================================
	/// '다 안' 상태 돌리기. (begin_inside_visible_state 가 돌려준 것)
	//==============================================================================
	pub(crate) fn restore_inside_visible_state(&mut self, previous_state: Option<(u64, i32, i32)>) {
		self.inside_visible_state = previous_state;
	}

	//==============================================================================
	/// 이번 프레임에 거른 노드 수 더하기. (NodeTree 가 부른다)
	///
	/// # 인자
	/// - `culled_node_count`: 더할 노드 수.
	//==============================================================================
	pub fn add_culled_node_count(&mut self, culled_node_count: u32) {
		self.culled_node_count += culled_node_count;
	}

	//==============================================================================
	/// 지난 프레임에 화면 밖이라 거른 노드 수.
	///
	/// # 돌려줌
	/// 지난 프레임에 거른 노드 수. (begin_frame_statistics 가 넘겨 둔 값)
	//==============================================================================
	pub fn get_last_frame_culled_node_count(&self) -> u32 {
		self.last_frame_culled_node_count
	}

	//==============================================================================
	/// 프레임 그리기 통계 시작.
	/// - 엔진이 매 프레임 씬을 그리기 전에 부른다. 지난 프레임의 드로우 콜 / 정점 수를 넘겨 두고 이번 프레임 값을 비운다.
	//==============================================================================
	pub fn begin_frame_statistics(&mut self) {
		self.flush_batch();
		self.last_frame_draw_call_count = self.draw_call_count;
		self.last_frame_draw_vertex_count = self.draw_vertex_count;
		self.last_frame_culled_node_count = self.culled_node_count;
		self.last_frame_culled_subtree_count = self.culled_subtree_count;
		self.last_frame_geometry_cache_hit_count = self.geometry_cache_hit_count;
		self.last_frame_geometry_rebuild_count = self.geometry_rebuild_count;
		self.last_frame_retained_batch_count = self.retained_batch_count;
		// 프레임 프로파일러의 2D 그리기 수. (지난 프레임 값, 꺼져 있으면 깃발 하나만 본다)
		if crate::core::frameprofiler::is_active() {
			crate::core::frameprofiler::record_two_dimensional_draw_counts(self.last_frame_draw_call_count, self.get_last_frame_triangle_count());
		}
		self.geometry_cache_hit_count = 0;
		self.geometry_rebuild_count = 0;
		self.retained_batch_count = 0;
		self.batch_flush_index = 0;
		self.draw_call_count = 0;
		self.draw_vertex_count = 0;
		self.culled_node_count = 0;
		self.culled_subtree_count = 0;
		self.draw_frame_number += 1;
	}

	//==============================================================================
	/// 그리기 프레임 번호. (begin_frame_statistics 마다 하나씩 오른다)
	//==============================================================================
	pub(crate) fn get_draw_frame_number(&self) -> u64 {
		self.draw_frame_number
	}

	//==============================================================================
	/// 지난 프레임의 드로우 콜 수.
	///
	/// # 돌려줌
	/// 지난 프레임의 드로우 콜 수. (begin_frame_statistics 가 넘겨 둔 값)
	//==============================================================================
	pub fn get_last_frame_draw_call_count(&self) -> u32 {
		self.last_frame_draw_call_count
	}

	//==============================================================================
	/// 지난 프레임에 그린 정점 수.
	///
	/// # 돌려줌
	/// 지난 프레임에 그린 정점 수.
	//==============================================================================
	pub fn get_last_frame_vertex_count(&self) -> u32 {
		self.last_frame_draw_vertex_count
	}

	//==============================================================================
	/// 지난 프레임에 그린 삼각형 수.
	///
	/// # 돌려줌
	/// 지난 프레임의 정점 수를 3 으로 나눈 값.
	//==============================================================================
	pub fn get_last_frame_triangle_count(&self) -> u32 {
		self.last_frame_draw_vertex_count / 3
	}

	//==============================================================================
	/// 묶어 그리기 자원 준비. (셰이더, 버텍스 어레이, 버텍스 버퍼. 처음 쓸 때 만든다)
	//==============================================================================
	fn ensure_batch_resources(&mut self) -> Result<(), String> {
		if self.batch_shader_program.is_some() {
			return Ok(());
		}
		let texture_slot_count = (self.gl.get_limits().maximum_fragment_samplers.max(1) as usize).min(BATCH_TEXTURE_SLOT_LIMIT);
		let batch_shader_program = ShaderProgram::new(&self.gl, BATCH_VERTEXSHADER_SOURCE, &create_batch_fragment_shader_source(texture_slot_count))?;
		self.batch_texture_slot_count = texture_slot_count;
		self.clear_batch_textures();
		self.batch_clip_rect_data = create_batch_clip_rect_data();
		self.batch_clip_rect_count = 1;
		let (batch_vertex_array, batch_vertex_buffer) = self.create_batch_vertex_input(&batch_shader_program)?;
		self.gl.set_device_vertex_input(Some(self.vertex_array));
		self.batch_vertex_array = Some(batch_vertex_array);
		self.batch_vertex_buffer = Some(batch_vertex_buffer);
		self.use_shader_program(&batch_shader_program);
		let texture_unit_list: Vec<i32> = (0..texture_slot_count as i32).collect();
		let main_texture_list_location = batch_shader_program.get_uniform_location(&self.gl, "mainTextureList");
		unsafe {
			self.gl.uniform_1_i32_slice(main_texture_list_location.as_ref(), &texture_unit_list);
		}
		self.apply_image_mipmap_bias(&batch_shader_program);
		self.batch_uniform_memory = BatchUniformMemory { location_list: ["projectionMatrix", "framebufferHeight", "clipRectList"].map(|name| batch_shader_program.get_uniform_location(&self.gl, name)), ..BatchUniformMemory::default() };
		self.batch_shader_program = Some(batch_shader_program);
		Ok(())
	}

	//==============================================================================
	/// 파티클 배치 자원 준비. (처음 쓸 때 만든다)
	//==============================================================================
	fn ensure_particle_batch_resources(&mut self) -> Result<(), String> {
		if self.particle_shader_program.is_some() {
			return Ok(());
		}
		let particle_shader_program = ShaderProgram::new(&self.gl, PARTICLE_VERTEXSHADER_SOURCE, PARTICLE_FRAGMENTSHADER_SOURCE)?;
		let attribute_layout = [("vertexPosition", VertexFormat::Float2, 0), ("vertexTextureCoordinate", VertexFormat::Float2, 8), ("vertexColor", VertexFormat::Float4, 16)];
		let (particle_vertex_array, particle_vertex_buffer) = create_stream_vertex_input(&self.gl, &particle_shader_program, "GraphicParticleVertices", PARTICLE_VERTEX_CAPACITY * PARTICLE_FLOATS_PER_VERTEX * 4, PARTICLE_FLOATS_PER_VERTEX * 4, &attribute_layout)?;
		self.gl.set_device_vertex_input(Some(self.vertex_array));
		self.particle_vertex_array = Some(particle_vertex_array);
		self.particle_vertex_buffer = Some(particle_vertex_buffer);
		self.use_shader_program(&particle_shader_program);
		let main_texture_location = particle_shader_program.get_uniform_location(&self.gl, "mainTexture");
		unsafe {
			self.gl.uniform_1_i32(main_texture_location.as_ref(), 0);
		}
		self.apply_image_mipmap_bias(&particle_shader_program);
		self.particle_shader_program = Some(particle_shader_program);
		Ok(())
	}

	//==============================================================================
	/// 파티클 버텍스 기록용 배열 반환. (minimum_float_count 이상, 용량을 넘으면 용량까지)
	///
	/// # 인자
	/// - `minimum_float_count`: 쓸 플로트 수. (정점 하나에 PARTICLE_FLOATS_PER_VERTEX 개: x, y, u, v, r, g, b, a)
	///
	/// # 돌려줌
	/// 앞에서부터 minimum_float_count 개의 배열. (용량 정점 8192 개를 넘게 달라면 용량까지, 지난번 값이 남아 있을 수 있다)
	//==============================================================================
	pub fn get_particle_vertex_data(&mut self, minimum_float_count: usize) -> &mut [f32] {
		let capacity_float_count = PARTICLE_VERTEX_CAPACITY * PARTICLE_FLOATS_PER_VERTEX;
		let float_count = minimum_float_count.min(capacity_float_count);
		if self.particle_vertex_data.len() < float_count {
			self.particle_vertex_data.resize(float_count, 0.0);
		}
		&mut self.particle_vertex_data[..float_count]
	}

	//==============================================================================
	/// 정점마다 색을 실은 쿼드 출력. (get_particle_vertex_data 에 기록한 것)
	///
	/// # 인자
	/// - `vertex_count`: 그릴 정점 수. (쿼드마다 6 개, 용량과 get_particle_vertex_data 로 받은 길이까지만 그린다, 0 이면 아무것도 하지 않는다)
	/// - `texture`: 입힐 텍스처. (get_soft_disc_texture, get_image_texture 같은 것)
	///
	/// # 예제
	/// 정점마다 색을 실은 부드러운 원 두 개
	/// ```rust,no_run
	/// use vanilla::core::graphic::PARTICLE_FLOATS_PER_VERTEX;
	/// use vanilla::Graphic;
	///
	/// fn draw(graphic: &mut Graphic) {
	/// 	let soft_disc_texture = graphic.get_soft_disc_texture();
	/// 	let particle_list: [(f64, f64, [f64; 4]); 2] = [(100.0, 100.0, [1.0, 0.5, 0.0, 1.0]), (140.0, 120.0, [0.2, 0.6, 1.0, 0.5])];
	/// 	let half_size = 24.0;
	/// 	let corner_list: [[f64; 4]; 6] = [[-half_size, -half_size, 0.0, 0.0], [half_size, -half_size, 1.0, 0.0], [half_size, half_size, 1.0, 1.0], [-half_size, -half_size, 0.0, 0.0], [half_size, half_size, 1.0, 1.0], [-half_size, half_size, 0.0, 1.0]];
	/// 	let vertex_data = graphic.get_particle_vertex_data(particle_list.len() * 6 * PARTICLE_FLOATS_PER_VERTEX);
	/// 	let mut offset = 0;
	/// 	for (center_x, center_y, color) in particle_list {
	/// 		for corner in corner_list {
	/// 			let vertex = [center_x + corner[0], center_y + corner[1], corner[2], corner[3], color[0], color[1], color[2], color[3]];
	/// 			vertex_data[offset..offset + PARTICLE_FLOATS_PER_VERTEX].copy_from_slice(&vertex.map(|value| value as f32));
	/// 			offset += PARTICLE_FLOATS_PER_VERTEX;
	/// 		}
	/// 	}
	/// 	graphic.draw_colored_quads(offset / PARTICLE_FLOATS_PER_VERTEX, soft_disc_texture);
	/// }
	/// ```
	//==============================================================================
	pub fn draw_colored_quads(&mut self, vertex_count: usize, texture: GlTexture) {
		self.break_geometry_record();
		if vertex_count == 0 {
			return;
		}

		// 고정 블렌딩이면 묶음에 이어 쌓는다. (이미지, 도형, 글자와 같은 드로우 콜에 들어간다, 원본과 같음)
		let shader_blend_mode_index = self.get_draw_shader_blend_mode_index();
		let is_shader_blend_draw = shader_blend_mode_index > 0;
		let stored_vertex_count = vertex_count.min(self.particle_vertex_data.len() / PARTICLE_FLOATS_PER_VERTEX);
		if self.is_batching_enabled && self.batch_suspend_depth == 0 && !is_shader_blend_draw && stored_vertex_count <= BATCH_VERTEX_CAPACITY && self.prepare_batch_resources() {
			self.append_batch_colored_quads(stored_vertex_count, texture);
			return;
		}
		self.flush_batch();
		self.apply_draw_state();
		if let Err(error) = self.ensure_particle_batch_resources() {
			eprintln!("Graphic: particle resources failed: {}", error);
			return;
		}
		let vertex_count = stored_vertex_count.min(PARTICLE_VERTEX_CAPACITY);

		// 셰이더 섞기 모드는 섞기 프로그램으로 그린다.
		if is_shader_blend_draw {
			if let Err(error) = self.ensure_particle_blend_shader_program() {
				eprintln!("Graphic: particle blend shader program failed: {}", error);
				return;
			}
		}
		self.apply_clip_scissor();
		let selected_shader_program = if is_shader_blend_draw {
			&self.particle_blend_shader_program
		}
		else {
			&self.particle_shader_program
		};
		let particle_shader_program = match selected_shader_program {
			Some(particle_shader_program) => {
				particle_shader_program
			}
			None => {
				return;
			}
		};
		self.transform_matrix.write_to_float32_array(&mut self.model_matrix_array);
		self.use_shader_program(particle_shader_program);
		let projection_matrix_location = particle_shader_program.get_uniform_location(&self.gl, "projectionMatrix");
		let model_matrix_location = particle_shader_program.get_uniform_location(&self.gl, "modelMatrix");
		let global_alpha_location = particle_shader_program.get_uniform_location(&self.gl, "globalAlpha");
		let blend_mode_index_location = particle_shader_program.get_uniform_location(&self.gl, "blendModeIndex");
		let vertex_bytes = float_slice_to_bytes(&self.particle_vertex_data[..vertex_count * PARTICLE_FLOATS_PER_VERTEX]);
		self.gl.set_device_vertex_input(self.particle_vertex_array);
		if let Some(particle_vertex_buffer) = self.particle_vertex_buffer {
			self.gl.write_device_buffer(particle_vertex_buffer, 0, vertex_bytes, true);
		}
		unsafe {
			self.gl.uniform_matrix_3_f32_slice(projection_matrix_location.as_ref(), false, &self.projection_matrix_array);
			self.gl.uniform_matrix_3_f32_slice(model_matrix_location.as_ref(), false, &self.model_matrix_array);
			self.gl.uniform_1_f64(global_alpha_location.as_ref(), self.global_alpha);
			if is_shader_blend_draw {
				self.gl.uniform_1_i32(blend_mode_index_location.as_ref(), shader_blend_mode_index);
			}
		}
		if is_shader_blend_draw {
			self.apply_shader_blend_composite_function(true);
			self.draw_colored_quad_groups(vertex_count, texture);
			self.apply_shader_blend_composite_function(false);
		}
		else {
			self.bind_main_texture(texture);
			self.apply_color_mask();
			unsafe {
				crate::core::glstatecache::draw_arrays(&self.gl, glow::TRIANGLES, 0, vertex_count as i32);
			}
			self.draw_call_count += 1;
			self.draw_vertex_count += vertex_count as u32;
		}

		// 기본 버텍스 어레이로 복귀. (프로그램은 다음에 낱장으로 그릴 때 건다)
		self.gl.set_device_vertex_input(Some(self.vertex_array));
		self.release_clip_scissor();
	}

	//==============================================================================
	/// 올려 둔 파티클 쿼드를 셰이더 섞기로 그리기. (draw_colored_quads 가 섞기 프로그램을 쓰게 한 뒤 부른다, 원본 drawColoredQuadGroups)
	/// - Canvas2D 처럼 쿼드마다 앞 쿼드가 그린 위에 섞이도록, 서로 겹치지 않는 쿼드를 앞에서부터 모아 그 영역을 한 번 떠 와 함께 그린다.
	///   모은 쿼드와 겹치는 쿼드가 나오거나 SHADER_BLEND_PARTICLE_GROUP_CAPACITY 개가 차면 거기서 끊는다. (모두 겹치면 쿼드 하나에 복사 한 번, 드로우 콜 한 번)
	//==============================================================================
	fn draw_colored_quad_groups(&mut self, vertex_count: usize, texture: GlTexture) {
		self.break_geometry_record();
		let framebuffer = read_framebuffer_binding(&self.gl);
		let quad_float_count = 6 * PARTICLE_FLOATS_PER_VERTEX;
		let quad_count = vertex_count / 6;
		let mut group_rect_list = std::mem::take(&mut self.particle_group_rect_list);
		group_rect_list.clear();
		let mut group_rect: Option<BackdropRect> = None;
		let mut group_start_quad_index = 0;
		for quad_index in 0..quad_count {
			let quad_values = &self.particle_vertex_data[quad_index * quad_float_count..(quad_index + 1) * quad_float_count];
			let quad_rect = match measure_backdrop_rect(quad_values, PARTICLE_FLOATS_PER_VERTEX, self.transform_matrix, self.applied_viewport_width, self.applied_viewport_height) {
				Some(quad_rect) => {
					quad_rect
				}
				None => {
					continue;
				}
			};
			let is_overlapped = group_rect_list.len() >= SHADER_BLEND_PARTICLE_GROUP_CAPACITY || group_rect_list.iter().any(|rect| rect.is_overlapping(&quad_rect));
			if is_overlapped {
				self.draw_colored_quad_group(framebuffer, group_rect, group_start_quad_index, quad_index, texture);
				group_start_quad_index = quad_index;
				group_rect_list.clear();
				group_rect = None;
			}

			// 영역을 모은다. (모은 영역 전체의 경계 상자를 떠 온다)
			group_rect_list.push(quad_rect);
			group_rect = match group_rect {
				Some(group_rect) => {
					Some(group_rect.union(&quad_rect))
				}
				None => {
					Some(quad_rect)
				}
			};
		}
		self.draw_colored_quad_group(framebuffer, group_rect, group_start_quad_index, quad_count, texture);
		self.particle_group_rect_list = group_rect_list;
	}

	//==============================================================================
	/// 모은 파티클 쿼드 한 묶음 그리기. (모은 영역이 없으면 그리지 않는다)
	//==============================================================================
	fn draw_colored_quad_group(&mut self, framebuffer: Option<GlFramebuffer>, group_rect: Option<BackdropRect>, start_quad_index: usize, end_quad_index: usize, texture: GlTexture) {
		let group_rect = match group_rect {
			Some(group_rect) => {
				group_rect
			}
			None => {
				return;
			}
		};
		if let Err(error) = self.copy_backdrop(framebuffer, group_rect) {
			eprintln!("Graphic: backdrop copy failed: {}", error);
			return;
		}

		// 떠 올 칸을 처음 만들 때 유닛 0 을 쓰므로 그림은 떠 온 뒤에 바인드한다.
		self.bind_main_texture(texture);
		let group_vertex_count = (end_quad_index - start_quad_index) * 6;
		self.apply_color_mask();
		unsafe {
			crate::core::glstatecache::draw_arrays(&self.gl, glow::TRIANGLES, (start_quad_index * 6) as i32, group_vertex_count as i32);
		}
		self.draw_call_count += 1;
		self.draw_vertex_count += group_vertex_count as u32;
	}

	//==============================================================================
	/// 부드러운 원 텍스처 반환. (가장자리가 잦아드는 64x64 원, 파티클 기본 스프라이트. 지연 생성)
	/// - GL 텍스처를 만들지 못하면 패닉한다.
	///
	/// # 돌려줌
	/// 64 x 64 픽셀 텍스처. (반지름 0.7 까지 꽉 차고 0.7 에서 1 까지 smoothstep 으로 사라지는 흰 원, 프리멀티플라이드)
	//==============================================================================
	pub fn get_soft_disc_texture(&mut self) -> GlTexture {
		if let Some(soft_disc_texture) = self.soft_disc_texture {
			return soft_disc_texture;
		}
		let mut pixels = vec![0u8; SOFT_DISC_TEXTURE_SIZE * SOFT_DISC_TEXTURE_SIZE * 4];
		let half_size = SOFT_DISC_TEXTURE_SIZE as f64 * 0.5;
		for pixel_y in 0..SOFT_DISC_TEXTURE_SIZE {
			for pixel_x in 0..SOFT_DISC_TEXTURE_SIZE {
				let delta_x = (pixel_x as f64 + 0.5 - half_size) / half_size;
				let delta_y = (pixel_y as f64 + 0.5 - half_size) / half_size;
				let distance = (delta_x * delta_x + delta_y * delta_y).sqrt();

				// 중심은 꽉 차고 가장자리에서 부드럽게 사라진다.
				let mut alpha_ratio = math::clamp01(1.0 - (distance - 0.7) / 0.3);
				alpha_ratio = alpha_ratio * alpha_ratio * (3.0 - 2.0 * alpha_ratio);
				let alpha = (alpha_ratio * 255.0).round() as u8;
				let pixel_index = (pixel_y * SOFT_DISC_TEXTURE_SIZE + pixel_x) * 4;
				pixels[pixel_index] = alpha;
				pixels[pixel_index + 1] = alpha;
				pixels[pixel_index + 2] = alpha;
				pixels[pixel_index + 3] = alpha;
			}
		}
		let soft_disc_texture = self.gl.create_device_texture(&TextureDescriptor {
			initial_data: Some(TextureData { format: TextureFormat::Rgba8Unorm, image_list: &[&pixels] }),
			..TextureDescriptor::new_plane("GraphicSoftDisc", TextureFormat::Rgba8Unorm, [SOFT_DISC_TEXTURE_SIZE as u32; 2], SamplerDescriptor::new(true, MipmapFilter::None, WrapMode::ClampToEdge))
		}).expect("soft disc texture");
		self.soft_disc_texture = Some(soft_disc_texture);
		soft_disc_texture
	}

	//==============================================================================
	/// 그림을 GPU 에 미리 올리기. (원본 prepareImage, 처음 그리는 프레임에 올리기가 몰리지 않게 씬을 불러오는 동안 부른다)
	/// - 지금 이미지 스무딩과 밉맵 설정으로 올린다. (그릴 때 설정이 다르면 그때 거르기만 바꾼다)
	/// - 이미 올린 그림이면 아무것도 하지 않는다. 크기가 0 인 그림은 올리지 않는다.
	/// - 코드로 지은 그림(Image::create_from_pixels 같은 것)처럼 ImageAsset 으로 읽지 않은 그림을 씬의 load 에서 올려 둘 때 쓴다.
	///
	/// # 인자
	/// - `image`: 올릴 그림.
	///
	/// # 돌려줌
	/// 텍스처가 있으면 true. (크기가 0 이거나 GL 텍스처를 만들지 못하면 false)
	///
	/// # 예제
	/// 씬을 불러오는 동안 코드로 지은 그림을 올려 두기
	/// ```rust,no_run
	/// use std::rc::Rc;
	/// use vanilla::{Engine, Image};
	///
	/// fn load(engine: &Engine) -> Rc<Image> {
	/// 	let dot_image = Image::create_from_pixels(32, 32, [255u8, 102, 0, 255].repeat(32 * 32));
	/// 	if let Some(mut graphic) = engine.get_graphic_mut() {
	/// 		let is_prepared = graphic.prepare_image(&dot_image);
	/// 		println!("{}", is_prepared);
	/// 	}
	/// 	dot_image
	/// }
	/// ```
	//==============================================================================
	pub fn prepare_image(&mut self, image: &Rc<Image>) -> bool {
		if image.get_width() == 0 || image.get_height() == 0 {
			return false;
		}
		// 텍스처를 묶기 전에 쌓아 둔 묶음을 먼저 그린다.
		self.flush_batch();
		if self.is_dynamic_atlas_drawable(image) && self.read_dynamic_atlas_entry(image).is_some() {
			return true;
		}
		self.get_image_texture(image).is_some()
	}

	//==============================================================================
	/// 읽었지만 아직 올리지 않은 그림 올리기. (원본 prepareLoadedImages, ImageAsset 과 AssetLoader 가 읽어 푼 그림, 푼 차례로)
	/// - 엔진이 씬의 맡긴 애셋이 다 읽힌 뒤(로딩 화면 동안) 프레임마다 나눠 부른다. 씬이 따로 부를 일은 없다.
	/// - 시간 한도를 주면 그 시간을 넘긴 뒤에는 멈추고 남은 수를 돌려준다. (한 번에 적어도 하나는 올린다, 유니티의 asyncUploadTimeSlice 와 같다)
	/// - 제 것(이 Graphic 을 든 엔진으로 읽은 그림)만 올린다. 주인을 모르는 그림은 Graphic 이 하나뿐일 때만 올린다. (원본과 같음)
	///
	/// # 인자
	/// - `time_limit_milliseconds`: 이번에 쓸 시간 한도. (밀리초, f64::INFINITY 면 모두)
	///
	/// # 돌려줌
	/// 아직 올리지 않고 남은 그림 수. (0 이면 다 올렸다)
	///
	/// # 예제
	/// 그림을 읽은 뒤 바로 올리기
	/// ```rust,no_run
	/// use vanilla::{Engine, ImageAsset};
	///
	/// async fn load(engine: &Engine, image_asset: &mut ImageAsset) {
	/// 	let _ = image_asset.load(engine, "examples/assets/spritesheet.png").await;
	/// 	if let Some(mut graphic) = engine.get_graphic_mut() {
	/// 		let remaining_count = graphic.prepare_loaded_images(f64::INFINITY);
	/// 		println!("{}", remaining_count);
	/// 	}
	/// }
	/// ```
	//==============================================================================
	pub fn prepare_loaded_images(&mut self, time_limit_milliseconds: f64) -> usize {
		let pending_image_list = crate::core::decodedimagestore::get_pending_image_list(self.read_image_owner());
		let start_instant = web_time::Instant::now();
		let mut image_index = 0;
		while image_index < pending_image_list.len() {
			let image = &pending_image_list[image_index];
			image_index += 1;
			// 올렸거나 크기가 0 이라 올리지 못하는 그림은 맡긴 것에서 뺀다. (GL 텍스처를 만들지 못한 그림은 그릴 때 다시 본다)
			self.prepare_image(image);
			crate::core::decodedimagestore::release(image);
			if start_instant.elapsed().as_secs_f64() * 1000.0 >= time_limit_milliseconds {
				break;
			}
		}
		pending_image_list.len() - image_index
	}

	//==============================================================================
	/// 읽은 그림의 주인 번호. (이 Graphic 의 GL 컨텍스트, ImageAsset::load 가 손잡이에 건다)
	//==============================================================================
	pub(crate) fn read_image_owner(&self) -> usize {
		crate::core::decodedimagestore::read_owner(&self.gl)
	}

	//==============================================================================
	/// 이미지의 텍스처 반환. (파티클처럼 직접 쿼드를 쓰는 곳에서)
	///
	/// # 인자
	/// - `image`: 텍스처를 받을 이미지. (처음이면 올리고 CPU 픽셀을 놓는다)
	///
	/// # 돌려줌
	/// 지금 스무딩과 밉맵 설정을 건 텍스처. GL 텍스처를 만들지 못하면 None. (렌더 타깃 그림이면 타깃의 지금 텍스처이고 아래 줄이 0 행이다, Image::is_render_target_image 로 가려 V 를 뒤집는다)
	//==============================================================================
	pub fn get_image_texture(&mut self, image: &Rc<Image>) -> Option<GlTexture> {
		let is_image_smoothing_enabled = self.is_image_smoothing_enabled();
		let is_image_mipmap_enabled = self.is_image_mipmap_enabled();
		if let Some(texture) = self.image_texture_cache.find_texture(image, is_image_smoothing_enabled, is_image_mipmap_enabled) {
			return Some(texture);
		}

		// 새로 올리거나 필터를 다시 걸면 텍스처 바인드가 바뀐다. (상태 캐시를 거쳐 묶으므로 따로 잊지 않는다)
		self.image_texture_cache.get_texture(&self.gl, image, is_image_smoothing_enabled, is_image_mipmap_enabled)
	}

	//==============================================================================
	/// GPU 에 올리며 놓은 이미지의 CPU 픽셀을 텍스처에서 다시 읽어 되돌린다. (ShadowImage 굽기처럼 픽셀을 다시 읽어야 할 때)
	/// - 픽셀이 남아 있으면 그대로 true. 올린 텍스처가 없으면(컨텍스트를 잃었다 되살린 뒤) 그림이 기억한 곳에서 다시 얻고, 그것도 없거나 읽지 못하면 false.
	/// - 텍스처를 프레임버퍼에 붙여 읽고, 그 전에 걸려 있던 프레임버퍼로 되돌린다. (올린 그대로의 프리멀티플라이드 RGBA 가 나온다)
	//==============================================================================
	pub(crate) fn restore_image_pixels(&mut self, image: &Rc<Image>) -> bool {
		if image.has_pixels() {
			return true;
		}
		let texture = match self.image_texture_cache.find_uploaded_texture(image) {
			Some(texture) => {
				texture
			}
			None => {
				return image.reload_pixels();
			}
		};
		self.flush_batch();
		match crate::core::imagetexturecache::read_texture_pixels(&self.gl, texture, image.get_width(), image.get_height()) {
			Some(pixels) => {
				image.restore_pixels(pixels);
				true
			}
			None => {
				false
			}
		}
	}

	//==============================================================================
	/// 선 출력.
	/// - set_stroke_color()
	///
	/// # 인자
	/// - `positions`: 이을 점들. (2 개 미만이면 그리지 않는다)
	/// - `size`: 선 두께. (픽셀)
	//==============================================================================
	pub fn draw_line(&mut self, positions: &[Vector2], size: f64) {
		self.draw_polyline(positions, size, false);
	}

	//==============================================================================
	/// 닫힌 선 출력. (마지막 점과 첫 점을 잇는 루프)
	/// - set_stroke_color()
	///
	/// # 인자
	/// - `positions`: 이을 점들. (2 개 미만이면 그리지 않는다)
	/// - `size`: 선 두께. (픽셀)
	//==============================================================================
	pub fn draw_line_loop(&mut self, positions: &[Vector2], size: f64) {
		self.draw_polyline(positions, size, true);
	}

	//==============================================================================
	/// 폴리라인 출력. (세그먼트별 두께 확장 쿼드)
	/// - 꺾인 곳은 Canvas2D 의 lineJoin miter 처럼 잇고(miterLimit 10 을 넘으면 깎아 잇는다), 이웃한 두 쿼드가 꼭짓점을 나눠 가져 틈도 겹침도 없다. (비치는 색의 이음매가 짙어지지 않는다, PolylineStroke)
	///   굵기에 견줘 선분이 짧은 채 거의 되돌아가는 곳과, 이웃하지 않은 선분이 가로지르는 곳은 겹친다.
	/// - 정점 버퍼가 차면 쌓인 것을 그리고 비운 뒤 이어 적는다. (점이 많아도 선분을 버리지 않는다)
	///
	/// # 인자
	/// - `positions`: 이을 점들. (2 개 미만이면 그리지 않는다)
	/// - `size`: 선 두께. (픽셀)
	/// - `is_closed`: true 면 마지막 점과 첫 점도 잇는다.
	//==============================================================================
	pub fn draw_polyline(&mut self, positions: &[Vector2], size: f64, is_closed: bool) {
		if positions.len() < 2 {
			return;
		}

		let segment_count = self.polyline_stroke.build(&compact_polyline_positions(positions, is_closed), size / 2.0, is_closed);
		let stroke_color = self.get_stroke_color();
		let white_texture = self.get_white_texture();
		let mut segment_index = 0;
		while segment_index < segment_count {
			let (vertex_count, next_segment_index) = self.polyline_stroke.write_vertices(&mut self.vertex_data, segment_index);
			self.draw_vertices(vertex_count, white_texture, stroke_color);
			segment_index = next_segment_index;
		}
	}

	//==============================================================================
	/// 사각형 출력.
	/// - set_fill_color()
	///
	/// # 인자
	/// - `rect`: 칠할 사각형. (지금 변환 전의 좌표, 픽셀)
	//==============================================================================
	pub fn draw_rect(&mut self, rect: Rect) {
		let left_x = rect.position.x;
		let top_y = rect.position.y;
		let right_x = left_x + rect.size.x;
		let bottom_y = top_y + rect.size.y;
		let vertex_count_offset = self.write_quad(0, left_x, top_y, right_x, bottom_y, 0.5, 0.5, 0.5, 0.5);
		let fill_color = self.get_fill_color();
		let white_texture = self.get_white_texture();
		self.draw_vertices(vertex_count_offset / FLOATS_PER_VERTEX, white_texture, fill_color);
	}

	//==============================================================================
	/// 사각형 외곽선 출력. (Canvas2D strokeRect 대응, 선 중심이 경계선 위)
	/// - set_stroke_color()
	///
	/// # 인자
	/// - `rect`: 외곽선을 그을 사각형. (픽셀)
	/// - `line_width`: 선 두께. (픽셀, 경계선 양쪽으로 절반씩)
	//==============================================================================
	pub fn draw_stroke_rect(&mut self, rect: Rect, line_width: f64) {
		let left_x = rect.position.x;
		let top_y = rect.position.y;
		let right_x = left_x + rect.size.x;
		let bottom_y = top_y + rect.size.y;
		let positions = [
			Vector2::create(left_x, top_y),
			Vector2::create(right_x, top_y),
			Vector2::create(right_x, bottom_y),
			Vector2::create(left_x, bottom_y),
		];
		self.draw_line_loop(&positions, line_width);
	}

	//==============================================================================
	/// 라운드 사각형 경로 좌표 목록 생성. (시계 방향, 볼록 다각형)
	///
	/// # 인자
	/// - `rect`: 사각형. (픽셀)
	/// - `round_size`: 모서리 반지름. (가로세로 가운데 짧은 쪽의 절반을 넘으면 그 값으로 줄인다)
	///
	/// # 돌려줌
	/// 모서리마다 9 개씩 36 개의 점. (우상, 우하, 좌하, 좌상 모서리 차례)
	//==============================================================================
	pub fn build_round_rect_positions(&self, rect: Rect, round_size: f64) -> [Vector2; ROUND_RECT_POSITION_COUNT] {
		let mut positions = [Vector2::create(0.0, 0.0); ROUND_RECT_POSITION_COUNT];
		self.write_round_rect_positions(rect, round_size, Some(CORNER_SEGMENT_COUNT), &mut positions);
		positions
	}

	//==============================================================================
	/// 라운드 사각형 경로 좌표를 칸에 적는다. (시계 방향, 볼록 다각형, 원본 writeRoundRectPositionData)
	/// - 분할 수가 처음 값(8)이면 점마다의 cos / sin 은 처음에 구해 둔 표를 쓴다. 힙을 잡지 않게 부르는 쪽이 스택 배열을 준다.
	///
	/// # 인자
	/// - `rect`: 사각형. (픽셀)
	/// - `round_size`: 모서리 반지름. (짧은 변의 반을 넘으면 반으로 자른다)
	/// - `corner_segment_count`: 코너마다의 분할 수. (None 이면 화면에서의 반지름을 따른다, read_corner_segment_count)
	/// - `positions`: 적을 칸. (4 x (분할 수 + 1) 개 이상)
	///
	/// # 돌려줌
	/// 적은 점 수.
	//==============================================================================
	fn write_round_rect_positions(&self, rect: Rect, round_size: f64, corner_segment_count: Option<usize>, positions: &mut [Vector2]) -> usize {
		let left_x = rect.position.x;
		let top_y = rect.position.y;
		let right_x = left_x + rect.size.x;
		let bottom_y = top_y + rect.size.y;
		let clamped_round_size = round_size.min(rect.size.x.abs().min(rect.size.y.abs()) / 2.0);

		let corner_segment_count = corner_segment_count.unwrap_or_else(|| {
			read_corner_segment_count(clamped_round_size * self.transform_matrix.get_maximum_scale())
		});

		// 코너 중심 4개. (우상 → 우하 → 좌하 → 좌상)
		let corner_centers: [(f64, f64); 4] = [
			(right_x - clamped_round_size, top_y + clamped_round_size),
			(right_x - clamped_round_size, bottom_y - clamped_round_size),
			(left_x + clamped_round_size, bottom_y - clamped_round_size),
			(left_x + clamped_round_size, top_y + clamped_round_size),
		];

		let start_radian_list: [f64; 4] = [-math::PI / 2.0, 0.0, math::PI / 2.0, math::PI];
		for (corner_index, (corner_center_x, corner_center_y)) in corner_centers.into_iter().enumerate() {
			for segment_index in 0..=corner_segment_count {
				let position_index = corner_index * (corner_segment_count + 1) + segment_index;
				let (cosine, sine) = if corner_segment_count == CORNER_SEGMENT_COUNT {
					self.round_rect_unit_table[position_index]
				}
				else {
					let radian = start_radian_list[corner_index] + (math::PI / 2.0) * (segment_index as f64 / corner_segment_count as f64);
					(crate::base::trigonometry::cos(radian), crate::base::trigonometry::sin(radian))
				};
				positions[position_index] = Vector2::create(corner_center_x + cosine * clamped_round_size, corner_center_y + sine * clamped_round_size);
			}
		}
		4 * (corner_segment_count + 1)
	}

	//==============================================================================
	/// 볼록 다각형 채움 출력. (첫 점 기준 팬 분할)
	/// - 정점 버퍼가 차면 쌓인 삼각형을 그리고 비운 뒤 이어 적는다. (점이 많아도 삼각형을 버리지 않는다)
	///
	/// # 인자
	/// - `positions`: 볼록 다각형의 꼭짓점. (3 개 미만이면 그리지 않는다)
	/// - `color`: 칠할 색. (채우기 색은 쓰지 않는다)
	//==============================================================================
	pub fn draw_convex_polygon(&mut self, positions: &[Vector2], color: Color) {
		if positions.len() < 3 {
			return;
		}

		let white_texture = self.get_white_texture();
		let mut offset = 0;
		let mut vertex_count = 0;
		let first_position = positions[0];
		for position_index in 1..positions.len() - 1 {
			if (vertex_count + 3) * FLOATS_PER_VERTEX > self.vertex_data.len() {
				self.draw_vertices(vertex_count, white_texture, color);
				offset = 0;
				vertex_count = 0;
			}
			let second_position = positions[position_index];
			let third_position = positions[position_index + 1];
			let triangle_values: [f32; 12] = [
				first_position.x as f32, first_position.y as f32, 0.5, 0.5,
				second_position.x as f32, second_position.y as f32, 0.5, 0.5,
				third_position.x as f32, third_position.y as f32, 0.5, 0.5,
			];
			self.vertex_data[offset..offset + 12].copy_from_slice(&triangle_values);
			offset += 12;
			vertex_count += 3;
		}

		self.draw_vertices(vertex_count, white_texture, color);
	}

	//==============================================================================
	/// 라운드 사각형 출력.
	/// - set_fill_color()
	///
	/// # 인자
	/// - `rect`: 칠할 사각형. (픽셀)
	/// - `round_size`: 모서리 반지름. (0 이하면 draw_rect 와 같다)
	//==============================================================================
	pub fn draw_round_rect(&mut self, rect: Rect, round_size: f64) {
		if round_size > 0.0 {
			let mut positions = [Vector2::create(0.0, 0.0); ROUND_RECT_MAXIMUM_POSITION_COUNT];
			let position_count = self.write_round_rect_positions(rect, round_size, None, &mut positions);
			let fill_color = self.get_fill_color();
			self.draw_convex_polygon(&positions[..position_count], fill_color);
		}
		else {
			self.draw_rect(rect);
		}
	}

	//==============================================================================
	/// 선형 그러데이션으로 라운드 사각형 출력. (CSS linear-gradient, Canvas2D createLinearGradient 와 같은 색, 원본 drawRoundRectWithLinearGradient)
	/// - 그러데이션 선은 사각형 가운데를 지나 각도 쪽으로 놓이고, 길이는 네 귀퉁이가 자리 0 과 1 에 닿는 길이다. (CSS 와 같다)
	/// - 판(draw_round_rect 와 같은 점의 볼록 다각형)을 색 멈춤 자리의 선으로 잘라 띠마다 첫 점 기준 팬으로 나누고, 꼭짓점에 그 자리의 색을 싣는다.
	///   띠 안에서 색은 자리의 일차 함수라 꼭짓점 색 보간이 화소마다 셈한 색과 같다. (멈춤 사이를 더 나누지 않는다, 멈춤이 0 과 1 의 둘이면 자르지 않는다)
	/// - 정점 색 쿼드(draw_colored_quads)로 그려 묶음에 이어 쌓인다. 채우기 색은 쓰지도 바꾸지도 않는다.
	/// - 각도의 사인, 코사인은 원본이 도는 크롬의 Math.sin, cos 와 같은 비트를 내는 셈을 쓴다. (정점이 원본과 같은 f32 가 된다)
	///
	/// # 인자
	/// - `rect`: 칠할 사각형. (픽셀)
	/// - `round_size`: 모서리 반지름. (0 이하면 각진 사각형, 짧은 변의 반을 넘으면 반으로 자른다)
	/// - `linear_gradient`: 칠할 그러데이션. (색 멈춤이 없거나 그러데이션 선의 길이가 0 이면 그리지 않는다)
	///
	/// # 예제
	/// 위에서 아래로 두 색인 둥근 판
	/// ```rust,no_run
	/// use vanilla::{Graphic, LinearGradient, Rect};
	///
	/// fn draw(graphic: &mut Graphic) {
	/// 	let linear_gradient = LinearGradient::create("#3366ff", "#99ccff", 180.0);
	/// 	graphic.draw_round_rect_with_linear_gradient(Rect::create(220.0, 120.0, 200.0, 120.0), 16.0, &linear_gradient);
	/// }
	/// ```
	//==============================================================================
	pub fn draw_round_rect_with_linear_gradient(&mut self, rect: Rect, round_size: f64, linear_gradient: &LinearGradient) {
		let color_stop_count = linear_gradient.get_color_stop_count();
		if color_stop_count == 0 {
			return;
		}

		// 그러데이션 선의 쪽. (CSS 각도, 직각은 셈의 오차 없는 값)
		let width = rect.size.x;
		let height = rect.size.y;
		let angle = linear_gradient.get_angle();
		let normalized_angle = ((angle % 360.0) + 360.0) % 360.0;
		let mut direction_x = 0.0;
		let mut direction_y = 0.0;
		if normalized_angle == 0.0 {
			direction_y = -1.0;
		}
		else if normalized_angle == 90.0 {
			direction_x = 1.0;
		}
		else if normalized_angle == 180.0 {
			direction_y = 1.0;
		}
		else if normalized_angle == 270.0 {
			direction_x = -1.0;
		}
		else {
			let radian = normalized_angle * math::PI / 180.0;
			direction_x = crate::base::trigonometry::sin(radian);
			direction_y = -crate::base::trigonometry::cos(radian);
		}
		let gradient_length = (width * direction_x).abs() + (height * direction_y).abs();
		if !(gradient_length > 0.0) {
			return;
		}
		let center_x = rect.position.x + width * 0.5;
		let center_y = rect.position.y + height * 0.5;

		// 판의 점과 점마다의 그러데이션 자리. (둥근 사각형은 draw_round_rect 와 같은 점, 아니면 네 귀퉁이)
		let mut source_data = [0.0; GRADIENT_POLYGON_CAPACITY * 3];
		let mut source_count = 0;
		if round_size > 0.0 {
			let mut positions = [Vector2::create(0.0, 0.0); ROUND_RECT_MAXIMUM_POSITION_COUNT];
			source_count = self.write_round_rect_positions(rect, round_size, None, &mut positions);
			for (position_index, position) in positions[..source_count].iter().enumerate() {
				source_data[position_index * 3] = position.x;
				source_data[position_index * 3 + 1] = position.y;
			}
		}
		else {
			let left_x = rect.position.x;
			let top_y = rect.position.y;
			let right_x = left_x + width;
			let bottom_y = top_y + height;
			let corner_list = [(left_x, top_y), (right_x, top_y), (right_x, bottom_y), (left_x, bottom_y)];
			for (corner_x, corner_y) in corner_list {
				source_data[source_count * 3] = corner_x;
				source_data[source_count * 3 + 1] = corner_y;
				source_count += 1;
			}
		}
		let mut minimum_offset = f64::INFINITY;
		let mut maximum_offset = f64::NEG_INFINITY;
		for point_index in 0..source_count {
			let point_x = source_data[point_index * 3];
			let point_y = source_data[point_index * 3 + 1];
			let offset = ((point_x - center_x) * direction_x + (point_y - center_y) * direction_y) / gradient_length + 0.5;
			source_data[point_index * 3 + 2] = offset;
			minimum_offset = minimum_offset.min(offset);
			maximum_offset = maximum_offset.max(offset);
		}

		// 띠마다 판을 잘라 팬으로 적는다. (첫 띠는 첫 멈춤 앞, 끝 띠는 끝 멈춤 뒤라 한 색, 그 사이 띠는 두 멈춤 사이를 곧게 섞는다)
		let white_texture = self.get_white_texture();
		self.get_particle_vertex_data(GRADIENT_VERTEX_CHUNK * PARTICLE_FLOATS_PER_VERTEX);
		let mut vertex_count = 0;
		for band_index in 0..=color_stop_count {
			let is_first_band = band_index == 0;
			let is_last_band = band_index == color_stop_count;
			let lower_offset = if is_first_band {
				f64::NEG_INFINITY
			}
			else {
				linear_gradient.get_color_stop_offset(band_index - 1)
			};
			let upper_offset = if is_last_band {
				f64::INFINITY
			}
			else {
				linear_gradient.get_color_stop_offset(band_index)
			};
			// 판과 겹치지 않거나 너비가 없는 띠는 건너뛴다.
			if upper_offset <= lower_offset || upper_offset <= minimum_offset + GRADIENT_OFFSET_EPSILON || lower_offset >= maximum_offset - GRADIENT_OFFSET_EPSILON {
				continue;
			}
			let mut band_data = source_data;
			let mut band_count = source_count;
			if lower_offset > minimum_offset + GRADIENT_OFFSET_EPSILON {
				let mut lower_data = [0.0; GRADIENT_POLYGON_CAPACITY * 3];
				band_count = clip_gradient_polygon(&band_data, band_count, &mut lower_data, lower_offset, true);
				band_data = lower_data;
			}
			if upper_offset < maximum_offset - GRADIENT_OFFSET_EPSILON {
				let mut upper_data = [0.0; GRADIENT_POLYGON_CAPACITY * 3];
				band_count = clip_gradient_polygon(&band_data, band_count, &mut upper_data, upper_offset, false);
				band_data = upper_data;
			}
			if band_count < 3 {
				continue;
			}

			// 띠 양 끝의 색.
			let lower_color = linear_gradient.get_color_stop_color(if is_first_band {
				0
			}
			else {
				band_index - 1
			});
			let upper_color = linear_gradient.get_color_stop_color(if is_last_band {
				color_stop_count - 1
			}
			else {
				band_index
			});
			let is_single_color = is_first_band || is_last_band;
			let band_length = upper_offset - lower_offset;

			// 정점 칸이 모자라면 적은 것을 먼저 그린다. (넓이 0 의 삼각형 하나를 붙일 자리를 남긴다)
			let band_vertex_count = (band_count - 2) * 3;
			if vertex_count + band_vertex_count + 3 > GRADIENT_VERTEX_CHUNK {
				self.draw_gradient_vertices(vertex_count, white_texture);
				vertex_count = 0;
			}
			for triangle_index in 1..band_count - 1 {
				for corner_index in 0..3 {
					let mut point_index = 0;
					if corner_index > 0 {
						point_index = triangle_index + corner_index - 1;
					}
					let mut ratio = 0.0;
					if !is_single_color {
						ratio = (band_data[point_index * 3 + 2] - lower_offset) / band_length;
						ratio = ratio.max(0.0).min(1.0);
					}
					let target_offset = vertex_count * PARTICLE_FLOATS_PER_VERTEX;
					let vertex_values: [f32; PARTICLE_FLOATS_PER_VERTEX] = [
						band_data[point_index * 3] as f32,
						band_data[point_index * 3 + 1] as f32,
						0.5,
						0.5,
						(lower_color.red * (1.0 - ratio) + upper_color.red * ratio) as f32,
						(lower_color.green * (1.0 - ratio) + upper_color.green * ratio) as f32,
						(lower_color.blue * (1.0 - ratio) + upper_color.blue * ratio) as f32,
						(lower_color.alpha * (1.0 - ratio) + upper_color.alpha * ratio) as f32,
					];
					self.particle_vertex_data[target_offset..target_offset + PARTICLE_FLOATS_PER_VERTEX].copy_from_slice(&vertex_values);
					vertex_count += 1;
				}
			}
		}
		self.draw_gradient_vertices(vertex_count, white_texture);
	}

	//==============================================================================
	/// 적어 둔 그러데이션 정점 그리기. (정점 수를 쿼드 단위인 6 의 배수로 채워 draw_colored_quads 로 넘긴다, 원본 drawGradientVertices)
	/// - 삼각형 하나가 남으면 마지막 점을 세 번 적은 넓이 0 의 삼각형을 붙인다. (셰이더 섞기 모드는 6 개씩 묶어 아래를 떠 온다)
	//==============================================================================
	fn draw_gradient_vertices(&mut self, vertex_count: usize, white_texture: GlTexture) {
		if vertex_count == 0 {
			return;
		}
		let mut padded_vertex_count = vertex_count;
		if padded_vertex_count % 6 != 0 {
			let last_offset = (vertex_count - 1) * PARTICLE_FLOATS_PER_VERTEX;
			for _ in 0..3 {
				let target_offset = padded_vertex_count * PARTICLE_FLOATS_PER_VERTEX;
				self.particle_vertex_data.copy_within(last_offset..last_offset + PARTICLE_FLOATS_PER_VERTEX, target_offset);
				padded_vertex_count += 1;
			}
		}
		self.draw_colored_quads(padded_vertex_count, white_texture);
	}

	//==============================================================================
	/// 라운드 사각형 외곽선 출력.
	/// - set_stroke_color()
	///
	/// # 인자
	/// - `rect`: 외곽선을 그을 사각형. (픽셀)
	/// - `round_size`: 모서리 반지름. (0 이하면 draw_stroke_rect 와 같다)
	/// - `line_width`: 선 두께. (픽셀)
	//==============================================================================
	pub fn draw_stroke_round_rect(&mut self, rect: Rect, round_size: f64, line_width: f64) {
		if round_size > 0.0 {
			let mut positions = [Vector2::create(0.0, 0.0); ROUND_RECT_MAXIMUM_POSITION_COUNT];
			let position_count = self.write_round_rect_positions(rect, round_size, None, &mut positions);
			self.draw_line_loop(&positions[..position_count], line_width);
		}
		else {
			self.draw_stroke_rect(rect, line_width);
		}
	}

	//==============================================================================
	/// 원 둘레 좌표 목록. (화면상 크기에 비례한 분할 수, 16 ~ 64)
	//==============================================================================
	fn build_circle_positions(&self, center: Vector2, radius: f64) -> Vec<Vector2> {
		let maximum_scale = self.transform_matrix.get_maximum_scale();
		let segment_count = math::clamp((radius * maximum_scale * 0.5).ceil(), 16.0, 64.0) as usize;
		let mut positions = Vec::with_capacity(segment_count);
		for segment_index in 0..segment_count {
			let radian = (math::PI * 2.0) * (segment_index as f64 / segment_count as f64);
			let position_x = center.x + radian.cos() * radius;
			let position_y = center.y + radian.sin() * radius;
			positions.push(Vector2::create(position_x, position_y));
		}
		positions
	}

	//==============================================================================
	/// UI 뒤 흐림 켜기 설정. (원본 setBackdropBlurEnabled, 품질 설정, 끄면 draw_backdrop_blur 가 그리지 않고 BackdropBlur 는 대신 칠할 색을 칠한다)
	///
	/// # 인자
	/// - `is_backdrop_blur_enabled`: 그리면 참. (처음 참, 언리얼 Slate.ForceBackgroundBlurLowQualityOverride 의 반대)
	//==============================================================================
	pub fn set_backdrop_blur_enabled(&mut self, is_backdrop_blur_enabled: bool) {
		self.is_backdrop_blur_enabled_quality_following = false;
		self.is_backdrop_blur_enabled = is_backdrop_blur_enabled;
	}

	//==============================================================================
	/// UI 뒤 흐림 켜기 반환. (원본 isBackdropBlurEnabled)
	///
	/// # 돌려줌
	/// 그리면 참.
	//==============================================================================
	pub fn is_backdrop_blur_enabled(&self) -> bool {
		self.is_backdrop_blur_enabled
	}

	//==============================================================================
	/// UI 뒤 흐림의 해상도 배율 설정. (원본 setBackdropBlurResolutionScale, 품질 설정, 흐림을 셈할 칸을 화면 화소의 이 배율로 시작한다)
	/// - 큰 시그마는 배율과 관계없이 한 패스의 시그마가 4 텍셀 안에 들 때까지 반씩 줄인다. 배율은 작은 시그마까지 줄여 값을 아낄 때 쓴다. (1 보다 작으면 크롬과 화소가 달라진다)
	///
	/// # 인자
	/// - `resolution_scale`: 해상도 배율. (1 / 16 ~ 1 로 자른다, 유한한 수가 아니거나 0 이하면 무시한다, 처음 1)
	//==============================================================================
	pub fn set_backdrop_blur_resolution_scale(&mut self, resolution_scale: f64) {
		if !resolution_scale.is_finite() || resolution_scale <= 0.0 {
			return;
		}
		self.is_backdrop_blur_resolution_scale_quality_following = false;
		self.backdrop_blur_resolution_scale = resolution_scale.max(1.0 / 16.0).min(1.0);
	}

	//==============================================================================
	/// UI 뒤 흐림 품질 항목을 따를지 설정. (원본 setQualityFollowing, 유니티 카메라의 'Use settings from Render Pipeline Asset' 꼴)
	/// - 그래픽이 따르는 항목은 BackdropBlurEnabled 와 BackdropBlurResolutionScale 둘이다. 다른 항목은 무시한다.
	/// - set_backdrop_blur_enabled, set_backdrop_blur_resolution_scale 을 부르면 그 항목은 따르지 않고 준 값을 쓴다.
	/// - true 면 다음 프레임 머리에서 품질 설정의 지금 값을 다시 건다. false 면 지금 값을 그대로 둔다.
	///
	/// # 인자
	/// - `item`: 품질 항목. (QualityItem::BackdropBlurEnabled, QualityItem::BackdropBlurResolutionScale)
	/// - `is_following`: 따를지.
	///
	/// # 예제
	/// UI 뒤 흐림 켜기를 게임이 정했다가 다시 품질 단계에 맡기기
	/// ```rust
	/// use vanilla::{Engine, EngineConfiguration, QualityItem};
	///
	/// let engine = Engine::new(EngineConfiguration::new());
	/// let mut graphic = engine.get_graphic_mut();
	/// if let Some(graphic) = graphic.as_mut() {
	/// 	graphic.set_backdrop_blur_enabled(false);
	/// 	assert!(!graphic.is_quality_following(QualityItem::BackdropBlurEnabled));
	/// 	graphic.set_quality_following(QualityItem::BackdropBlurEnabled, true);
	/// 	assert!(graphic.is_quality_following(QualityItem::BackdropBlurEnabled));
	/// }
	/// ```
	//==============================================================================
	pub fn set_quality_following(&mut self, item: crate::core::qualitysettings::QualityItem, is_following: bool) {
		match item {
			crate::core::qualitysettings::QualityItem::BackdropBlurEnabled => {
				self.is_backdrop_blur_enabled_quality_following = is_following;
			}
			crate::core::qualitysettings::QualityItem::BackdropBlurResolutionScale => {
				self.is_backdrop_blur_resolution_scale_quality_following = is_following;
			}
			_ => {
				return;
			}
		}
		if is_following {
			self.applied_backdrop_blur_quality_change_serial = None;
		}
	}

	//==============================================================================
	/// UI 뒤 흐림 품질 항목을 따르는지 반환. (원본 isQualityFollowing)
	///
	/// # 인자
	/// - `item`: 품질 항목.
	///
	/// # 돌려줌
	/// 따르면 true. (그래픽이 따르지 않는 항목이면 false)
	//==============================================================================
	pub fn is_quality_following(&self, item: crate::core::qualitysettings::QualityItem) -> bool {
		match item {
			crate::core::qualitysettings::QualityItem::BackdropBlurEnabled => {
				self.is_backdrop_blur_enabled_quality_following
			}
			crate::core::qualitysettings::QualityItem::BackdropBlurResolutionScale => {
				self.is_backdrop_blur_resolution_scale_quality_following
			}
			_ => {
				false
			}
		}
	}

	//==============================================================================
	/// 품질 설정 따르기. (원본 followQualitySettings, 엔진이 프레임 머리에 부른다, 바뀜 차례 번호가 달라졌을 때만 따르는 항목을 건다)
	//==============================================================================
	pub(crate) fn follow_quality_settings(&mut self, quality_settings: &crate::core::qualitysettings::QualitySettings) {
		let change_serial = quality_settings.get_change_serial();
		if self.applied_backdrop_blur_quality_change_serial == Some(change_serial) {
			return;
		}
		self.applied_backdrop_blur_quality_change_serial = Some(change_serial);
		let quality_values = quality_settings.read_values();
		if self.is_backdrop_blur_enabled_quality_following {
			self.is_backdrop_blur_enabled = quality_values.backdrop_blur_enabled;
		}
		if self.is_backdrop_blur_resolution_scale_quality_following {
			self.backdrop_blur_resolution_scale = quality_values.backdrop_blur_resolution_scale;
		}
	}

	//==============================================================================
	/// UI 뒤 흐림의 해상도 배율 반환. (원본 getBackdropBlurResolutionScale)
	///
	/// # 돌려줌
	/// 해상도 배율.
	//==============================================================================
	pub fn get_backdrop_blur_resolution_scale(&self) -> f64 {
		self.backdrop_blur_resolution_scale
	}

	//==============================================================================
	/// UI 뒤 흐림 그리기. (원본 drawBackdropBlur, 사각형 아래의 지금 화면을 흐려 그 꼴로 깐다, CSS backdrop-filter: blur(), 언리얼 UMG Background Blur)
	/// - 사각형의 화면 경계 상자(화소 경계로 넓히고 화면으로 자른 것)를 지금 프레임버퍼에서 떠 오고, 그 밖은 경계에서 거울로 비춰 흐린다. (크롬과 같다)
	///   흐린 그림은 지금 변환, 전역 투명도, 섞기 모드, 자르기를 지켜 깐다. 각진 판은 사각형 두 삼각형으로 깐다.
	///   둥근 판은 흐린 칸에 둥근 네모의 해석적 덮임(화소 가운데에서 잰 부호 거리, 가장자리 1.5 화소에 걸쳐 부드럽게)을 곱한 영역 칸을 깐다.
	///   (삼각형과 멀티샘플로 내는 가장자리는 GPU 와 드라이버마다 표본 자리가 달라 두 엔진과 크롬이 어긋난다, 해석적 덮임은 같은 셈이면 같은 값이다)
	///   깔 때는 덮임이 0 보다 큰 화소만 화소 경계의 사각형으로 덮는다. (영역 줄마다 그 구간을 CPU 에서 같은 셈으로 찾고, 구간이 같은 줄은 하나로 잇는다)
	///   덮임 0 인 화소(둥근 꼴 밖의 영역 귀퉁이)는 그림이 덮은 자리가 아니라서 섞기 모드 다섯(SourceIn 같은, 덮은 자리만 바꾼다)에서도 그대로다.
	///   그 다섯 모드는 덮임을 원본 알파로 곱해서는 가장자리가 바탕을 지우므로, 떠 온 바탕과 그 모드로 섞은 값을 덮임 비율로 바탕과 이은 칸을 Copy 섞기로 깐다.
	///   (엔진 둥근 네모의 멀티샘플 가장자리, 스키아와 같은 뜻, 다른 모드는 덮임을 원본 알파로 곱한 것이 그와 같다)
	/// - 앞서 그린 것을 흐리고, 깐 그림은 묶음에 이어 쌓인다. 투명도 층(begin_opacity_layer) 안이면 그 층에 그린 것만 흐린다. (CSS 의 Backdrop Root 와 같다)
	///   묶어 둔 것은 영역에 닿을 때만 먼저 그린다. 닿지 않으면 남겨 두어, 겹치지 않는 판 여럿의 흐림 패스가 화면 그리기를 사이사이 끊지 않는다.
	/// - 시그마는 지금 변환의 축 배율을 곱해 화소로 바꾼다. (돌린 사각형은 경계 상자를 화면 축으로 흐린다)
	/// - 셈과 값: 축마다 배율(4 / 시그마 와 해상도 배율 가운데 작은 것)까지 가운데를 기준으로 반씩 줄여 가로, 세로 가우스로 흐린다. (크롬 스키아와 같은 단계)
	///   떠 오기 한 번, 줄이기 패스(두 단계를 한 패스로 몬다, 시그마 4 이하는 0, 12 는 1, 40 은 2), 가우스 둘, 그리기 하나다. GPU 범위 이름은 backdropBlur 다. (프레임 프로파일러)
	///   둥근 판은 줄이지 않으면 마지막 가우스가 덮임을 곱하고, 줄였으면 영역 크기로 늘려 읽으며 덮임을 곱하는 가리기 패스 하나가 더 든다.
	///   섞기 모드 다섯의 둥근 판은 가리기 대신 바탕 섞기 패스 하나가 들고, 그 앞뒤로 묶음을 한 번씩 그린다.
	///
	/// # 인자
	/// - `rect`: 깔 사각형. (지금 변환 좌표)
	/// - `round_size`: 모서리 반지름. (0 이하면 각진 사각형, 짧은 변의 반을 넘으면 반으로 자른다)
	/// - `sigma`: 흐림 시그마. (지금 변환 좌표, CSS blur() 의 길이와 같은 뜻, 화소로 바꿔 0.03 이하면 그리지 않는다)
	///
	/// # 돌려줌
	/// 흐린 화면을 깔았으면 참. (꺼졌거나, 화면 밖이거나, 흐림이 없거나, 크기가 없거나, 셰이더나 칸을 짓지 못하면 거짓)
	///
	/// # 예제
	/// 그림 위에 흐린 둥근 판 깔기
	/// ```rust,no_run
	/// use vanilla::{Graphic, Rect, Vector2};
	///
	/// fn draw(graphic: &mut Graphic) {
	/// 	graphic.set_fill_color("#3366ff");
	/// 	graphic.draw_circle(Vector2::create(320.0, 180.0), 120.0);
	/// 	graphic.draw_backdrop_blur(Rect::create(200.0, 120.0, 240.0, 120.0), 16.0, 12.0);
	/// 	graphic.set_fill_color("rgba(255, 255, 255, 0.3)");
	/// 	graphic.draw_round_rect(Rect::create(200.0, 120.0, 240.0, 120.0), 16.0);
	/// }
	/// ```
	//==============================================================================
	pub fn draw_backdrop_blur(&mut self, rect: Rect, round_size: f64, sigma: f64) -> bool {
		if !self.is_backdrop_blur_enabled || self.batch_suspend_depth > 0 || !(sigma > 0.0) || !(rect.size.x > 0.0) || !(rect.size.y > 0.0) {
			return false;
		}
		let transform_matrix = self.transform_matrix;
		let sigma_x = sigma * transform_matrix.a.hypot(transform_matrix.b);
		let sigma_y = sigma * transform_matrix.c.hypot(transform_matrix.d);
		if sigma_x <= BACKDROP_BLUR_IDENTITY_SIGMA && sigma_y <= BACKDROP_BLUR_IDENTITY_SIGMA {
			return false;
		}

		let left_x = rect.position.x;
		let top_y = rect.position.y;
		let right_x = left_x + rect.size.x;
		let bottom_y = top_y + rect.size.y;
		let mut minimum_x = f64::INFINITY;
		let mut minimum_y = f64::INFINITY;
		let mut maximum_x = f64::NEG_INFINITY;
		let mut maximum_y = f64::NEG_INFINITY;
		for corner_index in 0..4 {
			let corner_x = if corner_index == 0 || corner_index == 3 { left_x } else { right_x };
			let corner_y = if corner_index < 2 { top_y } else { bottom_y };
			let device_x = transform_matrix.a * corner_x + transform_matrix.c * corner_y + transform_matrix.e;
			let device_y = transform_matrix.b * corner_x + transform_matrix.d * corner_y + transform_matrix.f;
			minimum_x = minimum_x.min(device_x);
			minimum_y = minimum_y.min(device_y);
			maximum_x = maximum_x.max(device_x);
			maximum_y = maximum_y.max(device_y);
		}
		let viewport_width = self.applied_viewport_width;
		let viewport_height = self.applied_viewport_height;
		let region_left_x = minimum_x.floor().max(0.0);
		let region_top_y = minimum_y.floor().max(0.0);
		let region_right_x = maximum_x.ceil().min(viewport_width as f64);
		let region_bottom_y = maximum_y.ceil().min(viewport_height as f64);
		if !(region_right_x > region_left_x && region_bottom_y > region_top_y) {
			return false;
		}
		let backdrop_rect = BackdropRect {
			x: region_left_x as i32,
			y: viewport_height - region_bottom_y as i32,
			width: (region_right_x - region_left_x) as i32,
			height: (region_bottom_y - region_top_y) as i32,
		};

		// 둥근 판은 화면 화소에서 그리는 좌표로 되돌리는 역행렬이 있어야 덮임을 잰다. (넓이 없는 변환이면 그리지 않는다)
		let determinant = transform_matrix.a * transform_matrix.d - transform_matrix.b * transform_matrix.c;
		let is_round_masked = round_size > 0.0;
		if is_round_masked && !(determinant.abs() > 0.0 && determinant.is_finite()) {
			return false;
		}
		let inverse_a = transform_matrix.d / determinant;
		let inverse_b = -transform_matrix.b / determinant;
		let inverse_c = -transform_matrix.c / determinant;
		let inverse_d = transform_matrix.a / determinant;
		let mut mask_shape_list = [0.0f64; 11];
		if is_round_masked {
			// 영역 텍셀 p(아래 줄이 0)의 화면 자리는 (영역 왼쪽 + p.x, 영역 아래 - p.y), 그리는 좌표는 역행렬로 되돌린 것이다.
			let offset_x = region_left_x - transform_matrix.e;
			let offset_y = region_bottom_y - transform_matrix.f;
			let half_width = (right_x - left_x) / 2.0;
			let half_height = (bottom_y - top_y) / 2.0;
			mask_shape_list = [
				inverse_a,
				-inverse_c,
				inverse_b,
				-inverse_d,
				inverse_a * offset_x + inverse_c * offset_y,
				inverse_b * offset_x + inverse_d * offset_y,
				left_x + half_width,
				top_y + half_height,
				half_width,
				half_height,
				round_size.min(half_width).min(half_height),
			];
		}
		let mask_value_list = mask_shape_list.map(|value| value as f32);

		// 떠 와서 흐린다. (묶어 둔 것이 영역에 닿으면 먼저 그리고, 닿지 않으면 남겨 둔다)
		self.break_geometry_record();
		let result_slot = self.prepare_backdrop_blur_batch(region_left_x as f32, region_top_y as f32, region_right_x as f32, region_bottom_y as f32);
		self.begin_gpu_scope("backdropBlur");
		let framebuffer = self.get_current_framebuffer();
		// 섞기 모드 다섯이면 둥근 판을 떠 온 바탕과 섞는다. (가리기 대신)
		let coverage_blend_mode_index = if is_round_masked {
			match self.blend_mode {
				BlendMode::SourceIn => 1,
				BlendMode::DestinationIn => 2,
				BlendMode::Copy => 3,
				BlendMode::SourceOut => 4,
				BlendMode::DestinationAtop => 5,
				_ => 0,
			}
		}
		else {
			0
		};
		let blurred_texture = match self.blur_backdrop(framebuffer, backdrop_rect, sigma_x, sigma_y, result_slot, if is_round_masked { Some(&mask_value_list) } else { None }, coverage_blend_mode_index) {
			Ok(blurred_texture) => {
				blurred_texture
			}
			Err(error) => {
				eprintln!("Graphic: backdrop blur failed: {}", error);
				unsafe {
					crate::core::glstatecache::bind_framebuffer(&self.gl, glow::FRAMEBUFFER, framebuffer);
				}
				self.restore_render_state();
				self.end_gpu_scope();
				return false;
			}
		};
		unsafe {
			crate::core::glstatecache::bind_framebuffer(&self.gl, glow::FRAMEBUFFER, framebuffer);
		}
		self.restore_render_state();
		self.end_gpu_scope();

		let white_color = self.get_white_color();
		let mut offset = 0;
		if is_round_masked {
			// 덮임이 0 보다 큰 화소만 화소 경계의 사각형으로 깐다. (영역 줄마다 구간을 찾고, 구간이 같은 줄은 사각형 하나로 잇는다)
			// 화소 경계의 사각형은 멀티샘플 표본을 모두 덮거나 하나도 덮지 않는다. 정점 배열이 차면 그때까지 깐 것을 넘기고 이어 쓴다.
			// 바탕과 섞은 칸이면 Copy 섞기로, 틴트와 전역 투명도 없이 깔고 되돌린다. (섞기 모드가 바뀌면 묶음을 그리므로 앞뒤로 한 번씩 그린다)
			let blend_mode = self.blend_mode;
			let global_alpha = self.global_alpha;
			let image_tint_color = self.image_tint_color;
			if coverage_blend_mode_index > 0 {
				self.set_blend_mode(BlendMode::Copy);
				self.global_alpha = 1.0;
				self.image_tint_color = None;
			}
			let region_width = backdrop_rect.width;
			let region_height = backdrop_rect.height;
			// 축에 맞는 판은 둥근 모서리 사이 줄(그리는 좌표의 세로 자리가 모서리 원 가운데 사이인 줄)의 구간이 모두 같아 한 번만 잰다.
			let is_axis_aligned = mask_shape_list[1] == 0.0 && mask_shape_list[2] == 0.0;
			let inner_half_height = mask_shape_list[9] - mask_shape_list[10];
			let mut inner_span: Option<(i32, i32)> = None;
			let mut run_start_row = 0;
			let mut run_first_column = 0;
			let mut run_end_column = 0;
			for row_index in 0..=region_height {
				let mut first_column = 0;
				let mut end_column = 0;
				if row_index < region_height {
					let pixel_y = region_height as f64 - row_index as f64 - 0.5;
					let is_inner_row = is_axis_aligned && (mask_shape_list[3] * pixel_y + mask_shape_list[5] - mask_shape_list[7]).abs() < inner_half_height;
					match inner_span {
						Some((inner_first_column, inner_end_column)) if is_inner_row => {
							first_column = inner_first_column;
							end_column = inner_end_column;
						}
						_ => {
							(first_column, end_column) = find_round_rect_covered_span(&mask_shape_list, region_width, pixel_y);
							if is_inner_row {
								inner_span = Some((first_column, end_column));
							}
						}
					}
				}
				if row_index == region_height || first_column != run_first_column || end_column != run_end_column {
					if run_end_column > run_first_column {
						if offset + 6 * FLOATS_PER_VERTEX > VERTEX_CAPACITY * FLOATS_PER_VERTEX {
							self.draw_vertices(offset / FLOATS_PER_VERTEX, blurred_texture, white_color);
							offset = 0;
						}
						offset = self.write_backdrop_blur_device_quad(offset, region_left_x + run_first_column as f64, region_top_y + run_start_row as f64, region_left_x + run_end_column as f64, region_top_y + row_index as f64, backdrop_rect);
					}
					run_start_row = row_index;
					run_first_column = first_column;
					run_end_column = end_column;
				}
			}
			self.draw_vertices(offset / FLOATS_PER_VERTEX, blurred_texture, white_color);
			if coverage_blend_mode_index > 0 {
				self.global_alpha = global_alpha;
				self.image_tint_color = image_tint_color;
				self.set_blend_mode(blend_mode);
			}
		}
		else {
			offset = self.write_backdrop_blur_vertex(offset, left_x, top_y, backdrop_rect);
			offset = self.write_backdrop_blur_vertex(offset, right_x, top_y, backdrop_rect);
			offset = self.write_backdrop_blur_vertex(offset, left_x, bottom_y, backdrop_rect);
			offset = self.write_backdrop_blur_vertex(offset, left_x, bottom_y, backdrop_rect);
			offset = self.write_backdrop_blur_vertex(offset, right_x, top_y, backdrop_rect);
			offset = self.write_backdrop_blur_vertex(offset, right_x, bottom_y, backdrop_rect);
			self.draw_vertices(offset / FLOATS_PER_VERTEX, blurred_texture, white_color);
		}
		self.backdrop_blur_result_generation = self.batch_generation;
		self.backdrop_blur_result_count = result_slot + 1;
		true
	}

	//==============================================================================
	/// UI 뒤 흐림 앞의 묶음 정리. (떠 올 영역에 닿는 것이 묶음에 쌓여 있으면 먼저 그리고, 이번 흐림 결과를 담을 칸 번호를 돌려준다, 원본 prepareBackdropBlurBatch)
	/// - 묶음에 쌓인 것이 영역에 닿지 않으면 그리지 않고 남겨 둔다. 영역의 화면 화소는 이미 그려진 그대로라 떠 온 값이 같다.
	///   그러면 이어지는 여러 흐림이 화면 그리기를 사이사이 끊지 않고, 흐림 패스를 몰아 돌린 뒤 남은 묶음과 흐린 판을 한 번에 그린다.
	///   (타일 기반 GPU 는 그리던 화면을 끊고 다른 칸에 그렸다 돌아올 때마다 화면을 메모리에 내렸다 다시 올린다, 맥 크롬 판 셋에서 0.1 ms 쯤 줄어듦을 잼)
	/// - 남겨 둔 묶음이 앞 흐림의 결과 칸을 읽으므로 결과 칸 번호를 늘려 다른 칸에 담는다. 남긴 결과가 한도에 이르면 묶음을 먼저 그린다.
	///
	/// # 인자
	/// - `left_x`, `top_y`, `right_x`, `bottom_y`: 영역. (화면 화소, 위 줄이 0)
	///
	/// # 돌려줌
	/// 결과 칸 번호.
	//==============================================================================
	fn prepare_backdrop_blur_batch(&mut self, left_x: f32, top_y: f32, right_x: f32, bottom_y: f32) -> u32 {
		let mut pending_result_count = 0;
		if self.batch_vertex_count > 0 && self.backdrop_blur_result_generation == self.batch_generation {
			pending_result_count = self.backdrop_blur_result_count;
		}
		if pending_result_count >= BACKDROP_BLUR_PENDING_RESULT_LIMIT || self.is_batch_overlapping_rect(left_x, top_y, right_x, bottom_y) {
			self.flush_batch();
			pending_result_count = 0;
		}
		pending_result_count
	}

	//==============================================================================
	/// 묶음에 쌓인 삼각형이 사각형에 닿는지. (삼각형마다 경계 상자로 본다, 기하 캐시에서 미뤄 둔 조각은 그 정점을 본다, 원본 isBatchOverlappingRect)
	///
	/// # 인자
	/// - `left_x`, `top_y`, `right_x`, `bottom_y`: 사각형. (화면 화소, 위 줄이 0)
	///
	/// # 돌려줌
	/// 닿는 삼각형이 있으면 참.
	//==============================================================================
	fn is_batch_overlapping_rect(&self, left_x: f32, top_y: f32, right_x: f32, bottom_y: f32) -> bool {
		let batch_vertex_count = self.batch_vertex_count;
		if batch_vertex_count == 0 {
			return false;
		}
		if self.batch_retained_flush.is_none() || self.batch_deferred_segment_count == 0 {
			return is_vertex_data_overlapping_rect(&self.batch_vertex_data, 0, batch_vertex_count, left_x, top_y, right_x, bottom_y);
		}
		let mut vertex_offset = 0;
		for segment in self.batch_segment_list.iter() {
			let is_overlapping = match &segment.deferred_vertex_data {
				Some(world_vertex_data) => {
					is_vertex_data_overlapping_rect(world_vertex_data, 0, segment.vertex_count, left_x, top_y, right_x, bottom_y)
				}
				None => {
					is_vertex_data_overlapping_rect(&self.batch_vertex_data, vertex_offset, segment.vertex_count, left_x, top_y, right_x, bottom_y)
				}
			};
			if is_overlapping {
				return true;
			}
			vertex_offset += segment.vertex_count;
		}
		// 조각이 정점 수를 다 덮지 못했으면 남은 정점은 묶음 배열에 있다.
		if vertex_offset < batch_vertex_count {
			return is_vertex_data_overlapping_rect(&self.batch_vertex_data, vertex_offset, batch_vertex_count - vertex_offset, left_x, top_y, right_x, bottom_y);
		}
		false
	}

	//==============================================================================
	/// 그릴 영역 아래를 떠 와 흐리기. (draw_backdrop_blur 가 묶음을 내보낸 뒤 부른다, 프레임버퍼와 렌더 상태는 부르는 쪽이 되살린다)
	/// - 가리기 값을 주면 흐린 칸에 둥근 네모 가리기를 건 영역 칸을 돌려준다. (BackdropBlurRenderer::mask_round_rect)
	///
	/// # 돌려줌
	/// 흐린 칸의 텍스처. (영역 전체를 덮는다) 떠 오기나 흐리기에 실패하면 그 오류 글.
	//==============================================================================
	fn blur_backdrop(&mut self, framebuffer: Option<GlFramebuffer>, backdrop_rect: BackdropRect, sigma_x: f64, sigma_y: f64, result_slot: u32, mask_value_list: Option<&[f32; 11]>, coverage_blend_mode_index: i32) -> Result<GlTexture, String> {
		self.copy_backdrop(framebuffer, backdrop_rect)?;
		let backdrop_target = self.ensure_backdrop_target(framebuffer)?;
		let offscreen_format = self.framebuffer_format_table.get(&framebuffer).copied().unwrap_or(OffscreenFormat::Rgba8);
		let is_float_format = offscreen_format == OffscreenFormat::Rgba16Float || offscreen_format == OffscreenFormat::Rgba32Float;
		// RGBA32F 칸은 웹에서 OES_texture_float_linear 가 있어야 쌍선형으로 읽는다. (데스크탑 GL 3.3 은 늘 읽는다)
		let is_float_target = is_float_format && self.gl.read_format_support(TextureFormat::Rgba32Float).is_render_target;
		let is_source_filterable = offscreen_format != OffscreenFormat::Rgba32Float || self.gl.read_format_support(TextureFormat::Rgba32Float).is_filtered;
		let source = BackdropBlurSource {
			texture: backdrop_target.texture,
			framebuffer: backdrop_target.framebuffer,
			width: backdrop_target.width,
			height: backdrop_target.height,
		};
		let source_rect = [backdrop_rect.x, backdrop_rect.y, backdrop_rect.width, backdrop_rect.height];
		let resolution_scale = self.backdrop_blur_resolution_scale;
		self.release_color_mask();
		let mut blurred_target = self.backdrop_blur_renderer.blur(&self.gl, source, source_rect, sigma_x, sigma_y, resolution_scale, is_float_target, is_source_filterable, result_slot, if coverage_blend_mode_index == 0 { mask_value_list } else { None })?;
		if let (Some(mask_value_list), true) = (mask_value_list, coverage_blend_mode_index > 0) {
			let tint_value_list = match self.image_tint_color {
				Some(image_tint_color) => [image_tint_color.red as f32, image_tint_color.green as f32, image_tint_color.blue as f32, image_tint_color.alpha as f32],
				None => [0.0, 0.0, 0.0, 0.0],
			};
			blurred_target = self.backdrop_blur_renderer.blend_round_rect(&self.gl, blurred_target, source, source_rect, mask_value_list, coverage_blend_mode_index, tint_value_list, self.global_alpha as f32, is_float_target, is_source_filterable, result_slot)?;
		}
		self.draw_call_count += self.backdrop_blur_renderer.get_last_pass_count();
		Ok(blurred_target.texture)
	}

	//==============================================================================
	/// UI 뒤 흐림의 화면 사각형 정점 여섯 적기. (화면 화소 경계의 사각형을 그리는 좌표로 되돌려 write_quad 와 같은 차례로 적는다, 지금 변환은 역행렬이 있어야 한다, 원본 writeBackdropBlurDeviceQuad)
	///
	/// # 인자
	/// - `offset`: 정점 배열에서 적을 자리. (플로트 단위)
	/// - `left_x`, `top_y`, `right_x`, `bottom_y`: 사각형. (화면 화소, 위 줄이 0)
	/// - `backdrop_rect`: 떠 온 영역.
	///
	/// # 돌려줌
	/// 적은 뒤의 오프셋.
	//==============================================================================
	fn write_backdrop_blur_device_quad(&mut self, offset: usize, left_x: f64, top_y: f64, right_x: f64, bottom_y: f64, backdrop_rect: BackdropRect) -> usize {
		let transform_matrix = self.transform_matrix;
		let determinant = transform_matrix.a * transform_matrix.d - transform_matrix.b * transform_matrix.c;
		let inverse_a = transform_matrix.d / determinant;
		let inverse_b = -transform_matrix.b / determinant;
		let inverse_c = -transform_matrix.c / determinant;
		let inverse_d = transform_matrix.a / determinant;
		let left_offset_x = left_x - transform_matrix.e;
		let right_offset_x = right_x - transform_matrix.e;
		let top_offset_y = top_y - transform_matrix.f;
		let bottom_offset_y = bottom_y - transform_matrix.f;
		let top_left = (inverse_a * left_offset_x + inverse_c * top_offset_y, inverse_b * left_offset_x + inverse_d * top_offset_y);
		let top_right = (inverse_a * right_offset_x + inverse_c * top_offset_y, inverse_b * right_offset_x + inverse_d * top_offset_y);
		let bottom_left = (inverse_a * left_offset_x + inverse_c * bottom_offset_y, inverse_b * left_offset_x + inverse_d * bottom_offset_y);
		let bottom_right = (inverse_a * right_offset_x + inverse_c * bottom_offset_y, inverse_b * right_offset_x + inverse_d * bottom_offset_y);
		let mut offset = self.write_backdrop_blur_vertex(offset, top_left.0, top_left.1, backdrop_rect);
		offset = self.write_backdrop_blur_vertex(offset, top_right.0, top_right.1, backdrop_rect);
		offset = self.write_backdrop_blur_vertex(offset, bottom_left.0, bottom_left.1, backdrop_rect);
		offset = self.write_backdrop_blur_vertex(offset, bottom_left.0, bottom_left.1, backdrop_rect);
		offset = self.write_backdrop_blur_vertex(offset, top_right.0, top_right.1, backdrop_rect);
		self.write_backdrop_blur_vertex(offset, bottom_right.0, bottom_right.1, backdrop_rect)
	}

	//==============================================================================
	/// UI 뒤 흐림 정점 하나 적기. (원본 writeBackdropBlurVertex, 위치는 지금 변환 좌표, 텍스처 좌표는 화면 자리를 흐린 칸에 맞춘 것)
	///
	/// # 돌려줌
	/// 적은 뒤의 오프셋.
	//==============================================================================
	fn write_backdrop_blur_vertex(&mut self, offset: usize, position_x: f64, position_y: f64, backdrop_rect: BackdropRect) -> usize {
		let transform_matrix = self.transform_matrix;
		let device_x = transform_matrix.a * position_x + transform_matrix.c * position_y + transform_matrix.e;
		let device_y = transform_matrix.b * position_x + transform_matrix.d * position_y + transform_matrix.f;
		let region_bottom_y = (self.applied_viewport_height - backdrop_rect.y) as f64;
		let vertex_values: [f32; 4] = [
			position_x as f32,
			position_y as f32,
			((device_x - backdrop_rect.x as f64) / backdrop_rect.width as f64) as f32,
			((region_bottom_y - device_y) / backdrop_rect.height as f64) as f32,
		];
		self.vertex_data[offset..offset + 4].copy_from_slice(&vertex_values);
		offset + 4
	}

	//==============================================================================
	/// 원 출력.
	/// - set_fill_color()
	///
	/// # 인자
	/// - `center`: 가운데. (픽셀)
	/// - `radius`: 반지름. (픽셀, 0 이하면 그리지 않는다)
	//==============================================================================
	pub fn draw_circle(&mut self, center: Vector2, radius: f64) {
		if radius <= 0.0 {
			return;
		}
		let positions = self.build_circle_positions(center, radius);
		let fill_color = self.get_fill_color();
		self.draw_convex_polygon(&positions, fill_color);
	}

	//==============================================================================
	/// 원 외곽선 출력.
	/// - set_stroke_color()
	///
	/// # 인자
	/// - `center`: 가운데. (픽셀)
	/// - `radius`: 반지름. (픽셀, 0 이하면 그리지 않는다)
	/// - `line_width`: 선 두께. (픽셀, 반지름 양쪽으로 절반씩)
	//==============================================================================
	pub fn draw_stroke_circle(&mut self, center: Vector2, radius: f64, line_width: f64) {
		if radius <= 0.0 {
			return;
		}
		let positions = self.build_circle_positions(center, radius);
		self.draw_line_loop(&positions, line_width);
	}

	//==============================================================================
	/// 고리(띠) 출력. (안쪽 반지름과 바깥 반지름 사이를 start_radian 부터 end_radian 까지 칠한다)
	/// - set_fill_color()
	/// - 각도는 라디안, 0 이 오른쪽이고 화면에서 시계 방향으로 는다. (12 시에서 시작하려면 -PI / 2, 한 바퀴는 0 에서 PI * 2)
	/// - 조각마다 네모 하나를 겹치지 않게 이어 붙여 한 번에 그리므로, 반투명 색이어도 조각의 이음매가 짙어지지 않는다.
	/// - 조각 수는 draw_circle 처럼 화면에서의 바깥 반지름을 따라 정하고(한 바퀴 16 ~ 64), 그리는 각도만큼만 쓴다.
	///
	/// # 인자
	/// - `center`: 가운데. (픽셀)
	/// - `inner_radius`: 안쪽 반지름. (픽셀, 0 이면 부채꼴)
	/// - `outer_radius`: 바깥 반지름. (픽셀, 0 이하거나 inner_radius 이하면 그리지 않는다)
	/// - `start_radian`: 시작 각도. (라디안)
	/// - `end_radian`: 끝 각도. (라디안, 시작과 같으면 그리지 않는다, 차이는 한 바퀴까지만 쓴다)
	///
	/// # 예제
	/// 12 시부터 시계 방향으로 차오르는 진행 고리
	/// ```rust,no_run
	/// use vanilla::{math, Graphic, Vector2};
	///
	/// fn draw_progress(graphic: &mut Graphic, progress: f64) {
	/// 	let start_radian = -math::PI / 2.0;
	/// 	graphic.set_fill_color("#40c057");
	/// 	graphic.draw_ring(Vector2::create(200.0, 200.0), 40.0, 50.0, start_radian, start_radian + math::PI * 2.0 * progress);
	/// }
	/// ```
	//==============================================================================
	pub fn draw_ring(&mut self, center: Vector2, inner_radius: f64, outer_radius: f64, start_radian: f64, end_radian: f64) {
		let fill_color = self.get_fill_color();
		self.draw_ring_with_color(center, inner_radius, outer_radius, start_radian, end_radian, fill_color);
	}

	//==============================================================================
	/// 호 출력. (반지름을 따라 line_width 두께의 선으로 start_radian 부터 end_radian 까지)
	/// - set_stroke_color()
	/// - 각도와 조각 수는 draw_ring 과 같다. 선의 두께 가운데가 반지름에 온다.
	///
	/// # 인자
	/// - `center`: 가운데. (픽셀)
	/// - `radius`: 반지름. (픽셀, 선 두께의 가운데)
	/// - `start_radian`: 시작 각도. (라디안)
	/// - `end_radian`: 끝 각도. (라디안)
	/// - `line_width`: 선 두께. (픽셀)
	//==============================================================================
	pub fn draw_arc(&mut self, center: Vector2, radius: f64, start_radian: f64, end_radian: f64, line_width: f64) {
		let half_width = line_width * 0.5;
		let stroke_color = self.get_stroke_color();
		self.draw_ring_with_color(center, (radius - half_width).max(0.0), radius + half_width, start_radian, end_radian, stroke_color);
	}

	//==============================================================================
	/// 고리 출력의 셈. (draw_ring, draw_arc 가 부른다)
	///
	/// # 인자
	/// - `center`: 가운데. (픽셀)
	/// - `inner_radius`: 안쪽 반지름. (픽셀)
	/// - `outer_radius`: 바깥 반지름. (픽셀, 0 이하거나 inner_radius 이하면 그리지 않는다)
	/// - `start_radian`: 시작 각도. (라디안, 0 이 오른쪽)
	/// - `end_radian`: 끝 각도. (라디안, 시작과 같으면 그리지 않는다, 차이는 한 바퀴까지만 쓴다)
	/// - `color`: 칠할 색.
	//==============================================================================
	pub fn draw_ring_with_color(&mut self, center: Vector2, inner_radius: f64, outer_radius: f64, start_radian: f64, end_radian: f64, color: Color) {
		let span_radian = end_radian - start_radian;
		if outer_radius <= 0.0 || outer_radius <= inner_radius || span_radian == 0.0 {
			return;
		}
		let full_radian = math::PI * 2.0;
		let clamped_span_radian = math::clamp(span_radian, -full_radian, full_radian);
		let maximum_scale = self.transform_matrix.get_maximum_scale();
		let full_segment_count = math::clamp((outer_radius * maximum_scale * 0.5).ceil(), 16.0, 64.0);
		let segment_count = ((full_segment_count * clamped_span_radian.abs() / full_radian).ceil() as usize).max(1);
		let mut offset = 0;
		let mut vertex_count = 0;
		let mut previous_cosine = start_radian.cos();
		let mut previous_sine = start_radian.sin();
		for segment_index in 1..=segment_count {
			if (vertex_count + 6) * FLOATS_PER_VERTEX > self.vertex_data.len() {
				break;
			}
			let radian = start_radian + clamped_span_radian * (segment_index as f64 / segment_count as f64);
			let cosine = radian.cos();
			let sine = radian.sin();
			let previous_inner_x = center.x + previous_cosine * inner_radius;
			let previous_inner_y = center.y + previous_sine * inner_radius;
			let previous_outer_x = center.x + previous_cosine * outer_radius;
			let previous_outer_y = center.y + previous_sine * outer_radius;
			let inner_x = center.x + cosine * inner_radius;
			let inner_y = center.y + sine * inner_radius;
			let outer_x = center.x + cosine * outer_radius;
			let outer_y = center.y + sine * outer_radius;
			let segment_values: [f32; 24] = [
				previous_inner_x as f32, previous_inner_y as f32, 0.5, 0.5,
				previous_outer_x as f32, previous_outer_y as f32, 0.5, 0.5,
				outer_x as f32, outer_y as f32, 0.5, 0.5,
				previous_inner_x as f32, previous_inner_y as f32, 0.5, 0.5,
				outer_x as f32, outer_y as f32, 0.5, 0.5,
				inner_x as f32, inner_y as f32, 0.5, 0.5,
			];
			self.vertex_data[offset..offset + 24].copy_from_slice(&segment_values);
			offset += 24;
			vertex_count += 6;
			previous_cosine = cosine;
			previous_sine = sine;
		}
		let white_texture = self.get_white_texture();
		self.draw_vertices(vertex_count, white_texture, color);
	}

	//==============================================================================
	/// 선분 여럿 출력. (위치 배열 하나에 선분마다 x0, y0, x1, y1 넷씩, 한 번에 그린다)
	/// - set_stroke_color()
	/// - 선분마다 두께만큼 넓힌 네모 하나다. (draw_line 과 달리 이음새를 메우지 않는다, 따로 떨어진 선분 용)
	/// - Vector2 배열을 만들지 않고 숫자 배열을 그대로 읽는다. 길이가 0 인 선분은 건너뛴다.
	/// - 정점 버퍼가 차면 거기까지 그리고 이어서 담는다. (묶어 그리기가 켜져 있으면 같은 텍스처라 한 번의 드로우 콜로 이어진다)
	///
	/// # 인자
	/// - `position_values`: 선분마다 x0, y0, x1, y1 넷씩 놓인 숫자 배열. (픽셀, 넷이 안 되는 끝은 버린다, 4 개 미만이면 그리지 않는다)
	/// - `size`: 선 두께. (픽셀)
	///
	/// # 예제
	/// 격자 선을 한 번에 그리기
	/// ```rust,no_run
	/// use vanilla::{Colors, Graphic};
	///
	/// fn draw_grid(graphic: &mut Graphic) {
	/// 	let mut position_values: Vec<f64> = Vec::new();
	/// 	for line_index in 0..=10 {
	/// 		let offset = line_index as f64 * 32.0;
	/// 		position_values.extend_from_slice(&[offset, 0.0, offset, 320.0]);
	/// 		position_values.extend_from_slice(&[0.0, offset, 320.0, offset]);
	/// 	}
	/// 	graphic.set_stroke_color(Colors::WHITE);
	/// 	graphic.draw_line_segments(&position_values, 1.0);
	/// }
	/// ```
	//==============================================================================
	pub fn draw_line_segments(&mut self, position_values: &[f64], size: f64) {
		if position_values.len() < 4 {
			return;
		}
		let half_size = size / 2.0;
		let stroke_color = self.get_stroke_color();
		let white_texture = self.get_white_texture();
		let mut offset = 0;
		let mut vertex_count = 0;
		for segment_values in position_values.chunks_exact(4) {
			let start_x = segment_values[0];
			let start_y = segment_values[1];
			let end_x = segment_values[2];
			let end_y = segment_values[3];
			let delta_x = end_x - start_x;
			let delta_y = end_y - start_y;
			let length = (delta_x * delta_x + delta_y * delta_y).sqrt();
			if !(length > 0.0) {
				continue;
			}
			if (vertex_count + 6) * FLOATS_PER_VERTEX > self.vertex_data.len() {
				self.draw_vertices(vertex_count, white_texture, stroke_color);
				offset = 0;
				vertex_count = 0;
			}
			let normal_x = -delta_y / length * half_size;
			let normal_y = delta_x / length * half_size;
			let quad_values: [f32; 24] = [
				(start_x + normal_x) as f32, (start_y + normal_y) as f32, 0.5, 0.5,
				(end_x + normal_x) as f32, (end_y + normal_y) as f32, 0.5, 0.5,
				(start_x - normal_x) as f32, (start_y - normal_y) as f32, 0.5, 0.5,
				(start_x - normal_x) as f32, (start_y - normal_y) as f32, 0.5, 0.5,
				(end_x + normal_x) as f32, (end_y + normal_y) as f32, 0.5, 0.5,
				(end_x - normal_x) as f32, (end_y - normal_y) as f32, 0.5, 0.5,
			];
			self.vertex_data[offset..offset + 24].copy_from_slice(&quad_values);
			offset += 24;
			vertex_count += 6;
		}
		self.draw_vertices(vertex_count, white_texture, stroke_color);
	}

	//==============================================================================
	/// 이미지 출력.
	///
	/// # 인자
	/// - `image`: 그릴 이미지. (채우기 색은 쓰지 않고 틴트와 전역 투명도만 먹는다)
	/// - `position`: 왼쪽 위. (픽셀)
	/// - `content_size`: 그릴 크기. (픽셀, 이미지 전체를 이 크기로 늘린다)
	//==============================================================================
	pub fn draw_image(&mut self, image: &Rc<Image>, position: Vector2, content_size: Vector2) {
		let image_width = image.get_width() as f64;
		let image_height = image.get_height() as f64;
		self.draw_image_with_source_and_destination(image, 0.0, 0.0, image_width, image_height, position.x, position.y, content_size.x, content_size.y);
	}

	//==============================================================================
	/// 이미지의 일부만 출력. (image_rect 가 비었으면 전체)
	///
	/// # 인자
	/// - `image`: 그릴 이미지.
	/// - `position`: 왼쪽 위. (픽셀)
	/// - `content_size`: 그릴 크기. (픽셀)
	/// - `image_rect`: 그릴 이미지 영역. (이미지 픽셀, 네 값이 모두 0 이면 전체)
	//==============================================================================
	pub fn draw_image_with_image_rect(&mut self, image: &Rc<Image>, position: Vector2, content_size: Vector2, image_rect: Rect) {
		let source_rect = if image_rect.is_zero() {
			Rect::create(0.0, 0.0, image.get_width() as f64, image.get_height() as f64)
		}
		else {
			image_rect
		};
		self.draw_image_with_source_and_destination(image, source_rect.position.x, source_rect.position.y, source_rect.size.x, source_rect.size.y, position.x, position.y, content_size.x, content_size.y);
	}

	//==============================================================================
	/// 이미지의 소스 영역을 지정 영역에 출력. (Canvas2D drawImage 9인자 대응)
	/// - 이미지의 텍스처를 얻지 못하면 그리지 않는다.
	///
	/// # 인자
	/// - `image`: 그릴 이미지.
	/// - `source_x`: 소스 영역 왼쪽. (이미지 픽셀)
	/// - `source_y`: 소스 영역 위. (이미지 픽셀)
	/// - `source_width`: 소스 영역 너비. (이미지 픽셀)
	/// - `source_height`: 소스 영역 높이. (이미지 픽셀)
	/// - `destination_x`: 그릴 자리 왼쪽. (픽셀)
	/// - `destination_y`: 그릴 자리 위. (픽셀)
	/// - `destination_width`: 그릴 너비. (픽셀)
	/// - `destination_height`: 그릴 높이. (픽셀)
	//==============================================================================
	pub fn draw_image_with_source_and_destination(&mut self, image: &Rc<Image>, source_x: f64, source_y: f64, source_width: f64, source_height: f64, destination_x: f64, destination_y: f64, destination_width: f64, destination_height: f64) {
		if self.is_dynamic_atlas_enabled && self.draw_dynamic_atlas_image(image, [source_x, source_y, source_width, source_height], [destination_x, destination_y, destination_width, destination_height]) {
			return;
		}
		let texture = match self.get_image_texture(image) {
			Some(texture) => {
				texture
			}
			None => {
				return;
			}
		};

		let image_width = image.get_width() as f64;
		let image_height = image.get_height() as f64;
		let left_u = source_x / image_width;
		let right_u = (source_x + source_width) / image_width;
		let (top_v, bottom_v) = if image.is_render_target_image() {
			// 렌더 타깃의 텍스처는 아래 줄이 0 행이다.
			((image_height - source_y) / image_height, (image_height - source_y - source_height) / image_height)
		}
		else {
			(source_y / image_height, (source_y + source_height) / image_height)
		};
		let vertex_count_offset = self.write_quad(0, destination_x, destination_y, destination_x + destination_width, destination_y + destination_height, left_u, top_v, right_u, bottom_v);
		let white_color = self.get_white_color();
		self.draw_vertices(vertex_count_offset / FLOATS_PER_VERTEX, texture, white_color);
	}

	//==============================================================================
	/// 그림을 실행 중 아틀라스에서 그리기. (모을 수 없는 그림이나 그리기면 아무것도 하지 않고 false, 원본 drawDynamicAtlasImage)
	/// - 조각이 그림 안에 있어야 한다. (밖은 가장자리 붙임으로 늘어나는데 아틀라스의 둘레는 몇 화소뿐이다)
	/// - 많이 줄여 그리면 멀티샘플 화면의 가장자리 화소가 둘레 밖을 읽으므로 제 텍스처로 그린다. (read_atlas_minimum_scale)
	//==============================================================================
	fn draw_dynamic_atlas_image(&mut self, image: &Rc<Image>, source_rect: [f64; 4], destination_rect: [f64; 4]) -> bool {
		if !self.is_dynamic_atlas_drawable(image) {
			return false;
		}
		let [source_x, source_y, source_width, source_height] = source_rect;
		let [destination_x, destination_y, destination_width, destination_height] = destination_rect;
		let is_inside = source_x >= 0.0 && source_y >= 0.0 && source_width > 0.0 && source_height > 0.0 && source_x + source_width <= image.get_width() as f64 && source_y + source_height <= image.get_height() as f64;
		if !is_inside {
			return false;
		}
		let matrix = self.transform_matrix;
		let horizontal_scale = (matrix.a * matrix.a + matrix.b * matrix.b).sqrt() * destination_width.abs() / source_width;
		let vertical_scale = (matrix.c * matrix.c + matrix.d * matrix.d).sqrt() * destination_height.abs() / source_height;
		let minimum_scale = read_atlas_minimum_scale(read_atlas_padding(image.get_width(), image.get_height()));
		if !(horizontal_scale >= minimum_scale && vertical_scale >= minimum_scale) {
			return false;
		}
		let Some(atlas_entry) = self.read_dynamic_atlas_entry(image)
		else {
			return false;
		};
		let page_size = self.dynamic_atlas.as_ref().map_or(1, |dynamic_atlas| dynamic_atlas.get_page_size()) as f64;
		let left = atlas_entry.x as f64 + source_x;
		let top = atlas_entry.y as f64 + source_y;
		let vertex_count_offset = self.write_quad(0, destination_x, destination_y, destination_x + destination_width, destination_y + destination_height, left / page_size, top / page_size, (left + source_width) / page_size, (top + source_height) / page_size);
		let white_color = self.get_white_color();
		let texture = atlas_entry.texture;
		self.dynamic_atlas_draw_entry = Some(atlas_entry);
		self.draw_vertices(vertex_count_offset / FLOATS_PER_VERTEX, texture, white_color);
		self.dynamic_atlas_draw_entry = None;
		true
	}

	//==============================================================================
	/// 이미지 나인패치 출력. (그림 전체를 아홉 조각으로)
	/// - nine_slice 의 position.x / position.y / size.x / size.y 가 각각 왼쪽 / 위 / 오른쪽 / 아래 두께.
	///
	/// # 인자
	/// - `image`: 그릴 이미지.
	/// - `position`: 왼쪽 위. (픽셀, 내림한다)
	/// - `size`: 그릴 크기. (픽셀, 올림하고, 양쪽 두께의 합보다 작으면 그 합)
	/// - `nine_slice`: 네 테두리 두께. (이미지 픽셀이자 그릴 픽셀, 두께가 모두 0 이면 그냥 늘려 그린다)
	///
	/// # 예제
	/// 테두리 16 픽셀은 그대로 두고 가운데만 늘린 판
	/// ```rust,no_run
	/// use std::rc::Rc;
	/// use vanilla::{Graphic, Image, Rect, Vector2};
	///
	/// fn draw_panel(graphic: &mut Graphic, panel_image: &Rc<Image>) {
	/// 	graphic.draw_image_with_nine_slice(panel_image, Vector2::create(20.0, 20.0), Vector2::create(300.0, 120.0), Rect::create(16.0, 16.0, 16.0, 16.0));
	/// }
	/// ```
	//==============================================================================
	pub fn draw_image_with_nine_slice(&mut self, image: &Rc<Image>, position: Vector2, size: Vector2, nine_slice: Rect) {
		self.draw_image_with_image_rect_and_nine_slice(image, position, size, Rect::zero(), nine_slice);
	}

	//==============================================================================
	/// 그림 조각 안에서 이미지 나인패치 출력. (원본 drawImageWithImageRectAndNineSlice, 아틀라스의 한 조각을 아홉 조각으로, 유니티 스프라이트 에디터의 테두리와 같은 뜻)
	/// - 경계 두께는 조각의 가장자리에서 잰다. 조각이 비었으면 그림 전체다. (draw_image_with_nine_slice 와 같음)
	///
	/// # 인자
	/// - `image`: 그릴 이미지.
	/// - `position`: 왼쪽 위. (픽셀, 내림한다)
	/// - `size`: 그릴 크기. (픽셀, 올림하고, 양쪽 두께의 합보다 작으면 그 합)
	/// - `image_rect`: 그림 안의 조각. (픽셀, 그림 왼쪽 위 기준, Rect::zero() 면 그림 전체)
	/// - `nine_slice`: 네 테두리 두께. (조각의 픽셀이자 그릴 픽셀, 두께가 모두 0 이면 그냥 늘려 그린다)
	///
	/// # 예제
	/// 512x512 아틀라스의 (256, 0, 128, 64) 조각을 테두리 16 픽셀은 두고 400x64 로 늘리기
	/// ```rust,no_run
	/// use std::rc::Rc;
	/// use vanilla::{Graphic, Image, Rect, Vector2};
	///
	/// fn draw_panel(graphic: &mut Graphic, atlas_image: &Rc<Image>) {
	/// 	graphic.draw_image_with_image_rect_and_nine_slice(atlas_image, Vector2::create(20.0, 20.0), Vector2::create(400.0, 64.0), Rect::create(256.0, 0.0, 128.0, 64.0), Rect::create(16.0, 16.0, 16.0, 16.0));
	/// }
	/// ```
	//==============================================================================
	pub fn draw_image_with_image_rect_and_nine_slice(&mut self, image: &Rc<Image>, position: Vector2, size: Vector2, image_rect: Rect, nine_slice: Rect) {
		self.draw_image_with_image_rect_and_nine_slice_scale(image, position, size, image_rect, nine_slice, 1.0);
	}

	//==============================================================================
	/// 테두리 배율을 주어 그림 조각 안에서 이미지 나인패치 출력. (고해상도로 만든 판 그림의 테두리를 화면에서 줄이거나 늘린다, 원본 drawImageWithImageRectAndNineSliceScale)
	/// - 테두리의 그릴 두께는 그림에서의 두께에 배율을 곱한 값이다. 배율 1 은 draw_image_with_image_rect_and_nine_slice 와 같다.
	///   (CSS 의 border-image-width 를 border-image-slice 의 몇 배로 둔 것과 같고, 유니티 Image 의 pixelsPerUnitMultiplier 와는 역수다)
	/// - 이웃한 조각은 어떤 배율에서도 같은 경계를 나눠 가져 틈도 겹침도 없다.
	///
	/// # 인자
	/// - `image`: 그릴 이미지.
	/// - `position`: 왼쪽 위. (픽셀, 내림한다)
	/// - `size`: 그릴 크기. (픽셀, 올림하고, 배율을 곱한 양쪽 두께의 합보다 작으면 그 합)
	/// - `image_rect`: 그림 안의 조각. (픽셀, 그림 왼쪽 위 기준, Rect::zero() 면 그림 전체)
	/// - `nine_slice`: 네 테두리 두께. (조각의 픽셀, 두께가 모두 0 이면 그냥 늘려 그린다)
	/// - `nine_slice_scale`: 테두리 배율. (1 이면 그림의 픽셀 그대로, 0.5 면 반 두께, 0 이하면 테두리 없이 가운데만 늘려 그린다, 유한한 수가 아니면 1)
	///
	/// # 예제
	/// 512x512 아틀라스의 (256, 0, 128, 64) 조각을 테두리 16 픽셀을 8 픽셀로 줄여 400x64 로 늘리기
	/// ```rust,no_run
	/// use std::rc::Rc;
	/// use vanilla::{Graphic, Image, Rect, Vector2};
	///
	/// fn draw_panel(graphic: &mut Graphic, atlas_image: &Rc<Image>) {
	/// 	graphic.draw_image_with_image_rect_and_nine_slice_scale(atlas_image, Vector2::create(20.0, 20.0), Vector2::create(400.0, 64.0), Rect::create(256.0, 0.0, 128.0, 64.0), Rect::create(16.0, 16.0, 16.0, 16.0), 0.5);
	/// }
	/// ```
	//==============================================================================
	pub fn draw_image_with_image_rect_and_nine_slice_scale(&mut self, image: &Rc<Image>, position: Vector2, size: Vector2, image_rect: Rect, nine_slice: Rect, nine_slice_scale: f64) {
		let rect_list = read_nine_slice_rects(image.get_width() as f64, image.get_height() as f64, position, size, image_rect, nine_slice, nine_slice_scale);
		for rect in rect_list {
			self.draw_image_with_source_and_destination(image, rect[0], rect[1], rect[2], rect[3], rect[4], rect[5], rect[6], rect[7]);
		}
	}

	//==============================================================================
	/// 폰트 문자열 설정. (Canvas2D font 대응, 예: "16px DOSGothic")
	///
	/// # 인자
	/// - `font_string`: Canvas2D font 꼴 글. ("bold 16px sans-serif" 처럼, 빈 글이면 바꾸지 않는다)
	//==============================================================================
	pub fn set_font_string(&mut self, font_string: &str) {
		if !font_string.is_empty() && self.font_string != font_string {
			self.font_string.clear();
			self.font_string.push_str(font_string);
		}
	}

	//==============================================================================
	/// 폰트 문자열 반환.
	///
	/// # 돌려줌
	/// 지금 폰트 문자열. (처음 "10px sans-serif")
	//==============================================================================
	pub fn get_font_string(&self) -> &str {
		&self.font_string
	}

	//==============================================================================
	/// 가로 정렬 설정.
	///
	/// # 인자
	/// - `text_align`: 가로 정렬. (처음 Start)
	//==============================================================================
	pub fn set_text_align(&mut self, text_align: TextAlign) {
		self.text_align = text_align;
	}

	//==============================================================================
	/// 가로 정렬 반환.
	///
	/// # 돌려줌
	/// 지금 가로 정렬.
	//==============================================================================
	pub fn get_text_align(&self) -> TextAlign {
		self.text_align
	}

	//==============================================================================
	/// 글자 방향 설정. (원본 setTextDirection, Canvas2D direction 대응)
	/// - 문단의 방향이다. 글자 안의 순서(양방향 알고리즘)와 정렬 Start / End 의 왼쪽, 오른쪽이 이것을 따른다.
	/// - Inherit 는 Ltr 로 본다. (기본) Auto 는 문자열마다 처음 나오는 방향이 강한 글자로 정한다. 사용자가 쓴 글(닉네임 등)에 쓴다.
	///
	/// # 인자
	/// - `text_direction`: 글자 방향. (처음 Inherit)
	//==============================================================================
	pub fn set_text_direction(&mut self, text_direction: TextDirection) {
		self.text_direction = text_direction;
	}

	//==============================================================================
	/// 글자 방향 반환.
	///
	/// # 돌려줌
	/// 설정한 글자 방향. (Inherit, Auto 를 풀지 않은 그대로, 실제 방향은 resolve_text_direction)
	//==============================================================================
	pub fn get_text_direction(&self) -> TextDirection {
		self.text_direction
	}

	//==============================================================================
	/// 문자열의 실제 방향 계산. (Ltr 또는 Rtl, 원본 resolveTextDirection)
	///
	/// # 인자
	/// - `text`: Auto 일 때 방향을 볼 문자열.
	///
	/// # 돌려줌
	/// 설정이 Rtl 이면 Rtl, Auto 면 detect_text_direction(text), 그 밖(Inherit, Ltr)은 Ltr.
	//==============================================================================
	pub fn resolve_text_direction(&self, text: &str) -> TextDirection {
		match self.text_direction {
			TextDirection::Rtl => {
				TextDirection::Rtl
			}
			TextDirection::Auto => {
				detect_text_direction(text)
			}
			_ => {
				TextDirection::Ltr
			}
		}
	}

	//==============================================================================
	/// 실제 가로 정렬 계산. (Start / End 를 방향에 따라 Left / Right 로, 원본 resolveTextAlign)
	///
	/// # 인자
	/// - `text_align`: 풀 정렬.
	/// - `text_direction`: 글자 방향. (Rtl 만 오른쪽에서 왼쪽으로 본다)
	///
	/// # 돌려줌
	/// Start 는 Rtl 이면 Right, 아니면 Left. End 는 그 반대. 그 밖은 그대로.
	//==============================================================================
	pub fn resolve_text_align(&self, text_align: TextAlign, text_direction: TextDirection) -> TextAlign {
		let is_right_to_left = text_direction == TextDirection::Rtl;
		match text_align {
			TextAlign::Start => {
				if is_right_to_left {
					TextAlign::Right
				}
				else {
					TextAlign::Left
				}
			}
			TextAlign::End => {
				if is_right_to_left {
					TextAlign::Left
				}
				else {
					TextAlign::Right
				}
			}
			_ => {
				text_align
			}
		}
	}

	//==============================================================================
	/// 세로 기준선 설정.
	///
	/// # 인자
	/// - `text_baseline`: 세로 기준선. (처음 Alphabetic)
	//==============================================================================
	pub fn set_text_baseline(&mut self, text_baseline: TextBaseline) {
		self.text_baseline = text_baseline;
	}

	//==============================================================================
	/// 세로 기준선 반환.
	///
	/// # 돌려줌
	/// 지금 세로 기준선.
	//==============================================================================
	pub fn get_text_baseline(&self) -> TextBaseline {
		self.text_baseline
	}

	//==============================================================================
	/// 문자열 측정. (현재 폰트 문자열 기준)
	///
	/// # 인자
	/// - `text`: 잴 문자열.
	///
	/// # 돌려줌
	/// 잰 값. (픽셀, 지금 변환은 보지 않는다) 데스크탑에서 그릴 얼굴이 하나도 없으면 모두 0 이다.
	///
	/// # 예제
	/// 글 너비에 맞춘 이름표
	/// ```rust,no_run
	/// use vanilla::{Colors, Graphic, Rect, TextAlign, TextBaseline};
	///
	/// fn draw_label(graphic: &mut Graphic, text: &str) {
	/// 	graphic.set_font_string("20px sans-serif");
	/// 	let text_metrics = graphic.measure_text(text);
	/// 	let padding = 8.0;
	/// 	let box_width = text_metrics.width + padding * 2.0;
	/// 	let box_height = text_metrics.font_ascent + text_metrics.font_descent + padding * 2.0;
	/// 	graphic.set_fill_color(Colors::BLACK);
	/// 	graphic.draw_rect(Rect::create(20.0, 20.0, box_width, box_height));
	/// 	graphic.set_text_align(TextAlign::Left);
	/// 	graphic.set_text_baseline(TextBaseline::Top);
	/// 	graphic.set_fill_color(Colors::WHITE);
	/// 	graphic.draw_fill_text(text, 20.0 + padding, 20.0 + padding);
	/// }
	/// ```
	//==============================================================================
	pub fn measure_text(&self, text: &str) -> TextMetrics {
		let font_string = self.get_font_string();
		self.text_string_texture_cache.measure_text(font_string, text)
	}

	//==============================================================================
	/// 문자열 측정. (주어진 폰트 문자열 기준, 현재 폰트 문자열은 바꾸지 않는다)
	///
	/// # 인자
	/// - `font_string`: 잴 때 쓸 폰트 문자열. (Canvas2D font 꼴)
	/// - `text`: 잴 문자열.
	///
	/// # 돌려줌
	/// 잰 값. (픽셀, 지금 변환은 보지 않는다) 데스크탑에서 그릴 얼굴이 하나도 없으면 모두 0 이다.
	//==============================================================================
	pub fn measure_text_with_font_string(&self, font_string: &str, text: &str) -> TextMetrics {
		self.text_string_texture_cache.measure_text(font_string, text)
	}

	//==============================================================================
	/// 텍스트 베이크 스케일 양자화 단위 설정.
	/// - 기본 0.25. 확대 축소가 잦은 글자가 스케일마다 새로 구워지지 않게 묶는다.
	/// - 0 이면 양자화하지 않고 실제 스케일 그대로 굽는다.
	///
	/// # 인자
	/// - `text_bake_scale_step`: 양자화 단위. (0 미만은 0)
	//==============================================================================
	pub fn set_text_bake_scale_step(&mut self, text_bake_scale_step: f64) {
		self.geometry_cache_generation += 1;
		self.text_bake_scale_step = text_bake_scale_step.max(0.0);
	}

	//==============================================================================
	/// 텍스트 베이크 스케일 양자화 단위 반환.
	///
	/// # 돌려줌
	/// 양자화 단위. (처음 0.25)
	//==============================================================================
	pub fn get_text_bake_scale_step(&self) -> f64 {
		self.text_bake_scale_step
	}

	//==============================================================================
	/// 배율이 움직이는 노드의 텍스트 베이크 스케일 양자화 단위 설정. (기본 0.25)
	/// - 양자화 단위(set_text_bake_scale_step)가 0 일 때, 그리는 노드의 변환 배율이 지난 프레임과 다르면(확대 움직임, 팝업, 트윈, 카메라 확대)
	///   이 단위로 묶은 배율로 굽는다. 프레임마다 다른 배율로 새로 굽지 않는다.
	/// - 배율이 멈추면(지난 프레임과 같으면) 정확한 배율로 다시 구워 1:1 로 또렷하다.
	/// - 0 이면 움직이는 동안에도 묶지 않는다. (지금까지와 같다)
	///
	/// # 인자
	/// - `text_bake_motion_scale_step`: 배율이 움직이는 동안의 양자화 단위. (0 미만은 0)
	//==============================================================================
	pub fn set_text_bake_motion_scale_step(&mut self, text_bake_motion_scale_step: f64) {
		self.geometry_cache_generation += 1;
		self.text_bake_motion_scale_step = text_bake_motion_scale_step.max(0.0);
	}

	//==============================================================================
	/// 배율이 움직이는 노드의 텍스트 베이크 스케일 양자화 단위 반환.
	///
	/// # 돌려줌
	/// 배율이 움직이는 동안의 양자화 단위. (처음 0.25)
	//==============================================================================
	pub fn get_text_bake_motion_scale_step(&self) -> f64 {
		self.text_bake_motion_scale_step
	}

	//==============================================================================
	/// 지금 그리는 노드의 배율이 움직이는 중인지 설정. (NodeTree 가 정한다, 노드 밖에서 직접 그릴 때 부르는 쪽이 정할 수 있다)
	///
	/// # 인자
	/// - `is_text_bake_scale_moving`: 배율이 움직이는 중이면 true.
	//==============================================================================
	pub fn set_text_bake_scale_moving(&mut self, is_text_bake_scale_moving: bool) {
		self.is_text_bake_scale_moving = is_text_bake_scale_moving;
	}

	//==============================================================================
	/// 지금 그리는 노드의 배율이 움직이는 중인지 반환.
	///
	/// # 돌려줌
	/// 움직이는 중으로 정해져 있으면 true.
	//==============================================================================
	pub fn is_text_bake_scale_moving(&self) -> bool {
		self.is_text_bake_scale_moving
	}

	//==============================================================================
	/// 노드의 변환 배율이 지난 프레임과 달라 움직이는 중인지 셈해 정하고, 노드에 기억할 배율을 돌려준다. (NodeTree 가 push_transform 뒤에 부른다)
	/// - last_drawn_maximum_scale 은 그 노드를 지난번 그릴 때의 값이다. (0 이면 아직 모른다, 처음 그리는 노드는 움직이지 않는 것으로 본다)
	/// - 양자화 단위가 0 이 아니면 늘 묶어 굽으므로 셈하지 않고 받은 값을 그대로 돌려준다.
	///
	/// # 인자
	/// - `last_drawn_maximum_scale`: 그 노드를 지난번 그릴 때 돌려받은 배율. (0 이면 처음)
	///
	/// # 돌려줌
	/// 노드에 기억할 배율. (지금 변환의 가장 큰 배율, 양자화 단위가 0 이 아니거나 움직임 단위가 0 이면 받은 값 그대로)
	//==============================================================================
	pub fn update_text_bake_scale_moving(&mut self, last_drawn_maximum_scale: f64) -> f64 {
		if self.text_bake_scale_step > 0.0 || self.text_bake_motion_scale_step <= 0.0 {
			self.is_text_bake_scale_moving = false;
			return last_drawn_maximum_scale;
		}
		let maximum_scale = self.transform_matrix.get_maximum_scale();
		self.is_text_bake_scale_moving = last_drawn_maximum_scale > 0.0 && last_drawn_maximum_scale != maximum_scale;
		maximum_scale
	}

	//==============================================================================
	/// 텍스트 픽셀 스냅 설정.
	/// - 켜면 회전 / 기울임이 없는 변환에서 글자 쿼드의 왼쪽 위를 디바이스 픽셀 격자에 맞춘다.
	///
	/// # 인자
	/// - `is_text_pixel_snap_enabled`: true 면 글자를 디바이스 픽셀에 맞춘다. (처음 false)
	//==============================================================================
	pub fn set_text_pixel_snap_enabled(&mut self, is_text_pixel_snap_enabled: bool) {
		self.geometry_cache_generation += 1;
		self.is_text_pixel_snap_enabled = is_text_pixel_snap_enabled;
	}

	//==============================================================================
	/// 텍스트 픽셀 스냅 여부 반환.
	///
	/// # 돌려줌
	/// 픽셀 스냅이 켜져 있으면 true.
	//==============================================================================
	pub fn is_text_pixel_snap_enabled(&self) -> bool {
		self.is_text_pixel_snap_enabled
	}

	//==============================================================================
	/// 글자 안티앨리어싱 켬 / 끔. (원본 Graphic.setTextAntialiasEnabled)
	/// - 끄면 구운 글자의 알파를 문턱값 128 로 0 과 255 로 가르고 텍스처를 NEAREST 로 뽑는다. (도트 글꼴용)
	/// - 켜고 끈 다음에 굽는 글자부터 적용된다. 이미 구워 둔 글자는 그대로다.
	///
	/// # 인자
	/// - `is_text_antialias_enabled`: true 면 켠다. (처음 true)
	//==============================================================================
	pub fn set_text_antialias_enabled(&mut self, is_text_antialias_enabled: bool) {
		if self.text_string_texture_cache.is_text_antialias_on() == is_text_antialias_enabled {
			return;
		}
		self.break_geometry_record();
		self.text_string_texture_cache.set_text_antialias_enabled(is_text_antialias_enabled);
		self.geometry_cache_generation += 1;
	}

	//==============================================================================
	/// 글자 안티앨리어싱이 켜져 있는지. (원본 Graphic.isTextAntialiasEnabled)
	///
	/// # 돌려줌
	/// 켜져 있으면 true.
	//==============================================================================
	pub fn is_text_antialias_enabled(&self) -> bool {
		self.text_string_texture_cache.is_text_antialias_on()
	}

	//==============================================================================
	/// 글자를 그리는 방식 설정. (처음은 TextRenderMode::Bitmap, 이 뒤에 그리는 글부터 걸린다, 원본 setTextRenderMode)
	/// - 한 번 DistanceField 로 바꿔 두면 방식을 따로 정하지 않은(Inherit) 글자 컴포넌트가 모두 거리장으로 그린다. push_state, pop_state 에 든다.
	/// - 거리장은 채움과 바깥선을 다 그린다. 이모지처럼 제 색을 가진 글자는 거리장 방식에서도 그림으로 그린다.
	/// - 이때는 거리장을 쓰지 않고 구운 그림으로 그린다: 글자 안티앨리어싱을 끈 때, 셰이더를 바꿔 끼운 때.
	///
	/// # 인자
	/// - `text_render_mode`: 글자를 그리는 방식. (Inherit 면 바꾸지 않는다)
	///
	/// # 예제
	/// 모든 글자를 거리장으로 그리기
	/// ```rust,no_run
	/// use vanilla::{Color, Graphic, TextRenderMode};
	///
	/// fn draw_title(graphic: &mut Graphic) {
	/// 	graphic.set_text_render_mode(TextRenderMode::DistanceField);
	/// 	assert_eq!(graphic.get_text_render_mode(), TextRenderMode::DistanceField);
	/// 	graphic.push_state();
	/// 	graphic.translate(320.0, 180.0);
	/// 	graphic.rotate(0.1);
	/// 	graphic.scale(1.7, 1.7);
	/// 	graphic.set_font_string("24px default");
	/// 	graphic.set_fill_color(Color::white());
	/// 	graphic.draw_fill_text("Sharp at any scale", 0.0, 0.0);
	/// 	graphic.pop_state();
	/// }
	/// ```
	//==============================================================================
	pub fn set_text_render_mode(&mut self, text_render_mode: TextRenderMode) {
		if text_render_mode != TextRenderMode::Inherit {
			self.text_render_mode = text_render_mode;
		}
	}

	//==============================================================================
	/// 글자를 그리는 방식 반환.
	///
	/// # 돌려줌
	/// Bitmap 이나 DistanceField.
	//==============================================================================
	pub fn get_text_render_mode(&self) -> TextRenderMode {
		self.text_render_mode
	}

	//==============================================================================
	/// 거리장 글자의 획 굵기 설정. (처음은 0, 이 뒤에 그리는 글부터 걸린다, 유니티 TextMeshPro 의 Face Dilate 자리, 원본 setTextWeight)
	/// - 값은 획 굵기에 더하는 폭을 글자 크기에 대한 비율로 적은 것이다. 0.05 면 글자 크기의 5% 만큼 굵어지고(양옆이 반씩), 음수면 가늘어진다.
	///   비율이라 글자 크기와 화면 배율이 달라도 같은 느낌이다. 보통 굵기와 굵은 글꼴의 차이가 0.05 쯤이다.
	/// - 거리장으로 그리는 글자에만 걸린다. TextRenderMode::Bitmap 의 글자와 이모지처럼 제 색을 가진 글자는 그대로다.
	/// - 글자 사이와 줄바꿈은 바뀌지 않고 획만 바뀐다. 다시 굽지 않으므로 값을 프레임마다 움직여도 된다.
	/// - 바깥선(draw_stroke_text)도 양옆으로 반씩 굵어진다. 글자 아래에 바깥선을 깐 글자는 바깥선이 글자와 함께 밖으로 나가 보이는 바깥선 폭이 그대로다.
	///   음수로 바깥선 굵기의 반보다 많이 줄이면 글자와 바깥선 사이가 벌어진다.
	/// - 거리장이 담는 거리를 넘는 굵기는 한계에서 멈춘다. 굵기(부호 뺀 값)와 부드러움(set_text_softness)을 더한 값의 한계는 화면에 그려지는 글자 크기가
	///   16 픽셀이면 0.31, 32 픽셀이면 0.16, 64 픽셀이면 0.078, 128 픽셀이면 0.039 다. 0.036 까지는 어느 크기에서나 그대로 걸린다. (24 픽셀은 0.2, 48 픽셀은 0.1, 96 픽셀은 0.05)
	/// - push_state, pop_state 에 든다. 값을 따로 정하지 않은(None) 글자 컴포넌트가 이 값을 따른다.
	///
	/// # 인자
	/// - `text_weight`: 획 굵기에 더하는 폭. (글자 크기에 대한 비율, 유한한 수가 아니면 바꾸지 않는다)
	///
	/// # 예제
	/// 거리장 글자를 조금 굵게 그리기
	/// ```rust,no_run
	/// use vanilla::{Color, Graphic, TextRenderMode};
	///
	/// fn draw_title(graphic: &mut Graphic) {
	/// 	graphic.push_state();
	/// 	graphic.set_text_render_mode(TextRenderMode::DistanceField);
	/// 	graphic.set_text_weight(0.03);
	/// 	assert_eq!(graphic.get_text_weight(), 0.03);
	/// 	graphic.set_font_string("32px default");
	/// 	graphic.set_fill_color(Color::white());
	/// 	graphic.draw_fill_text("A little heavier", 40.0, 80.0);
	/// 	graphic.pop_state();
	/// }
	/// ```
	//==============================================================================
	pub fn set_text_weight(&mut self, text_weight: f64) {
		if text_weight.is_finite() {
			self.text_weight = text_weight;
		}
	}

	//==============================================================================
	/// 거리장 글자의 획 굵기 반환. (원본 getTextWeight)
	///
	/// # 돌려줌
	/// 획 굵기에 더하는 폭. (글자 크기에 대한 비율)
	//==============================================================================
	pub fn get_text_weight(&self) -> f64 {
		self.text_weight
	}

	//==============================================================================
	/// 거리장 글자의 가장자리 부드러움 설정. (처음은 0, 이 뒤에 그리는 글부터 걸린다, 유니티 TextMeshPro 의 Softness 자리, 원본 setTextSoftness)
	/// - 값은 가장자리가 비쳤다가 차오르는 폭에 더하는 폭을 글자 크기에 대한 비율로 적은 것이다. 0 이면 화면 화소 하나 폭으로 또렷하고,
	///   0.05 면 글자 크기의 5% 만큼 더 넓게 번진다. 가장자리의 가운데(반쯤 비치는 자리)는 움직이지 않아 획 굵기는 그대로다.
	/// - 폭이 획 굵기를 넘으면 획의 한가운데도 다 차지 않아 옅어진다.
	/// - 거리장으로 그리는 글자에만 걸리고 바깥선(draw_stroke_text)에도 걸린다. 다시 굽지 않으므로 값을 프레임마다 움직여도 된다.
	/// - 거리장이 담는 거리를 넘는 폭은 한계에서 멈춘다. 굵기를 먼저 걸고 남은 거리까지만 부드러워진다. (한계는 set_text_weight 에 적은 값)
	/// - push_state, pop_state 에 든다. 값을 따로 정하지 않은(None) 글자 컴포넌트가 이 값을 따른다.
	///
	/// # 인자
	/// - `text_softness`: 가장자리 폭에 더하는 폭. (글자 크기에 대한 비율, 음수는 0 으로, 유한한 수가 아니면 바꾸지 않는다)
	///
	/// # 예제
	/// 부드러운 그림자를 깔고 또렷한 글자를 얹기
	/// ```rust,no_run
	/// use vanilla::{Color, Graphic, TextRenderMode};
	///
	/// fn draw_title(graphic: &mut Graphic) {
	/// 	graphic.push_state();
	/// 	graphic.set_text_render_mode(TextRenderMode::DistanceField);
	/// 	graphic.set_font_string("bold 40px default");
	/// 	graphic.set_text_softness(0.08);
	/// 	graphic.set_fill_color(Color::create_from_bytes(48, 96, 192, 255));
	/// 	graphic.draw_fill_text("Soft shadow", 63.0, 183.0);
	/// 	graphic.set_text_softness(0.0);
	/// 	assert_eq!(graphic.get_text_softness(), 0.0);
	/// 	graphic.set_fill_color(Color::white());
	/// 	graphic.draw_fill_text("Soft shadow", 60.0, 180.0);
	/// 	graphic.pop_state();
	/// }
	/// ```
	//==============================================================================
	pub fn set_text_softness(&mut self, text_softness: f64) {
		if text_softness.is_finite() {
			self.text_softness = text_softness.max(0.0);
		}
	}

	//==============================================================================
	/// 거리장 글자의 가장자리 부드러움 반환. (원본 getTextSoftness)
	///
	/// # 돌려줌
	/// 가장자리 폭에 더하는 폭. (글자 크기에 대한 비율)
	//==============================================================================
	pub fn get_text_softness(&self) -> f64 {
		self.text_softness
	}

	//==============================================================================
	/// 텍스트 베이크 스케일 계산. (현재 변환 행렬 기반, 양자화 단위는 set_text_bake_scale_step)
	///
	/// # 돌려줌
	/// 지금 변환의 가장 큰 배율을 양자화 단위로 반올림한 값. (0.25 ~ 8 로 자른다, 단위가 0 이고 움직이는 중이면 움직임 단위로, 둘 다 0 이면 반올림하지 않는다)
	//==============================================================================
	pub fn calculate_text_bake_scale(&self) -> f64 {
		let maximum_scale = self.transform_matrix.get_maximum_scale();
		let mut text_bake_scale_step = self.get_text_bake_scale_step();
		if text_bake_scale_step <= 0.0 && self.is_text_bake_scale_moving() {
			text_bake_scale_step = self.get_text_bake_motion_scale_step();
		}
		let quantized_scale = if text_bake_scale_step > 0.0 {
			(maximum_scale / text_bake_scale_step).round() * text_bake_scale_step
		}
		else {
			maximum_scale
		};
		math::clamp(quantized_scale, 0.25, MAXIMUM_TEXT_BAKE_SCALE)
	}

	//==============================================================================
	/// 글 배치 엔트리를 정렬/베이스라인에 맞춰 글리프 쿼드로 출력.
	/// - 문자열을 통째로 구웠을 때의 사각형 자리(픽셀 스냅 포함)를 셈하고, 그 안의 글리프 사각형을 아틀라스에서 뽑아 그린다.
	/// - text_direction 은 정렬 Start / End 를 가를 방향이다. (Ltr 또는 Rtl, 원본 drawTextEntry 의 textDirection)
	///
	/// # 인자
	/// - `entry`: 글 배치 엔트리. (TextStringTextureCache::get_entry)
	/// - `x`: 기준 x. (가로 정렬의 기준점, 픽셀)
	/// - `y`: 기준 y. (세로 기준선의 기준점, 픽셀)
	/// - `color`: 곱할 색. (None 이면 흰색, 구운 그대로)
	/// - `text_direction`: 정렬 Start, End 를 가를 방향.
	//==============================================================================
	pub fn draw_text_entry(&mut self, entry: TextEntry, x: f64, y: f64, color: Option<Color>, text_direction: TextDirection) {
		// 기하 캐시를 적는 중이면 글 명령 하나로 적는다. (변환만 바뀌면 글리프 쿼드 그리기를 다시 불러 픽셀 스냅까지 같게 셈한다)
		if self.geometry_capture_target.is_none() {
			let matrix = self.transform_matrix;
			let global_alpha = self.global_alpha;
			let image_tint_color = self.image_tint_color;
			let text_align = self.text_align;
			let text_baseline = self.text_baseline;
			let text_weight = self.text_weight;
			let text_softness = self.text_softness;
			if let Some(geometry_cache) = self.geometry_active_cache.as_mut() {
				let command_index = geometry_cache.acquire_command(GeometryCommandType::Text);
				let geometry_command = &mut geometry_cache.command_list[command_index];
				geometry_command.entry = Some(entry.clone());
				geometry_command.position_x = x;
				geometry_command.position_y = y;
				geometry_command.color = color;
				geometry_command.text_direction = text_direction;
				geometry_command.text_align = text_align;
				geometry_command.text_baseline = text_baseline;
				geometry_command.text_weight = text_weight;
				geometry_command.text_softness = text_softness;
				geometry_command.tint_color = image_tint_color;
				Graphic::check_geometry_translatable(geometry_cache, matrix, global_alpha);
				self.geometry_capture_target = Some(command_index);
				self.write_text_entry_quads(&entry, x, y, color, text_direction);
				self.geometry_capture_target = None;
				return;
			}
		}
		self.write_text_entry_quads(&entry, x, y, color, text_direction);
	}

	//==============================================================================
	/// 글 배치 엔트리의 글리프 쿼드를 그리기. (draw_text_entry 의 몸통, 기하 캐시가 변환만 바뀐 글을 다시 그릴 때도 부른다, 원본 writeTextEntryQuads)
	//==============================================================================
	fn write_text_entry_quads(&mut self, entry: &TextEntry, x: f64, y: f64, color: Option<Color>, text_direction: TextDirection) {
		// 가로 정렬 오프셋.
		let text_align = self.resolve_text_align(self.get_text_align(), text_direction);
		let align_offset = match text_align {
			TextAlign::Center => {
				-entry.advance_width / 2.0
			}
			TextAlign::Right => {
				-entry.advance_width
			}
			_ => {
				0.0
			}
		};

		// 요청 베이스라인 → 알파벳 베이스라인 오프셋.
		let text_baseline = self.get_text_baseline();
		let baseline_offset = match text_baseline {
			TextBaseline::Top => {
				entry.font_ascent
			}
			TextBaseline::Hanging => {
				entry.font_ascent * 0.8
			}
			TextBaseline::Middle => {
				(entry.font_ascent - entry.font_descent) / 2.0
			}
			TextBaseline::Ideographic | TextBaseline::Bottom => {
				-entry.font_descent
			}
			TextBaseline::Alphabetic => {
				0.0
			}
		};

		let mut quad_x = x + align_offset - entry.pen_offset_x;
		let mut quad_y = y + baseline_offset - entry.baseline_offset_y;

		// 픽셀 스냅. (회전 / 기울임이 없을 때만, 쿼드의 왼쪽 위를 디바이스 픽셀에 맞춘다)
		let is_text_pixel_snap_enabled = self.is_text_pixel_snap_enabled();
		let transform_matrix = self.transform_matrix;
		if is_text_pixel_snap_enabled && transform_matrix.b == 0.0 && transform_matrix.c == 0.0 && transform_matrix.a > 0.0 && transform_matrix.d > 0.0 {
			let device_point = transform_matrix.transform_point(quad_x, quad_y);
			quad_x += (device_point.x.round() - device_point.x) / transform_matrix.a;
			quad_y += (device_point.y.round() - device_point.y) / transform_matrix.d;
		}

		// 글리프 사각형을 문자열 사각형 자리에 놓아 그린다. (같은 아틀라스 장의 글리프는 한 번에 넘겨 묶음에 들어간다)
		let white_color = self.get_white_color();
		let draw_color = color.unwrap_or(white_color);
		if let Some(glyph_distance_ranges) = entry.glyph_distance_ranges.clone() {
			self.write_distance_field_text_quads(entry, &glyph_distance_ranges, quad_x, quad_y, draw_color);
			return;
		}
		let maximum_float_count = VERTEX_CAPACITY * FLOATS_PER_VERTEX - 6 * FLOATS_PER_VERTEX;
		let mut float_count = 0;
		let mut run_texture: Option<GlTexture> = None;
		for (glyph_texture, glyph_rect) in entry.glyph_textures.iter().zip(entry.glyph_rects.iter()) {
			if let Some(texture) = run_texture {
				if float_count > 0 && (texture != *glyph_texture || float_count > maximum_float_count) {
					self.draw_vertices(float_count / FLOATS_PER_VERTEX, texture, draw_color);
					float_count = 0;
				}
			}
			run_texture = Some(*glyph_texture);
			float_count = self.write_quad(float_count, quad_x + glyph_rect[0], quad_y + glyph_rect[1], quad_x + glyph_rect[2], quad_y + glyph_rect[3], glyph_rect[4], glyph_rect[5], glyph_rect[6], glyph_rect[7]);
		}
		if let Some(texture) = run_texture {
			if float_count > 0 {
				self.draw_vertices(float_count / FLOATS_PER_VERTEX, texture, draw_color);
			}
		}
	}

	//==============================================================================
	/// 거리장 글 엔트리의 글리프 쿼드를 그리기. (write_text_entry_quads 가 자리를 셈한 뒤 부른다, 원본 writeDistanceFieldTextQuads)
	/// - 거리장 장의 글리프는 틴트 자리에 거리장이 담는 거리와 굵기, 부드러움을 걸고, 원래 틴트는 글자 색에 미리 셈해 그린다. (흰 글자에 틴트를 섞은 것과 같은 식)
	/// - 굵기와 부드러움은 정점에 싣는 값이라 글자마다 달라도 한 묶음으로 나가고, 바뀌어도 다시 굽지 않는다. 굵기는 획의 양옆이 반씩 나눠 가진다.
	/// - 제 색을 가진 글리프(담는 거리가 0)는 그림과 같은 길로 그린다.
	//==============================================================================
	fn write_distance_field_text_quads(&mut self, entry: &TextEntry, glyph_distance_ranges: &[[f64; 2]], quad_x: f64, quad_y: f64, draw_color: Color) {
		let image_tint_color = self.image_tint_color;
		let mut distance_field_color = draw_color;
		if let Some(image_tint_color) = image_tint_color {
			distance_field_color.red *= 1.0 + (image_tint_color.red - 1.0) * image_tint_color.alpha;
			distance_field_color.green *= 1.0 + (image_tint_color.green - 1.0) * image_tint_color.alpha;
			distance_field_color.blue *= 1.0 + (image_tint_color.blue - 1.0) * image_tint_color.alpha;
		}
		let edge_offset = self.text_weight * 0.5 * entry.font_distance_range;
		let tint_alpha = DISTANCE_FIELD_TINT_ALPHA - self.text_softness * entry.font_distance_range;
		let maximum_float_count = VERTEX_CAPACITY * FLOATS_PER_VERTEX - 6 * FLOATS_PER_VERTEX;
		let mut glyph_index = 0;
		while glyph_index < entry.glyph_textures.len() {
			// 같은 장의 글리프를 한 번에 넘긴다. (장이 같으면 담는 거리도 같다)
			let texture = entry.glyph_textures[glyph_index];
			let [range_x, range_y] = glyph_distance_ranges[glyph_index];
			let mut float_count = 0;
			while glyph_index < entry.glyph_textures.len() && entry.glyph_textures[glyph_index] == texture && float_count <= maximum_float_count {
				let glyph_rect = &entry.glyph_rects[glyph_index];
				float_count = self.write_quad(float_count, quad_x + glyph_rect[0], quad_y + glyph_rect[1], quad_x + glyph_rect[2], quad_y + glyph_rect[3], glyph_rect[4], glyph_rect[5], glyph_rect[6], glyph_rect[7]);
				glyph_index += 1;
			}
			if range_x > 0.0 {
				self.image_tint_color = Some(Color::create(range_x, range_y, edge_offset, tint_alpha));
				self.draw_vertices(float_count / FLOATS_PER_VERTEX, texture, distance_field_color);
			}
			else {
				self.image_tint_color = image_tint_color;
				self.draw_vertices(float_count / FLOATS_PER_VERTEX, texture, draw_color);
			}
		}
		self.image_tint_color = image_tint_color;
	}

	//==============================================================================
	/// 텍스트 채움 출력. (Canvas2D fillText 대응)
	/// - set_fill_color() / set_font_string() / set_text_align() / set_text_baseline()
	///
	/// # 인자
	/// - `text`: 그릴 문자열. (빈 글이면 그리지 않는다)
	/// - `x`: 기준 x. (set_text_align 의 기준점, 픽셀)
	/// - `y`: 기준 y. (set_text_baseline 의 기준점, 픽셀)
	//==============================================================================
	pub fn draw_fill_text(&mut self, text: &str, x: f64, y: f64) {
		if text.is_empty() {
			return;
		}

		// 글자는 흰색으로 굽고 그릴 때 색을 곱한다.
		let fill_color = self.get_fill_color();
		let text_direction = self.resolve_text_direction(text);
		let entry = self.find_text_entry(TextDrawKind::Fill, text, 0.0, text_direction);
		if let Some(entry) = entry {
			self.draw_text_entry(entry, x, y, Some(fill_color), text_direction);
		}
	}

	//==============================================================================
	/// 텍스트 외곽선 출력. (Canvas2D strokeText 대응)
	/// - set_stroke_color() / set_font_string() / set_text_align() / set_text_baseline()
	///
	/// # 인자
	/// - `text`: 그릴 문자열. (빈 글이면 그리지 않는다)
	/// - `x`: 기준 x. (set_text_align 의 기준점, 픽셀)
	/// - `y`: 기준 y. (set_text_baseline 의 기준점, 픽셀)
	/// - `line_width`: 외곽선 두께. (픽셀)
	//==============================================================================
	pub fn draw_stroke_text(&mut self, text: &str, x: f64, y: f64, line_width: f64) {
		if text.is_empty() {
			return;
		}

		let stroke_color = self.get_stroke_color();
		let text_direction = self.resolve_text_direction(text);
		let entry = self.find_text_entry(TextDrawKind::Stroke, text, line_width, text_direction);
		if let Some(entry) = entry {
			self.draw_text_entry(entry, x, y, Some(stroke_color), text_direction);
		}
	}

	//==============================================================================
	/// 지금 글자 그리는 방식으로 글 배치 엔트리 받기. (거리장을 쓸 수 없는 때는 구운 그림으로, 원본 findTextEntry)
	//==============================================================================
	fn find_text_entry(&mut self, text_draw_kind: TextDrawKind, text: &str, line_width: f64, text_direction: TextDirection) -> Option<TextEntry> {
		if self.text_render_mode == TextRenderMode::DistanceField && self.shader_program_override.is_none() && self.text_string_texture_cache.is_text_antialias_on() {
			let distance_field_scale = self.text_string_texture_cache.calculate_distance_field_scale(&self.font_string, self.transform_matrix.get_maximum_scale());
			if distance_field_scale > 0.0 {
				return self.get_text_entry_with_distance_field(text_draw_kind, text, line_width, distance_field_scale, text_direction, true);
			}
		}
		let bake_scale = self.calculate_text_bake_scale();
		self.get_text_entry(text_draw_kind, text, line_width, bake_scale, text_direction)
	}

	//==============================================================================
	/// 현재 폰트 문자열로 구운 문자열 반환. (없으면 굽는다)
	//==============================================================================
	fn get_text_entry(&mut self, text_draw_kind: TextDrawKind, text: &str, line_width: f64, bake_scale: f64, text_direction: TextDirection) -> Option<TextEntry> {
		self.get_text_entry_with_distance_field(text_draw_kind, text, line_width, bake_scale, text_direction, false)
	}

	//==============================================================================
	/// 현재 폰트 문자열로 구운 문자열 반환. (get_text_entry 에 거리장으로 구울지를 더한 것)
	//==============================================================================
	fn get_text_entry_with_distance_field(&mut self, text_draw_kind: TextDrawKind, text: &str, line_width: f64, bake_scale: f64, text_direction: TextDirection, is_distance_field: bool) -> Option<TextEntry> {
		let shaping_direction = text_direction.to_shaping_direction();
		if !self.text_string_texture_cache.has_pending_deleted_textures() {
			if let Some(entry) = self.text_string_texture_cache.find_entry(text_draw_kind, text, &self.font_string, line_width, bake_scale, shaping_direction, is_distance_field) {
				return Some(entry);
			}
		}

		// 버릴 아틀라스 장 텍스처는 쌓아 둔 묶음이 쓸 수 있어 묶음을 먼저 내보내고 지운다. (원본 beforeTextureOverwrite)
		// 새 글리프는 장의 빈 칸에만 올리므로 묶음을 내보내지 않는다. (올리며 텍스처를 묶는 것은 상태 캐시를 거친다)
		if self.text_string_texture_cache.has_pending_deleted_textures() {
			self.flush_batch();
			self.text_string_texture_cache.delete_pending_textures(&self.gl);
		}
		let entry = self.text_string_texture_cache.get_entry_with_distance_field(&self.gl, text_draw_kind, text, &self.font_string, line_width, bake_scale, shaping_direction, is_distance_field);
		if self.text_string_texture_cache.has_pending_deleted_textures() {
			self.flush_batch();
			self.text_string_texture_cache.delete_pending_textures(&self.gl);
		}
		entry
	}

	//==============================================================================
	/// 출력 영역 제한 시작.
	/// - 스텐실 버퍼 기반이라 회전/스케일이 걸린 영역도 정확히 잘린다.
	/// - round_size 를 주면 둥근 사각형으로 잘린다.
	/// - 상태를 push_state 로 쌓으므로 end_clip_rect 와 짝을 맞춰 부른다. (end_clip_rect 가 pop_state 로 되돌린다) 겹쳐 걸면 교집합으로 잘린다.
	///
	/// # 인자
	/// - `rect`: 자를 사각형. (지금 변환 기준, 픽셀)
	/// - `round_size`: 모서리 반지름. (0 이하면 네모)
	///
	/// # 예제
	/// 둥근 칸 안에만 원 그리기
	/// ```rust,no_run
	/// use vanilla::{Colors, Graphic, Rect, Vector2};
	///
	/// fn draw(graphic: &mut Graphic) {
	/// 	graphic.begin_clip_rect(Rect::create(100.0, 100.0, 200.0, 100.0), 12.0);
	/// 	graphic.set_fill_color(Colors::WHITE);
	/// 	graphic.draw_circle(Vector2::create(100.0, 100.0), 80.0);
	/// 	graphic.end_clip_rect();
	/// }
	/// ```
	//==============================================================================
	pub fn begin_clip_rect(&mut self, rect: Rect, round_size: f64) {
		self.break_geometry_record();
		// 상태 저장. (Canvas2D save 대응)
		self.push_state();

		// 디바이스 픽셀 경계 상자. (네 꼭짓점을 옮긴 것, 거르기와 셰이더 자르기에 쓴다)
		let matrix = self.transform_matrix;
		let left_x = rect.position.x;
		let top_y = rect.position.y;
		let right_x = left_x + rect.size.x;
		let bottom_y = top_y + rect.size.y;
		let corner_list: [(f64, f64); 4] = [(left_x, top_y), (right_x, top_y), (left_x, bottom_y), (right_x, bottom_y)];
		let mut minimum_x = f64::MAX;
		let mut minimum_y = f64::MAX;
		let mut maximum_x = f64::MIN;
		let mut maximum_y = f64::MIN;
		for (corner_x, corner_y) in corner_list {
			let transformed_x = matrix.a * corner_x + matrix.c * corner_y + matrix.e;
			let transformed_y = matrix.b * corner_x + matrix.d * corner_y + matrix.f;
			minimum_x = minimum_x.min(transformed_x);
			minimum_y = minimum_y.min(transformed_y);
			maximum_x = maximum_x.max(transformed_x);
			maximum_y = maximum_y.max(transformed_y);
		}

		// 축에 맞는 각진 사각형은 스텐실 대신 셰이더로 자른다. (묶음을 끊지 않는다, 유니티 RectMask2D 와 같은 꼴)
		// 돌아갔거나 둥근 자르기, 화소 가운데 기준과 스텐실 결과가 갈릴 수 있는 경계는 스텐실로 자른다. 바깥 셰이더 자르기는 그 안에서도 그대로 걸린다.
		let is_axis_aligned = (matrix.b == 0.0 && matrix.c == 0.0) || (matrix.a == 0.0 && matrix.d == 0.0);
		let mut is_shader_clip = false;
		let mut shader_minimum_x = minimum_x;
		let mut shader_minimum_y = minimum_y;
		let mut shader_maximum_x = maximum_x;
		let mut shader_maximum_y = maximum_y;
		if round_size <= 0.0 && is_axis_aligned {
			if self.is_framebuffer_multisampled() {
				// 멀티샘플 화면에서 스텐실은 샘플마다 걸려 화소 사이 경계가 반쯤 칠해진다. 경계가 화소 경계에 놓일 때만 화소 가운데 기준과 같다. (반올림은 원본 Math.round 와 같게)
				shader_minimum_x = (minimum_x + 0.5).floor();
				shader_minimum_y = (minimum_y + 0.5).floor();
				shader_maximum_x = (maximum_x + 0.5).floor();
				shader_maximum_y = (maximum_y + 0.5).floor();
				is_shader_clip = (shader_minimum_x - minimum_x).abs() < CLIP_EDGE_EPSILON && (shader_minimum_y - minimum_y).abs() < CLIP_EDGE_EPSILON && (shader_maximum_x - maximum_x).abs() < CLIP_EDGE_EPSILON && (shader_maximum_y - maximum_y).abs() < CLIP_EDGE_EPSILON;
			}
			else {
				// 샘플이 하나면 스텐실도 화소 가운데로 고른다. 가운데에 딱 걸친 경계(동점 규칙이 기기마다 다를 수 있다)만 스텐실로 둔다.
				is_shader_clip = !is_clip_edge_on_pixel_center(minimum_x) && !is_clip_edge_on_pixel_center(minimum_y) && !is_clip_edge_on_pixel_center(maximum_x) && !is_clip_edge_on_pixel_center(maximum_y);
			}
		}
		let mut clip_entry = ClipEntry {
			rect,
			round_size,
			transform_matrix: matrix,
			is_shader_clip,
			is_shader_clip_active: is_shader_clip,
			shader_clip_rect: [shader_minimum_x as f32, shader_minimum_y as f32, shader_maximum_x as f32, shader_maximum_y as f32],
			shader_clip_slot: 0,
			shader_clip_slot_generation: -1,
			cull_minimum_x: minimum_x,
			cull_minimum_y: minimum_y,
			cull_maximum_x: maximum_x,
			cull_maximum_y: maximum_y,
			previous_clip_state_serial: self.clip_state_serial,
		};
		if let Some(parent_entry) = self.clip_stack.last() {
			clip_entry.cull_minimum_x = parent_entry.cull_minimum_x.max(minimum_x);
			clip_entry.cull_minimum_y = parent_entry.cull_minimum_y.max(minimum_y);
			clip_entry.cull_maximum_x = parent_entry.cull_maximum_x.min(maximum_x);
			clip_entry.cull_maximum_y = parent_entry.cull_maximum_y.min(maximum_y);
			if parent_entry.is_shader_clip_active {
				let parent_rect = parent_entry.shader_clip_rect;
				clip_entry.is_shader_clip_active = true;
				clip_entry.shader_clip_rect = parent_rect;
				clip_entry.shader_clip_slot = parent_entry.shader_clip_slot;
				clip_entry.shader_clip_slot_generation = parent_entry.shader_clip_slot_generation;
				if is_shader_clip {
					clip_entry.shader_clip_rect = [(parent_rect[0] as f64).max(shader_minimum_x) as f32, (parent_rect[1] as f64).max(shader_minimum_y) as f32, (parent_rect[2] as f64).min(shader_maximum_x) as f32, (parent_rect[3] as f64).min(shader_maximum_y) as f32];
					clip_entry.shader_clip_slot_generation = -1;
				}
			}
		}
		self.clip_stack.push(clip_entry);
		self.clip_state_serial_counter += 1;
		self.clip_state_serial = self.clip_state_serial_counter;
		self.apply_shader_clip_from_stack();
		if is_shader_clip {
			return;
		}

		// 클리핑 전에 쌓인 것을 먼저 그린다. (스텐실 상태가 바뀌기 전)
		self.flush_batch();
		self.clear_written_stencil();
		let previous_stencil_clip_depth = self.stencil_clip_depth;
		self.stencil_clip_depth += 1;
		unsafe {
			if previous_stencil_clip_depth == 0 {
				crate::core::glstatecache::enable(&self.gl, glow::STENCIL_TEST);
			}

			// 스텐실에 클립 영역 기록. (색상 출력 없이 INCR)
			crate::core::glstatecache::color_mask(&self.gl, false, false, false, false);
			crate::core::glstatecache::stencil_func(&self.gl, glow::ALWAYS, 0, 0xFF);
			crate::core::glstatecache::stencil_op(&self.gl, glow::KEEP, glow::KEEP, glow::INCR);
		}
		self.batch_suspend_depth += 1;
		if round_size > 0.0 {
			self.draw_round_rect(rect, round_size);
		}
		else {
			self.draw_rect(rect);
		}
		self.batch_suspend_depth -= 1;
		unsafe {
			crate::core::glstatecache::color_mask(&self.gl, true, true, true, true);
			crate::core::glstatecache::stencil_op(&self.gl, glow::KEEP, glow::KEEP, glow::KEEP);
			crate::core::glstatecache::stencil_func(&self.gl, glow::EQUAL, self.stencil_clip_depth, 0xFF);
		}
	}

	//==============================================================================
	/// 투명도 층 시작. (CSS opacity, 어도비 투명도 묶음처럼 end_opacity_layer 까지 그린 것을 따로 칸에 모았다가 지금 전역 알파로 한 번에 얹는다)
	/// - 층 안의 그림은 서로 겹친 자리가 비치지 않는다. (노드마다 투명도를 곱해 따로 얹으면 겹친 자리에서 아래 그림이 비친다)
	/// - 층 안은 전역 알파 1 에서 시작한다. 층 칸은 화면과 같은 크기의 RGBA8 이고 깊이를 비우고 스텐실을 지금 자르기 깊이로 채워 둬 층 안의 자르기와 3D 패스(run_external_pass 의 is_depth_cleared 거짓)도 그대로 된다.
	///   바깥 자르기는 얹을 때 걸린다. 층은 겹쳐 열 수 있다. 칸을 지을 수 없으면 층 없이 그대로 그린다.
	/// - NodeTree 는 set_opacity_layer 를 켠 노드의 투명도가 1 보다 작으면 그 노드와 자손을 층으로 그린다.
	///
	/// # 예제
	/// 겹친 두 사각형을 묶어 반투명하게 (겹친 자리에서 아래 사각형이 비치지 않는다)
	/// ```rust,no_run
	/// use vanilla::{Graphic, Rect};
	///
	/// fn draw(graphic: &mut Graphic) {
	/// 	graphic.push_state();
	/// 	graphic.set_global_alpha(0.5);
	/// 	graphic.begin_opacity_layer();
	/// 	graphic.set_fill_color("#ff0000");
	/// 	graphic.draw_rect(Rect::create(100.0, 100.0, 200.0, 100.0));
	/// 	graphic.set_fill_color("#0000ff");
	/// 	graphic.draw_rect(Rect::create(200.0, 150.0, 200.0, 100.0));
	/// 	graphic.end_opacity_layer();
	/// 	graphic.pop_state();
	/// }
	/// ```
	//==============================================================================
	pub fn begin_opacity_layer(&mut self) {
		self.break_geometry_record();
		self.flush_batch();
		let previous_framebuffer = read_framebuffer_binding(&self.gl);
		let global_alpha = self.global_alpha;
		let target = match self.acquire_opacity_layer_target(previous_framebuffer) {
			Ok(target) => {
				Some(target)
			}
			Err(error) => {
				eprintln!("Graphic: opacity layer failed: {}", error);
				None
			}
		};
		if let Some(target) = &target {
			let clip_depth = self.stencil_clip_depth;
			unsafe {
				crate::core::glstatecache::bind_framebuffer(&self.gl, glow::FRAMEBUFFER, Some(target.framebuffer));
				crate::core::glstatecache::color_mask(&self.gl, true, true, true, true);
				crate::core::glstatecache::stencil_mask(&self.gl, 0xFF);
				crate::core::glstatecache::depth_mask(&self.gl, true);
				self.gl.clear_buffer_f32_slice(glow::COLOR, 0, &[0.0, 0.0, 0.0, 0.0]);
				// 깊이는 1 로, 스텐실은 지금 자르기 깊이로 비운다. (지난 층의 깊이가 남으면 층 안의 깊이를 비우지 않는 3D 패스가 가려진다, 원본 clearBufferfi)
				self.gl.clear_buffer_depth_stencil(glow::DEPTH_STENCIL, 0, 1.0, clip_depth);
			}
			self.global_alpha = 1.0;
		}
		self.opacity_layer_stack.push(OpacityLayer {
			target,
			previous_framebuffer,
			global_alpha,
		});
	}

	//==============================================================================
	/// 투명도 층 끝. (begin_opacity_layer 뒤에 그린 것을 앞 프레임버퍼에 층을 열 때의 전역 알파로 얹는다)
	//==============================================================================
	pub fn end_opacity_layer(&mut self) {
		let opacity_layer = match self.opacity_layer_stack.pop() {
			Some(opacity_layer) => {
				opacity_layer
			}
			None => {
				return;
			}
		};
		self.flush_batch();
		self.global_alpha = opacity_layer.global_alpha;
		let target = match opacity_layer.target {
			Some(target) => {
				target
			}
			None => {
				return;
			}
		};
		unsafe {
			crate::core::glstatecache::bind_framebuffer(&self.gl, glow::FRAMEBUFFER, opacity_layer.previous_framebuffer);
		}

		// 층 칸을 단위 행렬, 흰색, 틴트 없이 source-over 로 얹는다. (칸은 화면과 같은 크기라 디바이스 픽셀 그대로 짚는다, 텍스처는 아래가 0 행)
		let viewport_width = self.applied_viewport_width as f64;
		let viewport_height = self.applied_viewport_height as f64;
		let transform_matrix = self.transform_matrix;
		let image_tint_color = self.image_tint_color;
		let blend_mode = self.blend_mode;
		self.transform_matrix = TransformMatrix::identity();
		self.image_tint_color = None;
		self.set_blend_mode(BlendMode::Normal);
		let vertex_count = self.write_quad(0, 0.0, 0.0, viewport_width, viewport_height, 0.0, 1.0, 1.0, 0.0) / FLOATS_PER_VERTEX;
		let white_color = self.white_color;
		self.batch_suspend_depth += 1;
		self.draw_vertices(vertex_count, target.texture, white_color);
		self.batch_suspend_depth -= 1;
		self.set_blend_mode(blend_mode);
		self.transform_matrix = transform_matrix;
		self.image_tint_color = image_tint_color;
		self.opacity_layer_target_pool.push(target);
	}

	//==============================================================================
	/// 투명도 층 칸 꺼내기. (모아 둔 것에서 화면 크기와 같은 것, 없으면 짓는다)
	//==============================================================================
	fn acquire_opacity_layer_target(&mut self, framebuffer: Option<GlFramebuffer>) -> Result<OpacityLayerTarget, String> {
		let viewport_width = self.applied_viewport_width;
		let viewport_height = self.applied_viewport_height;
		while let Some(target) = self.opacity_layer_target_pool.pop() {
			if target.width == viewport_width && target.height == viewport_height {
				return Ok(target);
			}
			self.destroy_opacity_layer_target(target);
		}
		let texture = self.create_offscreen_texture("GraphicOpacityLayer", TextureFormat::Rgba8Unorm, viewport_width, viewport_height)?;
		let stencil_renderbuffer = self.gl.create_device_surface(&SurfaceDescriptor { label: "GraphicOpacityLayerStencil", format: TextureFormat::Depth24Stencil8, size: [viewport_width as u32, viewport_height as u32], sample_count: 1 })?;
		let target_framebuffer = self.gl.create_device_render_target(&RenderTargetDescriptor { label: "GraphicOpacityLayer", colors: &[Some(RenderTargetAttachment::new_plane(texture))], depth_stencil: Some(RenderTargetAttachment::Surface(stencil_renderbuffer)), resolve_source: None })?;
		let check_result = self.gl.check_device_render_target(target_framebuffer);
		unsafe {
			crate::core::glstatecache::bind_framebuffer(&self.gl, glow::FRAMEBUFFER, framebuffer);
		}
		let target = OpacityLayerTarget {
			texture,
			framebuffer: target_framebuffer,
			stencil_renderbuffer,
			width: viewport_width,
			height: viewport_height,
		};
		if let Err(error) = check_result {
			self.destroy_opacity_layer_target(target);
			return Err(error);
		}
		Ok(target)
	}

	//==============================================================================
	/// 투명도 층 칸 지우기.
	//==============================================================================
	fn destroy_opacity_layer_target(&self, target: OpacityLayerTarget) {
		self.gl.delete_device_render_target(target.framebuffer);
		self.gl.delete_device_surface(target.stencil_renderbuffer);
		self.gl.delete_device_texture(target.texture);
	}

	//==============================================================================
	/// 출력 영역 제한 종료.
	//==============================================================================
	pub fn end_clip_rect(&mut self) {
		self.break_geometry_record();
		let clip_entry = match self.clip_stack.pop() {
			Some(clip_entry) => {
				clip_entry
			}
			None => {
				return;
			}
		};
		self.clip_state_serial = clip_entry.previous_clip_state_serial;

		// 셰이더 자르기는 바깥 자르기로 돌아가기만 한다. (묶음을 끊지 않는다)
		if clip_entry.is_shader_clip {
			self.apply_shader_clip_from_stack();
			self.pop_state();
			return;
		}

		// 클립 안에서 모아 둔 것을 먼저 내보낸다.
		self.flush_batch();

		// 기록 시점의 변환 행렬로 같은 영역을 DECR 해 스텐실 원복.
		// (begin 과 end 사이에 변환이 바뀌었을 수 있으므로 스냅샷 사용)
		self.transform_matrix = clip_entry.transform_matrix;
		unsafe {
			crate::core::glstatecache::color_mask(&self.gl, false, false, false, false);
			crate::core::glstatecache::stencil_func(&self.gl, glow::ALWAYS, 0, 0xFF);
			crate::core::glstatecache::stencil_op(&self.gl, glow::KEEP, glow::KEEP, glow::DECR);
		}
		self.batch_suspend_depth += 1;
		if clip_entry.round_size > 0.0 {
			self.draw_round_rect(clip_entry.rect, clip_entry.round_size);
		}
		else {
			self.draw_rect(clip_entry.rect);
		}
		self.batch_suspend_depth -= 1;
		unsafe {
			crate::core::glstatecache::color_mask(&self.gl, true, true, true, true);
			crate::core::glstatecache::stencil_op(&self.gl, glow::KEEP, glow::KEEP, glow::KEEP);

			self.stencil_clip_depth -= 1;
			if self.stencil_clip_depth == 0 {
				crate::core::glstatecache::disable(&self.gl, glow::STENCIL_TEST);
			}
			else {
				crate::core::glstatecache::stencil_func(&self.gl, glow::EQUAL, self.stencil_clip_depth, 0xFF);
			}
		}
		self.apply_shader_clip_from_stack();

		// 상태 복원. (Canvas2D restore 대응)
		self.pop_state();
	}

	//==============================================================================
	/// 기본 프레임버퍼가 멀티샘플인지. (프레임 첫머리에 한 번 읽어 둔다, 모르면 멀티샘플로 본다)
	/// - 멀티샘플로 보면 셰이더 자르기를 정수 경계에만 써 어느 쪽이든 스텐실과 화소가 같다.
	//==============================================================================
	pub(crate) fn is_framebuffer_multisampled(&self) -> bool {
		if let Some(screen_framebuffer) = &self.screen_framebuffer {
			if screen_framebuffer.has_framebuffer() {
				return screen_framebuffer.get_sample_count() > 1;
			}
		}
		self.framebuffer_sample_state != 0
	}

	//==============================================================================
	/// 자르기 칸 맨 위의 셰이더 자르기를 지금 상태로 삼기. (begin_clip_rect, end_clip_rect 가 부른다, 원본 applyShaderClipFromStack)
	//==============================================================================
	fn apply_shader_clip_from_stack(&mut self) {
		match self.clip_stack.last() {
			Some(top_entry) if top_entry.is_shader_clip_active => {
				self.is_shader_clip_active = true;
				self.shader_clip_rect = top_entry.shader_clip_rect;
				self.shader_clip_slot = top_entry.shader_clip_slot;
				self.shader_clip_slot_generation = top_entry.shader_clip_slot_generation;
			}
			_ => {
				self.is_shader_clip_active = false;
				self.shader_clip_slot = 0;
			}
		}
	}

	//==============================================================================
	/// 묶지 않고 그리는 것에 셰이더 자르기를 가위로 걸기. (셰이더 자르기가 없으면 아무것도 하지 않는다, 원본 applyClipScissor)
	/// - 화소 가운데가 [왼쪽, 오른쪽) x [위, 아래) 안인 화소만 남기는 것은 셰이더 자르기와 같다. (가위 칸은 화소 단위라 가운데 기준으로 올림한다)
	/// - 그린 뒤 release_clip_scissor 로 푼다. (묶음을 그릴 때와 지우기는 가위를 쓰지 않는다)
	//==============================================================================
	fn apply_clip_scissor(&mut self) {
		if !self.is_shader_clip_active {
			return;
		}
		let shader_clip_rect = self.shader_clip_rect;
		let left_x = (shader_clip_rect[0] as f64 - 0.5).ceil();
		let top_y = (shader_clip_rect[1] as f64 - 0.5).ceil();
		let right_x = left_x.max((shader_clip_rect[2] as f64 - 0.5).ceil());
		let bottom_y = top_y.max((shader_clip_rect[3] as f64 - 0.5).ceil());
		unsafe {
			crate::core::glstatecache::enable(&self.gl, glow::SCISSOR_TEST);
			crate::core::glstatecache::scissor(&self.gl, left_x as i32, self.applied_viewport_height - bottom_y as i32, (right_x - left_x) as i32, (bottom_y - top_y) as i32);
		}
		self.is_clip_scissor_enabled = true;
	}

	//==============================================================================
	/// apply_clip_scissor 로 건 가위 풀기.
	//==============================================================================
	fn release_clip_scissor(&mut self) {
		if !self.is_clip_scissor_enabled {
			return;
		}
		unsafe {
			crate::core::glstatecache::disable(&self.gl, glow::SCISSOR_TEST);
		}
		self.is_clip_scissor_enabled = false;
	}

	//==============================================================================
	/// 셰이더 자르기를 스텐실에 적거나 지우기. (바깥 GL 패스가 스텐실 자르기만 알므로 run_external_pass 가 앞뒤로 부른다, 원본 writeShaderClipsToStencil)
	/// - 걸린 셰이더 자르기 사각형을 저마다 걸 때의 변환으로 INCR(적기) 또는 DECR(지우기) 한다. 적은 동안 스텐실 비교 값은 걸린 자르기 수 모두다.
	/// - 지울 때는 패스가 스텐실 테스트를 껐을 수 있어 다시 켜고 지운다. (꺼져 있으면 DECR 이 스텐실에 닿지 않는다)
	///
	/// # 인자
	/// - `is_writing`: 적을지. (false 면 지운다)
	///
	/// # 돌려줌
	/// 적거나 지운 셰이더 자르기 수.
	//==============================================================================
	fn write_shader_clips_to_stencil(&mut self, is_writing: bool) -> usize {
		self.break_geometry_record();
		let shader_clip_list: Vec<(Rect, TransformMatrix)> = self.clip_stack.iter().filter(|clip_entry| clip_entry.is_shader_clip).map(|clip_entry| (clip_entry.rect, clip_entry.transform_matrix)).collect();
		let shader_clip_count = shader_clip_list.len();
		if shader_clip_count == 0 {
			return 0;
		}
		self.flush_batch();
		if is_writing {
			self.clear_written_stencil();
		}
		let is_shader_clip_active = self.is_shader_clip_active;
		self.is_shader_clip_active = false;
		self.push_state();
		unsafe {
			if !is_writing || self.stencil_clip_depth == 0 {
				crate::core::glstatecache::enable(&self.gl, glow::STENCIL_TEST);
			}
			crate::core::glstatecache::color_mask(&self.gl, false, false, false, false);
			crate::core::glstatecache::stencil_func(&self.gl, glow::ALWAYS, 0, 0xFF);
			let stencil_operation = if is_writing {
				glow::INCR
			}
			else {
				glow::DECR
			};
			crate::core::glstatecache::stencil_op(&self.gl, glow::KEEP, glow::KEEP, stencil_operation);
		}
		self.batch_suspend_depth += 1;
		for (rect, transform_matrix) in shader_clip_list {
			self.transform_matrix = transform_matrix;
			self.draw_rect(rect);
		}
		self.batch_suspend_depth -= 1;
		unsafe {
			crate::core::glstatecache::color_mask(&self.gl, true, true, true, true);
			crate::core::glstatecache::stencil_op(&self.gl, glow::KEEP, glow::KEEP, glow::KEEP);
			let stencil_depth = if is_writing {
				self.clip_stack.len() as i32
			}
			else {
				self.stencil_clip_depth
			};
			if stencil_depth == 0 {
				crate::core::glstatecache::disable(&self.gl, glow::STENCIL_TEST);
			}
			else {
				crate::core::glstatecache::stencil_func(&self.gl, glow::EQUAL, stencil_depth, 0xFF);
			}
		}
		self.pop_state();
		self.is_shader_clip_active = is_shader_clip_active;
		shader_clip_count
	}

	//==============================================================================
	/// 셰이더 프로그램 반환. (바꿔 끼운 것이 있으면 그것, 없으면 기본 프로그램)
	///
	/// # 돌려줌
	/// 바꿔 끼운 프로그램이 있으면 그것, 없으면 기본 프로그램.
	//==============================================================================
	pub fn get_shader_program(&self) -> &ShaderProgram {
		match &self.shader_program_override {
			Some(shader_program_override) => {
				shader_program_override
			}
			None => {
				&self.shader_program
			}
		}
	}

	//==============================================================================
	/// 셰이더 프로그램 바꿔 끼우기. (None 이면 기본 프로그램으로 복귀)
	/// - 기본 프로그램과 같은 어트리뷰트 위치 / 유니폼 이름(projectionMatrix, modelMatrix, mainColor, tintColor, globalAlpha, mainTexture)을 갖춰야 한다.
	/// - 바꿔 끼운 프로그램이 쓰이는 동안 그 프로그램이 사용 중이다. 효과 유니폼은 바꿔 끼운 바로 뒤에 GL 로 직접 올린다.
	///
	/// # 인자
	/// - `shader_program`: 바꿔 끼울 프로그램. (resolve_shader_program 으로 받는다, None 이면 기본 프로그램)
	//==============================================================================
	pub fn set_shader_program_override(&mut self, shader_program: Option<Rc<ShaderProgram>>) {
		self.break_geometry_record();
		self.flush_batch();
		self.shader_program_override = shader_program;
		let active_shader_program = self.get_shader_program();
		self.use_shader_program(active_shader_program);
		let projection_matrix_location = active_shader_program.get_uniform_location(&self.gl, "projectionMatrix");
		let main_texture_location = active_shader_program.get_uniform_location(&self.gl, "mainTexture");
		unsafe {
			self.gl.uniform_matrix_3_f32_slice(projection_matrix_location.as_ref(), false, &self.projection_matrix_array);
			self.gl.uniform_1_i32(main_texture_location.as_ref(), 0);
		}
		self.apply_image_mipmap_bias(active_shader_program);
	}

	//==============================================================================
	/// 이름으로 담아 둔 바꿔 끼울 셰이더 프로그램 반환. (없으면 create_shader_source 가 준 버텍스 / 프래그먼트 소스로 만들어 담는다)
	/// - 원본 ShaderSprite 의 컨텍스트별 프로그램 캐시 자리. 러스트 판은 GL 컨텍스트를 든 Graphic 이 담는다.
	/// - 어트리뷰트 위치를 기본 프로그램과 같게 고정해 링크하므로 기본 버텍스 어레이를 그대로 쓴다.
	/// - 만들기에 실패하면 한 번만 알리고 None 을 담아 두어 다시 만들지 않는다.
	///
	/// # 인자
	/// - `program_group_name`: 묶음 이름. (효과 종류 같은 것, 열쇠의 앞)
	/// - `program_name`: 프로그램 이름. (열쇠의 뒤)
	/// - `create_shader_source`: 담긴 것이 없을 때만 부르는 함수. ((버텍스 소스, 프래그먼트 소스), GLSL ES 3.00)
	///
	/// # 돌려줌
	/// 담아 둔 프로그램. 만들기에 실패했으면 None. (그 뒤로도 None)
	///
	/// # 예제
	/// 흑백 셰이더로 바꿔 끼워 그림 그리기
	/// ```rust,no_run
	/// use std::rc::Rc;
	/// use vanilla::{Graphic, Image, Vector2};
	///
	/// const GRAY_VERTEXSHADER_SOURCE: &str = "#version 300 es
	/// in vec2 vertexPosition;
	/// in vec2 vertexTextureCoordinate;
	/// uniform mat3 projectionMatrix;
	/// uniform mat3 modelMatrix;
	/// out vec2 fragmentTextureCoordinate;
	/// void main() {
	/// 	vec3 transformedPosition = projectionMatrix * (modelMatrix * vec3(vertexPosition, 1.0));
	/// 	gl_Position = vec4(transformedPosition.xy, 0.0, 1.0);
	/// 	fragmentTextureCoordinate = vertexTextureCoordinate;
	/// }
	/// ";
	///
	/// const GRAY_FRAGMENTSHADER_SOURCE: &str = "#version 300 es
	/// precision highp float;
	/// in vec2 fragmentTextureCoordinate;
	/// uniform sampler2D mainTexture;
	/// uniform vec4 mainColor;
	/// uniform float globalAlpha;
	/// out vec4 outputColor;
	/// void main() {
	/// 	vec4 textureColor = texture(mainTexture, fragmentTextureCoordinate);
	/// 	float gray = dot(textureColor.rgb, vec3(0.299, 0.587, 0.114));
	/// 	float alpha = textureColor.a * mainColor.a * globalAlpha;
	/// 	outputColor = vec4(vec3(gray) * mainColor.a * globalAlpha, alpha);
	/// }
	/// ";
	///
	/// fn draw_gray(graphic: &mut Graphic, image: &Rc<Image>) {
	/// 	let shader_program = graphic.resolve_shader_program("example", "gray", || (GRAY_VERTEXSHADER_SOURCE.to_string(), GRAY_FRAGMENTSHADER_SOURCE.to_string()));
	/// 	graphic.set_shader_program_override(shader_program);
	/// 	graphic.draw_image(image, Vector2::create(0.0, 0.0), Vector2::create(128.0, 128.0));
	/// 	graphic.set_shader_program_override(None);
	/// }
	/// ```
	//==============================================================================
	pub fn resolve_shader_program(&mut self, program_group_name: &'static str, program_name: &'static str, create_shader_source: impl FnOnce() -> (String, String)) -> Option<Rc<ShaderProgram>> {
		let cache_key = (program_group_name, program_name);
		if let Some(cached_shader_program) = self.shader_program_cache_table.get(&cache_key) {
			return cached_shader_program.clone();
		}
		let (vertex_shader_source, fragment_shader_source) = create_shader_source();
		let mut attribute_location_list: Vec<(&str, u32)> = Vec::new();
		for attribute_name in ["vertexPosition", "vertexTextureCoordinate"] {
			if let Some(attribute_location) = self.shader_program.get_attribute_location(&self.gl, attribute_name) {
				attribute_location_list.push((attribute_name, attribute_location));
			}
		}
		let shader_program = match ShaderProgram::create_named(&self.gl, &format!("{}/{}", program_group_name, program_name), &vertex_shader_source, &fragment_shader_source, &attribute_location_list, false) {
			Ok(shader_program) => {
				Some(Rc::new(shader_program))
			}
			Err(error) => {
				eprintln!("Graphic: shader program \"{}.{}\" failed: {}", program_group_name, program_name, error);
				// 컨텍스트를 잃은 탓이면 알리지도 기억하지도 않는다. (되살린 뒤 다시 짓는다)
				if !crate::core::shaderprogram::report_shader_build_failure(&self.gl, &format!("{}.{}", program_group_name, program_name), &error) {
					return None;
				}
				None
			}
		};
		self.shader_program_cache_table.insert(cache_key, shader_program.clone());
		shader_program
	}

	//==============================================================================
	/// 렌더 상태 복구. (외부 GL 패스가 프로그램 / 버텍스 어레이 / 뷰포트 / 블렌드를 바꾼 뒤 Graphic 출력을 이어갈 때, 원본 restoreRenderState)
	/// - 스텐실 자르기 상태는 되돌리지 않는다. (run_external_pass 가 끝에 되돌린다, 원본과 같음)
	//==============================================================================
	pub fn restore_render_state(&mut self) {
		unsafe {
			crate::core::glstatecache::viewport(&self.gl, 0, 0, self.applied_viewport_width, self.applied_viewport_height);
			crate::core::glstatecache::disable(&self.gl, glow::SCISSOR_TEST);
		}
		self.is_clip_scissor_enabled = false;
		let shader_program = self.get_shader_program();
		self.use_shader_program(shader_program);
		let projection_matrix_location = shader_program.get_uniform_location(&self.gl, "projectionMatrix");
		let main_texture_location = shader_program.get_uniform_location(&self.gl, "mainTexture");
		unsafe {
			self.gl.set_device_vertex_input(Some(self.vertex_array));
			self.gl.uniform_matrix_3_f32_slice(projection_matrix_location.as_ref(), false, &self.projection_matrix_array);
			self.gl.uniform_1_i32(main_texture_location.as_ref(), 0);
			crate::core::glstatecache::active_texture(&self.gl, glow::TEXTURE0);
			crate::core::glstatecache::enable(&self.gl, glow::BLEND);
			crate::core::glstatecache::disable(&self.gl, glow::DEPTH_TEST);
			crate::core::glstatecache::disable(&self.gl, glow::CULL_FACE);
		}
		let blend_mode = self.get_blend_mode();
		self.apply_blend_mode(blend_mode);
	}

	//==============================================================================
	/// 스텐실 자르기 상태 되돌리기. (원본 restoreStencilClipState, 셰이더 자르기가 없을 때 run_external_pass 가 끝에 부른다)
	/// - 바깥 패스가 스텐실 테스트를 끄거나 스텐실 함수, 연산, 마스크를 바꿨어도 지금 스텐실 자르기 깊이대로 다시 건다.
	//==============================================================================
	fn restore_stencil_clip_state(&mut self) {
		unsafe {
			crate::core::glstatecache::stencil_mask(&self.gl, 0xFF);
			crate::core::glstatecache::stencil_op(&self.gl, glow::KEEP, glow::KEEP, glow::KEEP);
			let stencil_depth = self.stencil_clip_depth;
			if stencil_depth == 0 {
				crate::core::glstatecache::disable(&self.gl, glow::STENCIL_TEST);
				return;
			}
			crate::core::glstatecache::enable(&self.gl, glow::STENCIL_TEST);
			crate::core::glstatecache::stencil_func(&self.gl, glow::EQUAL, stencil_depth, 0xFF);
		}
	}

	//==============================================================================
	/// 드로잉 버퍼 너비 반환. (픽셀, 원본 webGL2RenderingContext.drawingBufferWidth)
	///
	/// # 돌려줌
	/// 마지막 apply_settings 의 드로잉 버퍼 너비. (픽셀)
	//==============================================================================
	pub fn get_drawing_buffer_width(&self) -> i32 {
		self.applied_viewport_width
	}

	//==============================================================================
	/// 드로잉 버퍼 높이 반환. (픽셀, 원본 webGL2RenderingContext.drawingBufferHeight)
	///
	/// # 돌려줌
	/// 마지막 apply_settings 의 드로잉 버퍼 높이. (픽셀)
	//==============================================================================
	pub fn get_drawing_buffer_height(&self) -> i32 {
		self.applied_viewport_height
	}

	//==============================================================================
	/// 지금 그린 화면 읽기. (너비, 높이, 위에서 아래로 놓인 RGBA. 화면을 넘기기 전에 부른다)
	/// - 원본 캔버스처럼 불투명으로 본다. (알파 255)
	///
	/// # 돌려줌
	/// (너비, 높이, 픽셀). 픽셀은 위 줄부터 놓인 RGBA 바이트(너비 x 높이 x 4)이고 알파는 모두 255 다. (지금 읽기 프레임버퍼에서 읽는다)
	//==============================================================================
	pub fn read_framebuffer_pixels(&self) -> (u32, u32, Vec<u8>) {
		let width = self.applied_viewport_width.max(0) as usize;
		let height = self.applied_viewport_height.max(0) as usize;
		let row_byte_count = width * 4;
		let mut bottom_up_pixels = vec![0u8; row_byte_count * height];
		unsafe {
			crate::core::glstatecache::pixel_store_i32(&self.gl, glow::PACK_ALIGNMENT, 1);
		}
		if let Err(error) = self.gl.read_device_target(ReadSource::Current, 0, [0, 0, width as i32, height as i32], TextureFormat::Rgba8Unorm, &mut bottom_up_pixels) {
			eprintln!("Graphic: framebuffer read failed: {}", error);
		}
		let mut top_down_pixels = vec![0u8; row_byte_count * height];
		for row_index in 0..height {
			let source_start = (height - 1 - row_index) * row_byte_count;
			let destination_start = row_index * row_byte_count;
			top_down_pixels[destination_start..destination_start + row_byte_count].copy_from_slice(&bottom_up_pixels[source_start..source_start + row_byte_count]);
		}
		for pixel in top_down_pixels.as_chunks_mut::<4>().0 {
			pixel[3] = 255;
		}
		(width as u32, height as u32, top_down_pixels)
	}

	//==============================================================================
	/// 화면 MSAA 표본 수 읽기. (원본 getScreenSampleCount, Engine 길이면 엔진 화면 판의 표본 수, Canvas 길이면 창(캔버스)의 표본 수)
	///
	/// # 돌려줌
	/// 표본 수. (멀티샘플이 아니면 0)
	///
	/// # 예제
	/// 화면 MSAA 표본 수를 보이고 실행 중 바꾸기 (엔진 설정 screen_msaa_path 가 ScreenMsaaPath::Engine 일 때 다음 프레임부터 걸린다)
	/// ```rust,no_run
	/// use vanilla::{Engine, EngineConfiguration, Graphic, QualityValue, ScreenMsaaPath};
	///
	/// fn configure(engine_configuration: &mut EngineConfiguration) {
	/// 	engine_configuration.screen_msaa_path = ScreenMsaaPath::Engine;
	/// }
	///
	/// fn draw(graphic: &mut Graphic) {
	/// 	graphic.set_fill_color("#ffffff");
	/// 	graphic.draw_fill_text(&format!("MSAA {} ({:?})", graphic.get_screen_sample_count(), graphic.get_screen_msaa_path()), 16.0, 32.0);
	/// }
	///
	/// fn lower_quality() {
	/// 	Engine::get_engine().unwrap().get_quality_settings_mut().set_value(QualityValue::ScreenMsaaSampleCount(2));
	/// }
	/// ```
	//==============================================================================
	pub fn get_screen_sample_count(&self) -> i32 {
		let Some(screen_framebuffer) = &self.screen_framebuffer else {
			return self.canvas_sample_count;
		};
		if screen_framebuffer.has_framebuffer() || self.is_context_lost() {
			return screen_framebuffer.get_sample_count();
		}
		screen_framebuffer.read_limited_sample_count(&self.gl)
	}

	//==============================================================================
	/// 화면 MSAA 길 읽기. (원본 getScreenMsaaPath)
	///
	/// # 돌려줌
	/// ScreenMsaaPath::Engine 이나 ScreenMsaaPath::Canvas.
	//==============================================================================
	pub fn get_screen_msaa_path(&self) -> crate::core::qualitysettings::ScreenMsaaPath {
		self.screen_msaa_path
	}

	//==============================================================================
	/// 엔진 화면 판을 창에 푸는 길 읽기. (원본 getScreenMsaaResolvePath)
	///
	/// # 돌려줌
	/// ScreenMsaaResolvePath::None(판 없음), Direct(블릿 한 번), TwoPass(같은 형식 판을 거친 두 번).
	//==============================================================================
	pub fn get_screen_msaa_resolve_path(&self) -> crate::core::qualitysettings::ScreenMsaaResolvePath {
		match &self.screen_framebuffer {
			Some(screen_framebuffer) => {
				screen_framebuffer.get_resolve_path()
			}
			None => {
				crate::core::qualitysettings::ScreenMsaaResolvePath::None
			}
		}
	}

	//==============================================================================
	/// 바라는 화면 MSAA 를 다음 실행부터 걸 수 있는지. (원본 isScreenMsaaRestartPending, Canvas 길에서 켜고 끄기가 창과 다를 때 참)
	///
	/// # 돌려줌
	/// 다음 실행부터면 참.
	//==============================================================================
	pub fn is_screen_msaa_restart_pending(&self) -> bool {
		if self.screen_framebuffer.is_some() {
			return false;
		}
		let is_requested_multisampled = self.requested_screen_sample_count >= 2;
		let is_canvas_multisampled = self.canvas_sample_count >= 2;
		is_requested_multisampled != is_canvas_multisampled
	}

	//==============================================================================
	/// 화면 MSAA 길 정하기. (엔진이 붙일 때 한 번, 원본은 생성 인자 screenMsaaPath, Engine 이면 엔진 화면 판을 둔다)
	//==============================================================================
	pub(crate) fn set_screen_msaa_path(&mut self, screen_msaa_path: crate::core::qualitysettings::ScreenMsaaPath) {
		self.screen_msaa_path = screen_msaa_path;
		if screen_msaa_path == crate::core::qualitysettings::ScreenMsaaPath::Engine {
			if self.screen_framebuffer.is_none() {
				self.screen_framebuffer = Some(crate::core::screenframebuffer::ScreenFramebuffer::new(self.is_drawing_buffer_preserved, self.requested_screen_sample_count, self.canvas_sample_count));
			}
		}
		else if let Some(mut screen_framebuffer) = self.screen_framebuffer.take() {
			screen_framebuffer.destroy_framebuffer(&self.gl);
		}
	}

	//==============================================================================
	/// 바라는 화면 표본 수 정하기. (원본 setScreenSampleCount, 엔진이 품질 항목 screen_msaa_sample_count 가 바뀔 때 부른다, Engine 길은 다음 프레임부터 걸린다)
	//==============================================================================
	pub(crate) fn set_screen_sample_count(&mut self, sample_count: i32) {
		let requested_sample_count = sample_count.max(0);
		self.requested_screen_sample_count = requested_sample_count;
		if let Some(screen_framebuffer) = &mut self.screen_framebuffer {
			screen_framebuffer.set_requested_sample_count(requested_sample_count);
		}
	}

	//==============================================================================
	/// 화면 프레임 시작. (원본 beginScreenFrame, 엔진이 apply_settings 앞에 부른다, 엔진 화면 판을 짓거나 고쳐 묶는다)
	//==============================================================================
	pub(crate) fn begin_screen_frame(&mut self, drawing_buffer_width: i32, drawing_buffer_height: i32) {
		if self.screen_framebuffer.is_none() || self.is_context_lost() {
			return;
		}
		let gl: &GlContext = &self.gl;
		if let Some(screen_framebuffer) = &mut self.screen_framebuffer {
			screen_framebuffer.begin_frame(gl, drawing_buffer_width, drawing_buffer_height);
		}
	}

	//==============================================================================
	/// 화면 프레임 끝. (원본 endScreenFrame, 엔진이 end_frame 뒤에 부른다, 묶음을 내보내고 엔진 화면 판을 창에 푼다)
	//==============================================================================
	pub(crate) fn end_screen_frame(&mut self) {
		if self.screen_framebuffer.is_none() || self.is_context_lost() {
			return;
		}
		self.flush_batch();
		let gl: &GlContext = &self.gl;
		if let Some(screen_framebuffer) = &mut self.screen_framebuffer {
			screen_framebuffer.present(gl);
		}
	}

	//==============================================================================
	/// 앞의 GL 명령을 GPU 가 다 그리길 기다리기. (원본 waitGpuForGpuThroughput, 읽는 프레임버퍼의 1 화소를 읽는다, GPU 처리량 재기)
	/// - 읽는 프레임버퍼가 기본이 아니면 잠깐 기본으로 바꿨다가 되돌린다.
	//==============================================================================
	pub(crate) fn wait_gpu_for_throughput(&self) {
		let previous_read_framebuffer = crate::core::glstatecache::read_reading_framebuffer(&self.gl, || unsafe { self.gl.read_opengl("get_parameter_framebuffer").get_parameter_framebuffer(glow::READ_FRAMEBUFFER_BINDING) });
		let mut pixel = [0u8; 4];
		unsafe {
			if previous_read_framebuffer.is_some() {
				crate::core::glstatecache::bind_framebuffer(&self.gl, glow::READ_FRAMEBUFFER, None);
			}
			crate::core::glstatecache::pixel_store_i32(&self.gl, glow::PACK_ALIGNMENT, 1);
			// 화소 하나를 받을 자리가 있으니 늘 된다. (GPU 를 기다리려고 읽어 값은 보지 않는다)
			let _ = self.gl.read_device_target(ReadSource::Target(None), 0, [0, 0, 1, 1], TextureFormat::Rgba8Unorm, &mut pixel);
			if previous_read_framebuffer.is_some() {
				crate::core::glstatecache::bind_framebuffer(&self.gl, glow::READ_FRAMEBUFFER, previous_read_framebuffer);
			}
		}
	}

	//==============================================================================
	/// 3D 색 공간 반환. (원본 getColorSpace, 생성 때 정한 값, 엔진 설정의 color_space)
	///
	/// # 돌려줌
	/// ColorSpace::Gamma 나 ColorSpace::Linear. (2D 묶음은 어느 값이든 감마 공간에서 합성한다)
	//==============================================================================
	pub fn get_color_space(&self) -> crate::core::colorspace::ColorSpace {
		self.color_space
	}

	//==============================================================================
	/// GL 컨텍스트 반환. (원본 getWebGL2RenderingContext)
	/// - 받은 컨텍스트(GlContext)의 상태 함수는 GL 상태 캐시를 거치므로, 받은 뒤 바꾼 상태를 엔진이 안다.
	///   Graphic 은 묶음과 2D 상태를 따로 기억하지 않고 그리기 앞에 상태 캐시에 견주므로, 받은 쪽이 프로그램, 텍스처, 섞기 같은 것을 바꿔도 다음 2D 그리기가 다시 건다.
	/// - 색 쓰기 마스크는 모든 채널로 되돌려 준다. (데스크탑 기본 프레임버퍼에 알파를 쓰지 않으려 Graphic 이 끈 것)
	/// - GL 상태 캐시는 잊지 않는다. (원본과 같음, 안의 glow::Context 는 꺼낼 수 없어 받은 쪽이 상태 캐시를 건너뛰지 못한다)
	///
	/// # 돌려줌
	/// Graphic 이 든 GL 컨텍스트. 엔진 함수의 `&GlContext` 인자로 그대로 넘긴다. (안의 glow::Context 는 꺼낼 수 없다)
	//==============================================================================
	pub fn get_gl(&self) -> &GlContext {
		self.release_color_mask();
		&self.gl
	}

	//==============================================================================
	/// GL 컨텍스트 반환. (엔진 안에서, 상태 캐시를 거쳐 GL 을 부르는 쪽이 쓴다, 상태 캐시를 잊지 않는다)
	//==============================================================================
	pub(crate) fn get_tracked_gl(&self) -> &GlContext {
		self.release_color_mask();
		&self.gl
	}

	//==============================================================================
	/// 지금 그리는 프레임 버퍼 반환. (원본 getCurrentFramebuffer, 상태 캐시가 기억한 값, 그리는 중 GL 에 묻지 않는다)
	///
	/// # 돌려줌
	/// 지금 묶인 그리기 프레임 버퍼. 기본 프레임 버퍼(창, 캔버스)면 None.
	///
	/// # 예제
	/// 장면에서 지금 프레임 버퍼와 뷰포트 읽기
	/// ```rust,no_run
	/// use vanilla::Graphic;
	///
	/// fn draw(graphic: &mut Graphic) {
	/// 	let framebuffer = graphic.get_current_framebuffer();
	/// 	let viewport = graphic.get_current_viewport();
	/// 	println!("{} {} {}", framebuffer.is_none(), viewport.get_width(), viewport.get_height());
	/// 	graphic.reset_gl_state_cache();
	/// }
	/// ```
	//==============================================================================
	pub fn get_current_framebuffer(&self) -> Option<GlFramebuffer> {
		read_framebuffer_binding(&self.gl)
	}

	//==============================================================================
	/// 지금 뷰포트 반환. (원본 getCurrentViewport, 픽셀, 왼쪽 아래가 원점, 상태 캐시가 기억한 값)
	///
	/// # 돌려줌
	/// 뷰포트 사각형. (x, y, 너비, 높이)
	//==============================================================================
	pub fn get_current_viewport(&self) -> Rect {
		let mut viewport = [0i32; 4];
		unsafe {
			crate::core::glstatecache::get_parameter_i32_slice(&self.gl, glow::VIEWPORT, &mut viewport);
		}
		Rect::create(viewport[0] as f64, viewport[1] as f64, viewport[2] as f64, viewport[3] as f64)
	}

	//==============================================================================
	/// GL 상태 캐시 잊기. (원본 resetGLStateCache, 상태 캐시를 거치지 않고 GL 상태를 바꾼 뒤 부른다, 다음에 읽을 때 GL 에 한 번씩 묻는다)
	/// - get_gl, run_external_pass, 툰 렌더러의 콜백이 주는 GlContext 는 상태 함수가 상태 캐시를 거치므로, 같은 콜백 안에서 엔진 그리기를 이어 불러도 부를 것 없다.
	/// - GlContext 는 안의 glow::Context 를 꺼낼 길이 없어 게임 코드로는 상태 캐시를 건너뛰지 못한다.
	///   다른 라이브러리가 같은 GL 컨텍스트의 상태를 바꾼 뒤 같은 콜백 안에서 엔진 그리기를 이어 부를 때 부른다.
	/// - 엔진은 GL 을 넘기는 자리(get_gl, run_external_pass, 툰 렌더러의 콜백)에서 스스로 잊지 않는다. (원본과 같음)
	/// - 상태 캐시를 거치지 않은 호출을 찾으려면 환경 변수 VANILLA_GL_STATE_CHECK=1 로 돌린다. (엔진 그리기 앞마다 기억한 값과 진짜 GL 을 견주어 어긋난 곳과 앞의 상태 호출을 표준 오류에 남긴다)
	//==============================================================================
	pub fn reset_gl_state_cache(&self) {
		crate::core::glstatecache::reset(&self.gl);
	}

	//==============================================================================
	/// 그래픽 컨텍스트를 잃은 상태인지. (원본 isContextLost, 웹은 webglcontextlost 에서 참이 되고 엔진이 기본 자원을 다시 지은 뒤 거짓이 된다)
	/// - 잃은 동안 엔진은 그리지 않고 씬 갱신만 한다. 끼운 그래픽 장치(DirectX 12, Metal)로 도는 데스크탑도 장치를 잃으면 같고, OpenGL 로 도는 데스크탑은 늘 false 다.
	///
	/// # 돌려줌
	/// 잃은 동안 true.
	///
	/// # 예제
	/// 잃은 동안 게임이 하던 그리기 건너뛰기
	/// ```rust,no_run
	/// use vanilla::{Colors, Graphic, Rect};
	///
	/// fn draw(graphic: &mut Graphic) {
	/// 	if graphic.is_context_lost() {
	/// 		return;
	/// 	}
	/// 	graphic.set_fill_color(Colors::WHITE);
	/// 	graphic.draw_rect(Rect::create(8.0, 8.0, 32.0, 32.0));
	/// }
	/// ```
	//==============================================================================
	pub fn is_context_lost(&self) -> bool {
		self.gl.is_context_lost()
	}

	//==============================================================================
	/// GPU 메모리 셈 켜기. (원본 Graphic.enableGpuMemoryTracking, 개발용)
	/// - 켠 뒤에 지은 텍스처, 렌더버퍼, 버퍼부터 센다. 이미 켰으면 아무것도 하지 않는다.
	///   켜기 전에는 GL 짓기와 크기 정하기 호출이 깃발 하나만 보고 지나가 프레임에 드는 일이 없다. 엔진이 처음 짓는 자원까지 세려면 EngineConfiguration::track_gpu_memory.
	///
	/// # 예제
	/// GPU 메모리 셈 켜기
	/// ```rust,no_run
	/// use vanilla::Graphic;
	///
	/// fn enable(graphic: &Graphic) {
	/// 	graphic.enable_gpu_memory_tracking();
	/// 	assert!(graphic.is_gpu_memory_tracking_enabled());
	/// }
	/// ```
	//==============================================================================
	pub fn enable_gpu_memory_tracking(&self) {
		crate::core::gpumemorytracker::enable();
	}

	//==============================================================================
	/// GPU 메모리 셈이 켜져 있는지. (원본 Graphic.isGpuMemoryTrackingEnabled)
	///
	/// # 돌려줌
	/// 켜져 있으면 true.
	///
	/// # 예제
	/// 켜져 있는지 읽기
	/// ```rust,no_run
	/// use vanilla::Graphic;
	///
	/// fn check(graphic: &Graphic) -> bool {
	/// 	graphic.is_gpu_memory_tracking_enabled()
	/// }
	/// ```
	//==============================================================================
	pub fn is_gpu_memory_tracking_enabled(&self) -> bool {
		crate::core::gpumemorytracker::is_enabled()
	}

	//==============================================================================
	/// GPU 메모리 읽기. (원본 Graphic.readGpuMemoryUsage, 개발용)
	/// - 텍스처, 렌더버퍼, 버퍼가 쓰는 GPU 메모리를 종류별과 주인별로 읽는다. (형식과 크기로 셈한 이름값, 멀티샘플 렌더버퍼는 샘플 수를 곱한다)
	///   셈이 꺼져 있으면 이 호출이 켜고 그 뒤에 지은 것부터 센다. 처음부터 다 세려면 EngineConfiguration::track_gpu_memory 를 true 로 둔다.
	///
	/// # 돌려줌
	/// 합(캔버스 기본 프레임 버퍼 몫 포함), 캔버스 몫, 종류별 몫, 주인별 몫(큰 것부터, 주인은 지은 호출 스택의 위쪽 세 칸).
	///
	/// # 예제
	/// GPU 메모리 합 읽기
	/// ```rust,no_run
	/// use vanilla::Graphic;
	///
	/// fn read(graphic: &Graphic) {
	/// 	let usage = graphic.read_gpu_memory_usage();
	/// 	println!("{} {}", usage.total_bytes, usage.owner_list.len());
	/// }
	/// ```
	//==============================================================================
	pub fn read_gpu_memory_usage(&self) -> crate::core::gpumemorytracker::GpuMemoryUsage {
		self.enable_gpu_memory_tracking();
		// 캔버스의 기본 프레임 버퍼. (색 4 바이트 + 깊이와 스텐실 4 바이트, 멀티샘플이면 샘플 수 4 를 곱하고 풀어 낸 색 한 장을 더한다, 샘플 수는 드라이버 몫이라 4 로 셈한 이름값)
		// - 엔진 화면 판을 쓰면 창의 표본 수는 생성 때 읽은 값이다. (화면 판의 렌더버퍼는 렌더버퍼 몫으로 따로 센다)
		let mut canvas_bytes: u64 = 0;
		if !self.is_context_lost() {
			let pixel_count = (self.applied_viewport_width.max(0) as u64) * (self.applied_viewport_height.max(0) as u64);
			let is_canvas_multisampled = match &self.screen_framebuffer {
				Some(_) => {
					self.canvas_sample_count >= 2
				}
				None => {
					read_default_framebuffer_multisampled(&self.gl).unwrap_or(self.framebuffer_sample_state != 0)
				}
			};
			let sample_count: u64 = if is_canvas_multisampled { 4 } else { 1 };
			canvas_bytes = pixel_count * 8 * sample_count + if sample_count > 1 { pixel_count * 4 } else { 0 };
		}
		crate::core::gpumemorytracker::read_usage(canvas_bytes)
	}

	//==============================================================================
	/// 프레임 프로파일러 켜고 끄기. (원본 Graphic.setFrameProfilerEnabled, 개발용, Engine::set_frame_profiler_enabled 와 같다, 웹의 window 값은 Engine 쪽이 건다)
	/// - 엔진이 다음 프레임 첫머리에 건다. 끄면 GPU 질의를 지우고 모은 값을 버린다. 다시 켜면 처음부터 센다.
	/// - 꺼져 있으면(기본) 엔진과 렌더러가 깃발 하나만 보고 지나가 프레임에 드는 일이 없다.
	///
	/// # 인자
	/// - `enabled`: 켤지.
	///
	/// # 예제
	/// 프레임 프로파일러 켜기
	/// ```rust
	/// use vanilla::{Engine, EngineConfiguration};
	///
	/// let engine = Engine::new(EngineConfiguration::new());
	/// if let Some(graphic) = engine.get_graphic() {
	/// 	graphic.set_frame_profiler_enabled(true);
	/// 	assert!(graphic.is_frame_profiler_enabled());
	/// }
	/// ```
	//==============================================================================
	pub fn set_frame_profiler_enabled(&self, enabled: bool) {
		crate::core::frameprofiler::set_requested(enabled);
	}

	//==============================================================================
	/// 프레임 프로파일러가 켜져 있는지. (원본 Graphic.isFrameProfilerEnabled)
	///
	/// # 돌려줌
	/// 켜 달라고 했으면 true. (set_frame_profiler_enabled 의 값, 엔진이 거는 것은 다음 프레임 첫머리)
	//==============================================================================
	pub fn is_frame_profiler_enabled(&self) -> bool {
		crate::core::frameprofiler::is_requested()
	}

	//==============================================================================
	/// 이름 붙은 GPU 범위 열기. (원본 Graphic.beginGpuScope, 프레임 프로파일러가 켜져 있을 때만 잰다, 꺼져 있으면 깃발 하나만 본다)
	/// - 닫을 때까지 GPU 가 그린 시간을 그 이름으로 모은다. 범위 안에서 범위를 열어도 된다. (안 범위 시간은 바깥 범위 total 에도 든다)
	/// - 열고 닫기는 짝이 맞아야 하고 프레임 안에서 닫는다. (프레임 끝에 열린 범위는 엔진이 닫는다)
	/// - 엔진이 이름을 붙인 범위: frame(엔진 프레임 전체), shadowMap, localShadowMap, toonDrawQueue, postProcess, backdropBlur(UI 뒤 흐림), statistics(정보창).
	///
	/// # 인자
	/// - `name`: 범위 이름.
	///
	/// # 예제
	/// 게임의 물 그리기를 범위로 재기
	/// ```rust
	/// use vanilla::{Color, Graphic, Rect};
	///
	/// fn draw_water(graphic: &mut Graphic) {
	/// 	graphic.begin_gpu_scope("water");
	/// 	graphic.set_fill_color(Color::create(0.19, 0.5, 0.75, 1.0));
	/// 	graphic.draw_rect(Rect::create(0.0, 200.0, 640.0, 160.0));
	/// 	graphic.flush_batch();
	/// 	graphic.end_gpu_scope();
	/// }
	/// ```
	//==============================================================================
	pub fn begin_gpu_scope(&self, name: &str) {
		if !crate::core::frameprofiler::is_active() {
			return;
		}
		crate::core::frameprofiler::begin_gpu_scope(self.get_gl(), name);
	}

	//==============================================================================
	/// 이름 붙은 GPU 범위 닫기. (원본 Graphic.endGpuScope, 맨 안쪽 범위를 닫는다)
	/// - 묶어 그리기로 쌓인 것은 범위를 닫기 전에 flush_batch 로 내보내야 그 범위에 든다.
	//==============================================================================
	pub fn end_gpu_scope(&self) {
		if !crate::core::frameprofiler::is_active() {
			return;
		}
		crate::core::frameprofiler::end_gpu_scope(self.get_gl());
	}

	//==============================================================================
	/// 프레임 프로파일 읽기. (원본 Graphic.readFrameProfile, 개발용, Engine::read_frame_profile 과 같다)
	///
	/// # 돌려줌
	/// 프레임 프로파일. (꺼져 있거나 켠 뒤 엔진 프레임이 아직 돌지 않았으면 None)
	//==============================================================================
	pub fn read_frame_profile(&self) -> Option<crate::core::frameprofiler::FrameProfile> {
		crate::core::frameprofiler::read_profile()
	}

	//==============================================================================
	/// 컨텍스트 되살림에 기본 자원 다시 짓기. (원본 restoreContextResources, 웹 플랫폼의 webglcontextrestored 와, 잃은 그래픽 장치를 새것으로 바꾼 뒤에 부른다)
	/// - 기본 셰이더, 버텍스 어레이, 흰 텍스처, 묶어 그리기, 파티클, 섞기 프로그램, 오프스크린 판, 그림 텍스처 캐시, 글자 아틀라스를 비우거나 다시 짓는다. (올린 글꼴은 남는다)
	///   게임이 지은 GL 객체(툰 렌더러, 메시, 그림자 지도, 자기 셰이더, 렌더 타겟)는 엔진이 다시 못 짓는다. 게임이 Restored 에서 다시 짓는다.
	///
	/// # 돌려줌
	/// 짓지 못하면 그 오류 글. (그리기는 멈춘 채)
	//==============================================================================
	pub(crate) fn restore_context_resources(&mut self) -> Result<(), String> {
		crate::core::glstatecache::reset(&self.gl);
		self.forget_geometry();
		if let Some(screen_framebuffer) = &mut self.screen_framebuffer {
			screen_framebuffer.forget(&self.gl);
		}
		let (shader_program, vertex_array, vertex_buffer, white_texture) = Graphic::create_core_resources(&self.gl, &self.vertex_data)?;
		self.shader_program = shader_program;
		self.vertex_array = vertex_array;
		self.vertex_buffer = vertex_buffer;
		self.white_texture = white_texture;
		// 새 장치는 다른 GPU 일 수 있어 화면의 표본 수를 다시 읽는다. (웹은 앞과 같은 꼴로 되살아난다)
		#[cfg(not(target_arch = "wasm32"))]
		{
			self.canvas_sample_count = unsafe { crate::core::glstatecache::get_parameter_i32(&self.gl, glow::SAMPLES) }.max(0);
			self.framebuffer_sample_state = -1;
		}
		self.shader_program_override = None;
		self.shader_program_cache_table.clear();
		self.uniform_location_program = None;
		self.model_matrix_location = None;
		self.main_color_location = None;
		self.tint_color_location = None;
		self.global_alpha_location = None;
		self.is_uploaded_uniform_known = false;
		self.particle_shader_program = None;
		self.particle_vertex_array = None;
		self.particle_vertex_buffer = None;
		self.soft_disc_texture = None;
		self.batch_shader_program = None;
		self.batch_uniform_memory = BatchUniformMemory::default();
		self.batch_vertex_array = None;
		self.batch_vertex_buffer = None;
		self.blend_shader_program = None;
		self.particle_blend_shader_program = None;
		self.backdrop_target_table.clear();
		self.framebuffer_format_table.clear();
		self.is_canvas_blit_to_rgb8_allowed = None;
		self.backdrop_blur_renderer = BackdropBlurRenderer::new();
		self.layer_target = None;
		self.opacity_layer_stack.clear();
		self.opacity_layer_target_pool.clear();
		self.applied_viewport_width = 0;
		self.applied_viewport_height = 0;
		self.image_texture_cache = ImageTextureCache::new();
		self.dynamic_atlas = None;
		self.text_string_texture_cache.forget_textures();
		self.clear_batch_textures();
		self.apply_image_mipmap_bias(&self.shader_program);
		if self.is_batching_enabled {
			self.ensure_batch_resources()?;
		}
		Ok(())
	}

	//==============================================================================
	/// 기하 캐시와 남긴 묶음 잊기. (컨텍스트를 잃거나 되살릴 때, 원본 forgetGeometry)
	//==============================================================================
	pub(crate) fn forget_geometry(&mut self) {
		self.geometry_cache_generation += 1;
		for retained_flush in self.batch_retained_flush_list.iter_mut() {
			retained_flush.vertex_array = None;
			retained_flush.vertex_buffer = None;
			retained_flush.buffer_vertex_count = 0;
			retained_flush.is_valid = false;
		}
	}

	//==============================================================================
	/// 컨텍스트를 잃었을 때 쌓인 묶음 비우기. (원본 webglcontextlost 핸들러, 잃은 동안 그리지 않으니 쌓인 것을 버린다)
	//==============================================================================
	pub(crate) fn discard_batch_for_context_loss(&mut self) {
		self.batch_vertex_count = 0;
		self.clear_batch_textures();
		self.is_batch_segment_deferring = false;
		self.forget_geometry();
	}

	//==============================================================================
	/// 버텍스 어레이 반환. (기본 그리기의 것, GL 을 만지려면 get_gl 로 컨텍스트를 받는다)
	///
	/// # 돌려줌
	/// 기본 버텍스 어레이.
	//==============================================================================
	pub fn get_vertex_array(&self) -> GlVertexArray {
		self.vertex_array
	}

	//==============================================================================
	/// 버텍스 버퍼 반환.
	///
	/// # 돌려줌
	/// 기본 버텍스 버퍼.
	//==============================================================================
	pub fn get_vertex_buffer(&self) -> GlBuffer {
		self.vertex_buffer
	}

	//==============================================================================
	/// 스크래치 버텍스 데이터 반환. (write_quad 와 draw_vertices 가 쓰는 배열)
	///
	/// # 돌려줌
	/// 스크래치 버텍스 배열. (정점 4096 개, 정점마다 x, y, u, v 플로트 4 개)
	//==============================================================================
	pub fn get_vertex_data(&mut self) -> &mut [f32] {
		&mut self.vertex_data
	}

	//==============================================================================
	/// 흰색 텍스처 반환.
	///
	/// # 돌려줌
	/// 1 x 1 흰색 텍스처. (단색 그리기에 쓴다)
	//==============================================================================
	pub fn get_white_texture(&self) -> GlTexture {
		self.white_texture
	}

	//==============================================================================
	/// 흰색 반환.
	///
	/// # 돌려줌
	/// 흰색. (draw_vertices 에 텍스처 색 그대로 그릴 때 넘긴다)
	//==============================================================================
	pub fn get_white_color(&self) -> Color {
		self.white_color
	}

	//==============================================================================
	/// 이미지 텍스처 캐시 반환.
	///
	/// # 돌려줌
	/// 이미지 텍스처 캐시.
	//==============================================================================
	pub fn get_image_texture_cache(&self) -> &ImageTextureCache {
		&self.image_texture_cache
	}

	//==============================================================================
	/// 문자열 텍스처 캐시 반환. (폰트 등록)
	///
	/// # 돌려줌
	/// 문자열 텍스처 캐시.
	//==============================================================================
	pub fn get_text_string_texture_cache(&mut self) -> &mut TextStringTextureCache {
		&mut self.text_string_texture_cache
	}
}

//==============================================================================
/// GL 의 묶인 것이 있는지. (read_*_binding 이 glow 로 읽기 전에 본다)
/// - 웹의 glow 는 묶인 것이 없을 때(null) 읽으면 "A resource was created externally" 로 패닉한다.
///   그래서 웹은 플랫폼 층이 들고 있는 WebGL2 컨텍스트로 먼저 null 인지 보고, 묶인 것이 있을 때만 glow 로 읽는다. 데스크탑 glow 는 0 을 None 으로 준다.
//==============================================================================
pub(crate) fn is_gl_binding_present(parameter: u32) -> bool {
	#[cfg(target_arch = "wasm32")]
	{
		crate::platform::is_gl_binding_present(parameter)
	}
	#[cfg(not(target_arch = "wasm32"))]
	{
		let _ = parameter;
		true
	}
}

//==============================================================================
/// 기본 프레임버퍼가 멀티샘플인지 읽기. (원본 getContextAttributes().antialias, 기본 프레임버퍼가 묶여 있지 않으면 None)
/// - 웹은 원본처럼 컨텍스트 속성 antialias 를 본다. 데스크탑은 기본 프레임버퍼의 SAMPLES 를 읽는다. (창을 멀티샘플 4 로 짓고, 안 되면 표본 하나로 짓는다)
//==============================================================================
fn read_default_framebuffer_multisampled(gl: &GlContext) -> Option<bool> {
	#[cfg(target_arch = "wasm32")]
	{
		let _ = gl;
		Some(crate::platform::is_default_framebuffer_antialiased())
	}
	#[cfg(not(target_arch = "wasm32"))]
	{
		if read_framebuffer_binding(gl).is_some() {
			return None;
		}
		Some(gl.read_current_sample_count(None) > 1)
	}
}

//==============================================================================
/// 묶음 셰이더의 유니폼 자리와 마지막에 올린 값. (유니폼은 프로그램에 남으므로 같은 값은 다시 올리지 않는다, 프레임을 시작할 때 잊는다)
//==============================================================================
#[derive(Default)]
struct BatchUniformMemory {
	/// projectionMatrix, framebufferHeight, clipRectList 의 자리.
	location_list: [Option<GlUniformLocation>; 3],
	/// 올린 투영 행렬과 드로잉 버퍼의 높이. (모르면 None)
	projection: Option<([f32; 9], i32)>,
	/// 올린 자르기 사각형. (앞에서부터, 모르면 비어 있다)
	clip_rect_data: Vec<f32>,
}

impl BatchUniformMemory {
	//==============================================================================
	/// 올린 값 잊기. (자리는 그대로)
	//==============================================================================
	fn forget_values(&mut self) {
		self.projection = None;
		self.clip_rect_data.clear();
	}

	//==============================================================================
	/// 바뀐 것만 올리기. (묶음 셰이더를 쓰는 중에 부른다)
	///
	/// # 인자
	/// - `projection_matrix`: 투영 행렬.
	/// - `framebuffer_height`: 드로잉 버퍼의 높이. (픽셀)
	/// - `clip_rect_data`: 이 묶음이 쓰는 자르기 사각형. (넷씩)
	//==============================================================================
	fn upload(&mut self, gl: &GlContext, projection_matrix: &[f32; 9], framebuffer_height: i32, clip_rect_data: &[f32]) {
		let [projection_matrix_location, framebuffer_height_location, clip_rect_list_location] = &self.location_list;
		if self.projection != Some((*projection_matrix, framebuffer_height)) {
			self.projection = Some((*projection_matrix, framebuffer_height));
			unsafe {
				gl.uniform_matrix_3_f32_slice(projection_matrix_location.as_ref(), false, projection_matrix);
				gl.uniform_1_f32(framebuffer_height_location.as_ref(), framebuffer_height as f32);
			}
		}
		if !self.clip_rect_data.starts_with(clip_rect_data) {
			// 앞서 더 많이 올렸으면 뒤의 것은 그대로 남아 있다.
			let kept_count = clip_rect_data.len().min(self.clip_rect_data.len());
			self.clip_rect_data[..kept_count].copy_from_slice(&clip_rect_data[..kept_count]);
			self.clip_rect_data.extend_from_slice(&clip_rect_data[kept_count..]);
			unsafe {
				gl.uniform_4_f32_slice(clip_rect_list_location.as_ref(), clip_rect_data);
			}
		}
	}
}

//==============================================================================
/// 자르기 사각형 표 짓기. (0 번 칸은 자르지 않는 칸)
//==============================================================================
fn create_batch_clip_rect_data() -> [f32; BATCH_CLIP_SLOT_CAPACITY * 4] {
	let mut clip_rect_data = [0.0f32; BATCH_CLIP_SLOT_CAPACITY * 4];
	clip_rect_data[0] = -BATCH_UNCLIPPED_EXTENT;
	clip_rect_data[1] = -BATCH_UNCLIPPED_EXTENT;
	clip_rect_data[2] = BATCH_UNCLIPPED_EXTENT;
	clip_rect_data[3] = BATCH_UNCLIPPED_EXTENT;
	clip_rect_data
}

//==============================================================================
/// 지금 묶인 프레임버퍼 읽기. (앞의 것을 돌려 놓을 때, 원본 getParameter(FRAMEBUFFER_BINDING), 기본 프레임버퍼면 None)
//==============================================================================
pub(crate) fn read_framebuffer_binding(gl: &GlContext) -> Option<<glow::Context as glow::HasContext>::Framebuffer> {
	crate::core::glstatecache::read_draw_framebuffer(gl, || {
		if !is_gl_binding_present(glow::FRAMEBUFFER_BINDING) {
			return None;
		}
		unsafe {
			gl.read_opengl("get_parameter_framebuffer").get_parameter_framebuffer(glow::FRAMEBUFFER_BINDING)
		}
	})
}

//==============================================================================
/// 지금 유닛에 묶인 2D 텍스처 읽기. (원본 getParameter(TEXTURE_BINDING_2D))
//==============================================================================
pub(crate) fn read_texture_binding(gl: &GlContext) -> Option<GlTexture> {
	crate::core::glstatecache::read_texture_binding_2d(gl, || {
		if !is_gl_binding_present(glow::TEXTURE_BINDING_2D) {
			return None;
		}
		unsafe {
			gl.read_opengl("get_parameter_texture").get_parameter_texture(glow::TEXTURE_BINDING_2D)
		}
	})
}

//==============================================================================
/// 지금 쓰는 셰이더 프로그램 읽기. (원본 getParameter(CURRENT_PROGRAM))
//==============================================================================
pub(crate) fn read_program_binding(gl: &GlContext) -> Option<GlProgram> {
	crate::core::glstatecache::read_program(gl, || {
		if !is_gl_binding_present(glow::CURRENT_PROGRAM) {
			return None;
		}
		unsafe {
			gl.read_opengl("get_parameter_program").get_parameter_program(glow::CURRENT_PROGRAM)
		}
	})
}

//==============================================================================
/// 지금 묶인 버텍스 어레이 읽기. (원본 getParameter(VERTEX_ARRAY_BINDING))
//==============================================================================
pub(crate) fn read_vertex_array_binding(gl: &GlContext) -> Option<GlVertexArray> {
	crate::core::glstatecache::read_vertex_array(gl, || {
		if !is_gl_binding_present(glow::VERTEX_ARRAY_BINDING) {
			return None;
		}
		unsafe {
			gl.read_opengl("get_parameter_vertex_array").get_parameter_vertex_array(glow::VERTEX_ARRAY_BINDING)
		}
	})
}

//==============================================================================
/// 폴리라인의 두 점이 한 점으로 볼 만큼 가까운지. (원본 isNearPosition)
//==============================================================================
fn is_near_position(first_position: Vector2, second_position: Vector2) -> bool {
	let delta_x = second_position.x - first_position.x;
	let delta_y = second_position.y - first_position.y;
	delta_x * delta_x + delta_y * delta_y <= POLYLINE_MINIMUM_SQUARED_DISTANCE
}

//==============================================================================
/// 폴리라인에서 겹친 이웃 점을 하나로 줄인 목록. (겹친 점이 없으면 받은 목록 그대로 빌려 준다, 원본 compactPolylinePositions)
///
/// # 인자
/// - `positions`: 선이 지날 점 목록.
/// - `is_closed`: 참이면 마지막 점과 첫 점이 겹칠 때 마지막 점도 뺀다.
///
/// # 돌려줌
/// 이웃한 점이 모두 떨어진 목록.
//==============================================================================
fn compact_polyline_positions(positions: &[Vector2], is_closed: bool) -> std::borrow::Cow<'_, [Vector2]> {
	let is_end_near = is_closed && positions.len() > 1 && is_near_position(positions[positions.len() - 1], positions[0]);
	if !is_end_near && !positions.windows(2).any(|pair| is_near_position(pair[0], pair[1])) {
		return std::borrow::Cow::Borrowed(positions);
	}
	let mut points: Vec<Vector2> = Vec::with_capacity(positions.len());
	for position in positions {
		if points.last().is_none_or(|last_position| !is_near_position(*last_position, *position)) {
			points.push(*position);
		}
	}
	while is_closed && points.len() > 1 && is_near_position(points[points.len() - 1], points[0]) {
		points.pop();
	}
	std::borrow::Cow::Owned(points)
}

//==============================================================================
/// 정점들이 덮는 영역을 떠 올 영역으로. (원본 measureBackdropRect)
/// - 변환으로 옮긴 경계 상자를 픽셀 경계로 넓히고 화면으로 자른 GL 픽셀(왼쪽 아래 원점) 영역이다. 화면에 걸치지 않으면 None.
//==============================================================================
fn measure_backdrop_rect(vertex_values: &[f32], floats_per_vertex: usize, matrix: TransformMatrix, viewport_width: i32, viewport_height: i32) -> Option<BackdropRect> {
	let mut minimum_x = f64::INFINITY;
	let mut minimum_y = f64::INFINITY;
	let mut maximum_x = f64::NEG_INFINITY;
	let mut maximum_y = f64::NEG_INFINITY;
	for vertex_values in vertex_values.chunks_exact(floats_per_vertex) {
		let position_x = vertex_values[0];
		let position_y = vertex_values[1];
		let device_x = matrix.a * position_x as f64 + matrix.c * position_y as f64 + matrix.e;
		let device_y = matrix.b * position_x as f64 + matrix.d * position_y as f64 + matrix.f;
		minimum_x = minimum_x.min(device_x);
		minimum_y = minimum_y.min(device_y);
		maximum_x = maximum_x.max(device_x);
		maximum_y = maximum_y.max(device_y);
	}
	let left_x = minimum_x.floor().max(0.0);
	let top_y = minimum_y.floor().max(0.0);
	let right_x = maximum_x.ceil().min(viewport_width as f64);
	let bottom_y = maximum_y.ceil().min(viewport_height as f64);
	let is_visible = right_x > left_x && bottom_y > top_y;
	if !is_visible {
		return None;
	}
	Some(BackdropRect {
		x: left_x as i32,
		y: viewport_height - bottom_y as i32,
		width: (right_x - left_x) as i32,
		height: (bottom_y - top_y) as i32,
	})
}

//==============================================================================
/// 그릴 때마다 정점을 새로 올리는 버텍스 어레이와 정점 버퍼 짓기. (버텍스 어레이를 짓지 못하면 버퍼도 지운다)
///
/// # 인자
/// - `gl`: GL 컨텍스트.
/// - `shader_program`: 속성 자리를 찾을 셰이더.
/// - `label`: 버퍼의 이름.
/// - `byte_count`: 처음 잡을 크기. (0 이면 첫 올리기가 잡는다)
/// - `stride`: 정점 하나의 바이트.
/// - `attribute_layout`: (속성 이름, 꼴, 정점 안의 자리) 의 목록. (셰이더가 쓰지 않는 이름은 건너뛴다)
///
/// # 돌려줌
/// (버텍스 어레이, 정점 버퍼). 짓지 못하면 그 오류 글.
//==============================================================================
fn create_stream_vertex_input(gl: &GlContext, shader_program: &ShaderProgram, label: &str, byte_count: usize, stride: usize, attribute_layout: &[(&str, VertexFormat, usize)]) -> Result<(GlVertexArray, GlBuffer), String> {
	let vertex_buffer = gl.create_device_buffer(&BufferDescriptor::new_empty(label, BufferKind::Vertex, BufferUpdate::EveryFrame, byte_count))?;
	let mut vertex_input = VertexInputBuilder::new();
	vertex_input.add_buffer(vertex_buffer, stride, false, attribute_layout.iter().filter_map(|(attribute_name, format, offset)| shader_program.get_attribute_location(gl, attribute_name).map(|location| (location, *format, *offset))));
	match gl.create_device_vertex_input(&vertex_input.get_descriptor()) {
		Ok(vertex_array) => {
			Ok((vertex_array, vertex_buffer))
		}
		Err(error) => {
			gl.delete_device_buffer(vertex_buffer);
			Err(error)
		}
	}
}

//==============================================================================
/// f64 배열을 바이트 배열로 본다. (GL 버퍼 업로드용)
//==============================================================================
fn float_slice_to_bytes(values: &[f32]) -> &[u8] {
	unsafe {
		std::slice::from_raw_parts(values.as_ptr() as *const u8, std::mem::size_of_val(values))
	}
}

//==============================================================================
/// 나인 슬라이스 테두리의 그릴 두께. (그림의 두께에 배율을 곱한 값, 원본 scaleNineSliceThickness)
/// - 곱한 값을 32 비트 소수로 줄인다. 정수인 판 자리에 더하고 빼도 셈 오차가 없어, 이웃한 조각의 경계가 어떤 배율에서도 정확히 같은 수가 된다.
/// - 배율이 1 이면 받은 두께 그대로다.
///
/// # 인자
/// - `thickness`: 그림에서의 테두리 두께. (픽셀)
/// - `nine_slice_scale`: 테두리 배율.
///
/// # 돌려줌
/// 그릴 두께.
//==============================================================================
fn scale_nine_slice_thickness(thickness: f64, nine_slice_scale: f64) -> f64 {
	if nine_slice_scale == 1.0 {
		return thickness;
	}
	(thickness * nine_slice_scale) as f32 as f64
}

//==============================================================================
/// 나인패치의 원본과 그릴 사각형 목록. (draw_image_with_image_rect_and_nine_slice_scale 의 나누기 셈, GL 없이 시험한다)
/// - 사각형마다 [원본 왼쪽, 원본 위, 원본 너비, 원본 높이, 그릴 왼쪽, 그릴 위, 그릴 너비, 그릴 높이] 이다.
/// - image_rect 가 비었으면 image_width x image_height 그림 전체를 나눈다.
/// - nine_slice_scale 은 그릴 두께에만 걸린다. (0 이하는 0, 유한하지 않으면 1)
//==============================================================================
fn read_nine_slice_rects(image_width: f64, image_height: f64, position: Vector2, size: Vector2, image_rect: Rect, nine_slice: Rect, nine_slice_scale: f64) -> Vec<[f64; 8]> {
	let mut rect_list = Vec::with_capacity(9);
	let is_whole_image = image_rect.is_zero();
	let source_x = if is_whole_image { 0.0 } else { image_rect.position.x };
	let source_y = if is_whole_image { 0.0 } else { image_rect.position.y };
	let source_width = if is_whole_image { image_width } else { image_rect.size.x };
	let source_height = if is_whole_image { image_height } else { image_rect.size.y };
	let destination_x = position.x.floor();
	let destination_y = position.y.floor();
	let left = nine_slice.position.x;
	let top = nine_slice.position.y;
	let right = nine_slice.size.x;
	let bottom = nine_slice.size.y;

	// 테두리의 그릴 두께.
	let border_scale = if nine_slice_scale.is_finite() { nine_slice_scale.max(0.0) } else { 1.0 };
	let drawn_left = scale_nine_slice_thickness(left, border_scale);
	let drawn_top = scale_nine_slice_thickness(top, border_scale);
	let drawn_right = scale_nine_slice_thickness(right, border_scale);
	let drawn_bottom = scale_nine_slice_thickness(bottom, border_scale);

	// 최소 사이즈 제한 적용.
	let destination_width = size.x.ceil().max(drawn_left + drawn_right);
	let destination_height = size.y.ceil().max(drawn_top + drawn_bottom);

	let has_horizontal = left > 0.0 || right > 0.0;
	let has_vertical = top > 0.0 || bottom > 0.0;

	// 이웃한 조각은 같은 경계를 나눠 갖는다. (겹치면 비치는 그림의 이음매가 두 번 칠해진다)
	let read_edges = |start: f64, length: f64, first: f64, last: f64, is_sliced: bool| -> Vec<f64> {
		if is_sliced {
			vec![start, start + first, start + length - last, start + length]
		}
		else {
			vec![start, start + length]
		}
	};
	let source_x_list = read_edges(source_x, source_width, left, right, has_horizontal);
	let source_y_list = read_edges(source_y, source_height, top, bottom, has_vertical);
	let destination_x_list = read_edges(destination_x, destination_width, drawn_left, drawn_right, has_horizontal);
	let destination_y_list = read_edges(destination_y, destination_height, drawn_top, drawn_bottom, has_vertical);
	for (source_row, destination_row) in source_y_list.windows(2).zip(destination_y_list.windows(2)) {
		for (source_column, destination_column) in source_x_list.windows(2).zip(destination_x_list.windows(2)) {
			let rect = [
				source_column[0], source_row[0], source_column[1] - source_column[0], source_row[1] - source_row[0],
				destination_column[0], destination_row[0], destination_column[1] - destination_column[0], destination_row[1] - destination_row[0],
			];
			// 원본의 넓이가 없는 조각도 그릴 넓이가 있으면 그린다. (두께의 합이 그림 크기와 같으면 가운데는 두 테두리가 만나는 자리의 색을 늘려 채운다)
			if rect[6] > 0.0 && rect[7] > 0.0 {
				rect_list.push(rect);
			}
		}
	}
	rect_list
}

#[cfg(test)]
mod nine_slice_image_rect_tests {
	//==============================================================================
	//! 그림 조각 안 나인 슬라이스 시험. (원본 tests/core/nineslicerect.test.mjs 와 같은 검사)
	//! - 조각의 왼쪽 위만큼 원본 자리를 옮겨 아홉 조각을 나누고, 그릴 자리와 크기는 그림 전체로 나눌 때와 같다.
	//! - 조각이 비었으면 그림 전체다. 가로만, 세로만, 쪼개기 없음 갈래도 조각 안에서 나눈다.
	//==============================================================================
	use super::read_nine_slice_rects;
	use crate::{Rect, Vector2};

	//==============================================================================
	/// 조각을 주면 원본 자리만 조각의 왼쪽 위만큼 옮고 그릴 자리와 크기는 그대로인지. (빈 조각, 가로만, 세로만, 쪼개기 없음)
	//==============================================================================
	#[test]
	fn nine_slice_follows_image_rect() {
		let position = Vector2::create(10.4, 20.6);
		let size = Vector2::create(400.0, 64.0);
		let frame_rect = Rect::create(256.0, 0.0, 128.0, 64.0);
		let slice_list = [Rect::create(16.0, 16.0, 16.0, 16.0), Rect::create(16.0, 0.0, 8.0, 0.0), Rect::create(0.0, 12.0, 0.0, 20.0), Rect::zero()];
		for nine_slice in slice_list {
			// 조각 안의 결과는 128x64 그림 하나를 나눈 것을 조각 자리만큼 옮긴 것과 같다.
			let frame_rects = read_nine_slice_rects(512.0, 512.0, position, size, frame_rect, nine_slice, 1.0);
			let expected_rects: Vec<[f64; 8]> = read_nine_slice_rects(128.0, 64.0, position, size, Rect::zero(), nine_slice, 1.0).into_iter().map(|mut rect| {
				rect[0] += frame_rect.position.x;
				rect[1] += frame_rect.position.y;
				rect
			}).collect();
			assert_eq!(frame_rects, expected_rects);
			// 조각이 비었으면 그림 전체.
			let whole_rects = read_nine_slice_rects(512.0, 512.0, position, size, Rect::zero(), nine_slice, 1.0);
			assert_eq!(whole_rects.last().map(|rect| rect[0] + rect[2]), Some(512.0));
		}
		// 가로세로 쪼개기의 첫 조각과 끝 조각 자리. (원본 시험과 같은 수)
		let corner_rects = read_nine_slice_rects(512.0, 512.0, position, size, frame_rect, Rect::create(16.0, 16.0, 16.0, 16.0), 1.0);
		assert_eq!(corner_rects.len(), 9);
		assert_eq!(corner_rects[0], [256.0, 0.0, 16.0, 16.0, 10.0, 20.0, 16.0, 16.0]);
		assert_eq!(corner_rects[8], [368.0, 48.0, 16.0, 16.0, 394.0, 68.0, 16.0, 16.0]);
	}

	//==============================================================================
	/// 이웃한 조각이 겹치지 않고 경계를 나눠 갖는지. (그린 넓이의 합이 판의 넓이와 같다, 넓이 없는 조각은 넣지 않는다)
	//==============================================================================
	#[test]
	fn nine_slice_pieces_share_edges() {
		let position = Vector2::create(10.4, 20.6);
		let size = Vector2::create(400.0, 64.0);
		for (nine_slice, piece_count) in [(Rect::create(16.0, 16.0, 16.0, 16.0), 9), (Rect::create(16.0, 0.0, 8.0, 0.0), 3), (Rect::create(0.0, 12.0, 0.0, 20.0), 3), (Rect::create(0.0, 0.0, 20.0, 20.0), 4), (Rect::zero(), 1)] {
			let rect_list = read_nine_slice_rects(128.0, 64.0, position, size, Rect::zero(), nine_slice, 1.0);
			assert_eq!(rect_list.len(), piece_count);
			assert_eq!(rect_list.iter().map(|rect| rect[6] * rect[7]).sum::<f64>(), 400.0 * 64.0);
			assert_eq!(rect_list.iter().map(|rect| rect[2] * rect[3]).sum::<f64>(), 128.0 * 64.0);
		}
		// 판이 경계 두께의 합과 같으면 가운데 조각은 넓이가 없어 빠진다.
		assert_eq!(read_nine_slice_rects(128.0, 64.0, position, Vector2::create(32.0, 32.0), Rect::zero(), Rect::create(16.0, 16.0, 16.0, 16.0), 1.0).len(), 4);
		// 두께의 합이 그림 크기와 같으면 가운데의 원본은 넓이가 없지만, 두 테두리가 만나는 자리의 색을 늘려 판을 빈틈없이 채운다. (알약 단추 그림)
		for (nine_slice, piece_count) in [(Rect::create(64.0, 32.0, 64.0, 32.0), 9), (Rect::create(64.0, 0.0, 64.0, 0.0), 3), (Rect::create(0.0, 32.0, 0.0, 32.0), 3), (Rect::create(70.0, 40.0, 70.0, 40.0), 9)] {
			let rect_list = read_nine_slice_rects(128.0, 64.0, position, Vector2::create(400.0, 200.0), Rect::zero(), nine_slice, 1.0);
			assert_eq!(rect_list.len(), piece_count);
			assert_eq!(rect_list.iter().map(|rect| rect[6] * rect[7]).sum::<f64>(), 400.0 * 200.0);
		}
	}

	//==============================================================================
	/// 테두리 배율이 그릴 두께에만 걸리고, 어떤 배율에서도 이웃한 조각의 경계가 정확히 같은 수인지. (배율 1 과 유한하지 않은 배율은 배율 없는 것과 같고, 0 이하는 가운데만 늘린다)
	//==============================================================================
	#[test]
	fn nine_slice_scale_keeps_shared_edges() {
		let position = Vector2::create(10.4, 20.6);
		let size = Vector2::create(400.0, 64.0);
		let corner_slice = Rect::create(16.0, 12.0, 8.0, 20.0);
		let half_rects = read_nine_slice_rects(128.0, 64.0, position, size, Rect::zero(), corner_slice, 0.5);
		assert_eq!(half_rects.len(), 9);
		assert_eq!(half_rects[0], [0.0, 0.0, 16.0, 12.0, 10.0, 20.0, 8.0, 6.0]);
		assert_eq!(half_rects[8], [120.0, 44.0, 8.0, 20.0, 406.0, 74.0, 4.0, 10.0]);
		let double_rects = read_nine_slice_rects(128.0, 64.0, position, size, Rect::zero(), corner_slice, 2.0);
		assert_eq!(double_rects[0], [0.0, 0.0, 16.0, 12.0, 10.0, 20.0, 32.0, 24.0]);
		// 배율 2 는 위아래 두께의 합(64)이 판의 높이와 같아 가운데 줄이 빠진다.
		assert_eq!(double_rects.len(), 6);
		// 판이 배율을 곱한 두께의 합보다 작으면 그 합으로 늘린다.
		let minimum_rects: Vec<[f64; 4]> = read_nine_slice_rects(128.0, 64.0, position, Vector2::create(10.0, 10.0), Rect::zero(), corner_slice, 0.5).iter().map(|rect| [rect[4], rect[5], rect[6], rect[7]]).collect();
		assert_eq!(minimum_rects, vec![[10.0, 20.0, 8.0, 6.0], [18.0, 20.0, 4.0, 6.0], [10.0, 26.0, 8.0, 10.0], [18.0, 26.0, 4.0, 10.0]]);
		// 유한하지 않은 배율은 1 로 본다. 정수가 아닌 두께도 배율 1 이면 받은 두께 그대로다.
		for nine_slice in [corner_slice, Rect::create(16.3, 12.7, 8.1, 20.9), Rect::zero()] {
			let plain_rects = read_nine_slice_rects(128.0, 64.0, position, size, Rect::zero(), nine_slice, 1.0);
			assert_eq!(plain_rects[0][6], if nine_slice.position.x > 0.0 { 10.0 + nine_slice.position.x - 10.0 } else { 400.0 });
			for nine_slice_scale in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
				assert_eq!(read_nine_slice_rects(128.0, 64.0, position, size, Rect::zero(), nine_slice, nine_slice_scale), plain_rects);
			}
		}
		// 0 이하는 테두리가 없어지고 가운데 조각이 판 전체를 채운다.
		for nine_slice_scale in [0.0, -0.5] {
			assert_eq!(read_nine_slice_rects(128.0, 64.0, position, size, Rect::zero(), corner_slice, nine_slice_scale), vec![[16.0, 12.0, 104.0, 32.0, 10.0, 20.0, 400.0, 64.0]]);
		}
		// 어떤 배율에서도 한 조각의 끝이 다음 조각의 처음과 정확히 같은 수이고, 판을 빈틈없이 채운다.
		for step in 1..=400 {
			let nine_slice_scale = step as f64 * 0.00731;
			let step_position = Vector2::create(-1234.5 + step as f64 * 7.3, step as f64 * 3.1);
			let rect_list = read_nine_slice_rects(128.0, 64.0, step_position, Vector2::create(401.2, 97.7), Rect::zero(), Rect::create(16.3, 12.0, 8.0, 20.7), nine_slice_scale);
			assert_eq!(rect_list.len(), 9, "배율 {}", nine_slice_scale);
			for row_index in 0..3 {
				for column_index in 0..3 {
					let rect = rect_list[row_index * 3 + column_index];
					if column_index < 2 {
						assert_eq!(rect[4] + rect[6], rect_list[row_index * 3 + column_index + 1][4], "배율 {} 의 가로 경계", nine_slice_scale);
					}
					if row_index < 2 {
						assert_eq!(rect[5] + rect[7], rect_list[(row_index + 1) * 3 + column_index][5], "배율 {} 의 세로 경계", nine_slice_scale);
					}
				}
			}
			assert_eq!(rect_list[2][4] + rect_list[2][6] - rect_list[0][4], 402.0);
			assert_eq!(rect_list[6][5] + rect_list[6][7] - rect_list[0][5], 98.0);
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	/// 시험에 쓰는 프리멀티플라이드 색. (r, g, b, a, 알파를 곱한 값)
	const SAMPLE_COLOR_LIST: [[f64; 4]; 6] = [[0.0, 0.0, 0.0, 0.0], [0.2, 0.1, 0.05, 0.35], [0.5, 0.25, 0.0, 0.5], [0.9, 0.4, 0.1, 1.0], [0.0, 0.6, 0.3, 0.75], [1.0, 1.0, 1.0, 1.0]];

	//==============================================================================
	/// GL 블렌드 계수 값. (채널마다, 알파 채널은 색 계수도 알파 성분을 쓴다)
	//==============================================================================
	fn read_factor_value(factor: u32, source: [f64; 4], destination: [f64; 4], channel: usize) -> f64 {
		match factor {
			glow::ZERO => {
				0.0
			}
			glow::ONE => {
				1.0
			}
			glow::SRC_ALPHA => {
				source[3]
			}
			glow::ONE_MINUS_SRC_ALPHA => {
				1.0 - source[3]
			}
			glow::DST_ALPHA => {
				destination[3]
			}
			glow::ONE_MINUS_DST_ALPHA => {
				1.0 - destination[3]
			}
			glow::DST_COLOR => {
				destination[channel]
			}
			glow::ONE_MINUS_SRC_COLOR => {
				1.0 - source[channel]
			}
			_ => {
				panic!("시험이 모르는 계수 {}", factor);
			}
		}
	}

	//==============================================================================
	/// 고정 블렌딩 한 번. (GL 의 FUNC_ADD, 결과는 0 ~ 1 로 자른다)
	//==============================================================================
	fn blend_with_function(blend_mode: BlendMode, source: [f64; 4], destination: [f64; 4]) -> [f64; 4] {
		let (source_factor, destination_factor) = blend_mode.get_blend_function().expect("고정 블렌딩 모드");
		let mut result = [0.0; 4];
		for channel in 0..4 {
			let value = source[channel] * read_factor_value(source_factor, source, destination, channel) + destination[channel] * read_factor_value(destination_factor, source, destination, channel);
			result[channel] = value.clamp(0.0, 1.0);
		}
		result
	}

	//==============================================================================
	/// W3C 9.1 장의 Fa, Fb. (포터 더프 연산자)
	//==============================================================================
	fn read_porter_duff_fractions(blend_mode: BlendMode, source_alpha: f64, backdrop_alpha: f64) -> (f64, f64) {
		match blend_mode {
			BlendMode::Copy => {
				(1.0, 0.0)
			}
			BlendMode::Normal => {
				(1.0, 1.0 - source_alpha)
			}
			BlendMode::DestinationOver => {
				(1.0 - backdrop_alpha, 1.0)
			}
			BlendMode::SourceIn => {
				(backdrop_alpha, 0.0)
			}
			BlendMode::DestinationIn => {
				(0.0, source_alpha)
			}
			BlendMode::SourceOut => {
				(1.0 - backdrop_alpha, 0.0)
			}
			BlendMode::DestinationOut => {
				(0.0, 1.0 - source_alpha)
			}
			BlendMode::SourceAtop => {
				(backdrop_alpha, 1.0 - source_alpha)
			}
			BlendMode::DestinationAtop => {
				(1.0 - backdrop_alpha, source_alpha)
			}
			BlendMode::Xor => {
				(1.0 - backdrop_alpha, 1.0 - source_alpha)
			}
			BlendMode::Lighter => {
				(1.0, 1.0)
			}
			_ => {
				panic!("포터 더프 연산자가 아님 {:?}", blend_mode);
			}
		}
	}

	//==============================================================================
	/// W3C 6 장 일반식의 source-over 섞기. (co = cs x (1 - αb) + cb x (1 - αs) + αs x αb x B(Cb, Cs), 알파는 source-over)
	//==============================================================================
	fn blend_with_general_formula(source: [f64; 4], backdrop: [f64; 4], blend: impl Fn(f64, f64) -> f64) -> [f64; 4] {
		let source_alpha = source[3];
		let backdrop_alpha = backdrop[3];
		let mut result = [0.0; 4];
		for channel in 0..3 {
			let straight_source = if source_alpha > 0.0 {
				source[channel] / source_alpha
			}
			else {
				0.0
			};
			let straight_backdrop = if backdrop_alpha > 0.0 {
				backdrop[channel] / backdrop_alpha
			}
			else {
				0.0
			};
			result[channel] = source[channel] * (1.0 - backdrop_alpha) + backdrop[channel] * (1.0 - source_alpha) + source_alpha * backdrop_alpha * blend(straight_backdrop, straight_source).clamp(0.0, 1.0);
		}
		result[3] = source_alpha + backdrop_alpha * (1.0 - source_alpha);
		result
	}

	//==============================================================================
	/// 두 색이 거의 같은지.
	//==============================================================================
	fn assert_color_near(actual: [f64; 4], expected: [f64; 4], description: &str) {
		for channel in 0..4 {
			assert!((actual[channel] - expected[channel]).abs() < 1e-5, "{} 채널 {}: {} 이어야 하는데 {}", description, channel, expected[channel], actual[channel]);
		}
	}

	//==============================================================================
	/// 26 가지가 고정 블렌딩 13 가지와 셰이더 섞기 13 가지로 빠짐없이 나뉘고, 셰이더 섞기 번호는 1 ~ 13 이 하나씩인지.
	//==============================================================================
	#[test]
	fn blend_modes_split_into_fixed_and_shader() {
		let mut fixed_count = 0;
		let mut shader_index_list = Vec::new();
		for (blend_mode, blend_mode_name) in BLEND_MODE_NAME_TABLE {
			assert_eq!(BlendMode::from_name(blend_mode_name), Some(blend_mode));
			let is_fixed = blend_mode.get_blend_function().is_some();
			let shader_blend_mode_index = blend_mode.get_shader_blend_mode_index();
			assert!(is_fixed != (shader_blend_mode_index > 0), "{} 는 고정과 셰이더 가운데 하나여야 한다", blend_mode_name);
			if is_fixed {
				fixed_count += 1;
			}
			else {
				shader_index_list.push(shader_blend_mode_index);
			}
		}
		shader_index_list.sort();
		assert_eq!(fixed_count, 13);
		assert_eq!(shader_index_list, (1..=13).collect::<Vec<i32>>());
	}

	//==============================================================================
	/// 포터 더프 연산자의 고정 블렌딩 계수가 W3C 9.1 장 식(co = αs x Fa x Cs + αb x Fb x Cb, αo = αs x Fa + αb x Fb)과 같은지. (바탕이 반투명, 투명이어도)
	//==============================================================================
	#[test]
	fn fixed_blend_factors_match_porter_duff() {
		let porter_duff_mode_list = [BlendMode::Copy, BlendMode::Normal, BlendMode::DestinationOver, BlendMode::SourceIn, BlendMode::DestinationIn, BlendMode::SourceOut, BlendMode::DestinationOut, BlendMode::SourceAtop, BlendMode::DestinationAtop, BlendMode::Xor, BlendMode::Lighter];
		for blend_mode in porter_duff_mode_list {
			for source in SAMPLE_COLOR_LIST {
				for backdrop in SAMPLE_COLOR_LIST {
					let (source_fraction, backdrop_fraction) = read_porter_duff_fractions(blend_mode, source[3], backdrop[3]);
					let mut expected = [0.0; 4];
					for channel in 0..4 {
						expected[channel] = (source[channel] * source_fraction + backdrop[channel] * backdrop_fraction).clamp(0.0, 1.0);
					}
					let actual = blend_with_function(blend_mode, source, backdrop);
					assert_color_near(actual, expected, blend_mode.get_name());
				}
			}
		}
	}

	//==============================================================================
	/// Screen 은 어느 바탕에서나, Multiply 는 불투명한 바탕에서 고정 블렌딩이 W3C 일반식과 같은지.
	/// - Multiply 고정 블렌딩(DST_COLOR, ONE_MINUS_SRC_ALPHA)은 바탕이 반투명하면 cs x (1 - αb) 항이 빠지고 알파가 바탕 알파로 남는다. (기본 화면은 불투명이다)
	///   그래서 렌더 타겟에서는 셰이더로 섞는다. (multiply_shader_blend_index_is_separate, shader_output_with_source_over_matches_general_formula)
	//==============================================================================
	#[test]
	fn multiply_and_screen_factors_match_general_formula() {
		for source in SAMPLE_COLOR_LIST {
			for backdrop in SAMPLE_COLOR_LIST {
				let screen_expected = blend_with_general_formula(source, backdrop, |backdrop_value, source_value| backdrop_value + source_value - backdrop_value * source_value);
				assert_color_near(blend_with_function(BlendMode::Screen, source, backdrop), screen_expected, "screen");
				if backdrop[3] == 1.0 {
					let multiply_expected = blend_with_general_formula(source, backdrop, |backdrop_value, source_value| backdrop_value * source_value);
					assert_color_near(blend_with_function(BlendMode::Multiply, source, backdrop), multiply_expected, "multiply");
				}
			}
		}
	}

	//==============================================================================
	/// blend_equation MIN / MAX 가 반투명 소스에서 W3C darken, lighten 과 다른지. (Darken, Lighten 을 셰이더로 섞는 까닭)
	//==============================================================================
	#[test]
	fn minimum_maximum_equations_differ_from_darken_lighten() {
		let backdrop = [0.2, 0.2, 0.2, 1.0];
		let half_black = [0.0, 0.0, 0.0, 0.5];
		let half_white = [0.5, 0.5, 0.5, 0.5];
		let darken = blend_with_general_formula(half_black, backdrop, |backdrop_value: f64, source_value: f64| backdrop_value.min(source_value));
		let lighten = blend_with_general_formula(half_white, backdrop, |backdrop_value: f64, source_value: f64| backdrop_value.max(source_value));
		assert!((darken[0] - 0.1).abs() < 1e-6);
		assert!((lighten[0] - 0.6).abs() < 1e-6);
		assert!((half_black[0].min(backdrop[0]) - darken[0]).abs() > 0.05);
		assert!((half_white[0].max(backdrop[0]) - lighten[0]).abs() > 0.05);
	}

	//==============================================================================
	/// 셰이더가 내보내는 (Cs' x αs, αs) 를 고정 블렌딩 source-over 로 합성하면 W3C 6 장 일반식과 같은지. (blendWithBackdrop 뒤의 셈)
	//==============================================================================
	#[test]
	fn shader_output_with_source_over_matches_general_formula() {
		let blend_list: [fn(f64, f64) -> f64; 4] = [
			|backdrop_value, source_value| backdrop_value * source_value,
			|backdrop_value, source_value| (backdrop_value - source_value).abs(),
			|backdrop_value, source_value| backdrop_value + source_value - 2.0 * backdrop_value * source_value,
			|backdrop_value, source_value| {
				if source_value <= 0.5 {
					backdrop_value * 2.0 * source_value
				}
				else {
					let screen_value = 2.0 * source_value - 1.0;
					backdrop_value + screen_value - backdrop_value * screen_value
				}
			},
		];
		for blend in blend_list {
			for source in SAMPLE_COLOR_LIST {
				for backdrop in SAMPLE_COLOR_LIST {
					let source_alpha = source[3];
					let backdrop_alpha = backdrop[3];
					let mut shader_output = [0.0, 0.0, 0.0, source_alpha];
					for channel in 0..3 {
						let straight_source = if source_alpha > 0.0 {
							source[channel] / source_alpha
						}
						else {
							0.0
						};
						let straight_backdrop = if backdrop_alpha > 0.0 {
							backdrop[channel] / backdrop_alpha
						}
						else {
							0.0
						};
						let blended_value = (1.0 - backdrop_alpha) * straight_source + backdrop_alpha * blend(straight_backdrop, straight_source).clamp(0.0, 1.0);
						shader_output[channel] = blended_value * source_alpha;
					}
					let actual = blend_with_function(BlendMode::Normal, shader_output, backdrop);
					let expected = blend_with_general_formula(source, backdrop, blend);
					assert_color_near(actual, expected, "shader output");
				}
			}
		}
	}

	//==============================================================================
	/// Multiply 를 렌더 타겟에서 섞는 셰이더 번호는 셰이더 섞기 13 가지와 겹치지 않고, 두 섞기 셰이더 글에 그 번호의 Cb x Cs 가 있는지.
	//==============================================================================
	#[test]
	fn multiply_shader_blend_index_is_separate() {
		for (blend_mode, _) in BLEND_MODE_NAME_TABLE {
			assert_ne!(blend_mode.get_shader_blend_mode_index(), MULTIPLY_SHADER_BLEND_MODE_INDEX);
		}
		assert_eq!(BlendMode::Multiply.get_shader_blend_mode_index(), 0);
		let multiply_branch = format!("if (blendModeIndex == {}) {{\n\t\treturn backdropColor * sourceColor;", MULTIPLY_SHADER_BLEND_MODE_INDEX);
		assert!(BLEND_FRAGMENTSHADER_SOURCE.contains(&multiply_branch));
		assert!(PARTICLE_BLEND_FRAGMENTSHADER_SOURCE.contains(&multiply_branch));
	}

	//==============================================================================
	/// 떠 올 영역이 변환을 받은 경계 상자를 픽셀로 넓히고 화면으로 자른 GL 픽셀 영역인지. (위아래가 뒤집힌다, 화면 밖은 None)
	//==============================================================================
	#[test]
	fn backdrop_rect_covers_transformed_bounds() {
		let quad_values = [10.2, 20.5, 0.0, 0.0, 40.0, 20.5, 1.0, 0.0, 10.2, 50.7, 0.0, 1.0];
		let backdrop_rect = measure_backdrop_rect(&quad_values, FLOATS_PER_VERTEX, TransformMatrix::identity(), 100, 80);
		assert_eq!(backdrop_rect, Some(BackdropRect { x: 10, y: 80 - 51, width: 30, height: 31 }));
		let mut matrix = TransformMatrix::identity();
		matrix.translate(-60.0, 0.0);
		assert_eq!(measure_backdrop_rect(&quad_values, FLOATS_PER_VERTEX, matrix, 100, 80), None);
		matrix.set_identity();
		matrix.translate(80.0, 40.0);
		assert_eq!(measure_backdrop_rect(&quad_values, FLOATS_PER_VERTEX, matrix, 100, 80), Some(BackdropRect { x: 90, y: 0, width: 10, height: 20 }));
		let left_rect = BackdropRect { x: 0, y: 0, width: 10, height: 10 };
		let touching_rect = BackdropRect { x: 10, y: 0, width: 10, height: 10 };
		let overlapping_rect = BackdropRect { x: 9, y: 9, width: 4, height: 4 };
		assert!(!left_rect.is_overlapping(&touching_rect));
		assert!(left_rect.is_overlapping(&overlapping_rect));
		assert_eq!(left_rect.union(&overlapping_rect), BackdropRect { x: 0, y: 0, width: 13, height: 13 });
	}

	//==============================================================================
	/// 폴리라인 정점이 버퍼보다 많아도 선분을 버리지 않고 이어 적는지. (버퍼가 찰 때마다 그 자리에서 끊고 다음 선분부터 잇는다)
	//==============================================================================
	#[test]
	fn polyline_keeps_segments_past_vertex_capacity() {
		// 점 10 개, 열린 선은 선분 9 개. 버퍼는 쿼드 4 개(정점 24 개)만 들어간다.
		let mut positions = Vec::new();
		for position_index in 0..10 {
			positions.push(Vector2::create(position_index as f64 * 10.0, 0.0));
		}
		let mut polyline_stroke = PolylineStroke::new();
		let segment_count = polyline_stroke.build(&compact_polyline_positions(&positions, false), 1.0, false);
		assert_eq!(segment_count, 9);
		let mut vertex_data = vec![0.0f32; 24 * FLOATS_PER_VERTEX];
		let mut written_vertex_count_list = Vec::new();
		let mut last_end_x = 0.0;
		let mut segment_index = 0;
		while segment_index < segment_count {
			let (vertex_count, next_segment_index) = polyline_stroke.write_vertices(&mut vertex_data, segment_index);
			assert!(next_segment_index > segment_index);
			written_vertex_count_list.push(vertex_count);
			// 이번에 적은 마지막 쿼드의 끝 x. (쿼드의 다섯째 정점이 끝 쪽 + 노멀)
			last_end_x = vertex_data[(vertex_count - 2) * FLOATS_PER_VERTEX];
			segment_index = next_segment_index;
		}
		assert_eq!(written_vertex_count_list, vec![24, 24, 6]);
		assert_eq!(written_vertex_count_list.iter().sum::<usize>(), segment_count * 6);
		// 마지막 선분은 마지막 점(90, 0)에서 끝난다. (열린 선의 끝은 늘이지 않는다)
		assert_eq!(last_end_x, 90.0);

		// 닫힌 선은 마지막 점과 첫 점을 잇는 선분이 하나 더 있고, 겹친 점은 하나로 줄인다.
		let closed_positions = [Vector2::create(0.0, 0.0), Vector2::create(0.0, 0.0), Vector2::create(10.0, 0.0), Vector2::create(10.0, 10.0)];
		let closed_segment_count = polyline_stroke.build(&compact_polyline_positions(&closed_positions, true), 1.0, true);
		assert_eq!(closed_segment_count, 3);
		let (closed_vertex_count, closed_next_segment_index) = polyline_stroke.write_vertices(&mut vertex_data, 0);
		assert_eq!(closed_vertex_count, 3 * 6);
		assert_eq!(closed_next_segment_index, closed_segment_count);
	}

	//==============================================================================
	// 진짜 GL 시험. (맥 CGL 로 창 없이 짓은 컨텍스트에 16 x 16 칸을 묶고 Graphic 으로 그린다, 원본 batchclipchrome, externalglstatechrome 과 같은 꼴)
	//==============================================================================
	#[cfg(target_os = "macos")]
	mod gl_tests {
		use super::*;
		use crate::core::gpumemorytracker::{GpuMemoryKind, GpuMemoryKindUsage};

		/// 시험 칸 한 변. (픽셀)
		const TARGET_SIZE: i32 = 16;
		/// 바탕색. (원본 시험의 #406080)
		const BACKGROUND_BYTES: [u8; 3] = [64, 96, 128];
		const FULLSCREEN_VERTEX_SHADER_SOURCE: &str = "#version 300 es\nvoid main() {\n\tvec2 position = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2)) * 2.0 - 1.0;\n\tgl_Position = vec4(position, 0.0, 1.0);\n}\n";
		const RED_FRAGMENT_SHADER_SOURCE: &str = "#version 300 es\nprecision highp float;\nout vec4 outputColor;\nvoid main() {\n\toutputColor = vec4(1.0, 0.0, 0.0, 1.0);\n}\n";

		/// 창 없는 컨텍스트에 Graphic 을 짓고, 색과 깊이 스텐실이 있는 16 x 16 칸을 묶어 프레임을 연다. (못 지으면 None, 시험을 건너뛴다)
		fn create_test_graphic() -> Option<Graphic> {
			let gl = crate::core::glstatecache::tests::create_surfaceless_opengl()?;
			let mut graphic = Graphic::new(gl, false, crate::core::colorspace::ColorSpace::Gamma).ok()?;
			unsafe {
				let gl = graphic.get_gl();
				let texture = gl.create_texture().unwrap();
				gl.bind_texture(glow::TEXTURE_2D, Some(texture));
				gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, TARGET_SIZE, TARGET_SIZE, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
				let renderbuffer = gl.create_renderbuffer().unwrap();
				gl.bind_renderbuffer(glow::RENDERBUFFER, Some(renderbuffer));
				gl.renderbuffer_storage(glow::RENDERBUFFER, glow::DEPTH24_STENCIL8, TARGET_SIZE, TARGET_SIZE);
				let framebuffer = gl.create_framebuffer().unwrap();
				gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
				gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(texture), 0);
				gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::DEPTH_STENCIL_ATTACHMENT, glow::RENDERBUFFER, Some(renderbuffer));
				assert_eq!(gl.check_framebuffer_status(glow::FRAMEBUFFER), glow::FRAMEBUFFER_COMPLETE);
			}
			graphic.apply_settings(TARGET_SIZE, TARGET_SIZE);
			Some(graphic)
		}

		/// 2D 좌표(왼쪽 위 원점)의 픽셀 읽기. (RGB)
		fn read_pixel(graphic: &mut Graphic, x: i32, y: i32) -> [u8; 3] {
			graphic.flush_batch();
			let mut pixel = [0u8; 4];
			unsafe {
				crate::core::glstatecache::pixel_store_i32(&graphic.gl, glow::PACK_ALIGNMENT, 1);
				graphic.gl.read_pixels(x, TARGET_SIZE - 1 - y, 1, 1, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixel)));
			}
			[pixel[0], pixel[1], pixel[2]]
		}

		/// 칸 전체를 한 색으로 칠하기.
		fn fill_target(graphic: &mut Graphic, bytes: [u8; 3]) {
			graphic.set_fill_color(Color::create_from_bytes(bytes[0], bytes[1], bytes[2], 255));
			graphic.draw_rect(Rect::create(0.0, 0.0, TARGET_SIZE as f64, TARGET_SIZE as f64));
		}

		/// 축에 맞는 자르기(셰이더 자르기) 안에서 바꿔 끼운 셰이더에 셰이더 섞기(overlay)를 주면, 덧그림 칸을 옮겨 섞을 때 자르기 밖을 덮지 않는지. (원본 eb4338b)
		#[test]
		fn shader_blend_override_keeps_outside_clip() {
			let Some(mut graphic) = create_test_graphic() else {
				eprintln!("graphic: 창 없는 GL 컨텍스트를 짓지 못해 건너뜀");
				return;
			};
			let vertex_shader_source = "#version 300 es\nin vec2 vertexPosition; in vec2 vertexTextureCoordinate; uniform mat3 projectionMatrix; uniform mat3 modelMatrix; out vec2 textureCoordinate;\nvoid main() { vec3 position = projectionMatrix * modelMatrix * vec3(vertexPosition, 1.0); gl_Position = vec4(position.xy, 0.0, 1.0); textureCoordinate = vertexTextureCoordinate; }";
			let fragment_shader_source = "#version 300 es\nprecision highp float; in vec2 textureCoordinate; uniform sampler2D mainTexture; uniform vec4 mainColor; uniform float globalAlpha; out vec4 outputColor;\nvoid main() { float alpha = texture(mainTexture, textureCoordinate).a * mainColor.a * globalAlpha; outputColor = vec4(vec3(1.0, 0.3, 0.1) * alpha, alpha); }";
			let override_program = Rc::new(ShaderProgram::new(&graphic.gl, vertex_shader_source, fragment_shader_source).unwrap());
			fill_target(&mut graphic, BACKGROUND_BYTES);
			graphic.begin_clip_rect(Rect::create(8.0, 0.0, 8.0, 16.0), 0.0);
			graphic.set_blend_mode(BlendMode::Overlay);
			graphic.set_shader_program_override(Some(override_program));
			graphic.set_fill_color(Color::create_from_bytes(255, 255, 255, 255));
			graphic.draw_rect(Rect::create(0.0, 0.0, 16.0, 16.0));
			graphic.set_shader_program_override(None);
			graphic.set_blend_mode(BlendMode::Normal);
			graphic.end_clip_rect();
			assert_eq!(read_pixel(&mut graphic, 3, 8), BACKGROUND_BYTES, "자르기 밖이 바탕색이 아니다");
			assert_ne!(read_pixel(&mut graphic, 12, 8), BACKGROUND_BYTES, "자르기 안은 섞여야 한다");
		}

		/// 묶음 셰이더의 유니폼: 바뀐 것만 올려도 프로그램에 남은 값은 묶음마다 늘 지금 값인지. (자르기 사각형이 늘고 줄고 바뀔 때, 드로잉 버퍼의 크기가 바뀔 때, 프레임을 새로 열 때)
		#[test]
		fn batch_uniforms_hold_current_values() {
			let Some(mut graphic) = create_test_graphic() else {
				eprintln!("graphic: 창 없는 GL 컨텍스트를 짓지 못해 건너뜀");
				return;
			};
			let check = |graphic: &mut Graphic, clip_list: &[[f32; 4]], size: i32| {
				graphic.flush_batch();
				let raw = graphic.gl.read_opengl("raw");
				let program = graphic.batch_shader_program.as_ref().expect("묶음 셰이더").get_program();
				let read_values = |name: &str, count: usize| {
					let mut value_list = vec![0.0f32; count];
					unsafe {
						let location = raw.get_uniform_location(program, name).expect("유니폼 자리");
						raw.get_uniform_f32(program, &location, &mut value_list);
					}
					value_list
				};
				assert_eq!(read_values("framebufferHeight", 1), [size as f32], "드로잉 버퍼의 높이");
				assert_eq!(read_values("projectionMatrix", 9)[0], 2.0 / size as f32, "투영 행렬");
				for (index, clip_rect) in clip_list.iter().enumerate() {
					assert_eq!(read_values(&format!("clipRectList[{}]", index + 1), 4), clip_rect, "자르기 사각형 {}", index + 1);
				}
			};
			let draw_clipped = |graphic: &mut Graphic, rect: Rect| {
				graphic.begin_clip_rect(rect, 0.0);
				graphic.draw_rect(Rect::create(0.0, 0.0, 16.0, 16.0));
				graphic.end_clip_rect();
			};
			draw_clipped(&mut graphic, Rect::create(1.0, 2.0, 3.0, 4.0));
			check(&mut graphic, &[[1.0, 2.0, 4.0, 6.0]], 16);
			// 둘로 는다. 하나로 줄며 바뀐다. 다시 둘이다.
			draw_clipped(&mut graphic, Rect::create(1.0, 2.0, 3.0, 4.0));
			draw_clipped(&mut graphic, Rect::create(5.0, 6.0, 7.0, 8.0));
			check(&mut graphic, &[[1.0, 2.0, 4.0, 6.0], [5.0, 6.0, 12.0, 14.0]], 16);
			draw_clipped(&mut graphic, Rect::create(3.0, 3.0, 3.0, 3.0));
			check(&mut graphic, &[[3.0, 3.0, 6.0, 6.0]], 16);
			draw_clipped(&mut graphic, Rect::create(3.0, 3.0, 3.0, 3.0));
			draw_clipped(&mut graphic, Rect::create(1.0, 1.0, 1.0, 1.0));
			check(&mut graphic, &[[3.0, 3.0, 6.0, 6.0], [1.0, 1.0, 2.0, 2.0]], 16);
			graphic.end_frame();
			graphic.apply_settings(TARGET_SIZE / 2, TARGET_SIZE / 2);
			draw_clipped(&mut graphic, Rect::create(3.0, 3.0, 3.0, 3.0));
			check(&mut graphic, &[[3.0, 3.0, 6.0, 6.0]], 8);
			// 이 프로그램의 유니폼을 밖에서 바꾼 것은 다음 프레임에 바로잡힌다.
			graphic.end_frame();
			unsafe {
				let program = graphic.batch_shader_program.as_ref().expect("묶음 셰이더").get_program();
				let raw = graphic.gl.read_opengl("raw");
				let location = raw.get_uniform_location(program, "framebufferHeight");
				crate::core::glstatecache::use_program(&graphic.gl, Some(program));
				raw.uniform_1_f32(location.as_ref(), 99.0);
			}
			graphic.apply_settings(TARGET_SIZE, TARGET_SIZE);
			draw_clipped(&mut graphic, Rect::create(3.0, 3.0, 3.0, 3.0));
			check(&mut graphic, &[[3.0, 3.0, 6.0, 6.0]], 16);
		}

		/// 투명도 층을 다시 열 때 지난 층의 깊이가 남지 않는지. (층 안의 깊이를 비우지 않는 바깥 패스, 깊이 0.5 의 사각형을 LESS 로, 원본 4e05c55)
		/// - 원본은 판 끝에 버린 깊이를 무시하는 드라이버를 흉내 낸다. 러스트는 층 칸을 버리지 않고 다시 쓰므로 지난 층의 깊이 0.5 가 그대로 남는 것으로 본다.
		#[test]
		fn opacity_layer_clears_depth() {
			let Some(mut graphic) = create_test_graphic() else {
				eprintln!("graphic: 창 없는 GL 컨텍스트를 짓지 못해 건너뜀");
				return;
			};
			let (red_program, vertex_array) = {
				let gl = graphic.get_gl();
				let red_program = ShaderProgram::new(gl, FULLSCREEN_VERTEX_SHADER_SOURCE, RED_FRAGMENT_SHADER_SOURCE).unwrap();
				let vertex_array = unsafe { gl.create_vertex_array().unwrap() };
				(red_program, vertex_array)
			};
			fill_target(&mut graphic, BACKGROUND_BYTES);
			for _ in 0..2 {
				fill_target(&mut graphic, BACKGROUND_BYTES);
				graphic.begin_opacity_layer();
				graphic.run_external_pass(false, |gl| unsafe {
					red_program.use_program(gl);
					gl.bind_vertex_array(Some(vertex_array));
					gl.disable(glow::BLEND);
					gl.enable(glow::DEPTH_TEST);
					gl.depth_func(glow::LESS);
					gl.depth_mask(true);
					crate::core::glstatecache::draw_arrays(gl, glow::TRIANGLES, 0, 3);
				});
				graphic.end_opacity_layer();
				assert_eq!(read_pixel(&mut graphic, 8, 8), [255, 0, 0], "투명도 층 안의 깊이를 비우지 않는 3D 패스가 가려졌다");
			}
		}

		/// 읽은 그림 미리 올리기: 제 것과 주인을 모르는 것(Graphic 이 하나뿐일 때)만 올리고, 시간 한도를 넘기면 남은 수를 돌려주는지. (원본 prepareLoadedImages)
		#[test]
		fn prepare_loaded_images_uploads_own_images() {
			let Some(mut graphic) = create_test_graphic() else {
				eprintln!("graphic: 창 없는 GL 컨텍스트를 짓지 못해 건너뜀");
				return;
			};
			let create_image = || Image::create_from_pixels(2, 2, [255u8, 102, 0, 255].repeat(4));
			let own_image = create_image();
			let unknown_owner_image = create_image();
			let other_owner_image = create_image();
			let empty_image = Image::create_from_pixels(0, 0, Vec::new());
			let owner = graphic.read_image_owner();
			crate::core::decodedimagestore::store(&own_image, Some(owner));
			crate::core::decodedimagestore::store(&unknown_owner_image, None);
			crate::core::decodedimagestore::store(&other_owner_image, Some(owner + 1));
			crate::core::decodedimagestore::store(&empty_image, Some(owner));
			assert!(!graphic.prepare_image(&empty_image), "크기가 0 인 그림은 올리지 않는다");
			// 시간 한도 0 이면 하나만 올리고 남은 수를 돌려준다.
			assert_eq!(graphic.prepare_loaded_images(0.0), 2);
			assert_eq!(graphic.prepare_loaded_images(f64::INFINITY), 0);
			assert_eq!(graphic.prepare_loaded_images(f64::INFINITY), 0);
			let is_uploaded = |graphic: &Graphic, image: &Rc<Image>| graphic.image_texture_cache.find_texture(image, true, false).is_some();
			assert!(is_uploaded(&graphic, &own_image), "제 그림을 올리지 않았다");
			assert!(is_uploaded(&graphic, &unknown_owner_image), "주인을 모르는 그림을 올리지 않았다 (Graphic 하나)");
			assert!(!is_uploaded(&graphic, &other_owner_image), "남의 그림을 올렸다");
			assert_eq!(crate::core::decodedimagestore::get_pending_image_list(owner + 1).len(), 1, "남의 그림은 맡긴 채로 남는다");
		}

		/// 게임이 run_external_pass 밖에서 GlContext 로 상태를 바꿔 두고 돌아와도 다음 2D 그리기가 제 상태를 다시 거는지. (원본 db99208, externalglstatechrome)
		/// 글 엔트리의 잉크 둘레 여백이 원본과 같다. (원본 getTextInkPadding: 채우기 2, 외곽선 ceil(max(두께 * 배율 / 2, 0.5)) + 2, 왼쪽으로 넘는 잉크가 없는 글은 펜 원점이 여백만큼 안쪽)
		#[test]
		fn text_entry_ink_padding_matches_original() {
			let mut graphic = match create_test_graphic() {
				Some(graphic) => {
					graphic
				}
				None => {
					return;
				}
			};
			let system_font_description = crate::core::textstringtexturecache::parse_font_string(&format!("10px {}", crate::base::platform::SYSTEM_FONT_STRING));
			graphic.get_text_string_texture_cache().set_system_font_chain(system_font_description.family_name_list);
			graphic.set_font_string("16px default");
			let fill_entry = graphic.get_text_entry(TextDrawKind::Fill, "Hamburg", 0.0, 1.0, TextDirection::Ltr).expect("fill entry");
			assert_eq!(fill_entry.pen_offset_x, 2.0, "채우기 여백");
			let fill_entry_twice = graphic.get_text_entry(TextDrawKind::Fill, "Hamburg", 0.0, 2.0, TextDirection::Ltr).expect("fill entry 2x");
			assert_eq!(fill_entry_twice.pen_offset_x, 1.0, "채우기 여백 (배율 2, 논리 픽셀)");
		}

		/// 그러데이션 시험 화면 너비. (원본 paintgradientchrome 과 같다)
		const GRADIENT_WIDTH: i32 = 320;
		/// 그러데이션 시험 화면 높이.
		const GRADIENT_HEIGHT: i32 = 200;
		/// 그러데이션 시험 바탕색.
		const GRADIENT_BACKGROUND_BYTES: [u8; 3] = [48, 64, 80];

		/// 그러데이션 시험 판 하나. (사각형, 모서리 반지름, 각도, (자리, 빨강, 초록, 파랑, 알파) 멈춤, 원본 CASE_LIST)
		struct GradientCase {
			rect: [f64; 4],
			round_size: f64,
			angle: f64,
			stop_list: Vec<[f64; 5]>,
		}

		/// 그러데이션 시험 판 넷. (원본 paintgradientchrome 의 CASE_LIST 와 같다)
		fn create_gradient_cases() -> Vec<GradientCase> {
			vec![
				GradientCase { rect: [10.0, 10.0, 140.0, 80.0], round_size: 16.0, angle: 180.0, stop_list: vec![[0.0, 255.0, 51.0, 102.0, 1.0], [1.0, 51.0, 102.0, 255.0, 1.0]] },
				GradientCase { rect: [170.0, 10.0, 140.0, 80.0], round_size: 20.0, angle: 30.0, stop_list: vec![[0.0, 255.0, 255.0, 0.0, 1.0], [0.4, 0.0, 200.0, 255.0, 0.3], [1.0, 255.0, 0.0, 128.0, 0.9]] },
				GradientCase { rect: [10.0, 110.0, 140.0, 80.0], round_size: 0.0, angle: 90.0, stop_list: vec![[0.0, 0.0, 0.0, 0.0, 1.0], [0.5, 255.0, 255.0, 255.0, 1.0], [0.5, 255.0, 0.0, 0.0, 1.0], [1.0, 0.0, 255.0, 0.0, 1.0]] },
				GradientCase { rect: [170.0, 110.0, 140.0, 80.0], round_size: 10.0, angle: 225.0, stop_list: vec![[0.2, 255.0, 255.0, 255.0, 1.0], [0.8, 32.0, 32.0, 32.0, 1.0]] },
			]
		}

		/// 화소 가운데가 판 테두리에서 안쪽으로 떨어진 거리. (둥근 사각형의 부호 거리, 안쪽이 양수, 원본 readInsideDistance)
		fn read_gradient_inside_distance(gradient_case: &GradientCase, point_x: f64, point_y: f64) -> f64 {
			let [left, top, width, height] = gradient_case.rect;
			let radius = gradient_case.round_size.min(width / 2.0).min(height / 2.0);
			let local_x = (point_x - (left + width / 2.0)).abs() - (width / 2.0 - radius);
			let local_y = (point_y - (top + height / 2.0)).abs() - (height / 2.0 - radius);
			let outside_length = local_x.max(0.0).hypot(local_y.max(0.0));
			-(outside_length + local_x.max(local_y).min(0.0) - radius)
		}

		/// Canvas2D 명세 셈의 기대 색. (멈춤 사이를 알파를 곱하지 않고 곧게 섞어 바탕 위에 얹는다, 0 ~ 255, 원본 readExpectedColor)
		fn read_gradient_expected_color(gradient_case: &GradientCase, point_x: f64, point_y: f64) -> [f64; 3] {
			let [left, top, width, height] = gradient_case.rect;
			let radian = gradient_case.angle * math::PI / 180.0;
			let direction_x = radian.sin();
			let direction_y = -radian.cos();
			let gradient_length = (width * direction_x).abs() + (height * direction_y).abs();
			let offset = ((point_x - (left + width / 2.0)) * direction_x + (point_y - (top + height / 2.0)) * direction_y) / gradient_length + 0.5;
			let stop_list = &gradient_case.stop_list;
			let mut upper_index = 0;
			while upper_index < stop_list.len() && stop_list[upper_index][0] <= offset {
				upper_index += 1;
			}
			let color: [f64; 4] = if upper_index == 0 {
				[stop_list[0][1], stop_list[0][2], stop_list[0][3], stop_list[0][4]]
			}
			else if upper_index == stop_list.len() {
				let last_stop = stop_list[stop_list.len() - 1];
				[last_stop[1], last_stop[2], last_stop[3], last_stop[4]]
			}
			else {
				let lower_stop = stop_list[upper_index - 1];
				let upper_stop = stop_list[upper_index];
				let ratio = (offset - lower_stop[0]) / (upper_stop[0] - lower_stop[0]);
				[1, 2, 3, 4].map(|index| lower_stop[index] * (1.0 - ratio) + upper_stop[index] * ratio)
			};
			let alpha = color[3];
			[0, 1, 2].map(|index| color[index] * alpha + GRADIENT_BACKGROUND_BYTES[index] as f64 * (1.0 - alpha))
		}

		/// 주어진 크기의 화면(색 텍스처와 깊이 스텐실을 붙인 프레임버퍼)에 그리는 시험용 Graphic. (창 없는 GL 컨텍스트를 못 지으면 None)
		fn create_sized_test_graphic(width: i32, height: i32) -> Option<Graphic> {
			let gl = match crate::core::glstatecache::tests::create_surfaceless_opengl() {
				Some(gl) => {
					gl
				}
				None => {
					eprintln!("graphic: 창 없는 GL 컨텍스트를 짓지 못해 건너뜀");
					return None;
				}
			};
			let mut graphic = Graphic::new(gl, false, crate::core::colorspace::ColorSpace::Gamma).unwrap();
			unsafe {
				let gl = graphic.get_gl();
				let texture = gl.create_texture().unwrap();
				gl.bind_texture(glow::TEXTURE_2D, Some(texture));
				gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, width, height, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
				let renderbuffer = gl.create_renderbuffer().unwrap();
				gl.bind_renderbuffer(glow::RENDERBUFFER, Some(renderbuffer));
				gl.renderbuffer_storage(glow::RENDERBUFFER, glow::DEPTH24_STENCIL8, width, height);
				let framebuffer = gl.create_framebuffer().unwrap();
				gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
				gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(texture), 0);
				gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::DEPTH_STENCIL_ATTACHMENT, glow::RENDERBUFFER, Some(renderbuffer));
			}
			graphic.apply_settings(width, height);
			Some(graphic)
		}

		/// Paint 의 선형 그러데이션이 Canvas2D 명세 셈의 색과 같고, 단색 장면과 드로 콜 수가 같은지. (원본 paintgradientchrome 과 같은 판, 같은 검사)
		/// - SCREEN_DUMP_PATH 를 주면 찍은 화소를 .rgba 로 남긴다. (원본 시험이 남긴 것과 견주기)
		#[test]
		fn linear_gradient_matches_canvas_interpolation() {
			let mut graphic = match create_sized_test_graphic(GRADIENT_WIDTH, GRADIENT_HEIGHT) {
				Some(graphic) => {
					graphic
				}
				None => {
					return;
				}
			};
			let case_list = create_gradient_cases();

			// 그러데이션 장면과 단색 장면을 그려 화소와 드로 콜 수를 받는다.
			let render_scene = |graphic: &mut Graphic, is_solid: bool| -> (Vec<u8>, u32) {
				graphic.begin_frame_statistics();
				let mut background_transform = NodeTransform::default();
				background_transform.set_content_size(Vector2::create(GRADIENT_WIDTH as f64, GRADIENT_HEIGHT as f64));
				let [background_red, background_green, background_blue] = GRADIENT_BACKGROUND_BYTES;
				let mut background_paint = crate::core::component::paint::Paint::create_with_color(Color::create_from_bytes(background_red, background_green, background_blue, 255));
				graphic.draw_component(&mut background_paint, &background_transform);
				for gradient_case in case_list.iter() {
					let mut transform = NodeTransform::default();
					transform.set_content_size(Vector2::create(gradient_case.rect[2], gradient_case.rect[3]));
					let mut paint = crate::core::component::paint::Paint::new();
					paint.set_round_size(gradient_case.round_size);
					if is_solid {
						paint.set_color("#808080");
					}
					else {
						let mut linear_gradient = LinearGradient::new();
						linear_gradient.set_angle(gradient_case.angle);
						for stop in gradient_case.stop_list.iter() {
							linear_gradient.add_color_stop(stop[0], Color::create(stop[1] / 255.0, stop[2] / 255.0, stop[3] / 255.0, stop[4]));
						}
						paint.set_linear_gradient(Some(linear_gradient));
					}
					graphic.push_state();
					graphic.translate(gradient_case.rect[0], gradient_case.rect[1]);
					graphic.draw_component(&mut paint, &transform);
					graphic.pop_state();
				}
				graphic.flush_batch();
				let (_, _, pixel_list) = graphic.read_framebuffer_pixels();
				graphic.begin_frame_statistics();
				(pixel_list, graphic.get_last_frame_draw_call_count())
			};
			let (gradient_pixels, gradient_draw_call_count) = render_scene(&mut graphic, false);
			let (_, solid_draw_call_count) = render_scene(&mut graphic, true);
			if let Ok(dump_path) = std::env::var("SCREEN_DUMP_PATH") {
				std::fs::write(dump_path, &gradient_pixels).unwrap();
			}

			// 판마다 테두리에서 2 화소 안쪽의 화소를 기대 색에 견준다.
			let mut compared_pixel_count = 0;
			let mut maximum_expected_difference: f64 = 0.0;
			for gradient_case in case_list.iter() {
				let [left, top, width, height] = gradient_case.rect.map(|value| value as i32);
				for pixel_y in top..top + height {
					for pixel_x in left..left + width {
						let center_x = pixel_x as f64 + 0.5;
						let center_y = pixel_y as f64 + 0.5;
						if read_gradient_inside_distance(gradient_case, center_x, center_y) < 2.0 {
							continue;
						}
						let pixel_offset = ((pixel_y * GRADIENT_WIDTH + pixel_x) * 4) as usize;
						let expected_color = read_gradient_expected_color(gradient_case, center_x, center_y);
						for channel_index in 0..3 {
							maximum_expected_difference = maximum_expected_difference.max((gradient_pixels[pixel_offset + channel_index] as f64 - expected_color[channel_index]).abs());
						}
						compared_pixel_count += 1;
					}
				}
			}
			assert!(compared_pixel_count > 30000, "견준 화소 수 {}", compared_pixel_count);
			assert!(maximum_expected_difference <= 1.0, "기대 색과의 차이 {}", maximum_expected_difference);
			// 판 밖(왼쪽 위 둥근 모서리 밖)은 바탕색 그대로다.
			let corner_offset = ((11 * GRADIENT_WIDTH + 11) * 4) as usize;
			assert_eq!(gradient_pixels[corner_offset..corner_offset + 3], GRADIENT_BACKGROUND_BYTES, "둥근 모서리 밖");
			// 가운데에서 끊어지는 판: 끊는 자리 바로 왼쪽은 흰색에 가깝고 오른쪽은 빨강이다. (x 79 와 80)
			let left_of_stop_offset = ((150 * GRADIENT_WIDTH + 79) * 4) as usize;
			let right_of_stop_offset = ((150 * GRADIENT_WIDTH + 80) * 4) as usize;
			assert!(gradient_pixels[left_of_stop_offset + 1] >= 250 && gradient_pixels[left_of_stop_offset + 2] >= 250, "끊는 자리 왼쪽 {:?}", &gradient_pixels[left_of_stop_offset..left_of_stop_offset + 3]);
			assert!(gradient_pixels[right_of_stop_offset] >= 250 && gradient_pixels[right_of_stop_offset + 1] <= 5, "끊는 자리 오른쪽 {:?}", &gradient_pixels[right_of_stop_offset..right_of_stop_offset + 3]);
			assert_eq!(gradient_draw_call_count, solid_draw_call_count, "단색 장면과 드로 콜 수");
			println!("견준 화소 {}, 기대 색과 가장 큰 차이 {:.3}, 드로 콜 {}", compared_pixel_count, maximum_expected_difference, gradient_draw_call_count);
		}

		/// BoxShadow 시험 화면 바탕색. (원본 boxshadowchrome 과 같다)
		const BOX_SHADOW_BACKGROUND_BYTES: [u8; 3] = [240, 240, 240];

		/// BoxShadow 시험 판 하나. (사각형, 모서리 반지름, 그림자 색 [빨강, 초록, 파랑 0 ~ 255, 알파], 밀기, 흐림 반경, 번짐, 원본 CASE_LIST)
		struct BoxShadowCase {
			rect: [f64; 4],
			round_size: f64,
			color: [f64; 4],
			offset: [f64; 2],
			blur_radius: f64,
			spread_radius: f64,
		}

		/// BoxShadow 가 원본 boxshadowchrome 과 같은 장면을 그리는지. (원본은 크롬 CSS box-shadow 와 견준다, 여기서는 흐림 없는 그림자의 꼴, 색과 그리는 사각형을 본다)
		/// - SCREEN_DUMP_PATH 를 주면 찍은 화소를 .rgba 로 남긴다. (원본 시험이 남긴 것과 견주기)
		#[test]
		fn box_shadow_draws_same_scene() {
			let mut graphic = match create_sized_test_graphic(GRADIENT_WIDTH, GRADIENT_HEIGHT) {
				Some(graphic) => {
					graphic
				}
				None => {
					return;
				}
			};
			let case_list = [
				BoxShadowCase { rect: [30.0, 30.0, 100.0, 60.0], round_size: 12.0, color: [0.0, 0.0, 0.0, 0.5], offset: [0.0, 6.0], blur_radius: 16.0, spread_radius: 0.0 },
				BoxShadowCase { rect: [190.0, 30.0, 100.0, 60.0], round_size: 4.0, color: [30.0, 60.0, 200.0, 0.6], offset: [8.0, -4.0], blur_radius: 10.0, spread_radius: 6.0 },
				BoxShadowCase { rect: [40.0, 125.0, 90.0, 45.0], round_size: 4.0, color: [0.0, 0.0, 0.0, 0.8], offset: [4.0, 4.0], blur_radius: 0.0, spread_radius: 8.0 },
				BoxShadowCase { rect: [190.0, 120.0, 100.0, 50.0], round_size: 20.0, color: [0.0, 0.0, 0.0, 0.7], offset: [0.0, 0.0], blur_radius: 20.0, spread_radius: -6.0 },
			];
			let mut background_transform = NodeTransform::default();
			background_transform.set_content_size(Vector2::create(GRADIENT_WIDTH as f64, GRADIENT_HEIGHT as f64));
			let [background_red, background_green, background_blue] = BOX_SHADOW_BACKGROUND_BYTES;
			let mut background_paint = crate::core::component::paint::Paint::create_with_color(Color::create_from_bytes(background_red, background_green, background_blue, 255));
			graphic.draw_component(&mut background_paint, &background_transform);
			let mut drawn_rect_list = Vec::new();
			for box_shadow_case in case_list.iter() {
				let mut transform = NodeTransform::default();
				transform.set_content_size(Vector2::create(box_shadow_case.rect[2], box_shadow_case.rect[3]));
				let mut box_shadow = crate::core::component::boxshadow::BoxShadow::new();
				box_shadow.set_color(Color::create(box_shadow_case.color[0] / 255.0, box_shadow_case.color[1] / 255.0, box_shadow_case.color[2] / 255.0, box_shadow_case.color[3]));
				box_shadow.set_offset(Vector2::create(box_shadow_case.offset[0], box_shadow_case.offset[1]));
				box_shadow.set_blur_radius(box_shadow_case.blur_radius);
				box_shadow.set_spread_radius(box_shadow_case.spread_radius);
				box_shadow.set_round_size(box_shadow_case.round_size);
				let mut paint = crate::core::component::paint::Paint::create_with_color(Color::white());
				paint.set_round_size(box_shadow_case.round_size);
				graphic.push_state();
				graphic.translate(box_shadow_case.rect[0], box_shadow_case.rect[1]);
				drawn_rect_list.push(box_shadow.calculate_drawn_rect(&transform, &mut graphic));
				graphic.draw_component(&mut box_shadow, &transform);
				graphic.draw_component(&mut paint, &transform);
				graphic.pop_state();
			}
			graphic.flush_batch();
			let (_, _, pixel_list) = graphic.read_framebuffer_pixels();
			if let Ok(dump_path) = std::env::var("SCREEN_DUMP_PATH") {
				std::fs::write(dump_path, &pixel_list).unwrap();
			}
			let read_pixel_bytes = |pixel_x: i32, pixel_y: i32| -> [u8; 3] {
				let pixel_offset = ((pixel_y * GRADIENT_WIDTH + pixel_x) * 4) as usize;
				[pixel_list[pixel_offset], pixel_list[pixel_offset + 1], pixel_list[pixel_offset + 2]]
			};
			// 흐림 없는 그림자: 번진 꼴 왼쪽 위(36, 121) 귀퉁이 밖은 바탕, 안은 검정 알파 0.8 (240 x 0.2 = 48), 판 안은 흰색.
			assert_eq!(read_pixel_bytes(36, 121), BOX_SHADOW_BACKGROUND_BYTES, "번진 그림자 둥근 귀퉁이 밖");
			assert_eq!(read_pixel_bytes(37, 150), [48, 48, 48], "흐림 없는 그림자 안");
			assert_eq!(read_pixel_bytes(80, 145), [255, 255, 255], "판 안");
			// 흐린 그림자는 판 아래쪽(밀기 6)이 위쪽보다 짙고, 흐림이 닿지 않는 곳은 바탕 그대로다.
			assert!(read_pixel_bytes(80, 93)[0] < read_pixel_bytes(80, 27)[0], "밀린 쪽이 짙다");
			assert_eq!(read_pixel_bytes(2, 2), BOX_SHADOW_BACKGROUND_BYTES, "그림자 밖");
			// 그리는 사각형. (번진 꼴을 밀고 3 시그마 + 1 만큼 넓힌다, 원본 tests/core/boxshadow.test.mjs 와 같은 셈)
			assert_eq!(drawn_rect_list[0], Some(Rect::create(-25.0, -19.0, 150.0, 110.0)), "흐림 16 의 그리는 사각형");
			assert_eq!(drawn_rect_list[2], Some(Rect::create(-5.0, -5.0, 108.0, 63.0)), "흐림 없는 그리는 사각형");
		}

		/// 비치는 색으로 그린 나인 슬라이스와 테두리의 이음매가 한 번만 섞이는지, 큰 둥근 모서리가 원에 가까운지. (원본 translucentseamchrome 과 같은 장면, 같은 문턱)
		#[test]
		fn translucent_seam_is_blended_once() {
			const SEAM_WIDTH: i32 = 400;
			const SEAM_HEIGHT: i32 = 320;
			let mut graphic = match create_sized_test_graphic(SEAM_WIDTH, SEAM_HEIGHT) {
				Some(graphic) => {
					graphic
				}
				None => {
					return;
				}
			};
			// 검은 바탕에 한 장면을 그려 빨강 값만 받는다. (위 줄부터)
			let mut capture = |draw: &dyn Fn(&mut Graphic)| -> Vec<u8> {
				unsafe {
					let gl = graphic.get_gl();
					gl.clear_color(0.0, 0.0, 0.0, 1.0);
					gl.clear(glow::COLOR_BUFFER_BIT);
				}
				graphic.push_state();
				draw(&mut graphic);
				graphic.pop_state();
				graphic.flush_batch();
				let (_, _, pixel_list) = graphic.read_framebuffer_pixels();
				pixel_list.chunks_exact(4).map(|pixel| pixel[0]).collect()
			};
			let source_image = Image::create_from_pixels(60, 60, [255u8, 255, 255, 128].repeat(60 * 60));
			let slice_case_list = [
				(1.0, Rect::create(20.0, 20.0, 20.0, 20.0)), (1.37, Rect::create(20.0, 20.0, 20.0, 20.0)), (0.83, Rect::create(12.0, 7.0, 9.0, 15.0)),
				(1.0, Rect::create(20.0, 0.0, 20.0, 0.0)), (1.37, Rect::create(0.0, 20.0, 0.0, 20.0)), (1.0, Rect::create(0.0, 0.0, 20.0, 20.0)),
			];
			for (scale, nine_slice) in slice_case_list {
				let value_list = capture(&|graphic: &mut Graphic| {
					graphic.scale(scale, scale);
					graphic.draw_image_with_nine_slice(&source_image, Vector2::create(20.0, 20.0), Vector2::create(200.0, 120.0), nine_slice);
				});
				let first_row = (20.0 * scale).ceil() as i32 + 1;
				let last_row = (140.0 * scale).floor() as i32 - 1;
				let first_column = (20.0 * scale).ceil() as i32 + 1;
				let last_column = (220.0 * scale).floor() as i32 - 1;
				for row in first_row..last_row {
					for column in first_column..last_column {
						let value = value_list[(row * SEAM_WIDTH + column) as usize];
						assert!((127..=129).contains(&value), "나인 슬라이스 {:?} 배율 {} 의 ({}, {}) 이 한 번 섞인 값이 아님: {}", nine_slice, scale, column, row, value);
					}
				}
			}
			// 테두리 배율을 준 나인 슬라이스. (화면 배율과 테두리 배율이 모두 어중간해도 이음매가 없다)
			for (scale, nine_slice_scale) in [(1.0, 0.5), (1.0, 0.37), (1.37, 0.61), (0.83, 1.73), (1.0, 0.0)] {
				let value_list = capture(&|graphic: &mut Graphic| {
					graphic.scale(scale, scale);
					graphic.draw_image_with_image_rect_and_nine_slice_scale(&source_image, Vector2::create(20.0, 20.0), Vector2::create(200.0, 120.0), Rect::zero(), Rect::create(20.0, 17.0, 13.0, 20.0), nine_slice_scale);
				});
				let first_row = (20.0_f64 * scale).ceil() as i32 + 1;
				let last_row = (140.0_f64 * scale).floor() as i32 - 1;
				let first_column = (20.0_f64 * scale).ceil() as i32 + 1;
				let last_column = (220.0_f64 * scale).floor() as i32 - 1;
				for row in first_row..last_row {
					for column in first_column..last_column {
						let value = value_list[(row * SEAM_WIDTH + column) as usize];
						assert!((127..=129).contains(&value), "테두리 배율 {} 화면 배율 {} 의 ({}, {}) 이 한 번 섞인 값이 아님: {}", nine_slice_scale, scale, column, row, value);
					}
				}
			}
			// Sprite 의 테두리 배율. (두께 20 의 테두리 안에 너비 10 의 흰 줄이 있는 그림, 화면의 흰 줄 너비가 10 에 배율을 곱한 값이다)
			let border_pixels: Vec<u8> = (0..60 * 60).flat_map(|pixel_index| if pixel_index % 60 < 10 { [255u8, 255, 255, 255] } else { [0u8, 0, 0, 255] }).collect();
			let border_image = Image::create_from_pixels(60, 60, border_pixels);
			// 배율 없음 10, 0.5 는 5, 2 는 20 픽셀. 너비 30 의 판은 배율 1 이면 두께의 합 40 보다 작아 그리지 않고 0.5 면 그린다.
			for (content_width, nine_slice_scale, expected_width) in [(200.0, None, 10.0), (200.0, Some(0.5), 5.0), (200.0, Some(2.0), 20.0), (30.0, Some(1.0), 0.0), (30.0, Some(0.5), 5.0)] {
				let value_list = capture(&|graphic: &mut Graphic| {
					let mut transform = NodeTransform::default();
					transform.set_content_size(Vector2::create(content_width, 120.0));
					let mut sprite = crate::core::component::sprite::Sprite::create_with_image(border_image.clone());
					sprite.set_sprite_draw_mode(crate::core::component::sprite::SpriteDrawMode::Sliced);
					sprite.set_nine_slice(Rect::create(20.0, 20.0, 20.0, 20.0));
					if let Some(nine_slice_scale) = nine_slice_scale {
						sprite.set_nine_slice_scale(nine_slice_scale);
					}
					graphic.translate(20.0, 20.0);
					sprite.draw(&transform, graphic);
				});
				let border_width: f64 = value_list[(80 * SEAM_WIDTH) as usize..(81 * SEAM_WIDTH) as usize].iter().map(|value| *value as f64 / 255.0).sum();
				assert!((border_width - expected_width).abs() <= 0.25, "내용 너비 {} 배율 {:?} 의 Sprite 테두리 너비 {} / {}", content_width, nine_slice_scale, border_width, expected_width);
			}
			type StrokeDraw = fn(&mut Graphic);
			let stroke_case_list: [(&str, StrokeDraw); 7] = [
				("곧은 선", |graphic| graphic.draw_line(&[Vector2::create(20.0, 40.0), Vector2::create(300.0, 40.0)], 8.0)),
				("사각형", |graphic| graphic.draw_stroke_rect(Rect::create(30.0, 30.0, 200.0, 120.0), 8.0)),
				("둥근 사각형", |graphic| graphic.draw_stroke_round_rect(Rect::create(30.5, 30.5, 299.0, 239.0), 60.0, 3.0)),
				("작은 둥근 사각형", |graphic| graphic.draw_stroke_round_rect(Rect::create(30.5, 30.5, 99.0, 59.0), 12.0, 1.0)),
				("알약", |graphic| graphic.draw_stroke_round_rect(Rect::create(30.0, 30.0, 240.0, 76.0), 38.0, 2.0)),
				("원", |graphic| graphic.draw_stroke_circle(Vector2::create(180.0, 150.0), 100.0, 5.0)),
				("꺾은선", |graphic| graphic.draw_line(&[Vector2::create(40.0, 200.0), Vector2::create(120.0, 200.0), Vector2::create(180.0, 120.0), Vector2::create(180.0, 40.0), Vector2::create(300.0, 40.0)], 10.0)),
			];
			for (name, draw) in stroke_case_list {
				let value_list = capture(&|graphic: &mut Graphic| {
					graphic.set_stroke_color("rgba(255, 255, 255, 0.5)");
					draw(graphic);
				});
				assert!(value_list.iter().filter(|value| **value > 0).count() > 100, "{} 이 그려짐", name);
				assert!(value_list.iter().all(|value| *value <= 129), "{} 에 두 번 섞인 화소가 있음", name);
			}
			// 많이 꺾이거나 선분이 짧은 비치는 선. (칠한 넓이는 원본 시험이 크롬 Canvas2D 로 같은 선을 그려 잰 값, 한 번 섞인 값 128 이 화소 하나)
			let to_positions = |point_list: &[(f64, f64)]| -> Vec<Vector2> { point_list.iter().map(|point| Vector2::create(point.0, point.1)).collect() };
			let star_positions: Vec<Vector2> = (0..10).map(|index| {
				let radian = index as f64 / 5.0 * math::PI;
				let radius = if index % 2 == 0 { 130.0 } else { 50.0 };
				Vector2::create(200.0 + radian.cos() * radius, 160.0 + radian.sin() * radius)
			}).collect();
			let chart_positions: Vec<Vector2> = (0..24).map(|index| Vector2::create(20.0 + index as f64 * 15.0, 40.0 + (index * 37 % 41 * 6) as f64)).collect();
			let small_circle_positions: Vec<Vector2> = (0..24).map(|index| {
				let radian = index as f64 / 12.0 * math::PI;
				Vector2::create(200.0 + radian.cos() * 10.0, 160.0 + radian.sin() * 10.0)
			}).collect();
			let sharp_case_list: Vec<(&str, Vec<Vector2>, f64, bool, f64)> = vec![
				("뾰족한 꺾은선", to_positions(&[(40.0, 280.0), (120.0, 60.0), (160.0, 280.0), (240.0, 60.0), (262.0, 280.0), (300.0, 60.0), (308.0, 280.0)]), 10.0, false, 13560.26),
				("깎아 이은 선", to_positions(&[(40.0, 40.0), (340.0, 60.0), (40.0, 80.0)]), 10.0, false, 5650.66),
				("별", star_positions, 12.0, true, 11312.78),
				("차트", chart_positions, 3.0, false, 3669.51),
				("긴 선 사이의 짧은 선", to_positions(&[(40.0, 40.0), (140.0, 40.0), (146.0, 44.0), (148.0, 52.0), (148.0, 200.0), (154.0, 206.0), (300.0, 240.0)]), 20.0, false, 8432.80),
				("굵기가 변보다 큰 사각형", to_positions(&[(100.0, 100.0), (160.0, 100.0), (160.0, 116.0), (100.0, 116.0)]), 28.0, true, 3872.0),
				("굵기가 반지름보다 큰 원", small_circle_positions, 30.0, true, 1960.52),
			];
			for (name, positions, size, is_closed, reference_area) in sharp_case_list {
				let value_list = capture(&|graphic: &mut Graphic| {
					graphic.set_stroke_color("rgba(255, 255, 255, 0.5)");
					graphic.draw_polyline(&positions, size, is_closed);
				});
				assert!(value_list.iter().all(|value| *value <= 129), "{} 에 두 번 섞인 화소가 있음", name);
				let area = value_list.iter().map(|value| *value as f64 / 128.0).sum::<f64>();
				assert!((area - reference_area).abs() / reference_area < 0.015, "{} 의 넓이가 Canvas2D 와 같음: {} / {}", name, area, reference_area);
			}
			// 큰 둥근 모서리의 채운 넓이. (모서리마다 8 조각이면 이상적인 원보다 0.64% 작다)
			let circle_value_list = capture(&|graphic: &mut Graphic| {
				graphic.set_fill_color("#ffffff");
				graphic.draw_round_rect(Rect::create(50.0, 10.0, 300.0, 300.0), 150.0);
			});
			let circle_area = circle_value_list.iter().map(|value| *value as f64 / 255.0).sum::<f64>();
			let ideal_area = math::PI * 150.0 * 150.0;
			assert!((circle_area - ideal_area).abs() / ideal_area < 0.0015, "큰 둥근 판의 넓이 {} / {}", circle_area, ideal_area);
			assert_eq!(read_corner_segment_count(30.0), CORNER_SEGMENT_COUNT, "작은 모서리의 분할 수는 그대로");
			// 선 차트의 그리는 사각형. (범위를 정하면 봉우리의 뾰족한 끝까지, 스스로 잡으면 선 두께의 5 배까지)
			let mut chart_transform = NodeTransform::default();
			chart_transform.set_content_size(Vector2::create(160.0, 60.0));
			for (is_range_fixed, expected_values) in [(true, [-5.0, -123.224, 170.0, 188.224]), (false, [-21.0, -21.0, 202.0, 102.0])] {
				let mut line_chart = crate::ui::uichart::UILineChart::new();
				line_chart.set_max_sample_count(5);
				line_chart.set_line_width(4.0);
				if is_range_fixed {
					line_chart.set_value_range(Some(0.0), Some(1.0));
				}
				line_chart.set_value_list(&[0.1, 3.0, 0.2, 0.3, 0.4]);
				let chart_rect = line_chart.calculate_drawn_rect(&chart_transform, &mut graphic).unwrap();
				let chart_values = [chart_rect.position.x, chart_rect.position.y, chart_rect.size.x, chart_rect.size.y];
				assert!(chart_values.iter().zip(expected_values.iter()).all(|(value, expected): (&f64, &f64)| (value - expected).abs() < 0.001), "선 차트의 그리는 사각형 {:?} / {:?}", chart_values, expected_values);
			}
		}

		/// UI 뒤 흐림 시험 바탕색. (원본 backdropblurchrome 과 같은 값)
		const BACKDROP_BLUR_BACKGROUND_BYTES: [u8; 3] = [240, 240, 240];

		/// UI 뒤 흐림 시험의 판 하나. (사각형 [왼쪽, 위, 폭, 높이], 모서리 반지름, 시그마, 덧칠 색 [빨강, 초록, 파랑, 알파] 또는 None)
		struct BackdropBlurCase {
			rect: [f64; 4],
			round_size: f64,
			sigma: f64,
			overlay_color: Option<[f64; 4]>,
		}

		/// UI 뒤 흐림 시험 장면 그리기. (원본 backdropblurchrome 의 엔진 장면: 바탕, 줄무늬, 흐린 판 다섯, mode 는 "blur", "none", "zero", "fallback")
		///
		/// # 돌려줌
		/// (위 줄부터의 RGBA 화소, 드로 콜 수)
		fn render_backdrop_blur_scene(graphic: &mut Graphic, mode: &str) -> (Vec<u8>, u32) {
			let mut pattern_list: Vec<([f64; 4], [u8; 3])> = Vec::new();
			let mut stripe_x = 0;
			while stripe_x < GRADIENT_WIDTH {
				pattern_list.push(([stripe_x as f64, 0.0, 8.0, GRADIENT_HEIGHT as f64], [40, 90, 200]));
				stripe_x += 16;
			}
			let mut band_y = 10;
			while band_y < GRADIENT_HEIGHT {
				pattern_list.push(([0.0, band_y as f64, GRADIENT_WIDTH as f64, 10.0], [230, 60, 40]));
				band_y += 36;
			}
			pattern_list.push(([60.0, 60.0, 30.0, 30.0], [20, 160, 60]));
			pattern_list.push(([228.0, 132.0, 24.0, 40.0], [250, 210, 30]));
			let case_list = [
				BackdropBlurCase { rect: [12.0, 14.0, 80.0, 56.0], round_size: 0.0, sigma: 2.0, overlay_color: None },
				BackdropBlurCase { rect: [110.0, 14.0, 90.0, 56.0], round_size: 12.0, sigma: 6.0, overlay_color: None },
				BackdropBlurCase { rect: [218.0, 14.0, 90.0, 70.0], round_size: 20.0, sigma: 12.0, overlay_color: Some([255.0, 255.0, 255.0, 0.3]) },
				BackdropBlurCase { rect: [20.0, 100.0, 130.0, 84.0], round_size: 16.0, sigma: 24.0, overlay_color: None },
				BackdropBlurCase { rect: [170.0, 104.0, 136.0, 80.0], round_size: 0.0, sigma: 40.0, overlay_color: None },
			];

			graphic.begin_frame_statistics();
			graphic.set_backdrop_blur_enabled(mode != "fallback");
			let mut background_transform = NodeTransform::default();
			background_transform.set_content_size(Vector2::create(GRADIENT_WIDTH as f64, GRADIENT_HEIGHT as f64));
			let [background_red, background_green, background_blue] = BACKDROP_BLUR_BACKGROUND_BYTES;
			let mut background_paint = crate::core::component::paint::Paint::create_with_color(Color::create_from_bytes(background_red, background_green, background_blue, 255));
			graphic.draw_component(&mut background_paint, &background_transform);
			for (pattern_rect, pattern_color) in pattern_list.iter() {
				let mut transform = NodeTransform::default();
				transform.set_content_size(Vector2::create(pattern_rect[2], pattern_rect[3]));
				let mut paint = crate::core::component::paint::Paint::create_with_color(Color::create_from_bytes(pattern_color[0], pattern_color[1], pattern_color[2], 255));
				graphic.push_state();
				graphic.translate(pattern_rect[0], pattern_rect[1]);
				graphic.draw_component(&mut paint, &transform);
				graphic.pop_state();
			}
			if mode != "none" {
				for backdrop_blur_case in case_list.iter() {
					let mut transform = NodeTransform::default();
					transform.set_content_size(Vector2::create(backdrop_blur_case.rect[2], backdrop_blur_case.rect[3]));
					let mut backdrop_blur = crate::core::component::backdropblur::BackdropBlur::new();
					backdrop_blur.set_blur_sigma(if mode == "zero" { 0.0 } else { backdrop_blur_case.sigma });
					backdrop_blur.set_round_size(backdrop_blur_case.round_size);
					backdrop_blur.set_fallback_color("rgba(255, 255, 255, 0.5)");
					graphic.push_state();
					graphic.translate(backdrop_blur_case.rect[0], backdrop_blur_case.rect[1]);
					graphic.draw_component(&mut backdrop_blur, &transform);
					if let Some(overlay_color) = backdrop_blur_case.overlay_color {
						if mode != "zero" {
							let mut paint = crate::core::component::paint::Paint::create_with_color(Color::create(overlay_color[0] / 255.0, overlay_color[1] / 255.0, overlay_color[2] / 255.0, overlay_color[3]));
							paint.set_round_size(backdrop_blur_case.round_size);
							graphic.draw_component(&mut paint, &transform);
						}
					}
					graphic.pop_state();
				}
			}
			graphic.flush_batch();
			let (_, _, pixel_list) = graphic.read_framebuffer_pixels();
			graphic.begin_frame_statistics();
			let draw_call_count = graphic.get_last_frame_draw_call_count();
			(pixel_list, draw_call_count)
		}

		/// BackdropBlur 가 원본 backdropblurchrome 과 같은 장면을 그리는지. (원본은 크롬 CSS backdrop-filter 와 견준다, 여기서는 판 밖이 판 없는 장면과 바이트까지 같고,
		/// 시그마 0 은 아무것도 깔지 않고, 흐림을 끄면 대신 칠할 색을 칠하고, 쓰지 않은 칸은 두 프레임 뒤 지워지는지 본다)
		/// - SCREEN_DUMP_PATH 를 주면 흐린 장면 화소를 .rgba 로 남긴다. (원본 시험이 남긴 것과 견주기)
		#[test]
		fn backdrop_blur_draws_same_scene() {
			let mut graphic = match create_sized_test_graphic(GRADIENT_WIDTH, GRADIENT_HEIGHT) {
				Some(graphic) => {
					graphic
				}
				None => {
					return;
				}
			};
			let (none_pixel_list, none_draw_call_count) = render_backdrop_blur_scene(&mut graphic, "none");
			let (blur_pixel_list, blur_draw_call_count) = render_backdrop_blur_scene(&mut graphic, "blur");
			if let Ok(dump_path) = std::env::var("SCREEN_DUMP_PATH") {
				std::fs::write(dump_path, &blur_pixel_list).unwrap();
			}
			let (zero_pixel_list, zero_draw_call_count) = render_backdrop_blur_scene(&mut graphic, "zero");
			let (fallback_pixel_list, _) = render_backdrop_blur_scene(&mut graphic, "fallback");
			let read_pixel_bytes = |pixel_list: &Vec<u8>, pixel_x: i32, pixel_y: i32| -> [u8; 3] {
				let pixel_offset = ((pixel_y * GRADIENT_WIDTH + pixel_x) * 4) as usize;
				[pixel_list[pixel_offset], pixel_list[pixel_offset + 1], pixel_list[pixel_offset + 2]]
			};
			// 판 밖 화소는 판 없는 장면과 바이트까지 같다. (판 테두리에서 2 화소 밖까지 건너뛴다)
			let is_near_case = |pixel_x: i32, pixel_y: i32| -> bool {
				let case_rect_list = [[12, 14, 80, 56], [110, 14, 90, 56], [218, 14, 90, 70], [20, 100, 130, 84], [170, 104, 136, 80]];
				case_rect_list.iter().any(|case_rect| pixel_x >= case_rect[0] - 2 && pixel_x < case_rect[0] + case_rect[2] + 2 && pixel_y >= case_rect[1] - 2 && pixel_y < case_rect[1] + case_rect[3] + 2)
			};
			let mut outside_pixel_count = 0;
			for pixel_y in 0..GRADIENT_HEIGHT {
				for pixel_x in 0..GRADIENT_WIDTH {
					if is_near_case(pixel_x, pixel_y) {
						continue;
					}
					outside_pixel_count += 1;
					assert_eq!(read_pixel_bytes(&blur_pixel_list, pixel_x, pixel_y), read_pixel_bytes(&none_pixel_list, pixel_x, pixel_y), "판 밖 ({}, {})", pixel_x, pixel_y);
				}
			}
			assert!(outside_pixel_count > 20000, "판 밖 화소 수 {}", outside_pixel_count);
			// 흐린 판 안은 판 없는 장면과 다르다. (줄무늬가 섞인다)
			assert_ne!(read_pixel_bytes(&blur_pixel_list, 52, 42), read_pixel_bytes(&none_pixel_list, 52, 42), "시그마 2 판 가운데");
			assert_ne!(read_pixel_bytes(&blur_pixel_list, 238, 144), read_pixel_bytes(&none_pixel_list, 238, 144), "시그마 40 판 가운데");
			// 시그마 0 은 아무것도 깔지 않는다. (화소와 드로 콜이 판 없는 장면과 같다)
			assert!(zero_pixel_list == none_pixel_list, "시그마 0 은 판 없는 장면과 같다");
			assert_eq!(zero_draw_call_count, none_draw_call_count, "시그마 0 드로 콜");
			assert!(blur_draw_call_count > none_draw_call_count, "흐림은 패스만큼 드로 콜이 는다 ({} > {})", blur_draw_call_count, none_draw_call_count);
			// 흐림을 끄면 대신 칠할 색(흰색 알파 0.5)을 칠한다. (바탕 240 은 240 x 0.5 + 127.5)
			let fallback_pixel = read_pixel_bytes(&fallback_pixel_list, 85, 142);
			let none_pixel = read_pixel_bytes(&none_pixel_list, 85, 142);
			for channel_index in 0..3 {
				let expected_value = none_pixel[channel_index] as f64 * 0.5 + 127.5;
				assert!((fallback_pixel[channel_index] as f64 - expected_value).abs() <= 1.0, "대신 칠할 색 {:?} {:?}", fallback_pixel, none_pixel);
			}
			// 쓰지 않은 칸은 두 프레임 뒤 지워진다.
			assert!(graphic.backdrop_blur_renderer.get_target_count() > 0, "흐린 칸이 남아 있다");
			graphic.apply_settings(GRADIENT_WIDTH, GRADIENT_HEIGHT);
			graphic.apply_settings(GRADIENT_WIDTH, GRADIENT_HEIGHT);
			graphic.apply_settings(GRADIENT_WIDTH, GRADIENT_HEIGHT);
			assert_eq!(graphic.backdrop_blur_renderer.get_target_count(), 0, "쓰지 않은 칸 지움");
		}

		/// 섞기 모드 시험의 둥근 흐린 판. (가운데, 크기, 돌림 라디안, 모서리 반지름, 시그마, 원본 backdropblurblendchrome 의 PANEL_LIST)
		const BACKDROP_BLUR_BLEND_PANEL_LIST: [([f64; 2], [f64; 2], f64, f64, f64); 3] = [
			([80.0, 60.0], [120.0, 80.0], 0.0, 24.0, 8.0),
			([230.0, 55.0], [120.0, 70.0], 0.0, 16.0, 3.0),
			([160.0, 150.0], [140.0, 60.0], 0.3, 20.0, 6.0),
		];

		/// 섞기 모드 시험의 단색 둥근 네모. (draw_round_rect, 가운데, 크기, 돌림 라디안, 모서리 반지름, 색, 원본 backdropblurblendchrome 의 ROUND_RECT_LIST)
		const BACKDROP_BLUR_BLEND_ROUND_RECT_LIST: [([f64; 2], [f64; 2], f64, f64, [u8; 3]); 2] = [
			([275.0, 140.0], [60.0, 50.0], 0.0, 16.0, [250, 210, 30]),
			([40.0, 160.0], [60.0, 50.0], 0.4, 14.0, [20, 160, 60]),
		];

		/// 섞기 모드 시험 장면 그리기. (줄무늬 바탕 위에 둥근 흐린 판 셋과 단색 둥근 네모 둘을 그 섞기 모드로, None 이면 판 없이, 원본 backdropblurblendchrome 과 같은 장면)
		fn render_backdrop_blur_blend_scene(graphic: &mut Graphic, blend_mode: Option<BlendMode>) -> Vec<u8> {
			let mut pattern_list: Vec<([f64; 4], [u8; 3])> = vec![([0.0, 0.0, GRADIENT_WIDTH as f64, GRADIENT_HEIGHT as f64], [240, 240, 240])];
			let mut stripe_x = 0;
			while stripe_x < GRADIENT_WIDTH {
				pattern_list.push(([stripe_x as f64, 0.0, 8.0, GRADIENT_HEIGHT as f64], [40, 90, 200]));
				stripe_x += 16;
			}
			let mut band_y = 10;
			while band_y < GRADIENT_HEIGHT {
				pattern_list.push(([0.0, band_y as f64, GRADIENT_WIDTH as f64, 10.0], [230, 60, 40]));
				band_y += 36;
			}
			graphic.begin_frame_statistics();
			graphic.set_backdrop_blur_enabled(true);
			for (pattern_rect, pattern_color) in pattern_list.iter() {
				graphic.set_fill_color(Color::create_from_bytes(pattern_color[0], pattern_color[1], pattern_color[2], 255));
				graphic.draw_rect(Rect::create(pattern_rect[0], pattern_rect[1], pattern_rect[2], pattern_rect[3]));
			}
			if let Some(blend_mode) = blend_mode {
				graphic.set_blend_mode(blend_mode);
				for (center, size, angle, round_size, sigma) in BACKDROP_BLUR_BLEND_PANEL_LIST.iter() {
					graphic.push_state();
					graphic.translate(center[0], center[1]);
					graphic.rotate(*angle);
					graphic.draw_backdrop_blur(Rect::create(-size[0] / 2.0, -size[1] / 2.0, size[0], size[1]), *round_size, *sigma);
					graphic.pop_state();
				}
				for (center, size, angle, round_size, color) in BACKDROP_BLUR_BLEND_ROUND_RECT_LIST.iter() {
					graphic.push_state();
					graphic.translate(center[0], center[1]);
					graphic.rotate(*angle);
					graphic.set_fill_color(Color::create_from_bytes(color[0], color[1], color[2], 255));
					graphic.draw_round_rect(Rect::create(-size[0] / 2.0, -size[1] / 2.0, size[0], size[1]), *round_size);
					graphic.pop_state();
				}
				graphic.set_blend_mode(BlendMode::Normal);
			}
			graphic.flush_batch();
			let (_, _, pixel_list) = graphic.read_framebuffer_pixels();
			pixel_list
		}

		/// 섞기 모드 다섯(SourceIn, DestinationIn, Copy, SourceOut, DestinationAtop)에서 둥근 흐린 판이 엔진 둥근 네모(draw_round_rect)와 같은 뜻으로 섞이는지. (원본 backdropblurblendchrome)
		/// - 그 다섯은 그림이 덮은 자리만 바꾸고, 둥근 판의 가리기 덮임이 0 인 화소는 덮은 자리가 아니다. 둥근 꼴에서 1 화소 넘게 떨어진 영역 화소가 판 없는 장면과 바이트까지 같아야 한다.
		/// - 가장자리 띠와 안쪽은 결과 = 그 모드로 섞은 값을 덮임 비율로 바탕과 이은 것. 불투명 바탕과 불투명 그림에서는 SourceIn, Copy 가 Normal 과 같고,
		///   DestinationIn, DestinationAtop 은 바탕 그대로, SourceOut 은 바탕 x (1 - 덮임)이다. (미리 곱한 색, 흐린 판의 덮임은 엔진과 같은 해석적 셈, 둥근 네모의 덮임은 Normal 장면에서 거꾸로 읽는다)
		/// - 판 안은 Normal, SourceIn, Copy, SourceOut 에서 판 없는 장면과 다르다. (흐린 그림이 실제로 깔린다)
		/// - SCREEN_DUMP_DIRECTORY 를 주면 모드마다 backdropblurblend_<모드>.rgba 를 남긴다. (원본 시험이 남긴 것과 견주기)
		#[test]
		fn backdrop_blur_keeps_uncovered_corner_in_blend_modes() {
			let mut graphic = match create_sized_test_graphic(GRADIENT_WIDTH, GRADIENT_HEIGHT) {
				Some(graphic) => {
					graphic
				}
				None => {
					return;
				}
			};
			let mode_list: [(Option<BlendMode>, &str, bool); 7] = [
				(None, "none", false),
				(Some(BlendMode::Normal), "source-over", true),
				(Some(BlendMode::SourceIn), "source-in", true),
				(Some(BlendMode::DestinationIn), "destination-in", false),
				(Some(BlendMode::Copy), "copy", true),
				(Some(BlendMode::SourceOut), "source-out", true),
				(Some(BlendMode::DestinationAtop), "destination-atop", false),
			];
			let none_pixel_list = render_backdrop_blur_blend_scene(&mut graphic, None);
			let over_pixel_list = render_backdrop_blur_blend_scene(&mut graphic, Some(BlendMode::Normal));
			let mut shape_list: Vec<([f64; 2], [f64; 2], f64, f64, Option<[u8; 3]>)> = BACKDROP_BLUR_BLEND_PANEL_LIST.iter().map(|(center, size, angle, round_size, _)| (*center, *size, *angle, *round_size, None)).collect();
			shape_list.extend(BACKDROP_BLUR_BLEND_ROUND_RECT_LIST.iter().map(|(center, size, angle, round_size, color)| (*center, *size, *angle, *round_size, Some(*color))));
			for (blend_mode, mode_name, is_inside_changed) in mode_list.iter() {
				let pixel_list = if blend_mode.is_some() { render_backdrop_blur_blend_scene(&mut graphic, *blend_mode) } else { none_pixel_list.clone() };
				if let Ok(dump_directory) = std::env::var("SCREEN_DUMP_DIRECTORY") {
					std::fs::write(std::path::Path::new(&dump_directory).join(format!("backdropblurblend_{}.rgba", mode_name)), &pixel_list).unwrap();
				}
				if blend_mode.is_none() {
					continue;
				}
				for (shape_index, (center, size, angle, round_size, shape_color)) in shape_list.iter().enumerate() {
					let (cosine, sine) = (angle.cos(), angle.sin());
					let extent_x = cosine.abs() * size[0] / 2.0 + sine.abs() * size[1] / 2.0;
					let extent_y = sine.abs() * size[0] / 2.0 + cosine.abs() * size[1] / 2.0;
					let radius = round_size.min(size[0] / 2.0).min(size[1] / 2.0);
					let mut corner_pixel_count = 0;
					let mut corner_different_count = 0;
					let mut inside_different_count = 0;
					let mut band_pixel_count = 0;
					let mut maximum_deviation: f64 = 0.0;
					for pixel_y in (center[1] - extent_y).floor() as i32..(center[1] + extent_y).ceil() as i32 {
						for pixel_x in (center[0] - extent_x).floor() as i32..(center[0] + extent_x).ceil() as i32 {
							let offset_x = pixel_x as f64 + 0.5 - center[0];
							let offset_y = pixel_y as f64 + 0.5 - center[1];
							let corner_x = (cosine * offset_x + sine * offset_y).abs() - (size[0] / 2.0 - radius);
							let corner_y = (-sine * offset_x + cosine * offset_y).abs() - (size[1] / 2.0 - radius);
							let distance = corner_x.max(0.0).hypot(corner_y.max(0.0)) + corner_x.max(corner_y).min(0.0) - radius;
							let pixel_offset = ((pixel_y * GRADIENT_WIDTH + pixel_x) * 4) as usize;
							let is_different = pixel_list[pixel_offset..pixel_offset + 4] != none_pixel_list[pixel_offset..pixel_offset + 4];
							if distance > 1.0 {
								corner_pixel_count += 1;
								corner_different_count += is_different as i32;
								continue;
							}
							if distance < -2.0 {
								inside_different_count += is_different as i32;
							}
							// 이 화소가 덮임 비율로 섞였을 때의 기대 값과의 어긋남. (미리 곱한 색 셋)
							let mut deviation: f64 = 0.0;
							match blend_mode.unwrap() {
								BlendMode::SourceIn | BlendMode::Copy => {
									for channel_index in 0..3 {
										deviation = deviation.max((pixel_list[pixel_offset + channel_index] as f64 - over_pixel_list[pixel_offset + channel_index] as f64).abs());
									}
								}
								BlendMode::DestinationIn | BlendMode::DestinationAtop => {
									for channel_index in 0..3 {
										deviation = deviation.max((pixel_list[pixel_offset + channel_index] as f64 - none_pixel_list[pixel_offset + channel_index] as f64).abs());
									}
								}
								BlendMode::SourceOut => {
									let coverage = match shape_color {
										None => {
											let edge_parameter = ((distance + 0.75) / 1.5).clamp(0.0, 1.0);
											1.0 - edge_parameter * edge_parameter * (3.0 - 2.0 * edge_parameter)
										}
										Some(color) => {
											let mut best_channel_index = 0;
											for channel_index in 1..3 {
												if (color[channel_index] as f64 - none_pixel_list[pixel_offset + channel_index] as f64).abs() > (color[best_channel_index] as f64 - none_pixel_list[pixel_offset + best_channel_index] as f64).abs() {
													best_channel_index = channel_index;
												}
											}
											let color_distance = color[best_channel_index] as f64 - none_pixel_list[pixel_offset + best_channel_index] as f64;
											if color_distance.abs() < 60.0 {
												continue;
											}
											(over_pixel_list[pixel_offset + best_channel_index] as f64 - none_pixel_list[pixel_offset + best_channel_index] as f64) / color_distance
										}
									};
									for channel_index in 0..3 {
										deviation = deviation.max((pixel_list[pixel_offset + channel_index] as f64 - none_pixel_list[pixel_offset + channel_index] as f64 * (1.0 - coverage)).abs());
									}
								}
								_ => {
									continue;
								}
							}
							maximum_deviation = maximum_deviation.max(deviation);
							if distance.abs() < 0.75 {
								band_pixel_count += 1;
							}
						}
					}
					let shape_name = if shape_color.is_none() { "흐린 판" } else { "둥근 네모" };
					assert!(corner_pixel_count > 50, "{} {} {} 귀퉁이 화소 수 {}", mode_name, shape_name, shape_index, corner_pixel_count);
					assert_eq!(corner_different_count, 0, "{} {} {} 둥근 꼴 밖의 영역 귀퉁이는 판 없는 장면과 같다", mode_name, shape_name, shape_index);
					if *blend_mode != Some(BlendMode::Normal) {
						assert!(band_pixel_count > 50, "{} {} {} 띠 화소 수 {}", mode_name, shape_name, shape_index, band_pixel_count);
						// 흐린 판의 source-out 띠는 GPU 의 실수 셈 차이로 덮임이 화소 0.01 ~ 0.02 거리만큼 갈린다. (맥 인텔 GPU 에서 255 단계 중 1.25, 애플 GPU 는 1 이하)
						let deviation_limit = if *blend_mode == Some(BlendMode::SourceOut) { if shape_color.is_none() { 2.0 } else { 3.0 } } else { 1.0 };
						assert!(maximum_deviation <= deviation_limit, "{} {} {} 덮임 비율로 바탕과 이은 값과의 어긋남 {}", mode_name, shape_name, shape_index, maximum_deviation);
					}
					if *is_inside_changed {
						assert!(inside_different_count > 500, "{} {} {} 판 안은 그림이 깔려 바뀐다 ({})", mode_name, shape_name, shape_index, inside_different_count);
					}
				}
			}
		}

		/// 기하 캐시 시험의 칸 하나. (둥근 칸, 배경, 글)
		struct GeometryCachePanel {
			transform: NodeTransform,
			paint: crate::core::component::paint::Paint,
			view: crate::ui::uiview::UIView,
			text: crate::core::component::text::Text,
		}

		/// 기하 캐시 시험 칸 목록 만들기. (4 x 6 칸)
		fn create_geometry_cache_panels() -> Vec<GeometryCachePanel> {
			let mut panel_list = Vec::new();
			for panel_index in 0..24 {
				let mut transform = NodeTransform::default();
				transform.set_content_size(Vector2::create(56.0, 36.0));
				let mut paint = crate::core::component::paint::Paint::new();
				paint.set_color(Color::create_from_bytes(40 + panel_index as u8 * 8, 90, 160, 255));
				paint.set_round_size(8.0);
				let mut view = crate::ui::uiview::UIView::new();
				view.set_background_color(Color::create_from_bytes(255, 255, 255, 40));
				let mut text = crate::core::component::text::Text::new();
				text.set_font_size(14.0);
				text.set_text(&format!("칸 {}", panel_index));
				panel_list.push(GeometryCachePanel { transform, paint, view, text });
			}
			panel_list
		}

		/// 기하 캐시 시험의 한 프레임. (프레임 통계를 넘겨 (화소, 남긴 묶음, 드로 콜, 캐시로 그린 수, 다시 적은 수) 를 돌려준다)
		fn render_geometry_cache_frame(graphic: &mut Graphic, panel_list: &mut [GeometryCachePanel], size: i32, scroll_y: f64) -> (Vec<u8>, u32, u32, u32, u32, u64) {
			let upload_byte_count_before = graphic.batch_upload_byte_count;
			unsafe {
				graphic.get_gl().clear_color(0.1, 0.1, 0.12, 1.0);
				graphic.get_gl().clear(glow::COLOR_BUFFER_BIT | glow::STENCIL_BUFFER_BIT);
			}
			graphic.begin_clip_rect(Rect::create(0.0, 0.0, size as f64, size as f64 - 8.0), 0.0);
			for (panel_index, panel) in panel_list.iter_mut().enumerate() {
				graphic.push_state();
				graphic.translate(4.0 + (panel_index % 4) as f64 * 62.0, 4.0 + (panel_index / 4) as f64 * 42.0 - scroll_y);
				graphic.draw_component(&mut panel.paint, &panel.transform);
				graphic.draw_component(&mut panel.view, &panel.transform);
				graphic.draw_component(&mut panel.text, &panel.transform);
				graphic.pop_state();
			}
			graphic.end_clip_rect();
			graphic.flush_batch();
			let (_, _, pixel_list) = graphic.read_framebuffer_pixels();
			graphic.begin_frame_statistics();
			(pixel_list, graphic.get_last_frame_retained_batch_count(), graphic.get_last_frame_draw_call_count(), graphic.get_last_frame_geometry_cache_hit_count(), graphic.get_last_frame_geometry_rebuild_count(), graphic.batch_upload_byte_count - upload_byte_count_before)
		}

		/// 기하 캐시 켬과 끔의 화면이 프레임마다 같고, 멈춘 프레임은 남긴 묶음으로만 그리며, 스크롤은 다시 적지 않는다. (원본 uigeometrycachechrome 과 같은 내용)
		#[test]
		fn geometry_cache_matches_uncached_and_retains_still_batches() {
			const SIZE: i32 = 256;
			let gl = match crate::core::glstatecache::tests::create_surfaceless_opengl() {
				Some(gl) => {
					gl
				}
				None => {
					return;
				}
			};
			let mut graphic = Graphic::new(gl, false, crate::core::colorspace::ColorSpace::Gamma).unwrap();
			unsafe {
				let gl = graphic.get_gl();
				let texture = gl.create_texture().unwrap();
				gl.bind_texture(glow::TEXTURE_2D, Some(texture));
				gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, SIZE, SIZE, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
				let renderbuffer = gl.create_renderbuffer().unwrap();
				gl.bind_renderbuffer(glow::RENDERBUFFER, Some(renderbuffer));
				gl.renderbuffer_storage(glow::RENDERBUFFER, glow::DEPTH24_STENCIL8, SIZE, SIZE);
				let framebuffer = gl.create_framebuffer().unwrap();
				gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
				gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(texture), 0);
				gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::DEPTH_STENCIL_ATTACHMENT, glow::RENDERBUFFER, Some(renderbuffer));
			}
			graphic.apply_settings(SIZE, SIZE);
			// 엔진과 같게 기본 글꼴을 시스템 글꼴 사슬로 잇는다.
			let system_font_description = crate::core::textstringtexturecache::parse_font_string(&format!("10px {}", crate::base::platform::SYSTEM_FONT_STRING));
			graphic.get_text_string_texture_cache().set_system_font_chain(system_font_description.family_name_list);
			graphic.get_text_string_texture_cache().set_system_font_fallback_enabled(true);

			// 프레임 차례: 0 ~ 9 멈춤, 10 ~ 19 스크롤, 20 ~ 29 멈춤, 30 에 글 하나 바꿈, 31 ~ 39 멈춤.
			let scroll_list: Vec<f64> = (0..40).map(|frame_index| if frame_index < 10 { 0.0 } else if frame_index < 20 { (frame_index - 9) as f64 * 3.0 } else { 30.0 }).collect();
			let mut frame_list_by_mode: Vec<Vec<(Vec<u8>, u32, u32, u32, u32, u64)>> = Vec::new();
			for is_enabled in [true, false] {
				graphic.set_geometry_caching_enabled(is_enabled);
				graphic.begin_frame_statistics();
				let mut panel_list = create_geometry_cache_panels();
				let mut frame_list = Vec::new();
				for (frame_index, scroll_y) in scroll_list.iter().enumerate() {
					if frame_index == 30 {
						panel_list[5].text.set_text("바뀐 칸");
					}
					frame_list.push(render_geometry_cache_frame(&mut graphic, &mut panel_list, SIZE, *scroll_y));
				}
				frame_list_by_mode.push(frame_list);
			}
			let (cached_frame_list, plain_frame_list) = (&frame_list_by_mode[0], &frame_list_by_mode[1]);
			let mut failure_list = Vec::new();
			for frame_index in 0..scroll_list.len() {
				let (cached_pixel_list, retained_count, draw_call_count, hit_count, rebuild_count, _) = &cached_frame_list[frame_index];
				let (plain_pixel_list, plain_retained_count, plain_draw_call_count, plain_hit_count, _, plain_upload_byte_count) = &plain_frame_list[frame_index];
				if cached_pixel_list != plain_pixel_list {
					let different_count = cached_pixel_list.iter().zip(plain_pixel_list.iter()).filter(|(cached, plain)| cached != plain).count();
					failure_list.push(format!("프레임 {} 켬과 끔 화소 다름 {} 칸", frame_index, different_count));
				}
				if *plain_hit_count != 0 {
					failure_list.push(format!("프레임 {} 끈 길이 캐시로 그림 {}", frame_index, plain_hit_count));
				}
				let is_still = (2..10).contains(&frame_index) || (22..30).contains(&frame_index) || (32..40).contains(&frame_index);
				// 캐시를 꺼도 바로 쓴 정점이 지난 프레임과 같으면 다시 올리지 않고(남긴 묶음, 올린 바이트 0), 바꾼 프레임은 다시 올린다.
				if is_still && (*plain_draw_call_count == 0 || plain_retained_count != plain_draw_call_count || *plain_upload_byte_count != 0) {
					failure_list.push(format!("프레임 {} 끈 길의 멈춘 프레임인데 남긴 묶음 {} 드로 콜 {} 올린 바이트 {}", frame_index, plain_retained_count, plain_draw_call_count, plain_upload_byte_count));
				}
				if frame_index == 30 && (*plain_retained_count >= *plain_draw_call_count || *plain_upload_byte_count == 0) {
					failure_list.push(format!("프레임 30 끈 길의 바꾼 프레임은 다시 올려야 함: 남김 {} 드로 콜 {} 올린 바이트 {}", plain_retained_count, plain_draw_call_count, plain_upload_byte_count));
				}
				if is_still && (*draw_call_count == 0 || retained_count != draw_call_count) {
					failure_list.push(format!("프레임 {} 멈춤인데 남긴 묶음 {} 드로 콜 {}", frame_index, retained_count, draw_call_count));
				}
				let is_scrolling = (11..20).contains(&frame_index);
				if is_scrolling && (*rebuild_count != 0 || *hit_count != 72) {
					failure_list.push(format!("프레임 {} 스크롤인데 다시 적음 {} 캐시 {}", frame_index, rebuild_count, hit_count));
				}
				if frame_index == 30 && (*rebuild_count != 1 || retained_count >= draw_call_count) {
					failure_list.push(format!("프레임 30 바꾼 것만 다시 적어야 함: 다시 적음 {} 남김 {} 드로 콜 {}", rebuild_count, retained_count, draw_call_count));
				}
			}
			// 글이 실제로 그려졌는지. (흰 글 화소)
			// 캐시를 켠 채 칸 하나의 색만 바꾸면(정점 수 그대로) 그 조각만 다시 적고 바뀐 범위만 올려, 처음 올린 바이트보다 적고 0 보다 많다.
			graphic.set_geometry_caching_enabled(true);
			let mut panel_list = create_geometry_cache_panels();
			let first_upload_byte_count = render_geometry_cache_frame(&mut graphic, &mut panel_list, SIZE, 0.0).5;
			let still_upload_byte_count = render_geometry_cache_frame(&mut graphic, &mut panel_list, SIZE, 0.0).5;
			let still_upload_byte_count_again = render_geometry_cache_frame(&mut graphic, &mut panel_list, SIZE, 0.0).5;
			panel_list[20].paint.set_color(Color::create_from_bytes(250, 20, 20, 255));
			let changed_upload_byte_count = render_geometry_cache_frame(&mut graphic, &mut panel_list, SIZE, 0.0).5;
			assert!(still_upload_byte_count_again == 0, "멈춘 프레임이 올렸다: {} (처음 {}, 둘째 {})", still_upload_byte_count_again, first_upload_byte_count, still_upload_byte_count);
			assert!(changed_upload_byte_count > 0 && changed_upload_byte_count < first_upload_byte_count, "색만 바꾼 프레임이 바뀐 범위만 올리지 않았다: 처음 {} 바꾼 프레임 {}", first_upload_byte_count, changed_upload_byte_count);
			let text_pixel_count = cached_frame_list[0].0.chunks(4).filter(|pixel| pixel[0] > 200 && pixel[1] > 200 && pixel[2] > 200).count();
			assert!(text_pixel_count > 100, "글이 그려지지 않았다: 흰 화소 {}", text_pixel_count);
			assert!(failure_list.is_empty(), "기하 캐시가 틀렸다: {:?}", failure_list);
		}

		/// 거리장 글자 시험 칸의 크기.
		const TEXT_TARGET_WIDTH: i32 = 640;
		const TEXT_TARGET_HEIGHT: i32 = 480;

		//==============================================================================
		/// 검게 비운 칸에 그리고 화소 읽기. (위 줄부터 RGBA, GL 오류가 없어야 한다)
		//==============================================================================
		fn capture_text_scene(graphic: &mut Graphic, draw: &dyn Fn(&mut Graphic)) -> Vec<u8> {
			graphic.flush_batch();
			unsafe {
				let gl = graphic.get_gl();
				gl.clear_color(0.0, 0.0, 0.0, 1.0);
				gl.clear(glow::COLOR_BUFFER_BIT);
			}
			graphic.push_state();
			draw(graphic);
			graphic.flush_batch();
			graphic.pop_state();
			let row_bytes = (TEXT_TARGET_WIDTH * 4) as usize;
			let mut pixels = vec![0u8; row_bytes * TEXT_TARGET_HEIGHT as usize];
			unsafe {
				crate::core::glstatecache::pixel_store_i32(&graphic.gl, glow::PACK_ALIGNMENT, 1);
				graphic.gl.read_pixels(0, 0, TEXT_TARGET_WIDTH, TEXT_TARGET_HEIGHT, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
				assert_eq!(graphic.gl.get_error(), glow::NO_ERROR);
			}
			pixels.chunks_exact(row_bytes).rev().flatten().copied().collect()
		}

		//==============================================================================
		/// 가로로 훑어 바탕에서 글자 속까지 중간 화소가 둘 넘는 가장자리의 몫. ((가장자리 수, 몫))
		//==============================================================================
		fn measure_blurred_edge_ratio(pixels: &[u8]) -> (usize, f64) {
			let mut edge_count = 0;
			let mut blurred_count = 0;
			for row in pixels.chunks_exact((TEXT_TARGET_WIDTH * 4) as usize) {
				let mut middle_count: Option<usize> = None;
				for pixel in row.chunks_exact(4) {
					if pixel[0] < 20 {
						middle_count = Some(0);
					}
					else if pixel[0] > 235 {
						if let Some(count) = middle_count.filter(|count| *count <= 5) {
							edge_count += 1;
							blurred_count += usize::from(count >= 2);
						}
						middle_count = None;
					}
					else {
						middle_count = middle_count.map(|count| count + 1);
					}
				}
			}
			(edge_count, blurred_count as f64 / edge_count.max(1) as f64)
		}

		//==============================================================================
		/// 가장 밝은 화소의 색.
		//==============================================================================
		fn read_brightest_color(pixels: &[u8]) -> [i32; 3] {
			pixels.chunks_exact(4).map(|pixel| [i32::from(pixel[0]), i32::from(pixel[1]), i32::from(pixel[2])]).max_by_key(|color| color.iter().sum::<i32>()).unwrap_or_default()
		}

		//==============================================================================
		/// 거리장 글자: 어중간한 배율에서 가장자리가 구운 그림보다 또렷하고, 색, 틴트, 바깥선, 섞기, 묶지 않고 그리기가 맞고, 자리와 배율이 조금 바뀌어도 다시 굽지 않는다. (원본 textdistancefieldchrome 과 같은 장면과 상한)
		/// - SCREEN_DUMP_DIRECTORY 를 주면 구운 그림과 거리장으로 그린 화소를 .rgba 로 남긴다.
		//==============================================================================
		#[test]
		fn distance_field_text_is_sharper_and_colored_right() {
			let Some(font_source) = crate::platform::find_fallback_font_file("저", 400, false, false) else {
				eprintln!("graphic: 한글 글꼴을 찾지 못해 건너뜀");
				return;
			};
			let Some(mut graphic) = create_sized_test_graphic(TEXT_TARGET_WIDTH, TEXT_TARGET_HEIGHT) else {
				return;
			};
			let text_string_texture_cache = graphic.get_text_string_texture_cache();
			text_string_texture_cache.set_default_font(false, std::fs::read(&font_source.path).expect("font file")).expect("font");
			text_string_texture_cache.set_system_font_fallback_enabled(true);

			let draw_line_list = |text_render_mode: TextRenderMode| {
				move |graphic: &mut Graphic| {
					graphic.set_text_render_mode(text_render_mode);
					graphic.set_text_align(TextAlign::Left);
					graphic.set_text_baseline(TextBaseline::Alphabetic);
					graphic.set_fill_color(Color::white());
					for (line_index, (font_size, text)) in [(18.4, "저장하기 Save 12"), (11.0, "손님이 바라는 것 28"), (14.0, "30,000 7/14 850")].iter().enumerate() {
						graphic.push_state();
						graphic.translate(20.37, 70.4 + line_index as f64 * 70.0);
						graphic.scale(2.61, 2.61);
						graphic.set_font_string(&format!("{font_size}px default"));
						graphic.draw_fill_text(text, 0.0, 0.0);
						graphic.pop_state();
					}
				}
			};
			let bitmap_pixels = capture_text_scene(&mut graphic, &draw_line_list(TextRenderMode::Bitmap));
			let distance_pixels = capture_text_scene(&mut graphic, &draw_line_list(TextRenderMode::DistanceField));
			if let Ok(dump_directory) = std::env::var("SCREEN_DUMP_DIRECTORY") {
				std::fs::write(std::path::Path::new(&dump_directory).join("textbitmap.rgba"), &bitmap_pixels).unwrap();
				std::fs::write(std::path::Path::new(&dump_directory).join("textdistancefield.rgba"), &distance_pixels).unwrap();
			}
			let (bitmap_edge_count, bitmap_ratio) = measure_blurred_edge_ratio(&bitmap_pixels);
			let (distance_edge_count, distance_ratio) = measure_blurred_edge_ratio(&distance_pixels);
			eprintln!("두 화소 넘게 번진 가장자리: 구운 그림 {:.1}%, 거리장 {:.1}%", bitmap_ratio * 100.0, distance_ratio * 100.0);
			assert!(bitmap_edge_count > 300 && distance_edge_count > 300, "가장자리 수 {bitmap_edge_count}, {distance_edge_count}");
			assert!(distance_ratio < 0.15 && distance_ratio < bitmap_ratio * 0.5, "번진 가장자리 {bitmap_ratio}, {distance_ratio}");
			let sum_ink = |pixels: &[u8]| pixels.chunks_exact(4).map(|pixel| f64::from(pixel[0])).sum::<f64>();
			// 맥 CoreText 는 글자를 부드럽게 하며 획을 굵게 칠한다. 거리장은 글꼴 윤곽 그대로라 그만큼 적다. (이 글꼴에서 0.76)
			let ink_ratio = sum_ink(&distance_pixels) / sum_ink(&bitmap_pixels);
			assert!(ink_ratio > 0.7 && ink_ratio < 1.05, "잉크 양 비율 {ink_ratio}");

			// 묶지 않고 그려도 같은 화소.
			graphic.set_batching_enabled(false);
			let unbatched_pixels = capture_text_scene(&mut graphic, &draw_line_list(TextRenderMode::DistanceField));
			graphic.set_batching_enabled(true);
			let unbatched_maximum = unbatched_pixels.iter().zip(distance_pixels.iter()).map(|(first, second)| first.abs_diff(*second)).max().unwrap_or(0);
			assert!(unbatched_maximum <= 2, "묶지 않고 그린 것과의 차이 {unbatched_maximum}");

			// 자리와 배율이 조금 바뀐 글자는 다시 굽지 않는다. (18 px 의 2.61 배와 2.2 배는 모두 48 텍셀)
			let draw_moved = |scale: f64, offset: f64| {
				move |graphic: &mut Graphic| {
					graphic.set_text_render_mode(TextRenderMode::DistanceField);
					graphic.set_font_string("18px default");
					graphic.translate(20.0 + offset, 100.0 + offset);
					graphic.scale(scale, scale);
					graphic.draw_fill_text("움직이는 글자 123", 0.0, 0.0);
				}
			};
			capture_text_scene(&mut graphic, &draw_moved(2.61, 0.0));
			let baked_glyph_count = graphic.get_text_string_texture_cache().read_atlas_statistics().baked_glyph_count;
			capture_text_scene(&mut graphic, &draw_moved(2.2, 0.43));
			assert_eq!(graphic.get_text_string_texture_cache().read_atlas_statistics().baked_glyph_count, baked_glyph_count);

			// 기울인 큰 글자의 속 색: 글자 색, 전역 알파, 틴트, 셰이더 섞기.
			fn draw_colored(graphic: &mut Graphic) {
				graphic.set_text_render_mode(TextRenderMode::DistanceField);
				graphic.set_font_string("bold 60px default");
				graphic.translate(60.0, 160.0);
				graphic.rotate(0.2);
				graphic.set_fill_color(Color::create_from_bytes(255, 128, 64, 255));
				graphic.draw_fill_text("글자 I", 0.0, 0.0);
			}
			let is_near = |actual: [i32; 3], expected: [i32; 3]| actual.iter().zip(expected.iter()).all(|(first, second)| (first - second).abs() <= 2);
			let plain_color = read_brightest_color(&capture_text_scene(&mut graphic, &draw_colored));
			assert!(is_near(plain_color, [255, 128, 64]), "글자 색 {plain_color:?}");
			let alpha_color = read_brightest_color(&capture_text_scene(&mut graphic, &|graphic: &mut Graphic| {
				graphic.set_global_alpha(0.5);
				draw_colored(graphic);
			}));
			assert!(is_near(alpha_color, [128, 64, 32]), "전역 알파 {alpha_color:?}");
			let tint_color = read_brightest_color(&capture_text_scene(&mut graphic, &|graphic: &mut Graphic| {
				graphic.set_image_tint_color(Some(Color::create(0.0, 0.5, 1.0, 0.5)));
				draw_colored(graphic);
			}));
			assert!(is_near(tint_color, [128, 96, 64]), "틴트 {tint_color:?}");
			let blend_color = read_brightest_color(&capture_text_scene(&mut graphic, &|graphic: &mut Graphic| {
				graphic.set_fill_color(Color::create_from_bytes(128, 128, 128, 255));
				graphic.draw_rect(Rect::create(0.0, 0.0, f64::from(TEXT_TARGET_WIDTH), f64::from(TEXT_TARGET_HEIGHT)));
				graphic.set_blend_mode(BlendMode::Lighten);
				draw_colored(graphic);
			}));
			assert!(is_near(blend_color, [255, 128, 128]), "셰이더 섞기 {blend_color:?}");

			// 바깥선은 획의 양옆 띠 둘.
			let stroke_pixels = capture_text_scene(&mut graphic, &|graphic: &mut Graphic| {
				graphic.set_text_render_mode(TextRenderMode::DistanceField);
				graphic.set_font_string("bold 120px default");
				graphic.set_stroke_color(Color::create(1.0, 0.0, 0.0, 1.0));
				graphic.draw_stroke_text("I", 100.0, 200.0, 8.0);
			});
			let stroke_row: Vec<bool> = (80..180).map(|column| stroke_pixels[((155 * TEXT_TARGET_WIDTH + column) * 4) as usize] > 128).collect();
			let mut stroke_pattern = stroke_row.clone();
			stroke_pattern.dedup();
			assert_eq!(stroke_pattern, [false, true, false, true, false]);
			let stroke_width = stroke_row.iter().filter(|is_stroke| **is_stroke).count();
			assert!((14..=18).contains(&stroke_width), "바깥선 띠 둘의 너비 {stroke_width}");

			// 이모지는 제 색으로.
			let emoji_pixels = capture_text_scene(&mut graphic, &|graphic: &mut Graphic| {
				graphic.set_text_render_mode(TextRenderMode::DistanceField);
				graphic.set_font_string("60px default");
				graphic.set_fill_color(Color::white());
				graphic.draw_fill_text("😀", 100.0, 160.0);
			});
			let yellow_count = emoji_pixels.chunks_exact(4).filter(|pixel| pixel[0] > 150 && pixel[2] < pixel[0] - 60).count();
			assert!(yellow_count > 500, "이모지의 노란 화소 {yellow_count}");

			// 안티앨리어싱을 끄면 구운 그림으로 돌아간다.
			graphic.set_text_antialias_enabled(false);
			let aliased_pixels = capture_text_scene(&mut graphic, &|graphic: &mut Graphic| {
				graphic.set_text_render_mode(TextRenderMode::DistanceField);
				graphic.set_font_string("20px default");
				graphic.set_fill_color(Color::white());
				graphic.draw_fill_text("Dot 글자", 40.0, 100.0);
			});
			graphic.set_text_antialias_enabled(true);
			assert!(aliased_pixels.chunks_exact(4).all(|pixel| pixel[0] == 0 || pixel[0] == 255));
			assert!(sum_ink(&aliased_pixels) > 50.0 * 255.0);

			// 방식은 상태에 들고, Inherit 는 바꾸지 않는다.
			assert_eq!(graphic.get_text_render_mode(), TextRenderMode::Bitmap);
			graphic.set_text_render_mode(TextRenderMode::DistanceField);
			graphic.set_text_render_mode(TextRenderMode::Inherit);
			assert_eq!(graphic.get_text_render_mode(), TextRenderMode::DistanceField);
		}

		/// 훑은 줄의 획. (덮인 정도의 합인 폭, 중간 화소 수, 이어진 덩어리 수)
		#[derive(Clone, Copy, Debug)]
		struct StemMeasurement {
			width: f64,
			middle_count: usize,
			run_count: usize,
		}

		//==============================================================================
		/// 그림의 한 줄에서 획 재기.
		//==============================================================================
		fn measure_stem(pixels: &[u8], row: i32) -> StemMeasurement {
			let row_bytes = (TEXT_TARGET_WIDTH * 4) as usize;
			let mut stem_measurement = StemMeasurement { width: 0.0, middle_count: 0, run_count: 0 };
			let mut is_previous_ink = false;
			for pixel in pixels[row as usize * row_bytes..(row as usize + 1) * row_bytes].chunks_exact(4) {
				stem_measurement.width += f64::from(pixel[0]) / 255.0;
				stem_measurement.middle_count += usize::from(pixel[0] > 2 && pixel[0] < 253);
				stem_measurement.run_count += usize::from(pixel[0] > 0 && !is_previous_ink);
				is_previous_ink = pixel[0] > 0;
			}
			stem_measurement
		}

		//==============================================================================
		/// 화소마다 가장 큰 차이.
		//==============================================================================
		fn read_maximum_difference(first: &[u8], second: &[u8]) -> u8 {
			first.iter().zip(second.iter()).map(|(first, second)| first.abs_diff(*second)).max().unwrap_or(0)
		}

		//==============================================================================
		/// 거리장 글자의 굵기와 부드러움: 굵기는 글자 크기에 대한 비율만큼 획 폭을 바꾸고, 부드러움은 폭은 두고 가장자리만 넓힌다. (원본 textweightchrome 과 같은 장면과 같은 기준)
		/// - 폭이 바뀌는 양은 글꼴에 달리지 않아 두 엔진이 같은 값이어야 한다.
		/// - 한계를 넘는 값, 바깥선, 여러 줄 글의 잉크 양, 다시 굽지 않기, 한 묶음, 묶지 않고 그리기, 셰이더 섞기, 구운 글자, 상태, 컴포넌트와 기하 캐시를 본다.
		//==============================================================================
		#[test]
		fn distance_field_text_weight_and_softness_change_edges() {
			let Some(font_source) = crate::platform::find_fallback_font_file("저", 400, false, false) else {
				eprintln!("graphic: 한글 글꼴을 찾지 못해 건너뜀");
				return;
			};
			let Some(mut graphic) = create_sized_test_graphic(TEXT_TARGET_WIDTH, TEXT_TARGET_HEIGHT) else {
				return;
			};
			let text_string_texture_cache = graphic.get_text_string_texture_cache();
			text_string_texture_cache.set_default_font(false, std::fs::read(&font_source.path).expect("font file")).expect("font");
			text_string_texture_cache.set_system_font_fallback_enabled(true);
			assert_eq!((graphic.get_text_weight(), graphic.get_text_softness()), (0.0, 0.0));
			let is_near = |actual: f64, expected: f64, tolerance: f64| (actual - expected).abs() <= tolerance;

			// 굵은 I 의 획을 훑은 줄. (글자 크기 x 배율이 120 픽셀이면 155 번째 줄이 획의 가운데 높이다)
			let draw_stem = |text_weight: f64, text_softness: f64, font_size: f64, scale: f64| {
				move |graphic: &mut Graphic| {
					graphic.set_text_render_mode(TextRenderMode::DistanceField);
					graphic.set_text_weight(text_weight);
					graphic.set_text_softness(text_softness);
					graphic.set_fill_color(Color::white());
					graphic.set_text_align(TextAlign::Left);
					graphic.set_text_baseline(TextBaseline::Alphabetic);
					graphic.set_font_string(&format!("bold {font_size}px default"));
					graphic.translate(100.0, 200.0);
					graphic.scale(scale, scale);
					graphic.draw_fill_text("I", 0.0, 0.0);
				}
			};
			let mut measure = |text_weight: f64, text_softness: f64, font_size: f64, scale: f64, row: i32| {
				let pixels = capture_text_scene(&mut graphic, &draw_stem(text_weight, text_softness, font_size, scale));
				(measure_stem(&pixels, row), pixels)
			};
			let (plain_stem, _) = measure(0.0, 0.0, 120.0, 1.0, 155);
			assert!(plain_stem.width > 10.0 && plain_stem.run_count == 1, "획 {plain_stem:?}");

			// 굵기 0.025 는 120 픽셀 글자의 획을 3 픽셀 굵게 하고, 가장자리 폭은 그대로다. 같은 비율은 글자 크기를 따르고, 배율로 키운 글자도 같다.
			let (heavy_stem, _) = measure(0.025, 0.0, 120.0, 1.0, 155);
			let (thin_stem, _) = measure(-0.025, 0.0, 120.0, 1.0, 155);
			assert!(is_near(heavy_stem.width - plain_stem.width, 3.0, 0.15), "굵기 0.025 {plain_stem:?} {heavy_stem:?}");
			assert!(is_near(thin_stem.width - plain_stem.width, -3.0, 0.15), "굵기 -0.025 {plain_stem:?} {thin_stem:?}");
			assert!(plain_stem.middle_count <= 4 && heavy_stem.middle_count <= 4 && thin_stem.middle_count <= 4, "중간 화소 {plain_stem:?} {heavy_stem:?} {thin_stem:?}");
			let half_delta = measure(0.025, 0.0, 60.0, 1.0, 178).0.width - measure(0.0, 0.0, 60.0, 1.0, 178).0.width;
			assert!(is_near(half_delta, 1.5, 0.15), "60 픽셀 글자의 획 폭 변화 {half_delta}");
			let scaled_delta = measure(0.025, 0.0, 30.0, 4.0, 155).0.width - measure(0.0, 0.0, 30.0, 4.0, 155).0.width;
			assert!(is_near(scaled_delta, 3.0, 0.15), "네 배로 키운 30 픽셀 글자의 획 폭 변화 {scaled_delta}");

			// 부드러움 0.03 은 획 폭은 두고 양쪽 가장자리를 3.6 픽셀씩 넓힌다.
			let (soft_stem, _) = measure(0.0, 0.03, 120.0, 1.0, 155);
			assert!(is_near(soft_stem.width, plain_stem.width, 0.15) && (7..=11).contains(&soft_stem.middle_count), "부드러움 0.03 {plain_stem:?} {soft_stem:?}");

			// 한계를 넘는 값은 멈춘다. (120 픽셀 글자의 한계 0.0385 는 4.63 픽셀, 굵기를 먼저 걸고 남은 거리만 부드럽게)
			let (limit_stem, limit_stem_pixels) = measure(5.0, 0.0, 120.0, 1.0, 155);
			let (limit_thin_stem, _) = measure(-5.0, 0.0, 120.0, 1.0, 155);
			let (limit_soft_stem, _) = measure(0.0, 5.0, 120.0, 1.0, 155);
			let (_, limit_both_pixels) = measure(5.0, 5.0, 120.0, 1.0, 155);
			assert!(is_near(limit_stem.width - plain_stem.width, 4.63, 0.3) && limit_stem.run_count == 1 && limit_stem.middle_count <= 4, "한계를 넘는 굵기 {plain_stem:?} {limit_stem:?}");
			assert!(is_near(limit_thin_stem.width - plain_stem.width, -4.63, 0.3) && limit_thin_stem.run_count == 1, "한계를 넘는 음수 굵기 {plain_stem:?} {limit_thin_stem:?}");
			assert!(is_near(limit_soft_stem.width, plain_stem.width, 0.3) && limit_soft_stem.run_count == 1 && limit_soft_stem.middle_count <= 14, "한계를 넘는 부드러움 {plain_stem:?} {limit_soft_stem:?}");
			assert!(read_maximum_difference(&limit_stem_pixels, &limit_both_pixels) <= 2, "굵기가 한계면 부드러움은 걸리지 않는다");

			// 바깥선 8 픽셀을 깔고 글자를 얹은 획: 바깥 끝은 굵기만큼 나가고, 보이는 바깥선 폭은 그대로다. ((바깥선까지의 폭, 글자의 폭))
			let mut measure_outline = |text_weight: f64| {
				let pixels = capture_text_scene(&mut graphic, &move |graphic: &mut Graphic| {
					graphic.set_text_render_mode(TextRenderMode::DistanceField);
					graphic.set_text_weight(text_weight);
					graphic.set_text_align(TextAlign::Left);
					graphic.set_text_baseline(TextBaseline::Alphabetic);
					graphic.set_font_string("bold 120px default");
					graphic.set_stroke_color(Color::create(1.0, 0.0, 0.0, 1.0));
					graphic.draw_stroke_text("I", 100.0, 200.0, 8.0);
					graphic.set_fill_color(Color::white());
					graphic.draw_fill_text("I", 100.0, 200.0);
				});
				let row_bytes = (TEXT_TARGET_WIDTH * 4) as usize;
				pixels[155 * row_bytes..156 * row_bytes].chunks_exact(4).fold((0.0, 0.0), |(total_width, face_width), pixel| (total_width + f64::from(pixel[0]) / 255.0, face_width + f64::from(pixel[1]) / 255.0))
			};
			let (plain_total_width, plain_face_width) = measure_outline(0.0);
			let outline_width = plain_total_width - plain_face_width;
			assert!(is_near(outline_width, 8.0, 1.0), "보이는 바깥선 폭 둘 {outline_width}");
			for (text_weight, expected) in [(0.025, 3.0), (-0.025, -3.0)] {
				let (total_width, face_width) = measure_outline(text_weight);
				assert!(is_near(total_width - plain_total_width, expected, 0.2), "굵기 {text_weight} 의 바깥선 바깥 끝 {plain_total_width} {total_width}");
				assert!(is_near(total_width - face_width, outline_width, 0.2), "굵기 {text_weight} 의 보이는 바깥선 폭 {outline_width} {}", total_width - face_width);
			}

			// 여러 줄 글의 잉크 양은 굵기를 따르고, 부드러움은 크게 바꾸지 않는다. (distance_field_text_is_sharper_and_colored_right 와 같은 세 줄)
			let draw_line_list = |text_render_mode: TextRenderMode, value_list: [[f64; 2]; 3]| {
				move |graphic: &mut Graphic| {
					graphic.set_text_render_mode(text_render_mode);
					graphic.set_text_align(TextAlign::Left);
					graphic.set_text_baseline(TextBaseline::Alphabetic);
					graphic.set_fill_color(Color::white());
					for (line_index, (font_size, text)) in [(18.4, "저장하기 Save 12"), (11.0, "손님이 바라는 것 28"), (14.0, "30,000 7/14 850")].iter().enumerate() {
						graphic.set_text_weight(value_list[line_index][0]);
						graphic.set_text_softness(value_list[line_index][1]);
						graphic.push_state();
						graphic.translate(20.37, 70.4 + line_index as f64 * 70.0);
						graphic.scale(2.61, 2.61);
						graphic.set_font_string(&format!("{font_size}px default"));
						graphic.draw_fill_text(text, 0.0, 0.0);
						graphic.pop_state();
					}
				}
			};
			let sum_ink = |pixels: &[u8]| pixels.chunks_exact(4).map(|pixel| f64::from(pixel[0]) / 255.0).sum::<f64>();
			let plain_ink = sum_ink(&capture_text_scene(&mut graphic, &draw_line_list(TextRenderMode::DistanceField, [[0.0, 0.0]; 3])));
			let baked_glyph_count = graphic.get_text_string_texture_cache().read_atlas_statistics().baked_glyph_count;
			let ink_ratio_list: Vec<f64> = [-0.03, -0.015, 0.015, 0.03].iter().map(|text_weight| sum_ink(&capture_text_scene(&mut graphic, &draw_line_list(TextRenderMode::DistanceField, [[*text_weight, 0.0]; 3]))) / plain_ink).collect();
			let soft_ink_ratio = sum_ink(&capture_text_scene(&mut graphic, &draw_line_list(TextRenderMode::DistanceField, [[0.0, 0.03]; 3]))) / plain_ink;
			eprintln!("굵기에 따른 잉크 양 비율(-0.03, -0.015, 0.015, 0.03): {ink_ratio_list:.3?}, 부드러움 0.03: {soft_ink_ratio:.3}");
			assert!(ink_ratio_list[0] < ink_ratio_list[1] - 0.05 && ink_ratio_list[1] < 0.95 && ink_ratio_list[2] > 1.05 && ink_ratio_list[3] > ink_ratio_list[2] + 0.05, "굵기에 따른 잉크 양 비율 {ink_ratio_list:?}");
			assert!(soft_ink_ratio > 0.95 && soft_ink_ratio < 1.05, "부드러움의 잉크 양 비율 {soft_ink_ratio}");

			// 글자마다 값이 달라도 한 묶음이고, 묶지 않고 그려도, 셰이더로 섞어도 같은 화소다. 어느 것도 다시 굽지 않는다.
			let mixed_value_list = [[0.03, 0.0], [-0.01, 0.04], [0.0, 0.02]];
			let draw_call_count = graphic.draw_call_count;
			let mixed_pixels = capture_text_scene(&mut graphic, &draw_line_list(TextRenderMode::DistanceField, mixed_value_list));
			assert!(graphic.draw_call_count - draw_call_count <= 2, "값이 다른 세 줄 드로 콜 {}", graphic.draw_call_count - draw_call_count);
			graphic.set_batching_enabled(false);
			let unbatched_pixels = capture_text_scene(&mut graphic, &draw_line_list(TextRenderMode::DistanceField, mixed_value_list));
			graphic.set_batching_enabled(true);
			assert!(read_maximum_difference(&mixed_pixels, &unbatched_pixels) <= 2, "묶지 않고 그린 것과의 차이");
			let blend_pixels = capture_text_scene(&mut graphic, &|graphic: &mut Graphic| {
				graphic.set_blend_mode(BlendMode::Lighten);
				draw_line_list(TextRenderMode::DistanceField, mixed_value_list)(graphic);
			});
			assert!(read_maximum_difference(&mixed_pixels, &blend_pixels) <= 2, "셰이더로 섞은 것과의 차이");
			assert_eq!(graphic.get_text_string_texture_cache().read_atlas_statistics().baked_glyph_count, baked_glyph_count);

			// 구운 글자는 그대로다.
			let bitmap_pixels = capture_text_scene(&mut graphic, &draw_line_list(TextRenderMode::Bitmap, [[0.0, 0.0]; 3]));
			assert!(bitmap_pixels == capture_text_scene(&mut graphic, &draw_line_list(TextRenderMode::Bitmap, mixed_value_list)), "구운 글자는 그대로");

			// 상태에 들고, 유한하지 않은 값은 바꾸지 않고, 부드러움의 음수는 0 이다.
			graphic.set_text_weight(0.01);
			graphic.set_text_softness(0.02);
			graphic.push_state();
			graphic.set_text_weight(0.03);
			graphic.set_text_softness(-1.0);
			assert_eq!((graphic.get_text_weight(), graphic.get_text_softness()), (0.03, 0.0));
			graphic.pop_state();
			graphic.set_text_weight(f64::NAN);
			graphic.set_text_softness(f64::INFINITY);
			assert_eq!((graphic.get_text_weight(), graphic.get_text_softness()), (0.01, 0.02));
			graphic.set_text_weight(0.0);
			graphic.set_text_softness(0.0);

			// 컴포넌트: None 이면 Graphic 값을 따르고, 정하면 그 값이 대신한다. 값을 바꾸거나 자리를 옮겨도 기하 캐시가 옛 값을 쓰지 않는다.
			let mut transform = NodeTransform::default();
			transform.set_content_size(Vector2::create(200.0, 160.0));
			let mut capture_component = |component: &mut dyn Component, graphic_weight: f64, offset: f64| {
				let component = std::cell::RefCell::new(component);
				let pixels = capture_text_scene(&mut graphic, &|graphic: &mut Graphic| {
					graphic.set_text_weight(graphic_weight);
					graphic.translate(100.0 + offset, 75.0);
					graphic.draw_component(&mut **component.borrow_mut(), &transform);
					assert_eq!((graphic.get_text_weight(), graphic.get_text_softness()), (graphic_weight, 0.0));
				});
				measure_stem(&pixels, 155)
			};
			macro_rules! check_component {
				($component:expr, $name:literal, $text:literal) => {
					let mut component = $component;
					assert_eq!((component.get_text_weight(), component.get_text_softness()), (None, None));
					component.set_text($text);
					component.set_font_size(120.0);
					component.set_bold(true);
					component.set_text_color(Color::white());
					component.set_text_render_mode(TextRenderMode::DistanceField);
					let plain_stem = capture_component(&mut component, 0.0, 0.0);
					assert!(plain_stem.width > 10.0, "{} 의 획 {plain_stem:?}", $name);
					let inherited_stem = capture_component(&mut component, 0.025, 0.0);
					assert!(is_near(inherited_stem.width - plain_stem.width, 3.0, 0.15), "{} 이 따른 Graphic 굵기 {plain_stem:?} {inherited_stem:?}", $name);
					component.set_text_weight(Some(-0.025));
					let own_stem = capture_component(&mut component, 0.025, 0.0);
					assert!(is_near(own_stem.width - plain_stem.width, -3.0, 0.15), "{} 의 제 굵기 {plain_stem:?} {own_stem:?}", $name);
					// 옮긴 첫 프레임과 멈춘 프레임. (기하 캐시가 정점을 떠 두지 않는 길과 떠 두는 길)
					for _ in 0..3 {
						let moved_stem = capture_component(&mut component, 0.025, 17.0);
						assert!(is_near(moved_stem.width - plain_stem.width, -3.0, 0.15), "{} 을 옮긴 뒤의 굵기 {plain_stem:?} {moved_stem:?}", $name);
					}
					component.set_text_weight(Some(0.0));
					component.set_text_softness(Some(0.03));
					assert_eq!((component.get_text_weight(), component.get_text_softness()), (Some(0.0), Some(0.03)));
					let soft_stem = capture_component(&mut component, 0.025, 0.0);
					assert!(is_near(soft_stem.width, plain_stem.width, 0.15) && (7..=11).contains(&soft_stem.middle_count), "{} 의 부드러움 {plain_stem:?} {soft_stem:?}", $name);
				};
			}
			check_component!(crate::core::component::text::Text::new(), "Text", "I");
			check_component!(crate::core::component::richtext::RichText::new(), "RichText", "<b>I</b>");
			check_component!(crate::ui::uilabel::UILabel::new(), "UILabel", "I");
		}

		/// 묶음 CPU 배열은 사각형 512 개로 시작해 모자라면 한도(8192)까지 두 배씩 늘고, 늘려도 쌓인 정점은 그대로다. (원본 ensureBatchVertexCapacity 와 같은 내용)
		#[test]
		fn batch_vertex_array_starts_small_and_doubles_to_limit() {
			let Some(mut graphic) = create_test_graphic() else {
				eprintln!("graphic: 창 없는 GL 컨텍스트를 짓지 못해 건너뜀");
				return;
			};
			assert_eq!(graphic.batch_vertex_data.len(), 6 * 512 * BATCH_FLOATS_PER_VERTEX);
			graphic.batch_vertex_data[7] = 3.5;
			graphic.ensure_batch_vertex_capacity(6 * 512 + 1);
			assert_eq!(graphic.batch_vertex_data.len(), 6 * 1024 * BATCH_FLOATS_PER_VERTEX);
			assert_eq!(graphic.batch_vertex_data[7], 3.5);
			graphic.ensure_batch_vertex_capacity(6 * 3000);
			assert_eq!(graphic.batch_vertex_data.len(), 6 * 4096 * BATCH_FLOATS_PER_VERTEX);
			graphic.ensure_batch_vertex_capacity(BATCH_VERTEX_CAPACITY);
			assert_eq!(graphic.batch_vertex_data.len(), BATCH_VERTEX_CAPACITY * BATCH_FLOATS_PER_VERTEX);
		}

		//==============================================================================
		/// 바깥에서 GL 상태를 바꾼 뒤에도 그리기가 맞는지 시험한다.
		//==============================================================================
		#[test]
		fn draw_after_outside_gl_change_draws_right() {
			let Some(mut graphic) = create_test_graphic() else {
				eprintln!("graphic: 창 없는 GL 컨텍스트를 짓지 못해 건너뜀");
				return;
			};
			let red_program = ShaderProgram::new(&graphic.gl, FULLSCREEN_VERTEX_SHADER_SOURCE, RED_FRAGMENT_SHADER_SOURCE).unwrap();
			let (other_vertex_array, other_buffer) = unsafe {
				let gl = graphic.get_gl();
				let vertex_array = gl.create_vertex_array().unwrap();
				let buffer = gl.create_buffer().unwrap();
				gl.bind_buffer(glow::ARRAY_BUFFER, Some(buffer));
				gl.buffer_data_size(glow::ARRAY_BUFFER, 4096, glow::DYNAMIC_DRAW);
				(vertex_array, buffer)
			};
			let change_list: Vec<(&str, Box<dyn Fn(&GlContext)>)> = vec![
				("프로그램", Box::new(|gl: &GlContext| red_program.use_program(gl))),
				("섞기 끔", Box::new(|gl: &GlContext| unsafe { gl.disable(glow::BLEND) })),
				("섞기 인자", Box::new(|gl: &GlContext| unsafe { gl.blend_func(glow::ZERO, glow::ONE) })),
				("섞기 식", Box::new(|gl: &GlContext| unsafe { gl.blend_equation(glow::FUNC_REVERSE_SUBTRACT) })),
				("깊이 시험", Box::new(|gl: &GlContext| unsafe {
					gl.enable(glow::DEPTH_TEST);
					gl.depth_func(glow::NEVER);
				})),
				("면 가리기", Box::new(|gl: &GlContext| unsafe {
					gl.enable(glow::CULL_FACE);
					gl.cull_face(glow::FRONT_AND_BACK);
				})),
				("가위", Box::new(|gl: &GlContext| unsafe {
					gl.enable(glow::SCISSOR_TEST);
					gl.scissor(0, 0, 1, 1);
				})),
				("뷰포트", Box::new(|gl: &GlContext| unsafe { gl.viewport(0, 0, 2, 2) })),
				("버텍스 어레이", Box::new(|gl: &GlContext| unsafe { gl.bind_vertex_array(Some(other_vertex_array)) })),
				("정점 버퍼", Box::new(|gl: &GlContext| unsafe { gl.bind_buffer(glow::ARRAY_BUFFER, Some(other_buffer)) })),
				("활성 유닛", Box::new(|gl: &GlContext| unsafe { gl.active_texture(glow::TEXTURE3) })),
			];
			// 묶어 그리기와 낱장 그리기 둘 다. (오른쪽 반을 칠해 낡은 정점(칸 전체)을 그리면 왼쪽도 칠해져 잡힌다)
			let mut failure_list: Vec<String> = Vec::new();
			for is_batching_enabled in [true, false] {
				graphic.set_batching_enabled(is_batching_enabled);
				for (change_index, (change_name, change)) in change_list.iter().enumerate() {
					fill_target(&mut graphic, BACKGROUND_BYTES);
					graphic.flush_batch();
					change(graphic.get_gl());
					let color_bytes = [10 + change_index as u8 * 20, 200, 30];
					graphic.set_fill_color(Color::create_from_bytes(color_bytes[0], color_bytes[1], color_bytes[2], 255));
					graphic.draw_rect(Rect::create(8.0, 0.0, 8.0, 16.0));
					let pixel_list = [read_pixel(&mut graphic, 12, 8), read_pixel(&mut graphic, 15, 0), read_pixel(&mut graphic, 3, 8)];
					if pixel_list[0] != color_bytes || pixel_list[1] != color_bytes || pixel_list[2] != BACKGROUND_BYTES {
						failure_list.push(format!("{}{} {:?}", if is_batching_enabled { "묶음 " } else { "낱장 " }, change_name, pixel_list));
					}
					// 다음 갈래가 이 갈래에 끌리지 않게 바꾼 것을 되돌린다.
					unsafe {
						let gl = graphic.get_gl();
						gl.blend_equation(glow::FUNC_ADD);
						gl.depth_func(glow::LESS);
						gl.cull_face(glow::BACK);
						gl.active_texture(glow::TEXTURE0);
					}
					graphic.restore_render_state();
				}
			}
			assert!(failure_list.is_empty(), "바깥 GL 뒤 2D 그리기가 틀렸다: {:?}", failure_list);
		}

		//==============================================================================
		// GPU 메모리 셈. (원본 tests/core/gpumemorytrackerchrome.test.mjs 와 같은 검사: 짓고 지우면 바이트가 같게 늘고 줄고, 꺼져 있으면 셈 0)
		//==============================================================================
		#[test]
		fn gpu_memory_tracking_counts_bytes_only_when_enabled() {
			let Some(graphic) = create_test_graphic() else {
				return;
			};
			assert!(!graphic.is_gpu_memory_tracking_enabled());
			let gl = graphic.get_gl();
			unsafe {
				// 꺼져 있을 때 지은 것은 세지 않는다.
				let off_texture = gl.create_texture().unwrap();
				gl.bind_texture(glow::TEXTURE_2D, Some(off_texture));
				gl.tex_storage_2d(glow::TEXTURE_2D, 1, glow::RGBA8, 16, 16);
				let off_usage = graphic.read_gpu_memory_usage();
				assert!(graphic.is_gpu_memory_tracking_enabled());
				assert_eq!(off_usage.kind_table[&GpuMemoryKind::Texture], GpuMemoryKindUsage { count: 0, bytes: 0 });
				assert_eq!(off_usage.total_bytes, off_usage.canvas_bytes);

				// 켠 뒤에 지은 것부터 센다.
				let texture = gl.create_texture().unwrap();
				gl.bind_texture(glow::TEXTURE_2D, Some(texture));
				gl.tex_storage_2d(glow::TEXTURE_2D, 1, glow::RGBA8, 8, 8);
				let renderbuffer = gl.create_renderbuffer().unwrap();
				gl.bind_renderbuffer(glow::RENDERBUFFER, Some(renderbuffer));
				gl.renderbuffer_storage_multisample(glow::RENDERBUFFER, 4, glow::DEPTH24_STENCIL8, 4, 4);
				let buffer = gl.create_buffer().unwrap();
				gl.bind_buffer(glow::ARRAY_BUFFER, Some(buffer));
				gl.buffer_data_size(glow::ARRAY_BUFFER, 200, glow::STATIC_DRAW);
				let usage = graphic.read_gpu_memory_usage();
				assert_eq!(usage.kind_table[&GpuMemoryKind::Texture], GpuMemoryKindUsage { count: 1, bytes: 8 * 8 * 4 });
				assert_eq!(usage.kind_table[&GpuMemoryKind::Renderbuffer], GpuMemoryKindUsage { count: 1, bytes: 4 * 4 * 4 * 4 });
				assert_eq!(usage.kind_table[&GpuMemoryKind::Buffer], GpuMemoryKindUsage { count: 1, bytes: 200 });
				assert_eq!(usage.total_bytes, 256 + 256 + 200 + usage.canvas_bytes);
				assert!(!usage.owner_list.is_empty());

				// 밉맵 두 단계(8x8, 4x4, 2x2, 1x1)를 더하고, 지우면 뺀다.
				gl.generate_mipmap(glow::TEXTURE_2D);
				assert_eq!(graphic.read_gpu_memory_usage().kind_table[&GpuMemoryKind::Texture].bytes, (64 + 16 + 4 + 1) * 4);
				gl.delete_texture(texture);
				gl.delete_renderbuffer(renderbuffer);
				gl.delete_buffer(buffer);
				gl.delete_texture(off_texture);
				let after = graphic.read_gpu_memory_usage();
				assert_eq!(after.kind_table[&GpuMemoryKind::Texture].bytes, 0);
				assert_eq!(after.kind_table[&GpuMemoryKind::Renderbuffer].count, 0);
				assert_eq!(after.kind_table[&GpuMemoryKind::Buffer].bytes, 0);
			}
		}
	}
}
