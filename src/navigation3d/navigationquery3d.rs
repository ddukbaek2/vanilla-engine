//==============================================================================
//! 내비게이션 메시에서 찾기. (필터, 자리, 길, 광선과 미끄러짐과 벽의 결과)
//! - 원본 src/navigation3d/navigationquery3d.js 와 같은 API, 같은 셈이다.
//==============================================================================
use super::navigationmesh3d::NavigationMesh3D;
use super::navigationsettings3d::NAVIGATION3D_MAXIMUM_AREAS;
use super::navigationtile3d::{compute_segment_amount, NavigationTile3D, POLYGON_RANGE};
use crate::base::vector3::Vector3;
use crate::base::jsmath::{js_max, js_min};
use std::collections::HashMap;

/// 꼭지가 문의 선 위에 있다고 보는 기울기.
const STRAIGHT_FUNNEL_SINE: f64 = 0.000001;
/// 타일 자리의 한도.
const TILE_LIMIT: f64 = 1048576.0;

//==============================================================================
/// 찾기 필터. (구역 값마다 비용과 막기, 자리를 찾을 범위)
///
/// # 예제
/// 늪을 피하고 문을 막는 필터
/// ```rust
/// use vanilla::navigation3d::NavigationQueryFilter3D;
///
/// let swamp = 2;
/// let door = 3;
/// let mut filter = NavigationQueryFilter3D::new();
/// filter.set_area_cost(swamp, 5.0);
/// filter.set_area_blocked(door, true);
/// assert_eq!((filter.get_area_cost(swamp), filter.is_area_blocked(door)), (5.0, true));
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct NavigationQueryFilter3D {
	/// 준 자리에서 면을 찾을 범위. (반 크기)
	pub search_half_extents: Vector3,
	/// 길을 찾으며 볼 다각형의 한도. (0 이면 끝까지)
	pub maximum_node_count: usize,
	area_costs: [f64; NAVIGATION3D_MAXIMUM_AREAS],
	area_blocked: [bool; NAVIGATION3D_MAXIMUM_AREAS],
	minimum_cost: f64,
}

impl Default for NavigationQueryFilter3D {
	//==============================================================================
	/// 기본값. (new 와 같다)
	//==============================================================================
	fn default() -> NavigationQueryFilter3D {
		NavigationQueryFilter3D::new()
	}
}

impl NavigationQueryFilter3D {
	//==============================================================================
	/// 생성. (모든 구역의 비용이 1, 막힌 구역 없음)
	///
	/// # 돌려줌
	/// 새 필터.
	//==============================================================================
	pub fn new() -> NavigationQueryFilter3D {
		NavigationQueryFilter3D {
			search_half_extents: Vector3::create(1.0, 2.0, 1.0),
			maximum_node_count: 0,
			area_costs: [1.0; NAVIGATION3D_MAXIMUM_AREAS],
			area_blocked: [false; NAVIGATION3D_MAXIMUM_AREAS],
			minimum_cost: 1.0,
		}
	}

	//==============================================================================
	/// 구역의 비용 설정.
	///
	/// # 인자
	/// - `area`: 구역 값.
	/// - `cost`: 거리에 곱할 비용. (0 보다 커야 한다, 1 이 보통 땅)
	//==============================================================================
	pub fn set_area_cost(&mut self, area: u8, cost: f64) {
		if (area as usize) < NAVIGATION3D_MAXIMUM_AREAS && cost > 0.0 {
			self.area_costs[area as usize] = cost;
			self.minimum_cost = self.area_costs.iter().fold(self.area_costs[0], |minimum, &value| js_min(minimum, value));
		}
	}

	//==============================================================================
	/// 구역의 비용 반환.
	///
	/// # 인자
	/// - `area`: 구역 값.
	///
	/// # 돌려줌
	/// 비용. (없는 값이면 1)
	//==============================================================================
	pub fn get_area_cost(&self, area: u8) -> f64 {
		self.area_costs.get(area as usize).copied().unwrap_or(1.0)
	}

	//==============================================================================
	/// 구역 막기 설정. (막힌 구역은 찾지도 지나가지도 않는다)
	///
	/// # 인자
	/// - `area`: 구역 값.
	/// - `is_blocked`: 막을지.
	//==============================================================================
	pub fn set_area_blocked(&mut self, area: u8, is_blocked: bool) {
		if let Some(blocked) = self.area_blocked.get_mut(area as usize) {
			*blocked = is_blocked;
		}
	}

	//==============================================================================
	/// 구역이 막혔는지.
	///
	/// # 인자
	/// - `area`: 구역 값.
	///
	/// # 돌려줌
	/// 막혔으면 true.
	//==============================================================================
	pub fn is_area_blocked(&self, area: u8) -> bool {
		self.area_blocked.get(area as usize).copied().unwrap_or(false)
	}
}

//==============================================================================
/// 메시 위의 자리. (면에 붙인 점과 그 다각형)
///
/// # 예제
/// 자리에서 가장 가까운 면 찾기
/// ```rust
/// use vanilla::{Quaternion, Vector3};
/// use vanilla::navigation3d::{NavigationArea3D, NavigationMesh3D, NavigationMeshSettings3D, NavigationMeshSource3D, NavigationQueryFilter3D};
/// use vanilla::physics3d::Box3D;
///
/// let mut source = NavigationMeshSource3D::new();
/// source.add_shape(Box3D::make_box(10.0, 0.5, 10.0), Vector3::create(0.0, -0.5, 0.0), Quaternion::identity(), NavigationArea3D::WALKABLE);
/// let mesh = NavigationMesh3D::build(&NavigationMeshSettings3D::new(), &source);
/// let point = mesh.find_nearest_point(Vector3::create(3.0, 1.0, 2.0), &NavigationQueryFilter3D::new()).expect("point");
/// assert_eq!(point.position, Vector3::create(3.0, 0.0, 2.0));
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NavigationPoint3D {
	/// 면 위의 자리. (월드)
	pub position: Vector3,
	/// 다각형 번호. (타일이 다시 구워지면 무효가 된다)
	pub polygon: u64,
}

