//==============================================================================
//! 내비게이션의 확인용 선분.
//! - 초안: 0.4.0 뒤 기능, API 가 바뀔 수 있다. 원본 src/experimental/navigation3d/navigationdebugdraw3d.js 와 같은 API, 같은 셈이다.
//! - 원본과 다른 점: 원본의 띄울 높이는 기본값(메시 0.02, 길과 무리 0.05)이 있고, 여기서는 늘 적어 넘긴다.
//==============================================================================
use super::navigationcrowd3d::NavigationCrowd3D;
use super::navigationmesh3d::NavigationMesh3D;
use super::navigationquery3d::NavigationPath3D;
use crate::base::color::Color;
use crate::base::vector3::Vector3;
use crate::experimental::jsmath::js_max;
use crate::experimental::physics2d::physicsmath2d::PhysicsMath2D;
use crate::experimental::physics3d::physicsdebugdraw3d::PhysicsDebugLine3D;
use std::f64::consts::PI;

/// 원 하나를 나누는 조각 수.
const CIRCLE_SEGMENT_COUNT: usize = 16;
/// 벽의 색.
const WALL_COLOR: Color = Color::create(1.00, 0.35, 0.25, 1.0);
/// 다각형 사이의 색.
const EDGE_COLOR: Color = Color::create(0.35, 0.60, 0.85, 1.0);
/// 타일 사이의 색.
const BORDER_COLOR: Color = Color::create(0.95, 0.85, 0.35, 1.0);
/// 높이 메시의 색.
const DETAIL_COLOR: Color = Color::create(0.45, 0.45, 0.50, 1.0);
/// 건너뛰는 이음의 색.
const LINK_COLOR: Color = Color::create(0.85, 0.45, 0.95, 1.0);
/// 길의 색.
const PATH_COLOR: Color = Color::create(1.00, 1.00, 1.00, 1.0);
/// 에이전트 둘레의 색.
const AGENT_COLOR: Color = Color::create(0.40, 0.90, 0.50, 1.0);
/// 속도의 색.
const VELOCITY_COLOR: Color = Color::create(1.00, 0.75, 0.30, 1.0);

//==============================================================================
/// 내비게이션의 확인용 선분.
/// - 선분은 물리의 확인용 선분(PhysicsDebugLine3D)과 같은 것이라 같은 그리기로 그린다. 면과 겹치지 않게 조금 띄운다.
///
/// # 예제
/// 메시와 길의 선분 뽑기
/// ```rust
/// use vanilla::{Quaternion, Vector3};
/// use vanilla::experimental::navigation3d::{NavigationArea3D, NavigationDebugDraw3D, NavigationMesh3D, NavigationMeshSettings3D, NavigationMeshSource3D, NavigationQueryFilter3D};
/// use vanilla::experimental::physics3d::Box3D;
///
/// let mut source = NavigationMeshSource3D::new();
/// source.add_shape(Box3D::make_box(5.0, 0.5, 5.0), Vector3::create(0.0, -0.5, 0.0), Quaternion::identity(), NavigationArea3D::WALKABLE);
/// let mesh = NavigationMesh3D::build(&NavigationMeshSettings3D::new(), &source);
/// let path = mesh.find_path(Vector3::create(-3.0, 0.0, 0.0), Vector3::create(3.0, 0.0, 2.0), &NavigationQueryFilter3D::new());
/// let mut lines = NavigationDebugDraw3D::get_mesh_lines(&mesh, false, 0.02);
/// lines.extend(NavigationDebugDraw3D::get_path_lines(&path, 0.05));
/// assert!(lines.len() > 4);
/// ```
//==============================================================================
pub struct NavigationDebugDraw3D;

