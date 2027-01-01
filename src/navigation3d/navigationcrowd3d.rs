//==============================================================================
//! 무리. (길을 따라가며 서로 피하는 에이전트들)
//! - 원본 src/navigation3d/navigationcrowd3d.js 와 같은 API, 같은 셈이다.
//! - 원본과 다른 점: 원본의 getAgent 가 주는 객체는 늘 같은 것이라 들고 있어도 되지만, 여기서는 번호를 들고 get_agent, get_agent_mut 로 꺼내 쓴다.
//==============================================================================
use super::navigationavoidance3d::{NavigationEncounter3D, NavigationPlaneSet3D};
use super::navigationmesh3d::NavigationMesh3D;
use super::navigationquery3d::{cast_ray, collect_walls, find_corridor, move_along_surface, pull_string, NavigationCorridor3D, NavigationPathPoint3D, NavigationPoint3D, NavigationQueryFilter3D};
use super::navigationtile3d::{compute_segment_amount, POLYGON_RANGE};
use crate::base::vector3::Vector3;
use crate::physics3d::physicsmath3d::{choose_usable_number, is_usable_number, is_usable_vector};
use crate::base::jsmath::{js_max, js_min};
use std::cmp::Ordering;

/// 한 걸음에 겹침을 밀어내는 되풀이.
const SEPARATION_ITERATIONS: usize = 4;
/// 옆으로 밀려 길 앞에 붙은 다각형이 이보다 많으면 길을 다시 찾는다.
const MAXIMUM_DETOUR_COUNT: usize = 12;
/// 마주 선 대칭을 깨는 옆 속도의 비. (에이전트 번호로 정한다)
const SYMMETRY_BREAK: f64 = 0.02;
/// 먼저 온 이웃에 막혀 이보다 느려지면 다 온 것으로 본다. (가장 빠른 속도의 비)
const CROWDED_SPEED: f64 = 0.25;
/// 막힌 채 이만큼 지나면 앞에 선 에이전트가 비켜 준다. (초)
const YIELD_BLOCKED_TIME: f64 = 0.25;
/// 비켜 설 자리를 찾지 못했으면 이만큼 뒤에 다시 찾는다. (초)
const YIELD_RETRY_TIME: f64 = 1.0;
/// 비키는 에이전트가 이만큼 막혀 있으면 그 자리에 선다. (초)
const YIELD_STALL_TIME: f64 = 1.0;
/// 비켜 준 에이전트끼리 자리를 주고받는 수의 한도. (넘으면 그 자리에 머문다, 끝없이 주고받지 않게)
const YIELD_MAXIMUM_TURNS: u32 = 3;
/// 비켜 설 자리를 길을 따라 찾는 거리. (이웃을 볼 거리의 배)
const YIELD_SEARCH_SCALE: f64 = 4.0;
/// 길에서 비켜 서는 거리. (두 반지름의 합의 배)
const YIELD_CLEARANCE: f64 = 1.05;

//==============================================================================
/// 길을 비켜 주는 차례.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum YieldPhase3D {
	/// 비키지 않는다.
	None,
	/// 비켜 설 자리로 가거나 거기서 기다린다.
	Leaving,
	/// 있던 자리로 돌아간다.
	Returning,
}

//==============================================================================
/// 에이전트의 상태.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavigationAgentState3D {
	/// 목표가 없다.
	Idle = 0,
	/// 길 찾기를 기다린다.
	Waiting = 1,
	/// 길을 따라간다.
	Walking = 2,
	/// 건너뛰는 이음을 건넌다.
	CrossingLink = 3,
	/// 다 왔다.
	Arrived = 4,
	/// 목표 둘레에 면이 없다.
	Unreachable = 5,
	/// 서 있는 자리 둘레에 면이 없다.
	OffMesh = 6,
}

//==============================================================================
/// 에이전트의 정의.
///
/// # 예제
/// 빠르고 작은 에이전트
/// ```rust
/// use vanilla::Vector3;
/// use vanilla::navigation3d::NavigationAgentDefinition3D;
///
/// let mut definition = NavigationAgentDefinition3D::new();
/// definition.position = Vector3::create(2.0, 0.0, 1.0);
/// definition.radius = 0.25;
/// definition.maximum_speed = 6.0;
/// assert_eq!((definition.maximum_acceleration, definition.avoidance_priority), (12.0, 50));
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct NavigationAgentDefinition3D {
	/// 처음 자리. (발끝, 월드)
	pub position: Vector3,
	/// 반지름. (메시의 agent_radius 보다 크면 벽에 걸친다)
	pub radius: f64,
	/// 키. (높이가 이보다 멀면 서로 피하지 않는다)
	pub height: f64,
	/// 가장 빠른 속도.
	pub maximum_speed: f64,
	/// 가속 한도.
	pub maximum_acceleration: f64,
	/// 목표에서 이만큼 안이면 다 온 것으로 본다.
	pub stopping_distance: f64,
	/// 피할 이웃을 볼 거리.
	pub neighbor_distance: f64,
	/// 피할 이웃의 최대 수. (가까운 것부터)
	pub maximum_neighbor_count: usize,
	/// 부딪힘을 내다보는 시간. (초, 길면 일찍 비킨다)
	pub time_horizon: f64,
	/// 벽을 내다보는 시간. (초)
	pub wall_time_horizon: f64,
	/// 비키는 우선순위. (작을수록 먼저, 같으면 서로 반씩 비킨다)
	pub avoidance_priority: i32,
	/// 서로 피할지.
	pub is_avoidance_enabled: bool,
	/// 밖에서 옮기는지. (CharacterController3D 같은 것이 속도를 받아 옮기고 set_position 으로 알린다)
	pub is_moved_externally: bool,
	/// 길 찾기 필터.
	pub filter: NavigationQueryFilter3D,
}

impl Default for NavigationAgentDefinition3D {
	//==============================================================================
	/// 기본값. (new 와 같다)
	//==============================================================================
	fn default() -> NavigationAgentDefinition3D {
		NavigationAgentDefinition3D::new()
	}
}

impl NavigationAgentDefinition3D {
	//==============================================================================
	/// 생성.
	///
	/// # 돌려줌
	/// 처음 값의 정의.
	//==============================================================================
	pub fn new() -> NavigationAgentDefinition3D {
		NavigationAgentDefinition3D {
			position: Vector3::zero(),
			radius: 0.4,
			height: 1.8,
			maximum_speed: 3.5,
			maximum_acceleration: 12.0,
			stopping_distance: 0.1,
			neighbor_distance: 6.0,
			maximum_neighbor_count: 10,
			time_horizon: 2.0,
			wall_time_horizon: 0.3,
			avoidance_priority: 50,
			is_avoidance_enabled: true,
			is_moved_externally: false,
			filter: NavigationQueryFilter3D::new(),
		}
	}
}

//==============================================================================
/// 건너고 있는 이음.
//==============================================================================
#[derive(Clone, Copy, Debug)]
struct LinkCrossing {
	id: u32,
	start: Vector3,
	end: Vector3,
	progress: f64,
	duration: f64,
	is_finished: bool,
}

//==============================================================================
/// 무리의 에이전트 하나. (NavigationCrowd3D 의 get_agent, get_agent_mut 가 준다)
///
/// # 예제
/// 목표를 주고 상태 읽기
/// ```rust
/// use vanilla::{Quaternion, Vector3};
/// use vanilla::navigation3d::{NavigationAgentDefinition3D, NavigationAgentState3D, NavigationArea3D, NavigationCrowd3D, NavigationMesh3D, NavigationMeshSettings3D, NavigationMeshSource3D};
/// use vanilla::physics3d::Box3D;
///
/// let mut source = NavigationMeshSource3D::new();
/// source.add_shape(Box3D::make_box(10.0, 0.5, 10.0), Vector3::create(0.0, -0.5, 0.0), Quaternion::identity(), NavigationArea3D::WALKABLE);
/// let mesh = NavigationMesh3D::build(&NavigationMeshSettings3D::new(), &source);
/// let mut crowd = NavigationCrowd3D::new();
/// let agent_id = crowd.add_agent(&NavigationAgentDefinition3D::new());
/// crowd.get_agent_mut(agent_id).expect("agent").set_target(Vector3::create(3.0, 0.0, 0.0));
/// for _ in 0..120 {
/// 	crowd.update(&mesh, 1.0 / 60.0);
/// }
/// let agent = crowd.get_agent(agent_id).expect("agent");
/// assert_eq!(agent.get_state(), NavigationAgentState3D::Arrived);
/// assert!(agent.get_position().x > 2.8);
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct NavigationAgent3D {
	id: u32,
	radius: f64,
	height: f64,
	maximum_speed: f64,
	maximum_acceleration: f64,
	stopping_distance: f64,
	neighbor_distance: f64,
	maximum_neighbor_count: usize,
	time_horizon: f64,
	wall_time_horizon: f64,
	avoidance_priority: i32,
	is_avoidance_enabled: bool,
	is_moved_externally: bool,
	filter: NavigationQueryFilter3D,
	x: f64,
	y: f64,
	z: f64,
	/// 서 있는 다각형. (면에 없으면 0)
	polygon: u64,
	velocity_x: f64,
	velocity_y: f64,
	velocity_z: f64,
	desired_x: f64,
	desired_z: f64,
	new_x: f64,
	new_z: f64,
	state: NavigationAgentState3D,
	target: Option<Vector3>,
	/// 길과 그 끝. (면 위)
	corridor: Option<(NavigationCorridor3D, Vector3)>,
	is_path_needed: bool,
	request_order: u64,
	detour_count: usize,
	is_partial: bool,
	/// 다 왔을 때의 자리.
	arrived_x: f64,
	arrived_z: f64,
	remaining_distance: f64,
	next_corner: Option<Vector3>,
	pending_position: Option<Vector3>,
	link: Option<LinkCrossing>,
	/// 피할 이웃. (목록의 자리와 거리의 제곱)
	neighbor_list: Vec<(usize, f64)>,
	/// 이번 걸음에 따라가는 꺾이는 점들. (걷는 중에만 쓴다)
	corner_list: Vec<NavigationPathPoint3D>,
	/// 걷다가 막혀 있은 시간. (비켜 달라고 할 때마다 되돌린다)
	blocked_time: f64,
	/// 비켜 서러 가거나 돌아가다가 막혀 있은 시간.
	stall_time: f64,
	is_yield_enabled: bool,
	yield_phase: YieldPhase3D,
	/// 멈춰 선 자리. (밀려나거나 비켜도 그대로다)
	settled_point: Option<NavigationPoint3D>,
	/// 비키기 앞의 상태.
	yield_state: NavigationAgentState3D,
	/// 비켜 준 에이전트끼리 자리를 주고받은 수. (제 길을 걷는 에이전트에게 비킬 때와 둘레가 잠잠할 때 0)
	yield_turn_count: u32,
}

