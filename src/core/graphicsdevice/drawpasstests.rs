//==============================================================================
//! 앞단이 그리고 비우고 옮기는 일의 시험. (맥, 창 없는 진짜 GL 컨텍스트)
//! - 같은 GlContext 호출 줄을 지금 길(GL 을 바로 부름)과 OpenGL 장치를 끼운 길에서 따로 돌려, 판마다의 색과 깊이와 스텐실, 도중에 읽은 바이트를 견준다.
//! - 부른 것을 적는 장치(RecordingDevice)는 진짜 OpenGL 장치를 감싸 트레이트의 약속(패스 안에서만, 패스 밖에서만, 프레임 안에서만, 지운 것을 넘기지 않음)을 보고, 부른 차례를 견주게 한다.
//==============================================================================
use super::drawcontexttests::{catch_stop, create_direct, create_installed, NumberSequence};
use crate::core::glcontext::{GlContext, ReadSource};
use crate::core::glstatecache;
use crate::core::graphic::{Graphic, GlUniformLocation};
use crate::core::graphicsdevice::checkdevice::CheckDevice;
use crate::core::graphicsdevice::gldevice::GlDevice;
use crate::core::graphicsdevice::*;
use glow::HasContext;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// 판의 한 변. (픽셀)
const SIZE: u32 = 16;
/// 정점 하나의 바이트. (자리 실수 셋, 색 실수 넷)
const VERTEX_BYTE_COUNT: usize = 28;

const VERTEX_SOURCE: &str = "#version 300 es
in vec3 vertexPosition;
in vec4 vertexColor;
layout(std140) uniform TestBlock {
	vec4 blockTint;
};
uniform vec2 shift;
out vec4 fragmentColor;
out vec3 fragmentCoordinate;
void main() {
	fragmentColor = vertexColor * blockTint;
	fragmentCoordinate = vertexPosition * 1.3 + 0.2;
	gl_Position = vec4(vertexPosition.xy + shift + float(gl_InstanceID) * 0.2, vertexPosition.z, 1.0);
}
";
/// 색 셋을 쓰는 2D 셰이더. (유닛 0 과 2)
const PLANE_FRAGMENT_SOURCE: &str = "#version 300 es
precision highp float;
in vec4 fragmentColor;
in vec3 fragmentCoordinate;
uniform sampler2D planeTexture;
uniform sampler2D detailTexture;
uniform float ratio;
layout(location = 0) out vec4 firstColor;
layout(location = 1) out vec4 secondColor;
layout(location = 2) out vec4 thirdColor;
void main() {
	vec4 color = fragmentColor * texture(planeTexture, fragmentCoordinate.xy);
	firstColor = gl_FrontFacing ? color : color.brga;
	secondColor = color.gbra * ratio;
	thirdColor = texture(detailTexture, fragmentCoordinate.xy * 0.7) * color.a;
}
";
/// 유닛 0 에서 큐브를 읽는 셰이더.
const CUBE_FRAGMENT_SOURCE: &str = "#version 300 es
precision highp float;
in vec4 fragmentColor;
in vec3 fragmentCoordinate;
uniform samplerCube cubeTexture;
uniform float ratio;
out vec4 firstColor;
void main() {
	firstColor = texture(cubeTexture, fragmentCoordinate - 0.5) * fragmentColor * ratio;
}
";
/// 정수 판과 8 비트 판에 그리는 셰이더.
const INTEGER_FRAGMENT_SOURCE: &str = "#version 300 es
precision highp float;
precision highp int;
in vec4 fragmentColor;
in vec3 fragmentCoordinate;
uniform sampler2D planeTexture;
uniform float ratio;
layout(location = 0) out uvec4 firstColor;
layout(location = 1) out vec4 secondColor;
void main() {
	firstColor = uvec4(fragmentColor * 200.0 * ratio);
	secondColor = texture(planeTexture, fragmentCoordinate.xy);
}
";

/// 색 셋(8 비트, 실수, 8 비트)과 깊이와 스텐실.
const FULL: usize = 0;
/// 8 비트 색 하나와 깊이와 스텐실. (색을 텍스처로도 읽는다)
const SINGLE: usize = 1;
/// 정수 색과 8 비트 색. (깊이가 없다)
const INTEGER: usize = 2;
/// 표본 넷의 색과 깊이와 스텐실.
const MULTISAMPLE: usize = 3;
/// 옮겨 받는 판. (8 비트 색 하나)
const RESOLVE: usize = 4;

/// 판마다의 색 형식.
const COLOR_FORMAT_TABLE: [&[TextureFormat]; 5] = [&[TextureFormat::Rgba8Unorm, TextureFormat::Rgba16Float, TextureFormat::Rgba8Unorm], &[TextureFormat::Rgba8Unorm], &[TextureFormat::Rgba16Uint, TextureFormat::Rgba8Unorm], &[TextureFormat::Rgba8Unorm], &[TextureFormat::Rgba8Unorm]];

//==============================================================================
/// 실수 목록의 바이트.
//==============================================================================
fn to_bytes(values: &[f32]) -> Vec<u8> {
	values.iter().flat_map(|value| value.to_ne_bytes()).collect()
}

//==============================================================================
/// 가까운 텍셀로 읽는 샘플러.
//==============================================================================
fn create_nearest_sampler() -> SamplerDescriptor {
	SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::Repeat)
}

//==============================================================================
/// 4 x 4 텍스처의 바이트. (장 하나)
//==============================================================================
fn build_texels(seed: usize) -> Vec<u8> {
	(0..64).map(|index| (40 + (index * 73 + seed * 91) % 216) as u8).collect()
}

//==============================================================================
/// 그릴 자원. (모두 앞단 함수로 짓는다)
//==============================================================================
struct Stage {
	/// 판마다의 손잡이.
	target_list: Vec<RenderTargetHandle>,
	/// 판마다의 색 텍스처. (멀티샘플 판은 비어 있다)
	color_texture_table: Vec<Vec<TextureHandle>>,
	/// 2D 셋. (마지막은 밉 단계를 짓는다)
	plane_texture_list: Vec<TextureHandle>,
	cube_texture: TextureHandle,
	sampler_list: Vec<SamplerHandle>,
	vertex_buffer: BufferHandle,
	uniform_buffer: BufferHandle,
	index_buffer: BufferHandle,
	/// 자리와 색을 읽는 것, 자리만 읽는 것.
	vertex_input_list: Vec<VertexInputHandle>,
	/// 2D, 큐브, 정수.
	program_list: Vec<ProgramHandle>,
	/// GL 식으로 지은 정점 버퍼 셋.
	front_buffer_list: Vec<BufferHandle>,
	/// GL 식으로 지은 색인. (32 비트의 작은 수라 16 비트로 읽어도 받는 범위다)
	front_index_buffer: BufferHandle,
	/// GL 식으로 지은 정점 묶음 둘과, 색인을 32 비트로도 그릴 수 있는지.
	front_vertex_array_list: Vec<(VertexInputHandle, bool)>,
}

//==============================================================================
/// GL 식 버퍼에 담을 정점. (자리 실수 셋, 색 실수 넷)
//==============================================================================
fn build_vertices(seed: usize, vertex_count: usize) -> Vec<u8> {
	to_bytes(&(0..vertex_count * 7).map(|index| {
		let value = ((index * 7 + seed * 13) % 19) as f32 / 9.5;
		if index % 7 < 3 { value - 1.0 } else { value * 0.6 }
	}).collect::<Vec<f32>>())
}

//==============================================================================
/// GL 식 색인의 바이트. (32 비트)
//==============================================================================
fn build_wide_indices(seed: usize, index_count: usize) -> Vec<u8> {
	(0..index_count).flat_map(|index| (((index * 5 + seed) % 9) as u32).to_ne_bytes()).collect()
}

//==============================================================================
/// 판 하나와 그 색 텍스처.
//==============================================================================
fn create_target(gl: &GlContext, target_index: usize) -> (RenderTargetHandle, Vec<TextureHandle>) {
	let label = ["Full", "Single", "Integer", "Multisample", "Resolve"][target_index];
	let sample_count = if target_index == MULTISAMPLE { 4 } else { 1 };
	let mut texture_list = Vec::new();
	let colors: Vec<Option<RenderTargetAttachment>> = COLOR_FORMAT_TABLE[target_index]
		.iter()
		.map(|format| {
			if sample_count > 1 {
				return Some(RenderTargetAttachment::Surface(gl.create_device_surface(&SurfaceDescriptor { label, format: *format, size: [SIZE, SIZE], sample_count }).expect("표면")));
			}
			let texture = gl.create_device_texture(&TextureDescriptor::new_target_plane(label, *format, [SIZE, SIZE], create_nearest_sampler())).expect("색 판");
			texture_list.push(texture);
			Some(RenderTargetAttachment::new_plane(texture))
		})
		.collect();
	let depth_stencil = matches!(target_index, FULL | SINGLE | MULTISAMPLE).then(|| RenderTargetAttachment::Surface(gl.create_device_surface(&SurfaceDescriptor { label, format: TextureFormat::Depth24Stencil8, size: [SIZE, SIZE], sample_count }).expect("표면")));
	let target = gl.create_device_render_target(&RenderTargetDescriptor { label, colors: &colors, depth_stencil, resolve_source: None }).expect("판");
	assert_eq!(gl.check_device_render_target(target), Ok(()));
	(target, texture_list)
}

//==============================================================================
/// 2D 텍스처 하나. (4 x 4, 밉 단계를 지을지)
//==============================================================================
fn create_plane_texture(gl: &GlContext, seed: usize, is_mipmapped: bool) -> TextureHandle {
	let sampler = if is_mipmapped { SamplerDescriptor::new(false, MipmapFilter::Nearest, WrapMode::Repeat) } else { create_nearest_sampler() };
	let texel_bytes = build_texels(seed);
	let texture = gl.create_device_texture(&TextureDescriptor {
		level_count: if is_mipmapped { 3 } else { 1 },
		usage: TextureUsage { is_sampled: true, is_render_target: false, is_copied: true, is_mipmap_generated: is_mipmapped },
		initial_data: Some(TextureData { format: TextureFormat::Rgba8Unorm, image_list: &[&texel_bytes] }),
		..TextureDescriptor::new_plane("시험", TextureFormat::Rgba8Unorm, [4, 4], sampler)
	}).expect("텍스처");
	if is_mipmapped {
		gl.generate_device_texture_mipmap(texture);
	}
	texture
}

impl Stage {
	//==============================================================================
	/// 자원을 짓고 판을 모두 비우기.
	//==============================================================================
	fn new(gl: &GlContext) -> Stage {
		unsafe {
			gl.active_texture(glow::TEXTURE0);
			// 장치는 큐브의 면 사이를 늘 이어서 거른다. 지금 길에서는 켠 뒤부터다.
			gl.enable(glow::TEXTURE_CUBE_MAP_SEAMLESS);
		}
		let (target_list, color_texture_table): (Vec<RenderTargetHandle>, Vec<Vec<TextureHandle>>) = (0..5).map(|target_index| create_target(gl, target_index)).unzip();
		let face_list: Vec<Vec<u8>> = (0..6).map(|face| build_texels(face + 7)).collect();
		let face_slice_list: Vec<&[u8]> = face_list.iter().map(|face| face.as_slice()).collect();
		let cube_texture = gl.create_device_texture(&TextureDescriptor { shape: TextureShape::Cube, initial_data: Some(TextureData { format: TextureFormat::Rgba8Unorm, image_list: &face_slice_list }), ..TextureDescriptor::new_plane("시험", TextureFormat::Rgba8Unorm, [4, 4], create_nearest_sampler()) }).expect("큐브");
		let vertex_values: Vec<f32> = [
			[-0.9, -0.9, 0.2],
			[0.8, -0.7, 0.3],
			[-0.5, 0.9, 0.4],
			[0.9, 0.9, -0.1],
			[0.7, -0.9, 0.5],
			[-0.8, -0.2, 0.1],
			[-0.7, 0.8, -0.3],
			[-0.9, -0.6, 0.6],
			[0.6, 0.1, 0.0],
		].iter().enumerate().flat_map(|(index, position)| position.iter().copied().chain([0.2 + index as f32 * 0.08, 1.0 - index as f32 * 0.07, 0.5, 0.4 + index as f32 * 0.06]).collect::<Vec<f32>>()).collect();
		let vertex_buffer = gl.create_device_buffer(&BufferDescriptor::new_filled("시험", BufferKind::Vertex, BufferUpdate::Sometimes, &to_bytes(&vertex_values))).expect("정점");
		let index_bytes: Vec<u8> = [8u16, 7, 6, 5, 4, 3, 2, 1, 0, 0, 4, 8].iter().flat_map(|index| index.to_ne_bytes()).collect();
		let index_buffer = gl.create_device_buffer(&BufferDescriptor::new_filled("시험", BufferKind::Index, BufferUpdate::Sometimes, &index_bytes)).expect("색인");
		let mut block_bytes = vec![0u8; 512];
		block_bytes[..16].copy_from_slice(&to_bytes(&[1.0, 0.9, 0.8, 1.0]));
		block_bytes[256..272].copy_from_slice(&to_bytes(&[0.4, 1.0, 0.6, 0.7]));
		let uniform_buffer = gl.create_device_buffer(&BufferDescriptor::new_filled("시험", BufferKind::Uniform, BufferUpdate::EveryFrame, &block_bytes)).expect("유니폼");
		let vertex_input_list = (0..2).map(|input_index| {
			let mut builder = VertexInputBuilder::new();
			let attribute_list: &[(u32, VertexFormat, usize)] = if input_index == 0 { &[(0, VertexFormat::Float3, 0), (1, VertexFormat::Float4, 12)] } else { &[(0, VertexFormat::Float3, 0)] };
			builder.add_buffer(vertex_buffer, VERTEX_BYTE_COUNT, false, attribute_list.iter().copied());
			builder.set_index(index_buffer, IndexFormat::Uint16);
			gl.create_device_vertex_input(&builder.get_descriptor()).expect("정점 묶음")
		}).collect();
		let program_list = [PLANE_FRAGMENT_SOURCE, CUBE_FRAGMENT_SOURCE, INTEGER_FRAGMENT_SOURCE]
			.iter()
			.map(|fragment_source| gl.create_device_program(&ProgramDescriptor { label: "시험", vertex_source: VERTEX_SOURCE, fragment_source, attribute_locations: &[("vertexPosition", 0), ("vertexColor", 1)], uniform_blocks: &[("TestBlock", 3)], is_deferred: false }).expect("프로그램"))
			.collect();
		let mut stage = Stage {
			target_list,
			color_texture_table,
			plane_texture_list: vec![create_plane_texture(gl, 1, false), create_plane_texture(gl, 2, false), create_plane_texture(gl, 3, true)],
			cube_texture,
			sampler_list: [WrapMode::MirroredRepeat, WrapMode::ClampToEdge].iter().map(|wrap| gl.create_device_sampler(&SamplerDescriptor::new(true, MipmapFilter::None, *wrap)).expect("샘플러")).collect(),
			vertex_buffer,
			uniform_buffer,
			index_buffer,
			vertex_input_list,
			program_list,
			front_buffer_list: Vec::new(),
			front_index_buffer: index_buffer,
			front_vertex_array_list: Vec::new(),
		};
		unsafe {
			for seed in 0..3 {
				let buffer = gl.create_buffer().expect("버퍼");
				gl.bind_buffer(glow::ARRAY_BUFFER, Some(buffer));
				gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &build_vertices(seed, 10), glow::DYNAMIC_DRAW);
				stage.front_buffer_list.push(buffer);
			}
			stage.front_index_buffer = gl.create_buffer().expect("색인");
			for array_index in 0..2 {
				let vertex_array = stage.create_front_vertex_array(gl, array_index);
				stage.front_vertex_array_list.push((vertex_array, true));
			}
			gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, &build_wide_indices(1, 12), glow::STATIC_DRAW);
			for program in &stage.program_list {
				gl.use_program(Some(*program));
				let find = |name: &str| gl.find_device_uniform(*program, name);
				gl.uniform_1_i32(find("planeTexture").as_ref(), 0);
				gl.uniform_1_i32(find("cubeTexture").as_ref(), 0);
				gl.uniform_1_i32(find("detailTexture").as_ref(), 2);
				gl.uniform_1_f32(find("ratio").as_ref(), 0.75);
			}
			for target_index in 0..5 {
				gl.bind_framebuffer(glow::FRAMEBUFFER, Some(stage.target_list[target_index]));
				clear_colors(gl, target_index, [0.25, 0.5, 0.75, 1.0]);
				gl.clear(glow::DEPTH_BUFFER_BIT | glow::STENCIL_BUFFER_BIT);
			}
			gl.set_device_constant_attribute(1, [0.9, 0.7, 0.5, 0.8]);
			gl.set_device_uniform_buffer(3, stage.uniform_buffer, None);
			gl.viewport(0, 0, SIZE as i32, SIZE as i32);
			gl.bind_texture(glow::TEXTURE_2D, Some(stage.plane_texture_list[0]));
			gl.active_texture(glow::TEXTURE2);
			gl.bind_texture(glow::TEXTURE_2D, Some(stage.plane_texture_list[1]));
			gl.active_texture(glow::TEXTURE0);
		}
		stage
	}

	//==============================================================================
	/// GL 식 정점 묶음 하나. (정점 버퍼 하나와 색인을 걸고 묶은 채 둔다)
	//==============================================================================
	unsafe fn create_front_vertex_array(&self, gl: &GlContext, buffer_index: usize) -> VertexInputHandle {
		unsafe {
			let vertex_array = gl.create_vertex_array().expect("정점 묶음");
			gl.bind_vertex_array(Some(vertex_array));
			gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(self.front_index_buffer));
			gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.front_buffer_list[buffer_index]));
			for (location, component_count, byte_offset) in [(0, 3, 0), (1, 4, 12)] {
				gl.enable_vertex_attrib_array(location);
				gl.vertex_attrib_pointer_f32(location, component_count, glow::FLOAT, false, VERTEX_BYTE_COUNT as i32, byte_offset);
			}
			vertex_array
		}
	}

	//==============================================================================
	/// 그 판에 맞는 프로그램과 GL 식 정점 묶음으로 그리기. (색인으로 그리면 묶음이 받는 폭 가운데 하나로)
	//==============================================================================
	unsafe fn draw_front(&self, gl: &GlContext, target_index: usize, is_cube: bool, array_index: usize, is_indexed: bool, instance_count: i32, is_wide_wanted: bool) {
		let program_index = if target_index == INTEGER { 2 } else { is_cube as usize };
		let (vertex_array, is_wide_allowed) = self.front_vertex_array_list[array_index];
		unsafe {
			gl.use_program(Some(self.program_list[program_index]));
			gl.bind_vertex_array(Some(vertex_array));
			match (is_indexed, is_wide_allowed && is_wide_wanted) {
				(false, _) => gl.draw_arrays_instanced(glow::TRIANGLES, 0, 9, instance_count),
				(true, true) => gl.draw_elements_instanced(glow::TRIANGLES, 9, glow::UNSIGNED_INT, 12, instance_count),
				(true, false) => gl.draw_elements_instanced(glow::TRIANGLES, 9, glow::UNSIGNED_SHORT, 6, instance_count),
			}
		}
	}

	//==============================================================================
	/// 그 판에 맞는 프로그램과 정점 묶음으로 그리기.
	///
	/// # 인자
	/// - `target_index`: 그리기에 묶인 판.
	/// - `is_cube`: 큐브를 읽는 프로그램으로. (정수 판이면 보지 않는다)
	/// - `is_indexed`: 색인으로.
	/// - `instance_count`: 인스턴스 수.
	//==============================================================================
	unsafe fn draw(&self, gl: &GlContext, target_index: usize, is_cube: bool, vertex_input_index: usize, is_indexed: bool, instance_count: i32) {
		let program_index = if target_index == INTEGER { 2 } else { is_cube as usize };
		unsafe {
			gl.use_program(Some(self.program_list[program_index]));
			gl.bind_vertex_array(Some(self.vertex_input_list[vertex_input_index]));
			match (is_indexed, instance_count) {
				(false, 1) => gl.draw_arrays(glow::TRIANGLES, 0, 9),
				(false, _) => glstatecache::draw_arrays_instanced(gl, glow::TRIANGLES, 3, 6, instance_count),
				(true, 1) => glstatecache::draw_elements(gl, glow::TRIANGLES, 6, glow::UNSIGNED_SHORT, 6),
				(true, _) => gl.draw_elements_instanced(glow::TRIANGLE_STRIP, 7, glow::UNSIGNED_SHORT, 4, instance_count),
			}
		}
	}
}

