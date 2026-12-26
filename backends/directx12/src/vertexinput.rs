//==============================================================================
//! 버퍼와 정점 묶음의 기억.
//! - 쓰기는 앞서 맡긴 그리기가 쓰기 전의 내용을 읽게 한다. GPU 가 아직 읽을 수 있는 자리면 새 자리를 받아 쓰고 다음 그리기부터 그 자리를 건다. 나머지를 버리지 않는 쓰기면 앞의 내용을 옮겨 온다.
//! - 다만 한 번도 쓰지 않은 자리에 잇는 쓰기는 새 자리를 받지 않는다. 앞서 맡긴 그리기가 읽을 내용이 없던 자리다.
//! - 거의 고치지 않는 정점과 색인은 GPU 의 힙에 두고 앞 명령에서 옮겨 쓴다. 나머지(유니폼도)는 CPU 가 바로 쓰는 올리기 힙에 둔다.
//==============================================================================
use crate::commands::CommandStream;
use crate::memory::{BufferArena, BufferSlice, Graveyard, StaticBufferArena, BUFFER_ALIGNMENT};
use std::cell::Cell;
use std::rc::Rc;
use vanilla::graphicsdevice::{BufferDescriptor, BufferHandle, BufferKind, BufferUpdate, IndexFormat, VertexAttribute, VertexBufferLayout, VertexInputDescriptor};
use windows::Win32::Graphics::Direct3D12::{ID3D12Device, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE};

/// 버퍼의 메모리 셋.
pub(crate) struct BufferMemory {
	/// 한 번 쓰고 버리는 자리. (유니폼, 고정 정점 속성, 올릴 바이트)
	pub(crate) transient: BufferArena,
	/// 고칠 때마다 새로 받는 자리.
	pub(crate) versioned: BufferArena,
	/// GPU 의 힙의 자리.
	pub(crate) fixed: StaticBufferArena,
}

impl BufferMemory {
	//==============================================================================
	/// 빈 메모리.
	//==============================================================================
	pub(crate) fn new(device: &ID3D12Device, graveyard: &Rc<Graveyard>) -> BufferMemory {
		BufferMemory {
			transient: BufferArena::new(device.clone(), graveyard.clone(), "vanilla-engine 고리 버퍼"),
			versioned: BufferArena::new(device.clone(), graveyard.clone(), "vanilla-engine 고치는 버퍼"),
			fixed: StaticBufferArena::new(device.clone(), graveyard.clone()),
		}
	}

	//==============================================================================
	/// 덩어리의 수.
	//==============================================================================
	pub(crate) fn count_chunks(&self) -> usize {
		self.transient.count_chunks() + self.versioned.count_chunks() + self.fixed.count_chunks()
	}

	//==============================================================================
	/// 오래 쉰 덩어리 놓기.
	//==============================================================================
	pub(crate) fn trim(&mut self, serials: [u64; 2]) {
		self.transient.trim(serials);
		self.versioned.trim(serials);
		self.fixed.trim();
	}

	//==============================================================================
	/// GPU 의 힙의 자리에 바이트 옮기기. (고리 버퍼를 거쳐 앞 명령에서)
	///
	/// # 인자
	/// - `commands`: 명령의 흐름.
	/// - `slice`: 자리.
	/// - `byte_offset`: 자리 안의 시작.
	/// - `bytes`: 바이트.
	/// - `is_ordered`: 이 앞 명령에서 앞서 쓴 것과 겹칠 수 있는지.
	//==============================================================================
	fn copy_to_fixed(&mut self, commands: &mut CommandStream, slice: &BufferSlice, byte_offset: usize, bytes: &[u8], is_ordered: bool) -> Result<(), String> {
		let source = self.transient.upload(bytes, commands.read_serials())?;
		slice.mark_used(commands.get_serial());
		commands.transition_static(&slice.chunk, D3D12_RESOURCE_STATE_COPY_DEST, is_ordered);
		// SAFETY: 두 자리 모두 버퍼 안이고, 고리 버퍼는 이 명령이 끝날 때까지 다시 쓰지 않는다.
		unsafe {
			commands.open_prelude().open().CopyBufferRegion(slice.chunk.get_resource(), (slice.byte_offset + byte_offset) as u64, source.chunk.get_resource(), source.byte_offset as u64, bytes.len() as u64);
		}
		Ok(())
	}
}

