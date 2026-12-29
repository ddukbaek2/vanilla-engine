//==============================================================================
//! 뼈 행렬 유니폼 블록. (원본 graphics3d/jointblock.js)
//! - 뼈 행렬 96 개는 vec4 384 칸이라 WebGL2 가 보장하는 최소 정점 유니폼 256 칸(MAX_VERTEX_UNIFORM_VECTORS)을 넘는다.
//!   데스크탑 GPU 는 4096 칸이라 넘어도 돌지만 안드로이드 크롬(갤럭시 Z 폴드3)은 링크에 실패한다. 큰 배열은 유니폼 블록으로 넘긴다.
//!   (모바일에서 유니티는 스키닝 행렬을 상수 버퍼로, 언리얼은 뼈 버퍼를 읽어 넘기는 것과 같은 길이다)
//! - 블록은 std140 이라 mat4 는 열 우선 vec4 넷이고 f32 16 개가 그대로 들어간다. 셰이더 본문은 jointMatrices[번호] 그대로 쓴다.
//! - 바인딩 자리는 ShaderProgram 이 링크 뒤에 JOINT_BLOCK_BINDING 으로 묶는다.
//! - 버퍼는 컨텍스트마다 지은 차례로 기억한다. 바인딩 자리에 묶인 버퍼를 지워 자리가 비면 남은 것 가운데 가장 늦게 지은 것을 다시 묶는다. (원본 liveBufferTable 과 같음)
//! - SkinnedModelRenderer 에 대체 버텍스 셰이더를 줄 때는 `uniform mat4 jointMatrices[96];` 대신 JOINT_BLOCK_GLSL 을 끼운다.
//!
//! # 예제
//! 대체 스키닝 버텍스 셰이더에 뼈 행렬 블록 끼우기
//! ```rust
//! use vanilla::{JOINT_BLOCK_GLSL, JOINT_BLOCK_MAXIMUM};
//! let vertex_shader_source = format!("#version 300 es\nlayout(location = 0) in vec3 vertexPosition;\nlayout(location = 5) in vec4 vertexJoints;\nlayout(location = 6) in vec4 vertexWeights;\n{}\nvoid main() {{\n\tmat4 skinMatrix = vertexWeights.x * jointMatrices[int(vertexJoints.x)] + vertexWeights.y * jointMatrices[int(vertexJoints.y)];\n\tgl_Position = skinMatrix * vec4(vertexPosition, 1.0);\n}}", JOINT_BLOCK_GLSL);
//! assert!(vertex_shader_source.contains("uniform JointBlock"));
//! assert_eq!(JOINT_BLOCK_MAXIMUM, 96);
//! ```
//==============================================================================
use crate::core::graphic::GlBuffer;
use crate::core::glcontext::GlContext;
use crate::core::graphicsdevice::{BufferDescriptor, BufferKind, BufferUpdate};
use crate::core::shaderprogram::JOINT_BLOCK_BINDING;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;

//==============================================================================
// 전역 상수 목록.
//==============================================================================
/// 뼈 행렬 블록의 뼈 최대 수. (툰 렌더러 TOON_MAXIMUM_JOINTS 와 스키닝 렌더러가 같다)
pub const JOINT_BLOCK_MAXIMUM: usize = 96;

/// 모프 가중치 배열의 vec4 칸 수. (MORPH_TARGET_MAXIMUM 96 개를 네 개씩)
pub const MORPH_WEIGHT_VECTOR_COUNT: usize = 24;

/// 버텍스 셰이더에 끼우는 뼈 행렬 블록 선언. (원본 JOINT_BLOCK_GLSL 과 글자까지 같다)
macro_rules! joint_block_glsl_source {
	() => {
		"layout(std140) uniform JointBlock {
	mat4 jointMatrices[96];
};"
	};
}
pub(crate) use joint_block_glsl_source;

/// 뼈 행렬 블록 선언. (원본 JOINT_BLOCK_GLSL)
pub const JOINT_BLOCK_GLSL: &str = joint_block_glsl_source!();

// 시험이 세는 뼈 행렬 올리기 수. (같은 값이라 묶기만 한 것은 세지 않는다)
#[cfg(test)]
thread_local! {
	pub(crate) static JOINT_UPLOAD_COUNT: Cell<u32> = const { Cell::new(0) };
}

