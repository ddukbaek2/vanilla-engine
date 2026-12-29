//==============================================================================
//! UI 뒤 흐림 그리개. (vanilla.js core/graphic/backdropblurrenderer.js 의 BackdropBlurRenderer, Graphic::draw_backdrop_blur 가 쓴다, 원본과 같은 셈, 같은 셰이더)
//! - 그릴 영역 아래를 떠 온 칸을 받아 줄인 해상도에서 분리 가우스로 흐린 칸을 돌려준다. 칸은 영역과 같은 방향(아래 줄이 0)이다.
//! - 셈은 크롬 backdrop-filter: blur() 를 따른다. (블링크가 넘긴 시그마를 viz 가 스키아 이미지 필터로 흐린다)
//!   - 시그마는 blur() 의 길이 그대로다. (Filter Effects 1 의 blur() 는 가우스 표준편차)
//!   - 영역 밖은 영역 가장자리에서 거울로 비춘다. (viz SkiaRenderer 가 backdrop 을 요소 경계로 자르는 SkImageFilters::Crop(경계, SkTileMode::kMirror))
//!   - 축마다 시그마가 4 텍셀(스키아 SkShaderBlurAlgorithm::kMaxLinearSigma)을 넘으면 줄여 흐린다. 줄이는 단계 수와 칸 크기는 스키아 FilterResult::rescale 과 같다.
//!     단계 수는 downscale_step_count(4 / 시그마) 이고(1 / 배율을 올림한 수의 다음 2 의 거듭제곱 지수, 마지막 단계 배율이 0.9 이상이면 하나 줄임), 가운데를 기준으로 반씩 줄인다.
//!     가운데 단계는 논리 경계를 올림한 화소에 한 화소씩 덧대고, 마지막 단계는 2 x ceil(길이 x 2^-단계 / 2) 화소로 영역을 꼭 채운다. 첫 단계는 거울, 그 뒤는 붙이기로 읽는다.
//!     단계는 BACKDROP_BLUR_MAXIMUM_MERGED_STEP_COUNT(2) 개까지 한 패스로 몬다. 패스는 마지막 단계 칸의 텍셀에서 단계마다의 쌍선형 읽기(두 텍셀과 무게)를 거꾸로 따라가
//!     첫 단계가 읽을 자리를 모으고, 그 자리를 원본에서 쌍선형으로 읽어 무게대로 더한다. (단계마다 따로 그린 것과 같은 셈, 가운데 단계 칸의 8 비트 반올림만 없다)
//!     패스 하나는 렌더 패스 하나라 GPU 와 명령 버퍼의 고정 값이 들어, 단계를 따로 그리면 판마다 단계 수만큼 그 값이 붙는다.
//!     줄인 칸의 시그마는 시그마 x 칸 크기 / 영역 크기를 4 로 자른 것이다. (FilterResult::blur 의 lowResSigma)
//!   - 낟알은 3 시그마까지이고, 시그마가 0.03 이하인 축은 흐리지 않는다. (스키아 SkBlurEngine::SigmaToRadius, IsEffectivelyIdentity)
//!   - 낟알은 이웃한 두 텍셀을 쌍선형 읽기 하나로 묶는다. (ScreenEffect 의 gaussian_blur 와 같은 셈)
//! - 해상도 배율을 주면 줄이는 배율을 4 / 시그마 와 해상도 배율 가운데 작은 것으로 삼는다. (같은 단계 셈이라 2 의 거듭제곱 칸으로 내려간다)
//! - 떠 온 칸을 쌍선형으로 읽을 수 없으면(웹에서 RGBA32F 인데 OES_texture_float_linear 가 없음) 영역을 RGBA16F 칸으로 옮겨 그것을 읽는다.
//! - 칸은 형식과 크기와 쓰임(옮김, 줄이기 둘, 가로, 결과)마다 담아 두고, 지난 프레임에 쓰지 않은 것은 프레임 첫머리에 지운다. (begin_frame)
//!   결과 칸은 부르는 쪽이 준 결과 칸 번호마다 따로 둔다. 아직 그리지 않은 묶음이 앞 흐림의 결과를 읽는 동안 다음 흐림이 그 칸을 덮지 않게 한다.
//==============================================================================
use crate::core::fullscreenpass::FullscreenPass;
use crate::core::glcontext::GlContext;
use crate::core::graphic::{GlFramebuffer, GlTexture};
use crate::core::graphicsdevice::{BlitDescriptor, MipmapFilter, RenderTargetAttachment, RenderTargetDescriptor, SamplerDescriptor, TextureDescriptor, TextureFormat, WrapMode};
use crate::core::reachableprogram::ReachablePrograms;
use std::collections::HashMap;

//==============================================================================
// 전역 상수 목록.
//==============================================================================
/// 한 패스의 시그마 한도. (텍셀, 넘으면 반씩 줄인다, 스키아 kMaxLinearSigma)
pub(crate) const BACKDROP_BLUR_MAXIMUM_PASS_SIGMA: f64 = 4.0;
/// 줄이기 패스 하나가 몰아 셈하는 단계 수 한도. (화소마다 원본 읽기 4^(단계 - 1) 번, 원본 BACKDROP_BLUR_MAXIMUM_MERGED_STEP_COUNT)
/// - 더 몰면 출력 칸의 화소는 적은데 화소마다 읽기가 많아 GPU 가 읽기 기다림을 숨기지 못한다. (맥 크롬 2560x1440 판 셋에서 넷을 몰면 둘보다 0.37 ms 더 듦, 1280x720 에서는 둘과 넷이 같음)
pub(crate) const BACKDROP_BLUR_MAXIMUM_MERGED_STEP_COUNT: u32 = 2;
/// 흐리지 않는 것과 같은 시그마. (이 값 이하인 축은 흐리지 않는다, 스키아 IsEffectivelyIdentity)
pub(crate) const BACKDROP_BLUR_IDENTITY_SIGMA: f64 = 0.03;

/// 거울 읽기와 붙여 읽기. (영역 sourceRect = (x, y, 폭, 높이) 텍셀 밖의 자리를 가장자리에서 비추거나 붙이고 반 텍셀 안으로 붙인다)
/// - 비춤은 텍셀 가운데를 텍셀 가운데로 옮기므로 쌍선형 읽기 하나가 비춘 두 텍셀의 섞음과 같다.
const MIRROR_SAMPLE_SOURCE: &str = "
uniform sampler2D sourceTexture;
uniform vec4 sourceRect;
uniform vec2 sourceTextureSize;
vec4 sampleMirrored(vec2 localPoint) {
	vec2 size = sourceRect.zw;
	vec2 period = size * 2.0;
	vec2 mirroredPoint = mod(localPoint, period);
	mirroredPoint = min(mirroredPoint, period - mirroredPoint);
	mirroredPoint = clamp(mirroredPoint, vec2(0.5), size - vec2(0.5));
	return texture(sourceTexture, (sourceRect.xy + mirroredPoint) / sourceTextureSize);
}
vec4 sampleClamped(vec2 localPoint) {
	vec2 clampedPoint = clamp(localPoint, vec2(0.5), sourceRect.zw - vec2(0.5));
	return texture(sourceTexture, (sourceRect.xy + clampedPoint) / sourceTextureSize);
}
";

