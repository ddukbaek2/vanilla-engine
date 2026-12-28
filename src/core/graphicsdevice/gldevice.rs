//==============================================================================
//! OpenGL 장치. (데스크탑 GL 3.3, 웹 WebGL2, glow::Context 를 든다)
//! - 기기의 한도, 확장, 판, 형식을 묻는 GL 은 이 파일에만 있다. 엔진은 GlContext::get_limits, GlContext::read_format_support 로 묻는다.
//!   GL 에만 있는 물음(판 버리기, 저장소 잡기, 엔진 표에 없는 형식의 표본 수)은 이 장치의 함수로 두고 GlContext::read_opengl_device 로 부른다.
//! - 상태 캐시 아래에 있어 상태 캐시를 모른다. 묻느라 묶은 것은 GL 에서 읽어 둔 앞의 것으로 되돌려, 상태 캐시의 기억이 어긋나지 않게 한다.
//! - 텍스처를 짓고 쓰고 고치는 함수는 활성 유닛에 그 텍스처를 묶고 묶은 채 둔다. (앞의 것을 GL 에 물으면 GPU 를 기다릴 수 있다)
//!   GlContext 의 앞단 함수(create_device_texture 같은 것)가 바뀐 묶음을 상태 캐시에 알리므로 엔진은 장치를 바로 부르지 않는다.
//! - 버퍼를 짓고 쓰는 함수는 종류의 대상(ARRAY_BUFFER, UNIFORM_BUFFER)에 그 버퍼를 묶고 묶은 채 둔다. 색인 버퍼의 묶음은 버텍스 어레이에 드는 상태라, 색인 버퍼는 장치만 쓰는 버텍스 어레이에 묶고 쓴 뒤 버텍스 어레이를 푼다.
//!   정점 묶음을 짓고 나면 버텍스 어레이를 푼다. 이미 지은 묶음을 고치는 함수는 그 묶음을 묶은 채 둔다.
//! - 표면(렌더버퍼)을 짓는 함수는 RENDERBUFFER 의 묶음을 푼 채 둔다. 렌더 판(프레임버퍼)을 짓고 고치고 살피는 함수는 DRAW_FRAMEBUFFER 에 그 판을 묶은 채 두고 READ_FRAMEBUFFER 는 건드리지 않는다. (색이 없는 판을 지을 때만 둘 다, 읽을 색 버퍼를 끄는 것이 읽기 묶음에 듣는다)
//!   판이 이미 묶여 있는지는 앞단이 상태 캐시로 답해, 묶인 판에 면을 바꿔 붙일 때 다시 묶지 않는다. 앞의 판을 되돌려 묶는 것은 부르는 쪽이 한다.
//! - 판의 꼴은 지을 때 붙인 것의 형식으로 기억해 GL 에 묻지 않고 답한다. 붙인 텍스처의 형식을 모르거나 게임이 GL 로 붙인 것을 바꾼 판은 기억하지 않고 부를 때마다 GL 에 묻는다.
//! - 브라우저가 푼 그림(ImageBitmap, 그림 요소)을 바이트로 풀지 않고 올리는 길과 게임이 묶은 텍스처나 버텍스 어레이에 올리는 길은 GL 에만 있어 트레이트가 아니라 이 장치의 함수다.
//! - 판의 복사와 읽기는 원본을 READ_FRAMEBUFFER 에, 옮길 대상을 DRAW_FRAMEBUFFER 에 묶고 묶은 채 둔다. 앞단은 이미 묶인 판을 다시 묶지 않으려고 묶는 일을 스스로 하고 이 장치의 blit_bound_targets 같은 함수를 부른다.
//!   읽을 색 버퍼와 그릴 색 버퍼는 색 판이 여럿인 판에서만 고르고, 끝나면 처음 것(첫 색 판에서 읽고 모든 색 판에 그린다)으로 되돌린다.
//! - sRGB 색 판에 그리면 셰이더가 낸 선형 값을 sRGB 로 바꿔 담는다. WebGL2 는 늘 그렇고 데스크탑 GL 은 FRAMEBUFFER_SRGB 를 켜야 한다. 장치가 지은 sRGB 판이 그리기에 묶이는 동안만 켠다. (follow_drawn_target)
//!   창과 다른 판에서는 끈 채라, 창이 sRGB 를 받는 기계에서도 화면의 색이 바뀌지 않는다. 게임이 GL 로 지은 판은 장치가 모르고, 게임이 스스로 켜 둔 FRAMEBUFFER_SRGB 는 건드리지 않는다.
//! - GPU 시간 재기는 시간 질의(TIME_ELAPSED)다. 질의를 돌려 쓰는 것은 부르는 쪽(프레임 프로파일러)이 한다.
//! - 프로그램의 글은 GLSL ES 3.00 으로 받는다. 데스크탑은 머리만 #version 330 core 로 바꿔 컴파일한다. (샘플러에 붙은 정밀도는 데스크탑에서 뜻이 없고 받지 않는 드라이버가 있어 빼고, 나머지 본문은 그대로 둔다)
//!   바로 짓기는 컴파일과 링크마다 결과를 물어 기다린다. 맡기기는 링크까지 묻지 않고 걸고, 셰이더 손잡이를 프로그램의 표에 든 채 finish_program 에서 결과를 묻는다. 쓰는 중인 프로그램을 지우기 전에 푸는 것은 부르는 쪽이 한다. (GL 은 다른 프로그램을 쓸 때까지 지우기를 미룬다)
//! - 유니폼은 GlContext 의 uniform_* 가 GL 함수를 바로 부른다. (그리기마다 여러 번 도는 길이다) write_uniform 은 장치를 거쳐 쓰는 길이고, 프로그램을 쓰게 한 뒤 그대로 둔다. 이미 쓰는 중이면 write_used_uniform 이다.
//! - 프레임, 패스, 파이프라인, 그리기는 gldevice/glpass.rs 의 명시 길이다. 앞단은 아직 GlContext 의 GL 함수로 그리고, 앞단이 정점 묶음과 유니폼 버퍼를 고를 때 쓰는 이 장치의 함수(bind_vertex_input, bind_uniform_buffer, write_constant_attribute)는 명시 길의 기억을 거치지 않고 GL 을 늘 부른다.
//==============================================================================
use crate::core::colorspace::ColorSpace;
use crate::core::compressedtexture::FormatFamily;
use crate::core::glcontext::read_context_loss;
use crate::core::graphic::{is_gl_binding_present, GlShader, GlUniformLocation};
use crate::core::graphicsdevice::glrenderstate;
use crate::core::graphicsdevice::types::*;
use crate::core::graphicsdevice::GraphicsDevice;
use crate::graphics3d::stencilstate::CompareFunction;
use glow::HasContext;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::atomic::{AtomicI32, AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

mod glpass;

/// 바뀌지 않는 한도 값 가운데 i32 하나로 읽는 것. (처음 읽을 때 한 번 묻고 기억한다)
const CONSTANT_PARAMETER_LIST: [u32; 17] = [glow::MAX_TEXTURE_SIZE, glow::MAX_CUBE_MAP_TEXTURE_SIZE, glow::MAX_3D_TEXTURE_SIZE, glow::MAX_ARRAY_TEXTURE_LAYERS, glow::MAX_RENDERBUFFER_SIZE, glow::MAX_SAMPLES, glow::MAX_TEXTURE_IMAGE_UNITS, glow::MAX_VERTEX_TEXTURE_IMAGE_UNITS, glow::MAX_COMBINED_TEXTURE_IMAGE_UNITS, glow::MAX_VERTEX_ATTRIBS, glow::MAX_VERTEX_UNIFORM_VECTORS, glow::MAX_FRAGMENT_UNIFORM_VECTORS, glow::MAX_VARYING_VECTORS, glow::MAX_DRAW_BUFFERS, glow::MAX_COLOR_ATTACHMENTS, glow::MAX_UNIFORM_BUFFER_BINDINGS, glow::MAX_UNIFORM_BLOCK_SIZE];

/// 누르지 않은 형식과 GL 내부 형식의 짝.
const INTERNAL_FORMAT_TABLE: [(TextureFormat, u32); 14] = [
	(TextureFormat::R8Unorm, glow::R8),
	(TextureFormat::R8Uint, glow::R8UI),
	(TextureFormat::Rg16Uint, glow::RG16UI),
	(TextureFormat::Rgba16Uint, glow::RGBA16UI),
	(TextureFormat::Rgba8Unorm, glow::RGBA8),
	(TextureFormat::Rgba8UnormSrgb, glow::SRGB8_ALPHA8),
	(TextureFormat::Rgb10A2Unorm, glow::RGB10_A2),
	(TextureFormat::Rgba16Float, glow::RGBA16F),
	(TextureFormat::Rgba32Float, glow::RGBA32F),
	(TextureFormat::Rgb8Unorm, glow::RGB8),
	(TextureFormat::Rgb16Float, glow::RGB16F),
	(TextureFormat::Depth16, glow::DEPTH_COMPONENT16),
	(TextureFormat::Depth24, glow::DEPTH_COMPONENT24),
	(TextureFormat::Depth24Stencil8, glow::DEPTH24_STENCIL8),
];

/// 컨텍스트를 잃어 물을 수 없는 동안의 한도.
static UNKNOWN_LIMITS: DeviceLimits = DeviceLimits::new_unknown();

/// 새 텍스처의 TEXTURE_MAX_LEVEL. (GL 의 처음 값)
const INITIAL_MAXIMUM_LEVEL: i32 = 1000;

/// 새 텍스처와 새 샘플러가 갖는 GL 의 처음 값. (list_sampler_parameters 와 같은 차례)
const INITIAL_SAMPLER_PARAMETER_LIST: [(u32, i32); 9] = [
	(glow::TEXTURE_MIN_FILTER, glow::NEAREST_MIPMAP_LINEAR as i32),
	(glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32),
	(glow::TEXTURE_WRAP_S, glow::REPEAT as i32),
	(glow::TEXTURE_WRAP_T, glow::REPEAT as i32),
	(glow::TEXTURE_WRAP_R, glow::REPEAT as i32),
	(glow::TEXTURE_COMPARE_MODE, glow::NONE as i32),
	(glow::TEXTURE_COMPARE_FUNC, glow::LEQUAL as i32),
	(glow::TEXTURE_BASE_LEVEL, 0),
	(glow::TEXTURE_MAX_LEVEL, INITIAL_MAXIMUM_LEVEL),
];

/// 기본 프레임버퍼(창, 캔버스)의 색 붙임 이름. (붙인 것의 형식을 물을 때, 데스크탑 GL 3.3 은 BACK_LEFT, WebGL2 는 BACK 을 받는다)
#[cfg(target_arch = "wasm32")]
const SCREEN_COLOR_ATTACHMENT: u32 = glow::BACK;
#[cfg(not(target_arch = "wasm32"))]
const SCREEN_COLOR_ATTACHMENT: u32 = glow::BACK_LEFT;

/// WebGL 의 올리기 설정. (박힌 색 프로필 바꾸기와 그 처음 값, glow 에 없는 상수)
#[cfg(target_arch = "wasm32")]
const UNPACK_COLORSPACE_CONVERSION_WEBGL: u32 = 0x9243;
#[cfg(target_arch = "wasm32")]
const BROWSER_DEFAULT_WEBGL: i32 = 0x9244;

/// GL 의 색 붙임 이름의 수. (COLOR_ATTACHMENT0 ~ 31)
const COLOR_ATTACHMENT_NAME_COUNT: usize = 32;

/// 시간 질의의 대상. (GL 3.3 의 TIME_ELAPSED, 웹 EXT_disjoint_timer_query_webgl2 의 TIME_ELAPSED_EXT 와 같은 값)
const TIME_ELAPSED: u32 = 0x88BF;

/// GPU 시계가 끊겼는지. (웹 GPU_DISJOINT_EXT)
#[cfg(target_arch = "wasm32")]
const GPU_DISJOINT: u32 = 0x8FBB;

/// 셰이더가 정수로 읽는 정점 속성의 타입. (glGetActiveAttrib 의 type)
const INTEGER_ATTRIBUTE_TYPE_LIST: [u32; 8] = [glow::INT, glow::UNSIGNED_INT, glow::INT_VEC2, glow::INT_VEC3, glow::INT_VEC4, glow::UNSIGNED_INT_VEC2, glow::UNSIGNED_INT_VEC3, glow::UNSIGNED_INT_VEC4];

//==============================================================================
/// GL 내부 형식의 엔진 형식 찾기. (엔진이 쓰지 않는 형식이면 None)
//==============================================================================
pub(crate) fn find_texture_format(internal_format: u32) -> Option<TextureFormat> {
	INTERNAL_FORMAT_TABLE.iter().find(|(_, table_internal_format)| *table_internal_format == internal_format).map(|(format, _)| *format)
}

//==============================================================================
/// 엔진 형식의 GL 내부 형식. (누르지 않은 형식만, 압축 형식이면 None)
//==============================================================================
fn find_internal_format(format: TextureFormat) -> Option<u32> {
	INTERNAL_FORMAT_TABLE.iter().find(|(table_format, _)| *table_format == format).map(|(_, internal_format)| *internal_format)
}

//==============================================================================
/// 엔진 형식의 GL 내부 형식. (압축 형식까지, 기기에 없는 짝(BC5 의 sRGB 같은 것)이면 0)
//==============================================================================
pub(crate) fn read_internal_format(format: TextureFormat) -> u32 {
	match format {
		TextureFormat::Compressed(compressed_format, color_space) => {
			compressed_format.read_internal_format(color_space)
		}
		_ => {
			find_internal_format(format).unwrap_or(0)
		}
	}
}

//==============================================================================
/// 바이트의 형식을 GL 에 알리는 두 값. (픽셀 꼴, 성분의 타입)
/// - 압축 형식은 빈 저장소를 잡을 때만 쓴다. (바이트는 압축 부르기로 올린다)
//==============================================================================
fn read_pixel_format(format: TextureFormat) -> (u32, u32) {
	match format {
		TextureFormat::R8Unorm => (glow::RED, glow::UNSIGNED_BYTE),
		TextureFormat::R8Uint => (glow::RED_INTEGER, glow::UNSIGNED_BYTE),
		TextureFormat::Rg16Uint => (glow::RG_INTEGER, glow::UNSIGNED_SHORT),
		TextureFormat::Rgba16Uint => (glow::RGBA_INTEGER, glow::UNSIGNED_SHORT),
		TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb | TextureFormat::Compressed(_, _) => (glow::RGBA, glow::UNSIGNED_BYTE),
		TextureFormat::Rgb10A2Unorm => (glow::RGBA, glow::UNSIGNED_INT_2_10_10_10_REV),
		TextureFormat::Rgba16Float => (glow::RGBA, glow::HALF_FLOAT),
		TextureFormat::Rgba32Float => (glow::RGBA, glow::FLOAT),
		TextureFormat::Rgb8Unorm => (glow::RGB, glow::UNSIGNED_BYTE),
		TextureFormat::Rgb16Float => (glow::RGB, glow::HALF_FLOAT),
		TextureFormat::Rgb32Float => (glow::RGB, glow::FLOAT),
		TextureFormat::Depth16 => (glow::DEPTH_COMPONENT, glow::UNSIGNED_SHORT),
		TextureFormat::Depth24 => (glow::DEPTH_COMPONENT, glow::UNSIGNED_INT),
		TextureFormat::Depth24Stencil8 => (glow::DEPTH_STENCIL, glow::UNSIGNED_INT_24_8),
	}
}

//==============================================================================
/// 샘플러 유니폼의 타입이 읽는 텍스처의 꼴. (샘플러가 아니면 None)
//==============================================================================
fn read_sampler_shape(uniform_type: u32) -> Option<TextureShape> {
	match uniform_type {
		glow::SAMPLER_2D | glow::SAMPLER_2D_SHADOW | glow::INT_SAMPLER_2D | glow::UNSIGNED_INT_SAMPLER_2D => Some(TextureShape::Flat),
		glow::SAMPLER_CUBE | glow::SAMPLER_CUBE_SHADOW | glow::INT_SAMPLER_CUBE | glow::UNSIGNED_INT_SAMPLER_CUBE => Some(TextureShape::Cube),
		glow::SAMPLER_2D_ARRAY | glow::SAMPLER_2D_ARRAY_SHADOW | glow::INT_SAMPLER_2D_ARRAY | glow::UNSIGNED_INT_SAMPLER_2D_ARRAY => Some(TextureShape::Array(0)),
		glow::SAMPLER_3D | glow::INT_SAMPLER_3D | glow::UNSIGNED_INT_SAMPLER_3D => Some(TextureShape::Volume(0)),
		_ => None,
	}
}

//==============================================================================
/// 화소를 읽을 때의 GL 형식에 짝인 형식. (장치의 표에 없거나 깊이면 None)
//==============================================================================
pub(crate) fn find_pixel_format(pixel_format: u32, component_type: u32) -> Option<TextureFormat> {
	INTERNAL_FORMAT_TABLE.iter().map(|(format, _)| *format).find(|format| !format.is_depth() && read_pixel_format(*format) == (pixel_format, component_type))
}

//==============================================================================
/// 렌더 판을 지으면서 GL 이 묶는 대상. (붙일 것이 없으면 묶지 않아 None, 깊이만 있는 판은 읽을 색 판도 꺼야 해 두 자리에 모두 묶는다)
//==============================================================================
pub(crate) fn read_creation_binding(descriptor: &RenderTargetDescriptor) -> Option<u32> {
	if descriptor.colors.is_empty() {
		return Some(glow::FRAMEBUFFER);
	}
	(descriptor.colors.len() != 1 || descriptor.colors[0].is_some() || descriptor.depth_stencil.is_some()).then_some(glow::DRAW_FRAMEBUFFER)
}

//==============================================================================
/// 텍스처의 꼴을 묶는 GL 대상.
//==============================================================================
pub(crate) fn read_shape_target(shape: TextureShape) -> u32 {
	match shape {
		TextureShape::Flat => glow::TEXTURE_2D,
		TextureShape::Cube => glow::TEXTURE_CUBE_MAP,
		TextureShape::Array(_) => glow::TEXTURE_2D_ARRAY,
		TextureShape::Volume(_) => glow::TEXTURE_3D,
	}
}

//==============================================================================
/// 단계 하나의 장. (장마다 부르는 GL 대상, 층이나 깊이가 있는 꼴이면 그 단계의 깊이)
//==============================================================================
pub(crate) fn list_level_images(shape: TextureShape, level: u32) -> (std::ops::Range<u32>, Option<u32>) {
	match shape {
		TextureShape::Flat => (glow::TEXTURE_2D..glow::TEXTURE_2D + 1, None),
		TextureShape::Cube => (glow::TEXTURE_CUBE_MAP_POSITIVE_X..glow::TEXTURE_CUBE_MAP_POSITIVE_X + 6, None),
		TextureShape::Array(layer_count) => (glow::TEXTURE_2D_ARRAY..glow::TEXTURE_2D_ARRAY + 1, Some(layer_count)),
		TextureShape::Volume(depth) => (glow::TEXTURE_3D..glow::TEXTURE_3D + 1, Some((depth >> level).max(1))),
	}
}

//==============================================================================
/// 지을 때 자리를 잡는 단계 수. (generate_mipmap 이 나머지를 짓는 텍스처는 처음 바이트를 준 단계까지, 적어도 하나, 렌더 판에 붙이는 텍스처는 모두)
//==============================================================================
pub(crate) fn read_defined_level_count(descriptor: &TextureDescriptor) -> u32 {
	if !descriptor.usage.is_mipmap_generated || descriptor.usage.is_render_target || descriptor.is_storage_immutable {
		return descriptor.level_count.max(1);
	}
	let image_count = descriptor.initial_data.map_or(0, |initial_data| initial_data.image_list.len());
	let level_image_count = if descriptor.shape == TextureShape::Cube { 6 } else { 1 };
	(image_count / level_image_count).max(1) as u32
}

//==============================================================================
/// 단계 하나의 가로와 세로. (0 단계는 받은 크기 그대로, 창을 접어 0 이 된 판도 0 으로 짓는다)
//==============================================================================
pub(crate) fn read_level_size(size: [u32; 2], level: u32) -> [u32; 2] {
	if level == 0 {
		return size;
	}
	size.map(|length| (length >> level).max(1))
}

//==============================================================================
/// 줄일 때의 거르기의 GL 값.
//==============================================================================
fn read_minify_filter(sampler: &SamplerDescriptor) -> u32 {
	match (sampler.is_minify_linear, sampler.mipmap) {
		(false, MipmapFilter::None) => glow::NEAREST,
		(true, MipmapFilter::None) => glow::LINEAR,
		(false, MipmapFilter::Nearest) => glow::NEAREST_MIPMAP_NEAREST,
		(true, MipmapFilter::Nearest) => glow::LINEAR_MIPMAP_NEAREST,
		(false, MipmapFilter::Linear) => glow::NEAREST_MIPMAP_LINEAR,
		(true, MipmapFilter::Linear) => glow::LINEAR_MIPMAP_LINEAR,
	}
}

//==============================================================================
/// 감싸기의 GL 값.
//==============================================================================
fn read_wrap_mode(wrap: WrapMode) -> u32 {
	match wrap {
		WrapMode::ClampToEdge => glow::CLAMP_TO_EDGE,
		WrapMode::Repeat => glow::REPEAT,
		WrapMode::MirroredRepeat => glow::MIRRORED_REPEAT,
	}
}

//==============================================================================
/// 샘플러의 값을 GL 이름과 값으로 풀기. (이방성은 실수라 따로 건다)
///
/// # 인자
/// - `sampler`: 샘플러의 값.
/// - `last_level`: 읽을 단계의 끝이 '마지막 단계까지' 일 때의 TEXTURE_MAX_LEVEL.
///
/// # 돌려줌
/// (GL 이름, 값) 아홉. (INITIAL_SAMPLER_PARAMETER_LIST 와 같은 차례)
//==============================================================================
fn list_sampler_parameters(sampler: &SamplerDescriptor, last_level: i32) -> [(u32, i32); 9] {
	let [base_level, maximum_level] = sampler.level_range;
	[
		(glow::TEXTURE_MIN_FILTER, read_minify_filter(sampler) as i32),
		(glow::TEXTURE_MAG_FILTER, if sampler.is_magnify_linear { glow::LINEAR } else { glow::NEAREST } as i32),
		(glow::TEXTURE_WRAP_S, read_wrap_mode(sampler.wrap[0]) as i32),
		(glow::TEXTURE_WRAP_T, read_wrap_mode(sampler.wrap[1]) as i32),
		(glow::TEXTURE_WRAP_R, read_wrap_mode(sampler.wrap[2]) as i32),
		(glow::TEXTURE_COMPARE_MODE, if sampler.compare.is_some() { glow::COMPARE_REF_TO_TEXTURE } else { glow::NONE } as i32),
		(glow::TEXTURE_COMPARE_FUNC, sampler.compare.map_or(glow::LEQUAL, |compare| compare.to_gl()) as i32),
		(glow::TEXTURE_BASE_LEVEL, base_level as i32),
		(glow::TEXTURE_MAX_LEVEL, if maximum_level == u8::MAX { last_level } else { maximum_level as i32 }),
	]
}

//==============================================================================
/// GL 의 텍스처 성질 하나를 샘플러에 적기. (list_sampler_parameters 를 거꾸로, 게임이 tex_parameter_* 로 준 것을 끼운 장치에 넘길 때)
/// - GL 이 받지 않는 값이면 그대로 둔다.
///
/// # 인자
/// - `sampler`: 고칠 샘플러.
/// - `compare_function`: 텍스처의 깊이 견주기. (GL 은 견주기를 꺼도 고른 함수를 기억한다)
/// - `parameter`: 성질의 GL 이름.
/// - `value`: 값. (열거 값도 실수로)
///
/// # 돌려줌
/// 샘플러에 없는 성질이나 감싸기면, 받은 것을 담은 글. (멈출 때 함수 이름 뒤에 붙인다)
//==============================================================================
pub(crate) fn edit_sampler(sampler: &mut SamplerDescriptor, compare_function: &mut CompareFunction, parameter: u32, value: f32) -> Result<(), String> {
	let enumeration = value.round() as u32;
	match parameter {
		glow::TEXTURE_MIN_FILTER => {
			let filter = [(false, MipmapFilter::None), (true, MipmapFilter::None), (false, MipmapFilter::Nearest), (true, MipmapFilter::Nearest), (false, MipmapFilter::Linear), (true, MipmapFilter::Linear)].into_iter().find(|(is_minify_linear, mipmap)| read_minify_filter(&SamplerDescriptor { is_minify_linear: *is_minify_linear, mipmap: *mipmap, ..*sampler }) == enumeration);
			if let Some((is_minify_linear, mipmap)) = filter {
				sampler.is_minify_linear = is_minify_linear;
				sampler.mipmap = mipmap;
			}
		}
		glow::TEXTURE_MAG_FILTER => {
			if enumeration == glow::NEAREST || enumeration == glow::LINEAR {
				sampler.is_magnify_linear = enumeration == glow::LINEAR;
			}
		}
		glow::TEXTURE_WRAP_S | glow::TEXTURE_WRAP_T | glow::TEXTURE_WRAP_R => {
			let wrap_index = [glow::TEXTURE_WRAP_S, glow::TEXTURE_WRAP_T, glow::TEXTURE_WRAP_R].iter().position(|name| *name == parameter).unwrap_or(0);
			match [WrapMode::ClampToEdge, WrapMode::Repeat, WrapMode::MirroredRepeat].into_iter().find(|wrap| read_wrap_mode(*wrap) == enumeration) {
				Some(wrap) => {
					sampler.wrap[wrap_index] = wrap;
				}
				None if enumeration == glow::CLAMP_TO_BORDER || enumeration == glow::MIRROR_CLAMP_TO_EDGE => {
					return Err(format!("(감싸기 0x{:X})", enumeration));
				}
				None => {
				}
			}
		}
		glow::TEXTURE_COMPARE_MODE => {
			if enumeration == glow::NONE || enumeration == glow::COMPARE_REF_TO_TEXTURE {
				sampler.compare = (enumeration != glow::NONE).then_some(*compare_function);
			}
		}
		glow::TEXTURE_COMPARE_FUNC => {
			if let Ok(function) = glrenderstate::find_compare_function(enumeration) {
				*compare_function = function;
				sampler.compare = sampler.compare.map(|_| function);
			}
		}
		glow::TEXTURE_BASE_LEVEL | glow::TEXTURE_MAX_LEVEL => {
			if value >= 0.0 {
				sampler.level_range[(parameter == glow::TEXTURE_MAX_LEVEL) as usize] = value as u8;
			}
		}
		glow::TEXTURE_MIN_LOD | glow::TEXTURE_MAX_LOD => {
			sampler.lod_range[(parameter == glow::TEXTURE_MAX_LOD) as usize] = value;
		}
		glow::TEXTURE_MAX_ANISOTROPY_EXT => {
			if value >= 1.0 {
				sampler.maximum_anisotropy = value;
			}
		}
		_ => {
			return Err(format!("(이름 0x{:X})", parameter));
		}
	}
	Ok(())
}

//==============================================================================
/// 행 사이의 빈틈을 뺀 바이트. (빈틈이 없으면 받은 그대로)
//==============================================================================
fn pack_rows(bytes: &[u8], row_byte_count: usize, packed_row_byte_count: usize, row_count: usize) -> Cow<'_, [u8]> {
	if row_byte_count == packed_row_byte_count {
		return Cow::Borrowed(bytes);
	}
	Cow::Owned(bytes.chunks(row_byte_count.max(1)).take(row_count).flat_map(|row| &row[..packed_row_byte_count]).copied().collect())
}

