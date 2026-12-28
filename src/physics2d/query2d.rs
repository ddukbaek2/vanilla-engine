//==============================================================================
//! 모양에 대한 질의. (광선, 모양 쓸기, 겹침, 맞닿는 때, 안에서 쓴다, 공개 API 아님)
//! - 원본 src/physics2d/query2d.js 와 같은 셈, 같은 차례다.
//==============================================================================
use super::body2d::NO_INDEX;
use super::distance2d::{cast_points, compute_distance, DistanceWork2D, MOVER_APPROACH};
use super::geometry2d::ShapeType2D;
use super::narrowphase2d::{classify_chain_normal, compute_segment_distance, ChainNormal2D, WorldShape2D};
use super::shape2d::Shape2D;
use crate::base::jsmath::{js_max, js_min};

/// 맞닿는 때 찾기가 도는 최대 수.
const MAXIMUM_IMPACT_ITERATIONS: usize = 32;
/// 겉면에서 쏜 광선을 반올림 오차만큼 봐주는 비율. (둥근 반지름에 대한)
const SURFACE_TOLERANCE: f64 = 0.000000001;

//==============================================================================
/// 질의의 자리와 답.
//==============================================================================
#[derive(Clone, Debug)]
pub(crate) struct QueryWork2D {
	pub(crate) distance: DistanceWork2D,
	/// 옮긴 꼭짓점 자리.
	moved: WorldShape2D,
	/// 모양 속의 작은 원.
	core: WorldShape2D,
	pub(crate) fraction: f64,
	pub(crate) point_x: f64,
	pub(crate) point_y: f64,
	pub(crate) normal_x: f64,
	pub(crate) normal_y: f64,
}

impl QueryWork2D {
	//==============================================================================
	/// 생성.
	//==============================================================================
	pub(crate) fn new() -> QueryWork2D {
		QueryWork2D {
			distance: DistanceWork2D::default(),
			moved: WorldShape2D::new(),
			core: WorldShape2D::new(),
			fraction: 0.0,
			point_x: 0.0,
			point_y: 0.0,
			normal_x: 0.0,
			normal_y: 0.0,
		}
	}
}

//==============================================================================
/// 답 쓰기.
//==============================================================================
fn write_hit(work: &mut QueryWork2D, fraction: f64, point_x: f64, point_y: f64, normal_x: f64, normal_y: f64) {
	work.fraction = fraction;
	work.point_x = point_x;
	work.point_y = point_y;
	work.normal_x = normal_x;
	work.normal_y = normal_y;
}

//==============================================================================
/// 광선과 모양. (모양 속에서 시작하면 맞지 않는다, 겉면에서 안으로 쏘면 몫 0 으로 맞는다)
//==============================================================================
pub(crate) fn ray_cast_shape(shape: &WorldShape2D, origin_x: f64, origin_y: f64, translation_x: f64, translation_y: f64, maximum_fraction: f64, work: &mut QueryWork2D) -> bool {
	if shape.shape_type == ShapeType2D::Circle {
		return ray_cast_circle(shape.center_x, shape.center_y, shape.radius, origin_x, origin_y, translation_x, translation_y, maximum_fraction, work);
	}
	if shape.shape_type == ShapeType2D::Segment {
		return ray_cast_segment(shape, origin_x, origin_y, translation_x, translation_y, maximum_fraction, work);
	}
	if shape.radius > 0.0 {
		return ray_cast_rounded(shape, origin_x, origin_y, translation_x, translation_y, maximum_fraction, work);
	}
	// 다각형. (변마다 들어가고 나오는 몫을 좁힌다, Cyrus-Beck)
	let mut lower: f64 = 0.0;
	let mut upper = maximum_fraction;
	let mut hit_index = NO_INDEX;
	for index in 0..shape.count {
		let normal_x = shape.normal_x[index];
		let normal_y = shape.normal_y[index];
		let numerator = normal_x * (shape.vertex_x[index] - origin_x) + normal_y * (shape.vertex_y[index] - origin_y);
		let denominator = normal_x * translation_x + normal_y * translation_y;
		if denominator == 0.0 {
			if numerator < 0.0 {
				return false;
			}
		}
		else if denominator < 0.0 && (numerator < lower * denominator || (numerator == 0.0 && hit_index == NO_INDEX)) {
			lower = numerator / denominator;
			hit_index = index;
		}
		else if denominator > 0.0 && numerator < upper * denominator {
			upper = numerator / denominator;
		}
		if upper < lower {
			return false;
		}
	}
	if hit_index == NO_INDEX {
		return false;
	}
	lower = js_max(0.0, lower);
	write_hit(work, lower, origin_x + lower * translation_x, origin_y + lower * translation_y, shape.normal_x[hit_index], shape.normal_y[hit_index]);
	true
}

