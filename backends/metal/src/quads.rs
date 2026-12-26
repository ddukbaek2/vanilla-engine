//==============================================================================
//! 장치가 스스로 그리는 네모. (패스 가운데의 비우기, 꼴이나 크기가 다른 판 사이의 옮기기)
//! - Metal 에는 패스 가운데의 비우기도, 크기를 바꾸거나 형식을 바꾸는 옮기기도 없어 네모를 그린다. 셰이더는 ownshaders.metal 이고 파이프라인은 판의 꼴마다 처음 쓸 때 짓는다.
//! - 자리는 판의 행으로 센다. 첫 행이 GL 의 아래라, 네모의 자리를 뒤집지 않고 그대로 쓴다.
//! - 색 출력의 타입은 판의 형식을 따라야 해서(정수 판은 uint4) 정수인 색 판이 있는 판의 비우기는 그 꼴마다 글을 따로 짓는다.
//==============================================================================
use crate::format::find_pixel_format;
use crate::memory::MetalDeviceObject;
use crate::pass::MetalRenderEncoder;
use crate::pipeline::{describe_target, read_write_mask, MetalPipeline, PipelineCache, QuickTable};
use crate::program::{build_own_library, MetalLibrary};
use crate::worker::{log_build, BuildSlot};
use crate::texture::MetalTexture;
use objc2_foundation::NSString;
use objc2_metal::{MTLBuffer, MTLColorWriteMask, MTLCullMode, MTLDevice, MTLLibrary, MTLPrimitiveType, MTLRenderCommandEncoder, MTLRenderPipelineDescriptor, MTLSamplerDescriptor, MTLSamplerMinMagFilter, MTLSamplerState, MTLScissorRect, MTLViewport};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use std::collections::HashMap;
use std::ptr::NonNull;
use std::sync::Arc;
use std::time::Instant;
use vanilla::graphicsdevice::{StencilFace, StencilFaces, TargetSignature, TextureFormat, MAXIMUM_COLOR_ATTACHMENT_COUNT};
use vanilla::graphics3d::stencilstate::{CompareFunction, StencilOperation};

/// 정점 셰이더가 읽는 값. (ownshaders.metal 의 QuadValues 와 같은 배치)
#[repr(C)]
#[derive(Clone, Copy)]
struct QuadValues {
	target: [f32; 4],
	source: [f32; 4],
	size: [f32; 2],
	depth: f32,
	row_texel_count: u32,
}

/// 옮기기의 갈래.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum CopyKind {
	/// 실수와 0 ~ 1 색.
	Float,
	/// 정수 색.
	Integer,
	/// 깊이.
	Depth,
	/// 스텐실. (버퍼로 뽑은 것에서)
	Stencil,
}

/// 옮길 원본.
pub(crate) enum CopySource<'a> {
	/// 텍스처의 한 장.
	Texture(&'a MetalTexture),
	/// 스텐실의 바이트와 시작 자리, 행 하나의 텍셀 수.
	Stencil(&'a ProtocolObject<dyn MTLBuffer>, usize, u32),
}

/// 파이프라인의 열쇠.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum QuadKey {
	/// 비우기. (판의 꼴, 비우는 색 판의 비트, 쓰는 채널)
	Clear(TargetSignature, u8, [bool; 4]),
	/// 옮기기. (갈래, 판의 꼴)
	Copy(CopyKind, TargetSignature),
}

/// 네모를 그리는 것.
pub(crate) struct QuadRenderer {
	device: MetalDeviceObject,
	/// 네모의 정점과 옮기기와 비우기 셰이더. (ownshaders.metal)
	own_library: Arc<BuildSlot<MetalLibrary>>,
	/// 정수인 색 판의 비트마다의 비우기 셰이더.
	integer_clear_table: HashMap<u8, MetalLibrary>,
	pipeline_table: QuickTable<QuadKey, MetalPipeline>,
	sampler_list: Option<[Retained<ProtocolObject<dyn MTLSamplerState>>; 2]>,
}