//==============================================================================
/// 판의 색을 glClearBuffer 로 모두 비우기. (정수 판이면 정수로)
//==============================================================================
unsafe fn clear_colors(gl: &GlContext, target_index: usize, color: [f32; 4]) {
	for (index, format) in COLOR_FORMAT_TABLE[target_index].iter().enumerate() {
		unsafe {
			if format.is_integer() {
				gl.clear_buffer_u32_slice(glow::COLOR, index as u32, &color.map(|value| (value * 1000.0) as u32));
			}
			else {
				gl.clear_buffer_f32_slice(glow::COLOR, index as u32, &color);
			}
		}
	}
}

//==============================================================================
/// 판마다의 색과 깊이와 스텐실. (날 GL 로 읽는다, 멀티샘플은 풀어서 읽는다)
//==============================================================================
fn read_targets(gl: &GlContext, stage: &Stage) -> Vec<(String, Vec<u8>)> {
	gl.end_device_frame();
	let raw = glstatecache::tests::load_current_opengl();
	let size = SIZE as i32;
	let texel_count = (SIZE * SIZE) as usize;
	let mut result = Vec::new();
	unsafe {
		assert_eq!(raw.get_error(), glow::NO_ERROR, "그리는 동안");
		raw.disable(glow::SCISSOR_TEST);
		raw.pixel_store_i32(glow::PACK_ALIGNMENT, 1);
		for (target_index, target) in stage.target_list.iter().enumerate() {
			raw.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(*target));
			if target_index == MULTISAMPLE {
				// 옮겨 받는 판은 뒤에 읽으므로 새 판에 푼다.
				let resolve_texture = raw.create_texture().expect("텍스처");
				raw.bind_texture(glow::TEXTURE_2D, Some(resolve_texture));
				raw.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, size, size, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
				let resolve_target = raw.create_framebuffer().expect("판");
				raw.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(resolve_target));
				raw.framebuffer_texture_2d(glow::DRAW_FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(resolve_texture), 0);
				raw.color_mask(true, true, true, true);
				raw.blit_framebuffer(0, 0, size, size, 0, 0, size, size, glow::COLOR_BUFFER_BIT, glow::NEAREST);
				raw.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(resolve_target));
			}
			for (index, format) in COLOR_FORMAT_TABLE[target_index].iter().enumerate() {
				let (pixel_format, component_type, byte_count) = match format {
					TextureFormat::Rgba16Float => (glow::RGBA, glow::FLOAT, 16),
					TextureFormat::Rgba16Uint => (glow::RGBA_INTEGER, glow::UNSIGNED_SHORT, 8),
					_ => (glow::RGBA, glow::UNSIGNED_BYTE, 4),
				};
				let mut bytes = vec![0u8; texel_count * byte_count];
				raw.read_buffer(glow::COLOR_ATTACHMENT0 + index as u32);
				raw.read_pixels(0, 0, size, size, pixel_format, component_type, glow::PixelPackData::Slice(Some(&mut bytes)));
				result.push((format!("판 {} 색 {}", target_index, index), bytes));
			}
			if matches!(target_index, FULL | SINGLE) {
				let mut depth_bytes = vec![0u8; texel_count * 4];
				raw.read_pixels(0, 0, size, size, glow::DEPTH_COMPONENT, glow::FLOAT, glow::PixelPackData::Slice(Some(&mut depth_bytes)));
				let mut stencil_bytes = vec![0u8; texel_count];
				raw.read_pixels(0, 0, size, size, glow::STENCIL_INDEX, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut stencil_bytes)));
				result.push((format!("판 {} 깊이", target_index), depth_bytes));
				result.push((format!("판 {} 스텐실", target_index), stencil_bytes));
			}
		}
		assert_eq!(raw.get_error(), glow::NO_ERROR, "읽기");
	}
	result
}

//==============================================================================
/// 지금 길과 끼운 길에서 같은 줄을 돌려 견주기.
///
/// # 인자
/// - `name`: 갈래의 이름.
/// - `run`: 줄. (도중에 읽은 바이트를 준다)
//==============================================================================
fn compare_paths(name: &str, run: impl Fn(&GlContext, &mut Stage) -> Vec<u8>) {
	let execute = |gl: &GlContext| {
		let mut stage = Stage::new(gl);
		let read_bytes = run(gl, &mut stage);
		let mut result = read_targets(gl, &stage);
		result.push((String::from("도중에 읽은 것"), read_bytes));
		result
	};
	let direct = execute(&create_direct());
	let installed = execute(&create_installed());
	for ((part, direct_bytes), (_, installed_bytes)) in direct.iter().zip(&installed) {
		let difference_count = direct_bytes.iter().zip(installed_bytes).filter(|(direct_byte, installed_byte)| direct_byte != installed_byte).count();
		assert!(direct_bytes.len() == installed_bytes.len() && difference_count == 0, "{}: {} 이 다르다. (바이트 {} 가운데 {})", name, part, direct_bytes.len(), difference_count);
	}
}

//==============================================================================
/// 판의 네모를 도중에 읽기.
//==============================================================================
fn read_middle(gl: &GlContext, source: ReadSource, attachment_index: usize, rect: [i32; 4]) -> Vec<u8> {
	let mut bytes = vec![0u8; (rect[2] * rect[3]) as usize * 16];
	gl.read_device_target(source, attachment_index, rect, TextureFormat::Rgba32Float, &mut bytes).expect("읽기");
	bytes
}

//==============================================================================
/// 비우기는 가위, 색 쓰기, 깊이 쓰기, 스텐실 쓰기 마스크, 그릴 색 버퍼에 GL 과 똑같이 걸리고, 겹친 비우기는 뒤의 것이 남는다.
//==============================================================================
#[test]
fn clears_match_opengl() {
	let all_mask = glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT | glow::STENCIL_BUFFER_BIT;
	compare_paths("통째로 겹쳐 비우기", |gl, stage| unsafe {
		for target_index in [FULL, SINGLE, MULTISAMPLE, RESOLVE] {
			gl.bind_framebuffer(glow::FRAMEBUFFER, Some(stage.target_list[target_index]));
			gl.clear_color(1.0, 0.0, 0.5, 0.25);
			gl.clear_depth_f32(0.5);
			gl.clear_stencil(0x1FF);
			gl.clear(all_mask);
			gl.clear_color(0.0, 1.0, 0.0, 1.0);
			gl.clear(glow::COLOR_BUFFER_BIT);
			gl.clear_buffer_f32_slice(glow::DEPTH, 0, &[0.25]);
			gl.clear_buffer_i32_slice(glow::STENCIL, 0, &[7]);
		}
		Vec::new()
	});
	compare_paths("막힌 비우기", |gl, stage| unsafe {
		for (step, target_index) in [FULL, SINGLE, MULTISAMPLE, FULL, INTEGER].into_iter().enumerate() {
			gl.bind_framebuffer(glow::FRAMEBUFFER, Some(stage.target_list[target_index]));
			gl.disable(glow::SCISSOR_TEST);
			gl.color_mask(true, true, true, true);
			gl.depth_mask(true);
			gl.stencil_mask(0xFF);
			clear_colors(gl, target_index, [0.1 * step as f32, 0.2, 0.3, 0.4]);
			// 색은 막히고 깊이는 통째로, 스텐실은 비트 일부만.
			gl.color_mask(true, false, true, false);
			gl.stencil_mask(0x0F);
			clear_colors(gl, target_index, [0.9, 0.8, 0.7, 0.6]);
			gl.clear_buffer_depth_stencil(glow::DEPTH_STENCIL, 0, 0.125, 0xAA);
			gl.enable(glow::SCISSOR_TEST);
			gl.scissor(3, 2, 7, 40);
			clear_colors(gl, target_index, [0.5, 0.5, 0.5, 0.5]);
			gl.depth_mask(step % 2 == 0);
			gl.clear_buffer_depth_stencil(glow::DEPTH_STENCIL, 0, 0.75, 0x55);
			gl.scissor(-4, -4, 8, 8);
			clear_colors(gl, target_index, [1.0, 0.0, 1.0, 1.0]);
			gl.scissor(0, 0, 0, 9);
			clear_colors(gl, target_index, [0.0, 0.0, 0.0, 0.0]);
			gl.color_mask(false, false, false, false);
			gl.stencil_mask(0);
			gl.clear_stencil(3);
			gl.clear(glow::STENCIL_BUFFER_BIT);
		}
		Vec::new()
	});
	compare_paths("고른 색 버퍼만", |gl, stage| unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(stage.target_list[FULL]));
		gl.clear_color(0.5, 0.25, 0.125, 1.0);
		gl.draw_buffers(&[glow::NONE, glow::COLOR_ATTACHMENT1, glow::NONE]);
		gl.clear(glow::COLOR_BUFFER_BIT);
		gl.clear_buffer_f32_slice(glow::COLOR, 0, &[9.0, 9.0, 9.0, 9.0]);
		gl.draw_buffers(&[glow::NONE]);
		gl.clear(all_mask);
		gl.draw_buffers(&[glow::COLOR_ATTACHMENT0, glow::NONE, glow::COLOR_ATTACHMENT2]);
		gl.clear_buffer_f32_slice(glow::COLOR, 2, &[1.0, 1.0, 0.0, 1.0]);
		stage.draw(gl, FULL, false, 0, false, 1);
		gl.draw_buffers(&[glow::COLOR_ATTACHMENT0, glow::COLOR_ATTACHMENT1, glow::COLOR_ATTACHMENT2]);
		stage.draw(gl, FULL, false, 0, true, 1);
		Vec::new()
	});
	compare_paths("비우기만 하고 떠나 읽기", |gl, stage| unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(stage.target_list[SINGLE]));
		gl.clear_color(0.2, 0.4, 0.6, 0.8);
		gl.clear(glow::COLOR_BUFFER_BIT);
		let mut bytes = read_middle(gl, ReadSource::Current, 0, [0, 0, 5, 3]);
		gl.clear_color(0.6, 0.4, 0.2, 1.0);
		gl.clear(glow::COLOR_BUFFER_BIT);
		// 비운 판의 텍스처로 다른 판에 그린다.
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(stage.target_list[RESOLVE]));
		gl.bind_texture(glow::TEXTURE_2D, Some(stage.color_texture_table[SINGLE][0]));
		stage.draw(gl, RESOLVE, false, 0, false, 1);
		// 비우기를 적어 둔 채 그 텍스처에 쓰고, 다시 비우고 옮긴다.
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(stage.target_list[SINGLE]));
		gl.clear_color(1.0, 0.0, 0.0, 1.0);
		gl.clear(glow::COLOR_BUFFER_BIT);
		gl.write_device_texture(stage.color_texture_table[SINGLE][0], &TextureRegion { level: 0, layer: 0, origin: [2, 3], size: [4, 4] }, TextureFormat::Rgba8Unorm, &build_texels(5), 16);
		bytes.extend(read_middle(gl, ReadSource::Target(Some(stage.target_list[SINGLE])), 0, [0, 0, 9, 9]));
		gl.clear_buffer_depth_stencil(glow::DEPTH_STENCIL, 0, 0.375, 9);
		gl.blit_device_target(&BlitDescriptor::new_depth(Some(stage.target_list[SINGLE]), [0, 0, 16, 16], Some(stage.target_list[FULL]), [0, 0, 16, 16], true));
		bytes
	});
}

