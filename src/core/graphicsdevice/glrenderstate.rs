//==============================================================================
//! GL 의 상태와 RenderState 사이. (GL 의 열거 값과 장치 타입의 짝, 상태 캐시의 기억에서 그리기 하나의 고정 상태 짓기)
//! - 앞단이 GL 식으로 걸어 온 상태를 다른 장치에 넘길 때 쓴다. OpenGL 장치의 명시 길(glpass.rs)은 같은 짝으로 거꾸로 건다.
//! - 켜져 있는 것만 담고, 화면에 뜻이 없는 값은 고른 값 하나로 모은다. 같은 화면을 그리는 상태가 다른 값이 되면 파이프라인이 그만큼 늘어난다. (build_draw_state 의 설명)
//! - 표에 없는 값과, 다른 장치가 못 하는 상태는 까닭을 준다. 조용히 비슷한 것으로 바꾸지 않는다.
//==============================================================================
use crate::core::glcontext::GlContext;
use crate::core::glstatecache::{self, GlStencilState};
use crate::core::graphicsdevice::types::*;
use crate::graphics3d::stencilstate::{CompareFunction, StencilOperation};

/// 도형과 GL 의 짝.
const TOPOLOGY_TABLE: [(Topology, u32); 4] = [(Topology::Triangles, glow::TRIANGLES), (Topology::TriangleStrip, glow::TRIANGLE_STRIP), (Topology::Lines, glow::LINES), (Topology::Points, glow::POINTS)];

/// 섞기 인자와 GL 의 짝.
const BLEND_FACTOR_TABLE: [(BlendFactor, u32); 15] = [
	(BlendFactor::Zero, glow::ZERO),
	(BlendFactor::One, glow::ONE),
	(BlendFactor::SourceColor, glow::SRC_COLOR),
	(BlendFactor::OneMinusSourceColor, glow::ONE_MINUS_SRC_COLOR),
	(BlendFactor::SourceAlpha, glow::SRC_ALPHA),
	(BlendFactor::OneMinusSourceAlpha, glow::ONE_MINUS_SRC_ALPHA),
	(BlendFactor::TargetColor, glow::DST_COLOR),
	(BlendFactor::OneMinusTargetColor, glow::ONE_MINUS_DST_COLOR),
	(BlendFactor::TargetAlpha, glow::DST_ALPHA),
	(BlendFactor::OneMinusTargetAlpha, glow::ONE_MINUS_DST_ALPHA),
	(BlendFactor::ConstantColor, glow::CONSTANT_COLOR),
	(BlendFactor::OneMinusConstantColor, glow::ONE_MINUS_CONSTANT_COLOR),
	(BlendFactor::ConstantAlpha, glow::CONSTANT_ALPHA),
	(BlendFactor::OneMinusConstantAlpha, glow::ONE_MINUS_CONSTANT_ALPHA),
	(BlendFactor::SourceAlphaSaturate, glow::SRC_ALPHA_SATURATE),
];

/// 섞기 식과 GL 의 짝.
const BLEND_OPERATION_TABLE: [(BlendOperation, u32); 5] = [
	(BlendOperation::Add, glow::FUNC_ADD),
	(BlendOperation::Subtract, glow::FUNC_SUBTRACT),
	(BlendOperation::ReverseSubtract, glow::FUNC_REVERSE_SUBTRACT),
	(BlendOperation::Minimum, glow::MIN),
	(BlendOperation::Maximum, glow::MAX),
];

/// 견주기 여덟.
const COMPARE_FUNCTION_LIST: [CompareFunction; 8] = [CompareFunction::Never, CompareFunction::Less, CompareFunction::Equal, CompareFunction::LessEqual, CompareFunction::Greater, CompareFunction::NotEqual, CompareFunction::GreaterEqual, CompareFunction::Always];

