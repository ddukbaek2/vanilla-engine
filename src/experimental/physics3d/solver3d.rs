//==============================================================================
//! 3D 물리의 풀이기. (안에서 쓴다, 공개 API 아님)
//! - 초안: 0.4.0 뒤 기능, API 가 바뀔 수 있다. 원본 src/experimental/physics3d/solver3d.js 와 같은 셈, 같은 차례다.
//! - 2D 물리와 같은 부드러운 걸음(Soft Step)이다. 하위 걸음마다 속도 적분, 웜 스타트, 부드러운 구속으로 풀기, 자리 적분, 이완을 하고 끝에 반발을 한 번 준다.
//! - 몸과 닿음의 값은 걸음 동안 긴 수 배열 둘에 모아 둔다. (몸마다 BODY_STRIDE 칸, 매니폴드마다 MANIFOLD_STRIDE 칸) 몸 칸 0 은 정적 몸 자리다. 역질량이 0 이라 써도 바뀌지 않는다.
//! - 법선 충격은 접점마다, 마찰은 매니폴드마다 접점들의 가운데에서 두 접선을 함께 푼다. (벡터 길이로 잘라 원뿔이 된다) 비틀림 마찰은 접점까지의 팔 길이로 한도를 둔다.
//==============================================================================
// 옮긴 원문: 하위 걸음 풀이의 차례와 부드러운 구속은 Box2D 3 의 셈에서 옮김, MIT, THIRD_PARTY_LICENSES.md
use super::body3d::{Body3D, MotionLock3D};
use super::physicsmath3d::write_rotation_matrix;
use crate::experimental::jsmath::js_max;
use crate::experimental::physics2d::body2d::NO_INDEX;
use crate::experimental::physics2d::solver2d::Softness;

/// 층을 셈하며 닿음을 훑는 최대 수. (앞뒤로 번갈아 훑어 보통 두세 번이면 끝난다)
const MAXIMUM_LEVEL_SWEEPS: usize = 32;
/// 풀이 몸의 칸. (선속도 3, 각속도 3, 옮긴 거리 3, 축별 역질량 3, 월드 역관성 6, 걸음 처음부터의 회전 행렬 9, 그 쿼터니언 4)
pub(crate) const BODY_STRIDE: usize = 32;
pub(crate) const BODY_DELTA: usize = 6;
pub(crate) const BODY_INVERSE_INERTIA: usize = 12;
pub(crate) const BODY_MATRIX: usize = 18;
pub(crate) const BODY_ROTATION: usize = 27;

/// 매니폴드의 칸.
pub(crate) const MANIFOLD_STRIDE: usize = 128;
const MANIFOLD_FRICTION: usize = 0;
const MANIFOLD_RESTITUTION: usize = 1;
const MANIFOLD_BIAS_RATE: usize = 2;
const MANIFOLD_MASS_SCALE: usize = 3;
const MANIFOLD_IMPULSE_SCALE: usize = 4;
const MANIFOLD_NORMAL: usize = 5;
const MANIFOLD_TANGENT1: usize = 8;
const MANIFOLD_TANGENT2: usize = 11;
const MANIFOLD_ANCHOR_A: usize = 14;
const MANIFOLD_ANCHOR_B: usize = 17;
const MANIFOLD_TANGENT_MASS: usize = 20;
const MANIFOLD_TWIST_MASS: usize = 23;
const MANIFOLD_TANGENT_IMPULSE: usize = 24;
const MANIFOLD_TWIST_IMPULSE: usize = 26;
const MANIFOLD_ROLLING_RESISTANCE: usize = 27;
const MANIFOLD_ROLLING_IMPULSE: usize = 28;
const MANIFOLD_POINTS: usize = 32;
/// 접점의 칸. (팔 A 3, 팔 B 3, 팔 x 법선 A 3, B 3, 그것에 역관성을 곱한 A 3, B 3)
const POINT_STRIDE: usize = 24;
const POINT_ANCHOR_A: usize = 0;
const POINT_ANCHOR_B: usize = 3;
const POINT_CROSS_A: usize = 6;
const POINT_CROSS_B: usize = 9;
const POINT_ANGULAR_A: usize = 12;
const POINT_ANGULAR_B: usize = 15;
const POINT_SEPARATION: usize = 18;
const POINT_MASS: usize = 19;
const POINT_IMPULSE: usize = 20;
const POINT_MAXIMUM_IMPULSE: usize = 21;
const POINT_VELOCITY: usize = 22;
const POINT_LEVER: usize = 23;

//==============================================================================
/// 매니폴드. (법선 하나와 접점 넷까지)
//==============================================================================
#[derive(Clone, Debug, Default)]
pub(crate) struct Manifold3D {
	pub(crate) normal_x: f64,
	pub(crate) normal_y: f64,
	pub(crate) normal_z: f64,
	pub(crate) point_count: usize,
	/// 월드 접점. (세 값씩)
	pub(crate) points: [f64; 12],
	/// B 의 질량 중심에서 접점까지. (다음 걸음에 같은 점을 찾을 때)
	pub(crate) anchors: [f64; 12],
	pub(crate) separations: [f64; 4],
	pub(crate) identifiers: [f64; 4],
	pub(crate) normal_impulses: [f64; 4],
	/// 마찰 충격. (월드)
	pub(crate) friction_x: f64,
	pub(crate) friction_y: f64,
	pub(crate) friction_z: f64,
	pub(crate) twist_impulse: f64,
	/// 구름 저항의 각 충격. (월드)
	pub(crate) rolling_impulse: [f64; 3],
	/// 지난 걸음에 다가오던 속력.
	pub(crate) approach_speed: f64,
	/// 지난 걸음의 가장 큰 법선 충격.
	pub(crate) hit_impulse: f64,
}

//==============================================================================
/// 닿음. (넓은 단계가 찾은 모양 짝 하나)
//==============================================================================
#[derive(Clone, Debug)]
pub(crate) struct Contact3D {
	pub(crate) shape_index_a: usize,
	pub(crate) shape_index_b: usize,
	pub(crate) body_index_a: usize,
	pub(crate) body_index_b: usize,
	pub(crate) key: u64,
	pub(crate) is_sensor: bool,
	pub(crate) is_touching: bool,
	pub(crate) is_alive: bool,
	pub(crate) manifold_count: usize,
	pub(crate) manifolds: Vec<Manifold3D>,
	/// 이번 걸음 풀이 배열의 첫 매니폴드. (풀지 않으면 NO_INDEX)
	pub(crate) constraint_start: usize,
	/// 지난번에 두 다면체를 갈라 놓은 축. (다음 걸음에 먼저 본다)
	pub(crate) has_separating_axis: bool,
	pub(crate) separating_x: f64,
	pub(crate) separating_y: f64,
	pub(crate) separating_z: f64,
	/// 지난번에 고른 기준 면. (0 없음, 1 A 의 면, 2 B 의 면)
	pub(crate) cached_feature: u8,
	pub(crate) cached_face: usize,
	/// 그때 두 몸이 움직인 거리의 합.
	pub(crate) cached_motion: f64,
}

impl Contact3D {
	//==============================================================================
	/// 생성.
	//==============================================================================
	pub(crate) fn new() -> Contact3D {
		Contact3D {
			shape_index_a: NO_INDEX,
			shape_index_b: NO_INDEX,
			body_index_a: NO_INDEX,
			body_index_b: NO_INDEX,
			key: 0,
			is_sensor: false,
			is_touching: false,
			is_alive: false,
			manifold_count: 0,
			manifolds: Vec::new(),
			constraint_start: NO_INDEX,
			has_separating_axis: false,
			separating_x: 0.0,
			separating_y: 0.0,
			separating_z: 0.0,
			cached_feature: 0,
			cached_face: 0,
			cached_motion: 0.0,
		}
	}
}

//==============================================================================
/// 걸음 값. (한 걸음 동안 같은 값)
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub(crate) struct StepContext3D {
	pub(crate) time_step: f64,
	pub(crate) inverse_time_step: f64,
	pub(crate) sub_step_time: f64,
	pub(crate) inverse_sub_step_time: f64,
	pub(crate) contact_softness: Softness,
	pub(crate) static_softness: Softness,
	pub(crate) joint_softness: Softness,
	pub(crate) restitution_threshold: f64,
	pub(crate) maximum_bias_velocity: f64,
	pub(crate) maximum_linear_speed: f64,
	pub(crate) maximum_angular_speed: f64,
	pub(crate) gravity_x: f64,
	pub(crate) gravity_y: f64,
	pub(crate) gravity_z: f64,
}

impl StepContext3D {
	//==============================================================================
	/// 생성.
	//==============================================================================
	pub(crate) const fn new() -> StepContext3D {
		StepContext3D {
			time_step: 0.0,
			inverse_time_step: 0.0,
			sub_step_time: 0.0,
			inverse_sub_step_time: 0.0,
			contact_softness: Softness::new(),
			static_softness: Softness::new(),
			joint_softness: Softness::new(),
			restitution_threshold: 0.0,
			maximum_bias_velocity: 0.0,
			maximum_linear_speed: 0.0,
			maximum_angular_speed: 0.0,
			gravity_x: 0.0,
			gravity_y: 0.0,
			gravity_z: 0.0,
		}
	}
}

