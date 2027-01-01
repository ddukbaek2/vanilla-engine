//==============================================================================
//! 메모리. (버퍼의 자리, 텍스처의 자리, GPU 가 다 쓴 뒤에 놓기)
//! - 자주 고치는 것(유니폼, 프레임마다의 정점, 올릴 바이트)은 CPU 가 바로 쓰는 올리기 힙(UPLOAD)의 덩어리에서 잘라 쓴다. 그 덩어리는 늘 읽는 상태라 장벽이 없다.
//! - 거의 고치지 않는 정점과 색인은 GPU 의 힙(DEFAULT)의 덩어리에서 잘라 쓴다. 쓰기는 앞 명령에서 옮긴다. (commands.rs)
//! - 텍스처와 판은 GPU 의 힙을 큰 덩어리로 받아 나눠 쓴다. 크거나 멀티샘플인 것만 자원 하나에 힙 하나다.
//! - 명령 목록은 자원을 붙들지 않는다. 그래서 버린 것은 무덤(Graveyard)에 마지막으로 쓴 차례와 함께 넣고, GPU 가 그 차례를 끝낸 뒤에 놓는다.
//==============================================================================
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::rc::{Rc, Weak};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

/// 잘라 쓰는 올리기 덩어리의 바이트.
const CHUNK_BYTE_COUNT: usize = 512 * 1024;
/// 잘라 쓰는 것의 한도. (넘으면 버퍼 하나를 통째로 쓴다)
const MAXIMUM_SLICE_BYTE_COUNT: usize = 64 * 1024;
/// 쉰 덩어리를 놓기까지의 차례. (이만큼 명령을 내는 동안 쓰지 않으면 놓는다)
const IDLE_SERIAL_COUNT: u64 = 240;
/// 유니폼 버퍼의 시작 자리와 크기가 맞출 배수. (버퍼의 자리는 모두 이것에 맞춘다, 어느 버퍼든 유니폼으로 걸 수 있다)
pub(crate) const BUFFER_ALIGNMENT: usize = D3D12_CONSTANT_BUFFER_DATA_PLACEMENT_ALIGNMENT as usize;
/// GPU 의 힙에 두는 버퍼의 덩어리. (바이트)
const STATIC_CHUNK_BYTE_COUNT: usize = 4 * 1024 * 1024;
/// GPU 의 힙에서 잘라 쓰는 버퍼의 한도. (넘으면 버퍼 하나를 통째로 쓴다)
const MAXIMUM_STATIC_SLICE_BYTE_COUNT: usize = 1024 * 1024;
/// 버퍼 하나의 한도. (D3D12_REQ_RESOURCE_SIZE_IN_MEGABYTES_EXPRESSION_C_TERM)
const MAXIMUM_BUFFER_BYTE_COUNT: usize = 2048 * 1024 * 1024;
/// 텍스처를 나눠 담는 힙의 바이트.
const TEXTURE_HEAP_BYTE_COUNT: u64 = 32 * 1024 * 1024;
/// 나눠 담는 텍스처의 한도. (넘으면 자원 하나에 힙 하나다)
const MAXIMUM_PLACED_BYTE_COUNT: u64 = 8 * 1024 * 1024;

//==============================================================================
/// 윈도우의 오류를 무엇을 하다 났는지와 함께 글로.
//==============================================================================
pub(crate) fn explain<T>(what: &str, result: windows::core::Result<T>) -> Result<T, String> {
	result.map_err(|error| format!("DirectX 12 장치: {} 에 실패했습니다. ({:#010x} {})", what, error.code().0, error.message()))
}

//==============================================================================
/// 이름 붙이기. (디버그 도구에 보인다)
//==============================================================================
pub(crate) fn set_label(object: &ID3D12Object, label: &str) {
	let wide_label: Vec<u16> = label.encode_utf16().chain([0]).collect();
	// SAFETY: 0 으로 끝나는 글이고 부르는 동안만 읽힌다.
	unsafe {
		let _ = object.SetName(windows::core::PCWSTR(wide_label.as_ptr()));
	}
}

/// 놓기를 기다리는 것.
#[allow(dead_code)]
pub(crate) enum Retired {
	/// 자원과 그 자리. (자원을 놓은 뒤에 자리가 빈다)
	Resource(ID3D12Resource, Option<HeapLease>),
	/// 서술자 더미.
	DescriptorHeap(ID3D12DescriptorHeap),
	/// GPU 의 힙에 둔 버퍼의 한 구간. (덩어리가 무덤을 쥐므로 여기서는 덩어리를 붙들지 않는다. 서로 붙들면 장치를 버려도 자원이 남아 잃은 장치를 붙든다)
	BufferRange(Weak<BufferChunk>, usize, usize),
}

/// 무덤. (GPU 가 다 쓰기를 기다리는 것들)
#[derive(Default)]
pub(crate) struct Graveyard {
	entry_list: RefCell<Vec<(u64, Retired)>>,
}

