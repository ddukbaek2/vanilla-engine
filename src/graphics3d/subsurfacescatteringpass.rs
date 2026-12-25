//==============================================================================
//! 표면 아래 흐림 패스. (원본 graphics3d/subsurfacescatteringpass.js, 피부가 받은 확산 조도만 화면에서 흐려 씬 판에 더한다, PostProcessStack 이 쥔다)
//! - 씬 판에는 피부의 몸(조도 x 바탕색 + 반사)이 이미 그려져 있다. 그 피부를 셰이더의 Subsurface 패스로 한 번 더 그려 확산 조도(rgb)와 흐림의 몫(a), 바탕색을 판 둘에 받고, 조도를 깊이를 보며 흐린 뒤 차이만 씬에 더한다.
//!   씬 판이 판 하나 그대로라 피부가 아닌 재질의 프로그램과 멀티샘플은 건드리지 않는다. (유니티 HDRP 는 몸이 SSS 버퍼에 같이 쓰고, 여기는 켠 프레임에 피부만 한 번 더 그린다)
//! - 깊이는 씬 판의 것을 옮겨 받는다. (blitFramebuffer) 그래서 앞을 가린 머리카락이나 옷 뒤의 살갗은 흐림에 들지 않는다. 멀티샘플이면 풀린 깊이라 살갗을 아주 조금 앞으로 당겨 그린다.
//! - 흐리기는 SubsurfaceScatteringEffect 를 그대로 쓴다. (분리형 커널 17 표본 두 번)
//! - 원근 보기만 한다. 직교 보기와 실수 색이 아닌 씬 판에서는 아무것도 하지 않는다.
//==============================================================================
use crate::base::matrix4::Matrix4;
use crate::core::fullscreenpass::FullscreenPass;
use crate::core::glcontext::GlContext;
use crate::core::graphic::GlTexture;
use crate::graphics3d::rendertarget::RenderTarget;
use crate::graphics3d::subsurfacescatteringeffect::SubsurfaceScatteringEffect;
use crate::graphics3d::GlFramebuffer;

//==============================================================================
// 전역 상수 목록.
//==============================================================================
const CLEAR_VALUE: [f32; 4] = [0.0; 4];

/// 표면 아래 흐림 설정의 처음 값. (확산 프로필은 사람 피부, SubsurfaceScatteringEffect 와 같은 값)
const DEFAULT_SCATTER_WIDTH: f64 = 0.012;
const DEFAULT_FALLOFF_COLOR: [f64; 3] = [1.0, 0.37, 0.3];
const DEFAULT_STRENGTH_COLOR: [f64; 3] = [0.48, 0.41, 0.28];

/// 흐린 조도와 흐리기 앞의 조도의 차이를 씬에 더하는 셰이더. (몸이 이미 조도 x 바탕색 + 반사를 그렸으니 차이만 더하면 조도만 흐린 것이 된다, 반사는 또렷하게 남는다)
const COMPOSE_FRAGMENTSHADER_SOURCE: &str = "#version 300 es
precision highp float;
uniform highp sampler2D scatteredTexture;
uniform highp sampler2D irradianceTexture;
uniform highp sampler2D albedoTexture;
out vec4 outputColor;
void main() {
	ivec2 texel = ivec2(gl_FragCoord.xy);
	vec4 irradiance = texelFetch(irradianceTexture, texel, 0);
	if (irradiance.a < 0.001) {
		discard;
	}
	outputColor = vec4((texelFetch(scatteredTexture, texel, 0).rgb - irradiance.rgb) * texelFetch(albedoTexture, texel, 0).rgb, 0.0);
}
";