//==============================================================================
/// 길 찾기의 결과.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavigationPathStatus3D {
	/// 목표까지 닿는다.
	Complete = 0,
	/// 닿을 수 없어 가장 가까운 데까지만 간다.
	Partial = 1,
	/// 시작이나 목표의 둘레에 면이 없다.
	Invalid = 2,
}

//==============================================================================
/// 길의 꺾이는 점 하나.
///
/// # 예제
/// 사다리로 가는 점인지 보기
/// ```rust
/// use vanilla::Vector3;
/// use vanilla::navigation3d::NavigationPathPoint3D;
///
/// let path_point = NavigationPathPoint3D {
/// 	position: Vector3::zero(),
/// 	polygon: 0,
/// 	link_id: 7,
/// };
/// assert!(path_point.link_id != 0);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NavigationPathPoint3D {
	/// 자리. (월드)
	pub position: Vector3,
	/// 이 점에서 들어서는 다각형 번호.
	pub polygon: u64,
	/// 이 점에서 다음 점까지가 이음이면 그 번호. (아니면 0)
	pub link_id: u32,
}

//==============================================================================
/// 찾은 길.
///
/// # 예제
/// 길을 찾아 길이 읽기
/// ```rust
/// use vanilla::{Quaternion, Vector3};
/// use vanilla::navigation3d::{NavigationArea3D, NavigationMesh3D, NavigationMeshSettings3D, NavigationMeshSource3D, NavigationPathStatus3D, NavigationQueryFilter3D};
/// use vanilla::physics3d::Box3D;
///
/// let mut source = NavigationMeshSource3D::new();
/// source.add_shape(Box3D::make_box(10.0, 0.5, 10.0), Vector3::create(0.0, -0.5, 0.0), Quaternion::identity(), NavigationArea3D::WALKABLE);
/// source.add_shape(Box3D::make_box(0.5, 2.0, 6.0), Vector3::create(0.0, 1.0, 0.0), Quaternion::identity(), NavigationArea3D::WALKABLE);
/// let mesh = NavigationMesh3D::build(&NavigationMeshSettings3D::new(), &source);
/// let path = mesh.find_path(Vector3::create(-5.0, 0.0, 0.0), Vector3::create(5.0, 0.0, 0.0), &NavigationQueryFilter3D::new());
/// assert_eq!(path.status, NavigationPathStatus3D::Complete);
/// assert!(path.get_length() > 10.0);
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq)]
pub struct NavigationPath3D {
	/// 결과.
	pub status: NavigationPathStatus3D,
	/// 시작부터 끝까지 꺾이는 점.
	pub points: Vec<NavigationPathPoint3D>,
	/// 지나는 다각형 번호.
	pub polygons: Vec<u64>,
	/// 구역 비용까지 곱한 어림 비용.
	pub cost: f64,
}

impl Default for NavigationPath3D {
	//==============================================================================
	/// 기본값. (new 와 같다)
	//==============================================================================
	fn default() -> NavigationPath3D {
		NavigationPath3D::new()
	}
}

impl NavigationPath3D {
	//==============================================================================
	/// 생성. (빈 길)
	///
	/// # 돌려줌
	/// Invalid 인 빈 길.
	//==============================================================================
	pub fn new() -> NavigationPath3D {
		NavigationPath3D {
			status: NavigationPathStatus3D::Invalid,
			points: Vec::new(),
			polygons: Vec::new(),
			cost: 0.0,
		}
	}

	//==============================================================================
	/// 길이 반환. (꺾이는 점을 곧게 이은 길이)
	///
	/// # 돌려줌
	/// 길이.
	//==============================================================================
	pub fn get_length(&self) -> f64 {
		let mut length = 0.0;
		for pair in self.points.windows(2) {
			length += pair[1].position.distance(pair[0].position);
		}
		length
	}
}

//==============================================================================
/// 면 위로 쏜 광선의 결과.
///
/// # 예제
/// 벽에 막힌 자리 읽기
/// ```rust
/// use vanilla::{Quaternion, Vector3};
/// use vanilla::navigation3d::{NavigationArea3D, NavigationMesh3D, NavigationMeshSettings3D, NavigationMeshSource3D, NavigationQueryFilter3D};
/// use vanilla::physics3d::Box3D;
///
/// let mut source = NavigationMeshSource3D::new();
/// source.add_shape(Box3D::make_box(10.0, 0.5, 10.0), Vector3::create(0.0, -0.5, 0.0), Quaternion::identity(), NavigationArea3D::WALKABLE);
/// let mesh = NavigationMesh3D::build(&NavigationMeshSettings3D::new(), &source);
/// let filter = NavigationQueryFilter3D::new();
/// let start = mesh.find_nearest_point(Vector3::zero(), &filter).expect("start");
/// let result = mesh.raycast(&start, Vector3::create(20.0, 0.0, 0.0), &filter).expect("result");
/// assert!(result.is_hit && result.position.x > 9.0 && result.normal.x == -1.0);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NavigationRaycastResult3D {
	/// 끝에 닿기 전에 막혔는지.
	pub is_hit: bool,
	/// 간 거리의 비. (막히지 않으면 1)
	pub fraction: f64,
	/// 멈춘 자리. (면 위)
	pub position: Vector3,
	/// 막은 변의 안쪽 방향. (수평 단위, 막히지 않으면 0)
	pub normal: Vector3,
	/// 멈춘 다각형 번호.
	pub polygon: u64,
}

