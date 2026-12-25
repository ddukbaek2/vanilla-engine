//==============================================================================
//! 렌더 타겟. (원본 graphics3d/rendertarget.js)
//! - 오프스크린 프레임버퍼 + 컬러 텍스처 [+ 깊이 렌더버퍼 / 깊이 텍스처]. 포스트 프로세싱 체인의 기본 단위다.
//! - 옵션으로 다중 컬러 어태치먼트(MRT) / 반정밀 실수 컬러(HDR) / 깊이 텍스처 / 멀티샘플 / 깊이 비트를 켤 수 있다.
//!   원본 옵션 객체 { colorAttachmentCount, useFloatColor, useDepthTexture, sampleCount, depthBits, useStencil } 는 RenderTargetOptions 로 옮겼다.
//! - sample_count 가 2 이상이면 멀티샘플(MSAA) 렌더버퍼에 그리고 resolve() 가 컬러 텍스처(와 깊이 텍스처)로 푼다.
//!   색과 깊이 포맷이 모두 받는 수 가운데 청한 수보다 크거나 같은 가장 작은 수로 짓고, 그런 수가 없으면 가장 큰 받는 수로 짓는다. (GL 이 정하는 규칙과 같다, 4 만 받는 기기에서 2 를 청하면 4)
//!   받는 수가 없거나 프레임버퍼가 완성되지 않으면 멀티샘플 없이 짓는다. (get_sample_count)
//!   데스크탑 GL 에 포맷마다 받는 표본 수를 묻는 함수(glGetInternalformativ, GL 4.2 나 GL_ARB_internalformat_query)가 없으면 MAX_SAMPLES 까지의 2 의 거듭제곱을 받는 것으로 보고, 지은 뒤 실제 수를 읽는다. (3.3 은 정수가 아닌 색 포맷이면 MAX_SAMPLES 까지 받는다)
//!   멀티샘플이면 get_framebuffer 는 그리는 멀티샘플 프레임버퍼, get_resolve_framebuffer 는 텍스처가 붙은 프레임버퍼다. 텍스처를 읽기 전에 resolve() 를 부른다.
//! - depth_bits 는 깊이 렌더버퍼의 비트 수(16 이나 24)다. 깊이 텍스처는 늘 24 비트다. 멀티샘플이면서 깊이 텍스처를 쓰면 멀티샘플 깊이도 24 비트로 지어 그대로 푼다.
//! - use_stencil 은 스텐실 8 비트다. (그리기 꼴이나 재질의 StencilState 를 이 판에 그릴 때 켠다) 켜면 깊이와 스텐실을 한 포맷(DEPTH24_STENCIL8)으로 지어 depth_bits 와 상관없이 깊이가 24 비트가 되고, 깊이를 붙이지 않은 판(use_depth false)에는 붙지 않는다.
//!   깊이 텍스처를 같이 켜도 셰이더는 깊이만 읽는다. resolve 는 깊이 텍스처로 풀 때 스텐실도 같이 푼다. render 는 스텐실도 0 으로 비운다. 직접 bind 해 그리면 STENCIL_BUFFER_BIT 도 같이 비운다.
//!   2D 스텐실 자르기 안에서 직접 bind 하면 자르기의 스텐실 시험이 이 판에 걸리니, 그런 자리에서는 render 로 그린다.
//! - 원본은 RGBA16F 를 그리려고 EXT_color_buffer_float 를 켠다. 데스크탑 GL 3.3 은 기본으로 되고, 웹은 glow 가 컨텍스트를
//!   만들 때 켜 둔다.
//! - GL 객체를 못 만들면 원본은 그대로 진행하지만, 러스트 판은 오류(Result)로 돌려준다.
//! - GL 객체를 지을 때마다 프로그램 안에서 겹치지 않는 번호(get_resource_serial)를 받는다. GL 이름은 지운 뒤 다시 나올 수 있어, 붙인 것을 견주는 쪽이 이 번호를 함께 본다. (원본은 객체 참조로 견준다)
//! - 푼 뒤 버리기: set_multisample_discarded_after_resolve(true) 면 resolve 가 블릿 뒤 푼 색(과 깊이 텍스처로 풀었으면 깊이)을 invalidate_framebuffer 로 버린다. (기본 꺼짐)
//!   데스크탑 GL 은 4.3 이나 GL_ARB_invalidate_subdata 가 있을 때만 버리고 없으면 그냥 둔다. (맥 GL 4.1 은 없다, 버리지 않아도 결과는 같다)
//! - 2D 의 그림으로 쓰기: get_color_image 가 색 텍스처를 복사하지 않는 살아 있는 그림(Image)으로 준다. Sprite, UIImageView, Graphic 의 그림 그리기가 받는다. (Image 머리말의 렌더 타깃 그림)
//!   render 가 2D 그리기 사이에서 이 타깃에 한 번 그리고 푼다. 매 프레임 부르지 않으면 마지막에 그린 것이 그대로 남는다. (유니티 Camera.Render, 언리얼 SceneCapture 의 CaptureScene 자리)
//! - 굽기: read_image 가 지금 픽셀을 보통 2D 그림으로 굽고, bake_image 는 타깃을 짓고 한 번 그려 굽고 지우는 것까지 한 번에 한다. (유니티 Texture2D.ReadPixels 자리)
//!   픽셀을 읽는 동안 GPU 를 기다리므로 씬을 불러올 때 부른다.
//! - 원본과 다른 점: GL 객체와 크기를 RefCell 안에 둔다. 툰 후처리가 &self 로 그리는 중(begin)에 품질 단계를 따라 표본 수를 바꿔 같은 판을 다시 지어야 해서다. (rebuild_with_sample_count, crate 안)
//!   공개 함수의 꼴과 돌려주는 값(모두 복사한 값)은 그대로이고, 빌림은 함수 안에서만 잡았다 놓는다.
//==============================================================================
use crate::core::glcontext::GlContext;
use crate::core::graphic::{GlTexture, Graphic};
use crate::core::image::Image;
use crate::core::samplecount::{choose_sample_count, read_supported_sample_count_list};
use crate::graphics3d::{read_framebuffer_binding, GlFramebuffer, GlRenderbuffer};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

/// 다음에 줄 GL 객체 지은 번호. (렌더 타겟이 GL 객체를 지을 때마다 하나씩, 0 은 짓지 않은 것)
static NEXT_RESOURCE_SERIAL: AtomicU64 = AtomicU64::new(1);

//==============================================================================
/// 렌더 타겟 옵션. (원본 options 객체, 기본값은 컬러 1장 / RGBA8 / 깊이 렌더버퍼 16 비트 / 멀티샘플 없음)
///
/// # 예제
/// 기본값과 MRT 4장, HDR, 깊이 텍스처 옵션
/// ```rust
/// use vanilla::RenderTargetOptions;
///
/// let default_options = RenderTargetOptions::default();
/// assert_eq!(default_options.color_attachment_count, 1);
/// assert!(!default_options.use_float_color);
/// assert_eq!(default_options.sample_count, 0);
/// assert_eq!(default_options.depth_bits, 16);
///
/// let geometry_options = RenderTargetOptions { color_attachment_count: 4, use_float_color: true, use_depth_texture: true, ..RenderTargetOptions::default() };
/// assert_eq!(geometry_options.depth_bits, 16);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderTargetOptions {
	/// 컬러 어태치먼트 수. (MRT, 0 이면 1 로 짓는다, 기본 1)
	pub color_attachment_count: usize,
	/// 컬러를 반정밀 실수(RGBA16F, HDR)로 지을지. (false 면 RGBA8, 기본 false)
	pub use_float_color: bool,
	/// 깊이를 샘플링할 수 있는 텍스처(24 비트)로 지을지. (false 면 깊이 렌더버퍼, use_depth 가 true 일 때만 쓴다, 기본 false)
	pub use_depth_texture: bool,
	/// 멀티샘플 표본 수. (2 밑이면 멀티샘플 없음)
	pub sample_count: i32,
	/// 깊이 렌더버퍼 비트 수. (24 면 24, 그 밖은 16)
	pub depth_bits: i32,
	/// 깊이와 함께 스텐실 8 비트를 붙일지. (켜면 깊이가 24 비트가 된다, use_depth 가 true 일 때만 쓴다, 기본 false)
	pub use_stencil: bool,
}

impl Default for RenderTargetOptions {
	//==============================================================================
	/// 기본 옵션. (원본 options = null)
	//==============================================================================
	fn default() -> RenderTargetOptions {
		RenderTargetOptions {
			color_attachment_count: 1,
			use_float_color: false,
			use_depth_texture: false,
			sample_count: 0,
			depth_bits: 16,
			use_stencil: false,
		}
	}
}

