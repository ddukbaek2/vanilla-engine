//==============================================================================
//! 파이프라인과 뿌리 서명. (짓기와 기억)
//! - 뿌리 서명은 되비추기 자료로 짓는다. (shaderpack.rs 의 머리말) 단계마다 텍스처의 표와 샘플러의 표가 하나씩이고, 샘플러 유니폼마다 범위 하나다. 유니폼 블록은 주소를 바로 건다. 꼴이 같은 프로그램은 서명을 나눠 쓴다.
//! - 트레이트의 PipelineDescriptor 를 열쇠로 기억한다. 도형의 이어짐만 다른 것은 상태 객체를 나눠 쓴다.
//! - 짓기는 PipelinePlan 하나에 모두 담아 넘긴다. 어느 스레드에서나 지을 수 있어, prepare_pipeline 은 일꾼에게 맡기고 set_pipeline 은 그 자리에서 짓거나 맡긴 것이 끝나기를 기다린다.
//! - 앞면의 방향은 RenderState 와 반대로 건다. 구운 정점 셰이더가 끝에서 y 를 뒤집기 때문이다.
//! - 셰이더의 속성 가운데 정점 묶음에 없는 자리는 고정 값의 버퍼에서 읽는다. 그 버퍼는 묶음의 칸 다음 번호에 걸음 0 으로 건다.
//! - 점은 점마다 사각형 하나를 인스턴스로 펼치는 변형으로 그린다. 그래서 정점마다의 속성도 인스턴스마다 넘어가게 짓는다.
//==============================================================================
use crate::format::{find_format_set, is_alpha_ignored, read_alpha_blend_factor, read_blend_operation, read_color_blend_factor, read_compare_function, read_stencil_operation, read_topology, read_vertex_format};
use crate::memory::{explain, set_label, take_result, Graveyard, Retired};
use crate::program::Program;
use crate::quicktable::QuickTable;
use crate::vertexinput::VertexLayout;
use crate::worker::{BuildSlot, WorkerPool};
use std::mem::ManuallyDrop;
use std::rc::Rc;
use std::sync::Arc;
use vanilla::graphicsdevice::shaderpack::{ShaderCode, ShaderComponent, FRAGMENT_STAGE, POINT_CONSTANT_BINDING, POINT_CONSTANT_SPACE, VERTEX_STAGE};
use vanilla::graphicsdevice::{BlendFactor, BlendState, Face, PipelineDescriptor, ProgramHandle, RenderState, StencilFace, TargetSignature, TextureFormat, Topology, VertexFormat, MAXIMUM_COLOR_ATTACHMENT_COUNT};
use windows::core::{Interface, PCSTR};
use windows::Win32::Graphics::Direct3D::{ID3DBlob, D3D_PRIMITIVE_TOPOLOGY};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

/// 고정 정점 속성의 수. (속성 자리마다 실수 넷)
pub(crate) const CONSTANT_ATTRIBUTE_COUNT: usize = 32;
/// 가까이 고른 것으로 기억하는 파이프라인의 수.
const RECENT_PIPELINE_COUNT: usize = 4;

/// 뿌리 서명의 꼴. (같으면 나눠 쓴다)
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
struct RootKey {
	/// 단계마다 느슨한 유니폼 블록의 자리.
	loose_blocks: [Option<u32>; 2],
	/// 이름 있는 블록마다 두 단계의 자리.
	blocks: Vec<[Option<u32>; 2]>,
	/// 단계마다 샘플러의 자리와 수.
	samplers: [Vec<(u32, u32)>; 2],
	is_point: bool,
}

/// 뿌리 서명 하나와 인자의 자리.
pub(crate) struct RootLayout {
	pub(crate) signature: ID3D12RootSignature,
	/// 단계마다 텍스처의 표와 샘플러의 표.
	pub(crate) tables: [Option<[u32; 2]>; 2],
	/// 단계마다 표의 칸 수.
	pub(crate) table_lengths: [usize; 2],
	/// 단계마다 느슨한 유니폼 블록.
	pub(crate) loose_blocks: [Option<u32>; 2],
	/// 이름 있는 블록마다 두 단계의 인자.
	pub(crate) blocks: Vec<[Option<u32>; 2]>,
	/// 점의 상수 넷.
	pub(crate) point_constants: Option<u32>,
}

