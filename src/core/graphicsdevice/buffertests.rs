//==============================================================================
//! 그래픽 장치의 버퍼와 정점 묶음 시험. (맥, 창 없는 진짜 GL 컨텍스트, GlContext 의 앞단 함수로 부른다)
//! - 종류와 잦기마다 지은 바이트, 부분 쓰기, 버리고 쓰기를 GL 에서 되읽어 견주고 쓰임 힌트를 본다.
//! - 정점 묶음은 GL 의 속성 값과 그린 그림으로 본다. (꼴, 걸음, 나눗수, 시작 자리)
//! - 부를 때마다 상태 캐시의 기억을 진짜 GL 과 견준다. (glstatecache 의 검사 모드)
//==============================================================================
use crate::core::glcontext::GlContext;
use crate::core::glstatecache;
use crate::core::graphic::{GlBuffer, GlVertexArray};
use crate::core::graphicsdevice::*;
use crate::core::shaderprogram::ShaderProgram;
use crate::graphics3d::skinnedmodel::SkinnedModel;
use crate::graphics3d::skinnedmodelrenderer::SkinnedModelRenderer;
use glow::HasContext;
use std::rc::Rc;

//==============================================================================
/// 상태 캐시를 걸고 검사 모드를 켠 컨텍스트.
//==============================================================================
fn create_context() -> Rc<GlContext> {
	let gl = glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트를 짓지 못함");
	glstatecache::attach(&gl);
	glstatecache::set_check_enabled(true);
	gl
}

//==============================================================================
/// 상태 캐시의 기억이 진짜 GL 과 같고 GL 오류가 없는지 보기.
//==============================================================================
fn check_state(gl: &GlContext, name: &str) {
	glstatecache::check_before_draw(gl, name);
	assert_eq!(glstatecache::get_check_count().0, 0, "{}: 상태 캐시가 어긋났다", name);
	assert_eq!(unsafe { gl.read_opengl("raw").get_error() }, glow::NO_ERROR, "{}: GL 오류", name);
}

//==============================================================================
/// 자리마다 다른 바이트.
//==============================================================================
fn build_bytes(byte_count: usize, seed: usize) -> Vec<u8> {
	(0..byte_count).map(|index| ((index * 37 + seed * 11) % 251) as u8).collect()
}

//==============================================================================
/// 실수를 바이트로.
//==============================================================================
fn to_bytes(values: &[f32]) -> Vec<u8> {
	values.iter().flat_map(|value| value.to_ne_bytes()).collect()
}

//==============================================================================
/// 묶은 버텍스 어레이의 속성 값 하나 읽기.
//==============================================================================
fn read_attribute(gl: &GlContext, vertex_input: GlVertexArray, location: u32, parameter: u32) -> i32 {
	let mut value = [0.0f32; 4];
	unsafe {
		gl.bind_vertex_array(Some(vertex_input));
		gl.read_opengl("raw").get_vertex_attrib_parameter_f32_slice(location, parameter, &mut value);
	}
	value[0] as i32
}

//==============================================================================
/// 장치가 아는 꼴 번호.
//==============================================================================
fn read_layout_number(gl: &GlContext, vertex_input: GlVertexArray) -> u32 {
	gl.read_opengl_device("시험").read_vertex_layout(vertex_input)
}

