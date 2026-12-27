//==============================================================================
//! 앞단과 끼운 장치 자리 시험. (맥, 창 없는 진짜 GL 컨텍스트)
//! - 같은 GlContext 호출 줄을 지금 길(GL 을 바로 부름)과, OpenGL 장치를 끼운 길에서 따로 돌려 견준다. 컨텍스트는 길마다 새로 짓는다.
//!   끼운 길의 상태 기억은 지금 길의 GL 상태와 걸음마다 같아야 한다. (자원을 짓고 쓰면서 GL 이 바꾸는 묶음까지)
//==============================================================================
use crate::core::glcontext::GlContext;
use crate::core::glstatecache;
use crate::core::graphicsdevice::checkdevice::CheckDevice;
use crate::core::graphicsdevice::gldevice::GlDevice;
use crate::core::graphicsdevice::glrenderstate::read_fixed_state;
use crate::core::graphicsdevice::*;
use std::rc::Rc;

//==============================================================================
/// 지금 길의 컨텍스트. (상태 캐시를 건다)
//==============================================================================
pub(super) fn create_direct() -> Rc<GlContext> {
	let gl = glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트를 짓지 못함");
	glstatecache::attach(&gl);
	gl
}

//==============================================================================
/// OpenGL 장치를 끼운 컨텍스트. (검사 장치로 감싸, 앞단이 약속을 어기면 그 자리에서 멈춘다)
//==============================================================================
pub(super) fn create_installed() -> Rc<GlContext> {
	let context = glstatecache::tests::create_surfaceless_opengl().expect("창 없는 GL 컨텍스트를 짓지 못함");
	GlContext::new_installed(Box::new(CheckDevice::new(Box::new(GlDevice::new(context)))), [0, 0])
}

//==============================================================================
/// 되풀이되는 난수. (씨앗이 같으면 같은 줄이다)
//==============================================================================
pub(super) struct NumberSequence(pub(super) u64);

impl NumberSequence {
	//==============================================================================
	/// 0 부터 count 앞까지의 수 하나.
	//==============================================================================
	pub(super) fn read(&mut self, count: usize) -> usize {
		self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
		((self.0 >> 33) as usize) % count
	}

	//==============================================================================
	/// 목록에서 하나 고르기.
	//==============================================================================
	pub(super) fn pick<T: Copy>(&mut self, list: &[T]) -> T {
		list[self.read(list.len())]
	}

	//==============================================================================
	/// 넷에 한 번 None.
	//==============================================================================
	pub(super) fn pick_optional<T: Copy>(&mut self, list: &[T]) -> Option<T> {
		if self.read(4) == 0 { None } else { Some(self.pick(list)) }
	}
}

//==============================================================================
/// 상태를 묶을 자원. (두 길이 같은 차례로 짓는다)
//==============================================================================
struct StateStage {
	/// 2D 둘, 큐브, 배열.
	texture_list: Vec<TextureHandle>,
	sampler_list: Vec<SamplerHandle>,
	/// 정점, 유니폼 둘, 색인.
	buffer_list: Vec<BufferHandle>,
	vertex_input_list: Vec<VertexInputHandle>,
	/// 색 하나와 깊이와 스텐실, 색 셋.
	target_list: Vec<RenderTargetHandle>,
	program_list: Vec<ProgramHandle>,
}

const TEXTURE_SHAPE_LIST: [TextureShape; 4] = [TextureShape::Flat, TextureShape::Flat, TextureShape::Cube, TextureShape::Array(2)];
const BUFFER_KIND_LIST: [BufferKind; 4] = [BufferKind::Vertex, BufferKind::Uniform, BufferKind::Uniform, BufferKind::Index];

//==============================================================================
/// 텍스처 하나. (4 x 4)
//==============================================================================
fn create_texture(gl: &GlContext, shape: TextureShape) -> TextureHandle {
	let sampler = SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::ClampToEdge);
	gl.create_device_texture(&TextureDescriptor { shape, ..TextureDescriptor::new_target_plane("시험", TextureFormat::Rgba8Unorm, [4, 4], sampler) }).expect("텍스처")
}

//==============================================================================
/// 판 하나. (색 판의 수, 깊이와 스텐실이 있는지)
//==============================================================================
fn create_target(gl: &GlContext, color_count: usize, has_depth_stencil: bool) -> RenderTargetHandle {
	let colors: Vec<Option<RenderTargetAttachment>> = (0..color_count).map(|_| Some(RenderTargetAttachment::new_plane(create_texture(gl, TextureShape::Flat)))).collect();
	let depth_stencil = has_depth_stencil.then(|| RenderTargetAttachment::Surface(gl.create_device_surface(&SurfaceDescriptor { label: "시험", format: TextureFormat::Depth24Stencil8, size: [4, 4], sample_count: 1 }).expect("표면")));
	gl.create_device_render_target(&RenderTargetDescriptor { label: "시험", colors: &colors, depth_stencil, resolve_source: None }).expect("판")
}