//==============================================================================
/// 뿌리 서명을 적어 짓기.
//==============================================================================
pub(crate) fn create_root_signature(device: &ID3D12Device, description: &D3D12_ROOT_SIGNATURE_DESC) -> Result<ID3D12RootSignature, String> {
	let (mut blob, mut error_blob): (Option<ID3DBlob>, Option<ID3DBlob>) = (None, None);
	// SAFETY: 서술자와 그 안의 목록은 부르는 동안 살아 있고, 적은 바이트는 덩어리가 쥔다.
	unsafe {
		let result = D3D12SerializeRootSignature(description, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, Some(&mut error_blob));
		if let (true, Some(error_blob)) = (result.is_err(), &error_blob) {
			let text = std::slice::from_raw_parts(error_blob.GetBufferPointer().cast::<u8>(), error_blob.GetBufferSize());
			return Err(format!("DirectX 12 장치: 뿌리 서명을 적지 못했습니다. {}", String::from_utf8_lossy(text).trim_end_matches('\0')));
		}
		explain("뿌리 서명 적기", result)?;
		let blob = take_result("뿌리 서명 적기", blob)?;
		explain("뿌리 서명 짓기", device.CreateRootSignature(0, std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize())))
	}
}

impl RootLayout {
	//==============================================================================
	/// 꼴대로 짓기.
	//==============================================================================
	fn new(device: &ID3D12Device, key: &RootKey) -> Result<RootLayout, String> {
		let visibility_list = [D3D12_SHADER_VISIBILITY_VERTEX, D3D12_SHADER_VISIBILITY_PIXEL];
		// 텍스처는 정점 space0, 조각 space2. 유니폼 블록은 정점 space1, 조각 space3.
		let create_ranges = |stage: usize, kind: D3D12_DESCRIPTOR_RANGE_TYPE| -> Vec<D3D12_DESCRIPTOR_RANGE> { key.samplers[stage].iter().map(|(slot, count)| D3D12_DESCRIPTOR_RANGE { RangeType: kind, NumDescriptors: *count, BaseShaderRegister: *slot, RegisterSpace: stage as u32 * 2, OffsetInDescriptorsFromTableStart: *slot }).collect() };
		let range_list = [VERTEX_STAGE, FRAGMENT_STAGE].map(|stage| [create_ranges(stage, D3D12_DESCRIPTOR_RANGE_TYPE_SRV), create_ranges(stage, D3D12_DESCRIPTOR_RANGE_TYPE_SAMPLER)]);
		let mut parameter_list: Vec<D3D12_ROOT_PARAMETER> = Vec::new();
		let (mut tables, mut table_lengths, mut loose_blocks) = ([None; 2], [0; 2], [None; 2]);
		let mut blocks = vec![[None; 2]; key.blocks.len()];
		// 자주 바뀌는 것부터 앞에 둔다. (느슨한 유니폼, 표, 이름 있는 블록)
		for stage in [VERTEX_STAGE, FRAGMENT_STAGE] {
			if let Some(binding) = key.loose_blocks[stage] {
				loose_blocks[stage] = Some(parameter_list.len() as u32);
				parameter_list.push(create_block_parameter(binding, stage, visibility_list[stage]));
			}
		}
		for stage in [VERTEX_STAGE, FRAGMENT_STAGE] {
			if key.samplers[stage].is_empty() {
				continue;
			}
			tables[stage] = Some([parameter_list.len() as u32, parameter_list.len() as u32 + 1]);
			table_lengths[stage] = key.samplers[stage].iter().map(|(slot, count)| slot + count).max().unwrap_or(0) as usize;
			for ranges in &range_list[stage] {
				parameter_list.push(D3D12_ROOT_PARAMETER { ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE, Anonymous: D3D12_ROOT_PARAMETER_0 { DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE { NumDescriptorRanges: ranges.len() as u32, pDescriptorRanges: ranges.as_ptr() } }, ShaderVisibility: visibility_list[stage] });
			}
		}
		for (block, parameters) in key.blocks.iter().zip(&mut blocks) {
			for stage in [VERTEX_STAGE, FRAGMENT_STAGE] {
				if let Some(binding) = block[stage] {
					parameters[stage] = Some(parameter_list.len() as u32);
					parameter_list.push(create_block_parameter(binding, stage, visibility_list[stage]));
				}
			}
		}
		let point_constants = key.is_point.then_some(parameter_list.len() as u32);
		if key.is_point {
			parameter_list.push(D3D12_ROOT_PARAMETER { ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS, Anonymous: D3D12_ROOT_PARAMETER_0 { Constants: D3D12_ROOT_CONSTANTS { ShaderRegister: POINT_CONSTANT_BINDING, RegisterSpace: POINT_CONSTANT_SPACE, Num32BitValues: 4 } }, ShaderVisibility: D3D12_SHADER_VISIBILITY_VERTEX });
		}
		let description = D3D12_ROOT_SIGNATURE_DESC { NumParameters: parameter_list.len() as u32, pParameters: parameter_list.as_ptr(), NumStaticSamplers: 0, pStaticSamplers: std::ptr::null(), Flags: D3D12_ROOT_SIGNATURE_FLAG_ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT | D3D12_ROOT_SIGNATURE_FLAG_DENY_HULL_SHADER_ROOT_ACCESS | D3D12_ROOT_SIGNATURE_FLAG_DENY_DOMAIN_SHADER_ROOT_ACCESS | D3D12_ROOT_SIGNATURE_FLAG_DENY_GEOMETRY_SHADER_ROOT_ACCESS };
		Ok(RootLayout { signature: create_root_signature(device, &description)?, tables, table_lengths, loose_blocks, blocks, point_constants })
	}
}

