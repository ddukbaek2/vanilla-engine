//==============================================================================
//! 서로 피하기의 속도 고르기. (안에서 쓴다, 공개 API 아님)
//! - 초안: 0.4.0 뒤 기능, API 가 바뀔 수 있다. 원본 src/experimental/navigation3d/navigationavoidance3d.js 와 같은 셈, 같은 차례다.
//! - 식은 상호 충돌 회피 ORCA 다. (van den Berg, Guy, Lin, Manocha, "Reciprocal n-Body Collision Avoidance", 2011)
//!   이웃 하나마다 정한 시간 안에 부딪히지 않는 속도의 반평면을 하나 두고, 그 모두를 지키는 속도 가운데 바라는 속도와 가장 가까운 것을 고른다.
//!   남의 코드를 옮기지 않고 논문의 식에서 짰다. 반평면은 (법선 n, 문턱 c) 로 두고 n x v >= c 가 바른 쪽이다.
//==============================================================================
use crate::experimental::jsmath::js_max;

/// 나란한 선으로 보는 한도.
const PARALLEL_LIMIT: f64 = 0.0000001;
/// 이미 겹친 에이전트가 떨어지는 데 쓰는 시간의 바닥. (초, 한 걸음에 튀어 나가지 않게)
const SEPARATION_TIME: f64 = 0.1;

//==============================================================================
/// 반평면 하나.
//==============================================================================
#[derive(Clone, Copy, Debug)]
struct NavigationPlane3D {
	normal_x: f64,
	normal_z: f64,
	offset: f64,
}

//==============================================================================
/// 서로 피할 두 에이전트의 사이.
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub(crate) struct NavigationEncounter3D {
	/// 이웃까지의 자리 차이.
	pub(crate) relative_x: f64,
	pub(crate) relative_z: f64,
	/// 내 속도.
	pub(crate) velocity_x: f64,
	pub(crate) velocity_z: f64,
	/// 이웃의 속도.
	pub(crate) other_velocity_x: f64,
	pub(crate) other_velocity_z: f64,
	/// 두 반지름의 합.
	pub(crate) combined_radius: f64,
	/// 앞을 보는 시간.
	pub(crate) time_horizon: f64,
	pub(crate) time_step: f64,
	/// 내가 피할 몫. (0 부터 1)
	pub(crate) share: f64,
	/// 자리와 속도가 모두 같을 때 갈라설 쪽. (1 이나 -1)
	pub(crate) tie_sign: f64,
}

//==============================================================================
/// 반평면들. (앞의 fixed_count 개는 꼭 지킬 벽)
//==============================================================================
#[derive(Clone, Debug, Default)]
pub(crate) struct NavigationPlaneSet3D {
	plane_list: Vec<NavigationPlane3D>,
	fixed_count: usize,
}

impl NavigationPlaneSet3D {
	//==============================================================================
	/// 비우기.
	//==============================================================================
	pub(crate) fn clear(&mut self) {
		self.plane_list.clear();
		self.fixed_count = 0;
	}

	//==============================================================================
	/// 더하기.
	//==============================================================================
	pub(crate) fn add(&mut self, normal_x: f64, normal_z: f64, offset: f64) {
		self.plane_list.push(NavigationPlane3D {
			normal_x,
			normal_z,
			offset,
		});
	}

	//==============================================================================
	/// 지금까지 더한 것을 꼭 지킬 것으로 정하기.
	//==============================================================================
	pub(crate) fn fix(&mut self) {
		self.fixed_count = self.plane_list.len();
	}

	//==============================================================================
	/// 이웃 에이전트의 반평면 더하기.
	//==============================================================================
	pub(crate) fn add_agent(&mut self, encounter: &NavigationEncounter3D) {
		let NavigationEncounter3D {
			relative_x,
			relative_z,
			velocity_x,
			velocity_z,
			other_velocity_x,
			other_velocity_z,
			combined_radius,
			time_horizon,
			time_step,
			share,
			tie_sign,
		} = *encounter;
		let difference_x = velocity_x - other_velocity_x;
		let difference_z = velocity_z - other_velocity_z;
		let distance_squared = relative_x * relative_x + relative_z * relative_z;
		let radius_squared = combined_radius * combined_radius;
		let normal_x;
		let normal_z;
		// 두 속도의 차가 법선 쪽으로 움직여야 하는 만큼.
		let push;
		let is_overlapped = distance_squared <= radius_squared;
		let horizon = if is_overlapped { js_max(time_step, SEPARATION_TIME) } else { time_horizon };
		// 잘린 원뿔의 앞 원. (가운데 relative / horizon, 반지름 combined_radius / horizon)
		let from_center_x = difference_x - relative_x / horizon;
		let from_center_z = difference_z - relative_z / horizon;
		let length_squared = from_center_x * from_center_x + from_center_z * from_center_z;
		let along = from_center_x * relative_x + from_center_z * relative_z;
		if is_overlapped || (along < 0.0 && along * along > radius_squared * length_squared) {
			let length = length_squared.sqrt();
			if length > 0.0 {
				normal_x = from_center_x / length;
				normal_z = from_center_z / length;
			}
			else {
				normal_x = tie_sign;
				normal_z = 0.0;
			}
			push = combined_radius / horizon - length;
		}
		else {
			// 원뿔의 가까운 옆선. (원점에서 이웃 둘레에 그은 접선)
			let leg = (distance_squared - radius_squared).sqrt();
			if relative_x * from_center_z - relative_z * from_center_x > 0.0 {
				normal_x = -(relative_x * combined_radius + relative_z * leg) / distance_squared;
				normal_z = (relative_x * leg - relative_z * combined_radius) / distance_squared;
			}
			else {
				normal_x = (relative_z * leg - relative_x * combined_radius) / distance_squared;
				normal_z = -(relative_x * leg + relative_z * combined_radius) / distance_squared;
			}
			push = -(difference_x * normal_x + difference_z * normal_z);
		}
		self.add(normal_x, normal_z, normal_x * velocity_x + normal_z * velocity_z + share * push);
	}

