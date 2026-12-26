//==============================================================================
//! 앞단. (GL 식으로 걸어 온 것을 기억했다가 그리는 순간에 그래픽 장치의 말로 넘긴다, 끼운 장치에서만 쓴다)
//! - 값 하나인 상태(뷰포트, 섞기, 깊이, 프로그램 같은 것)는 상태 캐시(glstatecache)가 기억하고, 유닛의 텍스처와 샘플러, 유니폼 블록, 고정 정점 속성, 비우는 깊이와 스텐실, 자원의 표는 여기서 기억한다.
//! - 상태 함수(glstatecache/installed.rs)는 값이 정말 바뀔 때만 바뀐 갈래(CHANGED_*)를 알린다.
//==============================================================================
use crate::core::glstatecache::{self, GlUniformBlockBinding};
use crate::core::graphicsdevice::gldevice::HandleHasher;
use crate::core::graphicsdevice::types::*;
use crate::core::graphicsdevice::GraphicsDevice;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::hash::BuildHasherDefault;
use std::mem::ManuallyDrop;

/// 고정 상태가 바뀌었다. (섞기, 색 쓰기, 그릴 색 버퍼, 면, 깊이, 스텐실, 깊이 밀기, 알파 덮기)
pub(crate) const CHANGED_FIXED_STATE: u32 = 1;
/// 프로그램이 바뀌었다.
pub(crate) const CHANGED_PROGRAM: u32 = 2;
/// 정점 묶음이나 그 꼴이 바뀌었다.
pub(crate) const CHANGED_VERTEX_INPUT: u32 = 4;
/// 뷰포트가 바뀌었다.
pub(crate) const CHANGED_VIEWPORT: u32 = 8;
/// 가위가 바뀌었다.
pub(crate) const CHANGED_SCISSOR: u32 = 16;
/// 유닛의 텍스처나 샘플러가 바뀌었다. (어느 유닛인지는 changed_unit_list)
const CHANGED_TEXTURE: u32 = 32;
/// 유니폼 블록의 버퍼가 바뀌었다. (어느 블록인지는 changed_block_list)
const CHANGED_UNIFORM_BLOCK: u32 = 64;
/// 고정 정점 속성이 바뀌었다. (어느 자리인지는 changed_attribute_list)
const CHANGED_CONSTANT_ATTRIBUTE: u32 = 128;

/// 손잡이를 열쇠로 하는 표.
type HandleTable<K, V> = HashMap<K, V, BuildHasherDefault<HandleHasher>>;

//==============================================================================
/// 끼운 장치 하나. (장치와 앞단, 지은 스레드에서만 쓴다)
//==============================================================================
pub(crate) struct InstalledDevice {
	device: ManuallyDrop<Box<dyn GraphicsDevice>>,
	draw_context: DrawContext,
	thread_serial: u64,
}

// SAFETY: 안의 것은 지은 스레드에서만 만진다. (get_device, get_draw_context 가 스레드를 보고 다르면 멈추고, 다른 스레드에서 버리면 장치를 놓지 않는다)
unsafe impl Send for InstalledDevice {}
unsafe impl Sync for InstalledDevice {}
impl std::panic::UnwindSafe for InstalledDevice {}
impl std::panic::RefUnwindSafe for InstalledDevice {}

impl InstalledDevice {
	//==============================================================================
	/// 장치 끼우기. (지금 스레드의 것이 된다)
	//==============================================================================
	#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
	pub(crate) fn new(device: Box<dyn GraphicsDevice>) -> InstalledDevice {
		InstalledDevice { device: ManuallyDrop::new(device), draw_context: DrawContext::new(), thread_serial: glstatecache::ensure_thread_serial() }
	}

	//==============================================================================
	/// 지은 스레드인지 보기. (아니면 멈춘다)
	//==============================================================================
	#[inline]
	fn check_thread(&self) {
		assert!(self.thread_serial == glstatecache::read_thread_serial(), "끼운 그래픽 장치는 지은 스레드에서만 씁니다.");
	}

	//==============================================================================
	/// 장치.
	//==============================================================================
	#[inline]
	pub(crate) fn get_device(&self) -> &dyn GraphicsDevice {
		self.check_thread();
		&**self.device
	}

	//==============================================================================
	/// 앞단.
	//==============================================================================
	#[inline]
	pub(crate) fn get_draw_context(&self) -> &DrawContext {
		self.check_thread();
		&self.draw_context
	}
}

