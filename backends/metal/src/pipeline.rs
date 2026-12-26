//==============================================================================
//! 파이프라인. (파이프라인 상태, 깊이와 스텐실 상태의 짓기와 기억)
//! - 트레이트의 PipelineDescriptor 를 열쇠로 기억한다. Metal 의 파이프라인에 들지 않는 값(면 버리기, 앞면의 방향, 깊이 밀기, 도형, 깊이와 스텐실)만 다른 것은 상태 객체를 나눠 쓴다.
//! - 짓기는 MetalPipelinePlan 하나에 모두 담아 넘긴다. 어느 스레드에서나 지을 수 있어, prepare_pipeline 은 일꾼에게 맡기고 set_pipeline 은 그 자리에서 짓거나 맡긴 것이 끝나기를 기다린다.
//! - 앞면의 방향은 RenderState 와 반대로 건다. 구운 정점 셰이더가 끝에서 y 를 뒤집기 때문이다. (shaderpack.rs 의 표) 화면은 뷰포트가 한 번 더 뒤집어 그대로 건다. (pass.rs)
//! - 셰이더의 속성 가운데 정점 묶음에 없는 자리는 고정 값의 버퍼에서 읽는다. 그 버퍼는 묶음의 칸 다음 번호에 건다.
//==============================================================================
use crate::format::{find_pixel_format, is_alpha_ignored, read_blend_factor, read_blend_operation, read_compare_function, read_primitive_type, read_stencil_operation, read_vertex_format};
use crate::memory::MetalDeviceObject;
use crate::program::{MetalFunction, Program};
use crate::vertexinput::VertexLayout;
use crate::worker::{BuildSlot, WorkerPool};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSString;
use objc2_metal::{MTLColorWriteMask, MTLCompareFunction, MTLCullMode, MTLDepthStencilDescriptor, MTLDepthStencilState, MTLDevice, MTLPixelFormat, MTLPrimitiveType, MTLRenderPipelineDescriptor, MTLRenderPipelineState, MTLStencilDescriptor, MTLVertexDescriptor, MTLVertexFormat, MTLVertexStepFunction, MTLWinding};
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::Arc;
use vanilla::graphicsdevice::shaderpack::ShaderComponent;
use vanilla::graphicsdevice::{BlendState, Face, PipelineDescriptor, ProgramHandle, RenderState, StencilFace, StencilFaces, TargetSignature, TextureFormat, Topology, MAXIMUM_COLOR_ATTACHMENT_COUNT};
use vanilla::graphics3d::stencilstate::CompareFunction;

/// 정점 버퍼의 첫 번호. (칸마다 하나씩 내려간다, 유니폼 블록은 0 부터 올라온다)
pub(crate) const FIRST_VERTEX_BUFFER_INDEX: u32 = 30;
/// 고정 정점 속성의 수. (속성 자리마다 실수 넷)
pub(crate) const CONSTANT_ATTRIBUTE_COUNT: usize = 32;

/// Metal 의 파이프라인 상태.
pub(crate) type MetalPipeline = Retained<ProtocolObject<dyn MTLRenderPipelineState>>;
/// Metal 의 깊이와 스텐실 상태.
pub(crate) type MetalDepthStencil = Retained<ProtocolObject<dyn MTLDepthStencilState>>;

/// 빠른 해시. (열쇠가 우리 것이라 섞임만 고르면 된다, 곱하고 돌리기)
#[derive(Default)]
pub(crate) struct QuickHasher(u64);

impl QuickHasher {
	//==============================================================================
	/// 낱말 하나 섞기.
	//==============================================================================
	#[inline]
	fn mix(&mut self, word: u64) {
		self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(0x517C_C1B7_2722_0A95);
	}
}

impl Hasher for QuickHasher {
	//==============================================================================
	/// 값. (곱셈이 섞은 위쪽 비트를 아래로 내린다)
	//==============================================================================
	fn finish(&self) -> u64 {
		self.0 ^ self.0 >> 29
	}

	//==============================================================================
	/// 바이트 섞기.
	//==============================================================================
	fn write(&mut self, bytes: &[u8]) {
		for chunk in bytes.chunks(8) {
			let mut word = [0u8; 8];
			word[..chunk.len()].copy_from_slice(chunk);
			self.mix(u64::from_le_bytes(word));
		}
	}

