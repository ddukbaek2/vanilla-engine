//==============================================================================
//! 명령의 흐름. (명령 버퍼를 열고 내고 기다리기, 장벽 모으기, 렌더 패스의 여닫음, GPU 시간 재기)
//! - 한 번에 내는 묶음은 명령 버퍼 둘이다: 앞 명령(prelude)과 본 명령(main). 앞 명령에는 본 명령이 이 묶음에서 아직 쓰지 않은 텍스처의 올리기와 장벽, 버퍼 쓰기만 모은다. 그래서 패스가 열린 채로 받은 쓰기가 앞선 그리기 사이에 끼지 않고, 렌더 패스도 끊기지 않는다.
//! - 낼 때마다 차례 번호(serial)가 하나 오르고 펜스 하나를 건다. 자원은 마지막으로 쓴 차례를 기억하고, 끝난 차례(completed_serial)와 견줘 다시 써도 되는지 안다. 기다리는 곳은 프레임 열기, 되읽기, wait_idle 뿐이다.
//! - 이미지의 상태는 하위 자원마다 적는 차례대로 센다. 앞 명령이 쓰는 이미지는 본 명령이 이 묶음에서 아직 쓰지 않은 것이라 두 버퍼의 상태가 이어진다.
//!   장벽은 버퍼마다 모아 두었다가, 본 명령은 렌더 패스를 열거나 옮기기 앞에, 앞 명령은 옮기기 앞과 끝에 한 번에 낸다. 렌더 패스 안에서는 장벽을 내지 못하므로, 본 명령에 장벽이나 옮기기를 적으려면 연 렌더 패스를 먼저 닫는다. (내용은 남아 이어 그린다)
//! - 같은 판에 이어 그리는 렌더 패스 사이의 차례는 장벽이 아니라 렌더 패스의 의존이 지킨다. (renderpass.rs)
//! - 잃은 장치에서도 엔진은 그 프레임을 끝까지 부른다. 명령은 적기만 하고 내지 않으며, 끝나지 않을 것을 오래 기다리지 않는다.
//! - GPU 시각은 렌더 패스 밖에서만 찍는다. 타일로 그리는 GPU 는 패스 가운데의 시각을 가르지 못한다.
//==============================================================================
use crate::gpu::{explain, Gpu};
use crate::memory::{BufferSlice, Graveyard};
use crate::monitor::{add_count, MonitorCounts};
use crate::texture::{ImageState, Subresources, TextureResource};
use ash::vk;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;

/// GPU 가 끝내지 않은 묶음의 한도.
const MAXIMUM_SUBMISSION_COUNT: usize = 24;
/// 시각을 찍는 칸의 수. (재기 하나에 둘)
const TIMESTAMP_COUNT: u32 = 512;
/// 잃은 장치에 앞서 낸 명령을 기다리는 가장 긴 시간. (나노초, 진짜로 잃었으면 바로 돌아오고, 잃은 척한 장치는 그 안에 끝난다)
pub(crate) const LOST_WAIT_NANOSECOND_COUNT: u64 = 2_000_000_000;

/// 명령 버퍼 하나와 그 메모리.
#[derive(Clone, Copy)]
struct CommandPair {
	pool: vk::CommandPool,
	buffer: vk::CommandBuffer,
}

/// 낸 묶음 하나.
struct Submission {
	serial: u64,
	fence: vk::Fence,
	pair_list: Vec<CommandPair>,
}

/// GPU 시간 재기 하나.
struct TimerRecord {
	index: u32,
	/// 시각을 찍는 칸의 처음. (시작과 끝이 이어진 둘)
	first_query: u32,
	/// 끝을 찍은 차례. (아직 닫지 않았으면 None)
	end_serial: Option<u64>,
}

/// 모아 둔 장벽 하나.
struct PendingBarrier {
	image: vk::Image,
	aspects: vk::ImageAspectFlags,
	is_depth: bool,
	/// 3D 면 층을 모두로 적는다. (깊이를 층으로 세는 새 확장에서도 뜻이 같게)
	is_volume: bool,
	selection: Subresources,
	before: ImageState,
	after: ImageState,
}

//==============================================================================
/// 두 구간이 겹치는지.
//==============================================================================
fn is_overlapped(left: &Subresources, right: &Subresources) -> bool {
	left.first_level < right.first_level + right.level_count && right.first_level < left.first_level + left.level_count && left.first_slice < right.first_slice + right.slice_count && right.first_slice < left.first_slice + left.slice_count
}

//==============================================================================
/// 명령 버퍼 열기.
//==============================================================================
fn open_buffer(device: &ash::Device, buffer: vk::CommandBuffer) -> Result<(), String> {
	// SAFETY: 쉬는 버퍼이고, 한 번만 낸다.
	explain("명령 버퍼 열기", unsafe { device.begin_command_buffer(buffer, &vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT)) })
}

