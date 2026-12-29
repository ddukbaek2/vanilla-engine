//==============================================================================
//! 창에 내기. (창의 표면에 스왑체인을 붙이고, 다 그린 화면을 그 버퍼로 옮겨 넘긴다)
//! - 엔진은 장치의 화면 텍스처에 그리고, 프레임을 닫을 때 위아래로 돌려 버퍼에 한 번 옮긴다. (copy.rs 의 draw_window_buffer) 그래서 넘기지 않는 프레임(숨기거나 접은 창, 버퍼가 아직 오지 않은 때)도 그대로 그려지고 읽힌다.
//! - 스왑체인이 없는 동안(크기가 0 인 창, 다시 짓지 못한 때)에도 장치는 그대로 돈다. 짓지 못했으면 1 초 뒤에 다시 짓는다.
//!
//! # 색
//! - 형식은 sRGB 로 바꾸지 않는 8 비트(R8G8B8A8_UNORM, 창이 그것을 받지 않으면 B8G8R8A8_UNORM)이고 색 공간은 바탕 화면의 다른 창과 같은 sRGB 다. 셰이더가 낸 값이 그대로 나간다. 형식을 고르게 두면 sRGB 로 한 번 더 바꾸는 것이 먼저 오는 드라이버가 많으므로 이 둘만 찾는다.
//! - 알파는 보지 않게 한다. (OPAQUE) 게임이 알파를 1 로 두지 않아도 뒤의 창이 비치지 않는다.
//!
//! # 크기
//! - 화면의 크기가 버퍼와 달라지면 프레임 머리에서 GPU 를 비우고 다시 짓는다. 창이 크기를 정해 주는 곳(윈도우, X11)에서는 창의 크기가 이기고, 정해 주지 않는 곳(웨이랜드)에서는 엔진이 준 크기로 짓는다. 창과 엔진의 크기가 어긋난 한두 프레임은 넘기지 않는다.
//! - 드라이버가 낡았다고 하면(OUT_OF_DATE) 다음 프레임 머리에서 다시 짓는다. 넘어가기는 하지만 맞지 않는다는 답(SUBOPTIMAL)이면 한 번만 다시 짓고, 그래도 같은 답이면 그대로 쓴다. 늘 그렇게 답하는 창이 있다. 그 답이 한동안 오지 않으면, 다음에 오는 것은 새 까닭으로 보고 다시 한 번 짓는다. (SuboptimalMemory)
//! - 표면을 잃으면(SURFACE_LOST) 같은 창에 표면부터 다시 짓는다. 짓지 못하면 표면이 없는 채로 1 초 뒤에 다시 짓는다.
//!
//! # 기다리는 자리
//! - 화면의 주사를 기다리는 곳은 프레임을 닫는 끝의 wait_for_next_frame 하나다. 방금 그린 것을 넘긴 뒤, 다음 버퍼를 받아 그 버퍼를 정말 쓸 수 있을 때까지 선다. 받는 함수는 버퍼가 비기 전에 번호만 먼저 줄 수 있어, 함께 켜지는 펜스까지 기다린다.
//! - 버퍼는 셋이라, 화면에 나간 하나를 빼면 밀린 프레임은 둘까지다. (다른 두 장치와 같다) 드라이버가 버퍼를 더 두라고 하면 그만큼 깊어진다.
//! - 가려지거나 잠긴 화면은 버퍼를 돌려주지 않을 수 있다. 0.1 초 안에 오지 않으면, 그 뒤로는 서지 않고 물어보기만 하다가 오면 다시 넘긴다.
//! - 수직 동기를 켜면 FIFO, 끄면 IMMEDIATE(없으면 MAILBOX, 그것도 없으면 FIFO)로 넘긴다.
//! - 웨이랜드에서는 수직 동기를 켜도 MAILBOX 로 넘기고, 걸음은 엔진이 프레임 콜백으로 맞춘다. 메사의 FIFO 는 가려진 창에 넘기는 함수(vkQueuePresentKHR) 안에서 시간의 한도 없이 서기 때문이다. OpenGL 로 그릴 때와 같은 길이다. (엔진의 desktop/waylandframecallback.rs)
//! - 보이지 않는 창(숨김, 접음)에는 넘기지 않는다. 그동안은 화면의 주사율만큼 쉬어 프레임의 빠르기를 지킨다.
//!
//! # 신호
//! - 버퍼를 받은 신호와 그 펜스는 한 벌이고, 그 버퍼에 그린 명령이 끝난 뒤에 다시 쓴다. 받아 놓고 쓰지 못한 것(크기를 바꿀 때)은 켜진 뒤에 버린다.
//! - 다 그렸다는 신호는 버퍼마다 하나다. 그 버퍼를 다시 받았으면 앞의 넘기기가 신호를 다 쓴 것이다.
//==============================================================================
use crate::commands::LOST_WAIT_NANOSECOND_COUNT;
use crate::gpu::{explain, Gpu};
use crate::texture::{ImageState, TargetAttachment, TextureBuilder};
use crate::windowtarget::WindowSurface;
use ash::vk;
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};
use vanilla::graphicsdevice::TextureFormat;

