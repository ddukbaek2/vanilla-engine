//==============================================================================
//! 볼록 점 무리 사이의 거리와 쓸기. (안에서 쓴다, 공개 API 아님)
//! - 원본 src/physics3d/distance3d.js 와 같은 셈, 같은 차례다.
//! - 거리는 GJK 다. (Gilbert, Johnson, Keerthi 1988, 심플렉스마다 원점에 가장 가까운 부분을 보로노이 영역으로 고른다)
//!   공은 점 하나, 캡슐은 점 둘, 상자와 다면체는 꼭짓점, 메시는 삼각형의 세 점이고 반지름은 쓰는 쪽이 뺀다.
//! - 쓸기는 보수적 전진이다. 옮기는 동안의 거리는 시간에 대해 볼록해서, 거리를 다가가는 속력으로 나눈 만큼 나아가기를 되풀이하면 지나치지 않고 맞닿는 때에 모인다.
//==============================================================================
use crate::base::jsmath::js_max;
use crate::physics3d::body3d::NO_INDEX;

/// GJK 가 도는 최대 수.
const MAXIMUM_DISTANCE_ITERATIONS: usize = 48;
/// 쓸기가 도는 최대 수.
const MAXIMUM_CAST_ITERATIONS: usize = 48;
/// 쓸기가 맞닿았다고 보는 남은 거리의 비율. (목표 거리에 대한)
const CAST_TOLERANCE: f64 = 0.0000001;
/// 사면체가 납작하다고 보는 높이의 제곱. (가장 먼 점까지의 거리의 제곱에 대한 비율, 반올림 오차의 백 배쯤)
const FLAT_TETRAHEDRON_TOLERANCE: f64 = 1e-28;
/// 이미 닿은 채 옮길 때, 다가가는 속력이 옮기는 빠르기의 이 비율을 넘어야 막는다.
pub(crate) const MOVER_APPROACH: f64 = 0.000001;
/// 사면체의 네 면. (면마다 세 점과 맞은편 점)
const TETRAHEDRON_FACES: [usize; 16] = [0, 1, 2, 3, 0, 2, 3, 1, 0, 3, 1, 2, 1, 3, 2, 0];

//==============================================================================
/// 거리 셈의 자리와 답.
//==============================================================================
#[derive(Clone, Debug, Default)]
pub(crate) struct DistanceWork3D {
	count: usize,
	points_a: [f64; 12],
	points_b: [f64; 12],
	points: [f64; 12],
	weights: [f64; 4],
	index_a: [usize; 4],
	index_b: [usize; 4],
	barycentric: [f64; 3],
	best_barycentric: [f64; 3],
	// 답.
	pub(crate) distance: f64,
	pub(crate) normal_x: f64,
	pub(crate) normal_y: f64,
	pub(crate) normal_z: f64,
	pub(crate) point_ax: f64,
	pub(crate) point_ay: f64,
	pub(crate) point_az: f64,
	pub(crate) point_bx: f64,
	pub(crate) point_by: f64,
	pub(crate) point_bz: f64,
	// 쓸기 답.
	pub(crate) fraction: f64,
}

