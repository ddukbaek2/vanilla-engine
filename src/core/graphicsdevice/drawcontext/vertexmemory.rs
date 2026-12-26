//==============================================================================
//! 앞단의 버퍼와 정점 묶음. (끼운 장치에서만 쓴다)
//! - GL 의 버퍼와 버텍스 어레이의 뜻을 지키며 장치의 버퍼와 정점 묶음으로 옮긴다. 앞단 함수(create_device_buffer 같은 것)로 지은 것과 GL 식(create_buffer, buffer_data_*, vertex_attrib_pointer_*)으로 지은 것을 한 표에 두어, 둘을 섞어 묶어도 된다.
//! - GL 식으로 지은 것은 앞단이 이름을 준다. (FIRST_FRONT_NAME 부터, 장치의 번호는 그 아래다) GL 은 이름을 먼저 주고 종류와 크기를 뒤에 알기 때문이다. 장치의 버퍼는 처음 내용을 넣을 때, 장치의 묶음은 처음 그릴 때 짓는다.
//! - 정점 묶음은 버퍼를 이름으로 기억한다. 버퍼의 크기가 바뀌어 장치의 버퍼를 새로 지으면, 그 이름을 쥔 묶음은 다음에 그릴 때 새것을 건다. 장치가 지운 번호를 다시 줄 수 있어 번호가 아니라 저장소마다의 일련번호로 견준다.
//! - 색인의 폭은 GL 에서 그리기가 정한다. 그래서 묶음 하나가 폭마다 장치의 묶음을 하나씩 갖는다. (VertexInputDescriptor 는 폭을 묶음에 담는다)
//! - 지운 버퍼는 지금 묶인 정점 묶음에서만 풀린다. 다른 묶음이 쥐고 있으면 이름만 죽고, 쥔 묶음이 모두 지워지거나 다른 버퍼를 걸 때 장치의 것을 지운다. 그래서 장치가 그리는 묶음은 늘 살아 있는 버퍼만 쥔다.
//! - 켠 속성에 내용이 있는 버퍼가 없거나, 색인으로 그리는데 색인 버퍼가 없으면 그리지 않는다. (GL 은 INVALID_OPERATION 을 내고 그리지 않는다)
//==============================================================================
use super::{DrawContext, InstalledDevice, CHANGED_UNIFORM_BLOCK, CHANGED_VERTEX_INPUT};
use crate::core::graphicsdevice::gldevice::HandleTable;
use crate::core::graphicsdevice::types::*;
use crate::core::graphicsdevice::GraphicsDevice;

/// 앞단이 주는 이름의 처음 번호. (장치의 번호는 이 아래다)
#[cfg(not(target_arch = "wasm32"))]
const FIRST_FRONT_NAME: u32 = 0x8000_0000;

//==============================================================================
/// 앞단의 이름 하나 짓기. (웹에는 끼운 장치가 없어 부르지 않는다)
///
/// # 인자
/// - `name_count`: 지금까지 준 이름의 수. (하나 늘린다)
//==============================================================================
#[cfg(not(target_arch = "wasm32"))]
fn create_front_name<T: DeviceHandle>(name_count: &mut u32) -> Result<T, String> {
	let index = FIRST_FRONT_NAME.checked_add(*name_count).and_then(std::num::NonZeroU32::new).ok_or("앞단이 줄 이름이 다했습니다.")?;
	*name_count += 1;
	Ok(T::from_index(index))
}

/// 앞단의 이름 하나 짓기. (웹에는 끼운 장치가 없어 부르지 않는다)
#[cfg(target_arch = "wasm32")]
fn create_front_name<T>(_name_count: &mut u32) -> Result<T, String> {
	unreachable!("웹에는 끼운 장치가 없다")
}

//==============================================================================
/// 장치가 준 번호가 앞단의 이름과 겹치지 않는지 보기. (겹치면 백엔드의 잘못이라 멈춘다)
//==============================================================================
#[cfg(not(target_arch = "wasm32"))]
fn check_device_name<T: DeviceHandle>(handle: T) {
	assert!(handle.read_index().get() < FIRST_FRONT_NAME, "그래픽 장치의 자원 번호는 0x{:X} 아래라야 합니다. (받은 번호 0x{:X})", FIRST_FRONT_NAME, handle.read_index());
}

/// 장치가 준 번호 보기. (웹에는 끼운 장치가 없다)
#[cfg(target_arch = "wasm32")]
fn check_device_name<T>(_handle: T) {
}

//==============================================================================
/// 버퍼에 넣을 내용. (GL 의 glBufferData)
//==============================================================================
#[derive(Clone, Copy)]
pub(crate) enum BufferContent<'a> {
	/// 바이트.
	Bytes(&'a [u8]),
	/// 크기만. (바이트 수, 내용은 정해지지 않는다)
	Size(usize),
}

//==============================================================================
/// 버퍼 하나.
//==============================================================================
struct BufferRecord {
	/// 종류. (GL 식으로 지은 것은 처음 내용을 넣은 대상이고, 아직 없으면 None)
	kind: Option<BufferKind>,
	/// 장치의 버퍼. (앞단 함수로 지은 것은 이름과 같고, GL 식으로 지은 것은 내용이 없으면 None)
	device_buffer: Option<BufferHandle>,
	/// 크기. (바이트)
	byte_count: usize,
	/// 장치의 버퍼를 새로 지을 때마다 받는 일련번호.
	storage_serial: u32,
	/// 이 버퍼를 쥔 정점 묶음의 자리 수. (속성과 색인)
	reference_count: u32,
	/// 지웠는지. (쥔 묶음이 있어 장치의 것이 남아 있다)
	is_deleted: bool,
	/// 묶은 적이 있는지. (GL 의 이름은 처음 묶을 때 버퍼가 된다)
	is_bound_once: bool,
}

//==============================================================================
/// 정점 묶음의 속성 자리 하나.
//==============================================================================
#[derive(Clone, Copy, PartialEq)]
struct AttributeRecord {
	is_enabled: bool,
	/// 읽을 버퍼의 이름.
	buffer: Option<BufferHandle>,
	format: VertexFormat,
	/// 걸음. (바이트, 0 으로 받은 것은 꽉 붙은 걸음으로 바꾼 것)
	stride: u32,
	/// 버퍼 안의 시작 자리. (바이트)
	byte_offset: usize,
	is_per_instance: bool,
}

impl AttributeRecord {
	/// 고른 적이 없는 자리.
	const EMPTY: AttributeRecord = AttributeRecord { is_enabled: false, buffer: None, format: VertexFormat::Float4, stride: 16, byte_offset: 0, is_per_instance: false };
}

