//==============================================================================
//! 렌더 배율 상한과 캔버스 비 상한의 네이티브 출력. (ViewManager.set_max_render_pixel_ratio, EngineConfiguration.max_canvas_aspect_ratio)
//! - GL 기본 프레임버퍼는 창의 물리 픽셀 크기로 정해져 줄일 수 없다. 그래서 엔진은 기본 프레임버퍼의 왼쪽 아래에 줄인 렌더 크기로 그리고,
//!   프레임 끝에 그 영역을 텍스처로 떠서 창 전체에 늘여 그린다. (웹은 캔버스 드로잉 버퍼를 줄이고 브라우저가 CSS 크기로 늘인다)
//! - 기본 프레임버퍼에 그대로 그리므로 화면 효과와 3D 패스가 기본 프레임버퍼로 되돌아가도 그대로 맞다.
//! - 캔버스 비 상한이 걸리면 창을 검게 비우고 가운데의 캔버스 자리에 그린다. (웹은 캔버스를 줄여 페이지 가운데에 둔다)
//! - 늘이기는 선형 거르기다. (브라우저가 캔버스를 늘이는 기본과 같다)
//==============================================================================
use crate::core::glcontext::GlContext;
use crate::core::fullscreenpass::FullscreenPass;
use crate::core::graphic::GlUniformLocation;
use crate::core::reachableprogram::ReachablePrograms;
use crate::platform::nativeframe::canvascopy::CanvasCopy;

/// 렌더 영역을 늘여 그리는 셰이더.
const RENDER_SCALE_FRAGMENTSHADER_SOURCE: &str = "#version 300 es
precision mediump float;
in vec2 fragmentCoordinate;
in vec2 fragmentTextureCoordinate;
uniform sampler2D sourceTexture;
out vec4 outputColor;
void main() {
	outputColor = texture(sourceTexture, fragmentTextureCoordinate);
}
";

//==============================================================================
/// 렌더 영역 늘이개.
//==============================================================================
pub(crate) struct RenderScaler {
	fullscreen_pass: FullscreenPass,
	/// 떠 온 렌더 영역. (늘여 읽으므로 선형으로 거른다)
	source_copy: CanvasCopy,
	source_texture_location: Option<GlUniformLocation>,
}

impl RenderScaler {
	//==============================================================================
	/// 처음 늘일 때 짓는 프로그램을 셰이더 적기에 알리기. (창의 크기나 비, 렌더 배율이 바뀌면 어느 게임에서나 늘인다, NativeFrame 을 지을 때 부른다)
	//==============================================================================
	pub(crate) fn note_reachable_programs(programs: &ReachablePrograms) {
		programs.add_fullscreen("RenderScaler", RENDER_SCALE_FRAGMENTSHADER_SOURCE);
	}

	//==============================================================================
	/// 생성. (셰이더, 텍스처는 처음 늘일 때 짓는다)
	//==============================================================================
	pub(crate) fn new(gl: &GlContext) -> Result<RenderScaler, String> {
		let fullscreen_pass = FullscreenPass::new(gl, RENDER_SCALE_FRAGMENTSHADER_SOURCE)?;
		let source_texture_location = fullscreen_pass.get_uniform_location(gl, "sourceTexture");
		Ok(RenderScaler {
			fullscreen_pass,
			source_copy: CanvasCopy::new(true),
			source_texture_location,
		})
	}

	//==============================================================================
	/// 왼쪽 아래 렌더 영역(render_width x render_height)을 창의 캔버스 자리(destination_rect, GL 픽셀 [x, y, 가로, 세로], 왼쪽 아래 원점)로 늘여 그리기.
	/// - 캔버스 자리가 창보다 작으면 나머지는 검게 비운다.
	/// - 건드린 GL 상태(뷰포트, 블렌드, 스텐실, 시저, 깊이)는 되돌린다. 프로그램과 텍스처는 Graphic 이 다음 프레임 첫머리에 다시 건다.
	/// - 떠 올 텍스처를 짓지 못하면 알리고 늘이지 않는다.
	//==============================================================================
	pub(crate) fn present(&mut self, gl: &GlContext, render_width: i32, render_height: i32, destination_rect: [i32; 4], window_width: i32, window_height: i32) {
		unsafe {
			let is_blend_enabled = crate::core::glstatecache::is_enabled(gl, glow::BLEND);
			let is_stencil_test_enabled = crate::core::glstatecache::is_enabled(gl, glow::STENCIL_TEST);
			let is_scissor_test_enabled = crate::core::glstatecache::is_enabled(gl, glow::SCISSOR_TEST);
			let is_depth_test_enabled = crate::core::glstatecache::is_enabled(gl, glow::DEPTH_TEST);
			crate::core::glstatecache::bind_exact_framebuffer(gl, glow::FRAMEBUFFER, None);
			if let Err(error) = self.source_copy.capture(gl, [render_width, render_height]) {
				eprintln!("Engine: 렌더 영역을 떠 오지 못함: {}", error);
				return;
			}
			crate::core::glstatecache::disable(gl, glow::BLEND);
			crate::core::glstatecache::disable(gl, glow::STENCIL_TEST);
			crate::core::glstatecache::disable(gl, glow::SCISSOR_TEST);
			crate::core::glstatecache::disable(gl, glow::DEPTH_TEST);
			let is_letterboxed = destination_rect != [0, 0, window_width, window_height];
			if is_letterboxed {
				crate::core::glstatecache::viewport(gl, 0, 0, window_width, window_height);
				crate::core::glstatecache::clear_color(gl, 0.0, 0.0, 0.0, 1.0);
				gl.clear(glow::COLOR_BUFFER_BIT);
			}
			crate::core::glstatecache::viewport(gl, destination_rect[0], destination_rect[1], destination_rect[2], destination_rect[3]);
			self.fullscreen_pass.use_program(gl);
			gl.uniform_1_i32(self.source_texture_location.as_ref(), 0);
			self.fullscreen_pass.draw(gl);
			crate::core::glstatecache::viewport(gl, 0, 0, render_width, render_height);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, None);
			gl.set_device_vertex_input(None);
			if is_blend_enabled {
				crate::core::glstatecache::enable(gl, glow::BLEND);
			}
			if is_stencil_test_enabled {
				crate::core::glstatecache::enable(gl, glow::STENCIL_TEST);
			}
			if is_scissor_test_enabled {
				crate::core::glstatecache::enable(gl, glow::SCISSOR_TEST);
			}
			if is_depth_test_enabled {
				crate::core::glstatecache::enable(gl, glow::DEPTH_TEST);
			}
		}
	}
}