//==============================================================================
/// 종류와 잦기마다 지은 바이트, 부분 쓰기, 크기가 다른 버리고 쓰기가 그대로 돌아오고 쓰임 힌트가 남는다.
//==============================================================================
#[test]
fn every_kind_keeps_created_and_written_bytes() {
	let gl = create_context();
	let raw = gl.read_opengl("raw");
	for (kind, target) in [(BufferKind::Vertex, glow::ARRAY_BUFFER), (BufferKind::Index, glow::ELEMENT_ARRAY_BUFFER), (BufferKind::Uniform, glow::UNIFORM_BUFFER)] {
		for (update, usage) in [(BufferUpdate::Rarely, glow::STATIC_DRAW), (BufferUpdate::Sometimes, glow::DYNAMIC_DRAW), (BufferUpdate::EveryFrame, glow::DYNAMIC_DRAW), (BufferUpdate::Cycled, glow::STATIC_DRAW)] {
			let name = format!("{:?} {:?}", kind, update);
			let check_usage = |buffer: GlBuffer| unsafe {
				raw.bind_vertex_array(None);
				raw.bind_buffer(target, Some(buffer));
				assert_eq!(raw.get_buffer_parameter_i32(target, glow::BUFFER_USAGE) as u32, usage, "{} 쓰임 힌트", name);
				raw.bind_buffer(target, None);
				glstatecache::reset(&gl);
			};
			let mut expected = build_bytes(64, 1);
			let buffer = gl.create_device_buffer(&BufferDescriptor::new_filled("시험", kind, update, &expected)).expect("버퍼");
			check_state(&gl, &name);
			assert_eq!(gl.read_device_buffer(buffer), expected, "{} 지은 바이트", name);
			check_usage(buffer);

			let patch = build_bytes(12, 5);
			gl.write_device_buffer(buffer, 20, &patch, false);
			check_state(&gl, &name);
			expected[20..32].copy_from_slice(&patch);
			assert_eq!(gl.read_device_buffer(buffer), expected, "{} 부분 쓰기", name);

			for byte_count in [96, 16] {
				expected = build_bytes(byte_count, byte_count);
				gl.write_device_buffer(buffer, 0, &expected, true);
				check_state(&gl, &name);
				assert_eq!(gl.read_device_buffer(buffer), expected, "{} 버리고 쓰기 {} 바이트", name, byte_count);
				check_usage(buffer);
			}
			gl.delete_device_buffer(buffer);
			check_state(&gl, &name);

			// 비운 버퍼는 크기만 갖고, 크기가 0 이면 첫 쓰기가 저장소를 잡는다.
			let empty_buffer = gl.create_device_buffer(&BufferDescriptor::new_empty("시험", kind, update, 48)).expect("버퍼");
			assert_eq!(gl.read_device_buffer(empty_buffer).len(), 48, "{} 비운 버퍼", name);
			let unsized_buffer = gl.create_device_buffer(&BufferDescriptor::new_empty("시험", kind, update, 0)).expect("버퍼");
			assert!(gl.read_device_buffer(unsized_buffer).is_empty(), "{} 크기 없는 버퍼", name);
			gl.write_device_buffer(unsized_buffer, 0, &patch, true);
			assert_eq!(gl.read_device_buffer(unsized_buffer), patch, "{} 첫 쓰기", name);
			check_usage(unsized_buffer);
			gl.delete_device_buffer(empty_buffer);
			gl.delete_device_buffer(unsized_buffer);
			check_state(&gl, &name);
		}
	}
	glstatecache::set_check_enabled(false);
}

//==============================================================================
/// 색인 버퍼를 짓고 쓰고 읽어도 묶여 있던 버텍스 어레이와 기본 버텍스 어레이의 색인 버퍼는 그대로다. (색인 묶음은 버텍스 어레이에 드는 상태다)
//==============================================================================
#[test]
fn index_buffer_work_keeps_bound_vertex_array() {
	let gl = create_context();
	let raw = gl.read_opengl("raw");
	let index_bytes = build_bytes(24, 0);
	let first_index = gl.create_device_buffer(&BufferDescriptor::new_filled("시험", BufferKind::Index, BufferUpdate::Rarely, &index_bytes)).expect("색인");
	let mut builder = VertexInputBuilder::new();
	builder.set_index(first_index, IndexFormat::Uint16);
	let vertex_input = gl.create_device_vertex_input(&builder.get_descriptor()).expect("묶음");
	check_state(&gl, "짓기");
	let read_index_buffer = || unsafe {
		gl.set_device_vertex_input(Some(vertex_input));
		raw.get_parameter_buffer(glow::ELEMENT_ARRAY_BUFFER_BINDING)
	};
	assert_eq!(read_index_buffer(), Some(first_index));
	// 게임이 버텍스 어레이 없이 묶어 둔 색인. (WebGL 은 기본 버텍스 어레이로도 그린다)
	let game_index = unsafe { gl.create_buffer() }.expect("게임의 색인");
	unsafe {
		gl.bind_vertex_array(None);
		gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(game_index));
	}
	let second_index = gl.create_device_buffer(&BufferDescriptor::new_filled("시험", BufferKind::Index, BufferUpdate::Rarely, &index_bytes)).expect("색인");
	check_state(&gl, "둘째 색인 짓기");
	assert_eq!(read_index_buffer(), Some(first_index), "짓기");
	gl.write_device_buffer(second_index, 4, &[1, 2, 3, 4], false);
	check_state(&gl, "둘째 색인 쓰기");
	assert_eq!(read_index_buffer(), Some(first_index), "쓰기");
	assert_eq!(gl.read_device_buffer(second_index)[4..8], [1, 2, 3, 4]);
	check_state(&gl, "둘째 색인 읽기");
	assert_eq!(read_index_buffer(), Some(first_index), "읽기");
	unsafe {
		gl.bind_vertex_array(None);
		assert_eq!(raw.get_parameter_buffer(glow::ELEMENT_ARRAY_BUFFER_BINDING), Some(game_index), "기본 버텍스 어레이");
	}

	let layout_number = read_layout_number(&gl, vertex_input);
	gl.set_device_index_buffer(vertex_input, Some((second_index, IndexFormat::Uint32)));
	check_state(&gl, "색인 바꾸기");
	assert_eq!(read_index_buffer(), Some(second_index), "바꾸기");
	gl.set_device_index_buffer(vertex_input, None);
	assert_eq!(read_index_buffer(), None, "빼기");
	assert_eq!(read_layout_number(&gl, vertex_input), layout_number, "색인 버퍼는 꼴에 들지 않는다");
	gl.delete_device_vertex_input(vertex_input);
	check_state(&gl, "지우기");
	glstatecache::set_check_enabled(false);
}