/// 버퍼 하나의 기억.
pub(crate) struct BufferRecord {
	label: String,
	/// GPU 의 힙에 두는지.
	is_fixed: bool,
	/// 지금 자리. (바이트가 0 이면 None)
	pub(crate) slice: Option<BufferSlice>,
	pub(crate) byte_count: usize,
	/// 지금 자리에서 내용을 쓴 범위.
	written_range: [usize; 2],
	/// 지금 자리를 마지막으로 읽은 명령의 차례.
	pub(crate) last_use_serial: Cell<u64>,
	/// 지금 자리에 앞 명령에서 옮겨 쓴 차례. (GPU 의 힙만)
	copy_serial: u64,
}

impl BufferRecord {
	//==============================================================================
	/// 버퍼 짓기.
	//==============================================================================
	pub(crate) fn new(memory: &mut BufferMemory, commands: &mut CommandStream, descriptor: &BufferDescriptor) -> Result<BufferRecord, String> {
		if let Some(initial_bytes) = descriptor.initial_bytes {
			if initial_bytes.len() != descriptor.byte_count {
				return Err(format!("GraphicsDevice::create_buffer: '{}' 의 크기는 {} 바이트인데 처음 바이트는 {} 바이트입니다.", descriptor.label, descriptor.byte_count, initial_bytes.len()));
			}
		}
		let is_fixed = descriptor.update == BufferUpdate::Rarely && descriptor.kind != BufferKind::Uniform;
		let mut record = BufferRecord { label: String::from(descriptor.label), is_fixed, slice: None, byte_count: descriptor.byte_count, written_range: [0, 0], last_use_serial: Cell::new(0), copy_serial: 0 };
		if descriptor.byte_count > 0 {
			record.slice = Some(record.allocate(memory, commands, descriptor.byte_count, false)?);
			if let Some(initial_bytes) = descriptor.initial_bytes {
				record.store(memory, commands, 0, initial_bytes, false)?;
				record.written_range = [0, initial_bytes.len()];
			}
		}
		Ok(record)
	}

	//==============================================================================
	/// 지금 자리에 바이트 담기.
	//==============================================================================
	fn store(&mut self, memory: &mut BufferMemory, commands: &mut CommandStream, byte_offset: usize, bytes: &[u8], is_overlapped: bool) -> Result<(), String> {
		let Some(slice) = &self.slice else {
			return Ok(());
		};
		if !self.is_fixed {
			slice.write(byte_offset, bytes);
			return Ok(());
		}
		let serial = commands.get_serial();
		memory.copy_to_fixed(commands, slice, byte_offset, bytes, is_overlapped && self.copy_serial == serial)?;
		self.copy_serial = serial;
		Ok(())
	}

	//==============================================================================
	/// 바이트 쓰기.
	///
	/// # 인자
	/// - `memory`: 새 자리를 받을 메모리.
	/// - `commands`: 명령의 흐름.
	/// - `byte_offset`: 시작 자리.
	/// - `bytes`: 바이트.
	/// - `is_rest_discarded`: 앞의 내용을 버리는지.
	///
	/// # 돌려줌
	/// 자리가 바뀌었으면 true. (정점 묶음을 다시 건다)
	//==============================================================================
	pub(crate) fn write(&mut self, memory: &mut BufferMemory, commands: &mut CommandStream, byte_offset: usize, bytes: &[u8], is_rest_discarded: bool) -> Result<bool, String> {
		let is_read_by_gpu = self.last_use_serial.get() > commands.read_serials()[1];
		if is_rest_discarded {
			self.byte_count = bytes.len();
			self.written_range = [0, bytes.len()];
			if bytes.is_empty() {
				return Ok(false);
			}
			let is_kept = !is_read_by_gpu && self.slice.as_ref().is_some_and(|slice| slice.capacity >= bytes.len());
			if !is_kept {
				self.slice = Some(self.allocate(memory, commands, bytes.len(), false)?);
				self.last_use_serial.set(0);
			}
			self.store(memory, commands, 0, bytes, is_kept)?;
			return Ok(!is_kept);
		}
		if bytes.is_empty() {
			return Ok(false);
		}
		let end = byte_offset + bytes.len();
		assert!(end <= self.byte_count, "GraphicsDevice::write_buffer: '{}' 의 밖에 쓰려고 합니다. (자리 {}, {} 바이트, 버퍼 {} 바이트)", self.label, byte_offset, bytes.len(), self.byte_count);
		let [written_start, written_end] = self.written_range;
		let is_overlapped = byte_offset < written_end && end > written_start;
		let is_moved = is_read_by_gpu && is_overlapped;
		if is_moved {
			let slice = self.allocate(memory, commands, self.byte_count, true)?;
			// 모두 덮어쓸 쓰기면 앞의 내용을 옮기지 않는다.
			if byte_offset > written_start || end < written_end {
				self.move_content(commands, &slice);
			}
			self.slice = Some(slice);
			self.last_use_serial.set(0);
		}
		self.store(memory, commands, byte_offset, bytes, is_overlapped)?;
		self.written_range = if written_start == written_end { [byte_offset, end] } else { [written_start.min(byte_offset), written_end.max(end)] };
		Ok(is_moved)
	}

