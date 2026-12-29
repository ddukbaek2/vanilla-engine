//==============================================================================
//! 파이프라인. (짓기와 기억)
//! - 트레이트의 PipelineDescriptor 를 열쇠로 고른 것(SelectedPipeline)을 기억한다. 파이프라인은 번호 없는 꼴(PipelineShape)마다 하나이고 ShaderBuilder(backends/shared)가 든다.
//! - 짓기는 PipelinePlan 하나에 모두 담아 넘긴다. 어느 스레드에서나 지을 수 있어, 꾸러미에 적힌 것(ShaderPipeline)과 prepare_pipeline 은 일꾼에게 맡긴다. set_pipeline 은 이미 있으면 그대로 쓰고, 짓는 중이면 그것만 기다리고, 없으면 그 자리에서 짓는다.
//! - 앞면의 방향은 RenderState 와 반대로 건다. 판의 첫 행에 GL 의 아래가 오는데 Vulkan 은 첫 행을 위로 보고 감는 방향을 잰다.
//! - 셰이더의 속성 가운데 정점 묶음에 없는 자리는 고정 값의 버퍼에서 읽는다. 그 버퍼는 묶음의 칸 다음 번호에 걸음 0 으로 걸고, 값은 구운 자리의 차례로 놓는다. (프로그램이 고른 자리가 꼴에 들지 않게)
//! - 정수를 실수로 읽는 정점 형식(USCALED)을 받지 않는 GPU 에서는 그 속성을 정수로 받는 변형의 셰이더로 짓는다.
//==============================================================================
use crate::builder::{BuiltShader, Program, ShaderBuilder};
use crate::descriptors::{LayoutKey, LayoutObject};
use crate::format::{read_blend_factor, read_blend_operation, read_compare_function, read_sample_flags, read_stencil_operation, read_topology, read_vertex_format};
use crate::gpu::{explain, Gpu};
use crate::renderpass::{count_color_attachments, RenderPassPlan, RenderPassTable};
use ash::vk;
use std::rc::Rc;
use std::sync::Arc;
use vanilla::graphicsdevice::shaderpack::{ShaderCode, ShaderComponent, ShaderPipeline, ShaderReflection, SourceHash};
use vanilla::graphicsdevice::{Face, PipelineDescriptor, ProgramHandle, RenderState, StencilFace, TargetSignature, Topology, VertexBufferLayout, VertexFormat};
use vanilla_backendshared::{is_alpha_ignored, list_baked_attributes, match_attributes, reduce_state, AttributeMatch, QuickTable, VertexLayout, CONSTANT_ATTRIBUTE_BYTE_COUNT};

/// 가까이 고른 것으로 기억하는 파이프라인의 수.
const RECENT_PIPELINE_COUNT: usize = 4;
/// 두 단계의 함수의 이름.
const ENTRY_NAME: &std::ffi::CStr = c"main";

/// 파이프라인 하나. (마지막으로 놓이면 버린다, 놓는 때는 GPU 가 다 쓴 뒤다)
pub(crate) struct PipelineObject {
	gpu: Arc<Gpu>,
	pub(crate) pipeline: vk::Pipeline,
}

impl Drop for PipelineObject {
	//==============================================================================
	/// 버리기. (ShaderBuilder 가 장치와 함께 끝까지 든다)
	//==============================================================================
	fn drop(&mut self) {
		// SAFETY: 이 장치의 것을 한 번 버린다.
		unsafe {
			self.gpu.device.destroy_pipeline(self.pipeline, None);
		}
	}
}

/// 정점 속성 하나의 읽기.
#[derive(Clone, PartialEq, Eq, Hash)]
struct AttributePlan {
	location: u32,
	format: vk::Format,
	buffer_slot: u32,
	byte_offset: u32,
}

/// 정점 버퍼의 칸 하나.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct SlotPlan {
	stride: u32,
	is_per_instance: bool,
}

/// 정점 묶음을 읽는 법.
struct VertexPlan {
	/// 속성. (자리의 차례)
	attribute_list: Vec<AttributePlan>,
	/// 칸. (고정 값의 버퍼는 맨 뒤다)
	slot_list: Vec<SlotPlan>,
	/// 정수로 넣는 실수 속성의 이름.
	integer_attribute_list: Vec<String>,
	has_constant_attribute: bool,
}

