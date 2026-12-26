//==============================================================================
//! 프로그램과 파이프라인과 프레임의 시험. (맡긴 짓기, 이름 물음, 유니폼, 미리 짓기, GPU 시간, 오류 글, 오래 돌려도 늘지 않는 메모리)
//==============================================================================
#![cfg(target_os = "macos")]
mod common;

use common::painter::*;
use common::*;
use std::time::{Duration, Instant};
use vanilla::graphicsdevice::shaderpack::ShaderPackLibrary;
use vanilla::graphicsdevice::shaderpack::{read_sha256, write_shader_pack, ShaderCode, ShaderPack, ShaderPackPair, ShaderReflection, ShaderTarget};
use vanilla::graphicsdevice::*;
use vanilla_metal::MetalDevice;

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
#[test]
fn uniforms_and_names_match_opengl() {
	compare_devices(|device, album| {
		let painter = Painter::new(device);
		device.begin_frame([SIZE, SIZE]).expect("프레임");
		let (target, _) = painter.create_target([SIZE, SIZE], &[TextureFormat::Rgba8Unorm], None);
		let program = device.create_program(&ProgramDescriptor { label: "유니폼", vertex_source: UNIFORM_VERTEX_SOURCE, fragment_source: UNIFORM_FRAGMENT_SOURCE, attribute_locations: &[("vertexColor", 5), ("vertexPosition", 3)], uniform_blocks: &[("FirstBlock", 2), ("SecondBlock", 1), ("없는블록", 7)], is_deferred: false }).expect("프로그램");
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
		// 타입이 맞지 않는 값은 GL 처럼 쓰지 않는다.
		if device.get_name() == "metal" {
			write("ratio", UniformValue::Float(2, &[9.0, 9.0]));
			write("ratio", UniformValue::Int(1, &[9]));
			write("unsignedPair", UniformValue::Int(2, &[9, 9]));
			write("integerPair", UniformValue::Uint(2, &[9, 9]));
		}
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
			device.set_pipeline(&PipelineDescriptor { program, vertex_layout: device.read_vertex_layout(vertex_input), state: create_state(), target: device.read_target_signature(Some(target)) }).expect("파이프라인");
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
	});
}

//==============================================================================
/// 깊이를 쓰는 셰이더를 깊이 판이 있는 판과 없는 판에 그린다. (GL 은 없는 판이면 깊이를 버린다)
//==============================================================================
#[test]
fn fragment_depth_without_a_depth_attachment_matches_opengl() {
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
	compare_devices(|device, album| {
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
	});
}

