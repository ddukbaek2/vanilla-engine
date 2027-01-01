//==============================================================================
//! 엔진 화면 판. (실행 중 화면 MSAA, 원본 core/graphic/screenframebuffer.js)
//! - 멀티샘플 색 렌더버퍼와 깊이 스텐실 렌더버퍼를 붙인 프레임 버퍼다. 엔진은 프레임 첫머리에 이것을 묶고 한 프레임을 다 그린 뒤 창(캔버스)에 블릿으로 푼다.
//!   (크롬 DrawingBuffer 가 antialias 캔버스를 멀티샘플 판에 그리고 내기 전에 푸는 것과 같은 꼴이라 같은 표본 수면 화면이 같다)
//! - 화면 판이 있는 동안 상태 캐시가 기본 프레임 버퍼를 가상화한다. bind_framebuffer(None) 은 화면 판을 묶고, 묶음 읽기는 None 으로 답하고,
//!   화면 판을 읽는 호출(read_pixels, copy_tex_image_2d 같은 것)은 그 영역을 먼저 같은 형식의 판에 풀어 읽는다. (glstatecache 의 화면 판 절)
//! - 바라는 표본 수가 창(캔버스)의 표본 수와 같으면(둘 다 2 보다 작은 것 포함) 판을 짓지 않고 창에 바로 그린다. 표본 수나 크기가 바뀌면 다음 프레임 첫머리에 다시 짓는다.
//!   (데스크탑 창은 처음 품질 값의 표본 수로 지어 기본 화면이 창 MSAA 그대로다. 맥 GL 은 같은 4 표본이어도 창과 멀티샘플 렌더버퍼의 가장자리 화소가 달라서다, 웹 캔버스는 원본처럼 antialias 없이 짓는다)
//! - 창이 멀티샘플이 아니면 색 형식을 창의 색 형식(알파가 있으면 RGBA8, 없으면 RGB8)과 같게 지어 블릿 한 번으로 푼다. 창이 8 비트 색이 아니면 RGBA8 로 짓고 두 번 블릿으로 푼다.
//! - 창이 멀티샘플이면 블릿으로 넣을 수 없어(멀티샘플 그리기 대상은 블릿이 안 된다) 판을 텍스처로 푼 뒤 화면을 덮는 삼각형 하나로 그려 얹는다. (화소마다 표본이 같은 색이라 창이 풀어도 값이 그대로다)
//==============================================================================
use std::cell::RefCell;
use std::rc::Rc;

use crate::core::glcontext::GlContext;
use crate::core::graphic::{GlFramebuffer, GlTexture, GlVertexArray};
use crate::core::graphicsdevice::{BlitDescriptor, MipmapFilter, RenderTargetAttachment, RenderTargetDescriptor, ResolveDescriptor, SamplerDescriptor, SurfaceDescriptor, SurfaceHandle, TextureDescriptor, TextureFormat, WrapMode};
use crate::core::qualitysettings::ScreenMsaaResolvePath;
use crate::core::reachableprogram::ReachablePrograms;
use crate::core::samplecount::{choose_sample_count, read_supported_sample_count_list};
use crate::core::shaderprogram::ShaderProgram;

//==============================================================================
// 전역 상수 목록.
//==============================================================================
/// 판을 처음 지은 뒤 비우는 색. (Graphic::apply_settings 가 프레임마다 비우는 색과 같다)
const SCREEN_CLEAR_COLOR: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
/// 멀티샘플 창에 얹는 버텍스 셰이더. (화면을 덮는 삼각형 하나, 정점 버퍼 없이 gl_VertexID 로)
const COMPOSITE_VERTEX_SHADER_SOURCE: &str = "#version 300 es\nvoid main() {\n\tvec2 position = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2)) * 2.0 - 1.0;\n\tgl_Position = vec4(position, 0.0, 1.0);\n}\n";
/// 멀티샘플 창에 얹는 프래그먼트 셰이더. (같은 자리의 텍셀을 그대로, 유닛 0)
const COMPOSITE_FRAGMENT_SHADER_SOURCE: &str = "#version 300 es\nprecision highp float;\nuniform highp sampler2D screenTexture;\nout vec4 outputColor;\nvoid main() {\n\toutputColor = texelFetch(screenTexture, ivec2(gl_FragCoord.xy), 0);\n}\n";
/// 얹는 동안 끄는 기능. (그 앞 상태를 읽어 두었다가 되돌린다)
const COMPOSITE_DISABLED_CAPABILITY_LIST: [u32; 7] = [glow::BLEND, glow::DEPTH_TEST, glow::STENCIL_TEST, glow::SCISSOR_TEST, glow::CULL_FACE, glow::SAMPLE_ALPHA_TO_COVERAGE, glow::SAMPLE_COVERAGE];

