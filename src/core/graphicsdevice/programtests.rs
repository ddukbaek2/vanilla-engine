//==============================================================================
//! 그래픽 장치의 셰이더 프로그램 시험. (맥, 창 없는 진짜 GL 컨텍스트, GlContext 의 앞단 함수와 ShaderProgram 으로 부른다)
//! - 바로 짓기와 맡기기가 같은 프로그램과 같은 오류 글을 주고, 짓지 못하거나 지우면 GL 객체가 남지 않는지 본다.
//! - 맡긴 채 지우기와 쓰는 중에 지우기, 유니폼 블록 잇기, 정점 속성의 자리와 정수 속성을 본다.
//! - UniformValue 의 꼴마다 장치로 쓴 값과 GlContext 의 uniform_* 로 쓴 값을 되읽어 견준다. (낱개, 배열, 배열의 가운데 원소, 샘플러)
//! - 상태 캐시가 짓지 못한 프로그램과 아직 끝내지 않은 프로그램을 쓰는 프로그램으로 기억하지 않는지 본다. 부를 때마다 상태 캐시의 기억을 진짜 GL 과 견준다. (glstatecache 의 검사 모드)
//! - 뒤에서 짓는 기기의 끝났는지 묻기와 컨텍스트를 잃은 뒤의 표는 가짜 GL 로 gldevice.rs 의 시험이 본다.
//==============================================================================
use crate::core::glcontext::GlContext;
use crate::core::glstatecache;
use crate::core::graphic::GlProgram;
use crate::core::graphicsdevice::*;
use crate::core::shaderprogram::{ShaderProgram, JOINT_BLOCK_BINDING};
use glow::HasContext;
use std::num::NonZeroU32;
use std::rc::Rc;

/// 뼈 블록과 시험 블록을 쓰고 정점 속성이 넷인 정점 셰이더. (정수 속성 둘)
const VERTEX_SOURCE: &str = "#version 300 es
in vec2 vertexPosition;
in vec4 vertexColor;
in uvec4 vertexJoints;
in int vertexNumber;
layout(std140) uniform JointBlock {
	mat4 jointMatrices[4];
};
layout(std140) uniform TestBlock {
	vec4 testOffset;
};
out vec4 varyingColor;
void main() {
	varyingColor = vertexColor * float(vertexNumber);
	gl_Position = jointMatrices[vertexJoints.x] * vec4(vertexPosition, 0.0, 1.0) + testOffset;
}
";
const FRAGMENT_SOURCE: &str = "#version 300 es
precision highp float;
in vec4 varyingColor;
uniform vec4 mainColor;
out vec4 outputColor;
void main() {
	outputColor = varyingColor * mainColor;
}
";
/// 없는 이름을 쓰는 셰이더.
const BROKEN_SOURCE: &str = "#version 300 es
precision highp float;
out vec4 outputColor;
void main() {
	outputColor = missingValue;
}
";
/// 정점 셰이더가 쓰지 않는 값을 읽는 조각 셰이더. (링크가 실패한다)
const UNLINKED_FRAGMENT_SOURCE: &str = "#version 300 es
precision highp float;
in vec3 missingVarying;
out vec4 outputColor;
void main() {
	outputColor = vec4(missingVarying, 1.0);
}
";
/// 유니폼의 꼴을 모두 쓰는 조각 셰이더.
const UNIFORM_FRAGMENT_SOURCE: &str = "#version 300 es
precision highp float;
uniform float floatOne;
uniform vec2 floatTwo;
uniform vec3 floatThree;
uniform vec4 floatFour;
uniform float floatOneList[3];
uniform vec2 floatTwoList[3];
uniform vec3 floatThreeList[3];
uniform vec4 floatFourList[3];
uniform int intOne;
uniform ivec2 intTwo;
uniform ivec3 intThree;
uniform ivec4 intFour;
uniform int intOneList[3];
uniform ivec2 intTwoList[3];
uniform ivec3 intThreeList[3];
uniform ivec4 intFourList[3];
uniform uint uintOne;
uniform uvec2 uintTwo;
uniform uvec3 uintThree;
uniform uvec4 uintFour;
uniform uvec2 uintTwoList[3];
uniform mat3 matrixThree;
uniform mat4 matrixFour;
uniform mat3 matrixThreeList[2];
uniform mat4 matrixFourList[2];
uniform sampler2D mainTexture;
out vec4 outputColor;
void main() {
	vec4 sum = floatFour + vec4(floatThree, floatOne) + vec4(floatTwo, 0.0, 0.0) + vec4(intFour) + vec4(ivec4(intThree, intOne)) + vec4(vec2(intTwo), 0.0, 0.0) + vec4(uintFour) + vec4(uvec4(uintThree, uintOne)) + vec4(vec2(uintTwo), 0.0, 0.0);
	for (int index = 0; index < 3; index++) {
		sum += floatFourList[index] + vec4(floatThreeList[index], floatOneList[index]) + vec4(floatTwoList[index], 0.0, 0.0);
		sum += vec4(intFourList[index]) + vec4(ivec4(intThreeList[index], intOneList[index])) + vec4(vec2(intTwoList[index]) + vec2(uintTwoList[index]), 0.0, 0.0);
	}
	sum += matrixFour * sum + vec4(matrixThree * sum.xyz, 0.0);
	sum += matrixFourList[0] * sum + matrixFourList[1] * sum + vec4(matrixThreeList[0] * sum.xyz + matrixThreeList[1] * sum.xyz, 0.0);
	outputColor = sum + texture(mainTexture, sum.xy);
}
";
const PLAIN_VERTEX_SOURCE: &str = "#version 300 es
void main() {
	gl_Position = vec4(0.0, 0.0, 0.0, 1.0);
}
";
/// 이름과 자리.
const ATTRIBUTE_LOCATION_LIST: [(&str, u32); 2] = [("vertexPosition", 2), ("vertexJoints", 5)];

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
/// 살아 있는 셰이더와 프로그램 수. (GL 이 차례로 주는 앞쪽 이름을 모두 묻는다)
//==============================================================================
fn count_live_objects(gl: &GlContext) -> (usize, usize) {
	let raw = gl.read_opengl("raw");
	let name_list = (1..400).filter_map(NonZeroU32::new);
	let shader_count = name_list.clone().filter(|name| unsafe { raw.is_shader(glow::NativeShader(*name)) }).count();
	(shader_count, name_list.filter(|name| unsafe { raw.is_program(glow::NativeProgram(*name)) }).count())
}

