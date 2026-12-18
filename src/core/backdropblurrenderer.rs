//==============================================================================
//! UI 뒤 흐림 그리개. (vanilla.js core/graphic/backdropblurrenderer.js 의 BackdropBlurRenderer, Graphic::draw_backdrop_blur 가 쓴다, 원본과 같은 셈, 같은 셰이더)
//! - 그릴 영역 아래를 떠 온 칸을 받아 줄인 해상도에서 분리 가우스로 흐린 칸을 돌려준다. 칸은 영역과 같은 방향(아래 줄이 0)이다.
//! - 셈은 크롬 backdrop-filter: blur() 를 따른다. (블링크가 넘긴 시그마를 viz 가 스키아 이미지 필터로 흐린다)
//!   - 시그마는 blur() 의 길이 그대로다. (Filter Effects 1 의 blur() 는 가우스 표준편차)
//!   - 영역 밖은 영역 가장자리에서 거울로 비춘다. (viz SkiaRenderer 가 backdrop 을 요소 경계로 자르는 SkImageFilters::Crop(경계, SkTileMode::kMirror))
//!   - 축마다 시그마가 4 텍셀(스키아 SkShaderBlurAlgorithm::kMaxLinearSigma)을 넘으면 줄여 흐린다. 줄이는 단계 수와 칸 크기는 스키아 FilterResult::rescale 과 같다.
//!     단계 수는 downscale_step_count(4 / 시그마) 이고(1 / 배율을 올림한 수의 다음 2 의 거듭제곱 지수, 마지막 단계 배율이 0.9 이상이면 하나 줄임), 가운데를 기준으로 반씩 줄인다.
//!     가운데 단계는 논리 경계를 올림한 화소에 한 화소씩 덧대고, 마지막 단계는 2 x ceil(길이 x 2^-단계 / 2) 화소로 영역을 꼭 채운다. 첫 단계는 거울, 그 뒤는 붙이기로 읽는다.
//!     줄인 칸의 시그마는 시그마 x 칸 크기 / 영역 크기를 4 로 자른 것이다. (FilterResult::blur 의 lowResSigma)
//!   - 낟알은 3 시그마까지이고, 시그마가 0.03 이하인 축은 흐리지 않는다. (스키아 SkBlurEngine::SigmaToRadius, IsEffectivelyIdentity)
//!   - 낟알은 이웃한 두 텍셀을 쌍선형 읽기 하나로 묶는다. (ScreenEffect 의 gaussian_blur 와 같은 셈)
//! - 해상도 배율을 주면 줄이는 배율을 4 / 시그마 와 해상도 배율 가운데 작은 것으로 삼는다. (같은 단계 셈이라 2 의 거듭제곱 칸으로 내려간다)
//! - 떠 온 칸을 쌍선형으로 읽을 수 없으면(웹에서 RGBA32F 인데 OES_texture_float_linear 가 없음) 영역을 RGBA16F 칸에 blit_framebuffer 로 옮겨 그것을 읽는다.
//! - 칸은 형식과 크기와 쓰임(옮김, 줄이기 둘, 가로, 세로)마다 담아 두고, 지난 프레임에 쓰지 않은 것은 프레임 첫머리에 지운다. (begin_frame)
//==============================================================================
use crate::core::fullscreenpass::FullscreenPass;
use crate::core::glcontext::GlContext;
use crate::core::graphic::{GlFramebuffer, GlTexture};
use std::collections::HashMap;

//==============================================================================
// 전역 상수 목록.
//==============================================================================
/// 한 패스의 시그마 한도. (텍셀, 넘으면 반씩 줄인다, 스키아 kMaxLinearSigma)
pub(crate) const BACKDROP_BLUR_MAXIMUM_PASS_SIGMA: f64 = 4.0;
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

