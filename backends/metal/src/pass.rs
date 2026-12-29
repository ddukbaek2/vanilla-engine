//==============================================================================
//! 패스와 그리기.
//! - 패스 하나가 그리기 명령 묶음(MTLRenderCommandEncoder) 하나다. 처음 그리거나 네모를 비울 때 열고, 아무것도 그리지 않은 패스는 비울 것이 있을 때만 닫으면서 연다.
//! - 남기고 버리는 것(storeAction)은 열 때 정하지 않고(Unknown) 닫을 때 정한다. 멀티샘플을 푸는 것이 닫는 순간에 오고(resolve_target), 도중에 끊어야 할 때(suspend)는 모두 남겨야 하기 때문이다.
//! - 풀 텍스처는 열 때 걸어야 하고, 걸었으면 닫을 때 반드시 풀어야 한다. (검사 층이 멈춘다) 엔진이 풀지는 닫을 때에야 알므로 엔진의 판을 바로 걸지 않는다. 그 판이 앞서 푼 것(resolve_habit)만 임시 자리에 풀고, 청이 오면 그 자리에서 엔진의 판으로 옮긴다.
//!   화면은 엔진이 풀라고 하지 않는다. 장치가 앞 프레임을 보고 닫을 때 풀 패스만 고른다. (copy.rs 의 ScreenResolves)
//!   처음이거나 앞서와 다른 것을 풀라고 하면 남기고 닫은 뒤 따로 푼다. (1440p 표본 넷에서 GPU 시간이 따로 0.93 ms, 임시 자리 0.43 ms, 바로 0.22 ms 였다)
//! - 렌더 판의 첫 행은 GL 의 아래이고, 화면의 첫 행은 위다. 화면은 높이가 음수인 뷰포트로 한 번 더 뒤집어 그린다. 창에 그대로 옮겨 낼 수 있고, 무엇보다 화소를 덮는 규칙이 맥의 OpenGL 창과 같아진다.
//!   화면도 첫 행을 아래로 그려 넘길 때 돌리면, 표본의 자리와 딱 겹친 모서리에서 어느 쪽을 덮는지가 위아래로 갈린다. (2D 예제의 그림 30 장 가운데 12 장에서 화소 1 ~ 387 개가 표본 하나만큼 달랐고, 이렇게 그리면 1 을 넘게 다른 화소가 없다)
//!   그래서 화면에서는 가위와 비우기의 네모, 앞면의 방향, y 의 방향을 읽는 조각 셰이더(굽는 도구가 더한 함수 상수, shaderpack.rs), 읽기와 옮기기(copy.rs)를 뒤집는다.
//! - 끊기(suspend)는 셋뿐이다: 이 묶음에서 앞선 패스가 쓴 텍스처를 패스 가운데에 고칠 때, 패스 가운데에 GPU 시간을 재기 시작하거나 끝낼 때, 깊이 판이 없는 판에 깊이를 쓰는 셰이더가 처음 올 때. 끊은 패스는 다음 그리기에서 이어서(Load) 연다.
//! - 엔진이 고른 것(고른 값)과 명령 묶음에 걸린 것(BoundState)을 따로 들고, 그리기 앞에 바뀐 갈래만 맞춰 건다. 버퍼의 자리가 바뀌거나 샘플러를 고치면 그 갈래를 바뀌었다고 적는다.
//==============================================================================
use crate::commands::ScreenTail;
use crate::device::{DeviceState, ResolveSet};
use crate::memory::BufferSlice;
use crate::pipeline::{SelectedPipeline, FIRST_VERTEX_BUFFER_INDEX, PLACEHOLDER_DEPTH_FORMAT};
use crate::program::MetalShaders;
use crate::texture::{MetalTexture, TargetAttachment};
use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSString;
use objc2_metal::{MTLBuffer, MTLClearColor, MTLCommandBuffer, MTLCommandEncoder, MTLCullMode, MTLIndexType, MTLLoadAction, MTLMultisampleDepthResolveFilter, MTLMultisampleStencilResolveFilter, MTLRenderCommandEncoder, MTLRenderPassAttachmentDescriptor, MTLRenderPassDescriptor, MTLSamplerState, MTLScissorRect, MTLStoreAction, MTLTexture, MTLViewport, MTLWinding};
use std::ptr::NonNull;
use std::sync::Arc;
use std::time::Instant;
use vanilla::graphicsdevice::shaderpack::{FRAGMENT_STAGE, MSL_SCREEN_HEIGHT_BINDING, VERTEX_STAGE};
use vanilla::graphicsdevice::*;
use vanilla_backendshared::{is_alpha_ignored, log_build, VertexLayout, CONSTANT_ATTRIBUTE_COUNT};

/// 그리기 명령을 적는 것.
pub(crate) type MetalRenderEncoder = Retained<ProtocolObject<dyn MTLRenderCommandEncoder>>;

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

/// 버퍼를 거는 번호의 수.
const BUFFER_INDEX_COUNT: usize = 31;
/// 텍스처를 거는 번호의 수. (한 단계가 읽는 샘플러의 한도)
const TEXTURE_INDEX_COUNT: usize = 16;

/// 유닛에 고른 텍스처와 따로 고른 샘플러.
type TextureChoice = (Option<TextureHandle>, Option<SamplerHandle>);
/// 유니폼 블록에 고른 버퍼와 구간.
type UniformBufferChoice = (BufferHandle, Option<(usize, usize)>);

/// 명령 묶음에 걸린 것. (주소로만 견준다, 걸린 것은 명령 버퍼가 붙들고 있어 주소가 다시 쓰이지 않는다)
struct BoundState {
	pipeline: Option<Arc<SelectedPipeline>>,
	/// 단계마다 번호마다의 버퍼와 시작 자리.
	buffer_table: [[(*const ProtocolObject<dyn MTLBuffer>, usize); BUFFER_INDEX_COUNT]; 2],
	texture_table: [[*const ProtocolObject<dyn MTLTexture>; TEXTURE_INDEX_COUNT]; 2],
	sampler_table: [[*const ProtocolObject<dyn MTLSamplerState>; TEXTURE_INDEX_COUNT]; 2],
	viewport: Option<[i32; 4]>,
	scissor: Option<[u32; 4]>,
	stencil_reference: u8,
	blend_color: [f32; 4],
	/// 화면의 높이를 걸었는지.
	has_screen_height: bool,
}

