//==============================================================================
//! 이미지 해독기가 풀지 못하는 텍스처 그림(TGA, PSD)을 PNG 로 바꾸기. (안쪽용, FbxLoader 와 Scene3D 가 부른다, 원본 src/graphics3d/textureimage.js 와 같은 화소)
//! - TGA: 색인, 트루컬러(15, 16, 24, 32 비트), 회색(8, 16 비트), 저마다 RLE 도. 32 비트의 알파가 모두 0 이면 알파를 쓰지 않는 파일로 보고 불투명으로 읽는다.
//! - PSD: 합쳐 둔 그림만 읽는다. RGB, 회색, 색인의 8, 16 비트, RLE 도. 투명한 자리에 흰색을 섞어 둔 파일(포토샵)이면 걷어 낸다. CMYK 와 PSB 는 읽지 않는다.
//! - TGA 에는 첫머리 표시가 없어, 머리의 칸이 모두 맞고 화소가 다 들어 있을 때만 TGA 로 본다.
//! - 푼 화소를 따로 쥐지 않고 한 줄씩 풀어 PNG 에 바로 적는다. 그래서 받은 바이트 말고는 PNG 한 벌만큼만 잡고, 깨진 파일은 잡기 전에 가려낸다.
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
const MAXIMUM_PIXEL_COUNT: u64 = 134217728; // 화소 수의 한도. (RGBA 512 MiB, 그림 해독기가 푸는 한도)
const RUN_LENGTH_MAXIMUM: usize = 128; // RLE 한 덩어리의 화소 수.
const MATTE_TOLERANCE: u32 = 2; // 흰색을 섞을 때의 반올림 차이.
const STORED_BLOCK_SIZE: usize = 65535; // 압축하지 않은 deflate 덩어리의 크기.
const BLOCK_HEAD_SIZE: usize = 5;
const ADLER_MODULUS: u32 = 65521;
const ADLER_BLOCK_SIZE: usize = 5552; // 나머지를 미뤄도 32 비트를 넘지 않는 바이트 수.


//==============================================================================
/// 머리와 줄을 모두 살핀 그림. (곧은 알파, 위 줄부터)
//==============================================================================
struct TextureImage<'a> {
	width: usize,
	height: usize,
	is_opaque: bool,
	/// y 째 줄을 적는다. (불투명이면 화소마다 세 바이트, 아니면 네 바이트)
	write_row: Box<dyn FnMut(usize, &mut [u8]) + 'a>,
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
/// TGA 와 PSD 를 PNG 로. (그 밖의 바이트와 읽지 못하는 것은 받은 그대로, 화소가 한도보다 많거나 메모리를 잡지 못하면 까닭)
//==============================================================================
pub(crate) fn convert_texture_image(bytes: &[u8]) -> Result<Cow<'_, [u8]>, String> {
	if is_readable_image(bytes) {
		return Ok(Cow::Borrowed(bytes));
	}
	let image = if bytes.starts_with(PSD_MAGIC) { decode_psd(bytes)? } else { decode_tga(bytes)? };
	match image {
		Some(image) => {
			encode_png(image).map(Cow::Owned)
		}
		None => {
			Ok(Cow::Borrowed(bytes))
		}
	}
}

//==============================================================================
/// 모형에 든 TGA 와 PSD 를 PNG 로. (바꿀 것이 없으면 복사하지 않는다, 너무 큰 것도 받은 그대로라 모형은 그 텍스처만 빼고 읽는다)
//==============================================================================
pub(crate) fn convert_model_texture_image(bytes: &Rc<Vec<u8>>) -> Rc<Vec<u8>> {
	match convert_texture_image(bytes) {
		Ok(Cow::Owned(png_bytes)) => {
			Rc::new(png_bytes)
		}
		_ => {
			bytes.clone()
		}
	}
}

