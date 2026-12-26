//==============================================================================
//! GL 식으로 지은 버퍼와 정점 묶음, 텍스처의 성질의 시험. (맥, 창 없는 진짜 GL 컨텍스트)
//! - 같은 GlContext 호출 줄을 지금 길(GL 을 바로 부름)과 OpenGL 장치를 끼운 길에서 따로 돌려, 그릴 때마다 읽은 화소를 바이트로 견준다.
//! - GL 이 INVALID_OPERATION 을 내고 그리지 않는 묶음은 끼운 길도 그리지 않는다. 내용을 넣은 적이 없는 버퍼로 그리는 것은 맥 GL 이 죽어(메모리 밖을 읽는다) 끼운 길에서만 본다.
//==============================================================================
use super::drawcontexttests::{catch_stop, create_direct, create_installed};
use crate::core::glcontext::{GlContext, ReadSource};
use crate::core::glstatecache;
use crate::core::graphicsdevice::*;
use crate::graphics3d::stencilstate::CompareFunction;
use glow::HasContext;

/// 판의 한 변. (픽셀)
const SIZE: i32 = 16;

/// 자리(0), 색(1), 옮김(2)을 읽는 셰이더.
const VERTEX_SOURCE: &str = "#version 300 es
in vec2 vertexPosition;
in vec4 vertexColor;
in vec2 vertexShift;
out vec4 fragmentColor;
void main() {
	fragmentColor = vertexColor;
	gl_PointSize = 5.0;
	gl_Position = vec4(vertexPosition + vertexShift, 0.0, 1.0);
}
";
/// 자리(0)와 정수 넷(3)을 읽는 셰이더.
const NUMBER_VERTEX_SOURCE: &str = "#version 300 es
in vec2 vertexPosition;
in uvec4 vertexNumber;
out vec4 fragmentColor;
void main() {
	fragmentColor = vec4(vertexNumber) / 255.0;
	gl_Position = vec4(vertexPosition, 0.0, 1.0);
}
";
const FRAGMENT_SOURCE: &str = "#version 300 es
precision highp float;
in vec4 fragmentColor;
out vec4 outputColor;
void main() {
	outputColor = fragmentColor;
}
";

/// 자리 둘과 색 넷의 삼각형 둘. (판의 왼쪽 아래와 오른쪽 위)
const VERTEX_VALUE_LIST: [f32; 36] = [
	-1.0, -1.0, 1.0, 0.25, 0.0, 1.0, 0.5, -1.0, 0.0, 1.0, 0.25, 1.0, -1.0, 0.5, 0.25, 0.0, 1.0, 1.0, //
	1.0, 1.0, 0.5, 0.5, 0.0, 1.0, 0.0, 1.0, 0.0, 0.5, 0.75, 1.0, 1.0, 0.0, 0.75, 0.0, 0.25, 1.0,
];
/// 정점 하나의 바이트.
const VERTEX_STRIDE: i32 = 24;

//==============================================================================
/// 그릴 판과 프로그램.
//==============================================================================
struct Stage {
	target: RenderTargetHandle,
	program: ProgramHandle,
	/// 정수 속성을 읽는 것.
	number_program: ProgramHandle,
	/// 그릴 때마다 읽은 것. (이름과 바이트)
	shot_list: Vec<(String, Vec<u8>)>,
}

//==============================================================================
/// 실수 목록의 바이트.
//==============================================================================
fn to_bytes(values: &[f32]) -> Vec<u8> {
	values.iter().flat_map(|value| value.to_ne_bytes()).collect()
}

impl Stage {
	//==============================================================================
	/// 판과 프로그램을 앞단 함수로 짓고 고르기.
	//==============================================================================
	fn new(gl: &GlContext) -> Stage {
		let sampler = SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::ClampToEdge);
		let texture = gl.create_device_texture(&TextureDescriptor::new_target_plane("시험", TextureFormat::Rgba8Unorm, [SIZE as u32, SIZE as u32], sampler)).expect("색 판");
		let target = gl.create_device_render_target(&RenderTargetDescriptor { label: "시험", colors: &[Some(RenderTargetAttachment::new_plane(texture))], depth_stencil: None, resolve_source: None }).expect("판");
		let attribute_locations = [("vertexPosition", 0), ("vertexColor", 1), ("vertexShift", 2), ("vertexNumber", 3)];
		let [program, number_program] = [VERTEX_SOURCE, NUMBER_VERTEX_SOURCE].map(|vertex_source| gl.create_device_program(&ProgramDescriptor { label: "시험", vertex_source, fragment_source: FRAGMENT_SOURCE, attribute_locations: &attribute_locations, uniform_blocks: &[], is_deferred: false }).expect("프로그램"));
		unsafe {
			gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target));
			gl.viewport(0, 0, SIZE, SIZE);
			gl.use_program(Some(program));
		}
		reset_constants(gl);
		Stage { target, program, number_program, shot_list: Vec::new() }
	}

	//==============================================================================
	/// 비우고 그린 뒤 판을 읽어 두기.
	///
	/// # 돌려줌
	/// 무엇이든 그렸으면 true.
	//==============================================================================
	fn shoot(&mut self, gl: &GlContext, name: &str, draw: impl FnOnce()) -> bool {
		unsafe {
			gl.clear_color(0.0, 0.0, 0.0, 0.0);
			gl.clear(glow::COLOR_BUFFER_BIT);
		}
		draw();
		let mut bytes = vec![0u8; (SIZE * SIZE * 4) as usize];
		gl.read_device_target(ReadSource::Target(Some(self.target)), 0, [0, 0, SIZE, SIZE], TextureFormat::Rgba8Unorm, &mut bytes).expect("읽기");
		let is_drawn = bytes.iter().any(|byte| *byte != 0);
		self.shot_list.push((String::from(name), bytes));
		is_drawn
	}
}

