//==============================================================================
//! 3D 렌더러 바탕. (vanilla.js graphics3d/renderer3d.js 의 Renderer3D, 재질 종류와 상관없이 모든 3D 렌더러가 같이 쓰는 프레임 체계)
//! - 프레임 시작과 끝: 보기와 투영, 절두체, 이번 프레임의 카메라(눈의 자리, 보는 방향, 거울), 보기 돌림과 카메라 기울임을 정하고,
//!   앞의 GL 상태를 적어 두었다가 끝에서 돌린다. (깊이를 비우는 것은 부르는 쪽이 정한다)
//! - 화면 사각형: 뷰포트 안의 사각형에만 그린다. (투영을 사각형으로 옮기고 가위를 켠다, 노드 안에 그리는 3D 뷰)
//! - 카메라 상대: 켜면 렌더 원점(눈의 자리)을 뺀 값으로 GPU 에 올린다. (언리얼 5 의 큰 세계 좌표, 유니티 HDRP 의 카메라 상대 렌더링과 같은 꼴)
//! - 그림자 깊이 패스: ShadowMap 과 ShadowAtlas 의 칸마다 빛의 보기와 투영으로 같은 프레임 체계를 돈다.
//! - 프레임 블록: 패스마다 값을 한 번 써서 유니폼 블록 고리의 칸에 올린다. (값이 같은 칸은 다시 쓴다) 바탕은 보기와 투영, 카메라, 보기 돌림, 카메라 기울임을 쓰고,
//!   셰이딩 모형의 렌더러가 나머지 칸(그림자, 모서리 어둠, 바깥선 같은)을 더 쓴다.
//! - 프레임 통계: 그린 수, 거른 수, 드로우콜을 프레임마다 센다.
//! - 메시 짓기: 꼭짓점 꼴 하나(MeshBuilder::read_arrays), 바깥선 껍데기, 모프 타깃 텍스처, 모형마다 한 인스턴스 버퍼를 올리고 지운다.
//! - 인스턴싱: 인스턴스 꼴(InstanceLayout3D)과 영구 인스턴스 버퍼를 짓고 고치고 지운다. 모형과 인스턴스 버퍼를 묶은 버텍스 어레이를 처음 그릴 때 짓는다.
//! - 뼈대: 뼈 행렬을 유니폼 블록(JointBlock)으로 올린다. (셰이딩 모형의 렌더러가 그릴 때 부른다)
//! - 텍스처 짓기: 색 공간(생성 때 정함)으로 형식을 가르고, 밉맵 텍스처의 품질(이방성, 해상도 한계)을 걸고 품질이 바뀌면 프레임 입구에서 다시 건다.
//! - 원본과 다른 점: 원본은 ToonRenderer 가 Renderer3D 를 상속하고, 바탕이 부르는 beginFrame, forgetAllUniformValues, writeFrameBlockValues 를 덮어쓴다.
//!   러스트는 ToonRenderer 가 Renderer3D 를 품고 Deref 로 바탕 함수를 그대로 내보인다. 툰 일을 더해야 하는 함수(begin_frame 들, end_frame, apply_frame_state,
//!   그림자 패스의 시작과 끝)는 ToonRenderer 가 같은 이름으로 다시 두어 툰 일을 하고 바탕을 부른다. GL 컨텍스트는 쥐지 않고 함수마다 받는다. (다른 러스트 렌더러와 같다)
//!   원본은 프레임 통계와 카메라를 객체로 주고, 러스트는 FrameStatistics3D 와 FrameCamera3D 로 준다. (ToonFrameStatistics, ToonFrameCamera 는 그 다른 이름) 재질과 그리기 길은 아직 셰이딩 모형의 렌더러가 쥔다.
//!   메시, 인스턴스 버퍼, 텍스처의 타입은 ToonMesh, ToonInstanceBuffer, ToonTextureOptions 같은 이름 그대로 여기로 옮겼다. (toon::toonrenderer 에서도 같은 것을 내보인다)
//==============================================================================
use std::borrow::Cow;
use std::cell::RefCell;
use crate::base::matrix4::Matrix4;
use crate::base::rect::Rect;
use crate::core::compressedtexture::CompressedTexture;
use crate::core::graphic::{GlBuffer, GlProgram, GlTexture, GlVertexArray};
use crate::core::graphicsdevice::gldevice::HandleTable;
use crate::core::graphicsdevice::{BufferDescriptor, BufferKind, BufferUpdate, IndexFormat, MipmapFilter, SamplerDescriptor, TextureData, TextureDescriptor, TextureFormat, TextureRegion, TextureUsage, VertexFormat, VertexInputBuilder, WrapMode};
use crate::graphics3d::camera3d::Camera3D;
use crate::graphics3d::hairshadow::HairShadowTarget;
use crate::graphics3d::shadowmap::{ShadowAtlas, ShadowMap};
use crate::graphics3d::GlFramebuffer;
use std::cell::Cell;
use std::collections::HashSet;
use crate::core::gluniform::GlUniformF64;
use crate::core::shaderprogram::ShaderProgram;
use crate::graphics3d::lightenvironment::{LightEnvironment, BAKED_FILL_BIT, BAKED_SUN_BIT, LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS, ToonPointLight};
use crate::graphics3d::pointlightlist::{CellPointLights, InstancePointLightCells, InstancePointLights, PointLightCells};
use crate::graphics3d::materialbase::MaterialBase;
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use crate::core::colorspace::{read_engine_color_space, ColorSpace};
use crate::graphics3d::jointblock::{JointBlockBuffer, JointBlockBufferPool};
use crate::graphics3d::skinnedmodel::{read_index_format, MorphTarget, SkinnedModel, MORPH_TARGET_MAXIMUM};
use crate::graphics3d::skinnedmodelmesh::DrawableInput;
use crate::graphics3d::drawrenderstate::{AppliedDrawRenderState, DrawRenderState};
use crate::graphics3d::stencilstate::{CompareFunction, StencilState};
use crate::graphics3d::texturequality::{create_quality_sampler, read_texture_level_count, read_texture_quality, TextureQualityTracker};
use crate::graphics3d::texturestreaming::{read_sphere_screen_height, TextureStreaming};
use crate::graphics3d::toon::meshbuilder::{ToonMeshArrays, SKIN_FLOAT_COUNT, VERTEX_FLOAT_COUNT};
use crate::graphics3d::toon::toonmaterial::ToonBufferUsage;

/// 프레임 블록의 바인딩 자리. (모든 3D 프로그램이 같은 블록 하나를 읽는다, 지금 블록 꼴은 툰 셰이더의 ToonFrame, std140)
pub(crate) const FRAME_BLOCK_BINDING: u32 = 2;
/// 프레임 블록의 float 수.
pub(crate) const FRAME_BLOCK_FLOAT_COUNT: usize = 176;
/// 프레임 블록 장(유니폼 버퍼 하나)마다 칸 수. (하나면 장을 통째 bind_buffer_base 로 묶어 멈춘 장면의 GL 호출이 값마다 버퍼를 짓던 꼴과 같다, 여럿이면 칸을 bind_buffer_range 로 고른다)
const FRAME_RING_SLOT_COUNT: usize = 1;
/// 장을 다시 쓰기 전에 아무 칸도 안 쓰고 지나야 할 begin_frame 수. (GPU 가 아직 읽는 장을 고치지 않는다, 그림자와 선의 판까지 화면 한 장에 begin_frame 이 둘셋이라 화면 세 장 남짓)
const FRAME_RING_LATENCY: u64 = 8;
/// UNIFORM_BUFFER_OFFSET_ALIGNMENT 의 쓸 수 있는 가장 큰 값. (칸 사이 걸음, 칸이 여럿일 때만 쓴다)
const FRAME_RING_ALIGNMENT: usize = 256;

/// 어트리뷰트 자리. (모든 3D 프로그램이 같은 자리를 쓴다, 인스턴스 꼴의 사용자 어트리뷰트는 13 부터, 옛 이름 TOON_ATTRIBUTE_LOCATIONS 는 같은 값)
///
/// # 예제
/// 모형 행렬 첫 열과 UV 의 자리 읽기
/// ```rust
/// use vanilla::{ATTRIBUTE_LOCATIONS_3D, TOON_ATTRIBUTE_LOCATIONS};
///
/// let read_location = |name: &str| ATTRIBUTE_LOCATIONS_3D.iter().find(|(attribute_name, _)| *attribute_name == name).map(|(_, location)| *location);
/// assert_eq!(read_location("instanceMatrix0"), Some(7));
/// assert_eq!(read_location("vertexUv"), Some(12));
/// assert_eq!(ATTRIBUTE_LOCATIONS_3D, TOON_ATTRIBUTE_LOCATIONS);
/// ```
pub const ATTRIBUTE_LOCATIONS_3D: [(&str, u32); 13] = [
	("vertexPosition", 0),
	("vertexNormal", 1),
	("vertexColor", 2),
	("vertexMaterial", 3),
	("vertexDetail", 4),
	("vertexJoints", 5),
	("vertexWeights", 6),
	("instanceMatrix0", 7),
	("instanceMatrix1", 8),
	("instanceMatrix2", 9),
	("instanceMatrix3", 10),
	("instanceTint", 11),
	("vertexUv", 12),
];
/// 자주 쓰는 어트리뷰트 자리. (꼭짓점 색, 모형 행렬 첫 열, 곱하는 색, UV)
const VERTEX_COLOR_LOCATION: u32 = 2;
pub(crate) const INSTANCE_MATRIX_LOCATION: u32 = 7;
pub(crate) const INSTANCE_TINT_LOCATION: u32 = 11;
pub(crate) const UV_LOCATION: u32 = 12;
/// 인스턴스 꼴 없이 그릴 때의 인스턴스 버퍼 float 수. (모형 행렬 16 + 곱하는 색 4, 옛 이름 TOON_INSTANCE_FLOAT_COUNT 와 같은 값)
const DEFAULT_INSTANCE_FLOAT_COUNT: usize = 20;
/// 모형 하나가 껍데기 꼭짓점 색을 붙였다고 기억할 버텍스 어레이 수. (넘으면 비우고 다시 붙인다)
const OUTLINE_COLOR_VERTEX_ARRAY_LIMIT: usize = 64;
/// 텍스처를 올릴 때 고르는 유닛. (그리기가 묶는 유닛을 건드리지 않게, 셰이딩 모형의 기본색 유닛과 같은 4)
const TEXTURE_UPLOAD_UNIT: u32 = 4;
/// 모프 타깃 텍스처 유닛. (정점 셰이더가 읽는 샘플러 하나, 조각 셰이더 유닛 0 ~ 21 뒤, WebGL2 가 보장하는 합친 유닛 32 안, 모프를 쓰는 그리기만 묶는다)
pub(crate) const MORPH_TEXTURE_UNIT: u32 = 22;
/// 모형마다 다른 번호를 주는 셈. (인스턴스 버퍼가 모형마다 지은 버텍스 어레이를 가린다)
pub(crate) static NEXT_MESH_ID: AtomicU64 = AtomicU64::new(1);

/// 인스턴스 꼴에 넣을 수 있는 사용자 어트리뷰트 수의 상한. (어트리뷰트 자리 13, 14, 15)
pub const TOON_MAXIMUM_INSTANCE_ATTRIBUTES: usize = 3;

/// 사용자 인스턴스 어트리뷰트의 첫 자리.
pub const TOON_FIRST_INSTANCE_ATTRIBUTE_LOCATION: u32 = 13;

/// 인스턴스 꼴에서 엔진이 모형 행렬로 읽는 이름. (수 16)
pub const TOON_INSTANCE_MATRIX_NAME: &str = "instanceMatrix";

/// 인스턴스 꼴에서 엔진이 곱하는 색으로 읽는 이름. (수 4)
pub const TOON_INSTANCE_TINT_NAME: &str = "instanceTint";

/// 인스턴스 꼴에서 화면 공간 바깥선이 인스턴스마다의 선 번호로 읽는 이름. (수 1, 1 ~ SCREEN_OUTLINE_MAXIMUM_LINE_ID)
pub const TOON_INSTANCE_LINE_ID_NAME: &str = "instanceLineId";

/// 선 번호 어트리뷰트의 자리. (사용자 어트리뷰트의 마지막 자리, 선의 판 셰이더가 이 자리에서 읽는다)
pub const TOON_INSTANCE_LINE_ID_LOCATION: u32 = TOON_FIRST_INSTANCE_ATTRIBUTE_LOCATION + TOON_MAXIMUM_INSTANCE_ATTRIBUTES as u32 - 1;

/// 인스턴스 꼴마다 다른 번호를 주는 셈. (렌더러의 프로그램 캐시 열쇠, 0 은 기본, 머티리얼 번호는 MaterialBase 가 준다)
static NEXT_INSTANCE_LAYOUT_ID: AtomicU32 = AtomicU32::new(1);

//==============================================================================
/// 그린 수와 거른 수. (한 프레임, begin_frame 이 비운다)
///
/// # 예제
/// 한 프레임을 그린 뒤 드로우콜과 거른 수 찍기
/// ```rust,no_run
/// use vanilla::{FrameStatistics3D, ToonRenderer};
///
/// fn print_statistics(renderer: &ToonRenderer) {
/// 	let statistics: FrameStatistics3D = renderer.get_frame_statistics();
/// 	println!("draw calls {}, drawn {}, culled {}", statistics.draw_call_count, statistics.drawn_object_count, statistics.culled_object_count);
/// }
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, Default)]
pub struct FrameStatistics3D {
	/// 드로우콜 수.
	pub draw_call_count: u32,
	/// 그린 모형 수. (인스턴스는 하나씩 센다)
	pub drawn_object_count: u32,
	/// 화면 밖이라 거른 모형 수. (인스턴스는 하나씩 센다)
	pub culled_object_count: u32,
	/// 몸 그리기마다 물체별 빛 목록이 걸러 건너뛴 점광 수의 합. (원본 culledPointLightCount)
	pub culled_point_light_count: u32,
	/// 머티리얼 샘플러가 많아 모서리 어둠 없이 그린 몸 그리기 수. (원본 ambientOcclusionSkippedDrawCount)
	pub ambient_occlusion_skipped_draw_count: u32,
}

//==============================================================================
/// 보기와 투영에서 읽은 카메라. (position 은 원근이면 [x, y, z, 1], 직교면 [0, 0, 0, 0], forward 는 보는 방향, is_mirrored 는 보기 행렬이 거울에 비쳤는지)
///
/// # 예제
/// 보기와 투영 행렬에서 눈의 자리와 보는 방향 읽기
/// ```rust
/// use vanilla::{read_frame_camera, Matrix4, Vector3};
///
/// let mut view_projection_matrix = Matrix4::create_perspective(0.8, 16.0 / 9.0, 0.1, 100.0);
/// view_projection_matrix.multiply(&Matrix4::create_look_at(Vector3::create(0.0, 2.0, 5.0), Vector3::create(0.0, 2.0, 0.0), Vector3::create(0.0, 1.0, 0.0)));
/// let frame_camera = read_frame_camera(&view_projection_matrix);
/// assert_eq!(frame_camera.position[3], 1.0);
/// assert!((frame_camera.position[2] - 5.0).abs() < 0.001);
/// assert!(frame_camera.forward[2] < -0.999);
/// assert!(!frame_camera.is_mirrored);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameCamera3D {
	/// 눈의 자리. ([x, y, z, 1] 원근, [0, 0, 0, 0] 직교)
	pub position: [f64; 4],
	/// 보는 방향. ([x, y, z], 단위)
	pub forward: [f64; 3],
	/// 보기 행렬이 거울에 비쳤는지.
	pub is_mirrored: bool,
}

//==============================================================================
/// begin_frame 앞의 그리기 상태.
//==============================================================================
struct SavedState {
	is_blend_enabled: bool,
	is_depth_test_enabled: bool,
	is_cull_face_enabled: bool,
	depth_mask: bool,
	blend_source_rgb: i32,
	blend_destination_rgb: i32,
	blend_source_alpha: i32,
	blend_destination_alpha: i32,
	program: Option<GlProgram>,
	vertex_array: Option<GlVertexArray>,
	viewport: [i32; 4],
	framebuffer: Option<GlFramebuffer>,
	/// 고른 텍스처 유닛.
	active_texture: i32,
	/// 유닛 0 에 묶인 텍스처. (엔진 2D 가 기억하는 유닛)
	first_unit_texture: Option<GlTexture>,
}

//==============================================================================
/// 유니폼 블록 값의 해시. (원본 readBlockHash, float 의 비트로, 프레임 블록과 재질 블록이 같이 쓴다)
/// - 그리기마다 재질 블록의 76 칸을 읽는다. 네 갈래로 나눠 곱해 앞의 곱셈을 기다리지 않는다. (맥 M2 에서 한 칸씩 곱하는 FNV-1a 의 52 ns 가 17 ns) 값이 같은지는 비트로 다시 견주므로 원본의 해시와 달라도 된다.
//==============================================================================
pub(crate) fn read_block_hash(bits: &[u32]) -> u32 {
	const MULTIPLIER: u64 = 0x9E37_79B9_7F4A_7C15;
	fn mix(lane: u64, low: u32, high: u32) -> u64 {
		let product = (lane ^ (low as u64 | (high as u64) << 32)).wrapping_mul(MULTIPLIER);
		product ^ (product >> 32)
	}
	let mut lane_list: [u64; 4] = [1, 2, 3, 4];
	let mut chunk_list = bits.chunks_exact(8);
	for chunk in &mut chunk_list {
		for (lane, pair) in lane_list.iter_mut().zip(chunk.chunks_exact(2)) {
			*lane = mix(*lane, pair[0], pair[1]);
		}
	}
	for (lane, pair) in lane_list.iter_mut().zip(chunk_list.remainder().chunks(2)) {
		*lane = mix(*lane, pair[0], pair.get(1).copied().unwrap_or(0));
	}
	let hash = lane_list.into_iter().fold(0u64, |hash, lane| (hash ^ lane).wrapping_mul(MULTIPLIER).rotate_left(29));
	(hash ^ (hash >> 32)) as u32
}

//==============================================================================
/// 모형 행렬을 월드에서 옮긴 행렬. (옮김 x 모형 행렬, f64 로 셈한 뒤 f32 칸에 담는다, 원본 writeShiftedModelElements)
/// - 아핀 행렬이면 이동 칸만 바뀐다. (아래 줄 w 를 곱해 더하므로 다른 칸은 0 을 더한 그대로)
///
/// # 인자
/// - `model_matrix`: 모형 행렬.
/// - `shift`: 월드 옮김. [x, y, z]
///
/// # 돌려줌
/// 옮긴 행렬.
//==============================================================================
pub(crate) fn create_shifted_matrix(model_matrix: &Matrix4, shift: [f64; 3]) -> Matrix4 {
	let mut shifted_matrix = *model_matrix;
	let elements = &mut shifted_matrix.elements;
	for column in 0..4 {
		let offset = column * 4;
		let w = elements[offset + 3] as f64;
		elements[offset] = (elements[offset] as f64 + shift[0] * w) as f32;
		elements[offset + 1] = (elements[offset + 1] as f64 + shift[1] * w) as f32;
		elements[offset + 2] = (elements[offset + 2] as f64 + shift[2] * w) as f32;
	}
	shifted_matrix
}

//==============================================================================
/// 보기 행렬의 카메라 상대 꼴 읽기. (눈을 원점에 둔 보기와 눈의 자리, 원 행렬 길, 원본 readRelativeView)
/// - 눈은 보기 행렬의 이동과 돌림으로 셈한다. (Camera3D::set_matrices 와 같은 셈, f32 행렬이라 이동 칸의 걸음만큼 정밀하다)
///   상대 보기는 받은 행렬의 이동 칸을 0 으로 둔 것이다.
///
/// # 인자
/// - `view_matrix`: 보기 행렬. (월드 → 카메라 강체 변환)
///
/// # 돌려줌
/// (눈을 원점에 둔 보기, 눈의 자리 [x, y, z])
//==============================================================================
pub(crate) fn read_relative_view(view_matrix: &Matrix4) -> (Matrix4, [f64; 3]) {
	let view_elements = view_matrix.read_elements();
	let translation_x = view_elements[12];
	let translation_y = view_elements[13];
	let translation_z = view_elements[14];
	let eye_x = -(view_elements[0] * translation_x + view_elements[1] * translation_y + view_elements[2] * translation_z);
	let eye_y = -(view_elements[4] * translation_x + view_elements[5] * translation_y + view_elements[6] * translation_z);
	let eye_z = -(view_elements[8] * translation_x + view_elements[9] * translation_y + view_elements[10] * translation_z);
	let mut relative_view_matrix = *view_matrix;
	relative_view_matrix.elements[12] = 0.0;
	relative_view_matrix.elements[13] = 0.0;
	relative_view_matrix.elements[14] = 0.0;
	(relative_view_matrix, [eye_x, eye_y, eye_z])
}

//==============================================================================
/// 프레임 블록 장 하나. (원본 createFrameRing 의 pages 칸, 유니폼 버퍼 하나)
//==============================================================================
struct FramePage {
	buffer: GlBuffer,
	/// 칸마다 쓴 값의 비트. (칸마다 FRAME_BLOCK_FLOAT_COUNT)
	bits: Vec<u32>,
	hashes: Vec<u32>,
	count: usize,
	use_frame: u64,
	write_frame: u64,
}

//==============================================================================
/// 프레임 블록 고리. (원본 createFrameRing 의 결과와 #frameBlock, #frameBlockOffset, #frameBlockSerial)
//==============================================================================
struct FrameRing {
	values: [f32; FRAME_BLOCK_FLOAT_COUNT],
	stride: usize,
	pages: Vec<FramePage>,
	write_page: Option<usize>,
	bound_buffer: Option<GlBuffer>,
	bound_offset: i64,
	/// 지금 frame_serial 의 프레임 블록이 든 장의 번호와 그 안의 칸 자리. (바이트)
	block_page: Option<usize>,
	block_offset: usize,
	/// block_page 를 고른 frame_serial. (같으면 다시 고르지 않는다)
	block_serial: u64,
}

impl FrameRing {
	//==============================================================================
	/// 새로 만든다.
	//==============================================================================
	fn new() -> FrameRing {
		let stride = (FRAME_BLOCK_FLOAT_COUNT * 4).div_ceil(FRAME_RING_ALIGNMENT) * FRAME_RING_ALIGNMENT;
		FrameRing { values: [0.0; FRAME_BLOCK_FLOAT_COUNT], stride, pages: Vec::new(), write_page: None, bound_buffer: None, bound_offset: -1, block_page: None, block_offset: 0, block_serial: 0 }
	}
}

//==============================================================================
/// f64, u32 배열을 바이트로 본다. (GL 버퍼 업로드용)
//==============================================================================
pub(crate) fn float_slice_to_bytes(values: &[f32]) -> &[u8] {
	unsafe {
		std::slice::from_raw_parts(values.as_ptr() as *const u8, std::mem::size_of_val(values))
	}
}

//==============================================================================
/// 보기와 투영 행렬에서 절두체의 면 여섯. (ax + by + cz + d >= 0 이 안쪽, 정규화)
///
/// # 인자
/// - `matrix`: 보기와 투영 행렬. (투영 x 보기)
///
/// # 돌려줌
/// 면 여섯의 [a, b, c, d]. (왼쪽, 오른쪽, 아래, 위, 가까운 면, 먼 면)
//==============================================================================
pub fn extract_frustum_planes(matrix: &Matrix4) -> [[f64; 4]; 6] {
	let elements = matrix.read_elements();
	let row = |row_index: usize| [elements[row_index], elements[4 + row_index], elements[8 + row_index], elements[12 + row_index]];
	let row0 = row(0);
	let row1 = row(1);
	let row2 = row(2);
	let row3 = row(3);
	let combine = |first: [f64; 4], second: [f64; 4], sign: f64| [first[0] + second[0] * sign, first[1] + second[1] * sign, first[2] + second[2] * sign, first[3] + second[3] * sign];
	let mut planes = [combine(row3, row0, 1.0), combine(row3, row0, -1.0), combine(row3, row1, 1.0), combine(row3, row1, -1.0), combine(row3, row2, 1.0), combine(row3, row2, -1.0)];
	for plane in planes.iter_mut() {
		let length = (plane[0] * plane[0] + plane[1] * plane[1] + plane[2] * plane[2]).sqrt();
		if length > 0.0 {
			for value in plane.iter_mut() {
				*value /= length;
			}
		}
	}
	planes
}

//==============================================================================
/// 세 벡터를 행으로 둔 3x3 의 행렬식.
//==============================================================================
fn read_determinant(first: [f64; 3], second: [f64; 3], third: [f64; 3]) -> f64 {
	first[0] * (second[1] * third[2] - second[2] * third[1]) - first[1] * (second[0] * third[2] - second[2] * third[0]) + first[2] * (second[0] * third[1] - second[1] * third[0])
}

//==============================================================================
/// 모형 행렬 왼쪽 위 3x3 의 행렬식. (음수면 거울에 비친 행렬, 감기가 뒤집힌다)
///
/// # 인자
/// - `matrix`: 모형 행렬.
///
/// # 돌려줌
/// 왼쪽 위 3x3 의 행렬식. (음수면 거울에 비친 행렬)
//==============================================================================
pub fn read_matrix_determinant(matrix: &Matrix4) -> f64 {
	let elements = matrix.read_elements();
	read_determinant([(elements[0]), (elements[1]), (elements[2])], [(elements[4]), (elements[5]), (elements[6])], [(elements[8]), (elements[9]), (elements[10])])
}

//==============================================================================
/// 모형을 감기를 뒤집어 그릴지. (모형 행렬이나 스킨 모형의 지금 자세 가운데 하나만 거울이면 true, 그리기 꼴이 is_mirrored 를 주지 않았을 때, 원본 isMirroredMesh)
/// - glTF 2.0: 노드의 전역 변환의 행렬식이 음수면 감기가 뒤집힌다. 스킨 모형은 노드의 변환이 관절 행렬에 들어 있어 모형이 따로 알린다. (is_pose_mirrored)
//==============================================================================
pub(crate) fn is_mirrored_mesh(mesh: &ToonMesh, model_matrix: &Matrix4) -> bool {
	(read_matrix_determinant(model_matrix) < 0.0) != mesh.is_pose_mirrored
}

//==============================================================================
/// 보기와 투영 행렬에서 카메라 읽기. (원근이면 눈의 자리, 직교면 보는 방향, 행렬이 거울에 비친 것인지)
/// - 원근: 클립 x, y, w 가 모두 0 이 되는 점이 눈이다. (행 0, 1, 3 의 연립 방정식)
/// - 직교: 행 3 의 xyz 가 0 이라 눈이 무한히 멀다. 보는 방향은 행 0, 1 의 외적을 깊이가 느는 쪽으로 둔다.
/// - 보통의 투영(가까운 면 < 먼 면)은 왼쪽 위 3x3 의 행렬식이 음수다. 양수면 보기 행렬이 거울에 비친 것이다.
///
/// # 인자
/// - `matrix`: 보기와 투영 행렬.
///
/// # 돌려줌
/// 읽은 카메라. (position [x, y, z, w(1 원근, 0 직교)], forward [x, y, z], is_mirrored)
//==============================================================================
pub fn read_frame_camera(matrix: &Matrix4) -> FrameCamera3D {
	let elements = matrix.read_elements();
	let row = |row_index: usize| [elements[row_index], elements[4 + row_index], elements[8 + row_index], elements[12 + row_index]];
	let row0 = row(0);
	let row1 = row(1);
	let row2 = row(2);
	let row3 = row(3);
	let xyz = |value: [f64; 4]| [value[0], value[1], value[2]];
	let is_mirrored = read_determinant(xyz(row0), xyz(row1), xyz(row2)) > 0.0;
	let mut forward = [row0[1] * row1[2] - row0[2] * row1[1], row0[2] * row1[0] - row0[0] * row1[2], row0[0] * row1[1] - row0[1] * row1[0]];
	let forward_length = (forward[0] * forward[0] + forward[1] * forward[1] + forward[2] * forward[2]).sqrt();
	if forward_length > 0.0 {
		forward = [forward[0] / forward_length, forward[1] / forward_length, forward[2] / forward_length];
	}
	if forward[0] * row2[0] + forward[1] * row2[1] + forward[2] * row2[2] < 0.0 {
		forward = [-forward[0], -forward[1], -forward[2]];
	}
	let determinant = read_determinant(xyz(row0), xyz(row1), xyz(row3));
	if determinant.abs() < 1e-12 {
		return FrameCamera3D { position: [0.0; 4], forward, is_mirrored };
	}
	let constant = [-row0[3], -row1[3], -row3[3]];
	let position_x = read_determinant([(constant[0]), (row0[1]), (row0[2])], [(constant[1]), (row1[1]), (row1[2])], [(constant[2]), (row3[1]), (row3[2])]) / determinant;
	let position_y = read_determinant([(row0[0]), (constant[0]), (row0[2])], [(row1[0]), (constant[1]), (row1[2])], [(row3[0]), (constant[2]), (row3[2])]) / determinant;
	let position_z = read_determinant([(row0[0]), (row0[1]), (constant[0])], [(row1[0]), (row1[1]), (constant[1])], [(row3[0]), (row3[1]), (constant[2])]) / determinant;
	FrameCamera3D { position: [position_x, position_y, position_z, 1.0], forward, is_mirrored }
}

//==============================================================================
/// 보기와 투영 행렬에서 보기 돌림 3x3 읽기. (열 차례, 행이 오른쪽, 위, 뒤, 매트캡의 보기 공간 노멀을 셀 때)
/// - 오른쪽은 행 0 의 xyz 에서 보는 방향 몫을 뺀 것이다. (대칭 원근과 직교, 화면 사각형으로 옮긴 투영 모두)
///
/// # 인자
/// - `view_projection_matrix`: 보기와 투영 행렬.
/// - `forward`: 보는 방향. (read_frame_camera 의 forward)
///
/// # 돌려줌
/// mat3 의 수 9. (열 차례)
//==============================================================================
pub fn read_view_rotation(view_projection_matrix: &Matrix4, forward: [f64; 3]) -> [f64; 9] {
	let elements = view_projection_matrix.read_elements();
	let row_x = [elements[0], elements[4], elements[8]];
	let along = row_x[0] * forward[0] + row_x[1] * forward[1] + row_x[2] * forward[2];
	let mut right = [row_x[0] - forward[0] * along, row_x[1] - forward[1] * along, row_x[2] - forward[2] * along];
	let right_length = crate::base::trigonometry::hypot_list(&right);
	right = if right_length > 0.000001 { [right[0] / right_length, right[1] / right_length, right[2] / right_length] } else { [1.0, 0.0, 0.0] };
	let up = [right[1] * forward[2] - right[2] * forward[1], right[2] * forward[0] - right[0] * forward[2], right[0] * forward[1] - right[1] * forward[0]];
	[right[0], up[0], -forward[0], right[1], up[1], -forward[1], right[2], up[2], -forward[2]]
}

//==============================================================================
/// 카메라 기울임을 되돌리는 각 읽기. (유니티 툰 셰이더의 천사 고리 Camera Rolling Stabilizer 와 같은 셈, 원본 readCameraRoll)
/// - 카메라 오른쪽(보기 돌림의 행 0)과 수평 오른쪽 축이 이루는 각 roll, 오른쪽의 y 가 음수면 쪽 dir 이 -1, 돌려주는 각은 -(dir x roll) 이다.
/// - 유니티는 왼손 좌표라 수평 오른쪽 축이 cross(뒤, 위) 이고, 엔진은 오른손 좌표라 같은 쪽이 cross(앞, 위) 다. 거울에 비친 프레임이면 축을 뒤집는다. (유니티 툰 셰이더의 mirrorFlag)
/// - 바로 위나 아래를 보면 수평 축이 없어 0 이다.
///
/// # 인자
/// - `view_rotation`: mat3 의 수 9. (read_view_rotation 의 결과, 열 차례)
/// - `is_mirrored`: 보기 행렬이 거울에 비쳤는지. (read_frame_camera 의 is_mirrored)
///
/// # 돌려줌
/// 천사 고리 UV 를 (0.5, 0.5) 둘레로 돌릴 각. (라디안)
//==============================================================================
pub fn read_camera_roll(view_rotation: &[f32; 9], is_mirrored: bool) -> f64 {
	let right = [view_rotation[0], view_rotation[3], view_rotation[6]];
	let forward = [-view_rotation[2], -view_rotation[5], -view_rotation[8]];
	let axis_sign = if is_mirrored { -1.0 } else { 1.0 };
	let right_axis = [-forward[2] * axis_sign, 0.0, forward[0] * axis_sign];
	let axis_length = (right_axis[0] * right_axis[0] + right_axis[1] * right_axis[1] + right_axis[2] * right_axis[2]).sqrt();
	let right_length = (right[0] * right[0] + right[1] * right[1] + right[2] * right[2]).sqrt();
	if axis_length < 0.000001 || right_length < 0.000001 {
		return 0.0;
	}
	let cosine = (right_axis[0] * right[0] + right_axis[1] * right[1] + right_axis[2] * right[2]) / (axis_length * right_length);
	let roll = cosine.clamp(-1.0, 1.0).acos();
	let direction = if right[1] < 0.0 { -1.0 } else { 1.0 };
	(-(direction * roll)) as f64
}

//==============================================================================
/// 부르는 쪽의 상태로 그리는 패스의 값. (원본 beginDirectPass 의 directPass, SkinnedModelRenderer 가 제 그리기마다 연다)
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub(crate) struct DirectPass3D {
	/// 눈의 자리. (렌더 원점을 뺀 것)
	pub(crate) camera_position: [f64; 3],
	/// 렌더 원점. (카메라 상대가 아니면 None)
	pub(crate) render_origin: Option<[f64; 3]>,
	/// 그림자 깊이만 그리는지.
	pub(crate) is_depth_only: bool,
	/// 그림자 깊이에서 알파 시험을 하지 않을지. (버리는 재질도 버리지 않고 드리운다)
	pub(crate) is_depth_solid: bool,
	/// 꼴 없이 스킨 모형을 그리는지. (장면 키워드 plainDraw 의 갈래)
	pub(crate) is_plain: bool,
	/// 프로브를 고를 월드 구. ([x, y, z, 반지름], None 이면 그리기의 경계 구)
	pub(crate) probe_sphere: Option<[f64; 4]>,
}

