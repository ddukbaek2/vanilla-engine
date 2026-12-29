//==============================================================================
//! 갈아 끼우는 장치 자리. (앞단과 끼운 장치 사이에서, 장치를 잃었을 때와 새것으로 바꾼 뒤에도 부르는 쪽이 멈추지 않게 한다, 네이티브만)
//! - 장치가 DeviceLost 를 주면 앞단이 lose 를 부른다. 그때부터 새것을 끼울(replace) 때까지 모든 부름은 웹에서 잃은 WebGL2 컨텍스트에 부른 것처럼 아무 일도 하지 않는다.
//!   - 짓기는 죽은 이름을 준다. (WebGL 이 잃은 동안 무효인 객체를 주는 것과 같다) 프로그램 짓기만 끝낼 때 Err 다. 셰이더를 짓지 못한 것이라, 부르는 쪽이 잃은 탓인지 보고 되살린 뒤 다시 짓는다.
//!   - 읽기는 받은 자리를 그대로 두고 Ok, 화면의 꼴은 잃기 앞의 것이다.
//! - 이름: 장치마다 번호를 처음부터 다시 센다. 그대로 두면 앞 장치에서 지은 텍스처를 나중에 지울 때 새 장치의 같은 번호를 지운다. 그래서 한 번 바꾼 뒤로는 이 자리가 이름을 주고 장치의 번호로 옮긴다.
//!   바꾼 적이 없으면 장치의 번호가 그대로 이름이라, 그리기마다 깃발 하나를 볼 뿐이다.
//! - 유니폼의 자리도 바꾼 뒤로는 이름을 준다. 게임이 되살린 뒤에도 앞 장치의 프로그램과 자리를 그대로 쓰면, 그때 묶여 있는 새 프로그램의 같은 번호에 값을 쓰게 된다. WebGL 처럼 그 프로그램의 자리가 아니면 버린다.
//! - 죽은 이름을 받으면 그 부름을 버리고, 묶는 것이면 None 을 넘긴다. 앞 장치의 텍스처를 붙인 판도 죽은 이름이고, 그릴 수 있는지 물으면 까닭을 준다.
//! - 잃은 장치는 discard_lost 를 부를 때 버린다. 창 하나에 화면 판을 둘 붙이지 못하는 API 가 있어(DirectX 12 의 flip 모델), 새것을 짓기 앞에 버려야 한다.
//!
//! # 일부러 잃기 (검증용)
//! - 환경 변수 `VANILLA_GRAPHICS_DEVICE_LOSE_FRAME=30` 이면 서른 번째로 여는 프레임에서 장치를 잃게 한다. `30,120` 처럼 여러 번도 된다. 그 프레임의 그리기를 받은 뒤 닫을 때 드러난다.
//!   장치에 GraphicsDevice::lose_device 를 부르고, 장치가 그것을 하지 못하면 이 자리가 잃은 척한다. 되살린 뒤의 그림을 잃지 않은 그림과 견줄 때 쓴다.
//==============================================================================
use crate::core::graphic::GlUniformLocation;
use crate::core::graphicsdevice::gldevice::{HandleSet, HandleTable};
use crate::core::graphicsdevice::types::*;
use crate::core::graphicsdevice::GraphicsDevice;
use std::cell::{Cell, RefCell};
use std::num::NonZeroU32;
use std::ptr::NonNull;

/// 이름의 칸 번호가 차지하는 비트 수. (그 위 11 비트는 칸을 다시 쓴 횟수다, 앞단이 스스로 주는 이름과 겹치지 않게 늘 0x8000_0000 아래다)
const SLOT_BIT_COUNT: u32 = 20;
/// 칸 번호의 마스크.
const SLOT_MASK: u32 = (1 << SLOT_BIT_COUNT) - 1;
/// 다시 쓴 횟수의 마스크.
const GENERATION_MASK: u32 = 0x7FF;
/// 자원의 종류 수. (종류마다 번호를 따로 센다)
const HANDLE_KIND_COUNT: usize = 8;

//==============================================================================
/// 자원의 종류를 아는 손잡이.
//==============================================================================
trait NamedHandle: DeviceHandle {
	/// 종류의 번호.
	const KIND_INDEX: usize;
}

/// 손잡이마다의 종류.
macro_rules! implement_named_handle {
	($($handle_type:ident => $kind_index:literal),*) => {
		$(
			impl NamedHandle for glow::$handle_type {
				const KIND_INDEX: usize = $kind_index;
			}
		)*
	};
}

implement_named_handle!(NativeTexture => 0, NativeSampler => 1, NativeBuffer => 2, NativeVertexArray => 3, NativeProgram => 4, NativeRenderbuffer => 5, NativeFramebuffer => 6, NativeQuery => 7);

//==============================================================================
/// 이름의 칸 하나.
//==============================================================================
struct NameSlot {
	/// 이 칸을 다시 쓴 횟수.
	generation: u32,
	/// 장치의 번호. (비었으면 None)
	number: Option<NonZeroU32>,
}

//==============================================================================
/// 한 종류의 이름과 장치의 번호.
//==============================================================================
#[derive(Default)]
struct NameTable {
	/// 첫 장치에서 지어 아직 지우지 않은 번호. (바꾼 뒤에는 죽은 이름이라, 새 이름이 이것과 겹치지 않게 비켜 준다)
	first_number_set: HandleSet<NonZeroU32>,
	slot_list: Vec<NameSlot>,
	free_slot_list: Vec<u32>,
}

impl NameTable {
	//==============================================================================
	/// 이름 주기.
	///
	/// # 인자
	/// - `number`: 장치의 번호. (None 이면 처음부터 죽은 이름이다)
	//==============================================================================
	fn publish(&mut self, number: Option<NonZeroU32>) -> NonZeroU32 {
		loop {
			let slot_index = self.free_slot_list.pop().unwrap_or_else(|| {
				assert!((self.slot_list.len() as u32) < SLOT_MASK, "한 종류의 그래픽 자원이 너무 많습니다. ({} 개)", self.slot_list.len());
				self.slot_list.push(NameSlot { generation: 0, number: None });
				self.slot_list.len() as u32 - 1
			});
			let slot = &mut self.slot_list[slot_index as usize];
			let name = NonZeroU32::new(slot.generation << SLOT_BIT_COUNT | (slot_index + 1)).expect("칸 번호는 1 부터다");
			let is_taken = self.first_number_set.contains(&name);
			if !is_taken {
				slot.number = number;
			}
			if is_taken || number.is_none() {
				slot.generation = (slot.generation + 1) & GENERATION_MASK;
				self.free_slot_list.push(slot_index);
			}
			if !is_taken {
				return name;
			}
		}
	}