//==============================================================================
/// 닿음을 푸는 차례 셈하기. (안 움직이는 몸에서 먼 닿음 먼저, 바닥에 닿은 것을 맨 끝에, 같은 층은 받은 차례 그대로)
/// - 하나씩 차례로 푸는 풀이는 나중에 푼 것이 더 정확하다. 위의 무게가 다 모이는 바닥 쪽을 끝에 풀어야 쌓은 것이 떨지 않고 잠든다.
/// - 층은 안 움직이는 몸에서 닿음을 몇 번 건너야 닿는 몸인지다. 안 움직이는 몸에 이어지지 않은 것은 가장 먼 층이다.
/// - pairs 는 닿음마다 두 몸의 칸(0 은 안 움직이는 몸), level_count 는 칸 0 까지 센 몸 칸 수, 답은 order(푸는 차례대로 닿음 번호)다.
//==============================================================================
pub(crate) fn order_contacts(pairs: &[(usize, usize)], levels: &mut Vec<usize>, level_count: usize, starts: &mut Vec<usize>, order: &mut Vec<usize>) {
	let count = pairs.len();
	levels.clear();
	levels.resize(level_count, level_count);
	levels[0] = 0;
	let mut is_changed = true;
	let mut sweep = 0;
	while sweep < MAXIMUM_LEVEL_SWEEPS && is_changed {
		is_changed = false;
		for step in 0..count {
			let (body_a, body_b) = pairs[if sweep % 2 == 0 { step } else { count - 1 - step }];
			if levels[body_a] + 1 < levels[body_b] {
				levels[body_b] = levels[body_a] + 1;
				is_changed = true;
			}
			else if levels[body_b] + 1 < levels[body_a] {
				levels[body_a] = levels[body_b] + 1;
				is_changed = true;
			}
		}
		sweep += 1;
	}
	// 층마다 세어 먼 층부터 자리를 잡는다.
	starts.clear();
	starts.resize(level_count + 1, 0);
	for &(body_a, body_b) in pairs {
		starts[levels[body_a].min(levels[body_b])] += 1;
	}
	let mut next_start = 0;
	for level in (0..=level_count).rev() {
		let level_size = starts[level];
		starts[level] = next_start;
		next_start += level_size;
	}
	order.clear();
	order.resize(count, 0);
	for (index, &(body_a, body_b)) in pairs.iter().enumerate() {
		let level = levels[body_a].min(levels[body_b]);
		order[starts[level]] = index;
		starts[level] += 1;
	}
}

//==============================================================================
/// 풀이 몸 칸 채우기. (걸음 처음의 속도와 역질량)
//==============================================================================
pub(crate) fn load_solver_body(bodies: &mut [f64], offset: usize, data: &Body3D) {
	bodies[offset] = data.linear_velocity_x;
	bodies[offset + 1] = data.linear_velocity_y;
	bodies[offset + 2] = data.linear_velocity_z;
	bodies[offset + 3] = data.angular_velocity_x;
	bodies[offset + 4] = data.angular_velocity_y;
	bodies[offset + 5] = data.angular_velocity_z;
	bodies[offset + 6] = 0.0;
	bodies[offset + 7] = 0.0;
	bodies[offset + 8] = 0.0;
	bodies[offset + 9] = if (data.motion_locks & MotionLock3D::POSITION_X) != 0 {
		0.0
	}
	else {
		data.inverse_mass
	};
	bodies[offset + 10] = if (data.motion_locks & MotionLock3D::POSITION_Y) != 0 {
		0.0
	}
	else {
		data.inverse_mass
	};
	bodies[offset + 11] = if (data.motion_locks & MotionLock3D::POSITION_Z) != 0 {
		0.0
	}
	else {
		data.inverse_mass
	};
	for index in 0..6 {
		bodies[offset + BODY_INVERSE_INERTIA + index] = data.world_inverse_inertia[index];
	}
	reset_solver_rotation(bodies, offset);
}

//==============================================================================
/// 풀이 몸의 걸음 회전을 없음으로.
//==============================================================================
fn reset_solver_rotation(bodies: &mut [f64], offset: usize) {
	for index in 0..9 {
		bodies[offset + BODY_MATRIX + index] = if index % 4 == 0 {
			1.0
		}
		else {
			0.0
		};
	}
	bodies[offset + BODY_ROTATION] = 0.0;
	bodies[offset + BODY_ROTATION + 1] = 0.0;
	bodies[offset + BODY_ROTATION + 2] = 0.0;
	bodies[offset + BODY_ROTATION + 3] = 1.0;
}

//==============================================================================
/// 정적 몸 자리(칸 0) 채우기. (모두 0)
//==============================================================================
pub(crate) fn load_static_solver_body(bodies: &mut [f64]) {
	for index in 0..BODY_STRIDE {
		bodies[index] = 0.0;
	}
	reset_solver_rotation(bodies, 0);
}

//==============================================================================
/// 몸 하나의 속도 적분. (중력, 힘, 감쇠, 속력 한도, 동적 몸만)
//==============================================================================
pub(crate) fn integrate_body_velocity(bodies: &mut [f64], offset: usize, data: &Body3D, context: &StepContext3D) {
	let sub_step_time = context.sub_step_time;
	let linear_damping_factor = 1.0 / (1.0 + sub_step_time * data.linear_damping);
	let angular_damping_factor = 1.0 / (1.0 + sub_step_time * data.angular_damping);
	let weight = data.mass * data.gravity_scale;
	let mut velocity_x = sub_step_time * bodies[offset + 9] * (data.force_x + weight * context.gravity_x) + linear_damping_factor * bodies[offset];
	let mut velocity_y = sub_step_time * bodies[offset + 10] * (data.force_y + weight * context.gravity_y) + linear_damping_factor * bodies[offset + 1];
	let mut velocity_z = sub_step_time * bodies[offset + 11] * (data.force_z + weight * context.gravity_z) + linear_damping_factor * bodies[offset + 2];
	let inertia = offset + BODY_INVERSE_INERTIA;
	let mut angular_x = sub_step_time * (bodies[inertia] * data.torque_x + bodies[inertia + 3] * data.torque_y + bodies[inertia + 4] * data.torque_z) + angular_damping_factor * bodies[offset + 3];
	let mut angular_y = sub_step_time * (bodies[inertia + 3] * data.torque_x + bodies[inertia + 1] * data.torque_y + bodies[inertia + 5] * data.torque_z) + angular_damping_factor * bodies[offset + 4];
	let mut angular_z = sub_step_time * (bodies[inertia + 4] * data.torque_x + bodies[inertia + 5] * data.torque_y + bodies[inertia + 2] * data.torque_z) + angular_damping_factor * bodies[offset + 5];
	let speed_squared = velocity_x * velocity_x + velocity_y * velocity_y + velocity_z * velocity_z;
	if speed_squared > context.maximum_linear_speed * context.maximum_linear_speed {
		let ratio = context.maximum_linear_speed / speed_squared.sqrt();
		velocity_x = velocity_x * ratio;
		velocity_y = velocity_y * ratio;
		velocity_z = velocity_z * ratio;
	}
	let angular_squared = angular_x * angular_x + angular_y * angular_y + angular_z * angular_z;
	if angular_squared > context.maximum_angular_speed * context.maximum_angular_speed {
		let ratio = context.maximum_angular_speed / angular_squared.sqrt();
		angular_x = angular_x * ratio;
		angular_y = angular_y * ratio;
		angular_z = angular_z * ratio;
	}
	bodies[offset] = velocity_x;
	bodies[offset + 1] = velocity_y;
	bodies[offset + 2] = velocity_z;
	bodies[offset + 3] = angular_x;
	bodies[offset + 4] = angular_y;
	bodies[offset + 5] = angular_z;
}