/// 스텐실 연산 여덟.
const STENCIL_OPERATION_LIST: [StencilOperation; 8] = [StencilOperation::Keep, StencilOperation::Zero, StencilOperation::Replace, StencilOperation::Increment, StencilOperation::Decrement, StencilOperation::Invert, StencilOperation::IncrementWrap, StencilOperation::DecrementWrap];

//==============================================================================
/// 도형의 GL 값.
//==============================================================================
pub(super) fn read_topology_mode(topology: Topology) -> u32 {
	TOPOLOGY_TABLE[topology as usize].1
}

//==============================================================================
/// 섞기 인자의 GL 값.
//==============================================================================
pub(super) fn read_blend_factor_value(factor: BlendFactor) -> u32 {
	BLEND_FACTOR_TABLE[factor as usize].1
}

//==============================================================================
/// 섞기 식의 GL 값.
//==============================================================================
pub(super) fn read_blend_operation_value(operation: BlendOperation) -> u32 {
	BLEND_OPERATION_TABLE[operation as usize].1
}

//==============================================================================
/// GL 값에 짝인 도형. (다른 장치가 그리지 못하면 까닭)
//==============================================================================
fn find_topology(mode: u32) -> Result<Topology, String> {
	if let Some((topology, _)) = TOPOLOGY_TABLE.iter().find(|(_, value)| *value == mode) {
		return Ok(*topology);
	}
	let reason = match mode {
		glow::TRIANGLE_FAN => "TRIANGLE_FAN 은 Metal 과 DirectX 12 에 없습니다. 색인을 지어 TRIANGLES 로 그립니다.",
		glow::LINE_LOOP => "LINE_LOOP 는 Metal 과 DirectX 12 에 없습니다. 색인을 지어 LINES 로 그립니다.",
		glow::LINE_STRIP => "LINE_STRIP 은 장치의 도형에 없습니다. 색인을 지어 LINES 로 그립니다.",
		_ => return Err(format!("모르는 도형입니다. (0x{:X})", mode)),
	};
	Err(String::from(reason))
}

//==============================================================================
/// 짝의 표에서 GL 값으로 찾기. (없으면 까닭)
//==============================================================================
fn find_table_entry<T: Copy>(table: &[(T, u32)], value: u32, name: &str) -> Result<T, String> {
	table.iter().find(|(_, table_value)| *table_value == value).map(|(entry, _)| *entry).ok_or_else(|| format!("장치의 표에 없는 {}입니다. (0x{:X})", name, value))
}

//==============================================================================
/// GL 값에 짝인 견주기. (없으면 까닭)
//==============================================================================
pub(crate) fn find_compare_function(value: u32) -> Result<CompareFunction, String> {
	COMPARE_FUNCTION_LIST.into_iter().find(|compare| compare.to_gl() == value).ok_or_else(|| format!("장치의 표에 없는 견주기입니다. (0x{:X})", value))
}

//==============================================================================
/// GL 값에 짝인 스텐실 연산. (없으면 까닭)
//==============================================================================
fn find_stencil_operation(value: u32) -> Result<StencilOperation, String> {
	STENCIL_OPERATION_LIST.into_iter().find(|operation| operation.to_gl() == value).ok_or_else(|| format!("장치의 표에 없는 스텐실 연산입니다. (0x{:X})", value))
}

