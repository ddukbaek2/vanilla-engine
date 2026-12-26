//==============================================================================
//! 두 단계를 한 프로그램으로 맞추기. (자리 번호를 매기고 되비추기 자료를 짓는다)
//! - 단계 사이의 값은 이름으로 맞춘다. 자리는 정점 셰이더의 차례(glslang 이 내는 차례, 처음 쓰는 차례다)로 준다.
//!   조각이 읽지 않는 것은 정점의 출력에서 빼고 셰이더 안의 변수로 바꾼다. DirectX 는 두 단계가 같은 이름을 같은 레지스터에 둘 것을 바라는데 앞에서부터 채우므로, 정점의 출력이 조각의 입력과 똑같아야 SV_Position 까지 맞는다.
//! - 묶는 자리의 약속은 엔진의 src/core/graphicsdevice/shaderpack.rs 머리말에 있다.
//! - 쓰지 않는 유니폼은 목록에 없다. 모듈을 먼저 다듬고(Module::prune) 남은 코드가 읽는 칸만 본다. 배열의 가운데 원소만 읽어도 배열 전체를 적고, 구조체 배열은 읽는 원소와 칸만 적는다.
//==============================================================================
use crate::source::{restore_name, PreparedSource};
use crate::spirv::{built_in, decoration, opcode, storage_class, Module, ModuleIndex, SpirvType, Variable};
use std::collections::{HashMap, HashSet};
use vanilla::core::graphicsdevice::shaderpack::{
	ShaderAttribute, ShaderComponent, ShaderFeatures, ShaderLooseBlock, ShaderOutput, ShaderReflection, ShaderSampler, ShaderUniform, ShaderUniformBlock, ShaderUniformPlace, ShaderValueType, FRAGMENT_STAGE, MAXIMUM_STAGE_SAMPLER_COUNT, VERTEX_STAGE,
};
use vanilla::core::graphicsdevice::TextureShape;

/// glslang 이 느슨한 유니폼을 모은 블록의 이름.
const GLSLANG_LOOSE_BLOCK_NAME: &str = "gl_DefaultUniformBlock";
/// 옮긴 글에서 그 블록의 이름. (gl_ 로 시작하면 spirv-cross 가 긴 이름으로 바꾼다)
const LOOSE_BLOCK_NAME: &str = "VanillaUniforms";
/// 느슨한 유니폼 블록의 자리. (이름 있는 블록은 다음부터)
const LOOSE_BLOCK_BINDING: u32 = 0;
/// 정점 속성의 자리 수. (GL 과 Vulkan 이 약속하는 16)
const MAXIMUM_ATTRIBUTE_LOCATION_COUNT: u32 = 16;
/// 단계의 이름.
const STAGE_NAME_LIST: [&str; 2] = ["정점", "조각"];

//==============================================================================
/// 한 단계를 옮길 준비가 된 것. (glslang 이 낸 모듈과 글에서 읽은 것)
//==============================================================================
pub struct CompiledStage {
	/// 모듈. (조각은 prune 을 거친 것, 정점은 어느 출력을 남길지가 조각에 달려 짝을 맞출 때 다듬는다)
	pub module: Module,
	/// 다듬은 글.
	pub prepared: PreparedSource,
}

//==============================================================================
/// 맞춘 짝.
//==============================================================================
pub struct LinkedPair {
	/// 자리를 매긴 두 모듈. (정점, 조각)
	pub modules: [Module; 2],
	/// 되비추기 자료.
	pub reflection: ShaderReflection,
}

/// 블록 안의 유니폼 하나. (구조체와 구조체 배열을 편 것)
struct UniformLeaf {
	name: String,
	value_type: ShaderValueType,
	count: u32,
	is_array: bool,
	place: ShaderUniformPlace,
	/// 블록에서 여기까지의 차례들. (칸과 원소)
	path: Vec<u32>,
}

