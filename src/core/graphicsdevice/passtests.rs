//==============================================================================
//! OpenGL 장치의 명시 길 시험. (맥, 창 없는 진짜 GL 컨텍스트)
//! - 같은 걸음의 목록을 세 길로 그려 색 판, 깊이, 스텐실을 바이트로 견준다.
//!   - 지금 길: GlContext 의 GL 함수로 상태를 모두 건다. 비우기는 glClear 다. 그리기마다 상태 캐시의 기억에서 고정 상태를 짓는다. (glrenderstate::read_draw_state)
//!   - 바뀐 것만: 그 고정 상태로 트레이트만 부른다. 앞단처럼 패스에서 앞 그리기와 다른 것만 고른다.
//!   - 모두 다시: 그리기마다 고르는 것을 모두 고르고, 그 앞에 장치의 기억을 잊게 해 GL 에 모두 다시 걸게 한다.
//! - 걸음은 그리기, 네모 비우기, 패스 가운데의 버퍼와 텍스처 쓰기, 자원 짓고 지우기다. 갈래마다의 시험과 마구 섞은 시험이 같은 걸음을 쓴다.
//! - 세 길이 한 컨텍스트를 번갈아 쓴다. 길을 바꿀 때 상태 캐시와 장치의 기억을 잊는 것도 이 시험이 본다.
//==============================================================================
use crate::core::glcontext::GlContext;
use crate::core::glstatecache::{self, GlDrawBufferList, GlStencilState};
use crate::core::graphicsdevice::glrenderstate::{read_draw_state, DrawState, GlFixedState};
use crate::core::graphicsdevice::*;
use crate::graphics3d::stencilstate::CompareFunction;
use glow::HasContext;
use std::rc::Rc;

/// 판의 한 변. (픽셀)
const SIZE: u32 = 16;
/// 정점 하나의 바이트. (자리 실수 셋, 색 바이트 넷)
const VERTEX_BYTE_COUNT: usize = 16;
/// 정점 수.
const VERTEX_COUNT: usize = 12;
/// 유니폼 블록 하나의 바이트. (vec4 둘)
const BLOCK_BYTE_COUNT: usize = 32;
/// 유니폼 버퍼 안의 블록 사이. (맞춤 256)
const BLOCK_STRIDE: usize = 256;

const VERTEX_SOURCE: &str = "#version 300 es
layout(location = 0) in vec3 vertexPosition;
layout(location = 1) in vec4 vertexColor;
layout(location = 2) in vec2 instanceOffset;
layout(std140) uniform TestBlock {
	vec4 blockOffset;
	vec4 blockTint;
};
out vec4 fragmentColor;
out vec2 fragmentCoordinate;
void main() {
	fragmentColor = vertexColor * blockTint;
	fragmentCoordinate = vertexPosition.xy * 1.3;
	gl_Position = vec4(vertexPosition + vec3(instanceOffset, 0.0) + blockOffset.xyz, 1.0);
	gl_PointSize = 3.0;
}
";
const FRAGMENT_SOURCE: &str = "#version 300 es
precision highp float;
precision highp sampler2DArray;
in vec4 fragmentColor;
in vec2 fragmentCoordinate;
uniform sampler2D planeTexture;
uniform sampler2DArray layerTexture;
uniform float ratio;
layout(location = 0) out vec4 firstColor;
layout(location = 1) out vec4 secondColor;
layout(location = 2) out vec4 thirdColor;
void main() {
	vec4 color = fragmentColor * texture(planeTexture, fragmentCoordinate);
	if (!gl_FrontFacing) {
		color = color.brga;
	}
	firstColor = color;
	secondColor = color.gbra * ratio;
	thirdColor = texture(layerTexture, vec3(fragmentCoordinate, 1.0)) * color.a;
}
";

//==============================================================================
/// 시험 판. (Full 은 색 셋(8 비트, 실수, sRGB)과 깊이와 스텐실, Multisample 은 표본 넷, Opaque 는 알파도 깊이도 없는 색 하나)
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TargetKind {
	Full,
	Multisample,
	Opaque,
}

const TARGET_KIND_LIST: [TargetKind; 3] = [TargetKind::Full, TargetKind::Multisample, TargetKind::Opaque];

impl TargetKind {
	//==============================================================================
	/// 색 판의 형식.
	//==============================================================================
	fn read_color_formats(self) -> &'static [TextureFormat] {
		match self {
			// sRGB 형식은 섞지 않는다. 맥의 GL 은 비운 색 판을 그릴 색 버퍼에서 빼고 그리면 비운 색을 sRGB 로 바꾸지 않고 담는다. (sRGB 판은 colorencodingtests.rs 가 본다)
			TargetKind::Full => &[TextureFormat::Rgba8Unorm, TextureFormat::Rgba16Float, TextureFormat::Rgba8Unorm],
			TargetKind::Multisample => &[TextureFormat::Rgba8Unorm],
			TargetKind::Opaque => &[TextureFormat::Rgb8Unorm],
		}
	}
}

//==============================================================================
/// 그리기 하나에 고르는 것.
//==============================================================================
#[derive(Clone, Debug, PartialEq)]
struct DrawStep {
	program_index: usize,
	/// GL 식의 상태. (켜지 않은 기능의 값도 건다)
	fixed_state: GlFixedState,
	mode: u32,
	vertex_input_index: usize,
	constant_color: [f32; 4],
	constant_offset: [f32; 4],
	/// 유닛 0 의 2D 텍스처. (0 이나 2)
	plane_texture_index: usize,
	sampler_list: [Option<usize>; 2],
	/// 유니폼 버퍼와 그 안의 블록 번호. (None 이면 버퍼 전체)
	uniform_buffer: (usize, Option<usize>),
	ratio: f32,
	viewport: [i32; 4],
	scissor: Option<[i32; 4]>,
	draw_call: DrawCall,
}

//==============================================================================
/// 걸음 하나.
//==============================================================================
#[derive(Clone, Debug)]
enum Step {
	Draw(Box<DrawStep>),
	ClearRect { rect: [i32; 4], colors: Vec<Option<[f32; 4]>>, color_write: [bool; 4], depth: Option<f32>, stencil: Option<(u8, u8)> },
	/// 정점 버퍼의 한 정점.
	WriteVertices(usize, Vec<u8>),
	/// 유니폼 버퍼의 한 블록. (참이면 나머지를 버리고 통째로)
	WriteUniforms(usize, usize, Vec<u8>, bool),
	/// 색인 버퍼의 처음.
	WriteIndices(usize, Vec<u32>),
	/// 텍스처의 한 줄. (0 과 2 는 2D, 1 은 배열)
	WriteTexture(usize, u32, Vec<u8>),
	/// 한 프로그램의 유니폼. (패스가 쓰는 프로그램이 아니어도 된다)
	WriteRatio(usize, f32),
	/// 텍스처, 샘플러, 버퍼, 정점 묶음, 판을 짓고 지운다. (묶음이 모두 흔들린다)
	Churn,
}

//==============================================================================
/// 한 패스의 걸음.
//==============================================================================
#[derive(Clone, Debug)]
struct Chunk {
	target_kind: TargetKind,
	/// 색 판마다 비우는 색. (None 이면 이어 그린다)
	clear_colors: Vec<Option<[f32; 4]>>,
	clear_depth: Option<f32>,
	clear_stencil: Option<u8>,
	step_list: Vec<Step>,
}

//==============================================================================
/// 한 길이 쓰는 자원. (길마다 따로 두어, 쓰기가 서로에게 보이지 않는다)
//==============================================================================
struct Stage {
	target_list: Vec<RenderTargetHandle>,
	resolve_target: RenderTargetHandle,
	program_list: Vec<ProgramHandle>,
	vertex_buffer: BufferHandle,
	index_buffer_list: [BufferHandle; 2],
	uniform_buffer_list: [BufferHandle; 2],
	vertex_input_list: Vec<VertexInputHandle>,
	texture_list: [TextureHandle; 3],
	sampler_list: [SamplerHandle; 2],
}

//==============================================================================
/// 실수 목록의 바이트.
//==============================================================================
fn to_bytes(values: &[f32]) -> Vec<u8> {
	values.iter().flat_map(|value| value.to_ne_bytes()).collect()
}

//==============================================================================
/// 색인의 바이트.
//==============================================================================
fn build_index_bytes(format: IndexFormat, indices: &[u32]) -> Vec<u8> {
	match format {
		IndexFormat::Uint16 => indices.iter().flat_map(|index| (*index as u16).to_ne_bytes()).collect(),
		IndexFormat::Uint32 => indices.iter().flat_map(|index| index.to_ne_bytes()).collect(),
	}
}

//==============================================================================
/// 처음 정점. (겹치는 삼각형 넷, 둘은 앞을 보고 둘은 뒤를 본다, 색의 알파가 저마다 다르다)
//==============================================================================
fn build_vertex_bytes() -> Vec<u8> {
	let position_list: [[f32; 3]; VERTEX_COUNT] = [
		[-0.9, -0.9, 0.2],
		[0.8, -0.7, 0.3],
		[-0.5, 0.9, 0.4],
		[0.9, 0.9, -0.1],
		[0.7, -0.9, 0.5],
		[-0.8, -0.2, 0.1],
		[-0.7, 0.8, -0.3],
		[-0.9, -0.6, 0.6],
		[0.6, 0.1, 0.0],
		[0.2, 0.9, 0.7],
		[0.95, -0.4, -0.5],
		[-0.3, -0.8, 0.3],
	];
	let mut bytes = Vec::new();
	for (index, position) in position_list.iter().enumerate() {
		bytes.extend(to_bytes(position));
		bytes.extend([(index * 37 % 256) as u8, (255 - index * 19) as u8, (index * 83 % 256) as u8, (60 + index * 17) as u8]);
	}
	bytes
}

//==============================================================================
/// 유니폼 블록 하나. (자리 옮김과 물들임)
//==============================================================================
fn build_block_bytes(offset: [f32; 4], tint: [f32; 4]) -> Vec<u8> {
	to_bytes(&[offset, tint].concat())
}