	//==============================================================================
	/// 이름의 칸. (죽은 이름이면 None)
	//==============================================================================
	#[inline]
	fn find_slot_index(&self, name: NonZeroU32) -> Option<usize> {
		let slot_index = ((name.get() & SLOT_MASK) as usize).wrapping_sub(1);
		self.slot_list.get(slot_index).filter(|slot| slot.number.is_some() && slot.generation == name.get() >> SLOT_BIT_COUNT).map(|_| slot_index)
	}

	//==============================================================================
	/// 이름의 장치 번호. (죽은 이름이면 None)
	//==============================================================================
	#[inline]
	fn find(&self, name: NonZeroU32) -> Option<NonZeroU32> {
		self.find_slot_index(name).and_then(|slot_index| self.slot_list[slot_index].number)
	}

	//==============================================================================
	/// 이름 지우기.
	///
	/// # 돌려줌
	/// 지울 장치의 번호. (죽은 이름이면 None)
	//==============================================================================
	fn close(&mut self, name: NonZeroU32) -> Option<NonZeroU32> {
		self.first_number_set.remove(&name);
		let slot_index = self.find_slot_index(name)?;
		let slot = &mut self.slot_list[slot_index];
		slot.generation = (slot.generation + 1) & GENERATION_MASK;
		self.free_slot_list.push(slot_index as u32);
		slot.number.take()
	}

	//==============================================================================
	/// 준 이름을 모두 죽이기. (장치를 잃었을 때)
	//==============================================================================
	fn kill_all(&mut self) {
		for (slot_index, slot) in self.slot_list.iter_mut().enumerate() {
			if slot.number.take().is_some() {
				slot.generation = (slot.generation + 1) & GENERATION_MASK;
				self.free_slot_list.push(slot_index as u32);
			}
		}
	}
}

//==============================================================================
/// 유니폼 자리의 이름과 장치의 번호. (장치를 한 번 잃은 뒤에 쓴다)
/// - 번호는 장치가 32 비트를 마음대로 정해 다시 쓴 횟수를 끼워 넣을 자리가 없다. 이름을 따로 세고, 어느 프로그램의 자리인지 함께 적는다.
//==============================================================================
#[derive(Default)]
struct LocationTable {
	/// 첫 장치가 준 번호. (바꾼 뒤에는 죽은 자리라, 새 이름이 이것과 겹치지 않게 비켜 준다)
	first_number_set: HandleSet<u32>,
	/// 다음에 줄 이름. (죽은 이름을 다시 주지 않게 늘 앞으로 간다)
	next_name: u32,
	/// 이름마다의 프로그램과 장치의 번호.
	number_table: HandleTable<u32, (ProgramHandle, u32)>,
	/// 프로그램과 장치의 번호마다의 이름. (같은 유니폼을 다시 물으면 같은 이름이다)
	name_table: HandleTable<(ProgramHandle, u32), u32>,
}

impl LocationTable {
	//==============================================================================
	/// 이름 주기.
	///
	/// # 인자
	/// - `program`: 자리의 프로그램. (이 자리가 준 이름)
	/// - `number`: 장치의 번호.
	//==============================================================================
	fn publish(&mut self, program: ProgramHandle, number: u32) -> u32 {
		if let Some(name) = self.name_table.get(&(program, number)) {
			return *name;
		}
		while self.first_number_set.contains(&self.next_name) || self.number_table.contains_key(&self.next_name) {
			self.next_name = self.next_name.wrapping_add(1);
		}
		let name = self.next_name;
		self.next_name = self.next_name.wrapping_add(1);
		self.number_table.insert(name, (program, number));
		self.name_table.insert((program, number), name);
		name
	}

	//==============================================================================
	/// 이름의 장치 번호. (죽은 자리이거나 다른 프로그램의 자리면 None)
	//==============================================================================
	#[inline]
	fn find(&self, program: ProgramHandle, name: u32) -> Option<u32> {
		self.number_table.get(&name).filter(|(owner, _)| *owner == program).map(|(_, number)| *number)
	}

	//==============================================================================
	/// 프로그램의 자리를 모두 지우기.
	//==============================================================================
	fn close_program(&mut self, program: ProgramHandle) {
		self.number_table.retain(|_, (owner, _)| *owner != program);
		self.name_table.retain(|(owner, _), _| *owner != program);
	}

	//==============================================================================
	/// 준 이름을 모두 죽이기. (장치를 잃었을 때)
	//==============================================================================
	fn kill_all(&mut self) {
		self.number_table.clear();
		self.name_table.clear();
	}
}

//==============================================================================
/// 참조로 빌려주는 값. (장치의 한도와 이름, 장치를 바꿔도 앞서 빌려준 것이 살아 있게 이 자리가 사라질 때까지 둔다)
//==============================================================================
struct LentValue<T> {
	/// 지금까지의 값. (같은 값은 하나만 둔다, 같은 GPU 로 되살아나면 늘지 않는다)
	#[allow(clippy::vec_box)] // 목록이 늘어도 값의 자리가 옮겨지지 않아야 한다.
	value_list: RefCell<Vec<Box<T>>>,
	/// 지금 장치의 값. (아직 묻지 않았으면 None)
	current: Cell<Option<NonNull<T>>>,
}

impl<T: PartialEq> LentValue<T> {
	//==============================================================================
	/// 아직 묻지 않은 값.
	//==============================================================================
	fn new() -> LentValue<T> {
		LentValue { value_list: RefCell::new(Vec::new()), current: Cell::new(None) }
	}

