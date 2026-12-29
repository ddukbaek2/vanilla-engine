//==============================================================================
//! 버퍼의 기억. (정점 묶음의 꼴과 기억은 backends/shared 의 vertexlayout.rs)
//! - 쓰기는 앞서 맡긴 그리기가 쓰기 전의 내용을 읽게 한다. GPU 가 아직 읽을 수 있는 자리면 새 자리를 받아 쓰고 다음 그리기부터 그 자리를 건다. 나머지를 버리지 않는 쓰기면 앞의 내용을 옮겨 온다.
//! - 다만 한 번도 쓰지 않은 자리에 잇는 쓰기는 새 자리를 받지 않는다. 앞서 맡긴 그리기가 읽을 내용이 없던 자리다.
//! - 올리기 힙은 CPU 가 읽으면 아주 느리다. (캐시를 거치지 않고 모아 쓰는 메모리) 그래서 앞의 내용을 옮겨 와야 했던 버퍼는 그때부터 CPU 의 메모리에 사본을 함께 두고 거기서 옮긴다. 통째로만 고치는 버퍼에는 사본이 없다.
//! - 거의 고치지 않는 정점과 색인은 GPU 의 힙에 두고 앞 명령에서 옮겨 쓴다. 나머지(유니폼도)는 CPU 가 바로 쓰는 올리기 힙에 둔다.
//==============================================================================
use crate::commands::CommandStream;
use crate::memory::{BufferArena, BufferSlice, Graveyard, StaticBufferArena, BUFFER_ALIGNMENT};
use std::cell::Cell;
use std::rc::Rc;
use vanilla::graphicsdevice::{BufferDescriptor, BufferKind, BufferUpdate};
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
	/// 올리기 힙에 둔 내용의 사본. (GPU 가 읽는 중에 일부만 고친 적이 있는 버퍼만, 바이트는 byte_count 와 같다)
	mirror: Option<Vec<u8>>,
}

//==============================================================================
/// 사본의 한 자리 고치기. (지금 자리에 쓴 것과 늘 같게)
//==============================================================================
fn write_mirror(mirror: &mut Vec<u8>, byte_count: usize, byte_offset: usize, bytes: &[u8]) {
	mirror.resize(byte_count, 0);
	mirror[byte_offset..byte_offset + bytes.len()].copy_from_slice(bytes);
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
		let mut record = BufferRecord { label: String::from(descriptor.label), is_fixed, slice: None, byte_count: descriptor.byte_count, written_range: [0, 0], last_use_serial: Cell::new(0), copy_serial: 0, mirror: None };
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
			if let Some(mirror) = &mut self.mirror {
				write_mirror(mirror, self.byte_count, byte_offset, bytes);
			}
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
			// 처음 한 번만 느린 메모리에서 읽는다.
			slice.write(0, self.mirror.get_or_insert_with(|| previous_slice.read(self.byte_count).to_vec()));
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

#[cfg(test)]
mod tests {
	use super::*;
	use crate::device::create_device;

	//==============================================================================
	/// GPU 가 읽는 중인 버퍼를 일부만 거듭 고쳐도 앞의 내용이 이어지고, 앞 자리의 내용은 그대로다. (통째로 다시 쓰거나 크기가 바뀌어도)
	//==============================================================================
	#[test]
	fn partial_writes_keep_the_rest() {
		let (device, _) = create_device().expect("장치");
		let graveyard = Rc::new(Graveyard::default());
		let mut commands = CommandStream::new(&device, graveyard.clone(), Rc::default()).expect("명령");
		let mut memory = BufferMemory::new(&device, &graveyard);
		let mut expected: Vec<u8> = (0..200).collect();
		let mut record = BufferRecord::new(&mut memory, &mut commands, &BufferDescriptor { label: "Mirror test", kind: BufferKind::Vertex, update: BufferUpdate::EveryFrame, byte_count: expected.len(), initial_bytes: Some(&expected) }).expect("버퍼");
		// 시작 자리, 바이트의 수, 나머지를 버리는지.
		for (step, (byte_offset, byte_count, is_rest_discarded)) in [(10, 20, false), (0, 5, false), (190, 10, false), (0, 300, true), (100, 200, false), (0, 60, true), (59, 1, false), (0, 60, false), (30, 10, false)].into_iter().enumerate() {
			let previous_slice = record.slice.clone().expect("자리");
			let previous_bytes = expected.clone();
			record.last_use_serial.set(commands.get_serial());
			let bytes = vec![100 + step as u8; byte_count];
			assert!(record.write(&mut memory, &mut commands, byte_offset, &bytes, is_rest_discarded).expect("쓰기"), "{} 번째: GPU 가 읽는 자리에 썼다", step);
			if is_rest_discarded {
				expected = bytes;
			}
			else {
				expected[byte_offset..byte_offset + byte_count].copy_from_slice(&bytes);
			}
			assert_eq!(record.slice.as_ref().expect("자리").read(expected.len()), expected, "{} 번째", step);
			assert_eq!(previous_slice.read(previous_bytes.len()), previous_bytes, "{} 번째: 앞서 맡긴 그리기가 읽을 내용", step);
			assert!(record.mirror.as_ref().is_some_and(|mirror| *mirror == expected), "{} 번째: 사본", step);
			// GPU 가 읽지 않는 자리는 그대로 쓰고 사본만 따라온다.
			assert!(!record.write(&mut memory, &mut commands, 3, &[step as u8; 4], false).expect("쓰기"));
			expected[3..7].fill(step as u8);
			assert_eq!(record.slice.as_ref().expect("자리").read(expected.len()), expected, "{} 번째: 그 자리에 쓰기", step);
		}
	}
}
