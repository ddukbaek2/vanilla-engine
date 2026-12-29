//==============================================================================
//! 거리에 따라 단계를 바꾸고 멀면 끄는 LOD 그룹. (vanilla.js graphics3d/lodgroup.js 의 LodGroup, 유니티 LODGroup 꼴)
//! - 단계: set_levels(LodLevel 목록). 앞이 가장 고운 단계다. 문턱은 앞에서 뒤로 줄어드는 화면 높이 비율(0 ~ 1, 1 이면 화면 높이만큼)이다.
//!   화면 높이 비율이 그 단계 문턱 이상인 첫 단계를 고르고, 마지막 문턱 밑이면 모두 끈다. (단계 번호 = 단계 수)
//! - 화면 높이 비율: 기준 구(기준 점 set_reference_point, 반지름 set_size)의 지름이 화면 높이에서 차지하는 몫이다. (calculate_screen_relative_height)
//!   원근은 반지름 x 투영 행렬의 세로 배율(1 / tan(세로 시야각 / 2)) / 눈에서 기준 점까지 거리, 직교는 반지름 x 2 / 보이는 높이다.
//!   엔진 전역 LOD 배율(Engine::set_lod_bias, 유니티 QualitySettings.lodBias, 기본 1)을 곱한다. 배율이 크면 멀리까지 고운 단계를 쓴다.
//! - 여유(set_transition_margin, 기본 0.05): 앞 단계에서 바뀌려면 문턱을 그 비율만큼 넘어야 한다. 문턱 언저리에서 단계가 깜빡이지 않는다.
//! - update(카메라): 엔진 프레임마다 한 번 고른다. 같은 프레임(Engine::get_frame_number)에 다시 부르면 고르지 않고 그 단계를 쓴다.
//!   그래서 그 프레임에 처음 넘긴 카메라가 주 카메라다. (그림자 패스, 작은 지도, 둘째 보기는 같은 단계를 쓴다, 엔진이 없으면 부를 때마다 고른다)
//! - 노드 켜고 끄기: update_in_tree 가 단계가 바뀔 때만 노드의 set_visible 로 앞 단계 노드를 끄고 새 단계 노드를 켠다.
//!   처음 맞출 때(set_levels 뒤에도)는 모든 단계의 노드를 끄고 고른 단계 노드만 켠다. 한 노드를 여러 단계에 넣어도 된다.
//!   단계가 바뀌지 않는 동안 게임이 바꾼 보이기는 그대로 둔다.
//! - 툰 3D 처럼 프레임마다 그리기 줄에 담는 그리기는 update 가 돌려준 단계 번호로 그 단계의 모형을 담는다. (끔이면 담지 않는다)
//! - 강제 단계: force_level(Some(번호)) 는 카메라와 상관없이 그 단계를 쓴다. (단계 수 이상이면 끔, None 이면 풀고 카메라로 고른다, 유니티 ForceLOD)
//! - 교차 페이드(set_fade_mode(LodFadeMode::CrossFade), 기본은 None 이라 바로 바뀐다): 유니티 LODGroup 의 CrossFade 와 animateCrossFading 꼴로 시간에 따라 바꾼다.
//!   단계가 바뀌면 앞 단계(나가는 단계)와 새 단계(들어오는 단계)를 set_cross_fade_duration 의 초(기본 0.5, 유니티 crossFadeAnimationDuration) 동안 같이 켜 둔다.
//!   시간은 엔진 시간(TimeManager::get_time)이다. 엔진이 없으면 시간이 흐르지 않아 바로 바뀐다. 길이가 0 이어도 바로 바뀐다.
//!   바꾸는 동안 다시 앞 단계로 돌아오면 두 단계를 맞바꾸고 보이는 몫이 끊기지 않게 이어 간다. 다른 단계로 가면 들어오던 단계에서 새로 바꾼다. (나가던 단계는 바로 끈다)
//! - 페이드 값(get_level_fade, 툰 그리기 꼴 lod_fade 에 그대로 준다): 1 이면 다 보이고 0 이면 그리지 않는다. 바꾸는 동안 진행이 t(0 ~ 1)면
//!   나가는 단계는 1 - t (양수, 1 에서 0 으로), 들어오는 단계는 -(1 - t) (음수, -1 에서 0 으로)다. 크기가 같아 두 단계의 디더 무늬가 서로 엇갈린다.
//!   양수 x 는 4x4 디더 문턱 (번호 + 0.5) / 16 이 x 보다 작은 화소를 남기고, 음수 x 는 문턱이 -x 이상인 화소를 남긴다. 그래서 두 단계가 한 화소를 같이 덮거나 같이 비우지 않는다.
//!   (유니티 unity_LODFade.x 와 언리얼 DitherFactor 처럼 부호로 엇갈린 무늬를 고른다, 보이는 몫은 양수면 x, 음수면 1 + x)
//! - 바꾸는 동안 노드: update_in_tree 가 두 단계의 노드를 모두 켜 둔다. 바꾸기가 끝나면 나가는 단계의 노드를 끈다. 끔으로 바뀌는 동안은 is_culled 가 참이어도 마지막 단계가 페이드 값을 가진다.
//! - 원본과 다른 것: 단계의 노드는 NodeTree 의 번호(NodeId)다. 원본 update 가 노드의 setVisible 을 부르는 자리는 트리를 받는 update_in_tree 이고,
//!   update 는 고르기만 한다. (그 단계의 노드 보이기는 다음 update_in_tree 가 맞춘다) 원본 setLevels 의 { screenRelativeHeight, nodes } 는 LodLevel 이다.
//!   원본에서 -1 인 '아직 고르지 않음'(getCurrentLevel)과 '강제 단계 없음'(getForcedLevel, forceLevel 의 음수)은 None 이다.
//!   원본 calculateScreenRelativeHeight 의 배율 기본 1 은 인자로 준다.
//==============================================================================
use crate::base::matrix4::Matrix4;
use crate::base::trigonometry;
use crate::base::vector3::Vector3;
use crate::core::engine::Engine;
use crate::core::node::nodetree::{NodeId, NodeTree};
use crate::graphics3d::camera3d::Camera3D;
use crate::graphics3d::toon::toonrenderer::ToonMesh;

/// 기준 크기의 기본 값. (경계 구 반지름, 유니티 LODGroup 기본 크기 1 의 반)
const DEFAULT_SIZE: f64 = 0.5;
/// 단계가 바뀌는 문턱의 기본 여유. (문턱의 비율, 문턱을 이만큼 넘어야 바뀐다)
const DEFAULT_TRANSITION_MARGIN: f64 = 0.05;
/// 교차 페이드의 기본 길이. (초, 유니티 LODGroup.crossFadeAnimationDuration 의 기본 0.5 초)
const DEFAULT_CROSS_FADE_DURATION: f64 = 0.5;

//==============================================================================
/// LOD 그룹의 단계 바꾸기 꼴. (LodGroup::set_fade_mode, 유니티 LODGroup.fadeMode 의 None 과 CrossFade, 원본 LodFadeMode 와 같다)
/// - None: 단계가 바뀌는 프레임에 바로 바뀐다. (기본)
/// - CrossFade: 나가는 단계와 들어오는 단계를 정한 시간(set_cross_fade_duration) 동안 같이 그리고, 둘을 서로 엇갈린 디더 무늬로 지워 바꾼다.
///   단계마다의 페이드 값은 get_level_fade 이고, 툰 그리기 꼴 lod_fade 에 그대로 준다. (언리얼 Dithered LOD Transition 과 같은 꼴)
///
/// # 예제
/// 단계를 교차 페이드로 바꾸기
/// ```rust
/// use vanilla::{LodFadeMode, LodGroup};
///
/// let mut lod_group = LodGroup::new();
/// lod_group.set_fade_mode(LodFadeMode::CrossFade);
/// lod_group.set_cross_fade_duration(0.3);
/// assert_eq!(lod_group.get_fade_mode(), LodFadeMode::CrossFade);
/// assert_eq!(LodFadeMode::default(), LodFadeMode::None);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LodFadeMode {
	/// 바로 바꾼다. (기본)
	#[default]
	None,
	/// 디더로 교차 페이드한다.
	CrossFade,
}

//==============================================================================
/// LOD 그룹의 단계 하나. (원본 setLevels 의 { screenRelativeHeight, nodes })
/// - 기본(Default)은 문턱 0, 노드 없음이다.
///
/// # 예제
/// 문턱과 켤 노드로 단계 만들기
/// ```rust
/// use vanilla::{LodLevel, NodeTree};
///
/// let mut node_tree = NodeTree::new();
/// let root_id = node_tree.get_root_id();
/// let tree_id = node_tree.create_child(root_id, "tree");
/// let level = LodLevel::new(0.3, vec![tree_id]);
/// assert_eq!(level.nodes, vec![tree_id]);
/// assert_eq!(LodLevel::default().screen_relative_height, 0.0);
/// ```
//==============================================================================
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LodLevel {
	/// 문턱. (화면 높이 비율, 앞 단계보다 작게 준다)
	pub screen_relative_height: f64,
	/// 그 단계에서 켤 노드. (update_in_tree 가 켜고 끈다)
	pub nodes: Vec<NodeId>,
}

impl LodLevel {
	//==============================================================================
	/// 단계 만들기.
	///
	/// # 인자
	/// - `screen_relative_height`: 문턱. (화면 높이 비율)
	/// - `nodes`: 그 단계에서 켤 노드.
	///
	/// # 돌려줌
	/// 단계.
	//==============================================================================
	pub fn new(screen_relative_height: f64, nodes: Vec<NodeId>) -> Self {
		Self { screen_relative_height, nodes }
	}
}

//==============================================================================
/// 눈에서 기준 점까지 거리.
//==============================================================================
fn read_eye_distance(camera: &Camera3D, reference_point: Vector3) -> f64 {
	let eye_position = camera.get_eye_position();
	trigonometry::hypot_list(&[reference_point.x - eye_position.x, reference_point.y - eye_position.y, reference_point.z - eye_position.z])
}

//==============================================================================
/// 거리에서 화면 높이 비율 셈하기. (LodGroup::calculate_screen_relative_height 머리말)
//==============================================================================
fn read_screen_relative_height(camera: &Camera3D, distance: f64, size: f64, lod_bias: f64) -> f64 {
	let projection_matrix = camera.get_projection_matrix();
	let projection_elements = projection_matrix.read_elements();
	let projection_scale = projection_elements[5].abs();
	if camera.is_orthographic() {
		return size * projection_scale * lod_bias;
	}
	if distance <= 0.0 {
		return f64::INFINITY;
	}
	size * projection_scale / distance * lod_bias
}