//==============================================================================
/// 광선과 원.
//==============================================================================
fn ray_cast_circle(center_x: f64, center_y: f64, radius: f64, origin_x: f64, origin_y: f64, translation_x: f64, translation_y: f64, maximum_fraction: f64, work: &mut QueryWork2D) -> bool {
	let offset_x = origin_x - center_x;
	let offset_y = origin_y - center_y;
	let length_squared = translation_x * translation_x + translation_y * translation_y;
	let approach = offset_x * translation_x + offset_y * translation_y;
	let excess = offset_x * offset_x + offset_y * offset_y - radius * radius;
	if excess < 0.0 || !(approach < 0.0) {
		return false;
	}
	// 광선 위에서 원 중심에 가장 가까운 점.
	let nearest = -approach / length_squared;
	let closest_x = offset_x + nearest * translation_x;
	let closest_y = offset_y + nearest * translation_y;
	let remainder = radius * radius - (closest_x * closest_x + closest_y * closest_y);
	if remainder < 0.0 {
		return false;
	}
	let fraction = js_max(0.0, nearest - (remainder / length_squared).sqrt());
	if fraction > maximum_fraction {
		return false;
	}
	let point_x = origin_x + fraction * translation_x;
	let point_y = origin_y + fraction * translation_y;
	let normal_x = point_x - center_x;
	let normal_y = point_y - center_y;
	let length = (normal_x * normal_x + normal_y * normal_y).sqrt();
	write_hit(work, fraction, point_x, point_y, normal_x / length, normal_y / length);
	true
}

//==============================================================================
/// 광선과 선분. (법선은 광선 쪽, 한쪽만 막는 사슬은 뒤에서 쏜 광선이 지나간다)
//==============================================================================
fn ray_cast_segment(shape: &WorldShape2D, origin_x: f64, origin_y: f64, translation_x: f64, translation_y: f64, maximum_fraction: f64, work: &mut QueryWork2D) -> bool {
	let normal_x = shape.normal_x[0];
	let normal_y = shape.normal_y[0];
	let numerator = normal_x * (shape.vertex_x[0] - origin_x) + normal_y * (shape.vertex_y[0] - origin_y);
	let denominator = normal_x * translation_x + normal_y * translation_y;
	if denominator == 0.0 || (shape.is_chain && shape.is_one_sided && denominator > 0.0) {
		return false;
	}
	let fraction = numerator / denominator;
	if !(fraction >= 0.0 && fraction <= maximum_fraction) {
		return false;
	}
	let point_x = origin_x + fraction * translation_x;
	let point_y = origin_y + fraction * translation_y;
	let edge_x = shape.vertex_x[1] - shape.vertex_x[0];
	let edge_y = shape.vertex_y[1] - shape.vertex_y[0];
	let along = (point_x - shape.vertex_x[0]) * edge_x + (point_y - shape.vertex_y[0]) * edge_y;
	if along < 0.0 || along > edge_x * edge_x + edge_y * edge_y {
		return false;
	}
	let sign = if denominator < 0.0 {
		1.0
	}
	else {
		-1.0
	};
	write_hit(work, js_max(0.0, fraction), point_x, point_y, sign * normal_x, sign * normal_y);
	true
}