impl NavigationAgent3D {
	//==============================================================================
	/// 생성. (NavigationCrowd3D 의 add_agent 가 만든다)
	//==============================================================================
	fn new(id: u32, definition: &NavigationAgentDefinition3D) -> NavigationAgent3D {
		let fallback = NavigationAgentDefinition3D::new();
		let position = if is_usable_vector(definition.position) { definition.position } else { fallback.position };
		NavigationAgent3D {
			id,
			radius: js_max(0.0, choose_usable_number(definition.radius, fallback.radius)),
			height: choose_usable_number(definition.height, fallback.height),
			maximum_speed: js_max(0.0, choose_usable_number(definition.maximum_speed, fallback.maximum_speed)),
			maximum_acceleration: js_max(0.0, choose_usable_number(definition.maximum_acceleration, fallback.maximum_acceleration)),
			stopping_distance: js_max(0.0, choose_usable_number(definition.stopping_distance, fallback.stopping_distance)),
			neighbor_distance: js_max(0.0, choose_usable_number(definition.neighbor_distance, fallback.neighbor_distance)),
			maximum_neighbor_count: definition.maximum_neighbor_count,
			time_horizon: js_max(0.01, choose_usable_number(definition.time_horizon, fallback.time_horizon)),
			wall_time_horizon: js_max(0.01, choose_usable_number(definition.wall_time_horizon, fallback.wall_time_horizon)),
			avoidance_priority: definition.avoidance_priority,
			is_avoidance_enabled: definition.is_avoidance_enabled,
			is_moved_externally: definition.is_moved_externally,
			filter: definition.filter.clone(),
			x: position.x,
			y: position.y,
			z: position.z,
			polygon: 0,
			velocity_x: 0.0,
			velocity_y: 0.0,
			velocity_z: 0.0,
			desired_x: 0.0,
			desired_z: 0.0,
			new_x: 0.0,
			new_z: 0.0,
			state: NavigationAgentState3D::Idle,
			target: None,
			corridor: None,
			is_path_needed: false,
			request_order: 0,
			detour_count: 0,
			is_partial: false,
			arrived_x: 0.0,
			arrived_z: 0.0,
			remaining_distance: 0.0,
			next_corner: None,
			pending_position: None,
			link: None,
			neighbor_list: Vec::new(),
			corner_list: Vec::new(),
			blocked_time: 0.0,
			stall_time: 0.0,
			is_yield_enabled: false,
			yield_phase: YieldPhase3D::None,
			settled_point: None,
			yield_state: NavigationAgentState3D::Idle,
			yield_turn_count: 0,
		}
	}

	//==============================================================================
	/// 번호 반환.
	///
	/// # 돌려줌
	/// 번호.
	//==============================================================================
	pub fn get_id(&self) -> u32 {
		self.id
	}

	//==============================================================================
	/// 목표 설정. (다음 update 부터 길을 찾아 간다, 움직이는 목표는 바뀔 때마다 부른다)
	///
	/// # 인자
	/// - `target`: 목표 자리. (월드)
	//==============================================================================
	pub fn set_target(&mut self, target: Vector3) {
		if !is_usable_vector(target) {
			return;
		}
		self.target = Some(target);
		self.yield_phase = YieldPhase3D::None;
		self.settled_point = None;
		self.is_path_needed = true;
		if self.state != NavigationAgentState3D::CrossingLink && self.corridor.is_none() {
			self.state = NavigationAgentState3D::Waiting;
		}
	}

	//==============================================================================
	/// 목표 지우기. (멈춘다)
	//==============================================================================
	pub fn clear_target(&mut self) {
		self.target = None;
		self.corridor = None;
		self.is_path_needed = false;
		self.yield_phase = YieldPhase3D::None;
		self.settled_point = None;
		self.next_corner = None;
		self.remaining_distance = 0.0;
		if self.state != NavigationAgentState3D::CrossingLink {
			self.state = NavigationAgentState3D::Idle;
		}
	}

	//==============================================================================
	/// 목표 반환.
	///
	/// # 돌려줌
	/// 목표. (없으면 None)
	//==============================================================================
	pub fn get_target(&self) -> Option<Vector3> {
		self.target
	}

	//==============================================================================
	/// 자리 알려 주기. (밖에서 옮긴 뒤의 발끝 자리, 멀리 옮기면 그 자리에서 길을 다시 찾는다)
	///
	/// # 인자
	/// - `position`: 자리. (월드)
	//==============================================================================
	pub fn set_position(&mut self, position: Vector3) {
		if !is_usable_vector(position) {
			return;
		}
		self.pending_position = Some(position);
	}

	//==============================================================================
	/// 자리 반환.
	///
	/// # 돌려줌
	/// 발끝 자리. (월드)
	//==============================================================================
	pub fn get_position(&self) -> Vector3 {
		Vector3::create(self.x, self.y, self.z)
	}

	//==============================================================================
	/// 속도 반환. (이번 걸음에 고른 속도, CharacterController3D 의 move_by 에 시간을 곱해 넘긴다)
	///
	/// # 돌려줌
	/// 속도. (면 위에서는 수평)
	//==============================================================================
	pub fn get_velocity(&self) -> Vector3 {
		Vector3::create(self.velocity_x, self.velocity_y, self.velocity_z)
	}

	//==============================================================================
	/// 바라는 속도 반환. (서로 피하기 전의 속도)
	///
	/// # 돌려줌
	/// 속도. (수평)
	//==============================================================================
	pub fn get_desired_velocity(&self) -> Vector3 {
		Vector3::create(self.desired_x, 0.0, self.desired_z)
	}

	//==============================================================================
	/// 상태 반환.
	///
	/// # 돌려줌
	/// 상태.
	//==============================================================================
	pub fn get_state(&self) -> NavigationAgentState3D {
		self.state
	}

	//==============================================================================
	/// 지금 길이 목표까지 닿지 못하는 길인지.
	///
	/// # 돌려줌
	/// 가장 가까운 데까지만 가는 길이면 true.
	//==============================================================================
	pub fn is_path_partial(&self) -> bool {
		self.is_partial
	}

	//==============================================================================
	/// 남은 길이 반환. (꺾이는 점을 따라, 이음의 길이까지)
	///
	/// # 돌려줌
	/// 길이. (길이 없으면 0)
	//==============================================================================
	pub fn get_remaining_distance(&self) -> f64 {
		self.remaining_distance
	}

	//==============================================================================
	/// 다음 꺾이는 점 반환.
	///
	/// # 돌려줌
	/// 자리. (길이 없으면 None)
	//==============================================================================
	pub fn get_next_corner(&self) -> Option<Vector3> {
		self.next_corner
	}

	//==============================================================================
	/// 건너고 있는 이음의 번호 반환.
	///
	/// # 돌려줌
	/// 이음 번호. (건너는 중이 아니면 0)
	//==============================================================================
	pub fn get_link_id(&self) -> u32 {
		self.link.map_or(0, |link| link.id)
	}

	//==============================================================================
	/// 건너고 있는 이음의 나오는 자리 반환. (뛰어내리는 동작을 맞출 때)
	///
	/// # 돌려줌
	/// 자리. (건너는 중이 아니면 None)
	//==============================================================================
	pub fn get_link_end(&self) -> Option<Vector3> {
		self.link.map(|link| link.end)
	}

	//==============================================================================
	/// 이음을 다 건넜다고 알리기. (밖에서 옮기는 에이전트가 건너는 동작을 마쳤을 때)
	//==============================================================================
	pub fn finish_link(&mut self) {
		if let Some(link) = &mut self.link {
			link.is_finished = true;
		}
	}

	//==============================================================================
	/// 가장 빠른 속도 설정.
	///
	/// # 인자
	/// - `maximum_speed`: 속도.
	//==============================================================================
	pub fn set_maximum_speed(&mut self, maximum_speed: f64) {
		self.maximum_speed = js_max(0.0, choose_usable_number(maximum_speed, self.maximum_speed));
	}

	//==============================================================================
	/// 가장 빠른 속도 반환.
	///
	/// # 돌려줌
	/// 속도.
	//==============================================================================
	pub fn get_maximum_speed(&self) -> f64 {
		self.maximum_speed
	}

	//==============================================================================
	/// 비키는 우선순위 설정.
	///
	/// # 인자
	/// - `avoidance_priority`: 우선순위. (작을수록 먼저 가고 큰 쪽이 비킨다)
	//==============================================================================
	pub fn set_avoidance_priority(&mut self, avoidance_priority: i32) {
		self.avoidance_priority = avoidance_priority;
	}

