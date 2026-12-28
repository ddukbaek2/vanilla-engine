//==============================================================================
//! 모양에 대한 질의. (광선, 모양 쓸기, 겹침, 맞닿는 때, 안에서 쓴다, 공개 API 아님)
//! - 원본 src/physics3d/query3d.js 와 같은 셈, 같은 차례다.
//==============================================================================
use super::distance3d::{cast_points, compute_distance, DistanceWork3D, MOVER_APPROACH};
use super::geometry3d::ShapeType3D;
use super::narrowphase3d::{project_minimum, WorldShape3D};
use super::shape3d::{load_shape_triangle, query_shape_triangles, Shape3D};
use super::trianglecollision3d::{is_triangle_normal_allowed, TriangleWork3D};
use crate::base::jsmath::{js_max, js_min};
use crate::physics3d::body3d::NO_INDEX;

/// 삼각형 안인지 볼 때 봐주는 거리. (이웃한 두 삼각형 사이로 광선이 새지 않게)
const TRIANGLE_EDGE_TOLERANCE: f64 = 0.000000001;
/// 맞닿는 때 찾기가 도는 최대 수.
const MAXIMUM_IMPACT_ITERATIONS: usize = 32;

//==============================================================================
/// 질의의 자리와 답.
//==============================================================================
#[derive(Clone, Debug)]
pub(crate) struct QueryWork3D {
	pub(crate) distance: DistanceWork3D,
	pub(crate) triangle: TriangleWork3D,
	/// 옮긴 꼭짓점 자리.
	moved: Vec<f64>,
	// 답.
	pub(crate) fraction: f64,
	pub(crate) point_x: f64,
	pub(crate) point_y: f64,
	pub(crate) point_z: f64,
	pub(crate) normal_x: f64,
	pub(crate) normal_y: f64,
	pub(crate) normal_z: f64,
}

impl QueryWork3D {
	//==============================================================================
	/// 생성.
	//==============================================================================
	pub(crate) fn new() -> QueryWork3D {
		QueryWork3D {
			distance: DistanceWork3D::default(),
			triangle: TriangleWork3D::new(),
			moved: Vec::new(),
			fraction: 0.0,
			point_x: 0.0,
			point_y: 0.0,
			point_z: 0.0,
			normal_x: 0.0,
			normal_y: 0.0,
			normal_z: 0.0,
		}
	}
}

//==============================================================================
/// 몸 하나가 걸음 동안 움직인 길. (질량 중심과 돌림의 처음과 끝)
//==============================================================================
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct BodySweep3D {
	pub(crate) local_center_x: f64,
	pub(crate) local_center_y: f64,
	pub(crate) local_center_z: f64,
	pub(crate) start_x: f64,
	pub(crate) start_y: f64,
	pub(crate) start_z: f64,
	pub(crate) end_x: f64,
	pub(crate) end_y: f64,
	pub(crate) end_z: f64,
	pub(crate) start_rotation: [f64; 4],
	pub(crate) end_rotation: [f64; 4],
	/// 걸음 동안 돈 각도의 넉넉한 어림.
	pub(crate) angle: f64,
}

//==============================================================================
/// 광선의 답 쓰기.
//==============================================================================
fn write_hit(work: &mut QueryWork3D, fraction: f64, point_x: f64, point_y: f64, point_z: f64, normal_x: f64, normal_y: f64, normal_z: f64) {
	work.fraction = fraction;
	work.point_x = point_x;
	work.point_y = point_y;
	work.point_z = point_z;
	work.normal_x = normal_x;
	work.normal_y = normal_y;
	work.normal_z = normal_z;
}