//==============================================================================
/// 새 명령 버퍼 짓기. (연 채로 준다)
//==============================================================================
fn create_pair(gpu: &Gpu) -> Result<CommandPair, String> {
	let device = &gpu.device;
	// SAFETY: 이 장치의 것이고, 뒤가 실패하면 앞의 것을 바로 버린다.
	unsafe {
		let pool = explain("명령 버퍼의 메모리 받기", device.create_command_pool(&vk::CommandPoolCreateInfo::default().flags(vk::CommandPoolCreateFlags::TRANSIENT).queue_family_index(gpu.queue_family), None))?;
		let information = vk::CommandBufferAllocateInfo::default().command_pool(pool).level(vk::CommandBufferLevel::PRIMARY).command_buffer_count(1);
		let result = explain("명령 버퍼 짓기", device.allocate_command_buffers(&information)).and_then(|buffer_list| open_buffer(device, buffer_list[0]).map(|_| CommandPair { pool, buffer: buffer_list[0] }));
		result.inspect_err(|_| device.destroy_command_pool(pool, None))
	}
}

/// 명령의 흐름.
pub(crate) struct CommandStream {
	gpu: Arc<Gpu>,
	main: Option<CommandPair>,
	prelude: Option<CommandPair>,
	/// 본 명령 버퍼를 연 횟수. (패스가 제 상태를 다시 걸지 본다)
	pub(crate) main_generation: u64,
	/// 렌더 패스를 연 횟수.
	render_generation: u64,
	/// 렌더 패스가 열려 있는지.
	is_rendering: bool,
	/// 이 앞 명령에서 버퍼에 옮겨 쓴 것이 있는지.
	is_buffer_written: bool,
	/// 이 묶음에서 먼저 낸 앞 명령.
	executed_list: Vec<CommandPair>,
	free_pair_list: Vec<CommandPair>,
	free_fence_list: Vec<vk::Fence>,
	/// 본 명령과 앞 명령의 모아 둔 장벽.
	main_barrier_list: Vec<PendingBarrier>,
	prelude_barrier_list: Vec<PendingBarrier>,
	/// 지금 모으는 묶음의 차례. (1 부터)
	serial: u64,
	completed_serial: u64,
	submission_list: VecDeque<Submission>,
	pub(crate) graveyard: Rc<Graveyard>,
	is_device_lost: bool,
	/// 장치를 잃은 뒤 명령 버퍼를 열지 못할 때 대신 받는 것. (처음부터 열어 두고, 닫지도 내지도 않는다)
	spare_pair: CommandPair,
	query_pool: Option<vk::QueryPool>,
	free_query_list: Vec<u32>,
	timer_list: Vec<TimerRecord>,
	/// 부름과 오류의 수.
	pub(crate) monitor: Rc<MonitorCounts>,
}

