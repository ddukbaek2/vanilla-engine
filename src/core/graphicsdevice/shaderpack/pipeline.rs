//==============================================================================
//! 셰이더의 짝으로 그린 파이프라인의 꼴. (개발할 때 적어 꾸러미에 싣고, 게임이 켜질 때 백엔드가 뒤에서 미리 짓는다)
//! - 번호(손잡이)가 하나도 없다. 정점 속성은 구운 자리로, 판은 형식으로 적어 다른 실행, 다른 기계, 다른 백엔드에서 그대로 쓴다.
//! - 정점 묶음에 있어도 셰이더가 읽지 않는 속성은 없다. 거꾸로 셰이더가 읽는데 여기 없는 속성은 고정 값(set_constant_attribute)에서 읽는다.
//! - 바이트의 꼴은 꾸러미와 적은 파일(record.rs)이 같이 쓴다. 열거의 값은 아래 목록에서의 차례로 적는다. 목록의 뒤에 더하는 것은 되고, 차례를 바꾸면 꾸러미의 판을 올린다.
//==============================================================================
use super::{ByteReader, ByteWriter};
use crate::core::graphicsdevice::{BlendFactor, BlendOperation, BlendState, Face, RenderState, StencilFace, StencilFaces, TargetSignature, TextureFormat, Topology, VertexAttribute, VertexBufferLayout, VertexFormat, MAXIMUM_COLOR_ATTACHMENT_COUNT};
use crate::graphics3d::stencilstate::{CompareFunction, StencilOperation};

/// 정점 속성의 꼴.
const VERTEX_FORMAT_LIST: [VertexFormat; 7] = [VertexFormat::Float1, VertexFormat::Float2, VertexFormat::Float3, VertexFormat::Float4, VertexFormat::Uint16x4, VertexFormat::Uscaled16x4, VertexFormat::Unorm8x4];
/// 도형.
const TOPOLOGY_LIST: [Topology; 4] = [Topology::Triangles, Topology::TriangleStrip, Topology::Lines, Topology::Points];
/// 면.
const FACE_LIST: [Face; 2] = [Face::Front, Face::Back];
/// 섞기 인자.
const BLEND_FACTOR_LIST: [BlendFactor; 15] = [
	BlendFactor::Zero,
	BlendFactor::One,
	BlendFactor::SourceColor,
	BlendFactor::OneMinusSourceColor,
	BlendFactor::SourceAlpha,
	BlendFactor::OneMinusSourceAlpha,
	BlendFactor::TargetColor,
	BlendFactor::OneMinusTargetColor,
	BlendFactor::TargetAlpha,
	BlendFactor::OneMinusTargetAlpha,
	BlendFactor::ConstantColor,
	BlendFactor::OneMinusConstantColor,
	BlendFactor::ConstantAlpha,
	BlendFactor::OneMinusConstantAlpha,
	BlendFactor::SourceAlphaSaturate,
];
/// 섞기 식.
const BLEND_OPERATION_LIST: [BlendOperation; 5] = [BlendOperation::Add, BlendOperation::Subtract, BlendOperation::ReverseSubtract, BlendOperation::Minimum, BlendOperation::Maximum];
/// 견주기.
const COMPARE_FUNCTION_LIST: [CompareFunction; 8] = [CompareFunction::Never, CompareFunction::Less, CompareFunction::Equal, CompareFunction::LessEqual, CompareFunction::Greater, CompareFunction::NotEqual, CompareFunction::GreaterEqual, CompareFunction::Always];
/// 스텐실의 연산.
const STENCIL_OPERATION_LIST: [StencilOperation; 8] = [StencilOperation::Keep, StencilOperation::Zero, StencilOperation::Replace, StencilOperation::Increment, StencilOperation::Decrement, StencilOperation::Invert, StencilOperation::IncrementWrap, StencilOperation::DecrementWrap];
/// 판에 붙일 수 있는 형식.
const TARGET_FORMAT_LIST: [TextureFormat; 15] = [
	TextureFormat::R8Unorm,
	TextureFormat::R8Uint,
	TextureFormat::Rg16Uint,
	TextureFormat::Rgba16Uint,
	TextureFormat::Rgba8Unorm,
	TextureFormat::Rgba8UnormSrgb,
	TextureFormat::Rgb10A2Unorm,
	TextureFormat::Rgba16Float,
	TextureFormat::Rgba32Float,
	TextureFormat::Rgb8Unorm,
	TextureFormat::Rgb16Float,
	TextureFormat::Rgb32Float,
	TextureFormat::Depth16,
	TextureFormat::Depth24,
	TextureFormat::Depth24Stencil8,
];

