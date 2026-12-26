//==============================================================================
//! 두 단계를 맞추는 시험. (바깥 프로그램 없이 어느 기계에서나 돈다)
//! - tests/data/locations.vert.spv 와 locations.frag.spv 는 같은 이름의 글을 `#version 450 core` 로 바꿔 아래처럼 지은 것이다. 글을 고치면 다시 짓는다.
//!   `glslang -V -R --auto-map-bindings --auto-map-locations --target-env vulkan1.1 -S vert -o locations.vert.spv <글>`
//!   glslang 이 저절로 매긴 자리는 단계마다 달라, 그대로 두면 이어지지 않는 짝이다.
//==============================================================================
use shaderbaker::reflection::{link_stages, CompiledStage, LinkedPair};
use shaderbaker::source::prepare_source;
use shaderbaker::spirv::{decoration, opcode, storage_class, Module, ModuleIndex};
use std::collections::{BTreeMap, HashSet};
use vanilla::core::graphicsdevice::shaderpack::{ShaderComponent, ShaderLooseBlock, ShaderUniformPlace, ShaderValueType, FRAGMENT_STAGE, VERTEX_STAGE};

const VERTEX_BYTES: &[u8] = include_bytes!("data/locations.vert.spv");
const FRAGMENT_BYTES: &[u8] = include_bytes!("data/locations.frag.spv");

//==============================================================================
/// 두 단계 준비하기.
//==============================================================================
fn create_stages() -> [CompiledStage; 2] {
	let create = |source: &str, bytes: &[u8]| CompiledStage { module: Module::read(bytes).expect("SPIR-V"), prepared: prepare_source(source).expect("글") };
	let mut stages = [create(include_str!("data/locations.vert"), VERTEX_BYTES), create(include_str!("data/locations.frag"), FRAGMENT_BYTES)];
	stages[FRAGMENT_STAGE].module.prune(&HashSet::new());
	stages
}

//==============================================================================
/// 단계 하나에 남은 변수의 이름과 자리. (한 저장 갈래만, 내장 값은 뺀다)
//==============================================================================
fn read_locations(module: &Module, storage_class: u32) -> BTreeMap<String, u32> {
	let index = ModuleIndex::new(module);
	index.variable_list.iter().filter(|variable| variable.storage_class == storage_class).filter_map(|variable| Some((String::from(index.get_name(variable.id)), index.get_decoration(variable.id, decoration::LOCATION)?))).collect()
}

//==============================================================================
/// 두 단계 맞추기.
//==============================================================================
fn link() -> LinkedPair {
	let stages = create_stages();
	link_stages([&stages[0], &stages[1]]).expect("맞추기")
}

//==============================================================================
/// 단계 사이의 값은 두 단계에서 이름마다 같은 자리이고, 행렬과 배열의 폭만큼 떨어져 겹치지 않는다. 조각이 읽지 않는 것은 출력이 아니다.
//==============================================================================
#[test]
fn varyings_share_locations_by_name() {
	let linked = link();
	let output_table = read_locations(&linked.modules[VERTEX_STAGE], storage_class::OUTPUT);
	let input_table = read_locations(&linked.modules[FRAGMENT_STAGE], storage_class::INPUT);
	assert_eq!(output_table.keys().collect::<Vec<_>>(), ["frame", "neverWritten", "number", "uvList"]);
	assert_eq!(output_table, input_table);
	let get_width = |name: &str| if name == "frame" { 3 } else { 1 + u32::from(name == "uvList") };
	let mut used_list: Vec<u32> = output_table.iter().flat_map(|(name, location)| *location..*location + get_width(name)).collect();
	used_list.sort();
	assert_eq!(used_list, (0..7).collect::<Vec<u32>>());
	// glslang 이 매긴 자리는 어긋나 있었다. (고치지 않으면 이 시험이 뜻이 없다)
	let original_input_table = read_locations(&Module::read(FRAGMENT_BYTES).expect("SPIR-V"), storage_class::INPUT);
	assert_ne!(original_input_table["frame"], read_locations(&Module::read(VERTEX_BYTES).expect("SPIR-V"), storage_class::OUTPUT)["frame"]);
}