thread_local! {
	/// 컨텍스트마다 살아 있는 뼈 행렬 블록 버퍼. (원본 liveBufferTable, (컨텍스트의 열쇠, 버퍼) 를 지은 차례로, 지운 것은 뺀다, 바인딩 자리를 비우지 않게 지울 때 남은 것을 다시 묶는다)
	static LIVE_BUFFER_LIST: RefCell<Vec<((usize, u32), GlBuffer)>> = const { RefCell::new(Vec::new()) };
}

//==============================================================================
/// 뼈 행렬 블록 버퍼. (원본 JointBlockBuffer, 컨텍스트마다 렌더러가 하나씩 갖는다)
///
/// # 예제
/// ```rust
/// use vanilla::JOINT_BLOCK_MAXIMUM;
/// // The buffer needs a GL context, so only the size is checked here. (96 joints x 64 bytes per mat4 = 6144 bytes, within the 16384 minimum of MAX_UNIFORM_BLOCK_SIZE)
/// assert!(JOINT_BLOCK_MAXIMUM * 64 <= 16384);
/// ```
//==============================================================================
pub struct JointBlockBuffer {
	/// 유니폼 버퍼. (지우면 None, 원본 #buffer)
	buffer: Cell<Option<GlBuffer>>,
	/// 마지막으로 올린 값. (같으면 올리지 않는다)
	last_values: RefCell<Vec<f32>>,
	/// 마지막으로 올린 수. (0 이면 아직 안 올림)
	last_count: Cell<usize>,
}

impl JointBlockBuffer {
	//==============================================================================
	/// 생성. (버퍼를 짓지 못하면 그 오류 글을 담은 Err)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	///
	/// # 돌려줌
	/// 뼈 행렬 6144 바이트를 담을 유니폼 버퍼. 버퍼를 짓지 못하면 Err(오류 글).
	//==============================================================================
	pub fn new(gl: &GlContext) -> Result<JointBlockBuffer, String> {
		let buffer = gl.create_device_buffer(&BufferDescriptor::new_empty("JointBlock", BufferKind::Uniform, BufferUpdate::EveryFrame, JOINT_BLOCK_MAXIMUM * 64))?;
		// 뼈대가 아닌 그리기도 프로그램이 JointBlock 을 쓰는 것으로 잡히므로(셰이더가 분기 안에서 읽어도 블록은 쓰는 것) 바인딩 자리에 버퍼가 늘 묶여 있어야 한다. (안 묶이면 그리기가 INVALID_OPERATION)
		gl.set_device_uniform_buffer(JOINT_BLOCK_BINDING, buffer, None);
		LIVE_BUFFER_LIST.with(|live_buffer_list| live_buffer_list.borrow_mut().push((read_context_key(gl), buffer)));
		Ok(JointBlockBuffer { buffer: Cell::new(Some(buffer)), last_values: RefCell::new(vec![0.0; JOINT_BLOCK_MAXIMUM * 16]), last_count: Cell::new(0) })
	}

	//==============================================================================
	/// 뼈 행렬 올리고 바인딩 자리에 묶기. (JOINT_BLOCK_MAXIMUM 개를 넘는 뒤쪽은 버린다, 같은 값이면 올리지 않고 묶기만 한다)
	///
	/// # 인자
	/// - `gl`: 버퍼를 만든 GL 컨텍스트.
	/// - `values`: 뼈 행렬의 수. (16 의 배수)
	//==============================================================================
	pub fn upload(&self, gl: &GlContext, values: &[f32]) {
		let Some(buffer) = self.buffer.get() else {
			return;
		};
		let count = values.len().min(JOINT_BLOCK_MAXIMUM * 16) / 16 * 16;
		let source = &values[..count];
		let mut last_values = self.last_values.borrow_mut();
		let is_same = count == self.last_count.get() && last_values[..count] == *source;
		gl.set_device_uniform_buffer(JOINT_BLOCK_BINDING, buffer, None);
		if is_same {
			return;
		}
		gl.write_device_buffer(buffer, 0, bytes_of(source), false);
		#[cfg(test)]
		JOINT_UPLOAD_COUNT.with(|upload_count| upload_count.set(upload_count.get() + 1));
		last_values[..count].copy_from_slice(source);
		self.last_count.set(count);
	}

	//==============================================================================
	/// 바인딩 자리에 묶기. (원본 bind, 올리지 않고 JOINT_BLOCK_BINDING 자리에 이 버퍼만 묶는다, 지운 뒤면 아무것도 하지 않는다)
	///
	/// # 인자
	/// - `gl`: 버퍼를 만든 GL 컨텍스트.
	//==============================================================================
	pub fn bind(&self, gl: &GlContext) {
		if let Some(buffer) = self.buffer.get() {
			gl.set_device_uniform_buffer(JOINT_BLOCK_BINDING, buffer, None);
		}
	}

