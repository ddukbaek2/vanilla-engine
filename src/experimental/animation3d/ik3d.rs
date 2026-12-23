//==============================================================================
//! 3D 역운동학. (자세를 셈한 뒤 끝 관절이 목표에 닿게 관절 회전을 고친다: 두 뼈, 보기, 사슬, 원본 src/experimental/animation3d/ik3d.js)
//! - 초안: 0.4.0 뒤 기능, API 가 바뀔 수 있다.
//! - 목표와 방향은 모두 모델 공간이다. 월드 자리는 모델 행렬의 역으로 바꿔 넣는다. (Matrix4::create_inverse 와 transform_point)
//! - 관절의 회전만 고친다. 뼈 길이는 그대로다. 부모의 크기가 축마다 다르면 정확히 닿지 않을 수 있다.
//==============================================================================
use super::pose3d::Pose3D;
use super::posemath3d::{calculate_perpendicular_vector, calculate_rotation_between, lerp_quaternion, multiply_quaternion, normalize_vector, read_quaternion, read_vector, rotate_vector, rotate_vector_inverse, slerp_quaternion, POSE_MATH_EPSILON};
use super::skeleton3d::{Skeleton3D, POSE3D_JOINT_VALUE_COUNT};
use crate::base::quaternion::Quaternion;
use crate::base::trigonometry;
use crate::base::vector3::Vector3;
use crate::experimental::jsmath::{js_max, js_min};
use std::f64::consts::PI;
use std::rc::Rc;

// 돌지 않는 쿼터니언.
const IDENTITY_ROTATION: [f64; 4] = [0.0, 0.0, 0.0, 1.0];

// 모델 공간의 위 방향.
const UP_DIRECTION: [f64; 3] = [0.0, 1.0, 0.0];

// 두 방향의 외적이 이보다 짧으면 나란하다고 본다.
const PARALLEL_TOLERANCE: f64 = 1e-6;

//==============================================================================
/// 관절의 모델 공간 자리 읽기.
//==============================================================================
fn read_joint_position(pose: &Pose3D, joint_index: usize) -> [f64; 3] {
	read_vector(pose.get_model_values(), joint_index * POSE3D_JOINT_VALUE_COUNT)
}

//==============================================================================
/// 관절의 모델 공간 돌림 읽기.
//==============================================================================
fn read_joint_rotation(pose: &Pose3D, joint_index: usize) -> [f64; 4] {
	read_quaternion(pose.get_model_values(), joint_index * POSE3D_JOINT_VALUE_COUNT + 3)
}

//==============================================================================
/// 두 관절 사이의 방향과 길이.
//==============================================================================
fn calculate_joint_direction(pose: &Pose3D, from_joint_index: usize, to_joint_index: usize) -> ([f64; 3], f64) {
	normalize_vector(subtract(read_joint_position(pose, to_joint_index), read_joint_position(pose, from_joint_index)))
}

//==============================================================================
/// 벡터 빼기.
//==============================================================================
fn subtract(left: [f64; 3], right: [f64; 3]) -> [f64; 3] {
	[left[0] - right[0], left[1] - right[1], left[2] - right[2]]
}

//==============================================================================
/// 내적.
//==============================================================================
fn dot(left: [f64; 3], right: [f64; 3]) -> f64 {
	left[0] * right[0] + left[1] * right[1] + left[2] * right[2]
}

//==============================================================================
/// 외적.
//==============================================================================
fn cross(left: [f64; 3], right: [f64; 3]) -> [f64; 3] {
	[left[1] * right[2] - left[2] * right[1], left[2] * right[0] - left[0] * right[2], left[0] * right[1] - left[1] * right[0]]
}

//==============================================================================
/// 축에 수직인 몫을 정규화한 것과 그 길이.
//==============================================================================
fn calculate_perpendicular_part(vector: [f64; 3], axis: [f64; 3]) -> ([f64; 3], f64) {
	let along = dot(vector, axis);
	normalize_vector([vector[0] - axis[0] * along, vector[1] - axis[1] * along, vector[2] - axis[2] * along])
}

//==============================================================================
/// 모델 공간 돌림을 관절의 지금 돌림에 덧걸기. (관절의 모델 공간 값은 맞다고 본다)
//==============================================================================
fn rotate_joint(pose: &mut Pose3D, joint_index: usize, rotation: [f64; 4]) {
	let joint_rotation = multiply_quaternion(rotation, read_joint_rotation(pose, joint_index));
	pose.write_model_rotation(joint_index, joint_rotation);
}

