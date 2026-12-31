//==============================================================================
//! 메모리. (GPU 의 메모리 나누기, 버퍼의 자리, GPU 가 다 쓴 뒤에 놓기)
//! - 드라이버가 받는 메모리의 수에는 한도가 있어(4096 까지는 보장한다) 큰 덩어리(MemoryBlock)로 받아 나눠 쓴다. 이미지와 버퍼는 서로 가까이 두지 못하는 GPU 가 있어 덩어리를 가른다. (bufferImageGranularity)
//! - 자주 고치는 것(유니폼, 프레임마다의 정점, 올릴 바이트)은 CPU 가 바로 쓰는 메모리의 버퍼에서 잘라 쓴다.
//! - 거의 고치지 않는 정점과 색인은 GPU 의 메모리의 버퍼에서 잘라 쓴다. 쓰기는 앞 명령에서 옮긴다. (commands.rs)
//! - 명령은 물건을 붙들지 않는다. 그래서 버린 것은 무덤(Graveyard)에 마지막으로 쓴 차례와 함께 넣고, GPU 가 그 차례를 끝낸 뒤에 놓는다.
//==============================================================================
use crate::gpu::{explain, Gpu};
use ash::vk;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use vanilla_backendshared::FreeRanges;

/// 잘라 쓰는 올리기 버퍼의 바이트.
const CHUNK_BYTE_COUNT: usize = 512 * 1024;
/// 잘라 쓰는 것의 한도. (넘으면 버퍼 하나를 통째로 쓴다)
const MAXIMUM_SLICE_BYTE_COUNT: usize = 64 * 1024;
/// 쉰 버퍼를 놓기까지의 차례. (이만큼 명령을 내는 동안 쓰지 않으면 놓는다)
const IDLE_SERIAL_COUNT: u64 = 240;
/// 버퍼 안의 자리가 맞출 배수. (유니폼 버퍼의 자리의 배수는 어느 GPU 나 256 을 넘지 않는다. 어느 버퍼든 유니폼으로 걸 수 있게 모두 이것에 맞춘다)
pub(crate) const BUFFER_ALIGNMENT: usize = 256;
/// GPU 의 메모리에 두는 버퍼의 덩어리. (바이트)
const STATIC_CHUNK_BYTE_COUNT: usize = 4 * 1024 * 1024;
/// GPU 의 메모리에서 잘라 쓰는 버퍼의 한도. (넘으면 버퍼 하나를 통째로 쓴다)
const MAXIMUM_STATIC_SLICE_BYTE_COUNT: usize = 1024 * 1024;
/// 버퍼 하나의 한도. (바이트)
const MAXIMUM_BUFFER_BYTE_COUNT: usize = 2048 * 1024 * 1024;
/// GPU 의 메모리 덩어리의 바이트.
const LOCAL_BLOCK_BYTE_COUNT: u64 = 32 * 1024 * 1024;
/// CPU 가 보는 메모리 덩어리의 바이트.
const HOST_BLOCK_BYTE_COUNT: u64 = 8 * 1024 * 1024;

/// 메모리의 갈래.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum MemoryKind {
	/// GPU 만 본다.
	Local,
	/// CPU 가 쓰고 GPU 가 읽는다.
	Upload,
	/// GPU 가 쓰고 CPU 가 읽는다.
	Readback,
}

/// 메모리 덩어리 하나. (CPU 가 보는 것은 사는 동안 열어 둔다)
struct MemoryBlock {
	gpu: Arc<Gpu>,
	memory: vk::DeviceMemory,
	contents: *mut u8,
	free_ranges: RefCell<FreeRanges>,
}

impl Drop for MemoryBlock {
	//==============================================================================
	/// 버리기. (여기에 묶인 것은 모두 먼저 버렸다)
	//==============================================================================
	fn drop(&mut self) {
		// SAFETY: 이 장치의 메모리를 한 번 놓는다. 열어 둔 것은 함께 닫힌다.
		unsafe {
			self.gpu.device.free_memory(self.memory, None);
		}
	}
}

/// 덩어리의 한 구간의 임자. (버리면 바로 빈다, 무덤에서 GPU 가 다 쓴 뒤에 버려진다)
pub(crate) struct MemoryLease {
	block: Rc<MemoryBlock>,
	start: u64,
	byte_count: u64,
}

