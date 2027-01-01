//==============================================================================
//! 명령의 흐름. (명령 목록을 열고 내고 기다리기, 장벽 모으기, GPU 시간 재기)
//! - 한 번에 내는 묶음은 명령 목록 둘이다: 앞 명령(prelude)과 본 명령(main). 앞 명령에는 본 명령이 이 묶음에서 아직 쓰지 않은 텍스처의 올리기와 버퍼 쓰기만 모은다. 그래서 패스가 열린 채로 받은 쓰기가 앞선 그리기 사이에 끼지 않는다.
//! - 낼 때마다 차례 번호(serial)가 하나 오르고, 펜스에 그 번호를 적는다. 자원은 마지막으로 쓴 차례를 기억하고, 끝난 차례(completed_serial)와 견줘 다시 써도 되는지 안다. 기다리는 곳은 프레임 열기, 되읽기, wait_idle 뿐이다.
//! - 텍스처의 상태는 하위 자원마다 적는 차례대로 센다. 앞 명령이 쓰는 텍스처는 본 명령이 이 묶음에서 아직 쓰지 않은 것이라 두 목록의 상태가 이어진다.
//!   본 명령의 장벽은 모아 두었다가 그리기나 옮기기 앞에 한 번에 낸다.
//! - 버퍼는 낼 때마다 COMMON 으로 돌아온다. 올리기 힙의 버퍼는 늘 읽는 상태다. GPU 의 힙의 버퍼는 앞 명령에서만 쓰고 앞 명령의 끝에서 읽는 상태로 옮긴다. 본 명령은 버퍼의 장벽을 내지 않는다.
//! - GPU 시각은 명령 목록 가운데에서 찍고, 버퍼로 옮기는 것은 다음 묶음의 앞에서 한다. (같은 목록에서 옮기면 값이 나오지 않는 드라이버가 있다)
//==============================================================================
use crate::commandlist::CommandList;
use crate::descriptors::Descriptor;
use crate::memory::{explain, take_result, BufferChunk, Graveyard};
use crate::monitor::{add_count, MonitorCounts};
use crate::texture::{Subresources, TextureResource};
use std::collections::VecDeque;
use std::mem::ManuallyDrop;
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::Interface;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::{DXGI_ERROR_DEVICE_HUNG, DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET, DXGI_ERROR_DRIVER_INTERNAL_ERROR};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject, INFINITE};

/// 잃은 장치를 버리기 앞에 낸 명령을 기다리는 가장 긴 시간.
const LOST_WAIT_DURATION: Duration = Duration::from_secs(2);
/// GPU 가 끝내지 않은 묶음의 한도.
const MAXIMUM_SUBMISSION_COUNT: usize = 24;
/// 시각을 찍는 칸의 수. (재기 하나에 둘)
const TIMESTAMP_COUNT: u32 = 512;

/// 명령 목록 하나와 그 메모리.
#[derive(Clone)]
struct CommandPair {
	allocator: ID3D12CommandAllocator,
	list: Rc<CommandList>,
}

/// 낸 묶음 하나.
struct Submission {
	serial: u64,
	pair_list: Vec<CommandPair>,
}

/// GPU 시간 재기 하나.
struct TimerRecord {
	index: u32,
	/// 시각을 찍는 칸의 처음. (시작과 끝이 이어진 둘)
	first_query: u32,
	/// 끝을 찍은 차례. (아직 닫지 않았으면 None)
	end_serial: Option<u64>,
	/// 버퍼로 옮기는 명령의 차례.
	resolve_serial: Option<u64>,
}

/// 명령의 흐름.
pub(crate) struct CommandStream {
	device: ID3D12Device,
	queue: ID3D12CommandQueue,
	fence: ID3D12Fence,
	fence_event: HANDLE,
	main: Option<CommandPair>,
	prelude: Option<CommandPair>,
	/// 본 명령 목록을 연 횟수. (패스가 제 상태를 다시 걸지 본다)
	pub(crate) main_generation: u64,
	/// 앞 명령 목록을 연 횟수. (버퍼의 상태가 COMMON 으로 돌아왔는지 본다)
	prelude_generation: u64,
	/// 이 앞 명령에서 쓴 GPU 의 힙의 버퍼.
	written_chunk_list: Vec<Rc<BufferChunk>>,
	/// 이 묶음에서 먼저 낸 앞 명령.
	executed_list: Vec<CommandPair>,
	free_pair_list: Vec<CommandPair>,
	/// 장치를 잃은 뒤 새 목록 대신 주는 것. (잃은 장치는 목록을 짓지 못한다. 프레임의 나머지를 받아 버리고, 잃었다는 것은 프레임을 닫을 때 알린다)
	lost_pair: CommandPair,
	/// 본 명령의 모아 둔 장벽.
	barrier_list: Vec<D3D12_RESOURCE_BARRIER>,
	/// 다음 명령 앞에 그 상태여야 하는 하위 자원들. (검사 층을 켰을 때만 모으고, 묶음을 낼 때 비운다)
	wanted_state_list: Vec<(ID3D12Resource, u32, D3D12_RESOURCE_STATES)>,
	/// 지금 모으는 묶음의 차례. (1 부터)
	serial: u64,
	completed_serial: u64,
	submission_list: VecDeque<Submission>,
	pub(crate) graveyard: Rc<Graveyard>,
	is_device_lost: bool,
	information_queue: Option<ID3D12InfoQueue>,
	/// 시각이 초마다 느는 수. (재지 못하는 큐면 0)
	timestamp_frequency: u64,
	query_heap: Option<ID3D12QueryHeap>,
	query_buffer: Rc<BufferChunk>,
	free_query_list: Vec<u32>,
	timer_list: Vec<TimerRecord>,
	/// 부름과 오류의 수.
	pub(crate) monitor: Rc<MonitorCounts>,
}

