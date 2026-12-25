//==============================================================================
//! 3D 물리의 좁은 단계. (안에서 쓴다, 공개 API 아님)
//! - 초안: 0.4.0 뒤 기능, API 가 바뀔 수 있다. 원본 src/experimental/physics3d/narrowphase3d.js 와 같은 셈, 같은 차례다.
//! - 월드 자리로 옮긴 두 모양(WorldShape3D)에서 법선 하나와 접점들을 짓는다. 법선은 A 에서 B 로 간다.
//!   공과 캡슐은 거리(GJK)로, 상자와 다면체는 분리축(면 법선, 모서리 외적)으로 고른 면에 맞은편 면을 옆면으로 잘라 접점을 얻는다. (Dirk Gregorius, GDC 2013 의 공개 강연)
//! - 접점은 넷까지로 줄인다. 점마다 번호가 있어 앞 걸음의 충격을 잇는다.
//==============================================================================
use super::distance3d::{compute_distance, DistanceWork3D};
use super::geometry3d::ShapeType3D;
use super::hullbuilder3d::HullData3D;
use crate::experimental::jsmath::{js_max, js_min};
use crate::experimental::physics2d::body2d::NO_INDEX;
use std::rc::Rc;

/// 접점 하나의 칸 수. (x, y, z, 떨어진 거리, 번호)
pub(crate) const CONTACT_POINT_STRIDE: usize = 5;
/// 한 번에 모으는 접점의 한도.
pub(crate) const MAXIMUM_CLIP_POINTS: usize = 160;
/// 매니폴드 하나의 접점 한도.
pub(crate) const MAXIMUM_MANIFOLD_POINTS: usize = 4;
/// 면 법선과 같다고 보는 기울기의 코사인. (약 1.8 도)
const FACE_ALIGNMENT: f64 = 0.9995;
/// 점 번호의 갈래. (맞은편 꼭짓점 < 256 <= 옆면에 잘린 점 < 512, 기준이 B 면 512 를 더한다, 모서리끼리는 1024)
const CLIP_IDENTIFIER: usize = 256;
const FLIP_IDENTIFIER: f64 = 512.0;
const EDGE_IDENTIFIER: f64 = 1024.0;

//==============================================================================
/// 월드로 옮긴 모양 하나. (모양마다 하나씩 들고 몸이 움직이면 고친다)
//==============================================================================
#[derive(Clone, Debug)]
pub(crate) struct WorldShape3D {
	pub(crate) shape_type: ShapeType3D,
	pub(crate) radius: f64,
	/// 몸 기준 자료. (공은 꼭짓점 하나, 캡슐은 둘)
	pub(crate) hull: Rc<HullData3D>,
	pub(crate) vertex_count: usize,
	pub(crate) vertices: Vec<f64>,
	pub(crate) normals: Vec<f64>,
	pub(crate) offsets: Vec<f64>,
	pub(crate) center_x: f64,
	pub(crate) center_y: f64,
	pub(crate) center_z: f64,
	pub(crate) local_center_x: f64,
	pub(crate) local_center_y: f64,
	pub(crate) local_center_z: f64,
	/// 상자의 반 크기. (축은 면 0, 2, 4 의 법선)
	pub(crate) half_width: f64,
	pub(crate) half_height: f64,
	pub(crate) half_depth: f64,
}

impl WorldShape3D {
	//==============================================================================
	/// 생성.
	//==============================================================================
	pub(crate) fn new() -> WorldShape3D {
		WorldShape3D {
			shape_type: ShapeType3D::Sphere,
			radius: 0.0,
			hull: Rc::new(HullData3D::default()),
			vertex_count: 0,
			vertices: Vec::new(),
			normals: Vec::new(),
			offsets: Vec::new(),
			center_x: 0.0,
			center_y: 0.0,
			center_z: 0.0,
			local_center_x: 0.0,
			local_center_y: 0.0,
			local_center_z: 0.0,
			half_width: 0.0,
			half_height: 0.0,
			half_depth: 0.0,
		}
	}
}

//==============================================================================
/// 좁은 단계의 자리와 답.
//==============================================================================
#[derive(Clone, Debug)]
pub(crate) struct CollisionWork3D {
	pub(crate) distance: DistanceWork3D,
	// 답. (법선 하나와 접점들)
	pub(crate) normal_x: f64,
	pub(crate) normal_y: f64,
	pub(crate) normal_z: f64,
	pub(crate) point_count: usize,
	pub(crate) points: Vec<f64>,
	/// 다각형 자르기 자리. (점마다 x, y, z, 번호)
	pub(crate) polygon_count: usize,
	pub(crate) polygon: Vec<f64>,
	clipped: Vec<f64>,
	// 분리축 찾기의 답.
	face_index: usize,
	edge_index_a: usize,
	edge_index_b: usize,
	axis_x: f64,
	axis_y: f64,
	axis_z: f64,
	/// 지난번에 두 다면체를 갈라 놓은 축. (A 에서 B 로, 닿음이 걸음 사이에 들고 있다가 넣어 준다)
	pub(crate) has_separating_axis: bool,
	pub(crate) separating_x: f64,
	pub(crate) separating_y: f64,
	pub(crate) separating_z: f64,
	/// 지난번에 고른 기준 면. (0 없음, 1 A 의 면, 2 B 의 면, 두 몸이 거의 움직이지 않았을 때만 넣어 준다)
	pub(crate) cached_feature: u8,
	pub(crate) cached_face: usize,
	/// 이번에 분리축을 모두 다시 보았는지.
	pub(crate) is_feature_fresh: bool,
	/// 면마다 법선과 모서리 방향의 내적.
	face_sides: Vec<f64>,
	/// 상자 모서리 짝의 가운데 점과 방향. (A 여섯 값, B 여섯 값)
	pub(crate) edge_lines: [f64; 12],
	/// 줄이기에서 고른 점 번호.
	pub(crate) selected: [usize; MAXIMUM_MANIFOLD_POINTS],
}

impl CollisionWork3D {
	//==============================================================================
	/// 생성.
	//==============================================================================
	pub(crate) fn new() -> CollisionWork3D {
		CollisionWork3D {
			distance: DistanceWork3D::default(),
			normal_x: 0.0,
			normal_y: 0.0,
			normal_z: 0.0,
			point_count: 0,
			points: vec![0.0; MAXIMUM_CLIP_POINTS * CONTACT_POINT_STRIDE],
			polygon_count: 0,
			polygon: vec![0.0; MAXIMUM_CLIP_POINTS * 4],
			clipped: vec![0.0; MAXIMUM_CLIP_POINTS * 4],
			face_index: 0,
			edge_index_a: NO_INDEX,
			edge_index_b: NO_INDEX,
			axis_x: 0.0,
			axis_y: 0.0,
			axis_z: 0.0,
			has_separating_axis: false,
			separating_x: 0.0,
			separating_y: 0.0,
			separating_z: 0.0,
			cached_feature: 0,
			cached_face: 0,
			is_feature_fresh: false,
			face_sides: vec![0.0; MAXIMUM_CLIP_POINTS],
			edge_lines: [0.0; 12],
			selected: [0; MAXIMUM_MANIFOLD_POINTS],
		}
	}
}

//==============================================================================
/// 다면체 자료로 월드 모양 준비하기. (자리는 아직 옮기지 않는다)
//==============================================================================
pub(crate) fn set_world_shape_hull(shape: &mut WorldShape3D, shape_type: ShapeType3D, hull: Rc<HullData3D>, radius: f64) {
	shape.shape_type = shape_type;
	shape.radius = radius;
	shape.hull = hull.clone();
	shape.vertex_count = hull.vertex_count;
	shape.vertices = vec![0.0; hull.vertex_count * 3];
	shape.normals = vec![0.0; hull.face_count * 3];
	shape.offsets = vec![0.0; hull.face_count];
	let mut center_x = 0.0;
	let mut center_y = 0.0;
	let mut center_z = 0.0;
	for index in 0..hull.vertex_count {
		center_x += hull.vertices[index * 3];
		center_y += hull.vertices[index * 3 + 1];
		center_z += hull.vertices[index * 3 + 2];
	}
	let scale = 1.0 / js_max(1.0, hull.vertex_count as f64);
	shape.local_center_x = center_x * scale;
	shape.local_center_y = center_y * scale;
	shape.local_center_z = center_z * scale;
}