//==============================================================================
/// 배열을 끈 속성의 고정 값. (배열로 읽은 자리의 값은 그린 뒤 GL 이 정하지 않아, 그리기 앞에 다시 고른다)
//==============================================================================
fn reset_constants(gl: &GlContext) {
	unsafe {
		gl.vertex_attrib_4_f32(1, 0.25, 0.5, 0.75, 1.0);
		gl.vertex_attrib_4_f32(2, 0.0, 0.0, 0.0, 1.0);
	}
}

//==============================================================================
/// 지금 길과 끼운 길에서 같은 줄을 돌려 그릴 때마다의 화소를 견주기.
//==============================================================================
fn compare_paths(run: impl Fn(&GlContext, &mut Stage)) {
	let execute = |gl: &GlContext| {
		let mut stage = Stage::new(gl);
		run(gl, &mut stage);
		stage.shot_list
	};
	let direct = execute(&create_direct());
	let installed = execute(&create_installed());
	assert_eq!(direct.len(), installed.len());
	for ((name, direct_bytes), (_, installed_bytes)) in direct.iter().zip(&installed) {
		assert!(direct_bytes == installed_bytes, "{}: 두 길이 다르다", name);
	}
}

//==============================================================================
/// GL 에 쌓인 오류를 지우기. (받지 않는 호출을 일부러 부른 뒤)
//==============================================================================
fn drop_errors() {
	unsafe {
		glstatecache::tests::load_current_opengl().get_error();
	}
}

//==============================================================================
/// GL 식으로 버퍼 하나를 짓고 채우기. (대상에 묶인 채 둔다)
//==============================================================================
unsafe fn create_filled(gl: &GlContext, target: u32, bytes: &[u8]) -> BufferHandle {
	unsafe {
		let buffer = gl.create_buffer().expect("버퍼");
		gl.bind_buffer(target, Some(buffer));
		gl.buffer_data_u8_slice(target, bytes, glow::STATIC_DRAW);
		buffer
	}
}

//==============================================================================
/// 자리와 색을 섞어 담은 버퍼에 속성 둘을 거는 GL 식 묶음. (묶인 채 둔다)
//==============================================================================
unsafe fn create_interleaved(gl: &GlContext, vertex_buffer: BufferHandle) -> VertexInputHandle {
	unsafe {
		let vertex_array = gl.create_vertex_array().expect("정점 묶음");
		gl.bind_vertex_array(Some(vertex_array));
		gl.bind_buffer(glow::ARRAY_BUFFER, Some(vertex_buffer));
		gl.enable_vertex_attrib_array(0);
		gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, VERTEX_STRIDE, 0);
		gl.enable_vertex_attrib_array(1);
		gl.vertex_attrib_pointer_f32(1, 4, glow::FLOAT, false, VERTEX_STRIDE, 8);
		vertex_array
	}
}

//==============================================================================
/// 버퍼 하나와 여럿, 인스턴스, 정수, 끈 속성, 색인의 두 폭이 지금 길과 같다.
//==============================================================================
#[test]
fn vertex_arrays_match_opengl() {
	compare_paths(|gl, stage| unsafe {
		let vertex_buffer = create_filled(gl, glow::ARRAY_BUFFER, &to_bytes(&VERTEX_VALUE_LIST));
		let interleaved = create_interleaved(gl, vertex_buffer);
		assert!(stage.shoot(gl, "버퍼 하나에 속성 둘", || gl.draw_arrays(glow::TRIANGLES, 0, 6)));
		assert!(stage.shoot(gl, "가운데부터", || gl.draw_arrays(glow::TRIANGLES, 3, 3)));

		// 시작 자리만 옮기고, 걸음을 바꾸고, 자리 셋 가운데 둘만 읽는다.
		gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, VERTEX_STRIDE, 3 * VERTEX_STRIDE);
		assert!(stage.shoot(gl, "자리의 시작만 옮김", || gl.draw_arrays(glow::TRIANGLES, 0, 3)));
		gl.vertex_attrib_pointer_f32(1, 3, glow::FLOAT, false, VERTEX_STRIDE, 3 * VERTEX_STRIDE + 8);
		assert!(stage.shoot(gl, "색 셋", || gl.draw_arrays(glow::TRIANGLES, 0, 3)));

		// 버퍼 여럿. (꽉 붙은 걸음 0, 0 ~ 1 로 읽는 u8)
		create_filled(gl, glow::ARRAY_BUFFER, &to_bytes(&[-1.0, -1.0, 1.0, -1.0, -1.0, 1.0, 1.0, 1.0]));
		let separate = gl.create_vertex_array().expect("정점 묶음");
		gl.bind_vertex_array(Some(separate));
		gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, 0, 0);
		gl.enable_vertex_attrib_array(0);
		create_filled(gl, glow::ARRAY_BUFFER, &[255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 128, 64, 32, 255]);
		gl.enable_vertex_attrib_array(1);
		gl.vertex_attrib_pointer_f32(1, 4, glow::UNSIGNED_BYTE, true, 0, 0);
		assert!(stage.shoot(gl, "버퍼 둘", || gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4)));

		// 끈 속성은 고정 값을 읽고, 다시 켜면 앞서 고른 것을 읽는다.
		gl.disable_vertex_attrib_array(1);
		reset_constants(gl);
		assert!(stage.shoot(gl, "색을 끔", || gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4)));
		gl.vertex_attrib_4_f32(1, 1.0, 0.0, 0.5, 0.5);
		assert!(stage.shoot(gl, "고정 값을 바꿈", || gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4)));
		gl.enable_vertex_attrib_array(1);
		assert!(stage.shoot(gl, "색을 다시 켬", || gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4)));

		// 정수 속성과 실수로 읽는 u16.
		create_filled(gl, glow::ARRAY_BUFFER, &[10u16, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120, 1, 2, 3, 4].iter().flat_map(|value| value.to_ne_bytes()).collect::<Vec<u8>>());
		gl.enable_vertex_attrib_array(3);
		gl.vertex_attrib_pointer_i32(3, 4, glow::UNSIGNED_SHORT, 0, 0);
		gl.use_program(Some(stage.number_program));
		assert!(stage.shoot(gl, "정수 속성", || gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4)));
		gl.use_program(Some(stage.program));
		gl.disable_vertex_attrib_array(3);
		gl.vertex_attrib_pointer_f32(1, 4, glow::UNSIGNED_SHORT, false, 0, 0);
		assert!(stage.shoot(gl, "실수로 읽는 u16", || gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4)));

		// 점의 크기는 셰이더가 정한다. (데스크탑 GL 은 켜야 듣고, 끼운 장치는 늘 켜져 있다)
		gl.enable(glow::PROGRAM_POINT_SIZE);
		assert!(stage.shoot(gl, "점", || gl.draw_arrays(glow::POINTS, 0, 4)));

		// 인스턴스마다 넘어가는 옮김. (정점마다로 되돌리면 다르다)
		gl.bind_vertex_array(Some(interleaved));
		gl.bind_buffer(glow::ARRAY_BUFFER, Some(vertex_buffer));
		gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, VERTEX_STRIDE, 0);
		gl.vertex_attrib_pointer_f32(1, 4, glow::FLOAT, false, VERTEX_STRIDE, 8);
		create_filled(gl, glow::ARRAY_BUFFER, &to_bytes(&[0.0, 0.0, 0.5, 0.25, 0.25, 0.75, 0.1, 0.2, 0.3, 0.1, 0.0, 0.5]));
		gl.enable_vertex_attrib_array(2);
		gl.vertex_attrib_pointer_f32(2, 2, glow::FLOAT, false, 0, 0);
		gl.vertex_attrib_divisor(2, 1);
		assert!(stage.shoot(gl, "인스턴스 셋", || gl.draw_arrays_instanced(glow::TRIANGLES, 0, 6, 3)));
		gl.vertex_attrib_divisor(2, 0);
		assert!(stage.shoot(gl, "정점마다", || gl.draw_arrays(glow::TRIANGLES, 0, 6)));
		gl.disable_vertex_attrib_array(2);
		reset_constants(gl);

		// 같은 묶음을 16 비트와 32 비트로. (32 비트 색인을 16 비트로 읽으면 사이에 0 이 낀다)
		let index_bytes: Vec<u8> = [5u32, 4, 3, 2, 1, 0].iter().flat_map(|index| index.to_ne_bytes()).collect();
		create_filled(gl, glow::ELEMENT_ARRAY_BUFFER, &index_bytes);
		assert!(stage.shoot(gl, "색인 32 비트", || gl.draw_elements(glow::TRIANGLES, 6, glow::UNSIGNED_INT, 0)));
		assert!(stage.shoot(gl, "색인 16 비트", || gl.draw_elements(glow::LINES, 12, glow::UNSIGNED_SHORT, 0)));
		assert!(stage.shoot(gl, "색인 32 비트를 가운데부터", || gl.draw_elements_instanced(glow::TRIANGLES, 3, glow::UNSIGNED_INT, 12, 2)));
		assert!(stage.shoot(gl, "색인 없이", || gl.draw_arrays(glow::TRIANGLES, 0, 6)));
		assert_eq!(glstatecache::tests::load_current_opengl().get_error(), glow::NO_ERROR);
	});
}

