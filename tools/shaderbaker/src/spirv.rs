//==============================================================================
//! SPIR-V 읽고 고치기. (glslang 이 낸 한 단계의 모듈, 버텍스와 프래그먼트가 쓰는 만큼만)
//! - 자리 번호를 글이 아니라 여기서 매긴다. 이름과 타입과 바이트 자리도 여기서 읽는다. (reflection.rs)
//! - prune 이 지나지 않는 코드와 쓰지 않는 선언을 뺀다. GL 드라이버가 링크할 때 없애는 것과 같은 뜻이라, 남은 유니폼이 GL 의 살아 있는 유니폼과 맞는다.
//==============================================================================
use std::collections::{BTreeSet, HashMap, HashSet};

/// SPIR-V 의 첫 낱말.
const MAGIC_NUMBER: u32 = 0x07230203;

/// 명령의 번호. (SPIR-V 명세의 이름)
pub mod opcode {
	pub const SOURCE_CONTINUED: u16 = 2;
	pub const SOURCE: u16 = 3;
	pub const SOURCE_EXTENSION: u16 = 4;
	pub const NAME: u16 = 5;
	pub const MEMBER_NAME: u16 = 6;
	pub const STRING: u16 = 7;
	pub const LINE: u16 = 8;
	pub const EXT_INST: u16 = 12;
	pub const ENTRY_POINT: u16 = 15;
	pub const TYPE_VOID: u16 = 19;
	pub const TYPE_BOOL: u16 = 20;
	pub const TYPE_INT: u16 = 21;
	pub const TYPE_FLOAT: u16 = 22;
	pub const TYPE_VECTOR: u16 = 23;
	pub const TYPE_MATRIX: u16 = 24;
	pub const TYPE_IMAGE: u16 = 25;
	pub const TYPE_SAMPLED_IMAGE: u16 = 27;
	pub const TYPE_ARRAY: u16 = 28;
	pub const TYPE_STRUCT: u16 = 30;
	pub const TYPE_POINTER: u16 = 32;
	pub const CONSTANT_TRUE: u16 = 41;
	pub const CONSTANT_FALSE: u16 = 42;
	pub const CONSTANT: u16 = 43;
	pub const FUNCTION: u16 = 54;
	pub const FUNCTION_END: u16 = 56;
	pub const FUNCTION_CALL: u16 = 57;
	pub const VARIABLE: u16 = 59;
	pub const LOAD: u16 = 61;
	pub const STORE: u16 = 62;
	pub const COPY_MEMORY: u16 = 63;
	pub const ACCESS_CHAIN: u16 = 65;
	pub const IN_BOUNDS_ACCESS_CHAIN: u16 = 66;
	pub const DECORATE: u16 = 71;
	pub const MEMBER_DECORATE: u16 = 72;
	pub const VECTOR_SHUFFLE: u16 = 79;
	pub const COMPOSITE_CONSTRUCT: u16 = 80;
	pub const COMPOSITE_EXTRACT: u16 = 81;
	pub const COMPOSITE_INSERT: u16 = 82;
	pub const COPY_OBJECT: u16 = 83;
	pub const IMAGE_SAMPLE_IMPLICIT_LOD: u16 = 87;
	pub const IMAGE_SAMPLE_EXPLICIT_LOD: u16 = 88;
	pub const IMAGE_SAMPLE_PROJ_IMPLICIT_LOD: u16 = 91;
	pub const IMAGE_SAMPLE_PROJ_EXPLICIT_LOD: u16 = 92;
	pub const IMAGE_FETCH: u16 = 95;
	pub const IMAGE_DREF_GATHER: u16 = 97;
	pub const IMAGE_QUERY_SAMPLES: u16 = 107;
	pub const CONVERT_F_TO_U: u16 = 109;
	pub const CONVERT_S_TO_F: u16 = 111;
	pub const CONVERT_U_TO_F: u16 = 112;
	pub const I_ADD: u16 = 128;
	pub const F_ADD: u16 = 129;
	pub const F_SUB: u16 = 131;
	pub const F_MUL: u16 = 133;
	pub const F_DIV: u16 = 136;
	pub const VECTOR_TIMES_SCALAR: u16 = 142;
	pub const LOGICAL_OR: u16 = 166;
	pub const LOGICAL_AND: u16 = 167;
	pub const LOGICAL_NOT: u16 = 168;
	pub const SELECT: u16 = 169;
	pub const F_ORD_LESS_THAN: u16 = 184;
	pub const SHIFT_RIGHT_ARITHMETIC: u16 = 195;
	pub const BITWISE_AND: u16 = 199;
	pub const BIT_COUNT: u16 = 205;
	pub const DERIVATIVE_X: u16 = 207;
	pub const FWIDTH_COARSE: u16 = 215;
	pub const PHI: u16 = 245;
	pub const LOOP_MERGE: u16 = 246;
	pub const SELECTION_MERGE: u16 = 247;
	pub const LABEL: u16 = 248;
	pub const BRANCH: u16 = 249;
	pub const BRANCH_CONDITIONAL: u16 = 250;
	pub const SWITCH: u16 = 251;
	pub const KILL: u16 = 252;
	pub const RETURN: u16 = 253;
	pub const RETURN_VALUE: u16 = 254;
	pub const UNREACHABLE: u16 = 255;
	pub const NO_LINE: u16 = 317;
	pub const MODULE_PROCESSED: u16 = 330;
	pub const TERMINATE_INVOCATION: u16 = 4416;
	pub const DEMOTE_TO_HELPER_INVOCATION: u16 = 5380;
}

/// 꾸밈의 번호.
pub mod decoration {
	pub const BLOCK: u32 = 2;
	pub const ARRAY_STRIDE: u32 = 6;
	pub const MATRIX_STRIDE: u32 = 7;
	pub const BUILT_IN: u32 = 11;
	pub const LOCATION: u32 = 30;
	pub const BINDING: u32 = 33;
	pub const DESCRIPTOR_SET: u32 = 34;
	pub const OFFSET: u32 = 35;
}

/// 내장 값의 번호.
pub mod built_in {
	pub const POSITION: u32 = 0;
	pub const POINT_SIZE: u32 = 1;
	pub const POINT_COORDINATE: u32 = 16;
	pub const FRAGMENT_DEPTH: u32 = 22;
	pub const VERTEX_INDEX: u32 = 42;
	pub const INSTANCE_INDEX: u32 = 43;
}

