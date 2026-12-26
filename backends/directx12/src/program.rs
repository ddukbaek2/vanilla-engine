//==============================================================================
//! 프로그램. (유니폼의 그림자 블록, 이름 물음)
//! - 셰이더를 찾고 짓는 것은 builder.rs 다. 맡기기(is_deferred)는 꾸러미에서 읽고 푸는 것까지 일꾼이 한다. 그래서 개발 때 그 자리에서 굽는 시간도 그리는 스레드를 막지 않는다.
//! - 느슨한 유니폼은 단계마다의 블록 바이트에 적어 두고, 바뀐 블록만 그리기 앞에 고리 버퍼로 올린다.
//==============================================================================
use crate::memory::BufferSlice;
use crate::worker::{log_build, BuildSlot};
use std::sync::Arc;
use std::time::Instant;
use vanilla::graphicsdevice::shaderpack::{ShaderAttribute, ShaderCode, ShaderComponent, ShaderPackPair, ShaderReflection, ShaderTarget, ShaderUniformLocation, ShaderUniformPlace, ShaderValueType, SourceHash, FRAGMENT_STAGE, VERTEX_STAGE};
use vanilla::graphicsdevice::{PipelineDescriptor, ProgramDescriptor, TextureShape, UniformValue};
use windows::Win32::Graphics::Direct3D12::ID3D12PipelineState;

/// 유니폼 자리의 번호에서 샘플러를 가르는 비트.
const SAMPLER_LOCATION_BIT: u32 = 1 << 31;
/// 유니폼 자리의 번호에서 배열의 원소가 차지하는 비트 수.
const LOCATION_ELEMENT_BIT_COUNT: u32 = 16;
/// DXIL 을 담은 꾸러미(DXBC 컨테이너)의 표시.
const CONTAINER_MARK: &[u8; 4] = b"DXBC";

/// 찾은 셰이더. (뒤 스레드에서 넘어온다)
#[derive(Clone)]
pub(crate) struct BuiltShader {
	/// 정점과 조각 글의 해시. (같으면 같은 셰이더다)
	pub(crate) hashes: [SourceHash; 2],
	pub(crate) reflection: Arc<ShaderReflection>,
	pub(crate) code: Arc<ShaderCode>,
	/// 꾸러미에 적힌 파이프라인. (일꾼에게 맡겨 둔 것)
	pub(crate) pipeline_list: Arc<[Arc<BuildSlot<ID3D12PipelineState>>]>,
}

impl BuiltShader {
	//==============================================================================
	/// 꾸러미에 적힌 파이프라인까지 다 지었는지. (짓지 못한 것도 끝난 것이다, 그릴 때 까닭을 준다)
	//==============================================================================
	fn has_pipelines(&self) -> bool {
		self.pipeline_list.iter().all(|pipeline| pipeline.is_finished())
	}
}

//==============================================================================
/// 짝에서 DXIL 꺼내기.
///
/// # 인자
/// - `label`: 프로그램의 이름.
/// - `pair`: 꾸러미에서 읽은 짝. (DXIL 을 꺼낸다)
///
/// # 돌려줌
/// DXIL. 없거나 검증된 것이 아니면 까닭.
//==============================================================================
pub(crate) fn find_code(label: &str, pair: &mut ShaderPackPair) -> Result<ShaderCode, String> {
	let code_index = pair.code_list.iter().position(|code| code.target == ShaderTarget::Dxil).ok_or_else(|| format!("프로그램 '{}' 의 꾸러미에 DXIL 이 없습니다.", label))?;
	let code = pair.code_list.swap_remove(code_index);
	for (stage_name, bytes) in [("정점", &code.vertex), ("조각", &code.fragment)] {
		// 컨테이너의 앞 20 바이트가 표시와 검증기의 해시다. 해시가 0 이면 윈도우가 받지 않는다.
		if !bytes.starts_with(CONTAINER_MARK) || bytes.get(4..20).is_none_or(|hash| hash.iter().all(|byte| *byte == 0)) {
			return Err(format!("셰이더 컴파일 실패: '{}' 의 {} 셰이더가 검증된 DXIL 이 아닙니다. tools/shaderbaker 로 꾸러미를 다시 굽습니다.", label, stage_name));
		}
	}
	Ok(code)
}

