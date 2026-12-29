//==============================================================================
//! OpenGL 장치의 명시 길. (GraphicsDevice 의 프레임, 패스, 파이프라인, 그리기)
//! - GL 은 상태를 바꾸는 기계라 파이프라인과 패스라는 물건이 없다. 이 길은 앞단이 고른 것(GlPass)과 GL 에 걸린 것(GlAppliedState)을 따로 들고, 다른 것만 GL 에 건다.
//! - 앞단이 GlContext 와 glstatecache 로 GL 을 바로 부르는 길과 섞이지 않는다. 그 길은 이 기억을 모르므로, 섞어 쓰려면 이 길로 들어올 때 forget_explicit_state 를 부르고 나갈 때 상태 캐시를 잊는다. (glstatecache::reset)
//! - 장치의 다른 함수가 묶음을 바꾸면(텍스처 올리기, 색인 버퍼 쓰기, 정점 묶음 고치기, 판 짓기와 옮기기) 바뀐 갈래의 비트만 세운다. (note_binding_changed) 비트는 다음에 이 길의 함수를 부를 때 읽고, 고른 것은 그리기 앞에 다시 건다.
//!   지우기는 그 이름을 들고 있는 칸을 비운다. GL 이 지운 이름을 새 자원에 다시 주기 때문이다.
//! - 켜고 끄는 기능 가운데 이 길이 정하는 것은 APPLIED_CAPABILITY_LIST 의 일곱이다. 나머지(DITHER, SAMPLE_COVERAGE, RASTERIZER_DISCARD, 프리미티브 다시 시작, 채우는 꼴, 깊이 범위)는 GL 의 처음 값이라고 본다. 고정 상태를 짓는 glrenderstate.rs 가 처음 값이 아닌 것을 거른다.
//!   FRAMEBUFFER_SRGB 는 판을 묶을 때 장치가 맞춘다. (GlDevice::follow_drawn_target)
//! - 장치가 지은 판은 늘 모든 색 판에 그리는 채로 둔다. 파이프라인이 일부에만 그리면 패스 동안만 고르고 되돌린다.
//==============================================================================
use super::{read_context_loss, read_shape_target, GlDevice};
use crate::core::glstatecache::is_check_enabled;
use crate::core::graphicsdevice::glrenderstate::{read_blend_factor_value, read_blend_operation_value, read_topology_mode};
use crate::core::graphicsdevice::types::*;
use crate::core::graphicsdevice::GraphicsDevice;
use crate::graphics3d::stencilstate::{CompareFunction, StencilOperation};
use glow::HasContext;
use std::sync::atomic::Ordering;
use std::sync::{MutexGuard, PoisonError};

/// 활성 유닛의 텍스처 묶음이 바뀌었다.
pub(super) const CHANGED_TEXTURE: u32 = 1;
/// 버텍스 어레이의 묶음이 바뀌었다.
pub(super) const CHANGED_VERTEX_INPUT: u32 = 2;
/// 그리기에 묶인 판이 바뀌었다.
pub(super) const CHANGED_TARGET: u32 = 4;

/// 이 길이 켜고 끄는 기능. (차례가 GlAppliedState 의 칸 번호)
const APPLIED_CAPABILITY_LIST: [u32; 7] = [glow::BLEND, glow::CULL_FACE, glow::DEPTH_TEST, glow::STENCIL_TEST, glow::POLYGON_OFFSET_FILL, glow::SAMPLE_ALPHA_TO_COVERAGE, glow::SCISSOR_TEST];

/// 텍스처 꼴의 목록. (차례가 유닛마다의 묶음 칸 번호)
const TEXTURE_SHAPE_LIST: [TextureShape; 4] = [TextureShape::Flat, TextureShape::Cube, TextureShape::Array(0), TextureShape::Volume(0)];

//==============================================================================
/// GL 에 걸린 것. (칸마다 None 이면 모른다, 다음에 고를 때 다시 건다)
//==============================================================================
#[derive(Default)]
struct GlAppliedState {
	/// 그리기에 묶인 판.
	target: Option<Option<RenderTargetHandle>>,
	program: Option<ProgramHandle>,
	vertex_input: Option<Option<VertexInputHandle>>,
	/// 통째로 건 고정 상태와 스텐실 기준값. (같으면 칸마다 견주지 않는다, 비우기가 마스크를 바꾸면 모른다로 둔다)
	render_state: Option<(RenderState, u8)>,
	capability_list: [Option<bool>; APPLIED_CAPABILITY_LIST.len()],
	/// 섞기 인자. (색의 그리는 것과 판, 알파의 그리는 것과 판)
	blend_factors: Option<[BlendFactor; 4]>,
	blend_operations: Option<[BlendOperation; 2]>,
	/// 섞기 색의 비트.
	blend_color: Option<[u32; 4]>,
	color_write: Option<[bool; 4]>,
	cull: Option<Face>,
	is_front_counter_clockwise: Option<bool>,
	depth_compare: Option<CompareFunction>,
	is_depth_written: Option<bool>,
	/// 두 면의 견주기, 기준값, 읽기 마스크.
	stencil_function: Option<([CompareFunction; 2], u8, u8)>,
	stencil_operations: Option<[[StencilOperation; 3]; 2]>,
	stencil_write_mask: Option<u8>,
	depth_bias: Option<[u32; 2]>,
	viewport: Option<[i32; 4]>,
	scissor: Option<[i32; 4]>,
	active_unit: Option<u32>,
	/// 유닛과 텍스처 꼴마다의 텍스처. (TEXTURE_SHAPE_LIST 의 차례)
	texture_table: Vec<[Option<Option<TextureHandle>>; 4]>,
	sampler_table: Vec<Option<Option<SamplerHandle>>>,
	uniform_buffer_table: Vec<Option<UniformBufferChoice>>,
	constant_attribute_table: Vec<Option<[u32; 4]>>,
}

/// 유니폼 블록 번호 하나에 고른 버퍼와 구간.
type UniformBufferChoice = (BufferHandle, Option<(usize, usize)>);

//==============================================================================
/// 유닛 하나에 고른 텍스처와 샘플러.
//==============================================================================
#[derive(Clone, Copy)]
struct TextureChoice {
	texture: Option<TextureHandle>,
	/// 텍스처의 꼴. (TEXTURE_SHAPE_LIST 의 번호, 텍스처가 None 이면 뜻이 없다)
	shape_index: usize,
	sampler: Option<SamplerHandle>,
}