impl Graveyard {
	//==============================================================================
	/// 넣기.
	///
	/// # 인자
	/// - `last_use_serial`: 마지막으로 쓴 차례.
	/// - `retired`: 놓을 것.
	//==============================================================================
	pub(crate) fn bury(&self, last_use_serial: u64, retired: Retired) {
		self.entry_list.borrow_mut().push((last_use_serial, retired));
	}

	//==============================================================================
	/// 기다리는 것의 수.
	//==============================================================================
	pub(crate) fn count(&self) -> usize {
		self.entry_list.borrow().len()
	}

	//==============================================================================
	/// 끝난 것 놓기. (놓다가 다시 들어오는 것도 있어, 꺼낸 뒤에 놓는다)
	//==============================================================================
	pub(crate) fn sweep(&self, completed_serial: u64) {
		loop {
			let dead_list: Vec<(u64, Retired)> = {
				let mut entry_list = self.entry_list.borrow_mut();
				if entry_list.iter().all(|(last_use_serial, _)| *last_use_serial > completed_serial) {
					return;
				}
				let (dead_list, live_list) = std::mem::take(&mut *entry_list).into_iter().partition(|(last_use_serial, _)| *last_use_serial <= completed_serial);
				*entry_list = live_list;
				dead_list
			};
			for (_, retired) in dead_list {
				if let Retired::BufferRange(chunk, start, byte_count) = &retired {
					// 덩어리를 먼저 버렸으면 돌려줄 곳이 없다.
					if let Some(chunk) = chunk.upgrade() {
						if let Some(free_ranges) = &mut *chunk.free_ranges.borrow_mut() {
							free_ranges.give(*start as u64, *byte_count as u64);
						}
					}
				}
				drop(retired);
			}
		}
	}
}

/// 덩어리의 빈 구간들. (시작 자리의 차례)
struct FreeRanges {
	range_list: Vec<(u64, u64)>,
	byte_count: u64,
}

impl FreeRanges {
	//==============================================================================
	/// 모두 빈 덩어리.
	//==============================================================================
	fn new(byte_count: u64) -> FreeRanges {
		FreeRanges { range_list: vec![(0, byte_count)], byte_count }
	}

	//==============================================================================
	/// 구간 받기. (맞는 것 가운데 가장 작은 빈 구간에서)
	//==============================================================================
	fn take(&mut self, byte_count: u64, alignment: u64) -> Option<u64> {
		let fits = |(start, free_byte_count): &(u64, u64)| start.next_multiple_of(alignment) + byte_count <= start + free_byte_count;
		let index = (0..self.range_list.len()).filter(|index| fits(&self.range_list[*index])).min_by_key(|index| self.range_list[*index].1)?;
		let (start, free_byte_count) = self.range_list.remove(index);
		let taken_start = start.next_multiple_of(alignment);
		let (taken_end, end) = (taken_start + byte_count, start + free_byte_count);
		if end > taken_end {
			self.range_list.insert(index, (taken_end, end - taken_end));
		}
		if taken_start > start {
			self.range_list.insert(index, (start, taken_start - start));
		}
		Some(taken_start)
	}

	//==============================================================================
	/// 구간 돌려주기. (앞뒤의 빈 구간과 잇는다)
	//==============================================================================
	fn give(&mut self, start: u64, byte_count: u64) {
		let index = self.range_list.partition_point(|(free_start, _)| *free_start < start);
		self.range_list.insert(index, (start, byte_count));
		if index + 1 < self.range_list.len() && start + byte_count == self.range_list[index + 1].0 {
			self.range_list[index].1 += self.range_list.remove(index + 1).1;
		}
		if index > 0 && self.range_list[index - 1].0 + self.range_list[index - 1].1 == start {
			self.range_list[index - 1].1 += self.range_list.remove(index).1;
		}
	}

	//==============================================================================
	/// 모두 비었는지.
	//==============================================================================
	fn is_empty(&self) -> bool {
		self.range_list == [(0, self.byte_count)]
	}
}

/// 버퍼 하나.
pub(crate) struct BufferChunk {
	resource: ID3D12Resource,
	pub(crate) gpu_address: u64,
	/// CPU 가 보는 자리. (GPU 의 힙이면 빈 포인터)
	contents: *mut u8,
	byte_count: usize,
	/// 마지막으로 쓴 명령의 차례.
	pub(crate) last_use_serial: Cell<u64>,
	/// 앞 명령에서의 상태와 그 앞 명령의 번호. (GPU 의 힙만, 다른 번호면 COMMON 으로 돌아와 있다)
	pub(crate) prelude_state: Cell<(D3D12_RESOURCE_STATES, u64)>,
	free_ranges: RefCell<Option<FreeRanges>>,
	graveyard: Rc<Graveyard>,
}