impl MemoryLease {
	//==============================================================================
	/// 메모리와 그 안의 자리.
	//==============================================================================
	pub(crate) fn read_place(&self) -> (vk::DeviceMemory, u64) {
		(self.block.memory, self.start)
	}

	//==============================================================================
	/// CPU 가 보는 자리. (GPU 만 보는 메모리면 빈 포인터)
	//==============================================================================
	fn read_contents(&self) -> *mut u8 {
		if self.block.contents.is_null() {
			return std::ptr::null_mut();
		}
		// SAFETY: 구간은 덩어리 안이다.
		unsafe { self.block.contents.add(self.start as usize) }
	}
}

impl Drop for MemoryLease {
	//==============================================================================
	/// 구간 돌려주기.
	//==============================================================================
	fn drop(&mut self) {
		self.block.free_ranges.borrow_mut().give(self.start, self.byte_count);
	}
}

/// 메모리를 나누는 것.
pub(crate) struct MemoryArena {
	gpu: Arc<Gpu>,
	/// (메모리의 타입, 이미지인지) 마다의 덩어리.
	block_table: RefCell<HashMap<(u32, bool), Vec<Rc<MemoryBlock>>>>,
}

impl MemoryArena {
	//==============================================================================
	/// 빈 것.
	//==============================================================================
	pub(crate) fn new(gpu: Arc<Gpu>) -> MemoryArena {
		MemoryArena { gpu, block_table: RefCell::default() }
	}

	//==============================================================================
	/// 쓸 수 있는 메모리의 타입들. (바라는 성질이 모두 있는 것이 앞이고, 모자란 것이 뒤다)
	/// - 드라이버가 빠른 것부터 놓으므로 차례를 지킨다. 특별한 기능을 켜야 하는 타입(보호 메모리, 제조사의 것)과 타일 안에만 사는 메모리는 뺀다.
	//==============================================================================
	fn list_types(&self, type_bits: u32, kind: MemoryKind) -> Vec<u32> {
		use vk::MemoryPropertyFlags as Flags;
		let plain_flags = Flags::DEVICE_LOCAL | Flags::HOST_VISIBLE | Flags::HOST_COHERENT | Flags::HOST_CACHED;
		let (wanted, required) = match kind {
			MemoryKind::Local => (Flags::DEVICE_LOCAL, Flags::empty()),
			MemoryKind::Upload => (Flags::HOST_VISIBLE | Flags::HOST_COHERENT, Flags::HOST_VISIBLE | Flags::HOST_COHERENT),
			MemoryKind::Readback => (Flags::HOST_VISIBLE | Flags::HOST_COHERENT | Flags::HOST_CACHED, Flags::HOST_VISIBLE | Flags::HOST_COHERENT),
		};
		let usable_list = self.gpu.memory_properties.memory_types_as_slice().iter().enumerate().filter(|(index, memory_type)| type_bits & 1 << index != 0 && plain_flags.contains(memory_type.property_flags) && memory_type.property_flags.contains(required));
		let (mut wanted_list, other_list): (Vec<_>, Vec<_>) = usable_list.partition(|(_, memory_type)| memory_type.property_flags.contains(wanted));
		wanted_list.extend(other_list);
		wanted_list.into_iter().map(|(index, _)| index as u32).collect()
	}

	//==============================================================================
	/// 구간 받기.
	///
	/// # 인자
	/// - `what`: 무엇을 잡는지. (까닭의 글에 든다)
	/// - `requirements`: 드라이버가 알려 준 크기와 배수와 타입.
	/// - `kind`: 메모리의 갈래.
	/// - `is_image`: 이미지에 쓰는지.
	///
	/// # 돌려줌
	/// 구간. 메모리가 모자라면 까닭.
	//==============================================================================
	pub(crate) fn allocate(&self, what: &str, requirements: &vk::MemoryRequirements, kind: MemoryKind, is_image: bool) -> Result<MemoryLease, String> {
		let mut last_error = vk::Result::ERROR_OUT_OF_DEVICE_MEMORY;
		for type_index in self.list_types(requirements.memory_type_bits, kind) {
			match self.allocate_from(type_index, requirements, kind, is_image) {
				Ok(lease) => {
					return Ok(lease);
				}
				Err(error) => {
					last_error = error;
				}
			}
		}
		explain(&format!("{} 에 쓸 메모리 {} 바이트 받기", what, requirements.size), Err(last_error))
	}