	//==============================================================================
	/// 바이트 하나.
	//==============================================================================
	#[inline]
	fn write_u8(&mut self, value: u8) {
		self.mix(u64::from(value));
	}

	//==============================================================================
	/// 32 비트.
	//==============================================================================
	#[inline]
	fn write_u32(&mut self, value: u32) {
		self.mix(u64::from(value));
	}

	//==============================================================================
	/// 64 비트.
	//==============================================================================
	#[inline]
	fn write_u64(&mut self, value: u64) {
		self.mix(value);
	}

	//==============================================================================
	/// 크기.
	//==============================================================================
	#[inline]
	fn write_usize(&mut self, value: usize) {
		self.mix(value as u64);
	}

	//==============================================================================
	/// 열거의 갈래 번호.
	//==============================================================================
	#[inline]
	fn write_isize(&mut self, value: isize) {
		self.mix(value as u64);
	}
}

/// 빠른 해시의 표.
pub(crate) type QuickTable<K, V> = HashMap<K, V, BuildHasherDefault<QuickHasher>>;

/// Metal 의 파이프라인 상태를 가르는 값. (상태를 나눠 쓰는 열쇠)
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct PipelineKey {
	program: ProgramHandle,
	vertex_layout: u32,
	blend: Option<BlendState>,
	color_write: [bool; 4],
	color_attachment_mask: u8,
	is_alpha_to_coverage: bool,
	target: TargetSignature,
	/// 화면의 조각 함수를 쓰는지. (y 의 방향을 읽는 셰이더를 화면에 그릴 때만)
	is_screen_function: bool,
}

/// 정점 속성 하나의 읽기.
#[derive(Clone, Copy)]
struct AttributePlan {
	baked_location: u32,
	format: MTLVertexFormat,
	byte_offset: u32,
	buffer_index: u32,
}

/// 정점 버퍼 하나의 걸음.
#[derive(Clone, Copy)]
struct LayoutPlan {
	buffer_index: u32,
	stride: u32,
	step_function: MTLVertexStepFunction,
}

/// 파이프라인 상태를 짓는 데 드는 것 모두. (다른 스레드로 넘긴다)
struct PipelinePlan {
	label: String,
	vertex_function: MetalFunction,
	fragment_function: MetalFunction,
	attribute_list: Vec<AttributePlan>,
	layout_list: Vec<LayoutPlan>,
	blend: Option<BlendState>,
	color_write: [bool; 4],
	/// 그리는 색 판의 비트. (셰이더가 내지 않는 색 판은 뺀 것)
	color_attachment_mask: u8,
	is_alpha_to_coverage: bool,
	target: TargetSignature,
}

/// 짓기의 결과.
pub(crate) type PipelineResult = Result<MetalPipeline, String>;

/// 고른 파이프라인. (그리기 앞에 거는 것 모두)
#[derive(Clone)]
pub(crate) struct SelectedPipeline {
	pub(crate) descriptor: PipelineDescriptor,
	pub(crate) pipeline: MetalPipeline,
	pub(crate) depth_stencil: MetalDepthStencil,
	pub(crate) cull_mode: MTLCullMode,
	pub(crate) winding: MTLWinding,
	/// 깊이 밀기의 상수와 기울기 몫.
	pub(crate) depth_bias: [f32; 2],
	pub(crate) primitive_type: MTLPrimitiveType,
	/// 정점 묶음의 칸 수. (고정 값의 버퍼는 그다음 번호다)
	pub(crate) vertex_buffer_count: u32,
	/// 고정 값의 버퍼를 읽는지.
	pub(crate) has_constant_attribute: bool,
	/// 조각 셰이더가 화면의 높이를 읽는지. (화면에 그릴 때만)
	pub(crate) reads_screen_height: bool,
}

/// 파이프라인의 기억.
pub(crate) struct PipelineCache {
	device: MetalDeviceObject,
	/// 파이프라인과 화면에 그리는지마다.
	selected_table: QuickTable<(PipelineDescriptor, bool), Arc<SelectedPipeline>>,
	state_table: QuickTable<PipelineKey, Arc<BuildSlot<PipelineResult>>>,
	depth_stencil_table: QuickTable<(Option<(CompareFunction, bool)>, Option<StencilFaces>), MetalDepthStencil>,
}

