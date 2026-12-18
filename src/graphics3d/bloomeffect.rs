//==============================================================================
//! 블룸 이펙트. (원본 graphics3d/bloomeffect.js)
//! - 밝은 영역 추출 → 하프 해상도 가우시안 블러 핑퐁. render() 결과 텍스처를 최종 합성 패스에서 가산하는 방식으로 쓴다.
//! - 셰이더와 패스 순서, 기본값(임계 0.5 ~ 0.95, 반복 2)은 원본과 같다.
//! - 주고받는 판은 기본 RGBA8 이라 1 을 넘는 밝은 값이 잘린다. set_use_float_color(true) 면 RGBA16F 로 지어 HDR 값을 그대로 흐린다.
//! - 시작 해상도: set_resolution_scale(배율) 로 주고받는 판을 씬 x 배율로 짓는다. (0.25 ~ 1, 기본 0.5 반 해상도, 유니티 URP Bloom 의 Downscale)
//!   반보다 작으면 밝은 영역 추출이 판 화소 하나가 덮는 씬 화소 묶음을 네 번 읽어 고르게 줄인다. (기본 0.5 는 지금까지와 같은 프로그램과 판 크기)
//! - GL 을 쓰는 함수는 gl 을 받고, 생성과 크기 변경은 GL 객체를 못 만들면 오류(Result)를 돌려준다.
//==============================================================================
use crate::core::glcontext::GlContext;
use crate::core::graphic::GlTexture;
use crate::graphics3d::fullscreenpass::FullscreenPass;
use crate::graphics3d::rendertarget::{RenderTarget, RenderTargetOptions};
use crate::core::gluniform::GlUniformF64;

//==============================================================================
// 전역 상수 목록.
//==============================================================================
// 판을 덮어쓰기 앞에 비울 값. (옛 내용을 읽어 들이지 않게 하는 비우기. invalidate_framebuffer 는 아이패드와 아이폰 사파리에서 프레임마다 수 ~ 수십 ms 가 붙어 쓰지 않는다, 원본 ZERO_CLEAR_FLOAT_VALUE)
const ZERO_CLEAR_FLOAT_VALUE: [f32; 4] = [0.0; 4];
/// 밝은 영역 추출 패스. (씬 → 하프 해상도)
const BRIGHTPASS_FRAGMENTSHADER_SOURCE: &str = "#version 300 es
precision highp float;
in vec2 fragmentTextureCoordinate;
uniform sampler2D sceneTexture;
uniform vec2 thresholdRange;
out vec4 outputColor;
void main() {
	vec3 sceneColor = texture(sceneTexture, fragmentTextureCoordinate).rgb;
	float brightness = max(max(sceneColor.r, sceneColor.g), sceneColor.b);
	float extractFactor = smoothstep(thresholdRange.x, thresholdRange.y, brightness);
	outputColor = vec4(sceneColor * extractFactor, 1.0);
}";

/// 넓게 읽는 밝은 영역 추출 패스. (시작 해상도가 반보다 작을 때, 판 화소 하나가 덮는 씬 화소 묶음을 쌍선형 네 번으로 고르게 읽어 평균한 뒤 문턱을 건다)
/// - 한 번 읽기는 쌍선형이라 씬 2 x 2 만 덮어, 1/4 해상도면 4 x 4 묶음 가운데 넷만 읽혀 작은 빛점이 깜빡인다. 네 귀를 sceneTexelOffset 만큼 벌려 읽어 묶음 전체를 덮는다.
const WIDE_BRIGHTPASS_FRAGMENTSHADER_SOURCE: &str = "#version 300 es
precision highp float;
in vec2 fragmentTextureCoordinate;
uniform sampler2D sceneTexture;
uniform vec2 thresholdRange;
uniform vec2 sceneTexelOffset;
out vec4 outputColor;
vec3 readScene(vec2 offset) {
	return texture(sceneTexture, fragmentTextureCoordinate + sceneTexelOffset * offset).rgb;
}
void main() {
	vec3 sceneColor = (readScene(vec2(-1.0, -1.0)) + readScene(vec2(1.0, -1.0)) + readScene(vec2(-1.0, 1.0)) + readScene(vec2(1.0, 1.0))) * 0.25;
	float brightness = max(max(sceneColor.r, sceneColor.g), sceneColor.b);
	float extractFactor = smoothstep(thresholdRange.x, thresholdRange.y, brightness);
	outputColor = vec4(sceneColor * extractFactor, 1.0);
}";