//==============================================================================
/// 그린 뒤 버퍼의 내용을 같은 크기, 다른 크기, 일부로 바꾸고, 버퍼를 지우고 그려도 지금 길과 같다.
//==============================================================================
#[test]
fn buffer_edits_match_opengl() {
	compare_paths(|gl, stage| unsafe {
		let vertex_buffer = create_filled(gl, glow::ARRAY_BUFFER, &to_bytes(&VERTEX_VALUE_LIST));
		let first = create_interleaved(gl, vertex_buffer);
		let index_buffer = create_filled(gl, glow::ELEMENT_ARRAY_BUFFER, &[0, 0, 1, 0, 2, 0]);
		let second = create_interleaved(gl, vertex_buffer);
		let draw_both = |gl: &GlContext| {
			gl.bind_vertex_array(Some(first));
			gl.draw_elements(glow::TRIANGLES, 3, glow::UNSIGNED_SHORT, 0);
			gl.bind_vertex_array(Some(second));
			gl.draw_arrays(glow::TRIANGLES, 3, 3);
		};
		assert!(stage.shoot(gl, "처음", || draw_both(gl)));

		// 한 프레임 안에서 그리고, 바꾸고, 다시 그린다. (앞의 그리기는 앞의 내용이다)
		let mut mirrored = VERTEX_VALUE_LIST;
		for vertex in mirrored.as_chunks_mut::<6>().0 {
			vertex[0] = -vertex[0];
			vertex[2] = 1.0 - vertex[2];
		}
		stage.shoot(gl, "같은 크기로", || {
			gl.bind_vertex_array(Some(first));
			gl.draw_elements(glow::TRIANGLES, 3, glow::UNSIGNED_SHORT, 0);
			gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &to_bytes(&mirrored), glow::DYNAMIC_DRAW);
			gl.bind_vertex_array(Some(second));
			gl.draw_arrays(glow::TRIANGLES, 3, 3);
		});
		let mut longer = to_bytes(&VERTEX_VALUE_LIST[18..]);
		longer.extend(to_bytes(&VERTEX_VALUE_LIST));
		stage.shoot(gl, "더 크게", || {
			gl.bind_vertex_array(Some(first));
			gl.draw_elements(glow::TRIANGLES, 3, glow::UNSIGNED_SHORT, 0);
			gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &longer, glow::STREAM_DRAW);
			gl.bind_vertex_array(Some(second));
			gl.draw_arrays(glow::TRIANGLES, 6, 3);
		});
		assert!(stage.shoot(gl, "더 크게 한 뒤 두 묶음", || draw_both(gl)));
		stage.shoot(gl, "일부만", || {
			draw_both(gl);
			gl.buffer_sub_data_u8_slice(glow::ARRAY_BUFFER, 8, &to_bytes(&[1.0, 1.0, 1.0, 0.5]));
			gl.buffer_sub_data_u8_slice(glow::ARRAY_BUFFER, 3 * VERTEX_STRIDE, &to_bytes(&[0.9, 0.8]));
			draw_both(gl);
		});
		// 크기만 잡고 나눠 채운다.
		gl.buffer_data_size(glow::ARRAY_BUFFER, 144, glow::DYNAMIC_DRAW);
		gl.buffer_sub_data_u8_slice(glow::ARRAY_BUFFER, 0, &to_bytes(&mirrored[..18]));
		gl.buffer_sub_data_u8_slice(glow::ARRAY_BUFFER, 72, &to_bytes(&mirrored[18..]));
		assert!(stage.shoot(gl, "크기만 잡고 채움", || draw_both(gl)));

		// 색인 버퍼도 크기를 바꾼다. (first 의 것)
		gl.bind_vertex_array(Some(first));
		gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, &[3, 0, 4, 0, 5, 0, 0, 0, 1, 0, 2, 0], glow::STATIC_DRAW);
		assert!(stage.shoot(gl, "색인을 더 크게", || gl.draw_elements(glow::TRIANGLES, 6, glow::UNSIGNED_SHORT, 0)));

		// 정점으로 올린 것을 색인으로 거는 것도 된다.
		let mixed_buffer = create_filled(gl, glow::ARRAY_BUFFER, &[2, 0, 1, 0, 0, 0]);
		gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(mixed_buffer));
		assert!(stage.shoot(gl, "정점으로 올린 색인", || gl.draw_elements(glow::TRIANGLES, 3, glow::UNSIGNED_SHORT, 0)));

		// 지운 버퍼는 묶이지 않은 묶음에서는 살아 있다. (같은 이름을 받을 새 버퍼를 지어도)
		gl.bind_vertex_array(None);
		gl.delete_buffer(vertex_buffer);
		gl.delete_buffer(index_buffer);
		let replacing_buffer = create_filled(gl, glow::ARRAY_BUFFER, &[0; 144]);
		create_filled(gl, glow::ARRAY_BUFFER, &[0; 6]);
		assert!(!gl.is_buffer(vertex_buffer) || vertex_buffer == replacing_buffer, "지운 이름");
		gl.bind_vertex_array(Some(first));
		assert!(stage.shoot(gl, "지운 버퍼를 쥔 묶음", || draw_both(gl)));
		gl.delete_vertex_array(first);
		assert!(stage.shoot(gl, "한 묶음을 지운 뒤 다른 묶음", || gl.draw_arrays(glow::TRIANGLES, 0, 6)));
		assert_eq!(glstatecache::tests::load_current_opengl().get_error(), glow::NO_ERROR);
	});
}

