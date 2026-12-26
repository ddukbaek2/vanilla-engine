//==============================================================================
//! 형식 옮기기. (엔진의 형식과 고정 상태의 값을 DXGI 와 Direct3D 12 의 것으로)
//! - 세 채널의 색은 네 채널로 짓고 읽을 때 알파를 1 로 읽는 보기를 건다. 24 비트 깊이는 32 비트 실수로 짓는다.
//! - 깊이는 셰이더도 읽어야 해서 타입 없는 형식(TYPELESS)으로 짓고, 쓰는 보기와 읽는 보기의 형식을 따로 준다.
//! - 섞기 인자 가운데 알파의 칸은 _COLOR 를 받지 않아 _ALPHA 로 바꾼다.
//==============================================================================
use vanilla::core::colorspace::ColorSpace;
use vanilla::core::compressedtexture::CompressedTextureFormat;
use vanilla::graphics3d::stencilstate::{CompareFunction, StencilOperation};
use vanilla::graphicsdevice::{BlendFactor, BlendOperation, FormatSupport, TextureFormat, Topology, VertexFormat};
use windows::Win32::Graphics::Direct3D::{D3D_PRIMITIVE_TOPOLOGY, D3D_PRIMITIVE_TOPOLOGY_LINELIST, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

/// 엔진의 형식 하나를 쓰임마다의 DXGI 형식으로.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FormatSet {
	/// 자원을 짓는 형식.
	pub(crate) resource: DXGI_FORMAT,
	/// 판에 붙이는 보기의 형식.
	pub(crate) target: DXGI_FORMAT,
	/// 셰이더가 읽는 보기의 형식.
	pub(crate) sampled: DXGI_FORMAT,
	/// 버퍼와 옮길 때 버퍼 쪽의 형식.
	pub(crate) copied: DXGI_FORMAT,
}

//==============================================================================
/// 텍스처로 지을 형식들. (짓지 않는 형식이면 None)
//==============================================================================
pub(crate) fn find_format_set(format: TextureFormat) -> Option<FormatSet> {
	let plain = |format: DXGI_FORMAT| FormatSet { resource: format, target: format, sampled: format, copied: format };
	Some(match format {
		TextureFormat::R8Unorm => plain(DXGI_FORMAT_R8_UNORM),
		TextureFormat::R8Uint => plain(DXGI_FORMAT_R8_UINT),
		TextureFormat::Rg16Uint => plain(DXGI_FORMAT_R16G16_UINT),
		TextureFormat::Rgba16Uint => plain(DXGI_FORMAT_R16G16B16A16_UINT),
		TextureFormat::Rgba8Unorm | TextureFormat::Rgb8Unorm => plain(DXGI_FORMAT_R8G8B8A8_UNORM),
		TextureFormat::Rgba8UnormSrgb => plain(DXGI_FORMAT_R8G8B8A8_UNORM_SRGB),
		TextureFormat::Rgb10A2Unorm => plain(DXGI_FORMAT_R10G10B10A2_UNORM),
		TextureFormat::Rgba16Float | TextureFormat::Rgb16Float => plain(DXGI_FORMAT_R16G16B16A16_FLOAT),
		TextureFormat::Rgba32Float => plain(DXGI_FORMAT_R32G32B32A32_FLOAT),
		TextureFormat::Rgb32Float => return None,
		TextureFormat::Depth16 => FormatSet { resource: DXGI_FORMAT_R16_TYPELESS, target: DXGI_FORMAT_D16_UNORM, sampled: DXGI_FORMAT_R16_UNORM, copied: DXGI_FORMAT_R16_TYPELESS },
		TextureFormat::Depth24 => FormatSet { resource: DXGI_FORMAT_R32_TYPELESS, target: DXGI_FORMAT_D32_FLOAT, sampled: DXGI_FORMAT_R32_FLOAT, copied: DXGI_FORMAT_R32_TYPELESS },
		TextureFormat::Depth24Stencil8 => FormatSet { resource: DXGI_FORMAT_R32G8X24_TYPELESS, target: DXGI_FORMAT_D32_FLOAT_S8X24_UINT, sampled: DXGI_FORMAT_R32_FLOAT_X8X24_TYPELESS, copied: DXGI_FORMAT_R32_TYPELESS },
		TextureFormat::Compressed(compressed_format, color_space) => plain(find_compressed_format(compressed_format, color_space)?),
	})
}