impl Stage {
	//==============================================================================
	/// 자원을 장치의 트레이트로 짓기.
	//==============================================================================
	fn new(device: &dyn GraphicsDevice) -> Stage {
		let nearest_sampler = SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::ClampToEdge);
		let create_attachment = |format: TextureFormat| RenderTargetAttachment::new_plane(device.create_texture(&TextureDescriptor::new_target_plane("시험", format, [SIZE, SIZE], nearest_sampler)).expect("색 판"));
		let create_surface = |format: TextureFormat, sample_count: u32| RenderTargetAttachment::Surface(device.create_surface(&SurfaceDescriptor { label: "시험", format, size: [SIZE, SIZE], sample_count }).expect("표면"));
		let create_target = |colors: Vec<RenderTargetAttachment>, depth_stencil: Option<RenderTargetAttachment>| {
			let colors: Vec<Option<RenderTargetAttachment>> = colors.into_iter().map(Some).collect();
			let target = device.create_render_target(&RenderTargetDescriptor { label: "시험", colors: &colors, depth_stencil, resolve_source: None }).expect("판");
			assert_eq!(device.check_render_target(target), Ok(()));
			target
		};
		let target_list = TARGET_KIND_LIST
			.iter()
			.map(|target_kind| match target_kind {
				TargetKind::Full => create_target(target_kind.read_color_formats().iter().map(|format| create_attachment(*format)).collect(), Some(create_surface(TextureFormat::Depth24Stencil8, 1))),
				TargetKind::Multisample => create_target(vec![create_surface(TextureFormat::Rgba8Unorm, 4)], Some(create_surface(TextureFormat::Depth24Stencil8, 4))),
				TargetKind::Opaque => create_target(vec![create_attachment(TextureFormat::Rgb8Unorm)], None),
			})
			.collect();
		let program_list = [FRAGMENT_SOURCE.to_string(), FRAGMENT_SOURCE.replace("color.brga", "color.gbra * 0.75")]
			.iter()
			.map(|fragment_source| {
				let program = device.create_program(&ProgramDescriptor { label: "시험", vertex_source: VERTEX_SOURCE, fragment_source, attribute_locations: &[], uniform_blocks: &[("TestBlock", 3)], is_deferred: false }).expect("프로그램");
				for (name, unit) in [("planeTexture", 0), ("layerTexture", 1)] {
					device.write_uniform(program, &device.find_uniform(program, name).expect("샘플러"), UniformValue::Int(1, &[unit]));
				}
				program
			})
			.collect();
		let vertex_buffer = device.create_buffer(&BufferDescriptor::new_filled("시험", BufferKind::Vertex, BufferUpdate::Sometimes, &build_vertex_bytes())).expect("정점");
		let instance_buffer = device.create_buffer(&BufferDescriptor::new_filled("시험", BufferKind::Vertex, BufferUpdate::Rarely, &to_bytes(&[0.0, 0.0, 0.3, -0.2, -0.25, 0.35]))).expect("인스턴스");
		let index_format_list = [IndexFormat::Uint16, IndexFormat::Uint32];
		let index_list: Vec<u32> = (0..VERTEX_COUNT as u32).rev().chain([0, 4, 8, 2, 6, 10]).collect();
		let index_buffer_list = index_format_list.map(|format| device.create_buffer(&BufferDescriptor::new_filled("시험", BufferKind::Index, BufferUpdate::Sometimes, &build_index_bytes(format, &index_list))).expect("색인"));
		let uniform_buffer_list = [0, 1].map(|buffer_index| {
			let mut bytes = vec![0u8; BLOCK_STRIDE * 3];
			for block_index in 0..3 {
				let shift = (buffer_index * 3 + block_index) as f32;
				bytes[block_index * BLOCK_STRIDE..block_index * BLOCK_STRIDE + BLOCK_BYTE_COUNT].copy_from_slice(&build_block_bytes([shift * 0.05, -shift * 0.03, shift * 0.02, 0.0], [1.0, 1.0 - shift * 0.1, 0.6 + shift * 0.05, 1.0 - shift * 0.05]));
			}
			device.create_buffer(&BufferDescriptor::new_filled("시험", BufferKind::Uniform, BufferUpdate::EveryFrame, &bytes)).expect("유니폼")
		});
		// 색과 자리를 모두 읽는 것, 자리만 읽는 것(색은 고정 값), 인스턴스마다 자리를 옮기는 것.
		let vertex_input_list = (0..3)
			.map(|input_index| {
				let mut builder = VertexInputBuilder::new();
				if input_index == 1 {
					builder.add_buffer(vertex_buffer, VERTEX_BYTE_COUNT, false, [(0, VertexFormat::Float3, 0)]);
				}
				else {
					builder.add_buffer(vertex_buffer, VERTEX_BYTE_COUNT, false, [(0, VertexFormat::Float3, 0), (1, VertexFormat::Unorm8x4, 12)]);
				}
				if input_index == 2 {
					builder.add_buffer(instance_buffer, 8, true, [(2, VertexFormat::Float2, 0)]);
				}
				builder.set_index(index_buffer_list[input_index % 2], index_format_list[input_index % 2]);
				device.create_vertex_input(&builder.get_descriptor()).expect("정점 묶음")
			})
			.collect();
		let texel_bytes: Vec<u8> = (0..4 * 4 * 4 * 2).map(|index| (128 + index * 73 % 128) as u8).collect();
		let create_texture = |shape: TextureShape, image: &[u8]| {
			device.create_texture(&TextureDescriptor { shape, initial_data: Some(TextureData { format: TextureFormat::Rgba8Unorm, image_list: &[image] }), ..TextureDescriptor::new_target_plane("시험", TextureFormat::Rgba8Unorm, [4, 4], nearest_sampler) }).expect("텍스처")
		};
		let texture_list = [create_texture(TextureShape::Flat, &texel_bytes[..64]), create_texture(TextureShape::Array(2), &texel_bytes), create_texture(TextureShape::Flat, &texel_bytes[50..114])];
		let sampler_list = [SamplerDescriptor::new(true, MipmapFilter::None, WrapMode::Repeat), SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::MirroredRepeat)].map(|sampler| device.create_sampler(&sampler).expect("샘플러"));
		let resolve_target = create_target(vec![create_attachment(TextureFormat::Rgba8Unorm)], None);
		Stage { target_list, resolve_target, program_list, vertex_buffer, index_buffer_list, uniform_buffer_list, vertex_input_list, texture_list, sampler_list }
	}

	//==============================================================================
	/// 판.
	//==============================================================================
	fn get_target(&self, target_kind: TargetKind) -> RenderTargetHandle {
		self.target_list[target_kind as usize]
	}
}

//==============================================================================
/// 판의 색 판마다와 깊이와 스텐실의 바이트. (날 GL 로 읽는다, 멀티샘플은 풀어서 읽는다)
//==============================================================================
fn read_target_bytes(raw: &glow::Context, stage: &Stage, target_kind: TargetKind) -> Vec<(String, Vec<u8>)> {
	let size = SIZE as i32;
	let texel_count = (SIZE * SIZE) as usize;
	let mut result = Vec::new();
	unsafe {
		raw.disable(glow::SCISSOR_TEST);
		raw.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(stage.get_target(target_kind)));
		if target_kind == TargetKind::Multisample {
			raw.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(stage.resolve_target));
			raw.blit_framebuffer(0, 0, size, size, 0, 0, size, size, glow::COLOR_BUFFER_BIT, glow::NEAREST);
			raw.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(stage.resolve_target));
		}
		for (index, format) in target_kind.read_color_formats().iter().enumerate() {
			let is_float = *format == TextureFormat::Rgba16Float;
			let mut bytes = vec![0u8; texel_count * if is_float { 16 } else { 4 }];
			raw.read_buffer(glow::COLOR_ATTACHMENT0 + index as u32);
			raw.read_pixels(0, 0, size, size, glow::RGBA, if is_float { glow::FLOAT } else { glow::UNSIGNED_BYTE }, glow::PixelPackData::Slice(Some(&mut bytes)));
			result.push((format!("색 {}", index), bytes));
		}
		raw.read_buffer(glow::COLOR_ATTACHMENT0);
		if target_kind == TargetKind::Full {
			let mut depth_bytes = vec![0u8; texel_count * 4];
			raw.read_pixels(0, 0, size, size, glow::DEPTH_COMPONENT, glow::FLOAT, glow::PixelPackData::Slice(Some(&mut depth_bytes)));
			let mut stencil_bytes = vec![0u8; texel_count];
			raw.read_pixels(0, 0, size, size, glow::STENCIL_INDEX, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut stencil_bytes)));
			result.push((String::from("깊이"), depth_bytes));
			result.push((String::from("스텐실"), stencil_bytes));
		}
		assert_eq!(raw.get_error(), glow::NO_ERROR, "읽기");
	}
	result
}

//==============================================================================
/// GL 식의 상태를 GlContext 의 함수로 모두 걸기. (꺼진 기능의 값도 건다)
//==============================================================================
unsafe fn apply_fixed_state(gl: &GlContext, fixed_state: &GlFixedState, color_count: usize) {
	unsafe {
		for (capability, is_enabled) in [
			(glow::BLEND, fixed_state.is_blend),
			(glow::CULL_FACE, fixed_state.is_cull_face),
			(glow::DEPTH_TEST, fixed_state.is_depth_test),
			(glow::STENCIL_TEST, fixed_state.is_stencil_test),
			(glow::POLYGON_OFFSET_FILL, fixed_state.is_polygon_offset),
			(glow::SAMPLE_ALPHA_TO_COVERAGE, fixed_state.is_alpha_to_coverage),
		] {
			if is_enabled {
				gl.enable(capability);
			}
			else {
				gl.disable(capability);
			}
		}
		let [source_color, target_color, source_alpha, target_alpha] = fixed_state.blend_factors;
		gl.blend_func_separate(source_color, target_color, source_alpha, target_alpha);
		gl.blend_equation_separate(fixed_state.blend_equations[0], fixed_state.blend_equations[1]);
		let [red, green, blue, alpha] = fixed_state.blend_color;
		gl.blend_color(red, green, blue, alpha);
		let [red, green, blue, alpha] = fixed_state.color_write_mask;
		gl.color_mask(red, green, blue, alpha);
		gl.draw_buffers(&fixed_state.draw_buffer_list[..color_count]);
		gl.cull_face(fixed_state.cull_face_mode);
		gl.front_face(fixed_state.front_face);
		gl.depth_func(fixed_state.depth_function);
		gl.depth_mask(fixed_state.is_depth_written);
		if let Some(stencil_faces) = &fixed_state.stencil_faces {
			for (face, stencil) in [glow::FRONT, glow::BACK].into_iter().zip(stencil_faces) {
				gl.stencil_func_separate(face, stencil.function.0, stencil.function.1, stencil.function.2);
				gl.stencil_op_separate(face, stencil.operation[0], stencil.operation[1], stencil.operation[2]);
				gl.stencil_mask_separate(face, stencil.write_mask);
			}
		}
		gl.polygon_offset(fixed_state.polygon_offset[0], fixed_state.polygon_offset[1]);
	}
}

//==============================================================================
/// 지금 길로 색 판 몇을 glClear 로 비우기. (색 판마다 색이 달라 하나씩 고른다, 마스크와 가위는 부르는 쪽이 건다)
//==============================================================================
unsafe fn clear_colors_directly(gl: &GlContext, colors: &[Option<[f32; 4]>], color_count: usize) {
	for (index, color) in colors.iter().enumerate().take(color_count) {
		let Some([red, green, blue, alpha]) = *color else {
			continue;
		};
		let mut draw_buffer_list = vec![glow::NONE; color_count];
		draw_buffer_list[index] = glow::COLOR_ATTACHMENT0 + index as u32;
		unsafe {
			gl.draw_buffers(&draw_buffer_list);
			gl.clear_color(red, green, blue, alpha);
			gl.clear(glow::COLOR_BUFFER_BIT);
		}
	}
}