//==============================================================================
/// 가장 가까운 벽의 자리.
///
/// # 예제
/// 벽까지의 거리
/// ```rust
/// use vanilla::{Quaternion, Vector3};
/// use vanilla::navigation3d::{NavigationArea3D, NavigationMesh3D, NavigationMeshSettings3D, NavigationMeshSource3D, NavigationQueryFilter3D};
/// use vanilla::physics3d::Box3D;
///
/// let mut source = NavigationMeshSource3D::new();
/// source.add_shape(Box3D::make_box(4.0, 0.5, 4.0), Vector3::create(0.0, -0.5, 0.0), Quaternion::identity(), NavigationArea3D::WALKABLE);
/// let mesh = NavigationMesh3D::build(&NavigationMeshSettings3D::new(), &source);
/// let filter = NavigationQueryFilter3D::new();
/// let point = mesh.find_nearest_point(Vector3::create(3.0, 0.0, 0.0), &filter).expect("point");
/// let edge = mesh.find_closest_edge(&point, 5.0, &filter).expect("edge");
/// assert!((edge.distance - 0.6).abs() < 1e-9);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NavigationEdgeResult3D {
	/// 벽까지의 수평 거리.
	pub distance: f64,
	/// 벽 위의 가장 가까운 자리.
	pub position: Vector3,
	/// 벽에서 안쪽으로 향하는 방향. (수평 단위)
	pub normal: Vector3,
}

//==============================================================================
/// 다각형들의 길.
//==============================================================================
#[derive(Clone, Debug, Default)]
pub(crate) struct NavigationCorridor3D {
	/// 지나는 다각형 번호.
	pub(crate) polygon_list: Vec<u64>,
	/// 다음 다각형으로 가는 문턱. (오른쪽 끝과 왼쪽 끝, 이음이면 들어가는 자리와 나오는 자리)
	pub(crate) portal_list: Vec<[f64; 6]>,
	/// 다음 다각형으로 가는 이음의 번호. (변으로 가면 0)
	pub(crate) link_list: Vec<u32>,
	pub(crate) is_complete: bool,
	pub(crate) cost: f64,
}

//==============================================================================
/// 가장 가까운 면의 자리 찾기.
//==============================================================================
pub(crate) fn find_nearest_point(mesh: &NavigationMesh3D, position: Vector3, half_extents: Vector3, filter: &NavigationQueryFilter3D) -> Option<NavigationPoint3D> {
	let settings = &mesh.settings;
	let Vector3 { x, y, z } = position;
	let tile_length = settings.tile_size as f64 * settings.cell_size;
	let first_tile_x = js_max(-TILE_LIMIT, ((x - half_extents.x) / tile_length).floor());
	let last_tile_x = js_min(TILE_LIMIT, ((x + half_extents.x) / tile_length).floor());
	let first_tile_z = js_max(-TILE_LIMIT, ((z - half_extents.z) / tile_length).floor());
	let last_tile_z = js_min(TILE_LIMIT, ((z + half_extents.z) / tile_length).floor());
	let mut best: Option<NavigationPoint3D> = None;
	let mut best_distance = f64::MAX;
	let mut best_drop = f64::MAX;
	// 범위가 타일 수보다 넓으면 있는 타일만 훑는다. (어느 쪽이든 z, x 차례)
	let mut tile_list: Vec<&NavigationTile3D> = Vec::new();
	if (last_tile_x - first_tile_x + 1.0) * (last_tile_z - first_tile_z + 1.0) > mesh.get_tile_count() as f64 {
		for tile in mesh.get_sorted_tiles() {
			let tile_x = tile.data.x as f64;
			let tile_z = tile.data.z as f64;
			if tile_x >= first_tile_x && tile_x <= last_tile_x && tile_z >= first_tile_z && tile_z <= last_tile_z {
				tile_list.push(tile);
			}
		}
	}
	else if first_tile_x <= last_tile_x && first_tile_z <= last_tile_z {
		for tile_z in first_tile_z as i32..=last_tile_z as i32 {
			for tile_x in first_tile_x as i32..=last_tile_x as i32 {
				tile_list.extend(mesh.get_tile_at(tile_x, tile_z));
			}
		}
	}
	for tile in tile_list {
		for polygon in 0..tile.data.polygon_count {
			let bounds = &tile.bounds[polygon];
			if bounds[0] > x + half_extents.x || bounds[3] < x - half_extents.x || bounds[1] > y + half_extents.y || bounds[4] < y - half_extents.y || bounds[2] > z + half_extents.z || bounds[5] < z - half_extents.z || filter.is_area_blocked(tile.data.polygon_areas[polygon]) {
				continue;
			}
			let mut point_x = x;
			let mut point_z = z;
			let mut distance = 0.0;
			let is_over = tile.contains_point(polygon, x, z, 0.0);
			if !is_over {
				(point_x, point_z, distance) = tile.find_boundary_point(polygon, x, z);
				if (point_x - x).abs() > half_extents.x || (point_z - z).abs() > half_extents.z {
					continue;
				}
			}
			let height = tile.get_height(polygon, point_x, point_z);
			let drop = (y - height).abs();
			if drop > half_extents.y {
				continue;
			}
			// 바로 위나 아래의 면은 턱 높이 안이면 거리가 없는 것으로 본다.
			let excess = if is_over { js_max(0.0, drop - settings.step_height) } else { drop };
			distance += excess * excess;
			if distance < best_distance || (distance == best_distance && drop < best_drop) {
				best_distance = distance;
				best_drop = drop;
				best = Some(NavigationPoint3D {
					position: Vector3::create(point_x, height, point_z),
					polygon: tile.get_reference(polygon),
				});
			}
		}
	}
	best
}

