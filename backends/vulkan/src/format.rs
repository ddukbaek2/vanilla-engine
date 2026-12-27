//==============================================================================
//! 형식 옮기기. (엔진의 형식과 고정 상태의 값을 Vulkan 의 것으로)
//! - 세 채널의 색은 네 채널로 짓고 읽을 때 알파를 1 로 읽는 보기를 건다. 세 채널 형식은 그리거나 읽기를 받지 않는 GPU 가 대부분이라 묻지 않는다. (DirectX 12 의 장치와 같다)
//! - 24 비트 깊이는 32 비트 실수를 먼저 묻고, 받지 않는 GPU 면 24 비트로 짓는다. (Vulkan 은 둘 가운데 하나를 보장한다)
//! - 압축 형식은 GPU 가 받는 것을 모두 그대로 쓴다. (BC, ETC2, ASTC)
//==============================================================================
use ash::vk;
use vanilla::core::colorspace::ColorSpace;
use vanilla::core::compressedtexture::CompressedTextureFormat;
use vanilla::graphics3d::stencilstate::{CompareFunction, StencilOperation};
use vanilla::graphicsdevice::{BlendFactor, BlendOperation, FormatSupport, TextureFormat, Topology, VertexFormat};

/// 묻는 표본 수. (많은 것부터)
const SAMPLE_COUNT_LIST: [u32; 3] = [8, 4, 2];

/// GPU 마다 다르게 고른 형식.
#[derive(Clone, Copy)]
pub(crate) struct FormatTable {
	/// 24 비트 깊이를 담는 형식.
	depth: vk::Format,
	/// 24 비트 깊이와 스텐실을 담는 형식.
	depth_stencil: vk::Format,
}

impl FormatTable {
	//==============================================================================
	/// GPU 에 물어 고르기.
	///
	/// # 인자
	/// - `instance`: 인스턴스.
	/// - `physical_device`: GPU.
	//==============================================================================
	pub(crate) fn new(instance: &ash::Instance, physical_device: vk::PhysicalDevice) -> FormatTable {
		let pick = |format_list: [vk::Format; 2]| {
			let wanted = vk::FormatFeatureFlags::DEPTH_STENCIL_ATTACHMENT | vk::FormatFeatureFlags::SAMPLED_IMAGE;
			// SAFETY: 이 GPU 의 물음이다.
			format_list.into_iter().find(|format| unsafe { instance.get_physical_device_format_properties(physical_device, *format) }.optimal_tiling_features.contains(wanted)).unwrap_or(format_list[0])
		};
		FormatTable { depth: pick([vk::Format::D32_SFLOAT, vk::Format::X8_D24_UNORM_PACK32]), depth_stencil: pick([vk::Format::D32_SFLOAT_S8_UINT, vk::Format::D24_UNORM_S8_UINT]) }
	}

	//==============================================================================
	/// 텍스처로 지을 형식. (짓지 않는 형식이면 None)
	//==============================================================================
	pub(crate) fn find(&self, format: TextureFormat) -> Option<vk::Format> {
		Some(match format {
			TextureFormat::R8Unorm => vk::Format::R8_UNORM,
			TextureFormat::R8Uint => vk::Format::R8_UINT,
			TextureFormat::Rg16Uint => vk::Format::R16G16_UINT,
			TextureFormat::Rgba16Uint => vk::Format::R16G16B16A16_UINT,
			TextureFormat::Rgba8Unorm | TextureFormat::Rgb8Unorm => vk::Format::R8G8B8A8_UNORM,
			TextureFormat::Rgba8UnormSrgb => vk::Format::R8G8B8A8_SRGB,
			// 빨강이 아래 10 비트다.
			TextureFormat::Rgb10A2Unorm => vk::Format::A2B10G10R10_UNORM_PACK32,
			TextureFormat::Rgba16Float | TextureFormat::Rgb16Float => vk::Format::R16G16B16A16_SFLOAT,
			TextureFormat::Rgba32Float => vk::Format::R32G32B32A32_SFLOAT,
			TextureFormat::Rgb32Float => return None,
			TextureFormat::Depth16 => vk::Format::D16_UNORM,
			TextureFormat::Depth24 => self.depth,
			TextureFormat::Depth24Stencil8 => self.depth_stencil,
			TextureFormat::Compressed(compressed_format, color_space) => find_compressed_format(compressed_format, color_space)?,
		})
	}