//==============================================================================
/// 정점 묶음 하나.
//==============================================================================
fn create_vertex_input(gl: &GlContext, vertex_buffer: BufferHandle, index_buffer: BufferHandle) -> VertexInputHandle {
	let mut builder = VertexInputBuilder::new();
	builder.add_buffer(vertex_buffer, 8, false, [(0, VertexFormat::Float2, 0)]);
	builder.set_index(index_buffer, IndexFormat::Uint16);
	gl.create_device_vertex_input(&builder.get_descriptor()).expect("정점 묶음")
}

//==============================================================================
/// 프로그램 하나.
//==============================================================================
fn create_program(gl: &GlContext) -> ProgramHandle {
	let vertex_source = "#version 300 es\nin vec2 vertexPosition;\nvoid main() {\n\tgl_Position = vec4(vertexPosition, 0.0, 1.0);\n}\n";
	let fragment_source = "#version 300 es\nprecision highp float;\nout vec4 outputColor;\nvoid main() {\n\toutputColor = vec4(1.0);\n}\n";
	gl.create_device_program(&ProgramDescriptor { label: "시험", vertex_source, fragment_source, attribute_locations: &[("vertexPosition", 0)], uniform_blocks: &[], is_deferred: false }).expect("프로그램")
}

impl StateStage {
	//==============================================================================
	/// 자원을 앞단 함수로 짓기.
	//==============================================================================
	fn new(gl: &GlContext) -> StateStage {
		let buffer_list: Vec<BufferHandle> = BUFFER_KIND_LIST.iter().map(|kind| gl.create_device_buffer(&BufferDescriptor::new_empty("시험", *kind, BufferUpdate::EveryFrame, 1024)).expect("버퍼")).collect();
		StateStage {
			texture_list: TEXTURE_SHAPE_LIST.iter().map(|shape| create_texture(gl, *shape)).collect(),
			sampler_list: (0..2).map(|_| gl.create_device_sampler(&SamplerDescriptor::new(true, MipmapFilter::None, WrapMode::Repeat)).expect("샘플러")).collect(),
			vertex_input_list: (0..2).map(|_| create_vertex_input(gl, buffer_list[0], buffer_list[3])).collect(),
			buffer_list,
			target_list: vec![create_target(gl, 1, true), create_target(gl, 3, false)],
			program_list: (0..2).map(|_| create_program(gl)).collect(),
		}
	}
}

//==============================================================================
/// 손잡이를 자원의 번호로. (길마다 이름이 달라 번호로 견준다)
//==============================================================================
fn describe_handle<T: PartialEq>(list: &[T], handle: Option<T>) -> String {
	match handle {
		Some(handle) => list.iter().position(|known_handle| *known_handle == handle).map_or(String::from("모르는 것"), |index| index.to_string()),
		None => String::from("없음"),
	}
}