//==============================================================================
/// 셰이더의 짝으로 그린 파이프라인 하나의 꼴. (PipelineDescriptor 에서 번호를 값으로 바꾼 것)
/// - 백엔드는 프로그램을 짓거나 꾸러미를 실을 때 이것으로 파이프라인을 미리 짓는다. 같은 것을 뒤에 set_pipeline 으로 고르면 이미 있어야 한다.
/// - PipelineDescriptor 와 다른 곳은 셋이다.
///   - 정점 묶음의 꼴이 번호가 아니라 목록이고, 속성의 자리가 구운 자리(ShaderAttribute::location, 행렬은 열마다 하나)다.
///   - 셰이더가 읽지 않는 속성은 뺐다. 셰이더가 읽는데 목록에 없는 속성은 고정 값에서 읽는다.
///   - is_screen 이면 target 은 적은 기계의 화면이다. 화면의 형식과 표본 수는 기계와 백엔드마다 다르므로 그 장치의 화면의 꼴(read_target_signature 에 None 을 준 답)로 바꿔 짓는다.
/// - 적은 기계가 받지 않던 형식이나 표본 수로 그리는 기계에서는 맞는 것이 없을 수 있다. 그때는 그리는 순간에 짓는다.
///
/// # 예제
/// 화면에 그린 것이면 이 장치의 화면의 꼴로 바꾸기
/// ```rust
/// use vanilla::graphicsdevice::shaderpack::ShaderPipeline;
/// use vanilla::graphicsdevice::{GraphicsDevice, NullDevice, TargetSignature};
///
/// fn read_target(device: &dyn GraphicsDevice, pipeline: &ShaderPipeline) -> TargetSignature {
/// 	if pipeline.is_screen { device.read_target_signature(None) } else { pipeline.target }
/// }
///
/// assert_eq!(NullDevice::new(4).read_target_signature(None).sample_count, 4);
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ShaderPipeline {
	/// 셰이더가 읽는 정점 속성. (location 은 구운 자리이고 그 차례로 놓는다)
	pub attributes: Vec<VertexAttribute>,
	/// 정점 묶음의 칸마다의 걸음. (셰이더가 읽지 않는 칸도 있다)
	pub layouts: Vec<VertexBufferLayout>,
	/// 고정 상태.
	pub state: RenderState,
	/// 판의 꼴.
	pub target: TargetSignature,
	/// 화면에 그렸는지.
	pub is_screen: bool,
}

//==============================================================================
/// 목록에서의 차례. (없는 값이면 까닭)
//==============================================================================
fn find_index<T: Copy + PartialEq + std::fmt::Debug>(value: T, choice_list: &[T]) -> Result<u8, String> {
	choice_list.iter().position(|choice| *choice == value).map(|index| index as u8).ok_or_else(|| format!("파이프라인에 적을 수 없는 값이다. ({:?})", value))
}

//==============================================================================
/// 있거나 없는 값의 차례 쓰기. (없으면 255)
//==============================================================================
fn write_optional_index<T: Copy + PartialEq + std::fmt::Debug>(writer: &mut ByteWriter, value: Option<T>, choice_list: &[T]) -> Result<(), String> {
	writer.write_u8(match value {
		Some(value) => find_index(value, choice_list)?,
		None => u8::MAX,
	});
	Ok(())
}

//==============================================================================
/// 목록에서의 차례를 값으로.
//==============================================================================
fn read_choice<T: Copy>(reader: &mut ByteReader, choice_list: &[T]) -> Result<T, String> {
	let index = reader.read_u8()?;
	choice_list.get(usize::from(index)).copied().ok_or_else(|| format!("셰이더 꾸러미가 깨졌다. (파이프라인의 모르는 값 {})", index))
}