impl Drop for InstalledDevice {
	//==============================================================================
	/// 장치 놓기. (다른 스레드에서 버리면 놓지 않고 흘린다, 그 스레드에서는 장치의 자원을 만질 수 없다)
	//==============================================================================
	fn drop(&mut self) {
		if self.thread_serial == glstatecache::read_thread_serial() {
			// SAFETY: 버리는 자리라 다시 쓰지 않는다.
			unsafe {
				ManuallyDrop::drop(&mut self.device);
			}
		}
	}
}

//==============================================================================
/// 텍스처 유닛 하나에 묶인 것.
//==============================================================================
#[derive(Clone, Copy, Default)]
struct UnitBinding {
	/// 꼴마다의 텍스처. (glstatecache 의 TEXTURE_TARGET_LIST 차례)
	texture_list: [Option<TextureHandle>; 4],
	/// 마지막에 묶은 꼴.
	last_shape_index: usize,
	/// 따로 묶은 샘플러.
	sampler: Option<SamplerHandle>,
	/// 바뀐 목록에 들어 있는지.
	is_changed: bool,
}

//==============================================================================
/// 번호마다의 묶음과 바뀐 번호의 목록.
//==============================================================================
#[derive(Default)]
struct BindingMemory {
	unit_list: Vec<UnitBinding>,
	changed_unit_list: Vec<u32>,
	/// 유니폼 블록 번호마다의 버퍼와 구간. (None 이면 묶은 적이 없다)
	uniform_block_list: Vec<Option<GlUniformBlockBinding>>,
	changed_block_list: Vec<u32>,
	/// 자리마다의 고정 정점 속성. (None 이면 고른 적이 없어 GL 의 처음 값이다)
	constant_attribute_list: Vec<Option<[f32; 4]>>,
	changed_attribute_list: Vec<u32>,
}

//==============================================================================
/// 지은 렌더 판 하나.
//==============================================================================
struct TargetRecord {
	/// 색 판의 수.
	#[allow(dead_code)] // 그리는 순간의 앞단이 읽는다.
	color_count: usize,
}

//==============================================================================
/// 끼운 장치로 지은 자원의 표. (GL 식으로 지은 것은 끼운 장치에 없다)
//==============================================================================
#[derive(Default)]
struct ResourceTable {
	/// 텍스처의 꼴. (glstatecache 의 TEXTURE_TARGET_LIST 차례)
	texture_table: HandleTable<TextureHandle, usize>,
	sampler_set: HashSet<SamplerHandle>,
	buffer_table: HandleTable<BufferHandle, BufferKind>,
	/// 정점 묶음의 색인 폭.
	vertex_input_table: HandleTable<VertexInputHandle, Option<IndexFormat>>,
	target_table: HandleTable<RenderTargetHandle, TargetRecord>,
	program_set: HashSet<ProgramHandle>,
}

//==============================================================================
/// 앞단의 기억.
//==============================================================================
pub(crate) struct DrawContext {
	/// 앞 그리기 뒤로 바뀐 갈래. (CHANGED_* 의 비트)
	changed_mask: Cell<u32>,
	binding: RefCell<BindingMemory>,
	resource: RefCell<ResourceTable>,
	/// 비우는 깊이.
	clear_depth: Cell<f32>,
	/// 비우는 스텐실.
	clear_stencil: Cell<i32>,
	/// 깊이 범위. (처음 값이 아니면 그리지 않고 멈춘다)
	depth_range: Cell<[f32; 2]>,
	/// 판마다의 읽을 색 판. (GL 의 READ_BUFFER, 없으면 첫 색 판)
	read_buffer_table: RefCell<HashMap<Option<RenderTargetHandle>, u32>>,
}

//==============================================================================
/// 번호의 칸. (없으면 목록을 늘린다)
//==============================================================================
fn grow_slot<T: Clone + Default>(list: &mut Vec<T>, index: u32) -> &mut T {
	if list.len() <= index as usize {
		list.resize(index as usize + 1, T::default());
	}
	&mut list[index as usize]
}

impl DrawContext {
	//==============================================================================
	/// GL 의 처음 값으로 짓기.
	//==============================================================================
	fn new() -> DrawContext {
		DrawContext {
			changed_mask: Cell::new(u32::MAX),
			binding: RefCell::new(BindingMemory::default()),
			resource: RefCell::new(ResourceTable::default()),
			clear_depth: Cell::new(1.0),
			clear_stencil: Cell::new(0),
			depth_range: Cell::new([0.0, 1.0]),
			read_buffer_table: RefCell::new(HashMap::new()),
		}
	}