//==============================================================================
/// 문턱 위에서 앞 점과 목표를 잇는 길이 가장 짧은 자리의 비. (목표가 같은 쪽이면 거울에 비춰 셈한다)
//==============================================================================
fn choose_portal_amount(from_x: f64, from_z: f64, portal: &[f64; 6], goal_x: f64, goal_z: f64) -> f64 {
	let direction_x = portal[3] - portal[0];
	let direction_z = portal[5] - portal[2];
	let length_squared = direction_x * direction_x + direction_z * direction_z;
	if length_squared <= 0.0 {
		return 0.0;
	}
	let from_along = ((from_x - portal[0]) * direction_x + (from_z - portal[2]) * direction_z) / length_squared;
	let goal_along = ((goal_x - portal[0]) * direction_x + (goal_z - portal[2]) * direction_z) / length_squared;
	let from_side = (direction_x * (from_z - portal[2]) - direction_z * (from_x - portal[0])).abs();
	let goal_side = (direction_x * (goal_z - portal[2]) - direction_z * (goal_x - portal[0])).abs();
	let total = from_side + goal_side;
	let amount = if total > 0.0 { from_along + (goal_along - from_along) * (from_side / total) } else { from_along };
	if amount <= 0.0 {
		return 0.0;
	}
	if amount >= 1.0 { 1.0 } else { amount }
}

//==============================================================================
/// 부모에서 온 길.
//==============================================================================
#[derive(Clone, Copy, Debug)]
enum NodeEntrance {
	/// 시작.
	Start,
	/// 변의 이음. (부모 타일의 이음 자리)
	Edge(usize),
	/// 건너뛰는 이음. (목록의 자리 x 2 + 거꾸로)
	Link(usize),
}

//==============================================================================
/// 길 찾기의 노드 하나.
//==============================================================================
#[derive(Clone, Copy, Debug)]
struct SearchNode {
	reference: u64,
	/// 부모 노드. (시작이면 usize::MAX)
	parent: usize,
	entrance: NodeEntrance,
	x: f64,
	y: f64,
	z: f64,
	cost: f64,
	total: f64,
	/// 줄에서의 자리. (없으면 usize::MAX)
	heap_index: usize,
}

//==============================================================================
/// 길 찾기의 노드 자리와 우선순위 줄. (합이 작은 것부터, 같으면 먼저 만든 것부터)
//==============================================================================
#[derive(Default)]
struct NavigationNodePool3D {
	node_list: Vec<SearchNode>,
	heap: Vec<usize>,
	node_of: HashMap<u64, usize>,
}

impl NavigationNodePool3D {
	//==============================================================================
	/// 앞서는지.
	//==============================================================================
	fn is_before(&self, first: usize, second: usize) -> bool {
		let first_total = self.node_list[first].total;
		let second_total = self.node_list[second].total;
		first_total < second_total || (first_total == second_total && first < second)
	}

	//==============================================================================
	/// 줄에 넣거나 앞으로 당기기.
	//==============================================================================
	fn push(&mut self, node: usize) {
		let mut index = self.node_list[node].heap_index;
		if index == usize::MAX {
			index = self.heap.len();
			self.heap.push(node);
		}
		while index > 0 {
			let parent = (index - 1) >> 1;
			if !self.is_before(node, self.heap[parent]) {
				break;
			}
			self.heap[index] = self.heap[parent];
			self.node_list[self.heap[index]].heap_index = index;
			index = parent;
		}
		self.heap[index] = node;
		self.node_list[node].heap_index = index;
	}

	//==============================================================================
	/// 가장 앞선 것 꺼내기.
	//==============================================================================
	fn pop(&mut self) -> Option<usize> {
		let top = *self.heap.first()?;
		let last = self.heap.pop()?;
		self.node_list[top].heap_index = usize::MAX;
		let count = self.heap.len();
		if count == 0 {
			return Some(top);
		}
		let mut index = 0;
		loop {
			let mut child = index * 2 + 1;
			if child >= count {
				break;
			}
			if child + 1 < count && self.is_before(self.heap[child + 1], self.heap[child]) {
				child += 1;
			}
			if !self.is_before(self.heap[child], last) {
				break;
			}
			self.heap[index] = self.heap[child];
			self.node_list[self.heap[index]].heap_index = index;
			index = child;
		}
		self.heap[index] = last;
		self.node_list[last].heap_index = index;
		Some(top)
	}

	//==============================================================================
	/// 이웃 하나를 노드로 넣거나 더 싼 길로 고치기.
	//==============================================================================
	fn visit(&mut self, node: SearchNode) {
		match self.node_of.get(&node.reference) {
			None => {
				let index = self.node_list.len();
				self.node_of.insert(node.reference, index);
				self.node_list.push(node);
				self.push(index);
			}
			Some(&index) => {
				if node.total >= self.node_list[index].total {
					return;
				}
				// 지나온 다각형을 더 싸게 다시 들어가면 부모가 고리가 된다. (셈의 끝자리, 거리보다 싼 이음)
				let mut ancestor = node.parent;
				while ancestor != usize::MAX {
					if ancestor == index {
						return;
					}
					ancestor = self.node_list[ancestor].parent;
				}
				let heap_index = self.node_list[index].heap_index;
				self.node_list[index] = SearchNode {
					heap_index,
					..node
				};
				self.push(index);
			}
		}
	}
}

//==============================================================================
/// 세 값의 거리.
//==============================================================================
fn compute_length(offset_x: f64, offset_y: f64, offset_z: f64) -> f64 {
	(offset_x * offset_x + offset_y * offset_y + offset_z * offset_z).sqrt()
}

