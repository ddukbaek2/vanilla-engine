//==============================================================================
//! 2D 물리의 좁은 단계. (안에서 쓴다, 공개 API 아님)
//! - 원본 src/physics2d/narrowphase2d.js 와 같은 셈, 같은 차례다.
//! - 모양 짝의 닿음점(매니폴드)과 점 판정을 월드 좌표에서 셈한다.
//! - 캡슐과 선분은 꼭짓점 2 개짜리 둥근 다각형으로 보고, 다각형끼리는 분리축(SAT)으로 기준 변을 고른 뒤 맞은편 변을 잘라 닿음점을 낸다.
//!   떨어진 채 꼭짓점끼리 가장 가까우면 선분 거리로 꼭짓점과 꼭짓점 사이 법선을 쓴다. (Erin Catto, GDC 2007 Contact Manifolds 와 Box2D 3 의 방식)
//==============================================================================
// 옮긴 원문: Box2D 3 의 셈에서 옮김, MIT, THIRD_PARTY_LICENSES.md
use crate::base::jsmath::js_max;
use super::geometry2d::ShapeType2D;
use super::shape2d::Shape2D;

/// 길이를 나눌 때 0 으로 보는 아주 작은 값.
const NORMALIZE_EPSILON: f64 = 1e-12;
/// 두 방향이 나란하다고 보는 코사인. (이보다 나란하면 면의 법선을 쓴다)
const FACE_ALIGNMENT: f64 = 0.9999;
/// 사슬 이음매에서 방향을 가를 때의 여유. (사인)
const CHAIN_TOLERANCE: f64 = 0.01;

//==============================================================================
/// 사슬 선분이 법선을 다루는 길. (classify_chain_normal 의 답)
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ChainNormal2D {
	/// 그대로 받는다.
	Accept,
	/// 앞면의 법선으로 바꾼다.
	Front,
	/// 뒷면의 법선으로 바꾼다.
	Back,
	/// 받지 않는다. (이웃 선분이 맡는다)
	Skip,
}

//==============================================================================
/// 월드 좌표의 모양. (매 걸음 몸의 자리로 채운다)
//==============================================================================
#[derive(Clone, Debug)]
pub(crate) struct WorldShape2D {
	pub(crate) shape_type: ShapeType2D,
	pub(crate) count: usize,
	/// 거리 셈이 보는 점의 수. (원은 1)
	pub(crate) point_count: usize,
	pub(crate) vertex_x: [f64; 8],
	pub(crate) vertex_y: [f64; 8],
	pub(crate) normal_x: [f64; 8],
	pub(crate) normal_y: [f64; 8],
	pub(crate) radius: f64,
	pub(crate) center_x: f64,
	pub(crate) center_y: f64,
	pub(crate) is_chain: bool,
	pub(crate) is_one_sided: bool,
	pub(crate) has_previous: bool,
	pub(crate) previous_x: f64,
	pub(crate) previous_y: f64,
	pub(crate) has_next: bool,
	pub(crate) next_x: f64,
	pub(crate) next_y: f64,
}

impl WorldShape2D {
	//==============================================================================
	/// 생성.
	//==============================================================================
	pub(crate) fn new() -> WorldShape2D {
		WorldShape2D {
			shape_type: ShapeType2D::Circle,
			count: 0,
			point_count: 1,
			vertex_x: [0.0; 8],
			vertex_y: [0.0; 8],
			normal_x: [0.0; 8],
			normal_y: [0.0; 8],
			radius: 0.0,
			center_x: 0.0,
			center_y: 0.0,
			is_chain: false,
			is_one_sided: false,
			has_previous: false,
			previous_x: 0.0,
			previous_y: 0.0,
			has_next: false,
			next_x: 0.0,
			next_y: 0.0,
		}
	}
}

//==============================================================================
/// 모양 자료를 몸의 자리와 회전으로 월드 모양에 채우기.
///
/// # 인자
/// - `shape_data`: ShapeData2D.
//==============================================================================
pub(crate) fn fill_world_shape(shape_data: &Shape2D, position_x: f64, position_y: f64, cosine: f64, sine: f64) -> WorldShape2D {
	let mut world_shape = WorldShape2D::new();
	world_shape.shape_type = shape_data.shape_type;
	world_shape.count = shape_data.count;
	world_shape.point_count = shape_data.count.max(1);
	world_shape.radius = shape_data.radius;
	world_shape.center_x = cosine * shape_data.center_x - sine * shape_data.center_y + position_x;
	world_shape.center_y = sine * shape_data.center_x + cosine * shape_data.center_y + position_y;
	for index in 0..shape_data.count {
		world_shape.vertex_x[index] = cosine * shape_data.vertex_x[index] - sine * shape_data.vertex_y[index] + position_x;
		world_shape.vertex_y[index] = sine * shape_data.vertex_x[index] + cosine * shape_data.vertex_y[index] + position_y;
		world_shape.normal_x[index] = cosine * shape_data.normal_x[index] - sine * shape_data.normal_y[index];
		world_shape.normal_y[index] = sine * shape_data.normal_x[index] + cosine * shape_data.normal_y[index];
	}
	if shape_data.count == 0 {
		// 원은 거리와 쓸기에서 점 하나로 본다.
		world_shape.vertex_x[0] = world_shape.center_x;
		world_shape.vertex_y[0] = world_shape.center_y;
	}
	world_shape.is_chain = shape_data.is_chain;
	if shape_data.is_chain {
		world_shape.is_one_sided = shape_data.is_one_sided;
		world_shape.has_previous = shape_data.has_previous;
		world_shape.previous_x = cosine * shape_data.previous_x - sine * shape_data.previous_y + position_x;
		world_shape.previous_y = sine * shape_data.previous_x + cosine * shape_data.previous_y + position_y;
		world_shape.has_next = shape_data.has_next;
		world_shape.next_x = cosine * shape_data.next_x - sine * shape_data.next_y + position_x;
		world_shape.next_y = sine * shape_data.next_x + cosine * shape_data.next_y + position_y;
	}
	world_shape
}