//==============================================================================
/// 판을 오가며 그리고, 도중에 버퍼와 텍스처를 고치고, 읽고 옮긴 뒤 이어 그려도 같다.
//==============================================================================
#[test]
fn drawing_between_edits_matches_opengl() {
	compare_paths("판을 오가며 그리기", |gl, stage| unsafe {
		gl.enable(glow::DEPTH_TEST);
		gl.enable(glow::BLEND);
		gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
		for step in 0..12 {
			let target_index = [FULL, SINGLE, MULTISAMPLE, INTEGER][step % 4];
			gl.bind_framebuffer(glow::FRAMEBUFFER, Some(stage.target_list[target_index]));
			gl.viewport((step % 3) as i32, 0, 14, 12 + (step % 5) as i32);
			gl.bind_framebuffer(glow::FRAMEBUFFER, Some(stage.target_list[RESOLVE]));
			gl.bind_framebuffer(glow::FRAMEBUFFER, Some(stage.target_list[target_index]));
			stage.draw(gl, target_index, step % 5 == 4, step % 2, step % 3 == 0, 1 + (step % 2) as i32);
		}
		Vec::new()
	});
	compare_paths("도중에 고치기", |gl, stage| unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(stage.target_list[SINGLE]));
		let region = TextureRegion { level: 0, layer: 0, origin: [0, 0], size: [4, 4] };
		for step in 0..6 {
			stage.draw(gl, SINGLE, false, step % 2, false, 1);
			// 이미 읽은 텍스처, 아직 읽지 않은 텍스처.
			gl.write_device_texture(stage.plane_texture_list[0], &region, TextureFormat::Rgba8Unorm, &build_texels(20 + step), 16);
			gl.write_device_texture(stage.plane_texture_list[2], &region, TextureFormat::Rgba8Unorm, &build_texels(40 + step), 16);
			gl.bind_texture(glow::TEXTURE_2D, Some(stage.plane_texture_list[0]));
			gl.write_device_buffer(stage.vertex_buffer, step * VERTEX_BYTE_COUNT, &to_bytes(&[0.1 * step as f32, 0.5, 0.0]), false);
			gl.write_device_buffer(stage.uniform_buffer, 0, &to_bytes(&[0.5 + 0.1 * step as f32, 1.0, 0.3 * step as f32, 1.0]), step % 2 == 0);
			gl.uniform_2_f32(gl.find_device_uniform(stage.program_list[0], "shift").as_ref(), 0.1 * step as f32, -0.05 * step as f32);
			stage.draw(gl, SINGLE, false, 0, true, 1);
		}
		gl.write_device_buffer(stage.index_buffer, 0, &[1, 0, 5, 0, 3, 0, 2, 0], false);
		stage.draw(gl, SINGLE, false, 0, true, 2);
		gl.set_device_texture_sampler(stage.plane_texture_list[0], &SamplerDescriptor::new(true, MipmapFilter::None, WrapMode::ClampToEdge));
		stage.draw(gl, SINGLE, false, 1, true, 1);
		Vec::new()
	});
	compare_paths("읽고 옮긴 뒤 이어 그리기", |gl, stage| unsafe {
		let target_list = stage.target_list.clone();
		let mut bytes = Vec::new();
		for step in 0..4 {
			gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target_list[FULL]));
			stage.draw(gl, FULL, false, 0, false, 1);
			bytes.extend(read_middle(gl, ReadSource::Current, 0, [1, 1, 7, 5]));
			stage.draw(gl, FULL, false, 1, step % 2 == 0, 1);
			gl.copy_device_target_to_texture(ReadSource::Target(Some(target_list[FULL])), [step * 2, 3], stage.plane_texture_list[0], &TextureRegion { level: 0, layer: 0, origin: [0, 1], size: [4, 3] });
			// 색 판 하나씩 옮기고, 크기를 바꿔 옮기고, 가위에 걸리게 옮긴다.
			gl.blit_device_target(&BlitDescriptor { source_attachment_index: 2, ..BlitDescriptor::new_color(Some(target_list[FULL]), [0, 0, 16, 16], Some(target_list[RESOLVE]), [0, 0, 16, 16]) });
			gl.blit_device_target(&BlitDescriptor { is_linear: true, ..BlitDescriptor::new_color(Some(target_list[RESOLVE]), [0, 0, 16, 16], Some(target_list[SINGLE]), [2, 2, 11, 9]) });
			gl.enable(glow::SCISSOR_TEST);
			gl.scissor(3, 4, 6, 5);
			gl.blit_device_target(&BlitDescriptor { target_attachment_index: 1, ..BlitDescriptor::new_color(Some(target_list[SINGLE]), [0, 0, 16, 16], Some(target_list[FULL]), [0, 0, 16, 16]) });
			gl.disable(glow::SCISSOR_TEST);
			gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target_list[FULL]));
			stage.draw(gl, FULL, false, 0, false, 2);
			gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target_list[MULTISAMPLE]));
			stage.draw(gl, MULTISAMPLE, false, 0, false, 1);
			gl.blit_device_target(&BlitDescriptor::new_color(Some(target_list[MULTISAMPLE]), [0, 0, 16, 16], Some(target_list[RESOLVE]), [0, 0, 16, 16]));
			gl.generate_device_texture_mipmap(stage.plane_texture_list[2]);
			gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target_list[MULTISAMPLE]));
			stage.draw(gl, MULTISAMPLE, false, 1, true, 1);
		}
		// 공개 읽기 함수도 같다. (행의 맞춤까지)
		gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(target_list[FULL]));
		gl.read_buffer(glow::COLOR_ATTACHMENT1);
		gl.pixel_store_i32(glow::PACK_ALIGNMENT, 8);
		let mut pixels = vec![0u8; 24 * 4];
		gl.read_buffer(glow::COLOR_ATTACHMENT2);
		gl.read_pixels(2, 1, 5, 4, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
		gl.read_buffer(glow::COLOR_ATTACHMENT0);
		bytes.extend(pixels);
		bytes
	});
}

//==============================================================================
/// 따로 묶은 샘플러, 프로그램마다의 유니폼, 한 유닛에 함께 묶인 2D 와 큐브, 지운 자원, 판의 붙임 바꾸기가 같다.
//==============================================================================
#[test]
fn bindings_and_deletes_match_opengl() {
	compare_paths("샘플러와 유니폼", |gl, stage| unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(stage.target_list[FULL]));
		for step in 0..8usize {
			gl.bind_sampler(0, [None, Some(stage.sampler_list[0]), Some(stage.sampler_list[1])][step % 3]);
			gl.bind_sampler(2, (step % 2 == 0).then_some(stage.sampler_list[0]));
			// 지금 그리는 프로그램이 아닌 것에 번갈아 쓴다.
			for (program_index, value) in [(0, step as f32 * 0.1), (1, 1.0 - step as f32 * 0.1)] {
				let program = stage.program_list[program_index];
				gl.use_program(Some(program));
				gl.uniform_1_f32(gl.find_device_uniform(program, "ratio").as_ref(), value);
				gl.uniform_2_f32_slice(gl.find_device_uniform(program, "shift").as_ref(), &[value * 0.3, -value * 0.2]);
				gl.uniform_1_f32(None, 5.0);
			}
			gl.set_device_constant_attribute(1, [0.1 * step as f32, 0.5, 1.0, 0.7]);
			gl.set_device_uniform_buffer(3, stage.uniform_buffer, Some(((step % 2) * 256, 16)));
			stage.draw(gl, FULL, false, step % 2, false, 1);
		}
		Vec::new()
	});
	compare_paths("한 유닛의 2D 와 큐브", |gl, stage| unsafe {
		// 2D 와 큐브를 유닛 0 에 함께 묶어 두고 프로그램만 바꾼다. 도중에 다른 텍스처를 올려 진짜 GL 의 묶음을 흔든다.
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(stage.target_list[SINGLE]));
		gl.bind_texture(glow::TEXTURE_CUBE_MAP, Some(stage.cube_texture));
		for step in 0..6 {
			stage.draw(gl, SINGLE, step % 2 == 0, 0, false, 1);
			gl.write_device_texture(stage.plane_texture_list[2], &TextureRegion { level: 0, layer: 0, origin: [0, 0], size: [4, 4] }, TextureFormat::Rgba8Unorm, &build_texels(60 + step), 16);
			gl.bind_texture(glow::TEXTURE_2D, Some(stage.plane_texture_list[step % 2]));
			gl.uniform_2_f32(gl.find_device_uniform(stage.program_list[(step % 2 == 0) as usize], "shift").as_ref(), 0.1 * step as f32, 0.0);
			stage.draw(gl, SINGLE, step % 2 == 0, 1, true, 1);
			stage.draw(gl, SINGLE, step % 2 != 0, 1, false, 1);
		}
		// 샘플러가 읽는 유닛을 옮긴다.
		gl.use_program(Some(stage.program_list[1]));
		gl.active_texture(glow::TEXTURE2);
		gl.bind_texture(glow::TEXTURE_CUBE_MAP, Some(stage.cube_texture));
		gl.uniform_1_i32_slice(gl.find_device_uniform(stage.program_list[1], "cubeTexture").as_ref(), &[2]);
		stage.draw(gl, SINGLE, true, 0, false, 1);
		stage.draw(gl, SINGLE, false, 0, false, 1);
		gl.bind_texture(glow::TEXTURE_CUBE_MAP, None);
		stage.draw(gl, SINGLE, false, 0, true, 1);
		Vec::new()
	});
	compare_paths("지운 자원", |gl, stage| unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(stage.target_list[SINGLE]));
		stage.draw(gl, SINGLE, false, 0, false, 1);
		// 읽은 텍스처를 지우고 같은 이름을 받을 새 텍스처로 그린다.
		gl.delete_device_texture(stage.plane_texture_list[0]);
		stage.plane_texture_list[0] = create_plane_texture(gl, 77, false);
		gl.bind_texture(glow::TEXTURE_2D, Some(stage.plane_texture_list[0]));
		gl.uniform_2_f32(gl.find_device_uniform(stage.program_list[0], "shift").as_ref(), 0.2, 0.1);
		stage.draw(gl, SINGLE, false, 0, false, 1);
		// 쓰는 중에 지운 프로그램은 다른 것을 쓸 때까지 그린다.
		let program = stage.program_list[0];
		gl.delete_device_program(program);
		gl.enable(glow::BLEND);
		gl.blend_func(glow::ONE, glow::ONE);
		gl.bind_vertex_array(Some(stage.vertex_input_list[1]));
		gl.draw_arrays(glow::TRIANGLES, 0, 3);
		let descriptor = ProgramDescriptor { label: "시험", vertex_source: VERTEX_SOURCE, fragment_source: PLANE_FRAGMENT_SOURCE, attribute_locations: &[("vertexPosition", 0), ("vertexColor", 1)], uniform_blocks: &[("TestBlock", 3)], is_deferred: true };
		stage.program_list[0] = gl.create_device_program(&descriptor).expect("프로그램");
		gl.draw_arrays(glow::TRIANGLES, 3, 3);
		// 비운 채, 그린 채 지운 판. (붙인 텍스처는 남는다)
		for is_drawn in [false, true] {
			gl.bind_framebuffer(glow::FRAMEBUFFER, Some(stage.target_list[RESOLVE]));
			gl.clear_color(0.3, 0.6, 0.9, 1.0);
			gl.clear(glow::COLOR_BUFFER_BIT);
			if is_drawn {
				gl.disable(glow::BLEND);
				stage.draw(gl, RESOLVE, true, 0, false, 1);
			}
			let texture = stage.color_texture_table[RESOLVE][0];
			gl.delete_device_render_target(stage.target_list[RESOLVE]);
			stage.target_list[RESOLVE] = gl.create_device_render_target(&RenderTargetDescriptor { label: "Resolve", colors: &[Some(RenderTargetAttachment::new_plane(texture))], depth_stencil: None, resolve_source: None }).expect("판");
		}
		// 묶인 정점 묶음과 유니폼 버퍼를 지우고 다시 짓는다.
		gl.delete_device_vertex_input(stage.vertex_input_list[0]);
		let mut builder = VertexInputBuilder::new();
		builder.add_buffer(stage.vertex_buffer, VERTEX_BYTE_COUNT, false, [(0, VertexFormat::Float3, 0), (1, VertexFormat::Float4, 12)]);
		stage.vertex_input_list[0] = gl.create_device_vertex_input(&builder.get_descriptor()).expect("정점 묶음");
		gl.set_device_index_buffer(stage.vertex_input_list[0], Some((stage.index_buffer, IndexFormat::Uint16)));
		gl.delete_device_buffer(stage.uniform_buffer);
		stage.uniform_buffer = gl.create_device_buffer(&BufferDescriptor::new_filled("시험", BufferKind::Uniform, BufferUpdate::EveryFrame, &to_bytes(&[1.0, 0.5, 0.25, 1.0]))).expect("유니폼");
		gl.set_device_uniform_buffer(3, stage.uniform_buffer, None);
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(stage.target_list[SINGLE]));
		stage.draw(gl, SINGLE, true, 0, true, 1);
		Vec::new()
	});
	compare_paths("붙임 바꾸기", |gl, stage| unsafe {
		// 한 판의 색 판에 텍스처를 번갈아 붙이며 그리고 비운다.
		let texture_list = [stage.color_texture_table[RESOLVE][0], stage.color_texture_table[SINGLE][0]];
		let target = stage.target_list[RESOLVE];
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target));
		for step in 0..4usize {
			gl.set_device_render_target_view(target, 0, Some(&TextureView { texture: texture_list[step % 2], level: 0, layer: 0 }));
			gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target));
			if step < 2 {
				gl.clear_color(0.1, 0.9, step as f32, 1.0);
				gl.clear(glow::COLOR_BUFFER_BIT);
			}
			else {
				stage.draw(gl, RESOLVE, false, step % 2, false, 1);
			}
		}
		gl.set_device_render_target_view(target, 0, Some(&TextureView { texture: texture_list[0], level: 0, layer: 0 }));
		Vec::new()
	});
}

//==============================================================================
/// 묶인 정점 묶음의 자리나 색을 버퍼 하나에서 읽게 하기. (꼴과 시작 자리와 나눗수를 마구 고른다, 버퍼는 정점 열 개보다 작지 않다)
//==============================================================================
unsafe fn point_random_attribute(gl: &GlContext, buffer: BufferHandle, sequence: &mut NumberSequence, location: u32) {
	let first_vertex = (sequence.read(2) * VERTEX_BYTE_COUNT) as i32;
	let stride = VERTEX_BYTE_COUNT as i32;
	unsafe {
		gl.bind_buffer(glow::ARRAY_BUFFER, Some(buffer));
		if location == 0 {
			gl.vertex_attrib_pointer_f32(0, 2 + sequence.read(2) as i32, glow::FLOAT, false, stride, first_vertex);
			return;
		}
		match sequence.read(4) {
			0 => gl.vertex_attrib_pointer_f32(1, 4, glow::UNSIGNED_BYTE, true, stride, first_vertex + 12),
			1 => gl.vertex_attrib_pointer_f32(1, 4, glow::UNSIGNED_SHORT, false, stride, first_vertex + 12),
			2 => gl.vertex_attrib_pointer_f32(1, 3, glow::FLOAT, false, stride, first_vertex + 12),
			_ => gl.vertex_attrib_pointer_f32(1, 4, glow::FLOAT, false, stride, first_vertex + 12),
		}
		gl.vertex_attrib_divisor(1, (sequence.read(3) == 0) as u32);
	}
}