	//==============================================================================
	/// 길을 비켜 줄지 설정. (처음은 끔)
	/// - 켜면, 멈춰 서 있는 동안(다 왔거나 목표가 없을 때) 좁은 길에서 남을 막았을 때 넓은 데로 비켜 섰다가 그가 지나가면 있던 자리로 돌아온다.
	/// - 비켜 설 자리가 없으면 그대로 서 있다. 비키는 동안의 상태는 Walking 이고, 비켜 서서 기다릴 때는 Arrived 다.
	/// - 돌아올 자리를 다른 에이전트가 차지했으면 그 앞에 선다. 목표를 새로 주거나 지우면 비키기를 그만둔다.
	///
	/// # 인자
	/// - `is_yield_enabled`: 비켜 줄지.
	///
	/// # 예제
	/// 좁은 복도에 먼저 와 선 에이전트가 뒤에 오는 에이전트에게 길을 내주기
	/// ```rust
	/// use vanilla::{Quaternion, Vector3};
	/// use vanilla::navigation3d::{NavigationAgentDefinition3D, NavigationArea3D, NavigationCrowd3D, NavigationMesh3D, NavigationMeshSettings3D, NavigationMeshSource3D};
	/// use vanilla::physics3d::Box3D;
	///
	/// let mut source = NavigationMeshSource3D::new();
	/// source.add_shape(Box3D::make_box(8.0, 0.5, 0.8), Vector3::create(0.0, -0.5, 0.0), Quaternion::identity(), NavigationArea3D::WALKABLE);
	/// source.add_shape(Box3D::make_box(2.0, 0.5, 3.0), Vector3::create(6.0, -0.5, 0.0), Quaternion::identity(), NavigationArea3D::WALKABLE);
	/// let mesh = NavigationMesh3D::build(&NavigationMeshSettings3D::new(), &source);
	/// let mut crowd = NavigationCrowd3D::new();
	/// let mut definition = NavigationAgentDefinition3D::new();
	/// let guard_id = crowd.add_agent(&definition);
	/// crowd.get_agent_mut(guard_id).expect("agent").set_yield_enabled(true);
	/// definition.position = Vector3::create(-6.0, 0.0, 0.0);
	/// let walker_id = crowd.add_agent(&definition);
	/// crowd.get_agent_mut(walker_id).expect("agent").set_target(Vector3::create(7.0, 0.0, 2.0));
	/// for _ in 0..900 {
	/// 	crowd.update(&mesh, 1.0 / 60.0);
	/// }
	/// let guard = crowd.get_agent(guard_id).expect("agent");
	/// assert!(crowd.get_agent(walker_id).expect("agent").get_position().x > 6.5);
	/// assert!(!guard.is_yielding() && guard.get_position().x < 0.5);
	/// ```
	//==============================================================================
	pub fn set_yield_enabled(&mut self, is_yield_enabled: bool) {
		self.is_yield_enabled = is_yield_enabled;
	}

	//==============================================================================
	/// 길을 비켜 줄지 반환.
	///
	/// # 돌려줌
	/// 비켜 주면 true.
	//==============================================================================
	pub fn is_yield_enabled(&self) -> bool {
		self.is_yield_enabled
	}

	//==============================================================================
	/// 길을 비켜 주는 중인지. (비켜 섰다가 있던 자리로 돌아올 때까지)
	///
	/// # 돌려줌
	/// 비켜 주는 중이면 true.
	//==============================================================================
	pub fn is_yielding(&self) -> bool {
		self.yield_phase != YieldPhase3D::None
	}

	//==============================================================================
	/// 반지름 반환.
	///
	/// # 돌려줌
	/// 반지름.
	//==============================================================================
	pub fn get_radius(&self) -> f64 {
		self.radius
	}

	//==============================================================================
	/// 남은 길의 꺾이는 점 반환. (지금 자리에서 끝까지)
	///
	/// # 돌려줌
	/// 꺾이는 점. (길이 없으면 빈 목록)
	//==============================================================================
	pub fn get_corners(&self) -> Vec<NavigationPathPoint3D> {
		match &self.corridor {
			None => Vec::new(),
			Some((corridor, goal)) => pull_string(corridor, self.get_position(), *goal),
		}
	}

	//==============================================================================
	/// 면 위의 지금 자리.
	//==============================================================================
	fn get_point(&self) -> NavigationPoint3D {
		NavigationPoint3D {
			position: self.get_position(),
			polygon: self.polygon,
		}
	}

	//==============================================================================
	/// 길을 버리고 다시 찾게 하기.
	//==============================================================================
	fn drop_path(&mut self) {
		self.yield_phase = YieldPhase3D::None;
		self.is_path_needed = self.target.is_some();
		self.corridor = None;
		self.state = if self.target.is_some() { NavigationAgentState3D::Waiting } else { NavigationAgentState3D::Idle };
	}

	//==============================================================================
	/// 면에 붙이고 길이 아직 쓸 수 있는지 보기.
	//==============================================================================
	fn place(&mut self, mesh: &NavigationMesh3D, is_mesh_changed: bool) {
		if let Some(settled) = self.settled_point {
			if is_mesh_changed && !mesh.is_polygon_valid(settled.polygon) {
				self.settled_point = mesh.find_nearest_point(settled.position, &self.filter);
			}
		}
		if self.state == NavigationAgentState3D::CrossingLink {
			if let Some(position) = self.pending_position.take() {
				self.x = position.x;
				self.y = position.y;
				self.z = position.z;
			}
			return;
		}
		if self.polygon != 0 && !mesh.is_polygon_valid(self.polygon) {
			self.polygon = 0;
		}
		if let Some(position) = self.pending_position.take() {
			if self.polygon != 0 {
				self.slide(mesh, position.x, position.z);
				let offset_x = position.x - self.x;
				let offset_z = position.z - self.z;
				// 미끄러져 따라간 자리와 다르면 멀리 옮긴 것이다. (벽 너머, 다른 층)
				if offset_x * offset_x + offset_z * offset_z > self.radius * self.radius || (position.y - self.y).abs() > self.height * 0.5 {
					self.polygon = 0;
					self.settled_point = None;
				}
			}
			if self.polygon == 0 {
				self.x = position.x;
				self.y = position.y;
				self.z = position.z;
			}
		}
		if self.polygon == 0 {
			let Some(point) = mesh.find_nearest_point(self.get_position(), &self.filter) else {
				self.state = NavigationAgentState3D::OffMesh;
				self.yield_phase = YieldPhase3D::None;
				self.settled_point = None;
				self.corridor = None;
				self.velocity_x = 0.0;
				self.velocity_y = 0.0;
				self.velocity_z = 0.0;
				self.desired_x = 0.0;
				self.desired_z = 0.0;
				self.new_x = 0.0;
				self.new_z = 0.0;
				return;
			};
			self.x = point.position.x;
			self.y = point.position.y;
			self.z = point.position.z;
			self.polygon = point.polygon;
			self.yield_turn_count = 0;
			self.drop_path();
			return;
		}
		if is_mesh_changed && self.yield_phase != YieldPhase3D::None {
			// 비켜 설 자리도 있던 자리도 달라졌을 수 있다.
			self.yield_phase = YieldPhase3D::None;
			self.yield_turn_count = 0;
			self.corridor = None;
			self.state = if self.target.is_some() { NavigationAgentState3D::Waiting } else { NavigationAgentState3D::Idle };
		}
		if !is_mesh_changed || self.target.is_none() {
			return;
		}
		let Some((corridor, _)) = &self.corridor else {
			self.is_path_needed = true;
			return;
		};
		if self.is_partial {
			self.is_path_needed = true;
			return;
		}
		if corridor.polygon_list.iter().any(|&polygon| !mesh.is_polygon_valid(polygon)) {
			self.is_path_needed = true;
			self.corridor = None;
			self.state = NavigationAgentState3D::Waiting;
			return;
		}
		if corridor.link_list.iter().any(|&link_id| link_id != 0) {
			self.is_path_needed = true;
		}
	}

	//==============================================================================
	/// 이음 건너기 시작. (길에서 이음까지를 잘라 낸다)
	//==============================================================================
	fn start_link(&mut self, link_id: u32, time_step: f64) {
		let start = self.get_position();
		let Some((corridor, _)) = &mut self.corridor else {
			return;
		};
		let Some(transition) = corridor.link_list.iter().position(|&id| id == link_id) else {
			return;
		};
		let portal = corridor.portal_list[transition];
		let end = Vector3::create(portal[3], portal[4], portal[5]);
		self.state = NavigationAgentState3D::CrossingLink;
		self.link = Some(LinkCrossing {
			id: link_id,
			start,
			end,
			progress: 0.0,
			duration: js_max(time_step, end.distance(start) / js_max(0.001, self.maximum_speed)),
			is_finished: false,
		});
		self.next_corner = Some(end);
		corridor.polygon_list.drain(..=transition);
		corridor.portal_list.drain(..=transition);
		corridor.link_list.drain(..=transition);
	}

	//==============================================================================
	/// 옮기기.
	//==============================================================================
	fn advance(&mut self, mesh: &NavigationMesh3D, time_step: f64) {
		if self.state == NavigationAgentState3D::CrossingLink {
			self.cross_link(mesh, time_step);
			return;
		}
		if self.polygon == 0 {
			return;
		}
		self.velocity_x = self.new_x;
		self.velocity_y = 0.0;
		self.velocity_z = self.new_z;
		if self.is_moved_externally || (self.velocity_x == 0.0 && self.velocity_z == 0.0) {
			return;
		}
		let start_x = self.x;
		let start_z = self.z;
		let target_x = start_x + self.velocity_x * time_step;
		let target_z = start_z + self.velocity_z * time_step;
		self.slide(mesh, target_x, target_z);
		if self.x != target_x || self.z != target_z {
			self.velocity_x = (self.x - start_x) / time_step;
			self.velocity_z = (self.z - start_z) / time_step;
		}
	}