//==============================================================================
/// 닿음점 하나.
//==============================================================================
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ManifoldPoint2D {
	/// 두 겉면 사이 가운데의 월드 점.
	pub(crate) point_x: f64,
	pub(crate) point_y: f64,
	/// 겉면 사이 거리. (음수면 파고듦)
	pub(crate) separation: f64,
	/// 모양 특징 번호. (걸음 사이 웜 스타트 짝짓기)
	pub(crate) id: u32,
	pub(crate) normal_impulse: f64,
	pub(crate) tangent_impulse: f64,
	pub(crate) maximum_normal_impulse: f64,
	pub(crate) anchor_a_x: f64,
	pub(crate) anchor_a_y: f64,
	pub(crate) anchor_b_x: f64,
	pub(crate) anchor_b_y: f64,
	pub(crate) base_separation: f64,
	pub(crate) normal_mass: f64,
	pub(crate) tangent_mass: f64,
	pub(crate) relative_velocity: f64,
}

//==============================================================================
/// 매니폴드. (모양 짝의 법선과 닿음점 0 ~ 2 개, 법선은 A 에서 B 쪽)
//==============================================================================
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Manifold2D {
	pub(crate) normal_x: f64,
	pub(crate) normal_y: f64,
	pub(crate) point_count: usize,
	pub(crate) points: [ManifoldPoint2D; 2],
}

//==============================================================================
/// 매니폴드 점 하나 적기.
//==============================================================================
fn push_manifold_point(manifold: &mut Manifold2D, point_x: f64, point_y: f64, separation: f64, id: u32) {
	let manifold_point = &mut manifold.points[manifold.point_count];
	manifold_point.point_x = point_x;
	manifold_point.point_y = point_y;
	manifold_point.separation = separation;
	manifold_point.id = id;
	manifold.point_count += 1;
}

//==============================================================================
/// 두 월드 모양의 매니폴드. (A 가 원이면 B 도 원이어야 한다. 원은 늘 B 쪽, 사슬의 선분은 이웃에 맞게 고친다)
//==============================================================================
pub(crate) fn collide_shapes(shape_a: &WorldShape2D, shape_b: &WorldShape2D, speculative_distance: f64, linear_slop: f64, manifold: &mut Manifold2D) {
	manifold.point_count = 0;
	collide_shape_pair(shape_a, shape_b, speculative_distance, linear_slop, manifold);
	if shape_a.is_chain {
		filter_chain_manifold(shape_a, shape_b, false, speculative_distance, manifold);
	}
	else if shape_b.is_chain {
		filter_chain_manifold(shape_b, shape_a, true, speculative_distance, manifold);
	}
}

//==============================================================================
/// 종류에 맞는 매니폴드 고르기. (A 가 원이면 B 도 원이어야 한다. 원은 늘 B 쪽)
//==============================================================================
fn collide_shape_pair(shape_a: &WorldShape2D, shape_b: &WorldShape2D, speculative_distance: f64, linear_slop: f64, manifold: &mut Manifold2D) {
	if shape_a.shape_type == ShapeType2D::Circle {
		collide_circles(shape_a, shape_b, speculative_distance, manifold);
		return;
	}
	if shape_b.shape_type == ShapeType2D::Circle {
		if shape_a.count == 2 {
			collide_segment_and_circle(shape_a, shape_b, speculative_distance, manifold);
		}
		else {
			collide_polygon_and_circle(shape_a, shape_b, speculative_distance, manifold);
		}
		return;
	}
	if shape_a.count == 2 && shape_b.count == 2 {
		collide_segments(shape_a, shape_b, speculative_distance, linear_slop, manifold);
		return;
	}
	collide_polygons(shape_a, shape_b, speculative_distance, linear_slop, manifold);
}

