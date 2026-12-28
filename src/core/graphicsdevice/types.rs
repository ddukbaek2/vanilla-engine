//==============================================================================
//! 그래픽 장치의 타입. (손잡이, 형식, 자원과 파이프라인과 패스의 서술자, 능력값)
//! - 값의 뜻은 GL 과 같다. 깊이는 -1 ~ 1, 텍스처와 판의 첫 행은 아래다. 다른 백엔드는 셰이더를 옮길 때와 화면에 낼 때 제 좌표로 바꾼다.
//! - 손잡이는 이미 공개된 GL 손잡이(GlTexture 같은 것)에 백엔드가 쓸 이름을 하나 더 붙인 것이다. 네이티브에서는 0 이 아닌 32 비트 수 하나라 어느 백엔드든 제 번호로 짓는다. (DeviceHandle, 유니폼의 자리는 DeviceUniformLocation)
//!
//! # 예제
//! 행 하나의 바이트 셈하기
//! ```rust
//! use vanilla::graphicsdevice::TextureFormat;
//! use vanilla::{ColorSpace, CompressedTextureFormat};
//!
//! assert_eq!(TextureFormat::Rgba16Float.compute_row_byte_count(100), 800);
//! let compressed = TextureFormat::Compressed(CompressedTextureFormat::Bc7, ColorSpace::Linear);
//! assert_eq!((compressed.compute_row_byte_count(100), compressed.compute_row_count(100)), (400, 25));
//! ```
//==============================================================================
use crate::core::colorspace::ColorSpace;
use crate::core::compressedtexture::CompressedTextureFormat;
use crate::core::graphic::{GlBuffer, GlFramebuffer, GlProgram, GlTexture, GlUniformLocation, GlVertexArray};
use crate::graphics3d::stencilstate::{CompareFunction, StencilOperation};
use std::hash::{Hash, Hasher};
#[cfg(not(target_arch = "wasm32"))]
use std::num::NonZeroU32;

//==============================================================================
// 손잡이.
//==============================================================================
/// 텍스처의 손잡이.
pub type TextureHandle = GlTexture;
/// 샘플러의 손잡이.
pub type SamplerHandle = <glow::Context as glow::HasContext>::Sampler;
/// 버퍼의 손잡이.
pub type BufferHandle = GlBuffer;
/// 정점 묶음의 손잡이.
pub type VertexInputHandle = GlVertexArray;
/// 프로그램의 손잡이.
pub type ProgramHandle = GlProgram;
/// 유니폼 자리의 손잡이.
pub type UniformLocationHandle = GlUniformLocation;
/// 표면의 손잡이. (셰이더가 읽지 않는 판)
pub type SurfaceHandle = <glow::Context as glow::HasContext>::Renderbuffer;
/// 렌더 판의 손잡이.
pub type RenderTargetHandle = GlFramebuffer;
/// GPU 시간 재기의 손잡이.
pub type TimerHandle = <glow::Context as glow::HasContext>::Query;

//==============================================================================
/// 백엔드가 자원 번호로 손잡이를 짓고 되읽는 길. (네이티브만, 웹의 손잡이는 밖에서 지을 수 없다)
/// - 버퍼와 정점 묶음의 번호는 0x8000_0000 아래를 쓴다. 그 위는 앞단이 GL 식으로 지은 것의 이름에 쓰고 장치에는 넘기지 않는다. (drawcontext/vertexmemory.rs)
///
/// # 예제
/// 자원 번호로 텍스처의 손잡이를 짓고 되읽기
/// ```rust
/// use std::num::NonZeroU32;
/// use vanilla::graphicsdevice::{DeviceHandle, TextureHandle};
///
/// let texture = TextureHandle::from_index(NonZeroU32::new(7).unwrap());
/// assert_eq!(texture.read_index().get(), 7);
/// ```
//==============================================================================
#[cfg(not(target_arch = "wasm32"))]
pub trait DeviceHandle: Copy {
	//==============================================================================
	/// 자원 번호로 손잡이 짓기.
	///
	/// # 인자
	/// - `index`: 자원 번호.
	///
	/// # 돌려줌
	/// 손잡이.
	//==============================================================================
	fn from_index(index: NonZeroU32) -> Self;

	//==============================================================================
	/// 손잡이의 자원 번호.
	///
	/// # 돌려줌
	/// 자원 번호.
	//==============================================================================
	fn read_index(self) -> NonZeroU32;
}

/// 손잡이마다의 DeviceHandle. (glow 의 네이티브 손잡이는 0 이 아닌 32 비트 수 하나를 든 꼴이다)
#[cfg(not(target_arch = "wasm32"))]
macro_rules! implement_device_handle {
	($($handle_type:ident),*) => {
		$(
			impl DeviceHandle for glow::$handle_type {
				fn from_index(index: NonZeroU32) -> Self {
					glow::$handle_type(index)
				}

				fn read_index(self) -> NonZeroU32 {
					self.0
				}
			}
		)*
	};
}

#[cfg(not(target_arch = "wasm32"))]
implement_device_handle!(NativeTexture, NativeSampler, NativeBuffer, NativeVertexArray, NativeProgram, NativeRenderbuffer, NativeFramebuffer, NativeQuery);

//==============================================================================
/// 백엔드가 제 번호로 유니폼의 자리를 짓고 되읽는 길. (DeviceHandle 과 같고 0 도 된다, 네이티브만)
///
/// # 예제
/// 유니폼의 번호를 자리에 담고 되읽기
/// ```rust
/// use vanilla::graphicsdevice::{DeviceUniformLocation, UniformLocationHandle};
///
/// let location = UniformLocationHandle::from_index(0);
/// assert_eq!(location.read_index(), 0);
/// ```
//==============================================================================
#[cfg(not(target_arch = "wasm32"))]
pub trait DeviceUniformLocation {
	//==============================================================================
	/// 번호로 자리 짓기.
	///
	/// # 인자
	/// - `index`: 백엔드가 정한 번호. (0 도 된다)
	///
	/// # 돌려줌
	/// 유니폼의 자리.
	//==============================================================================
	fn from_index(index: u32) -> Self;

	//==============================================================================
	/// 자리의 번호.
	///
	/// # 돌려줌
	/// 지을 때 준 번호.
	//==============================================================================
	fn read_index(&self) -> u32;
}

#[cfg(not(target_arch = "wasm32"))]
impl DeviceUniformLocation for glow::NativeUniformLocation {
	fn from_index(index: u32) -> glow::NativeUniformLocation {
		glow::NativeUniformLocation(index)
	}

	fn read_index(&self) -> u32 {
		self.0
	}
}

//==============================================================================
/// 텍스처와 판의 형식. (엔진이 쓰는 것 모두)
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextureFormat {
	/// 한 채널 8 비트.
	R8Unorm,
	/// 한 채널 8 비트 정수.
	R8Uint,
	/// 두 채널 16 비트 정수.
	Rg16Uint,
	/// 네 채널 16 비트 정수.
	Rgba16Uint,
	/// 네 채널 8 비트.
	Rgba8Unorm,
	/// 네 채널 8 비트, sRGB 로 담는다. (알파는 그대로)
	/// - 셰이더가 읽으면 선형 값으로 푼 뒤 거른다. 밉맵도 선형에서 평균한다.
	/// - 판에 붙여 그리면 셰이더가 낸 선형 값을 sRGB 로 바꿔 담는다. 섞기는 판의 값을 선형으로 풀어 선형에서 한다. 비우는 색도 선형 값이다. Metal 과 DirectX 12 와 WebGL2 는 형식이 그렇게 하고, 데스크탑 OpenGL 은 이 형식의 판을 묶는 동안만 GL_FRAMEBUFFER_SRGB 를 켠다.
	/// - read_target 이 주는 바이트와 write_texture 가 받는 바이트는 담긴 그대로(sRGB)다.
	/// - 색 판이 여럿인 판에는 붙이지 않는다. (맥의 OpenGL 은 비운 뒤 그 색 판을 빼고 그리면 비운 색을 바꾸지 않고 담는다)
	Rgba8UnormSrgb,
	/// 색 세 채널 10 비트와 알파 2 비트. (엔진은 이 형식의 창을 떠 둘 때만 쓴다)
	Rgb10A2Unorm,
	/// 네 채널 반 정밀도 실수.
	Rgba16Float,
	/// 네 채널 실수.
	Rgba32Float,
	/// 세 채널 8 비트. (GL 만 그대로다, 세 채널이 없는 백엔드는 네 채널로 짓고 알파를 1 로 채운다)
	Rgb8Unorm,
	/// 세 채널 반 정밀도 실수. (위와 같다)
	Rgb16Float,
	/// 세 채널 실수. (올리는 바이트의 형식으로만 쓴다, 세 채널 반 정밀도 실수 텍스처에 준다. 세 채널이 없는 Metal 과 DirectX 12 의 백엔드는 올릴 때 네 채널로 풀고 알파를 1 로 채운다)
	Rgb32Float,
	/// 깊이 16 비트.
	Depth16,
	/// 깊이 24 비트. (없는 백엔드는 32 비트 실수로 짓는다)
	Depth24,
	/// 깊이 24 비트와 스텐실 8 비트. (없는 백엔드는 깊이를 32 비트 실수로 짓는다)
	Depth24Stencil8,
	/// 압축 텍스처 파일(KTX2)의 꼴. (색 공간이 Gamma 면 값 그대로 읽는 형식, Linear 면 읽을 때 sRGB 를 선형으로 푸는 형식)
	Compressed(CompressedTextureFormat, ColorSpace),
}

impl TextureFormat {
	//==============================================================================
	/// 블록 하나의 가로, 세로(텍셀)와 바이트. (압축하지 않은 형식은 텍셀 하나가 블록 하나다)
	/// - 깊이 24 비트는 32 비트 정수 하나로 올린다. (값은 위쪽 24 비트)
	///
	/// # 돌려줌
	/// (가로, 세로, 바이트).
	//==============================================================================
	pub fn read_block_size(self) -> (u32, u32, u32) {
		match self {
			TextureFormat::R8Unorm | TextureFormat::R8Uint => (1, 1, 1),
			TextureFormat::Depth16 => (1, 1, 2),
			TextureFormat::Rgb8Unorm => (1, 1, 3),
			TextureFormat::Rg16Uint | TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb | TextureFormat::Rgb10A2Unorm | TextureFormat::Depth24 | TextureFormat::Depth24Stencil8 => (1, 1, 4),
			TextureFormat::Rgb16Float => (1, 1, 6),
			TextureFormat::Rgba16Uint | TextureFormat::Rgba16Float => (1, 1, 8),
			TextureFormat::Rgb32Float => (1, 1, 12),
			TextureFormat::Rgba32Float => (1, 1, 16),
			TextureFormat::Compressed(compressed_format, _) => compressed_format.read_block_size(),
		}
	}