//==============================================================================
/// 다각형들의 길 찾기. (A*, 닿지 못하면 목표에 가장 가까운 다각형까지)
//==============================================================================
pub(crate) fn find_corridor(mesh: &NavigationMesh3D, start: &NavigationPoint3D, end: &NavigationPoint3D, filter: &NavigationQueryFilter3D) -> NavigationCorridor3D {
	let mut pool = NavigationNodePool3D::default();
	let goal = end.position;
	let minimum_cost = filter.minimum_cost;
	let make_node = |parent: usize, reference: u64, entrance: NodeEntrance, x: f64, y: f64, z: f64, cost: f64, area: u8| {
		let remaining = compute_length(goal.x - x, goal.y - y, goal.z - z);
		let is_goal = reference == end.polygon;
		let node_cost = if is_goal { cost + remaining * filter.get_area_cost(area) } else { cost };
		let total = if is_goal { node_cost } else { cost + remaining * minimum_cost };
		SearchNode {
			reference,
			parent,
			entrance,
			x,
			y,
			z,
			cost: node_cost,
			total,
			heap_index: usize::MAX,
		}
	};
	pool.visit(make_node(usize::MAX, start.polygon, NodeEntrance::Start, start.position.x, start.position.y, start.position.z, 0.0, mesh.get_area_of(start.polygon)));
	let mut best = 0;
	let mut best_remaining = f64::MAX;
	let mut finished = None;
	while let Some(current) = pool.pop() {
		let node = pool.node_list[current];
		if node.reference == end.polygon {
			finished = Some(current);
			break;
		}
		let remaining = compute_length(goal.x - node.x, goal.y - node.y, goal.z - node.z);
		if remaining < best_remaining {
			best = current;
			best_remaining = remaining;
		}
		if filter.maximum_node_count > 0 && pool.node_list.len() >= filter.maximum_node_count {
			break;
		}
		let tile = mesh.get_tile_of_polygon(node.reference);
		let polygon = (node.reference % POLYGON_RANGE) as usize;
		let area_cost = filter.get_area_cost(tile.data.polygon_areas[polygon]);
		let parent_reference = if node.parent == usize::MAX { 0 } else { pool.node_list[node.parent].reference };
		let mut link_index = tile.link_first[polygon];
		while link_index >= 0 {
			let index = link_index as usize;
			let link = tile.link_list[index];
			link_index = link.next;
			if link.target == parent_reference {
				continue;
			}
			let target_area = mesh.get_area_of(link.target);
			if filter.is_area_blocked(target_area) {
				continue;
			}
			let portal = tile.get_portal(polygon, &link);
			let amount = choose_portal_amount(node.x, node.z, &portal, goal.x, goal.z);
			let x = portal[0] + (portal[3] - portal[0]) * amount;
			let y = portal[1] + (portal[4] - portal[1]) * amount;
			let z = portal[2] + (portal[5] - portal[2]) * amount;
			let cost = node.cost + compute_length(x - node.x, y - node.y, z - node.z) * area_cost;
			pool.visit(make_node(current, link.target, NodeEntrance::Edge(index), x, y, z, cost, target_area));
		}
		for &code in mesh.get_polygon_links(node.reference) {
			let entry = &mesh.link_list[code >> 1];
			let (Some(entrance), Some(exit)) = entry.get_ends((code & 1) != 0) else {
				continue;
			};
			let exit_area = mesh.get_area_of(exit.polygon);
			if !entry.is_enabled || filter.is_area_blocked(entry.area) || filter.is_area_blocked(exit_area) {
				continue;
			}
			let approach = compute_length(entrance.position.x - node.x, entrance.position.y - node.y, entrance.position.z - node.z) * area_cost;
			let crossing = if entry.cost >= 0.0 { entry.cost } else { exit.position.distance(entrance.position) * filter.get_area_cost(entry.area) };
			pool.visit(make_node(current, exit.polygon, NodeEntrance::Link(code), exit.position.x, exit.position.y, exit.position.z, node.cost + approach + crossing, exit_area));
		}
	}
	let last = finished.unwrap_or(best);
	let mut corridor = NavigationCorridor3D {
		is_complete: finished.is_some(),
		cost: pool.node_list[last].cost,
		..Default::default()
	};
	let mut node_list = Vec::new();
	let mut index = last;
	while index != usize::MAX {
		node_list.push(index);
		index = pool.node_list[index].parent;
	}
	node_list.reverse();
	for (order, &index) in node_list.iter().enumerate() {
		let node = &pool.node_list[index];
		corridor.polygon_list.push(node.reference);
		match node.entrance {
			NodeEntrance::Start => {}
			NodeEntrance::Edge(link) => {
				let previous = pool.node_list[node_list[order - 1]].reference;
				let tile = mesh.get_tile_of_polygon(previous);
				corridor.portal_list.push(tile.get_portal((previous % POLYGON_RANGE) as usize, &tile.link_list[link]));
				corridor.link_list.push(0);
			}
			NodeEntrance::Link(code) => {
				let entry = &mesh.link_list[code >> 1];
				if let (Some(entrance), Some(exit)) = entry.get_ends((code & 1) != 0) {
					corridor.portal_list.push([entrance.position.x, entrance.position.y, entrance.position.z, exit.position.x, exit.position.y, exit.position.z]);
					corridor.link_list.push(entry.id);
				}
			}
		}
	}
	corridor
}

//==============================================================================
/// 위에서 보아 세 점이 도는 쪽. (양수면 반시계)
//==============================================================================
fn turn(origin: [f64; 3], first: [f64; 3], second: [f64; 3]) -> f64 {
	(first[0] - origin[0]) * (second[2] - origin[2]) - (first[2] - origin[2]) * (second[0] - origin[0])
}

//==============================================================================
/// 반듯하게 펴진 깔때기인지. (꼭지가 문의 선 위라 두 쪽이 서로 반대편이고, 옮긴 쪽도 그 선 위인지)
//==============================================================================
fn is_straight_funnel(apex: [f64; 3], side: [f64; 3], new_side: [f64; 3], other: [f64; 3]) -> bool {
	let (side_x, side_z) = (side[0] - apex[0], side[2] - apex[2]);
	let (new_x, new_z) = (new_side[0] - apex[0], new_side[2] - apex[2]);
	let (other_x, other_z) = (other[0] - apex[0], other[2] - apex[2]);
	let away = new_x * other_x + new_z * other_z;
	let cross = new_x * other_z - new_z * other_x;
	away < 0.0 && new_x * side_x + new_z * side_z > 0.0 && cross.abs() <= STRAIGHT_FUNNEL_SINE * -away
}