//==============================================================================
/// 있거나 없는 값 읽기. (255 면 None)
//==============================================================================
fn read_optional_choice<T: Copy>(reader: &mut ByteReader, choice_list: &[T]) -> Result<Option<T>, String> {
	if reader.bytes.first() == Some(&u8::MAX) {
		reader.read_u8()?;
		return Ok(None);
	}
	read_choice(reader, choice_list).map(Some)
}

//==============================================================================
/// 스텐실의 한 면 쓰기.
//==============================================================================
fn write_stencil_face(writer: &mut ByteWriter, face: &StencilFace) -> Result<(), String> {
	writer.write_u8(find_index(face.compare, &COMPARE_FUNCTION_LIST)?);
	for operation in face.operations {
		writer.write_u8(find_index(operation, &STENCIL_OPERATION_LIST)?);
	}
	Ok(())
}

//==============================================================================
/// 스텐실의 한 면 읽기.
//==============================================================================
fn read_stencil_face(reader: &mut ByteReader) -> Result<StencilFace, String> {
	let compare = read_choice(reader, &COMPARE_FUNCTION_LIST)?;
	let mut operations = [StencilOperation::Keep; 3];
	for operation in &mut operations {
		*operation = read_choice(reader, &STENCIL_OPERATION_LIST)?;
	}
	Ok(StencilFace { compare, operations })
}

//==============================================================================
/// 파이프라인의 꼴 하나 쓰기.
///
/// # 인자
/// - `writer`: 쓸 곳.
/// - `pipeline`: 꼴.
///
/// # 돌려줌
/// 적을 수 없는 값(압축 형식의 판 같은 것)이면 까닭. (이때 앞부분은 이미 썼다)
//==============================================================================
pub(super) fn write_pipeline(writer: &mut ByteWriter, pipeline: &ShaderPipeline) -> Result<(), String> {
	writer.write_u32(pipeline.attributes.len() as u32);
	for attribute in &pipeline.attributes {
		writer.write_u32(attribute.location);
		writer.write_u32(attribute.buffer_slot);
		writer.write_u8(find_index(attribute.format, &VERTEX_FORMAT_LIST)?);
		writer.write_u32(attribute.offset);
	}
	writer.write_u32(pipeline.layouts.len() as u32);
	for layout in &pipeline.layouts {
		writer.write_u32(layout.stride);
		writer.write_u8(u8::from(layout.is_per_instance));
	}
	let state = &pipeline.state;
	writer.write_u8(find_index(state.topology, &TOPOLOGY_LIST)?);
	writer.write_u8(u8::from(state.blend.is_some()));
	if let Some(blend) = &state.blend {
		for factor in blend.color.into_iter().chain(blend.alpha) {
			writer.write_u8(find_index(factor, &BLEND_FACTOR_LIST)?);
		}
		for operation in blend.operation {
			writer.write_u8(find_index(operation, &BLEND_OPERATION_LIST)?);
		}
	}
	for is_written in state.color_write {
		writer.write_u8(u8::from(is_written));
	}
	writer.write_u8(state.color_attachment_mask);
	write_optional_index(writer, state.cull, &FACE_LIST)?;
	writer.write_u8(u8::from(state.is_front_counter_clockwise));
	write_optional_index(writer, state.depth.map(|(compare, _)| compare), &COMPARE_FUNCTION_LIST)?;
	writer.write_u8(u8::from(state.depth.is_some_and(|(_, is_written)| is_written)));
	writer.write_u8(u8::from(state.stencil.is_some()));
	if let Some(stencil) = &state.stencil {
		write_stencil_face(writer, &stencil.front)?;
		write_stencil_face(writer, &stencil.back)?;
		writer.write_u8(stencil.read_mask);
		writer.write_u8(stencil.write_mask);
	}
	writer.write_option(state.depth_bias);
	writer.write_u8(u8::from(state.is_alpha_to_coverage));
	for format in pipeline.target.colors {
		write_optional_index(writer, format, &TARGET_FORMAT_LIST)?;
	}
	write_optional_index(writer, pipeline.target.depth_stencil, &TARGET_FORMAT_LIST)?;
	writer.write_u8(pipeline.target.sample_count);
	writer.write_u8(u8::from(pipeline.is_screen));
	Ok(())
}