	//==============================================================================
	/// 깊이 형식인지. (스텐실이 붙은 것도, 판의 깊이 자리에 붙인다)
	///
	/// # 돌려줌
	/// 깊이 형식이면 true.
	//==============================================================================
	pub const fn is_depth(self) -> bool {
		matches!(self, TextureFormat::Depth16 | TextureFormat::Depth24 | TextureFormat::Depth24Stencil8)
	}

	//==============================================================================
	/// 정수 형식인지. (셰이더가 정수로 읽고 쓴다, 판으로 그리면 섞지 않는다)
	///
	/// # 돌려줌
	/// 정수 형식이면 true.
	//==============================================================================
	pub const fn is_integer(self) -> bool {
		matches!(self, TextureFormat::R8Uint | TextureFormat::Rg16Uint | TextureFormat::Rgba16Uint)
	}

	//==============================================================================
	/// 0 ~ 1 로 자르는 색 형식인지.
	///
	/// # 돌려줌
	/// 자르는 형식이면 true. (실수와 정수와 깊이 형식은 false)
	//==============================================================================
	pub const fn is_normalized(self) -> bool {
		matches!(self, TextureFormat::R8Unorm | TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb | TextureFormat::Rgb10A2Unorm | TextureFormat::Rgb8Unorm)
	}

	//==============================================================================
	/// 스텐실이 붙은 형식인지.
	///
	/// # 돌려줌
	/// 스텐실이 있으면 true.
	//==============================================================================
	pub const fn has_stencil(self) -> bool {
		matches!(self, TextureFormat::Depth24Stencil8)
	}

	//==============================================================================
	/// 행 하나의 바이트. (행 사이에 빈틈이 없을 때, 압축 형식은 블록 한 줄)
	///
	/// # 인자
	/// - `width`: 가로. (텍셀)
	///
	/// # 돌려줌
	/// 바이트 수.
	//==============================================================================
	pub fn compute_row_byte_count(self, width: u32) -> usize {
		let (block_width, _, block_byte_count) = self.read_block_size();
		width.div_ceil(block_width) as usize * block_byte_count as usize
	}

	//==============================================================================
	/// 그 높이의 행 수. (압축 형식은 블록 줄 수)
	///
	/// # 인자
	/// - `height`: 세로. (텍셀)
	///
	/// # 돌려줌
	/// 행 수.
	//==============================================================================
	pub fn compute_row_count(self, height: u32) -> usize {
		height.div_ceil(self.read_block_size().1) as usize
	}
}

//==============================================================================
/// 텍스처의 꼴.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextureShape {
	/// 2D 한 장.
	Flat,
	/// 큐브. (면 여섯, 차례는 +X, -X, +Y, -Y, +Z, -Z)
	Cube,
	/// 2D 배열. (층 수)
	Array(u32),
	/// 3D. (깊이)
	Volume(u32),
}

//==============================================================================
/// 텍스처의 쓰임. (지을 때 정한다)
///
/// # 예제
/// 그리고 읽고 밉맵을 짓는 텍스처의 쓰임
/// ```rust
/// use vanilla::graphicsdevice::TextureUsage;
///
/// let usage = TextureUsage { is_sampled: true, is_render_target: true, is_mipmap_generated: true, ..TextureUsage::default() };
/// assert!(!usage.is_copied);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TextureUsage {
	/// 셰이더가 읽는다.
	pub is_sampled: bool,
	/// 렌더 판에 붙인다.
	pub is_render_target: bool,
	/// 복사나 읽기의 원본, 대상이 된다.
	/// - 렌더 판에 붙이는 텍스처(is_render_target)는 이것이 없어도 옮기고 풀고 읽는다. GL 식의 옮기기가 어느 판에나 올 수 있다.
	/// - 이것만 있는 텍스처도 렌더 판에 붙여 옮기고 읽을 수 있다. 그 판의 패스는 열지 않는다. (그림의 픽셀을 되읽을 때)
	pub is_copied: bool,
	/// 0 단계 아래를 generate_mipmap 으로 짓는다. (GL 은 이때 단계의 자리도 잡으므로, 지을 때 0 단계만 잡는다. 렌더 판에 붙이는 텍스처는 아래 단계에도 그릴 수 있어 모두 잡는다)
	pub is_mipmap_generated: bool,
}

//==============================================================================
/// 밉 단계 사이의 거르기.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MipmapFilter {
	/// 밉맵을 읽지 않는다.
	None,
	/// 가까운 단계 하나.
	Nearest,
	/// 두 단계 사이를 섞는다.
	Linear,
}

//==============================================================================
/// 텍스처 좌표가 0 ~ 1 을 벗어났을 때.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WrapMode {
	/// 가장자리 텍셀로 멈춘다.
	ClampToEdge,
	/// 되풀이한다.
	Repeat,
	/// 뒤집어 되풀이한다.
	MirroredRepeat,
}

//==============================================================================
/// 샘플러의 값.
///
/// # 예제
/// 그림자 지도를 견주며 읽는 샘플러
/// ```rust
/// use vanilla::graphicsdevice::{MipmapFilter, SamplerDescriptor, WrapMode};
/// use vanilla::CompareFunction;
///
/// let sampler = SamplerDescriptor { compare: Some(CompareFunction::LessEqual), ..SamplerDescriptor::new(true, MipmapFilter::None, WrapMode::ClampToEdge) };
/// assert_eq!(sampler.level_range, SamplerDescriptor::ALL_LEVELS);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SamplerDescriptor {
	/// 늘릴 때 선형으로 거른다.
	pub is_magnify_linear: bool,
	/// 줄일 때 선형으로 거른다.
	pub is_minify_linear: bool,
	/// 밉 단계 사이의 거르기.
	pub mipmap: MipmapFilter,
	/// 가로, 세로, 깊이 방향의 감싸기. (깊이 방향은 큐브와 3D 텍스처, 따로 묶는 샘플러만 쓴다)
	pub wrap: [WrapMode; 3],
	/// 깊이 견주기. (None 이면 값을 그대로 읽는다)
	pub compare: Option<CompareFunction>,
	/// 이방성의 가장 큰 값. (1 이하면 끔, 장치가 한도로 자르고 이방성이 없는 기기에서는 보지 않는다)
	pub maximum_anisotropy: f32,
	/// 읽을 밉 단계의 처음과 끝. (GL 의 BASE_LEVEL 과 MAX_LEVEL, 텍스처에 붙은 샘플러만 쓴다)
	pub level_range: [u8; 2],
	/// 고른 밉 단계를 자르는 가장 작은 값과 가장 큰 값. (GL 의 MIN_LOD 와 MAX_LOD, level_range 의 처음 단계가 0 이다)
	/// - Metal 은 MTLSamplerDescriptor 의 lodMinClamp 와 lodMaxClamp, DirectX 12 는 D3D12_SAMPLER_DESC 의 MinLOD 와 MaxLOD 다. 두 쪽 다 0 보다 작은 값은 0 으로 본다.
	pub lod_range: [f32; 2],
}

impl SamplerDescriptor {
	/// 처음부터 끝까지의 밉 단계. (끝이 u8::MAX 면 텍스처의 마지막 단계까지다)
	pub const ALL_LEVELS: [u8; 2] = [0, u8::MAX];
	/// 자르지 않는 밉 단계의 값. (GL 의 처음 값)
	pub const ALL_LODS: [f32; 2] = [-1000.0, 1000.0];

	//==============================================================================
	/// 늘릴 때와 줄일 때를 같게 거르는 샘플러. (모든 방향을 같게 감싸고, 견주지 않고, 이방성이 없고, 모든 단계를 읽는다)
	///
	/// # 인자
	/// - `is_linear`: 선형으로 거를지. (아니면 가까운 텍셀)
	/// - `mipmap`: 밉 단계 사이의 거르기.
	/// - `wrap`: 감싸기.
	///
	/// # 돌려줌
	/// 샘플러의 값.
	//==============================================================================
	pub const fn new(is_linear: bool, mipmap: MipmapFilter, wrap: WrapMode) -> SamplerDescriptor {
		SamplerDescriptor { is_magnify_linear: is_linear, is_minify_linear: is_linear, mipmap, wrap: [wrap; 3], compare: None, maximum_anisotropy: 1.0, level_range: SamplerDescriptor::ALL_LEVELS, lod_range: SamplerDescriptor::ALL_LODS }
	}
}

//==============================================================================
/// 지을 때 채울 바이트.
///
/// # 예제
/// 밉 단계 둘을 채운 텍스처 짓기
/// ```rust
/// use vanilla::graphicsdevice::{GraphicsDevice, MipmapFilter, NullDevice, SamplerDescriptor, TextureData, TextureDescriptor, TextureFormat, WrapMode};
///
/// let device = NullDevice::new(1);
/// let (base, half) = (vec![255u8; 2 * 2 * 4], vec![128u8; 4]);
/// let sampler = SamplerDescriptor::new(true, MipmapFilter::Linear, WrapMode::Repeat);
/// let texture = device.create_texture(&TextureDescriptor {
/// 	level_count: 2,
/// 	initial_data: Some(TextureData { format: TextureFormat::Rgba8Unorm, image_list: &[&base, &half] }),
/// 	..TextureDescriptor::new_plane("checker", TextureFormat::Rgba8Unorm, [2, 2], sampler)
/// });
/// assert!(texture.is_ok());
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub struct TextureData<'a> {
	/// 바이트의 형식. (텍스처의 형식과 같다. 반 정밀도 실수 텍스처에는 채널 수가 같은 Rgba32Float 나 Rgb32Float 도 주고, 줄이는 것은 장치가 한다)
	pub format: TextureFormat,
	/// 장마다의 바이트. (0 단계부터 단계마다, 큐브는 단계마다 면 여섯, 배열과 3D 는 단계마다 층을 이어 붙인 하나, 행 사이에 빈틈이 없고 첫 행이 아래)
	/// - 단계 수보다 적게 주면 나머지 단계의 내용은 처음 바이트를 주지 않은 것과 같다. (TextureDescriptor 의 initial_data)
	pub image_list: &'a [&'a [u8]],
}