//==============================================================================
/// GlContext 가 답하는 상태 모두. (이름과 값)
//==============================================================================
fn read_answers(gl: &GlContext, stage: &StateStage) -> Vec<(String, String)> {
	let mut answer_list: Vec<(String, String)> = Vec::new();
	let mut add = |name: String, value: String| answer_list.push((name, value));
	unsafe {
		for capability in [glow::BLEND, glow::CULL_FACE, glow::DEPTH_TEST, glow::DITHER, glow::POLYGON_OFFSET_FILL, glow::SAMPLE_ALPHA_TO_COVERAGE, glow::SAMPLE_COVERAGE, glow::SCISSOR_TEST, glow::STENCIL_TEST, glow::RASTERIZER_DISCARD, glow::MULTISAMPLE] {
			add(format!("is_enabled 0x{:X}", capability), gl.is_enabled(capability).to_string());
		}
		for parameter in [glow::BLEND_SRC_RGB, glow::BLEND_DST_RGB, glow::BLEND_SRC_ALPHA, glow::BLEND_DST_ALPHA, glow::BLEND_EQUATION_RGB, glow::BLEND_EQUATION_ALPHA, glow::DEPTH_FUNC, glow::FRONT_FACE, glow::CULL_FACE_MODE, glow::ACTIVE_TEXTURE] {
			add(format!("정수 0x{:X}", parameter), gl.get_parameter_i32(parameter).to_string());
		}
		for parameter in [glow::MAX_TEXTURE_SIZE, glow::MAX_CUBE_MAP_TEXTURE_SIZE, glow::MAX_ARRAY_TEXTURE_LAYERS, glow::MAX_3D_TEXTURE_SIZE, glow::MAX_TEXTURE_IMAGE_UNITS, glow::MAX_VERTEX_TEXTURE_IMAGE_UNITS, glow::MAX_COMBINED_TEXTURE_IMAGE_UNITS, glow::MAX_COLOR_ATTACHMENTS, glow::MAX_DRAW_BUFFERS, glow::MAX_VERTEX_ATTRIBS, glow::MAX_UNIFORM_BLOCK_SIZE, glow::UNIFORM_BUFFER_OFFSET_ALIGNMENT, glow::MAX_SAMPLES, glow::MAX_RENDERBUFFER_SIZE, glow::SAMPLES] {
			add(format!("한도 0x{:X}", parameter), gl.get_parameter_i32(parameter).to_string());
		}
		// 기기가 여덟 비트로 줄여 답하기도 하는 값.
		for parameter in [glow::STENCIL_FUNC, glow::STENCIL_BACK_FUNC, glow::STENCIL_FAIL, glow::STENCIL_BACK_FAIL, glow::STENCIL_PASS_DEPTH_FAIL, glow::STENCIL_BACK_PASS_DEPTH_FAIL, glow::STENCIL_PASS_DEPTH_PASS, glow::STENCIL_BACK_PASS_DEPTH_PASS] {
			add(format!("스텐실 0x{:X}", parameter), gl.get_parameter_i32(parameter).to_string());
		}
		for parameter in [glow::STENCIL_VALUE_MASK, glow::STENCIL_BACK_VALUE_MASK, glow::STENCIL_WRITEMASK, glow::STENCIL_BACK_WRITEMASK, glow::STENCIL_CLEAR_VALUE] {
			add(format!("스텐실 비트 0x{:X}", parameter), (gl.get_parameter_i32(parameter) & 0xFF).to_string());
		}
		// GL 은 기준값을 그리기에 묶인 판의 스텐실 비트로 잘라 답한다.
		if gl.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING) == Some(stage.target_list[0]) {
			for parameter in [glow::STENCIL_REF, glow::STENCIL_BACK_REF] {
				add(format!("스텐실 기준값 0x{:X}", parameter), gl.get_parameter_i32(parameter).clamp(0, 0xFF).to_string());
			}
			// 그리기의 고정 상태. (지금 길은 상태 함수로 하나씩, 끼운 길은 기억에서 바로 읽는다)
			let mut fixed_state = read_fixed_state(gl, &gl.read_device_target_signature(Some(stage.target_list[0])));
			for face in fixed_state.stencil_faces.iter_mut().flatten() {
				let (function, reference, read_mask) = face.function;
				(face.function, face.write_mask) = ((function, reference.clamp(0, 0xFF), read_mask & 0xFF), face.write_mask & 0xFF);
			}
			add(String::from("고정 상태"), format!("{:?}", fixed_state));
		}
		add(String::from("깊이 쓰기"), gl.get_parameter_bool(glow::DEPTH_WRITEMASK).to_string());
		add(String::from("색 쓰기"), format!("{:?}", gl.get_parameter_bool_array::<4>(glow::COLOR_WRITEMASK)));
		for parameter in [glow::VIEWPORT, glow::SCISSOR_BOX] {
			let mut value = [0i32; 4];
			gl.get_parameter_i32_slice(parameter, &mut value);
			add(format!("네모 0x{:X}", parameter), format!("{:?}", value));
		}
		for parameter in [glow::COLOR_CLEAR_VALUE, glow::BLEND_COLOR] {
			let mut value = [0f32; 4];
			gl.get_parameter_f32_slice(parameter, &mut value);
			add(format!("색 0x{:X}", parameter), format!("{:?}", value));
		}
		let mut depth_range = [0f32; 2];
		gl.get_parameter_f32_slice(glow::DEPTH_RANGE, &mut depth_range);
		add(String::from("깊이 범위"), format!("{:?}", depth_range));
		for parameter in [glow::POLYGON_OFFSET_FACTOR, glow::POLYGON_OFFSET_UNITS, glow::DEPTH_CLEAR_VALUE] {
			add(format!("실수 0x{:X}", parameter), gl.get_parameter_f32(parameter).to_string());
		}
		let draw_buffer_list = glstatecache::read_draw_buffers(gl).0;
		// 화면의 이름은 기기마다 달라(BACK, BACK_LEFT) 판에서만 본다.
		if gl.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING).is_some() {
			add(String::from("그릴 색 버퍼"), format!("{:X?}", draw_buffer_list));
		}
		// 묶인 것의 번호. (길마다 달라 묶였는지만 본다)
		for parameter in [glow::CURRENT_PROGRAM, glow::VERTEX_ARRAY_BINDING, glow::DRAW_FRAMEBUFFER_BINDING, glow::READ_FRAMEBUFFER_BINDING, glow::ARRAY_BUFFER_BINDING, glow::UNIFORM_BUFFER_BINDING, glow::TEXTURE_BINDING_2D, glow::TEXTURE_BINDING_CUBE_MAP, glow::TEXTURE_BINDING_2D_ARRAY, glow::TEXTURE_BINDING_3D, glow::SAMPLER_BINDING] {
			add(format!("묶인 번호 0x{:X}", parameter), (gl.get_parameter_i32(parameter) != 0).to_string());
		}
		add(String::from("그리기 판"), describe_handle(&stage.target_list, gl.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING)));
		add(String::from("읽기 판"), describe_handle(&stage.target_list, gl.get_parameter_framebuffer(glow::READ_FRAMEBUFFER_BINDING)));
		add(String::from("프로그램"), describe_handle(&stage.program_list, gl.get_parameter_program(glow::CURRENT_PROGRAM)));
		add(String::from("정점 묶음"), describe_handle(&stage.vertex_input_list, gl.get_parameter_vertex_array(glow::VERTEX_ARRAY_BINDING)));
		for parameter in [glow::TEXTURE_BINDING_2D, glow::TEXTURE_BINDING_CUBE_MAP, glow::TEXTURE_BINDING_2D_ARRAY, glow::TEXTURE_BINDING_3D] {
			add(format!("텍스처 0x{:X}", parameter), describe_handle(&stage.texture_list, gl.get_parameter_texture(parameter)));
		}
		for unit in 0..4 {
			add(format!("샘플러 {}", unit), describe_handle(&stage.sampler_list, glstatecache::read_sampler_binding(gl, unit)));
		}
		for index in 0..4 {
			let binding = glstatecache::read_uniform_block_binding(gl, index).expect("유니폼 블록");
			add(format!("유니폼 블록 {}", index), format!("{} {:?}", describe_handle(&stage.buffer_list, binding.buffer), binding.byte_range));
			add(format!("유니폼 블록 이름 {}", index), (gl.get_parameter_indexed_i32(glow::UNIFORM_BUFFER_BINDING, index) != 0).to_string());
		}
		for location in [0, 1, 7] {
			add(format!("고정 속성 {}", location), format!("{:?}", glstatecache::read_constant_attribute(gl, location)));
		}
	}
	// 유닛 여럿을 한 번에 견준 답은 하나씩 견준 답과 같다. (모르는 유닛은 길마다 달라 두 길을 견주지 않는다)
	let binding_list: Vec<(u32, Option<TextureHandle>)> = (0..12).map(|index| (index % 4, if index < 4 { None } else { Some(stage.texture_list[index as usize / 4 - 1]) })).collect();
	let unbound_mask = glstatecache::read_unbound_texture_mask(gl, &binding_list);
	for (index, (unit, texture)) in binding_list.into_iter().enumerate() {
		assert_eq!(unbound_mask & 1 << index == 0, glstatecache::is_texture_bound(gl, glow::TEXTURE0 + unit, glow::TEXTURE_2D, texture), "유닛 {} 의 텍스처", unit);
	}
	answer_list
}