//==============================================================================
/// 파이프라인의 꼴 하나 읽기.
//==============================================================================
pub(super) fn read_pipeline(reader: &mut ByteReader) -> Result<ShaderPipeline, String> {
	let mut attributes = Vec::new();
	for _ in 0..reader.read_u32()? {
		attributes.push(VertexAttribute { location: reader.read_u32()?, buffer_slot: reader.read_u32()?, format: read_choice(reader, &VERTEX_FORMAT_LIST)?, offset: reader.read_u32()? });
	}
	let mut layouts = Vec::new();
	for _ in 0..reader.read_u32()? {
		layouts.push(VertexBufferLayout { stride: reader.read_u32()?, is_per_instance: reader.read_flag()? });
	}
	// 백엔드가 칸의 번호로 걸음을 바로 찾는다.
	if attributes.iter().any(|attribute| attribute.buffer_slot as usize >= layouts.len()) {
		return Err(String::from("셰이더 꾸러미가 깨졌다. (파이프라인의 속성이 없는 칸을 읽는다)"));
	}
	let topology = read_choice(reader, &TOPOLOGY_LIST)?;
	let blend = if reader.read_flag()? {
		let mut factor_list = [BlendFactor::Zero; 4];
		for factor in &mut factor_list {
			*factor = read_choice(reader, &BLEND_FACTOR_LIST)?;
		}
		let operation = [read_choice(reader, &BLEND_OPERATION_LIST)?, read_choice(reader, &BLEND_OPERATION_LIST)?];
		Some(BlendState { color: [factor_list[0], factor_list[1]], alpha: [factor_list[2], factor_list[3]], operation })
	}
	else {
		None
	};
	let color_write = [reader.read_flag()?, reader.read_flag()?, reader.read_flag()?, reader.read_flag()?];
	let color_attachment_mask = reader.read_u8()?;
	let cull = read_optional_choice(reader, &FACE_LIST)?;
	let is_front_counter_clockwise = reader.read_flag()?;
	let compare = read_optional_choice(reader, &COMPARE_FUNCTION_LIST)?;
	let is_depth_written = reader.read_flag()?;
	let stencil = if reader.read_flag()? { Some(StencilFaces { front: read_stencil_face(reader)?, back: read_stencil_face(reader)?, read_mask: reader.read_u8()?, write_mask: reader.read_u8()? }) } else { None };
	let depth_bias = reader.read_option()?;
	let is_alpha_to_coverage = reader.read_flag()?;
	let mut colors = [None; MAXIMUM_COLOR_ATTACHMENT_COUNT];
	for format in &mut colors {
		*format = read_optional_choice(reader, &TARGET_FORMAT_LIST)?;
	}
	let target = TargetSignature { colors, depth_stencil: read_optional_choice(reader, &TARGET_FORMAT_LIST)?, sample_count: reader.read_u8()? };
	Ok(ShaderPipeline {
		attributes,
		layouts,
		state: RenderState { topology, blend, color_write, color_attachment_mask, cull, is_front_counter_clockwise, depth: compare.map(|compare| (compare, is_depth_written)), stencil, depth_bias, is_alpha_to_coverage },
		target,
		is_screen: reader.read_flag()?,
	})
}

//==============================================================================
/// 짝 하나의 목록을 덩어리의 바이트로. (바이트의 차례로 놓고 같은 것은 하나만, 넘긴 차례가 달라도 같은 바이트다)
//==============================================================================
pub(super) fn write_pipeline_list(pipeline_list: &[ShaderPipeline]) -> Result<(u32, Vec<u8>), String> {
	let mut bytes_set = std::collections::BTreeSet::new();
	for pipeline in pipeline_list {
		let mut writer = ByteWriter::default();
		write_pipeline(&mut writer, pipeline)?;
		bytes_set.insert(writer.bytes);
	}
	Ok((bytes_set.len() as u32, bytes_set.into_iter().flatten().collect()))
}

