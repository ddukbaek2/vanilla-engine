//==============================================================================
//! 프로그램. (구운 셰이더를 찾아 짓기, 유니폼의 그림자 블록, 이름 물음)
//! - 두 글의 해시로 꾸러미(ShaderPackLibrary)에서 MSL 과 되비추기 자료를 찾아 라이브러리를 짓는다. 같은 MSL 은 한 번만 짓고 함수를 나눠 쓴다.
//! - 맡기기(is_deferred)는 찾기부터 짓기까지 모두 일꾼이 한다. 그래서 개발 때 그 자리에서 굽는 시간도 그리는 스레드를 막지 않는다.
//! - 느슨한 유니폼은 단계마다의 블록 바이트에 적어 두고, 바뀐 블록만 그리기 앞에 고리 버퍼로 올린다.
//==============================================================================
use crate::memory::{BufferSlice, MetalDeviceObject};
use crate::screenshader::add_screen_axis;
use crate::worker::BuildSlot;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSString;
use objc2_metal::{MTLCompileOptions, MTLDataType, MTLDevice, MTLFunction, MTLFunctionConstantValues, MTLLanguageVersion, MTLLibrary};
use std::collections::HashMap;
use std::ptr::NonNull;
use std::sync::{Arc, Mutex, PoisonError};
use vanilla::graphicsdevice::shaderpack::ShaderPackLibrary;
use vanilla::graphicsdevice::shaderpack::{read_sha256, ShaderComponent, ShaderReflection, ShaderTarget, ShaderUniformLocation, SourceHash, FRAGMENT_STAGE, VERTEX_STAGE};
use vanilla::graphicsdevice::{PipelineDescriptor, ProgramDescriptor, TextureShape, UniformValue};

/// Metal 의 셰이더 함수.
pub(crate) type MetalFunction = Retained<ProtocolObject<dyn MTLFunction>>;

/// 유니폼 자리의 번호에서 샘플러를 가르는 비트.
const SAMPLER_LOCATION_BIT: u32 = 1 << 31;
/// 유니폼 자리의 번호에서 배열의 원소가 차지하는 비트 수.
const LOCATION_ELEMENT_BIT_COUNT: u32 = 16;

/// 다 지은 셰이더. (뒤 스레드에서 넘어온다)
#[derive(Clone)]
pub(crate) struct BuiltShader {
	pub(crate) reflection: Arc<ShaderReflection>,
	pub(crate) vertex_function: MetalFunction,
	pub(crate) fragment: FragmentShader,
}

/// 지은 조각 셰이더.
#[derive(Clone)]
pub(crate) struct FragmentShader {
	/// 렌더 판에 그릴 때의 함수.
	pub(crate) function: MetalFunction,
	/// 화면에 그릴 때의 함수. (y 의 방향을 읽는 셰이더만 따로 있다, screenshader.rs)
	pub(crate) screen_function: Option<MetalFunction>,
	/// 화면의 함수가 화면의 높이를 읽는지.
	pub(crate) reads_screen_height: bool,
}

/// 짓기의 결과.
pub(crate) type BuildResult = Result<BuiltShader, String>;

/// 셰이더를 찾고 짓는 것. (여러 스레드가 나눠 쓴다)
pub(crate) struct ShaderBuilder {
	device: MetalDeviceObject,
	library: ShaderPackLibrary,
	/// MSL 의 해시마다의 함수.
	vertex_table: Mutex<HashMap<SourceHash, MetalFunction>>,
	fragment_table: Mutex<HashMap<SourceHash, FragmentShader>>,
}

impl ShaderBuilder {
	//==============================================================================
	/// 생성.
	//==============================================================================
	pub(crate) fn new(device: MetalDeviceObject, library: ShaderPackLibrary) -> Arc<ShaderBuilder> {
		Arc::new(ShaderBuilder { device, library, vertex_table: Mutex::new(HashMap::new()), fragment_table: Mutex::new(HashMap::new()) })
	}