/// 프로그램의 샘플러 하나. (배열은 원소마다 하나)
#[derive(Clone, Copy)]
pub(crate) struct SamplerBinding {
	pub(crate) shape: TextureShape,
	pub(crate) component: ShaderComponent,
	pub(crate) is_compare: bool,
	/// 정점과 조각의 자리.
	pub(crate) slots: [Option<u32>; 2],
	/// 읽을 텍스처 유닛. (GL 처럼 처음 값은 0)
	pub(crate) unit: u32,
}

/// 이름 있는 유니폼 블록 하나. (거는 자리는 뿌리 서명이 안다, pipeline.rs)
#[derive(Clone, Copy)]
pub(crate) struct BlockBinding {
	pub(crate) byte_count: u32,
	/// 읽을 묶는 번호. (GL 처럼 처음 값은 0)
	pub(crate) block_binding: u32,
}

/// 느슨한 유니폼을 모은 블록 하나. (거는 자리는 뿌리 서명이 안다)
pub(crate) struct LooseBlock {
	bytes: Vec<u8>,
	/// 마지막으로 올린 자리와 그 차례. (값이 바뀌면 None)
	pub(crate) uploaded: Option<(BufferSlice, u64)>,
}

impl LooseBlock {
	//==============================================================================
	/// 블록의 내용.
	//==============================================================================
	#[inline]
	pub(crate) fn get_bytes(&self) -> &[u8] {
		&self.bytes
	}

	//==============================================================================
	/// 원소 하나 쓰기. (열마다 자리에 옮기고, 값이 달라졌을 때만 다시 올리게 한다)
	///
	/// # 인자
	/// - `place`: 유니폼의 자리.
	/// - `element`: 배열의 원소.
	/// - `element_bytes`: 원소의 바이트. (열이 빈틈없이 이어진다)
	/// - `column_byte_count`: 열 하나의 바이트.
	//==============================================================================
	#[inline]
	fn store(&mut self, place: &ShaderUniformPlace, element: usize, element_bytes: &[u8], column_byte_count: usize) {
		let element_offset = place.byte_offset as usize + element * place.array_stride as usize;
		for (column, column_bytes) in element_bytes.chunks_exact(column_byte_count).enumerate() {
			let column_offset = element_offset + column * place.matrix_stride as usize;
			let target = &mut self.bytes[column_offset..column_offset + column_byte_count];
			if target != column_bytes {
				target.copy_from_slice(column_bytes);
				self.uploaded = None;
			}
		}
	}
}

/// 정점 속성 하나.
#[derive(Clone, Copy)]
pub(crate) struct AttributeBinding {
	/// 정점 묶음에서 읽을 자리. (프로그램을 지을 때 고른 자리)
	pub(crate) location: u32,
	/// 구운 셰이더의 자리.
	pub(crate) baked_location: u32,
	/// 의미의 자리와 행렬의 열. (행렬이 아니면 None)
	pub(crate) matrix_place: Option<(u32, u32)>,
	/// 되비추기 자료의 속성 번호.
	pub(crate) attribute_index: usize,
	pub(crate) component: ShaderComponent,
}

/// 다 지은 프로그램.
pub(crate) struct Program {
	pub(crate) shader: BuiltShader,
	pub(crate) sampler_list: Vec<SamplerBinding>,
	/// 샘플러의 번호마다 sampler_list 의 첫 칸.
	sampler_first_list: Vec<u32>,
	pub(crate) block_list: Vec<BlockBinding>,
	pub(crate) loose_block_list: [Option<LooseBlock>; 2],
	pub(crate) attribute_list: Vec<AttributeBinding>,
}

/// 프로그램의 상태.
pub(crate) enum ProgramState {
	/// 맡긴 채다.
	Building(Arc<BuildSlot<BuiltShader>>),
	/// 다 지었다.
	Ready(Box<Program>),
}