//==============================================================================
/// 지을 텍스처를 GL 로 지을 수 있는지 살피기. (바이트가 모자라면 GL 이 메모리 밖을 읽는다)
//==============================================================================
fn check_texture_descriptor(descriptor: &TextureDescriptor) -> Result<(), String> {
	if descriptor.sample_count > 1 {
		return Err(format!("GraphicsDevice::create_texture: '{}' 은 표본이 {} 개인 판이라 텍스처로 짓지 않습니다. GraphicsDevice::create_surface 로 짓습니다.", descriptor.label, descriptor.sample_count));
	}
	if read_internal_format(descriptor.format) == 0 {
		return Err(format!("GraphicsDevice::create_texture: '{}' 의 형식 {:?} 은 'opengl' 장치에 없습니다.", descriptor.label, descriptor.format));
	}
	let Some(initial_data) = descriptor.initial_data else {
		return Ok(());
	};
	let level_image_count = list_level_images(descriptor.shape, 0).0.len();
	for (image_index, image_bytes) in initial_data.image_list.iter().enumerate() {
		let level = (image_index / level_image_count) as u32;
		let [width, height] = read_level_size(descriptor.size, level);
		let depth = list_level_images(descriptor.shape, level).1.unwrap_or(1);
		let byte_count = initial_data.format.compute_row_byte_count(width) * initial_data.format.compute_row_count(height) * depth as usize;
		if image_bytes.len() < byte_count {
			return Err(format!("GraphicsDevice::create_texture: '{}' 의 {} 단계 바이트가 모자랍니다. ({} x {} x {} 에 {} 바이트, 받은 것 {} 바이트)", descriptor.label, level, width, height, depth, byte_count, image_bytes.len()));
		}
	}
	Ok(())
}

//==============================================================================
/// 텍스처 하나의 기억. (GL 의 텍스처는 처음 묶은 대상에만 묶이는데 그 대상을 되묻는 길이 GL 3.3 과 WebGL2 에 없다)
//==============================================================================
#[derive(Clone, Copy)]
struct GlTextureRecord {
	/// 묶는 대상. (TEXTURE_2D 같은 것)
	target: u32,
	/// 마지막에 건 샘플러. (모르면 None, 다음에 걸 때 모두 건다)
	sampler: Option<SamplerDescriptor>,
	/// 읽을 단계의 끝이 '마지막 단계까지' 일 때의 TEXTURE_MAX_LEVEL.
	last_level: i32,
	/// 형식. (모르면 None, 렌더 판에 붙일 때 판의 꼴에 적는다)
	format: Option<TextureFormat>,
}

impl GlTextureRecord {
	/// 장치가 모르는 텍스처. (게임이 GL 로 지은 것, 2D 한 장으로 본다)
	const UNKNOWN: GlTextureRecord = GlTextureRecord { target: glow::TEXTURE_2D, sampler: None, last_level: INITIAL_MAXIMUM_LEVEL, format: None };
}

//==============================================================================
/// 살아 있는 텍스처의 기억.
//==============================================================================
struct GlTextureTable {
	/// 기억한 때의 잃은 수. (컨텍스트를 잃으면 텍스처가 모두 사라져 비운다)
	loss_count: u32,
	record_table: HandleTable<TextureHandle, GlTextureRecord>,
}

//==============================================================================
/// GL 의 쓰임 힌트가 말하는 고치는 잦기. (GL 식으로 지은 버퍼를 끼운 장치에 넘길 때)
//==============================================================================
pub(crate) fn read_buffer_update(usage: u32) -> BufferUpdate {
	match usage {
		glow::STATIC_DRAW | glow::STATIC_READ | glow::STATIC_COPY => BufferUpdate::Rarely,
		glow::STREAM_DRAW | glow::STREAM_READ | glow::STREAM_COPY => BufferUpdate::EveryFrame,
		_ => BufferUpdate::Sometimes,
	}
}

//==============================================================================
/// GL 의 성분 수와 형식에 맞는 정점 속성의 꼴. (GlDevice::attach_attribute 를 거꾸로, 표에 없으면 None)
///
/// # 인자
/// - `component_count`: 성분의 수.
/// - `component_type`: 성분의 GL 형식. (FLOAT 같은 것)
/// - `is_normalized`: 정수를 0 ~ 1 로 읽는지. (실수에는 뜻이 없다)
/// - `is_integer`: 셰이더가 정수로 읽는지.
//==============================================================================
pub(crate) fn find_vertex_format(component_count: i32, component_type: u32, is_normalized: bool, is_integer: bool) -> Option<VertexFormat> {
	match (component_type, component_count, is_normalized, is_integer) {
		(glow::FLOAT, 1..=4, _, false) => Some(VertexFormat::new_float(component_count as usize)),
		(glow::UNSIGNED_SHORT, 4, false, true) => Some(VertexFormat::Uint16x4),
		(glow::UNSIGNED_SHORT, 4, false, false) => Some(VertexFormat::Uscaled16x4),
		(glow::UNSIGNED_BYTE, 4, true, false) => Some(VertexFormat::Unorm8x4),
		_ => None,
	}
}

//==============================================================================
/// 버퍼 하나의 기억. (쓰임 힌트와 처음 묶은 대상을 GL 에 되물으면 GPU 를 기다릴 수 있다)
//==============================================================================
#[derive(Clone, Copy)]
struct GlBufferRecord {
	/// 묶는 대상. (ARRAY_BUFFER 같은 것, WebGL 의 버퍼는 색인과 그 밖의 대상 사이를 오가지 못한다)
	target: u32,
	/// 쓰임 힌트. (STATIC_DRAW 같은 것, 저장소를 새로 잡을 때마다 다시 준다)
	usage: u32,
}

impl GlBufferRecord {
	/// 장치가 모르는 버퍼. (게임이 GL 로 지은 것, 자주 고치는 정점 버퍼로 본다)
	const UNKNOWN: GlBufferRecord = GlBufferRecord { target: glow::ARRAY_BUFFER, usage: glow::DYNAMIC_DRAW };

	//==============================================================================
	/// 지을 버퍼의 기억. (엔진은 프레임마다 고치는 버퍼도 STREAM_DRAW 가 아니라 DYNAMIC_DRAW 로 둔다)
	//==============================================================================
	fn new(kind: BufferKind, update: BufferUpdate) -> GlBufferRecord {
		GlBufferRecord {
			target: match kind {
				BufferKind::Vertex => glow::ARRAY_BUFFER,
				BufferKind::Index => glow::ELEMENT_ARRAY_BUFFER,
				BufferKind::Uniform => glow::UNIFORM_BUFFER,
			},
			usage: match update {
				BufferUpdate::Rarely | BufferUpdate::Cycled => glow::STATIC_DRAW,
				BufferUpdate::Sometimes | BufferUpdate::EveryFrame => glow::DYNAMIC_DRAW,
			},
		}
	}
}

//==============================================================================
/// 그리기마다 찾는 표의 해시. (손잡이와 번호와 짧은 이름, 맥 M2 에서 표를 한 번 찾는 데 표준 해시는 번호 6 ns, 유니폼 이름 13 ns 이고 이것은 1.5 ns 와 6 ns 다)
/// - 손잡이는 GL 이 차례로 주는 작은 수라 곱하기 하나로 충분하다. 이름은 여덟 바이트씩 곱한다.
/// - 표준 해시와 달리 일부러 겹치게 지은 열쇠를 막지 않는다. 밖에서 온 글을 끝없이 받는 표에는 쓰지 않는다.
//==============================================================================
#[derive(Clone, Copy, Default)]
pub(crate) struct HandleHasher(u64);

impl Hasher for HandleHasher {
	fn finish(&self) -> u64 {
		self.0
	}

	#[inline]
	fn write(&mut self, bytes: &[u8]) {
		let mut chunk_list = bytes.chunks_exact(8);
		for chunk in &mut chunk_list {
			self.write_u64(u64::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3], chunk[4], chunk[5], chunk[6], chunk[7]]));
		}
		let rest = chunk_list.remainder();
		if !rest.is_empty() {
			self.write_u64(rest.iter().fold(rest.len() as u64, |value, byte| value << 8 | *byte as u64));
		}
	}

	#[inline]
	fn write_u8(&mut self, value: u8) {
		self.write_u64(value as u64);
	}

	#[inline]
	fn write_u32(&mut self, value: u32) {
		self.write_u64(value as u64);
	}

	#[inline]
	fn write_usize(&mut self, value: usize) {
		self.write_u64(value as u64);
	}

	#[inline]
	fn write_u64(&mut self, value: u64) {
		// 표가 위쪽 비트와 아래쪽 비트를 모두 쓰므로 곱한 뒤 위아래를 섞는다.
		let product = (self.0 ^ value).wrapping_mul(0x9E37_79B9_7F4A_7C15);
		self.0 = product ^ (product >> 32);
	}
}

/// 그리기마다 찾는 표.
pub(crate) type HandleTable<K, V> = HashMap<K, V, BuildHasherDefault<HandleHasher>>;

/// 그리기마다 찾는 묶음.
pub(crate) type HandleSet<K> = HashSet<K, BuildHasherDefault<HandleHasher>>;

//==============================================================================
/// 살아 있는 버퍼의 기억.
//==============================================================================
struct GlBufferTable {
	/// 기억한 때의 잃은 수. (컨텍스트를 잃으면 버퍼가 모두 사라져, 다음 버퍼를 지을 때 비운다)
	loss_count: u32,
	record_table: HandleTable<BufferHandle, GlBufferRecord>,
}

//==============================================================================
/// 정점 묶음의 꼴. (버퍼와 시작 자리를 뺀 것, 속성은 자리 차례)
//==============================================================================
#[derive(Clone, Default, PartialEq, Eq)]
struct GlVertexLayout {
	attribute_list: Vec<VertexAttribute>,
	buffer_layout_list: Vec<VertexBufferLayout>,
}

//==============================================================================
/// 살아 있는 정점 묶음의 기억.
//==============================================================================
struct GlVertexInputTable {
	/// 기억한 때의 잃은 수. (컨텍스트를 잃으면 묶음이 모두 사라져 묶음마다의 기억을 비운다, 꼴의 번호는 그대로다)
	loss_count: u32,
	/// 묶음마다의 꼴 번호.
	layout_number_table: HandleTable<VertexInputHandle, u32>,
	/// 묶음마다의 색인 폭. (색인 버퍼가 없으면 없다, 그릴 때 읽는다)
	index_format_table: HandleTable<VertexInputHandle, IndexFormat>,
	/// 지금까지 나온 꼴. (번호는 자리 + 1)
	layout_list: Vec<GlVertexLayout>,
	/// 색인 버퍼를 올리고 읽을 때 묶는 버텍스 어레이. (처음 쓸 때 짓는다)
	index_work_vertex_array: Option<VertexInputHandle>,
}

impl GlVertexInputTable {
	//==============================================================================
	/// 묶음의 꼴 읽기. (모르는 묶음이면 빈 꼴)
	//==============================================================================
	fn read_layout(&self, vertex_input: VertexInputHandle) -> GlVertexLayout {
		self.layout_number_table.get(&vertex_input).map_or_else(GlVertexLayout::default, |layout_number| self.layout_list[*layout_number as usize - 1].clone())
	}

	//==============================================================================
	/// 묶음의 꼴 적기. (처음 보는 꼴이면 새 번호를 준다)
	//==============================================================================
	fn set_layout(&mut self, vertex_input: VertexInputHandle, mut layout: GlVertexLayout) {
		layout.attribute_list.sort_unstable_by_key(|attribute| attribute.location);
		let layout_index = self.layout_list.iter().position(|known_layout| *known_layout == layout).unwrap_or_else(|| {
			self.layout_list.push(layout);
			self.layout_list.len() - 1
		});
		self.layout_number_table.insert(vertex_input, layout_index as u32 + 1);
	}
}

//==============================================================================
/// 정점 묶음의 서술자가 앞뒤가 맞는지 살피기. (칸과 버퍼의 수, 속성의 칸, 겹친 속성 자리)
//==============================================================================
fn check_vertex_input_descriptor(descriptor: &VertexInputDescriptor) -> Result<(), String> {
	if descriptor.layouts.len() != descriptor.buffers.len() {
		return Err(format!("GraphicsDevice::create_vertex_input: 칸은 {} 개인데 버퍼는 {} 개입니다.", descriptor.layouts.len(), descriptor.buffers.len()));
	}
	for (attribute_index, attribute) in descriptor.attributes.iter().enumerate() {
		if attribute.buffer_slot as usize >= descriptor.layouts.len() {
			return Err(format!("GraphicsDevice::create_vertex_input: 속성 자리 {} 의 칸 {} 이 없습니다. (칸 {} 개)", attribute.location, attribute.buffer_slot, descriptor.layouts.len()));
		}
		if descriptor.attributes[..attribute_index].iter().any(|previous_attribute| previous_attribute.location == attribute.location) {
			return Err(format!("GraphicsDevice::create_vertex_input: 속성 자리 {} 이 두 번 나옵니다.", attribute.location));
		}
	}
	Ok(())
}

//==============================================================================
/// 표면 하나의 기억.
//==============================================================================
#[derive(Clone, Copy)]
struct GlSurfaceRecord {
	/// 형식.
	format: TextureFormat,
	/// 청한 표본 수. (1 이면 멀티샘플이 아니다)
	sample_count: u32,
	/// 기기가 지은 표본 수. (처음 물을 때 읽는다, 아직이면 None)
	built_sample_count: Option<u32>,
}

//==============================================================================
/// 렌더 판 하나의 기억.
//==============================================================================
#[derive(Clone, Copy)]
struct GlRenderTargetRecord {
	/// 색 판 수. (그릴 색 버퍼를 하나만 골랐다가 되돌릴 때 쓴다)
	color_count: usize,
	/// 붙인 것의 형식. (모르는 것이 있으면 None 이고 GL 에 묻는다, 표본 수는 sample_surface 로 답한다)
	signature: Option<TargetSignature>,
	/// 표본 수를 물을 표면. (처음 물을 때 GL 에 한 번 묻고 표면이 기억한다, 멀티샘플이 아니면 None)
	sample_surface: Option<SurfaceHandle>,
}

impl GlRenderTargetRecord {
	//==============================================================================
	/// sRGB 색 판이 붙었는지. (꼴을 모르는 판이면 거짓)
	//==============================================================================
	fn has_srgb_color(&self) -> bool {
		self.signature.is_some_and(|signature| signature.colors.contains(&Some(TextureFormat::Rgba8UnormSrgb)))
	}
}

//==============================================================================
/// 살아 있는 표면과 렌더 판의 기억.
//==============================================================================
struct GlRenderTargetTable {
	/// 기억한 때의 잃은 수. (컨텍스트를 잃으면 모두 사라져 비운다)
	loss_count: u32,
	surface_table: HashMap<SurfaceHandle, GlSurfaceRecord>,
	/// 장치가 지은 판. (게임이 GL 로 지은 판은 없다)
	record_table: HandleTable<RenderTargetHandle, GlRenderTargetRecord>,
	/// 창(캔버스)의 꼴. (처음 물을 때 읽는다, 창이 사는 동안 바뀌지 않는다)
	screen_signature: Option<TargetSignature>,
}

//==============================================================================
/// GLSL ES 3.00 의 글을 이 GL 이 받는 글로 바꾸기. (데스크탑은 머리를 GLSL 3.30 으로 바꾸고 샘플러에 붙은 정밀도를 뺀다, 웹은 그대로)
/// - precision highp sampler2DShadow; 같은 줄에서 컴파일을 멈추는 데스크탑 드라이버가 있다. 오류의 줄 번호가 맞게 줄바꿈은 남긴다.
/// - GLSL 3.30 은 정밀도를 실수와 정수에만 적으므로, 변수와 인자의 highp sampler2D 도 sampler2D 로 바꾼다.
//==============================================================================
fn read_opengl_source(source: &str) -> Cow<'_, str> {
	if cfg!(target_arch = "wasm32") {
		return Cow::Borrowed(source);
	}
	Cow::Owned(remove_sampler_precision(&source.replacen("#version 300 es", "#version 330 core", 1)))
}

//==============================================================================
/// 샘플러에 붙은 정밀도를 뺀 글. (줄바꿈은 남긴다)
/// - precision highp sampler2D; 는 문장을 통째로 뺀다. 한 줄에 다른 문장이나 주석이 함께 있어도 된다.
/// - uniform highp sampler2D colorMap; 은 uniform sampler2D colorMap; 이 된다.
//==============================================================================
fn remove_sampler_precision(source: &str) -> String {
	let is_word_letter = |letter: char| letter.is_alphanumeric() || letter == '_';
	let mut result = String::with_capacity(source.len());
	let mut copied_end = 0; // 여기까지 옮겼거나 뺐다.
	let mut previous_word_list = [(0, 0); 2]; // 바로 앞의 두 낱말의 처음과 끝.
	let mut position = 0;
	while let Some(offset) = source[position..].find(is_word_letter) {
		let start = position + offset;
		let end = source[start..].find(|letter| !is_word_letter(letter)).map_or(source.len(), |length| start + length);
		let [statement_word, qualifier_word] = previous_word_list;
		let is_sampler = source[start..end].trim_start_matches(['i', 'u']).starts_with("sampler");
		let is_qualified = matches!(&source[qualifier_word.0..qualifier_word.1], "highp" | "mediump" | "lowp") && source[qualifier_word.1..start].trim().is_empty();
		if is_sampler && is_qualified {
			let rest = &source[end..];
			let is_statement = &source[statement_word.0..statement_word.1] == "precision" && source[statement_word.1..qualifier_word.0].trim().is_empty() && rest.trim_start().starts_with(';');
			let (removed_start, removed_end) = if is_statement {
				(statement_word.0, source.len() - rest.trim_start().len() + 1)
			}
			else {
				(qualifier_word.0, start)
			};
			result.push_str(&source[copied_end..removed_start]);
			result.extend(source[removed_start..removed_end].chars().filter(|letter| *letter == '\n'));
			copied_end = removed_end;
		}
		previous_word_list = [qualifier_word, (start, end)];
		position = end;
	}
	result.push_str(&source[copied_end..]);
	result
}

//==============================================================================
/// 맡긴 짓기를 끝낼 때 쓸 것.
//==============================================================================
struct GlPendingProgram {
	vertex_shader: GlShader,
	fragment_shader: GlShader,
	/// 이을 유니폼 블록의 이름과 묶는 번호.
	uniform_block_list: Vec<(String, u32)>,
}

//==============================================================================
/// 프로그램 하나의 기억.
//==============================================================================
struct GlProgramRecord {
	/// 맡긴 채 아직 끝내지 않은 짓기. (바로 지었거나 끝냈으면 None)
	pending: Option<GlPendingProgram>,
	/// 링크가 끝났다고 GL 이 답한 적이 있는지. (끝남은 되돌지 않아 다시 묻지 않는다)
	is_completion_seen: bool,
}

//==============================================================================
/// 살아 있는 프로그램의 기억.
//==============================================================================
struct GlProgramTable {
	/// 기억한 때의 잃은 수. (컨텍스트를 잃으면 프로그램과 셰이더가 모두 사라져 비운다)
	loss_count: u32,
	/// 장치가 지은 프로그램. (게임이 GL 로 지은 것은 없다)
	record_table: HandleTable<ProgramHandle, GlProgramRecord>,
	/// 링크가 끝났다는 것을 모르는 채 지우라고 한 프로그램. (웹만, delete_settled_programs 가 끝난 것부터 지운다)
	deferred_deletion_list: Vec<ProgramHandle>,
}

//==============================================================================
/// 기억한 형식의 답.
//==============================================================================
struct FormatSupportCache {
	/// 답을 읽은 때의 잃은 수. (되살아난 컨텍스트는 다른 GPU 일 수 있어 다시 묻는다)
	loss_count: u32,
	support_table: HashMap<TextureFormat, FormatSupport>,
}

//==============================================================================
/// OpenGL 장치.
//==============================================================================
pub struct GlDevice {
	context: glow::Context,
	limits: OnceLock<DeviceLimits>,
	format_support_cache: Mutex<FormatSupportCache>,
	constant_parameter_list: [OnceLock<i32>; CONSTANT_PARAMETER_LIST.len()], // CONSTANT_PARAMETER_LIST 와 같은 차례.
	texture_table: Mutex<GlTextureTable>,
	changed_unpack_alignment: AtomicI32, // 올리느라 바꾼 UNPACK_ALIGNMENT. (0 이면 바꾸지 않았다)
	changed_pack_alignment: AtomicI32, // 읽느라 바꾼 PACK_ALIGNMENT. (0 이면 바꾸지 않았다)
	buffer_table: Mutex<GlBufferTable>,
	vertex_input_table: Mutex<GlVertexInputTable>,
	render_target_table: Mutex<GlRenderTargetTable>,
	program_table: Mutex<GlProgramTable>,
	explicit_state: Mutex<glpass::GlExplicitState>, // 명시 길이 GL 에 건 것과 연 패스.
	changed_binding_mask: AtomicU32, // 명시 길 밖의 함수가 바꾼 묶음의 갈래. (glpass::CHANGED_* 의 비트)
	srgb_target_count: AtomicU32, // sRGB 색 판이 붙은 판의 수. (0 이면 판을 묶을 때 하는 일이 없다)
	srgb_target_name: AtomicU32, // FRAMEBUFFER_SRGB 를 켜고 그리는 판의 이름. (0 이면 켜지 않았다)
}

impl GlDevice {
	//==============================================================================
	/// 생성. (GL 을 부르지 않는다)
	//==============================================================================
	pub fn new(context: glow::Context) -> GlDevice {
		GlDevice {
			context,
			limits: OnceLock::new(),
			format_support_cache: Mutex::new(FormatSupportCache { loss_count: 0, support_table: HashMap::new() }),
			constant_parameter_list: std::array::from_fn(|_| OnceLock::new()),
			texture_table: Mutex::new(GlTextureTable { loss_count: 0, record_table: HashMap::default() }),
			changed_unpack_alignment: AtomicI32::new(0),
			changed_pack_alignment: AtomicI32::new(0),
			buffer_table: Mutex::new(GlBufferTable { loss_count: 0, record_table: HashMap::default() }),
			vertex_input_table: Mutex::new(GlVertexInputTable { loss_count: 0, layout_number_table: HashMap::default(), index_format_table: HashMap::default(), layout_list: Vec::new(), index_work_vertex_array: None }),
			render_target_table: Mutex::new(GlRenderTargetTable { loss_count: 0, surface_table: HashMap::new(), record_table: HashMap::default(), screen_signature: None }),
			program_table: Mutex::new(GlProgramTable { loss_count: 0, record_table: HashMap::default(), deferred_deletion_list: Vec::new() }),
			explicit_state: Mutex::new(glpass::GlExplicitState::default()),
			changed_binding_mask: AtomicU32::new(0),
			srgb_target_count: AtomicU32::new(0),
			srgb_target_name: AtomicU32::new(0),
		}
	}

	//==============================================================================
	/// 안의 glow 컨텍스트.
	//==============================================================================
	#[inline]
	pub(crate) fn get_context(&self) -> &glow::Context {
		&self.context
	}

	//==============================================================================
	/// 안의 glow 컨텍스트를 고쳐 쓰려고 읽기.
	//==============================================================================
	#[inline]
	pub(crate) fn get_context_mut(&mut self) -> &mut glow::Context {
		&mut self.context
	}

	//==============================================================================
	/// 한도를 정한 값으로 두기. (시험이 그 기능이 없는 기기를 흉내 낼 때, 묻기 전에 부른다)
	//==============================================================================
	#[cfg(test)]
	pub(crate) fn set_limits_for_test(&self, limits: DeviceLimits) {
		assert!(self.limits.set(limits).is_ok(), "이미 물은 한도다");
	}