	//==============================================================================
	/// 이 형식의 깊이가 24 비트 정수로 놓이는지. (32 비트 실수로 바꾼 바이트를 한 번 더 바꿔 올린다)
	//==============================================================================
	pub(crate) fn is_integer_depth(&self, format: TextureFormat) -> bool {
		match format {
			TextureFormat::Depth24 => self.depth == vk::Format::X8_D24_UNORM_PACK32,
			TextureFormat::Depth24Stencil8 => self.depth_stencil == vk::Format::D24_UNORM_S8_UINT,
			_ => false,
		}
	}
}

//==============================================================================
/// 압축 형식. (색 공간이 Linear 면 읽을 때 sRGB 를 푸는 형식)
//==============================================================================
fn find_compressed_format(format: CompressedTextureFormat, color_space: ColorSpace) -> Option<vk::Format> {
	let (plain_format, srgb_format) = match format {
		CompressedTextureFormat::Bc1Rgb => (vk::Format::BC1_RGB_UNORM_BLOCK, Some(vk::Format::BC1_RGB_SRGB_BLOCK)),
		CompressedTextureFormat::Bc1Rgba => (vk::Format::BC1_RGBA_UNORM_BLOCK, Some(vk::Format::BC1_RGBA_SRGB_BLOCK)),
		CompressedTextureFormat::Bc3 => (vk::Format::BC3_UNORM_BLOCK, Some(vk::Format::BC3_SRGB_BLOCK)),
		CompressedTextureFormat::Bc4 => (vk::Format::BC4_UNORM_BLOCK, None),
		CompressedTextureFormat::Bc5 => (vk::Format::BC5_UNORM_BLOCK, None),
		CompressedTextureFormat::Bc7 => (vk::Format::BC7_UNORM_BLOCK, Some(vk::Format::BC7_SRGB_BLOCK)),
		CompressedTextureFormat::Etc2Rgb8 => (vk::Format::ETC2_R8G8B8_UNORM_BLOCK, Some(vk::Format::ETC2_R8G8B8_SRGB_BLOCK)),
		CompressedTextureFormat::Etc2Rgb8a1 => (vk::Format::ETC2_R8G8B8A1_UNORM_BLOCK, Some(vk::Format::ETC2_R8G8B8A1_SRGB_BLOCK)),
		CompressedTextureFormat::Etc2Rgba8 => (vk::Format::ETC2_R8G8B8A8_UNORM_BLOCK, Some(vk::Format::ETC2_R8G8B8A8_SRGB_BLOCK)),
		CompressedTextureFormat::Astc4x4 => (vk::Format::ASTC_4X4_UNORM_BLOCK, Some(vk::Format::ASTC_4X4_SRGB_BLOCK)),
		CompressedTextureFormat::Astc5x4 => (vk::Format::ASTC_5X4_UNORM_BLOCK, Some(vk::Format::ASTC_5X4_SRGB_BLOCK)),
		CompressedTextureFormat::Astc5x5 => (vk::Format::ASTC_5X5_UNORM_BLOCK, Some(vk::Format::ASTC_5X5_SRGB_BLOCK)),
		CompressedTextureFormat::Astc6x5 => (vk::Format::ASTC_6X5_UNORM_BLOCK, Some(vk::Format::ASTC_6X5_SRGB_BLOCK)),
		CompressedTextureFormat::Astc6x6 => (vk::Format::ASTC_6X6_UNORM_BLOCK, Some(vk::Format::ASTC_6X6_SRGB_BLOCK)),
		CompressedTextureFormat::Astc8x5 => (vk::Format::ASTC_8X5_UNORM_BLOCK, Some(vk::Format::ASTC_8X5_SRGB_BLOCK)),
		CompressedTextureFormat::Astc8x6 => (vk::Format::ASTC_8X6_UNORM_BLOCK, Some(vk::Format::ASTC_8X6_SRGB_BLOCK)),
		CompressedTextureFormat::Astc8x8 => (vk::Format::ASTC_8X8_UNORM_BLOCK, Some(vk::Format::ASTC_8X8_SRGB_BLOCK)),
		CompressedTextureFormat::Rgba16Float => (vk::Format::R16G16B16A16_SFLOAT, None),
	};
	if color_space == ColorSpace::Linear { srgb_format } else { Some(plain_format) }
}