/// 둥근 네모 덮임 셈 글. (둥근 가리기 패스와 가린 가우스 패스가 함께 쓴다, 원본 ROUND_RECT_COVERAGE_SOURCE 와 같은 글)
/// - 화소 가운데 p(영역 텍셀, 아래 줄이 0)를 그리는 좌표 L = localFromPixel 행렬 x p + localOffset 으로 옮겨 둥근 네모의 부호 거리(roundRect 가운데와 반 크기, roundRadius)를 잰다.
/// - 거리를 화소로 바꾸는 배율은 거리가 가장 빨리 느는 쪽(둥근 네모의 바깥 방향 n)으로 p 를 한 화소 옮길 때 L 이 움직이는 길이 |localFromPixel 의 전치 x n| 이다. (돌리기와 축마다 다른 배율도 받는다)
/// - 덮임은 1 - smoothstep(-0.75, 0.75, 화소 거리)다. (옛 ScreenEffect 영역 합성의 둥근 모서리와 같은 셈)
const ROUND_RECT_COVERAGE_SOURCE: &str = "
uniform vec4 localFromPixel;
uniform vec2 localOffset;
uniform vec4 roundRect;
uniform float roundRadius;
float calculateRoundRectCoverage(vec2 pixelPoint) {
	vec2 localPoint = vec2(dot(localFromPixel.xy, pixelPoint), dot(localFromPixel.zw, pixelPoint)) + localOffset;
	vec2 centerOffset = localPoint - roundRect.xy;
	vec2 cornerOffset = abs(centerOffset) - (roundRect.zw - roundRadius);
	float localDistance = length(max(cornerOffset, 0.0)) + min(max(cornerOffset.x, cornerOffset.y), 0.0) - roundRadius;
	vec2 normalDirection = vec2(0.0, 1.0);
	if (cornerOffset.x > 0.0 && cornerOffset.y > 0.0) {
		normalDirection = normalize(cornerOffset);
	}
	else if (cornerOffset.x > cornerOffset.y) {
		normalDirection = vec2(1.0, 0.0);
	}
	normalDirection *= vec2(centerOffset.x < 0.0 ? -1.0 : 1.0, centerOffset.y < 0.0 ? -1.0 : 1.0);
	vec2 pixelGradient = vec2(localFromPixel.x * normalDirection.x + localFromPixel.z * normalDirection.y, localFromPixel.y * normalDirection.x + localFromPixel.w * normalDirection.y);
	float pixelDistance = localDistance / length(pixelGradient);
	return 1.0 - smoothstep(-0.75, 0.75, pixelDistance);
}
";