//==============================================================================
/// 맡긴 짓기는 부르는 쪽을 막지 않고, 끝난 뒤 같은 그림이 나온다. 미리 짓기도 같다.
//==============================================================================
#[test]
fn deferred_programs_build_in_the_background() {
	if !has_shader_tools() {
		return;
	}
	// 돌릴 때마다 글이 달라, 운영체제가 기억하는 셰이더도 다시 쓰지 못한다. 굽는 것까지 뒤에서 한다.
	let cache_folder = std::env::temp_dir().join(format!("vanilla-metal-deferred-{}", std::process::id()));
	let metal = MetalDevice::new_with_library(ShaderPackLibrary::new_with_baker(ShaderTarget::Msl, Some(find_shader_baker()), cache_folder.clone())).expect("Metal 장치");
	let device: &dyn GraphicsDevice = &metal;
	assert!(device.get_limits().has_parallel_program_build);
	let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.subsec_nanos());
	let source_list: Vec<String> = (0..4).map(|index| COLOR_SOURCE.replace("outputColor = color;", &format!("outputColor = color * {}.0 / 4000000000.0;", seed + index))).collect();
	let describe = |fragment_source| ProgramDescriptor { label: "맡긴 것", vertex_source: VERTEX_SOURCE, fragment_source, attribute_locations: &[], uniform_blocks: &[], is_deferred: true };
	let start = Instant::now();
	let program_list: Vec<ProgramHandle> = source_list.iter().map(|source| device.create_program(&describe(source)).expect("맡기기")).collect();
	let handed_time = start.elapsed();
	let is_built_at_once = device.is_program_built(program_list[3]);
	for program in &program_list {
		device.finish_program(*program).expect("짓기");
		assert!(device.is_program_built(*program));
		device.finish_program(*program).expect("두 번째 끝내기는 하는 일이 없다");
	}
	println!("프로그램 {} 개: 맡기기 {:?}, 굽고 짓기까지 모두 {:?}", program_list.len(), handed_time, start.elapsed());
	assert!(!is_built_at_once && handed_time < Duration::from_millis(20), "맡기기가 부르는 쪽을 막았다. {:?}", handed_time);

	// 파이프라인 미리 짓기. (맡긴 채인 프로그램이면 다 지은 뒤 짓는다)
	let painter = Painter::new(device);
	device.begin_frame([SIZE, SIZE]).expect("프레임");
	let (target, _) = painter.create_target([SIZE, SIZE], &[TextureFormat::Rgba8Unorm], None);
	let vertex_input = painter.create_vertex_input(&create_quad(0.0, [1.0, 0.5, 0.25, 1.0]));
	let fragment_source = COLOR_SOURCE.replace("outputColor = color;", "outputColor = color.bgra;");
	let program = device.create_program(&describe(&fragment_source)).expect("맡기기");
	let descriptor = PipelineDescriptor { program, vertex_layout: device.read_vertex_layout(vertex_input), state: create_state(), target: device.read_target_signature(Some(target)) };
	device.prepare_pipeline(&descriptor);
	device.finish_program(program).expect("짓기");
	device.prepare_pipeline(&descriptor);
	std::thread::sleep(Duration::from_millis(200));
	painter.begin_pass(Some(target), LoadAction::Clear, [0.0; 4]);
	let start = Instant::now();
	device.set_pipeline(&descriptor).expect("파이프라인");
	let prepared_time = start.elapsed();
	device.set_vertex_input(Some(vertex_input));
	device.set_viewport(FULL_RECT);
	device.write_uniform(program, &device.find_uniform(program, "transform").expect("유니폼"), UniformValue::Float(4, &[1.0, 1.0, 0.0, 0.0]));
	device.draw(&DrawCall { is_indexed: false, first: 0, count: 6, instance_count: 1 });
	let start = Instant::now();
	device.set_pipeline(&PipelineDescriptor { state: RenderState { color_write: [true, false, true, true], ..create_state() }, ..descriptor }).expect("파이프라인");
	println!("파이프라인 고르기: 미리 지은 것 {:?}, 그 자리에서 {:?}", prepared_time, start.elapsed());
	device.end_pass();
	let mut bytes = [0; 4];
	device.read_target(Some(target), 0, [16, 16, 1, 1], TextureFormat::Rgba8Unorm, &mut bytes).expect("읽기");
	assert_eq!(bytes, [64, 128, 255, 255]);
	// 맡긴 채로 지워도 된다.
	let abandoned = device.create_program(&describe(&COLOR_SOURCE.replace("color;", "color * 0.123;"))).expect("맡기기");
	device.delete_program(abandoned);
	assert!(device.is_program_built(abandoned));
	assert!(device.finish_program(abandoned).is_err());
	device.end_frame().expect("프레임");
	drop(painter);
	drop(metal);
	let _ = std::fs::remove_dir_all(cache_folder);
}