//==============================================================================
/// 문턱 배율을 건 단계 찾기. (앞에서부터 화면 높이 비율이 문턱 x 배율 이상인 첫 단계, 없으면 단계 수 = 끔)
//==============================================================================
fn find_level(level_list: &[LodLevel], screen_relative_height: f64, threshold_scale: f64) -> usize {
	for (level_index, level) in level_list.iter().enumerate() {
		let threshold = level.screen_relative_height * threshold_scale;
		if screen_relative_height >= threshold {
			return level_index;
		}
	}
	level_list.len()
}

//==============================================================================
/// 여유를 둔 단계 고르기. (앞 단계가 없으면 여유 없이, 있으면 문턱을 여유만큼 넘어야 바꾼다)
/// - 더 거친 쪽(작아짐)은 문턱 x (1 - 여유) 밑으로, 더 고운 쪽(커짐)은 문턱 x (1 + 여유) 위로 가야 바뀐다. (고도 visibility range margin 꼴)
//==============================================================================
fn select_level(level_list: &[LodLevel], screen_relative_height: f64, previous_level: Option<usize>, transition_margin: f64) -> usize {
	let Some(previous_level) = previous_level else {
		return find_level(level_list, screen_relative_height, 1.0);
	};
	let coarser_level = find_level(level_list, screen_relative_height, 1.0 - transition_margin);
	if coarser_level > previous_level {
		return coarser_level;
	}
	let finer_level = find_level(level_list, screen_relative_height, 1.0 + transition_margin);
	if finer_level < previous_level {
		return finer_level;
	}
	previous_level
}

//==============================================================================
/// 모형 경계 구를 모형 행렬로 옮기기. (가운데는 행렬로 옮기고, 반지름은 세 축 길이 가운데 큰 것을 곱한다)
//==============================================================================
fn read_transformed_bounds(center: [f64; 3], radius: f64, elements: &[f64; 16]) -> ([f64; 3], f64) {
	let center_x = elements[0] * center[0] + elements[4] * center[1] + elements[8] * center[2] + elements[12];
	let center_y = elements[1] * center[0] + elements[5] * center[1] + elements[9] * center[2] + elements[13];
	let center_z = elements[2] * center[0] + elements[6] * center[1] + elements[10] * center[2] + elements[14];
	let scale_x = trigonometry::hypot_list(&[elements[0], elements[1], elements[2]]);
	let scale_y = trigonometry::hypot_list(&[elements[4], elements[5], elements[6]]);
	let scale_z = trigonometry::hypot_list(&[elements[8], elements[9], elements[10]]);
	let maximum_scale = scale_x.max(scale_y).max(scale_z);
	([center_x, center_y, center_z], radius * maximum_scale)
}

//==============================================================================
/// 거리에 따라 단계를 바꾸고 멀면 끄는 LOD 그룹. (원본 LodGroup, 파일 머리말)
/// - 기본(Default)은 단계 없음, 기준 점 원점, 기준 크기 0.5, 여유 0.05 다.
///
/// # 예제
/// 나무 세 단계, 멀면 끄기
/// ```rust
/// use vanilla::{Camera3D, LodGroup, LodLevel, NodeTree, Vector3};
///
/// let mut node_tree = NodeTree::new();
/// let root_id = node_tree.get_root_id();
/// let high_id = node_tree.create_child(root_id, "high");
/// let middle_id = node_tree.create_child(root_id, "middle");
/// let low_id = node_tree.create_child(root_id, "low");
/// let mut lod_group = LodGroup::new();
/// lod_group.set_levels(vec![LodLevel::new(0.5, vec![high_id]), LodLevel::new(0.2, vec![middle_id]), LodLevel::new(0.05, vec![low_id])]);
/// lod_group.set_reference_point(0.0, 1.0, 0.0);
/// lod_group.set_size(1.0);
/// let mut camera = Camera3D::new();
/// camera.set_perspective(0.8, 0.1, 1000.0);
/// camera.look_at(Vector3::create(0.0, 1.0, 30.0), Vector3::create(0.0, 1.0, 0.0), Vector3::up());
/// let level_index = lod_group.update_in_tree(&camera, &mut node_tree);
/// assert_eq!(level_index, 2);
/// assert!(!node_tree[high_id].is_visible() && !node_tree[middle_id].is_visible() && node_tree[low_id].is_visible());
/// ```
///
/// 교차 페이드로 두 단계를 같이 그리기
/// ```rust
/// use vanilla::{Camera3D, LodFadeMode, LodGroup, LodLevel, ToonDrawOptions, Vector3};
///
/// let mut lod_group = LodGroup::new();
/// lod_group.set_levels(vec![LodLevel::new(0.3, Vec::new()), LodLevel::new(0.08, Vec::new())]);
/// lod_group.set_fade_mode(LodFadeMode::CrossFade);
/// let mut camera = Camera3D::new();
/// camera.set_perspective(0.8, 0.1, 1000.0);
/// camera.look_at(Vector3::create(0.0, 0.0, 5.0), Vector3::zero(), Vector3::up());
/// lod_group.update(&camera);
/// // Every level with a non-zero fade is drawn: queue.add_mesh(&mesh_list[level_index], &model_matrix, options)
/// let mut option_list = Vec::new();
/// for level_index in 0..lod_group.get_level_count() {
/// 	let lod_fade = lod_group.get_level_fade(level_index);
/// 	if lod_fade != 0.0 {
/// 		option_list.push((level_index, ToonDrawOptions { lod_fade, ..ToonDrawOptions::default() }));
/// 	}
/// }
/// assert_eq!(option_list.len(), 1);
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct LodGroup {
	level_list: Vec<LodLevel>,
	reference_point: Vector3,
	size: f64,
	transition_margin: f64,
	current_level: Option<usize>,
	applied_level: Option<usize>,
	forced_level: Option<usize>,
	selected_frame_number: Option<u64>,
	distance: f64,
	screen_relative_height: f64,
	/// 단계 바꾸기 꼴.
	fade_mode: LodFadeMode,
	/// 교차 페이드 길이. (초)
	cross_fade_duration: f64,
	/// 나가는 단계. (None 이면 바꾸는 중이 아님, 단계 수면 끔에서 들어옴)
	fading_level: Option<usize>,
	/// 바꾸기를 시작한 엔진 시간. (초)
	fade_start_time: f64,
	/// 바꾸기 진행. (0 ~ 1, 바꾸는 중이 아니면 1)
	fade_progress: f64,
	/// 노드 보이기를 맞춘 나가는 단계. (None 이면 없음)
	applied_fading_level: Option<usize>,
}

impl Default for LodGroup {
	//==============================================================================
	/// 기본 LOD 그룹. (LodGroup::new 와 같다)
	//==============================================================================
	fn default() -> Self {
		Self::new()
	}
}

impl LodGroup {
	//==============================================================================
	/// 만들기. (단계 없음, 기준 점 원점, 기준 크기 0.5, 여유 0.05, 바로 바꿈, 교차 페이드 길이 0.5 초)
	///
	/// # 돌려줌
	/// LOD 그룹.
	//==============================================================================
	pub fn new() -> Self {
		Self {
			level_list: Vec::new(),
			reference_point: Vector3::create(0.0, 0.0, 0.0),
			size: DEFAULT_SIZE,
			transition_margin: DEFAULT_TRANSITION_MARGIN,
			current_level: None,
			applied_level: None,
			forced_level: None,
			selected_frame_number: None,
			distance: 0.0,
			screen_relative_height: 0.0,
			fade_mode: LodFadeMode::None,
			cross_fade_duration: DEFAULT_CROSS_FADE_DURATION,
			fading_level: None,
			fade_start_time: 0.0,
			fade_progress: 1.0,
			applied_fading_level: None,
		}
	}

	//==============================================================================
	/// 화면 높이 비율 셈하기. (기준 구의 지름이 화면 높이에서 차지하는 몫 x LOD 배율)
	/// - 원근: 반지름 x 투영 행렬의 세로 배율 / 눈에서 기준 점까지 거리. (세로 배율은 1 / tan(세로 시야각 / 2), 거리가 0 이면 무한)
	/// - 직교: 반지름 x 투영 행렬의 세로 배율. (세로 배율은 2 / 보이는 높이)
	/// - 투영 행렬에서 읽어 원 행렬(set_matrices)을 쓴 카메라도 같게 셈한다.
	///
	/// # 인자
	/// - `camera`: 카메라.
	/// - `reference_point`: 기준 점. (월드)
	/// - `size`: 기준 크기. (경계 구 반지름, 월드 단위)
	/// - `lod_bias`: LOD 배율. (원본 기본 1)
	///
	/// # 돌려줌
	/// 화면 높이 비율.
	///
	/// # 예제
	/// 반지름 1 인 구가 10 떨어져 있을 때 화면 높이 비율
	/// ```rust
	/// use vanilla::{Camera3D, LodGroup, Vector3};
	///
	/// let mut camera = Camera3D::new();
	/// camera.set_perspective(std::f64::consts::PI / 2.0, 0.1, 100.0);
	/// camera.look_at(Vector3::create(0.0, 0.0, 10.0), Vector3::zero(), Vector3::up());
	/// let screen_relative_height = LodGroup::calculate_screen_relative_height(&camera, Vector3::zero(), 1.0, 1.0);
	/// assert_eq!(screen_relative_height, 0.1);
	/// ```
	//==============================================================================
	pub fn calculate_screen_relative_height(camera: &Camera3D, reference_point: Vector3, size: f64, lod_bias: f64) -> f64 {
		let distance = read_eye_distance(camera, reference_point);
		read_screen_relative_height(camera, distance, size, lod_bias)
	}

	//==============================================================================
	/// 단계 목록 설정. (앞이 가장 고운 단계, 다음 update 에서 다시 고르고 다음 update_in_tree 에서 모든 단계 노드의 보이기를 맞춘다)
	///
	/// # 인자
	/// - `level_list`: 단계 목록. (문턱은 앞에서 뒤로 줄어들게 준다)
	//==============================================================================
	pub fn set_levels(&mut self, level_list: Vec<LodLevel>) {
		self.level_list = level_list;
		self.current_level = None;
		self.applied_level = None;
		self.selected_frame_number = None;
		self.fading_level = None;
		self.fade_progress = 1.0;
		self.applied_fading_level = None;
	}