//==============================================================================
/// 연 패스에서 앞단이 고른 것. (패스를 열 때 비운다, 표의 자리는 다음 패스가 다시 쓴다)
//==============================================================================
#[derive(Default)]
struct GlPass {
	is_open: bool,
	target: Option<RenderTargetHandle>,
	/// 판의 색 판을 모두 켠 비트. (장치가 모르는 판이면 None 이고, 그릴 색 버퍼를 게임이 정했다고 본다)
	full_color_mask: Option<u8>,
	/// 지금 그리는 색 판의 비트. (모르면 None, 화면이면 고르지 않는다)
	color_mask: Option<u8>,
	/// 닫을 때 버릴 붙임.
	discarded_attachment_list: Vec<u32>,
	pipeline: Option<PipelineDescriptor>,
	vertex_input: Option<VertexInputHandle>,
	/// 고른 정점 묶음의 색인 폭.
	index_format: Option<IndexFormat>,
	texture_table: Vec<Option<TextureChoice>>,
	uniform_buffer_table: Vec<Option<UniformBufferChoice>>,
	constant_attribute_table: Vec<Option<[f32; 4]>>,
	viewport: Option<[i32; 4]>,
	scissor: Option<[i32; 4]>,
	stencil_reference: u8,
	blend_color: [f32; 4],
}

//==============================================================================
/// 명시 길의 기억.
//==============================================================================
#[derive(Default)]
pub(super) struct GlExplicitState {
	/// 기억한 때의 잃은 수. (컨텍스트를 잃으면 걸린 것도 패스도 사라진다)
	loss_count: u32,
	applied: GlAppliedState,
	pass: GlPass,
	/// 고른 것이 GL 에서 풀렸을 수 있어, 그리기 앞에 다시 견줘 걸어야 한다.
	is_reapply_needed: bool,
	/// 게임이 GL 로 지은 프로그램 가운데 링크가 됐다고 본 것.
	linked_program_list: Vec<ProgramHandle>,
}

//==============================================================================
/// 번호의 칸. (없으면 목록을 늘린다)
//==============================================================================
#[inline]
fn grow_slot<T: Clone>(table: &mut Vec<T>, index: usize, empty_value: T) -> &mut T {
	if table.len() <= index {
		table.resize(index + 1, empty_value);
	}
	&mut table[index]
}

impl GlAppliedState {
	//==============================================================================
	/// 기능을 켜거나 끄기.
	//==============================================================================
	#[inline]
	unsafe fn set_capability(&mut self, context: &glow::Context, capability: u32, is_enabled: bool) {
		let Some(slot) = APPLIED_CAPABILITY_LIST.iter().position(|value| *value == capability).map(|index| &mut self.capability_list[index]) else {
			return;
		};
		if *slot != Some(is_enabled) {
			*slot = Some(is_enabled);
			unsafe {
				if is_enabled {
					context.enable(capability);
				}
				else {
					context.disable(capability);
				}
			}
		}
	}

	//==============================================================================
	/// 그리는 판 묶기.
	//==============================================================================
	unsafe fn set_target(&mut self, device: &GlDevice, target: Option<RenderTargetHandle>) {
		if self.target != Some(target) {
			self.target = Some(target);
			unsafe {
				device.context.bind_framebuffer(glow::DRAW_FRAMEBUFFER, target);
			}
			device.follow_drawn_target(target);
		}
	}

	//==============================================================================
	/// 프로그램 쓰기.
	//==============================================================================
	#[inline]
	unsafe fn set_program(&mut self, context: &glow::Context, program: ProgramHandle) {
		if self.program != Some(program) {
			self.program = Some(program);
			unsafe {
				context.use_program(Some(program));
			}
		}
	}

	//==============================================================================
	/// 색 쓰기 마스크.
	//==============================================================================
	unsafe fn set_color_write(&mut self, context: &glow::Context, color_write: [bool; 4]) {
		if self.color_write != Some(color_write) {
			self.color_write = Some(color_write);
			unsafe {
				context.color_mask(color_write[0], color_write[1], color_write[2], color_write[3]);
			}
		}
	}

	//==============================================================================
	/// 깊이 쓰기.
	//==============================================================================
	unsafe fn set_depth_write(&mut self, context: &glow::Context, is_depth_written: bool) {
		if self.is_depth_written != Some(is_depth_written) {
			self.is_depth_written = Some(is_depth_written);
			unsafe {
				context.depth_mask(is_depth_written);
			}
		}
	}

	//==============================================================================
	/// 스텐실 쓰기 마스크. (두 면이 같다)
	//==============================================================================
	unsafe fn set_stencil_write_mask(&mut self, context: &glow::Context, write_mask: u8) {
		if self.stencil_write_mask != Some(write_mask) {
			self.stencil_write_mask = Some(write_mask);
			unsafe {
				context.stencil_mask(write_mask as u32);
			}
		}
	}

	//==============================================================================
	/// 가위. (None 이면 끈다)
	//==============================================================================
	unsafe fn set_scissor(&mut self, context: &glow::Context, scissor: Option<[i32; 4]>) {
		unsafe {
			self.set_capability(context, glow::SCISSOR_TEST, scissor.is_some());
			if let Some([left, bottom, width, height]) = scissor.filter(|scissor| self.scissor != Some(*scissor)) {
				self.scissor = scissor;
				context.scissor(left, bottom, width, height);
			}
		}
	}

	//==============================================================================
	/// 활성 유닛.
	//==============================================================================
	#[inline]
	unsafe fn set_active_unit(&mut self, context: &glow::Context, unit: u32) {
		if self.active_unit != Some(unit) {
			self.active_unit = Some(unit);
			unsafe {
				context.active_texture(glow::TEXTURE0 + unit);
			}
		}
	}

	//==============================================================================
	/// 유닛의 텍스처와 샘플러. (텍스처가 None 이면 네 꼴을 모두 푼다. 다른 꼴의 앞 텍스처는 묶인 채 둔다, 셰이더는 제 꼴의 것만 읽는다)
	//==============================================================================
	unsafe fn set_texture(&mut self, context: &glow::Context, unit: u32, choice: &TextureChoice) {
		for (shape_index, shape) in TEXTURE_SHAPE_LIST.into_iter().enumerate() {
			if (choice.texture.is_some() && shape_index != choice.shape_index) || grow_slot(&mut self.texture_table, unit as usize, [None; 4])[shape_index] == Some(choice.texture) {
				continue;
			}
			unsafe {
				self.set_active_unit(context, unit);
				context.bind_texture(read_shape_target(shape), choice.texture);
			}
			self.texture_table[unit as usize][shape_index] = Some(choice.texture);
		}
		let applied_sampler = grow_slot(&mut self.sampler_table, unit as usize, None);
		if *applied_sampler != Some(choice.sampler) {
			*applied_sampler = Some(choice.sampler);
			unsafe {
				context.bind_sampler(unit, choice.sampler);
			}
		}
	}