//==============================================================================
/// 광선과 모양. (모양 속에서 시작하면 맞지 않는다)
//==============================================================================
pub(crate) fn ray_cast_shape(data: &Shape3D, origin_x: f64, origin_y: f64, origin_z: f64, translation_x: f64, translation_y: f64, translation_z: f64, maximum_fraction: f64, work: &mut QueryWork3D) -> bool {
	let shape = &data.world_shape;
	let vertices = &shape.vertices;
	if data.shape_type == ShapeType3D::Sphere {
		return ray_cast_sphere(vertices[0], vertices[1], vertices[2], shape.radius, origin_x, origin_y, origin_z, translation_x, translation_y, translation_z, maximum_fraction, work);
	}
	if data.shape_type == ShapeType3D::Capsule {
		return ray_cast_capsule(shape, origin_x, origin_y, origin_z, translation_x, translation_y, translation_z, maximum_fraction, work);
	}
	if data.shape_type == ShapeType3D::TriangleMesh || data.shape_type == ShapeType3D::HeightField {
		return ray_cast_triangles(data, origin_x, origin_y, origin_z, translation_x, translation_y, translation_z, maximum_fraction, work);
	}

	// 다면체. (평면마다 들어가고 나오는 몫을 좁힌다, Cyrus-Beck)
	let mut lower = 0.0;
	let mut upper = maximum_fraction;
	let mut hit_face = NO_INDEX;
	for face in 0..shape.hull.face_count {
		let normal_x = shape.normals[face * 3];
		let normal_y = shape.normals[face * 3 + 1];
		let normal_z = shape.normals[face * 3 + 2];
		let numerator = shape.offsets[face] - (normal_x * origin_x + normal_y * origin_y + normal_z * origin_z);
		let denominator = normal_x * translation_x + normal_y * translation_y + normal_z * translation_z;
		if denominator == 0.0 {
			if numerator < 0.0 {
				return false;
			}
		}
		else if denominator < 0.0 && (numerator < lower * denominator || (numerator == 0.0 && hit_face == NO_INDEX)) {
			lower = numerator / denominator;
			hit_face = face;
		}
		else if denominator > 0.0 && numerator < upper * denominator {
			upper = numerator / denominator;
		}
		if upper < lower {
			return false;
		}
	}
	if hit_face == NO_INDEX {
		return false;
	}
	lower = js_max(0.0, lower);
	write_hit(work, lower, origin_x + lower * translation_x, origin_y + lower * translation_y, origin_z + lower * translation_z, shape.normals[hit_face * 3], shape.normals[hit_face * 3 + 1], shape.normals[hit_face * 3 + 2]);
	true
}

//==============================================================================
/// 광선과 공.
//==============================================================================
fn ray_cast_sphere(center_x: f64, center_y: f64, center_z: f64, radius: f64, origin_x: f64, origin_y: f64, origin_z: f64, translation_x: f64, translation_y: f64, translation_z: f64, maximum_fraction: f64, work: &mut QueryWork3D) -> bool {
	let offset_x = origin_x - center_x;
	let offset_y = origin_y - center_y;
	let offset_z = origin_z - center_z;
	let excess = offset_x * offset_x + offset_y * offset_y + offset_z * offset_z - radius * radius;
	let approach = offset_x * translation_x + offset_y * translation_y + offset_z * translation_z;
	let length_squared = translation_x * translation_x + translation_y * translation_y + translation_z * translation_z;
	if excess < 0.0 || approach >= 0.0 || !(length_squared > 0.0) {
		return false;
	}
	// 중심에서 광선까지의 가장 가까운 점으로 셈해 멀리서 쏴도 끝자리를 지킨다.
	let nearest = -approach / length_squared;
	let near_x = offset_x + nearest * translation_x;
	let near_y = offset_y + nearest * translation_y;
	let near_z = offset_z + nearest * translation_z;
	let remainder = radius * radius - (near_x * near_x + near_y * near_y + near_z * near_z);
	if remainder < 0.0 {
		return false;
	}
	let fraction = js_max(0.0, nearest - (remainder / length_squared).sqrt());
	if fraction > maximum_fraction {
		return false;
	}
	let point_x = origin_x + fraction * translation_x;
	let point_y = origin_y + fraction * translation_y;
	let point_z = origin_z + fraction * translation_z;
	let inverse_radius = 1.0 / radius;
	write_hit(work, fraction, point_x, point_y, point_z, (point_x - center_x) * inverse_radius, (point_y - center_y) * inverse_radius, (point_z - center_z) * inverse_radius);
	true
}