//==============================================================================
/// 압축 형식. (ETC2 와 ASTC 는 DXGI 에 없다, 색 공간이 Linear 면 읽을 때 sRGB 를 푸는 형식)
//==============================================================================
fn find_compressed_format(format: CompressedTextureFormat, color_space: ColorSpace) -> Option<DXGI_FORMAT> {
	let (plain_format, srgb_format) = match format {
		CompressedTextureFormat::Bc1Rgb | CompressedTextureFormat::Bc1Rgba => (DXGI_FORMAT_BC1_UNORM, Some(DXGI_FORMAT_BC1_UNORM_SRGB)),
		CompressedTextureFormat::Bc3 => (DXGI_FORMAT_BC3_UNORM, Some(DXGI_FORMAT_BC3_UNORM_SRGB)),
		CompressedTextureFormat::Bc4 => (DXGI_FORMAT_BC4_UNORM, None),
		CompressedTextureFormat::Bc5 => (DXGI_FORMAT_BC5_UNORM, None),
		CompressedTextureFormat::Bc7 => (DXGI_FORMAT_BC7_UNORM, Some(DXGI_FORMAT_BC7_UNORM_SRGB)),
		CompressedTextureFormat::Rgba16Float => (DXGI_FORMAT_R16G16B16A16_FLOAT, None),
		_ => return None,
	};
	if color_space == ColorSpace::Linear { srgb_format } else { Some(plain_format) }
}

//==============================================================================
/// 셰이더가 읽을 때 알파를 1 로 바꿔 읽는 형식인지. (채널이 셋인데 알파가 있는 형식으로 지은 것)
//==============================================================================
pub(crate) fn is_alpha_ignored(format: TextureFormat) -> bool {
	matches!(format, TextureFormat::Rgb8Unorm | TextureFormat::Rgb16Float | TextureFormat::Compressed(CompressedTextureFormat::Bc1Rgb, _))
}

//==============================================================================
/// 한 형식이 받는 멀티샘플의 표본 수인지.
//==============================================================================
pub(crate) fn supports_sample_count(device: &ID3D12Device, format: DXGI_FORMAT, sample_count: u32) -> bool {
	let mut levels = D3D12_FEATURE_DATA_MULTISAMPLE_QUALITY_LEVELS { Format: format, SampleCount: sample_count, ..Default::default() };
	// SAFETY: 물음의 구조체와 크기가 맞다.
	let result = unsafe { device.CheckFeatureSupport(D3D12_FEATURE_MULTISAMPLE_QUALITY_LEVELS, (&raw mut levels).cast(), std::mem::size_of_val(&levels) as u32) };
	result.is_ok() && levels.NumQualityLevels > 0
}

//==============================================================================
/// 형식 하나로 할 수 있는 일. (장치에 묻는다, 정수는 GL 장치와 같이 멀티샘플을 주지 않는다)
///
/// # 인자
/// - `device`: 장치.
/// - `format`: 형식.
//==============================================================================
pub(crate) fn read_support(device: &ID3D12Device, format: TextureFormat) -> FormatSupport {
	let Some(format_set) = find_format_set(format) else {
		return FormatSupport::default();
	};
	let read_flags = |format: DXGI_FORMAT| {
		let mut support = D3D12_FEATURE_DATA_FORMAT_SUPPORT { Format: format, ..Default::default() };
		// SAFETY: 물음의 구조체와 크기가 맞다.
		let result = unsafe { device.CheckFeatureSupport(D3D12_FEATURE_FORMAT_SUPPORT, (&raw mut support).cast(), std::mem::size_of_val(&support) as u32) };
		if result.is_ok() { support.Support1.0 } else { 0 }
	};
	let (sampled_flags, target_flags) = (read_flags(format_set.sampled), read_flags(format_set.target));
	let has = |flags: i32, flag: D3D12_FORMAT_SUPPORT1| flags & flag.0 != 0;
	let is_sampled = has(sampled_flags, D3D12_FORMAT_SUPPORT1_SHADER_SAMPLE) || has(sampled_flags, D3D12_FORMAT_SUPPORT1_SHADER_LOAD);
	let is_render_target = if format.is_depth() { has(target_flags, D3D12_FORMAT_SUPPORT1_DEPTH_STENCIL) } else { has(target_flags, D3D12_FORMAT_SUPPORT1_RENDER_TARGET) };
	let is_multisampled = is_render_target && !format.is_integer();
	FormatSupport {
		is_sampled,
		is_filtered: !format.is_integer() && has(sampled_flags, D3D12_FORMAT_SUPPORT1_SHADER_SAMPLE),
		// 기능 단계 11_0 은 깊이 형식 셋 모두의 견주며 거르기를 보장한다. (묻는 답에 빠뜨리는 드라이버가 있어 묻지 않는다)
		is_compare_filtered: format.is_depth() && is_sampled,
		is_render_target,
		is_blended: !format.is_depth() && !format.is_integer() && has(target_flags, D3D12_FORMAT_SUPPORT1_BLENDABLE),
		sample_counts: if is_multisampled { [8, 4, 2].into_iter().filter(|sample_count| supports_sample_count(device, format_set.target, *sample_count)).collect() } else { Vec::new() },
	}
}

