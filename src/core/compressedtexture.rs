//==============================================================================
//! GPU 압축 텍스처. (원본 core/graphic/compressedtexture.js, 풀지 않고 GPU 에 그대로 올리는 그림, 크로노스 KTX2 파일을 읽는다)
//! - 유니티와 언리얼이 플랫폼마다 텍스처를 BC7, ASTC, ETC2 로 줄이는 자리다. GPU 메모리가 RGBA8 의 4 분의 1 에서 16 분의 1 이다.
//! - 받는 꼴: CompressedTextureFormat 의 것. UNORM 과 SRGB 둘 다. (BC4, BC5 는 UNORM) 밉맵 단계는 파일에 든 것을 모두 올린다.
//! - 초압축은 없음과 zlib 만 받는다. Basis Universal(ETC1S, UASTC)과 Zstandard 는 까닭을 담은 Err 다. (ktx transcode 로 GPU 꼴로 바꿔 둔다, tools/TOOLS.md)
//! - 1D, 3D, 배열, 큐브맵은 받지 않는다. BC 는 너비와 높이가 4 의 배수여야 한다. (WebGL 확장의 규칙이고 원본도 같다)
//! - 기기마다 받는 꼴이 다르다. 꼴마다 파일을 준비해 두고 select_format 으로 받는 첫 번째를 고른다. 하나도 받지 않으면 PNG 같은 보통 그림을 쓴다.
//! - 색 공간은 파일의 표시가 아니라 쓰는 쪽이 정한다. (블록 바이트는 UNORM 과 SRGB 가 같다) 3D 는 is_color_data 와 엔진의 색 공간을 따르고 2D 는 늘 값 그대로 읽는다.
//! - 알파: 2D 는 미리 곱한 알파, 3D 재질은 곧은 알파를 읽는다. 파일의 표시(데이터 꼴 설명의 premultiplied)가 쓰는 쪽과 어긋나면 Err 다.
//!   불투명한 그림이거나 만든 도구가 표시를 남기지 않았으면 set_alpha_premultiplied 로 바로잡는다. (알파가 없거나 1 비트인 꼴은 어느 쪽이든 같아 가르지 않는다)
//! - 쓰는 곳: 2D 는 get_image 의 그림을 Sprite, UIImageView 에, 3D 는 Renderer3D::create_compressed_texture 로. create_texture_async 와 Material 의 이미지 서술에 KTX2 바이트를 주어도 된다.
//! - 원본과 다른 것: 원본은 zlib 을 브라우저(DecompressionStream)가 풀어 createFromBytes 가 프로미스이고, 여기서는 flate2 로 그 자리에서 푼다.
//!   원본은 던지는 오류를 여기서는 같은 글의 Err 로 준다.
//! - 명세: KTX File Format Specification 2.0 (https://registry.khronos.org/KTX/specs/2.0/ktxspec.v2.html), Data Format Specification 1.3 (https://registry.khronos.org/DataFormat/specs/1.3/dataformat.1.3.html)
//==============================================================================
use crate::core::glcontext::GlContext;
use crate::core::colorspace::ColorSpace;
use crate::core::graphic::GlTexture;
use crate::core::graphicsdevice::{MipmapFilter, SamplerDescriptor, TextureData, TextureDescriptor, TextureFormat, WrapMode};
use crate::core::image::Image;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::io::Read;
use std::rc::{Rc, Weak};

//==============================================================================
// 전역 상수 목록.
//==============================================================================
/// KTX2 머리의 표식. (수는 모두 리틀 엔디언)
const KTX2_IDENTIFIER: [u8; 12] = [0xAB, 0x4B, 0x54, 0x58, 0x20, 0x32, 0x30, 0xBB, 0x0D, 0x0A, 0x1A, 0x0A];
/// 단계 표 앞까지의 바이트.
const KTX2_HEADER_BYTE_COUNT: usize = 80;
/// 단계 하나의 표. (자리, 길이, 푼 길이가 8 바이트씩)
const KTX2_LEVEL_INDEX_BYTE_COUNT: usize = 24;
const KTX2_SCHEME_NONE: u32 = 0;
const KTX2_SCHEME_BASIS_LZ: u32 = 1;
const KTX2_SCHEME_ZSTANDARD: u32 = 2;
const KTX2_SCHEME_ZLIB: u32 = 3;
/// 데이터 꼴 설명의 기본 블록의 머리. (표본 앞까지)
const DATA_FORMAT_BLOCK_BYTE_COUNT: usize = 24;
const DATA_FORMAT_MODEL_ETC1S: u8 = 163;
const DATA_FORMAT_MODEL_UASTC: u8 = 166;
const DATA_FORMAT_FLAG_ALPHA_PREMULTIPLIED: u8 = 1;

thread_local! {
	/// 두 채널(BC5)로 올린 텍스처. (노멀 맵으로 읽을 때 z 를 되살릴지 가린다)
	static TWO_CHANNEL_TEXTURE_SET: RefCell<HashSet<GlTexture>> = RefCell::new(HashSet::new());
}