//==============================================================================
/// 몸 하나의 자리 적분. (옮긴 거리와 걸음 회전)
/// - 관성이 축마다 다른 몸은 하위 걸음 가운데의 각속도로 돌리고, 각운동량이 그대로 남게 새 각속도를 구한다. (자이로 힘)
//==============================================================================
pub(crate) fn integrate_body_position(bodies: &mut [f64], offset: usize, data: &Body3D, sub_step_time: f64, maximum_angular_speed: f64, matrix: &mut [f64]) {
	bodies[offset + 6] += sub_step_time * bodies[offset];
	bodies[offset + 7] += sub_step_time * bodies[offset + 1];
	bodies[offset + 8] += sub_step_time * bodies[offset + 2];
	let mut angular_x = bodies[offset + 3];
	let mut angular_y = bodies[offset + 4];
	let mut angular_z = bodies[offset + 5];
	let angular_squared = angular_x * angular_x + angular_y * angular_y + angular_z * angular_z;
	if angular_squared > maximum_angular_speed * maximum_angular_speed {
		// 가는 몸이 세게 맞으면 한 하위 걸음에 몇 바퀴를 돌 만큼 빨라진다. 돌릴 수 있는 만큼으로 줄인다.
		let ratio = maximum_angular_speed / angular_squared.sqrt();
		angular_x = angular_x * ratio;
		angular_y = angular_y * ratio;
		angular_z = angular_z * ratio;
		bodies[offset + 3] = angular_x;
		bodies[offset + 4] = angular_y;
		bodies[offset + 5] = angular_z;
	}
	if !data.is_gyroscopic || (data.motion_locks & MotionLock3D::ROTATION) != 0 {
		rotate_solver_body(bodies, offset, sub_step_time * angular_x, sub_step_time * angular_y, sub_step_time * angular_z);
		return;
	}
	let inertia = &data.local_inertia;
	let inverse = &data.local_inverse_inertia;
	write_solver_rotation(bodies, offset, data, matrix);
	let local_x = matrix[0] * angular_x + matrix[3] * angular_y + matrix[6] * angular_z;
	let local_y = matrix[1] * angular_x + matrix[4] * angular_y + matrix[7] * angular_z;
	let local_z = matrix[2] * angular_x + matrix[5] * angular_y + matrix[8] * angular_z;
	let momentum_x = inertia[0] * local_x + inertia[3] * local_y + inertia[4] * local_z;
	let momentum_y = inertia[3] * local_x + inertia[1] * local_y + inertia[5] * local_z;
	let momentum_z = inertia[4] * local_x + inertia[5] * local_y + inertia[2] * local_z;
	let torque_x = momentum_y * local_z - momentum_z * local_y;
	let torque_y = momentum_z * local_x - momentum_x * local_z;
	let torque_z = momentum_x * local_y - momentum_y * local_x;
	let half = 0.5 * sub_step_time;
	let middle_x = local_x + half * (inverse[0] * torque_x + inverse[3] * torque_y + inverse[4] * torque_z);
	let middle_y = local_y + half * (inverse[3] * torque_x + inverse[1] * torque_y + inverse[5] * torque_z);
	let middle_z = local_z + half * (inverse[4] * torque_x + inverse[5] * torque_y + inverse[2] * torque_z);
	let world_momentum_x = matrix[0] * momentum_x + matrix[1] * momentum_y + matrix[2] * momentum_z;
	let world_momentum_y = matrix[3] * momentum_x + matrix[4] * momentum_y + matrix[5] * momentum_z;
	let world_momentum_z = matrix[6] * momentum_x + matrix[7] * momentum_y + matrix[8] * momentum_z;
	rotate_solver_body(
		bodies, offset,
		sub_step_time * (matrix[0] * middle_x + matrix[1] * middle_y + matrix[2] * middle_z),
		sub_step_time * (matrix[3] * middle_x + matrix[4] * middle_y + matrix[5] * middle_z),
		sub_step_time * (matrix[6] * middle_x + matrix[7] * middle_y + matrix[8] * middle_z)
	);
	write_solver_rotation(bodies, offset, data, matrix);
	let new_momentum_x = matrix[0] * world_momentum_x + matrix[3] * world_momentum_y + matrix[6] * world_momentum_z;
	let new_momentum_y = matrix[1] * world_momentum_x + matrix[4] * world_momentum_y + matrix[7] * world_momentum_z;
	let new_momentum_z = matrix[2] * world_momentum_x + matrix[5] * world_momentum_y + matrix[8] * world_momentum_z;
	let new_x = inverse[0] * new_momentum_x + inverse[3] * new_momentum_y + inverse[4] * new_momentum_z;
	let new_y = inverse[3] * new_momentum_x + inverse[1] * new_momentum_y + inverse[5] * new_momentum_z;
	let new_z = inverse[4] * new_momentum_x + inverse[5] * new_momentum_y + inverse[2] * new_momentum_z;
	bodies[offset + 3] = matrix[0] * new_x + matrix[1] * new_y + matrix[2] * new_z;
	bodies[offset + 4] = matrix[3] * new_x + matrix[4] * new_y + matrix[5] * new_z;
	bodies[offset + 5] = matrix[6] * new_x + matrix[7] * new_y + matrix[8] * new_z;
}

//==============================================================================
/// 풀이 몸의 지금 월드 회전 행렬 쓰기. (걸음 회전 x 걸음 처음 돌림)
//==============================================================================
fn write_solver_rotation(bodies: &[f64], offset: usize, data: &Body3D, target: &mut [f64]) {
	let x = bodies[offset + BODY_ROTATION];
	let y = bodies[offset + BODY_ROTATION + 1];
	let z = bodies[offset + BODY_ROTATION + 2];
	let w = bodies[offset + BODY_ROTATION + 3];
	write_rotation_matrix(
		w * data.rotation_x + x * data.rotation_w + y * data.rotation_z - z * data.rotation_y,
		w * data.rotation_y - x * data.rotation_z + y * data.rotation_w + z * data.rotation_x,
		w * data.rotation_z + x * data.rotation_y - y * data.rotation_x + z * data.rotation_w,
		w * data.rotation_w - x * data.rotation_x - y * data.rotation_y - z * data.rotation_z,
		target, 0
	);
}

//==============================================================================
/// 풀이 몸의 걸음 회전을 회전 벡터만큼 돌리기. (사인과 코사인은 급수, 반각이 작아 끝자리까지 맞는다)
//==============================================================================
fn rotate_solver_body(bodies: &mut [f64], offset: usize, vector_x: f64, vector_y: f64, vector_z: f64) {
	let square = 0.25 * (vector_x * vector_x + vector_y * vector_y + vector_z * vector_z);
	let sine_ratio = 0.5 * (1.0 + square * (-1.0 / 6.0 + square * (1.0 / 120.0 + square * (-1.0 / 5040.0 + square * (1.0 / 362880.0)))));
	let cosine = 1.0 + square * (-0.5 + square * (1.0 / 24.0 + square * (-1.0 / 720.0 + square * (1.0 / 40320.0 + square * (-1.0 / 3628800.0)))));
	let delta_x = sine_ratio * vector_x;
	let delta_y = sine_ratio * vector_y;
	let delta_z = sine_ratio * vector_z;
	let base = offset + BODY_ROTATION;
	let x = bodies[base];
	let y = bodies[base + 1];
	let z = bodies[base + 2];
	let w = bodies[base + 3];
	let new_x = cosine * x + delta_x * w + delta_y * z - delta_z * y;
	let new_y = cosine * y - delta_x * z + delta_y * w + delta_z * x;
	let new_z = cosine * z + delta_x * y - delta_y * x + delta_z * w;
	let new_w = cosine * w - delta_x * x - delta_y * y - delta_z * z;
	let scale = 1.0 / (new_x * new_x + new_y * new_y + new_z * new_z + new_w * new_w).sqrt();
	bodies[base] = new_x * scale;
	bodies[base + 1] = new_y * scale;
	bodies[base + 2] = new_z * scale;
	bodies[base + 3] = new_w * scale;
	write_rotation_matrix(new_x * scale, new_y * scale, new_z * scale, new_w * scale, bodies, offset + BODY_MATRIX);
}

