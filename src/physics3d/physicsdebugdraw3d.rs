//==============================================================================
//! 3D 물리 그리기 도구. (확인용 선분과 접점을 뽑는다, 그리기는 쓰는 쪽이 한다)
//! - 원본 src/physics3d/physicsdebugdraw3d.js 와 같은 API, 같은 셈이다.
//! - 공은 세 방향의 원, 캡슐은 두 고리와 옆선과 반구의 호, 상자와 다면체는 모서리, 메시와 높이판은 삼각형의 변이다.
//!   이음매는 첫 몸의 중심에서 두 닻을 지나 둘째 몸의 중심까지 잇는다.
//!   색은 정적 초록, 운동학 파랑, 동적 주황, 잠든 몸 회색, 센서 하늘색, 이음매 밝은 회색이다. (2D 물리 그리기 도구와 같다)
//==============================================================================
use super::body3d::BodyType3D;
use super::geometry3d::{ShapeType3D, TRIANGLE_EDGE_BOUNDARY};
use super::joint3d::JointType3D;
use super::narrowphase3d::WorldShape3D;
use super::physicsworld3d::PhysicsWorld3D;
use super::shape3d::{load_shape_triangle, Shape3D};
use super::trianglecollision3d::TriangleWork3D;
use crate::base::color::Color;
use crate::base::vector3::Vector3;
use crate::base::physicsmath2d::PhysicsMath2D;
use std::f64::consts::PI;

/// 원 하나를 나누는 조각 수. (4 의 배수)
const CIRCLE_SEGMENT_COUNT: usize = 24;
/// 정적 몸 색.
const STATIC_COLOR: Color = Color::create(0.50, 0.75, 0.50, 1.0);
/// 운동학 몸 색.
const KINEMATIC_COLOR: Color = Color::create(0.50, 0.62, 0.90, 1.0);
/// 깨어 있는 동적 몸 색.
const DYNAMIC_COLOR: Color = Color::create(0.90, 0.70, 0.30, 1.0);
/// 잠든 동적 몸 색.
const SLEEPING_COLOR: Color = Color::create(0.55, 0.55, 0.60, 1.0);
/// 센서 색.
const SENSOR_COLOR: Color = Color::create(0.30, 0.80, 0.90, 1.0);
/// 이음매 색.
const JOINT_COLOR: Color = Color::create(0.85, 0.85, 0.85, 1.0);

//==============================================================================
/// 확인용 선분 하나.
///
/// # 예제
/// 선분의 두 끝 읽기
/// ```rust
/// use vanilla::{Color, Vector3};
/// use vanilla::physics3d::PhysicsDebugLine3D;
///
/// let line = PhysicsDebugLine3D {
/// 	start: Vector3::zero(),
/// 	end: Vector3::create(0.0, 1.0, 0.0),
/// 	color: Color::create(1.0, 1.0, 1.0, 1.0),
/// };
/// assert_eq!(line.end.y, 1.0);
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct PhysicsDebugLine3D {
	/// 한쪽 끝. (월드)
	pub start: Vector3,
	/// 다른 쪽 끝. (월드)
	pub end: Vector3,
	/// 몸 상태 색.
	pub color: Color,
}

//==============================================================================
/// 확인용 접점 하나.
///
/// # 예제
/// 접점 만들기
/// ```rust
/// use vanilla::Vector3;
/// use vanilla::physics3d::PhysicsDebugContact3D;
///
/// let contact = PhysicsDebugContact3D {
/// 	point: Vector3::zero(),
/// 	normal: Vector3::create(0.0, 1.0, 0.0),
/// 	separation: -0.001,
/// 	impulse: 2.5,
/// };
/// assert_eq!(contact.impulse, 2.5);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhysicsDebugContact3D {
	/// 접점. (월드)
	pub point: Vector3,
	/// 법선. (첫 모양에서 둘째 모양으로)
	pub normal: Vector3,
	/// 떨어진 거리. (음수면 겹친 깊이)
	pub separation: f64,
	/// 지난 하위 걸음의 법선 충격.
	pub impulse: f64,
}