//==============================================================================
/// 유니폼 블록 하나의 인자. (주소를 바로 건다)
//==============================================================================
fn create_block_parameter(binding: u32, stage: usize, visibility: D3D12_SHADER_VISIBILITY) -> D3D12_ROOT_PARAMETER {
	D3D12_ROOT_PARAMETER { ParameterType: D3D12_ROOT_PARAMETER_TYPE_CBV, Anonymous: D3D12_ROOT_PARAMETER_0 { Descriptor: D3D12_ROOT_DESCRIPTOR { ShaderRegister: binding, RegisterSpace: stage as u32 * 2 + 1 } }, ShaderVisibility: visibility }
}

/// 정점 속성 하나의 읽기.
#[derive(Clone)]
struct AttributePlan {
	/// 의미의 이름. (0 으로 끝난다)
	semantic_name: String,
	semantic_index: u32,
	format: DXGI_FORMAT,
	buffer_slot: u32,
	byte_offset: u32,
	is_per_instance: bool,
}

/// 정점 묶음을 읽는 법.
struct VertexPlan {
	attribute_list: Vec<AttributePlan>,
	/// 정수로 넣는 실수 속성의 이름.
	integer_attribute_list: Vec<String>,
	/// 묶음의 칸마다의 걸음.
	stride_list: Vec<u32>,
	has_constant_attribute: bool,
}

/// 파이프라인 상태를 짓는 데 드는 것 모두. (다른 스레드로 넘긴다)
struct PipelinePlan {
	label: String,
	signature: ID3D12RootSignature,
	code: Arc<ShaderCode>,
	integer_attribute_list: Vec<String>,
	attribute_list: Vec<AttributePlan>,
	state: RenderState,
	target: TargetSignature,
	has_alpha_factor: bool,
}

/// 상태 객체 하나에 드는 것. (프로그램의 것과 장치가 스스로 그리는 네모의 것이 같이 쓴다)
pub(crate) struct StateParts<'a> {
	pub(crate) label: &'a str,
	pub(crate) signature: &'a ID3D12RootSignature,
	pub(crate) vertex_code: &'a [u8],
	/// 조각 셰이더. (비면 없다)
	pub(crate) fragment_code: &'a [u8],
	pub(crate) element_list: &'a [D3D12_INPUT_ELEMENT_DESC],
	pub(crate) blend: D3D12_BLEND_DESC,
	pub(crate) rasterizer: D3D12_RASTERIZER_DESC,
	pub(crate) depth_stencil: D3D12_DEPTH_STENCIL_DESC,
	pub(crate) topology_type: D3D12_PRIMITIVE_TOPOLOGY_TYPE,
	pub(crate) target: &'a TargetSignature,
}

/// 짓기의 결과.
pub(crate) type PipelineResult = Result<ID3D12PipelineState, String>;