impl BufferChunk {
	//==============================================================================
	/// 버퍼 짓기.
	///
	/// # 인자
	/// - `device`: 장치.
	/// - `graveyard`: 버릴 때 갈 곳.
	/// - `label`: 이름.
	/// - `byte_count`: 바이트. (256 의 배수로 올린다)
	/// - `heap_type`: 힙의 갈래.
	///
	/// # 돌려줌
	/// 덩어리. 한도를 넘거나 메모리가 모자라면 까닭.
	//==============================================================================
	pub(crate) fn new(device: &ID3D12Device, graveyard: &Rc<Graveyard>, label: &str, byte_count: usize, heap_type: D3D12_HEAP_TYPE) -> Result<Rc<BufferChunk>, String> {
		if byte_count > MAXIMUM_BUFFER_BYTE_COUNT {
			return Err(format!("DirectX 12 장치: '{}' 의 버퍼 {} 바이트는 버퍼 하나의 한도 {} 바이트를 넘습니다.", label, byte_count, MAXIMUM_BUFFER_BYTE_COUNT));
		}
		let byte_count = byte_count.max(1).next_multiple_of(BUFFER_ALIGNMENT);
		let description = D3D12_RESOURCE_DESC {
			Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
			Width: byte_count as u64,
			Height: 1,
			DepthOrArraySize: 1,
			MipLevels: 1,
			Format: DXGI_FORMAT_UNKNOWN,
			SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
			Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
			..Default::default()
		};
		let state = match heap_type {
			D3D12_HEAP_TYPE_UPLOAD => D3D12_RESOURCE_STATE_GENERIC_READ,
			D3D12_HEAP_TYPE_READBACK => D3D12_RESOURCE_STATE_COPY_DEST,
			_ => D3D12_RESOURCE_STATE_COMMON,
		};
		let mut resource: Option<ID3D12Resource> = None;
		// SAFETY: 서술자는 부르는 동안 살아 있고 결과의 자리를 준다.
		let result = unsafe { device.CreateCommittedResource(&read_heap_properties(heap_type), D3D12_HEAP_FLAG_NONE, &description, state, None, &mut resource) };
		let what = format!("'{}' 의 버퍼 {} 바이트 잡기", label, byte_count);
		explain(&what, result)?;
		let resource = take_result(&what, resource)?;
		set_label(&windows::core::Interface::cast(&resource).map_err(|error| error.message())?, label);
		let mut contents: *mut c_void = std::ptr::null_mut();
		if heap_type != D3D12_HEAP_TYPE_DEFAULT {
			// 올리기 버퍼는 CPU 가 읽지 않는다고 알린다. (빈 읽기 구간)
			let read_range = D3D12_RANGE { Begin: 0, End: if heap_type == D3D12_HEAP_TYPE_READBACK { byte_count } else { 0 } };
			// SAFETY: 버퍼의 첫 하위 자원이고, 버퍼가 사는 동안 열어 둔다.
			explain(&format!("'{}' 의 버퍼 열기", label), unsafe { resource.Map(0, Some(&read_range), Some(&mut contents)) })?;
		}
		// SAFETY: 버퍼의 주소를 묻는다.
		let gpu_address = unsafe { resource.GetGPUVirtualAddress() };
		Ok(Rc::new(BufferChunk { resource, gpu_address, contents: contents.cast(), byte_count, last_use_serial: Cell::new(0), prelude_state: Cell::new((D3D12_RESOURCE_STATE_COMMON, 0)), free_ranges: RefCell::new(None), graveyard: graveyard.clone() }))
	}

	//==============================================================================
	/// 자원.
	//==============================================================================
	pub(crate) fn get_resource(&self) -> &ID3D12Resource {
		&self.resource
	}

	//==============================================================================
	/// GPU 의 힙에 있어 CPU 가 보지 못하는지.
	//==============================================================================
	pub(crate) fn is_static(&self) -> bool {
		self.contents.is_null()
	}
}

impl Drop for BufferChunk {
	//==============================================================================
	/// 버리기. (GPU 가 다 쓴 뒤에 놓는다)
	//==============================================================================
	fn drop(&mut self) {
		self.graveyard.bury(self.last_use_serial.get(), Retired::Resource(self.resource.clone(), None));
	}
}

//==============================================================================
/// 결과의 자리에서 꺼내기. (성공했는데 비어 있으면 까닭)
//==============================================================================
pub(crate) fn take_result<T>(what: &str, result: Option<T>) -> Result<T, String> {
	result.ok_or_else(|| format!("DirectX 12 장치: {} 에 성공했다면서 결과를 주지 않았습니다.", what))
}

//==============================================================================
/// 힙의 성질. (GPU 하나)
//==============================================================================
fn read_heap_properties(heap_type: D3D12_HEAP_TYPE) -> D3D12_HEAP_PROPERTIES {
	D3D12_HEAP_PROPERTIES { Type: heap_type, CreationNodeMask: 1, VisibleNodeMask: 1, ..Default::default() }
}

/// GPU 의 힙에서 잘라 쓰는 한 구간의 임자. (버리면 GPU 가 다 쓴 뒤에 구간이 빈다)
pub(crate) struct RangeLease {
	chunk: Rc<BufferChunk>,
	start: usize,
	byte_count: usize,
	last_use_serial: Cell<u64>,
}