//==============================================================================
/// 판에 없는 것을 뺀 고정 상태. (깊이 판이 없으면 깊이 시험도 없다, Metal 은 없는 판을 읽는 상태를 받지 않는다)
//==============================================================================
fn read_effective_depth_stencil(state: &RenderState, target: &TargetSignature) -> (Option<(CompareFunction, bool)>, Option<StencilFaces>) {
	let has_stencil = target.depth_stencil.is_some_and(TextureFormat::has_stencil);
	(state.depth.filter(|_| target.depth_stencil.is_some()), state.stencil.filter(|_| has_stencil))
}

//==============================================================================
/// 판의 꼴을 파이프라인에 적기. (색과 깊이와 스텐실의 형식, 표본 수)
//==============================================================================
pub(crate) fn describe_target(descriptor: &MTLRenderPipelineDescriptor, target: &TargetSignature) {
	for (index, format) in target.colors.iter().enumerate() {
		// SAFETY: 색 판의 번호는 0 ~ 7 이다.
		let attachment = unsafe { descriptor.colorAttachments().objectAtIndexedSubscript(index) };
		attachment.setPixelFormat(format.and_then(find_pixel_format).unwrap_or(MTLPixelFormat::Invalid));
	}
	let depth_format = target.depth_stencil.and_then(find_pixel_format).unwrap_or(MTLPixelFormat::Invalid);
	descriptor.setDepthAttachmentPixelFormat(depth_format);
	descriptor.setStencilAttachmentPixelFormat(if target.depth_stencil.is_some_and(TextureFormat::has_stencil) { depth_format } else { MTLPixelFormat::Invalid });
	descriptor.setRasterSampleCount(usize::from(target.sample_count.max(1)));
}

//==============================================================================
/// 쓰는 채널. (빨강, 초록, 파랑, 알파)
//==============================================================================
pub(crate) fn read_write_mask(color_write: [bool; 4]) -> MTLColorWriteMask {
	let channel_list = [MTLColorWriteMask::Red, MTLColorWriteMask::Green, MTLColorWriteMask::Blue, MTLColorWriteMask::Alpha];
	channel_list.into_iter().zip(color_write).filter(|(_, is_written)| *is_written).fold(MTLColorWriteMask::None, |mask, (channel, _)| mask | channel)
}

//==============================================================================
/// 파이프라인 상태 짓기. (어느 스레드에서나)
//==============================================================================
fn build_pipeline(device: &ProtocolObject<dyn MTLDevice>, plan: &PipelinePlan) -> PipelineResult {
	let descriptor = MTLRenderPipelineDescriptor::new();
	descriptor.setLabel(Some(&NSString::from_str(&plan.label)));
	descriptor.setVertexFunction(Some(&plan.vertex_function));
	descriptor.setFragmentFunction(Some(&plan.fragment_function));
	let vertex_descriptor = MTLVertexDescriptor::vertexDescriptor();
	// SAFETY: 자리와 번호는 31 아래이고, 걸음과 자리는 엔진이 준 정점 꼴 그대로다. (틀린 꼴은 Metal 이 짓기의 오류로 알린다)
	unsafe {
		for attribute in &plan.attribute_list {
			let attribute_descriptor = vertex_descriptor.attributes().objectAtIndexedSubscript(attribute.baked_location as usize);
			attribute_descriptor.setFormat(attribute.format);
			attribute_descriptor.setOffset(attribute.byte_offset as usize);
			attribute_descriptor.setBufferIndex(attribute.buffer_index as usize);
		}
		for layout in &plan.layout_list {
			let layout_descriptor = vertex_descriptor.layouts().objectAtIndexedSubscript(layout.buffer_index as usize);
			layout_descriptor.setStride(layout.stride as usize);
			layout_descriptor.setStepFunction(layout.step_function);
			layout_descriptor.setStepRate(if layout.step_function == MTLVertexStepFunction::Constant { 0 } else { 1 });
		}
	}
	descriptor.setVertexDescriptor(Some(&vertex_descriptor));
	describe_target(&descriptor, &plan.target);
	descriptor.setAlphaToCoverageEnabled(plan.is_alpha_to_coverage && plan.target.sample_count > 1);
	for (index, format) in plan.target.colors.iter().enumerate() {
		let Some(format) = format else {
			continue;
		};
		// SAFETY: 색 판의 번호는 0 ~ 7 이다.
		let attachment = unsafe { descriptor.colorAttachments().objectAtIndexedSubscript(index) };
		if plan.color_attachment_mask & 1 << index == 0 {
			attachment.setWriteMask(MTLColorWriteMask::None);
			continue;
		}
		attachment.setWriteMask(read_write_mask(plan.color_write));
		// 정수 판은 GL 도 섞지 않는다.
		if let Some(blend) = plan.blend.filter(|_| !format.is_integer()) {
			let is_target_opaque = is_alpha_ignored(*format);
			attachment.setBlendingEnabled(true);
			attachment.setSourceRGBBlendFactor(read_blend_factor(blend.color[0], is_target_opaque));
			attachment.setDestinationRGBBlendFactor(read_blend_factor(blend.color[1], is_target_opaque));
			attachment.setSourceAlphaBlendFactor(read_blend_factor(blend.alpha[0], is_target_opaque));
			attachment.setDestinationAlphaBlendFactor(read_blend_factor(blend.alpha[1], is_target_opaque));
			attachment.setRgbBlendOperation(read_blend_operation(blend.operation[0]));
			attachment.setAlphaBlendOperation(read_blend_operation(blend.operation[1]));
		}
	}
	device.newRenderPipelineStateWithDescriptor_error(&descriptor).map_err(|error| format!("Metal 장치: 프로그램 '{}' 의 파이프라인을 짓지 못했습니다. {}", plan.label, error.localizedDescription()))
}

