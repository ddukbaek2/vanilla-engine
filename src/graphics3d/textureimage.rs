//==============================================================================
//! 이미지 해독기가 풀지 못하는 텍스처 그림(TGA, PSD)을 PNG 로 바꾸기. (안쪽용, FbxLoader 와 Scene3D 가 부른다, 원본 src/graphics3d/textureimage.js 와 같은 화소)
//! - TGA: 색인, 트루컬러(15, 16, 24, 32 비트), 회색(8, 16 비트), 저마다 RLE 도. 32 비트의 알파가 모두 0 이면 알파를 쓰지 않는 파일로 보고 불투명으로 읽는다.
//! - PSD: 합쳐 둔 그림만 읽는다. RGB, 회색, 색인의 8, 16 비트, RLE 도. 투명한 자리에 흰색을 섞어 둔 파일(포토샵)이면 걷어 낸다. CMYK 와 PSB 는 읽지 않는다.
//! - TGA 에는 첫머리 표시가 없어, 머리의 칸이 모두 맞고 화소가 다 들어 있을 때만 TGA 로 본다.
//==============================================================================


//==============================================================================
// 포함 모듈 목록.
//==============================================================================
use std::borrow::Cow;
use std::rc::Rc;


//==============================================================================
// 전역 상수 목록.
//==============================================================================
/// 두 엔진이 모두 푸는 그림의 첫머리. (자리, 바이트)
const IMAGE_MAGIC_LIST: [(usize, &[u8]); 5] = [
	(0, &[0x89, 0x50, 0x4e, 0x47]), // PNG
	(0, &[0xff, 0xd8, 0xff]),       // JPEG
	(8, &[0x57, 0x45, 0x42, 0x50]), // WebP
	(0, &[0x47, 0x49, 0x46, 0x38]), // GIF
	(0, &[0x42, 0x4d]),             // BMP
];

const PSD_MAGIC: &[u8] = b"8BPS";
const TGA_HEADER_SIZE: usize = 18;
const PSD_HEADER_SIZE: usize = 26;
const MAXIMUM_SIZE: usize = 30000; // 한 변의 한도. (PSD 의 한도)
const RUN_LENGTH_MAXIMUM: usize = 128; // RLE 한 덩어리의 화소 수.
const MATTE_TOLERANCE: u32 = 2; // 흰색을 섞을 때의 반올림 차이.


//==============================================================================
/// 푼 그림. (곧은 알파 RGBA, 위 줄부터)
//==============================================================================
struct TextureImage {
	width: usize,
	height: usize,
	pixels: Vec<u8>,
}


//==============================================================================
// 전역 함수 목록.
//==============================================================================
//==============================================================================
/// 두 엔진이 모두 푸는 그림인지. (PNG, JPEG, WebP, GIF, BMP)
//==============================================================================
pub(crate) fn is_readable_image(bytes: &[u8]) -> bool {
	IMAGE_MAGIC_LIST.iter().any(|(offset, magic)| bytes.get(*offset..).is_some_and(|rest| rest.starts_with(magic)))
}

//==============================================================================
/// TGA 와 PSD 를 PNG 로. (그 밖의 바이트와 읽지 못하는 것은 받은 그대로)
//==============================================================================
pub(crate) fn convert_texture_image(bytes: &[u8]) -> Cow<'_, [u8]> {
	if is_readable_image(bytes) {
		return Cow::Borrowed(bytes);
	}
	let image = if bytes.starts_with(PSD_MAGIC) { decode_psd(bytes) } else { decode_tga(bytes) };
	match image.and_then(encode_png) {
		Some(png_bytes) => {
			Cow::Owned(png_bytes)
		}
		None => {
			Cow::Borrowed(bytes)
		}
	}
}