	//==============================================================================
	/// 단계 수 반환.
	///
	/// # 돌려줌
	/// 단계 수. (get_current_level 이 이 값이면 끔)
	//==============================================================================
	pub fn get_level_count(&self) -> usize {
		self.level_list.len()
	}

	//==============================================================================
	/// 단계 반환.
	///
	/// # 인자
	/// - `level_index`: 단계 번호.
	///
	/// # 돌려줌
	/// 그 단계. (번호가 범위 밖이면 None)
	//==============================================================================
	pub fn get_level(&self, level_index: usize) -> Option<&LodLevel> {
		self.level_list.get(level_index)
	}

	//==============================================================================
	/// 기준 점 설정. (거리를 재는 월드 자리, 보통 경계 구의 가운데)
	///
	/// # 인자
	/// - `x`: 월드 x.
	/// - `y`: 월드 y.
	/// - `z`: 월드 z.
	//==============================================================================
	pub fn set_reference_point(&mut self, x: f64, y: f64, z: f64) {
		self.reference_point = Vector3::create(x, y, z);
	}

	//==============================================================================
	/// 기준 점 반환.
	///
	/// # 돌려줌
	/// 기준 점. (월드)
	//==============================================================================
	pub fn get_reference_point(&self) -> Vector3 {
		self.reference_point
	}

	//==============================================================================
	/// 기준 크기 설정. (경계 구 반지름, 0 이상의 유한한 수가 아니면 무시한다)
	///
	/// # 인자
	/// - `size`: 경계 구 반지름. (월드 단위)
	//==============================================================================
	pub fn set_size(&mut self, size: f64) {
		if !(size >= 0.0) || size == f64::INFINITY {
			return;
		}
		self.size = size;
	}

	//==============================================================================
	/// 기준 크기 반환.
	///
	/// # 돌려줌
	/// 경계 구 반지름. (기본 0.5)
	//==============================================================================
	pub fn get_size(&self) -> f64 {
		self.size
	}

	//==============================================================================
	/// 툰 모형의 경계로 기준 점과 크기 정하기. (모형의 경계 구를 모형 행렬로 옮긴 구, 반지름은 세 축 길이 가운데 큰 것을 곱한다)
	/// - 보통 가장 고운 단계의 모형을 준다. 움직이는 것은 행렬이 바뀔 때마다 다시 부른다.
	///
	/// # 인자
	/// - `mesh`: ToonRenderer::create_mesh 의 결과.
	/// - `model_matrix`: 모형 행렬.
	//==============================================================================
	pub fn set_bounds_from_mesh(&mut self, mesh: &ToonMesh, model_matrix: &Matrix4) {
		let (center, radius) = mesh.get_bounding_sphere();
		let elements = model_matrix.read_elements();
		let (transformed_center, transformed_radius) = read_transformed_bounds(center, radius, &elements);
		self.set_reference_point(transformed_center[0], transformed_center[1], transformed_center[2]);
		self.set_size(transformed_radius);
	}

	//==============================================================================
	/// 단계가 바뀌는 문턱의 여유 설정. (0 이상 1 미만, 아니면 무시한다)
	///
	/// # 인자
	/// - `transition_margin`: 문턱의 비율. (0 이면 여유 없음, 기본 0.05)
	//==============================================================================
	pub fn set_transition_margin(&mut self, transition_margin: f64) {
		if !(transition_margin >= 0.0 && transition_margin < 1.0) {
			return;
		}
		self.transition_margin = transition_margin;
	}

	//==============================================================================
	/// 단계가 바뀌는 문턱의 여유 반환.
	///
	/// # 돌려줌
	/// 문턱의 비율.
	//==============================================================================
	pub fn get_transition_margin(&self) -> f64 {
		self.transition_margin
	}

	//==============================================================================
	/// 강제 단계 설정. (다음 update 부터 카메라와 상관없이 그 단계, 유니티 ForceLOD)
	///
	/// # 인자
	/// - `level_index`: 단계 번호. (단계 수 이상이면 끔, None 이면 풀고 카메라로 고른다)
	//==============================================================================
	pub fn force_level(&mut self, level_index: Option<usize>) {
		self.forced_level = level_index;
	}

	//==============================================================================
	/// 강제 단계 반환.
	///
	/// # 돌려줌
	/// 강제 단계. (None 이면 카메라로 고름)
	//==============================================================================
	pub fn get_forced_level(&self) -> Option<usize> {
		self.forced_level
	}

	//==============================================================================
	/// 단계 바꾸기 꼴 설정. (None 으로 바꾸면 바꾸던 것을 바로 끝낸다)
	///
	/// # 인자
	/// - `fade_mode`: 단계 바꾸기 꼴. (기본 None)
	//==============================================================================
	pub fn set_fade_mode(&mut self, fade_mode: LodFadeMode) {
		if fade_mode == LodFadeMode::CrossFade {
			// 단계가 바뀌는 거리는 품질 항목 LodBias 를 따른다. 적는 실행에서 바뀌지 않아도 디더를 넣은 변형을 적게 한다.
			crate::core::reachableprogram::mark_reachable_feature(crate::core::reachableprogram::ReachableFeature::LodFade);
		}
		self.fade_mode = fade_mode;
		if fade_mode == LodFadeMode::None {
			self.fading_level = None;
			self.fade_progress = 1.0;
		}
	}

	//==============================================================================
	/// 단계 바꾸기 꼴 반환.
	///
	/// # 돌려줌
	/// 단계 바꾸기 꼴.
	//==============================================================================
	pub fn get_fade_mode(&self) -> LodFadeMode {
		self.fade_mode
	}

	//==============================================================================
	/// 교차 페이드 길이 설정. (0 이상의 유한한 초, 아니면 무시한다, 0 이면 바로 바꾼다)
	///
	/// # 인자
	/// - `seconds`: 나가는 단계와 들어오는 단계를 같이 그리는 시간. (초, 기본 0.5)
	//==============================================================================
	pub fn set_cross_fade_duration(&mut self, seconds: f64) {
		if !(seconds >= 0.0) || seconds == f64::INFINITY {
			return;
		}
		self.cross_fade_duration = seconds;
	}

	//==============================================================================
	/// 교차 페이드 길이 반환.
	///
	/// # 돌려줌
	/// 초.
	//==============================================================================
	pub fn get_cross_fade_duration(&self) -> f64 {
		self.cross_fade_duration
	}

	//==============================================================================
	/// 단계의 페이드 값 반환. (툰 그리기 꼴 lod_fade 에 그대로 준다, 모듈 머리말)
	/// - 바꾸는 중이 아니면 지금 단계는 1, 나머지는 0 이다. 바꾸는 중이면 나가는 단계는 1 - t, 들어오는 단계는 -(1 - t), 나머지는 0 이다.
	///
	/// # 인자
	/// - `level_index`: 단계 번호.
	///
	/// # 돌려줌
	/// 페이드 값. (-1 ~ 1, 0 이면 그리지 않는다, 범위 밖 번호와 끔은 0)
	///
	/// # 예제
	/// 단계마다 페이드 값 읽기
	/// ```rust
	/// use vanilla::{Camera3D, LodGroup, LodLevel, Vector3};
	///
	/// let mut lod_group = LodGroup::new();
	/// lod_group.set_levels(vec![LodLevel::new(0.4, Vec::new()), LodLevel::new(0.1, Vec::new())]);
	/// lod_group.set_size(1.0);
	/// let mut camera = Camera3D::new();
	/// camera.set_perspective(std::f64::consts::PI / 2.0, 0.1, 1000.0);
	/// camera.look_at(Vector3::create(0.0, 0.0, 5.0), Vector3::zero(), Vector3::up());
	/// lod_group.update(&camera);
	/// assert_eq!([lod_group.get_level_fade(0), lod_group.get_level_fade(1), lod_group.get_level_fade(2)], [0.0, 1.0, 0.0]);
	/// ```
	//==============================================================================
	pub fn get_level_fade(&self, level_index: usize) -> f64 {
		let current_level = match self.current_level {
			Some(current_level) if level_index < self.level_list.len() => current_level,
			_ => return 0.0,
		};
		if let Some(fading_level) = self.fading_level {
			let remaining = 1.0 - self.fade_progress;
			if level_index == current_level {
				return -remaining;
			}
			if level_index == fading_level {
				return remaining;
			}
			return 0.0;
		}
		if level_index == current_level {
			1.0
		}
		else {
			0.0
		}
	}

	//==============================================================================
	/// 단계 고르기. (엔진 프레임마다 처음 부를 때만 카메라로 재고 고른다, 노드 보이기는 update_in_tree 가 맞춘다)
	///
	/// # 인자
	/// - `camera`: 주 카메라.
	///
	/// # 돌려줌
	/// 지금 단계. (단계 수면 끔)
	///
	/// # 예제
	/// 카메라가 멀어지면 거친 단계로, 더 멀면 끔
	/// ```rust
	/// use vanilla::{Camera3D, LodGroup, LodLevel, Vector3};
	///
	/// let mut lod_group = LodGroup::new();
	/// lod_group.set_levels(vec![LodLevel::new(0.4, Vec::new()), LodLevel::new(0.1, Vec::new())]);
	/// lod_group.set_size(1.0);
	/// let mut camera = Camera3D::new();
	/// camera.set_perspective(std::f64::consts::PI / 2.0, 0.1, 1000.0);
	/// let mut level_list = Vec::new();
	/// for distance in [2.0, 5.0, 50.0] {
	/// 	camera.look_at(Vector3::create(0.0, 0.0, distance), Vector3::zero(), Vector3::up());
	/// 	level_list.push(lod_group.update(&camera));
	/// }
	/// assert_eq!(level_list, vec![0, 1, 2]);
	/// assert!(lod_group.is_culled());
	/// ```
	//==============================================================================
	pub fn update(&mut self, camera: &Camera3D) -> usize {
		let mut lod_bias = 1.0;
		let mut frame_number = None;
		let mut time = None;
		if let Ok(engine) = Engine::get_engine() {
			lod_bias = engine.get_lod_bias();
			frame_number = Some(engine.get_frame_number());
			time = Some(engine.get_time_manager().get_time());
		}
		let level_count = self.level_list.len();
		let is_selected_this_frame = frame_number.is_some() && frame_number == self.selected_frame_number;
		let mut level = match self.current_level {
			Some(current_level) if is_selected_this_frame => current_level,
			_ => {
				self.selected_frame_number = frame_number;
				let distance = read_eye_distance(camera, self.reference_point);
				self.distance = distance;
				self.screen_relative_height = read_screen_relative_height(camera, distance, self.size, lod_bias);
				select_level(&self.level_list, self.screen_relative_height, self.current_level, self.transition_margin)
			}
		};
		if let Some(forced_level) = self.forced_level {
			level = forced_level.min(level_count);
		}
		self.update_fade(level, time);
		self.current_level = Some(level);
		level
	}

