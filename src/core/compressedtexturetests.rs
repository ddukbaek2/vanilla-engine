//==============================================================================
//! 압축 텍스처(KTX2)의 시험. (원본 tests/core/compressedtexture.test.mjs 와 tests/graphics3d/compressedtexturechrome.test.mjs 와 같은 바이트, 같은 장면, 같은 기준)
//! - 파일은 원본 tests/core/compressedtexturefiles.mjs 와 같은 바이트로 짓는다. 블록은 크로노스 Data Format Specification 1.3 의 셈대로 손으로 짓는다. (단색과 두 색)
//! - 읽기: 크기, 단계, 색 공간, 방향, 알파 표시, zlib. 앞에서부터 자른 모든 길이와 머리의 바이트를 하나씩 바꾼 파일이 패닉 없이 까닭 있는 Err 다. 받지 않는 꼴은 까닭과 함께 거절한다.
//! - 올려 그리기(맥, 창 없는 GL 컨텍스트, 64 x 64 판): 받는 꼴마다 단색, 두 색 그림을 같은 픽셀의 보통 그림과 견주기, 밉맵 단계, 툰 렌더러의 바탕색과 BC5 노멀 맵, Material, 비동기 짓기, GPU 메모리.
//==============================================================================
use crate::core::compressedtexture::{CompressedTexture, CompressedTextureFormat};
use std::rc::Rc;

const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];
const LEVEL_COLOR_LIST: [[u8; 4]; 5] = [RED, GREEN, BLUE, WHITE, RED];

/// 꼴마다 VkFormat UNORM, VkFormat SRGB, 데이터 꼴의 색 모델, 블록 너비, 블록 높이, 블록 바이트.
const FORMAT_TABLE: [(CompressedTextureFormat, &str, [u32; 6]); 17] = [
	(CompressedTextureFormat::Bc1Rgb, "bc1Rgb", [131, 132, 128, 4, 4, 8]),
	(CompressedTextureFormat::Bc1Rgba, "bc1Rgba", [133, 134, 128, 4, 4, 8]),
	(CompressedTextureFormat::Bc3, "bc3", [137, 138, 130, 4, 4, 16]),
	(CompressedTextureFormat::Bc4, "bc4", [139, 0, 131, 4, 4, 8]),
	(CompressedTextureFormat::Bc5, "bc5", [141, 0, 132, 4, 4, 16]),
	(CompressedTextureFormat::Bc7, "bc7", [145, 146, 134, 4, 4, 16]),
	(CompressedTextureFormat::Etc2Rgb8, "etc2Rgb8", [147, 148, 161, 4, 4, 8]),
	(CompressedTextureFormat::Etc2Rgb8a1, "etc2Rgb8a1", [149, 150, 161, 4, 4, 8]),
	(CompressedTextureFormat::Etc2Rgba8, "etc2Rgba8", [151, 152, 161, 4, 4, 16]),
	(CompressedTextureFormat::Astc4x4, "astc4x4", [157, 158, 162, 4, 4, 16]),
	(CompressedTextureFormat::Astc5x4, "astc5x4", [159, 160, 162, 5, 4, 16]),
	(CompressedTextureFormat::Astc5x5, "astc5x5", [161, 162, 162, 5, 5, 16]),
	(CompressedTextureFormat::Astc6x5, "astc6x5", [163, 164, 162, 6, 5, 16]),
	(CompressedTextureFormat::Astc6x6, "astc6x6", [165, 166, 162, 6, 6, 16]),
	(CompressedTextureFormat::Astc8x5, "astc8x5", [167, 168, 162, 8, 5, 16]),
	(CompressedTextureFormat::Astc8x6, "astc8x6", [169, 170, 162, 8, 6, 16]),
	(CompressedTextureFormat::Astc8x8, "astc8x8", [171, 172, 162, 8, 8, 16]),
];

/// 누르지 않은 꼴. (굽는 도구가 내는 HDR 라이트맵, 같은 칸)
const UNCOMPRESSED_FORMAT_VALUES: [u32; 6] = [97, 0, 1, 1, 1, 8];

/// 파일의 고르는 값. (fields 로 머리의 32 비트 칸을 바꾼다, 틀린 파일을 지을 때)
#[derive(Default, Clone)]
pub(crate) struct FileOptions<'a> {
	is_color_data: bool,
	is_alpha_premultiplied: bool,
	is_zlib: bool,
	color_model: Option<u8>,
	key_values: &'a [(&'a str, &'a str)],
	fields: &'a [(usize, u32)],
}

//==============================================================================
/// 꼴의 표 값.
//==============================================================================
fn read_format_values(format: CompressedTextureFormat) -> [u32; 6] {
	FORMAT_TABLE.iter().find(|entry| entry.0 == format).map_or(UNCOMPRESSED_FORMAT_VALUES, |entry| entry.2)
}