//==============================================================================
/// 화소 수가 한도 안인지. (넘으면 까닭)
//==============================================================================
fn check_pixel_count(width: usize, height: usize) -> Result<(), String> {
	if width as u64 * height as u64 > MAXIMUM_PIXEL_COUNT {
		return Err(format!("그림이 너무 크다. ({} x {}, 화소 {} 개까지 읽는다)", width, height, MAXIMUM_PIXEL_COUNT));
	}
	Ok(())
}

//==============================================================================
/// TGA 풀기. (TGA 가 아니거나 읽지 못하면 Ok(None), 너무 크면 까닭)
//==============================================================================
fn decode_tga(bytes: &[u8]) -> Result<Option<TextureImage<'_>>, String> {
	if bytes.len() <= TGA_HEADER_SIZE {
		return Ok(None);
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
		return Ok(None);
	}
	let color_map_start = TGA_HEADER_SIZE + identifier_size;
	let color_map_entry_size = if color_map_type == 1 { (color_map_depth as usize).div_ceil(8) } else { 0 };
	let pixel_start = color_map_start + color_map_length * color_map_entry_size;
	let pixel_size = (depth as usize).div_ceil(8);
	let Some(mut row_reader) = TgaRowReader::create(bytes, pixel_start, width, height, pixel_size, is_run_length) else {
		return Ok(None);
	};
	check_pixel_count(width, height)?;
	let read_map_color = move |value: u8| {
		let index = (value as usize).checked_sub(color_map_first).filter(|index| *index < color_map_length)?;
		let entry_start = color_map_start + index * color_map_entry_size;
		Some(read_tga_color(&bytes[entry_start..entry_start + color_map_entry_size]))
	};
	// 알파가 모두 255 이거나 모두 0(알파를 쓰지 않는 32 비트 파일)이면 불투명이다. 색인은 색 표 안인지도 본다.
	let has_alpha = if kind == 3 { pixel_size == 2 } else { (if kind == 1 { color_map_entry_size } else { pixel_size }) == 4 };
	let mut is_full = true;
	let mut is_clear = true;
	for y in 0..height {
		if kind != 1 && (!has_alpha || !(is_full || is_clear)) {
			break;
		}
		for pixel in row_reader.read_row(y).chunks_exact(pixel_size) {
			let alpha = if kind == 1 {
				let Some(color) = read_map_color(pixel[0]) else {
					return Ok(None);
				};
				color[3]
			}
			else {
				pixel[pixel_size - 1]
			};
			is_full &= alpha == 255;
			is_clear &= alpha == 0;
		}
	}
	let is_opaque = !has_alpha || is_full || is_clear;
	let is_bottom_first = (descriptor & 0x20) == 0;
	let is_right_first = (descriptor & 0x10) != 0;
	let write_row = move |y: usize, row: &mut [u8]| {
		let source = row_reader.read_row(if is_bottom_first { height - 1 - y } else { y });
		let size = row.len() / width;
		for (x, pixel) in source.chunks_exact(pixel_size).enumerate() {
			let color = if kind == 1 {
				read_map_color(pixel[0]).unwrap_or_default() // 위에서 모두 살폈다.
			}
			else if kind == 2 {
				read_tga_color(pixel)
			}
			else {
				[pixel[0], pixel[0], pixel[0], pixel[pixel_size - 1]]
			};
			let offset = (if is_right_first { width - 1 - x } else { x }) * size;
			row[offset..offset + size].copy_from_slice(&color[..size]);
		}
	};
	Ok(Some(TextureImage { width, height, is_opaque, write_row: Box::new(write_row) }))
}

//==============================================================================
/// TGA 의 한 줄이 시작하는 자리. (덩어리가 줄을 넘을 수 있어, 앞 덩어리에서 남은 화소 수도 적는다)
//==============================================================================
#[derive(Clone, Copy)]
struct TgaRowStart {
	cursor: usize,
	rest: usize,
	is_run: bool,
}