//==============================================================================
/// 정점과 조각을 맞추기.
///
/// # 인자
/// - `stages`: 정점과 조각.
///
/// # 돌려줌
/// 맞춘 짝. 조각이 읽는 것을 정점이 내지 않거나 타입이 다르거나, 샘플러나 속성이 한도를 넘거나, 받지 않는 타입이면 까닭.
//==============================================================================
pub fn link_stages(stages: [&CompiledStage; 2]) -> Result<LinkedPair, String> {
	let mut modules = stages.map(|stage| stage.module.clone());
	let input_name_list: HashSet<String> = {
		let index = ModuleIndex::new(&modules[FRAGMENT_STAGE]);
		index.variable_list.iter().filter(|variable| variable.storage_class == storage_class::INPUT).map(|variable| String::from(index.get_name(variable.id))).collect()
	};
	modules[VERTEX_STAGE].prune(&input_name_list);
	let index_list = [ModuleIndex::new(&modules[VERTEX_STAGE]), ModuleIndex::new(&modules[FRAGMENT_STAGE])];
	let mut reflection = ShaderReflection { features: read_features(&modules, &index_list), ..ShaderReflection::default() };
	match_varyings(&mut modules, &index_list)?;
	place_attributes(&mut modules[VERTEX_STAGE], &index_list[VERTEX_STAGE], &stages[VERTEX_STAGE].prepared, &mut reflection)?;
	read_outputs(&index_list[FRAGMENT_STAGE], &mut reflection)?;
	for stage in [VERTEX_STAGE, FRAGMENT_STAGE] {
		place_samplers(&mut modules[stage], &index_list[stage], stage, &mut reflection)?;
		place_blocks(&mut modules[stage], &index_list[stage], stage, &stages[stage].prepared, &mut reflection)?;
	}
	Ok(LinkedPair { modules, reflection })
}

//==============================================================================
/// 내장 값의 쓰임 읽기.
//==============================================================================
fn read_features(modules: &[Module; 2], index_list: &[ModuleIndex; 2]) -> ShaderFeatures {
	let has_built_in = |stage: usize, kind: u32| index_list[stage].variable_list.iter().any(|variable| index_list[stage].get_decoration(variable.id, decoration::BUILT_IN) == Some(kind));
	// 점의 크기는 gl_Position 과 한 블록의 칸이라, 그 칸을 찾아가는 명령이 있는지 본다.
	let vertex_index = &index_list[VERTEX_STAGE];
	let writes_point_size = list_access_paths(&modules[VERTEX_STAGE], vertex_index).iter().any(|(variable_id, path)| {
		vertex_index.variable_list.iter().find(|variable| variable.id == *variable_id).is_some_and(|variable| matches!(path.first(), Some(Some(member)) if vertex_index.get_member_decoration(variable.type_id, *member, decoration::BUILT_IN) == Some(built_in::POINT_SIZE)))
	});
	ShaderFeatures {
		writes_fragment_depth: has_built_in(FRAGMENT_STAGE, built_in::FRAGMENT_DEPTH),
		uses_discard: modules[FRAGMENT_STAGE].uses_discard(),
		writes_point_size,
		reads_point_coordinate: has_built_in(FRAGMENT_STAGE, built_in::POINT_COORDINATE),
		reads_vertex_index: has_built_in(VERTEX_STAGE, built_in::VERTEX_INDEX),
		reads_instance_index: has_built_in(VERTEX_STAGE, built_in::INSTANCE_INDEX),
	}
}

//==============================================================================
/// 셰이더 밖과 드나드는 변수들. (내장 값은 뺀다)
//==============================================================================
fn list_interface_variables(index: &ModuleIndex, storage_class: u32) -> Vec<Variable> {
	index.variable_list.iter().filter(|variable| {
		let is_built_in_block = matches!(index.get_type(variable.type_id), Some(SpirvType::Struct(_))) && index.get_member_decoration(variable.type_id, 0, decoration::BUILT_IN).is_some();
		variable.storage_class == storage_class && index.get_decoration(variable.id, decoration::BUILT_IN).is_none() && !is_built_in_block
	}).copied().collect()
}

