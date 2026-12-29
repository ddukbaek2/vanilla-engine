//==============================================================================
//! 볼록 점 무리 사이의 거리와 쓸기. (안에서 쓴다, 공개 API 아님)
//! - 원본 src/physics2d/distance2d.js 와 같은 셈, 같은 차례다.
//! - 거리는 GJK 다. (Gilbert, Johnson, Keerthi 1988, 심플렉스마다 원점에 가장 가까운 부분만 남긴다)
//!   원은 점 하나, 캡슐과 선분은 점 둘, 다각형은 꼭짓점이고 반지름은 쓰는 쪽이 뺀다.
//! - 쓸기는 보수적 전진이다. 옮기는 동안의 거리는 시간에 대해 볼록해서, 거리를 다가가는 속력으로 나눈 만큼 나아가기를 되풀이하면 지나치지 않고 맞닿는 때에 모인다.
//! - 점 무리는 vertex_x, vertex_y, point_count 를 가진 것(WorldShape2D)이다.
//==============================================================================
use super::body2d::NO_INDEX;
use super::narrowphase2d::WorldShape2D;
use crate::base::jsmath::js_max;

/// GJK 가 도는 최대 수.
const MAXIMUM_DISTANCE_ITERATIONS: usize = 32;
/// 쓸기가 도는 최대 수.
const MAXIMUM_CAST_ITERATIONS: usize = 48;
/// 쓸기가 맞닿았다고 보는 남은 거리의 비율. (목표 거리에 대한)
const CAST_TOLERANCE: f64 = 0.0000001;
/// 삼각형이 납작하다고 보는 높이의 제곱. (가장 먼 점까지의 거리의 제곱에 대한 비율, 반올림 오차의 백 배쯤)
const FLAT_TRIANGLE_TOLERANCE: f64 = 1e-28;
/// 이미 닿은 채 옮길 때, 다가가는 속력이 옮기는 빠르기의 이 비율을 넘어야 막는다.
pub(crate) const MOVER_APPROACH: f64 = 0.000001;

//==============================================================================
/// 거리 셈의 자리와 답.
//==============================================================================
#[derive(Clone, Debug, Default)]
pub(crate) struct DistanceWork2D {
	count: usize,
	points_a: [f64; 6],
	points_b: [f64; 6],
	points: [f64; 6],
	weights: [f64; 3],
	index_a: [usize; 3],
	index_b: [usize; 3],
	/// 거리. (답)
	pub(crate) distance: f64,
	pub(crate) normal_x: f64,
	pub(crate) normal_y: f64,
	pub(crate) point_a_x: f64,
	pub(crate) point_a_y: f64,
	pub(crate) point_b_x: f64,
	pub(crate) point_b_y: f64,
	/// 쓸기의 몫. (답)
	pub(crate) fraction: f64,
}

//==============================================================================
/// 원점에 가장 가까운 선분 위의 몫. (0 이면 첫 점, 1 이면 둘째 점)
//==============================================================================
fn compute_origin_fraction(a_x: f64, a_y: f64, b_x: f64, b_y: f64) -> f64 {
	let edge_x = b_x - a_x;
	let edge_y = b_y - a_y;
	let length_squared = edge_x * edge_x + edge_y * edge_y;
	let projection = -(edge_x * a_x + edge_y * a_y);
	if projection <= 0.0 || !(length_squared > 0.0) {
		return 0.0;
	}
	if projection >= length_squared {
		return 1.0;
	}
	projection / length_squared
}