//==============================================================================
/// 셰이더의 속성과 정점 묶음의 꼴을 맞대기.
///
/// # 돌려줌
/// 속성과 걸음, 고정 값의 버퍼를 읽는지.
//==============================================================================
fn plan_vertex_input(program: &Program, layout: &VertexLayout) -> (Vec<AttributePlan>, Vec<LayoutPlan>, bool) {
	let mut attribute_list = Vec::with_capacity(program.attribute_list.len());
	let mut layout_list: Vec<LayoutPlan> = Vec::new();
	let constant_buffer_index = FIRST_VERTEX_BUFFER_INDEX - layout.buffer_layout_list.len() as u32;
	let mut has_constant_attribute = false;
	for binding in &program.attribute_list {
		let Some(attribute) = layout.attribute_list.iter().find(|attribute| attribute.location == binding.location) else {
			has_constant_attribute = true;
			let format = match binding.component {
				ShaderComponent::Int => MTLVertexFormat::Int4,
				ShaderComponent::Uint | ShaderComponent::Bool => MTLVertexFormat::UInt4,
				ShaderComponent::Float => MTLVertexFormat::Float4,
			};
			attribute_list.push(AttributePlan { baked_location: binding.baked_location, format, byte_offset: binding.location * 16, buffer_index: constant_buffer_index });
			continue;
		};
		let buffer_index = FIRST_VERTEX_BUFFER_INDEX - attribute.buffer_slot;
		attribute_list.push(AttributePlan { baked_location: binding.baked_location, format: read_vertex_format(attribute.format), byte_offset: attribute.offset, buffer_index });
		if layout_list.iter().all(|layout_plan| layout_plan.buffer_index != buffer_index) {
			let buffer_layout = &layout.buffer_layout_list[attribute.buffer_slot as usize];
			// 걸음 0 은 GL 에서 빈틈없이 이어진 속성이다.
			let stride = if buffer_layout.stride == 0 { attribute.format.read_byte_count() } else { buffer_layout.stride };
			let step_function = if buffer_layout.is_per_instance { MTLVertexStepFunction::PerInstance } else { MTLVertexStepFunction::PerVertex };
			layout_list.push(LayoutPlan { buffer_index, stride, step_function });
		}
	}
	if has_constant_attribute {
		layout_list.push(LayoutPlan { buffer_index: constant_buffer_index, stride: (CONSTANT_ATTRIBUTE_COUNT * 16) as u32, step_function: MTLVertexStepFunction::Constant });
	}
	(attribute_list, layout_list, has_constant_attribute)
}