//==============================================================================
/// 매니폴드 풀이 준비. (접점의 팔, 유효 질량, 마찰 바탕, 웜 스타트 충격. rolling_resistance 는 구름 저항의 길이(계수 x 반지름)이고 0 이면 없음)
//==============================================================================
pub(crate) fn prepare_manifold(constraints: &mut [f64], base: usize, manifold: &Manifold3D, friction: f64, restitution: f64, rolling_resistance: f64, softness: &Softness, body_a: &Body3D, body_b: &Body3D, bodies: &[f64], offset_a: usize, offset_b: usize) {
	let normal_x = manifold.normal_x;
	let normal_y = manifold.normal_y;
	let normal_z = manifold.normal_z;
	constraints[base + MANIFOLD_FRICTION] = friction;
	constraints[base + MANIFOLD_RESTITUTION] = restitution;
	constraints[base + MANIFOLD_BIAS_RATE] = softness.bias_rate;
	constraints[base + MANIFOLD_MASS_SCALE] = softness.mass_scale;
	constraints[base + MANIFOLD_IMPULSE_SCALE] = softness.impulse_scale;
	constraints[base + MANIFOLD_NORMAL] = normal_x;
	constraints[base + MANIFOLD_NORMAL + 1] = normal_y;
	constraints[base + MANIFOLD_NORMAL + 2] = normal_z;
	// 접선 둘.
	let is_upright = normal_y.abs() > 0.7;
	let mut tangent1_x = if is_upright {
		0.0
	}
	else {
		normal_z
	};
	let mut tangent1_y = if is_upright {
		-normal_z
	}
	else {
		0.0
	};
	let mut tangent1_z = if is_upright {
		normal_y
	}
	else {
		-normal_x
	};
	let tangent_length = (tangent1_x * tangent1_x + tangent1_y * tangent1_y + tangent1_z * tangent1_z).sqrt();
	tangent1_x = tangent1_x / tangent_length;
	tangent1_y = tangent1_y / tangent_length;
	tangent1_z = tangent1_z / tangent_length;
	let tangent2_x = normal_y * tangent1_z - normal_z * tangent1_y;
	let tangent2_y = normal_z * tangent1_x - normal_x * tangent1_z;
	let tangent2_z = normal_x * tangent1_y - normal_y * tangent1_x;
	constraints[base + MANIFOLD_TANGENT1] = tangent1_x;
	constraints[base + MANIFOLD_TANGENT1 + 1] = tangent1_y;
	constraints[base + MANIFOLD_TANGENT1 + 2] = tangent1_z;
	constraints[base + MANIFOLD_TANGENT2] = tangent2_x;
	constraints[base + MANIFOLD_TANGENT2 + 1] = tangent2_y;
	constraints[base + MANIFOLD_TANGENT2 + 2] = tangent2_z;

	let mass_ax = bodies[offset_a + 9];
	let mass_ay = bodies[offset_a + 10];
	let mass_az = bodies[offset_a + 11];
	let mass_bx = bodies[offset_b + 9];
	let mass_by = bodies[offset_b + 10];
	let mass_bz = bodies[offset_b + 11];
	let linear_mass = (mass_ax + mass_bx) * normal_x * normal_x + (mass_ay + mass_by) * normal_y * normal_y + (mass_az + mass_bz) * normal_z * normal_z;
	let inertia_a = offset_a + BODY_INVERSE_INERTIA;
	let inertia_b = offset_b + BODY_INVERSE_INERTIA;
	let velocity_x = bodies[offset_b] - bodies[offset_a];
	let velocity_y = bodies[offset_b + 1] - bodies[offset_a + 1];
	let velocity_z = bodies[offset_b + 2] - bodies[offset_a + 2];
	let linear_velocity = normal_x * velocity_x + normal_y * velocity_y + normal_z * velocity_z;
	let mut middle_x = 0.0;
	let mut middle_y = 0.0;
	let mut middle_z = 0.0;
	for index in 0..manifold.point_count {
		let point = base + MANIFOLD_POINTS + index * POINT_STRIDE;
		let point_x = manifold.points[index * 3];
		let point_y = manifold.points[index * 3 + 1];
		let point_z = manifold.points[index * 3 + 2];
		middle_x += point_x;
		middle_y += point_y;
		middle_z += point_z;
		let anchor_ax = point_x - body_a.center_x;
		let anchor_ay = point_y - body_a.center_y;
		let anchor_az = point_z - body_a.center_z;
		let anchor_bx = point_x - body_b.center_x;
		let anchor_by = point_y - body_b.center_y;
		let anchor_bz = point_z - body_b.center_z;
		let cross_ax = anchor_ay * normal_z - anchor_az * normal_y;
		let cross_ay = anchor_az * normal_x - anchor_ax * normal_z;
		let cross_az = anchor_ax * normal_y - anchor_ay * normal_x;
		let cross_bx = anchor_by * normal_z - anchor_bz * normal_y;
		let cross_by = anchor_bz * normal_x - anchor_bx * normal_z;
		let cross_bz = anchor_bx * normal_y - anchor_by * normal_x;
		let angular_ax = bodies[inertia_a] * cross_ax + bodies[inertia_a + 3] * cross_ay + bodies[inertia_a + 4] * cross_az;
		let angular_ay = bodies[inertia_a + 3] * cross_ax + bodies[inertia_a + 1] * cross_ay + bodies[inertia_a + 5] * cross_az;
		let angular_az = bodies[inertia_a + 4] * cross_ax + bodies[inertia_a + 5] * cross_ay + bodies[inertia_a + 2] * cross_az;
		let angular_bx = bodies[inertia_b] * cross_bx + bodies[inertia_b + 3] * cross_by + bodies[inertia_b + 4] * cross_bz;
		let angular_by = bodies[inertia_b + 3] * cross_bx + bodies[inertia_b + 1] * cross_by + bodies[inertia_b + 5] * cross_bz;
		let angular_bz = bodies[inertia_b + 4] * cross_bx + bodies[inertia_b + 5] * cross_by + bodies[inertia_b + 2] * cross_bz;
		constraints[point + POINT_ANCHOR_A] = anchor_ax;
		constraints[point + POINT_ANCHOR_A + 1] = anchor_ay;
		constraints[point + POINT_ANCHOR_A + 2] = anchor_az;
		constraints[point + POINT_ANCHOR_B] = anchor_bx;
		constraints[point + POINT_ANCHOR_B + 1] = anchor_by;
		constraints[point + POINT_ANCHOR_B + 2] = anchor_bz;
		constraints[point + POINT_CROSS_A] = cross_ax;
		constraints[point + POINT_CROSS_A + 1] = cross_ay;
		constraints[point + POINT_CROSS_A + 2] = cross_az;
		constraints[point + POINT_CROSS_B] = cross_bx;
		constraints[point + POINT_CROSS_B + 1] = cross_by;
		constraints[point + POINT_CROSS_B + 2] = cross_bz;
		constraints[point + POINT_ANGULAR_A] = angular_ax;
		constraints[point + POINT_ANGULAR_A + 1] = angular_ay;
		constraints[point + POINT_ANGULAR_A + 2] = angular_az;
		constraints[point + POINT_ANGULAR_B] = angular_bx;
		constraints[point + POINT_ANGULAR_B + 1] = angular_by;
		constraints[point + POINT_ANGULAR_B + 2] = angular_bz;
		constraints[point + POINT_SEPARATION] = manifold.separations[index] - ((anchor_bx - anchor_ax) * normal_x + (anchor_by - anchor_ay) * normal_y + (anchor_bz - anchor_az) * normal_z);
		let inverse_mass = linear_mass + (cross_ax * angular_ax + cross_ay * angular_ay + cross_az * angular_az) + (cross_bx * angular_bx + cross_by * angular_by + cross_bz * angular_bz);
		constraints[point + POINT_MASS] = if inverse_mass > 0.0 {
			1.0 / inverse_mass
		}
		else {
			0.0
		};
		constraints[point + POINT_IMPULSE] = manifold.normal_impulses[index];
		constraints[point + POINT_MAXIMUM_IMPULSE] = 0.0;
		constraints[point + POINT_VELOCITY] = linear_velocity
			+ (cross_bx * bodies[offset_b + 3] + cross_by * bodies[offset_b + 4] + cross_bz * bodies[offset_b + 5])
			- (cross_ax * bodies[offset_a + 3] + cross_ay * bodies[offset_a + 4] + cross_az * bodies[offset_a + 5]);
	}

	// 마찰은 접점들의 가운데에서.
	let scale = 1.0 / manifold.point_count as f64;
	middle_x = middle_x * scale;
	middle_y = middle_y * scale;
	middle_z = middle_z * scale;
	for index in 0..manifold.point_count {
		let offset_x = manifold.points[index * 3] - middle_x;
		let offset_y = manifold.points[index * 3 + 1] - middle_y;
		let offset_z = manifold.points[index * 3 + 2] - middle_z;
		constraints[base + MANIFOLD_POINTS + index * POINT_STRIDE + POINT_LEVER] = (offset_x * offset_x + offset_y * offset_y + offset_z * offset_z).sqrt();
	}
	let anchor_ax = middle_x - body_a.center_x;
	let anchor_ay = middle_y - body_a.center_y;
	let anchor_az = middle_z - body_a.center_z;
	let anchor_bx = middle_x - body_b.center_x;
	let anchor_by = middle_y - body_b.center_y;
	let anchor_bz = middle_z - body_b.center_z;
	constraints[base + MANIFOLD_ANCHOR_A] = anchor_ax;
	constraints[base + MANIFOLD_ANCHOR_A + 1] = anchor_ay;
	constraints[base + MANIFOLD_ANCHOR_A + 2] = anchor_az;
	constraints[base + MANIFOLD_ANCHOR_B] = anchor_bx;
	constraints[base + MANIFOLD_ANCHOR_B + 1] = anchor_by;
	constraints[base + MANIFOLD_ANCHOR_B + 2] = anchor_bz;
	let mass11 = compute_tangent_mass(bodies, offset_a, anchor_ax, anchor_ay, anchor_az, tangent1_x, tangent1_y, tangent1_z, tangent1_x, tangent1_y, tangent1_z) + compute_tangent_mass(bodies, offset_b, anchor_bx, anchor_by, anchor_bz, tangent1_x, tangent1_y, tangent1_z, tangent1_x, tangent1_y, tangent1_z);
	let mass22 = compute_tangent_mass(bodies, offset_a, anchor_ax, anchor_ay, anchor_az, tangent2_x, tangent2_y, tangent2_z, tangent2_x, tangent2_y, tangent2_z) + compute_tangent_mass(bodies, offset_b, anchor_bx, anchor_by, anchor_bz, tangent2_x, tangent2_y, tangent2_z, tangent2_x, tangent2_y, tangent2_z);
	let mass12 = compute_tangent_mass(bodies, offset_a, anchor_ax, anchor_ay, anchor_az, tangent1_x, tangent1_y, tangent1_z, tangent2_x, tangent2_y, tangent2_z) + compute_tangent_mass(bodies, offset_b, anchor_bx, anchor_by, anchor_bz, tangent1_x, tangent1_y, tangent1_z, tangent2_x, tangent2_y, tangent2_z);
	let determinant = mass11 * mass22 - mass12 * mass12;
	let inverse_determinant = if determinant > 0.0 {
		1.0 / determinant
	}
	else {
		0.0
	};
	constraints[base + MANIFOLD_TANGENT_MASS] = mass22 * inverse_determinant;
	constraints[base + MANIFOLD_TANGENT_MASS + 1] = mass11 * inverse_determinant;
	constraints[base + MANIFOLD_TANGENT_MASS + 2] = -mass12 * inverse_determinant;
	let twist_inverse_mass = compute_axis_inertia(bodies, inertia_a, normal_x, normal_y, normal_z) + compute_axis_inertia(bodies, inertia_b, normal_x, normal_y, normal_z);
	constraints[base + MANIFOLD_TWIST_MASS] = if twist_inverse_mass > 0.0 && manifold.point_count > 1 {
		1.0 / twist_inverse_mass
	}
	else {
		0.0
	};
	constraints[base + MANIFOLD_TANGENT_IMPULSE] = manifold.friction_x * tangent1_x + manifold.friction_y * tangent1_y + manifold.friction_z * tangent1_z;
	constraints[base + MANIFOLD_TANGENT_IMPULSE + 1] = manifold.friction_x * tangent2_x + manifold.friction_y * tangent2_y + manifold.friction_z * tangent2_z;
	constraints[base + MANIFOLD_TWIST_IMPULSE] = if manifold.point_count > 1 {
		manifold.twist_impulse
	}
	else {
		0.0
	};
	constraints[base + MANIFOLD_ROLLING_RESISTANCE] = rolling_resistance;
	for (axis_index, rolling_impulse) in manifold.rolling_impulse.iter().enumerate() {
		constraints[base + MANIFOLD_ROLLING_IMPULSE + axis_index] = if rolling_resistance > 0.0 {
			*rolling_impulse
		}
		else {
			0.0
		};
	}
}

