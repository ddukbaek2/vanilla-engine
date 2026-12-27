//==============================================================================
//! 구운 MSL 을 진짜 Metal 로 확인하는 시험. (맥, 창 없음, swiftc 가 없으면 건너뜀)
//! - 엔진 짝 모두가 라이브러리로 지어지고 정점과 조각이 파이프라인으로 이어진다.
//! - 축과 자리의 약속(shaderpack.rs 머리말의 표)이 맞다: 같은 글과 같은 값을 GL 과 Metal 로 그려, 두 그림의 바이트를 첫 행부터 견준다. 채널마다 1 까지 봐준다. (반올림이 GPU 마다 다르다)
//!   Metal 쪽은 metalcheck.swift 가 그린다. 앞면의 방향만 반대로 걸고, 뷰포트와 텍스처의 줄 차례는 GL 과 같다.
//==============================================================================
#![cfg(target_os = "macos")]
mod common;

use common::opengl::{create_context, create_program};
use glow::HasContext;
use shaderbaker::bake::{bake_pairs, BakeOption, SourcePair};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use vanilla::graphicsdevice::shaderpack::{read_sha256, write_hash_text, ShaderComponent, ShaderPackPair, ShaderTarget, FRAGMENT_STAGE, VERTEX_STAGE};
use vanilla::graphicsdevice::UniformValue;

/// 그림의 한 변. (metalcheck.swift 의 imageSize)
const IMAGE_SIZE: i32 = 64;

/// 화면을 덮는 삼각형. (정점 버퍼 없이)
const FULLSCREEN_VERTEX_SOURCE: &str = "#version 300 es
out vec2 textureCoordinate;
void main() {
	vec2 position = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
	textureCoordinate = position;
	gl_Position = vec4(position * 2.0 - 1.0, 0.25, 1.0);
}
";

//==============================================================================
/// 유니폼 값 하나.
//==============================================================================
enum Value {
	Float(u8, Vec<f32>),
	Int(u8, Vec<i32>),
	Matrix3(Vec<f32>),
	Matrix4(Vec<f32>),
}