/// 프로그램 하나의 기억.
pub(crate) struct ProgramRecord {
	pub(crate) label: String,
	pub(crate) state: ProgramState,
	/// 지을 때 준 속성의 자리.
	attribute_location_list: Vec<(String, u32)>,
	/// 지을 때 준 유니폼 블록.
	uniform_block_list: Vec<(String, u32)>,
	/// 다 지은 뒤 미리 지을 파이프라인.
	pub(crate) waiting_pipeline_list: Vec<PipelineDescriptor>,
}

impl ProgramRecord {
	//==============================================================================
	/// 짓기 시작한 프로그램의 기억.
	//==============================================================================
	pub(crate) fn new(descriptor: &ProgramDescriptor, slot: Arc<BuildSlot<BuiltShader>>) -> ProgramRecord {
		let copy_list = |list: &[(&str, u32)]| list.iter().map(|(name, number)| (String::from(*name), *number)).collect();
		ProgramRecord { label: String::from(descriptor.label), state: ProgramState::Building(slot), attribute_location_list: copy_list(descriptor.attribute_locations), uniform_block_list: copy_list(descriptor.uniform_blocks), waiting_pipeline_list: Vec::new() }
	}

	//==============================================================================
	/// 맡긴 짓기 끝내기. (끝날 때까지 기다린다, 이미 끝냈으면 하는 일이 없다)
	//==============================================================================
	pub(crate) fn finish(&mut self) -> Result<(), String> {
		let ProgramState::Building(slot) = &self.state else {
			return Ok(());
		};
		let start_instant = Instant::now();
		let is_waited = !slot.is_finished();
		let shader = slot.wait()?;
		if is_waited {
			log_build("맡긴 셰이더", &self.label, start_instant);
		}
		let mut program = Program::new(shader, &self.attribute_location_list);
		for (block_name, block_binding) in &self.uniform_block_list {
			program.set_uniform_block(block_name, *block_binding);
		}
		self.state = ProgramState::Ready(Box::new(program));
		Ok(())
	}

	//==============================================================================
	/// 맡긴 짓기가 끝났는지. (기다리지 않는다)
	/// - 꾸러미에 적힌 파이프라인까지 다 지어야 끝난 것이다. 그래서 로딩 동안 끝나기를 기다린 게임은 처음 그릴 때 서지 않는다. 먼저 끝내면(finish) 셰이더만 기다리고 나머지는 뒤에서 이어 짓는다.
	//==============================================================================
	pub(crate) fn is_built(&self) -> bool {
		match &self.state {
			ProgramState::Building(slot) => {
				slot.find_result().is_some_and(|result| result.map_or(true, |shader| shader.has_pipelines()))
			}
			ProgramState::Ready(_) => {
				true
			}
		}
	}

	//==============================================================================
	/// 다 지은 프로그램. (맡긴 채면 None)
	//==============================================================================
	#[inline]
	pub(crate) fn find_ready(&self) -> Option<&Program> {
		match &self.state {
			ProgramState::Building(_) => {
				None
			}
			ProgramState::Ready(program) => {
				Some(program)
			}
		}
	}

	//==============================================================================
	/// 다 지은 프로그램 고치기. (맡긴 채면 None)
	//==============================================================================
	#[inline]
	pub(crate) fn find_ready_mut(&mut self) -> Option<&mut Program> {
		match &mut self.state {
			ProgramState::Building(_) => {
				None
			}
			ProgramState::Ready(program) => {
				Some(program)
			}
		}
	}
}

//==============================================================================
/// 속성의 열 하나.
//==============================================================================
pub(crate) fn create_attribute_binding(attribute: &ShaderAttribute, attribute_index: usize, location: u32, column: u32) -> AttributeBinding {
	AttributeBinding { location: location + column, baked_location: attribute.location + column, matrix_place: (attribute.value_type.column_count > 1).then_some((attribute.location, column)), attribute_index, component: attribute.value_type.component }
}