//==============================================================================
/// 그리기 하나를 정하는 GL 상태. (GL 의 값 그대로)
//==============================================================================
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct GlFixedState {
	/// 섞기를 켰는지.
	pub(crate) is_blend: bool,
	/// 섞기 인자. (색의 원본과 대상, 알파의 원본과 대상)
	pub(crate) blend_factors: [u32; 4],
	/// 섞기 식. (색, 알파)
	pub(crate) blend_equations: [u32; 2],
	/// 섞기 색.
	pub(crate) blend_color: [f32; 4],
	/// 빨강, 초록, 파랑, 알파를 쓰는지.
	pub(crate) color_write_mask: [bool; 4],
	/// 그릴 색 버퍼. (화면이면 BACK 류의 이름이나 NONE)
	pub(crate) draw_buffer_list: [u32; glstatecache::REMEMBERED_DRAW_BUFFER_COUNT],
	/// 면 버리기를 켰는지.
	pub(crate) is_cull_face: bool,
	/// 버릴 면.
	pub(crate) cull_face_mode: u32,
	/// 앞면의 방향.
	pub(crate) front_face: u32,
	/// 깊이 시험을 켰는지.
	pub(crate) is_depth_test: bool,
	/// 깊이 견주기.
	pub(crate) depth_function: u32,
	/// 깊이를 쓰는지.
	pub(crate) is_depth_written: bool,
	/// 스텐실 시험을 켰는지.
	pub(crate) is_stencil_test: bool,
	/// 앞면과 뒷면의 스텐실. (스텐실 시험을 껐으면 None)
	pub(crate) stencil_faces: Option<[GlStencilState; 2]>,
	/// 깊이 밀기를 켰는지.
	pub(crate) is_polygon_offset: bool,
	/// 깊이 밀기의 두 값. (factor, units)
	pub(crate) polygon_offset: [f32; 2],
	/// 알파로 표본을 덮는지.
	pub(crate) is_alpha_to_coverage: bool,
	/// 표본 덮기(SAMPLE_COVERAGE)를 켰는지.
	pub(crate) is_sample_coverage: bool,
	/// 래스터를 버리는지. (RASTERIZER_DISCARD)
	pub(crate) is_rasterizer_discard: bool,
}

//==============================================================================
/// 그리기 하나의 고정 상태와, 파이프라인 밖에서 정하는 값.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct DrawState {
	/// 파이프라인의 고정 상태.
	pub(crate) state: RenderState,
	/// 스텐실 기준값. (읽는 것이 없으면 0)
	pub(crate) stencil_reference: u8,
	/// 섞기 색. (읽는 인자가 없으면 0)
	pub(crate) blend_color: [f32; 4],
}

//==============================================================================
/// 스텐실 한 면의 값과 뜻이 있는 것. (뜻이 없는 값은 None 이라 다른 면의 것을 따른다)
//==============================================================================
struct StencilFaceUse {
	face: StencilFace,
	reference: Option<u8>,
	read_mask: Option<u8>,
	write_mask: Option<u8>,
}

impl StencilFaceUse {
	//==============================================================================
	/// 한 면의 GL 값에서 뜻이 있는 것만 고르기.
	/// - 늘 통과하면 떨어짐의 연산이, 늘 떨어지면 나머지 두 연산이 불리지 않는다. 깊이에서 떨어질 수 없으면 깊이 떨어짐의 연산이, 늘 깊이에서 떨어지면 통과의 연산이 불리지 않는다. 불리지 않는 연산은 Keep 으로 둔다.
	/// - 쓰기 마스크의 아래 여덟 비트가 0 이면 아무것도 쓰지 않으므로 세 연산이 모두 Keep 이다. 세 연산이 모두 Keep 이면 쓰기 마스크에 뜻이 없다.
	/// - 늘 통과하거나 늘 떨어지면 견주지 않으므로 읽기 마스크에 뜻이 없고, 기준값은 Replace 가 있을 때만 읽는다.
	///
	/// # 인자
	/// - `stencil`: 한 면의 GL 값.
	/// - `depth`: 고른 깊이 시험. (RenderState 의 depth)
	///
	/// # 돌려줌
	/// 고른 값. 표에 없는 GL 값이면 까닭.
	//==============================================================================
	fn new(stencil: &GlStencilState, depth: Option<(CompareFunction, bool)>) -> Result<StencilFaceUse, String> {
		let (function, reference, read_mask) = stencil.function;
		let compare = find_compare_function(function)?;
		let write_mask = (stencil.write_mask & 0xFF) as u8;
		let is_compared = !matches!(compare, CompareFunction::Always | CompareFunction::Never);
		let depth_compare = depth.map_or(CompareFunction::Always, |(depth_compare, _)| depth_compare);
		let is_called_list = [compare != CompareFunction::Always, compare != CompareFunction::Never && depth_compare != CompareFunction::Always, compare != CompareFunction::Never && depth_compare != CompareFunction::Never];
		let mut operations = [StencilOperation::Keep; 3];
		for ((operation, value), is_called) in operations.iter_mut().zip(stencil.operation).zip(is_called_list) {
			let called_operation = find_stencil_operation(value)?;
			if is_called && write_mask != 0 {
				*operation = called_operation;
			}
		}
		let is_written = operations.iter().any(|operation| *operation != StencilOperation::Keep);
		let is_reference_read = is_compared || operations.contains(&StencilOperation::Replace);
		Ok(StencilFaceUse {
			face: StencilFace { compare, operations },
			reference: is_reference_read.then_some(reference.clamp(0, 0xFF) as u8),
			read_mask: is_compared.then_some((read_mask & 0xFF) as u8),
			write_mask: is_written.then_some(write_mask),
		})
	}