/// 장면이 읽는 텍스처.
enum Picture {
	/// 앞 장면의 그림.
	Scene(&'static str),
	/// 한 변과 바이트. (RGBA8, 첫 행부터)
	Flat(i32, Vec<u8>),
	/// 한 변과 면 여섯의 바이트. (+X, -X, +Y, -Y, +Z, -Z)
	Cube(i32, Vec<u8>),
}

//==============================================================================
/// 견줄 장면 하나.
//==============================================================================
struct Scene {
	name: &'static str,
	vertex_source: String,
	fragment_source: String,
	is_point: bool,
	count: i32,
	is_culled: bool,
	has_depth: bool,
	/// 속성의 이름, 형식(float2, float3, float4, uint4, int1), 시작 바이트.
	attribute_list: Vec<(&'static str, &'static str, i32)>,
	stride: i32,
	attribute_bytes: Vec<u8>,
	uniform_list: Vec<(&'static str, Value)>,
	picture_list: Vec<(&'static str, Picture)>,
}

impl Scene {
	//==============================================================================
	/// 화면을 덮는 장면. (조각만 다르다)
	//==============================================================================
	fn fullscreen(name: &'static str, fragment_source: &str) -> Scene {
		Scene {
			name,
			vertex_source: String::from(FULLSCREEN_VERTEX_SOURCE),
			fragment_source: String::from(fragment_source),
			is_point: false,
			count: 3,
			is_culled: false,
			has_depth: false,
			attribute_list: Vec::new(),
			stride: 0,
			attribute_bytes: Vec::new(),
			uniform_list: Vec::new(),
			picture_list: Vec::new(),
		}
	}
}

//==============================================================================
/// 감는 방향이 다른 두 삼각형과 겹친 삼각형의 정점 셰이더. (0 번은 왼쪽 시계 반대 방향, 1 번은 오른쪽 시계 방향, 위쪽으로 갈수록 좁다)
//==============================================================================
const TRIANGLES_VERTEX_SOURCE: &str = "#version 300 es
const vec2 CORNERS[6] = vec2[6](vec2(-0.9, -0.8), vec2(-0.1, -0.8), vec2(-0.5, 0.6), vec2(0.1, -0.8), vec2(0.5, 0.6), vec2(0.9, -0.8));
flat out int triangleIndex;
out float height;
void main() {
	vec2 corner = CORNERS[gl_VertexID % 6];
	triangleIndex = gl_VertexID / 3;
	height = corner.y;
	gl_Position = vec4(corner, 0.0, 1.0);
}
";

/// 깊이가 엇갈려 뚫고 지나가는 두 네모의 정점 셰이더. (원근으로 나누는 w 도 1 이 아니다)
const CROSSING_VERTEX_SOURCE: &str = "#version 300 es
flat out int quadIndex;
void main() {
	int corner = int[6](0, 1, 2, 2, 1, 3)[gl_VertexID % 6];
	quadIndex = gl_VertexID / 6;
	vec2 position = vec2(float(corner & 1), float(corner >> 1)) * 1.8 - 0.9;
	float depth = quadIndex == 0 ? position.y * 0.9 : -position.x * 0.7;
	float scale = 1.0 + float(corner & 1);
	gl_Position = vec4(position, depth, 1.0) * scale;
}
";

/// 유니폼의 꼴을 모두 읽는 조각 셰이더. (화소의 x 번째 값을 색으로 낸다, 값은 모두 255 아래의 정수)
/// - 배열을 고리로 0 으로 채우고 시작하지 않는다. M2 Pro 의 맥 27.2 에서 Metal 컴파일러가 그 뒤의 쓰기를 버린다. (MSL 은 맞고, 셰이더 검사를 켜면 바른 그림이 나온다)
const UNIFORM_FRAGMENT_SOURCE: &str = "#version 300 es
precision highp float;
precision highp int;
struct Light {
	vec3 color;
	float range;
	bool isOn;
	float weights[2];
};
uniform float scalarValue;
uniform vec2 pairValue;
uniform bool isFirst;
uniform vec3 tripleValue;
uniform bvec2 flagPair;
uniform vec4 quadValue;
uniform float scalarList[3];
uniform vec2 pairList[3];
uniform vec3 tripleList[2];
uniform vec4 quadList[2];
uniform int integerValue;
uniform ivec3 integerTriple;
uniform ivec2 integerPairList[2];
uniform mat3 normalMatrix;
uniform mat4 viewMatrix;
uniform mat3 normalMatrixList[2];
uniform Light lights[2];
in float vertexSum;
out vec4 outputColor;
void main() {
	float values[38];
	values[0] = scalarValue;
	values[1] = pairValue.x;
	values[2] = pairValue.y;
	values[3] = isFirst ? 200.0 : 100.0;
	values[4] = tripleValue.z;
	values[5] = flagPair.x ? 201.0 : 101.0;
	values[6] = flagPair.y ? 202.0 : 102.0;
	values[7] = quadValue.w;
	for (int index = 0; index < 3; index++) {
		values[8 + index] = scalarList[index];
		values[11 + index] = pairList[index].y;
		values[14 + index] = normalMatrix[index][2 - index];
	}
	for (int index = 0; index < 2; index++) {
		values[17 + index] = tripleList[index].z;
		values[19 + index] = quadList[index].x;
		values[21 + index] = float(integerPairList[index].y);
		values[23 + index] = normalMatrixList[index][1].z;
		values[25 + index] = lights[index].color.y;
		values[27 + index] = lights[index].range;
		values[29 + index] = lights[index].isOn ? 203.0 : 103.0;
		values[31 + index] = lights[index].weights[1];
	}
	values[33] = float(integerValue);
	values[34] = float(integerTriple.z);
	values[35] = viewMatrix[3].x;
	values[36] = viewMatrix[0].w;
	values[37] = vertexSum;
	outputColor = vec4(vec3(values[min(int(gl_FragCoord.x), 37)] / 255.0), 1.0);
}
";

/// 조각도 읽는 유니폼을 다른 차례로 선언한 정점 셰이더. (두 블록의 자리가 다르다)
const UNIFORM_VERTEX_SOURCE: &str = "#version 300 es
uniform mat4 offsetMatrix;
uniform vec3 tripleValue;
uniform float scalarList[3];
uniform float scalarValue;
out float vertexSum;
void main() {
	vec2 position = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
	vertexSum = tripleValue.x + scalarList[2] + scalarValue + offsetMatrix[2].y;
	gl_Position = vec4(position * 2.0 - 1.0, 0.0, 1.0);
}
";

/// 속성과 단계 사이 값의 꼴을 모두 쓰는 셰이더. (행렬 속성, 정수 속성, 행렬과 배열로 넘기기, 읽지 않는 것이 가운데 있다)
const VARYING_VERTEX_SOURCE: &str = "#version 300 es
in vec2 vertexPosition;
in vec4 unusedColor;
in mat4 instanceMatrix;
in uvec4 vertexJoints;
in int vertexNumber;
out vec3 unusedVarying;
out mat3 frame;
out vec4 unusedMiddle;
flat out ivec2 numbers;
out vec2 coordinateList[2];
void main() {
	unusedVarying = vec3(1.0);
	unusedMiddle = vec4(vertexPosition, 0.0, 0.0);
	frame = mat3(vec3(vertexPosition, 0.1), vec3(0.2, vertexPosition), vec3(0.3, 0.4, 0.5));
	numbers = ivec2(int(vertexJoints.z), vertexNumber);
	coordinateList[0] = vertexPosition * 0.5 + 0.5;
	coordinateList[1] = vec2(float(vertexJoints.y), 7.0) / 16.0;
	gl_Position = instanceMatrix * vec4(vertexPosition, 0.0, 1.0);
}
";
const VARYING_FRAGMENT_SOURCE: &str = "#version 300 es
precision highp float;
flat in ivec2 numbers;
in vec2 coordinateList[2];
in mat3 frame;
out vec4 outputColor;
void main() {
	int column = int(gl_FragCoord.x) / 16;
	outputColor = column == 0 ? vec4(coordinateList[0], coordinateList[1])
		: column == 1 ? vec4(abs(frame[0]), 1.0)
		: column == 2 ? vec4(abs(frame[1]), float(numbers.y) / 8.0)
		: vec4(frame[2], float(numbers.x) / 32.0);
}
";

//==============================================================================
/// f32 들을 바이트로.
//==============================================================================
fn write_floats(value_list: &[f32]) -> Vec<u8> {
	value_list.iter().flat_map(|value| value.to_le_bytes()).collect()
}

//==============================================================================
/// 한 변이 size 인 그림의 바이트. (텍셀마다 다른 색, seed 로 그림마다 다르게)
//==============================================================================
fn create_picture_bytes(size: i32, seed: i32) -> Vec<u8> {
	(0..size * size).flat_map(|index| [(index % size * 200 / size + seed) as u8, (index / size * 200 / size + seed) as u8, (index * 7 + seed * 31) as u8, 255]).collect()
}

//==============================================================================
/// 견줄 장면들.
//==============================================================================
fn create_scenes() -> Vec<Scene> {
	let fragment_header = "#version 300 es\nprecision highp float;\nin vec2 textureCoordinate;\nout vec4 outputColor;\n";
	let mut vertex_bytes = Vec::new();
	for (index, position) in [[-1.0f32, -1.0], [1.0, -1.0], [-1.0, 1.0], [-1.0, 1.0], [1.0, -1.0], [1.0, 1.0]].iter().enumerate() {
		vertex_bytes.extend(write_floats(position));
		// 왼쪽 위로 조금 옮기는 행렬.
		vertex_bytes.extend(write_floats(&[0.8, 0.0, 0.0, 0.0, 0.0, 0.7, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, -0.1, 0.2, 0.0, 1.0]));
		for joint in [1u32, 5, 9 + (index as u32) / 3, 0] {
			vertex_bytes.extend(joint.to_le_bytes());
		}
		vertex_bytes.extend((3 + (index as i32) / 3).to_le_bytes());
	}
	let numbers = |start: i32, count: i32| (start..start + count).map(|value| value as f32).collect::<Vec<f32>>();
	vec![
		Scene::fullscreen("fragcoord", &format!("{}void main() {{\n\toutputColor = vec4(gl_FragCoord.xy / 64.0, gl_FragCoord.z, gl_FragCoord.w * 0.5);\n}}\n", fragment_header)),
		Scene::fullscreen("derivative", &format!("{}void main() {{\n\tvec2 slope = textureCoordinate * textureCoordinate;\n\toutputColor = vec4(0.5 + dFdx(slope.x) * 8.0, 0.5 + dFdy(slope.y) * 8.0, 0.5 + dFdy(-slope.y) * 8.0, fwidth(slope.y) * 8.0);\n}}\n", fragment_header)),
		Scene {
			vertex_source: String::from(TRIANGLES_VERTEX_SOURCE),
			count: 6,
			..Scene::fullscreen("facing", "#version 300 es\nprecision highp float;\nflat in int triangleIndex;\nin float height;\nout vec4 outputColor;\nvoid main() {\n\toutputColor = vec4(gl_FrontFacing ? 1.0 : 0.25, float(triangleIndex + 1) * 0.25, height * 0.5 + 0.5, 1.0);\n}\n")
		},
		Scene {
			vertex_source: String::from(TRIANGLES_VERTEX_SOURCE),
			count: 6,
			is_culled: true,
			..Scene::fullscreen("culling", "#version 300 es\nprecision highp float;\nflat in int triangleIndex;\nin float height;\nout vec4 outputColor;\nvoid main() {\n\tif (height > 0.3) {\n\t\tdiscard;\n\t}\n\toutputColor = vec4(gl_FrontFacing ? 1.0 : 0.25, float(triangleIndex + 1) * 0.25, height * 0.5 + 0.5, 1.0);\n}\n")
		},
		Scene {
			vertex_source: String::from("#version 300 es\nvoid main() {\n\tgl_PointSize = 16.0;\n\tgl_Position = vec4(float(gl_VertexID) * 0.75 - 0.75, float(gl_VertexID) * 0.5 - 0.5, 0.0, 1.0);\n}\n"),
			is_point: true,
			..Scene::fullscreen("points", "#version 300 es\nprecision highp float;\nout vec4 outputColor;\nvoid main() {\n\toutputColor = vec4(gl_PointCoord, gl_PointCoord.y > 0.75 ? 1.0 : 0.0, 1.0);\n}\n")
		},
		Scene {
			vertex_source: String::from(CROSSING_VERTEX_SOURCE),
			count: 12,
			has_depth: true,
			..Scene::fullscreen("depth", "#version 300 es\nprecision highp float;\nflat in int quadIndex;\nout vec4 outputColor;\nvoid main() {\n\toutputColor = vec4(gl_FragCoord.z, float(quadIndex), gl_FragCoord.w, 1.0);\n}\n")
		},
		Scene {
			vertex_source: String::from(CROSSING_VERTEX_SOURCE),
			count: 12,
			has_depth: true,
			..Scene::fullscreen("fragdepth", "#version 300 es\nprecision highp float;\nflat in int quadIndex;\nout vec4 outputColor;\nvoid main() {\n\tgl_FragDepth = quadIndex == 0 ? 0.5 : gl_FragCoord.y / 64.0;\n\toutputColor = vec4(gl_FragCoord.z, float(quadIndex), 0.0, 1.0);\n}\n")
		},
		Scene {
			picture_list: vec![("smallTexture", Picture::Flat(4, create_picture_bytes(4, 10))), ("previousPicture", Picture::Scene("facing"))],
			..Scene::fullscreen("texture", &format!("{}uniform sampler2D previousPicture;\nuniform sampler2D smallTexture;\nvoid main() {{\n\tvec4 sampled = texture(smallTexture, textureCoordinate * 2.0);\n\tvec4 fetched = texelFetch(smallTexture, ivec2(gl_FragCoord.xy) / 16, 0);\n\tvec4 previous = texture(previousPicture, textureCoordinate);\n\toutputColor = textureCoordinate.x < 0.25 ? sampled : textureCoordinate.x < 0.5 ? fetched : previous;\n}}\n", fragment_header))
		},
		Scene {
			picture_list: vec![("skyTexture", Picture::Cube(4, (0..6).flat_map(|face| create_picture_bytes(4, face * 8)).collect()))],
			..Scene::fullscreen("cube", &format!("{}uniform samplerCube skyTexture;\nvoid main() {{\n\tint face = int(gl_FragCoord.x) / 11;\n\tvec2 place = fract(vec2(gl_FragCoord.x / 11.0, gl_FragCoord.y / 64.0)) * 1.8 - 0.9;\n\tvec3 direction = face == 0 ? vec3(1.0, place) : face == 1 ? vec3(-1.0, place) : face == 2 ? vec3(place.x, 1.0, place.y) : face == 3 ? vec3(place.x, -1.0, place.y) : face == 4 ? vec3(place, 1.0) : vec3(place, -1.0);\n\toutputColor = texture(skyTexture, direction);\n}}\n", fragment_header))
		},
		Scene {
			vertex_source: String::from(UNIFORM_VERTEX_SOURCE),
			uniform_list: vec![
				("scalarValue", Value::Float(1, vec![11.0])),
				("pairValue", Value::Float(2, vec![12.0, 13.0])),
				("isFirst", Value::Int(1, vec![5])),
				("tripleValue", Value::Float(3, vec![14.0, 15.0, 16.0])),
				("flagPair", Value::Int(2, vec![0, 1])),
				("quadValue", Value::Float(4, vec![17.0, 18.0, 19.0, 20.0])),
				("scalarList", Value::Float(1, vec![21.0, 22.0])),
				("scalarList[2]", Value::Float(1, vec![23.0])),
				("pairList[0]", Value::Float(2, numbers(24, 6))),
				("tripleList", Value::Float(3, numbers(30, 6))),
				("quadList[1]", Value::Float(4, numbers(40, 4))),
				("integerValue", Value::Int(1, vec![45])),
				("integerTriple", Value::Int(3, vec![46, 47, 48])),
				("integerPairList", Value::Int(2, vec![49, 50, 51, 52])),
				("normalMatrix", Value::Matrix3(numbers(60, 9))),
				("viewMatrix", Value::Matrix4(numbers(70, 16))),
				("normalMatrixList", Value::Matrix3(numbers(90, 18))),
				("offsetMatrix", Value::Matrix4(numbers(1, 16))),
				("lights[0].color", Value::Float(3, vec![110.0, 111.0, 112.0])),
				("lights[1].color", Value::Float(3, vec![113.0, 114.0, 115.0])),
				("lights[0].range", Value::Float(1, vec![116.0])),
				("lights[1].range", Value::Float(1, vec![117.0])),
				("lights[1].isOn", Value::Float(1, vec![0.5])),
				("lights[0].weights", Value::Float(1, vec![118.0, 119.0])),
				("lights[1].weights[1]", Value::Float(1, vec![120.0])),
			],
			..Scene::fullscreen("uniforms", UNIFORM_FRAGMENT_SOURCE)
		},
		Scene {
			vertex_source: String::from(VARYING_VERTEX_SOURCE),
			count: 6,
			attribute_list: vec![("vertexPosition", "float2", 0), ("instanceMatrix", "float4", 8), ("vertexJoints", "uint4", 72), ("vertexNumber", "int1", 88)],
			stride: 92,
			attribute_bytes: vertex_bytes,
			..Scene::fullscreen("varyings", VARYING_FRAGMENT_SOURCE)
		},
	]
}

//==============================================================================
/// GL 로 장면 하나 그리기. (앞면은 시계 반대 방향, 깊이는 -1 ~ 1, 그림은 첫 행이 아래)
//==============================================================================
fn draw_with_gl(gl: &glow::Context, scene: &Scene, picture_table: &mut Vec<(&'static str, glow::Texture)>) -> Vec<u8> {
	let program = create_program(gl, &[scene.vertex_source.clone(), scene.fragment_source.clone()]).unwrap_or_else(|error_message| panic!("{}: {}", scene.name, error_message));
	unsafe {
		let picture = gl.create_texture().expect("그림");
		gl.active_texture(glow::TEXTURE0);
		gl.bind_texture(glow::TEXTURE_2D, Some(picture));
		gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, IMAGE_SIZE, IMAGE_SIZE, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
		for parameter in [glow::TEXTURE_MIN_FILTER, glow::TEXTURE_MAG_FILTER] {
			gl.tex_parameter_i32(glow::TEXTURE_2D, parameter, glow::NEAREST as i32);
		}
		let depth_buffer = gl.create_renderbuffer().expect("깊이");
		gl.bind_renderbuffer(glow::RENDERBUFFER, Some(depth_buffer));
		gl.renderbuffer_storage(glow::RENDERBUFFER, glow::DEPTH_COMPONENT32F, IMAGE_SIZE, IMAGE_SIZE);
		let framebuffer = gl.create_framebuffer().expect("판");
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(picture), 0);
		gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::RENDERBUFFER, Some(depth_buffer));
		gl.viewport(0, 0, IMAGE_SIZE, IMAGE_SIZE);
		gl.clear_color(0.0, 0.0, 0.0, 0.0);
		gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
		let set_enabled = |capability: u32, is_enabled: bool| if is_enabled { gl.enable(capability) } else { gl.disable(capability) };
		set_enabled(glow::DEPTH_TEST, scene.has_depth);
		set_enabled(glow::CULL_FACE, scene.is_culled);
		gl.enable(glow::PROGRAM_POINT_SIZE);
		let vertex_array = gl.create_vertex_array().expect("정점 묶음");
		gl.bind_vertex_array(Some(vertex_array));
		if scene.stride > 0 {
			let buffer = gl.create_buffer().expect("버퍼");
			gl.bind_buffer(glow::ARRAY_BUFFER, Some(buffer));
			gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &scene.attribute_bytes, glow::STATIC_DRAW);
			for (name, format, offset) in &scene.attribute_list {
				let location = gl.get_attrib_location(program, name).expect(name);
				let column_count = if *name == "instanceMatrix" { 4 } else { 1 };
				for column in 0..column_count {
					gl.enable_vertex_attrib_array(location + column);
					match *format {
						"uint4" => gl.vertex_attrib_pointer_i32(location, 4, glow::UNSIGNED_INT, scene.stride, *offset),
						"int1" => gl.vertex_attrib_pointer_i32(location, 1, glow::INT, scene.stride, *offset),
						_ => gl.vertex_attrib_pointer_f32(location + column, format[5..].parse().expect("성분 수"), glow::FLOAT, false, scene.stride, *offset + column as i32 * 16),
					}
				}
			}
		}
		gl.use_program(Some(program));
		for (name, value) in &scene.uniform_list {
			let location = gl.get_uniform_location(program, name).expect(name);
			match value {
				Value::Float(1, values) => gl.uniform_1_f32_slice(Some(&location), values),
				Value::Float(2, values) => gl.uniform_2_f32_slice(Some(&location), values),
				Value::Float(3, values) => gl.uniform_3_f32_slice(Some(&location), values),
				Value::Float(_, values) => gl.uniform_4_f32_slice(Some(&location), values),
				Value::Int(1, values) => gl.uniform_1_i32_slice(Some(&location), values),
				Value::Int(2, values) => gl.uniform_2_i32_slice(Some(&location), values),
				Value::Int(3, values) => gl.uniform_3_i32_slice(Some(&location), values),
				Value::Int(_, values) => gl.uniform_4_i32_slice(Some(&location), values),
				Value::Matrix3(values) => gl.uniform_matrix_3_f32_slice(Some(&location), false, values),
				Value::Matrix4(values) => gl.uniform_matrix_4_f32_slice(Some(&location), false, values),
			}
		}
		for (texture_unit, (name, source)) in scene.picture_list.iter().enumerate() {
			gl.active_texture(glow::TEXTURE0 + texture_unit as u32);
			gl.uniform_1_i32(Some(&gl.get_uniform_location(program, name).expect(name)), texture_unit as i32);
			let upload = |target: u32, size: i32, bytes: &[u8]| gl.tex_image_2d(target, 0, glow::RGBA8 as i32, size, size, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(bytes)));
			let target = match source {
				Picture::Scene(scene_name) => {
					gl.bind_texture(glow::TEXTURE_2D, Some(picture_table.iter().find(|(name, _)| name == scene_name).expect(scene_name).1));
					glow::TEXTURE_2D
				}
				Picture::Flat(size, bytes) => {
					gl.bind_texture(glow::TEXTURE_2D, Some(gl.create_texture().expect("텍스처")));
					upload(glow::TEXTURE_2D, *size, bytes);
					glow::TEXTURE_2D
				}
				Picture::Cube(size, bytes) => {
					gl.bind_texture(glow::TEXTURE_CUBE_MAP, Some(gl.create_texture().expect("큐브")));
					for (face, face_bytes) in (0..).zip(bytes.chunks_exact((size * size * 4) as usize)) {
						upload(glow::TEXTURE_CUBE_MAP_POSITIVE_X + face, *size, face_bytes);
					}
					glow::TEXTURE_CUBE_MAP
				}
			};
			for (parameter, value) in [(glow::TEXTURE_MIN_FILTER, glow::NEAREST), (glow::TEXTURE_MAG_FILTER, glow::NEAREST), (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE), (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE)] {
				gl.tex_parameter_i32(target, parameter, value as i32);
			}
		}
		gl.draw_arrays(if scene.is_point { glow::POINTS } else { glow::TRIANGLES }, 0, scene.count);
		let mut bytes = vec![0; (IMAGE_SIZE * IMAGE_SIZE * 4) as usize];
		gl.read_pixels(0, 0, IMAGE_SIZE, IMAGE_SIZE, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut bytes)));
		assert_eq!(gl.get_error(), glow::NO_ERROR, "{}: GL 오류", scene.name);
		picture_table.push((scene.name, picture));
		bytes
	}
}