	//==============================================================================
	/// 한 선 위에서 가장 좋은 속도. (앞의 반평면들과 빠르기 한도를 지킨다, 없으면 None. is_direction 이면 target 쪽으로 가장 멀리)
	//==============================================================================
	fn solve_line(&self, plane: usize, maximum_speed: f64, target: (f64, f64), is_direction: bool) -> Option<(f64, f64)> {
		let NavigationPlane3D {
			normal_x,
			normal_z,
			offset,
		} = self.plane_list[plane];
		let span_squared = maximum_speed * maximum_speed - offset * offset;
		if span_squared < 0.0 {
			return None;
		}
		let span = span_squared.sqrt();
		let origin_x = normal_x * offset;
		let origin_z = normal_z * offset;
		let line_x = -normal_z;
		let line_z = normal_x;
		let mut low = -span;
		let mut high = span;
		for other in &self.plane_list[..plane] {
			let slope = other.normal_x * line_x + other.normal_z * line_z;
			let need = other.offset - (other.normal_x * origin_x + other.normal_z * origin_z);
			if slope.abs() <= PARALLEL_LIMIT {
				if need > PARALLEL_LIMIT {
					return None;
				}
				continue;
			}
			let bound = need / slope;
			if slope > 0.0 {
				if bound > low {
					low = bound;
				}
			}
			else if bound < high {
				high = bound;
			}
			if low > high {
				return None;
			}
		}
		let along = if is_direction { target.0 * line_x + target.1 * line_z } else { (target.0 - origin_x) * line_x + (target.1 - origin_z) * line_z };
		let mut place = along;
		if is_direction {
			place = if along > 0.0 { high } else { low };
		}
		else if along < low {
			place = low;
		}
		else if along > high {
			place = high;
		}
		Some((origin_x + line_x * place, origin_z + line_z * place))
	}

	//==============================================================================
	/// 반평면들을 차례로 지키며 고르기. (고른 속도와, 다 지켰으면 반평면 수, 아니면 처음 지키지 못한 번호)
	//==============================================================================
	fn solve_all(&self, maximum_speed: f64, target: (f64, f64), is_direction: bool) -> ((f64, f64), usize) {
		let mut velocity = target;
		if is_direction {
			velocity = (target.0 * maximum_speed, target.1 * maximum_speed);
		}
		else {
			let speed_squared = target.0 * target.0 + target.1 * target.1;
			if speed_squared > maximum_speed * maximum_speed {
				let speed = speed_squared.sqrt();
				velocity = (target.0 / speed * maximum_speed, target.1 / speed * maximum_speed);
			}
		}
		for (index, plane) in self.plane_list.iter().enumerate() {
			if plane.normal_x * velocity.0 + plane.normal_z * velocity.1 >= plane.offset {
				continue;
			}
			match self.solve_line(index, maximum_speed, target, is_direction) {
				Some(solved) => velocity = solved,
				None => return (velocity, index),
			}
		}
		(velocity, self.plane_list.len())
	}

	//==============================================================================
	/// 속도 고르기. (모두 지킬 수 없으면 벽은 지키고 가장 크게 어긴 만큼을 가장 작게 한다)
	//==============================================================================
	pub(crate) fn solve(&self, maximum_speed: f64, target: (f64, f64)) -> (f64, f64) {
		let (mut velocity, failed) = self.solve_all(maximum_speed, target, false);
		if failed == self.plane_list.len() {
			return velocity;
		}
		let mut planes = NavigationPlaneSet3D::default();
		let mut depth = 0.0;
		for index in failed..self.plane_list.len() {
			let plane = self.plane_list[index];
			let violation = plane.offset - (plane.normal_x * velocity.0 + plane.normal_z * velocity.1);
			if violation <= depth {
				continue;
			}
			// 앞의 것들이 이 반평면보다 더 어기지 않는 자리에서, 이 반평면을 가장 적게 어기는 속도.
			planes.clear();
			for (other_index, other) in self.plane_list[..index].iter().enumerate() {
				if other_index < self.fixed_count {
					planes.plane_list.push(*other);
					continue;
				}
				let cross_x = other.normal_x - plane.normal_x;
				let cross_z = other.normal_z - plane.normal_z;
				let length = (cross_x * cross_x + cross_z * cross_z).sqrt();
				if length > PARALLEL_LIMIT {
					planes.add(cross_x / length, cross_z / length, (other.offset - plane.offset) / length);
				}
			}
			let (candidate, solved_count) = planes.solve_all(maximum_speed, (plane.normal_x, plane.normal_z), true);
			if solved_count == planes.plane_list.len() {
				velocity = candidate;
			}
			depth = plane.offset - (plane.normal_x * velocity.0 + plane.normal_z * velocity.1);
		}
		velocity
	}
}
