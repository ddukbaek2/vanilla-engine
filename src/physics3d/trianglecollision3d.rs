//==============================================================================
//! 삼각형과 볼록 모양의 부딪힘. (메시와 높이판, 안에서 쓴다, 공개 API 아님)
//! - 원본 src/physics3d/trianglecollision3d.js 와 같은 셈, 같은 차례다.
//! - 삼각형마다 볼록 모양과 맞대고, 법선이 비슷한 것끼리 매니폴드 하나로 모은다.
//! - 안쪽 모서리에 걸리지 않게: 접점 법선은 그 삼각형의 가우스 지도(면 법선, 볼록한 모서리의 두 면 법선 사이, 가장자리의 바깥쪽) 안에 있어야 한다.
//!   평평하거나 오목한 모서리로 기운 법선은 이웃 삼각형이 맡을 몫이라 버리고 면 법선으로 본다.
//! - 앞면 쪽에 중심이 있는 모양만 막는다.
//==============================================================================
use super::distance3d::{compute_distance, compute_triangle_barycentric};
use super::geometry3d::{classify_triangle_edge, HeightFieldData3D, ShapeType3D, TriangleMeshData3D, TRIANGLE_EDGE_BOUNDARY, TRIANGLE_EDGE_CONVEX, TRIANGLE_EDGE_FLAT};
use super::narrowphase3d::{clip_polygon, clip_polygon_to_face, find_incident_face, load_face_polygon, project_minimum, push_contact_point, push_edge_contact, push_polygon_contacts, reduce_contact_points, write_hull_edge, CollisionWork3D, WorldShape3D, CONTACT_POINT_STRIDE};
use crate::base::jsmath::{js_max, js_min};
use crate::physics3d::body3d::NO_INDEX;

/// 닿음 하나가 가지는 매니폴드의 한도.
pub(crate) const MAXIMUM_MANIFOLDS: usize = 8;
/// 무리 하나에 모으는 접점의 한도. (차면 넷으로 줄이고 이어서 모은다)
const MAXIMUM_CLUSTER_POINTS: usize = 64;
/// 같은 무리로 모으는 법선 기울기의 코사인. (약 2.5 도)
const CLUSTER_ALIGNMENT: f64 = 0.999;
/// 면 법선과 같다고 보는 기울기의 코사인.
const FACE_ALIGNMENT: f64 = 0.9995;
/// 법선이 모서리 쪽으로 기울었다고 보는 문턱.
const TILT_TOLERANCE: f64 = 0.0001;
/// 삼각형마다 접점 번호에 곱하는 수.
const TRIANGLE_IDENTIFIER_SCALE: f64 = 2048.0;

//==============================================================================
/// 월드로 옮긴 삼각형 하나.
//==============================================================================
#[derive(Clone, Debug)]
pub(crate) struct TriangleWork3D {
	pub(crate) vertices: [f64; 9],
	pub(crate) normal_x: f64,
	pub(crate) normal_y: f64,
	pub(crate) normal_z: f64,
	pub(crate) plane_offset: f64,
	/// 변마다 면 위의 바깥 방향. (단위)
	pub(crate) outwards: [f64; 9],
	pub(crate) edge_kinds: [u8; 3],
	/// 변 건너 이웃의 법선.
	neighbor_normals: [f64; 9],
	pub(crate) barycentric: [f64; 3],
	/// 삼각형 번호.
	identifier: usize,
	scratch: [f64; 9],
	pub(crate) scratch_neighbor: [f64; 9],
	pub(crate) scratch_normal: [f64; 3],
	// 모은 매니폴드.
	pub(crate) cluster_count: usize,
	pub(crate) cluster_normals: [f64; MAXIMUM_MANIFOLDS * 3],
	pub(crate) cluster_point_counts: [usize; MAXIMUM_MANIFOLDS],
	pub(crate) cluster_points: Vec<f64>,
	/// 찾은 삼각형 번호.
	pub(crate) triangle_list: Vec<usize>,
	stack: Vec<usize>,
}

impl TriangleWork3D {
	//==============================================================================
	/// 생성.
	//==============================================================================
	pub(crate) fn new() -> TriangleWork3D {
		TriangleWork3D {
			vertices: [0.0; 9],
			normal_x: 0.0,
			normal_y: 1.0,
			normal_z: 0.0,
			plane_offset: 0.0,
			outwards: [0.0; 9],
			edge_kinds: [0; 3],
			neighbor_normals: [0.0; 9],
			barycentric: [0.0; 3],
			identifier: 0,
			scratch: [0.0; 9],
			scratch_neighbor: [0.0; 9],
			scratch_normal: [0.0; 3],
			cluster_count: 0,
			cluster_normals: [0.0; MAXIMUM_MANIFOLDS * 3],
			cluster_point_counts: [0; MAXIMUM_MANIFOLDS],
			cluster_points: vec![0.0; MAXIMUM_MANIFOLDS * MAXIMUM_CLUSTER_POINTS * CONTACT_POINT_STRIDE],
			triangle_list: Vec::new(),
			stack: Vec::new(),
		}
	}
}