/// 시작 해상도 배율의 가장 작은 값. (유니티 URP Bloom 의 Downscale 사분의 일)
const BLOOM_RESOLUTION_SCALE_MINIMUM: f64 = 0.25;
/// 시작 해상도 배율의 가장 큰 값. (씬 판 그대로)
const BLOOM_RESOLUTION_SCALE_MAXIMUM: f64 = 1.0;
/// 시작 해상도 배율의 기본값. (반 해상도)
const BLOOM_RESOLUTION_SCALE_DEFAULT: f64 = 0.5;

/// 9탭 가우시안 블러 패스. (가로/세로 분리)
const BLUR_FRAGMENTSHADER_SOURCE: &str = "#version 300 es
precision highp float;
in vec2 fragmentTextureCoordinate;
uniform sampler2D sourceTexture;
uniform vec2 blurDirection; // (1/width, 0) 또는 (0, 1/height)
out vec4 outputColor;
void main() {
	float weights[5] = float[5](0.227027, 0.1945946, 0.1216216, 0.054054, 0.016216);
	vec3 color = texture(sourceTexture, fragmentTextureCoordinate).rgb * weights[0];
	for (int tapIndex = 1; tapIndex < 5; ++tapIndex) {
		vec2 tapOffset = blurDirection * float(tapIndex) * 1.6;
		color += texture(sourceTexture, fragmentTextureCoordinate + tapOffset).rgb * weights[tapIndex];
		color += texture(sourceTexture, fragmentTextureCoordinate - tapOffset).rgb * weights[tapIndex];
	}
	outputColor = vec4(color, 1.0);
}";

//==============================================================================
/// 블룸 이펙트.
///
/// # 예제
/// 씬 렌더 타겟에서 블룸을 만들고 결과를 합성 패스의 1 번 유닛에 묶기
/// ```rust,no_run
/// use vanilla::{BloomEffect, RenderTarget};
///
/// fn create_bloom(gl: &vanilla::GlContext) -> Result<BloomEffect, String> {
/// 	let mut bloom_effect = BloomEffect::new(gl)?;
/// 	bloom_effect.set_threshold(0.7, 0.95);
/// 	Ok(bloom_effect)
/// }
///
/// fn render_bloom(gl: &vanilla::GlContext, bloom_effect: &mut BloomEffect, scene_render_target: &RenderTarget) -> Result<(), String> {
/// 	bloom_effect.resize(gl, scene_render_target.get_width(), scene_render_target.get_height())?;
/// 	bloom_effect.render(gl, scene_render_target.get_color_texture(0));
/// 	unsafe {
/// 		gl.active_texture(glow::TEXTURE1);
/// 		gl.bind_texture(glow::TEXTURE_2D, bloom_effect.get_result_texture());
/// 		gl.active_texture(glow::TEXTURE0);
/// 	}
/// 	Ok(())
/// }
/// ```
//==============================================================================
pub struct BloomEffect {
	bright_pass: FullscreenPass,
	blur_pass: FullscreenPass,
	ping_render_target: RenderTarget,
	pong_render_target: RenderTarget,
	threshold_start: f64,
	threshold_end: f64,
	iteration_count: u32,
	/// 주고받는 판의 씬에 대한 배율. (0.25 ~ 1, 기본 0.5)
	resolution_scale: f64,
	/// resize 로 받은 씬 크기. (0 이면 아직 받지 않음)
	scene_width: i32,
	scene_height: i32,
	/// 넓게 읽는 밝은 영역 추출 패스. (배율을 반보다 작게 처음 줄 때 짓는다, render 가 &self 라 그리기 앞에 짓는다)
	wide_bright_pass: Option<FullscreenPass>,
}