//==============================================================================
/// 3D 렌더러 바탕. (머리말)
///
/// # 예제
/// 오른쪽 위 사각형에만 그리는 프레임 열고 닫기
/// ```rust,no_run
/// use vanilla::{Matrix4, Renderer3D, Vector3};
///
/// fn open_frame(gl: &vanilla::GlContext) {
/// 	let mut renderer = Renderer3D::new();
/// 	renderer.set_screen_rect(200.0, 16.0, 104.0, 78.0);
/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 1.0, 3.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
/// 	renderer.begin_frame_with_matrices(gl, &view_matrix, &Matrix4::create_perspective(0.8, 104.0 / 78.0, 0.1, 20.0));
/// 	let is_shadow_pass = renderer.is_shadow_pass();
/// 	renderer.end_frame(gl);
/// 	renderer.clear_screen_rect();
/// 	assert!(!is_shadow_pass);
/// 	assert_eq!(renderer.get_frame_statistics().draw_call_count, 0);
/// 	renderer.destroy(gl);
/// }
/// ```
//==============================================================================
pub struct Renderer3D {
	/// 이번 패스의 보기와 투영. (화면 사각형을 걸면 그 사각형으로 옮긴 것)
	pub(crate) view_projection_matrix: Matrix4,
	/// apply_clip_shift 가 옮기기 전의 보기와 투영. (원본 #unshiftedViewProjectionElements, release_clip_shift 가 되돌린다)
	unshifted_view_projection_matrix: Matrix4,
	/// 절두체의 면 여섯.
	pub(crate) frustum_planes: [[f64; 4]; 6],
	/// 눈의 자리. ([x, y, z, 1] 원근, [0, 0, 0, 0] 직교)
	pub(crate) camera_position: [f64; 4],
	/// 보는 방향.
	pub(crate) camera_forward: [f64; 3],
	/// 보기 행렬이 거울에 비쳤는지.
	pub(crate) is_frame_mirrored: bool,
	/// 그림자 깊이 패스 중인지.
	pub(crate) is_shadow_pass: bool,
	/// 프레임 값이 바뀔 때마다 오르는 번호. (프레임 블록을 다시 쓸지 가른다)
	pub(crate) frame_serial: u64,
	/// begin_frame 마다 오르는 번호. (프레임 블록 장을 다시 쓸 수 있는지 가른다)
	pub(crate) frame_number: u64,
	/// 프레임 블록 고리. (장의 칸마다 한 패스의 값, GPU 가 읽는 장은 고치지 않는다)
	frame_ring: RefCell<FrameRing>,
	/// 앞의 그리기 상태. (끝이 돌린다)
	saved_state: Option<SavedState>,
	/// 한 프레임의 그린 수와 거른 수와 드로우콜.
	pub(crate) frame_statistics: FrameStatistics3D,
	/// 그릴 화면 사각형. (뷰포트 픽셀, 왼쪽 위 원점, None 이면 뷰포트 전체)
	screen_rect: Option<Rect>,
	/// begin_frame 이 가위를 켰는지.
	is_scissor_applied: bool,
	/// 이번 프레임의 보기 돌림 3x3. (열 차례, 매트캡의 보기 공간 노멀)
	pub(crate) view_rotation: [f32; 9],
	/// 이번 프레임의 카메라 기울임을 되돌리는 각. (라디안, 천사 고리)
	pub(crate) camera_roll: f64,
	/// 셰이더 시간 애니메이션이 읽는 프레임 시각. (초, 원본 #frameTime, set_frame_time, 프레임 블록의 frameTime)
	frame_time: f64,
	/// 카메라 상대 렌더링을 켰는지. (원본 #isCameraRelativeRendering, set_camera_relative_rendering)
	pub(crate) is_camera_relative_rendering: bool,
	/// 지금 패스가 렌더 원점을 뺀 값으로 그리는지. (원본 #isRelativePass)
	pub(crate) is_relative_pass: bool,
	/// 지금 패스의 렌더 원점. (f64, 카메라 상대가 아니면 원점)
	pub(crate) render_origin: [f64; 3],
	/// 색 공간. (원본 #colorSpace, 생성 때 정함, 프로그램의 정의와 색 텍스처 형식을 가른다)
	pub(crate) color_space: ColorSpace,
	/// create_texture, create_texture_async 로 지은 밉맵 텍스처의 품질(이방성, 해상도 한계) 다시 걸기. (원본 #textureQualityTracker, delete_texture 가 뺀다, 비동기 퓨처가 같이 쥔다)
	pub(crate) texture_quality_tracker: Rc<TextureQualityTracker>,
	/// 텍스처 스트리밍. (create_texture 의 옵션 is_streamed 로 지은 텍스처, 비동기로 짓는 퓨처가 함께 쥔다)
	pub(crate) texture_streaming: Rc<TextureStreaming>,
	/// 뼈 행렬 유니폼 블록의 버퍼. (뼈 행렬 96 개는 기본 블록 정점 유니폼 한도를 넘어 블록으로 올린다, 셰이딩 모형의 렌더러가 생성 때 짓는다)
	pub(crate) joint_block_buffer: Option<JointBlockBuffer>,
	/// 스킨 모형의 뼈 행렬 블록 버퍼 모음. (모형마다 하나, upload_drawable_joint_matrices, 그리기 줄이 선의 판을 그리는 동안 ScreenOutline 도 같이 쓴다)
	pub(crate) joint_block_buffer_pool: Rc<JointBlockBufferPool>,
	/// 재질 블록 갈래. (원본 #materialBlocks, 값이 같은 재질 블록은 하나, 셰이딩 모형이 재질 값을 쓴다, read_material_block_index)
	pub(crate) material_blocks: RefCell<BlockCache>,
	/// 그리기 줄의 깊이 먼저 그리기 중인지. (원본 #isDepthPrepass, 스텐실은 견주기만 하고 깊이 쓰기는 그리기 줄이 정한다)
	pub(crate) is_depth_prepass: bool,
	/// 그리기마다의 스텐실, 깊이 비교, 깊이 쓰기.
	draw_render_state: DrawRenderState,
	/// 물체별 빛 목록에 쓸 점광 자리. (원본 #cullLightEnvironment, #cullLightVersion, #cullLightOrigin, #cullLightBits, #cullLightValues)
	pub(crate) point_light_cull: PointLightCullCache,
	/// 부르는 쪽이 건 GL 상태 그대로 그리는 패스인지. (원본 #isDirectPass, begin_direct_pass)
	is_direct_pass: bool,
	/// 부르는 쪽의 상태로 그리는 패스에서 마지막으로 올리고 묶은 뼈 행렬 배열의 주소. (원본 #directJointMatrices, 같은 뼈대의 드로어블이 이어지면 다시 견주지 않는다)
	direct_joint_matrices: Cell<usize>,
}

impl Default for Renderer3D {
	//==============================================================================
	/// 기본값. (Renderer3D::new 와 같다)
	//==============================================================================
	fn default() -> Renderer3D {
		Renderer3D::new()
	}
}

impl Renderer3D {
	//==============================================================================
	/// 생성. (원본 new Renderer3D(gl), 러스트는 GL 컨텍스트를 함수마다 받는다)
	///
	/// # 돌려줌
	/// 새 렌더러 바탕.
	//==============================================================================
	pub fn new() -> Renderer3D {
		Renderer3D {
			view_projection_matrix: Matrix4::default(),
			unshifted_view_projection_matrix: Matrix4::default(),
			frustum_planes: [[0.0, 0.0, 0.0, 1.0]; 6],
			camera_position: [0.0; 4],
			camera_forward: [0.0, 0.0, -1.0],
			is_frame_mirrored: false,
			is_shadow_pass: false,
			frame_serial: 1,
			frame_number: 0,
			frame_ring: RefCell::new(FrameRing::new()),
			saved_state: None,
			frame_statistics: FrameStatistics3D::default(),
			screen_rect: None,
			is_scissor_applied: false,
			view_rotation: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
			camera_roll: 0.0,
			frame_time: 0.0,
			is_camera_relative_rendering: false,
			is_relative_pass: false,
			render_origin: [0.0; 3],
			color_space: read_engine_color_space(),
			texture_quality_tracker: Rc::new(TextureQualityTracker::new()),
			texture_streaming: Rc::new(TextureStreaming::new()),
			joint_block_buffer: None,
			joint_block_buffer_pool: Rc::new(JointBlockBufferPool::default()),
			material_blocks: RefCell::new(BlockCache::new(MATERIAL_BLOCK_BINDING, MATERIAL_BLOCK_FLOAT_COUNT)),
			is_depth_prepass: false,
			draw_render_state: DrawRenderState::new("Renderer3D"),
			point_light_cull: PointLightCullCache::new(),
			is_direct_pass: false,
			direct_joint_matrices: Cell::new(0),
		}
	}

	//==============================================================================
	/// 알림 글의 앞에 붙일 렌더러 이름 정하기. (원본 생성 옵션 ownerName, 안쪽에 렌더러를 품은 렌더러가 제 이름으로 알린다)
	//==============================================================================
	pub(crate) fn set_owner_name(&mut self, owner_name: &'static str) {
		self.draw_render_state = DrawRenderState::new(owner_name);
	}

	//==============================================================================
	/// 렌더러 지우기. (프레임 블록 버퍼와 뼈 행렬 블록 버퍼와 재질 블록 버퍼, 모형과 인스턴스 버퍼와 텍스처는 따로)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	//==============================================================================
	pub fn destroy(&self, gl: &crate::GlContext) {
		let mut frame_ring = self.frame_ring.borrow_mut();
		for page in frame_ring.pages.drain(..) {
			gl.delete_device_buffer(page.buffer);
		}
		frame_ring.write_page = None;
		frame_ring.bound_buffer = None;
		frame_ring.block_page = None;
		if let Some(joint_block_buffer) = &self.joint_block_buffer {
			joint_block_buffer.destroy(gl);
		}
		self.joint_block_buffer_pool.destroy(gl);
		clear_block_cache(gl, &mut self.material_blocks.borrow_mut());
		self.texture_streaming.destroy(gl);
	}

	//==============================================================================
	/// 그리기 전의 상태 적어 두기.
	//==============================================================================
	pub(crate) fn save_state(&mut self, gl: &crate::GlContext) {
		unsafe {
			let mut viewport = [0i32; 4];
			crate::core::glstatecache::get_parameter_i32_slice(gl, glow::VIEWPORT, &mut viewport);
			self.saved_state = Some(SavedState {
				is_blend_enabled: crate::core::glstatecache::is_enabled(gl, glow::BLEND),
				is_depth_test_enabled: crate::core::glstatecache::is_enabled(gl, glow::DEPTH_TEST),
				is_cull_face_enabled: crate::core::glstatecache::is_enabled(gl, glow::CULL_FACE),
				depth_mask: crate::core::glstatecache::get_parameter_bool(gl, glow::DEPTH_WRITEMASK),
				blend_source_rgb: crate::core::glstatecache::get_parameter_i32(gl, glow::BLEND_SRC_RGB),
				blend_destination_rgb: crate::core::glstatecache::get_parameter_i32(gl, glow::BLEND_DST_RGB),
				blend_source_alpha: crate::core::glstatecache::get_parameter_i32(gl, glow::BLEND_SRC_ALPHA),
				blend_destination_alpha: crate::core::glstatecache::get_parameter_i32(gl, glow::BLEND_DST_ALPHA),
				program: crate::graphics3d::read_program_binding(gl),
				vertex_array: crate::graphics3d::read_vertex_array_binding(gl),
				viewport,
				framebuffer: crate::graphics3d::read_framebuffer_binding(gl),
				active_texture: crate::core::glstatecache::get_parameter_i32(gl, glow::ACTIVE_TEXTURE),
				first_unit_texture: Renderer3D::read_first_unit_texture(gl),
			});
		}
	}

	//==============================================================================
	/// 유닛 0 에 묶인 텍스처 읽기. (지금 고른 유닛은 그대로 둔다, 이미 유닛 0 이면 고르지 않는다)
	//==============================================================================
	pub(crate) fn read_first_unit_texture(gl: &crate::GlContext) -> Option<GlTexture> {
		unsafe {
			let active_texture = crate::core::glstatecache::get_parameter_i32(gl, glow::ACTIVE_TEXTURE);
			if active_texture == glow::TEXTURE0 as i32 {
				return crate::graphics3d::read_texture_binding(gl);
			}
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
			let texture = crate::graphics3d::read_texture_binding(gl);
			crate::core::glstatecache::active_texture(gl, active_texture as u32);
			texture
		}
	}