//==============================================================================
/// 상태 객체 짓기. (어느 스레드에서나)
//==============================================================================
pub(crate) fn create_state(device: &ID3D12Device, parts: &StateParts) -> PipelineResult {
	let mut target_format_list = [DXGI_FORMAT_UNKNOWN; MAXIMUM_COLOR_ATTACHMENT_COUNT];
	for (slot, format) in target_format_list.iter_mut().zip(&parts.target.colors) {
		*slot = format.and_then(find_format_set).map_or(DXGI_FORMAT_UNKNOWN, |format_set| format_set.target);
	}
	let read_bytecode = |code: &[u8]| D3D12_SHADER_BYTECODE { pShaderBytecode: if code.is_empty() { std::ptr::null() } else { code.as_ptr().cast() }, BytecodeLength: code.len() };
	let description = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
		pRootSignature: ManuallyDrop::new(Some(parts.signature.clone())),
		VS: read_bytecode(parts.vertex_code),
		PS: read_bytecode(parts.fragment_code),
		BlendState: parts.blend,
		SampleMask: u32::MAX,
		RasterizerState: parts.rasterizer,
		DepthStencilState: parts.depth_stencil,
		InputLayout: D3D12_INPUT_LAYOUT_DESC { pInputElementDescs: if parts.element_list.is_empty() { std::ptr::null() } else { parts.element_list.as_ptr() }, NumElements: parts.element_list.len() as u32 },
		PrimitiveTopologyType: parts.topology_type,
		NumRenderTargets: count_color_attachments(parts.target),
		RTVFormats: target_format_list,
		DSVFormat: parts.target.depth_stencil.and_then(find_format_set).map_or(DXGI_FORMAT_UNKNOWN, |format_set| format_set.target),
		SampleDesc: DXGI_SAMPLE_DESC { Count: u32::from(parts.target.sample_count.max(1)), Quality: 0 },
		..Default::default()
	};
	// SAFETY: 서술자가 가리키는 셰이더와 입력 칸은 부르는 동안 살아 있다.
	let result = unsafe { device.CreateGraphicsPipelineState::<ID3D12PipelineState>(&description) };
	drop(ManuallyDrop::into_inner(description.pRootSignature));
	let state = result.map_err(|error| format!("DirectX 12 장치: 프로그램 '{}' 의 파이프라인을 짓지 못했습니다. ({:#010x} {})", parts.label, error.code().0, error.message()))?;
	if let Ok(object) = state.cast() {
		set_label(&object, parts.label);
	}
	Ok(state)
}

//==============================================================================
/// 걸 색 판의 수. (붙은 것이 있는 마지막 자리까지)
//==============================================================================
pub(crate) fn count_color_attachments(target: &TargetSignature) -> u32 {
	target.colors.iter().rposition(Option::is_some).map_or(0, |index| index as u32 + 1)
}

//==============================================================================
/// 섞지 않고 쓰는 채널만 고른 상태.
//==============================================================================
pub(crate) fn create_plain_blend(color_write: [bool; 4]) -> D3D12_RENDER_TARGET_BLEND_DESC {
	D3D12_RENDER_TARGET_BLEND_DESC {
		SrcBlend: D3D12_BLEND_ONE,
		DestBlend: D3D12_BLEND_ZERO,
		BlendOp: D3D12_BLEND_OP_ADD,
		SrcBlendAlpha: D3D12_BLEND_ONE,
		DestBlendAlpha: D3D12_BLEND_ZERO,
		BlendOpAlpha: D3D12_BLEND_OP_ADD,
		LogicOp: D3D12_LOGIC_OP_NOOP,
		RenderTargetWriteMask: color_write.iter().enumerate().fold(0, |mask, (channel, is_written)| mask | u8::from(*is_written) << channel),
		..Default::default()
	}
}

//==============================================================================
/// 섞기의 서술자. (색 판마다, 그리지 않는 색 판은 쓰는 채널이 없다)
//==============================================================================
fn describe_blend(state: &RenderState, target: &TargetSignature, has_alpha_factor: bool) -> D3D12_BLEND_DESC {
	let mut description = D3D12_BLEND_DESC { AlphaToCoverageEnable: (state.is_alpha_to_coverage && target.sample_count > 1).into(), IndependentBlendEnable: true.into(), RenderTarget: [create_plain_blend([false; 4]); 8] };
	for (index, format) in target.colors.iter().enumerate() {
		let Some(format) = format.filter(|_| state.color_attachment_mask & 1 << index != 0) else {
			continue;
		};
		let attachment = &mut description.RenderTarget[index];
		*attachment = create_plain_blend(state.color_write);
		// 정수 판은 GL 도 섞지 않는다.
		if let Some(blend) = state.blend.filter(|_| !format.is_integer()) {
			let is_target_opaque = is_alpha_ignored(format);
			attachment.BlendEnable = true.into();
			attachment.SrcBlend = read_color_blend_factor(blend.color[0], is_target_opaque, has_alpha_factor);
			attachment.DestBlend = read_color_blend_factor(blend.color[1], is_target_opaque, has_alpha_factor);
			attachment.BlendOp = read_blend_operation(blend.operation[0]);
			attachment.SrcBlendAlpha = read_alpha_blend_factor(blend.alpha[0], is_target_opaque);
			attachment.DestBlendAlpha = read_alpha_blend_factor(blend.alpha[1], is_target_opaque);
			attachment.BlendOpAlpha = read_blend_operation(blend.operation[1]);
		}
	}
	description
}