//==============================================================================
/// 덩어리의 바이트에서 목록 읽기.
///
/// # 인자
/// - `bytes`: 덩어리.
/// - `count`: 목록에 적힌 수.
//==============================================================================
pub(super) fn read_pipeline_list(bytes: &[u8], count: u32) -> Result<Vec<ShaderPipeline>, String> {
	let mut reader = ByteReader::new(bytes);
	let mut pipeline_list = Vec::new();
	for _ in 0..count {
		pipeline_list.push(read_pipeline(&mut reader)?);
	}
	reader.finish()?;
	Ok(pipeline_list)
}

#[cfg(test)]
pub(super) mod tests {
	use super::*;

	//==============================================================================
	/// 흔한 꼴 하나. (다른 시험도 쓴다)
	//==============================================================================
	pub(in super::super) fn create_pipeline() -> ShaderPipeline {
		let mut target = TargetSignature { depth_stencil: Some(TextureFormat::Depth24Stencil8), sample_count: 4, ..TargetSignature::EMPTY };
		target.colors[0] = Some(TextureFormat::Rgba16Float);
		ShaderPipeline {
			attributes: vec![VertexAttribute { location: 0, buffer_slot: 0, format: VertexFormat::Float3, offset: 0 }, VertexAttribute { location: 3, buffer_slot: 1, format: VertexFormat::Uscaled16x4, offset: 8 }],
			layouts: vec![VertexBufferLayout { stride: 32, is_per_instance: false }, VertexBufferLayout { stride: 16, is_per_instance: true }],
			state: RenderState {
				topology: Topology::Triangles,
				blend: None,
				color_write: [true, true, true, false],
				color_attachment_mask: 1,
				cull: Some(Face::Back),
				is_front_counter_clockwise: true,
				depth: Some((CompareFunction::LessEqual, true)),
				stencil: None,
				depth_bias: None,
				is_alpha_to_coverage: false,
			},
			target,
			is_screen: false,
		}
	}

	//==============================================================================
	/// 꼴 하나를 썼다가 읽기.
	//==============================================================================
	fn copy_through_bytes(pipeline: &ShaderPipeline) -> ShaderPipeline {
		let mut writer = ByteWriter::default();
		write_pipeline(&mut writer, pipeline).expect("쓰기");
		let mut reader = ByteReader::new(&writer.bytes);
		let copied = read_pipeline(&mut reader).expect("읽기");
		reader.finish().expect("남은 것 없음");
		copied
	}

	//==============================================================================
	/// 모든 열거의 값과 있고 없음이 그대로 돌아온다.
	//==============================================================================
	#[test]
	fn every_value_survives() {
		let base = create_pipeline();
		let check = |edit: &dyn Fn(&mut ShaderPipeline)| {
			let mut pipeline = base.clone();
			edit(&mut pipeline);
			assert_eq!(copy_through_bytes(&pipeline), pipeline);
		};
		check(&|_| {});
		check(&|pipeline| *pipeline = ShaderPipeline { attributes: Vec::new(), layouts: Vec::new(), is_screen: true, target: TargetSignature::EMPTY, ..pipeline.clone() });
		VERTEX_FORMAT_LIST.iter().for_each(|format| check(&|pipeline| pipeline.attributes[1].format = *format));
		TOPOLOGY_LIST.iter().for_each(|topology| check(&|pipeline| pipeline.state.topology = *topology));
		[None, Some(Face::Front), Some(Face::Back)].iter().for_each(|cull| check(&|pipeline| pipeline.state.cull = *cull));
		for (index, factor) in BLEND_FACTOR_LIST.iter().enumerate() {
			let other = BLEND_FACTOR_LIST[(index + 5) % BLEND_FACTOR_LIST.len()];
			check(&|pipeline| pipeline.state.blend = Some(BlendState { color: [*factor, other], alpha: [other, *factor], operation: [BLEND_OPERATION_LIST[index % 5], BLEND_OPERATION_LIST[(index + 2) % 5]] }));
		}
		for (index, compare) in COMPARE_FUNCTION_LIST.iter().enumerate() {
			check(&|pipeline| pipeline.state.depth = Some((*compare, index % 2 == 0)));
			let front = StencilFace { compare: *compare, operations: [STENCIL_OPERATION_LIST[index], STENCIL_OPERATION_LIST[(index + 1) % 8], STENCIL_OPERATION_LIST[(index + 2) % 8]] };
			let back = StencilFace { compare: COMPARE_FUNCTION_LIST[(index + 3) % 8], operations: [STENCIL_OPERATION_LIST[(index + 5) % 8]; 3] };
			check(&|pipeline| pipeline.state.stencil = Some(StencilFaces { front, back, read_mask: 0x7F, write_mask: index as u8 }));
		}
		check(&|pipeline| pipeline.state.depth = None);
		check(&|pipeline| pipeline.state.depth_bias = Some([1.5f32.to_bits(), (-2.0f32).to_bits()]));
		check(&|pipeline| pipeline.state = RenderState { is_alpha_to_coverage: true, is_front_counter_clockwise: false, color_write: [false; 4], color_attachment_mask: 0xA5, ..pipeline.state });
		for (index, format) in TARGET_FORMAT_LIST.iter().enumerate() {
			check(&|pipeline| {
				pipeline.target.colors[index % MAXIMUM_COLOR_ATTACHMENT_COUNT] = Some(*format);
				pipeline.target.depth_stencil = Some(*format);
			});
		}
	}