	//==============================================================================
	/// 바뀌지 않는 한도 값 읽기. (GL 이름으로, 처음에 한 번 묻는다)
	/// - 0 은 컨텍스트를 잃어 답하지 못한 값이라 기억하지 않는다. (살아 있는 GL 의 한도에는 0 이 없다)
	///
	/// # 인자
	/// - `parameter`: GL 이름. (MAX_TEXTURE_SIZE 같은 것)
	///
	/// # 돌려줌
	/// 한도 값. 바뀌지 않는 한도가 아니면 None. (GL 에 묻지 않는다)
	//==============================================================================
	pub(crate) fn find_constant_parameter(&self, parameter: u32) -> Option<i32> {
		let parameter_index = CONSTANT_PARAMETER_LIST.iter().position(|constant_parameter| *constant_parameter == parameter)?;
		let constant_parameter = &self.constant_parameter_list[parameter_index];
		if let Some(value) = constant_parameter.get() {
			return Some(*value);
		}
		let value = unsafe { self.context.get_parameter_i32(parameter) };
		if value != 0 {
			let _ = constant_parameter.set(value);
		}
		Some(value)
	}

	//==============================================================================
	/// 바뀌지 않는 한도 값 읽기. (0 이상, 목록에 없는 이름은 GL 에 묻는다)
	//==============================================================================
	fn read_limit(&self, parameter: u32) -> u32 {
		self.find_constant_parameter(parameter).unwrap_or_else(|| unsafe { self.context.get_parameter_i32(parameter) }).max(0) as u32
	}

	//==============================================================================
	/// 이름에 그 글이 든 확장이 있는지. (앞머리 GL_KHR_, GL_ARB_, KHR_ 가 기기마다 다른 확장)
	//==============================================================================
	fn has_extension_containing(&self, name_part: &str) -> bool {
		self.context.supported_extensions().iter().any(|extension_name| extension_name.contains(name_part))
	}

	//==============================================================================
	/// 확장이 있는지.
	//==============================================================================
	fn has_extension(&self, extension_name: &str) -> bool {
		self.context.supported_extensions().contains(extension_name)
	}

	//==============================================================================
	/// 한도와 기능을 GL 에서 읽기.
	//==============================================================================
	fn read_limits(&self) -> DeviceLimits {
		let mut maximum_viewport_size = [0i32; 2];
		unsafe {
			self.context.get_parameter_i32_slice(glow::MAX_VIEWPORT_DIMS, &mut maximum_viewport_size);
		}
		let maximum_anisotropy = if self.has_extension_containing("texture_filter_anisotropic") {
			Some(unsafe { self.context.get_parameter_f32(glow::MAX_TEXTURE_MAX_ANISOTROPY_EXT) })
		}
		else {
			None
		};
		DeviceLimits {
			maximum_texture_size: self.read_limit(glow::MAX_TEXTURE_SIZE),
			maximum_cube_size: self.read_limit(glow::MAX_CUBE_MAP_TEXTURE_SIZE),
			maximum_array_layers: self.read_limit(glow::MAX_ARRAY_TEXTURE_LAYERS),
			maximum_volume_size: self.read_limit(glow::MAX_3D_TEXTURE_SIZE),
			maximum_viewport_size: maximum_viewport_size.map(|size| size.max(0) as u32),
			maximum_fragment_samplers: self.read_limit(glow::MAX_TEXTURE_IMAGE_UNITS),
			maximum_vertex_samplers: self.read_limit(glow::MAX_VERTEX_TEXTURE_IMAGE_UNITS),
			maximum_texture_units: self.read_limit(glow::MAX_COMBINED_TEXTURE_IMAGE_UNITS),
			maximum_color_attachments: self.read_limit(glow::MAX_COLOR_ATTACHMENTS),
			maximum_vertex_attributes: self.read_limit(glow::MAX_VERTEX_ATTRIBS),
			maximum_uniform_block_bytes: self.read_limit(glow::MAX_UNIFORM_BLOCK_SIZE),
			uniform_offset_alignment: self.read_limit(glow::UNIFORM_BUFFER_OFFSET_ALIGNMENT),
			maximum_sample_count: self.read_limit(glow::MAX_SAMPLES),
			maximum_anisotropy,
			// 데스크탑은 GL 3.3 코어라 늘 잰다. 웹은 확장이 있어야 한다.
			has_timer: cfg!(not(target_arch = "wasm32")) || self.has_extension("EXT_disjoint_timer_query_webgl2"),
			has_parallel_program_build: self.has_extension_containing("parallel_shader_compile"),
		}
	}

	//==============================================================================
	/// 데스크탑 GL 이 그 판 이상인지. (GL ES 와 웹은 거짓)
	//==============================================================================
	#[cfg(not(target_arch = "wasm32"))]
	fn is_desktop_version(&self, major: u32, minor: u32) -> bool {
		let version = self.context.version();
		!version.is_embedded && (version.major, version.minor) >= (major, minor)
	}

	//==============================================================================
	/// GL ES 3.0 이상인지. (네이티브의 GL ES)
	//==============================================================================
	#[cfg(not(target_arch = "wasm32"))]
	fn is_embedded_version(&self) -> bool {
		let version = self.context.version();
		version.is_embedded && version.major >= 3
	}

	//==============================================================================
	/// 판 버리기(glInvalidateFramebuffer)를 부를 수 있는지. (웹과 GL ES 3.0 은 늘, 데스크탑 GL 은 4.3 이나 GL_ARB_invalidate_subdata 가 있을 때)
	/// - glow 는 싣지 못한 GL 함수를 부르면 멈추므로 데스크탑 GL 3.3, 4.1 에서는 부르지 않는다.
	//==============================================================================
	pub(super) fn is_invalidate_framebuffer_supported(&self) -> bool {
		#[cfg(target_arch = "wasm32")]
		{
			true
		}
		#[cfg(not(target_arch = "wasm32"))]
		{
			self.is_embedded_version() || self.is_desktop_version(4, 3) || (!self.context.version().is_embedded && self.has_extension("GL_ARB_invalidate_subdata"))
		}
	}

	//==============================================================================
	/// 밉 단계의 저장소를 한 번에 잡을 수 있는지. (glTexStorage2D, WebGL2 와 GL ES 에 있고 데스크탑 GL 3.3 에는 없다)
	//==============================================================================
	pub(crate) fn is_texture_storage_supported(&self) -> bool {
		cfg!(target_arch = "wasm32") || self.context.version().is_embedded
	}

	//==============================================================================
	/// 포맷마다 받는 표본 수를 물을 수 있는지. (glow 는 싣지 못한 GL 함수를 부르면 멈추므로 먼저 본다)
	/// - glGetInternalformativ 는 GL 4.2, GL ES 3.0, GL_ARB_internalformat_query 에 있다.
	//==============================================================================
	#[cfg(not(target_arch = "wasm32"))]
	pub(crate) fn is_internal_format_query_supported(&self) -> bool {
		self.is_embedded_version() || self.is_desktop_version(4, 2) || (!self.context.version().is_embedded && self.has_extension("GL_ARB_internalformat_query"))
	}

	//==============================================================================
	/// 렌더버퍼 포맷 하나가 받는 표본 수. (GL 내부 형식으로, GL 이 준 차례)
	/// - 포맷마다 물을 수 없으면(GL 3.3) MAX_SAMPLES 까지의 2 의 거듭제곱을 받는 것으로 본다.
	///   그때는 GL 이 더 큰 수로 지을 수 있어, 지은 쪽이 RENDERBUFFER_SAMPLES 로 실제 수를 읽는다.
	//==============================================================================
	#[cfg(not(target_arch = "wasm32"))]
	pub(crate) fn read_sample_count_list(&self, internal_format: u32) -> Vec<u32> {
		if self.is_internal_format_query_supported() {
			let mut sample_count_count = [0i32];
			unsafe {
				self.context.get_internal_format_i32_slice(glow::RENDERBUFFER, internal_format, glow::NUM_SAMPLE_COUNTS, &mut sample_count_count);
			}
			if sample_count_count[0] > 0 {
				let mut sample_count_list = vec![0i32; sample_count_count[0] as usize];
				unsafe {
					self.context.get_internal_format_i32_slice(glow::RENDERBUFFER, internal_format, glow::SAMPLES, &mut sample_count_list);
				}
				return sample_count_list.into_iter().map(|sample_count| sample_count.max(0) as u32).collect();
			}
		}
		let maximum_sample_count = self.read_limit(glow::MAX_SAMPLES);
		let mut sample_count_list = Vec::new();
		let mut sample_count = 2;
		while sample_count < maximum_sample_count {
			sample_count_list.push(sample_count);
			sample_count *= 2;
		}
		if maximum_sample_count >= 2 {
			sample_count_list.push(maximum_sample_count);
		}
		sample_count_list
	}

	//==============================================================================
	/// 렌더버퍼 포맷 하나가 받는 표본 수. (원본 getInternalformatParameter(RENDERBUFFER, 포맷, SAMPLES), 큰 것부터, 못 읽으면 빈 목록)
	/// - WebGL2 는 NUM_SAMPLE_COUNTS 를 받지 않고 SAMPLES 로 Int32Array 를 돌려준다. glow 는 길이를 먼저 알아야 해서 플랫폼 층이 든 같은 컨텍스트로 바로 읽는다.
	//==============================================================================
	#[cfg(target_arch = "wasm32")]
	pub(crate) fn read_sample_count_list(&self, internal_format: u32) -> Vec<u32> {
		use wasm_bindgen::JsCast;
		let Some(context) = crate::platform::read_engine_gl_context() else {
			return Vec::new();
		};
		let Ok(value) = context.get_internalformat_parameter(glow::RENDERBUFFER, internal_format, glow::SAMPLES) else {
			return Vec::new();
		};
		match value.dyn_ref::<js_sys::Int32Array>() {
			Some(sample_count_array) => {
				sample_count_array.to_vec().into_iter().map(|sample_count| sample_count.max(0) as u32).collect()
			}
			None => {
				Vec::new()
			}
		}
	}

	//==============================================================================
	/// 압축 꼴의 갈래를 올릴 수 있는지. (웹은 원본과 같은 WebGL 확장, 데스크탑은 GL 판과 확장)
	/// - BC1 과 BC3 은 sRGB 형식까지 있어야 받는 것으로 친다. (같은 꼴을 색과 자료 둘 다에 쓸 수 있게) ASTC 는 LDR 프로필이 있어야 한다.
	/// - 데스크탑 GL 의 ETC2 는 받지 않는 것으로 친다. 드라이버가 받기는 해도 RGBA8 로 풀어 두어 메모리가 줄지 않는다. (WebGL 확장 명세도 이때는 확장을 알리지 않게 한다)
	//==============================================================================
	fn is_format_family_supported(&self, family: FormatFamily) -> bool {
		#[cfg(target_arch = "wasm32")]
		{
			match family {
				FormatFamily::S3tc => self.has_extension("WEBGL_compressed_texture_s3tc") && self.has_extension("WEBGL_compressed_texture_s3tc_srgb"),
				FormatFamily::Rgtc => self.has_extension("EXT_texture_compression_rgtc"),
				FormatFamily::Bptc => self.has_extension("EXT_texture_compression_bptc"),
				FormatFamily::Etc => self.has_extension("WEBGL_compressed_texture_etc"),
				FormatFamily::Astc => self.context.compressed_texture_astc_supports_ldr_profile(),
				FormatFamily::Uncompressed => true,
			}
		}
		#[cfg(not(target_arch = "wasm32"))]
		{
			match family {
				// 맥의 GL 은 sRGB 확장을 목록에 올리지 않지만 sRGB S3TC 를 받는다. (GL 4.1 에 직접 올려 확인)
				FormatFamily::S3tc => self.has_extension("GL_EXT_texture_compression_s3tc") && (cfg!(target_os = "macos") || self.has_extension("GL_EXT_texture_sRGB") || self.has_extension("GL_EXT_texture_compression_s3tc_srgb")),
				FormatFamily::Rgtc => self.is_desktop_version(3, 0) || self.has_extension("GL_EXT_texture_compression_rgtc"),
				FormatFamily::Bptc => self.is_desktop_version(4, 2) || self.has_extension("GL_ARB_texture_compression_bptc") || self.has_extension("GL_EXT_texture_compression_bptc"),
				FormatFamily::Etc => self.is_embedded_version(),
				FormatFamily::Astc => self.has_extension("GL_KHR_texture_compression_astc_ldr"),
				FormatFamily::Uncompressed => true,
			}
		}
	}