//==============================================================================
/// 나눠 든 바이트의 TGA 와 PSD 를 PNG 로. (바꿀 것이 없으면 복사하지 않는다)
//==============================================================================
pub(crate) fn convert_shared_texture_image(bytes: &Rc<Vec<u8>>) -> Rc<Vec<u8>> {
	match convert_texture_image(bytes) {
		Cow::Owned(png_bytes) => {
			Rc::new(png_bytes)
		}
		Cow::Borrowed(_) => {
			bytes.clone()
		}
	}
}

//==============================================================================
/// TGA 풀기. (TGA 가 아니거나 읽지 못하면 None)
//==============================================================================
fn decode_tga(bytes: &[u8]) -> Option<TextureImage> {
	if bytes.len() <= TGA_HEADER_SIZE {
		return None;
	}
	let read_size = |offset: usize| u16::from_le_bytes([bytes[offset], bytes[offset + 1]]) as usize;
	let identifier_size = bytes[0] as usize;
	let color_map_type = bytes[1];
	let image_type = bytes[2];
	let color_map_first = read_size(3);
	let color_map_length = read_size(5);
	let color_map_depth = bytes[7];
	let width = read_size(12);
	let height = read_size(14);
	let depth = bytes[16];
	let descriptor = bytes[17];
	let kind = image_type & 7; // 1 색인, 2 트루컬러, 3 회색.
	let is_run_length = (image_type & 8) != 0;
	let is_color_depth = |value: u8| matches!(value, 15 | 16 | 24 | 32);
	let is_known_kind = (kind == 1 && color_map_type == 1 && depth == 8 && is_color_depth(color_map_depth)) || (kind == 2 && is_color_depth(depth)) || (kind == 3 && (depth == 8 || depth == 16));
	if color_map_type > 1 || image_type > 11 || !is_known_kind || width == 0 || height == 0 || width > MAXIMUM_SIZE || height > MAXIMUM_SIZE {
		return None;
	}
	let color_map_start = TGA_HEADER_SIZE + identifier_size;
	let color_map_entry_size = if color_map_type == 1 { (color_map_depth as usize).div_ceil(8) } else { 0 };
	let pixel_start = color_map_start + color_map_length * color_map_entry_size;
	let pixel_size = (depth as usize).div_ceil(8);
	let pixel_count = width * height;
	let source = read_tga_pixels(bytes, pixel_start, pixel_count, pixel_size, is_run_length)?;
	let mut pixels = vec![0; pixel_count * 4];
	let is_bottom_first = (descriptor & 0x20) == 0;
	let is_right_first = (descriptor & 0x10) != 0;
	for y in 0..height {
		for x in 0..width {
			let source_offset = (y * width + x) * pixel_size;
			let offset = ((if is_bottom_first { height - 1 - y } else { y }) * width + (if is_right_first { width - 1 - x } else { x })) * 4;
			let color = if kind == 1 {
				let index = (source[source_offset] as usize).checked_sub(color_map_first).filter(|index| *index < color_map_length)?;
				let entry_start = color_map_start + index * color_map_entry_size;
				read_tga_color(&bytes[entry_start..entry_start + color_map_entry_size])
			}
			else if kind == 2 {
				read_tga_color(&source[source_offset..source_offset + pixel_size])
			}
			else {
				let value = source[source_offset];
				[value, value, value, if pixel_size == 2 { source[source_offset + 1] } else { 255 }]
			};
			pixels[offset..offset + 4].copy_from_slice(&color);
		}
	}
	clear_unused_alpha(&mut pixels);
	Some(TextureImage { width, height, pixels })
}