//==============================================================================
/// GL 이 그리지 않는 묶음은 끼운 길도 그리지 않고, GL 이 받지 않는 인자는 앞의 것을 그대로 둔다.
//==============================================================================
#[test]
fn incomplete_vertex_arrays_draw_nothing() {
	compare_paths(|gl, stage| unsafe {
		let vertex_buffer = create_filled(gl, glow::ARRAY_BUFFER, &to_bytes(&VERTEX_VALUE_LIST));
		let vertex_array = create_interleaved(gl, vertex_buffer);
		let shoot_nothing = |stage: &mut Stage, name: &str, draw: &dyn Fn()| {
			assert!(!stage.shoot(gl, name, draw), "{}: 그렸다", name);
			drop_errors();
		};
		shoot_nothing(stage, "색인 버퍼가 없음", &|| gl.draw_elements(glow::TRIANGLES, 3, glow::UNSIGNED_SHORT, 0));
		gl.enable_vertex_attrib_array(2);
		shoot_nothing(stage, "켠 자리에 버퍼가 없음", &|| gl.draw_arrays(glow::TRIANGLES, 0, 3));
		gl.disable_vertex_attrib_array(2);
		reset_constants(gl);

		// 받지 않는 인자.
		gl.bind_buffer(glow::ARRAY_BUFFER, None);
		gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, VERTEX_STRIDE, 24);
		gl.vertex_attrib_pointer_f32(1, 4, glow::FLOAT, false, -4, 0);
		gl.enable_vertex_attrib_array(4000);
		gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &[0; 4], glow::STATIC_DRAW);
		gl.bind_buffer(glow::ARRAY_BUFFER, Some(vertex_buffer));
		gl.buffer_sub_data_u8_slice(glow::ARRAY_BUFFER, 140, &[0; 8]);
		gl.buffer_sub_data_u8_slice(glow::ARRAY_BUFFER, -4, &[0; 4]);
		gl.buffer_data_size(glow::ARRAY_BUFFER, -1, glow::STATIC_DRAW);
		for _ in 0..8 {
			drop_errors();
		}
		assert!(stage.shoot(gl, "받지 않는 인자 뒤", || gl.draw_arrays(glow::TRIANGLES, 0, 6)));

		// 정점 묶음을 묶지 않은 동안. (색인 버퍼에 올리기는 되고, 속성을 고치거나 그리지는 못한다)
		gl.bind_vertex_array(None);
		let index_buffer = create_filled(gl, glow::ELEMENT_ARRAY_BUFFER, &[3, 0, 4, 0, 5, 0]);
		assert_eq!(gl.get_parameter_buffer(glow::ELEMENT_ARRAY_BUFFER_BINDING), Some(index_buffer));
		gl.disable_vertex_attrib_array(0);
		drop_errors();
		shoot_nothing(stage, "정점 묶음 없이", &|| {
			gl.draw_arrays(glow::TRIANGLES, 0, 3);
			gl.draw_elements(glow::TRIANGLES, 3, glow::UNSIGNED_SHORT, 0);
		});
		drop_errors();
		gl.bind_vertex_array(Some(vertex_array));
		assert_eq!(gl.get_parameter_buffer(glow::ELEMENT_ARRAY_BUFFER_BINDING), None, "색인 버퍼는 정점 묶음의 것이다");
		assert_eq!(gl.get_parameter_buffer(glow::ARRAY_BUFFER_BINDING), Some(vertex_buffer), "정점 버퍼는 정점 묶음의 것이 아니다");
		gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(index_buffer));
		assert!(stage.shoot(gl, "묶지 않은 동안 올린 색인", || gl.draw_elements(glow::TRIANGLES, 3, glow::UNSIGNED_SHORT, 0)));

		// 묶인 채 지운 버퍼는 그 묶음에서 풀린다.
		gl.delete_buffer(index_buffer);
		assert_eq!(gl.get_parameter_buffer(glow::ELEMENT_ARRAY_BUFFER_BINDING), None);
		shoot_nothing(stage, "묶인 색인을 지움", &|| gl.draw_elements(glow::TRIANGLES, 3, glow::UNSIGNED_SHORT, 0));
		gl.delete_buffer(vertex_buffer);
		assert_eq!(gl.get_parameter_buffer(glow::ARRAY_BUFFER_BINDING), None);
		shoot_nothing(stage, "묶인 정점을 지움", &|| gl.draw_arrays(glow::TRIANGLES, 0, 3));
		gl.delete_vertex_array(vertex_array);
		shoot_nothing(stage, "묶인 정점 묶음을 지움", &|| gl.draw_arrays(glow::TRIANGLES, 0, 3));

		// 이름은 처음 묶을 때 버퍼가 된다.
		let unbound_buffer = gl.create_buffer().expect("버퍼");
		assert!(!gl.is_buffer(unbound_buffer));
		gl.bind_buffer(glow::ARRAY_BUFFER, Some(unbound_buffer));
		assert!(gl.is_buffer(unbound_buffer));
		gl.delete_buffer(unbound_buffer);
		assert!(!gl.is_buffer(unbound_buffer));
	});
	// 내용을 넣은 적이 없는 버퍼. (맥 GL 은 죽는다)
	let gl = create_installed();
	let gl: &GlContext = &gl;
	let mut stage = Stage::new(gl);
	unsafe {
		let empty_buffer = gl.create_buffer().expect("버퍼");
		create_interleaved(gl, empty_buffer);
		assert!(!stage.shoot(gl, "내용이 없음", || gl.draw_arrays(glow::TRIANGLES, 0, 3)));
		gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &to_bytes(&VERTEX_VALUE_LIST), glow::STATIC_DRAW);
		assert!(stage.shoot(gl, "내용을 넣음", || gl.draw_arrays(glow::TRIANGLES, 0, 3)));
		gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &[], glow::STATIC_DRAW);
		assert!(!stage.shoot(gl, "다시 비움", || gl.draw_arrays(glow::TRIANGLES, 0, 3)));
		assert_eq!(stage.program, glstatecache::installed::read_program(gl).expect("프로그램"));
	}
}