	//==============================================================================
	/// 교차 페이드 바꾸기 진행. (새 단계가 지금 단계와 다르면 바꾸기를 시작하거나 되돌리고, 엔진 시간으로 진행을 셈한다)
	/// - 꼴이 None 이거나 엔진 시간이 없으면 바꾸지 않는다. (바로 바뀐다)
	//==============================================================================
	fn update_fade(&mut self, level: usize, time: Option<f64>) {
		let time = match time {
			Some(time) if self.fade_mode == LodFadeMode::CrossFade => time,
			_ => {
				self.fading_level = None;
				self.fade_progress = 1.0;
				return;
			}
		};
		let mut progress = self.read_fade_progress(time);
		if let Some(previous_level) = self.current_level {
			if level != previous_level {
				if self.fading_level == Some(level) && progress < 1.0 {
					// 앞 단계로 돌아온다. (두 단계를 맞바꾸고 진행을 1 - 진행으로, 보이는 몫이 끊기지 않는다)
					self.fade_start_time = time - (1.0 - progress) * self.cross_fade_duration;
				}
				else {
					self.fade_start_time = time;
				}
				self.fading_level = Some(previous_level);
				progress = self.read_fade_progress(time);
			}
		}
		if progress >= 1.0 {
			self.fading_level = None;
		}
		self.fade_progress = if self.fading_level.is_some() { progress } else { 1.0 };
	}

	//==============================================================================
	/// 교차 페이드 진행 셈하기. (바꾸는 중이 아니거나 길이가 0 이면 1)
	//==============================================================================
	fn read_fade_progress(&self, time: f64) -> f64 {
		let duration = self.cross_fade_duration;
		if self.fading_level.is_none() || !(duration > 0.0) {
			return 1.0;
		}
		((time - self.fade_start_time) / duration).clamp(0.0, 1.0)
	}

	//==============================================================================
	/// 단계 고르기와 노드 켜고 끄기. (원본 update, 고른 뒤 단계가 바뀌었으면 노드의 set_visible 로 맞춘다, 교차 페이드 동안은 두 단계 노드를 켠다)
	///
	/// # 인자
	/// - `camera`: 주 카메라.
	/// - `node_tree`: 단계의 노드가 든 트리. (트리에 없는 노드는 건너뛴다)
	///
	/// # 돌려줌
	/// 지금 단계. (단계 수면 끔)
	//==============================================================================
	pub fn update_in_tree(&mut self, camera: &Camera3D, node_tree: &mut NodeTree) -> usize {
		let level = self.update(camera);
		self.apply_level_in_tree(level, node_tree);
		level
	}

	//==============================================================================
	/// 노드 보이기 맞추기. (맞춘 단계나 나가는 단계가 바뀔 때만, 처음이면 모든 단계 노드를 끄고 새 단계 노드를 켠다)
	/// - 앞에 켜 둔 두 단계의 노드 가운데 새 두 단계에 없는 것을 끄고, 새로 켜지는 단계의 노드를 켠다. (그대로인 단계의 노드는 건드리지 않는다)
	//==============================================================================
	fn apply_level_in_tree(&mut self, level: usize, node_tree: &mut NodeTree) {
		let fading_level = self.fading_level;
		let previous_level = self.applied_level;
		let previous_fading_level = self.applied_fading_level;
		if previous_level == Some(level) && previous_fading_level == fading_level {
			return;
		}
		let next_nodes = read_level_nodes(&self.level_list, Some(level));
		let fading_nodes = read_level_nodes(&self.level_list, fading_level);
		let is_kept = |node_id: &NodeId| next_nodes.contains(node_id) || fading_nodes.contains(node_id);
		match previous_level {
			None => {
				for other_level in &self.level_list {
					for node_id in &other_level.nodes {
						if !is_kept(node_id) {
							set_node_visible(node_tree, *node_id, false);
						}
					}
				}
			}
			Some(_) => {
				for node_id in read_level_nodes(&self.level_list, previous_level) {
					if !is_kept(node_id) {
						set_node_visible(node_tree, *node_id, false);
					}
				}
				for node_id in read_level_nodes(&self.level_list, previous_fading_level) {
					if !is_kept(node_id) {
						set_node_visible(node_tree, *node_id, false);
					}
				}
			}
		}
		if previous_level != Some(level) {
			for node_id in next_nodes {
				set_node_visible(node_tree, *node_id, true);
			}
		}
		if fading_level != previous_level && fading_level != previous_fading_level {
			for node_id in fading_nodes {
				set_node_visible(node_tree, *node_id, true);
			}
		}
		self.applied_level = Some(level);
		self.applied_fading_level = fading_level;
	}

	//==============================================================================
	/// 지금 단계 반환.
	///
	/// # 돌려줌
	/// 지금 단계. (None 이면 아직 고르지 않음, 단계 수면 끔)
	//==============================================================================
	pub fn get_current_level(&self) -> Option<usize> {
		self.current_level
	}

	//==============================================================================
	/// 꺼졌는지. (마지막 단계 문턱 밑이거나 강제로 끔)
	///
	/// # 돌려줌
	/// 지금 단계가 단계 수면 true.
	//==============================================================================
	pub fn is_culled(&self) -> bool {
		matches!(self.current_level, Some(current_level) if current_level >= self.level_list.len())
	}

	//==============================================================================
	/// 마지막으로 잰 거리 반환.
	///
	/// # 돌려줌
	/// 주 카메라 눈에서 기준 점까지 거리. (아직 재지 않았으면 0)
	//==============================================================================
	pub fn get_distance(&self) -> f64 {
		self.distance
	}

	//==============================================================================
	/// 마지막으로 잰 화면 높이 비율 반환.
	///
	/// # 돌려줌
	/// 화면 높이 비율. (LOD 배율을 곱한 것, 아직 재지 않았으면 0)
	//==============================================================================
	pub fn get_screen_relative_height(&self) -> f64 {
		self.screen_relative_height
	}
}

//==============================================================================
/// 단계의 노드 목록. (None 이나 범위 밖 번호, 끔이면 빈 목록)
//==============================================================================
fn read_level_nodes(level_list: &[LodLevel], level_index: Option<usize>) -> &[NodeId] {
	match level_index.and_then(|index| level_list.get(index)) {
		Some(lod_level) => &lod_level.nodes,
		None => &[],
	}
}