	//==============================================================================
	/// 바뀐 갈래 알리기.
	//==============================================================================
	#[inline]
	pub(crate) fn mark_changed(&self, changed_part: u32) {
		self.changed_mask.set(self.changed_mask.get() | changed_part);
	}

	//==============================================================================
	// 값 하나인 상태 가운데 상태 캐시에 없는 것.
	//==============================================================================
	/// 비우는 깊이 고르기. (GL 처럼 0 ~ 1 로 자른다)
	//==============================================================================
	pub(crate) fn set_clear_depth(&self, depth: f32) {
		self.clear_depth.set(depth.clamp(0.0, 1.0));
	}

	//==============================================================================
	/// 비우는 깊이.
	//==============================================================================
	pub(crate) fn read_clear_depth(&self) -> f32 {
		self.clear_depth.get()
	}

	//==============================================================================
	/// 비우는 스텐실 고르기.
	//==============================================================================
	pub(crate) fn set_clear_stencil(&self, stencil: i32) {
		self.clear_stencil.set(stencil);
	}

	//==============================================================================
	/// 비우는 스텐실.
	//==============================================================================
	pub(crate) fn read_clear_stencil(&self) -> i32 {
		self.clear_stencil.get()
	}

	//==============================================================================
	/// 깊이 범위 고르기. (GL 처럼 0 ~ 1 로 자른다)
	//==============================================================================
	pub(crate) fn set_depth_range(&self, near: f32, far: f32) {
		self.depth_range.set([near.clamp(0.0, 1.0), far.clamp(0.0, 1.0)]);
	}

	//==============================================================================
	/// 깊이 범위.
	//==============================================================================
	pub(crate) fn read_depth_range(&self) -> [f32; 2] {
		self.depth_range.get()
	}

	//==============================================================================
	/// 판의 읽을 색 판 고르기.
	///
	/// # 인자
	/// - `target`: 읽기에 묶인 판. (None 이면 화면)
	/// - `attachment_index`: 색 판 번호.
	//==============================================================================
	pub(crate) fn set_read_attachment(&self, target: Option<RenderTargetHandle>, attachment_index: u32) {
		self.read_buffer_table.borrow_mut().insert(target, attachment_index);
	}

	//==============================================================================
	/// 판의 읽을 색 판.
	//==============================================================================
	#[allow(dead_code)] // 그리는 순간의 앞단이 읽는다.
	pub(crate) fn read_read_attachment(&self, target: Option<RenderTargetHandle>) -> usize {
		self.read_buffer_table.borrow().get(&target).copied().unwrap_or(0) as usize
	}

	//==============================================================================
	// 유닛과 블록과 속성.
	//==============================================================================
	/// 유닛의 한 꼴에 텍스처 묶기.
	//==============================================================================
	pub(crate) fn set_unit_texture(&self, unit: u32, shape_index: usize, texture: Option<TextureHandle>) {
		let mut binding = self.binding.borrow_mut();
		let unit_binding = grow_slot(&mut binding.unit_list, unit);
		if unit_binding.texture_list[shape_index] == texture && (texture.is_none() || unit_binding.last_shape_index == shape_index) {
			return;
		}
		unit_binding.texture_list[shape_index] = texture;
		if texture.is_some() {
			unit_binding.last_shape_index = shape_index;
		}
		self.mark_unit_changed(&mut binding, unit);
	}

	//==============================================================================
	/// 유닛의 한 꼴에 묶인 텍스처.
	//==============================================================================
	pub(crate) fn read_unit_texture(&self, unit: u32, shape_index: usize) -> Option<TextureHandle> {
		self.binding.borrow().unit_list.get(unit as usize).and_then(|unit_binding| unit_binding.texture_list[shape_index])
	}

	//==============================================================================
	/// 유닛에 샘플러 묶기.
	//==============================================================================
	pub(crate) fn set_unit_sampler(&self, unit: u32, sampler: Option<SamplerHandle>) {
		let mut binding = self.binding.borrow_mut();
		let unit_binding = grow_slot(&mut binding.unit_list, unit);
		if unit_binding.sampler != sampler {
			unit_binding.sampler = sampler;
			self.mark_unit_changed(&mut binding, unit);
		}
	}

	//==============================================================================
	/// 유닛에 따로 묶은 샘플러.
	//==============================================================================
	pub(crate) fn read_unit_sampler(&self, unit: u32) -> Option<SamplerHandle> {
		self.binding.borrow().unit_list.get(unit as usize).and_then(|unit_binding| unit_binding.sampler)
	}