//==============================================================================
/// 화면 판을 푸는 판. (화면 판 읽기와 두 번 블릿 풀기가 같이 쓴다, 상태 캐시의 읽기 풀기 함수가 빌린다)
//==============================================================================
struct ScreenResolveTarget {
	/// 화면 판. (없으면 None)
	screen_framebuffer: Option<GlFramebuffer>,
	/// 화면 판 너비. (픽셀)
	screen_width: i32,
	/// 화면 판 높이. (픽셀)
	screen_height: i32,
	/// 색 형식. (화면 판과 같다)
	color_format: TextureFormat,
	/// 푸는 판. (처음 쓸 때 짓는다)
	resolve_framebuffer: Option<GlFramebuffer>,
	/// 푸는 판의 색 텍스처. (멀티샘플 창에 얹을 때 읽는다)
	resolve_texture: Option<GlTexture>,
	/// 푸는 판 너비. (픽셀)
	resolve_width: i32,
	/// 푸는 판 높이. (픽셀)
	resolve_height: i32,
}

impl ScreenResolveTarget {
	//==============================================================================
	/// 푸는 판 읽기. (없거나 크기가 다르면 짓는다, 못 지으면 None)
	//==============================================================================
	fn ensure_resolve_framebuffer(&mut self, gl: &GlContext) -> Option<GlFramebuffer> {
		if self.resolve_framebuffer.is_some() && self.resolve_width == self.screen_width && self.resolve_height == self.screen_height {
			return self.resolve_framebuffer;
		}
		self.destroy(gl);
		let previous_draw_framebuffer = read_draw_framebuffer(gl);
		let resolve_texture = create_color_texture(gl, self.color_format, self.screen_width, self.screen_height).ok()?;
		self.resolve_texture = Some(resolve_texture);
		let create_result = gl.create_device_render_target(&RenderTargetDescriptor { label: "ScreenResolve", colors: &[Some(RenderTargetAttachment::new_plane(resolve_texture))], depth_stencil: None, resolve_source: self.screen_framebuffer });
		let Ok(resolve_framebuffer) = create_result else {
			self.destroy(gl);
			return None;
		};
		self.resolve_framebuffer = Some(resolve_framebuffer);
		let check_result = gl.check_device_render_target(resolve_framebuffer);
		unsafe {
			crate::core::glstatecache::bind_framebuffer(gl, glow::DRAW_FRAMEBUFFER, previous_draw_framebuffer);
		}
		self.resolve_width = self.screen_width;
		self.resolve_height = self.screen_height;
		if check_result.is_err() {
			self.destroy(gl);
			return None;
		}
		self.resolve_framebuffer
	}

	//==============================================================================
	/// 화면 판의 한 영역을 푸는 판에 풀기. (상태 캐시의 읽기 풀기, 읽기 묶음이 화면 판일 때 부른다, 그리기 묶음과 가위는 되돌린다)
	//==============================================================================
	fn resolve_region(&mut self, gl: &GlContext, x: i32, y: i32, width: i32, height: i32) -> Option<GlFramebuffer> {
		self.screen_framebuffer?;
		let resolve_framebuffer = self.ensure_resolve_framebuffer(gl)?;
		let left = x.clamp(0, self.screen_width);
		let bottom = y.clamp(0, self.screen_height);
		let right = x.saturating_add(width.max(0)).clamp(0, self.screen_width);
		let top = y.saturating_add(height.max(0)).clamp(0, self.screen_height);
		if right <= left || top <= bottom {
			return Some(resolve_framebuffer);
		}
		unsafe {
			let previous_draw_framebuffer = read_draw_framebuffer(gl);
			let is_scissor_test_enabled = crate::core::glstatecache::is_enabled(gl, glow::SCISSOR_TEST);
			if is_scissor_test_enabled {
				crate::core::glstatecache::disable(gl, glow::SCISSOR_TEST);
			}
			crate::core::glstatecache::bind_exact_framebuffer(gl, glow::DRAW_FRAMEBUFFER, Some(resolve_framebuffer));
			gl.blit_device_target(&BlitDescriptor::new_color(self.screen_framebuffer, [left, bottom, right, top], Some(resolve_framebuffer), [left, bottom, right, top]));
			crate::core::glstatecache::bind_framebuffer(gl, glow::DRAW_FRAMEBUFFER, previous_draw_framebuffer);
			if is_scissor_test_enabled {
				crate::core::glstatecache::enable(gl, glow::SCISSOR_TEST);
			}
		}
		Some(resolve_framebuffer)
	}

	//==============================================================================
	/// 푸는 판 지우기.
	//==============================================================================
	fn destroy(&mut self, gl: &GlContext) {
		if let Some(resolve_framebuffer) = self.resolve_framebuffer.take() {
			gl.delete_device_render_target(resolve_framebuffer);
		}
		if let Some(resolve_texture) = self.resolve_texture.take() {
			gl.delete_device_texture(resolve_texture);
		}
		self.resolve_width = 0;
		self.resolve_height = 0;
	}
}