//==============================================================================
/// 정점 묶음의 속성이 서술자대로 GL 에 걸리고, 속성을 더하면 새것까지 걸린다. (꼴, 걸음, 나눗수, 읽는 버퍼)
//==============================================================================
#[test]
fn vertex_input_sets_every_format_and_divisor() {
	let gl = create_context();
	let format_list = [
		(VertexFormat::Float1, 1, glow::FLOAT, 0, 0),
		(VertexFormat::Float2, 2, glow::FLOAT, 0, 0),
		(VertexFormat::Float3, 3, glow::FLOAT, 0, 0),
		(VertexFormat::Float4, 4, glow::FLOAT, 0, 0),
		(VertexFormat::Uint16x4, 4, glow::UNSIGNED_SHORT, 0, 1),
		(VertexFormat::Uscaled16x4, 4, glow::UNSIGNED_SHORT, 0, 0),
		(VertexFormat::Unorm8x4, 4, glow::UNSIGNED_BYTE, 1, 0),
	];
	let bytes = build_bytes(256, 0);
	let vertex_buffer = gl.create_device_buffer(&BufferDescriptor::new_filled("시험", BufferKind::Vertex, BufferUpdate::Rarely, &bytes)).expect("버퍼");
	let instance_buffer = gl.create_device_buffer(&BufferDescriptor::new_filled("시험", BufferKind::Vertex, BufferUpdate::Sometimes, &bytes)).expect("버퍼");
	let mut builder = VertexInputBuilder::new();
	builder.add_buffer(vertex_buffer, 64, false, format_list.iter().enumerate().map(|(index, (format, ..))| (index as u32, *format, index * 4)));
	builder.add_buffer(instance_buffer, 32, true, [(9, VertexFormat::Float4, 0), (10, VertexFormat::Float4, 16)]);
	builder.add_buffer(instance_buffer, 32, true, []);
	assert_eq!(builder.get_descriptor().layouts.len(), 2, "속성이 없는 버퍼는 칸을 만들지 않는다");
	let vertex_input = gl.create_device_vertex_input(&builder.get_descriptor()).expect("묶음");
	check_state(&gl, "짓기");
	let read = |location: u32, parameter: u32| read_attribute(&gl, vertex_input, location, parameter);
	for (index, (format, component_count, component_type, is_normalized, is_integer)) in format_list.into_iter().enumerate() {
		let location = index as u32;
		let expected = [1, component_count, component_type as i32, is_normalized, is_integer, 64, 0, vertex_buffer.0.get() as i32];
		let parameters = [glow::VERTEX_ATTRIB_ARRAY_ENABLED, glow::VERTEX_ATTRIB_ARRAY_SIZE, glow::VERTEX_ATTRIB_ARRAY_TYPE, glow::VERTEX_ATTRIB_ARRAY_NORMALIZED, glow::VERTEX_ATTRIB_ARRAY_INTEGER, glow::VERTEX_ATTRIB_ARRAY_STRIDE, glow::VERTEX_ATTRIB_ARRAY_DIVISOR, glow::VERTEX_ATTRIB_ARRAY_BUFFER_BINDING];
		assert_eq!(parameters.map(|parameter| read(location, parameter)), expected, "{:?}", format);
	}
	for location in [9, 10] {
		assert_eq!(read(location, glow::VERTEX_ATTRIB_ARRAY_DIVISOR), 1);
		assert_eq!(read(location, glow::VERTEX_ATTRIB_ARRAY_STRIDE), 32);
		assert_eq!(read(location, glow::VERTEX_ATTRIB_ARRAY_BUFFER_BINDING), instance_buffer.0.get() as i32);
	}
	assert_eq!(read(12, glow::VERTEX_ATTRIB_ARRAY_ENABLED), 0);

	// 더하기: 새 자리와, 인스턴스마다 읽던 자리를 정점마다로.
	let mut added = VertexInputBuilder::new();
	added.add_buffer(vertex_buffer, 12, false, [(12, VertexFormat::Float3, 0), (10, VertexFormat::Float2, 0)]);
	gl.add_device_vertex_attributes(vertex_input, &added.get_descriptor());
	check_state(&gl, "더하기");
	assert_eq!([read(12, glow::VERTEX_ATTRIB_ARRAY_ENABLED), read(12, glow::VERTEX_ATTRIB_ARRAY_STRIDE), read(10, glow::VERTEX_ATTRIB_ARRAY_SIZE), read(10, glow::VERTEX_ATTRIB_ARRAY_DIVISOR)], [1, 12, 2, 0]);
	assert_eq!([read(9, glow::VERTEX_ATTRIB_ARRAY_DIVISOR), read(9, glow::VERTEX_ATTRIB_ARRAY_BUFFER_BINDING)], [1, instance_buffer.0.get() as i32], "있던 속성은 그대로");

	// 꺼진 속성의 고정 값.
	gl.set_device_constant_attribute(13, [0.25, 0.5, 0.75, 1.0]);
	let mut constant = [0.0f32; 4];
	unsafe {
		gl.read_opengl("raw").get_vertex_attrib_parameter_f32_slice(13, glow::CURRENT_VERTEX_ATTRIB, &mut constant);
	}
	assert_eq!(constant, [0.25, 0.5, 0.75, 1.0]);
	check_state(&gl, "고정 값");
	glstatecache::set_check_enabled(false);
}