//==============================================================================
/// 속성은 글에 적힌 자리를 지키고 나머지는 비켜 앉는다. 주석, 끈 전처리, 쓰지 않는 선언은 없다. (매크로로 편 선언은 있다)
//==============================================================================
#[test]
fn attributes_are_placed() {
	let linked = link();
	let attribute_table: BTreeMap<&str, (u32, Option<u32>)> = linked.reflection.attributes.iter().map(|attribute| (attribute.name.as_str(), (attribute.location, attribute.source_location))).collect();
	assert_eq!(attribute_table.keys().collect::<Vec<_>>(), [&"instanceMatrix", &"joints", &"vertexPosition"]);
	assert_eq!(attribute_table["vertexPosition"], (5, Some(5)));
	assert_eq!(attribute_table["instanceMatrix"], (0, None));
	assert_eq!(attribute_table["joints"], (4, None));
	assert_eq!(linked.reflection.list_integer_attributes(), ["joints"]);
	assert_eq!(read_locations(&linked.modules[VERTEX_STAGE], storage_class::INPUT)["vertexPosition"], 5);
}

//==============================================================================
/// 느슨한 유니폼은 단계마다의 자리와 걸음을 갖고, 상수로 끈 갈래에서만 읽는 것은 없다.
//==============================================================================
#[test]
fn uniforms_are_reflected() {
	let reflection = link().reflection;
	let float_type = |column_count: u8, row_count: u8| ShaderValueType { component: ShaderComponent::Float, column_count, row_count };
	let place = |byte_offset: u32, array_stride: u32, matrix_stride: u32| Some(ShaderUniformPlace { byte_offset, array_stride, matrix_stride });
	let uniform_table: BTreeMap<&str, (ShaderValueType, u32, [Option<ShaderUniformPlace>; 2])> = reflection.uniforms.iter().map(|uniform| (uniform.name.as_str(), (uniform.value_type, uniform.count, uniform.places))).collect();
	let expected_table = BTreeMap::from([
		("isFlipped", (ShaderValueType { component: ShaderComponent::Bool, ..float_type(1, 1) }, 1, [place(216, 0, 0), None])),
		("lights[0].position", (float_type(1, 3), 1, [place(0, 0, 0), None])),
		("lights[1].position", (float_type(1, 3), 1, [place(32, 0, 0), None])),
		("lights[1].range", (float_type(1, 1), 1, [place(44, 0, 0), None])),
		("lights[2].position", (float_type(1, 3), 1, [place(64, 0, 0), None])),
		("normalMatrix", (float_type(3, 3), 1, [place(96, 0, 16), None])),
		("weights", (float_type(1, 1), 4, [place(144, 16, 0), place(0, 16, 0)])),
	]);
	assert_eq!(uniform_table, expected_table);
	assert_eq!(reflection.loose_blocks, [Some(ShaderLooseBlock { byte_count: 224, binding: 0 }), Some(ShaderLooseBlock { byte_count: 64, binding: 0 })]);
	assert_eq!((reflection.blocks.len(), reflection.blocks[0].byte_count, reflection.blocks[0].bindings), (1, 256, [Some(1), None]));
	let sampler_table: BTreeMap<&str, (u32, bool, [Option<u32>; 2])> = reflection.samplers.iter().map(|sampler| (sampler.name.as_str(), (sampler.count, sampler.is_compare, sampler.slots))).collect();
	assert_eq!(sampler_table["heightList"], (2, false, [Some(0), None]));
	assert_eq!(sampler_table.len(), 3);
	assert_eq!([sampler_table["seedTexture"].2[1], sampler_table["shadowTexture"].2[1]].into_iter().collect::<HashSet<_>>(), HashSet::from([Some(0), Some(1)]));
	assert!(sampler_table["shadowTexture"].1);
	assert!(reflection.features.uses_discard && reflection.features.reads_vertex_index && reflection.features.reads_instance_index);
	assert!(!reflection.features.writes_point_size && !reflection.features.writes_fragment_depth && !reflection.features.reads_point_coordinate);
}