impl Drop for RangeLease {
	//==============================================================================
	/// 구간 돌려주기.
	//==============================================================================
	fn drop(&mut self) {
		self.chunk.graveyard.bury(self.last_use_serial.get(), Retired::BufferRange(Rc::downgrade(&self.chunk), self.start, self.byte_count));
	}
}

/// 덩어리의 한 자리.
#[derive(Clone)]
pub(crate) struct BufferSlice {
	pub(crate) chunk: Rc<BufferChunk>,
	pub(crate) byte_offset: usize,
	/// 쓸 수 있는 바이트.
	pub(crate) capacity: usize,
	lease: Option<Rc<RangeLease>>,
}

impl BufferSlice {
	//==============================================================================
	/// 덩어리 하나를 통째로 쓰는 자리.
	//==============================================================================
	pub(crate) fn new_whole(chunk: Rc<BufferChunk>) -> BufferSlice {
		let capacity = chunk.byte_count;
		BufferSlice { chunk, byte_offset: 0, capacity, lease: None }
	}

	//==============================================================================
	/// GPU 가 보는 주소.
	//==============================================================================
	#[inline]
	pub(crate) fn read_address(&self) -> u64 {
		self.chunk.gpu_address + self.byte_offset as u64
	}

	//==============================================================================
	/// 바이트 쓰기. (CPU 가 보는 덩어리의, GPU 가 읽고 있지 않은 자리에만 부른다)
	//==============================================================================
	pub(crate) fn write(&self, byte_offset: usize, bytes: &[u8]) {
		assert!(!self.chunk.is_static() && byte_offset.checked_add(bytes.len()).is_some_and(|end| end <= self.capacity), "DirectX 12 장치: 버퍼 밖에 쓰려고 합니다. (자리 {}, {} 바이트, 버퍼 {} 바이트)", byte_offset, bytes.len(), self.capacity);
		// SAFETY: 위에서 본 대로 덩어리 안이고, 덩어리의 메모리는 버퍼가 사는 동안 그대로다.
		unsafe {
			std::ptr::copy_nonoverlapping(bytes.as_ptr(), self.chunk.contents.add(self.byte_offset + byte_offset), bytes.len());
		}
	}

	//==============================================================================
	/// 바이트 읽기. (CPU 가 보는 덩어리만)
	//==============================================================================
	pub(crate) fn read(&self, byte_count: usize) -> &[u8] {
		assert!(!self.chunk.is_static() && byte_count <= self.capacity, "DirectX 12 장치: 버퍼 밖을 읽으려고 합니다.");
		// SAFETY: 덩어리 안이고, 쓰는 것은 이 스레드가 이 자리를 빌리지 않은 때뿐이다. GPU 가 쓰는 자리(되읽기)는 다 쓴 뒤에 읽는다.
		unsafe { std::slice::from_raw_parts(self.chunk.contents.add(self.byte_offset), byte_count) }
	}

	//==============================================================================
	/// 이 명령에서 쓴다고 적기.
	//==============================================================================
	#[inline]
	pub(crate) fn mark_used(&self, serial: u64) {
		self.chunk.last_use_serial.set(serial);
		if let Some(lease) = &self.lease {
			lease.last_use_serial.set(serial);
		}
	}
}

/// 잘라 쓰는 올리기 덩어리의 모음.
pub(crate) struct BufferArena {
	device: ID3D12Device,
	graveyard: Rc<Graveyard>,
	label: &'static str,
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
	//==============================================================================
	pub(crate) fn new(device: ID3D12Device, graveyard: Rc<Graveyard>, label: &'static str) -> BufferArena {
		BufferArena { device, graveyard, label, current: None, cursor: 0, chunk_list: Vec::new(), large_chunk_list: Vec::new() }
	}

	//==============================================================================
	/// 자리 받기. (내용은 정해지지 않는다)
	///
	/// # 인자
	/// - `byte_count`: 바이트.
	/// - `alignment`: 시작 자리가 맞출 배수. (256 의 배수)
	/// - `serials`: 지금 모으는 명령의 차례와 GPU 가 끝낸 차례.
	///
	/// # 돌려줌
	/// 자리. 메모리가 모자라면 까닭.
	//==============================================================================
	pub(crate) fn allocate(&mut self, byte_count: usize, alignment: usize, serials: [u64; 2]) -> Result<BufferSlice, String> {
		let [serial, completed_serial] = serials;
		if byte_count > MAXIMUM_SLICE_BYTE_COUNT {
			return self.allocate_large(byte_count, serials);
		}
		let byte_offset = self.cursor.next_multiple_of(alignment);
		if let Some(chunk) = &self.current {
			if byte_offset + byte_count <= chunk.byte_count {
				self.cursor = byte_offset + byte_count;
				chunk.last_use_serial.set(serial);
				return Ok(BufferSlice { chunk: chunk.clone(), byte_offset, capacity: byte_count, lease: None });
			}
		}
		let chunk = match self.chunk_list.iter().position(|chunk| is_reusable(chunk, completed_serial)) {
			Some(chunk_index) => {
				self.chunk_list.swap_remove(chunk_index)
			}
			None => {
				BufferChunk::new(&self.device, &self.graveyard, self.label, CHUNK_BYTE_COUNT, D3D12_HEAP_TYPE_UPLOAD)?
			}
		};
		chunk.last_use_serial.set(serial);
		if let Some(full_chunk) = self.current.replace(chunk.clone()) {
			self.chunk_list.push(full_chunk);
		}
		self.cursor = byte_count;
		Ok(BufferSlice { chunk, byte_offset: 0, capacity: byte_count, lease: None })
	}