//==============================================================================
/// 심플렉스에서 고른 두 점만 앞으로 모으기. (무게가 0 인 점은 뺀다, first 가 second 보다 작다)
//==============================================================================
fn keep_simplex_edge(work: &mut DistanceWork2D, first: usize, second: usize, fraction: f64) {
	let mut count = 0;
	for slot in [first, second] {
		let weight = if slot == first {
			1.0 - fraction
		}
		else {
			fraction
		};
		if !(weight > 0.0) {
			continue;
		}
		if count != slot {
			for axis in 0..2 {
				work.points_a[count * 2 + axis] = work.points_a[slot * 2 + axis];
				work.points_b[count * 2 + axis] = work.points_b[slot * 2 + axis];
				work.points[count * 2 + axis] = work.points[slot * 2 + axis];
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
/// 심플렉스에서 원점에 가장 가까운 부분만 남기기. (셋이 원점을 감싸면 셋 그대로)
/// - 세 점이 한 줄이면(면끼리 마주 본 때) 안팎을 가를 수 없어 세 변을 모두 견준다. 반올림 오차의 부호를 믿으면 가까운 변을 건너뛴다.
//==============================================================================
fn reduce_simplex(work: &mut DistanceWork2D, largest_squared: f64) {
	let points = work.points;
	if work.count == 1 {
		work.weights[0] = 1.0;
		return;
	}
	if work.count == 2 {
		let fraction = compute_origin_fraction(points[0], points[1], points[2], points[3]);
		keep_simplex_edge(work, 0, 1, fraction);
		return;
	}
	let mut best_distance = f64::MAX;
	let mut best_first = NO_INDEX;
	let mut best_second = NO_INDEX;
	let mut best_fraction = 0.0;
	for edge in 0..3 {
		let first = if edge == 2 {
			1
		}
		else {
			0
		};
		let second = if edge == 0 {
			1
		}
		else {
			2
		};
		let opposite = 3 - first - second;
		let a_x = points[first * 2];
		let a_y = points[first * 2 + 1];
		let b_x = points[second * 2];
		let b_y = points[second * 2 + 1];
		let edge_x = b_x - a_x;
		let edge_y = b_y - a_y;
		let origin_side = edge_y * a_x - edge_x * a_y;
		let opposite_side = edge_x * (points[opposite * 2 + 1] - a_y) - edge_y * (points[opposite * 2] - a_x);
		let is_flat = opposite_side * opposite_side <= FLAT_TRIANGLE_TOLERANCE * largest_squared * (edge_x * edge_x + edge_y * edge_y);
		if !is_flat && origin_side * opposite_side > 0.0 {
			continue;
		}
		let fraction = compute_origin_fraction(a_x, a_y, b_x, b_y);
		let closest_x = (1.0 - fraction) * a_x + fraction * b_x;
		let closest_y = (1.0 - fraction) * a_y + fraction * b_y;
		let distance_squared = closest_x * closest_x + closest_y * closest_y;
		if distance_squared < best_distance {
			best_distance = distance_squared;
			best_first = first;
			best_second = second;
			best_fraction = fraction;
		}
	}
	if best_first == NO_INDEX {
		return;
	}
	keep_simplex_edge(work, best_first, best_second, best_fraction);
}

//==============================================================================
/// 방향으로 가장 먼 점의 번호.
//==============================================================================
fn find_support(shape: &WorldShape2D, direction_x: f64, direction_y: f64) -> usize {
	let mut best_index = 0;
	let mut best_value = shape.vertex_x[0] * direction_x + shape.vertex_y[0] * direction_y;
	for index in 1..shape.point_count {
		let value = shape.vertex_x[index] * direction_x + shape.vertex_y[index] * direction_y;
		if value > best_value {
			best_value = value;
			best_index = index;
		}
	}
	best_index
}

//==============================================================================
/// 두 점 무리의 거리. (겹치면 distance 가 0, B 는 offset 만큼 옮겨 본다)
/// - 답은 work 의 distance, normal(A 에서 B 로), point_a, point_b 다. 겹쳤을 때 normal 은 0 이다.
//==============================================================================
pub(crate) fn compute_distance(shape_a: &WorldShape2D, shape_b: &WorldShape2D, offset_x: f64, offset_y: f64, work: &mut DistanceWork2D) {
	work.count = 0;
	let mut support_a = 0;
	let mut support_b = 0;
	let mut largest_squared: f64 = 0.0;
	let mut closest_x = 0.0;
	let mut closest_y = 0.0;
	let mut closest_squared = 0.0;
	let mut is_overlapped = false;
	for iteration in 0..MAXIMUM_DISTANCE_ITERATIONS {
		let slot = work.count;
		let base = slot * 2;
		work.index_a[slot] = support_a;
		work.index_b[slot] = support_b;
		work.points_a[base] = shape_a.vertex_x[support_a];
		work.points_a[base + 1] = shape_a.vertex_y[support_a];
		work.points_b[base] = shape_b.vertex_x[support_b] + offset_x;
		work.points_b[base + 1] = shape_b.vertex_y[support_b] + offset_y;
		let new_x = work.points_a[base] - work.points_b[base];
		let new_y = work.points_a[base + 1] - work.points_b[base + 1];
		work.points[base] = new_x;
		work.points[base + 1] = new_y;
		work.count = slot + 1;
		largest_squared = js_max(largest_squared, new_x * new_x + new_y * new_y);
		reduce_simplex(work, largest_squared);
		if work.count == 3 {
			is_overlapped = true;
			break;
		}
		closest_x = 0.0;
		closest_y = 0.0;
		for index in 0..work.count {
			closest_x += work.weights[index] * work.points[index * 2];
			closest_y += work.weights[index] * work.points[index * 2 + 1];
		}
		let previous_squared = closest_squared;
		closest_squared = closest_x * closest_x + closest_y * closest_y;
		if closest_squared <= 1e-22 * largest_squared {
			is_overlapped = true;
			break;
		}
		if iteration > 0 && closest_squared >= previous_squared {
			// 더 가까워지지 않으면 남은 것은 반올림 오차다.
			break;
		}
		// 원점 쪽으로 더 나아갈 점. (A - B 에서 -closest 방향의 끝)
		support_a = find_support(shape_a, -closest_x, -closest_y);
		support_b = find_support(shape_b, closest_x, closest_y);
		let mut is_duplicate = false;
		for index in 0..work.count {
			if work.index_a[index] == support_a && work.index_b[index] == support_b {
				is_duplicate = true;
			}
		}
		if is_duplicate {
			break;
		}
		let next_x = shape_a.vertex_x[support_a] - (shape_b.vertex_x[support_b] + offset_x);
		let next_y = shape_a.vertex_y[support_a] - (shape_b.vertex_y[support_b] + offset_y);
		let progress = closest_squared - (closest_x * next_x + closest_y * next_y);
		if progress <= 1e-13 * closest_squared {
			break;
		}
	}
	let mut point_a_x = 0.0;
	let mut point_a_y = 0.0;
	let mut point_b_x = 0.0;
	let mut point_b_y = 0.0;
	let point_count = work.count;
	for index in 0..point_count {
		let weight = if point_count == 3 {
			1.0 / 3.0
		}
		else {
			work.weights[index]
		};
		point_a_x += weight * work.points_a[index * 2];
		point_a_y += weight * work.points_a[index * 2 + 1];
		point_b_x += weight * work.points_b[index * 2];
		point_b_y += weight * work.points_b[index * 2 + 1];
	}
	work.point_a_x = point_a_x;
	work.point_a_y = point_a_y;
	work.point_b_x = point_b_x;
	work.point_b_y = point_b_y;
	if is_overlapped {
		work.distance = 0.0;
		work.normal_x = 0.0;
		work.normal_y = 0.0;
		return;
	}
	let distance = closest_squared.sqrt();
	work.distance = distance;
	work.normal_x = -closest_x / distance;
	work.normal_y = -closest_y / distance;
}

//==============================================================================
/// B 를 옮기며 A 에 맞닿는 때 찾기. (맞으면 참, 돌지 않는 쓸기)
/// - radius 는 두 모양의 반지름 합이다. 답은 work 의 fraction, normal(A 의 바깥쪽), point_a(A 점 무리 위의 점)다.
/// - 처음부터 겹쳤으면 fraction 0, normal 은 옮기는 방향의 반대다. 닿기만 했으면 다가갈 때만 맞은 것으로 친다.
//==============================================================================
pub(crate) fn cast_points(shape_a: &WorldShape2D, shape_b: &WorldShape2D, radius: f64, translation_x: f64, translation_y: f64, maximum_fraction: f64, skin: f64, is_mover: bool, work: &mut DistanceWork2D) -> bool {
	let target = js_max(radius, skin);
	let tolerance = CAST_TOLERANCE * target;
	let length = (translation_x * translation_x + translation_y * translation_y).sqrt();
	let mut fraction = 0.0;
	for iteration in 0..MAXIMUM_CAST_ITERATIONS {
		compute_distance(shape_a, shape_b, fraction * translation_x, fraction * translation_y, work);
		let distance = work.distance;
		let approach = -(work.normal_x * translation_x + work.normal_y * translation_y);
		if iteration == 0 && is_mover && distance <= target + tolerance {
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
			if distance <= contact_distance {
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
				return true;
			}
		}
		if !(approach > 0.0) {
			return false;
		}
		let remaining = distance - target;
		if remaining <= tolerance || iteration == MAXIMUM_CAST_ITERATIONS - 1 {
			if radius <= 0.0 {
				fraction += distance / approach;
			}
			else {
				fraction += js_max(0.0, remaining) / approach;
			}
			if fraction > maximum_fraction {
				return false;
			}
			work.fraction = js_max(0.0, fraction);
			return true;
		}
		fraction += remaining / approach;
		let allowance = if radius <= 0.0 {
			0.0
		}
		else {
			tolerance
		};
		if fraction > maximum_fraction + allowance {
			return false;
		}
	}
	false
}