//==============================================================================
/// 꼴이 같으면 버퍼와 색인과 속성을 적은 차례가 달라도 같은 번호이고, 걸음, 꼴, 나눗수가 다르면 다른 번호다. 지우면 잊고, 컨텍스트를 잃어도 같은 꼴은 같은 번호다.
//==============================================================================
#[test]
fn layout_numbers_follow_layouts() {
	let gl = create_context();
	let bytes = build_bytes(128, 0);
	let create_buffer = |kind: BufferKind| gl.create_device_buffer(&BufferDescriptor::new_filled("시험", kind, BufferUpdate::Rarely, &bytes)).expect("버퍼");
	let (first_buffer, second_buffer, index_buffer) = (create_buffer(BufferKind::Vertex), create_buffer(BufferKind::Vertex), create_buffer(BufferKind::Index));
	let create = |buffer: GlBuffer, stride: usize, is_per_instance: bool, attribute_list: &[(u32, VertexFormat, usize)], index_buffer: Option<GlBuffer>| {
		let mut builder = VertexInputBuilder::new();
		builder.add_buffer(buffer, stride, is_per_instance, attribute_list.iter().copied());
		if let Some(index_buffer) = index_buffer {
			builder.set_index(index_buffer, IndexFormat::Uint16);
		}
		gl.create_device_vertex_input(&builder.get_descriptor()).expect("묶음")
	};
	let attribute_list = [(0, VertexFormat::Float2, 0), (1, VertexFormat::Float2, 8)];
	let vertex_input = create(first_buffer, 16, false, &attribute_list, None);
	let number = read_layout_number(&gl, vertex_input);
	assert!(number > 0);
	assert_eq!(read_layout_number(&gl, create(second_buffer, 16, false, &attribute_list, Some(index_buffer))), number, "버퍼와 색인");
	assert_eq!(read_layout_number(&gl, create(first_buffer, 16, false, &[attribute_list[1], attribute_list[0]], None)), number, "적은 차례");
	let different_list = [
		create(first_buffer, 32, false, &attribute_list, None),
		create(first_buffer, 16, true, &attribute_list, None),
		create(first_buffer, 16, false, &[(0, VertexFormat::Float2, 0), (1, VertexFormat::Float1, 8)], None),
		create(first_buffer, 16, false, &[(0, VertexFormat::Float2, 0), (2, VertexFormat::Float2, 8)], None),
		create(first_buffer, 16, false, &[(0, VertexFormat::Float2, 0), (1, VertexFormat::Float2, 4)], None),
		create(first_buffer, 16, false, &attribute_list[..1], None),
		gl.create_device_vertex_input(&VertexInputDescriptor::default()).expect("빈 묶음"),
	];
	let mut number_list: Vec<u32> = different_list.iter().map(|vertex_input| read_layout_number(&gl, *vertex_input)).collect();
	number_list.push(number);
	number_list.sort();
	number_list.dedup();
	assert_eq!(number_list.len(), different_list.len() + 1, "꼴이 다르면 번호가 다르다");

	// 하나씩 더해 지은 묶음과 한 번에 지은 묶음이 같은 번호다.
	let mut whole = VertexInputBuilder::new();
	whole.add_buffer(first_buffer, 16, false, attribute_list);
	whole.add_buffer(second_buffer, 12, false, [(5, VertexFormat::Float3, 0)]);
	let whole_input = gl.create_device_vertex_input(&whole.get_descriptor()).expect("묶음");
	let mut added = VertexInputBuilder::new();
	added.add_buffer(second_buffer, 12, false, [(5, VertexFormat::Float3, 0)]);
	gl.add_device_vertex_attributes(vertex_input, &added.get_descriptor());
	assert_eq!(read_layout_number(&gl, vertex_input), read_layout_number(&gl, whole_input), "더한 묶음");
	assert_ne!(read_layout_number(&gl, vertex_input), number);

	let game_vertex_array = unsafe { gl.create_vertex_array() }.expect("게임의 버텍스 어레이");
	assert_eq!(read_layout_number(&gl, game_vertex_array), 0, "장치가 모르는 묶음");
	gl.delete_device_vertex_input(whole_input);
	assert_eq!(read_layout_number(&gl, whole_input), 0, "지운 묶음");
	check_state(&gl, "꼴 번호");

	GlContext::set_context_lost(true);
	assert_eq!(read_layout_number(&gl, vertex_input), 0, "잃은 뒤에는 묶음을 잊는다");
	GlContext::set_context_lost(false);
	assert_eq!(read_layout_number(&gl, create(second_buffer, 16, false, &attribute_list, None)), number, "꼴의 번호는 남는다");
	glstatecache::set_check_enabled(false);
}