//==============================================================================
/// 마구 고른 정점의 걸음 하나. (GL 식으로 짓기, 고치기, 지우기와, 앞단 함수로 지은 것과 섞기)
//==============================================================================
unsafe fn run_random_vertex_step(gl: &GlContext, stage: &mut Stage, sequence: &mut NumberSequence) {
	let (array_index, buffer_index) = (sequence.read(2), sequence.read(3));
	let buffer = stage.front_buffer_list[buffer_index];
	unsafe {
		match sequence.read(12) {
			0 | 1 => {
				gl.bind_buffer(glow::ARRAY_BUFFER, Some(buffer));
				gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &build_vertices(sequence.read(50), 10 + sequence.read(3)), sequence.pick(&[glow::STATIC_DRAW, glow::DYNAMIC_DRAW, glow::STREAM_DRAW]));
			}
			2 => {
				gl.bind_buffer(glow::ARRAY_BUFFER, Some(buffer));
				gl.buffer_sub_data_u8_slice(glow::ARRAY_BUFFER, (sequence.read(9) * VERTEX_BYTE_COUNT) as i32, &build_vertices(sequence.read(50), 1));
			}
			3..=5 => {
				gl.bind_vertex_array(Some(stage.front_vertex_array_list[array_index].0));
				let location = sequence.read(3).min(1) as u32;
				point_random_attribute(gl, buffer, sequence, location);
			}
			6 => {
				gl.bind_vertex_array(Some(stage.front_vertex_array_list[array_index].0));
				if sequence.read(2) == 0 {
					gl.disable_vertex_attrib_array(1);
				}
				else {
					gl.enable_vertex_attrib_array(1);
				}
			}
			7 => {
				gl.bind_vertex_array(Some(stage.front_vertex_array_list[array_index].0));
				let is_front = sequence.read(3) > 0;
				gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(if is_front { stage.front_index_buffer } else { stage.index_buffer }));
				if is_front {
					gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, &build_wide_indices(sequence.read(9), 12 + sequence.read(2) * 3), glow::STATIC_DRAW);
				}
				stage.front_vertex_array_list[array_index].1 = is_front;
			}
			8 => {
				// 묶인 묶음에서는 풀리고, 묶이지 않은 묶음은 지운 버퍼를 이어 읽는다.
				let bound_vertex_array = gl.get_parameter_vertex_array(glow::VERTEX_ARRAY_BINDING);
				gl.delete_buffer(buffer);
				let replacing_buffer = gl.create_buffer().expect("버퍼");
				stage.front_buffer_list[buffer_index] = replacing_buffer;
				gl.bind_buffer(glow::ARRAY_BUFFER, Some(replacing_buffer));
				gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &build_vertices(sequence.read(50), 10), glow::STATIC_DRAW);
				if bound_vertex_array.is_some() {
					for location in 0..2 {
						point_random_attribute(gl, replacing_buffer, sequence, location);
					}
				}
			}
			9 => {
				gl.delete_vertex_array(stage.front_vertex_array_list[array_index].0);
				let vertex_array = stage.create_front_vertex_array(gl, buffer_index);
				stage.front_vertex_array_list[array_index] = (vertex_array, true);
			}
			10 => {
				let vertex_array = stage.front_vertex_array_list[array_index].0;
				match sequence.read(3) {
					0 => gl.write_device_buffer(buffer, 0, &build_vertices(sequence.read(50), 10 + sequence.read(2)), true),
					1 => {
						gl.set_device_index_buffer(vertex_array, Some((stage.index_buffer, IndexFormat::Uint16)));
						stage.front_vertex_array_list[array_index].1 = false;
					}
					_ => {
						let mut builder = VertexInputBuilder::new();
						builder.add_buffer(sequence.pick(&[buffer, stage.vertex_buffer]), VERTEX_BYTE_COUNT, false, [(1, VertexFormat::Float4, 12)]);
						gl.add_device_vertex_attributes(vertex_array, &builder.get_descriptor());
					}
				}
			}
			_ => {
				// 앞단 함수로 지은 묶음을 GL 식으로 고친다. (아홉 정점짜리 버퍼로 되돌리기도 한다)
				gl.bind_vertex_array(Some(stage.vertex_input_list[sequence.read(2)]));
				if sequence.read(3) == 0 {
					gl.bind_buffer(glow::ARRAY_BUFFER, Some(stage.vertex_buffer));
					gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, VERTEX_BYTE_COUNT as i32, 0);
				}
				else {
					point_random_attribute(gl, buffer, sequence, 0);
				}
			}
		}
	}
}

//==============================================================================
/// 마구 고른 걸음 하나. (상태, 묶기, 비우기, 그리기, 올리기, 판 바꾸기, 지우기)
///
/// # 돌려줌
/// 읽은 것이 있으면 그 바이트.
//==============================================================================
unsafe fn run_random_step(gl: &GlContext, stage: &mut Stage, sequence: &mut NumberSequence, target_index: &mut usize) -> Vec<u8> {
	let coin = |sequence: &mut NumberSequence| sequence.read(2) == 0;
	let set_capability = |capability: u32, is_enabled: bool| unsafe {
		if is_enabled {
			gl.enable(capability);
		}
		else {
			gl.disable(capability);
		}
	};
	let factor_list = [glow::ZERO, glow::ONE, glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA, glow::DST_COLOR, glow::ONE_MINUS_DST_ALPHA, glow::CONSTANT_COLOR];
	let compare_list = [glow::ALWAYS, glow::EQUAL, glow::LESS, glow::LEQUAL, glow::GREATER, glow::NEVER];
	let operation_list = [glow::KEEP, glow::ZERO, glow::REPLACE, glow::INCR_WRAP, glow::DECR, glow::INVERT];
	unsafe {
		match sequence.read(42) {
			0..=2 => {
				*target_index = sequence.read(5);
				gl.bind_framebuffer(glow::FRAMEBUFFER, Some(stage.target_list[*target_index]));
			}
			3 => set_capability(sequence.pick(&[glow::BLEND, glow::CULL_FACE, glow::DEPTH_TEST, glow::POLYGON_OFFSET_FILL, glow::SCISSOR_TEST, glow::STENCIL_TEST, glow::SAMPLE_ALPHA_TO_COVERAGE]), coin(sequence)),
			4 => gl.blend_func_separate(sequence.pick(&factor_list), sequence.pick(&factor_list), sequence.pick(&factor_list[..4]), sequence.pick(&factor_list[..4])),
			5 => {
				gl.blend_equation_separate(sequence.pick(&[glow::FUNC_ADD, glow::MAX, glow::FUNC_SUBTRACT]), glow::FUNC_ADD);
				gl.blend_color(sequence.read(3) as f32 * 0.5, 0.25, 0.75, 0.5);
			}
			6 => {
				gl.depth_func(sequence.pick(&compare_list));
				gl.depth_mask(coin(sequence));
			}
			7 => {
				gl.stencil_func(sequence.pick(&compare_list), sequence.read(8) as i32, sequence.pick(&[0xFF, 0x0F]));
				gl.stencil_op(sequence.pick(&operation_list), sequence.pick(&operation_list), sequence.pick(&operation_list));
				gl.stencil_mask(sequence.pick(&[0xFF, 0x3C, 0]));
			}
			8 => gl.color_mask(coin(sequence), coin(sequence), coin(sequence), coin(sequence)),
			9 => gl.scissor(sequence.read(8) as i32 - 2, sequence.read(8) as i32 - 2, sequence.read(18) as i32, sequence.read(18) as i32),
			10 => gl.viewport(sequence.read(6) as i32 - 2, sequence.read(6) as i32 - 2, 4 + sequence.read(16) as i32, 4 + sequence.read(16) as i32),
			11 => {
				gl.cull_face(sequence.pick(&[glow::FRONT, glow::BACK]));
				gl.front_face(sequence.pick(&[glow::CW, glow::CCW]));
				gl.polygon_offset(sequence.read(3) as f32 - 1.0, sequence.read(5) as f32 * 100.0);
			}
			12 | 13 => {
				gl.clear_color(sequence.read(5) as f32 * 0.25, 0.5, sequence.read(3) as f32 * 0.5, 1.0);
				gl.clear_depth_f32(sequence.read(5) as f32 * 0.25);
				gl.clear_stencil(sequence.read(256) as i32);
				let mask = sequence.pick(&[glow::COLOR_BUFFER_BIT, glow::DEPTH_BUFFER_BIT, glow::STENCIL_BUFFER_BIT, glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT, glow::DEPTH_BUFFER_BIT | glow::STENCIL_BUFFER_BIT]);
				// 정수 색 판에 glClear 의 색은 정해지지 않는다.
				gl.clear(if *target_index == INTEGER { mask & !glow::COLOR_BUFFER_BIT } else { mask });
			}
			14 => clear_colors(gl, *target_index, [sequence.read(5) as f32 * 0.25, 0.75, 0.0, sequence.read(3) as f32 * 0.5]),
			15 => {
				let color_count = COLOR_FORMAT_TABLE[*target_index].len();
				let kept_mask = sequence.read(1 << color_count);
				let list: Vec<u32> = (0..color_count).map(|index| if kept_mask & (1 << index) != 0 { glow::COLOR_ATTACHMENT0 + index as u32 } else { glow::NONE }).collect();
				gl.draw_buffers(&list);
			}
			16 => {
				// 옮겨 받는 판이 아닌 판에서만 SINGLE 의 색을 읽는다. (그리는 판의 텍스처를 읽지 않게)
				let texture = if sequence.read(4) == 0 { stage.color_texture_table[SINGLE][0] } else { sequence.pick(&stage.plane_texture_list) };
				gl.active_texture(sequence.pick(&[glow::TEXTURE0, glow::TEXTURE2]));
				gl.bind_texture(glow::TEXTURE_2D, Some(texture));
			}
			17 => {
				gl.active_texture(sequence.pick(&[glow::TEXTURE0, glow::TEXTURE2]));
				gl.bind_texture(glow::TEXTURE_CUBE_MAP, if sequence.read(3) == 0 { None } else { Some(stage.cube_texture) });
			}
			18 => gl.bind_sampler(sequence.pick(&[0, 2]), sequence.pick_optional(&stage.sampler_list)),
			19 => {
				let program = sequence.pick(&stage.program_list);
				gl.use_program(Some(program));
				gl.uniform_1_f32(gl.find_device_uniform(program, "ratio").as_ref(), sequence.read(5) as f32 * 0.25);
				gl.uniform_2_f32(gl.find_device_uniform(program, "shift").as_ref(), sequence.read(5) as f32 * 0.1 - 0.2, sequence.read(5) as f32 * 0.1 - 0.2);
			}
			20 => {
				// 판에 붙은 텍스처에도 쓴다.
				let texture = if sequence.read(3) == 0 { stage.color_texture_table[SINGLE][0] } else { sequence.pick(&stage.plane_texture_list) };
				gl.write_device_texture(texture, &TextureRegion { level: 0, layer: 0, origin: [0, sequence.read(4) as u32], size: [4, 1] }, TextureFormat::Rgba8Unorm, &build_texels(sequence.read(100))[..16], 16);
			}
			21 => gl.write_device_buffer(stage.vertex_buffer, sequence.read(9) * VERTEX_BYTE_COUNT, &to_bytes(&[sequence.read(9) as f32 * 0.2 - 0.8, sequence.read(9) as f32 * 0.2 - 0.8, 0.0]), false),
			22 => {
				gl.write_device_buffer(stage.uniform_buffer, 0, &to_bytes(&[sequence.read(5) as f32 * 0.25, 1.0, 0.5, 1.0]), false);
				gl.set_device_uniform_buffer(3, stage.uniform_buffer, sequence.pick(&[None, Some((0, 16)), Some((256, 16))]));
			}
			23 => gl.set_device_constant_attribute(1, [sequence.read(5) as f32 * 0.25, 1.0, 0.5, 0.75]),
			24 if sequence.read(3) == 0 => {
				// 통째로 푼다. (가위가 걸려 있으면 하나씩 옮기는 길로 간다)
				gl.resolve_device_target(&ResolveDescriptor::new_color(stage.target_list[MULTISAMPLE], Some(stage.target_list[RESOLVE]), [SIZE, SIZE]));
				*target_index = RESOLVE;
			}
			24 => {
				let source_index = sequence.pick(&[FULL, SINGLE, MULTISAMPLE]);
				let shift = if source_index == MULTISAMPLE { 0 } else { sequence.read(4) as i32 };
				gl.blit_device_target(&BlitDescriptor::new_color(Some(stage.target_list[source_index]), [shift, 0, 12 + shift, 13], Some(stage.target_list[RESOLVE]), [0, 0, 12, 13]));
				*target_index = RESOLVE;
			}
			25 => {
				gl.copy_device_target_to_texture(ReadSource::Target(Some(stage.target_list[SINGLE])), [sequence.read(8) as i32, 0], sequence.pick(&stage.plane_texture_list), &TextureRegion { level: 0, layer: 0, origin: [0, 0], size: [4, 4] });
			}
			26 => {
				return read_middle(gl, ReadSource::Target(Some(stage.target_list[SINGLE])), 0, [sequence.read(8) as i32, sequence.read(8) as i32, 5, 5]);
			}
			27 => match sequence.read(4) {
				0 => gl.generate_device_texture_mipmap(stage.plane_texture_list[2]),
				1 => gl.flush(),
				2 => {
					let texture_index = sequence.read(2);
					gl.delete_device_texture(stage.plane_texture_list[texture_index]);
					stage.plane_texture_list[texture_index] = create_plane_texture(gl, sequence.read(100), false);
				}
				_ => {
					// 판과 색 텍스처를 통째로 다시 짓는다.
					let replaced_index = sequence.pick(&[SINGLE, RESOLVE]);
					gl.delete_device_render_target(stage.target_list[replaced_index]);
					gl.delete_device_texture(stage.color_texture_table[replaced_index][0]);
					(stage.target_list[replaced_index], stage.color_texture_table[replaced_index]) = create_target(gl, replaced_index);
					*target_index = replaced_index;
					gl.bind_framebuffer(glow::FRAMEBUFFER, Some(stage.target_list[replaced_index]));
					for capability in [glow::SCISSOR_TEST, glow::BLEND, glow::STENCIL_TEST] {
						gl.disable(capability);
					}
					gl.color_mask(true, true, true, true);
					gl.depth_mask(true);
					gl.stencil_mask(0xFF);
					clear_colors(gl, replaced_index, [0.5, 0.25, 0.0, 1.0]);
					gl.clear(glow::DEPTH_BUFFER_BIT | glow::STENCIL_BUFFER_BIT);
				}
			},
			28..=32 => run_random_vertex_step(gl, stage, sequence),
			_ => {
				// 그리는 판의 텍스처를 읽는 그리기는 GL 에서도 결과가 정해지지 않는다. (판을 새로 지으면 그 색 텍스처가 유닛에 묶인 채 남는다) 알파 덮기의 무늬도 기기가 정한다.
				let is_feedback = [glow::TEXTURE0, glow::TEXTURE2].iter().any(|unit| stage.color_texture_table[*target_index].iter().any(|texture| glstatecache::is_texture_bound(gl, *unit, glow::TEXTURE_2D, Some(*texture))));
				let is_cube = sequence.read(3) == 0;
				let (vertex_input_index, is_indexed, instance_count) = (sequence.read(2), coin(sequence), 1 + sequence.read(2) as i32);
				let (is_front, is_wide_wanted) = (coin(sequence), coin(sequence));
				if !is_feedback {
					gl.bind_framebuffer(glow::FRAMEBUFFER, Some(stage.target_list[*target_index]));
					if is_front {
						stage.draw_front(gl, *target_index, is_cube, vertex_input_index, is_indexed, instance_count, is_wide_wanted);
					}
					else {
						stage.draw(gl, *target_index, is_cube, vertex_input_index, is_indexed, instance_count);
					}
				}
			}
		}
	}
	Vec::new()
}