//==============================================================================
/// 둥근 가리기 패스 셰이더 소스. (줄여 흐린 칸을 영역 크기 칸에 쌍선형으로 늘려 읽고 둥근 네모 덮임을 곱한다, 미리 곱한 알파, 원본 ROUND_RECT_MASK_FRAGMENTSHADER_SOURCE 와 같은 글)
/// - 흐린 칸이 영역보다 작을 때만 쓴다. 덮임은 화면 화소마다 재야 하는데, 화면에 깔 때는 모든 그리기가 함께 쓰는 묶음 셰이더(텍스처 하나 x 정점 색)를 지나므로 거기서는 잴 수 없다.
///
/// # 돌려줌
/// 조각 셰이더 소스.
//==============================================================================
fn build_round_rect_mask_fragment_shader_source() -> String {
	format!("#version 300 es
precision highp float;
uniform sampler2D sourceTexture;
uniform vec2 regionSize;
{}
out vec4 outputColor;
void main() {{
	vec2 pixelPoint = gl_FragCoord.xy;
	outputColor = texture(sourceTexture, pixelPoint / regionSize) * calculateRoundRectCoverage(pixelPoint);
}}
", ROUND_RECT_COVERAGE_SOURCE)
}

//==============================================================================
/// 둥근 판 바탕 섞기 패스 셰이더 소스. (섞기 모드 다섯에서 쓴다, 흐린 칸을 영역 크기로 읽어 떠 온 바탕과 그 모드로 섞고, 덮임 비율로 바탕과 잇는다, 원본 ROUND_RECT_BLEND_FRAGMENTSHADER_SOURCE 와 같은 글)
/// - 섞기 모드 다섯(SourceIn, DestinationIn, Copy, SourceOut, DestinationAtop)은 덮임을 원본 알파로 곱해서는 앤티에일리어싱이 되지 않는다.
///   (바탕 쪽 계수가 0 이나 원본 알파라서 덮임이 작은 화소도 바탕을 지운다) 그래서 엔진 둥근 네모(멀티샘플)와 스키아처럼 결과 = 바탕과 섞은 값을 덮임 비율로 바탕과 이은 것으로 한다.
/// - 원본 색은 묶음 셰이더가 깔 때 내는 색과 같다. (틴트를 섞고 전역 투명도를 곱한다) 부르는 쪽은 결과를 Copy 섞기로, 틴트와 전역 투명도 없이 깐다.
/// - 바탕은 떠 온 칸(흐리기 전 화면 그대로)이다. 판을 깔 때 영역의 화면은 떠 온 때와 같다. (영역에 닿는 묶음은 떠 오기 전에 그렸다)
/// - blendModeIndex: 1 SourceIn, 2 DestinationIn, 3 Copy, 4 SourceOut, 5 DestinationAtop. (미리 곱한 알파의 포터 더프 식)
///
/// # 돌려줌
/// 조각 셰이더 소스.
//==============================================================================
fn build_round_rect_blend_fragment_shader_source() -> String {
	format!("#version 300 es
precision highp float;
uniform sampler2D sourceTexture;
uniform sampler2D backdropTexture;
uniform vec2 regionSize;
uniform ivec2 backdropOffset;
uniform vec4 tintColor;
uniform float globalAlpha;
uniform int blendModeIndex;
{}
out vec4 outputColor;
void main() {{
	vec2 pixelPoint = gl_FragCoord.xy;
	vec4 textureColor = texture(sourceTexture, pixelPoint / regionSize);
	vec4 sourceColor = vec4(mix(textureColor.rgb, tintColor.rgb * textureColor.a, tintColor.a) * globalAlpha, textureColor.a * globalAlpha);
	vec4 destinationColor = texelFetch(backdropTexture, backdropOffset + ivec2(pixelPoint), 0);
	vec4 blendedColor = sourceColor * (1.0 - destinationColor.a) + destinationColor * sourceColor.a;
	if (blendModeIndex == 1) {{
		blendedColor = sourceColor * destinationColor.a;
	}}
	else if (blendModeIndex == 2) {{
		blendedColor = destinationColor * sourceColor.a;
	}}
	else if (blendModeIndex == 3) {{
		blendedColor = sourceColor;
	}}
	else if (blendModeIndex == 4) {{
		blendedColor = sourceColor * (1.0 - destinationColor.a);
	}}
	outputColor = mix(destinationColor, blendedColor, calculateRoundRectCoverage(pixelPoint));
}}
", ROUND_RECT_COVERAGE_SOURCE)
}

/// 칸 쓰임. (같은 크기라도 쓰임이 다르면 다른 칸을 쓴다, 한 패스가 읽는 칸과 쓰는 칸이 같지 않게, 줄이기는 패스마다 둘을 번갈아 쓴다)
/// - 마지막 패스는 결과 칸(TARGET_USAGE_RESULT + 결과 칸 번호 x 2)에 쓴다. 세로를 건너뛰면 가로가 결과 칸에 쓴다.
/// - 줄여 흐린 판의 둥근 가리기와 둥근 판 바탕 섞기는 그 다음 칸(TARGET_USAGE_RESULT + 결과 칸 번호 x 2 + 1)에 쓴다.
const TARGET_USAGE_DOWNSAMPLE_EVEN: u32 = 0;
const TARGET_USAGE_DOWNSAMPLE_ODD: u32 = 1;
const TARGET_USAGE_HORIZONTAL: u32 = 2;
const TARGET_USAGE_SOURCE_COPY: u32 = 4;
const TARGET_USAGE_RESULT: u32 = 5;
/// 하나로 줄이지 않는 마지막 단계 배율 한도. (스키아 downscale_step_count 의 kMultiPassLimit 과 kNearIdentityLimit = 1 - kRoundEpsilon)
const MULTI_PASS_STEP_LIMIT: f64 = 0.9;
const NEAR_IDENTITY_STEP_LIMIT: f64 = 1.0 - 1e-3;

//==============================================================================
/// 줄이기 패스의 셰이더 머리. (본문은 build_downsample_fragment_shader_source 가 몬 단계 수마다 짓는다, 원본 DOWNSAMPLE_FRAGMENTSHADER_HEAD_SOURCE)
/// - stepMappingList[j] 는 단계 j 가 짓는 칸의 텍셀 자리 t 를 그 단계가 읽는 칸의 자리 t x 배율 + 밀기로 옮기는 값이다. (가로 배율, 가로 밀기, 세로 배율, 세로 밀기)
/// - levelSizeList[j] 는 단계 j 가 읽는 칸의 크기다. (j 가 1 이상일 때 쓴다, 그 칸을 붙여 읽는 쌍선형의 자리 자르기)
/// - 원본은 첫 패스면 거울로, 그 뒤는 붙여 읽는다. (isMirrorSample)
const DOWNSAMPLE_FRAGMENTSHADER_HEAD_SOURCE: &str = "
uniform int isMirrorSample;
out vec4 outputColor;
vec4 sampleSource(vec2 sourcePoint) {
	if (isMirrorSample == 1) {
		return sampleMirrored(sourcePoint);
	}
	return sampleClamped(sourcePoint);
}
";

//==============================================================================
/// 줄이기 패스 셰이더 소스 짓기. (몬 단계 수마다 하나, 단계마다의 읽을 자리와 무게를 상수 이름의 변수로 풀어 쓴다, 원본 createDownsampleFragmentShaderSource)
/// - 마지막 단계부터 단계 1 까지 축마다 읽을 자리를 두 텍셀(무게 1 - 소수, 소수)로 늘려 가고, 단계 0 은 그 자리마다 원본을 쌍선형으로 한 번 읽어 무게대로 더한다.
///   한 단계면 원본을 한 번 읽는 셰이더다. 두 단계면 축마다 자리 2 개, 원본 읽기 4 번이다.
/// - 셰이더 안 배열을 변수 번호로 읽지 않는다. (GPU 에 따라 그 배열을 레지스터 밖에 둔다)
///
/// # 인자
/// - `merged_step_count`: 몬 단계 수. (1 ~ BACKDROP_BLUR_MAXIMUM_MERGED_STEP_COUNT)
///
/// # 돌려줌
/// 원본과 같은 글.
//==============================================================================
pub(crate) fn build_downsample_fragment_shader_source(merged_step_count: u32) -> String {
	// (축 이름, 자리 성분, 배율 성분, 밀기 성분)
	let axis_list = [("X", "x", "x", "y"), ("Y", "y", "z", "w")];
	let mut line_list: Vec<String> = Vec::new();
	for (axis_name, coordinate, _, _) in axis_list.iter() {
		line_list.push(format!("\tfloat point{}_0_0 = gl_FragCoord.{};", axis_name, coordinate));
		line_list.push(format!("\tfloat weight{}_0_0 = 1.0;", axis_name));
	}
	let mut entry_count = 1;
	let mut stage_index = 0;
	let mut step_index = merged_step_count as i32 - 1;
	while step_index >= 1 {
		for entry_index in 0..entry_count {
			for (axis_name, coordinate, ratio, shift) in axis_list.iter() {
				let entry_name = format!("{}_{}_{}", axis_name, stage_index, entry_index);
				let first_child_name = format!("{}_{}_{}", axis_name, stage_index + 1, entry_index * 2);
				let second_child_name = format!("{}_{}_{}", axis_name, stage_index + 1, entry_index * 2 + 1);
				line_list.push(format!("\tfloat sample{} = clamp(point{} * stepMappingList[{}].{} + stepMappingList[{}].{}, 0.5, levelSizeList[{}].{} - 0.5) - 0.5;", entry_name, entry_name, step_index, ratio, step_index, shift, step_index, coordinate));
				line_list.push(format!("\tfloat base{} = floor(sample{});", entry_name, entry_name));
				line_list.push(format!("\tfloat fraction{} = sample{} - base{};", entry_name, entry_name, entry_name));
				line_list.push(format!("\tfloat point{} = base{} + 0.5;", first_child_name, entry_name));
				line_list.push(format!("\tfloat weight{} = weight{} * (1.0 - fraction{});", first_child_name, entry_name, entry_name));
				line_list.push(format!("\tfloat point{} = min(base{} + 1.5, levelSizeList[{}].{} - 0.5);", second_child_name, entry_name, step_index, coordinate));
				line_list.push(format!("\tfloat weight{} = weight{} * fraction{};", second_child_name, entry_name, entry_name));
			}
		}
		entry_count *= 2;
		stage_index += 1;
		step_index -= 1;
	}
	line_list.push("\tvec4 sum = vec4(0.0);".to_string());
	for index_y in 0..entry_count {
		for index_x in 0..entry_count {
			let name_x = format!("X_{}_{}", stage_index, index_x);
			let name_y = format!("Y_{}_{}", stage_index, index_y);
			line_list.push(format!("\tsum += sampleSource(vec2(point{} * stepMappingList[0].x + stepMappingList[0].y, point{} * stepMappingList[0].z + stepMappingList[0].w)) * (weight{} * weight{});", name_x, name_y, name_x, name_y));
		}
	}
	line_list.push("\toutputColor = sum;".to_string());
	format!("#version 300 es
precision highp float;
{}{}uniform vec4 stepMappingList[{}];
uniform vec2 levelSizeList[{}];
void main() {{
{}
}}
", MIRROR_SAMPLE_SOURCE, DOWNSAMPLE_FRAGMENTSHADER_HEAD_SOURCE, merged_step_count, merged_step_count, line_list.join("\n"))
}

//==============================================================================
/// 한 축 가우스 패스 셰이더 소스. (목표 칸은 원본 영역과 같은 크기, 이웃 두 텍셀을 무게 자리 하나로 읽는다, 낟알은 ceil(3 시그마)까지, 원본 createGaussianFragmentShaderSource)
/// - 가리면 결과에 둥근 네모 덮임을 곱한다. (줄이지 않아 목표 칸이 영역 크기일 때 마지막 패스가 둥근 가리기를 겸한다)
///
/// # 인자
/// - `is_round_masked`: 둥근 네모 덮임을 곱할지.
///
/// # 돌려줌
/// 원본과 같은 글.
//==============================================================================
fn build_gaussian_fragment_shader_source(is_round_masked: bool) -> String {
	let coverage_source = if is_round_masked { ROUND_RECT_COVERAGE_SOURCE } else { "" };
	let coverage_factor = if is_round_masked { " * calculateRoundRectCoverage(gl_FragCoord.xy)" } else { "" };
	format!("#version 300 es
precision highp float;
{}{}
uniform vec2 blurDirection;
uniform float sigma;
out vec4 outputColor;
void main() {{
	vec2 centerPoint = gl_FragCoord.xy;
	vec4 sum = sampleMirrored(centerPoint);
	if (sigma <= {}) {{
		outputColor = sum{};
		return;
	}}
	float tapRadius = ceil(sigma * 3.0);
	float inverseTwoVariance = -0.5 / (sigma * sigma);
	float total = 1.0;
	for (int pairIndex = 0; pairIndex < 16; ++pairIndex) {{
		float firstOffset = float(pairIndex * 2 + 1);
		if (firstOffset > tapRadius) {{
			break;
		}}
		float secondOffset = firstOffset + 1.0;
		float firstWeight = exp(firstOffset * firstOffset * inverseTwoVariance);
		float secondWeight = secondOffset <= tapRadius ? exp(secondOffset * secondOffset * inverseTwoVariance) : 0.0;
		float pairWeight = firstWeight + secondWeight;
		vec2 sampleOffset = blurDirection * ((firstOffset * firstWeight + secondOffset * secondWeight) / pairWeight);
		sum += (sampleMirrored(centerPoint + sampleOffset) + sampleMirrored(centerPoint - sampleOffset)) * pairWeight;
		total += 2.0 * pairWeight;
	}}
	outputColor = sum / total{};
}}
", MIRROR_SAMPLE_SOURCE, coverage_source, BACKDROP_BLUR_IDENTITY_SIGMA, coverage_factor, coverage_factor)
}

//==============================================================================
/// 한 축을 줄이는 단계 수. (원본 calculateBackdropBlurStepCount, 스키아 downscale_step_count, 배율은 시그마가 4 텍셀을 넘으면 4 / 시그마, 해상도 배율이 더 작으면 그것)
/// - 단계 수는 ceil(1 / 배율) 이상인 가장 작은 2 의 거듭제곱의 지수다. 마지막 단계의 배율(배율 x 2^(단계 - 1))이 한도 이상이면 하나 줄인다.
///   (한도는 단계가 하나면 1 - 0.001, 여럿이면 0.9)
///
/// # 인자
/// - `sigma`: 시그마. (화소)
/// - `resolution_scale`: 해상도 배율. (0 보다 크고 1 이하)
///
/// # 돌려줌
/// 반씩 줄이는 단계 수. (0 이면 줄이지 않는다)
//==============================================================================
pub(crate) fn calculate_backdrop_blur_step_count(sigma: f64, resolution_scale: f64) -> u32 {
	let mut net_scale = if sigma > BACKDROP_BLUR_MAXIMUM_PASS_SIGMA { BACKDROP_BLUR_MAXIMUM_PASS_SIGMA / sigma } else { 1.0 };
	net_scale = net_scale.min(resolution_scale);
	let inverse_scale_ceiling = (1.0 / net_scale).ceil();
	let mut step_count: u32 = 0;
	while ((1u64 << step_count) as f64) < inverse_scale_ceiling {
		step_count += 1;
	}
	if step_count > 0 {
		let final_step_scale = net_scale * (1u64 << (step_count - 1)) as f64;
		let limit = if step_count == 1 { NEAR_IDENTITY_STEP_LIMIT } else { MULTI_PASS_STEP_LIMIT };
		if final_step_scale >= limit {
			step_count -= 1;
		}
	}
	step_count
}

//==============================================================================
/// 한 축의 줄인 단계 칸. (원본 describeBackdropBlurLevel 이 적는 [크기, offset, scale])
/// - 칸 텍셀 자리 t 를 영역 안 자리 x 로 옮기는 셈이 x = offset + t x scale 이다.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct BackdropBlurLevel {
	/// 칸 크기. (텍셀)
	pub(crate) size: i32,
	/// 칸 텍셀 0 의 영역 안 자리. (화소)
	pub(crate) offset: f64,
	/// 칸 텍셀 하나의 영역 길이. (화소)
	pub(crate) scale: f64,
}

//==============================================================================
/// 한 축의 줄인 단계 칸 셈. (원본 describeBackdropBlurLevel)
/// - 줄이지 않는 축: 영역 그대로. (크기 = 길이, offset 0, scale 1)
/// - 가운데 단계(단계 < 단계 수): 가운데 기준 논리 경계 반 길이 h = 길이 x 2^-단계 / 2 를 올림한 P 에 한 화소씩 덧댄 2P + 2 화소. (x = 길이 / 2 + (t - P - 1) x 2^단계)
/// - 마지막 단계(와 그 뒤, 다른 축이 아직 줄 때): 2 x ceil(길이 x 2^-단계 수 / 2) 화소가 영역을 꼭 채운다. (x = t x 길이 / 크기)
///
/// # 인자
/// - `length`: 영역 길이. (화소)
/// - `step_count`: 단계 수.
/// - `step_index`: 지금 단계. (1 부터)
///
/// # 돌려줌
/// 그 단계의 칸.
//==============================================================================
pub(crate) fn describe_backdrop_blur_level(length: i32, step_count: u32, step_index: u32) -> BackdropBlurLevel {
	let length_value = length as f64;
	if step_count == 0 {
		return BackdropBlurLevel {
			size: length,
			offset: 0.0,
			scale: 1.0,
		};
	}
	if step_index < step_count {
		let step_scale = (1u64 << step_index) as f64;
		let half_pixel_count = (length_value / step_scale / 2.0).ceil();
		return BackdropBlurLevel {
			size: (half_pixel_count * 2.0 + 2.0) as i32,
			offset: length_value / 2.0 - (half_pixel_count + 1.0) * step_scale,
			scale: step_scale,
		};
	}
	let final_size = (length_value / (1u64 << step_count) as f64 / 2.0).ceil() * 2.0;
	BackdropBlurLevel {
		size: final_size as i32,
		offset: 0.0,
		scale: length_value / final_size,
	}
}

/// 흐림 칸과 떠 온 칸을 읽는 샘플러. (쌍선형, 가장자리 붙이기)
const LINEAR_SAMPLER: SamplerDescriptor = SamplerDescriptor::new(true, MipmapFilter::None, WrapMode::ClampToEdge);

//==============================================================================
/// 흐림 칸. (색 텍스처 하나를 붙인 프레임버퍼, 쌍선형 거르기와 가장자리 붙이기)
//==============================================================================
#[derive(Clone, Copy)]
pub(crate) struct BackdropBlurTarget {
	/// 색 텍스처.
	pub(crate) texture: GlTexture,
	/// 프레임버퍼.
	pub(crate) framebuffer: GlFramebuffer,
	/// 폭. (텍셀)
	pub(crate) width: i32,
	/// 높이. (텍셀)
	pub(crate) height: i32,
	/// 마지막으로 쓴 프레임 번호.
	used_frame_serial: u64,
}

//==============================================================================
/// 떠 온 칸. (Graphic 의 떠 오기 칸, 멀티샘플이 아닌 것)
//==============================================================================
#[derive(Clone, Copy)]
pub(crate) struct BackdropBlurSource {
	/// 색 텍스처.
	pub(crate) texture: GlTexture,
	/// 프레임버퍼.
	pub(crate) framebuffer: GlFramebuffer,
	/// 폭. (텍셀)
	pub(crate) width: i32,
	/// 높이. (텍셀)
	pub(crate) height: i32,
}

//==============================================================================
/// UI 뒤 흐림 그리개. (원본 BackdropBlurRenderer)
//==============================================================================
pub(crate) struct BackdropBlurRenderer {
	/// 몬 단계 수마다의 줄이기 패스. (칸 번호는 단계 수 - 1, 지연 생성)
	downsample_pass_list: Vec<Option<FullscreenPass>>,
	/// 한 축 가우스 패스. (지연 생성)
	gaussian_pass: Option<FullscreenPass>,
	/// 둥근 네모 덮임을 곱하는 한 축 가우스 패스. (지연 생성)
	round_masked_gaussian_pass: Option<FullscreenPass>,
	/// 둥근 가리기 패스. (지연 생성)
	round_rect_mask_pass: Option<FullscreenPass>,
	/// 둥근 판 바탕 섞기 패스. (지연 생성)
	round_rect_blend_pass: Option<FullscreenPass>,
	/// 담아 둔 칸. ((형식, 폭, 높이, 쓰임) → 칸)
	target_table: HashMap<(TextureFormat, i32, i32, u32), BackdropBlurTarget>,
	/// 프레임 번호. (begin_frame 마다 1 씩)
	frame_serial: u64,
	/// 지난 blur 가 그린 패스 수.
	last_pass_count: u32,
}

impl BackdropBlurRenderer {
	//==============================================================================
	/// 생성. (GL 자원은 처음 흐릴 때 짓는다)
	///
	/// # 돌려줌
	/// 빈 그리개.
	//==============================================================================
	pub(crate) fn new() -> BackdropBlurRenderer {
		BackdropBlurRenderer {
			downsample_pass_list: (0..BACKDROP_BLUR_MAXIMUM_MERGED_STEP_COUNT).map(|_| None).collect(),
			gaussian_pass: None,
			round_masked_gaussian_pass: None,
			round_rect_mask_pass: None,
			round_rect_blend_pass: None,
			target_table: HashMap::new(),
			frame_serial: 0,
			last_pass_count: 0,
		}
	}

	//==============================================================================
	/// 처음 쓸 때 짓는 프로그램을 셰이더 적기에 알리기. (줄이는 단계 수는 화면의 배율과 해상도 배율이, 가리기를 겸하는지는 줄였는지가 정한다)
	//==============================================================================
	pub(crate) fn note_reachable_programs(programs: &ReachablePrograms) {
		for merged_step_count in 1..=BACKDROP_BLUR_MAXIMUM_MERGED_STEP_COUNT {
			programs.add_fullscreen(&format!("BackdropBlurRenderer/downsample {}", merged_step_count), &build_downsample_fragment_shader_source(merged_step_count));
		}
		programs.add_fullscreen("BackdropBlurRenderer/gaussian", &build_gaussian_fragment_shader_source(false));
		programs.add_fullscreen("BackdropBlurRenderer/gaussian round", &build_gaussian_fragment_shader_source(true));
		programs.add_fullscreen("BackdropBlurRenderer/round rect mask", &build_round_rect_mask_fragment_shader_source());
		programs.add_fullscreen("BackdropBlurRenderer/round rect blend", &build_round_rect_blend_fragment_shader_source());
	}

	//==============================================================================
	/// 프레임 시작. (지난 프레임에 쓰지 않은 칸을 지운다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	//==============================================================================
	pub(crate) fn begin_frame(&mut self, gl: &GlContext) {
		self.frame_serial += 1;
		let frame_serial = self.frame_serial;
		self.target_table.retain(|_, target| {
			if target.used_frame_serial + 1 < frame_serial {
				gl.delete_device_render_target(target.framebuffer);
				gl.delete_device_texture(target.texture);
				return false;
			}
			true
		});
	}

	//==============================================================================
	/// 떠 온 영역 흐리기. (원본 blur)
	/// - 부르는 쪽이 묶음을 내보내고 영역을 떠 온 뒤 부른다. 프레임버퍼, 뷰포트, 프로그램, 버텍스 어레이, 섞기, 가위, 0 번 유닛 묶음을 바꾸고 되돌리지 않는다.
	///   (부르는 쪽이 프레임버퍼를 다시 묶고 Graphic::restore_render_state 로 되살린다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트. (색 쓰기 마스크가 모두 켜져 있어야 한다)
	/// - `source`: 떠 온 칸.
	/// - `source_rect`: 칸 안의 영역. ([x, y, 폭, 높이] 텍셀, 아래 줄이 0)
	/// - `sigma_x`: 가로 시그마. (텍셀)
	/// - `sigma_y`: 세로 시그마. (텍셀)
	/// - `resolution_scale`: 해상도 배율. (0 보다 크고 1 이하)
	/// - `is_float_target`: 실수 칸(RGBA16F)에 흐릴지. (거짓이면 RGBA8)
	/// - `is_source_filterable`: 떠 온 칸을 쌍선형으로 읽을 수 있는지. (거짓이면 영역을 RGBA16F 칸에 옮겨 읽는다)
	/// - `result_slot`: 결과 칸 번호. (번호가 다르면 다른 칸에 담는다, 아직 그리지 않은 앞 결과를 덮지 않게)
	/// - `mask_value_list`: 둥근 가리기 값 11 개. (localFromPixel 행렬 가로 행 둘, localOffset 둘, 둥근 네모 가운데 둘과 반 크기 둘, 모서리 반지름, 모두 그리는 좌표, 반지름은 반 크기를 넘지 않게 부르는 쪽이 자른다)
	///   주면 결과에 둥근 네모 덮임을 곱한다. (미리 곱한 알파, 줄이지 않으면 마지막 가우스 패스가, 줄이면 영역 크기의 가리기 패스 하나가 한다, 결과는 영역 크기)
	///
	/// # 돌려줌
	/// 흐린 칸. (영역 전체를 덮는다, 쌍선형 거르기, 가장자리 붙이기) 셰이더나 칸을 짓지 못하면 그 오류 글.
	//==============================================================================
	pub(crate) fn blur(&mut self, gl: &GlContext, source: BackdropBlurSource, source_rect: [i32; 4], sigma_x: f64, sigma_y: f64, resolution_scale: f64, is_float_target: bool, is_source_filterable: bool, result_slot: u32, mask_value_list: Option<&[f32; 11]>) -> Result<BackdropBlurTarget, String> {
		let format = if is_float_target || !is_source_filterable { TextureFormat::Rgba16Float } else { TextureFormat::Rgba8Unorm };
		let region_width = source_rect[2];
		let region_height = source_rect[3];
		let step_count_x = calculate_backdrop_blur_step_count(sigma_x, resolution_scale);
		let step_count_y = calculate_backdrop_blur_step_count(sigma_y, resolution_scale);
		self.ensure_passes(gl)?;
		unsafe {
			gl.disable(glow::BLEND);
			gl.disable(glow::SCISSOR_TEST);
		}

		let mut pass_count = 0;
		let mut current_texture = source.texture;
		let mut current_texture_width = source.width;
		let mut current_texture_height = source.height;
		let mut current_rect = [source_rect[0] as f32, source_rect[1] as f32, region_width as f32, region_height as f32];
		if is_source_filterable {
			// 떠 온 칸은 NEAREST 로 지어졌으므로 쌍선형으로 읽게 바꾼다. (다른 쓰임은 texelFetch 라 거르기를 보지 않는다)
			unsafe {
				gl.active_texture(glow::TEXTURE0);
			}
			gl.set_device_texture_sampler(current_texture, &LINEAR_SAMPLER);
		}
		else {
			// 쌍선형으로 읽을 수 없는 실수 칸은 영역을 RGBA16F 칸으로 옮긴다. (실수끼리의 옮기기)
			let copy_target = self.ensure_target(gl, format, region_width, region_height, TARGET_USAGE_SOURCE_COPY)?;
			unsafe {
				gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(source.framebuffer));
				gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(copy_target.framebuffer));
			}
			gl.blit_device_target(&BlitDescriptor::new_color(Some(source.framebuffer), [source_rect[0], source_rect[1], source_rect[0] + region_width, source_rect[1] + region_height], Some(copy_target.framebuffer), [0, 0, region_width, region_height]));
			current_texture = copy_target.texture;
			current_texture_width = region_width;
			current_texture_height = region_height;
			current_rect[0] = 0.0;
			current_rect[1] = 0.0;
		}
		let mut current_level_x = describe_backdrop_blur_level(region_width, 0, 0);
		let mut current_level_y = describe_backdrop_blur_level(region_height, 0, 0);

		// 줄이기. (BACKDROP_BLUR_MAXIMUM_MERGED_STEP_COUNT 단계까지 두 축을 한 패스로 몰아 셈한다, 첫 패스는 영역 밖을 거울로, 그 뒤는 붙여 읽는다)
		let step_count = step_count_x.max(step_count_y);
		let mut step_mapping_value_list = [0.0f32; BACKDROP_BLUR_MAXIMUM_MERGED_STEP_COUNT as usize * 4];
		let mut level_size_value_list = [0.0f32; BACKDROP_BLUR_MAXIMUM_MERGED_STEP_COUNT as usize * 2];
		let mut downsample_pass_index = 0;
		let mut first_step_index = 1;
		while first_step_index <= step_count {
			let merged_step_count = BACKDROP_BLUR_MAXIMUM_MERGED_STEP_COUNT.min(step_count - first_step_index + 1);
			for merged_step_index in 0..merged_step_count {
				let next_level_x = describe_backdrop_blur_level(region_width, step_count_x, first_step_index + merged_step_index);
				let next_level_y = describe_backdrop_blur_level(region_height, step_count_y, first_step_index + merged_step_index);
				// 지을 칸의 텍셀 t 를 영역 자리 x = 지을 칸 offset + t x 지을 칸 scale 로, 다시 읽는 칸의 텍셀 (x - 읽는 칸 offset) / 읽는 칸 scale 로.
				let mapping_offset = merged_step_index as usize * 4;
				step_mapping_value_list[mapping_offset] = (next_level_x.scale / current_level_x.scale) as f32;
				step_mapping_value_list[mapping_offset + 1] = ((next_level_x.offset - current_level_x.offset) / current_level_x.scale) as f32;
				step_mapping_value_list[mapping_offset + 2] = (next_level_y.scale / current_level_y.scale) as f32;
				step_mapping_value_list[mapping_offset + 3] = ((next_level_y.offset - current_level_y.offset) / current_level_y.scale) as f32;
				let size_offset = merged_step_index as usize * 2;
				level_size_value_list[size_offset] = current_level_x.size as f32;
				level_size_value_list[size_offset + 1] = current_level_y.size as f32;
				current_level_x = next_level_x;
				current_level_y = next_level_y;
			}
			let usage = if downsample_pass_index % 2 == 0 { TARGET_USAGE_DOWNSAMPLE_ODD } else { TARGET_USAGE_DOWNSAMPLE_EVEN };
			let target = self.ensure_target(gl, format, current_level_x.size, current_level_y.size, usage)?;
			self.ensure_downsample_pass(gl, merged_step_count)?;
			let downsample_pass = self.downsample_pass_list[merged_step_count as usize - 1].as_ref().unwrap();
			Self::begin_pass(gl, downsample_pass, target, current_texture, current_texture_width, current_texture_height, current_rect);
			unsafe {
				gl.uniform_4_f32_slice(downsample_pass.get_uniform_location(gl, "stepMappingList").as_ref(), &step_mapping_value_list[..merged_step_count as usize * 4]);
				gl.uniform_2_f32_slice(downsample_pass.get_uniform_location(gl, "levelSizeList").as_ref(), &level_size_value_list[..merged_step_count as usize * 2]);
				gl.uniform_1_i32(downsample_pass.get_uniform_location(gl, "isMirrorSample").as_ref(), if first_step_index == 1 { 1 } else { 0 });
			}
			downsample_pass.draw(gl);
			pass_count += 1;
			downsample_pass_index += 1;
			current_texture = target.texture;
			current_texture_width = target.width;
			current_texture_height = target.height;
			current_rect = [0.0, 0.0, target.width as f32, target.height as f32];
			first_step_index += merged_step_count;
		}

		// 가로, 세로 가우스. (줄인 축의 시그마는 칸 크기 / 영역 크기를 곱해 4 로 자르고, 0.03 이하인 축은 건너뛴다)
		let blur_width = current_rect[2] as i32;
		let blur_height = current_rect[3] as i32;
		let pass_sigma_x = if step_count_x > 0 { (sigma_x * blur_width as f64 / region_width as f64).min(BACKDROP_BLUR_MAXIMUM_PASS_SIGMA) } else { sigma_x };
		let pass_sigma_y = if step_count_y > 0 { (sigma_y * blur_height as f64 / region_height as f64).min(BACKDROP_BLUR_MAXIMUM_PASS_SIGMA) } else { sigma_y };
		let mut result_target: Option<BackdropBlurTarget> = None;
		let is_horizontal_pass_drawn = pass_sigma_x > BACKDROP_BLUR_IDENTITY_SIGMA;
		let is_vertical_pass_drawn = pass_sigma_y > BACKDROP_BLUR_IDENTITY_SIGMA || !is_horizontal_pass_drawn;
		// 흐린 칸이 영역 크기면(줄이지 않았으면) 마지막 가우스 패스가 둥근 가리기를 겸한다.
		let folded_mask_value_list = if blur_width == region_width && blur_height == region_height { mask_value_list } else { None };
		if folded_mask_value_list.is_some() && self.round_masked_gaussian_pass.is_none() {
			self.round_masked_gaussian_pass = Some(FullscreenPass::new(gl, &build_gaussian_fragment_shader_source(true))?);
		}
		if is_horizontal_pass_drawn {
			let horizontal_usage = if is_vertical_pass_drawn { TARGET_USAGE_HORIZONTAL } else { TARGET_USAGE_RESULT + result_slot * 2 };
			let target = self.ensure_target(gl, format, blur_width, blur_height, horizontal_usage)?;
			let horizontal_mask_value_list = if is_vertical_pass_drawn { None } else { folded_mask_value_list };
			let gaussian_pass = if horizontal_mask_value_list.is_some() { self.round_masked_gaussian_pass.as_ref().unwrap() } else { self.gaussian_pass.as_ref().unwrap() };
			Self::begin_pass(gl, gaussian_pass, target, current_texture, current_texture_width, current_texture_height, current_rect);
			if let Some(mask_value_list) = horizontal_mask_value_list {
				Self::set_round_rect_mask_uniforms(gl, gaussian_pass, mask_value_list);
			}
			unsafe {
				gl.uniform_2_f32(gaussian_pass.get_uniform_location(gl, "blurDirection").as_ref(), 1.0, 0.0);
				gl.uniform_1_f32(gaussian_pass.get_uniform_location(gl, "sigma").as_ref(), pass_sigma_x as f32);
			}
			gaussian_pass.draw(gl);
			pass_count += 1;
			result_target = Some(target);
			current_texture = target.texture;
			current_texture_width = blur_width;
			current_texture_height = blur_height;
			current_rect[0] = 0.0;
			current_rect[1] = 0.0;
		}
		if is_vertical_pass_drawn {
			// 가로를 건너뛰었으면 결과를 제 칸에 담아야 하므로 세로를 늘 그린다. (시그마가 0.03 이하면 가운데 텍셀만 옮긴다)
			let target = self.ensure_target(gl, format, blur_width, blur_height, TARGET_USAGE_RESULT + result_slot * 2)?;
			let gaussian_pass = if folded_mask_value_list.is_some() { self.round_masked_gaussian_pass.as_ref().unwrap() } else { self.gaussian_pass.as_ref().unwrap() };
			Self::begin_pass(gl, gaussian_pass, target, current_texture, current_texture_width, current_texture_height, current_rect);
			if let Some(mask_value_list) = folded_mask_value_list {
				Self::set_round_rect_mask_uniforms(gl, gaussian_pass, mask_value_list);
			}
			unsafe {
				gl.uniform_2_f32(gaussian_pass.get_uniform_location(gl, "blurDirection").as_ref(), 0.0, 1.0);
				gl.uniform_1_f32(gaussian_pass.get_uniform_location(gl, "sigma").as_ref(), pass_sigma_y as f32);
			}
			gaussian_pass.draw(gl);
			pass_count += 1;
			result_target = Some(target);
		}
		let mut result_target = result_target.unwrap();
		// 줄였으면 영역 크기 칸에 늘려 읽으며 가린다.
		if let (Some(mask_value_list), None) = (mask_value_list, folded_mask_value_list) {
			result_target = self.draw_round_rect_mask(gl, result_target, region_width, region_height, mask_value_list, format, result_slot)?;
			pass_count += 1;
		}
		self.last_pass_count = pass_count;
		Ok(result_target)
	}

	//==============================================================================
	/// 둥근 가리기 유니폼 올리기. (가리기 값 11 개, blur 의 mask_value_list, 원본 setRoundRectMaskUniforms)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `pass`: 덮임 셈을 가진 패스. (프로그램을 쓰는 중)
	/// - `mask_value_list`: 가리기 값 11 개.
	//==============================================================================
	fn set_round_rect_mask_uniforms(gl: &GlContext, pass: &FullscreenPass, mask_value_list: &[f32; 11]) {
		unsafe {
			gl.uniform_4_f32(pass.get_uniform_location(gl, "localFromPixel").as_ref(), mask_value_list[0], mask_value_list[1], mask_value_list[2], mask_value_list[3]);
			gl.uniform_2_f32(pass.get_uniform_location(gl, "localOffset").as_ref(), mask_value_list[4], mask_value_list[5]);
			gl.uniform_4_f32(pass.get_uniform_location(gl, "roundRect").as_ref(), mask_value_list[6], mask_value_list[7], mask_value_list[8], mask_value_list[9]);
			gl.uniform_1_f32(pass.get_uniform_location(gl, "roundRadius").as_ref(), mask_value_list[10]);
		}
	}

	//==============================================================================
	/// 줄여 흐린 칸에 둥근 네모 가리기. (blur 가 부른다, 영역 크기 칸에 늘려 읽은 흐린 값을 덮임만큼 곱해 담는다, 패스 하나, 원본 drawRoundRectMask)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `source`: 줄여 흐린 칸.
	/// - `region_width`, `region_height`: 영역 크기. (화소)
	/// - `mask_value_list`: 가리기 값 11 개.
	/// - `format`: 칸 형식.
	/// - `result_slot`: 결과 칸 번호.
	///
	/// # 돌려줌
	/// 가린 칸. (영역 크기, 미리 곱한 알파) 셰이더나 칸을 짓지 못하면 그 오류 글.
	//==============================================================================
	fn draw_round_rect_mask(&mut self, gl: &GlContext, source: BackdropBlurTarget, region_width: i32, region_height: i32, mask_value_list: &[f32; 11], format: TextureFormat, result_slot: u32) -> Result<BackdropBlurTarget, String> {
		let target = self.ensure_target(gl, format, region_width, region_height, TARGET_USAGE_RESULT + result_slot * 2 + 1)?;
		if self.round_rect_mask_pass.is_none() {
			self.round_rect_mask_pass = Some(FullscreenPass::new(gl, &build_round_rect_mask_fragment_shader_source())?);
		}
		let round_rect_mask_pass = self.round_rect_mask_pass.as_ref().unwrap();
		unsafe {
			gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target.framebuffer));
			gl.viewport(0, 0, target.width, target.height);
		}
		round_rect_mask_pass.use_program(gl);
		unsafe {
			gl.active_texture(glow::TEXTURE0);
			gl.bind_texture(glow::TEXTURE_2D, Some(source.texture));
			gl.uniform_1_i32(round_rect_mask_pass.get_uniform_location(gl, "sourceTexture").as_ref(), 0);
			gl.uniform_2_f32(round_rect_mask_pass.get_uniform_location(gl, "regionSize").as_ref(), region_width as f32, region_height as f32);
		}
		Self::set_round_rect_mask_uniforms(gl, round_rect_mask_pass, mask_value_list);
		round_rect_mask_pass.draw(gl);
		Ok(target)
	}

	//==============================================================================
	/// 흐린 칸을 둥근 판 꼴로 떠 온 바탕과 섞기. (섞기 모드 다섯에서 blur 바로 뒤에 부른다, 영역 크기 칸에 바탕과 섞은 값을 덮임 비율로 바탕과 이어 담는다, 패스 하나, 원본 blendRoundRect)
	/// - 부르는 쪽은 돌려준 칸을 Copy 섞기로, 틴트와 전역 투명도 없이 덮임이 0 보다 큰 화소에만 깐다. (build_round_rect_blend_fragment_shader_source)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `source`: blur 가 가리기 없이 돌려준 흐린 칸.
	/// - `backdrop`: 떠 온 칸. (blur 에 준 것)
	/// - `source_rect`: 칸 안의 영역. (blur 에 준 것, [x, y, 폭, 높이] 텍셀, 아래 줄이 0)
	/// - `mask_value_list`: 가리기 값 11 개. (blur 의 mask_value_list)
	/// - `blend_mode_index`: 섞기 모드 번호. (1 SourceIn, 2 DestinationIn, 3 Copy, 4 SourceOut, 5 DestinationAtop)
	/// - `tint_value_list`: 틴트 색 넷. (빨강, 초록, 파랑, 알파, 틴트가 없으면 알파 0)
	/// - `global_alpha`: 전역 투명도.
	/// - `is_float_target`, `is_source_filterable`, `result_slot`: blur 에 준 것과 같은 값.
	///
	/// # 돌려줌
	/// 섞은 칸. (영역 크기, 미리 곱한 알파) 셰이더나 칸을 짓지 못하면 그 오류 글.
	//==============================================================================
	pub(crate) fn blend_round_rect(&mut self, gl: &GlContext, source: BackdropBlurTarget, backdrop: BackdropBlurSource, source_rect: [i32; 4], mask_value_list: &[f32; 11], blend_mode_index: i32, tint_value_list: [f32; 4], global_alpha: f32, is_float_target: bool, is_source_filterable: bool, result_slot: u32) -> Result<BackdropBlurTarget, String> {
		let format = if is_float_target || !is_source_filterable { TextureFormat::Rgba16Float } else { TextureFormat::Rgba8Unorm };
		let region_width = source_rect[2];
		let region_height = source_rect[3];
		let target = self.ensure_target(gl, format, region_width, region_height, TARGET_USAGE_RESULT + result_slot * 2 + 1)?;
		if self.round_rect_blend_pass.is_none() {
			self.round_rect_blend_pass = Some(FullscreenPass::new(gl, &build_round_rect_blend_fragment_shader_source())?);
		}
		let round_rect_blend_pass = self.round_rect_blend_pass.as_ref().unwrap();
		unsafe {
			gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target.framebuffer));
			gl.viewport(0, 0, target.width, target.height);
		}
		round_rect_blend_pass.use_program(gl);
		unsafe {
			gl.active_texture(glow::TEXTURE1);
			gl.bind_texture(glow::TEXTURE_2D, Some(backdrop.texture));
			gl.active_texture(glow::TEXTURE0);
			gl.bind_texture(glow::TEXTURE_2D, Some(source.texture));
			gl.uniform_1_i32(round_rect_blend_pass.get_uniform_location(gl, "sourceTexture").as_ref(), 0);
			gl.uniform_1_i32(round_rect_blend_pass.get_uniform_location(gl, "backdropTexture").as_ref(), 1);
			gl.uniform_2_f32(round_rect_blend_pass.get_uniform_location(gl, "regionSize").as_ref(), region_width as f32, region_height as f32);
			gl.uniform_2_i32(round_rect_blend_pass.get_uniform_location(gl, "backdropOffset").as_ref(), source_rect[0], source_rect[1]);
			gl.uniform_4_f32(round_rect_blend_pass.get_uniform_location(gl, "tintColor").as_ref(), tint_value_list[0], tint_value_list[1], tint_value_list[2], tint_value_list[3]);
			gl.uniform_1_f32(round_rect_blend_pass.get_uniform_location(gl, "globalAlpha").as_ref(), global_alpha);
			gl.uniform_1_i32(round_rect_blend_pass.get_uniform_location(gl, "blendModeIndex").as_ref(), blend_mode_index);
		}
		Self::set_round_rect_mask_uniforms(gl, round_rect_blend_pass, mask_value_list);
		round_rect_blend_pass.draw(gl);
		self.last_pass_count += 1;
		Ok(target)
	}

	//==============================================================================
	/// 패스 하나 시작. (목표 칸을 묶고 뷰포트를 칸 전체로, 원본 칸을 0 번 유닛에, 영역과 칸 크기 유니폼을 올린다, 원본 beginPass)
	//==============================================================================
	fn begin_pass(gl: &GlContext, pass: &FullscreenPass, target: BackdropBlurTarget, source_texture: GlTexture, source_texture_width: i32, source_texture_height: i32, source_rect: [f32; 4]) {
		unsafe {
			gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target.framebuffer));
			gl.viewport(0, 0, target.width, target.height);
		}
		pass.use_program(gl);
		unsafe {
			gl.active_texture(glow::TEXTURE0);
			gl.bind_texture(glow::TEXTURE_2D, Some(source_texture));
			gl.uniform_1_i32(pass.get_uniform_location(gl, "sourceTexture").as_ref(), 0);
			gl.uniform_4_f32(pass.get_uniform_location(gl, "sourceRect").as_ref(), source_rect[0], source_rect[1], source_rect[2], source_rect[3]);
			gl.uniform_2_f32(pass.get_uniform_location(gl, "sourceTextureSize").as_ref(), source_texture_width as f32, source_texture_height as f32);
		}
	}

	//==============================================================================
	/// 칸 준비. (형식, 크기, 쓰임이 같은 칸을 다시 쓰고, 없으면 쌍선형 거르기와 가장자리 붙이기로 만든다, 원본 ensureTarget)
	//==============================================================================
	fn ensure_target(&mut self, gl: &GlContext, format: TextureFormat, width: i32, height: i32, usage: u32) -> Result<BackdropBlurTarget, String> {
		let target_key = (format, width, height, usage);
		let frame_serial = self.frame_serial;
		if let Some(target) = self.target_table.get_mut(&target_key) {
			target.used_frame_serial = frame_serial;
			return Ok(*target);
		}
		let texture = gl.create_device_texture(&TextureDescriptor::new_target_plane("BackdropBlur", format, [width as u32, height as u32], LINEAR_SAMPLER))?;
		let framebuffer = gl.create_device_render_target(&RenderTargetDescriptor { label: "BackdropBlur", colors: &[Some(RenderTargetAttachment::new_plane(texture))], depth_stencil: None, resolve_source: None })?;
		let target = BackdropBlurTarget {
			texture,
			framebuffer,
			width,
			height,
			used_frame_serial: frame_serial,
		};
		self.target_table.insert(target_key, target);
		Ok(target)
	}

	//==============================================================================
	/// 줄이기 패스 준비. (몬 단계 수마다 하나, 처음 부를 때 짓는다, 원본 ensureDownsamplePass)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `merged_step_count`: 몬 단계 수. (1 ~ BACKDROP_BLUR_MAXIMUM_MERGED_STEP_COUNT)
	///
	/// # 돌려줌
	/// 셰이더를 짓지 못하면 그 오류 글.
	//==============================================================================
	fn ensure_downsample_pass(&mut self, gl: &GlContext, merged_step_count: u32) -> Result<(), String> {
		let pass_index = merged_step_count as usize - 1;
		if self.downsample_pass_list[pass_index].is_none() {
			self.downsample_pass_list[pass_index] = Some(FullscreenPass::new(gl, &build_downsample_fragment_shader_source(merged_step_count))?);
		}
		Ok(())
	}

	//==============================================================================
	/// 가우스 패스 준비. (처음 부를 때 짓는다)
	//==============================================================================
	fn ensure_passes(&mut self, gl: &GlContext) -> Result<(), String> {
		if self.gaussian_pass.is_none() {
			self.gaussian_pass = Some(FullscreenPass::new(gl, &build_gaussian_fragment_shader_source(false))?);
		}
		Ok(())
	}

	//==============================================================================
	/// 지난 blur 가 그린 패스 수 반환. (줄이기와 가로, 세로를 센다)
	///
	/// # 돌려줌
	/// 패스 수.
	//==============================================================================
	pub(crate) fn get_last_pass_count(&self) -> u32 {
		self.last_pass_count
	}

	//==============================================================================
	/// 담아 둔 칸 수 반환. (시험용)
	///
	/// # 돌려줌
	/// 칸 수.
	//==============================================================================
	#[cfg(all(test, target_os = "macos"))]
	pub(crate) fn get_target_count(&self) -> usize {
		self.target_table.len()
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	//==============================================================================
	/// 줄이는 단계 수와 단계 칸이 원본과 같은지. (원본 tests/core/backdropblur.test.mjs)
	//==============================================================================
	#[test]
	fn step_count_and_levels_follow_skia() {
		let step_count_list: Vec<u32> = [(2.0, 1.0), (4.0, 1.0), (4.2, 1.0), (6.0, 1.0), (8.5, 1.0), (9.0, 1.0), (12.0, 1.0), (24.0, 1.0), (40.0, 1.0), (2.0, 0.5), (2.0, 0.3), (6.0, 0.25), (100.0, 1.0)].iter().map(|(sigma, resolution_scale)| calculate_backdrop_blur_step_count(*sigma, *resolution_scale)).collect();
		assert_eq!(step_count_list, vec![0, 0, 1, 1, 1, 2, 2, 3, 4, 1, 2, 2, 5]);

		let level_list: Vec<(i32, f64, f64)> = [(90, 0, 0), (90, 1, 1), (90, 2, 1), (90, 2, 2), (136, 4, 3), (136, 4, 4), (80, 4, 4), (1, 2, 1), (1, 2, 2)].iter().map(|(length, step_count, step_index)| {
			let level = describe_backdrop_blur_level(*length, *step_count, *step_index);
			(level.size, level.offset, level.scale)
		}).collect();
		assert_eq!(level_list, vec![(90, 0.0, 1.0), (46, 0.0, 90.0 / 46.0), (48, -3.0, 2.0), (24, 0.0, 3.75), (20, -12.0, 8.0), (10, 0.0, 13.6), (6, 0.0, 80.0 / 6.0), (4, -3.5, 2.0), (2, 0.0, 0.5)]);
	}
}