//==============================================================================
/// 광선과 둥근 모양. (캡슐과 모서리가 둥근 다각형, 반지름만큼 민 변과 꼭짓점의 원 가운데 가장 먼저 맞는 것)
//==============================================================================
fn ray_cast_rounded(shape: &WorldShape2D, origin_x: f64, origin_y: f64, translation_x: f64, translation_y: f64, maximum_fraction: f64, work: &mut QueryWork2D) -> bool {
	let is_inside = is_point_in_rounded(shape, origin_x, origin_y);
	if is_inside {
		return false;
	}
	let mut best_fraction = maximum_fraction;
	let mut is_hit = false;
	for index in 0..shape.count {
		let next_index = if index + 1 < shape.count {
			index + 1
		}
		else {
			0
		};
		let normal_x = shape.normal_x[index];
		let normal_y = shape.normal_y[index];
		let start_x = shape.vertex_x[index] + shape.radius * normal_x;
		let start_y = shape.vertex_y[index] + shape.radius * normal_y;
		let numerator = normal_x * (start_x - origin_x) + normal_y * (start_y - origin_y);
		let denominator = normal_x * translation_x + normal_y * translation_y;
		if denominator < 0.0 && numerator <= SURFACE_TOLERANCE * shape.radius {
			let fraction = js_max(0.0, numerator / denominator);
			let point_x = origin_x + fraction * translation_x;
			let point_y = origin_y + fraction * translation_y;
			let edge_x = shape.vertex_x[next_index] - shape.vertex_x[index];
			let edge_y = shape.vertex_y[next_index] - shape.vertex_y[index];
			let along = (point_x - start_x) * edge_x + (point_y - start_y) * edge_y;
			if fraction <= best_fraction && along >= 0.0 && along <= edge_x * edge_x + edge_y * edge_y {
				best_fraction = fraction;
				is_hit = true;
				write_hit(work, fraction, point_x, point_y, normal_x, normal_y);
			}
		}
		let previous_fraction = work.fraction;
		let previous_point_x = work.point_x;
		let previous_point_y = work.point_y;
		let previous_normal_x = work.normal_x;
		let previous_normal_y = work.normal_y;
		let is_circle_hit = ray_cast_circle(shape.vertex_x[index], shape.vertex_y[index], shape.radius, origin_x, origin_y, translation_x, translation_y, best_fraction, work);
		if is_circle_hit && (!is_hit || work.fraction < best_fraction) {
			best_fraction = work.fraction;
			is_hit = true;
		}
		else if is_circle_hit {
			write_hit(work, previous_fraction, previous_point_x, previous_point_y, previous_normal_x, previous_normal_y);
		}
	}
	is_hit
}

//==============================================================================
/// 점이 둥근 모양 속에 있는지. (겉면 위는 밖으로 본다)
//==============================================================================
fn is_point_in_rounded(shape: &WorldShape2D, point_x: f64, point_y: f64) -> bool {
	let mut is_inside = shape.count >= 3;
	for index in 0..shape.count {
		if !is_inside {
			break;
		}
		let height = shape.normal_x[index] * (point_x - shape.vertex_x[index]) + shape.normal_y[index] * (point_y - shape.vertex_y[index]);
		is_inside = height < 0.0;
	}
	if is_inside {
		return true;
	}
	let radius_squared = shape.radius * shape.radius;
	for index in 0..shape.count {
		let next_index = if index + 1 < shape.count {
			index + 1
		}
		else {
			0
		};
		let [_, _, distance_squared] = compute_segment_distance(shape.vertex_x[index], shape.vertex_y[index], shape.vertex_x[next_index], shape.vertex_y[next_index], point_x, point_y, point_x, point_y);
		if distance_squared < radius_squared {
			return true;
		}
	}
	false
}