//==============================================================================
/// 마구 섞은 호출 줄 여럿이 두 길에서 같다. (도중에 읽은 바이트까지)
//==============================================================================
#[test]
fn random_calls_match_opengl() {
	const LINE_COUNT: u64 = 200;
	const STEP_COUNT: usize = 120;
	let execute = |gl: &GlContext| {
		let mut result_list = Vec::new();
		for line in 0..LINE_COUNT {
			let mut stage = Stage::new(gl);
			let mut sequence = NumberSequence(line * 7919 + 11);
			let mut target_index = RESOLVE;
			let mut read_bytes = Vec::new();
			for _ in 0..STEP_COUNT {
				read_bytes.extend(unsafe { run_random_step(gl, &mut stage, &mut sequence, &mut target_index) });
			}
			let mut result = read_targets(gl, &stage);
			result.push((String::from("도중에 읽은 것"), read_bytes));
			result_list.push(result);
			reset_direct_state(gl);
		}
		result_list
	};
	let direct = execute(&create_direct());
	let installed = execute(&create_installed());
	let mut mismatch_list = Vec::new();
	for (line, (direct_result, installed_result)) in direct.iter().zip(&installed).enumerate() {
		for ((part, direct_bytes), (_, installed_bytes)) in direct_result.iter().zip(installed_result) {
			if direct_bytes != installed_bytes {
				mismatch_list.push(format!("{} 줄의 {}", line, part));
			}
		}
	}
	println!("마구 섞은 호출: 줄 {} 개, 줄마다 {} 걸음, 다른 것 {}", LINE_COUNT, STEP_COUNT, mismatch_list.len());
	assert!(mismatch_list.is_empty(), "{:?}", &mismatch_list[..mismatch_list.len().min(20)]);
}

//==============================================================================
/// 다음 줄을 위해 상태를 GL 의 처음 값으로. (날 GL 로 읽느라 바뀐 것도 잊는다, 두 길이 같은 호출을 받는다)
//==============================================================================
fn reset_direct_state(gl: &GlContext) {
	glstatecache::reset(gl);
	unsafe {
		for capability in [glow::BLEND, glow::CULL_FACE, glow::DEPTH_TEST, glow::POLYGON_OFFSET_FILL, glow::SCISSOR_TEST, glow::STENCIL_TEST, glow::SAMPLE_ALPHA_TO_COVERAGE] {
			gl.disable(capability);
		}
		gl.color_mask(true, true, true, true);
		gl.depth_mask(true);
		gl.stencil_mask(0xFF);
		gl.clear_depth_f32(1.0);
		gl.clear_stencil(0);
		gl.bind_sampler(0, None);
		gl.bind_sampler(2, None);
		for unit in [glow::TEXTURE2, glow::TEXTURE0] {
			gl.active_texture(unit);
			gl.bind_texture(glow::TEXTURE_CUBE_MAP, None);
		}
	}
}

//==============================================================================
/// 2D 그리기와 바깥 패스를 섞은 화면이 두 길에서 같다. (묶음, 자르기, 불투명도 층, 섞기 모드, 뒤 흐림, 글자, 게임 셰이더의 3D)
//==============================================================================
#[test]
fn graphic_with_external_passes_matches_opengl() {
	use crate::base::color::Color;
	use crate::base::rect::Rect;
	use crate::base::vector2::Vector2;
	use crate::core::graphic::BlendMode;
	use crate::graphics3d::rendertarget::{RenderTarget, RenderTargetOptions};
	const VIEW_SIZE: i32 = 64;
	let execute = |gl: Rc<GlContext>| {
		let mut graphic = Graphic::new_with_context(gl.clone(), false, crate::core::colorspace::ColorSpace::Gamma).expect("그래픽");
		let gl: &GlContext = &gl;
		let render_target = RenderTarget::new(gl, VIEW_SIZE, VIEW_SIZE, true, Some(RenderTargetOptions { use_stencil: true, ..RenderTargetOptions::default() })).expect("판");
		let mut stage = Stage::new(gl);
		let mut result = Vec::new();
		for frame in 0..3 {
			gl.begin_device_frame([VIEW_SIZE as u32, VIEW_SIZE as u32]);
			render_target.bind(gl);
			graphic.apply_settings(VIEW_SIZE, VIEW_SIZE);
			graphic.set_fill_color(Color::create_from_bytes(40, 80, 160, 255));
			graphic.draw_rect(Rect::create(0.0, 0.0, 64.0, 64.0));
			graphic.set_fill_color(Color::create_from_bytes(255, 200, 40, 180));
			graphic.draw_circle(Vector2::create(20.0 + frame as f64 * 3.0, 20.0), 12.0);
			graphic.begin_clip_rect(Rect::create(8.0, 8.0, 40.0, 44.0), 6.0);
			graphic.run_external_pass(true, |gl| unsafe {
				gl.enable(glow::DEPTH_TEST);
				gl.depth_func(glow::LEQUAL);
				gl.enable(glow::CULL_FACE);
				gl.disable(glow::BLEND);
				gl.viewport(4, 4, 50, 50);
				gl.active_texture(glow::TEXTURE0);
				gl.bind_texture(glow::TEXTURE_2D, Some(stage.plane_texture_list[0]));
				gl.set_device_uniform_buffer(3, stage.uniform_buffer, None);
				stage.draw(gl, SINGLE, false, 0, false, 1);
				gl.blend_func(glow::ZERO, glow::ONE);
				gl.color_mask(false, true, false, true);
				gl.active_texture(glow::TEXTURE2);
			});
			graphic.set_blend_mode(BlendMode::Multiply);
			graphic.set_fill_color(Color::create_from_bytes(200, 120, 255, 255));
			graphic.draw_rect(Rect::create(12.0, 24.0, 30.0, 30.0));
			graphic.set_blend_mode(BlendMode::Overlay);
			graphic.draw_rect(Rect::create(20.0, 10.0, 30.0, 12.0));
			graphic.set_blend_mode(BlendMode::Normal);
			graphic.end_clip_rect();
			graphic.begin_opacity_layer();
			graphic.draw_circle(Vector2::create(44.0, 40.0), 14.0);
			graphic.run_external_pass(false, |gl| unsafe {
				gl.scissor(30, 10, 12, 12);
				gl.enable(glow::SCISSOR_TEST);
				gl.clear_color(0.0, 1.0, 0.5, 1.0);
				gl.clear(glow::COLOR_BUFFER_BIT);
			});
			graphic.end_opacity_layer();
			graphic.draw_backdrop_blur(Rect::create(4.0, 30.0, 40.0, 24.0), 5.0, 4.0);
			graphic.draw_fill_text("ab", 10.0, 50.0);
			graphic.end_frame();
			let mut bytes = vec![0u8; (VIEW_SIZE * VIEW_SIZE * 4) as usize];
			gl.read_device_target(ReadSource::Target(render_target.get_framebuffer()), 0, [0, 0, VIEW_SIZE, VIEW_SIZE], TextureFormat::Rgba8Unorm, &mut bytes).expect("읽기");
			assert!(bytes.as_chunks::<4>().0.iter().collect::<HashSet<_>>().len() > 40, "여러 색이 그려졌다");
			result.push(bytes);
			gl.write_device_texture(stage.plane_texture_list[0], &TextureRegion { level: 0, layer: 0, origin: [0, 0], size: [4, 4] }, TextureFormat::Rgba8Unorm, &build_texels(90 + frame), 16);
			stage.plane_texture_list.swap(0, 1);
			gl.end_device_frame();
			assert_eq!(unsafe { glstatecache::tests::load_current_opengl().get_error() }, glow::NO_ERROR);
		}
		result
	};
	let direct = execute(create_direct());
	let installed = execute(create_installed());
	for (frame, (direct_bytes, installed_bytes)) in direct.iter().zip(&installed).enumerate() {
		assert!(direct_bytes == installed_bytes, "{} 프레임이 다르다", frame);
	}
}

//==============================================================================
/// 엔진 화면 판(멀티샘플)에 그리고 읽은 화면이 두 길에서 같다. (읽기 앞에 푸는 것과, 화면에서 떠 오는 뒤 흐림과 섞기까지)
//==============================================================================
#[test]
fn engine_screen_target_matches_opengl() {
	use crate::base::color::Color;
	use crate::base::rect::Rect;
	use crate::base::vector2::Vector2;
	use crate::core::graphic::BlendMode;
	let execute = |gl: Rc<GlContext>, sample_count: i32| {
		let mut graphic = Graphic::new_with_context(gl.clone(), false, crate::core::colorspace::ColorSpace::Gamma).expect("그래픽");
		graphic.set_screen_msaa_path(crate::core::qualitysettings::ScreenMsaaPath::Engine);
		graphic.set_screen_sample_count(sample_count);
		let mut result = Vec::new();
		for frame in 0..2 {
			gl.begin_device_frame([48, 32]);
			graphic.begin_screen_frame(48, 32);
			graphic.apply_settings(48, 32);
			graphic.set_fill_color(Color::create_from_bytes(200, 40, 90, 255));
			graphic.draw_circle(Vector2::create(16.0 + frame as f64, 14.0), 11.0);
			graphic.set_blend_mode(BlendMode::Screen);
			graphic.set_fill_color(Color::create_from_bytes(20, 160, 90, 200));
			graphic.draw_circle(Vector2::create(26.0, 18.0), 10.0);
			graphic.set_blend_mode(BlendMode::Difference);
			graphic.draw_rect(Rect::create(4.0, 4.0, 20.0, 9.0));
			graphic.set_blend_mode(BlendMode::Normal);
			graphic.draw_backdrop_blur(Rect::create(20.0, 8.0, 24.0, 18.0), 4.0, 3.0);
			graphic.end_frame();
			result.push(graphic.read_framebuffer_pixels());
			gl.end_device_frame();
		}
		assert_eq!(unsafe { glstatecache::tests::load_current_opengl().get_error() }, glow::NO_ERROR);
		result
	};
	for sample_count in [2, 4] {
		assert!(execute(create_direct(), sample_count) == execute(create_installed(), sample_count), "표본 {}", sample_count);
	}
}

//==============================================================================
/// 부른 차례와 지금 열린 것. (RecordingDevice 와 시험이 나눠 든다)
//==============================================================================
#[derive(Default)]
struct DeviceRecord {
	call_list: Vec<String>,
	is_frame_open: bool,
	is_pass_open: bool,
	live_texture_set: HashSet<TextureHandle>,
	/// 연 패스가 읽었거나 그리는 텍스처. (패스 안에서 쓰면 안 되는 것)
	used_texture_set: HashSet<TextureHandle>,
	/// 연 패스의 판.
	open_target: Option<RenderTargetHandle>,
	/// 판마다 붙인 텍스처. (색 판 번호 차례)
	attachment_table: HashMap<RenderTargetHandle, Vec<Option<TextureHandle>>>,
	/// 창의 꼴. (창 없는 컨텍스트의 화면에는 붙은 것이 없어 시험이 정한다)
	screen_signature: Option<TargetSignature>,
	/// 살아 있는 버퍼와 그 크기.
	buffer_size_table: HashMap<BufferHandle, usize>,
	/// 살아 있는 정점 묶음과 칸마다의 버퍼, 색인 버퍼.
	vertex_input_table: HashMap<VertexInputHandle, (Vec<BufferHandle>, Option<BufferHandle>)>,
	/// 연 패스에서 고른 정점 묶음.
	chosen_vertex_input: Option<VertexInputHandle>,
	/// 버퍼와 정점 묶음을 짓고 고치고 지운 것. (call_list 와 따로)
	vertex_call_list: Vec<String>,
	/// 지은 프로그램의 이름.
	program_name_list: Vec<String>,
}

//==============================================================================
/// 부른 트레이트 함수를 적고 약속을 보는 장치. (일은 안의 장치가 한다)
//==============================================================================
struct RecordingDevice {
	inner: Box<dyn GraphicsDevice>,
	record: Rc<RefCell<DeviceRecord>>,
}

impl RecordingDevice {
	//==============================================================================
	/// 부른 것 적기.
	//==============================================================================
	fn note(&self, text: String) {
		self.record.borrow_mut().call_list.push(text);
	}

	//==============================================================================
	/// 연 패스의 판에 붙은 텍스처. (패스가 없으면 빈 목록)
	//==============================================================================
	fn list_open_attachments(&self) -> Vec<Option<TextureHandle>> {
		let record = self.record.borrow();
		record.open_target.and_then(|open_target| record.attachment_table.get(&open_target)).cloned().unwrap_or_default()
	}

	//==============================================================================
	/// 패스 안에서만 부르는 것. (아니면 멈춘다)
	//==============================================================================
	fn note_in_pass(&self, text: String) {
		assert!(self.record.borrow().is_pass_open, "패스 밖에서 불렀다: {}", text);
		self.note(text);
	}

	//==============================================================================
	/// 프레임 안, 패스 밖에서만 부르는 것. (아니면 멈춘다)
	//==============================================================================
	fn note_between_passes(&self, text: String) {
		assert!(self.record.borrow().is_frame_open && !self.record.borrow().is_pass_open, "프레임 밖이나 패스 안에서 불렀다: {}", text);
		self.note(text);
	}
}

impl GraphicsDevice for RecordingDevice {
	forward_calls! {
		get_name() -> &str;
		get_limits() -> &DeviceLimits;
		read_format_support(format: TextureFormat) -> FormatSupport;
		set_texture_sampler(texture: TextureHandle, sampler: &SamplerDescriptor);
		create_sampler(sampler: &SamplerDescriptor) -> Result<SamplerHandle, String>;
		delete_sampler(sampler: SamplerHandle);
		read_vertex_layout(vertex_input: VertexInputHandle) -> u32;
		create_surface(descriptor: &SurfaceDescriptor) -> Result<SurfaceHandle, String>;
		read_surface_sample_count(surface: SurfaceHandle) -> u32;
		delete_surface(surface: SurfaceHandle);
		check_render_target(render_target: RenderTargetHandle) -> Result<(), String>;
		is_program_built(program: ProgramHandle) -> bool;
		finish_program(program: ProgramHandle) -> Result<(), String>;
		set_program_uniform_block(program: ProgramHandle, block_name: &str, block_binding: u32);
		find_attribute(program: ProgramHandle, name: &str) -> Option<u32>;
		list_integer_attributes(program: ProgramHandle) -> Vec<String>;
		list_samplers(program: ProgramHandle) -> Vec<ProgramSampler>;
		find_uniform(program: ProgramHandle, name: &str) -> Option<GlUniformLocation>;
		delete_program(program: ProgramHandle);
		prepare_pipeline(descriptor: &PipelineDescriptor);
		begin_timer(previous_timer: Option<TimerHandle>) -> Option<TimerHandle>;
		end_timer();
		read_timer(timer: TimerHandle) -> Option<u64>;
		take_timer_disjoint() -> bool;
		delete_timer(timer: TimerHandle);
	}