//==============================================================================
/// 까닭을 주는 자리마다의 글. (꾸러미에 없음, 틀린 셰이더, 모자란 메모리, 한도, 바이트)
//==============================================================================
#[test]
fn errors_name_the_reason() {
	let bare = create_bare_metal();
	let describe = |is_deferred| ProgramDescriptor { label: "없는 프로그램", vertex_source: VERTEX_SOURCE, fragment_source: COLOR_SOURCE, attribute_locations: &[], uniform_blocks: &[], is_deferred };
	let error = bare.create_program(&describe(false)).expect_err("꾸러미가 없다");
	println!("꾸러미가 없을 때: {}", error);
	assert!(error.contains("없는 프로그램") && error.contains("msl") && error.contains("VANILLA_SHADER_BAKER"), "{}", error);
	let program = bare.create_program(&describe(true)).expect("맡기기는 알리지 않는다");
	assert_eq!(bare.finish_program(program).expect_err("꾸러미가 없다"), error);
	assert_eq!(bare.read_resource_counts()[6], 0);

	// 글이 틀린 꾸러미. (정점은 맞고 조각이 틀렸다)
	let pair = ShaderPackPair {
		vertex_hash: read_sha256(VERTEX_SOURCE.as_bytes()),
		fragment_hash: read_sha256(COLOR_SOURCE.as_bytes()),
		name: String::from("틀린 것"),
		reflection: ShaderReflection::default(),
		pipelines: Vec::new(),
		first_use: u32::MAX,
		code_list: vec![ShaderCode { target: ShaderTarget::Msl, vertex: b"vertex float4 main0(uint index [[vertex_id]]) { return float4(0.0); }".to_vec(), fragment: b"fragment float4 main0() { return missingName; }".to_vec(), variants: Vec::new() }],
	};
	let mut library = ShaderPackLibrary::new_with_baker(ShaderTarget::Msl, None, std::env::temp_dir());
	library.add_pack(ShaderPack::from_bytes(write_shader_pack("시험", &[pair])).expect("꾸러미"));
	let broken = MetalDevice::new_with_library(library).expect("Metal 장치");
	let error = broken.create_program(&describe(false)).expect_err("조각의 글이 틀렸다");
	println!("셰이더가 틀렸을 때: {}", error);
	assert!(error.starts_with("셰이더 컴파일 실패: '없는 프로그램' 의 조각 셰이더") && error.contains("missingName"), "{}", error);
	drop(broken);

	// 메모리와 한도.
	let error = bare.create_buffer(&BufferDescriptor::new_empty("너무 큰 버퍼", BufferKind::Vertex, BufferUpdate::Rarely, 1 << 40)).expect_err("너무 크다");
	println!("버퍼가 너무 클 때: {}", error);
	assert!(error.contains("너무 큰 버퍼") && error.contains("한도"), "{}", error);
	let sampler = SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::ClampToEdge);
	let error = bare.create_texture(&TextureDescriptor::new_plane("너무 큰 텍스처", TextureFormat::Rgba8Unorm, [20000, 4], sampler)).expect_err("너무 크다");
	println!("텍스처가 너무 클 때: {}", error);
	assert!(error.contains("너무 큰 텍스처") && error.contains("16384"), "{}", error);
	let error = bare.create_texture(&TextureDescriptor { sample_count: 4, ..TextureDescriptor::new_plane("표본", TextureFormat::Rgba8Unorm, [4, 4], sampler) }).expect_err("텍스처가 아니다");
	assert!(error.contains("create_surface"), "{}", error);
	let error = bare.create_texture(&TextureDescriptor { initial_data: Some(TextureData { format: TextureFormat::Rgba8Unorm, image_list: &[&[0; 15]] }), ..TextureDescriptor::new_plane("짧은 것", TextureFormat::Rgba8Unorm, [2, 2], sampler) }).expect_err("모자란다");
	assert!(error.contains("16 바이트") && error.contains("15 바이트"), "{}", error);
	let error = bare.create_texture(&TextureDescriptor::new_plane("올리기만", TextureFormat::Rgb32Float, [2, 2], sampler)).expect_err("없는 형식");
	assert!(error.contains("Rgb32Float") && error.contains("metal"), "{}", error);
	let error = bare.create_surface(&SurfaceDescriptor { label: "표본이 많은 판", format: TextureFormat::Rgba8Unorm, size: [4, 4], sample_count: 64 }).expect_err("너무 많다");
	assert!(error.contains("64"), "{}", error);
	assert!(bare.create_buffer(&BufferDescriptor { label: "어긋난 것", kind: BufferKind::Vertex, update: BufferUpdate::Rarely, byte_count: 8, initial_bytes: Some(&[0; 4]) }).is_err());
	assert!(bare.create_render_target(&RenderTargetDescriptor { label: "빈 판", colors: &[], depth_stencil: None, resolve_source: None }).is_err());
	let buffer = bare.create_buffer(&BufferDescriptor::new_empty("칸", BufferKind::Vertex, BufferUpdate::Rarely, 16)).expect("버퍼");
	let attribute = VertexAttribute { location: 0, buffer_slot: 1, format: VertexFormat::Float1, offset: 0 };
	assert!(bare.create_vertex_input(&VertexInputDescriptor { attributes: &[attribute], layouts: &[VertexBufferLayout { stride: 4, is_per_instance: false }], buffers: &[(buffer, 0)], index: None }).expect_err("칸이 없다").contains("칸 1"));

	// 읽기.
	let texture = bare.create_texture(&TextureDescriptor::new_target_plane("판", TextureFormat::Rgba8Unorm, [4, 4], sampler)).expect("텍스처");
	let target = bare.create_render_target(&RenderTargetDescriptor { label: "판", colors: &[Some(RenderTargetAttachment::new_plane(texture))], depth_stencil: None, resolve_source: None }).expect("판");
	bare.begin_frame([4, 4]).expect("프레임");
	let mut bytes = vec![0; 64];
	assert!(bare.read_target(Some(target), 0, [0, 0, 4, 4], TextureFormat::Rgba8Unorm, &mut bytes[..63]).expect_err("모자란다").contains("63 바이트"));
	assert!(bare.read_target(Some(target), 0, [0, 0, -1, 4], TextureFormat::Rgba8Unorm, &mut bytes).is_err());
	assert!(bare.read_target(Some(target), 0, [0, 0, 1, 1], TextureFormat::Depth24, &mut bytes).is_err());
	assert!(bare.read_target(Some(target), 3, [0, 0, 1, 1], TextureFormat::Rgba8Unorm, &mut bytes).is_err());
	bare.end_frame().expect("프레임");
}