//==============================================================================
/// 지금 길로 한 패스 그리기.
///
/// # 돌려줌
/// 그리기마다 상태 캐시의 기억에서 지은 고정 상태. (다른 장치가 못 하는 상태면 그리지 않고 None)
//==============================================================================
fn run_directly(gl: &GlContext, stage: &Stage, chunk: &Chunk) -> Vec<Option<DrawState>> {
	let color_count = chunk.target_kind.read_color_formats().len();
	let target = stage.get_target(chunk.target_kind);
	let signature = gl.read_device_target_signature(Some(target));
	let mut draw_state_list = Vec::new();
	glstatecache::reset(gl);
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target));
		gl.disable(glow::SCISSOR_TEST);
		gl.color_mask(true, true, true, true);
		gl.depth_mask(true);
		gl.stencil_mask(0xFF);
		clear_colors_directly(gl, &chunk.clear_colors, color_count);
		let mut clear_mask = 0;
		if let Some(clear_depth) = chunk.clear_depth {
			gl.clear_depth_f32(clear_depth);
			clear_mask |= glow::DEPTH_BUFFER_BIT;
		}
		if let Some(clear_stencil) = chunk.clear_stencil {
			gl.clear_stencil(clear_stencil as i32);
			clear_mask |= glow::STENCIL_BUFFER_BIT;
		}
		if clear_mask != 0 {
			gl.clear(clear_mask);
		}
		for step in &chunk.step_list {
			gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target));
			match step {
				Step::Draw(draw_step) => {
					apply_fixed_state(gl, &draw_step.fixed_state, color_count);
					let draw_state = read_draw_state(gl, draw_step.mode, &signature).ok();
					draw_state_list.push(draw_state);
					if draw_state.is_none() {
						continue;
					}
					let program = stage.program_list[draw_step.program_index];
					gl.use_program(Some(program));
					gl.uniform_1_f32(gl.find_device_uniform(program, "ratio").as_ref(), draw_step.ratio);
					gl.set_device_vertex_input(Some(stage.vertex_input_list[draw_step.vertex_input_index]));
					gl.set_device_constant_attribute(1, draw_step.constant_color);
					gl.set_device_constant_attribute(2, draw_step.constant_offset);
					for (unit, (texture_target, texture)) in [(glow::TEXTURE_2D, stage.texture_list[draw_step.plane_texture_index]), (glow::TEXTURE_2D_ARRAY, stage.texture_list[1])].into_iter().enumerate() {
						gl.active_texture(glow::TEXTURE0 + unit as u32);
						gl.bind_texture(texture_target, Some(texture));
						gl.bind_sampler(unit as u32, draw_step.sampler_list[unit].map(|sampler_index| stage.sampler_list[sampler_index]));
					}
					let (buffer_index, block_index) = draw_step.uniform_buffer;
					gl.set_device_uniform_buffer(3, stage.uniform_buffer_list[buffer_index], block_index.map(|block_index| (block_index * BLOCK_STRIDE, BLOCK_BYTE_COUNT)));
					let [left, bottom, width, height] = draw_step.viewport;
					gl.viewport(left, bottom, width, height);
					match draw_step.scissor {
						Some([left, bottom, width, height]) => {
							gl.enable(glow::SCISSOR_TEST);
							gl.scissor(left, bottom, width, height);
						}
						None => {
							gl.disable(glow::SCISSOR_TEST);
						}
					}
					let DrawCall { is_indexed, first, count, instance_count } = draw_step.draw_call;
					if is_indexed {
						let (element_type, element_byte_count) = if draw_step.vertex_input_index % 2 == 0 { (glow::UNSIGNED_SHORT, 2) } else { (glow::UNSIGNED_INT, 4) };
						gl.draw_elements_instanced(draw_step.mode, count as i32, element_type, first as i32 * element_byte_count, instance_count as i32);
					}
					else {
						gl.draw_arrays_instanced(draw_step.mode, first as i32, count as i32, instance_count as i32);
					}
				}
				Step::ClearRect { rect, colors, color_write, depth, stencil } => {
					gl.enable(glow::SCISSOR_TEST);
					gl.scissor(rect[0], rect[1], rect[2], rect[3]);
					gl.color_mask(color_write[0], color_write[1], color_write[2], color_write[3]);
					clear_colors_directly(gl, colors, color_count);
					if let Some(depth) = depth {
						gl.depth_mask(true);
						gl.clear_depth_f32(*depth);
						gl.clear(glow::DEPTH_BUFFER_BIT);
					}
					if let Some((stencil, write_mask)) = stencil {
						gl.stencil_mask(*write_mask as u32);
						gl.clear_stencil(*stencil as i32);
						gl.clear(glow::STENCIL_BUFFER_BIT);
					}
				}
				Step::WriteVertices(vertex_index, bytes) => {
					gl.write_device_buffer(stage.vertex_buffer, vertex_index * VERTEX_BYTE_COUNT, bytes, false);
				}
				Step::WriteUniforms(buffer_index, block_index, bytes, is_rest_discarded) => {
					gl.write_device_buffer(stage.uniform_buffer_list[*buffer_index], if *is_rest_discarded { 0 } else { block_index * BLOCK_STRIDE }, bytes, *is_rest_discarded);
				}
				Step::WriteIndices(buffer_index, indices) => {
					gl.write_device_buffer(stage.index_buffer_list[*buffer_index], 0, &build_index_bytes([IndexFormat::Uint16, IndexFormat::Uint32][*buffer_index], indices), false);
				}
				Step::WriteTexture(texture_index, row, bytes) => {
					gl.write_device_texture(stage.texture_list[*texture_index], &TextureRegion { level: 0, layer: (*texture_index % 2) as u32, origin: [0, *row], size: [4, 1] }, TextureFormat::Rgba8Unorm, bytes, 16);
				}
				Step::WriteRatio(program_index, ratio) => {
					let program = stage.program_list[*program_index];
					gl.use_program(Some(program));
					gl.uniform_1_f32(gl.find_device_uniform(program, "ratio").as_ref(), *ratio);
				}
				Step::Churn => {
				}
			}
		}
		// 상태가 남아 있지 않게 판의 그릴 색 버퍼를 되돌린다. (장치가 지은 판은 모두 켜져 있다고 장치가 믿는다)
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target));
		gl.draw_buffers(&GlDrawBufferList::new_enabled(color_count).expect("색 판").0[..color_count]);
		assert_eq!(gl.read_opengl("raw").get_error(), glow::NO_ERROR, "지금 길");
	}
	draw_state_list
}

//==============================================================================
/// 자원을 짓고 지워 장치의 묶음을 흔들기.
//==============================================================================
fn churn_resources(device: &dyn GraphicsDevice, stage: &Stage) {
	let sampler = SamplerDescriptor::new(true, MipmapFilter::None, WrapMode::Repeat);
	let texture = device.create_texture(&TextureDescriptor::new_target_plane("흔들기", TextureFormat::Rgba8Unorm, [4, 4], sampler)).expect("텍스처");
	device.set_texture_sampler(texture, &SamplerDescriptor { is_magnify_linear: false, ..sampler });
	let render_target = device.create_render_target(&RenderTargetDescriptor { label: "흔들기", colors: &[Some(RenderTargetAttachment::new_plane(texture))], depth_stencil: None, resolve_source: None }).expect("판");
	assert_eq!(device.check_render_target(render_target), Ok(()));
	let index_buffer = device.create_buffer(&BufferDescriptor::new_filled("흔들기", BufferKind::Index, BufferUpdate::Rarely, &[0; 12])).expect("색인");
	let mut builder = VertexInputBuilder::new();
	builder.add_buffer(stage.vertex_buffer, VERTEX_BYTE_COUNT, false, [(0, VertexFormat::Float3, 0)]);
	builder.set_index(index_buffer, IndexFormat::Uint16);
	let vertex_input = device.create_vertex_input(&builder.get_descriptor()).expect("정점 묶음");
	device.set_index_buffer(vertex_input, None);
	device.delete_vertex_input(vertex_input);
	device.delete_buffer(index_buffer);
	device.delete_render_target(render_target);
	device.delete_texture(texture);
	let sampler_handle = device.create_sampler(&sampler).expect("샘플러");
	device.delete_sampler(sampler_handle);
}

//==============================================================================
/// 트레이트만으로 한 패스 그리기.
///
/// # 인자
/// - `forget`: 그리기마다 장치의 기억을 잊게 하는 것. (있으면 고를 것을 모두 고르고, 없으면 앞 그리기와 다른 것만 고른다)
//==============================================================================
fn run_with_trait(device: &dyn GraphicsDevice, stage: &Stage, chunk: &Chunk, draw_state_list: &[Option<DrawState>], forget: Option<&dyn Fn()>) {
	let target = stage.get_target(chunk.target_kind);
	let signature = device.read_target_signature(Some(target));
	let choose_actions = |is_cleared: bool| (if is_cleared { LoadAction::Clear } else { LoadAction::Load }, StoreAction::Store);
	device.begin_pass(&PassDescriptor {
		label: "시험",
		target: Some(target),
		color_actions: std::array::from_fn(|index| choose_actions(chunk.clear_colors.get(index).is_some_and(|color| color.is_some()))),
		clear_colors: std::array::from_fn(|index| chunk.clear_colors.get(index).copied().flatten().unwrap_or([9.0; 4])),
		depth_actions: choose_actions(chunk.clear_depth.is_some()),
		stencil_actions: choose_actions(chunk.clear_stencil.is_some()),
		clear_depth: chunk.clear_depth.unwrap_or(0.5),
		clear_stencil: chunk.clear_stencil.unwrap_or(77),
	});
	let mut previous: Option<(&DrawStep, PipelineDescriptor, DrawState)> = None;
	let mut ratio_list = [None; 2];
	let mut draw_state_iterator = draw_state_list.iter();
	for step in &chunk.step_list {
		match step {
			Step::Draw(draw_step) => {
				let Some(draw_state) = draw_state_iterator.next().expect("그리기마다 하나") else {
					continue;
				};
				let previous_choice = previous.filter(|_| forget.is_none());
				if let Some(forget) = forget {
					forget();
				}
				let program = stage.program_list[draw_step.program_index];
				let vertex_input = stage.vertex_input_list[draw_step.vertex_input_index];
				let pipeline = PipelineDescriptor { program, vertex_layout: device.read_vertex_layout(vertex_input), state: draw_state.state, target: signature };
				// 앞 그리기와 같은 것은 부르지 않는다. (previous_choice 가 None 이면 모두 부른다)
				macro_rules! choose_changed {
					($is_same:expr, $call:expr) => {
						if !previous_choice.as_ref().is_some_and($is_same) {
							$call;
						}
					};
				}
				choose_changed!(|(_, previous_pipeline, _)| *previous_pipeline == pipeline, device.set_pipeline(&pipeline).expect("파이프라인"));
				if forget.is_some() || ratio_list[draw_step.program_index] != Some(draw_step.ratio) {
					ratio_list[draw_step.program_index] = Some(draw_step.ratio);
					device.write_uniform(program, &device.find_uniform(program, "ratio").expect("유니폼"), UniformValue::Float(1, &[draw_step.ratio]));
				}
				choose_changed!(|(previous_step, _, _)| previous_step.vertex_input_index == draw_step.vertex_input_index, device.set_vertex_input(Some(vertex_input)));
				choose_changed!(|(previous_step, _, _)| previous_step.constant_color == draw_step.constant_color, device.set_constant_attribute(1, draw_step.constant_color));
				choose_changed!(|(previous_step, _, _)| previous_step.constant_offset == draw_step.constant_offset, device.set_constant_attribute(2, draw_step.constant_offset));
				for (unit, texture_index) in [(1, 1), (0, draw_step.plane_texture_index)] {
					choose_changed!(
						|(previous_step, _, _)| previous_step.sampler_list[unit] == draw_step.sampler_list[unit] && (unit == 1 || previous_step.plane_texture_index == texture_index),
						device.set_texture(unit as u32, Some(stage.texture_list[texture_index]), draw_step.sampler_list[unit].map(|sampler_index| stage.sampler_list[sampler_index]))
					);
				}
				let (buffer_index, block_index) = draw_step.uniform_buffer;
				choose_changed!(|(previous_step, _, _)| previous_step.uniform_buffer == draw_step.uniform_buffer, device.set_uniform_buffer(3, stage.uniform_buffer_list[buffer_index], block_index.map(|block_index| (block_index * BLOCK_STRIDE, BLOCK_BYTE_COUNT))));
				choose_changed!(|(previous_step, _, _)| previous_step.viewport == draw_step.viewport, device.set_viewport(draw_step.viewport));
				// 연 패스의 처음 값과 같은 것도 보내지 않는다.
				if forget.is_some() || previous_choice.and_then(|(previous_step, _, _)| previous_step.scissor) != draw_step.scissor {
					device.set_scissor(draw_step.scissor);
				}
				if forget.is_some() || previous_choice.map_or(0, |(_, _, previous_state)| previous_state.stencil_reference) != draw_state.stencil_reference {
					device.set_stencil_reference(draw_state.stencil_reference);
				}
				if forget.is_some() || previous_choice.map_or([0.0; 4], |(_, _, previous_state)| previous_state.blend_color) != draw_state.blend_color {
					device.set_blend_color(draw_state.blend_color);
				}
				device.draw(&draw_step.draw_call);
				previous = Some((draw_step, pipeline, *draw_state));
			}
			Step::ClearRect { rect, colors, color_write, depth, stencil } => {
				device.clear_rect(*rect, colors, *color_write, *depth, *stencil);
			}
			Step::WriteVertices(vertex_index, bytes) => {
				device.write_buffer(stage.vertex_buffer, vertex_index * VERTEX_BYTE_COUNT, bytes, false);
			}
			Step::WriteUniforms(buffer_index, block_index, bytes, is_rest_discarded) => {
				device.write_buffer(stage.uniform_buffer_list[*buffer_index], if *is_rest_discarded { 0 } else { block_index * BLOCK_STRIDE }, bytes, *is_rest_discarded);
			}
			Step::WriteIndices(buffer_index, indices) => {
				device.write_buffer(stage.index_buffer_list[*buffer_index], 0, &build_index_bytes([IndexFormat::Uint16, IndexFormat::Uint32][*buffer_index], indices), false);
			}
			Step::WriteTexture(texture_index, row, bytes) => {
				device.write_texture(stage.texture_list[*texture_index], &TextureRegion { level: 0, layer: (*texture_index % 2) as u32, origin: [0, *row], size: [4, 1] }, TextureFormat::Rgba8Unorm, bytes, 16);
			}
			Step::WriteRatio(program_index, ratio) => {
				let program = stage.program_list[*program_index];
				ratio_list[*program_index] = Some(*ratio);
				device.write_uniform(program, &device.find_uniform(program, "ratio").expect("유니폼"), UniformValue::Float(1, &[*ratio]));
			}
			Step::Churn => {
				churn_resources(device, stage);
			}
		}
	}
	device.end_pass();
}

