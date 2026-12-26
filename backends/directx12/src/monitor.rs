//==============================================================================
//! 부름과 오류의 수. (재기와 시험용)
//! - 장치를 엔진에 끼우면 장치를 다시 꺼낼 수 없다. 그래서 끼우기 앞에 이 손잡이를 받아 두고, 끼운 뒤에도 센 수를 읽는다.
//==============================================================================
use std::cell::Cell;
use std::rc::Rc;

/// 세는 칸들.
#[derive(Default)]
pub(crate) struct MonitorCounts {
	pub(crate) draw_count: Cell<u64>,
	pub(crate) barrier_count: Cell<u64>,
	pub(crate) barrier_call_count: Cell<u64>,
	pub(crate) descriptor_copy_count: Cell<u64>,
	pub(crate) list_count: Cell<u64>,
	pub(crate) error_count: Cell<u64>,
}

//==============================================================================
/// 칸에 더하기.
//==============================================================================
#[inline]
pub(crate) fn add_count(count: &Cell<u64>, added_count: u64) {
	count.set(count.get() + added_count);
}

/// 지금까지의 부름의 수. (DirectX12Monitor::read_call_counts)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DirectX12CallCounts {
	/// 그리기 명령.
	pub draw_count: u64,
	/// 상태를 옮긴 장벽.
	pub barrier_count: u64,
	/// 장벽을 낸 부름. (한 번에 여럿을 낸다)
	pub barrier_call_count: u64,
	/// 셰이더가 보는 더미로 옮겨 적은 서술자.
	pub descriptor_copy_count: u64,
	/// 연 명령 목록.
	pub command_list_count: u64,
}

//==============================================================================
/// 장치가 센 수를 읽는 손잡이. (DirectX12Device::get_monitor)
///
/// # 예제
/// ```rust,no_run
/// use vanilla_directx12::DirectX12Device;
///
/// let device = DirectX12Device::new(Vec::new()).expect("DirectX 12");
/// let monitor = device.get_monitor();
/// // The device can be installed into the engine now.
/// println!("{:?} {}", monitor.read_call_counts(), monitor.read_error_count());
/// ```
//==============================================================================
#[derive(Clone)]
pub struct DirectX12Monitor(pub(crate) Rc<MonitorCounts>);

impl DirectX12Monitor {
	//==============================================================================
	/// 지금까지의 부름의 수.
	///
	/// # 돌려줌
	/// 부름의 수.
	//==============================================================================
	pub fn read_call_counts(&self) -> DirectX12CallCounts {
		let counts = &self.0;
		DirectX12CallCounts { draw_count: counts.draw_count.get(), barrier_count: counts.barrier_count.get(), barrier_call_count: counts.barrier_call_count.get(), descriptor_copy_count: counts.descriptor_copy_count.get(), command_list_count: counts.list_count.get() }
	}

	//==============================================================================
	/// GPU 와 검사 층이 낸 오류의 수. (까닭은 표준 오류에 적힌다)
	///
	/// # 돌려줌
	/// 수.
	//==============================================================================
	pub fn read_error_count(&self) -> u64 {
		self.0.error_count.get()
	}
}
