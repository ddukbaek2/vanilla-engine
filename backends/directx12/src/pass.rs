//==============================================================================
//! 패스와 그리기.
//! - 패스를 열 때는 적기만 하고, 처음 그리거나 네모를 비울 때 판을 옮겨 걸고 비운다. 아무것도 그리지 않은 패스는 비울 것이 있을 때만 닫으면서 건다.
//! - 명령 목록의 상태는 패스를 넘어 남는다. 그래서 패스마다 걸린 것의 기억(BoundState)을 비우고, 쓰는 것을 모두 다시 건다. 패스 가운데에 명령을 내면(GPU 를 기다리는 되읽기) 새 목록에 판을 다시 걸고 이어 그린다. 다시 비우지는 않는다.
//! - 엔진이 고른 것(고른 값)과 목록에 걸린 것을 따로 들고, 그리기 앞에 바뀐 갈래만 맞춰 건다. 버퍼의 자리가 바뀌거나 샘플러를 고치면 그 갈래를 바뀌었다고 적는다.
//! - 읽는 텍스처의 상태는 텍스처를 거는 때에 옮긴다. 패스가 그리는 깊이 판을 읽으면(그 패스는 깊이를 쓰지 않는다) 깊이 판을 읽기만 하는 보기로 바꿔 건다.
//==============================================================================
use crate::builder::DirectX12Shaders;
use crate::commandlist::CommandList;
use crate::descriptors::{TableKey, TABLE_LENGTH};
use crate::device::DeviceState;
use crate::memory::BufferSlice;
use crate::pipeline::{count_color_attachments, SelectedPipeline};
use crate::quads::{Quad, QuadKind};
use crate::texture::TargetAttachment;
use std::rc::Rc;
use std::time::Instant;
use vanilla::graphicsdevice::shaderpack::{write_point_constants, FRAGMENT_STAGE, VERTEX_STAGE};
use vanilla::graphicsdevice::*;
use vanilla_backendshared::{is_alpha_ignored, log_build, VertexLayout, CONSTANT_ATTRIBUTE_COUNT};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_FORMAT_R16_UINT, DXGI_FORMAT_R32_UINT};

/// 파이프라인이 바뀌었다. (프로그램이 달라 묶는 자리도 모두 다시 본다)
pub(crate) const CHANGED_PIPELINE: u32 = 1;
/// 정점 묶음이나 그 버퍼의 자리가 바뀌었다.
pub(crate) const CHANGED_VERTEX_INPUT: u32 = 2;
/// 유닛의 텍스처나 샘플러가 바뀌었다.
pub(crate) const CHANGED_TEXTURE: u32 = 4;
/// 유니폼 블록의 버퍼나 그 자리가 바뀌었다.
pub(crate) const CHANGED_BLOCK: u32 = 8;
/// 뷰포트, 가위, 스텐실 기준값, 섞기 색이 바뀌었다.
const CHANGED_DYNAMIC_STATE: u32 = 16;
/// 고정 정점 속성이 바뀌었다.
const CHANGED_CONSTANT_ATTRIBUTE: u32 = 32;

/// 셰이더가 텍스처를 읽는 상태.
pub(crate) const SAMPLED_STATE: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATES(D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE.0 | D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE.0);
/// 깊이를 견주기만 하면서 셰이더도 읽는 상태.
const DEPTH_READ_STATE: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATES(D3D12_RESOURCE_STATE_DEPTH_READ.0 | SAMPLED_STATE.0);
/// 뿌리 서명의 인자 수의 끝. (서명은 64 낱말까지다)
const ROOT_PARAMETER_COUNT: usize = 64;

/// 유닛에 고른 텍스처와 따로 고른 샘플러.
type TextureChoice = (Option<TextureHandle>, Option<SamplerHandle>);
/// 유니폼 블록에 고른 버퍼와 구간.
type UniformBufferChoice = (BufferHandle, Option<(usize, usize)>);

/// 명령 목록에 걸린 것.
struct BoundState {
	pipeline: Option<Rc<SelectedPipeline>>,
	topology: D3D_PRIMITIVE_TOPOLOGY,
	/// 인자마다의 주소나 표. (0 은 걸지 않은 것)
	parameter_table: [u64; ROOT_PARAMETER_COUNT],
	vertex_view_list: Vec<D3D12_VERTEX_BUFFER_VIEW>,
	index_view: (u64, u32, DXGI_FORMAT),
	viewport: Option<[i32; 4]>,
	scissor: Option<[u32; 4]>,
	stencil_reference: Option<u8>,
	blend_color: Option<[f32; 4]>,
	/// 건 서술자 더미의 번호.
	heap_generation: u64,
}

impl BoundState {
	//==============================================================================
	/// 아무것도 걸리지 않은 것으로 치는 기억.
	//==============================================================================
	fn new() -> BoundState {
		BoundState { pipeline: None, topology: D3D_PRIMITIVE_TOPOLOGY(0), parameter_table: [0; ROOT_PARAMETER_COUNT], vertex_view_list: Vec::new(), index_view: (0, 0, DXGI_FORMAT(0)), viewport: None, scissor: None, stencil_reference: None, blend_color: None, heap_generation: 0 }
	}

	//==============================================================================
	/// 유니폼 블록의 주소 걸기. (같으면 하는 일이 없다)
	//==============================================================================
	#[inline]
	fn set_block(&mut self, list: &CommandList, parameter: u32, address: u64) {
		let bound = &mut self.parameter_table[parameter as usize];
		if *bound != address {
			*bound = address;
			// SAFETY: 인자는 건 뿌리 서명의 것이고, 주소의 버퍼는 이 차례가 끝날 때까지 산다.
			unsafe {
				list.set_constant_buffer(parameter, address);
			}
		}
	}

	//==============================================================================
	/// 서술자의 표 걸기. (같으면 하는 일이 없다)
	//==============================================================================
	#[inline]
	fn set_table(&mut self, list: &CommandList, parameter: u32, table: D3D12_GPU_DESCRIPTOR_HANDLE) {
		let bound = &mut self.parameter_table[parameter as usize];
		if *bound != table.ptr {
			*bound = table.ptr;
			// SAFETY: 표는 지금 건 더미 안이다.
			unsafe {
				list.set_table(parameter, table);
			}
		}
	}
}

/// 판에 붙은 것 하나와 여닫을 때 하는 일.
#[derive(Clone)]
struct PassAttachment {
	attachment: TargetAttachment,
	load_action: LoadAction,
	store_action: StoreAction,
}

