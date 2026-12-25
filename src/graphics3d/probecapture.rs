//==============================================================================
//! 프로브가 장면을 찍는 보기와 판. (원본 graphics3d/probecapture.js)
//! - ProbeCaptureView 는 ReflectionProbeGroup::update 와 LightProbeGroup::update 가 그리기 콜백에 넘기는 보기 하나다.
//!   콜백은 렌더러가 이미 이 보기로 프레임을 연 채 불린다. 콜백 안에서는 begin_frame 과 end_frame 을 부르지 않고 그리기만 한다. (draw_mesh, DrawQueue3D::draw_probe_view, 배경 하늘은 그리기 줄이 저절로 그리고 바로 그릴 때는 draw_sky)
//!   ToonRenderer 가 아닌 렌더러(SkinnedModelRenderer)로 그릴 것이 있으면 여기 담긴 행렬과 자리를 넘긴다.
//! - 프로브에 담을 것(움직이지 않는 배경)만 그리는 것이 보통이다. 프로브 자리에 있는 물체와 움직이는 물체는 그리지 않는다.
//! - is_backface 가 참인 보기는 막힌 라이트 프로브를 가리는 패스다. (뒷면만 그린다) 콜백은 같은 것을 그대로 그리면 된다. 색은 쓰지 않으므로 하늘과 효과는 빼도 된다.
//! - ProbeCaptureTarget 은 색과 깊이의 판이다. 큐브 하나(반사 프로브, GPU 가 거른다)이거나 여섯 면을 가로로 늘어놓은 2D 판 하나(라이트 프로브, 한 번에 읽어 CPU 가 투영한다)다.
//!   색은 선형 HDR 이다. (RGBA16F, 실수 판에 그리지 못하는 기기는 SRGB8_ALPHA8 이고 1 에서 잘린다)
//==============================================================================
use crate::base::matrix4::Matrix4;
use crate::base::vector3::Vector3;
use crate::core::glcontext::GlContext;
use crate::core::glstatecache;
use crate::core::graphic::{read_framebuffer_binding, read_texture_binding, GlTexture};
use crate::graphics3d::renderer3d::float_slice_to_bytes;
use crate::graphics3d::toon::toonrenderer::ToonRenderer;
use crate::graphics3d::{GlFramebuffer, GlRenderbuffer};
use std::cell::RefCell;
use std::f64::consts::PI;