//==============================================================================
/// 두 뼈 IK. (어깨, 팔꿈치, 손이나 엉덩이, 무릎, 발)
/// - 안쪽 각을 코사인 법칙으로 맞추고, 첫 관절을 목표 쪽으로 돌린 뒤, 극 방향으로 비튼다. 뼈의 비틀림은 애니메이션 것을 지킨다.
/// - 닿지 않으면 곧게 뻗어 목표를 가리키고, 너무 가까우면 다 접는다.
/// - 끝 관절의 모델 공간 돌림은 그대로 두거나(발바닥이 눕지 않는다) 목표 돌림으로 맞춘다.
/// - 첫 관절과 가운데, 가운데와 끝 사이에 비틀림 뼈가 더 있어도 된다. (고치는 것은 셋뿐이다)
///
/// # 예제
/// 손을 목표에 두고 팔꿈치는 아래로
/// ```rust
/// use std::rc::Rc;
/// use vanilla::experimental::animation3d::{Pose3D, Skeleton3D, SkeletonJoint3D, TwoBoneIk3D};
/// use vanilla::{Quaternion, Vector3};
///
/// let create_joint = |name: &str, parent_index: Option<usize>, x: f64| SkeletonJoint3D { name: name.to_string(), parent_index, translation: Vector3::create(x, 0.0, 0.0), rotation: Quaternion::identity(), scale: Vector3::one() };
/// let skeleton = Rc::new(Skeleton3D::new(vec![create_joint("shoulder", None, 0.0), create_joint("elbow", Some(0), 0.3), create_joint("hand", Some(1), 0.25)], Vec::new()));
/// let mut arm_ik = TwoBoneIk3D::new(&skeleton, 0, 1, 2);
/// arm_ik.set_target_position(Vector3::create(0.3, 0.1, 0.2));
/// arm_ik.set_pole_direction(Some(Vector3::create(0.0, -1.0, 0.0)));
/// let mut pose = Pose3D::new(skeleton);
/// assert!(arm_ik.solve(&mut pose));
/// assert!((pose.get_model_position(2).z - 0.2).abs() < 1.0e-9);
/// assert!(pose.get_model_position(1).y < 0.0);
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct TwoBoneIk3D {
	root_joint_index: usize,
	middle_joint_index: usize,
	tip_joint_index: usize,
	/// 세 관절이 차례로 자손인지.
	is_valid: bool,
	weight: f64,
	target_position: [f64; 3],
	target_rotation: Option<[f64; 4]>,
	pole_direction: Option<[f64; 3]>,
}

impl TwoBoneIk3D {
	//==============================================================================
	/// 생성.
	///
	/// # 인자
	/// - `skeleton`: 뼈대.
	/// - `root_joint_index`: 첫 관절. (어깨, 엉덩이)
	/// - `middle_joint_index`: 가운데 관절. (팔꿈치, 무릎, 첫 관절의 자손)
	/// - `tip_joint_index`: 끝 관절. (손, 발, 가운데 관절의 자손. 자손이 아니면 solve 가 아무것도 하지 않는다)
	///
	/// # 돌려줌
	/// 무게 1 인 두 뼈 IK.
	//==============================================================================
	pub fn new(skeleton: &Skeleton3D, root_joint_index: usize, middle_joint_index: usize, tip_joint_index: usize) -> TwoBoneIk3D {
		let is_valid = root_joint_index != middle_joint_index && middle_joint_index != tip_joint_index && skeleton.is_ancestor(root_joint_index, middle_joint_index) && skeleton.is_ancestor(middle_joint_index, tip_joint_index);
		TwoBoneIk3D {
			root_joint_index,
			middle_joint_index,
			tip_joint_index,
			is_valid: is_valid && tip_joint_index < skeleton.get_joint_count(),
			weight: 1.0,
			target_position: [0.0; 3],
			target_rotation: None,
			pole_direction: None,
		}
	}

	//==============================================================================
	/// 무게 설정.
	///
	/// # 인자
	/// - `weight`: 무게. (0 이면 애니메이션 그대로, 1 이면 목표까지, 사이면 그만큼만 간다, 0 ~ 1 로 자른다, 기본 1)
	//==============================================================================
	pub fn set_weight(&mut self, weight: f64) {
		self.weight = js_min(js_max(weight, 0.0), 1.0);
	}

	//==============================================================================
	/// 무게 반환.
	///
	/// # 돌려줌
	/// 무게.
	//==============================================================================
	pub fn get_weight(&self) -> f64 {
		self.weight
	}

	//==============================================================================
	/// 목표 자리 설정.
	///
	/// # 인자
	/// - `position`: 끝 관절이 갈 자리. (모델 공간)
	//==============================================================================
	pub fn set_target_position(&mut self, position: Vector3) {
		self.target_position = [position.x, position.y, position.z];
	}

	//==============================================================================
	/// 목표 돌림 설정.
	///
	/// # 인자
	/// - `rotation`: 끝 관절의 모델 공간 돌림. (None 이면 애니메이션의 모델 공간 돌림을 지킨다, 기본 None)
	//==============================================================================
	pub fn set_target_rotation(&mut self, rotation: Option<Quaternion>) {
		self.target_rotation = rotation.map(|rotation| [rotation.x, rotation.y, rotation.z, rotation.w]);
	}

	//==============================================================================
	/// 극 방향 설정.
	///
	/// # 인자
	/// - `direction`: 가운데 관절이 튀어나갈 방향. (모델 공간, 무릎은 앞, 팔꿈치는 뒤나 아래. None 이면 애니메이션이 굽은 쪽을 지킨다, 기본 None)
	//==============================================================================
	pub fn set_pole_direction(&mut self, direction: Option<Vector3>) {
		self.pole_direction = direction.map(|direction| [direction.x, direction.y, direction.z]);
	}