/// 연 패스.
pub(crate) struct PassState {
	is_open: bool,
	label: String,
	target: Option<RenderTargetHandle>,
	color_list: [Option<PassAttachment>; MAXIMUM_COLOR_ATTACHMENT_COUNT],
	clear_color_list: [[f32; 4]; MAXIMUM_COLOR_ATTACHMENT_COUNT],
	depth: Option<PassAttachment>,
	/// 스텐실을 여닫을 때 하는 일. (깊이와 한 판에 있다)
	stencil_actions: (LoadAction, StoreAction),
	clear_depth: f32,
	clear_stencil: u8,
	pub(crate) signature: TargetSignature,
	pub(crate) size: [u32; 2],
	/// 비우기를 한 적이 있는지. (다시 걸면 이어 그린다)
	is_started: bool,
	/// 판을 건 명령 목록의 번호. (0 은 걸지 않은 것)
	list_generation: u64,
	/// 깊이 판을 읽기만 하는 보기로 거는지.
	is_depth_read_only: bool,
	bound: BoundState,
	/// 다음 그리기 앞에 맞춰 볼 갈래. (CHANGED_*)
	pub(crate) changed_mask: u32,
	pipeline: Option<Rc<SelectedPipeline>>,
	vertex_input: Option<VertexInputHandle>,
	texture_choice_list: Vec<TextureChoice>,
	uniform_buffer_list: Vec<Option<UniformBufferChoice>>,
	constant_attribute_list: [[f32; 4]; CONSTANT_ATTRIBUTE_COUNT],
	/// 고정 정점 속성을 올린 자리와 그 차례와 올린 값.
	constant_attribute_slice: Option<(BufferSlice, u64, [[f32; 4]; CONSTANT_ATTRIBUTE_COUNT])>,
	/// 정점 버퍼의 보기를 모으는 자리. (그리기마다 메모리를 새로 받지 않게 돌려 쓴다)
	view_scratch: Vec<D3D12_VERTEX_BUFFER_VIEW>,
	viewport: Option<[i32; 4]>,
	scissor: Option<[i32; 4]>,
	stencil_reference: u8,
	blend_color: [f32; 4],
}

impl PassState {
	//==============================================================================
	/// 열린 패스가 없는 처음.
	//==============================================================================
	pub(crate) fn new() -> PassState {
		PassState {
			is_open: false,
			label: String::new(),
			target: None,
			color_list: [const { None }; MAXIMUM_COLOR_ATTACHMENT_COUNT],
			clear_color_list: [[0.0; 4]; MAXIMUM_COLOR_ATTACHMENT_COUNT],
			depth: None,
			stencil_actions: (LoadAction::Load, StoreAction::Store),
			clear_depth: 1.0,
			clear_stencil: 0,
			signature: TargetSignature::EMPTY,
			size: [0, 0],
			is_started: false,
			list_generation: 0,
			is_depth_read_only: false,
			bound: BoundState::new(),
			changed_mask: 0,
			pipeline: None,
			vertex_input: None,
			texture_choice_list: Vec::new(),
			uniform_buffer_list: Vec::new(),
			constant_attribute_list: [[0.0, 0.0, 0.0, 1.0]; CONSTANT_ATTRIBUTE_COUNT],
			constant_attribute_slice: None,
			view_scratch: Vec::new(),
			viewport: None,
			scissor: None,
			stencil_reference: 0,
			blend_color: [0.0; 4],
		}
	}

	//==============================================================================
	/// 패스가 열려 있는지.
	//==============================================================================
	pub(crate) fn is_open(&self) -> bool {
		self.is_open
	}

	//==============================================================================
	/// 걸린 판을 잊기. (다음 그리기가 다시 건다, 패스 가운데에 다른 판에 그린 뒤에)
	//==============================================================================
	pub(crate) fn forget_targets(&mut self) {
		self.list_generation = 0;
	}

	//==============================================================================
	/// 패스가 열려 있어야 하는 함수. (아니면 멈춘다)
	//==============================================================================
	#[inline]
	fn expect_open(&self, function_name: &str) {
		assert!(self.is_open, "GraphicsDevice::{}: 연 패스가 없습니다. begin_pass 뒤에 부릅니다.", function_name);
	}
}

//==============================================================================
/// 네모를 판 안으로 자르기. (왼쪽, 아래, 가로, 세로)
///
/// # 돌려줌
/// 자른 네모. 남는 것이 없으면 None.
//==============================================================================
pub(crate) fn clip_rect(rect: [i32; 4], size: [u32; 2]) -> Option<[u32; 4]> {
	let [left, bottom, width, height] = rect.map(i64::from);
	let (right, top) = ((left + width).min(i64::from(size[0])), (bottom + height).min(i64::from(size[1])));
	let (left, bottom) = (left.max(0), bottom.max(0));
	(right > left && top > bottom).then(|| [left as u32, bottom as u32, (right - left) as u32, (top - bottom) as u32])
}

//==============================================================================
/// 프레임에서 처음 여는 화면의 패스는 이어 그리라는 것(Load)도 비우며 열기. (색은 0, 깊이는 1, 스텐실은 0)
/// - 화면의 내용은 앞 프레임의 것이 남지 않는다. (GraphicsDevice::begin_frame) 비우지 않는 게임이 백엔드마다 다르게 보이지 않게 backends/metal 과 같게 한다.
//==============================================================================
fn clear_first_screen_pass<'a>(descriptor: &PassDescriptor<'a>) -> PassDescriptor<'a> {
	let mut descriptor = *descriptor;
	if descriptor.color_actions[0].0 == LoadAction::Load {
		descriptor.color_actions[0].0 = LoadAction::Clear;
		descriptor.clear_colors[0] = [0.0; 4];
	}
	if descriptor.depth_actions.0 == LoadAction::Load {
		descriptor.depth_actions.0 = LoadAction::Clear;
		descriptor.clear_depth = 1.0;
	}
	if descriptor.stencil_actions.0 == LoadAction::Load {
		descriptor.stencil_actions.0 = LoadAction::Clear;
		descriptor.clear_stencil = 0;
	}
	descriptor
}

//==============================================================================
/// 왼쪽, 아래, 가로, 세로를 Direct3D 의 네모로.
//==============================================================================
const fn to_rect(rect: [u32; 4]) -> RECT {
	RECT { left: rect[0] as i32, top: rect[1] as i32, right: (rect[0] + rect[2]) as i32, bottom: (rect[1] + rect[3]) as i32 }
}

//==============================================================================
/// 한 장의 내용 버리기. (판에 쓰는 상태에서, 3D 는 한 깊이만 버리지 못해 하지 않는다)
//==============================================================================
fn discard_attachment(list: &CommandList, attachment: &TargetAttachment) {
	if attachment.is_volume {
		return;
	}
	for subresource in attachment.resource.list_subresources(attachment.select()) {
		let region = D3D12_DISCARD_REGION { NumRects: 0, pRects: std::ptr::null(), FirstSubresource: subresource, NumSubresources: 1 };
		// SAFETY: 이 자원의 하위 자원이고 서술자는 부르는 동안 산다.
		unsafe {
			list.open().DiscardResource(attachment.resource.get_resource(), Some(&region));
		}
	}
}