	fn create_buffer(&self, descriptor: &BufferDescriptor) -> Result<BufferHandle, String> {
		let buffer = self.inner.create_buffer(descriptor)?;
		let mut record = self.record.borrow_mut();
		record.buffer_size_table.insert(buffer, descriptor.byte_count);
		record.vertex_call_list.push(format!("create_buffer {:?} {}", descriptor.kind, descriptor.byte_count));
		Ok(buffer)
	}

	fn delete_buffer(&self, buffer: BufferHandle) {
		let mut record = self.record.borrow_mut();
		assert!(record.buffer_size_table.remove(&buffer).is_some(), "지운 버퍼를 다시 지웠다");
		record.vertex_call_list.push(String::from("delete_buffer"));
		drop(record);
		self.inner.delete_buffer(buffer);
	}

	fn create_vertex_input(&self, descriptor: &VertexInputDescriptor) -> Result<VertexInputHandle, String> {
		for attribute in descriptor.attributes {
			let stride = descriptor.layouts[attribute.buffer_slot as usize].stride;
			assert!(attribute.offset + attribute.format.read_byte_count() <= stride, "속성이 걸음 {} 을 벗어난다. ({:?})", stride, attribute);
		}
		let vertex_input = self.inner.create_vertex_input(descriptor)?;
		let mut record = self.record.borrow_mut();
		record.vertex_input_table.insert(vertex_input, (descriptor.buffers.iter().map(|(buffer, _)| *buffer).collect(), descriptor.index.map(|(buffer, _)| buffer)));
		record.vertex_call_list.push(format!("create_vertex_input 칸 {} 색인 {:?}", descriptor.buffers.len(), descriptor.index.map(|(_, index_format)| index_format)));
		Ok(vertex_input)
	}

	fn add_vertex_attributes(&self, vertex_input: VertexInputHandle, descriptor: &VertexInputDescriptor) {
		let mut record = self.record.borrow_mut();
		record.vertex_input_table.get_mut(&vertex_input).expect("지운 정점 묶음을 고쳤다").0.extend(descriptor.buffers.iter().map(|(buffer, _)| *buffer));
		record.vertex_call_list.push(String::from("add_vertex_attributes"));
		drop(record);
		self.inner.add_vertex_attributes(vertex_input, descriptor);
	}

	fn set_vertex_buffer(&self, vertex_input: VertexInputHandle, buffer_slot: u32, buffer: BufferHandle, byte_offset: usize) {
		let mut record = self.record.borrow_mut();
		record.vertex_input_table.get_mut(&vertex_input).expect("지운 정점 묶음을 고쳤다").0[buffer_slot as usize] = buffer;
		record.vertex_call_list.push(format!("set_vertex_buffer {} {}", buffer_slot, byte_offset));
		drop(record);
		self.inner.set_vertex_buffer(vertex_input, buffer_slot, buffer, byte_offset);
	}

	fn set_index_buffer(&self, vertex_input: VertexInputHandle, index: Option<(BufferHandle, IndexFormat)>) {
		let mut record = self.record.borrow_mut();
		record.vertex_input_table.get_mut(&vertex_input).expect("지운 정점 묶음을 고쳤다").1 = index.map(|(buffer, _)| buffer);
		record.vertex_call_list.push(format!("set_index_buffer {:?}", index.map(|(_, index_format)| index_format)));
		drop(record);
		self.inner.set_index_buffer(vertex_input, index);
	}

	fn delete_vertex_input(&self, vertex_input: VertexInputHandle) {
		let mut record = self.record.borrow_mut();
		assert!(record.vertex_input_table.remove(&vertex_input).is_some(), "지운 정점 묶음을 다시 지웠다");
		if record.chosen_vertex_input == Some(vertex_input) {
			record.chosen_vertex_input = None;
		}
		record.vertex_call_list.push(String::from("delete_vertex_input"));
		drop(record);
		self.inner.delete_vertex_input(vertex_input);
	}

	fn create_texture(&self, descriptor: &TextureDescriptor) -> Result<TextureHandle, String> {
		let texture = self.inner.create_texture(descriptor)?;
		self.record.borrow_mut().live_texture_set.insert(texture);
		Ok(texture)
	}

	fn delete_texture(&self, texture: TextureHandle) {
		assert!(self.record.borrow_mut().live_texture_set.remove(&texture), "지운 텍스처를 다시 지웠다");
		assert!(!self.list_open_attachments().contains(&Some(texture)), "그리는 판의 텍스처를 패스 안에서 지웠다");
		self.record.borrow_mut().used_texture_set.remove(&texture);
		self.inner.delete_texture(texture);
	}

	fn create_render_target(&self, descriptor: &RenderTargetDescriptor) -> Result<RenderTargetHandle, String> {
		let render_target = self.inner.create_render_target(descriptor)?;
		let texture_list = descriptor.colors.iter().map(|color| match color {
			Some(RenderTargetAttachment::Texture(view)) => Some(view.texture),
			_ => None,
		}).collect();
		self.record.borrow_mut().attachment_table.insert(render_target, texture_list);
		Ok(render_target)
	}

	fn set_render_target_view(&self, render_target: RenderTargetHandle, attachment_index: usize, view: Option<&TextureView>) {
		assert_ne!(self.record.borrow().open_target, Some(render_target), "그리는 판의 붙임을 패스 안에서 바꿨다");
		if let Some(texture_list) = self.record.borrow_mut().attachment_table.get_mut(&render_target) {
			texture_list[attachment_index] = view.map(|view| view.texture);
		}
		self.inner.set_render_target_view(render_target, attachment_index, view);
	}

	fn delete_render_target(&self, render_target: RenderTargetHandle) {
		assert_ne!(self.record.borrow().open_target, Some(render_target), "그리는 판을 패스 안에서 지웠다");
		self.inner.delete_render_target(render_target);
	}

	fn write_texture(&self, texture: TextureHandle, region: &TextureRegion, format: TextureFormat, bytes: &[u8], row_byte_count: usize) {
		assert!(!self.record.borrow().used_texture_set.contains(&texture) && !self.list_open_attachments().contains(&Some(texture)), "연 패스가 읽었거나 그리는 텍스처에 썼다");
		self.note(String::from("write_texture"));
		self.inner.write_texture(texture, region, format, bytes, row_byte_count);
	}

	fn write_buffer(&self, buffer: BufferHandle, byte_offset: usize, bytes: &[u8], is_rest_discarded: bool) {
		{
			let mut record = self.record.borrow_mut();
			let byte_count = record.buffer_size_table.get_mut(&buffer).expect("지운 버퍼에 썼다");
			if is_rest_discarded {
				*byte_count = bytes.len();
			}
			assert!(byte_offset + bytes.len() <= *byte_count, "버퍼의 크기를 벗어나 썼다");
		}
		self.note(String::from("write_buffer"));
		self.inner.write_buffer(buffer, byte_offset, bytes, is_rest_discarded);
	}

	fn write_uniform(&self, program: ProgramHandle, location: &GlUniformLocation, value: UniformValue) {
		self.note(String::from("write_uniform"));
		self.inner.write_uniform(program, location, value);
	}

	fn read_target_signature(&self, render_target: Option<RenderTargetHandle>) -> TargetSignature {
		match (render_target, self.record.borrow().screen_signature) {
			(None, Some(screen_signature)) => screen_signature,
			_ => self.inner.read_target_signature(render_target),
		}
	}

	fn create_program(&self, descriptor: &ProgramDescriptor) -> Result<ProgramHandle, String> {
		self.record.borrow_mut().program_name_list.push(String::from(descriptor.label));
		self.inner.create_program(descriptor)
	}

	fn generate_mipmap(&self, texture: TextureHandle) {
		self.note_between_passes(String::from("generate_mipmap"));
		self.inner.generate_mipmap(texture);
	}

	fn read_buffer(&self, buffer: BufferHandle) -> Vec<u8> {
		self.note_between_passes(String::from("read_buffer"));
		self.inner.read_buffer(buffer)
	}

	fn begin_frame(&self, screen_size: [u32; 2]) -> Result<(), DeviceError> {
		assert!(!self.record.borrow().is_frame_open, "프레임을 겹쳐 열었다");
		self.note(format!("begin_frame {:?}", screen_size));
		self.record.borrow_mut().is_frame_open = true;
		self.inner.begin_frame(screen_size)
	}

	fn end_frame(&self) -> Result<(), DeviceError> {
		self.note_between_passes(String::from("end_frame"));
		self.record.borrow_mut().is_frame_open = false;
		self.inner.end_frame()
	}

	fn flush(&self) {
		self.note_between_passes(String::from("flush"));
		self.inner.flush();
	}

	fn begin_pass(&self, descriptor: &PassDescriptor) {
		let mut cleared_list: Vec<String> = (0..MAXIMUM_COLOR_ATTACHMENT_COUNT).filter(|index| descriptor.color_actions[*index].0 == LoadAction::Clear).map(|index| format!("color{}", index)).collect();
		if descriptor.depth_actions.0 == LoadAction::Clear {
			cleared_list.push(format!("depth {}", descriptor.clear_depth));
		}
		if descriptor.stencil_actions.0 == LoadAction::Clear {
			cleared_list.push(format!("stencil {}", descriptor.clear_stencil));
		}
		self.note_between_passes(format!("begin_pass {} [{}]", descriptor.label, cleared_list.join(", ")));
		let mut record = self.record.borrow_mut();
		record.is_pass_open = true;
		record.open_target = descriptor.target;
		record.chosen_vertex_input = None;
		drop(record);
		self.inner.begin_pass(descriptor);
	}

	fn end_pass(&self) {
		self.note_in_pass(String::from("end_pass"));
		let mut record = self.record.borrow_mut();
		record.is_pass_open = false;
		record.open_target = None;
		record.used_texture_set.clear();
		drop(record);
		self.inner.end_pass();
	}

	fn set_pipeline(&self, descriptor: &PipelineDescriptor) -> Result<(), String> {
		self.note_in_pass(String::from("set_pipeline"));
		self.inner.set_pipeline(descriptor)
	}

	fn set_vertex_input(&self, vertex_input: Option<VertexInputHandle>) {
		self.note_in_pass(String::from("set_vertex_input"));
		self.record.borrow_mut().chosen_vertex_input = vertex_input;
		self.inner.set_vertex_input(vertex_input);
	}

	fn set_constant_attribute(&self, location: u32, value: [f32; 4]) {
		self.note_in_pass(format!("set_constant_attribute {}", location));
		self.inner.set_constant_attribute(location, value);
	}

	fn set_texture(&self, texture_unit: u32, texture: Option<TextureHandle>, sampler: Option<SamplerHandle>) {
		assert!(texture.is_none_or(|texture| self.record.borrow().live_texture_set.contains(&texture)), "지운 텍스처를 넘겼다");
		self.note_in_pass(format!("set_texture {}", texture_unit));
		self.record.borrow_mut().used_texture_set.extend(texture);
		self.inner.set_texture(texture_unit, texture, sampler);
	}

	fn set_uniform_buffer(&self, block_binding: u32, buffer: BufferHandle, byte_range: Option<(usize, usize)>) {
		self.note_in_pass(format!("set_uniform_buffer {}", block_binding));
		self.inner.set_uniform_buffer(block_binding, buffer, byte_range);
	}

	fn set_viewport(&self, rect: [i32; 4]) {
		self.note_in_pass(format!("set_viewport {:?}", rect));
		self.inner.set_viewport(rect);
	}

	fn set_scissor(&self, rect: Option<[i32; 4]>) {
		self.note_in_pass(format!("set_scissor {:?}", rect));
		self.inner.set_scissor(rect);
	}

	fn set_stencil_reference(&self, reference: u8) {
		self.note_in_pass(format!("set_stencil_reference {}", reference));
		self.inner.set_stencil_reference(reference);
	}

	fn set_blend_color(&self, color: [f32; 4]) {
		self.note_in_pass(String::from("set_blend_color"));
		self.inner.set_blend_color(color);
	}

	fn clear_rect(&self, rect: [i32; 4], colors: &[Option<[f32; 4]>], color_write: [bool; 4], depth: Option<f32>, stencil: Option<(u8, u8)>) {
		self.note_in_pass(String::from("clear_rect"));
		self.inner.clear_rect(rect, colors, color_write, depth, stencil);
	}

	fn draw(&self, draw_call: &DrawCall) {
		self.note_in_pass(format!("draw {}", draw_call.count));
		{
			let record = self.record.borrow();
			let (buffer_list, index_buffer) = record.chosen_vertex_input.and_then(|vertex_input| record.vertex_input_table.get(&vertex_input)).expect("고른 정점 묶음이 없거나 지운 것이다");
			assert!(buffer_list.iter().chain(index_buffer).all(|buffer| record.buffer_size_table.contains_key(buffer)), "그리는 묶음이 지운 버퍼를 쥐고 있다");
		}
		self.inner.draw(draw_call);
	}

	fn blit(&self, descriptor: &BlitDescriptor) {
		self.note_between_passes(String::from("blit"));
		self.inner.blit(descriptor);
	}

	fn resolve_target(&self, descriptor: &ResolveDescriptor) {
		let is_pass_open = self.record.borrow().is_pass_open;
		if is_pass_open {
			let mut record = self.record.borrow_mut();
			assert_eq!(record.open_target, Some(descriptor.source), "다른 판의 패스가 열린 채 풀었다");
			let is_target_read = descriptor.target.and_then(|target| record.attachment_table.get(&target)).is_some_and(|texture_list| texture_list.iter().flatten().any(|texture| record.used_texture_set.contains(texture)));
			assert!(!is_target_read, "연 패스가 읽은 텍스처에 풀었다");
			record.is_pass_open = false;
			record.open_target = None;
			record.used_texture_set.clear();
		}
		else {
			assert!(self.record.borrow().is_frame_open, "프레임 밖에서 풀었다");
		}
		self.note(format!("resolve_target {} 색 {:b}{}{}{}", if is_pass_open { "패스에서" } else { "패스 밖" }, descriptor.color_attachment_mask, if descriptor.is_depth { " 깊이" } else { "" }, if descriptor.is_stencil { " 스텐실" } else { "" }, if descriptor.is_source_discarded { " 버림" } else { "" }));
		self.inner.resolve_target(descriptor);
	}

	fn copy_target_to_texture(&self, source: Option<RenderTargetHandle>, source_origin: [i32; 2], texture: TextureHandle, region: &TextureRegion) {
		self.note_between_passes(String::from("copy_target_to_texture"));
		self.inner.copy_target_to_texture(source, source_origin, texture, region);
	}

	fn read_target(&self, source: Option<RenderTargetHandle>, attachment_index: usize, rect: [i32; 4], format: TextureFormat, bytes: &mut [u8]) -> Result<(), String> {
		self.note_between_passes(String::from("read_target"));
		self.inner.read_target(source, attachment_index, rect, format, bytes)
	}

	fn wait_idle(&self) {
		self.note_between_passes(String::from("wait_idle"));
		self.inner.wait_idle();
	}
}

//==============================================================================
/// 부른 것을 적는 장치를 끼운 컨텍스트와 그 기록. (검사 장치로 한 번 더 감싼다)
//==============================================================================
fn create_recorded() -> (Rc<GlContext>, Rc<RefCell<DeviceRecord>>) {
	let inner = Box::new(GlDevice::new(glstatecache::tests::create_surfaceless_opengl().expect("창 없는 GL 컨텍스트를 짓지 못함")));
	let mut screen_signature = TargetSignature::EMPTY;
	screen_signature.colors[0] = Some(TextureFormat::Rgba8Unorm);
	screen_signature.depth_stencil = Some(TextureFormat::Depth24Stencil8);
	let record = Rc::new(RefCell::new(DeviceRecord { screen_signature: Some(screen_signature), ..DeviceRecord::default() }));
	let recording_device = Box::new(RecordingDevice { inner, record: record.clone() });
	(GlContext::new_installed(Box::new(CheckDevice::new(recording_device)), [SIZE, SIZE]), record)
}