//==============================================================================
/// GPU 시간. (패스 밖과 안에서 여닫고, 그림은 그대로다)
//==============================================================================
#[test]
fn timers_measure_the_commands_between() {
	if !has_shader_tools() {
		return;
	}
	let metal = create_metal();
	let device: &dyn GraphicsDevice = &metal;
	assert!(device.get_limits().has_timer && !device.take_timer_disjoint());
	let painter = Painter::new(device);
	let (target, _) = painter.create_target([1024, 1024], &[TextureFormat::Rgba8Unorm], None);
	let blend = BlendState { color: [BlendFactor::One; 2], alpha: [BlendFactor::One; 2], operation: [BlendOperation::Add; 2] };
	let paint = |count: usize| {
		for _ in 0..count {
			painter.paint_in_pass(&Paint { state: RenderState { blend: Some(blend), ..create_state() }, vertex_list: create_quad(0.0, [1.0 / 255.0; 4]), ..painter.describe(target, [1024, 1024]) });
		}
	};
	// 다른 프로그램이 GPU 를 함께 쓰면 짧은 재기도 길게 나온다. 몇 번 안에 한 번은 맞는지 본다.
	let measure = || {
		device.begin_frame([4, 4]).expect("프레임");
		painter.begin_pass(Some(target), LoadAction::Clear, [0.0; 4]);
		paint(5);
		let light = device.begin_timer(None).expect("재기");
		paint(1);
		device.end_timer();
		let heavy = device.begin_timer(None).expect("재기");
		paint(60);
		device.end_timer();
		paint(4);
		device.end_pass();
		let empty = device.begin_timer(None).expect("재기");
		device.end_timer();
		assert_ne!(light, heavy);
		let mut bytes = [0; 4];
		device.read_target(Some(target), 0, [500, 500, 1, 1], TextureFormat::Rgba8Unorm, &mut bytes).expect("읽기");
		assert_eq!(bytes, [70; 4], "패스를 끊어도 그림이 이어진다");
		device.end_frame().expect("프레임");
		device.wait_idle();
		let time_list = [light, heavy, empty].map(|timer| device.read_timer(timer).expect("끝난 재기"));
		println!("GPU 시간 (나노초): 한 번 {}, 예순 번 {}, 빈 것 {}", time_list[0], time_list[1], time_list[2]);
		(light, heavy, time_list)
	};
	let (light, heavy, time_list) = (0..8).map(|_| measure()).find(|(_, _, time_list)| time_list[1] > time_list[0]).expect("예순 번이 한 번보다 오래 걸린다");
	assert!(time_list[0] > 0 && time_list[2] == 0, "{:?}", time_list);
	// 다시 쓰는 재기와 지우기.
	assert_eq!(device.begin_timer(Some(light)), Some(light));
	device.end_timer();
	device.delete_timer(heavy);
	assert_eq!(device.read_timer(heavy), None);
}