//==============================================================================
/// TGA 의 화소 바이트. (RLE 를 푼다, 모자라면 None)
//==============================================================================
fn read_tga_pixels(bytes: &[u8], start: usize, pixel_count: usize, pixel_size: usize, is_run_length: bool) -> Option<Cow<'_, [u8]>> {
	let byte_count = pixel_count * pixel_size;
	let rest = bytes.get(start..)?;
	if !is_run_length {
		return rest.get(..byte_count).map(Cow::Borrowed);
	}
	// 가장 잘 눌려도 못 채울 크기면 메모리를 잡지 않는다.
	if rest.is_empty() || pixel_count as u64 * (1 + pixel_size) as u64 > rest.len() as u64 * RUN_LENGTH_MAXIMUM as u64 {
		return None;
	}
	let mut pixels = Vec::with_capacity(byte_count);
	let mut cursor = 0;
	while pixels.len() < byte_count {
		let head = *rest.get(cursor)?;
		cursor += 1;
		let count = (head & 0x7f) as usize + 1;
		let size = (count * pixel_size).min(byte_count - pixels.len());
		if (head & 0x80) != 0 {
			let pixel = rest.get(cursor..cursor + pixel_size)?;
			for _ in 0..size / pixel_size {
				pixels.extend_from_slice(pixel);
			}
			cursor += pixel_size;
		}
		else {
			pixels.extend_from_slice(rest.get(cursor..cursor + size)?);
			cursor += size;
		}
	}
	Some(Cow::Owned(pixels))
}

//==============================================================================
/// TGA 의 색 하나. (BGR 차례, 두 바이트면 5 비트씩)
//==============================================================================
fn read_tga_color(source: &[u8]) -> [u8; 4] {
	if source.len() == 2 {
		let value = u16::from_le_bytes([source[0], source[1]]) as u32;
		let expand = |shift: u32| (((value >> shift) & 31) * 255 / 31) as u8;
		return [expand(10), expand(5), expand(0), 255];
	}
	[source[2], source[1], source[0], source.get(3).copied().unwrap_or(255)]
}

//==============================================================================
/// 알파가 모두 0 이면 불투명으로. (알파를 쓰지 않는 32 비트 파일)
//==============================================================================
fn clear_unused_alpha(pixels: &mut [u8]) {
	if pixels.chunks_exact(4).all(|pixel| pixel[3] == 0) {
		for pixel in pixels.chunks_exact_mut(4) {
			pixel[3] = 255;
		}
	}
}

//==============================================================================
/// PSD 의 합쳐 둔 그림 풀기. (읽지 못하면 None)
//==============================================================================
fn decode_psd(bytes: &[u8]) -> Option<TextureImage> {
	if bytes.len() < PSD_HEADER_SIZE + 14 {
		return None;
	}
	let version = read_psd_u16(bytes, 4)?;
	let channel_count = read_psd_u16(bytes, 12)?;
	let height = read_psd_u32(bytes, 14)?;
	let width = read_psd_u32(bytes, 18)?;
	let depth = read_psd_u16(bytes, 22)?;
	let mode = read_psd_u16(bytes, 24)?; // 1 회색, 2 색인, 3 RGB.
	let color_channel_count = if mode == 3 { 3 } else { 1 };
	if version != 1 || !(1..=3).contains(&mode) || (depth != 8 && (depth != 16 || mode == 2)) || channel_count < color_channel_count || width == 0 || height == 0 || width > MAXIMUM_SIZE || height > MAXIMUM_SIZE {
		return None;
	}
	// 색 자료, 그림 정보, 레이어를 지난다.
	let palette_start = PSD_HEADER_SIZE + 4;
	let mut cursor = PSD_HEADER_SIZE;
	let mut has_transparency = false;
	for section in 0..3 {
		let size = read_psd_u32(bytes, cursor)?;
		if (section == 0 && mode == 2 && size != 768) || cursor as u64 + 4 + size as u64 + 2 > bytes.len() as u64 {
			return None;
		}
		// 레이어의 수가 음수면 색 다음의 채널이 합친 그림의 투명도다.
		has_transparency = section == 2 && has_psd_transparency(&bytes[cursor + 4..cursor + 4 + size]).unwrap_or(false);
		cursor += 4 + size;
	}
	let compression = read_psd_u16(bytes, cursor)?;
	let sample_size = depth / 8;
	let read_count = channel_count.min(if mode == 2 { 1 } else { color_channel_count + 1 });
	let plane_list = read_psd_planes(bytes, cursor + 2, compression, width * sample_size, height, channel_count, read_count)?;
	let alpha_plane = plane_list.get(color_channel_count);
	let is_matted = has_transparency && alpha_plane.is_some_and(|alpha_plane| is_white_matted(&plane_list[..color_channel_count], alpha_plane, sample_size));
	let mut pixels = vec![0; width * height * 4];
	for (index, pixel) in pixels.chunks_exact_mut(4).enumerate() {
		let alpha = alpha_plane.map_or(255, |alpha_plane| alpha_plane[index * sample_size]);
		for component in 0..3 {
			let mut value = plane_list[if mode == 3 { component } else { 0 }][index * sample_size];
			if mode == 2 {
				value = bytes[palette_start + component * 256 + value as usize];
			}
			else if is_matted && alpha > 0 && alpha < 255 {
				// 합칠 때 섞인 흰색을 걷는다. (섞인 색 = 색 x 알파 + 흰색 x (1 - 알파))
				let alpha = alpha as i32;
				value = ((value as i32 - 255 + alpha) * 255 + (alpha >> 1)).div_euclid(alpha).max(0) as u8;
			}
			pixel[component] = value;
		}
		pixel[3] = alpha;
	}
	Some(TextureImage { width, height, pixels })
}