//==============================================================================
/// 장면 하나를 metalcheck 가 읽을 파일들로 쓰기. (자리는 모두 되비추기 자료에서)
//==============================================================================
fn write_scene(folder: &Path, scene: &Scene, pair: &ShaderPackPair) {
	let reflection = &pair.reflection;
	let write = |extension: &str, bytes: &[u8]| std::fs::write(folder.join(format!("{}.{}", scene.name, extension)), bytes).expect("장면 쓰기");
	write("vert.msl", &pair.code_list[0].vertex);
	write("frag.msl", &pair.code_list[0].fragment);
	let mut line_list = vec![format!("topology {}", if scene.is_point { "point" } else { "triangle" }), format!("count {}", scene.count)];
	if scene.is_culled {
		line_list.push(String::from("cull"));
	}
	if scene.has_depth {
		line_list.push(String::from("depth"));
	}
	if scene.stride > 0 {
		line_list.push(format!("stride {}", scene.stride));
		write("attributes", &scene.attribute_bytes);
	}
	for (name, format, offset) in &scene.attribute_list {
		let attribute = reflection.attributes.iter().find(|attribute| attribute.name == *name).expect(name);
		for column in 0..u32::from(attribute.value_type.column_count) {
			line_list.push(format!("attribute {} {} {}", attribute.location + column, format, offset + column as i32 * 16));
		}
	}
	let mut block_bytes = reflection.loose_blocks.map(|block| vec![0; block.map_or(0, |block| block.byte_count as usize)]);
	for (name, value) in &scene.uniform_list {
		let [vertex_bytes, fragment_bytes] = &mut block_bytes;
		let value = match value {
			Value::Float(count, values) => UniformValue::Float(*count, values),
			Value::Int(count, values) => UniformValue::Int(*count, values),
			Value::Matrix3(values) => UniformValue::Matrix3(values),
			Value::Matrix4(values) => UniformValue::Matrix4(values),
		};
		let is_written = reflection.write_uniform([vertex_bytes, fragment_bytes], reflection.find_uniform(name).expect(name), value);
		assert!(is_written.contains(&true), "{}: {} 를 쓰지 못했다", scene.name, name);
	}
	for (stage, extension) in [(VERTEX_STAGE, "vert.uniform"), (FRAGMENT_STAGE, "frag.uniform")] {
		if !block_bytes[stage].is_empty() {
			write(extension, &block_bytes[stage]);
		}
	}
	for (name, source) in &scene.picture_list {
		let slot = reflection.samplers.iter().find(|sampler| sampler.name == *name).and_then(|sampler| sampler.slots[FRAGMENT_STAGE]).expect(name);
		let (shape, size, bytes) = match source {
			Picture::Scene(scene_name) => {
				line_list.push(format!("picture {} {}", slot, scene_name));
				continue;
			}
			Picture::Flat(size, bytes) => ("flat", size, bytes),
			Picture::Cube(size, bytes) => ("cube", size, bytes),
		};
		write(&format!("{}.texture", name), bytes);
		line_list.push(format!("texture {} {} {} {}.{}.texture", slot, shape, size, scene.name, name));
	}
	write("scene", line_list.join("\n").as_bytes());
}