/// 저장 갈래의 번호.
pub mod storage_class {
	pub const UNIFORM_CONSTANT: u32 = 0;
	pub const INPUT: u32 = 1;
	pub const UNIFORM: u32 = 2;
	pub const OUTPUT: u32 = 3;
	pub const PRIVATE: u32 = 6;
	pub const FUNCTION: u32 = 7;
}

//==============================================================================
/// 명령 하나. (첫 낱말을 뺀 나머지가 피연산자)
//==============================================================================
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instruction {
	/// 명령의 번호.
	pub opcode: u16,
	/// 피연산자.
	pub operands: Vec<u32>,
}

impl Instruction {
	//==============================================================================
	/// 생성.
	//==============================================================================
	pub fn new(opcode: u16, operands: &[u32]) -> Instruction {
		Instruction { opcode, operands: operands.to_vec() }
	}

	//==============================================================================
	/// 함수 안의 명령이 내는 번호. (내지 않는 명령이면 None)
	//==============================================================================
	fn read_result(&self) -> Option<u32> {
		match self.opcode {
			opcode::LABEL => Some(self.operands[0]),
			opcode::STORE | opcode::COPY_MEMORY | opcode::LINE | opcode::NO_LINE | opcode::FUNCTION_END => None,
			opcode::LOOP_MERGE..=opcode::UNREACHABLE | opcode::TERMINATE_INVOCATION | opcode::DEMOTE_TO_HELPER_INVOCATION => None,
			_ => self.operands.get(1).copied(),
		}
	}

	//==============================================================================
	/// 다른 것에 영향을 주지 않고 값 하나만 내는 명령인지. (함수 안의 셈, 읽기, 자리 찾기, 텍스처 읽기, 미분)
	//==============================================================================
	fn is_pure_value(&self) -> bool {
		match self.opcode {
			opcode::LOAD | opcode::ACCESS_CHAIN | opcode::IN_BOUNDS_ACCESS_CHAIN | opcode::PHI => true,
			// 넘겨받은 자리에 쓰는 modf 와 frexp 는 뺀다. (GLSL.std.450 의 35, 51)
			opcode::EXT_INST => !matches!(self.operands[3], 35 | 51),
			77..=84 | 86..=97 | 100..=opcode::IMAGE_QUERY_SAMPLES | opcode::CONVERT_F_TO_U..=opcode::BIT_COUNT | opcode::DERIVATIVE_X..=opcode::FWIDTH_COARSE => true,
			_ => false,
		}
	}

	//==============================================================================
	/// 읽는 것의 번호들. (결과의 번호와, 번호가 아닌 피연산자(칸의 차례, 마스크, 저장 갈래)는 뺀다. 수가 우연히 번호와 같으면 안 쓰는 선언이 쓰는 것으로 보인다)
	//==============================================================================
	fn list_used_ids(&self) -> Vec<u32> {
		let operands = &self.operands;
		let take = |range: std::ops::Range<usize>| operands.get(range.start..range.end.min(operands.len())).unwrap_or(&[]).to_vec();
		// 그림 명령의 마스크 자리만 빼기.
		let skip = |position: usize| operands.iter().enumerate().filter(|(index, _)| *index != 1 && *index != position).map(|(_, id)| *id).collect::<Vec<u32>>();
		match self.opcode {
			opcode::LABEL => Vec::new(),
			opcode::STORE => take(0..2),
			opcode::LOAD | opcode::COMPOSITE_EXTRACT => [take(0..1), take(2..3)].concat(),
			opcode::COMPOSITE_INSERT | opcode::VECTOR_SHUFFLE => [take(0..1), take(2..4)].concat(),
			opcode::VARIABLE => [take(0..1), take(3..4)].concat(),
			opcode::FUNCTION => [take(0..1), take(3..4)].concat(),
			opcode::EXT_INST => skip(3),
			opcode::SELECTION_MERGE => take(0..1),
			opcode::LOOP_MERGE => take(0..2),
			opcode::BRANCH_CONDITIONAL => take(0..3),
			opcode::SWITCH => [take(0..2), operands[2..].chunks_exact(2).map(|pair| pair[1]).collect()].concat(),
			opcode::BRANCH | opcode::KILL | opcode::RETURN | opcode::RETURN_VALUE => operands.clone(),
			opcode::IMAGE_SAMPLE_IMPLICIT_LOD | opcode::IMAGE_SAMPLE_EXPLICIT_LOD | opcode::IMAGE_SAMPLE_PROJ_IMPLICIT_LOD | opcode::IMAGE_SAMPLE_PROJ_EXPLICIT_LOD | opcode::IMAGE_FETCH => skip(4),
			opcode::IMAGE_SAMPLE_IMPLICIT_LOD..=opcode::IMAGE_DREF_GATHER => skip(5),
			// 나머지는 타입, 결과, 번호들이다. 결과가 없는 명령은 모두 읽는 것으로 본다.
			_ if self.read_result().is_some() => skip(1),
			_ => operands.clone(),
		}
	}
}

//==============================================================================
/// 타입.
//==============================================================================
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpirvType {
	/// 참과 거짓.
	Bool,
	/// 정수. (부호가 있는지)
	Integer(bool),
	/// 실수.
	Float,
	/// 벡터. (성분의 타입과 수)
	Vector(u32, u32),
	/// 행렬. (열의 타입과 수)
	Matrix(u32, u32),
	/// 배열. (원소의 타입과 수)
	Array(u32, u32),
	/// 구조체. (칸마다의 타입)
	Struct(Vec<u32>),
	/// 그림. (읽은 값의 타입, 꼴의 번호, 깊이를 견주는지, 층이 있는지)
	Image {
		/// 읽은 값의 타입.
		sampled_type: u32,
		/// 꼴의 번호. (1 은 2D, 2 는 3D, 3 은 큐브)
		dimension: u32,
		/// 깊이를 견주는지.
		is_compare: bool,
		/// 층이 있는지.
		is_arrayed: bool,
	},
	/// 샘플러와 붙은 그림. (그림의 타입)
	SampledImage(u32),
	/// 가리키는 것. (저장 갈래와 타입)
	Pointer(u32, u32),
}

//==============================================================================
/// 모듈 하나.
//==============================================================================
#[derive(Clone, Debug)]
pub struct Module {
	header: [u32; 5],
	/// 명령들.
	pub instruction_list: Vec<Instruction>,
}

