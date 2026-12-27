//==============================================================================
//! 부름과 오류의 수. (재기와 시험용)
//! - 장치를 엔진에 끼우면 장치를 다시 꺼낼 수 없다. 그래서 끼우기 앞에 이 손잡이를 받아 두고, 끼운 뒤에도 센 수를 읽는다.
//==============================================================================
use crate::gpu::Gpu;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

/// 세는 칸들.
#[derive(Default)]
pub(crate) struct MonitorCounts {
	/// 그리는 길에서 명령 버퍼에 적은 명령의 수. (걸기, 그리기, 장벽, 패스 여닫기)
	pub(crate) command_count: Cell<u64>,
	pub(crate) draw_count: Cell<u64>,
	pub(crate) barrier_count: Cell<u64>,
	pub(crate) barrier_call_count: Cell<u64>,
	/// 새로 적은 서술자 집합.
	pub(crate) descriptor_set_count: Cell<u64>,
	/// 연 렌더 패스.
	pub(crate) render_pass_count: Cell<u64>,
	/// 연 명령 버퍼.
	pub(crate) command_buffer_count: Cell<u64>,
	pub(crate) error_count: Cell<u64>,
}

//==============================================================================
/// 칸에 더하기.
//==============================================================================
#[inline]
pub(crate) fn add_count(count: &Cell<u64>, added_count: u64) {
	count.set(count.get() + added_count);
}

//==============================================================================
/// 지금까지의 부름의 수. (VulkanMonitor::read_call_counts)
//==============================================================================
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VulkanCallCounts {
	/// 그리는 길에서 명령 버퍼에 적은 명령. (걸기, 그리기, 장벽, 패스 여닫기까지)
	pub command_count: u64,
	/// 그리기 명령.
	pub draw_count: u64,
	/// 이미지의 상태를 옮긴 장벽.
	pub barrier_count: u64,
	/// 장벽을 낸 부름. (한 번에 여럿을 낸다)
	pub barrier_call_count: u64,
	/// 새로 적은 서술자 집합.
	pub descriptor_set_count: u64,
	/// 연 렌더 패스. (끊었다 이은 것도 센다)
	pub render_pass_count: u64,
	/// 연 명령 버퍼.
	pub command_buffer_count: u64,
}

//==============================================================================
/// 장치가 센 수를 읽는 손잡이. (VulkanDevice::get_monitor)
///
/// # 예제
/// ```rust,no_run
/// use vanilla_vulkan::VulkanDevice;
///
/// let device = VulkanDevice::new(Vec::new()).expect("Vulkan");
/// let monitor = device.get_monitor();
/// println!("{:?} {}", monitor.read_call_counts(), monitor.read_error_count());
/// ```
//==============================================================================
#[derive(Clone)]
pub struct VulkanMonitor {
	pub(crate) counts: Rc<MonitorCounts>,
	pub(crate) gpu: Arc<Gpu>,
}

impl VulkanMonitor {
	//==============================================================================
	/// 지금까지의 부름의 수.
	///
	/// # 돌려줌
	/// 부름의 수.
	//==============================================================================
	pub fn read_call_counts(&self) -> VulkanCallCounts {
		let counts = &self.counts;
		VulkanCallCounts {
			command_count: counts.command_count.get(),
			draw_count: counts.draw_count.get(),
			barrier_count: counts.barrier_count.get(),
			barrier_call_count: counts.barrier_call_count.get(),
			descriptor_set_count: counts.descriptor_set_count.get(),
			render_pass_count: counts.render_pass_count.get(),
			command_buffer_count: counts.command_buffer_count.get(),
		}
	}

	//==============================================================================
	/// 드라이버와 검사 층이 낸 오류와 경고의 수. (까닭은 표준 오류에 적힌다)
	///
	/// # 돌려줌
	/// 수.
	//==============================================================================
	pub fn read_error_count(&self) -> u64 {
		self.counts.error_count.get() + self.gpu.read_message_count()
	}
}