//==============================================================================
/// 몸 하나가 두 방향 사이에 더하는 역질량. (첫 방향으로 준 충격이 둘째 방향에 내는 속도)
//==============================================================================
pub(crate) fn compute_tangent_mass(bodies: &[f64], offset: usize, anchor_x: f64, anchor_y: f64, anchor_z: f64, first_x: f64, first_y: f64, first_z: f64, second_x: f64, second_y: f64, second_z: f64) -> f64 {
	let cross1_x = anchor_y * first_z - anchor_z * first_y;
	let cross1_y = anchor_z * first_x - anchor_x * first_z;
	let cross1_z = anchor_x * first_y - anchor_y * first_x;
	let cross2_x = anchor_y * second_z - anchor_z * second_y;
	let cross2_y = anchor_z * second_x - anchor_x * second_z;
	let cross2_z = anchor_x * second_y - anchor_y * second_x;
	let inertia = offset + BODY_INVERSE_INERTIA;
	let angular_x = bodies[inertia] * cross1_x + bodies[inertia + 3] * cross1_y + bodies[inertia + 4] * cross1_z;
	let angular_y = bodies[inertia + 3] * cross1_x + bodies[inertia + 1] * cross1_y + bodies[inertia + 5] * cross1_z;
	let angular_z = bodies[inertia + 4] * cross1_x + bodies[inertia + 5] * cross1_y + bodies[inertia + 2] * cross1_z;
	bodies[offset + 9] * first_x * second_x + bodies[offset + 10] * first_y * second_y + bodies[offset + 11] * first_z * second_z + (cross2_x * angular_x + cross2_y * angular_y + cross2_z * angular_z)
}

//==============================================================================
/// 축에 대한 역관성.
//==============================================================================
pub(crate) fn compute_axis_inertia(bodies: &[f64], inertia: usize, axis_x: f64, axis_y: f64, axis_z: f64) -> f64 {
	let angular_x = bodies[inertia] * axis_x + bodies[inertia + 3] * axis_y + bodies[inertia + 4] * axis_z;
	let angular_y = bodies[inertia + 3] * axis_x + bodies[inertia + 1] * axis_y + bodies[inertia + 5] * axis_z;
	let angular_z = bodies[inertia + 4] * axis_x + bodies[inertia + 5] * axis_y + bodies[inertia + 2] * axis_z;
	axis_x * angular_x + axis_y * angular_y + axis_z * angular_z
}

//==============================================================================
/// 몸에 충격 주기. (sign 이 -1 이면 거꾸로, 팔은 질량 중심에서)
//==============================================================================
pub(crate) fn apply_solver_impulse(bodies: &mut [f64], offset: usize, sign: f64, impulse_x: f64, impulse_y: f64, impulse_z: f64, angular_x: f64, angular_y: f64, angular_z: f64) {
	let inertia = offset + BODY_INVERSE_INERTIA;
	bodies[offset] += sign * bodies[offset + 9] * impulse_x;
	bodies[offset + 1] += sign * bodies[offset + 10] * impulse_y;
	bodies[offset + 2] += sign * bodies[offset + 11] * impulse_z;
	bodies[offset + 3] += sign * (bodies[inertia] * angular_x + bodies[inertia + 3] * angular_y + bodies[inertia + 4] * angular_z);
	bodies[offset + 4] += sign * (bodies[inertia + 3] * angular_x + bodies[inertia + 1] * angular_y + bodies[inertia + 5] * angular_z);
	bodies[offset + 5] += sign * (bodies[inertia + 4] * angular_x + bodies[inertia + 5] * angular_y + bodies[inertia + 2] * angular_z);
}

//==============================================================================
/// 매니폴드 웜 스타트. (앞 걸음의 충격을 먼저 준다)
//==============================================================================
pub(crate) fn warm_start_manifold(constraints: &[f64], base: usize, point_count: usize, bodies: &mut [f64], offset_a: usize, offset_b: usize) {
	let normal_x = constraints[base + MANIFOLD_NORMAL];
	let normal_y = constraints[base + MANIFOLD_NORMAL + 1];
	let normal_z = constraints[base + MANIFOLD_NORMAL + 2];
	let tangent_impulse1 = constraints[base + MANIFOLD_TANGENT_IMPULSE];
	let tangent_impulse2 = constraints[base + MANIFOLD_TANGENT_IMPULSE + 1];
	let friction_x = tangent_impulse1 * constraints[base + MANIFOLD_TANGENT1] + tangent_impulse2 * constraints[base + MANIFOLD_TANGENT2];
	let friction_y = tangent_impulse1 * constraints[base + MANIFOLD_TANGENT1 + 1] + tangent_impulse2 * constraints[base + MANIFOLD_TANGENT2 + 1];
	let friction_z = tangent_impulse1 * constraints[base + MANIFOLD_TANGENT1 + 2] + tangent_impulse2 * constraints[base + MANIFOLD_TANGENT2 + 2];
	let twist_impulse = constraints[base + MANIFOLD_TWIST_IMPULSE];
	let mut impulse = 0.0;
	// 각 충격은 팔 x 충격을 모아 한 번에 준다.
	let mut cross_ax = 0.0;
	let mut cross_ay = 0.0;
	let mut cross_az = 0.0;
	let mut cross_bx = 0.0;
	let mut cross_by = 0.0;
	let mut cross_bz = 0.0;
	for index in 0..point_count {
		let point = base + MANIFOLD_POINTS + index * POINT_STRIDE;
		let normal_impulse = constraints[point + POINT_IMPULSE];
		impulse += normal_impulse;
		cross_ax += normal_impulse * constraints[point + POINT_CROSS_A];
		cross_ay += normal_impulse * constraints[point + POINT_CROSS_A + 1];
		cross_az += normal_impulse * constraints[point + POINT_CROSS_A + 2];
		cross_bx += normal_impulse * constraints[point + POINT_CROSS_B];
		cross_by += normal_impulse * constraints[point + POINT_CROSS_B + 1];
		cross_bz += normal_impulse * constraints[point + POINT_CROSS_B + 2];
	}
	let anchor_ax = constraints[base + MANIFOLD_ANCHOR_A];
	let anchor_ay = constraints[base + MANIFOLD_ANCHOR_A + 1];
	let anchor_az = constraints[base + MANIFOLD_ANCHOR_A + 2];
	let anchor_bx = constraints[base + MANIFOLD_ANCHOR_B];
	let anchor_by = constraints[base + MANIFOLD_ANCHOR_B + 1];
	let anchor_bz = constraints[base + MANIFOLD_ANCHOR_B + 2];
	let total_x = impulse * normal_x + friction_x;
	let total_y = impulse * normal_y + friction_y;
	let total_z = impulse * normal_z + friction_z;
	apply_solver_impulse(
		bodies, offset_a, -1.0, total_x, total_y, total_z,
		cross_ax + (anchor_ay * friction_z - anchor_az * friction_y) + twist_impulse * normal_x,
		cross_ay + (anchor_az * friction_x - anchor_ax * friction_z) + twist_impulse * normal_y,
		cross_az + (anchor_ax * friction_y - anchor_ay * friction_x) + twist_impulse * normal_z
	);
	apply_solver_impulse(
		bodies, offset_b, 1.0, total_x, total_y, total_z,
		cross_bx + (anchor_by * friction_z - anchor_bz * friction_y) + twist_impulse * normal_x,
		cross_by + (anchor_bz * friction_x - anchor_bx * friction_z) + twist_impulse * normal_y,
		cross_bz + (anchor_bx * friction_y - anchor_by * friction_x) + twist_impulse * normal_z
	);
	if constraints[base + MANIFOLD_ROLLING_RESISTANCE] > 0.0 {
		apply_solver_angular_impulse(bodies, offset_a, offset_b, constraints[base + MANIFOLD_ROLLING_IMPULSE], constraints[base + MANIFOLD_ROLLING_IMPULSE + 1], constraints[base + MANIFOLD_ROLLING_IMPULSE + 2]);
	}
}