//==============================================================================
/// 월드 모양을 자리와 회전 행렬로 옮기기.
//==============================================================================
pub(crate) fn move_world_shape(shape: &mut WorldShape3D, position_x: f64, position_y: f64, position_z: f64, matrix: &[f64]) {
	let m00 = matrix[0];
	let m01 = matrix[1];
	let m02 = matrix[2];
	let m10 = matrix[3];
	let m11 = matrix[4];
	let m12 = matrix[5];
	let m20 = matrix[6];
	let m21 = matrix[7];
	let m22 = matrix[8];
	let hull = &shape.hull;
	let local_vertices = &hull.vertices;
	let vertices = &mut shape.vertices;
	for index in 0..hull.vertex_count {
		let x = local_vertices[index * 3];
		let y = local_vertices[index * 3 + 1];
		let z = local_vertices[index * 3 + 2];
		vertices[index * 3] = m00 * x + m01 * y + m02 * z + position_x;
		vertices[index * 3 + 1] = m10 * x + m11 * y + m12 * z + position_y;
		vertices[index * 3 + 2] = m20 * x + m21 * y + m22 * z + position_z;
	}
	let local_normals = &hull.face_normals;
	let normals = &mut shape.normals;
	for index in 0..hull.face_count {
		let x = local_normals[index * 3];
		let y = local_normals[index * 3 + 1];
		let z = local_normals[index * 3 + 2];
		let normal_x = m00 * x + m01 * y + m02 * z;
		let normal_y = m10 * x + m11 * y + m12 * z;
		let normal_z = m20 * x + m21 * y + m22 * z;
		normals[index * 3] = normal_x;
		normals[index * 3 + 1] = normal_y;
		normals[index * 3 + 2] = normal_z;
		shape.offsets[index] = hull.face_offsets[index] + normal_x * position_x + normal_y * position_y + normal_z * position_z;
	}
	shape.center_x = m00 * shape.local_center_x + m01 * shape.local_center_y + m02 * shape.local_center_z + position_x;
	shape.center_y = m10 * shape.local_center_x + m11 * shape.local_center_y + m12 * shape.local_center_z + position_y;
	shape.center_z = m20 * shape.local_center_x + m21 * shape.local_center_y + m22 * shape.local_center_z + position_z;
}

//==============================================================================
/// 접점 하나 더하기. (한도를 넘으면 버린다)
//==============================================================================
pub(crate) fn push_contact_point(work: &mut CollisionWork3D, x: f64, y: f64, z: f64, separation: f64, identifier: f64) {
	if work.point_count >= MAXIMUM_CLIP_POINTS {
		return;
	}
	let base = work.point_count * CONTACT_POINT_STRIDE;
	work.points[base] = x;
	work.points[base + 1] = y;
	work.points[base + 2] = z;
	work.points[base + 3] = separation;
	work.points[base + 4] = identifier;
	work.point_count += 1;
}

//==============================================================================
/// 두 볼록 모양의 접점 짓기. (A 의 종류 번호가 B 보다 작지 않아야 한다)
//==============================================================================
pub(crate) fn collide_convex_shapes(shape_a: &WorldShape3D, shape_b: &WorldShape3D, speculative_distance: f64, linear_slop: f64, work: &mut CollisionWork3D) {
	work.point_count = 0;
	if shape_b.shape_type == ShapeType3D::Sphere {
		if shape_a.shape_type == ShapeType3D::Box {
			collide_box_and_sphere(shape_a, shape_b, speculative_distance, work);
			return;
		}
		collide_round_shapes(shape_a, shape_b, speculative_distance, work);
		return;
	}
	if shape_b.shape_type == ShapeType3D::Capsule {
		if shape_a.shape_type == ShapeType3D::Capsule {
			collide_capsules(shape_a, shape_b, speculative_distance, work);
			return;
		}
		collide_hull_and_capsule(shape_a, shape_b, speculative_distance, linear_slop, work);
		return;
	}
	collide_hulls(shape_a, shape_b, speculative_distance, linear_slop, work);
}

//==============================================================================
/// 거리로 푸는 모양 짝. (B 가 공, A 는 공, 캡슐, 다면체)
//==============================================================================
fn collide_round_shapes(shape_a: &WorldShape3D, shape_b: &WorldShape3D, speculative_distance: f64, work: &mut CollisionWork3D) {
	let radius = shape_a.radius + shape_b.radius;
	compute_distance(&shape_a.vertices, shape_a.vertex_count, &shape_b.vertices, shape_b.vertex_count, 0.0, 0.0, 0.0, &mut work.distance);
	if work.distance.distance > radius + speculative_distance {
		return;
	}
	if work.distance.distance > 1e-9 {
		work.normal_x = work.distance.normal_x;
		work.normal_y = work.distance.normal_y;
		work.normal_z = work.distance.normal_z;
		let separation = work.distance.distance - radius;
		let offset = shape_a.radius + 0.5 * separation;
		push_contact_point(work, work.distance.point_ax + offset * work.distance.normal_x, work.distance.point_ay + offset * work.distance.normal_y, work.distance.point_az + offset * work.distance.normal_z, separation, 0.0);
		return;
	}
	// 중심이 A 속에 들었다. (다면체면 가장 가까운 면으로, 아니면 위로 민다)
	let center_x = shape_b.vertices[0];
	let center_y = shape_b.vertices[1];
	let center_z = shape_b.vertices[2];
	work.normal_x = 0.0;
	work.normal_y = 1.0;
	work.normal_z = 0.0;
	let mut deepest = 0.0;
	if shape_a.hull.face_count > 0 {
		deepest = -f64::MAX;
		for face in 0..shape_a.hull.face_count {
			let distance = shape_a.normals[face * 3] * center_x + shape_a.normals[face * 3 + 1] * center_y + shape_a.normals[face * 3 + 2] * center_z - shape_a.offsets[face];
			if distance > deepest {
				deepest = distance;
				work.normal_x = shape_a.normals[face * 3];
				work.normal_y = shape_a.normals[face * 3 + 1];
				work.normal_z = shape_a.normals[face * 3 + 2];
			}
		}
	}
	let separation = deepest - radius;
	let offset = 0.5 * separation - deepest + shape_a.radius;
	push_contact_point(work, center_x + offset * work.normal_x, center_y + offset * work.normal_y, center_z + offset * work.normal_z, separation, 0.0);
}