//==============================================================================
/// 렌더 타겟.
///
/// # 예제
/// 씬을 HDR 렌더 타겟에 그리고 컬러 텍스처를 다음 패스에서 읽기
/// ```rust,no_run
/// use vanilla::{RenderTarget, RenderTargetOptions};
///
/// fn create_scene_target(gl: &vanilla::GlContext) -> Result<RenderTarget, String> {
/// 	let options = RenderTargetOptions { use_float_color: true, ..RenderTargetOptions::default() };
/// 	RenderTarget::new(gl, 2, 2, true, Some(options))
/// }
///
/// fn render_scene(gl: &vanilla::GlContext, scene_render_target: &mut RenderTarget, width: i32, height: i32) -> Result<(), String> {
/// 	scene_render_target.resize(gl, width, height)?;
/// 	scene_render_target.bind(gl);
/// 	unsafe {
/// 		gl.clear_color(0.0, 0.0, 0.0, 1.0);
/// 		gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
/// 	}
/// 	let scene_color_texture = scene_render_target.get_color_texture(0);
/// 	unsafe {
/// 		gl.bind_framebuffer(glow::FRAMEBUFFER, None);
/// 		gl.bind_texture(glow::TEXTURE_2D, scene_color_texture);
/// 	}
/// 	Ok(())
/// }
/// ```
//==============================================================================
pub struct RenderTarget {
	/// GL 객체, 크기, 옵션. (&self 로 다시 지을 수 있게 RefCell 에 둔다, 머리말)
	state: RefCell<RenderTargetState>,
	/// 푼 뒤 멀티샘플 판을 버릴지. (set_multisample_discarded_after_resolve, 기본 false, 다시 지어도 남는다)
	is_multisample_discarded_after_resolve: bool,
}

//==============================================================================
/// 렌더 타겟의 GL 객체와 크기, 옵션. (RenderTarget 이 RefCell 에 담는다)
//==============================================================================
struct RenderTargetState {
	framebuffer: Option<GlFramebuffer>,
	color_texture_list: Vec<GlTexture>,
	depth_renderbuffer: Option<GlRenderbuffer>,
	depth_texture: Option<GlTexture>,
	width: i32,
	height: i32,
	use_depth: bool,
	color_attachment_count: usize,
	use_float_color: bool,
	use_depth_texture: bool,
	/// 옵션으로 받은 표본 수.
	requested_sample_count: i32,
	/// 실제로 지은 표본 수. (0 이면 멀티샘플 없음)
	sample_count: i32,
	depth_bits: i32,
	/// 깊이와 함께 스텐실 8 비트를 붙이는지. (DEPTH24_STENCIL8)
	use_stencil: bool,
	multisample_framebuffer: Option<GlFramebuffer>,
	multisample_color_renderbuffer_list: Vec<GlRenderbuffer>,
	multisample_depth_renderbuffer: Option<GlRenderbuffer>,
	/// 지금 GL 객체를 지은 번호. (create_resources 마다 새 번호, 0 은 짓지 않은 것)
	resource_serial: u64,
	/// 어태치먼트마다 돌려쓰는 살아 있는 그림. (get_color_image 가 처음 부를 때 짓는다)
	color_image_list: Vec<Option<Rc<Image>>>,
}

//==============================================================================
/// 타깃에 그리는 동안 들고, 끝나면(패닉해도) 멀티샘플을 풀고 앞의 프레임버퍼와 상태를 되돌리는 가드. (render)
//==============================================================================
struct RenderGuard<'a> {
	gl: &'a GlContext,
	render_target: &'a RenderTarget,
	previous_framebuffer: Option<GlFramebuffer>,
	color_write_mask: [bool; 4],
	is_stencil_test_enabled: bool,
	is_scissor_test_enabled: bool,
}

impl<'a> RenderGuard<'a> {
	//==============================================================================
	/// 앞의 상태를 적고, 2D 자르기의 스텐실과 가위를 끄고, 타깃을 묶어 비운다.
	//==============================================================================
	fn begin(gl: &'a GlContext, render_target: &'a RenderTarget, clear_color: Option<[f32; 4]>) -> RenderGuard<'a> {
		unsafe {
			let mut previous_clear_color = [0.0f32; 4];
			crate::core::glstatecache::get_parameter_f32_slice(gl, glow::COLOR_CLEAR_VALUE, &mut previous_clear_color);
			let guard = RenderGuard {
				gl,
				render_target,
				previous_framebuffer: read_framebuffer_binding(gl),
				color_write_mask: crate::core::glstatecache::get_parameter_bool_array::<4>(gl, glow::COLOR_WRITEMASK),
				is_stencil_test_enabled: crate::core::glstatecache::is_enabled(gl, glow::STENCIL_TEST),
				is_scissor_test_enabled: crate::core::glstatecache::is_enabled(gl, glow::SCISSOR_TEST),
			};
			crate::core::glstatecache::disable(gl, glow::STENCIL_TEST);
			crate::core::glstatecache::disable(gl, glow::SCISSOR_TEST);
			render_target.bind(gl);
			crate::core::glstatecache::color_mask(gl, true, true, true, true);
			crate::core::glstatecache::depth_mask(gl, true);
			if let Some(clear_color) = clear_color {
				crate::core::glstatecache::clear_color(gl, clear_color[0], clear_color[1], clear_color[2], clear_color[3]);
				gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
				render_target.clear_stencil(gl);
				crate::core::glstatecache::clear_color(gl, previous_clear_color[0], previous_clear_color[1], previous_clear_color[2], previous_clear_color[3]);
			}
			guard
		}
	}
}

impl Drop for RenderGuard<'_> {
	//==============================================================================
	/// 판 풀기(리졸브), 앞의 프레임버퍼 묶기, 색 쓰기 가리개와 스텐실, 가위 되돌리기.
	//==============================================================================
	fn drop(&mut self) {
		let gl = self.gl;
		self.render_target.resolve(gl);
		unsafe {
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, self.previous_framebuffer);
			crate::core::glstatecache::color_mask(gl, self.color_write_mask[0], self.color_write_mask[1], self.color_write_mask[2], self.color_write_mask[3]);
			if self.is_stencil_test_enabled {
				crate::core::glstatecache::enable(gl, glow::STENCIL_TEST);
			}
			if self.is_scissor_test_enabled {
				crate::core::glstatecache::enable(gl, glow::SCISSOR_TEST);
			}
		}
	}
}

//==============================================================================
/// 판 버리기(glInvalidateFramebuffer)를 부를 수 있는지. (웹과 GL ES 3.0 은 늘, 데스크탑 GL 은 4.3 이나 GL_ARB_invalidate_subdata 가 있을 때)
/// - glow 는 싣지 못한 GL 함수를 부르면 멈추므로 데스크탑 GL 3.3, 4.1 에서는 부르지 않는다.
//==============================================================================
fn is_invalidate_framebuffer_supported(gl: &GlContext) -> bool {
	#[cfg(target_arch = "wasm32")]
	{
		let _ = gl;
		true
	}
	#[cfg(not(target_arch = "wasm32"))]
	{
		let version = gl.version();
		if version.is_embedded {
			return version.major >= 3;
		}
		(version.major, version.minor) >= (4, 3) || gl.supported_extensions().contains("GL_ARB_invalidate_subdata")
	}
}

impl RenderTarget {
	//==============================================================================
	/// 기기가 받는 표본 수. (포맷이 모두 받는 수 가운데 요청 수보다 크거나 같은 가장 작은 수, 없으면 가장 큰 수, 요청이 2 밑이면 0)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `requested_sample_count`: 바라는 표본 수. (2 밑이면 멀티샘플 없음)
	/// - `internal_format_list`: 같이 쓸 렌더버퍼 포맷 목록. (glow::RGBA8, glow::DEPTH_COMPONENT24 같은 것, 모든 포맷이 받는 수에서 고른다)
	///
	/// # 돌려줌
	/// 지을 표본 수. (요청이 2 밑이거나 받는 수가 없으면 0)
	///
	/// # 예제
	/// 4x MSAA 를 받는지 미리 보기
	/// ```rust,no_run
	/// use vanilla::RenderTarget;
	///
	/// fn read_msaa_sample_count(gl: &vanilla::GlContext) -> i32 {
	/// 	RenderTarget::read_supported_sample_count(gl, 4, &[glow::RGBA8, glow::DEPTH_COMPONENT16])
	/// }
	/// ```
	//==============================================================================
	pub fn read_supported_sample_count(gl: &GlContext, requested_sample_count: i32, internal_format_list: &[u32]) -> i32 {
		if requested_sample_count < 2 {
			return 0;
		}
		let supported_sample_count_list = read_supported_sample_count_list(gl, internal_format_list);
		choose_sample_count(requested_sample_count, &supported_sample_count_list)
	}

