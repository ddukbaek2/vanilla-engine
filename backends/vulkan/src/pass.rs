//==============================================================================
//! 패스와 그리기.
//! - 패스를 열 때는 적기만 하고, 처음 그리거나 네모를 비울 때 렌더 패스를 열며 비운다. 아무것도 그리지 않은 패스는 비울 것이 있을 때만 닫으면서 연다.
//! - Vulkan 의 렌더 패스 안에서는 옮기기와 장벽을 적지 못한다. 그래서 패스 가운데에 올리기나 되읽기가 끼면 렌더 패스를 닫고, 다음 그리기가 남기기로 다시 연다. 다시 비우지는 않는다.
//! - 다시 열 때마다 걸린 것의 기억(BoundState)을 비우고, 쓰는 것을 모두 다시 건다.
//! - 엔진이 고른 것(고른 값)과 명령 버퍼에 걸린 것을 따로 들고, 그리기 앞에 바뀐 갈래만 맞춰 건다. 버퍼의 자리가 바뀌거나 샘플러를 고치면 그 갈래를 바뀌었다고 적는다.
//! - 읽는 텍스처의 상태는 렌더 패스를 열기 앞에 옮긴다. 이 묶음에서 처음 쓰는 텍스처면 앞 명령에 적으므로 렌더 패스가 끊기지 않는다. 패스가 그리는 깊이 판을 읽으면(그 패스는 깊이를 쓰지 않는다) 읽기만 하는 레이아웃의 렌더 패스로 다시 연다.
//! - 닫을 때 버리라는 것(StoreAction::Discard)은 남긴다. 결과는 같다. (타일 GPU 의 대역폭만 더 든다)
//==============================================================================
use crate::builder::{ShaderBuilder, VulkanShaders};
use crate::commands::CommandStream;
use crate::descriptors::{read_block_set, read_texture_set, BlockChoice, BlockSource, TextureChoice, SET_COUNT};
use crate::device::DeviceState;
use crate::memory::BufferSlice;
use crate::monitor::add_count;
use crate::pipeline::SelectedPipeline;
use crate::quads::{Quad, QuadKind};
use crate::renderpass::{FramebufferTable, LoadKind, RenderPassPlan};
use crate::texture::{ImageState, ImageView, TargetAttachment};
use ash::vk;
use std::rc::Rc;
use std::time::Instant;
use vanilla::graphicsdevice::shaderpack::{FRAGMENT_STAGE, VERTEX_STAGE};
use vanilla::graphicsdevice::*;
use vanilla_backendshared::{is_alpha_ignored, log_build, VertexLayout, CONSTANT_ATTRIBUTE_COUNT};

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

/// 한 번에 거는 정점 버퍼의 가장 큰 수. (엔진의 속성 열여섯과 고정 값 하나)
const MAXIMUM_VERTEX_SLOT_COUNT: usize = 32;
/// 단계 하나가 읽는 유니폼 블록의 가장 큰 수.
const MAXIMUM_BLOCK_COUNT: usize = 32;

/// 유닛에 고른 텍스처와 따로 고른 샘플러.
type UnitChoice = (Option<TextureHandle>, Option<SamplerHandle>);
/// 유니폼 블록에 고른 버퍼와 구간.
type UniformBufferChoice = (BufferHandle, Option<(usize, usize)>);

/// 명령 버퍼에 걸린 것.
struct BoundState {
	pipeline: vk::Pipeline,
	/// 집합들을 건 배치의 번호.
	layout_index: Option<usize>,
	/// 집합마다 건 것.
	set_list: [vk::DescriptorSet; SET_COUNT],
	/// 단계마다 유니폼 블록에 건 것. (배치의 칸의 차례)
	block_choices: [Vec<BlockChoice>; 2],
	/// 정점 버퍼와 그 자리.
	vertex_buffer_list: Vec<(vk::Buffer, u64)>,
	index_buffer: Option<(vk::Buffer, u64, IndexFormat)>,
	viewport: Option<[i32; 4]>,
	scissor: Option<[u32; 4]>,
	stencil_reference: Option<u8>,
	blend_color: Option<[f32; 4]>,
}

impl BoundState {
	//==============================================================================
	/// 아무것도 걸리지 않은 것으로 치는 기억.
	//==============================================================================
	fn new() -> BoundState {
		BoundState { pipeline: vk::Pipeline::null(), layout_index: None, set_list: [vk::DescriptorSet::null(); SET_COUNT], block_choices: [Vec::new(), Vec::new()], vertex_buffer_list: Vec::new(), index_buffer: None, viewport: None, scissor: None, stencil_reference: None, blend_color: None }
	}

	//==============================================================================
	/// 비우기. (목록의 메모리는 남긴다)
	//==============================================================================
	fn clear(&mut self) {
		let mut block_choices = std::mem::take(&mut self.block_choices);
		let mut vertex_buffer_list = std::mem::take(&mut self.vertex_buffer_list);
		block_choices.iter_mut().for_each(Vec::clear);
		vertex_buffer_list.clear();
		*self = BoundState { block_choices, vertex_buffer_list, ..BoundState::new() };
	}
}

/// 판에 붙은 것 하나와 열 때 하는 일.
#[derive(Clone)]
struct PassAttachment {
	attachment: TargetAttachment,
	/// 임시 판에 그리면 닫을 때 옮길 곳. (3D 의 한 깊이를 바로 그리지 못하는 GPU)
	final_attachment: Option<TargetAttachment>,
	load_action: LoadAction,
}