//==============================================================================
/// 화면(target 이 None)에 그리고 옮기고 푼다. 크기가 바뀌면 새 판이고, 도중에 내도(flush) 이어진다. (창 없는 GL 에는 화면이 없어 아는 값과 견준다)
//==============================================================================
#[test]
fn screen_passes_draw_into_the_internal_target() {
	if !has_shader_tools() {
		return;
	}
	let metal = create_metal();
	let device: &dyn GraphicsDevice = &metal;
	let painter = Painter::new(device);
	let program = painter.open_program(VERTEX_SOURCE, COLOR_SOURCE);
	let vertex_input = painter.create_vertex_input(&create_quad(0.0, [1.0, 0.0, 0.0, 1.0]));
	let signature = device.read_target_signature(None);
	assert_eq!((signature.colors[0], signature.depth_stencil, signature.sample_count), (Some(TextureFormat::Rgba8Unorm), Some(TextureFormat::Depth24Stencil8), 1));
	let read_pixel = |place: [i32; 2]| {
		let mut bytes = [0; 4];
		device.read_target(None, 0, [place[0], place[1], 1, 1], TextureFormat::Rgba8Unorm, &mut bytes).expect("읽기");
		bytes
	};
	for size in [[32u32, 24u32], [48, 40]] {
		device.begin_frame(size).expect("프레임");
		painter.begin_pass(None, LoadAction::Clear, [0.0, 0.0, 1.0, 1.0]);
		device.set_pipeline(&PipelineDescriptor { program, vertex_layout: device.read_vertex_layout(vertex_input), state: create_state(), target: signature }).expect("파이프라인");
		device.set_vertex_input(Some(vertex_input));
		// 아래 왼쪽 네모다. (아래에서 잰 자리)
		device.set_viewport([0, 0, 8, 6]);
		device.write_uniform(program, &device.find_uniform(program, "transform").expect("유니폼"), UniformValue::Float(4, &[1.0, 1.0, 0.0, 0.0]));
		device.draw(&DrawCall { is_indexed: false, first: 0, count: 6, instance_count: 1 });
		device.end_pass();
		device.flush();
		assert_eq!([read_pixel([1, 1]), read_pixel([7, 5]), read_pixel([8, 5]), read_pixel([size[0] as i32 - 1, size[1] as i32 - 1])], [[255, 0, 0, 255], [255, 0, 0, 255], [0, 0, 255, 255], [0, 0, 255, 255]]);
		// 판에서 화면으로 옮기고, 멀티샘플 판을 화면에 푼다.
		let (target, _) = painter.create_target([8, 8], &[TextureFormat::Rgba8Unorm], None);
		painter.begin_pass(Some(target), LoadAction::Clear, [0.0, 1.0, 0.0, 1.0]);
		device.end_pass();
		device.blit(&BlitDescriptor::new_color(Some(target), [0, 0, 8, 8], None, [10, 10, 18, 18]));
		assert_eq!([read_pixel([9, 10]), read_pixel([10, 10]), read_pixel([17, 17]), read_pixel([18, 17])], [[0, 0, 255, 255], [0, 255, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]]);
		let surface = device.create_surface(&SurfaceDescriptor { label: "표본 넷", format: TextureFormat::Rgba8Unorm, size, sample_count: 4 }).expect("표면");
		let source = device.create_render_target(&RenderTargetDescriptor { label: "멀티샘플", colors: &[Some(RenderTargetAttachment::Surface(surface))], depth_stencil: None, resolve_source: None }).expect("판");
		for color in [[1.0, 1.0, 0.0, 1.0], [0.0, 1.0, 1.0, 1.0]] {
			painter.begin_pass(Some(source), LoadAction::Clear, color);
			device.resolve_target(&ResolveDescriptor::new_color(source, None, size));
			assert_eq!(read_pixel([3, 20]), color.map(|value: f32| (value * 255.0) as u8));
		}
		device.delete_render_target(source);
		device.delete_surface(surface);
		device.end_frame().expect("프레임");
	}
	// 화면이 없는 프레임(접은 창)도 여닫을 수 있다.
	device.begin_frame([0, 0]).expect("프레임");
	device.end_frame().expect("프레임");
	device.wait_idle();
	assert_eq!(metal.read_error_count(), 0);
}