//==============================================================================
/// TGA 의 화소 바이트를 파일 차례의 줄마다 주는 것. (RLE 를 푼다)
//==============================================================================
struct TgaRowReader<'a> {
	bytes: &'a [u8],
	start: usize,
	pixel_size: usize,
	row_size: usize,
	/// RLE 의 줄마다의 자리. (누르지 않았으면 비었다)
	row_start_list: Vec<TgaRowStart>,
	row: Vec<u8>,
}

impl<'a> TgaRowReader<'a> {
	//==============================================================================
	/// 생성. (화소가 모자라면 None, 풀지 않고 덩어리의 머리만 지난다)
	//==============================================================================
	fn create(bytes: &'a [u8], start: usize, width: usize, height: usize, pixel_size: usize, is_run_length: bool) -> Option<TgaRowReader<'a>> {
		let row_size = width * pixel_size;
		let mut row_reader = TgaRowReader { bytes, start, pixel_size, row_size, row_start_list: Vec::new(), row: Vec::new() };
		if !is_run_length {
			return (start as u64 + row_size as u64 * height as u64 <= bytes.len() as u64).then_some(row_reader);
		}
		let mut position = TgaRowStart { cursor: start, rest: 0, is_run: false };
		for _ in 0..height {
			row_reader.row_start_list.push(position);
			let mut x = 0;
			while x < width {
				if position.rest == 0 {
					position = read_tga_packet(position.cursor, *bytes.get(position.cursor)?);
				}
				let count = position.rest.min(width - x);
				x += count;
				position.rest -= count;
				// 이어지는 색은 남은 화소가 다음 줄에서 또 읽는다.
				position.cursor += if !position.is_run { count * pixel_size } else if position.rest == 0 { pixel_size } else { 0 };
				if position.cursor + (if position.is_run && position.rest > 0 { pixel_size } else { 0 }) > bytes.len() {
					return None;
				}
			}
		}
		row_reader.row = vec![0; row_size];
		Some(row_reader)
	}

	//==============================================================================
	/// 파일 차례 y 째 줄의 화소 바이트.
	//==============================================================================
	fn read_row(&mut self, y: usize) -> &[u8] {
		let Some(mut position) = self.row_start_list.get(y).copied() else {
			let row_start = self.start + y * self.row_size;
			return &self.bytes[row_start..row_start + self.row_size];
		};
		let mut offset = 0;
		while offset < self.row_size {
			if position.rest == 0 {
				position = read_tga_packet(position.cursor, self.bytes[position.cursor]);
			}
			let size = (position.rest * self.pixel_size).min(self.row_size - offset);
			let target = &mut self.row[offset..offset + size];
			if position.is_run {
				let pixel = &self.bytes[position.cursor..position.cursor + self.pixel_size];
				target.chunks_exact_mut(self.pixel_size).for_each(|target_pixel| target_pixel.copy_from_slice(pixel));
				position.cursor += self.pixel_size;
			}
			else {
				target.copy_from_slice(&self.bytes[position.cursor..position.cursor + size]);
				position.cursor += size;
			}
			position.rest = 0;
			offset += size;
		}
		&self.row
	}
}

//==============================================================================
/// TGA 의 RLE 덩어리의 머리.
//==============================================================================
fn read_tga_packet(cursor: usize, head: u8) -> TgaRowStart {
	TgaRowStart { cursor: cursor + 1, rest: (head & 0x7f) as usize + 1, is_run: (head & 0x80) != 0 }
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
/// PSD 의 합쳐 둔 그림 풀기. (읽지 못하면 Ok(None), 너무 크면 까닭)
//==============================================================================
fn decode_psd(bytes: &[u8]) -> Result<Option<TextureImage<'_>>, String> {
	let Some(psd) = read_psd(bytes) else {
		return Ok(None);
	};
	check_pixel_count(psd.width, psd.height)?;
	Ok(read_psd_image(bytes, psd))
}

//==============================================================================
/// 머리를 읽은 PSD.
//==============================================================================
struct Psd<'a> {
	width: usize,
	height: usize,
	mode: usize, // 1 회색, 2 색인, 3 RGB.
	sample_size: usize,
	color_channel_count: usize,
	has_alpha: bool,
	has_transparency: bool,
	is_run_length: bool,
	row_reader: PsdRowReader<'a>,
}