/// 파이프라인의 꼴. (같으면 하나를 나눠 쓴다)
/// - 번호(손잡이)가 없다. 그래서 프로그램을 지우고 다시 지어도, 꾸러미를 보고 프로그램보다 먼저 지은 것도 같은 꼴이다.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct PipelineShape {
	/// 정점과 조각 글의 해시.
	hashes: [SourceHash; 2],
	attribute_list: Vec<AttributePlan>,
	slot_list: Vec<SlotPlan>,
	integer_attribute_list: Vec<String>,
	/// 고정 상태. (뜻이 없는 차이는 지운 것)
	state: RenderState,
	target: TargetSignature,
}

impl PipelineShape {
	//==============================================================================
	/// 판의 꼴.
	//==============================================================================
	pub(crate) fn get_target(&self) -> &TargetSignature {
		&self.target
	}

	//==============================================================================
	/// 색 판마다 섞기나 쓰는 채널이 다른지. (independentBlend 를 받지 않는 GPU 는 짓지 못한다)
	//==============================================================================
	pub(crate) fn mixes_blend_states(&self) -> bool {
		let blend_list = describe_blend(&self.state, &self.target);
		blend_list.iter().any(|blend| read_blend_key(blend) != read_blend_key(&blend_list[0]))
	}
}

//==============================================================================
/// 섞기의 상태를 견줄 수 있는 꼴로.
//==============================================================================
fn read_blend_key(blend: &vk::PipelineColorBlendAttachmentState) -> [i32; 8] {
	[blend.blend_enable as i32, blend.src_color_blend_factor.as_raw(), blend.dst_color_blend_factor.as_raw(), blend.color_blend_op.as_raw(), blend.src_alpha_blend_factor.as_raw(), blend.dst_alpha_blend_factor.as_raw(), blend.alpha_blend_op.as_raw(), blend.color_write_mask.as_raw() as i32]
}

/// 파이프라인을 짓는 데 드는 것 모두. (다른 스레드로 넘긴다)
pub(crate) struct PipelinePlan {
	pub(crate) gpu: Arc<Gpu>,
	pub(crate) render_passes: Arc<RenderPassTable>,
	pub(crate) label: String,
	pub(crate) layout: Arc<LayoutObject>,
	pub(crate) code: Arc<ShaderCode>,
	pub(crate) shape: PipelineShape,
}

/// 파이프라인 하나에 드는 것. (프로그램의 것과 장치가 스스로 그리는 네모의 것이 같이 쓴다)
pub(crate) struct StateParts<'a> {
	pub(crate) label: &'a str,
	pub(crate) layout: vk::PipelineLayout,
	pub(crate) vertex_code: &'a [u8],
	/// 조각 셰이더. (비면 없다)
	pub(crate) fragment_code: &'a [u8],
	pub(crate) binding_list: &'a [vk::VertexInputBindingDescription],
	pub(crate) attribute_list: &'a [vk::VertexInputAttributeDescription],
	pub(crate) topology: vk::PrimitiveTopology,
	pub(crate) rasterizer: vk::PipelineRasterizationStateCreateInfo<'a>,
	pub(crate) depth_stencil: vk::PipelineDepthStencilStateCreateInfo<'a>,
	/// 색 판마다의 섞기.
	pub(crate) blend_list: &'a [vk::PipelineColorBlendAttachmentState],
	pub(crate) is_alpha_to_coverage: bool,
	pub(crate) target: &'a TargetSignature,
	/// 창의 버퍼에 그리는 것이면 그 형식.
	pub(crate) window_format: Option<vk::Format>,
}

//==============================================================================
/// 셰이더 하나를 모듈로.
//==============================================================================
fn create_module(gpu: &Gpu, bytes: &[u8]) -> Result<vk::ShaderModule, vk::Result> {
	let word_list: Vec<u32> = bytes.chunks_exact(4).map(|word| u32::from_le_bytes([word[0], word[1], word[2], word[3]])).collect();
	// SAFETY: 도구가 검사한 SPIR-V 이고, 글은 부르는 동안 산다.
	unsafe { gpu.device.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&word_list), None) }
}