	//==============================================================================
	/// 적는 번호는 열거에 적힌 차례다. (목록에서 빠졌거나 차례가 어긋난 값이 있으면 여기서 드러난다)
	//==============================================================================
	#[test]
	fn numbers_follow_the_declarations() {
		assert!(VERTEX_FORMAT_LIST.iter().enumerate().all(|(index, value)| *value as usize == index) && VERTEX_FORMAT_LIST.len() == VertexFormat::Unorm8x4 as usize + 1);
		assert!(TOPOLOGY_LIST.iter().enumerate().all(|(index, value)| *value as usize == index) && TOPOLOGY_LIST.len() == Topology::Points as usize + 1);
		assert!(BLEND_FACTOR_LIST.iter().enumerate().all(|(index, value)| *value as usize == index) && BLEND_FACTOR_LIST.len() == BlendFactor::SourceAlphaSaturate as usize + 1);
		assert!(BLEND_OPERATION_LIST.iter().enumerate().all(|(index, value)| *value as usize == index) && BLEND_OPERATION_LIST.len() == BlendOperation::Maximum as usize + 1);
		assert!(COMPARE_FUNCTION_LIST.iter().enumerate().all(|(index, value)| *value as usize == index) && COMPARE_FUNCTION_LIST.len() == CompareFunction::Always as usize + 1);
		assert!(STENCIL_OPERATION_LIST.iter().enumerate().all(|(index, value)| *value as usize == index) && STENCIL_OPERATION_LIST.len() == StencilOperation::DecrementWrap as usize + 1);
	}

	//==============================================================================
	/// 목록은 차례와 겹침에 상관없이 같은 바이트이고, 깨진 것은 까닭을 준다.
	//==============================================================================
	#[test]
	fn lists_are_sorted_and_checked() {
		let first = create_pipeline();
		let second = ShaderPipeline { is_screen: true, ..first.clone() };
		let (count, bytes) = write_pipeline_list(&[first.clone(), second.clone(), first.clone()]).expect("쓰기");
		assert_eq!((count, &bytes), (2, &write_pipeline_list(&[second.clone(), first.clone()]).expect("쓰기").1));
		let read_list = read_pipeline_list(&bytes, count).expect("읽기");
		assert!(read_list.len() == 2 && read_list.contains(&first) && read_list.contains(&second));
		assert!(read_pipeline_list(&bytes, 3).is_err() && read_pipeline_list(&bytes, 1).is_err() && read_pipeline_list(&bytes[..bytes.len() - 1], 2).is_err());
		// 없는 칸을 읽는 속성.
		let mut broken = first;
		broken.layouts.pop();
		let (count, bytes) = write_pipeline_list(&[broken]).expect("쓰기");
		assert!(read_pipeline_list(&bytes, count).unwrap_err().contains("칸"));
	}
}
