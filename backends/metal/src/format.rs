//==============================================================================
//! 형식 옮기기. (엔진의 형식과 상태의 값을 Metal 의 것으로)
//! - Metal 에는 세 채널의 색 형식과 24 비트 깊이가 없다. 세 채널은 네 채널로 짓고 읽을 때 알파를 1 로 읽는 보기(view)를 걸고, 24 비트 깊이는 32 비트 실수로 짓는다.
//!   올리고 읽는 바이트의 꼴은 backends/shared 의 texels.rs 가 바꾼다.
//==============================================================================
use objc2::runtime::ProtocolObject;
use objc2_metal::{MTLBlendFactor, MTLBlendOperation, MTLCompareFunction, MTLDevice, MTLGPUFamily, MTLPixelFormat, MTLPrimitiveType, MTLStencilOperation, MTLVertexFormat};
use vanilla::core::colorspace::ColorSpace;
use vanilla::core::compressedtexture::CompressedTextureFormat;
use vanilla::graphicsdevice::{BlendFactor, BlendOperation, FormatSupport, TextureFormat, Topology, VertexFormat};
use vanilla::graphics3d::stencilstate::{CompareFunction, StencilOperation};

//==============================================================================
/// 텍스처로 지을 Metal 의 형식. (짓지 않는 형식이면 None)
/// - 압축 텍스처의 색 공간은 Linear 면 읽을 때 sRGB 를 푸는 형식이다. 색이 아닌 형식(BC4, BC5)에는 그런 형식이 없다.
//==============================================================================
pub(crate) fn find_pixel_format(format: TextureFormat) -> Option<MTLPixelFormat> {
	Some(match format {
		TextureFormat::R8Unorm => MTLPixelFormat::R8Unorm,
		TextureFormat::R8Uint => MTLPixelFormat::R8Uint,
		TextureFormat::Rg16Uint => MTLPixelFormat::RG16Uint,
		TextureFormat::Rgba16Uint => MTLPixelFormat::RGBA16Uint,
		TextureFormat::Rgba8Unorm | TextureFormat::Rgb8Unorm => MTLPixelFormat::RGBA8Unorm,
		TextureFormat::Rgba8UnormSrgb => MTLPixelFormat::RGBA8Unorm_sRGB,
		TextureFormat::Rgb10A2Unorm => MTLPixelFormat::RGB10A2Unorm,
		TextureFormat::Rgba16Float | TextureFormat::Rgb16Float => MTLPixelFormat::RGBA16Float,
		TextureFormat::Rgba32Float => MTLPixelFormat::RGBA32Float,
		TextureFormat::Rgb32Float => return None,
		TextureFormat::Depth16 => MTLPixelFormat::Depth16Unorm,
		TextureFormat::Depth24 => MTLPixelFormat::Depth32Float,
		TextureFormat::Depth24Stencil8 => MTLPixelFormat::Depth32Float_Stencil8,
		TextureFormat::Compressed(compressed_format, color_space) => return find_compressed_format(compressed_format, color_space),
	})
}

//==============================================================================
/// 압축 형식.
//==============================================================================
fn find_compressed_format(format: CompressedTextureFormat, color_space: ColorSpace) -> Option<MTLPixelFormat> {
	let (plain_format, srgb_format) = match format {
		CompressedTextureFormat::Bc1Rgb | CompressedTextureFormat::Bc1Rgba => (MTLPixelFormat::BC1_RGBA, Some(MTLPixelFormat::BC1_RGBA_sRGB)),
		CompressedTextureFormat::Bc3 => (MTLPixelFormat::BC3_RGBA, Some(MTLPixelFormat::BC3_RGBA_sRGB)),
		CompressedTextureFormat::Bc4 => (MTLPixelFormat::BC4_RUnorm, None),
		CompressedTextureFormat::Bc5 => (MTLPixelFormat::BC5_RGUnorm, None),
		CompressedTextureFormat::Bc7 => (MTLPixelFormat::BC7_RGBAUnorm, Some(MTLPixelFormat::BC7_RGBAUnorm_sRGB)),
		CompressedTextureFormat::Etc2Rgb8 => (MTLPixelFormat::ETC2_RGB8, Some(MTLPixelFormat::ETC2_RGB8_sRGB)),
		CompressedTextureFormat::Etc2Rgb8a1 => (MTLPixelFormat::ETC2_RGB8A1, Some(MTLPixelFormat::ETC2_RGB8A1_sRGB)),
		CompressedTextureFormat::Etc2Rgba8 => (MTLPixelFormat::EAC_RGBA8, Some(MTLPixelFormat::EAC_RGBA8_sRGB)),
		CompressedTextureFormat::Astc4x4 => (MTLPixelFormat::ASTC_4x4_LDR, Some(MTLPixelFormat::ASTC_4x4_sRGB)),
		CompressedTextureFormat::Astc5x4 => (MTLPixelFormat::ASTC_5x4_LDR, Some(MTLPixelFormat::ASTC_5x4_sRGB)),
		CompressedTextureFormat::Astc5x5 => (MTLPixelFormat::ASTC_5x5_LDR, Some(MTLPixelFormat::ASTC_5x5_sRGB)),
		CompressedTextureFormat::Astc6x5 => (MTLPixelFormat::ASTC_6x5_LDR, Some(MTLPixelFormat::ASTC_6x5_sRGB)),
		CompressedTextureFormat::Astc6x6 => (MTLPixelFormat::ASTC_6x6_LDR, Some(MTLPixelFormat::ASTC_6x6_sRGB)),
		CompressedTextureFormat::Astc8x5 => (MTLPixelFormat::ASTC_8x5_LDR, Some(MTLPixelFormat::ASTC_8x5_sRGB)),
		CompressedTextureFormat::Astc8x6 => (MTLPixelFormat::ASTC_8x6_LDR, Some(MTLPixelFormat::ASTC_8x6_sRGB)),
		CompressedTextureFormat::Astc8x8 => (MTLPixelFormat::ASTC_8x8_LDR, Some(MTLPixelFormat::ASTC_8x8_sRGB)),
		CompressedTextureFormat::Rgba16Float => (MTLPixelFormat::RGBA16Float, None),
	};
	if color_space == ColorSpace::Linear { srgb_format } else { Some(plain_format) }
}