//==============================================================================
/// 지을 텍스처.
///
/// # 예제
/// 그려서 읽는 실수 판의 텍스처
/// ```rust
/// use vanilla::graphicsdevice::{GraphicsDevice, MipmapFilter, NullDevice, SamplerDescriptor, TextureDescriptor, TextureFormat, WrapMode};
///
/// let device = NullDevice::new(1);
/// let sampler = SamplerDescriptor::new(true, MipmapFilter::None, WrapMode::ClampToEdge);
/// let descriptor = TextureDescriptor::new_target_plane("scene color", TextureFormat::Rgba16Float, [1280, 720], sampler);
/// assert!(descriptor.usage.is_sampled && descriptor.usage.is_render_target);
/// let texture = device.create_texture(&descriptor).unwrap();
/// device.delete_texture(texture);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub struct TextureDescriptor<'a> {
	/// 이름. (디버그 도구에 보인다)
	pub label: &'a str,
	/// 꼴.
	pub shape: TextureShape,
	/// 형식.
	pub format: TextureFormat,
	/// 가로와 세로. (픽셀, 0 단계)
	/// - 압축 형식의 크기가 블록의 배수가 아닐 수 있다. (게임의 KTX2 파일) DirectX 12 는 기기가 UnalignedBlockTexturesSupported 를 알릴 때만 그대로 짓는다.
	pub size: [u32; 2],
	/// 밉 단계 수.
	pub level_count: u32,
	/// 표본 수. (1 만 받는다, 멀티샘플 판은 SurfaceDescriptor 로 짓는다)
	pub sample_count: u32,
	/// 쓰임.
	pub usage: TextureUsage,
	/// 텍스처에 붙은 샘플러. (유닛에 따로 묶은 샘플러가 있으면 그것이 이긴다)
	pub sampler: SamplerDescriptor,
	/// 저장소를 한 번에 잡아 크기와 형식을 굳힌다. (GL 의 glTexStorage, 없는 GL 3.3 은 단계마다 빈 glTexImage 로 잡는다, 다른 백엔드는 늘 굳는다)
	pub is_storage_immutable: bool,
	/// 처음 채울 바이트. (None 이면 렌더 판에 붙이거나 옮겨 쓰는 텍스처는 WebGL 처럼 색 0, 깊이 1, 스텐실 0 이고, 읽기만 하는 텍스처의 내용은 정해지지 않는다)
	pub initial_data: Option<TextureData<'a>>,
}

impl<'a> TextureDescriptor<'a> {
	//==============================================================================
	/// 셰이더가 읽는 2D 한 장. (밉맵 없음, 처음 바이트 없음, 나머지 칸은 구조체 갱신 문법으로 바꾼다)
	///
	/// # 인자
	/// - `label`: 이름.
	/// - `format`: 형식.
	/// - `size`: 가로와 세로. (픽셀)
	/// - `sampler`: 텍스처에 붙은 샘플러.
	///
	/// # 돌려줌
	/// 지을 텍스처.
	//==============================================================================
	pub const fn new_plane(label: &'a str, format: TextureFormat, size: [u32; 2], sampler: SamplerDescriptor) -> TextureDescriptor<'a> {
		TextureDescriptor {
			label,
			shape: TextureShape::Flat,
			format,
			size,
			level_count: 1,
			sample_count: 1,
			usage: TextureUsage { is_sampled: true, is_render_target: false, is_copied: false, is_mipmap_generated: false },
			sampler,
			is_storage_immutable: false,
			initial_data: None,
		}
	}

	//==============================================================================
	/// 렌더 판에 붙이고 셰이더가 읽는 2D 한 장. (밉맵 없음, 나머지 칸은 구조체 갱신 문법으로 바꾼다)
	///
	/// # 인자
	/// - `label`: 이름.
	/// - `format`: 형식.
	/// - `size`: 가로와 세로. (픽셀)
	/// - `sampler`: 텍스처에 붙은 샘플러.
	///
	/// # 돌려줌
	/// 지을 텍스처.
	//==============================================================================
	pub const fn new_target_plane(label: &'a str, format: TextureFormat, size: [u32; 2], sampler: SamplerDescriptor) -> TextureDescriptor<'a> {
		TextureDescriptor { usage: TextureUsage { is_sampled: true, is_render_target: true, is_copied: false, is_mipmap_generated: false }, ..TextureDescriptor::new_plane(label, format, size, sampler) }
	}

	//==============================================================================
	/// 지을 때 비워야 하는 텍스처인지. (백엔드가 create_texture 에서 묻는다)
	/// - 렌더 판에 붙이거나 옮겨 쓰는 텍스처(is_render_target, is_copied)의 처음 내용은 색 0, 깊이 1, 스텐실 0 이다. 처음 바이트가 모든 단계를 채우면 비울 것이 없다. 압축 형식은 그릴 수 없어 비우지 않는다.
	///
	/// # 돌려줌
	/// 비워야 하면 true.
	///
	/// # 예제
	/// 바이트 없이 지은 판과 바이트로 채운 판
	/// ```rust
	/// use vanilla::graphicsdevice::{MipmapFilter, SamplerDescriptor, TextureData, TextureDescriptor, TextureFormat, WrapMode};
	///
	/// let sampler = SamplerDescriptor::new(true, MipmapFilter::None, WrapMode::ClampToEdge);
	/// let empty = TextureDescriptor::new_target_plane("scene color", TextureFormat::Rgba8Unorm, [1, 1], sampler);
	/// assert!(empty.needs_clear());
	/// let filled = TextureDescriptor { initial_data: Some(TextureData { format: TextureFormat::Rgba8Unorm, image_list: &[&[255; 4]] }), ..empty };
	/// assert!(!filled.needs_clear());
	/// ```
	//==============================================================================
	pub fn needs_clear(&self) -> bool {
		if !(self.usage.is_render_target || self.usage.is_copied) || matches!(self.format, TextureFormat::Compressed(_, _)) {
			return false;
		}
		// 판에 붙이지 않고 밉맵을 짓는 텍스처의 아래 단계는 generate_mipmap 이 채운다.
		let empty_level_count = if self.usage.is_mipmap_generated && !self.usage.is_render_target { 1 } else { self.level_count.max(1) };
		let level_image_count = if self.shape == TextureShape::Cube { 6 } else { 1 };
		let filled_level_count = self.initial_data.map_or(0, |initial_data| initial_data.image_list.len() as u32 / level_image_count);
		filled_level_count < empty_level_count
	}
}

//==============================================================================
/// 텍스처 안의 네모.
///
/// # 예제
/// 큐브의 한 면에 바이트 쓰기
/// ```rust
/// use vanilla::graphicsdevice::{GraphicsDevice, MipmapFilter, NullDevice, SamplerDescriptor, TextureDescriptor, TextureFormat, TextureRegion, TextureShape, WrapMode};
///
/// let device = NullDevice::new(1);
/// let sampler = SamplerDescriptor::new(true, MipmapFilter::None, WrapMode::ClampToEdge);
/// let cube = device.create_texture(&TextureDescriptor { shape: TextureShape::Cube, ..TextureDescriptor::new_plane("sky", TextureFormat::Rgba8Unorm, [4, 4], sampler) }).unwrap();
/// let region = TextureRegion { level: 0, layer: 5, origin: [0, 0], size: [4, 4] };
/// let row_byte_count = TextureFormat::Rgba8Unorm.compute_row_byte_count(region.size[0]);
/// device.write_texture(cube, &region, TextureFormat::Rgba8Unorm, &[0; 64], row_byte_count);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextureRegion {
	/// 밉 단계.
	pub level: u32,
	/// 큐브의 면, 배열의 층, 3D 의 깊이.
	pub layer: u32,
	/// 왼쪽 아래. (텍셀)
	pub origin: [u32; 2],
	/// 가로와 세로. (텍셀)
	pub size: [u32; 2],
}

//==============================================================================
/// 버퍼의 종류.
/// - 거의 언제나 이 쓰임으로만 걸린다. 다만 앞단이 GL 식으로 받은 버퍼는 처음 내용을 넣은 대상의 종류로 짓고, 뒤에 다른 쓰임으로 걸 수 있다. (정점으로 올린 것을 색인으로 거는 것은 GL 에서 된다)
///   Metal 의 MTLBuffer 는 쓰임을 가리지 않는다. DirectX 12 의 백엔드는 버퍼를 COMMON 상태로 두어 쓰임마다 저절로 옮겨 가게 하고, 유니폼으로도 걸 수 있게 크기를 256 의 배수로 올려 짓는다.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BufferKind {
	/// 정점.
	Vertex,
	/// 색인.
	Index,
	/// 유니폼 블록.
	Uniform,
}

//==============================================================================
/// 버퍼를 고치는 잦기. (백엔드가 버퍼를 둘 메모리와, GPU 가 읽는 중에 고칠 때의 길을 고르는 데 쓴다)
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BufferUpdate {
	/// 거의 고치지 않는다. (한 번 올려 오래 그리는 정점과 색인, 고칠 수는 있다)
	Rarely,
	/// 가끔 고친다.
	Sometimes,
	/// 프레임마다 고친다.
	EveryFrame,
	/// 프레임마다 고치되 엔진이 버퍼 여럿을 돌려 써, 쓰는 자리를 GPU 가 거의 언제나 다 읽었다. (바로 써도 될 때가 많다는 힌트다)
	/// - 약속은 아니다. 3D 렌더러는 화면이 아니라 장면을 그린 수를 세어, 한 화면에 장면을 아주 많이 그리면 아직 도는 프레임이 읽는 자리로 돌아올 수 있다. 백엔드는 버퍼를 마지막에 읽은 프레임을 기억해, 아직 돌면 다른 버퍼처럼 새 자리에 쓴다.
	Cycled,
}

//==============================================================================
/// 지을 버퍼.
///
/// # 예제
/// 채운 버퍼와 빈 버퍼
/// ```rust
/// use vanilla::graphicsdevice::{BufferDescriptor, BufferKind, BufferUpdate, GraphicsDevice, NullDevice};
///
/// let device = NullDevice::new(1);
/// let indices: [u8; 6] = [0, 0, 1, 0, 2, 0];
/// let index_buffer = device.create_buffer(&BufferDescriptor::new_filled("indices", BufferKind::Index, BufferUpdate::Rarely, &indices)).unwrap();
/// let uniform_buffer = device.create_buffer(&BufferDescriptor::new_empty("frame", BufferKind::Uniform, BufferUpdate::EveryFrame, 256)).unwrap();
/// assert_eq!((device.read_buffer(index_buffer).len(), device.read_buffer(uniform_buffer).len()), (6, 256));
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub struct BufferDescriptor<'a> {
	/// 이름. (디버그 도구에 보인다)
	pub label: &'a str,
	/// 종류.
	pub kind: BufferKind,
	/// 고치는 잦기.
	pub update: BufferUpdate,
	/// 크기. (바이트, 0 이고 처음 바이트가 없으면 저장소는 나머지를 버리는 첫 쓰기가 잡는다)
	pub byte_count: usize,
	/// 처음 채울 바이트. (byte_count 와 길이가 같다, None 이면 내용이 정해지지 않는다)
	pub initial_bytes: Option<&'a [u8]>,
}