	//==============================================================================
	/// 큰 자리 받기. (버퍼 하나를 통째로, 크기가 맞는 쉬는 것이 있으면 그것을)
	//==============================================================================
	fn allocate_large(&mut self, byte_count: usize, serials: [u64; 2]) -> Result<BufferSlice, String> {
		let fitting_chunk = self.large_chunk_list.iter().filter(|chunk| (byte_count..=byte_count.saturating_mul(2)).contains(&chunk.byte_count) && is_reusable(chunk, serials[1])).min_by_key(|chunk| chunk.byte_count).cloned();
		let chunk = match fitting_chunk {
			Some(chunk) => {
				chunk
			}
			None => {
				// 조금씩 자라는 버퍼가 다시 쓰게 여유를 둔다.
				let chunk = BufferChunk::new(&self.device, &self.graveyard, self.label, byte_count.next_multiple_of(CHUNK_BYTE_COUNT / 8), D3D12_HEAP_TYPE_UPLOAD)?;
				self.large_chunk_list.push(chunk.clone());
				chunk
			}
		};
		chunk.last_use_serial.set(serials[0]);
		Ok(BufferSlice::new_whole(chunk))
	}

	//==============================================================================
	/// 바이트를 새 자리에 쓰기. (유니폼의 정렬로)
	//==============================================================================
	pub(crate) fn upload(&mut self, bytes: &[u8], serials: [u64; 2]) -> Result<BufferSlice, String> {
		let slice = self.allocate(bytes.len(), BUFFER_ALIGNMENT, serials)?;
		slice.write(0, bytes);
		Ok(slice)
	}

	//==============================================================================
	/// 덩어리의 수.
	//==============================================================================
	pub(crate) fn count_chunks(&self) -> usize {
		self.chunk_list.len() + self.large_chunk_list.len() + usize::from(self.current.is_some())
	}

	//==============================================================================
	/// 오래 쉰 덩어리 놓기. (프레임마다 부른다)
	//==============================================================================
	pub(crate) fn trim(&mut self, serials: [u64; 2]) {
		for chunk_list in [&mut self.chunk_list, &mut self.large_chunk_list] {
			chunk_list.retain(|chunk| !is_reusable(chunk, serials[1]) || chunk.last_use_serial.get() + IDLE_SERIAL_COUNT > serials[0]);
		}
	}
}

/// GPU 의 힙에 두는 버퍼의 모음.
pub(crate) struct StaticBufferArena {
	device: ID3D12Device,
	graveyard: Rc<Graveyard>,
	chunk_list: Vec<Rc<BufferChunk>>,
}

impl StaticBufferArena {
	//==============================================================================
	/// 빈 모음.
	//==============================================================================
	pub(crate) fn new(device: ID3D12Device, graveyard: Rc<Graveyard>) -> StaticBufferArena {
		StaticBufferArena { device, graveyard, chunk_list: Vec::new() }
	}

	//==============================================================================
	/// 자리 받기. (내용은 정해지지 않는다)
	///
	/// # 인자
	/// - `label`: 버퍼의 이름.
	/// - `byte_count`: 바이트.
	/// - `is_alone`: 버퍼 하나를 통째로 쓰는지. (앞 자리에서 옮겨 받을 때, 한 버퍼 안에서는 옮기지 못한다)
	//==============================================================================
	pub(crate) fn allocate(&mut self, label: &str, byte_count: usize, is_alone: bool) -> Result<BufferSlice, String> {
		if is_alone || byte_count > MAXIMUM_STATIC_SLICE_BYTE_COUNT {
			return Ok(BufferSlice::new_whole(BufferChunk::new(&self.device, &self.graveyard, label, byte_count, D3D12_HEAP_TYPE_DEFAULT)?));
		}
		let byte_count = byte_count.max(1).next_multiple_of(BUFFER_ALIGNMENT);
		for chunk in &self.chunk_list {
			if let Some(slice) = StaticBufferArena::cut(chunk, byte_count) {
				return Ok(slice);
			}
		}
		let chunk = BufferChunk::new(&self.device, &self.graveyard, "vanilla-engine 고정 버퍼", STATIC_CHUNK_BYTE_COUNT, D3D12_HEAP_TYPE_DEFAULT)?;
		*chunk.free_ranges.borrow_mut() = Some(FreeRanges::new(STATIC_CHUNK_BYTE_COUNT as u64));
		self.chunk_list.push(chunk.clone());
		StaticBufferArena::cut(&chunk, byte_count).ok_or_else(|| String::from("DirectX 12 장치: 새 버퍼에서 자리를 받지 못했습니다."))
	}