/// 함수 하나의 블록들과 그 앞뒤.
struct FunctionBody {
	/// 첫 레이블 앞의 명령들. (OpFunction 과 인자)
	head: Vec<Instruction>,
	/// 블록들. (저마다 OpLabel 로 시작한다)
	block_list: Vec<Vec<Instruction>>,
}

impl Module {
	//==============================================================================
	/// 바이트에서 읽기.
	///
	/// # 인자
	/// - `bytes`: SPIR-V 파일의 내용. (리틀 엔디언)
	///
	/// # 돌려줌
	/// 모듈. SPIR-V 가 아니거나 명령이 잘렸으면 까닭.
	//==============================================================================
	pub fn read(bytes: &[u8]) -> Result<Module, String> {
		let word_list: Vec<u32> = bytes.chunks_exact(4).map(|chunk| u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]])).collect();
		if bytes.len() % 4 != 0 || word_list.len() < 5 || word_list[0] != MAGIC_NUMBER {
			return Err(String::from("SPIR-V 가 아니다."));
		}
		let mut header = [0; 5];
		header.copy_from_slice(&word_list[..5]);
		let mut instruction_list = Vec::new();
		let mut position = 5;
		while position < word_list.len() {
			let word_count = (word_list[position] >> 16) as usize;
			if word_count == 0 || position + word_count > word_list.len() {
				return Err(String::from("SPIR-V 의 명령이 잘렸다."));
			}
			instruction_list.push(Instruction::new(word_list[position] as u16, &word_list[position + 1..position + word_count]));
			position += word_count;
		}
		Ok(Module { header, instruction_list })
	}

	//==============================================================================
	/// 바이트로 쓰기.
	///
	/// # 돌려줌
	/// SPIR-V 파일의 내용. (리틀 엔디언)
	//==============================================================================
	pub fn write(&self) -> Vec<u8> {
		let instruction_words = self.instruction_list.iter().flat_map(|instruction| std::iter::once(((instruction.operands.len() as u32 + 1) << 16) | u32::from(instruction.opcode)).chain(instruction.operands.iter().copied()));
		self.header.iter().copied().chain(instruction_words).flat_map(|word| word.to_le_bytes()).collect()
	}

	//==============================================================================
	/// 새 번호 하나 받기.
	//==============================================================================
	pub fn create_id(&mut self) -> u32 {
		self.header[3] += 1;
		self.header[3] - 1
	}

	//==============================================================================
	/// 그 번호의 명령들.
	//==============================================================================
	fn list_instructions(&self, opcode: u16) -> impl Iterator<Item = &Instruction> {
		self.instruction_list.iter().filter(move |instruction| instruction.opcode == opcode)
	}

	//==============================================================================
	/// 시작하는 함수의 번호.
	//==============================================================================
	fn get_entry_function(&self) -> u32 {
		self.list_instructions(opcode::ENTRY_POINT).next().map_or(0, |instruction| instruction.operands[1])
	}

	//==============================================================================
	/// 첫 함수의 자리. (그 앞은 이름, 꾸밈, 타입, 상수, 전역 변수)
	//==============================================================================
	fn find_first_function(&self) -> usize {
		self.instruction_list.iter().position(|instruction| instruction.opcode == opcode::FUNCTION).unwrap_or(self.instruction_list.len())
	}

	//==============================================================================
	/// 꾸밈 하나 정하기. (있으면 값을 바꾸고 없으면 더한다)
	///
	/// # 인자
	/// - `target`: 꾸밀 것의 번호.
	/// - `kind`: 꾸밈의 번호.
	/// - `value`: 값.
	//==============================================================================
	pub fn set_decoration(&mut self, target: u32, kind: u32, value: u32) {
		if let Some(instruction) = self.instruction_list.iter_mut().find(|instruction| instruction.opcode == opcode::DECORATE && instruction.operands[..2] == [target, kind]) {
			instruction.operands[2] = value;
			return;
		}
		self.add_annotation(Instruction::new(opcode::DECORATE, &[target, kind, value]));
	}

	//==============================================================================
	/// 꾸미는 명령 하나 더하기. (꾸밈은 타입 앞에 온다)
	///
	/// # 인자
	/// - `annotation`: OpDecorate 나 OpMemberDecorate.
	//==============================================================================
	pub fn add_annotation(&mut self, annotation: Instruction) {
		let position = self.instruction_list.iter().position(|instruction| (opcode::TYPE_VOID..=opcode::TYPE_POINTER).contains(&instruction.opcode)).unwrap_or(self.instruction_list.len());
		self.instruction_list.insert(position, annotation);
	}

	//==============================================================================
	/// 꾸밈 하나 빼기. (없으면 하는 일이 없다)
	///
	/// # 인자
	/// - `target`: 꾸민 것의 번호.
	/// - `kind`: 꾸밈의 번호.
	//==============================================================================
	pub fn remove_decoration(&mut self, target: u32, kind: u32) {
		self.instruction_list.retain(|instruction| instruction.opcode != opcode::DECORATE || instruction.operands[..2] != [target, kind]);
	}

	//==============================================================================
	/// 이름 바꾸기.
	///
	/// # 인자
	/// - `target`: 이름이 붙은 것의 번호.
	/// - `name`: 새 이름.
	//==============================================================================
	pub fn set_name(&mut self, target: u32, name: &str) {
		self.instruction_list.retain(|instruction| instruction.opcode != opcode::NAME || instruction.operands[0] != target);
		self.insert_name(opcode::NAME, &[target], name);
	}

	//==============================================================================
	/// 새 구조체의 칸에 이름 붙이기.
	///
	/// # 인자
	/// - `type_id`: 구조체.
	/// - `member`: 칸의 차례.
	/// - `name`: 이름.
	//==============================================================================
	pub fn set_member_name(&mut self, type_id: u32, member: u32, name: &str) {
		self.insert_name(opcode::MEMBER_NAME, &[type_id, member], name);
	}

	//==============================================================================
	/// 이름 붙이는 명령 넣기. (이름은 꾸밈과 타입 앞에 온다)
	//==============================================================================
	fn insert_name(&mut self, opcode: u16, target: &[u32], name: &str) {
		let position = self.instruction_list.iter().position(|instruction| matches!(instruction.opcode, opcode::NAME | opcode::MEMBER_NAME | opcode::DECORATE | opcode::MEMBER_DECORATE) || instruction.opcode >= opcode::TYPE_VOID && instruction.opcode <= opcode::TYPE_POINTER).unwrap_or(self.instruction_list.len());
		let mut bytes = name.as_bytes().to_vec();
		bytes.resize(name.len() / 4 * 4 + 4, 0);
		let operands: Vec<u32> = target.iter().copied().chain(bytes.chunks_exact(4).map(|chunk| u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))).collect();
		self.instruction_list.insert(position, Instruction { opcode, operands });
	}

	//==============================================================================
	/// 버리는 명령이 있는지. (discard)
	///
	/// # 돌려줌
	/// 있으면 true.
	//==============================================================================
	pub fn uses_discard(&self) -> bool {
		self.instruction_list.iter().any(|instruction| matches!(instruction.opcode, opcode::KILL | opcode::TERMINATE_INVOCATION | opcode::DEMOTE_TO_HELPER_INVOCATION))
	}

	//==============================================================================
	/// 지나지 않는 코드와 쓰지 않는 전역 변수 빼기.
	/// - 상수로 정해지는 갈림(`const bool` 로 끈 갈래)을 곧은 길로 바꾸고, 닿지 않는 블록과 함수, 그 뒤에 아무도 쓰지 않는 값과 변수를 뺀다.
	/// - 셰이더가 하는 셈은 바뀌지 않는다.
	///
	/// # 인자
	/// - `kept_output_names`: 쓰지 않아도 남길 출력의 이름. (조각이 읽는 것)
	//==============================================================================
	pub fn prune(&mut self, kept_output_names: &HashSet<String>) {
		let first_function = self.find_first_function();
		let global_list = self.instruction_list[..first_function].to_vec();
		let mut removed_ids: HashSet<u32> = self.instruction_list[first_function..].iter().filter_map(Instruction::read_result).collect();
		let mut function_list: Vec<FunctionBody> = split_functions(&self.instruction_list[first_function..]);
		let mut constant_table: HashMap<u32, bool> = global_list.iter().filter(|instruction| matches!(instruction.opcode, opcode::CONSTANT_TRUE | opcode::CONSTANT_FALSE)).map(|instruction| (instruction.operands[1], instruction.opcode == opcode::CONSTANT_TRUE)).collect();
		for function in &mut function_list {
			while fold_constant_branches(function, &mut constant_table) {
				remove_unreachable_blocks(function);
			}
			remove_unreachable_blocks(function);
		}
		// 시작하는 함수에서 부르는 함수만 남긴다.
		let mut reached_functions: HashSet<u32> = HashSet::new();
		let mut pending_list = vec![self.get_entry_function()];
		while let Some(function_id) = pending_list.pop() {
			if reached_functions.insert(function_id) {
				if let Some(function) = function_list.iter().find(|function| function.head[0].operands[1] == function_id) {
					pending_list.extend(function.block_list.iter().flatten().filter(|instruction| instruction.opcode == opcode::FUNCTION_CALL).map(|instruction| instruction.operands[2]));
				}
			}
		}
		function_list.retain(|function| reached_functions.contains(&function.head[0].operands[1]));
		remove_unused_values(&mut function_list);
		self.instruction_list = global_list;
		self.instruction_list.extend(function_list.into_iter().flat_map(|function| function.head.into_iter().chain(function.block_list.into_iter().flatten()).chain([Instruction::new(opcode::FUNCTION_END, &[])])));
		// 없어진 것의 이름과 꾸밈도 뺀다. (가리키는 것이 없으면 명세에 어긋난다)
		for instruction in &self.instruction_list[first_function..] {
			instruction.read_result().map(|id| removed_ids.remove(&id));
		}
		self.instruction_list.retain(|instruction| !matches!(instruction.opcode, opcode::NAME | opcode::DECORATE) || !removed_ids.contains(&instruction.operands[0]));
		self.remove_unused_variables(kept_output_names);
	}

	//==============================================================================
	/// 함수가 쓰지 않는 전역 변수와 그 이름, 꾸밈, 드나드는 목록의 자리 빼기.
	//==============================================================================
	fn remove_unused_variables(&mut self, kept_output_names: &HashSet<String>) {
		let first_function = self.find_first_function();
		let used_ids: HashSet<u32> = self.instruction_list[first_function..].iter().flat_map(|instruction| instruction.list_used_ids()).collect();
		let index = ModuleIndex::new(self);
		let removed_ids: HashSet<u32> = index.variable_list.iter().filter(|variable| {
			let is_kept = variable.storage_class == storage_class::OUTPUT && kept_output_names.contains(index.get_name(variable.id));
			!used_ids.contains(&variable.id) && !is_kept
		}).map(|variable| variable.id).collect();
		self.instruction_list.retain(|instruction| match instruction.opcode {
			opcode::NAME | opcode::DECORATE => !removed_ids.contains(&instruction.operands[0]),
			opcode::VARIABLE => !removed_ids.contains(&instruction.operands[1]),
			_ => true,
		});
		self.remove_interface_variables(&removed_ids);
	}

	//==============================================================================
	/// 시작하는 함수가 드나든다고 적은 목록에서 빼기.
	//==============================================================================
	fn remove_interface_variables(&mut self, removed_ids: &HashSet<u32>) {
		if let Some(entry_point) = self.instruction_list.iter_mut().find(|instruction| instruction.opcode == opcode::ENTRY_POINT) {
			let name_word_count = entry_point.operands[2..].iter().position(|word| word >> 24 == 0).unwrap_or(0) + 1;
			let interface_list = entry_point.operands.split_off(2 + name_word_count);
			entry_point.operands.extend(interface_list.into_iter().filter(|id| !removed_ids.contains(id)));
		}
	}

	//==============================================================================
	/// 드나드는 변수를 셰이더 안의 변수로 바꾸기. (쓰고 읽는 코드는 그대로, 밖과만 잇지 않는다)
	///
	/// # 인자
	/// - `variable`: 입력이나 출력 변수.
	//==============================================================================
	pub fn make_private(&mut self, variable: &Variable) {
		let index = ModuleIndex::new(self);
		// 그 변수와 거기서 찾아간 자리들의 가리키는 타입을 모두 바꾼다.
		let mut pointer_ids: HashSet<u32> = HashSet::from([variable.id]);
		let mut pointed_types: BTreeSet<u32> = BTreeSet::from([variable.type_id]);
		for instruction in self.instruction_list.iter().filter(|instruction| matches!(instruction.opcode, opcode::ACCESS_CHAIN | opcode::IN_BOUNDS_ACCESS_CHAIN)) {
			if pointer_ids.contains(&instruction.operands[2]) {
				pointer_ids.insert(instruction.operands[1]);
				if let Some(SpirvType::Pointer(_, pointed_type)) = index.get_type(instruction.operands[0]) {
					pointed_types.insert(*pointed_type);
				}
			}
		}
		// 타입은 변수의 앞에 온다. (이미 있는 타입이 변수의 뒤에 적혔으면 앞으로 옮긴다)
		let mut pointer_type_table: HashMap<u32, u32> = HashMap::new();
		for pointed_type in pointed_types {
			let find_variable = |module: &Module| module.instruction_list.iter().position(|instruction| instruction.opcode == opcode::VARIABLE && instruction.operands[1] == variable.id).unwrap_or(0);
			let existing_position = self.instruction_list.iter().position(|instruction| instruction.opcode == opcode::TYPE_POINTER && instruction.operands[1..] == [storage_class::PRIVATE, pointed_type]);
			let pointer_type = match existing_position {
				Some(position) => {
					let instruction = self.instruction_list.remove(position);
					let pointer_type = instruction.operands[0];
					self.instruction_list.insert(find_variable(self).min(position), instruction);
					pointer_type
				}
				None => {
					let pointer_type = self.create_id();
					self.instruction_list.insert(find_variable(self), Instruction::new(opcode::TYPE_POINTER, &[pointer_type, storage_class::PRIVATE, pointed_type]));
					pointer_type
				}
			};
			pointer_type_table.insert(pointed_type, pointer_type);
		}
		for instruction in &mut self.instruction_list {
			if !matches!(instruction.opcode, opcode::VARIABLE | opcode::ACCESS_CHAIN | opcode::IN_BOUNDS_ACCESS_CHAIN) || !pointer_ids.contains(&instruction.operands[1]) {
				continue;
			}
			if let Some(SpirvType::Pointer(_, pointed_type)) = index.get_type(instruction.operands[0]) {
				instruction.operands[0] = pointer_type_table[pointed_type];
			}
			if instruction.opcode == opcode::VARIABLE {
				instruction.operands[2] = storage_class::PRIVATE;
			}
		}
		self.instruction_list.retain(|instruction| instruction.opcode != opcode::DECORATE || instruction.operands[0] != variable.id);
		self.remove_interface_variables(&HashSet::from([variable.id]));
	}

	//==============================================================================
	/// 정점 셰이더의 깊이를 -w ~ w 에서 0 ~ w 로 옮기기. (Vulkan 에 줄 SPIR-V, MSL 과 HLSL 은 spirv-cross 의 --fixup-clipspace 가 같은 셈을 한다)
	/// - 시작하는 함수가 끝나는 자리마다 gl_Position.z = (gl_Position.z + gl_Position.w) * 0.5 를 넣는다. gl_Position 을 쓰지 않는 셰이더면 하는 일이 없다.
	//==============================================================================
	pub fn fix_vertex_depth(&mut self) {
		let index = ModuleIndex::new(self);
		let Some((variable_id, member, vector_type)) = index.find_output_member(built_in::POSITION) else {
			return;
		};
		let Some(SpirvType::Vector(float_type, 4)) = index.get_type(vector_type).cloned() else {
			return;
		};
		let entry_function = self.get_entry_function();
		// 있는 타입과 상수는 다시 쓰고 없으면 짓는다. (같은 타입을 둘 두면 안 된다)
		let pointer_type = self.find_or_create_global(opcode::TYPE_POINTER, |id| vec![id, storage_class::OUTPUT, vector_type], 0);
		let integer_type = self.find_or_create_global(opcode::TYPE_INT, |id| vec![id, 32, 1], 0);
		let member_constant = self.find_or_create_global(opcode::CONSTANT, |id| vec![integer_type, id, member], 1);
		let half_constant = self.find_or_create_global(opcode::CONSTANT, |id| vec![float_type, id, 0.5f32.to_bits()], 1);
		let mut fixed_list = Vec::with_capacity(self.instruction_list.len() + 8);
		let mut is_in_entry = false;
		for instruction in std::mem::take(&mut self.instruction_list) {
			if instruction.opcode == opcode::FUNCTION {
				is_in_entry = instruction.operands[1] == entry_function;
			}
			if is_in_entry && instruction.opcode == opcode::RETURN {
				let [chain, position, depth, scale, sum, half, fixed] = std::array::from_fn(|_| self.create_id());
				fixed_list.extend([
					Instruction::new(opcode::ACCESS_CHAIN, &[pointer_type, chain, variable_id, member_constant]),
					Instruction::new(opcode::LOAD, &[vector_type, position, chain]),
					Instruction::new(opcode::COMPOSITE_EXTRACT, &[float_type, depth, position, 2]),
					Instruction::new(opcode::COMPOSITE_EXTRACT, &[float_type, scale, position, 3]),
					Instruction::new(opcode::F_ADD, &[float_type, sum, depth, scale]),
					Instruction::new(opcode::F_MUL, &[float_type, half, sum, half_constant]),
					Instruction::new(opcode::COMPOSITE_INSERT, &[vector_type, fixed, half, position, 2]),
					Instruction::new(opcode::STORE, &[chain, fixed]),
				]);
			}
			fixed_list.push(instruction);
		}
		self.instruction_list = fixed_list;
	}

	//==============================================================================
	/// 같은 타입이나 상수를 찾고 없으면 함수 앞에 더하기.
	///
	/// # 인자
	/// - `opcode`: 명령의 번호.
	/// - `create_operands`: 결과의 번호를 받아 피연산자를 짓는 함수.
	/// - `result_position`: 피연산자에서 결과 번호의 자리. (타입은 0, 상수는 1)
	///
	/// # 돌려줌
	/// 결과의 번호.
	//==============================================================================
	pub fn find_or_create_global(&mut self, opcode: u16, create_operands: impl Fn(u32) -> Vec<u32>, result_position: usize) -> u32 {
		if let Some(id) = self.list_instructions(opcode).filter_map(|instruction| instruction.operands.get(result_position).filter(|id| instruction.operands == create_operands(**id)).copied()).next() {
			return id;
		}
		let id = self.create_id();
		self.add_global(Instruction { opcode, operands: create_operands(id) });
		id
	}

	//==============================================================================
	/// 타입, 상수, 전역 변수의 명령 하나를 함수 앞에 더하기.
	///
	/// # 인자
	/// - `instruction`: 명령.
	//==============================================================================
	pub fn add_global(&mut self, instruction: Instruction) {
		let position = self.find_first_function();
		self.instruction_list.insert(position, instruction);
	}

	//==============================================================================
	/// 전역 변수 하나 더하기. (입력과 출력이면 시작하는 함수가 드나드는 목록에도 넣는다)
	///
	/// # 인자
	/// - `storage_class`: 저장 갈래.
	/// - `type_id`: 담는 것의 타입.
	/// - `name`: 이름.
	///
	/// # 돌려줌
	/// 변수의 번호.
	//==============================================================================
	pub fn add_variable(&mut self, storage_class: u32, type_id: u32, name: &str) -> u32 {
		let pointer_type = self.find_or_create_global(opcode::TYPE_POINTER, |id| vec![id, storage_class, type_id], 0);
		let variable_id = self.create_id();
		self.add_global(Instruction::new(opcode::VARIABLE, &[pointer_type, variable_id, storage_class]));
		self.set_name(variable_id, name);
		if matches!(storage_class, storage_class::INPUT | storage_class::OUTPUT) {
			if let Some(entry_point) = self.instruction_list.iter_mut().find(|instruction| instruction.opcode == opcode::ENTRY_POINT) {
				entry_point.operands.push(variable_id);
			}
		}
		variable_id
	}

	//==============================================================================
	/// 정점 셰이더의 시작하는 함수를 새 함수로 감싸기. (앞의 코드, 원래 함수, 뒤의 코드의 차례로 돈다, 원래 함수가 가운데서 끝나도 뒤의 코드는 돈다)
	/// - 시작하는 함수는 다른 함수가 부를 수 없어서, 새 함수가 시작하는 함수가 되고 원래 것은 보통 함수가 된다.
	///
	/// # 인자
	/// - `prologue`: 앞의 코드. (갈림이 없는 명령들)
	/// - `epilogue`: 뒤의 코드.
	//==============================================================================
	pub fn wrap_vertex_entry(&mut self, prologue: Vec<Instruction>, epilogue: Vec<Instruction>) {
		let entry_function = self.get_entry_function();
		let Some([void_type, function_type]) = self.list_instructions(opcode::FUNCTION).find(|instruction| instruction.operands[1] == entry_function).map(|instruction| [instruction.operands[0], instruction.operands[3]]) else {
			return;
		};
		let [wrapper, label, call] = std::array::from_fn(|_| self.create_id());
		self.instruction_list.extend([Instruction::new(opcode::FUNCTION, &[void_type, wrapper, 0, function_type]), Instruction::new(opcode::LABEL, &[label])]);
		self.instruction_list.extend(prologue);
		self.instruction_list.push(Instruction::new(opcode::FUNCTION_CALL, &[void_type, call, entry_function]));
		self.instruction_list.extend(epilogue);
		self.instruction_list.extend([Instruction::new(opcode::RETURN, &[]), Instruction::new(opcode::FUNCTION_END, &[])]);
		if let Some(entry_point) = self.instruction_list.iter_mut().find(|instruction| instruction.opcode == opcode::ENTRY_POINT) {
			entry_point.operands[1] = wrapper;
		}
		self.set_name(entry_function, "vanillaMain");
		self.set_name(wrapper, "main");
	}

	//==============================================================================
	/// 이름과 글의 정보 빼기. (백엔드는 되비추기 자료를 보므로 쓰지 않는다)
	//==============================================================================
	pub fn strip_names(&mut self) {
		self.instruction_list.retain(|instruction| !matches!(instruction.opcode, opcode::SOURCE_CONTINUED | opcode::SOURCE | opcode::SOURCE_EXTENSION | opcode::NAME | opcode::MEMBER_NAME | opcode::STRING | opcode::LINE | opcode::NO_LINE | opcode::MODULE_PROCESSED));
	}
}