//==============================================================================
/// 엔진 화면 판. (Graphic 이 쥔다, 원본 ScreenFramebuffer)
//==============================================================================
pub(crate) struct ScreenFramebuffer {
	/// 프레임 끝 뒤에도 그린 것을 남길지. (Graphic 의 preserve_drawing_buffer)
	is_drawing_buffer_preserved: bool,
	/// 바라는 표본 수. (품질 항목 screen_msaa_sample_count)
	requested_sample_count: i32,
	/// 화면 판. (표본 수가 2 보다 작으면 None)
	framebuffer: Option<GlFramebuffer>,
	/// 창(캔버스) 기본 프레임 버퍼의 표본 수. (바라는 수가 이것과 같으면 판 없이 창에 그린다)
	canvas_sample_count: i32,
	/// 멀티샘플 색 렌더버퍼. (표본 수가 2 이상일 때)
	color_renderbuffer: Option<SurfaceHandle>,
	/// 판의 색과 깊이 스텐실 포맷이 모두 받는 표본 수. (빈 목록이면 아직 못 읽었다, 색은 RGB8 로 묻는다, RGBA8 판도 같은 수를 받는다)
	supported_sample_count_list: RefCell<Vec<i32>>,
	/// 멀티샘플이 아닌 판의 색 텍스처. (멀티샘플 창에서 표본 수를 2 보다 작게 바랄 때)
	color_texture: Option<GlTexture>,
	/// 깊이 스텐실 렌더버퍼. (판과 같은 표본 수)
	depth_stencil_renderbuffer: Option<SurfaceHandle>,
	/// 판 너비. (픽셀)
	width: i32,
	/// 판 높이. (픽셀)
	height: i32,
	/// 지은 판의 실제 표본 수. (판이 없으면 0)
	sample_count: i32,
	/// 판을 지을 때 바란 표본 수. (기기가 더 많은 표본으로 지어도 다시 짓지 않게 이것과 견준다)
	built_requested_sample_count: i32,
	/// 지은 뒤 아직 비우지 않았는지.
	is_clear_pending: bool,
	/// 푸는 판. (상태 캐시의 읽기 풀기 함수와 같이 쓴다)
	resolve_target: Rc<RefCell<ScreenResolveTarget>>,
	/// 창에 푸는 길.
	resolve_path: ScreenMsaaResolvePath,
	/// 창 색 형식을 읽었는지.
	is_canvas_format_known: bool,
	/// 판을 짓지 못한 것을 알렸는지. (한 번만 알린다)
	is_build_failure_reported: bool,
	/// 멀티샘플 창에 얹는 프로그램. (처음 얹을 때 짓는다)
	composite_program: Option<ShaderProgram>,
	/// 멀티샘플 창에 얹을 때 묶는 빈 버텍스 어레이. (코어 프로파일은 버텍스 어레이 없이 그리지 못한다)
	composite_vertex_array: Option<GlVertexArray>,
}

impl ScreenFramebuffer {
	//==============================================================================
	/// 처음 쓸 때 짓는 프로그램을 셰이더 적기에 알리기. (Graphic 을 지을 때 부른다, 창이 멀티샘플인지는 기계와 품질이 정한다)
	//==============================================================================
	pub(crate) fn note_reachable_programs(programs: &ReachablePrograms) {
		programs.add("ScreenFramebuffer/composite", COMPOSITE_VERTEX_SHADER_SOURCE, COMPOSITE_FRAGMENT_SHADER_SOURCE);
	}

	//==============================================================================
	/// 생성. (판은 첫 begin_frame 에서 짓는다)
	///
	/// # 인자
	/// - `is_drawing_buffer_preserved`: 프레임 끝 뒤에도 그린 것을 남길지.
	/// - `requested_sample_count`: 바라는 표본 수.
	/// - `canvas_sample_count`: 창(캔버스) 기본 프레임 버퍼의 표본 수.
	//==============================================================================
	pub(crate) fn new(is_drawing_buffer_preserved: bool, requested_sample_count: i32, canvas_sample_count: i32) -> ScreenFramebuffer {
		ScreenFramebuffer {
			is_drawing_buffer_preserved,
			requested_sample_count,
			framebuffer: None,
			canvas_sample_count,
			supported_sample_count_list: RefCell::new(Vec::new()),
			color_renderbuffer: None,
			color_texture: None,
			depth_stencil_renderbuffer: None,
			width: 0,
			height: 0,
			sample_count: 0,
			built_requested_sample_count: 0,
			is_clear_pending: false,
			resolve_target: Rc::new(RefCell::new(ScreenResolveTarget {
				screen_framebuffer: None,
				screen_width: 0,
				screen_height: 0,
				color_format: TextureFormat::Rgba8Unorm,
				resolve_framebuffer: None,
				resolve_texture: None,
				resolve_width: 0,
				resolve_height: 0,
			})),
			resolve_path: ScreenMsaaResolvePath::None,
			is_canvas_format_known: false,
			is_build_failure_reported: false,
			composite_program: None,
			composite_vertex_array: None,
		}
	}

	//==============================================================================
	/// 바라는 표본 수 정하기. (다음 begin_frame 에서 걸린다)
	//==============================================================================
	pub(crate) fn set_requested_sample_count(&mut self, sample_count: i32) {
		self.requested_sample_count = sample_count;
	}

	//==============================================================================
	/// 바라는 표본 수를 기기가 받는 수로 맞춘 값. (2 보다 작으면 0, 받는 수 가운데 바라는 수보다 크거나 같은 가장 작은 것, 없으면 가장 큰 것)
	//==============================================================================
	pub(crate) fn read_limited_sample_count(&self, gl: &GlContext) -> i32 {
		if self.requested_sample_count < 2 {
			return 0;
		}
		let mut supported_sample_count_list = self.supported_sample_count_list.borrow_mut();
		if supported_sample_count_list.is_empty() {
			*supported_sample_count_list = read_supported_sample_count_list(gl, &[glow::RGB8, glow::DEPTH24_STENCIL8]);
		}
		choose_sample_count(self.requested_sample_count, &supported_sample_count_list)
	}