//==============================================================================
/// 3D 물리 그리기 도구.
///
/// # 예제
/// 월드의 선분과 접점 뽑기
/// ```rust
/// use vanilla::Vector3;
/// use vanilla::physics3d::{BodyDefinition3D, BodyType3D, Box3D, PhysicsDebugDraw3D, PhysicsWorld3D, ShapeDefinition3D, WorldDefinition3D};
///
/// let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
/// let ground_id = world.create_body(&BodyDefinition3D::new());
/// world.create_shape(ground_id, &ShapeDefinition3D::new(), Box3D::make_box(5.0, 0.5, 5.0));
/// let mut body_definition = BodyDefinition3D::new();
/// body_definition.body_type = BodyType3D::Dynamic;
/// body_definition.position = Vector3::create(0.0, 1.0, 0.0);
/// let box_id = world.create_body(&body_definition);
/// world.create_shape(box_id, &ShapeDefinition3D::new(), Box3D::make_box(0.5, 0.5, 0.5));
/// world.step(1.0 / 60.0, 4);
/// assert_eq!(PhysicsDebugDraw3D::build_lines(&world).len(), 24);
/// assert_eq!(PhysicsDebugDraw3D::build_contacts(&world).len(), 4);
/// ```
//==============================================================================
pub struct PhysicsDebugDraw3D;

impl PhysicsDebugDraw3D {
	//==============================================================================
	/// 월드의 모든 모양과 이음매를 선분으로. (몸 칸 차례, 이음매 칸 차례)
	///
	/// # 인자
	/// - `world`: 볼 월드.
	///
	/// # 돌려줌
	/// 선분 목록.
	//==============================================================================
	pub fn build_lines(world: &PhysicsWorld3D) -> Vec<PhysicsDebugLine3D> {
		let mut triangle = TriangleWork3D::new();
		let mut line_list = Vec::new();
		for body_data in world.body_list.iter().flatten() {
			let body_color = match body_data.body_type {
				BodyType3D::Static => STATIC_COLOR,
				BodyType3D::Kinematic => KINEMATIC_COLOR,
				BodyType3D::Dynamic if !body_data.is_awake => SLEEPING_COLOR,
				BodyType3D::Dynamic => DYNAMIC_COLOR,
			};
			for shape_id in &body_data.shape_id_list {
				let shape_data = world.shape_list[shape_id.get_index()].as_ref().expect("모양");
				let color = if shape_data.is_sensor {
					SENSOR_COLOR
				}
				else {
					body_color
				};
				append_shape_lines(shape_data, &body_data.matrix, color, &mut triangle, &mut line_list);
			}
		}
		for joint_data in world.joint_list.iter().flatten() {
			let body_a = world.body_list[joint_data.body_index_a].as_ref().expect("몸");
			let body_b = world.body_list[joint_data.body_index_b].as_ref().expect("몸");
			let anchor_a = if joint_data.get_type() == JointType3D::Mouse {
				joint_data.get_target()
			}
			else {
				body_a.get_world_point(joint_data.get_local_anchor_a())
			};
			let anchor_b = body_b.get_world_point(joint_data.get_local_anchor_b());
			if body_a.body_type != BodyType3D::Static {
				line_list.push(PhysicsDebugLine3D {
					start: body_a.get_world_center_of_mass(),
					end: anchor_a,
					color: JOINT_COLOR,
				});
			}
			line_list.push(PhysicsDebugLine3D {
				start: anchor_a,
				end: anchor_b,
				color: JOINT_COLOR,
			});
			if body_b.body_type != BodyType3D::Static {
				line_list.push(PhysicsDebugLine3D {
					start: anchor_b,
					end: body_b.get_world_center_of_mass(),
					color: JOINT_COLOR,
				});
			}
		}
		line_list
	}