//==============================================================================
/// 정수인 색 판의 비트.
//==============================================================================
fn read_integer_mask(target: &TargetSignature) -> u8 {
	target.colors.iter().enumerate().filter(|(_, format)| format.is_some_and(TextureFormat::is_integer)).fold(0, |mask, (index, _)| mask | 1 << index)
}

//==============================================================================
/// 정수인 색 판이 있는 판의 비우기 셰이더. (색 판마다 출력 하나, 없는 판의 출력은 버려진다)
//==============================================================================
fn write_clear_source(integer_mask: u8) -> String {
	let is_integer = |index: usize| integer_mask & 1 << index != 0;
	let output_list: String = (0..MAXIMUM_COLOR_ATTACHMENT_COUNT).map(|index| format!("\t{} color{} [[color({})]];\n", if is_integer(index) { "uint4" } else { "float4" }, index, index)).collect();
	let value_list: String = (0..MAXIMUM_COLOR_ATTACHMENT_COUNT).map(|index| if is_integer(index) { format!("\toutput.color{} = uint4(colors[{}]);\n", index, index) } else { format!("\toutput.color{} = colors[{}];\n", index, index) }).collect();
	format!("#include <metal_stdlib>\nusing namespace metal;\nstruct ClearOutput {{\n{}}};\nfragment ClearOutput clearColors(constant float4* colors [[buffer(0)]]) {{\n\tClearOutput output;\n{}\treturn output;\n}}\n", output_list, value_list)
}

impl QuadRenderer {
	//==============================================================================
	/// 생성.
	///
	/// # 인자
	/// - `device`: 장치.
	/// - `own_library`: 장치가 스스로 쓰는 셰이더.
	//==============================================================================
	pub(crate) fn new(device: MetalDeviceObject, own_library: Arc<BuildSlot<MetalLibrary>>) -> QuadRenderer {
		QuadRenderer { device, own_library, integer_clear_table: HashMap::new(), pipeline_table: QuickTable::default(), sampler_list: None }
	}

	//==============================================================================
	/// 파이프라인. (없으면 짓는다)
	//==============================================================================
	fn open_pipeline(&mut self, key: QuadKey) -> Result<MetalPipeline, String> {
		if let Some(pipeline) = self.pipeline_table.get(&key) {
			return Ok(pipeline.clone());
		}
		let start_instant = Instant::now();
		let own_library = self.own_library.wait()?;
		let (target, fragment_library, fragment_name) = match &key {
			QuadKey::Clear(target, _, _) => {
				let integer_mask = read_integer_mask(target);
				if integer_mask != 0 && !self.integer_clear_table.contains_key(&integer_mask) {
					self.integer_clear_table.insert(integer_mask, build_own_library(&self.device, &write_clear_source(integer_mask))?);
				}
				(target, self.integer_clear_table.get(&integer_mask).unwrap_or(&own_library).clone(), "clearColors")
			}
			QuadKey::Copy(kind, target) => {
				let name = match kind {
					CopyKind::Float => "copyFloat",
					CopyKind::Integer => "copyInteger",
					CopyKind::Depth => "copyDepth",
					CopyKind::Stencil => "copyStencil",
				};
				(target, own_library.clone(), name)
			}
		};
		let descriptor = MTLRenderPipelineDescriptor::new();
		descriptor.setLabel(Some(&NSString::from_str(fragment_name)));
		descriptor.setVertexFunction(own_library.newFunctionWithName(&NSString::from_str("quadVertex")).as_deref());
		descriptor.setFragmentFunction(fragment_library.newFunctionWithName(&NSString::from_str(fragment_name)).as_deref());
		describe_target(&descriptor, target);
		for (index, format) in target.colors.iter().enumerate() {
			if format.and_then(find_pixel_format).is_none() {
				continue;
			}
			// SAFETY: 색 판의 번호는 0 ~ 7 이다.
			let attachment = unsafe { descriptor.colorAttachments().objectAtIndexedSubscript(index) };
			attachment.setWriteMask(match &key {
				QuadKey::Clear(_, color_mask, color_write) if color_mask & 1 << index != 0 => read_write_mask(*color_write),
				QuadKey::Copy(CopyKind::Float | CopyKind::Integer, _) => MTLColorWriteMask::All,
				_ => MTLColorWriteMask::None,
			});
		}
		let pipeline = self.device.newRenderPipelineStateWithDescriptor_error(&descriptor).map_err(|error| format!("Metal 장치: 네모를 그릴 파이프라인({})을 짓지 못했습니다. {}", fragment_name, error.localizedDescription()))?;
		log_build("네모", fragment_name, start_instant);
		self.pipeline_table.insert(key, pipeline.clone());
		Ok(pipeline)
	}