/// 칸 쓰임. (같은 크기라도 쓰임이 다르면 다른 칸을 쓴다, 한 패스가 읽는 칸과 쓰는 칸이 같지 않게, 줄이기는 단계마다 둘을 번갈아 쓴다)
const TARGET_USAGE_DOWNSAMPLE_EVEN: u32 = 0;
const TARGET_USAGE_DOWNSAMPLE_ODD: u32 = 1;
const TARGET_USAGE_HORIZONTAL: u32 = 2;
const TARGET_USAGE_VERTICAL: u32 = 3;
const TARGET_USAGE_SOURCE_COPY: u32 = 4;
/// 하나로 줄이지 않는 마지막 단계 배율 한도. (스키아 downscale_step_count 의 kMultiPassLimit 과 kNearIdentityLimit = 1 - kRoundEpsilon)
const MULTI_PASS_STEP_LIMIT: f64 = 0.9;
const NEAR_IDENTITY_STEP_LIMIT: f64 = 1.0 - 1e-3;

//==============================================================================
/// 줄이기 패스 셰이더 소스. (목표 칸 화소 가운데를 원본 영역 안 자리로 옮겨 쌍선형으로 읽는다, 뷰포트는 목표 칸 전체, 첫 단계는 거울 그 뒤는 붙이기)
///
/// # 돌려줌
/// 원본 DOWNSAMPLE_FRAGMENTSHADER_SOURCE 와 같은 글.
//==============================================================================
fn build_downsample_fragment_shader_source() -> String {
	format!("#version 300 es
precision highp float;
{}
uniform vec2 targetToSourceScale;
uniform vec2 targetToSourceOffset;
uniform int isMirrorSample;
out vec4 outputColor;
void main() {{
	vec2 sourcePoint = gl_FragCoord.xy * targetToSourceScale + targetToSourceOffset;
	if (isMirrorSample == 1) {{
		outputColor = sampleMirrored(sourcePoint);
	}}
	else {{
		outputColor = sampleClamped(sourcePoint);
	}}
}}
", MIRROR_SAMPLE_SOURCE)
}

//==============================================================================
/// 한 축 가우스 패스 셰이더 소스. (목표 칸은 원본 영역과 같은 크기, 이웃 두 텍셀을 무게 자리 하나로 읽는다, 낟알은 ceil(3 시그마)까지)
///
/// # 돌려줌
/// 원본 GAUSSIAN_FRAGMENTSHADER_SOURCE 와 같은 글.
//==============================================================================
fn build_gaussian_fragment_shader_source() -> String {
	format!("#version 300 es
precision highp float;
{}
uniform vec2 blurDirection;
uniform float sigma;
out vec4 outputColor;
void main() {{
	vec2 centerPoint = gl_FragCoord.xy;
	vec4 sum = sampleMirrored(centerPoint);
	if (sigma <= {}) {{
		outputColor = sum;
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
	outputColor = sum / total;
}}
", MIRROR_SAMPLE_SOURCE, BACKDROP_BLUR_IDENTITY_SIGMA)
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
	/// 줄이기 패스. (지연 생성)
	downsample_pass: Option<FullscreenPass>,
	/// 한 축 가우스 패스. (지연 생성)
	gaussian_pass: Option<FullscreenPass>,
	/// 담아 둔 칸. ((형식, 폭, 높이, 쓰임) → 칸)
	target_table: HashMap<(u32, i32, i32, u32), BackdropBlurTarget>,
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
			downsample_pass: None,
			gaussian_pass: None,
			target_table: HashMap::new(),
			frame_serial: 0,
			last_pass_count: 0,
		}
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
				unsafe {
					gl.delete_framebuffer(target.framebuffer);
					gl.delete_texture(target.texture);
				}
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
	///
	/// # 돌려줌
	/// 흐린 칸. (영역 전체를 덮는다, 쌍선형 거르기, 가장자리 붙이기) 셰이더나 칸을 짓지 못하면 그 오류 글.
	//==============================================================================
	pub(crate) fn blur(&mut self, gl: &GlContext, source: BackdropBlurSource, source_rect: [i32; 4], sigma_x: f64, sigma_y: f64, resolution_scale: f64, is_float_target: bool, is_source_filterable: bool) -> Result<BackdropBlurTarget, String> {
		let internal_format = if is_float_target || !is_source_filterable { glow::RGBA16F } else { glow::RGBA8 };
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
				gl.bind_texture(glow::TEXTURE_2D, Some(current_texture));
				gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
				gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
			}
		}
		else {
			// 쌍선형으로 읽을 수 없는 실수 칸은 영역을 RGBA16F 칸으로 옮긴다. (실수끼리의 blit_framebuffer)
			let copy_target = self.ensure_target(gl, internal_format, region_width, region_height, TARGET_USAGE_SOURCE_COPY)?;
			unsafe {
				gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(source.framebuffer));
				gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(copy_target.framebuffer));
				gl.blit_framebuffer(source_rect[0], source_rect[1], source_rect[0] + region_width, source_rect[1] + region_height, 0, 0, region_width, region_height, glow::COLOR_BUFFER_BIT, glow::NEAREST);
			}
			current_texture = copy_target.texture;
			current_texture_width = region_width;
			current_texture_height = region_height;
			current_rect[0] = 0.0;
			current_rect[1] = 0.0;
		}
		let mut current_level_x = describe_backdrop_blur_level(region_width, 0, 0);
		let mut current_level_y = describe_backdrop_blur_level(region_height, 0, 0);

		// 줄이기. (단계마다 두 축을 한 패스로, 첫 단계는 영역 밖을 거울로, 그 뒤는 붙여 읽는다)
		let step_count = step_count_x.max(step_count_y);
		for step_index in 1..=step_count {
			let next_level_x = describe_backdrop_blur_level(region_width, step_count_x, step_index);
			let next_level_y = describe_backdrop_blur_level(region_height, step_count_y, step_index);
			let usage = if step_index % 2 == 0 { TARGET_USAGE_DOWNSAMPLE_EVEN } else { TARGET_USAGE_DOWNSAMPLE_ODD };
			let target = self.ensure_target(gl, internal_format, next_level_x.size, next_level_y.size, usage)?;
			let downsample_pass = self.downsample_pass.as_ref().unwrap();
			Self::begin_pass(gl, downsample_pass, target, current_texture, current_texture_width, current_texture_height, current_rect);
			// 목표 텍셀 t 를 영역 자리 x = 목표 offset + t x 목표 scale 로, 다시 원본 텍셀 (x - 원본 offset) / 원본 scale 로.
			unsafe {
				gl.uniform_2_f32(downsample_pass.get_uniform_location(gl, "targetToSourceScale").as_ref(), (next_level_x.scale / current_level_x.scale) as f32, (next_level_y.scale / current_level_y.scale) as f32);
				gl.uniform_2_f32(downsample_pass.get_uniform_location(gl, "targetToSourceOffset").as_ref(), ((next_level_x.offset - current_level_x.offset) / current_level_x.scale) as f32, ((next_level_y.offset - current_level_y.offset) / current_level_y.scale) as f32);
				gl.uniform_1_i32(downsample_pass.get_uniform_location(gl, "isMirrorSample").as_ref(), if step_index == 1 { 1 } else { 0 });
			}
			downsample_pass.draw(gl);
			pass_count += 1;
			current_texture = target.texture;
			current_texture_width = target.width;
			current_texture_height = target.height;
			current_rect = [0.0, 0.0, target.width as f32, target.height as f32];
			current_level_x = next_level_x;
			current_level_y = next_level_y;
		}

		// 가로, 세로 가우스. (줄인 축의 시그마는 칸 크기 / 영역 크기를 곱해 4 로 자르고, 0.03 이하인 축은 건너뛴다)
		let blur_width = current_rect[2] as i32;
		let blur_height = current_rect[3] as i32;
		let pass_sigma_x = if step_count_x > 0 { (sigma_x * blur_width as f64 / region_width as f64).min(BACKDROP_BLUR_MAXIMUM_PASS_SIGMA) } else { sigma_x };
		let pass_sigma_y = if step_count_y > 0 { (sigma_y * blur_height as f64 / region_height as f64).min(BACKDROP_BLUR_MAXIMUM_PASS_SIGMA) } else { sigma_y };
		let mut result_target: Option<BackdropBlurTarget> = None;
		if pass_sigma_x > BACKDROP_BLUR_IDENTITY_SIGMA {
			let target = self.ensure_target(gl, internal_format, blur_width, blur_height, TARGET_USAGE_HORIZONTAL)?;
			let gaussian_pass = self.gaussian_pass.as_ref().unwrap();
			Self::begin_pass(gl, gaussian_pass, target, current_texture, current_texture_width, current_texture_height, current_rect);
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
		if pass_sigma_y > BACKDROP_BLUR_IDENTITY_SIGMA || result_target.is_none() {
			// 가로를 건너뛰었으면 결과를 제 칸에 담아야 하므로 세로를 늘 그린다. (시그마가 0.03 이하면 가운데 텍셀만 옮긴다)
			let target = self.ensure_target(gl, internal_format, blur_width, blur_height, TARGET_USAGE_VERTICAL)?;
			let gaussian_pass = self.gaussian_pass.as_ref().unwrap();
			Self::begin_pass(gl, gaussian_pass, target, current_texture, current_texture_width, current_texture_height, current_rect);
			unsafe {
				gl.uniform_2_f32(gaussian_pass.get_uniform_location(gl, "blurDirection").as_ref(), 0.0, 1.0);
				gl.uniform_1_f32(gaussian_pass.get_uniform_location(gl, "sigma").as_ref(), pass_sigma_y as f32);
			}
			gaussian_pass.draw(gl);
			pass_count += 1;
			result_target = Some(target);
		}
		self.last_pass_count = pass_count;
		Ok(result_target.unwrap())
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
	fn ensure_target(&mut self, gl: &GlContext, internal_format: u32, width: i32, height: i32, usage: u32) -> Result<BackdropBlurTarget, String> {
		let target_key = (internal_format, width, height, usage);
		let frame_serial = self.frame_serial;
		if let Some(target) = self.target_table.get_mut(&target_key) {
			target.used_frame_serial = frame_serial;
			return Ok(*target);
		}
		let is_float_target = internal_format == glow::RGBA16F;
		let target = unsafe {
			let texture = gl.create_texture()?;
			gl.bind_texture(glow::TEXTURE_2D, Some(texture));
			gl.tex_image_2d(glow::TEXTURE_2D, 0, internal_format as i32, width, height, 0, glow::RGBA, if is_float_target { glow::HALF_FLOAT } else { glow::UNSIGNED_BYTE }, glow::PixelUnpackData::Slice(None));
			gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
			gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
			gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
			gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
			let framebuffer = gl.create_framebuffer()?;
			gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
			gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(texture), 0);
			BackdropBlurTarget {
				texture,
				framebuffer,
				width,
				height,
				used_frame_serial: frame_serial,
			}
		};
		self.target_table.insert(target_key, target);
		Ok(target)
	}

	//==============================================================================
	/// 줄이기와 가우스 패스 준비. (처음 부를 때 짓는다)
	//==============================================================================
	fn ensure_passes(&mut self, gl: &GlContext) -> Result<(), String> {
		if self.downsample_pass.is_none() {
			self.downsample_pass = Some(FullscreenPass::new(gl, &build_downsample_fragment_shader_source())?);
		}
		if self.gaussian_pass.is_none() {
			self.gaussian_pass = Some(FullscreenPass::new(gl, &build_gaussian_fragment_shader_source())?);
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
	#[cfg(test)]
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
