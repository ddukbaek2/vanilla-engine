//==============================================================================
//! 그래픽 장치의 셰이더 프로그램 시험. (맥, 창 없는 진짜 GL 컨텍스트, GlContext 의 앞단 함수와 ShaderProgram 으로 부른다)
//! - 바로 짓기와 맡기기가 같은 프로그램과 같은 오류 글을 주고, 짓지 못하거나 지우면 GL 객체가 남지 않는지 본다.
//! - 맡긴 채 지우기와 쓰는 중에 지우기, 유니폼 블록 잇기, 정점 속성의 자리와 정수 속성을 본다.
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