//==============================================================================
/// 세 길로 그리고 견주는 자리.
//==============================================================================
struct Comparison {
	gl: Rc<GlContext>,
	stage_list: [Stage; 3],
	/// 견준 판의 수와 그 가운데 서로 다른 그림의 수. (시험이 빈 그림만 견주지 않았는지)
	picture_list: Vec<Vec<u8>>,
	drawn_count: usize,
}

impl Comparison {
	//==============================================================================
	/// 컨텍스트와 길마다의 자원 짓기. (상태 캐시는 지금 길이 쓴다)
	//==============================================================================
	fn new() -> Comparison {
		let gl = glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트를 짓지 못함");
		glstatecache::attach(&gl);
		let stage_list = [0, 1, 2].map(|_| Stage::new(gl.read_opengl_device("시험")));
		Comparison { gl, stage_list, picture_list: Vec::new(), drawn_count: 0 }
	}

	//==============================================================================
	/// 한 패스를 세 길로 그려 견주기.
	//==============================================================================
	fn check(&mut self, name: &str, chunk: &Chunk) {
		let gl: &GlContext = &self.gl;
		let device = gl.read_opengl_device("시험");
		let raw = gl.read_opengl("raw");
		let draw_state_list = run_directly(gl, &self.stage_list[0], chunk);
		self.drawn_count += draw_state_list.iter().flatten().count();
		device.forget_explicit_state();
		run_with_trait(device, &self.stage_list[1], chunk, &draw_state_list, None);
		run_with_trait(device, &self.stage_list[2], chunk, &draw_state_list, Some(&|| device.forget_explicit_state()));
		assert_eq!(unsafe { raw.get_error() }, glow::NO_ERROR, "{}: 명시 길의 GL 오류", name);
		let [direct, changed, complete] = [0, 1, 2].map(|index| read_target_bytes(raw, &self.stage_list[index], chunk.target_kind));
		for (((part_name, direct_bytes), (_, changed_bytes)), (_, complete_bytes)) in direct.iter().zip(&changed).zip(&complete) {
			for (way_name, bytes) in [("바뀐 것만", changed_bytes), ("모두 다시", complete_bytes)] {
				let different_count = direct_bytes.iter().zip(bytes).filter(|(direct_byte, byte)| direct_byte != byte).count();
				assert_eq!(different_count, 0, "{}: {:?} 의 {} 이 지금 길과 {} 이 다르다\n{:?}\n{:?}", name, chunk.target_kind, part_name, way_name, chunk, draw_state_list);
			}
		}
		let picture = direct.into_iter().flat_map(|(_, bytes)| bytes).collect();
		if !self.picture_list.contains(&picture) {
			self.picture_list.push(picture);
		}
	}
}

//==============================================================================
/// 아무것도 켜지 않은 상태. (그 판의 색 판에 모두 그린다)
//==============================================================================
fn create_fixed_state(target_kind: TargetKind) -> GlFixedState {
	let stencil = GlStencilState { function: (glow::ALWAYS, 0, 0xFF), operation: [glow::KEEP; 3], write_mask: 0xFF };
	GlFixedState {
		is_blend: false,
		blend_factors: [glow::ONE, glow::ZERO, glow::ONE, glow::ZERO],
		blend_equations: [glow::FUNC_ADD; 2],
		blend_color: [0.0; 4],
		color_write_mask: [true; 4],
		draw_buffer_list: GlDrawBufferList::new_enabled(target_kind.read_color_formats().len()).expect("색 판").0,
		is_cull_face: false,
		cull_face_mode: glow::BACK,
		front_face: glow::CCW,
		is_depth_test: false,
		depth_function: glow::LESS,
		is_depth_written: true,
		is_stencil_test: false,
		stencil_faces: Some([stencil; 2]),
		is_polygon_offset: false,
		polygon_offset: [0.0; 2],
		is_alpha_to_coverage: false,
		is_sample_coverage: false,
		is_rasterizer_discard: false,
	}
}

//==============================================================================
/// 정점 열둘을 모두 그리는 걸음.
//==============================================================================
fn create_draw_step(fixed_state: GlFixedState) -> DrawStep {
	DrawStep {
		program_index: 0,
		fixed_state,
		mode: glow::TRIANGLES,
		vertex_input_index: 0,
		constant_color: [1.0; 4],
		constant_offset: [0.0; 4],
		plane_texture_index: 0,
		sampler_list: [None, None],
		uniform_buffer: (0, Some(0)),
		ratio: 0.5,
		viewport: [0, 0, SIZE as i32, SIZE as i32],
		scissor: None,
		draw_call: DrawCall { is_indexed: false, first: 0, count: VERTEX_COUNT as u32, instance_count: 1 },
	}
}

//==============================================================================
/// 비우고, 바탕을 깔고, 시험할 상태로 그리는 패스. (바탕은 불투명하게 깊이 0.55 언저리로 덮어, 섞기와 깊이와 스텐실이 견줄 것이 있다)
//==============================================================================
fn create_chunk(target_kind: TargetKind, step_list: Vec<Step>) -> Chunk {
	let mut background_state = create_fixed_state(target_kind);
	background_state.is_depth_test = true;
	background_state.depth_function = glow::ALWAYS;
	background_state.is_stencil_test = true;
	let stencil = GlStencilState { function: (glow::ALWAYS, 2, 0xFF), operation: [glow::KEEP, glow::KEEP, glow::REPLACE], write_mask: 0xFF };
	background_state.stencil_faces = Some([stencil; 2]);
	let background = DrawStep { uniform_buffer: (1, Some(2)), draw_call: DrawCall { is_indexed: false, first: 3, count: 6, instance_count: 1 }, ..create_draw_step(background_state) };
	Chunk {
		target_kind,
		clear_colors: [[0.25, 0.5, 0.125, 0.75], [1.5, -0.5, 0.25, 0.5], [0.7, 0.3, 0.1, 0.4]][..target_kind.read_color_formats().len()].iter().map(|color| Some(*color)).collect(),
		clear_depth: Some(0.7),
		clear_stencil: Some(1),
		step_list: [vec![Step::Draw(Box::new(background))], step_list].concat(),
	}
}

//==============================================================================
/// 상태 하나로 한 번 그리는 패스.
//==============================================================================
fn create_state_chunk(target_kind: TargetKind, change: impl FnOnce(&mut DrawStep)) -> Chunk {
	let mut draw_step = create_draw_step(create_fixed_state(target_kind));
	change(&mut draw_step);
	create_chunk(target_kind, vec![Step::Draw(Box::new(draw_step))])
}

/// 섞기 인자 모두. (끝의 것은 그리는 것의 인자로만 쓴다)
const BLEND_FACTOR_LIST: [u32; 15] = [
	glow::ZERO,
	glow::ONE,
	glow::SRC_COLOR,
	glow::ONE_MINUS_SRC_COLOR,
	glow::SRC_ALPHA,
	glow::ONE_MINUS_SRC_ALPHA,
	glow::DST_COLOR,
	glow::ONE_MINUS_DST_COLOR,
	glow::DST_ALPHA,
	glow::ONE_MINUS_DST_ALPHA,
	glow::CONSTANT_COLOR,
	glow::ONE_MINUS_CONSTANT_COLOR,
	glow::CONSTANT_ALPHA,
	glow::ONE_MINUS_CONSTANT_ALPHA,
	glow::SRC_ALPHA_SATURATE,
];
/// 섞기 식 모두.
const BLEND_EQUATION_LIST: [u32; 5] = [glow::FUNC_ADD, glow::FUNC_SUBTRACT, glow::FUNC_REVERSE_SUBTRACT, glow::MIN, glow::MAX];
/// 견주기 모두.
const COMPARE_LIST: [u32; 8] = [glow::NEVER, glow::LESS, glow::EQUAL, glow::LEQUAL, glow::GREATER, glow::NOTEQUAL, glow::GEQUAL, glow::ALWAYS];
/// 스텐실 연산 모두.
const STENCIL_OPERATION_LIST: [u32; 8] = [glow::KEEP, glow::ZERO, glow::REPLACE, glow::INCR, glow::DECR, glow::INVERT, glow::INCR_WRAP, glow::DECR_WRAP];