//==============================================================================
/// metalcheck.swift 짓기. (글의 해시로 이름을 지어, 고치지 않았으면 다음에도 다시 쓴다. swiftc 가 없으면 건너뛴다고 적고 None)
//==============================================================================
fn build_metal_check() -> Option<PathBuf> {
	static PROGRAM_PATH: OnceLock<Option<PathBuf>> = OnceLock::new();
	PROGRAM_PATH.get_or_init(|| {
		let source_hash = write_hash_text(&read_sha256(include_bytes!("metalcheck.swift")));
		let program_path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("metalcheck-{}", &source_hash[..16]));
		if program_path.exists() {
			return Some(program_path);
		}
		if !Command::new("xcrun").args(["--find", "swiftc"]).output().is_ok_and(|output| output.status.success()) {
			common::skip("swiftc 가 없다. (xcode-select --install)");
			return None;
		}
		// 다른 이름으로 다 지은 뒤 바꾼다. (여러 프로세스가 같이 지을 수 있다)
		let building_path = program_path.with_extension(std::process::id().to_string());
		let output = Command::new("xcrun").args(["swiftc", "-O", concat!(env!("CARGO_MANIFEST_DIR"), "/tests/metalcheck.swift"), "-o"]).arg(&building_path).output().expect("swiftc 부르기");
		assert!(output.status.success(), "metalcheck.swift 를 짓지 못했다.\n{}", String::from_utf8_lossy(&output.stderr));
		std::fs::rename(&building_path, &program_path).expect("이름 바꾸기");
		Some(program_path)
	}).clone()
}

