//==============================================================================
//! 형식 옮기기. (엔진의 형식을 Metal 의 형식으로, 올리고 읽는 바이트의 꼴 바꾸기)
//! - Metal 에는 세 채널의 색 형식과 24 비트 깊이가 없다. 세 채널은 네 채널로 짓고 읽을 때 알파를 1 로 읽는 보기(view)를 걸고, 24 비트 깊이는 32 비트 실수로 짓는다.
//! - 바이트의 형식과 텍스처의 형식이 다르면 텍셀을 실수 넷으로 풀어 다시 담는다. 같은 꼴이면 그대로 옮긴다.
//==============================================================================
use objc2::runtime::ProtocolObject;
use objc2_metal::{MTLBlendFactor, MTLBlendOperation, MTLCompareFunction, MTLDevice, MTLGPUFamily, MTLPixelFormat, MTLPrimitiveType, MTLStencilOperation, MTLVertexFormat};
use std::borrow::Cow;
use vanilla::core::colorspace::ColorSpace;
use vanilla::core::compressedtexture::CompressedTextureFormat;
use vanilla::core::graphicsdevice::{BlendFactor, BlendOperation, FormatSupport, TextureFormat, Topology, VertexFormat};
use vanilla::graphics3d::stencilstate::{CompareFunction, StencilOperation};