//==============================================================================
/// 노드 보이기 바꾸기. (트리에 없는 노드는 건너뛴다)
//==============================================================================
fn set_node_visible(node_tree: &mut NodeTree, node_id: NodeId, is_visible: bool) {
	if let Some(node) = node_tree.get_node_mut(node_id) {
		node.set_visible(is_visible);
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::core::engine::EngineConfiguration;

	//==============================================================================
	/// 세로 시야각 90 도 카메라. (투영의 세로 배율 1, 반지름 1 이면 화면 높이 비율 = 1 / 거리)
	//==============================================================================
	fn create_camera(distance: f64) -> Camera3D {
		let mut camera = Camera3D::new();
		camera.set_perspective(std::f64::consts::PI / 2.0, 0.1, 1000.0);
		camera.look_at(Vector3::create(0.0, 0.0, distance), Vector3::create(0.0, 0.0, 0.0), Vector3::up());
		camera
	}

	//==============================================================================
	/// 문턱 0.5, 0.2, 0.05 의 세 단계.
	//==============================================================================
	fn create_group(nodes_list: [Vec<NodeId>; 3]) -> LodGroup {
		let mut lod_group = LodGroup::new();
		let threshold_list = [0.5, 0.2, 0.05];
		let level_list = threshold_list.iter().zip(nodes_list).map(|(threshold, nodes)| LodLevel::new(*threshold, nodes)).collect();
		lod_group.set_levels(level_list);
		lod_group.set_size(1.0);
		lod_group
	}

	//==============================================================================
	/// 노드 없는 세 단계.
	//==============================================================================
	fn create_empty_group() -> LodGroup {
		create_group([Vec::new(), Vec::new(), Vec::new()])
	}

	//==============================================================================
	/// 거리마다 고른 단계.
	//==============================================================================
	fn read_levels(lod_group: &mut LodGroup, distance_list: &[f64]) -> Vec<usize> {
		distance_list.iter().map(|distance| lod_group.update(&create_camera(*distance))).collect()
	}

	//==============================================================================
	/// 기본 값과 잘못된 값. (원본 lodgroup.test.mjs 의 같은 절)
	//==============================================================================
	#[test]
	fn defaults_and_invalid_values() {
		let mut lod_group = LodGroup::new();
		assert_eq!(lod_group.get_size(), 0.5);
		assert_eq!(lod_group.get_transition_margin(), 0.05);
		assert_eq!(lod_group.get_current_level(), None);
		assert_eq!(lod_group.get_forced_level(), None);
		assert_eq!(lod_group.get_level_count(), 0);
		lod_group.set_size(-1.0);
		lod_group.set_size(f64::NAN);
		lod_group.set_size(f64::INFINITY);
		assert_eq!(lod_group.get_size(), 0.5, "음수, NaN, 무한 크기는 무시");
		lod_group.set_transition_margin(1.0);
		lod_group.set_transition_margin(-0.1);
		assert_eq!(lod_group.get_transition_margin(), 0.05, "0 미만, 1 이상 여유는 무시");
		assert_eq!(lod_group.update(&create_camera(5.0)), 0, "단계가 없으면 끔 (단계 수 0)");
		assert!(lod_group.is_culled());
		let group = create_empty_group();
		assert_eq!(group.get_level_count(), 3);
		assert_eq!(group.get_level(1).map(|level| level.screen_relative_height), Some(0.2));
		assert!(group.get_level(3).is_none());
	}

	//==============================================================================
	/// 화면 높이 비율: 원근 시야각, 직교, 원 행렬, 배율.
	//==============================================================================
	#[test]
	fn screen_relative_height_perspective_orthographic_raw_and_bias() {
		let origin = Vector3::create(0.0, 0.0, 0.0);
		assert_eq!(LodGroup::calculate_screen_relative_height(&create_camera(10.0), origin, 1.0, 1.0), 0.1, "시야각 90 도, 반지름 1, 거리 10");
		let mut narrow_camera = Camera3D::new();
		narrow_camera.set_perspective(std::f64::consts::PI / 3.0, 0.1, 1000.0);
		narrow_camera.look_at(Vector3::create(0.0, 0.0, 10.0), origin, Vector3::up());
		let expected = 1.0 / (std::f64::consts::PI / 6.0).tan() / 10.0;
		assert!((LodGroup::calculate_screen_relative_height(&narrow_camera, origin, 1.0, 1.0) - expected).abs() < 1e-6, "시야각 60 도");
		let near_expected = 2.0 / (std::f64::consts::PI / 6.0).tan() / 5.0;
		assert!((LodGroup::calculate_screen_relative_height(&narrow_camera, Vector3::create(0.0, 0.0, 5.0), 2.0, 1.0) - near_expected).abs() < 1e-6, "기준 점이 가까우면 크다");
		assert_eq!(LodGroup::calculate_screen_relative_height(&create_camera(0.0), origin, 1.0, 1.0), f64::INFINITY, "거리 0 은 무한");
		let mut orthographic_camera = Camera3D::new();
		orthographic_camera.set_orthographic(20.0, 0.1, 5000.0);
		orthographic_camera.look_at(Vector3::create(0.0, 0.0, 10.0), origin, Vector3::up());
		let near_orthographic = LodGroup::calculate_screen_relative_height(&orthographic_camera, origin, 2.0, 1.0);
		orthographic_camera.look_at(Vector3::create(0.0, 0.0, 1000.0), origin, Vector3::up());
		let far_orthographic = LodGroup::calculate_screen_relative_height(&orthographic_camera, origin, 2.0, 1.0);
		assert!((near_orthographic - 0.2).abs() < 1e-6, "직교 보이는 높이 20, 반지름 2 ({})", near_orthographic);
		assert_eq!(far_orthographic, near_orthographic, "직교는 거리와 상관없음");
		let mut raw_camera = Camera3D::new();
		raw_camera.set_matrices(&Matrix4::create_look_at(Vector3::create(3.0, 4.0, 0.0), origin, Vector3::up()), &Matrix4::create_perspective(std::f64::consts::PI / 2.0, 1.0, 0.1, 100.0));
		assert!((LodGroup::calculate_screen_relative_height(&raw_camera, origin, 1.0, 1.0) - 0.2).abs() < 1e-6, "원 행렬 원근 (거리 5)");
		let mut raw_orthographic_camera = Camera3D::new();
		raw_orthographic_camera.set_matrices(&Matrix4::create_look_at(Vector3::create(0.0, 0.0, 10.0), origin, Vector3::up()), &Matrix4::create_orthographic(-8.0, 8.0, -4.5, 4.5, 0.1, 100.0));
		assert!((LodGroup::calculate_screen_relative_height(&raw_orthographic_camera, origin, 1.0, 1.0) - 2.0 / 9.0).abs() < 1e-6, "원 행렬 직교");
		assert_eq!(LodGroup::calculate_screen_relative_height(&create_camera(10.0), origin, 1.0, 2.0), 0.2, "배율 2 는 두 배");
	}

	//==============================================================================
	/// 단계 고르기: 가까우면 고운 단계, 멀면 거친 단계, 마지막 문턱 밑은 끔.
	//==============================================================================
	#[test]
	fn level_selection() {
		let mut lod_group = create_empty_group();
		assert_eq!(read_levels(&mut lod_group, &[1.0, 3.0, 10.0, 30.0, 1.0]), vec![0, 1, 2, 3, 0]);
		assert!(!lod_group.is_culled());
		assert!((lod_group.get_distance() - 1.0).abs() < 1e-12);
		assert_eq!(lod_group.get_screen_relative_height(), 1.0);
		let mut jump_group = create_empty_group();
		assert_eq!(read_levels(&mut jump_group, &[1.0, 30.0, 3.0]), vec![0, 3, 1], "여러 단계를 한 번에 건넘");
	}

	//==============================================================================
	/// 여유: 문턱을 여유만큼 넘어야 바뀐다. (기본 0.05, 0 이면 문턱에서 바로)
	//==============================================================================
	#[test]
	fn transition_margin() {
		let mut lod_group = create_empty_group();
		assert_eq!(read_levels(&mut lod_group, &[1.0 / 0.25, 1.0 / 0.195, 1.0 / 0.189, 1.0 / 0.205, 1.0 / 0.211]), vec![1, 1, 2, 2, 1]);
		let mut strict_group = create_empty_group();
		strict_group.set_transition_margin(0.0);
		assert_eq!(read_levels(&mut strict_group, &[1.0 / 0.25, 1.0 / 0.199, 1.0 / 0.201]), vec![1, 2, 1]);
		let mut wide_group = create_empty_group();
		wide_group.set_transition_margin(0.2);
		assert_eq!(read_levels(&mut wide_group, &[1.0 / 0.25, 1.0 / 0.17, 1.0 / 0.155, 1.0 / 0.23, 1.0 / 0.245]), vec![1, 1, 2, 2, 1]);
	}

	//==============================================================================
	/// 노드 켜고 끄기: 처음 맞출 때 다른 단계 노드를 끄고, 바뀔 때만 바꾸고, 여러 단계에 든 노드는 켠 채로, 끔이면 모두 끈다.
	//==============================================================================
	#[test]
	fn node_visibility_in_tree() {
		let mut node_tree = NodeTree::new();
		let root_id = node_tree.get_root_id();
		let high_id = node_tree.create_child(root_id, "high");
		let middle_id = node_tree.create_child(root_id, "middle");
		let low_id = node_tree.create_child(root_id, "low");
		let shared_id = node_tree.create_child(root_id, "shared");
		let mut lod_group = create_group([vec![high_id, shared_id], vec![middle_id, shared_id], vec![low_id]]);
		let read_visibility = |node_tree: &NodeTree| [high_id, middle_id, low_id, shared_id].iter().map(|node_id| if node_tree[*node_id].is_visible() { '1' } else { '0' }).collect::<String>();
		lod_group.update_in_tree(&create_camera(1.0), &mut node_tree);
		assert_eq!(read_visibility(&node_tree), "1001");
		lod_group.update_in_tree(&create_camera(3.0), &mut node_tree);
		assert_eq!(read_visibility(&node_tree), "0101");
		node_tree[middle_id].set_visible(false);
		lod_group.update_in_tree(&create_camera(3.1), &mut node_tree);
		assert_eq!(read_visibility(&node_tree), "0001", "단계가 그대로면 게임이 바꾼 보이기를 둔다");
		lod_group.update_in_tree(&create_camera(10.0), &mut node_tree);
		assert_eq!(read_visibility(&node_tree), "0010");
		lod_group.update_in_tree(&create_camera(30.0), &mut node_tree);
		assert_eq!(read_visibility(&node_tree), "0000");
		lod_group.update_in_tree(&create_camera(1.0), &mut node_tree);
		assert_eq!(read_visibility(&node_tree), "1001");
		lod_group.set_levels(vec![LodLevel::new(0.1, vec![low_id])]);
		assert_eq!(lod_group.get_current_level(), None, "단계를 바꾸면 다시 고름");
		lod_group.update_in_tree(&create_camera(1.0), &mut node_tree);
		assert_eq!(read_visibility(&node_tree), "1011", "새 단계 목록의 노드만 맞추고 빠진 노드는 그대로");
		// 고르기만 하는 update 뒤에는 다음 update_in_tree 가 맞춘다.
		lod_group.update(&create_camera(30.0));
		assert_eq!(read_visibility(&node_tree), "1011");
		lod_group.update_in_tree(&create_camera(30.0), &mut node_tree);
		assert_eq!(read_visibility(&node_tree), "1001");
	}

	//==============================================================================
	/// 강제 단계: 카메라와 상관없이, 단계 수 이상은 끔, None 이면 풀림.
	//==============================================================================
	#[test]
	fn forced_level() {
		let mut node_tree = NodeTree::new();
		let root_id = node_tree.get_root_id();
		let high_id = node_tree.create_child(root_id, "high");
		let low_id = node_tree.create_child(root_id, "low");
		let mut lod_group = create_group([vec![high_id], Vec::new(), vec![low_id]]);
		assert_eq!(lod_group.update_in_tree(&create_camera(30.0), &mut node_tree), 3);
		lod_group.force_level(Some(0));
		assert_eq!(lod_group.get_forced_level(), Some(0));
		assert_eq!(lod_group.update_in_tree(&create_camera(30.0), &mut node_tree), 0);
		assert!(node_tree[high_id].is_visible());
		lod_group.force_level(Some(99));
		assert_eq!(lod_group.update_in_tree(&create_camera(1.0), &mut node_tree), 3);
		assert!(lod_group.is_culled() && !node_tree[high_id].is_visible() && !node_tree[low_id].is_visible());
		lod_group.force_level(None);
		assert_eq!(lod_group.get_forced_level(), None);
		assert_eq!(lod_group.update_in_tree(&create_camera(10.0), &mut node_tree), 2);
		assert!(node_tree[low_id].is_visible());
	}

	//==============================================================================
	/// 엔진 프레임마다 한 번: 같은 프레임의 둘째 카메라는 고르지 않고, 엔진 배율을 곱한다.
	//==============================================================================
	#[test]
	fn once_per_engine_frame_and_lod_bias() {
		let engine = Engine::new(EngineConfiguration::new());
		engine.frame_number.set(5);
		let mut lod_group = create_empty_group();
		assert_eq!(lod_group.update(&create_camera(1.0)), 0);
		assert_eq!(lod_group.update(&create_camera(30.0)), 0, "같은 프레임의 둘째 카메라는 고르지 않음");
		assert!((lod_group.get_distance() - 1.0).abs() < 1e-12, "거리도 주 카메라 것");
		engine.frame_number.set(6);
		assert_eq!(lod_group.update(&create_camera(30.0)), 3);
		lod_group.force_level(Some(1));
		assert_eq!(lod_group.update(&create_camera(30.0)), 1, "같은 프레임이라도 강제 단계는 바로");
		lod_group.force_level(None);
		engine.frame_number.set(7);
		engine.set_lod_bias(2.0);
		assert_eq!(lod_group.update(&create_camera(3.0)), 0);
		assert!((lod_group.get_screen_relative_height() - 2.0 / 3.0).abs() < 1e-12);
		engine.frame_number.set(8);
		engine.set_lod_bias(0.5);
		assert_eq!(lod_group.update(&create_camera(3.0)), 2);
		engine.set_lod_bias(f64::NAN);
		assert_eq!(engine.get_lod_bias(), 1.0, "잘못된 배율은 1");
	}

	//==============================================================================
	/// 교차 페이드: 시작, 가운데, 끝의 페이드 값, 두 단계의 값은 크기가 같고 부호가 엇갈림, 바꾸는 동안 두 단계 노드를 켬, 되돌아오기, 끔으로와 끔에서, None 으로 끝내기.
	/// (원본 lodgroup.test.mjs 의 같은 절, 같은 시간과 같은 값)
	//==============================================================================
	#[test]
	fn cross_fade() {
		let engine = Engine::new(EngineConfiguration::new());
		engine.get_time_manager_mut().set_maximum_time_delta(100.0);
		engine.get_time_manager_mut().update(0.0);
		let mut node_tree = NodeTree::new();
		let root_id = node_tree.get_root_id();
		let node_list = [node_tree.create_child(root_id, "high"), node_tree.create_child(root_id, "middle"), node_tree.create_child(root_id, "low")];
		let mut lod_group = create_group([vec![node_list[0]], vec![node_list[1]], vec![node_list[2]]]);
		let read_fades = |lod_group: &LodGroup| [0, 1, 2, 3].map(|level_index| lod_group.get_level_fade(level_index));
		let read_nodes = |node_tree: &NodeTree| node_list.iter().map(|node_id| if node_tree[*node_id].is_visible() { '1' } else { '0' }).collect::<String>();
		let mut frame_number = 0;
		let mut step = |lod_group: &mut LodGroup, node_tree: &mut NodeTree, time: f64, distance: f64| {
			frame_number += 1;
			engine.frame_number.set(frame_number);
			engine.get_time_manager_mut().update(time);
			lod_group.update_in_tree(&create_camera(distance), node_tree)
		};
		assert_eq!(lod_group.get_fade_mode(), LodFadeMode::None, "꼴 기본 None");
		assert_eq!(lod_group.get_cross_fade_duration(), 0.5, "교차 페이드 길이 기본 0.5 초");
		lod_group.set_cross_fade_duration(-1.0);
		lod_group.set_cross_fade_duration(f64::NAN);
		lod_group.set_cross_fade_duration(f64::INFINITY);
		assert_eq!(lod_group.get_cross_fade_duration(), 0.5, "음수, NaN, 무한 길이는 무시");
		assert_eq!(read_fades(&lod_group), [0.0; 4], "고르기 앞은 모두 0");
		lod_group.set_fade_mode(LodFadeMode::CrossFade);
		assert_eq!(step(&mut lod_group, &mut node_tree, 0.0, 1.0), 0, "처음 고르기");
		assert_eq!(read_fades(&lod_group), [1.0, 0.0, 0.0, 0.0], "처음은 바꾸지 않음");
		assert_eq!(step(&mut lod_group, &mut node_tree, 1.0, 3.0), 1, "단계 1 로");
		assert_eq!(read_fades(&lod_group), [1.0, -1.0, 0.0, 0.0], "시작: 나가는 단계 1, 들어오는 단계 -1");
		assert_eq!(read_nodes(&node_tree), "110", "바꾸는 동안 두 단계 노드를 켬");
		step(&mut lod_group, &mut node_tree, 1.125, 3.0);
		assert_eq!(read_fades(&lod_group), [0.75, -0.75, 0.0, 0.0], "진행 0.25");
		step(&mut lod_group, &mut node_tree, 1.25, 3.0);
		assert_eq!(lod_group.get_level_fade(0), -lod_group.get_level_fade(1), "가운데: 크기가 같고 부호가 엇갈림 (서로 엇갈린 디더)");
		assert_eq!(lod_group.get_level_fade(0) + (1.0 + lod_group.get_level_fade(1)), 1.0, "보이는 몫의 합은 1");
		assert_eq!(read_nodes(&node_tree), "110", "가운데도 두 단계 노드");
		step(&mut lod_group, &mut node_tree, 1.5, 3.0);
		assert_eq!(read_fades(&lod_group), [0.0, 1.0, 0.0, 0.0], "끝: 지금 단계만 1");
		assert_eq!(read_nodes(&node_tree), "010", "끝나면 나가는 단계 노드를 끔");
		// 되돌아오기.
		step(&mut lod_group, &mut node_tree, 2.0, 1.0);
		assert_eq!(read_fades(&lod_group), [-1.0, 1.0, 0.0, 0.0], "단계 0 으로 시작");
		step(&mut lod_group, &mut node_tree, 2.1875, 1.0);
		assert_eq!(read_fades(&lod_group), [-0.625, 0.625, 0.0, 0.0], "진행 0.375");
		assert_eq!(lod_group.update_in_tree(&create_camera(3.0), &mut node_tree), 0, "같은 프레임에 다시 부르면 고르지 않음");
		assert_eq!(read_fades(&lod_group), [-0.625, 0.625, 0.0, 0.0], "같은 프레임은 진행도 그대로");
		assert_eq!(step(&mut lod_group, &mut node_tree, 2.1875, 3.0), 1, "다음 프레임에 단계 1 로 되돌아옴");
		assert_eq!(read_fades(&lod_group), [0.375, -0.375, 0.0, 0.0], "되돌아오면 두 단계를 맞바꾸고 보이는 몫이 이어짐 (단계 0 은 0.375 그대로)");
		assert_eq!(read_nodes(&node_tree), "110", "되돌아오는 동안 두 단계 노드");
		step(&mut lod_group, &mut node_tree, 2.5, 3.0);
		assert_eq!(read_fades(&lod_group), [0.0, 1.0, 0.0, 0.0], "되돌아온 바꾸기의 끝");
		// 끔으로, 끔에서.
		assert_eq!(step(&mut lod_group, &mut node_tree, 3.0, 30.0), 3, "끔으로");
		assert!(lod_group.is_culled(), "끔으로 바꾸는 동안도 is_culled");
		assert_eq!(read_fades(&lod_group), [0.0, 1.0, 0.0, 0.0], "끔으로: 마지막 단계가 나간다");
		assert_eq!(read_nodes(&node_tree), "010", "끔으로 바꾸는 동안 나가는 단계 노드는 켬");
		step(&mut lod_group, &mut node_tree, 3.25, 30.0);
		assert_eq!(read_fades(&lod_group), [0.0, 0.5, 0.0, 0.0], "끔으로 진행 0.5");
		step(&mut lod_group, &mut node_tree, 3.5, 30.0);
		assert_eq!((read_fades(&lod_group), read_nodes(&node_tree)), ([0.0; 4], "000".to_string()), "끔으로 끝");
		assert_eq!(step(&mut lod_group, &mut node_tree, 4.0, 10.0), 2, "끔에서 단계 2 로");
		assert_eq!((read_fades(&lod_group), read_nodes(&node_tree)), ([0.0, 0.0, -1.0, 0.0], "001".to_string()), "끔에서: 들어오는 단계만");
		step(&mut lod_group, &mut node_tree, 4.25, 10.0);
		assert_eq!(lod_group.get_level_fade(2), -0.5, "끔에서 진행 0.5");
		lod_group.set_fade_mode(LodFadeMode::None);
		assert_eq!(read_fades(&lod_group), [0.0, 0.0, 1.0, 0.0], "None 으로 바꾸면 바로 끝");
		// 길이 0 은 바로 바뀐다.
		lod_group.set_fade_mode(LodFadeMode::CrossFade);
		lod_group.set_cross_fade_duration(0.0);
		step(&mut lod_group, &mut node_tree, 5.0, 1.0);
		assert_eq!((read_fades(&lod_group), read_nodes(&node_tree)), ([1.0, 0.0, 0.0, 0.0], "100".to_string()), "길이 0 은 바로");
	}

	//==============================================================================
	/// 교차 페이드: 엔진이 없으면 시간이 흐르지 않아 바로 바뀐다.
	//==============================================================================
	#[test]
	fn cross_fade_without_engine() {
		let mut lod_group = create_empty_group();
		lod_group.set_fade_mode(LodFadeMode::CrossFade);
		read_levels(&mut lod_group, &[1.0, 3.0]);
		assert_eq!([0, 1, 2, 3].map(|level_index| lod_group.get_level_fade(level_index)), [0.0, 1.0, 0.0, 0.0], "엔진이 없으면 바로");
	}

	//==============================================================================
	/// 툰 모형의 경계: 경계 구를 모형 행렬로 옮기고 반지름에 가장 큰 축 길이를 곱한다.
	//==============================================================================
	#[test]
	fn transformed_mesh_bounds() {
		let mut model_matrix = Matrix4::create_translation(10.0, 0.0, 0.0);
		model_matrix.scale(3.0, 1.0, 2.0);
		let (center, radius) = read_transformed_bounds([0.0, 1.0, 0.0], 2.0, &model_matrix.read_elements());
		assert_eq!(center, [10.0, 1.0, 0.0]);
		assert_eq!(radius, 6.0);
	}
}

//==============================================================================
/// GL 시험. (원본 lodgroupchrome.test.mjs 의 짝, 창 없는 GL 컨텍스트)
//==============================================================================
#[cfg(all(test, target_os = "macos"))]
mod gltests {
	use super::*;
	use crate::core::glcontext::GlContext;
	use crate::graphics3d::toon::toondrawqueue::ToonDrawQueue;
	use crate::graphics3d::toon::toonrenderer::{ToonDrawOptions, ToonRenderer};
	use crate::graphics3d::shadowmap::{ShadowMap, ShadowUpdateMode};
	use crate::{create_box_geometry, create_sphere_geometry, MeshBuilder, ToonPartOptions};

	const SIZE: i32 = 96;

	//==============================================================================
	/// 그린 결과. (단계, 켜진 노드, 그린 수, 드로 콜 수, 화소 해시)
	//==============================================================================
	struct Drawn {
		level: usize,
		visible_nodes: String,
		drawn_object_count: u32,
		draw_call_count: u32,
		hash: u64,
	}

	//==============================================================================
	/// 시험용 판을 만들어 묶는다. (RGBA8 색, 깊이 24)
	//==============================================================================
	fn create_framebuffer(gl: &GlContext, raw: &glow::Context) -> glow::Framebuffer {
		use glow::HasContext;
		unsafe {
			let color_texture = crate::core::glstatecache::create_texture(gl).unwrap();
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(color_texture));
			gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, SIZE, SIZE, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
			let depth = gl.create_renderbuffer().unwrap();
			raw.bind_renderbuffer(glow::RENDERBUFFER, Some(depth));
			gl.renderbuffer_storage(glow::RENDERBUFFER, glow::DEPTH_COMPONENT24, SIZE, SIZE);
			let framebuffer = crate::core::glstatecache::create_framebuffer(gl).unwrap();
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(framebuffer));
			raw.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(color_texture), 0);
			raw.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::RENDERBUFFER, Some(depth));
			assert_eq!(raw.check_framebuffer_status(glow::FRAMEBUFFER), glow::FRAMEBUFFER_COMPLETE);
			framebuffer
		}
	}

	//==============================================================================
	/// 모형들을 그리고 통계와 화소 해시를 읽는다.
	//==============================================================================
	fn draw_meshes(gl: &GlContext, raw: &glow::Context, framebuffer: glow::Framebuffer, renderer: &mut ToonRenderer, camera: &Camera3D, mesh_list: &[&ToonMesh]) -> (u32, u32, u64) {
		use glow::HasContext;
		unsafe {
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(framebuffer));
			crate::core::glstatecache::viewport(gl, 0, 0, SIZE, SIZE);
			raw.clear_color(0.1, 0.1, 0.1, 1.0);
			raw.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
		}
		let model_matrix = Matrix4::create_identity();
		let mut queue = ToonDrawQueue::new();
		for mesh in mesh_list {
			queue.add_mesh(mesh, &model_matrix, ToonDrawOptions::default());
		}
		queue.draw(gl, renderer, camera);
		let statistics = renderer.get_frame_statistics();
		let mut pixels = vec![0u8; (SIZE * SIZE * 4) as usize];
		unsafe {
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(framebuffer));
			raw.read_pixels(0, 0, SIZE, SIZE, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
		}
		let hash = pixels.iter().fold(0xcbf29ce484222325u64, |hash, &byte| (hash ^ byte as u64).wrapping_mul(0x100000001b3));
		(statistics.drawn_object_count, statistics.draw_call_count, hash)
	}

	//==============================================================================
	/// 카메라를 밀고 당기며 고른 단계, 켜진 노드, 그린 수와 드로 콜 수, 강제 단계의 모형, LodGroup 없이 그린 화면과 같은지 본다.
	//==============================================================================
	#[test]
	fn dolly_levels_draw_counts_and_pixels() {
		let Some(glow_context) = crate::core::glstatecache::tests::create_surfaceless_context() else {
			panic!("창 없는 GL 컨텍스트를 짓지 못함");
		};
		crate::core::glstatecache::attach(&glow_context);
		let gl: &GlContext = &glow_context;
		let raw = gl.read_opengl("raw");
		let framebuffer = create_framebuffer(gl, raw);
		let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
		let create_mesh = |renderer: &mut ToonRenderer, geometry: &crate::ToonGeometry| {
			let mut builder = MeshBuilder::new();
			builder.add_part(geometry, &Matrix4::create_identity(), "#e0a070", ToonPartOptions::default());
			renderer.create_mesh(gl, &builder.read_arrays()).expect("모형")
		};
		let mesh_list = [create_mesh(&mut renderer, &create_sphere_geometry(1.0, 32, 24, std::f64::consts::PI)), create_mesh(&mut renderer, &create_sphere_geometry(1.0, 10, 6, std::f64::consts::PI)), create_mesh(&mut renderer, &create_box_geometry(1.6, 1.6, 1.6))];
		let mut node_tree = NodeTree::new();
		let root_id = node_tree.get_root_id();
		let node_list = [node_tree.create_child(root_id, "high"), node_tree.create_child(root_id, "middle"), node_tree.create_child(root_id, "low")];
		let mut lod_group = LodGroup::new();
		lod_group.set_levels(vec![LodLevel::new(0.5, vec![node_list[0]]), LodLevel::new(0.2, vec![node_list[1]]), LodLevel::new(0.05, vec![node_list[2]])]);
		lod_group.set_bounds_from_mesh(&mesh_list[0], &Matrix4::create_identity());
		assert!(lod_group.get_size() > 0.99 && lod_group.get_size() < 1.01, "모형 경계로 기준 크기 ({})", lod_group.get_size());
		let mut camera = Camera3D::new();
		camera.set_perspective(std::f64::consts::PI / 2.0, 0.1, 100.0);
		camera.set_aspect_ratio(1.0);
		let draw_level = |lod_group: &mut LodGroup, node_tree: &mut NodeTree, renderer: &mut ToonRenderer, camera: &Camera3D| {
			let level = lod_group.update_in_tree(camera, node_tree);
			let selected: Vec<&ToonMesh> = mesh_list.get(level).into_iter().collect();
			let (drawn_object_count, draw_call_count, hash) = draw_meshes(gl, raw, framebuffer, renderer, camera, &selected);
			let visible_nodes = node_list.iter().map(|node_id| if node_tree[*node_id].is_visible() { '1' } else { '0' }).collect::<String>();
			Drawn { level, visible_nodes, drawn_object_count, draw_call_count, hash }
		};
		let move_camera = |camera: &mut Camera3D, distance: f64| {
			camera.look_at(Vector3::create(0.0, 0.0, distance), Vector3::create(0.0, 0.0, 0.0), Vector3::up());
		};

		// 1. 밀고 당기기.
		let mut dolly_list = Vec::new();
		for distance in [1.5, 3.0, 8.0, 40.0, 8.0, 3.0, 1.5] {
			move_camera(&mut camera, distance);
			dolly_list.push(draw_level(&mut lod_group, &mut node_tree, &mut renderer, &camera));
		}
		let level_text = dolly_list.iter().map(|drawn| drawn.level.to_string()).collect::<Vec<_>>().join(",");
		assert_eq!(level_text, "0,1,2,3,2,1,0");
		let visible_text = dolly_list.iter().map(|drawn| drawn.visible_nodes.clone()).collect::<Vec<_>>().join(",");
		assert_eq!(visible_text, "100,010,001,000,001,010,100");
		for drawn in &dolly_list {
			if drawn.level == 3 {
				assert!(drawn.drawn_object_count == 0 && drawn.draw_call_count == 0, "끔은 그리지 않음 ({} {})", drawn.drawn_object_count, drawn.draw_call_count);
			}
			else {
				assert!(drawn.drawn_object_count == 1 && drawn.draw_call_count > 0, "단계 {} 는 모형 하나 ({} {})", drawn.level, drawn.drawn_object_count, drawn.draw_call_count);
			}
		}
		assert!(dolly_list[0].hash == dolly_list[6].hash && dolly_list[1].hash == dolly_list[5].hash, "같은 거리의 같은 단계는 같은 화면");

		// 2. 같은 카메라의 강제 단계.
		move_camera(&mut camera, 3.0);
		let mut forced_list = Vec::new();
		for level_index in 0..4usize {
			lod_group.force_level(Some(level_index));
			forced_list.push(draw_level(&mut lod_group, &mut node_tree, &mut renderer, &camera));
		}
		lod_group.force_level(None);
		assert!(forced_list[0].hash != forced_list[1].hash && forced_list[1].hash != forced_list[2].hash && forced_list[0].hash != forced_list[2].hash, "강제 단계 0, 1, 2 는 서로 다른 모형");
		assert!(forced_list[3].level == 3 && forced_list[3].drawn_object_count == 0);
		assert_eq!(forced_list[1].hash, dolly_list[1].hash, "강제 단계 1 은 카메라로 고른 단계 1 과 같은 화면");

		// 3. LodGroup 없이 같은 모형을 그린 화면.
		move_camera(&mut camera, 1.5);
		let lod_drawn = draw_level(&mut lod_group, &mut node_tree, &mut renderer, &camera);
		let (_, _, direct_hash) = draw_meshes(gl, raw, framebuffer, &mut renderer, &camera, &[&mesh_list[0]]);
		assert!(lod_drawn.level == 0 && lod_drawn.hash == direct_hash, "LodGroup 으로 고른 화면은 LodGroup 없이 그린 화면과 바이트까지 같음");
		assert_eq!(unsafe { gl.get_error() }, 0, "GL 오류");
		let [high_mesh, middle_mesh, low_mesh] = mesh_list;
		renderer.delete_mesh(gl, high_mesh);
		renderer.delete_mesh(gl, middle_mesh);
		renderer.delete_mesh(gl, low_mesh);
		renderer.destroy(gl);
	}

	//==============================================================================
	/// 화소마다 덮었는지 읽는다. (검정이 아니면 1)
	//==============================================================================
	fn read_cover(gl: &GlContext, raw: &glow::Context, framebuffer: glow::Framebuffer) -> (Vec<u8>, u64) {
		use glow::HasContext;
		let mut pixels = vec![0u8; (SIZE * SIZE * 4) as usize];
		unsafe {
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(framebuffer));
			raw.read_pixels(0, 0, SIZE, SIZE, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
		}
		let cover = pixels.chunks(4).map(|pixel| if pixel[0] != 0 || pixel[1] != 0 || pixel[2] != 0 { 1 } else { 0 }).collect();
		let hash = pixels.iter().fold(0xcbf29ce484222325u64, |hash, &byte| (hash ^ byte as u64).wrapping_mul(0x100000001b3));
		(cover, hash)
	}

	//==============================================================================
	/// 4x4 바이어 문턱. (TOON_LOD_FADE_GLSL 과 같은 셈)
	//==============================================================================
	fn read_bayer_threshold(x: i32, y: i32) -> f64 {
		let crossed = (x ^ y) & 3;
		let dither_index = ((crossed & 1) << 3) | ((y & 1) << 2) | (crossed & 2) | ((y >> 1) & 1);
		(dither_index as f64 + 0.5) / 16.0
	}

	//==============================================================================
	/// LOD 교차 페이드 디더를 본다. (원본 tests/graphics3d/lodgroupchrome.test.mjs 4 와 같은 장면, 같은 값)
	/// - 화면을 다 덮는 상자를 lod_fade f 와 -f 로 따로 그리면 두 화소 묶음이 겹치지도 비지도 않고(f 0.3, 0.5, 0.8), 남는 화소가 바이어 문턱 그대로다.
	/// - lod_fade 1 은 주지 않은 것과 같은 화면, 0 은 아무것도 남기지 않는다.
	/// - 해 그림자가 바닥에 남긴 화소 수는 lod_fade 0.5 면 1 의 것보다 적고 0 보다 많다. (그림자 깊이도 디더로 지운다, 원본은 72, 14, 0)
	//==============================================================================
	#[test]
	fn cross_fade_dither_cover_and_shadow() {
		use glow::HasContext;
		let Some(glow_context) = crate::core::glstatecache::tests::create_surfaceless_context() else {
			panic!("창 없는 GL 컨텍스트를 짓지 못함");
		};
		crate::core::glstatecache::attach(&glow_context);
		let gl: &GlContext = &glow_context;
		let raw = gl.read_opengl("raw");
		let framebuffer = create_framebuffer(gl, raw);
		let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
		let create_mesh = |renderer: &mut ToonRenderer, geometry: &crate::ToonGeometry, color: &str| {
			let mut builder = MeshBuilder::new();
			builder.add_part(geometry, &Matrix4::create_identity(), color, ToonPartOptions::default());
			renderer.create_mesh(gl, &builder.read_arrays()).expect("모형")
		};
		let wall_mesh = create_mesh(&mut renderer, &create_box_geometry(40.0, 40.0, 1.0), "#e0a070");
		let mut camera = Camera3D::new();
		camera.set_perspective(std::f64::consts::PI / 2.0, 0.1, 100.0);
		camera.set_aspect_ratio(1.0);
		camera.look_at(Vector3::create(0.0, 0.0, 3.0), Vector3::create(0.0, 0.0, 0.0), Vector3::up());
		let model_matrix = Matrix4::create_identity();
		let draw_cover = |renderer: &mut ToonRenderer, options: ToonDrawOptions| {
			unsafe {
				crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(framebuffer));
				crate::core::glstatecache::viewport(gl, 0, 0, SIZE, SIZE);
				raw.clear_color(0.0, 0.0, 0.0, 1.0);
				raw.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
			}
			let mut queue = ToonDrawQueue::new();
			queue.add_mesh(&wall_mesh, &model_matrix, options);
			queue.draw(gl, renderer, &camera);
			read_cover(gl, raw, framebuffer)
		};
		let (full_cover, full_hash) = draw_cover(&mut renderer, ToonDrawOptions::default());
		let (_, one_hash) = draw_cover(&mut renderer, ToonDrawOptions { lod_fade: 1.0, ..ToonDrawOptions::default() });
		let (zero_cover, _) = draw_cover(&mut renderer, ToonDrawOptions { lod_fade: 0.0, ..ToonDrawOptions::default() });
		let size = SIZE as usize;
		for fade in [0.3, 0.5, 0.8] {
			let (fade_in, _) = draw_cover(&mut renderer, ToonDrawOptions { lod_fade: fade, ..ToonDrawOptions::default() });
			let (fade_out, _) = draw_cover(&mut renderer, ToonDrawOptions { lod_fade: -fade, ..ToonDrawOptions::default() });
			let mut full_count = 0;
			let mut in_count = 0;
			let mut overlap_count = 0;
			let mut hole_count = 0;
			let mut pattern_miss_count = 0;
			for y in 0..size {
				for x in 0..size {
					let index = y * size + x;
					full_count += full_cover[index] as usize;
					in_count += fade_in[index] as usize;
					overlap_count += (fade_in[index] & fade_out[index]) as usize;
					hole_count += (full_cover[index] & (1 - (fade_in[index] | fade_out[index]))) as usize;
					let is_kept = if read_bayer_threshold(x as i32, y as i32) < fade { 1 } else { 0 };
					pattern_miss_count += (fade_in[index] != (full_cover[index] & is_kept)) as usize;
				}
			}
			assert_eq!(full_count, size * size, "lod_fade {}: 상자가 화면을 다 덮음", fade);
			assert!(overlap_count == 0 && hole_count == 0, "lod_fade {} 와 {}: 겹치지도 비지도 않음 (겹침 {}, 빔 {})", fade, -fade, overlap_count, hole_count);
			assert_eq!(pattern_miss_count, 0, "lod_fade {}: 남는 화소가 바이어 문턱 그대로", fade);
			let kept_cell_count = (0..16).filter(|dither_index| (*dither_index as f64 + 0.5) / 16.0 < fade).count();
			assert_eq!(in_count, size * size * kept_cell_count / 16, "lod_fade {}: 남는 몫 {}/16", fade, kept_cell_count);
		}
		assert_eq!(full_hash, one_hash, "lod_fade 1 은 주지 않은 것과 같은 화면");
		assert_eq!(zero_cover.iter().map(|&value| value as usize).sum::<usize>(), 0, "lod_fade 0 은 아무것도 남기지 않음");

		// 밉맵이 있는 알파 시험 그림. (디더가 텍스처를 읽기 전에 버리면 먼 밉이 읽혀 화소가 빠진다, 원본 시험의 5)
		let stripe_pixels: Vec<u8> = (0..128 * 128).flat_map(|index| [200, 200, 200, if index % 8 < 3 { 255 } else { 0 }]).collect();
		let stripe_texture = renderer.create_texture(gl, 128, 128, &stripe_pixels, crate::ToonTextureOptions::default()).expect("줄무늬");
		let stripe_material = crate::UnlitMaterial::new(crate::UnlitMaterialOptions { base_color_texture: Some(stripe_texture), ..crate::UnlitMaterialOptions::default() });
		stripe_material.get_material_base().set_alpha_cutoff(0.5);
		let mut plane_options = crate::CrossPlaneOptions::default();
		plane_options.width = 6.0;
		plane_options.height = 7.0;
		let stripe_mesh = renderer.create_mesh(gl, &crate::create_cross_plane_arrays(&plane_options)).expect("십자 판");
		let mut stripe_camera = Camera3D::new();
		stripe_camera.set_perspective(std::f64::consts::PI / 2.0, 0.1, 100.0);
		stripe_camera.set_aspect_ratio(1.0);
		stripe_camera.look_at(Vector3::create(0.0, 0.7, 5.0), Vector3::create(0.0, 0.7, 0.0), Vector3::up());
		let draw_stripe = |renderer: &mut ToonRenderer, lod_fade: f64| {
			unsafe {
				crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(framebuffer));
				crate::core::glstatecache::viewport(gl, 0, 0, SIZE, SIZE);
				raw.clear_color(0.0, 0.0, 0.0, 1.0);
				raw.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
			}
			let mut queue = ToonDrawQueue::new();
			queue.add_mesh(&stripe_mesh, &model_matrix, ToonDrawOptions { mesh_material: Some(&stripe_material), lod_fade, ..ToonDrawOptions::default() });
			queue.draw(gl, renderer, &stripe_camera);
			read_cover(gl, raw, framebuffer).0
		};
		let stripe_cover = draw_stripe(&mut renderer, 1.0);
		assert!(stripe_cover.iter().map(|&value| value as usize).sum::<usize>() > 100, "줄무늬가 보임");
		for fade in [0.3, 0.5, 0.8] {
			let fade_in = draw_stripe(&mut renderer, fade);
			let fade_out = draw_stripe(&mut renderer, -fade);
			let miss_count = (0..size * size).filter(|&index| stripe_cover[index] != fade_in[index] | fade_out[index]).count();
			assert_eq!(miss_count, 0, "알파 시험 그림의 lod_fade {}: 빠지는 화소 없음", fade);
		}
		renderer.delete_mesh(gl, stripe_mesh);

		// 해 그림자. (해가 비스듬히 비추는 바닥 위 상자, 그림자 드리우기를 끈 같은 그리기와 다른 화소 = 그림자)
		let ground_mesh = create_mesh(&mut renderer, &create_box_geometry(12.0, 0.2, 12.0), "#d0d0d0");
		let caster_mesh = create_mesh(&mut renderer, &create_box_geometry(1.0, 1.0, 1.0), "#e0a070");
		let mut shadow_map = ShadowMap::new(gl, 512).expect("그림자 판");
		shadow_map.set_update_mode(ShadowUpdateMode::EveryFrame, 1);
		shadow_map.update_light_matrix(Vector3::create(0.0, 0.0, 0.0), Vector3::create(-1.0, -1.0, 0.0), 8.0, 0.5, 40.5);
		renderer.set_sun_direction([-1.0, -1.0, 0.0]);
		let mut shadow_camera = Camera3D::new();
		shadow_camera.set_perspective(std::f64::consts::PI / 2.0, 0.1, 100.0);
		shadow_camera.set_aspect_ratio(1.0);
		shadow_camera.look_at(Vector3::create(0.0, 8.0, 0.01), Vector3::create(0.0, 0.0, 0.0), Vector3::up());
		let ground_matrix = Matrix4::create_translation(0.0, -0.1, 0.0);
		let caster_matrix = Matrix4::create_translation(0.0, 2.0, 0.0);
		let read_shadow_pixels = |renderer: &mut ToonRenderer, lod_fade: f64, casts_shadow: bool| {
			let mut queue = ToonDrawQueue::new();
			queue.add_mesh(&ground_mesh, &ground_matrix, ToonDrawOptions::default());
			queue.add_mesh(&caster_mesh, &caster_matrix, ToonDrawOptions { lod_fade, casts_shadow, ..ToonDrawOptions::default() });
			queue.draw_shadows(gl, renderer, &shadow_map);
			renderer.set_shadow(Some(&shadow_map), 0.8);
			unsafe {
				crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(framebuffer));
				crate::core::glstatecache::viewport(gl, 0, 0, SIZE, SIZE);
				raw.clear_color(0.0, 0.0, 0.0, 1.0);
				raw.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
			}
			queue.draw(gl, renderer, &shadow_camera);
			let mut pixels = vec![0u8; (SIZE * SIZE * 4) as usize];
			unsafe {
				crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(framebuffer));
				raw.read_pixels(0, 0, SIZE, SIZE, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
			}
			pixels
		};
		let mut shadow_count_list = Vec::new();
		for lod_fade in [1.0, 0.5, 0.0] {
			let shadowed = read_shadow_pixels(&mut renderer, lod_fade, true);
			let unshadowed = read_shadow_pixels(&mut renderer, lod_fade, false);
			shadow_count_list.push(shadowed.chunks(4).zip(unshadowed.chunks(4)).filter(|(left, right)| left[..3] != right[..3]).count());
		}
		let [full_shadow_count, half_shadow_count, zero_shadow_count] = [shadow_count_list[0], shadow_count_list[1], shadow_count_list[2]];
		assert!(full_shadow_count > 0 && half_shadow_count > 0 && half_shadow_count < full_shadow_count && zero_shadow_count == 0, "그림자도 디더로 줄어듦 (lod_fade 1, 0.5, 0 의 그림자 화소 {:?})", shadow_count_list);
		eprintln!("LOD 교차 페이드 그림자 화소 {:?}", shadow_count_list);
		assert_eq!(unsafe { glow_context.get_error() }, 0, "GL 오류");
		shadow_map.destroy(gl);
		renderer.delete_mesh(gl, wall_mesh);
		renderer.delete_mesh(gl, ground_mesh);
		renderer.delete_mesh(gl, caster_mesh);
		renderer.destroy(gl);
	}
}