//==============================================================================
/// 장치의 묶음의 칸 하나가 읽는 것.
//==============================================================================
#[derive(Clone, Copy)]
struct SlotBinding {
	/// 버퍼의 이름.
	buffer: BufferHandle,
	/// 건 저장소의 일련번호.
	storage_serial: u32,
	byte_offset: usize,
}

//==============================================================================
/// 정점 묶음의 모습. (속성은 자리 차례)
//==============================================================================
#[derive(Default)]
struct VertexInputShape {
	attribute_list: Vec<VertexAttribute>,
	layout_list: Vec<VertexBufferLayout>,
	slot_list: Vec<SlotBinding>,
}

//==============================================================================
/// 지은 장치의 묶음 하나.
//==============================================================================
struct BuiltVertexInput {
	vertex_input: VertexInputHandle,
	shape: VertexInputShape,
	/// 색인의 폭과 건 저장소의 일련번호. (색인 없이 지었으면 None)
	index: Option<(IndexFormat, u32)>,
	/// 맞춘 때의 묶음의 고친 수.
	edit_count: u32,
	/// 맞춘 때의 저장소를 바꾼 수.
	storage_change_count: u32,
}

//==============================================================================
/// 정점 묶음 하나.
//==============================================================================
#[derive(Default)]
struct VertexArrayRecord {
	attribute_list: Vec<AttributeRecord>,
	/// 색인 버퍼의 이름.
	index_buffer: Option<BufferHandle>,
	/// 속성이나 색인을 고친 수.
	edit_count: u32,
	/// 지은 장치의 묶음. (색인의 폭마다 하나, 처음 그릴 때 짓는다)
	built_list: Vec<BuiltVertexInput>,
	/// 이름이 장치의 묶음인지. (앞단 함수로 지은 것, 묶음을 지울 때까지 그 번호를 놓지 않는다)
	is_device_name: bool,
}

//==============================================================================
/// 그릴 때 고른 장치의 묶음.
//==============================================================================
#[derive(Clone, Copy)]
pub(super) struct ResolvedVertexInput {
	pub(super) vertex_input: VertexInputHandle,
	index_format: Option<IndexFormat>,
	/// 장치의 묶음을 고치거나 새로 지었는지. (이미 넘긴 것이어도 다시 넘긴다)
	is_changed: bool,
}

//==============================================================================
/// 버퍼와 정점 묶음의 기억.
//==============================================================================
#[derive(Default)]
pub(super) struct VertexMemory {
	buffer_table: HandleTable<BufferHandle, BufferRecord>,
	vertex_array_table: HandleTable<VertexInputHandle, VertexArrayRecord>,
	/// 정점 묶음을 묶지 않은 동안의 색인 버퍼. (그리지는 못하고, 내용을 올리는 데만 쓰인다)
	unbound_index_buffer: Option<BufferHandle>,
	/// 앞단이 준 이름의 수.
	name_count: u32,
	/// 지금까지 준 저장소의 일련번호.
	storage_serial: u32,
	/// 이름의 저장소를 바꾼 수. (정점 묶음이 다시 맞춰 볼지 가른다)
	storage_change_count: u32,
}

//==============================================================================
/// 켠 속성을 칸으로 모으기. (같은 버퍼를 같은 걸음으로 읽고 한 걸음 안에 드는 것이 한 칸이다)
///
/// # 인자
/// - `attribute_list`: 속성 자리마다의 속성.
///
/// # 돌려줌
/// 모습. (저장소의 일련번호는 0 이다) 켠 속성에 버퍼가 없으면 None.
//==============================================================================
fn group_attributes(attribute_list: &[AttributeRecord]) -> Option<VertexInputShape> {
	let mut shape = VertexInputShape::default();
	// 칸마다 읽는 구간의 끝.
	let mut end_list: Vec<usize> = Vec::new();
	let mut slot_index_list: Vec<usize> = Vec::new();
	let enabled_list: Vec<(u32, &AttributeRecord)> = attribute_list.iter().enumerate().filter(|(_, attribute)| attribute.is_enabled).map(|(location, attribute)| (location as u32, attribute)).collect();
	for (_, attribute) in &enabled_list {
		let buffer = attribute.buffer?;
		let layout = VertexBufferLayout { stride: attribute.stride, is_per_instance: attribute.is_per_instance };
		let attribute_end = attribute.byte_offset + attribute.format.read_byte_count() as usize;
		let slot_index = (0..shape.slot_list.len()).find(|index| {
			let slot = &shape.slot_list[*index];
			slot.buffer == buffer && shape.layout_list[*index] == layout && end_list[*index].max(attribute_end) - slot.byte_offset.min(attribute.byte_offset) <= attribute.stride as usize
		});
		let slot_index = slot_index.unwrap_or_else(|| {
			shape.layout_list.push(layout);
			shape.slot_list.push(SlotBinding { buffer, storage_serial: 0, byte_offset: attribute.byte_offset });
			end_list.push(attribute_end);
			end_list.len() - 1
		});
		shape.slot_list[slot_index].byte_offset = shape.slot_list[slot_index].byte_offset.min(attribute.byte_offset);
		end_list[slot_index] = end_list[slot_index].max(attribute_end);
		slot_index_list.push(slot_index);
	}
	shape.attribute_list = enabled_list.iter().zip(slot_index_list).map(|((location, attribute), slot_index)| VertexAttribute { location: *location, buffer_slot: slot_index as u32, format: attribute.format, offset: (attribute.byte_offset - shape.slot_list[slot_index].byte_offset) as u32 }).collect();
	Some(shape)
}

impl VertexMemory {
	//==============================================================================
	/// 버퍼와 정점 묶음을 모두 잊기. (새 장치를 끼웠을 때, 이름과 일련번호는 이어 세어 옛 이름이 다시 나오지 않는다)
	//==============================================================================
	#[cfg(not(target_arch = "wasm32"))]
	pub(super) fn reset(&mut self) {
		*self = VertexMemory { name_count: self.name_count, storage_serial: self.storage_serial, storage_change_count: self.storage_change_count, ..VertexMemory::default() };
	}

	//==============================================================================
	/// 살아 있는 버퍼. (지웠거나 모르는 이름이면 None)
	//==============================================================================
	fn find_live_buffer(&self, buffer: BufferHandle) -> Option<&BufferRecord> {
		self.buffer_table.get(&buffer).filter(|record| !record.is_deleted)
	}

	//==============================================================================
	/// 살아 있는 버퍼를 고쳐 쓰려고 찾기.
	//==============================================================================
	fn find_live_buffer_mut(&mut self, buffer: BufferHandle) -> Option<&mut BufferRecord> {
		self.buffer_table.get_mut(&buffer).filter(|record| !record.is_deleted)
	}