//==============================================================================
/// 32 비트 수 쓰기.
//==============================================================================
fn write_u32(bytes: &mut [u8], offset: usize, value: u32) {
	bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

//==============================================================================
/// 누르지 않고 담은 zlib. (RFC 1950 머리, RFC 1951 의 담기 블록 하나, 아들러 32)
//==============================================================================
fn store_zlib(bytes: &[u8]) -> Vec<u8> {
	let (mut low, mut high) = (1u32, 0u32);
	for &byte in bytes {
		low = (low + byte as u32) % 65521;
		high = (high + low) % 65521;
	}
	let length = bytes.len() as u16;
	let mut stored = vec![0x78, 0x01, 0x01];
	stored.extend(length.to_le_bytes());
	stored.extend((!length).to_le_bytes());
	stored.extend(bytes);
	stored.extend((high << 16 | low).to_be_bytes());
	stored
}

//==============================================================================
/// KTX2 파일 하나. (단계는 작은 것부터 16 바이트에 맞춰 둔다)
//==============================================================================
pub(crate) fn build_ktx2(format: CompressedTextureFormat, width: u32, height: u32, level_bytes_list: &[Vec<u8>], options: &FileOptions) -> Vec<u8> {
	let format_values = read_format_values(format);
	let mut key_value_bytes: Vec<u8> = Vec::new();
	for (key, value) in options.key_values {
		let entry = format!("{}\0{}\0", key, value).into_bytes();
		key_value_bytes.extend((entry.len() as u32).to_le_bytes());
		key_value_bytes.extend(entry);
		while key_value_bytes.len() % 4 != 0 {
			key_value_bytes.push(0);
		}
	}
	let descriptor_offset = 80 + level_bytes_list.len() * 24;
	let key_value_offset = descriptor_offset + 44;
	let stored_list: Vec<Vec<u8>> = level_bytes_list.iter().map(|level_bytes| if options.is_zlib { store_zlib(level_bytes) } else { level_bytes.clone() }).collect();
	let mut level_offset_list = vec![0usize; level_bytes_list.len()];
	let mut end_offset = key_value_offset + key_value_bytes.len();
	for level in (0..level_bytes_list.len()).rev() {
		end_offset = end_offset.div_ceil(16) * 16;
		level_offset_list[level] = end_offset;
		end_offset += stored_list[level].len();
	}
	let mut bytes = vec![0u8; end_offset];
	bytes[..12].copy_from_slice(&[0xAB, 0x4B, 0x54, 0x58, 0x20, 0x32, 0x30, 0xBB, 0x0D, 0x0A, 0x1A, 0x0A]);
	let header_values = [
		if options.is_color_data { format_values[1] } else { format_values[0] }, 1, width, height, 0, 0, 1, level_bytes_list.len() as u32,
		if options.is_zlib { 3 } else { 0 }, descriptor_offset as u32, 44, if key_value_bytes.is_empty() { 0 } else { key_value_offset as u32 }, key_value_bytes.len() as u32,
	];
	for (index, value) in header_values.into_iter().enumerate() {
		write_u32(&mut bytes, 12 + index * 4, value);
	}
	for (level, level_bytes) in level_bytes_list.iter().enumerate() {
		write_u32(&mut bytes, 80 + level * 24, level_offset_list[level] as u32);
		write_u32(&mut bytes, 88 + level * 24, stored_list[level].len() as u32);
		write_u32(&mut bytes, 96 + level * 24, level_bytes.len() as u32);
		bytes[level_offset_list[level]..level_offset_list[level] + stored_list[level].len()].copy_from_slice(&stored_list[level]);
	}
	// 데이터 꼴 설명. (기본 블록 하나, 표본 하나)
	write_u32(&mut bytes, descriptor_offset, 44);
	write_u32(&mut bytes, descriptor_offset + 8, 2 | (40 << 16));
	bytes[descriptor_offset + 12..descriptor_offset + 21].copy_from_slice(&[
		options.color_model.unwrap_or(format_values[2] as u8), 1, if options.is_color_data { 2 } else { 1 }, u8::from(options.is_alpha_premultiplied),
		format_values[3] as u8 - 1, format_values[4] as u8 - 1, 0, 0, format_values[5] as u8,
	]);
	bytes[key_value_offset..key_value_offset + key_value_bytes.len()].copy_from_slice(&key_value_bytes);
	for &(offset, value) in options.fields {
		write_u32(&mut bytes, offset, value);
	}
	bytes
}

//==============================================================================
/// BC1 블록. (왼쪽 두 줄은 첫 색, 오른쪽 두 줄은 둘째 색, 첫 색의 565 값이 더 커야 네 색 꼴이다)
//==============================================================================
fn build_bc1_block(left_color: [u8; 4], right_color: [u8; 4]) -> Vec<u8> {
	let pack = |color: [u8; 4]| ((color[0] as u16 >> 3) << 11) | ((color[1] as u16 >> 2) << 5) | (color[2] as u16 >> 3);
	let (first, second) = (pack(left_color), pack(right_color));
	let is_solid = first == second;
	let mut block = Vec::new();
	block.extend(first.to_le_bytes());
	block.extend(if is_solid { [0, 0] } else { second.to_le_bytes() });
	block.extend(if is_solid { [0x00; 4] } else { [0x50; 4] });
	block
}

//==============================================================================
/// 단색 블록. (BC1 은 565, ETC2 는 4 비트 x 17 + 2 로 반올림된 값이 나온다)
//==============================================================================
pub(crate) fn build_solid_block(format: CompressedTextureFormat, color: [u8; 4]) -> Vec<u8> {
	match format {
		CompressedTextureFormat::Bc1Rgb | CompressedTextureFormat::Bc1Rgba => build_bc1_block(color, color),
		CompressedTextureFormat::Bc3 => [vec![color[3], 0, 0, 0, 0, 0, 0, 0], build_bc1_block(color, color)].concat(),
		CompressedTextureFormat::Bc4 => vec![color[0], 0, 0, 0, 0, 0, 0, 0],
		CompressedTextureFormat::Bc5 => vec![color[0], 0, 0, 0, 0, 0, 0, 0, color[1], 0, 0, 0, 0, 0, 0, 0],
		CompressedTextureFormat::Bc7 => {
			// 꼴 6: 꼴 비트 일곱, R G B A 의 두 끝점이 7 비트씩, 끝점마다 P 비트, 번호 63 비트. (번호가 모두 0 이라 첫 끝점의 색이고, P 비트는 네 채널이 같이 쓴다)
			let mut bits = 1u128 << 6;
			for (channel, value) in color.into_iter().enumerate() {
				bits |= ((value >> 1) as u128) << (7 + channel * 14);
			}
			bits |= ((color[0] & 1) as u128) << 63;
			bits.to_le_bytes().to_vec()
		}
		// 차이 꼴의 5 비트 색에 불투명 비트를 켠다. (저마다 꼴이 없다)
		CompressedTextureFormat::Etc2Rgb8a1 => vec![color[0] >> 3 << 3, color[1] >> 3 << 3, color[2] >> 3 << 3, 0x02, 0, 0, 0, 0],
		CompressedTextureFormat::Etc2Rgb8 => vec![(color[0] >> 4) * 17, (color[1] >> 4) * 17, (color[2] >> 4) * 17, 0, 0, 0, 0, 0],
		// EAC 알파: 바탕값, 배 1 과 표 13, 화소 번호는 모두 4 (더하는 값 0).
		CompressedTextureFormat::Etc2Rgba8 => [vec![color[3], 0x1D, 0x92, 0x49, 0x24, 0x92, 0x49, 0x24], build_solid_block(CompressedTextureFormat::Etc2Rgb8, color)].concat(),
		// ASTC 의 단색(void extent) 블록. (16 비트 UNORM 넷)
		_ => [vec![0xFC, 0xFD, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF], color.into_iter().flat_map(|value| [value, value]).collect()].concat(),
	}
}

//==============================================================================
/// 단계마다 단색인 단계 목록. (색 목록의 수만큼 반씩 줄인다)
//==============================================================================
pub(crate) fn build_solid_levels(format: CompressedTextureFormat, width: u32, height: u32, color_list: &[[u8; 4]]) -> Vec<Vec<u8>> {
	let format_values = read_format_values(format);
	color_list.iter().enumerate().map(|(level, &color)| {
		let block_count = (width >> level).max(1).div_ceil(format_values[3]) * (height >> level).max(1).div_ceil(format_values[4]);
		build_solid_block(format, color).repeat(block_count as usize)
	}).collect()
}

//==============================================================================
/// 읽기의 까닭. (읽혔으면 빈 글)
//==============================================================================
fn read_error(bytes: &[u8]) -> String {
	CompressedTexture::create_from_bytes(bytes).err().unwrap_or_default()
}

//==============================================================================
/// 크기, 단계, 색 공간, 방향, 알파 표시와 zlib.
//==============================================================================
#[test]
fn compressed_texture_reads_ktx2() {
	let format = CompressedTextureFormat::Bc1Rgb;
	let level_bytes_list = build_solid_levels(format, 16, 8, &LEVEL_COLOR_LIST);
	let bytes = build_ktx2(format, 16, 8, &level_bytes_list, &FileOptions { is_color_data: true, key_values: &[("KTXorientation", "rd"), ("KTXwriter", "test")], ..FileOptions::default() });
	assert!(CompressedTexture::is_compressed_texture_bytes(&bytes) && !CompressedTexture::is_compressed_texture_bytes(&bytes[..11]) && !CompressedTexture::is_compressed_texture_bytes(&[0; 20]));
	let texture = CompressedTexture::create_from_bytes(&bytes).unwrap();
	assert_eq!((texture.get_format(), texture.get_width(), texture.get_height(), texture.get_level_count(), texture.get_byte_count()), (format, 16, 8, 5, 104));
	assert!(texture.is_color_data() && !texture.is_bottom_up() && !texture.is_alpha_premultiplied());
	for (level, level_bytes) in level_bytes_list.iter().enumerate() {
		assert_eq!(texture.get_level_bytes(level), Some(level_bytes.as_slice()), "{} 단계", level);
	}
	assert_eq!(texture.get_level_bytes(5), None);

	// 꼴마다 블록 크기로 셈한 바이트. (17 x 11, BC 는 16 x 12)
	for (format, name, format_values) in FORMAT_TABLE {
		assert_eq!(format.get_name(), name);
		let (width, height) = if name.starts_with("bc") { (16, 12) } else { (17, 11) };
		let format_texture = CompressedTexture::create_from_bytes(&build_ktx2(format, width, height, &build_solid_levels(format, width, height, &[RED; 3]), &FileOptions::default())).unwrap();
		let expected_byte_count: u32 = (0..3).map(|level| (width >> level).div_ceil(format_values[3]) * (height >> level).div_ceil(format_values[4]) * format_values[5]).sum();
		assert_eq!((format_texture.get_format(), format_texture.get_byte_count(), format_texture.is_color_data()), (format, expected_byte_count as usize, false), "{}", name);
	}

	// 누르지 않은 반 정밀도 실수. (BC 의 4 배수 규칙이 없고, 블록이 화소 하나다)
	let half_bytes: Vec<u8> = (0..24u16).flat_map(|index| (0x3C00 + index).to_le_bytes()).collect();
	let float_texture = CompressedTexture::create_from_bytes(&build_ktx2(CompressedTextureFormat::Rgba16Float, 3, 2, std::slice::from_ref(&half_bytes), &FileOptions::default())).unwrap();
	assert!(float_texture.is_uncompressed() && !texture.is_uncompressed() && float_texture.get_width() == 3 && float_texture.get_byte_count() == 48 && !float_texture.is_color_data(), "반 정밀도 실수 꼴");
	assert_eq!((float_texture.get_format(), float_texture.get_level_bytes(0)), (CompressedTextureFormat::Rgba16Float, Some(half_bytes.as_slice())));

	// zlib.
	let mut zlib_bytes = build_ktx2(format, 16, 8, &level_bytes_list, &FileOptions { is_zlib: true, ..FileOptions::default() });
	let inflated = CompressedTexture::create_from_bytes(&zlib_bytes).unwrap();
	for (level, level_bytes) in level_bytes_list.iter().enumerate() {
		assert_eq!(inflated.get_level_bytes(level), Some(level_bytes.as_slice()), "zlib {} 단계", level);
	}
	*zlib_bytes.last_mut().unwrap() ^= 255;
	assert!(read_error(&zlib_bytes).contains("0 단계의 zlib 을 풀지 못했다"), "{}", read_error(&zlib_bytes));

	// 방향, 채널 바꾸기, 알파.
	let create = |format: CompressedTextureFormat, options: FileOptions| CompressedTexture::create_from_bytes(&build_ktx2(format, 4, 4, &build_solid_levels(format, 4, 4, &[RED]), &options)).unwrap();
	let read_image_error = |texture: &Rc<CompressedTexture>| texture.get_image().err().unwrap_or_default();
	let bottom_up = create(format, FileOptions { key_values: &[("KTXorientation", "ru")], ..FileOptions::default() });
	assert!(bottom_up.is_bottom_up() && read_image_error(&bottom_up).contains("아래 줄부터"));
	let straight = create(CompressedTextureFormat::Bc3, FileOptions::default());
	assert!(read_image_error(&straight).contains("곧은 알파"));
	straight.set_alpha_premultiplied(true);
	let image = straight.get_image().unwrap();
	assert!(image.is_compressed_image() && !image.has_pixels() && Rc::ptr_eq(&image, &straight.get_image().unwrap()) && image.get_width() == 4);
	let premultiplied = create(CompressedTextureFormat::Bc7, FileOptions { is_alpha_premultiplied: true, ..FileOptions::default() });
	assert!(premultiplied.is_alpha_premultiplied() && premultiplied.get_image().is_ok());
	assert!(texture.get_image().is_ok(), "알파가 없는 꼴은 표시와 상관없다");
	assert_eq!(create(CompressedTextureFormat::Bc4, FileOptions { key_values: &[("KTXswizzle", "r001")], ..FileOptions::default() }).get_format(), CompressedTextureFormat::Bc4);
}

//==============================================================================
/// 잘린 파일, 틀린 값, 받지 않는 꼴은 패닉 없이 까닭 있는 Err 다.
//==============================================================================
#[test]
fn compressed_texture_rejects_broken_ktx2() {
	let format = CompressedTextureFormat::Bc1Rgb;
	let level_bytes_list = build_solid_levels(format, 16, 8, &LEVEL_COLOR_LIST);
	let bytes = build_ktx2(format, 16, 8, &level_bytes_list, &FileOptions { is_color_data: true, key_values: &[("KTXorientation", "rd"), ("KTXwriter", "test")], ..FileOptions::default() });
	for byte_count in 0..bytes.len() {
		let error_message = read_error(&bytes[..byte_count]);
		assert!(error_message.starts_with("CompressedTexture: ") && (byte_count >= 12 || error_message.contains("KTX2 파일이 아니다")), "{} 바이트로 자른 파일: {}", byte_count, error_message);
	}
	for offset in 12..80 + 5 * 24 + 44 + 48 {
		for value in [0, 1, 127, 255] {
			let mut changed_bytes = bytes.clone();
			changed_bytes[offset] = value;
			let error_message = read_error(&changed_bytes);
			assert!(error_message.is_empty() || error_message.starts_with("CompressedTexture: "), "{} 번째를 {} 로 바꾼 파일: {}", offset, value, error_message);
		}
	}

	// 틀린 값과 받지 않는 꼴. (머리의 자리: 꼴 12, 너비 20, 높이 24, 깊이 28, 층 32, 면 36, 단계 40, 초압축 44)
	let read_changed_error = |options: FileOptions| read_error(&build_ktx2(format, 16, 8, &level_bytes_list, &options));
	assert!(read_error(b"not a texture at all").contains("KTX2 파일이 아니다"));
	let field_table: [(&[(usize, u32)], &str); 18] = [
		(&[(96, 72)], "0 단계의 크기가 틀렸다 (72 바이트, 맞는 값 64)"),
		(&[(88, 56)], "0 단계의 크기가 틀렸다"),
		(&[(80, 0x7FFFFFFF)], "0 단계가 잘렸다"),
		(&[(84, 0xFFFFFFFF)], "0 단계가 잘렸다"),
		(&[(20, 32)], "크기가 틀렸다"),
		(&[(20, 0)], "크기가 틀렸다 (0 x 8)"),
		(&[(20, 18)], "4 의 배수"),
		(&[(40, 0)], "단계 수가 틀렸다 (0, 많아야 5)"),
		(&[(40, 6)], "단계 수가 틀렸다 (6, 많아야 5)"),
		(&[(28, 1)], "3D, 배열, 큐브맵"),
		(&[(32, 2)], "3D, 배열, 큐브맵"),
		(&[(36, 6)], "3D, 배열, 큐브맵"),
		(&[(44, 1)], "Basis Universal"),
		(&[(44, 2)], "Zstandard"),
		(&[(44, 9)], "모르는 초압축이다 (9)"),
		(&[(12, 143)], "받지 않는 꼴이다 (VkFormat 143)"),
		(&[(12, 37)], "받지 않는 꼴이다 (VkFormat 37)"),
		(&[(12, 0)], "받지 않는 꼴이다 (VkFormat 0)"),
	];
	for (fields, message_part) in field_table {
		let error_message = read_changed_error(FileOptions { fields, ..FileOptions::default() });
		assert!(error_message.contains(message_part), "{:?}: {}", fields, error_message);
	}
	for color_model in [163, 166] {
		assert!(read_changed_error(FileOptions { fields: &[(12, 0)], color_model: Some(color_model), ..FileOptions::default() }).contains("Basis Universal"));
	}
	assert!(read_changed_error(FileOptions { key_values: &[("KTXorientation", "ld")], ..FileOptions::default() }).contains("받지 않는 방향이다 (KTXorientation ld)"));
	assert!(read_changed_error(FileOptions { key_values: &[("KTXswizzle", "rrr1")], ..FileOptions::default() }).contains("채널 바꾸기는 받지 않는다 (KTXswizzle rrr1"));
}

//==============================================================================
/// 올려 그리기. (맥의 창 없는 GL 컨텍스트)
//==============================================================================
#[cfg(target_os = "macos")]
mod upload {
	use super::*;
	use crate::base::color::Color;
	use crate::base::matrix4::Matrix4;
	use crate::base::rect::Rect;
	use crate::base::vector2::Vector2;
	use crate::core::colorspace::ColorSpace;
	use crate::core::glcontext::GlContext;
	use crate::core::graphic::Graphic;
	use crate::core::image::Image;
	use crate::core::node::nodetree::NodeTree;
	use crate::graphics3d::skinnedmodelrenderer::SkinnedModelRenderer;
	use crate::{create_sphere_geometry, GpuMemoryKind, ImageDescriptionOptions, Material, MeshBuilder, Pivot, ShadowImage, Sprite, ToonDrawOptions, ToonMesh, ToonPartOptions, ToonRenderer, ToonRendererOptions, ToonTextureOptions, Vector3};

	/// 판 한 변. (픽셀)
	const SIZE: i32 = 64;
	/// 바탕색. (원본 시험의 #406080)
	const BACKGROUND: [u8; 3] = [64, 96, 128];
	const CELL_COLOR_LIST: [[u8; 4]; 4] = [RED, GREEN, BLUE, WHITE];

	//==============================================================================
	/// 창 없는 컨텍스트에 Graphic 을 짓고 64 x 64 판을 묶는다.
	//==============================================================================
	fn create_test_graphic() -> Graphic {
		let gl = crate::core::glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트");
		let mut graphic = Graphic::new(Rc::try_unwrap(gl).ok().unwrap(), false, ColorSpace::Gamma).expect("Graphic");
		unsafe {
			let gl = graphic.get_gl();
			let texture = gl.create_texture().unwrap();
			gl.bind_texture(glow::TEXTURE_2D, Some(texture));
			gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, SIZE, SIZE, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
			let renderbuffer = gl.create_renderbuffer().unwrap();
			gl.bind_renderbuffer(glow::RENDERBUFFER, Some(renderbuffer));
			gl.renderbuffer_storage(glow::RENDERBUFFER, glow::DEPTH24_STENCIL8, SIZE, SIZE);
			let framebuffer = gl.create_framebuffer().unwrap();
			gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
			gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(texture), 0);
			gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::DEPTH_STENCIL_ATTACHMENT, glow::RENDERBUFFER, Some(renderbuffer));
			assert_eq!(gl.check_framebuffer_status(glow::FRAMEBUFFER), glow::FRAMEBUFFER_COMPLETE);
		}
		graphic.apply_settings(SIZE, SIZE);
		graphic
	}

	//==============================================================================
	/// 바탕을 칠한 새 프레임에 그리고 화소를 읽는다. (위 줄부터 RGBA)
	//==============================================================================
	fn draw_frame(graphic: &mut Graphic, draw_callback: impl FnOnce(&mut Graphic)) -> Vec<u8> {
		graphic.apply_settings(SIZE, SIZE);
		graphic.set_fill_color(Color::create_from_bytes(BACKGROUND[0], BACKGROUND[1], BACKGROUND[2], 255));
		graphic.draw_rect(Rect::create(0.0, 0.0, SIZE as f64, SIZE as f64));
		draw_callback(graphic);
		graphic.flush_batch();
		graphic.read_framebuffer_pixels().2
	}

	//==============================================================================
	/// 화소의 RGB.
	//==============================================================================
	fn read_pixel(pixels: &[u8], x: usize, y: usize) -> [u8; 3] {
		let index = (y * SIZE as usize + x) * 4;
		[pixels[index], pixels[index + 1], pixels[index + 2]]
	}

	//==============================================================================
	/// 두 화면의 가장 큰 값 차이.
	//==============================================================================
	fn read_maximum_difference(first: &[u8], second: &[u8]) -> u8 {
		first.iter().zip(second).map(|(first_value, second_value)| first_value.abs_diff(*second_value)).max().unwrap_or(0)
	}

	//==============================================================================
	/// 두 색이 허용 오차 안에서 같은지.
	//==============================================================================
	fn is_near(first: [u8; 3], second: [u8; 4], tolerance: u8) -> bool {
		first.iter().zip(second).all(|(first_value, second_value)| first_value.abs_diff(second_value) <= tolerance)
	}

	//==============================================================================
	/// 단색 블록을 GPU 가 풀었을 때의 색. (R, G, B, A)
	//==============================================================================
	fn read_solid_color(format: CompressedTextureFormat, color: [u8; 4]) -> [f64; 4] {
		let value = |channel: usize| color[channel] as f64;
		let expanded = [(color[0] >> 3) as f64 * 255.0 / 31.0, (color[1] >> 2) as f64 * 255.0 / 63.0, (color[2] >> 3) as f64 * 255.0 / 31.0];
		match format {
			CompressedTextureFormat::Bc1Rgb | CompressedTextureFormat::Bc1Rgba => [expanded[0], expanded[1], expanded[2], 255.0],
			CompressedTextureFormat::Bc3 => [expanded[0], expanded[1], expanded[2], value(3)],
			CompressedTextureFormat::Bc4 => [value(0), 0.0, 0.0, 255.0],
			CompressedTextureFormat::Bc5 => [value(0), value(1), 0.0, 255.0],
			CompressedTextureFormat::Etc2Rgb8a1 => {
				let expand = |channel: usize| ((color[channel] >> 3 << 3) | (color[channel] >> 5)) as f64 + 2.0;
				[expand(0), expand(1), expand(2), 255.0]
			}
			CompressedTextureFormat::Etc2Rgb8 | CompressedTextureFormat::Etc2Rgba8 => {
				let expand = |channel: usize| ((color[channel] >> 4) * 17) as f64 + 2.0;
				[expand(0), expand(1), expand(2), if format == CompressedTextureFormat::Etc2Rgba8 { value(3) } else { 255.0 }]
			}
			_ => [value(0), value(1), value(2), value(3)],
		}
	}

	//==============================================================================
	/// 색 칸 넷의 블록. (왼쪽 위, 오른쪽 위, 왼쪽 아래, 오른쪽 아래, 16 x 16 의 4 x 4 블록)
	//==============================================================================
	fn build_cells(format: CompressedTextureFormat, color_list: &[[u8; 4]; 4]) -> Vec<u8> {
		(0..16).flat_map(|index| build_solid_block(format, color_list[(if index / 4 >= 2 { 2 } else { 0 }) + (if index % 4 >= 2 { 1 } else { 0 })])).collect()
	}

	//==============================================================================
	/// 색 칸 넷의 픽셀. (16 x 16, RGBA)
	//==============================================================================
	fn build_cell_pixels(color_list: &[[u8; 4]; 4]) -> Vec<u8> {
		(0..256).flat_map(|index| color_list[(if index / 16 >= 8 { 2 } else { 0 }) + (if index % 16 >= 8 { 1 } else { 0 })]).collect()
	}

	//==============================================================================
	/// KTX2 를 지어 읽기.
	//==============================================================================
	fn create_texture(format: CompressedTextureFormat, width: u32, height: u32, level_bytes_list: &[Vec<u8>], options: FileOptions) -> Rc<CompressedTexture> {
		CompressedTexture::create_from_bytes(&build_ktx2(format, width, height, level_bytes_list, &options)).unwrap()
	}

	const PREMULTIPLIED: FileOptions = FileOptions { is_color_data: false, is_alpha_premultiplied: true, is_zlib: false, color_model: None, key_values: &[], fields: &[] };

	//==============================================================================
	/// 받는 꼴마다 단색, 보통 그림과 견주기, 밉맵 단계, GPU 메모리.
	//==============================================================================
	#[test]
	fn compressed_texture_draws_as_2d_image() {
		let mut graphic = create_test_graphic();
		let clear_pixels = draw_frame(&mut graphic, |_| {});
		let format_list: Vec<CompressedTextureFormat> = FORMAT_TABLE.iter().map(|entry| entry.0).collect();
		let (supported_list, unsupported_list): (Vec<_>, Vec<_>) = format_list.into_iter().partition(|&format| CompressedTexture::is_format_supported(graphic.get_gl(), format));
		println!("받는 꼴: {:?}\n받지 않아 올려 보지 못한 꼴: {:?}", supported_list, unsupported_list);
		assert!(supported_list.contains(&CompressedTextureFormat::Bc1Rgb) && supported_list.contains(&CompressedTextureFormat::Bc3));
		assert_eq!(CompressedTexture::select_format(graphic.get_gl(), &[unsupported_list.clone(), supported_list.clone()].concat()), Some(supported_list[0]));
		assert_eq!(CompressedTexture::select_format(graphic.get_gl(), &unsupported_list), None);

		// 꼴마다 단색. (알파가 온전한 꼴은 미리 곱한 반투명도)
		let draw_solid = |graphic: &mut Graphic, texture: &Rc<CompressedTexture>| {
			let image = texture.get_image().unwrap();
			draw_frame(graphic, |graphic| graphic.draw_image(&image, Vector2::create(24.0, 24.0), Vector2::create(16.0, 16.0)))
		};
		for &format in &supported_list {
			let is_full_alpha = !["bc1Rgb", "bc1Rgba", "bc4", "bc5", "etc2Rgb8", "etc2Rgb8a1"].contains(&format.get_name());
			for color in [[201, 101, 51, 255], [121, 61, 31, 127]].into_iter().take(if is_full_alpha { 2 } else { 1 }) {
				let has_color_format = read_format_values(format)[1] != 0;
				let texture = create_texture(format, 16, 16, &build_solid_levels(format, 16, 16, &[color]), FileOptions { is_color_data: has_color_format, ..PREMULTIPLIED });
				let pixels = draw_solid(&mut graphic, &texture);
				let solid_color = read_solid_color(format, color);
				for channel in 0..3 {
					let expected = solid_color[channel] + BACKGROUND[channel] as f64 * (1.0 - solid_color[3] / 255.0);
					assert!((read_pixel(&pixels, 32, 32)[channel] as f64 - expected).abs() <= 3.0, "{:?} 의 색 {:?} (채널 {} 맞는 값 {})", format, read_pixel(&pixels, 32, 32), channel, expected);
				}
				assert_eq!(read_pixel(&pixels, 20, 32), BACKGROUND);
			}
		}
		for &format in &unsupported_list {
			let texture = create_texture(format, 8, 8, &build_solid_levels(format, 8, 8, &[RED]), PREMULTIPLIED);
			let image = texture.get_image().unwrap();
			for _ in 0..2 {
				let pixels = draw_frame(&mut graphic, |graphic| graphic.draw_image(&image, Vector2::create(24.0, 24.0), Vector2::create(16.0, 16.0)));
				assert_eq!(read_maximum_difference(&pixels, &clear_pixels), 0, "{:?} 은 받지 않아 그리지 않는다", format);
			}
		}

		// 두 색 그림을 같은 픽셀의 보통 그림과 견주기.
		let block_format = CompressedTextureFormat::Bc1Rgb;
		let cell_image = create_texture(block_format, 16, 16, &[build_cells(block_format, &CELL_COLOR_LIST)], PREMULTIPLIED).get_image().unwrap();
		let plain_image = Image::create_from_pixels(16, 16, build_cell_pixels(&CELL_COLOR_LIST));
		let position = Vector2::create(8.0, 8.0);
		let batch_image = plain_image.clone();
		let scene_list: [(&str, Box<dyn Fn(&mut Graphic, &Rc<Image>)>); 7] = [
			("그대로", Box::new(move |graphic, image| graphic.draw_image(image, position, Vector2::create(16.0, 16.0)))),
			("늘려 그리기", Box::new(move |graphic, image| graphic.draw_image(image, position, Vector2::create(47.0, 45.0)))),
			("조각", Box::new(move |graphic, image| graphic.draw_image_with_image_rect(image, position, Vector2::create(16.0, 32.0), Rect::create(4.0, 0.0, 8.0, 16.0)))),
			("틴트와 전역 알파", Box::new(move |graphic, image| {
				graphic.set_global_alpha(0.5);
				graphic.set_image_tint_color(Some(Color::create(1.0, 0.5, 0.25, 1.0)));
				graphic.draw_image(image, position, Vector2::create(16.0, 16.0));
				graphic.set_image_tint_color(None);
				graphic.set_global_alpha(1.0);
			})),
			("나인 슬라이스", Box::new(move |graphic, image| graphic.draw_image_with_nine_slice(image, position, Vector2::create(48.0, 48.0), Rect::create(4.0, 4.0, 4.0, 4.0)))),
			("보통 그림과 섞은 묶음", Box::new(move |graphic, image| {
				graphic.draw_image(&batch_image, Vector2::create(0.0, 0.0), Vector2::create(16.0, 16.0));
				graphic.draw_image(image, Vector2::create(10.0, 10.0), Vector2::create(16.0, 16.0));
				graphic.draw_image(&batch_image, Vector2::create(20.0, 20.0), Vector2::create(16.0, 16.0));
			})),
			("스프라이트", Box::new(move |graphic, image| {
				let mut node_tree = NodeTree::new();
				let root_id = node_tree.get_root_id();
				let node_id = node_tree.create_child(root_id, "sprite");
				node_tree[node_id].set_pivot(Pivot::TOP_LEFT);
				node_tree[node_id].set_local_position_xy(8.0, 8.0);
				node_tree[node_id].set_content_size_xy(32.0, 32.0);
				node_tree[node_id].add_component(Sprite::new()).set_image(Some(image.clone()));
				node_tree.draw_node(node_id, graphic);
			})),
		];
		for (scene_name, draw_scene) in &scene_list {
			let plain_pixels = draw_frame(&mut graphic, |graphic| draw_scene(graphic, &plain_image));
			let compressed_pixels = draw_frame(&mut graphic, |graphic| draw_scene(graphic, &cell_image));
			let maximum_difference = read_maximum_difference(&plain_pixels, &compressed_pixels);
			assert!(maximum_difference <= 1 && read_maximum_difference(&compressed_pixels, &clear_pixels) > 0, "{}: 보통 그림과 같다 (가장 큰 차이 {})", scene_name, maximum_difference);
		}
		let mut shadow_image = ShadowImage::new();
		shadow_image.set_image(Some(cell_image.clone()), None);
		assert!(shadow_image.get_image().is_none(), "ShadowImage 는 받지 않는다");

		// 밉맵 단계. (단계마다 색이 다르다, 20 x 12 는 줄인 단계가 4 의 배수가 아니다)
		let draw_mipmap = |graphic: &mut Graphic, image: &Rc<Image>, width: f64, height: f64, is_mipmap_enabled: bool| {
			graphic.set_image_mipmap_enabled(is_mipmap_enabled);
			let pixels = draw_frame(graphic, |graphic| graphic.draw_image(image, Vector2::create(0.0, 0.0), Vector2::create(width, height)));
			graphic.set_image_mipmap_enabled(false);
			read_pixel(&pixels, 0, 0)
		};
		let mipmap_image = create_texture(block_format, 20, 12, &build_solid_levels(block_format, 20, 12, &LEVEL_COLOR_LIST), PREMULTIPLIED).get_image().unwrap();
		for (width, height, is_mipmap_enabled, expected) in [(20.0, 12.0, true, RED), (10.0, 6.0, true, GREEN), (5.0, 3.0, true, BLUE), (5.0, 3.0, false, RED)] {
			let color = draw_mipmap(&mut graphic, &mipmap_image, width, height, is_mipmap_enabled);
			assert!(is_near(color, expected, 1), "{} x {} 밉맵 {} 의 색 {:?}", width, height, is_mipmap_enabled, color);
		}
		let short_chain_image = create_texture(block_format, 16, 16, &build_solid_levels(block_format, 16, 16, &[RED, GREEN]), PREMULTIPLIED).get_image().unwrap();
		assert!(is_near(draw_mipmap(&mut graphic, &short_chain_image, 2.0, 2.0, true), GREEN, 1), "끝까지 들지 않은 밉맵은 마지막 단계의 색");
		let single_level_image = create_texture(block_format, 16, 16, &build_solid_levels(block_format, 16, 16, &[BLUE]), PREMULTIPLIED).get_image().unwrap();
		assert!(is_near(draw_mipmap(&mut graphic, &single_level_image, 4.0, 4.0, true), BLUE, 1), "한 단계뿐인 그림은 밉맵을 켜도 그려진다");

		// 두 색이 한 블록에 든 BC1.
		let two_color_image = create_texture(block_format, 4, 4, &[build_bc1_block(RED, BLUE)], PREMULTIPLIED).get_image().unwrap();
		let pixels = draw_frame(&mut graphic, |graphic| graphic.draw_image(&two_color_image, Vector2::create(0.0, 0.0), Vector2::create(4.0, 4.0)));
		assert!(is_near(read_pixel(&pixels, 1, 1), RED, 1) && is_near(read_pixel(&pixels, 2, 1), BLUE, 1), "한 블록의 두 색");

		// GPU 메모리 셈. (RGBA8 이면 1024 바이트인 그림)
		graphic.enable_gpu_memory_tracking();
		let read_texture_bytes = |graphic: &Graphic| graphic.read_gpu_memory_usage().kind_table[&GpuMemoryKind::Texture].bytes;
		let previous_texture_bytes = read_texture_bytes(&graphic);
		let tracked_texture = create_texture(block_format, 16, 16, &build_solid_levels(block_format, 16, 16, &LEVEL_COLOR_LIST), PREMULTIPLIED);
		draw_solid(&mut graphic, &tracked_texture);
		let tracked_byte_count = read_texture_bytes(&graphic) - previous_texture_bytes;
		assert_eq!((tracked_byte_count, tracked_texture.get_byte_count()), (128 + 32 + 8 + 8 + 8, 184), "GPU 메모리에 압축된 크기로 잡힌다");
		assert_eq!(unsafe { graphic.get_gl().get_error() }, glow::NO_ERROR, "GL 오류가 없다");
	}

	//==============================================================================
	/// 툰으로 구 하나를 그리고 화소를 읽는다.
	//==============================================================================
	fn draw_sphere(graphic: &mut Graphic, renderer: &mut ToonRenderer, mesh: &ToonMesh, options: ToonDrawOptions) -> Vec<u8> {
		graphic.apply_settings(SIZE, SIZE);
		let gl: &GlContext = graphic.get_gl();
		let mut pixels = vec![0u8; (SIZE * SIZE * 4) as usize];
		unsafe {
			gl.clear_color(0.25, 0.375, 0.5, 1.0);
			gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
			renderer.begin_frame_with_matrices(gl, &Matrix4::create_look_at(Vector3::create(0.0, 0.8, 3.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0)), &Matrix4::create_perspective(0.6, 1.0, 0.1, 50.0));
			renderer.draw_mesh(gl, mesh, &Matrix4::create_identity(), options);
			renderer.end_frame(gl);
			gl.read_pixels(0, 0, SIZE, SIZE, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
		}
		pixels
	}

	//==============================================================================
	/// 툰 렌더러의 바탕색과 노멀 맵, 비동기 짓기, Material.
	//==============================================================================
	#[test]
	fn compressed_texture_draws_in_3d() {
		let mut graphic = create_test_graphic();
		let block_format = CompressedTextureFormat::Bc1Rgb;
		let toon_color_list = [[132, 130, 132, 255], [255, 130, 0, 255], [0, 255, 132, 255], [132, 0, 255, 255]];
		let decoded_color_list = toon_color_list.map(|color| read_solid_color(block_format, color).map(|value| value.round() as u8));
		let toon_file = build_ktx2(block_format, 16, 16, &[build_cells(block_format, &toon_color_list)], &FileOptions::default());
		let toon_texture = CompressedTexture::create_from_bytes(&toon_file).unwrap();
		let data_options = ToonTextureOptions { is_color_data: false, ..ToonTextureOptions::default() };
		let plain_options = ToonTextureOptions { is_mipmapped: false, ..ToonTextureOptions::default() };
		for color_space in [ColorSpace::Gamma, ColorSpace::Linear] {
			let mut renderer = ToonRenderer::new_with_options(graphic.get_gl(), ToonRendererOptions { color_space }).expect("툰 렌더러");
			let mut builder = MeshBuilder::new();
			builder.add_part(&create_sphere_geometry(0.8, 32, 16, std::f64::consts::PI), &Matrix4::create_identity(), "#ffffff", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
			let mesh = renderer.create_mesh(graphic.get_gl(), &builder.read_arrays()).expect("모형");
			let compressed = renderer.create_compressed_texture(graphic.get_gl(), &toon_texture, ToonTextureOptions { anisotropy: 4, ..ToonTextureOptions::default() }).unwrap();
			let plain = renderer.create_texture(graphic.get_gl(), 16, 16, &build_cell_pixels(&decoded_color_list), plain_options).unwrap();
			let untextured_pixels = draw_sphere(&mut graphic, &mut renderer, &mesh, ToonDrawOptions::default());
			let compressed_pixels = draw_sphere(&mut graphic, &mut renderer, &mesh, ToonDrawOptions { base_color_texture: Some(compressed), ..ToonDrawOptions::default() });
			let plain_pixels = draw_sphere(&mut graphic, &mut renderer, &mesh, ToonDrawOptions { base_color_texture: Some(plain), ..ToonDrawOptions::default() });
			let maximum_difference = read_maximum_difference(&compressed_pixels, &plain_pixels);
			assert!(maximum_difference <= 3 && read_maximum_difference(&compressed_pixels, &untextured_pixels) > 60, "{:?} 의 바탕색 텍스처 (가장 큰 차이 {})", color_space, maximum_difference);

			// 비동기 짓기도 KTX2 바이트를 받는다. (풀 것이 없어 첫 프레임에 끝난다)
			let mut texture_future = renderer.create_texture_async(graphic.get_gl(), toon_file.clone(), ToonTextureOptions::default());
			let mut context = std::task::Context::from_waker(std::task::Waker::noop());
			let std::task::Poll::Ready(Ok(async_texture)) = std::future::Future::poll(std::pin::Pin::new(&mut texture_future), &mut context) else {
				panic!("create_texture_async 가 첫 프레임에 끝나지 않는다");
			};
			let async_pixels = draw_sphere(&mut graphic, &mut renderer, &mesh, ToonDrawOptions { base_color_texture: Some(async_texture), ..ToonDrawOptions::default() });
			assert_eq!(read_maximum_difference(&compressed_pixels, &async_pixels), 0, "{:?} 의 create_texture_async", color_space);

			// 기운 노멀 (0.4980, 0.0039, 0.8672). 두 채널 맵은 z 를 되살린다.
			let normal_file = create_texture(CompressedTextureFormat::Bc5, 4, 4, &[build_solid_block(CompressedTextureFormat::Bc5, [191, 128, 0, 255])], FileOptions::default());
			let normal_compressed = renderer.create_compressed_texture(graphic.get_gl(), &normal_file, data_options).unwrap();
			let normal_plain = renderer.create_texture(graphic.get_gl(), 1, 1, &[191, 128, 238, 255], ToonTextureOptions { is_color_data: false, ..plain_options }).unwrap();
			let plain_normal_pixels = draw_sphere(&mut graphic, &mut renderer, &mesh, ToonDrawOptions { normal_texture: Some(normal_plain), ..ToonDrawOptions::default() });
			let compressed_normal_pixels = draw_sphere(&mut graphic, &mut renderer, &mesh, ToonDrawOptions { normal_texture: Some(normal_compressed), ..ToonDrawOptions::default() });
			let normal_difference = read_maximum_difference(&plain_normal_pixels, &compressed_normal_pixels);
			assert!(normal_difference <= 3 && read_maximum_difference(&plain_normal_pixels, &untextured_pixels) > 20, "{:?} 의 BC5 노멀 맵 (가장 큰 차이 {})", color_space, normal_difference);
			let matcap = renderer.create_texture(graphic.get_gl(), 2, 2, &[60, 60, 70, 255, 255, 255, 255, 255, 20, 200, 60, 255, 160, 160, 180, 255], ToonTextureOptions { is_repeated: false, ..plain_options }).unwrap();
			let mut draw_matcap = |matcap_normal_texture| draw_sphere(&mut graphic, &mut renderer, &mesh, ToonDrawOptions { matcap_texture: Some(matcap), matcap_normal_texture, ..ToonDrawOptions::default() });
			let (plain_matcap_pixels, compressed_matcap_pixels, bare_matcap_pixels) = (draw_matcap(Some(normal_plain)), draw_matcap(Some(normal_compressed)), draw_matcap(None));
			let matcap_difference = read_maximum_difference(&plain_matcap_pixels, &compressed_matcap_pixels);
			assert!(matcap_difference <= 3 && read_maximum_difference(&plain_matcap_pixels, &bare_matcap_pixels) > 20, "{:?} 의 BC5 매트캡 노멀 맵 (가장 큰 차이 {})", color_space, matcap_difference);
			let color_result = renderer.create_compressed_texture(graphic.get_gl(), &normal_file, ToonTextureOptions::default());
			assert_eq!(color_result.err().is_some_and(|error_message| error_message.contains("색으로 읽을 수 없다")), color_space == ColorSpace::Linear, "BC5 를 색으로");

			// 3D 가 받지 않는 것.
			let premultiplied = create_texture(CompressedTextureFormat::Bc3, 4, 4, &build_solid_levels(CompressedTextureFormat::Bc3, 4, 4, &[RED]), PREMULTIPLIED);
			assert!(renderer.create_compressed_texture(graphic.get_gl(), &premultiplied, data_options).err().unwrap().contains("미리 곱한 알파라 3D"));
			for (format, name, _) in FORMAT_TABLE {
				if !CompressedTexture::is_format_supported(graphic.get_gl(), format) {
					let unsupported = create_texture(format, 8, 8, &build_solid_levels(format, 8, 8, &[RED]), FileOptions::default());
					let error_message = renderer.create_compressed_texture(graphic.get_gl(), &unsupported, data_options).err().unwrap();
					assert!(error_message.contains(&format!("받지 않는 꼴이다 ({}", name)), "{}", error_message);
				}
			}
		}

		// Material 의 이미지 서술. (바이트로 가린다, 노멀 칸의 채널 수를 셰이더에 알린다)
		let gl = graphic.get_gl();
		let shader_program = SkinnedModelRenderer::new(gl, None, None).expect("스킨 모델 렌더러").get_shader_program();
		let read_two_channel_uniform = |material: &Material| {
			shader_program.use_program(gl);
			material.apply_with_program(gl, &shader_program);
			let location = shader_program.get_uniform_location(gl, "isNormalMapTwoChannel").expect("유니폼");
			let mut value = [9i32];
			unsafe {
				gl.get_uniform_i32(shader_program.get_program(), &location, &mut value);
			}
			value[0]
		};
		let mut description = Material::create_default_description();
		let base_color_file = build_ktx2(block_format, 16, 16, &build_solid_levels(block_format, 16, 16, &LEVEL_COLOR_LIST), &FileOptions { is_color_data: true, ..FileOptions::default() });
		description.base_color_image = Some(Material::create_image_description(base_color_file, Some(String::from("image/ktx2")), Some(ImageDescriptionOptions { is_color_data: true, anisotropy: 4.0, ..ImageDescriptionOptions::default() })));
		let material = Material::create_from_description(gl, shader_program.clone(), &description).unwrap();
		assert_eq!((material.get_texture_byte_count(), read_two_channel_uniform(&material)), (184 + 7 * 4, 0), "Material 의 텍스처 바이트");
		description.normal_image = Some(Material::create_image_description(build_ktx2(CompressedTextureFormat::Bc5, 4, 4, &[build_solid_block(CompressedTextureFormat::Bc5, [191, 128, 0, 255])], &FileOptions::default()), None, None));
		let normal_material = Material::create_from_description(gl, shader_program.clone(), &description).unwrap();
		assert_eq!((read_two_channel_uniform(&normal_material), read_two_channel_uniform(&material)), (1, 0), "두 채널 노멀 맵을 셰이더에 알린다");
		description.normal_image = None;
		let mut read_flip_error = |orientation: &str| {
			let flipped_file = build_ktx2(block_format, 4, 4, &build_solid_levels(block_format, 4, 4, &[RED]), &FileOptions { key_values: &[("KTXorientation", orientation)], ..FileOptions::default() });
			description.base_color_image = Some(Material::create_image_description(flipped_file, None, Some(ImageDescriptionOptions { flip_y: true, ..ImageDescriptionOptions::default() })));
			Material::create_from_description(gl, shader_program.clone(), &description).err().unwrap_or_default()
		};
		assert!(read_flip_error("rd").contains("뒤집을 수 없다") && read_flip_error("ru").is_empty(), "flip_y 는 아래 줄부터 든 파일에만 켤 수 있다");
		assert_eq!(unsafe { gl.get_error() }, glow::NO_ERROR, "GL 오류가 없다");
	}
}