//==============================================================================
/// 앞단 함수로 지은 것과 GL 식으로 지은 것을 섞어 묶고, 서로의 함수로 고쳐도 지금 길과 같다.
//==============================================================================
#[test]
fn engine_and_opengl_vertices_mix() {
	compare_paths(|gl, stage| unsafe {
		let device_buffer = gl.create_device_buffer(&BufferDescriptor::new_filled("시험", BufferKind::Vertex, BufferUpdate::Sometimes, &to_bytes(&VERTEX_VALUE_LIST))).expect("버퍼");
		let device_index = gl.create_device_buffer(&BufferDescriptor::new_filled("시험", BufferKind::Index, BufferUpdate::Rarely, &[0, 0, 1, 0, 2, 0, 3, 0, 4, 0, 5, 0])).expect("색인");
		// 앞단의 버퍼를 GL 식 묶음에.
		let vertex_array = create_interleaved(gl, device_buffer);
		gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(device_index));
		assert!(stage.shoot(gl, "앞단의 버퍼를 GL 식 묶음에", || gl.draw_elements(glow::TRIANGLES, 6, glow::UNSIGNED_SHORT, 0)));
		gl.write_device_buffer(device_buffer, 8, &to_bytes(&[0.0, 1.0, 1.0]), false);
		assert!(stage.shoot(gl, "앞단 함수로 고침", || gl.draw_arrays(glow::TRIANGLES, 0, 6)));
		gl.bind_buffer(glow::ARRAY_BUFFER, Some(device_buffer));
		gl.buffer_sub_data_u8_slice(glow::ARRAY_BUFFER, 0, &to_bytes(&[-0.5, -0.5]));
		assert!(stage.shoot(gl, "앞단의 버퍼를 GL 식으로 고침", || gl.draw_arrays(glow::TRIANGLES, 0, 6)));
		let mut longer = to_bytes(&VERTEX_VALUE_LIST[18..]);
		longer.extend(to_bytes(&VERTEX_VALUE_LIST));
		gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &longer, glow::STATIC_DRAW);
		assert!(stage.shoot(gl, "앞단의 버퍼를 GL 식으로 키움", || gl.draw_arrays(glow::TRIANGLES, 0, 9)));

		// GL 식 버퍼를 앞단의 묶음에. (키우고 줄여도 새 내용을 읽는다)
		let front_buffer = create_filled(gl, glow::ARRAY_BUFFER, &to_bytes(&VERTEX_VALUE_LIST));
		let front_index = gl.create_buffer().expect("색인");
		gl.bind_vertex_array(None);
		gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(front_index));
		gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, &[0, 0, 1, 0, 2, 0], glow::STATIC_DRAW);
		let mut builder = VertexInputBuilder::new();
		builder.add_buffer(front_buffer, VERTEX_STRIDE as usize, false, [(0, VertexFormat::Float2, 0)]);
		builder.add_buffer(front_buffer, VERTEX_STRIDE as usize, false, [(1, VertexFormat::Float4, 8)]);
		builder.set_index(front_index, IndexFormat::Uint16);
		let device_input = gl.create_device_vertex_input(&builder.get_descriptor()).expect("정점 묶음");
		gl.set_device_vertex_input(Some(device_input));
		assert!(stage.shoot(gl, "GL 식 버퍼를 앞단의 묶음에", || gl.draw_elements(glow::TRIANGLES, 3, glow::UNSIGNED_SHORT, 0)));
		gl.bind_buffer(glow::ARRAY_BUFFER, Some(front_buffer));
		gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &longer, glow::STATIC_DRAW);
		assert!(stage.shoot(gl, "GL 식 버퍼를 키움", || gl.draw_elements(glow::TRIANGLES, 3, glow::UNSIGNED_SHORT, 0)));
		gl.write_device_buffer(front_buffer, 0, &to_bytes(&VERTEX_VALUE_LIST), true);
		assert!(stage.shoot(gl, "앞단 함수로 줄임", || gl.draw_arrays(glow::TRIANGLES, 0, 6)));

		// 앞단의 묶음을 GL 식으로 고친다. (엔진 메시에 게임의 인스턴스 속성을 더하는 꼴)
		create_filled(gl, glow::ARRAY_BUFFER, &to_bytes(&[0.0, 0.0, 0.4, 0.3]));
		gl.enable_vertex_attrib_array(2);
		gl.vertex_attrib_pointer_f32(2, 2, glow::FLOAT, false, 0, 0);
		gl.vertex_attrib_divisor(2, 1);
		assert!(stage.shoot(gl, "앞단의 묶음에 GL 식 속성", || gl.draw_elements_instanced(glow::TRIANGLES, 3, glow::UNSIGNED_SHORT, 0, 2)));

		// GL 식 묶음을 앞단 함수로 고친다.
		let color_buffer = gl.create_device_buffer(&BufferDescriptor::new_filled("시험", BufferKind::Vertex, BufferUpdate::Rarely, &[200; 24])).expect("색");
		let mut added = VertexInputBuilder::new();
		added.add_buffer(color_buffer, 4, false, [(1, VertexFormat::Unorm8x4, 0)]);
		gl.add_device_vertex_attributes(vertex_array, &added.get_descriptor());
		gl.set_device_index_buffer(vertex_array, Some((front_index, IndexFormat::Uint16)));
		gl.bind_vertex_array(Some(vertex_array));
		reset_constants(gl);
		assert!(stage.shoot(gl, "GL 식 묶음에 앞단 속성", || gl.draw_elements(glow::TRIANGLES, 3, glow::UNSIGNED_SHORT, 0)));
		gl.attach_bound_attribute(1, front_buffer, 2, false);
		assert!(stage.shoot(gl, "묶인 묶음에 붙이기", || gl.draw_arrays(glow::TRIANGLES, 0, 3)));

		// 앞단 함수로 지운 버퍼도 묶이지 않은 묶음에서는 산다.
		gl.bind_vertex_array(None);
		gl.delete_device_buffer(front_buffer);
		gl.delete_device_buffer(device_index);
		gl.delete_device_buffer(device_buffer);
		create_filled(gl, glow::ARRAY_BUFFER, &[0; 216]);
		for (name, vertex_input) in [("GL 식 묶음", vertex_array), ("앞단의 묶음", device_input)] {
			gl.bind_vertex_array(Some(vertex_input));
			assert!(stage.shoot(gl, name, || gl.draw_arrays(glow::TRIANGLES, 0, 3)));
			gl.delete_device_vertex_input(vertex_input);
		}
		assert_eq!(glstatecache::tests::load_current_opengl().get_error(), glow::NO_ERROR);
	});
	// 내용이 없는 GL 식 버퍼로도 앞단의 묶음을 지을 수 있다. (그릴 때 짓는다)
	let gl = create_installed();
	let gl: &GlContext = &gl;
	let mut stage = Stage::new(gl);
	unsafe {
		let buffer = gl.create_buffer().expect("버퍼");
		let mut builder = VertexInputBuilder::new();
		builder.add_buffer(buffer, VERTEX_STRIDE as usize, false, [(0, VertexFormat::Float2, 0), (1, VertexFormat::Float4, 8)]);
		let vertex_input = gl.create_device_vertex_input(&builder.get_descriptor()).expect("정점 묶음");
		gl.bind_vertex_array(Some(vertex_input));
		assert!(!stage.shoot(gl, "내용이 없음", || gl.draw_arrays(glow::TRIANGLES, 0, 3)));
		gl.bind_buffer(glow::ARRAY_BUFFER, Some(buffer));
		gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &to_bytes(&VERTEX_VALUE_LIST), glow::STATIC_DRAW);
		assert!(stage.shoot(gl, "내용을 넣음", || gl.draw_arrays(glow::TRIANGLES, 0, 3)));
	}
}