	//==============================================================================
	/// 생성. (options 가 None 이면 기본 옵션)
	/// - 크기가 0 x 0 이면 GL 객체를 짓지 않는다. (resize 가 같은 크기라 건너뛴다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트. (Graphic::get_gl 로 꺼낸다)
	/// - `width`: 가로 크기. (픽셀)
	/// - `height`: 세로 크기. (픽셀)
	/// - `use_depth`: 깊이 어태치먼트를 붙일지. (렌더버퍼, use_depth_texture 면 깊이 텍스처)
	/// - `options`: 옵션. (None 이면 RenderTargetOptions::default())
	///
	/// # 돌려줌
	/// 새 렌더 타겟. 프레임버퍼, 텍스처, 렌더버퍼를 못 만들면 Err(GL 의 오류 글).
	///
	/// # 예제
	/// 4x MSAA 로 그리고 resolve 로 텍스처에 풀기
	/// ```rust,no_run
	/// use vanilla::{RenderTarget, RenderTargetOptions};
	///
	/// fn render_antialiased(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let options = RenderTargetOptions { sample_count: 4, depth_bits: 24, ..RenderTargetOptions::default() };
	/// 	let render_target = RenderTarget::new(gl, 1280, 720, true, Some(options))?;
	/// 	render_target.bind(gl);
	/// 	render_target.resolve(gl);
	/// 	let color_texture = render_target.get_color_texture(0);
	/// 	assert!(color_texture.is_some());
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn new(gl: &GlContext, width: i32, height: i32, use_depth: bool, options: Option<RenderTargetOptions>) -> Result<RenderTarget, String> {
		let resolved_options = options.unwrap_or_default();
		let color_attachment_count = if resolved_options.color_attachment_count > 0 {
			resolved_options.color_attachment_count
		}
		else {
			1
		};
		let mut state = RenderTargetState {
			framebuffer: None,
			color_texture_list: Vec::new(),
			depth_renderbuffer: None,
			depth_texture: None,
			width: 0,
			height: 0,
			use_depth,
			color_attachment_count,
			use_float_color: resolved_options.use_float_color,
			use_depth_texture: resolved_options.use_depth_texture,
			requested_sample_count: resolved_options.sample_count.max(0),
			sample_count: 0,
			depth_bits: if resolved_options.depth_bits == 24 || (use_depth && resolved_options.use_stencil) {
				24
			}
			else {
				16
			},
			use_stencil: use_depth && resolved_options.use_stencil,
			multisample_framebuffer: None,
			multisample_color_renderbuffer_list: Vec::new(),
			multisample_depth_renderbuffer: None,
			resource_serial: 0,
			color_image_list: Vec::new(),
		};
		state.resize(gl, width, height)?;
		Ok(RenderTarget { state: RefCell::new(state), is_multisample_discarded_after_resolve: false })
	}

	//==============================================================================
	/// 크기 변경. (같은 크기면 무시, 다르면 리소스 재생성, 묶여 있던 프레임버퍼로 돌림)
	/// - 같은 프레임에 이 타깃의 그림(get_color_image)을 이미 그렸으면 바꾸지 않는다. 쌓아 둔 2D 묶음이 지운 텍스처를 읽는다. (그리기 앞이나 tick 에서 바꾼다)
	/// - 다시 지으면 앞의 텍스처는 지워지므로 get_color_texture 로 새로 받는다. 멀티샘플 표본 수도 다시 고른다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `width`: 새 가로 크기. (픽셀)
	/// - `height`: 새 세로 크기. (픽셀)
	///
	/// # 돌려줌
	/// 다시 지었거나 같은 크기면 Ok. GL 객체를 못 만들면 Err(GL 의 오류 글, 그때까지 지은 것은 지우고 크기는 0 이다).
	//==============================================================================
	pub fn resize(&mut self, gl: &GlContext, width: i32, height: i32) -> Result<(), String> {
		self.state.get_mut().resize(gl, width, height)
	}

	//==============================================================================
	/// 멀티샘플을 텍스처로 풀기. (컬러 어태치먼트마다와 깊이 텍스처, 묶여 있던 프레임버퍼로 돌림, 원본 resolve())
	/// - 푼 뒤에도 멀티샘플 색과 깊이는 그대로 남는다. (기본은 invalidate_framebuffer 로 버리지 않는다, 아이패드와 아이폰 사파리에서 프레임마다 수 ~ 수십 ms 가 붙고 이득이 재어지지 않았다, 풀고 나서 이어 그리는 것도 된다)
	/// - set_multisample_discarded_after_resolve(true) 면 푼 색과(깊이 텍스처로 풀었으면) 깊이를 버린다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	//==============================================================================
	pub fn resolve(&self, gl: &GlContext) {
		self.resolve_with_attachment_kept(gl, false);
	}