//==============================================================================
/// 광선과 캡슐. (두 반구와 옆면 가운데 가장 먼저 맞는 것)
//==============================================================================
fn ray_cast_capsule(shape: &WorldShape3D, origin_x: f64, origin_y: f64, origin_z: f64, translation_x: f64, translation_y: f64, translation_z: f64, maximum_fraction: f64, work: &mut QueryWork3D) -> bool {
	let vertices = &shape.vertices;
	let radius = shape.radius;
	let axis_x = vertices[3] - vertices[0];
	let axis_y = vertices[4] - vertices[1];
	let axis_z = vertices[5] - vertices[2];
	let axis_squared = axis_x * axis_x + axis_y * axis_y + axis_z * axis_z;
	let offset_x = origin_x - vertices[0];
	let offset_y = origin_y - vertices[1];
	let offset_z = origin_z - vertices[2];
	let offset_along = (offset_x * axis_x + offset_y * axis_y + offset_z * axis_z) / axis_squared;
	let clamped = js_max(0.0, js_min(1.0, offset_along));
	let inside_x = offset_x - clamped * axis_x;
	let inside_y = offset_y - clamped * axis_y;
	let inside_z = offset_z - clamped * axis_z;
	if inside_x * inside_x + inside_y * inside_y + inside_z * inside_z < radius * radius {
		return false;
	}
	let mut best_fraction = maximum_fraction;
	let mut is_hit = false;
	for end in 0..2 {
		let is_end_hit = ray_cast_sphere(vertices[end * 3], vertices[end * 3 + 1], vertices[end * 3 + 2], radius, origin_x, origin_y, origin_z, translation_x, translation_y, translation_z, best_fraction, work);
		if is_end_hit {
			is_hit = true;
			best_fraction = work.fraction;
		}
	}

	// 옆면. (축에 수직인 몫만 남겨 원과 맞춘다)
	let translation_along = (translation_x * axis_x + translation_y * axis_y + translation_z * axis_z) / axis_squared;
	let side_x = translation_x - translation_along * axis_x;
	let side_y = translation_y - translation_along * axis_y;
	let side_z = translation_z - translation_along * axis_z;
	let start_x = offset_x - offset_along * axis_x;
	let start_y = offset_y - offset_along * axis_y;
	let start_z = offset_z - offset_along * axis_z;
	let side_squared = side_x * side_x + side_y * side_y + side_z * side_z;
	let approach = start_x * side_x + start_y * side_y + start_z * side_z;
	if !(side_squared > 0.0) || approach >= 0.0 {
		return is_hit;
	}
	let nearest = -approach / side_squared;
	let near_x = start_x + nearest * side_x;
	let near_y = start_y + nearest * side_y;
	let near_z = start_z + nearest * side_z;
	let remainder = radius * radius - (near_x * near_x + near_y * near_y + near_z * near_z);
	if remainder < 0.0 {
		return is_hit;
	}
	let fraction = nearest - (remainder / side_squared).sqrt();
	let along = offset_along + fraction * translation_along;
	if fraction < 0.0 || fraction > best_fraction || along < 0.0 || along > 1.0 {
		return is_hit;
	}
	let inverse_radius = 1.0 / radius;
	write_hit(work, fraction, origin_x + fraction * translation_x, origin_y + fraction * translation_y, origin_z + fraction * translation_z, (start_x + fraction * side_x) * inverse_radius, (start_y + fraction * side_y) * inverse_radius, (start_z + fraction * side_z) * inverse_radius);
	true
}

//==============================================================================
/// 옮겨 가는 상자가 스치는 삼각형 찾기. (긴 쓸기는 토막으로 나눠 상자로 찾는다, 번호는 triangleList 에 겹칠 수 있다)
//==============================================================================
fn query_swept_triangles(data: &Shape3D, center_x: f64, center_y: f64, center_z: f64, extent_x: f64, extent_y: f64, extent_z: f64, translation_x: f64, translation_y: f64, translation_z: f64, start: f64, end: f64, triangle: &mut TriangleWork3D) {
	let start_x = center_x + start * translation_x;
	let start_y = center_y + start * translation_y;
	let start_z = center_z + start * translation_z;
	let end_x = center_x + end * translation_x;
	let end_y = center_y + end * translation_y;
	let end_z = center_z + end * translation_z;
	query_shape_triangles(
		data,
		js_min(start_x, end_x) - extent_x, js_min(start_y, end_y) - extent_y, js_min(start_z, end_z) - extent_z,
		js_max(start_x, end_x) + extent_x, js_max(start_y, end_y) + extent_y, js_max(start_z, end_z) + extent_z,
		triangle
	);
}

//==============================================================================
/// 쓸기를 나눌 토막 수와 모양 상자에 드는 구간. (barycentric 자리에 [시작, 끝, 토막 수], 스치지 않으면 거짓)
//==============================================================================
fn compute_sweep_range(data: &Shape3D, center_x: f64, center_y: f64, center_z: f64, extent_x: f64, extent_y: f64, extent_z: f64, translation_x: f64, translation_y: f64, translation_z: f64, maximum_fraction: f64, target: &mut [f64]) -> bool {
	let bounds = &data.aabb;
	let centers = [center_x, center_y, center_z];
	let extents = [extent_x, extent_y, extent_z];
	let translations = [translation_x, translation_y, translation_z];
	let minimums = [bounds.min_x, bounds.min_y, bounds.min_z];
	let maximums = [bounds.max_x, bounds.max_y, bounds.max_z];
	let mut lower = 0.0;
	let mut upper = maximum_fraction;
	for axis in 0..3 {
		let center = centers[axis];
		let translation = translations[axis];
		let minimum = minimums[axis] - extents[axis];
		let maximum = maximums[axis] + extents[axis];
		if translation == 0.0 {
			if center < minimum || center > maximum {
				return false;
			}
			continue;
		}
		let first = (minimum - center) / translation;
		let second = (maximum - center) / translation;
		lower = js_max(lower, js_min(first, second));
		upper = js_min(upper, js_max(first, second));
	}
	if lower > upper {
		return false;
	}
	// 모양 상자의 긴 변을 여덟로 나눈 길이쯤마다 한 토막.
	let span = upper - lower;
	let length = span * (translation_x * translation_x + translation_y * translation_y + translation_z * translation_z).sqrt();
	let size = js_max(bounds.max_x - bounds.min_x, js_max(bounds.max_y - bounds.min_y, bounds.max_z - bounds.min_z));
	let count = if size > 0.0 {
		(8.0 * length / size).floor() + 1.0
	}
	else {
		1.0
	};
	target[0] = lower;
	target[1] = upper;
	target[2] = js_min(16.0, count);
	true
}