//==============================================================================
/// 단계 사이의 값에 이름으로 같은 자리를 주기. (조각이 읽지 않는 것은 정점의 출력에서 뺀다)
//==============================================================================
fn match_varyings(modules: &mut [Module; 2], index_list: &[ModuleIndex; 2]) -> Result<(), String> {
	let [vertex_index, fragment_index] = index_list;
	let output_list = list_interface_variables(vertex_index, storage_class::OUTPUT);
	let input_list = list_interface_variables(fragment_index, storage_class::INPUT);
	for input in &input_list {
		let name = fragment_index.get_name(input.id);
		let Some(output) = output_list.iter().find(|output| vertex_index.get_name(output.id) == name) else {
			return Err(format!("조각 셰이더가 읽는 '{}' 를 정점 셰이더가 내지 않는다.", restore_name(name)));
		};
		let (vertex_type, fragment_type) = (write_type_text(vertex_index, output.type_id), write_type_text(fragment_index, input.type_id));
		if vertex_type != fragment_type {
			return Err(format!("'{}' 의 타입이 정점 셰이더({})와 조각 셰이더({})에서 다르다.", restore_name(name), vertex_type, fragment_type));
		}
	}
	let mut location = 0;
	for output in output_list {
		let Some(input) = input_list.iter().find(|input| fragment_index.get_name(input.id) == vertex_index.get_name(output.id)) else {
			modules[VERTEX_STAGE].make_private(&output);
			continue;
		};
		modules[VERTEX_STAGE].set_decoration(output.id, decoration::LOCATION, location);
		modules[FRAGMENT_STAGE].set_decoration(input.id, decoration::LOCATION, location);
		location += count_locations(vertex_index, output.type_id);
	}
	Ok(())
}

//==============================================================================
/// 정점 속성의 자리 매기기. (글에 적힌 자리는 그대로, 나머지는 빈 자리에 처음 쓰는 차례로)
//==============================================================================
fn place_attributes(module: &mut Module, index: &ModuleIndex, prepared: &PreparedSource, reflection: &mut ShaderReflection) -> Result<(), String> {
	let mut attribute_list = list_interface_variables(index, storage_class::INPUT);
	let read_source_location = |variable: &Variable| prepared.attribute_locations.get(index.get_name(variable.id)).copied();
	attribute_list.sort_by_key(|variable| read_source_location(variable).is_none());
	let mut used_locations: HashSet<u32> = HashSet::new();
	for variable in attribute_list {
		let name = restore_name(index.get_name(variable.id));
		let source_location = read_source_location(&variable);
		let location_count = count_locations(index, variable.type_id);
		let location = source_location.unwrap_or_else(|| (0..).find(|start| (*start..start + location_count).all(|location| !used_locations.contains(&location))).unwrap_or(0));
		if location + location_count > MAXIMUM_ATTRIBUTE_LOCATION_COUNT {
			return Err(format!("정점 속성 '{}' 가 자리 {} 부터 {} 개를 쓴다. (자리는 {} 개까지다)", name, location, location_count, MAXIMUM_ATTRIBUTE_LOCATION_COUNT));
		}
		used_locations.extend(location..location + location_count);
		module.set_decoration(variable.id, decoration::LOCATION, location);
		let value_type = read_value_type(index, variable.type_id).ok_or_else(|| format!("정점 속성 '{}' 의 타입({})은 받지 않는다.", name, write_type_text(index, variable.type_id)))?;
		reflection.attributes.push(ShaderAttribute { name, value_type, location, source_location });
	}
	reflection.attributes.sort_by_key(|attribute| attribute.location);
	Ok(())
}

//==============================================================================
/// 조각 출력 읽기. (자리는 글에 적힌 것, 적지 않은 하나는 0)
//==============================================================================
fn read_outputs(index: &ModuleIndex, reflection: &mut ShaderReflection) -> Result<(), String> {
	for variable in list_interface_variables(index, storage_class::OUTPUT) {
		let name = restore_name(index.get_name(variable.id));
		let (element_type, count) = match index.get_type(variable.type_id) {
			Some(SpirvType::Array(element_type, count)) => (*element_type, *count),
			_ => (variable.type_id, 1),
		};
		let value_type = read_value_type(index, element_type).ok_or_else(|| format!("조각 출력 '{}' 의 타입({})은 받지 않는다.", name, write_type_text(index, variable.type_id)))?;
		reflection.outputs.push(ShaderOutput { name, location: index.get_decoration(variable.id, decoration::LOCATION).unwrap_or(0), value_type, count });
	}
	reflection.outputs.sort_by_key(|output| output.location);
	Ok(())
}

