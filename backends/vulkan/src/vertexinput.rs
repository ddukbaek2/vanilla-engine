//==============================================================================
//! 버퍼의 기억. (정점 묶음의 꼴과 기억은 backends/shared 의 vertexlayout.rs)
//! - 쓰기는 앞서 맡긴 그리기가 쓰기 전의 내용을 읽게 한다. GPU 가 아직 읽을 수 있는 자리면 새 자리를 받아 쓰고 다음 그리기부터 그 자리를 건다. 나머지를 버리지 않는 쓰기면 앞의 내용을 옮겨 온다.
//! - 다만 한 번도 쓰지 않은 자리에 잇는 쓰기는 새 자리를 받지 않는다. 앞서 맡긴 그리기가 읽을 내용이 없던 자리다.
//! - 거의 고치지 않는 정점과 색인은 GPU 의 메모리에 두고 앞 명령에서 옮겨 쓴다. 나머지(유니폼도)는 CPU 가 바로 쓰는 메모리에 둔다.
//! - CPU 가 바로 쓰는 메모리는 읽기에는 아주 느릴 수 있다. (캐시를 거치지 않는다) 그래서 앞의 내용이 필요했던 버퍼는 그때부터 내용의 사본을 보통 메모리에 쥐고, 다음부터는 그것을 읽는다. 통째로만 고치는 버퍼에는 사본이 없다.
//==============================================================================
use crate::commands::CommandStream;
use crate::memory::{BufferArena, BufferSlice, BufferSource, StaticBufferArena, VersionedBufferArena};
use std::cell::{Cell, OnceCell};
use vanilla::graphicsdevice::{BufferDescriptor, BufferKind, BufferUpdate};

/// 버퍼의 메모리 셋.
pub(crate) struct BufferMemory {
	pub(crate) source: BufferSource,
	/// 한 번 쓰고 버리는 자리. (유니폼, 고정 정점 속성, 올릴 바이트)
	pub(crate) transient: BufferArena,
	/// 고칠 때마다 새로 받는 자리.
	pub(crate) versioned: VersionedBufferArena,
	/// GPU 의 메모리의 자리.
	pub(crate) fixed: StaticBufferArena,
}

impl BufferMemory {
	//==============================================================================
	/// 빈 메모리.
	//==============================================================================
	pub(crate) fn new(source: BufferSource) -> BufferMemory {
		BufferMemory {
			transient: BufferArena::new(source.clone(), "vanilla-engine 고리 버퍼"),
			versioned: VersionedBufferArena::new(source.clone(), "vanilla-engine 고치는 버퍼"),
			fixed: StaticBufferArena::new(source.clone()),
			source,
		}
	}

	//==============================================================================
	/// 버퍼의 수.
	//==============================================================================
	pub(crate) fn count_chunks(&self) -> usize {
		self.transient.count_chunks() + self.versioned.count_chunks() + self.fixed.count_chunks()
	}

	//==============================================================================
	/// 오래 쉰 버퍼 놓기.
	//==============================================================================
	pub(crate) fn trim(&mut self, serials: [u64; 2]) {
		self.transient.trim(serials);
		self.versioned.trim(serials);
		self.fixed.trim();
	}
}

/// 버퍼 하나의 기억.
pub(crate) struct BufferRecord {
	label: String,
	/// GPU 의 메모리에 두는지.
	is_fixed: bool,
	/// 지금 자리. (바이트가 0 이면 None)
	pub(crate) slice: Option<BufferSlice>,
	pub(crate) byte_count: usize,
	/// 지금 자리에서 내용을 쓴 범위.
	written_range: [usize; 2],
	/// 지금 자리를 마지막으로 읽은 명령의 차례.
	pub(crate) last_use_serial: Cell<u64>,
	/// 지금 자리에 앞 명령에서 옮겨 쓴 차례. (GPU 의 메모리만)
	copy_serial: u64,
	/// 내용의 사본. (CPU 가 바로 쓰는 메모리의 버퍼만, 앞의 내용을 처음 읽을 때 뜨고 그 뒤로는 쓸 때마다 같이 고친다. byte_count 보다 짧지 않다)
	content_copy: OnceCell<Vec<u8>>,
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
		let mut record = BufferRecord { label: String::from(descriptor.label), is_fixed, slice: None, byte_count: descriptor.byte_count, written_range: [0, 0], last_use_serial: Cell::new(0), copy_serial: 0, content_copy: OnceCell::new() };
		if descriptor.byte_count > 0 {
			record.slice = Some(record.allocate(memory, commands, descriptor.byte_count)?);
			if let Some(initial_bytes) = descriptor.initial_bytes {
				record.store(memory, commands, 0, initial_bytes, false)?;
				record.written_range = [0, initial_bytes.len()];
			}
		}
		Ok(record)
	}

	//==============================================================================
	/// 지금 자리에 바이트 담기. (GPU 의 메모리면 고리 버퍼를 거쳐 앞 명령에서 옮긴다)
	//==============================================================================
	fn store(&mut self, memory: &mut BufferMemory, commands: &mut CommandStream, byte_offset: usize, bytes: &[u8], is_overlapped: bool) -> Result<(), String> {
		let Some(slice) = &self.slice else {
			return Ok(());
		};
		if !self.is_fixed {
			slice.write(byte_offset, bytes);
			if let Some(content_copy) = self.content_copy.get_mut() {
				content_copy.resize(self.byte_count, 0);
				content_copy[byte_offset..byte_offset + bytes.len()].copy_from_slice(bytes);
			}
			return Ok(());
		}
		let serial = commands.get_serial();
		let source = memory.transient.upload(bytes, commands.read_serials())?;
		commands.copy_buffer(&source, slice, byte_offset, bytes.len(), is_overlapped && self.copy_serial == serial);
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
				self.slice = Some(self.allocate(memory, commands, bytes.len())?);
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
			let slice = self.allocate(memory, commands, self.byte_count)?;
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
	/// 지금의 내용. (CPU 가 바로 쓰는 메모리의 버퍼만, 처음 부를 때만 그 메모리를 읽는다)
	//==============================================================================
	pub(crate) fn read_content(&self) -> &[u8] {
		let content_copy = self.content_copy.get_or_init(|| self.slice.as_ref().map_or_else(Vec::new, |slice| slice.read(self.byte_count).to_vec()));
		&content_copy[..self.byte_count]
	}

	//==============================================================================
	/// 앞 자리의 내용을 새 자리로 옮기기.
	//==============================================================================
	fn move_content(&mut self, commands: &mut CommandStream, slice: &BufferSlice) {
		let Some(previous_slice) = &self.slice else {
			return;
		};
		if !self.is_fixed {
			slice.write(0, self.read_content());
			return;
		}
		// 앞 자리에 이 앞 명령에서 쓴 것이 있을 수 있어 그 뒤에 읽는다.
		commands.copy_buffer(previous_slice, slice, 0, self.byte_count, true);
		self.copy_serial = commands.get_serial();
	}

	//==============================================================================
	/// 새 자리 받기.
	//==============================================================================
	fn allocate(&self, memory: &mut BufferMemory, commands: &CommandStream, byte_count: usize) -> Result<BufferSlice, String> {
		if self.is_fixed {
			return memory.fixed.allocate(&self.label, byte_count);
		}
		memory.versioned.allocate(byte_count, commands.read_serials())
	}
}