//==============================================================================
/// 광선과 메시, 높이판. (앞면만, 두 쪽 다 막는 메시는 뒷면도)
//==============================================================================
fn ray_cast_triangles(data: &Shape3D, origin_x: f64, origin_y: f64, origin_z: f64, translation_x: f64, translation_y: f64, translation_z: f64, maximum_fraction: f64, work: &mut QueryWork3D) -> bool {
	let is_swept = compute_sweep_range(data, origin_x, origin_y, origin_z, 0.0, 0.0, 0.0, translation_x, translation_y, translation_z, maximum_fraction, &mut work.triangle.barycentric);
	if !is_swept {
		return false;
	}
	let is_double_sided = data.shape_type == ShapeType3D::TriangleMesh && data.is_double_sided_mesh();
	let range_start = work.triangle.barycentric[0];
	let range_end = work.triangle.barycentric[1];
	let part_count = work.triangle.barycentric[2];
	let mut best_fraction = maximum_fraction;
	let mut is_hit = false;
	for part in 0..part_count as usize {
		let part_start = range_start + (range_end - range_start) * (part as f64 / part_count);
		let part_end = range_start + (range_end - range_start) * ((part + 1) as f64 / part_count);
		query_swept_triangles(data, origin_x, origin_y, origin_z, TRIANGLE_EDGE_TOLERANCE, TRIANGLE_EDGE_TOLERANCE, TRIANGLE_EDGE_TOLERANCE, translation_x, translation_y, translation_z, part_start, part_end, &mut work.triangle);
		let triangle_count = work.triangle.triangle_list.len();
		for list_index in 0..triangle_count {
			load_shape_triangle(data, work.triangle.triangle_list[list_index], &mut work.triangle);
			let speed = work.triangle.normal_x * translation_x + work.triangle.normal_y * translation_y + work.triangle.normal_z * translation_z;
			if speed == 0.0 || (speed > 0.0 && !is_double_sided) {
				continue;
			}
			let height = work.triangle.normal_x * origin_x + work.triangle.normal_y * origin_y + work.triangle.normal_z * origin_z - work.triangle.plane_offset;
			let fraction = -height / speed;
			if !(fraction >= 0.0) || fraction > best_fraction || (is_hit && fraction == best_fraction) {
				continue;
			}
			let point_x = origin_x + fraction * translation_x;
			let point_y = origin_y + fraction * translation_y;
			let point_z = origin_z + fraction * translation_z;
			let mut is_inside = true;
			for side in 0..3 {
				let distance = work.triangle.outwards[side * 3] * (point_x - work.triangle.vertices[side * 3]) + work.triangle.outwards[side * 3 + 1] * (point_y - work.triangle.vertices[side * 3 + 1]) + work.triangle.outwards[side * 3 + 2] * (point_z - work.triangle.vertices[side * 3 + 2]);
				if distance > TRIANGLE_EDGE_TOLERANCE {
					is_inside = false;
				}
			}
			if !is_inside {
				continue;
			}
			let sign = if speed > 0.0 {
				-1.0
			}
			else {
				1.0
			};
			is_hit = true;
			best_fraction = fraction;
			write_hit(work, fraction, point_x, point_y, point_z, sign * work.triangle.normal_x, sign * work.triangle.normal_y, sign * work.triangle.normal_z);
		}
		if is_hit && best_fraction <= part_end {
			break;
		}
	}
	is_hit
}