	//==============================================================================
	/// 풀기.
	///
	/// # 인자
	/// - `pose`: 고칠 자세. (세 관절의 회전만 바뀐다)
	///
	/// # 돌려줌
	/// 목표가 닿는 거리 안이면 참. (무게가 0 이거나 관절이 맞지 않으면 거짓이고 자세는 그대로)
	//==============================================================================
	pub fn solve(&self, pose: &mut Pose3D) -> bool {
		let weight = self.weight;
		if !self.is_valid || !(weight > 0.0) {
			return false;
		}
		let (root_joint_index, middle_joint_index, tip_joint_index) = (self.root_joint_index, self.middle_joint_index, self.tip_joint_index);
		pose.update_model_transform_path(tip_joint_index);

		// 윗뼈와 아랫뼈의 방향과 길이.
		let (upper_direction, upper_length) = calculate_joint_direction(pose, root_joint_index, middle_joint_index);
		let (lower_direction, lower_length) = calculate_joint_direction(pose, middle_joint_index, tip_joint_index);
		if upper_length < POSE_MATH_EPSILON || lower_length < POSE_MATH_EPSILON {
			return false;
		}
		let mut tip_rotation = read_joint_rotation(pose, tip_joint_index);

		// 첫 관절에서 목표로 가는 방향과 거리.
		let root_position = read_joint_position(pose, root_joint_index);
		let tip_position = read_joint_position(pose, tip_joint_index);
		let mut target_offset = [0.0; 3];
		for component_index in 0..3 {
			target_offset[component_index] = tip_position[component_index] + (self.target_position[component_index] - tip_position[component_index]) * weight - root_position[component_index];
		}
		let (target_direction, target_distance) = normalize_vector(target_offset);
		let reach_distance = js_min(js_max(target_distance, (upper_length - lower_length).abs()), upper_length + lower_length);

		// 1. 안쪽 각. (굽은 평면에서 아랫뼈가 갈 방향을 코사인 법칙으로)
		let (mut bend_axis, axis_length) = normalize_vector(cross(upper_direction, lower_direction));
		let side_direction = if axis_length < PARALLEL_TOLERANCE {
			// 곧게 펴져 있으면 가운데가 극 방향으로 튀어나오게 아랫뼈를 반대쪽으로 접는다.
			let (mut side_direction, side_length) = match self.pole_direction {
				Some(pole_direction) => {
					calculate_perpendicular_part(pole_direction, upper_direction)
				}
				None => {
					([0.0; 3], 0.0)
				}
			};
			if side_length < POSE_MATH_EPSILON {
				side_direction = calculate_perpendicular_vector(upper_direction);
			}
			side_direction = [-side_direction[0], -side_direction[1], -side_direction[2]];
			bend_axis = cross(upper_direction, side_direction);
			side_direction
		}
		else {
			cross(bend_axis, upper_direction)
		};
		let bend_cosine = js_min(js_max((reach_distance * reach_distance - upper_length * upper_length - lower_length * lower_length) / (2.0 * upper_length * lower_length), -1.0), 1.0);
		let bend_sine = (1.0 - bend_cosine * bend_cosine).sqrt();
		let mut bent_direction = [0.0; 3];
		for component_index in 0..3 {
			bent_direction[component_index] = upper_direction[component_index] * bend_cosine + side_direction[component_index] * bend_sine;
		}
		rotate_joint(pose, middle_joint_index, calculate_rotation_between(lower_direction, bent_direction, Some(bend_axis)));
		pose.update_model_transform_path(tip_joint_index);

		// 2. 끝 관절이 목표 쪽을 보게 첫 관절을 돌린다.
		let (tip_direction, tip_distance) = calculate_joint_direction(pose, root_joint_index, tip_joint_index);
		if tip_distance >= POSE_MATH_EPSILON && target_distance >= POSE_MATH_EPSILON {
			rotate_joint(pose, root_joint_index, calculate_rotation_between(tip_direction, target_direction, Some(bend_axis)));
			pose.update_model_transform_path(tip_joint_index);

			// 3. 목표 축 둘레로 비틀어 가운데 관절을 극 방향으로.
			if let Some(pole_direction) = self.pole_direction {
				let (middle_direction, _middle_length) = calculate_joint_direction(pose, root_joint_index, middle_joint_index);
				let (bend_part, bend_length) = calculate_perpendicular_part(middle_direction, target_direction);
				let (pole_part, pole_length) = calculate_perpendicular_part(pole_direction, target_direction);
				if bend_length >= PARALLEL_TOLERANCE && pole_length >= POSE_MATH_EPSILON {
					let twist = calculate_rotation_between(bend_part, pole_part, Some(target_direction));
					rotate_joint(pose, root_joint_index, lerp_quaternion(IDENTITY_ROTATION, twist, weight));
					pose.update_model_transform_path(tip_joint_index);
				}
			}
		}

		// 4. 끝 관절의 돌림.
		if let Some(target_rotation) = self.target_rotation {
			tip_rotation = slerp_quaternion(tip_rotation, target_rotation, weight);
		}
		pose.write_model_rotation(tip_joint_index, tip_rotation);
		target_distance <= upper_length + lower_length && target_distance >= (upper_length - lower_length).abs()
	}
}