//==============================================================================
/// 상자와 공. (상자 축으로 옮겨 가장 가까운 점을 바로 셈한다)
//==============================================================================
fn collide_box_and_sphere(shape_a: &WorldShape3D, shape_b: &WorldShape3D, speculative_distance: f64, work: &mut CollisionWork3D) {
	let normals = &shape_a.normals;
	let sphere_x = shape_b.vertices[0];
	let sphere_y = shape_b.vertices[1];
	let sphere_z = shape_b.vertices[2];
	let offset_x = sphere_x - shape_a.center_x;
	let offset_y = sphere_y - shape_a.center_y;
	let offset_z = sphere_z - shape_a.center_z;
	let local_x = normals[0] * offset_x + normals[1] * offset_y + normals[2] * offset_z;
	let local_y = normals[6] * offset_x + normals[7] * offset_y + normals[8] * offset_z;
	let local_z = normals[12] * offset_x + normals[13] * offset_y + normals[14] * offset_z;
	let clamped_x = js_max(-shape_a.half_width, js_min(shape_a.half_width, local_x));
	let clamped_y = js_max(-shape_a.half_height, js_min(shape_a.half_height, local_y));
	let clamped_z = js_max(-shape_a.half_depth, js_min(shape_a.half_depth, local_z));
	let mut direction_x = local_x - clamped_x;
	let mut direction_y = local_y - clamped_y;
	let mut direction_z = local_z - clamped_z;
	let distance_squared = direction_x * direction_x + direction_y * direction_y + direction_z * direction_z;
	let radius = shape_b.radius;
	let maximum_distance = radius + speculative_distance;
	if distance_squared > maximum_distance * maximum_distance {
		return;
	}
	let mut distance = distance_squared.sqrt();
	if distance_squared > 1e-18 {
		direction_x = direction_x / distance;
		direction_y = direction_y / distance;
		direction_z = direction_z / distance;
	}
	else {
		// 중심이 상자 속이면 가장 가까운 면으로.
		let depth_x = shape_a.half_width - local_x.abs();
		let depth_y = shape_a.half_height - local_y.abs();
		let depth_z = shape_a.half_depth - local_z.abs();
		direction_x = 0.0;
		direction_y = 0.0;
		direction_z = 0.0;
		if depth_y <= depth_x && depth_y <= depth_z {
			distance = -depth_y;
			direction_y = if local_y < 0.0 {
				-1.0
			}
			else {
				1.0
			};
		}
		else if depth_x <= depth_z {
			distance = -depth_x;
			direction_x = if local_x < 0.0 {
				-1.0
			}
			else {
				1.0
			};
		}
		else {
			distance = -depth_z;
			direction_z = if local_z < 0.0 {
				-1.0
			}
			else {
				1.0
			};
		}
	}
	let normal_x = normals[0] * direction_x + normals[6] * direction_y + normals[12] * direction_z;
	let normal_y = normals[1] * direction_x + normals[7] * direction_y + normals[13] * direction_z;
	let normal_z = normals[2] * direction_x + normals[8] * direction_y + normals[14] * direction_z;
	work.normal_x = normal_x;
	work.normal_y = normal_y;
	work.normal_z = normal_z;
	let separation = distance - radius;
	let shift = 0.5 * separation - distance;
	push_contact_point(work, sphere_x + shift * normal_x, sphere_y + shift * normal_y, sphere_z + shift * normal_z, separation, 0.0);
}

//==============================================================================
/// 캡슐끼리. (가까운 두 점, 나란하면 두 점)
//==============================================================================
fn collide_capsules(shape_a: &WorldShape3D, shape_b: &WorldShape3D, speculative_distance: f64, work: &mut CollisionWork3D) {
	let vertices_a = &shape_a.vertices;
	let vertices_b = &shape_b.vertices;
	let radius = shape_a.radius + shape_b.radius;
	compute_distance(vertices_a, 2, vertices_b, 2, 0.0, 0.0, 0.0, &mut work.distance);
	if work.distance.distance > radius + speculative_distance {
		return;
	}
	let direction_ax = vertices_a[3] - vertices_a[0];
	let direction_ay = vertices_a[4] - vertices_a[1];
	let direction_az = vertices_a[5] - vertices_a[2];
	let direction_bx = vertices_b[3] - vertices_b[0];
	let direction_by = vertices_b[4] - vertices_b[1];
	let direction_bz = vertices_b[5] - vertices_b[2];
	let cross_x = direction_ay * direction_bz - direction_az * direction_by;
	let cross_y = direction_az * direction_bx - direction_ax * direction_bz;
	let cross_z = direction_ax * direction_by - direction_ay * direction_bx;
	let cross_squared = cross_x * cross_x + cross_y * cross_y + cross_z * cross_z;
	let length_squared_a = direction_ax * direction_ax + direction_ay * direction_ay + direction_az * direction_az;
	let length_squared_b = direction_bx * direction_bx + direction_by * direction_by + direction_bz * direction_bz;
	let mut normal_x = work.distance.normal_x;
	let mut normal_y = work.distance.normal_y;
	let mut normal_z = work.distance.normal_z;
	if !(work.distance.distance > 1e-9) {
		// 두 선분이 엇갈려 만났다. (두 방향에 수직인 쪽, 나란하면 A 에 수직인 아무 쪽)
		let cross_length = cross_squared.sqrt();
		if cross_length > 1e-9 * (length_squared_a * length_squared_b).sqrt() {
			normal_x = cross_x / cross_length;
			normal_y = cross_y / cross_length;
			normal_z = cross_z / cross_length;
			if normal_x * (shape_b.center_x - shape_a.center_x) + normal_y * (shape_b.center_y - shape_a.center_y) + normal_z * (shape_b.center_z - shape_a.center_z) < 0.0 {
				normal_x = -normal_x;
				normal_y = -normal_y;
				normal_z = -normal_z;
			}
		}
		else {
			let is_steep = direction_ay * direction_ay > 0.5 * length_squared_a;
			let side_x = if is_steep {
				0.0
			}
			else {
				-direction_az
			};
			let side_y = if is_steep {
				direction_az
			}
			else {
				0.0
			};
			let side_z = if is_steep {
				-direction_ay
			}
			else {
				direction_ax
			};
			let side_length = (side_x * side_x + side_y * side_y + side_z * side_z).sqrt();
			normal_x = side_x / side_length;
			normal_y = side_y / side_length;
			normal_z = side_z / side_length;
		}
	}
	work.normal_x = normal_x;
	work.normal_y = normal_y;
	work.normal_z = normal_z;

	// 거의 나란하면 겹친 구간의 두 끝. (약 3 도)
	if cross_squared < 0.0025 * length_squared_a * length_squared_b {
		let start = (direction_ax * (vertices_b[0] - vertices_a[0]) + direction_ay * (vertices_b[1] - vertices_a[1]) + direction_az * (vertices_b[2] - vertices_a[2])) / length_squared_a;
		let end = (direction_ax * (vertices_b[3] - vertices_a[0]) + direction_ay * (vertices_b[4] - vertices_a[1]) + direction_az * (vertices_b[5] - vertices_a[2])) / length_squared_a;
		let low = js_max(0.0, js_min(start, end));
		let high = js_min(1.0, js_max(start, end));
		if high - low > 0.01 {
			for index in 0..2 {
				let ratio_a = if index == 0 {
					low
				}
				else {
					high
				};
				let ratio_b = js_max(0.0, js_min(1.0, (ratio_a - start) / (end - start)));
				let point_ax = vertices_a[0] + ratio_a * direction_ax;
				let point_ay = vertices_a[1] + ratio_a * direction_ay;
				let point_az = vertices_a[2] + ratio_a * direction_az;
				let point_bx = vertices_b[0] + ratio_b * direction_bx;
				let point_by = vertices_b[1] + ratio_b * direction_by;
				let point_bz = vertices_b[2] + ratio_b * direction_bz;
				let separation = normal_x * (point_bx - point_ax) + normal_y * (point_by - point_ay) + normal_z * (point_bz - point_az) - radius;
				if separation <= speculative_distance {
					let offset = shape_a.radius + 0.5 * separation;
					push_contact_point(work, point_ax + offset * normal_x, point_ay + offset * normal_y, point_az + offset * normal_z, separation, 1.0 + index as f64);
				}
			}
			if work.point_count > 0 {
				return;
			}
		}
	}
	let separation = work.distance.distance - radius;
	let offset = shape_a.radius + 0.5 * separation;
	push_contact_point(work, work.distance.point_ax + offset * normal_x, work.distance.point_ay + offset * normal_y, work.distance.point_az + offset * normal_z, separation, 0.0);
}