impl BoundState {
	//==============================================================================
	/// 새 명령 묶음에 걸린 것. (비어 있고 스텐실 기준값과 섞기 색은 0 이다)
	//==============================================================================
	fn new() -> BoundState {
		BoundState {
			pipeline: None,
			buffer_table: [[(std::ptr::null(), 0); BUFFER_INDEX_COUNT]; 2],
			texture_table: [[std::ptr::null(); TEXTURE_INDEX_COUNT]; 2],
			sampler_table: [[std::ptr::null(); TEXTURE_INDEX_COUNT]; 2],
			viewport: None,
			scissor: None,
			stencil_reference: 0,
			blend_color: [0.0; 4],
			has_screen_height: false,
		}
	}

	//==============================================================================
	/// 버퍼 걸기. (같은 버퍼면 시작 자리만 옮긴다)
	//==============================================================================
	#[inline]
	fn set_buffer(&mut self, encoder: &MetalRenderEncoder, stage: usize, index: u32, slice: &BufferSlice, byte_offset: usize) {
		let buffer: &ProtocolObject<dyn MTLBuffer> = &slice.chunk.buffer;
		let byte_offset = slice.byte_offset + byte_offset;
		let bound = &mut self.buffer_table[stage][index as usize];
		if std::ptr::eq(bound.0, buffer) {
			if bound.1 != byte_offset {
				bound.1 = byte_offset;
				// SAFETY: 번호는 31 아래이고 그 번호에 버퍼가 걸려 있다.
				unsafe {
					if stage == VERTEX_STAGE {
						encoder.setVertexBufferOffset_atIndex(byte_offset, index as usize);
					}
					else {
						encoder.setFragmentBufferOffset_atIndex(byte_offset, index as usize);
					}
				}
			}
			return;
		}
		*bound = (buffer, byte_offset);
		// SAFETY: 번호는 31 아래이고 자리는 버퍼 안이다. GPU 가 다 읽을 때까지 그 자리에 다시 쓰지 않는다.
		unsafe {
			if stage == VERTEX_STAGE {
				encoder.setVertexBuffer_offset_atIndex(Some(buffer), byte_offset, index as usize);
			}
			else {
				encoder.setFragmentBuffer_offset_atIndex(Some(buffer), byte_offset, index as usize);
			}
		}
	}