/// 큐브맵 면마다 카메라가 보는 쪽과 위쪽. (+x, -x, +y, -y, +z, -z, OpenGL 큐브맵의 면과 s, t 그대로라 뒤집지 않고 바로 면에 그린다)
const FACE_VIEW_LIST: [([f64; 3], [f64; 3]); 6] = [
	([1.0, 0.0, 0.0], [0.0, -1.0, 0.0]),
	([-1.0, 0.0, 0.0], [0.0, -1.0, 0.0]),
	([0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
	([0.0, -1.0, 0.0], [0.0, 0.0, -1.0]),
	([0.0, 0.0, 1.0], [0.0, -1.0, 0.0]),
	([0.0, 0.0, -1.0], [0.0, -1.0, 0.0]),
];

//==============================================================================
/// 프로브가 장면을 찍는 보기 하나. (머리말 참고)
///
/// # 예제
/// 찍는 면마다 방의 모형만 그리기
/// ```rust,no_run
/// use vanilla::{GlContext, Matrix4, ProbeCaptureView, ReflectionProbeGroup, ToonDrawOptions, ToonMesh, ToonRenderer};
///
/// fn capture_room(gl: &GlContext, renderer: &mut ToonRenderer, probe_group: &ReflectionProbeGroup, room_mesh: &ToonMesh) -> usize {
/// 	let mut face_count = 0;
/// 	probe_group.update(gl, renderer, |renderer: &mut ToonRenderer, _view: &ProbeCaptureView| {
/// 		face_count += 1;
/// 		renderer.draw_mesh(gl, room_mesh, &Matrix4::create_identity(), ToonDrawOptions::default());
/// 	}, usize::MAX);
/// 	face_count
/// }
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub struct ProbeCaptureView {
	/// 큐브맵의 면. (+x, -x, +y, -y, +z, -z)
	pub face: usize,
	/// 찍는 자리. ([x, y, z] 월드)
	pub position: [f64; 3],
	/// 면 한 변. (픽셀)
	pub size: i32,
	/// 막힌 프로브를 가리려고 뒷면만 그리는 패스인지.
	pub is_backface: bool,
	/// 월드 → 카메라.
	pub view_matrix: Matrix4,
	/// 90 도 정사각형 원근.
	pub projection_matrix: Matrix4,
	/// 투영 x 보기.
	pub view_projection_matrix: Matrix4,
}

impl ProbeCaptureView {
	//==============================================================================
	/// 생성. (프로브 무리가 면마다 짓는다)
	//==============================================================================
	pub(crate) fn new(position: [f64; 3], face: usize, size: i32, near_distance: f64, far_distance: f64, is_backface: bool) -> ProbeCaptureView {
		let (forward, up) = FACE_VIEW_LIST[face];
		let view_matrix = Matrix4::create_look_at(Vector3::create(position[0], position[1], position[2]), Vector3::create(position[0] + forward[0], position[1] + forward[1], position[2] + forward[2]), Vector3::create(up[0], up[1], up[2]));
		let projection_matrix = Matrix4::create_perspective(PI / 2.0, 1.0, near_distance, far_distance);
		let mut view_projection_matrix = projection_matrix;
		view_projection_matrix.multiply(&view_matrix);
		ProbeCaptureView { face, position, size, is_backface, view_matrix, projection_matrix, view_projection_matrix }
	}

	//==============================================================================
	/// 자리를 원점으로 옮긴 보기와 투영. (카메라 상대 렌더링, 월드 자리에서 찍는 자리를 뺀 점을 받는다)
	//==============================================================================
	pub(crate) fn create_relative_view_projection_matrix(&self) -> Matrix4 {
		let (forward, up) = FACE_VIEW_LIST[self.face];
		let mut matrix = self.projection_matrix;
		matrix.multiply(&Matrix4::create_look_at(Vector3::create(0.0, 0.0, 0.0), Vector3::create(forward[0], forward[1], forward[2]), Vector3::create(up[0], up[1], up[2])));
		matrix
	}
}

//==============================================================================
/// begin_pass 가 적어 둔 상태.
//==============================================================================
struct CapturePassState {
	framebuffer: Option<GlFramebuffer>,
	viewport: [i32; 4],
	clear_color: [f32; 4],
	color_mask: [bool; 4],
	is_depth_mask: bool,
	scissor_box: [i32; 4],
	is_scissor_enabled: bool,
}

//==============================================================================
/// 프로브가 장면을 찍는 판. (머리말 참고)
/// - 그리는 함수는 begin_pass 와 end_pass 사이에서만 부른다. 앞의 GL 상태(프레임버퍼, 뷰포트, 비우는 색, 쓰기 마스크, 가위)를 end_pass 가 돌려놓는다.
//==============================================================================
pub(crate) struct ProbeCaptureTarget {
	size: i32,
	is_cube: bool,
	is_float: bool,
	texture: GlTexture,
	depth_renderbuffer: GlRenderbuffer,
	framebuffer: GlFramebuffer,
	saved_state: RefCell<Option<CapturePassState>>,
}

impl ProbeCaptureTarget {
	//==============================================================================
	/// 생성. (is_cube 면 밉이 끝까지 있는 큐브, 아니면 여섯 면을 늘어놓은 2D 판)
	//==============================================================================
	pub(crate) fn new(gl: &GlContext, size: i32, is_cube: bool, is_float: bool) -> Result<ProbeCaptureTarget, String> {
		let (internal_format, component_type) = if is_float { (glow::RGBA16F, glow::HALF_FLOAT) } else { (glow::SRGB8_ALPHA8, glow::UNSIGNED_BYTE) };
		let target = if is_cube { glow::TEXTURE_CUBE_MAP } else { glow::TEXTURE_2D };
		let width = if is_cube { size } else { size * 6 };
		let previous_framebuffer = read_framebuffer_binding(gl);
		let previous_texture = read_texture_binding(gl);
		unsafe {
			let texture = glstatecache::create_texture(gl)?;
			let depth_renderbuffer = match gl.create_renderbuffer() {
				Ok(depth_renderbuffer) => {
					depth_renderbuffer
				}
				Err(error) => {
					glstatecache::delete_texture(gl, texture);
					return Err(error);
				}
			};
			let framebuffer = match glstatecache::create_framebuffer(gl) {
				Ok(framebuffer) => {
					framebuffer
				}
				Err(error) => {
					glstatecache::delete_texture(gl, texture);
					gl.delete_renderbuffer(depth_renderbuffer);
					return Err(error);
				}
			};
			glstatecache::bind_texture(gl, target, Some(texture));
			if is_cube {
				let level_count = size.max(1).ilog2() as i32 + 1;
				for level in 0..level_count {
					for face in 0..6 {
						gl.tex_image_2d(glow::TEXTURE_CUBE_MAP_POSITIVE_X + face, level, internal_format as i32, size >> level, size >> level, 0, glow::RGBA, component_type, glow::PixelUnpackData::Slice(None));
					}
				}
				gl.tex_parameter_i32(target, glow::TEXTURE_MAX_LEVEL, level_count - 1);
			}
			else {
				gl.tex_image_2d(target, 0, internal_format as i32, width, size, 0, glow::RGBA, component_type, glow::PixelUnpackData::Slice(None));
			}
			gl.tex_parameter_i32(target, glow::TEXTURE_MIN_FILTER, if is_cube { glow::LINEAR_MIPMAP_LINEAR } else { glow::NEAREST } as i32);
			gl.tex_parameter_i32(target, glow::TEXTURE_MAG_FILTER, if is_cube { glow::LINEAR } else { glow::NEAREST } as i32);
			gl.tex_parameter_i32(target, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
			gl.tex_parameter_i32(target, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
			glstatecache::bind_texture(gl, target, if is_cube { None } else { previous_texture });
			gl.bind_renderbuffer(glow::RENDERBUFFER, Some(depth_renderbuffer));
			gl.renderbuffer_storage(glow::RENDERBUFFER, glow::DEPTH_COMPONENT24, width, size);
			gl.bind_renderbuffer(glow::RENDERBUFFER, None);
			glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(framebuffer));
			gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, if is_cube { glow::TEXTURE_CUBE_MAP_POSITIVE_X } else { glow::TEXTURE_2D }, Some(texture), 0);
			gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::RENDERBUFFER, Some(depth_renderbuffer));
			glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, previous_framebuffer);
			Ok(ProbeCaptureTarget { size, is_cube, is_float, texture, depth_renderbuffer, framebuffer, saved_state: RefCell::new(None) })
		}
	}

	//==============================================================================
	/// 지우기.
	//==============================================================================
	pub(crate) fn destroy(&self, gl: &GlContext) {
		unsafe {
			glstatecache::delete_framebuffer(gl, self.framebuffer);
			gl.delete_renderbuffer(self.depth_renderbuffer);
			glstatecache::delete_texture(gl, self.texture);
		}
	}

	//==============================================================================
	/// 색 텍스처 반환. (큐브나 2D 판)
	//==============================================================================
	pub(crate) fn get_texture(&self) -> GlTexture {
		self.texture
	}

	//==============================================================================
	/// 찍기 묶음 시작. (앞의 GL 상태를 적는다)
	//==============================================================================
	pub(crate) fn begin_pass(&self, gl: &GlContext) {
		unsafe {
			let mut viewport = [0; 4];
			glstatecache::get_parameter_i32_slice(gl, glow::VIEWPORT, &mut viewport);
			let mut scissor_box = [0; 4];
			glstatecache::get_parameter_i32_slice(gl, glow::SCISSOR_BOX, &mut scissor_box);
			let mut clear_color = [0.0; 4];
			glstatecache::get_parameter_f32_slice(gl, glow::COLOR_CLEAR_VALUE, &mut clear_color);
			*self.saved_state.borrow_mut() = Some(CapturePassState {
				framebuffer: read_framebuffer_binding(gl),
				viewport,
				clear_color,
				color_mask: glstatecache::get_parameter_bool_array::<4>(gl, glow::COLOR_WRITEMASK),
				is_depth_mask: glstatecache::get_parameter_bool(gl, glow::DEPTH_WRITEMASK),
				scissor_box,
				is_scissor_enabled: glstatecache::is_enabled(gl, glow::SCISSOR_TEST),
			});
			glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(self.framebuffer));
		}
	}

	//==============================================================================
	/// 찍기 묶음 끝. (적어 둔 상태로 돌린다)
	//==============================================================================
	pub(crate) fn end_pass(&self, gl: &GlContext) {
		let Some(saved_state) = self.saved_state.borrow_mut().take() else {
			return;
		};
		unsafe {
			glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, saved_state.framebuffer);
			glstatecache::viewport(gl, saved_state.viewport[0], saved_state.viewport[1], saved_state.viewport[2], saved_state.viewport[3]);
			glstatecache::clear_color(gl, saved_state.clear_color[0], saved_state.clear_color[1], saved_state.clear_color[2], saved_state.clear_color[3]);
			glstatecache::color_mask(gl, saved_state.color_mask[0], saved_state.color_mask[1], saved_state.color_mask[2], saved_state.color_mask[3]);
			glstatecache::depth_mask(gl, saved_state.is_depth_mask);
			glstatecache::scissor(gl, saved_state.scissor_box[0], saved_state.scissor_box[1], saved_state.scissor_box[2], saved_state.scissor_box[3]);
			if saved_state.is_scissor_enabled {
				glstatecache::enable(gl, glow::SCISSOR_TEST);
			}
			else {
				glstatecache::disable(gl, glow::SCISSOR_TEST);
			}
		}
	}

	//==============================================================================
	/// 면 하나 찍기. (비우고, 렌더러의 프레임을 그 면의 보기로 열어 그리기 콜백을 부른다)
	/// - 뒷면 패스는 앞서 찍은 앞면의 깊이를 남기고 색만 0 으로 비운다. 그래서 앞면보다 가까운 뒷면이 있는 화소만 알파가 1 이 된다.
	//==============================================================================
	pub(crate) fn draw_face(&self, gl: &GlContext, renderer: &mut ToonRenderer, view: &ProbeCaptureView, draw_scene: &mut dyn FnMut(&mut ToonRenderer, &ProbeCaptureView)) {
		let left = if self.is_cube { 0 } else { view.face as i32 * self.size };
		unsafe {
			glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(self.framebuffer));
			if self.is_cube {
				gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_CUBE_MAP_POSITIVE_X + view.face as u32, Some(self.texture), 0);
			}
			glstatecache::viewport(gl, left, 0, self.size, self.size);
			glstatecache::scissor(gl, left, 0, self.size, self.size);
			glstatecache::enable(gl, glow::SCISSOR_TEST);
			glstatecache::color_mask(gl, true, true, true, true);
			glstatecache::depth_mask(gl, true);
			glstatecache::clear_color(gl, 0.0, 0.0, 0.0, if view.is_backface { 0.0 } else { 1.0 });
			if view.is_backface {
				gl.clear(glow::COLOR_BUFFER_BIT);
			}
			else {
				gl.clear_depth_f32(1.0);
				gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
			}
		}
		renderer.begin_capture_frame(gl, view);
		draw_scene(renderer, view);
		renderer.end_capture_frame(gl);
	}

	//==============================================================================
	/// 큐브의 밉 짓기. (거르기가 읽는다)
	//==============================================================================
	pub(crate) fn generate_mipmap(&self, gl: &GlContext) {
		unsafe {
			glstatecache::bind_texture(gl, glow::TEXTURE_CUBE_MAP, Some(self.texture));
			gl.generate_mipmap(glow::TEXTURE_CUBE_MAP);
			glstatecache::bind_texture(gl, glow::TEXTURE_CUBE_MAP, None);
		}
	}

	//==============================================================================
	/// 여섯 면의 화소를 큐브에 올리기. (구운 자료, 면마다 선형 RGBA, 면 차례와 줄 차례는 OpenGL 큐브맵 그대로)
	//==============================================================================
	pub(crate) fn upload_faces(&self, gl: &GlContext, face_data_list: &[Vec<f32>]) {
		unsafe {
			glstatecache::bind_texture(gl, glow::TEXTURE_CUBE_MAP, Some(self.texture));
			for (face, face_data) in face_data_list.iter().enumerate() {
				let face_target = glow::TEXTURE_CUBE_MAP_POSITIVE_X + face as u32;
				if self.is_float {
					gl.tex_sub_image_2d(face_target, 0, 0, 0, self.size, self.size, glow::RGBA, glow::FLOAT, glow::PixelUnpackData::Slice(Some(float_slice_to_bytes(face_data))));
					continue;
				}
				let bytes: Vec<u8> = face_data
					.iter()
					.map(|value| {
						let value = (*value as f64).clamp(0.0, 1.0);
						(255.0 * if value <= 0.0031308 { value * 12.92 } else { 1.055 * value.powf(1.0 / 2.4) - 0.055 }).round() as u8
					})
					.collect();
				gl.tex_sub_image_2d(face_target, 0, 0, 0, self.size, self.size, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(&bytes)));
			}
			glstatecache::bind_texture(gl, glow::TEXTURE_CUBE_MAP, None);
		}
	}

	//==============================================================================
	/// 여섯 면을 늘어놓은 2D 판 읽기. (GPU 를 기다린다, begin_pass 안에서, 면마다 선형 RGBA)
	//==============================================================================
	pub(crate) fn read_faces(&self, gl: &GlContext) -> Vec<Vec<f32>> {
		let size = self.size as usize;
		let width = size * 6;
		let value_count = width * size * 4;
		let pixels: Vec<f32> = unsafe {
			glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(self.framebuffer));
			if self.is_float {
				let mut bytes = vec![0u8; value_count * 4];
				gl.read_pixels(0, 0, width as i32, self.size, glow::RGBA, glow::FLOAT, glow::PixelPackData::Slice(Some(&mut bytes)));
				bytes.chunks_exact(4).map(|value| f32::from_ne_bytes([value[0], value[1], value[2], value[3]])).collect()
			}
			else {
				let mut bytes = vec![0u8; value_count];
				gl.read_pixels(0, 0, width as i32, self.size, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut bytes)));
				bytes
					.iter()
					.enumerate()
					.map(|(index, byte)| {
						let value = *byte as f64 / 255.0;
						(if index % 4 == 3 {
							value
						}
						else if value <= 0.04045 {
							value / 12.92
						}
						else {
							((value + 0.055) / 1.055).powf(2.4)
						}) as f32
					})
					.collect()
			}
		};
		(0..6)
			.map(|face| {
				let mut face_data = Vec::with_capacity(size * size * 4);
				for row in 0..size {
					let offset = (row * width + face * size) * 4;
					face_data.extend_from_slice(&pixels[offset..offset + size * 4]);
				}
				face_data
			})
			.collect()
	}
}