	//==============================================================================
	/// 이름의 장치 버퍼와 저장소의 일련번호. (내용이 없으면 None, 지웠어도 묶음이 쥐고 있으면 답한다)
	//==============================================================================
	fn find_storage(&self, buffer: BufferHandle) -> Option<(BufferHandle, u32)> {
		let record = self.buffer_table.get(&buffer)?;
		record.device_buffer.filter(|_| record.byte_count > 0).map(|device_buffer| (device_buffer, record.storage_serial))
	}

	//==============================================================================
	/// 버퍼를 쥐기.
	//==============================================================================
	fn hold_buffer(&mut self, buffer: Option<BufferHandle>) {
		if let Some(record) = buffer.and_then(|buffer| self.buffer_table.get_mut(&buffer)) {
			record.reference_count += 1;
		}
	}

	//==============================================================================
	/// 쥔 버퍼 놓기. (지운 버퍼의 마지막 자리였으면 장치의 것도 지운다)
	//==============================================================================
	fn release_buffer(&mut self, device: &dyn GraphicsDevice, buffer: Option<BufferHandle>) {
		let Some((buffer, record)) = buffer.and_then(|buffer| self.buffer_table.get_mut(&buffer).map(|record| (buffer, record))) else {
			return;
		};
		record.reference_count = record.reference_count.saturating_sub(1);
		if record.is_deleted && record.reference_count == 0 {
			if let Some(device_buffer) = record.device_buffer {
				device.delete_buffer(device_buffer);
			}
			self.buffer_table.remove(&buffer);
		}
	}

	//==============================================================================
	/// 버퍼의 내용을 통째로 바꾸기. (GL 의 glBufferData)
	/// - 같은 크기면 나머지를 버리는 쓰기다. 크기만 다시 청한 것은 내용이 정해지지 않으니 하는 일이 없다.
	/// - 크기가 달라지면 장치의 버퍼를 새로 짓는다. 앞단 함수로 지은 버퍼는 이름이 장치의 것이라 그 자리에서 크기를 바꾼다. (write_buffer 의 나머지를 버리는 쓰기는 크기가 달라도 된다)
	///
	/// # 돌려줌
	/// 이름의 저장소가 바뀌었으면 true. 짓지 못하면 까닭.
	//==============================================================================
	fn define_buffer(&mut self, device: &dyn GraphicsDevice, buffer: BufferHandle, kind: BufferKind, update: BufferUpdate, content: BufferContent) -> Result<bool, String> {
		let next_storage_serial = self.storage_serial + 1;
		let Some(record) = self.find_live_buffer_mut(buffer) else {
			return Ok(false);
		};
		let (byte_count, bytes) = match content {
			BufferContent::Bytes(bytes) => (bytes.len(), Some(bytes)),
			BufferContent::Size(byte_count) => (byte_count, None),
		};
		let previous_device_buffer = record.device_buffer;
		if let Some(device_buffer) = previous_device_buffer.filter(|device_buffer| *device_buffer == buffer || (record.byte_count == byte_count && byte_count > 0)) {
			match bytes {
				Some(bytes) => {
					device.write_buffer(device_buffer, 0, bytes, true);
				}
				None if byte_count != record.byte_count => {
					device.write_buffer(device_buffer, 0, &vec![0; byte_count], true);
				}
				None => {
				}
			}
			let is_emptiness_changed = (record.byte_count == 0) != (byte_count == 0);
			record.byte_count = byte_count;
			if is_emptiness_changed {
				self.storage_change_count += 1;
			}
			return Ok(is_emptiness_changed);
		}
		let device_buffer = if byte_count > 0 { Some(device.create_buffer(&BufferDescriptor { label: "GlBuffer", kind, update, byte_count, initial_bytes: bytes })?) } else { None };
		record.kind = Some(kind);
		record.device_buffer = device_buffer;
		record.byte_count = byte_count;
		record.storage_serial = next_storage_serial;
		self.storage_serial = next_storage_serial;
		self.storage_change_count += 1;
		if let Some(previous_device_buffer) = previous_device_buffer {
			device.delete_buffer(previous_device_buffer);
		}
		if let Some(device_buffer) = device_buffer {
			check_device_name(device_buffer);
		}
		Ok(true)
	}

	//==============================================================================
	/// 정점 묶음의 속성 자리 하나 고치기. (버퍼가 바뀌면 쥔 것도 옮긴다)
	///
	/// # 돌려줌
	/// 바뀌었으면 true.
	//==============================================================================
	fn edit_attribute(&mut self, device: &dyn GraphicsDevice, vertex_array: VertexInputHandle, location: u32, edit: impl FnOnce(&mut AttributeRecord)) -> bool {
		let Some(record) = self.vertex_array_table.get_mut(&vertex_array) else {
			return false;
		};
		if record.attribute_list.len() <= location as usize {
			record.attribute_list.resize(location as usize + 1, AttributeRecord::EMPTY);
		}
		let previous_attribute = record.attribute_list[location as usize];
		let mut attribute = previous_attribute;
		edit(&mut attribute);
		if attribute == previous_attribute {
			return false;
		}
		record.attribute_list[location as usize] = attribute;
		record.edit_count += 1;
		if attribute.buffer != previous_attribute.buffer {
			self.hold_buffer(attribute.buffer);
			self.release_buffer(device, previous_attribute.buffer);
		}
		true
	}

	//==============================================================================
	/// 색인 버퍼 바꾸기. (정점 묶음이 None 이면 묶지 않은 동안의 것)
	///
	/// # 돌려줌
	/// 정점 묶음이 바뀌었으면 true.
	//==============================================================================
	fn edit_index_buffer(&mut self, device: &dyn GraphicsDevice, vertex_array: Option<VertexInputHandle>, index_buffer: Option<BufferHandle>) -> bool {
		let Some(vertex_array) = vertex_array else {
			let previous_buffer = std::mem::replace(&mut self.unbound_index_buffer, index_buffer);
			self.hold_buffer(index_buffer);
			self.release_buffer(device, previous_buffer);
			return false;
		};
		let Some(record) = self.vertex_array_table.get_mut(&vertex_array) else {
			return false;
		};
		let previous_buffer = std::mem::replace(&mut record.index_buffer, index_buffer);
		if previous_buffer == index_buffer {
			return false;
		}
		record.edit_count += 1;
		self.hold_buffer(index_buffer);
		self.release_buffer(device, previous_buffer);
		true
	}