//==============================================================================
/// 메시의 삼각형을 월드로 옮기기.
//==============================================================================
pub(crate) fn load_mesh_triangle(triangle: &mut TriangleWork3D, mesh: &TriangleMeshData3D, index: usize, position_x: f64, position_y: f64, position_z: f64, matrix: &[f64]) {
	for corner in 0..3 {
		let vertex = mesh.triangle_vertices[index * 3 + corner] * 3;
		let x = mesh.vertices[vertex];
		let y = mesh.vertices[vertex + 1];
		let z = mesh.vertices[vertex + 2];
		triangle.vertices[corner * 3] = matrix[0] * x + matrix[1] * y + matrix[2] * z + position_x;
		triangle.vertices[corner * 3 + 1] = matrix[3] * x + matrix[4] * y + matrix[5] * z + position_y;
		triangle.vertices[corner * 3 + 2] = matrix[6] * x + matrix[7] * y + matrix[8] * z + position_z;
		triangle.edge_kinds[corner] = mesh.edge_kinds[index * 3 + corner];
		let neighbor_x = mesh.neighbor_normals[index * 9 + corner * 3];
		let neighbor_y = mesh.neighbor_normals[index * 9 + corner * 3 + 1];
		let neighbor_z = mesh.neighbor_normals[index * 9 + corner * 3 + 2];
		triangle.neighbor_normals[corner * 3] = matrix[0] * neighbor_x + matrix[1] * neighbor_y + matrix[2] * neighbor_z;
		triangle.neighbor_normals[corner * 3 + 1] = matrix[3] * neighbor_x + matrix[4] * neighbor_y + matrix[5] * neighbor_z;
		triangle.neighbor_normals[corner * 3 + 2] = matrix[6] * neighbor_x + matrix[7] * neighbor_y + matrix[8] * neighbor_z;
	}
	let normal_x = mesh.normals[index * 3];
	let normal_y = mesh.normals[index * 3 + 1];
	let normal_z = mesh.normals[index * 3 + 2];
	triangle.normal_x = matrix[0] * normal_x + matrix[1] * normal_y + matrix[2] * normal_z;
	triangle.normal_y = matrix[3] * normal_x + matrix[4] * normal_y + matrix[5] * normal_z;
	triangle.normal_z = matrix[6] * normal_x + matrix[7] * normal_y + matrix[8] * normal_z;
	triangle.identifier = index;
	finish_triangle(triangle);
}

//==============================================================================
/// 높이판 점의 몸 기준 자리 쓰기.
//==============================================================================
fn write_height_field_point(field: &HeightFieldData3D, column: usize, row: usize, target: &mut [f64], offset: usize) {
	target[offset] = column as f64 * field.cell_width;
	target[offset + 1] = field.heights[row * field.column_count + column];
	target[offset + 2] = row as f64 * field.cell_depth;
}

//==============================================================================
/// 높이판 삼각형의 세 점 쓰기. (칸마다 둘, 짝수는 대각선 아래, 홀수는 위)
//==============================================================================
pub(crate) fn write_height_field_triangle(field: &HeightFieldData3D, index: usize, target: &mut [f64]) {
	let cell = index / 2;
	let cell_column_count = field.column_count - 1;
	let row = cell / cell_column_count;
	let column = cell - row * cell_column_count;
	write_height_field_point(field, column, row, target, 0);
	if index % 2 == 0 {
		write_height_field_point(field, column, row + 1, target, 3);
		write_height_field_point(field, column + 1, row + 1, target, 6);
	}
	else {
		write_height_field_point(field, column + 1, row + 1, target, 3);
		write_height_field_point(field, column + 1, row, target, 6);
	}
}

//==============================================================================
/// 높이판 삼각형의 변 건너 이웃 번호. (없으면 -1)
//==============================================================================
fn find_height_field_neighbor(field: &HeightFieldData3D, index: usize, side: usize) -> usize {
	let cell = index / 2;
	let cell_column_count = field.column_count - 1;
	let cell_row_count = field.row_count - 1;
	let row = cell / cell_column_count;
	let column = cell - row * cell_column_count;
	if index % 2 == 0 {
		if side == 0 {
			return if column > 0 { index - 1 } else { NO_INDEX };
		}
		if side == 1 {
			return if row + 1 < cell_row_count { index + cell_column_count * 2 + 1 } else { NO_INDEX };
		}
		return index + 1;
	}
	if side == 0 {
		return index - 1;
	}
	if side == 1 {
		return if column + 1 < cell_column_count { index + 1 } else { NO_INDEX };
	}
	if row > 0 {
		index - cell_column_count * 2 - 1
	}
	else {
		NO_INDEX
	}
}