//==============================================================================
/// 캡슐의 선분을 면의 옆면으로 잘라 두 접점 내기. (면 위에 놓인 구간이 없으면 거짓)
/// - outward 는 옆면마다 바깥 방향, base 는 옆면 위의 점이다. (면 고리의 변마다)
//==============================================================================
fn clip_capsule_to_face(shape_a: &WorldShape3D, face: usize, shape_b: &WorldShape3D, speculative_distance: f64, work: &mut CollisionWork3D) -> bool {
	let hull = &shape_a.hull;
	let vertices = &shape_a.vertices;
	let normal_x = shape_a.normals[face * 3];
	let normal_y = shape_a.normals[face * 3 + 1];
	let normal_z = shape_a.normals[face * 3 + 2];
	let point1_x = shape_b.vertices[0];
	let point1_y = shape_b.vertices[1];
	let point1_z = shape_b.vertices[2];
	let direction_x = shape_b.vertices[3] - point1_x;
	let direction_y = shape_b.vertices[4] - point1_y;
	let direction_z = shape_b.vertices[5] - point1_z;
	let start = hull.face_starts[face];
	let end = hull.face_starts[face + 1];
	let mut low = 0.0;
	let mut high = 1.0;
	for index in start..end {
		let vertex1 = hull.face_vertices[index] * 3;
		let vertex2 = hull.face_vertices[if index + 1 < end { index + 1 } else { start }] * 3;
		let edge_x = vertices[vertex2] - vertices[vertex1];
		let edge_y = vertices[vertex2 + 1] - vertices[vertex1 + 1];
		let edge_z = vertices[vertex2 + 2] - vertices[vertex1 + 2];
		let outward_x = edge_y * normal_z - edge_z * normal_y;
		let outward_y = edge_z * normal_x - edge_x * normal_z;
		let outward_z = edge_x * normal_y - edge_y * normal_x;
		let distance = outward_x * (point1_x - vertices[vertex1]) + outward_y * (point1_y - vertices[vertex1 + 1]) + outward_z * (point1_z - vertices[vertex1 + 2]);
		let speed = outward_x * direction_x + outward_y * direction_y + outward_z * direction_z;
		if speed > 0.0 {
			high = js_min(high, -distance / speed);
		}
		else if speed < 0.0 {
			low = js_max(low, -distance / speed);
		}
		else if distance > 0.0 {
			return false;
		}
		if low > high {
			return false;
		}
	}
	work.normal_x = normal_x;
	work.normal_y = normal_y;
	work.normal_z = normal_z;
	let plane_offset = shape_a.offsets[face];
	let count = if high - low > 0.000001 {
		2
	}
	else {
		1
	};
	for index in 0..count {
		let ratio = if index == 0 {
			low
		}
		else {
			high
		};
		let point_x = point1_x + ratio * direction_x;
		let point_y = point1_y + ratio * direction_y;
		let point_z = point1_z + ratio * direction_z;
		let distance = normal_x * point_x + normal_y * point_y + normal_z * point_z - plane_offset;
		let separation = distance - shape_b.radius;
		if separation <= speculative_distance {
			let shift = 0.5 * separation - distance;
			push_contact_point(work, point_x + shift * normal_x, point_y + shift * normal_y, point_z + shift * normal_z, separation, 1.0 + index as f64);
		}
	}
	work.point_count > 0
}

//==============================================================================
/// 다면체와 캡슐. (떨어져 있으면 거리로, 선분이 파고들었으면 분리축으로)
//==============================================================================
fn collide_hull_and_capsule(shape_a: &WorldShape3D, shape_b: &WorldShape3D, speculative_distance: f64, linear_slop: f64, work: &mut CollisionWork3D) {
	let radius = shape_b.radius;
	let normals = &shape_a.normals;
	let hull = &shape_a.hull;
	compute_distance(&shape_a.vertices, shape_a.vertex_count, &shape_b.vertices, 2, 0.0, 0.0, 0.0, &mut work.distance);
	if work.distance.distance > radius + speculative_distance {
		return;
	}
	if work.distance.distance > 0.01 * linear_slop {
		let normal_x = work.distance.normal_x;
		let normal_y = work.distance.normal_y;
		let normal_z = work.distance.normal_z;
		let mut best_face = 0;
		let mut best_alignment = -2.0;
		for face in 0..hull.face_count {
			let alignment = normals[face * 3] * normal_x + normals[face * 3 + 1] * normal_y + normals[face * 3 + 2] * normal_z;
			if alignment > best_alignment {
				best_alignment = alignment;
				best_face = face;
			}
		}
		if best_alignment > FACE_ALIGNMENT {
			let is_clipped = clip_capsule_to_face(shape_a, best_face, shape_b, speculative_distance, work);
			if is_clipped {
				return;
			}
		}
		work.normal_x = normal_x;
		work.normal_y = normal_y;
		work.normal_z = normal_z;
		let separation = work.distance.distance - radius;
		let offset = 0.5 * separation;
		push_contact_point(work, work.distance.point_ax + offset * normal_x, work.distance.point_ay + offset * normal_y, work.distance.point_az + offset * normal_z, separation, 0.0);
		return;
	}

	// 선분이 다면체에 닿거나 파고들었다.
	let vertices = &shape_a.vertices;
	let point1_x = shape_b.vertices[0];
	let point1_y = shape_b.vertices[1];
	let point1_z = shape_b.vertices[2];
	let point2_x = shape_b.vertices[3];
	let point2_y = shape_b.vertices[4];
	let point2_z = shape_b.vertices[5];
	let mut best_face = 0;
	let mut face_separation = -f64::MAX;
	for face in 0..hull.face_count {
		let distance1 = normals[face * 3] * point1_x + normals[face * 3 + 1] * point1_y + normals[face * 3 + 2] * point1_z;
		let distance2 = normals[face * 3] * point2_x + normals[face * 3 + 1] * point2_y + normals[face * 3 + 2] * point2_z;
		let separation = js_min(distance1, distance2) - shape_a.offsets[face];
		if separation > face_separation {
			face_separation = separation;
			best_face = face;
		}
	}
	let direction_x = point2_x - point1_x;
	let direction_y = point2_y - point1_y;
	let direction_z = point2_z - point1_z;
	let mut best_edge = NO_INDEX;
	let mut edge_separation = -f64::MAX;
	let mut edge_normal_x = 0.0;
	let mut edge_normal_y = 0.0;
	let mut edge_normal_z = 0.0;
	for edge in 0..hull.edge_count {
		let face1 = hull.edge_faces[edge * 2] * 3;
		let face2 = hull.edge_faces[edge * 2 + 1] * 3;
		let side1 = normals[face1] * direction_x + normals[face1 + 1] * direction_y + normals[face1 + 2] * direction_z;
		let side2 = normals[face2] * direction_x + normals[face2 + 1] * direction_y + normals[face2 + 2] * direction_z;
		if side1 * side2 >= 0.0 {
			continue;
		}
		// 두 면 법선 사이에서 선분에 수직인 방향.
		let weight1 = side2.abs();
		let weight2 = side1.abs();
		let axis_x = weight1 * normals[face1] + weight2 * normals[face2];
		let axis_y = weight1 * normals[face1 + 1] + weight2 * normals[face2 + 1];
		let axis_z = weight1 * normals[face1 + 2] + weight2 * normals[face2 + 2];
		let length = (axis_x * axis_x + axis_y * axis_y + axis_z * axis_z).sqrt();
		if !(length > 0.0) {
			continue;
		}
		let vertex = hull.edge_vertices[edge * 2] * 3;
		let separation = (axis_x * (point1_x - vertices[vertex]) + axis_y * (point1_y - vertices[vertex + 1]) + axis_z * (point1_z - vertices[vertex + 2])) / length;
		if separation > edge_separation {
			edge_separation = separation;
			best_edge = edge;
			edge_normal_x = axis_x / length;
			edge_normal_y = axis_y / length;
			edge_normal_z = axis_z / length;
		}
	}
	if best_edge != NO_INDEX && edge_separation > face_separation + 0.1 * linear_slop {
		let vertex1 = hull.edge_vertices[best_edge * 2] * 3;
		let vertex2 = hull.edge_vertices[best_edge * 2 + 1] * 3;
		work.normal_x = edge_normal_x;
		work.normal_y = edge_normal_y;
		work.normal_z = edge_normal_z;
		push_edge_contact(
			vertices[vertex1], vertices[vertex1 + 1], vertices[vertex1 + 2], vertices[vertex2] - vertices[vertex1], vertices[vertex2 + 1] - vertices[vertex1 + 1], vertices[vertex2 + 2] - vertices[vertex1 + 2],
			point1_x, point1_y, point1_z, direction_x, direction_y, direction_z, edge_separation - radius, radius, work
		);
		return;
	}
	let is_clipped = clip_capsule_to_face(shape_a, best_face, shape_b, speculative_distance, work);
	if is_clipped {
		return;
	}
	// 옆면 밖이면 깊은 끝점 하나로.
	let normal_x = normals[best_face * 3];
	let normal_y = normals[best_face * 3 + 1];
	let normal_z = normals[best_face * 3 + 2];
	let is_first = normal_x * direction_x + normal_y * direction_y + normal_z * direction_z >= 0.0;
	let deep_x = if is_first {
		point1_x
	}
	else {
		point2_x
	};
	let deep_y = if is_first {
		point1_y
	}
	else {
		point2_y
	};
	let deep_z = if is_first {
		point1_z
	}
	else {
		point2_z
	};
	let separation = face_separation - radius;
	let shift = 0.5 * separation - face_separation;
	work.normal_x = normal_x;
	work.normal_y = normal_y;
	work.normal_z = normal_z;
	push_contact_point(work, deep_x + shift * normal_x, deep_y + shift * normal_y, deep_z + shift * normal_z, separation, 0.0);
}