	//==============================================================================
	/// 적어 둔 상태로 돌리기.
	//==============================================================================
	fn restore_state(&mut self, gl: &crate::GlContext, is_framebuffer_restored: bool) {
		self.forget_all_uniform_values();
		unsafe {
			crate::core::glstatecache::cull_face(gl, glow::BACK);
			crate::core::glstatecache::front_face(gl, glow::CCW);
			crate::core::glstatecache::color_mask(gl, true, true, true, true);
			let saved_state = match self.saved_state.take() {
				Some(saved_state) => {
					saved_state
				}
				None => {
					return;
				}
			};
			if is_framebuffer_restored {
				crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, saved_state.framebuffer);
				crate::core::glstatecache::viewport(gl, saved_state.viewport[0], saved_state.viewport[1], saved_state.viewport[2], saved_state.viewport[3]);
			}
			gl.set_device_vertex_input(saved_state.vertex_array);
			crate::core::glstatecache::use_program(gl, saved_state.program);
			crate::core::glstatecache::depth_mask(gl, saved_state.depth_mask);
			crate::core::glstatecache::blend_func_separate(gl, saved_state.blend_source_rgb as u32, saved_state.blend_destination_rgb as u32, saved_state.blend_source_alpha as u32, saved_state.blend_destination_alpha as u32);
			for (capability, is_enabled) in [(glow::BLEND, saved_state.is_blend_enabled), (glow::DEPTH_TEST, saved_state.is_depth_test_enabled), (glow::CULL_FACE, saved_state.is_cull_face_enabled)] {
				if is_enabled {
					crate::core::glstatecache::enable(gl, capability);
				}
				else {
					crate::core::glstatecache::disable(gl, capability);
				}
			}
			// 유닛 0 의 묶음과 고른 유닛. (상태 캐시가 이미 그렇다고 기억하면 건너뛴다)
			if !crate::core::glstatecache::is_texture_bound(gl, glow::TEXTURE0, glow::TEXTURE_2D, saved_state.first_unit_texture) {
				Renderer3D::apply_active_texture(gl, glow::TEXTURE0);
				crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, saved_state.first_unit_texture);
			}
			Renderer3D::apply_active_texture(gl, saved_state.active_texture as u32);
		}
	}

	//==============================================================================
	/// 프레임의 그리기 상태 걸기. (섞기 끔, 깊이 시험 LEQUAL 과 쓰기, 뒷면 가리기, 앞면 CCW, ToonDrawQueue 가 단계 콜백 뒤에 다시 건다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	//==============================================================================
	pub fn apply_frame_state(&self, gl: &crate::GlContext) {
		// 단계 콜백, 화면 공간 바깥선처럼 렌더러 밖의 코드가 유니폼을 바꿨을 수 있다.
		self.forget_all_uniform_values();
		unsafe {
			crate::core::glstatecache::disable(gl, glow::BLEND);
			crate::core::glstatecache::enable(gl, glow::DEPTH_TEST);
			crate::core::glstatecache::depth_func(gl, glow::LEQUAL);
			crate::core::glstatecache::depth_mask(gl, true);
			crate::core::glstatecache::enable(gl, glow::CULL_FACE);
			crate::core::glstatecache::cull_face(gl, glow::BACK);
			crate::core::glstatecache::front_face(gl, glow::CCW);
			crate::core::glstatecache::color_mask(gl, true, true, true, true);
		}
	}

	//==============================================================================
	/// 그리기 하나의 스텐실, 깊이 비교, 깊이 쓰기 걸기. (원본 applyDrawRenderState, 그리기 바로 앞에 부르고, 그린 뒤 release_draw_render_state 로 푼다)
	/// - 상태 캐시가 이미 그렇다고 기억하는 것은 다시 걸지 않는다. 모두 처음 값인 그리기는 GL 을 부르지 않는다.
	/// - 깊이 먼저 그리기(is_depth_prepass) 동안은 스텐실을 견주기만 하고(쓰기 마스크 0) 깊이 쓰기는 건드리지 않는다. 색을 칠하는 그리기가 스텐실을 한 번만 바꾸게.
	/// - 스텐실이 없는 판이나 2D 스텐실 자르기 안이면 스텐실을 걸지 않고 한 번 알린다.
	///
	/// # 인자
	/// - `stencil_state`: 스텐실 상태. (StencilState::read_active 로 거른 것, None 이면 스텐실을 켜지 않음)
	/// - `depth_compare`: 깊이 비교.
	/// - `depth_write`: 깊이 쓰기. (None 이면 지금 그대로)
	//==============================================================================
	pub(crate) fn apply_draw_render_state(&self, gl: &crate::GlContext, stencil_state: Option<StencilState>, depth_compare: CompareFunction, depth_write: Option<bool>) -> AppliedDrawRenderState {
		self.draw_render_state.apply(gl, stencil_state, depth_compare, depth_write, self.is_depth_prepass)
	}

	//==============================================================================
	/// 그리기 하나의 렌더 상태 풀기. (원본 releaseDrawRenderState, 프레임의 그리기 상태로, 스텐실은 끄고 쓰기 마스크를 모두 켠다, 비우기가 마스크를 따른다)
	//==============================================================================
	pub(crate) fn release_draw_render_state(gl: &crate::GlContext, applied_state: AppliedDrawRenderState) {
		DrawRenderState::release(gl, applied_state);
	}

	//==============================================================================
	/// 알린 스텐실 경고 수. (스텐실이 없는 판, 2D 스텐실 자르기 안, 시험이 본다)
	//==============================================================================
	#[cfg(all(test, target_os = "macos"))]
	pub(crate) fn get_stencil_warning_counts(&self) -> (usize, usize) {
		self.draw_render_state.get_stencil_warning_counts()
	}

	//==============================================================================
	/// 프레임 시작. (보기와 투영과 절두체를 정하고, 앞의 상태를 적어 둔 뒤 깊이 시험과 면 가리기를 켠다, 깊이를 비우는 것은 부르는 쪽이 정한다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `view_projection_matrix`: 보기와 투영 행렬. (투영 x 보기)
	//==============================================================================
	pub fn begin_frame(&mut self, gl: &crate::GlContext, view_projection_matrix: &Matrix4) {
		self.begin_frame_with_render_origin(gl, view_projection_matrix, None);
	}

	//==============================================================================
	/// 렌더 원점을 주어 프레임 시작. (begin_frame 과 같고, 원점을 주면 그 원점을 뺀 값으로 그리는 패스다, 원본 beginFrame 의 둘째 인자)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `view_projection_matrix`: 보기와 투영 행렬. (투영 x 보기, render_origin 을 주면 월드 자리에서 그것을 뺀 점을 받는 행렬)
	/// - `render_origin`: 렌더 원점. (f64, None 이면 월드 원점이고 카메라 상대가 아니다)
	//==============================================================================
	pub fn begin_frame_with_render_origin(&mut self, gl: &crate::GlContext, view_projection_matrix: &Matrix4, render_origin: Option<[f64; 3]>) {
		self.apply_texture_quality(gl);
		self.texture_streaming.update(gl);
		self.apply_render_origin(render_origin);
		self.view_projection_matrix = *view_projection_matrix;
		self.frustum_planes = extract_frustum_planes(view_projection_matrix);
		let frame_camera = read_frame_camera(view_projection_matrix);
		self.camera_position = frame_camera.position;
		self.camera_forward = frame_camera.forward;
		self.is_frame_mirrored = frame_camera.is_mirrored;
		self.view_rotation = read_view_rotation(view_projection_matrix, frame_camera.forward).map(|value| value as f32);
		self.camera_roll = read_camera_roll(&self.view_rotation, frame_camera.is_mirrored);
		self.frame_statistics = FrameStatistics3D::default();
		self.is_shadow_pass = false;
		self.frame_serial += 1;
		self.frame_number += 1;
		self.save_state(gl);
		self.apply_screen_rect(gl);
		if self.texture_streaming.get_texture_count() > 0 {
			let viewport_height = self.saved_state.as_ref().map_or(0, |saved_state| saved_state.viewport[3]);
			self.texture_streaming.set_frame_view(&self.view_projection_matrix.elements, viewport_height as f64);
		}
		self.apply_frame_state(gl);
	}

	//==============================================================================
	/// 부르는 쪽의 상태로 그리는 패스 시작. (원본 beginDirectPass, SkinnedModelRenderer 가 제 그리기마다 연다, 끝은 end_direct_pass)
	/// - 프레임버퍼, 뷰포트, 섞기, 깊이, 면 버리기와 감기는 부르는 쪽이 건 대로 두고 적어 두지도 되돌리지도 않는다. 그리기마다의 스텐실과 깊이 비교와 깊이 쓰기는 걸고 앞의 것으로 돌린다.
	/// - 보기와 투영과 눈의 자리는 받은 값 그대로다. (행렬에서 눈을 되풀지 않는다, 늘 원근으로 본다) 앞의 패스와 값이 같으면 프레임 블록도 그대로 쓴다.
	///
	/// # 인자
	/// - `view_projection_elements`: 보기와 투영 행렬의 수 16. (그림자 깊이면 빛의 보기와 투영, 렌더 원점을 주면 그것을 뺀 점을 받는 것)
	/// - `direct_pass`: 패스의 값.
	//==============================================================================
	pub(crate) fn begin_direct_pass(&mut self, view_projection_elements: &[f32; 16], direct_pass: &DirectPass3D) {
		let camera_position = [direct_pass.camera_position[0], direct_pass.camera_position[1], direct_pass.camera_position[2], 1.0];
		let is_same = self.is_relative_pass == direct_pass.render_origin.is_some() && self.render_origin == direct_pass.render_origin.unwrap_or([0.0; 3]) && self.camera_position == camera_position && self.view_projection_matrix.elements == *view_projection_elements;
		if !is_same {
			let view_projection_matrix = Matrix4 { elements: *view_projection_elements };
			let frame_camera = read_frame_camera(&view_projection_matrix);
			self.view_projection_matrix = view_projection_matrix;
			self.frustum_planes = extract_frustum_planes(&view_projection_matrix);
			self.camera_position = camera_position;
			self.camera_forward = frame_camera.forward;
			self.is_frame_mirrored = frame_camera.is_mirrored;
			self.view_rotation = read_view_rotation(&view_projection_matrix, frame_camera.forward).map(|value| value as f32);
			self.camera_roll = read_camera_roll(&self.view_rotation, frame_camera.is_mirrored);
			self.apply_render_origin(direct_pass.render_origin);
			self.frame_serial += 1;
			self.frame_number += 1;
		}
		self.is_shadow_pass = direct_pass.is_depth_only; // 프레임 블록의 값은 깊이만 그리는지와 상관없다.
		self.is_direct_pass = true;
		self.direct_joint_matrices.set(0);
	}

	//==============================================================================
	/// 부르는 쪽의 상태로 그리는 패스 끝. (원본 endDirectPass, 버텍스 어레이를 풀고 텍스처 유닛 0 을 고른다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	//==============================================================================
	pub(crate) fn end_direct_pass(&mut self, gl: &crate::GlContext) {
		self.is_direct_pass = false;
		self.direct_joint_matrices.set(0);
		self.is_shadow_pass = false;
		gl.set_device_vertex_input(None);
		Renderer3D::apply_active_texture(gl, glow::TEXTURE0);
	}

	//==============================================================================
	/// 프레임 끝. (적어 둔 상태로 돌린다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	//==============================================================================
	pub fn end_frame(&mut self, gl: &crate::GlContext) {
		self.release_screen_rect(gl);
		self.restore_state(gl, false);
	}

	//==============================================================================
	/// 카메라로 프레임 시작. (Camera3D 의 보기와 투영으로 begin_frame)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `camera`: Camera3D. (보기와 투영을 읽는다)
	//==============================================================================
	pub fn begin_frame_with_camera(&mut self, gl: &crate::GlContext, camera: &Camera3D) {
		let (view_projection_matrix, render_origin) = self.read_camera_view_projection(camera);
		self.begin_frame_with_render_origin(gl, &view_projection_matrix, render_origin);
	}

	//==============================================================================
	/// 카메라의 보기와 투영과 렌더 원점 읽기. (카메라 상대면 돌림만 남긴 보기와 눈의 자리, 아니면 보기와 투영과 None, begin_frame_with_camera 의 앞 몫)
	//==============================================================================
	pub(crate) fn read_camera_view_projection(&self, camera: &Camera3D) -> (Matrix4, Option<[f64; 3]>) {
		if self.is_camera_relative_rendering {
			let eye_position = camera.get_eye_position();
			return (camera.get_relative_view_projection_matrix(), Some([eye_position.x, eye_position.y, eye_position.z]));
		}
		(camera.get_view_projection_matrix(), None)
	}

	//==============================================================================
	/// 보기와 투영 행렬로 프레임 시작. (Camera3D 없이, 투영 x 보기로 begin_frame)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `view_matrix`: 보기 행렬.
	/// - `projection_matrix`: 투영 행렬.
	//==============================================================================
	pub fn begin_frame_with_matrices(&mut self, gl: &crate::GlContext, view_matrix: &Matrix4, projection_matrix: &Matrix4) {
		let (view_projection_matrix, render_origin) = self.read_matrices_view_projection(view_matrix, projection_matrix);
		self.begin_frame_with_render_origin(gl, &view_projection_matrix, render_origin);
	}

	//==============================================================================
	/// 보기와 투영 행렬에서 프레임의 보기와 투영과 렌더 원점 읽기. (카메라 상대면 보기 행렬에서 뽑은 눈을 뺀 것과 눈, 아니면 투영 x 보기와 None, begin_frame_with_matrices 의 앞 몫)
	//==============================================================================
	pub(crate) fn read_matrices_view_projection(&self, view_matrix: &Matrix4, projection_matrix: &Matrix4) -> (Matrix4, Option<[f64; 3]>) {
		if self.is_camera_relative_rendering {
			let (relative_view_matrix, render_origin) = read_relative_view(view_matrix);
			let mut relative_view_projection_matrix = *projection_matrix;
			relative_view_projection_matrix.multiply(&relative_view_matrix);
			return (relative_view_projection_matrix, Some(render_origin));
		}
		let mut view_projection_matrix = *projection_matrix;
		view_projection_matrix.multiply(view_matrix);
		(view_projection_matrix, None)
	}

	//==============================================================================
	/// 카메라 상대 렌더링 켜고 끄기. (다음 begin_frame_with_camera, begin_frame_with_matrices, 그림자 패스부터, 기본 끔, 머리말)
	///
	/// # 인자
	/// - `is_enabled`: 켤지.
	///
	/// # 예제
	/// 원점에서 백만 떨어진 곳의 모형을 카메라 상대로 그리기
	/// ```rust,no_run
	/// use vanilla::{create_box_geometry, Camera3D, Matrix4, MeshBuilder, ToonDrawOptions, ToonPartOptions, ToonRenderer, Vector3};
	///
	/// fn draw_far_box(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	let mut builder = MeshBuilder::new();
	/// 	builder.add_part(&create_box_geometry(1.0, 1.0, 1.0), &Matrix4::create_identity(), "#c08060", ToonPartOptions { has_outline: true, ..ToonPartOptions::default() });
	/// 	let mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("mesh failed")?;
	/// 	let mut camera = Camera3D::new();
	/// 	camera.set_perspective(0.8, 0.1, 100.0);
	/// 	camera.look_at(Vector3::create(1000000.0, 2.0, 1000004.0), Vector3::create(1000000.0, 0.0, 1000000.0), Vector3::up());
	/// 	renderer.set_camera_relative_rendering(true);
	/// 	renderer.begin_frame_with_camera(gl, &camera);
	/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_translation(0.25, 0.5, 0.0), ToonDrawOptions { world_offset: Some([1000000.0, 0.0, 1000000.0]), ..ToonDrawOptions::default() });
	/// 	renderer.end_frame(gl);
	/// 	println!("{:?}", renderer.get_render_origin());
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn set_camera_relative_rendering(&mut self, is_enabled: bool) {
		self.is_camera_relative_rendering = is_enabled;
	}

	//==============================================================================
	/// 카메라 상대 렌더링을 켰는지.
	///
	/// # 돌려줌
	/// 켰으면 true.
	//==============================================================================
	pub fn is_camera_relative_rendering(&self) -> bool {
		self.is_camera_relative_rendering
	}

	//==============================================================================
	/// 지금 패스의 렌더 원점 반환. (GPU 에 올리는 월드 자리에서 뺀 자리, 카메라 상대가 아닌 패스면 [0, 0, 0])
	///
	/// # 돌려줌
	/// [x, y, z]. (f64)
	//==============================================================================
	pub fn get_render_origin(&self) -> [f64; 3] {
		self.render_origin
	}

	//==============================================================================
	/// 패스의 렌더 원점 정하기. (None 이면 월드 원점이고 카메라 상대가 아니다)
	//==============================================================================
	fn apply_render_origin(&mut self, render_origin: Option<[f64; 3]>) {
		self.is_relative_pass = render_origin.is_some();
		self.render_origin = render_origin.unwrap_or([0.0; 3]);
	}

	//==============================================================================
	/// 그리기의 모형 행렬 읽기. (카메라 상대 패스면 렌더 원점을 빼고, world_offset 이 있으면 더한다, 원본 readShiftedModelElements)
	/// - 둘 다 없으면 받은 행렬 그대로다. (예전과 같은 길) 빼기와 더하기는 f64 로 먼저 셈해 f32 행렬 칸에 한 번만 줄인다.
	///
	/// # 인자
	/// - `model_matrix`: 모형 행렬.
	/// - `world_offset`: 그리기의 월드 옮김.
	///
	/// # 돌려줌
	/// 그릴 모형 행렬.
	//==============================================================================
	pub(crate) fn read_shifted_model_matrix(&self, model_matrix: &Matrix4, world_offset: Option<[f64; 3]>) -> Matrix4 {
		if !self.is_relative_pass && world_offset.is_none() {
			return *model_matrix;
		}
		let offset = world_offset.unwrap_or([0.0; 3]);
		let render_origin = self.render_origin;
		create_shifted_matrix(model_matrix, [offset[0] - render_origin[0], offset[1] - render_origin[1], offset[2] - render_origin[2]])
	}

	//==============================================================================
	/// 이번 프레임의 카메라 반환. (보기와 투영에서 읽은 것)
	///
	/// # 돌려줌
	/// 이번 프레임의 카메라. (position [x, y, z, w(1 원근, 0 직교)], forward, is_mirrored)
	//==============================================================================
	pub fn get_frame_camera(&self) -> FrameCamera3D {
		FrameCamera3D { position: self.camera_position, forward: self.camera_forward, is_mirrored: self.is_frame_mirrored }
	}

	//==============================================================================
	/// 그릴 화면 사각형 설정. (뷰포트 픽셀, 왼쪽 위 원점, 다음 begin_frame 부터)
	///
	/// # 인자
	/// - `x`: 왼쪽 끝. (뷰포트 픽셀)
	/// - `y`: 위쪽 끝. (뷰포트 픽셀, 위가 0)
	/// - `width`: 너비. (픽셀)
	/// - `height`: 높이. (픽셀)
	//==============================================================================
	pub fn set_screen_rect(&mut self, x: f64, y: f64, width: f64, height: f64) {
		self.screen_rect = Some(Rect::create(x, y, width.max(0.0), height.max(0.0)));
	}

	//==============================================================================
	/// 그릴 화면 사각형 풀기. (뷰포트 전체에 그림)
	//==============================================================================
	pub fn clear_screen_rect(&mut self) {
		self.screen_rect = None;
	}

	//==============================================================================
	/// 그릴 화면 사각형 반환. (없으면 None)
	///
	/// # 돌려줌
	/// 그릴 화면 사각형. (없으면 None)
	//==============================================================================
	pub fn get_screen_rect(&self) -> Option<Rect> {
		self.screen_rect
	}

	//==============================================================================
	/// 화면 사각형 걸기. (begin_frame 이 상태를 적은 뒤, 클립 x, y 에 사각형의 비를 곱하고 자리를 더한 뒤 가위를 켠다)
	//==============================================================================
	fn apply_screen_rect(&mut self, gl: &crate::GlContext) {
		let (screen_rect, viewport) = match (self.screen_rect, self.saved_state.as_ref()) {
			(Some(screen_rect), Some(saved_state)) => {
				(screen_rect, saved_state.viewport)
			}
			_ => {
				return;
			}
		};
		let viewport_width = viewport[2].max(1) as f64;
		let viewport_height = viewport[3].max(1) as f64;
		let scale_x = screen_rect.size.x / viewport_width;
		let scale_y = screen_rect.size.y / viewport_height;
		let offset_x = (screen_rect.position.x * 2.0 + screen_rect.size.x) / viewport_width - 1.0;
		let offset_y = 1.0 - (screen_rect.position.y * 2.0 + screen_rect.size.y) / viewport_height;
		let elements = &mut self.view_projection_matrix.elements;
		for column_index in 0..4 {
			let clip_w = elements[column_index * 4 + 3] as f64;
			elements[column_index * 4] = (elements[column_index * 4] as f64 * scale_x + clip_w * offset_x) as f32;
			elements[column_index * 4 + 1] = (elements[column_index * 4 + 1] as f64 * scale_y + clip_w * offset_y) as f32;
		}
		let scissor_left = screen_rect.position.x.floor() as i32;
		let scissor_bottom = (viewport_height - screen_rect.position.y - screen_rect.size.y).floor() as i32;
		let scissor_right = (screen_rect.position.x + screen_rect.size.x).ceil() as i32;
		let scissor_top = (viewport_height - screen_rect.position.y).ceil() as i32;
		unsafe {
			crate::core::glstatecache::enable(gl, glow::SCISSOR_TEST);
			crate::core::glstatecache::scissor(gl, viewport[0] + scissor_left, viewport[1] + scissor_bottom, scissor_right - scissor_left, scissor_top - scissor_bottom);
		}
		self.is_scissor_applied = true;
	}

	//==============================================================================
	/// 화면 사각형의 가위 풀기. (apply_screen_rect 가 켰을 때만)
	//==============================================================================
	fn release_screen_rect(&mut self, gl: &crate::GlContext) {
		if !self.is_scissor_applied {
			return;
		}
		unsafe {
			crate::core::glstatecache::disable(gl, glow::SCISSOR_TEST);
		}
		self.is_scissor_applied = false;
	}

	//==============================================================================
	/// 그림자 깊이 패스 시작. (ShadowMap 의 프레임버퍼에 빛의 보기와 투영으로, 앞의 프레임버퍼와 뷰포트는 end_shadow_pass 가 돌린다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `shadow_map`: ShadowMap. (깊이를 그릴 곳, update_light_matrix 로 빛 행렬을 정해 둔다)
	//==============================================================================
	pub fn begin_shadow_pass(&mut self, gl: &crate::GlContext, shadow_map: &ShadowMap) {
		self.begin_sun_shadow_pass(gl, shadow_map, false);
	}

	//==============================================================================
	/// 캐릭터 그림자 칸의 깊이 패스 시작. (begin_shadow_pass 와 같은 일을 캐릭터 칸에만, 장면 칸의 깊이는 그대로, 끝은 end_shadow_pass)
	/// - 이 패스에서 draw_mesh 로 그린 것만 캐릭터 칸에 드리운다. 그리기 줄은 DrawQueue3D::draw_shadows 가 casts_character_shadow 를 켠 것으로 이 패스를 부른다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `shadow_map`: ShadowMap. (set_character_shadow_enabled 로 칸을 켜고 update_character_light_matrix 나 fit_character_light_matrix 로 빛 행렬을 정해 둔다)
	///
	/// # 돌려줌
	/// 시작했으면 true. (캐릭터 칸이 없으면 아무것도 하지 않고 false, 그때는 end_shadow_pass 를 부르지 않는다)
	///
	/// # 예제
	/// 줄 없이 캐릭터 칸에 드리우기
	/// ```rust,no_run
	/// use vanilla::{GlContext, Matrix4, ShadowMap, ToonDrawOptions, ToonMesh, ToonRenderer};
	///
	/// fn cast_character(gl: &GlContext, renderer: &mut ToonRenderer, shadow_map: &ShadowMap, character: &ToonMesh) {
	/// 	if renderer.begin_character_shadow_pass(gl, shadow_map) {
	/// 		renderer.draw_mesh(gl, character, &Matrix4::create_identity(), ToonDrawOptions::default());
	/// 		renderer.end_shadow_pass(gl);
	/// 	}
	/// }
	/// ```
	//==============================================================================
	pub fn begin_character_shadow_pass(&mut self, gl: &crate::GlContext, shadow_map: &ShadowMap) -> bool {
		shadow_map.follow_quality_settings(gl);
		if shadow_map.get_character_resolution() <= 0 {
			return false;
		}
		self.begin_sun_shadow_pass(gl, shadow_map, true);
		true
	}

	//==============================================================================
	/// 해 그림자 판의 칸 하나의 깊이 패스 시작. (원본 beginSunShadowPass, begin_shadow_pass 와 begin_character_shadow_pass 가 같이 쓴다)
	//==============================================================================
	fn begin_sun_shadow_pass(&mut self, gl: &crate::GlContext, shadow_map: &ShadowMap, is_character: bool) {
		self.forget_all_uniform_values();
		self.save_state(gl);
		if self.is_camera_relative_rendering {
			let focus_position = if is_character { shadow_map.get_character_focus_position() } else { shadow_map.get_focus_position() };
			self.view_projection_matrix = if is_character { shadow_map.get_relative_character_light_view_projection_matrix(focus_position) } else { shadow_map.get_relative_light_view_projection_matrix(focus_position) };
			self.apply_render_origin(Some(focus_position));
		}
		else {
			self.view_projection_matrix = if is_character { *shadow_map.get_character_light_view_projection_matrix() } else { *shadow_map.get_light_view_projection_matrix() };
			self.apply_render_origin(None);
		}
		self.frustum_planes = extract_frustum_planes(&self.view_projection_matrix);
		self.is_shadow_pass = true;
		self.is_frame_mirrored = false;
		self.frame_serial += 1;
		if is_character {
			shadow_map.begin_character_render(gl);
		}
		else {
			shadow_map.begin_render(gl);
		}
		Renderer3D::apply_shadow_pass_state(gl);
	}

	//==============================================================================
	/// 그림자 아틀라스 깊이 패스 시작. (아틀라스를 묶어 비우고 앞의 상태를 적어 둔다, 칸마다 set_shadow_atlas_tile 뒤에 draw_mesh 가 깊이만 그린다, 끝은 end_shadow_pass)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `shadow_atlas`: ShadowAtlas.
	//==============================================================================
	pub fn begin_shadow_atlas_pass(&mut self, gl: &crate::GlContext, shadow_atlas: &ShadowAtlas) {
		self.forget_all_uniform_values();
		self.save_state(gl);
		self.is_shadow_pass = true;
		self.is_frame_mirrored = false;
		self.frame_serial += 1;
		shadow_atlas.begin_render(gl);
		Renderer3D::apply_shadow_pass_state(gl);
	}

	//==============================================================================
	/// 그림자 깊이 패스의 그리기 상태 걸기. (원본 applyShadowPassState, 섞기 끔, 깊이 비교 LEQUAL, 뒷면 가리기, 깊이 시험과 쓰기는 판을 묶을 때 켠다)
	//==============================================================================
	pub(crate) fn apply_shadow_pass_state(gl: &crate::GlContext) {
		unsafe {
			crate::core::glstatecache::disable(gl, glow::BLEND);
			crate::core::glstatecache::depth_func(gl, glow::LEQUAL);
			crate::core::glstatecache::enable(gl, glow::CULL_FACE);
			crate::core::glstatecache::cull_face(gl, glow::BACK);
		}
	}

	//==============================================================================
	/// 그림자 아틀라스의 칸 고르기. (그 칸의 보기와 투영과 절두체, 뷰포트를 건다, begin_shadow_atlas_pass 와 end_shadow_pass 사이)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `shadow_atlas`: ShadowAtlas.
	/// - `tile_index`: 칸 번호.
	//==============================================================================
	pub fn set_shadow_atlas_tile(&mut self, gl: &crate::GlContext, shadow_atlas: &ShadowAtlas, tile_index: usize) {
		let tile = shadow_atlas.get_tile(tile_index);
		if self.is_camera_relative_rendering {
			self.view_projection_matrix = tile.relative_view_projection_matrix;
			self.apply_render_origin(Some(tile.position));
		}
		else {
			self.view_projection_matrix = tile.view_projection_matrix;
			self.apply_render_origin(None);
		}
		self.frustum_planes = extract_frustum_planes(&self.view_projection_matrix);
		self.frame_serial += 1;
		shadow_atlas.begin_tile(gl, tile_index);
	}

	//==============================================================================
	/// 화면 보기의 깊이 패스 시작. (원본 beginViewDepthPass, 그리기 줄이 앞머리 그림자의 깊이 판을 그릴 때, draw_mesh 가 그림자 판처럼 깊이만 그린다, 끝은 end_shadow_pass)
	/// - 보기와 렌더 원점은 이어질 begin_frame 과 같은 것을 준다. 거울에 비친 보기면 감기를 뒤집는 것도 같다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `depth_target`: 깊이를 그릴 판. (크기를 맞춘 것)
	/// - `view_projection_matrix`: 투영 x 보기.
	/// - `render_origin`: 카메라 상대 렌더링의 렌더 원점. (아니면 None)
	//==============================================================================
	pub(crate) fn begin_view_depth_pass(&mut self, gl: &crate::GlContext, depth_target: &HairShadowTarget, view_projection_matrix: &Matrix4, render_origin: Option<[f64; 3]>) {
		self.forget_all_uniform_values();
		self.save_state(gl);
		self.apply_render_origin(render_origin);
		self.view_projection_matrix = *view_projection_matrix;
		self.frustum_planes = extract_frustum_planes(view_projection_matrix);
		self.is_shadow_pass = true;
		self.is_frame_mirrored = read_frame_camera(view_projection_matrix).is_mirrored;
		self.frame_serial += 1;
		depth_target.begin_render(gl);
		Renderer3D::apply_shadow_pass_state(gl);
	}

	//==============================================================================
	/// 프레임 안에서 그리는 자리를 화면에서 옮기기. (원본 applyClipShift, 다음 그리기부터 release_clip_shift 까지, 깊이는 그대로)
	///
	/// # 인자
	/// - `shift`: [오른쪽, 위쪽] 으로 옮길 몫. (뷰포트 너비와 높이가 2)
	//==============================================================================
	pub(crate) fn apply_clip_shift(&mut self, shift: [f64; 2]) {
		self.unshifted_view_projection_matrix = self.view_projection_matrix;
		let mut elements = self.view_projection_matrix.read_elements();
		for column in elements.chunks_exact_mut(4) {
			let clip_w = column[3];
			column[0] += clip_w * shift[0];
			column[1] += clip_w * shift[1];
		}
		self.view_projection_matrix = Matrix4 { elements: elements.map(|value| value as f32) };
		self.mark_frame_changed();
	}

	//==============================================================================
	/// 옮긴 자리 돌리기. (원본 releaseClipShift)
	//==============================================================================
	pub(crate) fn release_clip_shift(&mut self) {
		self.view_projection_matrix = self.unshifted_view_projection_matrix;
		self.mark_frame_changed();
	}

	//==============================================================================
	/// 그림자 깊이 패스 끝. (프레임버퍼와 뷰포트와 상태를 돌린다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	//==============================================================================
	pub fn end_shadow_pass(&mut self, gl: &crate::GlContext) {
		self.is_shadow_pass = false;
		self.frame_serial += 1;
		self.restore_state(gl, true);
	}

	//==============================================================================
	/// 프레임 블록 올리기. (원본 uploadFrameBlock, 패스마다 한 번 write_values 로 값을 써서 고르고 묶였으면 건너뛴다)
	/// - 원본은 바탕이 덮어쓴 writeFrameBlockValues 를 부르고, 러스트는 셰이딩 모형의 렌더러가 쓰는 함수(바탕의 write_frame_block_values 를 먼저 부르는 것)를 받는다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `write_values`: 프레임 블록의 값을 쓰는 함수.
	//==============================================================================
	pub(crate) fn upload_frame_block_with(&self, gl: &crate::GlContext, write_values: impl FnOnce(&mut [f32; FRAME_BLOCK_FLOAT_COUNT])) {
		// 패스(frame_serial)마다 값을 한 번 써서 같은 값의 칸을 찾거나 고리의 새 칸에 쓴다. (패스마다 다른 칸, GPU 가 읽는 장은 고치지 않는다, 카메라와 빛이 그대로면 올림이 없다, 버퍼를 값마다 짓지 않는다)
		let mut frame_ring = self.frame_ring.borrow_mut();
		if frame_ring.block_serial != self.frame_serial || frame_ring.block_page.is_none() {
			frame_ring.block_serial = self.frame_serial;
			let mut values = [0.0f32; FRAME_BLOCK_FLOAT_COUNT];
			values.copy_from_slice(&frame_ring.values);
			write_values(&mut values);
			frame_ring.values = values;
			self.select_frame_slot(gl, &mut frame_ring);
		}
		let page_index = frame_ring.block_page.unwrap_or(0);
		let buffer = frame_ring.pages[page_index].buffer;
		let offset = frame_ring.block_offset;
		if frame_ring.bound_buffer != Some(buffer) || frame_ring.bound_offset != offset as i64 {
			gl.set_device_uniform_buffer(FRAME_BLOCK_BINDING, buffer, if FRAME_RING_SLOT_COUNT == 1 { None } else { Some((offset, FRAME_BLOCK_FLOAT_COUNT * 4)) });
			frame_ring.bound_buffer = Some(buffer);
			frame_ring.bound_offset = offset as i64;
		}
	}

	//==============================================================================
	/// 프레임 블록 칸 고르기. (값이 같은 칸이 있으면 그것, 없으면 이 프레임의 장 다음 칸에 쓴다, block_page 와 block_offset 에 둔다)
	//==============================================================================
	fn select_frame_slot(&self, gl: &crate::GlContext, frame_ring: &mut FrameRing) {
		let bits: Vec<u32> = frame_ring.values.iter().map(|value| value.to_bits()).collect();
		let hash = read_block_hash(&bits);
		let frame_number = self.frame_number;
		for page_index in 0..frame_ring.pages.len() {
			let page = &mut frame_ring.pages[page_index];
			for slot in 0..page.count {
				if page.hashes[slot] == hash && page.bits[slot * FRAME_BLOCK_FLOAT_COUNT..(slot + 1) * FRAME_BLOCK_FLOAT_COUNT] == bits[..] {
					page.use_frame = frame_number;
					let offset = slot * frame_ring.stride;
					frame_ring.block_page = Some(page_index);
					frame_ring.block_offset = offset;
					return;
				}
			}
		}
		let mut page_index = frame_ring.write_page;
		let is_write_page_usable = match page_index {
			Some(index) => frame_ring.pages[index].write_frame == frame_number && frame_ring.pages[index].count < FRAME_RING_SLOT_COUNT,
			None => false,
		};
		if !is_write_page_usable {
			// 이 프레임에 쓸 장: FRAME_RING_LATENCY 프레임 동안 쓰지 않은 장 가운데 가장 오래된 것을 비워 쓴다. (없으면 새로)
			let mut chosen: Option<usize> = None;
			for (candidate_index, candidate) in frame_ring.pages.iter().enumerate() {
				if frame_number - candidate.use_frame >= FRAME_RING_LATENCY && chosen.is_none_or(|chosen| candidate.use_frame < frame_ring.pages[chosen].use_frame) {
					chosen = Some(candidate_index);
				}
			}
			let index = match chosen {
				Some(index) => {
					index
				}
				None => {
					let Ok(buffer) = gl.create_device_buffer(&BufferDescriptor::new_empty("FrameBlockRing", BufferKind::Uniform, BufferUpdate::Cycled, frame_ring.stride * (FRAME_RING_SLOT_COUNT - 1) + FRAME_BLOCK_FLOAT_COUNT * 4)) else {
						// 버퍼를 지을 수 없으면 앞의 값 그대로 둔다. (그릴 수는 있다)
						return;
					};
					frame_ring.pages.push(FramePage { buffer, bits: vec![0; FRAME_RING_SLOT_COUNT * FRAME_BLOCK_FLOAT_COUNT], hashes: vec![0; FRAME_RING_SLOT_COUNT], count: 0, use_frame: frame_number, write_frame: frame_number });
					frame_ring.pages.len() - 1
				}
			};
			let page = &mut frame_ring.pages[index];
			page.count = 0;
			page.write_frame = frame_number;
			frame_ring.write_page = Some(index);
			page_index = Some(index);
		}
		let index = page_index.unwrap_or(0);
		let stride = frame_ring.stride;
		let page = &mut frame_ring.pages[index];
		let slot = page.count;
		page.bits[slot * FRAME_BLOCK_FLOAT_COUNT..(slot + 1) * FRAME_BLOCK_FLOAT_COUNT].copy_from_slice(&bits);
		page.hashes[slot] = hash;
		page.count = slot + 1;
		page.use_frame = frame_number;
		let buffer = page.buffer;
		gl.write_device_buffer(buffer, slot * stride, float_slice_to_bytes(&frame_ring.values), false);
		frame_ring.block_page = Some(index);
		frame_ring.block_offset = slot * stride;
	}

	//==============================================================================
	/// 텍스처 유닛 고르기. (원본 applyActiveTexture, 상태 캐시가 이미 같은 유닛이라고 기억하면 건너뛴다)
	//==============================================================================
	pub(crate) fn apply_active_texture(gl: &crate::GlContext, texture_unit: u32) {
		if !crate::core::glstatecache::is_active_texture(gl, texture_unit) {
			unsafe {
				crate::core::glstatecache::active_texture(gl, texture_unit);
			}
		}
	}

	//==============================================================================
	/// 이번 프레임의 그린 수와 거른 수.
	///
	/// # 돌려줌
	/// 이번 프레임의 셈. (draw_call_count, drawn_object_count, culled_object_count, culled_point_light_count (몸 그리기마다 물체별 빛 목록이 걸러 건너뛴 점광 수의 합))
	///
	/// # 예제
	/// 반지름이 닿지 않는 점광을 그리기마다 건너뛴 수 보기
	/// ```rust,no_run
	/// use vanilla::{create_sphere_geometry, Matrix4, MeshBuilder, ToonDrawOptions, ToonPartOptions, ToonPointLight, ToonRenderer, Vector3};
	///
	/// fn count_skipped_lights(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	let mut builder = MeshBuilder::new();
	/// 	builder.add_part(&create_sphere_geometry(0.4, 16, 10, std::f64::consts::PI), &Matrix4::create_identity(), "#d0c8c0", ToonPartOptions::default());
	/// 	let mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("empty mesh")?;
	/// 	renderer.set_point_lights(&[
	/// 		ToonPointLight { position: [-2.0, 0.5, 0.0], color: [1.0, 0.6, 0.3], intensity: 3.0, range: 1.0, ..ToonPointLight::default() },
	/// 		ToonPointLight { position: [2.0, 0.5, 0.0], color: [0.3, 0.6, 1.0], intensity: 3.0, range: 1.0, ..ToonPointLight::default() },
	/// 	]);
	/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 2.0, 5.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	/// 	renderer.begin_frame_with_matrices(gl, &view_matrix, &Matrix4::create_perspective(0.8, 1.0, 0.1, 20.0));
	/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_translation(-2.0, 0.0, 0.0), ToonDrawOptions::default());
	/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_translation(2.0, 0.0, 0.0), ToonDrawOptions::default());
	/// 	renderer.end_frame(gl);
	/// 	assert_eq!(renderer.get_frame_statistics().culled_point_light_count, 2, "each sphere should skip the far light");
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn get_frame_statistics(&self) -> FrameStatistics3D {
		self.frame_statistics
	}

	//==============================================================================
	/// 그림자 깊이 패스 중인지. (begin_shadow_pass, begin_shadow_atlas_pass 와 end_shadow_pass 사이)
	///
	/// # 돌려줌
	/// 그림자 깊이 패스면 true.
	//==============================================================================
	pub fn is_shadow_pass(&self) -> bool {
		self.is_shadow_pass
	}

	//==============================================================================
	/// 프레임 값이 바뀌었다고 알리기. (다음 그리기가 프레임 블록을 다시 쓴다, 셰이딩 모형의 렌더러가 프레임 블록에 쓰는 값을 바꿀 때 부른다, 원본 markFrameChanged)
	//==============================================================================
	pub(crate) fn mark_frame_changed(&mut self) {
		self.frame_serial += 1;
	}

	//==============================================================================
	/// 프레임 시각 설정. (원본 setFrameTime, 셰이더의 시간 애니메이션이 읽는 초, 프레임 블록의 frameTime, 기본 0)
	/// - 유니티 셰이더의 _Time, 언리얼 머티리얼의 Time 노드와 같은 뜻이다. ToonDrawQueue 의 그리기와 ToonView3D 는 엔진 시각(TimeManager::get_time)을 스스로 넘긴다.
	/// - 렌더러를 바로 쓰면 그리기 전에 넘긴다. 바뀌면 다음 그리기부터 프레임 블록에 들어간다. 쓰는 기능이 없으면 화면은 그대로다.
	/// - 프레임 블록은 셰이딩 모형이 같이 쓰는 바탕 칸이라 시각도 바탕(Renderer3D)에 둔다. (ToonRenderer 도 Deref 로 이 함수를 그대로 쓴다)
	///
	/// # 인자
	/// - `seconds`: 프레임 시각. (초, 수가 아니면 0)
	///
	/// # 예제
	/// 엔진 없이 렌더러를 쓸 때 프레임마다 시각 넘기기
	/// ```rust,no_run
	/// use vanilla::ToonRenderer;
	///
	/// fn draw_frame(gl: &vanilla::GlContext, renderer: &mut ToonRenderer, seconds: f64) {
	/// 	renderer.set_frame_time(seconds);
	/// 	assert_eq!(renderer.get_frame_time(), seconds);
	/// 	let _ = gl;
	/// }
	/// ```
	//==============================================================================
	pub fn set_frame_time(&mut self, seconds: f64) {
		let frame_time = if seconds.is_finite() { seconds } else { 0.0 };
		if frame_time != self.frame_time {
			self.frame_time = frame_time;
			self.mark_frame_changed();
		}
	}

	//==============================================================================
	/// 프레임 시각 반환. (원본 getFrameTime, set_frame_time 의 값, 기본 0)
	///
	/// # 돌려줌
	/// 프레임 시각. (초)
	//==============================================================================
	pub fn get_frame_time(&self) -> f64 {
		self.frame_time
	}

	//==============================================================================
	/// 기억한 GL 묶음 잊기. (원본 forgetAllUniformValues 의 바탕 몫, 프레임 블록과 재질 블록 묶음을 잊는다)
	//==============================================================================
	pub(crate) fn forget_all_uniform_values(&self) {
		self.frame_ring.borrow_mut().bound_buffer = None;
		self.material_blocks.borrow_mut().bound_serial = 0;
	}

	//==============================================================================
	/// 재질 블록 고르기. (원본 readMaterialBlock, 셰이딩 모형이 write_values 로 재질 값을 쓰고, 값이 같은 블록은 하나다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `write_values`: 재질 블록의 값 MATERIAL_BLOCK_FLOAT_COUNT 개를 쓰는 함수. (툰은 write_material_block_values)
	///
	/// # 돌려줌
	/// 재질 블록 갈래의 자리. (bind_material_block, read_material_block_serial 에 넘긴다)
	//==============================================================================
	pub(crate) fn read_material_block_index(&self, gl: &crate::GlContext, write_values: impl FnOnce(&mut [f32])) -> usize {
		let mut block_cache = self.material_blocks.borrow_mut();
		write_values(&mut block_cache.values);
		read_uniform_block(gl, &mut block_cache)
	}

	//==============================================================================
	/// 재질 블록의 번호. (지을 때마다 새로 주고 0 은 없음, 한도에서 내보낸 자리에 새 값이 와도 다른 번호, 그리기 줄이 정렬과 자동 인스턴싱의 열쇠로 쓴다)
	//==============================================================================
	pub(crate) fn read_material_block_serial(&self, block_index: usize) -> u64 {
		self.material_blocks.borrow().blocks[block_index].serial
	}

	//==============================================================================
	/// 그 자리가 아직 그 번호의 재질 블록인지. (내보냈거나 모두 비웠거나 다른 렌더러의 것이면 거짓)
	//==============================================================================
	pub(crate) fn has_material_block(&self, block_index: usize, serial: u64) -> bool {
		self.material_blocks.borrow().blocks.get(block_index).is_some_and(|block| block.serial == serial)
	}

	//==============================================================================
	/// 재질 블록 묶기. (원본 bindMaterialBlock, 이미 묶였으면 건너뛴다)
	//==============================================================================
	pub(crate) fn bind_material_block(&self, gl: &crate::GlContext, block_index: usize) {
		bind_block(gl, &mut self.material_blocks.borrow_mut(), block_index);
	}

	//==============================================================================
	/// 장면 빛 올리기. (원본 uploadLightEnvironmentUniforms, 해, 반구 바탕빛, 채움 빛, 점광과 스포트라이트를 지금 프로그램의 유니폼으로, 점광 자리는 렌더 원점을 뺀 값)
	/// - removed_point_parts 는 품질 덜기로 셰이더에서 뺀 점광 갈래를, 그 갈래를 지우지 않은 프로그램에서도 기여가 없게 올린다. (LIGHT_UPLOAD_NO_POINT_*)
	///   그 값은 그 갈래를 지운 프로그램이 읽지 않는 값이라 지운 프로그램과 같은 화면이 된다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `program`: 올릴 프로그램. (use_program 한 것)
	/// - `light_environment`: 장면 빛.
	/// - `removed_point_parts`: 기여를 없앨 점광 갈래. (LIGHT_UPLOAD_NO_POINT_* 의 합, 없으면 0)
	//==============================================================================
	pub(crate) fn upload_light_environment_uniforms(&self, gl: &crate::GlContext, program: &ShaderProgram, light_environment: &LightEnvironment, removed_point_parts: u32) {
		upload_light_environment(gl, program, light_environment, self.render_origin, removed_point_parts);
	}

	//==============================================================================
	/// 물체별 빛 목록. (원본 readPointLightCulledMask, 이 그리기의 경계에 반지름이 닿지 않는 점광의 비트, 셰이더가 그 빛을 통째로 건너뛴다)
	/// - 정석: 유니티 URP 포워드가 물체(렌더러)의 경계마다 닿는 추가 빛의 번호 목록(unity_LightData, unity_LightIndices)을 넘기고 셰이더가 그 빛만 도는 것,
	///   언리얼 포워드 셰이딩이 빛을 미리 걸러 닿는 빛만 셈하는 것과 같다. 여기서는 점광 여덟을 비트 하나로 넘긴다.
	/// - 화면은 그대로다. 반지름이 있는 빛(range > 0)만 거르고, 경계 구의 모든 자리가 반지름 밖일 때만 거른다(여유 POINT_LIGHT_CULL_SCALE, POINT_LIGHT_CULL_MARGIN).
	///   그 빛은 셰이더의 반지름 밖 건너뛰기(거리 >= 반지름)에 모든 화소가 걸려 기여가 0 이던 빛이다.
	/// - 경계는 화면 거르기(is_visible, is_sphere_in_frustum)와 같은 것을 쓴다. 경계를 모르면(그림 꼴에 행렬이 없는 인스턴스 버퍼, 정점 조각으로 자리를 옮기는 재질, is_culled 가 false) 거르지 않는다.
	///
	/// # 인자
	/// - `light_environment`: 이 그리기의 장면 빛.
	/// - `draw_bounds`: 경계의 갈래.
	/// - `mesh`: create_mesh 의 결과.
	/// - `model_matrix`: 모형 행렬.
	/// - `instance_count`: 인스턴스 수.
	/// - `instance_buffer`: create_instance_buffer 의 결과.
	/// - `material`: 이 그리기의 재질 바탕. (정점 조각이 있으면 거르지 않는다, 없으면 None)
	/// - `is_culled`: 화면 밖을 거르는 그리기인지. (false 면 거르지 않는다)
	/// - `instance_data`: 인스턴스마다의 행렬을 담은 칸. (DrawBounds::InstanceData 와 DrawBounds::BatchData 에서 읽는다)
	/// - `instance_stride`: instance_data 의 인스턴스 하나의 float 수. (앞 16 개가 행렬)
	/// - `instance_buffer_shift`: 영구 인스턴스 버퍼 그리기의 월드 옮김. (경계 구에 더한다, None 이면 없음)
	///
	/// # 돌려줌
	/// 거른 점광의 비트. (비트 i 가 켜지면 i 번 점광을 건너뛴다, 0 이면 모두 돈다)
	//==============================================================================
	#[allow(clippy::too_many_arguments)]
	pub(crate) fn read_point_light_culled_mask(&mut self, light_environment: &LightEnvironment, draw_bounds: DrawBounds, mesh: &ToonMesh, model_matrix: &Matrix4, instance_count: i32, instance_buffer: Option<&ToonInstanceBuffer>, material: Option<&MaterialBase>, is_culled: bool, instance_data: &[f32], instance_stride: usize, instance_buffer_shift: Option<[f64; 3]>) -> u32 {
		if draw_bounds == DrawBounds::Unknown || !is_culled {
			return 0;
		}
		let render_origin = self.render_origin;
		let cache = &mut self.point_light_cull;
		let cullable_bits = cache.read_cullable_bits(light_environment, render_origin);
		if cullable_bits == 0 {
			return 0;
		}
		if material.is_some_and(|material| !material.get_vertex_chunk().is_empty()) {
			return 0;
		}
		match draw_bounds {
			DrawBounds::InstanceBuffer => {
				let Some(mut sphere) = instance_buffer.and_then(|instance_buffer| read_instance_buffer_sphere(mesh, instance_buffer)) else {
					return 0;
				};
				if let Some(shift) = instance_buffer_shift {
					sphere[0] += shift[0];
					sphere[1] += shift[1];
					sphere[2] += shift[2];
				}
				cache.read_sphere_culled_mask(&sphere, cullable_bits)
			}
			DrawBounds::Model => {
				cache.read_sphere_culled_mask(&read_transformed_sphere(mesh.bounding_center, mesh.bounding_radius, &model_matrix.elements), cullable_bits)
			}
			_ => {
				// 인스턴스마다 경계 구를 따로 견준다. (모든 인스턴스에서 반지름 밖인 빛만 남긴다, 합친 구 하나보다 덜 놓친다)
				let mut culled_mask = cullable_bits;
				for index in 0..instance_count.max(0) as usize {
					if culled_mask == 0 {
						break;
					}
					let offset = index * instance_stride;
					culled_mask = cache.read_sphere_culled_mask(&read_transformed_sphere(mesh.bounding_center, mesh.bounding_radius, &instance_data[offset..offset + 16]), culled_mask);
				}
				culled_mask
			}
		}
	}

	//==============================================================================
	/// 이 그리기의 월드 경계 구 읽기. (원본 writeDrawSphere, 물체마다 닿는 프로브를 고를 때, 물체별 빛 목록과 같은 경계이고 렌더 원점을 되돌려 더한 월드 자리다)
	/// - 인스턴스를 여럿 담은 그리기는 모두를 두르는 구다. 자동 인스턴싱(BatchData)은 같은 프로브를 고르는 것끼리 묶이므로 첫 인스턴스만 본다.
	/// - 꼴의 probe_anchor 를 주면 가운데가 그 자리다. (여러 모형으로 나뉜 캐릭터가 한 자리의 프로브를 같이 받게, 유니티 Anchor Override)
	//==============================================================================
	#[allow(clippy::too_many_arguments)]
	pub(crate) fn read_draw_sphere(&self, draw_bounds: DrawBounds, mesh: &ToonMesh, model_matrix: &Matrix4, instance_count: i32, instance_buffer: Option<&ToonInstanceBuffer>, instance_data: &[f32], instance_stride: usize, instance_buffer_shift: Option<[f64; 3]>, probe_anchor: Option<[f64; 3]>) -> [f64; 4] {
		let instance_bounds = (mesh.bounding_center, mesh.bounding_radius);
		let mut sphere = Renderer3D::read_shifted_draw_sphere(draw_bounds, mesh, instance_bounds, model_matrix, if draw_bounds == DrawBounds::BatchData { 1 } else { instance_count }, instance_buffer, instance_data, instance_stride, instance_buffer_shift);
		for axis in 0..3 {
			sphere[axis] = probe_anchor.map_or(sphere[axis] + self.render_origin[axis], |probe_anchor| probe_anchor[axis]);
		}
		sphere
	}

	//==============================================================================
	/// 이 그리기의 경계 구 읽기. (렌더 원점을 뺀 자리, 인스턴스를 여럿 담은 그리기는 가운데들의 상자를 두르는 구에 가장 큰 반지름을 더한 것)
	/// - instance_bounds 는 인스턴스 하나의 경계 (가운데, 반지름) 이고, instance_count 는 볼 인스턴스 수다.
	//==============================================================================
	#[allow(clippy::too_many_arguments)]
	pub(crate) fn read_shifted_draw_sphere(draw_bounds: DrawBounds, mesh: &ToonMesh, instance_bounds: ([f64; 3], f64), model_matrix: &Matrix4, instance_count: i32, instance_buffer: Option<&ToonInstanceBuffer>, instance_data: &[f32], instance_stride: usize, instance_buffer_shift: Option<[f64; 3]>) -> [f64; 4] {
		let buffer_sphere = if draw_bounds == DrawBounds::InstanceBuffer { instance_buffer.and_then(|instance_buffer| read_instance_buffer_sphere(mesh, instance_buffer)) } else { None };
		let is_instance_data = matches!(draw_bounds, DrawBounds::InstanceData | DrawBounds::BatchData);
		let read_instance_sphere = |index: usize| read_transformed_sphere(instance_bounds.0, instance_bounds.1, &instance_data[index * instance_stride..index * instance_stride + 16]);
		let mut sphere = match buffer_sphere {
			Some(mut sphere) => {
				let shift = instance_buffer_shift.unwrap_or([0.0; 3]);
				for axis in 0..3 {
					sphere[axis] += shift[axis];
				}
				sphere
			}
			None if is_instance_data => {
				read_instance_sphere(0)
			}
			None => {
				let (center, radius) = mesh.probe_bounds.unwrap_or((mesh.bounding_center, mesh.bounding_radius));
				read_transformed_sphere(center, radius, &model_matrix.elements)
			}
		};
		if is_instance_data && instance_count > 1 {
			let mut minimum = [sphere[0], sphere[1], sphere[2]];
			let mut maximum = minimum;
			let mut radius = sphere[3];
			for index in 1..instance_count as usize {
				let instance_sphere = read_instance_sphere(index);
				for axis in 0..3 {
					minimum[axis] = minimum[axis].min(instance_sphere[axis]);
					maximum[axis] = maximum[axis].max(instance_sphere[axis]);
				}
				radius = radius.max(instance_sphere[3]);
			}
			for axis in 0..3 {
				sphere[axis] = (minimum[axis] + maximum[axis]) * 0.5;
			}
			let extent: [f64; 3] = std::array::from_fn(|axis| maximum[axis] - minimum[axis]);
			sphere[3] = radius + (extent[0] * extent[0] + extent[1] * extent[1] + extent[2] * extent[2]).sqrt() * 0.5;
		}
		sphere
	}

	//==============================================================================
	/// 프레임 블록의 값 쓰기. (바탕의 칸: 보기와 투영, 카메라 자리와 방향, 보기 돌림, 카메라 기울임, 프레임 시각, 원본 writeFrameBlockValues)
	///
	/// # 인자
	/// - `values`: 쓸 곳.
	//==============================================================================
	pub(crate) fn write_frame_block_values(&self, values: &mut [f32; FRAME_BLOCK_FLOAT_COUNT]) {
		values[0..16].copy_from_slice(&self.view_projection_matrix.elements);
		let camera_position = self.camera_position;
		let camera_forward = self.camera_forward;
		values[32] = camera_position[0] as f32;
		values[33] = camera_position[1] as f32;
		values[34] = camera_position[2] as f32;
		values[35] = camera_position[3] as f32;
		values[36] = camera_forward[0] as f32;
		values[37] = camera_forward[1] as f32;
		values[38] = camera_forward[2] as f32;
		let view_rotation = self.view_rotation;
		for column in 0..3 {
			values[40 + column * 4] = view_rotation[column * 3];
			values[41 + column * 4] = view_rotation[column * 3 + 1];
			values[42 + column * 4] = view_rotation[column * 3 + 2];
		}
		values[56] = self.camera_roll.cos() as f32;
		values[57] = self.camera_roll.sin() as f32;
		// 프레임 시각. (set_frame_time 의 초, 블록 끝의 std140 채움 자리라 블록 크기는 그대로)
		values[169] = self.frame_time as f32;
	}

	//==============================================================================
	/// 색 공간 반환. (원본 getColorSpace, 생성 때 정한 값, 바뀌지 않는다)
	///
	/// # 돌려줌
	/// ColorSpace::Gamma 나 ColorSpace::Linear.
	///
	/// # 예제
	/// 선형 색 공간 렌더러를 짓고 같은 값으로 후처리와 화면 바깥선 짓기
	/// ```rust,no_run
	/// use vanilla::{ColorSpace, PostProcessStack, PostProcessStackOptions, ToonRenderer, ToonRendererOptions, ScreenOutline, ScreenOutlineOptions};
	///
	/// fn create_linear_set(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let renderer = ToonRenderer::new_with_options(gl, ToonRendererOptions { color_space: ColorSpace::Linear })?;
	/// 	let post_process = PostProcessStack::new_with_options(gl, 320, 180, PostProcessStackOptions { color_space: renderer.get_color_space(), ..PostProcessStackOptions::default() })?;
	/// 	let screen_outline = ScreenOutline::new_with_options(gl, ScreenOutlineOptions { color_space: renderer.get_color_space() })?;
	/// 	assert_eq!(post_process.get_color_space(), ColorSpace::Linear);
	/// 	assert_eq!(screen_outline.get_color_space(), ColorSpace::Linear);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn get_color_space(&self) -> ColorSpace {
		self.color_space
	}

	//==============================================================================
	/// 텍스처 품질 다시 걸기. (품질 설정의 바뀜 차례 번호가 달라졌을 때만, 프레임 입구에서 부른다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	//==============================================================================
	pub(crate) fn apply_texture_quality(&self, gl: &crate::GlContext) {
		self.texture_quality_tracker.apply_if_changed(gl);
	}

	//==============================================================================
	/// 텍스처 스트리밍 반환. (create_texture 의 옵션 is_streamed 로 지은 텍스처의 예산, 우선 순위, 지금 단계, 원본 getTextureStreaming)
	///
	/// # 돌려줌
	/// 이 렌더러의 텍스처 스트리밍.
	///
	/// # 예제
	/// 예산과 프레임마다 올릴 바이트 정하기
	/// ```rust,no_run
	/// use vanilla::ToonRenderer;
	///
	/// fn limit_texture_memory(renderer: &ToonRenderer) {
	/// 	let texture_streaming = renderer.get_texture_streaming();
	/// 	texture_streaming.set_memory_budget(128 * 1024 * 1024);
	/// 	texture_streaming.set_upload_bytes_per_frame(2 * 1024 * 1024);
	/// }
	/// ```
	//==============================================================================
	pub fn get_texture_streaming(&self) -> &TextureStreaming {
		&self.texture_streaming
	}

	//==============================================================================
	/// 텍스처 스트리밍에 지금 그리는 것의 화면 높이 알리기. (셰이딩 모형의 렌더러가 그리기마다 부른다, 원본 TextureStreaming.setDraw)
	/// - 인스턴스는 가장 크게 보이는 것, 영구 인스턴스 버퍼는 묶음에서 카메라에 가장 가까운 자리의 하나, 경계를 모르면 화면 전체로 센다. 그림자 패스는 세지 않는다.
	//==============================================================================
	#[allow(clippy::too_many_arguments)]
	pub(crate) fn set_streamed_draw(&self, draw_bounds: DrawBounds, mesh: &ToonMesh, model_matrix: &Matrix4, instance_count: i32, instance_buffer: Option<&ToonInstanceBuffer>, instance_data: &[f32], instance_stride: usize, instance_shift: Option<[f64; 3]>, uv_transform: [f64; 4]) {
		if self.is_shadow_pass {
			self.texture_streaming.set_draw(1.0, None);
			return;
		}
		let center = mesh.bounding_center;
		let radius = mesh.bounding_radius;
		let read_height = |elements: &[f64; 16], viewport_height: f64| -> f64 {
			let read_model_height = |model_elements: &[f32]| {
				let sphere = read_transformed_sphere(center, radius, model_elements);
				read_sphere_screen_height(elements, viewport_height, sphere, sphere[3])
			};
			match draw_bounds {
				DrawBounds::Model => {
					read_model_height(&model_matrix.elements)
				}
				DrawBounds::InstanceData | DrawBounds::BatchData => {
					instance_data.chunks(instance_stride).take(instance_count.max(0) as usize).fold(0.0f64, |maximum, model_elements| maximum.max(read_model_height(model_elements)))
				}
				DrawBounds::InstanceBuffer => {
					let Some(bounds) = instance_buffer.and_then(|instance_buffer| instance_buffer.bounds.get())
					else {
						return viewport_height;
					};
					let shift = instance_shift.unwrap_or([0.0; 3]);
					let reach = (center[0] * center[0] + center[1] * center[1] + center[2] * center[2]).sqrt() + radius;
					let sphere = [bounds.center[0] + shift[0], bounds.center[1] + shift[1], bounds.center[2] + shift[2], bounds.radius + bounds.scale * reach];
					read_sphere_screen_height(elements, viewport_height, sphere, radius * bounds.scale)
				}
				DrawBounds::Unknown => {
					viewport_height
				}
			}
		};
		self.texture_streaming.set_draw(uv_transform[2].abs().min(uv_transform[3].abs()), Some(&read_height));
	}

	//==============================================================================
	/// 뼈 행렬 올리기. (뼈 행렬 유니폼 블록, 셰이딩 모형의 렌더러가 스킨 모형을 그릴 때 부른다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `joint_matrices`: 뼈 행렬. (뼈마다 수 16, SkinnedModel 이 셈한 것)
	//==============================================================================
	pub(crate) fn upload_joint_matrices(&self, gl: &crate::GlContext, joint_matrices: &[f32]) {
		if let Some(joint_block_buffer) = &self.joint_block_buffer {
			joint_block_buffer.upload(gl, joint_matrices);
		}
	}

	//==============================================================================
	/// 스킨 모형의 뼈 행렬 올리기. (원본 uploadDrawableJointMatrices, 모형마다의 버퍼라 드로어블과 패스가 여럿이어도 자세가 바뀐 프레임에 한 번만 올린다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `joint_matrices`: SkinnedModel 이 쥔 뼈 행렬 배열.
	//==============================================================================
	pub(crate) fn upload_drawable_joint_matrices(&self, gl: &crate::GlContext, joint_matrices: &[f32]) {
		if self.is_direct_pass {
			let joint_matrices_key = joint_matrices.as_ptr() as usize;
			if self.direct_joint_matrices.replace(joint_matrices_key) == joint_matrices_key {
				return;
			}
		}
		if !self.joint_block_buffer_pool.upload(gl, joint_matrices, self.frame_number) {
			self.upload_joint_matrices(gl, joint_matrices);
		}
	}

	//==============================================================================
	/// 인스턴스 꼴 짓기. ((이름, 크기) 목록, toonmaterial.rs 의 ToonInstanceLayout)
	///
	/// # 인자
	/// - `attributes`: (이름, 크기) 의 목록.
	///
	/// # 돌려줌
	/// 지은 인스턴스 꼴. 이름이 셰이더 이름 꼴이 아니거나 겹치거나, 크기가 맞지 않거나, 사용자 어트리뷰트가 너무 많으면 Err(오류 글).
	//==============================================================================
	pub fn create_instance_layout(&self, attributes: &[(&str, usize)]) -> Result<InstanceLayout3D, String> {
		InstanceLayout3D::new(attributes)
	}

	//==============================================================================
	/// 영구 인스턴스 버퍼 짓기. (꼴의 수 개수씩 담은 data, ToonBufferUsage::Static 이면 한 번 올리고 오래 그림)
	///
	/// # 인자
	/// - `gl`: 버퍼를 지을 GL 컨텍스트.
	/// - `instance_layout`: 인스턴스 하나의 꼴.
	/// - `data`: 꼴의 수 개수씩 인스턴스를 이어 담은 수.
	/// - `usage`: ToonBufferUsage 의 값. (Static 이면 한 번 올리고 오래 그림)
	///
	/// # 돌려줌
	/// 인스턴스 버퍼. 버퍼를 짓지 못하면 Err(GL 의 오류 글).
	//==============================================================================
	pub fn create_instance_buffer(&self, gl: &crate::GlContext, instance_layout: &InstanceLayout3D, data: &[f32], usage: ToonBufferUsage) -> Result<ToonInstanceBuffer, String> {
		let update = match usage {
			ToonBufferUsage::Static => {
				BufferUpdate::Rarely
			}
			ToonBufferUsage::Dynamic => {
				BufferUpdate::Sometimes
			}
		};
		let buffer = gl.create_device_buffer(&BufferDescriptor::new_filled("InstanceBuffer", BufferKind::Vertex, update, float_slice_to_bytes(data)))?;
		Ok(ToonInstanceBuffer { layout: instance_layout.clone(), buffer, float_count: Cell::new(data.len()), vertex_array_list: RefCell::new(Vec::new()), id: NEXT_INSTANCE_BUFFER_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed), generation: Cell::new(0), bounds: Cell::new(read_instance_bounds(instance_layout, data)), data: RefCell::new(if instance_layout.has_matrix() { Some(data.to_vec()) } else { None }), uniform_values: Vec::new(), point_light_cells: None, instance_point_light_cells: RefCell::new(None), point_light_lists: RefCell::new(Vec::new()) })
	}

	//==============================================================================
	/// 인스턴스 버퍼 고치기. (전체를 다시 올림)
	///
	/// # 인자
	/// - `gl`: 버퍼를 지은 GL 컨텍스트.
	/// - `instance_buffer`: create_instance_buffer 의 결과.
	/// - `data`: 새 수. (인스턴스 수가 바뀌어도 된다)
	//==============================================================================
	pub fn update_instance_buffer(&self, gl: &crate::GlContext, instance_buffer: &ToonInstanceBuffer, data: &[f32]) {
		gl.write_device_buffer(instance_buffer.buffer, 0, float_slice_to_bytes(data), true);
		instance_buffer.float_count.set(data.len());
		*instance_buffer.data.borrow_mut() = if instance_buffer.layout.has_matrix() { Some(data.to_vec()) } else { None };
		instance_buffer.bounds.set(read_instance_bounds(&instance_buffer.layout, data));
		instance_buffer.generation.set(instance_buffer.generation.get() + 1);
		#[cfg(test)]
		crate::graphics3d::toon::toonrenderer::count_instance_upload();
	}

	//==============================================================================
	/// 인스턴스 버퍼의 일부 고치기. (first_instance 번째부터 data 의 인스턴스 수만큼만 올림, bufferSubData)
	///
	/// # 인자
	/// - `gl`: 버퍼를 지은 GL 컨텍스트.
	/// - `instance_buffer`: create_instance_buffer 의 결과.
	/// - `first_instance`: 고칠 첫 인스턴스 번호. (0 부터)
	/// - `data`: 꼴의 수 개수씩 고칠 인스턴스를 이어 담은 수. (버퍼에 든 인스턴스 수를 넘으면 Err, 늘리려면 update_instance_buffer)
	///
	/// # 돌려줌
	/// 고쳤으면 Ok. 자리가 맞지 않으면 Err(까닭 글).
	///
	/// # 예제
	/// 바위 하나만 옮기고 다시 올리지 않고 그리기
	/// ```rust,no_run
	/// use vanilla::{create_octahedron_geometry, Matrix4, MeshBuilder, ToonBufferUsage, ToonDrawOptions, ToonPartOptions, ToonRenderer, Vector3};
	///
	/// fn move_one_rock(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	let mut builder = MeshBuilder::new();
	/// 	builder.add_part(&create_octahedron_geometry(0.3), &Matrix4::create_identity(), "#909098", ToonPartOptions { has_outline: true, ..ToonPartOptions::default() });
	/// 	let rock_mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("mesh failed")?;
	/// 	let instance_layout = renderer.create_instance_layout(&[("instanceMatrix", 16), ("instanceTint", 4)])?;
	/// 	let mut data: Vec<f32> = Vec::new();
	/// 	for index in 0..3 {
	/// 		data.extend_from_slice(Matrix4::create_translation(index as f64 - 1.0, 0.0, 0.0).get_elements());
	/// 		data.extend_from_slice(&[1.0, 1.0, 1.0, 1.0]);
	/// 	}
	/// 	let instance_buffer = renderer.create_instance_buffer(gl, &instance_layout, &data, ToonBufferUsage::Dynamic)?;
	/// 	let mut moved: Vec<f32> = Vec::new();
	/// 	moved.extend_from_slice(Matrix4::create_translation(0.0, 0.5, 0.0).get_elements());
	/// 	moved.extend_from_slice(&[1.0, 0.6, 0.6, 1.0]);
	/// 	renderer.update_instance_buffer_range(gl, &instance_buffer, 1, &moved)?;
	/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 2.0, 4.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	/// 	renderer.begin_frame_with_matrices(gl, &view_matrix, &Matrix4::create_perspective(0.8, 1.0, 0.1, 30.0));
	/// 	renderer.draw_mesh_instance_buffer(gl, &rock_mesh, &instance_buffer, 3, ToonDrawOptions::default());
	/// 	renderer.end_frame(gl);
	/// 	assert_eq!(instance_buffer.get_generation(), 1);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn update_instance_buffer_range(&self, gl: &crate::GlContext, instance_buffer: &ToonInstanceBuffer, first_instance: usize, data: &[f32]) -> Result<(), String> {
		let layout_float_count = instance_buffer.layout.get_float_count();
		let float_offset = first_instance * layout_float_count;
		if data.len() % layout_float_count != 0 || float_offset + data.len() > instance_buffer.float_count.get() {
			return Err(format!("인스턴스 버퍼의 고칠 자리가 맞지 않는다: {} 번부터 수 {} 개 (버퍼의 수 {} 개)", first_instance, data.len(), instance_buffer.float_count.get()));
		}
		if data.is_empty() {
			return Ok(());
		}
		gl.write_device_buffer(instance_buffer.buffer, float_offset * 4, float_slice_to_bytes(data), false);
		let mut copy = instance_buffer.data.borrow_mut();
		if let Some(copy) = copy.as_mut() {
			copy[float_offset..float_offset + data.len()].copy_from_slice(data);
			instance_buffer.bounds.set(read_instance_bounds(&instance_buffer.layout, copy));
		}
		instance_buffer.generation.set(instance_buffer.generation.get() + 1);
		#[cfg(test)]
		crate::graphics3d::toon::toonrenderer::count_instance_upload();
		Ok(())
	}

	//==============================================================================
	/// 인스턴스 버퍼가 점광과 스포트라이트를 구역마다 고르게 하기. (넓게 퍼진 버퍼 하나를 등불이 많은 장면에서 그릴 때)
	/// - 처음에는 버퍼 전체를 물체 하나로 보고 빛을 고른다. (set_point_light_limit 의 수까지, 기본 8) 넓은 버퍼에서는 나머지 등불이 비추지 못한다.
	///   구역의 크기를 정하면 자리가 같은 구역에 드는 인스턴스끼리 그 수만큼 따로 고른다. 그리기 횟수는 그대로다.
	/// - 장면의 점광이 8 개보다 많을 때만 돈다. 버퍼를 고치거나 빛이 옮겨지면 다시 고르고, 그대로면 아무것도 하지 않는다.
	/// - 구역이 작을수록 빛을 더 정확히 고르고 고르는 데 시간이 더 든다. 등불이 닿는 거리(range) 안팎이 알맞다.
	///
	/// # 인자
	/// - `instance_buffer`: create_instance_buffer 의 결과. (꼴에 instanceMatrix 가 있고, 사용자 어트리뷰트와 instanceLineId 를 더해 둘까지)
	/// - `cell_size`: 구역 한 변의 길이. (월드 단위, 0 이면 다시 버퍼 전체로 고른다)
	///
	/// # 돌려줌
	/// 정했으면 Ok. 크기나 꼴이 맞지 않으면 Err(까닭 글).
	///
	/// # 예제
	/// 등불 스무 개가 늘어선 길의 돌을 한 번에 그리기
	/// ```rust,no_run
	/// use vanilla::{create_box_geometry, Matrix4, MeshBuilder, ToonBufferUsage, ToonDrawOptions, ToonPartOptions, ToonPointLight, ToonRenderer, Vector3};
	///
	/// fn draw_stone_road(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	let mut builder = MeshBuilder::new();
	/// 	builder.add_part(&create_box_geometry(0.9, 0.2, 0.9), &Matrix4::create_identity(), "#909098", ToonPartOptions::default());
	/// 	let stone_mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("mesh failed")?;
	/// 	let instance_layout = renderer.create_instance_layout(&[("instanceMatrix", 16)])?;
	/// 	let data: Vec<f32> = (0..100).flat_map(|index| *Matrix4::create_translation(f64::from(index) - 50.0, 0.0, 0.0).get_elements()).collect();
	/// 	let instance_buffer = renderer.create_instance_buffer(gl, &instance_layout, &data, ToonBufferUsage::Static)?;
	/// 	renderer.set_instance_buffer_point_light_cell_size(&instance_buffer, 4.0)?;
	/// 	let lamp_list: Vec<ToonPointLight> = (0..20).map(|index| ToonPointLight { position: [f64::from(index) * 5.0 - 47.5, 2.0, 0.0], color: [1.0, 0.8, 0.5], intensity: 2.0, range: 4.0, ..ToonPointLight::default() }).collect();
	/// 	renderer.set_point_lights(&lamp_list);
	/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 40.0, 40.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	/// 	renderer.begin_frame_with_matrices(gl, &view_matrix, &Matrix4::create_perspective(1.2, 2.0, 0.1, 200.0));
	/// 	renderer.draw_mesh_instance_buffer(gl, &stone_mesh, &instance_buffer, 100, ToonDrawOptions::default());
	/// 	renderer.end_frame(gl);
	/// 	assert_eq!(renderer.get_frame_statistics().drawn_object_count, 100);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn set_instance_buffer_point_light_cell_size(&self, instance_buffer: &ToonInstanceBuffer, cell_size: f64) -> Result<(), String> {
		if !cell_size.is_finite() || cell_size < 0.0 {
			return Err(format!("점광을 고를 구역의 크기는 0 이상의 수다: {}", cell_size));
		}
		if cell_size > 0.0 && !instance_buffer.layout.has_matrix() {
			return Err(String::from("점광을 구역마다 고르려면 인스턴스 꼴에 instanceMatrix 가 있어야 한다."));
		}
		if cell_size > 0.0 && instance_buffer.layout.get_point_light_location().is_none() {
			return Err(String::from("점광을 구역마다 고르려면 사용자 인스턴스 어트리뷰트와 instanceLineId 를 더해 둘까지다."));
		}
		let mut cells = instance_buffer.instance_point_light_cells.borrow_mut();
		if cells.as_ref().is_some_and(|cells| cells.get_cell_size() == cell_size) {
			return Ok(());
		}
		*cells = (cell_size > 0.0).then(|| InstancePointLightCells::new(cell_size));
		Ok(())
	}

	//==============================================================================
	/// 인스턴스 버퍼 지우기. (그 버퍼로 지은 버텍스 어레이도, 모형보다 먼저 지운다)
	///
	/// # 인자
	/// - `gl`: 버퍼를 지은 GL 컨텍스트.
	/// - `instance_buffer`: create_instance_buffer 의 결과.
	//==============================================================================
	pub fn delete_instance_buffer(&self, gl: &crate::GlContext, instance_buffer: ToonInstanceBuffer) {
		Renderer3D::delete_instance_buffer_objects(gl, instance_buffer);
	}

	//==============================================================================
	/// 인스턴스 버퍼의 GL 객체 지우기. (렌더러 없이, 그 버퍼로 지은 버텍스 어레이도)
	//==============================================================================
	pub(crate) fn delete_instance_buffer_objects(gl: &crate::GlContext, instance_buffer: ToonInstanceBuffer) {
		for (_, body_vertex_array, outline_vertex_array) in instance_buffer.vertex_array_list.borrow().iter() {
			gl.delete_device_vertex_input(*body_vertex_array);
			if let Some(outline_vertex_array) = outline_vertex_array {
				gl.delete_device_vertex_input(*outline_vertex_array);
			}
		}
		for list in instance_buffer.point_light_lists.into_inner() {
			list.destroy(gl);
		}
		gl.delete_device_buffer(instance_buffer.buffer);
	}

	//==============================================================================
	/// 텍스처 짓기. (RGBA 바이트 너비 x 높이 x 4, 그림 풀기는 decode_glb_image 나 image 크레이트)
	/// - 선형 색 공간(ColorSpace::Linear)이면 색 텍스처(바탕색, 빛남, 데칼, 매트캡, 천사 고리, 램프)를 sRGB 형식(SRGB8_ALPHA8)으로 올린다.
	///   GPU 가 읽을 때 선형으로 풀어 거르기와 밉맵이 선형 공간에서 일어나고, 셰이더는 받은 값을 선형 색으로 그대로 쓴다. (유니티, 언리얼의 sRGB 텍스처와 같음)
	///   노멀, 마스크, 번호 같은 자료 텍스처는 is_color_data: false 로 RGBA8 에 그대로 올린다. (머티리얼 조각이 읽는 자료)
	/// - 감마 색 공간(기본)은 is_color_data 와 상관없이 RGBA 로 올리고 셰이더가 색 텍스처를 pow 2.2 로 선형으로 바꾼다. (지금까지와 같음)
	/// - 밉맵 텍스처는 품질 항목 TextureAnisotropy(강제일 때, 가까운 화소 거르기는 빼고)와 TextureMipmapLimit(TEXTURE_BASE_LEVEL)를 따른다. 올릴 때 걸고, 바뀌면 다음 begin_frame 에서 다시 건다.
	/// - 스트리밍: 옵션 is_streamed(기본 false)를 켜면 작은 밉 단계만 올려 바로 돌려주고, 크게 보이는 만큼 큰 단계를 프레임마다 나눠 올린다. (밉맵 텍스처만, 긴 쪽 64 이하면 보통 텍스처, TextureStreaming)
	///
	/// # 인자
	/// - `gl`: 텍스처를 지을 GL 컨텍스트.
	/// - `width`: 너비. (픽셀)
	/// - `height`: 높이. (픽셀)
	/// - `pixels`: RGBA 바이트. (너비 x 높이 x 4 개 이상)
	/// - `options`: 밉맵, 되풀이, 고르게 읽기, 색인지. (ToonTextureOptions)
	///
	/// # 돌려줌
	/// 지은 RGBA 텍스처. 너비나 높이가 0 이거나 바이트가 모자라거나 텍스처를 짓지 못하면 Err(오류 글).
	//==============================================================================
	pub fn create_texture(&self, gl: &crate::GlContext, width: u32, height: u32, pixels: &[u8], options: ToonTextureOptions) -> Result<GlTexture, String> {
		if options.is_streamed && options.is_mipmapped {
			if let Some(texture) = self.texture_streaming.create_texture(gl, width, height, pixels, options, self.color_space)? {
				return Ok(texture);
			}
		}
		let texture = upload_texture(gl, width, height, pixels, options, self.color_space)?;
		apply_uploaded_texture_quality(gl, &self.texture_quality_tracker, texture, width, height, options);
		Ok(texture)
	}

	//==============================================================================
	/// 압축 텍스처 짓기. (KTX2 를 읽은 CompressedTexture 를 GPU 압축 꼴 그대로 올린다, GPU 메모리가 RGBA8 의 4 분의 1 에서 16 분의 1 이다, 원본 createCompressedTexture)
	/// - 색 공간, 되풀이, 이방성, 품질 항목은 create_texture 와 같다. 선형 색 공간의 색 텍스처는 sRGB 압축 형식으로 올린다. (BC4 와 BC5 는 sRGB 형식이 없어 is_color_data: false 로 준다)
	/// - 밉맵은 파일에 든 단계만 쓴다. (GPU 가 압축 꼴의 밉맵을 짓지 못한다) 한 단계뿐이면 is_mipmapped 여도 밉맵 없이 읽는다.
	/// - 올리는 줄 차례는 파일 그대로다. (첫 줄이 V 0, create_texture 와 같다)
	/// - 노멀 맵은 BC5(빨강과 초록)도 된다. 셰이더가 xy 에서 z 를 되살린다. (normal_texture, matcap_normal_texture 자리)
	///
	/// # 인자
	/// - `gl`: 텍스처를 지을 GL 컨텍스트.
	/// - `compressed_texture`: 읽은 압축 텍스처. (CompressedTexture::create_from_bytes, 곧은 알파)
	/// - `options`: 밉맵, 되풀이, 고르게 읽기, 색인지. (ToonTextureOptions)
	///
	/// # 돌려줌
	/// 지은 텍스처. 기기가 받지 않는 꼴이나 미리 곱한 알파면 까닭을 담은 Err. (delete_texture 로 지운다)
	///
	/// # 예제
	/// 기기가 받는 꼴의 파일로 바탕색 텍스처 짓기
	/// ```rust,no_run
	/// use vanilla::{CompressedTexture, CompressedTextureFormat, GlContext, GlTexture, ToonRenderer, ToonTextureOptions};
	///
	/// fn create_rock_texture(gl: &GlContext, renderer: &ToonRenderer) -> Result<GlTexture, String> {
	/// 	let format_list = [CompressedTextureFormat::Bc7, CompressedTextureFormat::Astc6x6, CompressedTextureFormat::Bc1Rgb];
	/// 	let format = CompressedTexture::select_format(gl, &format_list).ok_or("no format")?;
	/// 	let bytes = std::fs::read(format!("assets/rock.{}.ktx2", format.get_name())).map_err(|error| error.to_string())?;
	/// 	let compressed_texture = CompressedTexture::create_from_bytes(&bytes)?;
	/// 	renderer.create_compressed_texture(gl, &compressed_texture, ToonTextureOptions { anisotropy: 4, ..ToonTextureOptions::default() })
	/// }
	/// ```
	//==============================================================================
	pub fn create_compressed_texture(&self, gl: &crate::GlContext, compressed_texture: &CompressedTexture, options: ToonTextureOptions) -> Result<GlTexture, String> {
		if options.is_streamed && options.is_mipmapped {
			if let Some(texture) = self.texture_streaming.create_compressed_texture(gl, compressed_texture, options, self.color_space)? {
				return Ok(texture);
			}
		}
		let texture = upload_compressed_texture(gl, compressed_texture, options, self.color_space)?;
		apply_compressed_texture_quality(gl, &self.texture_quality_tracker, texture, compressed_texture, options);
		Ok(texture)
	}

	//==============================================================================
	/// 텍스처를 비동기로 짓기. (그림 파일의 바이트를 주 스레드 밖에서 풀고, 큰 그림은 여러 프레임에 나눠 올린다, 원본 createTextureAsync)
	/// - 데스크탑은 그림 풀기 일꾼 스레드가 곧은 알파 RGBA 로 푼다. 웹은 createImageBitmap(premultiplyAlpha none, colorSpaceConversion none) 으로 브라우저가 푼다.
	///   박힌 색 프로필(ICC, gAMA 같은)은 바꾸지 않고 EXIF 방향은 따른다. (원본과 같은 3D 텍스처 관례)
	///   데스크탑은 PNG, JPEG, WebP, GIF 의 첫 장, BMP, ICO 를 푼다. (AVIF 와 SVG 는 실패, 웹은 브라우저가 푸는 꼴 모두)
	/// - 너비 x 높이 x 4 바이트가 한 프레임 몫(with_upload_bytes_per_frame, 기본 4 MiB)을 넘으면 줄 띠로 나눠 프레임마다 하나씩 올린다.
	///   밉맵은 다 올린 뒤 한 번 짓는다. 나누지 않으면 create_texture 와 같은 길로 올린다. 나눠 올린 것도 화소가 같다.
	/// - KTX2 바이트(GPU 압축 텍스처)면 create_compressed_texture 로 올린다. (풀지 않고 옮기기만 해 나누지 않는다)
	/// - 옵션 is_streamed 면 나눠 올리지 않고 create_texture 처럼 짓는다. (작은 단계만 올려 바로 끝나고, 큰 단계는 그린 뒤에 나눠 올라간다)
	/// - 애셋 경로나 주소는 create_texture_async_from_path 가 받는다. (원본은 createTextureAsync 한 함수가 둘 다 받는다)
	/// - gl 이 엔진 Graphic 이 지은 컨텍스트가 아니면 프레임을 건너 닿을 수 없어 이 자리에서 풀고 올린다. (웹은 실패)
	///
	/// # 인자
	/// - `gl`: 텍스처를 지을 GL 컨텍스트. (엔진 Graphic 의 것)
	/// - `bytes`: 그림 파일의 바이트.
	/// - `options`: 밉맵, 되풀이, 고르게 읽기, 색인지. (ToonTextureOptions)
	///
	/// # 돌려줌
	/// 다 올린 RGBA 텍스처나 실패 까닭으로 끝나는 퓨처. (엔진 작업 안에서 await 한다)
	///
	/// # 예제
	/// 엔진 작업 안에서 바탕색 텍스처를 뒤에서 풀어 짓기
	/// ```rust,no_run
	/// use vanilla::core::graphic::GlTexture;
	/// use vanilla::{EngineContext, ToonRenderer, ToonTextureOptions};
	///
	/// async fn load_base_color(engine_context: &mut EngineContext, renderer: &ToonRenderer) -> Result<GlTexture, String> {
	/// 	let bytes = engine_context.with(|engine| engine.request_asset_bytes("examples/assets/atlas/icons.png")).await?;
	/// 	let texture_future = engine_context.with_graphic(|_, graphic| renderer.create_texture_async(graphic.get_gl(), bytes.to_vec(), ToonTextureOptions { is_repeated: false, ..ToonTextureOptions::default() }));
	/// 	texture_future.ok_or_else(|| String::from("no graphic"))?.await
	/// }
	/// ```
	//==============================================================================
	pub fn create_texture_async(&self, gl: &crate::GlContext, bytes: Vec<u8>, options: ToonTextureOptions) -> ToonTextureFuture {
		let mut texture_future = self.create_texture_future(gl, options);
		if CompressedTexture::is_compressed_texture_bytes(&bytes) {
			match CompressedTexture::create_from_bytes(&bytes) {
				Ok(compressed_texture) if texture_future.gl_owner.is_none() => {
					texture_future.result = Some(self.create_compressed_texture(gl, &compressed_texture, options));
				}
				Ok(compressed_texture) => {
					texture_future.upload = Some(create_compressed_upload(compressed_texture));
				}
				Err(error_message) => {
					texture_future.result = Some(Err(error_message));
				}
			}
			return texture_future;
		}
		#[cfg(not(target_arch = "wasm32"))]
		{
			if texture_future.gl_owner.is_none() {
				texture_future.result = Some(crate::core::image::Image::decode_texture_straight_pixels(&bytes).and_then(|(width, height, pixels)| {
					self.create_texture(gl, width, height, &pixels, options)
				}));
				return texture_future;
			}
			texture_future.decode = Some(ToonTextureDecode::Worker(crate::core::imagedecodepool::ImageDecodeJob::start_with(bytes, crate::core::image::Image::decode_texture_straight_pixels)));
		}
		#[cfg(target_arch = "wasm32")]
		{
			if texture_future.gl_owner.is_none() {
				texture_future.result = Some(Err(String::from("ToonRenderer: 엔진 Graphic 의 GL 컨텍스트가 아니라 비동기로 지을 수 없다")));
				return texture_future;
			}
			match start_browser_decode(&bytes) {
				Ok(decode) => {
					texture_future.decode = Some(decode);
				}
				Err(error_message) => {
					texture_future.result = Some(Err(error_message));
				}
			}
		}
		texture_future
	}

	//==============================================================================
	/// 애셋 경로나 주소로 텍스처를 비동기로 짓기. (원본 createTextureAsync 에 주소를 준 것, 읽은 바이트는 create_texture_async 와 같은 길로 푼다)
	/// - 데스크탑은 엔진의 애셋 경로 풀기(Engine::resolve_asset_path, 애셋 폴더 후보)로 파일을 찾아 그 자리에서 읽는다. (Engine::request_asset_bytes 와 같다, data: 주소도 된다)
	///   풀기는 그림 풀기 일꾼 스레드가 한다. PNG, JPEG, WebP, GIF 의 첫 장, BMP, ICO 를 풀고 AVIF 와 SVG 는 실패다.
	/// - 웹은 엔진의 공용 받기로 asset_base_url + 경로를 받은 뒤 createImageBitmap 으로 푼다. (받는 동안과 푸는 동안 프레임은 계속 돈다)
	/// - 파일이나 주소를 받지 못하면 그 까닭으로 끝난다. 나눠 올리기(with_upload_bytes_per_frame)와 GL 컨텍스트 규칙은 create_texture_async 와 같다.
	///
	/// # 인자
	/// - `engine`: 애셋 경로를 풀고 받을 엔진.
	/// - `gl`: 텍스처를 지을 GL 컨텍스트. (엔진 Graphic 의 것)
	/// - `asset_path`: 애셋 폴더 기준 상대 경로나 "data:" 주소. (웹은 asset_base_url 기준)
	/// - `options`: 밉맵, 되풀이, 고르게 읽기, 색인지. (ToonTextureOptions)
	///
	/// # 돌려줌
	/// 다 올린 RGBA 텍스처나 실패 까닭으로 끝나는 퓨처. (엔진 작업 안에서 await 한다)
	///
	/// # 예제
	/// 엔진 작업 안에서 애셋 경로로 바탕색 텍스처 짓기
	/// ```rust,no_run
	/// use vanilla::core::graphic::GlTexture;
	/// use vanilla::{EngineContext, ToonRenderer, ToonTextureOptions};
	///
	/// async fn load_base_color(engine_context: &mut EngineContext, renderer: &ToonRenderer) -> Result<GlTexture, String> {
	/// 	let texture_future = engine_context.with_graphic(|engine, graphic| renderer.create_texture_async_from_path(engine, graphic.get_gl(), "examples/assets/atlas/icons.png", ToonTextureOptions::default()));
	/// 	texture_future.ok_or_else(|| String::from("no graphic"))?.await
	/// }
	/// ```
	//==============================================================================
	pub fn create_texture_async_from_path(&self, engine: &crate::core::engine::Engine, gl: &crate::GlContext, asset_path: &str, options: ToonTextureOptions) -> ToonTextureFuture {
		#[cfg(not(target_arch = "wasm32"))]
		{
			let load_handle = engine.request_asset_bytes(asset_path);
			match load_handle.get_bytes() {
				Some(bytes) => {
					self.create_texture_async(gl, bytes.as_ref().clone(), options)
				}
				None => {
					let mut texture_future = self.create_texture_future(gl, options);
					texture_future.result = Some(Err(load_handle.get_error_message().unwrap_or_else(|| format!("ToonRenderer: 텍스처 그림을 읽지 못했다 ({})", asset_path))));
					texture_future
				}
			}
		}
		#[cfg(target_arch = "wasm32")]
		{
			let mut texture_future = self.create_texture_future(gl, options);
			if texture_future.gl_owner.is_none() {
				texture_future.result = Some(Err(String::from("ToonRenderer: 엔진 Graphic 의 GL 컨텍스트가 아니라 비동기로 지을 수 없다")));
				return texture_future;
			}
			let asset_url = engine.create_asset_url(asset_path);
			texture_future.decode = Some(ToonTextureDecode::Fetch(Box::pin(async move {
				crate::platform::web::fetch_bytes(&asset_url, false).await
			})));
			texture_future
		}
	}

	//==============================================================================
	/// 아직 아무것도 맡기지 않은 텍스처 퓨처 짓기. (create_texture_async 와 create_texture_async_from_path 가 같이 쓴다)
	//==============================================================================
	pub(crate) fn create_texture_future(&self, gl: &crate::GlContext, options: ToonTextureOptions) -> ToonTextureFuture {
		ToonTextureFuture {
			gl_owner: crate::core::decodedimagestore::find_owner_context(gl),
			options,
			color_space: self.color_space,
			upload_bytes_per_frame: TOON_TEXTURE_UPLOAD_BYTES_PER_FRAME,
			decode: None,
			upload: None,
			result: None,
			texture_quality_tracker: self.texture_quality_tracker.clone(),
			texture_streaming: self.texture_streaming.clone(),
		}
	}

	//==============================================================================
	/// 텍스처 지우기.
	///
	/// # 인자
	/// - `gl`: 텍스처를 지은 GL 컨텍스트.
	/// - `texture`: 지울 텍스처.
	//==============================================================================
	pub fn delete_texture(&self, gl: &crate::GlContext, texture: GlTexture) {
		if self.texture_streaming.delete_texture(gl, texture) {
			return;
		}
		self.texture_quality_tracker.remove(texture);
		gl.delete_device_texture(texture);
	}

	//==============================================================================
	/// 꼭짓점 버퍼 만들기. (한 번 올려 오래 그린다)
	//==============================================================================
	pub(crate) fn create_array_buffer(gl: &crate::GlContext, data: &[f32]) -> Option<GlBuffer> {
		gl.create_device_buffer(&BufferDescriptor::new_filled("MeshVertices", BufferKind::Vertex, BufferUpdate::Rarely, float_slice_to_bytes(data))).ok()
	}

	//==============================================================================
	/// 번호 버퍼 만들기.
	//==============================================================================
	pub(crate) fn create_index_buffer(gl: &crate::GlContext, data: &[u32]) -> Option<GlBuffer> {
		gl.create_device_buffer(&BufferDescriptor::new_filled("MeshIndices", BufferKind::Index, BufferUpdate::Rarely, index_slice_to_bytes(data))).ok()
	}

	//==============================================================================
	/// 모형 올리기. (몸이 비면 None)
	/// - GL 버퍼나 버텍스 어레이를 짓다 실패하면 그때까지 지은 것을 지우고 None 을 돌려준다.
	///
	/// # 인자
	/// - `gl`: 모형을 올릴 GL 컨텍스트.
	/// - `arrays`: MeshBuilder::read_arrays 나 read_glb_arrays 의 결과.
	///
	/// # 돌려줌
	/// GPU 에 올린 모형. (몸의 꼭짓점 번호가 비거나 GL 버퍼를 짓지 못하면 None)
	//==============================================================================
	pub fn create_mesh(&self, gl: &crate::GlContext, arrays: &ToonMeshArrays) -> Option<ToonMesh> {
		Renderer3D::create_mesh_objects(gl, arrays)
	}

	//==============================================================================
	/// 모형의 노멀 다시 올리기. (몸 꼭짓점 버퍼의 노멀 칸만 고침, 실행 중에 구면 노멀을 다시 굽는 슬라이더 같은 것, 원본 updateMeshNormals)
	/// - 몸 꼭짓점은 VERTEX_FLOAT_COUNT 씩 이어 담겨 노멀이 꼭짓점마다 4 ~ 6 번째 수(바이트 12 ~ 23)에 든다. (add_body_attributes 의 꼴)
	/// - 처음 부를 때 몸 꼭짓점 버퍼를 GPU 에서 한 번 읽어 사본을 둔다. (glGetBufferSubData, WebGL2 의 getBufferSubData, 한 번 기다림) 부르지 않는 모형은 사본이 없다.
	/// - 사본의 노멀 칸에 normals 를 쓰고, 고친 꼭짓점이 든 자리만 bufferSubData 로 올린다. 자리, 색, 재질, 무늬 칸은 사본 값 그대로라 바뀌지 않는다.
	/// - 몸의 그리기, 인스턴스 그리기, 묶음 그리기가 모두 이 버퍼를 같이 쓴다. 바깥선 껍데기, 경계 구, 그림자 맵(깊이)은 노멀을 쓰지 않아 그대로다.
	/// - 원래 노멀로 되돌리려면 처음 노멀(MeshBuilder::read_arrays 의 vertex_data 에서 읽어 둔 것)을 다시 올린다.
	///
	/// # 인자
	/// - `gl`: 모형을 올린 GL 컨텍스트.
	/// - `mesh`: create_mesh 의 결과.
	/// - `normals`: 꼭짓점마다 노멀 [x, y, z]. (first_vertex 부터 normals.len() / 3 개, blend_sphere_normals 의 결과)
	/// - `first_vertex`: 고칠 첫 꼭짓점 번호. (0 부터)
	///
	/// # 돌려줌
	/// 고쳤으면 Ok. normals 가 셋씩 나뉘지 않거나 몸 꼭짓점 수를 넘으면 Err(까닭 글). (원본은 던진다)
	///
	/// # 예제
	/// 슬라이더로 머리의 구면 노멀 몫을 바꿀 때마다 다시 올리기
	/// ```rust,no_run
	/// use vanilla::{blend_sphere_normals, create_faceted_chunk_geometry, Matrix4, MeshBuilder, ToonDrawOptions, ToonPartOptions, ToonRenderer, Vector3, VERTEX_FLOAT_COUNT};
	///
	/// fn bake_head_normals(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	let mut builder = MeshBuilder::new();
	/// 	builder.add_part(&create_faceted_chunk_geometry(0.4, &[1.0, 0.92, 1.08, 0.96], [1.0, 1.1, 1.0]), &Matrix4::create_translation(0.0, 1.2, 0.0), "#f8e0c8", ToonPartOptions::default());
	/// 	let arrays = builder.read_arrays();
	/// 	let mesh = renderer.create_mesh(gl, &arrays).ok_or("mesh failed")?;
	/// 	let mut positions = Vec::new();
	/// 	let mut original_normals = Vec::new();
	/// 	for vertex in arrays.vertex_data.chunks(VERTEX_FLOAT_COUNT) {
	/// 		positions.extend(vertex[0..3].iter().map(|value| *value as f64));
	/// 		original_normals.extend(vertex[3..6].iter().map(|value| *value as f64));
	/// 	}
	/// 	let on_slider_change = |renderer: &ToonRenderer, blend: f64| renderer.update_mesh_normals(gl, &mesh, &blend_sphere_normals(&positions, Some(&original_normals), [0.0, 1.2, -0.05], blend), 0);
	/// 	on_slider_change(&renderer, 0.8)?;
	/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 1.4, 2.5), Vector3::create(0.0, 1.2, 0.0), Vector3::create(0.0, 1.0, 0.0));
	/// 	renderer.begin_frame_with_matrices(gl, &view_matrix, &Matrix4::create_perspective(0.8, 1.0, 0.1, 30.0));
	/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_identity(), ToonDrawOptions::default());
	/// 	renderer.end_frame(gl);
	/// 	on_slider_change(&renderer, 0.0)?;
	/// 	renderer.delete_mesh(gl, mesh);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn update_mesh_normals(&self, gl: &crate::GlContext, mesh: &ToonMesh, normals: &[f32], first_vertex: usize) -> Result<(), String> {
		let mut vertex_data_copy = mesh.vertex_data_copy.borrow_mut();
		let vertex_data_copy = vertex_data_copy.get_or_insert_with(|| gl.read_device_buffer(mesh.vertex_buffer).chunks_exact(4).map(|value| f32::from_ne_bytes([value[0], value[1], value[2], value[3]])).collect());
		let mesh_vertex_count = vertex_data_copy.len() / VERTEX_FLOAT_COUNT;
		let vertex_count = normals.len() / 3;
		if normals.len() % 3 != 0 || first_vertex > mesh_vertex_count || vertex_count > mesh_vertex_count - first_vertex {
			return Err(format!("모형의 노멀을 고칠 자리가 맞지 않는다: {} 번부터 노멀 수 {} 개 (몸 꼭짓점 {} 개)", first_vertex, normals.len(), mesh_vertex_count));
		}
		if vertex_count == 0 {
			return Ok(());
		}
		for (vertex_index, normal) in normals.chunks(3).enumerate() {
			let vertex_offset = (first_vertex + vertex_index) * VERTEX_FLOAT_COUNT;
			vertex_data_copy[vertex_offset + 3..vertex_offset + 6].copy_from_slice(normal);
		}
		// 고친 꼭짓점이 든 자리만 올린다.
		let float_start = first_vertex * VERTEX_FLOAT_COUNT;
		let float_end = (first_vertex + vertex_count) * VERTEX_FLOAT_COUNT;
		gl.write_device_buffer(mesh.vertex_buffer, float_start * 4, float_slice_to_bytes(&vertex_data_copy[float_start..float_end]), false);
		Ok(())
	}

	//==============================================================================
	/// 모형의 GL 객체 짓기. (create_mesh 의 몸, 짓다 실패하면 그때까지 지은 버퍼와 버텍스 어레이를 지운다)
	//==============================================================================
	pub(crate) fn create_mesh_objects(gl: &crate::GlContext, arrays: &ToonMeshArrays) -> Option<ToonMesh> {
		if arrays.index_data.is_empty() {
			return None;
		}
		let mut created_buffer_list = Vec::new();
		let mut created_vertex_array_list = Vec::new();
		let mesh = Renderer3D::build_mesh_objects(gl, arrays, &mut created_buffer_list, &mut created_vertex_array_list);
		if mesh.is_none() {
			for vertex_array in created_vertex_array_list {
				gl.delete_device_vertex_input(vertex_array);
			}
			for buffer in created_buffer_list {
				gl.delete_device_buffer(buffer);
			}
		}
		mesh
	}

	//==============================================================================
	/// 모형의 버퍼와 버텍스 어레이 짓기. (지은 것을 차례로 created_* 에 적는다, 하나라도 짓지 못하면 None)
	//==============================================================================
	pub(crate) fn build_mesh_objects(gl: &crate::GlContext, arrays: &ToonMeshArrays, created_buffer_list: &mut Vec<GlBuffer>, created_vertex_array_list: &mut Vec<GlVertexArray>) -> Option<ToonMesh> {
		let is_skinned = !arrays.skin_data.is_empty();
		let vertex_count = arrays.vertex_data.len() / VERTEX_FLOAT_COUNT;
		let has_uv = vertex_count > 0 && arrays.uv_data.len() >= vertex_count * 2;
		let has_second_uv = has_uv && arrays.uv1_data.len() >= vertex_count * 2;
		let (bounding_center, mut bounding_radius) = read_bounding_sphere(&arrays.vertex_data, VERTEX_FLOAT_COUNT);
		if is_skinned {
			bounding_radius *= 1.5;
		}
		bounding_radius += read_morph_extent(&arrays.morph_targets);
		let mut buffer_list = Vec::new();

		// 인스턴스 버퍼. (보통 그리기에서도 인스턴스 어트리뷰트가 켜져 있으므로 한 인스턴스 분량을 늘 채워 둔다, 비면 드라이버가 버퍼 밖을 읽는다)
		let mut default_instance = Matrix4::default().elements.to_vec();
		default_instance.extend_from_slice(&[1.0; 4]);
		let instance_buffer = gl.create_device_buffer(&BufferDescriptor::new_filled("MeshInstances", BufferKind::Vertex, BufferUpdate::EveryFrame, float_slice_to_bytes(&default_instance))).ok()?;
		created_buffer_list.push(instance_buffer);

		// 몸.
		let vertex_buffer = Renderer3D::create_array_buffer(gl, &arrays.vertex_data)?;
		created_buffer_list.push(vertex_buffer);
		buffer_list.push(vertex_buffer);
		let skin_buffer = if is_skinned {
			let skin_buffer = Renderer3D::create_array_buffer(gl, &arrays.skin_data)?;
			created_buffer_list.push(skin_buffer);
			buffer_list.push(skin_buffer);
			Some(skin_buffer)
		}
		else {
			None
		};
		let uv_buffer = if has_uv {
			let uv_buffer = Renderer3D::create_array_buffer(gl, &read_uv_data(&arrays.uv_data, if has_second_uv { Some(&arrays.uv1_data) } else { None }, vertex_count))?;
			created_buffer_list.push(uv_buffer);
			buffer_list.push(uv_buffer);
			Some(uv_buffer)
		}
		else {
			None
		};
		let body_index_buffer = Renderer3D::create_index_buffer(gl, &arrays.index_data)?;
		created_buffer_list.push(body_index_buffer);
		buffer_list.push(body_index_buffer);
		let mut body_input = VertexInputBuilder::new();
		Renderer3D::add_body_attributes(&mut body_input, vertex_buffer, skin_buffer, uv_buffer, has_second_uv, (body_index_buffer, IndexFormat::Uint32));
		Renderer3D::add_instance_attributes(&mut body_input, instance_buffer);
		let body_vertex_array = gl.create_device_vertex_input(&body_input.get_descriptor()).ok()?;
		created_vertex_array_list.push(body_vertex_array);
		let mut mesh = ToonMesh {
			mesh_id: NEXT_MESH_ID.fetch_add(1, Ordering::Relaxed),
			body_vertex_array,
			point_lights: RefCell::new(None),
			body_index_count: arrays.index_data.len() as i32,
			outline_vertex_array: None,
			outline_index_count: 0,
			instance_buffer,
			buffer_list: Vec::new(),
			is_skinned,
			has_uv,
			has_second_uv,
			bounding_center,
			bounding_radius,
			vertex_buffer,
			vertex_data_copy: RefCell::new(None),
			skin_buffer,
			uv_buffer,
			body_index_buffer,
			outline_buffer: None,
			outline_skin_buffer: None,
			outline_color_buffer: Cell::new(None),
			outline_color_source: RefCell::new(None),
			outline_color_vertex_array_list: RefCell::new(Vec::new()),
			outline_depth_buffer: None,
			outline_uv_buffer: None,
			outline_index_buffer: None,
			morph: None,
			outline_morph: None,
			morph_target_names: Vec::new(),
			morph_weights: Vec::new(),
			body_index_component_type: glow::UNSIGNED_INT,
			probe_bounds: None,
			is_skinned_drawable: false,
			drawable_input: None,
			has_vertex_color: false,
			is_pose_mirrored: false,
		};

		// 바깥선 껍데기. (바탕 자리 3 과 미는 쪽 3, 미는 쪽은 지은 굵기의 사본 자리 - 바탕 자리, 바탕이 없으면 0)
		if !arrays.outline_index_data.is_empty() {
			let outline_buffer = Renderer3D::create_array_buffer(gl, &read_outline_vertex_data(&arrays.outline_vertex_data, &arrays.outline_base_data))?;
			created_buffer_list.push(outline_buffer);
			buffer_list.push(outline_buffer);
			if is_skinned && !arrays.outline_skin_data.is_empty() {
				let outline_skin_buffer = Renderer3D::create_array_buffer(gl, &arrays.outline_skin_data)?;
				created_buffer_list.push(outline_skin_buffer);
				buffer_list.push(outline_skin_buffer);
				mesh.outline_skin_buffer = Some(outline_skin_buffer);
			}
			// 바깥선 껍데기의 꼭짓점 색, 깊이 밀기, 텍스처 좌표. (껍데기 꼭짓점 수만큼 있는 것만 올린다, 없으면 그 어트리뷰트는 기본값 0, 원본과 같다)
			// 꼭짓점 색은 바탕색을 섞는 바깥선만 읽는다. 여기서는 올리지 않고 줄여 들고 있다가 그 바깥선을 처음 그릴 때 올린다. (apply_outline_color)
			let outline_vertex_count = arrays.outline_vertex_data.len() / 3;
			let read_outline_data = |data: &[f32], size: usize| -> bool {
				outline_vertex_count > 0 && data.len() >= outline_vertex_count * size
			};
			if read_outline_data(&arrays.outline_color_data, 3) {
				mesh.outline_color_source = RefCell::new(Some(pack_outline_colors(&arrays.outline_color_data[..outline_vertex_count * 3])));
			}
			if read_outline_data(&arrays.outline_depth_data, 1) {
				let outline_depth_buffer = Renderer3D::create_array_buffer(gl, &arrays.outline_depth_data)?;
				created_buffer_list.push(outline_depth_buffer);
				buffer_list.push(outline_depth_buffer);
				mesh.outline_depth_buffer = Some(outline_depth_buffer);
			}
			if read_outline_data(&arrays.outline_uv_data, 2) {
				let outline_uv_buffer = Renderer3D::create_array_buffer(gl, &arrays.outline_uv_data)?;
				created_buffer_list.push(outline_uv_buffer);
				buffer_list.push(outline_uv_buffer);
				mesh.outline_uv_buffer = Some(outline_uv_buffer);
			}
			let outline_index_buffer = Renderer3D::create_index_buffer(gl, &arrays.outline_index_data)?;
			created_buffer_list.push(outline_index_buffer);
			buffer_list.push(outline_index_buffer);
			mesh.outline_buffer = Some(outline_buffer);
			mesh.outline_index_buffer = Some(outline_index_buffer);
			let mut outline_input = VertexInputBuilder::new();
			Renderer3D::add_outline_attributes(&mut outline_input, &mesh);
			Renderer3D::add_instance_attributes(&mut outline_input, instance_buffer);
			let outline_vertex_array = gl.create_device_vertex_input(&outline_input.get_descriptor()).ok()?;
			created_vertex_array_list.push(outline_vertex_array);
			mesh.outline_vertex_array = Some(outline_vertex_array);
			mesh.outline_index_count = arrays.outline_index_data.len() as i32;
		}
		mesh.buffer_list = buffer_list;

		// 모프 타깃. (몸과 바깥선 껍데기마다 실수 텍스처 하나)
		Renderer3D::attach_morph_targets(gl, &mut mesh, arrays);
		Some(mesh)
	}

	//==============================================================================
	/// 모형에 모프 타깃 붙이기. (create_mesh 가 부른다, 배열에 모프 타깃이 없으면 하지 않는다)
	/// - 몸은 arrays.morph_targets 와 morph_vertex_range, 껍데기는 outline_morph_targets 와 outline_morph_vertex_range 를 올린다. (MeshBuilder::read_arrays 의 꼴)
	/// - 타깃이 TOON_MAXIMUM_MORPH_TARGETS 보다 많으면 앞의 것만 올리고 한 번 알린다. (모형은 그대로 그린다)
	//==============================================================================
	pub(crate) fn attach_morph_targets(gl: &crate::GlContext, mesh: &mut ToonMesh, arrays: &ToonMeshArrays) {
		let morph_targets = &arrays.morph_targets;
		if morph_targets.is_empty() {
			return;
		}
		if morph_targets.len() > MORPH_TARGET_MAXIMUM {
			eprintln!("ToonRenderer: 모프 타깃 {} 개 가운데 앞의 {} 개만 올립니다.", morph_targets.len(), MORPH_TARGET_MAXIMUM);
		}
		let target_count = morph_targets.len().min(MORPH_TARGET_MAXIMUM);
		mesh.morph_target_names = morph_targets[..target_count].iter().map(|morph_target| morph_target.name.clone()).collect();
		let mut morph_weights = vec![0.0f32; target_count];
		for (index, weight) in arrays.morph_weights.iter().take(target_count).enumerate() {
			morph_weights[index] = *weight;
		}
		mesh.morph_weights = morph_weights;
		mesh.morph = Renderer3D::create_morph_texture(gl, morph_targets, arrays.morph_vertex_range, target_count);
		if mesh.outline_vertex_array.is_some() {
			mesh.outline_morph = Renderer3D::create_morph_texture(gl, &arrays.outline_morph_targets, arrays.outline_morph_vertex_range, target_count);
		}
	}

	//==============================================================================
	/// 모프 타깃 텍스처 짓기. (SkinnedModel::build_morph_texel_data 의 꼴, RGBA32F, 가까운 텍셀, 범위 밖은 끝 텍셀)
	/// - 텍스처 높이(꼭짓점 범위 / 2048 을 올림한 행 수 x 2 x 타깃 수)가 기기의 MAX_TEXTURE_SIZE(WebGL2 최솟값 4096)를 넘으면 올리지 않고 한 번 알린다. (그 모형은 모프 없이 그린다)
	/// - 타깃이나 범위가 없거나 텍스처를 짓지 못하면 None.
	//==============================================================================
	pub(crate) fn create_morph_texture(gl: &crate::GlContext, morph_targets: &[MorphTarget], vertex_range: (usize, usize), target_count: usize) -> Option<ToonMorphTexture> {
		if morph_targets.is_empty() || vertex_range.1 == 0 {
			return None;
		}
		let vertex_count = vertex_range.1;
		let maximum_texture_size = gl.get_limits().maximum_texture_size;
		let planned_height = vertex_count.div_ceil(vertex_count.clamp(1, 2048)) * 2 * target_count;
		if maximum_texture_size > 0 && planned_height > maximum_texture_size as usize {
			eprintln!("ToonRenderer: 모프 텍스처 높이 {} 가 이 기기의 MAX_TEXTURE_SIZE {} 를 넘어 모프 타깃을 올리지 않습니다. (꼭짓점 범위 {} 개, 타깃 {} 개)", planned_height, maximum_texture_size, vertex_count, target_count);
			return None;
		}
		let (texture_width, rows_per_target, texel_data) = SkinnedModel::build_morph_texel_data(&morph_targets[..target_count.min(morph_targets.len())], vertex_count);
		let texture_height = rows_per_target * 2 * target_count;
		// create_texture 와 같이 제 유닛에 묶어 올리고 풀어 유닛 0 을 고른 채 둔다. (그리기 밖에서 불러도 엔진 2D 의 묶음을 건드리지 않는다)
		let texture = create_on_unit(gl, MORPH_TEXTURE_UNIT, || {
			gl.create_device_texture(&TextureDescriptor {
				initial_data: Some(TextureData { format: TextureFormat::Rgba32Float, image_list: &[float_slice_to_bytes(&texel_data)] }),
				..TextureDescriptor::new_plane("MorphTargets", TextureFormat::Rgba32Float, [texture_width as u32, texture_height as u32], SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::ClampToEdge))
			})
		}).ok()?;
		Some(ToonMorphTexture { texture, texture_width, rows_per_target, first_vertex: vertex_range.0, vertex_count, target_count })
	}

	//==============================================================================
	/// 모형의 몸 꼭짓점, 뼈대, UV 어트리뷰트와 번호 버퍼를 지을 버텍스 어레이에 더하기.
	//==============================================================================
	pub(crate) fn add_mesh_body_attributes(vertex_input: &mut VertexInputBuilder, mesh: &ToonMesh) {
		if let Some(drawable_input) = &mesh.drawable_input {
			drawable_input.add_body(vertex_input);
			return;
		}
		Renderer3D::add_body_attributes(vertex_input, mesh.vertex_buffer, mesh.skin_buffer, mesh.uv_buffer, mesh.has_second_uv, (mesh.body_index_buffer, read_index_format(mesh.body_index_component_type)));
	}

	//==============================================================================
	/// 몸의 꼭짓점, 뼈대, UV 버퍼의 어트리뷰트와 번호 버퍼를 지을 버텍스 어레이에 더하기.
	//==============================================================================
	fn add_body_attributes(vertex_input: &mut VertexInputBuilder, vertex_buffer: GlBuffer, skin_buffer: Option<GlBuffer>, uv_buffer: Option<GlBuffer>, has_second_uv: bool, (index_buffer, index_format): (GlBuffer, IndexFormat)) {
		vertex_input.add_buffer(vertex_buffer, VERTEX_FLOAT_COUNT * 4, false, [(0, VertexFormat::Float3, 0), (1, VertexFormat::Float3, 12), (2, VertexFormat::Float3, 24), (3, VertexFormat::Float2, 36), (4, VertexFormat::Float4, 44)]);
		if let Some(skin_buffer) = skin_buffer {
			Renderer3D::add_skin_attributes(vertex_input, skin_buffer);
		}
		if let Some(uv_buffer) = uv_buffer {
			vertex_input.add_buffer(uv_buffer, if has_second_uv { 16 } else { 8 }, false, [(UV_LOCATION, if has_second_uv { VertexFormat::Float4 } else { VertexFormat::Float2 }, 0)]);
		}
		vertex_input.set_index(index_buffer, index_format);
	}

	//==============================================================================
	/// 바깥선 껍데기의 바탕 자리와 미는 쪽(노멀 자리), 뼈대 어트리뷰트와 번호 버퍼를 지을 버텍스 어레이에 더하기.
	/// - 껍데기의 꼭짓점 색(vertexColor), 깊이 밀기(vertexMaterial 의 x), 텍스처 좌표(vertexUv 의 x, y)는 그 버퍼가 있는 모형만 붙인다. (없으면 어트리뷰트 기본값 0, 꼭짓점 색 버퍼는 apply_outline_color 가 올린 뒤에만 있다, 원본 attachOutlineAttributes)
	//==============================================================================
	pub(crate) fn add_outline_attributes(vertex_input: &mut VertexInputBuilder, mesh: &ToonMesh) {
		if let Some(drawable_input) = &mesh.drawable_input {
			drawable_input.add_outline(vertex_input);
			return;
		}
		if let Some(outline_buffer) = mesh.outline_buffer {
			vertex_input.add_buffer(outline_buffer, 24, false, [(0, VertexFormat::Float3, 0), (1, VertexFormat::Float3, 12)]);
		}
		if let Some(outline_skin_buffer) = mesh.outline_skin_buffer {
			Renderer3D::add_skin_attributes(vertex_input, outline_skin_buffer);
		}
		for (buffer, location, format) in [(mesh.outline_color_buffer.get(), VERTEX_COLOR_LOCATION, VertexFormat::Float3), (mesh.outline_depth_buffer, 3, VertexFormat::Float1), (mesh.outline_uv_buffer, UV_LOCATION, VertexFormat::Float2)] {
			if let Some(buffer) = buffer {
				vertex_input.add_buffer(buffer, format.read_byte_count() as usize, false, [(location, format, 0)]);
			}
		}
		if let Some(outline_index_buffer) = mesh.outline_index_buffer {
			vertex_input.set_index(outline_index_buffer, IndexFormat::Uint32);
		}
	}

	//==============================================================================
	/// 바깥선 껍데기의 꼭짓점 색을 버텍스 어레이에서 읽게 하기. (바탕색을 섞는 바깥선을 그릴 버텍스 어레이를 묶기 앞에 부른다, 원본 applyOutlineColor)
	/// - 처음 부를 때 create_mesh 가 들고 있던 색을 GPU 에 올린다. 부르지 않는 모형은 색 버퍼가 없다. (버퍼를 짓지 못하면 들고 있던 색을 그대로 두고 다음 그리기에 다시 해 본다)
	/// - 버퍼를 올리기 전에 지은 버텍스 어레이에는 색 어트리뷰트가 없어서 버텍스 어레이마다 한 번 붙인다.
	/// - 꼭짓점 색이 없는 모형은 아무것도 하지 않는다. (부르는 쪽이 흰색 기본값을 건다)
	//==============================================================================
	pub(crate) fn apply_outline_color(gl: &crate::GlContext, mesh: &ToonMesh, vertex_array: GlVertexArray) {
		if mesh.outline_color_buffer.get().is_none() {
			let mut outline_color_source = mesh.outline_color_source.borrow_mut();
			let created_buffer = outline_color_source.as_ref().and_then(|outline_color_source| Renderer3D::create_array_buffer(gl, &unpack_outline_colors(outline_color_source)));
			if created_buffer.is_some() {
				mesh.outline_color_buffer.set(created_buffer);
				*outline_color_source = None;
			}
		}
		let Some(outline_color_buffer) = mesh.outline_color_buffer.get() else {
			return;
		};
		let mut vertex_array_list = mesh.outline_color_vertex_array_list.borrow_mut();
		if vertex_array_list.contains(&vertex_array) {
			return;
		}
		let mut color_input = VertexInputBuilder::new();
		color_input.add_buffer(outline_color_buffer, 12, false, [(VERTEX_COLOR_LOCATION, VertexFormat::Float3, 0)]);
		gl.add_device_vertex_attributes(vertex_array, &color_input.get_descriptor());
		// 지운 버텍스 어레이가 쌓이지 않게 한도에서 비운다. (다시 붙여도 같은 버퍼라 그림은 그대로다)
		if vertex_array_list.len() >= OUTLINE_COLOR_VERTEX_ARRAY_LIMIT {
			vertex_array_list.clear();
		}
		vertex_array_list.push(vertex_array);
	}

	//==============================================================================
	/// 뼈대 번호와 무게의 버퍼를 지을 버텍스 어레이에 어트리뷰트로 더하기.
	//==============================================================================
	fn add_skin_attributes(vertex_input: &mut VertexInputBuilder, skin_buffer: GlBuffer) {
		vertex_input.add_buffer(skin_buffer, SKIN_FLOAT_COUNT * 4, false, [(5, VertexFormat::Float4, 0), (6, VertexFormat::Float4, 16)]);
	}

	//==============================================================================
	/// 인스턴스 버퍼를 지을 버텍스 어레이에 인스턴스 어트리뷰트로 더하기. (행렬 네 줄, 틴트, 인스턴스마다 하나씩)
	//==============================================================================
	pub(crate) fn add_instance_attributes(vertex_input: &mut VertexInputBuilder, instance_buffer: GlBuffer) {
		vertex_input.add_buffer(instance_buffer, DEFAULT_INSTANCE_FLOAT_COUNT * 4, true, (0..5u32).map(|column_index| (INSTANCE_MATRIX_LOCATION + column_index, VertexFormat::Float4, column_index as usize * 16)));
	}

	//==============================================================================
	/// 인스턴스 꼴의 버퍼를 지을 버텍스 어레이에 인스턴스 어트리뷰트로 더하기.
	//==============================================================================
	pub(crate) fn add_layout_attributes(vertex_input: &mut VertexInputBuilder, instance_layout: &InstanceLayout3D, buffer: GlBuffer) {
		let mut attribute_list = Vec::new();
		for attribute in instance_layout.get_attributes() {
			if attribute.name == TOON_INSTANCE_MATRIX_NAME {
				attribute_list.extend((0..4u32).map(|column_index| (INSTANCE_MATRIX_LOCATION + column_index, VertexFormat::Float4, (attribute.offset + column_index as usize * 4) * 4)));
			}
			else if attribute.name == TOON_INSTANCE_TINT_NAME {
				attribute_list.push((INSTANCE_TINT_LOCATION, VertexFormat::Float4, attribute.offset * 4));
			}
			else if let Some(location) = attribute.location {
				attribute_list.push((location, VertexFormat::new_float(attribute.size), attribute.offset * 4));
			}
		}
		vertex_input.add_buffer(buffer, instance_layout.get_float_count() * 4, true, attribute_list);
	}

	//==============================================================================
	/// 모형의 버텍스 어레이와 같은 꼴에 인스턴스 어트리뷰트만 다른 버퍼에서 읽는 버텍스 어레이 짓기. (몸, 바깥선이 있으면 바깥선, 바깥선 쪽을 짓지 못하면 먼저 지은 몸 쪽을 지운다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `mesh`: 모형.
	/// - `add_instances`: 인스턴스 어트리뷰트를 더하는 것. (add_instance_attributes 나 add_layout_attributes)
	///
	/// # 돌려줌
	/// (몸, 바깥선). 짓지 못하면 None.
	//==============================================================================
	pub(crate) fn create_mesh_vertex_arrays(gl: &crate::GlContext, mesh: &ToonMesh, add_instances: impl Fn(&mut VertexInputBuilder)) -> Option<(GlVertexArray, Option<GlVertexArray>)> {
		let mut body_input = VertexInputBuilder::new();
		Renderer3D::add_mesh_body_attributes(&mut body_input, mesh);
		add_instances(&mut body_input);
		let body_vertex_array = gl.create_device_vertex_input(&body_input.get_descriptor()).ok()?;
		if mesh.outline_vertex_array.is_none() {
			return Some((body_vertex_array, None));
		}
		let mut outline_input = VertexInputBuilder::new();
		Renderer3D::add_outline_attributes(&mut outline_input, mesh);
		add_instances(&mut outline_input);
		match gl.create_device_vertex_input(&outline_input.get_descriptor()) {
			Ok(outline_vertex_array) => {
				Some((body_vertex_array, Some(outline_vertex_array)))
			}
			Err(_) => {
				gl.delete_device_vertex_input(body_vertex_array);
				None
			}
		}
	}

	//==============================================================================
	/// 모형의 몸 버텍스 어레이와 같은 꼴에 어트리뷰트를 더한 버텍스 어레이 짓기. (바깥선은 짓지 않는다)
	//==============================================================================
	pub(crate) fn create_body_vertex_array(gl: &crate::GlContext, mesh: &ToonMesh, add_instances: impl Fn(&mut VertexInputBuilder)) -> Option<GlVertexArray> {
		let mut body_input = VertexInputBuilder::new();
		Renderer3D::add_mesh_body_attributes(&mut body_input, mesh);
		add_instances(&mut body_input);
		gl.create_device_vertex_input(&body_input.get_descriptor()).ok()
	}

	//==============================================================================
	/// 모형과 인스턴스 버퍼를 함께 묶은 버텍스 어레이. (처음 그릴 때 짓고 인스턴스 버퍼에 담아 둔다, (몸, 바깥선))
	//==============================================================================
	pub(crate) fn read_instance_vertex_arrays(&self, gl: &crate::GlContext, mesh: &ToonMesh, instance_buffer: &ToonInstanceBuffer) -> Option<(GlVertexArray, Option<GlVertexArray>)> {
		instance_buffer.read_vertex_arrays(gl, mesh)
	}

	//==============================================================================
	/// 모프 타깃의 차례 찾기. (이름이 같은 첫 타깃, 유니티 Mesh.GetBlendShapeIndex 와 같은 뜻, 원본은 없으면 -1)
	/// - 그리기 꼴의 morph_weights 는 타깃 차례의 수 배열이다. 이 차례 칸에 가중치를 넣는다. (주지 않으면 ToonMesh::get_morph_weights)
	///
	/// # 인자
	/// - `mesh`: create_mesh 의 결과.
	/// - `target_name`: 타깃 이름. (GLB 의 mesh.extras.targetNames, MeshBuilder::add_morph_targets 의 name)
	///
	/// # 돌려줌
	/// 타깃 차례. (없으면 None)
	///
	/// # 예제
	/// 코드로 지은 모프 타깃을 이름으로 찾아 반만 걸어 그리기
	/// ```rust,no_run
	/// use std::f64::consts::PI;
	/// use vanilla::{create_sphere_geometry, Matrix4, MeshBuilder, MorphTarget, ToonDrawOptions, ToonRenderer, Vector3};
	///
	/// fn draw_stretched(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	let mut builder = MeshBuilder::new();
	/// 	let sphere = create_sphere_geometry(0.5, 24, 16, PI);
	/// 	let first_vertex = builder.get_vertex_count();
	/// 	builder.add_triangles(&sphere.positions, &sphere.normals, &sphere.indices, &Matrix4::create_identity(), [0.95, 0.85, 0.75], 0.0, false, None, None);
	/// 	let mut position_deltas = vec![0.0; sphere.positions.len()];
	/// 	for point_index in (1..position_deltas.len()).step_by(3) {
	/// 		position_deltas[point_index] = sphere.positions[point_index] * 0.5;
	/// 	}
	/// 	builder.add_morph_targets(first_vertex, &[MorphTarget { name: String::from("stretch"), position_deltas, normal_deltas: None }], &Matrix4::create_identity(), None)?;
	/// 	let mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("mesh failed")?;
	/// 	let mut morph_weights = vec![0.0f32; mesh.get_morph_target_names().len()];
	/// 	morph_weights[renderer.get_morph_target_index(&mesh, "stretch").ok_or("no target")?] = 0.5;
	/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 0.5, 3.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	/// 	renderer.begin_frame_with_matrices(gl, &view_matrix, &Matrix4::create_perspective(0.8, 1.0, 0.1, 20.0));
	/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_identity(), ToonDrawOptions { morph_weights: Some(&morph_weights), ..ToonDrawOptions::default() });
	/// 	renderer.end_frame(gl);
	/// 	assert!(renderer.get_morph_target_index(&mesh, "missing").is_none());
	/// 	renderer.delete_mesh(gl, mesh);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn get_morph_target_index(&self, mesh: &ToonMesh, target_name: &str) -> Option<usize> {
		mesh.morph_target_names.iter().position(|morph_target_name| morph_target_name == target_name)
	}

	//==============================================================================
	/// 모형 지우기.
	///
	/// # 인자
	/// - `gl`: 모형을 올린 GL 컨텍스트.
	/// - `mesh`: create_mesh 의 결과.
	//==============================================================================
	pub fn delete_mesh(&self, gl: &crate::GlContext, mesh: ToonMesh) {
		for morph in [mesh.morph, mesh.outline_morph].into_iter().flatten() {
			gl.delete_device_texture(morph.texture);
		}
		gl.delete_device_vertex_input(mesh.body_vertex_array);
		if let Some(outline_vertex_array) = mesh.outline_vertex_array {
			gl.delete_device_vertex_input(outline_vertex_array);
		}
		if let Some(point_lights) = mesh.point_lights.take() {
			point_lights.destroy(gl);
		}
		gl.delete_device_buffer(mesh.instance_buffer);
		if let Some(outline_color_buffer) = mesh.outline_color_buffer.get() {
			gl.delete_device_buffer(outline_color_buffer);
		}
		for buffer in mesh.buffer_list {
			gl.delete_device_buffer(buffer);
		}
	}
}