//==============================================================================
/// 샘플러의 자리 매기기. (단계마다 0 부터, 배열은 원소 수만큼)
//==============================================================================
fn place_samplers(module: &mut Module, index: &ModuleIndex, stage: usize, reflection: &mut ShaderReflection) -> Result<(), String> {
	let mut slot = 0;
	let mut slot_text_list = Vec::new();
	for variable in index.variable_list.iter().filter(|variable| variable.storage_class == storage_class::UNIFORM_CONSTANT) {
		let name = restore_name(index.get_name(variable.id));
		let (sampled_type, count, is_array) = match index.get_type(variable.type_id) {
			Some(SpirvType::Array(element_type, count)) => (*element_type, *count, true),
			_ => (variable.type_id, 1, false),
		};
		let image = match index.get_type(sampled_type) {
			Some(SpirvType::SampledImage(image_type)) => index.get_type(*image_type),
			_ => None,
		};
		let Some(SpirvType::Image { sampled_type, dimension, is_compare, is_arrayed }) = image else {
			return Err(format!("'{}' 의 타입은 받지 않는다. (텍스처와 붙은 샘플러만 된다)", name));
		};
		let shape = match (dimension, is_arrayed) {
			(1, false) => TextureShape::Flat,
			(1, true) => TextureShape::Array(0),
			(2, false) => TextureShape::Volume(0),
			(3, false) => TextureShape::Cube,
			_ => return Err(format!("샘플러 '{}' 의 꼴은 받지 않는다. (2D, 2D 배열, 3D, 큐브만 된다)", name)),
		};
		let component = read_component(index, *sampled_type).unwrap_or(ShaderComponent::Float);
		module.set_decoration(variable.id, decoration::BINDING, slot);
		module.set_decoration(variable.id, decoration::DESCRIPTOR_SET, stage as u32 * 2);
		let entry_index = match reflection.samplers.iter().position(|sampler| sampler.name == name) {
			Some(entry_index) => entry_index,
			None => {
				reflection.samplers.push(ShaderSampler { name: name.clone(), shape, component, is_compare: *is_compare, count, is_array, slots: [None; 2] });
				reflection.samplers.len() - 1
			}
		};
		let sampler = &mut reflection.samplers[entry_index];
		if (sampler.shape, sampler.component, sampler.is_compare, sampler.count, sampler.is_array) != (shape, component, *is_compare, count, is_array) {
			return Err(format!("샘플러 '{}' 의 타입이 정점 셰이더와 조각 셰이더에서 다르다.", name));
		}
		sampler.slots[stage] = Some(slot);
		slot += count;
		slot_text_list.push(if is_array { format!("{}[{}]", name, count) } else { name });
	}
	if slot > MAXIMUM_STAGE_SAMPLER_COUNT {
		return Err(format!("{} 셰이더가 샘플러를 {} 개 읽는다. (단계마다 {} 개까지다) {}", STAGE_NAME_LIST[stage], slot, MAXIMUM_STAGE_SAMPLER_COUNT, slot_text_list.join(", ")));
	}
	Ok(())
}