	//==============================================================================
	/// 유니폼 블록의 버퍼. (byte_range 가 None 이면 버퍼 전체)
	//==============================================================================
	#[inline]
	unsafe fn set_uniform_buffer(&mut self, device: &GlDevice, block_binding: u32, choice: UniformBufferChoice) {
		let applied_choice = grow_slot(&mut self.uniform_buffer_table, block_binding as usize, None);
		if *applied_choice != Some(choice) {
			*applied_choice = Some(choice);
			device.bind_uniform_buffer(block_binding, choice.0, choice.1);
		}
	}

	//==============================================================================
	/// 고정 정점 속성.
	//==============================================================================
	#[inline]
	unsafe fn set_constant_attribute(&mut self, device: &GlDevice, location: u32, value: [f32; 4]) {
		let value_bits = value.map(f32::to_bits);
		let applied_value = grow_slot(&mut self.constant_attribute_table, location as usize, None);
		if *applied_value != Some(value_bits) {
			*applied_value = Some(value_bits);
			device.write_constant_attribute(location, value);
		}
	}

	//==============================================================================
	/// 뷰포트.
	//==============================================================================
	unsafe fn set_viewport(&mut self, context: &glow::Context, viewport: [i32; 4]) {
		if self.viewport != Some(viewport) {
			self.viewport = Some(viewport);
			let [left, bottom, width, height] = viewport;
			unsafe {
				context.viewport(left, bottom, width, height);
			}
		}
	}

	//==============================================================================
	/// 섞기 색.
	//==============================================================================
	unsafe fn set_blend_color(&mut self, context: &glow::Context, blend_color: [f32; 4]) {
		let blend_color_bits = blend_color.map(f32::to_bits);
		if self.blend_color != Some(blend_color_bits) {
			self.blend_color = Some(blend_color_bits);
			unsafe {
				context.blend_color(blend_color[0], blend_color[1], blend_color[2], blend_color[3]);
			}
		}
	}

	//==============================================================================
	/// 스텐실 견주기와 연산과 쓰기 마스크. (두 면이 같으면 한 번에 건다)
	//==============================================================================
	unsafe fn set_stencil(&mut self, context: &glow::Context, stencil: &StencilFaces, reference: u8) {
		let compare_list = [stencil.front.compare, stencil.back.compare];
		let operation_list = [stencil.front.operations, stencil.back.operations];
		unsafe {
			if self.stencil_function != Some((compare_list, reference, stencil.read_mask)) {
				self.stencil_function = Some((compare_list, reference, stencil.read_mask));
				if compare_list[0] == compare_list[1] {
					context.stencil_func(compare_list[0].to_gl(), reference as i32, stencil.read_mask as u32);
				}
				else {
					for (face, compare) in [glow::FRONT, glow::BACK].into_iter().zip(compare_list) {
						context.stencil_func_separate(face, compare.to_gl(), reference as i32, stencil.read_mask as u32);
					}
				}
			}
			if self.stencil_operations != Some(operation_list) {
				self.stencil_operations = Some(operation_list);
				let [front_operations, back_operations] = operation_list.map(|operations| operations.map(StencilOperation::to_gl));
				if front_operations == back_operations {
					context.stencil_op(front_operations[0], front_operations[1], front_operations[2]);
				}
				else {
					for (face, operations) in [glow::FRONT, glow::BACK].into_iter().zip([front_operations, back_operations]) {
						context.stencil_op_separate(face, operations[0], operations[1], operations[2]);
					}
				}
			}
			self.set_stencil_write_mask(context, stencil.write_mask);
		}
	}

	//==============================================================================
	/// 고정 상태와 스텐실 기준값. (꺼진 기능의 값은 걸지 않는다)
	//==============================================================================
	unsafe fn set_render_state(&mut self, context: &glow::Context, state: &RenderState, stencil_reference: u8) {
		if self.render_state == Some((*state, stencil_reference)) {
			return;
		}
		self.render_state = Some((*state, stencil_reference));
		unsafe {
			self.set_capability(context, glow::BLEND, state.blend.is_some());
			if let Some(blend) = &state.blend {
				let blend_factors = [blend.color[0], blend.color[1], blend.alpha[0], blend.alpha[1]];
				if self.blend_factors != Some(blend_factors) {
					self.blend_factors = Some(blend_factors);
					let [source_color, target_color, source_alpha, target_alpha] = blend_factors.map(read_blend_factor_value);
					context.blend_func_separate(source_color, target_color, source_alpha, target_alpha);
				}
				if self.blend_operations != Some(blend.operation) {
					self.blend_operations = Some(blend.operation);
					context.blend_equation_separate(read_blend_operation_value(blend.operation[0]), read_blend_operation_value(blend.operation[1]));
				}
			}
			self.set_color_write(context, state.color_write);
			self.set_capability(context, glow::CULL_FACE, state.cull.is_some());
			if state.cull.is_some() && self.cull != state.cull {
				self.cull = state.cull;
				context.cull_face(if state.cull == Some(Face::Front) { glow::FRONT } else { glow::BACK });
			}
			if self.is_front_counter_clockwise != Some(state.is_front_counter_clockwise) {
				self.is_front_counter_clockwise = Some(state.is_front_counter_clockwise);
				context.front_face(if state.is_front_counter_clockwise { glow::CCW } else { glow::CW });
			}
			self.set_capability(context, glow::DEPTH_TEST, state.depth.is_some());
			if let Some((compare, is_depth_written)) = state.depth {
				if self.depth_compare != Some(compare) {
					self.depth_compare = Some(compare);
					context.depth_func(compare.to_gl());
				}
				self.set_depth_write(context, is_depth_written);
			}
			self.set_capability(context, glow::STENCIL_TEST, state.stencil.is_some());
			if let Some(stencil) = &state.stencil {
				self.set_stencil(context, stencil, stencil_reference);
			}
			self.set_capability(context, glow::POLYGON_OFFSET_FILL, state.depth_bias.is_some());
			if state.depth_bias.is_some() && self.depth_bias != state.depth_bias {
				self.depth_bias = state.depth_bias;
				let [factor, units] = state.depth_bias.unwrap_or_default().map(f32::from_bits);
				context.polygon_offset(factor, units);
			}
			self.set_capability(context, glow::SAMPLE_ALPHA_TO_COVERAGE, state.is_alpha_to_coverage);
		}
	}
}

impl GlExplicitState {
	//==============================================================================
	/// 연 패스와 걸린 것. (패스가 없으면 멈춘다)
	//==============================================================================
	#[inline]
	fn expect_pass(&mut self, function_name: &str) -> (&mut GlPass, &mut GlAppliedState) {
		assert!(self.pass.is_open, "GraphicsDevice::{}: 연 패스가 없습니다. begin_pass 뒤에 부릅니다.", function_name);
		(&mut self.pass, &mut self.applied)
	}