//==============================================================================
/// 인스턴스 어트리뷰트 하나. (offset 은 수 단위, location 은 사용자 어트리뷰트만 Some)
///
/// # 예제
/// 사용자 어트리뷰트의 자리 읽기
/// ```rust
/// use vanilla::InstanceLayout3D;
///
/// let layout = InstanceLayout3D::new(&[("instanceMatrix", 16), ("instanceShape", 4)]).unwrap();
/// let attributes = layout.get_attributes();
/// assert_eq!(attributes[0].location, None);
/// assert_eq!((attributes[1].offset, attributes[1].location), (16, Some(13)));
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToonInstanceAttribute {
	/// 이름. (셰이더의 in 이름, instanceMatrix 와 instanceTint 는 엔진이 읽는다)
	pub name: String,
	/// 수 개수. (instanceMatrix 16, instanceTint 4, 사용자 어트리뷰트 1 ~ 4)
	pub size: usize,
	/// 인스턴스 하나 안에서의 자리. (수 단위)
	pub offset: usize,
	/// 어트리뷰트 자리. (사용자 어트리뷰트와 instanceLineId 만 Some, 사용자 어트리뷰트는 TOON_FIRST_INSTANCE_ATTRIBUTE_LOCATION 부터 차례로)
	pub location: Option<u32>,
}