	//==============================================================================
	/// 두 글로 짓기. (끝날 때까지 기다린다)
	///
	/// # 인자
	/// - `label`: 프로그램의 이름.
	/// - `vertex_source`: 정점 셰이더의 글. (GLSL ES 3.00)
	/// - `fragment_source`: 조각 셰이더의 글.
	///
	/// # 돌려줌
	/// 지은 셰이더. 꾸러미에 없거나 MSL 을 짓지 못하면 까닭.
	//==============================================================================
	pub(crate) fn build(&self, label: &str, vertex_source: &str, fragment_source: &str) -> BuildResult {
		let pair = self.library.find(label, vertex_source, fragment_source)?;
		let code = pair.code_list.iter().find(|code| code.target == ShaderTarget::Msl).ok_or_else(|| format!("프로그램 '{}' 의 꾸러미에 MSL 이 없습니다.", label))?;
		Ok(BuiltShader {
			vertex_function: self.build_vertex(label, &code.vertex)?,
			fragment: self.build_fragment(label, &code.fragment)?,
			reflection: Arc::new(pair.reflection),
		})
	}

	//==============================================================================
	/// 정점 셰이더 짓기. (같은 글이면 앞서 지은 것)
	//==============================================================================
	fn build_vertex(&self, label: &str, code: &[u8]) -> Result<MetalFunction, String> {
		let hash = read_sha256(code);
		if let Some(function) = self.vertex_table.lock().unwrap_or_else(PoisonError::into_inner).get(&hash) {
			return Ok(function.clone());
		}
		let function = self.build_stage(label, "정점", read_source(label, "정점", code)?, true, None)?;
		self.vertex_table.lock().unwrap_or_else(PoisonError::into_inner).insert(hash, function.clone());
		Ok(function)
	}

	//==============================================================================
	/// 조각 셰이더 짓기. (같은 글이면 앞서 지은 것, y 의 방향을 읽으면 화면의 함수까지)
	//==============================================================================
	fn build_fragment(&self, label: &str, code: &[u8]) -> Result<FragmentShader, String> {
		let hash = read_sha256(code);
		if let Some(fragment) = self.fragment_table.lock().unwrap_or_else(PoisonError::into_inner).get(&hash) {
			return Ok(fragment.clone());
		}
		let source = read_source(label, "조각", code)?;
		let mut screen_function = None;
		let (function, reads_screen_height) = match add_screen_axis(source) {
			Some(screen_source) => {
				let function = self.build_stage(label, "조각", &screen_source.text, false, Some(&mut screen_function))?;
				(function, screen_source.reads_height)
			}
			None => {
				(self.build_stage(label, "조각", source, false, None)?, false)
			}
		};
		let fragment = FragmentShader { function, screen_function, reads_screen_height };
		self.fragment_table.lock().unwrap_or_else(PoisonError::into_inner).insert(hash, fragment.clone());
		Ok(fragment)
	}

	//==============================================================================
	/// 글을 짓고 함수 꺼내기.
	///
	/// # 인자
	/// - `label`: 프로그램의 이름.
	/// - `stage_name`: 단계의 이름. (오류 글에 쓴다)
	/// - `source`: MSL.
	/// - `is_math_strict`: 셈의 차례를 지키는지.
	/// - `screen_function`: 화면의 축을 더한 글이면 화면의 함수가 담길 곳.
	//==============================================================================
	fn build_stage(&self, label: &str, stage_name: &str, source: &str, is_math_strict: bool, screen_function: Option<&mut Option<MetalFunction>>) -> Result<MetalFunction, String> {
		let library = build_library(&self.device, source, is_math_strict).map_err(|error| format!("셰이더 컴파일 실패: '{}' 의 {} 셰이더 (MSL)\n{}", label, stage_name, error))?;
		let entry_name = NSString::from_str(ShaderTarget::Msl.get_entry_name());
		let write_missing = || format!("셰이더 컴파일 실패: '{}' 의 {} 셰이더에 함수 {} 이 없습니다.", label, stage_name, ShaderTarget::Msl.get_entry_name());
		let Some(screen_function) = screen_function else {
			let function = library.newFunctionWithName(&entry_name).ok_or_else(write_missing)?;
			function.setLabel(Some(&NSString::from_str(&format!("{} {}", label, stage_name))));
			return Ok(function);
		};
		let specialize = |mut is_screen: bool, place_name: &str| {
			let values = MTLFunctionConstantValues::new();
			// SAFETY: 0 번 상수는 bool 하나다. (screenshader.rs)
			unsafe {
				values.setConstantValue_type_atIndex(NonNull::from(&mut is_screen).cast(), MTLDataType::Bool, 0);
			}
			let function = library.newFunctionWithName_constantValues_error(&entry_name, &values).map_err(|error| format!("{} {}", write_missing(), error.localizedDescription()))?;
			function.setLabel(Some(&NSString::from_str(&format!("{} {}{}", label, stage_name, place_name))));
			Ok::<MetalFunction, String>(function)
		};
		*screen_function = Some(specialize(true, " (화면)")?);
		specialize(false, "")
	}
}