	//==============================================================================
	/// 덩어리에서 자르기.
	//==============================================================================
	fn cut(chunk: &Rc<BufferChunk>, byte_count: usize) -> Option<BufferSlice> {
		let start = chunk.free_ranges.borrow_mut().as_mut()?.take(byte_count as u64, BUFFER_ALIGNMENT as u64)? as usize;
		let lease = Rc::new(RangeLease { chunk: chunk.clone(), start, byte_count, last_use_serial: Cell::new(0) });
		Some(BufferSlice { chunk: chunk.clone(), byte_offset: start, capacity: byte_count, lease: Some(lease) })
	}

	//==============================================================================
	/// 덩어리의 수.
	//==============================================================================
	pub(crate) fn count_chunks(&self) -> usize {
		self.chunk_list.len()
	}

	//==============================================================================
	/// 빈 덩어리 놓기. (하나는 남긴다)
	//==============================================================================
	pub(crate) fn trim(&mut self) {
		let mut empty_count = 0;
		self.chunk_list.retain(|chunk| {
			let is_empty = chunk.free_ranges.borrow().as_ref().is_some_and(FreeRanges::is_empty) && Rc::strong_count(chunk) == 1;
			empty_count += usize::from(is_empty);
			!is_empty || empty_count == 1
		});
	}
}

/// 고칠 때마다 새로 받는 자리의 모음.
/// - CPU 가 바로 쓰는 덩어리의 구간을 빌려주고, 버린 구간은 GPU 가 다 쓴 뒤에 다시 쓴다. 고리 버퍼처럼 덩어리가 통째로 비기를 기다리면, 고치기를 멈춘 작은 버퍼 하나가 덩어리를 붙든다.
/// - 큰 것은 덩어리 하나를 통째로 쓴다. (BufferArena)
pub(crate) struct VersionedBufferArena {
	device: ID3D12Device,
	graveyard: Rc<Graveyard>,
	label: &'static str,
	chunk_list: Vec<Rc<BufferChunk>>,
	/// 마지막으로 자른 덩어리. (찬 덩어리를 자리마다 다시 훑지 않게 여기서부터 찾는다, 프레임마다 처음으로 돌아가 뒤의 덩어리가 쉬게 한다)
	current_index: usize,
	large_arena: BufferArena,
}

impl VersionedBufferArena {
	//==============================================================================
	/// 빈 모음.
	//==============================================================================
	pub(crate) fn new(device: ID3D12Device, graveyard: Rc<Graveyard>, label: &'static str) -> VersionedBufferArena {
		VersionedBufferArena { large_arena: BufferArena::new(device.clone(), graveyard.clone(), label), device, graveyard, label, chunk_list: Vec::new(), current_index: 0 }
	}

	//==============================================================================
	/// 자리 받기. (내용은 정해지지 않는다, 시작은 256 의 배수다)
	///
	/// # 인자
	/// - `byte_count`: 바이트.
	/// - `serials`: 지금 모으는 명령의 차례와 GPU 가 끝낸 차례.
	///
	/// # 돌려줌
	/// 자리. 메모리가 모자라면 까닭.
	//==============================================================================
	pub(crate) fn allocate(&mut self, byte_count: usize, serials: [u64; 2]) -> Result<BufferSlice, String> {
		if byte_count > MAXIMUM_SLICE_BYTE_COUNT {
			return self.large_arena.allocate(byte_count, BUFFER_ALIGNMENT, serials);
		}
		let byte_count = byte_count.max(1).next_multiple_of(BUFFER_ALIGNMENT);
		let (first_index, chunk_count) = (self.current_index, self.chunk_list.len());
		let found = (0..chunk_count).map(|step| (first_index + step) % chunk_count).find_map(|chunk_index| Some((chunk_index, StaticBufferArena::cut(&self.chunk_list[chunk_index], byte_count)?)));
		let slice = match found {
			Some((chunk_index, slice)) => {
				self.current_index = chunk_index;
				slice
			}
			None => {
				let chunk = BufferChunk::new(&self.device, &self.graveyard, self.label, CHUNK_BYTE_COUNT, D3D12_HEAP_TYPE_UPLOAD)?;
				*chunk.free_ranges.borrow_mut() = Some(FreeRanges::new(CHUNK_BYTE_COUNT as u64));
				self.chunk_list.push(chunk.clone());
				self.current_index = chunk_count;
				StaticBufferArena::cut(&chunk, byte_count).ok_or_else(|| String::from("DirectX 12 장치: 새 버퍼에서 자리를 받지 못했습니다."))?
			}
		};
		slice.mark_used(serials[0]);
		Ok(slice)
	}

