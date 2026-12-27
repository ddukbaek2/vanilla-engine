//==============================================================================
//! 렌더 패스와 프레임버퍼. (짓기와 기억)
//! - Vulkan 1.1 의 렌더 패스를 쓴다. 판의 꼴과 여는 법(남기기, 비우기, 버리기)과 깊이가 읽기 전용인지마다 하나이고, 장치가 사는 동안 남는다.
//! - 모든 렌더 패스의 의존과 부분 패스의 꼴이 같다. 그래서 판의 꼴이 같으면 파이프라인과 프레임버퍼가 여는 법과 상관없이 호환된다.
//! - 닫을 때는 늘 남긴다. 패스 가운데에 옮기기가 끼면 끊었다가 남기기로 다시 열기 때문이다.
//! - 레이아웃은 렌더 패스가 바꾸지 않는다. 붙은 것의 레이아웃으로 열고 그대로 닫는다. 옮기는 것은 commands.rs 의 장벽이 한다.
//! - 프레임버퍼는 붙은 보기의 번호들마다 하나다. 보기를 놓으면 다시 쓸 일이 없으므로 무덤에 넣는다.
//==============================================================================
use crate::format::{read_sample_flags, FormatTable};
use crate::gpu::{explain, Gpu};
use crate::memory::{Graveyard, Retired};
use crate::texture::ImageView;
use ash::vk;
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::sync::{Arc, Mutex};
use vanilla::graphicsdevice::{TargetSignature, MAXIMUM_COLOR_ATTACHMENT_COUNT};
use vanilla_backendshared::{lock, QuickTable};

/// 프레임버퍼의 기억을 살피는 간격. (새로 지은 수)
const SWEEP_INTERVAL: usize = 32;

/// 붙은 것 하나를 여는 법.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum LoadKind {
	/// 앞의 내용을 남긴다.
	#[default]
	Load,
	/// 정한 값으로 비운다.
	Clear,
	/// 앞의 내용을 버린다.
	Discard,
}

impl LoadKind {
	//==============================================================================
	/// Vulkan 의 값.
	//==============================================================================
	fn read_operation(self) -> vk::AttachmentLoadOp {
		match self {
			LoadKind::Load => vk::AttachmentLoadOp::LOAD,
			LoadKind::Clear => vk::AttachmentLoadOp::CLEAR,
			LoadKind::Discard => vk::AttachmentLoadOp::DONT_CARE,
		}
	}
}

/// 렌더 패스 하나의 꼴.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct RenderPassPlan {
	pub(crate) target: TargetSignature,
	pub(crate) colors: [LoadKind; MAXIMUM_COLOR_ATTACHMENT_COUNT],
	pub(crate) depth: LoadKind,
	pub(crate) stencil: LoadKind,
	/// 깊이 판을 셰이더도 함께 읽는지. (깊이와 스텐실을 쓰지 않는다)
	pub(crate) is_depth_read_only: bool,
	/// 창의 버퍼에 그리는 것이면 그 형식. (첫 색 판의 형식을 이것으로 바꾼다, 엔진의 형식에는 파랑이 먼저인 것이 없다)
	pub(crate) window_format: Option<vk::Format>,
}

impl RenderPassPlan {
	//==============================================================================
	/// 모두 남기며 여는 꼴.
	//==============================================================================
	pub(crate) fn new(target: TargetSignature) -> RenderPassPlan {
		RenderPassPlan { target, colors: [LoadKind::Load; MAXIMUM_COLOR_ATTACHMENT_COUNT], depth: LoadKind::Load, stencil: LoadKind::Load, is_depth_read_only: false, window_format: None }
	}
}

//==============================================================================
/// 걸 색 판의 수. (붙은 것이 있는 마지막 자리까지)
//==============================================================================
pub(crate) fn count_color_attachments(target: &TargetSignature) -> usize {
	target.colors.iter().rposition(Option::is_some).map_or(0, |index| index + 1)
}

/// 렌더 패스들. (여러 스레드가 나눠 쓴다, 파이프라인을 짓는 데도 든다)
pub(crate) struct RenderPassTable {
	gpu: Arc<Gpu>,
	pass_table: Mutex<HashMap<RenderPassPlan, vk::RenderPass>>,
}

impl RenderPassTable {
	//==============================================================================
	/// 빈 표.
	//==============================================================================
	pub(crate) fn new(gpu: Arc<Gpu>) -> RenderPassTable {
		RenderPassTable { gpu, pass_table: Mutex::default() }
	}