//==============================================================================
/// 높이판의 삼각형을 월드로 옮기기. (이웃의 법선은 그 자리에서 셈한다)
//==============================================================================
pub(crate) fn load_height_field_triangle(triangle: &mut TriangleWork3D, field: &HeightFieldData3D, index: usize, position_x: f64, position_y: f64, position_z: f64, matrix: &[f64]) {
	write_height_field_triangle(field, index, &mut triangle.scratch);
	write_triangle_normal(&triangle.scratch, &mut triangle.scratch_normal);
	let normal_x = triangle.scratch_normal[0];
	let normal_y = triangle.scratch_normal[1];
	let normal_z = triangle.scratch_normal[2];
	for corner in 0..3 {
		let x = triangle.scratch[corner * 3];
		let y = triangle.scratch[corner * 3 + 1];
		let z = triangle.scratch[corner * 3 + 2];
		triangle.vertices[corner * 3] = matrix[0] * x + matrix[1] * y + matrix[2] * z + position_x;
		triangle.vertices[corner * 3 + 1] = matrix[3] * x + matrix[4] * y + matrix[5] * z + position_y;
		triangle.vertices[corner * 3 + 2] = matrix[6] * x + matrix[7] * y + matrix[8] * z + position_z;
	}
	for side in 0..3 {
		let neighbor = find_height_field_neighbor(field, index, side);
		if neighbor == NO_INDEX || field.is_hole(neighbor / 2) {
			triangle.edge_kinds[side] = TRIANGLE_EDGE_BOUNDARY;
			continue;
		}
		write_height_field_triangle(field, neighbor, &mut triangle.scratch_neighbor);
		write_triangle_normal(&triangle.scratch_neighbor, &mut triangle.scratch_normal);
		// 변의 점에서 이웃 삼각형의 가운데까지로 볼록과 오목을 가른다.
		let offset_x = (triangle.scratch_neighbor[0] + triangle.scratch_neighbor[3] + triangle.scratch_neighbor[6]) / 3.0 - triangle.scratch[side * 3];
		let offset_y = (triangle.scratch_neighbor[1] + triangle.scratch_neighbor[4] + triangle.scratch_neighbor[7]) / 3.0 - triangle.scratch[side * 3 + 1];
		let offset_z = (triangle.scratch_neighbor[2] + triangle.scratch_neighbor[5] + triangle.scratch_neighbor[8]) / 3.0 - triangle.scratch[side * 3 + 2];
		triangle.edge_kinds[side] = classify_triangle_edge(normal_x, normal_y, normal_z, triangle.scratch_normal[0], triangle.scratch_normal[1], triangle.scratch_normal[2], offset_x, offset_y, offset_z);
		triangle.neighbor_normals[side * 3] = matrix[0] * triangle.scratch_normal[0] + matrix[1] * triangle.scratch_normal[1] + matrix[2] * triangle.scratch_normal[2];
		triangle.neighbor_normals[side * 3 + 1] = matrix[3] * triangle.scratch_normal[0] + matrix[4] * triangle.scratch_normal[1] + matrix[5] * triangle.scratch_normal[2];
		triangle.neighbor_normals[side * 3 + 2] = matrix[6] * triangle.scratch_normal[0] + matrix[7] * triangle.scratch_normal[1] + matrix[8] * triangle.scratch_normal[2];
	}
	triangle.normal_x = matrix[0] * normal_x + matrix[1] * normal_y + matrix[2] * normal_z;
	triangle.normal_y = matrix[3] * normal_x + matrix[4] * normal_y + matrix[5] * normal_z;
	triangle.normal_z = matrix[6] * normal_x + matrix[7] * normal_y + matrix[8] * normal_z;
	triangle.identifier = index;
	finish_triangle(triangle);
}

//==============================================================================
/// 세 점의 단위 법선 쓰기.
//==============================================================================
pub(crate) fn write_triangle_normal(vertices: &[f64], target: &mut [f64]) {
	let edge1_x = vertices[3] - vertices[0];
	let edge1_y = vertices[4] - vertices[1];
	let edge1_z = vertices[5] - vertices[2];
	let edge2_x = vertices[6] - vertices[0];
	let edge2_y = vertices[7] - vertices[1];
	let edge2_z = vertices[8] - vertices[2];
	let normal_x = edge1_y * edge2_z - edge1_z * edge2_y;
	let normal_y = edge1_z * edge2_x - edge1_x * edge2_z;
	let normal_z = edge1_x * edge2_y - edge1_y * edge2_x;
	let length = (normal_x * normal_x + normal_y * normal_y + normal_z * normal_z).sqrt();
	let scale = if length > 0.0 {
		1.0 / length
	}
	else {
		0.0
	};
	target[0] = normal_x * scale;
	target[1] = normal_y * scale;
	target[2] = normal_z * scale;
}

//==============================================================================
/// 월드 점과 법선이 채워진 삼각형의 평면과 변의 바깥 방향 셈하기.
//==============================================================================
fn finish_triangle(triangle: &mut TriangleWork3D) {
	triangle.plane_offset = triangle.normal_x * triangle.vertices[0] + triangle.normal_y * triangle.vertices[1] + triangle.normal_z * triangle.vertices[2];
	for side in 0..3 {
		let next = (side + 1) % 3;
		let edge_x = triangle.vertices[next * 3] - triangle.vertices[side * 3];
		let edge_y = triangle.vertices[next * 3 + 1] - triangle.vertices[side * 3 + 1];
		let edge_z = triangle.vertices[next * 3 + 2] - triangle.vertices[side * 3 + 2];
		let outward_x = edge_y * triangle.normal_z - edge_z * triangle.normal_y;
		let outward_y = edge_z * triangle.normal_x - edge_x * triangle.normal_z;
		let outward_z = edge_x * triangle.normal_y - edge_y * triangle.normal_x;
		let length = (outward_x * outward_x + outward_y * outward_y + outward_z * outward_z).sqrt();
		let scale = if length > 0.0 {
			1.0 / length
		}
		else {
			0.0
		};
		triangle.outwards[side * 3] = outward_x * scale;
		triangle.outwards[side * 3 + 1] = outward_y * scale;
		triangle.outwards[side * 3 + 2] = outward_z * scale;
	}
}

//==============================================================================
/// 삼각형 뒤집기. (두 쪽 다 막는 메시에서 뒤쪽에 있는 모양과 만날 때)
//==============================================================================
fn flip_triangle(triangle: &mut TriangleWork3D) {
	for axis in 0..3 {
		let swapped = triangle.vertices[3 + axis];
		triangle.vertices[3 + axis] = triangle.vertices[6 + axis];
		triangle.vertices[6 + axis] = swapped;
		// 변 0 과 2 가 바뀐다. (점 0 1 2 -> 0 2 1)
		let swapped_normal = triangle.neighbor_normals[axis];
		triangle.neighbor_normals[axis] = -triangle.neighbor_normals[6 + axis];
		triangle.neighbor_normals[6 + axis] = -swapped_normal;
		triangle.neighbor_normals[3 + axis] = -triangle.neighbor_normals[3 + axis];
	}
	let first_kind = flip_edge_kind(triangle, 2);
	let second_kind = flip_edge_kind(triangle, 1);
	let third_kind = flip_edge_kind(triangle, 0);
	triangle.normal_x = -triangle.normal_x;
	triangle.normal_y = -triangle.normal_y;
	triangle.normal_z = -triangle.normal_z;
	triangle.edge_kinds[0] = first_kind;
	triangle.edge_kinds[1] = second_kind;
	triangle.edge_kinds[2] = third_kind;
	finish_triangle(triangle);
}