	//==============================================================================
	/// 덩어리의 수.
	//==============================================================================
	pub(crate) fn count_chunks(&self) -> usize {
		self.chunk_list.len() + self.large_arena.count_chunks()
	}

	//==============================================================================
	/// 오래 쉰 덩어리 놓기. (프레임마다 부른다)
	//==============================================================================
	pub(crate) fn trim(&mut self, serials: [u64; 2]) {
		self.current_index = 0;
		self.large_arena.trim(serials);
		self.chunk_list.retain(|chunk| {
			let is_empty = chunk.free_ranges.borrow().as_ref().is_some_and(FreeRanges::is_empty) && Rc::strong_count(chunk) == 1;
			!is_empty || chunk.last_use_serial.get() + IDLE_SERIAL_COUNT > serials[0]
		});
	}
}

/// 텍스처를 나눠 담는 힙 하나.
struct HeapBlock {
	heap: ID3D12Heap,
	free_ranges: RefCell<FreeRanges>,
}

/// 힙의 한 구간의 임자. (버리면 바로 빈다, 무덤에서 GPU 가 다 쓴 뒤에 버려진다)
pub(crate) struct HeapLease {
	block: Rc<HeapBlock>,
	start: u64,
	byte_count: u64,
}

impl Drop for HeapLease {
	//==============================================================================
	/// 구간 돌려주기.
	//==============================================================================
	fn drop(&mut self) {
		self.block.free_ranges.borrow_mut().give(self.start, self.byte_count);
	}
}

/// 텍스처의 메모리.
pub(crate) struct TextureArena {
	device: ID3D12Device,
	/// 읽기만 하는 텍스처와 판에 붙이는 텍스처의 힙. (옛 GPU 는 둘을 한 힙에 섞지 못한다)
	block_list: [Vec<Rc<HeapBlock>>; 2],
}

//==============================================================================
/// 작은 텍스처의 4 KB 자리에 맞는지. (타일 열여섯 아래의 2D 한 장, 맞지 않는 것을 물으면 검사 층이 오류로 친다)
//==============================================================================
fn fits_small_alignment(description: &D3D12_RESOURCE_DESC, block_size: (u32, u32, u32)) -> bool {
	let is_plain = description.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE2D && description.Flags == D3D12_RESOURCE_FLAG_NONE && description.SampleDesc.Count == 1 && description.DepthOrArraySize == 1;
	let tile_size: Option<(u32, u32)> = match block_size.2 {
		1 => Some((64, 64)),
		2 => Some((64, 32)),
		4 => Some((32, 32)),
		8 => Some((32, 16)),
		16 => Some((16, 16)),
		_ => None,
	};
	is_plain && tile_size.is_some_and(|(tile_width, tile_height)| (description.Width as u32).div_ceil(block_size.0).div_ceil(tile_width) * description.Height.div_ceil(block_size.1).div_ceil(tile_height) <= 16)
}

impl TextureArena {
	//==============================================================================
	/// 빈 모음.
	//==============================================================================
	pub(crate) fn new(device: ID3D12Device) -> TextureArena {
		TextureArena { device, block_list: [Vec::new(), Vec::new()] }
	}

	//==============================================================================
	/// 텍스처 자원 짓기.
	///
	/// # 인자
	/// - `label`: 이름.
	/// - `description`: 자원의 서술자.
	/// - `block_size`: 형식의 블록 하나의 가로, 세로, 바이트.
	/// - `state`: 처음 상태.
	/// - `clear_value`: 자주 비우는 값. (판에 붙이는 것만)
	///
	/// # 돌려줌
	/// 자원과 그 자리. (힙 하나를 통째로 쓰면 None) 메모리가 모자라면 까닭.
	//==============================================================================
	pub(crate) fn create(&mut self, label: &str, description: &D3D12_RESOURCE_DESC, block_size: (u32, u32, u32), state: D3D12_RESOURCE_STATES, clear_value: Option<&D3D12_CLEAR_VALUE>) -> Result<(ID3D12Resource, Option<HeapLease>), String> {
		let mut description = *description;
		let clear_value = clear_value.map(|clear_value| clear_value as *const D3D12_CLEAR_VALUE);
		let mut resource: Option<ID3D12Resource> = None;
		let what = format!("'{}' 의 텍스처 {} x {} x {} (단계 {}, 표본 {}) 잡기", label, description.Width, description.Height, description.DepthOrArraySize, description.MipLevels, description.SampleDesc.Count);
		if fits_small_alignment(&description, block_size) {
			description.Alignment = u64::from(D3D12_SMALL_RESOURCE_PLACEMENT_ALIGNMENT);
		}
		// SAFETY: 서술자는 부르는 동안 살아 있다.
		let mut information = unsafe { self.device.GetResourceAllocationInfo(0, &[description]) };
		if description.Alignment != 0 && information.Alignment != description.Alignment {
			description.Alignment = 0;
			// SAFETY: 위와 같다.
			information = unsafe { self.device.GetResourceAllocationInfo(0, &[description]) };
		}
		if information.SizeInBytes == u64::MAX {
			return Err(format!("DirectX 12 장치: {} 를 받지 않는 GPU 입니다.", what));
		}
		let is_placed = information.SizeInBytes <= MAXIMUM_PLACED_BYTE_COUNT && description.SampleDesc.Count == 1;
		let lease = if is_placed { Some(self.lease(&description, information)?) } else { None };
		// SAFETY: 서술자와 힙은 부르는 동안 살아 있고, 구간은 힙 안이다.
		let result = unsafe {
			match &lease {
				Some(lease) => self.device.CreatePlacedResource(&lease.block.heap, lease.start, &description, state, clear_value, &mut resource),
				None => self.device.CreateCommittedResource(&read_heap_properties(D3D12_HEAP_TYPE_DEFAULT), D3D12_HEAP_FLAG_NONE, &description, state, clear_value, &mut resource),
			}
		};
		explain(&what, result)?;
		let resource = take_result(&what, resource)?;
		set_label(&windows::core::Interface::cast(&resource).map_err(|error| error.message())?, label);
		Ok((resource, lease))
	}