//==============================================================================
/// 파이프라인 짓기. (어느 스레드에서나)
//==============================================================================
pub(crate) fn create_state(gpu: &Arc<Gpu>, render_passes: &RenderPassTable, parts: &StateParts) -> Result<Arc<PipelineObject>, String> {
	let render_pass = render_passes.find(&RenderPassPlan { window_format: parts.window_format, ..RenderPassPlan::new(*parts.target) })?;
	let mut module_list: Vec<vk::ShaderModule> = Vec::new();
	let mut result = Ok(());
	for bytes in [parts.vertex_code, parts.fragment_code] {
		if !bytes.is_empty() && result.is_ok() {
			result = create_module(gpu, bytes).map(|module| module_list.push(module));
		}
	}
	let stage_list: Vec<vk::PipelineShaderStageCreateInfo> = module_list.iter().zip([vk::ShaderStageFlags::VERTEX, vk::ShaderStageFlags::FRAGMENT]).map(|(module, stage)| vk::PipelineShaderStageCreateInfo::default().stage(stage).module(*module).name(ENTRY_NAME)).collect();
	let vertex_input = vk::PipelineVertexInputStateCreateInfo::default().vertex_binding_descriptions(parts.binding_list).vertex_attribute_descriptions(parts.attribute_list);
	let input_assembly = vk::PipelineInputAssemblyStateCreateInfo::default().topology(parts.topology);
	let viewport = vk::PipelineViewportStateCreateInfo::default().viewport_count(1).scissor_count(1);
	let multisample = vk::PipelineMultisampleStateCreateInfo::default().rasterization_samples(read_sample_flags(u32::from(parts.target.sample_count))).alpha_to_coverage_enable(parts.is_alpha_to_coverage);
	let color_blend = vk::PipelineColorBlendStateCreateInfo::default().attachments(parts.blend_list);
	let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&[vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR, vk::DynamicState::STENCIL_REFERENCE, vk::DynamicState::BLEND_CONSTANTS]);
	// 표본이 하나인 판의 선은 OpenGL 의 법으로 그린다. (표본이 여럿이면 OpenGL 도 네모로 덮는다)
	let is_line = [vk::PrimitiveTopology::LINE_LIST, vk::PrimitiveTopology::LINE_STRIP].contains(&parts.topology);
	let mut line_state = vk::PipelineRasterizationLineStateCreateInfoEXT::default().line_rasterization_mode(vk::LineRasterizationModeEXT::BRESENHAM);
	let mut rasterizer = parts.rasterizer;
	if is_line && parts.target.sample_count <= 1 && !parts.is_alpha_to_coverage && gpu.features.has_bresenham_lines {
		rasterizer = rasterizer.push_next(&mut line_state);
	}
	let information = vk::GraphicsPipelineCreateInfo::default()
		.stages(&stage_list)
		.vertex_input_state(&vertex_input)
		.input_assembly_state(&input_assembly)
		.viewport_state(&viewport)
		.rasterization_state(&rasterizer)
		.multisample_state(&multisample)
		.depth_stencil_state(&parts.depth_stencil)
		.color_blend_state(&color_blend)
		.dynamic_state(&dynamic)
		.layout(parts.layout)
		.render_pass(render_pass);
	// SAFETY: 서술자가 가리키는 것은 부르는 동안 살아 있고, 모듈은 지은 뒤에는 쓰이지 않는다. 기억(VkPipelineCache)은 안에서 잠근다.
	let result = unsafe {
		let result = result.and_then(|_| gpu.device.create_graphics_pipelines(gpu.pipeline_cache, &[information], None).map_err(|(_, error)| error));
		for module in module_list {
			gpu.device.destroy_shader_module(module, None);
		}
		result
	};
	let pipeline = explain(&format!("프로그램 '{}' 의 파이프라인 짓기", parts.label), result)?.first().copied().unwrap_or_default();
	gpu.set_label(pipeline, parts.label);
	Ok(Arc::new(PipelineObject { gpu: gpu.clone(), pipeline }))
}