//==============================================================================
/// 뒤에서 본 변의 종류. (볼록과 오목이 바뀐다, 평평한 것은 그대로)
//==============================================================================
fn flip_edge_kind(triangle: &TriangleWork3D, side: usize) -> u8 {
	let kind = triangle.edge_kinds[side];
	if kind == TRIANGLE_EDGE_BOUNDARY {
		return TRIANGLE_EDGE_BOUNDARY;
	}
	if kind == TRIANGLE_EDGE_CONVEX {
		return TRIANGLE_EDGE_FLAT;
	}
	// 평평한 것과 오목한 것은 이웃 법선이 나란한지로 가른다.
	let slot = (2 - side) * 3;
	let alignment = -(triangle.neighbor_normals[slot] * triangle.normal_x + triangle.neighbor_normals[slot + 1] * triangle.normal_y + triangle.neighbor_normals[slot + 2] * triangle.normal_z);
	if alignment > 0.999998 {
		TRIANGLE_EDGE_FLAT
	}
	else {
		TRIANGLE_EDGE_CONVEX
	}
}

//==============================================================================
/// 면 법선에서 기운 접점 법선이 이 삼각형의 몫인지. (삼각형에서 모양으로 가는 단위 법선, 면 법선과 거의 같으면 면으로 다루라고 거짓)
//==============================================================================
pub(crate) fn is_triangle_normal_allowed(triangle: &TriangleWork3D, normal_x: f64, normal_y: f64, normal_z: f64) -> bool {
	let alignment = normal_x * triangle.normal_x + normal_y * triangle.normal_y + normal_z * triangle.normal_z;
	if alignment > FACE_ALIGNMENT {
		return false;
	}
	// 법선이 면 위로 기운 방향에서 가장 먼 꼭짓점과, 그 꼭짓점의 두 변.
	let tilt_x = normal_x - alignment * triangle.normal_x;
	let tilt_y = normal_y - alignment * triangle.normal_y;
	let tilt_z = normal_z - alignment * triangle.normal_z;
	let mut corner = 0;
	let mut best_value = -f64::MAX;
	for index in 0..3 {
		let value = tilt_x * triangle.vertices[index * 3] + tilt_y * triangle.vertices[index * 3 + 1] + tilt_z * triangle.vertices[index * 3 + 2];
		if value > best_value {
			best_value = value;
			corner = index;
		}
	}
	let side1 = corner;
	let side2 = (corner + 2) % 3;
	// tilt 를 두 변의 바깥 방향으로 나눈 몫.
	let cosine = triangle.outwards[side1 * 3] * triangle.outwards[side2 * 3] + triangle.outwards[side1 * 3 + 1] * triangle.outwards[side2 * 3 + 1] + triangle.outwards[side1 * 3 + 2] * triangle.outwards[side2 * 3 + 2];
	let along1 = tilt_x * triangle.outwards[side1 * 3] + tilt_y * triangle.outwards[side1 * 3 + 1] + tilt_z * triangle.outwards[side1 * 3 + 2];
	let along2 = tilt_x * triangle.outwards[side2 * 3] + tilt_y * triangle.outwards[side2 * 3 + 1] + tilt_z * triangle.outwards[side2 * 3 + 2];
	let determinant = 1.0 - cosine * cosine;
	if !(determinant > 0.0) {
		return false;
	}
	let weight1 = (along1 - cosine * along2) / determinant;
	let weight2 = (along2 - cosine * along1) / determinant;
	if weight1 > TILT_TOLERANCE && !is_tilt_allowed(triangle, side1, normal_x, normal_y, normal_z) {
		return false;
	}
	if weight2 > TILT_TOLERANCE && !is_tilt_allowed(triangle, side2, normal_x, normal_y, normal_z) {
		return false;
	}
	true
}

//==============================================================================
/// 법선이 그 변 쪽으로 기울어도 되는지. (가장자리면 되고, 볼록하면 이웃 법선을 넘지 않을 때만)
//==============================================================================
fn is_tilt_allowed(triangle: &TriangleWork3D, side: usize, normal_x: f64, normal_y: f64, normal_z: f64) -> bool {
	let kind = triangle.edge_kinds[side];
	if kind == TRIANGLE_EDGE_BOUNDARY {
		return normal_x * triangle.normal_x + normal_y * triangle.normal_y + normal_z * triangle.normal_z > -0.01;
	}
	if kind == TRIANGLE_EDGE_FLAT {
		return false;
	}
	// 이웃 면 위에서 이 변의 바깥 방향. (이웃은 변을 거꾸로 돈다)
	let next = (side + 1) % 3;
	let edge_x = triangle.vertices[side * 3] - triangle.vertices[next * 3];
	let edge_y = triangle.vertices[side * 3 + 1] - triangle.vertices[next * 3 + 1];
	let edge_z = triangle.vertices[side * 3 + 2] - triangle.vertices[next * 3 + 2];
	let neighbor_x = triangle.neighbor_normals[side * 3];
	let neighbor_y = triangle.neighbor_normals[side * 3 + 1];
	let neighbor_z = triangle.neighbor_normals[side * 3 + 2];
	let outward_x = edge_y * neighbor_z - edge_z * neighbor_y;
	let outward_y = edge_z * neighbor_x - edge_x * neighbor_z;
	let outward_z = edge_x * neighbor_y - edge_y * neighbor_x;
	let length = (outward_x * outward_x + outward_y * outward_y + outward_z * outward_z).sqrt();
	normal_x * outward_x + normal_y * outward_y + normal_z * outward_z >= -0.001 * length
}