//==============================================================================
/// 구운 바이트를 글로.
//==============================================================================
fn read_source<'a>(label: &str, stage_name: &str, code: &'a [u8]) -> Result<&'a str, String> {
	std::str::from_utf8(code).map_err(|_| format!("프로그램 '{}' 의 {} 셰이더가 글이 아닙니다.", label, stage_name))
}

//==============================================================================
/// MSL 글로 라이브러리 짓기. (MSL 2.3, invariant 로 적은 자리는 셰이더가 달라도 같은 값이 나오게)
/// - 정점 셰이더는 셈의 차례를 지키며 짓는다. 빠른 셈은 곱하기와 더하기를 합쳐 자리의 끝자리가 달라지고, 화소의 가운데에 걸린 모서리가 GL 과 다른 화소를 덮는다. (맥의 GL 도 정점은 차례를 지키고 조각은 빠르게 짓는다. 2D 장면 172 장에서 1 을 넘게 다른 화소가 한 개에서 0 이 됐다)
///
/// # 인자
/// - `device`: 장치.
/// - `source`: 글.
/// - `is_math_strict`: 셈의 차례를 지키는지. (setMathMode 는 새 운영체제에만 있어 어디에나 있는 옛 이름으로 정한다)
//==============================================================================
pub(crate) fn build_library(device: &ProtocolObject<dyn MTLDevice>, source: &str, is_math_strict: bool) -> Result<Retained<ProtocolObject<dyn MTLLibrary>>, String> {
	let options = MTLCompileOptions::new();
	options.setLanguageVersion(MTLLanguageVersion::Version2_3);
	options.setPreserveInvariance(source.contains("invariant"));
	#[allow(deprecated)]
	options.setFastMathEnabled(!is_math_strict);
	device.newLibraryWithSource_options_error(&NSString::from_str(source), Some(&options)).map_err(|error| error.localizedDescription().to_string())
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

/// 이름 있는 유니폼 블록 하나.
#[derive(Clone, Copy)]
pub(crate) struct BlockBinding {
	pub(crate) byte_count: u32,
	/// 정점과 조각의 자리.
	pub(crate) bindings: [Option<u32>; 2],
	/// 읽을 묶는 번호. (GL 처럼 처음 값은 0)
	pub(crate) block_binding: u32,
}

/// 느슨한 유니폼을 모은 블록 하나.
pub(crate) struct LooseBlock {
	pub(crate) binding: u32,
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
}

/// 정점 속성 하나.
#[derive(Clone, Copy)]
pub(crate) struct AttributeBinding {
	/// 정점 묶음에서 읽을 자리. (프로그램을 지을 때 고른 자리)
	pub(crate) location: u32,
	/// 구운 셰이더의 자리.
	pub(crate) baked_location: u32,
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
	Building(Arc<BuildSlot<BuildResult>>),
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
	pub(crate) fn new(descriptor: &ProgramDescriptor, slot: Arc<BuildSlot<BuildResult>>) -> ProgramRecord {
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
		let mut program = Program::new(slot.wait()?, &self.attribute_location_list);
		for (block_name, block_binding) in &self.uniform_block_list {
			program.set_uniform_block(block_name, *block_binding);
		}
		self.state = ProgramState::Ready(Box::new(program));
		Ok(())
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
/// 속성마다 읽을 자리 정하기. (글에 적힌 자리, 지을 때 준 자리, 나머지는 구운 자리이고 그 자리를 남이 쓰면 빈 자리)
//==============================================================================
fn resolve_attributes(reflection: &ShaderReflection, attribute_location_list: &[(String, u32)]) -> Vec<AttributeBinding> {
	let mut binding_list = Vec::new();
	let mut used_mask = 0u64;
	let mut pending_list = Vec::new();
	for attribute in &reflection.attributes {
		let chosen_location = attribute.source_location.or_else(|| attribute_location_list.iter().find(|(name, _)| *name == attribute.name).map(|(_, location)| *location));
		let column_count = u32::from(attribute.value_type.column_count);
		match chosen_location {
			Some(location) => {
				for column in 0..column_count {
					used_mask |= 1u64 << (location + column).min(63);
					binding_list.push(AttributeBinding { location: location + column, baked_location: attribute.location + column, component: attribute.value_type.component });
				}
			}
			None => {
				pending_list.push(attribute);
			}
		}
	}
	for attribute in pending_list {
		let column_count = u32::from(attribute.value_type.column_count);
		let column_mask = (1u64 << column_count) - 1;
		let location = std::iter::once(attribute.location).chain(0..32).find(|location| used_mask & column_mask << location == 0).unwrap_or(attribute.location);
		used_mask |= column_mask << location;
		binding_list.extend((0..column_count).map(|column| AttributeBinding { location: location + column, baked_location: attribute.location + column, component: attribute.value_type.component }));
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
		let block_list = reflection.blocks.iter().map(|block| BlockBinding { byte_count: block.byte_count, bindings: block.bindings, block_binding: 0 }).collect();
		let loose_block_list = [VERTEX_STAGE, FRAGMENT_STAGE].map(|stage| reflection.loose_blocks[stage].map(|block| LooseBlock { binding: block.binding, bytes: vec![0; block.byte_count as usize], uploaded: None }));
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
		// 배열이 아니고 타입이 딱 맞는 것은 바로 옮긴다. (그리기마다 쓰는 색과 행렬이 모두 여기다)
		let value_type = uniform.value_type;
		let plain_bytes = match value {
			UniformValue::Float(count, values) if !uniform.is_array && value_type.component == ShaderComponent::Float && value_type.column_count == 1 && value_type.row_count == count && values.len() == usize::from(count) => Some(read_word_bytes(values)),
			UniformValue::Int(count, values) if !uniform.is_array && value_type.component == ShaderComponent::Int && value_type.column_count == 1 && value_type.row_count == count && values.len() == usize::from(count) => Some(read_word_bytes(values)),
			UniformValue::Uint(count, values) if !uniform.is_array && value_type.component == ShaderComponent::Uint && value_type.column_count == 1 && value_type.row_count == count && values.len() == usize::from(count) => Some(read_word_bytes(values)),
			UniformValue::Matrix4(values) if !uniform.is_array && value_type.component == ShaderComponent::Float && value_type.column_count == 4 && value_type.row_count == 4 && values.len() == 16 => Some(read_word_bytes(values)),
			_ => None,
		};
		if let Some(plain_bytes) = plain_bytes {
			for (place, block) in uniform.places.iter().zip(&mut self.loose_block_list) {
				if let (Some(place), Some(block)) = (place, block) {
					let target = &mut block.bytes[place.byte_offset as usize..place.byte_offset as usize + plain_bytes.len()];
					if target != plain_bytes {
						target.copy_from_slice(plain_bytes);
						block.uploaded = None;
					}
				}
			}
			return false;
		}
		let reflection = self.shader.reflection.clone();
		let [vertex_block, fragment_block] = &mut self.loose_block_list;
		let block_bytes = [vertex_block, fragment_block].map(|block| block.as_mut().map_or(&mut [][..], |block| {
			block.uploaded = None;
			&mut block.bytes[..]
		}));
		reflection.write_uniform(block_bytes, ShaderUniformLocation::Value { index, element }, value);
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