//==============================================================================
/// 함수들을 블록으로 나누기.
//==============================================================================
fn split_functions(instruction_list: &[Instruction]) -> Vec<FunctionBody> {
	let mut function_list: Vec<FunctionBody> = Vec::new();
	for instruction in instruction_list {
		match instruction.opcode {
			opcode::FUNCTION => {
				function_list.push(FunctionBody { head: vec![instruction.clone()], block_list: Vec::new() });
			}
			opcode::FUNCTION_END => {}
			_ => {
				let Some(function) = function_list.last_mut() else {
					continue;
				};
				if instruction.opcode == opcode::LABEL {
					function.block_list.push(Vec::new());
				}
				match function.block_list.last_mut() {
					Some(block) => block.push(instruction.clone()),
					None => function.head.push(instruction.clone()),
				}
			}
		}
	}
	function_list
}

//==============================================================================
/// 상수로 정해지는 갈림을 곧은 길로 바꾸기. (참과 거짓의 셈도 같이 편다, 하나라도 바꿨으면 true)
//==============================================================================
fn fold_constant_branches(function: &mut FunctionBody, constant_table: &mut HashMap<u32, bool>) -> bool {
	let mut is_changed = true;
	while is_changed {
		is_changed = false;
		for instruction in function.block_list.iter().flatten() {
			let operands = &instruction.operands;
			let read = |position: usize| operands.get(position).and_then(|id| constant_table.get(id)).copied();
			let value = match instruction.opcode {
				opcode::LOGICAL_NOT => read(2).map(|value| !value),
				opcode::LOGICAL_AND if read(2) == Some(false) || read(3) == Some(false) => Some(false),
				opcode::LOGICAL_AND => read(2).zip(read(3)).map(|_| true),
				opcode::LOGICAL_OR if read(2) == Some(true) || read(3) == Some(true) => Some(true),
				opcode::LOGICAL_OR => read(2).zip(read(3)).map(|_| false),
				opcode::COPY_OBJECT => read(2),
				opcode::PHI => read(2).filter(|first| (2..operands.len()).step_by(2).all(|position| read(position) == Some(*first))),
				_ => None,
			};
			if let Some(value) = value {
				is_changed |= constant_table.insert(operands[1], value).is_none();
			}
		}
	}
	let mut is_folded = false;
	for block in &mut function.block_list {
		let Some(branch) = block.last().filter(|instruction| instruction.opcode == opcode::BRANCH_CONDITIONAL) else {
			continue;
		};
		let Some(condition) = constant_table.get(&branch.operands[0]) else {
			continue;
		};
		let target = branch.operands[if *condition { 1 } else { 2 }];
		block.pop();
		block.pop_if(|instruction| instruction.opcode == opcode::SELECTION_MERGE);
		block.push(Instruction::new(opcode::BRANCH, &[target]));
		is_folded = true;
	}
	is_folded
}