	//==============================================================================
	/// 값 빌려주기. (처음이면 묻는다)
	//==============================================================================
	#[inline]
	fn lend(&self, read_value: impl FnOnce() -> T) -> &T {
		let current = self.current.get().unwrap_or_else(|| {
			let value = read_value();
			let mut value_list = self.value_list.borrow_mut();
			let value_index = value_list.iter().position(|known_value| **known_value == value).unwrap_or_else(|| {
				value_list.push(Box::new(value));
				value_list.len() - 1
			});
			let current = NonNull::from(&*value_list[value_index]);
			self.current.set(Some(current));
			current
		});
		// SAFETY: 상자에 든 값은 목록이 늘어도 옮겨지지 않고, 목록에서 빼거나 고치지 않는다.
		unsafe { current.as_ref() }
	}

	//==============================================================================
	/// 다음에 다시 묻게 하기. (장치를 바꿨을 때)
	//==============================================================================
	fn forget(&self) {
		self.current.set(None);
	}
}

//==============================================================================
/// 갈아 끼우는 장치 자리. (앞단이 부르는 GraphicsDevice)
//==============================================================================
pub(crate) struct ReplaceableDevice {
	/// 지금 장치. (잃은 뒤 새것을 끼울 때까지 None)
	device: RefCell<Option<Box<dyn GraphicsDevice>>>,
	/// 잃은 장치. (버릴 때까지 쥐고 있을 뿐 부르지 않는다)
	lost_device: RefCell<Option<Box<dyn GraphicsDevice>>>,
	name: LentValue<String>,
	limits: LentValue<DeviceLimits>,
	/// 잃기 앞의 화면의 꼴.
	lost_screen_signature: Cell<TargetSignature>,
	/// 이 자리가 이름을 주는지. (장치를 한 번이라도 잃은 뒤)
	is_renamed: Cell<bool>,
	name_table_list: RefCell<[NameTable; HANDLE_KIND_COUNT]>,
	location_table: RefCell<LocationTable>,
	/// 일부러 잃을 프레임. (환경 변수 VANILLA_GRAPHICS_DEVICE_LOSE_FRAME, 보통은 비어 있다)
	lost_frame_list: Vec<u64>,
	/// 연 프레임의 수. (일부러 잃을 프레임이 있을 때만 센다)
	frame_count: Cell<u64>,
	/// 이 프레임을 닫을 때 잃은 척할지.
	is_loss_pretended: Cell<bool>,
}

//==============================================================================
/// 일부러 잃을 프레임 읽기. (쉼표로 나눈 수, 수가 아닌 것은 넘어간다)
//==============================================================================
fn read_lost_frame_list(text: Option<&str>) -> Vec<u64> {
	text.unwrap_or_default().split(',').filter_map(|part| part.trim().parse().ok()).collect()
}

impl ReplaceableDevice {
	//==============================================================================
	/// 첫 장치를 끼워 짓기.
	///
	/// # 인자
	/// - `device`: 끼울 장치.
	//==============================================================================
	pub(crate) fn new(device: Box<dyn GraphicsDevice>) -> ReplaceableDevice {
		ReplaceableDevice {
			device: RefCell::new(Some(device)),
			lost_device: RefCell::new(None),
			name: LentValue::new(),
			limits: LentValue::new(),
			lost_screen_signature: Cell::new(TargetSignature::EMPTY),
			is_renamed: Cell::new(false),
			name_table_list: RefCell::default(),
			location_table: RefCell::default(),
			lost_frame_list: read_lost_frame_list(std::env::var("VANILLA_GRAPHICS_DEVICE_LOSE_FRAME").ok().as_deref()),
			frame_count: Cell::new(0),
			is_loss_pretended: Cell::new(false),
		}
	}

	//==============================================================================
	/// 장치를 잃었다고 적기. (준 이름이 모두 죽고, 새것을 끼울 때까지 아무 일도 하지 않는다)
	///
	/// # 돌려줌
	/// 이제 잃었으면 true. (이미 잃은 채면 false)
	//==============================================================================
	pub(crate) fn lose(&self) -> bool {
		let Some(device) = self.device.borrow_mut().take() else {
			return false;
		};
		self.lost_screen_signature.set(device.read_target_signature(None));
		*self.lost_device.borrow_mut() = Some(device);
		self.is_renamed.set(true);
		self.is_loss_pretended.set(false);
		for name_table in self.name_table_list.borrow_mut().iter_mut() {
			name_table.kill_all();
		}
		self.location_table.borrow_mut().kill_all();
		true
	}

	//==============================================================================
	/// 잃은 장치 버리기. (새것을 짓기 앞에, 창에 붙은 화면 판이 떨어진다)
	//==============================================================================
	pub(crate) fn discard_lost(&self) {
		let lost_device = self.lost_device.borrow_mut().take();
		drop(lost_device);
	}

	//==============================================================================
	/// 잃은 자리에 새 장치 끼우기.
	///
	/// # 인자
	/// - `device`: 새 장치.
	//==============================================================================
	pub(crate) fn replace(&self, device: Box<dyn GraphicsDevice>) {
		self.lose();
		self.discard_lost();
		self.name.forget();
		self.limits.forget();
		*self.device.borrow_mut() = Some(device);
	}

	//==============================================================================
	/// 장치를 한 번이라도 잃었는지. (되살린 뒤에도 true, 게임이 앞 장치의 손잡이를 섞어 쓸 수 있다)
	//==============================================================================
	#[inline]
	pub(crate) fn has_been_lost(&self) -> bool {
		self.is_renamed.get()
	}

	//==============================================================================
	/// 기억의 크기. (시험용, 이름의 칸과 유니폼 자리의 수와 한도의 수, 거듭 잃어도 늘지 않아야 한다)
	//==============================================================================
	#[cfg(test)]
	pub(crate) fn read_memory_sizes(&self) -> [usize; 2] {
		let location_table = self.location_table.borrow();
		let location_count = location_table.first_number_set.len() + location_table.number_table.len() + location_table.name_table.len();
		let name_count: usize = self.name_table_list.borrow().iter().map(|name_table| name_table.slot_list.len() + name_table.first_number_set.len()).sum();
		[name_count + location_count, self.limits.value_list.borrow().len()]
	}

	//==============================================================================
	/// 장치가 있으면 부르기. (잃은 채면 준 답)
	//==============================================================================
	#[inline]
	fn call<R>(&self, lost_answer: R, call: impl FnOnce(&dyn GraphicsDevice) -> R) -> R {
		match &*self.device.borrow() {
			Some(device) => {
				call(&**device)
			}
			None => {
				lost_answer
			}
		}
	}