//==============================================================================
/// 원과 원.
//==============================================================================
fn collide_circles(shape_a: &WorldShape2D, shape_b: &WorldShape2D, speculative_distance: f64, manifold: &mut Manifold2D) {
	let difference_x = shape_b.center_x - shape_a.center_x;
	let difference_y = shape_b.center_y - shape_a.center_y;
	let distance = (difference_x * difference_x + difference_y * difference_y).sqrt();
	let separation = distance - shape_a.radius - shape_b.radius;
	if separation > speculative_distance {
		return;
	}
	let mut normal_x = 1.0;
	let mut normal_y = 0.0;
	if distance > NORMALIZE_EPSILON {
		normal_x = difference_x / distance;
		normal_y = difference_y / distance;
	}
	let surface_a_x = shape_a.center_x + shape_a.radius * normal_x;
	let surface_a_y = shape_a.center_y + shape_a.radius * normal_y;
	let surface_b_x = shape_b.center_x - shape_b.radius * normal_x;
	let surface_b_y = shape_b.center_y - shape_b.radius * normal_y;
	manifold.normal_x = normal_x;
	manifold.normal_y = normal_y;
	push_manifold_point(manifold, 0.5 * (surface_a_x + surface_b_x), 0.5 * (surface_a_y + surface_b_y), separation, 0);
}

//==============================================================================
/// 둥근 선분(캡슐, 선분)과 원. (선분 위의 가장 가까운 점에서 원 쪽이 법선)
//==============================================================================
fn collide_segment_and_circle(shape_a: &WorldShape2D, shape_b: &WorldShape2D, speculative_distance: f64, manifold: &mut Manifold2D) {
	let edge_x = shape_a.vertex_x[1] - shape_a.vertex_x[0];
	let edge_y = shape_a.vertex_y[1] - shape_a.vertex_y[0];
	let offset_x = shape_b.center_x - shape_a.vertex_x[0];
	let offset_y = shape_b.center_y - shape_a.vertex_y[0];
	let fraction = clamp((offset_x * edge_x + offset_y * edge_y) / (edge_x * edge_x + edge_y * edge_y), 0.0, 1.0);
	let closest_x = shape_a.vertex_x[0] + fraction * edge_x;
	let closest_y = shape_a.vertex_y[0] + fraction * edge_y;
	let difference_x = shape_b.center_x - closest_x;
	let difference_y = shape_b.center_y - closest_y;
	let distance = (difference_x * difference_x + difference_y * difference_y).sqrt();
	let separation = distance - shape_a.radius - shape_b.radius;
	if separation > speculative_distance {
		return;
	}
	let mut normal_x = shape_a.normal_x[0];
	let mut normal_y = shape_a.normal_y[0];
	if distance > NORMALIZE_EPSILON {
		normal_x = difference_x / distance;
		normal_y = difference_y / distance;
	}
	manifold.normal_x = normal_x;
	manifold.normal_y = normal_y;
	let middle = 0.5 * (shape_a.radius + distance - shape_b.radius);
	push_manifold_point(manifold, closest_x + middle * normal_x, closest_y + middle * normal_y, separation, 0);
}

//==============================================================================
/// 둥근 다각형(캡슐, 선분 포함)과 원.
//==============================================================================
fn collide_polygon_and_circle(shape_a: &WorldShape2D, shape_b: &WorldShape2D, speculative_distance: f64, manifold: &mut Manifold2D) {
	let center_x = shape_b.center_x;
	let center_y = shape_b.center_y;
	let radius = shape_a.radius + shape_b.radius;
	let mut separation = f64::NEG_INFINITY;
	let mut normal_index = 0;
	for index in 0..shape_a.count {
		let edge_separation = shape_a.normal_x[index] * (center_x - shape_a.vertex_x[index]) + shape_a.normal_y[index] * (center_y - shape_a.vertex_y[index]);
		if edge_separation > separation {
			separation = edge_separation;
			normal_index = index;
		}
	}
	if separation > radius + speculative_distance {
		return;
	}
	let next_index = (normal_index + 1) % shape_a.count;
	let vertex1_x = shape_a.vertex_x[normal_index];
	let vertex1_y = shape_a.vertex_y[normal_index];
	let vertex2_x = shape_a.vertex_x[next_index];
	let vertex2_y = shape_a.vertex_y[next_index];
	let fraction1 = (center_x - vertex1_x) * (vertex2_x - vertex1_x) + (center_y - vertex1_y) * (vertex2_y - vertex1_y);
	let fraction2 = (center_x - vertex2_x) * (vertex1_x - vertex2_x) + (center_y - vertex2_y) * (vertex1_y - vertex2_y);

	let normal_x;
	let normal_y;
	let surface_a_x;
	let surface_a_y;
	if (fraction1 < 0.0 || fraction2 < 0.0) && separation > NORMALIZE_EPSILON {
		// 꼭짓점 쪽.
		let vertex_x = if fraction1 < 0.0 {
			vertex1_x
		}
		else {
			vertex2_x
		};
		let vertex_y = if fraction1 < 0.0 {
			vertex1_y
		}
		else {
			vertex2_y
		};
		let difference_x = center_x - vertex_x;
		let difference_y = center_y - vertex_y;
		let distance = (difference_x * difference_x + difference_y * difference_y).sqrt();
		if distance > radius + speculative_distance {
			return;
		}
		normal_x = difference_x / distance;
		normal_y = difference_y / distance;
		surface_a_x = vertex_x + shape_a.radius * normal_x;
		surface_a_y = vertex_y + shape_a.radius * normal_y;
	}
	else {
		// 변 쪽.
		normal_x = shape_a.normal_x[normal_index];
		normal_y = shape_a.normal_y[normal_index];
		let center_distance = (center_x - vertex1_x) * normal_x + (center_y - vertex1_y) * normal_y;
		surface_a_x = center_x + (shape_a.radius - center_distance) * normal_x;
		surface_a_y = center_y + (shape_a.radius - center_distance) * normal_y;
	}
	let surface_b_x = center_x - shape_b.radius * normal_x;
	let surface_b_y = center_y - shape_b.radius * normal_y;
	manifold.normal_x = normal_x;
	manifold.normal_y = normal_y;
	let point_separation = (surface_b_x - surface_a_x) * normal_x + (surface_b_y - surface_a_y) * normal_y;
	push_manifold_point(manifold, 0.5 * (surface_a_x + surface_b_x), 0.5 * (surface_a_y + surface_b_y), point_separation, 0);
}