	//==============================================================================
	/// 멀티샘플을 텍스처로 풀기. (옛 꼴과 맞추려고 남긴 짝, 원본 resolve(isAttachmentKept))
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `is_attachment_kept`: true 면 set_multisample_discarded_after_resolve 를 켰어도 이번에는 버리지 않는다. (푼 뒤 같은 판에 이어 그릴 때)
	///
	/// # 예제
	/// 풀고 나서 같은 판에 이어 그리기
	/// ```rust,no_run
	/// use vanilla::{RenderTarget, RenderTargetOptions};
	///
	/// fn render_twice(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let options = RenderTargetOptions { sample_count: 4, ..RenderTargetOptions::default() };
	/// 	let render_target = RenderTarget::new(gl, 128, 128, true, Some(options))?;
	/// 	render_target.bind(gl);
	/// 	render_target.resolve_with_attachment_kept(gl, true);
	/// 	render_target.bind(gl);
	/// 	render_target.resolve(gl);
	/// 	println!("{}", render_target.get_sample_count());
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn resolve_with_attachment_kept(&self, gl: &GlContext, is_attachment_kept: bool) {
		let state = self.state.borrow();
		let Some(multisample_framebuffer) = state.multisample_framebuffer else {
			return;
		};
		let previous_framebuffer = read_framebuffer_binding(gl);
		let width = state.width;
		let height = state.height;
		unsafe {
			crate::core::glstatecache::bind_framebuffer(gl, glow::READ_FRAMEBUFFER, Some(multisample_framebuffer));
			crate::core::glstatecache::bind_framebuffer(gl, glow::DRAW_FRAMEBUFFER, state.framebuffer);
			if state.color_attachment_count > 1 {
				let mut draw_buffer_list = vec![glow::NONE; state.color_attachment_count];
				for attachment_index in 0..state.color_attachment_count {
					for (buffer_index, draw_buffer) in draw_buffer_list.iter_mut().enumerate() {
						*draw_buffer = if buffer_index == attachment_index {
							glow::COLOR_ATTACHMENT0 + buffer_index as u32
						}
						else {
							glow::NONE
						};
					}
					gl.read_buffer(glow::COLOR_ATTACHMENT0 + attachment_index as u32);
					gl.draw_buffers(&draw_buffer_list);
					gl.blit_framebuffer(0, 0, width, height, 0, 0, width, height, glow::COLOR_BUFFER_BIT, glow::NEAREST);
				}
				for (buffer_index, draw_buffer) in draw_buffer_list.iter_mut().enumerate() {
					*draw_buffer = glow::COLOR_ATTACHMENT0 + buffer_index as u32;
				}
				gl.read_buffer(glow::COLOR_ATTACHMENT0);
				gl.draw_buffers(&draw_buffer_list);
			}
			else {
				gl.blit_framebuffer(0, 0, width, height, 0, 0, width, height, glow::COLOR_BUFFER_BIT, glow::NEAREST);
			}
			if state.depth_texture.is_some() {
				gl.blit_framebuffer(0, 0, width, height, 0, 0, width, height, glow::DEPTH_BUFFER_BIT | if state.use_stencil { glow::STENCIL_BUFFER_BIT } else { 0 }, glow::NEAREST);
			}
			if self.is_multisample_discarded_after_resolve && !is_attachment_kept && is_invalidate_framebuffer_supported(gl) {
				// 푼 것만 버린다. 깊이 텍스처 없이 멀티샘플 깊이를 쓰는 길(뒤에서 깊이만 따로 푸는 것)이 있어 깊이는 깊이 텍스처로 풀었을 때만 버린다. (원본 resolve 와 같게)
				let mut attachment_list: Vec<u32> = (0..state.color_attachment_count).map(|attachment_index| glow::COLOR_ATTACHMENT0 + attachment_index as u32).collect();
				if state.depth_texture.is_some() {
					attachment_list.push(if state.use_stencil { glow::DEPTH_STENCIL_ATTACHMENT } else { glow::DEPTH_ATTACHMENT });
				}
				gl.invalidate_framebuffer(glow::READ_FRAMEBUFFER, &attachment_list);
			}
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, previous_framebuffer);
		}
	}

	//==============================================================================
	/// 렌더링 대상으로 바인드. (프레임버퍼 + 뷰포트, 멀티샘플이면 멀티샘플 프레임버퍼)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	//==============================================================================
	pub fn bind(&self, gl: &GlContext) {
		let framebuffer = self.get_framebuffer();
		let state = self.state.borrow();
		unsafe {
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, framebuffer);
			crate::core::glstatecache::viewport(gl, 0, 0, state.width, state.height);
		}
	}

	//==============================================================================
	/// 푼 뒤 멀티샘플 판을 버릴지 설정. (기본 false, true 면 resolve 가 블릿 뒤 invalidate_framebuffer 로 푼 것을 버린다, 원본 setMultisampleDiscardedAfterResolve)
	/// - 판의 내용이 더는 필요 없다고 GL 에 알려(OpenGL ES 3.0 의 glInvalidateFramebuffer) 타일 GPU 가 멀티샘플 판을 메모리에 내려 쓰지 않아도 되게 한다. (Metal 의 MTLStoreActionDontCare, Vulkan 의 VK_ATTACHMENT_STORE_OP_DONT_CARE 와 같은 뜻)
	/// - 아이패드와 아이폰 사파리에서 프레임마다 수 ~ 수십 ms 가 붙은 일이 있어 기본은 꺼짐이다. 기기에서 켜고 끈 값을 재어 이득일 때만 켠다.
	/// - 켜면 푼 뒤 같은 판에 이어 그리면 앞서 그린 것이 남는다고 기대할 수 없다. (다음 프레임처럼 처음부터 비우고 그리는 판에만 켠다)
	/// - 데스크탑 GL 은 4.3 이나 GL_ARB_invalidate_subdata 가 있을 때만 버린다. (없으면 켜도 버리지 않는다, 결과 화면은 같다)
	///
	/// # 인자
	/// - `is_discarded`: 버리면 true.
	///
	/// # 예제
	/// 멀티샘플 씬 판을 푼 뒤 버리기
	/// ```rust,no_run
	/// use vanilla::{RenderTarget, RenderTargetOptions};
	///
	/// fn create_discarded_target(gl: &vanilla::GlContext) -> Result<RenderTarget, String> {
	/// 	let options = RenderTargetOptions { sample_count: 4, ..RenderTargetOptions::default() };
	/// 	let mut render_target = RenderTarget::new(gl, 128, 128, true, Some(options))?;
	/// 	render_target.set_multisample_discarded_after_resolve(true);
	/// 	render_target.bind(gl);
	/// 	render_target.resolve(gl);
	/// 	assert!(render_target.is_multisample_discarded_after_resolve());
	/// 	Ok(render_target)
	/// }
	/// ```
	//==============================================================================
	pub fn set_multisample_discarded_after_resolve(&mut self, is_discarded: bool) {
		self.is_multisample_discarded_after_resolve = is_discarded;
	}

	//==============================================================================
	/// 푼 뒤 멀티샘플 판을 버리는지 반환.
	///
	/// # 돌려줌
	/// 버리면 true.
	//==============================================================================
	pub fn is_multisample_discarded_after_resolve(&self) -> bool {
		self.is_multisample_discarded_after_resolve
	}

	//==============================================================================
	/// 표본 수를 바꿔 같은 옵션으로 다시 짓기. (&self, 툰 후처리가 begin 에서 품질 단계를 따를 때 쓴다, 머리말)
	/// - 새 판을 먼저 지은 뒤 바꿔 끼우고 앞의 GL 객체를 지운다. 못 지으면 앞의 판을 그대로 둔다.
	/// - 이 함수가 돌 때 이 판의 빌림이 남아 있으면 안 된다. (공개 함수는 빌림을 함수 안에서만 잡으므로 엔진 안 차례로 지킨다)
	//==============================================================================
	pub(crate) fn rebuild_with_sample_count(&self, gl: &GlContext, width: i32, height: i32, sample_count: i32) -> Result<(), String> {
		let (use_depth, options) = {
			let state = self.state.borrow();
			let options = RenderTargetOptions { color_attachment_count: state.color_attachment_count, use_float_color: state.use_float_color, use_depth_texture: state.use_depth_texture, sample_count: sample_count.max(0), depth_bits: state.depth_bits, use_stencil: state.use_stencil };
			(state.use_depth, options)
		};
		let rebuilt_render_target = RenderTarget::new(gl, width, height, use_depth, Some(options))?;
		let mut rebuilt_state = rebuilt_render_target.state.into_inner();
		// 살아 있는 그림은 새 판을 가리키게 옮긴다.
		rebuilt_state.color_image_list = std::mem::take(&mut self.state.borrow_mut().color_image_list);
		rebuilt_state.refresh_color_images();
		let mut previous_state = self.state.replace(rebuilt_state);
		previous_state.destroy(gl);
		Ok(())
	}

	//==============================================================================
	/// 2D 그리기 사이에서 이 타깃에 한 번 그리기. (앞의 2D 묶음을 그리고, 타깃을 묶어 비우고, 콜백 뒤 멀티샘플을 풀고 앞의 프레임버퍼로 돌린다)
	/// - 콜백 앞에서 뷰포트를 타깃 전체로 맞추고 2D 자르기의 가위와 스텐실을 끈다. 3D 렌더러를 그대로 부르면 타깃 전체에 그린다.
	/// - 앞에 그린 이 타깃의 그림은 앞 내용으로, 뒤에 그린 그림은 새 내용으로 나온다.
	/// - 비우는 색은 미리 곱한 알파다. [0.0, 0.0, 0.0, 0.0] 이면 그리지 않은 곳이 비쳐 2D 위에 그대로 얹힌다. 깊이도 함께 비운다.
	/// - PostProcessStack 은 불투명(알파 1)으로 마무리한다. 후처리를 건 채 바탕이 비치는 그림이 필요하면 PostProcessStack::set_alpha_output(true, 0.0) 을 켠다.
	/// - 콜백이 패닉해도 상태를 되돌린다. 지운 타깃이면 콜백을 부르지 않는다.
	///
	/// # 인자
	/// - `graphic`: 엔진의 그래픽.
	/// - `clear_color`: 그리기 앞에 비우는 색. ([빨강, 초록, 파랑, 알파], 0 ~ 1, 미리 곱한 알파, None 이면 색도 깊이도 비우지 않고 이어 그린다. 원본의 기본값은 [0, 0, 0, 0])
	/// - `draw_callback`: GL 컨텍스트를 받아 그리는 함수. 타깃이 묶인 채로 불린다.
	///
	/// # 돌려줌
	/// 콜백이 돌려준 값. 지운 타깃이면 None.
	///
	/// # 예제
	/// 3D 를 타깃에 그려 UI 의 그림으로 보이기
	/// ```rust,no_run
	/// use vanilla::{Camera3D, Graphic, Matrix4, RenderTarget, ToonDrawOptions, ToonDrawQueue, ToonMesh, ToonRenderer, Vector2};
	///
	/// fn draw_portrait(graphic: &mut Graphic, render_target: &RenderTarget, renderer: &mut ToonRenderer, camera: &Camera3D, mesh: &ToonMesh) {
	/// 	render_target.render(graphic, Some([0.0, 0.0, 0.0, 0.0]), |gl| {
	/// 		let mut queue = ToonDrawQueue::new();
	/// 		queue.add_mesh(mesh, &Matrix4::create_identity(), ToonDrawOptions::default());
	/// 		queue.draw(gl, renderer, camera);
	/// 	});
	/// 	if let Some(portrait_image) = render_target.get_color_image(0) {
	/// 		graphic.draw_image(&portrait_image, Vector2::create(20.0, 20.0), Vector2::create(128.0, 128.0));
	/// 	}
	/// }
	/// ```
	//==============================================================================
	pub fn render<R>(&self, graphic: &mut Graphic, clear_color: Option<[f32; 4]>, draw_callback: impl FnOnce(&GlContext) -> R) -> Option<R> {
		self.get_framebuffer()?;
		let result = graphic.run_external_pass(false, |gl| {
			let _guard = RenderGuard::begin(gl, self, clear_color);
			draw_callback(gl)
		});
		Some(result)
	}

	//==============================================================================
	/// 색 텍스처를 2D 그림으로 반환. (복사하지 않는 살아 있는 그림, 어태치먼트마다 늘 같은 객체, 원본 getColorImage 의 RenderTargetImage)
	/// - 타깃에 다시 그리면 그림도 바뀌고, 크기를 바꾸면 그림 크기도 바뀐다. destroy 하면 크기가 0 이 되어 아무것도 그리지 않는다. (Image 머리말의 렌더 타깃 그림)
	/// - destroy 를 부르지 않고 타깃을 버리면 텍스처가 남으므로 그림은 마지막에 그린 것을 계속 보인다.
	///
	/// # 인자
	/// - `attachment_index`: 컬러 어태치먼트 번호. (0 부터)
	///
	/// # 돌려줌
	/// 살아 있는 그림. (Image::is_render_target_image 가 true) 번호가 범위 밖이면 None.
	///
	/// # 예제
	/// 렌더 타깃을 스프라이트에 걸기
	/// ```rust,no_run
	/// use std::rc::Rc;
	/// use vanilla::{GlContext, RenderTarget, Sprite};
	///
	/// fn create_view_sprite(gl: &GlContext, render_target: &mut RenderTarget) -> Result<Sprite, String> {
	/// 	let color_image = render_target.get_color_image(0).ok_or("no attachment")?;
	/// 	assert!(color_image.is_render_target_image());
	/// 	let mut sprite = Sprite::new();
	/// 	sprite.set_image(Some(Rc::clone(&color_image)));
	/// 	render_target.resize(gl, 256, 128)?;
	/// 	assert_eq!((color_image.get_width(), color_image.get_height()), (256, 128));
	/// 	assert!(render_target.get_color_image(1).is_none());
	/// 	Ok(sprite)
	/// }
	/// ```
	//==============================================================================
	pub fn get_color_image(&self, attachment_index: usize) -> Option<Rc<Image>> {
		let mut state = self.state.borrow_mut();
		let color_attachment_count = state.color_attachment_count;
		if attachment_index >= color_attachment_count {
			return None;
		}
		if state.color_image_list.len() < color_attachment_count {
			state.color_image_list.resize(color_attachment_count, None);
		}
		if state.color_image_list[attachment_index].is_none() {
			state.color_image_list[attachment_index] = Some(Image::create_render_target_image());
			state.refresh_color_images();
		}
		state.color_image_list[attachment_index].clone()
	}

	//==============================================================================
	/// 색 픽셀 읽기. (위 줄부터 놓인 미리 곱한 알파 RGBA, 그린 그대로)
	/// - GPU 가 끝나기를 기다린다. 멀티샘플 타깃은 푼 것을 읽는다. (render 가 풀고, 직접 bind 해서 그렸으면 resolve 를 먼저 부른다)
	/// - 실수 색(RGBA16F) 타깃은 0 ~ 1 로 자르고 255 를 곱해 반올림한다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `attachment_index`: 컬러 어태치먼트 번호. (0 부터)
	///
	/// # 돌려줌
	/// (너비, 높이, 픽셀). 픽셀은 위 줄부터 RGBA 다. 지운 타깃이거나 번호가 범위 밖이면 (0, 0, 빈 배열).
	///
	/// # 예제
	/// 왼쪽 위 화소 읽기
	/// ```rust,no_run
	/// use vanilla::{GlContext, RenderTarget};
	///
	/// fn read_corner(gl: &GlContext, render_target: &RenderTarget) -> Option<[u8; 4]> {
	/// 	let (_width, _height, pixels) = render_target.read_pixels(gl, 0);
	/// 	pixels.first_chunk::<4>().copied()
	/// }
	/// ```
	//==============================================================================
	pub fn read_pixels(&self, gl: &GlContext, attachment_index: usize) -> (u32, u32, Vec<u8>) {
		let Some(framebuffer) = self.get_resolve_framebuffer() else {
			return (0, 0, Vec::new());
		};
		if self.get_color_texture(attachment_index).is_none() {
			return (0, 0, Vec::new());
		}
		let width = self.get_width();
		let height = self.get_height();
		let row_value_count = width as usize * 4;
		let use_float_color = self.get_use_float_color();
		let (value_byte_count, value_type) = if use_float_color {
			(4, glow::FLOAT)
		}
		else {
			(1, glow::UNSIGNED_BYTE)
		};
		let mut bottom_up_bytes = vec![0u8; row_value_count * height as usize * value_byte_count];
		let previous_framebuffer = read_framebuffer_binding(gl);
		unsafe {
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(framebuffer));
			gl.read_buffer(glow::COLOR_ATTACHMENT0 + attachment_index as u32);
			crate::core::glstatecache::pixel_store_i32(gl, glow::PACK_ALIGNMENT, 1);
			gl.read_pixels(0, 0, width, height, glow::RGBA, value_type, glow::PixelPackData::Slice(Some(&mut bottom_up_bytes)));
			gl.read_buffer(glow::COLOR_ATTACHMENT0);
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, previous_framebuffer);
		}
		let mut pixels = Vec::with_capacity(row_value_count * height as usize);
		for row_bytes in bottom_up_bytes.chunks_exact(row_value_count * value_byte_count).rev() {
			if use_float_color {
				for value_bytes in row_bytes.as_chunks::<4>().0 {
					pixels.push(convert_float_color_to_byte(f32::from_ne_bytes(*value_bytes)));
				}
			}
			else {
				pixels.extend_from_slice(row_bytes);
			}
		}
		(width as u32, height as u32, pixels)
	}

	//==============================================================================
	/// 지금 픽셀을 보통 2D 그림으로 굽기. (사본, 뒤에 타깃을 다시 그리거나 지워도 그대로다, 원본 readImage 는 캔버스에 담는다)
	/// - Sprite, UIImageView, ShadowImage, Canvas2D 어디에나 쓰고 밉맵도 걸린다.
	/// - 픽셀은 read_pixels 의 바이트와 같다. 알파보다 밝은 색(더하기 섞기로 그린 빛)만 알파를 그 색의 가장 밝은 값까지 올린다. (캔버스에 담는 원본과 같은 셈)
	/// - read_pixels 로 읽으므로 GPU 가 끝나기를 기다린다. 씬을 불러올 때 부른다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `attachment_index`: 컬러 어태치먼트 번호. (0 부터)
	///
	/// # 돌려줌
	/// 구운 그림. 지운 타깃이거나 번호가 범위 밖이면 None.
	///
	/// # 예제
	/// 타깃 하나로 그림 둘 굽기
	/// ```rust,no_run
	/// use std::rc::Rc;
	/// use vanilla::{Graphic, Image, RenderTarget};
	///
	/// fn bake_swatches(graphic: &mut Graphic) -> Result<Vec<Rc<Image>>, String> {
	/// 	let mut render_target = RenderTarget::new(graphic.get_gl(), 32, 32, false, None)?;
	/// 	let mut image_list = Vec::new();
	/// 	for clear_color in [[1.0, 0.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0]] {
	/// 		render_target.render(graphic, Some(clear_color), |_gl| {});
	/// 		image_list.extend(render_target.read_image(graphic.get_gl(), 0));
	/// 	}
	/// 	render_target.destroy(graphic.get_gl());
	/// 	Ok(image_list)
	/// }
	/// ```
	//==============================================================================
	pub fn read_image(&self, gl: &GlContext, attachment_index: usize) -> Option<Rc<Image>> {
		let (width, height, mut pixels) = self.read_pixels(gl, attachment_index);
		if width == 0 || height == 0 {
			return None;
		}
		for pixel in pixels.as_chunks_mut::<4>().0 {
			pixel[3] = pixel[3].max(pixel[0]).max(pixel[1]).max(pixel[2]);
		}
		Some(Image::create_from_premultiplied_pixels(width, height, pixels))
	}

	//==============================================================================
	/// 한 번 그려 2D 그림으로 굽기. (타깃을 짓고, 투명하게 비워 그리고, 픽셀을 읽어 그림에 담고, 타깃을 지운다, 3D 아이콘 굽기)
	/// - 여럿을 구울 때는 RenderTarget 하나를 지어 render 와 read_image 를 되풀이하면 타깃을 다시 짓지 않는다.
	///
	/// # 인자
	/// - `graphic`: 엔진의 그래픽.
	/// - `width`: 그림 너비. (픽셀)
	/// - `height`: 그림 높이. (픽셀)
	/// - `options`: RenderTarget 의 옵션. (None 이면 화면과 같은 표본 수와 24 비트 깊이)
	/// - `draw_callback`: GL 컨텍스트를 받아 그리는 함수. 뷰포트가 그림 전체로 맞춰진 채로 불린다.
	///
	/// # 돌려줌
	/// 구운 그림. 타깃을 짓지 못하면 까닭을 담은 Err.
	///
	/// # 예제
	/// 씬을 불러올 때 3D 아이콘 굽기
	/// ```rust,no_run
	/// use std::rc::Rc;
	/// use vanilla::{Camera3D, Graphic, Image, Matrix4, RenderTarget, ToonDrawOptions, ToonDrawQueue, ToonMesh, ToonRenderer};
	///
	/// fn bake_icon(graphic: &mut Graphic, renderer: &mut ToonRenderer, camera: &Camera3D, mesh: &ToonMesh) -> Result<Rc<Image>, String> {
	/// 	RenderTarget::bake_image(graphic, 128, 128, None, |gl| {
	/// 		let mut queue = ToonDrawQueue::new();
	/// 		queue.add_mesh(mesh, &Matrix4::create_identity(), ToonDrawOptions::default());
	/// 		queue.draw(gl, renderer, camera);
	/// 	})
	/// }
	/// ```
	//==============================================================================
	pub fn bake_image(graphic: &mut Graphic, width: i32, height: i32, options: Option<RenderTargetOptions>, draw_callback: impl FnOnce(&GlContext)) -> Result<Rc<Image>, String> {
		let target_options = options.unwrap_or_else(|| RenderTargetOptions { sample_count: graphic.get_screen_sample_count(), depth_bits: 24, ..RenderTargetOptions::default() });
		let mut render_target = RenderTarget::new(graphic.get_tracked_gl(), width, height, true, Some(target_options))?;
		render_target.render(graphic, Some([0.0; 4]), draw_callback);
		let baked_image = render_target.read_image(graphic.get_tracked_gl(), 0);
		render_target.destroy(graphic.get_tracked_gl());
		baked_image.ok_or_else(|| format!("RenderTarget::bake_image: {}x{} 그림을 굽지 못했습니다.", width, height))
	}

	//==============================================================================
	/// 파괴. (GL 리소스 해제)
	/// - 크기를 0 으로 되돌리므로 그 뒤 resize 로 다시 지을 수 있다.
	/// - 이 타깃의 그림(get_color_image)은 크기가 0 이 되어 아무것도 그리지 않는다. 같은 프레임에 그 그림을 이미 그렸으면 다음 프레임 앞에서 지운다.
	///
	/// # 인자
	/// - `gl`: 만들 때 쓴 GL 컨텍스트.
	//==============================================================================
	pub fn destroy(&mut self, gl: &GlContext) {
		self.state.get_mut().destroy(gl);
	}


	//==============================================================================
	/// 프레임버퍼 반환. (그리는 프레임버퍼, 멀티샘플이면 멀티샘플 프레임버퍼)
	///
	/// # 돌려줌
	/// 그리는 프레임버퍼. destroy 뒤나 짓지 않았으면 None.
	//==============================================================================
	pub fn get_framebuffer(&self) -> Option<GlFramebuffer> {
		let state = self.state.borrow();
		if state.multisample_framebuffer.is_some() {
			state.multisample_framebuffer
		}
		else {
			state.framebuffer
		}
	}

	//==============================================================================
	/// 텍스처가 붙은 프레임버퍼 반환. (멀티샘플이 아니면 get_framebuffer 와 같음)
	///
	/// # 돌려줌
	/// 컬러 텍스처가 붙은 프레임버퍼. destroy 뒤나 짓지 않았으면 None.
	//==============================================================================
	pub fn get_resolve_framebuffer(&self) -> Option<GlFramebuffer> {
		self.state.borrow().framebuffer
	}

	//==============================================================================
	/// 실제로 지은 표본 수 반환. (0 이면 멀티샘플 없음)
	///
	/// # 돌려줌
	/// 멀티샘플 표본 수. (0 이면 멀티샘플 없음, 요청보다 작을 수 있다)
	//==============================================================================
	pub fn get_sample_count(&self) -> i32 {
		self.state.borrow().sample_count
	}

	//==============================================================================
	/// 깊이 렌더버퍼 비트 수 반환. (16 이나 24)
	///
	/// # 돌려줌
	/// 깊이 렌더버퍼 비트 수. (16 이나 24)
	//==============================================================================
	pub fn get_depth_bits(&self) -> i32 {
		self.state.borrow().depth_bits
	}

	//==============================================================================
	/// 스텐실이 붙었는지 반환.
	///
	/// # 돌려줌
	/// 생성 옵션 use_stencil 로 스텐실 8 비트를 붙였으면 true. (깊이를 붙이지 않은 판은 늘 false)
	///
	/// # 예제
	/// 스텐실을 붙인 렌더 타겟
	/// ```rust,no_run
	/// use vanilla::{RenderTarget, RenderTargetOptions};
	///
	/// fn create_stencil_target(gl: &vanilla::GlContext) -> Result<RenderTarget, String> {
	/// 	let options = RenderTargetOptions { use_stencil: true, sample_count: 4, ..RenderTargetOptions::default() };
	/// 	let render_target = RenderTarget::new(gl, 64, 64, true, Some(options))?;
	/// 	assert!(render_target.get_use_stencil());
	/// 	assert_eq!(render_target.get_depth_bits(), 24);
	/// 	Ok(render_target)
	/// }
	/// ```
	//==============================================================================
	pub fn get_use_stencil(&self) -> bool {
		self.state.borrow().use_stencil
	}

	//==============================================================================
	/// 깊이 어태치먼트의 내부 포맷. (원본 getDepthInternalFormat, use_stencil 이면 DEPTH24_STENCIL8, 아니면 depth_bits 의 깊이 포맷)
	//==============================================================================
	pub(crate) fn get_depth_internal_format(&self) -> u32 {
		self.state.borrow().read_depth_internal_format()
	}

	//==============================================================================
	/// 묶인 판의 스텐실을 0 으로 비우기. (원본 clearStencil, 쓰기 마스크를 모두 켠다, 스텐실이 없으면 아무것도 하지 않는다)
	//==============================================================================
	pub(crate) fn clear_stencil(&self, gl: &GlContext) {
		if !self.get_use_stencil() {
			return;
		}
		unsafe {
			crate::core::glstatecache::stencil_mask(gl, 0xFF);
			gl.clear_buffer_i32_slice(glow::STENCIL, 0, &[0]);
		}
	}

	//==============================================================================
	/// 컬러 텍스처 반환. (어태치먼트 인덱스, 원본 기본값 0)
	///
	/// # 인자
	/// - `attachment_index`: 컬러 어태치먼트 번호. (0 부터)
	///
	/// # 돌려줌
	/// 그 어태치먼트의 컬러 텍스처. 번호가 어태치먼트 수 이상이거나 짓지 않았으면 None.
	//==============================================================================
	pub fn get_color_texture(&self, attachment_index: usize) -> Option<GlTexture> {
		self.state.borrow().color_texture_list.get(attachment_index).copied()
	}

	//==============================================================================
	/// 깊이 텍스처 반환. (use_depth_texture 옵션일 때만 존재)
	///
	/// # 돌려줌
	/// 깊이 텍스처. use_depth 와 use_depth_texture 가 모두 true 가 아니면 None.
	//==============================================================================
	pub fn get_depth_texture(&self) -> Option<GlTexture> {
		self.state.borrow().depth_texture
	}

	//==============================================================================
	/// 깊이 렌더버퍼 반환. (멀티샘플 없이 깊이 텍스처를 쓰지 않을 때만 존재, 원본 getDepthRenderbuffer)
	/// - 다른 프레임버퍼에 같은 깊이를 붙여 그 깊이로 가리며 그릴 때 쓴다. (PostProcessStack 의 후처리 뒤 그리기 자리 같은 것)
	/// - 크기를 바꾸거나 지우면 새 렌더버퍼로 바뀌므로 쥐어 두지 않고 쓸 때마다 꺼낸다.
	///
	/// # 돌려줌
	/// 깊이 렌더버퍼. use_depth 를 켜고 use_depth_texture 를 끄고 멀티샘플이 없을 때만 Some, 아니면 None.
	///
	/// # 예제
	/// 렌더 타겟의 깊이를 다른 프레임버퍼에 붙이기
	/// ```rust,no_run
	/// use vanilla::{RenderTarget, RenderTargetOptions};
	///
	/// fn share_depth(gl: &vanilla::GlContext) -> Result<bool, String> {
	/// 	let mut scene_target = RenderTarget::new(gl, 256, 256, true, Some(RenderTargetOptions { depth_bits: 24, ..RenderTargetOptions::default() }))?;
	/// 	let mut overlay_target = RenderTarget::new(gl, 256, 256, false, None)?;
	/// 	let is_complete = unsafe {
	/// 		let framebuffer = gl.create_framebuffer()?;
	/// 		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
	/// 		gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, overlay_target.get_color_texture(0), 0);
	/// 		gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::RENDERBUFFER, scene_target.get_depth_renderbuffer());
	/// 		let status = gl.check_framebuffer_status(glow::FRAMEBUFFER);
	/// 		gl.bind_framebuffer(glow::FRAMEBUFFER, None);
	/// 		gl.delete_framebuffer(framebuffer);
	/// 		status == glow::FRAMEBUFFER_COMPLETE
	/// 	};
	/// 	overlay_target.destroy(gl);
	/// 	scene_target.destroy(gl);
	/// 	Ok(is_complete)
	/// }
	/// ```
	//==============================================================================
	pub fn get_depth_renderbuffer(&self) -> Option<GlRenderbuffer> {
		self.state.borrow().depth_renderbuffer
	}

	//==============================================================================
	/// GL 객체를 지은 번호 반환. (지을 때마다 새 번호, 같은 GL 이름이 다시 나와도 다른 번호, 머리말)
	//==============================================================================
	pub(crate) fn get_resource_serial(&self) -> u64 {
		self.state.borrow().resource_serial
	}

	//==============================================================================
	/// 컬러 어태치먼트 개수 반환.
	///
	/// # 돌려줌
	/// 컬러 어태치먼트 수. (1 이상)
	//==============================================================================
	pub fn get_color_attachment_count(&self) -> usize {
		self.state.borrow().color_attachment_count
	}

	//==============================================================================
	/// 실수 컬러 사용 여부 반환.
	///
	/// # 돌려줌
	/// 컬러가 RGBA16F 면 true, RGBA8 이면 false.
	//==============================================================================
	pub fn get_use_float_color(&self) -> bool {
		self.state.borrow().use_float_color
	}

	//==============================================================================
	/// 깊이 텍스처 사용 여부 반환.
	///
	/// # 돌려줌
	/// 옵션의 use_depth_texture.
	//==============================================================================
	pub fn get_use_depth_texture(&self) -> bool {
		self.state.borrow().use_depth_texture
	}

	//==============================================================================
	/// 가로 크기 반환.
	///
	/// # 돌려줌
	/// 가로 크기. (픽셀, destroy 뒤에는 0)
	//==============================================================================
	pub fn get_width(&self) -> i32 {
		self.state.borrow().width
	}

	//==============================================================================
	/// 세로 크기 반환.
	///
	/// # 돌려줌
	/// 세로 크기. (픽셀, destroy 뒤에는 0)
	//==============================================================================
	pub fn get_height(&self) -> i32 {
		self.state.borrow().height
	}
}