	//==============================================================================
	/// 이름을 장치의 손잡이로. (죽은 이름이면 None)
	//==============================================================================
	#[inline]
	fn open<T: NamedHandle>(&self, handle: T) -> Option<T> {
		if !self.is_renamed.get() {
			return Some(handle);
		}
		self.name_table_list.borrow()[T::KIND_INDEX].find(handle.read_index()).map(T::from_index)
	}

	//==============================================================================
	/// 이름으로 부르기. (잃은 채이거나 죽은 이름이면 준 답)
	//==============================================================================
	#[inline]
	fn call_with<T: NamedHandle, R>(&self, handle: T, dead_answer: R, call: impl FnOnce(&dyn GraphicsDevice, T) -> R) -> R {
		match self.open(handle) {
			Some(handle) => {
				self.call(dead_answer, |device| call(device, handle))
			}
			None => {
				dead_answer
			}
		}
	}

	//==============================================================================
	/// 장치가 지은 것에 이름 주기.
	//==============================================================================
	fn publish<T: NamedHandle>(&self, handle: T) -> T {
		let name_table = &mut self.name_table_list.borrow_mut()[T::KIND_INDEX];
		if self.is_renamed.get() {
			return T::from_index(name_table.publish(Some(handle.read_index())));
		}
		name_table.first_number_set.insert(handle.read_index());
		handle
	}

	//==============================================================================
	/// 짓지 않고 죽은 이름 주기. (잃은 동안이거나, 앞 장치의 자원으로 지으려 할 때)
	//==============================================================================
	fn publish_dead<T: NamedHandle>(&self) -> T {
		T::from_index(self.name_table_list.borrow_mut()[T::KIND_INDEX].publish(None))
	}

	//==============================================================================
	/// 짓고 이름 주기. (잃은 동안이면 죽은 이름)
	//==============================================================================
	fn create<T: NamedHandle>(&self, create: impl FnOnce(&dyn GraphicsDevice) -> Result<T, String>) -> Result<T, String> {
		match self.call(None, |device| Some(create(device))) {
			Some(created) => {
				created.map(|handle| self.publish(handle))
			}
			None => {
				Ok(self.publish_dead())
			}
		}
	}

	//==============================================================================
	/// 이름을 지우고 장치의 것도 지우기. (죽은 이름이면 이름만)
	//==============================================================================
	fn delete<T: NamedHandle>(&self, handle: T, delete: impl FnOnce(&dyn GraphicsDevice, T)) {
		let closed_number = self.name_table_list.borrow_mut()[T::KIND_INDEX].close(handle.read_index());
		let device_handle = if self.is_renamed.get() { closed_number.map(T::from_index) } else { Some(handle) };
		if let Some(device_handle) = device_handle {
			self.call((), |device| delete(device, device_handle));
		}
	}

	//==============================================================================
	/// 붙인 텍스처의 한 장을 장치의 것으로. (죽은 이름이면 None)
	//==============================================================================
	fn open_view(&self, view: &TextureView) -> Option<TextureView> {
		self.open(view.texture).map(|texture| TextureView { texture, ..*view })
	}

	//==============================================================================
	/// 붙인 것을 장치의 것으로. (죽은 이름이면 None)
	//==============================================================================
	fn open_attachment(&self, attachment: &RenderTargetAttachment) -> Option<RenderTargetAttachment> {
		match attachment {
			RenderTargetAttachment::Texture(view) => self.open_view(view).map(RenderTargetAttachment::Texture),
			RenderTargetAttachment::Surface(surface) => self.open(*surface).map(RenderTargetAttachment::Surface),
		}
	}

	//==============================================================================
	/// 있을 수 있는 이름을 장치의 것으로. (None 은 그대로 Some(None), 죽은 이름이면 None)
	//==============================================================================
	#[inline]
	fn open_optional<T: NamedHandle>(&self, handle: Option<T>) -> Option<Option<T>> {
		match handle {
			Some(handle) => {
				self.open(handle).map(Some)
			}
			None => {
				Some(None)
			}
		}
	}

	//==============================================================================
	/// 정점 묶음의 서술자를 장치의 것으로 바꿔 부르기. (죽은 버퍼가 섞였으면 준 답)
	//==============================================================================
	fn call_with_vertex_input<R>(&self, descriptor: &VertexInputDescriptor, dead_answer: R, call: impl FnOnce(&VertexInputDescriptor) -> R) -> R {
		if !self.is_renamed.get() {
			return call(descriptor);
		}
		let buffer_list: Option<Vec<(BufferHandle, usize)>> = descriptor.buffers.iter().map(|(buffer, byte_offset)| self.open(*buffer).map(|buffer| (buffer, *byte_offset))).collect();
		let index = match descriptor.index {
			Some((buffer, format)) => self.open(buffer).map(|buffer| Some((buffer, format))),
			None => Some(None),
		};
		match (buffer_list, index) {
			(Some(buffer_list), Some(index)) => {
				call(&VertexInputDescriptor { buffers: &buffer_list, index, ..*descriptor })
			}
			_ => {
				dead_answer
			}
		}
	}
}

impl GraphicsDevice for ReplaceableDevice {
	//==============================================================================
	/// 지금 장치의 이름.
	//==============================================================================
	fn get_name(&self) -> &str {
		self.name.lend(|| self.call(String::from("lost"), |device| String::from(device.get_name())))
	}

	//==============================================================================
	/// 지금 장치의 한도. (바꾼 뒤에도 앞서 빌려준 것은 앞 장치의 값으로 남는다)
	//==============================================================================
	#[inline]
	fn get_limits(&self) -> &DeviceLimits {
		self.limits.lend(|| self.call(DeviceLimits::new_unknown(), |device| device.get_limits().clone()))
	}

	//==============================================================================
	/// 형식 하나로 할 수 있는 일.
	//==============================================================================
	fn read_format_support(&self, format: TextureFormat) -> FormatSupport {
		self.call(FormatSupport::default(), |device| device.read_format_support(format))
	}

	//==============================================================================
	/// 텍스처 짓기.
	//==============================================================================
	fn create_texture(&self, descriptor: &TextureDescriptor) -> Result<TextureHandle, String> {
		self.create(|device| device.create_texture(descriptor))
	}