//==============================================================================
/// shape1 의 변 가운데 shape2 의 꼭짓점이 가장 멀리 떨어진 변. ((변 번호, 떨어진 거리))
//==============================================================================
fn find_maximum_separation(shape1: &WorldShape2D, shape2: &WorldShape2D) -> (usize, f64) {
	let mut best_index = 0;
	let mut maximum_separation = f64::NEG_INFINITY;
	for index in 0..shape1.count {
		let normal_x = shape1.normal_x[index];
		let normal_y = shape1.normal_y[index];
		let vertex_x = shape1.vertex_x[index];
		let vertex_y = shape1.vertex_y[index];
		let mut minimum_separation = f64::INFINITY;
		for other_index in 0..shape2.count {
			let separation = normal_x * (shape2.vertex_x[other_index] - vertex_x) + normal_y * (shape2.vertex_y[other_index] - vertex_y);
			if separation < minimum_separation {
				minimum_separation = separation;
			}
		}
		if minimum_separation > maximum_separation {
			maximum_separation = minimum_separation;
			best_index = index;
		}
	}
	(best_index, maximum_separation)
}

//==============================================================================
/// 두 선분의 가장 가까운 점. (Ericson, Real-Time Collision Detection 5.1.9, (몫1, 몫2, 거리 제곱))
//==============================================================================
pub(crate) fn compute_segment_distance(point1_x: f64, point1_y: f64, end1_x: f64, end1_y: f64, point2_x: f64, point2_y: f64, end2_x: f64, end2_y: f64) -> [f64; 3] {
	let direction1_x = end1_x - point1_x;
	let direction1_y = end1_y - point1_y;
	let direction2_x = end2_x - point2_x;
	let direction2_y = end2_y - point2_y;
	let offset_x = point1_x - point2_x;
	let offset_y = point1_y - point2_y;
	let length_squared1 = direction1_x * direction1_x + direction1_y * direction1_y;
	let length_squared2 = direction2_x * direction2_x + direction2_y * direction2_y;
	let offset_dot2 = direction2_x * offset_x + direction2_y * offset_y;
	let mut fraction1;
	let mut fraction2;
	if length_squared1 <= NORMALIZE_EPSILON && length_squared2 <= NORMALIZE_EPSILON {
		fraction1 = 0.0;
		fraction2 = 0.0;
	}
	else if length_squared1 <= NORMALIZE_EPSILON {
		fraction1 = 0.0;
		fraction2 = clamp(offset_dot2 / length_squared2, 0.0, 1.0);
	}
	else {
		let offset_dot1 = direction1_x * offset_x + direction1_y * offset_y;
		if length_squared2 <= NORMALIZE_EPSILON {
			fraction2 = 0.0;
			fraction1 = clamp(-offset_dot1 / length_squared1, 0.0, 1.0);
		}
		else {
			let direction_dot = direction1_x * direction2_x + direction1_y * direction2_y;
			let denominator = length_squared1 * length_squared2 - direction_dot * direction_dot;
			if denominator != 0.0 {
				fraction1 = clamp((direction_dot * offset_dot2 - offset_dot1 * length_squared2) / denominator, 0.0, 1.0);
			}
			else {
				fraction1 = 0.0;
			}
			fraction2 = (direction_dot * fraction1 + offset_dot2) / length_squared2;
			if fraction2 < 0.0 {
				fraction2 = 0.0;
				fraction1 = clamp(-offset_dot1 / length_squared1, 0.0, 1.0);
			}
			else if fraction2 > 1.0 {
				fraction2 = 1.0;
				fraction1 = clamp((direction_dot - offset_dot1) / length_squared1, 0.0, 1.0);
			}
		}
	}
	let closest1_x = point1_x + direction1_x * fraction1;
	let closest1_y = point1_y + direction1_y * fraction1;
	let closest2_x = point2_x + direction2_x * fraction2;
	let closest2_y = point2_y + direction2_y * fraction2;
	let difference_x = closest2_x - closest1_x;
	let difference_y = closest2_y - closest1_y;
	[fraction1, fraction2, difference_x * difference_x + difference_y * difference_y]
}