impl RenderTargetState {
	//==============================================================================
	/// 크기 변경. (RenderTarget::resize 의 몸통, 같은 크기면 무시, 다르면 리소스 재생성)
	//==============================================================================
	fn resize(&mut self, gl: &GlContext, width: i32, height: i32) -> Result<(), String> {
		if width == self.width && height == self.height {
			return Ok(());
		}

		self.destroy(gl);
		let previous_framebuffer = read_framebuffer_binding(gl);
		let create_result = self.create_resources(gl, width, height);
		if create_result.is_err() {
			self.destroy(gl);
		}
		unsafe {
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, previous_framebuffer);
		}
		self.refresh_color_images();
		create_result
	}

	//==============================================================================
	/// 살아 있는 그림에 지금 텍스처와 크기 걸기. (짓거나 지운 뒤 부른다)
	//==============================================================================
	fn refresh_color_images(&self) {
		for (attachment_index, color_image) in self.color_image_list.iter().enumerate() {
			if let Some(color_image) = color_image {
				let color_texture = self.color_texture_list.get(attachment_index).copied();
				let serial = if color_texture.is_some() {
					self.resource_serial
				}
				else {
					0
				};
				color_image.set_render_target_texture(color_texture, serial, self.width as u32, self.height as u32);
			}
		}
	}

	//==============================================================================
	/// 깊이 어태치먼트의 내부 포맷. (use_stencil 이면 DEPTH24_STENCIL8, 아니면 depth_bits 의 깊이 포맷)
	//==============================================================================
	fn read_depth_internal_format(&self) -> u32 {
		if self.use_stencil {
			glow::DEPTH24_STENCIL8
		}
		else if self.depth_bits == 24 {
			glow::DEPTH_COMPONENT24
		}
		else {
			glow::DEPTH_COMPONENT16
		}
	}

	//==============================================================================
	/// 리소스 짓기. (resize 의 몸통, 짓는 대로 필드에 담아 중간에 실패해도 destroy 로 지울 수 있다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `width`: 가로 크기. (픽셀)
	/// - `height`: 세로 크기. (픽셀)
	///
	/// # 돌려줌
	/// 다 지었으면 Ok. GL 객체를 못 만들면 Err(GL 의 오류 글).
	//==============================================================================
	fn create_resources(&mut self, gl: &GlContext, width: i32, height: i32) -> Result<(), String> {
		self.resource_serial = NEXT_RESOURCE_SERIAL.fetch_add(1, Ordering::Relaxed);
		let internal_format = if self.use_float_color {
			glow::RGBA16F
		}
		else {
			glow::RGBA8
		};
		let depth_renderbuffer_format = self.read_depth_internal_format();
		let depth_attachment_point = if self.use_stencil { glow::DEPTH_STENCIL_ATTACHMENT } else { glow::DEPTH_ATTACHMENT };

		// 멀티샘플 프레임버퍼. (컬러 렌더버퍼 개수만큼과 깊이 렌더버퍼, 완성되지 않으면 지우고 멀티샘플 없이)
		let multisample_depth_format = if self.use_depth_texture && !self.use_stencil {
			glow::DEPTH_COMPONENT24
		}
		else {
			depth_renderbuffer_format
		};
		let format_list = if self.use_depth {
			vec![internal_format, multisample_depth_format]
		}
		else {
			vec![internal_format]
		};
		let mut sample_count = RenderTarget::read_supported_sample_count(gl, self.requested_sample_count, &format_list);
		if sample_count > 0 {
			unsafe {
				let multisample_framebuffer = crate::core::glstatecache::create_framebuffer(gl)?;
				crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(multisample_framebuffer));
				self.multisample_framebuffer = Some(multisample_framebuffer);
				let mut multisample_draw_buffer_list = Vec::new();
				for attachment_index in 0..self.color_attachment_count {
					let color_renderbuffer = gl.create_renderbuffer()?;
					gl.bind_renderbuffer(glow::RENDERBUFFER, Some(color_renderbuffer));
					gl.renderbuffer_storage_multisample(glow::RENDERBUFFER, sample_count, internal_format, width, height);
					let attachment_point = glow::COLOR_ATTACHMENT0 + attachment_index as u32;
					gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, attachment_point, glow::RENDERBUFFER, Some(color_renderbuffer));
					self.multisample_color_renderbuffer_list.push(color_renderbuffer);
					multisample_draw_buffer_list.push(attachment_point);
				}
				if self.color_attachment_count > 1 {
					gl.draw_buffers(&multisample_draw_buffer_list);
				}
				if self.use_depth {
					let multisample_depth_renderbuffer = gl.create_renderbuffer()?;
					gl.bind_renderbuffer(glow::RENDERBUFFER, Some(multisample_depth_renderbuffer));
					gl.renderbuffer_storage_multisample(glow::RENDERBUFFER, sample_count, multisample_depth_format, width, height);
					gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, depth_attachment_point, glow::RENDERBUFFER, Some(multisample_depth_renderbuffer));
					self.multisample_depth_renderbuffer = Some(multisample_depth_renderbuffer);
				}
				gl.bind_renderbuffer(glow::RENDERBUFFER, None);
				// 받는 수를 물을 수 없는 데스크탑 GL 은 청한 수보다 크게 지을 수 있어 실제 수를 읽는다. (웹은 고른 수 그대로 짓는다)
				#[cfg(not(target_arch = "wasm32"))]
				{
					gl.bind_renderbuffer(glow::RENDERBUFFER, self.multisample_color_renderbuffer_list.first().copied());
					sample_count = sample_count.max(gl.get_renderbuffer_parameter_i32(glow::RENDERBUFFER, glow::RENDERBUFFER_SAMPLES));
					gl.bind_renderbuffer(glow::RENDERBUFFER, None);
				}
				if gl.check_framebuffer_status(glow::FRAMEBUFFER) != glow::FRAMEBUFFER_COMPLETE {
					self.destroy_multisample(gl);
					sample_count = 0;
				}
			}
		}
		self.sample_count = sample_count;

		unsafe {
			let framebuffer = crate::core::glstatecache::create_framebuffer(gl)?;
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(framebuffer));
			self.framebuffer = Some(framebuffer);

			// 컬러 어태치먼트. (개수만큼 텍스처 생성, 실수 컬러는 RGBA16F)
			let component_type = if self.use_float_color {
				glow::HALF_FLOAT
			}
			else {
				glow::UNSIGNED_BYTE
			};
			let mut draw_buffer_list = Vec::new();
			for attachment_index in 0..self.color_attachment_count {
				let color_texture = crate::core::glstatecache::create_texture(gl)?;
				self.color_texture_list.push(color_texture);
				crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(color_texture));
				gl.tex_image_2d(glow::TEXTURE_2D, 0, internal_format as i32, width, height, 0, glow::RGBA, component_type, glow::PixelUnpackData::Slice(None));
				gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
				gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
				gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
				gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
				let attachment_point = glow::COLOR_ATTACHMENT0 + attachment_index as u32;
				gl.framebuffer_texture_2d(glow::FRAMEBUFFER, attachment_point, glow::TEXTURE_2D, Some(color_texture), 0);
				draw_buffer_list.push(attachment_point);
			}
			if self.color_attachment_count > 1 {
				gl.draw_buffers(&draw_buffer_list);
			}

			// 깊이 어태치먼트. (텍스처, 이후 패스에서 샘플링 가능 / 렌더버퍼, 깊이 테스트 전용, 멀티샘플이면 깊이 시험은 멀티샘플 쪽이 맡아 렌더버퍼는 짓지 않는다)
			if self.use_depth && (self.use_depth_texture || sample_count == 0) {
				if self.use_depth_texture {
					let created_depth_texture = crate::core::glstatecache::create_texture(gl)?;
					self.depth_texture = Some(created_depth_texture);
					crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(created_depth_texture));
					let (depth_texture_format, depth_pixel_format, depth_pixel_type) = if self.use_stencil { (glow::DEPTH24_STENCIL8, glow::DEPTH_STENCIL, glow::UNSIGNED_INT_24_8) } else { (glow::DEPTH_COMPONENT24, glow::DEPTH_COMPONENT, glow::UNSIGNED_INT) };
					gl.tex_image_2d(glow::TEXTURE_2D, 0, depth_texture_format as i32, width, height, 0, depth_pixel_format, depth_pixel_type, glow::PixelUnpackData::Slice(None));
					gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
					gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::NEAREST as i32);
					gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
					gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
					gl.framebuffer_texture_2d(glow::FRAMEBUFFER, depth_attachment_point, glow::TEXTURE_2D, Some(created_depth_texture), 0);
				}
				else {
					let created_depth_renderbuffer = gl.create_renderbuffer()?;
					self.depth_renderbuffer = Some(created_depth_renderbuffer);
					gl.bind_renderbuffer(glow::RENDERBUFFER, Some(created_depth_renderbuffer));
					gl.renderbuffer_storage(glow::RENDERBUFFER, depth_renderbuffer_format, width, height);
					gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, depth_attachment_point, glow::RENDERBUFFER, Some(created_depth_renderbuffer));
				}
			}
		}
		self.width = width;
		self.height = height;
		Ok(())
	}

	//==============================================================================
	/// 파괴. (RenderTarget::destroy 의 몸통, 크기를 0 으로 되돌린다)
	//==============================================================================
	fn destroy(&mut self, gl: &GlContext) {
		unsafe {
			if let Some(framebuffer) = self.framebuffer.take() {
				crate::core::glstatecache::delete_framebuffer(gl, framebuffer);
			}
			for color_texture in self.color_texture_list.drain(..) {
				crate::core::glstatecache::delete_texture(gl, color_texture);
			}
			if let Some(depth_renderbuffer) = self.depth_renderbuffer.take() {
				gl.delete_renderbuffer(depth_renderbuffer);
			}
			if let Some(depth_texture) = self.depth_texture.take() {
				crate::core::glstatecache::delete_texture(gl, depth_texture);
			}
		}
		self.destroy_multisample(gl);
		self.width = 0;
		self.height = 0;
		self.refresh_color_images();
	}

	//==============================================================================
	/// 멀티샘플 프레임버퍼와 렌더버퍼 지우기.
	//==============================================================================
	fn destroy_multisample(&mut self, gl: &GlContext) {
		unsafe {
			if let Some(multisample_framebuffer) = self.multisample_framebuffer.take() {
				crate::core::glstatecache::delete_framebuffer(gl, multisample_framebuffer);
			}
			for color_renderbuffer in self.multisample_color_renderbuffer_list.drain(..) {
				gl.delete_renderbuffer(color_renderbuffer);
			}
			if let Some(multisample_depth_renderbuffer) = self.multisample_depth_renderbuffer.take() {
				gl.delete_renderbuffer(multisample_depth_renderbuffer);
			}
		}
		self.sample_count = 0;
	}
}