//==============================================================================
/// GPU 압축 텍스처의 꼴. (원본 CompressedTextureFormat, 원본의 값은 get_name 의 글과 같다)
/// - BC 는 데스크탑과 콘솔, ASTC 와 ETC2 는 모바일 GPU 의 꼴이다. 화소마다 비트는 괄호 안의 수다. (RGBA8 은 32)
///
/// # 예제
/// 꼴마다 준비한 파일 가운데 기기가 받는 첫 번째 고르기
/// ```rust,no_run
/// use vanilla::{CompressedTexture, CompressedTextureFormat, GlContext};
///
/// fn select_file_name(gl: &GlContext) -> String {
/// 	let format_list = [CompressedTextureFormat::Bc7, CompressedTextureFormat::Astc4x4, CompressedTextureFormat::Bc3];
/// 	match CompressedTexture::select_format(gl, &format_list) {
/// 		Some(format) => format!("rock.{}.ktx2", format.get_name()),
/// 		None => String::from("rock.png"),
/// 	}
/// }
/// ```
//==============================================================================
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum CompressedTextureFormat {
	/// BC1(DXT1), 알파 없음. (4)
	Bc1Rgb,
	/// BC1(DXT1), 알파 1 비트. (4)
	Bc1Rgba,
	/// BC3(DXT5), 알파 있음. (8)
	Bc3,
	/// BC4(RGTC1), 빨강 한 채널. 마스크. (4)
	Bc4,
	/// BC5(RGTC2), 빨강과 초록 두 채널. 노멀 맵. (8)
	Bc5,
	/// BC7(BPTC), 알파 있음. (8)
	Bc7,
	/// ETC2, 알파 없음. (4)
	Etc2Rgb8,
	/// ETC2, 알파 1 비트. (4)
	Etc2Rgb8a1,
	/// ETC2 와 EAC, 알파 있음. (8)
	Etc2Rgba8,
	/// ASTC LDR 4x4. (8)
	Astc4x4,
	/// ASTC LDR 5x4. (6.4)
	Astc5x4,
	/// ASTC LDR 5x5. (5.12)
	Astc5x5,
	/// ASTC LDR 6x5. (4.27)
	Astc6x5,
	/// ASTC LDR 6x6. (3.56)
	Astc6x6,
	/// ASTC LDR 8x5. (3.2)
	Astc8x5,
	/// ASTC LDR 8x6. (2.67)
	Astc8x6,
	/// ASTC LDR 8x8. (2)
	Astc8x8,
	/// 누르지 않은 반 정밀도 실수 넷. (64, 굽는 도구가 내는 HDR 라이트맵을 같은 파일 꼴로 읽으려고 든다, 확장 없이 모든 기기가 받고 색으로 읽지 않는다)
	Rgba16Float,
}

/// 꼴의 갈래. (기기가 받는지 묻는 확장이 같은 것끼리)
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum FormatFamily {
	S3tc,
	Rgtc,
	Bptc,
	Etc,
	Astc,
	/// 확장이 필요 없는 꼴. (누르지 않은 실수)
	Uncompressed,
}

/// 알파가 드는 꼴.
#[derive(Clone, Copy, PartialEq, Eq)]
enum AlphaKind {
	/// 알파가 없다.
	None,
	/// 0 이나 1 이고 투명 화소의 색이 0 이다. (곧은 알파로 읽어도 미리 곱한 알파로 읽어도 같다)
	PunchThrough,
	/// 0 ~ 1.
	Full,
}

/// 꼴 하나의 값. (VkFormat 의 UNORM 과 SRGB, GL 내부 형식의 UNORM 과 sRGB, 없으면 0)
struct FormatInfo {
	format: CompressedTextureFormat,
	name: &'static str,
	family: FormatFamily,
	vulkan_format: u32,
	vulkan_color_format: u32,
	internal_format: u32,
	color_internal_format: u32,
	block_width: u32,
	block_height: u32,
	block_byte_count: u64,
	/// 읽히는 채널 수. (1 빨강, 2 빨강과 초록, 3, 4)
	channel_count: usize,
	alpha_kind: AlphaKind,
}

//==============================================================================
/// 꼴 하나의 값 짓기.
//==============================================================================
#[allow(clippy::too_many_arguments)]
const fn create_format_info(format: CompressedTextureFormat, name: &'static str, family: FormatFamily, vulkan_format: u32, vulkan_color_format: u32, internal_format: u32, color_internal_format: u32, block_width: u32, block_height: u32, block_byte_count: u64, channel_count: usize, alpha_kind: AlphaKind) -> FormatInfo {
	FormatInfo { format, name, family, vulkan_format, vulkan_color_format, internal_format, color_internal_format, block_width, block_height, block_byte_count, channel_count, alpha_kind }
}

/// 꼴의 표. (VkFormat 은 Vulkan 1.0 의 값, GL 내부 형식은 WebGL 확장과 GL 확장의 값, 차례는 CompressedTextureFormat 의 선언과 같다)
static FORMAT_INFO_TABLE: [FormatInfo; 18] = [
	create_format_info(CompressedTextureFormat::Bc1Rgb, "bc1Rgb", FormatFamily::S3tc, 131, 132, 0x83F0, 0x8C4C, 4, 4, 8, 3, AlphaKind::None),
	create_format_info(CompressedTextureFormat::Bc1Rgba, "bc1Rgba", FormatFamily::S3tc, 133, 134, 0x83F1, 0x8C4D, 4, 4, 8, 4, AlphaKind::PunchThrough),
	create_format_info(CompressedTextureFormat::Bc3, "bc3", FormatFamily::S3tc, 137, 138, 0x83F3, 0x8C4F, 4, 4, 16, 4, AlphaKind::Full),
	create_format_info(CompressedTextureFormat::Bc4, "bc4", FormatFamily::Rgtc, 139, 0, 0x8DBB, 0, 4, 4, 8, 1, AlphaKind::None),
	create_format_info(CompressedTextureFormat::Bc5, "bc5", FormatFamily::Rgtc, 141, 0, 0x8DBD, 0, 4, 4, 16, 2, AlphaKind::None),
	create_format_info(CompressedTextureFormat::Bc7, "bc7", FormatFamily::Bptc, 145, 146, 0x8E8C, 0x8E8D, 4, 4, 16, 4, AlphaKind::Full),
	create_format_info(CompressedTextureFormat::Etc2Rgb8, "etc2Rgb8", FormatFamily::Etc, 147, 148, 0x9274, 0x9275, 4, 4, 8, 3, AlphaKind::None),
	create_format_info(CompressedTextureFormat::Etc2Rgb8a1, "etc2Rgb8a1", FormatFamily::Etc, 149, 150, 0x9276, 0x9277, 4, 4, 8, 4, AlphaKind::PunchThrough),
	create_format_info(CompressedTextureFormat::Etc2Rgba8, "etc2Rgba8", FormatFamily::Etc, 151, 152, 0x9278, 0x9279, 4, 4, 16, 4, AlphaKind::Full),
	create_format_info(CompressedTextureFormat::Astc4x4, "astc4x4", FormatFamily::Astc, 157, 158, 0x93B0, 0x93D0, 4, 4, 16, 4, AlphaKind::Full),
	create_format_info(CompressedTextureFormat::Astc5x4, "astc5x4", FormatFamily::Astc, 159, 160, 0x93B1, 0x93D1, 5, 4, 16, 4, AlphaKind::Full),
	create_format_info(CompressedTextureFormat::Astc5x5, "astc5x5", FormatFamily::Astc, 161, 162, 0x93B2, 0x93D2, 5, 5, 16, 4, AlphaKind::Full),
	create_format_info(CompressedTextureFormat::Astc6x5, "astc6x5", FormatFamily::Astc, 163, 164, 0x93B3, 0x93D3, 6, 5, 16, 4, AlphaKind::Full),
	create_format_info(CompressedTextureFormat::Astc6x6, "astc6x6", FormatFamily::Astc, 165, 166, 0x93B4, 0x93D4, 6, 6, 16, 4, AlphaKind::Full),
	create_format_info(CompressedTextureFormat::Astc8x5, "astc8x5", FormatFamily::Astc, 167, 168, 0x93B5, 0x93D5, 8, 5, 16, 4, AlphaKind::Full),
	create_format_info(CompressedTextureFormat::Astc8x6, "astc8x6", FormatFamily::Astc, 169, 170, 0x93B6, 0x93D6, 8, 6, 16, 4, AlphaKind::Full),
	create_format_info(CompressedTextureFormat::Astc8x8, "astc8x8", FormatFamily::Astc, 171, 172, 0x93B7, 0x93D7, 8, 8, 16, 4, AlphaKind::Full),
	create_format_info(CompressedTextureFormat::Rgba16Float, "rgba16Float", FormatFamily::Uncompressed, 97, 0, 0x881A, 0, 1, 1, 8, 4, AlphaKind::Full),
];