impl PipelineCache {
	//==============================================================================
	/// 빈 기억.
	//==============================================================================
	pub(crate) fn new(device: MetalDeviceObject) -> PipelineCache {
		PipelineCache { device, selected_table: QuickTable::default(), state_table: QuickTable::default(), depth_stencil_table: QuickTable::default() }
	}

	//==============================================================================
	/// 기억한 것 찾기.
	//==============================================================================
	#[inline]
	pub(crate) fn find(&self, descriptor: &PipelineDescriptor, is_screen: bool) -> Option<&Arc<SelectedPipeline>> {
		self.selected_table.get(&(*descriptor, is_screen))
	}

	//==============================================================================
	/// 파이프라인 상태의 자리. (없으면 짓기를 시작한다)
	///
	/// # 인자
	/// - `descriptor`: 파이프라인.
	/// - `label`: 프로그램의 이름.
	/// - `program`: 다 지은 프로그램.
	/// - `layout`: 정점 묶음의 꼴.
	/// - `is_screen`: 화면에 그리는지.
	/// - `worker`: 맡길 일꾼. (None 이면 그 자리에서 짓는다)
	//==============================================================================
	fn open_state(&mut self, descriptor: &PipelineDescriptor, label: &str, program: &Program, layout: &VertexLayout, is_screen: bool, worker: Option<&mut WorkerPool>) -> Arc<BuildSlot<PipelineResult>> {
		let output_mask = program.shader.reflection.outputs.iter().fold(0u32, |mask, output| mask | ((1u32 << output.count.min(MAXIMUM_COLOR_ATTACHMENT_COUNT as u32)) - 1) << output.location.min(MAXIMUM_COLOR_ATTACHMENT_COUNT as u32)) as u8;
		let state = &descriptor.state;
		let color_attachment_mask = state.color_attachment_mask & output_mask;
		let screen_function = program.shader.fragment.screen_function.as_ref().filter(|_| is_screen);
		let key = PipelineKey {
			program: descriptor.program,
			vertex_layout: descriptor.vertex_layout,
			blend: state.blend,
			color_write: state.color_write,
			color_attachment_mask,
			is_alpha_to_coverage: state.is_alpha_to_coverage,
			target: descriptor.target,
			is_screen_function: screen_function.is_some(),
		};
		if let Some(slot) = self.state_table.get(&key) {
			return slot.clone();
		}
		let (attribute_list, layout_list, _) = plan_vertex_input(program, layout);
		let plan = PipelinePlan {
			label: String::from(label),
			vertex_function: program.shader.vertex_function.clone(),
			fragment_function: screen_function.unwrap_or(&program.shader.fragment.function).clone(),
			attribute_list,
			layout_list,
			blend: state.blend,
			color_write: state.color_write,
			color_attachment_mask,
			is_alpha_to_coverage: state.is_alpha_to_coverage,
			target: descriptor.target,
		};
		let slot = BuildSlot::new();
		self.state_table.insert(key, slot.clone());
		let device = self.device.clone();
		match worker {
			Some(worker) => {
				let worker_slot = slot.clone();
				worker.run(move || worker_slot.finish(build_pipeline(&device, &plan)));
			}
			None => {
				slot.finish(build_pipeline(&device, &plan));
			}
		}
		slot
	}

	//==============================================================================
	/// 미리 짓기. (일꾼에게 맡기고 돌아온다)
	/// - 서술자에는 화면인지가 없다. 화면과 꼴이 같고 화면의 함수가 따로 있는 셰이더면 둘 다 짓는다.
	///
	/// # 인자
	/// - `screen_target`: 화면의 꼴.
	//==============================================================================
	pub(crate) fn prepare(&mut self, descriptor: &PipelineDescriptor, label: &str, program: &Program, layout: &VertexLayout, screen_target: &TargetSignature, worker: &mut WorkerPool) {
		for is_screen in [false, true] {
			let is_needed = !is_screen || program.shader.fragment.screen_function.is_some() && descriptor.target == *screen_target;
			if is_needed && !self.selected_table.contains_key(&(*descriptor, is_screen)) {
				self.open_state(descriptor, label, program, layout, is_screen, Some(worker));
			}
		}
	}