//==============================================================================
/// 값을 범위로 자르기.
//==============================================================================
fn clamp(value: f64, minimum: f64, maximum: f64) -> f64 {
	if value < minimum {
		return minimum;
	}
	if value > maximum {
		return maximum;
	}
	value
}

//==============================================================================
/// 둥근 선분끼리. (캡슐과 캡슐, 캡슐과 선분)
/// - 두 선분은 법선이 옆쪽뿐이라 한 줄로 나란하면 분리축이 끝 방향을 놓친다. 그래서 가장 가까운 두 점의 방향을 법선으로 쓴다.
///   그 방향이 어느 한쪽의 옆면과 나란하면 그 면으로 맞은편을 잘라 점 두 개까지 내고, 두 선분이 가로질렀을 때만 분리축으로 본다.
//==============================================================================
fn collide_segments(shape_a: &WorldShape2D, shape_b: &WorldShape2D, speculative_distance: f64, linear_slop: f64, manifold: &mut Manifold2D) {
	let [fraction_a, fraction_b, distance_squared] = compute_segment_distance(shape_a.vertex_x[0], shape_a.vertex_y[0], shape_a.vertex_x[1], shape_a.vertex_y[1], shape_b.vertex_x[0], shape_b.vertex_y[0], shape_b.vertex_x[1], shape_b.vertex_y[1]);
	let distance = distance_squared.sqrt();
	let radius = shape_a.radius + shape_b.radius;
	if distance > radius + speculative_distance {
		return;
	}
	if !(distance > 0.000001 * linear_slop) {
		collide_polygons(shape_a, shape_b, speculative_distance, linear_slop, manifold);
		return;
	}
	let closest_a_x = shape_a.vertex_x[0] + fraction_a * (shape_a.vertex_x[1] - shape_a.vertex_x[0]);
	let closest_a_y = shape_a.vertex_y[0] + fraction_a * (shape_a.vertex_y[1] - shape_a.vertex_y[0]);
	let closest_b_x = shape_b.vertex_x[0] + fraction_b * (shape_b.vertex_x[1] - shape_b.vertex_x[0]);
	let closest_b_y = shape_b.vertex_y[0] + fraction_b * (shape_b.vertex_y[1] - shape_b.vertex_y[0]);
	let normal_x = (closest_b_x - closest_a_x) / distance;
	let normal_y = (closest_b_y - closest_a_y) / distance;
	let alignment_a = shape_a.normal_x[0] * normal_x + shape_a.normal_y[0] * normal_y;
	if alignment_a >= FACE_ALIGNMENT || alignment_a <= -FACE_ALIGNMENT {
		let edge = if alignment_a > 0.0 {
			0
		}
		else {
			1
		};
		clip_polygons(shape_a, shape_b, edge, find_opposing_edge(shape_b, normal_x, normal_y), false, speculative_distance, false, manifold);
		return;
	}
	let alignment_b = -(shape_b.normal_x[0] * normal_x + shape_b.normal_y[0] * normal_y);
	if alignment_b >= FACE_ALIGNMENT || alignment_b <= -FACE_ALIGNMENT {
		let edge = if alignment_b > 0.0 {
			0
		}
		else {
			1
		};
		clip_polygons(shape_b, shape_a, edge, find_opposing_edge(shape_a, -normal_x, -normal_y), true, speculative_distance, false, manifold);
		return;
	}
	manifold.normal_x = normal_x;
	manifold.normal_y = normal_y;
	let middle = 0.5 * (shape_a.radius + distance - shape_b.radius);
	let vertex_a = if fraction_a < 0.5 {
		0
	}
	else {
		1
	};
	let vertex_b = if fraction_b < 0.5 {
		0
	}
	else {
		1
	};
	push_manifold_point(manifold, closest_a_x + middle * normal_x, closest_a_y + middle * normal_y, distance - radius, vertex_a * 256 + vertex_b);
}

//==============================================================================
/// 방향과 가장 반대로 향한 변의 번호.
//==============================================================================
fn find_opposing_edge(shape: &WorldShape2D, direction_x: f64, direction_y: f64) -> usize {
	let mut edge = 0;
	let mut minimum_dot = f64::INFINITY;
	for index in 0..shape.count {
		let dot = direction_x * shape.normal_x[index] + direction_y * shape.normal_y[index];
		if dot < minimum_dot {
			minimum_dot = dot;
			edge = index;
		}
	}
	edge
}