//==============================================================================
/// 월드로 옮긴 삼각형과 볼록 모양의 접점 짓기. (답은 work 의 법선과 접점들)
//==============================================================================
pub(crate) fn collide_triangle(triangle: &mut TriangleWork3D, is_double_sided: bool, shape: &WorldShape3D, speculative_distance: f64, linear_slop: f64, work: &mut CollisionWork3D) {
	work.point_count = 0;
	let height = triangle.normal_x * shape.center_x + triangle.normal_y * shape.center_y + triangle.normal_z * shape.center_z - triangle.plane_offset;
	if height < 0.0 {
		if !is_double_sided {
			return;
		}
		flip_triangle(triangle);
	}
	if shape.shape_type == ShapeType3D::Sphere {
		collide_triangle_and_sphere(triangle, shape, speculative_distance, work);
		return;
	}
	if shape.shape_type == ShapeType3D::Capsule {
		collide_triangle_and_capsule(triangle, shape, speculative_distance, linear_slop, work);
		return;
	}
	collide_triangle_and_hull(triangle, shape, speculative_distance, linear_slop, work);
}

//==============================================================================
/// 삼각형과 공.
//==============================================================================
fn collide_triangle_and_sphere(triangle: &mut TriangleWork3D, shape: &WorldShape3D, speculative_distance: f64, work: &mut CollisionWork3D) {
	let center_x = shape.vertices[0];
	let center_y = shape.vertices[1];
	let center_z = shape.vertices[2];
	let radius = shape.radius;
	let plane_distance = triangle.normal_x * center_x + triangle.normal_y * center_y + triangle.normal_z * center_z - triangle.plane_offset;
	if plane_distance > radius + speculative_distance {
		return;
	}
	compute_triangle_barycentric(triangle.vertices[0] - center_x, triangle.vertices[1] - center_y, triangle.vertices[2] - center_z, triangle.vertices[3] - center_x, triangle.vertices[4] - center_y, triangle.vertices[5] - center_z, triangle.vertices[6] - center_x, triangle.vertices[7] - center_y, triangle.vertices[8] - center_z, &mut triangle.barycentric);
	let closest_x = triangle.barycentric[0] * triangle.vertices[0] + triangle.barycentric[1] * triangle.vertices[3] + triangle.barycentric[2] * triangle.vertices[6];
	let closest_y = triangle.barycentric[0] * triangle.vertices[1] + triangle.barycentric[1] * triangle.vertices[4] + triangle.barycentric[2] * triangle.vertices[7];
	let closest_z = triangle.barycentric[0] * triangle.vertices[2] + triangle.barycentric[1] * triangle.vertices[5] + triangle.barycentric[2] * triangle.vertices[8];
	let delta_x = center_x - closest_x;
	let delta_y = center_y - closest_y;
	let delta_z = center_z - closest_z;
	let distance = (delta_x * delta_x + delta_y * delta_y + delta_z * delta_z).sqrt();
	if distance > radius + speculative_distance {
		return;
	}
	let mut normal_x = triangle.normal_x;
	let mut normal_y = triangle.normal_y;
	let mut normal_z = triangle.normal_z;
	let mut separation = plane_distance - radius;
	// 모서리나 꼭짓점이 가장 가까우면 그쪽으로 기운 법선이다.
	if distance > 1e-9 {
		let edge_x = delta_x / distance;
		let edge_y = delta_y / distance;
		let edge_z = delta_z / distance;
		if edge_x * normal_x + edge_y * normal_y + edge_z * normal_z <= FACE_ALIGNMENT {
			let is_allowed = is_triangle_normal_allowed(triangle, edge_x, edge_y, edge_z);
			if !is_allowed {
				return;
			}
			normal_x = edge_x;
			normal_y = edge_y;
			normal_z = edge_z;
			separation = distance - radius;
		}
	}
	work.normal_x = normal_x;
	work.normal_y = normal_y;
	work.normal_z = normal_z;
	let offset = -(radius + 0.5 * separation);
	push_contact_point(work, center_x + offset * normal_x, center_y + offset * normal_y, center_z + offset * normal_z, separation, 0.0);
}

//==============================================================================
/// 캡슐의 선분을 삼각형의 옆면으로 잘라 면 법선의 접점 내기. (구간이 없으면 내지 않는다)
//==============================================================================
fn clip_capsule_to_triangle(triangle: &TriangleWork3D, shape: &WorldShape3D, speculative_distance: f64, work: &mut CollisionWork3D) -> bool {
	let point1_x = shape.vertices[0];
	let point1_y = shape.vertices[1];
	let point1_z = shape.vertices[2];
	let direction_x = shape.vertices[3] - point1_x;
	let direction_y = shape.vertices[4] - point1_y;
	let direction_z = shape.vertices[5] - point1_z;
	let mut low = 0.0;
	let mut high = 1.0;
	for side in 0..3 {
		let outward_x = triangle.outwards[side * 3];
		let outward_y = triangle.outwards[side * 3 + 1];
		let outward_z = triangle.outwards[side * 3 + 2];
		let distance = outward_x * (point1_x - triangle.vertices[side * 3]) + outward_y * (point1_y - triangle.vertices[side * 3 + 1]) + outward_z * (point1_z - triangle.vertices[side * 3 + 2]);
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
	let normal_x = triangle.normal_x;
	let normal_y = triangle.normal_y;
	let normal_z = triangle.normal_z;
	work.normal_x = normal_x;
	work.normal_y = normal_y;
	work.normal_z = normal_z;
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
		let distance = normal_x * point_x + normal_y * point_y + normal_z * point_z - triangle.plane_offset;
		let separation = distance - shape.radius;
		if separation <= speculative_distance {
			let shift = 0.5 * separation - distance;
			push_contact_point(work, point_x + shift * normal_x, point_y + shift * normal_y, point_z + shift * normal_z, separation, 1.0 + index as f64);
		}
	}
	work.point_count > 0
}