	//==============================================================================
	/// 지금 화면의 표본 수. (판이 있으면 그 판의 실제 표본 수, 없으면 창에 바로 그리니 창의 표본 수, 멀티샘플이 아니면 0)
	//==============================================================================
	pub(crate) fn get_sample_count(&self) -> i32 {
		if self.framebuffer.is_some() {
			return self.sample_count;
		}
		if self.canvas_sample_count >= 2 {
			self.canvas_sample_count
		}
		else {
			0
		}
	}

	//==============================================================================
	/// 판이 있는지.
	//==============================================================================
	pub(crate) fn has_framebuffer(&self) -> bool {
		self.framebuffer.is_some()
	}

	//==============================================================================
	/// 창에 푸는 길.
	//==============================================================================
	pub(crate) fn get_resolve_path(&self) -> ScreenMsaaResolvePath {
		if self.framebuffer.is_none() {
			return ScreenMsaaResolvePath::None;
		}
		self.resolve_path
	}

	//==============================================================================
	/// 프레임 시작. (크기나 표본 수가 바뀌었으면 다시 짓고 판을 묶는다, 표본 수가 2 보다 작으면 판을 지우고 창을 묶는다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `width`: 드로잉 버퍼 너비. (픽셀)
	/// - `height`: 드로잉 버퍼 높이. (픽셀)
	//==============================================================================
	pub(crate) fn begin_frame(&mut self, gl: &GlContext, width: i32, height: i32) {
		let sample_count = self.read_limited_sample_count(gl);
		let is_canvas_matched = if sample_count < 2 {
			self.canvas_sample_count < 2
		}
		else {
			sample_count == self.canvas_sample_count
		};
		if is_canvas_matched || width <= 0 || height <= 0 {
			if self.framebuffer.is_some() {
				self.destroy_framebuffer(gl);
				unsafe {
					crate::core::glstatecache::bind_exact_framebuffer(gl, glow::FRAMEBUFFER, None);
				}
			}
			return;
		}
		if self.framebuffer.is_none() || width != self.width || height != self.height || sample_count != self.built_requested_sample_count {
			self.destroy_framebuffer(gl);
			self.build_framebuffer(gl, width, height, sample_count);
		}
		let Some(framebuffer) = self.framebuffer else {
			return;
		};
		unsafe {
			crate::core::glstatecache::bind_exact_framebuffer(gl, glow::FRAMEBUFFER, Some(framebuffer));
		}
		if self.is_clear_pending {
			self.is_clear_pending = false;
			self.clear_framebuffer(gl, true);
		}
		else if !self.is_drawing_buffer_preserved {
			// 남기지 않는 화면은 크롬처럼 프레임마다 깊이와 스텐실도 비운다. (색은 Graphic::apply_settings 가 비운다)
			self.clear_framebuffer(gl, false);
		}
	}

	//==============================================================================
	/// 프레임 끝. (판을 창에 풀고 다시 판을 묶는다, 묶음은 Graphic 이 먼저 내보낸다)
	//==============================================================================
	pub(crate) fn present(&mut self, gl: &GlContext) {
		let Some(framebuffer) = self.framebuffer else {
			return;
		};
		if self.canvas_sample_count >= 2 {
			self.composite_to_multisampled_canvas(gl, framebuffer);
			return;
		}
		let rect = [0, 0, self.width, self.height];
		let size = [self.width as u32, self.height as u32];
		unsafe {
			let is_scissor_test_enabled = crate::core::glstatecache::is_enabled(gl, glow::SCISSOR_TEST);
			if is_scissor_test_enabled {
				crate::core::glstatecache::disable(gl, glow::SCISSOR_TEST);
			}
			let mut resolved_framebuffer = None;
			if self.resolve_path == ScreenMsaaResolvePath::TwoPass {
				let resolve_framebuffer = self.resolve_target.borrow_mut().ensure_resolve_framebuffer(gl);
				if let Some(resolve_framebuffer) = resolve_framebuffer {
					crate::core::glstatecache::bind_exact_framebuffer(gl, glow::READ_FRAMEBUFFER, Some(framebuffer));
					crate::core::glstatecache::bind_exact_framebuffer(gl, glow::DRAW_FRAMEBUFFER, Some(resolve_framebuffer));
					gl.resolve_device_target(&ResolveDescriptor::new_color(framebuffer, Some(resolve_framebuffer), size));
					resolved_framebuffer = Some(resolve_framebuffer);
				}
			}
			crate::core::glstatecache::bind_exact_framebuffer(gl, glow::READ_FRAMEBUFFER, resolved_framebuffer.or(Some(framebuffer)));
			crate::core::glstatecache::bind_exact_framebuffer(gl, glow::DRAW_FRAMEBUFFER, None);
			match resolved_framebuffer {
				Some(_) => {
					gl.blit_exact_device_target(&BlitDescriptor::new_color(resolved_framebuffer, rect, None, rect));
				}
				None => {
					gl.resolve_exact_device_target(&ResolveDescriptor::new_color(framebuffer, None, size));
				}
			}
			crate::core::glstatecache::bind_exact_framebuffer(gl, glow::FRAMEBUFFER, Some(framebuffer));
			if is_scissor_test_enabled {
				crate::core::glstatecache::enable(gl, glow::SCISSOR_TEST);
			}
		}
	}

