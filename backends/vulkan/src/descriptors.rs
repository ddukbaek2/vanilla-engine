//==============================================================================
//! 서술자 집합. (배치와 모음과 기억)
//! - 집합은 넷이다. 정점의 텍스처(0), 정점의 유니폼 블록(1), 조각의 텍스처(2), 조각의 유니폼 블록(3). (shaderpack.rs 의 머리말)
//! - 집합의 내용은 걸 것들의 번호로 기억한다. 같은 조합이면 앞서 적은 집합을 그대로 건다. 번호는 다시 쓰지 않으므로, 놓은 것을 가리키는 집합이 다시 걸리지 않는다.
//! - 유니폼 블록은 동적 자리로 건다. 고리 버퍼의 자리가 그리기마다 달라도 집합은 하나다. 블록이 이 GPU 의 한도보다 많은 배치만 자리까지 집합에 적는다.
//! - 오래 쓰지 않은 집합은 GPU 가 다 쓴 뒤에 다시 적어 쓴다.
//==============================================================================
use crate::gpu::{explain, Gpu};
use crate::monitor::{add_count, MonitorCounts};
use ash::vk;
use std::rc::Rc;
use std::sync::Arc;
use vanilla::graphicsdevice::shaderpack::{ShaderReflection, FRAGMENT_STAGE, VERTEX_STAGE};
use vanilla_backendshared::QuickTable;

/// 집합의 수.
pub(crate) const SET_COUNT: usize = 4;
/// 처음 짓는 모음이 담는 집합의 수. (모자라면 두 배씩 늘린다)
const FIRST_POOL_SET_COUNT: u32 = 16;
/// 모음 하나가 담는 집합의 가장 큰 수.
const MAXIMUM_POOL_SET_COUNT: u32 = 512;
/// 이만큼의 묶음 동안 쓰지 않은 집합은 다시 적어 쓴다.
const IDLE_SERIAL_COUNT: u64 = 64;

//==============================================================================
/// 텍스처의 집합 번호.
//==============================================================================
pub(crate) const fn read_texture_set(stage: usize) -> usize {
	stage * 2
}

//==============================================================================
/// 유니폼 블록의 집합 번호.
//==============================================================================
pub(crate) const fn read_block_set(stage: usize) -> usize {
	stage * 2 + 1
}

/// 유니폼 블록 하나가 어디서 오는지.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum BlockSource {
	/// 그 단계의 느슨한 유니폼.
	Loose,
	/// 이름 있는 블록. (되비추기 자료의 번호)
	Named(usize),
}

/// 유니폼 블록의 집합의 칸 하나.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct BlockSlot {
	pub(crate) binding: u32,
	pub(crate) byte_count: u32,
	pub(crate) source: BlockSource,
}

/// 배치의 꼴. (같으면 나눠 쓴다)
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct LayoutKey {
	/// 단계마다 샘플러의 자리와 수. (자리의 차례)
	samplers: [Vec<(u32, u32)>; 2],
	/// 단계마다 유니폼 블록. (자리의 차례)
	blocks: [Vec<BlockSlot>; 2],
	/// 두 단계가 읽는 푸시 상수의 바이트.
	constant_byte_count: u32,
}

impl LayoutKey {
	//==============================================================================
	/// 셰이더의 되비추기 자료로 꼴 정하기.
	//==============================================================================
	pub(crate) fn new(reflection: &ShaderReflection) -> LayoutKey {
		let list_samplers = |stage: usize| {
			let mut slot_list: Vec<(u32, u32)> = reflection.samplers.iter().filter_map(|sampler| sampler.slots[stage].map(|slot| (slot, sampler.count))).collect();
			slot_list.sort_unstable();
			slot_list
		};
		let list_blocks = |stage: usize| {
			let loose_slot = reflection.loose_blocks[stage].map(|block| BlockSlot { binding: block.binding, byte_count: block.byte_count, source: BlockSource::Loose });
			let named_slots = reflection.blocks.iter().enumerate().filter_map(|(index, block)| block.bindings[stage].map(|binding| BlockSlot { binding, byte_count: block.byte_count, source: BlockSource::Named(index) }));
			let mut slot_list: Vec<BlockSlot> = loose_slot.into_iter().chain(named_slots).collect();
			slot_list.sort_unstable_by_key(|slot| slot.binding);
			slot_list
		};
		LayoutKey { samplers: [VERTEX_STAGE, FRAGMENT_STAGE].map(list_samplers), blocks: [VERTEX_STAGE, FRAGMENT_STAGE].map(list_blocks), constant_byte_count: 0 }
	}