//==============================================================================
/// 화면과 렌더 판에 같은 것을 그리면 같은 그림이다. (화면은 첫 행이 위라 장치가 축을 뒤집는다: gl_FragCoord, dFdy, gl_PointCoord, gl_FrontFacing, 뷰포트, 가위, 네모 비우기, 읽기, 텍스처로 옮기기, 크기를 바꾸는 옮기기)
//==============================================================================
#[test]
fn the_screen_and_a_target_share_the_same_axes() {
	if !has_shader_tools() {
		return;
	}
	let place_source = "#version 300 es
precision highp float;
in vec4 color;
in vec3 coordinate;
out vec4 outputColor;
float readSlope(float value) {
	return dFdy(value) * 8.0 + 0.5;
}
void main() {
	outputColor = vec4(gl_FragCoord.x / 64.0, gl_FragCoord.y / 48.0, readSlope(coordinate.y), gl_FrontFacing ? 1.0 : 0.5);
}
";
	let point_vertex_source = "#version 300 es
layout(location = 0) in vec3 vertexPosition;
layout(location = 1) in vec4 vertexColor;
out vec4 color;
void main() {
	color = vertexColor;
	gl_PointSize = vertexPosition.z;
	gl_Position = vec4(vertexPosition.xy, 0.0, 1.0);
}
";
	let point_fragment_source = "#version 300 es
precision highp float;
in vec4 color;
out vec4 outputColor;
void main() {
	outputColor = vec4(gl_PointCoord, color.b, 1.0);
}
";
	const SCREEN_SIZE: [u32; 2] = [64, 48];
	const SCREEN_RECT: [i32; 4] = [0, 0, 64, 48];
	let metal = create_metal();
	let device: &dyn GraphicsDevice = &metal;
	let painter = Painter::new(device);
	let (target, _) = painter.create_target(SCREEN_SIZE, &[TextureFormat::Rgba8Unorm], Some(TextureFormat::Depth24Stencil8));
	assert_eq!(device.read_target_signature(None), device.read_target_signature(Some(target)));
	let read = |target: Option<RenderTargetHandle>, rect: [i32; 4]| {
		let mut bytes = vec![0; rect[2] as usize * rect[3] as usize * 4];
		device.read_target(target, 0, rect, TextureFormat::Rgba8Unorm, &mut bytes).expect("읽기");
		bytes
	};
	let triangle_list: Vec<f32> = [[-0.83, -0.71], [0.77, -0.63], [-0.61, 0.53], [0.87, 0.93], [0.13, 0.07], [0.91, -0.31]].iter().flat_map(|[x, y]: &[f32; 2]| [*x, *y, 0.3, 1.0, 1.0, 1.0, 1.0]).collect();
	let point_list: Vec<f32> = [[0.13, 0.27, 7.0], [-0.52, -0.61, 12.0], [0.71, 0.83, 9.0]].iter().flat_map(|[x, y, size]: &[f32; 3]| [*x, *y, *size, 1.0, 1.0, 0.4, 1.0]).collect();
	device.begin_frame(SCREEN_SIZE).expect("프레임");
	for place in [Some(target), None] {
		painter.begin_pass(place, LoadAction::Clear, [0.1, 0.2, 0.3, 1.0]);
		for cull in [None, Some(Face::Back), Some(Face::Front)] {
			painter.paint_in_pass(&Paint { fragment_source: place_source, vertex_list: triangle_list.clone(), state: RenderState { cull, ..create_state() }, viewport: [3, 5, 57, 39], scissor: Some([7, 9, 41, 33]), ..painter.describe(target, SCREEN_SIZE) });
		}
		device.clear_rect([50, 2, 9, 7], &[Some([1.0, 0.0, 0.0, 1.0])], [true; 4], None, None);
		painter.paint_in_pass(&Paint { vertex_source: point_vertex_source, fragment_source: point_fragment_source, vertex_list: point_list.clone(), state: RenderState { topology: Topology::Points, ..create_state() }, ..painter.describe(target, SCREEN_SIZE) });
		device.end_pass();
	}
	let expected_bytes = read(Some(target), SCREEN_RECT);
	assert!(read(None, SCREEN_RECT) == expected_bytes, "화면의 그림이 판과 다르다");
	assert_eq!(read(None, [11, 17, 30, 5]), read(Some(target), [11, 17, 30, 5]), "화면의 한 네모 읽기");
	assert_eq!(read(None, [-3, 40, 20, 20])[..], read(Some(target), [-3, 40, 20, 20])[..], "화면 밖으로 나간 네모 읽기");

	// 텍스처로 옮기기와 크기를 바꾸는 옮기기. (원본만 다르다)
	let (first, first_texture) = painter.create_target([40, 40], &[TextureFormat::Rgba8Unorm], None);
	let (second, second_texture) = painter.create_target([40, 40], &[TextureFormat::Rgba8Unorm], None);
	for (source, copy, texture) in [(Some(target), first, first_texture[0]), (None, second, second_texture[0])] {
		painter.begin_pass(Some(copy), LoadAction::Clear, [0.0; 4]);
		device.end_pass();
		device.copy_target_to_texture(source, [13, -4], texture, &TextureRegion { level: 0, layer: 0, origin: [2, 3], size: [30, 20] });
		device.blit(&BlitDescriptor { is_linear: true, ..BlitDescriptor::new_color(source, [5, 3, 61, 45], Some(copy), [4, 24, 38, 39]) });
	}
	let copied_list = [first, second].map(|copy| read(Some(copy), [0, 0, 40, 40]));
	let largest_difference = copied_list[0].iter().zip(&copied_list[1]).map(|(left, right)| left.abs_diff(*right)).max();
	assert!(largest_difference <= Some(1), "화면에서 옮긴 그림이 판에서 옮긴 것과 다르다. ({:?})", largest_difference);
	device.end_frame().expect("프레임");
	device.wait_idle();
	assert_eq!(metal.read_error_count(), 0);
}