	//==============================================================================
	/// 멀티샘플 창에 얹기. (멀티샘플 판이면 먼저 푸는 판에 풀고, 그 텍스처를 화면을 덮는 삼각형으로 그린다, 건드린 기능과 뷰포트와 색 마스크는 되돌린다)
	//==============================================================================
	fn composite_to_multisampled_canvas(&mut self, gl: &GlContext, framebuffer: GlFramebuffer) {
		let width = self.width;
		let height = self.height;
		if self.composite_program.is_none() {
			match ShaderProgram::new(gl, COMPOSITE_VERTEX_SHADER_SOURCE, COMPOSITE_FRAGMENT_SHADER_SOURCE) {
				Ok(composite_program) => {
					self.composite_program = Some(composite_program);
				}
				Err(error) => {
					if !self.is_build_failure_reported {
						self.is_build_failure_reported = true;
						eprintln!("Graphic: screen composite program could not be built. ({})", error);
					}
					return;
				}
			}
		}
		if self.composite_vertex_array.is_none() {
			self.composite_vertex_array = gl.create_device_vertex_input(&crate::core::graphicsdevice::VertexInputDescriptor::default()).ok();
		}
		unsafe {
			let capability_state_list = COMPOSITE_DISABLED_CAPABILITY_LIST.map(|capability| crate::core::glstatecache::is_enabled(gl, capability));
			for (capability, is_enabled) in COMPOSITE_DISABLED_CAPABILITY_LIST.iter().zip(capability_state_list.iter()) {
				if *is_enabled {
					crate::core::glstatecache::disable(gl, *capability);
				}
			}
			let color_texture = match self.color_texture {
				Some(color_texture) => {
					Some(color_texture)
				}
				None => {
					let mut resolve_target = self.resolve_target.borrow_mut();
					match resolve_target.ensure_resolve_framebuffer(gl) {
						Some(resolve_framebuffer) => {
							crate::core::glstatecache::bind_exact_framebuffer(gl, glow::READ_FRAMEBUFFER, Some(framebuffer));
							crate::core::glstatecache::bind_exact_framebuffer(gl, glow::DRAW_FRAMEBUFFER, Some(resolve_framebuffer));
							gl.resolve_device_target(&ResolveDescriptor::new_color(framebuffer, Some(resolve_framebuffer), [width as u32, height as u32]));
							resolve_target.resolve_texture
						}
						None => {
							None
						}
					}
				}
			};
			if let (Some(color_texture), Some(composite_program)) = (color_texture, self.composite_program.as_ref()) {
				let mut viewport = [0i32; 4];
				crate::core::glstatecache::get_parameter_i32_slice(gl, glow::VIEWPORT, &mut viewport);
				let color_write_mask = crate::core::glstatecache::get_parameter_bool_array::<4>(gl, glow::COLOR_WRITEMASK);
				crate::core::glstatecache::bind_exact_framebuffer(gl, glow::DRAW_FRAMEBUFFER, None);
				crate::core::glstatecache::viewport(gl, 0, 0, width, height);
				crate::core::glstatecache::color_mask(gl, true, true, true, true);
				composite_program.use_program(gl);
				gl.set_device_vertex_input(self.composite_vertex_array);
				crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
				crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(color_texture));
				crate::core::glstatecache::draw_arrays(gl, glow::TRIANGLES, 0, 3);
				crate::core::glstatecache::color_mask(gl, color_write_mask[0], color_write_mask[1], color_write_mask[2], color_write_mask[3]);
				crate::core::glstatecache::viewport(gl, viewport[0], viewport[1], viewport[2], viewport[3]);
			}
			crate::core::glstatecache::bind_exact_framebuffer(gl, glow::FRAMEBUFFER, Some(framebuffer));
			for (capability, is_enabled) in COMPOSITE_DISABLED_CAPABILITY_LIST.iter().zip(capability_state_list.iter()) {
				if *is_enabled {
					crate::core::glstatecache::enable(gl, *capability);
				}
			}
		}
	}

	//==============================================================================
	/// 판 잊기. (컨텍스트를 잃었을 때, GL 객체는 이미 사라졌으니 지우지 않고 기억만 버린다)
	//==============================================================================
	pub(crate) fn forget(&mut self, gl: &GlContext) {
		crate::core::glstatecache::set_screen_framebuffer(gl, None, None);
		self.framebuffer = None;
		self.color_renderbuffer = None;
		self.color_texture = None;
		self.depth_stencil_renderbuffer = None;
		self.sample_count = 0;
		self.width = 0;
		self.height = 0;
		self.is_canvas_format_known = false;
		self.composite_program = None;
		self.composite_vertex_array = None;
		let mut resolve_target = self.resolve_target.borrow_mut();
		resolve_target.screen_framebuffer = None;
		resolve_target.resolve_framebuffer = None;
		resolve_target.resolve_texture = None;
		resolve_target.resolve_width = 0;
		resolve_target.resolve_height = 0;
	}

	//==============================================================================
	/// 판 지우기. (상태 캐시에서 먼저 떼어 기본 프레임 버퍼 묶기가 다시 창을 묶게 한다)
	//==============================================================================
	pub(crate) fn destroy_framebuffer(&mut self, gl: &GlContext) {
		crate::core::glstatecache::set_screen_framebuffer(gl, None, None);
		if let Some(framebuffer) = self.framebuffer.take() {
			gl.delete_device_render_target(framebuffer);
		}
		if let Some(color_renderbuffer) = self.color_renderbuffer.take() {
			gl.delete_device_surface(color_renderbuffer);
		}
		if let Some(color_texture) = self.color_texture.take() {
			gl.delete_device_texture(color_texture);
		}
		if let Some(depth_stencil_renderbuffer) = self.depth_stencil_renderbuffer.take() {
			gl.delete_device_surface(depth_stencil_renderbuffer);
		}
		self.sample_count = 0;
		let mut resolve_target = self.resolve_target.borrow_mut();
		resolve_target.screen_framebuffer = None;
		resolve_target.destroy(gl);
	}

	//==============================================================================
	/// 판 짓기. (못 지으면 한 번 알리고 판 없이 창에 그린다)
	//==============================================================================
	fn build_framebuffer(&mut self, gl: &GlContext, width: i32, height: i32, sample_count: i32) {
		if !self.is_canvas_format_known {
			self.read_canvas_format(gl);
		}
		let color_format = self.resolve_target.borrow().color_format;
		let build_result = create_screen_framebuffer(gl, width, height, sample_count, color_format);
		match build_result {
			Ok(ScreenAttachment { framebuffer, color_renderbuffer, color_texture, depth_stencil_renderbuffer, sample_count: built_sample_count }) => {
				self.framebuffer = Some(framebuffer);
				self.color_renderbuffer = color_renderbuffer;
				self.color_texture = color_texture;
				self.depth_stencil_renderbuffer = Some(depth_stencil_renderbuffer);
				self.width = width;
				self.height = height;
				self.sample_count = built_sample_count;
				self.built_requested_sample_count = sample_count;
				self.is_clear_pending = true;
				let mut resolve_target = self.resolve_target.borrow_mut();
				resolve_target.screen_framebuffer = Some(framebuffer);
				resolve_target.screen_width = width;
				resolve_target.screen_height = height;
				drop(resolve_target);
				// 멀티샘플 판만 읽기 전에 푼다. (멀티샘플이 아닌 판은 그대로 읽는다)
				let screen_read_resolver: Option<crate::core::glstatecache::ScreenReadResolver> = if self.color_renderbuffer.is_some() {
					let resolve_target = self.resolve_target.clone();
					Some(Rc::new(move |gl: &GlContext, x: i32, y: i32, width: i32, height: i32| resolve_target.borrow_mut().resolve_region(gl, x, y, width, height)))
				}
				else {
					None
				};
				crate::core::glstatecache::set_screen_framebuffer(gl, Some(framebuffer), screen_read_resolver);
			}
			Err(error) => {
				if !self.is_build_failure_reported {
					self.is_build_failure_reported = true;
					eprintln!("Graphic: screen framebuffer could not be built, drawing to the canvas without MSAA. ({})", error);
				}
			}
		}
	}

	//==============================================================================
	/// 창 색 형식 읽기. (화면 판이 없을 때 부른다, 8 비트 색이면 같은 형식으로 블릿 한 번, 아니면 RGBA8 로 두 번)
	//==============================================================================
	fn read_canvas_format(&mut self, gl: &GlContext) {
		self.is_canvas_format_known = true;
		let canvas_format = gl.read_device_target_signature(None).colors[0];
		let mut resolve_target = self.resolve_target.borrow_mut();
		resolve_target.color_format = if canvas_format == Some(TextureFormat::Rgb8Unorm) { TextureFormat::Rgb8Unorm } else { TextureFormat::Rgba8Unorm };
		// 멀티샘플 창은 블릿으로 넣지 못해 텍스처로 풀어 그려 얹는다. (두 걸음)
		let is_blit_allowed = self.canvas_sample_count < 2 && matches!(canvas_format, Some(TextureFormat::Rgb8Unorm | TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb));
		self.resolve_path = if is_blit_allowed { ScreenMsaaResolvePath::Direct } else { ScreenMsaaResolvePath::TwoPass };
	}

	//==============================================================================
	/// 판 비우기. (지은 뒤에는 색과 깊이와 스텐실, 그 밖의 프레임은 깊이와 스텐실, 가위와 쓰기 마스크를 잠깐 풀고 되돌린다)
	//==============================================================================
	fn clear_framebuffer(&self, gl: &GlContext, is_color_cleared: bool) {
		unsafe {
			let is_scissor_test_enabled = crate::core::glstatecache::is_enabled(gl, glow::SCISSOR_TEST);
			if is_scissor_test_enabled {
				crate::core::glstatecache::disable(gl, glow::SCISSOR_TEST);
			}
			let color_write_mask = crate::core::glstatecache::get_parameter_bool_array::<4>(gl, glow::COLOR_WRITEMASK);
			let depth_write_mask = crate::core::glstatecache::get_parameter_bool(gl, glow::DEPTH_WRITEMASK);
			crate::core::glstatecache::color_mask(gl, true, true, true, true);
			crate::core::glstatecache::depth_mask(gl, true);
			if is_color_cleared {
				gl.clear_buffer_f32_slice(glow::COLOR, 0, &SCREEN_CLEAR_COLOR);
			}
			gl.clear_buffer_depth_stencil(glow::DEPTH_STENCIL, 0, 1.0, 0);
			crate::core::glstatecache::color_mask(gl, color_write_mask[0], color_write_mask[1], color_write_mask[2], color_write_mask[3]);
			crate::core::glstatecache::depth_mask(gl, depth_write_mask);
			if is_scissor_test_enabled {
				crate::core::glstatecache::enable(gl, glow::SCISSOR_TEST);
			}
		}
	}
}

