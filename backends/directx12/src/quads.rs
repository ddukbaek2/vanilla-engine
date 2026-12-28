//==============================================================================
//! 장치가 스스로 그리는 네모. (크기나 형식이 다른 판 사이의 옮기기, 밉맵, 깊이와 스텐실 풀기, 마스크가 있는 비우기)
//! - 셰이더는 shaders/quads.hlsl 을 미리 지은 DXIL 이다. (shaders/build.sh)
//! - 자리는 판의 행으로 센다. 첫 행이 GL 의 아래라, 네모의 자리를 뒤집지 않고 그대로 쓴다.
//! - 스텐실은 비트마다 한 번씩 그려 옮긴다. 조각 셰이더가 스텐실의 값을 정하는 기능(SV_StencilRef)이 없는 GPU 가 있기 때문이다. 대상의 네모를 0 으로 비운 뒤, 비트가 꺼진 화소를 버리며 그 비트만 쓰는 마스크로 그린다.
//! - 셰이더를 부르기 앞의 장벽과 판 걸기는 부르는 쪽이 한다. 그린 뒤에는 명령 목록에 걸린 것이 모두 바뀌어 있다.
//==============================================================================
use crate::builder::{BuildSlot, DirectX12Shaders};
use crate::commands::CommandStream;
use crate::descriptors::{Descriptor, DescriptorTables, TableKey};
use crate::pipeline::{create_plain_blend, create_root_signature, create_state, StateParts};
use std::sync::Arc;
use std::time::Instant;
use vanilla::graphicsdevice::TargetSignature;
use vanilla_backendshared::{log_build, QuickTable};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP;
use windows::Win32::Graphics::Direct3D12::*;

const QUAD_VERTEX_CODE: &[u8] = include_bytes!("../shaders/quadVertex.dxil");
const COPY_FLOAT_CODE: &[u8] = include_bytes!("../shaders/copyFloat.dxil");
const COPY_VOLUME_CODE: &[u8] = include_bytes!("../shaders/copyVolume.dxil");
const COPY_INTEGER_CODE: &[u8] = include_bytes!("../shaders/copyInteger.dxil");
const COPY_DEPTH_CODE: &[u8] = include_bytes!("../shaders/copyDepth.dxil");
const RESOLVE_DEPTH_CODE: &[u8] = include_bytes!("../shaders/resolveDepth.dxil");
const COPY_STENCIL_BIT_CODE: &[u8] = include_bytes!("../shaders/copyStencilBit.dxil");
const RESOLVE_STENCIL_BIT_CODE: &[u8] = include_bytes!("../shaders/resolveStencilBit.dxil");
const CLEAR_FLOAT_CODE: &[u8] = include_bytes!("../shaders/clearFloat.dxil");
const CLEAR_INTEGER_CODE: &[u8] = include_bytes!("../shaders/clearInteger.dxil");

/// 상수의 자리. (32 비트 열여섯)
const CONSTANT_PARAMETER: u32 = 0;
/// 원본의 표의 자리.
const VIEW_PARAMETER: u32 = 1;

/// 셰이더가 읽는 값. (quads.hlsl 의 QuadValues 와 같은 배치)
#[repr(C)]
#[derive(Clone, Copy)]
struct QuadValues {
	target_rect: [f32; 4],
	source_rect: [f32; 4],
	target_size: [f32; 2],
	depth: f32,
	choice: u32,
	clear_color: [f32; 4],
}

/// 그리는 갈래.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum QuadKind {
	/// 실수와 0 ~ 1 색.
	Float,
	/// 3D 텍스처의 두 깊이 사이. (밉맵)
	Volume,
	/// 정수 색.
	Integer,
	/// 깊이.
	Depth,
	/// 멀티샘플 깊이의 첫 표본.
	MultisampleDepth,
	/// 스텐실의 한 비트.
	StencilBit,
	/// 멀티샘플 스텐실의 첫 표본의 한 비트.
	MultisampleStencilBit,
	/// 색 채우기.
	ClearFloat,
	/// 정수 색 채우기.
	ClearInteger,
	/// 스텐실 채우기.
	ClearStencil,
}