	//==============================================================================
	/// 걸린 것을 모두 모른다로 두기. (패스가 열려 있으면 고른 것은 남고 그리기 앞에 다시 건다)
	//==============================================================================
	fn forget_applied(&mut self) {
		self.applied = GlAppliedState::default();
		self.is_reapply_needed = true;
		self.pass.color_mask = None;
	}
}

impl GlPass {
	//==============================================================================
	/// 새 패스로 비우기.
	//==============================================================================
	fn open(&mut self, target: Option<RenderTargetHandle>, full_color_mask: Option<u8>) {
		self.is_open = true;
		self.target = target;
		self.full_color_mask = full_color_mask;
		self.color_mask = full_color_mask;
		self.discarded_attachment_list.clear();
		self.pipeline = None;
		self.vertex_input = None;
		self.index_format = None;
		self.texture_table.clear();
		self.uniform_buffer_table.clear();
		self.constant_attribute_table.clear();
		self.viewport = None;
		self.scissor = None;
		self.stencil_reference = 0;
		self.blend_color = [0.0; 4];
	}

	//==============================================================================
	/// 그릴 색 버퍼 고르기. (0 이면 색 쓰기 마스크가 막으므로 그대로 두고, 화면은 색 판이 하나라 고르지 않는다)
	//==============================================================================
	unsafe fn select_color_attachments(&mut self, context: &glow::Context, color_mask: u8) {
		let color_mask = color_mask & self.full_color_mask.unwrap_or(u8::MAX);
		if self.target.is_none() || color_mask == 0 || self.color_mask == Some(color_mask) {
			return;
		}
		self.color_mask = Some(color_mask);
		let mut draw_buffer_list = [glow::NONE; MAXIMUM_COLOR_ATTACHMENT_COUNT];
		for (index, draw_buffer) in draw_buffer_list.iter_mut().enumerate() {
			if color_mask & (1 << index) != 0 {
				*draw_buffer = glow::COLOR_ATTACHMENT0 + index as u32;
			}
		}
		let draw_buffer_count = (u8::BITS - self.full_color_mask.unwrap_or(color_mask).leading_zeros()) as usize;
		unsafe {
			context.draw_buffers(&draw_buffer_list[..draw_buffer_count]);
		}
	}
}