impl CompressedTextureFormat {
	//==============================================================================
	/// 꼴의 갈래. (장치가 받는지 묻는 확장이 같은 것끼리)
	//==============================================================================
	pub(crate) fn read_family(self) -> FormatFamily {
		self.read_info().family
	}

	//==============================================================================
	/// 읽을 때 sRGB 를 선형으로 푸는 형식이 있는지. (BC4, BC5 와 실수는 없다)
	//==============================================================================
	pub(crate) fn has_color_format(self) -> bool {
		self.read_info().color_internal_format != 0
	}

	//==============================================================================
	/// 블록 하나의 가로, 세로(텍셀)와 바이트.
	//==============================================================================
	pub(crate) fn read_block_size(self) -> (u32, u32, u32) {
		let format_info = self.read_info();
		(format_info.block_width, format_info.block_height, format_info.block_byte_count as u32)
	}

	//==============================================================================
	/// GL 내부 형식. (선형 색 공간이면 읽을 때 sRGB 를 선형으로 푸는 형식, 없으면 0)
	//==============================================================================
	pub(crate) fn read_internal_format(self, color_space: ColorSpace) -> u32 {
		if color_space == ColorSpace::Linear { self.read_info().color_internal_format } else { self.read_info().internal_format }
	}

	//==============================================================================
	/// 이 꼴의 텍스처 형식. (누르지 않은 실수는 보통 텍스처의 형식이다)
	///
	/// # 인자
	/// - `is_color_data`: 읽을 때 sRGB 를 선형으로 푸는 형식을 쓸지.
	//==============================================================================
	pub(crate) fn read_texture_format(self, is_color_data: bool) -> TextureFormat {
		if self.read_family() == FormatFamily::Uncompressed {
			return TextureFormat::Rgba16Float;
		}
		TextureFormat::Compressed(self, if is_color_data { ColorSpace::Linear } else { ColorSpace::Gamma })
	}

	//==============================================================================
	/// 꼴의 이름. (원본 CompressedTextureFormat 의 값, 파일 이름에 쓰기 좋은 글)
	///
	/// # 돌려줌
	/// 이름 글. ("bc7", "astc4x4", "etc2Rgba8" 같은)
	///
	/// # 예제
	/// 파일 이름 짓기
	/// ```rust
	/// use vanilla::CompressedTextureFormat;
	///
	/// assert_eq!(format!("rock.{}.ktx2", CompressedTextureFormat::Astc6x6.get_name()), "rock.astc6x6.ktx2");
	/// ```
	//==============================================================================
	pub fn get_name(self) -> &'static str {
		self.read_info().name
	}

	//==============================================================================
	/// 꼴의 값. (표의 차례가 선언과 같다)
	//==============================================================================
	fn read_info(self) -> &'static FormatInfo {
		&FORMAT_INFO_TABLE[self as usize]
	}
}

//==============================================================================
/// 단계 하나의 바이트 수. (블록 수 x 블록 바이트, 모자란 가장자리도 블록 하나)
//==============================================================================
fn compute_level_byte_count(format_info: &FormatInfo, width: u32, height: u32) -> u64 {
	width.div_ceil(format_info.block_width) as u64 * height.div_ceil(format_info.block_height) as u64 * format_info.block_byte_count
}

//==============================================================================
/// GL 내부 형식으로 압축 텍스처 단계 하나의 바이트 수 셈하기. (GPU 메모리 셈이 쓴다, 이 표에 있는 압축 꼴이 아니면 None)
//==============================================================================
pub(crate) fn read_compressed_level_byte_count(internal_format: u32, width: u32, height: u32) -> Option<u64> {
	FORMAT_INFO_TABLE.iter().filter(|format_info| format_info.family != FormatFamily::Uncompressed).find(|format_info| format_info.internal_format == internal_format || (format_info.color_internal_format != 0 && format_info.color_internal_format == internal_format)).map(|format_info| compute_level_byte_count(format_info, width, height))
}

//==============================================================================
/// 올릴 형식과 크기의 규칙. (CompressedTexture::read_upload_format)
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub(crate) struct TextureUploadFormat {
	/// 텍스처의 형식.
	pub(crate) texture_format: TextureFormat,
	/// 맨 위 단계의 너비와 높이가 이 배수여야 한다. (BC 는 4)
	pub(crate) size_step: u32,
	/// 두 채널(BC5)인지.
	pub(crate) is_two_channel: bool,
}