	//==============================================================================
	/// 서술자의 속성을 정점 묶음에 적기. (이미 있는 속성 자리는 새것으로 바꾼다)
	//==============================================================================
	fn write_attributes(&mut self, device: &dyn GraphicsDevice, vertex_array: VertexInputHandle, descriptor: &VertexInputDescriptor) {
		for attribute in descriptor.attributes {
			let (Some(layout), Some((buffer, byte_offset))) = (descriptor.layouts.get(attribute.buffer_slot as usize), descriptor.buffers.get(attribute.buffer_slot as usize)) else {
				continue;
			};
			self.edit_attribute(device, vertex_array, attribute.location, |record| {
				*record = AttributeRecord { is_enabled: true, buffer: Some(*buffer), format: attribute.format, stride: layout.stride, byte_offset: byte_offset + attribute.offset as usize, is_per_instance: layout.is_per_instance };
			});
		}
	}

	//==============================================================================
	/// 서술자의 버퍼 이름을 장치의 것으로 바꾸기. (앞단이 모르는 손잡이는 받은 그대로)
	///
	/// # 돌려줌
	/// 칸마다의 버퍼와 시작 자리, 칸마다 건 것. 내용이 없는 GL 식 버퍼가 있으면 None.
	//==============================================================================
	#[allow(clippy::type_complexity)]
	fn translate_buffers(&self, buffers: &[(BufferHandle, usize)]) -> Option<(Vec<(BufferHandle, usize)>, Vec<SlotBinding>)> {
		let mut device_buffer_list = Vec::with_capacity(buffers.len());
		let mut slot_list = Vec::with_capacity(buffers.len());
		for (buffer, byte_offset) in buffers {
			let (device_buffer, storage_serial) = match self.buffer_table.get(buffer) {
				Some(record) => (record.device_buffer?, record.storage_serial),
				None => (*buffer, 0),
			};
			device_buffer_list.push((device_buffer, *byte_offset));
			slot_list.push(SlotBinding { buffer: *buffer, storage_serial, byte_offset: *byte_offset });
		}
		Some((device_buffer_list, slot_list))
	}

	//==============================================================================
	/// 장치의 묶음의 속성과 걸음 읽기. (파이프라인을 적을 때만 부른다, 묶음 모두를 훑는다)
	///
	/// # 인자
	/// - `vertex_input`: 장치의 묶음.
	/// - `callback`: 속성과 칸마다의 걸음을 받을 것. (모르는 묶음이면 부르지 않는다)
	//==============================================================================
	#[cfg(not(target_arch = "wasm32"))]
	pub(super) fn read_shape(&self, vertex_input: VertexInputHandle, callback: impl FnOnce(&[VertexAttribute], &[VertexBufferLayout])) {
		if let Some(built) = self.vertex_array_table.values().flat_map(|record| &record.built_list).find(|built| built.vertex_input == vertex_input) {
			callback(&built.shape.attribute_list, &built.shape.layout_list);
		}
	}

	//==============================================================================
	/// 앞단 함수의 정점 묶음 짓기. (장치의 묶음을 바로 짓고 그 번호를 이름으로 한다, 내용이 없는 GL 식 버퍼가 섞였으면 그릴 때 짓는다)
	//==============================================================================
	fn create_vertex_input(&mut self, device: &dyn GraphicsDevice, descriptor: &VertexInputDescriptor) -> Result<VertexInputHandle, String> {
		let index = match descriptor.index {
			Some((index_buffer, index_format)) => self.translate_buffers(&[(index_buffer, 0)]).map(|(buffer_list, slot_list)| Some(((buffer_list[0].0, index_format), slot_list[0].storage_serial))),
			None => Some(None),
		};
		let (Some((device_buffer_list, slot_list)), Some(index)) = (self.translate_buffers(descriptor.buffers), index) else {
			let vertex_array = self.create_vertex_array()?;
			self.write_attributes(device, vertex_array, descriptor);
			self.edit_index_buffer(device, Some(vertex_array), descriptor.index.map(|(index_buffer, _)| index_buffer));
			return Ok(vertex_array);
		};
		let vertex_input = device.create_vertex_input(&VertexInputDescriptor { buffers: &device_buffer_list, index: index.map(|(index, _)| index), ..*descriptor })?;
		check_device_name(vertex_input);
		self.vertex_array_table.insert(vertex_input, VertexArrayRecord { is_device_name: true, ..VertexArrayRecord::default() });
		self.write_attributes(device, vertex_input, descriptor);
		self.edit_index_buffer(device, Some(vertex_input), descriptor.index.map(|(index_buffer, _)| index_buffer));
		let mut shape = VertexInputShape { attribute_list: descriptor.attributes.to_vec(), layout_list: descriptor.layouts.to_vec(), slot_list };
		shape.attribute_list.sort_unstable_by_key(|attribute| attribute.location);
		if let Some(record) = self.vertex_array_table.get_mut(&vertex_input) {
			record.built_list.push(BuiltVertexInput { vertex_input, shape, index: index.map(|((_, index_format), storage_serial)| (index_format, storage_serial)), edit_count: record.edit_count, storage_change_count: self.storage_change_count });
		}
		Ok(vertex_input)
	}

	//==============================================================================
	/// GL 식의 정점 묶음 이름 짓기. (장치의 묶음은 그릴 때 짓는다)
	//==============================================================================
	fn create_vertex_array(&mut self) -> Result<VertexInputHandle, String> {
		let vertex_array = create_front_name(&mut self.name_count)?;
		self.vertex_array_table.insert(vertex_array, VertexArrayRecord::default());
		Ok(vertex_array)
	}

	//==============================================================================
	/// 정점 묶음에 칸과 속성 더하기. (첫 장치의 묶음이 맞춰진 채면 그 자리에서 더하고, 아니면 그릴 때 맞춘다)
	//==============================================================================
	fn add_attributes(&mut self, device: &dyn GraphicsDevice, vertex_array: VertexInputHandle, descriptor: &VertexInputDescriptor) {
		let storage_change_count = self.storage_change_count;
		let is_settled = self.vertex_array_table.get(&vertex_array).is_some_and(|record| record.built_list.first().is_some_and(|built| built.edit_count == record.edit_count && built.storage_change_count == storage_change_count));
		self.write_attributes(device, vertex_array, descriptor);
		let Some((device_buffer_list, slot_list)) = self.translate_buffers(descriptor.buffers).filter(|_| is_settled) else {
			return;
		};
		let Some(record) = self.vertex_array_table.get_mut(&vertex_array) else {
			return;
		};
		let edit_count = record.edit_count;
		if let Some(built) = record.built_list.first_mut() {
			device.add_vertex_attributes(built.vertex_input, &VertexInputDescriptor { buffers: &device_buffer_list, index: None, ..*descriptor });
			let slot_count = built.shape.layout_list.len() as u32;
			built.shape.attribute_list.retain(|attribute| descriptor.attributes.iter().all(|added_attribute| added_attribute.location != attribute.location));
			built.shape.attribute_list.extend(descriptor.attributes.iter().map(|attribute| VertexAttribute { buffer_slot: slot_count + attribute.buffer_slot, ..*attribute }));
			built.shape.attribute_list.sort_unstable_by_key(|attribute| attribute.location);
			built.shape.layout_list.extend_from_slice(descriptor.layouts);
			built.shape.slot_list.extend(slot_list);
			built.edit_count = edit_count;
		}
	}