//==============================================================================
/// 볼록 모양을 옮기며 모양에 맞닿는 때 찾기. (맞으면 참, 답은 work 의 fraction, point, normal)
/// - is_mover 면 캐릭터 이동기의 쓸기다. 이미 닿아 있으면 다가갈 때만 막는다.
//==============================================================================
pub(crate) fn cast_shape_on_shape(shape: &WorldShape2D, moving: &WorldShape2D, translation_x: f64, translation_y: f64, maximum_fraction: f64, skin: f64, is_mover: bool, work: &mut QueryWork2D) -> bool {
	let speed = if shape.is_chain {
		shape.normal_x[0] * translation_x + shape.normal_y[0] * translation_y
	}
	else {
		0.0
	};
	let height = if shape.is_chain {
		shape.normal_x[0] * (moving.center_x - shape.vertex_x[0]) + shape.normal_y[0] * (moving.center_y - shape.vertex_y[0])
	}
	else {
		0.0
	};
	if shape.is_chain && shape.is_one_sided && (height < 0.0 || speed > 0.0) {
		return false;
	}
	let is_hit = cast_points(shape, moving, shape.radius + moving.radius, translation_x, translation_y, maximum_fraction, skin, is_mover, &mut work.distance);
	if !is_hit {
		return false;
	}
	let mut normal_x = work.distance.normal_x;
	let mut normal_y = work.distance.normal_y;
	if shape.is_chain && (is_mover || work.distance.fraction > 0.0) {
		// 이웃 선분과의 이음매에 맞은 기운 법선은 면 법선으로.
		let kind = classify_chain_normal(shape, normal_x, normal_y, moving.center_x, moving.center_y);
		if kind == ChainNormal2D::Front || kind == ChainNormal2D::Back {
			let edge = if kind == ChainNormal2D::Front {
				0
			}
			else {
				1
			};
			normal_x = shape.normal_x[edge];
			normal_y = shape.normal_y[edge];
			// 면을 따라 옮기는 중이면 이음매는 막지 않는다.
			let length = (translation_x * translation_x + translation_y * translation_y).sqrt();
			if is_mover && !(-(normal_x * translation_x + normal_y * translation_y) > MOVER_APPROACH * length) {
				return false;
			}
		}
	}
	let fraction = work.distance.fraction;
	let point_x = work.distance.point_a_x + shape.radius * work.distance.normal_x;
	let point_y = work.distance.point_a_y + shape.radius * work.distance.normal_y;
	write_hit(work, fraction, point_x, point_y, normal_x, normal_y);
	true
}

//==============================================================================
/// 볼록 모양이 모양과 겹치는지. (닿기만 한 것은 겹친 것이 아니다)
//==============================================================================
pub(crate) fn is_shape_overlapped(other: &WorldShape2D, shape: &WorldShape2D, work: &mut QueryWork2D) -> bool {
	compute_distance(other, shape, 0.0, 0.0, &mut work.distance);
	let radius = other.radius + shape.radius;
	if radius > 0.0 {
		work.distance.distance < radius
	}
	else {
		work.distance.distance == 0.0
	}
}

//==============================================================================
/// 모양의 꼭짓점을 법선에 비춘 가장 작은 값.
//==============================================================================
pub(crate) fn project_minimum(shape: &WorldShape2D, normal_x: f64, normal_y: f64) -> f64 {
	let mut minimum = shape.vertex_x[0] * normal_x + shape.vertex_y[0] * normal_y;
	for index in 1..shape.point_count {
		minimum = js_min(minimum, shape.vertex_x[index] * normal_x + shape.vertex_y[index] * normal_y);
	}
	minimum
}