	//==============================================================================
	/// 장치가 스스로 그리는 네모의 꼴. (조각이 읽는 텍스처 하나와 푸시 상수)
	//==============================================================================
	pub(crate) fn new_for_quads(constant_byte_count: u32) -> LayoutKey {
		LayoutKey { samplers: [Vec::new(), vec![(0, 1)]], constant_byte_count, ..LayoutKey::default() }
	}
}

/// 파이프라인의 배치 하나. (장치가 사는 동안 남는다)
pub(crate) struct LayoutObject {
	gpu: Arc<Gpu>,
	/// 겹치지 않는 번호. (0 부터)
	pub(crate) index: usize,
	set_layout_list: Vec<vk::DescriptorSetLayout>,
	pub(crate) layout: vk::PipelineLayout,
	/// 단계마다 샘플러의 자리와 수.
	pub(crate) samplers: [Vec<(u32, u32)>; 2],
	/// 단계마다 유니폼 블록.
	pub(crate) blocks: [Vec<BlockSlot>; 2],
	/// 유니폼 블록을 동적 자리로 거는지.
	pub(crate) is_dynamic: bool,
}

//==============================================================================
/// 단계 하나의 표시.
//==============================================================================
const fn read_stage_flags(stage: usize) -> vk::ShaderStageFlags {
	if stage == VERTEX_STAGE { vk::ShaderStageFlags::VERTEX } else { vk::ShaderStageFlags::FRAGMENT }
}

impl LayoutObject {
	//==============================================================================
	/// 꼴대로 짓기.
	///
	/// # 인자
	/// - `gpu`: 장치.
	/// - `key`: 꼴.
	/// - `index`: 겹치지 않는 번호.
	//==============================================================================
	pub(crate) fn new(gpu: &Arc<Gpu>, key: &LayoutKey, index: usize) -> Result<LayoutObject, String> {
		let is_dynamic = key.blocks.iter().map(Vec::len).sum::<usize>() <= gpu.features.maximum_dynamic_block_count;
		// 짓다가 실패하면 앞에 지은 것은 이 물건이 버린다.
		let mut object = LayoutObject { gpu: gpu.clone(), index, set_layout_list: Vec::with_capacity(SET_COUNT), layout: vk::PipelineLayout::null(), samplers: key.samplers.clone(), blocks: key.blocks.clone(), is_dynamic };
		for stage in [VERTEX_STAGE, FRAGMENT_STAGE] {
			let stage_flags = read_stage_flags(stage);
			let texture_list: Vec<vk::DescriptorSetLayoutBinding> = key.samplers[stage].iter().map(|(slot, count)| vk::DescriptorSetLayoutBinding { binding: *slot, descriptor_type: vk::DescriptorType::COMBINED_IMAGE_SAMPLER, descriptor_count: *count, stage_flags, ..Default::default() }).collect();
			let block_list: Vec<vk::DescriptorSetLayoutBinding> = key.blocks[stage].iter().map(|slot| vk::DescriptorSetLayoutBinding { binding: slot.binding, descriptor_type: object.get_block_type(), descriptor_count: 1, stage_flags, ..Default::default() }).collect();
			for binding_list in [texture_list, block_list] {
				let information = vk::DescriptorSetLayoutCreateInfo::default().bindings(&binding_list);
				// SAFETY: 서술자가 가리키는 목록은 부르는 동안 살아 있다.
				object.set_layout_list.push(explain("서술자 집합의 배치 짓기", unsafe { gpu.device.create_descriptor_set_layout(&information, None) })?);
			}
		}
		let constant_list = [vk::PushConstantRange { stage_flags: vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT, offset: 0, size: key.constant_byte_count }];
		let mut information = vk::PipelineLayoutCreateInfo::default().set_layouts(&object.set_layout_list);
		if key.constant_byte_count > 0 {
			information = information.push_constant_ranges(&constant_list);
		}
		// SAFETY: 위와 같다.
		object.layout = explain("파이프라인의 배치 짓기", unsafe { gpu.device.create_pipeline_layout(&information, None) })?;
		Ok(object)
	}