//==============================================================================
/// 보기 IK. (머리와 몸통 여러 관절에 나눠 앞 방향이 목표를 보게)
/// - 관절은 몸통 쪽에서 머리 쪽 차례로 주고, 마지막 관절의 앞 방향이 목표를 겨눈다. 앞의 관절은 몫만큼만 돌고 나머지는 뒤가 채운다.
/// - 좌우와 위아래로만 돌려 고개가 옆으로 기울지 않는다. (모델 공간의 y 가 위)
/// - 한도(set_maximum_angle)는 애니메이션의 앞 방향에서 벗어나는 각이다. 목표가 더 벗어나 있으면 한도까지만 간다.
///
/// # 예제
/// 척추와 목, 머리가 1 : 1 : 2 로 나눠 옆을 보기
/// ```rust
/// use std::rc::Rc;
/// use vanilla::experimental::animation3d::{LookAtIk3D, Pose3D, Skeleton3D, SkeletonJoint3D};
/// use vanilla::{Quaternion, Vector3};
///
/// let create_joint = |name: &str, parent_index: Option<usize>| SkeletonJoint3D { name: name.to_string(), parent_index, translation: Vector3::create(0.0, 0.3, 0.0), rotation: Quaternion::identity(), scale: Vector3::one() };
/// let skeleton = Rc::new(Skeleton3D::new(vec![create_joint("spine", None), create_joint("neck", Some(0)), create_joint("head", Some(1))], Vec::new()));
/// let mut look_at = LookAtIk3D::new(skeleton.clone(), &[0, 1, 2], Some(&[1.0, 1.0, 2.0]));
/// look_at.set_target_position(Vector3::create(5.0, 0.9, 5.0));
/// let mut pose = Pose3D::new(skeleton);
/// assert!(look_at.solve(&mut pose));
/// let quarter_turn = std::f64::consts::PI / 4.0;
/// assert!((pose.get_model_rotation(0).y - (quarter_turn * 0.25 * 0.5).sin()).abs() < 1.0e-9);
/// assert!((pose.get_model_rotation(2).y - (quarter_turn * 0.5).sin()).abs() < 1.0e-9);
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct LookAtIk3D {
	skeleton: Rc<Skeleton3D>,
	joint_index_list: Vec<usize>,
	joint_weight_list: Vec<f64>,
	/// 관절이 차례로 자손인지.
	is_valid: bool,
	weight: f64,
	maximum_angle: f64,
	target_position: [f64; 3],
	/// 마지막 관절 기준의 앞 방향.
	local_forward: [f64; 3],
}

impl LookAtIk3D {
	//==============================================================================
	/// 생성.
	///
	/// # 인자
	/// - `skeleton`: 뼈대.
	/// - `joint_index_list`: 돌릴 관절. (몸통 쪽에서 머리 쪽 차례, 뒤의 것이 앞의 것의 자손. 머리 하나만 주어도 된다)
	/// - `joint_weight_list`: 관절마다 나눌 몫. (합은 아무래도 좋다, None 이면 똑같이)
	///
	/// # 돌려줌
	/// 앞 방향이 +z 이고 한도가 없는 보기 IK.
	//==============================================================================
	pub fn new(skeleton: Rc<Skeleton3D>, joint_index_list: &[usize], joint_weight_list: Option<&[f64]>) -> LookAtIk3D {
		let joint_weight_list: Vec<f64> = (0..joint_index_list.len())
			.map(|position| {
				let joint_weight = match joint_weight_list {
					Some(joint_weight_list) => {
						joint_weight_list.get(position).copied().unwrap_or(0.0)
					}
					None => {
						1.0
					}
				};
				if joint_weight > 0.0 {
					joint_weight
				}
				else {
					0.0
				}
			})
			.collect();
		let mut is_valid = !joint_index_list.is_empty() && joint_weight_list.iter().any(|joint_weight| *joint_weight > 0.0);
		for (position, joint_index) in joint_index_list.iter().enumerate() {
			is_valid = is_valid && *joint_index < skeleton.get_joint_count() && (position == 0 || skeleton.is_ancestor(joint_index_list[position - 1], *joint_index));
		}
		let mut look_at = LookAtIk3D { skeleton, joint_index_list: joint_index_list.to_vec(), joint_weight_list, is_valid, weight: 1.0, maximum_angle: PI, target_position: [0.0; 3], local_forward: [0.0; 3] };
		look_at.set_forward_direction(Vector3::create(0.0, 0.0, 1.0));
		look_at
	}

	//==============================================================================
	/// 앞 방향 설정.
	///
	/// # 인자
	/// - `direction`: 뼈대의 처음 자세에서 마지막 관절이 보는 방향. (모델 공간, 기본 +z)
	//==============================================================================
	pub fn set_forward_direction(&mut self, direction: Vector3) {
		if !self.is_valid {
			return;
		}
		let mut bind_pose = Pose3D::new(self.skeleton.clone());
		let tip_joint_index = self.joint_index_list[self.joint_index_list.len() - 1];
		bind_pose.update_model_transform_path(tip_joint_index);
		self.local_forward = normalize_vector(rotate_vector_inverse(read_joint_rotation(&bind_pose, tip_joint_index), [direction.x, direction.y, direction.z])).0;
	}