	//==============================================================================
	/// 텍스처에 쓰기.
	//==============================================================================
	fn write_texture(&self, texture: TextureHandle, region: &TextureRegion, format: TextureFormat, bytes: &[u8], row_byte_count: usize) {
		self.call_with(texture, (), |device, texture| device.write_texture(texture, region, format, bytes, row_byte_count));
	}

	//==============================================================================
	/// 텍스처의 샘플러 바꾸기.
	//==============================================================================
	fn set_texture_sampler(&self, texture: TextureHandle, sampler: &SamplerDescriptor) {
		self.call_with(texture, (), |device, texture| device.set_texture_sampler(texture, sampler));
	}

	//==============================================================================
	/// 밉맵 짓기.
	//==============================================================================
	fn generate_mipmap(&self, texture: TextureHandle) {
		self.call_with(texture, (), |device, texture| device.generate_mipmap(texture));
	}

	//==============================================================================
	/// 텍스처 지우기.
	//==============================================================================
	fn delete_texture(&self, texture: TextureHandle) {
		self.delete(texture, |device, texture| device.delete_texture(texture));
	}

	//==============================================================================
	/// 샘플러 짓기.
	//==============================================================================
	fn create_sampler(&self, sampler: &SamplerDescriptor) -> Result<SamplerHandle, String> {
		self.create(|device| device.create_sampler(sampler))
	}

	//==============================================================================
	/// 샘플러 지우기.
	//==============================================================================
	fn delete_sampler(&self, sampler: SamplerHandle) {
		self.delete(sampler, |device, sampler| device.delete_sampler(sampler));
	}

	//==============================================================================
	/// 버퍼 짓기.
	//==============================================================================
	fn create_buffer(&self, descriptor: &BufferDescriptor) -> Result<BufferHandle, String> {
		self.create(|device| device.create_buffer(descriptor))
	}

	//==============================================================================
	/// 버퍼에 쓰기.
	//==============================================================================
	fn write_buffer(&self, buffer: BufferHandle, byte_offset: usize, bytes: &[u8], is_rest_discarded: bool) {
		self.call_with(buffer, (), |device, buffer| device.write_buffer(buffer, byte_offset, bytes, is_rest_discarded));
	}

	//==============================================================================
	/// 버퍼 되읽기. (죽은 이름이면 빈 목록, 앞단이 크기를 맞춘다)
	//==============================================================================
	fn read_buffer(&self, buffer: BufferHandle) -> Vec<u8> {
		self.call_with(buffer, Vec::new(), |device, buffer| device.read_buffer(buffer))
	}

	//==============================================================================
	/// 버퍼 지우기.
	//==============================================================================
	fn delete_buffer(&self, buffer: BufferHandle) {
		self.delete(buffer, |device, buffer| device.delete_buffer(buffer));
	}

	//==============================================================================
	/// 정점 묶음 짓기. (앞 장치의 버퍼가 섞였으면 죽은 이름)
	//==============================================================================
	fn create_vertex_input(&self, descriptor: &VertexInputDescriptor) -> Result<VertexInputHandle, String> {
		self.call_with_vertex_input(descriptor, None, |descriptor| Some(self.create(|device| device.create_vertex_input(descriptor)))).unwrap_or_else(|| Ok(self.publish_dead()))
	}

	//==============================================================================
	/// 정점 묶음에 칸과 속성 더하기.
	//==============================================================================
	fn add_vertex_attributes(&self, vertex_input: VertexInputHandle, descriptor: &VertexInputDescriptor) {
		self.call_with_vertex_input(descriptor, (), |descriptor| self.call_with(vertex_input, (), |device, vertex_input| device.add_vertex_attributes(vertex_input, descriptor)));
	}

	//==============================================================================
	/// 정점 묶음의 칸 하나에 버퍼 걸기.
	//==============================================================================
	fn set_vertex_buffer(&self, vertex_input: VertexInputHandle, buffer_slot: u32, buffer: BufferHandle, byte_offset: usize) {
		if let Some(buffer) = self.open(buffer) {
			self.call_with(vertex_input, (), |device, vertex_input| device.set_vertex_buffer(vertex_input, buffer_slot, buffer, byte_offset));
		}
	}

	//==============================================================================
	/// 정점 묶음의 색인 버퍼 바꾸기.
	//==============================================================================
	fn set_index_buffer(&self, vertex_input: VertexInputHandle, index: Option<(BufferHandle, IndexFormat)>) {
		let index = index.and_then(|(buffer, format)| self.open(buffer).map(|buffer| (buffer, format)));
		self.call_with(vertex_input, (), |device, vertex_input| device.set_index_buffer(vertex_input, index));
	}

	//==============================================================================
	/// 정점 묶음의 꼴의 번호. (죽은 이름이면 0)
	//==============================================================================
	fn read_vertex_layout(&self, vertex_input: VertexInputHandle) -> u32 {
		self.call_with(vertex_input, 0, |device, vertex_input| device.read_vertex_layout(vertex_input))
	}

	//==============================================================================
	/// 정점 묶음 지우기.
	//==============================================================================
	fn delete_vertex_input(&self, vertex_input: VertexInputHandle) {
		self.delete(vertex_input, |device, vertex_input| device.delete_vertex_input(vertex_input));
	}

	//==============================================================================
	/// 표면 짓기.
	//==============================================================================
	fn create_surface(&self, descriptor: &SurfaceDescriptor) -> Result<SurfaceHandle, String> {
		self.create(|device| device.create_surface(descriptor))
	}

	//==============================================================================
	/// 표면의 표본 수. (죽은 이름이면 1)
	//==============================================================================
	fn read_surface_sample_count(&self, surface: SurfaceHandle) -> u32 {
		self.call_with(surface, 1, |device, surface| device.read_surface_sample_count(surface))
	}

	//==============================================================================
	/// 표면 지우기.
	//==============================================================================
	fn delete_surface(&self, surface: SurfaceHandle) {
		self.delete(surface, |device, surface| device.delete_surface(surface));
	}