//==============================================================================
/// 두 몸에 각 충격만 주기. (A 에는 거꾸로)
//==============================================================================
fn apply_solver_angular_impulse(bodies: &mut [f64], offset_a: usize, offset_b: usize, angular_x: f64, angular_y: f64, angular_z: f64) {
	let inertia_a = offset_a + BODY_INVERSE_INERTIA;
	let inertia_b = offset_b + BODY_INVERSE_INERTIA;
	bodies[offset_a + 3] -= bodies[inertia_a] * angular_x + bodies[inertia_a + 3] * angular_y + bodies[inertia_a + 4] * angular_z;
	bodies[offset_a + 4] -= bodies[inertia_a + 3] * angular_x + bodies[inertia_a + 1] * angular_y + bodies[inertia_a + 5] * angular_z;
	bodies[offset_a + 5] -= bodies[inertia_a + 4] * angular_x + bodies[inertia_a + 5] * angular_y + bodies[inertia_a + 2] * angular_z;
	bodies[offset_b + 3] += bodies[inertia_b] * angular_x + bodies[inertia_b + 3] * angular_y + bodies[inertia_b + 4] * angular_z;
	bodies[offset_b + 4] += bodies[inertia_b + 3] * angular_x + bodies[inertia_b + 1] * angular_y + bodies[inertia_b + 5] * angular_z;
	bodies[offset_b + 5] += bodies[inertia_b + 4] * angular_x + bodies[inertia_b + 5] * angular_y + bodies[inertia_b + 2] * angular_z;
}

//==============================================================================
/// 구름 저항 풀기. (두 몸의 각속도 차이를 없애되 각 충격의 크기를 저항 x 누르는 충격으로 자른다)
/// - 밀어내기를 푼 뒤에 푼다. (먼저 풀면 겹침을 밀어내는 몫까지 누르는 충격으로 세어 저항이 속력에 따라 커진다)
/// - 각속도 차이를 없애는 각 충격은 두 역관성의 합을 거꾸로 푼 것이다. 회전축을 잠가 거꾸로 풀 수 없으면 도는 방향의 유효 관성으로 푼다.
//==============================================================================
fn solve_rolling_resistance(constraints: &mut [f64], base: usize, point_count: usize, bodies: &mut [f64], offset_a: usize, offset_b: usize) {
	let mut total_impulse = 0.0;
	for index in 0..point_count {
		total_impulse += constraints[base + MANIFOLD_POINTS + index * POINT_STRIDE + POINT_IMPULSE];
	}
	let inertia_a = offset_a + BODY_INVERSE_INERTIA;
	let inertia_b = offset_b + BODY_INVERSE_INERTIA;
	let inverse_xx = bodies[inertia_a] + bodies[inertia_b];
	let inverse_yy = bodies[inertia_a + 1] + bodies[inertia_b + 1];
	let inverse_zz = bodies[inertia_a + 2] + bodies[inertia_b + 2];
	let inverse_xy = bodies[inertia_a + 3] + bodies[inertia_b + 3];
	let inverse_xz = bodies[inertia_a + 4] + bodies[inertia_b + 4];
	let inverse_yz = bodies[inertia_a + 5] + bodies[inertia_b + 5];
	let velocity_x = bodies[offset_b + 3] - bodies[offset_a + 3];
	let velocity_y = bodies[offset_b + 4] - bodies[offset_a + 4];
	let velocity_z = bodies[offset_b + 5] - bodies[offset_a + 5];
	let cofactor_xx = inverse_yy * inverse_zz - inverse_yz * inverse_yz;
	let cofactor_xy = inverse_xz * inverse_yz - inverse_xy * inverse_zz;
	let cofactor_xz = inverse_xy * inverse_yz - inverse_xz * inverse_yy;
	let determinant = inverse_xx * cofactor_xx + inverse_xy * cofactor_xy + inverse_xz * cofactor_xz;
	let (stop_x, stop_y, stop_z) = if determinant > 0.0 {
		let cofactor_yy = inverse_xx * inverse_zz - inverse_xz * inverse_xz;
		let cofactor_yz = inverse_xy * inverse_xz - inverse_xx * inverse_yz;
		let cofactor_zz = inverse_xx * inverse_yy - inverse_xy * inverse_xy;
		let inverse_determinant = 1.0 / determinant;
		(
			inverse_determinant * (cofactor_xx * velocity_x + cofactor_xy * velocity_y + cofactor_xz * velocity_z),
			inverse_determinant * (cofactor_xy * velocity_x + cofactor_yy * velocity_y + cofactor_yz * velocity_z),
			inverse_determinant * (cofactor_xz * velocity_x + cofactor_yz * velocity_y + cofactor_zz * velocity_z),
		)
	}
	else {
		let change_x = inverse_xx * velocity_x + inverse_xy * velocity_y + inverse_xz * velocity_z;
		let change_y = inverse_xy * velocity_x + inverse_yy * velocity_y + inverse_yz * velocity_z;
		let change_z = inverse_xz * velocity_x + inverse_yz * velocity_y + inverse_zz * velocity_z;
		let denominator = velocity_x * change_x + velocity_y * change_y + velocity_z * change_z;
		let scale = if denominator > 0.0 {
			(velocity_x * velocity_x + velocity_y * velocity_y + velocity_z * velocity_z) / denominator
		}
		else {
			0.0
		};
		(scale * velocity_x, scale * velocity_y, scale * velocity_z)
	};
	let old_x = constraints[base + MANIFOLD_ROLLING_IMPULSE];
	let old_y = constraints[base + MANIFOLD_ROLLING_IMPULSE + 1];
	let old_z = constraints[base + MANIFOLD_ROLLING_IMPULSE + 2];
	let mut new_x = old_x - stop_x;
	let mut new_y = old_y - stop_y;
	let mut new_z = old_z - stop_z;
	let maximum_impulse = constraints[base + MANIFOLD_ROLLING_RESISTANCE] * total_impulse;
	let length_squared = new_x * new_x + new_y * new_y + new_z * new_z;
	if length_squared > maximum_impulse * maximum_impulse {
		let ratio = maximum_impulse / length_squared.sqrt();
		new_x *= ratio;
		new_y *= ratio;
		new_z *= ratio;
	}
	constraints[base + MANIFOLD_ROLLING_IMPULSE] = new_x;
	constraints[base + MANIFOLD_ROLLING_IMPULSE + 1] = new_y;
	constraints[base + MANIFOLD_ROLLING_IMPULSE + 2] = new_z;
	apply_solver_angular_impulse(bodies, offset_a, offset_b, new_x - old_x, new_y - old_y, new_z - old_z);
}