	//==============================================================================
	/// 1 x 1 반 정밀도 실수 텍스처를 붙인 프레임버퍼가 완성되는지. (그릴 수 있는지 실제로 지어 본다)
	/// - 유닛의 텍스처와 그리기, 읽기 프레임버퍼 묶음을 GL 에서 읽어 두었다가 그대로 되돌린다.
	//==============================================================================
	fn probe_half_float_target(&self, internal_format: u32, pixel_format: u32) -> bool {
		let context = &self.context;
		unsafe {
			let previous_texture = if is_gl_binding_present(glow::TEXTURE_BINDING_2D) { context.get_parameter_texture(glow::TEXTURE_BINDING_2D) } else { None };
			let previous_draw_framebuffer = if is_gl_binding_present(glow::DRAW_FRAMEBUFFER_BINDING) { context.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING) } else { None };
			let previous_read_framebuffer = if is_gl_binding_present(glow::READ_FRAMEBUFFER_BINDING) { context.get_parameter_framebuffer(glow::READ_FRAMEBUFFER_BINDING) } else { None };
			let Ok(test_texture) = context.create_texture() else {
				return false;
			};
			let Ok(test_framebuffer) = context.create_framebuffer() else {
				context.delete_texture(test_texture);
				return false;
			};
			context.bind_texture(glow::TEXTURE_2D, Some(test_texture));
			context.tex_image_2d(glow::TEXTURE_2D, 0, internal_format as i32, 1, 1, 0, pixel_format, glow::HALF_FLOAT, glow::PixelUnpackData::Slice(None));
			context.bind_framebuffer(glow::FRAMEBUFFER, Some(test_framebuffer));
			context.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(test_texture), 0);
			let is_complete = context.check_framebuffer_status(glow::FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE;
			context.bind_framebuffer(glow::DRAW_FRAMEBUFFER, previous_draw_framebuffer);
			context.bind_framebuffer(glow::READ_FRAMEBUFFER, previous_read_framebuffer);
			context.bind_texture(glow::TEXTURE_2D, previous_texture);
			context.delete_framebuffer(test_framebuffer);
			context.delete_texture(test_texture);
			is_complete
		}
	}

	//==============================================================================
	/// 24 비트 깊이 텍스처를 견주며 선형으로 거르는지. (데스크탑은 늘 거른다, 웹은 32 비트 실수를 거르는 GPU 면 깊이도 거르고, 아니면 그려 본다)
	//==============================================================================
	fn is_precise_depth_filterable(&self) -> bool {
		#[cfg(target_arch = "wasm32")]
		{
			self.has_extension("OES_texture_float_linear") || web::is_depth_filter_probed()
		}
		#[cfg(not(target_arch = "wasm32"))]
		{
			true
		}
	}

	//==============================================================================
	/// 32 비트 실수 텍스처를 선형으로 거르는지. (데스크탑 GL 3.3 은 늘 거른다)
	//==============================================================================
	fn is_float_filterable(&self) -> bool {
		#[cfg(target_arch = "wasm32")]
		{
			self.has_extension("OES_texture_float_linear")
		}
		#[cfg(not(target_arch = "wasm32"))]
		{
			!self.context.version().is_embedded || self.has_extension("GL_OES_texture_float_linear")
		}
	}

	//==============================================================================
	/// 32 비트 실수 판에 그리고 섞을 수 있는지. (그리기, 섞기, 데스크탑 GL 3.3 은 늘 된다)
	//==============================================================================
	fn read_float_target_support(&self) -> (bool, bool) {
		#[cfg(target_arch = "wasm32")]
		let (target_extension_name, blend_extension_name, is_core) = ("EXT_color_buffer_float", "EXT_float_blend", false);
		#[cfg(not(target_arch = "wasm32"))]
		let (target_extension_name, blend_extension_name, is_core) = ("GL_EXT_color_buffer_float", "GL_EXT_float_blend", !self.context.version().is_embedded);
		let is_render_target = is_core || self.has_extension(target_extension_name);
		(is_render_target, is_render_target && (is_core || self.has_extension(blend_extension_name)))
	}

	//==============================================================================
	/// 형식 하나로 할 수 있는 일을 GL 에서 읽기.
	/// - 정수와 8 비트 색, 깊이 형식은 GL 3.3 과 WebGL2 가 늘 받는 것이라 묻지 않는다. 실수 판과 압축 꼴, 깊이 거르기만 기기에 묻는다.
	//==============================================================================
	fn read_format_support_from_gl(&self, format: TextureFormat) -> FormatSupport {
		let mut format_support = match format {
			TextureFormat::R8Uint | TextureFormat::Rg16Uint | TextureFormat::Rgba16Uint => {
				// 정수는 거르지도 섞지도 못한다. 멀티샘플은 GL ES 3.0 이 받지 않아 데스크탑에서도 빈 목록으로 둔다.
				return FormatSupport { is_sampled: true, is_render_target: true, ..FormatSupport::default() };
			}
			TextureFormat::Compressed(compressed_format, color_space) => {
				let is_sampled = self.is_format_family_supported(compressed_format.read_family()) && (color_space == ColorSpace::Gamma || compressed_format.has_color_format());
				return FormatSupport { is_sampled, is_filtered: is_sampled, ..FormatSupport::default() };
			}
			TextureFormat::R8Unorm | TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb | TextureFormat::Rgb8Unorm | TextureFormat::Rgb10A2Unorm => {
				FormatSupport { is_sampled: true, is_filtered: true, is_render_target: true, is_blended: true, ..FormatSupport::default() }
			}
			TextureFormat::Rgba16Float => {
				// 웹은 확장이 있어야 그릴 수 있다. 없으면 지어 보지 않는다.
				let is_probed = cfg!(not(target_arch = "wasm32")) || self.has_extension("EXT_color_buffer_float") || self.has_extension("EXT_color_buffer_half_float");
				let is_render_target = is_probed && self.probe_half_float_target(glow::RGBA16F, glow::RGBA);
				FormatSupport { is_sampled: true, is_filtered: true, is_render_target, is_blended: is_render_target, ..FormatSupport::default() }
			}
			TextureFormat::Rgb16Float => {
				// 웹에서 세 채널 실수 판을 받게 하는 것은 EXT_color_buffer_half_float 뿐이다.
				let is_probed = cfg!(not(target_arch = "wasm32")) || self.has_extension("EXT_color_buffer_half_float");
				let is_render_target = is_probed && self.probe_half_float_target(glow::RGB16F, glow::RGB);
				FormatSupport { is_sampled: true, is_filtered: true, is_render_target, is_blended: is_render_target, ..FormatSupport::default() }
			}
			TextureFormat::Rgb32Float => {
				// 올리는 바이트의 형식으로만 쓴다.
				return FormatSupport::default();
			}
			TextureFormat::Rgba32Float => {
				let (is_render_target, is_blended) = self.read_float_target_support();
				FormatSupport { is_sampled: true, is_filtered: self.is_float_filterable(), is_render_target, is_blended, ..FormatSupport::default() }
			}
			TextureFormat::Depth16 | TextureFormat::Depth24 | TextureFormat::Depth24Stencil8 => {
				// GL ES 3.0 과 WebGL2 는 견주지 않는 깊이를 거르지 않는다. 스텐실이 붙은 24 비트는 따로 그려 보지 않고 24 비트와 같은 것으로 본다.
				let is_filtered = cfg!(not(target_arch = "wasm32")) && !self.context.version().is_embedded;
				let is_compare_filtered = format == TextureFormat::Depth16 || self.is_precise_depth_filterable();
				FormatSupport { is_sampled: true, is_filtered, is_compare_filtered, is_render_target: true, ..FormatSupport::default() }
			}
		};
		if format_support.is_render_target {
			if let Some(internal_format) = find_internal_format(format) {
				format_support.sample_counts = self.read_sample_count_list(internal_format);
			}
		}
		format_support
	}

	//==============================================================================
	/// 형식의 기억 빌리기. (앞서 컨텍스트를 잃었으면 비운다)
	//==============================================================================
	fn borrow_format_support_cache(&self, loss_count: u32) -> MutexGuard<'_, FormatSupportCache> {
		let mut format_support_cache = self.format_support_cache.lock().unwrap_or_else(PoisonError::into_inner);
		if format_support_cache.loss_count != loss_count {
			format_support_cache.loss_count = loss_count;
			format_support_cache.support_table.clear();
		}
		format_support_cache
	}

	//==============================================================================
	/// 텍스처의 기억 빌리기. (앞서 컨텍스트를 잃었으면 비운다)
	//==============================================================================
	fn borrow_texture_table(&self) -> MutexGuard<'_, GlTextureTable> {
		let mut texture_table = self.texture_table.lock().unwrap_or_else(PoisonError::into_inner);
		let loss_count = read_context_loss().1;
		if texture_table.loss_count != loss_count {
			texture_table.loss_count = loss_count;
			texture_table.record_table.clear();
		}
		texture_table
	}

	//==============================================================================
	/// 텍스처 하나의 기억 읽기. (장치가 모르는 텍스처면 2D 한 장)
	//==============================================================================
	fn read_texture_record(&self, texture: TextureHandle) -> GlTextureRecord {
		self.borrow_texture_table().record_table.get(&texture).copied().unwrap_or(GlTextureRecord::UNKNOWN)
	}

	//==============================================================================
	/// 텍스처를 묶는 GL 대상. (앞단이 상태 캐시에 묶음을 알릴 때)
	//==============================================================================
	pub(crate) fn read_texture_target(&self, texture: TextureHandle) -> u32 {
		self.read_texture_record(texture).target
	}

	//==============================================================================
	/// 앞서 올리느라 바꾼 UNPACK_ALIGNMENT 꺼내기. (앞단이 상태 캐시에 알린다, 바꾸지 않았으면 None)
	//==============================================================================
	pub(crate) fn take_changed_unpack_alignment(&self) -> Option<i32> {
		match self.changed_unpack_alignment.swap(0, Ordering::Relaxed) {
			0 => None,
			alignment => Some(alignment),
		}
	}

	//==============================================================================
	/// 빈틈없는 행을 그대로 읽게 행 맞춤 바꾸기.
	/// - 엔진은 UNPACK_ALIGNMENT 를 1 이나 4 로만 둔다. 행의 바이트가 4 의 배수면 어느 쪽이든 같아 부르는 쪽이 정한 값을 그대로 쓴다.
	//==============================================================================
	unsafe fn prepare_unpack_alignment(&self, format: TextureFormat, width: u32, row_count: usize) {
		if matches!(format, TextureFormat::Compressed(_, _)) || row_count <= 1 || format.compute_row_byte_count(width).is_multiple_of(4) {
			return;
		}
		unsafe {
			self.context.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
		}
		self.changed_unpack_alignment.store(1, Ordering::Relaxed);
	}

	//==============================================================================
	/// 묶인 텍스처의 한 장에 크기와 형식을 정하고 바이트 올리기. (glTexImage, bytes 가 None 이면 자리만 잡는다)
	///
	/// # 인자
	/// - `image_target`: 장의 대상. (큐브는 면)
	/// - `level`: 밉 단계.
	/// - `format`: 텍스처의 형식.
	/// - `size`: 그 단계의 가로와 세로.
	/// - `depth`: 층 수나 깊이. (2D 와 큐브의 면은 None)
	/// - `data`: 바이트의 형식과 바이트.
	//==============================================================================
	unsafe fn define_image(&self, image_target: u32, level: u32, format: TextureFormat, size: [u32; 2], depth: Option<u32>, data: Option<(TextureFormat, &[u8])>) {
		let context = &self.context;
		let internal_format = read_internal_format(format) as i32;
		let level = level as i32;
		let [width, height] = size.map(|length| length as i32);
		unsafe {
			if let (TextureFormat::Compressed(_, _), Some((_, bytes))) = (format, data) {
				match depth {
					Some(depth) => {
						context.compressed_tex_image_3d(image_target, level, internal_format, width, height, depth as i32, 0, bytes.len() as i32, bytes);
					}
					None => {
						context.compressed_tex_image_2d(image_target, level, internal_format, width, height, 0, bytes.len() as i32, bytes);
					}
				}
				return;
			}
			let data_format = data.map_or(format, |(data_format, _)| data_format);
			let (pixel_format, pixel_type) = read_pixel_format(data_format);
			if data.is_some() {
				self.prepare_unpack_alignment(data_format, size[0], size[1] as usize * depth.unwrap_or(1) as usize);
			}
			let pixels = glow::PixelUnpackData::Slice(data.map(|(_, bytes)| bytes));
			match depth {
				Some(depth) => {
					context.tex_image_3d(image_target, level, internal_format, width, height, depth as i32, 0, pixel_format, pixel_type, pixels);
				}
				None => {
					context.tex_image_2d(image_target, level, internal_format, width, height, 0, pixel_format, pixel_type, pixels);
				}
			}
		}
	}

	//==============================================================================
	/// 묶인 텍스처의 한 장의 네모에 빈틈없는 바이트 쓰기. (glTexSubImage)
	///
	/// # 인자
	/// - `image_target`: 장의 대상. (큐브는 면)
	/// - `region`: 네모. (단계, 층, 자리, 크기)
	/// - `depth`: 이어서 쓸 층 수. (2D 와 큐브의 면은 None)
	/// - `format`: 바이트의 형식.
	/// - `bytes`: 바이트.
	//==============================================================================
	unsafe fn write_image(&self, image_target: u32, region: &TextureRegion, depth: Option<u32>, format: TextureFormat, bytes: &[u8]) {
		let context = &self.context;
		let level = region.level as i32;
		let [left, bottom] = region.origin.map(|length| length as i32);
		let [width, height] = region.size.map(|length| length as i32);
		unsafe {
			if matches!(format, TextureFormat::Compressed(_, _)) {
				let pixels = glow::CompressedPixelUnpackData::Slice(bytes);
				match depth {
					Some(depth) => {
						context.compressed_tex_sub_image_3d(image_target, level, left, bottom, region.layer as i32, width, height, depth as i32, read_internal_format(format), pixels);
					}
					None => {
						context.compressed_tex_sub_image_2d(image_target, level, left, bottom, width, height, read_internal_format(format), pixels);
					}
				}
				return;
			}
			let (pixel_format, pixel_type) = read_pixel_format(format);
			self.prepare_unpack_alignment(format, region.size[0], region.size[1] as usize * depth.unwrap_or(1) as usize);
			let pixels = glow::PixelUnpackData::Slice(Some(bytes));
			match depth {
				Some(depth) => {
					context.tex_sub_image_3d(image_target, level, left, bottom, region.layer as i32, width, height, depth as i32, pixel_format, pixel_type, pixels);
				}
				None => {
					context.tex_sub_image_2d(image_target, level, left, bottom, width, height, pixel_format, pixel_type, pixels);
				}
			}
		}
	}

	//==============================================================================
	/// 묶인 텍스처의 저장소를 잡고 처음 바이트 올리기.
	/// - 굳히는 저장소는 glTexStorage 로 한 번에 잡는다. (압축 형식의 빈 단계를 잡는 GL ES 와 WebGL2 의 하나뿐인 길)
	///   없는 GL 3.3 은 단계마다 빈 glTexImage 로 잡는다. (압축 내부 형식도 받는다)
	//==============================================================================
	unsafe fn define_storage(&self, descriptor: &TextureDescriptor) {
		let is_storage_allocated = descriptor.is_storage_immutable && self.is_texture_storage_supported();
		if is_storage_allocated {
			let target = read_shape_target(descriptor.shape);
			let internal_format = read_internal_format(descriptor.format);
			let level_count = descriptor.level_count.max(1) as i32;
			let [width, height] = descriptor.size.map(|length| length as i32);
			unsafe {
				match list_level_images(descriptor.shape, 0).1 {
					Some(depth) => {
						self.context.tex_storage_3d(target, level_count, internal_format, width, height, depth as i32);
					}
					None => {
						self.context.tex_storage_2d(target, level_count, internal_format, width, height);
					}
				}
			}
		}
		let mut image_index = 0;
		for level in 0..read_defined_level_count(descriptor) {
			let (image_target_range, depth) = list_level_images(descriptor.shape, level);
			let size = read_level_size(descriptor.size, level);
			for image_target in image_target_range {
				let data = descriptor.initial_data.and_then(|initial_data| initial_data.image_list.get(image_index).map(|image_bytes| (initial_data.format, *image_bytes)));
				image_index += 1;
				unsafe {
					if !is_storage_allocated {
						self.define_image(image_target, level, descriptor.format, size, depth, data);
					}
					else if let Some((data_format, image_bytes)) = data {
						self.write_image(image_target, &TextureRegion { level, layer: 0, origin: [0, 0], size }, depth, data_format, image_bytes);
					}
				}
			}
		}
	}

	//==============================================================================
	/// 텍스처의 이름을 받아 묶고, 저장소를 잡고, 샘플러를 걸고 기억하기. (묶은 채 둔다)
	///
	/// # 인자
	/// - `descriptor`: 지을 텍스처.
	/// - `define_storage`: 묶인 텍스처의 저장소를 잡고 처음 바이트를 올리는 것.
	///
	/// # 돌려줌
	/// 지은 텍스처. GL 이 이름을 주지 않으면 까닭.
	//==============================================================================
	fn create_texture_with(&self, descriptor: &TextureDescriptor, define_storage: impl FnOnce()) -> Result<TextureHandle, String> {
		let context = &self.context;
		let target = read_shape_target(descriptor.shape);
		// 단계마다 따로 잡은 저장소는 GL 이 마지막 단계를 몰라, 읽을 끝을 알려야 온전한 텍스처가 된다.
		let is_storage_emulated = descriptor.is_storage_immutable && !self.is_texture_storage_supported();
		let last_level = if is_storage_emulated { descriptor.level_count.max(1) as i32 - 1 } else { INITIAL_MAXIMUM_LEVEL };
		let texture = unsafe { context.create_texture() }?;
		unsafe {
			context.bind_texture(target, Some(texture));
		}
		self.note_binding_changed(glpass::CHANGED_TEXTURE);
		define_storage();
		self.apply_texture_parameters(target, &list_sampler_parameters(&descriptor.sampler, last_level), Some(&INITIAL_SAMPLER_PARAMETER_LIST));
		if descriptor.sampler.maximum_anisotropy > 1.0 {
			self.apply_anisotropy(target, descriptor.sampler.maximum_anisotropy);
		}
		self.apply_lod_range(target, descriptor.sampler.lod_range, SamplerDescriptor::ALL_LODS);
		self.borrow_texture_table().record_table.insert(texture, GlTextureRecord { target, sampler: Some(descriptor.sampler), last_level, format: Some(descriptor.format) });
		Ok(texture)
	}

	//==============================================================================
	/// 묶인 텍스처에 샘플러 값 걸기. (앞의 값과 다른 것만, 앞의 값을 모르면 모두)
	///
	/// # 인자
	/// - `target`: 묶인 대상. (깊이 방향 감싸기는 큐브와 3D 만 건다)
	/// - `parameter_list`: 걸 값. (list_sampler_parameters)
	/// - `previous_parameter_list`: 지금 걸린 값. (모르면 None)
	//==============================================================================
	fn apply_texture_parameters(&self, target: u32, parameter_list: &[(u32, i32); 9], previous_parameter_list: Option<&[(u32, i32); 9]>) {
		let has_depth_wrap = matches!(target, glow::TEXTURE_CUBE_MAP | glow::TEXTURE_3D);
		for (parameter_index, (parameter, value)) in parameter_list.iter().enumerate() {
			let is_changed = previous_parameter_list.is_none_or(|previous_parameter_list| previous_parameter_list[parameter_index].1 != *value);
			if is_changed && (has_depth_wrap || *parameter != glow::TEXTURE_WRAP_R) {
				unsafe {
					self.context.tex_parameter_i32(target, *parameter, *value);
				}
			}
		}
	}

	//==============================================================================
	/// 묶인 텍스처에 이방성 걸기. (1 과 기기 한도 사이로 자르고, 이방성이 없는 기기면 하지 않는다)
	//==============================================================================
	fn apply_anisotropy(&self, target: u32, anisotropy: f32) {
		if let Some(maximum_anisotropy) = self.get_limits().maximum_anisotropy {
			unsafe {
				self.context.tex_parameter_f32(target, glow::TEXTURE_MAX_ANISOTROPY_EXT, anisotropy.min(maximum_anisotropy).max(1.0));
			}
		}
	}

	//==============================================================================
	/// 묶인 텍스처에 밉 단계를 자르는 값 걸기. (앞의 값과 다른 것만, 앞의 값을 모르는 텍스처는 처음 값이라고 본다)
	//==============================================================================
	fn apply_lod_range(&self, target: u32, lod_range: [f32; 2], previous_lod_range: [f32; 2]) {
		for (parameter, (value, previous_value)) in [glow::TEXTURE_MIN_LOD, glow::TEXTURE_MAX_LOD].into_iter().zip(lod_range.into_iter().zip(previous_lod_range)) {
			if value != previous_value {
				unsafe {
					self.context.tex_parameter_f32(target, parameter, value);
				}
			}
		}
	}

	//==============================================================================
	/// 지금 묶인 TEXTURE_2D 에 저장소와 바이트를 새로 정하기. (게임이 GL 로 짓고 묶은 텍스처, GL 에만 있는 길)
	/// - 샘플러는 읽을 단계의 끝(TEXTURE_MAX_LEVEL)만 건다. 거르기와 감싸기는 게임이 건다.
	///
	/// # 인자
	/// - `descriptor`: 저장소와 바이트. (꼴은 2D 한 장)
	///
	/// # 돌려줌
	/// 바이트가 모자라거나 없는 형식이면 까닭.
	//==============================================================================
	pub(crate) fn define_bound_texture(&self, descriptor: &TextureDescriptor) -> Result<(), String> {
		check_texture_descriptor(descriptor)?;
		unsafe {
			if descriptor.sampler.level_range[1] != u8::MAX {
				self.context.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAX_LEVEL, descriptor.sampler.level_range[1] as i32);
			}
			self.define_storage(descriptor);
		}
		Ok(())
	}

	//==============================================================================
	/// 브라우저가 푼 ImageBitmap 으로 2D 텍스처 짓기. (바이트로 풀지 않는다, 웹의 GL 에만 있는 길)
	///
	/// # 인자
	/// - `descriptor`: 지을 텍스처. (크기는 그림의 크기, 처음 바이트는 보지 않는다)
	/// - `image_bitmap`: 그림.
	///
	/// # 돌려줌
	/// 지은 텍스처. GL 이 이름을 주지 않으면 까닭.
	//==============================================================================
	#[cfg(target_arch = "wasm32")]
	pub(crate) fn create_texture_from_image_bitmap(&self, descriptor: &TextureDescriptor, image_bitmap: &web_sys::ImageBitmap) -> Result<TextureHandle, String> {
		let (pixel_format, pixel_type) = read_pixel_format(descriptor.format);
		self.create_texture_with(descriptor, || unsafe {
			self.context.tex_image_2d_with_image_bitmap(glow::TEXTURE_2D, 0, read_internal_format(descriptor.format) as i32, pixel_format, pixel_type, image_bitmap);
		})
	}

	//==============================================================================
	/// 그림 요소로 2D 텍스처 짓기. (바이트로 풀지 않는다, 웹의 GL 에만 있는 길)
	/// - 박힌 색 프로필은 바꾸지 않는다. (ImageBitmap 의 colorSpaceConversion none 과 같게, 알파 곱하기와 뒤집기는 엔진이 켜지 않는 처음 값이 거짓이다)
	///
	/// # 인자
	/// - `descriptor`: 지을 텍스처. (크기는 그림의 크기, 처음 바이트는 보지 않는다)
	/// - `image_element`: 다 받은 그림 요소.
	///
	/// # 돌려줌
	/// 지은 텍스처. GL 이 이름을 주지 않으면 까닭.
	//==============================================================================
	#[cfg(target_arch = "wasm32")]
	pub(crate) fn create_texture_from_image_element(&self, descriptor: &TextureDescriptor, image_element: &web_sys::HtmlImageElement) -> Result<TextureHandle, String> {
		let (pixel_format, pixel_type) = read_pixel_format(descriptor.format);
		self.create_texture_with(descriptor, || unsafe {
			self.context.pixel_store_i32(UNPACK_COLORSPACE_CONVERSION_WEBGL, 0);
			self.context.tex_image_2d_with_html_image(glow::TEXTURE_2D, 0, read_internal_format(descriptor.format) as i32, pixel_format, pixel_type, image_element);
			self.context.pixel_store_i32(UNPACK_COLORSPACE_CONVERSION_WEBGL, BROWSER_DEFAULT_WEBGL);
		})
	}

	//==============================================================================
	/// ImageBitmap 의 줄 띠를 2D 텍스처의 같은 줄에 쓰기. (바이트로 풀지 않는다, 웹의 GL 에만 있는 길)
	/// - 그림 안의 띠는 UNPACK_SKIP_ROWS 로 고르고 되돌린다. (WebGL2)
	///
	/// # 인자
	/// - `texture`: 텍스처.
	/// - `region`: 띠. (왼쪽은 0, 아래는 그림의 첫 줄부터 센 줄)
	/// - `format`: 텍스처의 형식.
	/// - `image_bitmap`: 그림.
	//==============================================================================
	#[cfg(target_arch = "wasm32")]
	pub(crate) fn write_texture_from_image_bitmap(&self, texture: TextureHandle, region: &TextureRegion, format: TextureFormat, image_bitmap: &web_sys::ImageBitmap) {
		let context = &self.context;
		let (pixel_format, pixel_type) = read_pixel_format(format);
		let [left, bottom] = region.origin.map(|length| length as i32);
		let [width, height] = region.size.map(|length| length as i32);
		self.note_binding_changed(glpass::CHANGED_TEXTURE);
		unsafe {
			context.bind_texture(glow::TEXTURE_2D, Some(texture));
			let skip_row_count = context.get_parameter_i32(glow::UNPACK_SKIP_ROWS);
			context.pixel_store_i32(glow::UNPACK_SKIP_ROWS, bottom);
			context.tex_sub_image_2d_with_image_bitmap_and_width_and_height(glow::TEXTURE_2D, region.level as i32, left, bottom, width, height, pixel_format, pixel_type, image_bitmap);
			context.pixel_store_i32(glow::UNPACK_SKIP_ROWS, skip_row_count);
		}
	}

	//==============================================================================
	/// 새 버퍼 기억하기. (앞서 컨텍스트를 잃었으면 사라진 버퍼의 기억을 비운다)
	//==============================================================================
	fn remember_buffer(&self, buffer: BufferHandle, record: GlBufferRecord) {
		let mut buffer_table = self.buffer_table.lock().unwrap_or_else(PoisonError::into_inner);
		let loss_count = read_context_loss().1;
		if buffer_table.loss_count != loss_count {
			buffer_table.loss_count = loss_count;
			buffer_table.record_table.clear();
		}
		buffer_table.record_table.insert(buffer, record);
	}

	//==============================================================================
	/// 정점 묶음의 기억 빌리기. (앞서 컨텍스트를 잃었으면 묶음마다의 기억을 비운다)
	//==============================================================================
	fn borrow_vertex_input_table(&self) -> MutexGuard<'_, GlVertexInputTable> {
		let mut vertex_input_table = self.vertex_input_table.lock().unwrap_or_else(PoisonError::into_inner);
		let loss_count = read_context_loss().1;
		if vertex_input_table.loss_count != loss_count {
			vertex_input_table.loss_count = loss_count;
			vertex_input_table.layout_number_table.clear();
			vertex_input_table.index_format_table.clear();
			vertex_input_table.index_work_vertex_array = None;
		}
		vertex_input_table
	}

	//==============================================================================
	/// 버퍼 하나의 기억 읽기. (장치가 모르는 버퍼면 자주 고치는 정점 버퍼, 쓸 때마다 부르므로 잃은 수는 보지 않는다. 사라진 버퍼의 기억은 다음에 지을 때 비운다)
	//==============================================================================
	#[inline]
	fn read_buffer_record(&self, buffer: BufferHandle) -> GlBufferRecord {
		self.buffer_table.lock().unwrap_or_else(PoisonError::into_inner).record_table.get(&buffer).copied().unwrap_or(GlBufferRecord::UNKNOWN)
	}

	//==============================================================================
	/// 바이트를 올리거나 읽으려고 버퍼 묶기. (색인 버퍼는 묶여 있던 버텍스 어레이의 색인을 바꾸지 않게 장치만 쓰는 버텍스 어레이에 묶는다)
	/// - 버텍스 어레이를 풀고 묶지 않는 까닭: GL 3.3 코어는 버텍스 어레이 없이 색인 버퍼를 묶는 것을 정하지 않았고, WebGL 은 게임이 기본 버텍스 어레이에 묶어 둔 색인을 바꾼다.
	//==============================================================================
	unsafe fn bind_buffer(&self, target: u32, buffer: BufferHandle) {
		unsafe {
			if target == glow::ELEMENT_ARRAY_BUFFER {
				self.note_binding_changed(glpass::CHANGED_VERTEX_INPUT);
				let mut vertex_input_table = self.borrow_vertex_input_table();
				if vertex_input_table.index_work_vertex_array.is_none() {
					vertex_input_table.index_work_vertex_array = self.context.create_vertex_array().ok();
				}
				self.context.bind_vertex_array(vertex_input_table.index_work_vertex_array);
			}
			self.context.bind_buffer(target, Some(buffer));
		}
	}

	//==============================================================================
	/// 색인 버퍼면 색인 묶음과 버텍스 어레이 풀기. (그 밖의 대상은 묶은 채 둔다, 색인을 묶은 채 두면 지운 버퍼의 메모리가 그 버텍스 어레이에 남는다)
	//==============================================================================
	unsafe fn release_index_buffer(&self, target: u32) {
		if target == glow::ELEMENT_ARRAY_BUFFER {
			unsafe {
				self.context.bind_buffer(target, None);
				self.context.bind_vertex_array(None);
			}
		}
	}

	//==============================================================================
	/// 버퍼의 한 자리에 바이트 쓰기. (이미 묶여 있으면 다시 묶지 않는 꼴, 묶였는지는 부르는 쪽이 답한다)
	///
	/// # 인자
	/// - `buffer`: 버퍼.
	/// - `byte_offset`: 쓸 자리. (is_rest_discarded 면 0)
	/// - `bytes`: 바이트.
	/// - `is_rest_discarded`: 앞의 내용을 버리고 새 저장소를 잡는지.
	/// - `is_bound`: 받은 GL 대상에 이 버퍼가 이미 묶여 있는지 답하는 것. (모르면 false)
	///
	/// # 돌려줌
	/// 이 함수가 버퍼를 묶은 GL 대상. 이미 묶여 있어 묶지 않았으면 None.
	//==============================================================================
	#[inline]
	pub(crate) fn write_buffer_with(&self, buffer: BufferHandle, byte_offset: usize, bytes: &[u8], is_rest_discarded: bool, is_bound: impl FnOnce(u32) -> bool) -> Option<u32> {
		assert!(!is_rest_discarded || byte_offset == 0, "GraphicsDevice::write_buffer: 나머지를 버리는 쓰기는 버퍼의 처음부터 합니다. (받은 자리 {} 바이트)", byte_offset);
		let record = self.read_buffer_record(buffer);
		let is_binding_needed = record.target == glow::ELEMENT_ARRAY_BUFFER || !is_bound(record.target);
		unsafe {
			if is_binding_needed {
				self.bind_buffer(record.target, buffer);
			}
			if is_rest_discarded {
				self.context.buffer_data_u8_slice(record.target, bytes, record.usage);
			}
			else {
				self.context.buffer_sub_data_u8_slice(record.target, byte_offset as i32, bytes);
			}
			self.release_index_buffer(record.target);
		}
		is_binding_needed.then_some(record.target)
	}

	//==============================================================================
	/// 버퍼를 묶는 GL 대상. (앞단이 상태 캐시에 묶음을 알릴 때)
	//==============================================================================
	pub(crate) fn read_buffer_target(&self, buffer: BufferHandle) -> u32 {
		self.read_buffer_record(buffer).target
	}

	//==============================================================================
	/// 묶인 버텍스 어레이의 속성 하나를 묶인 정점 버퍼에서 읽게 걸기.
	//==============================================================================
	unsafe fn attach_attribute(&self, attribute: &VertexAttribute, stride: u32, buffer_offset: usize) {
		let context = &self.context;
		let location = attribute.location;
		let stride = stride as i32;
		let offset = (buffer_offset + attribute.offset as usize) as i32;
		unsafe {
			match attribute.format {
				VertexFormat::Float1 => context.vertex_attrib_pointer_f32(location, 1, glow::FLOAT, false, stride, offset),
				VertexFormat::Float2 => context.vertex_attrib_pointer_f32(location, 2, glow::FLOAT, false, stride, offset),
				VertexFormat::Float3 => context.vertex_attrib_pointer_f32(location, 3, glow::FLOAT, false, stride, offset),
				VertexFormat::Float4 => context.vertex_attrib_pointer_f32(location, 4, glow::FLOAT, false, stride, offset),
				VertexFormat::Uint16x4 => context.vertex_attrib_pointer_i32(location, 4, glow::UNSIGNED_SHORT, stride, offset),
				VertexFormat::Uscaled16x4 => context.vertex_attrib_pointer_f32(location, 4, glow::UNSIGNED_SHORT, false, stride, offset),
				VertexFormat::Unorm8x4 => context.vertex_attrib_pointer_f32(location, 4, glow::UNSIGNED_BYTE, true, stride, offset),
			}
		}
	}

	//==============================================================================
	/// 묶인 버텍스 어레이에 서술자의 정점 버퍼와 속성 붙이기. (is_divisor_reset 면 정점마다 읽는 속성의 나눗수도 0 으로 건다, 새로 지은 버텍스 어레이는 처음부터 0 이다)
	//==============================================================================
	unsafe fn attach_vertex_buffers(&self, descriptor: &VertexInputDescriptor, is_divisor_reset: bool) {
		for (buffer_slot, (layout, (buffer, buffer_offset))) in descriptor.layouts.iter().zip(descriptor.buffers).enumerate() {
			unsafe {
				self.context.bind_buffer(glow::ARRAY_BUFFER, Some(*buffer));
				for attribute in descriptor.attributes.iter().filter(|attribute| attribute.buffer_slot as usize == buffer_slot) {
					self.context.enable_vertex_attrib_array(attribute.location);
					self.attach_attribute(attribute, layout.stride, *buffer_offset);
					if layout.is_per_instance || is_divisor_reset {
						self.context.vertex_attrib_divisor(attribute.location, layout.is_per_instance as u32);
					}
				}
			}
		}
	}

	//==============================================================================
	/// 지금 묶인 버텍스 어레이의 속성 하나를 버퍼에서 읽게 하기. (게임이 GL 로 짓고 묶은 버텍스 어레이, GL 에만 있는 길, 버퍼를 ARRAY_BUFFER 에 묶은 채 둔다)
	///
	/// # 인자
	/// - `location`: 속성 자리.
	/// - `buffer`: 빈틈없이 이어 담은 정점 버퍼.
	/// - `component_count`: 정점마다의 성분 수. (1 ~ 4)
	/// - `is_integer`: 실수(f32)가 아니라 셰이더가 정수로 읽는 u16 인지.
	//==============================================================================
	pub(crate) fn attach_bound_attribute(&self, location: u32, buffer: BufferHandle, component_count: i32, is_integer: bool) {
		let context = &self.context;
		unsafe {
			context.bind_buffer(glow::ARRAY_BUFFER, Some(buffer));
			context.enable_vertex_attrib_array(location);
			if is_integer {
				context.vertex_attrib_pointer_i32(location, component_count, glow::UNSIGNED_SHORT, 0, 0);
			}
			else {
				context.vertex_attrib_pointer_f32(location, component_count, glow::FLOAT, false, 0, 0);
			}
		}
	}

	//==============================================================================
	/// 표면과 렌더 판의 기억 빌리기. (앞서 컨텍스트를 잃었으면 비운다)
	//==============================================================================
	fn borrow_render_target_table(&self) -> MutexGuard<'_, GlRenderTargetTable> {
		let mut render_target_table = self.render_target_table.lock().unwrap_or_else(PoisonError::into_inner);
		let loss_count = read_context_loss().1;
		if render_target_table.loss_count != loss_count {
			render_target_table.loss_count = loss_count;
			render_target_table.surface_table.clear();
			render_target_table.record_table.clear();
			render_target_table.screen_signature = None;
		}
		render_target_table
	}

	//==============================================================================
	/// 판에 붙일 것의 형식. (장치가 모르는 텍스처나 렌더버퍼면 None)
	//==============================================================================
	fn read_attachment_format(&self, attachment: &RenderTargetAttachment) -> Option<TextureFormat> {
		match attachment {
			RenderTargetAttachment::Texture(view) => {
				self.read_texture_record(view.texture).format
			}
			RenderTargetAttachment::Surface(surface) => {
				self.borrow_render_target_table().surface_table.get(surface).map(|record| record.format)
			}
		}
	}

	//==============================================================================
	/// 그리기에 묶인 판의 한 자리에 붙이기.
	///
	/// # 인자
	/// - `attachment_point`: 붙일 자리. (COLOR_ATTACHMENT0 + 번호, DEPTH_ATTACHMENT, DEPTH_STENCIL_ATTACHMENT)
	/// - `attachment`: 붙일 것. (None 이면 뗀다)
	//==============================================================================
	unsafe fn attach_to_bound_target(&self, attachment_point: u32, attachment: Option<&RenderTargetAttachment>) {
		let context = &self.context;
		unsafe {
			match attachment {
				Some(RenderTargetAttachment::Texture(view)) => {
					let target = self.read_texture_target(view.texture);
					let level = view.level as i32;
					if matches!(target, glow::TEXTURE_2D_ARRAY | glow::TEXTURE_3D) {
						context.framebuffer_texture_layer(glow::DRAW_FRAMEBUFFER, attachment_point, Some(view.texture), level, view.layer as i32);
					}
					else {
						let image_target = if target == glow::TEXTURE_CUBE_MAP { glow::TEXTURE_CUBE_MAP_POSITIVE_X + view.layer } else { target };
						context.framebuffer_texture_2d(glow::DRAW_FRAMEBUFFER, attachment_point, image_target, Some(view.texture), level);
					}
				}
				Some(RenderTargetAttachment::Surface(surface)) => {
					context.framebuffer_renderbuffer(glow::DRAW_FRAMEBUFFER, attachment_point, glow::RENDERBUFFER, Some(*surface));
				}
				None => {
					context.framebuffer_texture_2d(glow::DRAW_FRAMEBUFFER, attachment_point, glow::TEXTURE_2D, None, 0);
				}
			}
		}
	}

	//==============================================================================
	/// 막 지은 판의 장들을 비우기. (색 0, 깊이 1, 스텐실 0)
	/// - 브라우저의 WebGL2 는 스스로 비우지만 데스크탑과 모바일의 GL 은 정하지 않아, 앞서 놓인 메모리의 값이 보인다.
	/// - 임시 판에 하나씩 붙여 비운다. 비우기에 걸리는 상태(묶인 판, 가위, 쓰기 가리개, 래스터 버리기)는 GL 에 물어 막는 것만 잠시 풀고 그대로 되돌리므로, 장치의 기억과 앞단의 기억이 어긋나지 않는다.
	/// - 그릴 수 없는 형식이나 크기가 0 인 판은 온전하지 않아 넘어간다.
	///
	/// # 인자
	/// - `format`: 형식.
	/// - `attachment_list`: 비울 장들.
	//==============================================================================
	#[cfg(not(target_arch = "wasm32"))]
	fn clear_fresh_target(&self, format: TextureFormat, attachment_list: impl Iterator<Item = RenderTargetAttachment>) {
		let context = &self.context;
		unsafe {
			let Ok(render_target) = context.create_framebuffer() else {
				return;
			};
			let [draw_target, read_target] = [glow::DRAW_FRAMEBUFFER_BINDING, glow::READ_FRAMEBUFFER_BINDING].map(|parameter| context.get_parameter_framebuffer(parameter));
			let blocking_list = [glow::SCISSOR_TEST, glow::RASTERIZER_DISCARD].map(|feature| (feature, context.is_enabled(feature)));
			let color_mask = context.get_parameter_bool_array::<4>(glow::COLOR_WRITEMASK);
			let is_depth_written = context.get_parameter_bool(glow::DEPTH_WRITEMASK);
			let stencil_mask = context.get_parameter_i32(glow::STENCIL_WRITEMASK) as u32;
			let is_color_blocked = !format.is_depth() && color_mask != [true; 4];
			let is_depth_blocked = format.is_depth() && !is_depth_written;
			let is_stencil_blocked = format.has_stencil() && stencil_mask & 0xFF != 0xFF;
			for (feature, _) in blocking_list.iter().filter(|(_, is_enabled)| *is_enabled) {
				context.disable(*feature);
			}
			if is_color_blocked {
				context.color_mask(true, true, true, true);
			}
			if is_depth_blocked {
				context.depth_mask(true);
			}
			if is_stencil_blocked {
				context.stencil_mask_separate(glow::FRONT, 0xFF);
			}
			context.bind_framebuffer(glow::FRAMEBUFFER, Some(render_target));
			let attachment_point = match (format.is_depth(), format.has_stencil()) {
				(false, _) => glow::COLOR_ATTACHMENT0,
				(true, false) => glow::DEPTH_ATTACHMENT,
				(true, true) => glow::DEPTH_STENCIL_ATTACHMENT,
			};
			if format.is_depth() {
				// 데스크탑 GL 은 색이 없는 판에서 읽고 그릴 색 버퍼를 꺼야 온전한 판으로 본다.
				context.draw_buffers(&[glow::NONE]);
				context.read_buffer(glow::NONE);
			}
			for attachment in attachment_list {
				self.attach_to_bound_target(attachment_point, Some(&attachment));
				if context.check_framebuffer_status(glow::DRAW_FRAMEBUFFER) != glow::FRAMEBUFFER_COMPLETE {
					continue;
				}
				if format.has_stencil() {
					context.clear_buffer_depth_stencil(glow::DEPTH_STENCIL, 0, 1.0, 0);
				}
				else if format.is_depth() {
					context.clear_buffer_f32_slice(glow::DEPTH, 0, &[1.0]);
				}
				else if format.is_integer() {
					context.clear_buffer_u32_slice(glow::COLOR, 0, &[0; 4]);
				}
				else {
					context.clear_buffer_f32_slice(glow::COLOR, 0, &[0.0; 4]);
				}
			}
			context.bind_framebuffer(glow::DRAW_FRAMEBUFFER, draw_target);
			context.bind_framebuffer(glow::READ_FRAMEBUFFER, read_target);
			context.delete_framebuffer(render_target);
			if is_stencil_blocked {
				context.stencil_mask_separate(glow::FRONT, stencil_mask);
			}
			if is_depth_blocked {
				context.depth_mask(false);
			}
			if is_color_blocked {
				let [red, green, blue, alpha] = color_mask;
				context.color_mask(red, green, blue, alpha);
			}
			for (feature, _) in blocking_list.iter().filter(|(_, is_enabled)| *is_enabled) {
				context.enable(*feature);
			}
		}
	}

	//==============================================================================
	/// 지을 렌더 판의 꼴 모으기. (붙인 것의 자리와 형식이 맞는지도 살핀다)
	///
	/// # 인자
	/// - `descriptor`: 지을 판.
	///
	/// # 돌려줌
	/// 판의 기억. (형식을 모르는 것이 있거나 색 판이 기억할 수보다 많으면 꼴이 None) 붙일 자리가 없거나 형식이 자리에 맞지 않으면 까닭.
	//==============================================================================
	fn build_render_target_record(&self, descriptor: &RenderTargetDescriptor) -> Result<GlRenderTargetRecord, String> {
		if descriptor.colors.is_empty() && descriptor.depth_stencil.is_none() {
			return Err(format!("GraphicsDevice::create_render_target: '{}' 에 붙일 것이 없습니다.", descriptor.label));
		}
		let mut signature = TargetSignature::EMPTY;
		let mut sample_surface = None;
		let mut is_known = descriptor.colors.len() <= MAXIMUM_COLOR_ATTACHMENT_COUNT;
		let slot_list = descriptor.colors.iter().enumerate().map(|(attachment_index, color)| (Some(attachment_index), color)).chain([(None, &descriptor.depth_stencil)]);
		for (color_index, attachment) in slot_list {
			let Some(attachment) = attachment else {
				continue;
			};
			let format = self.read_attachment_format(attachment);
			if let Some(format) = format {
				if format.is_depth() == color_index.is_some() {
					return Err(format!("GraphicsDevice::create_render_target: '{}' 의 {} 자리에 {:?} 을 붙일 수 없습니다.", descriptor.label, if color_index.is_some() { "색" } else { "깊이" }, format));
				}
			}
			is_known = is_known && format.is_some();
			match color_index {
				Some(color_index) => {
					if let Some(slot) = signature.colors.get_mut(color_index) {
						*slot = format;
					}
				}
				None => {
					signature.depth_stencil = format;
				}
			}
			if let (None, RenderTargetAttachment::Surface(surface)) = (sample_surface, attachment) {
				sample_surface = self.borrow_render_target_table().surface_table.get(surface).is_some_and(|surface_record| surface_record.sample_count > 1).then_some(*surface);
			}
		}
		Ok(GlRenderTargetRecord { color_count: descriptor.colors.len(), signature: is_known.then_some(signature), sample_surface })
	}

	//==============================================================================
	/// 렌더 판을 짓고 판을 묶은 대상 알리기. (GlContext 의 앞단이 부른다)
	///
	/// # 인자
	/// - `descriptor`: 지을 판.
	///
	/// # 돌려줌
	/// (판, 판을 묶은 채 둔 대상). 붙일 것이 모두 비어 있으면 묶지 않아 None. (DRAW_FRAMEBUFFER, 색이 없는 판은 FRAMEBUFFER) 짓지 못하면 까닭.
	//==============================================================================
	pub(crate) fn create_render_target_with(&self, descriptor: &RenderTargetDescriptor) -> Result<(RenderTargetHandle, Option<u32>), String> {
		let record = self.build_render_target_record(descriptor)?;
		let context = &self.context;
		let render_target = unsafe { context.create_framebuffer() }?;
		let has_draw_buffer_list = descriptor.colors.len() != 1;
		let bound_target = read_creation_binding(descriptor);
		if let Some(bound_target) = bound_target {
			self.note_binding_changed(glpass::CHANGED_TARGET);
			unsafe {
				context.bind_framebuffer(bound_target, Some(render_target));
				for (attachment_index, color) in descriptor.colors.iter().enumerate() {
					if color.is_some() {
						self.attach_to_bound_target(glow::COLOR_ATTACHMENT0 + attachment_index as u32, color.as_ref());
					}
				}
				if let Some(depth_stencil) = &descriptor.depth_stencil {
					// 형식을 모르는 것은 깊이만 있는 것으로 본다.
					let has_stencil = self.read_attachment_format(depth_stencil).is_some_and(|format| format.has_stencil());
					self.attach_to_bound_target(if has_stencil { glow::DEPTH_STENCIL_ATTACHMENT } else { glow::DEPTH_ATTACHMENT }, Some(depth_stencil));
				}
				if descriptor.colors.is_empty() {
					// 데스크탑 GL 은 색이 없는 판에서 읽고 그릴 색 버퍼를 꺼야 온전한 판으로 본다.
					context.draw_buffers(&[glow::NONE]);
					context.read_buffer(glow::NONE);
				}
				else if has_draw_buffer_list {
					let draw_buffer_list: Vec<u32> = (0..descriptor.colors.len()).map(|attachment_index| glow::COLOR_ATTACHMENT0 + attachment_index as u32).collect();
					context.draw_buffers(&draw_buffer_list);
				}
			}
		}
		self.borrow_render_target_table().record_table.insert(render_target, record);
		if record.has_srgb_color() {
			self.count_srgb_targets();
		}
		if bound_target.is_some() {
			self.follow_drawn_target(Some(render_target));
		}
		Ok((render_target, bound_target))
	}

	//==============================================================================
	/// 렌더 판을 그리기에 묶기. (이미 묶여 있으면 하지 않는다)
	//==============================================================================
	unsafe fn bind_render_target(&self, render_target: RenderTargetHandle, is_bound: bool) {
		if !is_bound {
			self.note_binding_changed(glpass::CHANGED_TARGET);
			unsafe {
				self.context.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(render_target));
			}
			self.follow_drawn_target(Some(render_target));
		}
	}

	//==============================================================================
	/// 기기가 그 판에 그릴 수 있는지. (GlContext 의 앞단이 부른다, DRAW_FRAMEBUFFER 에 묶은 채 둔다)
	///
	/// # 인자
	/// - `render_target`: 판.
	/// - `is_bound`: 그 판이 이미 DRAW_FRAMEBUFFER 에 묶여 있는지.
	///
	/// # 돌려줌
	/// 그릴 수 없으면 까닭.
	//==============================================================================
	pub(crate) fn check_render_target_with(&self, render_target: RenderTargetHandle, is_bound: bool) -> Result<(), String> {
		let status = unsafe {
			self.bind_render_target(render_target, is_bound);
			self.context.check_framebuffer_status(glow::DRAW_FRAMEBUFFER)
		};
		if status == glow::FRAMEBUFFER_COMPLETE {
			Ok(())
		}
		else {
			Err(format!("framebuffer status 0x{:X}", status))
		}
	}

	//==============================================================================
	/// 색 판에 붙은 텍스처의 단계와 면 바꾸기. (GlContext 의 앞단이 부른다, DRAW_FRAMEBUFFER 에 묶은 채 둔다)
	///
	/// # 인자
	/// - `render_target`: 판.
	/// - `attachment_index`: 색 판 번호.
	/// - `view`: 붙일 텍스처의 한 장. (None 이면 뗀다)
	/// - `is_bound`: 그 판이 이미 DRAW_FRAMEBUFFER 에 묶여 있는지.
	//==============================================================================
	pub(crate) fn set_render_target_view_with(&self, render_target: RenderTargetHandle, attachment_index: usize, view: Option<&TextureView>, is_bound: bool) {
		let attachment = view.map(|view| RenderTargetAttachment::Texture(*view));
		unsafe {
			self.bind_render_target(render_target, is_bound);
			self.attach_to_bound_target(glow::COLOR_ATTACHMENT0 + attachment_index as u32, attachment.as_ref());
		}
		let format = attachment.as_ref().and_then(|attachment| self.read_attachment_format(attachment));
		let mut render_target_table = self.borrow_render_target_table();
		let Some(record) = render_target_table.record_table.get_mut(&render_target) else {
			return;
		};
		let had_srgb_color = record.has_srgb_color();
		if attachment.is_some() && format.is_none() {
			record.signature = None;
		}
		else if let Some(slot) = record.signature.as_mut().and_then(|signature| signature.colors.get_mut(attachment_index)) {
			*slot = format;
		}
		let is_changed = record.has_srgb_color() != had_srgb_color;
		drop(render_target_table);
		if is_changed {
			self.count_srgb_targets();
			self.follow_drawn_target(Some(render_target));
		}
	}

	//==============================================================================
	/// 판의 꼴 기억 지우기. (게임이 GL 로 붙인 것을 바꿨을 때, 다음에 물으면 GL 에 묻는다)
	///
	/// # 인자
	/// - `render_target`: 판. (어느 판인지 모르면 None, 모든 판의 기억을 지운다)
	//==============================================================================
	pub(crate) fn forget_target_signature(&self, render_target: Option<RenderTargetHandle>) {
		let mut render_target_table = self.borrow_render_target_table();
		match render_target {
			Some(render_target) => {
				if let Some(record) = render_target_table.record_table.get_mut(&render_target) {
					record.signature = None;
				}
			}
			None => {
				for record in render_target_table.record_table.values_mut() {
					record.signature = None;
				}
			}
		}
		drop(render_target_table);
		if self.srgb_target_count.load(Ordering::Relaxed) != 0 {
			self.count_srgb_targets();
		}
	}

	//==============================================================================
	/// sRGB 색 판이 붙은 판의 수 다시 세기. (판을 짓거나 지우거나 붙인 것이 바뀌어 sRGB 인지가 달라졌을 때)
	//==============================================================================
	fn count_srgb_targets(&self) {
		let count = self.borrow_render_target_table().record_table.values().filter(|record| record.has_srgb_color()).count();
		self.srgb_target_count.store(count as u32, Ordering::Relaxed);
	}

	//==============================================================================
	/// 그리기에 판을 묶은 뒤 sRGB 로 바꿔 담기를 맞추기. (DRAW_FRAMEBUFFER 를 바꾸는 곳마다 부른다, sRGB 판이 없는 동안은 GL 을 부르지 않는다)
	/// - 웹은 하는 일이 없다. WebGL2 는 sRGB 판이면 늘 바꾸고 이 기능이 없다.
	///
	/// # 인자
	/// - `render_target`: 그리기에 묶은 판. (None 이면 창)
	//==============================================================================
	#[inline]
	pub(crate) fn follow_drawn_target(&self, render_target: Option<RenderTargetHandle>) {
		if !cfg!(target_arch = "wasm32") && (self.srgb_target_count.load(Ordering::Relaxed) != 0 || self.srgb_target_name.load(Ordering::Relaxed) != 0) {
			let is_srgb = render_target.is_some_and(|render_target| self.borrow_render_target_table().record_table.get(&render_target).is_some_and(|record| record.has_srgb_color()));
			self.switch_srgb_write(render_target.filter(|_| is_srgb));
		}
	}

	//==============================================================================
	/// FRAMEBUFFER_SRGB 를 켜고 끄기. (sRGB 판에서 sRGB 판으로 가면 켠 채 둔다)
	/// - 게임이 스스로 켜 둔 것은 게임의 것이라, 켤 때 이미 켜져 있으면 뒤에 끄지 않는다.
	///
	/// # 인자
	/// - `srgb_target`: 이제 그리는 sRGB 판. (sRGB 가 아닌 판이나 창이면 None)
	//==============================================================================
	#[cold]
	#[inline(never)]
	fn switch_srgb_write(&self, srgb_target: Option<RenderTargetHandle>) {
		#[cfg(not(target_arch = "wasm32"))]
		{
			let is_enabled = self.srgb_target_name.load(Ordering::Relaxed) != 0;
			unsafe {
				match srgb_target {
					Some(srgb_target) => {
						if is_enabled || !self.context.is_enabled(glow::FRAMEBUFFER_SRGB) {
							self.srgb_target_name.store(srgb_target.read_index().get(), Ordering::Relaxed);
							if !is_enabled {
								self.context.enable(glow::FRAMEBUFFER_SRGB);
							}
						}
					}
					None => {
						if is_enabled {
							self.srgb_target_name.store(0, Ordering::Relaxed);
							self.context.disable(glow::FRAMEBUFFER_SRGB);
						}
					}
				}
			}
		}
		#[cfg(target_arch = "wasm32")]
		let _ = srgb_target;
	}

	//==============================================================================
	/// 기억한 판의 꼴. (꼴을 모르는 판이면 None, 멀티샘플 판의 실제 표본 수만 처음에 한 번 GL 에 묻는다)
	//==============================================================================
	pub(crate) fn find_target_signature(&self, render_target: RenderTargetHandle) -> Option<TargetSignature> {
		let record = self.borrow_render_target_table().record_table.get(&render_target).copied()?;
		let signature = record.signature?;
		let sample_count = record.sample_surface.map_or(1, |sample_surface| self.read_surface_sample_count(sample_surface).min(u8::MAX as u32) as u8);
		Some(TargetSignature { sample_count, ..signature })
	}

	//==============================================================================
	/// 판마다의 색 판 수. (창과 장치가 모르는 판이면 0)
	//==============================================================================
	fn read_color_counts<const COUNT: usize>(&self, render_target_list: [Option<RenderTargetHandle>; COUNT]) -> [usize; COUNT] {
		let render_target_table = self.borrow_render_target_table();
		render_target_list.map(|render_target| render_target.and_then(|render_target| render_target_table.record_table.get(&render_target)).map_or(0, |record| record.color_count))
	}

	//==============================================================================
	/// 그리기에 묶인 판이 그릴 색 버퍼 고르기.
	///
	/// # 인자
	/// - `color_count`: 판의 색 판 수.
	/// - `attachment_index`: 그릴 색 판 하나. (None 이면 모두)
	//==============================================================================
	unsafe fn select_draw_buffers(&self, color_count: usize, attachment_index: Option<usize>) {
		let mut draw_buffer_list = [glow::NONE; COLOR_ATTACHMENT_NAME_COUNT];
		let color_count = color_count.min(COLOR_ATTACHMENT_NAME_COUNT);
		for (index, draw_buffer) in draw_buffer_list.iter_mut().enumerate().take(color_count) {
			if attachment_index.is_none_or(|attachment_index| attachment_index == index) {
				*draw_buffer = glow::COLOR_ATTACHMENT0 + index as u32;
			}
		}
		unsafe {
			self.context.draw_buffers(&draw_buffer_list[..color_count]);
		}
	}

	//==============================================================================
	/// 읽기와 그리기에 묶인 판 사이에서 옮기기. (GlContext 의 앞단이 부른다, 묶음은 그대로 둔다)
	/// - 대상의 색 판이 여럿이면 고른 하나에만 옮기고, 모든 색 판에 그리던 것으로 되돌린다.
	/// - 장치가 모르는 판(게임이 GL 로 지은 것)의 첫 색 판에 옮길 때는 게임이 고른 그릴 색 버퍼를 그대로 쓴다.
	///
	/// # 인자
	/// - `descriptor`: 옮길 것. (원본이 READ_FRAMEBUFFER 에, 대상이 DRAW_FRAMEBUFFER 에 묶여 있어야 한다)
	///
	/// # 돌려줌
	/// 대상이 그릴 색 버퍼를 고쳤으면, 되돌린 뒤 그리는 색 판의 수. (첫 색 판부터, 앞단이 상태 캐시에 알린다) 고치지 않았으면 None.
	//==============================================================================
	pub(crate) fn blit_bound_targets(&self, descriptor: &BlitDescriptor) -> Option<usize> {
		let context = &self.context;
		// 색 판이 하나인 판과 창은 GL 의 처음 값이 그것이라 색 버퍼를 고르지 않는다.
		let (source_color_count, target_color_count) = if descriptor.is_color {
			let [source_color_count, target_color_count] = self.read_color_counts([descriptor.source, descriptor.target]);
			(source_color_count.max(descriptor.source_attachment_index + 1), target_color_count.max(descriptor.target_attachment_index + 1))
		}
		else {
			(0, 0)
		};
		let mut buffer_mask = 0;
		for (is_copied, buffer_bit) in [(descriptor.is_color, glow::COLOR_BUFFER_BIT), (descriptor.is_depth, glow::DEPTH_BUFFER_BIT), (descriptor.is_stencil, glow::STENCIL_BUFFER_BIT)] {
			if is_copied {
				buffer_mask |= buffer_bit;
			}
		}
		let [source_left, source_bottom, source_right, source_top] = descriptor.source_rect;
		let [target_left, target_bottom, target_right, target_top] = descriptor.target_rect;
		let filter = if descriptor.is_linear { glow::LINEAR } else { glow::NEAREST };
		unsafe {
			if source_color_count > 1 {
				context.read_buffer(glow::COLOR_ATTACHMENT0 + descriptor.source_attachment_index as u32);
			}
			if target_color_count > 1 {
				self.select_draw_buffers(target_color_count, Some(descriptor.target_attachment_index));
			}
			context.blit_framebuffer(source_left, source_bottom, source_right, source_top, target_left, target_bottom, target_right, target_top, buffer_mask, filter);
			if target_color_count > 1 {
				self.select_draw_buffers(target_color_count, None);
			}
			if descriptor.is_color && descriptor.source_attachment_index > 0 {
				context.read_buffer(glow::COLOR_ATTACHMENT0);
			}
		}
		(target_color_count > 1).then_some(target_color_count)
	}

	//==============================================================================
	/// 읽기에 묶인 멀티샘플 판을 그리기에 묶인 판에 통째로 풀기. (GlContext 의 앞단이 부른다, 묶음은 그대로 둔다, GL 의 가위에는 걸린다)
	/// - 버려도 되면 푼 것만 버린다. 깊이를 뒤에서 따로 푸는 길이 있어, 풀지 않은 깊이는 남긴다.
	///
	/// # 인자
	/// - `descriptor`: 풀 것. (원본이 READ_FRAMEBUFFER 에, 대상이 DRAW_FRAMEBUFFER 에 묶여 있어야 한다)
	///
	/// # 돌려줌
	/// 대상이 그릴 색 버퍼를 고쳤으면, 되돌린 뒤 그리는 색 판의 수. (blit_bound_targets 와 같다)
	//==============================================================================
	pub(crate) fn resolve_bound_target(&self, descriptor: &ResolveDescriptor) -> Option<usize> {
		let mut drawn_color_count = None;
		for blit_descriptor in descriptor.list_blits() {
			drawn_color_count = self.blit_bound_targets(&blit_descriptor).or(drawn_color_count);
		}
		if descriptor.is_source_discarded && self.is_invalidate_framebuffer_supported() {
			let mut attachment_list: Vec<u32> = (0..MAXIMUM_COLOR_ATTACHMENT_COUNT as u32).filter(|attachment_index| descriptor.color_attachment_mask & (1 << attachment_index) != 0).map(|attachment_index| glow::COLOR_ATTACHMENT0 + attachment_index).collect();
			attachment_list.extend(match (descriptor.is_depth, descriptor.is_stencil) {
				(true, true) => Some(glow::DEPTH_STENCIL_ATTACHMENT),
				(true, false) => Some(glow::DEPTH_ATTACHMENT),
				(false, true) => Some(glow::STENCIL_ATTACHMENT),
				(false, false) => None,
			});
			unsafe {
				self.context.invalidate_framebuffer(glow::READ_FRAMEBUFFER, &attachment_list);
			}
		}
		drawn_color_count
	}

	//==============================================================================
	/// 읽기에 묶인 판의 네모를 텍스처로 옮기기. (GlContext 의 앞단이 부른다, 텍스처는 활성 유닛에 묶은 채 둔다)
	///
	/// # 인자
	/// - `source_origin`: 판 안의 왼쪽과 아래. (픽셀)
	/// - `texture`: 대상 텍스처.
	/// - `region`: 텍스처 안의 네모.
	//==============================================================================
	pub(crate) fn copy_bound_target_to_texture(&self, source_origin: [i32; 2], texture: TextureHandle, region: &TextureRegion) {
		let context = &self.context;
		let target = self.read_texture_target(texture);
		let level = region.level as i32;
		let [left, bottom] = region.origin.map(|length| length as i32);
		let [width, height] = region.size.map(|length| length as i32);
		self.note_binding_changed(glpass::CHANGED_TEXTURE);
		unsafe {
			context.bind_texture(target, Some(texture));
			if matches!(target, glow::TEXTURE_2D_ARRAY | glow::TEXTURE_3D) {
				context.copy_tex_sub_image_3d(target, level, left, bottom, region.layer as i32, source_origin[0], source_origin[1], width, height);
			}
			else {
				let image_target = if target == glow::TEXTURE_CUBE_MAP { glow::TEXTURE_CUBE_MAP_POSITIVE_X + region.layer } else { target };
				context.copy_tex_sub_image_2d(image_target, level, left, bottom, source_origin[0], source_origin[1], width, height);
			}
		}
	}

	//==============================================================================
	/// 읽기에 묶인 판의 네모를 기다려 읽기. (GlContext 의 앞단이 부른다, 묶음은 그대로 둔다)
	/// - 행 사이에 빈틈이 생길 수 있을 때만 PACK_ALIGNMENT 를 1 로 바꾸고 바꾼 채 둔다. (take_changed_pack_alignment 로 앞단이 상태 캐시에 알린다)
	///
	/// # 인자
	/// - `source`: 묶인 판. (창이거나 앞단이 어느 판인지 모르면 None, 색 버퍼를 골라야 하는지 볼 때만 쓴다)
	/// - `attachment_index`: 읽을 색 판 번호.
	/// - `rect`: 네모. (왼쪽, 아래, 가로, 세로)
	/// - `format`: 받을 바이트의 형식.
	/// - `bytes`: 받을 자리. (첫 행이 아래)
	///
	/// # 돌려줌
	/// 바이트가 모자라거나 읽지 못하는 형식이면 까닭. (GL 을 부르지 않는다)
	//==============================================================================
	pub(crate) fn read_bound_target(&self, source: Option<RenderTargetHandle>, attachment_index: usize, rect: [i32; 4], format: TextureFormat, bytes: &mut [u8]) -> Result<(), String> {
		let [left, bottom, width, height] = rect;
		if format.is_depth() || matches!(format, TextureFormat::Compressed(_, _)) {
			return Err(format!("GraphicsDevice::read_target: {:?} 의 바이트로는 읽지 못합니다.", format));
		}
		if width < 0 || height < 0 {
			return Err(format!("GraphicsDevice::read_target: 크기가 0 보다 작습니다. ({} x {})", width, height));
		}
		let row_byte_count = format.compute_row_byte_count(width as u32);
		let byte_count = row_byte_count * height as usize;
		if bytes.len() < byte_count {
			return Err(format!("GraphicsDevice::read_target: 받을 자리가 모자랍니다. ({} x {} 의 {:?} 에 {} 바이트, 받은 것 {} 바이트)", width, height, format, byte_count, bytes.len()));
		}
		let context = &self.context;
		let [color_count] = self.read_color_counts([source]);
		let (pixel_format, pixel_type) = read_pixel_format(format);
		unsafe {
			// 행의 바이트가 8 의 배수면 어느 맞춤이든 빈틈이 없다.
			if height > 1 && !row_byte_count.is_multiple_of(8) {
				context.pixel_store_i32(glow::PACK_ALIGNMENT, 1);
				self.changed_pack_alignment.store(1, Ordering::Relaxed);
			}
			if color_count > 1 || attachment_index > 0 {
				context.read_buffer(glow::COLOR_ATTACHMENT0 + attachment_index as u32);
			}
			context.read_pixels(left, bottom, width, height, pixel_format, pixel_type, glow::PixelPackData::Slice(Some(bytes)));
			if attachment_index > 0 {
				context.read_buffer(glow::COLOR_ATTACHMENT0);
			}
		}
		Ok(())
	}

	//==============================================================================
	/// 앞서 읽느라 바꾼 PACK_ALIGNMENT 꺼내기. (앞단이 상태 캐시에 알린다, 바꾸지 않았으면 None)
	//==============================================================================
	pub(crate) fn take_changed_pack_alignment(&self) -> Option<i32> {
		match self.changed_pack_alignment.swap(0, Ordering::Relaxed) {
			0 => None,
			alignment => Some(alignment),
		}
	}

	//==============================================================================
	/// 지금 그리기에 묶인 판의 첫 색 판을 담을 형식. (장치가 꼴을 모르는 판과 창을 떠 올 텍스처의 형식, GL 에만 있는 길)
	/// - 표에 없는 형식(RGB10_A2 같은 것)도 실수인지와 알파가 있는지로 넷 가운데 하나를 고른다. 물음은 둘뿐이다. (부를 때마다 묻는다)
	///
	/// # 인자
	/// - `is_screen`: 묶인 것이 창(캔버스)의 기본 프레임버퍼인지.
	///
	/// # 돌려줌
	/// Rgba32Float, Rgba16Float, Rgba8Unorm, Rgb8Unorm 가운데 하나.
	//==============================================================================
	pub(crate) fn read_bound_color_format(&self, is_screen: bool) -> TextureFormat {
		let attachment = if is_screen { SCREEN_COLOR_ATTACHMENT } else { glow::COLOR_ATTACHMENT0 };
		if self.read_attachment_parameter(attachment, glow::FRAMEBUFFER_ATTACHMENT_COMPONENT_TYPE) as u32 == glow::FLOAT {
			if self.read_attachment_parameter(attachment, glow::FRAMEBUFFER_ATTACHMENT_RED_SIZE) > 16 {
				return TextureFormat::Rgba32Float;
			}
			return TextureFormat::Rgba16Float;
		}
		if self.read_attachment_parameter(attachment, glow::FRAMEBUFFER_ATTACHMENT_ALPHA_SIZE) > 0 {
			TextureFormat::Rgba8Unorm
		}
		else {
			TextureFormat::Rgb8Unorm
		}
	}

	//==============================================================================
	/// 지금 그리기에 묶인 판의 표본 수. (장치가 꼴을 모르는 판과 창, GL 에만 있는 길, 부를 때마다 묻는다)
	///
	/// # 돌려줌
	/// 표본 수. (멀티샘플이 아니면 1)
	//==============================================================================
	pub(crate) fn read_bound_sample_count(&self) -> u8 {
		unsafe { self.context.get_parameter_i32(glow::SAMPLES) }.clamp(1, u8::MAX as i32) as u8
	}

	//==============================================================================
	/// 그리기에 묶인 판의 붙임 하나의 값 읽기.
	//==============================================================================
	fn read_attachment_parameter(&self, attachment: u32, parameter: u32) -> i32 {
		unsafe { self.context.get_framebuffer_attachment_parameter_i32(glow::DRAW_FRAMEBUFFER, attachment, parameter) }
	}

	//==============================================================================
	/// 그리기에 묶인 판의 색 붙임의 형식을 GL 에 묻기. (붙인 것이 없거나 표에 없는 형식이면 None)
	//==============================================================================
	fn read_color_format_from_gl(&self, attachment: u32) -> Option<TextureFormat> {
		if self.read_attachment_parameter(attachment, glow::FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE) as u32 == glow::NONE {
			return None;
		}
		let component_type = self.read_attachment_parameter(attachment, glow::FRAMEBUFFER_ATTACHMENT_COMPONENT_TYPE) as u32;
		let size_list = [glow::FRAMEBUFFER_ATTACHMENT_RED_SIZE, glow::FRAMEBUFFER_ATTACHMENT_GREEN_SIZE, glow::FRAMEBUFFER_ATTACHMENT_BLUE_SIZE, glow::FRAMEBUFFER_ATTACHMENT_ALPHA_SIZE].map(|parameter| self.read_attachment_parameter(attachment, parameter));
		match (component_type, size_list) {
			(glow::UNSIGNED_NORMALIZED, [8, 0, 0, 0]) => Some(TextureFormat::R8Unorm),
			(glow::UNSIGNED_NORMALIZED, [8, 8, 8, 0]) => Some(TextureFormat::Rgb8Unorm),
			(glow::UNSIGNED_NORMALIZED, [8, 8, 8, 8]) => {
				let is_srgb = self.read_attachment_parameter(attachment, glow::FRAMEBUFFER_ATTACHMENT_COLOR_ENCODING) as u32 == glow::SRGB;
				Some(if is_srgb { TextureFormat::Rgba8UnormSrgb } else { TextureFormat::Rgba8Unorm })
			}
			(glow::UNSIGNED_NORMALIZED, [10, 10, 10, 2]) => Some(TextureFormat::Rgb10A2Unorm),
			(glow::FLOAT, [16, 16, 16, 0]) => Some(TextureFormat::Rgb16Float),
			(glow::FLOAT, [16, 16, 16, 16]) => Some(TextureFormat::Rgba16Float),
			(glow::FLOAT, [32, 32, 32, 32]) => Some(TextureFormat::Rgba32Float),
			(glow::UNSIGNED_INT, [8, 0, 0, 0]) => Some(TextureFormat::R8Uint),
			(glow::UNSIGNED_INT, [16, 16, 0, 0]) => Some(TextureFormat::Rg16Uint),
			(glow::UNSIGNED_INT, [16, 16, 16, 16]) => Some(TextureFormat::Rgba16Uint),
			_ => None,
		}
	}

	//==============================================================================
	/// 그리기에 묶인 판의 깊이와 스텐실 붙임의 형식을 GL 에 묻기. (32 비트 깊이는 24 비트로 답한다)
	//==============================================================================
	fn read_depth_format_from_gl(&self, depth_attachment: u32, stencil_attachment: u32) -> Option<TextureFormat> {
		if self.read_attachment_parameter(depth_attachment, glow::FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE) as u32 == glow::NONE {
			return None;
		}
		let depth_size = self.read_attachment_parameter(depth_attachment, glow::FRAMEBUFFER_ATTACHMENT_DEPTH_SIZE);
		let has_stencil = self.read_attachment_parameter(stencil_attachment, glow::FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE) as u32 != glow::NONE && self.read_attachment_parameter(stencil_attachment, glow::FRAMEBUFFER_ATTACHMENT_STENCIL_SIZE) > 0;
		match (depth_size, has_stencil) {
			(_, true) => Some(TextureFormat::Depth24Stencil8),
			(0, false) => None,
			(16, false) => Some(TextureFormat::Depth16),
			(_, false) => Some(TextureFormat::Depth24),
		}
	}

	//==============================================================================
	/// 판의 꼴을 GL 에 묻기. (창과 장치가 모르는 판, 그리기 묶음은 GL 에서 읽어 둔 앞의 것으로 되돌린다)
	//==============================================================================
	fn read_target_signature_from_gl(&self, render_target: Option<RenderTargetHandle>) -> TargetSignature {
		let context = &self.context;
		let mut signature = TargetSignature::EMPTY;
		unsafe {
			let previous_render_target = if is_gl_binding_present(glow::DRAW_FRAMEBUFFER_BINDING) { context.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING) } else { None };
			if previous_render_target != render_target {
				context.bind_framebuffer(glow::DRAW_FRAMEBUFFER, render_target);
			}
			if render_target.is_some() {
				let attachment_count = (self.get_limits().maximum_color_attachments as usize).min(MAXIMUM_COLOR_ATTACHMENT_COUNT);
				for (attachment_index, slot) in signature.colors.iter_mut().take(attachment_count).enumerate() {
					*slot = self.read_color_format_from_gl(glow::COLOR_ATTACHMENT0 + attachment_index as u32);
				}
				signature.depth_stencil = self.read_depth_format_from_gl(glow::DEPTH_ATTACHMENT, glow::STENCIL_ATTACHMENT);
			}
			else {
				signature.colors[0] = self.read_color_format_from_gl(SCREEN_COLOR_ATTACHMENT);
				if !cfg!(target_arch = "wasm32") && signature.colors[0] == Some(TextureFormat::Rgba8UnormSrgb) {
					// 데스크탑 GL 의 창은 FRAMEBUFFER_SRGB 를 끈 채 그려, sRGB 를 받는 창도 받은 값을 그대로 담는다.
					signature.colors[0] = Some(TextureFormat::Rgba8Unorm);
				}
				signature.depth_stencil = self.read_depth_format_from_gl(glow::DEPTH, glow::STENCIL);
			}
			signature.sample_count = self.read_bound_sample_count();
			if previous_render_target != render_target {
				context.bind_framebuffer(glow::DRAW_FRAMEBUFFER, previous_render_target);
			}
		}
		signature
	}

	//==============================================================================
	/// 프로그램의 기억 빌리기. (앞서 컨텍스트를 잃었으면 비운다)
	//==============================================================================
	fn borrow_program_table(&self) -> MutexGuard<'_, GlProgramTable> {
		let mut program_table = self.program_table.lock().unwrap_or_else(PoisonError::into_inner);
		let loss_count = read_context_loss().1;
		if program_table.loss_count != loss_count {
			program_table.loss_count = loss_count;
			program_table.record_table.clear();
			program_table.deferred_deletion_list.clear();
		}
		program_table
	}

	//==============================================================================
	/// 셰이더 하나 컴파일하기.
	///
	/// # 인자
	/// - `shader_type`: VERTEX_SHADER 나 FRAGMENT_SHADER.
	/// - `source`: 셰이더의 글. (GLSL ES 3.00)
	/// - `is_deferred`: 결과를 묻지 않고 맡기기만 하는지.
	///
	/// # 돌려줌
	/// 컴파일한 셰이더. 짓지 못했거나 결과를 물어 실패했으면 까닭. (지은 셰이더는 지운다)
	//==============================================================================
	unsafe fn compile_shader(&self, shader_type: u32, source: &str, is_deferred: bool) -> Result<GlShader, String> {
		let context = &self.context;
		unsafe {
			let shader = context.create_shader(shader_type)?;
			context.shader_source(shader, &read_opengl_source(source));
			context.compile_shader(shader);
			if !is_deferred && !context.get_shader_compile_status(shader) {
				let shader_info_log = context.get_shader_info_log(shader);
				context.delete_shader(shader);
				return Err(format!("셰이더 컴파일 실패: {}", shader_info_log));
			}
			Ok(shader)
		}
	}

	//==============================================================================
	/// 링크를 마친 프로그램에서 셰이더 둘을 떼고 지우기.
	//==============================================================================
	unsafe fn release_shaders(&self, program: ProgramHandle, vertex_shader: GlShader, fragment_shader: GlShader) {
		let context = &self.context;
		unsafe {
			context.detach_shader(program, vertex_shader);
			context.detach_shader(program, fragment_shader);
			context.delete_shader(vertex_shader);
			context.delete_shader(fragment_shader);
		}
	}

	//==============================================================================
	/// 링크가 끝났다는 것을 브라우저가 받았는지. (확장이 없거나 컨텍스트를 잃었으면 참, 물을 뿐 기다리지 않는다)
	/// - 크롬은 KHR_parallel_shader_compile 을 켠 컨텍스트에서 링크마다 GPU 프로세스에 링크가 끝났는지 묻는 쿼리를 걸고 끝날 때까지 다시 묻는다.
	///   크롬 158 은 그 사이 프로그램이 지워지면 지운 프로그램의 링크 결과를 읽어 GL_INVALID_VALUE 를 남기고 다음 getError 가 그것을 돌려준다.
	//==============================================================================
	fn is_link_settled(&self, program: ProgramHandle) -> bool {
		if read_context_loss().0 || !self.get_limits().has_parallel_program_build {
			return true;
		}
		unsafe { self.context.get_program_completion_status(program) }
	}

	//==============================================================================
	/// 버텍스 어레이 묶기. (앞단이 그릴 정점 묶음을 고를 때, 이미 묶인 것이어도 GL 을 부른다)
	///
	/// # 인자
	/// - `vertex_input`: 정점 묶음. (None 이면 푼다)
	//==============================================================================
	#[inline]
	pub(crate) fn bind_vertex_input(&self, vertex_input: Option<VertexInputHandle>) {
		unsafe {
			self.context.bind_vertex_array(vertex_input);
		}
	}

	//==============================================================================
	/// 배열을 끈 정점 속성의 고정 값 걸기. (앞단이 고를 때, 같은 값이어도 GL 을 부른다)
	///
	/// # 인자
	/// - `location`: 속성 자리.
	/// - `value`: 모든 정점이 읽을 값.
	//==============================================================================
	#[inline]
	pub(crate) fn write_constant_attribute(&self, location: u32, value: [f32; 4]) {
		unsafe {
			self.context.vertex_attrib_4_f32(location, value[0], value[1], value[2], value[3]);
		}
	}

	//==============================================================================
	/// 유니폼 블록 번호에 버퍼 묶기. (앞단이 고를 때, 이미 묶인 것이어도 GL 을 부른다, GL 은 UNIFORM_BUFFER 에도 그 버퍼를 묶는다)
	///
	/// # 인자
	/// - `block_binding`: 블록 번호.
	/// - `buffer`: 유니폼 버퍼.
	/// - `byte_range`: 시작 자리와 바이트 수. (None 이면 버퍼 전체)
	//==============================================================================
	#[inline]
	pub(crate) fn bind_uniform_buffer(&self, block_binding: u32, buffer: BufferHandle, byte_range: Option<(usize, usize)>) {
		unsafe {
			match byte_range {
				Some((byte_offset, byte_count)) => {
					self.context.bind_buffer_range(glow::UNIFORM_BUFFER, block_binding, Some(buffer), byte_offset as i32, byte_count as i32);
				}
				None => {
					self.context.bind_buffer_base(glow::UNIFORM_BUFFER, block_binding, Some(buffer));
				}
			}
		}
	}

	//==============================================================================
	/// 쓰는 중인 프로그램의 유니폼 하나 쓰기. (프로그램을 다시 고르지 않는다)
	///
	/// # 인자
	/// - `location`: 유니폼의 자리. (쓰는 중인 프로그램의 것)
	/// - `value`: 값.
	//==============================================================================
	pub(crate) fn write_used_uniform(&self, location: &GlUniformLocation, value: UniformValue) {
		let context = &self.context;
		let location = Some(location);
		unsafe {
			match value {
				UniformValue::Float(1, values) => context.uniform_1_f32_slice(location, values),
				UniformValue::Float(2, values) => context.uniform_2_f32_slice(location, values),
				UniformValue::Float(3, values) => context.uniform_3_f32_slice(location, values),
				UniformValue::Float(4, values) => context.uniform_4_f32_slice(location, values),
				UniformValue::Int(1, values) => context.uniform_1_i32_slice(location, values),
				UniformValue::Int(2, values) => context.uniform_2_i32_slice(location, values),
				UniformValue::Int(3, values) => context.uniform_3_i32_slice(location, values),
				UniformValue::Int(4, values) => context.uniform_4_i32_slice(location, values),
				UniformValue::Uint(1, values) => context.uniform_1_u32_slice(location, values),
				UniformValue::Uint(2, values) => context.uniform_2_u32_slice(location, values),
				UniformValue::Uint(3, values) => context.uniform_3_u32_slice(location, values),
				UniformValue::Uint(4, values) => context.uniform_4_u32_slice(location, values),
				UniformValue::Matrix3(values) => context.uniform_matrix_3_f32_slice(location, false, values),
				UniformValue::Matrix4(values) => context.uniform_matrix_4_f32_slice(location, false, values),
				UniformValue::Float(component_count, _) | UniformValue::Int(component_count, _) | UniformValue::Uint(component_count, _) => {
					panic!("GraphicsDevice::write_uniform: 유니폼의 성분 수는 1 ~ 4 입니다. (받은 것 {})", component_count);
				}
			}
		}
	}

	//==============================================================================
	/// 지우기를 미룬 프로그램 가운데 링크가 끝난 것 지우기. (프레임마다 부른다, 데스크탑은 미루지 않아 하는 일이 없다)
	//==============================================================================
	pub(crate) fn delete_settled_programs(&self) {
		if !cfg!(target_arch = "wasm32") {
			return;
		}
		self.borrow_program_table().deferred_deletion_list.retain(|program| {
			let is_settled = self.is_link_settled(*program);
			if is_settled {
				unsafe {
					self.context.delete_program(*program);
				}
			}
			!is_settled
		});
	}
}