//==============================================================================
/// 인스턴스 꼴. (어트리뷰트 이름과 크기의 차례, Renderer3D::create_instance_buffer 와 ToonRenderer::draw_mesh_instance_buffer 가 쓴다, 옛 이름 ToonInstanceLayout 은 같은 타입)
///
/// # 예제
/// 행렬 없이 자리와 크기만 담는 꼴
/// ```rust,no_run
/// use vanilla::{InstanceLayout3D, ToonBufferUsage, ToonInstanceBuffer, ToonMaterialChunks, ToonRenderer};
///
/// fn create_scatter(gl: &vanilla::GlContext, renderer: &mut ToonRenderer) -> Result<ToonInstanceBuffer, String> {
/// 	let instance_layout = InstanceLayout3D::new(&[("instanceOffset", 3), ("instanceScale", 1), ("instanceTint", 4)])?;
/// 	let material = renderer.create_material(ToonMaterialChunks {
/// 		name: String::from("scatter"),
/// 		vertex_chunk: String::from("void applyVertex(inout ToonVertex vertex) { vertex.localPosition = vertex.localPosition * instanceScale + instanceOffset; }"),
/// 		..ToonMaterialChunks::default()
/// 	});
/// 	renderer.prepare_material(gl, Some(&material), Some(&instance_layout), false);
/// 	let data = [0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 1.0, 2.0, 0.0, 0.0, 0.5, 1.0, 0.6, 0.6, 1.0];
/// 	renderer.create_instance_buffer(gl, &instance_layout, &data, ToonBufferUsage::Static)
/// }
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct InstanceLayout3D {
	id: u32,
	attribute_list: Vec<ToonInstanceAttribute>,
	float_count: usize,
	has_matrix: bool,
	has_tint: bool,
	has_line_id: bool,
	/// 인스턴스마다 모형 행렬을 짓는 정점 조각. (엔진의 뿌리기만 쓴다, 없으면 빈 글, insert_instance_matrix)
	matrix_chunk: String,
}