impl BloomEffect {
	//==============================================================================
	/// 생성. (패스 2개 + 2x2 렌더 타겟 2장, resize 로 크기를 맞춘다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트. (Graphic::get_gl 로 꺼낸다)
	///
	/// # 돌려줌
	/// 새 블룸 이펙트. (임계 0.5 ~ 0.95, 반복 2, RGBA8 판) 셰이더 컴파일이나 GL 객체 만들기에 실패하면 Err(오류 글).
	//==============================================================================
	pub fn new(gl: &GlContext) -> Result<BloomEffect, String> {
		let bright_pass = FullscreenPass::new(gl, BRIGHTPASS_FRAGMENTSHADER_SOURCE)?;
		let blur_pass = match FullscreenPass::new(gl, BLUR_FRAGMENTSHADER_SOURCE) {
			Ok(blur_pass) => {
				blur_pass
			}
			Err(error) => {
				bright_pass.destroy(gl);
				return Err(error);
			}
		};
		let (ping_render_target, pong_render_target) = match create_render_target_pair(gl, 2, 2, None) {
			Ok(render_target_pair) => {
				render_target_pair
			}
			Err(error) => {
				bright_pass.destroy(gl);
				blur_pass.destroy(gl);
				return Err(error);
			}
		};
		Ok(BloomEffect {
			bright_pass,
			blur_pass,
			ping_render_target,
			pong_render_target,
			threshold_start: 0.5,
			threshold_end: 0.95,
			iteration_count: 2,
			resolution_scale: BLOOM_RESOLUTION_SCALE_DEFAULT,
			scene_width: 0,
			scene_height: 0,
			wide_bright_pass: None,
		})
	}

	//==============================================================================
	/// 크기 변경. (씬 해상도 기준, 내부는 씬 x 시작 해상도 배율, 기본 하프 해상도)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `scene_width`: 씬 가로 크기. (픽셀, 판은 그 x 배율을 내림하고 최소 1)
	/// - `scene_height`: 씬 세로 크기. (픽셀, 판은 그 x 배율을 내림하고 최소 1)
	///
	/// # 돌려줌
	/// 판을 맞췄으면 Ok. 다시 짓다 GL 객체를 못 만들면 Err(GL 의 오류 글).
	//==============================================================================
	pub fn resize(&mut self, gl: &GlContext, scene_width: i32, scene_height: i32) -> Result<(), String> {
		self.scene_width = scene_width;
		self.scene_height = scene_height;
		let target_width = ((scene_width as f64 * self.resolution_scale).floor() as i32).max(1);
		let target_height = ((scene_height as f64 * self.resolution_scale).floor() as i32).max(1);
		self.ping_render_target.resize(gl, target_width, target_height)?;
		self.pong_render_target.resize(gl, target_width, target_height)?;
		Ok(())
	}

