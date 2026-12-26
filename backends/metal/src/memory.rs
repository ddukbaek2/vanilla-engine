//==============================================================================
//! 버퍼의 메모리. (한 번 쓰고 버리는 자리, 고칠 때마다 새로 받는 자리)
//! - 버퍼는 모두 CPU 와 GPU 가 같이 보는 메모리(Shared)다. GPU 는 읽기만 하므로 Metal 의 자원 추적을 끈다. (Untracked) 언제 다시 써도 되는지는 차례 번호(serial)로 스스로 안다.
//!   GPU 가 쓰고 뒤의 명령이 읽는 버퍼(스텐실 뽑기)만 추적을 켜고 짓는다. (new_tracked) 추적이 없으면 쓰기를 기다리지 않고 읽는다.
//! - 작은 것은 큰 덩어리(BufferChunk)에서 잘라 쓴다. 그리기마다 버퍼 객체를 바꾸지 않고 시작 자리만 옮기게 해서 묶는 값이 싸다.
//! - 덩어리는 쥔 쪽이 없고(Rc 하나), 마지막으로 쓴 명령을 GPU 가 다 끝냈을 때 처음부터 다시 쓴다. 오래 쉰 덩어리는 놓는다.
//==============================================================================
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSString;
use objc2_metal::{MTLBuffer, MTLDevice, MTLResource, MTLResourceOptions};
use std::cell::Cell;
use std::rc::Rc;

/// Metal 의 장치.
pub(crate) type MetalDeviceObject = Retained<ProtocolObject<dyn MTLDevice>>;
/// Metal 의 버퍼.
pub(crate) type MetalBuffer = Retained<ProtocolObject<dyn MTLBuffer>>;

/// 잘라 쓰는 덩어리의 바이트.
const CHUNK_BYTE_COUNT: usize = 512 * 1024;
/// 잘라 쓰는 것의 한도. (넘으면 버퍼 하나를 통째로 쓴다)
const MAXIMUM_SLICE_BYTE_COUNT: usize = 64 * 1024;
/// 쉰 덩어리를 놓기까지의 차례. (이만큼 명령을 내는 동안 쓰지 않으면 놓는다)
const IDLE_SERIAL_COUNT: u64 = 240;

/// GPU 와 같이 보는 버퍼 하나.
pub(crate) struct BufferChunk {
	pub(crate) buffer: MetalBuffer,
	contents: *mut u8,
	byte_count: usize,
	/// 마지막으로 쓴 명령의 차례.
	pub(crate) last_use_serial: Cell<u64>,
}

impl BufferChunk {
	//==============================================================================
	/// 버퍼 받기.
	///
	/// # 돌려줌
	/// 덩어리. 장치의 한도를 넘거나 메모리가 모자라면 까닭.
	//==============================================================================
	pub(crate) fn new(device: &ProtocolObject<dyn MTLDevice>, label: &str, byte_count: usize) -> Result<Rc<BufferChunk>, String> {
		BufferChunk::new_with_options(device, label, byte_count, MTLResourceOptions::StorageModeShared | MTLResourceOptions::HazardTrackingModeUntracked)
	}

	//==============================================================================
	/// GPU 가 쓰고 뒤의 명령이 읽는 버퍼 받기. (Metal 이 앞뒤 차례를 지켜 준다)
	//==============================================================================
	pub(crate) fn new_tracked(device: &ProtocolObject<dyn MTLDevice>, label: &str, byte_count: usize) -> Result<Rc<BufferChunk>, String> {
		BufferChunk::new_with_options(device, label, byte_count, MTLResourceOptions::StorageModeShared | MTLResourceOptions::HazardTrackingModeTracked)
	}