//==============================================================================
/// 정점 속성의 형식.
/// - Uscaled16x4 는 DXGI 에 없다. 16 비트 정수로 걸고, 그 속성을 정수로 받는 변형의 셰이더를 쓴다.
//==============================================================================
pub(crate) fn read_vertex_format(format: VertexFormat) -> DXGI_FORMAT {
	match format {
		VertexFormat::Float1 => DXGI_FORMAT_R32_FLOAT,
		VertexFormat::Float2 => DXGI_FORMAT_R32G32_FLOAT,
		VertexFormat::Float3 => DXGI_FORMAT_R32G32B32_FLOAT,
		VertexFormat::Float4 => DXGI_FORMAT_R32G32B32A32_FLOAT,
		VertexFormat::Uint16x4 | VertexFormat::Uscaled16x4 => DXGI_FORMAT_R16G16B16A16_UINT,
		VertexFormat::Unorm8x4 => DXGI_FORMAT_R8G8B8A8_UNORM,
	}
}

//==============================================================================
/// 견주기.
//==============================================================================
pub(crate) fn read_compare_function(compare: CompareFunction) -> D3D12_COMPARISON_FUNC {
	match compare {
		CompareFunction::Never => D3D12_COMPARISON_FUNC_NEVER,
		CompareFunction::Less => D3D12_COMPARISON_FUNC_LESS,
		CompareFunction::Equal => D3D12_COMPARISON_FUNC_EQUAL,
		CompareFunction::LessEqual => D3D12_COMPARISON_FUNC_LESS_EQUAL,
		CompareFunction::Greater => D3D12_COMPARISON_FUNC_GREATER,
		CompareFunction::NotEqual => D3D12_COMPARISON_FUNC_NOT_EQUAL,
		CompareFunction::GreaterEqual => D3D12_COMPARISON_FUNC_GREATER_EQUAL,
		CompareFunction::Always => D3D12_COMPARISON_FUNC_ALWAYS,
	}
}

//==============================================================================
/// 스텐실 연산. (GL 의 INCR 과 DECR 은 끝에서 멈춘다)
//==============================================================================
pub(crate) fn read_stencil_operation(operation: StencilOperation) -> D3D12_STENCIL_OP {
	match operation {
		StencilOperation::Keep => D3D12_STENCIL_OP_KEEP,
		StencilOperation::Zero => D3D12_STENCIL_OP_ZERO,
		StencilOperation::Replace => D3D12_STENCIL_OP_REPLACE,
		StencilOperation::Increment => D3D12_STENCIL_OP_INCR_SAT,
		StencilOperation::Decrement => D3D12_STENCIL_OP_DECR_SAT,
		StencilOperation::Invert => D3D12_STENCIL_OP_INVERT,
		StencilOperation::IncrementWrap => D3D12_STENCIL_OP_INCR,
		StencilOperation::DecrementWrap => D3D12_STENCIL_OP_DECR,
	}
}

//==============================================================================
/// 색의 섞기 인자.
///
/// # 인자
/// - `factor`: 인자.
/// - `is_target_opaque`: 판의 알파가 늘 1 인지. (세 채널 판을 네 채널로 지은 것, GL 은 없는 알파를 1 로 읽는다)
/// - `has_alpha_factor`: 섞기 색의 알파만 읽는 인자가 있는 기기인지. (없으면 섞기 색의 네 채널에 알파를 담아 건다)
//==============================================================================
pub(crate) fn read_color_blend_factor(factor: BlendFactor, is_target_opaque: bool, has_alpha_factor: bool) -> D3D12_BLEND {
	match factor {
		BlendFactor::Zero => D3D12_BLEND_ZERO,
		BlendFactor::One => D3D12_BLEND_ONE,
		BlendFactor::SourceColor => D3D12_BLEND_SRC_COLOR,
		BlendFactor::OneMinusSourceColor => D3D12_BLEND_INV_SRC_COLOR,
		BlendFactor::SourceAlpha => D3D12_BLEND_SRC_ALPHA,
		BlendFactor::OneMinusSourceAlpha => D3D12_BLEND_INV_SRC_ALPHA,
		BlendFactor::TargetColor => D3D12_BLEND_DEST_COLOR,
		BlendFactor::OneMinusTargetColor => D3D12_BLEND_INV_DEST_COLOR,
		BlendFactor::TargetAlpha if is_target_opaque => D3D12_BLEND_ONE,
		BlendFactor::TargetAlpha => D3D12_BLEND_DEST_ALPHA,
		BlendFactor::OneMinusTargetAlpha | BlendFactor::SourceAlphaSaturate if is_target_opaque => D3D12_BLEND_ZERO,
		BlendFactor::OneMinusTargetAlpha => D3D12_BLEND_INV_DEST_ALPHA,
		BlendFactor::ConstantAlpha if has_alpha_factor => D3D12_BLEND_ALPHA_FACTOR,
		BlendFactor::OneMinusConstantAlpha if has_alpha_factor => D3D12_BLEND_INV_ALPHA_FACTOR,
		BlendFactor::ConstantColor | BlendFactor::ConstantAlpha => D3D12_BLEND_BLEND_FACTOR,
		BlendFactor::OneMinusConstantColor | BlendFactor::OneMinusConstantAlpha => D3D12_BLEND_INV_BLEND_FACTOR,
		BlendFactor::SourceAlphaSaturate => D3D12_BLEND_SRC_ALPHA_SAT,
	}
}