	//==============================================================================
	/// 견주지도 쓰지도 않는지.
	//==============================================================================
	fn is_idle(&self) -> bool {
		self.face.compare == CompareFunction::Always && self.write_mask.is_none()
	}
}

//==============================================================================
/// 두 면의 값을 하나로. (한 면에만 뜻이 있으면 그것, 둘 다 뜻이 없으면 기본값, 둘이 다르면 까닭)
//==============================================================================
fn merge_stencil_value(front: Option<u8>, back: Option<u8>, default_value: u8, name: &str) -> Result<u8, String> {
	match (front, back) {
		(Some(front), Some(back)) if front != back => Err(format!("앞면과 뒷면의 스텐실 {}이 다릅니다. ({}, {}) WebGL 과 DirectX 12 가 받지 않습니다.", name, front, back)),
		_ => Ok(front.or(back).unwrap_or(default_value)),
	}
}

//==============================================================================
/// 한 갈래(색이나 알파)의 섞기 고르기. (쓰지 않는 갈래와, 인자를 읽지 않는 Minimum 과 Maximum 의 인자는 고른 값으로 모은다)
//==============================================================================
fn build_blend_part(factors: [u32; 2], equation: u32, is_written: bool) -> Result<([BlendFactor; 2], BlendOperation), String> {
	let factors = [find_table_entry(&BLEND_FACTOR_TABLE, factors[0], "섞기 인자")?, find_table_entry(&BLEND_FACTOR_TABLE, factors[1], "섞기 인자")?];
	let operation = find_table_entry(&BLEND_OPERATION_TABLE, equation, "섞기 식")?;
	if !is_written {
		return Ok(([BlendFactor::One, BlendFactor::Zero], BlendOperation::Add));
	}
	if matches!(operation, BlendOperation::Minimum | BlendOperation::Maximum) {
		return Ok(([BlendFactor::One, BlendFactor::One], operation));
	}
	Ok((factors, operation))
}