//==============================================================================
/// 섞기 인자와 식의 모든 갈래. (인자마다 그리는 것과 판의 자리, 색과 알파에 하나씩)
//==============================================================================
#[test]
fn every_blend_factor_and_equation_matches() {
	let mut comparison = Comparison::new();
	for target_kind in TARGET_KIND_LIST {
		for (index, factor) in BLEND_FACTOR_LIST.into_iter().enumerate() {
			let other_factor = BLEND_FACTOR_LIST[(index * 5 + 3) % 14];
			// 상수 색과 상수 알파를 한 짝에 섞는 것은 WebGL 이 받지 않는다. (맥의 GL 은 받는다)
			for blend_factors in [[factor, glow::ONE, other_factor, glow::ONE], [glow::ONE, factor, glow::SRC_ALPHA, factor], [factor, other_factor, factor, glow::ZERO]] {
				if blend_factors[1] == glow::SRC_ALPHA_SATURATE {
					continue;
				}
				comparison.check(&format!("섞기 인자 {:X?}", blend_factors), &create_state_chunk(target_kind, |draw_step| draw_step.fixed_state = GlFixedState { is_blend: true, blend_factors, blend_color: [0.2, 0.9, 0.4, 0.6], ..draw_step.fixed_state.clone() }));
			}
		}
		for color_equation in BLEND_EQUATION_LIST {
			for alpha_equation in BLEND_EQUATION_LIST {
				comparison.check("섞기 식", &create_state_chunk(target_kind, |draw_step| draw_step.fixed_state = GlFixedState { is_blend: true, blend_factors: [glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA, glow::ONE, glow::ONE], blend_equations: [color_equation, alpha_equation], ..draw_step.fixed_state.clone() }));
			}
		}
	}
	assert!(comparison.picture_list.len() > 100, "서로 다른 그림 {}", comparison.picture_list.len());
}

//==============================================================================
/// 색 쓰기 마스크, 그릴 색 판, 면 버리기와 앞면의 방향, 깊이 견주기와 쓰기, 깊이 밀기, 알파 덮기.
//==============================================================================
#[test]
fn masks_faces_depth_and_coverage_match() {
	let mut comparison = Comparison::new();
	for target_kind in TARGET_KIND_LIST {
		for mask in 0..16 {
			comparison.check("색 쓰기", &create_state_chunk(target_kind, |draw_step| draw_step.fixed_state.color_write_mask = [0, 1, 2, 3].map(|channel| mask & (1 << channel) != 0)));
		}
		for (is_cull_face, cull_face_mode) in [(false, glow::BACK), (true, glow::BACK), (true, glow::FRONT)] {
			for front_face in [glow::CCW, glow::CW] {
				comparison.check("면", &create_state_chunk(target_kind, |draw_step| draw_step.fixed_state = GlFixedState { is_cull_face, cull_face_mode, front_face, ..draw_step.fixed_state.clone() }));
			}
		}
		for depth_function in COMPARE_LIST {
			for is_depth_written in [true, false] {
				for polygon_offset in [None, Some([1.5, 3.0]), Some([-2.0, -4.0])] {
					comparison.check(
						"깊이",
						&create_state_chunk(target_kind, |draw_step| draw_step.fixed_state = GlFixedState { is_depth_test: true, depth_function, is_depth_written, is_polygon_offset: polygon_offset.is_some(), polygon_offset: polygon_offset.unwrap_or([5.0, 6.0]), ..draw_step.fixed_state.clone() }),
					);
				}
			}
		}
		comparison.check("알파 덮기", &create_state_chunk(target_kind, |draw_step| draw_step.fixed_state.is_alpha_to_coverage = true));
	}
	for color_attachment_mask in 0..8u32 {
		let chunk = create_state_chunk(TargetKind::Full, |draw_step| {
			for (index, draw_buffer) in draw_step.fixed_state.draw_buffer_list.iter_mut().enumerate() {
				*draw_buffer = if color_attachment_mask & (1 << index) != 0 { glow::COLOR_ATTACHMENT0 + index as u32 } else { glow::NONE };
			}
		});
		comparison.check("그릴 색 판", &chunk);
	}
	assert!(comparison.picture_list.len() > 60, "서로 다른 그림 {}", comparison.picture_list.len());
}

//==============================================================================
/// 스텐실의 견주기와 연산의 모든 갈래, 앞뒤가 다른 스텐실, 읽기와 쓰기 마스크.
//==============================================================================
#[test]
fn every_stencil_path_matches() {
	let mut comparison = Comparison::new();
	let mut check = |front: GlStencilState, back: GlStencilState, is_depth_test: bool| {
		comparison.check("스텐실", &create_state_chunk(TargetKind::Full, |draw_step| draw_step.fixed_state = GlFixedState { is_stencil_test: true, stencil_faces: Some([front, back]), is_depth_test, ..draw_step.fixed_state.clone() }));
	};
	let base = GlStencilState { function: (glow::EQUAL, 2, 0xFF), operation: [glow::INVERT, glow::INCR, glow::REPLACE], write_mask: 0xFF };
	for (index, function) in COMPARE_LIST.into_iter().enumerate() {
		check(GlStencilState { function: (function, 2, 0xFF), ..base }, GlStencilState { function: (function, 2, 0xFF), ..base }, index % 2 == 0);
		check(GlStencilState { function: (function, 2, 0xFF), ..base }, GlStencilState { function: (COMPARE_LIST[(index + 3) % 8], 2, 0xFF), operation: [glow::KEEP, glow::DECR_WRAP, glow::ZERO], ..base }, index % 2 == 1);
		check(GlStencilState { function: (function, 2, 0x01), write_mask: 0x0F, ..base }, GlStencilState { function: (function, 2, 0x01), write_mask: 0x0F, ..base }, true);
	}
	for (index, operation) in STENCIL_OPERATION_LIST.into_iter().enumerate() {
		for slot in 0..3 {
			let mut operations = [glow::KEEP; 3];
			operations[slot] = operation;
			let face = GlStencilState { function: (if slot == 0 { glow::LESS } else { glow::EQUAL }, 2, 0xFF), operation: operations, ..base };
			check(face, face, slot != 2);
			check(GlStencilState { operation: [operation, operation, STENCIL_OPERATION_LIST[(index + 1) % 8]], ..face }, face, true);
		}
	}
	assert!(comparison.picture_list.len() > 30, "서로 다른 그림 {}", comparison.picture_list.len());
}

//==============================================================================
/// 가위, 뷰포트, 네모 비우기, 따로 묶은 샘플러, 고정 정점 속성, 유니폼 블록의 구간, 색인의 시작 자리, 인스턴스 그리기, 도형.
//==============================================================================
#[test]
fn bindings_and_draw_calls_match() {
	let mut comparison = Comparison::new();
	let half_rect = [3, 2, 7, 9];
	for target_kind in TARGET_KIND_LIST {
		let mut check = |name: &str, change: &dyn Fn(&mut DrawStep)| comparison.check(name, &create_state_chunk(target_kind, |draw_step| change(draw_step)));
		check("가위", &|draw_step| draw_step.scissor = Some(half_rect));
		check("판 밖의 가위", &|draw_step| draw_step.scissor = Some([-5, 4, 40, 40]));
		check("뷰포트", &|draw_step| draw_step.viewport = half_rect);
		for sampler_list in [[Some(0), None], [Some(1), Some(0)], [None, Some(1)]] {
			check("샘플러", &|draw_step| draw_step.sampler_list = sampler_list);
		}
		check("텍스처", &|draw_step| draw_step.plane_texture_index = 2);
		for vertex_input_index in 0..3 {
			for (is_indexed, first, count) in [(false, 0, 12), (false, 3, 6), (true, 0, 18), (true, 5, 9), (true, 12, 6)] {
				for instance_count in [1, 3] {
					check("그리기", &|draw_step| {
						draw_step.vertex_input_index = vertex_input_index;
						draw_step.constant_color = [0.9, 0.2, 0.6, 0.8];
						draw_step.constant_offset = [0.1, -0.15, 0.0, 1.0];
						draw_step.draw_call = DrawCall { is_indexed, first, count, instance_count };
					});
				}
			}
		}
		for uniform_buffer in [(0, None), (0, Some(1)), (0, Some(2)), (1, None), (1, Some(1))] {
			check("유니폼 블록", &|draw_step| draw_step.uniform_buffer = uniform_buffer);
		}
		for mode in [glow::TRIANGLE_STRIP, glow::LINES, glow::POINTS] {
			check("도형", &|draw_step| draw_step.mode = mode);
		}
	}
	// 네모 비우기. (앞뒤의 그리기가 고른 가위와 마스크를 그대로 쓴다)
	for target_kind in TARGET_KIND_LIST {
		let color_count = target_kind.read_color_formats().len();
		let mut masked_state = create_fixed_state(target_kind);
		masked_state.color_write_mask = [true, false, true, true];
		masked_state.is_depth_test = true;
		masked_state.depth_function = glow::GEQUAL;
		masked_state.is_depth_written = false;
		masked_state.draw_buffer_list[0] = if color_count > 1 { glow::NONE } else { glow::COLOR_ATTACHMENT0 };
		let masked_step = DrawStep { scissor: Some([1, 1, 12, 12]), draw_call: DrawCall { is_indexed: false, first: 0, count: 6, instance_count: 1 }, ..create_draw_step(masked_state) };
		let after_step = DrawStep { draw_call: DrawCall { is_indexed: false, first: 6, count: 6, instance_count: 1 }, ..masked_step.clone() };
		let color_list = [Some([0.1, 0.7, 0.3, 0.2]), None, Some([0.5, 0.25, 0.9, 1.0])];
		for (colors, color_write, depth, stencil) in [
			(color_list.to_vec(), [true; 4], None, None),
			(color_list.to_vec(), [false, true, false, true], Some(0.1), None),
			(Vec::new(), [true; 4], Some(0.35), Some((0xA5, 0x3C))),
			(vec![Some([0.0; 4]); 3], [true; 4], None, Some((9, 0xFF))),
			(vec![None, Some([-1.0, 2.0, 0.5, 0.25])], [true; 4], Some(1.0), Some((200, 0xF0))),
		] {
			let clear_step = Step::ClearRect { rect: half_rect, colors: colors[..colors.len().min(color_count)].to_vec(), color_write, depth, stencil };
			comparison.check("네모 비우기", &create_chunk(target_kind, vec![Step::Draw(Box::new(masked_step.clone())), clear_step.clone(), Step::Draw(Box::new(after_step.clone())), clear_step]));
		}
	}
	assert!(comparison.picture_list.len() > 80, "서로 다른 그림 {}", comparison.picture_list.len());
}