//==============================================================================
/// 셰이더 이름으로 쓸 수 있는지. (글자나 _ 로 시작하고 글자, 숫자, _ 만)
//==============================================================================
fn is_shader_name(name: &str) -> bool {
	let mut characters = name.chars();
	match characters.next() {
		Some(first) if first.is_ascii_alphabetic() || first == '_' => {
			characters.all(|character| character.is_ascii_alphanumeric() || character == '_')
		}
		_ => {
			false
		}
	}
}

impl InstanceLayout3D {
	//==============================================================================
	/// 생성. ((이름, 크기) 목록, 이름이 겹치거나, 크기가 맞지 않거나, 사용자 어트리뷰트가 너무 많으면 Err)
	///
	/// # 인자
	/// - `attributes`: (이름, 크기) 의 배열.
	///
	/// # 돌려줌
	/// 지은 꼴. 이름이 셰이더 이름이 아니거나 겹치거나, 크기가 맞지 않거나, 사용자 어트리뷰트가 TOON_MAXIMUM_INSTANCE_ATTRIBUTES 개를 넘으면 Err(까닭 글).
	//==============================================================================
	pub fn new(attributes: &[(&str, usize)]) -> Result<InstanceLayout3D, String> {
		let mut attribute_list = Vec::new();
		let mut float_count = 0;
		let mut has_matrix = false;
		let mut has_tint = false;
		let mut name_set = HashSet::new();
		let mut custom_count = 0usize;
		let has_line_id = attributes.iter().any(|(name, _)| *name == TOON_INSTANCE_LINE_ID_NAME);
		let maximum_custom_count = if has_line_id { TOON_MAXIMUM_INSTANCE_ATTRIBUTES - 1 } else { TOON_MAXIMUM_INSTANCE_ATTRIBUTES };
		for (name, size) in attributes.iter().copied() {
			if !is_shader_name(name) || !name_set.insert(name) {
				return Err(format!("인스턴스 어트리뷰트 이름이 맞지 않는다: {}", name));
			}
			let mut location = None;
			if name == TOON_INSTANCE_MATRIX_NAME {
				if size != 16 {
					return Err(String::from("instanceMatrix 의 크기는 16 이다."));
				}
				has_matrix = true;
			}
			else if name == TOON_INSTANCE_TINT_NAME {
				if size != 4 {
					return Err(String::from("instanceTint 의 크기는 4 이다."));
				}
				has_tint = true;
			}
			else if name == TOON_INSTANCE_LINE_ID_NAME {
				if size != 1 {
					return Err(String::from("instanceLineId 의 크기는 1 이다."));
				}
				location = Some(TOON_INSTANCE_LINE_ID_LOCATION);
			}
			else {
				if !(1..=4).contains(&size) {
					return Err(format!("인스턴스 어트리뷰트 {} 의 크기는 1 ~ 4 이다.", name));
				}
				if custom_count >= maximum_custom_count {
					return Err(format!("사용자 인스턴스 어트리뷰트는 {} 개까지다. (instanceLineId 가 있으면 하나 적다)", maximum_custom_count));
				}
				location = Some(TOON_FIRST_INSTANCE_ATTRIBUTE_LOCATION + custom_count as u32);
				custom_count += 1;
			}
			attribute_list.push(ToonInstanceAttribute { name: String::from(name), size, offset: float_count, location });
			float_count += size;
		}
		Ok(InstanceLayout3D { id: NEXT_INSTANCE_LAYOUT_ID.fetch_add(1, Ordering::Relaxed), attribute_list, float_count, has_matrix, has_tint, has_line_id, matrix_chunk: String::new() })
	}

	//==============================================================================
	/// 행렬 조각을 넣은 꼴 짓기. (엔진의 뿌리기만 쓴다, mat4 readInstanceMatrix(mat4 objectMatrix, vec3 localPosition) 을 내는 GLSL, insert_instance_matrix 머리말)
	//==============================================================================
	pub(crate) fn new_with_matrix_chunk(attributes: &[(&str, usize)], matrix_chunk: String) -> Result<InstanceLayout3D, String> {
		let mut instance_layout = InstanceLayout3D::new(attributes)?;
		instance_layout.matrix_chunk = matrix_chunk;
		Ok(instance_layout)
	}

	//==============================================================================
	/// 인스턴스마다 모형 행렬을 짓는 정점 조각 반환. (엔진의 뿌리기만 쓴다, 없으면 빈 글)
	//==============================================================================
	pub(crate) fn get_matrix_chunk(&self) -> &str {
		&self.matrix_chunk
	}

	//==============================================================================
	/// 인스턴스마다의 점광 번호 어트리뷰트 자리 반환. (버퍼의 칸이나 구역으로 고른 번호를 이 자리에 붙인다)
	/// - 사용자 어트리뷰트 자리 가운데 비어 있는 마지막 자리다. (사용자 어트리뷰트와 선 번호를 더해 셋이면 빈 자리가 없다)
	///
	/// # 돌려줌
	/// 자리. 받지 않는 꼴이면 None. (버퍼 전체가 같은 번호를 유니폼으로 받는다)
	//==============================================================================
	pub(crate) fn get_point_light_location(&self) -> Option<u32> {
		if self.matrix_chunk.is_empty() && !self.has_matrix() {
			return None;
		}
		(TOON_FIRST_INSTANCE_ATTRIBUTE_LOCATION..=TOON_INSTANCE_LINE_ID_LOCATION).rev().find(|location| !self.attribute_list.iter().any(|attribute| attribute.location == Some(*location)))
	}

	//==============================================================================
	/// 번호 반환. (꼴마다 다르다)
	///
	/// # 돌려줌
	/// 꼴 번호.
	//==============================================================================
	pub fn get_id(&self) -> u32 {
		self.id
	}

	//==============================================================================
	/// 어트리뷰트 목록 반환.
	///
	/// # 돌려줌
	/// 어트리뷰트 목록. (offset 은 수 단위, location 은 사용자 어트리뷰트만 Some)
	//==============================================================================
	pub fn get_attributes(&self) -> &[ToonInstanceAttribute] {
		&self.attribute_list
	}

	//==============================================================================
	/// 인스턴스 하나의 수 개수.
	///
	/// # 돌려줌
	/// 인스턴스 하나의 수 개수.
	//==============================================================================
	pub fn get_float_count(&self) -> usize {
		self.float_count
	}

	//==============================================================================
	/// 모형 행렬이 있는지.
	///
	/// # 돌려줌
	/// instanceMatrix 가 있으면 true.
	//==============================================================================
	pub fn has_matrix(&self) -> bool {
		self.has_matrix
	}

	//==============================================================================
	/// 틴트가 있는지.
	///
	/// # 돌려줌
	/// instanceTint 가 있으면 true.
	//==============================================================================
	pub fn has_tint(&self) -> bool {
		self.has_tint
	}

	//==============================================================================
	/// 인스턴스마다의 선 번호가 있는지.
	///
	/// # 돌려줌
	/// instanceLineId 가 있으면 true.
	//==============================================================================
	pub fn has_line_id(&self) -> bool {
		self.has_line_id
	}

	//==============================================================================
	/// 사용자 어트리뷰트의 셰이더 선언. (in float / vec2 / vec3 / vec4 이름;)
	///
	/// # 돌려줌
	/// 사용자 어트리뷰트마다 한 줄인 in 선언. (없으면 빈 글)
	//==============================================================================
	pub fn read_declaration_source(&self) -> String {
		let type_names = ["", "float", "vec2", "vec3", "vec4"];
		let mut source = String::new();
		for attribute in self.attribute_list.iter() {
			if attribute.location.is_none() {
				continue;
			}
			source.push_str(&format!("in {} {};\n", type_names[attribute.size], attribute.name));
		}
		source
	}
}

//==============================================================================
/// 정점 셰이더에 인스턴스 행렬 조각 넣기. (원본 insertInstanceMatrix, 꼴에 조각이 없으면 글이 그대로다)
/// - 조각은 mat4 readInstanceMatrix(mat4 objectMatrix, vec3 localPosition) 하나를 낸다. objectMatrix 는 버퍼 전체의 옮김(카메라 상대, world_offset)이고, 돌려준 행렬이 그 꼭짓점의 모형 행렬이다.
///   모프 뒤, 재질의 정점 조각과 뼈대 앞에 돈다. 몸, 바깥선 껍데기, 그림자 깊이, 선의 판이 같은 조각을 쓰니 어긋나지 않는다.
/// - 조각은 instanceFade 도 쓴다. (flat varying, lodFade 와 같은 뜻, 1 이상이면 버리지 않는다) 조각 셰이더에는 insert_instance_fade 가 디더를 넣는다.
///
/// # 인자
/// - `source`: 정점 셰이더나 그 조각.
/// - `instance_layout`: 인스턴스 꼴.
/// - `head_anchor`: 조각을 그 앞에 넣을 글.
/// - `matrix_text`: 모형 행렬을 짓는 셈. (이것을 readInstanceMatrix 로 바꾼다)
/// - `position_text`: 모형 안 자리의 이름.
///
/// # Panics
/// 조각을 넣을 자리가 없으면 패닉한다. (원본은 던진다, 엔진의 정점 셰이더에는 늘 있다)
//==============================================================================
pub(crate) fn insert_instance_matrix(source: String, instance_layout: Option<&InstanceLayout3D>, head_anchor: &str, matrix_text: &str, position_text: &str) -> String {
	let matrix_chunk = instance_layout.map_or("", |instance_layout| instance_layout.get_matrix_chunk());
	if matrix_chunk.is_empty() {
		return source;
	}
	let found = source.rfind(head_anchor).and_then(|head_index| source[head_index..].find(matrix_text).map(|matrix_index| (head_index, head_index + matrix_index)));
	let Some((head_index, matrix_index)) = found else {
		panic!("vertex shader has no place for the instance matrix");
	};
	format!("{}flat out highp float instanceFade;\n{}{}readInstanceMatrix(modelMatrix, {}){}", &source[..head_index], matrix_chunk, &source[head_index..matrix_index], position_text, &source[matrix_index + matrix_text.len()..])
}

//==============================================================================
/// 인스턴스 값 올리기. (원본 uploadInstanceValues, 행렬 조각이 읽는 유니폼 배열 instanceValues, 인스턴스 버퍼마다)
//==============================================================================
pub(crate) fn upload_instance_values(gl: &crate::GlContext, program: &ShaderProgram, values: &[f32]) {
	unsafe {
		gl.uniform_4_f32_slice(program.get_uniform_location(gl, "instanceValues[0]").as_ref(), values);
	}
}

//==============================================================================
/// GPU 에 올린 모형.
///
/// # 예제
/// 부품 둘을 한 모형으로 올리고 다 쓰면 지우기
/// ```rust,no_run
/// use vanilla::{create_box_geometry, create_sphere_geometry, Matrix4, MeshBuilder, ToonPartOptions, ToonRenderer};
///
/// fn upload_mesh(gl: &vanilla::GlContext, renderer: &ToonRenderer) {
/// 	let mut builder = MeshBuilder::new();
/// 	builder.add_part(&create_box_geometry(1.0, 1.0, 1.0), &Matrix4::create_identity(), "#d06060", ToonPartOptions::default());
/// 	builder.add_part(&create_sphere_geometry(0.4, 16, 12, std::f64::consts::PI), &Matrix4::create_translation(0.0, 0.9, 0.0), "#f0c8a0", ToonPartOptions::default());
/// 	if let Some(mesh) = renderer.create_mesh(gl, &builder.read_arrays()) {
/// 		let (center, radius) = mesh.get_bounding_sphere();
/// 		let (body_index_count, outline_index_count) = mesh.get_index_counts();
/// 		println!("{:?} {} {} {} {}", center, radius, body_index_count, outline_index_count, mesh.has_outline());
/// 		renderer.delete_mesh(gl, mesh);
/// 	}
/// }
/// ```
//==============================================================================
pub struct ToonMesh {
	pub(crate) mesh_id: u64,
	pub(crate) body_vertex_array: GlVertexArray,
	/// draw_mesh_instanced 의 인스턴스마다의 점광 번호. (점광이 많은 장면에서 처음 그릴 때 짓는다)
	pub(crate) point_lights: RefCell<Option<InstancePointLights>>,
	pub(crate) body_index_count: i32,
	pub(crate) outline_vertex_array: Option<GlVertexArray>,
	pub(crate) outline_index_count: i32,
	pub(crate) instance_buffer: GlBuffer,
	pub(crate) buffer_list: Vec<GlBuffer>,
	pub(crate) is_skinned: bool,
	pub(crate) has_uv: bool,
	pub(crate) has_second_uv: bool,
	pub(crate) bounding_center: [f64; 3],
	pub(crate) bounding_radius: f64,
	pub(crate) vertex_buffer: GlBuffer,
	/// 몸 꼭짓점 버퍼의 사본. (update_mesh_normals 를 처음 부를 때만 GPU 에서 한 번 읽어 둔다, 그 전에는 None, delete_mesh 가 모형과 함께 버린다)
	pub(crate) vertex_data_copy: RefCell<Option<Vec<f32>>>,
	pub(crate) skin_buffer: Option<GlBuffer>,
	pub(crate) uv_buffer: Option<GlBuffer>,
	pub(crate) body_index_buffer: GlBuffer,
	pub(crate) outline_buffer: Option<GlBuffer>,
	pub(crate) outline_skin_buffer: Option<GlBuffer>,
	/// 바깥선 껍데기의 꼭짓점 색. (꼭짓점마다 sRGB 3, vertexColor 자리, 바탕색을 섞는 바깥선을 처음 그릴 때 apply_outline_color 가 올린다)
	pub(crate) outline_color_buffer: Cell<Option<GlBuffer>>,
	/// 아직 올리지 않은 껍데기 꼭짓점 색. (배열에 outline_color_data 가 있을 때만, 올리면 None)
	pub(crate) outline_color_source: RefCell<Option<OutlineColorSource>>,
	/// 껍데기 꼭짓점 색을 붙인 버텍스 어레이. (apply_outline_color 가 담는다)
	pub(crate) outline_color_vertex_array_list: RefCell<Vec<GlVertexArray>>,
	/// 바깥선 껍데기의 꼭짓점 깊이 밀기. (꼭짓점마다 월드 길이 1, vertexMaterial 자리의 x, 배열에 outline_depth_data 가 있을 때만)
	pub(crate) outline_depth_buffer: Option<GlBuffer>,
	/// 바깥선 껍데기의 텍스처 좌표. (꼭짓점마다 2, vertexUv 자리의 x, y, 배열에 outline_uv_data 가 있을 때만)
	pub(crate) outline_uv_buffer: Option<GlBuffer>,
	pub(crate) outline_index_buffer: Option<GlBuffer>,
	/// 몸의 모프 타깃 텍스처. (모프 타깃이 없으면 None)
	pub(crate) morph: Option<ToonMorphTexture>,
	/// 바깥선 껍데기의 모프 타깃 텍스처. (같은 꼴, 타깃 차례는 몸과 같다, 없으면 None)
	pub(crate) outline_morph: Option<ToonMorphTexture>,
	/// 모프 타깃 이름. (타깃 차례, get_morph_target_index 가 찾는다)
	pub(crate) morph_target_names: Vec<String>,
	/// 꼴에 morph_weights 를 주지 않은 그리기의 가중치. (타깃 차례, GLB 의 mesh.weights, 고치면 그 뒤 그리기에 걸린다)
	pub(crate) morph_weights: Vec<f32>,
	/// 몸 번호 버퍼의 형식. (UNSIGNED_INT, 스킨 모형의 드로어블은 UNSIGNED_SHORT 일 수 있고, 0 이면 번호 없이 꼭짓점 차례로 그린다)
	pub(crate) body_index_component_type: u32,
	/// 프로브를 고를 경계. (모형 좌표의 가운데와 반지름, 스킨 모형의 드로어블은 모형 전체의 것, None 이면 이 모형의 경계 구)
	pub(crate) probe_bounds: Option<([f64; 3], f64)>,
	/// 스킨 모형의 드로어블인지. (섞어 담은 몸 꼭짓점 버퍼가 없고 꼭짓점은 drawable_input 이 붙인다, 원본의 vertexBuffer 가 null)
	pub(crate) is_skinned_drawable: bool,
	/// 드로어블의 꼭짓점 입력. (자동 인스턴싱의 묶음 자리, 보통 모형이면 None)
	pub(crate) drawable_input: Option<DrawableInput>,
	/// 모형 파일의 꼭짓점 색을 가졌는지. (Lit 과 Unlit 이 재질 키워드 vertexColor 로 받는다)
	pub(crate) has_vertex_color: bool,
	/// 스킨 모형의 지금 자세의 관절 행렬이 거울인지. (is_mirrored_mesh)
	pub(crate) is_pose_mirrored: bool,
}

//==============================================================================
/// 모형의 모프 타깃 텍스처. (원본 mesh.morph 와 mesh.outlineMorph 의 { texture, textureWidth, rowsPerTarget, firstVertex, vertexCount, targetCount })
/// - SkinnedModel::build_morph_texel_data 의 꼴이다. (RGBA32F, 가까운 텍셀, 높이는 rows_per_target x 2 x target_count)
/// - 델타가 든 꼭짓점 범위(first_vertex 부터 vertex_count 개)만 담는다. 셰이더(TOON_MORPH_GLSL)가 그 밖의 꼭짓점은 건너뛴다.
///
/// # 예제
/// 모형의 모프 텍스처 크기 보기
/// ```rust,no_run
/// use vanilla::ToonMesh;
///
/// fn describe_morph(mesh: &ToonMesh) {
/// 	if let Some(morph) = mesh.get_morph() {
/// 		println!("{} targets, vertices {}..{}, {} x {}", morph.target_count, morph.first_vertex, morph.first_vertex + morph.vertex_count, morph.texture_width, morph.rows_per_target * 2 * morph.target_count);
/// 	}
/// }
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub struct ToonMorphTexture {
	/// 실수 텍스처.
	pub texture: GlTexture,
	/// 텍스처 너비. (꼭짓점 수를 1 ~ 2048 로 자른 값)
	pub texture_width: usize,
	/// 타깃 하나의 위치(또는 노멀) 블록의 행 수.
	pub rows_per_target: usize,
	/// 델타가 든 첫 꼭짓점.
	pub first_vertex: usize,
	/// 델타가 든 꼭짓점 수.
	pub vertex_count: usize,
	/// 올린 타깃 수. (TOON_MAXIMUM_MORPH_TARGETS 까지)
	pub target_count: usize,
}

impl ToonMesh {
	//==============================================================================
	/// 뼈대로 움직이는 모형인지.
	///
	/// # 돌려줌
	/// 뼈대(skin_data)가 있으면 true.
	//==============================================================================
	pub fn is_skinned(&self) -> bool {
		self.is_skinned
	}

	//==============================================================================
	/// 텍스처 좌표가 있는지.
	///
	/// # 돌려줌
	/// 꼭짓점마다 UV 가 있으면 true.
	//==============================================================================
	pub fn has_uv(&self) -> bool {
		self.has_uv
	}

	//==============================================================================
	/// 경계 구. (모형 좌표의 가운데와 반지름, 뼈대 모형은 쉬는 자세의 1.5 배)
	///
	/// # 돌려줌
	/// (모형 좌표의 가운데 [x, y, z], 반지름)
	//==============================================================================
	pub fn get_bounding_sphere(&self) -> ([f64; 3], f64) {
		(self.bounding_center, self.bounding_radius)
	}

	//==============================================================================
	/// 몸과 바깥선 껍데기의 꼭짓점 번호 수.
	///
	/// # 돌려줌
	/// (몸의 꼭짓점 번호 수, 바깥선 껍데기의 꼭짓점 번호 수)
	//==============================================================================
	pub fn get_index_counts(&self) -> (usize, usize) {
		(self.body_index_count as usize, self.outline_index_count as usize)
	}

	//==============================================================================
	/// 바깥선 껍데기가 있는지.
	///
	/// # 돌려줌
	/// 바깥선 껍데기가 있으면 true.
	//==============================================================================
	pub fn has_outline(&self) -> bool {
		self.outline_vertex_array.is_some()
	}

	//==============================================================================
	/// 모프 타깃 이름. (원본 mesh.morphTargetNames, 타깃 차례, 모프 타깃이 없으면 빈 것)
	///
	/// # 돌려줌
	/// 타깃 차례의 이름. (TOON_MAXIMUM_MORPH_TARGETS 개까지)
	//==============================================================================
	pub fn get_morph_target_names(&self) -> &[String] {
		&self.morph_target_names
	}

	//==============================================================================
	/// 모형의 기본 모프 가중치. (원본 mesh.morphWeights, 꼴에 morph_weights 를 주지 않은 그리기가 쓴다, 처음은 GLB 의 mesh.weights)
	///
	/// # 돌려줌
	/// 타깃 차례의 가중치.
	//==============================================================================
	pub fn get_morph_weights(&self) -> &[f32] {
		&self.morph_weights
	}

	//==============================================================================
	/// 모형의 기본 모프 가중치 고치기. (원본 mesh.morphWeights 칸 쓰기, 고치면 그 뒤 그리기에 걸린다)
	///
	/// # 돌려줌
	/// 타깃 차례의 가중치. (고칠 수 있는 것)
	///
	/// # 예제
	/// 이름으로 찾은 타깃의 기본 가중치를 1 로
	/// ```rust,no_run
	/// use vanilla::{ToonMesh, ToonRenderer};
	///
	/// fn smile(renderer: &ToonRenderer, mesh: &mut ToonMesh) {
	/// 	if let Some(target_index) = renderer.get_morph_target_index(mesh, "happy") {
	/// 		mesh.get_morph_weights_mut()[target_index] = 1.0;
	/// 	}
	/// }
	/// ```
	//==============================================================================
	pub fn get_morph_weights_mut(&mut self) -> &mut [f32] {
		&mut self.morph_weights
	}

	//==============================================================================
	/// 몸의 모프 타깃 텍스처. (원본 mesh.morph)
	///
	/// # 돌려줌
	/// 모프 타깃 텍스처. (모프 타깃이 없거나 텍스처를 올리지 못했으면 None)
	//==============================================================================
	pub fn get_morph(&self) -> Option<&ToonMorphTexture> {
		self.morph.as_ref()
	}

	//==============================================================================
	/// 바깥선 껍데기의 모프 타깃 텍스처. (원본 mesh.outlineMorph)
	///
	/// # 돌려줌
	/// 모프 타깃 텍스처. (껍데기나 껍데기 모프 타깃이 없으면 None)
	//==============================================================================
	pub fn get_outline_morph(&self) -> Option<&ToonMorphTexture> {
		self.outline_morph.as_ref()
	}

	//==============================================================================
	/// 몸의 버텍스 어레이와 번호 수. (화면 공간 바깥선이 같은 모형을 한 번 더 그릴 때)
	//==============================================================================
	pub(crate) fn get_body(&self) -> (GlVertexArray, i32) {
		(self.body_vertex_array, self.body_index_count)
	}

	//==============================================================================
	/// 인스턴스 버퍼. (행렬 16, 틴트 4 씩)
	//==============================================================================
	pub(crate) fn get_instance_buffer(&self) -> GlBuffer {
		self.instance_buffer
	}

	//==============================================================================
	/// 모형 번호 반환. (지을 때마다 새 번호, 그림자 캐시가 드리우개의 모형을 견준다)
	//==============================================================================
	pub(crate) fn get_mesh_id(&self) -> u64 {
		self.mesh_id
	}
}

//==============================================================================
/// 영구 인스턴스 버퍼. (create_instance_buffer 의 결과, 모형마다 함께 묶은 버텍스 어레이를 처음 그릴 때 지어 둔다)
///
/// # 예제
/// 나무 아홉 그루의 행렬과 틴트를 한 번 올리기
/// ```rust,no_run
/// use vanilla::{Matrix4, ToonBufferUsage, ToonDrawOptions, ToonMesh, ToonRenderer};
///
/// fn draw_trees(gl: &vanilla::GlContext, renderer: &mut ToonRenderer, mesh: &ToonMesh, view_projection_matrix: &Matrix4) -> Result<(), String> {
/// 	let instance_layout = renderer.create_instance_layout(&[("instanceMatrix", 16), ("instanceTint", 4)])?;
/// 	let mut data: Vec<f32> = Vec::new();
/// 	for index in 0..9 {
/// 		let model_matrix = Matrix4::create_translation((index % 3) as f64 - 1.0, 0.0, (index / 3) as f64 - 1.0);
/// 		data.extend_from_slice(model_matrix.get_elements());
/// 		data.extend_from_slice(&[1.0, 1.0 - index as f32 * 0.05, 1.0, 1.0]);
/// 	}
/// 	let instance_buffer = renderer.create_instance_buffer(gl, &instance_layout, &data, ToonBufferUsage::Static)?;
/// 	renderer.begin_frame(gl, view_projection_matrix);
/// 	renderer.draw_mesh_instance_buffer(gl, mesh, &instance_buffer, instance_buffer.get_instance_count(), ToonDrawOptions::default());
/// 	renderer.end_frame(gl);
/// 	renderer.delete_instance_buffer(gl, instance_buffer);
/// 	Ok(())
/// }
/// ```
//==============================================================================
pub struct ToonInstanceBuffer {
	pub(crate) layout: InstanceLayout3D,
	pub(crate) buffer: GlBuffer,
	pub(crate) float_count: Cell<usize>,
	pub(crate) vertex_array_list: RefCell<Vec<(u64, GlVertexArray, Option<GlVertexArray>)>>,
	pub(crate) id: u64,
	pub(crate) generation: Cell<u64>,
	pub(crate) bounds: Cell<Option<ToonInstanceBounds>>,
	pub(crate) data: RefCell<Option<Vec<f32>>>,
	/// 행렬 조각이 읽는 유니폼 값. (vec4 를 이어 담은 수, 꼴에 조각이 있을 때만, 없으면 빈 것)
	pub(crate) uniform_values: Vec<f32>,
	/// 점광을 고를 칸들. (엔진의 뿌리기만 적는다, None 이면 버퍼 전체를 물체 하나로 보고 고른다)
	pub(crate) point_light_cells: Option<PointLightCells>,
	/// 점광을 고를 구역들. (set_instance_buffer_point_light_cell_size 를 부른 버퍼만)
	pub(crate) instance_point_light_cells: RefCell<Option<InstancePointLightCells>>,
	/// 칸마다 고른 점광 번호의 버퍼들. (CellPointLights::apply 가 짓는다)
	pub(crate) point_light_lists: RefCell<Vec<CellPointLights>>,
}

// 인스턴스 버퍼마다 다른 번호를 주는 셈. (그림자 캐시가 버퍼를 알아본다, 지우고 다시 지은 것이 같은 주소에 와도 다르게 본다)
static NEXT_INSTANCE_BUFFER_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

//==============================================================================
/// 인스턴스 버퍼 전체의 경계. (꼴에 행렬이 있을 때만, 자리들의 상자 가운데와 가장 먼 자리까지의 거리, 가장 큰 크기, 원본 bounds)
/// - 어느 모형으로 그려도 쓰도록 모형의 경계 구는 그릴 때 더한다. (read_instance_buffer_sphere)
///
/// # 예제
/// 경계 값 만들기
/// ```rust
/// use vanilla::ToonInstanceBounds;
///
/// let bounds = ToonInstanceBounds { center: [0.0, 1.0, 0.0], radius: 5.0, scale: 2.0 };
/// assert_eq!(bounds.radius, 5.0);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]

pub struct ToonInstanceBounds {
	/// 자리들의 상자 가운데.
	pub center: [f64; 3],
	/// 가운데에서 가장 먼 자리까지의 거리.
	pub radius: f64,
	/// 인스턴스 행렬의 가장 큰 크기.
	pub scale: f64,
}

//==============================================================================
/// 인스턴스 꼴에서 모형 행렬이 시작하는 자리. (원본 readInstanceMatrixOffset, 행렬이 없으면 0)
//==============================================================================
pub(crate) fn read_instance_matrix_offset(instance_layout: &InstanceLayout3D) -> usize {
	instance_layout.get_attributes().iter().find(|attribute| attribute.name == TOON_INSTANCE_MATRIX_NAME).map_or(0, |attribute| attribute.offset)
}

//==============================================================================
/// 인스턴스 버퍼 전체의 경계 셈. (원본 readInstanceBounds)
///
/// # 인자
/// - `instance_layout`: 버퍼의 인스턴스 꼴.
/// - `data`: 꼴의 수 개수씩 인스턴스를 이어 담은 수.
///
/// # 돌려줌
/// 경계. 행렬이 없거나 인스턴스가 없으면 None.
//==============================================================================
fn read_instance_bounds(instance_layout: &InstanceLayout3D, data: &[f32]) -> Option<ToonInstanceBounds> {
	if !instance_layout.has_matrix() {
		return None;
	}
	let float_count = instance_layout.get_float_count();
	let instance_count = data.len() / float_count.max(1);
	if instance_count == 0 {
		return None;
	}
	let matrix_offset = read_instance_matrix_offset(instance_layout);
	let mut minimum = [f64::INFINITY; 3];
	let mut maximum = [f64::NEG_INFINITY; 3];
	let mut scale = 0.0f64;
	for instance_index in 0..instance_count {
		let offset = instance_index * float_count + matrix_offset;
		for axis in 0..3 {
			let value = data[offset + 12 + axis] as f64;
			minimum[axis] = minimum[axis].min(value);
			maximum[axis] = maximum[axis].max(value);
		}
		scale = scale.max(read_maximum_scale_of(&data[offset..offset + 16]));
	}
	let center = [(minimum[0] + maximum[0]) * 0.5, (minimum[1] + maximum[1]) * 0.5, (minimum[2] + maximum[2]) * 0.5];
	let mut radius = 0.0f64;
	for instance_index in 0..instance_count {
		let offset = instance_index * float_count + matrix_offset;
		radius = radius.max(crate::base::trigonometry::hypot_list(&[data[offset + 12] as f64 - center[0], data[offset + 13] as f64 - center[1], data[offset + 14] as f64 - center[2]]));
	}
	Some(ToonInstanceBounds { center, radius, scale })
}

impl ToonInstanceBuffer {
	//==============================================================================
	/// 인스턴스 꼴 반환.
	///
	/// # 돌려줌
	/// 버퍼의 인스턴스 꼴.
	//==============================================================================
	pub fn get_layout(&self) -> &InstanceLayout3D {
		&self.layout
	}

	//==============================================================================
	/// 담은 수 개수.
	///
	/// # 돌려줌
	/// 담은 수 개수.
	//==============================================================================
	pub fn get_float_count(&self) -> usize {
		self.float_count.get()
	}

	//==============================================================================
	/// 담은 인스턴스 수. (수 개수를 꼴의 수 개수로 나눈 것)
	///
	/// # 돌려줌
	/// 담은 인스턴스 수.
	//==============================================================================
	pub fn get_instance_count(&self) -> usize {
		self.float_count.get() / self.layout.get_float_count().max(1)
	}

	//==============================================================================
	/// 버퍼 번호. (버퍼마다 다르다, 그림자 캐시가 버퍼를 알아본다)
	///
	/// # 돌려줌
	/// 버퍼 번호.
	//==============================================================================
	pub fn get_id(&self) -> u64 {
		self.id
	}

	//==============================================================================
	/// 고친 횟수. (update_instance_buffer 와 update_instance_buffer_range 마다 1 씩 는다, 그림자 캐시가 버퍼 바뀜을 안다)
	///
	/// # 돌려줌
	/// 고친 횟수.
	//==============================================================================
	pub fn get_generation(&self) -> u64 {
		self.generation.get()
	}

	//==============================================================================
	/// 버퍼 전체의 경계. (꼴에 행렬이 있을 때만)
	///
	/// # 돌려줌
	/// 경계. 행렬이 없거나 인스턴스가 없으면 None.
	//==============================================================================
	pub fn get_bounds(&self) -> Option<ToonInstanceBounds> {
		self.bounds.get()
	}

	//==============================================================================
	/// 경계를 다시 셀 사본. (꼴에 행렬이 있을 때만, 고치지 않는다)
	///
	/// # 돌려줌
	/// 수 사본. 행렬이 없으면 None.
	//==============================================================================
	pub fn get_data(&self) -> Option<std::cell::Ref<'_, [f32]>> {
		std::cell::Ref::filter_map(self.data.borrow(), |data| data.as_deref()).ok()
	}

	//==============================================================================
	/// 모형과 함께 묶은 버텍스 어레이. (몸, 바깥선, 처음 부를 때 지어 담아 둔다, 그리는 길이 모두 이것을 같이 쓰고 다시 올리지 않는다)
	//==============================================================================
	pub(crate) fn read_vertex_arrays(&self, gl: &crate::GlContext, mesh: &ToonMesh) -> Option<(GlVertexArray, Option<GlVertexArray>)> {
		if let Some((_, body_vertex_array, outline_vertex_array)) = self.vertex_array_list.borrow().iter().find(|entry| entry.0 == mesh.mesh_id) {
			return Some((*body_vertex_array, *outline_vertex_array));
		}
		let (body_vertex_array, outline_vertex_array) = Renderer3D::create_mesh_vertex_arrays(gl, mesh, |vertex_input| Renderer3D::add_layout_attributes(vertex_input, &self.layout, self.buffer))?;
		self.vertex_array_list.borrow_mut().push((mesh.mesh_id, body_vertex_array, outline_vertex_array));
		Some((body_vertex_array, outline_vertex_array))
	}
}