	//==============================================================================
	/// 유니폼 블록을 거는 갈래.
	//==============================================================================
	fn get_block_type(&self) -> vk::DescriptorType {
		if self.is_dynamic { vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC } else { vk::DescriptorType::UNIFORM_BUFFER }
	}

	//==============================================================================
	/// 집합 하나에 드는 서술자의 갈래와 수. (비어 있으면 0)
	//==============================================================================
	fn read_descriptor_count(&self, set_index: usize) -> (vk::DescriptorType, u32) {
		let stage = set_index / 2;
		if set_index == read_texture_set(stage) {
			return (vk::DescriptorType::COMBINED_IMAGE_SAMPLER, self.samplers[stage].iter().map(|(_, count)| count).sum());
		}
		(self.get_block_type(), self.blocks[stage].len() as u32)
	}
}

impl Drop for LayoutObject {
	//==============================================================================
	/// 버리기. (GPU 가 쉬고 있을 때)
	//==============================================================================
	fn drop(&mut self) {
		// SAFETY: 이 장치의 것들을 한 번씩 버린다. (빈 것은 드라이버가 넘긴다)
		unsafe {
			self.gpu.device.destroy_pipeline_layout(self.layout, None);
			for set_layout in &self.set_layout_list {
				self.gpu.device.destroy_descriptor_set_layout(*set_layout, None);
			}
		}
	}
}

/// 텍스처 하나를 집합에 적을 것.
#[derive(Clone, Copy)]
pub(crate) struct TextureChoice {
	pub(crate) view: vk::ImageView,
	pub(crate) view_number: u32,
	pub(crate) sampler: vk::Sampler,
	pub(crate) sampler_number: u32,
	pub(crate) is_depth: bool,
}

/// 유니폼 블록 하나에 걸 것.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct BlockChoice {
	pub(crate) buffer: vk::Buffer,
	/// 버퍼의 번호. (0 은 아직 고르지 않은 것)
	pub(crate) number: u32,
	pub(crate) byte_offset: u32,
}

impl BlockChoice {
	/// 고르지 않은 것.
	pub(crate) const EMPTY: BlockChoice = BlockChoice { buffer: vk::Buffer::null(), number: 0, byte_offset: 0 };
}

/// 적어 둔 집합 하나.
struct SetRecord {
	set: vk::DescriptorSet,
	last_use_serial: u64,
}

/// 한 배치의 한 집합의 것들.
#[derive(Default)]
struct SetTable {
	record_table: QuickTable<Box<[u32]>, SetRecord>,
	/// 다시 적어 쓸 수 있는 것.
	free_list: Vec<vk::DescriptorSet>,
	/// 다음에 짓는 모음이 담을 수.
	next_pool_set_count: u32,
}

/// 집합들과 모음들.
pub(crate) struct DescriptorTables {
	gpu: Arc<Gpu>,
	monitor: Rc<MonitorCounts>,
	/// 배치의 번호와 집합의 번호마다.
	set_table_list: Vec<[SetTable; SET_COUNT]>,
	pool_list: Vec<vk::DescriptorPool>,
	/// 열쇠를 모으는 자리. (그리기마다 메모리를 새로 받지 않게 돌려 쓴다)
	key_scratch: Vec<u32>,
	last_trim_serial: u64,
}