	//==============================================================================
	/// 메모리의 갈래를 정해 버퍼 받기.
	//==============================================================================
	fn new_with_options(device: &ProtocolObject<dyn MTLDevice>, label: &str, byte_count: usize, options: MTLResourceOptions) -> Result<Rc<BufferChunk>, String> {
		let maximum_byte_count = device.maxBufferLength();
		if byte_count > maximum_byte_count {
			return Err(format!("Metal 장치: '{}' 의 버퍼 {} 바이트는 이 GPU 의 한도 {} 바이트를 넘습니다.", label, byte_count, maximum_byte_count));
		}
		let Some(buffer) = device.newBufferWithLength_options(byte_count.max(16), options) else {
			return Err(format!("Metal 장치: '{}' 의 버퍼 {} 바이트를 잡지 못했습니다. 메모리가 모자랍니다. (이 장치가 이미 잡은 것 {} 바이트)", label, byte_count, device.currentAllocatedSize()));
		};
		buffer.setLabel(Some(&NSString::from_str(label)));
		let contents = buffer.contents().as_ptr().cast::<u8>();
		Ok(Rc::new(BufferChunk { buffer, contents, byte_count: byte_count.max(16), last_use_serial: Cell::new(0) }))
	}
}

/// 덩어리의 한 자리.
#[derive(Clone)]
pub(crate) struct BufferSlice {
	pub(crate) chunk: Rc<BufferChunk>,
	pub(crate) byte_offset: usize,
	/// 쓸 수 있는 바이트.
	pub(crate) capacity: usize,
}

impl BufferSlice {
	//==============================================================================
	/// 덩어리 하나를 통째로 쓰는 자리.
	//==============================================================================
	pub(crate) fn new_whole(chunk: Rc<BufferChunk>) -> BufferSlice {
		let capacity = chunk.byte_count;
		BufferSlice { chunk, byte_offset: 0, capacity }
	}

	//==============================================================================
	/// 바이트 쓰기. (GPU 가 읽고 있지 않은 자리에만 부른다)
	//==============================================================================
	pub(crate) fn write(&self, byte_offset: usize, bytes: &[u8]) {
		assert!(byte_offset.checked_add(bytes.len()).is_some_and(|end| end <= self.capacity), "Metal 장치: 버퍼 밖에 쓰려고 합니다. (자리 {}, {} 바이트, 버퍼 {} 바이트)", byte_offset, bytes.len(), self.capacity);
		// SAFETY: 위에서 본 대로 덩어리 안이고, 덩어리의 메모리는 버퍼가 사는 동안 그대로다.
		unsafe {
			std::ptr::copy_nonoverlapping(bytes.as_ptr(), self.chunk.contents.add(self.byte_offset + byte_offset), bytes.len());
		}
	}

	//==============================================================================
	/// 바이트 읽기.
	//==============================================================================
	pub(crate) fn read(&self, byte_count: usize) -> &[u8] {
		assert!(byte_count <= self.capacity, "Metal 장치: 버퍼 밖을 읽으려고 합니다.");
		// SAFETY: 덩어리 안이고, 쓰는 것은 이 스레드가 이 자리를 빌리지 않은 때뿐이다. GPU 가 쓰는 자리(되읽기)는 다 쓴 뒤에 읽는다.
		unsafe { std::slice::from_raw_parts(self.chunk.contents.add(self.byte_offset), byte_count) }
	}

	//==============================================================================
	/// 이 명령에서 쓴다고 적기.
	//==============================================================================
	#[inline]
	pub(crate) fn mark_used(&self, serial: u64) {
		self.chunk.last_use_serial.set(serial);
	}
}

/// 잘라 쓰는 덩어리의 모음.
pub(crate) struct BufferArena {
	device: MetalDeviceObject,
	label: &'static str,
	/// 자리를 맞출 배수.
	alignment: usize,
	/// 자르는 중인 덩어리와 다음 자리.
	current: Option<Rc<BufferChunk>>,
	cursor: usize,
	/// 다 자른 덩어리.
	chunk_list: Vec<Rc<BufferChunk>>,
	/// 통째로 쓰는 큰 덩어리.
	large_chunk_list: Vec<Rc<BufferChunk>>,
}

//==============================================================================
/// 다시 써도 되는 덩어리인지. (쥔 쪽이 이 목록뿐이고 GPU 가 다 썼다)
//==============================================================================
fn is_reusable(chunk: &Rc<BufferChunk>, completed_serial: u64) -> bool {
	Rc::strong_count(chunk) == 1 && chunk.last_use_serial.get() <= completed_serial
}

