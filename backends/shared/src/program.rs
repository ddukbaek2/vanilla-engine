//==============================================================================
//! 프로그램. (유니폼의 그림자 블록, 이름 물음)
//! - 셰이더를 찾고 짓는 것은 builder.rs 다. 맡기기(is_deferred)는 찾기부터 짓기까지 모두 일꾼이 한다. 그래서 개발 때 그 자리에서 굽는 시간도 그리는 스레드를 막지 않는다.
//! - 느슨한 유니폼은 단계마다의 블록 바이트에 적어 두고, 바뀐 블록만 그리기 앞에 한 번 쓰고 버리는 버퍼로 올린다. 같은 값을 다시 쓴 것은 바뀐 것이 아니다.
//==============================================================================
use crate::builder::{BuiltShader, ShaderBackend};
use crate::vertexlayout::{resolve_attributes, AttributeBinding};
use crate::worker::{log_build, BuildResult, BuildSlot};
use std::sync::Arc;
use std::time::Instant;
use vanilla::graphicsdevice::shaderpack::{ShaderComponent, ShaderReflection, ShaderUniformLocation, ShaderUniformPlace, ShaderValueType, FRAGMENT_STAGE, VERTEX_STAGE};
use vanilla::graphicsdevice::{PipelineDescriptor, ProgramDescriptor, TextureShape, UniformValue};

/// 유니폼 자리의 번호에서 샘플러를 가르는 비트.
const SAMPLER_LOCATION_BIT: u32 = 1 << 31;
/// 유니폼 자리의 번호에서 배열의 원소가 차지하는 비트 수.
const LOCATION_ELEMENT_BIT_COUNT: u32 = 16;

/// 프로그램의 샘플러 하나. (배열은 원소마다 하나)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SamplerBinding {
	/// 텍스처의 꼴.
	pub shape: TextureShape,
	/// 읽은 값의 성분.
	pub component: ShaderComponent,
	/// 깊이를 견주어 읽는지.
	pub is_compare: bool,
	/// 정점과 조각의 자리.
	pub slots: [Option<u32>; 2],
	/// 읽을 텍스처 유닛. (GL 처럼 처음 값은 0)
	pub unit: u32,
}

/// 묶은 것이 없는 샘플러에 거는 텍스처의 열쇠. (꼴의 번호, 값의 타입, 깊이 견주기)
pub type EmptyTextureKey = (u8, ShaderComponent, bool);

impl SamplerBinding {
	//==============================================================================
	/// 묶은 것이 없을 때 걸 텍스처의 열쇠. (열쇠가 같으면 한 텍셀짜리 텍스처 하나를 나눠 쓴다)
	//==============================================================================
	#[inline]
	pub fn read_empty_texture_key(&self) -> EmptyTextureKey {
		let shape_index = match self.shape {
			TextureShape::Flat => 0,
			TextureShape::Cube => 1,
			TextureShape::Array(_) => 2,
			TextureShape::Volume(_) => 3,
		};
		(shape_index, self.component, self.is_compare)
	}
}

/// 이름 있는 유니폼 블록 하나.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockBinding {
	/// 바이트.
	pub byte_count: u32,
	/// 정점과 조각의 자리.
	pub bindings: [Option<u32>; 2],
	/// 읽을 묶는 번호. (GL 처럼 처음 값은 0)
	pub block_binding: u32,
}

/// 느슨한 유니폼을 모은 블록 하나. (S 는 올린 자리의 타입)
pub struct LooseBlock<S> {
	/// 유니폼 블록의 자리.
	pub binding: u32,
	bytes: Vec<u8>,
	/// 마지막으로 올린 자리와 그 차례. (값이 바뀌면 None)
	uploaded: Option<(S, u64)>,
}

impl<S> LooseBlock<S> {
	//==============================================================================
	/// 0 으로 채운 블록.
	///
	/// # 인자
	/// - `binding`: 유니폼 블록의 자리.
	/// - `byte_count`: 바이트.
	//==============================================================================
	pub fn new(binding: u32, byte_count: usize) -> LooseBlock<S> {
		LooseBlock { binding, bytes: vec![0; byte_count], uploaded: None }
	}

	//==============================================================================
	/// 블록의 내용.
	//==============================================================================
	#[inline]
	pub fn get_bytes(&self) -> &[u8] {
		&self.bytes
	}