//==============================================================================
/// PSD 의 머리와 줄의 자리 읽기. (읽지 못하면 None)
//==============================================================================
fn read_psd(bytes: &[u8]) -> Option<Psd<'_>> {
	if bytes.len() < PSD_HEADER_SIZE + 14 {
		return None;
	}
	let version = read_psd_u16(bytes, 4)?;
	let channel_count = read_psd_u16(bytes, 12)?;
	let height = read_psd_u32(bytes, 14)?;
	let width = read_psd_u32(bytes, 18)?;
	let depth = read_psd_u16(bytes, 22)?;
	let mode = read_psd_u16(bytes, 24)?;
	let color_channel_count = if mode == 3 { 3 } else { 1 };
	if version != 1 || !(1..=3).contains(&mode) || (depth != 8 && (depth != 16 || mode == 2)) || channel_count < color_channel_count || width == 0 || height == 0 || width > MAXIMUM_SIZE || height > MAXIMUM_SIZE {
		return None;
	}
	// 색 자료, 그림 정보, 레이어를 지난다.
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
	let row_reader = PsdRowReader::create(bytes, cursor + 2, compression, width * sample_size, height, channel_count, read_count)?;
	Some(Psd { width, height, mode, sample_size, color_channel_count, has_alpha: read_count > color_channel_count, has_transparency, is_run_length: compression != 0, row_reader })
}

//==============================================================================
/// PSD 의 줄을 살펴 그림으로. (깨진 줄이 있으면 None)
//==============================================================================
fn read_psd_image<'a>(bytes: &'a [u8], psd: Psd<'a>) -> Option<TextureImage<'a>> {
	let Psd { width, height, mode, sample_size, color_channel_count, has_alpha, has_transparency, is_run_length, mut row_reader } = psd;
	// 줄이 모두 풀리는지, 알파가 모두 255 인지, 흰색을 섞어 합친 그림인지.
	let mut is_opaque = true;
	let mut is_matted = has_transparency && has_alpha;
	let mut alpha_row = vec![255; if has_alpha { width * sample_size } else { 0 }];
	for y in 0..height {
		if !has_alpha && !is_run_length {
			break;
		}
		if has_alpha {
			alpha_row.copy_from_slice(row_reader.read_row(color_channel_count, y)?);
			is_opaque = is_opaque && alpha_row.iter().step_by(sample_size).all(|alpha| *alpha == 255);
		}
		for channel in 0..color_channel_count {
			if !is_matted && !is_run_length {
				break;
			}
			let row = row_reader.read_row(channel, y)?;
			is_matted = is_matted && is_white_matted(row, &alpha_row, sample_size);
		}
	}
	let palette_start = PSD_HEADER_SIZE + 4;
	let write_row = move |y: usize, target: &mut [u8]| {
		// 위에서 모든 줄을 살펴 읽지 못하는 줄이 없다.
		let size = target.len() / width;
		if size == 4 {
			alpha_row.copy_from_slice(row_reader.read_row(color_channel_count, y).unwrap_or_default());
		}
		for channel in 0..color_channel_count {
			let row = row_reader.read_row(channel, y).unwrap_or_default();
			for ((index, pixel), value) in target.chunks_exact_mut(size).enumerate().zip(row.iter().copied().step_by(sample_size)) {
				if mode == 2 {
					pixel[..3].copy_from_slice(&[0, 256, 512].map(|offset| bytes[palette_start + offset + value as usize]));
					continue;
				}
				let mut value = value;
				let alpha = if size == 4 { alpha_row[index * sample_size] as i32 } else { 255 };
				if is_matted && alpha > 0 && alpha < 255 {
					// 합칠 때 섞인 흰색을 걷는다. (섞인 색 = 색 x 알파 + 흰색 x (1 - 알파))
					value = ((value as i32 - 255 + alpha) * 255 + (alpha >> 1)).div_euclid(alpha).max(0) as u8;
				}
				if mode == 3 {
					pixel[channel] = value;
				}
				else {
					pixel[..3].fill(value);
				}
			}
		}
		if size == 4 {
			for (pixel, alpha) in target.chunks_exact_mut(4).zip(alpha_row.iter().step_by(sample_size)) {
				pixel[3] = *alpha;
			}
		}
	};
	Some(TextureImage { width, height, is_opaque, write_row: Box::new(write_row) })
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
/// 흰색을 섞어 합친 줄인지. (섞었으면 색은 255 - 알파보다 어두울 수 없다, 맥의 이미지 입출력은 섞지 않고 적는다)
//==============================================================================
fn is_white_matted(color_row: &[u8], alpha_row: &[u8], sample_size: usize) -> bool {
	color_row.iter().zip(alpha_row).step_by(sample_size).all(|(color, alpha)| *color as u32 + *alpha as u32 >= 255 - MATTE_TOLERANCE)
}

//==============================================================================
/// PSD 의 한 채널 한 줄을 주는 것. (앞의 read_count 채널만)
//==============================================================================
struct PsdRowReader<'a> {
	bytes: &'a [u8],
	start: usize,
	row_size: usize,
	height: usize,
	/// RLE 의 줄마다의 첫 자리와 마지막 줄의 끝. (누르지 않았으면 비었다)
	cursor_list: Vec<usize>,
	row: Vec<u8>,
}