//==============================================================================
/// 삼각형에서 원점에 가장 가까운 점의 무게중심 좌표. (target 세 값에 쓴다)
//==============================================================================
pub(crate) fn compute_triangle_barycentric(a_x: f64, a_y: f64, a_z: f64, b_x: f64, b_y: f64, b_z: f64, c_x: f64, c_y: f64, c_z: f64, target: &mut [f64]) {
	let ab_x = b_x - a_x;
	let ab_y = b_y - a_y;
	let ab_z = b_z - a_z;
	let ac_x = c_x - a_x;
	let ac_y = c_y - a_y;
	let ac_z = c_z - a_z;
	let d1 = -(ab_x * a_x + ab_y * a_y + ab_z * a_z);
	let d2 = -(ac_x * a_x + ac_y * a_y + ac_z * a_z);
	if d1 <= 0.0 && d2 <= 0.0 {
		target[0] = 1.0;
		target[1] = 0.0;
		target[2] = 0.0;
		return;
	}
	let d3 = -(ab_x * b_x + ab_y * b_y + ab_z * b_z);
	let d4 = -(ac_x * b_x + ac_y * b_y + ac_z * b_z);
	if d3 >= 0.0 && d4 <= d3 {
		target[0] = 0.0;
		target[1] = 1.0;
		target[2] = 0.0;
		return;
	}
	let area_c = d1 * d4 - d3 * d2;
	if area_c <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
		let ratio = d1 / (d1 - d3);
		target[0] = 1.0 - ratio;
		target[1] = ratio;
		target[2] = 0.0;
		return;
	}
	let d5 = -(ab_x * c_x + ab_y * c_y + ab_z * c_z);
	let d6 = -(ac_x * c_x + ac_y * c_y + ac_z * c_z);
	if d6 >= 0.0 && d5 <= d6 {
		target[0] = 0.0;
		target[1] = 0.0;
		target[2] = 1.0;
		return;
	}
	let area_b = d5 * d2 - d1 * d6;
	if area_b <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
		let ratio = d2 / (d2 - d6);
		target[0] = 1.0 - ratio;
		target[1] = 0.0;
		target[2] = ratio;
		return;
	}
	let area_a = d3 * d6 - d5 * d4;
	if area_a <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
		let ratio = (d4 - d3) / ((d4 - d3) + (d5 - d6));
		target[0] = 0.0;
		target[1] = 1.0 - ratio;
		target[2] = ratio;
		return;
	}
	let inverse_area = 1.0 / (area_a + area_b + area_c);
	target[1] = area_b * inverse_area;
	target[2] = area_c * inverse_area;
	target[0] = 1.0 - target[1] - target[2];
}