//==============================================================================
/// GL 식으로 지은 유니폼 버퍼도 블록에 묶이고, 크기를 바꾸면 새 내용을 읽는다.
//==============================================================================
#[test]
fn uniform_buffers_match_opengl() {
	const BLOCK_SOURCE: &str = "#version 300 es\nlayout(std140) uniform TestBlock {\n\tvec4 blockColor;\n};\nin vec2 vertexPosition;\nout vec4 fragmentColor;\nvoid main() {\n\tfragmentColor = blockColor;\n\tgl_Position = vec4(vertexPosition, 0.0, 1.0);\n}\n";
	compare_paths(|gl, stage| unsafe {
		let program = gl.create_device_program(&ProgramDescriptor { label: "시험", vertex_source: BLOCK_SOURCE, fragment_source: FRAGMENT_SOURCE, attribute_locations: &[("vertexPosition", 0)], uniform_blocks: &[("TestBlock", 3)], is_deferred: false }).expect("프로그램");
		gl.use_program(Some(program));
		let vertex_buffer = create_filled(gl, glow::ARRAY_BUFFER, &to_bytes(&VERTEX_VALUE_LIST));
		create_interleaved(gl, vertex_buffer);
		let uniform_buffer = create_filled(gl, glow::UNIFORM_BUFFER, &to_bytes(&[1.0, 0.5, 0.25, 1.0]));
		gl.bind_buffer_base(glow::UNIFORM_BUFFER, 3, Some(uniform_buffer));
		assert!(stage.shoot(gl, "처음", || gl.draw_arrays(glow::TRIANGLES, 0, 6)));
		let mut longer = vec![0u8; 512];
		longer[..16].copy_from_slice(&to_bytes(&[0.0, 1.0, 0.0, 1.0]));
		longer[256..272].copy_from_slice(&to_bytes(&[0.0, 0.0, 1.0, 1.0]));
		stage.shoot(gl, "키움", || {
			gl.draw_arrays(glow::TRIANGLES, 0, 3);
			gl.buffer_data_u8_slice(glow::UNIFORM_BUFFER, &longer, glow::DYNAMIC_DRAW);
			gl.draw_arrays(glow::TRIANGLES, 3, 3);
		});
		gl.bind_buffer_range(glow::UNIFORM_BUFFER, 3, Some(uniform_buffer), 256, 16);
		assert!(stage.shoot(gl, "구간", || gl.draw_arrays(glow::TRIANGLES, 0, 6)));
		assert_eq!(glstatecache::tests::load_current_opengl().get_error(), glow::NO_ERROR);
	});
}