/// 버퍼를 판에 붙일 때의 엔진 형식. (바이트의 차례가 다른 버퍼도 채널의 뜻은 이것이다)
pub(crate) const WINDOW_FORMAT: TextureFormat = TextureFormat::Rgba8Unorm;
/// 받는 형식. (앞의 것부터)
const BUFFER_FORMAT_LIST: [vk::Format; 2] = [vk::Format::R8G8B8A8_UNORM, vk::Format::B8G8R8A8_UNORM];
/// 돌아가는 버퍼의 수. (화면에 나간 것, 넘긴 것, 다음에 그릴 것)
const WINDOW_BUFFER_COUNT: u32 = 3;
/// 버퍼를 기다리는 가장 긴 시간. (가장 느린 24 Hz 화면의 주사 둘보다 길다. 그보다 늦으면 창이 가려졌거나 화면이 잠긴 것이다)
const TURN_WAIT_DURATION: Duration = Duration::from_millis(100);
/// 스왑체인을 짓지 못했을 때 다시 지어 볼 때까지.
const REBUILD_WAIT_DURATION: Duration = Duration::from_secs(1);
/// 맞지 않는다는 답이 이만큼 이어서 오지 않으면 창이 맞게 된 것으로 본다. (새로 지은 스왑체인도 처음 몇 프레임은 맞다고 한 뒤에 맞지 않는다고 하는 드라이버가 있다. 버퍼의 수보다 훨씬 많아야 그 창에서 되풀이해 짓지 않는다)
const FITTING_FRAME_COUNT: u32 = 60;

/// 버퍼를 받을 때 켜지는 신호와 펜스.
#[derive(Clone, Copy)]
struct Turn {
	semaphore: vk::Semaphore,
	fence: vk::Fence,
}

/// 받아 둔 버퍼.
struct AcquiredBuffer {
	index: usize,
	turn: Turn,
	/// 화면이 다 쓰고 돌려준 것인지.
	is_ready: bool,
	/// 받을 때 맞지 않는다는 답이 왔는지.
	is_suboptimal: bool,
}

/// 맞지 않는다는 답(SUBOPTIMAL)의 기억.
#[derive(Default)]
struct SuboptimalMemory {
	/// 마지막 답이 그것인지.
	is_suboptimal: bool,
	/// 그 답 때문에 이미 다시 지었는지. (그러면 같은 답이 이어져도 그대로 쓴다)
	is_accepted: bool,
	/// 그 답 없이 이어서 넘긴 수.
	fitting_count: u32,
}

impl SuboptimalMemory {
	//==============================================================================
	/// 답 하나 적기. (맞지 않는다는 답은 올 때마다, 맞는다는 답은 프레임을 넘길 때마다)
	//==============================================================================
	fn note_answer(&mut self, is_suboptimal: bool) {
		self.is_suboptimal = is_suboptimal;
		self.fitting_count = if is_suboptimal { 0 } else { self.fitting_count.saturating_add(1) };
		self.is_accepted &= self.fitting_count < FITTING_FRAME_COUNT;
	}

	//==============================================================================
	/// 스왑체인을 다시 짓는다고 적기.
	//==============================================================================
	fn note_rebuild(&mut self) {
		self.is_accepted |= std::mem::take(&mut self.is_suboptimal);
		self.fitting_count = 0;
	}

	//==============================================================================
	/// 이 답 때문에 다시 지어야 하는지.
	//==============================================================================
	fn needs_rebuild(&self) -> bool {
		self.is_suboptimal && !self.is_accepted
	}
}

/// 스왑체인 하나.
struct Swapchain {
	swapchain: vk::SwapchainKHR,
	/// 버퍼마다 판에 붙은 것. (다시 짓기 앞에 모두 놓는다)
	buffer_list: Vec<TargetAttachment>,
	/// 버퍼마다 다 그렸다는 신호.
	rendered_semaphore_list: Vec<vk::Semaphore>,
	size: [u32; 2],
	/// 버퍼의 사본을 뜰 수 있게 지었는지.
	is_readable: bool,
}

/// 창에 내는 것.
pub(crate) struct WindowOutput {
	loader: ash::khr::swapchain::Device,
	format: vk::Format,
	present_mode: vk::PresentModeKHR,
	swapchain: Option<Swapchain>,
	acquired: Option<AcquiredBuffer>,
	free_turn_list: Vec<Turn>,
	/// 그리는 명령이 기다리는 것과 그 차례.
	used_turn_list: VecDeque<(u64, Turn)>,
	/// 쓰지 못하고 놓은 것. (켜진 뒤에 버린다)
	stale_turn_list: Vec<Turn>,
	/// 다시 지어야 하는지.
	is_outdated: bool,
	is_surface_lost: bool,
	suboptimal: SuboptimalMemory,
	/// 짓지 못했을 때 다시 지어 볼 때.
	rebuild_instant: Option<Instant>,
	/// 지금까지 넘긴 수.
	present_count: u32,
	use_vertical_sync: bool,
	/// 넘기지 않는 프레임이 쉬는 만큼.
	refresh_duration: Duration,
	/// 앞 프레임을 닫은 때.
	last_frame_instant: Instant,
	/// 보이지 않는 창에도 넘기는지. (시험과 재기용, 환경 변수 VANILLA_VULKAN_PRESENT_HIDDEN=1)
	is_hidden_presented: bool,
	/// 넘긴 버퍼의 사본을 남기는지와 그것. (시험용)
	is_presented_kept: bool,
	pub(crate) presented_copy: Option<TargetAttachment>,
	surface: WindowSurface,
	gpu: Arc<Gpu>,
}