//==============================================================================
/// 유니폼 블록의 자리 매기고 느슨한 유니폼 펴기.
//==============================================================================
fn place_blocks(module: &mut Module, index: &ModuleIndex, stage: usize, prepared: &PreparedSource, reflection: &mut ShaderReflection) -> Result<(), String> {
	let mut next_binding = LOOSE_BLOCK_BINDING + 1;
	let access_path_list = list_access_paths(module, index);
	for variable in index.variable_list.iter().filter(|variable| variable.storage_class == storage_class::UNIFORM) {
		let block_name = restore_name(index.get_name(variable.type_id));
		let Some(SpirvType::Struct(_)) = index.get_type(variable.type_id) else {
			return Err(format!("유니폼 블록의 배열 '{}' 은 받지 않는다. (블록 하나에 배열을 넣는다)", write_type_text(index, variable.type_id)));
		};
		let byte_count = read_byte_count(index, variable.type_id, 0).next_multiple_of(16);
		module.set_decoration(variable.id, decoration::DESCRIPTOR_SET, stage as u32 * 2 + 1);
		if block_name != GLSLANG_LOOSE_BLOCK_NAME {
			module.set_decoration(variable.id, decoration::BINDING, next_binding);
			match reflection.blocks.iter_mut().find(|block| block.name == block_name) {
				Some(block) if block.byte_count != byte_count => {
					return Err(format!("유니폼 블록 '{}' 의 내용이 정점 셰이더({} 바이트)와 조각 셰이더({} 바이트)에서 다르다.", block_name, block.byte_count, byte_count));
				}
				Some(block) => {
					block.bindings[stage] = Some(next_binding);
				}
				None => {
					let mut bindings = [None; 2];
					bindings[stage] = Some(next_binding);
					reflection.blocks.push(ShaderUniformBlock { name: block_name, byte_count, bindings });
				}
			}
			next_binding += 1;
			continue;
		}
		module.set_decoration(variable.id, decoration::BINDING, LOOSE_BLOCK_BINDING);
		module.set_name(variable.type_id, LOOSE_BLOCK_NAME);
		module.set_name(variable.id, "vanillaUniforms");
		reflection.loose_blocks[stage] = Some(ShaderLooseBlock { byte_count, binding: LOOSE_BLOCK_BINDING });
		let path_list: Vec<&Vec<Option<u32>>> = access_path_list.iter().filter(|(variable_id, _)| *variable_id == variable.id).map(|(_, path)| path).collect();
		let mut leaf_list = Vec::new();
		read_struct_leaves(index, prepared, variable.type_id, "", 0, &[], &mut leaf_list)?;
		for leaf in leaf_list {
			// 읽는 길과 여기까지의 차례가 맞으면 쓰는 것이다. (실행 중에 정해지는 번호는 모두와 맞는다)
			if !path_list.iter().any(|path| path.iter().zip(&leaf.path).all(|(step, leaf_step)| step.is_none_or(|step| step == *leaf_step))) {
				continue;
			}
			let entry_index = match reflection.uniforms.iter().position(|uniform| uniform.name == leaf.name) {
				Some(entry_index) => entry_index,
				None => {
					reflection.uniforms.push(ShaderUniform { name: leaf.name.clone(), value_type: leaf.value_type, count: leaf.count, is_array: leaf.is_array, places: [None; 2] });
					reflection.uniforms.len() - 1
				}
			};
			let uniform = &mut reflection.uniforms[entry_index];
			if (uniform.value_type, uniform.count, uniform.is_array) != (leaf.value_type, leaf.count, leaf.is_array) {
				return Err(format!("유니폼 '{}' 의 타입이 정점 셰이더와 조각 셰이더에서 다르다.", leaf.name));
			}
			uniform.places[stage] = Some(leaf.place);
		}
	}
	Ok(())
}

//==============================================================================
/// 전역 변수마다 읽고 쓰는 길. (변수의 번호와, 거기서 고르는 칸과 원소의 차례. 실행 중에 정해지면 None, 통째로 쓰면 빈 길)
//==============================================================================
fn list_access_paths(module: &Module, index: &ModuleIndex) -> Vec<(u32, Vec<Option<u32>>)> {
	let variable_ids: HashSet<u32> = index.variable_list.iter().map(|variable| variable.id).collect();
	let mut path_table: HashMap<u32, (u32, Vec<Option<u32>>)> = HashMap::new();
	let mut path_list = Vec::new();
	let function_list = module.instruction_list.iter().skip_while(|instruction| instruction.opcode != opcode::FUNCTION);
	for instruction in function_list {
		let operands = &instruction.operands;
		if matches!(instruction.opcode, opcode::ACCESS_CHAIN | opcode::IN_BOUNDS_ACCESS_CHAIN) {
			let (variable_id, mut path) = path_table.get(&operands[2]).cloned().unwrap_or((operands[2], Vec::new()));
			if variable_ids.contains(&variable_id) {
				path.extend(operands[3..].iter().map(|id| index.constant_table.get(id).copied()));
				path_list.push((variable_id, path.clone()));
				path_table.insert(operands[1], (variable_id, path));
			}
			continue;
		}
		// 찾아가지 않고 바로 읽는 것은 통째로 쓰는 것이다.
		if instruction.opcode == opcode::LOAD && variable_ids.contains(&operands[2]) {
			path_list.push((operands[2], Vec::new()));
		}
	}
	path_list
}