//==============================================================================
/// 시험마다의 빈 폴더. (빌드 폴더를 여러 작업 사본이 같이 쓸 수 있어 프로세스마다 다르다)
//==============================================================================
fn create_folder(name: &str) -> PathBuf {
	let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("metal-{}-{}", name, std::process::id()));
	std::fs::create_dir_all(&folder).expect("폴더");
	folder
}

//==============================================================================
/// metalcheck 부르기. (표준 출력의 글)
//==============================================================================
fn run_metal_check(program_path: &Path, argument_list: &[&str], folder: &Path) -> String {
	// Metal 의 API 검사 층을 켠다. (잘못 건 자원이면 그 자리에서 멈춘다)
	let output = Command::new(program_path).arg(argument_list[0]).arg(folder).args(&argument_list[1..]).env("MTL_DEBUG_LAYER", "1").output().expect("metalcheck 부르기");
	let text = String::from_utf8_lossy(&output.stdout).into_owned();
	assert!(output.status.success(), "metalcheck 가 실패했다.\n{}{}", text, String::from_utf8_lossy(&output.stderr));
	text
}

//==============================================================================
/// 엔진 짝 모두의 MSL 이 라이브러리로 지어지고 파이프라인으로 이어진다. 미리 컴파일한 metallib 도 모두 읽히고 이어진다.
//==============================================================================
#[test]
fn engine_pairs_build_metal_pipelines() {
	let Some(toolchain) = common::find_metal_toolchain() else {
		return;
	};
	let Some(program_path) = build_metal_check() else {
		return;
	};
	let Some(pair_list) = common::read_engine_pairs() else {
		return;
	};
	let result = bake_pairs(&toolchain, &pair_list, &BakeOption::new(&[ShaderTarget::Msl, ShaderTarget::Metallib], common::get_thread_count()));
	assert_eq!(result.failure_list.iter().map(|failure| failure.name.as_str()).collect::<Vec<_>>(), common::UNBUILDABLE_NAME_LIST);
	let folder = create_folder("pairs");
	let write = |pair: &ShaderPackPair, extension: &str, bytes: &[u8]| std::fs::write(folder.join(format!("{}.{}", pair.name, extension)), bytes).expect("쓰기");
	for pair in &result.pair_list {
		write(pair, "vert.msl", &pair.code_list[0].vertex);
		write(pair, "frag.msl", &pair.code_list[0].fragment);
		let output_list: Vec<String> = pair.reflection.outputs.iter().map(|output| format!("{} {}", output.location, match output.value_type.component {
			ShaderComponent::Uint => "uint",
			ShaderComponent::Int => "int",
			_ => "float",
		})).collect();
		write(pair, "outputs", output_list.join("\n").as_bytes());
	}
	for form_name in ["글", "metallib"] {
		if form_name == "metallib" {
			for pair in &result.pair_list {
				write(pair, "vert.metallib", &pair.code_list[1].vertex);
				write(pair, "frag.metallib", &pair.code_list[1].fragment);
			}
		}
		let text = run_metal_check(&program_path, &["check"], &folder);
		let failed_list: Vec<&str> = text.lines().filter(|line| line.starts_with("failed")).collect();
		assert!(failed_list.is_empty(), "{}: {} 짝을 Metal 이 받지 않는다.\n{}", form_name, failed_list.len(), failed_list.join("\n"));
		assert_eq!(text.lines().filter(|line| line.starts_with("ok")).count(), result.pair_list.len());
		for line in text.lines().filter(|line| line.starts_with("device") || line.starts_with("time")) {
			eprintln!("{}: {}", form_name, line);
		}
	}
	std::fs::remove_dir_all(&folder).expect("치우기");
}