impl<'a> BufferDescriptor<'a> {
	//==============================================================================
	/// 바이트를 채운 버퍼의 서술자.
	///
	/// # 인자
	/// - `label`: 이름.
	/// - `kind`: 종류.
	/// - `update`: 고치는 잦기.
	/// - `bytes`: 처음 채울 바이트. (이 길이가 버퍼의 크기다)
	///
	/// # 돌려줌
	/// 서술자.
	//==============================================================================
	pub const fn new_filled(label: &'a str, kind: BufferKind, update: BufferUpdate, bytes: &'a [u8]) -> BufferDescriptor<'a> {
		BufferDescriptor { label, kind, update, byte_count: bytes.len(), initial_bytes: Some(bytes) }
	}

	//==============================================================================
	/// 비운 버퍼의 서술자.
	///
	/// # 인자
	/// - `label`: 이름.
	/// - `kind`: 종류.
	/// - `update`: 고치는 잦기.
	/// - `byte_count`: 크기. (바이트, 0 이면 저장소는 첫 쓰기가 잡는다)
	///
	/// # 돌려줌
	/// 서술자.
	//==============================================================================
	pub const fn new_empty(label: &'a str, kind: BufferKind, update: BufferUpdate, byte_count: usize) -> BufferDescriptor<'a> {
		BufferDescriptor { label, kind, update, byte_count, initial_bytes: None }
	}
}

//==============================================================================
/// 정점 속성 하나의 꼴.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VertexFormat {
	/// 실수 하나.
	Float1,
	/// 실수 둘.
	Float2,
	/// 실수 셋.
	Float3,
	/// 실수 넷.
	Float4,
	/// 16 비트 정수 넷. (셰이더가 정수로 읽는다)
	Uint16x4,
	/// 16 비트 정수 넷. (셰이더가 실수로 읽는다, 7 은 7.0. 스킨 모형의 관절 번호가 쓴다)
	/// - Metal 은 MTLVertexFormatUShort4 를 float4 속성에 걸면 그대로 된다.
	/// - DirectX 12 에는 이 꼴이 없다. 백엔드는 DXGI_FORMAT_R16G16B16A16_UINT 로 걸고, 셰이더를 구울 때 그 속성을 uint4 로 받아 float4 로 바꾼다.
	Uscaled16x4,
	/// 8 비트 넷. (셰이더가 0 ~ 1 로 읽는다)
	Unorm8x4,
}

impl VertexFormat {
	//==============================================================================
	/// 실수 몇 개의 꼴.
	///
	/// # 인자
	/// - `component_count`: 실수의 수. (1 ~ 4, 밖의 수는 가까운 쪽으로 자른다)
	///
	/// # 돌려줌
	/// 꼴.
	//==============================================================================
	pub const fn new_float(component_count: usize) -> VertexFormat {
		match component_count {
			0 | 1 => VertexFormat::Float1,
			2 => VertexFormat::Float2,
			3 => VertexFormat::Float3,
			_ => VertexFormat::Float4,
		}
	}

	//==============================================================================
	/// 속성 하나의 바이트 수.
	///
	/// # 돌려줌
	/// 바이트 수.
	//==============================================================================
	pub const fn read_byte_count(self) -> u32 {
		match self {
			VertexFormat::Float1 | VertexFormat::Unorm8x4 => 4,
			VertexFormat::Float2 | VertexFormat::Uint16x4 | VertexFormat::Uscaled16x4 => 8,
			VertexFormat::Float3 => 12,
			VertexFormat::Float4 => 16,
		}
	}
}

//==============================================================================
/// 정점 속성 하나.
///
/// # 예제
/// 첫 칸의 12 바이트 뒤에 있는 색 넷
/// ```rust
/// use vanilla::graphicsdevice::{VertexAttribute, VertexFormat};
///
/// let color = VertexAttribute { location: 1, buffer_slot: 0, format: VertexFormat::Unorm8x4, offset: 12 };
/// assert_eq!(color.offset + color.format.read_byte_count(), 16);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct VertexAttribute {
	/// 셰이더의 속성 자리.
	pub location: u32,
	/// 읽을 버퍼의 칸.
	pub buffer_slot: u32,
	/// 꼴.
	pub format: VertexFormat,
	/// 걸음 안의 자리. (바이트, 4 의 배수이고 속성이 한 걸음을 넘지 않는다)
	pub offset: u32,
}

//==============================================================================
/// 정점 버퍼 칸 하나의 걸음.
///
/// # 예제
/// 인스턴스마다 넘어가는 행렬의 칸
/// ```rust
/// use vanilla::graphicsdevice::VertexBufferLayout;
///
/// let instance_layout = VertexBufferLayout { stride: 64, is_per_instance: true };
/// assert_eq!(instance_layout.stride % 4, 0);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct VertexBufferLayout {
	/// 걸음. (바이트, 4 의 배수)
	pub stride: u32,
	/// 정점이 아니라 인스턴스마다 넘어간다.
	pub is_per_instance: bool,
}

//==============================================================================
/// 색인 하나의 꼴.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IndexFormat {
	/// 16 비트.
	Uint16,
	/// 32 비트.
	Uint32,
}

//==============================================================================
/// 지을 정점 묶음. (GL 의 버텍스 어레이)
/// - 비어 있어도 된다. (정점 버퍼 없이 정점 번호로 그리는 패스)
///
/// # 예제
/// 같은 꼴이면 꼴 번호가 같다
/// ```rust
/// use vanilla::graphicsdevice::{BufferDescriptor, BufferKind, BufferUpdate, GraphicsDevice, NullDevice, VertexAttribute, VertexBufferLayout, VertexFormat, VertexInputDescriptor};
///
/// let device = NullDevice::new(1);
/// let buffer = device.create_buffer(&BufferDescriptor::new_empty("vertices", BufferKind::Vertex, BufferUpdate::Rarely, 48)).unwrap();
/// let descriptor = VertexInputDescriptor {
/// 	attributes: &[VertexAttribute { location: 0, buffer_slot: 0, format: VertexFormat::Float2, offset: 0 }],
/// 	layouts: &[VertexBufferLayout { stride: 16, is_per_instance: false }],
/// 	buffers: &[(buffer, 0)],
/// 	index: None,
/// };
/// let first = device.create_vertex_input(&descriptor).unwrap();
/// let second = device.create_vertex_input(&descriptor).unwrap();
/// assert_eq!(device.read_vertex_layout(first), device.read_vertex_layout(second));
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, Default)]
pub struct VertexInputDescriptor<'a> {
	/// 속성 목록. (같은 속성 자리가 둘이면 안 된다)
	pub attributes: &'a [VertexAttribute],
	/// 칸마다의 걸음.
	pub layouts: &'a [VertexBufferLayout],
	/// 칸마다의 버퍼와 처음 자리. (바이트, 4 의 배수)
	pub buffers: &'a [(BufferHandle, usize)],
	/// 색인 버퍼와 꼴. (없으면 None)
	pub index: Option<(BufferHandle, IndexFormat)>,
}

//==============================================================================
/// 정점 묶음을 버퍼 하나씩 모아 짓기. (버퍼를 더할 때마다 칸 하나, VertexInputDescriptor 의 목록을 든다)
///
/// # 예제
/// 정점 버퍼와 인스턴스 버퍼를 모으기
/// ```rust
/// use vanilla::graphicsdevice::{BufferDescriptor, BufferKind, BufferUpdate, GraphicsDevice, IndexFormat, NullDevice, VertexFormat, VertexInputBuilder};
///
/// let device = NullDevice::new(1);
/// let create = |label: &str, kind: BufferKind| device.create_buffer(&BufferDescriptor::new_empty(label, kind, BufferUpdate::Rarely, 256)).unwrap();
/// let mut builder = VertexInputBuilder::new();
/// builder.add_buffer(create("vertices", BufferKind::Vertex), 20, false, [(0, VertexFormat::Float3, 0), (1, VertexFormat::Float2, 12)]);
/// builder.add_buffer(create("instances", BufferKind::Vertex), 16, true, [(2, VertexFormat::Float4, 0)]);
/// builder.set_index(create("indices", BufferKind::Index), IndexFormat::Uint16);
/// let descriptor = builder.get_descriptor();
/// assert_eq!((descriptor.attributes.len(), descriptor.layouts.len()), (3, 2));
/// assert!(device.create_vertex_input(&descriptor).is_ok());
/// ```
//==============================================================================
#[derive(Clone, Debug, Default)]
pub struct VertexInputBuilder {
	attributes: Vec<VertexAttribute>,
	layouts: Vec<VertexBufferLayout>,
	buffers: Vec<(BufferHandle, usize)>,
	index: Option<(BufferHandle, IndexFormat)>,
}

impl VertexInputBuilder {
	//==============================================================================
	/// 빈 묶음으로 시작.
	///
	/// # 돌려줌
	/// 버퍼가 없는 묶음.
	//==============================================================================
	pub fn new() -> VertexInputBuilder {
		VertexInputBuilder::default()
	}

	//==============================================================================
	/// 버퍼 하나와 거기서 읽는 속성 더하기.
	///
	/// # 인자
	/// - `buffer`: 정점 버퍼.
	/// - `stride`: 걸음. (바이트)
	/// - `is_per_instance`: 정점이 아니라 인스턴스마다 넘어가는지.
	/// - `attribute_list`: (속성 자리, 꼴, 걸음 안의 자리) 의 목록. (비면 아무것도 더하지 않는다)
	//==============================================================================
	pub fn add_buffer(&mut self, buffer: BufferHandle, stride: usize, is_per_instance: bool, attribute_list: impl IntoIterator<Item = (u32, VertexFormat, usize)>) {
		let buffer_slot = self.layouts.len() as u32;
		let attribute_count = self.attributes.len();
		self.attributes.extend(attribute_list.into_iter().map(|(location, format, offset)| VertexAttribute { location, buffer_slot, format, offset: offset as u32 }));
		if self.attributes.len() > attribute_count {
			self.layouts.push(VertexBufferLayout { stride: stride as u32, is_per_instance });
			self.buffers.push((buffer, 0));
		}
	}