//==============================================================================
/// 상태 함수 하나를 마구 부르기. (GL 이 받지 않는 인자도 섞는다)
//==============================================================================
unsafe fn change_state(gl: &GlContext, stage: &mut StateStage, sequence: &mut NumberSequence) {
	let factor_list = [glow::ZERO, glow::ONE, glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA, glow::DST_COLOR, glow::ONE_MINUS_DST_ALPHA, glow::CONSTANT_COLOR, 0x1234];
	let compare_list = [glow::ALWAYS, glow::EQUAL, glow::NEVER, glow::LEQUAL, 0x1234];
	let operation_list = [glow::KEEP, glow::ZERO, glow::REPLACE, glow::INCR_WRAP, glow::INVERT, 0x1234];
	let face_list = [glow::FRONT, glow::BACK, glow::FRONT_AND_BACK];
	let coin = |sequence: &mut NumberSequence| sequence.read(2) == 0;
	unsafe {
		match sequence.read(36) {
			0 => gl.bind_framebuffer(sequence.pick(&[glow::FRAMEBUFFER, glow::DRAW_FRAMEBUFFER, glow::READ_FRAMEBUFFER]), sequence.pick_optional(&stage.target_list)),
			1 => gl.viewport(sequence.read(30) as i32 - 10, 3, sequence.read(4000) as i32 - 5, sequence.read(100000) as i32),
			2 => gl.scissor(sequence.read(30) as i32 - 10, 3, sequence.read(300) as i32 - 5, sequence.read(300) as i32),
			3 | 4 => {
				let capability = sequence.pick(&[glow::BLEND, glow::CULL_FACE, glow::DEPTH_TEST, glow::DITHER, glow::POLYGON_OFFSET_FILL, glow::SAMPLE_ALPHA_TO_COVERAGE, glow::SAMPLE_COVERAGE, glow::SCISSOR_TEST, glow::STENCIL_TEST, glow::RASTERIZER_DISCARD]);
				if coin(sequence) {
					gl.enable(capability);
				}
				else {
					gl.disable(capability);
				}
			}
			5 => gl.clear_color(sequence.read(5) as f32 * 0.5 - 0.5, 0.25, sequence.read(3) as f32, 1.0),
			6 => gl.color_mask(coin(sequence), coin(sequence), true, coin(sequence)),
			7 => gl.blend_func(sequence.pick(&factor_list), sequence.pick(&factor_list)),
			8 => gl.blend_func_separate(sequence.pick(&factor_list), sequence.pick(&factor_list), sequence.pick(&factor_list[..4]), sequence.pick(&factor_list[..4])),
			9 => gl.blend_equation(sequence.pick(&[glow::FUNC_ADD, glow::MAX, glow::FUNC_SUBTRACT, 0x1234])),
			10 => gl.blend_equation_separate(sequence.pick(&[glow::FUNC_ADD, glow::MIN, 0x1234]), sequence.pick(&[glow::FUNC_ADD, glow::FUNC_REVERSE_SUBTRACT])),
			11 => gl.blend_color(sequence.read(3) as f32 * 0.5, 0.25, 1.0, 0.5),
			12 => gl.depth_mask(coin(sequence)),
			13 => gl.depth_func(sequence.pick(&compare_list)),
			14 => gl.polygon_offset(sequence.read(3) as f32 - 1.0, sequence.read(3) as f32),
			15 => {
				let (function, reference, read_mask) = (sequence.pick(&compare_list), sequence.read(300) as i32 - 20, sequence.read(256) as u32);
				if coin(sequence) {
					gl.stencil_func(function, reference, read_mask);
				}
				else {
					gl.stencil_func_separate(sequence.pick(&face_list), function, reference, read_mask);
				}
			}
			16 => {
				let list = [sequence.pick(&operation_list), sequence.pick(&operation_list[..5]), sequence.pick(&operation_list[..5])];
				if coin(sequence) {
					gl.stencil_op(list[0], list[1], list[2]);
				}
				else {
					gl.stencil_op_separate(sequence.pick(&face_list), list[0], list[1], list[2]);
				}
			}
			17 => {
				let write_mask = sequence.read(256) as u32;
				if coin(sequence) {
					gl.stencil_mask(write_mask);
				}
				else {
					gl.stencil_mask_separate(sequence.pick(&face_list), write_mask);
				}
			}
			18 => gl.front_face(sequence.pick(&[glow::CW, glow::CCW, 0x1234])),
			19 => gl.cull_face(sequence.pick(&[glow::FRONT, glow::BACK, glow::FRONT_AND_BACK, 0x1234])),
			20 => gl.use_program(sequence.pick_optional(&stage.program_list)),
			21 => gl.bind_vertex_array(sequence.pick_optional(&stage.vertex_input_list)),
			22 => gl.active_texture(glow::TEXTURE0 + sequence.pick(&[0, 1, 2, 3, 100000])),
			23 | 24 => {
				let texture_index = sequence.read(4);
				let target = if sequence.read(6) == 0 { glow::TEXTURE_3D } else { [glow::TEXTURE_2D, glow::TEXTURE_2D, glow::TEXTURE_CUBE_MAP, glow::TEXTURE_2D_ARRAY][texture_index] };
				gl.bind_texture(target, if sequence.read(4) == 0 { None } else { Some(stage.texture_list[texture_index]) });
			}
			25 => gl.bind_sampler(sequence.read(4) as u32, sequence.pick_optional(&stage.sampler_list)),
			26 => {
				let buffer = sequence.pick_optional(&stage.buffer_list[1..3]);
				let index = sequence.read(4) as u32;
				match sequence.read(3) {
					0 => gl.bind_buffer_base(glow::UNIFORM_BUFFER, index, buffer),
					1 => gl.bind_buffer_range(glow::UNIFORM_BUFFER, index, buffer, sequence.pick(&[0, 256, 512, 7]), sequence.pick(&[256, 16, 0])),
					_ => gl.set_device_uniform_buffer(index, stage.buffer_list[1], if coin(sequence) { None } else { Some((256, 128)) }),
				}
			}
			27 => match sequence.read(3) {
				0 => gl.vertex_attrib_4_f32(sequence.pick(&[0, 1, 7, 4000]), 0.5, 1.0, 2.0, 3.0),
				1 => gl.vertex_attrib_2_f32_slice(1, &[4.0, sequence.read(3) as f32]),
				_ => gl.set_device_constant_attribute(7, [sequence.read(3) as f32, 0.0, 1.0, 0.0]),
			},
			28 => {
				const FIRST: u32 = glow::COLOR_ATTACHMENT0;
				const SECOND: u32 = glow::COLOR_ATTACHMENT1;
				const LIST_TABLE: [&[u32]; 6] = [&[glow::NONE], &[FIRST], &[FIRST, SECOND, glow::COLOR_ATTACHMENT2], &[glow::NONE, SECOND], &[SECOND, FIRST], &[FIRST, FIRST]];
				let list = sequence.pick(&LIST_TABLE);
				// 화면이 없는 컨텍스트라 판에서만 고른다.
				if gl.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING).is_some() {
					gl.draw_buffers(list);
				}
			}
			29 => gl.clear_depth_f32(sequence.pick(&[0.0, 0.5, 1.0, 2.0, -1.0])),
			30 => gl.clear_stencil(sequence.read(300) as i32),
			31 => gl.depth_range_f32(sequence.pick(&[0.0, 0.25]), sequence.pick(&[1.0, 0.5, 2.0])),
			// 자원을 쓰면 GL 이 묶는다.
			32 => {
				let texture_index = sequence.read(4);
				if coin(sequence) {
					gl.write_device_texture(stage.texture_list[texture_index], &TextureRegion { level: 0, layer: 1.min(texture_index as u32 / 2), origin: [0, 0], size: [1, 1] }, TextureFormat::Rgba8Unorm, &[1, 2, 3, 4], 4);
				}
				else {
					gl.set_device_texture_sampler(stage.texture_list[texture_index], &SamplerDescriptor::new(coin(sequence), MipmapFilter::None, WrapMode::Repeat));
				}
			}
			33 => gl.write_device_buffer(sequence.pick(&stage.buffer_list), 0, &[0; 16], false),
			34 => {
				let target_index = sequence.read(2);
				match sequence.read(3) {
					0 => assert_eq!(gl.check_device_render_target(stage.target_list[target_index]), Ok(())),
					1 => gl.set_device_index_buffer(stage.vertex_input_list[target_index], Some((stage.buffer_list[3], IndexFormat::Uint16))),
					_ => gl.set_device_render_target_view(stage.target_list[target_index], 0, Some(&TextureView { texture: stage.texture_list[target_index], level: 0, layer: 0 })),
				}
			}
			_ => replace_resource(gl, stage, sequence),
		}
	}
}