//==============================================================================
/// 짓기. (맡기기면 끝내기까지)
//==============================================================================
fn build_program(gl: &GlContext, vertex_source: &str, fragment_source: &str, is_deferred: bool) -> Result<GlProgram, String> {
	let program = gl.create_device_program(&ProgramDescriptor { label: "시험", vertex_source, fragment_source, attribute_locations: &ATTRIBUTE_LOCATION_LIST, uniform_blocks: &[("JointBlock", 3), ("없는 블록", 9)], is_deferred })?;
	if is_deferred {
		assert!(gl.is_device_program_built(program), "맥의 GL 은 뒤에서 짓지 못한다");
		gl.finish_device_program(program)?;
	}
	Ok(program)
}

//==============================================================================
/// 유니폼 블록이 이어진 번호.
//==============================================================================
fn read_block_binding(gl: &GlContext, program: GlProgram, block_name: &str) -> i32 {
	let raw = gl.read_opengl("raw");
	unsafe {
		let block_index = raw.get_uniform_block_index(program, block_name).expect("블록");
		raw.get_active_uniform_block_parameter_i32(program, block_index, glow::UNIFORM_BLOCK_BINDING)
	}
}

//==============================================================================
/// 바로 짓기와 맡기기가 같은 프로그램을 준다. (속성의 자리, 정수 속성, 유니폼, 이어진 블록)
//==============================================================================
#[test]
fn immediate_and_deferred_builds_match() {
	let gl = create_context();
	let live_counts = count_live_objects(&gl);
	for is_deferred in [false, true] {
		let program = build_program(&gl, VERTEX_SOURCE, FRAGMENT_SOURCE, is_deferred).expect("프로그램");
		assert_eq!(count_live_objects(&gl), (live_counts.0, live_counts.1 + 1), "다 지으면 셰이더는 남지 않는다");
		assert_eq!([gl.find_device_attribute(program, "vertexPosition"), gl.find_device_attribute(program, "vertexJoints")], [Some(2), Some(5)]);
		assert!(gl.find_device_attribute(program, "vertexColor").is_some());
		assert_eq!(gl.find_device_attribute(program, "missing"), None);
		let mut integer_name_list = gl.list_device_integer_attributes(program);
		integer_name_list.sort();
		assert_eq!(integer_name_list, ["vertexJoints", "vertexNumber"]);
		assert!(gl.find_device_uniform(program, "mainColor").is_some());
		assert_eq!(gl.find_device_uniform(program, "missing"), None);
		assert_eq!([read_block_binding(&gl, program, "JointBlock"), read_block_binding(&gl, program, "TestBlock")], [3, 0]);
		gl.set_device_program_uniform_block(program, "TestBlock", 7);
		gl.set_device_program_uniform_block(program, "missing", 8);
		assert_eq!([read_block_binding(&gl, program, "JointBlock"), read_block_binding(&gl, program, "TestBlock")], [3, 7]);
		unsafe {
			gl.use_program(Some(program));
		}
		assert!(glstatecache::is_program_in_use(&gl, Some(program)), "다 지은 것을 확인한 프로그램은 쓰는 프로그램으로 기억한다");
		check_state(&gl, "짓기");
		unsafe {
			gl.use_program(None);
		}
		gl.delete_device_program(program);
		assert_eq!(count_live_objects(&gl), live_counts);
		check_state(&gl, "지우기");
	}
}