	//==============================================================================
	/// 한 타입의 메모리에서 구간 받기. (작은 것은 덩어리에서 자르고, 큰 것은 메모리 하나를 통째로 쓴다)
	//==============================================================================
	fn allocate_from(&self, type_index: u32, requirements: &vk::MemoryRequirements, kind: MemoryKind, is_image: bool) -> Result<MemoryLease, vk::Result> {
		let memory_type = self.gpu.memory_properties.memory_types[type_index as usize];
		let heap_byte_count = self.gpu.memory_properties.memory_heaps[memory_type.heap_index as usize].size;
		let block_byte_count = if kind == MemoryKind::Local { LOCAL_BLOCK_BYTE_COUNT } else { HOST_BLOCK_BYTE_COUNT }.min((heap_byte_count / 8).next_multiple_of(1024 * 1024));
		if requirements.size > block_byte_count / 4 {
			let block = self.create_block(type_index, requirements.size, kind)?;
			let start = block.free_ranges.borrow_mut().take(requirements.size, 1).unwrap_or(0);
			return Ok(MemoryLease { block, start, byte_count: requirements.size });
		}
		let mut block_table = self.block_table.borrow_mut();
		let block_list = block_table.entry((type_index, is_image)).or_default();
		let cut = |block: &Rc<MemoryBlock>| block.free_ranges.borrow_mut().take(requirements.size, requirements.alignment.max(1)).map(|start| MemoryLease { block: block.clone(), start, byte_count: requirements.size });
		if let Some(lease) = block_list.iter().find_map(cut) {
			return Ok(lease);
		}
		let block = self.create_block(type_index, block_byte_count, kind)?;
		block_list.push(block.clone());
		cut(&block).ok_or(vk::Result::ERROR_OUT_OF_DEVICE_MEMORY)
	}

	//==============================================================================
	/// 메모리 덩어리 하나 받기.
	//==============================================================================
	fn create_block(&self, type_index: u32, byte_count: u64, kind: MemoryKind) -> Result<Rc<MemoryBlock>, vk::Result> {
		let device = &self.gpu.device;
		// SAFETY: 이 장치의 메모리이고, 여는 데 실패하면 바로 놓는다.
		unsafe {
			let memory = device.allocate_memory(&vk::MemoryAllocateInfo::default().allocation_size(byte_count).memory_type_index(type_index), None)?;
			let mut contents = std::ptr::null_mut();
			if kind != MemoryKind::Local {
				contents = device.map_memory(memory, 0, vk::WHOLE_SIZE, vk::MemoryMapFlags::empty()).inspect_err(|_| device.free_memory(memory, None))?.cast();
			}
			Ok(Rc::new(MemoryBlock { gpu: self.gpu.clone(), memory, contents, free_ranges: RefCell::new(FreeRanges::new(byte_count)) }))
		}
	}

	//==============================================================================
	/// 나눠 쓰는 덩어리의 수.
	//==============================================================================
	pub(crate) fn count_blocks(&self) -> usize {
		self.block_table.borrow().values().map(Vec::len).sum()
	}

	//==============================================================================
	/// 빈 덩어리 놓기. (갈래마다 하나는 남긴다)
	//==============================================================================
	pub(crate) fn trim(&self) {
		for block_list in self.block_table.borrow_mut().values_mut() {
			let mut empty_count = 0;
			block_list.retain(|block| {
				let is_empty = Rc::strong_count(block) == 1 && block.free_ranges.borrow().is_empty();
				empty_count += usize::from(is_empty);
				!is_empty || empty_count == 1
			});
		}
	}
}

/// 놓기를 기다리는 것.
pub(crate) enum Retired {
	/// 이미지와 그 자리.
	Image(vk::Image, MemoryLease),
	/// 이미지의 보기.
	View(vk::ImageView),
	/// 버퍼와 그 자리.
	Buffer(vk::Buffer, MemoryLease),
	/// GPU 의 메모리에 둔 버퍼의 한 구간.
	BufferRange(Rc<BufferChunk>, usize, usize),
	/// 판에 붙은 것의 묶음.
	Framebuffer(vk::Framebuffer),
}