//==============================================================================
/// 볼록 모양이 모양에 겹친 깊이와 밀어낼 방향. (겹쳤으면 참, work 의 fraction 에 깊이, normal 에 모양의 바깥 방향, point 에 모양 위의 점)
//==============================================================================
pub(crate) fn compute_shape_penetration(other: &WorldShape2D, shape: &WorldShape2D, work: &mut QueryWork2D) -> bool {
	let is_one_sided = other.is_chain && other.is_one_sided;
	if is_one_sided && other.normal_x[0] * (shape.center_x - other.vertex_x[0]) + other.normal_y[0] * (shape.center_y - other.vertex_y[0]) < 0.0 {
		return false;
	}
	compute_distance(other, shape, 0.0, 0.0, &mut work.distance);
	let radius = other.radius + shape.radius;
	if work.distance.distance >= radius {
		return false;
	}
	if work.distance.distance > 0.0 {
		let mut normal_x = work.distance.normal_x;
		let mut normal_y = work.distance.normal_y;
		if other.is_chain {
			let kind = classify_chain_normal(other, normal_x, normal_y, shape.center_x, shape.center_y);
			if kind == ChainNormal2D::Front || kind == ChainNormal2D::Back {
				let edge = if kind == ChainNormal2D::Front {
					0
				}
				else {
					1
				};
				normal_x = other.normal_x[edge];
				normal_y = other.normal_y[edge];
			}
		}
		let fraction = radius - work.distance.distance;
		let point_x = work.distance.point_a_x + other.radius * work.distance.normal_x;
		let point_y = work.distance.point_a_y + other.radius * work.distance.normal_y;
		write_hit(work, fraction, point_x, point_y, normal_x, normal_y);
		return true;
	}
	// 뼈대까지 겹쳤으면 가장 얕은 면으로, 면이 없는 모양이면 중심에서 멀어지는 쪽으로.
	let mut best_separation = -f64::MAX;
	let mut normal_x = shape.center_x - other.center_x;
	let mut normal_y = shape.center_y - other.center_y;
	let edge_count = if is_one_sided {
		1
	}
	else {
		other.count
	};
	for index in 0..edge_count {
		let separation = project_minimum(shape, other.normal_x[index], other.normal_y[index]) - (other.vertex_x[index] * other.normal_x[index] + other.vertex_y[index] * other.normal_y[index]);
		if separation > best_separation {
			best_separation = separation;
			normal_x = other.normal_x[index];
			normal_y = other.normal_y[index];
		}
	}
	if edge_count == 0 {
		best_separation = 0.0;
		let length = (normal_x * normal_x + normal_y * normal_y).sqrt();
		if length > 0.0 {
			normal_x /= length;
			normal_y /= length;
		}
		else {
			normal_y = -1.0;
		}
	}
	let point_x = work.distance.point_a_x;
	let point_y = work.distance.point_a_y;
	write_hit(work, radius - best_separation, point_x, point_y, normal_x, normal_y);
	true
}

//==============================================================================
/// 한 걸음 동안 몸이 지나는 길. (질량 중심과 돌림)
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub(crate) struct BodySweep2D {
	pub(crate) local_center_x: f64,
	pub(crate) local_center_y: f64,
	pub(crate) start_x: f64,
	pub(crate) start_y: f64,
	pub(crate) end_x: f64,
	pub(crate) end_y: f64,
	pub(crate) start_cosine: f64,
	pub(crate) start_sine: f64,
	pub(crate) end_cosine: f64,
	pub(crate) end_sine: f64,
	/// 걸음 동안 돈 각도의 넉넉한 어림.
	pub(crate) angle: f64,
}

//==============================================================================
/// 그 몫에서 점 하나를 셈하기. (자리는 곧게, 돌림은 섞어 길이를 맞춘다)
//==============================================================================
fn move_swept_point(sweep: &BodySweep2D, fraction: f64, local_x: f64, local_y: f64, target: &mut WorldShape2D, index: usize) {
	let rest = 1.0 - fraction;
	let mut cosine = rest * sweep.start_cosine + fraction * sweep.end_cosine;
	let mut sine = rest * sweep.start_sine + fraction * sweep.end_sine;
	let length_squared = cosine * cosine + sine * sine;
	let scale = if length_squared > 0.0 {
		1.0 / length_squared.sqrt()
	}
	else {
		0.0
	};
	cosine *= scale;
	sine *= scale;
	let offset_x = local_x - sweep.local_center_x;
	let offset_y = local_y - sweep.local_center_y;
	target.vertex_x[index] = cosine * offset_x - sine * offset_y + (rest * sweep.start_x + fraction * sweep.end_x);
	target.vertex_y[index] = sine * offset_x + cosine * offset_y + (rest * sweep.start_y + fraction * sweep.end_y);
}