//==============================================================================
/// 판에 붙이는 이미지의 쓰임. (옮기기의 원본과 대상, 셰이더의 읽기까지)
///
/// # 인자
/// - `is_depth`: 깊이 형식인지.
/// - `is_multisampled`: 멀티샘플인지. (셰이더가 읽는 것은 깊이를 풀 때뿐이고, 옮겨 받지 않는 색은 쓰임을 줄인다)
//==============================================================================
pub(crate) fn read_target_usage(is_depth: bool, is_multisampled: bool) -> vk::ImageUsageFlags {
	let copied = vk::ImageUsageFlags::TRANSFER_SRC | vk::ImageUsageFlags::TRANSFER_DST;
	match (is_depth, is_multisampled) {
		(true, _) => copied | vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT | vk::ImageUsageFlags::SAMPLED,
		(false, false) => copied | vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::SAMPLED,
		(false, true) => copied | vk::ImageUsageFlags::COLOR_ATTACHMENT,
	}
}

//==============================================================================
/// 한 형식의 판이 그 표본 수로 지어지는지.
//==============================================================================
pub(crate) fn supports_sample_count(instance: &ash::Instance, physical_device: vk::PhysicalDevice, format: vk::Format, is_depth: bool, sample_count: u32) -> bool {
	// SAFETY: 이 GPU 의 물음이다. (받지 않는 짝이면 실패한다)
	let result = unsafe { instance.get_physical_device_image_format_properties(physical_device, format, vk::ImageType::TYPE_2D, vk::ImageTiling::OPTIMAL, read_target_usage(is_depth, true), vk::ImageCreateFlags::empty()) };
	result.is_ok_and(|properties| properties.sample_counts.contains(vk::SampleCountFlags::from_raw(sample_count)))
}

//==============================================================================
/// 형식 하나로 할 수 있는 일. (GPU 에 묻는다, 정수는 GL 장치와 같이 멀티샘플을 주지 않는다)
///
/// # 인자
/// - `instance`: 인스턴스.
/// - `physical_device`: GPU.
/// - `formats`: 이 GPU 가 고른 형식.
/// - `format`: 물을 형식.
//==============================================================================
pub(crate) fn read_support(instance: &ash::Instance, physical_device: vk::PhysicalDevice, formats: &FormatTable, format: TextureFormat) -> FormatSupport {
	let Some(vulkan_format) = formats.find(format) else {
		return FormatSupport::default();
	};
	// SAFETY: 이 GPU 의 물음이다.
	let features = unsafe { instance.get_physical_device_format_properties(physical_device, vulkan_format) }.optimal_tiling_features;
	let is_sampled = features.contains(vk::FormatFeatureFlags::SAMPLED_IMAGE);
	let is_linear = is_sampled && !format.is_integer() && features.contains(vk::FormatFeatureFlags::SAMPLED_IMAGE_FILTER_LINEAR);
	let is_render_target = features.contains(if format.is_depth() { vk::FormatFeatureFlags::DEPTH_STENCIL_ATTACHMENT } else { vk::FormatFeatureFlags::COLOR_ATTACHMENT });
	FormatSupport {
		is_sampled,
		is_filtered: is_linear,
		is_compare_filtered: format.is_depth() && is_linear,
		is_render_target,
		is_blended: !format.is_depth() && !format.is_integer() && features.contains(vk::FormatFeatureFlags::COLOR_ATTACHMENT_BLEND),
		sample_counts: if is_render_target && !format.is_integer() { SAMPLE_COUNT_LIST.into_iter().filter(|sample_count| supports_sample_count(instance, physical_device, vulkan_format, format.is_depth(), *sample_count)).collect() } else { Vec::new() },
	}
}

//==============================================================================
/// 이미지의 면 모두. (장벽은 깊이와 스텐실을 늘 함께 옮긴다)
//==============================================================================
pub(crate) fn read_aspects(format: TextureFormat) -> vk::ImageAspectFlags {
	match (format.is_depth(), format.has_stencil()) {
		(true, true) => vk::ImageAspectFlags::DEPTH | vk::ImageAspectFlags::STENCIL,
		(true, false) => vk::ImageAspectFlags::DEPTH,
		(false, _) => vk::ImageAspectFlags::COLOR,
	}
}

//==============================================================================
/// 표본 수의 비트.
//==============================================================================
pub(crate) const fn read_sample_flags(sample_count: u32) -> vk::SampleCountFlags {
	vk::SampleCountFlags::from_raw(if sample_count == 0 { 1 } else { sample_count })
}