/// 무덤의 문지기. (장치의 맨 뒤에 두어, 자원을 모두 놓은 뒤에 무덤을 비운다)
/// - 버퍼의 구간은 버퍼를 쥔 채로 무덤에 들고 그 버퍼는 무덤을 쥔다. 비우지 않으면 서로 쥐어 끝까지 남는다.
pub(crate) struct GraveyardCloser(pub(crate) Rc<Graveyard>);

impl Drop for GraveyardCloser {
	//==============================================================================
	/// 모두 놓기. (GPU 가 쉰 뒤에)
	//==============================================================================
	fn drop(&mut self) {
		self.0.sweep(u64::MAX);
	}
}

/// 무덤. (GPU 가 다 쓰기를 기다리는 것들)
pub(crate) struct Graveyard {
	gpu: Arc<Gpu>,
	entry_list: RefCell<Vec<(u64, Retired)>>,
}

impl Graveyard {
	//==============================================================================
	/// 빈 무덤.
	//==============================================================================
	pub(crate) fn new(gpu: Arc<Gpu>) -> Graveyard {
		Graveyard { gpu, entry_list: RefCell::default() }
	}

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
	/// 끝난 것 놓기. (넣은 차례대로, 놓다가 다시 들어오는 것도 있어 꺼낸 뒤에 놓는다)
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
				self.destroy(retired);
			}
		}
	}

	//==============================================================================
	/// 하나 놓기.
	//==============================================================================
	fn destroy(&self, retired: Retired) {
		let device = &self.gpu.device;
		// SAFETY: GPU 가 다 썼고, 이것을 쥔 것이 없다. 물건을 먼저 놓고 자리를 비운다.
		unsafe {
			match retired {
				Retired::Image(image, lease) => {
					device.destroy_image(image, None);
					drop(lease);
				}
				Retired::View(view) => {
					device.destroy_image_view(view, None);
				}
				Retired::Buffer(buffer, lease) => {
					device.destroy_buffer(buffer, None);
					drop(lease);
				}
				Retired::BufferRange(chunk, start, byte_count) => {
					if let Some(free_ranges) = &mut *chunk.free_ranges.borrow_mut() {
						free_ranges.give(start as u64, byte_count as u64);
					}
				}
				Retired::Framebuffer(framebuffer) => {
					device.destroy_framebuffer(framebuffer, None);
				}
			}
		}
	}
}

/// 버퍼 하나를 짓는 데 드는 것.
#[derive(Clone)]
pub(crate) struct BufferSource {
	pub(crate) gpu: Arc<Gpu>,
	pub(crate) memory: Rc<MemoryArena>,
	pub(crate) graveyard: Rc<Graveyard>,
	/// 다음 버퍼의 번호. (서술자의 기억이 지운 버퍼와 새 버퍼를 가른다)
	next_number: Rc<Cell<u32>>,
}

impl BufferSource {
	//==============================================================================
	/// 생성.
	//==============================================================================
	pub(crate) fn new(gpu: Arc<Gpu>, memory: Rc<MemoryArena>, graveyard: Rc<Graveyard>) -> BufferSource {
		BufferSource { gpu, memory, graveyard, next_number: Rc::new(Cell::new(1)) }
	}
}

/// 버퍼 하나.
pub(crate) struct BufferChunk {
	pub(crate) buffer: vk::Buffer,
	/// 겹치지 않는 번호. (지운 번호를 다시 쓰지 않는다)
	pub(crate) number: u32,
	lease: Cell<Option<MemoryLease>>,
	/// CPU 가 보는 자리. (GPU 의 메모리면 빈 포인터)
	contents: *mut u8,
	pub(crate) byte_count: usize,
	/// 마지막으로 쓴 명령의 차례.
	pub(crate) last_use_serial: Cell<u64>,
	free_ranges: RefCell<Option<FreeRanges>>,
	graveyard: Rc<Graveyard>,
}