//==============================================================================
/// 묶인 텍스처의 성질(거르기, 감싸기, 견주기, 단계, 이방성)과 밉맵 짓기가 지금 길과 같다.
//==============================================================================
#[test]
fn texture_parameters_match_opengl() {
	const PLANE_VERTEX_SOURCE: &str = "#version 300 es\nout vec2 coordinate;\nvoid main() {\n\tvec2 position = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));\n\tcoordinate = position * 3.0 - 1.0;\n\tgl_Position = vec4(position * 2.0 - 1.0, 0.0, 1.0);\n}\n";
	const PLANE_FRAGMENT_SOURCE: &str = "#version 300 es\nprecision highp float;\nin vec2 coordinate;\nuniform sampler2D planeTexture;\nuniform float scale;\nout vec4 outputColor;\nvoid main() {\n\toutputColor = texture(planeTexture, coordinate * scale);\n}\n";
	const SHADOW_FRAGMENT_SOURCE: &str = "#version 300 es\nprecision highp float;\nprecision highp sampler2DShadow;\nin vec2 coordinate;\nuniform sampler2DShadow planeTexture;\nuniform float scale;\nout vec4 outputColor;\nvoid main() {\n\toutputColor = vec4(texture(planeTexture, vec3(coordinate * scale, 0.5)), 0.25, 0.5, 1.0);\n}\n";
	compare_paths(|gl, stage| unsafe {
		let program_list = [PLANE_FRAGMENT_SOURCE, SHADOW_FRAGMENT_SOURCE].map(|fragment_source| gl.create_device_program(&ProgramDescriptor { label: "시험", vertex_source: PLANE_VERTEX_SOURCE, fragment_source, attribute_locations: &[], uniform_blocks: &[], is_deferred: false }).expect("프로그램"));
		let vertex_array = gl.create_vertex_array().expect("정점 묶음");
		gl.bind_vertex_array(Some(vertex_array));
		let texels: Vec<u8> = (0..16 * 16 * 4).map(|index| ((index * 37 + index / 64 * 91) % 256) as u8).collect();
		let level_image_list: Vec<Vec<u8>> = [16usize, 8, 4, 2, 1].iter().map(|size| texels[..size * size * 4].to_vec()).collect();
		let image_list: Vec<&[u8]> = level_image_list.iter().map(|image| image.as_slice()).collect();
		let sampler = SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::ClampToEdge);
		let texture = gl.create_device_texture(&TextureDescriptor { level_count: 5, initial_data: Some(TextureData { format: TextureFormat::Rgba8Unorm, image_list: &image_list }), ..TextureDescriptor::new_plane("시험", TextureFormat::Rgba8Unorm, [16, 16], sampler) }).expect("텍스처");
		let depth_values: Vec<u8> = (0..8 * 8u32).flat_map(|index| ((index * 1021 % 65536) as u16).to_ne_bytes()).collect();
		let depth_texture = gl.create_device_texture(&TextureDescriptor { initial_data: Some(TextureData { format: TextureFormat::Depth16, image_list: &[&depth_values] }), ..TextureDescriptor::new_plane("시험", TextureFormat::Depth16, [8, 8], sampler) }).expect("깊이");
		gl.active_texture(glow::TEXTURE0);
		let mut shoot = |name: String, program_index: usize, scale: f32| {
			gl.use_program(Some(program_list[program_index]));
			gl.uniform_1_f32(gl.get_uniform_location(program_list[program_index], "scale").as_ref(), scale);
			assert!(stage.shoot(gl, &name, || gl.draw_arrays(glow::TRIANGLES, 0, 3)), "{}", name);
			assert_eq!(glstatecache::tests::load_current_opengl().get_error(), glow::NO_ERROR, "{}", name);
		};
		gl.bind_texture(glow::TEXTURE_2D, Some(texture));
		for filter in [glow::LINEAR, glow::NEAREST_MIPMAP_NEAREST, glow::LINEAR_MIPMAP_NEAREST, glow::NEAREST_MIPMAP_LINEAR, glow::LINEAR_MIPMAP_LINEAR, glow::NEAREST] {
			gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, filter as i32);
			shoot(format!("줄이기 0x{:X}", filter), 0, 0.7);
		}
		gl.tex_parameter_f32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR_MIPMAP_LINEAR as f32);
		for filter in [glow::LINEAR, glow::NEAREST] {
			gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, filter as i32);
			shoot(format!("늘리기 0x{:X}", filter), 0, 0.15);
		}
		for wrap in [glow::REPEAT, glow::MIRRORED_REPEAT, glow::CLAMP_TO_EDGE] {
			for parameter in [glow::TEXTURE_WRAP_S, glow::TEXTURE_WRAP_T] {
				gl.tex_parameter_i32(glow::TEXTURE_2D, parameter, wrap as i32);
				shoot(format!("감싸기 0x{:X} 0x{:X}", parameter, wrap), 0, 1.0);
			}
		}
		// 한 패스 안에서 그리고, 바꾸고, 그린다.
		for (parameter, value) in [(glow::TEXTURE_BASE_LEVEL, 1.0), (glow::TEXTURE_MAX_LEVEL, 2.0), (glow::TEXTURE_MAX_LEVEL, 1000.0), (glow::TEXTURE_BASE_LEVEL, 0.0), (glow::TEXTURE_MIN_LOD, 1.5), (glow::TEXTURE_MIN_LOD, -1000.0), (glow::TEXTURE_MAX_LOD, 0.25), (glow::TEXTURE_MAX_LOD, 1000.0), (glow::TEXTURE_MAX_ANISOTROPY_EXT, 8.0), (glow::TEXTURE_MAX_ANISOTROPY_EXT, 1.0)] {
			gl.tex_parameter_f32(glow::TEXTURE_2D, parameter, value);
			shoot(format!("0x{:X} 를 {} 로", parameter, value), 0, 0.9);
		}
		gl.generate_mipmap(glow::TEXTURE_2D);
		shoot(String::from("밉맵 짓기"), 0, 1.0);

		// 깊이 견주기. (함수는 견주기를 꺼도 남는다)
		gl.bind_texture(glow::TEXTURE_2D, Some(depth_texture));
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_COMPARE_MODE, glow::COMPARE_REF_TO_TEXTURE as i32);
		shoot(String::from("견주기의 처음 함수"), 1, 1.0);
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_COMPARE_FUNC, glow::GREATER as i32);
		shoot(String::from("견주기의 함수"), 1, 1.0);
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_COMPARE_MODE, glow::NONE as i32);
		shoot(String::from("견주기를 끔"), 0, 1.0);
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_COMPARE_MODE, glow::COMPARE_REF_TO_TEXTURE as i32);
		shoot(String::from("견주기를 다시 켬"), 1, 1.0);

		// 엔진이 샘플러를 다시 고르면 앞서 엔진이 고른 것과 다른 값만 옮고, 게임이 고친 나머지는 남는다.
		gl.set_device_texture_sampler(depth_texture, &SamplerDescriptor { is_magnify_linear: true, ..sampler });
		shoot(String::from("견주기를 켠 채 엔진이 다시 고름"), 1, 0.3);
		gl.bind_texture(glow::TEXTURE_2D, Some(texture));
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::MIRRORED_REPEAT as i32);
		gl.set_device_texture_sampler(texture, &SamplerDescriptor { is_minify_linear: true, mipmap: MipmapFilter::Linear, maximum_anisotropy: 4.0, ..sampler });
		shoot(String::from("엔진이 다시 고름"), 0, 1.0);

		// 묶은 것이 없으면 하는 일이 없다.
		gl.bind_texture(glow::TEXTURE_2D, None);
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
		gl.bind_texture(glow::TEXTURE_2D, Some(texture));
		// 받지 않는 값이면 그대로다.
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, 0x1234);
		drop_errors();
		shoot(String::from("받지 않는 값"), 0, 0.15);
	});
}