//==============================================================================
/// 버퍼의 형식 고르기.
//==============================================================================
fn select_format(format_list: &[vk::SurfaceFormatKHR]) -> Option<vk::Format> {
	let is_supported = |format: vk::Format| format_list.iter().any(|supported| supported.color_space == vk::ColorSpaceKHR::SRGB_NONLINEAR && (supported.format == format || supported.format == vk::Format::UNDEFINED));
	BUFFER_FORMAT_LIST.into_iter().find(|format| is_supported(*format))
}

//==============================================================================
/// 넘기는 법 고르기. (FIFO 는 어디에나 있다)
//==============================================================================
fn select_present_mode(mode_list: &[vk::PresentModeKHR], use_vertical_sync: bool, is_paced_by_engine: bool) -> vk::PresentModeKHR {
	let wanted_list: &[vk::PresentModeKHR] = match (is_paced_by_engine, use_vertical_sync) {
		(true, true) => &[vk::PresentModeKHR::MAILBOX],
		(false, true) => &[],
		(_, false) => &[vk::PresentModeKHR::IMMEDIATE, vk::PresentModeKHR::MAILBOX],
	};
	wanted_list.iter().copied().find(|mode| mode_list.contains(mode)).unwrap_or(vk::PresentModeKHR::FIFO)
}

//==============================================================================
/// 지을 버퍼의 크기. (창이 크기를 정해 주면 그것, 아니면 화면의 크기를 받는 범위로 자른 것)
///
/// # 돌려줌
/// 가로와 세로. 지금은 지을 수 없으면(접은 창) None.
//==============================================================================
fn read_buffer_size(capabilities: &vk::SurfaceCapabilitiesKHR, screen_size: [u32; 2]) -> Option<[u32; 2]> {
	let (minimum, maximum) = (capabilities.min_image_extent, capabilities.max_image_extent);
	let size = [screen_size[0].min(maximum.width).max(minimum.width), screen_size[1].min(maximum.height).max(minimum.height)];
	(!size.contains(&0)).then_some(size)
}

//==============================================================================
/// 버퍼를 화면에 놓는 방향. (돌리지 않고 그리므로, 되면 돌리지 않은 것으로 내고 돌린 화면에 맞추는 것은 창에 맡긴다. 크기는 어느 쪽이든 표면이 받는 범위의 것이라 달라지지 않는다)
//==============================================================================
fn select_pre_transform(capabilities: &vk::SurfaceCapabilitiesKHR) -> vk::SurfaceTransformFlagsKHR {
	if capabilities.supported_transforms.contains(vk::SurfaceTransformFlagsKHR::IDENTITY) { vk::SurfaceTransformFlagsKHR::IDENTITY } else { capabilities.current_transform }
}

//==============================================================================
/// 지을 버퍼의 수. (받는 가장 큰 수가 0 이면 한도가 없다)
//==============================================================================
fn read_buffer_count(capabilities: &vk::SurfaceCapabilitiesKHR) -> u32 {
	let count = capabilities.min_image_count.max(WINDOW_BUFFER_COUNT);
	if capabilities.max_image_count > 0 { count.min(capabilities.max_image_count) } else { count }
}

impl WindowOutput {
	//==============================================================================
	/// 창에 스왑체인 붙이기.
	///
	/// # 인자
	/// - `gpu`: 이 표면에 넘길 수 있게 고른 장치.
	/// - `surface`: 창의 표면.
	/// - `builder`: 버퍼의 보기를 지을 것.
	/// - `screen_size`: 화면의 가로와 세로. (물리 픽셀)
	/// - `use_vertical_sync`: 화면의 주사를 기다리는지.
	///
	/// # 돌려줌
	/// 창에 내는 것. 붙이지 못하면 까닭.
	//==============================================================================
	pub(crate) fn new(gpu: Arc<Gpu>, surface: WindowSurface, builder: &mut TextureBuilder, screen_size: [u32; 2], use_vertical_sync: bool) -> Result<WindowOutput, String> {
		let format_list = explain("창이 받는 형식 묻기", surface.read_formats(gpu.physical_device))?;
		let format = select_format(&format_list).ok_or_else(|| format!("Vulkan 장치: 창이 sRGB 로 바꾸지 않는 8 비트 형식을 받지 않습니다. ({:?})", format_list.iter().map(|supported| (supported.format.as_raw(), supported.color_space.as_raw())).collect::<Vec<_>>()))?;
		let mode_list = explain("창이 받는 넘기는 법 묻기", surface.read_present_modes(gpu.physical_device))?;
		let mut output = WindowOutput {
			loader: ash::khr::swapchain::Device::new(&gpu.instance, &gpu.device),
			format,
			present_mode: select_present_mode(&mode_list, use_vertical_sync, surface.target.is_paced_by_engine()),
			swapchain: None,
			acquired: None,
			free_turn_list: Vec::new(),
			used_turn_list: VecDeque::new(),
			stale_turn_list: Vec::new(),
			is_outdated: true,
			is_surface_lost: false,
			suboptimal: SuboptimalMemory::default(),
			rebuild_instant: None,
			present_count: 0,
			use_vertical_sync,
			refresh_duration: surface.target.read_refresh_duration(),
			last_frame_instant: Instant::now(),
			is_hidden_presented: std::env::var("VANILLA_VULKAN_PRESENT_HIDDEN").is_ok_and(|value| value == "1"),
			is_presented_kept: false,
			presented_copy: None,
			surface,
			gpu,
		};
		explain("스왑체인 짓기", output.rebuild(builder, screen_size))?;
		Ok(output)
	}