//==============================================================================
/// GL 의 상태에서 그리기 하나의 고정 상태 짓기. (GL 에 묻지 않는다)
/// - 뜻이 없는 값은 고른 값 하나로 모은다.
///   - 섞기를 껐거나, 색을 쓰지 않거나, 그리는 색 판이 모두 정수면 섞기는 None 이다. (정수 판은 GL 이 섞지 않는다) 원본을 그대로 쓰는 섞기(One, Zero, Add)는 0 ~ 1 로 자르는 판에서만 None 으로 모은다. 실수 판은 판의 무한대에 0 을 곱하면 숫자가 아니게 되어 끈 것과 다를 수 있다.
///   - 색 쓰기가 모두 꺼졌거나 그릴 색 버퍼가 없거나 그 자리에 붙은 것이 없으면 둘 다 0 이다.
///   - 깊이 시험을 껐거나, 판에 깊이가 없거나, 늘 통과하고 쓰지 않으면 깊이는 None 이다.
///   - 스텐실 시험을 껐거나, 판에 스텐실이 없거나, 두 면이 늘 통과하고 아무것도 쓰지 않으면 스텐실은 None 이다. (늘 통과하면 화소를 버리지 않고, 쓰지 않으면 판이 바뀌지 않아 끈 것과 같다) 버리는 면의 스텐실은 그리는 면의 것을 따른다.
///   - 깊이 밀기는 두 값이 모두 0 이면 None 이다. 깊이 시험이 꺼져 있어도 0 이 아니면 담는다. (셰이더가 읽는 gl_FragCoord.z 에 드는 기기가 있다)
///   - 알파 덮기는 멀티샘플 판에서만 참이다.
///   - 선분과 점은 늘 앞면이고 면 버리기와 깊이 밀기를 받지 않는다.
/// - 앞면의 방향은 면을 버리지 않아도 셰이더의 gl_FrontFacing 이 읽어 그대로 담는다.
///
/// # 인자
/// - `fixed_state`: GL 의 상태.
/// - `mode`: 그리는 도형의 GL 값. (TRIANGLES 같은 것)
/// - `target`: 그리는 판의 꼴.
///
/// # 돌려줌
/// 고정 상태와 스텐실 기준값과 섞기 색. 장치의 표에 없거나 다른 장치가 못 하는 상태면 까닭.
//==============================================================================
pub(crate) fn build_draw_state(fixed_state: &GlFixedState, mode: u32, target: &TargetSignature) -> Result<DrawState, String> {
	if fixed_state.is_rasterizer_discard {
		return Err(String::from("RASTERIZER_DISCARD 를 켠 그리기는 OpenGL 에서만 됩니다."));
	}
	if fixed_state.is_sample_coverage && target.sample_count > 1 {
		return Err(String::from("SAMPLE_COVERAGE 를 켠 그리기는 OpenGL 에서만 됩니다."));
	}
	let topology = find_topology(mode)?;
	let is_polygon = matches!(topology, Topology::Triangles | Topology::TriangleStrip);

	// 색.
	let mut color_attachment_mask = 0u8;
	for (index, draw_buffer) in fixed_state.draw_buffer_list.iter().enumerate() {
		match *draw_buffer {
			glow::NONE => {
			}
			// 화면은 색 판이 하나라 첫 출력만 그린다. (이름이 BACK 인지 BACK_LEFT 인지는 기기마다 다르고, 크롬은 모든 번호에 BACK 이라고 답한다)
			glow::BACK | glow::BACK_LEFT | glow::FRONT | glow::FRONT_LEFT => {
				color_attachment_mask |= (index == 0) as u8;
			}
			draw_buffer if draw_buffer == glow::COLOR_ATTACHMENT0 + index as u32 => {
				color_attachment_mask |= 1 << index;
			}
			draw_buffer => {
				return Err(format!("{} 번 출력을 다른 번호의 색 판(0x{:X})에 그리는 것은 OpenGL 에서만 됩니다.", index, draw_buffer));
			}
		}
	}
	// 붙은 것이 없는 자리에 그리는 것은 GL 에서 하는 일이 없다. (면을 뗀 판, 게임이 그릴 색 버퍼를 켠 깊이만의 판)
	color_attachment_mask &= target.colors.iter().enumerate().filter(|(_, format)| format.is_some()).fold(0u8, |mask, (index, _)| mask | 1 << index);
	let mut color_write = fixed_state.color_write_mask;
	if color_attachment_mask == 0 || color_write == [false; 4] {
		color_attachment_mask = 0;
		color_write = [false; 4];
	}
	let is_written_format_all = |is_matched: fn(TextureFormat) -> bool| target.colors.iter().enumerate().filter(|(index, _)| color_attachment_mask & (1 << index) != 0).all(|(_, format)| format.is_some_and(is_matched));
	let is_integer = color_attachment_mask != 0 && is_written_format_all(|format| format.is_integer());
	let is_clamped = is_written_format_all(|format| format.is_normalized());
	let mut blend = None;
	if fixed_state.is_blend && color_attachment_mask != 0 && !is_integer {
		let [source_color, target_color, source_alpha, target_alpha] = fixed_state.blend_factors;
		let (color, color_operation) = build_blend_part([source_color, target_color], fixed_state.blend_equations[0], color_write[0] || color_write[1] || color_write[2])?;
		let (alpha, alpha_operation) = build_blend_part([source_alpha, target_alpha], fixed_state.blend_equations[1], color_write[3])?;
		let copy_factors = [BlendFactor::One, BlendFactor::Zero];
		let is_copy = color == copy_factors && alpha == copy_factors && [color_operation, alpha_operation] == [BlendOperation::Add; 2];
		if !is_copy || !is_clamped {
			blend = Some(BlendState { color, alpha, operation: [color_operation, alpha_operation] });
		}
	}

	// 면.
	let cull = match (is_polygon && fixed_state.is_cull_face, fixed_state.cull_face_mode) {
		(false, _) => None,
		(true, glow::FRONT) => Some(Face::Front),
		(true, glow::BACK) => Some(Face::Back),
		(true, cull_face_mode) => return Err(format!("앞면이나 뒷면 하나를 버리는 것만 됩니다. (0x{:X}) 삼각형을 모두 버리려면 그리지 않습니다.", cull_face_mode)),
	};

	// 깊이.
	let mut depth = None;
	if fixed_state.is_depth_test && target.depth_stencil.is_some() {
		let compare = find_compare_function(fixed_state.depth_function)?;
		if compare != CompareFunction::Always || fixed_state.is_depth_written {
			depth = Some((compare, fixed_state.is_depth_written));
		}
	}
	let mut depth_bias = None;
	if is_polygon && fixed_state.is_polygon_offset && fixed_state.polygon_offset != [0.0; 2] {
		// 0 을 더하는 것은 -0 을 0 으로 모으려는 것이다.
		depth_bias = Some(fixed_state.polygon_offset.map(|value| (value + 0.0).to_bits()));
	}

	// 스텐실.
	let mut stencil = None;
	let mut stencil_reference = 0;
	if let (Some([front, back]), true) = (&fixed_state.stencil_faces, fixed_state.is_stencil_test && target.depth_stencil.is_some_and(|format| format.has_stencil())) {
		let (front, back) = match cull {
			Some(Face::Front) => (back, back),
			Some(Face::Back) => (front, front),
			None if !is_polygon => (front, front),
			None => (front, back),
		};
		let (front, back) = (StencilFaceUse::new(front, depth)?, StencilFaceUse::new(back, depth)?);
		if !front.is_idle() || !back.is_idle() {
			stencil_reference = merge_stencil_value(front.reference, back.reference, 0, "기준값")?;
			stencil = Some(StencilFaces {
				front: front.face,
				back: back.face,
				read_mask: merge_stencil_value(front.read_mask, back.read_mask, 0xFF, "읽기 마스크")?,
				write_mask: merge_stencil_value(front.write_mask, back.write_mask, 0, "쓰기 마스크")?,
			});
		}
	}

	let state = RenderState {
		topology,
		blend,
		color_write,
		color_attachment_mask,
		cull,
		is_front_counter_clockwise: !is_polygon || fixed_state.front_face != glow::CW,
		depth,
		stencil,
		depth_bias,
		is_alpha_to_coverage: fixed_state.is_alpha_to_coverage && target.sample_count > 1,
	};
	let blend_color = if blend.is_some_and(|blend| blend.uses_blend_color()) { fixed_state.blend_color } else { [0.0; 4] };
	Ok(DrawState { state, stencil_reference, blend_color })
}

