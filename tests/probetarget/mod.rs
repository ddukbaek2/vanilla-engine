//==============================================================================
//! 프로브 시험 둘(reflectionprobe.rs, lightprobe.rs)이 같이 쓰는 판과 공과 셈. (원본 두 크롬 시험의 앞부분)
//! - 128 x 128 의 RGBA16F 판에 HDR 출력(선형 값 그대로)으로 그린다. 공은 반지름 1 이고 카메라는 공에서 +z 쪽 5 앞의 직교(반 너비 1.2)라 화소의 노멀이 (x, y, sqrt(1 - x^2 - y^2)), 시선이 (0, 0, 1) 이다.
//==============================================================================
#![allow(dead_code)] // 시험마다 쓰는 것이 다르다.

use vanilla::{create_box_geometry, create_sphere_geometry, GlContext, LightEnvironment, LitMaterial, LitMaterialOptions, Matrix4, MeshBuilder, ToonDrawOptions, ToonGeometry, ToonMesh, ToonPartOptions, ToonRenderer, UnlitMaterial, UnlitMaterialOptions, Vector3};

pub const SIZE: usize = 128;

/// 화면 화소의 노멀과 그 색.
pub type SampleList = Vec<([f64; 3], [f64; 3])>;

/// 여섯 벽의 색. (+x, -x, +y, -y, +z, -z)
pub const WALL_COLOR_LIST: [[f64; 3]; 6] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 1.0, 0.0], [0.0, 1.0, 1.0], [1.0, 0.0, 1.0]];

//==============================================================================
/// 그릴 판과 카메라.
//==============================================================================
pub struct Target<'a> {
	pub gl: &'a GlContext,
	pub framebuffer: glow::Framebuffer,
	pub projection_matrix: Matrix4,
}

impl<'a> Target<'a> {
	//==============================================================================
	/// 판 짓기.
	//==============================================================================
	pub fn new(gl: &'a GlContext) -> Target<'a> {
		let framebuffer = unsafe {
			let color_texture = gl.create_texture().unwrap();
			gl.bind_texture(glow::TEXTURE_2D, Some(color_texture));
			gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA16F as i32, SIZE as i32, SIZE as i32, 0, glow::RGBA, glow::HALF_FLOAT, glow::PixelUnpackData::Slice(None));
			gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
			gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::NEAREST as i32);
			gl.bind_texture(glow::TEXTURE_2D, None);
			let depth_renderbuffer = gl.create_renderbuffer().unwrap();
			gl.bind_renderbuffer(glow::RENDERBUFFER, Some(depth_renderbuffer));
			gl.renderbuffer_storage(glow::RENDERBUFFER, glow::DEPTH_COMPONENT24, SIZE as i32, SIZE as i32);
			gl.bind_renderbuffer(glow::RENDERBUFFER, None);
			let framebuffer = gl.create_framebuffer().unwrap();
			gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
			gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(color_texture), 0);
			gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::RENDERBUFFER, Some(depth_renderbuffer));
			assert_eq!(gl.check_framebuffer_status(glow::FRAMEBUFFER), glow::FRAMEBUFFER_COMPLETE, "시험 실패: 프레임버퍼를 짓지 못함");
			framebuffer
		};
		Target { gl, framebuffer, projection_matrix: Matrix4::create_orthographic(-1.2, 1.2, -1.2, 1.2, 0.1, 20.0) }
	}

	//==============================================================================
	/// 판을 묶고 검정으로 비우기.
	//==============================================================================
	pub fn bind(&self) {
		unsafe {
			self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
			self.gl.viewport(0, 0, SIZE as i32, SIZE as i32);
			self.gl.clear_color(0.0, 0.0, 0.0, 1.0);
			self.gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
		}
	}

	//==============================================================================
	/// 화소 읽기. (RGBA 실수)
	//==============================================================================
	pub fn read(&self) -> Vec<f32> {
		let mut bytes = vec![0u8; SIZE * SIZE * 16];
		unsafe {
			self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
			self.gl.read_pixels(0, 0, SIZE as i32, SIZE as i32, glow::RGBA, glow::FLOAT, glow::PixelPackData::Slice(Some(&mut bytes)));
		}
		bytes.chunks_exact(4).map(|chunk| f32::from_ne_bytes([chunk[0], chunk[1], chunk[2], chunk[3]])).collect()
	}

	//==============================================================================
	/// 자리의 공 하나 그리고 읽기.
	//==============================================================================
	pub fn draw_sphere(&self, renderer: &mut ToonRenderer, mesh: &ToonMesh, position: [f64; 3], options: ToonDrawOptions) -> Vec<f32> {
		self.bind();
		renderer.begin_frame_with_matrices(self.gl, &create_view(position), &self.projection_matrix);
		renderer.draw_mesh(self.gl, mesh, &Matrix4::create_translation(position[0], position[1], position[2]), options);
		renderer.end_frame(self.gl);
		self.read()
	}
}

//==============================================================================
/// 자리를 +z 쪽 5 앞에서 보는 보기.
//==============================================================================
pub fn create_view(position: [f64; 3]) -> Matrix4 {
	Matrix4::create_look_at(Vector3::create(position[0], position[1], position[2] + 5.0), Vector3::create(position[0], position[1], position[2]), Vector3::create(0.0, 1.0, 0.0))
}