//==============================================================================
/// 지은 화면 판의 GL 객체.
//==============================================================================
struct ScreenAttachment {
	/// 프레임 버퍼.
	framebuffer: GlFramebuffer,
	/// 멀티샘플 색 렌더버퍼. (표본 수가 2 이상일 때)
	color_renderbuffer: Option<SurfaceHandle>,
	/// 색 텍스처. (표본 수가 2 보다 작을 때)
	color_texture: Option<GlTexture>,
	/// 깊이 스텐실 렌더버퍼.
	depth_stencil_renderbuffer: SurfaceHandle,
	/// 실제 표본 수. (멀티샘플이 아니면 0)
	sample_count: i32,
}

//==============================================================================
/// 화면 판 짓기. (표본 수가 2 이상이면 멀티샘플 색과 깊이 스텐실 렌더버퍼, 아니면 색 텍스처와 깊이 스텐실 렌더버퍼, 그리기 묶음을 되돌린다)
//==============================================================================
fn create_screen_framebuffer(gl: &GlContext, width: i32, height: i32, sample_count: i32, color_format: TextureFormat) -> Result<ScreenAttachment, String> {
	let previous_draw_framebuffer = read_draw_framebuffer(gl);
	let size = [width as u32, height as u32];
	let surface_sample_count = if sample_count >= 2 { sample_count as u32 } else { 1 };
	let mut color_renderbuffer = None;
	let mut color_texture = None;
	let mut built_sample_count = 0;
	let color_attachment = if sample_count >= 2 {
		let created_renderbuffer = gl.create_device_surface(&SurfaceDescriptor { label: "ScreenColor", format: color_format, size, sample_count: surface_sample_count })?;
		built_sample_count = gl.read_device_surface_sample_count(created_renderbuffer) as i32;
		color_renderbuffer = Some(created_renderbuffer);
		RenderTargetAttachment::Surface(created_renderbuffer)
	}
	else {
		let created_texture = create_color_texture(gl, color_format, width, height)?;
		color_texture = Some(created_texture);
		RenderTargetAttachment::new_plane(created_texture)
	};
	let depth_stencil_renderbuffer = gl.create_device_surface(&SurfaceDescriptor { label: "ScreenDepthStencil", format: TextureFormat::Depth24Stencil8, size, sample_count: surface_sample_count })?;
	let framebuffer = gl.create_device_render_target(&RenderTargetDescriptor { label: "Screen", colors: &[Some(color_attachment)], depth_stencil: Some(RenderTargetAttachment::Surface(depth_stencil_renderbuffer)), resolve_source: None })?;
	let check_result = gl.check_device_render_target(framebuffer);
	unsafe {
		crate::core::glstatecache::bind_framebuffer(gl, glow::DRAW_FRAMEBUFFER, previous_draw_framebuffer);
	}
	if let Err(error) = check_result {
		gl.delete_device_render_target(framebuffer);
		if let Some(color_renderbuffer) = color_renderbuffer {
			gl.delete_device_surface(color_renderbuffer);
		}
		if let Some(color_texture) = color_texture {
			gl.delete_device_texture(color_texture);
		}
		gl.delete_device_surface(depth_stencil_renderbuffer);
		return Err(error);
	}
	Ok(ScreenAttachment { framebuffer, color_renderbuffer, color_texture, depth_stencil_renderbuffer, sample_count: built_sample_count })
}