	//==============================================================================
	/// 그릴 파이프라인 짓기. (맡긴 것이 있으면 끝나기를 기다린다)
	//==============================================================================
	pub(crate) fn select(&mut self, descriptor: &PipelineDescriptor, label: &str, program: &Program, layout: &VertexLayout, is_screen: bool) -> Result<Arc<SelectedPipeline>, String> {
		let pipeline = self.open_state(descriptor, label, program, layout, is_screen, None).wait()?;
		let state = &descriptor.state;
		// 화면은 뷰포트가 위아래를 한 번 더 뒤집어 감는 방향이 판과 반대다.
		let is_front_clockwise = state.is_front_counter_clockwise != is_screen;
		let is_filled = matches!(state.topology, Topology::Triangles | Topology::TriangleStrip);
		let selected = Arc::new(SelectedPipeline {
			descriptor: *descriptor,
			pipeline,
			depth_stencil: self.find_depth_stencil(read_effective_depth_stencil(state, &descriptor.target))?,
			cull_mode: match state.cull {
				None => MTLCullMode::None,
				Some(Face::Front) => MTLCullMode::Front,
				Some(Face::Back) => MTLCullMode::Back,
			},
			winding: if is_front_clockwise { MTLWinding::Clockwise } else { MTLWinding::CounterClockwise },
			// GL 의 깊이 밀기(POLYGON_OFFSET_FILL)는 채운 삼각형에만 듣는다.
			depth_bias: state.depth_bias.filter(|_| is_filled).map_or([0.0; 2], |[factor, units]| [f32::from_bits(units), f32::from_bits(factor)]),
			primitive_type: read_primitive_type(state.topology),
			vertex_buffer_count: layout.buffer_layout_list.len() as u32,
			has_constant_attribute: plan_vertex_input(program, layout).2,
			reads_screen_height: is_screen && program.shader.fragment.reads_screen_height,
		});
		self.selected_table.insert((*descriptor, is_screen), selected.clone());
		Ok(selected)
	}

	//==============================================================================
	/// 깊이와 스텐실 상태. (없으면 짓는다)
	//==============================================================================
	pub(crate) fn find_depth_stencil(&mut self, key: (Option<(CompareFunction, bool)>, Option<StencilFaces>)) -> Result<MetalDepthStencil, String> {
		if let Some(state) = self.depth_stencil_table.get(&key) {
			return Ok(state.clone());
		}
		let descriptor = MTLDepthStencilDescriptor::new();
		let (compare, is_depth_written) = key.0.map_or((MTLCompareFunction::Always, false), |(compare, is_written)| (read_compare_function(compare), is_written));
		descriptor.setDepthCompareFunction(compare);
		descriptor.setDepthWriteEnabled(is_depth_written);
		if let Some(stencil) = &key.1 {
			let create_face = |face: &StencilFace| {
				let face_descriptor = MTLStencilDescriptor::new();
				face_descriptor.setStencilCompareFunction(read_compare_function(face.compare));
				face_descriptor.setStencilFailureOperation(read_stencil_operation(face.operations[0]));
				face_descriptor.setDepthFailureOperation(read_stencil_operation(face.operations[1]));
				face_descriptor.setDepthStencilPassOperation(read_stencil_operation(face.operations[2]));
				face_descriptor.setReadMask(u32::from(stencil.read_mask));
				face_descriptor.setWriteMask(u32::from(stencil.write_mask));
				face_descriptor
			};
			descriptor.setFrontFaceStencil(Some(&create_face(&stencil.front)));
			descriptor.setBackFaceStencil(Some(&create_face(&stencil.back)));
		}
		let state = self.device.newDepthStencilStateWithDescriptor(&descriptor).ok_or_else(|| String::from("Metal 장치: 깊이와 스텐실 상태를 짓지 못했습니다."))?;
		self.depth_stencil_table.insert(key, state.clone());
		Ok(state)
	}

	//==============================================================================
	/// 지운 프로그램의 파이프라인 놓기.
	//==============================================================================
	pub(crate) fn forget_program(&mut self, program: ProgramHandle) {
		self.selected_table.retain(|(descriptor, _), _| descriptor.program != program);
		self.state_table.retain(|key, _| key.program != program);
	}
}