	//==============================================================================
	/// 텍스처와 샘플러 걸기.
	//==============================================================================
	#[inline]
	fn set_texture(&mut self, encoder: &MetalRenderEncoder, stage: usize, index: u32, texture: &ProtocolObject<dyn MTLTexture>, sampler: &ProtocolObject<dyn MTLSamplerState>) {
		let slot = index as usize;
		// SAFETY: 번호는 16 아래다. 텍스처에 쓰는 일은 앞단과 이 장치가 그리기와 겹치지 않게 나눈다.
		unsafe {
			if !std::ptr::eq(self.texture_table[stage][slot], texture) {
				self.texture_table[stage][slot] = texture;
				if stage == VERTEX_STAGE {
					encoder.setVertexTexture_atIndex(Some(texture), slot);
				}
				else {
					encoder.setFragmentTexture_atIndex(Some(texture), slot);
				}
			}
			if !std::ptr::eq(self.sampler_table[stage][slot], sampler) {
				self.sampler_table[stage][slot] = sampler;
				if stage == VERTEX_STAGE {
					encoder.setVertexSamplerState_atIndex(Some(sampler), slot);
				}
				else {
					encoder.setFragmentSamplerState_atIndex(Some(sampler), slot);
				}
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
	/// 닫으면서 풀어 둘 임시 자리.
	resolve: Option<TargetAttachment>,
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
	/// 임시 자리를 걸고 연 것.
	resolve_set: ResolveSet,
	clear_depth: f32,
	clear_stencil: u8,
	/// 깊이를 쓰는 셰이더 때문에 붙인 버리는 깊이 판.
	placeholder_depth: Option<MetalTexture>,
	pub(crate) signature: TargetSignature,
	pub(crate) size: [u32; 2],
	/// 명령 묶음을 연 적이 있는지. (다시 열면 이어 그린다)
	is_started: bool,
	encoder: Option<MetalRenderEncoder>,
	bound: BoundState,
	/// 다음 그리기 앞에 맞춰 볼 갈래. (CHANGED_*)
	pub(crate) changed_mask: u32,
	pipeline: Option<Arc<SelectedPipeline>>,
	vertex_input: Option<VertexInputHandle>,
	texture_choice_list: Vec<TextureChoice>,
	uniform_buffer_list: Vec<Option<UniformBufferChoice>>,
	constant_attribute_list: [[f32; 4]; CONSTANT_ATTRIBUTE_COUNT],
	/// 고정 정점 속성을 올린 자리와 그 차례와 내용. (구운 자리의 차례로 놓은 것)
	constant_attribute_slice: Option<(BufferSlice, u64, [[f32; 4]; CONSTANT_ATTRIBUTE_COUNT])>,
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
			resolve_set: ResolveSet::default(),
			clear_depth: 1.0,
			clear_stencil: 0,
			placeholder_depth: None,
			signature: TargetSignature::EMPTY,
			size: [0, 0],
			is_started: false,
			encoder: None,
			bound: BoundState::new(),
			changed_mask: 0,
			pipeline: None,
			vertex_input: None,
			texture_choice_list: Vec::new(),
			uniform_buffer_list: Vec::new(),
			constant_attribute_list: [[0.0, 0.0, 0.0, 1.0]; CONSTANT_ATTRIBUTE_COUNT],
			constant_attribute_slice: None,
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
	/// 명령 묶음이 열려 있는지. (패스가 열려 있어도 아직 그리지 않았거나 끊었으면 거짓)
	//==============================================================================
	pub(crate) fn has_encoder(&self) -> bool {
		self.encoder.is_some()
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
/// 열 때 하는 일.
//==============================================================================
fn read_load_action(load_action: LoadAction) -> MTLLoadAction {
	match load_action {
		LoadAction::Load => MTLLoadAction::Load,
		LoadAction::Clear => MTLLoadAction::Clear,
		LoadAction::Discard => MTLLoadAction::DontCare,
	}
}

//==============================================================================
/// 붙은 것을 패스의 서술자에 적기. (남기는 일은 닫을 때 정한다)
///
/// # 인자
/// - `is_resolved`: 임시 자리를 거는지.
//==============================================================================
fn describe_attachment(descriptor: &MTLRenderPassAttachmentDescriptor, pass_attachment: &PassAttachment, load_action: LoadAction, is_resolved: bool) {
	let attachment = &pass_attachment.attachment;
	descriptor.setTexture(Some(&attachment.texture));
	descriptor.setLevel(attachment.level as usize);
	descriptor.setSlice(attachment.slice as usize);
	descriptor.setDepthPlane(attachment.depth_plane as usize);
	descriptor.setLoadAction(read_load_action(load_action));
	descriptor.setStoreAction(MTLStoreAction::Unknown);
	if let Some(resolve) = pass_attachment.resolve.as_ref().filter(|_| is_resolved) {
		descriptor.setResolveTexture(Some(&resolve.texture));
	}
}

//==============================================================================
/// 닫을 때 하는 일.
///
/// # 인자
/// - `is_stored`: 남기는지.
/// - `is_resolved`: 푸는지.
//==============================================================================
fn read_store_action(is_stored: bool, is_resolved: bool) -> MTLStoreAction {
	match (is_stored, is_resolved) {
		(true, true) => MTLStoreAction::StoreAndMultisampleResolve,
		(false, true) => MTLStoreAction::MultisampleResolve,
		(true, false) => MTLStoreAction::Store,
		(false, false) => MTLStoreAction::DontCare,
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
/// - 화면의 내용은 앞 프레임의 것이 남지 않는다. (GraphicsDevice::begin_frame) 앞 프레임의 끝에서 버린 표본과 깊이를 메모리에서 읽어 들이지 않고, 게임이 비우지 않은 자리에 쓰레기가 보이지 않게 한다.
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
/// 판 안의 네모를 위아래로 뒤집기. (왼쪽, 아래, 가로, 세로 를 왼쪽, 위, 가로, 세로 로, 거꾸로도 같다)
//==============================================================================
pub(crate) fn flip_clipped_rect([left, bottom, width, height]: [u32; 4], target_height: u32) -> [u32; 4] {
	[left, target_height - bottom - height, width, height]
}

impl DeviceState {
	//==============================================================================
	/// 패스 열기. (고른 것을 비우고, 명령 묶음은 처음 그릴 때 연다)
	//==============================================================================
	pub(crate) fn open_pass(&mut self, descriptor: &PassDescriptor) {
		let cleared_descriptor;
		let descriptor = if descriptor.target.is_none() && !self.is_screen_changed {
			cleared_descriptor = clear_first_screen_pass(descriptor);
			&cleared_descriptor
		}
		else {
			descriptor
		};
		self.is_screen_changed |= descriptor.target.is_none();
		assert!(!self.pass.is_open, "GraphicsDevice::begin_pass: '{}' 앞의 패스가 열려 있습니다. end_pass 로 닫고 부릅니다.", descriptor.label);
		let target = self.find_target(descriptor.target).unwrap_or_else(|| panic!("GraphicsDevice::begin_pass: '{}' 의 판 {:?} 을 모릅니다. 지웠거나 화면이 없는 프레임입니다.", descriptor.label, descriptor.target));
		let resolve_set = if descriptor.target.is_some() || self.screen_resolves.open_pass() { target.resolve_habit } else { ResolveSet::default() };
		let has_placeholder_depth = target.has_placeholder_depth;
		let find_resolve = |index: usize| target.resolve_scratch_list.get(index).cloned().flatten();
		let pass = &mut self.pass;
		pass.resolve_set = resolve_set;
		for (index, slot) in pass.color_list.iter_mut().enumerate() {
			*slot = target.color_list.get(index).cloned().flatten().map(|attachment| {
				PassAttachment { attachment, load_action: descriptor.color_actions[index].0, store_action: descriptor.color_actions[index].1, resolve: find_resolve(index) }
			});
		}
		pass.depth = target.depth_stencil.clone().map(|attachment| {
			PassAttachment { attachment, load_action: descriptor.depth_actions.0, store_action: descriptor.depth_actions.1, resolve: find_resolve(MAXIMUM_COLOR_ATTACHMENT_COUNT) }
		});
		pass.is_open = true;
		pass.label.clear();
		pass.label.push_str(descriptor.label);
		pass.target = descriptor.target;
		pass.clear_color_list = descriptor.clear_colors;
		pass.stencil_actions = descriptor.stencil_actions;
		pass.clear_depth = descriptor.clear_depth;
		pass.clear_stencil = descriptor.clear_stencil;
		pass.placeholder_depth = None;
		pass.signature = target.signature;
		pass.size = target.size;
		pass.is_started = false;
		pass.encoder = None;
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
		if has_placeholder_depth {
			self.attach_placeholder_depth();
		}
	}

	//==============================================================================
	/// 깊이 판이 없는 패스에 버리는 깊이 판 붙이기. (깊이를 쓰는 셰이더의 파이프라인은 깊이 판이 있어야 지어진다)
	/// - 타일 메모리에만 있는 판(Memoryless)이라 메모리를 쓰지 않는다. 깊이 시험은 끈 채다.
	//==============================================================================
	fn attach_placeholder_depth(&mut self) {
		if self.pass.placeholder_depth.is_some() {
			return;
		}
		self.suspend_pass();
		let sample_count = u32::from(self.pass.signature.sample_count);
		let texture = self.find_placeholder_depth(self.pass.size, sample_count).unwrap_or_else(|error| panic!("{}", error));
		self.pass.placeholder_depth = Some(texture);
		self.pass.signature.depth_stencil = Some(PLACEHOLDER_DEPTH_FORMAT);
		if let Some(record) = self.pass.target.and_then(|target| self.target_table.get_mut(target.read_index())) {
			record.has_placeholder_depth = true;
		}
	}

	//==============================================================================
	/// 명령 묶음 열기. (이미 열려 있으면 하는 일이 없다)
	//==============================================================================
	fn open_encoder(&mut self) {
		if self.pass.encoder.is_some() {
			return;
		}
		autoreleasepool(|_| {
			let descriptor = MTLRenderPassDescriptor::new();
			let is_resumed = self.pass.is_started;
			let read_action = |load_action: LoadAction| if is_resumed { LoadAction::Load } else { load_action };
			let serial = self.commands.get_serial();
			for (index, pass_attachment) in self.pass.color_list.iter().enumerate() {
				let Some(pass_attachment) = pass_attachment else {
					continue;
				};
				// SAFETY: 색 판의 번호는 0 ~ 7 이다.
				let attachment_descriptor = unsafe { descriptor.colorAttachments().objectAtIndexedSubscript(index) };
				describe_attachment(&attachment_descriptor, pass_attachment, read_action(pass_attachment.load_action), self.pass.resolve_set.color_mask & 1 << index != 0);
				let [red, green, blue, alpha] = self.pass.clear_color_list[index].map(f64::from);
				attachment_descriptor.setClearColor(MTLClearColor { red, green, blue, alpha: if is_alpha_ignored(pass_attachment.attachment.format) { 1.0 } else { alpha } });
				self.mark_attachment_used(pass_attachment, serial);
			}
			if let Some(pass_attachment) = &self.pass.depth {
				let depth_descriptor = descriptor.depthAttachment();
				describe_attachment(&depth_descriptor, pass_attachment, read_action(pass_attachment.load_action), self.pass.resolve_set.is_depth);
				depth_descriptor.setClearDepth(f64::from(self.pass.clear_depth.clamp(0.0, 1.0)));
				depth_descriptor.setDepthResolveFilter(MTLMultisampleDepthResolveFilter::Sample0);
				if pass_attachment.attachment.format.has_stencil() {
					let stencil_descriptor = descriptor.stencilAttachment();
					describe_attachment(&stencil_descriptor, pass_attachment, read_action(self.pass.stencil_actions.0), self.pass.resolve_set.is_stencil);
					stencil_descriptor.setClearStencil(u32::from(self.pass.clear_stencil));
					stencil_descriptor.setStencilResolveFilter(MTLMultisampleStencilResolveFilter::Sample0);
				}
				self.mark_attachment_used(pass_attachment, serial);
			}
			if let Some(texture) = &self.pass.placeholder_depth {
				let depth_descriptor = descriptor.depthAttachment();
				depth_descriptor.setTexture(Some(texture));
				depth_descriptor.setLoadAction(MTLLoadAction::DontCare);
				depth_descriptor.setStoreAction(MTLStoreAction::DontCare);
			}
			let encoder = self.commands.open_main().renderCommandEncoderWithDescriptor(&descriptor).expect("열린 명령 버퍼는 그리기 명령을 받는다");
			encoder.setLabel(Some(&NSString::from_str(&self.pass.label)));
			self.pass.encoder = Some(encoder);
		});
		self.pass.bound = BoundState::new();
		self.pass.changed_mask = u32::MAX;
		self.pass.is_started = true;
	}

	//==============================================================================
	/// 붙은 텍스처를 이 묶음에서 쓴다고 적기.
	//==============================================================================
	fn mark_attachment_used(&self, pass_attachment: &PassAttachment, serial: u64) {
		if let Some(record) = pass_attachment.attachment.handle.and_then(|handle| self.texture_table.get(handle.read_index())) {
			record.last_use_serial.set(serial);
		}
	}

	//==============================================================================
	/// 명령 묶음 닫기. (임시 자리를 건 것은 늘 푼다)
	///
	/// # 인자
	/// - `resolve`: 엔진이 풀라고 한 것. (None 이면 풀라고 하지 않았다, 임시 자리를 걸지 않은 것은 뒤에 따로 풀 수 있게 남긴다)
	/// - `is_suspended`: 다시 열 것인지. (버리라고 한 것도 남긴다)
	//==============================================================================
	fn close_encoder(&mut self, resolve: Option<&ResolveDescriptor>, is_suspended: bool) {
		let Some(encoder) = self.pass.encoder.take() else {
			return;
		};
		let is_source_discarded = resolve.is_some_and(|resolve| resolve.is_source_discarded);
		let read_action = |store_action: StoreAction, is_attached: bool, is_requested: bool| {
			let is_stored = if is_requested { !is_attached || store_action == StoreAction::Store && !is_source_discarded } else { store_action == StoreAction::Store };
			read_store_action(is_suspended || is_stored, is_attached)
		};
		let resolve_set = self.pass.resolve_set;
		for (index, pass_attachment) in self.pass.color_list.iter().enumerate() {
			if let Some(pass_attachment) = pass_attachment {
				let is_requested = resolve.is_some_and(|resolve| resolve.color_attachment_mask & 1 << index != 0);
				// SAFETY: 이 번호의 색 판이 붙어 있고 남기는 일을 정하지 않은 채 열었다.
				unsafe {
					encoder.setColorStoreAction_atIndex(read_action(pass_attachment.store_action, resolve_set.color_mask & 1 << index != 0, is_requested), index);
				}
			}
		}
		if let Some(pass_attachment) = &self.pass.depth {
			encoder.setDepthStoreAction(read_action(pass_attachment.store_action, resolve_set.is_depth, resolve.is_some_and(|resolve| resolve.is_depth)));
			if pass_attachment.attachment.format.has_stencil() {
				encoder.setStencilStoreAction(read_action(self.pass.stencil_actions.1, resolve_set.is_stencil, resolve.is_some_and(|resolve| resolve.is_stencil)));
			}
		}
		encoder.endEncoding();
	}

	//==============================================================================
	/// 열린 명령 묶음 끊기. (모두 남기고, 다음 그리기에서 이어 연다)
	//==============================================================================
	pub(crate) fn suspend_pass(&mut self) {
		self.close_encoder(None, true);
	}

	//==============================================================================
	/// 패스 닫기.
	//==============================================================================
	pub(crate) fn close_pass(&mut self) {
		self.pass.expect_open("end_pass");
		if !self.pass.is_started && self.has_pending_clear() {
			self.open_encoder();
		}
		if self.pass.target.is_none() {
			self.hold_screen_encoder();
		}
		self.close_encoder(None, false);
		self.release_pass();
	}

	//==============================================================================
	/// 닫는 화면의 명령 묶음을 끝내지 않고 넘겨 두기. (프레임의 마지막 그리기면 표본과 깊이를 남기지 않는다)
	/// - 명령 묶음이 이미 끊겼어도(GPU 시간 재기를 닫거나 명령을 내면) 그린 패스면 풀었는지를 적는다. 적지 않으면 앞 프레임의 것이 남아 풀지 않은 그림이 나간다.
	//==============================================================================
	fn hold_screen_encoder(&mut self) {
		if !self.pass.is_started {
			return;
		}
		let is_resolved = self.pass.resolve_set.color_mask & 1 != 0;
		self.screen_resolves.close_pass(is_resolved);
		let Some(encoder) = self.pass.encoder.take() else {
			return;
		};
		let read_action = |pass_attachment: &Option<PassAttachment>| pass_attachment.as_ref().is_some_and(|pass_attachment| pass_attachment.store_action == StoreAction::Store);
		let store_actions = [read_store_action(read_action(&self.pass.color_list[0]), is_resolved), read_store_action(read_action(&self.pass.depth), false), read_store_action(self.pass.stencil_actions.1 == StoreAction::Store, false)];
		self.commands.hold_screen_tail(ScreenTail { encoder, is_resolved, store_actions });
	}

	//==============================================================================
	/// 아직 하지 않은 비우기가 있는지.
	//==============================================================================
	fn has_pending_clear(&self) -> bool {
		let pass = &self.pass;
		pass.color_list.iter().flatten().any(|pass_attachment| pass_attachment.load_action == LoadAction::Clear) || pass.depth.as_ref().is_some_and(|pass_attachment| pass_attachment.load_action == LoadAction::Clear || pass_attachment.attachment.format.has_stencil() && pass.stencil_actions.0 == LoadAction::Clear)
	}

	//==============================================================================
	/// 패스가 쥔 것 놓기.
	//==============================================================================
	fn release_pass(&mut self) {
		let pass = &mut self.pass;
		pass.is_open = false;
		pass.color_list = [const { None }; MAXIMUM_COLOR_ATTACHMENT_COUNT];
		pass.depth = None;
		pass.placeholder_depth = None;
		pass.pipeline = None;
		pass.constant_attribute_slice = None;
		pass.bound = BoundState::new();
	}

	//==============================================================================
	/// 연 패스를 닫으면서 풀기. (임시 자리를 건 것만, 나머지는 남기고 닫는다)
	///
	/// # 돌려줌
	/// 임시 자리에 푼 것. (엔진의 판으로 옮기는 것은 부르는 쪽이 한다)
	//==============================================================================
	pub(crate) fn resolve_open_pass(&mut self, descriptor: &ResolveDescriptor) -> ResolveSet {
		assert!(self.pass.target == Some(descriptor.source), "GraphicsDevice::resolve_target: 다른 판의 패스가 열려 있습니다. end_pass 로 닫고 부릅니다.");
		// 그리지 않은 패스도 비울 것이 있으면 연다.
		if !self.pass.is_started && self.has_pending_clear() {
			self.open_encoder();
		}
		let resolve_set = if self.pass.encoder.is_some() { self.pass.resolve_set } else { ResolveSet::default() };
		self.close_encoder(Some(descriptor), false);
		self.release_pass();
		ResolveSet { color_mask: resolve_set.color_mask & descriptor.color_attachment_mask, is_depth: resolve_set.is_depth && descriptor.is_depth, is_stencil: resolve_set.is_stencil && descriptor.is_stencil }
	}

	//==============================================================================
	/// 파이프라인 고르기.
	/// - 판의 꼴은 서술자의 것이 아니라 연 패스의 것으로 짓는다. (둘은 같고, 버리는 깊이 판을 붙였을 때만 다르다)
	//==============================================================================
	pub(crate) fn select_pipeline(&mut self, descriptor: &PipelineDescriptor) -> Result<(), String> {
		self.pass.expect_open("set_pipeline");
		let program_index = descriptor.program.read_index();
		self.finish_program_build(descriptor.program)?;
		let Some(record) = self.program_table.get(program_index) else {
			return Err(String::from("GraphicsDevice::set_pipeline: 짓지 못했거나 지운 프로그램입니다."));
		};
		let writes_depth = record.find_ready().is_some_and(|program| program.shader.reflection.features.writes_fragment_depth);
		if writes_depth && self.pass.depth.is_none() {
			self.attach_placeholder_depth();
		}
		let mut descriptor = PipelineDescriptor { target: self.pass.signature, ..*descriptor };
		if self.pass.depth.is_none() {
			descriptor.state.depth = None;
		}
		if self.pass.pipeline.as_ref().is_some_and(|pipeline| pipeline.descriptor == descriptor) {
			return Ok(());
		}
		let is_screen = self.pass.target.is_none();
		let selected = match self.pipelines.find(&descriptor, is_screen) {
			Some(selected) => {
				selected.clone()
			}
			None => {
				let record = self.program_table.get(program_index).expect("위에서 보았다");
				let program = record.find_ready().expect("위에서 끝냈다");
				let empty_layout = VertexLayout::default();
				let layout = self.vertex_layouts.get(descriptor.vertex_layout).unwrap_or(&empty_layout);
				let start_instant = Instant::now();
				let (selected, is_ready) = autoreleasepool(|_| self.pipelines.select(&descriptor, &record.label, program, layout, is_screen))?;
				if !is_ready {
					self.stall_count += 1;
					log_build::<MetalShaders>("파이프라인", &record.label, start_instant);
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
		assert!(self.pass.pipeline.is_some(), "GraphicsDevice::draw: 이 패스에서 고른 파이프라인이 없습니다. 패스를 열 때마다 set_pipeline 을 부릅니다.");
		if draw_call.count == 0 || draw_call.instance_count == 0 {
			return;
		}
		let size = self.pass.size;
		let viewport = self.pass.viewport.unwrap_or([0, 0, size[0] as i32, size[1] as i32]);
		let scissor = clip_rect(self.pass.scissor.unwrap_or([0, 0, size[0] as i32, size[1] as i32]), size);
		let (Some(scissor), true) = (scissor, viewport[2] > 0 && viewport[3] > 0) else {
			// 그릴 자리가 없다. (Metal 은 빈 가위를 받지 않는다)
			return;
		};
		self.open_encoder();
		let changed_mask = std::mem::take(&mut self.pass.changed_mask);
		if changed_mask & CHANGED_PIPELINE != 0 {
			self.apply_pipeline();
		}
		if changed_mask & (CHANGED_PIPELINE | CHANGED_DYNAMIC_STATE) != 0 {
			self.apply_dynamic_state(viewport, scissor);
		}
		if changed_mask & (CHANGED_PIPELINE | CHANGED_VERTEX_INPUT | CHANGED_CONSTANT_ATTRIBUTE) != 0 {
			self.apply_vertex_input();
		}
		if changed_mask & (CHANGED_PIPELINE | CHANGED_TEXTURE) != 0 {
			self.apply_textures();
		}
		if changed_mask & (CHANGED_PIPELINE | CHANGED_BLOCK) != 0 {
			self.apply_uniform_blocks();
		}
		self.apply_loose_uniforms();
		self.encode_draw(draw_call);
	}

	//==============================================================================
	/// 그리기 명령 적기.
	//==============================================================================
	fn encode_draw(&self, draw_call: &DrawCall) {
		let pass = &self.pass;
		let (Some(encoder), Some(pipeline)) = (&pass.encoder, &pass.pipeline) else {
			return;
		};
		let (first, count, instance_count) = (draw_call.first as usize, draw_call.count as usize, draw_call.instance_count as usize);
		if !draw_call.is_indexed {
			// SAFETY: 정점 수가 버퍼 안인지는 GL 과 같이 부르는 쪽의 몫이다. (Metal 의 검사 층이 알린다)
			unsafe {
				encoder.drawPrimitives_vertexStart_vertexCount_instanceCount(pipeline.primitive_type, first, count, instance_count);
			}
			return;
		}
		let index = pass.vertex_input.and_then(|vertex_input| self.vertex_input_table.get(vertex_input.read_index())).and_then(|record| record.index);
		let Some((index_buffer, index_format)) = index else {
			panic!("GraphicsDevice::draw: 고른 정점 묶음에 색인 버퍼가 없습니다. ({:?})", pass.vertex_input);
		};
		let Some((record, slice)) = self.buffer_table.get(index_buffer.read_index()).and_then(|record| record.slice.as_ref().map(|slice| (record, slice))) else {
			return;
		};
		let (index_type, index_byte_count) = match index_format {
			IndexFormat::Uint16 => (MTLIndexType::UInt16, 2),
			IndexFormat::Uint32 => (MTLIndexType::UInt32, 4),
		};
		let serial = self.commands.get_serial();
		record.last_use_serial.set(serial);
		slice.mark_used(serial);
		// SAFETY: 색인의 자리와 수가 버퍼 안인지는 GL 과 같이 부르는 쪽의 몫이다.
		unsafe {
			encoder.drawIndexedPrimitives_indexCount_indexType_indexBuffer_indexBufferOffset_instanceCount(pipeline.primitive_type, count, index_type, &slice.chunk.buffer, slice.byte_offset + first * index_byte_count, instance_count);
		}
	}

	//==============================================================================
	/// 파이프라인과 고정 상태 걸기.
	//==============================================================================
	fn apply_pipeline(&mut self) {
		let pass = &mut self.pass;
		let (Some(encoder), Some(pipeline)) = (&pass.encoder, &pass.pipeline) else {
			return;
		};
		let bound = pass.bound.pipeline.as_ref();
		if bound.is_none_or(|bound| bound.pipeline != pipeline.pipeline) {
			encoder.setRenderPipelineState(&pipeline.pipeline);
		}
		if bound.is_none_or(|bound| bound.depth_stencil != pipeline.depth_stencil) {
			encoder.setDepthStencilState(Some(&pipeline.depth_stencil));
		}
		if bound.map_or(MTLCullMode::None, |bound| bound.cull_mode) != pipeline.cull_mode {
			encoder.setCullMode(pipeline.cull_mode);
		}
		if bound.map_or(MTLWinding::Clockwise, |bound| bound.winding) != pipeline.winding {
			encoder.setFrontFacingWinding(pipeline.winding);
		}
		if bound.map_or([0.0; 2], |bound| bound.depth_bias) != pipeline.depth_bias {
			encoder.setDepthBias_slopeScale_clamp(pipeline.depth_bias[0], pipeline.depth_bias[1], 0.0);
		}
		if pipeline.reads_screen_height && !pass.bound.has_screen_height {
			pass.bound.has_screen_height = true;
			let height = pass.size[1] as f32;
			// SAFETY: 화면의 조각 함수가 이 번호에서 실수 하나를 읽는다. 다른 것은 이 번호에 걸지 않는다.
			unsafe {
				encoder.setFragmentBytes_length_atIndex(NonNull::from(&height).cast(), std::mem::size_of::<f32>(), MSL_SCREEN_HEIGHT_BINDING as usize);
			}
		}
		pass.bound.pipeline = Some(pipeline.clone());
	}

	//==============================================================================
	/// 뷰포트, 가위, 스텐실 기준값, 섞기 색 걸기.
	//==============================================================================
	fn apply_dynamic_state(&mut self, viewport: [i32; 4], scissor: [u32; 4]) {
		let pass = &mut self.pass;
		let Some(encoder) = &pass.encoder else {
			return;
		};
		let screen_height = pass.target.is_none().then_some(pass.size[1]);
		if pass.bound.viewport != Some(viewport) {
			pass.bound.viewport = Some(viewport);
			let [left, bottom, width, height] = viewport.map(f64::from);
			let (origin_y, height) = screen_height.map_or((bottom, height), |screen_height| (f64::from(screen_height) - bottom, -height));
			encoder.setViewport(MTLViewport { originX: left, originY: origin_y, width, height, znear: 0.0, zfar: 1.0 });
		}
		if pass.bound.scissor != Some(scissor) {
			pass.bound.scissor = Some(scissor);
			let [x, y, width, height] = screen_height.map_or(scissor, |screen_height| flip_clipped_rect(scissor, screen_height)).map(|value| value as usize);
			encoder.setScissorRect(MTLScissorRect { x, y, width, height });
		}
		if pass.bound.stencil_reference != pass.stencil_reference {
			pass.bound.stencil_reference = pass.stencil_reference;
			encoder.setStencilReferenceValue(u32::from(pass.stencil_reference));
		}
		if pass.bound.blend_color != pass.blend_color {
			pass.bound.blend_color = pass.blend_color;
			let [red, green, blue, alpha] = pass.blend_color;
			encoder.setBlendColorRed_green_blue_alpha(red, green, blue, alpha);
		}
	}

	//==============================================================================
	/// 정점 버퍼와 고정 정점 속성 걸기.
	//==============================================================================
	fn apply_vertex_input(&mut self) {
		let serial = self.commands.get_serial();
		let pass = &mut self.pass;
		let (Some(encoder), Some(pipeline)) = (&pass.encoder, &pass.pipeline) else {
			return;
		};
		let record = pass.vertex_input.and_then(|vertex_input| self.vertex_input_table.get(vertex_input.read_index()));
		for (slot, (buffer, byte_offset)) in record.iter().flat_map(|record| &record.buffer_list).enumerate() {
			let index = FIRST_VERTEX_BUFFER_INDEX - slot as u32;
			match self.buffer_table.get(buffer.read_index()).and_then(|buffer_record| buffer_record.slice.as_ref().map(|slice| (buffer_record, slice))) {
				Some((buffer_record, slice)) => {
					buffer_record.last_use_serial.set(serial);
					slice.mark_used(serial);
					pass.bound.set_buffer(encoder, VERTEX_STAGE, index, slice, *byte_offset);
				}
				None => {
					pass.bound.set_buffer(encoder, VERTEX_STAGE, index, &self.zero_slice, 0);
				}
			}
		}
		if !pipeline.has_constant_attribute {
			return;
		}
		// 셰이더의 구운 자리로 옮겨 놓는다. (프로그램마다 고른 자리가 달라도 대개 값이 같아 다시 올리지 않는다)
		let mut value_list = [[0.0, 0.0, 0.0, 1.0]; CONSTANT_ATTRIBUTE_COUNT];
		if let Some(program) = self.program_table.get(pipeline.descriptor.program.read_index()).and_then(|record| record.find_ready()) {
			for binding in &program.attribute_list {
				if let (Some(value), Some(chosen_value)) = (value_list.get_mut(binding.baked_location as usize), pass.constant_attribute_list.get(binding.location as usize)) {
					*value = *chosen_value;
				}
			}
		}
		let is_uploaded = pass.constant_attribute_slice.as_ref().is_some_and(|(_, upload_serial, uploaded_list)| *upload_serial == serial && *uploaded_list == value_list);
		if !is_uploaded {
			let bytes: Vec<u8> = value_list.iter().flatten().flat_map(|value| value.to_le_bytes()).collect();
			let slice = self.transient.upload(&bytes, serial, self.commands.get_completed_serial()).unwrap_or_else(|error| panic!("{}", error));
			pass.constant_attribute_slice = Some((slice, serial, value_list));
		}
		if let Some((slice, _, _)) = &pass.constant_attribute_slice {
			pass.bound.set_buffer(encoder, VERTEX_STAGE, FIRST_VERTEX_BUFFER_INDEX - pipeline.vertex_buffer_count, slice, 0);
		}
	}

	//==============================================================================
	/// 프로그램이 읽는 텍스처와 샘플러 걸기. (묶은 것이 없는 유닛은 GL 처럼 검은 불투명으로 읽는다)
	//==============================================================================
	fn apply_textures(&mut self) {
		let serial = self.commands.get_serial();
		let pass = &mut self.pass;
		let (Some(encoder), Some(pipeline)) = (&pass.encoder, &pass.pipeline) else {
			return;
		};
		let Some(program) = self.program_table.get(pipeline.descriptor.program.read_index()).and_then(|record| record.find_ready()) else {
			return;
		};
		for binding in &program.sampler_list {
			let (texture, sampler) = pass.texture_choice_list.get(binding.unit as usize).copied().unwrap_or((None, None));
			let record = texture.and_then(|texture| self.texture_table.get(texture.read_index()));
			let empty_texture = self.empty_textures.find(binding);
			let (view, texture_sampler) = match record {
				Some(record) => {
					record.last_use_serial.set(serial);
					(&record.sampled_view, &record.sampler_state)
				}
				None => {
					(&empty_texture.0, &empty_texture.1)
				}
			};
			let sampler_state = sampler.and_then(|sampler| self.sampler_table.get(sampler.read_index())).unwrap_or(texture_sampler);
			for (stage, slot) in binding.slots.iter().enumerate() {
				if let Some(slot) = slot {
					pass.bound.set_texture(encoder, stage, *slot, view, sampler_state);
				}
			}
		}
	}

	//==============================================================================
	/// 이름 있는 유니폼 블록의 버퍼 걸기.
	/// - 버퍼가 블록보다 짧으면 모자란 만큼을 0 으로 채운 사본을 건다. (GL 은 그 자리를 읽은 값을 정하지 않고, Metal 의 검사 층은 멈춘다)
	//==============================================================================
	fn apply_uniform_blocks(&mut self) {
		let (serial, completed_serial) = (self.commands.get_serial(), self.commands.get_completed_serial());
		let pass = &mut self.pass;
		let (Some(encoder), Some(pipeline)) = (&pass.encoder, &pass.pipeline) else {
			return;
		};
		let Some(program) = self.program_table.get(pipeline.descriptor.program.read_index()).and_then(|record| record.find_ready()) else {
			return;
		};
		for block in &program.block_list {
			let choice = pass.uniform_buffer_list.get(block.block_binding as usize).copied().flatten();
			let record = choice.and_then(|(buffer, byte_range)| self.buffer_table.get(buffer.read_index()).map(|record| (record, byte_range.map_or(0, |(byte_offset, _)| byte_offset))));
			let padded_slice;
			let (slice, byte_offset) = match record.and_then(|(record, byte_offset)| record.slice.as_ref().map(|slice| (record, slice, byte_offset))) {
				Some((record, slice, byte_offset)) if byte_offset + block.byte_count as usize <= record.byte_count.max(slice.capacity) => {
					record.last_use_serial.set(serial);
					slice.mark_used(serial);
					(slice, byte_offset)
				}
				Some((record, slice, byte_offset)) => {
					let mut bytes = slice.read(record.byte_count).get(byte_offset..).unwrap_or_default().to_vec();
					bytes.resize(block.byte_count as usize, 0);
					padded_slice = self.transient.upload(&bytes, serial, completed_serial).unwrap_or_else(|error| panic!("{}", error));
					(&padded_slice, 0)
				}
				None => {
					(&self.zero_slice, 0)
				}
			};
			for (stage, binding) in block.bindings.iter().enumerate() {
				if let Some(binding) = binding {
					pass.bound.set_buffer(encoder, stage, *binding, slice, byte_offset);
				}
			}
		}
	}

	//==============================================================================
	/// 느슨한 유니폼의 블록 걸기. (바뀐 블록과 이 묶음에서 처음 쓰는 블록만 올린다)
	//==============================================================================
	fn apply_loose_uniforms(&mut self) {
		let (serial, completed_serial) = (self.commands.get_serial(), self.commands.get_completed_serial());
		let pass = &mut self.pass;
		let (Some(encoder), Some(pipeline)) = (&pass.encoder, &pass.pipeline) else {
			return;
		};
		let Some(program) = self.program_table.get_mut(pipeline.descriptor.program.read_index()).and_then(|record| record.find_ready_mut()) else {
			return;
		};
		for stage in [VERTEX_STAGE, FRAGMENT_STAGE] {
			let Some(block) = &mut program.loose_block_list[stage] else {
				continue;
			};
			let binding = block.binding;
			let slice = block.find_slice(serial, |bytes| self.transient.upload(bytes, serial, completed_serial).unwrap_or_else(|error| panic!("{}", error)));
			pass.bound.set_buffer(encoder, stage, binding, slice, 0);
		}
	}

	//==============================================================================
	/// 패스 가운데에 네모 비우기. (네모를 그리고, 고른 것을 다시 걸게 한다)
	//==============================================================================
	pub(crate) fn clear_pass_rect(&mut self, rect: [i32; 4], colors: &[Option<[f32; 4]>], color_write: [bool; 4], depth: Option<f32>, stencil: Option<(u8, u8)>) {
		self.pass.expect_open("clear_rect");
		let has_stencil = self.pass.depth.as_ref().is_some_and(|pass_attachment| pass_attachment.attachment.format.has_stencil());
		let depth = depth.filter(|_| self.pass.depth.is_some());
		let stencil = stencil.filter(|_| has_stencil);
		let mut color_list = [None; MAXIMUM_COLOR_ATTACHMENT_COUNT];
		for (index, slot) in color_list.iter_mut().enumerate() {
			*slot = colors.get(index).copied().flatten().filter(|_| self.pass.color_list[index].is_some());
		}
		let Some(clipped_rect) = clip_rect(rect, self.pass.size) else {
			return;
		};
		if color_list.iter().all(Option::is_none) && depth.is_none() && stencil.is_none() {
			return;
		}
		let clipped_rect = if self.pass.target.is_none() { flip_clipped_rect(clipped_rect, self.pass.size[1]) } else { clipped_rect };
		self.open_encoder();
		let encoder = self.pass.encoder.clone().expect("위에서 열었다");
		self.quads.draw_clear(&mut self.pipelines, &encoder, &self.pass.signature, self.pass.size, clipped_rect, &color_list, color_write, depth, stencil).unwrap_or_else(|error| panic!("{}", error));
		// 걸린 것이 달라졌다. 다음 그리기가 모두 다시 건다.
		self.pass.bound = BoundState::new();
		// 새로 지은 기억의 처음 값과 걸린 것을 맞춘다.
		encoder.setCullMode(MTLCullMode::None);
		encoder.setFrontFacingWinding(MTLWinding::Clockwise);
		encoder.setStencilReferenceValue(0);
		encoder.setBlendColorRed_green_blue_alpha(0.0, 0.0, 0.0, 0.0);
		encoder.setDepthBias_slopeScale_clamp(0.0, 0.0, 0.0);
		self.pass.changed_mask = u32::MAX;
	}
}