	//==============================================================================
	/// 버퍼의 형식. (네모의 파이프라인을 미리 지을 때)
	//==============================================================================
	pub(crate) fn get_format(&self) -> vk::Format {
		self.format
	}

	//==============================================================================
	/// 스왑체인을 다시 지어야 하는지. (프레임 머리에서, 보이지 않는 창은 다시 보일 때 짓는다)
	///
	/// # 인자
	/// - `screen_size`: 화면의 가로와 세로.
	//==============================================================================
	pub(crate) fn needs_rebuild(&mut self, screen_size: [u32; 2]) -> bool {
		let is_same_size = self.swapchain.as_ref().is_some_and(|swapchain| swapchain.size == screen_size);
		let is_wrong = self.is_outdated || self.suboptimal.needs_rebuild();
		if is_same_size && !is_wrong || screen_size.contains(&0) || !self.is_shown() || self.rebuild_instant.is_some_and(|rebuild_instant| Instant::now() < rebuild_instant) {
			return false;
		}
		// 잃은 표면에는 묻지 않는다. (새로 짓다 실패했으면 널이다)
		if self.is_surface_lost {
			return true;
		}
		self.surface.target.follow_window();
		match self.surface.read_capabilities(self.gpu.physical_device) {
			Ok(capabilities) => {
				// 창과 엔진의 크기가 어긋난 동안에는 같은 것을 다시 짓지 않는다.
				read_buffer_size(&capabilities, screen_size).is_some_and(|size| is_wrong || self.swapchain.as_ref().is_none_or(|swapchain| swapchain.size != size))
			}
			Err(error) => {
				self.note_failure(error);
				true
			}
		}
	}

	//==============================================================================
	/// 버퍼를 놓기. (다시 짓기 앞에, 이 뒤에 무덤을 비운다)
	//==============================================================================
	pub(crate) fn release_buffers(&mut self) {
		if let Some(swapchain) = &mut self.swapchain {
			swapchain.buffer_list.clear();
		}
		if let Some(acquired) = self.acquired.take() {
			self.stale_turn_list.push(acquired.turn);
		}
	}

	//==============================================================================
	/// 스왑체인 다시 짓기. (GPU 가 쉬고 release_buffers 로 놓은 것까지 사라진 뒤에 부른다)
	/// - 접은 창이라 지을 수 없으면 짓지 않고 돌아온다. 그동안에는 넘기지 않는다.
	///
	/// # 인자
	/// - `builder`: 버퍼의 보기를 지을 것.
	/// - `screen_size`: 화면의 가로와 세로.
	///
	/// # 돌려줌
	/// 지었거나 지금은 지을 수 없으면 Ok. 짓지 못했으면 그 오류. (잠시 뒤에 다시 짓는다)
	//==============================================================================
	pub(crate) fn rebuild(&mut self, builder: &mut TextureBuilder, screen_size: [u32; 2]) -> Result<(), vk::Result> {
		self.refresh_duration = self.surface.target.read_refresh_duration();
		self.suboptimal.note_rebuild();
		if self.is_surface_lost {
			self.destroy_swapchain();
			let result = self.surface.renew(&self.gpu.entry, &self.gpu.instance, self.gpu.physical_device, self.gpu.queue_family);
			self.delay_after_failure(result)?;
			self.is_surface_lost = false;
		}
		let result = self.create_swapchain(builder, screen_size);
		self.delay_after_failure(result)?;
		// 새 버퍼는 비어 있어 바로 온다.
		let result = self.acquire(TURN_WAIT_DURATION);
		self.delay_after_failure(result).map(|_| ())
	}

	//==============================================================================
	/// 실패했으면 다시 지을 때를 정하기.
	//==============================================================================
	fn delay_after_failure<T>(&mut self, result: Result<T, vk::Result>) -> Result<T, vk::Result> {
		self.rebuild_instant = result.is_err().then(|| Instant::now() + REBUILD_WAIT_DURATION);
		result.inspect_err(|error| self.note_failure(*error))
	}