//==============================================================================
/// 볼록 모양을 옮기며 모양에 맞닿는 때 찾기. (돌지 않는 쓸기, 처음부터 겹쳤으면 몫 0, isMover 면 더 파고들 때만)
//==============================================================================
pub(crate) fn cast_shape_on_shape(data: &Shape3D, moving: &WorldShape3D, translation_x: f64, translation_y: f64, translation_z: f64, maximum_fraction: f64, skin: f64, is_mover: bool, work: &mut QueryWork3D) -> bool {
	if data.shape_type != ShapeType3D::TriangleMesh && data.shape_type != ShapeType3D::HeightField {
		let shape = &data.world_shape;
		let is_hit = cast_points(&shape.vertices, shape.vertex_count, &moving.vertices, moving.vertex_count, shape.radius + moving.radius, translation_x, translation_y, translation_z, maximum_fraction, skin, is_mover, &mut work.distance);
		if !is_hit {
			return false;
		}
		write_hit(work, work.distance.fraction, work.distance.point_ax + shape.radius * work.distance.normal_x, work.distance.point_ay + shape.radius * work.distance.normal_y, work.distance.point_az + shape.radius * work.distance.normal_z, work.distance.normal_x, work.distance.normal_y, work.distance.normal_z);
		return true;
	}

	let is_double_sided = data.shape_type == ShapeType3D::TriangleMesh && data.is_double_sided_mesh();
	// 모양의 상자.
	let mut min_x = moving.vertices[0];
	let mut min_y = moving.vertices[1];
	let mut min_z = moving.vertices[2];
	let mut max_x = min_x;
	let mut max_y = min_y;
	let mut max_z = min_z;
	for index in 1..moving.vertex_count {
		min_x = js_min(min_x, moving.vertices[index * 3]);
		min_y = js_min(min_y, moving.vertices[index * 3 + 1]);
		min_z = js_min(min_z, moving.vertices[index * 3 + 2]);
		max_x = js_max(max_x, moving.vertices[index * 3]);
		max_y = js_max(max_y, moving.vertices[index * 3 + 1]);
		max_z = js_max(max_z, moving.vertices[index * 3 + 2]);
	}
	let reach = moving.radius + skin;
	let length = (translation_x * translation_x + translation_y * translation_y + translation_z * translation_z).sqrt();
	let center_x = 0.5 * (min_x + max_x);
	let center_y = 0.5 * (min_y + max_y);
	let center_z = 0.5 * (min_z + max_z);
	let extent_x = 0.5 * (max_x - min_x) + reach;
	let extent_y = 0.5 * (max_y - min_y) + reach;
	let extent_z = 0.5 * (max_z - min_z) + reach;
	let is_swept = compute_sweep_range(data, center_x, center_y, center_z, extent_x, extent_y, extent_z, translation_x, translation_y, translation_z, maximum_fraction, &mut work.triangle.barycentric);
	if !is_swept {
		return false;
	}
	let range_start = work.triangle.barycentric[0];
	let range_end = work.triangle.barycentric[1];
	let part_count = work.triangle.barycentric[2];
	let mut best_fraction = maximum_fraction;
	let mut is_hit = false;
	for part in 0..part_count as usize {
		let part_start = range_start + (range_end - range_start) * (part as f64 / part_count);
		let part_end = range_start + (range_end - range_start) * ((part + 1) as f64 / part_count);
		query_swept_triangles(data, center_x, center_y, center_z, extent_x, extent_y, extent_z, translation_x, translation_y, translation_z, part_start, part_end, &mut work.triangle);
		let triangle_count = work.triangle.triangle_list.len();
		for list_index in 0..triangle_count {
			load_shape_triangle(data, work.triangle.triangle_list[list_index], &mut work.triangle);
			let speed = work.triangle.normal_x * translation_x + work.triangle.normal_y * translation_y + work.triangle.normal_z * translation_z;
			let height = work.triangle.normal_x * moving.center_x + work.triangle.normal_y * moving.center_y + work.triangle.normal_z * moving.center_z - work.triangle.plane_offset;
			if !is_double_sided && (height < 0.0 || speed > 0.0) {
				continue;
			}
			let is_triangle_hit = cast_points(&work.triangle.vertices, 3, &moving.vertices, moving.vertex_count, moving.radius, translation_x, translation_y, translation_z, best_fraction, skin, is_mover, &mut work.distance);
			if !is_triangle_hit || (is_hit && work.distance.fraction >= best_fraction) {
				continue;
			}
			let mut normal_x = work.distance.normal_x;
			let mut normal_y = work.distance.normal_y;
			let mut normal_z = work.distance.normal_z;
			// 안쪽 모서리에 맞은 기운 법선은 면 법선으로.
			if height >= 0.0 && (is_mover || work.distance.fraction > 0.0) {
				let is_allowed = is_triangle_normal_allowed(&work.triangle, normal_x, normal_y, normal_z);
				if !is_allowed {
					normal_x = work.triangle.normal_x;
					normal_y = work.triangle.normal_y;
					normal_z = work.triangle.normal_z;
					// 면을 따라 옮기는 중이면 안쪽 모서리는 막지 않는다.
					if is_mover && !(-speed > MOVER_APPROACH * length) {
						continue;
					}
				}
			}
			is_hit = true;
			best_fraction = work.distance.fraction;
			write_hit(work, work.distance.fraction, work.distance.point_ax, work.distance.point_ay, work.distance.point_az, normal_x, normal_y, normal_z);
		}
		if is_hit && best_fraction <= part_end {
			break;
		}
	}
	is_hit
}