	//==============================================================================
	/// 앞단 함수의 색인 버퍼 바꾸기. (첫 장치의 묶음이 맞춰진 채면 그 자리에서 바꾸고, 아니면 그릴 때 맞춘다)
	//==============================================================================
	fn set_index_buffer(&mut self, device: &dyn GraphicsDevice, vertex_array: VertexInputHandle, index: Option<(BufferHandle, IndexFormat)>) {
		let storage_change_count = self.storage_change_count;
		let is_settled = self.vertex_array_table.get(&vertex_array).is_some_and(|record| record.built_list.first().is_some_and(|built| built.edit_count == record.edit_count && built.storage_change_count == storage_change_count));
		let device_index = match index {
			Some((index_buffer, index_format)) => self.translate_buffers(&[(index_buffer, 0)]).map(|(buffer_list, slot_list)| Some((buffer_list[0].0, index_format, slot_list[0].storage_serial))),
			None => Some(None),
		};
		self.edit_index_buffer(device, Some(vertex_array), index.map(|(index_buffer, _)| index_buffer));
		let (Some(device_index), Some(record)) = (device_index.filter(|_| is_settled), self.vertex_array_table.get_mut(&vertex_array)) else {
			return;
		};
		let edit_count = record.edit_count;
		if let Some(built) = record.built_list.first_mut() {
			device.set_index_buffer(built.vertex_input, device_index.map(|(index_buffer, index_format, _)| (index_buffer, index_format)));
			built.index = device_index.map(|(_, index_format, storage_serial)| (index_format, storage_serial));
			built.edit_count = edit_count;
		}
	}

	//==============================================================================
	/// 정점 묶음 지우기. (쥔 버퍼를 놓고, 지은 장치의 묶음을 모두 지운다)
	//==============================================================================
	fn delete_vertex_array(&mut self, device: &dyn GraphicsDevice, vertex_array: VertexInputHandle) {
		let Some(record) = self.vertex_array_table.remove(&vertex_array) else {
			return;
		};
		if record.is_device_name && record.built_list.iter().all(|built| built.vertex_input != vertex_array) {
			device.delete_vertex_input(vertex_array);
		}
		for built in &record.built_list {
			device.delete_vertex_input(built.vertex_input);
		}
		for buffer in record.attribute_list.iter().map(|attribute| attribute.buffer).chain([record.index_buffer]) {
			self.release_buffer(device, buffer);
		}
	}

	//==============================================================================
	/// 버퍼 지우기. (지금 묶인 정점 묶음에서 풀고, 다른 묶음이 쥐고 있으면 장치의 것은 남긴다)
	//==============================================================================
	fn delete_buffer(&mut self, device: &dyn GraphicsDevice, buffer: BufferHandle, bound_vertex_array: Option<VertexInputHandle>) -> bool {
		if self.find_live_buffer(buffer).is_none() {
			return false;
		}
		let mut is_vertex_array_changed = false;
		match bound_vertex_array {
			Some(vertex_array) => {
				let location_list: Vec<u32> = self.vertex_array_table.get(&vertex_array).map_or_else(Vec::new, |record| (0..record.attribute_list.len()).filter(|location| record.attribute_list[*location].buffer == Some(buffer)).map(|location| location as u32).collect());
				for location in location_list {
					is_vertex_array_changed |= self.edit_attribute(device, vertex_array, location, |attribute| attribute.buffer = None);
				}
				if self.vertex_array_table.get(&vertex_array).is_some_and(|record| record.index_buffer == Some(buffer)) {
					is_vertex_array_changed |= self.edit_index_buffer(device, Some(vertex_array), None);
				}
			}
			None if self.unbound_index_buffer == Some(buffer) => {
				self.edit_index_buffer(device, None, None);
			}
			None => {
			}
		}
		if let Some(record) = self.buffer_table.get_mut(&buffer) {
			// 쥔 자리가 없으면 놓을 때 바로 지워진다.
			record.is_deleted = true;
			record.reference_count += 1;
		}
		self.release_buffer(device, Some(buffer));
		is_vertex_array_changed
	}