//==============================================================================
/// PSD 의 두 바이트 수. (큰 자리부터)
//==============================================================================
fn read_psd_u16(bytes: &[u8], offset: usize) -> Option<usize> {
	bytes.get(offset..offset + 2).map(|value| u16::from_be_bytes([value[0], value[1]]) as usize)
}

//==============================================================================
/// PSD 의 네 바이트 수. (큰 자리부터)
//==============================================================================
fn read_psd_u32(bytes: &[u8], offset: usize) -> Option<usize> {
	bytes.get(offset..offset + 4).map(|value| u32::from_be_bytes([value[0], value[1], value[2], value[3]]) as usize)
}

//==============================================================================
/// 색 다음의 채널이 합친 그림의 투명도인지. (레이어의 수가 음수면 그렇다, 16 비트 파일은 레이어를 뒤의 Lr16 칸에 적는다, 끊긴 자료면 None)
//==============================================================================
fn has_psd_transparency(layers: &[u8]) -> Option<bool> {
	let layer_size = read_psd_u32(layers, 0)?;
	if layer_size >= 2 {
		return Some((read_psd_u16(layers, 4)? & 0x8000) != 0);
	}
	let mask_start = 4 + layer_size;
	let mut blocks = layers.get(mask_start.checked_add(4)?.checked_add(read_psd_u32(layers, mask_start)?)?..)?; // 전체 마스크 뒤.
	while blocks.starts_with(b"8BIM") || blocks.starts_with(b"8B64") {
		if blocks.get(4..8)? == b"Lr16" {
			return Some((read_psd_u16(blocks, 12)? & 0x8000) != 0);
		}
		blocks = blocks.get(read_psd_u32(blocks, 8)?.checked_next_multiple_of(4)?.checked_add(12)?..)?;
	}
	Some(false)
}