//==============================================================================
/// 묶는 자리는 단계마다 갈래마다 0 부터이고, 집합은 정점의 텍스처 0, 블록 1, 조각의 텍스처 2, 블록 3 이다.
//==============================================================================
#[test]
fn bindings_are_separated_by_set() {
	for (stage, module) in link().modules.iter().enumerate() {
		let index = ModuleIndex::new(module);
		let mut place_list = HashSet::new();
		for variable in index.variable_list.iter().filter(|variable| matches!(variable.storage_class, storage_class::UNIFORM | storage_class::UNIFORM_CONSTANT)) {
			let (set, binding) = (index.get_decoration(variable.id, decoration::DESCRIPTOR_SET).expect("집합"), index.get_decoration(variable.id, decoration::BINDING).expect("자리"));
			assert_eq!(set, stage as u32 * 2 + u32::from(variable.storage_class == storage_class::UNIFORM));
			assert!(place_list.insert((set, binding)), "겹친 자리 {} {}", set, binding);
		}
		assert!(place_list.contains(&(stage as u32 * 2, 0)) && place_list.contains(&(stage as u32 * 2 + 1, 0)));
	}
}

//==============================================================================
/// 조각이 읽는 것을 정점이 내지 않거나 타입이 다르면 이름을 담은 까닭을 준다.
//==============================================================================
#[test]
fn broken_interfaces_are_rejected() {
	let mut stages = create_stages();
	let find_id = |module: &Module, name: &str| {
		let index = ModuleIndex::new(module);
		index.variable_list.iter().find(|variable| index.get_name(variable.id) == name).expect(name).id
	};
	let number_id = find_id(&stages[0].module, "number");
	stages[0].module.set_name(number_id, "renamed");
	let error_message = link_stages([&stages[0], &stages[1]]).err().expect("없는 출력");
	assert!(error_message.contains("'number'"), "{}", error_message);
	let frame_id = find_id(&stages[0].module, "frame");
	stages[0].module.set_name(number_id, "frame");
	stages[0].module.set_name(frame_id, "number");
	let error_message = link_stages([&stages[0], &stages[1]]).err().expect("다른 타입");
	assert!(error_message.contains("타입") && error_message.contains("mat3"), "{}", error_message);
}

//==============================================================================
/// 깊이 옮기기는 시작하는 함수가 끝나는 자리마다 들어가고, 있는 타입과 상수를 다시 쓴다.
//==============================================================================
#[test]
fn vertex_depth_is_fixed_before_returns() {
	let mut module = link().modules[VERTEX_STAGE].clone();
	let count = |module: &Module, opcode: u16| module.instruction_list.iter().filter(|instruction| instruction.opcode == opcode).count();
	let (store_count, pointer_count) = (count(&module, opcode::STORE), count(&module, opcode::TYPE_POINTER));
	module.fix_vertex_depth();
	assert_eq!(count(&module, opcode::STORE), store_count + count(&module, opcode::RETURN));
	assert_eq!(count(&module, opcode::TYPE_POINTER), pointer_count);
	let return_index = module.instruction_list.iter().position(|instruction| instruction.opcode == opcode::RETURN).expect("끝");
	assert_eq!(module.instruction_list[return_index - 1].opcode, opcode::STORE);
	module.strip_names();
	assert_eq!(count(&module, opcode::NAME) + count(&module, opcode::MEMBER_NAME) + count(&module, opcode::SOURCE), 0);
}

//==============================================================================
/// 읽고 다시 쓰면 바이트까지 같다. SPIR-V 가 아니거나 잘린 것은 멈추지 않고 까닭을 준다.
//==============================================================================
#[test]
fn modules_are_read_and_written() {
	for bytes in [VERTEX_BYTES, FRAGMENT_BYTES] {
		assert_eq!(Module::read(bytes).expect("SPIR-V").write(), bytes);
		// 머리 다섯 낱말 뒤의 첫 명령은 두 낱말이다.
		assert!(Module::read(&bytes[..24]).is_err());
		assert!(Module::read(&bytes[..bytes.len() - 1]).is_err());
	}
	assert!(Module::read(&[]).is_err());
	assert!(Module::read(b"#version 300 es\nvoid main() { }\n").is_err());
}