	//==============================================================================
	/// 유닛을 바뀐 목록에 넣기.
	//==============================================================================
	fn mark_unit_changed(&self, binding: &mut BindingMemory, unit: u32) {
		let unit_binding = &mut binding.unit_list[unit as usize];
		if !unit_binding.is_changed {
			unit_binding.is_changed = true;
			binding.changed_unit_list.push(unit);
			self.mark_changed(CHANGED_TEXTURE);
		}
	}

	//==============================================================================
	/// 유니폼 블록 번호에 버퍼 묶기.
	//==============================================================================
	pub(crate) fn set_uniform_block(&self, index: u32, block_binding: GlUniformBlockBinding) {
		let mut binding = self.binding.borrow_mut();
		let slot = grow_slot(&mut binding.uniform_block_list, index);
		if *slot != Some(block_binding) {
			*slot = Some(block_binding);
			if !binding.changed_block_list.contains(&index) {
				binding.changed_block_list.push(index);
			}
			self.mark_changed(CHANGED_UNIFORM_BLOCK);
		}
	}

	//==============================================================================
	/// 유니폼 블록 번호에 묶인 버퍼와 구간.
	//==============================================================================
	pub(crate) fn read_uniform_block(&self, index: u32) -> GlUniformBlockBinding {
		self.binding.borrow().uniform_block_list.get(index as usize).copied().flatten().unwrap_or(GlUniformBlockBinding::EMPTY)
	}

	//==============================================================================
	/// 고정 정점 속성 고르기.
	//==============================================================================
	pub(crate) fn set_constant_attribute(&self, location: u32, value: [f32; 4]) {
		let mut binding = self.binding.borrow_mut();
		let slot = grow_slot(&mut binding.constant_attribute_list, location);
		if *slot != Some(value) {
			*slot = Some(value);
			if !binding.changed_attribute_list.contains(&location) {
				binding.changed_attribute_list.push(location);
			}
			self.mark_changed(CHANGED_CONSTANT_ATTRIBUTE);
		}
	}

	//==============================================================================
	/// 고정 정점 속성. (고른 적이 없으면 GL 의 처음 값)
	//==============================================================================
	pub(crate) fn read_constant_attribute(&self, location: u32) -> [f32; 4] {
		self.binding.borrow().constant_attribute_list.get(location as usize).copied().flatten().unwrap_or([0.0, 0.0, 0.0, 1.0])
	}

	//==============================================================================
	// 자원의 표.
	//==============================================================================
	/// 지은 텍스처 적기.
	//==============================================================================
	pub(crate) fn note_texture_created(&self, texture: TextureHandle, shape_index: usize) {
		self.resource.borrow_mut().texture_table.insert(texture, shape_index);
	}

	//==============================================================================
	/// 텍스처의 꼴. (끼운 장치로 짓지 않았거나 지웠으면 None)
	//==============================================================================
	pub(crate) fn find_texture_shape_index(&self, texture: TextureHandle) -> Option<usize> {
		self.resource.borrow().texture_table.get(&texture).copied()
	}

	//==============================================================================
	/// 지운 텍스처 잊기. (묶인 유닛에서 풀린다)
	//==============================================================================
	pub(crate) fn note_texture_deleted(&self, texture: TextureHandle) {
		self.resource.borrow_mut().texture_table.remove(&texture);
		let mut binding = self.binding.borrow_mut();
		for unit in 0..binding.unit_list.len() {
			let mut is_bound = false;
			for unit_texture in &mut binding.unit_list[unit].texture_list {
				if *unit_texture == Some(texture) {
					*unit_texture = None;
					is_bound = true;
				}
			}
			if is_bound {
				self.mark_unit_changed(&mut binding, unit as u32);
			}
		}
	}

	//==============================================================================
	/// 지은 샘플러 적기.
	//==============================================================================
	pub(crate) fn note_sampler_created(&self, sampler: SamplerHandle) {
		self.resource.borrow_mut().sampler_set.insert(sampler);
	}

	//==============================================================================
	/// 살아 있는 샘플러인지.
	//==============================================================================
	pub(crate) fn has_sampler(&self, sampler: SamplerHandle) -> bool {
		self.resource.borrow().sampler_set.contains(&sampler)
	}