//==============================================================================
/// 정점, 조각, 링크의 실패가 두 길에서 같은 글이고 GL 객체가 남지 않는다. 짓지 못한 프로그램은 쓰는 프로그램으로 기억하지 않는다.
//==============================================================================
#[test]
fn failures_give_the_same_text_and_leave_nothing() {
	let gl = create_context();
	let live_counts = count_live_objects(&gl);
	for (name, vertex_source, fragment_source, head) in [
		("정점", BROKEN_SOURCE, FRAGMENT_SOURCE, "셰이더 컴파일 실패: "),
		("조각", VERTEX_SOURCE, BROKEN_SOURCE, "셰이더 컴파일 실패: "),
		("링크", VERTEX_SOURCE, UNLINKED_FRAGMENT_SOURCE, "셰이더 프로그램 링크 실패: "),
	] {
		let immediate_error = build_program(&gl, vertex_source, fragment_source, false).expect_err(name);
		assert!(immediate_error.starts_with(head) && immediate_error.len() > head.len() + 5, "{}: {}", name, immediate_error);
		assert_eq!(count_live_objects(&gl), live_counts, "{}", name);
		let program = gl.create_device_program(&ProgramDescriptor { label: "시험", vertex_source, fragment_source, attribute_locations: &ATTRIBUTE_LOCATION_LIST, uniform_blocks: &[], is_deferred: true }).expect("맡기기는 틀린 것을 알리지 않는다");
		assert_eq!(gl.finish_device_program(program), Err(immediate_error), "{}", name);
		assert_eq!(count_live_objects(&gl), live_counts, "{}", name);
		unsafe {
			gl.use_program(Some(program));
			assert_ne!(gl.read_opengl("raw").get_error(), glow::NO_ERROR, "지운 프로그램은 쓸 수 없다");
		}
		assert!(!glstatecache::is_program_in_use(&gl, Some(program)), "{}", name);
		check_state(&gl, name);
	}
	// ShaderProgram 도 같은 글이다.
	let immediate_error = ShaderProgram::new(&gl, VERTEX_SOURCE, BROKEN_SOURCE).err().expect("실패");
	let shader_program = ShaderProgram::create_deferred(&gl, VERTEX_SOURCE, BROKEN_SOURCE, &[]).expect("맡기기");
	assert!(shader_program.is_deferred());
	assert_eq!(shader_program.finish_build(&gl), Err(immediate_error));
	assert!(!shader_program.is_deferred());
	assert_eq!(shader_program.finish_build(&gl), Ok(()), "끝낸 것은 하는 일이 없다");
	assert_eq!(count_live_objects(&gl), live_counts);
}