//==============================================================================
/// 흰색을 섞어 합친 그림인지. (섞었으면 색은 255 - 알파보다 어두울 수 없다, 맥의 이미지 입출력은 섞지 않고 적는다)
//==============================================================================
fn is_white_matted(color_plane_list: &[Cow<'_, [u8]>], alpha_plane: &[u8], sample_size: usize) -> bool {
	color_plane_list.iter().all(|plane| plane.iter().zip(alpha_plane).step_by(sample_size).all(|(color, alpha)| *color as u32 + *alpha as u32 >= 255 - MATTE_TOLERANCE))
}

//==============================================================================
/// PSD 의 채널들. (앞의 read_count 개만, 읽지 못하면 None)
//==============================================================================
fn read_psd_planes(bytes: &[u8], start: usize, compression: usize, row_size: usize, height: usize, channel_count: usize, read_count: usize) -> Option<Vec<Cow<'_, [u8]>>> {
	let plane_size = row_size * height;
	if compression == 0 {
		let rest = bytes.get(start..)?;
		if plane_size as u64 * read_count as u64 > rest.len() as u64 {
			return None;
		}
		return Some(rest.chunks_exact(plane_size).take(read_count).map(Cow::Borrowed).collect());
	}
	let mut cursor = start + height * channel_count * 2;
	// 가장 잘 눌려도 못 채울 크기면 메모리를 잡지 않는다.
	if compression != 1 || cursor > bytes.len() || plane_size as u64 * read_count as u64 * 2 > (bytes.len() - cursor) as u64 * RUN_LENGTH_MAXIMUM as u64 {
		return None;
	}
	let mut plane_list = Vec::with_capacity(read_count);
	for channel in 0..read_count {
		let mut plane = Vec::with_capacity(plane_size);
		for y in 0..height {
			let end = cursor + read_psd_u16(bytes, start + (channel * height + y) * 2)?;
			read_packed_row(bytes.get(cursor..end)?, &mut plane, row_size)?;
			cursor = end;
		}
		plane_list.push(Cow::Owned(plane));
	}
	Some(plane_list)
}

//==============================================================================
/// PackBits 한 줄 풀기. (줄을 다 채우지 못하면 None)
//==============================================================================
fn read_packed_row(source: &[u8], plane: &mut Vec<u8>, row_size: usize) -> Option<()> {
	let row_end = plane.len() + row_size;
	let mut cursor = 0;
	while plane.len() < row_end {
		let head = *source.get(cursor)? as usize;
		cursor += 1;
		if head == 128 {
			continue;
		}
		let is_run = head > 128;
		let size = (if is_run { 257 - head } else { head + 1 }).min(row_end - plane.len());
		if is_run {
			plane.resize(plane.len() + size, *source.get(cursor)?);
			cursor += 1;
		}
		else {
			plane.extend_from_slice(source.get(cursor..cursor + size)?);
			cursor += size;
		}
	}
	Some(())
}

//==============================================================================
/// PNG 로 적기. (누르지 않는다, 바로 다시 풀 것이라 빠른 쪽으로)
//==============================================================================
fn encode_png(image: TextureImage) -> Option<Vec<u8>> {
	let is_opaque = image.pixels.chunks_exact(4).all(|pixel| pixel[3] == 255);
	let mut png_bytes = Vec::new();
	let mut encoder = png::Encoder::new(&mut png_bytes, image.width as u32, image.height as u32);
	encoder.set_color(if is_opaque { png::ColorType::Rgb } else { png::ColorType::Rgba });
	encoder.set_depth(png::BitDepth::Eight);
	encoder.set_compression(png::Compression::NoCompression);
	let mut writer = encoder.write_header().ok()?;
	if is_opaque {
		let color_bytes: Vec<u8> = image.pixels.chunks_exact(4).flat_map(|pixel| [pixel[0], pixel[1], pixel[2]]).collect();
		writer.write_image_data(&color_bytes).ok()?;
	}
	else {
		writer.write_image_data(&image.pixels).ok()?;
	}
	writer.finish().ok()?;
	Some(png_bytes)
}


//==============================================================================
// 시험. (원본 짝 tests/graphics3d/textureimage.test.mjs, 같은 바이트의 파일과 같은 화소)
//==============================================================================
#[cfg(test)]
mod tests {
	use super::*;

	const ROW_LIST: [u8; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];