	//==============================================================================
	/// 시작 해상도 배율 설정. (주고받는 판 = 씬 x 배율, 0.25 ~ 1, 기본 0.5, 유니티 URP Bloom 의 Downscale 반과 사분의 일)
	/// - 판 화소가 1/4 로 줄어 추출과 흐림 값이 준다. 흐림 걸음은 판 화소라 같은 반복 수면 화면에 견준 번짐이 넓어진다.
	/// - 받은 씬 크기가 있으면 판을 바로 다시 짓는다. 반보다 작게 처음 주면 넓게 읽는 추출 패스를 여기서 짓는다. (render 가 &self 라서)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `resolution_scale`: 씬에 대한 배율. (0.25 ~ 1, 수가 아니면 무시)
	///
	/// # 돌려줌
	/// 맞췄으면 Ok. 패스나 판을 못 지으면 Err(GL 의 오류 글).
	///
	/// # 예제
	/// 가벼운 기기에서 사분의 일 해상도로 시작하기
	/// ```rust,no_run
	/// use vanilla::BloomEffect;
	///
	/// fn create_quarter_bloom(gl: &vanilla::GlContext) -> Result<BloomEffect, String> {
	/// 	let mut bloom_effect = BloomEffect::new(gl)?;
	/// 	bloom_effect.resize(gl, 1280, 720)?;
	/// 	bloom_effect.set_resolution_scale(gl, 0.25)?;
	/// 	assert_eq!(bloom_effect.get_ping_render_target().get_width(), 320);
	/// 	Ok(bloom_effect)
	/// }
	/// ```
	//==============================================================================
	pub fn set_resolution_scale(&mut self, gl: &GlContext, resolution_scale: f64) -> Result<(), String> {
		if !resolution_scale.is_finite() {
			return Ok(());
		}
		let safe_resolution_scale = resolution_scale.clamp(BLOOM_RESOLUTION_SCALE_MINIMUM, BLOOM_RESOLUTION_SCALE_MAXIMUM);
		if safe_resolution_scale == self.resolution_scale {
			return Ok(());
		}
		if safe_resolution_scale < BLOOM_RESOLUTION_SCALE_DEFAULT && self.wide_bright_pass.is_none() {
			self.wide_bright_pass = Some(FullscreenPass::new(gl, WIDE_BRIGHTPASS_FRAGMENTSHADER_SOURCE)?);
		}
		self.resolution_scale = safe_resolution_scale;
		if self.scene_width > 0 && self.scene_height > 0 {
			self.resize(gl, self.scene_width, self.scene_height)?;
		}
		Ok(())
	}

	//==============================================================================
	/// 시작 해상도 배율 반환.
	///
	/// # 돌려줌
	/// 씬에 대한 배율. (0.25 ~ 1)
	//==============================================================================
	pub fn get_resolution_scale(&self) -> f64 {
		self.resolution_scale
	}

	//==============================================================================
	/// 블룸 렌더링. (호출 후 결과는 get_result_texture())
	/// - 부수 효과: 깊이/블렌드 비활성, TEXTURE0 활성, 프레임버퍼 바인드가 변경된다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `scene_color_texture`: 밝은 영역을 뽑을 씬 컬러 텍스처. (보통 씬 RenderTarget 의 get_color_texture(0))
	//==============================================================================
	pub fn render(&self, gl: &GlContext, scene_color_texture: Option<GlTexture>) {
		unsafe {
			crate::core::glstatecache::disable(gl, glow::DEPTH_TEST);
			crate::core::glstatecache::disable(gl, glow::BLEND);
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
		}

		// 1. 밝은 영역 추출. (씬 → 핑)
		let ping_render_target = &self.ping_render_target;
		let pong_render_target = &self.pong_render_target;
		ping_render_target.bind(gl);
		unsafe {
			gl.clear_buffer_f32_slice(glow::COLOR, 0, &ZERO_CLEAR_FLOAT_VALUE);
		}
		let resolution_scale = self.resolution_scale;
		let wide_bright_pass = if resolution_scale < BLOOM_RESOLUTION_SCALE_DEFAULT && self.scene_width > 0 && self.scene_height > 0 {
			self.wide_bright_pass.as_ref()
		}
		else {
			None
		};
		let bright_pass = match wide_bright_pass {
			Some(wide_bright_pass) => {
				wide_bright_pass
			}
			None => {
				&self.bright_pass
			}
		};
		bright_pass.use_program(gl);
		let bright_scene_texture_location = bright_pass.get_uniform_location(gl, "sceneTexture");
		let bright_threshold_range_location = bright_pass.get_uniform_location(gl, "thresholdRange");
		unsafe {
			gl.uniform_1_i32(bright_scene_texture_location.as_ref(), 0);
			gl.uniform_2_f64(bright_threshold_range_location.as_ref(), self.threshold_start, self.threshold_end);
			if wide_bright_pass.is_some() {
				// 판 화소 하나가 덮는 씬 화소 묶음(한 변 1 / 배율)의 네 귀 쪽을 쌍선형으로 읽는다. (묶음 4 면 1 씬 화소, 2 면 0.5 씬 화소 벌림)
				let offset_texel_count = 0.25 / resolution_scale;
				let scene_texel_offset_location = bright_pass.get_uniform_location(gl, "sceneTexelOffset");
				gl.uniform_2_f64(scene_texel_offset_location.as_ref(), offset_texel_count / self.scene_width as f64, offset_texel_count / self.scene_height as f64);
			}
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, scene_color_texture);
		}
		bright_pass.draw(gl);