impl GraphicsDevice for GlDevice {
	fn get_name(&self) -> &str {
		"opengl"
	}

	//==============================================================================
	/// 한도와 기능. (처음 물을 때 한 번 읽는다, 되살아난 컨텍스트에도 처음 값이다)
	/// - 컨텍스트를 잃은 동안 처음 물으면 기억하지 않고 모두 0 인 값을 준다. 잃었다는 사건이 오기 전이면 GL 이 0 으로 답하는 것으로 안다. (웹)
	//==============================================================================
	fn get_limits(&self) -> &DeviceLimits {
		if let Some(limits) = self.limits.get() {
			return limits;
		}
		if read_context_loss().0 {
			return &UNKNOWN_LIMITS;
		}
		let limits = self.read_limits();
		if cfg!(target_arch = "wasm32") && limits.maximum_texture_size == 0 {
			return &UNKNOWN_LIMITS;
		}
		self.limits.get_or_init(|| limits)
	}

	//==============================================================================
	/// 형식 하나로 할 수 있는 일. (형식마다 한 번 읽는다, 컨텍스트를 잃은 동안의 답은 기억하지 않는다)
	//==============================================================================
	fn read_format_support(&self, format: TextureFormat) -> FormatSupport {
		let (is_context_lost, loss_count) = read_context_loss();
		if let Some(format_support) = self.borrow_format_support_cache(loss_count).support_table.get(&format) {
			return format_support.clone();
		}
		let format_support = self.read_format_support_from_gl(format);
		if !is_context_lost {
			self.borrow_format_support_cache(loss_count).support_table.insert(format, format_support.clone());
		}
		format_support
	}