//==============================================================================
/// 볼록 모양이 모양과 겹치는지. (닿기만 한 것은 겹친 것이 아니다, 메시와 높이판은 겉면을 가로지를 때)
//==============================================================================
pub(crate) fn is_shape_overlapped(data: &Shape3D, shape: &WorldShape3D, min_x: f64, min_y: f64, min_z: f64, max_x: f64, max_y: f64, max_z: f64, work: &mut QueryWork3D) -> bool {
	if data.shape_type != ShapeType3D::TriangleMesh && data.shape_type != ShapeType3D::HeightField {
		let other = &data.world_shape;
		compute_distance(&other.vertices, other.vertex_count, &shape.vertices, shape.vertex_count, 0.0, 0.0, 0.0, &mut work.distance);
		let radius = other.radius + shape.radius;
		return if radius > 0.0 { work.distance.distance < radius } else { work.distance.distance == 0.0 };
	}
	query_shape_triangles(data, min_x, min_y, min_z, max_x, max_y, max_z, &mut work.triangle);
	let triangle_count = work.triangle.triangle_list.len();
	for list_index in 0..triangle_count {
		load_shape_triangle(data, work.triangle.triangle_list[list_index], &mut work.triangle);
		compute_distance(&work.triangle.vertices, 3, &shape.vertices, shape.vertex_count, 0.0, 0.0, 0.0, &mut work.distance);
		let is_inside = if shape.radius > 0.0 {
			work.distance.distance < shape.radius
		}
		else {
			work.distance.distance == 0.0
		};
		if is_inside {
			return true;
		}
	}
	false
}

//==============================================================================
/// 볼록 모양이 모양에 겹친 깊이와 밀어낼 방향. (겹쳤으면 참, work 의 fraction 에 깊이, normal 에 모양의 바깥 방향, point 에 모양 위의 점)
/// - 메시와 높이판은 가장 깊은 삼각형 하나다. 중심이 뒤로 넘어간 삼각형은 두 쪽 다 막는 메시가 아니면 보지 않는다.
//==============================================================================
pub(crate) fn compute_shape_penetration(data: &Shape3D, shape: &WorldShape3D, min_x: f64, min_y: f64, min_z: f64, max_x: f64, max_y: f64, max_z: f64, work: &mut QueryWork3D) -> bool {
	if data.shape_type != ShapeType3D::TriangleMesh && data.shape_type != ShapeType3D::HeightField {
		let other = &data.world_shape;
		compute_distance(&other.vertices, other.vertex_count, &shape.vertices, shape.vertex_count, 0.0, 0.0, 0.0, &mut work.distance);
		let radius = other.radius + shape.radius;
		if work.distance.distance >= radius {
			return false;
		}
		if work.distance.distance > 0.0 {
			write_hit(work, radius - work.distance.distance, work.distance.point_ax + other.radius * work.distance.normal_x, work.distance.point_ay + other.radius * work.distance.normal_y, work.distance.point_az + other.radius * work.distance.normal_z, work.distance.normal_x, work.distance.normal_y, work.distance.normal_z);
			return true;
		}
		// 뼈대까지 겹쳤으면 가장 얕은 면으로, 면이 없는 모양이면 중심에서 멀어지는 쪽으로.
		let mut best_separation = -f64::MAX;
		let mut normal_x = shape.center_x - other.center_x;
		let mut normal_y = shape.center_y - other.center_y;
		let mut normal_z = shape.center_z - other.center_z;
		for face in 0..other.hull.face_count {
			let separation = project_minimum(shape, other.normals[face * 3], other.normals[face * 3 + 1], other.normals[face * 3 + 2]) - other.offsets[face];
			if separation > best_separation {
				best_separation = separation;
				normal_x = other.normals[face * 3];
				normal_y = other.normals[face * 3 + 1];
				normal_z = other.normals[face * 3 + 2];
			}
		}
		if other.hull.face_count == 0 {
			best_separation = 0.0;
			let length = (normal_x * normal_x + normal_y * normal_y + normal_z * normal_z).sqrt();
			if length > 0.0 {
				normal_x = normal_x / length;
				normal_y = normal_y / length;
				normal_z = normal_z / length;
			}
			else {
				normal_y = 1.0;
			}
		}
		write_hit(work, radius - best_separation, work.distance.point_ax, work.distance.point_ay, work.distance.point_az, normal_x, normal_y, normal_z);
		return true;
	}

	let is_double_sided = data.shape_type == ShapeType3D::TriangleMesh && data.is_double_sided_mesh();
	query_shape_triangles(data, min_x, min_y, min_z, max_x, max_y, max_z, &mut work.triangle);
	let triangle_count = work.triangle.triangle_list.len();
	let mut best_depth = 0.0;
	for list_index in 0..triangle_count {
		load_shape_triangle(data, work.triangle.triangle_list[list_index], &mut work.triangle);
		let height = work.triangle.normal_x * shape.center_x + work.triangle.normal_y * shape.center_y + work.triangle.normal_z * shape.center_z - work.triangle.plane_offset;
		if height < 0.0 && !is_double_sided {
			continue;
		}
		compute_distance(&work.triangle.vertices, 3, &shape.vertices, shape.vertex_count, 0.0, 0.0, 0.0, &mut work.distance);
		if work.distance.distance >= shape.radius {
			continue;
		}
		let sign = if height < 0.0 {
			-1.0
		}
		else {
			1.0
		};
		let mut normal_x = work.distance.normal_x;
		let mut normal_y = work.distance.normal_y;
		let mut normal_z = work.distance.normal_z;
		let mut depth = shape.radius - work.distance.distance;
		if work.distance.distance == 0.0 {
			// 뼈대가 면을 가로지르면 면 법선으로 다 빠져나올 만큼.
			normal_x = sign * work.triangle.normal_x;
			normal_y = sign * work.triangle.normal_y;
			normal_z = sign * work.triangle.normal_z;
			depth = shape.radius - (project_minimum(shape, normal_x, normal_y, normal_z) - sign * work.triangle.plane_offset);
		}
		else if height >= 0.0 {
			let is_allowed = is_triangle_normal_allowed(&work.triangle, normal_x, normal_y, normal_z);
			if !is_allowed {
				normal_x = work.triangle.normal_x;
				normal_y = work.triangle.normal_y;
				normal_z = work.triangle.normal_z;
			}
		}
		if depth > best_depth {
			best_depth = depth;
			write_hit(work, depth, work.distance.point_ax, work.distance.point_ay, work.distance.point_az, normal_x, normal_y, normal_z);
		}
	}
	best_depth > 0.0
}