impl DeviceState {
	//==============================================================================
	/// 패스 열기. (고른 것을 비우고, 판은 처음 그릴 때 건다)
	//==============================================================================
	pub(crate) fn open_pass(&mut self, descriptor: &PassDescriptor) {
		assert!(!self.pass.is_open, "GraphicsDevice::begin_pass: '{}' 앞의 패스가 열려 있습니다. end_pass 로 닫고 부릅니다.", descriptor.label);
		let target = self.find_target(descriptor.target).unwrap_or_else(|| panic!("GraphicsDevice::begin_pass: '{}' 의 판 {:?} 을 모릅니다. 지웠거나 화면이 없는 프레임입니다.", descriptor.label, descriptor.target));
		let cleared_descriptor;
		let descriptor = if descriptor.target.is_none() && !self.is_screen_used {
			cleared_descriptor = clear_first_screen_pass(descriptor);
			&cleared_descriptor
		}
		else {
			descriptor
		};
		if descriptor.target.is_none() {
			self.is_screen_used = true;
			self.is_screen_resolved = false;
		}
		let pass = &mut self.pass;
		for (index, slot) in pass.color_list.iter_mut().enumerate() {
			*slot = target.color_list.get(index).cloned().flatten().map(|attachment| PassAttachment { attachment, load_action: descriptor.color_actions[index].0, store_action: descriptor.color_actions[index].1 });
		}
		pass.depth = target.depth_stencil.clone().map(|attachment| PassAttachment { attachment, load_action: descriptor.depth_actions.0, store_action: descriptor.depth_actions.1 });
		pass.is_open = true;
		pass.label.clear();
		pass.label.push_str(descriptor.label);
		pass.target = descriptor.target;
		pass.clear_color_list = descriptor.clear_colors;
		pass.stencil_actions = descriptor.stencil_actions;
		pass.clear_depth = descriptor.clear_depth;
		pass.clear_stencil = descriptor.clear_stencil;
		pass.signature = target.signature;
		pass.size = target.size;
		pass.is_started = false;
		pass.list_generation = 0;
		pass.is_depth_read_only = false;
		pass.changed_mask = 0;
		pass.pipeline = None;
		pass.vertex_input = None;
		pass.texture_choice_list.clear();
		pass.uniform_buffer_list.clear();
		pass.constant_attribute_list = [[0.0, 0.0, 0.0, 1.0]; CONSTANT_ATTRIBUTE_COUNT];
		pass.constant_attribute_slice = None;
		pass.viewport = None;
		pass.scissor = None;
		pass.stencil_reference = 0;
		pass.blend_color = [0.0; 4];
	}

	//==============================================================================
	/// 판을 걸고, 처음이면 비우고, 명령 목록 주기. (이미 걸려 있으면 목록만)
	//==============================================================================
	fn open_targets(&mut self) -> Rc<CommandList> {
		let list = self.commands.open_main();
		if self.pass.list_generation == self.commands.main_generation {
			return list;
		}
		self.pass.list_generation = self.commands.main_generation;
		let color_count = count_color_attachments(&self.pass.signature) as usize;
		let mut view_list = [self.empty_target_view.handle; MAXIMUM_COLOR_ATTACHMENT_COUNT];
		for (index, pass_attachment) in self.pass.color_list.iter().enumerate() {
			if let Some(PassAttachment { attachment, .. }) = pass_attachment {
				self.commands.transition(&attachment.resource, attachment.select(), D3D12_RESOURCE_STATE_RENDER_TARGET, false);
				view_list[index] = attachment.view.as_ref().unwrap_or_else(|| panic!("GraphicsDevice::begin_pass: '{}' 의 {} 번 색 판 {:?} 은 판에 붙이는 쓰임(is_render_target) 없이 지은 텍스처입니다.", self.pass.label, index, attachment.format)).handle;
			}
		}
		let mut depth_view = None;
		if let Some(PassAttachment { attachment, .. }) = &self.pass.depth {
			let (state, view) = if self.pass.is_depth_read_only { (DEPTH_READ_STATE, &attachment.read_only_view) } else { (D3D12_RESOURCE_STATE_DEPTH_WRITE, &attachment.view) };
			self.commands.transition(&attachment.resource, attachment.select(), state, false);
			depth_view = view.as_ref().map(|view| view.handle);
		}
		self.commands.flush_barriers();
		// SAFETY: 보기는 이 순간에 읽히고, 붙은 자원은 이 차례가 끝날 때까지 산다.
		unsafe {
			list.open().OMSetRenderTargets(color_count as u32, (color_count > 0).then_some(view_list.as_ptr()), false, depth_view.as_ref().map(|view| view as *const _));
		}
		if !self.pass.is_started {
			self.pass.is_started = true;
			self.load_attachments(&list);
		}
		self.pass.bound = BoundState::new();
		self.pass.changed_mask = u32::MAX;
		list
	}

	//==============================================================================
	/// 열 때 하는 일. (비우기와 버리기)
	//==============================================================================
	fn load_attachments(&self, list: &CommandList) {
		for (index, pass_attachment) in self.pass.color_list.iter().enumerate() {
			let Some(PassAttachment { attachment, load_action, .. }) = pass_attachment else {
				continue;
			};
			match load_action {
				LoadAction::Load => {
				}
				LoadAction::Clear => {
					let color = read_clear_color(attachment.format, self.pass.clear_color_list[index]);
					if let Some(view) = &attachment.view {
						// SAFETY: 판에 쓰는 상태로 옮겼다.
						unsafe {
							list.open().ClearRenderTargetView(view.handle, &color, None);
						}
					}
				}
				LoadAction::Discard => {
					discard_attachment(list, attachment);
				}
			}
		}
		let Some(PassAttachment { attachment, load_action, .. }) = &self.pass.depth else {
			return;
		};
		let stencil_action = if attachment.format.has_stencil() { self.pass.stencil_actions.0 } else { *load_action };
		let mut flags = D3D12_CLEAR_FLAGS(0);
		if *load_action == LoadAction::Clear {
			flags |= D3D12_CLEAR_FLAG_DEPTH;
		}
		if attachment.format.has_stencil() && stencil_action == LoadAction::Clear {
			flags |= D3D12_CLEAR_FLAG_STENCIL;
		}
		if let (true, Some(view)) = (flags.0 != 0, &attachment.view) {
			// SAFETY: 깊이를 쓰는 상태로 옮겼다.
			unsafe {
				list.open().ClearDepthStencilView(view.handle, flags, self.pass.clear_depth.clamp(0.0, 1.0), self.pass.clear_stencil, None);
			}
		}
		if *load_action == LoadAction::Discard && stencil_action == LoadAction::Discard {
			discard_attachment(list, attachment);
		}
	}

	//==============================================================================
	/// 아직 하지 않은 비우기가 있는지.
	//==============================================================================
	fn has_pending_clear(&self) -> bool {
		let pass = &self.pass;
		!pass.is_started && (pass.color_list.iter().flatten().any(|pass_attachment| pass_attachment.load_action == LoadAction::Clear) || pass.depth.as_ref().is_some_and(|pass_attachment| pass_attachment.load_action == LoadAction::Clear || pass_attachment.attachment.format.has_stencil() && pass.stencil_actions.0 == LoadAction::Clear))
	}

	//==============================================================================
	/// 패스 닫기.
	//==============================================================================
	pub(crate) fn close_pass(&mut self) {
		self.pass.expect_open("end_pass");
		self.finish_pass(None);
	}

	//==============================================================================
	/// 패스를 닫고 버리라고 한 것 버리기.
	///
	/// # 인자
	/// - `resolve`: 닫으면서 풀 것. (버리는 것은 푼 뒤로 미룬다)
	///
	/// # 돌려줌
	/// 푼 뒤에 버릴 것. (색 판의 비트, 깊이와 스텐실을 함께 버리는지)
	//==============================================================================
	fn finish_pass(&mut self, resolve: Option<&ResolveDescriptor>) -> Vec<TargetAttachment> {
		if self.has_pending_clear() {
			self.open_targets();
		}
		let mut late_list = Vec::new();
		if self.pass.is_started {
			let color_list = self.pass.color_list.iter().enumerate().filter_map(|(index, pass_attachment)| {
				let pass_attachment = pass_attachment.as_ref()?;
				let is_resolved = resolve.is_some_and(|resolve| resolve.color_attachment_mask & 1 << index != 0);
				(pass_attachment.store_action == StoreAction::Discard).then(|| (pass_attachment.attachment.clone(), is_resolved))
			});
			let depth = self.pass.depth.as_ref().filter(|pass_attachment| pass_attachment.store_action == StoreAction::Discard && !self.pass.is_depth_read_only && (!pass_attachment.attachment.format.has_stencil() || self.pass.stencil_actions.1 == StoreAction::Discard)).map(|pass_attachment| (pass_attachment.attachment.clone(), resolve.is_some_and(|resolve| resolve.is_depth || resolve.is_stencil)));
			let discarded_list: Vec<(TargetAttachment, bool)> = color_list.chain(depth).collect();
			for (attachment, is_resolved) in discarded_list {
				if is_resolved {
					late_list.push(attachment);
					continue;
				}
				self.discard_contents(&attachment);
			}
		}
		let pass = &mut self.pass;
		pass.is_open = false;
		pass.color_list = [const { None }; MAXIMUM_COLOR_ATTACHMENT_COUNT];
		pass.depth = None;
		pass.pipeline = None;
		pass.constant_attribute_slice = None;
		pass.bound = BoundState::new();
		late_list
	}