	//==============================================================================
	/// 지우기. (원본 destroy, 두 번 불러도 한 번만 지운다)
	/// - 바인딩 자리에 묶인 버퍼를 지우면 GL 이 그 자리를 비운다. 그러면 JointBlock 을 쓰는 다른 렌더러의 그리기(뼈대가 아닌 것도)가 INVALID_OPERATION 이라,
	///   같은 컨텍스트에 남은 버퍼가 있으면 가장 늦게 지은 것을 그 자리에 다시 묶는다. (자리에 다른 버퍼가 묶여 있으면 건드리지 않는다)
	///
	/// # 인자
	/// - `gl`: 버퍼를 만든 GL 컨텍스트.
	//==============================================================================
	pub fn destroy(&self, gl: &GlContext) {
		let Some(buffer) = self.buffer.take() else {
			return;
		};
		gl.delete_device_buffer(buffer);
		let context_key = read_context_key(gl);
		let live_buffer = LIVE_BUFFER_LIST.with(|live_buffer_list| {
			let mut live_buffer_list = live_buffer_list.borrow_mut();
			if let Some(buffer_index) = live_buffer_list.iter().position(|entry| *entry == (context_key, buffer)) {
				live_buffer_list.remove(buffer_index);
			}
			// 컨텍스트를 잃었다 되살린 뒤에는 지우지 않고 버린 렌더러의 버퍼가 목록에 남는다. 새 컨텍스트의 것이 아니라 묶을 수 없으니 뺀다.
			live_buffer_list.retain(|entry| entry.0.0 != context_key.0 || entry.0.1 == context_key.1);
			live_buffer_list.iter().rev().find(|entry| entry.0 == context_key).map(|entry| entry.1)
		});
		let Some(live_buffer) = live_buffer else {
			return;
		};
		if gl.is_context_lost() {
			return;
		}
		if !is_joint_block_binding_present(gl) {
			gl.set_device_uniform_buffer(JOINT_BLOCK_BINDING, live_buffer, None);
		}
	}
}

/// 버퍼 모음의 자리를 다른 모형에게 넘기기까지 쓰이지 않은 프레임 수. (begin_frame 의 수, 한 프레임을 여러 번 나눠 그려도 넘지 않을 만큼)
const JOINT_BLOCK_IDLE_FRAME_COUNT: u64 = 16;

/// 버퍼 모음의 자리 하나.
struct JointBlockSlot {
	/// 이 자리를 쓰는 뼈 행렬 배열의 주소. (자리를 고르는 데만 쓰고 값은 버퍼가 견준다)
	key: usize,
	/// 마지막으로 쓴 프레임 번호.
	frame_number: u64,
	/// 뼈 행렬 블록 버퍼.
	buffer: JointBlockBuffer,
}

//==============================================================================
/// 스킨 모형마다 하나씩 나눠 쓰는 뼈 행렬 블록 버퍼 모음. (원본 JointBlockBufferPool, 렌더러가 하나 갖는다)
/// - 그리기 줄은 재질 차례로 그려 모형 여럿의 드로어블이 섞인다. 버퍼가 하나면 그리기마다 뼈 행렬을 다시 올리지만, 모형마다 버퍼가 있으면 몸, 그림자, 깊이 먼저 그리기를 다 합쳐 자세가 바뀐 프레임에 한 번만 올린다.
/// - 한동안 쓰이지 않은 자리는 새 모형이 이어 쓴다. 그래서 GPU 메모리는 함께 그린 스킨 모형 수 x 6144 바이트다.
//==============================================================================
#[derive(Default)]
pub(crate) struct JointBlockBufferPool {
	/// 자리 목록.
	slot_list: RefCell<Vec<JointBlockSlot>>,
	/// 뼈 행렬 배열의 주소마다의 자리 번호.
	slot_table: RefCell<HashMap<usize, usize>>,
}

