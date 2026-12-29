//==============================================================================
//! 프로그램의 장면. (유니폼과 이름 물음, 깊이를 쓰는 셰이더)
//==============================================================================
use crate::painter::*;
use crate::*;
use vanilla::graphicsdevice::*;

/// 판의 한 변.
const SIZE: u32 = 32;
/// 판 전체.
const FULL_RECT: [i32; 4] = [0, 0, SIZE as i32, SIZE as i32];

/// 여러 꼴의 유니폼을 읽는 정점 셰이더.
const UNIFORM_VERTEX_SOURCE: &str = "#version 300 es
in vec3 vertexPosition;
in vec4 vertexColor;
in ivec4 unusedInteger;
struct Light {
	vec4 tint;
	float power[3];
};
layout(std140) uniform FirstBlock {
	vec4 firstTint;
	mat4 firstMatrix;
};
layout(std140) uniform SecondBlock {
	vec4 secondTintList[4];
};
uniform mat4 matrix4;
uniform mat3 matrix3;
uniform vec3 vectorList[3];
uniform Light lightList[2];
uniform ivec2 integerPair;
uniform uvec2 unsignedPair;
uniform uvec3 unsignedList[2];
uniform bool isShifted;
out vec4 color;
out vec3 coordinate;
void main() {
	color = vertexColor * firstTint + secondTintList[2] * 0.25 + lightList[1].tint * lightList[1].power[2] + vec4(vectorList[1] + vectorList[2] * 0.5, 0.0) * 0.25;
	coordinate = matrix3 * (vertexPosition * 0.5 + 0.5);
	vec4 position = firstMatrix * matrix4 * vec4(vertexPosition, 1.0);
	position.x += isShifted ? float(integerPair.x - integerPair.y) * 0.1 : 0.0;
	position.y += float((unsignedPair.x >> 30) + unsignedPair.y + unsignedList[1].z) * 0.01;
	gl_Position = position;
}
";
/// 샘플러 여럿을 읽는 조각 셰이더. (정점과 같은 유니폼을 다른 자리에서 읽는다)
const UNIFORM_FRAGMENT_SOURCE: &str = "#version 300 es
precision highp float;
precision highp sampler2DArray;
in vec4 color;
in vec3 coordinate;
uniform float ratio;
uniform vec3 vectorList[3];
uniform sampler2D imageList[2];
uniform sampler2DArray layeredImage;
out vec4 outputColor;
void main() {
	outputColor = color * ratio + texture(imageList[0], coordinate.xy) * 0.2 + texture(imageList[1], coordinate.xy) * 0.3 + texture(layeredImage, vec3(coordinate.xy, 1.0)) * 0.2 + vec4(vectorList[0], 0.0) * 0.1;
}
";