	//==============================================================================
	/// 이음 건너기. (두 끝을 곧게 잇는다, 밖에서 옮기는 에이전트는 finish_link 를 기다린다)
	//==============================================================================
	fn cross_link(&mut self, mesh: &NavigationMesh3D, time_step: f64) {
		let Some(link) = &mut self.link else {
			return;
		};
		link.progress = js_min(1.0, link.progress + time_step / link.duration);
		let link = *link;
		self.velocity_x = (link.end.x - link.start.x) / link.duration;
		self.velocity_y = (link.end.y - link.start.y) / link.duration;
		self.velocity_z = (link.end.z - link.start.z) / link.duration;
		if !self.is_moved_externally {
			self.x = link.start.x + (link.end.x - link.start.x) * link.progress;
			self.y = link.start.y + (link.end.y - link.start.y) * link.progress;
			self.z = link.start.z + (link.end.z - link.start.z) * link.progress;
		}
		let is_done = if self.is_moved_externally { link.is_finished } else { link.progress >= 1.0 };
		if !is_done {
			return;
		}
		self.link = None;
		self.velocity_y = 0.0;
		match &self.corridor {
			Some((corridor, _)) if !self.is_moved_externally && mesh.is_polygon_valid(corridor.polygon_list[0]) => {
				self.polygon = corridor.polygon_list[0];
				self.state = NavigationAgentState3D::Walking;
			}
			_ => {
				// 내린 자리에서 면을 다시 찾는다.
				self.polygon = 0;
				self.state = NavigationAgentState3D::Waiting;
			}
		}
	}

	//==============================================================================
	/// 면 위로 미끄러뜨리고 길의 앞을 고치기.
	//==============================================================================
	fn slide(&mut self, mesh: &NavigationMesh3D, target_x: f64, target_z: f64) {
		let moved = move_along_surface(mesh, &self.get_point(), target_x, target_z, &self.filter);
		self.x = moved.x;
		self.y = moved.y;
		self.z = moved.z;
		self.polygon = moved.polygon;
		let Some((corridor, _)) = &mut self.corridor else {
			return;
		};
		if corridor.polygon_list[0] == moved.polygon {
			return;
		}
		// 지난 다각형 가운데 길에서 가장 앞선 것까지 길을 자르고, 거기서 벗어난 만큼은 앞에 붙인다.
		let common = (0..corridor.polygon_list.len()).rev().find_map(|index| {
			let polygon = corridor.polygon_list[index];
			moved.polygon_list.iter().rposition(|&visited| visited == polygon).map(|visited| (index, visited))
		});
		let Some((corridor_index, visited_index)) = common else {
			self.drop_path();
			return;
		};
		let mut polygon_list = Vec::new();
		let mut portal_list = Vec::new();
		for index in (visited_index + 1..moved.polygon_list.len()).rev() {
			polygon_list.push(moved.polygon_list[index]);
			portal_list.extend(find_portal(mesh, moved.polygon_list[index], moved.polygon_list[index - 1]));
		}
		let mut link_list = vec![0; polygon_list.len()];
		self.detour_count = if polygon_list.is_empty() { 0 } else { self.detour_count + polygon_list.len() };
		let is_extended = !polygon_list.is_empty();
		if self.detour_count > MAXIMUM_DETOUR_COUNT && self.yield_phase == YieldPhase3D::None {
			self.is_path_needed = self.target.is_some();
		}
		polygon_list.extend_from_slice(&corridor.polygon_list[corridor_index..]);
		portal_list.extend_from_slice(&corridor.portal_list[corridor_index..]);
		link_list.extend_from_slice(&corridor.link_list[corridor_index..]);
		corridor.polygon_list = polygon_list;
		corridor.portal_list = portal_list;
		corridor.link_list = link_list;
		if is_extended {
			self.use_near_polygon(mesh);
		}
	}

	//==============================================================================
	/// 길의 앞을 다른 다각형들로 바꾸기. (바꾼 길이 더 짧을 때만)
	/// - front_list 는 선 다각형부터 길과 만나는 다각형까지, corridor_index 는 만나는 다각형의 길에서의 차례다. (길의 끝까지 다 바꾸면 None)
	//==============================================================================
	fn replace_corridor_front(&mut self, mesh: &NavigationMesh3D, front_list: &[u64], corridor_index: Option<usize>) {
		let Some((corridor, goal)) = &self.corridor else {
			return;
		};
		let read_cost = |&polygon: &u64| self.filter.get_area_cost(mesh.get_area_of(polygon));
		let replaced_list = match corridor_index {
			Some(index) => &corridor.polygon_list[..=index],
			None => &corridor.polygon_list[..],
		};
		if front_list.iter().map(read_cost).fold(f64::NEG_INFINITY, js_max) > replaced_list.iter().map(read_cost).fold(f64::INFINITY, js_min) {
			// 비싼 구역을 돌아가던 길이다.
			return;
		}
		let Some(mut portal_list) = front_list.windows(2).map(|pair| find_portal(mesh, pair[0], pair[1])).collect::<Option<Vec<[f64; 6]>>>() else {
			return;
		};
		let mut polygon_list = front_list.to_vec();
		let mut link_list = vec![0; front_list.len() - 1];
		if let Some(index) = corridor_index {
			polygon_list.extend_from_slice(&corridor.polygon_list[index + 1..]);
			portal_list.extend_from_slice(&corridor.portal_list[index..]);
			link_list.extend_from_slice(&corridor.link_list[index..]);
		}
		let shorter = NavigationCorridor3D { polygon_list, portal_list, link_list, is_complete: corridor.is_complete, cost: corridor.cost };
		let goal = *goal;
		let position = self.get_position();
		if measure_corners(position, &pull_string(&shorter, position, goal)) < measure_corners(position, &pull_string(corridor, position, goal)) {
			self.corridor = Some((shorter, goal));
		}
	}

	//==============================================================================
	/// 밀려나 앞에 붙은 길이 돌아가면 질러가기. (선 다각형이 길의 더 먼 다각형과 바로 닿을 때)
	//==============================================================================
	fn use_near_polygon(&mut self, mesh: &NavigationMesh3D) {
		let Some((corridor, _)) = &self.corridor else {
			return;
		};
		let polygon_list = &corridor.polygon_list;
		let first = polygon_list[0];
		let far_index = mesh
			.get_tile_of_polygon(first)
			.get_links((first % POLYGON_RANGE) as usize)
			.filter_map(|link| polygon_list.iter().rposition(|&polygon| polygon == link.target))
			.max()
			.unwrap_or(0);
		if far_index > 1 {
			let front_list = [first, polygon_list[far_index]];
			self.replace_corridor_front(mesh, &front_list, Some(far_index));
		}
	}

	//==============================================================================
	/// 다음다음 꺾이는 점이 바로 보이면 곧게 가기. (밀려난 자리에서는 처음 찾은 길이 돌아가는 길일 수 있다)
	/// - 지금 길의 꺾이는 점을 받아 고른 길의 꺾이는 점을 돌려준다.
	//==============================================================================
	fn use_sight(&mut self, mesh: &NavigationMesh3D, corner_list: Vec<NavigationPathPoint3D>) -> Vec<NavigationPathPoint3D> {
		if corner_list.len() < 2 || corner_list[0].link_id != 0 {
			return corner_list;
		}
		let Some((corridor, goal)) = &self.corridor else {
			return corner_list;
		};
		let goal = *goal;
		let next = corner_list[1].position;
		let sight = cast_ray(mesh, &self.get_point(), next.x, next.z, &self.filter);
		if sight.is_hit {
			return corner_list;
		}
		let corridor_index = corridor.polygon_list.iter().rposition(|&polygon| polygon == sight.polygon);
		match corridor_index {
			Some(0) => return corner_list,
			Some(_) => {}
			// 목표가 두 다각형의 경계에 있으면 길에 없는 쪽에서 끝날 수 있다.
			None => {
				let height = mesh.get_tile_of_polygon(sight.polygon).get_height((sight.polygon % POLYGON_RANGE) as usize, next.x, next.z);
				// 높이가 다르면 다른 층이다.
				if corner_list.len() != 2 || corner_list[1].link_id != 0 || (height - next.y).abs() > mesh.get_settings().step_height {
					return corner_list;
				}
			}
		}
		self.replace_corridor_front(mesh, &sight.polygon_list, corridor_index);
		match &self.corridor {
			Some((corridor, _)) => pull_string(corridor, self.get_position(), goal),
			None => corner_list,
		}
	}

	//==============================================================================
	/// 남은 길이 한 자리의 둘레를 지나는 데까지의 거리. (지나지 않으면 None)
	//==============================================================================
	fn measure_path_to(&self, x: f64, z: f64, radius: f64) -> Option<f64> {
		measure_path(self.x, self.z, &self.corner_list, x, z, radius)
	}

	//==============================================================================
	/// 다른 에이전트와 목표가 한자리인지.
	//==============================================================================
	fn is_target_shared(&self, other: &NavigationAgent3D) -> bool {
		let (Some(target), Some(other_target)) = (self.target, other.target) else {
			return false;
		};
		let combined_radius = self.radius + other.radius;
		let target_x = other_target.x - target.x;
		let target_z = other_target.z - target.z;
		target_x * target_x + target_z * target_z <= combined_radius * combined_radius
	}

	//==============================================================================
	/// 막힌 에이전트에게 비켜 줄 차례가 남았는지. (비켜 준 에이전트끼리만 센다)
	//==============================================================================
	fn can_take_turn(&self, walker: &NavigationAgent3D) -> bool {
		if walker.yield_phase == YieldPhase3D::None || (walker.yield_phase == YieldPhase3D::Leaving && walker.yield_turn_count == 0) {
			return true;
		}
		self.yield_turn_count.max(walker.yield_turn_count) < YIELD_MAXIMUM_TURNS
	}