	//==============================================================================
	/// 그릴 장치의 묶음 고르기. (묶음을 고쳤거나 버퍼를 새로 지었으면 장치의 묶음을 맞추고, 없으면 짓는다)
	///
	/// # 인자
	/// - `device`: 장치.
	/// - `vertex_array`: 정점 묶음의 이름.
	/// - `index_format`: 색인으로 그리면 그 폭.
	///
	/// # 돌려줌
	/// 고른 것. 켠 속성이나 색인에 내용이 있는 버퍼가 없으면 None. 장치가 짓지 못하면 까닭.
	//==============================================================================
	fn resolve(&mut self, device: &dyn GraphicsDevice, vertex_array: VertexInputHandle, index_format: Option<IndexFormat>) -> Result<Option<ResolvedVertexInput>, String> {
		let storage_change_count = self.storage_change_count;
		let Some(record) = self.vertex_array_table.get(&vertex_array) else {
			return Ok(None);
		};
		if index_format.is_some() && record.index_buffer.is_none() {
			return Ok(None);
		}
		let read_format = |built: &BuiltVertexInput| built.index.map(|(built_format, _)| built_format);
		// 폭이 맞는 것, 없으면 색인 없이 지은 것에 색인을 걸어 쓴다. 색인 없이 그리면 어느 것이나 된다.
		let built_index = match index_format {
			Some(_) => record.built_list.iter().position(|built| read_format(built) == index_format).or_else(|| record.built_list.iter().position(|built| built.index.is_none())),
			None => (!record.built_list.is_empty()).then_some(0),
		};
		let built = built_index.map(|built_index| &record.built_list[built_index]);
		let is_edited = built.is_none_or(|built| built.edit_count != record.edit_count);
		if let Some(built) = built.filter(|built| !is_edited && built.storage_change_count == storage_change_count && (index_format.is_none() || read_format(built) == index_format)) {
			return Ok(Some(ResolvedVertexInput { vertex_input: built.vertex_input, index_format: read_format(built), is_changed: false }));
		}

		// 칸마다의 지금 저장소. (고친 적이 없으면 지은 칸 그대로 저장소만 새로 본다)
		let shape = if is_edited { group_attributes(&record.attribute_list) } else { None };
		let slot_source = match (&shape, built) {
			(Some(shape), _) => &shape.slot_list,
			(None, Some(built)) if !is_edited => &built.shape.slot_list,
			_ => {
				return Ok(None);
			}
		};
		let mut device_buffer_list = Vec::with_capacity(slot_source.len());
		let mut slot_list = Vec::with_capacity(slot_source.len());
		for slot in slot_source {
			let Some((device_buffer, storage_serial)) = self.find_storage(slot.buffer) else {
				return Ok(None);
			};
			device_buffer_list.push((device_buffer, slot.byte_offset));
			slot_list.push(SlotBinding { storage_serial, ..*slot });
		}
		let index_storage = record.index_buffer.and_then(|index_buffer| self.find_storage(index_buffer));
		if index_format.is_some() && index_storage.is_none() {
			return Ok(None);
		}
		let wanted_format = index_format.or_else(|| built.and_then(read_format));
		let index = index_storage.zip(wanted_format).map(|((device_buffer, storage_serial), wanted_format)| (device_buffer, wanted_format, storage_serial));

		let edit_count = record.edit_count;
		let is_shape_kept = built.is_some_and(|built| shape.as_ref().is_none_or(|shape| shape.attribute_list == built.shape.attribute_list && shape.layout_list == built.shape.layout_list));
		let Some(record) = self.vertex_array_table.get_mut(&vertex_array) else {
			return Ok(None);
		};
		let kept_built = built_index.filter(|_| is_shape_kept).map(|built_index| &mut record.built_list[built_index]);
		let Some(built) = kept_built else {
			let shape = shape.map_or_else(VertexInputShape::default, |shape| VertexInputShape { slot_list, ..shape });
			let vertex_input = device.create_vertex_input(&VertexInputDescriptor { attributes: &shape.attribute_list, layouts: &shape.layout_list, buffers: &device_buffer_list, index: index.map(|(device_buffer, wanted_format, _)| (device_buffer, wanted_format)) })?;
			check_device_name(vertex_input);
			let new_built = BuiltVertexInput { vertex_input, shape, index: index.map(|(_, wanted_format, storage_serial)| (wanted_format, storage_serial)), edit_count, storage_change_count };
			match built_index {
				Some(built_index) => {
					let previous_built = std::mem::replace(&mut record.built_list[built_index], new_built);
					if previous_built.vertex_input != vertex_array {
						device.delete_vertex_input(previous_built.vertex_input);
					}
				}
				None => {
					record.built_list.push(new_built);
				}
			}
			return Ok(Some(ResolvedVertexInput { vertex_input, index_format: wanted_format.filter(|_| index.is_some()), is_changed: true }));
		};
		let mut is_changed = false;
		for (slot_index, (slot, built_slot)) in slot_list.iter().zip(&built.shape.slot_list).enumerate() {
			if (slot.storage_serial, slot.byte_offset) != (built_slot.storage_serial, built_slot.byte_offset) {
				let (device_buffer, byte_offset) = device_buffer_list[slot_index];
				device.set_vertex_buffer(built.vertex_input, slot_index as u32, device_buffer, byte_offset);
				is_changed = true;
			}
		}
		let built_index_state = index.map(|(_, wanted_format, storage_serial)| (wanted_format, storage_serial));
		if built.index != built_index_state {
			device.set_index_buffer(built.vertex_input, index.map(|(device_buffer, wanted_format, _)| (device_buffer, wanted_format)));
			is_changed = true;
		}
		built.shape.slot_list = slot_list;
		built.index = built_index_state;
		built.edit_count = edit_count;
		built.storage_change_count = storage_change_count;
		Ok(Some(ResolvedVertexInput { vertex_input: built.vertex_input, index_format: read_format(built), is_changed }))
	}
}

impl DrawContext {
	//==============================================================================
	/// 묶인 정점 묶음이 바뀌었다고 알리기. (다음 그리기 앞에 장치의 묶음을 다시 고른다)
	//==============================================================================
	#[inline]
	pub(crate) fn mark_vertex_input_changed(&self) {
		self.resolved_vertex_input.set(None);
		self.mark_changed(CHANGED_VERTEX_INPUT);
	}

	//==============================================================================
	/// 넘긴 정점 묶음을 모른다로 두기. (장치의 묶음을 고치거나 지웠을 때, 같은 번호라도 다시 넘긴다)
	//==============================================================================
	fn forget_handed_vertex_input(&self) {
		self.pass.borrow_mut().handed.vertex_input = None;
		self.mark_vertex_input_changed();
	}

	//==============================================================================
	/// 묶은 적이 있는 살아 있는 버퍼인지. (GL 의 glIsBuffer)
	//==============================================================================
	pub(crate) fn is_buffer_object(&self, buffer: BufferHandle) -> bool {
		self.vertex.borrow().find_live_buffer(buffer).is_some_and(|record| record.is_bound_once)
	}

	//==============================================================================
	/// 버퍼를 묶었다고 적기.
	///
	/// # 돌려줌
	/// 살아 있는 버퍼면 true. (아니면 GL 처럼 묶지 않는다)
	//==============================================================================
	pub(crate) fn note_buffer_bound(&self, buffer: BufferHandle) -> bool {
		self.vertex.borrow_mut().find_live_buffer_mut(buffer).map(|record| record.is_bound_once = true).is_some()
	}

	//==============================================================================
	/// 버퍼의 크기. (바이트, 지웠거나 모르는 이름이면 0)
	//==============================================================================
	pub(crate) fn read_buffer_byte_count(&self, buffer: BufferHandle) -> usize {
		self.vertex.borrow().find_live_buffer(buffer).map_or(0, |record| record.byte_count)
	}

	//==============================================================================
	/// 유니폼 블록에 넘길 장치의 버퍼. (내용이 없으면 None)
	//==============================================================================
	pub(super) fn find_device_buffer(&self, buffer: BufferHandle) -> Option<BufferHandle> {
		self.vertex.borrow().buffer_table.get(&buffer).and_then(|record| record.device_buffer)
	}

	//==============================================================================
	/// 살아 있는 정점 묶음인지.
	//==============================================================================
	pub(crate) fn has_vertex_array(&self, vertex_array: VertexInputHandle) -> bool {
		self.vertex.borrow().vertex_array_table.contains_key(&vertex_array)
	}