//==============================================================================
/// 그리기에 묶인 판 읽기. (되돌려 묶을 때, 화면 판이나 창이면 None)
//==============================================================================
fn read_draw_framebuffer(gl: &GlContext) -> Option<GlFramebuffer> {
	crate::core::glstatecache::read_draw_framebuffer(gl, || unsafe { gl.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING) })
}

//==============================================================================
/// 색 텍스처 짓기. (밉 없는 한 장, 가장 가까운 거르기, 활성 유닛의 2D 묶음은 되돌린다, 화면 읽기 도중에 지어도 부르는 쪽 텍스처를 건드리지 않게)
//==============================================================================
fn create_color_texture(gl: &GlContext, color_format: TextureFormat, width: i32, height: i32) -> Result<GlTexture, String> {
	let previous_texture = crate::core::graphic::read_texture_binding(gl);
	let texture = gl.create_device_texture(&TextureDescriptor { is_storage_immutable: true, ..TextureDescriptor::new_target_plane("ScreenColor", color_format, [width as u32, height as u32], SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::Repeat)) })?;
	unsafe {
		crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, previous_texture);
	}
	Ok(texture)
}

// 창 없는 GL 컨텍스트(CGL)로 그려 보는 시험이라 맥에서만 짓는다. (glstatecache 의 tests::create_surfaceless_context)
#[cfg(all(test, target_os = "macos"))]
mod tests {
	use super::*;
	use crate::base::color::Color;
	use crate::base::rect::Rect;
	use crate::core::graphic::Graphic;
	use crate::core::qualitysettings::ScreenMsaaPath;
	use glow::HasContext;