//==============================================================================
/// 맡긴 채 지우면 셰이더까지 지운다. 쓰는 중에 지우면 ShaderProgram 은 먼저 풀고, 장치만 부르면 다른 프로그램을 쓸 때 사라진다.
//==============================================================================
#[test]
fn programs_are_deleted_while_pending_and_in_use() {
	let gl = create_context();
	let live_counts = count_live_objects(&gl);
	for (vertex_source, fragment_source) in [(VERTEX_SOURCE, FRAGMENT_SOURCE), (VERTEX_SOURCE, UNLINKED_FRAGMENT_SOURCE)] {
		let shader_program = ShaderProgram::create_deferred(&gl, vertex_source, fragment_source, &[]).expect("맡기기");
		assert_eq!(count_live_objects(&gl), (live_counts.0 + 2, live_counts.1 + 1));
		assert!(shader_program.is_deferred() && shader_program.is_build_complete(&gl));
		shader_program.destroy(&gl);
		assert!(!shader_program.is_deferred());
		assert_eq!(count_live_objects(&gl), live_counts);
		check_state(&gl, "맡긴 채 지우기");
	}
	let shader_program = ShaderProgram::create_deferred(&gl, VERTEX_SOURCE, FRAGMENT_SOURCE, &[]).expect("맡기기");
	shader_program.finish_build(&gl).expect("끝내기");
	assert_eq!(read_block_binding(&gl, shader_program.get_program(), "JointBlock"), JOINT_BLOCK_BINDING as i32);
	shader_program.use_program(&gl);
	assert!(glstatecache::is_program_in_use(&gl, Some(shader_program.get_program())));
	shader_program.destroy(&gl);
	assert!(glstatecache::is_program_in_use(&gl, None));
	assert_eq!(count_live_objects(&gl), live_counts);
	check_state(&gl, "쓰는 중에 지우기");

	let program = build_program(&gl, VERTEX_SOURCE, FRAGMENT_SOURCE, false).expect("프로그램");
	unsafe {
		gl.use_program(Some(program));
		gl.delete_device_program(program);
		check_state(&gl, "장치만 지우기");
		gl.use_program(None);
	}
	assert_eq!(count_live_objects(&gl), live_counts);
	check_state(&gl, "풀기");
}

//==============================================================================
/// 링크를 확인하지 않은 맡긴 프로그램은 쓰는 프로그램으로 기억하지 않고, 끝낸 뒤에 기억한다. 게임이 GL 함수로 지은 프로그램도 그대로 되고 장치의 표에 들지 않는다.
//==============================================================================
#[test]
fn state_cache_remembers_only_checked_programs() {
	let gl = create_context();
	let program = gl.create_device_program(&ProgramDescriptor { label: "시험", vertex_source: VERTEX_SOURCE, fragment_source: FRAGMENT_SOURCE, attribute_locations: &[], uniform_blocks: &[], is_deferred: true }).expect("맡기기");
	unsafe {
		gl.use_program(Some(program));
	}
	assert!(!glstatecache::is_program_in_use(&gl, Some(program)));
	check_state(&gl, "맡긴 채 쓰기");
	gl.finish_device_program(program).expect("끝내기");
	unsafe {
		gl.use_program(Some(program));
	}
	assert!(glstatecache::is_program_in_use(&gl, Some(program)));
	check_state(&gl, "끝내고 쓰기");
	unsafe {
		gl.use_program(None);
	}
	gl.delete_device_program(program);
	unsafe {
		// 게임이 GL 로 짓기. (지운 이름을 GL 이 다시 줄 수 있다)
		let game_program = gl.create_program().expect("프로그램");
		for (shader_type, source) in [(glow::VERTEX_SHADER, VERTEX_SOURCE), (glow::FRAGMENT_SHADER, FRAGMENT_SOURCE)] {
			let shader = gl.create_shader(shader_type).expect("셰이더");
			gl.shader_source(shader, &source.replace("#version 300 es", "#version 330 core"));
			gl.compile_shader(shader);
			gl.attach_shader(game_program, shader);
			gl.delete_shader(shader);
		}
		gl.link_program(game_program);
		gl.use_program(Some(game_program));
		assert!(!glstatecache::is_program_in_use(&gl, Some(game_program)), "링크 결과를 묻기 전이다");
		assert!(gl.get_program_link_status(game_program));
		gl.use_program(Some(game_program));
		assert!(glstatecache::is_program_in_use(&gl, Some(game_program)));
		let block_index = gl.get_uniform_block_index(game_program, "JointBlock").expect("블록");
		gl.uniform_block_binding(game_program, block_index, 11);
		assert_eq!(read_block_binding(&gl, game_program, "JointBlock"), 11);
		check_state(&gl, "게임의 프로그램");
		gl.use_program(None);
		gl.delete_program(game_program);
		assert!(!gl.read_opengl("raw").is_program(game_program));
	}
	gl.flush_device();
	check_state(&gl, "게임의 프로그램 지우기");
}

