//==============================================================================
//! 서술자. (보기를 지어 두는 곳, 셰이더가 보는 더미)
//! - 보기는 지을 때 CPU 만 보는 더미에 한 번 적는다. 그리기 앞에는 그것을 셰이더가 보는 더미의 표로 옮겨 적기만 한다.
//! - 셰이더가 보는 텍스처의 더미는 고리다. 칸을 도막(segment)으로 나눠 앞으로만 쓰고, GPU 가 그 도막을 다 읽은 뒤에 다시 쓴다. 한 바퀴를 돌고도 읽는 중이면 더 큰 더미로 바꾼다.
//!   같은 텍스처를 같은 자리에 건 표는 그 도막이 살아 있는 동안 다시 쓴다. (기억)
//! - 샘플러의 더미는 하나에 2,048 칸까지다. 값의 조합마다 표 하나를 적어 계속 쓰고, 다 차면 새 더미로 바꾼다.
//==============================================================================
use crate::commandlist::CommandList;
use crate::memory::{explain, Graveyard, Retired};
use crate::monitor::{add_count, MonitorCounts};
use std::cell::RefCell;
use std::rc::Rc;
use vanilla::graphicsdevice::shaderpack::MAXIMUM_STAGE_SAMPLER_COUNT;
use vanilla_backendshared::QuickTable;
use windows::Win32::Graphics::Direct3D12::*;

/// CPU 만 보는 더미 하나의 칸 수.
const POOL_HEAP_LENGTH: u32 = 256;
/// 고리의 도막 하나의 칸 수.
const SEGMENT_LENGTH: u32 = 512;
/// 고리의 처음 도막 수.
const FIRST_SEGMENT_COUNT: u32 = 32;
/// 고리의 도막 수의 끝. (한 더미의 칸은 1,000,000 까지다)
const MAXIMUM_SEGMENT_COUNT: u32 = 1024;
/// 샘플러 더미의 칸 수. (Direct3D 12 의 한도)
const SAMPLER_HEAP_LENGTH: u32 = D3D12_MAX_SHADER_VISIBLE_SAMPLER_HEAP_SIZE;
/// 표 하나의 칸 수의 끝.
pub(crate) const TABLE_LENGTH: usize = MAXIMUM_STAGE_SAMPLER_COUNT as usize;

/// 표 하나의 열쇠. (칸마다의 서술자 번호, 0 은 빈 칸)
/// - 쓰는 칸만 해시한다. 그리기마다 넷씩 찾으므로 빈 칸까지 섞으면 찾는 값의 대부분이 된다.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct TableKey {
	number_list: [u64; TABLE_LENGTH],
	length: usize,
}

impl TableKey {
	//==============================================================================
	/// 빈 칸들의 열쇠.
	///
	/// # 인자
	/// - `length`: 표의 칸 수.
	//==============================================================================
	#[inline]
	pub(crate) fn new(length: usize) -> TableKey {
		TableKey { number_list: [0; TABLE_LENGTH], length }
	}

	//==============================================================================
	/// 한 칸의 서술자 번호 적기.
	//==============================================================================
	#[inline]
	pub(crate) fn set(&mut self, slot: usize, number: u64) {
		self.number_list[slot] = number;
	}
}

impl std::hash::Hash for TableKey {
	//==============================================================================
	/// 쓰는 칸만 섞기.
	//==============================================================================
	#[inline]
	fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
		for number in &self.number_list[..self.length] {
			state.write_u64(*number);
		}
	}
}

//==============================================================================
/// 더미 짓기.
//==============================================================================
fn create_heap(device: &ID3D12Device, kind: D3D12_DESCRIPTOR_HEAP_TYPE, length: u32, is_shader_visible: bool) -> Result<ID3D12DescriptorHeap, String> {
	let description = D3D12_DESCRIPTOR_HEAP_DESC { Type: kind, NumDescriptors: length, Flags: if is_shader_visible { D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE } else { D3D12_DESCRIPTOR_HEAP_FLAG_NONE }, NodeMask: 0 };
	// SAFETY: 서술자는 부르는 동안 살아 있다.
	explain("서술자 더미 짓기", unsafe { device.CreateDescriptorHeap(&description) })
}

