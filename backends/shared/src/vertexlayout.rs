//==============================================================================
//! 정점 묶음의 꼴과 셰이더 속성의 짝.
//! - 셰이더의 속성마다 정점 묶음에서 읽을 자리가 있다. 글에 적힌 자리, 프로그램을 지을 때 준 자리의 차례로 정하고, 둘 다 없으면 구운 자리다. (resolve_attributes)
//! - 그 자리로 묶음의 속성을 찾아 짝을 맞춘다. (match_attributes) 묶음에 없는 속성은 고정 값의 버퍼에서 읽는다. 그 버퍼는 묶음의 칸 다음 번호에 걸고, 값은 구운 자리의 차례로 놓는다. (프로그램이 고른 자리가 파이프라인의 꼴에 들지 않게)
//! - 꾸러미에 적힌 파이프라인은 속성의 자리가 구운 자리다. (list_baked_attributes) 그래서 그릴 때 고른 것과 같은 짝이 나온다.
//==============================================================================
use std::collections::HashMap;
use vanilla::graphicsdevice::shaderpack::{ShaderAttribute, ShaderComponent, ShaderReflection};
use vanilla::graphicsdevice::{BufferHandle, IndexFormat, VertexAttribute, VertexBufferLayout, VertexInputDescriptor};

/// 고정 정점 속성의 수. (속성 자리마다 실수 넷)
pub const CONSTANT_ATTRIBUTE_COUNT: usize = 32;
/// 고정 정점 속성 하나의 바이트. (고정 값의 버퍼에서 구운 자리마다의 간격)
pub const CONSTANT_ATTRIBUTE_BYTE_COUNT: u32 = 16;

/// 정점 묶음의 꼴. (같은 꼴이면 번호 하나를 나눠 쓴다)
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct VertexLayout {
	/// 속성.
	pub attribute_list: Vec<VertexAttribute>,
	/// 칸마다의 걸음.
	pub buffer_layout_list: Vec<VertexBufferLayout>,
}

/// 정점 묶음 하나의 기억.
pub struct VertexInputRecord {
	/// 꼴 번호. (1 부터)
	pub layout_number: u32,
	/// 칸마다의 버퍼와 시작 자리.
	pub buffer_list: Vec<(BufferHandle, usize)>,
	/// 색인.
	pub index: Option<(BufferHandle, IndexFormat)>,
}

//==============================================================================
/// 묶음의 서술자가 맞는지. (칸과 버퍼의 수, 속성의 칸, 겹친 자리)
///
/// # 인자
/// - `descriptor`: 서술자.
///
/// # 돌려줌
/// 틀렸으면 까닭.
//==============================================================================
pub fn check_vertex_input_descriptor(descriptor: &VertexInputDescriptor) -> Result<(), String> {
	if descriptor.layouts.len() != descriptor.buffers.len() {
		return Err(format!("GraphicsDevice::create_vertex_input: 칸은 {} 개인데 버퍼는 {} 개입니다.", descriptor.layouts.len(), descriptor.buffers.len()));
	}
	for (attribute_index, attribute) in descriptor.attributes.iter().enumerate() {
		if attribute.buffer_slot as usize >= descriptor.layouts.len() {
			return Err(format!("GraphicsDevice::create_vertex_input: 속성 자리 {} 의 칸 {} 이 없습니다. (칸 {} 개)", attribute.location, attribute.buffer_slot, descriptor.layouts.len()));
		}
		if descriptor.attributes[..attribute_index].iter().any(|previous_attribute| previous_attribute.location == attribute.location) {
			return Err(format!("GraphicsDevice::create_vertex_input: 속성 자리 {} 이 두 번 나옵니다.", attribute.location));
		}
	}
	Ok(())
}

/// 꼴의 목록. (번호는 1 부터)
#[derive(Default)]
pub struct VertexLayoutTable {
	layout_list: Vec<VertexLayout>,
	number_table: HashMap<VertexLayout, u32>,
}