	//==============================================================================
	/// 렌더 판 짓기. (앞 장치의 것을 붙였으면 죽은 이름)
	//==============================================================================
	fn create_render_target(&self, descriptor: &RenderTargetDescriptor) -> Result<RenderTargetHandle, String> {
		if !self.is_renamed.get() {
			return self.create(|device| device.create_render_target(descriptor));
		}
		let color_list: Option<Vec<Option<RenderTargetAttachment>>> = descriptor.colors.iter().map(|attachment| match attachment {
			Some(attachment) => self.open_attachment(attachment).map(Some),
			None => Some(None),
		}).collect();
		let depth_stencil = match &descriptor.depth_stencil {
			Some(attachment) => self.open_attachment(attachment).map(Some),
			None => Some(None),
		};
		let (Some(color_list), Some(depth_stencil), Some(resolve_source)) = (color_list, depth_stencil, self.open_optional(descriptor.resolve_source)) else {
			return Ok(self.publish_dead());
		};
		self.create(|device| device.create_render_target(&RenderTargetDescriptor { colors: &color_list, depth_stencil, resolve_source, ..*descriptor }))
	}

	//==============================================================================
	/// 그릴 수 있는 판인지. (잃은 동안은 묻지 못하니 되는 것으로 답하고, 되살린 뒤의 죽은 이름이면 까닭)
	//==============================================================================
	fn check_render_target(&self, render_target: RenderTargetHandle) -> Result<(), String> {
		if self.device.borrow().is_none() {
			return Ok(());
		}
		self.call_with(render_target, Err(String::from("앞서 잃은 그래픽 장치의 판이거나, 그 장치의 텍스처를 붙인 판입니다. GraphicContextEvent::Restored 에서 다시 짓습니다.")), |device, render_target| device.check_render_target(render_target))
	}

	//==============================================================================
	/// 색 판에 붙은 텍스처 바꾸기.
	//==============================================================================
	fn set_render_target_view(&self, render_target: RenderTargetHandle, attachment_index: usize, view: Option<&TextureView>) {
		let view = view.and_then(|view| self.open_view(view));
		self.call_with(render_target, (), |device, render_target| device.set_render_target_view(render_target, attachment_index, view.as_ref()));
	}

	//==============================================================================
	/// 판의 꼴. (죽은 이름이면 빈 꼴, 잃은 동안의 화면은 잃기 앞의 꼴)
	//==============================================================================
	fn read_target_signature(&self, render_target: Option<RenderTargetHandle>) -> TargetSignature {
		match self.open_optional(render_target) {
			Some(device_target) => {
				let lost_answer = if render_target.is_none() { self.lost_screen_signature.get() } else { TargetSignature::EMPTY };
				self.call(lost_answer, |device| device.read_target_signature(device_target))
			}
			None => {
				TargetSignature::EMPTY
			}
		}
	}

	//==============================================================================
	/// 렌더 판 지우기.
	//==============================================================================
	fn delete_render_target(&self, render_target: RenderTargetHandle) {
		self.delete(render_target, |device, render_target| device.delete_render_target(render_target));
	}

	//==============================================================================
	/// 프로그램 짓기.
	//==============================================================================
	fn create_program(&self, descriptor: &ProgramDescriptor) -> Result<ProgramHandle, String> {
		self.create(|device| device.create_program(descriptor))
	}

	//==============================================================================
	/// 맡긴 프로그램이 다 되었는지. (죽은 이름은 더 될 것이 없어 참)
	//==============================================================================
	fn is_program_built(&self, program: ProgramHandle) -> bool {
		self.call_with(program, true, |device, program| device.is_program_built(program))
	}

	//==============================================================================
	/// 맡긴 프로그램 끝내기. (죽은 이름이면 까닭, 짓지 못한 것의 이름은 장치에서 이미 죽었다)
	//==============================================================================
	fn finish_program(&self, program: ProgramHandle) -> Result<(), String> {
		let result = self.call_with(program, Err(String::from("그래픽 장치를 잃어 셰이더를 짓지 못했습니다.")), |device, program| device.finish_program(program));
		if result.is_err() {
			self.name_table_list.borrow_mut()[ProgramHandle::KIND_INDEX].close(program.read_index());
		}
		result
	}

	//==============================================================================
	/// 유니폼 블록을 번호에 잇기.
	//==============================================================================
	fn set_program_uniform_block(&self, program: ProgramHandle, block_name: &str, block_binding: u32) {
		self.call_with(program, (), |device, program| device.set_program_uniform_block(program, block_name, block_binding));
	}

	//==============================================================================
	/// 속성의 자리.
	//==============================================================================
	fn find_attribute(&self, program: ProgramHandle, name: &str) -> Option<u32> {
		self.call_with(program, None, |device, program| device.find_attribute(program, name))
	}

	//==============================================================================
	/// 정수로 읽는 속성의 이름.
	//==============================================================================
	fn list_integer_attributes(&self, program: ProgramHandle) -> Vec<String> {
		self.call_with(program, Vec::new(), |device, program| device.list_integer_attributes(program))
	}

	//==============================================================================
	/// 샘플러의 목록.
	//==============================================================================
	fn list_samplers(&self, program: ProgramHandle) -> Vec<ProgramSampler> {
		self.call_with(program, Vec::new(), |device, program| device.list_samplers(program))
	}

	//==============================================================================
	/// 유니폼의 자리.
	//==============================================================================
	fn find_uniform(&self, program: ProgramHandle, name: &str) -> Option<GlUniformLocation> {
		let location = self.call_with(program, None, |device, program| device.find_uniform(program, name))?;
		let mut location_table = self.location_table.borrow_mut();
		if self.is_renamed.get() {
			return Some(GlUniformLocation::from_index(location_table.publish(program, location.read_index())));
		}
		location_table.first_number_set.insert(location.read_index());
		Some(location)
	}

	//==============================================================================
	/// 유니폼 쓰기.
	//==============================================================================
	#[inline]
	fn write_uniform(&self, program: ProgramHandle, location: &GlUniformLocation, value: UniformValue) {
		if !self.is_renamed.get() {
			return self.call((), |device| device.write_uniform(program, location, value));
		}
		let number = self.location_table.borrow().find(program, location.read_index());
		if let Some(number) = number {
			self.call_with(program, (), |device, program| device.write_uniform(program, &GlUniformLocation::from_index(number), value));
		}
	}

	//==============================================================================
	/// 프로그램 지우기.
	//==============================================================================
	fn delete_program(&self, program: ProgramHandle) {
		self.location_table.borrow_mut().close_program(program);
		self.delete(program, |device, program| device.delete_program(program));
	}