//==============================================================================
/// 두 채널(BC5)로 올린 텍스처인지. (노멀 맵이면 셰이더가 xy 에서 z 를 되살린다)
//==============================================================================
pub(crate) fn is_two_channel_texture(texture: Option<GlTexture>) -> bool {
	texture.is_some_and(|texture| TWO_CHANNEL_TEXTURE_SET.with(|texture_set| texture_set.borrow().contains(&texture)))
}

//==============================================================================
/// 두 채널(BC5) 텍스처로 적기. (단계를 나눠 올리는 텍스처 스트리밍이 쓴다)
//==============================================================================
pub(crate) fn mark_two_channel_texture(texture: GlTexture) {
	TWO_CHANNEL_TEXTURE_SET.with(|texture_set| {
		texture_set.borrow_mut().insert(texture);
	});
}

//==============================================================================
/// 새로 지은 텍스처의 기억 지우기. (GL 이름은 지운 뒤 다시 나오므로 glstatecache::note_texture_created 가 부른다)
//==============================================================================
pub(crate) fn forget_two_channel_texture(texture: GlTexture) {
	TWO_CHANNEL_TEXTURE_SET.with(|texture_set| {
		texture_set.borrow_mut().remove(&texture);
	});
}

//==============================================================================
/// 두 채널 텍스처의 기억 모두 지우기. (컨텍스트를 잃어 텍스처가 모두 사라졌을 때)
//==============================================================================
pub(crate) fn forget_two_channel_textures() {
	TWO_CHANNEL_TEXTURE_SET.with(|texture_set| texture_set.borrow_mut().clear());
}

//==============================================================================
/// zlib 풀기. (RFC 1950, 표에 적힌 크기를 넘으면 멈춘다)
//==============================================================================
fn inflate_bytes(bytes: &[u8], byte_count: u64) -> Option<Vec<u8>> {
	let mut inflated_bytes = Vec::new();
	flate2::read::ZlibDecoder::new(bytes).take(byte_count + 1).read_to_end(&mut inflated_bytes).ok()?;
	if inflated_bytes.len() as u64 != byte_count {
		return None;
	}
	Some(inflated_bytes)
}

//==============================================================================
/// 리틀 엔디언 32 비트 수 읽기. (자리는 부른 쪽이 살핀다)
//==============================================================================
fn read_u32(bytes: &[u8], offset: usize) -> u32 {
	u32::from_le_bytes([bytes[offset], bytes[offset + 1], bytes[offset + 2], bytes[offset + 3]])
}

//==============================================================================
/// 리틀 엔디언 64 비트 수 읽기.
//==============================================================================
fn read_u64(bytes: &[u8], offset: usize) -> u64 {
	read_u32(bytes, offset) as u64 | (read_u32(bytes, offset + 4) as u64) << 32
}

//==============================================================================
/// 자리와 길이로 바이트 자르기. (파일 밖이면 잘렸다는 Err)
//==============================================================================
fn read_range<'a>(bytes: &'a [u8], offset: u64, byte_count: u64, name: &str) -> Result<&'a [u8], String> {
	match offset.checked_add(byte_count) {
		Some(end) if end <= bytes.len() as u64 => Ok(&bytes[offset as usize..end as usize]),
		_ => Err(format!("CompressedTexture: {} 잘렸다", name)),
	}
}

//==============================================================================
/// 메타 자료에서 글 값 찾기. (KTXorientation, KTXswizzle, 끝의 NUL 은 뺀다, 없으면 None)
//==============================================================================
fn find_key_value_text(key_value_bytes: &[u8], key: &str) -> Result<Option<String>, String> {
	let mut offset = 0usize;
	while offset + 4 <= key_value_bytes.len() {
		let entry_byte_count = read_u32(key_value_bytes, offset) as usize;
		offset += 4;
		if entry_byte_count > key_value_bytes.len() - offset {
			return Err(String::from("CompressedTexture: 메타 자료가 잘렸다"));
		}
		let entry_bytes = &key_value_bytes[offset..offset + entry_byte_count];
		let Some(key_end_index) = entry_bytes.iter().position(|&byte| byte == 0) else {
			return Err(String::from("CompressedTexture: 메타 자료의 열쇠가 끝나지 않는다"));
		};
		if &entry_bytes[..key_end_index] == key.as_bytes() {
			return Ok(Some(entry_bytes[key_end_index + 1..].iter().take_while(|&&byte| byte != 0).map(|&byte| byte as char).collect()));
		}
		offset += entry_byte_count.div_ceil(4) * 4;
	}
	Ok(None)
}

//==============================================================================
/// 채널 바꾸기가 그대로인지. (없는 채널은 색이면 0, 알파면 1 이 그대로다, KTX2 명세 5.4)
//==============================================================================
fn is_identity_swizzle(swizzle: &str, channel_count: usize) -> bool {
	swizzle.len() == 4 && swizzle.bytes().enumerate().all(|(index, symbol)| {
		let absent_value = if index == 3 { b'1' } else { b'0' };
		symbol == b"rgba"[index] || (index >= channel_count && symbol == absent_value)
	})
}