		// 2. 가로/세로 가우시안 블러 핑퐁.
		let blur_pass = &self.blur_pass;
		blur_pass.use_program(gl);
		let blur_source_texture_location = blur_pass.get_uniform_location(gl, "sourceTexture");
		let blur_direction_location = blur_pass.get_uniform_location(gl, "blurDirection");
		unsafe {
			gl.uniform_1_i32(blur_source_texture_location.as_ref(), 0);
		}
		for _blur_index in 0..self.iteration_count {
			// 가로. (핑 → 퐁)
			pong_render_target.bind(gl);
			unsafe {
				gl.clear_buffer_f32_slice(glow::COLOR, 0, &ZERO_CLEAR_FLOAT_VALUE);
			}
			let ping_width = ping_render_target.get_width() as f64;
			unsafe {
				gl.uniform_2_f64(blur_direction_location.as_ref(), 1.0 / ping_width, 0.0);
				crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, ping_render_target.get_color_texture(0));
			}
			blur_pass.draw(gl);

			// 세로. (퐁 → 핑)
			ping_render_target.bind(gl);
			unsafe {
				gl.clear_buffer_f32_slice(glow::COLOR, 0, &ZERO_CLEAR_FLOAT_VALUE);
			}
			let pong_height = pong_render_target.get_height() as f64;
			unsafe {
				gl.uniform_2_f64(blur_direction_location.as_ref(), 0.0, 1.0 / pong_height);
				crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, pong_render_target.get_color_texture(0));
			}
			blur_pass.draw(gl);
		}
	}

	//==============================================================================
	/// 결과 텍스처 반환. (render() 이후)
	///
	/// # 돌려줌
	/// 블러를 마친 텍스처. (핑 판의 컬러, 씬의 절반 크기) destroy 뒤면 None.
	//==============================================================================
	pub fn get_result_texture(&self) -> Option<GlTexture> {
		self.ping_render_target.get_color_texture(0)
	}

	//==============================================================================
	/// 추출 임계값 설정. (씬 밝기 특성에 맞게 조정)
	///
	/// # 인자
	/// - `threshold_start`: 뽑기 시작 밝기. (세 채널 가운데 가장 큰 값, 이보다 어두우면 뽑지 않는다, 기본 0.5)
	/// - `threshold_end`: 다 뽑는 밝기. (이보다 밝으면 그대로, 사이는 smoothstep, 기본 0.95)
	//==============================================================================
	pub fn set_threshold(&mut self, threshold_start: f64, threshold_end: f64) {
		self.threshold_start = threshold_start;
		self.threshold_end = threshold_end;
	}

	//==============================================================================
	/// 블러 반복 횟수 설정.
	///
	/// # 인자
	/// - `iteration_count`: 가로와 세로 블러 한 쌍을 되풀이할 횟수. (기본 2, 0 이면 밝은 영역 뽑기만)
	//==============================================================================
	pub fn set_iteration_count(&mut self, iteration_count: u32) {
		self.iteration_count = iteration_count;
	}

	//==============================================================================
	/// 실수 컬러 설정. (true 면 주고받는 판을 RGBA16F 로 다시 지어 1 을 넘는 밝은 값이 잘리지 않는다, 기본 false 는 RGBA8, 같으면 그대로)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `use_float_color`: true 면 RGBA16F, false 면 RGBA8.
	///
	/// # 돌려줌
	/// 바꿨거나 이미 같으면 Ok. 새 판을 못 지으면 Err(GL 의 오류 글, 앞의 판은 그대로 둔다).
	///
	/// # 예제
	/// HDR 씬에서 1 을 넘는 빛을 잘리지 않게 흐리기
	/// ```rust,no_run
	/// use vanilla::BloomEffect;
	///
	/// fn create_hdr_bloom(gl: &vanilla::GlContext) -> Result<BloomEffect, String> {
	/// 	let mut bloom_effect = BloomEffect::new(gl)?;
	/// 	bloom_effect.set_use_float_color(gl, true)?;
	/// 	bloom_effect.set_threshold(1.0, 1.5);
	/// 	assert!(bloom_effect.get_use_float_color());
	/// 	Ok(bloom_effect)
	/// }
	/// ```
	//==============================================================================
	pub fn set_use_float_color(&mut self, gl: &GlContext, use_float_color: bool) -> Result<(), String> {
		if self.get_use_float_color() == use_float_color {
			return Ok(());
		}
		let width = self.ping_render_target.get_width().max(1);
		let height = self.ping_render_target.get_height().max(1);
		let options = RenderTargetOptions { use_float_color, ..RenderTargetOptions::default() };
		let (ping_render_target, pong_render_target) = create_render_target_pair(gl, width, height, Some(options))?;
		self.ping_render_target.destroy(gl);
		self.pong_render_target.destroy(gl);
		self.ping_render_target = ping_render_target;
		self.pong_render_target = pong_render_target;
		Ok(())
	}

	//==============================================================================
	/// 실수 컬러 사용 여부 반환.
	///
	/// # 돌려줌
	/// 판이 RGBA16F 면 true, RGBA8 이면 false.
	//==============================================================================
	pub fn get_use_float_color(&self) -> bool {
		self.ping_render_target.get_use_float_color()
	}

	//==============================================================================
	/// 블러 반복 횟수 반환.
	///
	/// # 돌려줌
	/// 블러 반복 횟수.
	//==============================================================================
	pub fn get_iteration_count(&self) -> u32 {
		self.iteration_count
	}

	//==============================================================================
	/// 파괴. (GL 리소스 해제)
	///
	/// # 인자
	/// - `gl`: 만들 때 쓴 GL 컨텍스트.
	//==============================================================================
	pub fn destroy(&mut self, gl: &GlContext) {
		self.ping_render_target.destroy(gl);
		self.pong_render_target.destroy(gl);
		self.bright_pass.destroy(gl);
		self.blur_pass.destroy(gl);
		if let Some(wide_bright_pass) = self.wide_bright_pass.take() {
			wide_bright_pass.destroy(gl);
		}
	}

	//==============================================================================
	/// 밝은 영역 추출 패스 반환.
	///
	/// # 돌려줌
	/// 밝은 영역 추출 패스. (유니폼 sceneTexture, thresholdRange)
	//==============================================================================
	pub fn get_bright_pass(&self) -> &FullscreenPass {
		&self.bright_pass
	}

	//==============================================================================
	/// 블러 패스 반환.
	///
	/// # 돌려줌
	/// 9 탭 가우시안 블러 패스. (유니폼 sourceTexture, blurDirection)
	//==============================================================================
	pub fn get_blur_pass(&self) -> &FullscreenPass {
		&self.blur_pass
	}

	//==============================================================================
	/// 핑 렌더 타겟 반환. (최종 결과 보관)
	///
	/// # 돌려줌
	/// 핑 렌더 타겟. (밝은 영역과 세로 블러를 받는 판, 결과 텍스처의 주인)
	//==============================================================================
	pub fn get_ping_render_target(&self) -> &RenderTarget {
		&self.ping_render_target
	}

	//==============================================================================
	/// 퐁 렌더 타겟 반환.
	///
	/// # 돌려줌
	/// 퐁 렌더 타겟. (가로 블러를 받는 판)
	//==============================================================================
	pub fn get_pong_render_target(&self) -> &RenderTarget {
		&self.pong_render_target
	}
}