//==============================================================================
/// 둥근 다각형과 둥근 다각형. (캡슐과 선분 포함)
//==============================================================================
fn collide_polygons(shape_a: &WorldShape2D, shape_b: &WorldShape2D, speculative_distance: f64, linear_slop: f64, manifold: &mut Manifold2D) {
	let (edge_a, separation_a) = find_maximum_separation(shape_a, shape_b);
	let (edge_b, separation_b) = find_maximum_separation(shape_b, shape_a);
	let radius = shape_a.radius + shape_b.radius;
	if separation_a > speculative_distance + radius || separation_b > speculative_distance + radius {
		return;
	}

	// 기준 변. (B 쪽이 확실히 더 떨어졌을 때만 B 를 기준으로 삼아 걸음마다 바뀌어 떨지 않게)
	let mut is_flipped = false;
	let mut shape1 = shape_a;
	let mut shape2 = shape_b;
	let mut edge1 = edge_a;
	let mut separation = separation_a;
	if separation_b > separation_a + 0.1 * linear_slop {
		is_flipped = true;
		shape1 = shape_b;
		shape2 = shape_a;
		edge1 = edge_b;
		separation = separation_b;
	}

	// 맞은편 변. (기준 법선과 가장 반대로 향한 변)
	let reference_normal_x = shape1.normal_x[edge1];
	let reference_normal_y = shape1.normal_y[edge1];
	let edge2 = find_opposing_edge(shape2, reference_normal_x, reference_normal_y);
	if separation > 0.1 * linear_slop {
		// 떨어져 있으면 두 변의 가장 가까운 점을 보고, 꼭짓점끼리면 그 사이 방향을 법선으로 쓴다.
		let index11 = edge1;
		let index12 = (edge1 + 1) % shape1.count;
		let index21 = edge2;
		let index22 = (edge2 + 1) % shape2.count;
		let [fraction1, fraction2, distance_squared] = compute_segment_distance(shape1.vertex_x[index11], shape1.vertex_y[index11], shape1.vertex_x[index12], shape1.vertex_y[index12], shape2.vertex_x[index21], shape2.vertex_y[index21], shape2.vertex_x[index22], shape2.vertex_y[index22]);
		let is_vertex1 = fraction1 == 0.0 || fraction1 == 1.0;
		let is_vertex2 = fraction2 == 0.0 || fraction2 == 1.0;
		if is_vertex1 && is_vertex2 {
			let vertex_index1 = if fraction1 == 0.0 {
				index11
			}
			else {
				index12
			};
			let vertex_index2 = if fraction2 == 0.0 {
				index21
			}
			else {
				index22
			};
			let vertex1_x = shape1.vertex_x[vertex_index1];
			let vertex1_y = shape1.vertex_y[vertex_index1];
			let vertex2_x = shape2.vertex_x[vertex_index2];
			let vertex2_y = shape2.vertex_y[vertex_index2];
			let distance = distance_squared.sqrt();
			if distance > speculative_distance + radius {
				return;
			}
			let mut normal_x = if distance > NORMALIZE_EPSILON {
				(vertex2_x - vertex1_x) / distance
			}
			else {
				reference_normal_x
			};
			let mut normal_y = if distance > NORMALIZE_EPSILON {
				(vertex2_y - vertex1_y) / distance
			}
			else {
				reference_normal_y
			};
			if normal_x * reference_normal_x + normal_y * reference_normal_y < FACE_ALIGNMENT {
				let surface1_x = vertex1_x + shape1.radius * normal_x;
				let surface1_y = vertex1_y + shape1.radius * normal_y;
				let surface2_x = vertex2_x - shape2.radius * normal_x;
				let surface2_y = vertex2_y - shape2.radius * normal_y;
				let mut id = (vertex_index1 * 256 + vertex_index2) as u32;
				if is_flipped {
					normal_x = -normal_x;
					normal_y = -normal_y;
					id = (vertex_index2 * 256 + vertex_index1) as u32;
				}
				manifold.normal_x = normal_x;
				manifold.normal_y = normal_y;
				push_manifold_point(manifold, 0.5 * (surface1_x + surface2_x), 0.5 * (surface1_y + surface2_y), distance - radius, id);
				return;
			}
		}
	}
	clip_polygons(shape1, shape2, edge1, edge2, is_flipped, speculative_distance, false, manifold);
}