//==============================================================================
/// 구조체의 칸을 유니폼으로 펴기. (구조체 안의 구조체와 구조체 배열까지, 이름은 GL 의 꼴)
//==============================================================================
fn read_struct_leaves(index: &ModuleIndex, prepared: &PreparedSource, struct_type: u32, prefix: &str, base_offset: u32, path: &[u32], leaf_list: &mut Vec<UniformLeaf>) -> Result<(), String> {
	let Some(SpirvType::Struct(member_list)) = index.get_type(struct_type) else {
		return Ok(());
	};
	// 글에서 읽은 참과 거짓의 표는 구조체 밖의 유니폼을 빈 이름 밑에 둔다.
	let owner_name = if path.is_empty() { String::new() } else { String::from(index.get_name(struct_type)) };
	for (member, member_type) in (0..).zip(member_list) {
		let written_name = index.get_member_name(struct_type, member);
		let name = format!("{}{}", prefix, restore_name(written_name));
		let byte_offset = base_offset + index.get_member_decoration(struct_type, member, decoration::OFFSET).unwrap_or(0);
		let matrix_stride = index.get_member_decoration(struct_type, member, decoration::MATRIX_STRIDE).unwrap_or(0);
		let is_boolean = prepared.boolean_names.contains(&(owner_name.clone(), String::from(written_name)));
		let member_path: Vec<u32> = path.iter().copied().chain([member]).collect();
		let member_place = MemberPlace { byte_offset, matrix_stride, is_boolean };
		read_member_leaves(index, prepared, *member_type, name, member_place, member_path, leaf_list)?;
	}
	Ok(())
}

/// 펴는 칸 하나의 자리.
struct MemberPlace {
	byte_offset: u32,
	matrix_stride: u32,
	is_boolean: bool,
}

//==============================================================================
/// 칸 하나를 유니폼으로 펴기.
//==============================================================================
fn read_member_leaves(index: &ModuleIndex, prepared: &PreparedSource, member_type: u32, name: String, place: MemberPlace, path: Vec<u32>, leaf_list: &mut Vec<UniformLeaf>) -> Result<(), String> {
	let (element_type, count, array_stride) = match index.get_type(member_type) {
		Some(SpirvType::Struct(_)) => {
			return read_struct_leaves(index, prepared, member_type, &format!("{}.", name), place.byte_offset, &path, leaf_list);
		}
		Some(SpirvType::Array(element_type, count)) => (*element_type, *count, index.get_decoration(member_type, decoration::ARRAY_STRIDE).unwrap_or(0)),
		_ => (member_type, 1, 0),
	};
	let is_array = element_type != member_type;
	if is_array && matches!(index.get_type(element_type), Some(SpirvType::Struct(_) | SpirvType::Array(..))) {
		for element in 0..count {
			let element_place = MemberPlace { byte_offset: place.byte_offset + element * array_stride, ..place };
			let element_path = path.iter().copied().chain([element]).collect();
			read_member_leaves(index, prepared, element_type, format!("{}[{}]", name, element), element_place, element_path, leaf_list)?;
		}
		return Ok(());
	}
	let mut value_type = read_value_type(index, element_type).ok_or_else(|| format!("유니폼 '{}' 의 타입({})은 받지 않는다.", name, write_type_text(index, member_type)))?;
	if place.is_boolean && value_type.component == ShaderComponent::Uint {
		value_type.component = ShaderComponent::Bool;
	}
	let matrix_stride = if value_type.column_count > 1 { place.matrix_stride } else { 0 };
	leaf_list.push(UniformLeaf { name, value_type, count, is_array, place: ShaderUniformPlace { byte_offset: place.byte_offset, array_stride, matrix_stride }, path });
	Ok(())
}

