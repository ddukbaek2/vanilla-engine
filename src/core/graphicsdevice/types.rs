//==============================================================================
//! 그래픽 장치의 타입. (손잡이, 형식, 자원과 파이프라인과 패스의 서술자, 능력값)
//! - 값의 뜻은 GL 과 같다. 깊이는 -1 ~ 1, 텍스처와 판의 첫 행은 아래다. 다른 백엔드는 셰이더를 옮길 때와 화면에 낼 때 제 좌표로 바꾼다.
//! - 손잡이는 이미 공개된 GL 손잡이(GlTexture 같은 것)에 백엔드가 쓸 이름을 하나 더 붙인 것이다. 네이티브에서는 0 이 아닌 32 비트 수 하나라 어느 백엔드든 제 번호로 짓는다.
//==============================================================================
use crate::core::colorspace::ColorSpace;
use crate::core::compressedtexture::CompressedTextureFormat;
use crate::core::graphic::{GlBuffer, GlFramebuffer, GlProgram, GlTexture, GlVertexArray};
use crate::graphics3d::stencilstate::{CompareFunction, StencilOperation};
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
/// 렌더 판의 손잡이.
pub type RenderTargetHandle = GlFramebuffer;
/// GPU 시간 재기의 손잡이.
pub type TimerHandle = <glow::Context as glow::HasContext>::Query;

//==============================================================================
/// 백엔드가 자원 번호로 손잡이를 짓고 되읽는 길. (네이티브만, 웹의 손잡이는 밖에서 지을 수 없다)
//==============================================================================
#[cfg(not(target_arch = "wasm32"))]
pub trait DeviceHandle: Copy {
	/// 자원 번호로 손잡이 짓기.
	fn from_index(index: NonZeroU32) -> Self;
	/// 손잡이의 자원 번호.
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
implement_device_handle!(NativeTexture, NativeSampler, NativeBuffer, NativeVertexArray, NativeProgram, NativeFramebuffer, NativeQuery);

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
	/// 네 채널 8 비트, 읽을 때 sRGB 를 선형으로 푼다.
	Rgba8UnormSrgb,
	/// 네 채널 반 정밀도 실수.
	Rgba16Float,
	/// 네 채널 실수.
	Rgba32Float,
	/// 세 채널 8 비트. (GL 만 그대로다, 세 채널이 없는 백엔드는 네 채널로 짓고 알파를 1 로 채운다)
	Rgb8Unorm,
	/// 세 채널 반 정밀도 실수. (위와 같다)
	Rgb16Float,
	/// 깊이 16 비트.
	Depth16,
	/// 깊이 24 비트. (없는 백엔드는 32 비트 실수로 짓는다)
	Depth24,
	/// 깊이 24 비트와 스텐실 8 비트. (없는 백엔드는 깊이를 32 비트 실수로 짓는다)
	Depth24Stencil8,
	/// 압축 텍스처 파일(KTX2)의 꼴. (색 공간이 Gamma 면 값 그대로 읽는 형식, Linear 면 읽을 때 sRGB 를 선형으로 푸는 형식)
	Compressed(CompressedTextureFormat, ColorSpace),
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
//==============================================================================
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TextureUsage {
	/// 셰이더가 읽는다.
	pub is_sampled: bool,
	/// 렌더 판에 붙인다.
	pub is_render_target: bool,
	/// 복사나 읽기의 원본, 대상이 된다.
	pub is_copied: bool,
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
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SamplerDescriptor {
	/// 늘릴 때 선형으로 거른다.
	pub is_magnify_linear: bool,
	/// 줄일 때 선형으로 거른다.
	pub is_minify_linear: bool,
	/// 밉 단계 사이의 거르기.
	pub mipmap: MipmapFilter,
	/// 가로, 세로, 깊이 방향의 감싸기.
	pub wrap: [WrapMode; 3],
	/// 깊이 견주기. (None 이면 값을 그대로 읽는다)
	pub compare: Option<CompareFunction>,
	/// 이방성의 가장 큰 값. (1 이면 끔)
	pub maximum_anisotropy: u8,
	/// 읽을 밉 단계의 처음과 끝. (GL 의 BASE_LEVEL 과 MAX_LEVEL)
	pub level_range: [u8; 2],
}

//==============================================================================
/// 지을 텍스처.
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
	pub size: [u32; 2],
	/// 밉 단계 수.
	pub level_count: u32,
	/// 표본 수. (1 보다 크면 멀티샘플 판, GL 은 렌더버퍼로 짓는다)
	pub sample_count: u32,
	/// 쓰임.
	pub usage: TextureUsage,
	/// 텍스처에 붙은 샘플러. (유닛에 따로 묶은 샘플러가 있으면 그것이 이긴다)
	pub sampler: SamplerDescriptor,
}

//==============================================================================
/// 텍스처 안의 네모.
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
/// 버퍼를 고치는 잦기.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BufferUpdate {
	/// 지은 뒤 고치지 않는다.
	Never,
	/// 가끔 고친다.
	Sometimes,
	/// 프레임마다 고친다.
	EveryFrame,
}