impl NavigationDebugDraw3D {
	//==============================================================================
	/// 메시의 선분 반환. (벽은 붉게, 다각형 사이는 푸르게, 타일 사이는 노랗게, 이음은 보라로)
	///
	/// # 인자
	/// - `mesh`: 메시.
	/// - `is_detail_included`: 높이 메시의 선까지 넣을지.
	/// - `lift`: 띄울 높이.
	///
	/// # 돌려줌
	/// 선분들.
	//==============================================================================
	pub fn get_mesh_lines(mesh: &NavigationMesh3D, is_detail_included: bool, lift: f64) -> Vec<PhysicsDebugLine3D> {
		let mut line_list = Vec::new();
		let raise = |point: [f64; 3]| Vector3::create(point[0], point[1] + lift, point[2]);
		for tile in mesh.get_sorted_tiles() {
			let data = &tile.data;
			for polygon in 0..data.polygon_count {
				for edge in tile.get_edges(polygon) {
					let neighbor = data.polygon_neighbors[edge];
					if neighbor > polygon as i32 {
						continue;
					}
					let (from, to) = tile.get_edge_points(polygon, edge);
					let color = match neighbor {
						-1 => WALL_COLOR,
						..=-2 => BORDER_COLOR,
						_ => EDGE_COLOR,
					};
					line_list.push(PhysicsDebugLine3D {
						start: raise(from),
						end: raise(to),
						color,
					});
				}
				if !is_detail_included {
					continue;
				}
				for index in data.detail_triangle_starts[polygon] * 3..data.detail_triangle_starts[polygon + 1] * 3 {
					let from = data.detail_triangles[index] as usize;
					let to = data.detail_triangles[index - index % 3 + (index + 1) % 3] as usize;
					line_list.push(PhysicsDebugLine3D {
						start: raise(tile.get_detail_point(polygon, from)),
						end: raise(tile.get_detail_point(polygon, to)),
						color: DETAIL_COLOR,
					});
				}
			}
		}
		for entry in &mesh.link_list {
			let (Some(start_point), Some(end_point), true) = (entry.start_point, entry.end_point, entry.is_enabled) else {
				continue;
			};
			let start = start_point.position;
			let end = end_point.position;
			let top = js_max(start.y, end.y) + start.distance(end) * 0.25;
			let middle = Vector3::create((start.x + end.x) * 0.5, top, (start.z + end.z) * 0.5);
			for (start, end) in [(start, middle), (middle, end)] {
				line_list.push(PhysicsDebugLine3D {
					start,
					end,
					color: LINK_COLOR,
				});
			}
		}
		line_list
	}

	//==============================================================================
	/// 길의 선분 반환.
	///
	/// # 인자
	/// - `path`: 길.
	/// - `lift`: 띄울 높이.
	///
	/// # 돌려줌
	/// 선분들.
	//==============================================================================
	pub fn get_path_lines(path: &NavigationPath3D, lift: f64) -> Vec<PhysicsDebugLine3D> {
		path.points
			.windows(2)
			.map(|pair| {
				let start = pair[0].position;
				let end = pair[1].position;
				PhysicsDebugLine3D {
					start: Vector3::create(start.x, start.y + lift, start.z),
					end: Vector3::create(end.x, end.y + lift, end.z),
					color: if pair[0].link_id != 0 { LINK_COLOR } else { PATH_COLOR },
				}
			})
			.collect()
	}

	//==============================================================================
	/// 무리의 선분 반환. (에이전트마다 둘레 원과 속도와 남은 길)
	///
	/// # 인자
	/// - `crowd`: 무리.
	/// - `lift`: 띄울 높이.
	///
	/// # 돌려줌
	/// 선분들.
	//==============================================================================
	pub fn get_crowd_lines(crowd: &NavigationCrowd3D, lift: f64) -> Vec<PhysicsDebugLine3D> {
		let mut line_list = Vec::new();
		for agent in crowd.get_agent_ids().iter().filter_map(|&agent_id| crowd.get_agent(agent_id)) {
			let position = agent.get_position();
			let radius = agent.get_radius();
			let mut previous = Vector3::create(position.x + radius, position.y + lift, position.z);
			for segment in 1..=CIRCLE_SEGMENT_COUNT {
				let rotation = PhysicsMath2D::compute_rotation(2.0 * PI * segment as f64 / CIRCLE_SEGMENT_COUNT as f64);
				let next = Vector3::create(position.x + radius * rotation.cosine, position.y + lift, position.z + radius * rotation.sine);
				line_list.push(PhysicsDebugLine3D {
					start: previous,
					end: next,
					color: AGENT_COLOR,
				});
				previous = next;
			}
			let start = Vector3::create(position.x, position.y + lift, position.z);
			line_list.push(PhysicsDebugLine3D {
				start,
				end: start.add(agent.get_velocity()),
				color: VELOCITY_COLOR,
			});
			let mut corner = start;
			for point in agent.get_corners() {
				let next = Vector3::create(point.position.x, point.position.y + lift, point.position.z);
				line_list.push(PhysicsDebugLine3D {
					start: corner,
					end: next,
					color: if point.link_id != 0 { LINK_COLOR } else { PATH_COLOR },
				});
				corner = next;
			}
		}
		line_list
	}
}