//==============================================================================
/// 낱값의 성분. (낱값이 아니면 None)
//==============================================================================
fn read_component(index: &ModuleIndex, type_id: u32) -> Option<ShaderComponent> {
	match index.get_type(type_id)? {
		SpirvType::Float => Some(ShaderComponent::Float),
		SpirvType::Integer(true) => Some(ShaderComponent::Int),
		SpirvType::Integer(false) => Some(ShaderComponent::Uint),
		SpirvType::Bool => Some(ShaderComponent::Bool),
		_ => None,
	}
}

//==============================================================================
/// 낱값, 벡터, 행렬의 타입. (배열과 구조체면 None)
//==============================================================================
fn read_value_type(index: &ModuleIndex, type_id: u32) -> Option<ShaderValueType> {
	match index.get_type(type_id)? {
		SpirvType::Vector(component_type, count) => Some(ShaderValueType { component: read_component(index, *component_type)?, column_count: 1, row_count: *count as u8 }),
		SpirvType::Matrix(column_type, count) => Some(ShaderValueType { column_count: *count as u8, ..read_value_type(index, *column_type)? }),
		_ => Some(ShaderValueType { component: read_component(index, type_id)?, column_count: 1, row_count: 1 }),
	}
}

//==============================================================================
/// 단계 사이에서 쓰는 자리의 수. (행렬은 열마다, 배열은 원소마다, 구조체는 칸마다)
//==============================================================================
pub(crate) fn count_locations(index: &ModuleIndex, type_id: u32) -> u32 {
	match index.get_type(type_id) {
		Some(SpirvType::Matrix(_, count)) => *count,
		Some(SpirvType::Array(element_type, count)) => count * count_locations(index, *element_type),
		Some(SpirvType::Struct(member_list)) => member_list.iter().map(|member_type| count_locations(index, *member_type)).sum(),
		_ => 1,
	}
}

//==============================================================================
/// 블록 안에서 차지하는 바이트. (꾸밈에 적힌 자리와 걸음으로, matrix_stride 는 그 칸의 것)
//==============================================================================
fn read_byte_count(index: &ModuleIndex, type_id: u32, matrix_stride: u32) -> u32 {
	match index.get_type(type_id) {
		Some(SpirvType::Vector(_, count)) => count * 4,
		Some(SpirvType::Matrix(_, count)) => count * matrix_stride,
		Some(SpirvType::Array(_, count)) => count * index.get_decoration(type_id, decoration::ARRAY_STRIDE).unwrap_or(0),
		Some(SpirvType::Struct(member_list)) => (0..).zip(member_list).map(|(member, member_type)| {
			let read = |kind: u32| index.get_member_decoration(type_id, member, kind).unwrap_or(0);
			read(decoration::OFFSET) + read_byte_count(index, *member_type, read(decoration::MATRIX_STRIDE))
		}).max().unwrap_or(0),
		_ => 4,
	}
}

//==============================================================================
/// 타입의 GLSL 이름. (오류 글과 두 단계의 타입을 견줄 때)
//==============================================================================
fn write_type_text(index: &ModuleIndex, type_id: u32) -> String {
	if let Some(value_type) = read_value_type(index, type_id) {
		let prefix = match value_type.component {
			ShaderComponent::Float => "",
			ShaderComponent::Int => "i",
			ShaderComponent::Uint => "u",
			ShaderComponent::Bool => "b",
		};
		return match (value_type.column_count, value_type.row_count) {
			(1, 1) => String::from(match value_type.component {
				ShaderComponent::Float => "float",
				ShaderComponent::Int => "int",
				ShaderComponent::Uint => "uint",
				ShaderComponent::Bool => "bool",
			}),
			(1, row_count) => format!("{}vec{}", prefix, row_count),
			(column_count, row_count) if column_count == row_count => format!("mat{}", column_count),
			(column_count, row_count) => format!("mat{}x{}", column_count, row_count),
		};
	}
	match index.get_type(type_id) {
		Some(SpirvType::Array(element_type, count)) => format!("{}[{}]", write_type_text(index, *element_type), count),
		Some(SpirvType::Struct(member_list)) => format!("{} {{ {} }}", restore_name(index.get_name(type_id)), member_list.iter().map(|member_type| write_type_text(index, *member_type)).collect::<Vec<_>>().join("; ")),
		_ => String::from("모르는 타입"),
	}
}