//==============================================================================
/// 텍스처를 지을 때의 꼴. (밉맵, 되풀이, 고르게 읽기, 이방성)
/// - 이방성(anisotropy)은 이 텍스처의 이방성이다. (2 ~ 16, 기본 0 걸지 않음, 밉맵을 짓고 고르게 읽는 텍스처만, 바닥과 길처럼 비스듬히 보는 텍스처에 준다)
///   기기 한도로 자르고, 품질 항목 TextureAnisotropy 가 0(텍스처마다)이면 이 값을, 1(끔)이나 2 ~ 16 이면 품질 값을 쓴다.
///
/// # 예제
/// 2x2 매트캡을 밉맵 없이 가장자리 붙임으로 짓기
/// ```rust,no_run
/// use vanilla::core::graphic::GlTexture;
/// use vanilla::{ToonRenderer, ToonTextureOptions};
///
/// fn create_matcap_texture(gl: &vanilla::GlContext, renderer: &ToonRenderer) -> Result<GlTexture, String> {
/// 	let pixels = [60, 60, 70, 255, 255, 255, 255, 255, 60, 60, 70, 255, 160, 160, 180, 255];
/// 	renderer.create_texture(gl, 2, 2, &pixels, ToonTextureOptions { is_mipmapped: false, is_repeated: false, ..ToonTextureOptions::default() })
/// }
/// ```
///
/// 바닥 텍스처에 이방성 8 주기
/// ```rust,no_run
/// use vanilla::core::graphic::GlTexture;
/// use vanilla::{ToonRenderer, ToonTextureOptions};
///
/// fn create_floor_texture(gl: &vanilla::GlContext, renderer: &ToonRenderer, pixels: &[u8]) -> Result<GlTexture, String> {
/// 	renderer.create_texture(gl, 256, 256, pixels, ToonTextureOptions { anisotropy: 8, ..ToonTextureOptions::default() })
/// }
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToonTextureOptions {
	/// 밉맵을 지을지. (기본 true)
	pub is_mipmapped: bool,
	/// 되풀이할지. (기본 true, false 면 가장자리 붙임)
	pub is_repeated: bool,
	/// 고르게 읽을지. (기본 true, false 면 가까운 화소)
	pub is_filtered: bool,
	/// 색인지. (기본 true 면 색, false 면 노멀이나 마스크 같은 자료, 선형 색 공간에서만 가른다: 색은 SRGB8_ALPHA8, 자료는 RGBA8, 감마 색 공간은 늘 RGBA)
	pub is_color_data: bool,
	/// 이 텍스처의 이방성. (기본 0 걸지 않음, 2 ~ 16 이 흔하다, 1 이하는 걸지 않음, 기기 한도로 자른다, 원본 options.anisotropy)
	pub anisotropy: i32,
	/// 밉 단계를 화면 크기만큼만 나눠 올릴지. (기본 false, 밉맵 텍스처만, TextureStreaming, 원본 options.isStreamed)
	pub is_streamed: bool,
}

impl Default for ToonTextureOptions {
	//==============================================================================
	/// 기본값. (원본의 기본 꼴과 같다)
	//==============================================================================
	fn default() -> Self {
		ToonTextureOptions { is_mipmapped: true, is_repeated: true, is_filtered: true, is_color_data: true, anisotropy: 0, is_streamed: false }
	}
}

//==============================================================================
/// 묶인 버텍스 어레이의 삼각형 범위 그리기. (번호의 형식대로, 형식이 0 이면 번호 없이 꼭짓점 차례로, 렌더러의 그리기와 선의 판이 같이 쓴다, 원본 drawTriangleRange)
/// - instance_count 가 0 이면 보통 그리기다.
//==============================================================================
pub(crate) fn draw_triangle_range(gl: &crate::GlContext, component_type: u32, start: usize, count: usize, instance_count: i32) {
	unsafe {
		if component_type == 0 {
			if instance_count > 0 {
				crate::core::glstatecache::draw_arrays_instanced(gl, glow::TRIANGLES, start as i32, count as i32, instance_count);
			}
			else {
				crate::core::glstatecache::draw_arrays(gl, glow::TRIANGLES, start as i32, count as i32);
			}
			return;
		}
		let byte_offset = (start * if component_type == glow::UNSIGNED_SHORT { 2 } else { 4 }) as i32;
		if instance_count > 0 {
			crate::core::glstatecache::draw_elements_instanced(gl, glow::TRIANGLES, count as i32, component_type, byte_offset, instance_count);
		}
		else {
			crate::core::glstatecache::draw_elements(gl, glow::TRIANGLES, count as i32, component_type, byte_offset);
		}
	}
}

//==============================================================================
/// 모형과 인스턴스 버퍼를 함께 묶은 몸 버텍스 어레이 짓기. (원본 createMeshInstanceVertexArray, 20 float 걸음의 행렬과 틴트 칸, 선의 판 묶음 자리가 쓴다)
//==============================================================================
pub(crate) fn create_mesh_instance_vertex_array(gl: &crate::GlContext, mesh: &ToonMesh, buffer: GlBuffer) -> Option<GlVertexArray> {
	let mut vertex_input = VertexInputBuilder::new();
	Renderer3D::add_mesh_body_attributes(&mut vertex_input, mesh);
	Renderer3D::add_instance_attributes(&mut vertex_input, buffer);
	gl.create_device_vertex_input(&vertex_input.get_descriptor()).ok()
}

//==============================================================================
/// 모프 타깃이 꼭짓점을 옮길 수 있는 가장 긴 길이. (타깃마다 가장 긴 위치 델타의 합, 가중치를 1 까지로 보고 경계 구에 더한다, 타깃이 없으면 0)
//==============================================================================
fn read_morph_extent(morph_targets: &[MorphTarget]) -> f64 {
	let mut extent = 0.0;
	for morph_target in morph_targets {
		let position_deltas = &morph_target.position_deltas;
		let mut longest_square: f64 = 0.0;
		let mut index = 0;
		while index + 2 < position_deltas.len() {
			longest_square = longest_square.max(position_deltas[index] * position_deltas[index] + position_deltas[index + 1] * position_deltas[index + 1] + position_deltas[index + 2] * position_deltas[index + 2]);
			index += 3;
		}
		extent += longest_square.sqrt();
	}
	extent
}

//==============================================================================
/// u32 배열을 바이트로 본다. (번호 버퍼 업로드용)
//==============================================================================
pub(crate) fn index_slice_to_bytes(values: &[u32]) -> &[u8] {
	unsafe {
		std::slice::from_raw_parts(values.as_ptr() as *const u8, std::mem::size_of_val(values))
	}
}

//==============================================================================
/// 아직 올리지 않은 바깥선 껍데기의 꼭짓점 색. (pack_outline_colors 가 짓는다)
//==============================================================================
pub(crate) struct OutlineColorSource {
	/// 껍데기 점 수.
	vertex_count: usize,
	/// 묶음마다 sRGB 색 셋. (vertex_count_list 가 None 이면 점마다 셋)
	colors: Vec<f32>,
	/// 묶음마다 점 수. (점마다 색을 그대로 담았으면 None)
	vertex_count_list: Option<Vec<u32>>,
}

//==============================================================================
/// 바깥선 껍데기의 꼭짓점 색을 올리기 전까지 들고 있을 꼴로 줄이기. (안쪽용, 원본 packOutlineColors)
/// - 부품 색은 껍데기 하나의 모든 점에 같아서, 같은 색이 이어진 묶음마다 색 하나와 점 수로 담는다. (묶음마다 16 바이트)
/// - 점마다 색이 달라 묶음이 더 크면 색을 그대로 베낀다. (점마다 12 바이트, vertex_count_list 는 None)
/// - `outline_color_data`: 껍데기 점마다 sRGB 색 셋.
//==============================================================================
fn pack_outline_colors(outline_color_data: &[f32]) -> OutlineColorSource {
	let vertex_count = outline_color_data.len() / 3;
	let run_count = if vertex_count == 0 {
		0
	}
	else {
		1 + outline_color_data.chunks_exact(3).zip(outline_color_data[3..].chunks_exact(3)).filter(|(color, next_color)| color != next_color).count()
	};
	if run_count * 4 >= vertex_count * 3 {
		return OutlineColorSource { vertex_count, colors: outline_color_data.to_vec(), vertex_count_list: None };
	}
	let mut colors: Vec<f32> = Vec::with_capacity(run_count * 3);
	let mut vertex_count_list: Vec<u32> = Vec::with_capacity(run_count);
	for color in outline_color_data.chunks_exact(3) {
		if vertex_count_list.is_empty() || colors[colors.len() - 3..] != *color {
			colors.extend_from_slice(color);
			vertex_count_list.push(0);
		}
		if let Some(run_vertex_count) = vertex_count_list.last_mut() {
			*run_vertex_count += 1;
		}
	}
	OutlineColorSource { vertex_count, colors, vertex_count_list: Some(vertex_count_list) }
}

//==============================================================================
/// 줄여 둔 껍데기 꼭짓점 색을 점마다 셋으로 풀기. (안쪽용, pack_outline_colors 에 준 값과 같다, 원본 unpackOutlineColors)
//==============================================================================
fn unpack_outline_colors(outline_color_source: &OutlineColorSource) -> Cow<'_, [f32]> {
	let Some(vertex_count_list) = &outline_color_source.vertex_count_list else {
		return Cow::Borrowed(&outline_color_source.colors);
	};
	let mut outline_color_data: Vec<f32> = Vec::with_capacity(outline_color_source.vertex_count * 3);
	for (color, run_vertex_count) in outline_color_source.colors.chunks_exact(3).zip(vertex_count_list.iter()) {
		for _ in 0..*run_vertex_count {
			outline_color_data.extend_from_slice(color);
		}
	}
	Cow::Owned(outline_color_data)
}

//==============================================================================
/// UV 꼭짓점 배열 짓기. (2 번 UV 가 없으면 점마다 UV 2, 있으면 UV 와 2 번 UV 를 섞어 4, 셰이더의 vertexUv 는 vec4 라 2 개만 올리면 zw 는 (0, 1))
///
/// # 인자
/// - `uv_data`: UV. (점마다 2)
/// - `uv1_data`: 2 번 UV. (점마다 2, 없으면 None)
/// - `vertex_count`: 점 수.
///
/// # 돌려줌
/// 점마다 2 나 4.
//==============================================================================
pub fn read_uv_data(uv_data: &[f32], uv1_data: Option<&[f32]>, vertex_count: usize) -> Vec<f32> {
	match uv1_data {
		None => {
			uv_data[..vertex_count * 2].to_vec()
		}
		Some(uv1_data) => {
			let mut data = vec![0.0f32; vertex_count * 4];
			for vertex_index in 0..vertex_count {
				data[vertex_index * 4] = uv_data[vertex_index * 2];
				data[vertex_index * 4 + 1] = uv_data[vertex_index * 2 + 1];
				data[vertex_index * 4 + 2] = uv1_data[vertex_index * 2];
				data[vertex_index * 4 + 3] = uv1_data[vertex_index * 2 + 1];
			}
			data
		}
	}
}

//==============================================================================
/// 껍데기 꼭짓점 배열 짓기. (점마다 바탕 자리 3 과 미는 쪽 3, 미는 쪽은 사본 자리 - 바탕 자리)
/// - 바탕 자리가 없거나 길이가 다르면(GLB 에 지어 둔 껍데기) 사본 자리를 바탕으로 두고 미는 쪽은 0 이다. (굵기 배를 걸지 않는다)
///
/// # 인자
/// - `outline_vertex_data`: 지은 굵기로 민 사본 자리. (3 씩)
/// - `outline_base_data`: 밀기 전 바탕 자리. (3 씩, 길이가 다르면 사본 자리를 바탕으로 둔다)
///
/// # 돌려줌
/// 점마다 6 개.
//==============================================================================
pub fn read_outline_vertex_data(outline_vertex_data: &[f32], outline_base_data: &[f32]) -> Vec<f32> {
	let point_count = outline_vertex_data.len() / 3;
	let has_base = outline_base_data.len() == outline_vertex_data.len();
	let mut data = vec![0.0f32; point_count * 6];
	for point_index in 0..point_count {
		for axis in 0..3 {
			let outline_value = outline_vertex_data[point_index * 3 + axis];
			let base_value = if has_base { outline_base_data[point_index * 3 + axis] } else { outline_value };
			data[point_index * 6 + axis] = base_value;
			data[point_index * 6 + 3 + axis] = outline_value - base_value;
		}
	}
	data
}

//==============================================================================
/// 행렬의 가장 큰 크기. (세 축 길이 가운데 큰 것, 원본 readMaximumScale 의 Math.hypot 과 같은 hypot_list)
//==============================================================================
pub(crate) fn read_maximum_scale(matrix: &Matrix4) -> f64 {
	read_maximum_scale_of(&matrix.elements)
}

//==============================================================================
/// 행렬 수 16 개의 가장 큰 크기. (원본 readMaximumScale)
//==============================================================================
pub(crate) fn read_maximum_scale_of(elements: &[f32]) -> f64 {
	let elements: Vec<f64> = elements[..16].iter().map(|&element| element as f64).collect();
	let scale_x = crate::base::trigonometry::hypot_list(&[elements[0], elements[1], elements[2]]);
	let scale_y = crate::base::trigonometry::hypot_list(&[elements[4], elements[5], elements[6]]);
	let scale_z = crate::base::trigonometry::hypot_list(&[elements[8], elements[9], elements[10]]);
	scale_x.max(scale_y).max(scale_z)
}

//==============================================================================
/// 모형을 인스턴스 버퍼로 그릴 때의 월드 경계 구. (버퍼의 경계에 모형의 경계 구를 가장 큰 크기로 더한 것, 걸러도 빠지는 화소가 없다, 원본 readInstanceBufferSphere)
///
/// # 인자
/// - `mesh`: create_mesh 의 결과.
/// - `instance_buffer`: create_instance_buffer 의 결과.
///
/// # 돌려줌
/// [x, y, z, 반지름]. 꼴에 행렬이 없어 경계를 모르면 None.
//==============================================================================
pub fn read_instance_buffer_sphere(mesh: &ToonMesh, instance_buffer: &ToonInstanceBuffer) -> Option<[f64; 4]> {
	let bounds = instance_buffer.bounds.get()?;
	let (center, bounding_radius) = mesh.get_bounding_sphere();
	let mesh_reach = crate::base::trigonometry::hypot_list(&center) + bounding_radius;
	Some([bounds.center[0], bounds.center[1], bounds.center[2], bounds.radius + bounds.scale * mesh_reach])
}

/// 재질 블록의 바인딩 자리. (원본 MATERIAL_BLOCK_BINDING, 셰이딩 모형의 재질 값 블록, 툰은 ToonDrawMaterial)
pub(crate) const MATERIAL_BLOCK_BINDING: u32 = 0;
/// 재질 블록의 vec4 칸 수. (원본 MATERIAL_BLOCK_ROW_COUNT)
/// - 블록을 늘릴 때는 셰이더 블록 끝(hairHighlightSettings 뒤)에 vec4 칸을 더하고 이 값을 그만큼 올린 뒤 셰이딩 모형의 재질 값 쓰기(툰은 write_material_block_values)에 그 칸을 쓴다.
///   (std140 에서 vec4 는 채움이 없어 float 자리가 칸 x 4 그대로다, 빈 칸 47 과 75 는 다음 판을 위해 비워 둔다, 시험은 크기를 링크한 프로그램에서 읽는다)
pub(crate) const MATERIAL_BLOCK_ROW_COUNT: usize = 19;
/// 재질 블록의 float 수. (원본 MATERIAL_BLOCK_FLOAT_COUNT)
pub(crate) const MATERIAL_BLOCK_FLOAT_COUNT: usize = MATERIAL_BLOCK_ROW_COUNT * 4;
/// 블록 갈래마다 기억할 블록 수. (넘으면 오래 안 쓴 블록 하나를 내보내고 그 버퍼에 새 값을 buffer_sub_data 로 쓴다, 갈래를 통째 지우지 않는다)
const MATERIAL_BLOCK_LIMIT: usize = 1024;
/// 장면 빛 올리기에서 기여를 없앨 점광 갈래: 점광 고리. (원본 LIGHT_UPLOAD_NO_POINT_LIGHTS, 점광 수를 0 으로 올린다)
pub(crate) const LIGHT_UPLOAD_NO_POINT_LIGHTS: u32 = 1;
/// 스포트라이트. (원본 LIGHT_UPLOAD_NO_POINT_SPOT, 방향과 원뿔을 올리지 않는다)
pub(crate) const LIGHT_UPLOAD_NO_POINT_SPOT: u32 = 2;
/// 거리 줄어듦. (원본 LIGHT_UPLOAD_NO_POINT_DECAY, 줄어듦 지수를 0 으로 올린다)
pub(crate) const LIGHT_UPLOAD_NO_POINT_DECAY: u32 = 4;
/// 반지름. (원본 LIGHT_UPLOAD_NO_POINT_RANGE, 반지름을 0 으로 올린다)
pub(crate) const LIGHT_UPLOAD_NO_POINT_RANGE: u32 = 8;

//==============================================================================
/// 직접까지 구운 해와 채움 빛의 색을 0 으로 올리기. (원본 clearBakedLightUniforms, 구운 것을 받는 그리기가 같은 빛을 실시간으로 또 더하지 않게, upload_light_environment 뒤에 부른다)
/// - 점광은 그리기마다의 빛 목록(pointLightCulledMask)에서 뺀다. baked_light_mask 가 0 이면 아무것도 하지 않는다.
//==============================================================================
pub(crate) fn clear_baked_light_uniforms(gl: &crate::GlContext, program: &ShaderProgram, baked_light_mask: u32) {
	for (bit, name) in [(BAKED_SUN_BIT, "sunColor"), (BAKED_FILL_BIT, "fillColor")] {
		if baked_light_mask & bit != 0 {
			unsafe {
				gl.uniform_3_f64(program.get_uniform_location(gl, name).as_ref(), 0.0, 0.0, 0.0);
			}
		}
	}
}

//==============================================================================
/// 장면 빛 올리기. (원본 uploadLightEnvironment, 해, 반구 바탕빛, 채움 빛, 점광과 스포트라이트를 지금 쓰는 프로그램의 유니폼으로, 점광 자리는 렌더 원점을 뺀 값)
/// - Renderer3D 와 SkinnedModelRenderer 가 같이 쓴다. (같은 이름의 유니폼, 셰이더가 쓰지 않는 것은 자리가 없어 넘어간다)
/// - removed_point_parts 는 품질 덜기로 셰이더에서 뺀 점광 갈래를, 그 갈래를 지우지 않은 프로그램에서도 기여가 없게 올린다. (LIGHT_UPLOAD_NO_POINT_*)
///
/// # 인자
/// - `gl`: GL 컨텍스트.
/// - `program`: 올릴 프로그램. (use_program 한 것)
/// - `light_environment`: 장면 빛.
/// - `render_origin`: 렌더 원점. (카메라 상대가 아니면 0)
/// - `removed_point_parts`: 뺄 점광 갈래. (LIGHT_UPLOAD_NO_POINT_* 의 합, 없으면 0)
//==============================================================================
pub(crate) fn upload_light_environment(gl: &crate::GlContext, program: &ShaderProgram, light_environment: &LightEnvironment, render_origin: [f64; 3], removed_point_parts: u32) {
	let sun_direction = light_environment.get_sun_direction();
	let sun_color = light_environment.get_sun_color();
	let sky_color = light_environment.get_sky_color();
	let ground_color = light_environment.get_ground_color();
	let (fill_direction, fill_color) = light_environment.get_fill_light();
	unsafe {
		gl.uniform_3_f64(program.get_uniform_location(gl, "sunDirection").as_ref(), sun_direction[0], sun_direction[1], sun_direction[2]);
		gl.uniform_3_f64(program.get_uniform_location(gl, "sunColor").as_ref(), sun_color[0], sun_color[1], sun_color[2]);
		gl.uniform_3_f64(program.get_uniform_location(gl, "skyColor").as_ref(), sky_color[0], sky_color[1], sky_color[2]);
		gl.uniform_3_f64(program.get_uniform_location(gl, "groundColor").as_ref(), ground_color[0], ground_color[1], ground_color[2]);
		gl.uniform_3_f64(program.get_uniform_location(gl, "fillDirection").as_ref(), fill_direction[0], fill_direction[1], fill_direction[2]);
		gl.uniform_3_f64(program.get_uniform_location(gl, "fillColor").as_ref(), fill_color[0], fill_color[1], fill_color[2]);
	}
	upload_point_lights(gl, program, light_environment.get_point_lights(), None, light_environment.get_point_light_count(), render_origin, removed_point_parts);
}

//==============================================================================
/// 점광 유니폼 여덟 칸 올리기. (원본 uploadPointLights, 장면의 앞 점광이나, 점광이 많은 장면에서 이 그리기에 고른 점광)
///
/// # 인자
/// - `gl`: GL 컨텍스트.
/// - `program`: 올릴 프로그램. (use_program 한 것)
/// - `point_lights`: 장면의 점광 목록.
/// - `placed_indices`: 자리마다 놓을 점광의 번호. (-1 은 빈 자리, None 이면 자리와 번호가 같다)
/// - `point_light_count`: 올릴 자리 수.
/// - `render_origin`: 렌더 원점.
/// - `removed_point_parts`: 뺄 점광 갈래. (LIGHT_UPLOAD_NO_POINT_* 의 합, 없으면 0)
//==============================================================================
pub(crate) fn upload_point_lights(gl: &crate::GlContext, program: &ShaderProgram, point_lights: &[ToonPointLight], placed_indices: Option<&[i32; LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS]>, point_light_count: usize, render_origin: [f64; 3], removed_point_parts: u32) {
	let mut position_values = [0.0f32; LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS * 4];
	let mut color_values = [0.0f32; LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS * 3];
	let mut shape_values = [0.0f32; LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS * 3];
	let mut spot_values = [0.0f32; LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS * 4];
	let mut cone_values = [0.0f32; LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS * 2];
	let is_range_removed = removed_point_parts & LIGHT_UPLOAD_NO_POINT_RANGE != 0;
	let is_decay_removed = removed_point_parts & LIGHT_UPLOAD_NO_POINT_DECAY != 0;
	let is_spot_removed = removed_point_parts & LIGHT_UPLOAD_NO_POINT_SPOT != 0;
	for light_index in 0..point_light_count.min(LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS) {
		let point_light_index = placed_indices.map_or(Some(light_index), |placed_indices| usize::try_from(placed_indices[light_index]).ok());
		let Some(point_light) = point_light_index.and_then(|point_light_index| point_lights.get(point_light_index)) else {
			continue;
		};
		position_values[light_index * 4..light_index * 4 + 4].copy_from_slice(&[(point_light.position[0] - render_origin[0]) as f32, (point_light.position[1] - render_origin[1]) as f32, (point_light.position[2] - render_origin[2]) as f32, if is_range_removed { 0.0 } else { point_light.range as f32 }]);
		color_values[light_index * 3..light_index * 3 + 3].copy_from_slice(&[(point_light.color[0] * point_light.intensity) as f32, (point_light.color[1] * point_light.intensity) as f32, (point_light.color[2] * point_light.intensity) as f32]);
		shape_values[light_index * 3..light_index * 3 + 3].copy_from_slice(&[if is_decay_removed { 0.0 } else { point_light.decay as f32 }, point_light.range_exponent as f32, point_light.wrap as f32]);
		if let Some(direction) = point_light.direction.filter(|_| !is_spot_removed) {
			let (cone_scale, cone_offset) = read_spot_cone(point_light.inner_cone_angle, point_light.outer_cone_angle);
			spot_values[light_index * 4..light_index * 4 + 4].copy_from_slice(&[(direction[0]) as f32, (direction[1]) as f32, (direction[2]) as f32, 1.0]);
			cone_values[light_index * 2..light_index * 2 + 2].copy_from_slice(&[cone_scale as f32, cone_offset as f32]);
		}
	}
	let uploaded_point_light_count = if removed_point_parts & LIGHT_UPLOAD_NO_POINT_LIGHTS != 0 { 0 } else { point_light_count as i32 };
	unsafe {
		gl.uniform_1_i32(program.get_uniform_location(gl, "pointLightCount").as_ref(), uploaded_point_light_count);
		gl.uniform_4_f32_slice(program.get_uniform_location(gl, "pointLightPositions").as_ref(), &position_values);
		gl.uniform_3_f32_slice(program.get_uniform_location(gl, "pointLightColors").as_ref(), &color_values);
		gl.uniform_3_f32_slice(program.get_uniform_location(gl, "pointLightShapes").as_ref(), &shape_values);
		gl.uniform_4_f32_slice(program.get_uniform_location(gl, "pointLightSpots").as_ref(), &spot_values);
		gl.uniform_2_f32_slice(program.get_uniform_location(gl, "pointLightCones").as_ref(), &cone_values);
	}
}

/// 다음에 지을 유니폼 블록의 번호. (렌더러가 여럿이어도 겹치지 않아, 번호가 같으면 같은 렌더러의 같은 값이다)
static NEXT_BLOCK_SERIAL: AtomicU64 = AtomicU64::new(1);

//==============================================================================
/// 유니폼 블록 하나. (값이 같은 블록은 하나, serial 은 지을 때마다 새로 주는 번호라 내보낸 자리에 새 값이 와도 같지 않다)
//==============================================================================
pub(crate) struct UniformBlock {
	pub(crate) buffer: GlBuffer,
	pub(crate) bits: Vec<u32>,
	pub(crate) hash: u32,
	pub(crate) serial: u64,
	pub(crate) is_used: bool,
}

//==============================================================================
/// 블록 갈래. (원본 createBlockCache, 같은 꼴의 유니폼 블록을 값으로 하나씩 기억하는 칸)
//==============================================================================
pub(crate) struct BlockCache {
	pub(crate) binding: u32,
	/// 이번에 쓴 값. (read_uniform_block 이 해시로 찾는다)
	pub(crate) values: Vec<f32>,
	pub(crate) table: HandleTable<u32, Vec<usize>>,
	/// 지은 차례. (내보낼 것을 고르는 고리)
	pub(crate) blocks: Vec<UniformBlock>,
	pub(crate) hand: usize,
	/// 묶었다고 아는 블록의 serial. (같으면 bind_buffer_base 를 건너뛴다)
	pub(crate) bound_serial: u64,
}

impl BlockCache {
	//==============================================================================
	/// 새로 만든다.
	//==============================================================================
	pub(crate) fn new(binding: u32, float_count: usize) -> BlockCache {
		BlockCache { binding, values: vec![0.0; float_count], table: HandleTable::default(), blocks: Vec::new(), hand: 0, bound_serial: 0 }
	}
}

//==============================================================================
/// f32 목록을 비트로 보기. (베끼지 않는다)
//==============================================================================
fn read_float_bits(values: &[f32]) -> &[u32] {
	// SAFETY: f32 와 u32 는 크기와 맞춤이 같고 어느 비트나 u32 의 값이다.
	unsafe { std::slice::from_raw_parts(values.as_ptr().cast(), values.len()) }
}

//==============================================================================
/// 값이 같은 블록 찾기. (원본 readUniformBlock, 없으면 지어 올린다, MATERIAL_BLOCK_LIMIT 에 닿으면 오래 안 쓴 블록 하나를 내보내고 그 버퍼에 새 값을 쓴다)
/// - 내보낼 블록은 시계 꼴(second chance)로 고른다. 지은 차례의 고리를 돌며 쓴 표시(bind_block)가 있으면 지우고 넘어가고, 없으면 그것을 내보낸다.
///
/// # 돌려줌
/// block_cache.blocks 의 자리.
//==============================================================================
pub(crate) fn read_uniform_block(gl: &crate::GlContext, block_cache: &mut BlockCache) -> usize {
	let bits = read_float_bits(&block_cache.values);
	let hash = read_block_hash(bits);
	if let Some(index_list) = block_cache.table.get(&hash) {
		for &block_index in index_list {
			if block_cache.blocks[block_index].bits == bits {
				return block_index;
			}
		}
	}
	let bits = bits.to_vec();
	let serial = NEXT_BLOCK_SERIAL.fetch_add(1, Ordering::Relaxed);
	let block_index;
	if block_cache.blocks.len() >= MATERIAL_BLOCK_LIMIT {
		let mut hand = block_cache.hand;
		loop {
			if block_cache.blocks[hand].is_used {
				block_cache.blocks[hand].is_used = false;
				hand = (hand + 1) % block_cache.blocks.len();
				continue;
			}
			break;
		}
		let victim_hash = block_cache.blocks[hand].hash;
		if let Some(index_list) = block_cache.table.get_mut(&victim_hash) {
			index_list.retain(|&index| index != hand);
			if index_list.is_empty() {
				block_cache.table.remove(&victim_hash);
			}
		}
		if block_cache.bound_serial == block_cache.blocks[hand].serial {
			block_cache.bound_serial = 0;
		}
		let buffer = block_cache.blocks[hand].buffer;
		#[cfg(test)]
		crate::graphics3d::toon::toonrenderer::count_upload(1);
		gl.write_device_buffer(buffer, 0, float_slice_to_bytes(&block_cache.values), false);
		block_cache.blocks[hand] = UniformBlock { buffer, bits, hash, serial, is_used: true };
		block_cache.hand = (hand + 1) % block_cache.blocks.len();
		block_index = hand;
	}
	else {
		let buffer = match gl.create_device_buffer(&BufferDescriptor::new_filled("MaterialBlock", BufferKind::Uniform, BufferUpdate::Rarely, float_slice_to_bytes(&block_cache.values))) {
			Ok(buffer) => {
				buffer
			}
			Err(_) => {
				// 버퍼를 지을 수 없으면 마지막 블록을 그대로 쓴다. (그릴 수는 있다)
				return block_cache.blocks.len().saturating_sub(1);
			}
		};
		#[cfg(test)]
		crate::graphics3d::toon::toonrenderer::count_upload(1);
		block_cache.blocks.push(UniformBlock { buffer, bits, hash, serial, is_used: true });
		block_index = block_cache.blocks.len() - 1;
	}
	block_cache.table.entry(hash).or_default().push(block_index);
	block_index
}

//==============================================================================
/// 블록 묶기. (원본 bindBlock, 그 바인딩 자리에 이미 묶였으면 건너뛴다)
//==============================================================================
pub(crate) fn bind_block(gl: &crate::GlContext, block_cache: &mut BlockCache, block_index: usize) {
	let block = &mut block_cache.blocks[block_index];
	block.is_used = true; // 내보낼 블록 고르기의 쓴 표시. (read_uniform_block)
	if block.serial != block_cache.bound_serial {
		#[cfg(test)]
		crate::graphics3d::toon::toonrenderer::count_upload(2);
		gl.set_device_uniform_buffer(block_cache.binding, block.buffer, None);
		block_cache.bound_serial = block.serial;
	}
}

//==============================================================================
/// 블록 갈래 비우기. (원본 clearBlockCache, 모든 블록 버퍼를 지운다)
//==============================================================================
pub(crate) fn clear_block_cache(gl: &crate::GlContext, block_cache: &mut BlockCache) {
	for block in block_cache.blocks.drain(..) {
		gl.delete_device_buffer(block.buffer);
	}
	block_cache.table.clear();
	block_cache.bound_serial = 0;
}

//==============================================================================
/// 그리기가 물체별 빛 목록에 쓸 경계. (원본 DRAW_BOUNDS_*, 부르는 쪽이 정하고 그리기가 읽자마자 모름으로 되돌린다)
/// - 원본은 인스턴스 그리기와 묶음 그리기가 같은 칸(#instanceData)에 행렬을 담는다. 툰 렌더러는 칸이 둘(instance_data, batch_data)이라 갈래도 둘이다.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DrawBounds {
	/// 모름. (모든 점광을 돈다, 원본 DRAW_BOUNDS_UNKNOWN)
	Unknown,
	/// 모형의 경계 구를 모형 행렬로 옮긴 것. (원본 DRAW_BOUNDS_MODEL)
	Model,
	/// 인스턴스 올리기 칸의 앞 instance_count 개 행렬마다 모형의 경계 구. (원본 DRAW_BOUNDS_INSTANCE_DATA)
	InstanceData,
	/// 묶음 칸의 앞 instance_count 개 행렬마다 모형의 경계 구. (원본 DRAW_BOUNDS_INSTANCE_DATA)
	BatchData,
	/// 영구 인스턴스 버퍼 전체의 경계 구. (read_instance_buffer_sphere, 꼴에 행렬이 없으면 모름, 원본 DRAW_BOUNDS_INSTANCE_BUFFER)
	InstanceBuffer,
}
/// 물체별 빛 목록이 빛을 거를 때 반지름과 경계 구 반지름의 합에 곱할 여유. (float32 로 셈한 화소 자리의 오차를 덮는다, 원본 POINT_LIGHT_CULL_SCALE)
const POINT_LIGHT_CULL_SCALE: f64 = 1.001;
/// 더할 여유. (월드 단위, 원본 POINT_LIGHT_CULL_MARGIN)
const POINT_LIGHT_CULL_MARGIN: f64 = 0.001;

//==============================================================================
/// 모형 좌표의 경계 구를 아핀 행렬로 옮기기. (원본 writeTransformedSphere, 가운데는 행렬로, 반지름은 가장 큰 크기를 곱한다, 화면 거르기와 같은 셈)
///
/// # 인자
/// - `center`: 모형 좌표의 가운데.
/// - `radius`: 모형 좌표의 반지름.
/// - `elements`: 행렬의 수를 담은 배열. (열 우선 16 개, 맨 아래 줄은 읽지 않는다)
///
/// # 돌려줌
/// [x, y, z, 반지름].
//==============================================================================
pub(crate) fn read_transformed_sphere(center: [f64; 3], radius: f64, elements: &[f32]) -> [f64; 4] {
	let element = |index: usize| elements[index] as f64;
	[
		element(0) * center[0] + element(4) * center[1] + element(8) * center[2] + element(12),
		element(1) * center[0] + element(5) * center[1] + element(9) * center[2] + element(13),
		element(2) * center[0] + element(6) * center[1] + element(10) * center[2] + element(14),
		radius * read_maximum_scale_of(elements),
	]
}

//==============================================================================
/// 물체별 빛 목록에 쓸 점광 자리. (원본 #cullLightEnvironment, #cullLightVersion, #cullLightOrigin, #cullLightBits, #cullLightValues)
//==============================================================================
pub(crate) struct PointLightCullCache {
	/// 점광 자리를 담은 장면 빛 번호와 판 번호.
	light_environment_key: (u32, u64),
	/// 반지름이 있어 거를 수 있는 점광의 비트.
	cullable_bits: u32,
	/// 점광마다 [x, y, z, 반지름]. (반지름이 있는 빛만 채운다, 자리는 origin 에서 잰 것)
	values: [f64; LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS * 4],
	/// 점광 자리를 잰 렌더 원점. (원본 #cullLightOrigin)
	origin: [f64; 3],
}

impl PointLightCullCache {
	//==============================================================================
	/// 새로 만든다. (아무 장면 빛도 담지 않은 채로)
	//==============================================================================
	fn new() -> PointLightCullCache {
		PointLightCullCache { light_environment_key: (0, u64::MAX), cullable_bits: 0, values: [0.0; LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS * 4], origin: [0.0; 3] }
	}

	//==============================================================================
	/// 반지름이 있어 거를 수 있는 점광의 비트. (장면 빛이나 그 판이 바뀌었으면 점광 자리를 다시 담는다)
	//==============================================================================
	fn read_cullable_bits(&mut self, light_environment: &LightEnvironment, render_origin: [f64; 3]) -> u32 {
		let light_environment_key = (light_environment.get_id(), light_environment.get_version());
		if self.light_environment_key != light_environment_key || self.origin != render_origin {
			self.origin = render_origin;
			let mut bits = 0;
			for (light_index, point_light) in light_environment.get_point_lights().iter().take(light_environment.get_point_light_count()).enumerate() {
				if point_light.range > 0.0 {
					bits |= 1 << light_index;
					self.values[light_index * 4] = point_light.position[0] - render_origin[0];
					self.values[light_index * 4 + 1] = point_light.position[1] - render_origin[1];
					self.values[light_index * 4 + 2] = point_light.position[2] - render_origin[2];
					self.values[light_index * 4 + 3] = point_light.range;
				}
			}
			self.light_environment_key = light_environment_key;
			self.cullable_bits = bits;
		}
		self.cullable_bits
	}