//==============================================================================
/// 이 프로세스가 쓰는 메모리. (바이트)
//==============================================================================
fn read_process_byte_count() -> usize {
	let output = std::process::Command::new("ps").args(["-o", "rss=", "-p", &std::process::id().to_string()]).output().expect("ps");
	String::from_utf8_lossy(&output.stdout).trim().parse::<usize>().expect("숫자") * 1024
}

//==============================================================================
/// 천 프레임을 돌려도 메모리가 늘지 않는다. (프레임마다 버퍼와 텍스처를 고치고 짓고 지운다)
//==============================================================================
#[test]
fn memory_stays_flat_over_a_thousand_frames() {
	if !has_shader_tools() {
		return;
	}
	let metal = create_metal();
	let device: &dyn GraphicsDevice = &metal;
	let painter = Painter::new(device);
	let program = painter.open_program(VERTEX_SOURCE, PLANE_SOURCE);
	let transform = device.find_uniform(program, "transform").expect("유니폼");
	let buffer = device.create_buffer(&BufferDescriptor::new_empty("정점", BufferKind::Vertex, BufferUpdate::EveryFrame, 0)).expect("버퍼");
	let large_buffer = device.create_buffer(&BufferDescriptor::new_empty("큰 정점", BufferKind::Vertex, BufferUpdate::EveryFrame, 0)).expect("버퍼");
	let mut builder = VertexInputBuilder::new();
	builder.add_buffer(buffer, 28, false, [(0, VertexFormat::Float3, 0), (1, VertexFormat::Float4, 12)]);
	let vertex_input = device.create_vertex_input(&builder.get_descriptor()).expect("정점 묶음");
	let sampler = SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::ClampToEdge);
	let quad_bytes = to_bytes(&create_quad(0.0, [1.0; 4]));
	let large_bytes = vec![7u8; 300 * 1024];
	let texel_bytes = vec![128u8; 64 * 64 * 4];
	let mut sample_list = Vec::new();
	for frame in 0..1000usize {
		device.begin_frame([256, 256]).expect("프레임");
		let color = device.create_texture(&TextureDescriptor::new_target_plane("잠깐의 판", TextureFormat::Rgba8Unorm, [128, 128], sampler)).expect("텍스처");
		let surface = device.create_surface(&SurfaceDescriptor { label: "잠깐의 깊이", format: TextureFormat::Depth24Stencil8, size: [128, 128], sample_count: 1 }).expect("표면");
		let target = device.create_render_target(&RenderTargetDescriptor { label: "잠깐의 판", colors: &[Some(RenderTargetAttachment::new_plane(color))], depth_stencil: Some(RenderTargetAttachment::Surface(surface)), resolve_source: None }).expect("판");
		let texture = device.create_texture(&TextureDescriptor { initial_data: Some(TextureData { format: TextureFormat::Rgba8Unorm, image_list: &[&texel_bytes] }), ..TextureDescriptor::new_plane("잠깐", TextureFormat::Rgba8Unorm, [64, 64], sampler) }).expect("텍스처");
		painter.begin_pass(Some(target), LoadAction::Clear, [0.0; 4]);
		device.set_pipeline(&PipelineDescriptor { program, vertex_layout: device.read_vertex_layout(vertex_input), state: create_state(), target: device.read_target_signature(Some(target)) }).expect("파이프라인");
		device.set_vertex_input(Some(vertex_input));
		device.set_viewport([0, 0, 128, 128]);
		device.set_texture(0, Some(texture), None);
		for draw_index in 0..50 {
			device.write_buffer(buffer, 0, &quad_bytes, true);
			device.write_uniform(program, &transform, UniformValue::Float(4, &[0.1, 0.1, draw_index as f32 / 50.0, 0.0]));
			device.draw(&DrawCall { is_indexed: false, first: 0, count: 6, instance_count: 1 });
		}
		device.write_buffer(large_buffer, 0, &large_bytes, true);
		device.end_pass();
		device.delete_texture(texture);
		device.delete_render_target(target);
		device.delete_texture(color);
		device.delete_surface(surface);
		device.end_frame().expect("프레임");
		if frame % 100 == 99 {
			sample_list.push((metal.read_allocated_byte_count(), read_process_byte_count()));
		}
	}
	println!("백 프레임마다의 메모리 (Metal, 프로세스, MB): {:?}", sample_list.iter().map(|(metal_byte_count, process_byte_count)| (metal_byte_count >> 20, process_byte_count >> 20)).collect::<Vec<_>>());
	// 처음 이백 프레임은 덩어리와 캐시가 자리를 잡는다. 그 뒤로는 늘지 않는다. (운영체제가 재는 폭만 봐준다)
	// 잰 때에 몇 프레임이 겹쳐 도는지에 따라 4 MB 남짓 드나든다. 그래서 앞의 셋과 끝의 셋에서 가장 작은 것끼리 견준다.
	let read_lowest = |list: &[(usize, usize)]| (list.iter().map(|sample| sample.0).min().unwrap_or(0), list.iter().map(|sample| sample.1).min().unwrap_or(0));
	let (first, last) = (read_lowest(&sample_list[1..4]), read_lowest(&sample_list[7..]));
	assert!(last.0 <= first.0 + (1 << 20) && last.1 <= first.1 + (4 << 20), "{:?}", sample_list);
	assert_eq!(metal.read_resource_counts(), [0, 0, 2, 1, 0, 0, 1]);
	device.wait_idle();
}