//==============================================================================
/// 삼각형과 캡슐.
//==============================================================================
fn collide_triangle_and_capsule(triangle: &TriangleWork3D, shape: &WorldShape3D, speculative_distance: f64, linear_slop: f64, work: &mut CollisionWork3D) {
	let radius = shape.radius;
	let plane_distance = project_minimum(shape, triangle.normal_x, triangle.normal_y, triangle.normal_z) - triangle.plane_offset;
	if plane_distance > radius + speculative_distance {
		return;
	}
	compute_distance(&triangle.vertices, 3, &shape.vertices, 2, 0.0, 0.0, 0.0, &mut work.distance);
	if work.distance.distance > radius + speculative_distance {
		return;
	}
	if work.distance.distance > 0.01 * linear_slop {
		let normal_x = work.distance.normal_x;
		let normal_y = work.distance.normal_y;
		let normal_z = work.distance.normal_z;
		let alignment = normal_x * triangle.normal_x + normal_y * triangle.normal_y + normal_z * triangle.normal_z;
		if alignment <= FACE_ALIGNMENT {
			let is_allowed = is_triangle_normal_allowed(triangle, normal_x, normal_y, normal_z);
			if is_allowed {
				work.normal_x = normal_x;
				work.normal_y = normal_y;
				work.normal_z = normal_z;
				let separation = work.distance.distance - radius;
				let offset = 0.5 * separation;
				push_contact_point(work, work.distance.point_ax + offset * normal_x, work.distance.point_ay + offset * normal_y, work.distance.point_az + offset * normal_z, separation, 0.0);
				return;
			}
		}
	}
	clip_capsule_to_triangle(triangle, shape, speculative_distance, work);
}

//==============================================================================
/// 삼각형과 상자, 다면체. (면 법선을 먼저, 상대의 면과 모서리는 이 삼각형의 몫일 때만)
//==============================================================================
fn collide_triangle_and_hull(triangle: &TriangleWork3D, shape: &WorldShape3D, speculative_distance: f64, linear_slop: f64, work: &mut CollisionWork3D) {
	let normals = &shape.normals;
	let hull = &shape.hull;
	let triangle_separation = project_minimum(shape, triangle.normal_x, triangle.normal_y, triangle.normal_z) - triangle.plane_offset;
	if triangle_separation > speculative_distance {
		return;
	}
	let mut best_face = 0;
	let mut face_separation = -f64::MAX;
	for face in 0..hull.face_count {
		let normal_x = normals[face * 3];
		let normal_y = normals[face * 3 + 1];
		let normal_z = normals[face * 3 + 2];
		let value1 = normal_x * triangle.vertices[0] + normal_y * triangle.vertices[1] + normal_z * triangle.vertices[2];
		let value2 = normal_x * triangle.vertices[3] + normal_y * triangle.vertices[4] + normal_z * triangle.vertices[5];
		let value3 = normal_x * triangle.vertices[6] + normal_y * triangle.vertices[7] + normal_z * triangle.vertices[8];
		let mut minimum = if value1 < value2 {
			value1
		}
		else {
			value2
		};
		if value3 < minimum {
			minimum = value3;
		}
		let separation = minimum - shape.offsets[face];
		if separation > speculative_distance {
			return;
		}
		if separation > face_separation {
			face_separation = separation;
			best_face = face;
		}
	}

	// 걸릴 수 있는 변과 상대 모서리의 짝.
	let mut edge_separation = -f64::MAX;
	let mut best_side = NO_INDEX;
	let mut best_edge = NO_INDEX;
	let mut edge_normal_x = 0.0;
	let mut edge_normal_y = 0.0;
	let mut edge_normal_z = 0.0;
	for side in 0..3 {
		if triangle.edge_kinds[side] == TRIANGLE_EDGE_FLAT {
			continue;
		}
		let next = (side + 1) % 3;
		let direction_x = triangle.vertices[next * 3] - triangle.vertices[side * 3];
		let direction_y = triangle.vertices[next * 3 + 1] - triangle.vertices[side * 3 + 1];
		let direction_z = triangle.vertices[next * 3 + 2] - triangle.vertices[side * 3 + 2];
		for edge in 0..hull.edge_count {
			let face1 = hull.edge_faces[edge * 2] * 3;
			let face2 = hull.edge_faces[edge * 2 + 1] * 3;
			let side1 = normals[face1] * direction_x + normals[face1 + 1] * direction_y + normals[face1 + 2] * direction_z;
			let side2 = normals[face2] * direction_x + normals[face2 + 1] * direction_y + normals[face2 + 2] * direction_z;
			if side1 * side2 >= 0.0 {
				continue;
			}
			// 상대의 두 면 법선 사이에서 이 변에 수직인 방향을 뒤집은 것. (삼각형에서 상대로)
			let weight1 = side2.abs();
			let weight2 = side1.abs();
			let axis_x = -(weight1 * normals[face1] + weight2 * normals[face2]);
			let axis_y = -(weight1 * normals[face1 + 1] + weight2 * normals[face2 + 1]);
			let axis_z = -(weight1 * normals[face1 + 2] + weight2 * normals[face2 + 2]);
			if axis_x * triangle.outwards[side * 3] + axis_y * triangle.outwards[side * 3 + 1] + axis_z * triangle.outwards[side * 3 + 2] <= 0.0 {
				continue;
			}
			let length = (axis_x * axis_x + axis_y * axis_y + axis_z * axis_z).sqrt();
			if !(length > 0.0) {
				continue;
			}
			let vertex = hull.edge_vertices[edge * 2] * 3;
			let separation = (axis_x * (shape.vertices[vertex] - triangle.vertices[side * 3]) + axis_y * (shape.vertices[vertex + 1] - triangle.vertices[side * 3 + 1]) + axis_z * (shape.vertices[vertex + 2] - triangle.vertices[side * 3 + 2])) / length;
			if separation > speculative_distance {
				return;
			}
			if separation > edge_separation {
				edge_separation = separation;
				best_side = side;
				best_edge = edge;
				edge_normal_x = axis_x / length;
				edge_normal_y = axis_y / length;
				edge_normal_z = axis_z / length;
			}
		}
	}

	let tolerance = 0.1 * linear_slop;
	let is_face_usable = face_separation > triangle_separation + tolerance && is_triangle_normal_allowed(triangle, -normals[best_face * 3], -normals[best_face * 3 + 1], -normals[best_face * 3 + 2]);
	let compared = if is_face_usable {
		face_separation
	}
	else {
		triangle_separation
	};
	if best_side != NO_INDEX && edge_separation > compared + tolerance && is_triangle_normal_allowed(triangle, edge_normal_x, edge_normal_y, edge_normal_z) {
		let next = (best_side + 1) % 3;
		write_hull_edge(shape, best_edge, &mut work.edge_lines, 6);
		work.normal_x = edge_normal_x;
		work.normal_y = edge_normal_y;
		work.normal_z = edge_normal_z;
		push_edge_contact(
			triangle.vertices[best_side * 3], triangle.vertices[best_side * 3 + 1], triangle.vertices[best_side * 3 + 2],
			triangle.vertices[next * 3] - triangle.vertices[best_side * 3], triangle.vertices[next * 3 + 1] - triangle.vertices[best_side * 3 + 1], triangle.vertices[next * 3 + 2] - triangle.vertices[best_side * 3 + 2],
			work.edge_lines[6], work.edge_lines[7], work.edge_lines[8], work.edge_lines[9], work.edge_lines[10], work.edge_lines[11], edge_separation, 0.0, work
		);
		return;
	}
	if is_face_usable {
		for corner in 0..3 {
			work.polygon[corner * 4] = triangle.vertices[corner * 3];
			work.polygon[corner * 4 + 1] = triangle.vertices[corner * 3 + 1];
			work.polygon[corner * 4 + 2] = triangle.vertices[corner * 3 + 2];
			work.polygon[corner * 4 + 3] = corner as f64;
		}
		work.polygon_count = 3;
		clip_polygon_to_face(shape, best_face, true, speculative_distance, work);
		return;
	}
	let incident_face = find_incident_face(shape, triangle.normal_x, triangle.normal_y, triangle.normal_z);
	load_face_polygon(shape, incident_face, work);
	for side in 0..3 {
		clip_polygon(work, triangle.vertices[side * 3], triangle.vertices[side * 3 + 1], triangle.vertices[side * 3 + 2], triangle.outwards[side * 3], triangle.outwards[side * 3 + 1], triangle.outwards[side * 3 + 2], side);
	}
	work.normal_x = triangle.normal_x;
	work.normal_y = triangle.normal_y;
	work.normal_z = triangle.normal_z;
	push_polygon_contacts(work, triangle.normal_x, triangle.normal_y, triangle.normal_z, triangle.plane_offset, false, speculative_distance);
}

