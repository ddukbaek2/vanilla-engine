//==============================================================================
//! DirectX 12 의 변형 짓기. (정수 속성의 변형은 Vulkan 도 쓴다) (자리를 다 매긴 두 단계의 SPIR-V 를 고친다, 옮긴 글은 고치지 않는다)
//! - 정수 속성: 실수로 읽는 정점 속성을 uint 로 받아 실수로 바꿔 넣는다. (DXGI 에는 정수를 그 값의 실수로 읽는 정점 형식이 없다)
//! - 점: 점 하나를 인스턴스 하나로 보고 사각형의 꼭짓점 넷을 낸다. (DirectX 12 의 점은 늘 한 화소다)
//! - 언제 고르고 어떻게 거는지는 엔진의 src/core/graphicsdevice/shaderpack.rs 머리말에 있다.
//==============================================================================
use crate::reflection::{count_locations, LinkedPair};
use crate::spirv::{built_in, decoration, opcode, storage_class, Instruction, Module, ModuleIndex, SpirvType};
use vanilla::graphicsdevice::shaderpack::{ShaderComponent, ShaderReflection, ShaderVariantKind, FRAGMENT_STAGE, POINT_CONSTANT_BINDING, POINT_CONSTANT_SPACE, VERTEX_STAGE};

/// 늘 정수 속성의 변형을 짓는 이름. (엔진의 스킨 메시가 관절 번호를 이 이름으로 잇는다)
pub const JOINT_ATTRIBUTE_NAME: &str = "vertexJoints";
/// 점 안의 자리를 넘기는 단계 사이 값의 이름.
const POINT_COORDINATE_NAME: &str = "vanillaPointCoordinate";
/// 점의 상수에서 칸의 차례. (뷰포트의 크기, first, 인스턴스 번호)
const POINT_CONSTANT_LIST: [(&str, u32); 3] = [("viewportSize", 0), ("firstVertex", 8), ("instanceIndex", 12)];

//==============================================================================
/// 지은 변형 하나.
//==============================================================================
pub struct ModuleVariant {
	/// 갈래.
	pub kind: ShaderVariantKind,
	/// 정수로 받는 속성의 이름. (자리의 차례)
	pub integer_attributes: Vec<String>,
	/// 정점.
	pub vertex: Module,
	/// 조각. (None 이면 본래 것)
	pub fragment: Option<Module>,
}

//==============================================================================
/// 정수 속성의 변형이 바꿀 속성. (글이 실수나 실수 벡터로 적은 것만)
///
/// # 인자
/// - `reflection`: 짝의 되비추기 자료.
/// - `name_list`: vertexJoints 말고 더 바꿀 이름.
///
/// # 돌려줌
/// 이름들. (자리의 차례, 없으면 빈 것)
//==============================================================================
pub fn list_integer_attributes(reflection: &ShaderReflection, name_list: &[String]) -> Vec<String> {
	let is_chosen = |name: &str| name == JOINT_ATTRIBUTE_NAME || name_list.iter().any(|chosen_name| chosen_name == name);
	reflection.attributes.iter().filter(|attribute| is_chosen(&attribute.name) && attribute.value_type.component == ShaderComponent::Float && attribute.value_type.column_count == 1).map(|attribute| attribute.name.clone()).collect()
}

//==============================================================================
/// 짝의 변형 모두 짓기. (정수 속성과 점이 겹친 것은 짓지 않는다)
///
/// # 인자
/// - `linked`: 맞춘 짝.
/// - `name_list`: vertexJoints 말고 정수로 받는 변형을 지을 속성의 이름.
///
/// # 돌려줌
/// 변형들. (갈래의 차례, 해당하지 않으면 빈 것)
//==============================================================================
pub fn create_variants(linked: &LinkedPair, name_list: &[String]) -> Vec<ModuleVariant> {
	let mut variant_list = Vec::new();
	let integer_attributes = list_integer_attributes(&linked.reflection, name_list);
	if !integer_attributes.is_empty() {
		let mut vertex = linked.modules[VERTEX_STAGE].clone();
		let location_list: Vec<u32> = integer_attributes.iter().filter_map(|name| linked.reflection.find_attribute(name)).collect();
		read_attributes_as_integers(&mut vertex, &location_list);
		variant_list.push(ModuleVariant { kind: ShaderVariantKind::IntegerAttributes, integer_attributes, vertex, fragment: None });
	}
	if linked.reflection.features.writes_point_size {
		let mut vertex = linked.modules[VERTEX_STAGE].clone();
		let mut fragment = linked.reflection.features.reads_point_coordinate.then(|| linked.modules[FRAGMENT_STAGE].clone());
		expand_points(&mut vertex, fragment.as_mut());
		variant_list.push(ModuleVariant { kind: ShaderVariantKind::PointQuads, integer_attributes: Vec::new(), vertex, fragment });
	}
	variant_list
}