//==============================================================================
/// 앞뒤가 맞지 않는 서술자는 까닭을 담은 오류로 끝난다.
//==============================================================================
#[test]
fn broken_descriptors_end_with_clear_errors() {
	let gl = create_context();
	let error = gl.create_device_buffer(&BufferDescriptor { byte_count: 8, ..BufferDescriptor::new_filled("시험", BufferKind::Vertex, BufferUpdate::Rarely, &[0; 4]) }).expect_err("크기");
	assert_eq!(error, "GraphicsDevice::create_buffer: '시험' 의 크기는 8 바이트인데 처음 바이트는 4 바이트입니다.");
	let buffer = gl.create_device_buffer(&BufferDescriptor::new_empty("시험", BufferKind::Vertex, BufferUpdate::Rarely, 4)).expect("버퍼");
	let attribute = VertexAttribute { location: 3, buffer_slot: 0, format: VertexFormat::Float1, offset: 0 };
	let layouts = [VertexBufferLayout { stride: 4, is_per_instance: false }];
	let create = |attributes: &[VertexAttribute], buffers: &[(GlBuffer, usize)]| gl.create_device_vertex_input(&VertexInputDescriptor { attributes, layouts: &layouts, buffers, index: None }).expect_err("서술자");
	assert_eq!(create(&[attribute], &[]), "GraphicsDevice::create_vertex_input: 칸은 1 개인데 버퍼는 0 개입니다.");
	assert_eq!(create(&[VertexAttribute { buffer_slot: 1, ..attribute }], &[(buffer, 0)]), "GraphicsDevice::create_vertex_input: 속성 자리 3 의 칸 1 이 없습니다. (칸 1 개)");
	assert_eq!(create(&[attribute, attribute], &[(buffer, 0)]), "GraphicsDevice::create_vertex_input: 속성 자리 3 이 두 번 나옵니다.");
	let panic_payload = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| gl.write_device_buffer(buffer, 4, &[0; 4], true))).expect_err("버리고 쓰는 자리");
	assert_eq!(panic_payload.downcast_ref::<String>().map(String::as_str), Some("GraphicsDevice::write_buffer: 나머지를 버리는 쓰기는 버퍼의 처음부터 합니다. (받은 자리 4 바이트)"));
	check_state(&gl, "오류");
	glstatecache::set_check_enabled(false);
}

//==============================================================================
/// GPU 메모리 셈이 지은 크기, 버리고 쓴 크기, 지운 것을 따라간다. (부분 쓰기는 크기를 바꾸지 않는다)
//==============================================================================
#[test]
fn memory_tracker_counts_device_buffers() {
	let gl = create_context();
	crate::core::gpumemorytracker::enable();
	let read_bytes = || crate::core::gpumemorytracker::read_usage(0).total_bytes;
	let base_bytes = read_bytes();
	let buffer = gl.create_device_buffer(&BufferDescriptor::new_empty("셈", BufferKind::Vertex, BufferUpdate::EveryFrame, 128)).expect("버퍼");
	let index_buffer = gl.create_device_buffer(&BufferDescriptor::new_filled("셈", BufferKind::Index, BufferUpdate::Rarely, &[0; 12])).expect("색인");
	assert_eq!(read_bytes() - base_bytes, 128 + 12);
	gl.write_device_buffer(buffer, 0, &[0; 300], true);
	assert_eq!(read_bytes() - base_bytes, 300 + 12);
	gl.write_device_buffer(buffer, 100, &[0; 50], false);
	assert_eq!(read_bytes() - base_bytes, 300 + 12);
	gl.delete_device_buffer(buffer);
	gl.delete_device_buffer(index_buffer);
	assert_eq!(read_bytes(), base_bytes);
	check_state(&gl, "셈");
	glstatecache::set_check_enabled(false);
}