//==============================================================================
/// 속성마다 읽을 자리 정하기. (글에 적힌 자리, 지을 때 준 자리, 나머지는 구운 자리이고 그 자리를 남이 쓰면 빈 자리)
//==============================================================================
fn resolve_attributes(reflection: &ShaderReflection, attribute_location_list: &[(String, u32)]) -> Vec<AttributeBinding> {
	let mut binding_list = Vec::new();
	let mut used_mask = 0u64;
	let mut pending_list = Vec::new();
	for (attribute_index, attribute) in reflection.attributes.iter().enumerate() {
		let chosen_location = attribute.source_location.or_else(|| attribute_location_list.iter().find(|(name, _)| *name == attribute.name).map(|(_, location)| *location));
		let column_count = u32::from(attribute.value_type.column_count);
		match chosen_location {
			Some(location) => {
				for column in 0..column_count {
					used_mask |= 1u64 << (location + column).min(63);
					binding_list.push(create_attribute_binding(attribute, attribute_index, location, column));
				}
			}
			None => {
				pending_list.push((attribute_index, attribute));
			}
		}
	}
	for (attribute_index, attribute) in pending_list {
		let column_count = u32::from(attribute.value_type.column_count);
		let column_mask = (1u64 << column_count) - 1;
		let location = std::iter::once(attribute.location).chain(0..32).find(|location| used_mask & column_mask << location == 0).unwrap_or(attribute.location);
		used_mask |= column_mask << location;
		binding_list.extend((0..column_count).map(|column| create_attribute_binding(attribute, attribute_index, location, column)));
	}
	binding_list
}

impl Program {
	//==============================================================================
	/// 지은 셰이더로 프로그램의 표 세우기.
	//==============================================================================
	fn new(shader: BuiltShader, attribute_location_list: &[(String, u32)]) -> Program {
		let reflection = &shader.reflection;
		let mut sampler_list = Vec::new();
		let mut sampler_first_list = Vec::new();
		for sampler in &reflection.samplers {
			sampler_first_list.push(sampler_list.len() as u32);
			sampler_list.extend((0..sampler.count).map(|element| SamplerBinding { shape: sampler.shape, component: sampler.component, is_compare: sampler.is_compare, slots: sampler.slots.map(|slot| slot.map(|slot| slot + element)), unit: 0 }));
		}
		let block_list = reflection.blocks.iter().map(|block| BlockBinding { byte_count: block.byte_count, block_binding: 0 }).collect();
		let loose_block_list = [VERTEX_STAGE, FRAGMENT_STAGE].map(|stage| reflection.loose_blocks[stage].map(|block| LooseBlock { bytes: vec![0; block.byte_count as usize], uploaded: None }));
		let attribute_list = resolve_attributes(reflection, attribute_location_list);
		Program { sampler_list, sampler_first_list, block_list, loose_block_list, attribute_list, shader }
	}

	//==============================================================================
	/// 유니폼 블록 하나를 묶는 번호에 잇기. (없는 이름이면 하는 일이 없다)
	///
	/// # 돌려줌
	/// 이었으면 true.
	//==============================================================================
	pub(crate) fn set_uniform_block(&mut self, block_name: &str, block_binding: u32) -> bool {
		let block_index = self.shader.reflection.blocks.iter().position(|block| block.name == block_name);
		if let Some(block_index) = block_index {
			self.block_list[block_index].block_binding = block_binding;
		}
		block_index.is_some()
	}

	//==============================================================================
	/// 정점 속성의 자리.
	//==============================================================================
	pub(crate) fn find_attribute(&self, name: &str) -> Option<u32> {
		let baked_location = self.shader.reflection.find_attribute(name)?;
		self.attribute_list.iter().find(|attribute| attribute.baked_location == baked_location).map(|attribute| attribute.location)
	}

	//==============================================================================
	/// 유니폼의 자리 번호. (맨 위 비트가 샘플러, 그 아래 15 비트가 목록의 번호, 아래 16 비트가 배열의 원소)
	//==============================================================================
	pub(crate) fn find_uniform(&self, name: &str) -> Option<u32> {
		let (kind_bit, index, element) = match self.shader.reflection.find_uniform(name)? {
			ShaderUniformLocation::Value { index, element } => (0, index, element),
			ShaderUniformLocation::Sampler { index, element } => (SAMPLER_LOCATION_BIT, index, element),
		};
		Some(kind_bit | index << LOCATION_ELEMENT_BIT_COUNT | element)
	}