	//==============================================================================
	/// 비켜 서러 가기나 돌아가기를 마치기. (돌아왔으면 비키기 앞의 상태로)
	//==============================================================================
	fn stop_yield_walk(&mut self) {
		self.state = NavigationAgentState3D::Arrived;
		self.arrived_x = self.x;
		self.arrived_z = self.z;
		self.remaining_distance = 0.0;
		self.blocked_time = 0.0;
		self.stall_time = 0.0;
		self.desired_x = 0.0;
		self.desired_z = 0.0;
		if self.yield_phase == YieldPhase3D::Leaving {
			return;
		}
		self.yield_phase = YieldPhase3D::None;
		self.settled_point = Some(self.get_point());
		if self.yield_state == NavigationAgentState3D::Idle {
			self.state = NavigationAgentState3D::Idle;
			self.corridor = None;
			self.next_corner = None;
		}
	}
}

//==============================================================================
/// 맞닿은 두 다각형의 문턱. (닿지 않으면 None)
//==============================================================================
fn find_portal(mesh: &NavigationMesh3D, polygon: u64, next: u64) -> Option<[f64; 6]> {
	let tile = mesh.get_tile_of_polygon(polygon);
	let polygon_index = (polygon % POLYGON_RANGE) as usize;
	let link = tile.get_links(polygon_index).find(|link| link.target == next)?;
	Some(tile.get_portal(polygon_index, &link))
}

//==============================================================================
/// 꺾이는 점들을 잇는 길이.
//==============================================================================
fn measure_corners(start: Vector3, corner_list: &[NavigationPathPoint3D]) -> f64 {
	let mut length = 0.0;
	let mut previous = start;
	for corner in corner_list {
		let offset_x = corner.position.x - previous.x;
		let offset_y = corner.position.y - previous.y;
		let offset_z = corner.position.z - previous.z;
		length += (offset_x * offset_x + offset_y * offset_y + offset_z * offset_z).sqrt();
		previous = corner.position;
	}
	length
}

//==============================================================================
/// 꺾이는 점들을 따라가는 길이 한 자리의 둘레를 지나는 데까지의 거리. (지나지 않으면 None)
//==============================================================================
fn measure_path(from_x: f64, from_z: f64, corner_list: &[NavigationPathPoint3D], x: f64, z: f64, radius: f64) -> Option<f64> {
	let mut start_x = from_x;
	let mut start_z = from_z;
	let mut travel = 0.0;
	for corner in corner_list {
		let end_x = corner.position.x;
		let end_z = corner.position.z;
		let length = ((end_x - start_x) * (end_x - start_x) + (end_z - start_z) * (end_z - start_z)).sqrt();
		let amount = if length > 0.0 { compute_segment_amount(x, z, start_x, start_z, end_x, end_z) } else { 0.0 };
		let offset_x = start_x + (end_x - start_x) * amount - x;
		let offset_z = start_z + (end_z - start_z) * amount - z;
		if offset_x * offset_x + offset_z * offset_z < radius * radius {
			return Some(travel + length * amount);
		}
		travel += length;
		start_x = end_x;
		start_z = end_z;
	}
	None
}

//==============================================================================
/// 무리. (길을 따라가며 서로 피하는 에이전트들)
/// - 프레임마다 update 를 한 번 부른다. 메시가 다시 구워지면 닿은 길만 다시 찾는다.
/// - 스스로 움직이는 에이전트는 면 위에 붙어 다닌다. is_moved_externally 면 속도만 정하고, 옮기는 것은 게임이 한다.
///
/// # 예제
/// 캐릭터 컨트롤러를 무리로 움직이기
/// ```rust
/// use vanilla::{Quaternion, Vector3};
/// use vanilla::navigation3d::{NavigationAgentDefinition3D, NavigationArea3D, NavigationCrowd3D, NavigationMesh3D, NavigationMeshSettings3D, NavigationMeshSource3D};
/// use vanilla::physics3d::{BodyDefinition3D, Box3D, CharacterController3D, PhysicsWorld3D, ShapeDefinition3D, WorldDefinition3D};
///
/// let ground = Box3D::make_box(10.0, 0.5, 10.0);
/// let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
/// let mut body_definition = BodyDefinition3D::new();
/// body_definition.position = Vector3::create(0.0, -0.5, 0.0);
/// let body_id = world.create_body(&body_definition);
/// world.create_shape(body_id, &ShapeDefinition3D::new(), ground);
/// let mut source = NavigationMeshSource3D::new();
/// source.add_shape(ground, body_definition.position, Quaternion::identity(), NavigationArea3D::WALKABLE);
/// let mesh = NavigationMesh3D::build(&NavigationMeshSettings3D::new(), &source);
///
/// let mut crowd = NavigationCrowd3D::new();
/// let mut definition = NavigationAgentDefinition3D::new();
/// definition.is_moved_externally = true;
/// let agent_id = crowd.add_agent(&definition);
/// let mut controller = CharacterController3D::new(definition.radius, definition.height);
/// controller.set_foot_position(Vector3::zero());
/// crowd.get_agent_mut(agent_id).expect("agent").set_target(Vector3::create(4.0, 0.0, 2.0));
/// let time_step = 1.0 / 60.0;
/// for _ in 0..180 {
/// 	crowd.update(&mesh, time_step);
/// 	let agent = crowd.get_agent_mut(agent_id).expect("agent");
/// 	let velocity = agent.get_velocity();
/// 	controller.move_by(&mut world, Vector3::create(velocity.x * time_step, -0.05, velocity.z * time_step));
/// 	agent.set_position(controller.get_foot_position());
/// }
/// assert!(controller.get_foot_position().x > 3.8);
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct NavigationCrowd3D {
	/// 한 update 에 찾을 길의 최대 수. (나머지는 다음으로 미룬다)
	pub maximum_path_count: usize,
	agent_list: Vec<NavigationAgent3D>,
	next_id: u32,
	request_counter: u64,
	mesh_revision: u64,
	planes: NavigationPlaneSet3D,
}

impl Default for NavigationCrowd3D {
	//==============================================================================
	/// 기본값. (new 와 같다)
	//==============================================================================
	fn default() -> NavigationCrowd3D {
		NavigationCrowd3D::new()
	}
}

impl NavigationCrowd3D {
	//==============================================================================
	/// 생성. (빈 무리)
	///
	/// # 돌려줌
	/// 새 무리.
	//==============================================================================
	pub fn new() -> NavigationCrowd3D {
		NavigationCrowd3D {
			maximum_path_count: 16,
			agent_list: Vec::new(),
			next_id: 1,
			request_counter: 0,
			mesh_revision: 0,
			planes: NavigationPlaneSet3D::default(),
		}
	}

	//==============================================================================
	/// 에이전트 넣기. (다음 update 에서 면에 붙는다)
	///
	/// # 인자
	/// - `definition`: 정의.
	///
	/// # 돌려줌
	/// 번호. (1 부터)
	//==============================================================================
	pub fn add_agent(&mut self, definition: &NavigationAgentDefinition3D) -> u32 {
		let id = self.next_id;
		self.next_id += 1;
		self.agent_list.push(NavigationAgent3D::new(id, definition));
		id
	}

	//==============================================================================
	/// 에이전트 빼기.
	///
	/// # 인자
	/// - `agent_id`: 번호.
	///
	/// # 돌려줌
	/// 뺐으면 true.
	//==============================================================================
	pub fn remove_agent(&mut self, agent_id: u32) -> bool {
		let Ok(index) = self.agent_list.binary_search_by_key(&agent_id, |agent| agent.id) else {
			return false;
		};
		self.agent_list.remove(index);
		for agent in &mut self.agent_list {
			agent.neighbor_list.clear();
		}
		true
	}

	//==============================================================================
	/// 에이전트 반환.
	///
	/// # 인자
	/// - `agent_id`: 번호.
	///
	/// # 돌려줌
	/// 에이전트. (없는 번호면 None)
	//==============================================================================
	pub fn get_agent(&self, agent_id: u32) -> Option<&NavigationAgent3D> {
		let index = self.agent_list.binary_search_by_key(&agent_id, |agent| agent.id).ok()?;
		Some(&self.agent_list[index])
	}

	//==============================================================================
	/// 바꿀 수 있는 에이전트 반환. (원본의 getAgent)
	///
	/// # 인자
	/// - `agent_id`: 번호.
	///
	/// # 돌려줌
	/// 에이전트. (없는 번호면 None)
	//==============================================================================
	pub fn get_agent_mut(&mut self, agent_id: u32) -> Option<&mut NavigationAgent3D> {
		let index = self.agent_list.binary_search_by_key(&agent_id, |agent| agent.id).ok()?;
		Some(&mut self.agent_list[index])
	}

	//==============================================================================
	/// 에이전트의 번호들 반환.
	///
	/// # 돌려줌
	/// 넣은 차례의 번호.
	//==============================================================================
	pub fn get_agent_ids(&self) -> Vec<u32> {
		self.agent_list.iter().map(|agent| agent.id).collect()
	}