	//==============================================================================
	/// 묶인 정점 묶음의 색인 버퍼. (정점 묶음이 None 이면 묶지 않은 동안의 것)
	//==============================================================================
	pub(crate) fn read_index_buffer(&self, vertex_array: Option<VertexInputHandle>) -> Option<BufferHandle> {
		let vertex = self.vertex.borrow();
		match vertex_array {
			Some(vertex_array) => vertex.vertex_array_table.get(&vertex_array).and_then(|record| record.index_buffer),
			None => vertex.unbound_index_buffer,
		}
	}

	//==============================================================================
	/// 이름의 저장소가 바뀌었다고 알리기. (정점 묶음과, 그 버퍼를 묶은 유니폼 블록을 다시 넘긴다)
	//==============================================================================
	fn note_storage_changed(&self, buffer: BufferHandle) {
		self.mark_vertex_input_changed();
		let mut binding = self.binding.borrow_mut();
		for index in 0..binding.uniform_block_list.len() as u32 {
			if binding.uniform_block_list[index as usize].is_some_and(|block_binding| block_binding.buffer == Some(buffer)) {
				if !binding.changed_block_list.contains(&index) {
					binding.changed_block_list.push(index);
				}
				if let Some(choice) = self.pass.borrow_mut().handed.uniform_block_list.get_mut(index as usize) {
					*choice = None;
				}
				self.mark_changed(CHANGED_UNIFORM_BLOCK);
			}
		}
	}
}

impl InstalledDevice {
	//==============================================================================
	/// 장치로 버퍼 짓기. (앞단 함수, 장치의 번호가 이름이 된다)
	//==============================================================================
	pub(crate) fn create_buffer(&self, descriptor: &BufferDescriptor) -> Result<BufferHandle, String> {
		let buffer = self.get_device().create_buffer(descriptor)?;
		check_device_name(buffer);
		let mut vertex = self.draw_context.vertex.borrow_mut();
		vertex.storage_serial += 1;
		let storage_serial = vertex.storage_serial;
		vertex.buffer_table.insert(buffer, BufferRecord { kind: Some(descriptor.kind), device_buffer: Some(buffer), byte_count: descriptor.byte_count, storage_serial, reference_count: 0, is_deleted: false, is_bound_once: true });
		Ok(buffer)
	}

	//==============================================================================
	/// GL 식의 버퍼 이름 짓기. (장치의 버퍼는 처음 내용을 넣을 때 짓는다)
	//==============================================================================
	pub(crate) fn create_front_buffer(&self) -> Result<BufferHandle, String> {
		let mut vertex = self.get_draw_context().vertex.borrow_mut();
		let buffer = create_front_name(&mut vertex.name_count)?;
		vertex.buffer_table.insert(buffer, BufferRecord { kind: None, device_buffer: None, byte_count: 0, storage_serial: 0, reference_count: 0, is_deleted: false, is_bound_once: false });
		Ok(buffer)
	}

	//==============================================================================
	/// GL 식으로 버퍼의 내용을 통째로 바꾸기. (모르는 이름이면 하는 일이 없다)
	///
	/// # 인자
	/// - `function_name`: 부른 GL 함수의 이름. (짓지 못해 멈출 때 말한다)
	/// - `buffer`: 버퍼의 이름.
	/// - `kind`: 내용을 넣은 대상의 종류.
	/// - `update`: 고치는 잦기.
	/// - `content`: 내용.
	//==============================================================================
	pub(crate) fn define_buffer(&self, function_name: &str, buffer: BufferHandle, kind: BufferKind, update: BufferUpdate, content: BufferContent) {
		let result = self.draw_context.vertex.borrow_mut().define_buffer(self.get_device(), buffer, kind, update, content);
		match result {
			Ok(true) => {
				self.draw_context.note_storage_changed(buffer);
			}
			Ok(false) => {
			}
			Err(error) => {
				panic!("GlContext::{}: 버퍼를 짓지 못했습니다. {}", function_name, error);
			}
		}
	}

	//==============================================================================
	/// 버퍼의 한 자리에 바이트 쓰기. (모르는 이름이면 하는 일이 없다)
	///
	/// # 인자
	/// - `buffer`: 버퍼의 이름.
	/// - `byte_offset`: 쓸 자리.
	/// - `bytes`: 바이트.
	/// - `is_rest_discarded`: 앞의 내용을 버리고 버퍼가 이 바이트만 담는지.
	///
	/// # 돌려줌
	/// 버퍼의 종류. (모르는 이름이거나 내용을 넣은 적이 없으면 None)
	//==============================================================================
	pub(crate) fn write_buffer(&self, buffer: BufferHandle, byte_offset: usize, bytes: &[u8], is_rest_discarded: bool) -> Option<BufferKind> {
		let device = self.get_device();
		let mut vertex = self.draw_context.vertex.borrow_mut();
		let record = vertex.find_live_buffer_mut(buffer)?;
		match record.device_buffer {
			Some(device_buffer) if !is_rest_discarded => {
				device.write_buffer(device_buffer, byte_offset, bytes, false);
				record.kind
			}
			Some(device_buffer) if device_buffer == buffer && byte_offset == 0 => {
				record.byte_count = bytes.len();
				device.write_buffer(device_buffer, 0, bytes, true);
				record.kind
			}
			_ => {
				assert!(!is_rest_discarded || byte_offset == 0, "나머지를 버리는 쓰기는 버퍼의 처음부터 합니다. (받은 자리 {} 바이트)", byte_offset);
				let kind = record.kind.unwrap_or(BufferKind::Vertex);
				drop(vertex);
				if is_rest_discarded {
					self.define_buffer("write_buffer", buffer, kind, BufferUpdate::Sometimes, BufferContent::Bytes(bytes));
				}
				Some(kind)
			}
		}
	}

	//==============================================================================
	/// 버퍼의 모든 내용을 기다려 읽기. (내용이 없으면 빈 목록)
	///
	/// # 돌려줌
	/// 바이트와 버퍼의 종류.
	//==============================================================================
	pub(crate) fn read_buffer(&self, buffer: BufferHandle) -> (Vec<u8>, Option<BufferKind>) {
		let Some((device_buffer, kind, byte_count)) = self.get_draw_context().vertex.borrow().find_live_buffer(buffer).map(|record| (record.device_buffer, record.kind, record.byte_count)) else {
			return (Vec::new(), None);
		};
		self.prepare_command();
		let mut bytes = device_buffer.map_or_else(Vec::new, |device_buffer| self.device.read_buffer(device_buffer));
		// 장치를 잃은 동안은 읽은 것이 없다. 부르는 쪽이 크기를 믿으므로 0 으로 채운다.
		if bytes.is_empty() {
			bytes.resize(byte_count, 0);
		}
		(bytes, kind)
	}