	//==============================================================================
	/// 텍스처 짓기. (활성 유닛에 묶은 채 둔다, 판에 붙이는 텍스처의 빈 단계는 비운다)
	//==============================================================================
	fn create_texture(&self, descriptor: &TextureDescriptor) -> Result<TextureHandle, String> {
		check_texture_descriptor(descriptor)?;
		let texture = self.create_texture_with(descriptor, || unsafe { self.define_storage(descriptor) })?;
		#[cfg(not(target_arch = "wasm32"))]
		if descriptor.needs_clear() {
			let level_image_count = if descriptor.shape == TextureShape::Cube { 6 } else { 1 };
			let filled_level_count = descriptor.initial_data.map_or(0, |initial_data| initial_data.image_list.len() as u32 / level_image_count);
			let view_list = (filled_level_count..read_defined_level_count(descriptor)).flat_map(|level| {
				let (image_target_range, depth) = list_level_images(descriptor.shape, level);
				(0..depth.unwrap_or(image_target_range.len() as u32)).map(move |layer| RenderTargetAttachment::Texture(TextureView { texture, level, layer }))
			});
			self.clear_fresh_target(descriptor.format, view_list);
		}
		Ok(texture)
	}

	//==============================================================================
	/// 텍스처의 한 네모에 바이트 쓰기. (활성 유닛에 묶은 채 둔다, 바이트가 모자라면 GL 이 메모리 밖을 읽으므로 멈춘다)
	//==============================================================================
	fn write_texture(&self, texture: TextureHandle, region: &TextureRegion, format: TextureFormat, bytes: &[u8], row_byte_count: usize) {
		let packed_row_byte_count = format.compute_row_byte_count(region.size[0]);
		let row_count = format.compute_row_count(region.size[1]);
		if row_count == 0 || packed_row_byte_count == 0 {
			return;
		}
		assert!(row_byte_count >= packed_row_byte_count && bytes.len() >= row_byte_count * (row_count - 1) + packed_row_byte_count, "GraphicsDevice::write_texture: 바이트가 모자랍니다. ({:?} 에 {:?}, 받은 것 {} 바이트, 행 {} 바이트)", region, format, bytes.len(), row_byte_count);
		let target = self.read_texture_target(texture);
		let (image_target, depth) = match target {
			glow::TEXTURE_CUBE_MAP => (glow::TEXTURE_CUBE_MAP_POSITIVE_X + region.layer, None),
			glow::TEXTURE_2D_ARRAY | glow::TEXTURE_3D => (target, Some(1)),
			_ => (target, None),
		};
		self.note_binding_changed(glpass::CHANGED_TEXTURE);
		unsafe {
			self.context.bind_texture(target, Some(texture));
			self.write_image(image_target, region, depth, format, &pack_rows(bytes, row_byte_count, packed_row_byte_count, row_count));
		}
	}

	//==============================================================================
	/// 텍스처에 붙은 샘플러 바꾸기. (활성 유닛에 묶은 채 둔다)
	/// - 앞서 장치로 건 값과 다른 것만 건다. 게임이 그 사이 GL 로 바꾼 나머지 값은 그대로 남는다.
	//==============================================================================
	fn set_texture_sampler(&self, texture: TextureHandle, sampler: &SamplerDescriptor) {
		let record = self.read_texture_record(texture);
		let previous_parameter_list = record.sampler.map(|previous_sampler| list_sampler_parameters(&previous_sampler, record.last_level));
		self.note_binding_changed(glpass::CHANGED_TEXTURE);
		unsafe {
			self.context.bind_texture(record.target, Some(texture));
		}
		self.apply_texture_parameters(record.target, &list_sampler_parameters(sampler, record.last_level), previous_parameter_list.as_ref());
		if record.sampler.is_none_or(|previous_sampler| previous_sampler.maximum_anisotropy != sampler.maximum_anisotropy) {
			self.apply_anisotropy(record.target, sampler.maximum_anisotropy);
		}
		self.apply_lod_range(record.target, sampler.lod_range, record.sampler.map_or(SamplerDescriptor::ALL_LODS, |previous_sampler| previous_sampler.lod_range));
		self.borrow_texture_table().record_table.insert(texture, GlTextureRecord { sampler: Some(*sampler), ..record });
	}

	//==============================================================================
	/// 0 단계로 나머지 밉 단계 짓기. (활성 유닛에 묶은 채 둔다, 읽을 첫 단계를 올린 텍스처는 그 단계부터 짓는다)
	//==============================================================================
	fn generate_mipmap(&self, texture: TextureHandle) {
		let target = self.read_texture_target(texture);
		self.note_binding_changed(glpass::CHANGED_TEXTURE);
		unsafe {
			self.context.bind_texture(target, Some(texture));
			self.context.generate_mipmap(target);
		}
	}

	//==============================================================================
	/// 텍스처 지우기. (묶인 유닛에서는 GL 이 풀어 준다)
	//==============================================================================
	fn delete_texture(&self, texture: TextureHandle) {
		self.borrow_texture_table().record_table.remove(&texture);
		unsafe {
			self.context.delete_texture(texture);
		}
		self.forget_deleted_texture(texture);
	}

	//==============================================================================
	/// 유닛에 따로 묶을 샘플러 짓기. (읽을 밉 단계는 텍스처의 것이라 걸지 않는다)
	//==============================================================================
	fn create_sampler(&self, sampler: &SamplerDescriptor) -> Result<SamplerHandle, String> {
		let context = &self.context;
		let sampler_handle = unsafe { context.create_sampler() }?;
		for (sampler_parameter, initial_parameter) in list_sampler_parameters(sampler, INITIAL_MAXIMUM_LEVEL).into_iter().zip(INITIAL_SAMPLER_PARAMETER_LIST) {
			let (parameter, value) = sampler_parameter;
			if sampler_parameter != initial_parameter && !matches!(parameter, glow::TEXTURE_BASE_LEVEL | glow::TEXTURE_MAX_LEVEL) {
				unsafe {
					context.sampler_parameter_i32(sampler_handle, parameter, value);
				}
			}
		}
		if sampler.maximum_anisotropy > 1.0 {
			if let Some(maximum_anisotropy) = self.get_limits().maximum_anisotropy {
				unsafe {
					context.sampler_parameter_f32(sampler_handle, glow::TEXTURE_MAX_ANISOTROPY_EXT, sampler.maximum_anisotropy.min(maximum_anisotropy));
				}
			}
		}
		for (parameter, (value, initial_value)) in [glow::TEXTURE_MIN_LOD, glow::TEXTURE_MAX_LOD].into_iter().zip(sampler.lod_range.into_iter().zip(SamplerDescriptor::ALL_LODS)) {
			if value != initial_value {
				unsafe {
					context.sampler_parameter_f32(sampler_handle, parameter, value);
				}
			}
		}
		Ok(sampler_handle)
	}

	//==============================================================================
	/// 샘플러 지우기. (묶인 유닛에서는 GL 이 풀어 준다)
	//==============================================================================
	fn delete_sampler(&self, sampler: SamplerHandle) {
		unsafe {
			self.context.delete_sampler(sampler);
		}
		self.forget_deleted_sampler(sampler);
	}