//==============================================================================
/// 흰 도형 하나의 모형.
//==============================================================================
pub fn create_shape(gl: &GlContext, renderer: &mut ToonRenderer, geometry: &ToonGeometry) -> ToonMesh {
	let mut builder = MeshBuilder::new();
	builder.add_part(geometry, &Matrix4::create_identity(), "#ffffff", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
	renderer.create_mesh(gl, &builder.read_arrays()).expect("모형")
}

//==============================================================================
/// 공(반지름 1)과 상자(한 변 1).
//==============================================================================
pub fn create_meshes(gl: &GlContext, renderer: &mut ToonRenderer) -> (ToonMesh, ToonMesh) {
	(create_shape(gl, renderer, &create_sphere_geometry(1.0, 128, 96, std::f64::consts::PI)), create_shape(gl, renderer, &create_box_geometry(1.0, 1.0, 1.0)))
}

//==============================================================================
/// 두 구석을 채우는 상자 행렬.
//==============================================================================
pub fn create_box_matrix(minimum: [f64; 3], maximum: [f64; 3]) -> Matrix4 {
	let mut matrix = Matrix4::create_translation((minimum[0] + maximum[0]) / 2.0, (minimum[1] + maximum[1]) / 2.0, (minimum[2] + maximum[2]) / 2.0);
	matrix.scale(maximum[0] - minimum[0], maximum[1] - minimum[1], maximum[2] - minimum[2]);
	matrix
}

//==============================================================================
/// 여섯 벽의 상자 행렬과 재질. (안쪽 한 변 8)
//==============================================================================
pub fn create_walls() -> Vec<(Matrix4, UnlitMaterial)> {
	WALL_COLOR_LIST
		.iter()
		.enumerate()
		.map(|(face, color)| {
			let axis = face / 2;
			let mut position = [0.0; 3];
			let mut scale = [8.4; 3];
			position[axis] = if face % 2 == 0 { 4.1 } else { -4.1 };
			scale[axis] = 0.2;
			let mut matrix = Matrix4::create_translation(position[0], position[1], position[2]);
			matrix.scale(scale[0], scale[1], scale[2]);
			(matrix, create_unlit(*color))
		})
		.collect()
}

//==============================================================================
/// 한 색의 빛 받지 않는 재질.
//==============================================================================
pub fn create_unlit(color: [f64; 3]) -> UnlitMaterial {
	UnlitMaterial::new(UnlitMaterialOptions { base_color_factor: color, ..UnlitMaterialOptions::default() })
}

//==============================================================================
/// 흰 Lit 재질.
//==============================================================================
pub fn create_lit(metallic_factor: f64, roughness_factor: f64) -> LitMaterial {
	LitMaterial::new_with_options(LitMaterialOptions { metallic_factor, roughness_factor, ..LitMaterialOptions::default() })
}

//==============================================================================
/// 기본 빛 묶음의 장면 빛.
//==============================================================================
pub fn environment_mut(renderer: &mut ToonRenderer) -> &mut LightEnvironment {
	renderer.get_light_set_mut().get_light_environment_mut()
}

//==============================================================================
/// 화소 하나.
//==============================================================================
pub fn read_pixel(pixels: &[f32], column: usize, row: usize) -> [f64; 3] {
	let offset = (row * SIZE + column) * 4;
	[pixels[offset] as f64, pixels[offset + 1] as f64, pixels[offset + 2] as f64]
}

//==============================================================================
/// 공의 화소 자리(격자, 가장자리 반지름 0.9 안)마다 노멀과 색.
//==============================================================================
pub fn read_sphere_samples(pixels: &[f32]) -> SampleList {
	let mut sample_list = Vec::new();
	for row in [22, 36, 50, 64, 78, 92, 106] {
		for column in [22, 36, 50, 64, 78, 92, 106] {
			let x = ((column as f64 + 0.5) / SIZE as f64 * 2.0 - 1.0) * 1.2;
			let y = ((row as f64 + 0.5) / SIZE as f64 * 2.0 - 1.0) * 1.2;
			if x * x + y * y < 0.81 {
				sample_list.push(([x, y, (1.0 - x * x - y * y).sqrt()], read_pixel(pixels, column, row)));
			}
		}
	}
	sample_list
}

//==============================================================================
/// 화소 목록이 기준에 닿는지. (절대 차이, 가장 큰 차이를 돌려준다)
//==============================================================================
pub fn check_samples(sample_list: &SampleList, read_expected: impl Fn(usize, [f64; 3]) -> [f64; 3], tolerance: f64, message: &str) -> f64 {
	let mut maximum_error: f64 = 0.0;
	for (index, (normal, color)) in sample_list.iter().enumerate() {
		let expected = read_expected(index, *normal);
		for channel in 0..3 {
			let difference = (color[channel] - expected[channel]).abs();
			maximum_error = maximum_error.max(difference);
			assert!(difference <= tolerance, "시험 실패: {} ({:?} 기대 {:?}, 노멀 {:?})", message, color, expected, normal);
		}
	}
	maximum_error
}

//==============================================================================
/// 색 하나가 기준 안인지.
//==============================================================================
pub fn check_color(color: [f64; 3], expected: [f64; 3], tolerance: f64, message: &str) {
	assert!((0..3).all(|channel| (color[channel] - expected[channel]).abs() <= tolerance), "시험 실패: {} ({:?} 기대 {:?})", message, color, expected);
}

//==============================================================================
/// 한 변 8 의 방 안 point 에서 direction 으로 쏜 광선이 닿는 벽의 자리와 면.
//==============================================================================
pub fn read_wall_hit(point: [f64; 3], direction: [f64; 3]) -> ([f64; 3], usize) {
	let mut distance = f64::INFINITY;
	let mut face = 0;
	for axis in 0..3 {
		if direction[axis].abs() > 1e-9 {
			let axis_distance = ((if direction[axis] > 0.0 { 4.0 } else { -4.0 }) - point[axis]) / direction[axis];
			if axis_distance < distance {
				distance = axis_distance;
				face = axis * 2 + if direction[axis] > 0.0 { 0 } else { 1 };
			}
		}
	}
	(std::array::from_fn(|axis| point[axis] + direction[axis] * distance), face)
}