/// CPU 만 보는 더미에 지은 보기 하나. (버리면 칸이 빈다)
pub(crate) struct Descriptor {
	pub(crate) handle: D3D12_CPU_DESCRIPTOR_HANDLE,
	/// 다시 쓰지 않는 번호. (표의 열쇠)
	pub(crate) number: u64,
	free_list: Rc<RefCell<Vec<D3D12_CPU_DESCRIPTOR_HANDLE>>>,
}

impl Drop for Descriptor {
	//==============================================================================
	/// 칸 돌려주기. (명령을 적는 순간에 읽히므로 GPU 를 기다리지 않는다)
	//==============================================================================
	fn drop(&mut self) {
		self.free_list.borrow_mut().push(self.handle);
	}
}

/// CPU 만 보는 더미의 모음. (갈래 하나)
pub(crate) struct DescriptorPool {
	device: ID3D12Device,
	kind: D3D12_DESCRIPTOR_HEAP_TYPE,
	increment: usize,
	heap_list: Vec<ID3D12DescriptorHeap>,
	free_list: Rc<RefCell<Vec<D3D12_CPU_DESCRIPTOR_HANDLE>>>,
	last_number: u64,
}

impl DescriptorPool {
	//==============================================================================
	/// 빈 모음.
	//==============================================================================
	pub(crate) fn new(device: ID3D12Device, kind: D3D12_DESCRIPTOR_HEAP_TYPE) -> DescriptorPool {
		// SAFETY: 갈래의 칸 크기를 묻는다.
		let increment = unsafe { device.GetDescriptorHandleIncrementSize(kind) } as usize;
		DescriptorPool { device, kind, increment, heap_list: Vec::new(), free_list: Rc::default(), last_number: 0 }
	}

	//==============================================================================
	/// 칸 하나 받아 보기 적기.
	///
	/// # 인자
	/// - `write`: 받은 칸에 보기를 짓는 함수.
	//==============================================================================
	pub(crate) fn create(&mut self, write: impl FnOnce(&ID3D12Device, D3D12_CPU_DESCRIPTOR_HANDLE)) -> Result<Rc<Descriptor>, String> {
		if self.free_list.borrow().is_empty() {
			let heap = create_heap(&self.device, self.kind, POOL_HEAP_LENGTH, false)?;
			// SAFETY: 더미의 첫 칸을 묻는다.
			let start = unsafe { heap.GetCPUDescriptorHandleForHeapStart() };
			self.free_list.borrow_mut().extend((0..POOL_HEAP_LENGTH as usize).rev().map(|index| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: start.ptr + index * self.increment }));
			self.heap_list.push(heap);
		}
		let handle = self.free_list.borrow_mut().pop().ok_or_else(|| String::from("DirectX 12 장치: 서술자의 칸이 없습니다."))?;
		write(&self.device, handle);
		self.last_number += 1;
		Ok(Rc::new(Descriptor { handle, number: self.last_number, free_list: self.free_list.clone() }))
	}
}

/// 셰이더가 보는 더미 하나.
struct VisibleHeap {
	heap: ID3D12DescriptorHeap,
	cpu_start: usize,
	gpu_start: u64,
	increment: usize,
	length: u32,
	kind: D3D12_DESCRIPTOR_HEAP_TYPE,
	last_use_serial: u64,
}

impl VisibleHeap {
	//==============================================================================
	/// 짓기.
	//==============================================================================
	fn new(device: &ID3D12Device, kind: D3D12_DESCRIPTOR_HEAP_TYPE, length: u32) -> Result<VisibleHeap, String> {
		let heap = create_heap(device, kind, length, true)?;
		// SAFETY: 더미의 첫 칸과 칸 크기를 묻는다.
		unsafe {
			Ok(VisibleHeap { cpu_start: heap.GetCPUDescriptorHandleForHeapStart().ptr, gpu_start: heap.GetGPUDescriptorHandleForHeapStart().ptr, increment: device.GetDescriptorHandleIncrementSize(kind) as usize, length, heap, kind, last_use_serial: 0 })
		}
	}

	//==============================================================================
	/// 이 더미 안의 자리인지.
	//==============================================================================
	fn has(&self, table: D3D12_GPU_DESCRIPTOR_HANDLE) -> bool {
		(self.gpu_start..self.gpu_start + (self.length as usize * self.increment) as u64).contains(&table.ptr)
	}