//==============================================================================
/// 깊이와 스텐실의 서술자.
//==============================================================================
fn describe_depth_stencil(state: &RenderState) -> D3D12_DEPTH_STENCIL_DESC {
	let read_face = |face: &StencilFace| D3D12_DEPTH_STENCILOP_DESC { StencilFailOp: read_stencil_operation(face.operations[0]), StencilDepthFailOp: read_stencil_operation(face.operations[1]), StencilPassOp: read_stencil_operation(face.operations[2]), StencilFunc: read_compare_function(face.compare) };
	let kept_face = D3D12_DEPTH_STENCILOP_DESC { StencilFailOp: D3D12_STENCIL_OP_KEEP, StencilDepthFailOp: D3D12_STENCIL_OP_KEEP, StencilPassOp: D3D12_STENCIL_OP_KEEP, StencilFunc: D3D12_COMPARISON_FUNC_ALWAYS };
	D3D12_DEPTH_STENCIL_DESC {
		DepthEnable: state.depth.is_some().into(),
		DepthWriteMask: if state.depth.is_some_and(|(_, is_written)| is_written) { D3D12_DEPTH_WRITE_MASK_ALL } else { D3D12_DEPTH_WRITE_MASK_ZERO },
		DepthFunc: state.depth.map_or(D3D12_COMPARISON_FUNC_ALWAYS, |(compare, _)| read_compare_function(compare)),
		StencilEnable: state.stencil.is_some().into(),
		StencilReadMask: state.stencil.map_or(u8::MAX, |stencil| stencil.read_mask),
		StencilWriteMask: state.stencil.map_or(0, |stencil| stencil.write_mask),
		FrontFace: state.stencil.map_or(kept_face, |stencil| read_face(&stencil.front)),
		BackFace: state.stencil.map_or(kept_face, |stencil| read_face(&stencil.back)),
	}
}

//==============================================================================
/// 깊이 밀기의 상수 몫. (Direct3D 는 정수만 받는다, 0 이 아닌 작은 수가 사라지지 않게 0 에서 먼 쪽으로 올린다)
//==============================================================================
fn read_depth_bias_units(units: f32) -> i32 {
	(units.abs().ceil() * units.signum()) as i32
}

//==============================================================================
/// 래스터의 서술자. (앞면의 방향은 반대로 건다)
//==============================================================================
fn describe_rasterizer(state: &RenderState, target: &TargetSignature) -> D3D12_RASTERIZER_DESC {
	let is_point = state.topology == Topology::Points;
	// GL 의 깊이 밀기(POLYGON_OFFSET_FILL)는 채운 삼각형에만 듣는다.
	let is_filled = matches!(state.topology, Topology::Triangles | Topology::TriangleStrip);
	let [factor, units] = state.depth_bias.filter(|_| is_filled).map_or([0.0; 2], |bias| bias.map(f32::from_bits));
	D3D12_RASTERIZER_DESC {
		FillMode: D3D12_FILL_MODE_SOLID,
		CullMode: match state.cull {
			Some(Face::Front) if !is_point => D3D12_CULL_MODE_FRONT,
			Some(Face::Back) if !is_point => D3D12_CULL_MODE_BACK,
			_ => D3D12_CULL_MODE_NONE,
		},
		FrontCounterClockwise: (!state.is_front_counter_clockwise && !is_point).into(),
		DepthBias: read_depth_bias_units(units),
		DepthBiasClamp: 0.0,
		SlopeScaledDepthBias: factor,
		DepthClipEnable: true.into(),
		MultisampleEnable: (target.sample_count > 1).into(),
		..Default::default()
	}
}

//==============================================================================
/// 계획대로 파이프라인 짓기. (어느 스레드에서나)
//==============================================================================
fn build_pipeline(device: &ID3D12Device, plan: &PipelinePlan) -> PipelineResult {
	let is_point = plan.state.topology == Topology::Points;
	let integer_attribute_list: Vec<&str> = plan.integer_attribute_list.iter().map(String::as_str).collect();
	let [vertex_code, fragment_code] = plan.code.find_stages(&integer_attribute_list, is_point).map_err(|error| format!("DirectX 12 장치: 프로그램 '{}' 의 파이프라인을 짓지 못했습니다. {}", plan.label, error))?;
	let element_list: Vec<D3D12_INPUT_ELEMENT_DESC> = plan.attribute_list.iter().map(|attribute| D3D12_INPUT_ELEMENT_DESC {
		SemanticName: PCSTR(attribute.semantic_name.as_ptr()),
		SemanticIndex: attribute.semantic_index,
		Format: attribute.format,
		InputSlot: attribute.buffer_slot,
		AlignedByteOffset: attribute.byte_offset,
		InputSlotClass: if attribute.is_per_instance { D3D12_INPUT_CLASSIFICATION_PER_INSTANCE_DATA } else { D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA },
		InstanceDataStepRate: u32::from(attribute.is_per_instance),
	}).collect();
	create_state(device, &StateParts {
		label: &plan.label,
		signature: &plan.signature,
		vertex_code,
		fragment_code,
		element_list: &element_list,
		blend: describe_blend(&plan.state, &plan.target, plan.has_alpha_factor),
		rasterizer: describe_rasterizer(&plan.state, &plan.target),
		depth_stencil: describe_depth_stencil(&plan.state),
		topology_type: if plan.state.topology == Topology::Lines { D3D12_PRIMITIVE_TOPOLOGY_TYPE_LINE } else { D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE },
		target: &plan.target,
	})
}