//==============================================================================
/// 다각형들의 길 안에서 끈을 당겨 꺾이는 점 뽑기. (깔때기, 시작점은 넣지 않는다)
//==============================================================================
pub(crate) fn pull_string(corridor: &NavigationCorridor3D, start: Vector3, end: Vector3) -> Vec<NavigationPathPoint3D> {
	let mut point_list: Vec<NavigationPathPoint3D> = Vec::new();
	let transition_count = corridor.link_list.len();
	let mut apex = [start.x, start.y, start.z];
	let mut first = 0;

	//==============================================================================
	/// 점 더하기. (앞 점과 같은 자리면 이음의 들어가는 점만 앞 점에 적는다)
	//==============================================================================
	fn add_point(corridor: &NavigationCorridor3D, point_list: &mut Vec<NavigationPathPoint3D>, place: [f64; 3], polygon_index: usize, link_id: u32) {
		let polygon = corridor.polygon_list[polygon_index];
		if let Some(last) = point_list.last_mut() {
			if last.link_id == 0 && last.position.x == place[0] && last.position.y == place[1] && last.position.z == place[2] {
				last.polygon = polygon;
				last.link_id = link_id;
				return;
			}
		}
		point_list.push(NavigationPathPoint3D {
			position: Vector3::create(place[0], place[1], place[2]),
			polygon,
			link_id,
		});
	}

	loop {
		// 다음 이음(또는 끝)까지의 토막.
		let mut last = first;
		while last < transition_count && corridor.link_list[last] == 0 {
			last += 1;
		}
		let is_goal = last == transition_count;
		let goal = if is_goal {
			[end.x, end.y, end.z]
		}
		else {
			[corridor.portal_list[last][0], corridor.portal_list[last][1], corridor.portal_list[last][2]]
		};
		let mut left = apex;
		let mut right = apex;
		let mut left_index = 0;
		let mut right_index = 0;
		let mut index = first;
		while index <= last {
			let (new_right, new_left) = if index == last {
				(goal, goal)
			}
			else {
				let portal = &corridor.portal_list[index];
				([portal[0], portal[1], portal[2]], [portal[3], portal[4], portal[5]])
			};
			let mut corner = None;
			if turn(apex, right, new_right) >= 0.0 {
				if (apex[0] == right[0] && apex[2] == right[2]) || turn(apex, left, new_right) < 0.0 || is_straight_funnel(apex, right, new_right, left) {
					right = new_right;
					right_index = index;
				}
				else {
					corner = Some((left, left_index));
				}
			}
			if corner.is_none() && turn(apex, left, new_left) <= 0.0 {
				if (apex[0] == left[0] && apex[2] == left[2]) || turn(apex, right, new_left) > 0.0 || is_straight_funnel(apex, left, new_left, right) {
					left = new_left;
					left_index = index;
				}
				else {
					corner = Some((right, right_index));
				}
			}
			let Some((place, corner_index)) = corner else {
				index += 1;
				continue;
			};
			// 한쪽이 다른 쪽을 넘었으니 그 모서리에서 꺾고 깔때기를 다시 편다.
			apex = place;
			if corner_index >= last {
				break;
			}
			add_point(corridor, &mut point_list, apex, corner_index + 1, 0);
			left = apex;
			right = apex;
			left_index = corner_index;
			right_index = corner_index;
			index = corner_index + 1;
		}
		add_point(corridor, &mut point_list, goal, last, if is_goal { 0 } else { corridor.link_list[last] });
		if is_goal {
			return point_list;
		}
		apex = [corridor.portal_list[last][3], corridor.portal_list[last][4], corridor.portal_list[last][5]];
		first = last + 1;
		point_list.push(NavigationPathPoint3D {
			position: Vector3::create(apex[0], apex[1], apex[2]),
			polygon: corridor.polygon_list[first],
			link_id: 0,
		});
	}
}

//==============================================================================
/// 면 위를 곧게 걷기의 결과.
//==============================================================================
#[derive(Clone, Debug)]
pub(crate) struct NavigationWalkResult3D {
	pub(crate) is_hit: bool,
	pub(crate) fraction: f64,
	pub(crate) normal_x: f64,
	pub(crate) normal_z: f64,
	pub(crate) polygon: u64,
	pub(crate) polygon_list: Vec<u64>,
}

//==============================================================================
/// 변의 한 자리에서 건너갈 수 있는 다각형 모으기. (이미 지난 것과 막힌 구역은 뺀다)
//==============================================================================
#[allow(clippy::too_many_arguments)]
fn collect_crossings(mesh: &NavigationMesh3D, tile: &NavigationTile3D, polygon: usize, edge: usize, x: f64, z: f64, tolerance: f64, filter: &NavigationQueryFilter3D, visited_list: &[u64], target_list: &mut Vec<u64>) {
	let (from, to) = tile.get_edge_points(polygon, edge);
	let edge_x = to[0] - from[0];
	let edge_z = to[2] - from[2];
	let length_squared = edge_x * edge_x + edge_z * edge_z;
	let along = ((x - from[0]) * edge_x + (z - from[2]) * edge_z) / length_squared;
	let along_tolerance = tolerance / length_squared.sqrt();
	for link in tile.get_links(polygon) {
		if link.edge != edge || along < link.low - along_tolerance || along > link.high + along_tolerance {
			continue;
		}
		if !filter.is_area_blocked(mesh.get_area_of(link.target)) && !visited_list.contains(&link.target) {
			target_list.push(link.target);
		}
	}
}