	//==============================================================================
	/// 붙은 한 장의 내용 버리기.
	//==============================================================================
	pub(crate) fn discard_contents(&mut self, attachment: &TargetAttachment) {
		let state = if attachment.format.is_depth() { D3D12_RESOURCE_STATE_DEPTH_WRITE } else { D3D12_RESOURCE_STATE_RENDER_TARGET };
		self.commands.transition(&attachment.resource, attachment.select(), state, false);
		let list = self.commands.open_ready_main();
		discard_attachment(&list, attachment);
	}

	//==============================================================================
	/// 연 패스를 풀려고 닫기.
	///
	/// # 돌려줌
	/// 푼 뒤에 버릴 것.
	//==============================================================================
	pub(crate) fn close_pass_to_resolve(&mut self, descriptor: &ResolveDescriptor) -> Vec<TargetAttachment> {
		assert!(self.pass.target == Some(descriptor.source), "GraphicsDevice::resolve_target: 다른 판의 패스가 열려 있습니다. end_pass 로 닫고 부릅니다.");
		self.finish_pass(Some(descriptor))
	}

	//==============================================================================
	/// 파이프라인 고르기.
	//==============================================================================
	pub(crate) fn select_pipeline(&mut self, descriptor: &PipelineDescriptor) -> Result<(), String> {
		self.pass.expect_open("set_pipeline");
		let program_index = descriptor.program.read_index();
		self.finish_program_build(descriptor.program)?;
		let mut descriptor = PipelineDescriptor { target: self.pass.signature, ..*descriptor };
		if self.pass.depth.is_none() {
			descriptor.state.depth = None;
		}
		if self.pass.pipeline.as_ref().is_some_and(|pipeline| pipeline.descriptor == descriptor) {
			return Ok(());
		}
		let selected = match self.pipelines.find(&descriptor) {
			Some(selected) => {
				selected
			}
			None => {
				let Some((label, program)) = self.program_table.get(program_index).and_then(|record| record.find_ready().map(|program| (&record.label, program))) else {
					return Err(String::from("GraphicsDevice::set_pipeline: 짓지 못했거나 지운 프로그램입니다."));
				};
				let empty_layout = VertexLayout::default();
				let layout = self.vertex_layouts.get(descriptor.vertex_layout).unwrap_or(&empty_layout);
				let start_instant = Instant::now();
				let (selected, is_ready) = self.pipelines.select(&descriptor, label, program, layout)?;
				if !is_ready {
					self.stall_count += 1;
					log_build::<DirectX12Shaders>("파이프라인", label, start_instant);
				}
				selected
			}
		};
		self.pass.pipeline = Some(selected);
		self.pass.changed_mask |= CHANGED_PIPELINE;
		Ok(())
	}

	//==============================================================================
	/// 정점 묶음 고르기.
	//==============================================================================
	pub(crate) fn select_vertex_input(&mut self, vertex_input: Option<VertexInputHandle>) {
		self.pass.expect_open("set_vertex_input");
		self.pass.vertex_input = vertex_input;
		self.pass.changed_mask |= CHANGED_VERTEX_INPUT;
	}

	//==============================================================================
	/// 고정 정점 속성 고르기.
	//==============================================================================
	pub(crate) fn select_constant_attribute(&mut self, location: u32, value: [f32; 4]) {
		self.pass.expect_open("set_constant_attribute");
		if let Some(slot) = self.pass.constant_attribute_list.get_mut(location as usize) {
			*slot = value;
			self.pass.constant_attribute_slice = None;
			self.pass.changed_mask |= CHANGED_CONSTANT_ATTRIBUTE;
		}
	}

	//==============================================================================
	/// 유닛의 텍스처와 샘플러 고르기.
	//==============================================================================
	pub(crate) fn select_texture(&mut self, texture_unit: u32, texture: Option<TextureHandle>, sampler: Option<SamplerHandle>) {
		self.pass.expect_open("set_texture");
		let unit = texture_unit as usize;
		if self.pass.texture_choice_list.len() <= unit {
			self.pass.texture_choice_list.resize(unit + 1, (None, None));
		}
		self.pass.texture_choice_list[unit] = (texture, sampler);
		self.pass.changed_mask |= CHANGED_TEXTURE;
	}

	//==============================================================================
	/// 유니폼 블록의 버퍼 고르기.
	//==============================================================================
	pub(crate) fn select_uniform_buffer(&mut self, block_binding: u32, buffer: BufferHandle, byte_range: Option<(usize, usize)>) {
		self.pass.expect_open("set_uniform_buffer");
		let index = block_binding as usize;
		if self.pass.uniform_buffer_list.len() <= index {
			self.pass.uniform_buffer_list.resize(index + 1, None);
		}
		self.pass.uniform_buffer_list[index] = Some((buffer, byte_range));
		self.pass.changed_mask |= CHANGED_BLOCK;
	}

	//==============================================================================
	/// 뷰포트 고르기.
	//==============================================================================
	pub(crate) fn select_viewport(&mut self, rect: [i32; 4]) {
		self.pass.expect_open("set_viewport");
		self.pass.viewport = Some(rect);
		self.pass.changed_mask |= CHANGED_DYNAMIC_STATE;
	}

	//==============================================================================
	/// 가위 고르기.
	//==============================================================================
	pub(crate) fn select_scissor(&mut self, rect: Option<[i32; 4]>) {
		self.pass.expect_open("set_scissor");
		self.pass.scissor = rect;
		self.pass.changed_mask |= CHANGED_DYNAMIC_STATE;
	}

	//==============================================================================
	/// 스텐실 기준값 고르기.
	//==============================================================================
	pub(crate) fn select_stencil_reference(&mut self, reference: u8) {
		self.pass.expect_open("set_stencil_reference");
		self.pass.stencil_reference = reference;
		self.pass.changed_mask |= CHANGED_DYNAMIC_STATE;
	}

	//==============================================================================
	/// 섞기 색 고르기.
	//==============================================================================
	pub(crate) fn select_blend_color(&mut self, blend_color: [f32; 4]) {
		self.pass.expect_open("set_blend_color");
		self.pass.blend_color = blend_color;
		self.pass.changed_mask |= CHANGED_DYNAMIC_STATE;
	}