//==============================================================================
/// 유니폼 하나를 되읽기. (실수, 없는 이름이면 멈춘다)
//==============================================================================
fn read_uniform<const COUNT: usize>(gl: &GlContext, program: GlProgram, name: &str) -> [f32; COUNT] {
	let mut values = [0.0; COUNT];
	let location = gl.find_device_uniform(program, name).unwrap_or_else(|| panic!("유니폼 {}", name));
	unsafe {
		gl.read_opengl("raw").get_uniform_f32(program, &location, &mut values);
	}
	values
}

//==============================================================================
/// UniformValue 의 꼴마다 장치로 쓴 값이 같은 GL 함수로 쓴 값과 같다. 쓰는 중이 아닌 프로그램에도 쓰고, 쓰는 중이면 다시 고르지 않는다.
//==============================================================================
#[test]
fn device_uniforms_match_uniform_functions() {
	type UniformFunction = fn(&GlContext, Option<&glow::UniformLocation>, &[f32], &[i32]);
	let gl = create_context();
	let device = gl.read_opengl_device("시험");
	let programs = [false, true].map(|is_deferred| gl.create_device_program(&ProgramDescriptor { label: "시험", vertex_source: PLAIN_VERTEX_SOURCE, fragment_source: UNIFORM_FRAGMENT_SOURCE, attribute_locations: &[], uniform_blocks: &[], is_deferred }).expect("프로그램"));
	gl.finish_device_program(programs[1]).expect("끝내기");
	let floats: Vec<f32> = (0..32).map(|index| index as f32 * 0.25 - 3.0).collect();
	let integers: Vec<i32> = (0..12).map(|index| index * 7 - 20).collect();
	let case_list: [(&str, UniformValue, UniformFunction); 32] = [
		("floatOne", UniformValue::Float(1, &floats[..1]), |gl, location, floats, _| unsafe { gl.uniform_1_f32(location, floats[0]) }),
		("floatTwo", UniformValue::Float(2, &floats[..2]), |gl, location, floats, _| unsafe { gl.uniform_2_f32(location, floats[0], floats[1]) }),
		("floatThree", UniformValue::Float(3, &floats[..3]), |gl, location, floats, _| unsafe { gl.uniform_3_f32(location, floats[0], floats[1], floats[2]) }),
		("floatFour", UniformValue::Float(4, &floats[..4]), |gl, location, floats, _| unsafe { gl.uniform_4_f32(location, floats[0], floats[1], floats[2], floats[3]) }),
		("floatOneList", UniformValue::Float(1, &floats[..3]), |gl, location, floats, _| unsafe { gl.uniform_1_f32_slice(location, &floats[..3]) }),
		("floatTwoList", UniformValue::Float(2, &floats[..6]), |gl, location, floats, _| unsafe { gl.uniform_2_f32_slice(location, &floats[..6]) }),
		("floatThreeList", UniformValue::Float(3, &floats[..9]), |gl, location, floats, _| unsafe { gl.uniform_3_f32_slice(location, &floats[..9]) }),
		("floatFourList", UniformValue::Float(4, &floats[..12]), |gl, location, floats, _| unsafe { gl.uniform_4_f32_slice(location, &floats[..12]) }),
		("floatOneList[2]", UniformValue::Float(1, &floats[9..10]), |gl, location, floats, _| unsafe { gl.uniform_1_f32(location, floats[9]) }),
		("floatFourList[1]", UniformValue::Float(4, &floats[9..17]), |gl, location, floats, _| unsafe { gl.uniform_4_f32_slice(location, &floats[9..17]) }),
		("intOne", UniformValue::Int(1, &integers[..1]), |gl, location, _, integers| unsafe { gl.uniform_1_i32(location, integers[0]) }),
		("intTwo", UniformValue::Int(2, &integers[..2]), |gl, location, _, integers| unsafe { gl.uniform_2_i32(location, integers[0], integers[1]) }),
		("intThree", UniformValue::Int(3, &integers[..3]), |gl, location, _, integers| unsafe { gl.uniform_3_i32(location, integers[0], integers[1], integers[2]) }),
		("intFour", UniformValue::Int(4, &integers[..4]), |gl, location, _, integers| unsafe { gl.uniform_4_i32(location, integers[0], integers[1], integers[2], integers[3]) }),
		("intOneList", UniformValue::Int(1, &integers[..3]), |gl, location, _, integers| unsafe { gl.uniform_1_i32_slice(location, &integers[..3]) }),
		("intTwoList", UniformValue::Int(2, &integers[..6]), |gl, location, _, integers| unsafe { gl.uniform_2_i32_slice(location, &integers[..6]) }),
		("intThreeList", UniformValue::Int(3, &integers[..9]), |gl, location, _, integers| unsafe { gl.uniform_3_i32_slice(location, &integers[..9]) }),
		("intFourList", UniformValue::Int(4, &integers), |gl, location, _, integers| unsafe { gl.uniform_4_i32_slice(location, integers) }),
		("intThreeList[2]", UniformValue::Int(3, &integers[5..8]), |gl, location, _, integers| unsafe { gl.uniform_3_i32(location, integers[5], integers[6], integers[7]) }),
		("uintOne", UniformValue::Uint(1, &[3_000_000_000]), |gl, location, _, _| unsafe { gl.uniform_1_u32(location, 3_000_000_000) }),
		("uintTwo", UniformValue::Uint(2, &[4, 7]), |gl, location, _, _| unsafe { gl.uniform_2_u32(location, 4, 7) }),
		("uintThree", UniformValue::Uint(3, &[4, 7, 9]), |gl, location, _, _| unsafe { gl.uniform_3_u32(location, 4, 7, 9) }),
		("uintFour", UniformValue::Uint(4, &[4, 7, 9, 1]), |gl, location, _, _| unsafe { gl.uniform_4_u32(location, 4, 7, 9, 1) }),
		("uintTwoList[1]", UniformValue::Uint(2, &[2, 5, 8, 1]), |gl, location, _, _| unsafe { gl.uniform_2_u32_slice(location, &[2, 5, 8, 1]) }),
		("matrixThree", UniformValue::Matrix3(&floats[..9]), |gl, location, floats, _| unsafe { gl.uniform_matrix_3_f32_slice(location, false, &floats[..9]) }),
		("matrixFour", UniformValue::Matrix4(&floats[..16]), |gl, location, floats, _| unsafe { gl.uniform_matrix_4_f32_slice(location, false, &floats[..16]) }),
		("matrixThreeList", UniformValue::Matrix3(&floats[..18]), |gl, location, floats, _| unsafe { gl.uniform_matrix_3_f32_slice(location, false, &floats[..18]) }),
		("matrixFourList", UniformValue::Matrix4(&floats), |gl, location, floats, _| unsafe { gl.uniform_matrix_4_f32_slice(location, false, floats) }),
		("matrixFourList[1]", UniformValue::Matrix4(&floats[3..19]), |gl, location, floats, _| unsafe { gl.uniform_matrix_4_f32_slice(location, false, &floats[3..19]) }),
		("mainTexture", UniformValue::Int(1, &[6]), |gl, location, _, _| unsafe { gl.uniform_1_i32(location, 6) }),
		("floatOneList[0]", UniformValue::Float(1, &floats[20..23]), |gl, location, floats, _| unsafe { gl.uniform_1_f32_slice(location, &floats[20..23]) }),
		("floatTwo", UniformValue::Float(2, &floats[7..9]), |gl, location, floats, _| unsafe { gl.uniform_2_f32_slice(location, &floats[7..9]) }),
	];
	let name_list = ["floatOne", "floatTwo", "floatThree", "floatFour", "intOne", "intTwo", "intThree", "intFour", "uintOne", "uintTwo", "uintThree", "uintFour", "matrixThree", "matrixFour", "mainTexture"].map(String::from).into_iter();
	let array_name_list = ["floatOneList", "floatTwoList", "floatThreeList", "floatFourList", "intOneList", "intTwoList", "intThreeList", "intFourList", "uintTwoList"].into_iter().flat_map(|name| (0..3).map(move |index| format!("{}[{}]", name, index)));
	let matrix_name_list = ["matrixThreeList", "matrixFourList"].into_iter().flat_map(|name| (0..2).map(move |index| format!("{}[{}]", name, index)));
	let name_list: Vec<String> = name_list.chain(array_name_list).chain(matrix_name_list).collect();
	let read_all = |program: GlProgram| -> Vec<[f32; 16]> { name_list.iter().map(|name| read_uniform(&gl, program, name)).collect() };
	assert!(read_all(programs[0]).iter().flatten().all(|value| *value == 0.0));
	for (case_index, (name, value, write)) in case_list.into_iter().enumerate() {
		unsafe {
			gl.use_program(Some(programs[0]));
		}
		write(&gl, gl.find_device_uniform(programs[0], name).as_ref(), &floats, &integers);
		let location = gl.find_device_uniform(programs[1], name).expect(name);
		if case_index % 2 == 0 {
			// 다른 프로그램이 쓰는 중이어도 그 프로그램에 쓴다. (위에서 장치 모르게 프로그램을 바꿨으므로 장치의 기억을 잊게 한다)
			device.forget_explicit_state();
			device.write_uniform(programs[1], &location, value);
			assert_eq!(unsafe { gl.read_opengl("raw").get_parameter_program(glow::CURRENT_PROGRAM) }, Some(programs[1]));
		}
		else {
			unsafe {
				gl.use_program(Some(programs[1]));
			}
			device.write_used_uniform(&location, value);
			check_state(&gl, name);
		}
		assert_eq!(read_all(programs[0]), read_all(programs[1]), "{}", name);
		assert_eq!(unsafe { gl.read_opengl("raw").get_error() }, glow::NO_ERROR, "{}", name);
	}
	assert_eq!(read_uniform::<1>(&gl, programs[1], "mainTexture"), [6.0]);
	assert_eq!(read_uniform::<3>(&gl, programs[1], "intThreeList[2]"), [15.0, 22.0, 29.0]);
	assert_eq!((read_uniform::<1>(&gl, programs[1], "uintOne"), read_uniform::<2>(&gl, programs[1], "uintTwoList[2]")), ([3_000_000_000.0], [8.0, 1.0]));
	// transpose 는 행과 열을 바꿔 쓴 것과 같다. (다른 장치의 앞단이 지을 사본과 같은 값)
	let transposed: Vec<f32> = (0..9).map(|index| floats[index % 3 * 3 + index / 3]).collect();
	unsafe {
		gl.use_program(Some(programs[0]));
		gl.uniform_matrix_3_f32_slice(gl.find_device_uniform(programs[0], "matrixThree").as_ref(), true, &floats[..9]);
	}
	device.forget_explicit_state();
	device.write_uniform(programs[1], &gl.find_device_uniform(programs[1], "matrixThree").expect("matrixThree"), UniformValue::Matrix3(&transposed));
	assert_eq!(read_uniform::<9>(&gl, programs[0], "matrixThree"), read_uniform::<9>(&gl, programs[1], "matrixThree"));
	unsafe {
		// 자리가 없는 유니폼은 말없이 넘긴다.
		gl.use_program(Some(programs[0]));
		gl.uniform_1_f32(None, 1.0);
		gl.uniform_matrix_4_f32_slice(None, false, &floats[..16]);
		gl.use_program(None);
	}
	for program in programs {
		gl.delete_device_program(program);
	}
	check_state(&gl, "유니폼");
}