//==============================================================================
/// GPU 압축 텍스처. (KTX2 를 읽은 것, `Rc<CompressedTexture>` 로 나눠 쓴다)
///
/// # 예제
/// 받은 KTX2 바이트를 읽어 툰 재질의 바탕색 텍스처로 쓰기
/// ```rust,no_run
/// use vanilla::{CompressedTexture, GlContext, GlTexture, ToonRenderer, ToonTextureOptions};
///
/// fn create_rock_texture(gl: &GlContext, renderer: &ToonRenderer) -> Result<GlTexture, String> {
/// 	let bytes = std::fs::read("assets/rock.bc7.ktx2").map_err(|error| error.to_string())?;
/// 	let compressed_texture = CompressedTexture::create_from_bytes(&bytes)?;
/// 	renderer.create_compressed_texture(gl, &compressed_texture, ToonTextureOptions { anisotropy: 4, ..ToonTextureOptions::default() })
/// }
/// ```
///
/// 기기가 받는 꼴의 파일을 스프라이트의 그림으로 쓰기
/// ```rust,no_run
/// use std::rc::Rc;
/// use vanilla::{CompressedTexture, CompressedTextureFormat, Graphic, Image, Sprite};
///
/// fn set_panel_image(graphic: &Graphic, sprite: &mut Sprite) -> Result<(), String> {
/// 	let format_list = [CompressedTextureFormat::Bc7, CompressedTextureFormat::Astc4x4, CompressedTextureFormat::Bc3];
/// 	let format = CompressedTexture::select_format(graphic.get_gl(), &format_list).ok_or("no format")?;
/// 	let bytes = std::fs::read(format!("assets/panel.{}.ktx2", format.get_name())).map_err(|error| error.to_string())?;
/// 	let image: Rc<Image> = CompressedTexture::create_from_bytes(&bytes)?.get_image()?;
/// 	sprite.set_image(Some(image));
/// 	Ok(())
/// }
/// ```
//==============================================================================
pub struct CompressedTexture {
	format: CompressedTextureFormat,
	width: u32,
	height: u32,
	/// 단계마다의 블록 바이트. (0 이 가장 크다, 텍스처 스트리밍이 나눠 쥔다)
	level_bytes_list: Rc<Vec<Vec<u8>>>,
	is_color_data: bool,
	is_bottom_up: bool,
	is_alpha_premultiplied: Cell<bool>,
	/// 2D 로 쓰는 그림. (살아 있는 동안 같은 것을 준다)
	image: RefCell<Weak<Image>>,
}

impl CompressedTexture {
	//==============================================================================
	/// KTX2 바이트인지. (앞 12 바이트의 표식만 본다)
	///
	/// # 인자
	/// - `bytes`: 볼 바이트.
	///
	/// # 돌려줌
	/// KTX2 의 표식으로 시작하면 true.
	///
	/// # 예제
	/// 보통 그림은 아니다
	/// ```rust
	/// use vanilla::CompressedTexture;
	///
	/// let bytes = std::fs::read("examples/assets/atlas/icons.png").unwrap();
	/// assert!(!CompressedTexture::is_compressed_texture_bytes(&bytes));
	/// ```
	//==============================================================================
	pub fn is_compressed_texture_bytes(bytes: &[u8]) -> bool {
		bytes.starts_with(&KTX2_IDENTIFIER)
	}

	//==============================================================================
	/// KTX2 바이트 읽기. (머리와 단계 표, 데이터 꼴 설명, 메타 자료를 살피고 단계를 나눈다, 그림을 풀지 않는다)
	///
	/// # 인자
	/// - `bytes`: KTX2 파일의 바이트. (엔진의 애셋이면 Engine::request_asset_bytes 로 받는다)
	///
	/// # 돌려줌
	/// 읽은 압축 텍스처. 잘렸거나 틀렸거나 받지 않는 꼴이면 까닭을 담은 Err.
	///
	/// # 예제
	/// 틀린 바이트는 까닭을 준다
	/// ```rust
	/// use vanilla::CompressedTexture;
	///
	/// let error_message = CompressedTexture::create_from_bytes(b"not a texture").err().unwrap();
	/// assert!(error_message.contains("KTX2"));
	/// ```
	//==============================================================================
	pub fn create_from_bytes(bytes: &[u8]) -> Result<Rc<CompressedTexture>, String> {
		if !CompressedTexture::is_compressed_texture_bytes(bytes) {
			return Err(String::from("CompressedTexture: KTX2 파일이 아니다"));
		}
		if bytes.len() < KTX2_HEADER_BYTE_COUNT {
			return Err(String::from("CompressedTexture: 머리가 잘렸다"));
		}
		let vulkan_format = read_u32(bytes, 12);
		let width = read_u32(bytes, 20);
		let height = read_u32(bytes, 24);
		let depth = read_u32(bytes, 28);
		let layer_count = read_u32(bytes, 32);
		let face_count = read_u32(bytes, 36);
		let level_count = read_u32(bytes, 40);
		let supercompression_scheme = read_u32(bytes, 44);

		// 데이터 꼴 설명. (Basis 인지 알리려고 꼴보다 먼저 읽는다)
		let descriptor_bytes = read_range(bytes, read_u32(bytes, 48) as u64, read_u32(bytes, 52) as u64, "데이터 꼴 설명이")?;
		if descriptor_bytes.len() < 4 + DATA_FORMAT_BLOCK_BYTE_COUNT || read_u32(descriptor_bytes, 0) as usize != descriptor_bytes.len() || read_u32(descriptor_bytes, 4) != 0 {
			return Err(String::from("CompressedTexture: 데이터 꼴 설명이 틀렸다"));
		}
		let color_model = descriptor_bytes[12];
		let is_alpha_premultiplied = descriptor_bytes[15] & DATA_FORMAT_FLAG_ALPHA_PREMULTIPLIED != 0;

		// 꼴과 초압축.
		if supercompression_scheme == KTX2_SCHEME_BASIS_LZ || (vulkan_format == 0 && (color_model == DATA_FORMAT_MODEL_ETC1S || color_model == DATA_FORMAT_MODEL_UASTC)) {
			return Err(String::from("CompressedTexture: Basis Universal 은 받지 않는다 (ktx transcode 로 bc7, astc, etc-rgba 같은 GPU 꼴로 바꾼 파일을 쓴다)"));
		}
		if supercompression_scheme == KTX2_SCHEME_ZSTANDARD {
			return Err(String::from("CompressedTexture: Zstandard 초압축은 받지 않는다 (초압축 없이 두거나 zlib 으로 만든 파일을 쓴다)"));
		}
		if supercompression_scheme != KTX2_SCHEME_NONE && supercompression_scheme != KTX2_SCHEME_ZLIB {
			return Err(format!("CompressedTexture: 모르는 초압축이다 ({})", supercompression_scheme));
		}
		let Some(format_info) = CompressedTexture::find_format_info(vulkan_format) else {
			return Err(format!("CompressedTexture: 받지 않는 꼴이다 (VkFormat {})", vulkan_format));
		};

		// 텍스처의 종류와 크기.
		if depth != 0 || layer_count != 0 || face_count != 1 {
			return Err(String::from("CompressedTexture: 3D, 배열, 큐브맵은 받지 않는다"));
		}
		if width == 0 || height == 0 {
			return Err(format!("CompressedTexture: 크기가 틀렸다 ({} x {})", width, height));
		}
		if matches!(format_info.family, FormatFamily::S3tc | FormatFamily::Rgtc | FormatFamily::Bptc) && (width % 4 != 0 || height % 4 != 0) {
			return Err(format!("CompressedTexture: BC 는 너비와 높이가 4 의 배수여야 한다 ({} x {})", width, height));
		}
		let maximum_level_count = width.max(height).ilog2() + 1;
		if level_count < 1 || level_count > maximum_level_count {
			return Err(format!("CompressedTexture: 밉맵 단계 수가 틀렸다 ({}, 많아야 {})", level_count, maximum_level_count));
		}

		// 메타 자료.
		let key_value_bytes = read_range(bytes, read_u32(bytes, 56) as u64, read_u32(bytes, 60) as u64, "메타 자료가")?;
		let orientation = find_key_value_text(key_value_bytes, "KTXorientation")?.unwrap_or_else(|| String::from("rd"));
		if orientation != "rd" && orientation != "ru" {
			return Err(format!("CompressedTexture: 받지 않는 방향이다 (KTXorientation {})", orientation));
		}
		let swizzle = find_key_value_text(key_value_bytes, "KTXswizzle")?.unwrap_or_else(|| String::from("rgba"));
		if !is_identity_swizzle(&swizzle, format_info.channel_count) {
			return Err(format!("CompressedTexture: 채널 바꾸기는 받지 않는다 (KTXswizzle {}, 채널을 옮긴 뒤 누른 파일을 쓴다)", swizzle));
		}

		// 단계 표.
		read_range(bytes, KTX2_HEADER_BYTE_COUNT as u64, level_count as u64 * KTX2_LEVEL_INDEX_BYTE_COUNT as u64, "단계 표가")?;
		let mut level_bytes_list = Vec::with_capacity(level_count as usize);
		for level in 0..level_count {
			let index_offset = KTX2_HEADER_BYTE_COUNT + level as usize * KTX2_LEVEL_INDEX_BYTE_COUNT;
			let byte_offset = read_u64(bytes, index_offset);
			let byte_count = read_u64(bytes, index_offset + 8);
			let uncompressed_byte_count = read_u64(bytes, index_offset + 16);
			let expected_byte_count = compute_level_byte_count(format_info, (width >> level).max(1), (height >> level).max(1));
			if uncompressed_byte_count != expected_byte_count || (supercompression_scheme == KTX2_SCHEME_NONE && byte_count != expected_byte_count) {
				return Err(format!("CompressedTexture: {} 단계의 크기가 틀렸다 ({} 바이트, 맞는 값 {})", level, uncompressed_byte_count, expected_byte_count));
			}
			let level_bytes = read_range(bytes, byte_offset, byte_count, &format!("{} 단계가", level))?;
			level_bytes_list.push(if supercompression_scheme == KTX2_SCHEME_ZLIB {
				inflate_bytes(level_bytes, expected_byte_count).ok_or_else(|| format!("CompressedTexture: {} 단계의 zlib 을 풀지 못했다", level))?
			}
			else {
				level_bytes.to_vec()
			});
		}
		Ok(Rc::new(CompressedTexture {
			format: format_info.format,
			width,
			height,
			level_bytes_list: Rc::new(level_bytes_list),
			is_color_data: vulkan_format == format_info.vulkan_color_format,
			is_bottom_up: orientation == "ru",
			is_alpha_premultiplied: Cell::new(is_alpha_premultiplied),
			image: RefCell::new(Weak::new()),
		}))
	}