//==============================================================================
/// 샘플러에 없는 성질과 장치의 꼴로 옮길 수 없는 속성은 까닭을 말하며 멈춘다.
//==============================================================================
#[test]
fn unsupported_vertices_and_parameters_name_the_reason() {
	let gl = create_installed();
	let gl: &GlContext = &gl;
	let _stage = Stage::new(gl);
	let expect_stop = |callback: &dyn Fn(), expected: &str| {
		let text = catch_stop(callback).unwrap_or_default();
		assert!(text.contains(expected), "'{}' 에 '{}' 이 없다", text, expected);
	};
	unsafe {
		let vertex_buffer = create_filled(gl, glow::ARRAY_BUFFER, &to_bytes(&VERTEX_VALUE_LIST));
		create_interleaved(gl, vertex_buffer);
		expect_stop(&|| gl.vertex_attrib_pointer_f32(1, 3, glow::UNSIGNED_BYTE, true, 0, 0), "GlContext::vertex_attrib_pointer_f32(성분 3, 형식 0x1401, 0 ~ 1 로 맞춤) 는 OpenGL 장치에서만 됩니다. 지금 장치는 'opengl' 입니다. 정점과 색인은 buffer_data_u8_slice");
		expect_stop(&|| gl.vertex_attrib_pointer_i32(3, 4, glow::UNSIGNED_INT, 0, 0), "GlContext::vertex_attrib_pointer_i32(성분 4, 형식 0x1405) 는");
		expect_stop(&|| gl.vertex_attrib_divisor(1, 2), "GlContext::vertex_attrib_divisor(나눗수 2) 는");
		expect_stop(&|| gl.buffer_data_u8_slice(glow::COPY_WRITE_BUFFER, &[0; 4], glow::STATIC_DRAW), "GlContext::buffer_data_u8_slice(대상 0x8F37) 는");
		let sampler = SamplerDescriptor { compare: Some(CompareFunction::Less), ..SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::Repeat) };
		let texture = gl.create_device_texture(&TextureDescriptor::new_plane("시험", TextureFormat::Depth16, [4, 4], sampler)).expect("텍스처");
		gl.bind_texture(glow::TEXTURE_2D, Some(texture));
		expect_stop(&|| gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_SWIZZLE_R, glow::GREEN as i32), "GlContext::tex_parameter_i32(이름 0x8E42) 는 OpenGL 장치에서만 됩니다.");
		expect_stop(&|| gl.tex_parameter_f32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_BORDER as f32), "GlContext::tex_parameter_f32(감싸기 0x812D) 는");
		expect_stop(&|| gl.generate_mipmap(glow::TEXTURE_2D), "GlContext::generate_mipmap: 묶인 텍스처는 밉 단계 하나로 지어 밉맵을 담을 자리가 없습니다. 지금 그래픽 장치 'opengl' 는 지을 때 단계 수를 정합니다. Renderer3D::create_texture 에 is_mipmapped 가 참인 ToonTextureOptions 를 주면");
		// 멈춘 뒤에도 앞서 고른 것으로 그린다.
		gl.draw_arrays(glow::TRIANGLES, 0, 3);
	}
}