//==============================================================================
/// 표면 아래 흐림 설정. (원본 setSubsurfaceScattering, getSubsurfaceScattering 의 { isEnabled, scatterWidth, falloffColor, strengthColor })
/// - 수가 아닌 칸(NaN 이나 무한)은 기본값이고, 폭은 0 부터다.
///
/// # 예제
/// 기본값 읽기
/// ```rust
/// use vanilla::SubsurfaceScatteringSettings;
///
/// let subsurface_scattering = SubsurfaceScatteringSettings::default();
/// assert!(!subsurface_scattering.is_enabled);
/// assert_eq!(subsurface_scattering.scatter_width, 0.012);
/// assert_eq!(subsurface_scattering.falloff_color, [1.0, 0.37, 0.3]);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SubsurfaceScatteringSettings {
	/// 켰는지. (기본 false)
	pub is_enabled: bool,
	/// 번지는 폭. (월드 길이, 기본 0.012 는 단위가 미터인 사람 얼굴)
	pub scatter_width: f64,
	/// 채널마다의 폴오프. ([r, g, b], 클수록 그 채널이 멀리 번진다, 기본 [1, 0.37, 0.3])
	pub falloff_color: [f64; 3],
	/// 채널마다의 산란 강도. ([r, g, b], 0 이면 번지지 않는다, 기본 [0.48, 0.41, 0.28])
	pub strength_color: [f64; 3],
}

impl Default for SubsurfaceScatteringSettings {
	//==============================================================================
	/// 기본 설정. (꺼짐, 폭 0.012, 사람 피부의 확산 프로필)
	//==============================================================================
	fn default() -> SubsurfaceScatteringSettings {
		SubsurfaceScatteringSettings { is_enabled: false, scatter_width: DEFAULT_SCATTER_WIDTH, falloff_color: DEFAULT_FALLOFF_COLOR, strength_color: DEFAULT_STRENGTH_COLOR }
	}
}

//==============================================================================
/// 표면 아래 흐림 설정 맞추기. (원본 readSubsurfaceScatteringSettings, 수가 아닌 칸은 처음 값)
//==============================================================================
pub(crate) fn read_subsurface_scattering_settings(settings: &SubsurfaceScatteringSettings) -> SubsurfaceScatteringSettings {
	let read_color = |color: [f64; 3], default_color: [f64; 3]| if color.iter().all(|value| value.is_finite()) { color } else { default_color };
	SubsurfaceScatteringSettings {
		is_enabled: settings.is_enabled,
		scatter_width: if settings.scatter_width.is_finite() { settings.scatter_width.max(0.0) } else { DEFAULT_SCATTER_WIDTH },
		falloff_color: read_color(settings.falloff_color, DEFAULT_FALLOFF_COLOR),
		strength_color: read_color(settings.strength_color, DEFAULT_STRENGTH_COLOR),
	}
}

//==============================================================================
/// 조도와 바탕색과 깊이의 판. (원본 #target)
//==============================================================================
#[derive(Default)]
struct ScatteringTarget {
	framebuffer: Option<GlFramebuffer>,
	irradiance_texture: Option<GlTexture>,
	albedo_texture: Option<GlTexture>,
	depth_texture: Option<GlTexture>,
	width: i32,
	height: i32,
	depth_format: u32,
	is_complete: bool,
}

//==============================================================================
/// begin 이 적은 상태. (원본 #savedState)
//==============================================================================
struct SavedState {
	framebuffer: Option<GlFramebuffer>,
	viewport: [i32; 4],
	is_scissor_test_enabled: bool,
}

//==============================================================================
/// 표면 아래 흐림 패스. (머리말 참고)
//==============================================================================
#[derive(Default)]
pub(crate) struct SubsurfaceScatteringPass {
	/// 흐리기와 더하기. (처음 쓸 때 짓는다)
	passes: Option<(SubsurfaceScatteringEffect, FullscreenPass)>,
	/// 짓지 못한 것을 알렸는지.
	is_failure_reported: bool,
	target: Option<ScatteringTarget>,
	/// 커널을 지은 확산 프로필. (같으면 다시 셈하지 않는다)
	profile: Option<([f64; 3], [f64; 3])>,
	saved_state: Option<SavedState>,
}