	//==============================================================================
	/// TGA 하나의 값.
	//==============================================================================
	#[derive(Clone, Copy)]
	struct TgaOptions<'a> {
		kind: u8,
		width: u8,
		height: u8,
		depth: u8,
		descriptor: u8,
		identifier: &'a [u8],
		color_map: &'a [u8],
		color_map_first: u8,
		color_map_depth: u8,
		body: &'a [u8],
	}

	const TRUE_COLOR: TgaOptions = TgaOptions { kind: 2, width: 2, height: 2, depth: 24, descriptor: 0x20, identifier: &[], color_map: &[], color_map_first: 0, color_map_depth: 0, body: &ROW_LIST };

	fn create_tga(options: TgaOptions) -> Vec<u8> {
		let color_map_length = if options.color_map_depth > 0 { options.color_map.len() / (options.color_map_depth as usize).div_ceil(8) } else { 0 };
		let mut bytes = vec![options.identifier.len() as u8, !options.color_map.is_empty() as u8, options.kind, options.color_map_first, 0, color_map_length as u8, 0, options.color_map_depth, 0, 0, 0, 0, options.width, 0, options.height, 0, options.depth, options.descriptor];
		bytes.extend_from_slice(options.identifier);
		bytes.extend_from_slice(options.color_map);
		bytes.extend_from_slice(options.body);
		bytes
	}

	//==============================================================================
	/// PSD 하나의 값.
	//==============================================================================
	#[derive(Clone, Copy)]
	struct PsdOptions<'a> {
		version: u16,
		channel_count: u16,
		width: u32,
		height: u32,
		depth: u16,
		mode: u16,
		color_data: &'a [u8],
		layer_count: i16,
		block_data: &'a [u8],
		compression: u16,
		body: &'a [u8],
	}

	const RGB: PsdOptions = PsdOptions { version: 1, channel_count: 3, width: 2, height: 1, depth: 8, mode: 3, color_data: &[], layer_count: 0, block_data: &[], compression: 0, body: &[1, 2, 3, 4, 5, 6] };

	fn create_psd(options: PsdOptions) -> Vec<u8> {
		let mut bytes = b"8BPS".to_vec();
		bytes.extend(options.version.to_be_bytes());
		bytes.extend([0; 6]);
		bytes.extend(options.channel_count.to_be_bytes());
		bytes.extend(options.height.to_be_bytes());
		bytes.extend(options.width.to_be_bytes());
		bytes.extend(options.depth.to_be_bytes());
		bytes.extend(options.mode.to_be_bytes());
		bytes.extend((options.color_data.len() as u32).to_be_bytes());
		bytes.extend_from_slice(options.color_data);
		bytes.extend([0, 0, 0, 3, 0, 0, 0]); // 그림 정보. (세 바이트)
		if options.block_data.is_empty() {
			bytes.extend([0, 0, 0, 8, 0, 0, 0, 4]);
			bytes.extend(options.layer_count.to_be_bytes());
			bytes.extend([0, 0]);
		}
		else {
			// 레이어 정보와 전체 마스크를 비우고 뒤의 칸에 적은 파일.
			bytes.extend((options.block_data.len() as u32 + 8).to_be_bytes());
			bytes.extend([0; 8]);
			bytes.extend_from_slice(options.block_data);
		}
		bytes.extend(options.compression.to_be_bytes());
		bytes.extend_from_slice(options.body);
		bytes
	}

	//==============================================================================
	/// PNG 를 화소의 글로. (불투명으로 적었으면 세 값, 아니면 네 값)
	//==============================================================================
	fn read_png(bytes: &[u8]) -> String {
		assert!(is_readable_image(bytes), "PNG 가 아니다");
		let mut reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().unwrap();
		let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
		let info = reader.next_frame(&mut pixels).unwrap();
		let pixel_list: Vec<String> = pixels.chunks_exact(info.color_type.samples()).map(|pixel| pixel.iter().map(u8::to_string).collect::<Vec<_>>().join(" ")).collect();
		format!("{}x{} {}", info.width, info.height, pixel_list.join(", "))
	}

	//==============================================================================
	/// TGA 의 종류마다.
	//==============================================================================
	#[test]
	fn tga_kinds() {
		for (name, options, expected) in [
			("24 비트, 위부터", TRUE_COLOR, "2x2 3 2 1, 6 5 4, 9 8 7, 12 11 10"),
			("24 비트, 아래부터", TgaOptions { descriptor: 0, identifier: &[9, 9], ..TRUE_COLOR }, "2x2 9 8 7, 12 11 10, 3 2 1, 6 5 4"),
			("24 비트, 오른쪽부터", TgaOptions { descriptor: 0x30, ..TRUE_COLOR }, "2x2 6 5 4, 3 2 1, 12 11 10, 9 8 7"),
			("32 비트", TgaOptions { height: 1, depth: 32, descriptor: 0x28, body: &[1, 2, 3, 0, 5, 6, 7, 128], ..TRUE_COLOR }, "2x1 3 2 1 0, 7 6 5 128"),
			("32 비트, 쓰지 않는 알파", TgaOptions { height: 1, depth: 32, body: &[1, 2, 3, 0, 5, 6, 7, 0], ..TRUE_COLOR }, "2x1 3 2 1, 7 6 5"),
			("16 비트", TgaOptions { height: 1, depth: 16, body: &[0x1f, 0x7c, 0x10, 0x02], ..TRUE_COLOR }, "2x1 255 0 255, 0 131 131"),
			("회색", TgaOptions { kind: 3, width: 3, height: 1, depth: 8, body: &[0, 100, 255], ..TRUE_COLOR }, "3x1 0 0 0, 100 100 100, 255 255 255"),
			("회색과 알파", TgaOptions { kind: 3, height: 1, depth: 16, body: &[10, 20, 30, 255], ..TRUE_COLOR }, "2x1 10 10 10 20, 30 30 30 255"),
			("색인", TgaOptions { kind: 1, width: 3, height: 1, depth: 8, color_map: &[1, 2, 3, 4, 5, 6], color_map_first: 1, color_map_depth: 24, body: &[2, 1, 2], ..TRUE_COLOR }, "3x1 6 5 4, 3 2 1, 6 5 4"),
			("RLE", TgaOptions { kind: 10, width: 3, body: &[0x83, 1, 2, 3, 0x01, 4, 5, 6, 7, 8, 9], ..TRUE_COLOR }, "3x2 3 2 1, 3 2 1, 3 2 1, 3 2 1, 6 5 4, 9 8 7"),
			("색인의 RLE", TgaOptions { kind: 9, width: 4, height: 1, depth: 8, color_map: &[1, 2, 3, 4, 5, 6], color_map_depth: 24, body: &[0x82, 1, 0x00, 0], ..TRUE_COLOR }, "4x1 6 5 4, 6 5 4, 6 5 4, 3 2 1"),
		] {
			assert_eq!(read_png(&convert_texture_image(&create_tga(options))), expected, "TGA {}", name);
		}
	}

	//==============================================================================
	/// PSD 의 종류마다.
	//==============================================================================
	#[test]
	fn psd_kinds() {
		let palette: Vec<u8> = (0..768).map(|index| if index < 256 { index as u8 } else if index < 512 { (255 - (index - 256)) as u8 } else { 7 }).collect();
		for (name, options, expected) in [
			("RGB", RGB, "2x1 1 3 5, 2 4 6"),
			("알파 채널", PsdOptions { channel_count: 5, layer_count: 1, body: &[1, 2, 3, 4, 5, 6, 128, 255, 9, 9], ..RGB }, "2x1 1 3 5 128, 2 4 6 255"),
			("투명도", PsdOptions { channel_count: 4, width: 3, layer_count: -1, body: &[255, 10, 255, 127, 20, 255, 200, 30, 255, 128, 255, 0], ..RGB }, "3x1 255 0 145 128, 10 20 30 255, 255 255 255 0"),
			("섞지 않은 투명도", PsdOptions { channel_count: 4, layer_count: -1, body: &[10, 200, 20, 200, 30, 200, 128, 128], ..RGB }, "2x1 10 20 30 128, 200 200 200 128"),
			("16 비트의 투명도", PsdOptions { channel_count: 4, depth: 16, block_data: b"8BIMPatt\0\0\0\x01\0\0\0\x008BIMLr16\0\0\0\x02\xff\xff\0\0", body: &[255, 255, 10, 0, 127, 255, 20, 0, 200, 0, 30, 0, 128, 0, 255, 255], ..RGB }, "2x1 255 0 145 128, 10 20 30 255"),
			("16 비트의 알파 채널", PsdOptions { channel_count: 4, depth: 16, block_data: b"8BIMLr16\0\0\0\x02\0\x01\0\0", body: &[255, 255, 10, 0, 127, 255, 20, 0, 200, 0, 30, 0, 128, 0, 255, 255], ..RGB }, "2x1 255 127 200 128, 10 20 30 255"),
			("회색 16 비트", PsdOptions { channel_count: 1, depth: 16, mode: 1, body: &[10, 255, 20, 1], ..RGB }, "2x1 10 10 10, 20 20 20"),
			("색인", PsdOptions { channel_count: 1, mode: 2, color_data: &palette, body: &[0, 200], ..RGB }, "2x1 0 255 7, 200 55 7"),
			("RLE", PsdOptions { width: 4, height: 2, compression: 1, body: &[0, 2, 0, 5, 0, 3, 0, 2, 0, 2, 0, 2, 0xfd, 1, 3, 2, 3, 4, 5, 0x80, 0xfd, 6, 0xfd, 7, 0xfd, 8, 0xfd, 9], ..RGB }, "4x2 1 6 8, 1 6 8, 1 6 8, 1 6 8, 2 7 9, 3 7 9, 4 7 9, 5 7 9"),
		] {
			assert_eq!(read_png(&convert_texture_image(&create_psd(options))), expected, "PSD {}", name);
		}
	}

	//==============================================================================
	/// 읽지 못하는 것은 받은 그대로. (멈추거나 메모리를 크게 잡지 않는다)
	//==============================================================================
	#[test]
	fn unreadable_bytes_stay() {
		for (name, bytes) in [
			("빈 파일", Vec::new()),
			("글", b"hello, this is not an image file".to_vec()),
			("PNG", vec![0x89, 0x50, 0x4e, 0x47, 0, 0, 0]),
			("모자란 TGA", create_tga(TgaOptions { body: &ROW_LIST[1..], ..TRUE_COLOR })),
			("모르는 종류의 TGA", create_tga(TgaOptions { kind: 4, ..TRUE_COLOR })),
			("색인 밖의 TGA", create_tga(TgaOptions { kind: 1, width: 1, height: 1, depth: 8, color_map: &[1, 2, 3], color_map_depth: 24, body: &[1], ..TRUE_COLOR })),
			("끊긴 RLE 의 TGA", create_tga(TgaOptions { kind: 10, body: &[0x81, 1, 2, 3, 0x81, 1], ..TRUE_COLOR })),
			("크기만 큰 RLE 의 TGA", vec![0, 0, 10, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x30, 0x75, 0x30, 0x75, 24, 0, 0xff, 1, 2, 3]),
			("CMYK 의 PSD", create_psd(PsdOptions { channel_count: 4, width: 1, mode: 4, body: &[1, 2, 3, 4], ..RGB })),
			("PSB", create_psd(PsdOptions { version: 2, width: 1, body: &[1, 2, 3], ..RGB })),
			("모자란 PSD", create_psd(PsdOptions { body: &[1, 2, 3], ..RGB })),
			("크기만 큰 PSD", create_psd(PsdOptions { width: 30000, height: 30000, compression: 1, body: &vec![0; 180000], ..RGB })),
			("끊긴 RLE 의 PSD", create_psd(PsdOptions { width: 4, compression: 1, body: &[0, 1, 0, 2, 0, 2, 0xfd, 1, 0xfd, 1], ..RGB })),
		] {
			assert!(matches!(convert_texture_image(&bytes), Cow::Borrowed(_)), "{} 은(는) 그대로", name);
		}
	}
}