//==============================================================================
/// 섞지 않고 쓰는 채널만 고른 상태.
//==============================================================================
pub(crate) fn create_plain_blend(color_write: [bool; 4]) -> vk::PipelineColorBlendAttachmentState {
	let channel_list = [vk::ColorComponentFlags::R, vk::ColorComponentFlags::G, vk::ColorComponentFlags::B, vk::ColorComponentFlags::A];
	let color_write_mask = channel_list.into_iter().zip(color_write).filter(|(_, is_written)| *is_written).fold(vk::ColorComponentFlags::empty(), |mask, (channel, _)| mask | channel);
	vk::PipelineColorBlendAttachmentState::default().color_write_mask(color_write_mask)
}

//==============================================================================
/// 섞기. (색 판마다, 그리지 않는 색 판은 쓰는 채널이 없다)
//==============================================================================
fn describe_blend(state: &RenderState, target: &TargetSignature) -> Vec<vk::PipelineColorBlendAttachmentState> {
	target.colors[..count_color_attachments(target)].iter().enumerate().map(|(index, format)| {
		let Some(format) = format.filter(|_| state.color_attachment_mask & 1 << index != 0) else {
			return create_plain_blend([false; 4]);
		};
		let attachment = create_plain_blend(state.color_write);
		// 정수 판은 GL 도 섞지 않는다.
		let Some(blend) = state.blend.filter(|_| !format.is_integer()) else {
			return attachment;
		};
		let is_target_opaque = is_alpha_ignored(format);
		attachment
			.blend_enable(true)
			.src_color_blend_factor(read_blend_factor(blend.color[0], false, is_target_opaque))
			.dst_color_blend_factor(read_blend_factor(blend.color[1], false, is_target_opaque))
			.color_blend_op(read_blend_operation(blend.operation[0]))
			.src_alpha_blend_factor(read_blend_factor(blend.alpha[0], true, is_target_opaque))
			.dst_alpha_blend_factor(read_blend_factor(blend.alpha[1], true, is_target_opaque))
			.alpha_blend_op(read_blend_operation(blend.operation[1]))
	}).collect()
}

//==============================================================================
/// 깊이와 스텐실. (기준값은 그릴 때 건다)
//==============================================================================
fn describe_depth_stencil(state: &RenderState) -> vk::PipelineDepthStencilStateCreateInfo<'static> {
	let read_face = |select: fn(&vanilla::graphicsdevice::StencilFaces) -> &StencilFace| state.stencil.as_ref().map_or_else(vk::StencilOpState::default, |stencil| {
		let face = select(stencil);
		vk::StencilOpState { fail_op: read_stencil_operation(face.operations[0]), depth_fail_op: read_stencil_operation(face.operations[1]), pass_op: read_stencil_operation(face.operations[2]), compare_op: read_compare_function(face.compare), compare_mask: u32::from(stencil.read_mask), write_mask: u32::from(stencil.write_mask), reference: 0 }
	});
	vk::PipelineDepthStencilStateCreateInfo::default()
		.depth_test_enable(state.depth.is_some())
		.depth_write_enable(state.depth.is_some_and(|(_, is_written)| is_written))
		.depth_compare_op(state.depth.map_or(vk::CompareOp::ALWAYS, |(compare, _)| read_compare_function(compare)))
		.stencil_test_enable(state.stencil.is_some())
		.front(read_face(|stencil| &stencil.front))
		.back(read_face(|stencil| &stencil.back))
}

//==============================================================================
/// 래스터. (앞면의 방향은 반대로 건다)
//==============================================================================
fn describe_rasterizer(state: &RenderState) -> vk::PipelineRasterizationStateCreateInfo<'static> {
	let is_point = state.topology == Topology::Points;
	// GL 의 깊이 밀기(POLYGON_OFFSET_FILL)는 채운 삼각형에만 듣는다.
	let is_filled = matches!(state.topology, Topology::Triangles | Topology::TriangleStrip);
	let depth_bias = state.depth_bias.filter(|_| is_filled).map(|bias| bias.map(f32::from_bits));
	let [factor, units] = depth_bias.unwrap_or_default();
	vk::PipelineRasterizationStateCreateInfo::default()
		.polygon_mode(vk::PolygonMode::FILL)
		.cull_mode(match state.cull {
			Some(Face::Front) if !is_point => vk::CullModeFlags::FRONT,
			Some(Face::Back) if !is_point => vk::CullModeFlags::BACK,
			_ => vk::CullModeFlags::NONE,
		})
		.front_face(if state.is_front_counter_clockwise { vk::FrontFace::CLOCKWISE } else { vk::FrontFace::COUNTER_CLOCKWISE })
		.depth_bias_enable(depth_bias.is_some())
		.depth_bias_constant_factor(units)
		.depth_bias_slope_factor(factor)
		.line_width(1.0)
}