//==============================================================================
/// 그 몫에서 모양의 꼭짓점을 셈하기. (자리는 곧게, 돌림은 섞어 길이를 맞춘다)
//==============================================================================
fn move_swept_vertices(sweep: &BodySweep3D, fraction: f64, local_vertices: &[f64], vertex_count: usize, target: &mut [f64]) {
	let start = &sweep.start_rotation;
	let end = &sweep.end_rotation;
	let rest = 1.0 - fraction;
	let mut x = rest * start[0] + fraction * end[0];
	let mut y = rest * start[1] + fraction * end[1];
	let mut z = rest * start[2] + fraction * end[2];
	let mut w = rest * start[3] + fraction * end[3];
	let scale = 1.0 / (x * x + y * y + z * z + w * w).sqrt();
	x = x * scale;
	y = y * scale;
	z = z * scale;
	w = w * scale;
	let center_x = rest * sweep.start_x + fraction * sweep.end_x;
	let center_y = rest * sweep.start_y + fraction * sweep.end_y;
	let center_z = rest * sweep.start_z + fraction * sweep.end_z;
	for index in 0..vertex_count {
		let local_x = local_vertices[index * 3] - sweep.local_center_x;
		let local_y = local_vertices[index * 3 + 1] - sweep.local_center_y;
		let local_z = local_vertices[index * 3 + 2] - sweep.local_center_z;
		let cross_x = 2.0 * (y * local_z - z * local_y);
		let cross_y = 2.0 * (z * local_x - x * local_z);
		let cross_z = 2.0 * (x * local_y - y * local_x);
		target[index * 3] = local_x + w * cross_x + (y * cross_z - z * cross_y) + center_x;
		target[index * 3 + 1] = local_y + w * cross_y + (z * cross_x - x * cross_z) + center_y;
		target[index * 3 + 2] = local_z + w * cross_z + (x * cross_y - y * cross_x) + center_z;
	}
}