	//==============================================================================
	/// 무게 설정.
	///
	/// # 인자
	/// - `weight`: 무게. (0 이면 애니메이션 그대로, 1 이면 목표를 본다, 0 ~ 1 로 자른다, 기본 1)
	//==============================================================================
	pub fn set_weight(&mut self, weight: f64) {
		self.weight = js_min(js_max(weight, 0.0), 1.0);
	}

	//==============================================================================
	/// 무게 반환.
	///
	/// # 돌려줌
	/// 무게.
	//==============================================================================
	pub fn get_weight(&self) -> f64 {
		self.weight
	}

	//==============================================================================
	/// 가장 큰 각 설정.
	///
	/// # 인자
	/// - `maximum_angle`: 애니메이션의 앞 방향에서 벗어날 수 있는 각. (라디안, 0 ~ π 로 자른다, 기본 π 로 한도 없음)
	//==============================================================================
	pub fn set_maximum_angle(&mut self, maximum_angle: f64) {
		self.maximum_angle = js_min(js_max(maximum_angle, 0.0), PI);
	}

	//==============================================================================
	/// 목표 자리 설정.
	///
	/// # 인자
	/// - `position`: 볼 자리. (모델 공간)
	//==============================================================================
	pub fn set_target_position(&mut self, position: Vector3) {
		self.target_position = [position.x, position.y, position.z];
	}

	//==============================================================================
	/// 풀기.
	///
	/// # 인자
	/// - `pose`: 고칠 자세. (준 관절의 회전만 바뀐다)
	///
	/// # 돌려줌
	/// 목표를 정확히 보면 참. (한도에 걸리거나 무게가 1 보다 작거나 풀 수 없으면 거짓)
	//==============================================================================
	pub fn solve(&self, pose: &mut Pose3D) -> bool {
		if !self.is_valid || !(self.weight > 0.0) {
			return false;
		}
		let tip_joint_index = self.joint_index_list[self.joint_index_list.len() - 1];
		pose.update_model_transform_path(tip_joint_index);

		// 애니메이션의 앞 방향.
		let original_forward = rotate_vector(read_joint_rotation(pose, tip_joint_index), self.local_forward);
		let mut remaining_weight = 0.0;
		for joint_weight in self.joint_weight_list.iter() {
			remaining_weight += *joint_weight;
		}
		let mut is_aimed = false;
		for (joint_index, joint_weight) in self.joint_index_list.iter().zip(self.joint_weight_list.iter()) {
			if !(*joint_weight > 0.0) {
				continue;
			}

			// 지금 앞 방향과 마지막 관절에서 목표로 가는 방향.
			let current_forward = rotate_vector(read_joint_rotation(pose, tip_joint_index), self.local_forward);
			let (mut target_direction, target_distance) = normalize_vector(subtract(self.target_position, read_joint_position(pose, tip_joint_index)));
			if target_distance < POSE_MATH_EPSILON {
				return false;
			}

			// 한도와 무게만큼만 간 방향.
			let angle = trigonometry::acos(js_min(js_max(dot(original_forward, target_direction), -1.0), 1.0));
			let angle_ratio = if angle > self.maximum_angle {
				self.maximum_angle / angle
			}
			else {
				1.0
			};
			let direction_ratio = self.weight * angle_ratio;
			is_aimed = direction_ratio >= 1.0;
			if !is_aimed {
				let turn = calculate_rotation_between(original_forward, target_direction, Some(UP_DIRECTION));
				target_direction = rotate_vector(slerp_quaternion(IDENTITY_ROTATION, turn, direction_ratio), original_forward);
			}

			// 남은 돌림에서 이 관절의 몫.
			let rotation = calculate_look_rotation(current_forward, target_direction, *joint_weight / remaining_weight);
			remaining_weight -= *joint_weight;
			rotate_joint(pose, *joint_index, rotation);
			pose.update_model_transform_path(tip_joint_index);
		}
		is_aimed
	}
}

//==============================================================================
/// 한 방향을 다른 방향 쪽으로 몫만큼 옮기는, 옆으로 기울지 않는 돌림. (좌우 각과 위아래 각을 따로 나눈다)
//==============================================================================
fn calculate_look_rotation(from: [f64; 3], to: [f64; 3], ratio: f64) -> [f64; 4] {
	let from_horizontal = (from[0] * from[0] + from[2] * from[2]).sqrt();
	let to_horizontal = (to[0] * to[0] + to[2] * to[2]).sqrt();
	let mut from_yaw = trigonometry::atan2(from[0], from[2]);
	let mut to_yaw = trigonometry::atan2(to[0], to[2]);

	// 똑바로 위나 아래를 보면 좌우가 없으니 다른 쪽의 것을 쓴다.
	if from_horizontal < PARALLEL_TOLERANCE {
		from_yaw = to_yaw;
	}
	if to_horizontal < PARALLEL_TOLERANCE {
		to_yaw = from_yaw;
	}
	let mut turn_yaw = to_yaw - from_yaw;
	if turn_yaw > PI {
		turn_yaw -= 2.0 * PI;
	}
	else if turn_yaw < -PI {
		turn_yaw += 2.0 * PI;
	}

	// 좌우를 되돌리고, 위아래로 돌리고, 새 좌우로 돌린다.
	let half_pitch = (trigonometry::atan2(from[1], from_horizontal) - trigonometry::atan2(to[1], to_horizontal)) * ratio * 0.5;
	let half_from_yaw = -from_yaw * 0.5;
	let half_to_yaw = (from_yaw + turn_yaw * ratio) * 0.5;
	let yaw_sine = trigonometry::sin(half_from_yaw);
	let yaw_cosine = trigonometry::cos(half_from_yaw);
	let pitch_sine = trigonometry::sin(half_pitch);
	let pitch_cosine = trigonometry::cos(half_pitch);
	let pitch_rotation = [pitch_sine * yaw_cosine, pitch_cosine * yaw_sine, pitch_sine * yaw_sine, pitch_cosine * yaw_cosine];
	multiply_quaternion([0.0, trigonometry::sin(half_to_yaw), 0.0, trigonometry::cos(half_to_yaw)], pitch_rotation)
}