//==============================================================================
/// 고른 자리의 실수 속성을 uint 로 받기. (셰이더의 코드는 그대로 읽고, 앞에서 한 번 바꿔 넣는다)
//==============================================================================
fn read_attributes_as_integers(module: &mut Module, location_list: &[u32]) {
	let index = ModuleIndex::new(module);
	let integer_type = module.find_or_create_global(opcode::TYPE_INT, |id| vec![id, 32, 0], 0);
	let mut prologue = Vec::new();
	for location in location_list {
		let Some(attribute) = index.variable_list.iter().find(|variable| variable.storage_class == storage_class::INPUT && index.get_decoration(variable.id, decoration::LOCATION) == Some(*location)) else {
			continue;
		};
		let input_type = match index.get_type(attribute.type_id) {
			Some(SpirvType::Vector(_, count)) => module.find_or_create_global(opcode::TYPE_VECTOR, |id| vec![id, integer_type, *count], 0),
			_ => integer_type,
		};
		let name = index.get_name(attribute.id);
		module.make_private(attribute);
		module.set_name(attribute.id, &format!("{}Value", name));
		let input = module.add_variable(storage_class::INPUT, input_type, name);
		module.set_decoration(input, decoration::LOCATION, *location);
		let [integer_value, value] = std::array::from_fn(|_| module.create_id());
		prologue.extend([
			Instruction::new(opcode::LOAD, &[input_type, integer_value, input]),
			Instruction::new(opcode::CONVERT_U_TO_F, &[attribute.type_id, value, integer_value]),
			Instruction::new(opcode::STORE, &[attribute.id, value]),
		]);
	}
	module.wrap_vertex_entry(prologue, Vec::new());
}