impl BufferChunk {
	//==============================================================================
	/// 버퍼 짓기.
	///
	/// # 인자
	/// - `source`: 버퍼를 짓는 데 드는 것.
	/// - `label`: 이름.
	/// - `byte_count`: 바이트. (256 의 배수로 올린다)
	/// - `kind`: 메모리의 갈래.
	///
	/// # 돌려줌
	/// 버퍼. 한도를 넘거나 메모리가 모자라면 까닭.
	//==============================================================================
	pub(crate) fn new(source: &BufferSource, label: &str, byte_count: usize, kind: MemoryKind) -> Result<Rc<BufferChunk>, String> {
		if byte_count > MAXIMUM_BUFFER_BYTE_COUNT {
			return Err(format!("Vulkan 장치: '{}' 의 버퍼 {} 바이트는 버퍼 하나의 한도 {} 바이트를 넘습니다.", label, byte_count, MAXIMUM_BUFFER_BYTE_COUNT));
		}
		let byte_count = byte_count.max(1).next_multiple_of(BUFFER_ALIGNMENT);
		let copied = vk::BufferUsageFlags::TRANSFER_SRC | vk::BufferUsageFlags::TRANSFER_DST;
		// 정점으로 올린 것을 색인이나 유니폼으로도 걸 수 있다. (GL 처럼)
		let usage = if kind == MemoryKind::Readback { copied } else { copied | vk::BufferUsageFlags::VERTEX_BUFFER | vk::BufferUsageFlags::INDEX_BUFFER | vk::BufferUsageFlags::UNIFORM_BUFFER };
		let what = format!("'{}' 의 버퍼 {} 바이트", label, byte_count);
		let device = &source.gpu.device;
		// SAFETY: 이 장치의 버퍼이고, 메모리를 묶지 못하면 바로 버린다.
		let (buffer, lease) = unsafe {
			let buffer = explain(&format!("{} 짓기", what), device.create_buffer(&vk::BufferCreateInfo::default().size(byte_count as u64).usage(usage).sharing_mode(vk::SharingMode::EXCLUSIVE), None))?;
			let lease = source.memory.allocate(&what, &device.get_buffer_memory_requirements(buffer), kind, false).and_then(|lease| {
				let (memory, start) = lease.read_place();
				explain(&format!("{} 에 메모리 묶기", what), device.bind_buffer_memory(buffer, memory, start))?;
				Ok(lease)
			});
			(buffer, lease.inspect_err(|_| device.destroy_buffer(buffer, None))?)
		};
		source.gpu.set_label(buffer, label);
		let number = source.next_number.get();
		source.next_number.set(number.wrapping_add(1).max(1));
		// 내장 GPU 는 GPU 의 메모리도 CPU 에 보인다. 그래도 바로 읽고 쓰지 않는다. 내용은 앞 명령이 옮기므로, 아직 옮기지 않은 것을 읽게 된다.
		let contents = if kind == MemoryKind::Local { std::ptr::null_mut() } else { lease.read_contents() };
		Ok(Rc::new(BufferChunk { buffer, number, contents, lease: Cell::new(Some(lease)), byte_count, last_use_serial: Cell::new(0), free_ranges: RefCell::new(None), graveyard: source.graveyard.clone() }))
	}

	//==============================================================================
	/// GPU 의 메모리에 있어 명령으로만 읽고 쓰는지. (어느 기계에서나 같다)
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
		if let Some(lease) = self.lease.take() {
			self.graveyard.bury(self.last_use_serial.get(), Retired::Buffer(self.buffer, lease));
		}
	}
}

/// GPU 의 메모리에서 잘라 쓰는 한 구간의 임자. (버리면 GPU 가 다 쓴 뒤에 구간이 빈다)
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
		self.chunk.graveyard.bury(self.last_use_serial.get(), Retired::BufferRange(self.chunk.clone(), self.start, self.byte_count));
	}
}