//==============================================================================
/// 인스턴스마다 하나씩 읽고, 칸의 시작 자리를 옮기면 그 자리의 인스턴스부터 읽는다. (묶음을 새로 짓지 않고, 꼴 번호는 그대로다. 그린 화소로 본다)
//==============================================================================
#[test]
fn moved_start_reads_from_that_instance() {
	const COLUMN_COUNT: usize = 4;
	let gl = create_context();
	let program = ShaderProgram::new(&gl, "#version 300 es
layout(location = 0) in vec2 vertexPosition;
layout(location = 1) in vec4 instanceColor;
out vec4 fragmentInstanceColor;
void main() {
	fragmentInstanceColor = instanceColor;
	gl_Position = vec4((vertexPosition.x + float(gl_InstanceID)) * 0.5 - 1.0, vertexPosition.y * 2.0 - 1.0, 0.0, 1.0);
}", "#version 300 es
precision highp float;
in vec4 fragmentInstanceColor;
out vec4 outputColor;
void main() {
	outputColor = fragmentInstanceColor;
}").expect("셰이더");
	let framebuffer = unsafe {
		let color_texture = gl.create_texture().unwrap();
		gl.bind_texture(glow::TEXTURE_2D, Some(color_texture));
		gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, COLUMN_COUNT as i32, 1, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
		let framebuffer = gl.create_framebuffer().unwrap();
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(color_texture), 0);
		framebuffer
	};
	let corner_bytes = to_bytes(&[0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0]);
	let corner_buffer = gl.create_device_buffer(&BufferDescriptor::new_filled("시험", BufferKind::Vertex, BufferUpdate::Rarely, &corner_bytes)).expect("귀퉁이");
	// 인스턴스 열둘의 빨강이 0, 20, 40 ... 이다.
	let instance_values: Vec<f32> = (0..12).flat_map(|index| [index as f32 * 20.0 / 255.0, 0.0, 0.0, 1.0]).collect();
	let instance_buffer = gl.create_device_buffer(&BufferDescriptor::new_filled("시험", BufferKind::Vertex, BufferUpdate::EveryFrame, &to_bytes(&instance_values))).expect("인스턴스");
	let mut builder = VertexInputBuilder::new();
	builder.add_buffer(corner_buffer, 8, false, [(0, VertexFormat::Float2, 0)]);
	builder.add_buffer(instance_buffer, 16, true, [(1, VertexFormat::Float4, 0)]);
	let vertex_input = gl.create_device_vertex_input(&builder.get_descriptor()).expect("묶음");
	let layout_number = read_layout_number(&gl, vertex_input);
	let draw = || -> Vec<u8> {
		let mut pixels = [0u8; COLUMN_COUNT * 4];
		program.use_program(&gl);
		gl.set_device_vertex_input(Some(vertex_input));
		unsafe {
			gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
			gl.viewport(0, 0, COLUMN_COUNT as i32, 1);
			glstatecache::draw_arrays_instanced(&gl, glow::TRIANGLE_STRIP, 0, 4, COLUMN_COUNT as i32);
			gl.read_pixels(0, 0, COLUMN_COUNT as i32, 1, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
		}
		check_state(&gl, "그리기");
		pixels.chunks(4).map(|pixel| pixel[0]).collect()
	};
	assert_eq!(draw(), [0, 20, 40, 60]);
	for first_instance in [5usize, 8, 0] {
		// 앞단에는 아직 부르는 자리가 없어 장치를 바로 부르고, 바뀐 묶음은 앞단처럼 상태 캐시에 알린다.
		gl.read_opengl_device("시험").set_vertex_buffer(vertex_input, 1, instance_buffer, first_instance * 16);
		glstatecache::note_vertex_array_edited(&gl, Some(vertex_input));
		assert_eq!(draw(), (0..COLUMN_COUNT).map(|column| ((first_instance + column) * 20) as u8).collect::<Vec<u8>>(), "{} 번째부터", first_instance);
		assert_eq!(read_layout_number(&gl, vertex_input), layout_number);
		assert_eq!(read_attribute(&gl, vertex_input, 1, glow::VERTEX_ATTRIB_ARRAY_DIVISOR), 1, "나눗수는 그대로");
	}

	// 버퍼를 통째로 버리고 써도 묶음은 새 내용을 읽는다.
	gl.write_device_buffer(instance_buffer, 0, &to_bytes(&[1.0f32, 0.0, 0.0, 1.0].repeat(COLUMN_COUNT)), true);
	assert_eq!(draw(), [255; COLUMN_COUNT]);
	glstatecache::set_check_enabled(false);
}

//==============================================================================
/// 엔진의 쓰기와 게임의 GL 묶기를 마구 섞어도 바이트가 제 버퍼에 가고 상태 캐시가 어긋나지 않는다. (묶인 버퍼에 쓸 때 다시 묶지 않으므로 기억이 틀리면 남의 버퍼에 쓴다)
//==============================================================================
#[test]
fn writes_reach_their_buffer_among_game_bindings() {
	let gl = create_context();
	const BYTE_COUNT: usize = 1024;
	let mut buffer_list: Vec<(GlBuffer, BufferKind, Vec<u8>)> = (0..6).map(|index| {
		let kind = if index % 2 == 0 { BufferKind::Vertex } else { BufferKind::Uniform };
		let bytes = build_bytes(BYTE_COUNT, index);
		(gl.create_device_buffer(&BufferDescriptor::new_filled("시험", kind, BufferUpdate::EveryFrame, &bytes)).expect("버퍼"), kind, bytes)
	}).collect();
	let game_buffer = unsafe { gl.create_buffer() }.expect("게임의 버퍼");
	let game_bytes = vec![7u8; BYTE_COUNT];
	unsafe {
		gl.bind_buffer(glow::ARRAY_BUFFER, Some(game_buffer));
		gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &game_bytes, glow::STATIC_DRAW);
	}
	let mut state = 20261226u64;
	let mut read_random = |count: usize| {
		state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
		(state >> 33) as usize % count
	};
	for step in 0..600 {
		let index = read_random(buffer_list.len());
		let (buffer, kind, bytes) = &mut buffer_list[index];
		let target = if *kind == BufferKind::Vertex { glow::ARRAY_BUFFER } else { glow::UNIFORM_BUFFER };
		match read_random(9) {
			0..=2 => {
				let byte_offset = read_random(BYTE_COUNT - 16);
				let patch = build_bytes(16, step);
				gl.write_device_buffer(*buffer, byte_offset, &patch, false);
				bytes[byte_offset..byte_offset + 16].copy_from_slice(&patch);
			}
			3 => {
				*bytes = build_bytes(BYTE_COUNT, step);
				gl.write_device_buffer(*buffer, 0, bytes, true);
			}
			4 => unsafe { gl.bind_buffer(target, if read_random(3) == 0 { None } else { Some(game_buffer) }) },
			5 => unsafe { gl.bind_buffer_base(glow::UNIFORM_BUFFER, read_random(3) as u32, Some(game_buffer)) },
			6 => unsafe { gl.bind_buffer_range(glow::UNIFORM_BUFFER, read_random(3) as u32, Some(game_buffer), 0, 256) },
			7 if *kind == BufferKind::Uniform => {
				let byte_range = if read_random(2) == 0 { None } else { Some((256 * read_random(3), 256)) };
				gl.set_device_uniform_buffer(read_random(3) as u32, *buffer, byte_range);
			}
			_ => unsafe { gl.bind_buffer(target, Some(*buffer)) },
		}
		check_state(&gl, &format!("{} 걸음", step));
	}
	for (index, (buffer, _, bytes)) in buffer_list.iter().enumerate() {
		assert!(gl.read_device_buffer(*buffer) == *bytes, "{} 번 버퍼", index);
	}
	assert!(gl.read_device_buffer(game_buffer) == game_bytes, "게임의 버퍼에는 쓰지 않는다");
	for (buffer, _, _) in buffer_list {
		gl.delete_device_buffer(buffer);
		check_state(&gl, "지우기");
	}
	glstatecache::set_check_enabled(false);
}