//==============================================================================
/// 심플렉스에서 원점에 가장 가까운 부분만 남기기. (넷이 원점을 감싸면 넷 그대로)
/// - 네 점이 한 평면이면(상자의 면끼리 마주 본 때) 안팎을 가를 수 없어 네 면을 모두 견준다. 반올림 오차의 부호를 믿으면 가까운 면을 건너뛴다.
///
/// # 인자
/// - `largest_squared`: 지금까지 본 가장 먼 점까지의 거리의 제곱.
//==============================================================================
fn reduce_simplex(work: &mut DistanceWork3D, largest_squared: f64) {
	if work.count == 1 {
		work.weights[0] = 1.0;
		return;
	}
	if work.count == 2 {
		let edge_x = work.points[3] - work.points[0];
		let edge_y = work.points[4] - work.points[1];
		let edge_z = work.points[5] - work.points[2];
		let length_squared = edge_x * edge_x + edge_y * edge_y + edge_z * edge_z;
		let projection = -(edge_x * work.points[0] + edge_y * work.points[1] + edge_z * work.points[2]);
		if projection <= 0.0 || !(length_squared > 0.0) {
			keep_simplex_points(work, 0, NO_INDEX, NO_INDEX, 1.0, 0.0, 0.0);
			return;
		}
		if projection >= length_squared {
			keep_simplex_points(work, 1, NO_INDEX, NO_INDEX, 1.0, 0.0, 0.0);
			return;
		}
		let ratio = projection / length_squared;
		work.weights[0] = 1.0 - ratio;
		work.weights[1] = ratio;
		return;
	}
	if work.count == 3 {
		compute_triangle_barycentric(work.points[0], work.points[1], work.points[2], work.points[3], work.points[4], work.points[5], work.points[6], work.points[7], work.points[8], &mut work.barycentric);
		let weight0 = work.barycentric[0];
		let weight1 = work.barycentric[1];
		let weight2 = work.barycentric[2];
		keep_simplex_points(work, 0, 1, 2, weight0, weight1, weight2);
		return;
	}

	// 사면체. (원점이 바깥인 면마다 가장 가까운 점을 견준다)
	let mut best_distance = f64::MAX;
	let mut best_face = NO_INDEX;
	for face in 0..4 {
		let first = TETRAHEDRON_FACES[face * 4];
		let second = TETRAHEDRON_FACES[face * 4 + 1];
		let third = TETRAHEDRON_FACES[face * 4 + 2];
		let opposite = TETRAHEDRON_FACES[face * 4 + 3];
		let a_x = work.points[first * 3];
		let a_y = work.points[first * 3 + 1];
		let a_z = work.points[first * 3 + 2];
		let b_x = work.points[second * 3];
		let b_y = work.points[second * 3 + 1];
		let b_z = work.points[second * 3 + 2];
		let c_x = work.points[third * 3];
		let c_y = work.points[third * 3 + 1];
		let c_z = work.points[third * 3 + 2];
		let normal_x = (b_y - a_y) * (c_z - a_z) - (b_z - a_z) * (c_y - a_y);
		let normal_y = (b_z - a_z) * (c_x - a_x) - (b_x - a_x) * (c_z - a_z);
		let normal_z = (b_x - a_x) * (c_y - a_y) - (b_y - a_y) * (c_x - a_x);
		let origin_side = -(normal_x * a_x + normal_y * a_y + normal_z * a_z);
		let opposite_side = normal_x * (work.points[opposite * 3] - a_x) + normal_y * (work.points[opposite * 3 + 1] - a_y) + normal_z * (work.points[opposite * 3 + 2] - a_z);
		let is_flat = opposite_side * opposite_side <= FLAT_TETRAHEDRON_TOLERANCE * largest_squared * (normal_x * normal_x + normal_y * normal_y + normal_z * normal_z);
		if !is_flat && origin_side * opposite_side > 0.0 {
			continue;
		}
		compute_triangle_barycentric(a_x, a_y, a_z, b_x, b_y, b_z, c_x, c_y, c_z, &mut work.barycentric);
		let closest_x = work.barycentric[0] * a_x + work.barycentric[1] * b_x + work.barycentric[2] * c_x;
		let closest_y = work.barycentric[0] * a_y + work.barycentric[1] * b_y + work.barycentric[2] * c_y;
		let closest_z = work.barycentric[0] * a_z + work.barycentric[1] * b_z + work.barycentric[2] * c_z;
		let distance_squared = closest_x * closest_x + closest_y * closest_y + closest_z * closest_z;
		if distance_squared < best_distance {
			best_distance = distance_squared;
			best_face = face;
			work.best_barycentric[0] = work.barycentric[0];
			work.best_barycentric[1] = work.barycentric[1];
			work.best_barycentric[2] = work.barycentric[2];
		}
	}
	if best_face == NO_INDEX {
		return;
	}
	let weight0 = work.best_barycentric[0];
	let weight1 = work.best_barycentric[1];
	let weight2 = work.best_barycentric[2];
	keep_simplex_points(work, TETRAHEDRON_FACES[best_face * 4], TETRAHEDRON_FACES[best_face * 4 + 1], TETRAHEDRON_FACES[best_face * 4 + 2], weight0, weight1, weight2);
}

//==============================================================================
/// 심플렉스에서 고른 점만 앞으로 모으기. (무게가 0 인 점과 -1 은 뺀다)
//==============================================================================
fn keep_simplex_points(work: &mut DistanceWork3D, first: usize, second: usize, third: usize, weight0: f64, weight1: f64, weight2: f64) {
	// 원래 차례(번호가 작은 것부터)로 모아야 덮어쓰지 않는다.
	let mut count = 0;
	for slot in 0..4 {
		let mut weight = 0.0;
		if slot == first {
			weight = weight0;
		}
		else if slot == second {
			weight = weight1;
		}
		else if slot == third {
			weight = weight2;
		}
		if !(weight > 0.0) {
			continue;
		}
		if count != slot {
			for axis in 0..3 {
				work.points_a[count * 3 + axis] = work.points_a[slot * 3 + axis];
				work.points_b[count * 3 + axis] = work.points_b[slot * 3 + axis];
				work.points[count * 3 + axis] = work.points[slot * 3 + axis];
			}
			work.index_a[count] = work.index_a[slot];
			work.index_b[count] = work.index_b[slot];
		}
		work.weights[count] = weight;
		count += 1;
	}
	work.count = count;
}