/// 반 정밀도 실수의 1.
const HALF_ONE: u16 = 0x3C00;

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
/// 셰이더가 읽을 때 알파를 1 로 바꿔 읽는 형식인지. (채널이 셋인데 Metal 에서는 알파가 있는 형식으로 지은 것)
//==============================================================================
pub(crate) fn is_alpha_ignored(format: TextureFormat) -> bool {
	matches!(format, TextureFormat::Rgb8Unorm | TextureFormat::Rgb16Float | TextureFormat::Compressed(CompressedTextureFormat::Bc1Rgb, _))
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
/// 반 정밀도 실수로 줄이기. (가까운 쪽으로, 가운데면 짝수로)
//==============================================================================
pub(crate) fn to_half(value: f32) -> u16 {
	let bits = value.to_bits();
	let sign = ((bits >> 16) & 0x8000) as u16;
	let magnitude = bits & 0x7FFF_FFFF;
	if magnitude > 0x7F80_0000 {
		return sign | 0x7E00;
	}
	// 65520 부터는 무한대로 올라간다.
	if magnitude >= 0x477F_F000 {
		return sign | 0x7C00;
	}
	if magnitude < 0x3880_0000 {
		// 2^-24 의 배수로. (작은 수는 실수 더하기의 반올림이 짝수로 맞춘다)
		let rounded = f32::from_bits(magnitude) + 0.5;
		return sign | (rounded.to_bits() - 0.5f32.to_bits()) as u16;
	}
	let rebased = magnitude - 0x3800_0000;
	let rounded = rebased + 0x0FFF + ((rebased >> 13) & 1);
	sign | (rounded >> 13) as u16
}

//==============================================================================
/// 반 정밀도 실수를 실수로.
//==============================================================================
pub(crate) fn from_half(value: u16) -> f32 {
	let sign = u32::from(value & 0x8000) << 16;
	let exponent = u32::from(value >> 10) & 0x1F;
	let mantissa = u32::from(value & 0x03FF);
	match exponent {
		0 => {
			// 2^-24 의 배수.
			let magnitude = mantissa as f32 * f32::from_bits(0x3380_0000);
			f32::from_bits(magnitude.to_bits() | sign)
		}
		0x1F => f32::from_bits(sign | 0x7F80_0000 | mantissa << 13),
		_ => f32::from_bits(sign | (exponent + 112) << 23 | mantissa << 13),
	}
}

//==============================================================================
/// 텍셀 하나를 실수 넷으로. (0 ~ 1 형식은 0 ~ 1, 정수 형식은 그 값, 없는 채널은 0 과 알파 1)
//==============================================================================
fn decode_texel(format: TextureFormat, texel: &[u8]) -> [f32; 4] {
	let read_half = |index: usize| from_half(u16::from_le_bytes([texel[index * 2], texel[index * 2 + 1]]));
	let read_float = |index: usize| f32::from_le_bytes([texel[index * 4], texel[index * 4 + 1], texel[index * 4 + 2], texel[index * 4 + 3]]);
	let read_short = |index: usize| f32::from(u16::from_le_bytes([texel[index * 2], texel[index * 2 + 1]]));
	let read_unorm = |index: usize| f32::from(texel[index]) / 255.0;
	match format {
		TextureFormat::R8Unorm => [read_unorm(0), 0.0, 0.0, 1.0],
		TextureFormat::R8Uint => [f32::from(texel[0]), 0.0, 0.0, 1.0],
		TextureFormat::Rg16Uint => [read_short(0), read_short(1), 0.0, 1.0],
		TextureFormat::Rgba16Uint => [read_short(0), read_short(1), read_short(2), read_short(3)],
		TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb => [read_unorm(0), read_unorm(1), read_unorm(2), read_unorm(3)],
		TextureFormat::Rgb8Unorm => [read_unorm(0), read_unorm(1), read_unorm(2), 1.0],
		TextureFormat::Rgb10A2Unorm => {
			let word = u32::from_le_bytes([texel[0], texel[1], texel[2], texel[3]]);
			[(word & 0x3FF) as f32 / 1023.0, (word >> 10 & 0x3FF) as f32 / 1023.0, (word >> 20 & 0x3FF) as f32 / 1023.0, (word >> 30) as f32 / 3.0]
		}
		TextureFormat::Rgba16Float => [read_half(0), read_half(1), read_half(2), read_half(3)],
		TextureFormat::Rgb16Float => [read_half(0), read_half(1), read_half(2), 1.0],
		TextureFormat::Rgba32Float => [read_float(0), read_float(1), read_float(2), read_float(3)],
		TextureFormat::Rgb32Float => [read_float(0), read_float(1), read_float(2), 1.0],
		TextureFormat::Depth16 => [read_short(0) / 65535.0, 0.0, 0.0, 1.0],
		TextureFormat::Depth24 | TextureFormat::Depth24Stencil8 => {
			let word = u32::from_le_bytes([texel[0], texel[1], texel[2], texel[3]]);
			[((word >> 8) as f64 / 16_777_215.0) as f32, 0.0, 0.0, 1.0]
		}
		TextureFormat::Compressed(_, _) => [0.0, 0.0, 0.0, 1.0],
	}
}

//==============================================================================
/// 실수 넷을 텍셀 하나로. (0 ~ 1 형식은 잘라 가까운 수로, 정수 형식은 그 값)
//==============================================================================
fn encode_texel(format: TextureFormat, color: [f32; 4], texel: &mut Vec<u8>) {
	let to_unorm = |value: f32, maximum: f32| (value.clamp(0.0, 1.0) * maximum).round_ties_even() as u32;
	match format {
		TextureFormat::R8Unorm => texel.push(to_unorm(color[0], 255.0) as u8),
		TextureFormat::R8Uint => texel.push(color[0] as u8),
		TextureFormat::Rg16Uint => texel.extend(color[..2].iter().flat_map(|value| (*value as u16).to_le_bytes())),
		TextureFormat::Rgba16Uint => texel.extend(color.iter().flat_map(|value| (*value as u16).to_le_bytes())),
		TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb => texel.extend(color.iter().map(|value| to_unorm(*value, 255.0) as u8)),
		TextureFormat::Rgb8Unorm => texel.extend(color[..3].iter().map(|value| to_unorm(*value, 255.0) as u8)),
		TextureFormat::Rgb10A2Unorm => {
			let word = to_unorm(color[0], 1023.0) | to_unorm(color[1], 1023.0) << 10 | to_unorm(color[2], 1023.0) << 20 | to_unorm(color[3], 3.0) << 30;
			texel.extend(word.to_le_bytes());
		}
		TextureFormat::Rgba16Float => texel.extend(color.iter().flat_map(|value| to_half(*value).to_le_bytes())),
		TextureFormat::Rgb16Float => texel.extend(color[..3].iter().flat_map(|value| to_half(*value).to_le_bytes())),
		TextureFormat::Rgba32Float => texel.extend(color.iter().flat_map(|value| value.to_le_bytes())),
		TextureFormat::Rgb32Float => texel.extend(color[..3].iter().flat_map(|value| value.to_le_bytes())),
		TextureFormat::Depth16 => texel.extend((to_unorm(color[0], 65535.0) as u16).to_le_bytes()),
		TextureFormat::Depth24 | TextureFormat::Depth24Stencil8 => texel.extend(color[0].clamp(0.0, 1.0).to_le_bytes()),
		TextureFormat::Compressed(_, _) => {
		}
	}
}

//==============================================================================
/// Metal 의 텍스처에 놓이는 텍셀의 형식. (세 채널은 네 채널, 24 비트 깊이는 32 비트 실수 하나)
//==============================================================================
fn read_stored_format(format: TextureFormat) -> TextureFormat {
	match format {
		TextureFormat::Rgb8Unorm => TextureFormat::Rgba8Unorm,
		TextureFormat::Rgb16Float => TextureFormat::Rgba16Float,
		_ => format,
	}
}

//==============================================================================
/// 올릴 바이트를 텍스처에 놓이는 꼴로 바꾸기. (행 사이의 빈틈도 없앤다)
///
/// # 인자
/// - `texture_format`: 텍스처의 형식.
/// - `source_format`: 바이트의 형식.
/// - `bytes`: 바이트. (첫 행이 아래)
/// - `width`: 가로. (텍셀)
/// - `row_byte_count`: 행 하나의 바이트.
/// - `row_count`: 행 수. (압축 형식은 블록 줄)
///
/// # 돌려줌
/// 빈틈없는 바이트와 행 하나의 바이트. (깊이 24 비트는 32 비트 실수다, 스텐실은 split_stencil 이 뽑는다)
//==============================================================================
pub(crate) fn convert_upload<'a>(texture_format: TextureFormat, source_format: TextureFormat, bytes: &'a [u8], width: u32, row_byte_count: usize, row_count: usize) -> (Cow<'a, [u8]>, usize) {
	let packed_row_byte_count = source_format.compute_row_byte_count(width);
	let is_same_layout = |left: TextureFormat, right: TextureFormat| {
		let is_byte_color = |format: TextureFormat| matches!(format, TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb);
		left == right || is_byte_color(left) && is_byte_color(right)
	};
	let stored_format = read_stored_format(texture_format);
	let is_copied = matches!(source_format, TextureFormat::Compressed(_, _)) || is_same_layout(stored_format, source_format) && !matches!(stored_format, TextureFormat::Depth24 | TextureFormat::Depth24Stencil8);
	if is_copied {
		if row_byte_count == packed_row_byte_count {
			return (Cow::Borrowed(&bytes[..packed_row_byte_count * row_count]), packed_row_byte_count);
		}
		return (Cow::Owned(bytes.chunks(row_byte_count.max(1)).take(row_count).flat_map(|row| &row[..packed_row_byte_count]).copied().collect()), packed_row_byte_count);
	}
	let texel_byte_count = source_format.read_block_size().2 as usize;
	let mut converted_bytes = Vec::with_capacity(stored_format.compute_row_byte_count(width) * row_count);
	for row in bytes.chunks(row_byte_count.max(1)).take(row_count) {
		let row = &row[..packed_row_byte_count];
		match (source_format, stored_format) {
			// 잦은 둘은 채널만 채운다. (글꼴과 그림이 쓰는 세 채널)
			(TextureFormat::Rgb8Unorm, TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb) => {
				converted_bytes.extend(row.chunks_exact(3).flat_map(|texel| [texel[0], texel[1], texel[2], u8::MAX]));
			}
			(TextureFormat::Rgb16Float, TextureFormat::Rgba16Float) => {
				let [low, high] = HALF_ONE.to_le_bytes();
				converted_bytes.extend(row.chunks_exact(6).flat_map(|texel| [texel[0], texel[1], texel[2], texel[3], texel[4], texel[5], low, high]));
			}
			_ => {
				for texel in row.chunks_exact(texel_byte_count) {
					encode_texel(stored_format, decode_texel(source_format, texel), &mut converted_bytes);
				}
			}
		}
	}
	let converted_row_byte_count = converted_bytes.len() / row_count.max(1);
	(Cow::Owned(converted_bytes), converted_row_byte_count)
}