/// 연 패스.
pub(crate) struct PassState {
	is_open: bool,
	label: String,
	target: Option<RenderTargetHandle>,
	color_list: [Option<PassAttachment>; MAXIMUM_COLOR_ATTACHMENT_COUNT],
	clear_color_list: [[f32; 4]; MAXIMUM_COLOR_ATTACHMENT_COUNT],
	depth: Option<PassAttachment>,
	/// 스텐실을 열 때 하는 일. (깊이와 한 판에 있다)
	stencil_action: LoadAction,
	clear_depth: f32,
	clear_stencil: u8,
	pub(crate) signature: TargetSignature,
	pub(crate) size: [u32; 2],
	/// 비우기를 한 적이 있는지. (다시 걸면 이어 그린다)
	is_started: bool,
	/// 연 렌더 패스의 번호. (CommandStream::is_rendering_as, 0 은 열지 않은 것)
	render_generation: u64,
	/// 깊이 판을 읽기만 하는 레이아웃으로 여는지.
	is_depth_read_only: bool,
	bound: BoundState,
	/// 다음 그리기 앞에 맞춰 볼 갈래. (CHANGED_*)
	pub(crate) changed_mask: u32,
	pipeline: Option<Rc<SelectedPipeline>>,
	vertex_input: Option<VertexInputHandle>,
	texture_choice_list: Vec<UnitChoice>,
	uniform_buffer_list: Vec<Option<UniformBufferChoice>>,
	constant_attribute_list: [[f32; 4]; CONSTANT_ATTRIBUTE_COUNT],
	/// 고정 정점 속성을 올린 자리와 그 차례와 올린 값.
	constant_attribute_slice: Option<(BufferSlice, u64, [[f32; 4]; CONSTANT_ATTRIBUTE_COUNT])>,
	/// 단계마다 유니폼 블록에 걸 것. (배치의 칸의 차례)
	block_choices: [Vec<BlockChoice>; 2],
	/// 정점 버퍼를 모으는 자리와 텍스처를 모으는 자리. (그리기마다 메모리를 새로 받지 않게 돌려 쓴다)
	vertex_scratch: Vec<(vk::Buffer, u64)>,
	texture_scratch: Vec<TextureChoice>,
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
			stencil_action: LoadAction::Load,
			clear_depth: 1.0,
			clear_stencil: 0,
			signature: TargetSignature::EMPTY,
			size: [0, 0],
			is_started: false,
			render_generation: 0,
			is_depth_read_only: false,
			bound: BoundState::new(),
			changed_mask: 0,
			pipeline: None,
			vertex_input: None,
			texture_choice_list: Vec::new(),
			uniform_buffer_list: Vec::new(),
			constant_attribute_list: [[0.0, 0.0, 0.0, 1.0]; CONSTANT_ATTRIBUTE_COUNT],
			constant_attribute_slice: None,
			block_choices: [Vec::new(), Vec::new()],
			vertex_scratch: Vec::new(),
			texture_scratch: Vec::new(),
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

impl DeviceState {
	//==============================================================================
	/// 패스 열기. (고른 것을 비우고, 판은 처음 그릴 때 연다)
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
			*slot = target.color_list.get(index).cloned().flatten().map(|attachment| PassAttachment { attachment, final_attachment: None, load_action: descriptor.color_actions[index].0 });
		}
		pass.depth = target.depth_stencil.clone().map(|attachment| PassAttachment { attachment, final_attachment: None, load_action: descriptor.depth_actions.0 });
		pass.is_open = true;
		pass.label.clear();
		pass.label.push_str(descriptor.label);
		pass.target = descriptor.target;
		pass.clear_color_list = descriptor.clear_colors;
		pass.stencil_action = descriptor.stencil_actions.0;
		pass.clear_depth = descriptor.clear_depth;
		pass.clear_stencil = descriptor.clear_stencil;
		pass.signature = target.signature;
		pass.size = target.size;
		pass.is_started = false;
		pass.render_generation = 0;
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
		self.prepare_volume_scratches();
	}

	//==============================================================================
	/// 바로 그리지 못하는 3D 의 깊이를 임시 판으로 바꾸기. (닫을 때 옮긴다)
	//==============================================================================
	fn prepare_volume_scratches(&mut self) {
		for index in 0..MAXIMUM_COLOR_ATTACHMENT_COUNT {
			let Some(PassAttachment { attachment, load_action, .. }) = self.pass.color_list[index].clone().filter(|pass_attachment| pass_attachment.attachment.view.is_none() && pass_attachment.attachment.is_volume) else {
				continue;
			};
			let scratch = self.create_scratch(attachment.format, attachment.size).unwrap_or_else(|error| panic!("{}", error));
			if load_action == LoadAction::Load {
				self.copy_whole(&attachment, &scratch);
			}
			self.pass.color_list[index] = Some(PassAttachment { attachment: scratch, final_attachment: Some(attachment), load_action });
		}
	}

	//==============================================================================
	/// 판의 렌더 패스를 열고, 처음이면 비우기. (이미 열려 있으면 하는 일이 없다)
	//==============================================================================
	fn open_targets(&mut self) {
		if self.commands.is_rendering_as(self.pass.render_generation) {
			return;
		}
		let is_first = !self.pass.is_started;
		let mut plan = RenderPassPlan::new(self.pass.signature);
		let mut clear_list: Vec<vk::ClearValue> = Vec::with_capacity(MAXIMUM_COLOR_ATTACHMENT_COUNT + 1);
		let read_load = |load_action: LoadAction| match load_action {
			LoadAction::Clear if is_first => LoadKind::Clear,
			LoadAction::Discard if is_first => LoadKind::Discard,
			_ => LoadKind::Load,
		};
		let pass = &self.pass;
		for (index, pass_attachment) in pass.color_list.iter().enumerate() {
			if let Some(PassAttachment { attachment, load_action, .. }) = pass_attachment {
				assert!(attachment.view.is_some(), "GraphicsDevice::begin_pass: '{}' 의 {} 번 색 판 {:?} 은 판에 붙이는 쓰임(is_render_target) 없이 지은 텍스처입니다.", pass.label, index, attachment.format);
				plan.colors[index] = read_load(*load_action);
				clear_list.push(vk::ClearValue { color: read_clear_color(attachment.format, pass.clear_color_list[index]) });
				self.commands.prepare_use(&attachment.resource, attachment.select(), ImageState::Target);
			}
		}
		if let Some(PassAttachment { attachment, load_action, .. }) = &pass.depth {
			// 읽기만 하는 레이아웃으로는 비우거나 버리지 못한다. (find_depth_target_reads 가 먼저 비운다)
			plan.is_depth_read_only = pass.is_depth_read_only;
			if !plan.is_depth_read_only {
				plan.depth = read_load(*load_action);
				plan.stencil = if attachment.format.has_stencil() { read_load(pass.stencil_action) } else { LoadKind::Load };
			}
			clear_list.push(vk::ClearValue { depth_stencil: vk::ClearDepthStencilValue { depth: pass.clear_depth.clamp(0.0, 1.0), stencil: u32::from(pass.clear_stencil) } });
			self.commands.prepare_use(&attachment.resource, attachment.select(), if plan.is_depth_read_only { ImageState::Sampled } else { ImageState::Target });
		}
		let color_view_list = pass.color_list.each_ref().map(|pass_attachment| pass_attachment.as_ref().and_then(|pass_attachment| pass_attachment.attachment.view.as_ref()));
		let depth_view = pass.depth.as_ref().and_then(|pass_attachment| pass_attachment.attachment.view.as_ref());
		let render_generation = begin_render_pass(&mut self.commands, &self.shader_builder, &mut self.framebuffers, &plan, pass.size, &color_view_list, depth_view, &clear_list).unwrap_or_else(|error| panic!("{}", error));
		self.pass.is_started = true;
		self.pass.render_generation = render_generation;
		self.pass.bound.clear();
		self.pass.changed_mask = u32::MAX;
	}

	//==============================================================================
	/// 아직 하지 않은 비우기가 있는지.
	//==============================================================================
	fn has_pending_clear(&self) -> bool {
		let pass = &self.pass;
		!pass.is_started && (pass.color_list.iter().flatten().any(|pass_attachment| pass_attachment.load_action == LoadAction::Clear) || pass.depth.as_ref().is_some_and(|pass_attachment| pass_attachment.load_action == LoadAction::Clear || pass_attachment.attachment.format.has_stencil() && pass.stencil_action == LoadAction::Clear))
	}

	//==============================================================================
	/// 패스 닫기.
	//==============================================================================
	pub(crate) fn close_pass(&mut self) {
		self.pass.expect_open("end_pass");
		if self.has_pending_clear() {
			self.open_targets();
		}
		let is_started = self.pass.is_started;
		let pass = &mut self.pass;
		pass.is_open = false;
		let color_list = std::mem::replace(&mut pass.color_list, [const { None }; MAXIMUM_COLOR_ATTACHMENT_COUNT]);
		pass.depth = None;
		pass.pipeline = None;
		pass.constant_attribute_slice = None;
		pass.render_generation = 0;
		self.commands.suspend_rendering();
		for pass_attachment in color_list.into_iter().flatten().filter(|_| is_started) {
			if let Some(final_attachment) = &pass_attachment.final_attachment {
				self.copy_whole(&pass_attachment.attachment, final_attachment);
			}
		}
	}

	//==============================================================================
	/// 연 패스를 풀려고 닫기.
	//==============================================================================
	pub(crate) fn close_pass_to_resolve(&mut self, descriptor: &ResolveDescriptor) {
		assert!(self.pass.target == Some(descriptor.source), "GraphicsDevice::resolve_target: 다른 판의 패스가 열려 있습니다. end_pass 로 닫고 부릅니다.");
		self.close_pass();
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
					log_build::<VulkanShaders>("파이프라인", label, start_instant);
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
		if !self.commands.is_rendering_as(self.pass.render_generation) {
			// 다시 열면 모두 다시 건다. (명령 버퍼가 바뀌었으면 쓰는 것들의 차례도 새로 적어야 한다)
			self.pass.changed_mask = u32::MAX;
		}
		if self.pass.changed_mask & (CHANGED_PIPELINE | CHANGED_TEXTURE) != 0 {
			// 장벽은 렌더 패스 밖에서만 적는다. 텍스처의 상태를 먼저 옮기고 판을 연다.
			self.prepare_textures(&pipeline);
		}
		self.open_targets();
		let changed_mask = self.pass.changed_mask;
		self.pass.changed_mask = 0;
		if changed_mask & CHANGED_PIPELINE != 0 {
			self.apply_pipeline(&pipeline);
		}
		if changed_mask & (CHANGED_PIPELINE | CHANGED_DYNAMIC_STATE) != 0 {
			self.apply_dynamic_state(viewport, scissor);
		}
		if changed_mask & (CHANGED_PIPELINE | CHANGED_VERTEX_INPUT | CHANGED_CONSTANT_ATTRIBUTE) != 0 {
			self.apply_vertex_input(&pipeline);
		}
		let result = if changed_mask & (CHANGED_PIPELINE | CHANGED_TEXTURE) != 0 { self.apply_textures(&pipeline) } else { Ok(()) };
		result.and_then(|_| self.apply_uniform_blocks(&pipeline, changed_mask & (CHANGED_PIPELINE | CHANGED_BLOCK) != 0)).unwrap_or_else(|error| panic!("{}", error));
		self.encode_draw(draw_call);
	}

	//==============================================================================
	/// 그리기 명령 적기.
	//==============================================================================
	fn encode_draw(&mut self, draw_call: &DrawCall) {
		let buffer = self.commands.open_main();
		let device = &self.gpu.device;
		add_count(&self.commands.monitor.command_count, 1);
		add_count(&self.commands.monitor.draw_count, 1);
		if !draw_call.is_indexed {
			// SAFETY: 렌더 패스가 열려 있고 쓰는 것을 모두 걸었다. 정점 수가 버퍼 안인지는 GL 과 같이 부르는 쪽의 몫이다. (버퍼의 밖은 robustBufferAccess 가 막는다)
			unsafe {
				device.cmd_draw(buffer, draw_call.count, draw_call.instance_count, draw_call.first, 0);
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
		let index_buffer = (slice.chunk.buffer, slice.byte_offset as u64, index_format);
		// SAFETY: 위와 같다. 색인의 자리는 256 의 배수다.
		unsafe {
			if self.pass.bound.index_buffer != Some(index_buffer) {
				self.pass.bound.index_buffer = Some(index_buffer);
				let index_type = match index_format {
					IndexFormat::Uint16 => vk::IndexType::UINT16,
					IndexFormat::Uint32 => vk::IndexType::UINT32,
				};
				device.cmd_bind_index_buffer(buffer, index_buffer.0, index_buffer.1, index_type);
				add_count(&self.commands.monitor.command_count, 1);
			}
			device.cmd_draw_indexed(buffer, draw_call.count, draw_call.instance_count, draw_call.first, 0, 0);
		}
	}

	//==============================================================================
	/// 파이프라인 걸기. (배치가 다르면 집합은 모두 다시 건다)
	//==============================================================================
	fn apply_pipeline(&mut self, pipeline: &SelectedPipeline) {
		let buffer = self.commands.open_main();
		let bound = &mut self.pass.bound;
		if bound.layout_index != Some(pipeline.layout.index) {
			bound.layout_index = Some(pipeline.layout.index);
			bound.set_list = [vk::DescriptorSet::null(); SET_COUNT];
		}
		if bound.pipeline != pipeline.pipeline.pipeline {
			bound.pipeline = pipeline.pipeline.pipeline;
			add_count(&self.commands.monitor.command_count, 1);
			// SAFETY: 파이프라인은 장치가 사는 동안 남는다.
			unsafe {
				self.gpu.device.cmd_bind_pipeline(buffer, vk::PipelineBindPoint::GRAPHICS, bound.pipeline);
			}
		}
	}

	//==============================================================================
	/// 뷰포트, 가위, 스텐실 기준값, 섞기 색 걸기.
	//==============================================================================
	fn apply_dynamic_state(&mut self, viewport: [i32; 4], scissor: [u32; 4]) {
		let buffer = self.commands.open_main();
		let device = &self.gpu.device;
		let pass = &mut self.pass;
		let mut command_count = 0;
		// SAFETY: 값만 적는다. 가위는 판 안으로 잘랐다.
		unsafe {
			if pass.bound.viewport != Some(viewport) {
				pass.bound.viewport = Some(viewport);
				let [x, y, width, height] = viewport.map(|length| length as f32);
				device.cmd_set_viewport(buffer, 0, &[vk::Viewport { x, y, width, height, min_depth: 0.0, max_depth: 1.0 }]);
				command_count += 1;
			}
			if pass.bound.scissor != Some(scissor) {
				pass.bound.scissor = Some(scissor);
				device.cmd_set_scissor(buffer, 0, &[to_rect(scissor)]);
				command_count += 1;
			}
			if pass.bound.stencil_reference != Some(pass.stencil_reference) {
				pass.bound.stencil_reference = Some(pass.stencil_reference);
				device.cmd_set_stencil_reference(buffer, vk::StencilFaceFlags::FRONT_AND_BACK, u32::from(pass.stencil_reference));
				command_count += 1;
			}
			if pass.bound.blend_color != Some(pass.blend_color) {
				pass.bound.blend_color = Some(pass.blend_color);
				device.cmd_set_blend_constants(buffer, &pass.blend_color);
				command_count += 1;
			}
		}
		add_count(&self.commands.monitor.command_count, command_count);
	}

	//==============================================================================
	/// 정점 버퍼와 고정 정점 속성 걸기.
	//==============================================================================
	fn apply_vertex_input(&mut self, pipeline: &SelectedPipeline) {
		let buffer = self.commands.open_main();
		let serials = self.commands.read_serials();
		let pass = &mut self.pass;
		let record = pass.vertex_input.and_then(|vertex_input| self.vertex_input_table.get(vertex_input.read_index()));
		let buffer_list = &mut pass.vertex_scratch;
		buffer_list.clear();
		for slot in 0..pipeline.slot_count {
			let choice = record.and_then(|record| record.buffer_list.get(slot)).and_then(|(buffer, byte_offset)| self.buffer_table.get(buffer.read_index()).and_then(|buffer_record| buffer_record.slice.as_ref().map(|slice| (buffer_record, slice, *byte_offset))));
			// 고른 것이 없거나 자리가 버퍼 밖이면 0 으로 읽힌다.
			buffer_list.push(match choice.filter(|(buffer_record, _, byte_offset)| *byte_offset < buffer_record.byte_count) {
				Some((buffer_record, slice, byte_offset)) => {
					buffer_record.last_use_serial.set(serials[0]);
					slice.mark_used(serials[0]);
					(slice.chunk.buffer, (slice.byte_offset + byte_offset) as u64)
				}
				None => {
					(self.zero_slice.chunk.buffer, 0)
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
				buffer_list.push((slice.chunk.buffer, slice.byte_offset as u64));
			}
		}
		if !buffer_list.is_empty() && pass.bound.vertex_buffer_list != *buffer_list {
			let handle_list: [vk::Buffer; MAXIMUM_VERTEX_SLOT_COUNT] = std::array::from_fn(|slot| buffer_list.get(slot).map_or(vk::Buffer::null(), |(buffer, _)| *buffer));
			let offset_list: [u64; MAXIMUM_VERTEX_SLOT_COUNT] = std::array::from_fn(|slot| buffer_list.get(slot).map_or(0, |(_, offset)| *offset));
			let slot_count = buffer_list.len();
			// SAFETY: 버퍼는 이 차례가 끝날 때까지 산다.
			unsafe {
				self.gpu.device.cmd_bind_vertex_buffers(buffer, 0, &handle_list[..slot_count], &offset_list[..slot_count]);
			}
			add_count(&self.commands.monitor.command_count, 1);
			std::mem::swap(&mut pass.bound.vertex_buffer_list, buffer_list);
		}
	}

	//==============================================================================
	/// 프로그램이 읽는 텍스처를 읽을 상태로 옮기고, 깊이 판을 읽으면 읽기만 하는 렌더 패스로 바꾸기. (장벽이 들면 렌더 패스가 닫힌다)
	//==============================================================================
	fn prepare_textures(&mut self, pipeline: &SelectedPipeline) {
		let mut reads_depth_target = false;
		for is_applied in [false, true] {
			let Some(program) = self.program_table.get(pipeline.descriptor.program.read_index()).and_then(|record| record.find_ready()) else {
				return;
			};
			for binding in &program.sampler_list {
				let (texture, _) = self.pass.texture_choice_list.get(binding.unit as usize).copied().unwrap_or((None, None));
				let (resource, selection) = match texture.and_then(|texture| self.texture_table.get(texture.read_index())) {
					Some(record) => {
						(&record.resource, record.sampled_selection)
					}
					None => {
						let resource = &self.empty_textures.find(binding).resource;
						(resource, resource.select_all())
					}
				};
				if is_applied {
					let state = if binding.slots[VERTEX_STAGE].is_some() { ImageState::SampledInVertex } else { ImageState::Sampled };
					self.commands.prepare_use(resource, selection, state);
				}
				else {
					reads_depth_target |= self.pass.depth.as_ref().is_some_and(|pass_attachment| Rc::ptr_eq(&pass_attachment.attachment.resource, resource));
				}
			}
			if !is_applied && reads_depth_target && !self.pass.is_depth_read_only {
				// 비우기는 쓰는 레이아웃에서만 된다. 먼저 열어 비우고 닫는다.
				if self.has_pending_clear() {
					self.open_targets();
				}
				self.commands.suspend_rendering();
				self.pass.is_depth_read_only = true;
			}
		}
	}

	//==============================================================================
	/// 프로그램이 읽는 텍스처와 샘플러 걸기. (묶은 것이 없는 유닛은 GL 처럼 검은 불투명으로 읽는다)
	//==============================================================================
	fn apply_textures(&mut self, pipeline: &SelectedPipeline) -> Result<(), String> {
		let Some(program) = self.program_table.get(pipeline.descriptor.program.read_index()).and_then(|record| record.find_ready()) else {
			return Ok(());
		};
		let buffer = self.commands.open_main();
		let layout = &pipeline.layout;
		for stage in [VERTEX_STAGE, FRAGMENT_STAGE] {
			if layout.samplers[stage].is_empty() {
				continue;
			}
			let choice_list = &mut self.pass.texture_scratch;
			choice_list.clear();
			for (slot, count) in &layout.samplers[stage] {
				for element in 0..*count {
					let Some(binding) = program.sampler_list.iter().find(|binding| binding.slots[stage] == Some(slot + element)) else {
						return Err(format!("Vulkan 장치: 프로그램의 되비추기 자료에 샘플러 {} 의 {} 번 원소가 없습니다.", slot, element));
					};
					let (texture, sampler) = self.pass.texture_choice_list.get(binding.unit as usize).copied().unwrap_or((None, None));
					let (view, is_depth, texture_sampler) = match texture.and_then(|texture| self.texture_table.get(texture.read_index())) {
						Some(record) => {
							(&record.sampled_view, record.resource.is_depth, &record.sampler_state)
						}
						None => {
							let empty_texture = self.empty_textures.find(binding);
							(&empty_texture.view, empty_texture.resource.is_depth, &empty_texture.sampler)
						}
					};
					let sampler_state = sampler.and_then(|sampler| self.sampler_table.get(sampler.read_index())).unwrap_or(texture_sampler);
					choice_list.push(TextureChoice { view: view.view, view_number: view.number, sampler: sampler_state.sampler, sampler_number: sampler_state.number, is_depth });
				}
			}
			let set = self.descriptor_tables.find_texture_set(layout, stage, choice_list, self.commands.get_serial())?;
			let bound_set = &mut self.pass.bound.set_list[read_texture_set(stage)];
			if *bound_set != set {
				*bound_set = set;
				add_count(&self.commands.monitor.command_count, 1);
				// SAFETY: 집합은 이 배치의 것이고, 이 차례가 끝날 때까지 다시 적지 않는다.
				unsafe {
					self.gpu.device.cmd_bind_descriptor_sets(buffer, vk::PipelineBindPoint::GRAPHICS, layout.layout, read_texture_set(stage) as u32, &[set], &[]);
				}
			}
		}
		Ok(())
	}

	//==============================================================================
	/// 유니폼 블록 걸기. (느슨한 유니폼은 바뀐 블록과 이 묶음에서 처음 쓰는 블록만 올린다)
	/// - 버퍼가 블록보다 짧으면 모자란 만큼을 0 으로 채운 사본을 건다. (GL 은 그 자리를 읽은 값을 정하지 않는다)
	///
	/// # 인자
	/// - `pipeline`: 파이프라인.
	/// - `is_named_changed`: 이름 있는 블록도 다시 볼지.
	//==============================================================================
	fn apply_uniform_blocks(&mut self, pipeline: &SelectedPipeline, is_named_changed: bool) -> Result<(), String> {
		let serials = self.commands.read_serials();
		let buffer = self.commands.open_main();
		let pass = &mut self.pass;
		let layout = &pipeline.layout;
		let Some(program) = self.program_table.get_mut(pipeline.descriptor.program.read_index()).and_then(|record| record.find_ready_mut()) else {
			return Ok(());
		};
		for stage in [VERTEX_STAGE, FRAGMENT_STAGE] {
			if layout.blocks[stage].is_empty() {
				continue;
			}
			let choice_list = &mut pass.block_choices[stage];
			choice_list.resize(layout.blocks[stage].len(), BlockChoice::EMPTY);
			for (slot, block_choice) in layout.blocks[stage].iter().zip(choice_list.iter_mut()) {
				match slot.source {
					BlockSource::Loose => {
						if let Some(block) = &mut program.loose_block_list[stage] {
							*block_choice = choose_slice(block.find_slice(serials[0], |bytes| self.buffers.transient.upload(bytes, serials).unwrap_or_else(|error| panic!("{}", error))), 0);
						}
					}
					BlockSource::Named(_) if !is_named_changed => {
					}
					BlockSource::Named(index) => {
						let block = &program.block_list[index];
						let choice = pass.uniform_buffer_list.get(block.block_binding as usize).copied().flatten();
						let record = choice.and_then(|(buffer, byte_range)| self.buffer_table.get(buffer.read_index()).map(|record| (record, byte_range.map_or(0, |(byte_offset, _)| byte_offset))));
						*block_choice = match record.and_then(|(record, byte_offset)| record.slice.as_ref().map(|slice| (record, slice, byte_offset))) {
							Some((record, slice, byte_offset)) if byte_offset + block.byte_count as usize <= record.byte_count.max(slice.capacity) => {
								record.last_use_serial.set(serials[0]);
								slice.mark_used(serials[0]);
								choose_slice(slice, byte_offset)
							}
							Some((record, slice, byte_offset)) => {
								assert!(!slice.chunk.is_static(), "GraphicsDevice::set_uniform_buffer: 유니폼 블록 {} 바이트보다 짧은 버퍼를 걸었습니다. (버퍼 {} 바이트, 자리 {})", block.byte_count, record.byte_count, byte_offset);
								let mut bytes = slice.read(record.byte_count).get(byte_offset..).unwrap_or_default().to_vec();
								bytes.resize(block.byte_count as usize, 0);
								choose_slice(&self.buffers.transient.upload(&bytes, serials)?, 0)
							}
							None => {
								choose_slice(&self.zero_slice, 0)
							}
						};
					}
				}
			}
			let set_index = read_block_set(stage);
			let bound_list = &mut pass.bound.block_choices[stage];
			let bound_set = &mut pass.bound.set_list[set_index];
			if *bound_set != vk::DescriptorSet::null() && bound_list == choice_list {
				continue;
			}
			// 버퍼가 그대로고 자리만 바뀌었으면 집합도 그대로다.
			let is_same_set = *bound_set != vk::DescriptorSet::null() && layout.is_dynamic && bound_list.iter().map(|choice| choice.number).eq(choice_list.iter().map(|choice| choice.number));
			if !is_same_set {
				*bound_set = self.descriptor_tables.find_block_set(layout, stage, choice_list, serials[0])?;
			}
			bound_list.clone_from(choice_list);
			let mut offset_scratch = [0u32; MAXIMUM_BLOCK_COUNT];
			let offset_list = if layout.is_dynamic { &mut offset_scratch[..choice_list.len()] } else { &mut offset_scratch[..0] };
			for (offset, choice) in offset_list.iter_mut().zip(choice_list.iter()) {
				*offset = choice.byte_offset;
			}
			add_count(&self.commands.monitor.command_count, 1);
			// SAFETY: 집합은 이 배치의 것이고, 버퍼는 이 차례가 끝날 때까지 산다. 자리는 블록까지 버퍼 안이다.
			unsafe {
				self.gpu.device.cmd_bind_descriptor_sets(buffer, vk::PipelineBindPoint::GRAPHICS, layout.layout, set_index as u32, &[*bound_set], offset_list);
			}
		}
		Ok(())
	}

	//==============================================================================
	/// 패스 가운데에 네모 비우기.
	/// - 채널을 모두 쓰면 vkCmdClearAttachments 로, 일부만 쓰면 그 색 판 하나만 여는 렌더 패스에서 네모를 그린다. 스텐실의 마스크도 같다.
	//==============================================================================
	pub(crate) fn clear_pass_rect(&mut self, rect: [i32; 4], colors: &[Option<[f32; 4]>], color_write: [bool; 4], depth: Option<f32>, stencil: Option<(u8, u8)>) {
		self.pass.expect_open("clear_rect");
		let Some(clipped_rect) = clip_rect(rect, self.pass.size) else {
			return;
		};
		let color_list: Vec<(usize, TargetAttachment, [f32; 4])> = colors.iter().take(MAXIMUM_COLOR_ATTACHMENT_COUNT).enumerate().filter_map(|(index, color)| self.pass.color_list[index].as_ref().zip(*color).map(|(pass_attachment, color)| (index, pass_attachment.attachment.clone(), color))).collect();
		let depth_attachment = self.pass.depth.as_ref().map(|pass_attachment| pass_attachment.attachment.clone());
		let has_stencil = depth_attachment.as_ref().is_some_and(|attachment| attachment.format.has_stencil());
		let depth = depth.filter(|_| depth_attachment.is_some());
		let stencil = stencil.filter(|(_, write_mask)| has_stencil && *write_mask != 0);
		if color_list.is_empty() && depth.is_none() && stencil.is_none() || color_write == [false; 4] && depth.is_none() && stencil.is_none() {
			return;
		}
		if depth.is_some() || stencil.is_some() {
			// 앞 그리기가 깊이를 읽느라 읽기만 하는 레이아웃일 수 있다. 다음 그리기가 필요하면 되돌린다.
			if std::mem::take(&mut self.pass.is_depth_read_only) {
				self.commands.suspend_rendering();
			}
		}
		self.open_targets();
		let mut clear_list: Vec<vk::ClearAttachment> = Vec::new();
		let mut quad_list: Vec<(TargetAttachment, Quad)> = Vec::new();
		let [left, bottom, width, height] = clipped_rect.map(|length| length as f32);
		let target_rect = [left, bottom, left + width, bottom + height];
		for (index, attachment, color) in color_list {
			if color_write == [true; 4] {
				clear_list.push(vk::ClearAttachment { aspect_mask: vk::ImageAspectFlags::COLOR, color_attachment: index as u32, clear_value: vk::ClearValue { color: read_clear_color(attachment.format, color) } });
				continue;
			}
			let mut target = TargetSignature { sample_count: attachment.sample_count as u8, ..TargetSignature::EMPTY };
			target.colors[0] = Some(attachment.format);
			let kind = if attachment.format.is_integer() { QuadKind::ClearInteger } else { QuadKind::ClearFloat };
			let clear_color = if is_alpha_ignored(attachment.format) { [color[0], color[1], color[2], 1.0] } else { color };
			let quad = Quad { target_rect, clear_color, color_write, ..Quad::new(kind, target, attachment.size) };
			quad_list.push((attachment, quad));
		}
		if let Some(attachment) = depth_attachment {
			let mut aspects = vk::ImageAspectFlags::empty();
			if depth.is_some() {
				aspects |= vk::ImageAspectFlags::DEPTH;
			}
			if stencil.is_some_and(|(_, write_mask)| write_mask == u8::MAX) {
				aspects |= vk::ImageAspectFlags::STENCIL;
			}
			if !aspects.is_empty() {
				clear_list.push(vk::ClearAttachment { aspect_mask: aspects, color_attachment: 0, clear_value: vk::ClearValue { depth_stencil: vk::ClearDepthStencilValue { depth: depth.unwrap_or(0.0).clamp(0.0, 1.0), stencil: stencil.map_or(0, |(value, _)| u32::from(value)) } } });
			}
			if let Some((stencil_reference, stencil_write_mask)) = stencil.filter(|(_, write_mask)| *write_mask != u8::MAX) {
				let target = TargetSignature { sample_count: attachment.sample_count as u8, depth_stencil: Some(attachment.format), ..TargetSignature::EMPTY };
				let quad = Quad { target_rect, stencil_reference, stencil_write_mask, ..Quad::new(QuadKind::ClearStencil, target, attachment.size) };
				quad_list.push((attachment, quad));
			}
		}
		if !clear_list.is_empty() {
			let buffer = self.commands.open_main();
			let clear_rect = vk::ClearRect { rect: to_rect(clipped_rect), base_array_layer: 0, layer_count: 1 };
			add_count(&self.commands.monitor.command_count, 1);
			// SAFETY: 렌더 패스가 열려 있고, 네모는 판 안이다.
			unsafe {
				self.gpu.device.cmd_clear_attachments(buffer, &clear_list, &[clear_rect]);
			}
		}
		for (attachment, quad) in quad_list {
			self.draw_quad(&attachment, &quad, None).unwrap_or_else(|error| panic!("{}", error));
		}
	}

	//==============================================================================
	/// 한 장만 붙인 렌더 패스를 열고 네모 그리기. (같은 장에 이어 그리면 열린 것을 그대로 쓴다)
	/// - 판에 붙일 수 없게 지은 텍스처면 임시 판에 그려 옮긴다.
	///
	/// # 인자
	/// - `attachment`: 그릴 장.
	/// - `quad`: 네모.
	/// - `source`: 원본의 보기와 선형으로 거르는지. (읽는 상태로 옮긴 것)
	//==============================================================================
	pub(crate) fn draw_quad(&mut self, attachment: &TargetAttachment, quad: &Quad, source: Option<(&Rc<ImageView>, bool)>) -> Result<(), String> {
		let is_depth = attachment.format.is_depth();
		let Some(view) = &attachment.view else {
			let scratch = self.create_scratch(attachment.format, attachment.size)?;
			self.copy_whole(attachment, &scratch);
			self.draw_quad(&scratch, quad, source)?;
			self.copy_whole(&scratch, attachment);
			return Ok(());
		};
		self.commands.prepare_use(&attachment.resource, attachment.select(), ImageState::Target);
		let is_open = self.quad_rendering.is_some_and(|(render_generation, number)| number == view.number && self.commands.is_rendering_as(render_generation));
		if !is_open {
			let color_view_list = if is_depth { [None] } else { [Some(view)] };
			let mut plan = RenderPassPlan { window_format: quad.window_format, ..RenderPassPlan::new(quad.target) };
			if quad.window_format.is_some() {
				plan.colors[0] = LoadKind::Discard;
			}
			let render_generation = begin_render_pass(&mut self.commands, &self.shader_builder, &mut self.framebuffers, &plan, quad.size, &color_view_list, is_depth.then_some(view), &[])?;
			self.quad_rendering = Some((render_generation, view.number));
		}
		let is_linear = source.is_some_and(|(_, is_linear)| is_linear);
		let sampler = self.builder.find_sampler(&SamplerDescriptor::new(is_linear, MipmapFilter::None, WrapMode::ClampToEdge))?;
		let is_depth_source = matches!(quad.kind, QuadKind::Depth | QuadKind::MultisampleDepth | QuadKind::StencilBit | QuadKind::MultisampleStencilBit);
		self.quads.draw(&mut self.commands, &mut self.descriptor_tables, quad, source.map(|(view, _)| (view, &*sampler, is_depth_source)))
	}
}

//==============================================================================
/// 렌더 패스 하나 열기.
///
/// # 인자
/// - `commands`: 명령의 흐름.
/// - `shader_builder`: 렌더 패스를 든 것.
/// - `framebuffers`: 프레임버퍼의 기억.
/// - `plan`: 렌더 패스의 꼴.
/// - `size`: 판의 크기.
/// - `color_view_list`: 색 판의 보기. (자리마다)
/// - `depth_view`: 깊이 판의 보기.
/// - `clear_list`: 붙은 것마다 비우는 값. (붙은 차례)
///
/// # 돌려줌
/// 연 번호. (CommandStream::is_rendering_as)
//==============================================================================
#[allow(clippy::too_many_arguments)]
fn begin_render_pass(commands: &mut CommandStream, shader_builder: &ShaderBuilder, framebuffers: &mut FramebufferTable, plan: &RenderPassPlan, size: [u32; 2], color_view_list: &[Option<&Rc<ImageView>>], depth_view: Option<&Rc<ImageView>>, clear_list: &[vk::ClearValue]) -> Result<u64, String> {
	let render_pass = shader_builder.get_backend().render_passes.find(plan)?;
	let framebuffer = framebuffers.find(render_pass, &plan.target, size, color_view_list, depth_view, commands.get_serial())?;
	let render_area = vk::Rect2D { offset: vk::Offset2D::default(), extent: vk::Extent2D { width: size[0], height: size[1] } };
	Ok(commands.begin_rendering(&vk::RenderPassBeginInfo::default().render_pass(render_pass).framebuffer(framebuffer).render_area(render_area).clear_values(clear_list)))
}

//==============================================================================
/// 버퍼의 자리를 유니폼 블록에 걸 것으로.
//==============================================================================
fn choose_slice(slice: &BufferSlice, byte_offset: usize) -> BlockChoice {
	BlockChoice { buffer: slice.chunk.buffer, number: slice.chunk.number, byte_offset: (slice.byte_offset + byte_offset) as u32 }
}

//==============================================================================
/// 왼쪽, 아래, 가로, 세로를 Vulkan 의 네모로.
//==============================================================================
const fn to_rect(rect: [u32; 4]) -> vk::Rect2D {
	vk::Rect2D { offset: vk::Offset2D { x: rect[0] as i32, y: rect[1] as i32 }, extent: vk::Extent2D { width: rect[2], height: rect[3] } }
}

//==============================================================================
/// 비우는 색. (세 채널 판은 알파가 늘 1 이다, 정수 판은 정수로 바꾼다)
//==============================================================================
fn read_clear_color(format: TextureFormat, color: [f32; 4]) -> vk::ClearColorValue {
	if format.is_integer() {
		return vk::ClearColorValue { uint32: color.map(|value| value as u32) };
	}
	vk::ClearColorValue { float32: if is_alpha_ignored(format) { [color[0], color[1], color[2], 1.0] } else { color } }
}