//==============================================================================
/// 자원을 빌려 장벽 하나 적기. (붙들지 않는다, 낼 때까지 자원이 살아 있는 것은 무덤이 지킨다)
//==============================================================================
fn create_transition(resource: &ID3D12Resource, subresource: u32, before: D3D12_RESOURCE_STATES, after: D3D12_RESOURCE_STATES) -> D3D12_RESOURCE_BARRIER {
	// SAFETY: 참조 수를 올리지 않고 포인터만 옮긴다. ManuallyDrop 이라 내리지도 않는다.
	let borrowed_resource = unsafe { std::mem::transmute_copy(resource) };
	D3D12_RESOURCE_BARRIER {
		Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
		Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
		Anonymous: D3D12_RESOURCE_BARRIER_0 { Transition: ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER { pResource: borrowed_resource, Subresource: subresource, StateBefore: before, StateAfter: after }) },
	}
}

//==============================================================================
/// 새 명령 목록과 그 메모리. (열린 채로)
//==============================================================================
fn create_pair(device: &ID3D12Device, monitor: &Rc<MonitorCounts>) -> windows::core::Result<CommandPair> {
	// SAFETY: 막 지은 메모리에 목록 하나만 연다.
	unsafe {
		let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
		let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)?;
		Ok(CommandPair { allocator, list: Rc::new(CommandList::new(list, monitor.clone())) })
	}
}

//==============================================================================
/// 지금 상태로 되는지. (읽는 상태들은 겹쳐 가질 수 있다)
//==============================================================================
fn is_state_covered(current: D3D12_RESOURCE_STATES, wanted: D3D12_RESOURCE_STATES) -> bool {
	current == wanted || wanted.0 != 0 && current.0 & wanted.0 == wanted.0
}