//==============================================================================
/// 같은 장면을 GL 과 Metal 로 그린 그림이 같다. (축, 깊이, 면, 점, 텍스처의 줄 차례, 유니폼의 자리, 속성과 단계 사이의 값)
//==============================================================================
#[test]
fn scenes_match_gl() {
	let Some(toolchain) = common::find_toolchain() else {
		return;
	};
	let Some(program_path) = build_metal_check() else {
		return;
	};
	let scene_list = create_scenes();
	let pair_list: Vec<SourcePair> = scene_list.iter().map(|scene| {
		let sources = [scene.vertex_source.clone(), scene.fragment_source.clone()];
		let hashes = [read_sha256(sources[0].as_bytes()), read_sha256(sources[1].as_bytes())];
		SourcePair { name: String::from(scene.name), sources, hashes, is_unbuilt: false }
	}).collect();
	let result = bake_pairs(&toolchain, &pair_list, &BakeOption::new(&[ShaderTarget::Msl], common::get_thread_count()));
	assert!(result.failure_list.is_empty(), "{:?}", result.failure_list);
	let folder = create_folder("scenes");
	for (scene, pair) in scene_list.iter().zip(&result.pair_list) {
		write_scene(&folder, scene, pair);
	}
	let argument_list: Vec<&str> = std::iter::once("draw").chain(scene_list.iter().map(|scene| scene.name)).collect();
	run_metal_check(&program_path, &argument_list, &folder);
	let gl = create_context();
	let mut picture_table = Vec::new();
	let mut difference_list = Vec::new();
	for scene in &scene_list {
		let gl_bytes = draw_with_gl(&gl, scene, &mut picture_table);
		let metal_bytes = std::fs::read(folder.join(format!("{}.raw", scene.name))).expect("Metal 의 그림");
		assert!(gl_bytes.chunks_exact(4).any(|pixel| pixel != &gl_bytes[..4]), "{}: 빈 그림이다", scene.name);
		let different_list: Vec<usize> = (0..gl_bytes.len() / 4).filter(|index| (0..4).any(|channel| gl_bytes[index * 4 + channel].abs_diff(metal_bytes[index * 4 + channel]) > 1)).collect();
		eprintln!("{}: 다른 화소 {}", scene.name, different_list.len());
		if let Some(first) = different_list.first() {
			let read_pixel = |bytes: &[u8]| bytes[first * 4..first * 4 + 4].to_vec();
			difference_list.push(format!("{}: {} 화소가 다르다. 첫 자리 ({}, {}) GL {:?} Metal {:?}", scene.name, different_list.len(), *first as i32 % IMAGE_SIZE, *first as i32 / IMAGE_SIZE, read_pixel(&gl_bytes), read_pixel(&metal_bytes)));
		}
	}
	assert!(difference_list.is_empty(), "{}", difference_list.join("\n"));
	std::fs::remove_dir_all(&folder).expect("치우기");
}