	//==============================================================================
	/// 스왑체인을 지어 앞의 것과 바꾸기.
	//==============================================================================
	fn create_swapchain(&mut self, builder: &mut TextureBuilder, screen_size: [u32; 2]) -> Result<(), vk::Result> {
		let capabilities = self.surface.read_capabilities(self.gpu.physical_device)?;
		let Some(size) = read_buffer_size(&capabilities, screen_size) else {
			self.destroy_swapchain();
			return Ok(());
		};
		let is_readable = self.is_presented_kept && capabilities.supported_usage_flags.contains(vk::ImageUsageFlags::TRANSFER_SRC);
		let composite_alpha = [vk::CompositeAlphaFlagsKHR::OPAQUE, vk::CompositeAlphaFlagsKHR::INHERIT, vk::CompositeAlphaFlagsKHR::PRE_MULTIPLIED, vk::CompositeAlphaFlagsKHR::POST_MULTIPLIED].into_iter().find(|alpha| capabilities.supported_composite_alpha.contains(*alpha)).unwrap_or(vk::CompositeAlphaFlagsKHR::OPAQUE);
		let information = vk::SwapchainCreateInfoKHR::default()
			.surface(self.surface.surface)
			.min_image_count(read_buffer_count(&capabilities))
			.image_format(self.format)
			.image_color_space(vk::ColorSpaceKHR::SRGB_NONLINEAR)
			.image_extent(vk::Extent2D { width: size[0], height: size[1] })
			.image_array_layers(1)
			.image_usage(if is_readable { vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_SRC } else { vk::ImageUsageFlags::COLOR_ATTACHMENT })
			.image_sharing_mode(vk::SharingMode::EXCLUSIVE)
			.pre_transform(select_pre_transform(&capabilities))
			.composite_alpha(composite_alpha)
			.present_mode(self.present_mode)
			// 가려진 자리의 화소는 그리지 않아도 된다. 화면은 따로 있는 텍스처라 읽는 값은 달라지지 않는다.
			.clipped(true)
			.old_swapchain(self.swapchain.as_ref().map_or(vk::SwapchainKHR::null(), |swapchain| swapchain.swapchain));
		// SAFETY: 이 장치와 창의 것이고, 앞 스왑체인의 버퍼를 쓰는 명령은 끝났다.
		let result = unsafe { self.loader.create_swapchain(&information, None) };
		// 넘겨준 앞의 것은 짓지 못했어도 다시 쓰지 못한다.
		self.destroy_swapchain();
		let mut swapchain = Swapchain { swapchain: result?, buffer_list: Vec::new(), rendered_semaphore_list: Vec::new(), size, is_readable };
		let result = self.open_buffers(builder, &mut swapchain);
		self.swapchain = Some(swapchain);
		self.is_outdated = result.is_err();
		result
	}

	//==============================================================================
	/// 버퍼마다 판에 붙을 것과 신호 짓기.
	//==============================================================================
	fn open_buffers(&self, builder: &mut TextureBuilder, swapchain: &mut Swapchain) -> Result<(), vk::Result> {
		// SAFETY: 막 지은 스왑체인이다.
		for image in unsafe { self.loader.get_swapchain_images(swapchain.swapchain) }? {
			let resource = builder.adopt_image(image, self.format);
			let attachment = builder.create_attachment(&resource, WINDOW_FORMAT, swapchain.size, 1, 0, 0, None, true).map_err(|error| {
				eprintln!("{}", error);
				vk::Result::ERROR_INITIALIZATION_FAILED
			})?;
			swapchain.buffer_list.push(attachment);
			// SAFETY: 이 장치의 것이다.
			swapchain.rendered_semaphore_list.push(unsafe { self.gpu.device.create_semaphore(&vk::SemaphoreCreateInfo::default(), None) }?);
		}
		Ok(())
	}

	//==============================================================================
	/// 스왑체인과 그 신호 버리기. (버퍼를 쓰는 것이 없을 때)
	//==============================================================================
	fn destroy_swapchain(&mut self) {
		let Some(swapchain) = self.swapchain.take() else {
			return;
		};
		// SAFETY: 큐가 쉰 뒤에 한 번 버린다.
		unsafe {
			for semaphore in swapchain.rendered_semaphore_list {
				self.gpu.device.destroy_semaphore(semaphore, None);
			}
			self.loader.destroy_swapchain(swapchain.swapchain, None);
		}
	}

	//==============================================================================
	/// 창이 준 답을 적어 두기.
	//==============================================================================
	fn note_failure(&mut self, error: vk::Result) {
		self.is_outdated = true;
		self.is_surface_lost |= error == vk::Result::ERROR_SURFACE_LOST_KHR;
	}

	//==============================================================================
	/// 다시 지으면 되는 답을 적어 두고, 나머지만 오류로 주기.
	//==============================================================================
	fn sort_failure<T>(&mut self, error: vk::Result, value: T) -> Result<T, vk::Result> {
		self.note_failure(error);
		match error {
			vk::Result::ERROR_OUT_OF_DATE_KHR | vk::Result::ERROR_SURFACE_LOST_KHR => Ok(value),
			_ => Err(error),
		}
	}

	//==============================================================================
	/// 넘길 수 있는 창인지. (숨기지도 접지도 않은 것)
	//==============================================================================
	fn is_shown(&self) -> bool {
		self.is_hidden_presented || self.surface.target.is_shown(self.present_count > 0)
	}

	//==============================================================================
	/// 쉬는 신호와 펜스 한 벌. (없으면 짓는다)
	//==============================================================================
	fn open_turn(&mut self) -> Result<Turn, vk::Result> {
		let device = &self.gpu.device;
		// SAFETY: 쉬는 것은 그것을 기다린 명령이 끝났다. 뒤가 실패하면 앞의 것을 바로 버린다.
		unsafe {
			if let Some(turn) = self.free_turn_list.pop() {
				if let Err(error) = device.reset_fences(&[turn.fence]) {
					self.free_turn_list.push(turn);
					return Err(error);
				}
				return Ok(turn);
			}
			let semaphore = device.create_semaphore(&vk::SemaphoreCreateInfo::default(), None)?;
			let fence = device.create_fence(&vk::FenceCreateInfo::default(), None).inspect_err(|_| device.destroy_semaphore(semaphore, None))?;
			Ok(Turn { semaphore, fence })
		}
	}