/// 버퍼의 한 자리.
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
	/// 버퍼 하나를 통째로 쓰는 자리.
	//==============================================================================
	pub(crate) fn new_whole(chunk: Rc<BufferChunk>) -> BufferSlice {
		let capacity = chunk.byte_count;
		BufferSlice { chunk, byte_offset: 0, capacity, lease: None }
	}

	//==============================================================================
	/// 바이트 쓰기. (CPU 가 보는 버퍼의, GPU 가 읽고 있지 않은 자리에만 부른다)
	//==============================================================================
	pub(crate) fn write(&self, byte_offset: usize, bytes: &[u8]) {
		assert!(!self.chunk.is_static() && byte_offset.checked_add(bytes.len()).is_some_and(|end| end <= self.capacity), "Vulkan 장치: 버퍼 밖에 쓰려고 합니다. (자리 {}, {} 바이트, 버퍼 {} 바이트)", byte_offset, bytes.len(), self.capacity);
		// SAFETY: 위에서 본 대로 버퍼 안이고, 메모리는 버퍼가 사는 동안 열려 있다.
		unsafe {
			std::ptr::copy_nonoverlapping(bytes.as_ptr(), self.chunk.contents.add(self.byte_offset + byte_offset), bytes.len());
		}
	}

	//==============================================================================
	/// 바이트 읽기. (CPU 가 보는 버퍼만)
	//==============================================================================
	pub(crate) fn read(&self, byte_count: usize) -> &[u8] {
		assert!(!self.chunk.is_static() && byte_count <= self.capacity, "Vulkan 장치: 버퍼 밖을 읽으려고 합니다.");
		// SAFETY: 버퍼 안이고, 쓰는 것은 이 스레드가 이 자리를 빌리지 않은 때뿐이다. GPU 가 쓰는 자리(되읽기)는 다 쓴 뒤에 읽는다.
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

/// 잘라 쓰는 올리기 버퍼의 모음.
pub(crate) struct BufferArena {
	source: BufferSource,
	label: &'static str,
	/// 자르는 중인 버퍼와 다음 자리.
	current: Option<Rc<BufferChunk>>,
	cursor: usize,
	/// 다 자른 버퍼.
	chunk_list: Vec<Rc<BufferChunk>>,
	/// 통째로 쓰는 큰 버퍼.
	large_chunk_list: Vec<Rc<BufferChunk>>,
}

//==============================================================================
/// 다시 써도 되는 버퍼인지. (쥔 쪽이 이 목록뿐이고 GPU 가 다 썼다)
//==============================================================================
fn is_reusable(chunk: &Rc<BufferChunk>, completed_serial: u64) -> bool {
	Rc::strong_count(chunk) == 1 && chunk.last_use_serial.get() <= completed_serial
}

impl BufferArena {
	//==============================================================================
	/// 빈 모음.
	//==============================================================================
	pub(crate) fn new(source: BufferSource, label: &'static str) -> BufferArena {
		BufferArena { source, label, current: None, cursor: 0, chunk_list: Vec::new(), large_chunk_list: Vec::new() }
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
		let [serial, completed_serial] = serials;
		if byte_count > MAXIMUM_SLICE_BYTE_COUNT {
			return self.allocate_large(byte_count, serials);
		}
		let byte_offset = self.cursor.next_multiple_of(BUFFER_ALIGNMENT);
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
				BufferChunk::new(&self.source, self.label, CHUNK_BYTE_COUNT, MemoryKind::Upload)?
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
				let chunk = BufferChunk::new(&self.source, self.label, byte_count.next_multiple_of(CHUNK_BYTE_COUNT / 8), MemoryKind::Upload)?;
				self.large_chunk_list.push(chunk.clone());
				chunk
			}
		};
		chunk.last_use_serial.set(serials[0]);
		Ok(BufferSlice::new_whole(chunk))
	}

	//==============================================================================
	/// 바이트를 새 자리에 쓰기.
	//==============================================================================
	pub(crate) fn upload(&mut self, bytes: &[u8], serials: [u64; 2]) -> Result<BufferSlice, String> {
		let slice = self.allocate(bytes.len(), serials)?;
		slice.write(0, bytes);
		Ok(slice)
	}

	//==============================================================================
	/// 버퍼의 수.
	//==============================================================================
	pub(crate) fn count_chunks(&self) -> usize {
		self.chunk_list.len() + self.large_chunk_list.len() + usize::from(self.current.is_some())
	}

	//==============================================================================
	/// 오래 쉰 버퍼 놓기. (프레임마다 부른다)
	//==============================================================================
	pub(crate) fn trim(&mut self, serials: [u64; 2]) {
		for chunk_list in [&mut self.chunk_list, &mut self.large_chunk_list] {
			chunk_list.retain(|chunk| !is_reusable(chunk, serials[1]) || chunk.last_use_serial.get() + IDLE_SERIAL_COUNT > serials[0]);
		}
	}
}