	//==============================================================================
	/// 꼴에 맞는 렌더 패스. (없으면 짓는다)
	//==============================================================================
	pub(crate) fn find(&self, plan: &RenderPassPlan) -> Result<vk::RenderPass, String> {
		let mut pass_table = lock(&self.pass_table);
		if let Some(render_pass) = pass_table.get(plan) {
			return Ok(*render_pass);
		}
		let render_pass = create_render_pass(&self.gpu.device, &self.gpu.formats, plan)?;
		pass_table.insert(*plan, render_pass);
		Ok(render_pass)
	}
}

impl Drop for RenderPassTable {
	//==============================================================================
	/// 버리기. (GPU 가 쉬고 있을 때)
	//==============================================================================
	fn drop(&mut self) {
		for render_pass in lock(&self.pass_table).values() {
			// SAFETY: 이 장치의 것을 한 번 버린다.
			unsafe {
				self.gpu.device.destroy_render_pass(*render_pass, None);
			}
		}
	}
}

//==============================================================================
/// 렌더 패스 짓기.
//==============================================================================
fn create_render_pass(device: &ash::Device, formats: &FormatTable, plan: &RenderPassPlan) -> Result<vk::RenderPass, String> {
	let samples = read_sample_flags(u32::from(plan.target.sample_count));
	let find_format = |format| formats.find(format).ok_or_else(|| format!("Vulkan 장치: 판의 형식 {:?} 이 없습니다.", format));
	let unused_reference = vk::AttachmentReference { attachment: vk::ATTACHMENT_UNUSED, layout: vk::ImageLayout::UNDEFINED };
	let mut attachment_list: Vec<vk::AttachmentDescription> = Vec::new();
	let mut color_reference_list = vec![unused_reference; count_color_attachments(&plan.target)];
	for (index, format) in plan.target.colors.iter().enumerate() {
		let Some(format) = format else {
			continue;
		};
		let layout = vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL;
		color_reference_list[index] = vk::AttachmentReference { attachment: attachment_list.len() as u32, layout };
		attachment_list.push(vk::AttachmentDescription {
			flags: vk::AttachmentDescriptionFlags::empty(),
			format: plan.window_format.map_or_else(|| find_format(*format), Ok)?,
			samples,
			load_op: plan.colors[index].read_operation(),
			store_op: vk::AttachmentStoreOp::STORE,
			stencil_load_op: vk::AttachmentLoadOp::DONT_CARE,
			stencil_store_op: vk::AttachmentStoreOp::DONT_CARE,
			initial_layout: layout,
			final_layout: layout,
		});
	}
	let mut depth_reference = unused_reference;
	if let Some(format) = plan.target.depth_stencil {
		let layout = if plan.is_depth_read_only { vk::ImageLayout::DEPTH_STENCIL_READ_ONLY_OPTIMAL } else { vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL };
		depth_reference = vk::AttachmentReference { attachment: attachment_list.len() as u32, layout };
		attachment_list.push(vk::AttachmentDescription {
			flags: vk::AttachmentDescriptionFlags::empty(),
			format: find_format(format)?,
			samples,
			load_op: plan.depth.read_operation(),
			store_op: vk::AttachmentStoreOp::STORE,
			stencil_load_op: if format.has_stencil() { plan.stencil.read_operation() } else { vk::AttachmentLoadOp::DONT_CARE },
			stencil_store_op: if format.has_stencil() { vk::AttachmentStoreOp::STORE } else { vk::AttachmentStoreOp::DONT_CARE },
			initial_layout: layout,
			final_layout: layout,
		});
	}
	let mut subpass = vk::SubpassDescription::default().pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS).color_attachments(&color_reference_list);
	if plan.target.depth_stencil.is_some() {
		subpass = subpass.depth_stencil_attachment(&depth_reference);
	}
	// 같은 판에 이어 그리는 앞 렌더 패스와의 차례. (레이아웃이 바뀌지 않아 장벽이 없다)
	let stages = vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT | vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS;
	let write_access = vk::AccessFlags::COLOR_ATTACHMENT_WRITE | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE;
	let dependency_list = [vk::SubpassDependency {
		src_subpass: vk::SUBPASS_EXTERNAL,
		dst_subpass: 0,
		src_stage_mask: stages,
		dst_stage_mask: stages,
		src_access_mask: write_access,
		dst_access_mask: write_access | vk::AccessFlags::COLOR_ATTACHMENT_READ | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_READ,
		dependency_flags: vk::DependencyFlags::empty(),
	}];
	let subpass_list = [subpass];
	let information = vk::RenderPassCreateInfo::default().attachments(&attachment_list).subpasses(&subpass_list).dependencies(&dependency_list);
	// SAFETY: 서술자가 가리키는 목록은 부르는 동안 살아 있다.
	explain("렌더 패스 짓기", unsafe { device.create_render_pass(&information, None) })
}