	//==============================================================================
	/// 한 걸음 나아가기.
	///
	/// # 인자
	/// - `mesh`: 메시.
	/// - `time_step`: 걸음의 시간. (초)
	//==============================================================================
	pub fn update(&mut self, mesh: &NavigationMesh3D, time_step: f64) {
		if !(time_step > 0.0) || !is_usable_number(time_step) || !is_usable_number(1.0 / time_step) {
			return;
		}
		let is_mesh_changed = self.mesh_revision != mesh.get_revision();
		self.mesh_revision = mesh.get_revision();
		for agent in &mut self.agent_list {
			agent.place(mesh, is_mesh_changed);
			if agent.is_path_needed && agent.request_order == 0 {
				self.request_counter += 1;
				agent.request_order = self.request_counter;
			}
		}
		self.find_paths(mesh);
		for index in 0..self.agent_list.len() {
			self.steer_agent(mesh, index, time_step);
		}
		self.collect_neighbors();
		self.give_way(mesh, time_step);
		for index in 0..self.agent_list.len() {
			self.choose_velocity(mesh, index, time_step);
		}
		for agent in &mut self.agent_list {
			agent.advance(mesh, time_step);
		}
		self.separate(mesh);
	}

	//==============================================================================
	/// 미뤄 둔 길 찾기. (청한 차례로 정한 수까지)
	//==============================================================================
	fn find_paths(&mut self, mesh: &NavigationMesh3D) {
		let mut waiting_list: Vec<usize> = (0..self.agent_list.len())
			.filter(|&index| {
				let agent = &self.agent_list[index];
				agent.is_path_needed && agent.polygon != 0 && agent.state != NavigationAgentState3D::CrossingLink
			})
			.collect();
		waiting_list.sort_by_key(|&index| self.agent_list[index].request_order);
		for &index in waiting_list.iter().take(self.maximum_path_count) {
			let agent = &mut self.agent_list[index];
			agent.is_path_needed = false;
			agent.request_order = 0;
			agent.detour_count = 0;
			agent.corridor = None;
			agent.is_partial = false;
			agent.yield_phase = YieldPhase3D::None;
			let Some(goal) = agent.target.and_then(|target| mesh.find_nearest_point(target, &agent.filter)) else {
				agent.state = NavigationAgentState3D::Unreachable;
				continue;
			};
			let corridor = find_corridor(mesh, &agent.get_point(), &goal, &agent.filter);
			agent.is_partial = !corridor.is_complete;
			let goal_position = if corridor.is_complete { goal.position } else { mesh.clamp_to_polygon(corridor.polygon_list[corridor.polygon_list.len() - 1], goal.position) };
			agent.corridor = Some((corridor, goal_position));
			agent.state = NavigationAgentState3D::Walking;
		}
	}

	//==============================================================================
	/// 길의 다음 모서리로 가는 속도 정하기.
	//==============================================================================
	fn steer_agent(&mut self, mesh: &NavigationMesh3D, index: usize, time_step: f64) {
		let agent = &mut self.agent_list[index];
		agent.desired_x = 0.0;
		agent.desired_z = 0.0;
		if agent.polygon == 0 {
			return;
		}
		let Some((corridor, goal)) = &agent.corridor else {
			return;
		};
		let goal = *goal;
		if agent.state == NavigationAgentState3D::Arrived {
			// 다른 에이전트에 밀려났으면 다시 간다.
			let shift_x = agent.x - agent.arrived_x;
			let shift_z = agent.z - agent.arrived_z;
			if shift_x * shift_x + shift_z * shift_z > agent.radius * agent.radius {
				if agent.is_yield_enabled || agent.yield_phase != YieldPhase3D::None {
					// 지나가는 에이전트를 되밀지 않고 기다렸다가 돌아간다.
					self.wait_aside(index);
					return;
				}
				agent.state = NavigationAgentState3D::Walking;
			}
		}
		if agent.state != NavigationAgentState3D::Walking {
			return;
		}
		let corner_list = pull_string(corridor, agent.get_position(), goal);
		let corner_list = agent.use_sight(mesh, corner_list);
		let remaining = measure_corners(agent.get_position(), &corner_list);
		agent.corner_list.clone_from(&corner_list);
		agent.remaining_distance = remaining;

		// 이미 다다른 모서리는 건너뛴다.
		let reach = js_max(0.001, agent.maximum_speed * time_step * 0.5);
		let mut corner_index = 0;
		let (offset_x, offset_z, distance) = loop {
			let corner = &corner_list[corner_index];
			let offset_x = corner.position.x - agent.x;
			let offset_z = corner.position.z - agent.z;
			let distance = (offset_x * offset_x + offset_z * offset_z).sqrt();
			if corner.link_id != 0 && distance <= js_max(reach, agent.radius * 0.5) {
				agent.start_link(corner.link_id, time_step);
				return;
			}
			if distance > reach || corner.link_id != 0 || corner_index + 1 >= corner_list.len() {
				break (offset_x, offset_z, distance);
			}
			if distance > 0.001 {
				// 모서리를 아직 돌지 못해 다음 모서리가 벽에 가렸으면 끝까지 간다. (건너뛰면 벽에 붙어 멈춘다)
				let next = corner_list[corner_index + 1].position;
				let place = agent.get_point();
				if cast_ray(mesh, &place, next.x, next.z, &agent.filter).is_hit {
					break (offset_x, offset_z, distance);
				}
			}
			corner_index += 1;
		};
		agent.next_corner = Some(corner_list[corner_index].position);
		let is_last = corner_index + 1 == corner_list.len();
		let is_near = distance <= agent.stopping_distance || distance <= 0.001;
		if agent.yield_phase != YieldPhase3D::None {
			if is_last && distance <= js_max(reach, agent.radius * 0.1) {
				agent.stop_yield_walk();
				return;
			}
		}
		else if is_last && (is_near || self.is_target_crowded(index, goal, distance)) {
			let agent = &mut self.agent_list[index];
			agent.state = NavigationAgentState3D::Arrived;
			agent.arrived_x = agent.x;
			agent.arrived_z = agent.z;
			agent.remaining_distance = 0.0;
			agent.settled_point = agent.settled_point.or(Some(agent.get_point()));
			return;
		}
		// 끝에서 멈출 수 있는 속도까지만.
		let agent = &mut self.agent_list[index];
		let speed = js_min(agent.maximum_speed, (2.0 * agent.maximum_acceleration * remaining).sqrt());
		let direction_x = offset_x / distance;
		let direction_z = offset_z / distance;
		let sway = ((agent.id as u64 * 7919 % 17) as f64 - 8.0) / 8.0 * SYMMETRY_BREAK;
		agent.desired_x = (direction_x - direction_z * sway) * speed;
		agent.desired_z = (direction_z + direction_x * sway) * speed;
	}

	//==============================================================================
	/// 같은 목표에 먼저 온 이웃에 막혔는지. (여럿이 한자리로 갈 때 둘레에 서게 한다)
	//==============================================================================
	fn is_target_crowded(&self, index: usize, goal: Vector3, distance: f64) -> bool {
		let agent = &self.agent_list[index];
		// 아직 잘 나아가고 있으면 둘레를 돌아 더 다가간다.
		let speed_squared = agent.velocity_x * agent.velocity_x + agent.velocity_z * agent.velocity_z;
		if speed_squared > CROWDED_SPEED * CROWDED_SPEED * agent.maximum_speed * agent.maximum_speed {
			return false;
		}
		for &(other_index, _) in &agent.neighbor_list {
			let other = &self.agent_list[other_index];
			if other.state != NavigationAgentState3D::Arrived || !agent.is_target_shared(other) {
				continue;
			}
			let combined_radius = agent.radius + other.radius;
			let offset_x = other.x - agent.x;
			let offset_z = other.z - agent.z;
			let goal_x = other.x - goal.x;
			let goal_z = other.z - goal.z;
			if offset_x * offset_x + offset_z * offset_z <= combined_radius * combined_radius * 1.21 && goal_x * goal_x + goal_z * goal_z <= distance * distance {
				return true;
			}
		}
		false
	}

	//==============================================================================
	/// 가까운 이웃 모으기. (x 로 줄 세워 훑고, 가까운 것부터 정한 수만 남긴다)
	//==============================================================================
	fn collect_neighbors(&mut self) {
		let mut sorted_list = Vec::new();
		let mut widest = 0.0;
		for (index, agent) in self.agent_list.iter_mut().enumerate() {
			agent.neighbor_list.clear();
			if agent.polygon != 0 && agent.is_avoidance_enabled && agent.state != NavigationAgentState3D::CrossingLink {
				sorted_list.push(index);
				widest = js_max(widest, agent.neighbor_distance);
			}
		}
		sorted_list.sort_by(|&first, &second| self.agent_list[first].x.partial_cmp(&self.agent_list[second].x).unwrap_or(Ordering::Equal).then(first.cmp(&second)));
		for first in 0..sorted_list.len() {
			let agent_index = sorted_list[first];
			for &other_index in &sorted_list[first + 1..] {
				let agent = &self.agent_list[agent_index];
				let other = &self.agent_list[other_index];
				let offset_x = other.x - agent.x;
				if offset_x > widest {
					break;
				}
				let offset_z = other.z - agent.z;
				if (other.y - agent.y).abs() >= js_max(agent.height, other.height) {
					continue;
				}
				let distance_squared = offset_x * offset_x + offset_z * offset_z;
				let is_seen = distance_squared <= agent.neighbor_distance * agent.neighbor_distance;
				let is_seen_back = distance_squared <= other.neighbor_distance * other.neighbor_distance;
				if is_seen {
					self.agent_list[agent_index].neighbor_list.push((other_index, distance_squared));
				}
				if is_seen_back {
					self.agent_list[other_index].neighbor_list.push((agent_index, distance_squared));
				}
			}
		}
		for agent in &mut self.agent_list {
			agent.neighbor_list.sort_by(|first, second| first.1.partial_cmp(&second.1).unwrap_or(Ordering::Equal).then(first.0.cmp(&second.0)));
			agent.neighbor_list.truncate(agent.maximum_neighbor_count);
		}
	}