//==============================================================================
/// 모서리끼리의 접점 하나. (두 선분의 가까운 점 가운데, B 쪽은 radius 만큼 두껍다)
//==============================================================================
pub(crate) fn push_edge_contact(point1_x: f64, point1_y: f64, point1_z: f64, direction1_x: f64, direction1_y: f64, direction1_z: f64, point2_x: f64, point2_y: f64, point2_z: f64, direction2_x: f64, direction2_y: f64, direction2_z: f64, separation: f64, radius: f64, work: &mut CollisionWork3D) {
	let offset_x = point1_x - point2_x;
	let offset_y = point1_y - point2_y;
	let offset_z = point1_z - point2_z;
	let length1 = direction1_x * direction1_x + direction1_y * direction1_y + direction1_z * direction1_z;
	let length2 = direction2_x * direction2_x + direction2_y * direction2_y + direction2_z * direction2_z;
	let alignment = direction1_x * direction2_x + direction1_y * direction2_y + direction1_z * direction2_z;
	let project1 = direction1_x * offset_x + direction1_y * offset_y + direction1_z * offset_z;
	let project2 = direction2_x * offset_x + direction2_y * offset_y + direction2_z * offset_z;
	let denominator = length1 * length2 - alignment * alignment;
	let mut ratio1 = 0.5;
	if denominator > 0.0 {
		ratio1 = (alignment * project2 - project1 * length2) / denominator;
	}
	ratio1 = js_max(0.0, js_min(1.0, ratio1));
	let mut ratio2 = (alignment * ratio1 + project2) / length2;
	ratio2 = js_max(0.0, js_min(1.0, ratio2));
	let closest1_x = point1_x + ratio1 * direction1_x;
	let closest1_y = point1_y + ratio1 * direction1_y;
	let closest1_z = point1_z + ratio1 * direction1_z;
	let closest2_x = point2_x + ratio2 * direction2_x - radius * work.normal_x;
	let closest2_y = point2_y + ratio2 * direction2_y - radius * work.normal_y;
	let closest2_z = point2_z + ratio2 * direction2_z - radius * work.normal_z;
	push_contact_point(work, 0.5 * (closest1_x + closest2_x), 0.5 * (closest1_y + closest2_y), 0.5 * (closest1_z + closest2_z), separation, EDGE_IDENTIFIER);
}

//==============================================================================
/// 방향으로 본 다면체의 가장 작은 값.
//==============================================================================
pub(crate) fn project_minimum(shape: &WorldShape3D, direction_x: f64, direction_y: f64, direction_z: f64) -> f64 {
	if shape.shape_type == ShapeType3D::Box {
		let normals = &shape.normals;
		let center = direction_x * shape.center_x + direction_y * shape.center_y + direction_z * shape.center_z;
		let extent_x = (direction_x * normals[0] + direction_y * normals[1] + direction_z * normals[2]).abs() * shape.half_width;
		let extent_y = (direction_x * normals[6] + direction_y * normals[7] + direction_z * normals[8]).abs() * shape.half_height;
		let extent_z = (direction_x * normals[12] + direction_y * normals[13] + direction_z * normals[14]).abs() * shape.half_depth;
		return center - (extent_x + extent_y + extent_z);
	}
	let vertices = &shape.vertices;
	let mut minimum = vertices[0] * direction_x + vertices[1] * direction_y + vertices[2] * direction_z;
	for index in 1..shape.vertex_count {
		let value = vertices[index * 3] * direction_x + vertices[index * 3 + 1] * direction_y + vertices[index * 3 + 2] * direction_z;
		if value < minimum {
			minimum = value;
		}
	}
	minimum
}

//==============================================================================
/// 기준 다면체의 면 가운데 상대와 가장 많이 떨어진 면 찾기. (떨어진 거리를 돌려주고 번호는 work.faceIndex)
//==============================================================================
fn find_face_separation(reference: &WorldShape3D, other: &WorldShape3D, speculative_distance: f64, work: &mut CollisionWork3D) -> f64 {
	let normals = &reference.normals;
	let mut best_separation = -f64::MAX;
	for face in 0..reference.hull.face_count {
		let minimum = project_minimum(other, normals[face * 3], normals[face * 3 + 1], normals[face * 3 + 2]);
		let separation = minimum - reference.offsets[face];
		if separation > best_separation {
			best_separation = separation;
			work.face_index = face;
			if separation > speculative_distance {
				return separation;
			}
		}
	}
	best_separation
}

//==============================================================================
/// 상자끼리 모서리 외적 아홉 축에서 가장 많이 떨어진 축 찾기. (축은 work.axis, 두 모서리는 work.edgeLines)
//==============================================================================
fn find_box_edge_separation(shape_a: &WorldShape3D, shape_b: &WorldShape3D, speculative_distance: f64, work: &mut CollisionWork3D) -> f64 {
	let normals_a = &shape_a.normals;
	let normals_b = &shape_b.normals;
	let offset_x = shape_b.center_x - shape_a.center_x;
	let offset_y = shape_b.center_y - shape_a.center_y;
	let offset_z = shape_b.center_z - shape_a.center_z;
	let mut best_separation = -f64::MAX;
	let mut best_edge_a = NO_INDEX;
	let mut best_edge_b = NO_INDEX;
	for edge_a in 0..3 {
		let direction_ax = normals_a[edge_a * 6];
		let direction_ay = normals_a[edge_a * 6 + 1];
		let direction_az = normals_a[edge_a * 6 + 2];
		for edge_b in 0..3 {
			let direction_bx = normals_b[edge_b * 6];
			let direction_by = normals_b[edge_b * 6 + 1];
			let direction_bz = normals_b[edge_b * 6 + 2];
			let mut axis_x = direction_ay * direction_bz - direction_az * direction_by;
			let mut axis_y = direction_az * direction_bx - direction_ax * direction_bz;
			let mut axis_z = direction_ax * direction_by - direction_ay * direction_bx;
			let length_squared = axis_x * axis_x + axis_y * axis_y + axis_z * axis_z;
			if length_squared < 0.000001 {
				continue;
			}
			let inverse_length = 1.0 / length_squared.sqrt();
			axis_x = axis_x * inverse_length;
			axis_y = axis_y * inverse_length;
			axis_z = axis_z * inverse_length;
			let mut distance = axis_x * offset_x + axis_y * offset_y + axis_z * offset_z;
			if distance < 0.0 {
				distance = -distance;
				axis_x = -axis_x;
				axis_y = -axis_y;
				axis_z = -axis_z;
			}
			let extent_a = (axis_x * normals_a[0] + axis_y * normals_a[1] + axis_z * normals_a[2]).abs() * shape_a.half_width
				+ (axis_x * normals_a[6] + axis_y * normals_a[7] + axis_z * normals_a[8]).abs() * shape_a.half_height
				+ (axis_x * normals_a[12] + axis_y * normals_a[13] + axis_z * normals_a[14]).abs() * shape_a.half_depth;
			let extent_b = (axis_x * normals_b[0] + axis_y * normals_b[1] + axis_z * normals_b[2]).abs() * shape_b.half_width
				+ (axis_x * normals_b[6] + axis_y * normals_b[7] + axis_z * normals_b[8]).abs() * shape_b.half_height
				+ (axis_x * normals_b[12] + axis_y * normals_b[13] + axis_z * normals_b[14]).abs() * shape_b.half_depth;
			let separation = distance - (extent_a + extent_b);
			if separation > best_separation {
				best_separation = separation;
				best_edge_a = edge_a;
				best_edge_b = edge_b;
				work.axis_x = axis_x;
				work.axis_y = axis_y;
				work.axis_z = axis_z;
				if separation > speculative_distance {
					return separation;
				}
			}
		}
	}
	if best_edge_a == NO_INDEX {
		return best_separation;
	}
	write_box_edge(shape_a, best_edge_a, work.axis_x, work.axis_y, work.axis_z, &mut work.edge_lines, 0);
	write_box_edge(shape_b, best_edge_b, -work.axis_x, -work.axis_y, -work.axis_z, &mut work.edge_lines, 6);
	best_separation
}