/// 네모 하나.
#[derive(Clone, Copy)]
pub(crate) struct Quad {
	pub(crate) kind: QuadKind,
	/// 걸어 둔 판의 꼴. (색 판은 첫째만)
	pub(crate) target: TargetSignature,
	/// 판의 가로와 세로.
	pub(crate) size: [u32; 2],
	/// 대상의 네모. (왼쪽, 아래, 오른쪽, 위, 뒤집혀도 되고 판 밖은 잘린다)
	pub(crate) target_rect: [f32; 4],
	/// 원본의 네모. (텍셀)
	pub(crate) source_rect: [f32; 4],
	/// 3D 의 밉맵이 읽을 깊이의 자리. (0 ~ 1)
	pub(crate) depth: f32,
	/// 선형으로 거르는지. (1) 스텐실이면 옮길 비트.
	pub(crate) choice: u32,
	pub(crate) clear_color: [f32; 4],
	pub(crate) color_write: [bool; 4],
	pub(crate) stencil_reference: u8,
	pub(crate) stencil_write_mask: u8,
}

impl Quad {
	//==============================================================================
	/// 판 전체를 덮는 네모. (나머지 칸은 구조체 갱신 문법으로 바꾼다)
	//==============================================================================
	pub(crate) fn new(kind: QuadKind, target: TargetSignature, size: [u32; 2]) -> Quad {
		let rect = [0.0, 0.0, size[0] as f32, size[1] as f32];
		Quad { kind, target, size, target_rect: rect, source_rect: rect, depth: 0.0, choice: 0, clear_color: [0.0; 4], color_write: [true; 4], stencil_reference: 0, stencil_write_mask: 0 }
	}
}

/// 파이프라인의 열쇠.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct QuadKey {
	kind: QuadKind,
	target: TargetSignature,
	color_write: [bool; 4],
	stencil_write_mask: u8,
}

/// 네모를 그리는 것.
pub(crate) struct QuadRenderer {
	device: ID3D12Device,
	signature: ID3D12RootSignature,
	pipeline_table: QuickTable<QuadKey, Arc<BuildSlot<ID3D12PipelineState>>>,
}

impl QuadRenderer {
	//==============================================================================
	/// 생성. (파이프라인은 처음 쓸 때 짓는다)
	//==============================================================================
	pub(crate) fn new(device: &ID3D12Device) -> Result<QuadRenderer, String> {
		let range = D3D12_DESCRIPTOR_RANGE { RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_SRV, NumDescriptors: 1, BaseShaderRegister: 0, RegisterSpace: 0, OffsetInDescriptorsFromTableStart: 0 };
		let parameter_list = [
			D3D12_ROOT_PARAMETER { ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS, Anonymous: D3D12_ROOT_PARAMETER_0 { Constants: D3D12_ROOT_CONSTANTS { ShaderRegister: 0, RegisterSpace: 0, Num32BitValues: (std::mem::size_of::<QuadValues>() / 4) as u32 } }, ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL },
			D3D12_ROOT_PARAMETER { ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE, Anonymous: D3D12_ROOT_PARAMETER_0 { DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE { NumDescriptorRanges: 1, pDescriptorRanges: &range } }, ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL },
		];
		// s0 은 가까운 텍셀, s1 은 선형이다.
		let sampler_list = [D3D12_FILTER_MIN_MAG_MIP_POINT, D3D12_FILTER_MIN_MAG_LINEAR_MIP_POINT].map(|filter| D3D12_STATIC_SAMPLER_DESC {
			Filter: filter,
			AddressU: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
			AddressV: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
			AddressW: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
			MaxAnisotropy: 1,
			ComparisonFunc: D3D12_COMPARISON_FUNC_NEVER,
			BorderColor: D3D12_STATIC_BORDER_COLOR_TRANSPARENT_BLACK,
			MaxLOD: D3D12_FLOAT32_MAX,
			ShaderRegister: u32::from(filter == D3D12_FILTER_MIN_MAG_LINEAR_MIP_POINT),
			ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL,
			..Default::default()
		});
		let description = D3D12_ROOT_SIGNATURE_DESC { NumParameters: parameter_list.len() as u32, pParameters: parameter_list.as_ptr(), NumStaticSamplers: sampler_list.len() as u32, pStaticSamplers: sampler_list.as_ptr(), Flags: D3D12_ROOT_SIGNATURE_FLAG_NONE };
		Ok(QuadRenderer { device: device.clone(), signature: create_root_signature(device, &description)?, pipeline_table: QuickTable::default() })
	}