//==============================================================================
/// 매니폴드 풀기. (useBias 면 겹침을 부드럽게 밀어내고, 아니면 속도만 맞춘다(이완))
//==============================================================================
pub(crate) fn solve_manifold(constraints: &mut [f64], base: usize, point_count: usize, bodies: &mut [f64], offset_a: usize, offset_b: usize, inverse_sub_step_time: f64, maximum_bias_velocity: f64, use_bias: bool) {
	let normal_x = constraints[base + MANIFOLD_NORMAL];
	let normal_y = constraints[base + MANIFOLD_NORMAL + 1];
	let normal_z = constraints[base + MANIFOLD_NORMAL + 2];
	let mass_ax = bodies[offset_a + 9];
	let mass_ay = bodies[offset_a + 10];
	let mass_az = bodies[offset_a + 11];
	let mass_bx = bodies[offset_b + 9];
	let mass_by = bodies[offset_b + 10];
	let mass_bz = bodies[offset_b + 11];
	let mut velocity_ax = bodies[offset_a];
	let mut velocity_ay = bodies[offset_a + 1];
	let mut velocity_az = bodies[offset_a + 2];
	let mut angular_ax = bodies[offset_a + 3];
	let mut angular_ay = bodies[offset_a + 4];
	let mut angular_az = bodies[offset_a + 5];
	let mut velocity_bx = bodies[offset_b];
	let mut velocity_by = bodies[offset_b + 1];
	let mut velocity_bz = bodies[offset_b + 2];
	let mut angular_bx = bodies[offset_b + 3];
	let mut angular_by = bodies[offset_b + 4];
	let mut angular_bz = bodies[offset_b + 5];

	// 마찰의 한도는 지금까지 모은 밀어내는 충격으로. (마찰을 먼저 풀고 밀어내기를 뒤에 풀어야 겹치지 않는 쪽이 더 정확하다)
	let mut total_impulse = 0.0;
	let mut total_twist = 0.0;
	for index in 0..point_count {
		let point = base + MANIFOLD_POINTS + index * POINT_STRIDE;
		total_impulse += constraints[point + POINT_IMPULSE];
		total_twist += constraints[point + POINT_IMPULSE] * constraints[point + POINT_LEVER];
	}
	let friction = constraints[base + MANIFOLD_FRICTION];
	let inertia_a = offset_a + BODY_INVERSE_INERTIA;
	let inertia_b = offset_b + BODY_INVERSE_INERTIA;

	// 비틀림 마찰.
	let twist_mass = constraints[base + MANIFOLD_TWIST_MASS];
	if twist_mass > 0.0 {
		let twist_velocity = (angular_bx - angular_ax) * normal_x + (angular_by - angular_ay) * normal_y + (angular_bz - angular_az) * normal_z;
		let maximum_twist = friction * total_twist;
		let old_impulse = constraints[base + MANIFOLD_TWIST_IMPULSE];
		let mut new_impulse = old_impulse - twist_mass * twist_velocity;
		if new_impulse > maximum_twist {
			new_impulse = maximum_twist;
		}
		else if new_impulse < -maximum_twist {
			new_impulse = -maximum_twist;
		}
		constraints[base + MANIFOLD_TWIST_IMPULSE] = new_impulse;
		let impulse = new_impulse - old_impulse;
		let twist_x = impulse * normal_x;
		let twist_y = impulse * normal_y;
		let twist_z = impulse * normal_z;
		angular_ax -= bodies[inertia_a] * twist_x + bodies[inertia_a + 3] * twist_y + bodies[inertia_a + 4] * twist_z;
		angular_ay -= bodies[inertia_a + 3] * twist_x + bodies[inertia_a + 1] * twist_y + bodies[inertia_a + 5] * twist_z;
		angular_az -= bodies[inertia_a + 4] * twist_x + bodies[inertia_a + 5] * twist_y + bodies[inertia_a + 2] * twist_z;
		angular_bx += bodies[inertia_b] * twist_x + bodies[inertia_b + 3] * twist_y + bodies[inertia_b + 4] * twist_z;
		angular_by += bodies[inertia_b + 3] * twist_x + bodies[inertia_b + 1] * twist_y + bodies[inertia_b + 5] * twist_z;
		angular_bz += bodies[inertia_b + 4] * twist_x + bodies[inertia_b + 5] * twist_y + bodies[inertia_b + 2] * twist_z;
	}

	// 미끄럼 마찰.
	let anchor_ax = constraints[base + MANIFOLD_ANCHOR_A];
	let anchor_ay = constraints[base + MANIFOLD_ANCHOR_A + 1];
	let anchor_az = constraints[base + MANIFOLD_ANCHOR_A + 2];
	let anchor_bx = constraints[base + MANIFOLD_ANCHOR_B];
	let anchor_by = constraints[base + MANIFOLD_ANCHOR_B + 1];
	let anchor_bz = constraints[base + MANIFOLD_ANCHOR_B + 2];
	let tangent1_x = constraints[base + MANIFOLD_TANGENT1];
	let tangent1_y = constraints[base + MANIFOLD_TANGENT1 + 1];
	let tangent1_z = constraints[base + MANIFOLD_TANGENT1 + 2];
	let tangent2_x = constraints[base + MANIFOLD_TANGENT2];
	let tangent2_y = constraints[base + MANIFOLD_TANGENT2 + 1];
	let tangent2_z = constraints[base + MANIFOLD_TANGENT2 + 2];
	let relative_x = velocity_bx + (angular_by * anchor_bz - angular_bz * anchor_by) - velocity_ax - (angular_ay * anchor_az - angular_az * anchor_ay);
	let relative_y = velocity_by + (angular_bz * anchor_bx - angular_bx * anchor_bz) - velocity_ay - (angular_az * anchor_ax - angular_ax * anchor_az);
	let relative_z = velocity_bz + (angular_bx * anchor_by - angular_by * anchor_bx) - velocity_az - (angular_ax * anchor_ay - angular_ay * anchor_ax);
	let slide1 = relative_x * tangent1_x + relative_y * tangent1_y + relative_z * tangent1_z;
	let slide2 = relative_x * tangent2_x + relative_y * tangent2_y + relative_z * tangent2_z;
	let old_impulse1 = constraints[base + MANIFOLD_TANGENT_IMPULSE];
	let old_impulse2 = constraints[base + MANIFOLD_TANGENT_IMPULSE + 1];
	let mut new_impulse1 = old_impulse1 - (constraints[base + MANIFOLD_TANGENT_MASS] * slide1 + constraints[base + MANIFOLD_TANGENT_MASS + 2] * slide2);
	let mut new_impulse2 = old_impulse2 - (constraints[base + MANIFOLD_TANGENT_MASS + 2] * slide1 + constraints[base + MANIFOLD_TANGENT_MASS + 1] * slide2);
	let maximum_friction = friction * total_impulse;
	let friction_squared = new_impulse1 * new_impulse1 + new_impulse2 * new_impulse2;
	if friction_squared > maximum_friction * maximum_friction {
		let ratio = maximum_friction / friction_squared.sqrt();
		new_impulse1 = new_impulse1 * ratio;
		new_impulse2 = new_impulse2 * ratio;
	}
	constraints[base + MANIFOLD_TANGENT_IMPULSE] = new_impulse1;
	constraints[base + MANIFOLD_TANGENT_IMPULSE + 1] = new_impulse2;
	let change1 = new_impulse1 - old_impulse1;
	let change2 = new_impulse2 - old_impulse2;
	let impulse_x = change1 * tangent1_x + change2 * tangent2_x;
	let impulse_y = change1 * tangent1_y + change2 * tangent2_y;
	let impulse_z = change1 * tangent1_z + change2 * tangent2_z;
	let cross_ax = anchor_ay * impulse_z - anchor_az * impulse_y;
	let cross_ay = anchor_az * impulse_x - anchor_ax * impulse_z;
	let cross_az = anchor_ax * impulse_y - anchor_ay * impulse_x;
	let cross_bx = anchor_by * impulse_z - anchor_bz * impulse_y;
	let cross_by = anchor_bz * impulse_x - anchor_bx * impulse_z;
	let cross_bz = anchor_bx * impulse_y - anchor_by * impulse_x;
	velocity_ax -= mass_ax * impulse_x;
	velocity_ay -= mass_ay * impulse_y;
	velocity_az -= mass_az * impulse_z;
	angular_ax -= bodies[inertia_a] * cross_ax + bodies[inertia_a + 3] * cross_ay + bodies[inertia_a + 4] * cross_az;
	angular_ay -= bodies[inertia_a + 3] * cross_ax + bodies[inertia_a + 1] * cross_ay + bodies[inertia_a + 5] * cross_az;
	angular_az -= bodies[inertia_a + 4] * cross_ax + bodies[inertia_a + 5] * cross_ay + bodies[inertia_a + 2] * cross_az;
	velocity_bx += mass_bx * impulse_x;
	velocity_by += mass_by * impulse_y;
	velocity_bz += mass_bz * impulse_z;
	angular_bx += bodies[inertia_b] * cross_bx + bodies[inertia_b + 3] * cross_by + bodies[inertia_b + 4] * cross_bz;
	angular_by += bodies[inertia_b + 3] * cross_bx + bodies[inertia_b + 1] * cross_by + bodies[inertia_b + 5] * cross_bz;
	angular_bz += bodies[inertia_b + 4] * cross_bx + bodies[inertia_b + 5] * cross_by + bodies[inertia_b + 2] * cross_bz;

	// 걸음 회전을 거꾸로 돌린 법선. (돌아간 팔의 법선 몫을 팔마다 곱 셋으로 셈한다)
	let matrix_a = offset_a + BODY_MATRIX;
	let matrix_b = offset_b + BODY_MATRIX;
	let normal_ax = bodies[matrix_a] * normal_x + bodies[matrix_a + 3] * normal_y + bodies[matrix_a + 6] * normal_z;
	let normal_ay = bodies[matrix_a + 1] * normal_x + bodies[matrix_a + 4] * normal_y + bodies[matrix_a + 7] * normal_z;
	let normal_az = bodies[matrix_a + 2] * normal_x + bodies[matrix_a + 5] * normal_y + bodies[matrix_a + 8] * normal_z;
	let normal_bx = bodies[matrix_b] * normal_x + bodies[matrix_b + 3] * normal_y + bodies[matrix_b + 6] * normal_z;
	let normal_by = bodies[matrix_b + 1] * normal_x + bodies[matrix_b + 4] * normal_y + bodies[matrix_b + 7] * normal_z;
	let normal_bz = bodies[matrix_b + 2] * normal_x + bodies[matrix_b + 5] * normal_y + bodies[matrix_b + 8] * normal_z;
	let delta_distance = (bodies[offset_b + 6] - bodies[offset_a + 6]) * normal_x + (bodies[offset_b + 7] - bodies[offset_a + 7]) * normal_y + (bodies[offset_b + 8] - bodies[offset_a + 8]) * normal_z;
	let bias_rate = constraints[base + MANIFOLD_BIAS_RATE];

	// 밀어내기.
	for index in 0..point_count {
		let point = base + MANIFOLD_POINTS + index * POINT_STRIDE;
		let separation = delta_distance
			+ (normal_bx * constraints[point + POINT_ANCHOR_B] + normal_by * constraints[point + POINT_ANCHOR_B + 1] + normal_bz * constraints[point + POINT_ANCHOR_B + 2])
			- (normal_ax * constraints[point + POINT_ANCHOR_A] + normal_ay * constraints[point + POINT_ANCHOR_A + 1] + normal_az * constraints[point + POINT_ANCHOR_A + 2])
			+ constraints[point + POINT_SEPARATION];
		let mut velocity_bias = 0.0;
		let mut mass_scale = 1.0;
		let mut impulse_scale = 0.0;
		if separation > 0.0 {
			// 앞질러 보기. (닿기 전이면 닿을 만큼만 다가가게 한다)
			velocity_bias = separation * inverse_sub_step_time;
		}
		else if use_bias {
			velocity_bias = bias_rate * separation;
			if velocity_bias < -maximum_bias_velocity {
				velocity_bias = -maximum_bias_velocity;
			}
			mass_scale = constraints[base + MANIFOLD_MASS_SCALE];
			impulse_scale = constraints[base + MANIFOLD_IMPULSE_SCALE];
		}
		let normal_velocity = (velocity_bx - velocity_ax) * normal_x + (velocity_by - velocity_ay) * normal_y + (velocity_bz - velocity_az) * normal_z
			+ (angular_bx * constraints[point + POINT_CROSS_B] + angular_by * constraints[point + POINT_CROSS_B + 1] + angular_bz * constraints[point + POINT_CROSS_B + 2])
			- (angular_ax * constraints[point + POINT_CROSS_A] + angular_ay * constraints[point + POINT_CROSS_A + 1] + angular_az * constraints[point + POINT_CROSS_A + 2]);
		let old_impulse = constraints[point + POINT_IMPULSE];
		let mut new_impulse = old_impulse - constraints[point + POINT_MASS] * mass_scale * (normal_velocity + velocity_bias) - impulse_scale * old_impulse;
		if !(new_impulse > 0.0) {
			new_impulse = 0.0;
		}
		let impulse = new_impulse - old_impulse;
		constraints[point + POINT_IMPULSE] = new_impulse;
		if new_impulse > constraints[point + POINT_MAXIMUM_IMPULSE] {
			constraints[point + POINT_MAXIMUM_IMPULSE] = new_impulse;
		}
		velocity_ax -= mass_ax * impulse * normal_x;
		velocity_ay -= mass_ay * impulse * normal_y;
		velocity_az -= mass_az * impulse * normal_z;
		angular_ax -= impulse * constraints[point + POINT_ANGULAR_A];
		angular_ay -= impulse * constraints[point + POINT_ANGULAR_A + 1];
		angular_az -= impulse * constraints[point + POINT_ANGULAR_A + 2];
		velocity_bx += mass_bx * impulse * normal_x;
		velocity_by += mass_by * impulse * normal_y;
		velocity_bz += mass_bz * impulse * normal_z;
		angular_bx += impulse * constraints[point + POINT_ANGULAR_B];
		angular_by += impulse * constraints[point + POINT_ANGULAR_B + 1];
		angular_bz += impulse * constraints[point + POINT_ANGULAR_B + 2];
	}
	bodies[offset_a] = velocity_ax;
	bodies[offset_a + 1] = velocity_ay;
	bodies[offset_a + 2] = velocity_az;
	bodies[offset_a + 3] = angular_ax;
	bodies[offset_a + 4] = angular_ay;
	bodies[offset_a + 5] = angular_az;
	bodies[offset_b] = velocity_bx;
	bodies[offset_b + 1] = velocity_by;
	bodies[offset_b + 2] = velocity_bz;
	bodies[offset_b + 3] = angular_bx;
	bodies[offset_b + 4] = angular_by;
	bodies[offset_b + 5] = angular_bz;
	if constraints[base + MANIFOLD_ROLLING_RESISTANCE] > 0.0 {
		solve_rolling_resistance(constraints, base, point_count, bodies, offset_a, offset_b);
	}
}