//==============================================================================
/// 패스 가운데의 버퍼와 텍스처 쓰기, 자원 짓고 지우기 뒤에 이어 그리기, 패스를 끊고 다시 열기.
//==============================================================================
#[test]
fn writes_and_reopened_passes_match() {
	let mut comparison = Comparison::new();
	for target_kind in TARGET_KIND_LIST {
		let step_list_of = |write: Step| {
			let draw_step = DrawStep { sampler_list: [Some(0), None], uniform_buffer: (0, None), constant_offset: [0.1, 0.0, 0.0, 1.0], draw_call: DrawCall { is_indexed: true, first: 0, count: 6, instance_count: 1 }, ..create_draw_step(create_fixed_state(target_kind)) };
			vec![Step::Draw(Box::new(draw_step.clone())), write, Step::Draw(Box::new(DrawStep { draw_call: DrawCall { first: 6, ..draw_step.draw_call }, ..draw_step }))]
		};
		for write in [
			Step::WriteVertices(3, build_vertex_bytes()[..VERTEX_BYTE_COUNT * 2].to_vec()),
			Step::WriteUniforms(0, 0, build_block_bytes([0.2, -0.3, 0.0, 0.0], [0.4, 1.0, 0.7, 0.9]), false),
			Step::WriteUniforms(0, 0, build_block_bytes([-0.1, 0.2, 0.1, 0.0], [1.0, 0.3, 0.8, 1.0]), true),
			Step::WriteIndices(0, vec![0, 1, 2, 9, 10, 11, 3, 4, 5]),
			Step::WriteTexture(0, 1, vec![200, 10, 90, 255, 30, 220, 60, 128, 255, 255, 0, 64, 17, 34, 51, 68]),
			Step::WriteTexture(1, 2, vec![1; 16]),
			Step::WriteTexture(2, 3, vec![90; 16]),
			Step::WriteRatio(1, 0.9),
			Step::Churn,
		] {
			let mut chunk = create_chunk(target_kind, step_list_of(write));
			comparison.check("쓰고 이어 그리기", &chunk);
			// 이어서 다시 연 패스. (비우지 않고 이어 그린다)
			chunk.clear_colors = vec![None; chunk.clear_colors.len()];
			chunk.clear_depth = None;
			chunk.clear_stencil = None;
			chunk.step_list.remove(0);
			comparison.check("다시 연 패스", &chunk);
		}
	}
	assert!(comparison.picture_list.len() > 18, "서로 다른 그림 {}", comparison.picture_list.len());
}

//==============================================================================
/// 섞기 쉬운 수. (시험마다 같은 차례)
//==============================================================================
struct NumberSequence(u64);

impl NumberSequence {
	//==============================================================================
	/// 0 부터 count 앞까지의 수.
	//==============================================================================
	fn read(&mut self, count: usize) -> usize {
		self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
		(self.0 >> 33) as usize % count
	}

	//==============================================================================
	/// 목록에서 하나.
	//==============================================================================
	fn pick<T: Copy>(&mut self, list: &[T]) -> T {
		list[self.read(list.len())]
	}

	//==============================================================================
	/// 0 ~ 1 의 수.
	//==============================================================================
	fn read_ratio(&mut self) -> f32 {
		self.read(17) as f32 / 16.0
	}
}

//==============================================================================
/// 그리기 하나를 조금 바꾸기. (이웃한 그리기가 몇 가지만 다르게)
//==============================================================================
fn change_draw_step(sequence: &mut NumberSequence, draw_step: &mut DrawStep, color_count: usize) {
	let fixed_state = &mut draw_step.fixed_state;
	let size = SIZE as i32;
	match sequence.read(22) {
		0 => fixed_state.is_blend = !fixed_state.is_blend,
		1 => {
			let mut blend_factors = [0; 4].map(|_| sequence.pick(&BLEND_FACTOR_LIST[..10]));
			blend_factors[0] = sequence.pick(&BLEND_FACTOR_LIST);
			blend_factors[2] = sequence.pick(&BLEND_FACTOR_LIST);
			fixed_state.blend_factors = blend_factors;
		}
		2 => fixed_state.blend_equations = [0; 2].map(|_| sequence.pick(&BLEND_EQUATION_LIST)),
		3 => fixed_state.blend_color = [0; 4].map(|_| sequence.read_ratio()),
		4 => fixed_state.color_write_mask = [0; 4].map(|_| sequence.read(4) != 0),
		5 => {
			for (index, draw_buffer) in fixed_state.draw_buffer_list.iter_mut().enumerate().take(color_count) {
				*draw_buffer = if sequence.read(4) != 0 { glow::COLOR_ATTACHMENT0 + index as u32 } else { glow::NONE };
			}
		}
		6 => fixed_state.is_cull_face = !fixed_state.is_cull_face,
		7 => {
			fixed_state.cull_face_mode = sequence.pick(&[glow::FRONT, glow::BACK]);
			fixed_state.front_face = sequence.pick(&[glow::CW, glow::CCW]);
		}
		8 => fixed_state.is_depth_test = !fixed_state.is_depth_test,
		9 => {
			fixed_state.depth_function = sequence.pick(&COMPARE_LIST);
			fixed_state.is_depth_written = sequence.read(2) == 0;
		}
		10 => fixed_state.is_stencil_test = !fixed_state.is_stencil_test,
		11 => {
			let (reference, read_mask, write_mask) = (sequence.read(5) as i32, sequence.pick(&[0xFF, 0xFF, 0x03]), sequence.pick(&[0xFF, 0xFF, 0x06, 0]));
			let mut create_face = || GlStencilState { function: (sequence.pick(&COMPARE_LIST), reference, read_mask), operation: [0; 3].map(|_| sequence.pick(&STENCIL_OPERATION_LIST)), write_mask };
			let front = create_face();
			let back = create_face();
			fixed_state.stencil_faces = Some([front, if reference % 2 == 0 { front } else { back }]);
		}
		12 => {
			fixed_state.is_polygon_offset = sequence.read(2) == 0;
			fixed_state.polygon_offset = [sequence.read(5) as f32 - 2.0, sequence.read(9) as f32 - 4.0];
		}
		13 => fixed_state.is_alpha_to_coverage = !fixed_state.is_alpha_to_coverage,
		14 => {
			draw_step.program_index = sequence.read(2);
			draw_step.ratio = sequence.read_ratio();
		}
		15 => draw_step.vertex_input_index = sequence.read(3),
		16 => {
			draw_step.constant_color = [0; 4].map(|_| sequence.read_ratio());
			draw_step.constant_offset = [sequence.read_ratio() * 0.4 - 0.2, sequence.read_ratio() * 0.4 - 0.2, 0.0, 1.0];
		}
		17 => {
			draw_step.plane_texture_index = sequence.pick(&[0, 2]);
			draw_step.sampler_list = [0; 2].map(|_| sequence.pick(&[None, Some(0), Some(1)]));
		}
		18 => draw_step.uniform_buffer = (sequence.read(2), sequence.pick(&[None, Some(0), Some(1), Some(2)])),
		19 => draw_step.viewport = if sequence.read(2) == 0 { [0, 0, size, size] } else { [sequence.read(4) as i32, sequence.read(4) as i32, 8 + sequence.read(9) as i32, 8 + sequence.read(9) as i32] },
		20 => draw_step.scissor = if sequence.read(2) == 0 { None } else { Some([sequence.read(6) as i32, sequence.read(6) as i32, sequence.read(12) as i32, sequence.read(12) as i32]) },
		_ => {
			draw_step.mode = sequence.pick(&[glow::TRIANGLES, glow::TRIANGLES, glow::TRIANGLES, glow::TRIANGLE_STRIP, glow::LINES, glow::POINTS]);
			let is_indexed = sequence.read(2) == 0;
			draw_step.draw_call = DrawCall { is_indexed, first: sequence.read(7) as u32, count: sequence.read(7) as u32, instance_count: sequence.pick(&[0, 1, 1, 2, 3]) };
		}
	}
}

//==============================================================================
/// 마구 고른 파이프라인과 묶음 수백 개를 이어 그리며, 바뀐 것만 건 결과와 매번 다 건 결과와 지금 길의 결과가 같다.
//==============================================================================
#[test]
fn random_sequences_match() {
	let mut comparison = Comparison::new();
	let mut sequence = NumberSequence(20261226);
	let mut draw_step_list = TARGET_KIND_LIST.map(|target_kind| create_draw_step(create_fixed_state(target_kind)));
	for chunk_index in 0..240 {
		let target_kind = sequence.pick(&[TargetKind::Full, TargetKind::Full, TargetKind::Multisample, TargetKind::Opaque]);
		let color_count = target_kind.read_color_formats().len();
		let draw_step = &mut draw_step_list[target_kind as usize];
		let is_fresh = chunk_index < 4 || sequence.read(4) == 0;
		let mut chunk = create_chunk(target_kind, Vec::new());
		if !is_fresh {
			chunk.clear_colors = (0..color_count).map(|_| if sequence.read(4) == 0 { Some([0; 4].map(|_| sequence.read_ratio())) } else { None }).collect();
			chunk.clear_depth = (sequence.read(4) == 0).then(|| sequence.read_ratio());
			chunk.clear_stencil = (sequence.read(4) == 0).then(|| sequence.read(256) as u8);
			chunk.step_list.clear();
		}
		for _ in 0..10 {
			let step = match sequence.read(16) {
				0 => Step::ClearRect {
					rect: [sequence.read(10) as i32, sequence.read(10) as i32, sequence.read(10) as i32, sequence.read(10) as i32],
					colors: (0..color_count).map(|_| if sequence.read(2) == 0 { Some([0; 4].map(|_| sequence.read_ratio())) } else { None }).collect(),
					color_write: [0; 4].map(|_| sequence.read(4) != 0),
					depth: (sequence.read(2) == 0).then(|| sequence.read_ratio()),
					stencil: (sequence.read(2) == 0).then(|| (sequence.read(256) as u8, sequence.pick(&[0xFF, 0x0F, 0x3C]))),
				},
				1 => Step::WriteVertices(sequence.read(VERTEX_COUNT), (0..3).flat_map(|_| (sequence.read_ratio() * 1.8 - 0.9).to_ne_bytes()).chain([0; 4].map(|_: u8| 0)).collect::<Vec<u8>>()),
				2 => {
					let is_rest_discarded = sequence.read(3) == 0;
					let block_bytes = build_block_bytes([sequence.read_ratio() * 0.3, -sequence.read_ratio() * 0.3, 0.0, 0.0], [1.0, sequence.read_ratio(), sequence.read_ratio(), 0.5 + sequence.read_ratio() * 0.5]);
					// 통째로 버리고 쓸 때도 세 블록이 모두 남게 한다. (구간으로 묶은 그리기가 버퍼 밖을 읽지 않게)
					let bytes = if is_rest_discarded { [block_bytes, vec![0; BLOCK_STRIDE - BLOCK_BYTE_COUNT]].concat().repeat(3) } else { block_bytes };
					Step::WriteUniforms(sequence.read(2), sequence.read(3), bytes, is_rest_discarded)
				}
				3 => Step::WriteIndices(sequence.read(2), (0..9).map(|_| sequence.read(VERTEX_COUNT) as u32).collect()),
				4 => Step::WriteTexture(sequence.read(3), sequence.read(4) as u32, (0..16).map(|_| sequence.read(256) as u8).collect()),
				5 => Step::Churn,
				6 => Step::WriteRatio(sequence.read(2), sequence.read_ratio()),
				_ => {
					for _ in 0..1 + sequence.read(4) {
						change_draw_step(&mut sequence, draw_step, color_count);
					}
					Step::Draw(Box::new(draw_step.clone()))
				}
			};
			chunk.step_list.push(step);
		}
		comparison.check(&format!("{} 번째 패스", chunk_index), &chunk);
	}
	assert!(comparison.drawn_count > 1200 && comparison.picture_list.len() > 160, "그리기 {}, 서로 다른 그림 {}", comparison.drawn_count, comparison.picture_list.len());
}