	//==============================================================================
	/// 그리기. (바뀐 갈래를 맞춰 걸고 명령 하나를 적는다)
	//==============================================================================
	pub(crate) fn draw_in_pass(&mut self, draw_call: &DrawCall) {
		self.pass.expect_open("draw");
		let Some(pipeline) = self.pass.pipeline.clone() else {
			panic!("GraphicsDevice::draw: 이 패스에서 고른 파이프라인이 없습니다. 패스를 열 때마다 set_pipeline 을 부릅니다.");
		};
		if draw_call.count == 0 || draw_call.instance_count == 0 {
			return;
		}
		let size = self.pass.size;
		let viewport = self.pass.viewport.unwrap_or([0, 0, size[0] as i32, size[1] as i32]);
		let scissor = clip_rect(self.pass.scissor.unwrap_or([0, 0, size[0] as i32, size[1] as i32]), size);
		let (Some(scissor), true) = (scissor, viewport[2] > 0 && viewport[3] > 0) else {
			// 그릴 자리가 없다.
			return;
		};
		// 색인으로 그리는 점은 색인의 값이 있어야 한다. (GPU 를 기다릴 수 있어 목록을 열기 앞에 읽는다)
		let point_index_list = if pipeline.is_point && draw_call.is_indexed { self.read_point_indices(draw_call) } else { Vec::new() };
		self.open_targets();
		let changed_mask = self.pass.changed_mask;
		self.pass.changed_mask = 0;
		if changed_mask & CHANGED_PIPELINE != 0 {
			self.apply_pipeline(&pipeline);
		}
		if changed_mask & (CHANGED_PIPELINE | CHANGED_DYNAMIC_STATE) != 0 {
			self.apply_dynamic_state(&pipeline, viewport, scissor);
		}
		if changed_mask & (CHANGED_PIPELINE | CHANGED_VERTEX_INPUT | CHANGED_CONSTANT_ATTRIBUTE) != 0 {
			self.apply_vertex_input(&pipeline);
		}
		if changed_mask & (CHANGED_PIPELINE | CHANGED_TEXTURE) != 0 {
			self.apply_textures(&pipeline).unwrap_or_else(|error| panic!("{}", error));
		}
		if changed_mask & (CHANGED_PIPELINE | CHANGED_BLOCK) != 0 {
			self.apply_uniform_blocks(&pipeline);
		}
		self.apply_loose_uniforms(&pipeline);
		self.encode_draw(&pipeline, draw_call, viewport, &point_index_list);
	}

	//==============================================================================
	/// 그리기 명령 적기.
	//==============================================================================
	fn encode_draw(&mut self, pipeline: &SelectedPipeline, draw_call: &DrawCall, viewport: [i32; 4], point_index_list: &[u32]) {
		if self.commands.is_state_checked() {
			self.want_sampled_states(pipeline);
		}
		let list = self.commands.open_ready_main();
		if pipeline.is_point {
			self.encode_points(&list, pipeline, draw_call, viewport, point_index_list);
			return;
		}
		if !draw_call.is_indexed {
			// SAFETY: 정점 수가 버퍼 안인지는 GL 과 같이 부르는 쪽의 몫이다. (버퍼 보기의 밖은 0 으로 읽힌다)
			unsafe {
				list.draw(draw_call.count, draw_call.instance_count, draw_call.first, 0);
			}
			return;
		}
		let index = self.pass.vertex_input.and_then(|vertex_input| self.vertex_input_table.get(vertex_input.read_index())).and_then(|record| record.index);
		let Some((index_buffer, index_format)) = index else {
			panic!("GraphicsDevice::draw: 고른 정점 묶음에 색인 버퍼가 없습니다. ({:?})", self.pass.vertex_input);
		};
		let Some((record, slice)) = self.buffer_table.get(index_buffer.read_index()).and_then(|record| record.slice.as_ref().map(|slice| (record, slice))) else {
			return;
		};
		let serial = self.commands.get_serial();
		record.last_use_serial.set(serial);
		slice.mark_used(serial);
		let format = match index_format {
			IndexFormat::Uint16 => DXGI_FORMAT_R16_UINT,
			IndexFormat::Uint32 => DXGI_FORMAT_R32_UINT,
		};
		let index_view = (slice.read_address(), record.byte_count.min(u32::MAX as usize) as u32, format);
		// SAFETY: 색인의 자리와 수가 버퍼 안인지는 GL 과 같이 부르는 쪽의 몫이다. (버퍼 보기의 밖은 0 으로 읽힌다)
		unsafe {
			if self.pass.bound.index_view != index_view {
				self.pass.bound.index_view = index_view;
				list.set_index_buffer(&D3D12_INDEX_BUFFER_VIEW { BufferLocation: index_view.0, SizeInBytes: index_view.1, Format: index_view.2 });
			}
			list.draw_indexed(draw_call.count, draw_call.instance_count, draw_call.first);
		}
	}

	//==============================================================================
	/// 점 그리기. (점마다 정점 넷의 인스턴스 하나, 엔진의 인스턴스마다 한 번씩 부른다)
	/// - 색인으로 그리면 색인마다 점 하나를 그린다. 인스턴스에는 색인이 없다.
	//==============================================================================
	fn encode_points(&mut self, list: &CommandList, pipeline: &SelectedPipeline, draw_call: &DrawCall, viewport: [i32; 4], point_index_list: &[u32]) {
		let Some(point_constants) = pipeline.root.point_constants else {
			return;
		};
		let viewport_size = [viewport[2] as f32, viewport[3] as f32];
		let base_view_list = self.pass.bound.vertex_view_list.clone();
		let has_instance_slot = pipeline.instance_slot_list.contains(&true);
		for instance in 0..draw_call.instance_count {
			if has_instance_slot {
				// 인스턴스마다의 속성은 이 인스턴스의 값 하나로 고정한다. (걸음 0)
				let view_list: Vec<D3D12_VERTEX_BUFFER_VIEW> = base_view_list.iter().enumerate().map(|(slot, view)| {
					if !pipeline.instance_slot_list.get(slot).copied().unwrap_or(false) {
						return *view;
					}
					let byte_offset = (instance * view.StrideInBytes).min(view.SizeInBytes);
					D3D12_VERTEX_BUFFER_VIEW { BufferLocation: view.BufferLocation + u64::from(byte_offset), SizeInBytes: view.SizeInBytes - byte_offset, StrideInBytes: 0 }
				}).collect();
				// SAFETY: 앞서 건 버퍼의 안이다.
				unsafe {
					list.set_vertex_buffers(0, &view_list);
				}
				self.pass.bound.vertex_view_list.clear();
				self.pass.changed_mask |= CHANGED_VERTEX_INPUT;
			}
			let draw = |first: u32, count: u32| {
				let constants = write_point_constants(viewport_size, first as i32, instance as i32);
				// SAFETY: 상수 넷의 자리이고, 점의 수가 버퍼 안인지는 부르는 쪽의 몫이다.
				unsafe {
					list.set_constants(point_constants, &constants);
					list.draw(4, count, 0, first);
				}
			};
			if draw_call.is_indexed {
				for index in point_index_list {
					draw(*index, 1);
				}
			}
			else {
				draw(draw_call.first, draw_call.count);
			}
		}
	}