//==============================================================================
/// 사슬을 푸는 동안의 점과 뼈. (다시 쓴다)
//==============================================================================
#[derive(Clone, Debug, Default)]
struct ChainScratch {
	/// 관절마다의 점.
	position_list: Vec<[f64; 3]>,
	/// 뼈마다 들어온 자세의 방향.
	original_direction_list: Vec<[f64; 3]>,
	/// 뼈마다의 길이.
	length_list: Vec<f64>,
}

//==============================================================================
/// 사슬 IK. (FABRIK, 관절이 여럿인 꼬리, 촉수, 척추)
/// - 끝에서 뿌리로, 뿌리에서 끝으로 점을 번갈아 당기며 뼈 길이를 지킨다. 목표가 닿지 않으면 곧게 펴 목표를 가리킨다.
/// - 관절 한도(set_joint_limit)는 들어온 자세에서 벗어나는 각의 원뿔이다. (부모가 돈 만큼은 빼고 센다) 한도가 있으면 다 닿지 못할 수 있다.
/// - 곧게 펴진 사슬이 제 줄 위의 가까운 목표를 받으면 굽을 쪽이 없으므로 한쪽으로 조금 굽혀 시작한다.
///
/// # 예제
/// 관절 넷의 사슬 끝을 목표에 두기
/// ```rust
/// use std::rc::Rc;
/// use vanilla::experimental::animation3d::{ChainIk3D, Pose3D, Skeleton3D, SkeletonJoint3D};
/// use vanilla::{Quaternion, Vector3};
///
/// let create_joint = |name: &str, parent_index: Option<usize>, z: f64| SkeletonJoint3D { name: name.to_string(), parent_index, translation: Vector3::create(0.0, 0.0, z), rotation: Quaternion::identity(), scale: Vector3::one() };
/// let skeleton = Rc::new(Skeleton3D::new(vec![create_joint("tail0", None, 0.0), create_joint("tail1", Some(0), 0.5), create_joint("tail2", Some(1), 0.5), create_joint("tail3", Some(2), 0.5)], Vec::new()));
/// let mut tail_ik = ChainIk3D::new(&skeleton, 0, 3);
/// tail_ik.set_target_position(Vector3::create(0.6, 0.6, 0.4));
/// let mut pose = Pose3D::new(skeleton);
/// assert!(tail_ik.solve(&mut pose));
/// assert!((pose.get_model_position(3).x - 0.6).abs() < 1.0e-3);
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct ChainIk3D {
	/// 뿌리에서 끝까지.
	joint_index_list: Vec<usize>,
	weight: f64,
	target_position: [f64; 3],
	target_rotation: Option<[f64; 4]>,
	iteration_count: usize,
	/// 사슬 길이에 대한 비율.
	tolerance: f64,
	/// 뼈마다의 한도. (라디안, π 면 없음)
	limit_list: Vec<f64>,
	has_limit: bool,
	/// 푸는 동안의 점과 뼈.
	scratch: ChainScratch,
}

impl ChainIk3D {
	//==============================================================================
	/// 생성.
	///
	/// # 인자
	/// - `skeleton`: 뼈대.
	/// - `root_joint_index`: 사슬의 첫 관절.
	/// - `tip_joint_index`: 사슬의 끝 관절. (첫 관절의 자손, 아니면 solve 가 아무것도 하지 않는다)
	///
	/// # 돌려줌
	/// 한도가 없는 사슬 IK.
	//==============================================================================
	pub fn new(skeleton: &Skeleton3D, root_joint_index: usize, tip_joint_index: usize) -> ChainIk3D {
		let joint_index_list = if tip_joint_index < skeleton.get_joint_count() {
			skeleton.get_joint_chain(root_joint_index, tip_joint_index)
		}
		else {
			Vec::new()
		};
		let joint_count = joint_index_list.len();
		ChainIk3D {
			joint_index_list,
			weight: 1.0,
			target_position: [0.0; 3],
			target_rotation: None,
			iteration_count: 32,
			tolerance: 1e-4,
			limit_list: vec![PI; joint_count],
			has_limit: false,
			scratch: ChainScratch { position_list: vec![[0.0; 3]; joint_count], original_direction_list: vec![[0.0; 3]; joint_count], length_list: vec![0.0; joint_count] },
		}
	}