//==============================================================================
/// 스킨 모형의 선 그리기는 버텍스 어레이의 색인 버퍼를 선의 것으로 바꿔 그리고 되돌린다. (두 번 그려도 같은 화소)
//==============================================================================
#[test]
fn wireframe_swaps_and_restores_index_buffer() {
	const SIZE: i32 = 64;
	let gl = create_context();
	let raw = gl.read_opengl("raw");
	let renderer = SkinnedModelRenderer::new(&gl, None, None).expect("렌더러");
	let model_bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/assets/skinnedqueue.glb")).expect("모형 파일");
	let mut model = SkinnedModel::load_from_bytes(&gl, &model_bytes, &renderer).expect("모형");
	let read_index_buffers = |model: &SkinnedModel| -> Vec<(Option<GlBuffer>, Option<GlBuffer>)> {
		model.get_drawable_list().iter().map(|drawable| unsafe {
			gl.set_device_vertex_input(Some(drawable.vertex_array));
			(raw.get_parameter_buffer(glow::ELEMENT_ARRAY_BUFFER_BINDING), drawable.index_buffer)
		}).collect()
	};
	// 번호가 있는 메시와 없는 메시가 섞인 모형이다.
	assert!([true, false].iter().all(|is_indexed| model.get_drawable_list().iter().any(|drawable| drawable.index_buffer.is_some() == *is_indexed)));
	assert!(read_index_buffers(&model).iter().all(|(bound_buffer, index_buffer)| bound_buffer == index_buffer));
	unsafe {
		let color_texture = gl.create_texture().unwrap();
		gl.bind_texture(glow::TEXTURE_2D, Some(color_texture));
		gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, SIZE, SIZE, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
		let framebuffer = gl.create_framebuffer().unwrap();
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(color_texture), 0);
		gl.viewport(0, 0, SIZE, SIZE);
	}
	// 앞에서 정사영으로 본다.
	let view_projection = [0.4, 0.0, 0.0, 0.0, 0.0, 0.4, 0.0, 0.0, 0.0, 0.0, 0.1, 0.0, 0.0, 0.0, 0.0, 1.0];
	let identity = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
	model.update(0.0);
	let mut draw = || {
		let mut pixels = vec![0u8; (SIZE * SIZE * 4) as usize];
		unsafe {
			gl.clear_color(0.0, 0.0, 0.0, 1.0);
			gl.clear(glow::COLOR_BUFFER_BIT);
			renderer.draw_wireframe(&gl, &mut model, &view_projection, &identity, 1.0, 1.0, 1.0, 1.0);
			gl.read_pixels(0, 0, SIZE, SIZE, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
		}
		check_state(&gl, "선 그리기");
		pixels
	};
	let first_pixels = draw();
	let lit_count = first_pixels.chunks(4).filter(|pixel| pixel[0] > 0).count();
	assert!(lit_count > 100, "선이 그려진 화소 {}", lit_count);
	assert!(draw() == first_pixels, "두 번째 그리기");
	assert!(read_index_buffers(&model).iter().all(|(bound_buffer, index_buffer)| bound_buffer == index_buffer), "되돌린 색인 버퍼");
	glstatecache::set_check_enabled(false);
}