impl JointBlockBufferPool {
	//==============================================================================
	/// 뼈 행렬 올리고 바인딩 자리에 묶기. (원본 upload, 그 배열의 자리에 앞서 올린 값과 같으면 묶기만 한다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `values`: 모형의 뼈 행렬 배열. (모형이 사는 동안 같은 배열)
	/// - `frame_number`: 지금 프레임 번호.
	///
	/// # 돌려줌
	/// 묶었으면 true. (새 버퍼를 짓지 못하면 false, 부르는 쪽이 렌더러의 버퍼로 올린다)
	//==============================================================================
	pub(crate) fn upload(&self, gl: &GlContext, values: &[f32], frame_number: u64) -> bool {
		let key = values.as_ptr() as usize;
		let mut slot_list = self.slot_list.borrow_mut();
		let mut slot_table = self.slot_table.borrow_mut();
		let slot_index = match slot_table.get(&key) {
			Some(slot_index) => *slot_index,
			None => {
				let slot_index = match slot_list.iter().position(|slot| slot.frame_number + JOINT_BLOCK_IDLE_FRAME_COUNT < frame_number) {
					Some(slot_index) => {
						slot_table.remove(&slot_list[slot_index].key);
						slot_list[slot_index].key = key;
						slot_index
					}
					None => {
						let Ok(buffer) = JointBlockBuffer::new(gl) else {
							return false;
						};
						slot_list.push(JointBlockSlot { key, frame_number, buffer });
						slot_list.len() - 1
					}
				};
				slot_table.insert(key, slot_index);
				slot_index
			}
		};
		let slot = &mut slot_list[slot_index];
		slot.frame_number = frame_number;
		slot.buffer.upload(gl, values);
		true
	}

	//==============================================================================
	/// 지우기. (원본 destroy)
	///
	/// # 인자
	/// - `gl`: 버퍼를 만든 GL 컨텍스트.
	//==============================================================================
	pub(crate) fn destroy(&self, gl: &GlContext) {
		for slot in self.slot_list.borrow_mut().drain(..) {
			slot.buffer.destroy(gl);
		}
		self.slot_table.borrow_mut().clear();
	}
}

//==============================================================================
// 컨텍스트를 가르는 열쇠. (GlContext 의 자리와 잃은 수, 원본 liveBufferTable 의 WeakMap 열쇠 자리)
//==============================================================================
fn read_context_key(gl: &GlContext) -> (usize, u32) {
	(gl as *const GlContext as usize, crate::core::glcontext::read_context_loss().1)
}

//==============================================================================
// JOINT_BLOCK_BINDING 자리에 버퍼가 묶여 있는지. (원본 getIndexedParameter(UNIFORM_BUFFER_BINDING, JOINT_BLOCK_BINDING) 가 null 이 아닌지)
//==============================================================================
#[cfg(not(target_arch = "wasm32"))]
fn is_joint_block_binding_present(gl: &GlContext) -> bool {
	unsafe { gl.get_parameter_indexed_i32(glow::UNIFORM_BUFFER_BINDING, JOINT_BLOCK_BINDING) != 0 }
}

//==============================================================================
// JOINT_BLOCK_BINDING 자리에 버퍼가 묶여 있는지. (웹은 glow 가 버퍼 객체를 수로 읽지 못해 엔진의 WebGL2 컨텍스트를 바로 읽는다)
//==============================================================================
#[cfg(target_arch = "wasm32")]
fn is_joint_block_binding_present(gl: &GlContext) -> bool {
	let _ = gl;
	crate::platform::is_gl_indexed_binding_present(glow::UNIFORM_BUFFER_BINDING, JOINT_BLOCK_BINDING)
}