	//==============================================================================
	/// 좁은 길을 막고 선 에이전트를 비키게 하고, 다 지나갔으면 돌려보내기.
	//==============================================================================
	fn give_way(&mut self, mesh: &NavigationMesh3D, time_step: f64) {
		if !self.agent_list.iter().any(|agent| agent.is_yield_enabled || agent.yield_phase != YieldPhase3D::None) {
			return;
		}
		for index in 0..self.agent_list.len() {
			if self.agent_list[index].state == NavigationAgentState3D::Idle {
				self.update_idle_place(index);
			}
			let agent = &self.agent_list[index];
			let is_calm = agent.yield_phase == YieldPhase3D::None && agent.neighbor_list.iter().all(|&(other_index, _)| self.agent_list[other_index].yield_phase == YieldPhase3D::None);
			let agent = &mut self.agent_list[index];
			let speed_squared = agent.velocity_x * agent.velocity_x + agent.velocity_z * agent.velocity_z;
			let is_blocked = agent.state == NavigationAgentState3D::Walking && !agent.neighbor_list.is_empty() && speed_squared <= CROWDED_SPEED * CROWDED_SPEED * agent.maximum_speed * agent.maximum_speed;
			agent.blocked_time = if is_blocked { agent.blocked_time + time_step } else { 0.0 };
			agent.stall_time = if is_blocked && agent.yield_phase != YieldPhase3D::None { agent.stall_time + time_step } else { 0.0 };
			if is_calm {
				agent.yield_turn_count = 0;
			}
		}
		for index in 0..self.agent_list.len() {
			if self.agent_list[index].blocked_time < YIELD_BLOCKED_TIME {
				continue;
			}
			if let Some(other_index) = self.find_blocker(index) {
				let is_started = self.start_yield(mesh, other_index, index);
				self.agent_list[index].blocked_time = if is_started { 0.0 } else { YIELD_BLOCKED_TIME - YIELD_RETRY_TIME };
			}
		}
		for index in 0..self.agent_list.len() {
			let agent = &self.agent_list[index];
			if agent.yield_phase == YieldPhase3D::Leaving && agent.state == NavigationAgentState3D::Arrived {
				if !self.is_place_needed(index) {
					self.start_return(mesh, index);
				}
			}
			else if agent.yield_phase != YieldPhase3D::None && agent.stall_time >= YIELD_STALL_TIME {
				let is_waiting = agent.yield_phase == YieldPhase3D::Returning && !self.is_place_taken(index);
				let agent = &mut self.agent_list[index];
				if is_waiting {
					// 마주 오는 에이전트가 있다. 여기서 기다렸다가 다시 돌아간다.
					agent.yield_phase = YieldPhase3D::Leaving;
				}
				agent.stop_yield_walk();
			}
		}
	}

	//==============================================================================
	/// 막힌 에이전트의 길을 막고 선 이웃 찾기. (비켜 줄 수 있는 가장 가까운 것)
	//==============================================================================
	fn find_blocker(&self, index: usize) -> Option<usize> {
		let agent = &self.agent_list[index];
		for &(other_index, distance_squared) in &agent.neighbor_list {
			let other = &self.agent_list[other_index];
			let combined_radius = agent.radius + other.radius;
			if distance_squared > combined_radius * combined_radius * 2.25 {
				return None;
			}
			let is_standing = other.state == NavigationAgentState3D::Arrived || other.state == NavigationAgentState3D::Idle || other.yield_phase == YieldPhase3D::Returning;
			// 새 목표의 길 찾기를 기다리는 에이전트는 곧 스스로 떠난다.
			let is_able = other.is_yield_enabled && is_standing && !other.is_path_needed && other.polygon != 0 && !agent.is_target_shared(other) && other.can_take_turn(agent);
			if is_able && agent.measure_path_to(other.x, other.z, combined_radius * 0.98).is_some() {
				return Some(other_index);
			}
		}
		None
	}

	//==============================================================================
	/// 비켜 서기 시작. (index 의 에이전트가 walker_index 의 막힌 에이전트에게, 설 자리가 없으면 거짓)
	//==============================================================================
	fn start_yield(&mut self, mesh: &NavigationMesh3D, index: usize, walker_index: usize) -> bool {
		let Some((position, corridor)) = self.find_yield_spot(mesh, index, walker_index) else {
			return false;
		};
		let walker = &self.agent_list[walker_index];
		let walker_phase = walker.yield_phase;
		let walker_turn_count = walker.yield_turn_count;
		let agent = &mut self.agent_list[index];
		if agent.yield_phase == YieldPhase3D::None {
			agent.yield_state = agent.state;
		}
		agent.yield_turn_count = if walker_phase == YieldPhase3D::None {
			0
		}
		else if walker_phase == YieldPhase3D::Leaving && walker_turn_count == 0 {
			1
		}
		else {
			agent.yield_turn_count.max(walker_turn_count) + 1
		};
		agent.yield_phase = YieldPhase3D::Leaving;
		agent.corner_list = pull_string(&corridor, agent.get_position(), position);
		agent.corridor = Some((corridor, position));
		agent.is_partial = false;
		agent.is_path_needed = false;
		agent.detour_count = 0;
		agent.blocked_time = 0.0;
		agent.stall_time = 0.0;
		agent.state = NavigationAgentState3D::Walking;
		true
	}

	//==============================================================================
	/// 비켜 설 자리 찾기. (막힌 에이전트의 길을 앞으로 따라가며 옆으로 벗어날 수 있는 첫 자리, 길이 끝나면 그 너머)
	//==============================================================================
	fn find_yield_spot(&self, mesh: &NavigationMesh3D, index: usize, walker_index: usize) -> Option<(Vector3, NavigationCorridor3D)> {
		let agent = &self.agent_list[index];
		let walker = &self.agent_list[walker_index];
		let combined_radius = agent.radius + walker.radius;
		let clearance = combined_radius * YIELD_CLEARANCE;
		let step = js_max(0.05, agent.radius * 0.5);
		let limit = agent.neighbor_distance * YIELD_SEARCH_SCALE;
		let first = walker.measure_path_to(agent.x, agent.z, combined_radius).unwrap_or(0.0);
		// 다음에 볼 자리까지 길을 따라간 거리.
		let mut place = first;
		let mut travel = 0.0;
		let mut previous = walker.get_position();
		let mut direction_x = 0.0;
		let mut direction_z = 0.0;
		for corner in &walker.corner_list {
			let end = corner.position;
			let offset_x = end.x - previous.x;
			let offset_z = end.z - previous.z;
			let length = (offset_x * offset_x + offset_z * offset_z).sqrt();
			if length > 0.001 {
				direction_x = offset_x / length;
				direction_z = offset_z / length;
				let is_left = (agent.x - previous.x) * -direction_z + (agent.z - previous.z) * direction_x >= 0.0;
				while place <= travel + length && place <= first + limit {
					let amount = (place - travel) / length;
					place += step;
					let center = Vector3::create(previous.x + offset_x * amount, previous.y + (end.y - previous.y) * amount, previous.z + offset_z * amount);
					let Some(point) = mesh.find_nearest_point(center, &agent.filter) else {
						continue;
					};
					// 지금 치우친 쪽을 먼저 본다.
					for side in if is_left { [1.0, -1.0] } else { [-1.0, 1.0] } {
						let spot = self.check_yield_spot(mesh, index, walker_index, &point, -direction_z * side * clearance, direction_x * side * clearance);
						if spot.is_some() {
							return spot;
						}
					}
				}
			}
			travel += length;
			previous = end;
			if corner.link_id != 0 {
				return None;
			}
		}
		let last = mesh.find_nearest_point(previous, &agent.filter)?;
		if direction_x == 0.0 && direction_z == 0.0 {
			return None;
		}
		let mut distance = clearance;
		while travel + distance <= first + limit {
			let spot = self.check_yield_spot(mesh, index, walker_index, &last, direction_x * distance, direction_z * distance);
			if spot.is_some() {
				return spot;
			}
			distance += step;
		}
		None
	}

	//==============================================================================
	/// 비켜 설 자리로 쓸 수 있는지 보기. (면 위에서 곧게 닿고, 막힌 에이전트의 길과 선 에이전트를 비켜나고, 걸어갈 수 있다)
	/// - point 는 막힌 에이전트의 길 위의 자리, offset_x 와 offset_z 는 거기서 옮길 거리다.
	//==============================================================================
	fn check_yield_spot(&self, mesh: &NavigationMesh3D, index: usize, walker_index: usize, point: &NavigationPoint3D, offset_x: f64, offset_z: f64) -> Option<(Vector3, NavigationCorridor3D)> {
		let agent = &self.agent_list[index];
		let walker = &self.agent_list[walker_index];
		let x = point.position.x + offset_x;
		let z = point.position.z + offset_z;
		if walker.measure_path_to(x, z, agent.radius + walker.radius).is_some() {
			return None;
		}
		let ray = cast_ray(mesh, point, x, z, &agent.filter);
		if ray.is_hit {
			return None;
		}
		let position = mesh.clamp_to_polygon(ray.polygon, Vector3::create(x, point.position.y, z));
		for (other_index, other) in self.agent_list.iter().enumerate() {
			// 서 있는 자리나 비켜 서러 가는 자리를 차지한 에이전트.
			let is_walking = other.state == NavigationAgentState3D::Walking;
			if other_index == index || other_index == walker_index || (is_walking && other.yield_phase != YieldPhase3D::Leaving) {
				continue;
			}
			let (other_x, other_z) = match &other.corridor {
				Some((_, goal)) if is_walking => (goal.x, goal.z),
				_ => (other.x, other.z),
			};
			let gap_x = other_x - x;
			let gap_z = other_z - z;
			let combined_radius = agent.radius + other.radius;
			if (other.y - position.y).abs() < js_max(agent.height, other.height) && gap_x * gap_x + gap_z * gap_z < combined_radius * combined_radius {
				return None;
			}
		}
		let end = NavigationPoint3D { position, polygon: ray.polygon };
		let corridor = find_corridor(mesh, &agent.get_point(), &end, &agent.filter);
		corridor.is_complete.then_some((position, corridor))
	}