//==============================================================================
/// 적힌 것을 꺼내고 비우기.
//==============================================================================
fn take_calls(record: &Rc<RefCell<DeviceRecord>>) -> Vec<String> {
	std::mem::take(&mut record.borrow_mut().call_list)
}

//==============================================================================
/// 새로 연 패스의 첫 그리기가 넘기는 것. (유닛 0 과 2, 블록 3, 고정 속성 1)
//==============================================================================
const FIRST_DRAW_CALL_LIST: [&str; 7] = ["set_pipeline", "set_vertex_input", "set_texture 0", "set_texture 2", "set_uniform_buffer 3", "set_constant_attribute 1", "set_viewport [0, 0, 16, 16]"];

//==============================================================================
/// 패스는 늦게 열리고, 막는 것 없는 비우기는 비우며 열기로 합쳐지고, 바뀌지 않은 것은 다시 넘기지 않는다.
//==============================================================================
#[test]
fn passes_open_late_and_hand_over_only_changes() {
	let (gl, record) = create_recorded();
	let gl: &GlContext = &gl;
	let stage = Stage::new(gl);
	gl.end_device_frame();
	take_calls(&record);
	let expect = |name: &str, expected: &[&str]| assert_eq!(take_calls(&record), expected, "{}", name);
	let first_draw = |before: &[&'static str], after: &[&'static str]| -> Vec<&'static str> { before.iter().chain(&FIRST_DRAW_CALL_LIST).chain(after).copied().collect() };
	let region = TextureRegion { level: 0, layer: 0, origin: [0, 0], size: [4, 4] };
	unsafe {
		gl.use_program(Some(stage.program_list[0]));
		gl.bind_vertex_array(Some(stage.vertex_input_list[0]));
		gl.begin_device_frame([SIZE, SIZE]);
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(stage.target_list[SINGLE]));
		gl.clear_depth_f32(0.5);
		gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
		gl.clear_buffer_depth_stencil(glow::DEPTH_STENCIL, 0, 0.25, 3);
		// 아직 읽지 않은 텍스처에 쓰기는 패스 앞에 나가고, 비우기는 적힌 채다.
		gl.write_device_texture(stage.plane_texture_list[0], &region, TextureFormat::Rgba8Unorm, &build_texels(1), 16);
		expect("적어 둔 비우기", &["begin_frame [16, 16]", "write_texture"]);
		gl.draw_arrays(glow::TRIANGLES, 0, 3);
		expect("첫 그리기", &first_draw(&["begin_pass Single [color0, depth 0.25, stencil 3]"], &["draw 3"]));

		// 같은 값을 다시 걸거나, 바꿨다 되돌리면 넘기는 것이 없다.
		gl.viewport(0, 0, 5, 5);
		gl.viewport(0, 0, SIZE as i32, SIZE as i32);
		gl.enable(glow::BLEND);
		gl.disable(glow::BLEND);
		gl.bind_texture(glow::TEXTURE_2D, None);
		gl.bind_texture(glow::TEXTURE_2D, Some(stage.plane_texture_list[0]));
		gl.scissor(1, 1, 3, 3);
		gl.use_program(Some(stage.program_list[1]));
		gl.use_program(Some(stage.program_list[0]));
		gl.set_device_uniform_buffer(3, stage.uniform_buffer, None);
		// 판을 묶기만 하고 돌아오면 패스가 이어진다.
		gl.bind_framebuffer(glow::FRAMEBUFFER, None);
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(stage.target_list[SINGLE]));
		gl.draw_arrays(glow::TRIANGLES, 0, 3);
		expect("바뀌지 않은 그리기", &["draw 3"]);

		// 바뀐 것만. (유니폼과 버퍼 쓰기, 읽지 않은 텍스처 쓰기는 패스를 끊지 않는다)
		gl.uniform_1_f32(gl.find_device_uniform(stage.program_list[0], "ratio").as_ref(), 0.5);
		gl.write_device_buffer(stage.vertex_buffer, 0, &[0; 4], false);
		gl.active_texture(glow::TEXTURE1);
		gl.write_device_texture(stage.plane_texture_list[2], &region, TextureFormat::Rgba8Unorm, &build_texels(1), 16);
		gl.active_texture(glow::TEXTURE0);
		gl.enable(glow::BLEND);
		gl.blend_func(glow::ONE, glow::ONE);
		gl.enable(glow::SCISSOR_TEST);
		gl.draw_arrays(glow::TRIANGLES, 0, 6);
		expect("바뀐 것만", &["write_uniform", "write_buffer", "write_texture", "set_pipeline", "set_texture 1", "set_scissor Some([1, 1, 3, 3])", "draw 6"]);

		// 읽은 텍스처에 쓰면 닫았다가 이어서 연다. 가위가 걸린 비우기는 네모 비우기다.
		gl.write_device_texture(stage.plane_texture_list[0], &region, TextureFormat::Rgba8Unorm, &build_texels(2), 16);
		gl.clear(glow::COLOR_BUFFER_BIT);
		gl.disable(glow::SCISSOR_TEST);
		gl.disable(glow::BLEND);
		gl.draw_arrays(glow::TRIANGLES, 0, 3);
		let mut expected = vec!["end_pass", "write_texture", "begin_pass Single []", "clear_rect"];
		expected.extend(&FIRST_DRAW_CALL_LIST[..3]);
		expected.extend(["set_texture 1", "set_texture 2", "set_uniform_buffer 3", "set_constant_attribute 1", "set_viewport [0, 0, 16, 16]", "draw 3"]);
		expect("읽은 텍스처에 쓰기", &expected);

		// 연 패스의 판을 통째로 비우면 네모 비우기, 다른 판을 비우면 닫고 적어 둔다. 화면은 프레임이 끝날 때 비우며 연다.
		gl.clear(glow::DEPTH_BUFFER_BIT);
		gl.bind_framebuffer(glow::FRAMEBUFFER, None);
		gl.clear(glow::COLOR_BUFFER_BIT | glow::STENCIL_BUFFER_BIT);
		gl.end_device_frame();
		expect("프레임 끝", &["clear_rect", "end_pass", "begin_pass Screen [color0, stencil 0]", "end_pass", "end_frame"]);

		// 색과 깊이를 쓰지 않는 비우기는 패스를 열지 않는다.
		gl.begin_device_frame([SIZE, SIZE]);
		gl.color_mask(false, false, false, false);
		gl.depth_mask(false);
		gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(stage.target_list[INTEGER]));
		gl.clear(glow::STENCIL_BUFFER_BIT);
		gl.draw_arrays(glow::TRIANGLES, 0, 0);
		gl.use_program(None);
		gl.draw_arrays(glow::TRIANGLES, 0, 3);
		gl.end_device_frame();
		expect("하는 일이 없는 것", &["begin_frame [16, 16]", "end_frame"]);
	}
}

//==============================================================================
/// GL 식 정점은 처음 내용을 넣을 때와 처음 그릴 때 짓고, 자리만 옮긴 것은 묶음을 새로 짓지 않는다. 크기를 바꾼 버퍼와 색인의 폭, 지운 버퍼도 필요한 만큼만 부른다.
//==============================================================================
#[test]
fn opengl_style_vertices_build_late_and_edit_in_place() {
	let (gl, record) = create_recorded();
	let gl: &GlContext = &gl;
	let stage = Stage::new(gl);
	let expect = |name: &str, expected: &[&str]| assert_eq!(std::mem::take(&mut record.borrow_mut().vertex_call_list), expected, "{}", name);
	let stride = VERTEX_BYTE_COUNT as i32;
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(stage.target_list[SINGLE]));
		gl.use_program(Some(stage.program_list[0]));
		record.borrow_mut().vertex_call_list.clear();
		let vertex_buffer = gl.create_buffer().expect("버퍼");
		let vertex_array = gl.create_vertex_array().expect("정점 묶음");
		gl.bind_vertex_array(Some(vertex_array));
		gl.bind_buffer(glow::ARRAY_BUFFER, Some(vertex_buffer));
		for (location, component_count, byte_offset) in [(0, 3, 0), (1, 4, 12)] {
			gl.enable_vertex_attrib_array(location);
			gl.vertex_attrib_pointer_f32(location, component_count, glow::FLOAT, false, stride, byte_offset);
		}
		expect("이름만", &[]);
		gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &build_vertices(1, 10), glow::DYNAMIC_DRAW);
		expect("내용", &["create_buffer Vertex 280"]);
		gl.draw_arrays(glow::TRIANGLES, 0, 3);
		expect("첫 그리기", &["create_vertex_input 칸 1 색인 None"]);

		// 같은 것을 다시 고르거나, 묶음을 오가거나, 같은 크기로 다시 올리면 묶음을 고치지 않는다.
		gl.enable_vertex_attrib_array(0);
		gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, stride, 0);
		gl.bind_vertex_array(Some(stage.vertex_input_list[0]));
		gl.draw_arrays(glow::TRIANGLES, 0, 3);
		gl.bind_vertex_array(Some(vertex_array));
		gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &build_vertices(2, 10), glow::STATIC_DRAW);
		gl.buffer_data_size(glow::ARRAY_BUFFER, 280, glow::STATIC_DRAW);
		gl.draw_arrays(glow::TRIANGLES, 0, 3);
		expect("바뀐 것이 없음", &[]);

		// 두 속성의 자리를 같이 옮기면 칸의 시작 자리만 바뀐다.
		gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, stride, stride);
		gl.vertex_attrib_pointer_f32(1, 4, glow::FLOAT, false, stride, stride + 12);
		gl.draw_arrays(glow::TRIANGLES, 0, 3);
		expect("자리를 옮김", &["set_vertex_buffer 0 28"]);
		gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &build_vertices(3, 12), glow::STATIC_DRAW);
		gl.draw_arrays(glow::TRIANGLES, 0, 3);
		expect("크기를 바꿈", &["create_buffer Vertex 336", "delete_buffer", "set_vertex_buffer 0 28"]);

		// 색인은 있는 묶음에 걸고, 다른 폭은 묶음을 하나 더 둔다.
		gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(stage.front_index_buffer));
		gl.draw_elements(glow::TRIANGLES, 3, glow::UNSIGNED_INT, 0);
		gl.draw_elements(glow::TRIANGLES, 3, glow::UNSIGNED_SHORT, 0);
		gl.draw_elements(glow::TRIANGLES, 3, glow::UNSIGNED_INT, 0);
		gl.draw_arrays(glow::TRIANGLES, 0, 3);
		expect("두 폭", &["set_index_buffer Some(Uint32)", "create_vertex_input 칸 1 색인 Some(Uint16)"]);

		// 꼴이 바뀌면 새로 짓고 앞의 것을 지운다.
		gl.vertex_attrib_divisor(1, 1);
		gl.draw_elements(glow::TRIANGLES, 3, glow::UNSIGNED_INT, 0);
		expect("나눗수를 바꿈", &["create_vertex_input 칸 2 색인 Some(Uint32)", "delete_vertex_input"]);

		// 묶이지 않은 묶음이 쥔 버퍼는 묶음을 지울 때 지운다.
		gl.bind_vertex_array(None);
		gl.delete_buffer(vertex_buffer);
		expect("쥔 버퍼를 지움", &[]);
		gl.bind_vertex_array(Some(vertex_array));
		gl.draw_arrays(glow::TRIANGLES, 0, 3);
		gl.delete_vertex_array(vertex_array);
		expect("묶음을 지움", &["delete_vertex_input", "delete_vertex_input", "delete_buffer"]);

		// 한 버퍼의 앞에 자리를, 뒤에 색을 모아 꽉 붙여 담은 것은 칸이 둘이다.
		let planar_buffer = gl.create_buffer().expect("버퍼");
		let planar_vertex_array = gl.create_vertex_array().expect("정점 묶음");
		gl.bind_vertex_array(Some(planar_vertex_array));
		gl.bind_buffer(glow::ARRAY_BUFFER, Some(planar_buffer));
		gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &build_vertices(1, 10), glow::STATIC_DRAW);
		for (location, component_count, byte_offset) in [(0, 3, 0), (1, 4, 120)] {
			gl.enable_vertex_attrib_array(location);
			gl.vertex_attrib_pointer_f32(location, component_count, glow::FLOAT, false, 0, byte_offset);
		}
		gl.draw_arrays(glow::TRIANGLES, 0, 3);
		expect("모아 담은 버퍼", &["create_buffer Vertex 280", "create_vertex_input 칸 2 색인 None"]);

		// 고른 묶음과 텍스처를 고치면 다시 고른다. 크기를 벗어난 쓰기는 넘어오지 않는다.
		take_calls(&record);
		gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, 0, 12);
		gl.buffer_sub_data_u8_slice(glow::ARRAY_BUFFER, 272, &[0; 16]);
		gl.active_texture(glow::TEXTURE0);
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
		gl.draw_arrays(glow::TRIANGLES, 0, 3);
		assert_eq!(take_calls(&record), ["set_vertex_input", "set_texture 0", "draw 3"]);
	}
	gl.end_device_frame();
	assert_eq!(unsafe { glstatecache::tests::load_current_opengl().get_error() }, glow::NO_ERROR);
}

//==============================================================================
/// 멀티샘플 판을 통째로 풀면 열린 패스를 닫지 않고 그 패스에서 풀고, 다른 판의 패스나 풀어 담을 판을 읽은 패스는 닫고 푼다.
//==============================================================================
#[test]
fn resolves_end_the_open_pass() {
	let (gl, record) = create_recorded();
	let gl: &GlContext = &gl;
	let stage = Stage::new(gl);
	gl.end_device_frame();
	gl.begin_device_frame([SIZE, SIZE]);
	take_calls(&record);
	let expect = |name: &str, expected: &[&str]| {
		let call_list: Vec<String> = take_calls(&record).into_iter().filter(|call| !call.starts_with("set_")).collect();
		assert_eq!(call_list, expected, "{}", name);
	};
	let (multisample, resolve) = (stage.target_list[MULTISAMPLE], stage.target_list[RESOLVE]);
	let descriptor = ResolveDescriptor::new_color(multisample, Some(resolve), [SIZE, SIZE]);
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(multisample));
		gl.clear(glow::COLOR_BUFFER_BIT);
		stage.draw(gl, MULTISAMPLE, false, 0, false, 1);
		gl.resolve_device_target(&ResolveDescriptor { is_source_discarded: true, ..descriptor });
		expect("열린 패스", &["begin_pass Multisample [color0]", "draw 9", "resolve_target 패스에서 색 1 버림"]);
		assert_eq!(gl.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING), Some(resolve), "OpenGL 처럼 두 판이 묶인 채다");

		// 이미 닫힌 판, 비우기만 적어 둔 판.
		gl.resolve_device_target(&descriptor);
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(multisample));
		gl.clear(glow::COLOR_BUFFER_BIT);
		gl.resolve_device_target(&descriptor);
		expect("닫힌 판과 비우기만 한 판", &["resolve_target 패스 밖 색 1", "begin_pass Multisample [color0]", "resolve_target 패스에서 색 1"]);

		// 다른 판의 패스가 열려 있으면 그것을 닫는다.
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(stage.target_list[SINGLE]));
		stage.draw(gl, SINGLE, false, 0, false, 1);
		gl.resolve_device_target(&descriptor);
		expect("다른 판의 패스", &["begin_pass Single []", "draw 9", "end_pass", "resolve_target 패스 밖 색 1"]);

		// 앞서 푼 텍스처를 읽으며 이어 그린 패스에서는 풀지 않는다. (타일 GPU 는 읽는 동안 풀어 쓴다)
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(multisample));
		gl.bind_texture(glow::TEXTURE_2D, Some(stage.color_texture_table[RESOLVE][0]));
		stage.draw(gl, MULTISAMPLE, false, 0, false, 1);
		gl.resolve_device_target(&descriptor);
		expect("풀어 담을 판을 읽은 패스", &["begin_pass Multisample []", "draw 9", "end_pass", "resolve_target 패스 밖 색 1"]);

		// 가위가 일부만 남기면 통째로 푸는 것이 아니다. 판보다 큰 가위는 걸리지 않는다.
		gl.enable(glow::SCISSOR_TEST);
		gl.scissor(2, 2, 5, 5);
		gl.resolve_device_target(&descriptor);
		gl.scissor(-1, 0, 30, 30);
		gl.resolve_device_target(&descriptor);
		expect("가위", &["blit", "resolve_target 패스 밖 색 1"]);
		gl.disable(glow::SCISSOR_TEST);
	}
	gl.end_device_frame();
	assert_eq!(unsafe { glstatecache::tests::load_current_opengl().get_error() }, glow::NO_ERROR);
}