	//==============================================================================
	/// 파이프라인 미리 짓기.
	//==============================================================================
	fn prepare_pipeline(&self, descriptor: &PipelineDescriptor) {
		self.call_with(descriptor.program, (), |device, program| device.prepare_pipeline(&PipelineDescriptor { program, ..*descriptor }));
	}

	//==============================================================================
	/// 프레임 열기. (잃은 동안은 열린 것으로 답한다)
	//==============================================================================
	fn begin_frame(&self, screen_size: [u32; 2]) -> Result<(), DeviceError> {
		self.call(Ok(()), |device| device.begin_frame(screen_size))?;
		if !self.lost_frame_list.is_empty() {
			self.frame_count.set(self.frame_count.get() + 1);
			if self.lost_frame_list.contains(&self.frame_count.get()) {
				self.is_loss_pretended.set(self.call(false, |device| !device.lose_device()));
			}
		}
		Ok(())
	}

	//==============================================================================
	/// 프레임 닫기.
	//==============================================================================
	fn end_frame(&self) -> Result<(), DeviceError> {
		self.call(Ok(()), |device| device.end_frame())?;
		if self.is_loss_pretended.take() { Err(DeviceError::DeviceLost) } else { Ok(()) }
	}

	//==============================================================================
	/// 장치를 일부러 잃게 하기.
	//==============================================================================
	fn lose_device(&self) -> bool {
		self.call(false, |device| device.lose_device())
	}

	//==============================================================================
	/// 맡긴 명령을 GPU 로 보내기.
	//==============================================================================
	fn flush(&self) {
		self.call((), |device| device.flush());
	}

	//==============================================================================
	/// 패스 열기. (앞단은 살아 있는 판만 묶는다)
	//==============================================================================
	fn begin_pass(&self, descriptor: &PassDescriptor) {
		if self.device.borrow().is_none() {
			return;
		}
		let target = self.open_optional(descriptor.target).expect("앞단은 살아 있는 판의 패스만 연다");
		self.call((), |device| device.begin_pass(&PassDescriptor { target, ..*descriptor }));
	}

	//==============================================================================
	/// 패스 닫기.
	//==============================================================================
	fn end_pass(&self) {
		self.call((), |device| device.end_pass());
	}

	//==============================================================================
	/// 파이프라인 고르기.
	//==============================================================================
	fn set_pipeline(&self, descriptor: &PipelineDescriptor) -> Result<(), String> {
		self.call_with(descriptor.program, Ok(()), |device, program| device.set_pipeline(&PipelineDescriptor { program, ..*descriptor }))
	}

	//==============================================================================
	/// 정점 묶음 고르기.
	//==============================================================================
	#[inline]
	fn set_vertex_input(&self, vertex_input: Option<VertexInputHandle>) {
		let vertex_input = vertex_input.and_then(|vertex_input| self.open(vertex_input));
		self.call((), |device| device.set_vertex_input(vertex_input));
	}

	//==============================================================================
	/// 고정 정점 속성.
	//==============================================================================
	fn set_constant_attribute(&self, location: u32, value: [f32; 4]) {
		self.call((), |device| device.set_constant_attribute(location, value));
	}

	//==============================================================================
	/// 유닛의 텍스처와 샘플러 고르기.
	//==============================================================================
	#[inline]
	fn set_texture(&self, texture_unit: u32, texture: Option<TextureHandle>, sampler: Option<SamplerHandle>) {
		let texture = texture.and_then(|texture| self.open(texture));
		let sampler = sampler.and_then(|sampler| self.open(sampler));
		self.call((), |device| device.set_texture(texture_unit, texture, sampler));
	}

	//==============================================================================
	/// 유니폼 블록의 버퍼 고르기.
	//==============================================================================
	#[inline]
	fn set_uniform_buffer(&self, block_binding: u32, buffer: BufferHandle, byte_range: Option<(usize, usize)>) {
		self.call_with(buffer, (), |device, buffer| device.set_uniform_buffer(block_binding, buffer, byte_range));
	}

	//==============================================================================
	/// 뷰포트.
	//==============================================================================
	fn set_viewport(&self, rect: [i32; 4]) {
		self.call((), |device| device.set_viewport(rect));
	}

	//==============================================================================
	/// 가위.
	//==============================================================================
	fn set_scissor(&self, rect: Option<[i32; 4]>) {
		self.call((), |device| device.set_scissor(rect));
	}

	//==============================================================================
	/// 스텐실 기준값.
	//==============================================================================
	fn set_stencil_reference(&self, reference: u8) {
		self.call((), |device| device.set_stencil_reference(reference));
	}

	//==============================================================================
	/// 섞기 색.
	//==============================================================================
	fn set_blend_color(&self, color: [f32; 4]) {
		self.call((), |device| device.set_blend_color(color));
	}

	//==============================================================================
	/// 네모 비우기.
	//==============================================================================
	fn clear_rect(&self, rect: [i32; 4], colors: &[Option<[f32; 4]>], color_write: [bool; 4], depth: Option<f32>, stencil: Option<(u8, u8)>) {
		self.call((), |device| device.clear_rect(rect, colors, color_write, depth, stencil));
	}

	//==============================================================================
	/// 그리기.
	//==============================================================================
	#[inline]
	fn draw(&self, draw_call: &DrawCall) {
		self.call((), |device| device.draw(draw_call));
	}

	//==============================================================================
	/// 판에서 판으로 옮기기.
	//==============================================================================
	fn blit(&self, descriptor: &BlitDescriptor) {
		if let (Some(source), Some(target)) = (self.open_optional(descriptor.source), self.open_optional(descriptor.target)) {
			self.call((), |device| device.blit(&BlitDescriptor { source, target, ..*descriptor }));
		}
	}

	//==============================================================================
	/// 멀티샘플 판을 통째로 풀기.
	//==============================================================================
	fn resolve_target(&self, descriptor: &ResolveDescriptor) {
		if let (Some(source), Some(target)) = (self.open(descriptor.source), self.open_optional(descriptor.target)) {
			self.call((), |device| device.resolve_target(&ResolveDescriptor { source, target, ..*descriptor }));
		}
	}

