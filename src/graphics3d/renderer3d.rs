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
//! - 원본과 다른 점: 원본은 ToonRenderer 가 Renderer3D 를 상속하고, 바탕이 부르는 beginFrame, forgetAllUniformValues, writeFrameBlockValues 를 덮어쓴다.
//!   러스트는 ToonRenderer 가 Renderer3D 를 품고 Deref 로 바탕 함수를 그대로 내보인다. 툰 일을 더해야 하는 함수(begin_frame 들, end_frame, apply_frame_state,
//!   그림자 패스의 시작과 끝)는 ToonRenderer 가 같은 이름으로 다시 두어 툰 일을 하고 바탕을 부른다. GL 컨텍스트는 쥐지 않고 함수마다 받는다. (다른 러스트 렌더러와 같다)
//!   원본은 프레임 통계와 카메라를 객체로 주고, 러스트는 FrameStatistics3D 와 FrameCamera3D 로 준다. (ToonFrameStatistics, ToonFrameCamera 는 그 다른 이름)
//==============================================================================
use std::cell::RefCell;
use crate::base::matrix4::Matrix4;
use crate::base::rect::Rect;
use crate::core::graphic::{GlBuffer, GlProgram, GlTexture, GlVertexArray};
use crate::graphics3d::camera3d::Camera3D;
use crate::graphics3d::shadowmap::{ShadowAtlas, ShadowMap};
use crate::graphics3d::GlFramebuffer;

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
/// 유니폼 블록 값의 해시. (원본 readBlockHash, FNV-1a, float 의 비트로, 프레임 블록과 재질 블록이 같이 쓴다)
//==============================================================================
pub(crate) fn read_block_hash(bits: &[u32]) -> u32 {
	let mut hash: u32 = 2166136261;
	for bit in bits {
		hash = (hash ^ bit).wrapping_mul(16777619);
	}
	hash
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
	/// 카메라 상대 렌더링을 켰는지. (원본 #isCameraRelativeRendering, set_camera_relative_rendering)
	pub(crate) is_camera_relative_rendering: bool,
	/// 지금 패스가 렌더 원점을 뺀 값으로 그리는지. (원본 #isRelativePass)
	pub(crate) is_relative_pass: bool,
	/// 지금 패스의 렌더 원점. (f64, 카메라 상대가 아니면 원점)
	pub(crate) render_origin: [f64; 3],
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
			is_camera_relative_rendering: false,
			is_relative_pass: false,
			render_origin: [0.0; 3],
		}
	}

	//==============================================================================
	/// 렌더러 지우기. (프레임 블록 버퍼)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	//==============================================================================
	pub fn destroy(&self, gl: &crate::GlContext) {
		let mut frame_ring = self.frame_ring.borrow_mut();
		for page in frame_ring.pages.drain(..) {
			unsafe {
				crate::core::glstatecache::delete_buffer(gl, page.buffer);
			}
		}
		frame_ring.write_page = None;
		frame_ring.bound_buffer = None;
		frame_ring.block_page = None;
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
	fn read_first_unit_texture(gl: &crate::GlContext) -> Option<GlTexture> {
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
			crate::core::glstatecache::bind_vertex_array(gl, saved_state.vertex_array);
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
		self.apply_frame_state(gl);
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
		self.forget_all_uniform_values();
		self.save_state(gl);
		if self.is_camera_relative_rendering {
			let focus_position = shadow_map.get_focus_position();
			self.view_projection_matrix = shadow_map.get_relative_light_view_projection_matrix(focus_position);
			self.apply_render_origin(Some(focus_position));
		}
		else {
			self.view_projection_matrix = *shadow_map.get_light_view_projection_matrix();
			self.apply_render_origin(None);
		}
		self.frustum_planes = extract_frustum_planes(&self.view_projection_matrix);
		self.is_shadow_pass = true;
		self.is_frame_mirrored = false;
		self.frame_serial += 1;
		shadow_map.begin_render(gl);
		unsafe {
			crate::core::glstatecache::disable(gl, glow::BLEND);
			crate::core::glstatecache::depth_func(gl, glow::LEQUAL);
			crate::core::glstatecache::enable(gl, glow::CULL_FACE);
			crate::core::glstatecache::cull_face(gl, glow::BACK);
		}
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
			unsafe {
				if FRAME_RING_SLOT_COUNT == 1 {
					gl.bind_buffer_base(glow::UNIFORM_BUFFER, FRAME_BLOCK_BINDING, Some(buffer));
				}
				else {
					gl.bind_buffer_range(glow::UNIFORM_BUFFER, FRAME_BLOCK_BINDING, Some(buffer), offset as i32, (FRAME_BLOCK_FLOAT_COUNT * 4) as i32);
				}
			}
			frame_ring.bound_buffer = Some(buffer);
			frame_ring.bound_offset = offset as i64;
		}
	}

	//==============================================================================
	/// 프레임 블록 칸 고르기. (값이 같은 칸이 있으면 그것, 없으면 이 프레임의 장 다음 칸에 buffer_sub_data, block_page 와 block_offset 에 둔다)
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
					let buffer = unsafe { crate::core::glstatecache::create_buffer(gl) };
					let Ok(buffer) = buffer else {
						// 버퍼를 지을 수 없으면 앞의 값 그대로 둔다. (그릴 수는 있다)
						return;
					};
					unsafe {
						crate::core::glstatecache::bind_buffer(gl, glow::UNIFORM_BUFFER, Some(buffer));
						gl.buffer_data_size(glow::UNIFORM_BUFFER, (frame_ring.stride * (FRAME_RING_SLOT_COUNT - 1) + FRAME_BLOCK_FLOAT_COUNT * 4) as i32, glow::STATIC_DRAW);
						crate::core::glstatecache::bind_buffer(gl, glow::UNIFORM_BUFFER, None);
					}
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
		unsafe {
			crate::core::glstatecache::bind_buffer(gl, glow::UNIFORM_BUFFER, Some(buffer));
			gl.buffer_sub_data_u8_slice(glow::UNIFORM_BUFFER, (slot * stride) as i32, float_slice_to_bytes(&frame_ring.values));
			crate::core::glstatecache::bind_buffer(gl, glow::UNIFORM_BUFFER, None);
		}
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
	/// 기억한 GL 묶음 잊기. (원본 forgetAllUniformValues 의 바탕 몫, 프레임 블록 묶음을 잊는다)
	//==============================================================================
	pub(crate) fn forget_all_uniform_values(&self) {
		self.frame_ring.borrow_mut().bound_buffer = None;
	}

	//==============================================================================
	/// 프레임 블록의 값 쓰기. (바탕의 칸: 보기와 투영, 카메라 자리와 방향, 보기 돌림, 카메라 기울임, 원본 writeFrameBlockValues)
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
	}
}