	//==============================================================================
	/// 경계 구 하나에 반지름이 닿지 않는 점광의 비트. (원본 readSphereCulledMask, candidate_mask 가운데에서만 본다)
	///
	/// # 인자
	/// - `sphere`: [x, y, z, 반지름].
	/// - `candidate_mask`: 아직 걸러질 수 있는 비트.
	///
	/// # 돌려줌
	/// candidate_mask 가운데 이 구에 닿지 않는 비트.
	//==============================================================================
	fn read_sphere_culled_mask(&self, sphere: &[f64; 4], candidate_mask: u32) -> u32 {
		let mut culled_mask = 0;
		for light_index in 0..LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS {
			let bit = 1 << light_index;
			if candidate_mask & bit == 0 || self.cullable_bits & bit == 0 {
				continue;
			}
			let offset = light_index * 4;
			let reach = (self.values[offset + 3] + sphere[3]) * POINT_LIGHT_CULL_SCALE + POINT_LIGHT_CULL_MARGIN;
			let delta_x = self.values[offset] - sphere[0];
			let delta_y = self.values[offset + 1] - sphere[1];
			let delta_z = self.values[offset + 2] - sphere[2];
			if delta_x * delta_x + delta_y * delta_y + delta_z * delta_z >= reach * reach {
				culled_mask |= bit;
			}
		}
		culled_mask
	}
}

//==============================================================================
/// 스포트라이트 원뿔의 각 감쇠 배와 덧셈. (glTF KHR_lights_punctual, 각 감쇠는 clamp(cos 각 x 배 + 덧셈, 0, 1) 의 제곱)
//==============================================================================
pub(crate) fn read_spot_cone(inner_cone_angle: f64, outer_cone_angle: f64) -> (f64, f64) {
	let outer_cosine = outer_cone_angle.cos();
	let cone_scale = 1.0 / (inner_cone_angle.min(outer_cone_angle).cos() - outer_cosine).max(0.001);
	(cone_scale, -outer_cosine * cone_scale)
}

//==============================================================================
/// 꼭짓점 배열의 경계 구. (자리 셋씩, 가운데는 상자의 가운데)
//==============================================================================
fn read_bounding_sphere(positions: &[f32], stride: usize) -> ([f64; 3], f64) {
	let mut minimum = [f64::MAX; 3];
	let mut maximum = [f64::MIN; 3];
	for point in positions.chunks(stride) {
		if point.len() < 3 {
			continue;
		}
		for axis in 0..3 {
			minimum[axis] = minimum[axis].min(point[axis] as f64);
			maximum[axis] = maximum[axis].max(point[axis] as f64);
		}
	}
	if minimum[0] > maximum[0] {
		return ([0.0; 3], 0.0);
	}
	let center = [(minimum[0] + maximum[0]) * 0.5, (minimum[1] + maximum[1]) * 0.5, (minimum[2] + maximum[2]) * 0.5];
	// 원본처럼 double 로 빼고 Math.hypot 으로 잰다.
	let mut radius: f64 = 0.0;
	for point in positions.chunks(stride) {
		if point.len() < 3 {
			continue;
		}
		let delta = [point[0] as f64 - center[0], point[1] as f64 - center[1], point[2] as f64 - center[2]];
		radius = radius.max(crate::base::trigonometry::hypot_list(&delta));
	}
	(center, radius)
}

//==============================================================================
/// RGBA 텍스처 올리기. (create_texture 와 흰 텍스처가 함께 쓴다, 선형 색 공간의 색 텍스처는 SRGB8_ALPHA8)
//==============================================================================
pub(crate) fn upload_texture(gl: &crate::GlContext, width: u32, height: u32, pixels: &[u8], options: ToonTextureOptions, color_space: ColorSpace) -> Result<GlTexture, String> {
	let byte_count = width as usize * height as usize * 4;
	if width == 0 || height == 0 || pixels.len() < byte_count {
		return Err(format!("텍스처 바이트가 모자란다: {} x {} 에 {} 바이트", width, height, pixels.len()));
	}
	let descriptor = create_texture_descriptor([width, height], options, color_space);
	create_on_unit(gl, TEXTURE_UPLOAD_UNIT, || {
		let texture = gl.create_device_texture(&TextureDescriptor { initial_data: Some(TextureData { format: descriptor.format, image_list: &[&pixels[..byte_count]] }), ..descriptor })?;
		if options.is_mipmapped {
			gl.generate_device_texture_mipmap(texture);
		}
		Ok(texture)
	})
}

//==============================================================================
/// 텍스처를 제 유닛에서 짓기. (끝나면 그 유닛을 비우고 유닛 0 을 고른 채 둔다)
///
/// # 인자
/// - `gl`: GL 컨텍스트.
/// - `texture_unit`: 묶을 유닛. (0 부터의 번호)
/// - `create`: 짓는 일.
///
/// # 돌려줌
/// create 가 돌려준 것.
//==============================================================================
pub(crate) fn create_on_unit<R>(gl: &crate::GlContext, texture_unit: u32, create: impl FnOnce() -> R) -> R {
	unsafe {
		crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + texture_unit);
		let result = create();
		crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, None);
		crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
		result
	}
}

//==============================================================================
/// 옵션과 색 공간으로 지을 텍스처 정하기. (처음 바이트 없음)
/// - 선형 색 공간의 색 텍스처는 sRGB 형식으로 올려 GPU 가 선형으로 풀어 읽게 한다. (선형의 자료와 감마 색 공간은 값 그대로)
//==============================================================================
fn create_texture_descriptor(size: [u32; 2], options: ToonTextureOptions, color_space: ColorSpace) -> TextureDescriptor<'static> {
	let format = if color_space == ColorSpace::Linear && options.is_color_data { TextureFormat::Rgba8UnormSrgb } else { TextureFormat::Rgba8Unorm };
	TextureDescriptor {
		level_count: if options.is_mipmapped { read_texture_level_count(size[0], size[1]) } else { 1 },
		usage: TextureUsage { is_sampled: true, is_mipmap_generated: options.is_mipmapped, ..TextureUsage::default() },
		..TextureDescriptor::new_plane("Renderer3D", format, size, create_texture_sampler(options, options.is_mipmapped))
	}
}

//==============================================================================
/// 옵션의 거르기와 감싸기를 담은 샘플러. (품질을 걸기 전)
///
/// # 인자
/// - `options`: 되풀이, 고르게 읽기.
/// - `is_mipmapped`: 밉맵으로 줄여 읽을지.
//==============================================================================
fn create_texture_sampler(options: ToonTextureOptions, is_mipmapped: bool) -> SamplerDescriptor {
	let mipmap = match (is_mipmapped, options.is_filtered) {
		(false, _) => MipmapFilter::None,
		(true, false) => MipmapFilter::Nearest,
		(true, true) => MipmapFilter::Linear,
	};
	SamplerDescriptor::new(options.is_filtered, mipmap, if options.is_repeated { WrapMode::Repeat } else { WrapMode::ClampToEdge })
}

//==============================================================================
/// 압축 텍스처 올리기. (create_compressed_texture 와 ToonTextureFuture 가 같이 쓴다, 밉맵은 파일에 든 단계만)
//==============================================================================
fn upload_compressed_texture(gl: &crate::GlContext, compressed_texture: &CompressedTexture, options: ToonTextureOptions, color_space: ColorSpace) -> Result<GlTexture, String> {
	compressed_texture.check_surface_alpha()?;
	let is_mipmapped = options.is_mipmapped && compressed_texture.get_level_count() > 1;
	create_on_unit(gl, TEXTURE_UPLOAD_UNIT, || compressed_texture.create_texture(gl, color_space == ColorSpace::Linear && options.is_color_data, create_texture_sampler(options, is_mipmapped)))
}

//==============================================================================
/// 올린 압축 텍스처에 품질을 걸고 다시 걸기 목록에 넣기. (단계 수는 파일의 것, 한 단계뿐이면 하지 않는다)
//==============================================================================
fn apply_compressed_texture_quality(gl: &crate::GlContext, texture_quality_tracker: &TextureQualityTracker, texture: GlTexture, compressed_texture: &CompressedTexture, options: ToonTextureOptions) {
	let level_count = compressed_texture.get_level_count() as u32;
	if options.is_mipmapped && level_count > 1 {
		apply_level_texture_quality(gl, texture_quality_tracker, texture, compressed_texture.limit_sampler(create_texture_sampler(options, true)), level_count, options);
	}
}

//==============================================================================
/// 다 올린 밉맵 텍스처에 품질(이방성, 해상도 한계)을 걸고 다시 걸기 목록에 넣기. (create_texture 와 ToonTextureFuture 가 같이 쓴다, 밉맵이 아니면 하지 않는다)
/// - 원본은 올리는 자리에서 건다. 처음 값이면 아무것도 걸지 않아 GL 호출이 같다.
//==============================================================================
fn apply_uploaded_texture_quality(gl: &crate::GlContext, texture_quality_tracker: &TextureQualityTracker, texture: GlTexture, width: u32, height: u32, options: ToonTextureOptions) {
	if !options.is_mipmapped {
		return;
	}
	apply_level_texture_quality(gl, texture_quality_tracker, texture, create_texture_sampler(options, true), read_texture_level_count(width, height), options);
}

//==============================================================================
/// 밉 단계 수를 아는 텍스처에 품질을 걸고 다시 걸기 목록에 넣기. (보통 텍스처와 압축 텍스처가 같이 쓴다, sampler 는 지을 때 건 것)
//==============================================================================
fn apply_level_texture_quality(gl: &crate::GlContext, texture_quality_tracker: &TextureQualityTracker, texture: GlTexture, sampler: SamplerDescriptor, level_count: u32, options: ToonTextureOptions) {
	let requested_anisotropy = crate::graphics3d::texturequality::read_requested_texture_anisotropy(options.is_filtered, options.anisotropy);
	let texture_quality = read_texture_quality();
	let quality_sampler = create_quality_sampler(sampler, requested_anisotropy, level_count, texture_quality.anisotropy_quality, texture_quality.mipmap_limit);
	if quality_sampler != sampler {
		create_on_unit(gl, TEXTURE_UPLOAD_UNIT, || gl.set_device_texture_sampler(texture, &quality_sampler));
	}
	texture_quality_tracker.add(texture, sampler, requested_anisotropy, level_count, texture_quality.change_serial);
}

/// create_texture_async 가 한 프레임에 올리는 바이트의 기본값. (넘는 그림은 줄 띠로 나눠 프레임마다 올린다, 4 MiB 는 1024 x 1024 RGBA 한 장, 원본과 같다)
const TOON_TEXTURE_UPLOAD_BYTES_PER_FRAME: usize = 4 * 1024 * 1024;

//==============================================================================
/// 풀린 텍스처 그림. (데스크탑은 곧은 알파 RGBA 픽셀, 웹은 브라우저가 푼 ImageBitmap, 풀지 않는 압축 텍스처)
//==============================================================================
enum ToonTextureSource {
	Compressed(std::rc::Rc<CompressedTexture>),
	#[cfg(not(target_arch = "wasm32"))]
	Pixels(Vec<u8>),
	#[cfg(target_arch = "wasm32")]
	Bitmap(web_sys::ImageBitmap),
	/// 사파리에서 알파가 있는 그림. (ImageBitmap 은 알파가 작은 텍셀의 색이 뭉개진다, 그림 요소는 띠마다 통째로 다시 풀리므로 나눠 올리지 않는다)
	#[cfg(target_arch = "wasm32")]
	Element(web_sys::HtmlImageElement),
}

//==============================================================================
/// 올리는 중인 텍스처. (줄 띠로 나눠 올릴 때 다음 줄을 기억한다)
//==============================================================================
struct ToonTextureUpload {
	width: u32,
	height: u32,
	source: ToonTextureSource,
	/// 지어 둔 텍스처. (나눠 올리는 첫 띠에서 짓는다)
	texture: Option<GlTexture>,
	/// 다음에 올릴 줄.
	next_row: u32,
}

//==============================================================================
/// 올릴 압축 텍스처 짓기. (풀 것이 없어 바로 올릴 차례다)
//==============================================================================
fn create_compressed_upload(compressed_texture: std::rc::Rc<CompressedTexture>) -> ToonTextureUpload {
	ToonTextureUpload { width: compressed_texture.get_width(), height: compressed_texture.get_height(), source: ToonTextureSource::Compressed(compressed_texture), texture: None, next_row: 0 }
}

/// 웹에서 애셋 주소를 받는 퓨처. (엔진의 공용 받기 fetch_bytes, 바이트와 응답의 content-type)
#[cfg(target_arch = "wasm32")]
type ToonTextureFetchFuture = std::pin::Pin<Box<dyn std::future::Future<Output = Result<(Vec<u8>, Option<String>), String>>>>;

//==============================================================================
/// 맡긴 그림 풀기. (데스크탑은 그림 풀기 일꾼 스레드, 웹은 주소 받기와 createImageBitmap 의 프로미스)
//==============================================================================
enum ToonTextureDecode {
	#[cfg(not(target_arch = "wasm32"))]
	Worker(crate::core::imagedecodepool::ImageDecodeJob),
	#[cfg(target_arch = "wasm32")]
	Fetch(ToonTextureFetchFuture),
	#[cfg(target_arch = "wasm32")]
	Browser(std::pin::Pin<Box<wasm_bindgen_futures::JsFuture>>),
	/// 그림 요소로 풀기. (요소, 그 주소, decode 의 프로미스)
	#[cfg(target_arch = "wasm32")]
	Element(web_sys::HtmlImageElement, String, std::pin::Pin<Box<wasm_bindgen_futures::JsFuture>>),
}

//==============================================================================
/// 비동기로 짓는 텍스처를 기다리는 퓨처. (ToonRenderer::create_texture_async 와 create_texture_async_from_path 가 돌려준다, 원본 createTextureAsync 의 프로미스)
/// - 엔진 작업 안에서 await 한다. 그림 풀기가 끝날 때까지와 나눠 올리는 띠 사이에는 스스로 깨워 다음 프레임에 다시 본다.
/// - GL 은 텍스처를 지을 때 받은 컨텍스트를 약한 참조로 들고 프레임마다 다시 잡는다. (그사이 그래픽이 사라지면 실패로 끝난다)
/// - 다 끝나기 전에 놓으면 나눠 올리던 텍스처는 지운다.
///
/// # 예제
/// 엔진 작업 안에서 그림 파일을 뒤에서 풀어 텍스처로 짓기
/// ```rust,no_run
/// use vanilla::core::graphic::GlTexture;
/// use vanilla::{EngineContext, ToonRenderer, ToonTextureOptions};
///
/// async fn load_base_color(engine_context: &mut EngineContext, renderer: &ToonRenderer) -> Result<GlTexture, String> {
/// 	let bytes = engine_context.with(|engine| engine.request_asset_bytes("examples/assets/atlas/icons.png")).await?;
/// 	let texture_future = engine_context.with_graphic(|_, graphic| renderer.create_texture_async(graphic.get_gl(), bytes.to_vec(), ToonTextureOptions::default()));
/// 	texture_future.ok_or_else(|| String::from("no graphic"))?.await
/// }
/// ```
//==============================================================================
pub struct ToonTextureFuture {
	/// 텍스처를 지을 GL 컨텍스트. (Graphic 이 지은 것의 약한 참조)
	gl_owner: Option<std::rc::Weak<crate::core::glcontext::GlContext>>,
	options: ToonTextureOptions,
	color_space: ColorSpace,
	upload_bytes_per_frame: usize,
	decode: Option<ToonTextureDecode>,
	upload: Option<ToonTextureUpload>,
	/// 이미 정해진 결과. (그 자리에서 끝난 것)
	result: Option<Result<GlTexture, String>>,
	/// 다 올린 밉맵 텍스처를 넣을 품질 다시 걸기 목록. (지은 툰 렌더러의 것)
	texture_quality_tracker: std::rc::Rc<TextureQualityTracker>,
	/// 옵션 is_streamed 를 켠 텍스처를 지을 스트리밍. (지은 툰 렌더러의 것)
	texture_streaming: std::rc::Rc<TextureStreaming>,
}

impl ToonTextureFuture {
	//==============================================================================
	/// 한 프레임에 올릴 바이트 정하기. (원본 createTextureAsync 의 uploadBytesPerFrame, 기다리기 전에 부른다)
	///
	/// # 인자
	/// - `upload_bytes_per_frame`: 한 프레임에 올릴 바이트. (기본 4194304 곧 4 MiB, 0 이나 usize::MAX 면 나누지 않는다)
	///
	/// # 돌려줌
	/// 바꾼 퓨처.
	///
	/// # 예제
	/// 256 KiB 씩 나눠 올리기
	/// ```rust,no_run
	/// use vanilla::{GlContext, ToonRenderer, ToonTextureFuture, ToonTextureOptions};
	///
	/// fn start_upload(gl: &GlContext, renderer: &ToonRenderer, bytes: Vec<u8>) -> ToonTextureFuture {
	/// 	renderer.create_texture_async(gl, bytes, ToonTextureOptions::default()).with_upload_bytes_per_frame(256 * 1024)
	/// }
	/// ```
	//==============================================================================
	pub fn with_upload_bytes_per_frame(mut self, upload_bytes_per_frame: usize) -> ToonTextureFuture {
		self.upload_bytes_per_frame = upload_bytes_per_frame;
		self
	}

	//==============================================================================
	/// 풀기가 끝났는지 보기. (끝났으면 올릴 그림, 실패면 까닭, 아직이면 Pending)
	//==============================================================================
	fn poll_decode(&mut self, context: &mut std::task::Context<'_>) -> std::task::Poll<Result<ToonTextureUpload, String>> {
		let Some(decode) = self.decode.as_mut() else {
			return std::task::Poll::Ready(Err(String::from("ToonTextureFuture: 이미 끝난 퓨처를 다시 기다렸다")));
		};
		match decode {
			#[cfg(not(target_arch = "wasm32"))]
			ToonTextureDecode::Worker(image_decode_job) => {
				if image_decode_job.has_worker() && !image_decode_job.is_finished() {
					context.waker().wake_by_ref();
					return std::task::Poll::Pending;
				}
				let (_, result) = image_decode_job.take_result();
				self.decode = None;
				std::task::Poll::Ready(result.map(|(width, height, pixels)| ToonTextureUpload { width, height, source: ToonTextureSource::Pixels(pixels), texture: None, next_row: 0 }))
			}
			#[cfg(target_arch = "wasm32")]
			ToonTextureDecode::Fetch(fetch_future) => {
				let fetch_result = match std::future::Future::poll(fetch_future.as_mut(), context) {
					std::task::Poll::Pending => {
						return std::task::Poll::Pending;
					}
					std::task::Poll::Ready(fetch_result) => {
						fetch_result
					}
				};
				self.decode = None;
				// 압축 텍스처는 풀 것이 없다.
				if let Ok((bytes, _)) = &fetch_result {
					if CompressedTexture::is_compressed_texture_bytes(bytes) {
						return std::task::Poll::Ready(CompressedTexture::create_from_bytes(bytes).map(create_compressed_upload));
					}
				}
				// 받은 바이트는 바이트 길과 같이 브라우저에 풀기를 맡긴다.
				match fetch_result.and_then(|(bytes, _)| start_browser_decode(&bytes)) {
					Ok(decode) => {
						self.decode = Some(decode);
						self.poll_decode(context)
					}
					Err(error_message) => {
						std::task::Poll::Ready(Err(error_message))
					}
				}
			}
			#[cfg(target_arch = "wasm32")]
			ToonTextureDecode::Element(image_element, address, decode_future) => {
				let decode_result = match std::future::Future::poll(decode_future.as_mut(), context) {
					std::task::Poll::Pending => {
						return std::task::Poll::Pending;
					}
					std::task::Poll::Ready(decode_result) => {
						decode_result
					}
				};
				let _ = web_sys::Url::revoke_object_url(address);
				let image_element = image_element.clone();
				self.decode = None;
				std::task::Poll::Ready(match decode_result {
					Ok(_) => {
						Ok(ToonTextureUpload { width: image_element.natural_width(), height: image_element.natural_height(), source: ToonTextureSource::Element(image_element), texture: None, next_row: 0 })
					}
					Err(_) => {
						Err(String::from("ToonTextureFuture: 그림을 풀지 못했다"))
					}
				})
			}
			#[cfg(target_arch = "wasm32")]
			ToonTextureDecode::Browser(bitmap_future) => {
				let bitmap_result = match std::future::Future::poll(bitmap_future.as_mut(), context) {
					std::task::Poll::Pending => {
						return std::task::Poll::Pending;
					}
					std::task::Poll::Ready(bitmap_result) => {
						bitmap_result
					}
				};
				self.decode = None;
				let bitmap = bitmap_result.ok().and_then(|value| wasm_bindgen::JsCast::dyn_into::<web_sys::ImageBitmap>(value).ok());
				std::task::Poll::Ready(match bitmap {
					Some(bitmap) => {
						Ok(ToonTextureUpload { width: bitmap.width(), height: bitmap.height(), source: ToonTextureSource::Bitmap(bitmap), texture: None, next_row: 0 })
					}
					None => {
						Err(String::from("ToonTextureFuture: 그림을 풀지 못했다"))
					}
				})
			}
		}
	}
}

//==============================================================================
/// 띠 하나 올리기. (첫 띠에서 텍스처를 짓고 자리를 잡는다, 마지막 띠 뒤에 밉맵을 짓는다)
///
/// # 돌려줌
/// 다 올렸으면 true.
//==============================================================================
fn upload_texture_band(gl: &crate::GlContext, upload: &mut ToonTextureUpload, band_row_count: u32, options: ToonTextureOptions, color_space: ColorSpace) -> Result<bool, String> {
	let row_start = upload.next_row;
	let row_count = band_row_count.min(upload.height - row_start);
	let descriptor = create_texture_descriptor([upload.width, upload.height], options, color_space);
	let region = TextureRegion { level: 0, layer: 0, origin: [0, row_start], size: [upload.width, row_count] };
	create_on_unit(gl, TEXTURE_UPLOAD_UNIT, || {
		let texture = match upload.texture {
			Some(texture) => {
				texture
			}
			None => {
				let texture = gl.create_device_texture(&descriptor)?;
				upload.texture = Some(texture);
				texture
			}
		};
		match &upload.source {
			// 압축 텍스처는 나누지 않는다. (poll 이 upload_texture_whole 로 보낸다)
			ToonTextureSource::Compressed(_) => {
				return Err(String::from("ToonTextureFuture: 압축 텍스처는 띠로 나눠 올리지 않는다"));
			}
			#[cfg(target_arch = "wasm32")]
			ToonTextureSource::Element(_) => {
				return Err(String::from("ToonTextureFuture: 그림 요소는 띠로 나눠 올리지 않는다"));
			}
			#[cfg(not(target_arch = "wasm32"))]
			ToonTextureSource::Pixels(pixels) => {
				let row_bytes = upload.width as usize * 4;
				let band_pixels = &pixels[row_start as usize * row_bytes..(row_start + row_count) as usize * row_bytes];
				gl.write_device_texture(texture, &region, descriptor.format, band_pixels, row_bytes);
			}
			#[cfg(target_arch = "wasm32")]
			ToonTextureSource::Bitmap(bitmap) => {
				gl.write_device_texture_from_image_bitmap(texture, &region, descriptor.format, bitmap);
			}
		}
		upload.next_row = row_start + row_count;
		let is_finished = upload.next_row >= upload.height;
		if is_finished && options.is_mipmapped {
			gl.generate_device_texture_mipmap(texture);
		}
		Ok(is_finished)
	})
}

//==============================================================================
/// 한 번에 올리기. (나누지 않는 그림, 데스크탑은 create_texture 와 같은 upload_texture)
//==============================================================================
fn upload_texture_whole(gl: &crate::GlContext, upload: &ToonTextureUpload, options: ToonTextureOptions, color_space: ColorSpace) -> Result<GlTexture, String> {
	match &upload.source {
		ToonTextureSource::Compressed(compressed_texture) => {
			upload_compressed_texture(gl, compressed_texture, options, color_space)
		}
		#[cfg(not(target_arch = "wasm32"))]
		ToonTextureSource::Pixels(pixels) => {
			upload_texture(gl, upload.width, upload.height, pixels, options, color_space)
		}
		#[cfg(target_arch = "wasm32")]
		ToonTextureSource::Bitmap(bitmap) => {
			create_on_unit(gl, TEXTURE_UPLOAD_UNIT, || {
				let texture = gl.create_device_texture_from_image_bitmap(&create_texture_descriptor([upload.width, upload.height], options, color_space), bitmap)?;
				if options.is_mipmapped {
					gl.generate_device_texture_mipmap(texture);
				}
				Ok(texture)
			})
		}
		#[cfg(target_arch = "wasm32")]
		ToonTextureSource::Element(image_element) => {
			create_on_unit(gl, TEXTURE_UPLOAD_UNIT, || {
				let texture = gl.create_device_texture_from_image_element(&create_texture_descriptor([upload.width, upload.height], options, color_space), image_element)?;
				if options.is_mipmapped {
					gl.generate_device_texture_mipmap(texture);
				}
				Ok(texture)
			})
		}
	}
}

//==============================================================================
/// 풀린 그림을 스트리밍 텍스처로 짓기. (작아서 나눌 것이 없으면 None, 웹의 ImageBitmap 은 잠깐 올려 GPU 에서 되읽는다)
//==============================================================================
fn create_streamed_texture(gl: &crate::GlContext, texture_streaming: &TextureStreaming, upload: &ToonTextureUpload, options: ToonTextureOptions, color_space: ColorSpace) -> Result<Option<GlTexture>, String> {
	match &upload.source {
		ToonTextureSource::Compressed(compressed_texture) => {
			texture_streaming.create_compressed_texture(gl, compressed_texture, options, color_space)
		}
		#[cfg(not(target_arch = "wasm32"))]
		ToonTextureSource::Pixels(pixels) => {
			texture_streaming.create_texture(gl, upload.width, upload.height, pixels, options, color_space)
		}
		#[cfg(target_arch = "wasm32")]
		ToonTextureSource::Bitmap(_) | ToonTextureSource::Element(_) => {
			let plain_options = ToonTextureOptions { is_mipmapped: false, is_color_data: false, is_streamed: false, ..options };
			let texture = upload_texture_whole(gl, upload, plain_options, ColorSpace::Gamma)?;
			let pixels = crate::core::imagetexturecache::read_texture_pixels(gl, texture, upload.width, upload.height);
			gl.delete_device_texture(texture);
			let pixels = pixels.ok_or_else(|| String::from("ToonTextureFuture: 그림의 픽셀을 되읽지 못했다"))?;
			texture_streaming.create_texture(gl, upload.width, upload.height, &pixels, options, color_space)
		}
	}
}

//==============================================================================
/// 브라우저에 그림 풀기 맡기기. (웹, createImageBitmap, 곧은 알파 색이 뭉개지는 사파리에서 알파가 있는 그림만 그림 요소, 원본 decodeStraightImage)
//==============================================================================
#[cfg(target_arch = "wasm32")]
fn start_browser_decode(bytes: &[u8]) -> Result<ToonTextureDecode, String> {
	if !crate::core::browsergraphiclimit::is_straight_bitmap_unreliable(bytes) {
		return start_browser_bitmap_decode(bytes).map(ToonTextureDecode::Browser);
	}
	let byte_array = js_sys::Uint8Array::from(bytes);
	let blob = web_sys::Blob::new_with_u8_array_sequence(&js_sys::Array::of1(&byte_array)).map_err(|_| String::from("ToonRenderer: Blob 을 짓지 못했다"))?;
	let address = web_sys::Url::create_object_url_with_blob(&blob).map_err(|_| String::from("ToonRenderer: 그림 주소를 짓지 못했다"))?;
	let image_element = web_sys::HtmlImageElement::new().map_err(|_| String::from("ToonRenderer: 그림 요소를 짓지 못했다"))?;
	image_element.set_src(&address);
	let decode_future = Box::pin(wasm_bindgen_futures::JsFuture::from(image_element.decode()));
	Ok(ToonTextureDecode::Element(image_element, address, decode_future))
}

//==============================================================================
/// createImageBitmap 부르기. (Blob, premultiplyAlpha none, colorSpaceConversion none, 방향은 기본값 from-image)
//==============================================================================
#[cfg(target_arch = "wasm32")]
fn start_browser_bitmap_decode(bytes: &[u8]) -> Result<std::pin::Pin<Box<wasm_bindgen_futures::JsFuture>>, String> {
	let byte_array = js_sys::Uint8Array::from(bytes);
	let blob = web_sys::Blob::new_with_u8_array_sequence(&js_sys::Array::of1(&byte_array)).map_err(|_| String::from("ToonRenderer: Blob 을 짓지 못했다"))?;
	let bitmap_options = web_sys::ImageBitmapOptions::new();
	bitmap_options.set_premultiply_alpha(web_sys::PremultiplyAlpha::None);
	bitmap_options.set_color_space_conversion(web_sys::ColorSpaceConversion::None);
	let window = web_sys::window().ok_or_else(|| String::from("ToonRenderer: window 가 없다"))?;
	let promise = window.create_image_bitmap_with_blob_and_image_bitmap_options(&blob, &bitmap_options).map_err(|_| String::from("ToonRenderer: createImageBitmap 을 부르지 못했다"))?;
	Ok(Box::pin(wasm_bindgen_futures::JsFuture::from(promise)))
}

impl std::future::Future for ToonTextureFuture {
	type Output = Result<GlTexture, String>;

	//==============================================================================
	/// 풀기와 올리기 보기. (풀리면 그 프레임에 첫 띠를 올리고, 나머지 띠는 프레임마다 하나씩, 다 올리면 텍스처)
	//==============================================================================
	fn poll(self: std::pin::Pin<&mut ToonTextureFuture>, context: &mut std::task::Context<'_>) -> std::task::Poll<Result<GlTexture, String>> {
		let this = self.get_mut();
		if let Some(result) = this.result.take() {
			return std::task::Poll::Ready(result);
		}
		if this.upload.is_none() {
			match this.poll_decode(context) {
				std::task::Poll::Pending => {
					return std::task::Poll::Pending;
				}
				std::task::Poll::Ready(Err(error_message)) => {
					return std::task::Poll::Ready(Err(error_message));
				}
				std::task::Poll::Ready(Ok(upload)) => {
					this.upload = Some(upload);
				}
			}
		}
		let Some(gl_owner) = this.gl_owner.as_ref().and_then(|gl_owner| gl_owner.upgrade()) else {
			this.upload = None;
			return std::task::Poll::Ready(Err(String::from("ToonTextureFuture: 텍스처를 지을 GL 컨텍스트가 사라졌다")));
		};
		let gl: &crate::core::glcontext::GlContext = &gl_owner;
		let Some(upload) = this.upload.as_mut() else {
			return std::task::Poll::Ready(Err(String::from("ToonTextureFuture: 올릴 그림이 없다")));
		};
		let byte_count = upload.width as usize * upload.height as usize * 4;
		if upload.width == 0 || upload.height == 0 {
			this.upload = None;
			return std::task::Poll::Ready(Err(String::from("ToonTextureFuture: 그림 크기가 0 이다")));
		}
		if this.options.is_streamed && this.options.is_mipmapped {
			match create_streamed_texture(gl, &this.texture_streaming, upload, this.options, this.color_space) {
				Ok(None) => {}
				result => {
					this.close_upload();
					return std::task::Poll::Ready(result.and_then(|texture| texture.ok_or_else(|| String::from("ToonTextureFuture: 텍스처가 없다"))));
				}
			}
		}
		#[cfg(target_arch = "wasm32")]
		let is_whole_only = matches!(upload.source, ToonTextureSource::Compressed(_) | ToonTextureSource::Element(_));
		#[cfg(not(target_arch = "wasm32"))]
		let is_whole_only = matches!(upload.source, ToonTextureSource::Compressed(_));
		let is_split = !this.options.is_streamed && !is_whole_only && this.upload_bytes_per_frame > 0 && this.upload_bytes_per_frame != usize::MAX && byte_count > this.upload_bytes_per_frame;
		if !is_split {
			let result = upload_texture_whole(gl, upload, this.options, this.color_space);
			if let Ok(texture) = result {
				match &upload.source {
					ToonTextureSource::Compressed(compressed_texture) => {
						apply_compressed_texture_quality(gl, &this.texture_quality_tracker, texture, compressed_texture, this.options);
					}
					_ => {
						apply_uploaded_texture_quality(gl, &this.texture_quality_tracker, texture, upload.width, upload.height, this.options);
					}
				}
			}
			this.close_upload();
			return std::task::Poll::Ready(result);
		}
		let band_row_count = (this.upload_bytes_per_frame / (upload.width as usize * 4)).max(1).min(u32::MAX as usize) as u32;
		match upload_texture_band(gl, upload, band_row_count, this.options, this.color_space) {
			Ok(true) => {
				let texture = upload.texture.take();
				if let Some(texture) = texture {
					apply_uploaded_texture_quality(gl, &this.texture_quality_tracker, texture, upload.width, upload.height, this.options);
				}
				this.close_upload();
				std::task::Poll::Ready(texture.ok_or_else(|| String::from("ToonTextureFuture: 텍스처가 없다")))
			}
			Ok(false) => {
				context.waker().wake_by_ref();
				std::task::Poll::Pending
			}
			Err(error_message) => {
				this.delete_pending_texture();
				std::task::Poll::Ready(Err(error_message))
			}
		}
	}
}

impl ToonTextureFuture {
	//==============================================================================
	/// 올린 그림 놓기. (웹은 ImageBitmap 을 닫는다)
	//==============================================================================
	fn close_upload(&mut self) {
		if let Some(upload) = self.upload.take() {
			#[cfg(target_arch = "wasm32")]
			{
				if let ToonTextureSource::Bitmap(bitmap) = &upload.source {
					bitmap.close();
				}
			}
			let _ = upload;
		}
	}

	//==============================================================================
	/// 나눠 올리던 텍스처 지우기. (다 올리기 전에 놓거나 실패했을 때)
	//==============================================================================
	fn delete_pending_texture(&mut self) {
		let texture = self.upload.as_mut().and_then(|upload| upload.texture.take());
		if let (Some(texture), Some(gl_owner)) = (texture, self.gl_owner.as_ref().and_then(|gl_owner| gl_owner.upgrade())) {
			gl_owner.delete_device_texture(texture);
		}
		self.close_upload();
	}
}

impl Drop for ToonTextureFuture {
	//==============================================================================
	/// 놓기. (나눠 올리던 텍스처는 지운다)
	//==============================================================================
	fn drop(&mut self) {
		self.delete_pending_texture();
	}
}

//==============================================================================
/// 엔진 시각을 렌더러의 프레임 시각으로 넘기기. (원본 applyEngineFrameTime, DrawQueue3D 와 ToonView3D 가 그리기 전에 부른다, 엔진이 없으면 렌더러 값 그대로)
//==============================================================================
pub(crate) fn apply_engine_frame_time(renderer: &mut Renderer3D) {
	let Ok(engine) = crate::core::globalengine::get_global_engine() else {
		return;
	};
	let time = engine.get_time_manager().get_time();
	renderer.set_frame_time(time);
}