//==============================================================================
/// 정점 속성의 형식.
///
/// # 인자
/// - `format`: 형식.
/// - `is_integer_read`: 16 비트 정수를 정수로 받는 셰이더인지. (아니면 실수로 읽는 형식을 건다)
//==============================================================================
pub(crate) fn read_vertex_format(format: VertexFormat, is_integer_read: bool) -> vk::Format {
	match format {
		VertexFormat::Float1 => vk::Format::R32_SFLOAT,
		VertexFormat::Float2 => vk::Format::R32G32_SFLOAT,
		VertexFormat::Float3 => vk::Format::R32G32B32_SFLOAT,
		VertexFormat::Float4 => vk::Format::R32G32B32A32_SFLOAT,
		VertexFormat::Uscaled16x4 if !is_integer_read => vk::Format::R16G16B16A16_USCALED,
		VertexFormat::Uint16x4 | VertexFormat::Uscaled16x4 => vk::Format::R16G16B16A16_UINT,
		VertexFormat::Unorm8x4 => vk::Format::R8G8B8A8_UNORM,
	}
}

//==============================================================================
/// 견주기.
//==============================================================================
pub(crate) fn read_compare_function(compare: CompareFunction) -> vk::CompareOp {
	match compare {
		CompareFunction::Never => vk::CompareOp::NEVER,
		CompareFunction::Less => vk::CompareOp::LESS,
		CompareFunction::Equal => vk::CompareOp::EQUAL,
		CompareFunction::LessEqual => vk::CompareOp::LESS_OR_EQUAL,
		CompareFunction::Greater => vk::CompareOp::GREATER,
		CompareFunction::NotEqual => vk::CompareOp::NOT_EQUAL,
		CompareFunction::GreaterEqual => vk::CompareOp::GREATER_OR_EQUAL,
		CompareFunction::Always => vk::CompareOp::ALWAYS,
	}
}

//==============================================================================
/// 스텐실 연산. (GL 의 INCR 과 DECR 은 끝에서 멈춘다)
//==============================================================================
pub(crate) fn read_stencil_operation(operation: StencilOperation) -> vk::StencilOp {
	match operation {
		StencilOperation::Keep => vk::StencilOp::KEEP,
		StencilOperation::Zero => vk::StencilOp::ZERO,
		StencilOperation::Replace => vk::StencilOp::REPLACE,
		StencilOperation::Increment => vk::StencilOp::INCREMENT_AND_CLAMP,
		StencilOperation::Decrement => vk::StencilOp::DECREMENT_AND_CLAMP,
		StencilOperation::Invert => vk::StencilOp::INVERT,
		StencilOperation::IncrementWrap => vk::StencilOp::INCREMENT_AND_WRAP,
		StencilOperation::DecrementWrap => vk::StencilOp::DECREMENT_AND_WRAP,
	}
}

//==============================================================================
/// 섞기 인자. (알파의 칸에서 _COLOR 는 그 알파이고 SRC_ALPHA_SATURATE 는 1 이라 GL 과 같다)
///
/// # 인자
/// - `factor`: 인자.
/// - `is_alpha`: 알파의 칸인지.
/// - `is_target_opaque`: 판의 알파가 늘 1 인지. (세 채널 판을 네 채널로 지은 것, GL 은 없는 알파를 1 로 읽는다)
//==============================================================================
pub(crate) fn read_blend_factor(factor: BlendFactor, is_alpha: bool, is_target_opaque: bool) -> vk::BlendFactor {
	match factor {
		BlendFactor::Zero => vk::BlendFactor::ZERO,
		BlendFactor::One => vk::BlendFactor::ONE,
		BlendFactor::SourceColor => vk::BlendFactor::SRC_COLOR,
		BlendFactor::OneMinusSourceColor => vk::BlendFactor::ONE_MINUS_SRC_COLOR,
		BlendFactor::SourceAlpha => vk::BlendFactor::SRC_ALPHA,
		BlendFactor::OneMinusSourceAlpha => vk::BlendFactor::ONE_MINUS_SRC_ALPHA,
		BlendFactor::TargetColor if is_alpha && is_target_opaque => vk::BlendFactor::ONE,
		BlendFactor::TargetColor => vk::BlendFactor::DST_COLOR,
		BlendFactor::OneMinusTargetColor if is_alpha && is_target_opaque => vk::BlendFactor::ZERO,
		BlendFactor::OneMinusTargetColor => vk::BlendFactor::ONE_MINUS_DST_COLOR,
		BlendFactor::TargetAlpha if is_target_opaque => vk::BlendFactor::ONE,
		BlendFactor::TargetAlpha => vk::BlendFactor::DST_ALPHA,
		BlendFactor::OneMinusTargetAlpha if is_target_opaque => vk::BlendFactor::ZERO,
		BlendFactor::OneMinusTargetAlpha => vk::BlendFactor::ONE_MINUS_DST_ALPHA,
		BlendFactor::ConstantColor => vk::BlendFactor::CONSTANT_COLOR,
		BlendFactor::OneMinusConstantColor => vk::BlendFactor::ONE_MINUS_CONSTANT_COLOR,
		BlendFactor::ConstantAlpha => vk::BlendFactor::CONSTANT_ALPHA,
		BlendFactor::OneMinusConstantAlpha => vk::BlendFactor::ONE_MINUS_CONSTANT_ALPHA,
		BlendFactor::SourceAlphaSaturate if is_target_opaque && !is_alpha => vk::BlendFactor::ZERO,
		BlendFactor::SourceAlphaSaturate => vk::BlendFactor::SRC_ALPHA_SATURATE,
	}
}