//==============================================================================
/// 블록의 레이블.
//==============================================================================
fn get_label(block: &[Instruction]) -> u32 {
	block[0].operands[0]
}

//==============================================================================
/// 블록이 끝나고 갈 수 있는 레이블들.
//==============================================================================
fn list_successors(block: &[Instruction]) -> Vec<u32> {
	let Some(terminator) = block.last() else {
		return Vec::new();
	};
	match terminator.opcode {
		opcode::BRANCH => vec![terminator.operands[0]],
		opcode::BRANCH_CONDITIONAL => terminator.operands[1..3].to_vec(),
		// 고르는 값, 기본 레이블, (값, 레이블) 들.
		opcode::SWITCH => std::iter::once(terminator.operands[1]).chain(terminator.operands[2..].chunks_exact(2).map(|pair| pair[1])).collect(),
		_ => Vec::new(),
	}
}

//==============================================================================
/// 닿지 않는 블록을 빼고, 남은 블록이 받는 값에서 이제 오지 않는 쪽을 빼기. (갈림과 고리가 모이는 자리는 닿지 않아도 남긴다, 명세가 있어야 한다고 한다)
//==============================================================================
fn remove_unreachable_blocks(function: &mut FunctionBody) {
	let block_table: HashMap<u32, usize> = function.block_list.iter().enumerate().map(|(index, block)| (get_label(block), index)).collect();
	let mut reached_blocks: HashSet<u32> = HashSet::new();
	let mut pending_list: Vec<u32> = function.block_list.first().map(|block| get_label(block)).into_iter().collect();
	while let Some(label) = pending_list.pop() {
		let Some(block) = block_table.get(&label).map(|index| &function.block_list[*index]) else {
			continue;
		};
		if reached_blocks.insert(label) {
			pending_list.extend(list_successors(block));
			for instruction in block {
				match instruction.opcode {
					opcode::SELECTION_MERGE => pending_list.push(instruction.operands[0]),
					opcode::LOOP_MERGE => pending_list.extend(&instruction.operands[..2]),
					_ => {}
				}
			}
		}
	}
	function.block_list.retain(|block| reached_blocks.contains(&get_label(block)));
	let edge_list: HashSet<(u32, u32)> = function.block_list.iter().flat_map(|block| list_successors(block).into_iter().map(|successor| (get_label(block), successor))).collect();
	for block in &mut function.block_list {
		let label = get_label(block);
		for instruction in block.iter_mut().filter(|instruction| instruction.opcode == opcode::PHI) {
			let source_list = instruction.operands.split_off(2);
			instruction.operands.extend(source_list.chunks_exact(2).filter(|pair| edge_list.contains(&(pair[1], label))).flatten());
		}
	}
}