	//==============================================================================
	/// 가까운 텍셀과 선형의 샘플러. (가장자리에서 멈춘다)
	//==============================================================================
	fn open_sampler(&mut self, is_linear: bool) -> Result<Retained<ProtocolObject<dyn MTLSamplerState>>, String> {
		if self.sampler_list.is_none() {
			let create = |filter: MTLSamplerMinMagFilter| {
				let descriptor = MTLSamplerDescriptor::new();
				descriptor.setMinFilter(filter);
				descriptor.setMagFilter(filter);
				self.device.newSamplerStateWithDescriptor(&descriptor).ok_or_else(|| String::from("Metal 장치: 옮기기의 샘플러를 짓지 못했습니다."))
			};
			self.sampler_list = Some([create(MTLSamplerMinMagFilter::Nearest)?, create(MTLSamplerMinMagFilter::Linear)?]);
		}
		Ok(self.sampler_list.as_ref().expect("위에서 지었다")[usize::from(is_linear)].clone())
	}

	//==============================================================================
	/// 네모 비우기. (걸린 상태를 바꾸고 그대로 둔다)
	///
	/// # 인자
	/// - `pipelines`: 깊이와 스텐실 상태를 받을 곳.
	/// - `encoder`: 그리기 명령을 적을 곳.
	/// - `target`: 판의 꼴.
	/// - `size`: 판의 가로와 세로.
	/// - `rect`: 판 안으로 자른 네모. (왼쪽, 아래, 가로, 세로)
	/// - `color_list`: 색 판마다의 색. (None 이면 그대로 둔다)
	/// - `color_write`: 쓰는 채널.
	/// - `depth`: 깊이.
	/// - `stencil`: 스텐실의 값과 쓰기 마스크.
	//==============================================================================
	#[allow(clippy::too_many_arguments)]
	pub(crate) fn draw_clear(&mut self, pipelines: &mut PipelineCache, encoder: &MetalRenderEncoder, target: &TargetSignature, size: [u32; 2], rect: [u32; 4], color_list: &[Option<[f32; 4]>; MAXIMUM_COLOR_ATTACHMENT_COUNT], color_write: [bool; 4], depth: Option<f32>, stencil: Option<(u8, u8)>) -> Result<(), String> {
		let color_mask = color_list.iter().enumerate().filter(|(_, color)| color.is_some()).fold(0u8, |mask, (index, _)| mask | 1 << index);
		let pipeline = self.open_pipeline(QuadKey::Clear(*target, color_mask, color_write))?;
		let face = StencilFace { compare: CompareFunction::Always, operations: [StencilOperation::Replace; 3] };
		let depth_stencil = pipelines.find_depth_stencil((depth.map(|_| (CompareFunction::Always, true)), stencil.map(|(_, write_mask)| StencilFaces { front: face, back: face, read_mask: u8::MAX, write_mask })))?;
		let [left, bottom, width, height] = rect.map(|length| length as f32);
		let values = QuadValues { target: [left, bottom, left + width, bottom + height], source: [0.0; 4], size: size.map(|length| length as f32), depth: depth.unwrap_or(0.0).clamp(0.0, 1.0), row_texel_count: 0 };
		let color_value_list = color_list.map(Option::unwrap_or_default);
		encoder.setRenderPipelineState(&pipeline);
		encoder.setDepthStencilState(Some(&depth_stencil));
		encoder.setStencilReferenceValue(u32::from(stencil.map_or(0, |(value, _)| value)));
		self.draw_quad(encoder, size, &values);
		// SAFETY: 조각 셰이더의 0 번은 실수 넷이 여덟인 배열이다.
		unsafe {
			encoder.setFragmentBytes_length_atIndex(NonNull::from(&color_value_list).cast(), std::mem::size_of_val(&color_value_list), 0);
			encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::TriangleStrip, 0, 4);
		}
		Ok(())
	}

	//==============================================================================
	/// 네모의 정점 값과 판 전체의 뷰포트와 가위 걸기.
	//==============================================================================
	fn draw_quad(&self, encoder: &MetalRenderEncoder, size: [u32; 2], values: &QuadValues) {
		encoder.setCullMode(MTLCullMode::None);
		encoder.setDepthBias_slopeScale_clamp(0.0, 0.0, 0.0);
		encoder.setViewport(MTLViewport { originX: 0.0, originY: 0.0, width: f64::from(size[0]), height: f64::from(size[1]), znear: 0.0, zfar: 1.0 });
		encoder.setScissorRect(MTLScissorRect { x: 0, y: 0, width: size[0] as usize, height: size[1] as usize });
		// SAFETY: 정점 셰이더의 0 번은 QuadValues 와 같은 배치다.
		unsafe {
			encoder.setVertexBytes_length_atIndex(NonNull::from(values).cast(), std::mem::size_of::<QuadValues>(), 0);
		}
	}

	//==============================================================================
	/// 네모로 옮기기. (빈 명령 묶음에 부른다)
	///
	/// # 인자
	/// - `pipelines`: 깊이와 스텐실 상태를 받을 곳.
	/// - `encoder`: 대상을 연 명령 묶음.
	/// - `kind`: 갈래.
	/// - `target`: 대상의 꼴.
	/// - `size`: 대상의 가로와 세로.
	/// - `source`: 원본.
	/// - `source_rect`: 원본의 네모. (왼쪽, 아래, 오른쪽, 위, 뒤집혀도 된다)
	/// - `target_rect`: 대상의 네모. (왼쪽, 아래, 오른쪽, 위, 판 밖은 잘린다)
	/// - `is_linear`: 선형으로 거르는지.
	//==============================================================================
	#[allow(clippy::too_many_arguments)]
	pub(crate) fn draw_copy(&mut self, pipelines: &mut PipelineCache, encoder: &MetalRenderEncoder, kind: CopyKind, target: &TargetSignature, size: [u32; 2], source: CopySource, source_rect: [f32; 4], target_rect: [f32; 4], is_linear: bool) -> Result<(), String> {
		let pipeline = self.open_pipeline(QuadKey::Copy(kind, *target))?;
		let face = StencilFace { compare: CompareFunction::Always, operations: [StencilOperation::Replace; 3] };
		let depth_stencil = pipelines.find_depth_stencil(((kind == CopyKind::Depth).then_some((CompareFunction::Always, true)), (kind == CopyKind::Stencil).then_some(StencilFaces { front: face, back: face, read_mask: u8::MAX, write_mask: u8::MAX })))?;
		let row_texel_count = if let CopySource::Stencil(_, _, row_texel_count) = &source { *row_texel_count } else { 0 };
		let values = QuadValues { target: target_rect, source: source_rect, size: size.map(|length| length as f32), depth: 0.0, row_texel_count };
		encoder.setRenderPipelineState(&pipeline);
		encoder.setDepthStencilState(Some(&depth_stencil));
		self.draw_quad(encoder, size, &values);
		// SAFETY: 묶는 번호와 배치는 ownshaders.metal 과 같다.
		unsafe {
			match source {
				CopySource::Texture(texture) => {
					encoder.setFragmentTexture_atIndex(Some(texture), 0);
					if kind == CopyKind::Float {
						let sampler = self.open_sampler(is_linear)?;
						encoder.setFragmentSamplerState_atIndex(Some(&sampler), 0);
					}
				}
				CopySource::Stencil(buffer, byte_offset, _) => {
					encoder.setFragmentBytes_length_atIndex(NonNull::from(&values).cast(), std::mem::size_of::<QuadValues>(), 0);
					encoder.setFragmentBuffer_offset_atIndex(Some(buffer), byte_offset, 1);
				}
			}
			encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::TriangleStrip, 0, 4);
		}
		Ok(())
	}
}