//==============================================================================
/// 상태 캐시의 기억에서 그리기 하나를 정하는 GL 상태 읽기. (모르는 값만 GL 에 한 번씩 묻고 기억한다)
/// - 켜지 않은 기능의 값은 묻지 않는다. (끈 기능의 값은 기억하고 있어도 담지 않고 GL 의 처음 값으로 둔다)
///
/// # 인자
/// - `gl`: GL 컨텍스트. (그릴 판이 그리기에 묶여 있어야 한다, 그릴 색 버퍼와 스텐실 기준값은 묶인 판의 것이다)
/// - `target`: 그리는 판의 꼴.
//==============================================================================
pub(crate) fn read_fixed_state(gl: &GlContext, target: &TargetSignature) -> GlFixedState {
	if gl.find_installed().is_some() {
		return glstatecache::installed::read_fixed_state(gl, target);
	}
	let is_enabled = |capability: u32| unsafe { glstatecache::is_enabled(gl, capability) };
	let read_value = |parameter: u32| unsafe { glstatecache::get_parameter_i32(gl, parameter) } as u32;
	let [is_blend, is_cull_face, is_depth_test, is_stencil_test, is_polygon_offset] = [glow::BLEND, glow::CULL_FACE, glow::DEPTH_TEST, glow::STENCIL_TEST, glow::POLYGON_OFFSET_FILL].map(is_enabled);
	let has_stencil = target.depth_stencil.is_some_and(|format| format.has_stencil());
	GlFixedState {
		is_blend,
		blend_factors: if is_blend { [glow::BLEND_SRC_RGB, glow::BLEND_DST_RGB, glow::BLEND_SRC_ALPHA, glow::BLEND_DST_ALPHA].map(read_value) } else { [glow::ONE, glow::ZERO, glow::ONE, glow::ZERO] },
		blend_equations: if is_blend { [glow::BLEND_EQUATION_RGB, glow::BLEND_EQUATION_ALPHA].map(read_value) } else { [glow::FUNC_ADD; 2] },
		blend_color: if is_blend { glstatecache::read_blend_color(gl) } else { [0.0; 4] },
		color_write_mask: unsafe { glstatecache::get_parameter_bool_array::<4>(gl, glow::COLOR_WRITEMASK) },
		draw_buffer_list: glstatecache::read_draw_buffers(gl).0,
		is_cull_face,
		cull_face_mode: if is_cull_face { read_value(glow::CULL_FACE_MODE) } else { glow::BACK },
		front_face: read_value(glow::FRONT_FACE),
		is_depth_test,
		depth_function: if is_depth_test { read_value(glow::DEPTH_FUNC) } else { glow::LESS },
		is_depth_written: is_depth_test && unsafe { glstatecache::get_parameter_bool(gl, glow::DEPTH_WRITEMASK) },
		is_stencil_test,
		stencil_faces: (is_stencil_test && has_stencil).then(|| glstatecache::read_stencil_faces(gl)),
		is_polygon_offset,
		polygon_offset: if is_polygon_offset { glstatecache::read_polygon_offset(gl) } else { [0.0; 2] },
		is_alpha_to_coverage: is_enabled(glow::SAMPLE_ALPHA_TO_COVERAGE),
		is_sample_coverage: is_enabled(glow::SAMPLE_COVERAGE),
		is_rasterizer_discard: is_enabled(glow::RASTERIZER_DISCARD),
	}
}

//==============================================================================
/// 상태 캐시의 기억에서 그리기 하나의 고정 상태 짓기. (read_fixed_state 와 build_draw_state)
///
/// # 인자
/// - `gl`: GL 컨텍스트. (그릴 판이 그리기에 묶여 있어야 한다)
/// - `mode`: 그리는 도형의 GL 값.
/// - `target`: 그리는 판의 꼴. (GlContext::read_device_target_signature)
///
/// # 돌려줌
/// 고정 상태와 스텐실 기준값과 섞기 색. 장치의 표에 없거나 다른 장치가 못 하는 상태면 까닭.
//==============================================================================
pub(crate) fn read_draw_state(gl: &GlContext, mode: u32, target: &TargetSignature) -> Result<DrawState, String> {
	build_draw_state(&read_fixed_state(gl, target), mode, target)
}