	//==============================================================================
	/// 색인 버퍼 정하기.
	///
	/// # 인자
	/// - `buffer`: 색인 버퍼.
	/// - `format`: 색인의 꼴.
	//==============================================================================
	pub fn set_index(&mut self, buffer: BufferHandle, format: IndexFormat) {
		self.index = Some((buffer, format));
	}

	//==============================================================================
	/// 모은 것의 서술자.
	///
	/// # 돌려줌
	/// 지을 정점 묶음.
	//==============================================================================
	pub fn get_descriptor(&self) -> VertexInputDescriptor<'_> {
		VertexInputDescriptor { attributes: &self.attributes, layouts: &self.layouts, buffers: &self.buffers, index: self.index }
	}
}

//==============================================================================
/// 지을 표면. (그리기만 하고 셰이더가 읽지 않는 판, 멀티샘플 색과 깊이, 읽지 않는 깊이)
/// - GL 은 렌더버퍼로 짓는다. Metal 과 DirectX 12 에서는 셰이더가 읽지 않는 텍스처 하나다.
/// - 처음 내용은 색 0, 깊이 1, 스텐실 0 이다. (모든 표본)
///
/// # 예제
/// 표본 넷의 색 표면
/// ```rust
/// use vanilla::graphicsdevice::{GraphicsDevice, NullDevice, SurfaceDescriptor, TextureFormat};
///
/// let device = NullDevice::new(4);
/// let sample_count = device.read_format_support(TextureFormat::Rgba16Float).sample_counts.into_iter().max().unwrap_or(1);
/// let surface = device.create_surface(&SurfaceDescriptor { label: "color", format: TextureFormat::Rgba16Float, size: [640, 360], sample_count }).unwrap();
/// assert!(device.read_surface_sample_count(surface) >= sample_count);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SurfaceDescriptor<'a> {
	/// 이름. (디버그 도구에 보인다)
	pub label: &'a str,
	/// 형식.
	pub format: TextureFormat,
	/// 가로와 세로. (픽셀)
	pub size: [u32; 2],
	/// 표본 수. (1 이면 멀티샘플이 아니다. 받는 수는 FormatSupport 의 sample_counts, 실제로 지은 수는 read_surface_sample_count)
	pub sample_count: u32,
}

//==============================================================================
/// 판에 붙일 텍스처의 한 장.
///
/// # 예제
/// 그리는 큐브의 면을 바꾸기
/// ```rust
/// use vanilla::graphicsdevice::{GraphicsDevice, MipmapFilter, NullDevice, RenderTargetDescriptor, SamplerDescriptor, TextureDescriptor, TextureFormat, TextureShape, TextureView, WrapMode};
///
/// let device = NullDevice::new(1);
/// let sampler = SamplerDescriptor::new(true, MipmapFilter::None, WrapMode::ClampToEdge);
/// let cube = device.create_texture(&TextureDescriptor { shape: TextureShape::Cube, ..TextureDescriptor::new_target_plane("probe", TextureFormat::Rgba16Float, [64, 64], sampler) }).unwrap();
/// let target = device.create_render_target(&RenderTargetDescriptor { label: "probe face", colors: &[None], depth_stencil: None, resolve_source: None }).unwrap();
/// for layer in 0..6 {
/// 	device.set_render_target_view(target, 0, Some(&TextureView { texture: cube, level: 0, layer }));
/// }
/// assert_eq!(device.read_target_signature(Some(target)).colors[0], Some(TextureFormat::Rgba16Float));
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextureView {
	/// 텍스처.
	pub texture: TextureHandle,
	/// 밉 단계.
	pub level: u32,
	/// 큐브의 면, 배열의 층, 3D 의 깊이.
	pub layer: u32,
}

//==============================================================================
/// 렌더 판에 붙일 것.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderTargetAttachment {
	/// 텍스처의 한 장.
	Texture(TextureView),
	/// 표면.
	Surface(SurfaceHandle),
}

impl RenderTargetAttachment {
	//==============================================================================
	/// 2D 텍스처의 0 단계.
	///
	/// # 인자
	/// - `texture`: 텍스처.
	///
	/// # 돌려줌
	/// 붙일 것.
	//==============================================================================
	pub const fn new_plane(texture: TextureHandle) -> RenderTargetAttachment {
		RenderTargetAttachment::Texture(TextureView { texture, level: 0, layer: 0 })
	}
}

/// 한 판의 색 판 수의 끝. (기기의 한도는 DeviceLimits 의 maximum_color_attachments 다)
pub const MAXIMUM_COLOR_ATTACHMENT_COUNT: usize = 8;

//==============================================================================
/// 지을 렌더 판. (GL 의 프레임버퍼)
/// - 붙인 텍스처와 표면은 판의 것이 아니다. 여러 판이 나눠 붙여도 되고, 지우는 것은 지은 쪽이 한다.
///
/// # 예제
/// 색 텍스처와 깊이 표면을 붙인 판
/// ```rust
/// use vanilla::graphicsdevice::{GraphicsDevice, MipmapFilter, NullDevice, RenderTargetAttachment, RenderTargetDescriptor, SamplerDescriptor, SurfaceDescriptor, TextureDescriptor, TextureFormat, WrapMode};
///
/// let device = NullDevice::new(1);
/// let sampler = SamplerDescriptor::new(true, MipmapFilter::None, WrapMode::ClampToEdge);
/// let color = device.create_texture(&TextureDescriptor::new_target_plane("color", TextureFormat::Rgba8Unorm, [256, 256], sampler)).unwrap();
/// let depth = device.create_surface(&SurfaceDescriptor { label: "depth", format: TextureFormat::Depth24, size: [256, 256], sample_count: 1 }).unwrap();
/// let target = device
/// 	.create_render_target(&RenderTargetDescriptor { label: "mirror", colors: &[Some(RenderTargetAttachment::new_plane(color))], depth_stencil: Some(RenderTargetAttachment::Surface(depth)), resolve_source: None })
/// 	.unwrap();
/// assert_eq!(device.check_render_target(target), Ok(()));
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub struct RenderTargetDescriptor<'a> {
	/// 이름. (디버그 도구에 보인다)
	pub label: &'a str,
	/// 색 판. (셰이더 출력의 차례, None 은 비워 두고 그리기 전에 set_render_target_view 로 붙이는 자리, 빈 목록이면 깊이만 그리는 판)
	pub colors: &'a [Option<RenderTargetAttachment>],
	/// 깊이와 스텐실 판. (없으면 None)
	pub depth_stencil: Option<RenderTargetAttachment>,
	/// 이 판에 통째로 풀 멀티샘플 판. (미리 알리는 것이고, 없으면 None 이다. 이 판의 패스가 늘 풀면서 끝난다는 약속은 아니다)
	/// - Metal 은 패스를 닫을 때 풀려면 열 때 풀 텍스처를 걸어야 하고, 걸고 열면 닫을 때 반드시 풀어야 한다. 그래서 걸어 둔 채 풀지 않고 닫으면 이 판의 내용이 바뀐다. 백엔드는 이 판을 바로 걸지 않는다. GraphicsDevice::resolve_target 의 설명에 하는 법이 있다.
	/// - OpenGL 과 DirectX 12 는 풀 때 판을 정하므로 보지 않는다.
	pub resolve_source: Option<RenderTargetHandle>,
}

//==============================================================================
/// 지을 프로그램. (글은 늘 GLSL ES 3.00, GL 은 글을 짓고 다른 백엔드는 글의 해시로 구운 꾸러미에서 찾는다)
///
/// # 예제
/// 프로그램을 짓고 유니폼의 자리 찾기
/// ```rust
/// use vanilla::graphicsdevice::{GraphicsDevice, NullDevice, ProgramDescriptor};
///
/// const VERTEX_SOURCE: &str = "#version 300 es
/// in vec2 vertexPosition;
/// void main() {
/// 	gl_Position = vec4(vertexPosition, 0.0, 1.0);
/// }
/// ";
/// const FRAGMENT_SOURCE: &str = "#version 300 es
/// precision highp float;
/// uniform vec4 tint;
/// out vec4 color;
/// void main() {
/// 	color = tint;
/// }
/// ";
///
/// let device = NullDevice::new(1);
/// let descriptor = ProgramDescriptor { label: "tint", vertex_source: VERTEX_SOURCE, fragment_source: FRAGMENT_SOURCE, attribute_locations: &[("vertexPosition", 0)], uniform_blocks: &[], is_deferred: false };
/// let program = device.create_program(&descriptor).unwrap();
/// assert!(device.find_uniform(program, "tint").is_some() && device.find_uniform(program, "missing").is_none());
/// assert_eq!(device.find_attribute(program, "vertexPosition"), Some(0));
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub struct ProgramDescriptor<'a> {
	/// 이름. (디버그 도구에 보인다)
	pub label: &'a str,
	/// 정점 셰이더의 글.
	pub vertex_source: &'a str,
	/// 조각 셰이더의 글.
	pub fragment_source: &'a str,
	/// 정점 속성의 이름과 자리.
	pub attribute_locations: &'a [(&'a str, u32)],
	/// 유니폼 블록의 이름과 묶는 번호. (다 지은 뒤 잇는다, 프로그램에 없는 이름은 넘어간다)
	pub uniform_blocks: &'a [(&'a str, u32)],
	/// 맡기기만 하고 끝나기를 기다리지 않는다. (끝났는지는 is_program_built 로 묻고, finish_program 으로 끝낸 뒤에 쓴다)
	pub is_deferred: bool,
}

//==============================================================================
/// 프로그램의 샘플러 유니폼 하나. (GraphicsDevice::list_samplers 가 준다)
///
/// # 예제
/// 큐브맵 하나를 읽는 프로그램의 답
/// ```rust
/// use vanilla::graphicsdevice::{ProgramSampler, TextureShape};
///
/// let sampler = ProgramSampler { name: String::from("environmentMap"), shape: TextureShape::Cube, count: 1 };
/// assert_eq!(sampler.shape, TextureShape::Cube);
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProgramSampler {
	/// 유니폼의 이름. (배열이면 대괄호를 뗀 것)
	pub name: String,
	/// 읽는 텍스처의 꼴. (층 수와 깊이는 0)
	pub shape: TextureShape,
	/// 배열의 원소 수. (배열이 아니면 1)
	pub count: u32,
}