//==============================================================================
/// 기준 변의 옆면으로 맞은편 변을 잘라 닿음점 두 개를 내기.
//==============================================================================
fn clip_polygons(shape1: &WorldShape2D, shape2: &WorldShape2D, edge1: usize, edge2: usize, is_flipped: bool, speculative_distance: f64, is_span_checked: bool, manifold: &mut Manifold2D) {
	let index11 = edge1;
	let index12 = (edge1 + 1) % shape1.count;
	let index21 = edge2;
	let index22 = (edge2 + 1) % shape2.count;
	let vertex11_x = shape1.vertex_x[index11];
	let vertex11_y = shape1.vertex_y[index11];
	let vertex12_x = shape1.vertex_x[index12];
	let vertex12_y = shape1.vertex_y[index12];
	let vertex21_x = shape2.vertex_x[index21];
	let vertex21_y = shape2.vertex_y[index21];
	let vertex22_x = shape2.vertex_x[index22];
	let vertex22_y = shape2.vertex_y[index22];
	let normal_x = shape1.normal_x[index11];
	let normal_y = shape1.normal_y[index11];
	let tangent_x = -normal_y;
	let tangent_y = normal_x;

	let lower1 = 0.0;
	let upper1 = (vertex12_x - vertex11_x) * tangent_x + (vertex12_y - vertex11_y) * tangent_y;
	let upper2 = (vertex21_x - vertex11_x) * tangent_x + (vertex21_y - vertex11_y) * tangent_y;
	let lower2 = (vertex22_x - vertex11_x) * tangent_x + (vertex22_y - vertex11_y) * tangent_y;
	let span = upper2 - lower2;
	if is_span_checked && (upper2 < lower1 || lower2 > upper1) {
		return;
	}

	let mut lower_x = vertex22_x;
	let mut lower_y = vertex22_y;
	if lower2 < lower1 && span > NORMALIZE_EPSILON {
		let fraction = clamp((lower1 - lower2) / span, 0.0, 1.0);
		lower_x = vertex22_x + fraction * (vertex21_x - vertex22_x);
		lower_y = vertex22_y + fraction * (vertex21_y - vertex22_y);
	}
	let mut upper_x = vertex21_x;
	let mut upper_y = vertex21_y;
	if upper2 > upper1 && span > NORMALIZE_EPSILON {
		let fraction = clamp((upper1 - lower2) / span, 0.0, 1.0);
		upper_x = vertex22_x + fraction * (vertex21_x - vertex22_x);
		upper_y = vertex22_y + fraction * (vertex21_y - vertex22_y);
	}
	let separation_lower = (lower_x - vertex11_x) * normal_x + (lower_y - vertex11_y) * normal_y;
	let separation_upper = (upper_x - vertex11_x) * normal_x + (upper_y - vertex11_y) * normal_y;
	// 두 겉면의 가운데로 옮긴다.
	let shift_lower = 0.5 * (shape1.radius - shape2.radius - separation_lower);
	let shift_upper = 0.5 * (shape1.radius - shape2.radius - separation_upper);
	lower_x += shift_lower * normal_x;
	lower_y += shift_lower * normal_y;
	upper_x += shift_upper * normal_x;
	upper_y += shift_upper * normal_y;
	let radius = shape1.radius + shape2.radius;

	if !is_flipped {
		manifold.normal_x = normal_x;
		manifold.normal_y = normal_y;
		if separation_lower - radius <= speculative_distance {
			push_manifold_point(manifold, lower_x, lower_y, separation_lower - radius, (index11 * 256 + index22) as u32);
		}
		if separation_upper - radius <= speculative_distance {
			push_manifold_point(manifold, upper_x, upper_y, separation_upper - radius, (index12 * 256 + index21) as u32);
		}
	}
	else {
		manifold.normal_x = -normal_x;
		manifold.normal_y = -normal_y;
		if separation_upper - radius <= speculative_distance {
			push_manifold_point(manifold, upper_x, upper_y, separation_upper - radius, (index21 * 256 + index12) as u32);
		}
		if separation_lower - radius <= speculative_distance {
			push_manifold_point(manifold, lower_x, lower_y, separation_lower - radius, (index22 * 256 + index11) as u32);
		}
	}
}

//==============================================================================
/// 사슬 선분에서 바깥으로 향한 법선을 어떻게 다룰지. (ChainNormal2D 값)
/// - 이웃 선분이 이어진 끝에서는 그 이웃이 맡을 방향의 법선을 받지 않는다. 받으면 평평한 땅의 이음매에 걸려 튄다. (Box2D 의 유령 꼭짓점과 같은 뜻)
///   볼록한 끝이면 두 면의 법선 사이만 받고 넘으면 이웃에 맡긴다. 평평하거나 오목한 끝이면 이 선분의 면 법선으로 바꾼다.
//==============================================================================
pub(crate) fn classify_chain_normal(chain: &WorldShape2D, outward_x: f64, outward_y: f64, center_x: f64, center_y: f64) -> ChainNormal2D {
	let front_x = chain.normal_x[0];
	let front_y = chain.normal_y[0];
	let center_side = (center_x - chain.vertex_x[0]) * front_x + (center_y - chain.vertex_y[0]) * front_y;
	if chain.is_one_sided && center_side < 0.0 {
		return ChainNormal2D::Skip;
	}
	let facing = outward_x * front_x + outward_y * front_y;
	let mut side = 1.0;
	if !chain.is_one_sided {
		if facing > CHAIN_TOLERANCE || facing < -CHAIN_TOLERANCE {
			side = if facing > 0.0 {
				1.0
			}
			else {
				-1.0
			};
		}
		else {
			side = if center_side < 0.0 {
				-1.0
			}
			else {
				1.0
			};
		}
	}
	let snapped = if side > 0.0 {
		ChainNormal2D::Front
	}
	else {
		ChainNormal2D::Back
	};
	if side * facing < 0.0 {
		return snapped;
	}
	if side * facing >= FACE_ALIGNMENT {
		return ChainNormal2D::Accept;
	}
	let edge_x = chain.vertex_x[1] - chain.vertex_x[0];
	let edge_y = chain.vertex_y[1] - chain.vertex_y[0];
	let is_end = outward_x * edge_x + outward_y * edge_y > 0.0;
	let has_neighbor = if is_end {
		chain.has_next
	}
	else {
		chain.has_previous
	};
	if !has_neighbor {
		return ChainNormal2D::Accept;
	}
	let neighbor_x = if is_end {
		chain.next_x - chain.vertex_x[1]
	}
	else {
		chain.previous_x - chain.vertex_x[0]
	};
	let neighbor_y = if is_end {
		chain.next_y - chain.vertex_y[1]
	}
	else {
		chain.previous_y - chain.vertex_y[0]
	};
	let neighbor_length = (neighbor_x * neighbor_x + neighbor_y * neighbor_y).sqrt();
	let is_convex = side * (neighbor_x * front_x + neighbor_y * front_y) < -CHAIN_TOLERANCE * neighbor_length;
	if !is_convex {
		return snapped;
	}
	if outward_x * neighbor_x + outward_y * neighbor_y <= CHAIN_TOLERANCE * neighbor_length {
		ChainNormal2D::Accept
	}
	else {
		ChainNormal2D::Skip
	}
}