//==============================================================================
/// 깊이와 스텐실을 한 낱말에 담은 바이트에서 스텐실만 뽑기. (아래 8 비트)
//==============================================================================
pub(crate) fn split_stencil(bytes: &[u8], width: u32, row_byte_count: usize, row_count: usize) -> Vec<u8> {
	bytes.chunks(row_byte_count.max(1)).take(row_count).flat_map(|row| row.chunks_exact(4).take(width as usize).map(|texel| texel[0])).collect()
}

//==============================================================================
/// 판에서 읽은 바이트를 청한 형식으로 바꾸기.
///
/// # 인자
/// - `target_format`: 판의 형식.
/// - `source`: 판에 놓인 꼴의 바이트. (행 사이에 빈틈이 없다)
/// - `format`: 청한 형식.
/// - `bytes`: 받을 자리.
//==============================================================================
pub(crate) fn convert_read(target_format: TextureFormat, source: &[u8], format: TextureFormat, bytes: &mut [u8]) {
	let stored_format = read_stored_format(target_format);
	let is_byte_color = |format: TextureFormat| matches!(format, TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb);
	if stored_format == target_format && (stored_format == format || is_byte_color(stored_format) && is_byte_color(format)) {
		bytes[..source.len()].copy_from_slice(source);
		return;
	}
	let texel_byte_count = stored_format.read_block_size().2 as usize;
	let read_byte_count = format.read_block_size().2 as usize;
	let mut texel_bytes = Vec::with_capacity(read_byte_count);
	for (texel, read_texel) in source.chunks_exact(texel_byte_count).zip(bytes.chunks_exact_mut(read_byte_count)) {
		let mut color = decode_texel(stored_format, texel);
		if is_alpha_ignored(target_format) {
			color[3] = 1.0;
		}
		texel_bytes.clear();
		encode_texel(format, color, &mut texel_bytes);
		read_texel.copy_from_slice(&texel_bytes);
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

#[cfg(test)]
mod tests {
	use super::*;

	//==============================================================================
	/// 반 정밀도 실수를 풀었다 다시 줄이면 같다. (숫자가 아닌 것은 빼고 모두)
	//==============================================================================
	#[test]
	fn half_floats_round_trip() {
		for bits in 0..=u16::MAX {
			let value = from_half(bits);
			if !value.is_nan() {
				assert_eq!(to_half(value), bits, "{:04x} {}", bits, value);
			}
		}
		assert!(from_half(to_half(f32::NAN)).is_nan());
	}

	//==============================================================================
	/// 가운데 값은 짝수로, 넘치는 값은 무한대로 간다.
	//==============================================================================
	#[test]
	fn half_floats_round_to_even() {
		assert_eq!(to_half(1.0), 0x3C00);
		assert_eq!(to_half(1.0 + 1.0 / 2048.0), 0x3C00);
		assert_eq!(to_half(1.0 + 3.0 / 2048.0), 0x3C02);
		assert_eq!(to_half(65504.0), 0x7BFF);
		assert_eq!(to_half(65519.9), 0x7BFF);
		assert_eq!(to_half(65520.0), 0x7C00);
		assert_eq!(to_half(-2.0f32.powi(-25)), 0x8000);
		assert_eq!(to_half(2.0f32.powi(-24) * 1.5), 0x0002);
	}

	//==============================================================================
	/// 세 채널은 알파 1 을 채워 올리고, 행 사이의 빈틈은 뺀다.
	//==============================================================================
	#[test]
	fn uploads_fill_missing_channels() {
		let (bytes, row_byte_count) = convert_upload(TextureFormat::Rgb8Unorm, TextureFormat::Rgb8Unorm, &[1, 2, 3, 4, 5, 6, 0, 0, 7, 8, 9, 10, 11, 12, 0, 0], 2, 8, 2);
		assert_eq!((&bytes[..], row_byte_count), (&[1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12, 255][..], 8));
		let float_bytes = [1.0f32, 0.5, 2.0].map(f32::to_le_bytes).concat();
		let (bytes, _) = convert_upload(TextureFormat::Rgb16Float, TextureFormat::Rgb32Float, &float_bytes, 1, 12, 1);
		assert_eq!(&bytes[..], [0x3C00u16, 0x3800, 0x4000, 0x3C00].map(u16::to_le_bytes).concat());
		let word_bytes = 0xFFFF_FF00u32.to_le_bytes();
		let (bytes, _) = convert_upload(TextureFormat::Depth24, TextureFormat::Depth24, &word_bytes, 1, 4, 1);
		assert_eq!(&bytes[..], 1.0f32.to_le_bytes());
	}
}