//==============================================================================
/// 자원 하나를 지우고 다시 짓기. (묶여 있던 자리가 풀린다)
//==============================================================================
fn replace_resource(gl: &GlContext, stage: &mut StateStage, sequence: &mut NumberSequence) {
	let index = sequence.read(2);
	match sequence.read(6) {
		0 => {
			let texture_index = sequence.read(4);
			gl.delete_device_texture(stage.texture_list[texture_index]);
			stage.texture_list[texture_index] = create_texture(gl, TEXTURE_SHAPE_LIST[texture_index]);
		}
		1 => {
			gl.delete_device_sampler(stage.sampler_list[index]);
			stage.sampler_list[index] = gl.create_device_sampler(&SamplerDescriptor::new(true, MipmapFilter::None, WrapMode::Repeat)).expect("샘플러");
		}
		2 => {
			gl.delete_device_buffer(stage.buffer_list[index + 1]);
			stage.buffer_list[index + 1] = gl.create_device_buffer(&BufferDescriptor::new_empty("시험", BufferKind::Uniform, BufferUpdate::EveryFrame, 1024)).expect("버퍼");
		}
		3 => {
			gl.delete_device_vertex_input(stage.vertex_input_list[index]);
			stage.vertex_input_list[index] = create_vertex_input(gl, stage.buffer_list[0], stage.buffer_list[3]);
		}
		4 => {
			gl.delete_device_render_target(stage.target_list[index]);
			stage.target_list[index] = create_target(gl, 1 + index * 2, index == 0);
		}
		_ => {
			gl.delete_device_program(stage.program_list[index]);
			stage.program_list[index] = create_program(gl);
		}
	}
}