	//==============================================================================
	/// 버퍼 지우기. (묶인 유니폼 블록과 지금 묶인 정점 묶음에서 풀린다)
	///
	/// # 인자
	/// - `buffer`: 버퍼의 이름.
	/// - `bound_vertex_array`: 지금 묶인 정점 묶음.
	//==============================================================================
	pub(crate) fn delete_buffer(&self, buffer: BufferHandle, bound_vertex_array: Option<VertexInputHandle>) {
		self.get_draw_context().forget_uniform_buffer(buffer);
		let is_vertex_array_changed = self.draw_context.vertex.borrow_mut().delete_buffer(self.get_device(), buffer, bound_vertex_array);
		if is_vertex_array_changed {
			self.draw_context.mark_vertex_input_changed();
		}
	}

	//==============================================================================
	/// 앞단 함수의 정점 묶음 짓기.
	//==============================================================================
	pub(crate) fn create_vertex_input(&self, descriptor: &VertexInputDescriptor) -> Result<VertexInputHandle, String> {
		self.get_draw_context().vertex.borrow_mut().create_vertex_input(self.get_device(), descriptor)
	}

	//==============================================================================
	/// GL 식의 정점 묶음 이름 짓기.
	//==============================================================================
	pub(crate) fn create_front_vertex_array(&self) -> Result<VertexInputHandle, String> {
		self.get_draw_context().vertex.borrow_mut().create_vertex_array()
	}

	//==============================================================================
	/// 앞단 함수로 정점 묶음에 칸과 속성 더하기.
	//==============================================================================
	pub(crate) fn add_vertex_attributes(&self, vertex_array: VertexInputHandle, descriptor: &VertexInputDescriptor) {
		self.get_draw_context().vertex.borrow_mut().add_attributes(self.get_device(), vertex_array, descriptor);
		self.draw_context.forget_handed_vertex_input();
	}

	//==============================================================================
	/// 앞단 함수로 정점 묶음의 색인 버퍼 바꾸기.
	//==============================================================================
	pub(crate) fn set_index_buffer(&self, vertex_array: VertexInputHandle, index: Option<(BufferHandle, IndexFormat)>) {
		self.get_draw_context().vertex.borrow_mut().set_index_buffer(self.get_device(), vertex_array, index);
		self.draw_context.forget_handed_vertex_input();
	}

	//==============================================================================
	/// GL 식으로 색인 버퍼 묶기. (정점 묶음이 None 이면 그리는 데는 쓰이지 않는다)
	//==============================================================================
	pub(crate) fn bind_index_buffer(&self, vertex_array: Option<VertexInputHandle>, index_buffer: Option<BufferHandle>) {
		if self.get_draw_context().vertex.borrow_mut().edit_index_buffer(self.get_device(), vertex_array, index_buffer) {
			self.draw_context.mark_vertex_input_changed();
		}
	}

	//==============================================================================
	/// GL 식으로 속성 자리를 켜거나 끄기.
	//==============================================================================
	pub(crate) fn set_attribute_enabled(&self, vertex_array: VertexInputHandle, location: u32, is_enabled: bool) {
		self.edit_attribute(vertex_array, location, |attribute| attribute.is_enabled = is_enabled);
	}

	//==============================================================================
	/// GL 식으로 속성 자리가 읽을 것 고르기.
	///
	/// # 인자
	/// - `vertex_array`: 정점 묶음의 이름.
	/// - `location`: 속성 자리.
	/// - `buffer`: 버퍼의 이름. (ARRAY_BUFFER 에 묶인 것)
	/// - `format`: 꼴.
	/// - `stride`: 걸음. (바이트, 0 이면 꽉 붙은 것)
	/// - `byte_offset`: 버퍼 안의 시작 자리.
	//==============================================================================
	pub(crate) fn set_attribute_source(&self, vertex_array: VertexInputHandle, location: u32, buffer: Option<BufferHandle>, format: VertexFormat, stride: u32, byte_offset: usize) {
		let stride = if stride == 0 { format.read_byte_count() } else { stride };
		self.edit_attribute(vertex_array, location, |attribute| *attribute = AttributeRecord { buffer, format, stride, byte_offset, ..*attribute });
	}

	//==============================================================================
	/// GL 식으로 속성 자리가 인스턴스마다 넘어가는지 고르기.
	//==============================================================================
	pub(crate) fn set_attribute_per_instance(&self, vertex_array: VertexInputHandle, location: u32, is_per_instance: bool) {
		self.edit_attribute(vertex_array, location, |attribute| attribute.is_per_instance = is_per_instance);
	}

	//==============================================================================
	/// 속성 자리 하나 고치기. (바뀌었으면 다음 그리기가 다시 고른다)
	//==============================================================================
	fn edit_attribute(&self, vertex_array: VertexInputHandle, location: u32, edit: impl FnOnce(&mut AttributeRecord)) {
		if self.get_draw_context().vertex.borrow_mut().edit_attribute(self.get_device(), vertex_array, location, edit) {
			self.draw_context.mark_vertex_input_changed();
		}
	}

	//==============================================================================
	/// 정점 묶음 지우기.
	//==============================================================================
	pub(crate) fn delete_vertex_array(&self, vertex_array: VertexInputHandle) {
		self.get_draw_context().vertex.borrow_mut().delete_vertex_array(self.get_device(), vertex_array);
		self.draw_context.forget_handed_vertex_input();
	}

	//==============================================================================
	/// 그릴 장치의 묶음. (앞 그리기 뒤로 바뀐 것이 없고 색인의 폭이 맞으면 앞서 고른 것)
	///
	/// # 돌려줌
	/// 장치의 묶음. (GL 이 그리지 않는 묶음이면 None)
	//==============================================================================
	#[inline]
	pub(super) fn resolve_vertex_input(&self, function_name: &str, vertex_array: VertexInputHandle, index_format: Option<IndexFormat>) -> Option<VertexInputHandle> {
		if let Some(resolved) = self.draw_context.resolved_vertex_input.get() {
			if index_format.is_none() || resolved.index_format == index_format {
				return Some(resolved.vertex_input);
			}
		}
		let resolved = match self.draw_context.vertex.borrow_mut().resolve(self.peek_device(), vertex_array, index_format) {
			Ok(resolved) => resolved?,
			Err(error) => {
				panic!("GlContext::{}: 정점 묶음을 짓지 못했습니다. {}", function_name, error);
			}
		};
		if resolved.is_changed {
			self.draw_context.forget_handed_vertex_input();
		}
		self.draw_context.mark_changed(CHANGED_VERTEX_INPUT);
		self.draw_context.resolved_vertex_input.set(Some(resolved));
		Some(resolved.vertex_input)
	}
}