impl GlDevice {
	//==============================================================================
	/// 명시 길의 기억 빌리기. (앞서 컨텍스트를 잃었으면 비우고, 장치의 다른 함수가 바꾼 묶음을 모른다로 둔다)
	//==============================================================================
	#[inline]
	fn borrow_explicit_state(&self) -> MutexGuard<'_, GlExplicitState> {
		let mut explicit_state = self.explicit_state.lock().unwrap_or_else(PoisonError::into_inner);
		let loss_count = read_context_loss().1;
		if explicit_state.loss_count != loss_count {
			*explicit_state = GlExplicitState { loss_count, ..GlExplicitState::default() };
		}
		if self.changed_binding_mask.load(Ordering::Relaxed) != 0 {
			let changed_binding_mask = self.changed_binding_mask.swap(0, Ordering::Relaxed);
			let applied = &mut explicit_state.applied;
			if changed_binding_mask & CHANGED_TEXTURE != 0 {
				match applied.active_unit {
					Some(active_unit) => {
						if let Some(texture_list) = applied.texture_table.get_mut(active_unit as usize) {
							*texture_list = [None; 4];
						}
					}
					None => {
						applied.texture_table.clear();
					}
				}
			}
			if changed_binding_mask & CHANGED_VERTEX_INPUT != 0 {
				applied.vertex_input = None;
			}
			if changed_binding_mask & CHANGED_TARGET != 0 {
				applied.target = None;
			}
			explicit_state.is_reapply_needed = true;
		}
		explicit_state
	}

	//==============================================================================
	/// 장치의 다른 함수가 묶음을 바꿨다고 적기. (상태 캐시로 도는 길도 늘 지나가는 자리라 잠그지 않는다)
	///
	/// # 인자
	/// - `changed_binding`: 바뀐 갈래. (CHANGED_TEXTURE, CHANGED_VERTEX_INPUT, CHANGED_TARGET)
	//==============================================================================
	#[inline]
	pub(super) fn note_binding_changed(&self, changed_binding: u32) {
		self.changed_binding_mask.store(self.changed_binding_mask.load(Ordering::Relaxed) | changed_binding, Ordering::Relaxed);
	}

	//==============================================================================
	/// 명시 길이 GL 에 걸었다고 기억하는 것을 모두 잊기. (OpenGL 에만 있는 함수)
	/// - 이 길을 거치지 않고 GL 의 상태를 바꾼 뒤에 부른다. 상태 캐시로 도는 길에서 이 길로 들어올 때와, 게임이 GlContext 로 GL 을 바로 부른 뒤다.
	/// - 연 패스와 고른 것은 남는다. 다음 그리기가 고른 것을 모두 다시 건다.
	//==============================================================================
	#[allow(dead_code)]
	pub(crate) fn forget_explicit_state(&self) {
		self.borrow_explicit_state().forget_applied();
	}

	//==============================================================================
	/// 지운 텍스처를 들고 있는 칸 비우기. (GL 이 묶인 유닛에서 풀었고, 같은 이름을 새 텍스처에 다시 줄 수 있다)
	//==============================================================================
	pub(super) fn forget_deleted_texture(&self, texture: TextureHandle) {
		let mut explicit_state = self.borrow_explicit_state();
		for applied_texture in explicit_state.applied.texture_table.iter_mut().flatten() {
			if *applied_texture == Some(Some(texture)) {
				*applied_texture = Some(None);
			}
		}
		for choice in explicit_state.pass.texture_table.iter_mut().flatten() {
			if choice.texture == Some(texture) {
				choice.texture = None;
			}
		}
	}

	//==============================================================================
	/// 지운 샘플러를 들고 있는 칸 비우기.
	//==============================================================================
	pub(super) fn forget_deleted_sampler(&self, sampler: SamplerHandle) {
		let mut explicit_state = self.borrow_explicit_state();
		for applied_sampler in &mut explicit_state.applied.sampler_table {
			if *applied_sampler == Some(Some(sampler)) {
				*applied_sampler = Some(None);
			}
		}
		for choice in explicit_state.pass.texture_table.iter_mut().flatten() {
			if choice.sampler == Some(sampler) {
				choice.sampler = None;
			}
		}
	}

	//==============================================================================
	/// 지운 버퍼를 들고 있는 유니폼 블록의 칸 비우기.
	//==============================================================================
	pub(super) fn forget_deleted_buffer(&self, buffer: BufferHandle) {
		let mut explicit_state = self.borrow_explicit_state();
		let GlExplicitState { applied, pass, .. } = &mut *explicit_state;
		for choice in applied.uniform_buffer_table.iter_mut().chain(&mut pass.uniform_buffer_table) {
			if choice.is_some_and(|(chosen_buffer, _)| chosen_buffer == buffer) {
				*choice = None;
			}
		}
	}

	//==============================================================================
	/// 지운 정점 묶음을 들고 있는 칸 비우기. (GL 이 풀었다)
	//==============================================================================
	pub(super) fn forget_deleted_vertex_input(&self, vertex_input: VertexInputHandle) {
		let mut explicit_state = self.borrow_explicit_state();
		if explicit_state.applied.vertex_input == Some(Some(vertex_input)) {
			explicit_state.applied.vertex_input = Some(None);
		}
		if explicit_state.pass.vertex_input == Some(vertex_input) {
			explicit_state.pass.vertex_input = None;
			explicit_state.pass.index_format = None;
		}
	}

	//==============================================================================
	/// 지운 판을 들고 있는 칸 비우기. (GL 이 창으로 되돌렸다)
	//==============================================================================
	pub(super) fn forget_deleted_target(&self, render_target: RenderTargetHandle) {
		let mut explicit_state = self.borrow_explicit_state();
		if explicit_state.applied.target == Some(Some(render_target)) {
			explicit_state.applied.target = Some(None);
		}
	}

	//==============================================================================
	/// 지운 프로그램을 링크된 목록에서 빼기. (쓰는 중인 프로그램은 GL 이 다른 것을 쓸 때까지 이름을 쥐고 있어 걸린 것은 그대로 둔다)
	//==============================================================================
	pub(super) fn forget_deleted_program(&self, program: ProgramHandle) {
		self.borrow_explicit_state().linked_program_list.retain(|linked_program| *linked_program != program);
	}

	//==============================================================================
	/// 유니폼을 쓸 프로그램 쓰기. (이미 쓰는 중이면 다시 고르지 않는다, 패스의 프로그램은 그리기 앞에 되돌린다)
	//==============================================================================
	pub(super) fn use_explicit_program(&self, program: ProgramHandle) {
		let mut explicit_state = self.borrow_explicit_state();
		if explicit_state.applied.program != Some(program) {
			unsafe {
				explicit_state.applied.set_program(&self.context, program);
			}
			explicit_state.is_reapply_needed = true;
		}
	}

	//==============================================================================
	/// 가위 끄기. (GL 의 판 옮기기는 가위에 걸린다)
	//==============================================================================
	pub(super) fn release_explicit_scissor(&self) {
		unsafe {
			self.borrow_explicit_state().applied.set_capability(&self.context, glow::SCISSOR_TEST, false);
		}
	}

	//==============================================================================
	/// 프레임 열기. (걸린 것을 모두 잊는다)
	/// - 프레임 사이에는 플랫폼이 화면을 넘기고 게임이나 다른 라이브러리가 GL 을 부를 수 있어, 프레임마다 한 번은 모두 다시 건다.
	//==============================================================================
	pub(super) fn open_frame(&self) -> Result<(), DeviceError> {
		if read_context_loss().0 {
			return Err(DeviceError::DeviceLost);
		}
		let mut explicit_state = self.borrow_explicit_state();
		assert!(!explicit_state.pass.is_open, "GraphicsDevice::begin_frame: 앞 프레임의 패스가 열려 있습니다. end_pass 로 닫고 부릅니다.");
		explicit_state.forget_applied();
		// 큐브의 면 사이는 늘 이어서 거르고, 점의 크기는 늘 셰이더의 gl_PointSize 다. (WebGL2 는 늘 켜져 있고, 데스크탑 GL 은 꺼진 채 시작한다)
		#[cfg(not(target_arch = "wasm32"))]
		unsafe {
			self.context.enable(glow::TEXTURE_CUBE_MAP_SEAMLESS);
			self.context.enable(glow::PROGRAM_POINT_SIZE);
		}
		Ok(())
	}

	//==============================================================================
	/// 프레임 닫기. (지우기를 미룬 프로그램 가운데 링크가 끝난 것을 지운다, 화면은 플랫폼이 넘긴다)
	/// - 검사 모드(VANILLA_GL_STATE_CHECK=1)면 이 프레임에 쌓인 GL 오류를 표준 오류에 적는다. 앞단을 거치면 GlContext::get_error 로는 볼 수 없다.
	//==============================================================================
	pub(super) fn close_frame(&self) -> Result<(), DeviceError> {
		assert!(!self.borrow_explicit_state().pass.is_open, "GraphicsDevice::end_frame: 패스가 열려 있습니다. end_pass 로 닫고 부릅니다.");
		self.delete_settled_programs();
		if is_check_enabled() {
			// 잃은 컨텍스트처럼 오류가 끝없이 나올 수 있어 몇 개까지만 읽는다.
			for error in (0..8).map(|_| unsafe { self.context.get_error() }).take_while(|error| *error != glow::NO_ERROR) {
				eprintln!("OpenGL 장치 검사: 프레임에서 GL 오류 0x{:X}", error);
			}
		}
		if read_context_loss().0 {
			return Err(DeviceError::DeviceLost);
		}
		Ok(())
	}

	//==============================================================================
	/// 패스 열기. (판을 묶고, 비울 것을 비운다)
	/// - 비우기는 GL 의 상태(clear_color)를 쓰지 않는 glClearBuffer 로 색 판마다 한다. 가위를 끄고 쓰기 마스크를 모두 켠 뒤라 판 전체가 비워진다.
	//==============================================================================
	pub(super) fn open_pass(&self, descriptor: &PassDescriptor) {
		let record = descriptor.target.and_then(|target| self.borrow_render_target_table().record_table.get(&target).copied());
		let mut explicit_state = self.borrow_explicit_state();
		assert!(!explicit_state.pass.is_open, "GraphicsDevice::begin_pass: '{}' 앞의 패스가 열려 있습니다. end_pass 로 닫고 부릅니다.", descriptor.label);
		let full_color_mask = record.map(|record| ((1u32 << record.color_count.min(MAXIMUM_COLOR_ATTACHMENT_COUNT)) - 1) as u8);
		let color_count = match (descriptor.target, &record) {
			(None, _) => 1,
			(Some(_), Some(record)) => record.color_count.min(MAXIMUM_COLOR_ATTACHMENT_COUNT),
			(Some(_), None) => MAXIMUM_COLOR_ATTACHMENT_COUNT,
		};
		let GlExplicitState { applied, pass, is_reapply_needed, .. } = &mut *explicit_state;
		pass.open(descriptor.target, full_color_mask);
		*is_reapply_needed = true;
		let is_screen = descriptor.target.is_none();
		for (index, (_, store_action)) in descriptor.color_actions.iter().enumerate().take(color_count) {
			if *store_action == StoreAction::Discard {
				pass.discarded_attachment_list.push(if is_screen { glow::COLOR } else { glow::COLOR_ATTACHMENT0 + index as u32 });
			}
		}
		for (store_action, screen_attachment, attachment) in [(descriptor.depth_actions.1, glow::DEPTH, glow::DEPTH_ATTACHMENT), (descriptor.stencil_actions.1, glow::STENCIL, glow::STENCIL_ATTACHMENT)] {
			if store_action == StoreAction::Discard {
				pass.discarded_attachment_list.push(if is_screen { screen_attachment } else { attachment });
			}
		}
		unsafe {
			applied.set_target(self, descriptor.target);
			let mut colors = [None; MAXIMUM_COLOR_ATTACHMENT_COUNT];
			for (index, color) in colors.iter_mut().enumerate().take(color_count) {
				if descriptor.color_actions[index].0 == LoadAction::Clear {
					*color = Some(descriptor.clear_colors[index]);
				}
			}
			let depth = (descriptor.depth_actions.0 == LoadAction::Clear).then_some(descriptor.clear_depth);
			let stencil = (descriptor.stencil_actions.0 == LoadAction::Clear).then_some((descriptor.clear_stencil, u8::MAX));
			self.clear_attachments(pass, applied, None, &colors, [true; 4], depth, stencil);
		}
	}

	//==============================================================================
	/// 패스 닫기. (고른 그릴 색 버퍼를 되돌리고, 청한 것이 있으면 판의 내용을 버린다)
	//==============================================================================
	pub(super) fn close_pass(&self) {
		let context = &self.context;
		let mut explicit_state = self.borrow_explicit_state();
		let (pass, applied) = explicit_state.expect_pass("end_pass");
		pass.is_open = false;
		let is_restore_needed = pass.full_color_mask.is_some_and(|full_color_mask| full_color_mask != 0 && pass.color_mask != Some(full_color_mask));
		let is_discard_needed = !pass.discarded_attachment_list.is_empty() && self.is_invalidate_framebuffer_supported();
		unsafe {
			if is_restore_needed || is_discard_needed {
				applied.set_target(self, pass.target);
			}
			if is_restore_needed {
				pass.select_color_attachments(context, u8::MAX);
			}
			if is_discard_needed {
				context.invalidate_framebuffer(glow::DRAW_FRAMEBUFFER, &pass.discarded_attachment_list);
			}
		}
	}

	//==============================================================================
	/// 멀티샘플 판을 통째로 풀기. (그 판의 패스가 열려 있으면 닫고 푼다, 두 판을 READ_FRAMEBUFFER 와 DRAW_FRAMEBUFFER 에 묶은 채 두고, 명시 길이 켠 가위를 끈다)
	/// - 패스를 열 때 버리라고 한 붙임은 푼 뒤에 버린다.
	//==============================================================================
	pub(super) fn resolve_in_pass(&self, descriptor: &ResolveDescriptor) {
		let discarded_attachment_list = {
			let mut explicit_state = self.borrow_explicit_state();
			let pass = &mut explicit_state.pass;
			assert!(!pass.is_open || pass.target == Some(descriptor.source), "GraphicsDevice::resolve_target: 다른 판의 패스가 열려 있습니다. end_pass 로 닫고 부릅니다.");
			pass.is_open.then(|| std::mem::take(&mut pass.discarded_attachment_list))
		};
		if discarded_attachment_list.is_some() {
			self.close_pass();
		}
		self.release_explicit_scissor();
		self.note_binding_changed(CHANGED_TARGET);
		unsafe {
			self.context.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(descriptor.source));
			self.context.bind_framebuffer(glow::DRAW_FRAMEBUFFER, descriptor.target);
		}
		self.follow_drawn_target(descriptor.target);
		self.resolve_bound_target(descriptor);
		if let Some(discarded_attachment_list) = discarded_attachment_list.filter(|attachment_list| !attachment_list.is_empty() && self.is_invalidate_framebuffer_supported()) {
			unsafe {
				self.context.invalidate_framebuffer(glow::READ_FRAMEBUFFER, &discarded_attachment_list);
			}
		}
	}

	//==============================================================================
	/// 묶인 판의 네모 비우기. (쓰기 마스크와 가위를 이 비우기의 것으로 걸고 그대로 둔다)
	///
	/// # 인자
	/// - `pass`: 패스. (그 판이 그리기에 묶여 있어야 한다)
	/// - `applied`: 걸린 것.
	/// - `rect`: 네모. (None 이면 판 전체)
	/// - `colors`: 색 판마다의 색. (None 이면 그대로 둔다)
	/// - `color_write`: 쓸 채널.
	/// - `depth`: 깊이.
	/// - `stencil`: 스텐실 값과 쓰기 마스크.
	//==============================================================================
	#[allow(clippy::too_many_arguments)]
	unsafe fn clear_attachments(&self, pass: &mut GlPass, applied: &mut GlAppliedState, rect: Option<[i32; 4]>, colors: &[Option<[f32; 4]>], color_write: [bool; 4], depth: Option<f32>, stencil: Option<(u8, u8)>) {
		let context = &self.context;
		let color_mask = colors.iter().enumerate().filter(|(index, color)| color.is_some() && *index < MAXIMUM_COLOR_ATTACHMENT_COUNT).fold(0u8, |mask, (index, _)| mask | 1 << index) & pass.full_color_mask.unwrap_or(if pass.target.is_none() { 1 } else { u8::MAX });
		if color_mask == 0 && depth.is_none() && stencil.is_none() {
			return;
		}
		// 이제 마스크와 가위가 파이프라인의 것이 아니다.
		applied.render_state = None;
		unsafe {
			applied.set_scissor(context, rect);
			if color_mask != 0 {
				applied.set_color_write(context, color_write);
				pass.select_color_attachments(context, pass.full_color_mask.unwrap_or(color_mask));
				let format_list = pass.target.and_then(|target| self.borrow_render_target_table().record_table.get(&target).and_then(|record| record.signature)).map_or([None; MAXIMUM_COLOR_ATTACHMENT_COUNT], |signature| signature.colors);
				for (index, (color, format)) in colors.iter().zip(format_list).enumerate() {
					let Some(color) = color.filter(|_| color_mask & (1 << index) != 0) else {
						continue;
					};
					if format.is_some_and(|format| format.is_integer()) {
						context.clear_buffer_u32_slice(glow::COLOR, index as u32, &color.map(|value| value as u32));
					}
					else {
						context.clear_buffer_f32_slice(glow::COLOR, index as u32, &color);
					}
				}
			}
			if depth.is_some() {
				applied.set_depth_write(context, true);
			}
			if let Some((_, write_mask)) = stencil {
				applied.set_stencil_write_mask(context, write_mask);
			}
			match (depth, stencil) {
				(Some(depth), Some((stencil, _))) => {
					context.clear_buffer_depth_stencil(glow::DEPTH_STENCIL, 0, depth, stencil as i32);
				}
				(Some(depth), None) => {
					context.clear_buffer_f32_slice(glow::DEPTH, 0, &[depth]);
				}
				(None, Some((stencil, _))) => {
					context.clear_buffer_i32_slice(glow::STENCIL, 0, &[stencil as i32]);
				}
				(None, None) => {
				}
			}
		}
	}

	//==============================================================================
	/// 패스 가운데에 네모 비우기. (끝나면 가위와 쓰기 마스크를 앞서 고른 것으로 되돌린다)
	//==============================================================================
	pub(super) fn clear_pass_rect(&self, rect: [i32; 4], colors: &[Option<[f32; 4]>], color_write: [bool; 4], depth: Option<f32>, stencil: Option<(u8, u8)>) {
		if rect[2] <= 0 || rect[3] <= 0 {
			return;
		}
		let context = &self.context;
		let mut explicit_state = self.borrow_explicit_state();
		let (pass, applied) = explicit_state.expect_pass("clear_rect");
		unsafe {
			applied.set_target(self, pass.target);
			self.clear_attachments(pass, applied, Some(rect), colors, color_write, depth, stencil);
			applied.set_scissor(context, pass.scissor);
			if let Some(pipeline) = pass.pipeline {
				applied.set_render_state(context, &pipeline.state, pass.stencil_reference);
				pass.select_color_attachments(context, pipeline.state.color_attachment_mask);
			}
		}
	}

	//==============================================================================
	/// 파이프라인의 프로그램을 쓸 수 있는지. (맡긴 채면 여기서 끝낸다)
	/// - 장치가 지은 프로그램은 지었으면 링크가 된 것이다. 게임이 GL 로 지은 것은 처음 고를 때 한 번 GL 에 묻는다.
	//==============================================================================
	fn check_pipeline_program(&self, program: ProgramHandle) -> Result<(), String> {
		let is_pending = self.borrow_program_table().record_table.get(&program).map(|record| record.pending.is_some());
		match is_pending {
			Some(true) => {
				return self.finish_program(program);
			}
			Some(false) => {
				return Ok(());
			}
			None => {
			}
		}
		if self.borrow_explicit_state().linked_program_list.contains(&program) {
			return Ok(());
		}
		unsafe {
			if !self.context.is_program(program) {
				return Err(String::from("GraphicsDevice::set_pipeline: 짓지 못했거나 지운 프로그램입니다."));
			}
			if !self.context.get_program_link_status(program) {
				return Err(format!("셰이더 프로그램 링크 실패: {}", self.context.get_program_info_log(program)));
			}
		}
		self.borrow_explicit_state().linked_program_list.push(program);
		Ok(())
	}

	//==============================================================================
	/// 파이프라인 고르기. (프로그램을 쓰고 고정 상태 가운데 바뀐 것만 건다)
	//==============================================================================
	pub(super) fn select_pipeline(&self, descriptor: &PipelineDescriptor) -> Result<(), String> {
		if self.borrow_explicit_state().applied.program != Some(descriptor.program) {
			self.check_pipeline_program(descriptor.program)?;
		}
		let context = &self.context;
		let mut explicit_state = self.borrow_explicit_state();
		let (pass, applied) = explicit_state.expect_pass("set_pipeline");
		pass.pipeline = Some(*descriptor);
		unsafe {
			applied.set_target(self, pass.target);
			applied.set_program(context, descriptor.program);
			applied.set_render_state(context, &descriptor.state, pass.stencil_reference);
			pass.select_color_attachments(context, descriptor.state.color_attachment_mask);
			if descriptor.state.blend.is_some_and(|blend| blend.uses_blend_color()) {
				applied.set_blend_color(context, pass.blend_color);
			}
		}
		Ok(())
	}

	//==============================================================================
	/// 정점 묶음 고르기. (None 이면 푼다)
	//==============================================================================
	pub(super) fn select_vertex_input(&self, vertex_input: Option<VertexInputHandle>) {
		let mut explicit_state = self.borrow_explicit_state();
		let (pass, applied) = explicit_state.expect_pass("set_vertex_input");
		pass.vertex_input = vertex_input;
		let is_changed = self.apply_vertex_input(pass, applied);
		if is_changed && !pass.constant_attribute_table.is_empty() {
			explicit_state.is_reapply_needed = true;
		}
	}

	//==============================================================================
	/// 고른 정점 묶음 걸기. (색인의 폭도 읽는다)
	/// - 배열로 읽은 자리의 고정 값은 그린 뒤 정해지지 않는다. (GL 3.3 의 DrawArrays) 묶음을 바꾸면 고정 정점 속성의 기억을 비워 그리기 앞에 다시 걸게 한다.
	///
	/// # 돌려줌
	/// 다른 묶음을 걸었으면 true.
	//==============================================================================
	fn apply_vertex_input(&self, pass: &mut GlPass, applied: &mut GlAppliedState) -> bool {
		pass.index_format = pass.vertex_input.and_then(|vertex_input| self.borrow_vertex_input_table().index_format_table.get(&vertex_input).copied());
		if applied.vertex_input == Some(pass.vertex_input) {
			return false;
		}
		applied.vertex_input = Some(pass.vertex_input);
		applied.constant_attribute_table.clear();
		self.bind_vertex_input(pass.vertex_input);
		true
	}

	//==============================================================================
	/// 배열을 끈 정점 속성의 고정 값 고르기.
	//==============================================================================
	pub(super) fn select_constant_attribute(&self, location: u32, value: [f32; 4]) {
		let mut explicit_state = self.borrow_explicit_state();
		let (pass, applied) = explicit_state.expect_pass("set_constant_attribute");
		*grow_slot(&mut pass.constant_attribute_table, location as usize, None) = Some(value);
		unsafe {
			applied.set_constant_attribute(self, location, value);
		}
	}

	//==============================================================================
	/// 유닛의 텍스처와 샘플러 고르기.
	//==============================================================================
	pub(super) fn select_texture(&self, texture_unit: u32, texture: Option<TextureHandle>, sampler: Option<SamplerHandle>) {
		let shape_index = texture.map_or(0, |texture| {
			let target = self.read_texture_target(texture);
			TEXTURE_SHAPE_LIST.iter().position(|shape| read_shape_target(*shape) == target).unwrap_or(0)
		});
		let choice = TextureChoice { texture, shape_index, sampler };
		let mut explicit_state = self.borrow_explicit_state();
		let (pass, applied) = explicit_state.expect_pass("set_texture");
		*grow_slot(&mut pass.texture_table, texture_unit as usize, None) = Some(choice);
		unsafe {
			applied.set_texture(&self.context, texture_unit, &choice);
		}
	}

	//==============================================================================
	/// 유니폼 블록의 버퍼 고르기.
	//==============================================================================
	pub(super) fn select_uniform_buffer(&self, block_binding: u32, buffer: BufferHandle, byte_range: Option<(usize, usize)>) {
		let mut explicit_state = self.borrow_explicit_state();
		let (pass, applied) = explicit_state.expect_pass("set_uniform_buffer");
		*grow_slot(&mut pass.uniform_buffer_table, block_binding as usize, None) = Some((buffer, byte_range));
		unsafe {
			applied.set_uniform_buffer(self, block_binding, (buffer, byte_range));
		}
	}

	//==============================================================================
	/// 뷰포트 고르기.
	//==============================================================================
	pub(super) fn select_viewport(&self, rect: [i32; 4]) {
		let mut explicit_state = self.borrow_explicit_state();
		let (pass, applied) = explicit_state.expect_pass("set_viewport");
		pass.viewport = Some(rect);
		unsafe {
			applied.set_viewport(&self.context, rect);
		}
	}

	//==============================================================================
	/// 가위 고르기. (None 이면 끈다)
	//==============================================================================
	pub(super) fn select_scissor(&self, rect: Option<[i32; 4]>) {
		let mut explicit_state = self.borrow_explicit_state();
		let (pass, applied) = explicit_state.expect_pass("set_scissor");
		pass.scissor = rect;
		unsafe {
			applied.set_scissor(&self.context, rect);
		}
	}

	//==============================================================================
	/// 스텐실 기준값 고르기. (고른 파이프라인이 스텐실을 쓰면 바로 건다)
	//==============================================================================
	pub(super) fn select_stencil_reference(&self, reference: u8) {
		let mut explicit_state = self.borrow_explicit_state();
		let (pass, applied) = explicit_state.expect_pass("set_stencil_reference");
		pass.stencil_reference = reference;
		if let Some(pipeline) = &pass.pipeline {
			unsafe {
				applied.set_render_state(&self.context, &pipeline.state, reference);
			}
		}
	}

	//==============================================================================
	/// 섞기 색 고르기.
	//==============================================================================
	pub(super) fn select_blend_color(&self, blend_color: [f32; 4]) {
		let mut explicit_state = self.borrow_explicit_state();
		let (pass, applied) = explicit_state.expect_pass("set_blend_color");
		pass.blend_color = blend_color;
		unsafe {
			applied.set_blend_color(&self.context, blend_color);
		}
	}

	//==============================================================================
	/// 고른 것을 모두 견줘 풀린 것을 다시 걸기. (판, 프로그램과 고정 상태, 정점 묶음과 고정 속성, 텍스처, 유니폼 버퍼, 뷰포트, 가위, 섞기 색)
	//==============================================================================
	fn reapply_pass(&self, pass: &mut GlPass, applied: &mut GlAppliedState) {
		let context = &self.context;
		unsafe {
			applied.set_target(self, pass.target);
			if let Some(pipeline) = pass.pipeline {
				applied.set_program(context, pipeline.program);
				applied.set_render_state(context, &pipeline.state, pass.stencil_reference);
				pass.select_color_attachments(context, pipeline.state.color_attachment_mask);
				if pipeline.state.blend.is_some_and(|blend| blend.uses_blend_color()) {
					applied.set_blend_color(context, pass.blend_color);
				}
			}
			self.apply_vertex_input(pass, applied);
			for (location, value) in pass.constant_attribute_table.iter().enumerate() {
				if let Some(value) = value {
					applied.set_constant_attribute(self, location as u32, *value);
				}
			}
			for (unit, choice) in pass.texture_table.iter().enumerate() {
				if let Some(choice) = choice {
					applied.set_texture(context, unit as u32, choice);
				}
			}
			for (block_binding, choice) in pass.uniform_buffer_table.iter().enumerate() {
				if let Some(choice) = choice {
					applied.set_uniform_buffer(self, block_binding as u32, *choice);
				}
			}
			if let Some(viewport) = pass.viewport {
				applied.set_viewport(context, viewport);
			}
			applied.set_scissor(context, pass.scissor);
		}
	}

	//==============================================================================
	/// 그리기. (인스턴스가 하나면 인스턴스 그리기를 쓰지 않는다)
	//==============================================================================
	pub(super) fn draw_in_pass(&self, draw_call: &DrawCall) {
		let context = &self.context;
		let mut explicit_state = self.borrow_explicit_state();
		let is_reapply_needed = std::mem::take(&mut explicit_state.is_reapply_needed);
		let (pass, applied) = explicit_state.expect_pass("draw");
		if is_reapply_needed {
			self.reapply_pass(pass, applied);
		}
		let Some(pipeline) = &pass.pipeline else {
			panic!("GraphicsDevice::draw: 이 패스에서 고른 파이프라인이 없습니다. 패스를 열 때마다 set_pipeline 을 부릅니다.");
		};
		if draw_call.count == 0 || draw_call.instance_count == 0 {
			return;
		}
		let mode = read_topology_mode(pipeline.state.topology);
		let (first, count, instance_count) = (draw_call.first as i32, draw_call.count as i32, draw_call.instance_count as i32);
		unsafe {
			if !draw_call.is_indexed {
				if instance_count == 1 {
					context.draw_arrays(mode, first, count);
				}
				else {
					context.draw_arrays_instanced(mode, first, count, instance_count);
				}
				return;
			}
			let (element_type, element_byte_count) = match pass.index_format {
				Some(IndexFormat::Uint16) => (glow::UNSIGNED_SHORT, 2),
				Some(IndexFormat::Uint32) => (glow::UNSIGNED_INT, 4),
				None => {
					panic!("GraphicsDevice::draw: 고른 정점 묶음에 색인 버퍼가 없거나, 장치가 짓지 않은 묶음이라 색인의 폭을 모릅니다. ({:?})", pass.vertex_input);
				}
			};
			if instance_count == 1 {
				context.draw_elements(mode, count, element_type, first * element_byte_count);
			}
			else {
				context.draw_elements_instanced(mode, count, element_type, first * element_byte_count, instance_count);
			}
		}
	}
}