//==============================================================================
/// 끼운 장치의 상태 기억은 같은 호출을 받은 GL 의 상태와 같다. (받지 않는 인자, 지운 자원, 자원을 쓰면서 바뀌는 묶음까지)
//==============================================================================
#[test]
fn installed_memory_answers_like_opengl() {
	const STEP_COUNT: usize = 4000;
	let run = |gl: &GlContext| {
		unsafe {
			// 지금 길의 상태 캐시는 활성 유닛을 알 때부터 텍스처의 꼴을 기억한다.
			gl.active_texture(glow::TEXTURE0);
		}
		let mut stage = StateStage::new(gl);
		let mut sequence = NumberSequence(20261226);
		let mut answer_list = vec![read_answers(gl, &stage)];
		for _ in 0..STEP_COUNT {
			unsafe {
				change_state(gl, &mut stage, &mut sequence);
			}
			answer_list.push(read_answers(gl, &stage));
		}
		answer_list
	};
	let direct = run(&create_direct());
	let installed = run(&create_installed());
	let mut mismatch_list = Vec::new();
	for (step, (direct_answers, installed_answers)) in direct.iter().zip(&installed).enumerate() {
		for ((name, direct_value), (_, installed_value)) in direct_answers.iter().zip(installed_answers) {
			if direct_value != installed_value {
				mismatch_list.push(format!("{} 걸음 {}: 지금 길 {} 끼운 길 {}", step, name, direct_value, installed_value));
			}
		}
	}
	println!("상태 기억: 걸음 {}, 걸음마다 답 {} 개, 어긋남 {}", STEP_COUNT, direct[0].len(), mismatch_list.len());
	assert!(mismatch_list.is_empty(), "{}", mismatch_list[..mismatch_list.len().min(12)].join("\n"));
}