	//==============================================================================
	/// 점을 그릴 색인의 값. (GPU 의 힙에 있으면 기다려 읽는다. 엔진이 색인으로 그리는 점은 없고 게임이 GL 식으로 그릴 때만 온다)
	//==============================================================================
	fn read_point_indices(&mut self, draw_call: &DrawCall) -> Vec<u32> {
		let index = self.pass.vertex_input.and_then(|vertex_input| self.vertex_input_table.get(vertex_input.read_index())).and_then(|record| record.index);
		let Some((index_buffer, index_format)) = index else {
			panic!("GraphicsDevice::draw: 고른 정점 묶음에 색인 버퍼가 없습니다. ({:?})", self.pass.vertex_input);
		};
		let bytes = self.read_buffer_bytes(index_buffer);
		let index_list: Vec<u32> = match index_format {
			IndexFormat::Uint16 => bytes.chunks_exact(2).map(|chunk| u32::from(u16::from_le_bytes([chunk[0], chunk[1]]))).collect(),
			IndexFormat::Uint32 => bytes.chunks_exact(4).map(|chunk| u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]])).collect(),
		};
		index_list.into_iter().skip(draw_call.first as usize).take(draw_call.count as usize).collect()
	}

	//==============================================================================
	/// 파이프라인과 뿌리 서명 걸기.
	//==============================================================================
	fn apply_pipeline(&mut self, pipeline: &Rc<SelectedPipeline>) {
		let list = self.commands.open_main();
		let bound = &mut self.pass.bound;
		// SAFETY: 상태 객체와 서명은 GPU 가 다 쓸 때까지 산다. (지우면 무덤이 쥔다)
		unsafe {
			if bound.pipeline.as_ref().is_none_or(|bound_pipeline| !std::sync::Arc::ptr_eq(&bound_pipeline.root, &pipeline.root)) {
				list.set_root_signature(&pipeline.root.signature);
				bound.parameter_table = [0; ROOT_PARAMETER_COUNT];
			}
			if bound.pipeline.as_ref().is_none_or(|bound_pipeline| bound_pipeline.pipeline != pipeline.pipeline) {
				list.set_pipeline_state(&pipeline.pipeline);
			}
			if bound.topology != pipeline.topology {
				bound.topology = pipeline.topology;
				list.set_topology(pipeline.topology);
			}
		}
		bound.pipeline = Some(pipeline.clone());
	}

	//==============================================================================
	/// 뷰포트, 가위, 스텐실 기준값, 섞기 색 걸기.
	//==============================================================================
	fn apply_dynamic_state(&mut self, pipeline: &SelectedPipeline, viewport: [i32; 4], scissor: [u32; 4]) {
		let list = self.commands.open_main();
		let pass = &mut self.pass;
		let blend_color = if pipeline.is_blend_alpha_spread { [pass.blend_color[3]; 4] } else { pass.blend_color };
		if pass.bound.viewport != Some(viewport) {
			pass.bound.viewport = Some(viewport);
			let [left, bottom, width, height] = viewport.map(|length| length as f32);
			list.set_viewport(&D3D12_VIEWPORT { TopLeftX: left, TopLeftY: bottom, Width: width, Height: height, MinDepth: 0.0, MaxDepth: 1.0 });
		}
		if pass.bound.scissor != Some(scissor) {
			pass.bound.scissor = Some(scissor);
			list.set_scissor(&to_rect(scissor));
		}
		if pass.bound.stencil_reference != Some(pass.stencil_reference) {
			pass.bound.stencil_reference = Some(pass.stencil_reference);
			list.set_stencil_reference(u32::from(pass.stencil_reference));
		}
		if pass.bound.blend_color != Some(blend_color) {
			pass.bound.blend_color = Some(blend_color);
			list.set_blend_factor(&blend_color);
		}
	}

	//==============================================================================
	/// 정점 버퍼와 고정 정점 속성 걸기.
	//==============================================================================
	fn apply_vertex_input(&mut self, pipeline: &SelectedPipeline) {
		let list = self.commands.open_main();
		let serials = self.commands.read_serials();
		let pass = &mut self.pass;
		let record = pass.vertex_input.and_then(|vertex_input| self.vertex_input_table.get(vertex_input.read_index()));
		let view_list = &mut pass.view_scratch;
		view_list.clear();
		for (slot, stride) in pipeline.stride_list.iter().enumerate() {
			let choice = record.and_then(|record| record.buffer_list.get(slot)).and_then(|(buffer, byte_offset)| self.buffer_table.get(buffer.read_index()).and_then(|buffer_record| buffer_record.slice.as_ref().map(|slice| (buffer_record, slice, *byte_offset))));
			view_list.push(match choice {
				Some((buffer_record, slice, byte_offset)) => {
					buffer_record.last_use_serial.set(serials[0]);
					slice.mark_used(serials[0]);
					let byte_offset = byte_offset.min(buffer_record.byte_count);
					D3D12_VERTEX_BUFFER_VIEW { BufferLocation: slice.read_address() + byte_offset as u64, SizeInBytes: (buffer_record.byte_count - byte_offset).min(u32::MAX as usize) as u32, StrideInBytes: *stride }
				}
				None => {
					D3D12_VERTEX_BUFFER_VIEW { BufferLocation: self.zero_slice.read_address(), SizeInBytes: self.zero_slice.capacity as u32, StrideInBytes: *stride }
				}
			});
		}
		if pipeline.has_constant_attribute {
			// 셰이더의 구운 자리로 옮겨 놓는다. (프로그램마다 고른 자리가 달라도 대개 값이 같아 다시 올리지 않는다)
			let mut value_list = [[0.0, 0.0, 0.0, 1.0]; CONSTANT_ATTRIBUTE_COUNT];
			if let Some(program) = self.program_table.get(pipeline.descriptor.program.read_index()).and_then(|record| record.find_ready()) {
				for binding in &program.attribute_list {
					if let (Some(value), Some(chosen_value)) = (value_list.get_mut(binding.baked_location as usize), pass.constant_attribute_list.get(binding.location as usize)) {
						*value = *chosen_value;
					}
				}
			}
			let is_uploaded = pass.constant_attribute_slice.as_ref().is_some_and(|(_, upload_serial, uploaded_list)| *upload_serial == serials[0] && *uploaded_list == value_list);
			if !is_uploaded {
				let bytes: Vec<u8> = value_list.iter().flatten().flat_map(|value| value.to_le_bytes()).collect();
				let slice = self.buffers.transient.upload(&bytes, serials).unwrap_or_else(|error| panic!("{}", error));
				pass.constant_attribute_slice = Some((slice, serials[0], value_list));
			}
			if let Some((slice, _, _)) = &pass.constant_attribute_slice {
				view_list.push(D3D12_VERTEX_BUFFER_VIEW { BufferLocation: slice.read_address(), SizeInBytes: (CONSTANT_ATTRIBUTE_COUNT * 16) as u32, StrideInBytes: 0 });
			}
		}
		if !view_list.is_empty() && pass.bound.vertex_view_list != *view_list {
			// SAFETY: 버퍼는 이 차례가 끝날 때까지 산다.
			unsafe {
				list.set_vertex_buffers(0, view_list);
			}
			std::mem::swap(&mut pass.bound.vertex_view_list, view_list);
		}
	}

	//==============================================================================
	/// 프로그램이 읽는 텍스처와 샘플러 걸기. (묶은 것이 없는 유닛은 GL 처럼 검은 불투명으로 읽는다)
	//==============================================================================
	fn apply_textures(&mut self, pipeline: &SelectedPipeline) -> Result<(), String> {
		let serials = self.commands.read_serials();
		let Some(program) = self.program_table.get(pipeline.descriptor.program.read_index()).and_then(|record| record.find_ready()) else {
			return Ok(());
		};
		if program.sampler_list.is_empty() {
			return Ok(());
		}
		let mut view_key_list = pipeline.root.table_lengths.map(TableKey::new);
		let mut sampler_key_list = view_key_list;
		let mut view_list = [[None; TABLE_LENGTH]; 2];
		let mut sampler_list = [[None; TABLE_LENGTH]; 2];
		let mut reads_depth_target = false;
		for binding in &program.sampler_list {
			let (texture, sampler) = self.pass.texture_choice_list.get(binding.unit as usize).copied().unwrap_or((None, None));
			let (resource, view, selection, texture_sampler) = match texture.and_then(|texture| self.texture_table.get(texture.read_index())) {
				Some(record) => {
					(&record.resource, &record.sampled_view, record.sampled_selection, &record.sampler_state)
				}
				None => {
					let empty_texture = self.empty_textures.find(binding);
					(&empty_texture.resource, &empty_texture.view, empty_texture.resource.select_all(), &empty_texture.sampler)
				}
			};
			let is_depth_target = self.pass.depth.as_ref().is_some_and(|pass_attachment| Rc::ptr_eq(&pass_attachment.attachment.resource, resource));
			reads_depth_target |= is_depth_target;
			self.commands.transition(resource, selection, if is_depth_target { DEPTH_READ_STATE } else { SAMPLED_STATE }, false);
			let sampler_state = sampler.and_then(|sampler| self.sampler_table.get(sampler.read_index())).unwrap_or(texture_sampler);
			for stage in [VERTEX_STAGE, FRAGMENT_STAGE] {
				if let Some(slot) = binding.slots[stage] {
					let slot = slot as usize;
					view_key_list[stage].set(slot, view.number);
					view_list[stage][slot] = Some(view.handle);
					sampler_key_list[stage].set(slot, sampler_state.number);
					sampler_list[stage][slot] = Some(sampler_state.handle);
				}
			}
		}
		if reads_depth_target && !self.pass.is_depth_read_only {
			// 깊이 판을 읽기만 하는 보기로 다시 건다. (비우기는 끝났고, 걸린 것은 이 그리기가 다시 건다)
			self.pass.is_depth_read_only = true;
			self.rebind_targets();
		}
		// 두 단계의 표를 찾다가 더미가 바뀌면 앞의 표가 낡는다. 바뀌지 않을 때까지 다시 찾는다.
		let mut table_list = [None; 2];
		loop {
			let heap_generation = self.descriptor_tables.heap_generation;
			for stage in [VERTEX_STAGE, FRAGMENT_STAGE] {
				if pipeline.root.tables[stage].is_some() {
					let length = pipeline.root.table_lengths[stage];
					table_list[stage] = Some((self.descriptor_tables.find_view_table(&view_key_list[stage], &view_list[stage][..length], serials)?, self.descriptor_tables.find_sampler_table(&sampler_key_list[stage], &sampler_list[stage][..length], serials[0])?));
				}
			}
			if heap_generation == self.descriptor_tables.heap_generation {
				break;
			}
		}
		let list = self.commands.open_main();
		let bound = &mut self.pass.bound;
		if bound.heap_generation != self.descriptor_tables.heap_generation {
			bound.heap_generation = self.descriptor_tables.heap_generation;
			self.descriptor_tables.bind_heaps(&list, serials[0]);
			for parameters in pipeline.root.tables.iter().flatten() {
				for parameter in parameters {
					bound.parameter_table[*parameter as usize] = 0;
				}
			}
		}
		for stage in [VERTEX_STAGE, FRAGMENT_STAGE] {
			if let (Some([view_parameter, sampler_parameter]), Some((view_table, sampler_table))) = (pipeline.root.tables[stage], table_list[stage]) {
				debug_assert!(self.descriptor_tables.has_bound_tables(view_table, sampler_table), "DirectX 12 장치: 걸리지 않은 더미의 표입니다.");
				bound.set_table(&list, view_parameter, view_table);
				bound.set_table(&list, sampler_parameter, sampler_table);
			}
		}
		Ok(())
	}

	//==============================================================================
	/// 이 그리기가 읽는 텍스처들이 읽을 상태여야 한다고 적기. (검사 층을 켰을 때만, 앞 그리기에서 걸고 그대로인 것까지)
	//==============================================================================
	fn want_sampled_states(&mut self, pipeline: &SelectedPipeline) {
		let Some(program) = self.program_table.get(pipeline.descriptor.program.read_index()).and_then(|record| record.find_ready()) else {
			return;
		};
		for binding in &program.sampler_list {
			let (texture, _) = self.pass.texture_choice_list.get(binding.unit as usize).copied().unwrap_or((None, None));
			if let Some(record) = texture.and_then(|texture| self.texture_table.get(texture.read_index())) {
				let is_depth_target = self.pass.depth.as_ref().is_some_and(|pass_attachment| Rc::ptr_eq(&pass_attachment.attachment.resource, &record.resource));
				self.commands.want_state(&record.resource, record.sampled_selection, if is_depth_target { DEPTH_READ_STATE } else { SAMPLED_STATE });
			}
		}
	}

	//==============================================================================
	/// 판만 다시 걸기. (걸린 나머지는 그대로다)
	//==============================================================================
	fn rebind_targets(&mut self) {
		let bound = std::mem::replace(&mut self.pass.bound, BoundState::new());
		let changed_mask = self.pass.changed_mask;
		self.pass.list_generation = 0;
		self.open_targets();
		self.pass.bound = bound;
		self.pass.changed_mask = changed_mask;
	}

	//==============================================================================
	/// 이름 있는 유니폼 블록의 버퍼 걸기.
	/// - 버퍼가 블록보다 짧으면 모자란 만큼을 0 으로 채운 사본을 건다. (GL 은 그 자리를 읽은 값을 정하지 않는다)
	//==============================================================================
	fn apply_uniform_blocks(&mut self, pipeline: &SelectedPipeline) {
		let list = self.commands.open_main();
		let serials = self.commands.read_serials();
		let pass = &mut self.pass;
		let Some(program) = self.program_table.get(pipeline.descriptor.program.read_index()).and_then(|record| record.find_ready()) else {
			return;
		};
		for (block, parameters) in program.block_list.iter().zip(&pipeline.root.blocks) {
			let choice = pass.uniform_buffer_list.get(block.block_binding as usize).copied().flatten();
			let record = choice.and_then(|(buffer, byte_range)| self.buffer_table.get(buffer.read_index()).map(|record| (record, byte_range.map_or(0, |(byte_offset, _)| byte_offset))));
			let address = match record.and_then(|(record, byte_offset)| record.slice.as_ref().map(|slice| (record, slice, byte_offset))) {
				Some((record, slice, byte_offset)) if byte_offset + block.byte_count as usize <= record.byte_count.max(slice.capacity) => {
					record.last_use_serial.set(serials[0]);
					slice.mark_used(serials[0]);
					slice.read_address() + byte_offset as u64
				}
				Some((record, slice, byte_offset)) => {
					assert!(!slice.chunk.is_static(), "GraphicsDevice::set_uniform_buffer: 유니폼 블록 {} 바이트보다 짧은 버퍼를 걸었습니다. (버퍼 {} 바이트, 자리 {})", block.byte_count, record.byte_count, byte_offset);
					let mut bytes = slice.read(record.byte_count).get(byte_offset..).unwrap_or_default().to_vec();
					bytes.resize(block.byte_count as usize, 0);
					self.buffers.transient.upload(&bytes, serials).unwrap_or_else(|error| panic!("{}", error)).read_address()
				}
				None => {
					self.zero_slice.read_address()
				}
			};
			for parameter in parameters.iter().flatten() {
				pass.bound.set_block(&list, *parameter, address);
			}
		}
	}

	//==============================================================================
	/// 느슨한 유니폼의 블록 걸기. (바뀐 블록과 이 묶음에서 처음 쓰는 블록만 올린다)
	//==============================================================================
	fn apply_loose_uniforms(&mut self, pipeline: &SelectedPipeline) {
		let serials = self.commands.read_serials();
		let list = self.commands.open_main();
		let pass = &mut self.pass;
		let Some(program) = self.program_table.get_mut(pipeline.descriptor.program.read_index()).and_then(|record| record.find_ready_mut()) else {
			return;
		};
		for stage in [VERTEX_STAGE, FRAGMENT_STAGE] {
			let (Some(block), Some(parameter)) = (&mut program.loose_block_list[stage], pipeline.root.loose_blocks[stage]) else {
				continue;
			};
			let slice = block.find_slice(serials[0], |bytes| self.buffers.transient.upload(bytes, serials).unwrap_or_else(|error| panic!("{}", error)));
			pass.bound.set_block(&list, parameter, slice.read_address());
		}
	}

	//==============================================================================
	/// 패스 가운데에 네모 비우기.
	/// - 채널을 모두 쓰면 Direct3D 의 비우기로, 일부만 쓰면 그 색 판 하나만 걸고 네모를 그린다. 스텐실의 마스크도 같다.
	//==============================================================================
	pub(crate) fn clear_pass_rect(&mut self, rect: [i32; 4], colors: &[Option<[f32; 4]>], color_write: [bool; 4], depth: Option<f32>, stencil: Option<(u8, u8)>) {
		self.pass.expect_open("clear_rect");
		let Some(clipped_rect) = clip_rect(rect, self.pass.size) else {
			return;
		};
		let color_list: Vec<(TargetAttachment, [f32; 4])> = colors.iter().take(MAXIMUM_COLOR_ATTACHMENT_COUNT).enumerate().filter_map(|(index, color)| self.pass.color_list[index].as_ref().zip(*color).map(|(pass_attachment, color)| (pass_attachment.attachment.clone(), read_clear_color(pass_attachment.attachment.format, color)))).collect();
		let depth_attachment = self.pass.depth.as_ref().map(|pass_attachment| pass_attachment.attachment.clone());
		let has_stencil = depth_attachment.as_ref().is_some_and(|attachment| attachment.format.has_stencil());
		let depth = depth.filter(|_| depth_attachment.is_some());
		let stencil = stencil.filter(|(_, write_mask)| has_stencil && *write_mask != 0);
		if color_list.is_empty() && depth.is_none() && stencil.is_none() || color_write == [false; 4] && depth.is_none() && stencil.is_none() {
			return;
		}
		self.open_targets();
		let list = self.commands.open_ready_main();
		let clear_rect = [to_rect(clipped_rect)];
		let mut quad_list: Vec<(TargetAttachment, Quad)> = Vec::new();
		let [left, bottom, width, height] = clipped_rect.map(|length| length as f32);
		let target_rect = [left, bottom, left + width, bottom + height];
		for (attachment, color) in color_list {
			if color_write == [true; 4] {
				if let Some(view) = &attachment.view {
					// SAFETY: 판에 쓰는 상태로 걸려 있다.
					unsafe {
						list.open().ClearRenderTargetView(view.handle, &color, Some(&clear_rect));
					}
				}
				continue;
			}
			let mut target = TargetSignature { sample_count: attachment.sample_count as u8, ..TargetSignature::EMPTY };
			target.colors[0] = Some(attachment.format);
			let kind = if attachment.format.is_integer() { QuadKind::ClearInteger } else { QuadKind::ClearFloat };
			let quad = Quad { target_rect, clear_color: color, color_write, ..Quad::new(kind, target, attachment.size) };
			quad_list.push((attachment, quad));
		}
		if let Some(attachment) = depth_attachment {
			let mut flags = D3D12_CLEAR_FLAGS(0);
			if depth.is_some() {
				flags |= D3D12_CLEAR_FLAG_DEPTH;
			}
			if stencil.is_some_and(|(_, write_mask)| write_mask == u8::MAX) {
				flags |= D3D12_CLEAR_FLAG_STENCIL;
			}
			if let (true, Some(view)) = (flags.0 != 0, &attachment.view) {
				// SAFETY: 깊이를 쓰는 상태로 걸려 있다.
				unsafe {
					list.open().ClearDepthStencilView(view.handle, flags, depth.unwrap_or(0.0).clamp(0.0, 1.0), stencil.map_or(0, |(value, _)| value), Some(&clear_rect));
				}
			}
			if let Some((stencil_reference, stencil_write_mask)) = stencil.filter(|(_, write_mask)| *write_mask != u8::MAX) {
				let target = TargetSignature { sample_count: attachment.sample_count as u8, depth_stencil: Some(attachment.format), ..TargetSignature::EMPTY };
				let quad = Quad { target_rect, stencil_reference, stencil_write_mask, ..Quad::new(QuadKind::ClearStencil, target, attachment.size) };
				quad_list.push((attachment, quad));
			}
		}
		if quad_list.is_empty() {
			return;
		}
		for (attachment, quad) in quad_list {
			self.draw_quad(&attachment, &quad, None).unwrap_or_else(|error| panic!("{}", error));
		}
		// 판과 걸린 것이 달라졌다. 다음 그리기가 모두 다시 건다.
		self.pass.forget_targets();
	}

	//==============================================================================
	/// 한 장만 걸고 네모 그리기.
	///
	/// # 인자
	/// - `attachment`: 그릴 장.
	/// - `quad`: 네모.
	/// - `source`: 원본의 보기. (읽는 상태로 옮긴 것)
	//==============================================================================
	pub(crate) fn draw_quad(&mut self, attachment: &TargetAttachment, quad: &Quad, source: Option<&crate::descriptors::Descriptor>) -> Result<(), String> {
		let is_depth = attachment.format.is_depth();
		self.commands.transition(&attachment.resource, attachment.select(), if is_depth { D3D12_RESOURCE_STATE_DEPTH_WRITE } else { D3D12_RESOURCE_STATE_RENDER_TARGET }, false);
		let list = self.commands.open_ready_main();
		let Some(view) = &attachment.view else {
			return Err(format!("DirectX 12 장치: {:?} 은 판에 붙일 수 없게 지은 텍스처입니다.", attachment.format));
		};
		// SAFETY: 보기는 이 순간에 읽히고, 붙은 자원은 이 차례가 끝날 때까지 산다.
		unsafe {
			if is_depth {
				list.open().OMSetRenderTargets(0, None, false, Some(&view.handle));
			}
			else {
				list.open().OMSetRenderTargets(1, Some(&view.handle), false, None);
			}
		}
		self.quads.draw(&mut self.commands, &mut self.descriptor_tables, quad, source)
	}
}

//==============================================================================
/// 비우는 색. (세 채널 판은 알파가 늘 1 이다)
//==============================================================================
fn read_clear_color(format: TextureFormat, color: [f32; 4]) -> [f32; 4] {
	if is_alpha_ignored(format) { [color[0], color[1], color[2], 1.0] } else { color }
}