//==============================================================================
/// 움직이는 볼록 모양이 모양에 맞닿는 때. (보수적 전진, 닿지 않으면 maximum_fraction, 맞은 법선은 work.distance 에 남는다)
/// - 처음부터 닿아 있으면 모양 속의 작은 원(중심, core_radius 의 반)만 뚫지 않게 본다.
//==============================================================================
pub(crate) fn compute_shape_impact(shape: &WorldShape2D, moving: &Shape2D, sweep: &BodySweep2D, extent: f64, core_radius: f64, target: f64, maximum_fraction: f64, work: &mut QueryWork2D) -> f64 {
	if shape.shape_type == ShapeType2D::Segment {
		// 중심이 걸음 뒤에도 앞면에서 충분히 떨어져 있으면 뚫을 수 없다.
		let start_height = shape.normal_x[0] * (sweep.start_x - shape.vertex_x[0]) + shape.normal_y[0] * (sweep.start_y - shape.vertex_y[0]);
		let end_height = shape.normal_x[0] * (sweep.end_x - shape.vertex_x[0]) + shape.normal_y[0] * (sweep.end_y - shape.vertex_y[0]);
		if shape.is_chain && shape.is_one_sided && start_height < 0.0 {
			return maximum_fraction;
		}
		if (start_height >= 0.0 && end_height >= 0.75 * core_radius) || (start_height < 0.0 && end_height <= -0.75 * core_radius) {
			return maximum_fraction;
		}
	}
	let QueryWork2D { distance: result, moved, core, .. } = work;
	moved.count = moving.count;
	moved.point_count = moving.count.max(1);
	let path_x = sweep.end_x - sweep.start_x;
	let path_y = sweep.end_y - sweep.start_y;
	let total_radius = shape.radius + moving.radius;
	let turn_distance = sweep.angle * extent;
	let mut fraction = 0.0;
	for iteration in 0..MAXIMUM_IMPACT_ITERATIONS {
		if moving.count == 0 {
			move_swept_point(sweep, fraction, moving.center_x, moving.center_y, moved, 0);
		}
		else {
			for index in 0..moving.count {
				move_swept_point(sweep, fraction, moving.vertex_x[index], moving.vertex_y[index], moved, index);
			}
		}
		compute_distance(shape, moved, 0.0, 0.0, result);
		let separation = result.distance - total_radius;
		if separation <= 1.5 * target {
			if iteration > 0 {
				return fraction;
			}
			// 처음부터 닿아 있다. (구르거나 미끄러지는 중이면 막지 않는다)
			core.point_count = 1;
			move_swept_point(sweep, 1.0, moving.center_x, moving.center_y, core, 0);
			let end_x = core.vertex_x[0];
			let end_y = core.vertex_y[0];
			move_swept_point(sweep, 0.0, moving.center_x, moving.center_y, core, 0);
			let core_x = end_x - core.vertex_x[0];
			let core_y = end_y - core.vertex_y[0];
			let core_distance = shape.radius + 0.5 * core_radius;
			compute_distance(shape, core, 0.0, 0.0, result);
			if result.distance <= core_distance {
				// 작은 원까지 파고든 채 더 들어가려 하면 그 자리에 세운다. (중심이 넘어갔으면 막지 않는다)
				let is_entering = result.distance > 0.0 && result.normal_x * core_x + result.normal_y * core_y < 0.0;
				return if is_entering {
					0.0
				}
				else {
					maximum_fraction
				};
			}
			let is_hit = cast_points(shape, core, core_distance, core_x, core_y, maximum_fraction, target, false, result);
			return if is_hit {
				result.fraction
			}
			else {
				maximum_fraction
			};
		}
		let speed = -(result.normal_x * path_x + result.normal_y * path_y) + turn_distance;
		if !(speed > 0.0) {
			return maximum_fraction;
		}
		fraction += (separation - target) / speed;
		if fraction >= maximum_fraction {
			return maximum_fraction;
		}
	}
	fraction
}