//==============================================================================
/// 면 위로 광선 쏘기. (위에서 보아 곧게, 이음은 건너지 않는다)
//==============================================================================
pub(crate) fn cast_ray(mesh: &NavigationMesh3D, start: &NavigationPoint3D, end_x: f64, end_z: f64, filter: &NavigationQueryFilter3D) -> NavigationWalkResult3D {
	let tolerance = mesh.settings.cell_size * 0.00001;
	let start_x = start.position.x;
	let start_z = start.position.z;
	let mut result = NavigationWalkResult3D {
		is_hit: false,
		fraction: 1.0,
		normal_x: 0.0,
		normal_z: 0.0,
		polygon: 0,
		polygon_list: Vec::new(),
	};
	let travel = ((end_x - start_x) * (end_x - start_x) + (end_z - start_z) * (end_z - start_z)).sqrt();
	let amount_tolerance = if travel > 0.0 { tolerance / travel } else { 0.0 };
	// 꼭짓점에서 갈라진 다른 다각형.
	let mut branch_list: Vec<u64> = Vec::new();
	let mut branch_fraction = 0.0;
	// 막힌 꼭짓점의 둘레를 돌아 찾은 다각형.
	let mut around_list: Vec<u64> = Vec::new();
	// 막힌 자리의 다각형과 법선. (둘레를 돌아도 길이 없으면 이것이 답)
	let mut blocked: Option<(u64, f64, f64)> = None;
	let mut reference = start.polygon;
	let mut fraction = 0.0;
	loop {
		result.polygon = reference;
		result.polygon_list.push(reference);
		let tile = mesh.get_tile_of_polygon(reference);
		let polygon = (reference % POLYGON_RANGE) as usize;

		// 나가는 변. (끝점이 바깥쪽인 변 가운데 먼저 만나는 것, 꼭짓점을 지나면 여럿)
		let mut edge_list: Vec<(usize, f64)> = Vec::new();
		let mut exit_amount = f64::MAX;
		for edge in tile.get_edges(polygon) {
			let (from, to) = tile.get_edge_points(polygon, edge);
			let edge_x = to[0] - from[0];
			let edge_z = to[2] - from[2];
			let edge_length = (edge_x * edge_x + edge_z * edge_z).sqrt();
			let start_side = edge_x * (start_z - from[2]) - edge_z * (start_x - from[0]);
			let end_side = edge_x * (end_z - from[2]) - edge_z * (end_x - from[0]);
			if end_side >= -tolerance * edge_length {
				continue;
			}
			let amount = if start_side <= 0.0 { 0.0 } else { start_side / (start_side - end_side) };
			edge_list.push((edge, amount));
			exit_amount = js_min(exit_amount, amount);
		}
		if edge_list.is_empty() {
			return result;
		}
		fraction = js_max(fraction, exit_amount);
		if fraction > branch_fraction + amount_tolerance {
			branch_list.clear();
			blocked = None;
			branch_fraction = fraction;
		}
		let point_x = start_x + (end_x - start_x) * fraction;
		let point_z = start_z + (end_z - start_z) * fraction;
		let is_around = blocked.is_some() && around_list.contains(&reference);
		let mut blocked_edge = None;
		for &(edge, amount) in &edge_list {
			if is_around || amount > exit_amount + amount_tolerance {
				continue;
			}
			if blocked_edge.is_none() {
				blocked_edge = Some(edge);
			}
			collect_crossings(mesh, tile, polygon, edge, point_x, point_z, tolerance, filter, &result.polygon_list, &mut branch_list);
		}
		if branch_list.is_empty() && !is_around {
			// 변을 따라가다 이쪽 다각형이 끝났으면 변 건너편으로 넘어간다.
			for edge in tile.get_edges(polygon) {
				let (from, to) = tile.get_edge_points(polygon, edge);
				let edge_x = to[0] - from[0];
				let edge_z = to[2] - from[2];
				let limit = tolerance * (edge_x * edge_x + edge_z * edge_z).sqrt();
				let start_side = edge_x * (start_z - from[2]) - edge_z * (start_x - from[0]);
				let end_side = edge_x * (end_z - from[2]) - edge_z * (end_x - from[0]);
				if start_side.abs() <= limit && end_side.abs() <= limit {
					collect_crossings(mesh, tile, polygon, edge, point_x, point_z, tolerance, filter, &result.polygon_list, &mut branch_list);
				}
			}
		}
		if branch_list.is_empty() && blocked.is_none() {
			let (from, to) = tile.get_edge_points(polygon, blocked_edge.unwrap_or(edge_list[0].0));
			let edge_x = to[0] - from[0];
			let edge_z = to[2] - from[2];
			let edge_length = (edge_x * edge_x + edge_z * edge_z).sqrt();
			blocked = Some((reference, -edge_z / edge_length, edge_x / edge_length));
		}
		if blocked.is_some() {
			// 벽의 꼭짓점에 선 광선은 그 꼭짓점을 둘러싼 다각형을 차례로 돌아 나갈 쪽을 찾는다.
			for edge in tile.get_edges(polygon) {
				let (from, to) = tile.get_edge_points(polygon, edge);
				let edge_x = to[0] - from[0];
				let edge_z = to[2] - from[2];
				let side = edge_x * (point_z - from[2]) - edge_z * (point_x - from[0]);
				if side.abs() <= tolerance * (edge_x * edge_x + edge_z * edge_z).sqrt() {
					let count = branch_list.len();
					collect_crossings(mesh, tile, polygon, edge, point_x, point_z, tolerance, filter, &result.polygon_list, &mut branch_list);
					around_list.extend_from_slice(&branch_list[count..]);
				}
			}
		}
		let mut next = 0;
		while let Some(target) = branch_list.pop() {
			// 꼭짓점을 지날 때는 갈래가 여럿이다. 한쪽이 막히면 남은 갈래로 간다.
			if !result.polygon_list.contains(&target) {
				next = target;
				break;
			}
		}
		if next == 0 {
			result.is_hit = true;
			result.fraction = fraction;
			if let Some((blocked_polygon, normal_x, normal_z)) = blocked {
				result.polygon = blocked_polygon;
				result.normal_x = normal_x;
				result.normal_z = normal_z;
			}
			return result;
		}
		reference = next;
	}
}

//==============================================================================
/// 면 위를 미끄러지며 옮기기의 결과.
//==============================================================================
#[derive(Clone, Debug)]
pub(crate) struct NavigationMoveResult3D {
	pub(crate) x: f64,
	pub(crate) y: f64,
	pub(crate) z: f64,
	pub(crate) polygon: u64,
	/// 지난 다각형. (처음부터 끝까지)
	pub(crate) polygon_list: Vec<u64>,
}