//==============================================================================
/// 방향으로 가장 먼 점의 번호.
//==============================================================================
pub(crate) fn find_support(vertices: &[f64], vertex_count: usize, direction_x: f64, direction_y: f64, direction_z: f64) -> usize {
	let mut best_index = 0;
	let mut best_value = vertices[0] * direction_x + vertices[1] * direction_y + vertices[2] * direction_z;
	for index in 1..vertex_count {
		let value = vertices[index * 3] * direction_x + vertices[index * 3 + 1] * direction_y + vertices[index * 3 + 2] * direction_z;
		if value > best_value {
			best_value = value;
			best_index = index;
		}
	}
	best_index
}

//==============================================================================
/// 두 점 무리의 거리. (겹치면 distance 가 0, B 는 offset 만큼 옮겨 본다)
/// - 답은 work 의 distance, normal(A 에서 B 로), pointA, pointB 다. 겹쳤을 때 normal 은 0 이다.
//==============================================================================
pub(crate) fn compute_distance(vertices_a: &[f64], vertex_count_a: usize, vertices_b: &[f64], vertex_count_b: usize, offset_x: f64, offset_y: f64, offset_z: f64, work: &mut DistanceWork3D) {
	work.count = 0;
	let mut support_a = 0;
	let mut support_b = 0;
	let mut largest_squared = 0.0;
	let mut closest_x = 0.0;
	let mut closest_y = 0.0;
	let mut closest_z = 0.0;
	let mut closest_squared = 0.0;
	let mut is_overlapped = false;
	for iteration in 0..MAXIMUM_DISTANCE_ITERATIONS {
		let slot = work.count;
		let base = slot * 3;
		work.index_a[slot] = support_a;
		work.index_b[slot] = support_b;
		for axis in 0..3 {
			work.points_a[base + axis] = vertices_a[support_a * 3 + axis];
			work.points_b[base + axis] = vertices_b[support_b * 3 + axis];
		}
		work.points_b[base] += offset_x;
		work.points_b[base + 1] += offset_y;
		work.points_b[base + 2] += offset_z;
		let new_x = work.points_a[base] - work.points_b[base];
		let new_y = work.points_a[base + 1] - work.points_b[base + 1];
		let new_z = work.points_a[base + 2] - work.points_b[base + 2];
		work.points[base] = new_x;
		work.points[base + 1] = new_y;
		work.points[base + 2] = new_z;
		work.count = slot + 1;
		largest_squared = js_max(largest_squared, new_x * new_x + new_y * new_y + new_z * new_z);

		reduce_simplex(work, largest_squared);
		if work.count == 4 {
			is_overlapped = true;
			break;
		}
		closest_x = 0.0;
		closest_y = 0.0;
		closest_z = 0.0;
		for index in 0..work.count {
			closest_x += work.weights[index] * work.points[index * 3];
			closest_y += work.weights[index] * work.points[index * 3 + 1];
			closest_z += work.weights[index] * work.points[index * 3 + 2];
		}
		let previous_squared = closest_squared;
		closest_squared = closest_x * closest_x + closest_y * closest_y + closest_z * closest_z;
		if closest_squared <= 1e-22 * largest_squared {
			is_overlapped = true;
			break;
		}
		if iteration > 0 && closest_squared >= previous_squared {
			// 더 가까워지지 않으면 남은 것은 반올림 오차다.
			break;
		}

		// 원점 쪽으로 더 나아갈 점. (A - B 에서 -closest 방향의 끝)
		support_a = find_support(vertices_a, vertex_count_a, -closest_x, -closest_y, -closest_z);
		support_b = find_support(vertices_b, vertex_count_b, closest_x, closest_y, closest_z);
		let mut is_duplicate = false;
		for index in 0..work.count {
			if work.index_a[index] == support_a && work.index_b[index] == support_b {
				is_duplicate = true;
			}
		}
		if is_duplicate {
			break;
		}
		let next_x = vertices_a[support_a * 3] - (vertices_b[support_b * 3] + offset_x);
		let next_y = vertices_a[support_a * 3 + 1] - (vertices_b[support_b * 3 + 1] + offset_y);
		let next_z = vertices_a[support_a * 3 + 2] - (vertices_b[support_b * 3 + 2] + offset_z);
		let progress = closest_squared - (closest_x * next_x + closest_y * next_y + closest_z * next_z);
		if progress <= 1e-13 * closest_squared {
			break;
		}
	}

	let mut point_ax = 0.0;
	let mut point_ay = 0.0;
	let mut point_az = 0.0;
	let mut point_bx = 0.0;
	let mut point_by = 0.0;
	let mut point_bz = 0.0;
	let point_count = work.count;
	for index in 0..point_count {
		let weight = if point_count == 4 {
			0.25
		}
		else {
			work.weights[index]
		};
		point_ax += weight * work.points_a[index * 3];
		point_ay += weight * work.points_a[index * 3 + 1];
		point_az += weight * work.points_a[index * 3 + 2];
		point_bx += weight * work.points_b[index * 3];
		point_by += weight * work.points_b[index * 3 + 1];
		point_bz += weight * work.points_b[index * 3 + 2];
	}
	work.point_ax = point_ax;
	work.point_ay = point_ay;
	work.point_az = point_az;
	work.point_bx = point_bx;
	work.point_by = point_by;
	work.point_bz = point_bz;
	if is_overlapped {
		work.distance = 0.0;
		work.normal_x = 0.0;
		work.normal_y = 0.0;
		work.normal_z = 0.0;
		return;
	}
	let distance = closest_squared.sqrt();
	work.distance = distance;
	work.normal_x = -closest_x / distance;
	work.normal_y = -closest_y / distance;
	work.normal_z = -closest_z / distance;
}