//==============================================================================
/// 성분 수가 1 ~ 4 가 아니면 분명한 오류로 멈춘다.
//==============================================================================
#[test]
fn uniform_component_count_is_checked() {
	let gl = create_context();
	let program = build_program(&gl, VERTEX_SOURCE, FRAGMENT_SOURCE, false).expect("프로그램");
	let location = gl.find_device_uniform(program, "mainColor").expect("mainColor");
	let device = gl.read_opengl_device("시험");
	let payload = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| device.write_uniform(program, &location, UniformValue::Float(5, &[0.0; 5])))).expect_err("성분 수");
	assert_eq!(payload.downcast_ref::<String>().map(String::as_str), Some("GraphicsDevice::write_uniform: 유니폼의 성분 수는 1 ~ 4 입니다. (받은 것 5)"));
}

//==============================================================================
/// GL 식 함수로 쓴 부호 없는 정수 유니폼이 두 길(GL 을 바로 부름, 끼운 장치)에서 같은 색을 그린다. (낱개와 배열, 참과 거짓에도)
//==============================================================================
#[test]
fn unsigned_uniforms_reach_installed_devices() {
	use super::drawcontexttests::{create_direct, create_installed};
	use crate::core::glcontext::ReadSource;
	const COVER_SOURCE: &str = "#version 300 es\nvoid main() {\n\tgl_Position = vec4(float((gl_VertexID << 1) & 2) * 2.0 - 1.0, float(gl_VertexID & 2) * 2.0 - 1.0, 0.0, 1.0);\n}\n";
	const COLOR_SOURCE: &str = "#version 300 es
precision highp float;
precision highp int;
uniform uint one;
uniform uvec2 two;
uniform uvec3 three;
uniform uvec4 four;
uniform uint oneList[2];
uniform uvec2 twoList[2];
uniform uvec3 threeList[2];
uniform uvec4 fourList[2];
uniform bool isShown;
out vec4 color;
void main() {
	// Each channel is wrong unless every value above arrived whole. (3000000000 does not fit a signed integer)
	uvec4 sum = uvec4(one >> 24, two, 1u) + uvec4(three, 2u) + four + uvec4(oneList[1], twoList[1], 3u) + uvec4(threeList[1], 4u) + fourList[1];
	color = isShown ? vec4(sum) / 255.0 : vec4(0.0);
}
";
	for gl in [create_direct(), create_installed()] {
		let program = build_program(&gl, COVER_SOURCE, COLOR_SOURCE, false).expect("프로그램");
		let vertex_input = gl.create_device_vertex_input(&VertexInputDescriptor::default()).expect("정점 묶음");
		let texture = gl.create_device_texture(&TextureDescriptor::new_target_plane("시험", TextureFormat::Rgba8Unorm, [2, 2], SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::ClampToEdge))).expect("텍스처");
		let target = gl.create_device_render_target(&RenderTargetDescriptor { label: "시험", colors: &[Some(RenderTargetAttachment::new_plane(texture))], depth_stencil: None, resolve_source: None }).expect("판");
		let find = |name: &str| gl.find_device_uniform(program, name);
		unsafe {
			gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target));
			gl.viewport(0, 0, 2, 2);
			gl.use_program(Some(program));
			gl.bind_vertex_array(Some(vertex_input));
			gl.uniform_1_u32(find("one").as_ref(), 3_000_000_000);
			gl.uniform_2_u32(find("two").as_ref(), 10, 20);
			gl.uniform_3_u32(find("three").as_ref(), 1, 2, 3);
			gl.uniform_4_u32(find("four").as_ref(), 4, 5, 6, 7);
			gl.uniform_1_u32_slice(find("oneList").as_ref(), &[90, 8]);
			gl.uniform_2_u32_slice(find("twoList").as_ref(), &[90, 90, 9, 10]);
			gl.uniform_3_u32_slice(find("threeList").as_ref(), &[90, 90, 90, 11, 12, 13]);
			gl.uniform_4_u32_slice(find("fourList").as_ref(), &[90, 90, 90, 90, 14, 15, 16, 17]);
			gl.uniform_1_u32(find("isShown").as_ref(), 1);
			gl.uniform_1_u32(None, 9);
			gl.draw_arrays(glow::TRIANGLES, 0, 3);
		}
		let mut bytes = [0u8; 16];
		gl.read_device_target(ReadSource::Target(Some(target)), 0, [0, 0, 2, 2], TextureFormat::Rgba8Unorm, &mut bytes).expect("읽기");
		assert_eq!(bytes[..4], [(3_000_000_000u32 >> 24) as u8 + 1 + 4 + 8 + 11 + 14, 10 + 2 + 5 + 9 + 12 + 15, 20 + 3 + 6 + 10 + 13 + 16, 1 + 2 + 7 + 3 + 4 + 17]);
	}
}