//==============================================================================
// f32 조각을 바이트로 본다.
//==============================================================================
fn bytes_of(values: &[f32]) -> &[u8] {
	unsafe { std::slice::from_raw_parts(values.as_ptr() as *const u8, std::mem::size_of_val(values)) }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
	use super::*;

	//==============================================================================
	/// 바인딩 자리의 버퍼 이름. (0 이면 빈 자리)
	//==============================================================================
	fn read_bound_buffer_name(gl: &GlContext) -> i32 {
		unsafe { gl.get_parameter_indexed_i32(glow::UNIFORM_BUFFER_BINDING, JOINT_BLOCK_BINDING) }
	}

	//==============================================================================
	/// 버퍼 이름. (지웠으면 0)
	//==============================================================================
	fn read_buffer_name(joint_block_buffer: &JointBlockBuffer) -> i32 {
		joint_block_buffer.buffer.get().map_or(0, |buffer| buffer.0.get() as i32)
	}

	//==============================================================================
	/// 묶인 버퍼를 지우면 남은 것 가운데 가장 늦게 지은 것을 다시 묶고, 다른 버퍼가 묶여 있으면 건드리지 않고, 두 번 지워도 한 번만 지운다. (원본 toonpassdestroychrome 의 바인딩 갈래, 창 없는 GL 컨텍스트)
	//==============================================================================
	#[test]
	fn destroy_rebinds_latest_live_buffer() {
		let Some(glow_context) = crate::core::glstatecache::tests::create_surfaceless_context() else {
			eprintln!("jointblock: 창 없는 GL 컨텍스트를 짓지 못해 건너뜀");
			return;
		};
		let gl: &GlContext = &glow_context;
		let first = JointBlockBuffer::new(gl).expect("첫 버퍼");
		let second = JointBlockBuffer::new(gl).expect("둘째 버퍼");
		let third = JointBlockBuffer::new(gl).expect("셋째 버퍼");
		assert_eq!(read_bound_buffer_name(gl), read_buffer_name(&third));
		third.destroy(gl);
		assert_eq!(read_bound_buffer_name(gl), read_buffer_name(&second), "묶인 것을 지우면 가장 늦게 지은 남은 버퍼");
		first.bind(gl);
		second.destroy(gl);
		assert_eq!(read_bound_buffer_name(gl), read_buffer_name(&first), "다른 버퍼가 묶여 있으면 그대로");
		first.destroy(gl);
		first.destroy(gl);
		assert_eq!(read_bound_buffer_name(gl), 0, "남은 버퍼가 없으면 빈 자리");
		assert_eq!(unsafe { gl.get_error() }, glow::NO_ERROR);
		assert!(LIVE_BUFFER_LIST.with(|live_buffer_list| live_buffer_list.borrow().is_empty()));
	}

	//==============================================================================
	/// 컨텍스트를 잃기 전에 짓고 지우지 않은 버퍼는, 되살린 뒤 지은 버퍼를 지울 때 다시 묶지 않는다. (원본 contextlosteffectschrome 의 버린 렌더러 갈래)
	//==============================================================================
	#[test]
	fn destroy_skips_buffers_of_the_lost_context() {
		let Some(glow_context) = crate::core::glstatecache::tests::create_surfaceless_context() else {
			eprintln!("jointblock: 창 없는 GL 컨텍스트를 짓지 못해 건너뜀");
			return;
		};
		let gl: &GlContext = &glow_context;
		let _abandoned = JointBlockBuffer::new(gl).expect("잃기 전 버퍼");
		GlContext::set_context_lost(true);
		GlContext::set_context_lost(false);
		let restored = JointBlockBuffer::new(gl).expect("되살린 뒤 버퍼");
		restored.destroy(gl);
		assert_eq!(read_bound_buffer_name(gl), 0, "잃기 전 버퍼는 묶지 않는다");
		assert!(LIVE_BUFFER_LIST.with(|live_buffer_list| live_buffer_list.borrow().is_empty()));
	}

	//==============================================================================
	/// 버퍼 모음의 자리: 배열마다 하나, 열여섯 프레임을 넘게 쉰 자리는 새 배열이 이어 쓴다. (원본 skinnedmodelqueuechrome 의 모음 갈래와 같은 차례)
	//==============================================================================
	#[test]
	fn pool_gives_each_array_its_slot_and_reuses_idle_slots() {
		let Some(glow_context) = crate::core::glstatecache::tests::create_surfaceless_context() else {
			eprintln!("jointblock: 창 없는 GL 컨텍스트를 짓지 못해 건너뜀");
			return;
		};
		let gl: &GlContext = &glow_context;
		let pool = JointBlockBufferPool::default();
		let joint_array_list: Vec<Vec<f32>> = (1..=4).map(|value| vec![value as f32; 32]).collect();
		let mut name_list = Vec::new();
		for (index, frame_number) in [(0usize, 1u64), (1, 1), (0, 17), (2, 17), (3, 18), (1, 18)] {
			assert!(pool.upload(gl, &joint_array_list[index], frame_number));
			let mut bytes = [0u8; 128];
			unsafe {
				gl.get_buffer_sub_data(glow::UNIFORM_BUFFER, 0, &mut bytes);
			}
			assert!(bytes.chunks(4).all(|chunk| f32::from_ne_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]) == (index + 1) as f32));
			name_list.push(read_bound_buffer_name(gl));
		}
		let slot_list: Vec<usize> = name_list.iter().map(|name| name_list.iter().position(|other| other == name).unwrap()).collect();
		assert_eq!(slot_list, [0, 1, 0, 3, 1, 5]);
		pool.destroy(gl);
		assert_eq!(read_bound_buffer_name(gl), 0);
		assert_eq!(unsafe { gl.get_error() }, glow::NO_ERROR);
	}
}