//==============================================================================
/// 셰이더의 속성과 정점 묶음의 꼴을 맞대기.
///
/// # 인자
/// - `program`: 다 지은 프로그램.
/// - `layout`: 묶음의 꼴.
/// - `is_point`: 점을 그리는지. (모든 속성이 인스턴스마다 넘어간다)
//==============================================================================
fn plan_vertex_input(program: &Program, layout: &VertexLayout, is_point: bool) -> VertexPlan {
	let mut plan = VertexPlan { attribute_list: Vec::with_capacity(program.attribute_list.len()), integer_attribute_list: Vec::new(), stride_list: layout.buffer_layout_list.iter().map(|buffer_layout| buffer_layout.stride).collect(), has_constant_attribute: false };
	for binding in &program.attribute_list {
		let (semantic_name, semantic_index) = match binding.matrix_place {
			Some((location, column)) => (format!("TEXCOORD{}_\0", location), column),
			None => (String::from("TEXCOORD\0"), binding.baked_location),
		};
		let Some(attribute) = layout.attribute_list.iter().find(|attribute| attribute.location == binding.location) else {
			plan.has_constant_attribute = true;
			let format = match binding.component {
				ShaderComponent::Int => DXGI_FORMAT_R32G32B32A32_SINT,
				ShaderComponent::Uint | ShaderComponent::Bool => DXGI_FORMAT_R32G32B32A32_UINT,
				ShaderComponent::Float => DXGI_FORMAT_R32G32B32A32_FLOAT,
			};
			plan.attribute_list.push(AttributePlan { semantic_name, semantic_index, format, buffer_slot: layout.buffer_layout_list.len() as u32, byte_offset: binding.location * 16, is_per_instance: is_point });
			continue;
		};
		if attribute.format == VertexFormat::Uscaled16x4 && binding.component == ShaderComponent::Float {
			let name = &program.shader.reflection.attributes[binding.attribute_index].name;
			if !plan.integer_attribute_list.contains(name) {
				plan.integer_attribute_list.push(name.clone());
			}
		}
		let stride = &mut plan.stride_list[attribute.buffer_slot as usize];
		if *stride == 0 {
			// 걸음 0 은 GL 에서 빈틈없이 이어진 속성이다.
			*stride = attribute.format.read_byte_count();
		}
		let is_per_instance = is_point || layout.buffer_layout_list[attribute.buffer_slot as usize].is_per_instance;
		plan.attribute_list.push(AttributePlan { semantic_name, semantic_index, format: read_vertex_format(attribute.format), buffer_slot: attribute.buffer_slot, byte_offset: attribute.offset, is_per_instance });
	}
	plan
}

/// 고른 파이프라인. (그리기 앞에 거는 것 모두)
pub(crate) struct SelectedPipeline {
	pub(crate) descriptor: PipelineDescriptor,
	pub(crate) pipeline: ID3D12PipelineState,
	pub(crate) root: Rc<RootLayout>,
	pub(crate) topology: D3D_PRIMITIVE_TOPOLOGY,
	/// 묶음의 칸마다의 걸음. (고정 값의 버퍼는 그다음 번호다)
	pub(crate) stride_list: Vec<u32>,
	/// 칸마다 인스턴스마다 넘어가는지. (점을 그릴 때 본다)
	pub(crate) instance_slot_list: Vec<bool>,
	/// 고정 값의 버퍼를 읽는지.
	pub(crate) has_constant_attribute: bool,
	/// 섞기 색의 네 채널에 알파를 담아 거는지.
	pub(crate) is_blend_alpha_spread: bool,
	pub(crate) is_point: bool,
}