//==============================================================================
/// 상자에서 그 방향으로 가장 먼 모서리의 시작점과 방향 쓰기. (모서리는 axisIndex 축과 나란하다)
//==============================================================================
fn write_box_edge(shape: &WorldShape3D, axis_index: usize, direction_x: f64, direction_y: f64, direction_z: f64, target: &mut [f64], offset: usize) {
	let normals = &shape.normals;
	let extents = [shape.half_width, shape.half_height, shape.half_depth];
	let mut point_x = shape.center_x;
	let mut point_y = shape.center_y;
	let mut point_z = shape.center_z;
	for axis in 0..3 {
		let extent = extents[axis];
		let normal_x = normals[axis * 6];
		let normal_y = normals[axis * 6 + 1];
		let normal_z = normals[axis * 6 + 2];
		let mut amount = -extent;
		if axis != axis_index && normal_x * direction_x + normal_y * direction_y + normal_z * direction_z >= 0.0 {
			amount = extent;
		}
		point_x += amount * normal_x;
		point_y += amount * normal_y;
		point_z += amount * normal_z;
		if axis == axis_index {
			target[offset + 3] = 2.0 * extent * normal_x;
			target[offset + 4] = 2.0 * extent * normal_y;
			target[offset + 5] = 2.0 * extent * normal_z;
		}
	}
	target[offset] = point_x;
	target[offset + 1] = point_y;
	target[offset + 2] = point_z;
}

//==============================================================================
/// 다면체끼리 모서리 짝에서 가장 많이 떨어진 축 찾기. (가우스 지도에서 두 호가 만나는 짝만 본다)
//==============================================================================
fn find_hull_edge_separation(shape_a: &WorldShape3D, shape_b: &WorldShape3D, speculative_distance: f64, work: &mut CollisionWork3D) -> f64 {
	let hull_a = &shape_a.hull;
	let hull_b = &shape_b.hull;
	let vertices_a = &shape_a.vertices;
	let vertices_b = &shape_b.vertices;
	let normals_a = &shape_a.normals;
	let normals_b = &shape_b.normals;
	let mut best_separation = -f64::MAX;
	work.edge_index_a = NO_INDEX;
	work.edge_index_b = NO_INDEX;
	for edge_a in 0..hull_a.edge_count {
		let start_a = hull_a.edge_vertices[edge_a * 2] * 3;
		let end_a = hull_a.edge_vertices[edge_a * 2 + 1] * 3;
		let point_ax = vertices_a[start_a];
		let point_ay = vertices_a[start_a + 1];
		let point_az = vertices_a[start_a + 2];
		let direction_ax = vertices_a[end_a] - point_ax;
		let direction_ay = vertices_a[end_a + 1] - point_ay;
		let direction_az = vertices_a[end_a + 2] - point_az;
		let face_a1 = hull_a.edge_faces[edge_a * 2] * 3;
		let face_a2 = hull_a.edge_faces[edge_a * 2 + 1] * 3;
		let normal_a1_x = normals_a[face_a1];
		let normal_a1_y = normals_a[face_a1 + 1];
		let normal_a1_z = normals_a[face_a1 + 2];
		let normal_a2_x = normals_a[face_a2];
		let normal_a2_y = normals_a[face_a2 + 1];
		let normal_a2_z = normals_a[face_a2 + 2];
		for face_b in 0..hull_b.face_count {
			work.face_sides[face_b] = normals_b[face_b * 3] * direction_ax + normals_b[face_b * 3 + 1] * direction_ay + normals_b[face_b * 3 + 2] * direction_az;
		}
		for edge_b in 0..hull_b.edge_count {
			let side_b1 = work.face_sides[hull_b.edge_faces[edge_b * 2]];
			let side_b2 = work.face_sides[hull_b.edge_faces[edge_b * 2 + 1]];
			if side_b1 * side_b2 >= 0.0 {
				continue;
			}
			let start_b = hull_b.edge_vertices[edge_b * 2] * 3;
			let end_b = hull_b.edge_vertices[edge_b * 2 + 1] * 3;
			let direction_bx = vertices_b[end_b] - vertices_b[start_b];
			let direction_by = vertices_b[end_b + 1] - vertices_b[start_b + 1];
			let direction_bz = vertices_b[end_b + 2] - vertices_b[start_b + 2];
			let side_a1 = normal_a1_x * direction_bx + normal_a1_y * direction_by + normal_a1_z * direction_bz;
			let side_a2 = normal_a2_x * direction_bx + normal_a2_y * direction_by + normal_a2_z * direction_bz;
			if side_a1 * side_a2 >= 0.0 || side_b1 * side_a2 >= 0.0 {
				continue;
			}
			// A 의 두 면 법선 사이에서 B 모서리에 수직인 방향. (A 의 바깥쪽)
			let weight1 = side_a2.abs();
			let weight2 = side_a1.abs();
			let axis_x = weight1 * normal_a1_x + weight2 * normal_a2_x;
			let axis_y = weight1 * normal_a1_y + weight2 * normal_a2_y;
			let axis_z = weight1 * normal_a1_z + weight2 * normal_a2_z;
			let length = (axis_x * axis_x + axis_y * axis_y + axis_z * axis_z).sqrt();
			if !(length > 0.0) {
				continue;
			}
			let separation = (axis_x * (vertices_b[start_b] - point_ax) + axis_y * (vertices_b[start_b + 1] - point_ay) + axis_z * (vertices_b[start_b + 2] - point_az)) / length;
			if separation > best_separation {
				best_separation = separation;
				work.edge_index_a = edge_a;
				work.edge_index_b = edge_b;
				work.axis_x = axis_x / length;
				work.axis_y = axis_y / length;
				work.axis_z = axis_z / length;
				if separation > speculative_distance {
					return separation;
				}
			}
		}
	}
	if work.edge_index_a != NO_INDEX {
		write_hull_edge(shape_a, work.edge_index_a, &mut work.edge_lines, 0);
		write_hull_edge(shape_b, work.edge_index_b, &mut work.edge_lines, 6);
	}
	best_separation
}

//==============================================================================
/// 다면체 모서리의 시작점과 방향 쓰기.
//==============================================================================
pub(crate) fn write_hull_edge(shape: &WorldShape3D, edge: usize, target: &mut [f64], offset: usize) {
	let start = shape.hull.edge_vertices[edge * 2] * 3;
	let end = shape.hull.edge_vertices[edge * 2 + 1] * 3;
	for axis in 0..3 {
		target[offset + axis] = shape.vertices[start + axis];
		target[offset + 3 + axis] = shape.vertices[end + axis] - shape.vertices[start + axis];
	}
}

//==============================================================================
/// 두 다면체를 갈라 놓은 축 적어 두기.
//==============================================================================
fn save_separating_axis(work: &mut CollisionWork3D, axis_x: f64, axis_y: f64, axis_z: f64) {
	work.has_separating_axis = true;
	work.separating_x = axis_x;
	work.separating_y = axis_y;
	work.separating_z = axis_z;
}