impl<'a> PsdRowReader<'a> {
	//==============================================================================
	/// 생성. (읽지 못하는 꼴이거나 모자라면 None)
	//==============================================================================
	fn create(bytes: &'a [u8], start: usize, compression: usize, row_size: usize, height: usize, channel_count: usize, read_count: usize) -> Option<PsdRowReader<'a>> {
		let mut row_reader = PsdRowReader { bytes, start, row_size, height, cursor_list: Vec::new(), row: Vec::new() };
		if compression == 0 {
			return (start as u64 + row_size as u64 * height as u64 * read_count as u64 <= bytes.len() as u64).then_some(row_reader);
		}
		let mut cursor = start + height * channel_count * 2;
		if compression != 1 || cursor > bytes.len() {
			return None;
		}
		// 가장 잘 눌려도 못 채울 길이의 줄이 있으면 깨진 파일이다.
		let minimum_size = row_size.div_ceil(RUN_LENGTH_MAXIMUM) * 2;
		row_reader.cursor_list.push(cursor);
		for index in 0..read_count * height {
			let size = read_psd_u16(bytes, start + index * 2)?;
			cursor += size;
			if size < minimum_size || cursor > bytes.len() {
				return None;
			}
			row_reader.cursor_list.push(cursor);
		}
		row_reader.row.reserve_exact(row_size);
		Some(row_reader)
	}

	//==============================================================================
	/// 한 채널의 y 째 줄. (줄이 깨졌으면 None)
	//==============================================================================
	fn read_row(&mut self, channel: usize, y: usize) -> Option<&[u8]> {
		let index = channel * self.height + y;
		if self.cursor_list.is_empty() {
			let row_start = self.start + index * self.row_size;
			return self.bytes.get(row_start..row_start + self.row_size);
		}
		self.row.clear();
		read_packed_row(&self.bytes[self.cursor_list[index]..self.cursor_list[index + 1]], &mut self.row, self.row_size)?;
		Some(&self.row)
	}
}

//==============================================================================
/// PackBits 한 줄 풀기. (줄을 다 채우지 못하면 None)
//==============================================================================
fn read_packed_row(source: &[u8], row: &mut Vec<u8>, row_size: usize) -> Option<()> {
	let mut cursor = 0;
	while row.len() < row_size {
		let head = *source.get(cursor)? as usize;
		cursor += 1;
		if head == 128 {
			continue;
		}
		let is_run = head > 128;
		let size = (if is_run { 257 - head } else { head + 1 }).min(row_size - row.len());
		if is_run {
			row.resize(row.len() + size, *source.get(cursor)?);
			cursor += 1;
		}
		else {
			row.extend_from_slice(source.get(cursor..cursor + size)?);
			cursor += size;
		}
	}
	Some(())
}

//==============================================================================
/// PNG 로 적기. (누르지 않는다, 바로 다시 풀 것이라 빠른 쪽으로)
//==============================================================================
fn encode_png(mut image: TextureImage) -> Result<Vec<u8>, String> {
	let row_size = image.width * if image.is_opaque { 3 } else { 4 };
	let data_size = (row_size + 1) * image.height;
	// 덩어리의 머리까지 넉넉한 크기를 한 번에 잡는다. (늘리며 두 벌을 쥐지 않고, 잡지 못하면 멈추지 않고 알린다)
	let mut png_bytes = Vec::new();
	png_bytes.try_reserve_exact(data_size + data_size / 1024 + 1024).map_err(|_| format!("그림을 풀 메모리를 잡지 못했다. ({} x {})", image.width, image.height))?;
	let mut encoder = png::Encoder::new(&mut png_bytes, image.width as u32, image.height as u32);
	encoder.set_color(if image.is_opaque { png::ColorType::Rgb } else { png::ColorType::Rgba });
	encoder.set_depth(png::BitDepth::Eight);
	let mut writer = encoder.write_header().map_err(|error| error.to_string())?;
	// 압축하지 않은 deflate 덩어리 하나를 IDAT 하나로. (크레이트의 줄마다 쓰기는 눌러 쓰는 길을 지나 몇 배 느리다)
	writer.write_chunk(png::chunk::IDAT, &[0x78, 0x01]).map_err(|error| error.to_string())?;
	let mut row = vec![0; row_size + 1]; // 첫 바이트는 거르지 않음.
	let mut block = vec![0; BLOCK_HEAD_SIZE];
	let mut rest_size = data_size;
	let mut adler = (1, 0);
	for y in 0..image.height {
		(image.write_row)(y, &mut row[1..]);
		adler = update_adler(adler, &row);
		let mut source = row.as_slice();
		while !source.is_empty() {
			let (head, tail) = source.split_at(source.len().min(STORED_BLOCK_SIZE + BLOCK_HEAD_SIZE - block.len()));
			block.extend_from_slice(head);
			source = tail;
			let size = block.len() - BLOCK_HEAD_SIZE;
			if size == STORED_BLOCK_SIZE || size == rest_size {
				rest_size -= size;
				block[0] = (rest_size == 0) as u8;
				block[1..3].copy_from_slice(&(size as u16).to_le_bytes());
				block[3..5].copy_from_slice(&(!(size as u16)).to_le_bytes());
				writer.write_chunk(png::chunk::IDAT, &block).map_err(|error| error.to_string())?;
				block.truncate(BLOCK_HEAD_SIZE);
			}
		}
	}
	writer.write_chunk(png::chunk::IDAT, &(adler.1 << 16 | adler.0).to_be_bytes()).map_err(|error| error.to_string())?;
	drop(writer); // IEND 를 적는다.
	Ok(png_bytes)
}

//==============================================================================
/// Adler-32 를 이어 셈한다. (낮은 쪽, 높은 쪽)
//==============================================================================
fn update_adler((mut low, mut high): (u32, u32), bytes: &[u8]) -> (u32, u32) {
	for part in bytes.chunks(ADLER_BLOCK_SIZE) {
		for value in part {
			low += *value as u32;
			high += low;
		}
		low %= ADLER_MODULUS;
		high %= ADLER_MODULUS;
	}
	(low, high)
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
			("줄을 넘는 덩어리", TgaOptions { kind: 11, width: 3, height: 3, depth: 8, descriptor: 0, body: &[0x83, 1, 0x03, 2, 3, 4, 5, 0x80, 6], ..TRUE_COLOR }, "3x3 4 4 4, 5 5 5, 6 6 6, 1 1 1, 2 2 2, 3 3 3, 1 1 1, 1 1 1, 1 1 1"),
			("색인의 RLE", TgaOptions { kind: 9, width: 4, height: 1, depth: 8, color_map: &[1, 2, 3, 4, 5, 6], color_map_depth: 24, body: &[0x82, 1, 0x00, 0], ..TRUE_COLOR }, "4x1 6 5 4, 6 5 4, 6 5 4, 3 2 1"),
		] {
			assert_eq!(read_png(&convert_texture_image(&create_tga(options)).unwrap()), expected, "TGA {}", name);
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
			assert_eq!(read_png(&convert_texture_image(&create_psd(options)).unwrap()), expected, "PSD {}", name);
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
			assert!(matches!(convert_texture_image(&bytes), Ok(Cow::Borrowed(_))), "{} 은(는) 그대로", name);
		}
	}

	//==============================================================================
	/// 화소가 한도(16384 x 8192)를 넘으면 까닭을 알린다. (크기만 크고 내용이 모자라면 깨진 파일이라 그대로)
	//==============================================================================
	#[test]
	fn too_large_images_are_reported() {
		let create_large_tga = |packet_count: usize| {
			let mut bytes = vec![0, 0, 11, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x40, 1, 0x20, 8, 0]; // 16384 x 8193, 한 덩어리가 128 화소.
			bytes.extend([0xff, 0].repeat(packet_count));
			bytes
		};
		let create_large_psd = |size: u16| {
			let mut body = size.to_be_bytes().repeat(8193);
			body.resize(8193 * (2 + 256), 0);
			create_psd(PsdOptions { channel_count: 1, width: 16384, height: 8193, mode: 1, compression: 1, body: &body, ..RGB })
		};
		for (name, bytes) in [("TGA", create_large_tga(128 * 8193)), ("PSD", create_large_psd(256))] {
			assert_eq!(convert_texture_image(&bytes).unwrap_err(), "그림이 너무 크다. (16384 x 8193, 화소 134217728 개까지 읽는다)", "너무 큰 {}", name);
			let shared_bytes = Rc::new(bytes);
			assert!(Rc::ptr_eq(&convert_model_texture_image(&shared_bytes), &shared_bytes), "모형에 든 너무 큰 {} 은(는) 그대로", name);
		}
		for (name, bytes) in [("TGA", create_large_tga(128 * 8193 - 1)), ("PSD", create_large_psd(255))] {
			assert!(matches!(convert_texture_image(&bytes), Ok(Cow::Borrowed(_))), "내용이 모자란 큰 {} 은(는) 그대로", name);
		}
	}

	//==============================================================================
	/// PNG 의 자리는 한 번만 잡는다. (모자라 늘리면 두 벌을 쥐고, 그때 잡지 못하면 프로세스가 멈춘다)
	//==============================================================================
	#[test]
	fn png_is_allocated_once() {
		for (width, height) in [(1, 1), (1, 30000), (30000, 3), (700, 900)] {
			for is_opaque in [true, false] {
				let image = TextureImage { width, height, is_opaque, write_row: Box::new(|y, row| row.fill(y as u8)) };
				let png_bytes = encode_png(image).unwrap();
				let data_size = (width * if is_opaque { 3 } else { 4 } + 1) * height;
				assert!(png_bytes.len() <= data_size + data_size / 1024 + 1024, "{} x {}: {} 바이트", width, height, png_bytes.len());
				assert_eq!(image::load_from_memory(&png_bytes).unwrap().into_rgba8().get_pixel(width as u32 - 1, height as u32 - 1)[0], (height - 1) as u8);
			}
		}
	}
}