impl BufferArena {
	//==============================================================================
	/// 빈 모음.
	///
	/// # 인자
	/// - `device`: 장치.
	/// - `label`: 버퍼의 이름.
	/// - `alignment`: 자리를 맞출 배수. (2 의 거듭제곱)
	//==============================================================================
	pub(crate) fn new(device: MetalDeviceObject, label: &'static str, alignment: usize) -> BufferArena {
		BufferArena { device, label, alignment, current: None, cursor: 0, chunk_list: Vec::new(), large_chunk_list: Vec::new() }
	}

	//==============================================================================
	/// 자리 받기. (내용은 정해지지 않는다)
	///
	/// # 인자
	/// - `byte_count`: 바이트.
	/// - `serial`: 지금 모으는 명령의 차례.
	/// - `completed_serial`: GPU 가 끝낸 차례.
	///
	/// # 돌려줌
	/// 자리. 메모리가 모자라면 까닭.
	//==============================================================================
	pub(crate) fn allocate(&mut self, byte_count: usize, serial: u64, completed_serial: u64) -> Result<BufferSlice, String> {
		if byte_count > MAXIMUM_SLICE_BYTE_COUNT {
			return self.allocate_large(byte_count, serial, completed_serial);
		}
		let byte_offset = self.cursor.next_multiple_of(self.alignment);
		if let Some(chunk) = &self.current {
			if byte_offset + byte_count <= chunk.byte_count {
				self.cursor = byte_offset + byte_count;
				chunk.last_use_serial.set(serial);
				return Ok(BufferSlice { chunk: chunk.clone(), byte_offset, capacity: byte_count });
			}
		}
		let chunk = match self.chunk_list.iter().position(|chunk| is_reusable(chunk, completed_serial)) {
			Some(chunk_index) => {
				self.chunk_list.swap_remove(chunk_index)
			}
			None => {
				BufferChunk::new(&self.device, self.label, CHUNK_BYTE_COUNT)?
			}
		};
		chunk.last_use_serial.set(serial);
		if let Some(full_chunk) = self.current.replace(chunk.clone()) {
			self.chunk_list.push(full_chunk);
		}
		self.cursor = byte_count;
		Ok(BufferSlice { chunk, byte_offset: 0, capacity: byte_count })
	}

	//==============================================================================
	/// 큰 자리 받기. (버퍼 하나를 통째로, 크기가 맞는 쉬는 것이 있으면 그것을)
	//==============================================================================
	fn allocate_large(&mut self, byte_count: usize, serial: u64, completed_serial: u64) -> Result<BufferSlice, String> {
		let fitting_chunk = self.large_chunk_list.iter().filter(|chunk| (byte_count..=byte_count.saturating_mul(2)).contains(&chunk.byte_count) && is_reusable(chunk, completed_serial)).min_by_key(|chunk| chunk.byte_count).cloned();
		let chunk = match fitting_chunk {
			Some(chunk) => {
				chunk
			}
			None => {
				// 조금씩 자라는 버퍼가 다시 쓰게 여유를 둔다.
				let chunk = BufferChunk::new(&self.device, self.label, byte_count.next_multiple_of(CHUNK_BYTE_COUNT / 8))?;
				self.large_chunk_list.push(chunk.clone());
				chunk
			}
		};
		chunk.last_use_serial.set(serial);
		Ok(BufferSlice::new_whole(chunk))
	}

	//==============================================================================
	/// 바이트를 새 자리에 쓰기. (allocate 와 write)
	//==============================================================================
	pub(crate) fn upload(&mut self, bytes: &[u8], serial: u64, completed_serial: u64) -> Result<BufferSlice, String> {
		let slice = self.allocate(bytes.len(), serial, completed_serial)?;
		slice.write(0, bytes);
		Ok(slice)
	}

	//==============================================================================
	/// 오래 쉰 덩어리 놓기. (프레임마다 부른다)
	//==============================================================================
	pub(crate) fn trim(&mut self, serial: u64, completed_serial: u64) {
		for chunk_list in [&mut self.chunk_list, &mut self.large_chunk_list] {
			chunk_list.retain(|chunk| !is_reusable(chunk, completed_serial) || chunk.last_use_serial.get() + IDLE_SERIAL_COUNT > serial);
		}
	}
}