	/// 창 없는 컨텍스트에 Graphic 을 짓고 Engine 길로 둔다. (못 지으면 None, 시험을 건너뛴다)
	fn create_engine_path_graphic() -> Option<Graphic> {
		let gl = crate::core::glstatecache::tests::create_surfaceless_opengl()?;
		let mut graphic = Graphic::new(gl, false, crate::core::colorspace::ColorSpace::Gamma).ok()?;
		graphic.set_screen_msaa_path(ScreenMsaaPath::Engine);
		Some(graphic)
	}

	//==============================================================================
	/// 화면 MSAA 길의 기본이 Canvas 인지. (실기기로 재기 전에는 창과 캔버스를 지금과 같게 짓는다, 원본 EngineConfiguration.screenMsaaPath 와 같다)
	//==============================================================================
	#[test]
	fn screen_msaa_path_defaults_to_canvas() {
		assert_eq!(ScreenMsaaPath::default(), ScreenMsaaPath::Canvas);
		assert_eq!(crate::core::engine::EngineConfiguration::default().screen_msaa_path, ScreenMsaaPath::Canvas);
	}

	//==============================================================================
	/// 화면 판이 기본 프레임 버퍼를 가상화하는지. (None 묶기가 화면 판을 묶고, 묶음 읽기는 None, 읽기는 풀어 읽고, 0 으로 바꾸면 판을 지운다)
	//==============================================================================
	#[test]
	fn screen_framebuffer_virtualizes_default_framebuffer() {
		let Some(mut graphic) = create_engine_path_graphic() else {
			return;
		};
		graphic.set_screen_sample_count(4);
		graphic.begin_screen_frame(16, 16);
		graphic.apply_settings(16, 16);
		let screen_framebuffer = crate::core::glstatecache::read_screen_framebuffer(graphic.get_gl());
		assert!(screen_framebuffer.is_some());
		assert!(graphic.get_screen_sample_count() >= 2);
		assert!(graphic.is_framebuffer_multisampled());
		unsafe {
			let gl = graphic.get_gl();
			assert_eq!(gl.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING), None);
			assert_eq!(gl.get_parameter_framebuffer(glow::READ_FRAMEBUFFER_BINDING), None);
			assert_eq!(gl.read_opengl("raw").get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING), screen_framebuffer);
		}
		graphic.set_fill_color(Color::create_from_bytes(255, 0, 0, 255));
		graphic.draw_rect(Rect::create(0.0, 0.0, 16.0, 16.0));
		graphic.end_frame();
		let (width, height, pixels) = graphic.read_framebuffer_pixels();
		assert_eq!((width, height), (16, 16));
		assert_eq!(&pixels[0..4], &[255, 0, 0, 255]);
		unsafe {
			let gl = graphic.get_gl();
			gl.bind_framebuffer(glow::FRAMEBUFFER, None);
			assert_eq!(gl.read_opengl("raw").get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING), screen_framebuffer);
			assert_eq!(gl.get_framebuffer_attachment_parameter_i32(glow::FRAMEBUFFER, glow::BACK, glow::FRAMEBUFFER_ATTACHMENT_RED_SIZE), 8);
			assert_eq!(gl.get_error(), glow::NO_ERROR);
		}
		graphic.set_screen_sample_count(0);
		graphic.begin_screen_frame(16, 16);
		assert_eq!(crate::core::glstatecache::read_screen_framebuffer(graphic.get_gl()), None);
		assert_eq!(graphic.get_screen_sample_count(), 0);
		assert_eq!(graphic.get_screen_msaa_resolve_path(), ScreenMsaaResolvePath::None);
	}

	//==============================================================================
	/// 화면을 넘기기 앞에 창의 기본 프레임 버퍼가 묶이는지. (맥의 OpenGL 은 다른 판이 묶인 채로 넘기면 창에 아무것도 내지 않는다, 다음 프레임은 다시 화면 판에 그린다)
	//==============================================================================
	#[test]
	fn canvas_is_bound_before_screen_swap() {
		let Some(mut graphic) = create_engine_path_graphic() else {
			return;
		};
		graphic.set_screen_sample_count(4);
		for _ in 0..2 {
			graphic.begin_screen_frame(16, 16);
			graphic.apply_settings(16, 16);
			let screen_framebuffer = crate::core::glstatecache::read_screen_framebuffer(graphic.get_gl());
			assert!(screen_framebuffer.is_some());
			unsafe {
				assert_eq!(graphic.get_gl().read_opengl("raw").get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING), screen_framebuffer);
			}
			graphic.end_frame();
			graphic.end_screen_frame();
			graphic.end_device_frame();
			unsafe {
				let raw = graphic.get_gl().read_opengl("raw");
				assert_eq!(raw.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING), None);
				assert_eq!(raw.get_parameter_framebuffer(glow::READ_FRAMEBUFFER_BINDING), None);
			}
		}
	}
}
