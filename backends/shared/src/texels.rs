//==============================================================================
//! 텍셀 바이트 옮기기. (올리는 꼴과 놓이는 꼴이 다를 때, 읽은 것을 청한 꼴로 줄 때)
//! - 바이트의 형식과 텍스처의 형식이 다르면 텍셀을 실수 넷으로 풀어 다시 담는다. 같은 꼴이면 그대로 옮긴다.
//! - 세 채널 형식은 네 채널로 짓고 알파를 1 로 읽는 백엔드, 24 비트 깊이를 32 비트 실수로 짓는 백엔드의 것이다. (Metal 과 DirectX 12 에는 세 채널 형식이 없다)
//==============================================================================
use std::borrow::Cow;
use vanilla::graphicsdevice::TextureFormat;
use vanilla::CompressedTextureFormat;

/// 반 정밀도 실수의 1.
const HALF_ONE: u16 = 0x3C00;

//==============================================================================
/// 셰이더가 읽을 때 알파를 1 로 바꿔 읽는 형식인지. (채널이 셋인데 알파가 있는 형식으로 지은 것)
///
/// # 인자
/// - `format`: 형식.
///
/// # 돌려줌
/// 그런 형식이면 true.
//==============================================================================
pub fn is_alpha_ignored(format: TextureFormat) -> bool {
	matches!(format, TextureFormat::Rgb8Unorm | TextureFormat::Rgb16Float | TextureFormat::Compressed(CompressedTextureFormat::Bc1Rgb, _))
}

//==============================================================================
/// 반 정밀도 실수로 줄이기. (가까운 쪽으로, 가운데면 짝수로)
//==============================================================================
fn to_half(value: f32) -> u16 {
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
fn from_half(value: u16) -> f32 {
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
/// 텍스처에 놓이는 텍셀의 형식. (세 채널은 네 채널, 24 비트 깊이는 32 비트 실수 하나)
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
///
/// # 예제
/// 세 채널에 알파 채우기
/// ```rust
/// use vanilla::graphicsdevice::TextureFormat;
/// use vanilla_backendshared::convert_upload;
///
/// let (bytes, row_byte_count) = convert_upload(TextureFormat::Rgb8Unorm, TextureFormat::Rgb8Unorm, &[1, 2, 3, 4, 5, 6], 2, 6, 1);
/// assert_eq!((&bytes[..], row_byte_count), (&[1, 2, 3, 255, 4, 5, 6, 255][..], 8));
/// ```
//==============================================================================
pub fn convert_upload<'a>(texture_format: TextureFormat, source_format: TextureFormat, bytes: &'a [u8], width: u32, row_byte_count: usize, row_count: usize) -> (Cow<'a, [u8]>, usize) {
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
///
/// # 인자
/// - `bytes`: 바이트.
/// - `width`: 가로. (텍셀)
/// - `row_byte_count`: 행 하나의 바이트.
/// - `row_count`: 행 수.
///
/// # 돌려줌
/// 텍셀마다 한 바이트.
//==============================================================================
pub fn split_stencil(bytes: &[u8], width: u32, row_byte_count: usize, row_count: usize) -> Vec<u8> {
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
pub fn convert_read(target_format: TextureFormat, source: &[u8], format: TextureFormat, bytes: &mut [u8]) {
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