	//==============================================================================
	/// 힙에서 구간 받기. (없으면 힙을 하나 더 받는다)
	//==============================================================================
	fn lease(&mut self, description: &D3D12_RESOURCE_DESC, information: D3D12_RESOURCE_ALLOCATION_INFO) -> Result<HeapLease, String> {
		let is_target = description.Flags.0 & (D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET.0 | D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL.0) != 0;
		let block_list = &mut self.block_list[usize::from(is_target)];
		let cut = |block: &Rc<HeapBlock>| block.free_ranges.borrow_mut().take(information.SizeInBytes, information.Alignment).map(|start| HeapLease { block: block.clone(), start, byte_count: information.SizeInBytes });
		if let Some(lease) = block_list.iter().find_map(cut) {
			return Ok(lease);
		}
		let heap_description = D3D12_HEAP_DESC {
			SizeInBytes: TEXTURE_HEAP_BYTE_COUNT,
			Properties: read_heap_properties(D3D12_HEAP_TYPE_DEFAULT),
			Alignment: u64::from(D3D12_DEFAULT_RESOURCE_PLACEMENT_ALIGNMENT),
			Flags: if is_target { D3D12_HEAP_FLAG_ALLOW_ONLY_RT_DS_TEXTURES } else { D3D12_HEAP_FLAG_ALLOW_ONLY_NON_RT_DS_TEXTURES },
		};
		let mut heap: Option<ID3D12Heap> = None;
		// SAFETY: 서술자는 부르는 동안 살아 있고 결과의 자리를 준다.
		explain("텍스처의 힙 잡기", unsafe { self.device.CreateHeap(&heap_description, &mut heap) })?;
		let heap = take_result("텍스처의 힙 잡기", heap)?;
		let block = Rc::new(HeapBlock { heap, free_ranges: RefCell::new(FreeRanges::new(TEXTURE_HEAP_BYTE_COUNT)) });
		block_list.push(block.clone());
		cut(&block).ok_or_else(|| String::from("DirectX 12 장치: 새 힙에서 자리를 받지 못했습니다."))
	}

	//==============================================================================
	/// 힙의 수.
	//==============================================================================
	pub(crate) fn count_blocks(&self) -> usize {
		self.block_list.iter().map(Vec::len).sum()
	}

	//==============================================================================
	/// 빈 힙 놓기. (갈래마다 하나는 남긴다)
	//==============================================================================
	pub(crate) fn trim(&mut self) {
		for block_list in &mut self.block_list {
			let mut empty_count = 0;
			block_list.retain(|block| {
				let is_empty = Rc::strong_count(block) == 1 && block.free_ranges.borrow().is_empty();
				empty_count += usize::from(is_empty);
				!is_empty || empty_count == 1
			});
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	//==============================================================================
	/// 구간을 받고 돌려주면 하나로 다시 이어진다.
	//==============================================================================
	#[test]
	fn free_ranges_join_again() {
		let mut free_ranges = FreeRanges::new(1024);
		let first = free_ranges.take(100, 256).expect("자리");
		let second = free_ranges.take(300, 256).expect("자리");
		let third = free_ranges.take(200, 256).expect("자리");
		assert_eq!([first, second, third], [0, 256, 768]);
		// 정렬하고 남은 틈에 작은 것이 들어간다.
		assert_eq!(free_ranges.take(40, 4), Some(968));
		assert_eq!(free_ranges.take(600, 1), None);
		free_ranges.give(256, 300);
		free_ranges.give(0, 100);
		free_ranges.give(968, 40);
		assert!(!free_ranges.is_empty());
		free_ranges.give(768, 200);
		assert!(free_ranges.is_empty());
	}
}