//==============================================================================
/// 주고받는 렌더 타겟 한 쌍 생성. (깊이 없음)
///
/// # 돌려줌
/// (핑, 퐁). 둘째를 못 지으면 먼저 지은 첫째를 지우고 Err.
//==============================================================================
fn create_render_target_pair(gl: &GlContext, width: i32, height: i32, options: Option<RenderTargetOptions>) -> Result<(RenderTarget, RenderTarget), String> {
	let mut ping_render_target = RenderTarget::new(gl, width, height, false, options)?;
	match RenderTarget::new(gl, width, height, false, options) {
		Ok(pong_render_target) => {
			Ok((ping_render_target, pong_render_target))
		}
		Err(error) => {
			ping_render_target.destroy(gl);
			Err(error)
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::core::imagetexturecache::fake_gl::{self, FakeGlObject};

	//==============================================================================
	/// 지은 GL 객체 수. (텍스처, 프레임버퍼, 프로그램, 버텍스 어레이)
	//==============================================================================
	fn read_live_counts() -> [usize; 4] {
		[fake_gl::get_live_count(FakeGlObject::Texture), fake_gl::get_live_count(FakeGlObject::Framebuffer), fake_gl::get_live_count(FakeGlObject::Program), fake_gl::get_live_count(FakeGlObject::VertexArray)]
	}

	//==============================================================================
	/// 생성이나 실수 컬러 바꾸기가 중간에 실패해도 먼저 지은 GL 객체를 지우고, 바꾸기 실패는 예전 판을 그대로 둔다. (가짜 GL)
	//==============================================================================
	#[test]
	fn failure_deletes_partially_created_objects() {
		let gl = fake_gl::create_context();
		fake_gl::fail_after(FakeGlObject::Shader, 2);
		assert!(BloomEffect::new(GlContext::from_context(&gl)).is_err());
		assert_eq!(read_live_counts(), [0, 0, 0, 0]);

		let gl = fake_gl::create_context();
		fake_gl::fail_after(FakeGlObject::Framebuffer, 1);
		assert!(BloomEffect::new(GlContext::from_context(&gl)).is_err());
		assert_eq!(read_live_counts(), [0, 0, 0, 0]);

		let gl = fake_gl::create_context();
		let mut bloom_effect = BloomEffect::new(GlContext::from_context(&gl)).expect("bloom effect");
		assert_eq!(read_live_counts(), [2, 2, 2, 2]);
		fake_gl::fail_after(FakeGlObject::Framebuffer, 1);
		assert!(bloom_effect.set_use_float_color(GlContext::from_context(&gl), true).is_err());
		assert_eq!(read_live_counts(), [2, 2, 2, 2]);
		assert!(!bloom_effect.get_use_float_color());
		fake_gl::fail_after(FakeGlObject::Framebuffer, 2);
		bloom_effect.set_use_float_color(GlContext::from_context(&gl), true).expect("float color");
		assert!(bloom_effect.get_use_float_color());
		assert_eq!(read_live_counts(), [2, 2, 2, 2]);
		bloom_effect.destroy(GlContext::from_context(&gl));
		assert_eq!(read_live_counts(), [0, 0, 0, 0]);
	}

	//==============================================================================
	/// 판을 덮어쓰는 패스 앞에서 판을 비우고(clear_buffer) 버리지(invalidate_framebuffer) 않는다. (원본 render 와 같게, 가짜 GL)
	//==============================================================================
	#[test]
	fn render_clears_overwritten_targets_without_invalidating() {
		let gl = fake_gl::create_context();
		let mut bloom_effect = BloomEffect::new(GlContext::from_context(&gl)).expect("bloom effect");
		bloom_effect.resize(GlContext::from_context(&gl), 64, 32).expect("resize");
		fake_gl::take_cleared_float_buffer_list();
		bloom_effect.render(GlContext::from_context(&gl), None);
		let cleared_list = fake_gl::take_cleared_float_buffer_list();
		assert_eq!(cleared_list.len(), 1 + 2 * bloom_effect.iteration_count as usize);
		assert!(cleared_list.iter().all(|cleared| *cleared == (glow::COLOR, 0, [0.0; 4])));
		assert!(fake_gl::take_invalidated_attachment_list().is_empty());
		bloom_effect.destroy(GlContext::from_context(&gl));
	}

	//==============================================================================
	/// 시작 해상도 배율. (판 크기는 씬 x 배율의 내림, 반보다 작으면 넓은 추출 패스를 짓고 지울 때 같이 지운다, 셰이더는 원본과 글자까지 같다(끝 줄바꿈 빼고), 가짜 GL)
	//==============================================================================
	#[test]
	fn resolution_scale_resizes_targets_and_builds_wide_bright_pass() {
		let gl = fake_gl::create_context();
		let mut bloom_effect = BloomEffect::new(GlContext::from_context(&gl)).expect("bloom effect");
		bloom_effect.resize(GlContext::from_context(&gl), 64, 32).expect("resize");
		assert_eq!((bloom_effect.get_ping_render_target().get_width(), bloom_effect.get_ping_render_target().get_height()), (32, 16));
		assert_eq!(read_live_counts(), [2, 2, 2, 2]);
		bloom_effect.set_resolution_scale(GlContext::from_context(&gl), 0.1).expect("quarter");
		assert_eq!(bloom_effect.get_resolution_scale(), 0.25);
		assert_eq!((bloom_effect.get_ping_render_target().get_width(), bloom_effect.get_ping_render_target().get_height()), (16, 8));
		assert_eq!(read_live_counts(), [2, 2, 3, 3]);
		bloom_effect.set_resolution_scale(GlContext::from_context(&gl), f64::NAN).expect("not a number");
		assert_eq!(bloom_effect.get_resolution_scale(), 0.25);
		bloom_effect.set_resolution_scale(GlContext::from_context(&gl), 0.5).expect("half");
		assert_eq!((bloom_effect.get_ping_render_target().get_width(), bloom_effect.get_ping_render_target().get_height()), (32, 16));
		bloom_effect.destroy(GlContext::from_context(&gl));
		assert_eq!(read_live_counts(), [0, 0, 0, 0]);
		let original_path = std::env::var("VANILLA_JS_PATH").unwrap_or_else(|_| format!("{}/../vanilla.js", env!("CARGO_MANIFEST_DIR")));
		let Ok(original_source) = std::fs::read_to_string(format!("{}/src/graphics3d/bloomeffect.js", original_path)) else {
			println!("(원본 저장소가 없어 셰이더 글자 견주기는 건너뜀)");
			return;
		};
		let start = original_source.find("const WIDE_BRIGHTPASS_FRAGMENTSHADER_SOURCE = `").expect("원본 넓은 추출") + "const WIDE_BRIGHTPASS_FRAGMENTSHADER_SOURCE = `".len();
		let end = start + original_source[start..].find("`;").expect("원본 넓은 추출 끝");
		assert_eq!(WIDE_BRIGHTPASS_FRAGMENTSHADER_SOURCE, original_source[start..end].trim_end(), "넓은 추출 셰이더가 원본과 다름");
	}
}