//==============================================================================
/// 방금 지은 접점을 법선이 비슷한 무리에 넣기. (없으면 새 무리, 무리가 다 찼으면 가장 비슷한 무리)
//==============================================================================
pub(crate) fn append_to_cluster(triangle: &mut TriangleWork3D, linear_slop: f64, work: &mut CollisionWork3D) {
	if work.point_count == 0 {
		return;
	}
	let mut cluster = NO_INDEX;
	let mut best_alignment = -2.0;
	for index in 0..triangle.cluster_count {
		let alignment = triangle.cluster_normals[index * 3] * work.normal_x + triangle.cluster_normals[index * 3 + 1] * work.normal_y + triangle.cluster_normals[index * 3 + 2] * work.normal_z;
		if alignment > best_alignment {
			best_alignment = alignment;
			cluster = index;
		}
	}
	if best_alignment < CLUSTER_ALIGNMENT && triangle.cluster_count < MAXIMUM_MANIFOLDS {
		cluster = triangle.cluster_count;
		triangle.cluster_count += 1;
		triangle.cluster_point_counts[cluster] = 0;
		triangle.cluster_normals[cluster * 3] = work.normal_x;
		triangle.cluster_normals[cluster * 3 + 1] = work.normal_y;
		triangle.cluster_normals[cluster * 3 + 2] = work.normal_z;
	}
	let cluster_base = cluster * MAXIMUM_CLUSTER_POINTS * CONTACT_POINT_STRIDE;
	for index in 0..work.point_count {
		if triangle.cluster_point_counts[cluster] >= MAXIMUM_CLUSTER_POINTS {
			compact_cluster(triangle, cluster, linear_slop, work);
		}
		let target = cluster_base + triangle.cluster_point_counts[cluster] * CONTACT_POINT_STRIDE;
		let source = index * CONTACT_POINT_STRIDE;
		for slot in 0..4 {
			triangle.cluster_points[target + slot] = work.points[source + slot];
		}
		triangle.cluster_points[target + 4] = work.points[source + 4] + triangle.identifier as f64 * TRIANGLE_IDENTIFIER_SCALE;
		triangle.cluster_point_counts[cluster] += 1;
	}
}