/// 파이프라인의 기억.
pub(crate) struct PipelineCache {
	device: ID3D12Device,
	graveyard: Rc<Graveyard>,
	has_alpha_factor: bool,
	root_table: std::collections::HashMap<RootKey, Rc<RootLayout>>,
	selected_table: QuickTable<PipelineDescriptor, Rc<SelectedPipeline>>,
	/// 가까이 고른 것들. (그리기마다 몇 개를 번갈아 고르는 흔한 때에, 큰 열쇠를 해시하지 않고 견주기만 한다)
	recent_list: [Option<Rc<SelectedPipeline>>; RECENT_PIPELINE_COUNT],
	/// 다음에 덮을 칸.
	recent_index: usize,
	state_table: QuickTable<PipelineDescriptor, Arc<BuildSlot<PipelineResult>>>,
}

//==============================================================================
/// 섞기 색의 알파만 읽는 인자를 색에 쓰는지와, 섞기 색의 색을 읽는 인자를 색에 쓰는지.
//==============================================================================
fn read_constant_uses(blend: &BlendState) -> (bool, bool) {
	let has = |factors: [BlendFactor; 2]| blend.color.iter().any(|factor| factors.contains(factor));
	(has([BlendFactor::ConstantAlpha, BlendFactor::OneMinusConstantAlpha]), has([BlendFactor::ConstantColor, BlendFactor::OneMinusConstantColor]))
}

impl PipelineCache {
	//==============================================================================
	/// 빈 기억.
	//==============================================================================
	pub(crate) fn new(device: &ID3D12Device, graveyard: Rc<Graveyard>) -> PipelineCache {
		let mut options = D3D12_FEATURE_DATA_D3D12_OPTIONS13::default();
		// SAFETY: 물음의 구조체와 크기가 맞다. (모르는 물음이면 실패한다)
		let result = unsafe { device.CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS13, (&raw mut options).cast(), std::mem::size_of_val(&options) as u32) };
		PipelineCache { device: device.clone(), graveyard, has_alpha_factor: result.is_ok() && options.AlphaBlendFactorSupported.as_bool(), root_table: std::collections::HashMap::new(), selected_table: QuickTable::default(), recent_list: [const { None }; RECENT_PIPELINE_COUNT], recent_index: 0, state_table: QuickTable::default() }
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
	/// 프로그램의 뿌리 서명. (같은 꼴이 있으면 그것)
	//==============================================================================
	fn find_root(&mut self, program: &Program, is_point: bool) -> Result<Rc<RootLayout>, String> {
		let reflection = &program.shader.reflection;
		let key = RootKey {
			loose_blocks: [VERTEX_STAGE, FRAGMENT_STAGE].map(|stage| reflection.loose_blocks[stage].map(|block| block.binding)),
			blocks: reflection.blocks.iter().map(|block| block.bindings).collect(),
			samplers: [VERTEX_STAGE, FRAGMENT_STAGE].map(|stage| reflection.samplers.iter().filter_map(|sampler| sampler.slots[stage].map(|slot| (slot, sampler.count))).collect()),
			is_point,
		};
		if let Some(root) = self.root_table.get(&key) {
			return Ok(root.clone());
		}
		let root = Rc::new(RootLayout::new(&self.device, &key)?);
		self.root_table.insert(key, root.clone());
		Ok(root)
	}

	//==============================================================================
	/// 파이프라인 상태의 자리. (없으면 짓기를 시작한다)
	///
	/// # 인자
	/// - `descriptor`: 파이프라인.
	/// - `label`: 프로그램의 이름.
	/// - `program`: 다 지은 프로그램.
	/// - `layout`: 정점 묶음의 꼴.
	/// - `worker`: 맡길 일꾼. (None 이면 그 자리에서 짓는다)
	//==============================================================================
	fn open_state(&mut self, descriptor: &PipelineDescriptor, label: &str, program: &Program, layout: &VertexLayout, worker: Option<&mut WorkerPool>) -> Result<Arc<BuildSlot<PipelineResult>>, String> {
		let output_mask = program.shader.reflection.outputs.iter().fold(0u32, |mask, output| mask | ((1u32 << output.count.min(MAXIMUM_COLOR_ATTACHMENT_COUNT as u32)) - 1) << output.location.min(MAXIMUM_COLOR_ATTACHMENT_COUNT as u32)) as u8;
		let mut key = *descriptor;
		let has_stencil = key.target.depth_stencil.is_some_and(TextureFormat::has_stencil);
		key.state.color_attachment_mask &= output_mask;
		key.state.depth = key.state.depth.filter(|_| key.target.depth_stencil.is_some());
		key.state.stencil = key.state.stencil.filter(|_| has_stencil);
		if key.state.topology == Topology::TriangleStrip {
			key.state.topology = Topology::Triangles;
		}
		if let Some(slot) = self.state_table.get(&key) {
			return Ok(slot.clone());
		}
		let is_point = key.state.topology == Topology::Points;
		let vertex_plan = plan_vertex_input(program, layout, is_point);
		let plan = PipelinePlan {
			label: String::from(label),
			signature: self.find_root(program, is_point)?.signature.clone(),
			code: program.shader.code.clone(),
			integer_attribute_list: vertex_plan.integer_attribute_list,
			attribute_list: vertex_plan.attribute_list,
			state: key.state,
			target: key.target,
			has_alpha_factor: self.has_alpha_factor,
		};
		let slot = BuildSlot::new();
		self.state_table.insert(key, slot.clone());
		match worker {
			Some(worker) => {
				let (worker_slot, device) = (slot.clone(), self.device.clone());
				worker.run(move || {
					let device = device;
					worker_slot.finish(build_pipeline(&device, &plan));
				});
			}
			None => {
				slot.finish(build_pipeline(&self.device, &plan));
			}
		}
		Ok(slot)
	}