//==============================================================================
/// 멈춘 글. (멈추지 않으면 None)
//==============================================================================
pub(super) fn catch_stop(callback: impl FnOnce()) -> Option<String> {
	let error = std::panic::catch_unwind(std::panic::AssertUnwindSafe(callback)).err()?;
	error.downcast_ref::<String>().cloned().or_else(|| error.downcast_ref::<&str>().map(|text| text.to_string()))
}

//==============================================================================
/// 붙은 색 판이 없는 자리에 그리면 색 쓰기를 끈 파이프라인을 넘긴다. (깊이만 있는 판에 그릴 색 버퍼를 켠 것, 면을 뗀 판. 어기면 검사 장치가 멈춘다)
//==============================================================================
#[test]
fn draws_without_attached_colors_write_no_color() {
	let gl = create_installed();
	let gl: &GlContext = &gl;
	let sampler = SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::ClampToEdge);
	let color = create_texture(gl, TextureShape::Flat);
	let depth = gl.create_device_texture(&TextureDescriptor::new_target_plane("깊이", TextureFormat::Depth24, [4, 4], sampler)).expect("깊이");
	let depth_attachment = Some(RenderTargetAttachment::new_plane(depth));
	let depth_target = gl.create_device_render_target(&RenderTargetDescriptor { label: "깊이만", colors: &[], depth_stencil: depth_attachment, resolve_source: None }).expect("판");
	let detached_target = gl.create_device_render_target(&RenderTargetDescriptor { label: "뗀 판", colors: &[Some(RenderTargetAttachment::new_plane(color))], depth_stencil: depth_attachment, resolve_source: None }).expect("판");
	gl.set_device_render_target_view(detached_target, 0, None);
	let vertex_bytes: Vec<u8> = [0.0f32; 6].iter().flat_map(|value| value.to_ne_bytes()).collect();
	let vertex_buffer = gl.create_device_buffer(&BufferDescriptor::new_filled("정점", BufferKind::Vertex, BufferUpdate::Rarely, &vertex_bytes)).expect("버퍼");
	let mut builder = VertexInputBuilder::new();
	builder.add_buffer(vertex_buffer, 8, false, [(0, VertexFormat::Float2, 0)]);
	let vertex_input = gl.create_device_vertex_input(&builder.get_descriptor()).expect("정점 묶음");
	let program = create_program(gl);
	unsafe {
		gl.use_program(Some(program));
		gl.bind_vertex_array(Some(vertex_input));
		gl.viewport(0, 0, 4, 4);
		gl.enable(glow::DEPTH_TEST);
		gl.enable(glow::BLEND);
		gl.blend_func(glow::ONE, glow::ONE);
		for (target, draw_buffer) in [(depth_target, glow::NONE), (depth_target, glow::COLOR_ATTACHMENT0), (detached_target, glow::COLOR_ATTACHMENT0)] {
			gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target));
			gl.draw_buffers(&[draw_buffer]);
			gl.clear(glow::DEPTH_BUFFER_BIT);
			gl.draw_arrays(glow::TRIANGLES, 0, 3);
		}
	}
	gl.end_device_frame();
}

