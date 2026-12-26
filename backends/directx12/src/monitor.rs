//==============================================================================
//! 부름과 오류의 수. (재기와 시험용)
//! - 장치를 엔진에 끼우면 장치를 다시 꺼낼 수 없다. 그래서 끼우기 앞에 이 손잡이를 받아 두고, 끼운 뒤에도 센 수를 읽는다.
//==============================================================================
use std::cell::Cell;
use std::rc::Rc;

/// 재느라 빼는 갈래: 그리기 명령.
pub(crate) const SKIPPED_DRAWS: u32 = 1;
/// 재느라 빼는 갈래: 파이프라인 상태와 도형.
pub(crate) const SKIPPED_PIPELINES: u32 = 2;
/// 재느라 빼는 갈래: 뿌리 서명과 그 인자. (유니폼 블록의 주소, 표, 상수. 서명 없이 인자만 걸 수 없어 함께 뺀다)
pub(crate) const SKIPPED_ARGUMENTS: u32 = 4;
/// 재느라 빼는 갈래: 정점과 색인의 버퍼.
pub(crate) const SKIPPED_VERTICES: u32 = 8;
/// 재느라 빼는 갈래: 더미, 뷰포트, 가위, 스텐실 기준값, 섞기 색.
pub(crate) const SKIPPED_STATES: u32 = 16;

/// 세는 칸들.
#[derive(Default)]
pub(crate) struct MonitorCounts {
	/// 명령 목록의 함수와 서술자 복사를 부른 수. (commandlist.rs)
	pub(crate) function_count: Cell<u64>,
	/// 재느라 부르지 않는 갈래. (SKIPPED_*, 0 이면 모두 부른다)
	pub(crate) skipped_mask: Cell<u32>,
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
	/// 명령 목록의 함수와 서술자를 옮기는 함수를 부른 수. (그리기, 장벽, 비우기까지 모두)
	pub function_count: u64,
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
		DirectX12CallCounts { function_count: counts.function_count.get(), draw_count: counts.draw_count.get(), barrier_count: counts.barrier_count.get(), barrier_call_count: counts.barrier_call_count.get(), descriptor_copy_count: counts.descriptor_copy_count.get(), command_list_count: counts.list_count.get() }
	}

	//==============================================================================
	/// 갈래를 골라 Direct3D 의 함수를 부르지 않기. (재기용, 그림이 그려지지 않는다)
	/// - 나머지는 그대로 하므로, 모두 빼고 잰 시간이 이 크레이트의 몫이고 줄어든 시간이 런타임과 드라이버의 몫이다.
	///
	/// # 인자
	/// - `kind_name_list`: 뺄 갈래. (draws, pipelines, arguments, vertices, states, 비면 모두 부른다) 그리기를 남기고 다른 것을 빼면 GPU 가 걸리지 않은 것을 읽으므로 그리기도 함께 뺀다.
	//==============================================================================
	#[doc(hidden)]
	pub fn skip_calls(&self, kind_name_list: &[&str]) {
		let mask = kind_name_list.iter().fold(0, |mask, kind_name| mask | SKIPPED_DRAWS | match *kind_name {
			"draws" => SKIPPED_DRAWS,
			"pipelines" => SKIPPED_PIPELINES,
			"arguments" => SKIPPED_ARGUMENTS,
			"vertices" => SKIPPED_VERTICES,
			"states" => SKIPPED_STATES,
			_ => panic!("모르는 갈래입니다. ({})", kind_name),
		});
		self.0.skipped_mask.set(mask);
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