//==============================================================================
/// 형식 하나로 할 수 있는 일. (Metal Feature Set Tables 의 맥 줄과 같다, 정수는 GL 장치와 같이 멀티샘플을 주지 않는다)
///
/// # 인자
/// - `device`: 장치.
/// - `format`: 형식.
/// - `sample_count_list`: 장치가 받는 표본 수. (큰 것부터)
//==============================================================================
pub(crate) fn read_support(device: &ProtocolObject<dyn MTLDevice>, format: TextureFormat, sample_count_list: &[u32]) -> FormatSupport {
	if find_pixel_format(format).is_none() {
		return FormatSupport::default();
	}
	let sample_counts = sample_count_list.to_vec();
	match format {
		TextureFormat::R8Uint | TextureFormat::Rg16Uint | TextureFormat::Rgba16Uint => {
			FormatSupport { is_sampled: true, is_render_target: true, ..FormatSupport::default() }
		}
		TextureFormat::Compressed(compressed_format, _) => {
			let is_sampled = match compressed_format {
				CompressedTextureFormat::Bc1Rgb | CompressedTextureFormat::Bc1Rgba | CompressedTextureFormat::Bc3 | CompressedTextureFormat::Bc4 | CompressedTextureFormat::Bc5 | CompressedTextureFormat::Bc7 => device.supportsBCTextureCompression(),
				CompressedTextureFormat::Rgba16Float => true,
				// ETC2 와 ASTC 는 애플 GPU 에만 있다. (인텔 맥의 GPU 에는 없다)
				_ => device.supportsFamily(MTLGPUFamily::Apple2),
			};
			FormatSupport { is_sampled, is_filtered: is_sampled, ..FormatSupport::default() }
		}
		TextureFormat::Rgba32Float => {
			FormatSupport { is_sampled: true, is_filtered: device.supports32BitFloatFiltering(), is_render_target: true, is_blended: true, sample_counts: if device.supports32BitMSAA() { sample_counts } else { Vec::new() }, ..FormatSupport::default() }
		}
		TextureFormat::Depth16 | TextureFormat::Depth24 | TextureFormat::Depth24Stencil8 => {
			// 32 비트 실수 깊이를 견주지 않고 거르는 것은 맥 계열의 GPU 만 받는다.
			let is_filtered = format == TextureFormat::Depth16 || device.supportsFamily(MTLGPUFamily::Mac2);
			FormatSupport { is_sampled: true, is_filtered, is_compare_filtered: true, is_render_target: true, sample_counts, ..FormatSupport::default() }
		}
		_ => {
			FormatSupport { is_sampled: true, is_filtered: true, is_render_target: true, is_blended: true, sample_counts, ..FormatSupport::default() }
		}
	}
}

//==============================================================================
/// 정점 속성의 형식.
/// - Uscaled16x4 는 16 비트 정수 형식 그대로다. 셰이더의 속성이 실수면 Metal 이 정수를 그 값의 실수로 바꿔 준다. (7 은 7.0, 이 크레이트의 시험이 65535 까지 확인한다)
//==============================================================================
pub(crate) fn read_vertex_format(format: VertexFormat) -> MTLVertexFormat {
	match format {
		VertexFormat::Float1 => MTLVertexFormat::Float,
		VertexFormat::Float2 => MTLVertexFormat::Float2,
		VertexFormat::Float3 => MTLVertexFormat::Float3,
		VertexFormat::Float4 => MTLVertexFormat::Float4,
		VertexFormat::Uint16x4 | VertexFormat::Uscaled16x4 => MTLVertexFormat::UShort4,
		VertexFormat::Unorm8x4 => MTLVertexFormat::UChar4Normalized,
	}
}