//==============================================================================
/// 반발. (하위 걸음이 끝난 뒤 한 번, 처음 다가오던 속력이 문턱보다 크고 실제로 밀어낸 점만)
//==============================================================================
pub(crate) fn apply_manifold_restitution(constraints: &mut [f64], base: usize, point_count: usize, bodies: &mut [f64], offset_a: usize, offset_b: usize, threshold: f64) {
	let restitution = constraints[base + MANIFOLD_RESTITUTION];
	if restitution == 0.0 {
		return;
	}
	let normal_x = constraints[base + MANIFOLD_NORMAL];
	let normal_y = constraints[base + MANIFOLD_NORMAL + 1];
	let normal_z = constraints[base + MANIFOLD_NORMAL + 2];
	for index in 0..point_count {
		let point = base + MANIFOLD_POINTS + index * POINT_STRIDE;
		if constraints[point + POINT_VELOCITY] > -threshold || constraints[point + POINT_MAXIMUM_IMPULSE] == 0.0 {
			continue;
		}
		let normal_velocity = (bodies[offset_b] - bodies[offset_a]) * normal_x + (bodies[offset_b + 1] - bodies[offset_a + 1]) * normal_y + (bodies[offset_b + 2] - bodies[offset_a + 2]) * normal_z
			+ (bodies[offset_b + 3] * constraints[point + POINT_CROSS_B] + bodies[offset_b + 4] * constraints[point + POINT_CROSS_B + 1] + bodies[offset_b + 5] * constraints[point + POINT_CROSS_B + 2])
			- (bodies[offset_a + 3] * constraints[point + POINT_CROSS_A] + bodies[offset_a + 4] * constraints[point + POINT_CROSS_A + 1] + bodies[offset_a + 5] * constraints[point + POINT_CROSS_A + 2]);
		let old_impulse = constraints[point + POINT_IMPULSE];
		let mut new_impulse = old_impulse - constraints[point + POINT_MASS] * (normal_velocity + restitution * constraints[point + POINT_VELOCITY]);
		if !(new_impulse > 0.0) {
			new_impulse = 0.0;
		}
		let impulse = new_impulse - old_impulse;
		constraints[point + POINT_IMPULSE] = new_impulse;
		if new_impulse > constraints[point + POINT_MAXIMUM_IMPULSE] {
			constraints[point + POINT_MAXIMUM_IMPULSE] = new_impulse;
		}
		bodies[offset_a] -= bodies[offset_a + 9] * impulse * normal_x;
		bodies[offset_a + 1] -= bodies[offset_a + 10] * impulse * normal_y;
		bodies[offset_a + 2] -= bodies[offset_a + 11] * impulse * normal_z;
		bodies[offset_a + 3] -= impulse * constraints[point + POINT_ANGULAR_A];
		bodies[offset_a + 4] -= impulse * constraints[point + POINT_ANGULAR_A + 1];
		bodies[offset_a + 5] -= impulse * constraints[point + POINT_ANGULAR_A + 2];
		bodies[offset_b] += bodies[offset_b + 9] * impulse * normal_x;
		bodies[offset_b + 1] += bodies[offset_b + 10] * impulse * normal_y;
		bodies[offset_b + 2] += bodies[offset_b + 11] * impulse * normal_z;
		bodies[offset_b + 3] += impulse * constraints[point + POINT_ANGULAR_B];
		bodies[offset_b + 4] += impulse * constraints[point + POINT_ANGULAR_B + 1];
		bodies[offset_b + 5] += impulse * constraints[point + POINT_ANGULAR_B + 2];
	}
}

//==============================================================================
/// 푼 충격을 매니폴드에 되적기. (다음 걸음의 웜 스타트와 맞은 세기 사건)
//==============================================================================
pub(crate) fn store_manifold_impulses(constraints: &[f64], base: usize, manifold: &mut Manifold3D) {
	let tangent_impulse1 = constraints[base + MANIFOLD_TANGENT_IMPULSE];
	let tangent_impulse2 = constraints[base + MANIFOLD_TANGENT_IMPULSE + 1];
	manifold.friction_x = tangent_impulse1 * constraints[base + MANIFOLD_TANGENT1] + tangent_impulse2 * constraints[base + MANIFOLD_TANGENT2];
	manifold.friction_y = tangent_impulse1 * constraints[base + MANIFOLD_TANGENT1 + 1] + tangent_impulse2 * constraints[base + MANIFOLD_TANGENT2 + 1];
	manifold.friction_z = tangent_impulse1 * constraints[base + MANIFOLD_TANGENT1 + 2] + tangent_impulse2 * constraints[base + MANIFOLD_TANGENT2 + 2];
	manifold.twist_impulse = constraints[base + MANIFOLD_TWIST_IMPULSE];
	manifold.rolling_impulse.copy_from_slice(&constraints[base + MANIFOLD_ROLLING_IMPULSE..base + MANIFOLD_ROLLING_IMPULSE + 3]);
	manifold.approach_speed = 0.0;
	manifold.hit_impulse = 0.0;
	for index in 0..manifold.point_count {
		let point = base + MANIFOLD_POINTS + index * POINT_STRIDE;
		manifold.normal_impulses[index] = constraints[point + POINT_IMPULSE];
		if constraints[point + POINT_MAXIMUM_IMPULSE] > 0.0 {
			manifold.hit_impulse += constraints[point + POINT_MAXIMUM_IMPULSE];
			manifold.approach_speed = js_max(manifold.approach_speed, -constraints[point + POINT_VELOCITY]);
		}
	}
}
