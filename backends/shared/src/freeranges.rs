//==============================================================================
//! 큰 덩어리의 빈 구간들. (GPU 의 메모리나 버퍼 하나를 잘라 쓰고 돌려받을 때)
//! - 무엇을 자르는지는 모른다. 시작 자리와 길이만 센다. GPU 가 다 쓴 뒤에 돌려주는 것은 부르는 쪽의 몫이다.
//==============================================================================

//==============================================================================
/// 덩어리의 빈 구간들. (시작 자리의 차례)
///
/// # 예제
/// 자르고 돌려주면 하나로 다시 이어진다
/// ```rust
/// use vanilla_backendshared::FreeRanges;
///
/// let mut free_ranges = FreeRanges::new(1024);
/// let first = free_ranges.take(100, 256).unwrap();
/// let second = free_ranges.take(300, 256).unwrap();
/// assert_eq!((first, second), (0, 256));
/// free_ranges.give(first, 100);
/// free_ranges.give(second, 300);
/// assert!(free_ranges.is_empty());
/// ```
//==============================================================================
pub struct FreeRanges {
	range_list: Vec<(u64, u64)>,
	byte_count: u64,
}

impl FreeRanges {
	//==============================================================================
	/// 모두 빈 덩어리.
	///
	/// # 인자
	/// - `byte_count`: 덩어리의 바이트.
	//==============================================================================
	pub fn new(byte_count: u64) -> FreeRanges {
		FreeRanges { range_list: vec![(0, byte_count)], byte_count }
	}

	//==============================================================================
	/// 구간 받기. (맞는 것 가운데 가장 작은 빈 구간에서)
	///
	/// # 인자
	/// - `byte_count`: 바이트.
	/// - `alignment`: 시작 자리가 맞출 배수.
	///
	/// # 돌려줌
	/// 시작 자리. 맞는 구간이 없으면 None.
	//==============================================================================
	pub fn take(&mut self, byte_count: u64, alignment: u64) -> Option<u64> {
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
	///
	/// # 인자
	/// - `start`: take 가 준 시작 자리.
	/// - `byte_count`: 받을 때의 바이트.
	//==============================================================================
	pub fn give(&mut self, start: u64, byte_count: u64) {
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
	pub fn is_empty(&self) -> bool {
		self.range_list == [(0, self.byte_count)]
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