//==============================================================================
/// 사슬 선분이 낀 매니폴드를 이웃 선분에 맞게 고치기. (is_flipped 면 사슬이 B 쪽)
//==============================================================================
fn filter_chain_manifold(chain: &WorldShape2D, other: &WorldShape2D, is_flipped: bool, speculative_distance: f64, manifold: &mut Manifold2D) {
	if manifold.point_count == 0 {
		return;
	}
	let sign = if is_flipped {
		-1.0
	}
	else {
		1.0
	};
	let kind = classify_chain_normal(chain, sign * manifold.normal_x, sign * manifold.normal_y, other.center_x, other.center_y);
	if kind == ChainNormal2D::Accept {
		return;
	}
	manifold.point_count = 0;
	if kind == ChainNormal2D::Skip {
		return;
	}
	let edge = if kind == ChainNormal2D::Front {
		0
	}
	else {
		1
	};
	let normal_x = chain.normal_x[edge];
	let normal_y = chain.normal_y[edge];
	if other.shape_type != ShapeType2D::Circle {
		clip_polygons(chain, other, edge, find_opposing_edge(other, normal_x, normal_y), is_flipped, speculative_distance, true, manifold);
		return;
	}
	let edge_x = chain.vertex_x[1] - chain.vertex_x[0];
	let edge_y = chain.vertex_y[1] - chain.vertex_y[0];
	let offset_x = other.center_x - chain.vertex_x[0];
	let offset_y = other.center_y - chain.vertex_y[0];
	let along = offset_x * edge_x + offset_y * edge_y;
	if along < 0.0 || along > edge_x * edge_x + edge_y * edge_y {
		return;
	}
	let height = offset_x * normal_x + offset_y * normal_y;
	let separation = height - chain.radius - other.radius;
	if separation > speculative_distance {
		return;
	}
	manifold.normal_x = sign * normal_x;
	manifold.normal_y = sign * normal_y;
	let middle = 0.5 * (chain.radius - height - other.radius);
	push_manifold_point(manifold, other.center_x + middle * normal_x, other.center_y + middle * normal_y, separation, 0);
}

//==============================================================================
/// 점이 월드 모양 안에 있는지. (경계 위도 안)
//==============================================================================
pub(crate) fn test_point_in_world_shape(shape: &WorldShape2D, point_x: f64, point_y: f64) -> bool {
	if shape.shape_type == ShapeType2D::Circle {
		let difference_x = point_x - shape.center_x;
		let difference_y = point_y - shape.center_y;
		return difference_x * difference_x + difference_y * difference_y <= shape.radius * shape.radius;
	}
	if shape.count >= 3 {
		let mut maximum_separation = f64::NEG_INFINITY;
		for index in 0..shape.count {
			let separation = shape.normal_x[index] * (point_x - shape.vertex_x[index]) + shape.normal_y[index] * (point_y - shape.vertex_y[index]);
			maximum_separation = js_max(maximum_separation, separation);
		}
		if maximum_separation <= 0.0 {
			return true;
		}
		if shape.radius <= 0.0 {
			return false;
		}
	}
	else if shape.radius <= 0.0 {
		return false;
	}
	// 둥근 겉면. (가장 가까운 변까지의 거리가 반지름 안)
	let radius_squared = shape.radius * shape.radius;
	for index in 0..shape.count {
		let next_index = (index + 1) % shape.count;
		let [_, _, distance_squared] = compute_segment_distance(shape.vertex_x[index], shape.vertex_y[index], shape.vertex_x[next_index], shape.vertex_y[next_index], point_x, point_y, point_x, point_y);
		if distance_squared <= radius_squared {
			return true;
		}
	}
	false
}