//==============================================================================
/// 유니폼 하나의 값. (샘플러는 Int 로 텍스처 유닛 번호를 준다, 자리가 배열의 첫 원소면 값의 길이만큼 이어 쓴다)
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UniformValue<'a> {
	/// 실수. (성분 수 1 ~ 4 와 값, 배열이면 이어 붙인 것)
	Float(u8, &'a [f32]),
	/// 부호 있는 정수. (성분 수 1 ~ 4 와 값, 배열이면 이어 붙인 것)
	Int(u8, &'a [i32]),
	/// 부호 없는 정수. (성분 수 1 ~ 4 와 값, 배열이면 이어 붙인 것)
	Uint(u8, &'a [u32]),
	/// 3 x 3 행렬. (열 우선)
	Matrix3(&'a [f32]),
	/// 4 x 4 행렬. (열 우선)
	Matrix4(&'a [f32]),
}

//==============================================================================
/// 그리는 도형. (엔진이 그리는 셋과 예제가 그리는 점)
/// - 삼각형 부채(TRIANGLE_FAN)와 닫힌 선(LINE_LOOP)은 Metal 과 DirectX 12 에 없어 두지 않는다. 색인을 지어 삼각형이나 선분으로 그린다.
/// - 이어진 선(LINE_STRIP)은 쓰는 곳이 없어 두지 않는다.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Topology {
	/// 삼각형.
	Triangles,
	/// 이어진 삼각형.
	TriangleStrip,
	/// 선분.
	Lines,
	/// 점. (셰이더의 gl_PointSize 가 화소 크기를 정하고 gl_PointCoord 가 점 안의 자리다)
	/// - Metal 은 점의 크기를 정점 셰이더의 [[point_size]] 로 받는다. DirectX 12 는 점이 늘 한 화소라, 백엔드가 점마다 사각형 하나를 인스턴스로 펼쳐 그린다.
	Points,
}

//==============================================================================
/// 삼각형의 면.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Face {
	/// 앞면.
	Front,
	/// 뒷면.
	Back,
}

//==============================================================================
/// 섞기 인자. (Source 는 그리는 화소, Target 은 판의 화소)
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BlendFactor {
	/// 0.
	Zero,
	/// 1.
	One,
	/// 그리는 색.
	SourceColor,
	/// 1 - 그리는 색.
	OneMinusSourceColor,
	/// 그리는 알파.
	SourceAlpha,
	/// 1 - 그리는 알파.
	OneMinusSourceAlpha,
	/// 판의 색.
	TargetColor,
	/// 1 - 판의 색.
	OneMinusTargetColor,
	/// 판의 알파.
	TargetAlpha,
	/// 1 - 판의 알파.
	OneMinusTargetAlpha,
	/// 섞기 색의 색. (set_blend_color)
	ConstantColor,
	/// 1 - 섞기 색의 색.
	OneMinusConstantColor,
	/// 섞기 색의 알파.
	ConstantAlpha,
	/// 1 - 섞기 색의 알파.
	OneMinusConstantAlpha,
	/// 그리는 알파와 (1 - 판의 알파) 가운데 작은 것. (알파의 인자면 1, 그리는 것의 인자로만 쓴다)
	SourceAlphaSaturate,
}

impl BlendFactor {
	//==============================================================================
	/// 섞기 색을 읽는 인자인지.
	///
	/// # 돌려줌
	/// 섞기 색(set_blend_color)을 읽으면 true.
	//==============================================================================
	pub const fn is_constant(self) -> bool {
		matches!(self, BlendFactor::ConstantColor | BlendFactor::OneMinusConstantColor | BlendFactor::ConstantAlpha | BlendFactor::OneMinusConstantAlpha)
	}
}

//==============================================================================
/// 섞기 식.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BlendOperation {
	/// 그리는 것 + 판.
	Add,
	/// 그리는 것 - 판.
	Subtract,
	/// 판 - 그리는 것.
	ReverseSubtract,
	/// 작은 것.
	Minimum,
	/// 큰 것.
	Maximum,
}

//==============================================================================
/// 섞기.
///
/// # 예제
/// 알파로 섞기
/// ```rust
/// use vanilla::graphicsdevice::{BlendFactor, BlendOperation, BlendState};
///
/// let blend = BlendState { color: [BlendFactor::SourceAlpha, BlendFactor::OneMinusSourceAlpha], alpha: [BlendFactor::One, BlendFactor::OneMinusSourceAlpha], operation: [BlendOperation::Add; 2] };
/// assert!(!blend.uses_blend_color());
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BlendState {
	/// 색의 인자. (그리는 것, 판)
	pub color: [BlendFactor; 2],
	/// 알파의 인자. (그리는 것, 판)
	pub alpha: [BlendFactor; 2],
	/// 색의 식과 알파의 식.
	pub operation: [BlendOperation; 2],
}

impl BlendState {
	//==============================================================================
	/// 섞기 색을 읽는지. (읽지 않으면 set_blend_color 를 부르지 않아도 된다)
	///
	/// # 돌려줌
	/// 인자 넷 가운데 하나라도 섞기 색을 읽으면 true.
	//==============================================================================
	pub const fn uses_blend_color(&self) -> bool {
		self.color[0].is_constant() || self.color[1].is_constant() || self.alpha[0].is_constant() || self.alpha[1].is_constant()
	}
}

//==============================================================================
/// 스텐실의 한 면.
///
/// # 예제
/// 같을 때만 통과하고 아무것도 쓰지 않기
/// ```rust
/// use vanilla::graphicsdevice::StencilFace;
/// use vanilla::{CompareFunction, StencilOperation};
///
/// let face = StencilFace { compare: CompareFunction::Equal, operations: [StencilOperation::Keep; 3] };
/// assert_eq!(face.operations[2], StencilOperation::Keep);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StencilFace {
	/// 견주기.
	pub compare: CompareFunction,
	/// 떨어짐, 깊이에서 떨어짐, 통과일 때의 연산.
	pub operations: [StencilOperation; 3],
}

//==============================================================================
/// 스텐실. (기준값은 파이프라인 밖의 set_stencil_reference 가 정한다)
///
/// # 예제
/// 두 면이 같은 스텐실
/// ```rust
/// use vanilla::graphicsdevice::{StencilFace, StencilFaces};
/// use vanilla::{CompareFunction, StencilOperation};
///
/// let face = StencilFace { compare: CompareFunction::Always, operations: [StencilOperation::Keep, StencilOperation::Keep, StencilOperation::Replace] };
/// let stencil = StencilFaces { front: face, back: face, read_mask: 0xFF, write_mask: 0x01 };
/// assert_eq!(stencil.front, stencil.back);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StencilFaces {
	/// 앞면.
	pub front: StencilFace,
	/// 뒷면.
	pub back: StencilFace,
	/// 읽기 마스크.
	pub read_mask: u8,
	/// 쓰기 마스크.
	pub write_mask: u8,
}

//==============================================================================
/// 그리기 하나의 고정 상태.
///
/// # 예제
/// 불투명한 3D 의 고정 상태
/// ```rust
/// use vanilla::graphicsdevice::{Face, RenderState, Topology};
/// use vanilla::CompareFunction;
///
/// let state = RenderState {
/// 	topology: Topology::Triangles,
/// 	blend: None,
/// 	color_write: [true; 4],
/// 	color_attachment_mask: 1,
/// 	cull: Some(Face::Back),
/// 	is_front_counter_clockwise: true,
/// 	depth: Some((CompareFunction::LessEqual, true)),
/// 	stencil: None,
/// 	depth_bias: None,
/// 	is_alpha_to_coverage: false,
/// };
/// // A pass without color attachments turns color writes off as well.
/// let shadow_state = RenderState { color_write: [false; 4], color_attachment_mask: 0, depth_bias: Some([1.5f32.to_bits(), 2.0f32.to_bits()]), ..state };
/// assert_ne!(state, shadow_state);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderState {
	/// 도형.
	pub topology: Topology,
	/// 섞기. (None 이면 끔, 모든 색 판이 같다. 정수 색 판은 켜도 섞지 않는다)
	/// - Metal 과 DirectX 12 는 정수 형식에 섞기를 켠 파이프라인을 짓지 않는다. 백엔드가 정수 색 판만 섞기를 끈다.
	pub blend: Option<BlendState>,
	/// 빨강, 초록, 파랑, 알파를 쓰는지. (모든 색 판이 같다)
	/// - color_attachment_mask 가 고른 색 판이 없으면(깊이만 그리는 판도) 모두 거짓이다. 이때 섞기도 None 이다. Metal 은 판에 없는 색 판에 쓰기를 켠 파이프라인을 짓지 않는다.
	pub color_write: [bool; 4],
	/// 그리는 색 판의 비트. (0 번 비트가 0 번 색 판이고 셰이더 출력의 번호와 같다, 빠진 색 판은 그대로 둔다, 붙은 것이 없는 자리의 비트는 늘 0 이다)
	/// - GL 의 drawBuffers 가 하는 일이다. Metal 은 파이프라인의 colorAttachments 마다의 writeMask, DirectX 12 는 RenderTargetWriteMask 를 0 으로 둔다.
	pub color_attachment_mask: u8,
	/// 버릴 면. (None 이면 끔)
	pub cull: Option<Face>,
	/// 시계 반대 방향이 앞면인지. (셰이더의 gl_FrontFacing 도 이것을 따른다)
	pub is_front_counter_clockwise: bool,
	/// 깊이 견주기와 쓰기. (None 이면 깊이 시험 끔, 깊이도 쓰지 않는다)
	pub depth: Option<(CompareFunction, bool)>,
	/// 스텐실. (None 이면 끔)
	pub stencil: Option<StencilFaces>,
	/// 깊이 밀기 두 값의 f32 비트. (GL 의 polygonOffset 의 factor 와 units, None 이면 끔)
	pub depth_bias: Option<[u32; 2]>,
	/// 알파로 표본을 덮는다.
	pub is_alpha_to_coverage: bool,
}

impl Hash for RenderState {
	//==============================================================================
	/// 해시. (백엔드는 파이프라인이 바뀔 때마다 이 열쇠로 표를 찾는다. 칸마다 따로 넣으면 표준 해시가 스무 번 넘게 돌아, 비트로 모아 많아야 세 번 넣는다)
	//==============================================================================
	fn hash<H: Hasher>(&self, state: &mut H) {
		let pack_flags = |flag_list: [bool; 4]| flag_list.iter().enumerate().fold(0u64, |mask, (index, flag)| mask | (*flag as u64) << index);
		let mut word = self.topology as u64 | pack_flags(self.color_write) << 2 | (self.color_attachment_mask as u64) << 6;
		word |= self.cull.map_or(0, |face| face as u64 + 1) << 14 | pack_flags([self.is_front_counter_clockwise, self.is_alpha_to_coverage, self.stencil.is_some(), self.depth_bias.is_some()]) << 16;
		word |= self.depth.map_or(0, |(compare, is_written)| (compare as u64) << 1 | (is_written as u64) << 4 | 1) << 20;
		if let Some(blend) = &self.blend {
			let factors = blend.color.iter().chain(&blend.alpha).fold(0u64, |factors, factor| factors << 4 | *factor as u64);
			word |= (factors << 7 | (blend.operation[0] as u64) << 4 | (blend.operation[1] as u64) << 1 | 1) << 25;
		}
		state.write_u64(word);
		if let Some(stencil) = &self.stencil {
			let faces = [&stencil.front, &stencil.back].into_iter().fold(0u64, |faces, face| face.operations.iter().fold(faces << 3 | face.compare as u64, |faces, operation| faces << 3 | *operation as u64));
			state.write_u64(faces << 16 | (stencil.read_mask as u64) << 8 | stencil.write_mask as u64);
		}
		if let Some([factor, units]) = self.depth_bias {
			state.write_u64((factor as u64) << 32 | units as u64);
		}
	}
}