//==============================================================================
/// OpenGL 에만 있는 함수는 안의 장치가 OpenGL 이라도 함수와 장치의 이름과 대신 쓸 것을 말하며 멈추고, Result 를 주는 것은 같은 글의 Err 다.
//==============================================================================
#[test]
fn opengl_only_functions_name_themselves() {
	let gl = create_installed();
	let gl: &GlContext = &gl;
	assert!(!gl.is_opengl());
	let expect = |name: &str, replacement: &str| format!("GlContext::{} 는 OpenGL 장치에서만 됩니다. 지금 장치는 'opengl' 입니다. {}", name, replacement);
	let texture_text = "텍스처는 Renderer3D::create_texture 와 Image 로 짓습니다.";
	let mesh_text = "정점과 색인은 buffer_data_u8_slice 와 vertex_attrib_pointer_f32, vertex_attrib_pointer_i32 로 올리거나 Renderer3D::create_mesh 로 짓습니다. 속성은 f32 의 1 ~ 4 성분, u16 의 4 성분, 0 ~ 1 로 읽는 u8 의 4 성분을 나눗수 0 과 1 로 받습니다.";
	let target_text = "그리는 판은 RenderTarget 으로 짓습니다.";
	let shader_text = "셰이더는 ShaderProgram 으로 짓고, 유니폼은 f32 와 i32 와 u32 의 1 ~ 4 성분과 3 x 3, 4 x 4 행렬로 씁니다.";
	let timer_text = "GPU 시간은 Graphic::begin_gpu_scope 와 Engine::read_frame_profile 로 잽니다.";
	let query = unsafe { gl.create_query() }.expect("시간 질의는 된다");
	let common_text = "어느 장치에서나 도는 코드는 GlContext::is_opengl 로 갈라 부르지 않습니다.";
	unsafe {
		assert_eq!(gl.create_texture().err(), Some(expect("create_texture", texture_text)));
		assert_eq!(gl.create_framebuffer().err(), Some(expect("create_framebuffer", target_text)));
		assert_eq!(gl.create_renderbuffer().err(), Some(expect("create_renderbuffer", target_text)));
		assert_eq!(gl.create_program().err(), Some(expect("create_program", shader_text)));
		assert_eq!(gl.create_shader(glow::VERTEX_SHADER).err(), Some(expect("create_shader", shader_text)));
		assert_eq!(gl.create_sampler().err(), Some(expect("create_sampler", texture_text)));
		assert_eq!(gl.create_named_buffer().err(), Some(expect("create_named_buffer", mesh_text)));
		let stop_list: Vec<(String, Option<String>)> = vec![
			(expect("tex_image_2d", texture_text), catch_stop(|| gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, 1, 1, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None)))),
			(expect("tex_storage_2d", texture_text), catch_stop(|| gl.tex_storage_2d(glow::TEXTURE_2D, 1, glow::RGBA8, 1, 1))),
			(expect("vertex_attrib_binding", mesh_text), catch_stop(|| gl.vertex_attrib_binding(0, 0))),
			(expect("vertex_attrib_4_u32", "배열을 끈 속성의 고정 값은 vertex_attrib_4_f32 같은 실수 함수로 고릅니다."), catch_stop(|| gl.vertex_attrib_4_u32(0, 0, 0, 0, 0))),
			(expect("framebuffer_texture_2d", target_text), catch_stop(|| gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, None, 0))),
			(expect("uniform_matrix_2_f32_slice", shader_text), catch_stop(|| gl.uniform_matrix_2_f32_slice(None, false, &[0.0; 4]))),
			(expect("version", common_text), catch_stop(|| {
				gl.version();
			})),
			(expect("begin_query(대상 0x8C2F)", timer_text), catch_stop(|| gl.begin_query(glow::ANY_SAMPLES_PASSED, query))),
			(expect("query_counter", timer_text), catch_stop(|| gl.query_counter(query, glow::TIMESTAMP))),
			(expect("enable(기능 0x8F9D)", common_text), catch_stop(|| gl.enable(glow::PRIMITIVE_RESTART))),
			(expect("get_parameter_i32(이름 0x1234)", common_text), catch_stop(|| {
				gl.get_parameter_i32(0x1234);
			})),
		];
		for (expected, stopped) in stop_list {
			assert_eq!(stopped, Some(expected));
		}
		// GL 의 오류는 끼운 장치에 없고, 확장은 이어 주는 것뿐이다. (이름으로 묻고 부르면 된다)
		assert_eq!(gl.supported_extensions().iter().map(String::as_str).collect::<std::collections::BTreeSet<_>>(), ["EXT_disjoint_timer_query_webgl2", "EXT_texture_filter_anisotropic"].into());
		assert!(gl.get_parameter_f32(glow::MAX_TEXTURE_MAX_ANISOTROPY_EXT) >= 2.0);
		assert_eq!(gl.get_error(), glow::NO_ERROR);
		// 켜져 있는 것을 켜고, 꺼져 있는 것을 끄는 것은 된다.
		gl.enable(glow::MULTISAMPLE);
		gl.enable(glow::TEXTURE_CUBE_MAP_SEAMLESS);
		gl.enable(glow::PROGRAM_POINT_SIZE);
		gl.disable(glow::PRIMITIVE_RESTART);
	}
}

//==============================================================================
/// 끼운 장치는 지은 스레드에서만 쓴다. (다른 스레드에서 부르면 멈춘다)
//==============================================================================
#[test]
fn installed_device_stays_on_its_thread() {
	let gl = create_installed();
	let shared_gl: &GlContext = &gl;
	let stopped = std::thread::scope(|scope| scope.spawn(move || catch_stop(|| unsafe { shared_gl.depth_mask(false) })).join().expect("스레드"));
	assert_eq!(stopped.as_deref(), Some("끼운 그래픽 장치는 지은 스레드에서만 씁니다."));
	assert!(unsafe { gl.get_parameter_bool(glow::DEPTH_WRITEMASK) });
}