impl DescriptorTables {
	//==============================================================================
	/// 빈 것.
	//==============================================================================
	pub(crate) fn new(gpu: Arc<Gpu>, monitor: Rc<MonitorCounts>) -> DescriptorTables {
		DescriptorTables { gpu, monitor, set_table_list: Vec::new(), pool_list: Vec::new(), key_scratch: Vec::new(), last_trim_serial: 0 }
	}

	//==============================================================================
	/// 텍스처의 집합. (같은 조합이 있으면 그것)
	///
	/// # 인자
	/// - `layout`: 배치.
	/// - `stage`: 단계.
	/// - `choice_list`: 걸 것. (배치의 칸의 차례로, 배열은 원소마다)
	/// - `serial`: 지금 모으는 묶음의 차례.
	//==============================================================================
	pub(crate) fn find_texture_set(&mut self, layout: &LayoutObject, stage: usize, choice_list: &[TextureChoice], serial: u64) -> Result<vk::DescriptorSet, String> {
		let mut key = std::mem::take(&mut self.key_scratch);
		key.clear();
		key.extend(choice_list.iter().flat_map(|choice| [choice.view_number, choice.sampler_number]));
		let result = self.find_set(layout, read_texture_set(stage), &key, serial, |device, set| {
			let image_list: Vec<vk::DescriptorImageInfo> = choice_list.iter().map(|choice| vk::DescriptorImageInfo { sampler: choice.sampler, image_view: choice.view, image_layout: if choice.is_depth { vk::ImageLayout::DEPTH_STENCIL_READ_ONLY_OPTIMAL } else { vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL } }).collect();
			let mut write_list = Vec::with_capacity(layout.samplers[stage].len());
			let mut first = 0;
			for (slot, count) in &layout.samplers[stage] {
				let last = first + *count as usize;
				write_list.push(vk::WriteDescriptorSet::default().dst_set(set).dst_binding(*slot).descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER).image_info(&image_list[first..last]));
				first = last;
			}
			// SAFETY: GPU 가 쓰지 않는 집합이고, 보기와 샘플러는 살아 있다.
			unsafe {
				device.update_descriptor_sets(&write_list, &[]);
			}
		});
		self.key_scratch = key;
		result
	}

	//==============================================================================
	/// 유니폼 블록의 집합. (같은 조합이 있으면 그것, 동적 자리는 열쇠에 들지 않는다)
	///
	/// # 인자
	/// - `layout`: 배치.
	/// - `stage`: 단계.
	/// - `choice_list`: 걸 것. (배치의 칸의 차례로)
	/// - `serial`: 지금 모으는 묶음의 차례.
	//==============================================================================
	pub(crate) fn find_block_set(&mut self, layout: &LayoutObject, stage: usize, choice_list: &[BlockChoice], serial: u64) -> Result<vk::DescriptorSet, String> {
		let mut key = std::mem::take(&mut self.key_scratch);
		key.clear();
		key.extend(choice_list.iter().map(|choice| choice.number));
		if !layout.is_dynamic {
			key.extend(choice_list.iter().map(|choice| choice.byte_offset));
		}
		let result = self.find_set(layout, read_block_set(stage), &key, serial, |device, set| {
			let buffer_list: Vec<vk::DescriptorBufferInfo> = layout.blocks[stage].iter().zip(choice_list).map(|(slot, choice)| vk::DescriptorBufferInfo { buffer: choice.buffer, offset: if layout.is_dynamic { 0 } else { u64::from(choice.byte_offset) }, range: u64::from(slot.byte_count) }).collect();
			let write_list: Vec<vk::WriteDescriptorSet> = layout.blocks[stage].iter().zip(&buffer_list).map(|(slot, buffer)| vk::WriteDescriptorSet::default().dst_set(set).dst_binding(slot.binding).descriptor_type(layout.get_block_type()).buffer_info(std::slice::from_ref(buffer))).collect();
			// SAFETY: GPU 가 쓰지 않는 집합이고, 버퍼는 살아 있다.
			unsafe {
				device.update_descriptor_sets(&write_list, &[]);
			}
		});
		self.key_scratch = key;
		result
	}

	//==============================================================================
	/// 열쇠에 맞는 집합. (없으면 하나를 받아 적는다)
	//==============================================================================
	fn find_set(&mut self, layout: &LayoutObject, set_index: usize, key: &[u32], serial: u64, write: impl FnOnce(&ash::Device, vk::DescriptorSet)) -> Result<vk::DescriptorSet, String> {
		if self.set_table_list.len() <= layout.index {
			self.set_table_list.resize_with(layout.index + 1, Default::default);
		}
		let table = &mut self.set_table_list[layout.index][set_index];
		if let Some(record) = table.record_table.get_mut(key) {
			record.last_use_serial = serial;
			return Ok(record.set);
		}
		if table.free_list.is_empty() {
			let set_count = table.next_pool_set_count.max(FIRST_POOL_SET_COUNT);
			table.next_pool_set_count = (set_count * 2).min(MAXIMUM_POOL_SET_COUNT);
			let (descriptor_type, descriptor_count) = layout.read_descriptor_count(set_index);
			let size_list = [vk::DescriptorPoolSize { ty: descriptor_type, descriptor_count: descriptor_count * set_count }];
			let device = &self.gpu.device;
			// SAFETY: 막 지은 모음에서 그 크기만큼 받는다. 받지 못한 모음도 목록에 남아 끝에 버려진다.
			unsafe {
				let pool = explain("서술자의 모음 짓기", device.create_descriptor_pool(&vk::DescriptorPoolCreateInfo::default().max_sets(set_count).pool_sizes(&size_list), None))?;
				self.pool_list.push(pool);
				let layout_list = vec![layout.set_layout_list[set_index]; set_count as usize];
				table.free_list = explain("서술자 집합 받기", device.allocate_descriptor_sets(&vk::DescriptorSetAllocateInfo::default().descriptor_pool(pool).set_layouts(&layout_list)))?;
			}
		}
		let Some(set) = table.free_list.pop() else {
			return Err(String::from("Vulkan 장치: 서술자 집합을 받지 못했습니다."));
		};
		write(&self.gpu.device, set);
		add_count(&self.monitor.descriptor_set_count, 1);
		table.record_table.insert(key.into(), SetRecord { set, last_use_serial: serial });
		Ok(set)
	}

	//==============================================================================
	/// 오래 쓰지 않은 집합을 다시 쓸 수 있게 돌려놓기. (프레임의 머리에서 부른다)
	///
	/// # 인자
	/// - `serials`: 지금 모으는 차례와 GPU 가 끝낸 차례.
	//==============================================================================
	pub(crate) fn trim(&mut self, serials: [u64; 2]) {
		let [serial, completed_serial] = serials;
		if serial < self.last_trim_serial + IDLE_SERIAL_COUNT {
			return;
		}
		self.last_trim_serial = serial;
		for table in self.set_table_list.iter_mut().flatten() {
			let free_list = &mut table.free_list;
			table.record_table.retain(|_, record| {
				let is_kept = record.last_use_serial > completed_serial || record.last_use_serial + IDLE_SERIAL_COUNT > serial;
				if !is_kept {
					free_list.push(record.set);
				}
				is_kept
			});
		}
	}
}

impl Drop for DescriptorTables {
	//==============================================================================
	/// 버리기. (GPU 가 쉬고 있을 때)
	//==============================================================================
	fn drop(&mut self) {
		for pool in &self.pool_list {
			// SAFETY: 이 장치의 것을 한 번 버린다.
			unsafe {
				self.gpu.device.destroy_descriptor_pool(*pool, None);
			}
		}
	}
}