//==============================================================================
/// 지을 버퍼.
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub struct BufferDescriptor<'a> {
	/// 이름. (디버그 도구에 보인다)
	pub label: &'a str,
	/// 종류.
	pub kind: BufferKind,
	/// 고치는 잦기.
	pub update: BufferUpdate,
	/// 크기. (바이트)
	pub byte_count: usize,
	/// 처음 채울 바이트. (None 이면 내용이 정해지지 않는다)
	pub initial_bytes: Option<&'a [u8]>,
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
	/// 8 비트 넷. (셰이더가 0 ~ 1 로 읽는다)
	Unorm8x4,
}

//==============================================================================
/// 정점 속성 하나.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct VertexAttribute {
	/// 셰이더의 속성 자리.
	pub location: u32,
	/// 읽을 버퍼의 칸.
	pub buffer_slot: u32,
	/// 꼴.
	pub format: VertexFormat,
	/// 걸음 안의 자리. (바이트)
	pub offset: u32,
}

//==============================================================================
/// 정점 버퍼 칸 하나의 걸음.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct VertexBufferLayout {
	/// 걸음. (바이트)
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
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub struct VertexInputDescriptor<'a> {
	/// 속성 목록.
	pub attributes: &'a [VertexAttribute],
	/// 칸마다의 걸음.
	pub layouts: &'a [VertexBufferLayout],
	/// 칸마다의 버퍼와 처음 자리. (바이트)
	pub buffers: &'a [(BufferHandle, usize)],
	/// 색인 버퍼와 꼴. (없으면 None)
	pub index: Option<(BufferHandle, IndexFormat)>,
}

//==============================================================================
/// 판에 붙일 텍스처의 한 장.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextureView {
	/// 텍스처.
	pub texture: TextureHandle,
	/// 밉 단계.
	pub level: u32,
	/// 큐브의 면, 배열의 층.
	pub layer: u32,
}

//==============================================================================
/// 지을 렌더 판. (GL 의 프레임버퍼)
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub struct RenderTargetDescriptor<'a> {
	/// 이름. (디버그 도구에 보인다)
	pub label: &'a str,
	/// 색 판. (넷까지)
	pub colors: &'a [TextureView],
	/// 깊이와 스텐실 판. (없으면 None)
	pub depth_stencil: Option<TextureView>,
}

//==============================================================================
/// 지을 프로그램. (글은 늘 GLSL ES 3.00, GL 은 글을 짓고 다른 백엔드는 글의 해시로 구운 꾸러미에서 찾는다)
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
	/// 유니폼 블록의 이름과 묶는 번호.
	pub uniform_blocks: &'a [(&'a str, u32)],
	/// 끝나기를 기다리지 않는다. (끝났는지는 read_program_state 로 묻는다)
	pub is_deferred: bool,
}

//==============================================================================
/// 프로그램 짓기가 어디까지 왔는지.
//==============================================================================
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProgramState {
	/// 짓는 중.
	Building,
	/// 다 지었다.
	Ready,
	/// 짓지 못했다. (까닭)
	Failed(String),
}