//==============================================================================
/// 점 하나를 사각형으로 펼치기. (fragment 를 주면 gl_PointCoord 를 정점이 넘긴 값으로 바꾼다)
/// - 꼭짓점의 번호 0 ~ 3 은 왼쪽 아래, 오른쪽 아래, 왼쪽 위, 오른쪽 위다. (GL 의 축으로, 이어진 삼각형)
/// - 자리는 가운데에서 크기의 절반씩 민 것이고 z 와 w 는 가운데의 것이라, 가까운 면과 먼 면은 가운데로 자르고 옆은 걸친 만큼 그린다. (OpenGL ES 3.0 의 2.18)
/// - 넘기는 자리는 판의 첫 행(GL 의 아래) 쪽이 0 이다. 다듬은 조각 글이 y 를 1 에서 빼 GL 의 값이 된다. (source.rs)
//==============================================================================
fn expand_points(vertex: &mut Module, fragment: Option<&mut Module>) {
	let index = ModuleIndex::new(vertex);
	let (Some((block, position_member, position_type)), Some((_, size_member, float_type))) = (index.find_output_member(built_in::POSITION), index.find_output_member(built_in::POINT_SIZE)) else {
		return;
	};
	let integer_type = vertex.find_or_create_global(opcode::TYPE_INT, |id| vec![id, 32, 1], 0);
	let pair_type = vertex.find_or_create_global(opcode::TYPE_VECTOR, |id| vec![id, float_type, 2], 0);
	let boolean_type = vertex.find_or_create_global(opcode::TYPE_BOOL, |id| vec![id], 0);
	let integer_list: [u32; 4] = std::array::from_fn(|value| vertex.find_or_create_global(opcode::CONSTANT, |id| vec![integer_type, id, value as u32], 1));
	let [zero, one] = [0.0f32, 1.0].map(|value| vertex.find_or_create_global(opcode::CONSTANT, |id| vec![float_type, id, value.to_bits()], 1));
	// 상수 블록. (뷰포트의 크기, first, 인스턴스 번호)
	let settings_type = vertex.create_id();
	let settings_pointer_types = [pair_type, integer_type].map(|member_type| vertex.find_or_create_global(opcode::TYPE_POINTER, |id| vec![id, storage_class::UNIFORM, member_type], 0));
	vertex.add_global(Instruction::new(opcode::TYPE_STRUCT, &[settings_type, pair_type, integer_type, integer_type]));
	vertex.set_name(settings_type, "VanillaPointSettings");
	vertex.add_annotation(Instruction::new(opcode::DECORATE, &[settings_type, decoration::BLOCK]));
	for (member, (name, byte_offset)) in (0..).zip(POINT_CONSTANT_LIST) {
		vertex.set_member_name(settings_type, member, name);
		vertex.add_annotation(Instruction::new(opcode::MEMBER_DECORATE, &[settings_type, member, decoration::OFFSET, byte_offset]));
	}
	let settings = vertex.add_variable(storage_class::UNIFORM, settings_type, "vanillaPointSettings");
	vertex.set_decoration(settings, decoration::BINDING, POINT_CONSTANT_BINDING);
	vertex.set_decoration(settings, decoration::DESCRIPTOR_SET, POINT_CONSTANT_SPACE);
	// gl_VertexID 는 인스턴스 번호에 first 를 더한 것이고 gl_InstanceID 는 상수다. 셰이더가 읽는 것만 채운다.
	let mut prologue = Vec::new();
	let vertex_index = index.find_built_in_input(built_in::VERTEX_INDEX);
	let instance_index = index.find_built_in_input(built_in::INSTANCE_INDEX);
	if let Some(variable) = &vertex_index {
		vertex.make_private(variable);
		vertex.set_name(variable.id, "vanillaVertexIndex");
	}
	if let Some(variable) = &instance_index {
		vertex.make_private(variable);
		vertex.set_name(variable.id, "vanillaInstanceIndex");
		let [chain, value] = std::array::from_fn(|_| vertex.create_id());
		prologue.extend([
			Instruction::new(opcode::ACCESS_CHAIN, &[settings_pointer_types[1], chain, settings, integer_list[2]]),
			Instruction::new(opcode::LOAD, &[integer_type, value, chain]),
			Instruction::new(opcode::STORE, &[variable.id, value]),
		]);
	}
	if let Some(variable) = &vertex_index {
		let point_index = vertex.add_variable(storage_class::INPUT, integer_type, "gl_InstanceIndex");
		vertex.set_decoration(point_index, decoration::BUILT_IN, built_in::INSTANCE_INDEX);
		let [chain, first, number, sum] = std::array::from_fn(|_| vertex.create_id());
		prologue.extend([
			Instruction::new(opcode::ACCESS_CHAIN, &[settings_pointer_types[1], chain, settings, integer_list[1]]),
			Instruction::new(opcode::LOAD, &[integer_type, first, chain]),
			Instruction::new(opcode::LOAD, &[integer_type, number, point_index]),
			Instruction::new(opcode::I_ADD, &[integer_type, sum, first, number]),
			Instruction::new(opcode::STORE, &[variable.id, sum]),
		]);
	}
	let corner = vertex.add_variable(storage_class::INPUT, integer_type, "gl_VertexIndex");
	vertex.set_decoration(corner, decoration::BUILT_IN, built_in::VERTEX_INDEX);
	let output_pointer_types = [position_type, float_type].map(|member_type| vertex.find_or_create_global(opcode::TYPE_POINTER, |id| vec![id, storage_class::OUTPUT, member_type], 0));
	let member_constants = [position_member, size_member].map(|member| vertex.find_or_create_global(opcode::CONSTANT, |id| vec![integer_type, id, member], 1));
	let [number, column_bit, row_bit, column, row, coordinate] = std::array::from_fn(|_| vertex.create_id());
	let [position_chain, position, size_chain, written_size, is_small, size] = std::array::from_fn(|_| vertex.create_id());
	let [doubled, ones, corner_offset, pixel_offset, viewport_chain, viewport_size, scaled_offset, scale, offset] = std::array::from_fn(|_| vertex.create_id());
	let [offset_x, offset_y, offset_vector, moved_position] = std::array::from_fn(|_| vertex.create_id());
	let mut epilogue = vec![
		// 꼭짓점의 자리 0 ~ 1.
		Instruction::new(opcode::LOAD, &[integer_type, number, corner]),
		Instruction::new(opcode::BITWISE_AND, &[integer_type, column_bit, number, integer_list[1]]),
		Instruction::new(opcode::SHIFT_RIGHT_ARITHMETIC, &[integer_type, row_bit, number, integer_list[1]]),
		Instruction::new(opcode::CONVERT_S_TO_F, &[float_type, column, column_bit]),
		Instruction::new(opcode::CONVERT_S_TO_F, &[float_type, row, row_bit]),
		Instruction::new(opcode::COMPOSITE_CONSTRUCT, &[pair_type, coordinate, column, row]),
		// 크기는 1 아래로 내려가지 않는다.
		Instruction::new(opcode::ACCESS_CHAIN, &[output_pointer_types[1], size_chain, block, member_constants[1]]),
		Instruction::new(opcode::LOAD, &[float_type, written_size, size_chain]),
		Instruction::new(opcode::F_ORD_LESS_THAN, &[boolean_type, is_small, written_size, one]),
		Instruction::new(opcode::SELECT, &[float_type, size, is_small, one, written_size]),
		// (자리 * 2 - 1) * 크기 / 뷰포트 * w.
		Instruction::new(opcode::ACCESS_CHAIN, &[output_pointer_types[0], position_chain, block, member_constants[0]]),
		Instruction::new(opcode::LOAD, &[position_type, position, position_chain]),
		Instruction::new(opcode::COMPOSITE_CONSTRUCT, &[pair_type, ones, one, one]),
		Instruction::new(opcode::F_ADD, &[pair_type, doubled, coordinate, coordinate]),
		Instruction::new(opcode::F_SUB, &[pair_type, corner_offset, doubled, ones]),
		Instruction::new(opcode::VECTOR_TIMES_SCALAR, &[pair_type, pixel_offset, corner_offset, size]),
		Instruction::new(opcode::ACCESS_CHAIN, &[settings_pointer_types[0], viewport_chain, settings, integer_list[0]]),
		Instruction::new(opcode::LOAD, &[pair_type, viewport_size, viewport_chain]),
		Instruction::new(opcode::F_DIV, &[pair_type, scaled_offset, pixel_offset, viewport_size]),
		Instruction::new(opcode::COMPOSITE_EXTRACT, &[float_type, scale, position, 3]),
		Instruction::new(opcode::VECTOR_TIMES_SCALAR, &[pair_type, offset, scaled_offset, scale]),
		Instruction::new(opcode::COMPOSITE_EXTRACT, &[float_type, offset_x, offset, 0]),
		Instruction::new(opcode::COMPOSITE_EXTRACT, &[float_type, offset_y, offset, 1]),
		Instruction::new(opcode::COMPOSITE_CONSTRUCT, &[position_type, offset_vector, offset_x, offset_y, zero, zero]),
		Instruction::new(opcode::F_ADD, &[position_type, moved_position, position, offset_vector]),
		Instruction::new(opcode::STORE, &[position_chain, moved_position]),
	];
	if let Some(fragment) = fragment {
		// 점 안의 자리는 단계 사이의 값들 다음 자리로 넘긴다. (앞의 자리가 본래 것과 같게)
		let location = index.variable_list.iter().filter(|variable| variable.storage_class == storage_class::OUTPUT).filter_map(|variable| Some(index.get_decoration(variable.id, decoration::LOCATION)? + count_locations(&index, variable.type_id))).max().unwrap_or(0);
		let output = vertex.add_variable(storage_class::OUTPUT, pair_type, POINT_COORDINATE_NAME);
		vertex.set_decoration(output, decoration::LOCATION, location);
		epilogue.push(Instruction::new(opcode::STORE, &[output, coordinate]));
		if let Some(input) = ModuleIndex::new(fragment).find_built_in_input(built_in::POINT_COORDINATE) {
			fragment.remove_decoration(input.id, decoration::BUILT_IN);
			fragment.set_decoration(input.id, decoration::LOCATION, location);
			fragment.set_name(input.id, POINT_COORDINATE_NAME);
		}
	}
	vertex.wrap_vertex_entry(prologue, epilogue);
}