//==============================================================================
/// 엔진의 렌더 타깃(색 하나와 여럿, 깊이 텍스처, 스텐실)을 풀고, 버리고, 이어 그리고 다시 푼 것이 두 길에서 같다.
//==============================================================================
#[test]
fn render_target_resolves_match_opengl() {
	use crate::graphics3d::rendertarget::{RenderTarget, RenderTargetOptions};
	let execute = |gl: &GlContext, options: RenderTargetOptions, is_discarded: bool| {
		let stage = Stage::new(gl);
		let size = SIZE as i32;
		let mut render_target = RenderTarget::new(gl, size, size, true, Some(options)).expect("판");
		assert!(render_target.get_sample_count() > 1);
		render_target.set_multisample_discarded_after_resolve(is_discarded);
		let mut result = Vec::new();
		for step in 0..4 {
			gl.begin_device_frame([SIZE, SIZE]);
			render_target.bind(gl);
			unsafe {
				gl.enable(glow::DEPTH_TEST);
				gl.enable(glow::STENCIL_TEST);
				gl.stencil_func(glow::ALWAYS, 3 + step, 0xFF);
				gl.stencil_op(glow::KEEP, glow::KEEP, glow::REPLACE);
				gl.clear_color(0.1 * step as f32, 0.5, 0.25, 1.0);
				gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT | glow::STENCIL_BUFFER_BIT);
				stage.draw(gl, FULL, false, 0, step % 2 == 0, 1);
				// 풀고 나서 같은 판에 이어 그린다. (버리지 않는 풀기로)
				render_target.resolve_with_attachment_kept(gl, true);
				assert_eq!(gl.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING), render_target.get_framebuffer(), "앞의 판으로 돌아온다");
				gl.bind_texture(glow::TEXTURE_2D, if step % 2 == 1 { render_target.get_color_texture(0) } else { Some(stage.plane_texture_list[1]) });
				gl.uniform_2_f32(gl.find_device_uniform(stage.program_list[0], "shift").as_ref(), 0.2, 0.1 * step as f32);
				stage.draw(gl, FULL, false, 0, false, 1);
				gl.disable(glow::DEPTH_TEST);
				gl.disable(glow::STENCIL_TEST);
			}
			// 색 판이 여럿이면 하나씩 옮기느라 그릴 색 버퍼를 고르고, 끝나면 모두 켜 둔다.
			let read_draw_buffers = || {
				unsafe {
					gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, render_target.get_resolve_framebuffer());
				}
				let bytes: Vec<u8> = glstatecache::read_draw_buffers(gl).0.iter().flat_map(|draw_buffer| draw_buffer.to_ne_bytes()).collect();
				unsafe {
					gl.bind_framebuffer(glow::FRAMEBUFFER, render_target.get_framebuffer());
				}
				bytes
			};
			if options.color_attachment_count > 1 {
				unsafe {
					gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, render_target.get_resolve_framebuffer());
					gl.draw_buffers(&[glow::COLOR_ATTACHMENT0]);
				}
				result.push(read_draw_buffers());
			}
			render_target.resolve(gl);
			result.push(read_draw_buffers());
			for attachment_index in 0..options.color_attachment_count {
				result.push(render_target.read_pixels(gl, attachment_index).2);
			}
			if options.use_depth_texture {
				// 푼 깊이 텍스처를 색으로 그려 읽는다.
				unsafe {
					gl.bind_framebuffer(glow::FRAMEBUFFER, Some(stage.target_list[SINGLE]));
					gl.bind_texture(glow::TEXTURE_2D, render_target.get_depth_texture());
					stage.draw(gl, SINGLE, false, 1, false, 1);
				}
				result.push(read_middle(gl, ReadSource::Target(Some(stage.target_list[SINGLE])), 0, [0, 0, size, size]));
			}
			gl.end_device_frame();
		}
		render_target.destroy(gl);
		assert_eq!(unsafe { glstatecache::tests::load_current_opengl().get_error() }, glow::NO_ERROR);
		result
	};
	for (color_attachment_count, use_depth_texture, use_stencil) in [(1, false, false), (3, false, true), (3, true, false), (1, true, true)] {
		for is_discarded in [false, true] {
			let options = RenderTargetOptions { color_attachment_count, use_depth_texture, use_stencil, sample_count: 4, depth_bits: 24, ..RenderTargetOptions::default() };
			let direct = execute(&create_direct(), options, is_discarded);
			let installed = execute(&create_installed(), options, is_discarded);
			assert!(direct.iter().any(|bytes| bytes.iter().any(|byte| *byte != bytes[0])), "그린 것이 있다");
			assert!(direct == installed, "색 {} 깊이 텍스처 {} 스텐실 {} 버림 {}", color_attachment_count, use_depth_texture, use_stencil, is_discarded);
		}
	}
}

//==============================================================================
/// 프레임 밖에서 그리면 그 자리에서 프레임을 열고 다음 프레임이 잇는다. 화면 크기가 다르면 닫고 새로 연다.
//==============================================================================
#[test]
fn drawing_outside_a_frame_opens_it() {
	let (gl, record) = create_recorded();
	let gl: &GlContext = &gl;
	let stage = Stage::new(gl);
	assert_eq!(take_calls(&record).first().map(String::as_str), Some("begin_frame [16, 16]"), "짓는 동안의 밉맵이 처음 프레임을 연다");
	let count_frames = || {
		let call_list = take_calls(&record);
		["begin_frame", "end_frame"].map(|name| call_list.iter().filter(|call| call.starts_with(name)).count())
	};
	unsafe {
		gl.begin_device_frame([SIZE, SIZE]);
		assert_eq!(count_frames(), [0, 0], "열려 있는 프레임을 잇는다");
		gl.end_device_frame();
		gl.end_device_frame();
		assert_eq!(count_frames(), [0, 1], "닫힌 프레임을 다시 닫지 않는다");
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(stage.target_list[SINGLE]));
		stage.draw(gl, SINGLE, false, 0, false, 1);
		assert_eq!(count_frames(), [1, 0], "프레임 사이의 그리기");
		gl.begin_device_frame([32, 8]);
		assert_eq!(take_calls(&record), ["end_pass", "end_frame", "begin_frame [32, 8]"], "크기가 바뀐 프레임");
		gl.finish();
		gl.end_device_frame();
		assert_eq!(take_calls(&record), ["wait_idle", "end_frame"]);

		// 최소화해 크기가 0 인 창은 앞의 크기로 연다. (장치에는 0 이 가지 않는다)
		for screen_size in [[0, 0], [64, 0], [0, 64]] {
			gl.begin_device_frame(screen_size);
			gl.end_device_frame();
			assert_eq!(take_calls(&record), ["begin_frame [32, 8]", "end_frame"], "{:?}", screen_size);
		}
	}
}

//==============================================================================
/// 장치가 받는 프로그램의 이름: 공개 함수로 지으면 부른 자리이고, 엔진이 한곳에서 여럿을 지으면 무슨 셰이더인지다.
//==============================================================================
#[test]
fn programs_are_named_after_their_origin() {
	use crate::core::fullscreenpass::FullscreenPass;
	use crate::core::shaderprogram::ShaderProgram;
	use crate::graphics3d::cubemapfilter::{CubeFaceTarget, CubeMapFilter};
	use crate::graphics3d::proceduralsky::PROCEDURAL_SKY_VECTOR_COUNT;
	use crate::graphics3d::toon::toonrenderer::ToonRenderer;
	const VERTEX: &str = "#version 300 es\nvoid main() {\n\tgl_Position = vec4(0.0, 0.0, 0.0, 1.0);\n}\n";
	const FRAGMENT: &str = "#version 300 es\nprecision highp float;\nout vec4 color;\nvoid main() {\n\tcolor = vec4(1.0);\n}\n";
	let (gl, record) = create_recorded();
	let gl: &GlContext = &gl;
	let take_names = || std::mem::take(&mut record.borrow_mut().program_name_list);
	let first_line = line!() + 1;
	ShaderProgram::new(gl, VERTEX, FRAGMENT).expect("프로그램");
	ShaderProgram::create_with_attribute_locations(gl, VERTEX, FRAGMENT, &[]).expect("프로그램");
	ShaderProgram::create_deferred(gl, VERTEX, FRAGMENT, &[]).expect("프로그램");
	FullscreenPass::new(gl, FRAGMENT).expect("패스");
	assert_eq!(take_names(), (0..4).map(|index| format!("drawpasstests.rs:{}", first_line + index)).collect::<Vec<String>>());

	let filter = CubeMapFilter::new(gl).expect("거르개");
	let texture = CubeMapFilter::create_cube_texture(gl, 8, 1, true).expect("큐브");
	filter.begin_pass(gl);
	filter.draw_sky(gl, &[0.5; PROCEDURAL_SKY_VECTOR_COUNT * 4], &CubeFaceTarget { texture, size: 8, level: 0, face: 0 }).expect("하늘");
	filter.end_pass(gl);
	assert_eq!(take_names(), ["CubeMapFilter/Sky"]);

	// 렌더러의 프로그램 표는 셰이더와 패스의 이름이고 서로 다르다.
	ToonRenderer::new(gl).expect("렌더러");
	let name_list = take_names();
	assert!(name_list.iter().any(|name| name.starts_with("vanilla/toon forward")) && name_list.iter().any(|name| name.starts_with("vanilla/toon outline")), "{:?}", name_list);
	assert_eq!(name_list.iter().collect::<HashSet<&String>>().len(), name_list.len(), "{:?}", name_list);
	assert!(name_list.iter().all(|name| !name.contains('/') || !name.contains("src/")), "폴더는 이름에 없다. {:?}", name_list);
}

//==============================================================================
/// 검사 모드면 프레임을 닫을 때 쌓인 GL 오류를 읽어 낸다. (표준 오류에 적는다, 검사 모드가 아니면 묻지 않는다)
//==============================================================================
#[test]
fn check_mode_reads_opengl_errors_per_frame() {
	let gl = create_installed();
	let raw = glstatecache::tests::load_current_opengl();
	let was_enabled = glstatecache::is_check_enabled();
	for (is_enabled, expected) in [(true, glow::NO_ERROR), (false, glow::INVALID_ENUM)] {
		glstatecache::set_check_enabled(is_enabled);
		gl.begin_device_frame([SIZE, SIZE]);
		unsafe {
			raw.enable(0x1234);
			assert_eq!(gl.get_error(), glow::NO_ERROR, "앞단으로는 보이지 않는다");
		}
		gl.end_device_frame();
		assert_eq!(unsafe { raw.get_error() }, expected, "검사 모드 {}", is_enabled);
	}
	glstatecache::set_check_enabled(was_enabled);
}

//==============================================================================
/// 마구 섞은 줄에서도 트레이트의 약속을 어기지 않는다. (패스 안과 밖, 프레임, 지운 텍스처, 어기면 RecordingDevice 가 멈춘다)
//==============================================================================
#[test]
fn random_calls_keep_device_contract() {
	let (gl, record) = create_recorded();
	let gl: &GlContext = &gl;
	let mut call_count = 0;
	let mut pass_count = 0;
	let mut draw_count = 0;
	for line in 0..60 {
		let mut stage = Stage::new(gl);
		let mut sequence = NumberSequence(line * 104729 + 5);
		let mut target_index = RESOLVE;
		for _ in 0..150 {
			unsafe {
				run_random_step(gl, &mut stage, &mut sequence, &mut target_index);
			}
			if sequence.read(20) == 0 {
				gl.end_device_frame();
			}
		}
		gl.end_device_frame();
		reset_direct_state(gl);
		let call_list = take_calls(&record);
		call_count += call_list.len();
		pass_count += call_list.iter().filter(|call| call.starts_with("begin_pass")).count();
		draw_count += call_list.iter().filter(|call| call.starts_with("draw")).count();
	}
	println!("약속 시험: 부른 것 {}, 패스 {}, 그리기 {}", call_count, pass_count, draw_count);
	assert!(pass_count > 500 && draw_count > 1000);
	assert_eq!(unsafe { glstatecache::tests::load_current_opengl().get_error() }, glow::NO_ERROR);
}

//==============================================================================
/// 끼운 장치가 받지 못하는 그리기와 읽기는 까닭을 말하며 멈춘다.
//==============================================================================
#[test]
fn unsupported_draws_name_the_reason() {
	let gl = create_installed();
	let gl: &GlContext = &gl;
	let stage = Stage::new(gl);
	let expect_stop = |callback: &dyn Fn(), expected: &str| {
		let text = catch_stop(callback).unwrap_or_default();
		assert!(text.contains(expected), "'{}' 에 '{}' 이 없다", text, expected);
	};
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(stage.target_list[SINGLE]));
		gl.use_program(Some(stage.program_list[0]));
		gl.bind_vertex_array(Some(stage.vertex_input_list[0]));
		gl.depth_range_f32(0.0, 0.5);
		expect_stop(&|| gl.draw_arrays(glow::TRIANGLES, 0, 3), "GlContext::depth_range(처음 값이 아닌 깊이 범위로 그리기) 는 OpenGL 장치에서만 됩니다.");
		gl.depth_range_f32(0.0, 1.0);
		expect_stop(&|| gl.draw_arrays(glow::TRIANGLE_FAN, 0, 3), "GlContext::draw_arrays: 그래픽 장치 'opengl' 로 넘길 수 없는 상태입니다. TRIANGLE_FAN 은 Metal 과 DirectX 12 에 없습니다.");
		expect_stop(&|| gl.draw_elements(glow::TRIANGLES, 3, glow::UNSIGNED_BYTE, 0), "GlContext::draw_elements(색인의 형식 0x1401) 는 OpenGL 장치에서만 됩니다.");
		expect_stop(&|| gl.read_pixels(0, 0, 1, 1, glow::BGRA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut [0; 4]))), "GlContext::read_pixels(형식 0x80E1, 0x1401) 는 OpenGL 장치에서만 됩니다.");
		gl.enable(glow::SCISSOR_TEST);
		gl.scissor(0, 0, 4, 4);
		expect_stop(&|| gl.blit_device_target(&BlitDescriptor::new_color(Some(stage.target_list[SINGLE]), [0, 0, 16, 16], Some(stage.target_list[RESOLVE]), [0, 0, 8, 8])), "GlContext::blit_framebuffer(크기를 바꾸는 옮기기를 가위로 자르기) 는 OpenGL 장치에서만 됩니다.");
		gl.disable(glow::SCISSOR_TEST);
		// 멈춘 뒤에도 이어 그린다.
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(stage.target_list[SINGLE]));
		gl.draw_arrays(glow::TRIANGLES, 0, 3);
	}
	read_targets(gl, &stage);
}