	//==============================================================================
	/// 월드의 접점 모두. (센서는 뺀다)
	///
	/// # 인자
	/// - `world`: 볼 월드.
	///
	/// # 돌려줌
	/// 접점 목록.
	//==============================================================================
	pub fn build_contacts(world: &PhysicsWorld3D) -> Vec<PhysicsDebugContact3D> {
		let mut contact_list = Vec::new();
		for contact in &world.contact_list {
			if !contact.is_alive || contact.is_sensor {
				continue;
			}
			for manifold in &contact.manifolds[..contact.manifold_count] {
				for index in 0..manifold.point_count {
					contact_list.push(PhysicsDebugContact3D {
						point: Vector3::create(manifold.points[index * 3], manifold.points[index * 3 + 1], manifold.points[index * 3 + 2]),
						normal: Vector3::create(manifold.normal_x, manifold.normal_y, manifold.normal_z),
						separation: manifold.separations[index],
						impulse: manifold.normal_impulses[index],
					});
				}
			}
		}
		contact_list
	}
}

//==============================================================================
/// 모양 하나의 선분 넣기.
//==============================================================================
fn append_shape_lines(shape_data: &Shape3D, matrix: &[f64; 9], color: Color, triangle: &mut TriangleWork3D, line_list: &mut Vec<PhysicsDebugLine3D>) {
	let shape = &shape_data.world_shape;
	if shape_data.shape_type == ShapeType3D::Sphere {
		let center = Vector3::create(shape.vertices[0], shape.vertices[1], shape.vertices[2]);
		let axis_x = Vector3::create(matrix[0], matrix[3], matrix[6]);
		let axis_y = Vector3::create(matrix[1], matrix[4], matrix[7]);
		let axis_z = Vector3::create(matrix[2], matrix[5], matrix[8]);
		append_arc(center, axis_x, axis_y, shape.radius, CIRCLE_SEGMENT_COUNT, color, line_list);
		append_arc(center, axis_y, axis_z, shape.radius, CIRCLE_SEGMENT_COUNT, color, line_list);
		append_arc(center, axis_z, axis_x, shape.radius, CIRCLE_SEGMENT_COUNT, color, line_list);
		return;
	}
	if shape_data.shape_type == ShapeType3D::Capsule {
		append_capsule_lines(shape, color, line_list);
		return;
	}
	if shape_data.shape_type == ShapeType3D::Box || shape_data.shape_type == ShapeType3D::ConvexHull {
		for edge in shape.hull.edge_vertices.chunks_exact(2) {
			append_vertex_line(&shape.vertices, edge[0] * 3, edge[1] * 3, color, line_list);
		}
		return;
	}
	// 메시와 높이판. (나눠 가진 변은 한 번만)
	let triangle_count = match (&shape_data.mesh, &shape_data.height_field) {
		(Some(mesh), _) => mesh.triangle_count,
		(None, Some(height_field)) => (height_field.column_count - 1) * (height_field.row_count - 1) * 2,
		(None, None) => 0,
	};
	for index in 0..triangle_count {
		if shape_data.height_field.as_ref().is_some_and(|height_field| height_field.is_hole(index / 2)) {
			continue;
		}
		load_shape_triangle(shape_data, index, triangle);
		for side in 0..3 {
			let mut is_owner = triangle.edge_kinds[side] == TRIANGLE_EDGE_BOUNDARY;
			if let Some(mesh) = &shape_data.mesh {
				is_owner = is_owner || mesh.triangle_vertices[index * 3 + side] < mesh.triangle_vertices[index * 3 + (side + 1) % 3];
			}
			else {
				is_owner = is_owner || index % 2 == 0;
			}
			if is_owner {
				append_vertex_line(&triangle.vertices, side * 3, (side + 1) % 3 * 3, color, line_list);
			}
		}
	}
}

//==============================================================================
/// 꼭짓점 배열의 두 점을 잇는 선분 넣기.
//==============================================================================
fn append_vertex_line(vertices: &[f64], start: usize, end: usize, color: Color, line_list: &mut Vec<PhysicsDebugLine3D>) {
	line_list.push(PhysicsDebugLine3D {
		start: Vector3::create(vertices[start], vertices[start + 1], vertices[start + 2]),
		end: Vector3::create(vertices[end], vertices[end + 1], vertices[end + 2]),
		color,
	});
}