	//==============================================================================
	/// 지운 샘플러 잊기. (묶인 유닛에서 풀린다)
	//==============================================================================
	pub(crate) fn note_sampler_deleted(&self, sampler: SamplerHandle) {
		self.resource.borrow_mut().sampler_set.remove(&sampler);
		let mut binding = self.binding.borrow_mut();
		for unit in 0..binding.unit_list.len() {
			if binding.unit_list[unit].sampler == Some(sampler) {
				binding.unit_list[unit].sampler = None;
				self.mark_unit_changed(&mut binding, unit as u32);
			}
		}
	}

	//==============================================================================
	/// 지은 버퍼 적기.
	//==============================================================================
	pub(crate) fn note_buffer_created(&self, buffer: BufferHandle, kind: BufferKind) {
		self.resource.borrow_mut().buffer_table.insert(buffer, kind);
	}

	//==============================================================================
	/// 버퍼의 종류. (끼운 장치로 짓지 않았거나 지웠으면 None)
	//==============================================================================
	pub(crate) fn find_buffer_kind(&self, buffer: BufferHandle) -> Option<BufferKind> {
		self.resource.borrow().buffer_table.get(&buffer).copied()
	}

	//==============================================================================
	/// 지운 버퍼 잊기. (묶인 유니폼 블록에서 풀린다)
	//==============================================================================
	pub(crate) fn note_buffer_deleted(&self, buffer: BufferHandle) {
		self.resource.borrow_mut().buffer_table.remove(&buffer);
		for block_binding in self.binding.borrow_mut().uniform_block_list.iter_mut().flatten() {
			if block_binding.buffer == Some(buffer) {
				*block_binding = GlUniformBlockBinding::EMPTY;
			}
		}
	}

	//==============================================================================
	/// 지은 정점 묶음 적기.
	//==============================================================================
	pub(crate) fn note_vertex_input_created(&self, vertex_input: VertexInputHandle, index_format: Option<IndexFormat>) {
		self.resource.borrow_mut().vertex_input_table.insert(vertex_input, index_format);
	}

	//==============================================================================
	/// 살아 있는 정점 묶음인지.
	//==============================================================================
	pub(crate) fn has_vertex_input(&self, vertex_input: VertexInputHandle) -> bool {
		self.resource.borrow().vertex_input_table.contains_key(&vertex_input)
	}

	//==============================================================================
	/// 지운 정점 묶음 잊기.
	//==============================================================================
	pub(crate) fn note_vertex_input_deleted(&self, vertex_input: VertexInputHandle) {
		self.resource.borrow_mut().vertex_input_table.remove(&vertex_input);
	}

	//==============================================================================
	/// 지은 판 적기.
	//==============================================================================
	pub(crate) fn note_target_created(&self, target: RenderTargetHandle, descriptor: &RenderTargetDescriptor) {
		self.resource.borrow_mut().target_table.insert(target, TargetRecord { color_count: descriptor.colors.len() });
	}

	//==============================================================================
	/// 살아 있는 판인지.
	//==============================================================================
	pub(crate) fn has_render_target(&self, target: RenderTargetHandle) -> bool {
		self.resource.borrow().target_table.contains_key(&target)
	}

	//==============================================================================
	/// 판의 색 판 수. (화면이면 1)
	//==============================================================================
	#[allow(dead_code)] // 그리는 순간의 앞단이 읽는다.
	pub(crate) fn read_color_count(&self, target: Option<RenderTargetHandle>) -> usize {
		target.map_or(1, |target| self.resource.borrow().target_table.get(&target).map_or(0, |record| record.color_count))
	}

	//==============================================================================
	/// 지운 판 잊기.
	//==============================================================================
	pub(crate) fn note_target_deleted(&self, target: RenderTargetHandle) {
		self.resource.borrow_mut().target_table.remove(&target);
		self.read_buffer_table.borrow_mut().remove(&Some(target));
	}

	//==============================================================================
	/// 지은 프로그램 적기.
	//==============================================================================
	pub(crate) fn note_program_created(&self, program: ProgramHandle) {
		self.resource.borrow_mut().program_set.insert(program);
	}

	//==============================================================================
	/// 살아 있는 프로그램인지.
	//==============================================================================
	pub(crate) fn has_program(&self, program: ProgramHandle) -> bool {
		self.resource.borrow().program_set.contains(&program)
	}

	//==============================================================================
	/// 지웠거나 짓지 못한 프로그램 잊기.
	///
	/// # 돌려줌
	/// 살아 있던 프로그램이면 true.
	//==============================================================================
	pub(crate) fn note_program_deleted(&self, program: ProgramHandle) -> bool {
		self.resource.borrow_mut().program_set.remove(&program)
	}
}