	//==============================================================================
	/// 한 벌 버리기.
	//==============================================================================
	fn destroy_turn(&self, turn: Turn) {
		// SAFETY: 켜졌고 기다리는 명령이 없다.
		unsafe {
			self.gpu.device.destroy_semaphore(turn.semaphore, None);
			self.gpu.device.destroy_fence(turn.fence, None);
		}
	}

	//==============================================================================
	/// 다 쓴 신호와 펜스를 거두기.
	///
	/// # 인자
	/// - `completed_serial`: GPU 가 끝낸 마지막 차례.
	//==============================================================================
	fn collect_turns(&mut self, completed_serial: u64) {
		while self.used_turn_list.front().is_some_and(|(serial, _)| *serial <= completed_serial) {
			self.free_turn_list.extend(self.used_turn_list.pop_front().map(|(_, turn)| turn));
		}
		for index in (0..self.stale_turn_list.len()).rev() {
			// SAFETY: 이 장치의 펜스의 값을 묻는다.
			if unsafe { self.gpu.device.get_fence_status(self.stale_turn_list[index].fence) } == Ok(true) {
				let turn = self.stale_turn_list.swap_remove(index);
				self.destroy_turn(turn);
			}
		}
	}

	//==============================================================================
	/// 다음 버퍼 받기. (받아 둔 것이 있으면 그것이 비기를 기다린다)
	///
	/// # 인자
	/// - `timeout`: 가장 길게 기다릴 시간. (0 이면 묻기만 한다)
	///
	/// # 돌려줌
	/// 그릴 수 있는 버퍼가 있으면 true. 다시 짓는 것으로 풀리지 않는 오류면 그것.
	//==============================================================================
	fn acquire(&mut self, timeout: Duration) -> Result<bool, vk::Result> {
		let start_instant = Instant::now();
		if self.acquired.is_none() {
			let Some(swapchain) = self.swapchain.as_ref().map(|swapchain| swapchain.swapchain) else {
				return Ok(false);
			};
			let turn = self.open_turn()?;
			// SAFETY: 신호와 펜스는 쉬고 있다. 한도 없이 서지 않는다.
			match unsafe { self.loader.acquire_next_image(swapchain, timeout.as_nanos() as u64, turn.semaphore, turn.fence) } {
				Ok((index, is_suboptimal)) => {
					if is_suboptimal {
						self.suboptimal.note_answer(true);
					}
					self.acquired = Some(AcquiredBuffer { index: index as usize, turn, is_ready: false, is_suboptimal });
				}
				Err(error) => {
					// 받지 못했으면 신호도 펜스도 켜지지 않는다.
					self.free_turn_list.push(turn);
					return if [vk::Result::TIMEOUT, vk::Result::NOT_READY].contains(&error) { Ok(false) } else { self.sort_failure(error, false) };
				}
			}
		}
		let (Some(acquired), Some(swapchain)) = (&mut self.acquired, &self.swapchain) else {
			return Ok(false);
		};
		if !acquired.is_ready {
			// SAFETY: 이 장치의 펜스다.
			match unsafe { self.gpu.device.wait_for_fences(&[acquired.turn.fence], true, timeout.saturating_sub(start_instant.elapsed()).as_nanos() as u64) } {
				Ok(()) => {
					acquired.is_ready = true;
					if let Some(buffer) = swapchain.buffer_list.get(acquired.index) {
						buffer.resource.state_table.borrow_mut().uniform = Some(ImageState::Acquired);
					}
				}
				Err(vk::Result::TIMEOUT) => {}
				Err(error) => {
					return Err(error);
				}
			}
		}
		Ok(acquired.is_ready)
	}

	//==============================================================================
	/// 이 프레임을 넘길 버퍼. (보이지 않는 창이거나, 크기가 다르거나, 버퍼가 아직 오지 않았으면 None)
	///
	/// # 인자
	/// - `screen_size`: 다 그린 화면의 크기.
	/// - `completed_serial`: GPU 가 끝낸 마지막 차례.
	///
	/// # 돌려줌
	/// 버퍼와, 그 사본을 남길지.
	//==============================================================================
	pub(crate) fn find_next_buffer(&mut self, screen_size: [u32; 2], completed_serial: u64) -> Result<Option<(TargetAttachment, bool)>, vk::Result> {
		self.collect_turns(completed_serial);
		if self.is_outdated || self.swapchain.as_ref().is_none_or(|swapchain| swapchain.size != screen_size) || !self.is_shown() || !self.acquire(Duration::ZERO)? {
			return Ok(None);
		}
		let (Some(acquired), Some(swapchain)) = (&self.acquired, &self.swapchain) else {
			return Ok(None);
		};
		Ok(swapchain.buffer_list.get(acquired.index).map(|buffer| (buffer.clone(), swapchain.is_readable)))
	}

	//==============================================================================
	/// 그 버퍼에 그린 명령에 붙일 신호. (버퍼를 받은 것과 다 그린 것)
	//==============================================================================
	pub(crate) fn read_semaphores(&self) -> Option<[vk::Semaphore; 2]> {
		let (acquired, swapchain) = (self.acquired.as_ref()?, self.swapchain.as_ref()?);
		Some([acquired.turn.semaphore, *swapchain.rendered_semaphore_list.get(acquired.index)?])
	}