/// 프레임버퍼의 열쇠.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct FramebufferKey {
	target: TargetSignature,
	size: [u32; 2],
	/// 붙은 보기의 번호. (색 여덟과 깊이, 없으면 0)
	view_numbers: [u32; MAXIMUM_COLOR_ATTACHMENT_COUNT + 1],
}

/// 프레임버퍼 하나.
struct FramebufferRecord {
	framebuffer: vk::Framebuffer,
	view_list: Vec<Weak<ImageView>>,
	last_use_serial: Cell<u64>,
}

/// 프레임버퍼들.
pub(crate) struct FramebufferTable {
	gpu: Arc<Gpu>,
	graveyard: Rc<Graveyard>,
	framebuffer_table: QuickTable<FramebufferKey, FramebufferRecord>,
	/// 살핀 뒤로 새로 지은 수.
	created_count: usize,
}

impl FramebufferTable {
	//==============================================================================
	/// 빈 표.
	//==============================================================================
	pub(crate) fn new(gpu: Arc<Gpu>, graveyard: Rc<Graveyard>) -> FramebufferTable {
		FramebufferTable { gpu, graveyard, framebuffer_table: QuickTable::default(), created_count: 0 }
	}

	//==============================================================================
	/// 붙은 보기에 맞는 프레임버퍼. (없으면 짓는다)
	///
	/// # 인자
	/// - `render_pass`: 판의 꼴이 같은 렌더 패스.
	/// - `target`: 판의 꼴.
	/// - `size`: 판의 크기.
	/// - `color_list`: 색 판의 보기. (자리마다)
	/// - `depth_stencil`: 깊이 판의 보기.
	/// - `serial`: 지금 모으는 묶음의 차례.
	//==============================================================================
	pub(crate) fn find(&mut self, render_pass: vk::RenderPass, target: &TargetSignature, size: [u32; 2], color_list: &[Option<&Rc<ImageView>>], depth_stencil: Option<&Rc<ImageView>>, serial: u64) -> Result<vk::Framebuffer, String> {
		let mut view_numbers = [0; MAXIMUM_COLOR_ATTACHMENT_COUNT + 1];
		for (number, view) in view_numbers.iter_mut().zip(color_list) {
			*number = view.map_or(0, |view| view.number);
		}
		view_numbers[MAXIMUM_COLOR_ATTACHMENT_COUNT] = depth_stencil.map_or(0, |view| view.number);
		let key = FramebufferKey { target: *target, size, view_numbers };
		if let Some(record) = self.framebuffer_table.get(&key) {
			record.last_use_serial.set(serial);
			return Ok(record.framebuffer);
		}
		let view_list: Vec<&Rc<ImageView>> = color_list.iter().copied().flatten().chain(depth_stencil).collect();
		let handle_list: Vec<vk::ImageView> = view_list.iter().map(|view| view.view).collect();
		let information = vk::FramebufferCreateInfo::default().render_pass(render_pass).attachments(&handle_list).width(size[0]).height(size[1]).layers(1);
		// SAFETY: 보기는 모두 살아 있고 렌더 패스의 꼴과 같다.
		let framebuffer = explain("프레임버퍼 짓기", unsafe { self.gpu.device.create_framebuffer(&information, None) })?;
		self.framebuffer_table.insert(key, FramebufferRecord { framebuffer, view_list: view_list.into_iter().map(Rc::downgrade).collect(), last_use_serial: Cell::new(serial) });
		self.created_count += 1;
		if self.created_count >= SWEEP_INTERVAL {
			self.sweep();
		}
		Ok(framebuffer)
	}

	//==============================================================================
	/// 보기가 놓인 것 버리기.
	//==============================================================================
	pub(crate) fn sweep(&mut self) {
		self.created_count = 0;
		let graveyard = &self.graveyard;
		self.framebuffer_table.retain(|_, record| {
			let is_alive = record.view_list.iter().all(|view| view.strong_count() > 0);
			if !is_alive {
				graveyard.bury(record.last_use_serial.get(), Retired::Framebuffer(record.framebuffer));
			}
			is_alive
		});
	}
}

impl Drop for FramebufferTable {
	//==============================================================================
	/// 버리기. (무덤이 놓는다)
	//==============================================================================
	fn drop(&mut self) {
		for record in self.framebuffer_table.values() {
			self.graveyard.bury(record.last_use_serial.get(), Retired::Framebuffer(record.framebuffer));
		}
	}
}