//==============================================================================
/// 아무도 쓰지 않는 값 빼기. (다른 것에 영향을 주지 않는 명령과, 쓰기만 하고 읽지 않는 함수 안의 변수)
/// - 끈 갈래에서만 쓰던 값이 갈래 밖에서 텍스처나 유니폼을 읽고 있으면, 그 선언이 쓰는 것으로 남기 때문이다.
//==============================================================================
fn remove_unused_values(function_list: &mut [FunctionBody]) {
	loop {
		// 쓰는 자리의 번호와, 저장하는 자리로만 나오는 번호.
		let (mut used_ids, mut stored_ids): (HashSet<u32>, HashSet<u32>) = (HashSet::new(), HashSet::new());
		for instruction in function_list.iter().flat_map(|function| function.head.iter().chain(function.block_list.iter().flatten())) {
			let mut id_list = instruction.list_used_ids();
			if instruction.opcode == opcode::STORE {
				stored_ids.insert(id_list.remove(0));
			}
			used_ids.extend(id_list);
		}
		let local_ids: HashSet<u32> = function_list.iter().flat_map(|function| function.block_list.iter().flatten()).filter(|instruction| instruction.opcode == opcode::VARIABLE).map(|instruction| instruction.operands[1]).collect();
		let is_dead_local = |id: &u32| local_ids.contains(id) && !used_ids.contains(id);
		let mut is_changed = false;
		for block in function_list.iter_mut().flat_map(|function| function.block_list.iter_mut()) {
			let instruction_count = block.len();
			block.retain(|instruction| match instruction.opcode {
				opcode::STORE => !is_dead_local(&instruction.operands[0]),
				opcode::VARIABLE => !is_dead_local(&instruction.operands[1]),
				_ => !instruction.is_pure_value() || used_ids.contains(&instruction.operands[1]) || stored_ids.contains(&instruction.operands[1]),
			});
			is_changed |= block.len() != instruction_count;
		}
		if !is_changed {
			return;
		}
	}
}