	//==============================================================================
	/// 이 자리에서 짓기. (품은 DXIL 을 이 드라이버가 받는지도 이것으로 안다)
	///
	/// # 돌려줌
	/// 지었으면 Ok, 드라이버가 받지 않으면 까닭.
	//==============================================================================
	pub(crate) fn build(&mut self, quad: &Quad) -> Result<(), String> {
		self.open_pipeline(quad).wait().map(|_| ())
	}

	//==============================================================================
	/// 파이프라인의 자리. (처음 보는 꼴이면 더한다, 짓기는 자리를 기다릴 때 시작한다)
	//==============================================================================
	fn open_pipeline(&mut self, quad: &Quad) -> Arc<BuildSlot<ID3D12PipelineState>> {
		let key = QuadKey { kind: quad.kind, target: quad.target, color_write: quad.color_write, stencil_write_mask: quad.stencil_write_mask };
		self.pipeline_table.entry(key).or_insert_with(|| {
			let (device, signature) = (self.device.clone(), self.signature.clone());
			BuildSlot::new(move || QuadRenderer::build_pipeline(&device, &signature, &key))
		}).clone()
	}

	//==============================================================================
	/// 파이프라인 짓기. (어느 스레드에서나)
	//==============================================================================
	fn build_pipeline(device: &ID3D12Device, signature: &ID3D12RootSignature, quad: &QuadKey) -> Result<ID3D12PipelineState, String> {
		let (label, fragment_code) = match quad.kind {
			QuadKind::Float => ("copyFloat", COPY_FLOAT_CODE),
			QuadKind::Volume => ("copyVolume", COPY_VOLUME_CODE),
			QuadKind::Integer => ("copyInteger", COPY_INTEGER_CODE),
			QuadKind::Depth => ("copyDepth", COPY_DEPTH_CODE),
			QuadKind::MultisampleDepth => ("resolveDepth", RESOLVE_DEPTH_CODE),
			QuadKind::StencilBit => ("copyStencilBit", COPY_STENCIL_BIT_CODE),
			QuadKind::MultisampleStencilBit => ("resolveStencilBit", RESOLVE_STENCIL_BIT_CODE),
			QuadKind::ClearFloat => ("clearFloat", CLEAR_FLOAT_CODE),
			QuadKind::ClearInteger => ("clearInteger", CLEAR_INTEGER_CODE),
			QuadKind::ClearStencil => ("clearStencil", &[][..]),
		};
		let writes_color = matches!(quad.kind, QuadKind::Float | QuadKind::Volume | QuadKind::Integer | QuadKind::ClearFloat | QuadKind::ClearInteger);
		let writes_depth = matches!(quad.kind, QuadKind::Depth | QuadKind::MultisampleDepth);
		let writes_stencil = matches!(quad.kind, QuadKind::StencilBit | QuadKind::MultisampleStencilBit | QuadKind::ClearStencil);
		let face = D3D12_DEPTH_STENCILOP_DESC { StencilFailOp: D3D12_STENCIL_OP_REPLACE, StencilDepthFailOp: D3D12_STENCIL_OP_REPLACE, StencilPassOp: D3D12_STENCIL_OP_REPLACE, StencilFunc: D3D12_COMPARISON_FUNC_ALWAYS };
		let mut blend = D3D12_BLEND_DESC { IndependentBlendEnable: true.into(), RenderTarget: [create_plain_blend([false; 4]); 8], ..Default::default() };
		if writes_color {
			blend.RenderTarget[0] = create_plain_blend(quad.color_write);
		}
		create_state(device, &StateParts {
			label,
			signature,
			vertex_code: QUAD_VERTEX_CODE,
			fragment_code,
			element_list: &[],
			blend,
			rasterizer: D3D12_RASTERIZER_DESC { FillMode: D3D12_FILL_MODE_SOLID, CullMode: D3D12_CULL_MODE_NONE, DepthClipEnable: true.into(), MultisampleEnable: (quad.target.sample_count > 1).into(), ..Default::default() },
			depth_stencil: D3D12_DEPTH_STENCIL_DESC {
				DepthEnable: writes_depth.into(),
				DepthWriteMask: if writes_depth { D3D12_DEPTH_WRITE_MASK_ALL } else { D3D12_DEPTH_WRITE_MASK_ZERO },
				DepthFunc: D3D12_COMPARISON_FUNC_ALWAYS,
				StencilEnable: writes_stencil.into(),
				StencilReadMask: u8::MAX,
				StencilWriteMask: quad.stencil_write_mask,
				FrontFace: face,
				BackFace: face,
			},
			topology_type: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
			target: &quad.target,
		})
	}