impl VertexLayoutTable {
	//==============================================================================
	/// 꼴의 번호. (처음 보는 꼴이면 더한다, 속성은 자리의 차례로 놓아 준 차례와 상관없이 같은 번호다)
	///
	/// # 인자
	/// - `layout`: 꼴.
	///
	/// # 돌려줌
	/// 번호.
	//==============================================================================
	pub fn find_number(&mut self, mut layout: VertexLayout) -> u32 {
		layout.attribute_list.sort_by_key(|attribute| attribute.location);
		if let Some(number) = self.number_table.get(&layout) {
			return *number;
		}
		self.layout_list.push(layout.clone());
		let number = self.layout_list.len() as u32;
		self.number_table.insert(layout, number);
		number
	}

	//==============================================================================
	/// 번호의 꼴.
	///
	/// # 돌려줌
	/// 꼴. 모르는 번호면 None.
	//==============================================================================
	pub fn get(&self, number: u32) -> Option<&VertexLayout> {
		self.layout_list.get((number as usize).wrapping_sub(1))
	}

	//==============================================================================
	/// 새 묶음의 기억. (서술자는 check_vertex_input_descriptor 로 먼저 본다)
	///
	/// # 인자
	/// - `descriptor`: 서술자.
	//==============================================================================
	pub fn create_record(&mut self, descriptor: &VertexInputDescriptor) -> VertexInputRecord {
		let layout_number = self.find_number(VertexLayout { attribute_list: descriptor.attributes.to_vec(), buffer_layout_list: descriptor.layouts.to_vec() });
		VertexInputRecord { layout_number, buffer_list: descriptor.buffers.to_vec(), index: descriptor.index }
	}

	//==============================================================================
	/// 지은 묶음에 칸과 속성 더하기. (같은 자리의 속성은 새것이 이긴다)
	///
	/// # 인자
	/// - `record`: 묶음의 기억.
	/// - `descriptor`: 더할 것. (칸 번호는 이 서술자 안의 번호다)
	//==============================================================================
	pub fn extend_record(&mut self, record: &mut VertexInputRecord, descriptor: &VertexInputDescriptor) {
		let mut layout = self.get(record.layout_number).cloned().unwrap_or_default();
		let buffer_slot_count = layout.buffer_layout_list.len() as u32;
		layout.attribute_list.retain(|attribute| descriptor.attributes.iter().all(|added_attribute| added_attribute.location != attribute.location));
		layout.attribute_list.extend(descriptor.attributes.iter().map(|attribute| VertexAttribute { buffer_slot: buffer_slot_count + attribute.buffer_slot, ..*attribute }));
		layout.buffer_layout_list.extend_from_slice(descriptor.layouts);
		record.layout_number = self.find_number(layout);
		record.buffer_list.extend_from_slice(descriptor.buffers);
	}
}

/// 셰이더의 속성 하나. (행렬은 열마다 하나)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttributeBinding {
	/// 정점 묶음에서 읽을 자리. (프로그램을 지을 때 고른 자리)
	pub location: u32,
	/// 구운 셰이더의 자리.
	pub baked_location: u32,
	/// 행렬의 첫 열의 구운 자리와 열의 번호. (행렬이 아니면 None, HLSL 의 의미의 이름이 쓴다)
	pub matrix_place: Option<(u32, u32)>,
	/// 되비추기 자료의 속성 번호.
	pub attribute_index: usize,
	/// 성분의 타입.
	pub component: ShaderComponent,
}

//==============================================================================
/// 속성의 열들.
//==============================================================================
fn list_columns(attribute: &ShaderAttribute, attribute_index: usize, location: u32) -> impl Iterator<Item = AttributeBinding> {
	let (baked_location, column_count, component) = (attribute.location, u32::from(attribute.value_type.column_count), attribute.value_type.component);
	(0..column_count).map(move |column| AttributeBinding { location: location + column, baked_location: baked_location + column, matrix_place: (column_count > 1).then_some((baked_location, column)), attribute_index, component })
}