	//==============================================================================
	/// 버퍼 짓기. (종류의 대상에 묶은 채 둔다, 색인 버퍼면 버텍스 어레이를 푼 채 둔다)
	//==============================================================================
	fn create_buffer(&self, descriptor: &BufferDescriptor) -> Result<BufferHandle, String> {
		if let Some(initial_bytes) = descriptor.initial_bytes {
			if initial_bytes.len() != descriptor.byte_count {
				return Err(format!("GraphicsDevice::create_buffer: '{}' 의 크기는 {} 바이트인데 처음 바이트는 {} 바이트입니다.", descriptor.label, descriptor.byte_count, initial_bytes.len()));
			}
		}
		let record = GlBufferRecord::new(descriptor.kind, descriptor.update);
		let buffer = unsafe { self.context.create_buffer() }?;
		unsafe {
			self.bind_buffer(record.target, buffer);
			match descriptor.initial_bytes {
				Some(initial_bytes) => {
					self.context.buffer_data_u8_slice(record.target, initial_bytes, record.usage);
				}
				None if descriptor.byte_count > 0 => {
					self.context.buffer_data_size(record.target, descriptor.byte_count as i32, record.usage);
				}
				None => {
				}
			}
			self.release_index_buffer(record.target);
		}
		self.remember_buffer(buffer, record);
		Ok(buffer)
	}

	//==============================================================================
	/// 버퍼의 한 자리에 바이트 쓰기. (종류의 대상에 묶은 채 둔다, 색인 버퍼면 버텍스 어레이를 푼 채 둔다)
	//==============================================================================
	fn write_buffer(&self, buffer: BufferHandle, byte_offset: usize, bytes: &[u8], is_rest_discarded: bool) {
		self.write_buffer_with(buffer, byte_offset, bytes, is_rest_discarded, |_| false);
	}

	//==============================================================================
	/// 버퍼의 모든 내용을 기다려 읽기. (종류의 대상에 묶은 채 둔다, 색인 버퍼면 버텍스 어레이를 푼 채 둔다)
	//==============================================================================
	fn read_buffer(&self, buffer: BufferHandle) -> Vec<u8> {
		let target = self.read_buffer_target(buffer);
		unsafe {
			self.bind_buffer(target, buffer);
			let mut bytes = vec![0u8; self.context.get_buffer_parameter_i32(target, glow::BUFFER_SIZE).max(0) as usize];
			self.context.get_buffer_sub_data(target, 0, &mut bytes);
			self.release_index_buffer(target);
			bytes
		}
	}

	//==============================================================================
	/// 버퍼 지우기. (묶여 있던 대상에서는 GL 이 풀어 준다)
	//==============================================================================
	fn delete_buffer(&self, buffer: BufferHandle) {
		self.buffer_table.lock().unwrap_or_else(PoisonError::into_inner).record_table.remove(&buffer);
		unsafe {
			self.context.delete_buffer(buffer);
		}
		self.forget_deleted_buffer(buffer);
	}

	//==============================================================================
	/// 정점 묶음 짓기. (버텍스 어레이를 푼 채 둔다, 정점 버퍼가 있으면 마지막 것이 ARRAY_BUFFER 에 묶여 있다)
	//==============================================================================
	fn create_vertex_input(&self, descriptor: &VertexInputDescriptor) -> Result<VertexInputHandle, String> {
		check_vertex_input_descriptor(descriptor)?;
		let vertex_input = unsafe { self.context.create_vertex_array() }?;
		if !descriptor.layouts.is_empty() || descriptor.index.is_some() {
			self.note_binding_changed(glpass::CHANGED_VERTEX_INPUT);
			unsafe {
				self.context.bind_vertex_array(Some(vertex_input));
				self.attach_vertex_buffers(descriptor, false);
				if let Some((index_buffer, _)) = descriptor.index {
					self.context.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(index_buffer));
				}
				self.context.bind_vertex_array(None);
			}
		}
		let mut vertex_input_table = self.borrow_vertex_input_table();
		vertex_input_table.set_layout(vertex_input, GlVertexLayout { attribute_list: descriptor.attributes.to_vec(), buffer_layout_list: descriptor.layouts.to_vec() });
		if let Some((_, index_format)) = descriptor.index {
			vertex_input_table.index_format_table.insert(vertex_input, index_format);
		}
		Ok(vertex_input)
	}

	//==============================================================================
	/// 지은 묶음에 칸과 속성 더하기. (그 버텍스 어레이를 묶은 채 둔다)
	//==============================================================================
	fn add_vertex_attributes(&self, vertex_input: VertexInputHandle, descriptor: &VertexInputDescriptor) {
		if let Err(error) = check_vertex_input_descriptor(descriptor) {
			panic!("{}", error);
		}
		self.note_binding_changed(glpass::CHANGED_VERTEX_INPUT);
		unsafe {
			self.context.bind_vertex_array(Some(vertex_input));
			self.attach_vertex_buffers(descriptor, true);
		}
		let mut vertex_input_table = self.borrow_vertex_input_table();
		let mut layout = vertex_input_table.read_layout(vertex_input);
		let buffer_slot_count = layout.buffer_layout_list.len() as u32;
		layout.attribute_list.retain(|attribute| descriptor.attributes.iter().all(|added_attribute| added_attribute.location != attribute.location));
		layout.attribute_list.extend(descriptor.attributes.iter().map(|attribute| VertexAttribute { buffer_slot: buffer_slot_count + attribute.buffer_slot, ..*attribute }));
		layout.buffer_layout_list.extend_from_slice(descriptor.layouts);
		vertex_input_table.set_layout(vertex_input, layout);
	}

	//==============================================================================
	/// 묶음의 칸 하나가 읽을 버퍼와 시작 자리 바꾸기. (그 칸의 속성 자리를 다시 건다, 그 버텍스 어레이와 버퍼를 묶은 채 둔다)
	//==============================================================================
	fn set_vertex_buffer(&self, vertex_input: VertexInputHandle, buffer_slot: u32, buffer: BufferHandle, byte_offset: usize) {
		let vertex_input_table = self.borrow_vertex_input_table();
		let layout_number = vertex_input_table.layout_number_table.get(&vertex_input).copied().unwrap_or(0) as usize;
		let Some(layout) = vertex_input_table.layout_list.get(layout_number.wrapping_sub(1)).filter(|layout| layout.buffer_layout_list.len() > buffer_slot as usize) else {
			panic!("GraphicsDevice::set_vertex_buffer: {:?} 은 이 장치가 지은 묶음이 아니거나 칸 {} 이 없습니다.", vertex_input, buffer_slot);
		};
		self.note_binding_changed(glpass::CHANGED_VERTEX_INPUT);
		unsafe {
			self.context.bind_vertex_array(Some(vertex_input));
			self.context.bind_buffer(glow::ARRAY_BUFFER, Some(buffer));
			for attribute in layout.attribute_list.iter().filter(|attribute| attribute.buffer_slot == buffer_slot) {
				self.attach_attribute(attribute, layout.buffer_layout_list[buffer_slot as usize].stride, byte_offset);
			}
		}
	}

	//==============================================================================
	/// 묶음의 색인 버퍼 바꾸기. (그 버텍스 어레이를 묶은 채 둔다)
	//==============================================================================
	fn set_index_buffer(&self, vertex_input: VertexInputHandle, index: Option<(BufferHandle, IndexFormat)>) {
		self.note_binding_changed(glpass::CHANGED_VERTEX_INPUT);
		match index {
			Some((_, index_format)) => {
				self.borrow_vertex_input_table().index_format_table.insert(vertex_input, index_format);
			}
			None => {
				self.borrow_vertex_input_table().index_format_table.remove(&vertex_input);
			}
		}
		unsafe {
			self.context.bind_vertex_array(Some(vertex_input));
			self.context.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, index.map(|(index_buffer, _)| index_buffer));
		}
	}

	//==============================================================================
	/// 정점 묶음의 꼴 번호. (GL 의 그리기는 쓰지 않는다)
	//==============================================================================
	fn read_vertex_layout(&self, vertex_input: VertexInputHandle) -> u32 {
		self.borrow_vertex_input_table().layout_number_table.get(&vertex_input).copied().unwrap_or(0)
	}

	//==============================================================================
	/// 정점 묶음 지우기. (묶여 있던 것이면 GL 이 풀어 준다, 붙은 버퍼는 그대로 둔다)
	//==============================================================================
	fn delete_vertex_input(&self, vertex_input: VertexInputHandle) {
		{
			let mut vertex_input_table = self.borrow_vertex_input_table();
			vertex_input_table.layout_number_table.remove(&vertex_input);
			vertex_input_table.index_format_table.remove(&vertex_input);
		}
		unsafe {
			self.context.delete_vertex_array(vertex_input);
		}
		self.forget_deleted_vertex_input(vertex_input);
	}

	//==============================================================================
	/// 표면 짓기. (RENDERBUFFER 의 묶음을 푼 채 둔다, 비워 둔다)
	//==============================================================================
	fn create_surface(&self, descriptor: &SurfaceDescriptor) -> Result<SurfaceHandle, String> {
		let internal_format = find_internal_format(descriptor.format).ok_or_else(|| format!("GraphicsDevice::create_surface: '{}' 의 형식 {:?} 은 표면으로 짓지 못합니다.", descriptor.label, descriptor.format))?;
		let context = &self.context;
		let [width, height] = descriptor.size.map(|length| length as i32);
		let surface = unsafe { context.create_renderbuffer() }?;
		unsafe {
			context.bind_renderbuffer(glow::RENDERBUFFER, Some(surface));
			if descriptor.sample_count > 1 {
				context.renderbuffer_storage_multisample(glow::RENDERBUFFER, descriptor.sample_count as i32, internal_format, width, height);
			}
			else {
				context.renderbuffer_storage(glow::RENDERBUFFER, internal_format, width, height);
			}
			context.bind_renderbuffer(glow::RENDERBUFFER, None);
		}
		self.borrow_render_target_table().surface_table.insert(surface, GlSurfaceRecord { format: descriptor.format, sample_count: descriptor.sample_count, built_sample_count: None });
		#[cfg(not(target_arch = "wasm32"))]
		self.clear_fresh_target(descriptor.format, std::iter::once(RenderTargetAttachment::Surface(surface)));
		Ok(surface)
	}

	//==============================================================================
	/// 표면의 실제 표본 수. (멀티샘플 표면은 처음 물을 때 한 번 GL 에 묻는다, 장치가 모르는 렌더버퍼는 부를 때마다)
	//==============================================================================
	fn read_surface_sample_count(&self, surface: SurfaceHandle) -> u32 {
		let record = self.borrow_render_target_table().surface_table.get(&surface).copied();
		if let Some(record) = record {
			if record.sample_count <= 1 {
				return 1;
			}
			if let Some(built_sample_count) = record.built_sample_count {
				return built_sample_count;
			}
		}
		let context = &self.context;
		let sample_count = unsafe {
			context.bind_renderbuffer(glow::RENDERBUFFER, Some(surface));
			let sample_count = context.get_renderbuffer_parameter_i32(glow::RENDERBUFFER, glow::RENDERBUFFER_SAMPLES);
			context.bind_renderbuffer(glow::RENDERBUFFER, None);
			sample_count
		};
		// 0 은 컨텍스트를 잃어 답하지 못한 값이라 기억하지 않는다.
		if sample_count > 0 {
			if let Some(record) = self.borrow_render_target_table().surface_table.get_mut(&surface) {
				record.built_sample_count = Some(sample_count as u32);
			}
		}
		sample_count.max(1) as u32
	}

	//==============================================================================
	/// 표면 지우기. (붙은 판이 그리기에 묶여 있으면 GL 이 떼고, 묶여 있지 않으면 판을 지울 때까지 메모리가 남는다)
	//==============================================================================
	fn delete_surface(&self, surface: SurfaceHandle) {
		self.borrow_render_target_table().surface_table.remove(&surface);
		unsafe {
			self.context.delete_renderbuffer(surface);
		}
	}

	//==============================================================================
	/// 렌더 판 짓기. (DRAW_FRAMEBUFFER 에 묶은 채 둔다, 색이 없는 판은 READ_FRAMEBUFFER 에도, 붙일 것이 모두 비어 있으면 묶지 않는다)
	//==============================================================================
	fn create_render_target(&self, descriptor: &RenderTargetDescriptor) -> Result<RenderTargetHandle, String> {
		self.create_render_target_with(descriptor).map(|(render_target, _)| render_target)
	}

	//==============================================================================
	/// 기기가 그 판에 그릴 수 있는지. (DRAW_FRAMEBUFFER 에 묶은 채 둔다)
	//==============================================================================
	fn check_render_target(&self, render_target: RenderTargetHandle) -> Result<(), String> {
		self.check_render_target_with(render_target, false)
	}

	//==============================================================================
	/// 색 판에 붙은 텍스처의 단계와 면 바꾸기. (DRAW_FRAMEBUFFER 에 묶은 채 둔다)
	//==============================================================================
	fn set_render_target_view(&self, render_target: RenderTargetHandle, attachment_index: usize, view: Option<&TextureView>) {
		self.set_render_target_view_with(render_target, attachment_index, view, false);
	}

	//==============================================================================
	/// 판의 꼴. (장치가 지은 판은 기억으로, 창은 처음 한 번, 모르는 판은 부를 때마다 GL 에 묻는다)
	//==============================================================================
	fn read_target_signature(&self, render_target: Option<RenderTargetHandle>) -> TargetSignature {
		let known_signature = match render_target {
			Some(render_target) => {
				self.find_target_signature(render_target)
			}
			None => {
				self.borrow_render_target_table().screen_signature
			}
		};
		if let Some(signature) = known_signature {
			return signature;
		}
		let signature = self.read_target_signature_from_gl(render_target);
		if render_target.is_none() && !read_context_loss().0 {
			self.borrow_render_target_table().screen_signature = Some(signature);
		}
		signature
	}

	//==============================================================================
	/// 렌더 판 지우기. (묶인 것이면 GL 이 기본 프레임버퍼로 되돌린다)
	//==============================================================================
	fn delete_render_target(&self, render_target: RenderTargetHandle) {
		let record = self.borrow_render_target_table().record_table.remove(&render_target);
		unsafe {
			self.context.delete_framebuffer(render_target);
		}
		self.forget_deleted_target(render_target);
		if record.is_some_and(|record| record.has_srgb_color()) {
			self.count_srgb_targets();
			#[cfg(not(target_arch = "wasm32"))]
			if self.srgb_target_name.load(Ordering::Relaxed) == render_target.read_index().get() {
				// 묶여 있었으면 GL 이 창으로 되돌렸다.
				self.switch_srgb_write(None);
			}
		}
	}

	//==============================================================================
	/// 프로그램 짓기. (맡기기만 하면 결과를 묻지 않고 링크까지 건다)
	//==============================================================================
	fn create_program(&self, descriptor: &ProgramDescriptor) -> Result<ProgramHandle, String> {
		let context = &self.context;
		unsafe {
			let vertex_shader = self.compile_shader(glow::VERTEX_SHADER, descriptor.vertex_source, descriptor.is_deferred)?;
			let fragment_shader = match self.compile_shader(glow::FRAGMENT_SHADER, descriptor.fragment_source, descriptor.is_deferred) {
				Ok(fragment_shader) => {
					fragment_shader
				}
				Err(error) => {
					context.delete_shader(vertex_shader);
					return Err(error);
				}
			};
			let program = match context.create_program() {
				Ok(program) => {
					program
				}
				Err(error) => {
					context.delete_shader(vertex_shader);
					context.delete_shader(fragment_shader);
					return Err(error);
				}
			};
			context.attach_shader(program, vertex_shader);
			context.attach_shader(program, fragment_shader);
			for (attribute_name, location) in descriptor.attribute_locations {
				context.bind_attrib_location(program, *location, attribute_name);
			}
			context.link_program(program);
			let mut pending = None;
			if descriptor.is_deferred {
				let uniform_block_list = descriptor.uniform_blocks.iter().map(|(block_name, block_binding)| (String::from(*block_name), *block_binding)).collect();
				pending = Some(GlPendingProgram { vertex_shader, fragment_shader, uniform_block_list });
			}
			else {
				let is_linked = context.get_program_link_status(program);
				self.release_shaders(program, vertex_shader, fragment_shader);
				if !is_linked {
					let program_info_log = context.get_program_info_log(program);
					context.delete_program(program);
					return Err(format!("셰이더 프로그램 링크 실패: {}", program_info_log));
				}
				for (block_name, block_binding) in descriptor.uniform_blocks {
					self.set_program_uniform_block(program, block_name, *block_binding);
				}
			}
			self.borrow_program_table().record_table.insert(program, GlProgramRecord { pending, is_completion_seen: false });
			Ok(program)
		}
	}

	//==============================================================================
	/// 맡긴 짓기가 끝났는지. (KHR_parallel_shader_compile 이 없으면 늘 참)
	/// - 끝남을 묻는 일은 GPU 와 오가는 일이라 끝난 것은 다시 묻지 않는다.
	//==============================================================================
	fn is_program_built(&self, program: ProgramHandle) -> bool {
		if !self.get_limits().has_parallel_program_build {
			return true;
		}
		let mut program_table = self.borrow_program_table();
		let Some(record) = program_table.record_table.get_mut(&program).filter(|record| record.pending.is_some()) else {
			return true;
		};
		if !record.is_completion_seen {
			record.is_completion_seen = unsafe { self.context.get_program_completion_status(program) };
		}
		record.is_completion_seen
	}

	//==============================================================================
	/// 맡긴 짓기 끝내기. (정점, 조각, 링크의 차례로 묻고 처음 틀린 것의 까닭을 준다)
	//==============================================================================
	fn finish_program(&self, program: ProgramHandle) -> Result<(), String> {
		let pending = match self.borrow_program_table().record_table.get_mut(&program) {
			Some(record) => {
				record.pending.take()
			}
			None => {
				// 컨텍스트를 잃어 사라졌다. (잃은 GL 에 물은 것과 같은 글, 로그가 비어 있다)
				return Err(String::from("셰이더 컴파일 실패: "));
			}
		};
		let Some(GlPendingProgram { vertex_shader, fragment_shader, uniform_block_list }) = pending else {
			return Ok(());
		};
		let context = &self.context;
		unsafe {
			let mut error_message = None;
			if !context.get_shader_compile_status(vertex_shader) {
				error_message = Some(format!("셰이더 컴파일 실패: {}", context.get_shader_info_log(vertex_shader)));
			}
			else if !context.get_shader_compile_status(fragment_shader) {
				error_message = Some(format!("셰이더 컴파일 실패: {}", context.get_shader_info_log(fragment_shader)));
			}
			else if !context.get_program_link_status(program) {
				error_message = Some(format!("셰이더 프로그램 링크 실패: {}", context.get_program_info_log(program)));
			}
			self.release_shaders(program, vertex_shader, fragment_shader);
			if let Some(error_message) = error_message {
				self.borrow_program_table().record_table.remove(&program);
				context.delete_program(program);
				return Err(error_message);
			}
		}
		for (block_name, block_binding) in &uniform_block_list {
			self.set_program_uniform_block(program, block_name, *block_binding);
		}
		Ok(())
	}

	//==============================================================================
	/// 유니폼 블록 하나 잇기. (블록의 자리를 묻고, 있으면 묶는 번호를 준다)
	//==============================================================================
	fn set_program_uniform_block(&self, program: ProgramHandle, block_name: &str, block_binding: u32) {
		unsafe {
			if let Some(block_index) = self.context.get_uniform_block_index(program, block_name) {
				self.context.uniform_block_binding(program, block_index, block_binding);
			}
		}
	}

	//==============================================================================
	/// 정점 속성의 자리 찾기.
	//==============================================================================
	fn find_attribute(&self, program: ProgramHandle, name: &str) -> Option<u32> {
		unsafe { self.context.get_attrib_location(program, name) }
	}

	//==============================================================================
	/// 셰이더가 정수로 읽는 정점 속성의 이름. (살아 있는 속성을 하나씩 묻는다)
	//==============================================================================
	fn list_integer_attributes(&self, program: ProgramHandle) -> Vec<String> {
		unsafe {
			let attribute_count = self.context.get_active_attributes(program);
			(0..attribute_count).filter_map(|attribute_index| self.context.get_active_attribute(program, attribute_index)).filter(|attribute| INTEGER_ATTRIBUTE_TYPE_LIST.contains(&attribute.atype)).map(|attribute| attribute.name).collect()
		}
	}

	//==============================================================================
	/// 셰이더가 읽는 샘플러의 이름과 텍스처의 꼴.
	//==============================================================================
	fn list_samplers(&self, program: ProgramHandle) -> Vec<ProgramSampler> {
		unsafe {
			let uniform_count = self.context.get_active_uniforms(program);
			(0..uniform_count).filter_map(|uniform_index| self.context.get_active_uniform(program, uniform_index)).filter_map(|uniform| {
				let shape = read_sampler_shape(uniform.utype)?;
				Some(ProgramSampler { name: String::from(uniform.name.split('[').next().unwrap_or_default()), shape, count: uniform.size.max(1) as u32 })
			}).collect()
		}
	}

	//==============================================================================
	/// 유니폼의 자리 찾기.
	//==============================================================================
	fn find_uniform(&self, program: ProgramHandle, name: &str) -> Option<GlUniformLocation> {
		unsafe { self.context.get_uniform_location(program, name) }
	}

	//==============================================================================
	/// 유니폼 하나 쓰기. (명시 길이 쓰는 중이라고 아는 프로그램이 아니면 쓰게 한 뒤 그대로 둔다, 패스의 프로그램은 그리기 앞에 되돌린다)
	//==============================================================================
	fn write_uniform(&self, program: ProgramHandle, location: &GlUniformLocation, value: UniformValue) {
		self.use_explicit_program(program);
		self.write_used_uniform(location, value);
	}

	//==============================================================================
	/// 프로그램 지우기. (맡긴 채면 그 셰이더도 지운다)
	/// - 웹은 링크가 끝났다는 것을 브라우저가 받기 전이면 GL 의 지우기를 끝난 뒤로 미룬다. (is_link_settled, delete_settled_programs)
	//==============================================================================
	fn delete_program(&self, program: ProgramHandle) {
		let record = self.borrow_program_table().record_table.remove(&program);
		self.forget_deleted_program(program);
		unsafe {
			if let Some(pending) = record.as_ref().and_then(|record| record.pending.as_ref()) {
				self.context.delete_shader(pending.vertex_shader);
				self.context.delete_shader(pending.fragment_shader);
			}
			if cfg!(target_arch = "wasm32") && record.is_some_and(|record| !record.is_completion_seen) && !self.is_link_settled(program) {
				self.borrow_program_table().deferred_deletion_list.push(program);
				return;
			}
			self.context.delete_program(program);
		}
	}

	// GL 은 그리는 순간의 상태로 그려 미리 지을 파이프라인이 없다.
	fn prepare_pipeline(&self, _descriptor: &PipelineDescriptor) {
	}

	// 화면의 크기는 플랫폼이 창에 맞춰 두었고, 앞 프레임을 기다리는 것은 화면을 넘길 때 드라이버가 한다.
	fn begin_frame(&self, _screen_size: [u32; 2]) -> Result<(), DeviceError> {
		self.open_frame()
	}

	fn end_frame(&self) -> Result<(), DeviceError> {
		self.close_frame()
	}

	//==============================================================================
	/// 맡긴 명령을 GPU 로 보내기.
	//==============================================================================
	fn flush(&self) {
		unsafe {
			self.context.flush();
		}
	}

	fn begin_pass(&self, descriptor: &PassDescriptor) {
		self.open_pass(descriptor);
	}

	fn end_pass(&self) {
		self.close_pass();
	}

	fn set_pipeline(&self, descriptor: &PipelineDescriptor) -> Result<(), String> {
		self.select_pipeline(descriptor)
	}

	fn set_vertex_input(&self, vertex_input: Option<VertexInputHandle>) {
		self.select_vertex_input(vertex_input);
	}

	fn set_constant_attribute(&self, location: u32, value: [f32; 4]) {
		self.select_constant_attribute(location, value);
	}

	fn set_texture(&self, texture_unit: u32, texture: Option<TextureHandle>, sampler: Option<SamplerHandle>) {
		self.select_texture(texture_unit, texture, sampler);
	}

	fn set_uniform_buffer(&self, block_binding: u32, buffer: BufferHandle, byte_range: Option<(usize, usize)>) {
		self.select_uniform_buffer(block_binding, buffer, byte_range);
	}

	fn set_viewport(&self, rect: [i32; 4]) {
		self.select_viewport(rect);
	}

	fn set_scissor(&self, rect: Option<[i32; 4]>) {
		self.select_scissor(rect);
	}

	fn set_stencil_reference(&self, reference: u8) {
		self.select_stencil_reference(reference);
	}

	fn set_blend_color(&self, color: [f32; 4]) {
		self.select_blend_color(color);
	}

	fn clear_rect(&self, rect: [i32; 4], colors: &[Option<[f32; 4]>], color_write: [bool; 4], depth: Option<f32>, stencil: Option<(u8, u8)>) {
		self.clear_pass_rect(rect, colors, color_write, depth, stencil);
	}

	fn draw(&self, draw_call: &DrawCall) {
		self.draw_in_pass(draw_call);
	}

	//==============================================================================
	/// 판에서 판으로 옮기기. (두 판을 READ_FRAMEBUFFER 와 DRAW_FRAMEBUFFER 에 묶은 채 두고, 명시 길이 켠 가위를 끈다)
	//==============================================================================
	fn blit(&self, descriptor: &BlitDescriptor) {
		self.release_explicit_scissor();
		self.note_binding_changed(glpass::CHANGED_TARGET);
		unsafe {
			self.context.bind_framebuffer(glow::READ_FRAMEBUFFER, descriptor.source);
			self.context.bind_framebuffer(glow::DRAW_FRAMEBUFFER, descriptor.target);
		}
		self.follow_drawn_target(descriptor.target);
		self.blit_bound_targets(descriptor);
	}

	fn resolve_target(&self, descriptor: &ResolveDescriptor) {
		self.resolve_in_pass(descriptor);
	}

	//==============================================================================
	/// 판의 네모를 텍스처로 옮기기. (판을 READ_FRAMEBUFFER 에, 텍스처를 활성 유닛에 묶은 채 둔다)
	//==============================================================================
	fn copy_target_to_texture(&self, source: Option<RenderTargetHandle>, source_origin: [i32; 2], texture: TextureHandle, region: &TextureRegion) {
		unsafe {
			self.context.bind_framebuffer(glow::READ_FRAMEBUFFER, source);
		}
		self.copy_bound_target_to_texture(source_origin, texture, region);
	}

	//==============================================================================
	/// 판의 네모를 기다려 읽기. (판을 READ_FRAMEBUFFER 에 묶은 채 둔다)
	//==============================================================================
	fn read_target(&self, source: Option<RenderTargetHandle>, attachment_index: usize, rect: [i32; 4], format: TextureFormat, bytes: &mut [u8]) -> Result<(), String> {
		unsafe {
			self.context.bind_framebuffer(glow::READ_FRAMEBUFFER, source);
		}
		self.read_bound_target(source, attachment_index, rect, format, bytes)
	}

	//==============================================================================
	/// GPU 시간 재기 시작. (시간 질의가 없는 기기면 GL 을 부르지 않고 None)
	//==============================================================================
	fn begin_timer(&self, previous_timer: Option<TimerHandle>) -> Option<TimerHandle> {
		if !self.get_limits().has_timer {
			return None;
		}
		unsafe {
			let timer = previous_timer.or_else(|| self.context.create_query().ok())?;
			self.context.begin_query(TIME_ELAPSED, timer);
			Some(timer)
		}
	}

	//==============================================================================
	/// GPU 시간 재기 끝.
	//==============================================================================
	fn end_timer(&self) {
		unsafe {
			self.context.end_query(TIME_ELAPSED);
		}
	}

	//==============================================================================
	/// 잰 시간. (나왔는지 먼저 물어 GPU 를 기다리지 않는다)
	//==============================================================================
	fn read_timer(&self, timer: TimerHandle) -> Option<u64> {
		unsafe {
			if self.context.get_query_parameter_u32(timer, glow::QUERY_RESULT_AVAILABLE) == 0 {
				return None;
			}
			Some(self.context.get_query_parameter_u64(timer, glow::QUERY_RESULT))
		}
	}

	//==============================================================================
	/// GPU 시계가 끊겼는지. (웹의 GPU_DISJOINT_EXT, 데스크탑의 시간 질의는 끊기지 않는다)
	//==============================================================================
	fn take_timer_disjoint(&self) -> bool {
		#[cfg(target_arch = "wasm32")]
		{
			unsafe { self.context.get_parameter_bool(GPU_DISJOINT) }
		}
		#[cfg(not(target_arch = "wasm32"))]
		{
			false
		}
	}

	//==============================================================================
	/// 재기 지우기.
	//==============================================================================
	fn delete_timer(&self, timer: TimerHandle) {
		unsafe {
			self.context.delete_query(timer);
		}
	}

	//==============================================================================
	/// 맡긴 명령이 모두 끝나기를 기다리기. (glFinish, 웹의 finish 는 브라우저가 기다리지 않고 내기만 할 수 있다)
	//==============================================================================
	fn wait_idle(&self) {
		unsafe {
			self.context.finish();
		}
	}
}