//==============================================================================
/// 계획대로 파이프라인 짓기. (어느 스레드에서나)
//==============================================================================
pub(crate) fn build_pipeline(plan: &PipelinePlan) -> Result<Arc<PipelineObject>, String> {
	let shape = &plan.shape;
	let integer_attribute_list: Vec<&str> = shape.integer_attribute_list.iter().map(String::as_str).collect();
	let add_label = |error: String| format!("Vulkan 장치: 프로그램 '{}' 의 파이프라인을 짓지 못했습니다. {}", plan.label, error);
	let [vertex_code, fragment_code] = plan.code.find_stages(&integer_attribute_list, shape.state.topology == Topology::Points).map_err(add_label)?;
	if !plan.gpu.features.has_independent_blend && shape.mixes_blend_states() {
		return Err(add_label(String::from("이 GPU 는 색 판마다 다른 섞기와 쓰는 채널을 받지 않습니다.")));
	}
	let binding_list: Vec<vk::VertexInputBindingDescription> = (0..).zip(&shape.slot_list).map(|(binding, slot)| vk::VertexInputBindingDescription { binding, stride: slot.stride, input_rate: if slot.is_per_instance { vk::VertexInputRate::INSTANCE } else { vk::VertexInputRate::VERTEX } }).collect();
	let attribute_list: Vec<vk::VertexInputAttributeDescription> = shape.attribute_list.iter().map(|attribute| vk::VertexInputAttributeDescription { location: attribute.location, binding: attribute.buffer_slot, format: attribute.format, offset: attribute.byte_offset }).collect();
	create_state(&plan.gpu, &plan.render_passes, &StateParts {
		label: &plan.label,
		layout: plan.layout.layout,
		vertex_code,
		fragment_code,
		binding_list: &binding_list,
		attribute_list: &attribute_list,
		topology: read_topology(shape.state.topology),
		rasterizer: describe_rasterizer(&shape.state),
		depth_stencil: describe_depth_stencil(&shape.state),
		blend_list: &describe_blend(&shape.state, &shape.target),
		is_alpha_to_coverage: shape.state.is_alpha_to_coverage && shape.target.sample_count > 1,
		target: &shape.target,
		window_format: None,
	})
}

//==============================================================================
/// 맞댄 속성을 Vulkan 의 입력으로.
///
/// # 인자
/// - `reflection`: 되비추기 자료.
/// - `attribute_match`: 셰이더의 속성마다 묶음에서 읽을 것.
/// - `buffer_layout_list`: 묶음의 칸마다의 걸음.
/// - `has_scaled_attributes`: 정수를 실수로 읽는 형식을 받는지.
//==============================================================================
fn plan_vertex_input(reflection: &ShaderReflection, attribute_match: AttributeMatch, buffer_layout_list: &[VertexBufferLayout], has_scaled_attributes: bool) -> VertexPlan {
	let mut slot_list: Vec<SlotPlan> = attribute_match.stride_list.iter().enumerate().map(|(slot, stride)| SlotPlan { stride: *stride, is_per_instance: buffer_layout_list.get(slot).is_some_and(|layout| layout.is_per_instance) }).collect();
	let constant_slot = slot_list.len() as u32;
	if attribute_match.has_constant_attribute {
		slot_list.push(SlotPlan { stride: 0, is_per_instance: false });
	}
	let mut plan = VertexPlan { attribute_list: Vec::with_capacity(attribute_match.attribute_list.len()), slot_list, integer_attribute_list: Vec::new(), has_constant_attribute: attribute_match.has_constant_attribute };
	for (binding, attribute) in &attribute_match.attribute_list {
		let location = binding.baked_location;
		let Some(attribute) = attribute else {
			let format = match binding.component {
				ShaderComponent::Int => vk::Format::R32G32B32A32_SINT,
				ShaderComponent::Uint | ShaderComponent::Bool => vk::Format::R32G32B32A32_UINT,
				ShaderComponent::Float => vk::Format::R32G32B32A32_SFLOAT,
			};
			plan.attribute_list.push(AttributePlan { location, format, buffer_slot: constant_slot, byte_offset: location * CONSTANT_ATTRIBUTE_BYTE_COUNT });
			continue;
		};
		let is_scaled = attribute.format == VertexFormat::Uscaled16x4 && binding.component == ShaderComponent::Float;
		if is_scaled && !has_scaled_attributes {
			let name = &reflection.attributes[binding.attribute_index].name;
			if !plan.integer_attribute_list.contains(name) {
				plan.integer_attribute_list.push(name.clone());
			}
		}
		let is_integer_read = attribute.format == VertexFormat::Uscaled16x4 && (!is_scaled || !has_scaled_attributes);
		plan.attribute_list.push(AttributePlan { location, format: read_vertex_format(attribute.format, is_integer_read), buffer_slot: attribute.buffer_slot, byte_offset: attribute.offset });
	}
	plan.attribute_list.sort_by_key(|attribute| attribute.location);
	plan.integer_attribute_list.sort();
	plan
}

