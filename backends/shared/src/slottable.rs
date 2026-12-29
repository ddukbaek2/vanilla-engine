//==============================================================================
//! 자원 번호의 표. (손잡이의 번호로 칸을 바로 찾는다)
//! - 번호는 아래 20 비트가 칸(1 부터), 그 위 11 비트가 그 칸을 다시 쓴 횟수다. 늘 0x8000_0000 아래라 버퍼와 정점 묶음의 약속(DeviceHandle)도 지킨다.
//! - 지운 자원의 번호로 물으면 None 이다. 칸을 2048 번 다시 쓰면 옛 번호가 되살아날 수 있다.
//==============================================================================
use std::num::NonZeroU32;

/// 칸의 비트 수.
const SLOT_BIT_COUNT: u32 = 20;
/// 칸의 마스크.
const SLOT_MASK: u32 = (1 << SLOT_BIT_COUNT) - 1;
/// 다시 쓴 횟수의 마스크.
const GENERATION_MASK: u32 = 0x7FF;

/// 칸 하나.
struct Slot<T> {
	generation: u32,
	value: Option<T>,
}

//==============================================================================
/// 자원의 표.
///
/// # 예제
/// 지운 번호는 바로 죽는다
/// ```rust
/// use vanilla_backendshared::SlotTable;
///
/// let mut table = SlotTable::new();
/// let first = table.insert("first");
/// assert_eq!(table.remove(first), Some("first"));
/// let second = table.insert("second");
/// // The slot is reused, but the old number does not reach it.
/// assert_eq!((table.get(first), table.get(second)), (None, Some(&"second")));
/// assert_eq!(table.iter_mut().count(), 1);
/// ```
//==============================================================================
pub struct SlotTable<T> {
	slot_list: Vec<Slot<T>>,
	free_slot_list: Vec<u32>,
}

impl<T> Default for SlotTable<T> {
	//==============================================================================
	/// 빈 표.
	//==============================================================================
	fn default() -> SlotTable<T> {
		SlotTable::new()
	}
}

impl<T> SlotTable<T> {
	//==============================================================================
	/// 빈 표.
	//==============================================================================
	pub const fn new() -> SlotTable<T> {
		SlotTable { slot_list: Vec::new(), free_slot_list: Vec::new() }
	}

	//==============================================================================
	/// 넣기.
	///
	/// # 인자
	/// - `value`: 자원.
	///
	/// # 돌려줌
	/// 번호. (칸이 모자라면 멈춘다, 한 종류에 약 백만 개다)
	//==============================================================================
	pub fn insert(&mut self, value: T) -> NonZeroU32 {
		let slot_index = match self.free_slot_list.pop() {
			Some(slot_index) => {
				self.slot_list[slot_index as usize].value = Some(value);
				slot_index
			}
			None => {
				assert!((self.slot_list.len() as u32) < SLOT_MASK, "그래픽 장치: 한 종류의 자원이 너무 많습니다. ({} 개)", self.slot_list.len());
				self.slot_list.push(Slot { generation: 0, value: Some(value) });
				self.slot_list.len() as u32 - 1
			}
		};
		NonZeroU32::new(self.slot_list[slot_index as usize].generation << SLOT_BIT_COUNT | (slot_index + 1)).expect("칸 번호는 1 부터다")
	}

	//==============================================================================
	/// 읽기. (지웠거나 모르는 번호면 None)
	//==============================================================================
	#[inline]
	pub fn get(&self, index: NonZeroU32) -> Option<&T> {
		let slot = self.slot_list.get(((index.get() & SLOT_MASK) as usize).wrapping_sub(1))?;
		if slot.generation != index.get() >> SLOT_BIT_COUNT {
			return None;
		}
		slot.value.as_ref()
	}

	//==============================================================================
	/// 고치기.
	//==============================================================================
	#[inline]
	pub fn get_mut(&mut self, index: NonZeroU32) -> Option<&mut T> {
		let slot = self.slot_list.get_mut(((index.get() & SLOT_MASK) as usize).wrapping_sub(1))?;
		if slot.generation != index.get() >> SLOT_BIT_COUNT {
			return None;
		}
		slot.value.as_mut()
	}

	//==============================================================================
	/// 빼기. (그 번호는 바로 죽는다)
	//==============================================================================
	pub fn remove(&mut self, index: NonZeroU32) -> Option<T> {
		let slot_index = (index.get() & SLOT_MASK).wrapping_sub(1);
		let slot = self.slot_list.get_mut(slot_index as usize)?;
		if slot.generation != index.get() >> SLOT_BIT_COUNT {
			return None;
		}
		let value = slot.value.take()?;
		slot.generation = (slot.generation + 1) & GENERATION_MASK;
		self.free_slot_list.push(slot_index);
		Some(value)
	}

	//==============================================================================
	/// 살아 있는 것 모두 고치기. (칸의 차례)
	///
	/// # 돌려줌
	/// 살아 있는 값마다 하나.
	//==============================================================================
	pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut T> {
		self.slot_list.iter_mut().filter_map(|slot| slot.value.as_mut())
	}

	//==============================================================================
	/// 살아 있는 수.
	//==============================================================================
	pub fn count(&self) -> usize {
		self.slot_list.len() - self.free_slot_list.len()
	}
}