//==============================================================================
/// GL 3.3 코어인지 보기. (아니면 까닭을 담은 Err, 컨텍스트를 지은 네이티브 갈래가 그래픽을 짓기 전에 부른다)
/// - 3.3 을 청해도 드라이버가 없는 윈도우는 GDI 의 GL 1.1 을 돌려준다. (WGL_ARB_create_context 가 없으면 glutin 이 판을 묻지 않은 컨텍스트를 만든다) 셰이더 함수가 없어 그리기 전에 알린다.
//==============================================================================
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn check_version(context: &glow::Context) -> Result<(), String> {
	let gl_version = context.version();
	if gl_version.is_embedded || (gl_version.major, gl_version.minor) < (3, 3) {
		return Err(format!("OpenGL 3.3 코어가 없다: {}.{} {} (그래픽 드라이버를 깔거나, GPU 가 없는 기계는 메사 llvmpipe 같은 소프트웨어 GL 을 둔다)", gl_version.major, gl_version.minor, gl_version.vendor_info));
	}
	Ok(())
}

//==============================================================================
/// GL 렌더러와 판의 글. (기록에 남긴다)
//==============================================================================
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn read_renderer_text(context: &glow::Context) -> (String, String) {
	unsafe { (context.get_parameter_string(glow::RENDERER), context.get_parameter_string(glow::VERSION)) }
}

#[cfg(target_arch = "wasm32")]
mod web {
	use glow::HasContext;
	use wasm_bindgen::{JsCast, JsValue};

	/// 비교 깊이 거르기를 살피는 셰이더. (깊이 0 과 1 인 두 텍셀의 한가운데를 0.5 와 견준다. 거르면 0.5, 거르지 않으면 0 이나 1)
	const PROBE_VERTEX_SHADER: &str = "#version 300 es
void main() {
	gl_Position = vec4(gl_VertexID == 1 ? 3.0 : -1.0, gl_VertexID == 2 ? 3.0 : -1.0, 0.0, 1.0);
}
";
	const PROBE_FRAGMENT_SHADER: &str = "#version 300 es
precision highp float;
uniform highp sampler2DShadow depthTexture;
out vec4 fragmentColor;
void main() {
	fragmentColor = vec4(textureLod(depthTexture, vec3(0.5, 0.5, 0.5), 0.0));
}
";

	thread_local! {
		/// 24 비트 깊이의 비교 거르기를 그려 본 결과. (그려 보기 전이면 None, 페이지에 한 번만 그려 본다)
		static IS_DEPTH_FILTER_PROBED: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
	}

	//==============================================================================
	/// 24 비트 깊이 텍스처의 비교 읽기가 선형으로 걸러지는지. (처음에 한 번 그려 본다, 그려 보지 못하면 거르는 것으로 본다)
	//==============================================================================
	pub(super) fn is_depth_filter_probed() -> bool {
		IS_DEPTH_FILTER_PROBED.get().unwrap_or_else(|| {
			let is_filterable = probe_depth_filter().unwrap_or(true);
			IS_DEPTH_FILTER_PROBED.set(Some(is_filterable));
			is_filterable
		})
	}

	//==============================================================================
	/// 24 비트 깊이 텍스처의 비교 읽기가 선형으로 걸러지는지 그려 보기. (잠깐 짓는 1 화소 캔버스에서 한다, 부르는 쪽 컨텍스트의 상태는 건드리지 않는다, 짓지 못하면 None)
	//==============================================================================
	fn probe_depth_filter() -> Option<bool> {
		let canvas = web_sys::window()?.document()?.create_element("canvas").ok()?.dyn_into::<web_sys::HtmlCanvasElement>().ok()?;
		canvas.set_width(1);
		canvas.set_height(1);
		let context = canvas.get_context("webgl2").ok()??.dyn_into::<web_sys::WebGl2RenderingContext>().ok()?;
		let gl = glow::Context::from_webgl2_context(context.clone());
		let mut pixel = [0u8; 4];
		unsafe {
			let program = gl.create_program().ok()?;
			for (shader_type, source) in [(glow::VERTEX_SHADER, PROBE_VERTEX_SHADER), (glow::FRAGMENT_SHADER, PROBE_FRAGMENT_SHADER)] {
				let shader = gl.create_shader(shader_type).ok()?;
				gl.shader_source(shader, source);
				gl.compile_shader(shader);
				gl.attach_shader(program, shader);
			}
			gl.link_program(program);
			gl.use_program(Some(program));
			gl.bind_texture(glow::TEXTURE_2D, Some(gl.create_texture().ok()?));
			gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::DEPTH_COMPONENT24 as i32, 2, 1, 0, glow::DEPTH_COMPONENT, glow::UNSIGNED_INT, glow::PixelUnpackData::Slice(Some(&[0, 0, 0, 0, 255, 255, 255, 255])));
			for (parameter, value) in [
				(glow::TEXTURE_MIN_FILTER, glow::LINEAR),
				(glow::TEXTURE_MAG_FILTER, glow::LINEAR),
				(glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
				(glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
				(glow::TEXTURE_COMPARE_MODE, glow::COMPARE_REF_TO_TEXTURE),
				(glow::TEXTURE_COMPARE_FUNC, glow::LEQUAL),
			] {
				gl.tex_parameter_i32(glow::TEXTURE_2D, parameter, value as i32);
			}
			gl.draw_arrays(glow::TRIANGLES, 0, 3);
			gl.read_pixels(0, 0, 1, 1, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixel)));
		}
		// 살피고 나면 컨텍스트를 바로 놓는다. (브라우저가 동시에 갖는 컨텍스트 수에 끝이 있다)
		if let Ok(Some(extension)) = context.get_extension("WEBGL_lose_context") {
			if let Some(lose_context) = js_sys::Reflect::get(&extension, &JsValue::from_str("loseContext")).ok().and_then(|value| value.dyn_into::<js_sys::Function>().ok()) {
				let _ = lose_context.call0(&extension);
			}
		}
		Some(pixel[0] > 32 && pixel[0] < 224)
	}
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
	use super::*;
	use crate::core::compressedtexture::CompressedTextureFormat;
	use crate::core::glcontext::GlContext;
	use crate::core::imagetexturecache::fake_gl;
	use std::num::NonZeroU32;

	//==============================================================================
	/// 손잡이가 번호로 오가고, 엔진 형식과 GL 내부 형식이 하나씩 짝이다.
	//==============================================================================
	#[test]
	fn handles_and_formats_round_trip() {
		let index = NonZeroU32::new(7).expect("번호");
		assert_eq!(TextureHandle::from_index(index).read_index(), index);
		assert_eq!(RenderTargetHandle::from_index(index), glow::NativeFramebuffer(index));
		assert_eq!(SurfaceHandle::from_index(index), glow::NativeRenderbuffer(index));
		for (format, internal_format) in INTERNAL_FORMAT_TABLE {
			assert_eq!(find_texture_format(internal_format), Some(format));
			assert_eq!(find_internal_format(format), Some(internal_format));
		}
		assert_eq!(find_texture_format(glow::R11F_G11F_B10F), None);
		assert_eq!(find_internal_format(TextureFormat::Compressed(CompressedTextureFormat::Bc7, ColorSpace::Gamma)), None);
	}

	//==============================================================================
	/// 컨텍스트를 잃은 동안 처음 물은 한도와 형식은 기억하지 않는다. (되살아난 뒤 다시 묻는다)
	//==============================================================================
	#[test]
	fn answers_while_lost_are_not_remembered() {
		let gl = fake_gl::create_context();
		GlContext::set_context_lost(true);
		assert_eq!(gl.get_limits(), &DeviceLimits::new_unknown());
		let _ = gl.read_format_support(TextureFormat::Rgba8Unorm);
		assert!(gl.read_opengl_device("시험").borrow_format_support_cache(read_context_loss().1).support_table.is_empty());
		GlContext::set_context_lost(false);
		// 가짜 GL 은 MAX_SAMPLES 에만 4 를 답한다.
		assert_eq!(gl.get_limits().maximum_sample_count, 4);
		assert_eq!(gl.read_format_support(TextureFormat::Rgba8Unorm).sample_counts, [2, 4]);
		assert_eq!(gl.read_opengl_device("시험").borrow_format_support_cache(read_context_loss().1).support_table.len(), 1);
		let texture = gl.create_device_texture(&TextureDescriptor::new_plane("시험", TextureFormat::Rgba8Unorm, [2, 2], SamplerDescriptor::new(true, MipmapFilter::None, WrapMode::ClampToEdge))).expect("텍스처");
		assert!(gl.read_opengl_device("시험").borrow_texture_table().record_table.contains_key(&texture));
		let surface = gl.create_device_surface(&SurfaceDescriptor { label: "시험", format: TextureFormat::Depth16, size: [2, 2], sample_count: 1 }).expect("표면");
		let render_target = gl.create_device_render_target(&RenderTargetDescriptor { label: "시험", colors: &[Some(RenderTargetAttachment::new_plane(texture))], depth_stencil: Some(RenderTargetAttachment::Surface(surface)), resolve_source: None }).expect("판");
		assert!(gl.read_opengl_device("시험").find_target_signature(render_target).is_some_and(|signature| signature.depth_stencil == Some(TextureFormat::Depth16)));
		// 다시 잃으면 형식과 텍스처와 표면과 판의 기억을 비운다. 한도는 처음 값 그대로다.
		GlContext::set_context_lost(true);
		assert!(gl.read_opengl_device("시험").borrow_texture_table().record_table.is_empty());
		assert!(gl.read_opengl_device("시험").borrow_format_support_cache(read_context_loss().1).support_table.is_empty());
		assert_eq!(gl.read_opengl_device("시험").find_target_signature(render_target), None);
		assert!(gl.read_opengl_device("시험").borrow_render_target_table().surface_table.is_empty());
		assert_eq!(gl.get_limits().maximum_sample_count, 4);
		GlContext::set_context_lost(false);
	}

	//==============================================================================
	/// 맡길 프로그램의 서술자.
	//==============================================================================
	fn describe_program(is_deferred: bool) -> ProgramDescriptor<'static> {
		ProgramDescriptor { label: "시험", vertex_source: "", fragment_source: "", attribute_locations: &[("vertexPosition", 0)], uniform_blocks: &[("JointBlock", 3)], is_deferred }
	}

	//==============================================================================
	/// 살아 있는 셰이더와 프로그램 수.
	//==============================================================================
	fn read_live_counts() -> (usize, usize) {
		(fake_gl::get_live_count(fake_gl::FakeGlObject::Shader), fake_gl::get_live_count(fake_gl::FakeGlObject::Program))
	}

	//==============================================================================
	/// 뒤에서 짓는 기기는 끝날 때까지 묻고 끝난 것은 다시 묻지 않는다. 바로 지은 것과 뒤에서 짓지 못하는 기기는 묻지 않고 늘 끝났다고 답한다.
	//==============================================================================
	#[test]
	fn completion_is_asked_until_done_and_only_on_parallel_devices() {
		let gl = fake_gl::create_context();
		let device = gl.read_opengl_device("시험");
		device.set_limits_for_test(DeviceLimits { has_parallel_program_build: true, ..DeviceLimits::new_unknown() });
		fake_gl::set_link_running(true);
		let program = device.create_program(&describe_program(true)).expect("맡기기");
		assert_eq!(read_live_counts(), (2, 1), "맡긴 동안 셰이더 둘을 장치가 든다");
		assert!(!device.is_program_built(program) && !device.is_program_built(program));
		assert_eq!(fake_gl::take_completion_query_count(), 2);
		fake_gl::set_link_running(false);
		assert!(device.is_program_built(program) && device.is_program_built(program));
		assert_eq!(fake_gl::take_completion_query_count(), 1, "끝난 것은 다시 묻지 않는다");
		assert_eq!(device.finish_program(program), Ok(()));
		assert_eq!(device.finish_program(program), Ok(()), "끝낸 것은 하는 일이 없다");
		assert_eq!(read_live_counts(), (0, 1));
		fake_gl::set_link_running(true);
		let immediate_program = device.create_program(&describe_program(false)).expect("바로 짓기");
		assert!(device.is_program_built(program) && device.is_program_built(immediate_program));
		device.delete_program(program);
		device.delete_program(immediate_program);
		assert_eq!((read_live_counts(), fake_gl::take_completion_query_count()), ((0, 0), 0), "데스크탑은 지울 때도 묻지 않는다");
		assert!(device.borrow_program_table().record_table.is_empty());

		let gl = fake_gl::create_context();
		let device = gl.read_opengl_device("시험");
		device.set_limits_for_test(DeviceLimits { has_parallel_program_build: false, ..DeviceLimits::new_unknown() });
		fake_gl::set_link_running(true);
		let program = device.create_program(&describe_program(true)).expect("맡기기");
		assert!(device.is_program_built(program));
		assert_eq!(fake_gl::take_completion_query_count(), 0);
		assert_eq!(device.finish_program(program), Ok(()));
	}

	//==============================================================================
	/// 맡기기도 짓지 못하면 앞서 지은 것을 지운다.
	//==============================================================================
	#[test]
	fn deferred_failure_deletes_created_objects() {
		for (object, success_count) in [(fake_gl::FakeGlObject::Shader, 0), (fake_gl::FakeGlObject::Shader, 1), (fake_gl::FakeGlObject::Program, 0)] {
			let gl = fake_gl::create_context();
			let device = gl.read_opengl_device("시험");
			fake_gl::fail_after(object, success_count);
			assert!(device.create_program(&describe_program(true)).is_err());
			assert_eq!(read_live_counts(), (0, 0), "{:?} {}", object, success_count);
			assert!(device.borrow_program_table().record_table.is_empty());
		}
	}

	//==============================================================================
	/// 컨텍스트를 잃으면 프로그램의 표를 비운다. 맡긴 것은 끝났다고 답하고, 끝내면 GL 을 부르지 않고 까닭을 준다.
	//==============================================================================
	#[test]
	fn lost_programs_are_forgotten_and_finish_with_an_error() {
		let gl = fake_gl::create_context();
		let device = gl.read_opengl_device("시험");
		device.set_limits_for_test(DeviceLimits { has_parallel_program_build: true, ..DeviceLimits::new_unknown() });
		fake_gl::set_link_running(true);
		let pending_program = device.create_program(&describe_program(true)).expect("맡기기");
		let built_program = device.create_program(&describe_program(false)).expect("바로 짓기");
		assert_eq!(device.borrow_program_table().record_table.len(), 2);
		GlContext::set_context_lost(true);
		assert!(device.borrow_program_table().record_table.is_empty());
		assert!(device.is_program_built(pending_program) && device.is_program_built(built_program));
		assert_eq!(device.finish_program(pending_program), Err(String::from("셰이더 컴파일 실패: ")));
		assert_eq!(fake_gl::take_completion_query_count(), 0);
		device.delete_program(pending_program);
		GlContext::set_context_lost(false);
		// 되살린 뒤에는 새로 지은 것만 기억한다.
		let next_program = device.create_program(&describe_program(true)).expect("맡기기");
		assert_eq!(device.borrow_program_table().record_table.keys().copied().collect::<Vec<_>>(), [next_program]);
		assert!(!device.is_program_built(next_program));
		fake_gl::set_link_running(false);
		assert_eq!(device.finish_program(next_program), Ok(()));
	}

	//==============================================================================
	/// 셰이더 미리 링크는 뒤에서 짓는 기기에서만 맡기고, 끝난 것부터 프로그램과 셰이더를 지운다.
	//==============================================================================
	#[test]
	fn shader_warmer_deletes_programs_when_done() {
		use crate::core::shaderwarmer::ShaderWarmer;
		let gl = fake_gl::create_context();
		gl.read_opengl_device("시험").set_limits_for_test(DeviceLimits { has_parallel_program_build: true, ..DeviceLimits::new_unknown() });
		fake_gl::set_link_running(true);
		let mut shader_warmer = ShaderWarmer::new(&gl, &[("", "", &[("vertexPosition", 0)]), ("", "", &[])]);
		assert_eq!(read_live_counts(), (4, 2));
		shader_warmer.update(&gl);
		assert!(!shader_warmer.is_finished());
		fake_gl::set_link_running(false);
		shader_warmer.update(&gl);
		assert!(shader_warmer.is_finished());
		assert_eq!(read_live_counts(), (0, 0));
		let gl = fake_gl::create_context();
		assert!(ShaderWarmer::new(&gl, &[("", "", &[])]).is_finished());
		assert_eq!(read_live_counts(), (0, 0));
	}

	//==============================================================================
	/// 진짜 GL 에서 한도가 GL 의 값과 같고, 형식을 묻느라 묶은 것이 그대로 되돌아온다.
	//==============================================================================
	#[cfg(target_os = "macos")]
	#[test]
	fn answers_match_gl_and_keep_bindings() {
		let gl_context = crate::core::glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트를 짓지 못함");
		crate::core::glstatecache::attach(&gl_context);
		let gl: &GlContext = &gl_context;
		let raw = gl.read_opengl("raw");
		let limits = gl.get_limits().clone();
		println!("{:?}", limits);
		let read_raw = |parameter: u32| unsafe { raw.get_parameter_i32(parameter) } as u32;
		assert_eq!([limits.maximum_texture_size, limits.maximum_cube_size, limits.maximum_volume_size, limits.maximum_array_layers], [glow::MAX_TEXTURE_SIZE, glow::MAX_CUBE_MAP_TEXTURE_SIZE, glow::MAX_3D_TEXTURE_SIZE, glow::MAX_ARRAY_TEXTURE_LAYERS].map(read_raw));
		assert_eq!([limits.maximum_fragment_samplers, limits.maximum_vertex_samplers, limits.maximum_texture_units, limits.maximum_color_attachments], [glow::MAX_TEXTURE_IMAGE_UNITS, glow::MAX_VERTEX_TEXTURE_IMAGE_UNITS, glow::MAX_COMBINED_TEXTURE_IMAGE_UNITS, glow::MAX_COLOR_ATTACHMENTS].map(read_raw));
		assert_eq!([limits.maximum_vertex_attributes, limits.maximum_uniform_block_bytes, limits.uniform_offset_alignment, limits.maximum_sample_count], [glow::MAX_VERTEX_ATTRIBS, glow::MAX_UNIFORM_BLOCK_SIZE, glow::UNIFORM_BUFFER_OFFSET_ALIGNMENT, glow::MAX_SAMPLES].map(read_raw));
		assert!(limits.maximum_texture_size >= 1024 && limits.has_timer);
		// 상태 캐시로 읽는 한도도 같은 값이다.
		assert_eq!(unsafe { gl.get_parameter_i32(glow::MAX_TEXTURE_SIZE) } as u32, limits.maximum_texture_size);
		unsafe {
			let texture = gl.create_texture().expect("텍스처");
			let draw_framebuffer = gl.create_framebuffer().expect("그리기 판");
			let read_framebuffer = gl.create_framebuffer().expect("읽기 판");
			gl.active_texture(glow::TEXTURE3);
			gl.bind_texture(glow::TEXTURE_2D, Some(texture));
			gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(draw_framebuffer));
			gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(read_framebuffer));
			let format_list = INTERNAL_FORMAT_TABLE.iter().map(|(format, _)| *format).chain([CompressedTextureFormat::Bc1Rgb, CompressedTextureFormat::Bc5, CompressedTextureFormat::Astc4x4, CompressedTextureFormat::Rgba16Float].map(|format| TextureFormat::Compressed(format, ColorSpace::Gamma)));
			for format in format_list {
				let format_support = gl.read_format_support(format);
				println!("{:?} {:?}", format, format_support);
				assert_eq!(gl.read_format_support(format), format_support, "{:?} 두 번째 물음", format);
				assert_eq!(raw.get_parameter_texture(glow::TEXTURE_BINDING_2D), Some(texture), "{:?}", format);
				assert_eq!(raw.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING), Some(draw_framebuffer), "{:?}", format);
				assert_eq!(raw.get_parameter_framebuffer(glow::READ_FRAMEBUFFER_BINDING), Some(read_framebuffer), "{:?}", format);
			}
			assert_eq!(raw.get_error(), glow::NO_ERROR);
			gl.bind_framebuffer(glow::FRAMEBUFFER, None);
			gl.delete_framebuffer(draw_framebuffer);
			gl.delete_framebuffer(read_framebuffer);
			gl.delete_texture(texture);
		}
		let half_float_support = gl.read_format_support(TextureFormat::Rgba16Float);
		assert!(half_float_support.is_render_target && half_float_support.is_filtered && half_float_support.sample_counts.iter().any(|sample_count| *sample_count >= 4));
		assert!(gl.read_format_support(TextureFormat::Depth24).is_compare_filtered);
		assert!(!gl.read_format_support(TextureFormat::R8Uint).is_filtered);
		// 색으로 푸는 형식이 없는 꼴은 색으로 읽지 못한다.
		assert!(!gl.read_format_support(TextureFormat::Compressed(CompressedTextureFormat::Bc5, ColorSpace::Linear)).is_sampled);
	}

	//==============================================================================
	/// 데스크탑의 글에 샘플러에 붙은 정밀도가 남지 않고, 줄 번호와 나머지는 그대로다.
	//==============================================================================
	#[cfg(not(target_arch = "wasm32"))]
	#[test]
	fn desktop_sources_drop_sampler_precision() {
		let source = "#version 300 es\nprecision highp float;\nprecision highp sampler2DShadow;\r\n\tprecision mediump usampler2D; // 정수\nprecision highp int;\nuniform highp sampler2D colorMap;\nfloat read(highp  sampler2DShadow map, highp vec2 uv, lowp isampler2D ids);\nprecision highp sampler3D;";
		assert_eq!(super::read_opengl_source(source), "#version 330 core\nprecision highp float;\n\r\n\t // 정수\nprecision highp int;\nuniform sampler2D colorMap;\nfloat read(sampler2DShadow map, highp vec2 uv, isampler2D ids);\n");
		// 한 줄에 문장이나 주석이 함께 있는 것, 문장이 여러 줄인 것, 샘플러가 아닌 것.
		for (source, expected) in [
			("precision highp float; precision highp sampler2D; precision highp int;", "precision highp float;  precision highp int;"),
			("precision highp sampler2D; /* 설명 */", " /* 설명 */"),
			("precision highp sampler2D;precision highp sampler3D ;x", "x"),
			("precision\nhighp\nsampler2D;\nx", "\n\n\nx"),
			("uniform highp vec4 color; uniform sampler2D highp_map;", "uniform highp vec4 color; uniform sampler2D highp_map;"),
		] {
			assert_eq!(super::read_opengl_source(source), expected);
		}
	}
}