//==============================================================================
/// 꼴 짓기. (고정 상태에서 이 판과 셰이더에 뜻이 없는 것을 지운다)
//==============================================================================
fn describe_pipeline(shader: &BuiltShader, vertex_plan: VertexPlan, state: &RenderState, target: &TargetSignature) -> PipelineShape {
	PipelineShape { hashes: shader.hashes, attribute_list: vertex_plan.attribute_list, slot_list: vertex_plan.slot_list, integer_attribute_list: vertex_plan.integer_attribute_list, state: reduce_state(state, &shader.reflection, target), target: *target }
}

//==============================================================================
/// 꾸러미에 적힌 파이프라인의 꼴. (그릴 때 고른 것과 같은 꼴이 나온다)
///
/// # 인자
/// - `shader`: 찾은 셰이더.
/// - `pipeline`: 적힌 것. (속성의 자리가 구운 자리다)
/// - `screen_target`: 이 장치의 화면의 꼴.
/// - `has_scaled_attributes`: 정수를 실수로 읽는 형식을 받는지.
//==============================================================================
pub(crate) fn describe_packed_pipeline(shader: &BuiltShader, pipeline: &ShaderPipeline, screen_target: &TargetSignature, has_scaled_attributes: bool) -> PipelineShape {
	let attribute_match = match_attributes(&list_baked_attributes(&shader.reflection), &pipeline.attributes, &pipeline.layouts);
	let vertex_plan = plan_vertex_input(&shader.reflection, attribute_match, &pipeline.layouts, has_scaled_attributes);
	describe_pipeline(shader, vertex_plan, &pipeline.state, if pipeline.is_screen { screen_target } else { &pipeline.target })
}

/// 고른 파이프라인. (그리기 앞에 거는 것 모두)
pub(crate) struct SelectedPipeline {
	pub(crate) descriptor: PipelineDescriptor,
	pub(crate) pipeline: Arc<PipelineObject>,
	pub(crate) layout: Arc<LayoutObject>,
	/// 묶음의 칸의 수. (고정 값의 버퍼는 그다음 번호다)
	pub(crate) slot_count: usize,
	/// 고정 값의 버퍼를 읽는지.
	pub(crate) has_constant_attribute: bool,
}

/// 고른 파이프라인의 기억. (파이프라인은 ShaderBuilder 가 든다)
pub(crate) struct PipelineCache {
	builder: Arc<ShaderBuilder>,
	has_scaled_attributes: bool,
	selected_table: QuickTable<PipelineDescriptor, Rc<SelectedPipeline>>,
	/// 가까이 고른 것들. (그리기마다 몇 개를 번갈아 고르는 흔한 때에, 큰 열쇠를 해시하지 않고 견주기만 한다)
	recent_list: [Option<Rc<SelectedPipeline>>; RECENT_PIPELINE_COUNT],
	/// 다음에 덮을 칸.
	recent_index: usize,
}

impl PipelineCache {
	//==============================================================================
	/// 빈 기억.
	//==============================================================================
	pub(crate) fn new(builder: Arc<ShaderBuilder>, has_scaled_attributes: bool) -> PipelineCache {
		PipelineCache { builder, has_scaled_attributes, selected_table: QuickTable::default(), recent_list: [const { None }; RECENT_PIPELINE_COUNT], recent_index: 0 }
	}