	//==============================================================================
	/// 네모 그리기.
	///
	/// # 인자
	/// - `commands`: 명령의 흐름. (모아 둔 장벽을 먼저 낸다)
	/// - `tables`: 원본의 표를 적을 곳.
	/// - `quad`: 네모.
	/// - `source`: 원본의 보기. (비우기면 None)
	//==============================================================================
	pub(crate) fn draw(&mut self, commands: &mut CommandStream, tables: &mut DescriptorTables, quad: &Quad, source: Option<&Descriptor>) -> Result<(), String> {
		let slot = self.open_pipeline(quad);
		let start_instant = Instant::now();
		let is_ready = slot.is_finished();
		let pipeline = slot.wait()?;
		if !is_ready {
			log_build::<DirectX12Shaders>("네모", &format!("{:?}", quad.kind), start_instant);
		}
		let serials = commands.read_serials();
		let table = match source {
			Some(source) => {
				let mut key = TableKey::new(1);
				key.set(0, source.number);
				Some(tables.find_view_table(&key, &[Some(source.handle)], serials)?)
			}
			None => {
				None
			}
		};
		let values = QuadValues { target_rect: quad.target_rect, source_rect: quad.source_rect, target_size: quad.size.map(|length| length as f32), depth: quad.depth, choice: quad.choice, clear_color: quad.clear_color };
		let list = commands.open_ready_main();
		tables.bind_heaps(&list, serials[0]);
		// SAFETY: 상수의 크기와 인자의 자리는 이 뿌리 서명의 것이고, 판은 부르는 쪽이 걸었다.
		unsafe {
			list.set_root_signature(&self.signature);
			list.set_pipeline_state(&pipeline);
			list.set_constants(CONSTANT_PARAMETER, std::slice::from_raw_parts((&raw const values).cast(), std::mem::size_of::<QuadValues>() / 4));
			if let Some(table) = table {
				list.set_table(VIEW_PARAMETER, table);
			}
			list.set_topology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
			list.set_viewport(&D3D12_VIEWPORT { TopLeftX: 0.0, TopLeftY: 0.0, Width: quad.size[0] as f32, Height: quad.size[1] as f32, MinDepth: 0.0, MaxDepth: 1.0 });
			list.set_scissor(&RECT { left: 0, top: 0, right: quad.size[0] as i32, bottom: quad.size[1] as i32 });
			list.set_stencil_reference(u32::from(quad.stencil_reference));
			list.draw(4, 1, 0, 0);
		}
		Ok(())
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::device::create_device;
	use vanilla::graphicsdevice::shaderpack::{read_sha256, write_hash_text};
	use vanilla::graphicsdevice::TextureFormat;

	//==============================================================================
	/// 창에 옮기는 네모는 그 자리에서 지어지고, 짓지 못하면 까닭이 그대로 온다. (창에 붙이기 앞에 이것으로 가른다)
	//==============================================================================
	#[test]
	fn refused_pipelines_are_reported() {
		let (device, _) = create_device().expect("장치");
		let mut quads = QuadRenderer::new(&device).expect("네모");
		let mut target = TargetSignature::EMPTY;
		target.colors[0] = Some(TextureFormat::Rgba8Unorm);
		assert_eq!(quads.build(&Quad::new(QuadKind::Float, target, [1, 1])), Ok(()));
		quads.pipeline_table.values_mut().for_each(|slot| *slot = BuildSlot::new(|| Err(String::from("받지 않는 DXIL"))));
		assert_eq!(quads.build(&Quad::new(QuadKind::Float, target, [1, 1])), Err(String::from("받지 않는 DXIL")));
	}

	//==============================================================================
	/// 품은 DXIL 이 지금의 HLSL 로 지은 것이다. (글을 고치고 build.sh 를 돌리지 않으면 걸린다)
	//==============================================================================
	#[test]
	fn baked_shaders_match_the_source() {
		assert_eq!(write_hash_text(&read_sha256(include_bytes!("../shaders/quads.hlsl"))), include_str!("../shaders/quads.sha256"));
	}
}