/// 고칠 때마다 새로 받는 자리의 모음.
/// - CPU 가 바로 쓰는 덩어리의 구간을 빌려주고, 버린 구간은 GPU 가 다 쓴 뒤에 다시 쓴다. 고리 버퍼처럼 덩어리가 통째로 비기를 기다리면, 고치기를 멈춘 작은 버퍼 하나가 덩어리를 붙든다.
/// - 큰 것은 버퍼 하나를 통째로 쓴다. (BufferArena)
pub(crate) struct VersionedBufferArena {
	source: BufferSource,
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
	pub(crate) fn new(source: BufferSource, label: &'static str) -> VersionedBufferArena {
		VersionedBufferArena { large_arena: BufferArena::new(source.clone(), label), source, label, chunk_list: Vec::new(), current_index: 0 }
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
			return self.large_arena.allocate(byte_count, serials);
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
				let chunk = BufferChunk::new(&self.source, self.label, CHUNK_BYTE_COUNT, MemoryKind::Upload)?;
				*chunk.free_ranges.borrow_mut() = Some(FreeRanges::new(CHUNK_BYTE_COUNT as u64));
				self.chunk_list.push(chunk.clone());
				self.current_index = chunk_count;
				StaticBufferArena::cut(&chunk, byte_count).ok_or_else(|| String::from("Vulkan 장치: 새 버퍼에서 자리를 받지 못했습니다."))?
			}
		};
		slice.mark_used(serials[0]);
		Ok(slice)
	}

	//==============================================================================
	/// 버퍼의 수.
	//==============================================================================
	pub(crate) fn count_chunks(&self) -> usize {
		self.chunk_list.len() + self.large_arena.count_chunks()
	}

	//==============================================================================
	/// 오래 쉰 버퍼 놓기. (프레임마다 부른다)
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

/// GPU 의 메모리에 두는 버퍼의 모음.
pub(crate) struct StaticBufferArena {
	source: BufferSource,
	chunk_list: Vec<Rc<BufferChunk>>,
}

impl StaticBufferArena {
	//==============================================================================
	/// 빈 모음.
	//==============================================================================
	pub(crate) fn new(source: BufferSource) -> StaticBufferArena {
		StaticBufferArena { source, chunk_list: Vec::new() }
	}

	//==============================================================================
	/// 자리 받기. (내용은 정해지지 않는다)
	///
	/// # 인자
	/// - `label`: 버퍼의 이름.
	/// - `byte_count`: 바이트.
	//==============================================================================
	pub(crate) fn allocate(&mut self, label: &str, byte_count: usize) -> Result<BufferSlice, String> {
		if byte_count > MAXIMUM_STATIC_SLICE_BYTE_COUNT {
			return Ok(BufferSlice::new_whole(BufferChunk::new(&self.source, label, byte_count, MemoryKind::Local)?));
		}
		let byte_count = byte_count.max(1).next_multiple_of(BUFFER_ALIGNMENT);
		for chunk in &self.chunk_list {
			if let Some(slice) = StaticBufferArena::cut(chunk, byte_count) {
				return Ok(slice);
			}
		}
		let chunk = BufferChunk::new(&self.source, "vanilla-engine 고정 버퍼", STATIC_CHUNK_BYTE_COUNT, MemoryKind::Local)?;
		*chunk.free_ranges.borrow_mut() = Some(FreeRanges::new(STATIC_CHUNK_BYTE_COUNT as u64));
		self.chunk_list.push(chunk.clone());
		StaticBufferArena::cut(&chunk, byte_count).ok_or_else(|| String::from("Vulkan 장치: 새 버퍼에서 자리를 받지 못했습니다."))
	}

	//==============================================================================
	/// 버퍼에서 자르기.
	//==============================================================================
	fn cut(chunk: &Rc<BufferChunk>, byte_count: usize) -> Option<BufferSlice> {
		let start = chunk.free_ranges.borrow_mut().as_mut()?.take(byte_count as u64, BUFFER_ALIGNMENT as u64)? as usize;
		let lease = Rc::new(RangeLease { chunk: chunk.clone(), start, byte_count, last_use_serial: Cell::new(0) });
		Some(BufferSlice { chunk: chunk.clone(), byte_offset: start, capacity: byte_count, lease: Some(lease) })
	}

	//==============================================================================
	/// 버퍼의 수.
	//==============================================================================
	pub(crate) fn count_chunks(&self) -> usize {
		self.chunk_list.len()
	}

	//==============================================================================
	/// 빈 버퍼 놓기. (하나는 남긴다)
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