	//==============================================================================
	/// 기억한 것 찾기. (가까이 고른 것부터)
	//==============================================================================
	#[inline]
	pub(crate) fn find(&mut self, descriptor: &PipelineDescriptor) -> Option<Rc<SelectedPipeline>> {
		if let Some(selected) = self.recent_list.iter().flatten().find(|selected| selected.descriptor == *descriptor) {
			return Some(selected.clone());
		}
		let selected = self.selected_table.get(descriptor)?.clone();
		self.recent_list[self.recent_index] = Some(selected.clone());
		self.recent_index = (self.recent_index + 1) % RECENT_PIPELINE_COUNT;
		Some(selected)
	}

	//==============================================================================
	/// 그릴 파이프라인의 정점 입력. (프로그램이 고른 자리로 묶음의 속성을 찾는다)
	//==============================================================================
	fn plan_program_input(&self, program: &Program, layout: &VertexLayout) -> VertexPlan {
		plan_vertex_input(&program.shader.reflection, match_attributes(&program.attribute_list, &layout.attribute_list, &layout.buffer_layout_list), &layout.buffer_layout_list, self.has_scaled_attributes)
	}

	//==============================================================================
	/// 미리 짓기. (일꾼에게 맡기고 돌아온다, 짓지 못한 까닭은 고를 때 준다)
	///
	/// # 인자
	/// - `descriptor`: 파이프라인.
	/// - `label`: 프로그램의 이름.
	/// - `program`: 다 지은 프로그램.
	/// - `layout`: 정점 묶음의 꼴.
	//==============================================================================
	pub(crate) fn prepare(&mut self, descriptor: &PipelineDescriptor, label: &str, program: &Program, layout: &VertexLayout) {
		if self.selected_table.contains_key(descriptor) {
			return;
		}
		let vertex_plan = self.plan_program_input(program, layout);
		self.builder.prepare_pipeline(label, &program.shader, describe_pipeline(&program.shader, vertex_plan, &descriptor.state, &descriptor.target));
	}

	//==============================================================================
	/// 그릴 파이프라인 고르기. (이미 지었으면 그대로 쓰고, 일꾼이 짓는 중이면 끝나기를 기다리고, 아니면 그 자리에서 짓는다)
	///
	/// # 인자
	/// - `descriptor`: 파이프라인.
	/// - `label`: 프로그램의 이름.
	/// - `program`: 다 지은 프로그램.
	/// - `layout`: 정점 묶음의 꼴.
	///
	/// # 돌려줌
	/// 고른 것과, 이미 지어져 있었는지. 짓지 못하면 까닭.
	//==============================================================================
	pub(crate) fn select(&mut self, descriptor: &PipelineDescriptor, label: &str, program: &Program, layout: &VertexLayout) -> Result<(Rc<SelectedPipeline>, bool), String> {
		let vertex_plan = self.plan_program_input(program, layout);
		let has_constant_attribute = vertex_plan.has_constant_attribute;
		let slot_count = vertex_plan.slot_list.len() - usize::from(has_constant_attribute);
		let slot = self.builder.open_pipeline(label, &program.shader, describe_pipeline(&program.shader, vertex_plan, &descriptor.state, &descriptor.target))?;
		let is_ready = slot.is_finished();
		let selected = Rc::new(SelectedPipeline { descriptor: *descriptor, pipeline: slot.wait()?, layout: self.builder.get_backend().find_layout(LayoutKey::new(&program.shader.reflection))?, slot_count, has_constant_attribute });
		self.selected_table.insert(*descriptor, selected.clone());
		Ok((selected, is_ready))
	}

	//==============================================================================
	/// 지운 프로그램의 것 잊기. (지은 파이프라인은 남아, 같은 셰이더를 다시 지으면 그대로 쓴다)
	//==============================================================================
	pub(crate) fn forget_program(&mut self, program: ProgramHandle) {
		self.recent_list = [const { None }; RECENT_PIPELINE_COUNT];
		self.selected_table.retain(|descriptor, _| descriptor.program != program);
	}
}