	//==============================================================================
	/// 표 하나 옮겨 적기.
	///
	/// # 돌려줌
	/// 셰이더가 볼 표의 처음.
	//==============================================================================
	fn write_table(&self, device: &ID3D12Device, start: u32, handle_list: &[Option<D3D12_CPU_DESCRIPTOR_HANDLE>]) -> D3D12_GPU_DESCRIPTOR_HANDLE {
		for (index, handle) in handle_list.iter().enumerate() {
			if let Some(handle) = handle {
				let target = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: self.cpu_start + (start as usize + index) * self.increment };
				// SAFETY: 받은 칸은 GPU 가 다 읽은 자리이고 원본은 살아 있는 보기다.
				unsafe {
					device.CopyDescriptorsSimple(1, target, *handle, self.kind);
				}
			}
		}
		D3D12_GPU_DESCRIPTOR_HANDLE { ptr: self.gpu_start + (start as usize * self.increment) as u64 }
	}
}

/// 적은 표 하나.
#[derive(Clone, Copy)]
struct WrittenTable {
	handle: D3D12_GPU_DESCRIPTOR_HANDLE,
	segment: u32,
}

/// 셰이더가 보는 더미 둘과 표의 기억.
pub(crate) struct DescriptorTables {
	device: ID3D12Device,
	graveyard: Rc<Graveyard>,
	view_heap: VisibleHeap,
	/// 도막마다 마지막으로 쓴 차례.
	segment_serial_list: Vec<u64>,
	segment: u32,
	/// 지금 도막에서 쓴 칸.
	cursor: u32,
	view_table: QuickTable<TableKey, WrittenTable>,
	sampler_heap: VisibleHeap,
	sampler_cursor: u32,
	sampler_table: QuickTable<TableKey, D3D12_GPU_DESCRIPTOR_HANDLE>,
	/// 더미를 바꾼 횟수. (바뀌면 명령 목록에 다시 걸고 표도 다시 건다)
	pub(crate) heap_generation: u64,
	/// 마지막으로 건 더미의 번호.
	bound_generation: u64,
	/// 부름의 수.
	monitor: Rc<MonitorCounts>,
}

impl DescriptorTables {
	//==============================================================================
	/// 짓기.
	//==============================================================================
	pub(crate) fn new(device: ID3D12Device, graveyard: Rc<Graveyard>, monitor: Rc<MonitorCounts>) -> Result<DescriptorTables, String> {
		Ok(DescriptorTables {
			view_heap: VisibleHeap::new(&device, D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, FIRST_SEGMENT_COUNT * SEGMENT_LENGTH)?,
			segment_serial_list: vec![0; FIRST_SEGMENT_COUNT as usize],
			segment: 0,
			cursor: 0,
			view_table: QuickTable::default(),
			sampler_heap: VisibleHeap::new(&device, D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER, SAMPLER_HEAP_LENGTH)?,
			sampler_cursor: 0,
			sampler_table: QuickTable::default(),
			heap_generation: 1,
			bound_generation: 0,
			monitor,
			device,
			graveyard,
		})
	}

	//==============================================================================
	/// 두 더미를 명령 목록에 걸기.
	//==============================================================================
	pub(crate) fn bind_heaps(&mut self, list: &CommandList, serial: u64) {
		self.view_heap.last_use_serial = serial;
		self.sampler_heap.last_use_serial = serial;
		self.bound_generation = self.heap_generation;
		// SAFETY: 갈래가 다른 셰이더가 보는 더미 둘이다.
		unsafe {
			list.set_descriptor_heaps(&[Some(self.view_heap.heap.clone()), Some(self.sampler_heap.heap.clone())]);
		}
	}

	//==============================================================================
	/// 두 표가 지금 걸린 더미의 것인지. (낡은 더미의 표를 걸어도 그림이 맞는 드라이버가 있어 스스로 본다)
	//==============================================================================
	pub(crate) fn has_bound_tables(&self, view_table: D3D12_GPU_DESCRIPTOR_HANDLE, sampler_table: D3D12_GPU_DESCRIPTOR_HANDLE) -> bool {
		self.bound_generation == self.heap_generation && self.view_heap.has(view_table) && self.sampler_heap.has(sampler_table)
	}