//==============================================================================
/// 속성마다 묶음에서 읽을 자리 정하기. (글에 적힌 자리, 지을 때 준 자리, 나머지는 구운 자리이고 그 자리를 남이 쓰면 빈 자리)
///
/// # 인자
/// - `reflection`: 되비추기 자료.
/// - `attribute_location_list`: 지을 때 준 자리. (ProgramDescriptor::attribute_locations)
///
/// # 돌려줌
/// 속성의 열마다 하나.
//==============================================================================
pub fn resolve_attributes(reflection: &ShaderReflection, attribute_location_list: &[(String, u32)]) -> Vec<AttributeBinding> {
	let mut binding_list = Vec::new();
	let mut used_mask = 0u64;
	let mut pending_list = Vec::new();
	for (attribute_index, attribute) in reflection.attributes.iter().enumerate() {
		let chosen_location = attribute.source_location.or_else(|| attribute_location_list.iter().find(|(name, _)| *name == attribute.name).map(|(_, location)| *location));
		match chosen_location {
			Some(location) => {
				for binding in list_columns(attribute, attribute_index, location) {
					used_mask |= 1u64 << binding.location.min(63);
					binding_list.push(binding);
				}
			}
			None => {
				pending_list.push((attribute_index, attribute));
			}
		}
	}
	for (attribute_index, attribute) in pending_list {
		let column_mask = (1u64 << attribute.value_type.column_count) - 1;
		let location = std::iter::once(attribute.location).chain(0..32).find(|location| used_mask & column_mask << location == 0).unwrap_or(attribute.location);
		used_mask |= column_mask << location;
		binding_list.extend(list_columns(attribute, attribute_index, location));
	}
	binding_list
}

//==============================================================================
/// 구운 자리를 그대로 쓰는 속성들. (꾸러미에 적힌 파이프라인의 속성은 구운 자리다)
///
/// # 인자
/// - `reflection`: 되비추기 자료.
///
/// # 돌려줌
/// 속성의 열마다 하나.
//==============================================================================
pub fn list_baked_attributes(reflection: &ShaderReflection) -> Vec<AttributeBinding> {
	reflection.attributes.iter().enumerate().flat_map(|(attribute_index, attribute)| list_columns(attribute, attribute_index, attribute.location)).collect()
}

/// 셰이더의 속성과 정점 묶음을 맞댄 것.
#[derive(Clone, Debug, PartialEq)]
pub struct AttributeMatch {
	/// 셰이더의 속성마다 묶음에서 읽을 속성. (묶음에 없으면 None 이고, 고정 값의 버퍼에서 읽는다)
	pub attribute_list: Vec<(AttributeBinding, Option<VertexAttribute>)>,
	/// 묶음의 칸마다의 걸음. (빈틈없이 이어진 칸은 그 칸을 처음 읽는 속성의 바이트다, 아무도 읽지 않는 칸은 0 일 수 있다)
	pub stride_list: Vec<u32>,
	/// 고정 값의 버퍼를 읽는지.
	pub has_constant_attribute: bool,
}

//==============================================================================
/// 셰이더의 속성과 정점 묶음의 꼴을 맞대기.
///
/// # 인자
/// - `binding_list`: 셰이더의 속성. (resolve_attributes 나 list_baked_attributes 가 준 것)
/// - `source_list`: 묶음의 속성. (자리는 binding_list 의 location 과 같은 것이다)
/// - `buffer_layout_list`: 묶음의 칸마다의 걸음.
//==============================================================================
pub fn match_attributes(binding_list: &[AttributeBinding], source_list: &[VertexAttribute], buffer_layout_list: &[VertexBufferLayout]) -> AttributeMatch {
	let mut stride_list: Vec<u32> = buffer_layout_list.iter().map(|buffer_layout| buffer_layout.stride).collect();
	let attribute_list: Vec<_> = binding_list.iter().map(|binding| (*binding, source_list.iter().find(|attribute| attribute.location == binding.location).copied())).collect();
	for attribute in attribute_list.iter().filter_map(|(_, attribute)| *attribute) {
		// 걸음 0 은 GL 에서 빈틈없이 이어진 속성이다.
		let stride = &mut stride_list[attribute.buffer_slot as usize];
		if *stride == 0 {
			*stride = attribute.format.read_byte_count();
		}
	}
	let has_constant_attribute = attribute_list.iter().any(|(_, attribute)| attribute.is_none());
	AttributeMatch { attribute_list, stride_list, has_constant_attribute }
}