//==============================================================================
/// 무리의 접점을 넷까지로 줄여 앞으로 모으기.
//==============================================================================
pub(crate) fn compact_cluster(triangle: &mut TriangleWork3D, cluster: usize, linear_slop: f64, work: &mut CollisionWork3D) {
	let base = cluster * MAXIMUM_CLUSTER_POINTS * CONTACT_POINT_STRIDE;
	let count = reduce_contact_points(&triangle.cluster_points, base, triangle.cluster_point_counts[cluster], triangle.cluster_normals[cluster * 3], triangle.cluster_normals[cluster * 3 + 1], triangle.cluster_normals[cluster * 3 + 2], linear_slop, &mut work.selected);
	for index in 0..count {
		let source = base + work.selected[index] * CONTACT_POINT_STRIDE;
		let target = base + index * CONTACT_POINT_STRIDE;
		for slot in 0..CONTACT_POINT_STRIDE {
			triangle.cluster_points[target + slot] = triangle.cluster_points[source + slot];
		}
	}
	triangle.cluster_point_counts[cluster] = count;
}

//==============================================================================
/// 무리의 첫 접점 칸. (compactCluster 뒤 매니폴드로 옮길 때)
//==============================================================================
pub(crate) fn get_cluster_base(cluster: usize) -> usize {
	cluster * MAXIMUM_CLUSTER_POINTS * CONTACT_POINT_STRIDE
}

//==============================================================================
/// 몸 기준 상자와 겹치는 메시 삼각형 찾기. (번호를 triangleList 에 나무 차례로 넣는다)
//==============================================================================
pub(crate) fn query_mesh_triangles(triangle: &mut TriangleWork3D, mesh: &TriangleMeshData3D, min_x: f64, min_y: f64, min_z: f64, max_x: f64, max_y: f64, max_z: f64) {
	let bounds = &mesh.node_bounds;
	let vertices = &mesh.vertices;
	triangle.triangle_list.clear();
	triangle.stack.clear();
	triangle.stack.push(0);
	while let Some(node) = triangle.stack.pop() {
		let base = node * 6;
		if min_x > bounds[base + 3] || min_y > bounds[base + 4] || min_z > bounds[base + 5] || bounds[base] > max_x || bounds[base + 1] > max_y || bounds[base + 2] > max_z {
			continue;
		}
		if mesh.node_count[node] == 0 {
			triangle.stack.push(mesh.node_right[node]);
			triangle.stack.push(mesh.node_left[node]);
			continue;
		}
		let start = mesh.node_left[node];
		let end = start + mesh.node_count[node];
		for index in start..end {
			let vertex1 = mesh.triangle_vertices[index * 3] * 3;
			let vertex2 = mesh.triangle_vertices[index * 3 + 1] * 3;
			let vertex3 = mesh.triangle_vertices[index * 3 + 2] * 3;
			if (vertices[vertex1] < min_x && vertices[vertex2] < min_x && vertices[vertex3] < min_x) || (vertices[vertex1] > max_x && vertices[vertex2] > max_x && vertices[vertex3] > max_x) {
				continue;
			}
			if (vertices[vertex1 + 1] < min_y && vertices[vertex2 + 1] < min_y && vertices[vertex3 + 1] < min_y) || (vertices[vertex1 + 1] > max_y && vertices[vertex2 + 1] > max_y && vertices[vertex3 + 1] > max_y) {
				continue;
			}
			if (vertices[vertex1 + 2] < min_z && vertices[vertex2 + 2] < min_z && vertices[vertex3 + 2] < min_z) || (vertices[vertex1 + 2] > max_z && vertices[vertex2 + 2] > max_z && vertices[vertex3 + 2] > max_z) {
				continue;
			}
			triangle.triangle_list.push(index);
		}
	}
}

//==============================================================================
/// 몸 기준 상자와 겹치는 높이판 삼각형 찾기.
//==============================================================================
pub(crate) fn query_height_field_triangles(triangle: &mut TriangleWork3D, field: &HeightFieldData3D, min_x: f64, min_y: f64, min_z: f64, max_x: f64, max_y: f64, max_z: f64) {
	triangle.triangle_list.clear();
	let width = (field.column_count - 1) as f64 * field.cell_width;
	let depth = (field.row_count - 1) as f64 * field.cell_depth;
	if max_x < 0.0 || max_z < 0.0 || min_x > width || min_z > depth || min_y > field.maximum_height || max_y < field.minimum_height {
		return;
	}
	let first_column = (js_max(0.0, min_x) / field.cell_width).floor() as usize;
	let first_row = (js_max(0.0, min_z) / field.cell_depth).floor() as usize;
	let last_column = (field.column_count - 2).min((js_min(width, max_x) / field.cell_width).floor() as usize);
	let last_row = (field.row_count - 2).min((js_min(depth, max_z) / field.cell_depth).floor() as usize);
	for row in first_row.min(last_row)..=last_row {
		for column in first_column.min(last_column)..=last_column {
			let height00 = field.heights[row * field.column_count + column];
			let height10 = field.heights[row * field.column_count + column + 1];
			let height01 = field.heights[(row + 1) * field.column_count + column];
			let height11 = field.heights[(row + 1) * field.column_count + column + 1];
			let cell = row * (field.column_count - 1) + column;
			if field.is_hole(cell) {
				continue;
			}
			let low_shared = js_min(height00, height11);
			let high_shared = js_max(height00, height11);
			if js_min(low_shared, height01) <= max_y && js_max(high_shared, height01) >= min_y {
				triangle.triangle_list.push(cell * 2);
			}
			if js_min(low_shared, height10) <= max_y && js_max(high_shared, height10) >= min_y {
				triangle.triangle_list.push(cell * 2 + 1);
			}
		}
	}
}