//==============================================================================
/// 전역 변수 하나.
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub struct Variable {
	/// 번호.
	pub id: u32,
	/// 담는 것의 타입. (가리키는 타입이 아니라 가리킨 것)
	pub type_id: u32,
	/// 저장 갈래.
	pub storage_class: u32,
}

//==============================================================================
/// 모듈의 이름, 꾸밈, 타입, 상수, 전역 변수를 번호로 찾는 표.
//==============================================================================
pub struct ModuleIndex {
	name_table: HashMap<u32, String>,
	member_name_table: HashMap<(u32, u32), String>,
	decoration_table: HashMap<(u32, u32), u32>,
	member_decoration_table: HashMap<(u32, u32, u32), u32>,
	type_table: HashMap<u32, SpirvType>,
	/// 32 비트 상수의 비트.
	pub constant_table: HashMap<u32, u32>,
	/// 전역 변수. (적힌 차례)
	pub variable_list: Vec<Variable>,
}

impl ModuleIndex {
	//==============================================================================
	/// 모듈에서 짓기.
	///
	/// # 인자
	/// - `module`: 모듈.
	///
	/// # 돌려줌
	/// 표.
	//==============================================================================
	pub fn new(module: &Module) -> ModuleIndex {
		let mut index = ModuleIndex { name_table: HashMap::new(), member_name_table: HashMap::new(), decoration_table: HashMap::new(), member_decoration_table: HashMap::new(), type_table: HashMap::new(), constant_table: HashMap::new(), variable_list: Vec::new() };
		for instruction in &module.instruction_list {
			let operands = &instruction.operands;
			match instruction.opcode {
				opcode::NAME => {
					index.name_table.insert(operands[0], read_literal_text(&operands[1..]));
				}
				opcode::MEMBER_NAME => {
					index.member_name_table.insert((operands[0], operands[1]), read_literal_text(&operands[2..]));
				}
				opcode::DECORATE => {
					index.decoration_table.insert((operands[0], operands[1]), operands.get(2).copied().unwrap_or(0));
				}
				opcode::MEMBER_DECORATE => {
					index.member_decoration_table.insert((operands[0], operands[1], operands[2]), operands.get(3).copied().unwrap_or(0));
				}
				opcode::CONSTANT => {
					index.constant_table.insert(operands[1], operands[2]);
				}
				opcode::FUNCTION => {
					break;
				}
				opcode::VARIABLE => {
					if let Some(SpirvType::Pointer(storage_class, type_id)) = index.type_table.get(&operands[0]) {
						index.variable_list.push(Variable { id: operands[1], type_id: *type_id, storage_class: *storage_class });
					}
				}
				_ => {
					let spirv_type = match instruction.opcode {
						opcode::TYPE_BOOL => SpirvType::Bool,
						opcode::TYPE_INT => SpirvType::Integer(operands[2] != 0),
						opcode::TYPE_FLOAT => SpirvType::Float,
						opcode::TYPE_VECTOR => SpirvType::Vector(operands[1], operands[2]),
						opcode::TYPE_MATRIX => SpirvType::Matrix(operands[1], operands[2]),
						opcode::TYPE_ARRAY => SpirvType::Array(operands[1], index.constant_table.get(&operands[2]).copied().unwrap_or(1)),
						opcode::TYPE_STRUCT => SpirvType::Struct(operands[1..].to_vec()),
						opcode::TYPE_IMAGE => SpirvType::Image { sampled_type: operands[1], dimension: operands[2], is_compare: operands[3] == 1, is_arrayed: operands[4] == 1 },
						opcode::TYPE_SAMPLED_IMAGE => SpirvType::SampledImage(operands[1]),
						opcode::TYPE_POINTER => SpirvType::Pointer(operands[1], operands[2]),
						_ => continue,
					};
					index.type_table.insert(operands[0], spirv_type);
				}
			}
		}
		index
	}