//==============================================================================
/// 움직이는 볼록 모양이 멈춘 점 무리에 맞닿는 때. (보수적 전진, 닿지 않으면 maximumFraction)
/// - 처음부터 닿아 있으면 모양 속의 작은 공(중심, coreRadius 의 반)만 뚫지 않게 본다.
//==============================================================================
fn compute_time_of_impact(vertices: &[f64], vertex_count: usize, radius: f64, moving: &WorldShape3D, sweep: &BodySweep3D, extent: f64, core_radius: f64, target: f64, maximum_fraction: f64, work: &mut QueryWork3D) -> f64 {
	let local_vertices = &moving.hull.vertices;
	let moving_count = moving.vertex_count;
	if work.moved.len() < moving_count * 3 {
		work.moved = vec![0.0; moving_count * 3];
	}
	let path_x = sweep.end_x - sweep.start_x;
	let path_y = sweep.end_y - sweep.start_y;
	let path_z = sweep.end_z - sweep.start_z;
	let total_radius = radius + moving.radius;
	let turn_distance = sweep.angle * extent;
	let mut fraction = 0.0;
	for iteration in 0..MAXIMUM_IMPACT_ITERATIONS {
		move_swept_vertices(sweep, fraction, local_vertices, moving_count, &mut work.moved);
		compute_distance(vertices, vertex_count, &work.moved, moving_count, 0.0, 0.0, 0.0, &mut work.distance);
		let separation = work.distance.distance - total_radius;
		if separation <= 1.5 * target {
			if iteration > 0 {
				return fraction;
			}
			// 처음부터 닿아 있다. (구르거나 미끄러지는 중이면 막지 않는다)
			work.moved[0] = moving.local_center_x;
			work.moved[1] = moving.local_center_y;
			work.moved[2] = moving.local_center_z;
			move_swept_vertices(sweep, 0.0, &work.moved, 1, &mut work.triangle.scratch_normal);
			move_swept_vertices(sweep, 1.0, &work.moved, 1, &mut work.triangle.scratch_neighbor);
			let core_x = work.triangle.scratch_neighbor[0] - work.triangle.scratch_normal[0];
			let core_y = work.triangle.scratch_neighbor[1] - work.triangle.scratch_normal[1];
			let core_z = work.triangle.scratch_neighbor[2] - work.triangle.scratch_normal[2];
			let core_distance = radius + 0.5 * core_radius;
			compute_distance(vertices, vertex_count, &work.triangle.scratch_normal, 1, 0.0, 0.0, 0.0, &mut work.distance);
			if work.distance.distance <= core_distance {
				// 작은 공까지 파고든 채 더 들어가려 하면 그 자리에 세운다. (중심이 넘어갔으면 막지 않는다)
				let is_entering = work.distance.distance > 0.0 && work.distance.normal_x * core_x + work.distance.normal_y * core_y + work.distance.normal_z * core_z < 0.0;
				return if is_entering { 0.0 } else { maximum_fraction };
			}
			let is_hit = cast_points(vertices, vertex_count, &work.triangle.scratch_normal, 1, core_distance, core_x, core_y, core_z, maximum_fraction, target, false, &mut work.distance);
			return if is_hit { work.distance.fraction } else { maximum_fraction };
		}
		let speed = -(work.distance.normal_x * path_x + work.distance.normal_y * path_y + work.distance.normal_z * path_z) + turn_distance;
		if !(speed > 0.0) {
			return maximum_fraction;
		}
		fraction = fraction + (separation - target) / speed;
		if fraction >= maximum_fraction {
			return maximum_fraction;
		}
	}
	fraction
}

//==============================================================================
/// 움직이는 볼록 모양이 모양에 맞닿는 때. (닿지 않으면 maximumFraction)
//==============================================================================
pub(crate) fn compute_shape_impact(data: &Shape3D, moving: &WorldShape3D, sweep: &BodySweep3D, extent: f64, core_radius: f64, target: f64, maximum_fraction: f64, min_x: f64, min_y: f64, min_z: f64, max_x: f64, max_y: f64, max_z: f64, work: &mut QueryWork3D) -> f64 {
	if data.shape_type != ShapeType3D::TriangleMesh && data.shape_type != ShapeType3D::HeightField {
		let shape = &data.world_shape;
		return compute_time_of_impact(&shape.vertices, shape.vertex_count, shape.radius, moving, sweep, extent, core_radius, target, maximum_fraction, work);
	}
	let is_double_sided = data.shape_type == ShapeType3D::TriangleMesh && data.is_double_sided_mesh();
	query_shape_triangles(data, min_x, min_y, min_z, max_x, max_y, max_z, &mut work.triangle);
	let triangle_count = work.triangle.triangle_list.len();
	let mut triangle_vertices = [0.0; 9];
	let mut best_fraction = maximum_fraction;
	for list_index in 0..triangle_count {
		load_shape_triangle(data, work.triangle.triangle_list[list_index], &mut work.triangle);
		// 중심이 걸음 뒤에도 앞면에서 충분히 떨어져 있으면 뚫을 수 없다.
		let start_height = work.triangle.normal_x * sweep.start_x + work.triangle.normal_y * sweep.start_y + work.triangle.normal_z * sweep.start_z - work.triangle.plane_offset;
		let end_height = work.triangle.normal_x * sweep.end_x + work.triangle.normal_y * sweep.end_y + work.triangle.normal_z * sweep.end_z - work.triangle.plane_offset;
		if !is_double_sided && start_height < 0.0 {
			continue;
		}
		if (start_height >= 0.0 && end_height >= 0.75 * core_radius) || (start_height < 0.0 && end_height <= -0.75 * core_radius) {
			continue;
		}
		for index in 0..9 {
			triangle_vertices[index] = work.triangle.vertices[index];
		}
		best_fraction = compute_time_of_impact(&triangle_vertices, 3, 0.0, moving, sweep, extent, core_radius, target, best_fraction, work);
	}
	best_fraction
}