//==============================================================================
/// 판의 꼴. (파이프라인이 어느 판에 맞는지)
///
/// # 예제
/// 화면의 꼴 읽기
/// ```rust
/// use vanilla::graphicsdevice::{GraphicsDevice, NullDevice, TextureFormat};
///
/// let signature = NullDevice::new(4).read_target_signature(None);
/// assert_eq!((signature.colors[0], signature.sample_count), (Some(TextureFormat::Rgba8Unorm), 4));
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TargetSignature {
	/// 색 판의 형식. (붙인 것이 없거나 엔진의 표에 없는 형식이면 None)
	pub colors: [Option<TextureFormat>; MAXIMUM_COLOR_ATTACHMENT_COUNT],
	/// 깊이와 스텐실 판의 형식.
	pub depth_stencil: Option<TextureFormat>,
	/// 표본 수. (멀티샘플이 아니면 1)
	pub sample_count: u8,
}

impl Hash for TargetSignature {
	//==============================================================================
	/// 해시. (빈 자리는 넣지 않고 어느 자리가 찼는지만 비트로 넣는다)
	//==============================================================================
	fn hash<H: Hasher>(&self, state: &mut H) {
		let format_list = || self.colors.iter().chain([&self.depth_stencil]).enumerate();
		let used_mask = format_list().filter(|(_, format)| format.is_some()).fold(0u32, |mask, (index, _)| mask | 1 << index);
		state.write_u32(used_mask << 8 | self.sample_count as u32);
		for (_, format) in format_list() {
			if let Some(format) = format {
				format.hash(state);
			}
		}
	}
}

impl TargetSignature {
	/// 붙인 것이 없는 판.
	pub const EMPTY: TargetSignature = TargetSignature { colors: [None; MAXIMUM_COLOR_ATTACHMENT_COUNT], depth_stencil: None, sample_count: 1 };
}

//==============================================================================
/// 파이프라인.
///
/// # 예제
/// 파이프라인을 기억하는 표의 열쇠로 쓰기
/// ```rust
/// use std::collections::HashMap;
/// use vanilla::graphicsdevice::PipelineDescriptor;
///
/// struct PipelineCache {
/// 	pipeline_table: HashMap<PipelineDescriptor, u64>,
/// 	built_count: u64,
/// }
///
/// impl PipelineCache {
/// 	fn find(&mut self, descriptor: &PipelineDescriptor) -> u64 {
/// 		let PipelineCache { pipeline_table, built_count } = self;
/// 		*pipeline_table.entry(*descriptor).or_insert_with(|| {
/// 			// Build the native pipeline here.
/// 			*built_count += 1;
/// 			*built_count
/// 		})
/// 	}
/// }
///
/// let cache = PipelineCache { pipeline_table: HashMap::new(), built_count: 0 };
/// assert!(cache.pipeline_table.is_empty());
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PipelineDescriptor {
	/// 프로그램.
	pub program: ProgramHandle,
	/// 정점 묶음의 꼴 번호. (read_vertex_layout 이 준다)
	pub vertex_layout: u32,
	/// 고정 상태.
	pub state: RenderState,
	/// 판의 꼴.
	pub target: TargetSignature,
}

//==============================================================================
/// 패스를 열 때 판의 내용.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LoadAction {
	/// 그대로 이어 그린다.
	Load,
	/// 비운다.
	Clear,
	/// 버린다. (내용이 정해지지 않는다, 판 전체를 덮어 그릴 때, GL 에서는 하는 일이 없다)
	Discard,
}

//==============================================================================
/// 패스를 닫을 때 판의 내용.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StoreAction {
	/// 남긴다.
	Store,
	/// 버린다.
	Discard,
}

//==============================================================================
/// 열 패스.
///
/// # 예제
/// 화면을 비우며 패스 열기
/// ```rust
/// use vanilla::graphicsdevice::{GraphicsDevice, LoadAction, NullDevice, PassDescriptor, StoreAction, MAXIMUM_COLOR_ATTACHMENT_COUNT};
///
/// let device = NullDevice::new(1);
/// let mut color_actions = [(LoadAction::Load, StoreAction::Store); MAXIMUM_COLOR_ATTACHMENT_COUNT];
/// color_actions[0].0 = LoadAction::Clear;
/// device.begin_frame([640, 360]).unwrap();
/// device.begin_pass(&PassDescriptor {
/// 	label: "Screen",
/// 	target: None,
/// 	color_actions,
/// 	clear_colors: [[0.0, 0.0, 0.0, 1.0]; MAXIMUM_COLOR_ATTACHMENT_COUNT],
/// 	depth_actions: (LoadAction::Clear, StoreAction::Store),
/// 	stencil_actions: (LoadAction::Clear, StoreAction::Store),
/// 	clear_depth: 1.0,
/// 	clear_stencil: 0,
/// });
/// device.end_pass();
/// device.end_frame().unwrap();
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub struct PassDescriptor<'a> {
	/// 이름. (디버그 도구에 보인다)
	pub label: &'a str,
	/// 그릴 판. (None 이면 화면)
	pub target: Option<RenderTargetHandle>,
	/// 색 판마다 여닫을 때 하는 일.
	pub color_actions: [(LoadAction, StoreAction); MAXIMUM_COLOR_ATTACHMENT_COUNT],
	/// 색 판마다 비우는 색. (정수 판이면 값을 정수로 바꿔 채운다)
	pub clear_colors: [[f32; 4]; MAXIMUM_COLOR_ATTACHMENT_COUNT],
	/// 깊이 판을 여닫을 때 하는 일.
	pub depth_actions: (LoadAction, StoreAction),
	/// 스텐실 판을 여닫을 때 하는 일.
	pub stencil_actions: (LoadAction, StoreAction),
	/// 비우는 깊이.
	pub clear_depth: f32,
	/// 비우는 스텐실.
	pub clear_stencil: u8,
}

//==============================================================================
/// 판에서 판으로 옮기기. (크기가 다르면 늘이고 줄인다, 원본만 멀티샘플이면 푼다)
/// - 멀티샘플을 풀 때는 두 네모가 같다. 깊이와 스텐실은 두 판의 형식이 같고 가까운 텍셀로만 옮긴다.
/// - 색은 고른 색 판 하나에서 하나로 옮긴다. 색 판이 여럿이면 하나씩 여러 번 옮긴다.
/// - 원본과 대상의 색 형식은 둘 다 sRGB 이거나 둘 다 아니다. (한쪽만 sRGB 면 값을 바꾸는지가 GL 의 드라이버마다 다르다) 둘 다 sRGB 면 바이트가 그대로 가고, 크기를 바꾸며 거르면 선형에서 거른다.
///
/// # 예제
/// 화면의 왼쪽 아래를 판에 반으로 줄여 옮기기
/// ```rust
/// use vanilla::graphicsdevice::{BlitDescriptor, RenderTargetHandle};
///
/// fn describe_half(target: RenderTargetHandle) -> BlitDescriptor {
/// 	BlitDescriptor { is_linear: true, ..BlitDescriptor::new_color(None, [0, 0, 512, 512], Some(target), [0, 0, 256, 256]) }
/// }
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlitDescriptor {
	/// 원본 판. (None 이면 화면)
	pub source: Option<RenderTargetHandle>,
	/// 원본의 네모. (왼쪽, 아래, 오른쪽, 위)
	pub source_rect: [i32; 4],
	/// 색을 읽을 원본의 색 판 번호.
	pub source_attachment_index: usize,
	/// 대상 판. (None 이면 화면)
	pub target: Option<RenderTargetHandle>,
	/// 대상의 네모. (왼쪽, 아래, 오른쪽, 위)
	pub target_rect: [i32; 4],
	/// 색을 쓸 대상의 색 판 번호. (다른 색 판은 그대로 둔다)
	pub target_attachment_index: usize,
	/// 색을 옮긴다.
	pub is_color: bool,
	/// 깊이를 옮긴다.
	pub is_depth: bool,
	/// 스텐실을 옮긴다.
	pub is_stencil: bool,
	/// 선형으로 거른다. (색만)
	pub is_linear: bool,
}

impl BlitDescriptor {
	//==============================================================================
	/// 첫 색 판의 색을 가까운 텍셀로 옮기기. (나머지 칸은 구조체 갱신 문법으로 바꾼다)
	///
	/// # 인자
	/// - `source`: 원본 판. (None 이면 화면)
	/// - `source_rect`: 원본의 네모. (왼쪽, 아래, 오른쪽, 위)
	/// - `target`: 대상 판. (None 이면 화면)
	/// - `target_rect`: 대상의 네모. (왼쪽, 아래, 오른쪽, 위)
	///
	/// # 돌려줌
	/// 옮기기.
	//==============================================================================
	pub const fn new_color(source: Option<RenderTargetHandle>, source_rect: [i32; 4], target: Option<RenderTargetHandle>, target_rect: [i32; 4]) -> BlitDescriptor {
		BlitDescriptor { source, source_rect, source_attachment_index: 0, target, target_rect, target_attachment_index: 0, is_color: true, is_depth: false, is_stencil: false, is_linear: false }
	}

	//==============================================================================
	/// 깊이를 옮기기.
	///
	/// # 인자
	/// - `source`: 원본 판. (None 이면 화면)
	/// - `source_rect`: 원본의 네모. (왼쪽, 아래, 오른쪽, 위)
	/// - `target`: 대상 판. (None 이면 화면)
	/// - `target_rect`: 대상의 네모. (왼쪽, 아래, 오른쪽, 위)
	/// - `is_stencil`: 스텐실도 옮길지. (두 판에 모두 있을 때)
	///
	/// # 돌려줌
	/// 옮기기.
	//==============================================================================
	pub const fn new_depth(source: Option<RenderTargetHandle>, source_rect: [i32; 4], target: Option<RenderTargetHandle>, target_rect: [i32; 4], is_stencil: bool) -> BlitDescriptor {
		BlitDescriptor { is_color: false, is_depth: true, is_stencil, ..BlitDescriptor::new_color(source, source_rect, target, target_rect) }
	}
}