	//==============================================================================
	/// 판의 네모를 텍스처로 옮기기.
	//==============================================================================
	fn copy_target_to_texture(&self, source: Option<RenderTargetHandle>, source_origin: [i32; 2], texture: TextureHandle, region: &TextureRegion) {
		if let Some(source) = self.open_optional(source) {
			self.call_with(texture, (), |device, texture| device.copy_target_to_texture(source, source_origin, texture, region));
		}
	}

	//==============================================================================
	/// 판의 네모를 읽기. (잃은 동안은 받은 자리를 그대로 두고, 되살린 뒤의 죽은 이름이면 까닭)
	//==============================================================================
	fn read_target(&self, source: Option<RenderTargetHandle>, attachment_index: usize, rect: [i32; 4], format: TextureFormat, bytes: &mut [u8]) -> Result<(), String> {
		if self.device.borrow().is_none() {
			return Ok(());
		}
		let source = self.open_optional(source).ok_or_else(|| String::from("앞서 잃은 그래픽 장치의 판입니다."))?;
		self.call(Ok(()), |device| device.read_target(source, attachment_index, rect, format, bytes))
	}

	//==============================================================================
	/// GPU 시간 재기 시작. (장치가 앞의 재기를 다시 쓰면 이름도 그대로다)
	//==============================================================================
	fn begin_timer(&self, previous_timer: Option<TimerHandle>) -> Option<TimerHandle> {
		let previous_device_timer = previous_timer.and_then(|timer| self.open(timer));
		let device_timer = self.call(None, |device| device.begin_timer(previous_device_timer))?;
		if previous_device_timer == Some(device_timer) { previous_timer } else { Some(self.publish(device_timer)) }
	}

	//==============================================================================
	/// GPU 시간 재기 끝.
	//==============================================================================
	fn end_timer(&self) {
		self.call((), |device| device.end_timer());
	}

	//==============================================================================
	/// 잰 시간.
	//==============================================================================
	fn read_timer(&self, timer: TimerHandle) -> Option<u64> {
		self.call_with(timer, None, |device, timer| device.read_timer(timer))
	}

	//==============================================================================
	/// GPU 시계가 끊겼는지.
	//==============================================================================
	fn take_timer_disjoint(&self) -> bool {
		self.call(false, |device| device.take_timer_disjoint())
	}

	//==============================================================================
	/// 재기 지우기.
	//==============================================================================
	fn delete_timer(&self, timer: TimerHandle) {
		self.delete(timer, |device, timer| device.delete_timer(timer));
	}

	//==============================================================================
	/// 맡긴 명령이 모두 끝나기를 기다리기.
	//==============================================================================
	fn wait_idle(&self) {
		self.call((), |device| device.wait_idle());
	}

	//==============================================================================
	/// 프로그램이 끝난다고 알리기.
	//==============================================================================
	fn prepare_exit(&self) {
		self.call((), |device| device.prepare_exit());
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	//==============================================================================
	/// 새 이름은 첫 장치의 살아 있던 번호와 겹치지 않고, 죽인 이름과 지운 이름은 되살아나지 않는다.
	//==============================================================================
	#[test]
	fn names_never_come_back() {
		let number = |value: u32| NonZeroU32::new(value).unwrap();
		let mut name_table = NameTable::default();
		// 첫 장치에서 1 과 3 이 살아 있었다.
		name_table.first_number_set.extend([number(1), number(3)]);
		let name_list: Vec<NonZeroU32> = (1..=4).map(|value| name_table.publish(Some(number(value)))).collect();
		assert!(name_list.iter().all(|name| !name_table.first_number_set.contains(name)), "{:?}", name_list);
		assert_eq!(name_list.iter().map(|name| name_table.find(*name)).collect::<Vec<_>>(), (1..=4).map(|value| Some(number(value))).collect::<Vec<_>>());
		assert_eq!((name_table.find(number(1)), name_table.close(number(3))), (None, None), "첫 장치의 번호는 죽은 이름이다");
		assert_eq!(name_table.close(name_list[2]), Some(number(3)));
		assert_eq!((name_table.find(name_list[2]), name_table.close(name_list[2])), (None, None));
		let dead_name = name_table.publish(None);
		assert_eq!(name_table.find(dead_name), None);
		name_table.kill_all();
		let next_list: Vec<NonZeroU32> = (1..=6).map(|value| name_table.publish(Some(number(value)))).collect();
		assert!(name_list.iter().chain([&dead_name]).all(|name| name_table.find(*name).is_none() && !next_list.contains(name)), "{:?} {:?}", name_list, next_list);
		assert!(next_list.iter().all(|name| name.get() < 0x8000_0000));
	}

	//==============================================================================
	/// 유니폼의 자리는 그 프로그램에만 통하고, 다시 물으면 같고, 지운 프로그램과 죽인 것은 되살아나지 않는다.
	//==============================================================================
	#[test]
	fn locations_belong_to_their_program() {
		let (first_program, second_program) = (ProgramHandle::from_index(NonZeroU32::new(1).unwrap()), ProgramHandle::from_index(NonZeroU32::new(2).unwrap()));
		let mut location_table = LocationTable::default();
		// 첫 장치가 0 과 2 와 가장 큰 수를 준 적이 있다.
		location_table.first_number_set.extend([0, 2, u32::MAX]);
		let name_list = [location_table.publish(first_program, 0), location_table.publish(first_program, u32::MAX), location_table.publish(second_program, 0)];
		assert_eq!(name_list, [1, 3, 4], "첫 장치의 번호를 비켜 준다");
		assert_eq!(location_table.publish(first_program, u32::MAX), 3, "같은 유니폼은 같은 이름이다");
		assert_eq!([location_table.find(first_program, 3), location_table.find(second_program, 3), location_table.find(first_program, 0)], [Some(u32::MAX), None, None]);
		location_table.close_program(first_program);
		assert_eq!([location_table.find(first_program, 3), location_table.find(second_program, 4)], [None, Some(0)]);
		location_table.kill_all();
		assert_eq!((location_table.find(second_program, 4), location_table.publish(second_program, 0)), (None, 5));
	}

	//==============================================================================
	/// 환경 변수의 목록에서 수만 읽는다.
	//==============================================================================
	#[test]
	fn lost_frames_are_read_from_text() {
		assert!(read_lost_frame_list(None).is_empty() && read_lost_frame_list(Some("")).is_empty());
		assert_eq!(read_lost_frame_list(Some("30, 60,x,90")), [30, 60, 90]);
	}
}