	//==============================================================================
	/// 이 차례의 명령이 읽을 자리. (값이 그대로고 이 차례에 올린 것이 있으면 그것이고, 아니면 올린다)
	///
	/// # 인자
	/// - `serial`: 지금 모으는 명령의 차례. (한 번 쓰고 버리는 버퍼는 차례가 바뀌면 다시 쓰일 수 있다)
	/// - `upload`: 바이트를 올리는 함수.
	//==============================================================================
	#[inline]
	pub fn find_slice(&mut self, serial: u64, upload: impl FnOnce(&[u8]) -> S) -> &S {
		if self.uploaded.as_ref().is_none_or(|(_, upload_serial)| *upload_serial != serial) {
			self.uploaded = Some((upload(&self.bytes), serial));
		}
		&self.uploaded.as_ref().expect("위에서 올렸다").0
	}

	//==============================================================================
	/// 지난 차례에 올린 자리 놓기. (차례가 다르면 어차피 다시 올리므로 쥐고 있을 까닭이 없다)
	///
	/// # 인자
	/// - `serial`: 지금 모으는 명령의 차례.
	//==============================================================================
	fn release_upload(&mut self, serial: u64) {
		if self.uploaded.as_ref().is_some_and(|(_, upload_serial)| *upload_serial != serial) {
			self.uploaded = None;
		}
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
	pub fn store(&mut self, place: &ShaderUniformPlace, element: usize, element_bytes: &[u8], column_byte_count: usize) {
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

/// 다 지은 프로그램.
pub struct Program<B: ShaderBackend> {
	/// 지은 셰이더.
	pub shader: BuiltShader<B>,
	/// 샘플러. (배열은 원소마다)
	pub sampler_list: Vec<SamplerBinding>,
	/// 샘플러의 번호마다 sampler_list 의 첫 칸.
	sampler_first_list: Vec<u32>,
	/// 이름 있는 유니폼 블록. (되비추기 자료의 차례)
	pub block_list: Vec<BlockBinding>,
	/// 정점과 조각의 느슨한 유니폼 블록.
	pub loose_block_list: [Option<LooseBlock<B::UniformSlice>>; 2],
	/// 정점 속성.
	pub attribute_list: Vec<AttributeBinding>,
}

/// 프로그램의 상태.
enum ProgramState<B: ShaderBackend> {
	/// 맡긴 채다.
	Building(Arc<BuildSlot<BuiltShader<B>, B>>),
	/// 다 지었다.
	Ready(Box<Program<B>>),
}

/// 프로그램 하나의 기억.
pub struct ProgramRecord<B: ShaderBackend> {
	/// 이름.
	pub label: String,
	state: ProgramState<B>,
	/// 지을 때 준 속성의 자리.
	attribute_location_list: Vec<(String, u32)>,
	/// 지을 때 준 유니폼 블록.
	uniform_block_list: Vec<(String, u32)>,
	/// 다 지은 뒤 미리 지을 파이프라인.
	pub waiting_pipeline_list: Vec<PipelineDescriptor>,
}

impl<B: ShaderBackend> ProgramRecord<B> {
	//==============================================================================
	/// 짓기 시작한 프로그램의 기억. (ShaderBuilder::open_program 이 짓는다)
	//==============================================================================
	pub(crate) fn new(descriptor: &ProgramDescriptor, slot: Arc<BuildSlot<BuiltShader<B>, B>>) -> ProgramRecord<B> {
		let copy_list = |list: &[(&str, u32)]| list.iter().map(|(name, number)| (String::from(*name), *number)).collect();
		ProgramRecord { label: String::from(descriptor.label), state: ProgramState::Building(slot), attribute_location_list: copy_list(descriptor.attribute_locations), uniform_block_list: copy_list(descriptor.uniform_blocks), waiting_pipeline_list: Vec::new() }
	}

	//==============================================================================
	/// 맡긴 짓기 끝내기. (끝날 때까지 기다린다, 이미 끝냈으면 하는 일이 없다)
	///
	/// # 돌려줌
	/// 짓지 못했으면 까닭.
	//==============================================================================
	pub fn finish(&mut self) -> BuildResult<()> {
		let ProgramState::Building(slot) = &self.state else {
			return Ok(());
		};
		let start_instant = Instant::now();
		let is_waited = !slot.is_finished();
		let shader = slot.wait()?;
		if is_waited {
			log_build::<B>("맡긴 셰이더", &self.label, start_instant);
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
	pub fn is_built(&self) -> bool {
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
	pub fn find_ready(&self) -> Option<&Program<B>> {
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
	pub fn find_ready_mut(&mut self) -> Option<&mut Program<B>> {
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

impl<B: ShaderBackend> Program<B> {
	//==============================================================================
	/// 지은 셰이더로 프로그램의 표 세우기.
	//==============================================================================
	fn new(shader: BuiltShader<B>, attribute_location_list: &[(String, u32)]) -> Program<B> {
		let reflection = &shader.reflection;
		let mut sampler_list = Vec::new();
		let mut sampler_first_list = Vec::new();
		for sampler in &reflection.samplers {
			sampler_first_list.push(sampler_list.len() as u32);
			sampler_list.extend((0..sampler.count).map(|element| SamplerBinding { shape: sampler.shape, component: sampler.component, is_compare: sampler.is_compare, slots: sampler.slots.map(|slot| slot.map(|slot| slot + element)), unit: 0 }));
		}
		let block_list = reflection.blocks.iter().map(|block| BlockBinding { byte_count: block.byte_count, bindings: block.bindings, block_binding: 0 }).collect();
		let loose_block_list = [VERTEX_STAGE, FRAGMENT_STAGE].map(|stage| reflection.loose_blocks[stage].map(|block| LooseBlock::new(block.binding, block.byte_count as usize)));
		let attribute_list = resolve_attributes(reflection, attribute_location_list);
		Program { sampler_list, sampler_first_list, block_list, loose_block_list, attribute_list, shader }
	}

	//==============================================================================
	/// 되비추기 자료.
	//==============================================================================
	#[inline]
	pub fn get_reflection(&self) -> &ShaderReflection {
		&self.shader.reflection
	}

	//==============================================================================
	/// 지난 차례에 올린 유니폼의 자리 놓기.
	/// - 쉬는 프로그램이 마지막에 올린 자리를 쥐고 있으면 백엔드가 그 덩어리를 다시 쓰지 못한다. 자리가 덩어리를 붙드는 백엔드는 프레임을 닫을 때 다 지은 프로그램마다 한 번 부른다.
	///
	/// # 인자
	/// - `serial`: 지금 모으는 명령의 차례. (프레임의 명령을 낸 뒤의 것)
	//==============================================================================
	pub fn release_uploads(&mut self, serial: u64) {
		for block in self.loose_block_list.iter_mut().flatten() {
			block.release_upload(serial);
		}
	}

	//==============================================================================
	/// 유니폼 블록 하나를 묶는 번호에 잇기. (없는 이름이면 하는 일이 없다)
	///
	/// # 인자
	/// - `block_name`: 블록의 이름.
	/// - `block_binding`: 묶는 번호.
	///
	/// # 돌려줌
	/// 이었으면 true.
	//==============================================================================
	pub fn set_uniform_block(&mut self, block_name: &str, block_binding: u32) -> bool {
		let block_index = self.shader.reflection.blocks.iter().position(|block| block.name == block_name);
		if let Some(block_index) = block_index {
			self.block_list[block_index].block_binding = block_binding;
		}
		block_index.is_some()
	}

	//==============================================================================
	/// 정점 속성의 자리.
	///
	/// # 인자
	/// - `name`: 이름.
	///
	/// # 돌려줌
	/// 정점 묶음에서 읽을 자리. 셰이더가 쓰지 않으면 None.
	//==============================================================================
	pub fn find_attribute(&self, name: &str) -> Option<u32> {
		let baked_location = self.shader.reflection.find_attribute(name)?;
		self.attribute_list.iter().find(|attribute| attribute.baked_location == baked_location).map(|attribute| attribute.location)
	}

	//==============================================================================
	/// 유니폼의 자리 번호. (맨 위 비트가 샘플러, 그 아래 15 비트가 목록의 번호, 아래 16 비트가 배열의 원소)
	///
	/// # 인자
	/// - `name`: 이름. (GL 의 이름 꼴)
	///
	/// # 돌려줌
	/// 번호. 셰이더가 쓰지 않으면 None.
	//==============================================================================
	pub fn find_uniform(&self, name: &str) -> Option<u32> {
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
	/// 샘플러의 유닛이 바뀌었으면 true. (텍스처를 다시 건다)
	//==============================================================================
	pub fn write_uniform(&mut self, location: u32, value: UniformValue) -> bool {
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