//==============================================================================
/// 멀티샘플 판을 통째로 풀기. (크기가 같고 멀티샘플이 아닌 판에, 일부만 풀거나 크기가 다르면 BlitDescriptor 다)
///
/// # 예제
/// 색과 깊이를 함께 풀고 원본을 버리기
/// ```rust
/// use vanilla::graphicsdevice::{RenderTargetHandle, ResolveDescriptor};
///
/// fn describe_resolve(source: RenderTargetHandle, target: RenderTargetHandle, size: [u32; 2]) -> ResolveDescriptor {
/// 	ResolveDescriptor { is_depth: true, is_source_discarded: true, ..ResolveDescriptor::new_color(source, Some(target), size) }
/// }
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResolveDescriptor {
	/// 멀티샘플 판.
	pub source: RenderTargetHandle,
	/// 풀어 담을 판. (None 이면 화면)
	pub target: Option<RenderTargetHandle>,
	/// 두 판의 가로와 세로. (픽셀)
	pub size: [u32; 2],
	/// 풀 색 판의 비트. (0 번 비트가 0 번 색 판이고, 같은 번호의 색 판에 담는다. 색은 표본의 평균이다)
	pub color_attachment_mask: u8,
	/// 깊이를 푼다. (두 판의 형식이 같다, 표본 하나의 값이고 어느 표본인지는 장치가 정한다)
	pub is_depth: bool,
	/// 스텐실을 푼다. (깊이와 같다)
	pub is_stencil: bool,
	/// 푼 것을 원본에서 버려도 된다. (버린 뒤의 내용은 정해지지 않는다, 풀지 않은 것은 남는다)
	pub is_source_discarded: bool,
}

impl ResolveDescriptor {
	//==============================================================================
	/// 첫 색 판만 풀고 원본을 남기기. (나머지 칸은 구조체 갱신 문법으로 바꾼다)
	///
	/// # 인자
	/// - `source`: 멀티샘플 판.
	/// - `target`: 풀어 담을 판. (None 이면 화면)
	/// - `size`: 두 판의 가로와 세로. (픽셀)
	///
	/// # 돌려줌
	/// 풀기.
	//==============================================================================
	pub const fn new_color(source: RenderTargetHandle, target: Option<RenderTargetHandle>, size: [u32; 2]) -> ResolveDescriptor {
		ResolveDescriptor { source, target, size, color_attachment_mask: 1, is_depth: false, is_stencil: false, is_source_discarded: false }
	}

	//==============================================================================
	/// 깊이만 풀고 원본을 남기기.
	///
	/// # 인자
	/// - `source`: 멀티샘플 판.
	/// - `target`: 풀어 담을 판.
	/// - `size`: 두 판의 가로와 세로. (픽셀)
	/// - `is_stencil`: 스텐실도 풀지. (두 판에 모두 있을 때)
	///
	/// # 돌려줌
	/// 풀기.
	//==============================================================================
	pub const fn new_depth(source: RenderTargetHandle, target: Option<RenderTargetHandle>, size: [u32; 2], is_stencil: bool) -> ResolveDescriptor {
		ResolveDescriptor { color_attachment_mask: 0, is_depth: true, is_stencil, ..ResolveDescriptor::new_color(source, target, size) }
	}

	//==============================================================================
	/// 풀 것마다의 옮기기. (색 판 차례로 하나씩, 뒤에 깊이와 스텐실을 한 번에)
	//==============================================================================
	pub(crate) fn list_blits(&self) -> impl Iterator<Item = BlitDescriptor> + '_ {
		let rect = [0, 0, self.size[0] as i32, self.size[1] as i32];
		let color_descriptor = BlitDescriptor::new_color(Some(self.source), rect, self.target, rect);
		let color_list = (0..MAXIMUM_COLOR_ATTACHMENT_COUNT).filter(|attachment_index| self.color_attachment_mask & (1 << attachment_index) != 0).map(move |attachment_index| BlitDescriptor { source_attachment_index: attachment_index, target_attachment_index: attachment_index, ..color_descriptor });
		let depth_stencil = (self.is_depth || self.is_stencil).then_some(BlitDescriptor { is_color: false, is_depth: self.is_depth, is_stencil: self.is_stencil, ..color_descriptor });
		color_list.chain(depth_stencil)
	}
}

//==============================================================================
/// 그리기 하나.
///
/// # 예제
/// 색인으로 네모 하나를 세 번 그리기
/// ```rust
/// use vanilla::graphicsdevice::DrawCall;
///
/// let draw_call = DrawCall { is_indexed: true, first: 0, count: 6, instance_count: 3 };
/// assert_eq!(draw_call.count * draw_call.instance_count, 18);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrawCall {
	/// 색인 버퍼로 그린다.
	pub is_indexed: bool,
	/// 첫 정점이나 첫 색인의 번호. (바이트가 아니다)
	pub first: u32,
	/// 정점이나 색인의 수.
	pub count: u32,
	/// 인스턴스 수.
	pub instance_count: u32,
}

//==============================================================================
/// 장치의 한도와 기능. (장치가 사는 동안 바뀌지 않는 것)
/// - 화면의 표본 수는 여기 없다. 엔진 화면 판을 쓰면 품질 설정에 따라 바뀌는 값이라, 판의 꼴을 묻는 GraphicsDevice::read_target_signature 의 몫이다.
///
/// # 예제
/// 모르는 칸은 비워 두고 아는 것만 답하기
/// ```rust
/// use vanilla::graphicsdevice::DeviceLimits;
///
/// let limits = DeviceLimits { maximum_texture_size: 16384, maximum_color_attachments: 8, uniform_offset_alignment: 256, ..DeviceLimits::new_unknown() };
/// assert!(limits.maximum_anisotropy.is_none());
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq)]
pub struct DeviceLimits {
	/// 2D 텍스처의 한 변. (픽셀)
	pub maximum_texture_size: u32,
	/// 큐브 텍스처의 한 변. (픽셀)
	pub maximum_cube_size: u32,
	/// 배열 텍스처의 층 수.
	pub maximum_array_layers: u32,
	/// 3D 텍스처의 한 변. (픽셀)
	pub maximum_volume_size: u32,
	/// 뷰포트의 가로와 세로. (픽셀)
	pub maximum_viewport_size: [u32; 2],
	/// 조각 셰이더의 샘플러 수.
	pub maximum_fragment_samplers: u32,
	/// 정점 셰이더의 샘플러 수.
	pub maximum_vertex_samplers: u32,
	/// 텍스처 유닛의 수. (두 셰이더를 합친 샘플러 수)
	pub maximum_texture_units: u32,
	/// 한 판의 색 판 수.
	pub maximum_color_attachments: u32,
	/// 정점 속성의 수.
	pub maximum_vertex_attributes: u32,
	/// 유니폼 블록 하나의 크기. (바이트)
	pub maximum_uniform_block_bytes: u32,
	/// 유니폼 버퍼를 자리로 묶을 때 그 자리가 맞춰야 하는 배수. (바이트)
	pub uniform_offset_alignment: u32,
	/// 멀티샘플 판의 표본 수. (형식마다 받는 수는 FormatSupport 의 sample_counts)
	pub maximum_sample_count: u32,
	/// 이방성 거르기의 가장 큰 값. (받지 않는 기기면 None)
	pub maximum_anisotropy: Option<f32>,
	/// GPU 시간을 잴 수 있는지.
	pub has_timer: bool,
	/// 프로그램 짓기를 맡기고 끝났는지 물을 수 있는지. (없으면 짓는 동안 멈춘다)
	pub has_parallel_program_build: bool,
}

impl DeviceLimits {
	//==============================================================================
	/// 아무것도 모르는 값. (모두 0 이고 없음, 컨텍스트를 잃어 물을 수 없는 동안 쓰고, 백엔드가 나머지 칸을 채울 때도 쓴다)
	///
	/// # 돌려줌
	/// 모든 칸이 0 이거나 없는 한도.
	//==============================================================================
	pub const fn new_unknown() -> DeviceLimits {
		DeviceLimits {
			maximum_texture_size: 0,
			maximum_cube_size: 0,
			maximum_array_layers: 0,
			maximum_volume_size: 0,
			maximum_viewport_size: [0, 0],
			maximum_fragment_samplers: 0,
			maximum_vertex_samplers: 0,
			maximum_texture_units: 0,
			maximum_color_attachments: 0,
			maximum_vertex_attributes: 0,
			maximum_uniform_block_bytes: 0,
			uniform_offset_alignment: 0,
			maximum_sample_count: 0,
			maximum_anisotropy: None,
			has_timer: false,
			has_parallel_program_build: false,
		}
	}
}

//==============================================================================
/// 형식 하나로 할 수 있는 일.
///
/// # 예제
/// 거를 수 있지만 그리지 못하는 형식의 답
/// ```rust
/// use vanilla::graphicsdevice::FormatSupport;
///
/// let support = FormatSupport { is_sampled: true, is_filtered: true, ..FormatSupport::default() };
/// assert!(!support.is_render_target && support.sample_counts.is_empty());
/// ```
//==============================================================================
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FormatSupport {
	/// 텍스처로 올려 셰이더가 읽을 수 있다.
	pub is_sampled: bool,
	/// 선형으로 걸러 읽을 수 있다. (깊이는 견주지 않고 값을 읽을 때)
	pub is_filtered: bool,
	/// 깊이를 견주며 선형으로 걸러 읽을 수 있다. (그림자의 2 x 2 PCF)
	pub is_compare_filtered: bool,
	/// 판에 붙여 그릴 수 있다.
	pub is_render_target: bool,
	/// 그 판에 섞어 그릴 수 있다.
	pub is_blended: bool,
	/// 멀티샘플 판으로 받는 표본 수. (장치가 준 차례 그대로, 그릴 수 없는 형식과 정수 형식은 빈 목록)
	pub sample_counts: Vec<u32>,
}

//==============================================================================
/// 장치를 이어 쓰지 못하는 까닭.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceError {
	/// 화면의 크기나 꼴이 바뀌어 화면 판을 다시 지어야 한다.
	ScreenOutdated,
	/// 장치를 잃었다. (자원을 모두 다시 지어야 한다)
	DeviceLost,
}