//==============================================================================
/// 유니폼의 꼴마다 GL 과 같은 자리에 쓴다. (행렬, 배열, 구조체의 배열, 정수, 참과 거짓, 두 블록, 샘플러의 배열)
//==============================================================================
pub(crate) fn uniforms_and_names(device: &dyn GraphicsDevice, album: &Album) {
	let painter = Painter::new(device);
	device.begin_frame([SIZE, SIZE]).expect("프레임");
	let (target, _) = painter.create_target([SIZE, SIZE], &[TextureFormat::Rgba8Unorm], None);
	let program = create_program(device, &ProgramDescriptor { label: "유니폼", vertex_source: UNIFORM_VERTEX_SOURCE, fragment_source: UNIFORM_FRAGMENT_SOURCE, attribute_locations: &[("vertexColor", 5), ("vertexPosition", 3)], uniform_blocks: &[("FirstBlock", 2), ("SecondBlock", 1), ("없는블록", 7)], is_deferred: false }).expect("프로그램");
	assert_eq!((device.find_attribute(program, "vertexColor"), device.find_attribute(program, "vertexPosition"), device.find_attribute(program, "unusedInteger"), device.find_attribute(program, "없는속성")), (Some(5), Some(3), None, None));
	assert!(device.list_integer_attributes(program).is_empty());
	let mut sampler_list = device.list_samplers(program);
	sampler_list.sort_by(|left, right| left.name.cmp(&right.name));
	assert_eq!(sampler_list, [ProgramSampler { name: String::from("imageList"), shape: TextureShape::Flat, count: 2 }, ProgramSampler { name: String::from("layeredImage"), shape: TextureShape::Array(0), count: 1 }]);
	for name in ["없는유니폼", "vectorList[7]", "ratio[0].x", "firstTint"] {
		assert!(device.find_uniform(program, name).is_none(), "{}", name);
	}
	let write = |name: &str, value: UniformValue| device.write_uniform(program, &device.find_uniform(program, name).unwrap_or_else(|| panic!("{} 이 없다", name)), value);
	let identity = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0f32];
	write("matrix4", UniformValue::Matrix4(&[0.9, 0.1, 0.0, 0.0, -0.1, 0.8, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.05, 0.0, 0.0, 1.0]));
	write("matrix3", UniformValue::Matrix3(&[1.0, 0.2, 0.0, 0.1, 0.9, 0.0, 0.0, 0.1, 1.0]));
	write("vectorList", UniformValue::Float(3, &[0.9, 0.1, 0.2, 0.3, 0.8, 0.1, 0.2, 0.4, 0.7]));
	write("vectorList[1]", UniformValue::Float(3, &[0.6, 0.5, 0.1]));
	write("lightList[1].tint", UniformValue::Float(4, &[0.2, 0.1, 0.4, 0.3]));
	write("lightList[1].power[2]", UniformValue::Float(1, &[0.6]));
	write("integerPair", UniformValue::Int(2, &[5, 3]));
	write("unsignedPair", UniformValue::Uint(2, &[3_000_000_000, 5]));
	write("unsignedList", UniformValue::Uint(3, &[9, 9, 9, 1, 1, 7]));
	write("isShifted", UniformValue::Uint(1, &[1]));
	write("ratio", UniformValue::Float(1, &[0.6]));
	write("imageList", UniformValue::Int(1, &[3, 1]));
	write("layeredImage", UniformValue::Int(1, &[6]));
	let sampler = SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::Repeat);
	let create = |shape: TextureShape, layer_count: usize, seed: usize| device.create_texture(&TextureDescriptor { shape, initial_data: Some(TextureData { format: TextureFormat::Rgba8Unorm, image_list: &[&(0..64 * layer_count).map(|index| (index * 53 + seed * 77) as u8).collect::<Vec<u8>>()] }), ..TextureDescriptor::new_plane("무늬", TextureFormat::Rgba8Unorm, [4, 4], sampler) }).expect("텍스처");
	let (first, second, layered) = (create(TextureShape::Flat, 1, 1), create(TextureShape::Flat, 1, 2), create(TextureShape::Array(2), 2, 3));
	let first_block = device.create_buffer(&BufferDescriptor::new_filled("첫 블록", BufferKind::Uniform, BufferUpdate::Rarely, &to_bytes(&[&[0.5, 0.6, 0.7, 0.8][..], &identity].concat()))).expect("버퍼");
	// 둘째 블록은 선언보다 짧지 않게 딱 맞춘다.
	let second_block = device.create_buffer(&BufferDescriptor::new_filled("둘째 블록", BufferKind::Uniform, BufferUpdate::Rarely, &to_bytes(&(0..16).map(|index| index as f32 / 16.0).collect::<Vec<f32>>()))).expect("버퍼");
	let vertex_bytes = to_bytes(&create_quad(0.0, [0.5, 0.25, 0.75, 1.0]));
	let vertex_buffer = device.create_buffer(&BufferDescriptor::new_filled("정점", BufferKind::Vertex, BufferUpdate::Rarely, &vertex_bytes)).expect("버퍼");
	let mut builder = VertexInputBuilder::new();
	builder.add_buffer(vertex_buffer, 28, false, [(3, VertexFormat::Float3, 0), (5, VertexFormat::Float4, 12)]);
	let vertex_input = device.create_vertex_input(&builder.get_descriptor()).expect("정점 묶음");
	for (name, swapped) in [("유니폼", false), ("블록을 바꿔 이음", true)] {
		if swapped {
			device.set_program_uniform_block(program, "FirstBlock", 4);
		}
		painter.begin_pass(Some(target), LoadAction::Clear, [0.0; 4]);
		select_pipeline(device, program, vertex_input, create_state(), Some(target));
		device.set_vertex_input(Some(vertex_input));
		device.set_viewport(FULL_RECT);
		device.set_texture(3, Some(first), None);
		device.set_texture(1, Some(second), None);
		device.set_texture(6, Some(layered), None);
		device.set_uniform_buffer(if swapped { 4 } else { 2 }, first_block, None);
		device.set_uniform_buffer(1, second_block, Some((0, 64)));
		device.draw(&DrawCall { is_indexed: false, first: 0, count: 6, instance_count: 1 });
		// 묶지 않은 유닛은 검은 불투명으로 읽힌다.
		device.set_texture(3, None, None);
		write("matrix4", UniformValue::Matrix4(&[0.3, 0.0, 0.0, 0.0, 0.0, 0.3, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, -0.5, 0.5, 0.0, 1.0]));
		device.draw(&DrawCall { is_indexed: false, first: 0, count: 6, instance_count: 1 });
		device.end_pass();
		album.take(device, name, Some(target), 0, FULL_RECT, TextureFormat::Rgba8Unorm);
	}
	device.delete_program(program);
	device.end_frame().expect("프레임");
}