	//==============================================================================
	/// 이름. (없으면 빈 글)
	///
	/// # 인자
	/// - `id`: 번호.
	///
	/// # 돌려줌
	/// 이름.
	//==============================================================================
	pub fn get_name(&self, id: u32) -> &str {
		self.name_table.get(&id).map_or("", String::as_str)
	}

	//==============================================================================
	/// 구조체 칸의 이름. (없으면 빈 글)
	///
	/// # 인자
	/// - `type_id`: 구조체.
	/// - `member`: 칸의 차례.
	///
	/// # 돌려줌
	/// 이름.
	//==============================================================================
	pub fn get_member_name(&self, type_id: u32, member: u32) -> &str {
		self.member_name_table.get(&(type_id, member)).map_or("", String::as_str)
	}

	//==============================================================================
	/// 꾸밈의 값.
	///
	/// # 인자
	/// - `id`: 번호.
	/// - `kind`: 꾸밈의 번호.
	///
	/// # 돌려줌
	/// 값. (값이 없는 꾸밈이면 0) 꾸미지 않았으면 None.
	//==============================================================================
	pub fn get_decoration(&self, id: u32, kind: u32) -> Option<u32> {
		self.decoration_table.get(&(id, kind)).copied()
	}

	//==============================================================================
	/// 구조체 칸의 꾸밈의 값.
	///
	/// # 인자
	/// - `type_id`: 구조체.
	/// - `member`: 칸의 차례.
	/// - `kind`: 꾸밈의 번호.
	///
	/// # 돌려줌
	/// 값. 꾸미지 않았으면 None.
	//==============================================================================
	pub fn get_member_decoration(&self, type_id: u32, member: u32, kind: u32) -> Option<u32> {
		self.member_decoration_table.get(&(type_id, member, kind)).copied()
	}

	//==============================================================================
	/// 내장 값이 담긴 출력 블록의 칸. (gl_Position 과 gl_PointSize 는 한 블록의 칸이다)
	///
	/// # 인자
	/// - `kind`: 내장 값의 번호.
	///
	/// # 돌려줌
	/// 블록 변수, 칸의 차례, 칸의 타입. 없으면 None.
	//==============================================================================
	pub fn find_output_member(&self, kind: u32) -> Option<(u32, u32, u32)> {
		self.variable_list.iter().filter(|variable| variable.storage_class == storage_class::OUTPUT).find_map(|variable| match self.get_type(variable.type_id) {
			Some(SpirvType::Struct(member_list)) => (0..member_list.len() as u32).find(|member| self.get_member_decoration(variable.type_id, *member, decoration::BUILT_IN) == Some(kind)).map(|member| (variable.id, member, member_list[member as usize])),
			_ => None,
		})
	}

	//==============================================================================
	/// 내장 값의 입력 변수.
	///
	/// # 인자
	/// - `kind`: 내장 값의 번호.
	///
	/// # 돌려줌
	/// 변수. 읽지 않으면 None.
	//==============================================================================
	pub fn find_built_in_input(&self, kind: u32) -> Option<Variable> {
		self.variable_list.iter().find(|variable| variable.storage_class == storage_class::INPUT && self.get_decoration(variable.id, decoration::BUILT_IN) == Some(kind)).copied()
	}

	//==============================================================================
	/// 타입.
	///
	/// # 인자
	/// - `type_id`: 번호.
	///
	/// # 돌려줌
	/// 타입. 모르는 것이면 None.
	//==============================================================================
	pub fn get_type(&self, type_id: u32) -> Option<&SpirvType> {
		self.type_table.get(&type_id)
	}
}

//==============================================================================
/// 낱말에 담긴 글. (0 으로 끝난다)
//==============================================================================
fn read_literal_text(word_list: &[u32]) -> String {
	let bytes: Vec<u8> = word_list.iter().flat_map(|word| word.to_le_bytes()).take_while(|byte| *byte != 0).collect();
	String::from_utf8_lossy(&bytes).into_owned()
}