//==============================================================================
/// B 를 옮기며 A 에 맞닿는 때 찾기. (맞으면 참, 돌지 않는 쓸기)
/// - radius 는 두 모양의 반지름 합이다. 답은 work 의 fraction, normal(A 의 바깥쪽), pointA(A 점 무리 위의 점)다.
/// - 처음부터 겹쳤으면 fraction 0, normal 은 옮기는 방향의 반대다. 닿기만 했으면 다가갈 때만 맞은 것으로 친다.
//==============================================================================
pub(crate) fn cast_points(vertices_a: &[f64], vertex_count_a: usize, vertices_b: &[f64], vertex_count_b: usize, radius: f64, translation_x: f64, translation_y: f64, translation_z: f64, maximum_fraction: f64, skin: f64, is_mover: bool, work: &mut DistanceWork3D) -> bool {
	let target = js_max(radius, skin);
	let tolerance = CAST_TOLERANCE * target;
	let mut fraction = 0.0;
	for iteration in 0..MAXIMUM_CAST_ITERATIONS {
		compute_distance(vertices_a, vertex_count_a, vertices_b, vertex_count_b, fraction * translation_x, fraction * translation_y, fraction * translation_z, work);
		let approach = -(work.normal_x * translation_x + work.normal_y * translation_y + work.normal_z * translation_z);
		if iteration == 0 && is_mover && work.distance <= target + tolerance {
			let length = (translation_x * translation_x + translation_y * translation_y + translation_z * translation_z).sqrt();
			work.fraction = 0.0;
			return approach > MOVER_APPROACH * length;
		}
		if iteration == 0 && !is_mover {
			let contact_distance = if radius > 0.0 {
				radius - 0.0001 * radius
			}
			else {
				0.0
			};
			if work.distance <= contact_distance {
				let length = (translation_x * translation_x + translation_y * translation_y + translation_z * translation_z).sqrt();
				work.fraction = 0.0;
				work.normal_x = if length > 0.0 {
					-translation_x / length
				}
				else {
					0.0
				};
				work.normal_y = if length > 0.0 {
					-translation_y / length
				}
				else {
					0.0
				};
				work.normal_z = if length > 0.0 {
					-translation_z / length
				}
				else {
					0.0
				};
				return true;
			}
		}
		if !(approach > 0.0) {
			return false;
		}
		let remaining = work.distance - target;
		if remaining <= tolerance || iteration == MAXIMUM_CAST_ITERATIONS - 1 {
			if radius <= 0.0 {
				fraction = fraction + work.distance / approach;
			}
			else {
				fraction = fraction + js_max(0.0, remaining) / approach;
			}
			if fraction > maximum_fraction {
				return false;
			}
			work.fraction = js_max(0.0, fraction);
			return true;
		}
		fraction = fraction + remaining / approach;
		if fraction > maximum_fraction + (if radius <= 0.0 { 0.0 } else { tolerance }) {
			return false;
		}
	}
	false
}