	//==============================================================================
	/// 앞 자리의 내용을 새 자리로 옮기기.
	//==============================================================================
	fn move_content(&mut self, commands: &mut CommandStream, slice: &BufferSlice) {
		let Some(previous_slice) = &self.slice else {
			return;
		};
		if !self.is_fixed {
			slice.write(0, previous_slice.read(self.byte_count));
			return;
		}
		previous_slice.mark_used(commands.get_serial());
		slice.mark_used(commands.get_serial());
		commands.transition_static(&previous_slice.chunk, D3D12_RESOURCE_STATE_COPY_SOURCE, false);
		commands.transition_static(&slice.chunk, D3D12_RESOURCE_STATE_COPY_DEST, false);
		// SAFETY: 두 자리는 서로 다른 버퍼이고, 크기가 버퍼의 바이트보다 작지 않다.
		unsafe {
			commands.open_prelude().open().CopyBufferRegion(slice.chunk.get_resource(), slice.byte_offset as u64, previous_slice.chunk.get_resource(), previous_slice.byte_offset as u64, self.byte_count as u64);
		}
		self.copy_serial = commands.get_serial();
	}

	//==============================================================================
	/// 새 자리 받기.
	///
	/// # 인자
	/// - `is_alone`: 앞 자리와 다른 버퍼여야 하는지.
	//==============================================================================
	fn allocate(&self, memory: &mut BufferMemory, commands: &CommandStream, byte_count: usize, is_alone: bool) -> Result<BufferSlice, String> {
		if self.is_fixed {
			return memory.fixed.allocate(&self.label, byte_count, is_alone);
		}
		memory.versioned.allocate(byte_count.next_multiple_of(BUFFER_ALIGNMENT), BUFFER_ALIGNMENT, commands.read_serials())
	}
}

/// 정점 묶음의 꼴. (같은 꼴이면 번호 하나를 나눠 쓴다)
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct VertexLayout {
	pub(crate) attribute_list: Vec<VertexAttribute>,
	pub(crate) buffer_layout_list: Vec<VertexBufferLayout>,
}

/// 정점 묶음 하나의 기억.
pub(crate) struct VertexInputRecord {
	/// 꼴 번호. (1 부터)
	pub(crate) layout_number: u32,
	/// 칸마다의 버퍼와 시작 자리.
	pub(crate) buffer_list: Vec<(BufferHandle, usize)>,
	pub(crate) index: Option<(BufferHandle, IndexFormat)>,
}

//==============================================================================
/// 묶음의 서술자가 맞는지. (칸과 버퍼의 수, 속성의 칸, 겹친 자리)
//==============================================================================
pub(crate) fn check_vertex_input_descriptor(descriptor: &VertexInputDescriptor) -> Result<(), String> {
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
pub(crate) struct VertexLayoutTable {
	layout_list: Vec<VertexLayout>,
	number_table: std::collections::HashMap<VertexLayout, u32>,
}

impl VertexLayoutTable {
	//==============================================================================
	/// 꼴의 번호. (처음 보는 꼴이면 더한다, 속성은 자리의 차례로 놓아 준 차례와 상관없이 같은 번호다)
	//==============================================================================
	pub(crate) fn find_number(&mut self, mut layout: VertexLayout) -> u32 {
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
	/// 번호의 꼴. (모르는 번호면 None)
	//==============================================================================
	pub(crate) fn get(&self, number: u32) -> Option<&VertexLayout> {
		self.layout_list.get((number as usize).wrapping_sub(1))
	}
}