//==============================================================================
/// 깊이를 쓰는 셰이더를 깊이 판이 있는 판과 없는 판에 그린다. (GL 은 없는 판이면 깊이를 버린다)
//==============================================================================
pub(crate) fn fragment_depth_without_a_depth_attachment(device: &dyn GraphicsDevice, album: &Album) {
	let depth_source = "#version 300 es
precision highp float;
in vec4 color;
in vec3 coordinate;
out vec4 outputColor;
void main() {
	gl_FragDepth = coordinate.x;
	outputColor = color;
}
";
	let painter = Painter::new(device);
	device.begin_frame([SIZE, SIZE]).expect("프레임");
	for (name, depth_format) in [("깊이 판 있음", Some(TextureFormat::Depth24)), ("깊이 판 없음", None)] {
		let (target, _) = painter.create_target([SIZE, SIZE], &[TextureFormat::Rgba8Unorm], depth_format);
		for turn in 0..2 {
			painter.begin_pass(Some(target), LoadAction::Clear, [0.2, 0.0, 0.0, 1.0]);
			painter.paint_in_pass(&Paint { vertex_list: create_quad(0.0, [0.0, 0.5, 0.0, 1.0]), uniform_list: vec![("transform", [0.5, 1.0, 0.0, 0.0])], ..painter.describe(target, [SIZE, SIZE]) });
			let depth = Some((vanilla::graphics3d::stencilstate::CompareFunction::Less, true));
			painter.paint_in_pass(&Paint { fragment_source: depth_source, state: RenderState { depth, ..create_state() }, vertex_list: create_quad(0.0, [1.0, 1.0, 0.0, 1.0]), uniform_list: vec![("transform", [1.0, 0.7, 0.0, 0.0])], ..painter.describe(target, [SIZE, SIZE]) });
			painter.paint_in_pass(&Paint { state: RenderState { depth, ..create_state() }, vertex_list: create_quad(0.0, [0.0, 0.0, 1.0, 1.0]), uniform_list: vec![("transform", [1.0, 0.3, 0.0, 0.0])], ..painter.describe(target, [SIZE, SIZE]) });
			device.end_pass();
			album.take(device, format!("{} {} 번째", name, turn), Some(target), 0, FULL_RECT, TextureFormat::Rgba8Unorm);
		}
	}
	device.end_frame().expect("프레임");
}