	//==============================================================================
	/// 유니폼 쓰기.
	///
	/// # 인자
	/// - `location`: find_uniform 이 준 번호.
	/// - `value`: 값.
	///
	/// # 돌려줌
	/// 샘플러의 유닛이 바뀌었으면 true.
	//==============================================================================
	pub(crate) fn write_uniform(&mut self, location: u32, value: UniformValue) -> bool {
		let element = location & ((1 << LOCATION_ELEMENT_BIT_COUNT) - 1);
		let index = (location & !SAMPLER_LOCATION_BIT) >> LOCATION_ELEMENT_BIT_COUNT;
		if location & SAMPLER_LOCATION_BIT != 0 {
			return self.write_sampler_unit(index as usize, element as usize, value);
		}
		let Some(uniform) = self.shader.reflection.uniforms.get(index as usize) else {
			return false;
		};
		// 타입이 딱 맞는 것은 바로 옮긴다. (그리기마다 쓰는 색과 행렬과 그 배열이 모두 여기다)
		let value_type = uniform.value_type;
		let is_vector = |component: ShaderComponent, count: u8| value_type == ShaderValueType { component, column_count: 1, row_count: count };
		let is_matrix = |length: u8| value_type == ShaderValueType { component: ShaderComponent::Float, column_count: length, row_count: length };
		let word_bytes = match value {
			UniformValue::Float(count, values) if is_vector(ShaderComponent::Float, count) => Some(read_word_bytes(values)),
			UniformValue::Int(count, values) if is_vector(ShaderComponent::Int, count) => Some(read_word_bytes(values)),
			UniformValue::Uint(count, values) if is_vector(ShaderComponent::Uint, count) => Some(read_word_bytes(values)),
			UniformValue::Matrix3(values) if is_matrix(3) => Some(read_word_bytes(values)),
			UniformValue::Matrix4(values) if is_matrix(4) => Some(read_word_bytes(values)),
			_ => None,
		};
		if let Some(word_bytes) = word_bytes {
			let element_byte_count = usize::from(value_type.column_count) * usize::from(value_type.row_count) * 4;
			let element_list = word_bytes.chunks_exact(element_byte_count).take(uniform.count.saturating_sub(element) as usize);
			for (place, block) in uniform.places.iter().zip(&mut self.loose_block_list) {
				if let (Some(place), Some(block)) = (place, block) {
					for (offset, element_bytes) in element_list.clone().enumerate() {
						block.store(place, element as usize + offset, element_bytes, usize::from(value_type.row_count) * 4);
					}
				}
			}
			return false;
		}
		let [vertex_block, fragment_block] = &mut self.loose_block_list;
		let block_bytes = [vertex_block, fragment_block].map(|block| block.as_mut().map_or(&mut [][..], |block| {
			block.uploaded = None;
			&mut block.bytes[..]
		}));
		self.shader.reflection.write_uniform(block_bytes, ShaderUniformLocation::Value { index, element }, value);
		false
	}

	//==============================================================================
	/// 샘플러가 읽을 유닛 쓰기.
	//==============================================================================
	fn write_sampler_unit(&mut self, sampler_index: usize, element: usize, value: UniformValue) -> bool {
		let (UniformValue::Int(1, unit_list), Some(sampler), Some(first)) = (value, self.shader.reflection.samplers.get(sampler_index), self.sampler_first_list.get(sampler_index)) else {
			return false;
		};
		let mut is_changed = false;
		for (binding, unit) in self.sampler_list[*first as usize..(*first + sampler.count) as usize].iter_mut().skip(element).zip(unit_list) {
			is_changed |= binding.unit != *unit as u32;
			binding.unit = *unit as u32;
		}
		is_changed
	}
}

//==============================================================================
/// 32 비트 낱말들의 바이트.
//==============================================================================
#[inline]
fn read_word_bytes<T: Copy>(values: &[T]) -> &[u8] {
	const { assert!(std::mem::size_of::<T>() == 4) };
	// SAFETY: 부르는 쪽은 f32 와 i32 뿐이라 빈틈이 없고, 바이트는 맞춤을 가리지 않는다.
	unsafe { std::slice::from_raw_parts(values.as_ptr().cast::<u8>(), std::mem::size_of_val(values)) }
}