//==============================================================================
/// 상자와 다면체끼리.
//==============================================================================
fn collide_hulls(shape_a: &WorldShape3D, shape_b: &WorldShape3D, speculative_distance: f64, linear_slop: f64, work: &mut CollisionWork3D) {
	if work.has_separating_axis {
		// 지난번에 갈라 놓은 축이 아직도 갈라 놓으면 더 볼 것이 없다.
		let low_b = project_minimum(shape_b, work.separating_x, work.separating_y, work.separating_z);
		let high_a = -project_minimum(shape_a, -work.separating_x, -work.separating_y, -work.separating_z);
		if low_b - high_a > speculative_distance {
			return;
		}
		work.has_separating_axis = false;
	}
	if work.cached_feature != 0 {
		// 거의 움직이지 않았으면 지난번에 고른 면으로 바로 자른다.
		if work.cached_feature == 1 {
			clip_hull_faces(shape_a, work.cached_face, shape_b, false, speculative_distance, work);
		}
		else {
			clip_hull_faces(shape_b, work.cached_face, shape_a, true, speculative_distance, work);
		}
		if work.point_count > 0 {
			return;
		}
	}
	work.is_feature_fresh = true;
	work.cached_feature = 0;
	let separation_a = find_face_separation(shape_a, shape_b, speculative_distance, work);
	if separation_a > speculative_distance {
		let normal = work.face_index * 3;
		save_separating_axis(work, shape_a.normals[normal], shape_a.normals[normal + 1], shape_a.normals[normal + 2]);
		return;
	}
	let face_a = work.face_index;
	let separation_b = find_face_separation(shape_b, shape_a, speculative_distance, work);
	if separation_b > speculative_distance {
		let normal = work.face_index * 3;
		save_separating_axis(work, -shape_b.normals[normal], -shape_b.normals[normal + 1], -shape_b.normals[normal + 2]);
		return;
	}
	let face_b = work.face_index;
	let is_box_pair = shape_a.shape_type == ShapeType3D::Box && shape_b.shape_type == ShapeType3D::Box;
	let edge_separation = if is_box_pair {
		find_box_edge_separation(shape_a, shape_b, speculative_distance, work)
	}
	else {
		find_hull_edge_separation(shape_a, shape_b, speculative_distance, work)
	};
	if edge_separation > speculative_distance {
		save_separating_axis(work, work.axis_x, work.axis_y, work.axis_z);
		return;
	}

	// 면을 모서리보다, A 를 B 보다 조금 먼저 고른다. (걸음마다 뒤바뀌지 않게)
	let tolerance = 0.1 * linear_slop;
	if edge_separation > js_max(separation_a, separation_b) + tolerance {
		work.normal_x = work.axis_x;
		work.normal_y = work.axis_y;
		work.normal_z = work.axis_z;
		push_edge_contact(work.edge_lines[0], work.edge_lines[1], work.edge_lines[2], work.edge_lines[3], work.edge_lines[4], work.edge_lines[5], work.edge_lines[6], work.edge_lines[7], work.edge_lines[8], work.edge_lines[9], work.edge_lines[10], work.edge_lines[11], edge_separation, 0.0, work);
		return;
	}
	if separation_b > separation_a + tolerance {
		work.cached_feature = 2;
		work.cached_face = face_b;
		clip_hull_faces(shape_b, face_b, shape_a, true, speculative_distance, work);
	}
	else {
		work.cached_feature = 1;
		work.cached_face = face_a;
		clip_hull_faces(shape_a, face_a, shape_b, false, speculative_distance, work);
	}
}

//==============================================================================
/// 법선과 가장 마주 보는 면 찾기.
//==============================================================================
pub(crate) fn find_incident_face(shape: &WorldShape3D, normal_x: f64, normal_y: f64, normal_z: f64) -> usize {
	let normals = &shape.normals;
	let mut best_face = 0;
	let mut best_alignment = 2.0;
	for face in 0..shape.hull.face_count {
		let alignment = normals[face * 3] * normal_x + normals[face * 3 + 1] * normal_y + normals[face * 3 + 2] * normal_z;
		if alignment < best_alignment {
			best_alignment = alignment;
			best_face = face;
		}
	}
	best_face
}

//==============================================================================
/// 다면체의 면을 자를 다각형으로 옮겨 적기. (번호는 꼭짓점 번호)
//==============================================================================
pub(crate) fn load_face_polygon(shape: &WorldShape3D, face: usize, work: &mut CollisionWork3D) {
	let hull = &shape.hull;
	let start = hull.face_starts[face];
	let end = hull.face_starts[face + 1];
	let mut count = 0;
	for index in start..end {
		let vertex = hull.face_vertices[index];
		work.polygon[count * 4] = shape.vertices[vertex * 3];
		work.polygon[count * 4 + 1] = shape.vertices[vertex * 3 + 1];
		work.polygon[count * 4 + 2] = shape.vertices[vertex * 3 + 2];
		work.polygon[count * 4 + 3] = vertex as f64;
		count += 1;
	}
	work.polygon_count = count;
}

//==============================================================================
/// 다각형을 평면 하나로 자르기. (outward 쪽을 버린다, 새 점의 번호는 옆면 번호로 짓는다)
//==============================================================================
pub(crate) fn clip_polygon(work: &mut CollisionWork3D, point_x: f64, point_y: f64, point_z: f64, outward_x: f64, outward_y: f64, outward_z: f64, side: usize) {
	let count = work.polygon_count;
	if count == 0 {
		return;
	}
	let mut target_count = 0;
	let mut previous = (count - 1) * 4;
	let mut previous_distance = outward_x * (work.polygon[previous] - point_x) + outward_y * (work.polygon[previous + 1] - point_y) + outward_z * (work.polygon[previous + 2] - point_z);
	for index in 0..count {
		let current = index * 4;
		let current_distance = outward_x * (work.polygon[current] - point_x) + outward_y * (work.polygon[current + 1] - point_y) + outward_z * (work.polygon[current + 2] - point_z);
		if (previous_distance > 0.0 && current_distance < 0.0) || (previous_distance < 0.0 && current_distance > 0.0) {
			let ratio = previous_distance / (previous_distance - current_distance);
			let base = target_count * 4;
			work.clipped[base] = work.polygon[previous] + ratio * (work.polygon[current] - work.polygon[previous]);
			work.clipped[base + 1] = work.polygon[previous + 1] + ratio * (work.polygon[current + 1] - work.polygon[previous + 1]);
			work.clipped[base + 2] = work.polygon[previous + 2] + ratio * (work.polygon[current + 2] - work.polygon[previous + 2]);
			work.clipped[base + 3] = (CLIP_IDENTIFIER + side * 2 + usize::from(previous_distance > 0.0)) as f64;
			target_count += 1;
		}
		if current_distance <= 0.0 {
			let base = target_count * 4;
			work.clipped[base] = work.polygon[current];
			work.clipped[base + 1] = work.polygon[current + 1];
			work.clipped[base + 2] = work.polygon[current + 2];
			work.clipped[base + 3] = work.polygon[current + 3];
			target_count += 1;
		}
		previous = current;
		previous_distance = current_distance;
	}
	std::mem::swap(&mut work.clipped, &mut work.polygon);
	work.polygon_count = target_count;
}

//==============================================================================
/// 기준 면의 옆면으로 맞은편 면을 잘라 접점 내기. (isFlipped 면 기준이 B)
//==============================================================================
pub(crate) fn clip_hull_faces(reference: &WorldShape3D, face: usize, incident: &WorldShape3D, is_flipped: bool, speculative_distance: f64, work: &mut CollisionWork3D) {
	let normal_x = reference.normals[face * 3];
	let normal_y = reference.normals[face * 3 + 1];
	let normal_z = reference.normals[face * 3 + 2];
	let incident_face = find_incident_face(incident, normal_x, normal_y, normal_z);
	load_face_polygon(incident, incident_face, work);
	clip_polygon_to_face(reference, face, is_flipped, speculative_distance, work);
}