	//==============================================================================
	/// 사슬의 관절 목록 반환.
	///
	/// # 돌려줌
	/// 첫 관절에서 끝 관절까지의 번호. (자손이 아니면 빈 목록)
	//==============================================================================
	pub fn get_joint_chain(&self) -> &[usize] {
		&self.joint_index_list
	}

	//==============================================================================
	/// 무게 설정.
	///
	/// # 인자
	/// - `weight`: 무게. (0 이면 애니메이션 그대로, 1 이면 목표까지, 0 ~ 1 로 자른다, 기본 1)
	//==============================================================================
	pub fn set_weight(&mut self, weight: f64) {
		self.weight = js_min(js_max(weight, 0.0), 1.0);
	}

	//==============================================================================
	/// 무게 반환.
	///
	/// # 돌려줌
	/// 무게.
	//==============================================================================
	pub fn get_weight(&self) -> f64 {
		self.weight
	}

	//==============================================================================
	/// 목표 자리 설정.
	///
	/// # 인자
	/// - `position`: 끝 관절이 갈 자리. (모델 공간)
	//==============================================================================
	pub fn set_target_position(&mut self, position: Vector3) {
		self.target_position = [position.x, position.y, position.z];
	}

	//==============================================================================
	/// 목표 돌림 설정.
	///
	/// # 인자
	/// - `rotation`: 끝 관절의 모델 공간 돌림. (None 이면 마지막 뼈를 따라간다, 기본 None)
	//==============================================================================
	pub fn set_target_rotation(&mut self, rotation: Option<Quaternion>) {
		self.target_rotation = rotation.map(|rotation| [rotation.x, rotation.y, rotation.z, rotation.w]);
	}

	//==============================================================================
	/// 되풀이 설정.
	///
	/// # 인자
	/// - `iteration_count`: 많아야 몇 번 당길지. (기본 32, 닿으면 먼저 멈춘다)
	/// - `tolerance`: 멈출 거리. (사슬 길이에 대한 비율, 기본 0.0001)
	//==============================================================================
	pub fn set_iteration(&mut self, iteration_count: usize, tolerance: f64) {
		self.iteration_count = iteration_count.max(1);
		self.tolerance = js_max(tolerance, 0.0);
	}

	//==============================================================================
	/// 관절 한도 설정.
	///
	/// # 인자
	/// - `joint_index`: 관절 번호. (사슬에 없거나 끝 관절이면 무시한다)
	/// - `maximum_angle`: 들어온 자세에서 벗어날 수 있는 각. (라디안, 0 ~ π 로 자른다, π 면 한도 없음, 기본 π)
	//==============================================================================
	pub fn set_joint_limit(&mut self, joint_index: usize, maximum_angle: f64) {
		if let Some(position) = self.joint_index_list.iter().position(|index| *index == joint_index) {
			self.limit_list[position] = js_min(js_max(maximum_angle, 0.0), PI);
			self.has_limit = self.limit_list.iter().any(|limit| *limit < PI);
		}
	}

	//==============================================================================
	/// 풀기.
	///
	/// # 인자
	/// - `pose`: 고칠 자세. (사슬 관절의 회전만 바뀐다)
	///
	/// # 돌려줌
	/// 끝 관절이 목표에 닿으면 참. (무게가 0 이거나 사슬이 아니면 거짓이고 자세는 그대로)
	//==============================================================================
	pub fn solve(&mut self, pose: &mut Pose3D) -> bool {
		if self.joint_index_list.len() < 2 || !(self.weight > 0.0) {
			return false;
		}
		let bone_count = self.joint_index_list.len() - 1;
		pose.update_model_transform_path(self.joint_index_list[bone_count]);
		let mut total_length = 0.0;
		for position in 0..=bone_count {
			self.scratch.position_list[position] = read_joint_position(pose, self.joint_index_list[position]);
			if position < bone_count {
				let (direction, length) = calculate_joint_direction(pose, self.joint_index_list[position], self.joint_index_list[position + 1]);
				self.scratch.original_direction_list[position] = direction;
				self.scratch.length_list[position] = length;
				total_length += length;
			}
		}
		if total_length < POSE_MATH_EPSILON {
			return false;
		}

		// 뿌리에서 목표로 가는 방향과 거리.
		let tip_position = self.scratch.position_list[bone_count];
		let mut target = [0.0; 3];
		for component_index in 0..3 {
			target[component_index] = tip_position[component_index] + (self.target_position[component_index] - tip_position[component_index]) * self.weight;
		}
		let (target_direction, target_distance) = normalize_vector(subtract(target, self.scratch.position_list[0]));
		if !self.has_limit && target_distance >= total_length {
			// 닿지 않으면 곧게.
			for position in 0..bone_count {
				for component_index in 0..3 {
					self.scratch.position_list[position + 1][component_index] = self.scratch.position_list[position][component_index] + target_direction[component_index] * self.scratch.length_list[position];
				}
			}
		}
		else {
			self.bend_straight_chain(total_length, target_direction, target_distance);
			let stop_distance = self.tolerance * total_length;
			for _iteration_index in 0..self.iteration_count {
				if self.measure_tip_error(target) <= stop_distance {
					break;
				}
				self.pull_backward(target);
				self.pull_forward();
			}
		}

		// 뼈마다 새 방향으로 돌린다.
		for position in 0..bone_count {
			let joint_index = self.joint_index_list[position];
			let next_joint_index = self.joint_index_list[position + 1];
			pose.update_model_transform(joint_index);
			pose.update_model_transform(next_joint_index);
			if self.scratch.length_list[position] < POSE_MATH_EPSILON {
				continue;
			}
			let (current_direction, _current_length) = calculate_joint_direction(pose, joint_index, next_joint_index);
			let (new_direction, _new_length) = normalize_vector(subtract(self.scratch.position_list[position + 1], self.scratch.position_list[position]));
			rotate_joint(pose, joint_index, calculate_rotation_between(current_direction, new_direction, None));
		}
		let tip_joint_index = self.joint_index_list[bone_count];
		pose.update_model_transform(tip_joint_index);
		if let Some(target_rotation) = self.target_rotation {
			let tip_rotation = slerp_quaternion(read_joint_rotation(pose, tip_joint_index), target_rotation, self.weight);
			pose.write_model_rotation(tip_joint_index, tip_rotation);
		}
		self.measure_tip_error(target) <= js_max(self.tolerance, POSE_MATH_EPSILON) * total_length
	}