	//==============================================================================
	/// VkFormat 으로 꼴의 값 찾기. (UNORM 과 SRGB, 받지 않는 꼴이면 None)
	//==============================================================================
	fn find_format_info(vulkan_format: u32) -> Option<&'static FormatInfo> {
		FORMAT_INFO_TABLE.iter().find(|format_info| vulkan_format != 0 && (format_info.vulkan_format == vulkan_format || format_info.vulkan_color_format == vulkan_format))
	}

	//==============================================================================
	/// 기기가 받는 꼴인지. (웹은 원본과 같은 WebGL 확장, 데스크탑은 GL 판과 확장에 묻는다)
	/// - BC1 과 BC3 은 sRGB 형식까지 있어야 받는 것으로 친다. (같은 꼴을 색과 자료 둘 다에 쓸 수 있게) ASTC 는 LDR 프로필이 있어야 한다.
	/// - 데스크탑 GL 의 ETC2 는 받지 않는 것으로 친다. 드라이버가 받기는 해도 RGBA8 로 풀어 두어 메모리가 줄지 않는다. (WebGL 확장 명세도 이때는 확장을 알리지 않게 한다)
	///
	/// # 인자
	/// - `gl`: 물어볼 GL 컨텍스트.
	/// - `format`: 꼴.
	///
	/// # 돌려줌
	/// 올려서 그릴 수 있으면 true.
	//==============================================================================
	pub fn is_format_supported(gl: &GlContext, format: CompressedTextureFormat) -> bool {
		gl.read_format_support(TextureFormat::Compressed(format, ColorSpace::Gamma)).is_sampled
	}

	//==============================================================================
	/// 기기가 받는 첫 번째 꼴 고르기. (게임이 꼴마다 준비한 파일 가운데 무엇을 받을지 정한다)
	///
	/// # 인자
	/// - `gl`: 물어볼 GL 컨텍스트.
	/// - `format_list`: 바라는 차례의 꼴.
	///
	/// # 돌려줌
	/// 받는 첫 번째 꼴. 하나도 받지 않으면 None.
	//==============================================================================
	pub fn select_format(gl: &GlContext, format_list: &[CompressedTextureFormat]) -> Option<CompressedTextureFormat> {
		format_list.iter().copied().find(|&format| CompressedTexture::is_format_supported(gl, format))
	}

	//==============================================================================
	/// 꼴 반환.
	///
	/// # 돌려줌
	/// 파일의 꼴.
	//==============================================================================
	pub fn get_format(&self) -> CompressedTextureFormat {
		self.format
	}

	//==============================================================================
	/// 너비 반환.
	///
	/// # 돌려줌
	/// 너비. (픽셀, 0 단계)
	//==============================================================================
	pub fn get_width(&self) -> u32 {
		self.width
	}

	//==============================================================================
	/// 높이 반환.
	///
	/// # 돌려줌
	/// 높이. (픽셀, 0 단계)
	//==============================================================================
	pub fn get_height(&self) -> u32 {
		self.height
	}

	//==============================================================================
	/// 누르지 않은 꼴인지. (Rgba16Float, 압축 텍스처 부르기가 아니라 보통 텍스처로 올린다)
	///
	/// # 돌려줌
	/// 누르지 않은 꼴이면 true.
	//==============================================================================
	pub fn is_uncompressed(&self) -> bool {
		self.format.read_info().family == FormatFamily::Uncompressed
	}

	//==============================================================================
	/// 밉맵 단계 수 반환.
	///
	/// # 돌려줌
	/// 파일에 든 단계 수. (1 이면 밉맵이 없다)
	//==============================================================================
	pub fn get_level_count(&self) -> usize {
		self.level_bytes_list.len()
	}

	//==============================================================================
	/// 단계 하나의 블록 바이트 반환.
	///
	/// # 인자
	/// - `level`: 단계. (0 이 가장 크다)
	///
	/// # 돌려줌
	/// 블록 바이트. 없는 단계면 None.
	//==============================================================================
	pub fn get_level_bytes(&self, level: usize) -> Option<&[u8]> {
		self.level_bytes_list.get(level).map(|level_bytes| level_bytes.as_slice())
	}

	//==============================================================================
	/// GPU 에 올렸을 때의 바이트 수 반환. (모든 단계의 합, 같은 크기의 RGBA8 은 화소마다 4 바이트다)
	///
	/// # 돌려줌
	/// 바이트 수.
	//==============================================================================
	pub fn get_byte_count(&self) -> usize {
		self.level_bytes_list.iter().map(|level_bytes| level_bytes.len()).sum()
	}

	//==============================================================================
	/// 파일에 sRGB 색으로 적혔는지. (올릴 때의 색 공간은 쓰는 쪽의 is_color_data 가 정한다)
	///
	/// # 돌려줌
	/// SRGB 꼴이면 true. (노멀이나 마스크 같은 자료면 false)
	//==============================================================================
	pub fn is_color_data(&self) -> bool {
		self.is_color_data
	}

	//==============================================================================
	/// 아래 줄부터 든 파일인지. (KTXorientation 이 ru, 첫 줄이 V 0 이다)
	///
	/// # 돌려줌
	/// 아래 줄부터 들었으면 true. (보통은 위 줄부터라 false)
	//==============================================================================
	pub fn is_bottom_up(&self) -> bool {
		self.is_bottom_up
	}

	//==============================================================================
	/// 미리 곱한 알파인지.
	///
	/// # 돌려줌
	/// 색에 알파가 미리 곱해져 있으면 true. (처음에는 파일의 표시)
	//==============================================================================
	pub fn is_alpha_premultiplied(&self) -> bool {
		self.is_alpha_premultiplied.get()
	}

	//==============================================================================
	/// 미리 곱한 알파인지 바로잡기. (불투명한 그림이라 어느 쪽이든 같거나, 만든 도구가 파일에 표시를 남기지 않았을 때)
	/// - 바이트는 바꾸지 않는다. 정말 곧은 알파인 그림을 true 로 두고 2D 에 쓰면 반투명 자리가 밝게 나온다.
	///
	/// # 인자
	/// - `is_alpha_premultiplied`: 미리 곱한 알파로 볼지.
	//==============================================================================
	pub fn set_alpha_premultiplied(&self, is_alpha_premultiplied: bool) {
		self.is_alpha_premultiplied.set(is_alpha_premultiplied);
	}

	//==============================================================================
	/// 2D 그림으로 쓰기. (Sprite, UIImageView, Graphic::draw_image 가 받는 그림, 살아 있는 동안 부를 때마다 같은 것)
	/// - 곧은 알파인 파일과 아래 줄부터 든 파일은 받지 않는다. (2D 는 미리 곱한 알파로 합성하고 위 줄부터 읽는다)
	/// - 그림은 처음 그릴 때 올린 뒤 이 압축 텍스처를 놓는다. (Image::set_pixels_retained(true) 면 남긴다) 게임도 놓으면 CPU 의 블록 바이트가 사라진다.
	///
	/// # 돌려줌
	/// 그림. (Image::is_compressed_image 가 true) 2D 로 쓸 수 없는 파일이면 까닭을 담은 Err.
	//==============================================================================
	pub fn get_image(self: &Rc<Self>) -> Result<Rc<Image>, String> {
		if self.is_bottom_up {
			return Err(String::from("CompressedTexture: 아래 줄부터 든 파일은 2D 그림으로 쓸 수 없다 (위 줄부터 든 파일을 쓴다, KTXorientation rd)"));
		}
		if self.format.read_info().alpha_kind == AlphaKind::Full && !self.is_alpha_premultiplied.get() {
			return Err(String::from("CompressedTexture: 곧은 알파라 2D 그림으로 쓸 수 없다 (알파를 미리 곱해 만든 파일을 쓴다, 곱했는데 표시가 없거나 불투명한 그림이면 set_alpha_premultiplied 로 알린다)"));
		}
		if let Some(image) = self.image.borrow().upgrade() {
			return Ok(image);
		}
		let image = Image::create_compressed_image(self.clone());
		*self.image.borrow_mut() = Rc::downgrade(&image);
		Ok(image)
	}

	//==============================================================================
	/// 3D 재질이 읽을 수 있는지 살피기. (3D 재질은 곧은 알파를 읽는다, 원본 checkSurfaceAlpha)
	//==============================================================================
	pub(crate) fn check_surface_alpha(&self) -> Result<(), String> {
		if self.format.read_info().alpha_kind == AlphaKind::Full && self.is_alpha_premultiplied.get() {
			return Err(String::from("CompressedTexture: 미리 곱한 알파라 3D 재질로 쓸 수 없다 (곧은 알파로 만든 파일을 쓴다, 불투명한 그림이면 set_alpha_premultiplied 로 알린다)"));
		}
		Ok(())
	}

	//==============================================================================
	/// 지금 묶인 TEXTURE_2D 에 모든 단계 올리기. (셰이더를 직접 쓰는 게임의 텍스처, 거르기와 감싸기는 부른 쪽이 건다)
	/// - TEXTURE_MAX_LEVEL 을 파일의 단계 수에 맞춘다. (끝까지 들지 않은 밉맵도 온전한 텍스처가 되게)
	///
	/// # 인자
	/// - `gl`: 텍스처를 묶은 GL 컨텍스트.
	/// - `is_color_data`: true 면 sRGB 형식으로 올려 GPU 가 선형으로 풀어 읽는다. (BC4 와 BC5 는 sRGB 형식이 없어 Err)
	///
	/// # 돌려줌
	/// 올렸으면 Ok. 기기가 받지 않는 꼴이거나 기기의 텍스처 한도보다 크면 까닭을 담은 Err.
	//==============================================================================
	pub fn upload_to_bound_texture(&self, gl: &GlContext, is_color_data: bool) -> Result<(), String> {
		let upload_format = self.read_upload_format(gl, is_color_data)?;
		// 거르기와 감싸기는 보지 않는다. (읽을 단계의 끝만 건다)
		let sampler = SamplerDescriptor::new(true, MipmapFilter::None, WrapMode::ClampToEdge);
		self.with_descriptor(upload_format.texture_format, sampler, |descriptor| gl.define_bound_texture(descriptor))?;
		if upload_format.is_two_channel {
			if let Some(texture) = unsafe { gl.get_parameter_texture(glow::TEXTURE_BINDING_2D) } {
				mark_two_channel_texture(texture);
			}
		}
		Ok(())
	}

	//==============================================================================
	/// 파일의 모든 단계를 든 텍스처 짓기. (엔진의 2D 그림, 3D 재질, 라이트맵이 쓴다)
	/// - 읽을 단계의 끝을 파일의 단계 수에 맞춘다. (끝까지 들지 않은 밉맵도 온전한 텍스처가 되게)
	///
	/// # 인자
	/// - `gl`: 텍스처를 지을 GL 컨텍스트.
	/// - `is_color_data`: true 면 sRGB 형식으로 올려 GPU 가 선형으로 풀어 읽는다.
	/// - `sampler`: 텍스처에 붙일 샘플러. (읽을 단계의 끝은 이 함수가 정한다)
	///
	/// # 돌려줌
	/// 지은 텍스처. 기기가 받지 않는 꼴이거나 기기의 텍스처 한도보다 크거나 GL 이 짓지 못하면 까닭을 담은 Err.
	//==============================================================================
	#[track_caller]
	pub(crate) fn create_texture(&self, gl: &GlContext, is_color_data: bool, sampler: SamplerDescriptor) -> Result<GlTexture, String> {
		let upload_format = self.read_upload_format(gl, is_color_data)?;
		let texture = self.with_descriptor(upload_format.texture_format, sampler, |descriptor| gl.create_device_texture(descriptor))?;
		if upload_format.is_two_channel {
			mark_two_channel_texture(texture);
		}
		Ok(texture)
	}

	//==============================================================================
	/// 읽을 단계의 끝을 파일의 단계 수에 맞춘 샘플러. (지은 텍스처의 샘플러를 바꿀 때도 이것으로 바꾼다)
	//==============================================================================
	pub(crate) fn limit_sampler(&self, sampler: SamplerDescriptor) -> SamplerDescriptor {
		SamplerDescriptor { level_range: [sampler.level_range[0], (self.level_bytes_list.len() - 1) as u8], ..sampler }
	}

	//==============================================================================
	/// 파일의 모든 단계를 담은 서술자로 하기.
	//==============================================================================
	fn with_descriptor<R>(&self, format: TextureFormat, sampler: SamplerDescriptor, callback: impl FnOnce(&TextureDescriptor) -> R) -> R {
		let image_list: Vec<&[u8]> = self.level_bytes_list.iter().map(|level_bytes| level_bytes.as_slice()).collect();
		callback(&TextureDescriptor {
			level_count: image_list.len() as u32,
			initial_data: Some(TextureData { format, image_list: &image_list }),
			..TextureDescriptor::new_plane("CompressedTexture", format, [self.width, self.height], self.limit_sampler(sampler))
		})
	}

	//==============================================================================
	/// 단계마다의 블록 바이트를 나눠 쥐기. (텍스처 스트리밍이 다시 올릴 바이트)
	//==============================================================================
	pub(crate) fn share_level_bytes_list(&self) -> Rc<Vec<Vec<u8>>> {
		self.level_bytes_list.clone()
	}

	//==============================================================================
	/// 올릴 형식과 크기의 규칙 읽기. (기기가 받지 않거나, 색으로 읽을 수 없거나, 기기 한도보다 크면 까닭을 담은 Err, 원본 readUploadFormat)
	//==============================================================================
	pub(crate) fn read_upload_format(&self, gl: &GlContext, is_color_data: bool) -> Result<TextureUploadFormat, String> {
		let format_info = self.format.read_info();
		if !CompressedTexture::is_format_supported(gl, self.format) {
			return Err(format!("CompressedTexture: 이 기기가 받지 않는 꼴이다 ({}, CompressedTexture::select_format 으로 받는 꼴을 고른다)", format_info.name));
		}
		if is_color_data && format_info.color_internal_format == 0 {
			return Err(format!("CompressedTexture: {} 은 색으로 읽을 수 없다 (sRGB 형식이 없다, is_color_data 를 false 로 준다)", format_info.name));
		}
		let maximum_texture_size = gl.get_limits().maximum_texture_size;
		if self.width > maximum_texture_size || self.height > maximum_texture_size {
			return Err(format!("CompressedTexture: 기기의 텍스처 한도보다 크다 ({} x {}, 한도 {})", self.width, self.height, maximum_texture_size));
		}
		let is_block_sized = matches!(format_info.family, FormatFamily::S3tc | FormatFamily::Rgtc | FormatFamily::Bptc);
		Ok(TextureUploadFormat { texture_format: self.format.read_texture_format(is_color_data), size_step: if is_block_sized { 4 } else { 1 }, is_two_channel: format_info.channel_count == 2 })
	}
}