//==============================================================================
/// 담아 둔 다각형을 기준 면의 옆면으로 잘라 접점 내기. (isFlipped 면 기준이 B)
//==============================================================================
pub(crate) fn clip_polygon_to_face(reference: &WorldShape3D, face: usize, is_flipped: bool, speculative_distance: f64, work: &mut CollisionWork3D) {
	let hull = &reference.hull;
	let vertices = &reference.vertices;
	let normal_x = reference.normals[face * 3];
	let normal_y = reference.normals[face * 3 + 1];
	let normal_z = reference.normals[face * 3 + 2];
	let start = hull.face_starts[face];
	let end = hull.face_starts[face + 1];
	for index in start..end {
		let vertex1 = hull.face_vertices[index] * 3;
		let vertex2 = hull.face_vertices[if index + 1 < end { index + 1 } else { start }] * 3;
		let edge_x = vertices[vertex2] - vertices[vertex1];
		let edge_y = vertices[vertex2 + 1] - vertices[vertex1 + 1];
		let edge_z = vertices[vertex2 + 2] - vertices[vertex1 + 2];
		clip_polygon(work, vertices[vertex1], vertices[vertex1 + 1], vertices[vertex1 + 2], edge_y * normal_z - edge_z * normal_y, edge_z * normal_x - edge_x * normal_z, edge_x * normal_y - edge_y * normal_x, index - start);
	}
	work.normal_x = if is_flipped {
		-normal_x
	}
	else {
		normal_x
	};
	work.normal_y = if is_flipped {
		-normal_y
	}
	else {
		normal_y
	};
	work.normal_z = if is_flipped {
		-normal_z
	}
	else {
		normal_z
	};
	push_polygon_contacts(work, normal_x, normal_y, normal_z, reference.offsets[face], is_flipped, speculative_distance);
}

//==============================================================================
/// 다각형의 점 가운데 평면에 가까운 것을 접점으로. (점은 두 겉면의 가운데에 둔다)
//==============================================================================
pub(crate) fn push_polygon_contacts(work: &mut CollisionWork3D, normal_x: f64, normal_y: f64, normal_z: f64, plane_offset: f64, is_flipped: bool, speculative_distance: f64) {
	for index in 0..work.polygon_count {
		let point_x = work.polygon[index * 4];
		let point_y = work.polygon[index * 4 + 1];
		let point_z = work.polygon[index * 4 + 2];
		let separation = normal_x * point_x + normal_y * point_y + normal_z * point_z - plane_offset;
		if separation > speculative_distance {
			continue;
		}
		let shift = -0.5 * separation;
		push_contact_point(work, point_x + shift * normal_x, point_y + shift * normal_y, point_z + shift * normal_z, separation, work.polygon[index * 4 + 3] + (if is_flipped { FLIP_IDENTIFIER } else { 0.0 }));
	}
}

//==============================================================================
/// 접점을 넷까지로 줄이기. (고른 번호를 selected 에 작은 것부터 쓰고 수를 돌려준다)
/// - 가장 깊은 점, 거기서 가장 먼 점, 셋이 이루는 넓이가 가장 큰 점, 그 삼각형 밖으로 넓이를 가장 많이 더하는 점 차례로 고른다.
///   깊이가 비슷하면 늘 같은 쪽 끝을 골라 걸음마다 점이 뒤바뀌지 않게 한다. 겹친 점은 하나만 남는다.
//==============================================================================
pub(crate) fn reduce_contact_points(points: &[f64], offset: usize, count: usize, normal_x: f64, normal_y: f64, normal_z: f64, linear_slop: f64, selected: &mut [usize]) -> usize {
	if count == 0 {
		return 0;
	}
	// 법선에 수직인 고정 방향.
	let is_upright = normal_y.abs() > 0.7;
	let side_x = if is_upright {
		0.0
	}
	else {
		normal_z
	};
	let side_y = if is_upright {
		-normal_z
	}
	else {
		0.0
	};
	let side_z = if is_upright {
		normal_y
	}
	else {
		-normal_x
	};
	let minimum_distance = 0.1 * linear_slop;

	let mut first = 0;
	let mut best_value = f64::MAX;
	for index in 0..count {
		let base = offset + index * CONTACT_POINT_STRIDE;
		let value = points[base + 3] - 0.01 * (side_x * (points[base] - points[offset]) + side_y * (points[base + 1] - points[offset + 1]) + side_z * (points[base + 2] - points[offset + 2]));
		if value < best_value {
			best_value = value;
			first = index;
		}
	}
	selected[0] = first;
	let first_base = offset + first * CONTACT_POINT_STRIDE;
	let first_x = points[first_base];
	let first_y = points[first_base + 1];
	let first_z = points[first_base + 2];

	let mut second = NO_INDEX;
	let mut best_distance = minimum_distance * minimum_distance;
	for index in 0..count {
		let base = offset + index * CONTACT_POINT_STRIDE;
		let delta_x = points[base] - first_x;
		let delta_y = points[base + 1] - first_y;
		let delta_z = points[base + 2] - first_z;
		let distance_squared = delta_x * delta_x + delta_y * delta_y + delta_z * delta_z;
		if distance_squared > best_distance {
			best_distance = distance_squared;
			second = index;
		}
	}
	if second == NO_INDEX {
		return 1;
	}
	selected[1] = second;
	let second_base = offset + second * CONTACT_POINT_STRIDE;
	let second_x = points[second_base];
	let second_y = points[second_base + 1];
	let second_z = points[second_base + 2];

	let minimum_area = minimum_distance * best_distance.sqrt();
	let mut third = NO_INDEX;
	let mut best_area = minimum_area;
	let mut is_reversed = false;
	for index in 0..count {
		let base = offset + index * CONTACT_POINT_STRIDE;
		let area = compute_signed_area(first_x, first_y, first_z, second_x, second_y, second_z, points[base], points[base + 1], points[base + 2], normal_x, normal_y, normal_z);
		if area.abs() > best_area {
			best_area = area.abs();
			third = index;
			is_reversed = area < 0.0;
		}
	}
	if third == NO_INDEX {
		sort_selected(selected, 2);
		return 2;
	}
	selected[2] = third;
	let third_base = offset + third * CONTACT_POINT_STRIDE;
	let third_x = points[third_base];
	let third_y = points[third_base + 1];
	let third_z = points[third_base + 2];

	// 삼각형의 세 변 가운데 가장 많이 밖으로 나간 점.
	let sign = if is_reversed {
		-1.0
	}
	else {
		1.0
	};
	let mut fourth = NO_INDEX;
	let mut best_outside = minimum_area;
	for index in 0..count {
		let base = offset + index * CONTACT_POINT_STRIDE;
		let point_x = points[base];
		let point_y = points[base + 1];
		let point_z = points[base + 2];
		let outside1 = -sign * compute_signed_area(first_x, first_y, first_z, second_x, second_y, second_z, point_x, point_y, point_z, normal_x, normal_y, normal_z);
		let outside2 = -sign * compute_signed_area(second_x, second_y, second_z, third_x, third_y, third_z, point_x, point_y, point_z, normal_x, normal_y, normal_z);
		let outside3 = -sign * compute_signed_area(third_x, third_y, third_z, first_x, first_y, first_z, point_x, point_y, point_z, normal_x, normal_y, normal_z);
		let outside = js_max(outside1, js_max(outside2, outside3));
		if outside > best_outside {
			best_outside = outside;
			fourth = index;
		}
	}
	if fourth == NO_INDEX {
		sort_selected(selected, 3);
		return 3;
	}
	selected[3] = fourth;
	sort_selected(selected, 4);
	4
}

//==============================================================================
/// 법선에서 본 삼각형 넓이의 두 배. (반시계면 양수)
//==============================================================================
fn compute_signed_area(a_x: f64, a_y: f64, a_z: f64, b_x: f64, b_y: f64, b_z: f64, c_x: f64, c_y: f64, c_z: f64, normal_x: f64, normal_y: f64, normal_z: f64) -> f64 {
	let edge1_x = b_x - a_x;
	let edge1_y = b_y - a_y;
	let edge1_z = b_z - a_z;
	let edge2_x = c_x - a_x;
	let edge2_y = c_y - a_y;
	let edge2_z = c_z - a_z;
	normal_x * (edge1_y * edge2_z - edge1_z * edge2_y) + normal_y * (edge1_z * edge2_x - edge1_x * edge2_z) + normal_z * (edge1_x * edge2_y - edge1_y * edge2_x)
}

//==============================================================================
/// 고른 번호를 작은 것부터 세우기. (끼워 넣기)
//==============================================================================
fn sort_selected(selected: &mut [usize], count: usize) {
	for index in 1..count {
		let value = selected[index];
		let mut slot = index;
		while slot > 0 && selected[slot - 1] > value {
			selected[slot] = selected[slot - 1];
			slot -= 1;
		}
		selected[slot] = value;
	}
}