	//==============================================================================
	/// 텍스처의 표. (같은 것을 적은 표가 살아 있으면 그것)
	///
	/// # 인자
	/// - `key`: 칸마다의 서술자 번호.
	/// - `handle_list`: 칸마다의 서술자.
	/// - `serials`: 지금 모으는 명령의 차례와 GPU 가 끝낸 차례.
	//==============================================================================
	pub(crate) fn find_view_table(&mut self, key: &TableKey, handle_list: &[Option<D3D12_CPU_DESCRIPTOR_HANDLE>], serials: [u64; 2]) -> Result<D3D12_GPU_DESCRIPTOR_HANDLE, String> {
		let [serial, completed_serial] = serials;
		self.view_heap.last_use_serial = serial;
		if let Some(table) = self.view_table.get(key) {
			self.segment_serial_list[table.segment as usize] = serial;
			return Ok(table.handle);
		}
		let length = handle_list.len() as u32;
		if self.cursor + length > SEGMENT_LENGTH {
			self.open_next_segment(completed_serial)?;
		}
		let start = self.segment * SEGMENT_LENGTH + self.cursor;
		self.cursor += length;
		self.segment_serial_list[self.segment as usize] = serial;
		let handle = self.view_heap.write_table(&self.device, start, handle_list);
		self.count_copies(handle_list);
		self.view_table.insert(*key, WrittenTable { handle, segment: self.segment });
		Ok(handle)
	}

	//==============================================================================
	/// 표 하나에 옮겨 적은 서술자 세기.
	//==============================================================================
	fn count_copies(&self, handle_list: &[Option<D3D12_CPU_DESCRIPTOR_HANDLE>]) {
		let copy_count = handle_list.iter().flatten().count() as u64;
		add_count(&self.monitor.descriptor_copy_count, copy_count);
		add_count(&self.monitor.function_count, copy_count);
	}

	//==============================================================================
	/// 다음 도막 열기. (GPU 가 아직 읽는 도막이면 더 큰 더미로 바꾼다)
	//==============================================================================
	fn open_next_segment(&mut self, completed_serial: u64) -> Result<(), String> {
		let segment_count = self.segment_serial_list.len() as u32;
		let next_segment = (self.segment + 1) % segment_count;
		self.cursor = 0;
		if self.segment_serial_list[next_segment as usize] <= completed_serial {
			self.segment = next_segment;
			self.view_table.retain(|_, table| table.segment != next_segment);
			return Ok(());
		}
		let segment_count = (segment_count * 2).min(MAXIMUM_SEGMENT_COUNT);
		let heap = VisibleHeap::new(&self.device, D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, segment_count * SEGMENT_LENGTH)?;
		let previous_heap = std::mem::replace(&mut self.view_heap, heap);
		self.graveyard.bury(previous_heap.last_use_serial, Retired::DescriptorHeap(previous_heap.heap));
		self.segment_serial_list = vec![0; segment_count as usize];
		self.segment = 0;
		self.view_table.clear();
		self.heap_generation += 1;
		Ok(())
	}

	//==============================================================================
	/// 샘플러의 표. (조합마다 한 번 적는다, 더미가 차면 새 더미로 바꾼다)
	//==============================================================================
	pub(crate) fn find_sampler_table(&mut self, key: &TableKey, handle_list: &[Option<D3D12_CPU_DESCRIPTOR_HANDLE>], serial: u64) -> Result<D3D12_GPU_DESCRIPTOR_HANDLE, String> {
		self.sampler_heap.last_use_serial = serial;
		if let Some(handle) = self.sampler_table.get(key) {
			return Ok(*handle);
		}
		let length = handle_list.len() as u32;
		if self.sampler_cursor + length > SAMPLER_HEAP_LENGTH {
			let heap = VisibleHeap::new(&self.device, D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER, SAMPLER_HEAP_LENGTH)?;
			let previous_heap = std::mem::replace(&mut self.sampler_heap, heap);
			self.graveyard.bury(serial, Retired::DescriptorHeap(previous_heap.heap));
			self.sampler_heap.last_use_serial = serial;
			self.sampler_cursor = 0;
			self.sampler_table.clear();
			self.heap_generation += 1;
		}
		let handle = self.sampler_heap.write_table(&self.device, self.sampler_cursor, handle_list);
		self.sampler_cursor += length;
		self.count_copies(handle_list);
		self.sampler_table.insert(*key, handle);
		Ok(handle)
	}
}