impl SubsurfaceScatteringPass {
	//==============================================================================
	/// 흐리기와 더하기의 셰이더 짓기. (원본 readPasses, 처음 부를 때, 미리 짓기도 부른다, 짓지 못하면 한 번 알리고 false)
	//==============================================================================
	pub(crate) fn ensure_passes(&mut self, gl: &GlContext) -> bool {
		if self.passes.is_none() && !self.is_failure_reported {
			let passes = SubsurfaceScatteringEffect::new(gl).and_then(|scattering_effect| Ok((scattering_effect, FullscreenPass::new(gl, COMPOSE_FRAGMENTSHADER_SOURCE)?)));
			match passes {
				Ok(passes) => {
					self.passes = Some(passes);
				}
				Err(error) => {
					self.is_failure_reported = true;
					eprintln!("[PostProcessStack] 표면 아래 흐림을 짓지 못해 그리지 않는다. {}", error);
				}
			}
			// 효과가 지은 판의 텍스처를 묶어 두지 않는다. (크기를 바꿀 때 지워지는데, 렌더러가 프레임 앞의 묶음으로 적어 두었다가 되돌리면 GL 오류가 난다)
			unsafe {
				crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, None);
			}
		}
		self.passes.is_some()
	}

	//==============================================================================
	/// 셰이더를 지었는지. (원본 isBuilt)
	//==============================================================================
	pub(crate) fn is_built(&self) -> bool {
		self.passes.is_some()
	}

	//==============================================================================
	/// 판의 텍스처 하나 짓기. (크기만 잡는다, 가장자리에서 멈춘다)
	//==============================================================================
	unsafe fn create_texture(gl: &GlContext, width: i32, height: i32, internal_format: u32, format: u32, component_type: u32) -> Result<GlTexture, String> {
		let texture = crate::core::glstatecache::create_texture(gl)?;
		crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(texture));
		gl.tex_image_2d(glow::TEXTURE_2D, 0, internal_format as i32, width, height, 0, format, component_type, glow::PixelUnpackData::Slice(None));
		let filter = if format == glow::RGBA { glow::LINEAR } else { glow::NEAREST };
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, filter as i32);
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, filter as i32);
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
		Ok(texture)
	}

	//==============================================================================
	/// 판의 텍스처와 프레임버퍼 짓기. (짓는 대로 target 에 담아 중간에 실패해도 지울 수 있다)
	//==============================================================================
	unsafe fn build_target(gl: &GlContext, target: &mut ScatteringTarget) -> Result<(), String> {
		let (width, height, depth_format) = (target.width, target.height, target.depth_format);
		crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
		target.irradiance_texture = Some(SubsurfaceScatteringPass::create_texture(gl, width, height, glow::RGBA16F, glow::RGBA, glow::HALF_FLOAT)?);
		target.albedo_texture = Some(SubsurfaceScatteringPass::create_texture(gl, width, height, glow::RGBA16F, glow::RGBA, glow::HALF_FLOAT)?);
		let (depth_component_format, depth_component_type, depth_attachment) = match depth_format {
			glow::DEPTH24_STENCIL8 => (glow::DEPTH_STENCIL, glow::UNSIGNED_INT_24_8, glow::DEPTH_STENCIL_ATTACHMENT),
			glow::DEPTH_COMPONENT16 => (glow::DEPTH_COMPONENT, glow::UNSIGNED_SHORT, glow::DEPTH_ATTACHMENT),
			_ => (glow::DEPTH_COMPONENT, glow::UNSIGNED_INT, glow::DEPTH_ATTACHMENT),
		};
		target.depth_texture = Some(SubsurfaceScatteringPass::create_texture(gl, width, height, depth_format, depth_component_format, depth_component_type)?);
		target.framebuffer = Some(crate::core::glstatecache::create_framebuffer(gl)?);
		crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, target.framebuffer);
		gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, target.irradiance_texture, 0);
		gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT1, glow::TEXTURE_2D, target.albedo_texture, 0);
		gl.framebuffer_texture_2d(glow::FRAMEBUFFER, depth_attachment, glow::TEXTURE_2D, target.depth_texture, 0);
		gl.draw_buffers(&[glow::COLOR_ATTACHMENT0, glow::COLOR_ATTACHMENT1]);
		target.is_complete = gl.check_framebuffer_status(glow::FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE;
		Ok(())
	}

	//==============================================================================
	/// 판 짓기. (원본 prepareTarget, 씬 판과 같은 크기, 깊이는 blitFramebuffer 가 받게 씬 판과 같은 형식의 텍스처, 완성되지 않는 형식이면 false)
	//==============================================================================
	fn prepare_target(&mut self, gl: &GlContext, scene_render_target: &RenderTarget) -> bool {
		let width = scene_render_target.get_width();
		let height = scene_render_target.get_height();
		let depth_format = if scene_render_target.get_use_depth_texture() && !scene_render_target.get_use_stencil() { glow::DEPTH_COMPONENT24 } else { scene_render_target.get_depth_internal_format() };
		if let Some(target) = self.target.as_ref().filter(|target| target.width == width && target.height == height && target.depth_format == depth_format) {
			return target.is_complete;
		}
		self.delete_target(gl);
		let mut target = ScatteringTarget { width, height, depth_format, ..ScatteringTarget::default() };
		unsafe {
			if let Err(error) = SubsurfaceScatteringPass::build_target(gl, &mut target) {
				eprintln!("[PostProcessStack] 표면 아래 흐림의 판을 짓지 못했다. {}", error);
			}
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, None);
		}
		let is_complete = target.is_complete;
		self.target = Some(target);
		is_complete
	}

	//==============================================================================
	/// 피부를 그릴 판 열기. (원본 begin, 씬의 깊이를 옮겨 받고 비운다, 뒤이어 피부를 Subsurface 패스로 그리고 end 를 부른다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `scene_render_target`: 불투명한 것을 다 그린 씬 판. (지금 묶인 것)
	///
	/// # 돌려줌
	/// 열었으면 true. (셰이더나 판을 짓지 못하면 묶음을 되돌리고 false)
	//==============================================================================
	pub(crate) fn begin(&mut self, gl: &GlContext, scene_render_target: &RenderTarget) -> bool {
		let mut saved_state = SavedState { framebuffer: crate::graphics3d::read_framebuffer_binding(gl), viewport: [0; 4], is_scissor_test_enabled: unsafe { crate::core::glstatecache::is_enabled(gl, glow::SCISSOR_TEST) } };
		unsafe {
			crate::core::glstatecache::get_parameter_i32_slice(gl, glow::VIEWPORT, &mut saved_state.viewport);
		}
		let is_prepared = self.ensure_passes(gl) && self.prepare_target(gl, scene_render_target);
		let Some(target) = self.target.as_ref().filter(|_| is_prepared) else {
			unsafe {
				crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, saved_state.framebuffer);
				crate::core::glstatecache::viewport(gl, saved_state.viewport[0], saved_state.viewport[1], saved_state.viewport[2], saved_state.viewport[3]);
			}
			return false;
		};
		unsafe {
			crate::core::glstatecache::viewport(gl, saved_state.viewport[0], saved_state.viewport[1], saved_state.viewport[2], saved_state.viewport[3]);
			crate::core::glstatecache::disable(gl, glow::SCISSOR_TEST);
			crate::core::glstatecache::bind_framebuffer(gl, glow::READ_FRAMEBUFFER, scene_render_target.get_framebuffer());
			crate::core::glstatecache::bind_framebuffer(gl, glow::DRAW_FRAMEBUFFER, target.framebuffer);
			let depth_bits = glow::DEPTH_BUFFER_BIT | if scene_render_target.get_use_stencil() { glow::STENCIL_BUFFER_BIT } else { 0 };
			gl.blit_framebuffer(0, 0, target.width, target.height, 0, 0, target.width, target.height, depth_bits, glow::NEAREST);
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, target.framebuffer);
			gl.clear_buffer_f32_slice(glow::COLOR, 0, &CLEAR_VALUE);
			gl.clear_buffer_f32_slice(glow::COLOR, 1, &CLEAR_VALUE);
			if saved_state.is_scissor_test_enabled {
				crate::core::glstatecache::enable(gl, glow::SCISSOR_TEST);
			}
			if scene_render_target.get_sample_count() > 1 {
				crate::core::glstatecache::enable(gl, glow::POLYGON_OFFSET_FILL);
				gl.polygon_offset(-1.0, -2.0);
			}
		}
		self.saved_state = Some(saved_state);
		true
	}

	//==============================================================================
	/// 흐려서 씬에 더하기. (원본 end, begin 뒤 피부를 다 그린 다음, 묶음과 뷰포트와 가위는 begin 앞으로 돌리고 그리기 상태는 부르는 쪽이 다시 건다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `projection_matrix`: 씬을 그린 원근 투영 행렬.
	/// - `projected_height`: 그 투영이 덮는 높이. (씬 판의 픽셀, 화면 사각형이 있으면 그 높이)
	/// - `settings`: read_subsurface_scattering_settings 의 결과.
	//==============================================================================
	pub(crate) fn end(&mut self, gl: &GlContext, projection_matrix: &Matrix4, projected_height: f64, settings: &SubsurfaceScatteringSettings) {
		let (Some(saved_state), Some(target), Some((scattering_effect, compose_pass))) = (self.saved_state.take(), self.target.as_ref(), self.passes.as_mut()) else {
			return;
		};
		unsafe {
			crate::core::glstatecache::disable(gl, glow::POLYGON_OFFSET_FILL);
			gl.polygon_offset(0.0, 0.0);
			crate::core::glstatecache::disable(gl, glow::SCISSOR_TEST);
			crate::core::glstatecache::disable(gl, glow::CULL_FACE);
			crate::core::glstatecache::depth_mask(gl, false);
		}

		// 1. 흐리기. (커널의 폭은 씬 판의 높이를 기준으로 셈하니, 투영이 판의 한 부분만 덮으면 시야각을 판 전체의 것으로 넓힌다)
		let resized = scattering_effect.resize(gl, target.width, target.height);
		scattering_effect.set_scatter_width(settings.scatter_width);
		let profile = (settings.falloff_color, settings.strength_color);
		if self.profile != Some(profile) {
			self.profile = Some(profile);
			scattering_effect.set_profile(settings.falloff_color, settings.strength_color);
		}
		let elements = projection_matrix.get_elements().map(f64::from);
		let field_of_view = 2.0 * (f64::from(target.height) / (elements[5].abs().max(1e-6) * projected_height.max(1.0))).atan();
		let near_distance = elements[14] / (elements[10] - 1.0);
		let far_distance = elements[14] / (elements[10] + 1.0);
		if resized.is_ok() {
			scattering_effect.render(gl, target.irradiance_texture, target.depth_texture, field_of_view, f64::from(target.width) / f64::from(target.height), near_distance, far_distance);
		}

		// 2. 차이를 씬에 더하기.
		unsafe {
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, saved_state.framebuffer);
			crate::core::glstatecache::viewport(gl, 0, 0, target.width, target.height);
			if saved_state.is_scissor_test_enabled {
				crate::core::glstatecache::enable(gl, glow::SCISSOR_TEST);
			}
			crate::core::glstatecache::enable(gl, glow::BLEND);
			crate::core::glstatecache::blend_func_separate(gl, glow::ONE, glow::ONE, glow::ZERO, glow::ONE);
			let texture_list = [("scatteredTexture", scattering_effect.get_result_texture()), ("irradianceTexture", target.irradiance_texture), ("albedoTexture", target.albedo_texture)];
			compose_pass.use_program(gl);
			for (unit, (uniform_name, texture)) in texture_list.into_iter().enumerate() {
				gl.uniform_1_i32(compose_pass.get_uniform_location(gl, uniform_name).as_ref(), unit as i32);
				crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + unit as u32);
				crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, texture);
			}
			if resized.is_ok() {
				compose_pass.draw(gl);
			}
			for unit in 0..texture_list.len() as u32 {
				crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + unit);
				crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, None);
			}
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
			crate::core::glstatecache::bind_vertex_array(gl, None);
			crate::core::glstatecache::viewport(gl, saved_state.viewport[0], saved_state.viewport[1], saved_state.viewport[2], saved_state.viewport[3]);
		}
	}

	//==============================================================================
	/// 판 지우기. (원본 deleteTarget)
	//==============================================================================
	fn delete_target(&mut self, gl: &GlContext) {
		let Some(target) = self.target.take() else {
			return;
		};
		unsafe {
			if let Some(framebuffer) = target.framebuffer {
				crate::core::glstatecache::delete_framebuffer(gl, framebuffer);
			}
			for texture in [target.irradiance_texture, target.albedo_texture, target.depth_texture].into_iter().flatten() {
				crate::core::glstatecache::delete_texture(gl, texture);
			}
		}
	}

	//==============================================================================
	/// 지우기.
	//==============================================================================
	pub(crate) fn destroy(&mut self, gl: &GlContext) {
		self.delete_target(gl);
		if let Some((mut scattering_effect, compose_pass)) = self.passes.take() {
			scattering_effect.destroy(gl);
			compose_pass.destroy(gl);
			self.profile = None;
		}
	}
}