	//==============================================================================
	/// 미리 짓기. (일꾼에게 맡기고 돌아온다, 짓지 못한 까닭은 고를 때 준다)
	//==============================================================================
	pub(crate) fn prepare(&mut self, descriptor: &PipelineDescriptor, label: &str, program: &Program, layout: &VertexLayout, worker: &mut WorkerPool) {
		if !self.selected_table.contains_key(descriptor) {
			let _ = self.open_state(descriptor, label, program, layout, Some(worker));
		}
	}

	//==============================================================================
	/// 그릴 파이프라인 짓기. (맡긴 것이 있으면 끝나기를 기다린다)
	//==============================================================================
	pub(crate) fn select(&mut self, descriptor: &PipelineDescriptor, label: &str, program: &Program, layout: &VertexLayout) -> Result<Rc<SelectedPipeline>, String> {
		let state = &descriptor.state;
		let (reads_constant_alpha, reads_constant_color) = state.blend.as_ref().map_or((false, false), read_constant_uses);
		if reads_constant_alpha && reads_constant_color && !self.has_alpha_factor {
			return Err(format!("DirectX 12 장치: 프로그램 '{}' 의 섞기가 색의 인자로 ConstantColor 와 ConstantAlpha 를 함께 씁니다. 이 GPU 는 둘을 함께 받지 않습니다. (WebGL 도 받지 않습니다) 하나로 맞춥니다.", label));
		}
		let pipeline = self.open_state(descriptor, label, program, layout, None)?.wait()?;
		let is_point = state.topology == Topology::Points;
		let vertex_plan = plan_vertex_input(program, layout, is_point);
		let selected = Rc::new(SelectedPipeline {
			descriptor: *descriptor,
			pipeline,
			root: self.find_root(program, is_point)?,
			topology: read_topology(state.topology),
			stride_list: vertex_plan.stride_list,
			instance_slot_list: layout.buffer_layout_list.iter().map(|buffer_layout| buffer_layout.is_per_instance).collect(),
			has_constant_attribute: vertex_plan.has_constant_attribute,
			is_blend_alpha_spread: reads_constant_alpha && !self.has_alpha_factor,
			is_point,
		});
		self.selected_table.insert(*descriptor, selected.clone());
		Ok(selected)
	}

	//==============================================================================
	/// 지운 프로그램의 파이프라인 놓기. (상태 객체는 GPU 가 다 쓴 뒤에 놓는다)
	//==============================================================================
	pub(crate) fn forget_program(&mut self, program: ProgramHandle, serial: u64) {
		self.recent_list = [const { None }; RECENT_PIPELINE_COUNT];
		let graveyard = &self.graveyard;
		self.selected_table.retain(|descriptor, selected| {
			let is_kept = descriptor.program != program;
			if !is_kept {
				graveyard.bury(serial, Retired::Pipeline(selected.pipeline.clone()));
			}
			is_kept
		});
		self.state_table.retain(|key, _| key.program != program);
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	//==============================================================================
	/// 0 이 아닌 밀기는 0 이 되지 않는다.
	//==============================================================================
	#[test]
	fn small_depth_bias_does_not_vanish() {
		assert_eq!([0.0, 0.25, 1.0, 1.5, -0.25, -2.0].map(read_depth_bias_units), [0, 1, 1, 2, -1, -2]);
	}
}