	//==============================================================================
	/// 그려 둔 버퍼 넘기기. (그린 명령을 낸 뒤에 부른다)
	///
	/// # 인자
	/// - `serial`: 그린 명령의 차례.
	///
	/// # 돌려줌
	/// 넘겼으면 true. 창이 낡아 넘기지 못했으면 false. 장치를 잃었으면 그 오류.
	//==============================================================================
	pub(crate) fn present(&mut self, serial: u64) -> Result<bool, vk::Result> {
		let (Some(acquired), Some(swapchain)) = (self.acquired.take(), &self.swapchain) else {
			return Ok(false);
		};
		self.used_turn_list.push_back((serial, acquired.turn));
		let semaphore_list = [swapchain.rendered_semaphore_list[acquired.index]];
		let (swapchain_list, index_list) = ([swapchain.swapchain], [acquired.index as u32]);
		let information = vk::PresentInfoKHR::default().wait_semaphores(&semaphore_list).swapchains(&swapchain_list).image_indices(&index_list);
		// SAFETY: 버퍼는 넘기는 상태로 옮겼고, 큐는 이 스레드만 쓴다. 넘기지 못했다고 해도 신호는 쓴 것이 된다.
		match unsafe { self.loader.queue_present(self.gpu.queue, &information) } {
			Ok(is_suboptimal) => {
				self.suboptimal.note_answer(is_suboptimal || acquired.is_suboptimal);
				self.present_count += 1;
				Ok(true)
			}
			Err(error) => {
				self.sort_failure(error, false)
			}
		}
	}

	//==============================================================================
	/// 다음 프레임을 시작할 때까지 기다리기. (명령을 내고 넘긴 뒤에 부른다)
	/// - 넘긴 프레임이면 다음 버퍼가 빌 때까지 선다. 수직 동기를 껐으면 GPU 가 밀린 만큼만 서고, 화면을 기다리는 법밖에 없는 창이면 묻기만 한다.
	/// - 넘기지 않은 프레임은 화면이 걸음을 맞춰 주지 않으므로, 수직 동기를 켰거나 창이 보이지 않으면 앞 프레임에서 주사 한 번만큼 쉰다.
	///
	/// # 인자
	/// - `is_presented`: 이 프레임을 넘겼는지.
	//==============================================================================
	pub(crate) fn wait_for_next_frame(&mut self, is_presented: bool) -> Result<(), vk::Result> {
		if is_presented && !self.is_outdated {
			let is_waiting = self.use_vertical_sync || self.present_mode != vk::PresentModeKHR::FIFO;
			self.acquire(if is_waiting { TURN_WAIT_DURATION } else { Duration::ZERO })?;
		}
		let now = Instant::now();
		// 보이지 않는 창은 수직 동기를 껐어도 쉰다.
		if is_presented || !self.use_vertical_sync && self.is_shown() {
			self.last_frame_instant = now;
			return Ok(());
		}
		let next_instant = self.last_frame_instant + self.refresh_duration;
		std::thread::sleep(next_instant.saturating_duration_since(now));
		self.last_frame_instant = next_instant.max(now);
		Ok(())
	}

	//==============================================================================
	/// 넘긴 버퍼의 사본을 남기기. (시험용, 숨긴 창에도 넘긴다, 다음 프레임부터)
	//==============================================================================
	pub(crate) fn keep_presented(&mut self) {
		self.is_hidden_presented = true;
		self.is_presented_kept = true;
		self.is_outdated = true;
	}

	//==============================================================================
	/// 스왑체인의 값. (시험용, 버퍼의 크기와 지금까지 넘긴 수)
	//==============================================================================
	pub(crate) fn read_values(&self) -> Option<([u32; 2], u32)> {
		self.swapchain.as_ref().map(|swapchain| (swapchain.size, self.present_count))
	}
}