//==============================================================================
/// 견주기.
//==============================================================================
pub(crate) fn read_compare_function(compare: CompareFunction) -> MTLCompareFunction {
	match compare {
		CompareFunction::Never => MTLCompareFunction::Never,
		CompareFunction::Less => MTLCompareFunction::Less,
		CompareFunction::Equal => MTLCompareFunction::Equal,
		CompareFunction::LessEqual => MTLCompareFunction::LessEqual,
		CompareFunction::Greater => MTLCompareFunction::Greater,
		CompareFunction::NotEqual => MTLCompareFunction::NotEqual,
		CompareFunction::GreaterEqual => MTLCompareFunction::GreaterEqual,
		CompareFunction::Always => MTLCompareFunction::Always,
	}
}

//==============================================================================
/// 스텐실 연산. (GL 의 INCR 과 DECR 은 끝에서 멈춘다)
//==============================================================================
pub(crate) fn read_stencil_operation(operation: StencilOperation) -> MTLStencilOperation {
	match operation {
		StencilOperation::Keep => MTLStencilOperation::Keep,
		StencilOperation::Zero => MTLStencilOperation::Zero,
		StencilOperation::Replace => MTLStencilOperation::Replace,
		StencilOperation::Increment => MTLStencilOperation::IncrementClamp,
		StencilOperation::Decrement => MTLStencilOperation::DecrementClamp,
		StencilOperation::Invert => MTLStencilOperation::Invert,
		StencilOperation::IncrementWrap => MTLStencilOperation::IncrementWrap,
		StencilOperation::DecrementWrap => MTLStencilOperation::DecrementWrap,
	}
}

//==============================================================================
/// 섞기 인자.
///
/// # 인자
/// - `factor`: 인자.
/// - `is_target_opaque`: 판의 알파가 늘 1 인지. (세 채널 판을 네 채널로 지은 것, GL 은 없는 알파를 1 로 읽는다)
//==============================================================================
pub(crate) fn read_blend_factor(factor: BlendFactor, is_target_opaque: bool) -> MTLBlendFactor {
	match factor {
		BlendFactor::Zero => MTLBlendFactor::Zero,
		BlendFactor::One => MTLBlendFactor::One,
		BlendFactor::SourceColor => MTLBlendFactor::SourceColor,
		BlendFactor::OneMinusSourceColor => MTLBlendFactor::OneMinusSourceColor,
		BlendFactor::SourceAlpha => MTLBlendFactor::SourceAlpha,
		BlendFactor::OneMinusSourceAlpha => MTLBlendFactor::OneMinusSourceAlpha,
		BlendFactor::TargetColor => MTLBlendFactor::DestinationColor,
		BlendFactor::OneMinusTargetColor => MTLBlendFactor::OneMinusDestinationColor,
		BlendFactor::TargetAlpha if is_target_opaque => MTLBlendFactor::One,
		BlendFactor::TargetAlpha => MTLBlendFactor::DestinationAlpha,
		BlendFactor::OneMinusTargetAlpha | BlendFactor::SourceAlphaSaturate if is_target_opaque => MTLBlendFactor::Zero,
		BlendFactor::OneMinusTargetAlpha => MTLBlendFactor::OneMinusDestinationAlpha,
		BlendFactor::ConstantColor => MTLBlendFactor::BlendColor,
		BlendFactor::OneMinusConstantColor => MTLBlendFactor::OneMinusBlendColor,
		BlendFactor::ConstantAlpha => MTLBlendFactor::BlendAlpha,
		BlendFactor::OneMinusConstantAlpha => MTLBlendFactor::OneMinusBlendAlpha,
		BlendFactor::SourceAlphaSaturate => MTLBlendFactor::SourceAlphaSaturated,
	}
}

//==============================================================================
/// 섞기 식.
//==============================================================================
pub(crate) fn read_blend_operation(operation: BlendOperation) -> MTLBlendOperation {
	match operation {
		BlendOperation::Add => MTLBlendOperation::Add,
		BlendOperation::Subtract => MTLBlendOperation::Subtract,
		BlendOperation::ReverseSubtract => MTLBlendOperation::ReverseSubtract,
		BlendOperation::Minimum => MTLBlendOperation::Min,
		BlendOperation::Maximum => MTLBlendOperation::Max,
	}
}

//==============================================================================
/// 도형.
//==============================================================================
pub(crate) fn read_primitive_type(topology: Topology) -> MTLPrimitiveType {
	match topology {
		Topology::Triangles => MTLPrimitiveType::Triangle,
		Topology::TriangleStrip => MTLPrimitiveType::TriangleStrip,
		Topology::Lines => MTLPrimitiveType::Line,
		Topology::Points => MTLPrimitiveType::Point,
	}
}