//==============================================================================
/// 면 위를 미끄러지며 옮기기. (둘레의 이어진 다각형에서 목표와 가장 가까운 자리)
//==============================================================================
pub(crate) fn move_along_surface(mesh: &NavigationMesh3D, start: &NavigationPoint3D, target_x: f64, target_z: f64, filter: &NavigationQueryFilter3D) -> NavigationMoveResult3D {
	let settings = &mesh.settings;
	let tolerance = settings.cell_size * 0.00001;
	let middle_x = (start.position.x + target_x) * 0.5;
	let middle_z = (start.position.z + target_z) * 0.5;
	let travel_x = target_x - start.position.x;
	let travel_z = target_z - start.position.z;
	let search_radius = (travel_x * travel_x + travel_z * travel_z).sqrt() * 0.5 + settings.cell_size * 0.01;
	let mut reference_list = vec![start.polygon];
	let mut parent_list = vec![usize::MAX];
	let mut best = 0;
	let mut best_distance = f64::MAX;
	let mut place = (0.0, 0.0);
	let mut order = 0;
	while order < reference_list.len() {
		let tile = mesh.get_tile_of_polygon(reference_list[order]);
		let polygon = (reference_list[order] % POLYGON_RANGE) as usize;
		if tile.contains_point(polygon, target_x, target_z, tolerance) {
			best = order;
			place = (target_x, target_z);
			break;
		}
		let (boundary_x, boundary_z, distance) = tile.find_boundary_point(polygon, target_x, target_z);
		if distance < best_distance {
			best = order;
			best_distance = distance;
			place = (boundary_x, boundary_z);
		}
		for link in tile.get_links(polygon) {
			if reference_list.contains(&link.target) || filter.is_area_blocked(mesh.get_area_of(link.target)) {
				continue;
			}
			let portal = tile.get_portal(polygon, &link);
			let amount = compute_segment_amount(middle_x, middle_z, portal[0], portal[2], portal[3], portal[5]);
			let offset_x = portal[0] + (portal[3] - portal[0]) * amount - middle_x;
			let offset_z = portal[2] + (portal[5] - portal[2]) * amount - middle_z;
			if offset_x * offset_x + offset_z * offset_z <= search_radius * search_radius {
				reference_list.push(link.target);
				parent_list.push(order);
			}
		}
		order += 1;
	}
	let polygon = reference_list[best];
	let mut polygon_list = Vec::new();
	let mut index = best;
	while index != usize::MAX {
		polygon_list.push(reference_list[index]);
		index = parent_list[index];
	}
	polygon_list.reverse();
	NavigationMoveResult3D {
		x: place.0,
		y: mesh.get_tile_of_polygon(polygon).get_height((polygon % POLYGON_RANGE) as usize, place.0, place.1),
		z: place.1,
		polygon,
		polygon_list,
	}
}

//==============================================================================
/// 둘레의 벽 선분 모으기. (이어진 다각형을 거리 안에서만 넓혀 간다, 네 값씩: 시작 x z, 끝 x z, 왼쪽이 안)
//==============================================================================
pub(crate) fn collect_walls(mesh: &NavigationMesh3D, start_polygon: u64, x: f64, z: f64, radius: f64, filter: &NavigationQueryFilter3D) -> Vec<[f64; 4]> {
	let mut wall_list = Vec::new();
	let mut reference_list = vec![start_polygon];
	let mut order = 0;
	while order < reference_list.len() {
		let tile = mesh.get_tile_of_polygon(reference_list[order]);
		let polygon = (reference_list[order] % POLYGON_RANGE) as usize;
		order += 1;
		for edge in tile.get_edges(polygon) {
			let (from, to) = tile.get_edge_points(polygon, edge);
			// 이 변의 이음을 낮은 쪽부터 훑으며 이어지지 않은 토막을 벽으로 적는다.
			let mut covered = 0.0;
			loop {
				let mut next_low = 1.0;
				let mut next_high = 1.0;
				let mut next_link = None;
				for link in tile.get_links(polygon) {
					if link.edge != edge || filter.is_area_blocked(mesh.get_area_of(link.target)) {
						continue;
					}
					if link.high > covered && (next_link.is_none() || link.low < next_low) {
						next_low = link.low;
						next_high = link.high;
						next_link = Some(link);
					}
				}
				if next_low > covered {
					let wall_start_x = from[0] + (to[0] - from[0]) * covered;
					let wall_start_z = from[2] + (to[2] - from[2]) * covered;
					let wall_end_x = if next_low >= 1.0 { to[0] } else { from[0] + (to[0] - from[0]) * next_low };
					let wall_end_z = if next_low >= 1.0 { to[2] } else { from[2] + (to[2] - from[2]) * next_low };
					let amount = compute_segment_amount(x, z, wall_start_x, wall_start_z, wall_end_x, wall_end_z);
					let offset_x = wall_start_x + (wall_end_x - wall_start_x) * amount - x;
					let offset_z = wall_start_z + (wall_end_z - wall_start_z) * amount - z;
					if offset_x * offset_x + offset_z * offset_z <= radius * radius {
						wall_list.push([wall_start_x, wall_start_z, wall_end_x, wall_end_z]);
					}
				}
				let Some(link) = next_link else {
					break;
				};
				if !reference_list.contains(&link.target) {
					let portal = tile.get_portal(polygon, &link);
					let amount = compute_segment_amount(x, z, portal[0], portal[2], portal[3], portal[5]);
					let offset_x = portal[0] + (portal[3] - portal[0]) * amount - x;
					let offset_z = portal[2] + (portal[5] - portal[2]) * amount - z;
					if offset_x * offset_x + offset_z * offset_z <= radius * radius {
						reference_list.push(link.target);
					}
				}
				covered = next_high;
			}
		}
	}
	wall_list
}