//==============================================================================
/// 유니폼 하나의 값. (샘플러는 Int 로 텍스처 유닛 번호를 준다)
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UniformValue<'a> {
	/// 실수. (성분 수 1 ~ 4 와 값, 배열이면 이어 붙인 것)
	Float(u8, &'a [f32]),
	/// 정수. (성분 수 1 ~ 4 와 값, 배열이면 이어 붙인 것)
	Int(u8, &'a [i32]),
	/// 3 x 3 행렬. (열 우선)
	Matrix3(&'a [f32]),
	/// 4 x 4 행렬. (열 우선)
	Matrix4(&'a [f32]),
}

//==============================================================================
/// 그리는 도형. (엔진이 쓰는 셋)
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Topology {
	/// 삼각형.
	Triangles,
	/// 이어진 삼각형.
	TriangleStrip,
	/// 선분.
	Lines,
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

//==============================================================================
/// 스텐실의 한 면.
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
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RenderState {
	/// 도형.
	pub topology: Topology,
	/// 섞기. (None 이면 끔)
	pub blend: Option<BlendState>,
	/// 빨강, 초록, 파랑, 알파를 쓰는지.
	pub color_write: [bool; 4],
	/// 버릴 면. (None 이면 끔)
	pub cull: Option<Face>,
	/// 시계 반대 방향이 앞면인지.
	pub is_front_counter_clockwise: bool,
	/// 깊이 견주기와 쓰기. (None 이면 깊이 시험 끔)
	pub depth: Option<(CompareFunction, bool)>,
	/// 스텐실. (None 이면 끔)
	pub stencil: Option<StencilFaces>,
	/// 깊이 밀기 두 값의 f32 비트. (GL 의 polygonOffset 의 factor 와 units, None 이면 끔)
	pub depth_bias: Option<[u32; 2]>,
	/// 알파로 표본을 덮는다.
	pub is_alpha_to_coverage: bool,
}

//==============================================================================
/// 판의 꼴. (파이프라인이 어느 판에 맞는지)
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TargetSignature {
	/// 색 판의 형식.
	pub colors: [Option<TextureFormat>; 4],
	/// 깊이와 스텐실 판의 형식.
	pub depth_stencil: Option<TextureFormat>,
	/// 표본 수.
	pub sample_count: u8,
}

//==============================================================================
/// 파이프라인.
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
	/// 버린다. (내용이 정해지지 않는다)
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
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub struct PassDescriptor<'a> {
	/// 이름. (디버그 도구에 보인다)
	pub label: &'a str,
	/// 그릴 판. (None 이면 화면)
	pub target: Option<RenderTargetHandle>,
	/// 색 판마다 여닫을 때 하는 일.
	pub color_actions: [(LoadAction, StoreAction); 4],
	/// 색 판마다 비우는 색.
	pub clear_colors: [[f32; 4]; 4],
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
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlitDescriptor {
	/// 원본 판. (None 이면 화면)
	pub source: Option<RenderTargetHandle>,
	/// 원본의 네모. (왼쪽, 아래, 오른쪽, 위)
	pub source_rect: [i32; 4],
	/// 대상 판. (None 이면 화면)
	pub target: Option<RenderTargetHandle>,
	/// 대상의 네모. (왼쪽, 아래, 오른쪽, 위)
	pub target_rect: [i32; 4],
	/// 색을 옮긴다.
	pub is_color: bool,
	/// 깊이를 옮긴다.
	pub is_depth: bool,
	/// 스텐실을 옮긴다.
	pub is_stencil: bool,
	/// 선형으로 거른다.
	pub is_linear: bool,
}

//==============================================================================
/// 그리기 하나.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrawCall {
	/// 색인 버퍼로 그린다.
	pub is_indexed: bool,
	/// 첫 정점이나 첫 색인.
	pub first: u32,
	/// 정점이나 색인의 수.
	pub count: u32,
	/// 인스턴스 수.
	pub instance_count: u32,
}

//==============================================================================
/// 장치의 한도와 기능. (장치가 사는 동안 바뀌지 않는 것)
/// - 화면의 표본 수는 여기 없다. 엔진 화면 판을 쓰면 품질 설정에 따라 바뀌는 값이라, 판의 꼴을 묻는 GraphicsDevice::read_target_signature 의 몫이다.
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
	/// 아무것도 모르는 값. (모두 0 이고 없음, 컨텍스트를 잃어 물을 수 없는 동안 쓴다)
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