//==============================================================================
/// 정한 색 판만 비우는 패스.
//==============================================================================
fn create_pass(target: RenderTargetHandle, color_actions: (LoadAction, StoreAction), depth_actions: (LoadAction, StoreAction), color: [f32; 4]) -> PassDescriptor<'static> {
	PassDescriptor { label: "시험", target: Some(target), color_actions: [color_actions; MAXIMUM_COLOR_ATTACHMENT_COUNT], clear_colors: [color; MAXIMUM_COLOR_ATTACHMENT_COUNT], depth_actions, stencil_actions: depth_actions, clear_depth: 1.0, clear_stencil: 0 }
}

/// 이어 그리고 남긴다.
const KEEP_ACTIONS: (LoadAction, StoreAction) = (LoadAction::Load, StoreAction::Store);
/// 비우고 남긴다.
const CLEAR_ACTIONS: (LoadAction, StoreAction) = (LoadAction::Clear, StoreAction::Store);

//==============================================================================
/// 비우며 열기는 앞 패스의 가위와 마스크에 걸리지 않고, 정수 판은 정수로 비우고, 닫으면 GL 의 색 버퍼 고르기가 처음 꼴이다.
//==============================================================================
#[test]
fn clears_ignore_previous_masks() {
	let gl = glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트를 짓지 못함");
	let raw = gl.read_opengl("raw");
	let device: &dyn GraphicsDevice = gl.read_opengl_device("시험");
	let stage = Stage::new(device);
	let full_target = stage.get_target(TargetKind::Full);
	let fixed_state = RenderState { topology: Topology::Triangles, blend: None, color_write: [true, false, false, false], color_attachment_mask: 0b010, cull: None, is_front_counter_clockwise: true, depth: Some((CompareFunction::Less, false)), stencil: None, depth_bias: None, is_alpha_to_coverage: false };
	device.begin_pass(&create_pass(full_target, CLEAR_ACTIONS, CLEAR_ACTIONS, [0.0; 4]));
	device.set_pipeline(&PipelineDescriptor { program: stage.program_list[0], vertex_layout: 1, state: fixed_state, target: TargetSignature::EMPTY }).expect("파이프라인");
	device.set_scissor(Some([2, 2, 3, 3]));
	let read_draw_buffer = |index: u32| unsafe { raw.get_parameter_i32(glow::DRAW_BUFFER0 + index) } as u32;
	assert_eq!([0, 1, 2].map(read_draw_buffer), [glow::NONE, glow::COLOR_ATTACHMENT1, glow::NONE], "패스 동안은 고른 색 판만");
	// 네모 비우기가 끝나면 가위와 마스크가 고른 것으로 돌아와 있다.
	device.clear_rect([0, 0, 4, 4], &[Some([1.0; 4])], [true; 4], Some(0.5), Some((3, 0x0F)));
	unsafe {
		let mut scissor = [0i32; 4];
		raw.get_parameter_i32_slice(glow::SCISSOR_BOX, &mut scissor);
		assert!(raw.is_enabled(glow::SCISSOR_TEST) && scissor == [2, 2, 3, 3]);
		assert_eq!(raw.get_parameter_bool_array::<4>(glow::COLOR_WRITEMASK), [true, false, false, false]);
		assert!(!raw.get_parameter_bool(glow::DEPTH_WRITEMASK));
	}
	assert_eq!([0, 1, 2].map(read_draw_buffer), [glow::NONE, glow::COLOR_ATTACHMENT1, glow::NONE]);
	device.end_pass();
	assert_eq!([0, 1, 2].map(read_draw_buffer), [glow::COLOR_ATTACHMENT0, glow::COLOR_ATTACHMENT1, glow::COLOR_ATTACHMENT2], "닫으면 모두");
	device.begin_pass(&create_pass(full_target, CLEAR_ACTIONS, CLEAR_ACTIONS, [0.2, 0.4, 0.6, 1.0]));
	device.end_pass();
	for (name, bytes) in read_target_bytes(raw, &stage, TargetKind::Full) {
		let texel_byte_count = bytes.len() / (SIZE * SIZE) as usize;
		assert!(bytes.chunks(texel_byte_count).all(|texel| texel == &bytes[..texel_byte_count]), "{}: 판 전체가 같은 값이다", name);
	}

	// 정수 판. (색의 값을 정수로 채운다)
	let sampler = SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::ClampToEdge);
	let integer_texture = device.create_texture(&TextureDescriptor::new_target_plane("정수", TextureFormat::Rg16Uint, [4, 4], sampler)).expect("정수 텍스처");
	let integer_target = device.create_render_target(&RenderTargetDescriptor { label: "정수", colors: &[Some(RenderTargetAttachment::new_plane(integer_texture))], depth_stencil: None, resolve_source: None }).expect("정수 판");
	device.begin_pass(&create_pass(integer_target, CLEAR_ACTIONS, KEEP_ACTIONS, [513.0, 7.0, 0.0, 0.0]));
	device.end_pass();
	let mut texel = [0u8; 16];
	let read_channel = |texel: &[u8; 16], channel: usize| u32::from_ne_bytes(std::array::from_fn(|index| texel[channel * 4 + index]));
	unsafe {
		raw.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(integer_target));
		raw.read_pixels(1, 1, 1, 1, glow::RGBA_INTEGER, glow::UNSIGNED_INT, glow::PixelPackData::Slice(Some(&mut texel)));
		assert_eq!([read_channel(&texel, 0), read_channel(&texel, 1)], [513, 7]);
		assert_eq!(raw.get_error(), glow::NO_ERROR);
	}
}

//==============================================================================
/// 지운 이름을 GL 이 새 자원에 다시 줘도 새것을 묶는다. (걸려 있다고 기억한 칸이 지울 때 빈다)
//==============================================================================
#[test]
fn reused_names_are_bound_again() {
	let gl = glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트를 짓지 못함");
	let raw = gl.read_opengl("raw");
	let device: &dyn GraphicsDevice = gl.read_opengl_device("시험");
	let stage = Stage::new(device);
	let sampler = SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::ClampToEdge);
	let texture_descriptor = TextureDescriptor::new_target_plane("다시", TextureFormat::Rgba8Unorm, [4, 4], sampler);
	let mut texture = device.create_texture(&texture_descriptor).expect("텍스처");
	let mut sampler_handle = device.create_sampler(&sampler).expect("샘플러");
	let buffer_descriptor = BufferDescriptor::new_empty("다시", BufferKind::Uniform, BufferUpdate::EveryFrame, 256);
	let mut buffer = device.create_buffer(&buffer_descriptor).expect("버퍼");
	let vertex_input_descriptor = VertexInputDescriptor::default();
	let mut vertex_input = device.create_vertex_input(&vertex_input_descriptor).expect("정점 묶음");
	let mut reused_count_list = [0; 4];
	device.begin_pass(&create_pass(stage.get_target(TargetKind::Opaque), CLEAR_ACTIONS, KEEP_ACTIONS, [0.0; 4]));
	for _ in 0..4 {
		device.set_texture(5, Some(texture), Some(sampler_handle));
		// 활성 유닛을 옮긴다. (새 텍스처는 활성 유닛에 묶이므로, 옮기지 않으면 지운 이름의 기억이 그때 비어 이 시험이 보지 못한다)
		device.set_texture(4, Some(stage.texture_list[0]), None);
		device.set_uniform_buffer(6, buffer, None);
		device.set_vertex_input(Some(vertex_input));
		unsafe {
			raw.active_texture(glow::TEXTURE5);
			assert_eq!((raw.get_parameter_texture(glow::TEXTURE_BINDING_2D), raw.get_parameter_sampler(glow::SAMPLER_BINDING)), (Some(texture), Some(sampler_handle)));
			assert_eq!(raw.get_parameter_indexed_i32(glow::UNIFORM_BUFFER_BINDING, 6) as u32, buffer.0.get());
			assert_eq!(raw.get_parameter_vertex_array(glow::VERTEX_ARRAY_BINDING), Some(vertex_input));
		}
		let old_names = (texture, sampler_handle, buffer, vertex_input);
		device.delete_texture(texture);
		device.delete_sampler(sampler_handle);
		device.delete_buffer(buffer);
		device.delete_vertex_input(vertex_input);
		texture = device.create_texture(&texture_descriptor).expect("텍스처");
		sampler_handle = device.create_sampler(&sampler).expect("샘플러");
		buffer = device.create_buffer(&buffer_descriptor).expect("버퍼");
		vertex_input = device.create_vertex_input(&vertex_input_descriptor).expect("정점 묶음");
		for (reused_count, is_same) in reused_count_list.iter_mut().zip([old_names.0 == texture, old_names.1 == sampler_handle, old_names.2 == buffer, old_names.3 == vertex_input]) {
			*reused_count += is_same as usize;
		}
	}
	// 텍스처를 빼면 네 꼴이 모두 풀린다.
	device.set_texture(5, Some(texture), None);
	device.set_texture(5, None, None);
	unsafe {
		assert_eq!((raw.get_parameter_texture(glow::TEXTURE_BINDING_2D), raw.get_parameter_sampler(glow::SAMPLER_BINDING)), (None, None));
	}
	device.end_pass();
	assert!(reused_count_list.iter().all(|reused_count| *reused_count > 0), "GL 이 이름을 다시 준 적이 없으면 이 시험은 뜻이 없다: {:?}", reused_count_list);
	assert_eq!(unsafe { raw.get_error() }, glow::NO_ERROR);
}