//==============================================================================
/// 두 축이 이루는 평면의 호 넣기. (첫 축에서 둘째 축 쪽으로 segment_count 조각)
//==============================================================================
fn append_arc(center: Vector3, axis1: Vector3, axis2: Vector3, radius: f64, segment_count: usize, color: Color, line_list: &mut Vec<PhysicsDebugLine3D>) {
	let mut previous = compute_arc_point(center, axis1, axis2, radius, 0);
	for segment in 1..=segment_count {
		let next = compute_arc_point(center, axis1, axis2, radius, segment);
		line_list.push(PhysicsDebugLine3D {
			start: previous,
			end: next,
			color,
		});
		previous = next;
	}
}

//==============================================================================
/// 원 위의 한 점.
//==============================================================================
fn compute_arc_point(center: Vector3, axis1: Vector3, axis2: Vector3, radius: f64, segment: usize) -> Vector3 {
	let rotation = PhysicsMath2D::compute_rotation(2.0 * PI * segment as f64 / CIRCLE_SEGMENT_COUNT as f64);
	let along1 = radius * rotation.cosine;
	let along2 = radius * rotation.sine;
	Vector3::create(center.x + along1 * axis1.x + along2 * axis2.x, center.y + along1 * axis1.y + along2 * axis2.y, center.z + along1 * axis1.z + along2 * axis2.z)
}

//==============================================================================
/// 캡슐의 선분 넣기.
//==============================================================================
fn append_capsule_lines(shape: &WorldShape3D, color: Color, line_list: &mut Vec<PhysicsDebugLine3D>) {
	let center1 = Vector3::create(shape.vertices[0], shape.vertices[1], shape.vertices[2]);
	let center2 = Vector3::create(shape.vertices[3], shape.vertices[4], shape.vertices[5]);
	let axis_x = center2.x - center1.x;
	let axis_y = center2.y - center1.y;
	let axis_z = center2.z - center1.z;
	let length = (axis_x * axis_x + axis_y * axis_y + axis_z * axis_z).sqrt();
	let axis = Vector3::create(axis_x / length, axis_y / length, axis_z / length);
	let backward = Vector3::create(-axis.x, -axis.y, -axis.z);
	// 축에 수직인 두 방향.
	let raw = if axis.y.abs() > 0.7 {
		Vector3::create(0.0, -axis.z, axis.y)
	}
	else {
		Vector3::create(axis.z, 0.0, -axis.x)
	};
	let raw_length = (raw.x * raw.x + raw.y * raw.y + raw.z * raw.z).sqrt();
	let side1 = Vector3::create(raw.x / raw_length, raw.y / raw_length, raw.z / raw_length);
	let side2 = Vector3::create(axis.y * side1.z - axis.z * side1.y, axis.z * side1.x - axis.x * side1.z, axis.x * side1.y - axis.y * side1.x);
	let radius = shape.radius;
	let half_count = CIRCLE_SEGMENT_COUNT / 2;
	append_arc(center1, side1, side2, radius, CIRCLE_SEGMENT_COUNT, color, line_list);
	append_arc(center2, side1, side2, radius, CIRCLE_SEGMENT_COUNT, color, line_list);
	append_arc(center1, side1, backward, radius, half_count, color, line_list);
	append_arc(center1, side2, backward, radius, half_count, color, line_list);
	append_arc(center2, side1, axis, radius, half_count, color, line_list);
	append_arc(center2, side2, axis, radius, half_count, color, line_list);
	for index in 0..4 {
		let quarter = index * CIRCLE_SEGMENT_COUNT / 4;
		line_list.push(PhysicsDebugLine3D {
			start: compute_arc_point(center1, side1, side2, radius, quarter),
			end: compute_arc_point(center2, side1, side2, radius, quarter),
			color,
		});
	}
}