	//==============================================================================
	/// 목표 없이 선 에이전트의 자리 적어 두기. (비켜 주는 에이전트가 밀려났으면 기다렸다가 돌아가게 한다)
	//==============================================================================
	fn update_idle_place(&mut self, index: usize) {
		let agent = &mut self.agent_list[index];
		if !agent.is_yield_enabled || agent.polygon == 0 {
			agent.settled_point = None;
			return;
		}
		let Some(settled) = agent.settled_point else {
			agent.settled_point = Some(agent.get_point());
			return;
		};
		let shift_x = agent.x - settled.position.x;
		let shift_z = agent.z - settled.position.z;
		if shift_x * shift_x + shift_z * shift_z > agent.radius * agent.radius {
			self.wait_aside(index);
		}
	}

	//==============================================================================
	/// 밀려난 자리에서 기다리기. (길이 비면 선 자리로 돌아간다)
	//==============================================================================
	fn wait_aside(&mut self, index: usize) {
		let agent = &self.agent_list[index];
		let is_passed = agent.neighbor_list.iter().any(|&(other_index, _)| {
			let other = &self.agent_list[other_index];
			other.state == NavigationAgentState3D::Walking && other.yield_phase == YieldPhase3D::None
		});
		let agent = &mut self.agent_list[index];
		// 있던 자리의 면이 없어졌으면 여기가 새 자리다.
		agent.settled_point = agent.settled_point.or(Some(agent.get_point()));
		if agent.yield_phase == YieldPhase3D::None {
			agent.yield_state = agent.state;
		}
		if is_passed {
			agent.yield_turn_count = 0;
		}
		agent.yield_phase = YieldPhase3D::Leaving;
		agent.stop_yield_walk();
	}

	//==============================================================================
	/// 선 자리를 지나갈 에이전트가 남았는지.
	//==============================================================================
	fn is_place_needed(&self, index: usize) -> bool {
		let agent = &self.agent_list[index];
		let Some(settled) = agent.settled_point else {
			return false;
		};
		self.agent_list.iter().enumerate().any(|(other_index, other)| {
			other_index != index
				&& other.state == NavigationAgentState3D::Walking
				&& other.measure_path_to(settled.position.x, settled.position.z, agent.radius + other.radius).is_some_and(|distance| distance <= agent.neighbor_distance * YIELD_SEARCH_SCALE)
		})
	}

	//==============================================================================
	/// 선 자리를 다른 에이전트가 차지하고 섰는지.
	//==============================================================================
	fn is_place_taken(&self, index: usize) -> bool {
		let agent = &self.agent_list[index];
		let Some(settled) = agent.settled_point else {
			return false;
		};
		let home = settled.position;
		self.agent_list.iter().enumerate().any(|(other_index, other)| {
			let combined_radius = agent.radius + other.radius;
			let is_standing = other.yield_phase == YieldPhase3D::None && (other.state == NavigationAgentState3D::Arrived || other.state == NavigationAgentState3D::Idle);
			let offset_x = other.x - home.x;
			let offset_z = other.z - home.z;
			other_index != index && is_standing && (other.y - home.y).abs() < js_max(agent.height, other.height) && offset_x * offset_x + offset_z * offset_z < combined_radius * combined_radius
		})
	}

	//==============================================================================
	/// 선 자리로 돌아가기 시작. (돌아갈 길에 걷는 에이전트가 있으면 기다리고, 갈 수 없게 됐으면 여기에 머문다)
	//==============================================================================
	fn start_return(&mut self, mesh: &NavigationMesh3D, index: usize) {
		let agent = &self.agent_list[index];
		let Some(settled) = agent.settled_point else {
			return;
		};
		let corridor = find_corridor(mesh, &agent.get_point(), &settled, &agent.filter);
		if !corridor.is_complete || agent.yield_turn_count >= YIELD_MAXIMUM_TURNS {
			let agent = &mut self.agent_list[index];
			agent.yield_phase = YieldPhase3D::Returning;
			agent.stop_yield_walk();
			return;
		}
		let corner_list = pull_string(&corridor, agent.get_position(), settled.position);
		let is_crossed = self.agent_list.iter().enumerate().any(|(other_index, other)| {
			other_index != index && other.state == NavigationAgentState3D::Walking && measure_path(agent.x, agent.z, &corner_list, other.x, other.z, agent.radius + other.radius).is_some()
		});
		if is_crossed {
			return;
		}
		let agent = &mut self.agent_list[index];
		agent.corner_list = corner_list;
		agent.yield_phase = YieldPhase3D::Returning;
		agent.yield_turn_count += 1;
		agent.corridor = Some((corridor, settled.position));
		agent.is_partial = false;
		agent.detour_count = 0;
		agent.blocked_time = 0.0;
		agent.stall_time = 0.0;
		agent.state = NavigationAgentState3D::Walking;
	}

	//==============================================================================
	/// 이웃과 벽을 피하는 속도 고르기.
	//==============================================================================
	fn choose_velocity(&mut self, mesh: &NavigationMesh3D, index: usize, time_step: f64) {
		let agent = &self.agent_list[index];
		if agent.polygon == 0 || agent.state == NavigationAgentState3D::CrossingLink {
			return;
		}
		let mut chosen = (agent.desired_x, agent.desired_z);
		if agent.is_avoidance_enabled && !agent.neighbor_list.is_empty() {
			let planes = &mut self.planes;
			planes.clear();
			let wall_distance = agent.maximum_speed * agent.wall_time_horizon;
			for wall in collect_walls(mesh, agent.polygon, agent.x, agent.z, wall_distance, &agent.filter) {
				let edge_x = wall[2] - wall[0];
				let edge_z = wall[3] - wall[1];
				let length = (edge_x * edge_x + edge_z * edge_z).sqrt();
				let amount = compute_segment_amount(agent.x, agent.z, wall[0], wall[1], wall[2], wall[3]);
				let distance = (edge_x * (agent.z - wall[1]) - edge_z * (agent.x - wall[0])) / length;
				// 벽의 옆을 지나 돌아가는 중이거나 벽 뒤에 있으면 막지 않는다.
				if amount > 0.0 && amount < 1.0 && distance >= -0.001 {
					planes.add(-edge_z / length, edge_x / length, -js_max(0.0, distance) / agent.wall_time_horizon);
				}
			}
			planes.fix();
			for &(other_index, _) in &agent.neighbor_list {
				let other = &self.agent_list[other_index];
				let share = match agent.avoidance_priority.cmp(&other.avoidance_priority) {
					// 우선순위가 높으면 비키지 않는다. (상대가 다 비킨다)
					Ordering::Less => continue,
					Ordering::Equal => 0.5,
					Ordering::Greater => 1.0,
				};
				planes.add_agent(&NavigationEncounter3D {
					relative_x: other.x - agent.x,
					relative_z: other.z - agent.z,
					velocity_x: agent.velocity_x,
					velocity_z: agent.velocity_z,
					other_velocity_x: other.velocity_x,
					other_velocity_z: other.velocity_z,
					combined_radius: agent.radius + other.radius,
					time_horizon: agent.time_horizon,
					time_step,
					share,
					tie_sign: if agent.id < other.id { 1.0 } else { -1.0 },
				});
			}
			chosen = planes.solve(agent.maximum_speed, chosen);
		}
		// 가속 한도.
		let agent = &mut self.agent_list[index];
		let change_x = chosen.0 - agent.velocity_x;
		let change_z = chosen.1 - agent.velocity_z;
		let change = (change_x * change_x + change_z * change_z).sqrt();
		let limit = agent.maximum_acceleration * time_step;
		if change > limit {
			chosen = (agent.velocity_x + change_x / change * limit, agent.velocity_z + change_z / change * limit);
		}
		agent.new_x = chosen.0;
		agent.new_z = chosen.1;
	}

	//==============================================================================
	/// 겹친 에이전트 밀어내기. (반씩, 밖에서 옮기는 쪽은 두고 상대가 다 물러난다)
	//==============================================================================
	fn separate(&mut self, mesh: &NavigationMesh3D) {
		for _ in 0..SEPARATION_ITERATIONS {
			let mut shift_list = Vec::with_capacity(self.agent_list.len());
			for agent in &self.agent_list {
				let mut shift_x = 0.0;
				let mut shift_z = 0.0;
				for &(other_index, _) in &agent.neighbor_list {
					let other = &self.agent_list[other_index];
					let combined_radius = agent.radius + other.radius;
					let offset_x = agent.x - other.x;
					let offset_z = agent.z - other.z;
					let distance_squared = offset_x * offset_x + offset_z * offset_z;
					if agent.is_moved_externally || distance_squared >= combined_radius * combined_radius {
						continue;
					}
					let distance = distance_squared.sqrt();
					if distance < 0.0001 {
						// 한자리에 겹쳤으면 번호로 갈라선다.
						let side = if agent.id < other.id { -1.0 } else { 1.0 };
						shift_x += side * combined_radius * 0.5;
						continue;
					}
					let share = if other.is_moved_externally { 1.0 } else { 0.5 };
					let push = (combined_radius - distance) * share / distance;
					shift_x += offset_x * push;
					shift_z += offset_z * push;
				}
				shift_list.push((shift_x, shift_z));
			}
			let mut is_moved = false;
			for (agent, (shift_x, shift_z)) in self.agent_list.iter_mut().zip(shift_list) {
				if shift_x != 0.0 || shift_z != 0.0 {
					agent.slide(mesh, agent.x + shift_x, agent.z + shift_z);
					is_moved = true;
				}
			}
			if !is_moved {
				return;
			}
		}
	}
}