//==============================================================================
/// 섞기 식.
//==============================================================================
pub(crate) fn read_blend_operation(operation: BlendOperation) -> vk::BlendOp {
	match operation {
		BlendOperation::Add => vk::BlendOp::ADD,
		BlendOperation::Subtract => vk::BlendOp::SUBTRACT,
		BlendOperation::ReverseSubtract => vk::BlendOp::REVERSE_SUBTRACT,
		BlendOperation::Minimum => vk::BlendOp::MIN,
		BlendOperation::Maximum => vk::BlendOp::MAX,
	}
}

//==============================================================================
/// 도형.
//==============================================================================
pub(crate) fn read_topology(topology: Topology) -> vk::PrimitiveTopology {
	match topology {
		Topology::Triangles => vk::PrimitiveTopology::TRIANGLE_LIST,
		Topology::TriangleStrip => vk::PrimitiveTopology::TRIANGLE_STRIP,
		Topology::Lines => vk::PrimitiveTopology::LINE_LIST,
		Topology::Points => vk::PrimitiveTopology::POINT_LIST,
	}
}

//==============================================================================
/// 32 비트 실수의 깊이를 24 비트 정수로. (아래 24 비트에 놓는다, 깊이를 정수로 담는 GPU 에 올릴 때)
//==============================================================================
pub(crate) fn pack_integer_depth(bytes: &[u8]) -> Vec<u8> {
	bytes.chunks_exact(4).flat_map(|texel| ((f64::from(f32::from_le_bytes([texel[0], texel[1], texel[2], texel[3]]).clamp(0.0, 1.0)) * 16_777_215.0).round() as u32).to_le_bytes()).collect()
}

#[cfg(test)]
mod tests {
	use super::*;

	//==============================================================================
	/// 0 과 1 은 끝값이고, 가운데는 가까운 수다.
	//==============================================================================
	#[test]
	fn integer_depth_covers_the_whole_range() {
		let bytes: Vec<u8> = [0.0f32, 1.0, 0.5, 2.0].iter().flat_map(|value| value.to_le_bytes()).collect();
		let word_list: Vec<u32> = pack_integer_depth(&bytes).chunks_exact(4).map(|chunk| u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]])).collect();
		assert_eq!(word_list, [0, 0xFF_FFFF, 0x80_0000, 0xFF_FFFF]);
	}

	//==============================================================================
	/// 알파가 없는 판은 판의 알파를 1 로 읽는 인자로 바뀐다.
	//==============================================================================
	#[test]
	fn opaque_targets_read_one_as_alpha() {
		assert!(read_blend_factor(BlendFactor::TargetAlpha, false, true) == vk::BlendFactor::ONE);
		assert!(read_blend_factor(BlendFactor::OneMinusTargetColor, true, true) == vk::BlendFactor::ZERO);
		assert!(read_blend_factor(BlendFactor::OneMinusTargetColor, false, true) == vk::BlendFactor::ONE_MINUS_DST_COLOR);
		assert!(read_blend_factor(BlendFactor::SourceAlphaSaturate, false, true) == vk::BlendFactor::ZERO);
		assert!(read_blend_factor(BlendFactor::SourceAlphaSaturate, true, true) == vk::BlendFactor::SRC_ALPHA_SATURATE);
	}
}