//==============================================================================
/// 알파의 섞기 인자. (_COLOR 는 받지 않는다, 알파에서는 _ALPHA 와 같은 뜻이다)
//==============================================================================
pub(crate) fn read_alpha_blend_factor(factor: BlendFactor, is_target_opaque: bool) -> D3D12_BLEND {
	let factor = match factor {
		BlendFactor::SourceColor => BlendFactor::SourceAlpha,
		BlendFactor::OneMinusSourceColor => BlendFactor::OneMinusSourceAlpha,
		BlendFactor::TargetColor => BlendFactor::TargetAlpha,
		BlendFactor::OneMinusTargetColor => BlendFactor::OneMinusTargetAlpha,
		BlendFactor::ConstantAlpha => BlendFactor::ConstantColor,
		BlendFactor::OneMinusConstantAlpha => BlendFactor::OneMinusConstantColor,
		// 알파의 인자로는 늘 1 이다.
		BlendFactor::SourceAlphaSaturate => BlendFactor::One,
		_ => factor,
	};
	read_color_blend_factor(factor, is_target_opaque, false)
}

//==============================================================================
/// 섞기 식.
//==============================================================================
pub(crate) fn read_blend_operation(operation: BlendOperation) -> D3D12_BLEND_OP {
	match operation {
		BlendOperation::Add => D3D12_BLEND_OP_ADD,
		BlendOperation::Subtract => D3D12_BLEND_OP_SUBTRACT,
		BlendOperation::ReverseSubtract => D3D12_BLEND_OP_REV_SUBTRACT,
		BlendOperation::Minimum => D3D12_BLEND_OP_MIN,
		BlendOperation::Maximum => D3D12_BLEND_OP_MAX,
	}
}

//==============================================================================
/// 도형. (점은 사각형으로 펼쳐 이어진 삼각형으로 그린다)
//==============================================================================
pub(crate) fn read_topology(topology: Topology) -> D3D_PRIMITIVE_TOPOLOGY {
	match topology {
		Topology::Triangles => D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
		Topology::TriangleStrip | Topology::Points => D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP,
		Topology::Lines => D3D_PRIMITIVE_TOPOLOGY_LINELIST,
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	//==============================================================================
	/// 알파의 칸에는 _COLOR 인자가 나오지 않는다. (있으면 파이프라인이 지어지지 않는다)
	//==============================================================================
	#[test]
	fn alpha_factors_never_read_colors() {
		let factor_list = [
			BlendFactor::Zero, BlendFactor::One, BlendFactor::SourceColor, BlendFactor::OneMinusSourceColor, BlendFactor::SourceAlpha, BlendFactor::OneMinusSourceAlpha, BlendFactor::TargetColor, BlendFactor::OneMinusTargetColor, BlendFactor::TargetAlpha, BlendFactor::OneMinusTargetAlpha,
			BlendFactor::ConstantColor, BlendFactor::OneMinusConstantColor, BlendFactor::ConstantAlpha, BlendFactor::OneMinusConstantAlpha, BlendFactor::SourceAlphaSaturate,
		];
		for factor in factor_list {
			for is_target_opaque in [false, true] {
				let blend = read_alpha_blend_factor(factor, is_target_opaque);
				assert!(![D3D12_BLEND_SRC_COLOR, D3D12_BLEND_INV_SRC_COLOR, D3D12_BLEND_DEST_COLOR, D3D12_BLEND_INV_DEST_COLOR, D3D12_BLEND_SRC_ALPHA_SAT].contains(&blend), "{:?}", factor);
			}
		}
		assert_eq!(read_alpha_blend_factor(BlendFactor::OneMinusTargetColor, true), D3D12_BLEND_ZERO);
	}
}