impl Drop for WindowOutput {
	//==============================================================================
	/// 버리기. (큐가 쉰 뒤에 부른다, 창은 엔진이 닫는다)
	//==============================================================================
	fn drop(&mut self) {
		self.release_buffers();
		let stale_fence_list: Vec<vk::Fence> = self.stale_turn_list.iter().map(|turn| turn.fence).collect();
		if !stale_fence_list.is_empty() {
			// SAFETY: 이 장치의 펜스다. 화면이 버퍼를 돌려주지 않아도 끝까지 기다리지 않는다.
			unsafe {
				let _ = self.gpu.device.wait_for_fences(&stale_fence_list, true, LOST_WAIT_NANOSECOND_COUNT);
			}
		}
		let turn_list: Vec<Turn> = self.stale_turn_list.drain(..).chain(self.free_turn_list.drain(..)).chain(self.used_turn_list.drain(..).map(|(_, turn)| turn)).collect();
		for turn in turn_list {
			self.destroy_turn(turn);
		}
		self.destroy_swapchain();
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	//==============================================================================
	/// 표면이 받는 것들.
	//==============================================================================
	fn create_capabilities(minimum: [u32; 2], maximum: [u32; 2], counts: [u32; 2]) -> vk::SurfaceCapabilitiesKHR {
		vk::SurfaceCapabilitiesKHR { min_image_extent: vk::Extent2D { width: minimum[0], height: minimum[1] }, max_image_extent: vk::Extent2D { width: maximum[0], height: maximum[1] }, min_image_count: counts[0], max_image_count: counts[1], ..Default::default() }
	}

	//==============================================================================
	/// 창이 크기를 정하면 그것을, 아니면 화면의 크기를 쓴다. 접은 창이면 짓지 않는다.
	//==============================================================================
	#[test]
	fn buffer_size_follows_the_window() {
		assert_eq!(read_buffer_size(&create_capabilities([300, 200], [300, 200], [2, 0]), [320, 240]), Some([300, 200]));
		assert_eq!(read_buffer_size(&create_capabilities([1, 1], [16384, 16384], [2, 0]), [320, 240]), Some([320, 240]));
		assert_eq!(read_buffer_size(&create_capabilities([0, 0], [0, 0], [2, 0]), [320, 240]), None);
	}

	//==============================================================================
	/// 돌린 화면에서도 돌리지 않은 것으로 낸다. 창이 받지 않을 때만 창의 방향을 따른다.
	//==============================================================================
	#[test]
	fn pre_transform_prefers_identity() {
		use vk::SurfaceTransformFlagsKHR as Transform;
		let select = |supported_transforms: Transform, current_transform: Transform| select_pre_transform(&vk::SurfaceCapabilitiesKHR { supported_transforms, current_transform, ..Default::default() });
		assert!(select(Transform::IDENTITY, Transform::IDENTITY) == Transform::IDENTITY);
		assert!(select(Transform::IDENTITY | Transform::ROTATE_90, Transform::ROTATE_90) == Transform::IDENTITY);
		assert!(select(Transform::ROTATE_90, Transform::ROTATE_90) == Transform::ROTATE_90);
	}

	//==============================================================================
	/// 맞지 않는다는 답에는 한 번만 다시 짓고, 한동안 맞은 뒤에 다시 오면 또 한 번 짓는다.
	//==============================================================================
	#[test]
	fn suboptimal_answers_rebuild_once() {
		let mut memory = SuboptimalMemory::default();
		// 프레임마다의 답을 넣어 다시 지은 수를 센다.
		let mut run = |answer_list: &mut dyn Iterator<Item = bool>| {
			let mut rebuild_count = 0;
			for is_suboptimal in answer_list {
				memory.note_answer(is_suboptimal);
				if memory.needs_rebuild() {
					memory.note_rebuild();
					rebuild_count += 1;
				}
			}
			rebuild_count
		};
		assert_eq!(run(&mut std::iter::repeat_n(false, 100)), 0);
		assert_eq!(run(&mut std::iter::repeat_n(true, 1000)), 1);
		// 다시 지을 때마다 몇 프레임만 맞다고 하는 창에서도 되풀이하지 않는다.
		assert_eq!(run(&mut (0..1000).map(|index| index % 5 == 4)), 0);
		assert_eq!(run(&mut std::iter::repeat_n(false, FITTING_FRAME_COUNT as usize)), 0);
		assert_eq!(run(&mut (0..1000).map(|index| index % 5 == 4)), 1);
	}

	//==============================================================================
	/// 버퍼는 셋이고, 창이 받는 범위를 넘지 않는다.
	//==============================================================================
	#[test]
	fn buffer_count_stays_in_range() {
		assert_eq!([[2, 0], [1, 2], [4, 0], [2, 8]].map(|counts| read_buffer_count(&create_capabilities([1, 1], [1, 1], counts))), [3, 2, 4, 3]);
	}

	//==============================================================================
	/// sRGB 로 바꾸는 형식은 고르지 않는다.
	//==============================================================================
	#[test]
	fn format_keeps_the_bytes() {
		let create = |format: vk::Format| vk::SurfaceFormatKHR { format, color_space: vk::ColorSpaceKHR::SRGB_NONLINEAR };
		assert!(select_format(&[create(vk::Format::B8G8R8A8_SRGB), create(vk::Format::B8G8R8A8_UNORM)]) == Some(vk::Format::B8G8R8A8_UNORM));
		assert!(select_format(&[create(vk::Format::B8G8R8A8_UNORM), create(vk::Format::R8G8B8A8_UNORM)]) == Some(vk::Format::R8G8B8A8_UNORM));
		assert!(select_format(&[create(vk::Format::R8G8B8A8_SRGB)]) == None);
	}

	//==============================================================================
	/// 수직 동기를 켜면 FIFO 이고, 걸음을 엔진이 맞추는 창에서는 서지 않는 것이다.
	//==============================================================================
	#[test]
	fn present_mode_follows_vertical_sync() {
		use vk::PresentModeKHR as Mode;
		let mode_list = [Mode::FIFO, Mode::MAILBOX, Mode::IMMEDIATE];
		assert!(select_present_mode(&mode_list, true, false) == Mode::FIFO);
		assert!(select_present_mode(&mode_list, true, true) == Mode::MAILBOX);
		assert!(select_present_mode(&mode_list, false, false) == Mode::IMMEDIATE);
		assert!(select_present_mode(&mode_list[..2], false, false) == Mode::MAILBOX);
		assert!(select_present_mode(&mode_list[..1], false, true) == Mode::FIFO);
	}
}