impl CommandStream {
	//==============================================================================
	/// 시작.
	///
	/// # 돌려줌
	/// 흐름. 짓지 못하면 까닭.
	//==============================================================================
	pub(crate) fn new(gpu: Arc<Gpu>, graveyard: Rc<Graveyard>, monitor: Rc<MonitorCounts>) -> Result<CommandStream, String> {
		let spare_pair = create_pair(&gpu)?;
		let query_pool = match gpu.features.timestamp_period {
			// SAFETY: 이 장치의 것이다.
			Some(_) => unsafe { gpu.device.create_query_pool(&vk::QueryPoolCreateInfo::default().query_type(vk::QueryType::TIMESTAMP).query_count(TIMESTAMP_COUNT), None) }.ok(),
			None => None,
		};
		Ok(CommandStream {
			gpu,
			main: None,
			prelude: None,
			main_generation: 0,
			render_generation: 0,
			is_rendering: false,
			is_buffer_written: false,
			executed_list: Vec::new(),
			free_pair_list: Vec::new(),
			free_fence_list: Vec::new(),
			main_barrier_list: Vec::new(),
			prelude_barrier_list: Vec::new(),
			serial: 1,
			completed_serial: 0,
			submission_list: VecDeque::new(),
			graveyard,
			is_device_lost: false,
			spare_pair,
			query_pool,
			free_query_list: (0..TIMESTAMP_COUNT / 2).rev().map(|index| index * 2).collect(),
			timer_list: Vec::new(),
			monitor,
		})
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
	/// 장치를 잃었는지.
	//==============================================================================
	pub(crate) fn is_device_lost(&self) -> bool {
		self.is_device_lost
	}

	//==============================================================================
	/// 장치를 잃었다고 적기. (다음 begin_frame 이나 end_frame 이 DeviceLost 를 준다, 시험은 이것을 바로 불러 잃은 척한다)
	/// - 이 뒤로는 낸 명령이 모두 끝난 것으로 친다. 명령이 아직 자원을 쓰고 있으면 안 되므로 여기서 한 번 기다린다.
	//==============================================================================
	pub(crate) fn note_lost(&mut self) {
		if std::mem::replace(&mut self.is_device_lost, true) {
			return;
		}
		let fence_list: Vec<vk::Fence> = self.submission_list.iter().map(|submission| submission.fence).filter(|fence| *fence != vk::Fence::null()).collect();
		// SAFETY: 이 장치의 펜스와 큐다. 잃은 장치면 끝나지 않아도 돌아온다.
		unsafe {
			if !fence_list.is_empty() {
				let _ = self.gpu.device.wait_for_fences(&fence_list, true, LOST_WAIT_NANOSECOND_COUNT);
			}
			// 먼저 낸 앞 명령에는 펜스가 없다.
			if !self.executed_list.is_empty() {
				let _ = self.gpu.device.queue_wait_idle(self.gpu.queue);
			}
		}
	}

	//==============================================================================
	/// GPU 시간을 잴 수 있는지.
	//==============================================================================
	pub(crate) fn has_timer(&self) -> bool {
		self.query_pool.is_some()
	}

	//==============================================================================
	/// 실패를 적고 세기. (장치를 잃은 뒤의 실패는 모두 그 탓이라 다시 적지 않는다)
	//==============================================================================
	pub(crate) fn check_result<T>(&mut self, what: &str, result: Result<T, vk::Result>) -> Option<T> {
		match result {
			Ok(value) => {
				Some(value)
			}
			Err(error) => {
				if !self.is_device_lost {
					add_count(&self.monitor.error_count, 1);
					eprintln!("Vulkan 장치: {} 에 실패했습니다. ({:?} {})", what, error.as_raw(), error);
					if error == vk::Result::ERROR_DEVICE_LOST {
						self.note_lost();
					}
				}
				None
			}
		}
	}

	//==============================================================================
	/// 새 명령 버퍼. (쉬는 것이 있으면 그것)
	//==============================================================================
	fn open_pair(&mut self) -> CommandPair {
		add_count(&self.monitor.command_buffer_count, 1);
		let device = &self.gpu.device;
		let known_pair = self.free_pair_list.pop();
		// SAFETY: 쉬는 것은 GPU 가 다 끝낸 것이고, 새것은 막 지었다.
		let result = unsafe {
			let pair = match known_pair {
				Some(pair) => {
					explain("명령 버퍼의 메모리 비우기", device.reset_command_pool(pair.pool, vk::CommandPoolResetFlags::empty())).map(|_| pair)
				}
				None => {
					create_pair(&self.gpu)
				}
			};
			match pair {
				// 새것은 열린 채로 온다.
				Ok(pair) if known_pair.is_some() => open_buffer(device, pair.buffer).map(|_| pair),
				pair => pair,
			}
		};
		match result {
			Ok(pair) => {
				pair
			}
			Err(_) if self.is_device_lost => {
				self.spare_pair
			}
			Err(error) => {
				panic!("{} 메모리가 모자랍니다.", error);
			}
		}
	}

	//==============================================================================
	/// 본 명령 버퍼. (없으면 연다, 렌더 패스와 모아 둔 장벽은 그대로 둔다)
	//==============================================================================
	#[inline]
	pub(crate) fn open_main(&mut self) -> vk::CommandBuffer {
		if let Some(pair) = &self.main {
			return pair.buffer;
		}
		let pair = self.open_pair();
		self.main = Some(pair);
		self.main_generation += 1;
		pair.buffer
	}

	//==============================================================================
	/// 렌더 패스를 닫고 모아 둔 장벽을 낸 본 명령 버퍼. (옮기는 명령 앞에)
	//==============================================================================
	pub(crate) fn open_ready_main(&mut self) -> vk::CommandBuffer {
		let buffer = self.open_main();
		self.suspend_rendering();
		self.flush_main_barriers();
		buffer
	}

	//==============================================================================
	/// 앞 명령 버퍼. (없으면 연다, 모아 둔 장벽은 내지 않는다)
	//==============================================================================
	fn open_prelude(&mut self) -> vk::CommandBuffer {
		if let Some(pair) = &self.prelude {
			return pair.buffer;
		}
		let pair = self.open_pair();
		self.prelude = Some(pair);
		pair.buffer
	}

	//==============================================================================
	/// 모아 둔 장벽을 낸 앞 명령 버퍼. (옮기는 명령 앞에)
	//==============================================================================
	pub(crate) fn open_ready_prelude(&mut self) -> vk::CommandBuffer {
		let buffer = self.open_prelude();
		let mut barrier_list = std::mem::take(&mut self.prelude_barrier_list);
		self.record_barriers(buffer, &mut barrier_list);
		self.prelude_barrier_list = barrier_list;
		buffer
	}

	//==============================================================================
	/// 렌더 패스 열기. (모아 둔 장벽을 먼저 낸다)
	///
	/// # 돌려줌
	/// 연 번호. (is_rendering_as 에 준다)
	//==============================================================================
	pub(crate) fn begin_rendering(&mut self, information: &vk::RenderPassBeginInfo) -> u64 {
		let buffer = self.open_ready_main();
		// SAFETY: 렌더 패스와 프레임버퍼는 이 차례가 끝날 때까지 산다.
		unsafe {
			self.gpu.device.cmd_begin_render_pass(buffer, information, vk::SubpassContents::INLINE);
		}
		add_count(&self.monitor.render_pass_count, 1);
		add_count(&self.monitor.command_count, 1);
		self.is_rendering = true;
		self.render_generation += 1;
		self.render_generation
	}

	//==============================================================================
	/// 그 번호로 연 렌더 패스가 아직 열려 있는지.
	//==============================================================================
	#[inline]
	pub(crate) fn is_rendering_as(&self, generation: u64) -> bool {
		self.is_rendering && self.render_generation == generation
	}

	//==============================================================================
	/// 열린 렌더 패스 닫기. (판의 내용은 남는다, 열려 있지 않으면 하는 일이 없다)
	//==============================================================================
	pub(crate) fn suspend_rendering(&mut self) {
		if !self.is_rendering {
			return;
		}
		self.is_rendering = false;
		if let Some(pair) = &self.main {
			add_count(&self.monitor.command_count, 1);
			// SAFETY: 이 버퍼에서 연 것을 닫는다.
			unsafe {
				self.gpu.device.cmd_end_render_pass(pair.buffer);
			}
		}
	}

	//==============================================================================
	/// 본 명령의 모아 둔 장벽 내기. (렌더 패스 밖에서)
	//==============================================================================
	fn flush_main_barriers(&mut self) {
		if self.main_barrier_list.is_empty() {
			return;
		}
		debug_assert!(!self.is_rendering, "Vulkan 장치: 렌더 패스 안에서 장벽을 내려고 합니다.");
		let buffer = self.open_main();
		let mut barrier_list = std::mem::take(&mut self.main_barrier_list);
		self.record_barriers(buffer, &mut barrier_list);
		self.main_barrier_list = barrier_list;
	}

	//==============================================================================
	/// 장벽들을 한 번에 적고 비우기.
	//==============================================================================
	fn record_barriers(&self, buffer: vk::CommandBuffer, barrier_list: &mut Vec<PendingBarrier>) {
		if barrier_list.is_empty() {
			return;
		}
		let (mut source_stages, mut target_stages) = (vk::PipelineStageFlags::empty(), vk::PipelineStageFlags::empty());
		let image_barrier_list: Vec<vk::ImageMemoryBarrier> = barrier_list.drain(..).map(|barrier| {
			let (old_layout, before_stages, before_access) = barrier.before.read_access(barrier.is_depth);
			let (new_layout, after_stages, after_access) = barrier.after.read_access(barrier.is_depth);
			source_stages |= before_stages;
			target_stages |= after_stages;
			vk::ImageMemoryBarrier::default()
				.src_access_mask(before_access)
				.dst_access_mask(after_access)
				.old_layout(old_layout)
				.new_layout(new_layout)
				.src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
				.dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
				.image(barrier.image)
				.subresource_range(vk::ImageSubresourceRange { aspect_mask: barrier.aspects, base_mip_level: barrier.selection.first_level, level_count: barrier.selection.level_count, base_array_layer: barrier.selection.first_slice, layer_count: if barrier.is_volume { vk::REMAINING_ARRAY_LAYERS } else { barrier.selection.slice_count } })
		}).collect();
		add_count(&self.monitor.barrier_count, image_barrier_list.len() as u64);
		add_count(&self.monitor.barrier_call_count, 1);
		add_count(&self.monitor.command_count, 1);
		// SAFETY: 이미지는 무덤이 이 묶음이 끝날 때까지 붙든다.
		unsafe {
			self.gpu.device.cmd_pipeline_barrier(buffer, source_stages, target_stages, vk::DependencyFlags::empty(), &[], &[], &image_barrier_list);
		}
	}

	//==============================================================================
	/// 장벽 하나 모으기. (같은 하위 자원의 장벽이 이미 있으면 하나로 합친다)
	//==============================================================================
	fn push_barrier(&mut self, texture: &TextureResource, selection: Subresources, before: ImageState, after: ImageState, is_prelude: bool) {
		let find_barriers = |stream: &CommandStream| {
			let barrier_list = if is_prelude { &stream.prelude_barrier_list } else { &stream.main_barrier_list };
			let same_index = barrier_list.iter().position(|barrier| barrier.image == texture.image && barrier.selection == selection);
			let is_mixed = same_index.is_none() && barrier_list.iter().any(|barrier| barrier.image == texture.image && is_overlapped(&barrier.selection, &selection));
			(same_index, is_mixed)
		};
		let (same_index, is_mixed) = find_barriers(self);
		if is_mixed {
			if is_prelude {
				self.open_ready_prelude();
			}
			else {
				self.flush_main_barriers();
			}
		}
		let barrier_list = if is_prelude { &mut self.prelude_barrier_list } else { &mut self.main_barrier_list };
		if let Some(index) = same_index {
			let barrier = &mut barrier_list[index];
			barrier.after = after;
			// 제자리로 돌아온 것은 낼 것이 없다. (판끼리의 차례는 렌더 패스의 의존이 지킨다)
			if barrier.before == after && after != ImageState::CopyTarget {
				barrier_list.swap_remove(index);
			}
			return;
		}
		barrier_list.push(PendingBarrier { image: texture.image, aspects: texture.aspects, is_depth: texture.is_depth, is_volume: texture.is_volume, selection, before, after });
	}

	//==============================================================================
	/// 이미지의 하위 자원들을 한 상태로 옮기기. (장벽은 모아 둔다. 본 명령이면 부르는 쪽이 렌더 패스를 닫아 두거나, 다음 명령을 open_ready_main 으로 연다)
	///
	/// # 인자
	/// - `texture`: 이미지.
	/// - `selection`: 하위 자원들.
	/// - `state`: 바라는 상태.
	/// - `is_prelude`: 앞 명령에 적는지. (본 명령이 이 묶음에서 쓰지 않은 이미지만)
	/// - `is_ordered`: 이미 옮겨 쓰는 상태여도 앞선 쓰기와 차례를 지키는지.
	//==============================================================================
	pub(crate) fn transition(&mut self, texture: &TextureResource, selection: Subresources, state: ImageState, is_prelude: bool, is_ordered: bool) {
		texture.last_use_serial.set(self.serial);
		if !is_prelude {
			texture.main_use_serial.set(self.serial);
		}
		let needs_barrier = |current: ImageState| !current.covers(state) || is_ordered && current == ImageState::CopyTarget && state == ImageState::CopyTarget;
		let mut state_table = texture.state_table.borrow_mut();
		let is_whole = texture.is_whole(selection);
		if let Some(current) = state_table.uniform {
			if !needs_barrier(current) {
				return;
			}
			if is_whole {
				self.push_barrier(texture, selection, current, state, is_prelude);
				state_table.uniform = Some(state);
				return;
			}
			state_table.state_list.clear();
			state_table.state_list.resize(texture.count_subresources() as usize, current);
			state_table.uniform = None;
		}
		for slice in selection.first_slice..selection.first_slice + selection.slice_count {
			for level in selection.first_level..selection.first_level + selection.level_count {
				let subresource = texture.read_subresource(level, slice);
				let current = state_table.state_list[subresource];
				if needs_barrier(current) {
					self.push_barrier(texture, Subresources::new_single(level, slice), current, state, is_prelude);
					state_table.state_list[subresource] = state;
				}
			}
		}
		let first = state_table.state_list[0];
		if state_table.state_list.iter().all(|other| *other == first) {
			state_table.uniform = Some(first);
		}
	}

	//==============================================================================
	/// 본 명령이 다음에 쓸 이미지를 그 상태로. (이 묶음에서 처음 쓰면 앞 명령에 적어 렌더 패스를 끊지 않고, 아니면 렌더 패스를 닫고 본 명령에 적는다)
	///
	/// # 인자
	/// - `texture`: 이미지.
	/// - `selection`: 하위 자원들.
	/// - `state`: 바라는 상태.
	//==============================================================================
	pub(crate) fn prepare_use(&mut self, texture: &TextureResource, selection: Subresources, state: ImageState) {
		if !texture.is_ready(selection, state) {
			let is_prelude = texture.main_use_serial.get() != self.serial;
			if !is_prelude {
				self.suspend_rendering();
			}
			self.transition(texture, selection, state, is_prelude, false);
		}
		texture.last_use_serial.set(self.serial);
		texture.main_use_serial.set(self.serial);
	}

	//==============================================================================
	/// 막 지은 판의 모든 단계와 층을 비우기. (색 0, 깊이 1, 스텐실 0. 앞 명령에 적는다. 나눠 받은 메모리에는 앞서 놓인 것이 남아 있다)
	///
	/// # 인자
	/// - `texture`: 막 지은 이미지.
	/// - `next_state`: 비운 뒤의 상태. (뒤따르는 올리기가 비우기와 차례를 지키게 옮겨 쓰는 상태로 두지 않는다)
	//==============================================================================
	pub(crate) fn clear_fresh_target(&mut self, texture: &TextureResource, next_state: ImageState) {
		let selection = texture.select_all();
		self.transition(texture, selection, ImageState::CopyTarget, true, false);
		let buffer = self.open_ready_prelude();
		let range = vk::ImageSubresourceRange { aspect_mask: texture.aspects, base_mip_level: 0, level_count: vk::REMAINING_MIP_LEVELS, base_array_layer: 0, layer_count: vk::REMAINING_ARRAY_LAYERS };
		// SAFETY: 모든 단계와 층을 옮겨 쓰는 상태로 바꾸었고, 이미지는 무덤이 이 묶음이 끝날 때까지 붙든다.
		unsafe {
			if texture.is_depth {
				self.gpu.device.cmd_clear_depth_stencil_image(buffer, texture.image, vk::ImageLayout::TRANSFER_DST_OPTIMAL, &vk::ClearDepthStencilValue { depth: 1.0, stencil: 0 }, &[range]);
			}
			else {
				self.gpu.device.cmd_clear_color_image(buffer, texture.image, vk::ImageLayout::TRANSFER_DST_OPTIMAL, &vk::ClearColorValue::default(), &[range]);
			}
		}
		add_count(&self.monitor.command_count, 1);
		self.transition(texture, selection, next_state, true, false);
	}

	//==============================================================================
	/// 버퍼에서 버퍼로 옮기기. (앞 명령에서)
	///
	/// # 인자
	/// - `source`: 원본.
	/// - `target`: 대상.
	/// - `target_offset`: 대상의 자리 안의 시작.
	/// - `byte_count`: 바이트.
	/// - `is_ordered`: 이 앞 명령에서 앞서 쓴 것과 겹칠 수 있는지.
	//==============================================================================
	pub(crate) fn copy_buffer(&mut self, source: &BufferSlice, target: &BufferSlice, target_offset: usize, byte_count: usize, is_ordered: bool) {
		source.mark_used(self.serial);
		target.mark_used(self.serial);
		let buffer = self.open_prelude();
		let region = vk::BufferCopy { src_offset: source.byte_offset as u64, dst_offset: (target.byte_offset + target_offset) as u64, size: byte_count as u64 };
		// SAFETY: 두 자리 모두 버퍼 안이고 겹치지 않는다. 버퍼는 이 명령이 끝날 때까지 산다.
		unsafe {
			if is_ordered && self.is_buffer_written {
				let barrier = vk::MemoryBarrier::default().src_access_mask(vk::AccessFlags::TRANSFER_WRITE).dst_access_mask(vk::AccessFlags::TRANSFER_READ | vk::AccessFlags::TRANSFER_WRITE);
				self.gpu.device.cmd_pipeline_barrier(buffer, vk::PipelineStageFlags::TRANSFER, vk::PipelineStageFlags::TRANSFER, vk::DependencyFlags::empty(), &[barrier], &[], &[]);
				add_count(&self.monitor.barrier_call_count, 1);
			}
			self.gpu.device.cmd_copy_buffer(buffer, source.chunk.buffer, target.chunk.buffer, &[region]);
		}
		self.is_buffer_written = true;
	}

	//==============================================================================
	/// 옮긴 것을 CPU 가 읽을 수 있게 하는 장벽. (되읽는 명령 뒤에)
	//==============================================================================
	pub(crate) fn publish_to_host(&self, buffer: vk::CommandBuffer) {
		let barrier = vk::MemoryBarrier::default().src_access_mask(vk::AccessFlags::TRANSFER_WRITE).dst_access_mask(vk::AccessFlags::HOST_READ);
		// SAFETY: 열린 명령 버퍼이고 렌더 패스 밖이다.
		unsafe {
			self.gpu.device.cmd_pipeline_barrier(buffer, vk::PipelineStageFlags::TRANSFER, vk::PipelineStageFlags::HOST, vk::DependencyFlags::empty(), &[barrier], &[], &[]);
		}
	}

	//==============================================================================
	/// 앞 명령의 끝에서 장벽을 내고 버퍼 닫기.
	//==============================================================================
	fn close_prelude(&mut self) -> Option<CommandPair> {
		if self.prelude.is_none() && self.prelude_barrier_list.is_empty() {
			return None;
		}
		let buffer = self.open_ready_prelude();
		if std::mem::take(&mut self.is_buffer_written) {
			let read_access = vk::AccessFlags::VERTEX_ATTRIBUTE_READ | vk::AccessFlags::INDEX_READ | vk::AccessFlags::UNIFORM_READ | vk::AccessFlags::TRANSFER_READ | vk::AccessFlags::TRANSFER_WRITE;
			let barrier = vk::MemoryBarrier::default().src_access_mask(vk::AccessFlags::TRANSFER_WRITE).dst_access_mask(read_access);
			let read_stages = vk::PipelineStageFlags::VERTEX_INPUT | vk::PipelineStageFlags::VERTEX_SHADER | vk::PipelineStageFlags::FRAGMENT_SHADER | vk::PipelineStageFlags::TRANSFER;
			add_count(&self.monitor.barrier_call_count, 1);
			// SAFETY: 열린 명령 버퍼다.
			unsafe {
				self.gpu.device.cmd_pipeline_barrier(buffer, vk::PipelineStageFlags::TRANSFER, read_stages, vk::DependencyFlags::empty(), &[barrier], &[], &[]);
			}
		}
		let pair = self.prelude.take()?;
		self.close_pair(pair)
	}

	//==============================================================================
	/// 명령 버퍼 닫기. (닫지 못하면 까닭을 적고, 내지 않는다)
	//==============================================================================
	fn close_pair(&mut self, pair: CommandPair) -> Option<CommandPair> {
		if pair.pool == self.spare_pair.pool {
			return None;
		}
		// SAFETY: 연 버퍼를 닫는다.
		let result = unsafe { self.gpu.device.end_command_buffer(pair.buffer) };
		if self.check_result("명령 버퍼 닫기", result).is_none() {
			self.free_pair_list.push(pair);
			return None;
		}
		Some(pair)
	}

	//==============================================================================
	/// 닫은 버퍼들을 큐에 내기.
	/// - 내지 못하면 그 펜스는 영영 켜지지 않는다. 메모리가 모자라 내지 못한 것도 이어 갈 길이 없으므로 장치를 잃은 것으로 친다.
	///
	/// # 인자
	/// - `pair_list`: 닫은 버퍼들.
	/// - `fence`: 끝나면 켤 펜스.
	/// - `window_semaphores`: 창의 버퍼에 그린 것이면, 버퍼를 받은 신호와 다 그리면 줄 신호.
	//==============================================================================
	fn execute(&mut self, pair_list: Vec<CommandPair>, fence: vk::Fence, window_semaphores: Option<[vk::Semaphore; 2]>) {
		let buffer_list: Vec<vk::CommandBuffer> = pair_list.iter().map(|pair| pair.buffer).collect();
		if !self.is_device_lost {
			let [acquired_list, rendered_list] = window_semaphores.map_or([None; 2], |semaphores| semaphores.map(Some));
			let mut information = vk::SubmitInfo::default().command_buffers(&buffer_list);
			if let (Some(acquired_semaphore), Some(rendered_semaphore)) = (&acquired_list, &rendered_list) {
				information = information.wait_semaphores(std::slice::from_ref(acquired_semaphore)).wait_dst_stage_mask(&[vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT]).signal_semaphores(std::slice::from_ref(rendered_semaphore));
			}
			// SAFETY: 모두 닫은 버퍼이고, 메모리는 그 차례가 끝날 때까지 쥔다. 큐는 이 스레드만 쓴다.
			let result = unsafe { self.gpu.device.queue_submit(self.gpu.queue, &[information], fence) };
			if self.check_result("명령 내기", result).is_none() {
				self.note_lost();
			}
		}
		self.executed_list.extend(pair_list);
	}

	//==============================================================================
	/// 앞 명령을 먼저 내기. (올릴 것이 많이 쌓였을 때, 차례는 그대로다)
	//==============================================================================
	pub(crate) fn commit_prelude(&mut self) {
		if let Some(pair) = self.close_prelude() {
			self.execute(vec![pair], vk::Fence::null(), None);
		}
	}

	//==============================================================================
	/// 모은 것을 내기. (모은 것이 없으면 하는 일이 없다)
	///
	/// # 돌려줌
	/// 낸 차례. (모은 것이 없으면 마지막으로 낸 차례)
	//==============================================================================
	pub(crate) fn submit(&mut self) -> u64 {
		self.submit_with_semaphores(None)
	}

	//==============================================================================
	/// 모은 것을 신호와 함께 내기. (신호를 주면 모은 것이 있어야 한다)
	///
	/// # 인자
	/// - `window_semaphores`: 창의 버퍼를 받은 신호와 다 그리면 줄 신호.
	///
	/// # 돌려줌
	/// 낸 차례.
	//==============================================================================
	pub(crate) fn submit_with_semaphores(&mut self, window_semaphores: Option<[vk::Semaphore; 2]>) -> u64 {
		self.suspend_rendering();
		self.flush_main_barriers();
		let mut pair_list: Vec<CommandPair> = self.close_prelude().into_iter().collect();
		if let Some(pair) = self.main.take() {
			pair_list.extend(self.close_pair(pair));
		}
		if !pair_list.is_empty() || !self.executed_list.is_empty() {
			// SAFETY: 쉬는 펜스는 끝난 묶음의 것이다.
			let result = unsafe {
				match self.free_fence_list.pop() {
					Some(fence) => self.gpu.device.reset_fences(&[fence]).map(|_| fence),
					None => self.gpu.device.create_fence(&vk::FenceCreateInfo::default(), None),
				}
			};
			let fence = self.check_result("펜스 짓기", result).unwrap_or(vk::Fence::null());
			self.execute(pair_list, fence, window_semaphores);
			self.submission_list.push_back(Submission { serial: self.serial, fence, pair_list: std::mem::take(&mut self.executed_list) });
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
	/// 끝난 묶음 거두기. (기다리지 않는다, 장치를 잃었으면 모두 끝난 것으로 친다)
	//==============================================================================
	pub(crate) fn collect(&mut self) {
		while let Some(submission) = self.submission_list.front() {
			if !self.is_device_lost && submission.fence != vk::Fence::null() {
				// SAFETY: 이 장치의 펜스의 값을 묻는다.
				let result = unsafe { self.gpu.device.get_fence_status(submission.fence) };
				if !self.check_result("펜스 묻기", result).unwrap_or(self.is_device_lost) {
					break;
				}
			}
			let Some(submission) = self.submission_list.pop_front() else {
				break;
			};
			self.completed_serial = submission.serial;
			self.free_pair_list.extend(submission.pair_list);
			if submission.fence != vk::Fence::null() {
				self.free_fence_list.push(submission.fence);
			}
		}
		self.graveyard.sweep(self.completed_serial);
	}

	//==============================================================================
	/// 그 차례가 끝날 때까지 기다리기. (낸 것만)
	//==============================================================================
	pub(crate) fn wait_for(&mut self, serial: u64) {
		if serial > self.completed_serial && serial < self.serial && !self.is_device_lost {
			let fence = self.submission_list.iter().find(|submission| submission.serial >= serial).map(|submission| submission.fence).filter(|fence| *fence != vk::Fence::null());
			if let Some(fence) = fence {
				// SAFETY: 이 장치의 펜스다. (장치를 잃어도 돌아온다)
				let result = unsafe { self.gpu.device.wait_for_fences(&[fence], true, u64::MAX) };
				self.check_result("펜스 기다리기", result);
			}
		}
		self.collect();
	}

	//==============================================================================
	/// 모은 것을 내고 큐가 쉴 때까지 기다리기. (넘기는 일이 기다리는 신호까지 끝난다)
	//==============================================================================
	pub(crate) fn drain(&mut self) {
		let serial = self.submit();
		self.wait_for(serial);
		// SAFETY: 큐는 이 스레드만 쓴다. 잃은 장치면 오류로 돌아온다.
		let result = unsafe { self.gpu.device.queue_wait_idle(self.gpu.queue) };
		self.check_result("큐가 쉬기를 기다리기", result);
	}

	//==============================================================================
	/// 재기 시작. (렌더 패스를 닫고 시각을 찍는다)
	///
	/// # 돌려줌
	/// 열었으면 true. (칸이 없으면 false)
	//==============================================================================
	pub(crate) fn begin_timer(&mut self, timer_index: u32) -> bool {
		self.delete_timer(timer_index);
		let (Some(query_pool), Some(first_query)) = (self.query_pool, self.free_query_list.pop()) else {
			return false;
		};
		let prelude_buffer = self.open_prelude();
		let buffer = self.open_ready_main();
		// SAFETY: 칸은 모음 안이고, 비우는 것은 앞서 같은 칸에 찍은 것이 끝난 뒤에 된다.
		unsafe {
			self.gpu.device.cmd_reset_query_pool(prelude_buffer, query_pool, first_query, 2);
			self.gpu.device.cmd_write_timestamp(buffer, vk::PipelineStageFlags::BOTTOM_OF_PIPE, query_pool, first_query);
		}
		self.timer_list.push(TimerRecord { index: timer_index, first_query, end_serial: None });
		true
	}

	//==============================================================================
	/// 재기 끝. (마지막에 연 것을 닫는다)
	//==============================================================================
	pub(crate) fn end_timer(&mut self) {
		let buffer = self.open_ready_main();
		let serial = self.serial;
		let (Some(timer), Some(query_pool)) = (self.timer_list.iter_mut().rev().find(|timer| timer.end_serial.is_none()), self.query_pool) else {
			return;
		};
		timer.end_serial = Some(serial);
		// SAFETY: 칸은 모음 안이다.
		unsafe {
			self.gpu.device.cmd_write_timestamp(buffer, vk::PipelineStageFlags::BOTTOM_OF_PIPE, query_pool, timer.first_query + 1);
		}
	}

	//==============================================================================
	/// 잰 시간.
	///
	/// # 돌려줌
	/// 나노초. 아직 나오지 않았거나 모르는 재기면 None.
	//==============================================================================
	pub(crate) fn read_timer(&mut self, timer_index: u32) -> Option<u64> {
		self.collect();
		let timer = self.timer_list.iter().find(|timer| timer.index == timer_index)?;
		if timer.end_serial? > self.completed_serial {
			return None;
		}
		let mut tick_list = [0u64; 2];
		// SAFETY: 두 칸 모두 찍은 묶음이 끝났다. (아직이면 실패로 돌아온다)
		unsafe { self.gpu.device.get_query_pool_results(self.query_pool?, timer.first_query, &mut tick_list, vk::QueryResultFlags::TYPE_64) }.ok()?;
		let features = &self.gpu.features;
		let tick_count = tick_list[1].wrapping_sub(tick_list[0]) & features.timestamp_mask;
		// 두 시각이 뒤집힌 것은 큰 수가 된다. 빈 구간으로 친다.
		let tick_count = if tick_list[1] & features.timestamp_mask < tick_list[0] & features.timestamp_mask && tick_count > features.timestamp_mask / 2 { 0 } else { tick_count };
		Some((tick_count as f64 * f64::from(features.timestamp_period?)) as u64)
	}

	//==============================================================================
	/// 재기 지우기. (아직 나오지 않은 것도, 칸은 바로 다시 쓴다. 비우는 명령이 앞의 것이 끝나기를 기다린다)
	//==============================================================================
	pub(crate) fn delete_timer(&mut self, timer_index: u32) {
		if let Some(position) = self.timer_list.iter().position(|timer| timer.index == timer_index) {
			self.free_query_list.insert(0, self.timer_list.remove(position).first_query);
		}
	}
}

impl Drop for CommandStream {
	//==============================================================================
	/// 버리기. (모으던 것은 내지 않고 버리고, 낸 것이 끝나기를 기다린다)
	//==============================================================================
	fn drop(&mut self) {
		let device = &self.gpu.device;
		// SAFETY: 이 장치의 것들을 GPU 가 다 쓴 뒤에 한 번씩 버린다. 잃은 장치면 끝나지 않을 수 있어 끝까지 기다리지 않는다.
		unsafe {
			let fence_list: Vec<vk::Fence> = self.submission_list.iter().map(|submission| submission.fence).filter(|fence| *fence != vk::Fence::null()).collect();
			if !fence_list.is_empty() {
				let _ = device.wait_for_fences(&fence_list, true, if self.is_device_lost { LOST_WAIT_NANOSECOND_COUNT } else { u64::MAX });
			}
			for fence in fence_list.into_iter().chain(self.free_fence_list.drain(..)) {
				device.destroy_fence(fence, None);
			}
			let pair_list = self.submission_list.iter().flat_map(|submission| submission.pair_list.iter()).chain(&self.free_pair_list).chain(&self.executed_list).chain(&self.main).chain(&self.prelude).filter(|pair| pair.pool != self.spare_pair.pool).chain([&self.spare_pair]);
			for pair in pair_list {
				device.destroy_command_pool(pair.pool, None);
			}
			if let Some(query_pool) = self.query_pool {
				device.destroy_query_pool(query_pool, None);
			}
		}
	}
}