//==============================================================================
/// 두 장치의 한도와 형식의 답. (엔진이 갈래를 나누는 것은 GL 과 같아야 한다)
//==============================================================================
#[test]
fn limits_and_format_supports_cover_opengl() {
	let opengl = gldevice::GlDevice::new(create_opengl());
	let metal = create_bare_metal();
	println!("GL {:?}\nMetal {:?}", opengl.get_limits(), metal.get_limits());
	let (left, right) = (opengl.get_limits(), metal.get_limits());
	assert!(right.maximum_texture_size >= left.maximum_texture_size && right.maximum_fragment_samplers >= left.maximum_fragment_samplers && right.maximum_color_attachments >= left.maximum_color_attachments && right.maximum_uniform_block_bytes >= left.maximum_uniform_block_bytes && right.maximum_sample_count >= left.maximum_sample_count);
	for format in [TextureFormat::R8Unorm, TextureFormat::R8Uint, TextureFormat::Rg16Uint, TextureFormat::Rgba16Uint, TextureFormat::Rgba8Unorm, TextureFormat::Rgba8UnormSrgb, TextureFormat::Rgb10A2Unorm, TextureFormat::Rgba16Float, TextureFormat::Rgba32Float, TextureFormat::Rgb8Unorm, TextureFormat::Rgb16Float, TextureFormat::Rgb32Float, TextureFormat::Depth16, TextureFormat::Depth24, TextureFormat::Depth24Stencil8] {
		let (left, right) = (opengl.read_format_support(format), metal.read_format_support(format));
		if left != right {
			println!("{:?}: GL {:?}, Metal {:?}", format, left, right);
		}
		for (is_left, is_right) in [(left.is_sampled, right.is_sampled), (left.is_filtered, right.is_filtered), (left.is_compare_filtered, right.is_compare_filtered), (left.is_render_target, right.is_render_target), (left.is_blended, right.is_blended)] {
			assert!(is_right || !is_left, "{:?}: GL {:?}, Metal {:?}", format, left, right);
		}
		assert!(left.sample_counts.iter().all(|sample_count| right.sample_counts.contains(sample_count)), "{:?}: GL {:?}, Metal {:?}", format, left, right);
	}
}
