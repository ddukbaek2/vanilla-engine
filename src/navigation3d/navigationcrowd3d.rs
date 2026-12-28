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
		self.is_path_needed = self.target.is_some();
		self.corridor = None;
		self.state = if self.target.is_some() { NavigationAgentState3D::Waiting } else { NavigationAgentState3D::Idle };
	}

	//==============================================================================
	/// 면에 붙이고 길이 아직 쓸 수 있는지 보기.
	//==============================================================================
	fn place(&mut self, mesh: &NavigationMesh3D, is_mesh_changed: bool) {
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
			self.drop_path();
			return;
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
		let mut portal = [0.0; 6];
		for index in (visited_index + 1..moved.polygon_list.len()).rev() {
			let polygon = moved.polygon_list[index];
			let next = moved.polygon_list[index - 1];
			let tile = mesh.get_tile_of_polygon(polygon);
			let polygon_index = (polygon % POLYGON_RANGE) as usize;
			if let Some(link) = tile.get_links(polygon_index).find(|link| link.target == next) {
				portal = tile.get_portal(polygon_index, &link);
			}
			polygon_list.push(polygon);
			portal_list.push(portal);
		}
		let mut link_list = vec![0; polygon_list.len()];
		self.detour_count = if polygon_list.is_empty() { 0 } else { self.detour_count + polygon_list.len() };
		if self.detour_count > MAXIMUM_DETOUR_COUNT {
			self.is_path_needed = self.target.is_some();
		}
		polygon_list.extend_from_slice(&corridor.polygon_list[corridor_index..]);
		portal_list.extend_from_slice(&corridor.portal_list[corridor_index..]);
		link_list.extend_from_slice(&corridor.link_list[corridor_index..]);
		corridor.polygon_list = polygon_list;
		corridor.portal_list = portal_list;
		corridor.link_list = link_list;
	}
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
				agent.state = NavigationAgentState3D::Walking;
			}
		}
		if agent.state != NavigationAgentState3D::Walking {
			return;
		}
		let corner_list = pull_string(corridor, agent.get_position(), goal);
		let mut remaining = 0.0;
		let mut previous = agent.get_position();
		for corner in &corner_list {
			let offset_x = corner.position.x - previous.x;
			let offset_y = corner.position.y - previous.y;
			let offset_z = corner.position.z - previous.z;
			remaining += (offset_x * offset_x + offset_y * offset_y + offset_z * offset_z).sqrt();
			previous = corner.position;
		}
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
		if is_last && (is_near || self.is_target_crowded(index, goal, distance)) {
			let agent = &mut self.agent_list[index];
			agent.state = NavigationAgentState3D::Arrived;
			agent.arrived_x = agent.x;
			agent.arrived_z = agent.z;
			agent.remaining_distance = 0.0;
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
		let Some(target) = agent.target else {
			return false;
		};
		// 아직 잘 나아가고 있으면 둘레를 돌아 더 다가간다.
		let speed_squared = agent.velocity_x * agent.velocity_x + agent.velocity_z * agent.velocity_z;
		if speed_squared > CROWDED_SPEED * CROWDED_SPEED * agent.maximum_speed * agent.maximum_speed {
			return false;
		}
		for &(other_index, _) in &agent.neighbor_list {
			let other = &self.agent_list[other_index];
			let Some(other_target) = other.target else {
				continue;
			};
			if other.state != NavigationAgentState3D::Arrived {
				continue;
			}
			let combined_radius = agent.radius + other.radius;
			let target_x = other_target.x - target.x;
			let target_z = other_target.z - target.z;
			if target_x * target_x + target_z * target_z > combined_radius * combined_radius {
				continue;
			}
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