impl CommandStream {
	//==============================================================================
	/// 큐와 펜스를 짓고 시작.
	///
	/// # 돌려줌
	/// 흐름. 짓지 못하면 까닭.
	//==============================================================================
	pub(crate) fn new(device: &ID3D12Device, graveyard: Rc<Graveyard>, monitor: Rc<MonitorCounts>) -> Result<CommandStream, String> {
		let query_buffer = BufferChunk::new(device, &graveyard, "vanilla-engine 시각", TIMESTAMP_COUNT as usize * 8, D3D12_HEAP_TYPE_READBACK)?;
		// SAFETY: 서술자는 부르는 동안 살아 있고 결과의 자리를 준다.
		unsafe {
			let queue: ID3D12CommandQueue = explain("명령 큐 짓기", device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() }))?;
			let fence: ID3D12Fence = explain("펜스 짓기", device.CreateFence(0, D3D12_FENCE_FLAG_NONE))?;
			let fence_event = explain("펜스의 사건 짓기", CreateEventW(None, false, false, None))?;
			let lost_pair = explain("명령 목록 짓기", create_pair(device, &monitor))?;
			let mut query_heap: Option<ID3D12QueryHeap> = None;
			let timestamp_frequency = queue.GetTimestampFrequency().unwrap_or(0);
			if timestamp_frequency > 0 && device.CreateQueryHeap(&D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: TIMESTAMP_COUNT, NodeMask: 0 }, &mut query_heap).is_err() {
				query_heap = None;
			}
			Ok(CommandStream {
				device: device.clone(),
				queue,
				fence,
				fence_event,
				main: None,
				prelude: None,
				main_generation: 0,
				prelude_generation: 0,
				written_chunk_list: Vec::new(),
				executed_list: Vec::new(),
				free_pair_list: Vec::new(),
				lost_pair,
				barrier_list: Vec::new(),
				wanted_state_list: Vec::new(),
				serial: 1,
				completed_serial: 0,
				submission_list: VecDeque::new(),
				graveyard,
				is_device_lost: false,
				monitor,
				information_queue: open_information_queue(device),
				timestamp_frequency,
				query_heap,
				query_buffer,
				free_query_list: (0..TIMESTAMP_COUNT / 2).rev().map(|index| index * 2).collect(),
				timer_list: Vec::new(),
			})
		}
	}

	//==============================================================================
	/// 명령 큐. (스왑체인이 여기에 넘기기를 적는다)
	//==============================================================================
	#[cfg_attr(vanilla_external_platform, allow(dead_code))]
	pub(crate) fn get_queue(&self) -> &ID3D12CommandQueue {
		&self.queue
	}

	//==============================================================================
	/// 지금 모으는 묶음의 차례.
	//==============================================================================
	#[inline]
	pub(crate) fn get_serial(&self) -> u64 {
		self.serial
	}

	//==============================================================================
	/// 지금 모으는 묶음의 차례와 GPU 가 끝낸 마지막 차례. (끝낸 차례는 collect 를 부른 때의 것)
	//==============================================================================
	#[inline]
	pub(crate) fn read_serials(&self) -> [u64; 2] {
		[self.serial, self.completed_serial]
	}

	//==============================================================================
	/// 낸 묶음을 GPU 가 아직 하는 중인지. (지금 펜스에 묻는다, 잃은 장치의 펜스는 가장 큰 값이라 끝난 것으로 친다)
	//==============================================================================
	pub(crate) fn is_running(&self, serial: u64) -> bool {
		// SAFETY: 펜스의 값을 묻는다.
		unsafe { self.fence.GetCompletedValue() < serial }
	}

	//==============================================================================
	/// 장치를 잃었는지.
	//==============================================================================
	pub(crate) fn is_device_lost(&self) -> bool {
		self.is_device_lost
	}

	//==============================================================================
	/// 장치를 잃은 척하기. (검증용, 다음 begin_frame 이나 end_frame 이 DeviceLost 를 준다)
	//==============================================================================
	pub(crate) fn pretend_lost(&mut self) {
		self.is_device_lost = true;
	}

	//==============================================================================
	/// 잃은 장치를 버리기 앞에 낸 명령을 기다리기. (잃지 않았으면 하는 일이 없다)
	/// - 진짜로 잃은 장치의 펜스는 모든 비트가 켜져 있어 바로 돌아온다. 잃은 척한 장치는 여기서 명령이 끝난다. 어느 쪽도 아니면 LOST_WAIT_DURATION 뒤에 그냥 버린다.
	//==============================================================================
	pub(crate) fn wait_for_lost(&mut self) {
		if !self.is_device_lost || self.submission_list.is_empty() {
			return;
		}
		let last_serial = self.serial - 1;
		let start_instant = Instant::now();
		// SAFETY: 이 장치의 펜스와 사건이다. 앞서 건 것이 남아 사건이 먼저 켜질 수 있어 펜스의 값을 다시 본다.
		unsafe {
			if self.fence.SetEventOnCompletion(last_serial, self.fence_event).is_ok() {
				while self.fence.GetCompletedValue() < last_serial && start_instant.elapsed() < LOST_WAIT_DURATION {
					WaitForSingleObject(self.fence_event, LOST_WAIT_DURATION.saturating_sub(start_instant.elapsed()).as_millis() as u32);
				}
			}
		}
		self.collect();
	}

	//==============================================================================
	/// GPU 시간을 잴 수 있는지.
	//==============================================================================
	pub(crate) fn has_timer(&self) -> bool {
		self.query_heap.is_some()
	}

	//==============================================================================
	/// 새 명령 목록. (쉬는 것이 있으면 그것)
	//==============================================================================
	fn open_pair(&mut self) -> CommandPair {
		add_count(&self.monitor.list_count, 1);
		if let Some(pair) = self.free_pair_list.pop() {
			// SAFETY: 쉬는 목록은 GPU 가 다 끝낸 것이다.
			let result = unsafe { pair.allocator.Reset().and_then(|_| pair.list.open().Reset(&pair.allocator, None)) };
			if self.check_result("명령 목록 다시 열기", result).is_some() {
				return pair;
			}
		}
		else {
			let result = create_pair(&self.device, &self.monitor);
			if let Some(pair) = self.check_result("명령 목록 짓기", result) {
				return pair;
			}
		}
		assert!(self.is_device_lost, "DirectX 12 장치: 명령 목록을 열지 못했습니다. 메모리가 모자랍니다.");
		self.lost_pair.clone()
	}

	//==============================================================================
	/// 실패를 적고 세기. (장치를 잃었으면 그 까닭도, 잃은 뒤의 실패는 모두 그 탓이라 다시 적지 않는다)
	//==============================================================================
	pub(crate) fn check_result<T>(&mut self, what: &str, result: windows::core::Result<T>) -> Option<T> {
		match result {
			Ok(value) => {
				Some(value)
			}
			Err(error) => {
				if !self.is_device_lost {
					add_count(&self.monitor.error_count, 1);
					eprintln!("DirectX 12 장치: {} 에 실패했습니다. ({:#010x} {})", what, error.code().0, error.message());
					self.check_removed();
					self.is_device_lost |= [DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET, DXGI_ERROR_DEVICE_HUNG, DXGI_ERROR_DRIVER_INTERNAL_ERROR].contains(&error.code());
				}
				None
			}
		}
	}

	//==============================================================================
	/// 장치를 잃었는지 묻고 까닭 적기.
	//==============================================================================
	fn check_removed(&mut self) {
		// SAFETY: 까닭만 묻는다.
		if let (false, Err(error)) = (self.is_device_lost, unsafe { self.device.GetDeviceRemovedReason() }) {
			self.is_device_lost = true;
			add_count(&self.monitor.error_count, 1);
			eprintln!("DirectX 12 장치: GPU 를 잃었습니다. ({:#010x} {})", error.code().0, error.message());
		}
	}

	//==============================================================================
	/// 본 명령 목록. (없으면 연다, 모아 둔 장벽은 내지 않는다)
	//==============================================================================
	pub(crate) fn open_main(&mut self) -> Rc<CommandList> {
		if self.main.is_none() {
			self.main = Some(self.open_pair());
			self.main_generation += 1;
		}
		self.main.as_ref().expect("위에서 열었다").list.clone()
	}

	//==============================================================================
	/// 모아 둔 장벽을 내고 본 명령 목록 주기. (그리거나 옮기는 명령 앞에)
	//==============================================================================
	pub(crate) fn open_ready_main(&mut self) -> Rc<CommandList> {
		let list = self.open_main();
		self.flush_barriers();
		self.check_wanted_states(&list);
		list
	}

	//==============================================================================
	/// 검사 층을 켰는지. (그리기마다 상태를 더 본다)
	//==============================================================================
	#[inline]
	pub(crate) fn is_state_checked(&self) -> bool {
		self.information_queue.is_some()
	}

	//==============================================================================
	/// 다음 명령 앞에 그 상태여야 한다고 적기. (검사 층을 켰을 때만, 같은 하위 자원이면 뒤의 것이 이긴다)
	///
	/// # 인자
	/// - `texture`: 텍스처.
	/// - `selection`: 하위 자원들.
	/// - `state`: 바라는 상태.
	//==============================================================================
	pub(crate) fn want_state(&mut self, texture: &TextureResource, selection: Subresources, state: D3D12_RESOURCE_STATES) {
		if !self.is_state_checked() {
			return;
		}
		let state_table = texture.state_table.borrow();
		for subresource in texture.list_subresources(selection) {
			// 읽는 상태는 겹쳐 가질 수 있어, 검사 층에는 기억한 상태 그대로를 묻는다.
			let current = state_table.uniform.unwrap_or_else(|| state_table.state_list[subresource as usize]);
			if !is_state_covered(current, state) {
				add_count(&self.monitor.error_count, 1);
				eprintln!("DirectX 12 장치: 기억한 상태가 다릅니다. (하위 자원 {}, 기억한 것 {:#x}, 바란 것 {:#x})", subresource, current.0, state.0);
			}
			match self.wanted_state_list.iter_mut().find(|(resource, wanted_subresource, _)| resource == texture.get_resource() && *wanted_subresource == subresource) {
				Some((_, _, wanted_state)) => {
					*wanted_state = current;
				}
				None => {
					self.wanted_state_list.push((texture.get_resource().clone(), subresource, current));
				}
			}
		}
	}

	//==============================================================================
	/// 적어 둔 상태가 맞는지 검사 층에 묻기.
	/// - 셰이더가 표로 읽는 텍스처의 상태는 검사 층이 그리기에서 보지 않고, GPU 쪽 검사만 본다. 그 검사는 GPU 에서 돌아 답이 흔들릴 수 있어, 목록에 적는 때에 스스로 묻는다.
	//==============================================================================
	fn check_wanted_states(&mut self, list: &CommandList) {
		for (resource, subresource, state) in self.wanted_state_list.drain(..) {
			if !list.has_state(&resource, subresource, state) {
				add_count(&self.monitor.error_count, 1);
				eprintln!("DirectX 12 장치: 명령 목록의 상태가 기억과 다릅니다. (하위 자원 {}, 기억한 것 {:#x})", subresource, state.0);
			}
		}
	}

	//==============================================================================
	/// 모아 둔 장벽 내기.
	//==============================================================================
	pub(crate) fn flush_barriers(&mut self) {
		if self.barrier_list.is_empty() {
			return;
		}
		let list = self.open_main();
		add_count(&self.monitor.barrier_count, self.barrier_list.len() as u64);
		add_count(&self.monitor.barrier_call_count, 1);
		// SAFETY: 장벽의 자원은 무덤이 이 묶음이 끝날 때까지 붙든다.
		unsafe {
			list.open().ResourceBarrier(&self.barrier_list);
		}
		self.barrier_list.clear();
	}

	//==============================================================================
	/// 앞 명령 목록. (없으면 연다)
	//==============================================================================
	pub(crate) fn open_prelude(&mut self) -> Rc<CommandList> {
		if self.prelude.is_none() {
			self.prelude = Some(self.open_pair());
			self.prelude_generation += 1;
		}
		self.prelude.as_ref().expect("위에서 열었다").list.clone()
	}

	//==============================================================================
	/// 장벽 하나 모으기. (같은 하위 자원의 장벽이 이미 있으면 하나로 합친다)
	//==============================================================================
	fn push_barrier(&mut self, resource: &ID3D12Resource, subresource: u32, before: D3D12_RESOURCE_STATES, after: D3D12_RESOURCE_STATES) {
		let raw_resource = resource.as_raw();
		let mut merged_index = None;
		let mut is_mixed = false;
		for (index, barrier) in self.barrier_list.iter().enumerate() {
			// SAFETY: 모으는 장벽은 모두 상태를 옮기는 것이다.
			let transition = unsafe { &*barrier.Anonymous.Transition };
			if transition.pResource.as_ref().is_some_and(|pending_resource| pending_resource.as_raw() == raw_resource) {
				if transition.Subresource == subresource {
					merged_index = Some(index);
				}
				else if transition.Subresource == D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES || subresource == D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES {
					is_mixed = true;
				}
			}
		}
		if is_mixed {
			self.flush_barriers();
		}
		else if let Some(index) = merged_index {
			// SAFETY: 위와 같다.
			let transition = unsafe { &mut *self.barrier_list[index].Anonymous.Transition };
			transition.StateAfter = after;
			if transition.StateBefore == after {
				self.barrier_list.swap_remove(index);
			}
			return;
		}
		self.barrier_list.push(create_transition(resource, subresource, before, after));
	}

	//==============================================================================
	/// 텍스처의 하위 자원들을 한 상태로 옮기기.
	///
	/// # 인자
	/// - `texture`: 텍스처.
	/// - `selection`: 하위 자원들.
	/// - `state`: 바라는 상태.
	/// - `is_prelude`: 앞 명령에 적는지. (본 명령이 이 묶음에서 쓰지 않은 텍스처만)
	//==============================================================================
	pub(crate) fn transition(&mut self, texture: &TextureResource, selection: Subresources, state: D3D12_RESOURCE_STATES, is_prelude: bool) {
		self.change_state(texture, selection, state, is_prelude);
		if !is_prelude {
			self.want_state(texture, selection, state);
		}
	}

	//==============================================================================
	/// 기억한 상태를 바꾸고, 달라진 것의 장벽을 적기.
	//==============================================================================
	fn change_state(&mut self, texture: &TextureResource, selection: Subresources, state: D3D12_RESOURCE_STATES, is_prelude: bool) {
		texture.last_use_serial.set(self.serial);
		if !is_prelude {
			texture.main_use_serial.set(self.serial);
		}
		let mut state_table = texture.state_table.borrow_mut();
		let is_whole = texture.is_whole(selection);
		if let (Some(current), true) = (state_table.uniform, is_whole) {
			if !is_state_covered(current, state) {
				self.record_transition(texture, D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES, current, state, is_prelude);
				state_table.uniform = Some(state);
			}
			return;
		}
		if let Some(current) = state_table.uniform {
			if is_state_covered(current, state) {
				return;
			}
			state_table.state_list.clear();
			state_table.state_list.resize(texture.count_subresources() as usize, current);
			state_table.uniform = None;
		}
		for subresource in texture.list_subresources(selection) {
			let current = state_table.state_list[subresource as usize];
			if !is_state_covered(current, state) {
				self.record_transition(texture, subresource, current, state, is_prelude);
				state_table.state_list[subresource as usize] = state;
			}
		}
		let first = state_table.state_list[0];
		if state_table.state_list.iter().all(|other| *other == first) {
			state_table.uniform = Some(first);
		}
	}

	//==============================================================================
	/// 장벽 하나를 그 목록에. (앞 명령은 바로 낸다)
	//==============================================================================
	fn record_transition(&mut self, texture: &TextureResource, subresource: u32, before: D3D12_RESOURCE_STATES, after: D3D12_RESOURCE_STATES, is_prelude: bool) {
		if !is_prelude {
			self.push_barrier(texture.get_resource(), subresource, before, after);
			return;
		}
		add_count(&self.monitor.barrier_count, 1);
		add_count(&self.monitor.barrier_call_count, 1);
		// SAFETY: 자원은 무덤이 이 묶음이 끝날 때까지 붙든다.
		unsafe {
			self.open_prelude().open().ResourceBarrier(&[create_transition(texture.get_resource(), subresource, before, after)]);
		}
	}

	//==============================================================================
	/// 자리를 새로 받은 판을 쓸 수 있게 하기. (힙의 자리를 앞서 다른 자원이 썼을 수 있다. 판은 비우거나 버린 뒤에야 쓸 수 있어 버린다. 곧 통째로 쓰거나 비우며 여는 것만 이렇게 하고, 나머지는 initialize_cleared_target 이다)
	//==============================================================================
	pub(crate) fn initialize_target(&mut self, texture: &TextureResource) {
		texture.last_use_serial.set(self.serial);
		let list = self.open_prelude();
		// SAFETY: 막 지은 자원이고, 지은 상태가 판에 쓰는 상태다.
		unsafe {
			if texture.is_placed() {
				let borrowed_resource = std::mem::transmute_copy(texture.get_resource());
				let aliasing = D3D12_RESOURCE_BARRIER {
					Type: D3D12_RESOURCE_BARRIER_TYPE_ALIASING,
					Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
					Anonymous: D3D12_RESOURCE_BARRIER_0 { Aliasing: ManuallyDrop::new(D3D12_RESOURCE_ALIASING_BARRIER { pResourceBefore: ManuallyDrop::new(None), pResourceAfter: borrowed_resource }) },
				};
				list.open().ResourceBarrier(&[aliasing]);
			}
			list.open().DiscardResource(texture.get_resource(), None);
		}
	}

	//==============================================================================
	/// 자리를 새로 받은 판의 모든 단계와 층을 비워 쓸 수 있게 하기. (색 0, 깊이 1, 스텐실 0. 자원을 지을 때 알린 값이라 빠르게 비우는 GPU 가 많다)
	///
	/// # 인자
	/// - `texture`: 막 지은 판.
	/// - `view_list`: 비울 보기들. (TextureBuilder::create_clear_views)
	/// - `is_depth`: 깊이 형식인지.
	//==============================================================================
	pub(crate) fn initialize_cleared_target(&mut self, texture: &TextureResource, view_list: &[Rc<Descriptor>], is_depth: bool) {
		self.initialize_plain(texture);
		texture.last_use_serial.set(self.serial);
		let flags = if texture.plane_count() > 1 { D3D12_CLEAR_FLAG_DEPTH | D3D12_CLEAR_FLAG_STENCIL } else { D3D12_CLEAR_FLAG_DEPTH };
		let list = self.open_prelude();
		for view in view_list {
			// SAFETY: 막 지은 자원이고, 지은 상태가 판에 쓰는 상태다. 보기는 적는 순간에 읽힌다.
			unsafe {
				if is_depth {
					list.open().ClearDepthStencilView(view.handle, flags, 1.0, 0, None);
				}
				else {
					list.open().ClearRenderTargetView(view.handle, &[0.0; 4], None);
				}
			}
		}
	}

	//==============================================================================
	/// 자리를 새로 받은 읽기 텍스처를 쓸 수 있게 하기. (처음 일이 늘 옮겨 쓰기라 버리지 않는다)
	//==============================================================================
	pub(crate) fn initialize_plain(&mut self, texture: &TextureResource) {
		if !texture.is_placed() {
			return;
		}
		texture.last_use_serial.set(self.serial);
		// SAFETY: 막 지은 자원이다.
		unsafe {
			let borrowed_resource = std::mem::transmute_copy(texture.get_resource());
			let aliasing = D3D12_RESOURCE_BARRIER {
				Type: D3D12_RESOURCE_BARRIER_TYPE_ALIASING,
				Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
				Anonymous: D3D12_RESOURCE_BARRIER_0 { Aliasing: ManuallyDrop::new(D3D12_RESOURCE_ALIASING_BARRIER { pResourceBefore: ManuallyDrop::new(None), pResourceAfter: borrowed_resource }) },
			};
			self.open_prelude().open().ResourceBarrier(&[aliasing]);
		}
	}

	//==============================================================================
	/// GPU 의 힙의 버퍼를 앞 명령에서 한 상태로. (그 앞 명령에서 처음 쓰면 COMMON 에서 옮긴다)
	///
	/// # 인자
	/// - `chunk`: 버퍼.
	/// - `state`: 바라는 상태.
	/// - `is_ordered`: 앞서 같은 자리에 쓴 것이 있어 차례를 지켜야 하는지.
	//==============================================================================
	pub(crate) fn transition_static(&mut self, chunk: &Rc<BufferChunk>, state: D3D12_RESOURCE_STATES, is_ordered: bool) {
		let list = self.open_prelude();
		let (known_state, generation) = chunk.prelude_state.get();
		let current = if generation == self.prelude_generation { known_state } else { D3D12_RESOURCE_STATE_COMMON };
		if generation != self.prelude_generation {
			self.written_chunk_list.push(chunk.clone());
		}
		chunk.last_use_serial.set(self.serial);
		chunk.prelude_state.set((state, self.prelude_generation));
		// SAFETY: 덩어리는 목록이 이 묶음을 낼 때까지 쥔다.
		unsafe {
			if current != state {
				list.open().ResourceBarrier(&[create_transition(chunk.get_resource(), 0, current, state)]);
				add_count(&self.monitor.barrier_count, 1);
				add_count(&self.monitor.barrier_call_count, 1);
			}
			else if is_ordered && state == D3D12_RESOURCE_STATE_COPY_DEST {
				list.open().ResourceBarrier(&[create_transition(chunk.get_resource(), 0, state, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
				list.open().ResourceBarrier(&[create_transition(chunk.get_resource(), 0, D3D12_RESOURCE_STATE_COPY_SOURCE, state)]);
				add_count(&self.monitor.barrier_count, 2);
				add_count(&self.monitor.barrier_call_count, 2);
			}
		}
	}

	//==============================================================================
	/// 앞 명령의 끝에서 쓴 버퍼를 읽는 상태로 옮기고 목록 닫기.
	//==============================================================================
	fn close_prelude(&mut self) -> Option<CommandPair> {
		let pair = self.prelude.take()?;
		let read_state = D3D12_RESOURCE_STATE_VERTEX_AND_CONSTANT_BUFFER | D3D12_RESOURCE_STATE_INDEX_BUFFER;
		let barrier_list: Vec<D3D12_RESOURCE_BARRIER> = self.written_chunk_list.iter().filter(|chunk| chunk.prelude_state.get().0 != read_state).map(|chunk| create_transition(chunk.get_resource(), 0, chunk.prelude_state.get().0, read_state)).collect();
		if !barrier_list.is_empty() {
			add_count(&self.monitor.barrier_count, barrier_list.len() as u64);
			add_count(&self.monitor.barrier_call_count, 1);
			// SAFETY: 덩어리는 아래에서 비울 때까지 산다. (그 뒤는 마지막으로 쓴 차례가 지킨다)
			unsafe {
				pair.list.open().ResourceBarrier(&barrier_list);
			}
		}
		self.written_chunk_list.clear();
		self.close_pair(pair)
	}

	//==============================================================================
	/// 목록 닫기. (닫지 못하면 까닭을 적고 버린다)
	//==============================================================================
	fn close_pair(&mut self, pair: CommandPair) -> Option<CommandPair> {
		// SAFETY: 연 목록을 닫는다.
		let result = unsafe { pair.list.open().Close() };
		self.check_result("명령 목록 닫기", result).map(|_| pair)
	}

	//==============================================================================
	/// 닫은 목록들을 큐에 내기.
	//==============================================================================
	fn execute(&mut self, pair_list: Vec<CommandPair>) {
		if pair_list.is_empty() {
			return;
		}
		let list: Vec<Option<ID3D12CommandList>> = pair_list.iter().map(|pair| pair.list.open().cast().ok()).collect();
		// SAFETY: 모두 닫은 목록이고, 메모리는 그 차례가 끝날 때까지 쥔다.
		unsafe {
			self.queue.ExecuteCommandLists(&list);
		}
		self.executed_list.extend(pair_list);
	}

	//==============================================================================
	/// 앞 명령을 먼저 내기. (올릴 것이 많이 쌓였을 때, 차례는 그대로다)
	//==============================================================================
	pub(crate) fn commit_prelude(&mut self) {
		let pair_list = self.close_prelude().into_iter().collect();
		self.execute(pair_list);
	}

	//==============================================================================
	/// 모은 것을 내기. (모은 것이 없으면 하는 일이 없다)
	///
	/// # 돌려줌
	/// 낸 차례. (모은 것이 없으면 마지막으로 낸 차례)
	//==============================================================================
	pub(crate) fn submit(&mut self) -> u64 {
		self.flush_barriers();
		// 뒤에 명령이 없어 아직 묻지 않은 상태. (남겨 두면 자원을 쥐어 스왑체인이 크기를 바꾸지 못한다)
		if let Some(list) = self.main.as_ref().map(|pair| pair.list.clone()) {
			self.check_wanted_states(&list);
		}
		self.wanted_state_list.clear();
		if self.main.is_some() || self.prelude.is_some() {
			self.record_timer_resolves();
		}
		let mut pair_list: Vec<CommandPair> = self.close_prelude().into_iter().collect();
		if let Some(pair) = self.main.take() {
			pair_list.extend(self.close_pair(pair));
		}
		self.execute(pair_list);
		if !self.executed_list.is_empty() {
			// SAFETY: 이 장치의 펜스다.
			let result = unsafe { self.queue.Signal(&self.fence, self.serial) };
			self.check_result("펜스에 차례 적기", result);
			self.submission_list.push_back(Submission { serial: self.serial, pair_list: std::mem::take(&mut self.executed_list) });
			self.serial += 1;
		}
		self.collect();
		if self.submission_list.len() > MAXIMUM_SUBMISSION_COUNT {
			let serial = self.submission_list[self.submission_list.len() - MAXIMUM_SUBMISSION_COUNT].serial;
			self.wait_for(serial);
		}
		self.serial - 1
	}

	//==============================================================================
	/// 모은 것을 내고 큐가 빌 때까지 기다리기. (창에 넘긴 것까지)
	/// - 화면 넘기기는 명령 묶음을 낸 뒤에 큐에 들어간다. 그 뒤에 펜스를 한 번 더 걸어야 그것까지 끝난 것을 안다. 스왑체인의 크기를 바꾸거나 놓기 앞에 부른다.
	//==============================================================================
	pub(crate) fn drain(&mut self) {
		self.submit();
		// SAFETY: 이 장치의 펜스다.
		let result = unsafe { self.queue.Signal(&self.fence, self.serial) };
		self.check_result("펜스에 차례 적기", result);
		self.submission_list.push_back(Submission { serial: self.serial, pair_list: Vec::new() });
		self.serial += 1;
		self.wait_for(self.serial - 1);
	}

	//==============================================================================
	/// 낸 것이 없는 프레임의 차례 넘기기. (submit 다음에 부른다)
	/// - 차례는 명령을 내야 넘어간다. 그리는 것 없이 버퍼만 고치는 프레임이 이어지면 그 자리들이 끝나지 않은 것으로 남아 메모리가 프레임마다 는다. GPU 에 남은 일이 없으면 이번 차례는 끝난 것이다.
	/// - GPU 가 아직 앞 차례를 하고 있으면 두고, 다음 프레임에 다시 본다.
	//==============================================================================
	pub(crate) fn finish_empty_frame(&mut self) {
		if self.submission_list.is_empty() {
			self.completed_serial = self.serial;
			self.serial += 1;
			self.graveyard.sweep(self.completed_serial);
		}
	}

	//==============================================================================
	/// 끝난 묶음 거두기. (기다리지 않는다)
	//==============================================================================
	pub(crate) fn collect(&mut self) {
		// SAFETY: 펜스의 값을 묻는다.
		let fence_value = unsafe { self.fence.GetCompletedValue() };
		if fence_value == u64::MAX {
			// 장치를 잃으면 펜스가 모든 비트를 켠다. 기다리는 쪽이 영영 서지 않게 다 끝난 것으로 친다.
			self.check_removed();
			self.is_device_lost = true;
		}
		while self.submission_list.front().is_some_and(|submission| submission.serial <= fence_value) {
			let submission = self.submission_list.pop_front().expect("위에서 보았다");
			self.completed_serial = submission.serial;
			self.free_pair_list.extend(submission.pair_list);
		}
		self.graveyard.sweep(self.completed_serial);
		self.print_messages();
	}

	//==============================================================================
	/// 검사 층의 글을 표준 오류로 옮기기. (켰을 때만 있다)
	//==============================================================================
	fn print_messages(&mut self) {
		let Some(information_queue) = &self.information_queue else {
			return;
		};
		// SAFETY: 글의 크기를 먼저 묻고 그만큼의 자리에 받는다.
		unsafe {
			for message_index in 0..information_queue.GetNumStoredMessages() {
				let mut byte_count = 0usize;
				if information_queue.GetMessage(message_index, None, &mut byte_count).is_err() || byte_count == 0 {
					continue;
				}
				let mut buffer = vec![0u64; byte_count.div_ceil(8)];
				let message = buffer.as_mut_ptr().cast::<D3D12_MESSAGE>();
				if information_queue.GetMessage(message_index, Some(message), &mut byte_count).is_err() {
					continue;
				}
				let message = &*message;
				let text = String::from_utf8_lossy(std::slice::from_raw_parts(message.pDescription, message.DescriptionByteLength.saturating_sub(1)));
				let is_error = message.Severity == D3D12_MESSAGE_SEVERITY_ERROR || message.Severity == D3D12_MESSAGE_SEVERITY_CORRUPTION;
				add_count(&self.monitor.error_count, u64::from(is_error));
				eprintln!("DirectX 12 검사 층: {} {}: {}", if is_error { "오류" } else { "알림" }, message.ID.0, text);
			}
			information_queue.ClearStoredMessages();
		}
	}

	//==============================================================================
	/// 그 차례가 끝날 때까지 기다리기. (낸 것만)
	//==============================================================================
	pub(crate) fn wait_for(&mut self, serial: u64) {
		if serial > self.completed_serial && serial < self.serial && !self.is_device_lost {
			// SAFETY: 이 장치의 펜스와 사건이다.
			let result = unsafe { self.fence.SetEventOnCompletion(serial, self.fence_event) };
			if self.check_result("펜스 기다리기", result).is_some() {
				// SAFETY: 위에서 건 사건을 기다린다. (장치를 잃어도 펜스가 켜진다)
				let wait_result = unsafe { WaitForSingleObject(self.fence_event, INFINITE) };
				assert!(wait_result == WAIT_OBJECT_0, "DirectX 12 장치: 펜스의 사건을 기다리지 못했습니다. ({:?})", wait_result);
			}
		}
		self.collect();
	}

	//==============================================================================
	/// 재기 시작. (본 명령에 시각을 찍는다)
	///
	/// # 돌려줌
	/// 열었으면 true. (칸이 없으면 false)
	//==============================================================================
	pub(crate) fn begin_timer(&mut self, timer_index: u32) -> bool {
		self.delete_timer(timer_index);
		let (Some(query_heap), Some(first_query)) = (self.query_heap.clone(), self.free_query_list.pop()) else {
			return false;
		};
		let list = self.open_ready_main();
		// SAFETY: 칸은 더미 안이다.
		unsafe {
			list.open().EndQuery(&query_heap, D3D12_QUERY_TYPE_TIMESTAMP, first_query);
		}
		self.timer_list.push(TimerRecord { index: timer_index, first_query, end_serial: None, resolve_serial: None });
		true
	}

	//==============================================================================
	/// 재기 끝. (마지막에 연 것을 닫는다)
	//==============================================================================
	pub(crate) fn end_timer(&mut self) {
		let serial = self.serial;
		let Some(first_query) = self.timer_list.iter_mut().rev().find(|timer| timer.end_serial.is_none()).map(|timer| {
			timer.end_serial = Some(serial);
			timer.first_query
		}) else {
			return;
		};
		let list = self.open_ready_main();
		if let Some(query_heap) = &self.query_heap {
			// SAFETY: 칸은 더미 안이다.
			unsafe {
				list.open().EndQuery(query_heap, D3D12_QUERY_TYPE_TIMESTAMP, first_query + 1);
			}
		}
	}

	//==============================================================================
	/// 앞서 낸 묶음에서 찍은 시각을 버퍼로 옮기는 명령 적기. (앞 명령에)
	//==============================================================================
	fn record_timer_resolves(&mut self) {
		let serial = self.serial;
		let query_list: Vec<u32> = self.timer_list.iter_mut().filter(|timer| timer.resolve_serial.is_none() && timer.end_serial.is_some_and(|end_serial| end_serial < serial)).map(|timer| {
			timer.resolve_serial = Some(serial);
			timer.first_query
		}).collect();
		let (false, Some(query_heap)) = (query_list.is_empty(), self.query_heap.clone()) else {
			return;
		};
		let list = self.open_prelude();
		self.query_buffer.last_use_serial.set(serial);
		for first_query in query_list {
			// SAFETY: 두 칸 모두 앞서 찍었고 버퍼의 자리는 칸마다 8 바이트다.
			unsafe {
				list.open().ResolveQueryData(&query_heap, D3D12_QUERY_TYPE_TIMESTAMP, first_query, 2, self.query_buffer.get_resource(), u64::from(first_query) * 8);
			}
		}
	}

	//==============================================================================
	/// 옮기지 않은 시각이 있으면 옮기는 명령만 내기. (모으는 명령이 없을 때만, 있으면 그것을 낼 때 옮긴다)
	//==============================================================================
	pub(crate) fn submit_timer_resolves(&mut self) {
		if self.main.is_none() && self.prelude.is_none() && self.timer_list.iter().any(|timer| timer.resolve_serial.is_none() && timer.end_serial.is_some_and(|end_serial| end_serial < self.serial)) {
			self.open_prelude();
			self.submit();
		}
	}

	//==============================================================================
	/// 잰 시간.
	///
	/// # 돌려줌
	/// 나노초. 아직 나오지 않았거나 모르는 재기면 None.
	//==============================================================================
	pub(crate) fn read_timer(&mut self, timer_index: u32) -> Option<u64> {
		self.submit_timer_resolves();
		self.collect();
		let timer = self.timer_list.iter().find(|timer| timer.index == timer_index)?;
		if timer.resolve_serial? > self.completed_serial {
			return None;
		}
		let start = timer.first_query as usize * 8;
		let slice = crate::memory::BufferSlice::new_whole(self.query_buffer.clone());
		let bytes = slice.read(start + 16);
		let read_tick = |offset: usize| u64::from_le_bytes(bytes[offset..offset + 8].try_into().expect("여덟 바이트"));
		let tick_count = read_tick(start + 8).saturating_sub(read_tick(start));
		Some((u128::from(tick_count) * 1_000_000_000 / u128::from(self.timestamp_frequency.max(1))) as u64)
	}

	//==============================================================================
	/// 재기 지우기. (아직 나오지 않은 것도, 칸은 바로 다시 쓴다. GPU 는 앞의 것을 다 찍은 뒤에 새로 찍는다)
	//==============================================================================
	pub(crate) fn delete_timer(&mut self, timer_index: u32) {
		if let Some(position) = self.timer_list.iter().position(|timer| timer.index == timer_index) {
			self.free_query_list.insert(0, self.timer_list.remove(position).first_query);
		}
	}
}

impl Drop for CommandStream {
	//==============================================================================
	/// 버리기. (낸 명령이 끝난 뒤에 부른다)
	//==============================================================================
	fn drop(&mut self) {
		// SAFETY: 지은 사건을 한 번 닫는다.
		unsafe {
			let _ = CloseHandle(self.fence_event);
		}
	}
}

//==============================================================================
/// 검사 층 켜기. (장치를 짓기 앞에)
/// - GPU 쪽 검사에서 하위 자원의 상태를 따라가는 것은 끈다. 소프트웨어 GPU(WARP)에서 같은 시험을 열다섯 번 돌리면 두 번은 옮긴 상태를 옮기기 앞의 것으로 읽고 틀렸다고 한다. (2026-12-27, 윈도우 서버 2025 의 26100.33648. 걸린 회에도 명령 목록에 물은 상태는 모두 맞았고, 끈 뒤에는 스무 번 모두 0 이다)
///   상태는 명령을 적을 때마다 스스로 묻는다. (CommandStream::check_wanted_states) GPU 쪽 검사는 서술자와 버퍼의 범위를 본다.
///
/// # 인자
/// - `is_gpu_checked`: 셰이더가 읽고 쓰는 자리까지 GPU 에서 볼지. (GPU-based validation, 많이 느리다)
///
/// # 돌려줌
/// 켰으면 Ok, 검사 층이 없는 기계면 까닭.
//==============================================================================
pub(crate) fn enable_debug_layer(is_gpu_checked: bool) -> Result<(), String> {
	let mut debug: Option<ID3D12Debug> = None;
	// SAFETY: 결과의 자리를 준다.
	unsafe {
		explain("검사 층 열기", D3D12GetDebugInterface(&mut debug))?;
		let debug = take_result("검사 층 열기", debug)?;
		debug.EnableDebugLayer();
		if is_gpu_checked {
			explain("검사 층의 GPU 쪽 검사 열기", debug.cast::<ID3D12Debug1>())?.SetEnableGPUBasedValidation(true);
			if let Ok(debug) = debug.cast::<ID3D12Debug2>() {
				debug.SetGPUBasedValidationFlags(D3D12_GPU_BASED_VALIDATION_FLAGS_DISABLE_STATE_TRACKING);
			}
		}
	}
	Ok(())
}

//==============================================================================
/// 검사 층의 글을 받을 곳. (검사 층을 켰을 때만 있다)
/// - 물건을 짓고 지운 알림과, 자주 비우는 값이 아닌 색으로 비웠다는 알림은 받지 않는다. 뒤의 것은 틀린 것이 아니라 느릴 수 있다는 말이고, 비우는 색은 게임이 정한다.
//==============================================================================
fn open_information_queue(device: &ID3D12Device) -> Option<ID3D12InfoQueue> {
	let information_queue: ID3D12InfoQueue = device.cast().ok()?;
	let mut severity_list = [D3D12_MESSAGE_SEVERITY_INFO];
	let mut number_list = [D3D12_MESSAGE_ID_CLEARRENDERTARGETVIEW_MISMATCHINGCLEARVALUE, D3D12_MESSAGE_ID_CLEARDEPTHSTENCILVIEW_MISMATCHINGCLEARVALUE];
	let denied = D3D12_INFO_QUEUE_FILTER_DESC { NumSeverities: severity_list.len() as u32, pSeverityList: severity_list.as_mut_ptr(), NumIDs: number_list.len() as u32, pIDList: number_list.as_mut_ptr(), ..Default::default() };
	// SAFETY: 목록들은 부르는 동안 살아 있다.
	unsafe {
		let _ = information_queue.AddStorageFilterEntries(&D3D12_INFO_QUEUE_FILTER { DenyList: denied, ..Default::default() });
	}
	Some(information_queue)
}