//==============================================================================
/// 실수 색 값을 바이트로. (0 ~ 1 로 자르고 255 를 곱해 반올림, NaN 은 0, 원본 readPixels 와 같은 셈)
//==============================================================================
fn convert_float_color_to_byte(value: f32) -> u8 {
	if value.is_nan() {
		return 0;
	}
	(f64::from(value).clamp(0.0, 1.0) * 255.0 + 0.5).floor() as u8
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::core::imagetexturecache::fake_gl::{self, FakeGlObject};

	//==============================================================================
	/// 살아 있는 가짜 GL 텍스처, 프레임버퍼, 렌더버퍼 수.
	//==============================================================================
	fn read_live_counts() -> [usize; 3] {
		[fake_gl::get_live_count(FakeGlObject::Texture), fake_gl::get_live_count(FakeGlObject::Framebuffer), fake_gl::get_live_count(FakeGlObject::Renderbuffer)]
	}

	//==============================================================================
	/// 짓다가 실패하면 그때까지 지은 GL 객체를 지운다. (new 와 resize, 크기는 0 이라 다시 resize 로 지을 수 있다)
	//==============================================================================
	#[test]
	fn failed_resize_deletes_created_objects() {
		let gl = fake_gl::create_context();
		fake_gl::fail_after(FakeGlObject::Texture, 1);
		let options = RenderTargetOptions {
			color_attachment_count: 2,
			..Default::default()
		};
		assert!(RenderTarget::new(GlContext::from_context(&gl), 64, 32, true, Some(options)).is_err());
		assert_eq!(read_live_counts(), [0, 0, 0]);

		let gl = fake_gl::create_context();
		let mut render_target = RenderTarget::new(GlContext::from_context(&gl), 64, 32, true, None).expect("render target");
		assert_eq!(read_live_counts(), [1, 1, 1]);
		fake_gl::fail_after(FakeGlObject::Renderbuffer, 0);
		assert!(render_target.resize(GlContext::from_context(&gl), 128, 64).is_err());
		assert_eq!(read_live_counts(), [0, 0, 0]);
		assert_eq!(render_target.get_width(), 0);
		fake_gl::fail_after(FakeGlObject::Renderbuffer, u32::MAX);
		render_target.resize(GlContext::from_context(&gl), 128, 64).expect("resize");
		assert_eq!(read_live_counts(), [1, 1, 1]);
		render_target.destroy(GlContext::from_context(&gl));
		assert_eq!(read_live_counts(), [0, 0, 0]);
	}

	//==============================================================================
	/// 버리기를 켜지 않으면 풀기 뒤에도 첨부를 버리지 않는다. (기본, 실기기에서 invalidateFramebuffer 이득이 0 이고 거꾸로 비쌌다, 원본 resolve 와 같게)
	//==============================================================================
	#[test]
	fn resolve_does_not_invalidate_attachments() {
		let gl = fake_gl::create_context();
		let render_target = RenderTarget::new(GlContext::from_context(&gl), 64, 32, true, None).expect("render target");
		render_target.resolve(GlContext::from_context(&gl));
		assert!(fake_gl::take_invalidated_attachment_list().is_empty());

		let options = RenderTargetOptions {
			sample_count: 4,
			..Default::default()
		};
		let multisample_render_target = RenderTarget::new(GlContext::from_context(&gl), 64, 32, true, Some(options)).expect("multisample render target");
		multisample_render_target.resolve(GlContext::from_context(&gl));
		assert!(fake_gl::take_invalidated_attachment_list().is_empty());

		// 남기라고 해도 같다.
		render_target.resolve_with_attachment_kept(GlContext::from_context(&gl), true);
		multisample_render_target.resolve_with_attachment_kept(GlContext::from_context(&gl), true);
		assert!(fake_gl::take_invalidated_attachment_list().is_empty());
	}

	//==============================================================================
	/// 버리기를 켜면 푼 색(과 깊이 텍스처로 풀었으면 깊이)만 READ_FRAMEBUFFER 에서 버리고, 남기라고 하면 버리지 않는다. (가짜 GL 은 2.1 에 GL_ARB_invalidate_subdata)
	//==============================================================================
	#[test]
	fn resolve_discards_multisample_when_enabled() {
		let gl = fake_gl::create_context();
		let options = RenderTargetOptions {
			sample_count: 4,
			color_attachment_count: 2,
			..Default::default()
		};
		let mut render_target = RenderTarget::new(GlContext::from_context(&gl), 64, 32, true, Some(options)).expect("multisample render target");
		assert_eq!(render_target.get_sample_count(), 4);
		render_target.set_multisample_discarded_after_resolve(true);
		assert!(render_target.is_multisample_discarded_after_resolve());
		render_target.resolve(GlContext::from_context(&gl));
		assert_eq!(fake_gl::take_invalidated_attachment_list(), vec![(glow::READ_FRAMEBUFFER, vec![glow::COLOR_ATTACHMENT0, glow::COLOR_ATTACHMENT0 + 1])]);
		render_target.resolve_with_attachment_kept(GlContext::from_context(&gl), true);
		assert!(fake_gl::take_invalidated_attachment_list().is_empty());

		let depth_texture_options = RenderTargetOptions {
			sample_count: 4,
			use_depth_texture: true,
			..Default::default()
		};
		let mut depth_texture_render_target = RenderTarget::new(GlContext::from_context(&gl), 64, 32, true, Some(depth_texture_options)).expect("depth texture render target");
		depth_texture_render_target.set_multisample_discarded_after_resolve(true);
		depth_texture_render_target.resolve(GlContext::from_context(&gl));
		assert_eq!(fake_gl::take_invalidated_attachment_list(), vec![(glow::READ_FRAMEBUFFER, vec![glow::COLOR_ATTACHMENT0, glow::DEPTH_ATTACHMENT])]);
	}

	//==============================================================================
	/// 표본 수를 바꿔 다시 지으면 같은 크기와 옵션으로 새 GL 객체를 짓고 앞의 것을 지우며, 버리기 설정은 남는다.
	//==============================================================================
	#[test]
	fn rebuild_with_sample_count_keeps_size_and_options() {
		let gl = fake_gl::create_context();
		let options = RenderTargetOptions {
			use_float_color: true,
			depth_bits: 24,
			..Default::default()
		};
		let mut render_target = RenderTarget::new(GlContext::from_context(&gl), 64, 32, true, Some(options)).expect("render target");
		render_target.set_multisample_discarded_after_resolve(true);
		let first_serial = render_target.get_resource_serial();
		assert_eq!(read_live_counts(), [1, 1, 1]);
		render_target.rebuild_with_sample_count(GlContext::from_context(&gl), 64, 32, 4).expect("rebuild");
		assert_eq!((render_target.get_width(), render_target.get_height(), render_target.get_sample_count(), render_target.get_depth_bits()), (64, 32, 4, 24));
		assert!(render_target.get_use_float_color() && render_target.is_multisample_discarded_after_resolve());
		assert_ne!(render_target.get_resource_serial(), first_serial);
		// 해상도 판 (텍스처 하나, 프레임버퍼 하나) + 멀티샘플 (프레임버퍼 하나, 색과 깊이 렌더버퍼 둘)
		assert_eq!(read_live_counts(), [1, 2, 2]);
		render_target.rebuild_with_sample_count(GlContext::from_context(&gl), 64, 32, 0).expect("rebuild without multisample");
		assert_eq!(render_target.get_sample_count(), 0);
		assert_eq!(read_live_counts(), [1, 1, 1]);
		render_target.destroy(GlContext::from_context(&gl));
		assert_eq!(read_live_counts(), [0, 0, 0]);
	}
}