	//==============================================================================
	/// 끝 점과 목표의 거리.
	//==============================================================================
	fn measure_tip_error(&self, target: [f64; 3]) -> f64 {
		normalize_vector(subtract(self.scratch.position_list[self.scratch.position_list.len() - 1], target)).1
	}

	//==============================================================================
	/// 목표와 한 줄로 곧은 사슬을 조금 굽히기. (굽을 쪽이 없으면 당겨도 줄 위에만 머문다)
	//==============================================================================
	fn bend_straight_chain(&mut self, total_length: f64, target_direction: [f64; 3], target_distance: f64) {
		let bone_count = self.joint_index_list.len() - 1;
		if target_distance >= total_length {
			return;
		}
		let axis = if target_distance >= POSE_MATH_EPSILON {
			target_direction
		}
		else {
			self.scratch.original_direction_list[0]
		};
		if self.scratch.original_direction_list[..bone_count].iter().any(|direction| normalize_vector(cross(*direction, axis)).1 >= PARALLEL_TOLERANCE) {
			return;
		}
		let side_direction = calculate_perpendicular_vector(axis);
		for position in 1..bone_count {
			for component_index in 0..3 {
				self.scratch.position_list[position][component_index] += side_direction[component_index] * total_length * 0.05;
			}
		}
	}

	//==============================================================================
	/// 끝을 목표에 두고 뿌리 쪽으로 당기기.
	//==============================================================================
	fn pull_backward(&mut self, target: [f64; 3]) {
		let bone_count = self.joint_index_list.len() - 1;
		let ChainScratch { position_list, original_direction_list, length_list } = &mut self.scratch;
		position_list[bone_count] = target;

		// 뿌리 점은 앞으로 당길 때 제자리로 돌아오므로 움직이지 않는다.
		for position in (1..bone_count).rev() {
			let (mut direction, distance) = normalize_vector(subtract(position_list[position], position_list[position + 1]));
			if distance < POSE_MATH_EPSILON {
				let original_direction = original_direction_list[position];
				direction = [-original_direction[0], -original_direction[1], -original_direction[2]];
			}
			for component_index in 0..3 {
				position_list[position][component_index] = position_list[position + 1][component_index] + direction[component_index] * length_list[position];
			}
		}
	}

	//==============================================================================
	/// 뿌리에서 끝 쪽으로 당기기. (관절 한도를 여기서 지킨다)
	//==============================================================================
	fn pull_forward(&mut self) {
		let bone_count = self.joint_index_list.len() - 1;
		let ChainScratch { position_list, original_direction_list, length_list } = &mut self.scratch;
		let mut parent_turn = IDENTITY_ROTATION;
		for position in 0..bone_count {
			let (mut direction, distance) = normalize_vector(subtract(position_list[position + 1], position_list[position]));
			if distance < POSE_MATH_EPSILON {
				direction = original_direction_list[position];
			}
			if self.has_limit && length_list[position] >= POSE_MATH_EPSILON {
				// 부모가 돈 만큼 돌린 들어온 방향이 원뿔의 축이다.
				let cone_axis = rotate_vector(parent_turn, original_direction_list[position]);
				let limit = self.limit_list[position];
				let limit_cosine = trigonometry::cos(limit);
				if limit < PI && dot(direction, cone_axis) < limit_cosine {
					let (mut side_direction, side_length) = calculate_perpendicular_part(direction, cone_axis);
					if side_length < POSE_MATH_EPSILON {
						side_direction = calculate_perpendicular_vector(cone_axis);
					}
					let limit_sine = trigonometry::sin(limit);
					for component_index in 0..3 {
						direction[component_index] = cone_axis[component_index] * limit_cosine + side_direction[component_index] * limit_sine;
					}
				}
				parent_turn = multiply_quaternion(calculate_rotation_between(cone_axis, direction, None), parent_turn);
			}
			for component_index in 0..3 {
				position_list[position + 1][component_index] = position_list[position][component_index] + direction[component_index] * length_list[position];
			}
		}
	}
}