//==============================================================================
/// 게임이 GL 로 짓고 묶은 버텍스 어레이에 공개 함수가 버퍼를 지어 붙인다. (실수와 정수, 셰이더가 쓰지 않는 이름은 None)
//==============================================================================
#[test]
fn skinned_model_attaches_attributes_to_game_vertex_array() {
	let gl = create_context();
	let program = ShaderProgram::new(&gl, "#version 300 es
in vec2 vertexPosition;
in uvec4 vertexJoints;
flat out uint jointNumber;
void main() {
	jointNumber = vertexJoints.x + vertexJoints.w;
	gl_Position = vec4(vertexPosition, 0.0, 1.0);
}", "#version 300 es
precision highp float;
flat in highp uint jointNumber;
out vec4 outputColor;
void main() {
	outputColor = vec4(float(jointNumber));
}").expect("셰이더");
	let vertex_array = unsafe { gl.create_vertex_array() }.expect("게임의 버텍스 어레이");
	unsafe {
		gl.bind_vertex_array(Some(vertex_array));
	}
	let position_buffer = SkinnedModel::bind_float_attribute(&gl, &program, "vertexPosition", &[0.5, -0.5, 1.0, 2.0], 2).expect("실수").expect("쓰는 이름");
	check_state(&gl, "실수 속성");
	let joint_buffer = SkinnedModel::bind_integer_attribute(&gl, &program, "vertexJoints", &[1, 2, 3, 4, 5, 6, 7, 8], 4).expect("정수").expect("쓰는 이름");
	check_state(&gl, "정수 속성");
	assert_eq!(SkinnedModel::bind_float_attribute(&gl, &program, "vertexNormal", &[0.0; 3], 3), Ok(None));
	let (position_location, joint_location) = (program.get_attribute_location(&gl, "vertexPosition").expect("자리"), program.get_attribute_location(&gl, "vertexJoints").expect("관절"));
	let parameters = [glow::VERTEX_ATTRIB_ARRAY_ENABLED, glow::VERTEX_ATTRIB_ARRAY_SIZE, glow::VERTEX_ATTRIB_ARRAY_TYPE, glow::VERTEX_ATTRIB_ARRAY_INTEGER, glow::VERTEX_ATTRIB_ARRAY_BUFFER_BINDING];
	assert_eq!(parameters.map(|parameter| read_attribute(&gl, vertex_array, position_location, parameter)), [1, 2, glow::FLOAT as i32, 0, position_buffer.0.get() as i32]);
	assert_eq!(parameters.map(|parameter| read_attribute(&gl, vertex_array, joint_location, parameter)), [1, 4, glow::UNSIGNED_SHORT as i32, 1, joint_buffer.0.get() as i32]);
	assert_eq!(gl.read_device_buffer(position_buffer), to_bytes(&[0.5, -0.5, 1.0, 2.0]));
	assert_eq!(gl.read_device_buffer(joint_buffer), (1..=8u16).flat_map(|value| value.to_ne_bytes()).collect::<Vec<u8>>());
	check_state(&gl, "끝");
	glstatecache::set_check_enabled(false);
}