//==============================================================================
/// 정점 묶음을 바꾸면 고정 정점 속성을, 섞기 색을 읽는 파이프라인을 고르면 섞기 색을 다시 건다. (GL 3.3 은 배열로 읽은 자리의 고정 값이 그린 뒤 정해지지 않는다. 이 맥의 GL 은 남겨 두므로 날 GL 로 바꿔 흉내 낸다)
//==============================================================================
#[test]
fn dependent_values_are_sent_again() {
	let gl = glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트를 짓지 못함");
	let raw = gl.read_opengl("raw");
	let device: &dyn GraphicsDevice = gl.read_opengl_device("시험");
	let stage = Stage::new(device);
	let state = RenderState { topology: Topology::Triangles, blend: None, color_write: [true; 4], color_attachment_mask: 1, cull: None, is_front_counter_clockwise: true, depth: None, stencil: None, depth_bias: None, is_alpha_to_coverage: false };
	device.begin_pass(&create_pass(stage.get_target(TargetKind::Opaque), CLEAR_ACTIONS, KEEP_ACTIONS, [0.0; 4]));
	device.set_pipeline(&PipelineDescriptor { program: stage.program_list[0], vertex_layout: 1, state, target: TargetSignature::EMPTY }).expect("파이프라인");
	device.set_viewport([0, 0, SIZE as i32, SIZE as i32]);
	device.set_uniform_buffer(3, stage.uniform_buffer_list[0], None);
	let draw_call = DrawCall { is_indexed: false, first: 0, count: 3, instance_count: 1 };
	let read_attribute = || {
		let mut value = [0f32; 4];
		unsafe {
			raw.get_vertex_attrib_parameter_f32_slice(1, glow::CURRENT_VERTEX_ATTRIB, &mut value);
		}
		value
	};
	let color = [0.25, 0.5, 0.75, 1.0];
	device.set_vertex_input(Some(stage.vertex_input_list[1]));
	device.set_constant_attribute(1, color);
	device.draw(&draw_call);
	device.set_vertex_input(Some(stage.vertex_input_list[0]));
	device.draw(&draw_call);
	unsafe {
		raw.vertex_attrib_4_f32(1, 9.0, 9.0, 9.0, 9.0);
	}
	device.set_vertex_input(Some(stage.vertex_input_list[1]));
	device.draw(&draw_call);
	assert_eq!(read_attribute(), color);
	// 앞단은 패스의 처음 값(0)과 같은 섞기 색을 보내지 않는다. 그래도 섞기 색을 읽는 파이프라인을 고르면 앞서 남은 색이 아니라 0 이다.
	unsafe {
		raw.blend_color(0.5, 0.5, 0.5, 0.5);
	}
	gl.read_opengl_device("시험").forget_explicit_state();
	device.draw(&draw_call);
	let constant_blend = BlendState { color: [BlendFactor::ConstantColor, BlendFactor::One], alpha: [BlendFactor::One, BlendFactor::Zero], operation: [BlendOperation::Add; 2] };
	device.set_pipeline(&PipelineDescriptor { program: stage.program_list[0], vertex_layout: 1, state: RenderState { blend: Some(constant_blend), ..state }, target: TargetSignature::EMPTY }).expect("파이프라인");
	device.draw(&draw_call);
	let mut blend_color = [1.0f32; 4];
	unsafe {
		raw.get_parameter_f32_slice(glow::BLEND_COLOR, &mut blend_color);
	}
	assert_eq!(blend_color, [0.0; 4]);
	device.end_pass();
	assert_eq!(unsafe { raw.get_error() }, glow::NO_ERROR);
}

//==============================================================================
/// 프레임과 패스의 차례를 어기거나, 고르지 않은 것으로 그리면 함수의 이름을 담은 글로 멈춘다. 쓸 수 없는 프로그램은 까닭을 준다.
//==============================================================================
#[test]
fn misuse_ends_with_clear_errors() {
	let gl = glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트를 짓지 못함");
	let raw = gl.read_opengl("raw");
	let device: &dyn GraphicsDevice = gl.read_opengl_device("시험");
	assert_eq!(device.get_name(), "opengl");
	let stage = Stage::new(device);
	let target = stage.get_target(TargetKind::Opaque);
	let read_panic = |callback: &dyn Fn()| {
		let payload = std::panic::catch_unwind(std::panic::AssertUnwindSafe(callback)).expect_err("멈춰야 한다");
		payload.downcast_ref::<String>().cloned().or_else(|| payload.downcast_ref::<&str>().map(|text| text.to_string())).expect("글")
	};
	let draw_call = DrawCall { is_indexed: true, first: 0, count: 3, instance_count: 1 };
	assert_eq!(device.begin_frame([16, 16]), Ok(()));
	assert_eq!(read_panic(&|| device.draw(&draw_call)), "GraphicsDevice::draw: 연 패스가 없습니다. begin_pass 뒤에 부릅니다.");
	assert_eq!(read_panic(&|| device.end_pass()), "GraphicsDevice::end_pass: 연 패스가 없습니다. begin_pass 뒤에 부릅니다.");
	let pass = create_pass(target, CLEAR_ACTIONS, KEEP_ACTIONS, [0.0; 4]);
	device.begin_pass(&pass);
	assert_eq!(read_panic(&|| device.begin_pass(&pass)), "GraphicsDevice::begin_pass: '시험' 앞의 패스가 열려 있습니다. end_pass 로 닫고 부릅니다.");
	assert_eq!(read_panic(&|| device.end_frame().expect("닫기")), "GraphicsDevice::end_frame: 패스가 열려 있습니다. end_pass 로 닫고 부릅니다.");
	let resolve_descriptor = ResolveDescriptor::new_color(stage.get_target(TargetKind::Multisample), None, [16, 16]);
	assert_eq!(read_panic(&|| device.resolve_target(&resolve_descriptor)), "GraphicsDevice::resolve_target: 다른 판의 패스가 열려 있습니다. end_pass 로 닫고 부릅니다.");
	assert_eq!(read_panic(&|| device.draw(&draw_call)), "GraphicsDevice::draw: 이 패스에서 고른 파이프라인이 없습니다. 패스를 열 때마다 set_pipeline 을 부릅니다.");
	let state = RenderState { topology: Topology::Triangles, blend: None, color_write: [true; 4], color_attachment_mask: 1, cull: None, is_front_counter_clockwise: true, depth: None, stencil: None, depth_bias: None, is_alpha_to_coverage: false };
	let choose = |program: ProgramHandle| device.set_pipeline(&PipelineDescriptor { program, vertex_layout: 0, state, target: TargetSignature::EMPTY });
	assert_eq!(choose(stage.program_list[0]), Ok(()));
	let empty_vertex_input = device.create_vertex_input(&VertexInputDescriptor::default()).expect("빈 묶음");
	device.set_vertex_input(Some(empty_vertex_input));
	assert!(read_panic(&|| device.draw(&draw_call)).starts_with("GraphicsDevice::draw: 고른 정점 묶음에 색인 버퍼가 없거나, 장치가 짓지 않은 묶음이라 색인의 폭을 모릅니다."));

	// 맡긴 짓기가 틀렸으면 고를 때 까닭을 주고, 됐으면 끝내고 쓴다.
	let describe = |fragment_source: &'static str| ProgramDescriptor { label: "시험", vertex_source: VERTEX_SOURCE, fragment_source, attribute_locations: &[], uniform_blocks: &[("TestBlock", 3)], is_deferred: true };
	let broken_program = device.create_program(&describe("#version 300 es\nprecision highp float;\nout vec4 outputColor;\nvoid main() {\n\toutputColor = missingValue;\n}\n")).expect("맡기기");
	assert!(choose(broken_program).expect_err("틀린 셰이더").starts_with("셰이더 컴파일 실패: "));
	let deferred_program = device.create_program(&describe(FRAGMENT_SOURCE)).expect("맡기기");
	assert_eq!(choose(deferred_program), Ok(()));
	assert_eq!(unsafe { raw.get_parameter_program(glow::CURRENT_PROGRAM) }, Some(deferred_program));
	// 게임이 GL 로 지은 프로그램. (링크하지 않은 것은 까닭을 준다)
	unsafe {
		let outside_program = raw.create_program().expect("프로그램");
		assert_eq!(choose(outside_program), Err(String::from("셰이더 프로그램 링크 실패: ")));
		assert_eq!(raw.get_parameter_program(glow::CURRENT_PROGRAM), Some(deferred_program), "틀린 것은 쓰지 않는다");
		raw.delete_program(outside_program);
		assert_eq!(choose(outside_program), Err(String::from("GraphicsDevice::set_pipeline: 짓지 못했거나 지운 프로그램입니다.")));
	}
	device.end_pass();
	assert_eq!(device.end_frame(), Ok(()));
	device.prepare_pipeline(&PipelineDescriptor { program: deferred_program, vertex_layout: 0, state, target: TargetSignature::EMPTY });
	device.wait_idle();
	GlContext::set_context_lost(true);
	assert_eq!((device.begin_frame([16, 16]), device.end_frame()), (Err(DeviceError::DeviceLost), Err(DeviceError::DeviceLost)));
	GlContext::set_context_lost(false);
	assert_eq!(unsafe { raw.get_error() }, glow::NO_ERROR);
}

//==============================================================================
/// 버리라고 청한 판만, 패스를 닫을 때 한 번 버린다. (가짜 GL 이 적은 것으로 본다, 청하지 않으면 부르지 않는다)
//==============================================================================
#[test]
fn only_requested_attachments_are_discarded() {
	use crate::core::imagetexturecache::fake_gl;
	let gl = fake_gl::create_context();
	let device = gl.read_opengl_device("시험");
	assert!(device.is_invalidate_framebuffer_supported(), "가짜 GL 은 판 버리기를 받는다");
	let device: &dyn GraphicsDevice = device;
	let discard = (LoadAction::Discard, StoreAction::Discard);
	device.begin_pass(&PassDescriptor { target: None, ..create_pass(RenderTargetHandle::from_index(std::num::NonZeroU32::MIN), KEEP_ACTIONS, KEEP_ACTIONS, [0.0; 4]) });
	device.end_pass();
	assert_eq!(fake_gl::take_invalidated_attachment_list(), []);
	device.begin_pass(&PassDescriptor { target: None, stencil_actions: KEEP_ACTIONS, ..create_pass(RenderTargetHandle::from_index(std::num::NonZeroU32::MIN), discard, discard, [0.0; 4]) });
	device.end_pass();
	assert_eq!(fake_gl::take_invalidated_attachment_list(), [(glow::DRAW_FRAMEBUFFER, vec![glow::COLOR, glow::DEPTH])]);

	// 멀티샘플 판을 풀 때는 버려도 된다고 한 때만, 푼 것만 버린다.
	let [source, target] = [2, 3].map(|index| RenderTargetHandle::from_index(std::num::NonZeroU32::new(index).expect("번호")));
	let descriptor = ResolveDescriptor { color_attachment_mask: 0b101, ..ResolveDescriptor::new_color(source, Some(target), [16, 16]) };
	device.resolve_target(&ResolveDescriptor { is_depth: true, is_stencil: true, ..descriptor });
	assert_eq!(fake_gl::take_invalidated_attachment_list(), []);
	for (is_depth, is_stencil, depth_attachment) in [(false, false, None), (true, false, Some(glow::DEPTH_ATTACHMENT)), (false, true, Some(glow::STENCIL_ATTACHMENT)), (true, true, Some(glow::DEPTH_STENCIL_ATTACHMENT))] {
		device.resolve_target(&ResolveDescriptor { is_depth, is_stencil, is_source_discarded: true, ..descriptor });
		let expected: Vec<u32> = [glow::COLOR_ATTACHMENT0, glow::COLOR_ATTACHMENT2].into_iter().chain(depth_attachment).collect();
		assert_eq!(fake_gl::take_invalidated_attachment_list(), [(glow::READ_FRAMEBUFFER, expected)]);
	}
	// 열린 패스는 닫으면서 풀고, 패스를 열 때 버리라고 한 것은 푼 뒤에 버린다.
	device.begin_pass(&create_pass(source, KEEP_ACTIONS, discard, [0.0; 4]));
	device.resolve_target(&descriptor);
	assert_eq!(fake_gl::take_invalidated_attachment_list(), [(glow::READ_FRAMEBUFFER, vec![glow::DEPTH_ATTACHMENT, glow::STENCIL_ATTACHMENT])]);
	device.begin_pass(&create_pass(source, KEEP_ACTIONS, KEEP_ACTIONS, [0.0; 4]));
	device.end_pass();
}
