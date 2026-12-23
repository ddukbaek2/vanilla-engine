//==============================================================================
//! 3D 스프링 본. (머리카락, 치마, 꼬리가 몸을 뒤따라 흔들리게 하는 가벼운 물리, 원본 src/experimental/animation3d/springbone3d.js)
//! - 초안: 0.4.0 뒤 기능, API 가 바뀔 수 있다.
//! - 값의 뜻은 VRM 1.0 의 VRMC_springBone 명세(vrm-c/vrm-specification)와 같다. 한 걸음은 관성, 뻣뻣함, 중력을 더하고, 뼈 길이를 지키고, 충돌체 밖으로 민다.
//! - 명세의 걸음은 프레임마다 한 번이라 프레임 간격에 따라 달라진다. 여기서는 1/60 초 고정 걸음으로 돌리고, 남은 시간은 다음 걸음 쪽으로 그만큼만 간 자리를 보여 준다.
//! - 충돌은 뼈 길이를 지킨 채 충돌체에 딱 닿는 각까지 돌린다. (밀고 길이를 다시 맞추면 조금 파고드는 것을 없앤다)
//! - 원본과 다른 점: 사슬은 모음이 갖고 get_chains, get_chain_mut 로 빌린다.
//==============================================================================
use super::pose3d::Pose3D;
use super::posemath3d::{calculate_perpendicular_vector, calculate_rotation_between, multiply_quaternion, normalize_vector, read_quaternion, read_vector, rotate_vector, rotate_vector_inverse, POSE_MATH_EPSILON};
use super::skeleton3d::{Skeleton3D, POSE3D_JOINT_VALUE_COUNT};
use crate::base::quaternion::Quaternion;
use crate::base::vector3::Vector3;
use crate::experimental::jsmath::{js_max, js_min};
use serde_json::Value;

// 고정 걸음. (초, 명세의 값은 초당 60 프레임에서 맞춘 것으로 본다)
const STEP_TIME: f64 = 1.0 / 60.0;

// 한 갱신에 많아야 이만큼 걷는다. (넘는 시간은 버린다)
const MAXIMUM_STEP_COUNT: f64 = 8.0;

// 걸음 수를 셀 때의 여유. (1/60 을 더해 쌓은 시간이 끝자리 때문에 한 걸음 모자라지 않게)
const STEP_COUNT_TOLERANCE: f64 = 1e-9;

// 충돌체들을 되풀이해 보는 횟수와, 캡슐 하나에서 가장 가까운 점을 다시 찾는 횟수.
const COLLISION_PASS_COUNT: usize = 3;
const CAPSULE_ITERATION_COUNT: usize = 4;

//==============================================================================
/// 스프링 본 관절의 값. (VRMC_springBone 의 joints 원소와 같은 뜻)
///
/// # 예제
/// 축 늘어진 긴 머리카락
/// ```rust
/// use vanilla::experimental::animation3d::SpringBoneSettings3D;
///
/// let settings = SpringBoneSettings3D { stiffness: 0.4, gravity_power: 0.3, drag_force: 0.3, hit_radius: 0.02, ..SpringBoneSettings3D::default() };
/// assert_eq!(settings.gravity_direction.y, -1.0);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpringBoneSettings3D {
	/// 뻣뻣함. (원래 방향으로 돌아가려는 힘, 0 이상, 초당 미터, 기본 1)
	pub stiffness: f64,
	/// 중력의 세기. (초당 미터, 기본 0)
	pub gravity_power: f64,
	/// 중력의 방향. (월드 공간, 기본 아래)
	pub gravity_direction: Vector3,
	/// 감쇠. (0 이면 관성이 그대로, 1 이면 관성 없음, 기본 0.5)
	pub drag_force: f64,
	/// 충돌 반지름. (관절 끝에 놓인 공, 모델 공간의 길이, 기본 0)
	pub hit_radius: f64,
}

impl Default for SpringBoneSettings3D {
	//==============================================================================
	/// 명세의 기본값.
	//==============================================================================
	fn default() -> SpringBoneSettings3D {
		SpringBoneSettings3D { stiffness: 1.0, gravity_power: 0.0, gravity_direction: Vector3::create(0.0, -1.0, 0.0), drag_force: 0.5, hit_radius: 0.0 }
	}
}

//==============================================================================
/// 스프링 본 충돌체. (관절에 붙은 공이나 캡슐)
///
/// # 예제
/// 머리의 공과 팔의 캡슐
/// ```rust
/// use vanilla::experimental::animation3d::SpringBoneCollider3D;
/// use vanilla::Vector3;
///
/// let head_collider = SpringBoneCollider3D::create_sphere(3, Vector3::create(0.0, 0.1, 0.0), 0.12);
/// let arm_collider = SpringBoneCollider3D::create_capsule(5, Vector3::zero(), Vector3::create(0.25, 0.0, 0.0), 0.05);
/// assert!(!head_collider.is_capsule() && arm_collider.is_capsule());
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpringBoneCollider3D {
	joint_index: usize,
	offset: Vector3,
	tail: Option<Vector3>,
	radius: f64,
}

impl SpringBoneCollider3D {
	//==============================================================================
	/// 공 짓기.
	///
	/// # 인자
	/// - `joint_index`: 붙을 관절 번호.
	/// - `offset`: 가운데. (관절 기준)
	/// - `radius`: 반지름. (관절 기준, 관절의 크기를 곱한다)
	///
	/// # 돌려줌
	/// 새 충돌체.
	//==============================================================================
	pub fn create_sphere(joint_index: usize, offset: Vector3, radius: f64) -> SpringBoneCollider3D {
		SpringBoneCollider3D { joint_index, offset, tail: None, radius }
	}

	//==============================================================================
	/// 캡슐 짓기.
	///
	/// # 인자
	/// - `joint_index`: 붙을 관절 번호.
	/// - `offset`: 첫 점. (관절 기준)
	/// - `tail`: 끝 점. (관절 기준)
	/// - `radius`: 반지름. (관절 기준, 관절의 크기를 곱한다)
	///
	/// # 돌려줌
	/// 새 충돌체.
	//==============================================================================
	pub fn create_capsule(joint_index: usize, offset: Vector3, tail: Vector3, radius: f64) -> SpringBoneCollider3D {
		SpringBoneCollider3D { joint_index, offset, tail: Some(tail), radius }
	}

	//==============================================================================
	/// 관절 번호 반환.
	///
	/// # 돌려줌
	/// 붙은 관절 번호.
	//==============================================================================
	pub fn get_joint_index(&self) -> usize {
		self.joint_index
	}

	//==============================================================================
	/// 첫 점 반환.
	///
	/// # 돌려줌
	/// 공의 가운데나 캡슐의 첫 점. (관절 기준)
	//==============================================================================
	pub fn get_offset(&self) -> Vector3 {
		self.offset
	}

	//==============================================================================
	/// 끝 점 반환.
	///
	/// # 돌려줌
	/// 캡슐의 끝 점. (관절 기준, 공이면 None)
	//==============================================================================
	pub fn get_tail(&self) -> Option<Vector3> {
		self.tail
	}

	//==============================================================================
	/// 반지름 반환.
	///
	/// # 돌려줌
	/// 반지름.
	//==============================================================================
	pub fn get_radius(&self) -> f64 {
		self.radius
	}

	//==============================================================================
	/// 캡슐인지 반환.
	///
	/// # 돌려줌
	/// 캡슐이면 참.
	//==============================================================================
	pub fn is_capsule(&self) -> bool {
		self.tail.is_some()
	}
}

//==============================================================================
/// 모델 공간의 충돌체. (안쪽용)
//==============================================================================
#[derive(Clone, Copy, Debug)]
struct PlacedCollider {
	/// 첫 점.
	start: [f64; 3],
	/// 끝 점. (공이면 첫 점과 같다)
	end: [f64; 3],
	/// 반지름. (없는 관절의 것이면 음의 무한대)
	radius: f64,
}

//==============================================================================
/// 물체의 월드 자리. (안쪽용)
//==============================================================================
#[derive(Clone, Copy, Debug)]
struct ModelTransform {
	/// 자리.
	position: [f64; 3],
	/// 돌림.
	rotation: [f64; 4],
	/// 크기.
	scale: f64,
}

//==============================================================================
/// 한 갱신에 사슬들이 나눠 쓰는 값. (안쪽용)
//==============================================================================
#[derive(Clone, Debug)]
struct SpringBoneFrame3D {
	/// 걸을 걸음 수.
	step_count: usize,
	/// 남은 시간을 한 걸음으로 나눈 것.
	remain_ratio: f64,
	/// 모델 공간의 충돌체.
	collider_list: Vec<PlacedCollider>,
	/// 앞 갱신의 물체 자리.
	previous_transform: ModelTransform,
	/// 지금 물체 자리.
	current_transform: ModelTransform,
}

//==============================================================================
/// 사슬 관절 하나의 상태. (안쪽용)
//==============================================================================
#[derive(Clone, Copy, Debug)]
struct SpringBoneJointState {
	/// 앞 걸음의 끝자리. (모델 공간)
	previous_tail: [f64; 3],
	/// 지금 걸음의 끝자리. (모델 공간)
	current_tail: [f64; 3],
	/// 받은 자세의 끝 방향. (모델 공간)
	rest_direction: [f64; 3],
	/// 받은 자세의 모델 공간 돌림.
	rest_rotation: [f64; 4],
	/// 끝까지의 길이.
	length: f64,
	/// 한 걸음의 중력 옮김. (모델 공간)
	gravity: [f64; 3],
	/// 받은 자세에서 돈 돌림. (모델 공간)
	turn_rotation: [f64; 4],
}

//==============================================================================
/// 스프링 본 사슬. (뿌리에서 끝으로 이어진 관절들)
/// - 마지막 관절은 앞 관절의 끝자리로만 쓰고 돌지 않는다. (명세와 같다) 끝 뼈가 따로 없는 뼈대는 set_end_length 로 마지막 관절도 흔든다.
/// - 쉬는 방향은 이번에 받은 자세다. 클립이 꼬리를 움직이면 그 움직임을 중심으로 흔들리고, 클립에 없으면 처음 자세(명세의 initialLocalRotation)다.
/// - 가운데 관절(set_center_joint)을 두면 그 관절의 움직임은 관성에 넣지 않는다. (걷거나 달릴 때 너무 흔들리는 것을 막는다, 명세의 center)
///
/// # 예제
/// 꼬리 관절 셋을 흔들기
/// ```rust
/// use std::rc::Rc;
/// use vanilla::experimental::animation3d::{Pose3D, Skeleton3D, SkeletonJoint3D, SpringBoneChain3D, SpringBoneSettings3D, SpringBoneSystem3D};
/// use vanilla::{Quaternion, Vector3};
///
/// let create_joint = |name: &str, parent_index: Option<usize>| SkeletonJoint3D { name: name.to_string(), parent_index, translation: Vector3::create(0.0, 0.0, -0.2), rotation: Quaternion::identity(), scale: Vector3::one() };
/// let skeleton = Rc::new(Skeleton3D::new(vec![create_joint("tail0", None), create_joint("tail1", Some(0)), create_joint("tail2", Some(1))], Vec::new()));
/// let mut tail_chain = SpringBoneChain3D::new(&skeleton, &skeleton.get_joint_chain(0, 2));
/// tail_chain.set_settings(SpringBoneSettings3D { stiffness: 0.2, gravity_power: 1.0, ..SpringBoneSettings3D::default() });
/// let mut spring_bone_system = SpringBoneSystem3D::new(&skeleton);
/// spring_bone_system.add_chain(tail_chain);
/// let mut pose = Pose3D::new(skeleton);
/// for _frame_index in 0..120 {
/// 	pose.set_to_bind();
/// 	spring_bone_system.update(&mut pose, 1.0 / 60.0);
/// }
/// assert!(pose.get_model_position(2).y < -0.3);
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct SpringBoneChain3D {
	joint_index_list: Vec<usize>,
	/// 관절이 차례로 자손인지.
	is_valid: bool,
	/// 첫 관절에서 마지막 관절까지. (사이 관절 포함, 사슬 관절이면 사슬에서의 자리)
	path_joint_list: Vec<(usize, Option<usize>)>,
	/// 첫 관절의 깊이.
	root_depth: usize,
	/// 첫 관절의 부모.
	root_parent_index: Option<usize>,
	settings_list: Vec<SpringBoneSettings3D>,
	/// 부딪힐 충돌체. (None 이면 모두)
	collider_index_list: Option<Vec<usize>>,
	center_joint_index: Option<usize>,
	end_length: f64,
	/// 끝자리를 잡았는지.
	is_started: bool,
	/// 관절마다의 상태.
	state_list: Vec<SpringBoneJointState>,
	/// 앞 갱신의 가운데 관절 자리와 돌림.
	center_position: [f64; 3],
	center_rotation: [f64; 4],
}

impl SpringBoneChain3D {
	//==============================================================================
	/// 생성.
	///
	/// # 인자
	/// - `skeleton`: 뼈대.
	/// - `joint_index_list`: 뿌리 쪽에서 끝 쪽 차례의 관절 번호. (뒤의 것이 앞의 것의 자손, 사이를 건너뛰어도 된다. Skeleton3D::get_joint_chain 으로 얻는다)
	///
	/// # 돌려줌
	/// 명세의 기본값을 가진 사슬.
	//==============================================================================
	pub fn new(skeleton: &Skeleton3D, joint_index_list: &[usize]) -> SpringBoneChain3D {
		let joint_count = joint_index_list.len();
		let mut is_valid = joint_count > 0;
		for (position, joint_index) in joint_index_list.iter().enumerate() {
			is_valid = is_valid && *joint_index < skeleton.get_joint_count() && (position == 0 || (joint_index_list[position - 1] != *joint_index && skeleton.is_ancestor(joint_index_list[position - 1], *joint_index)));
		}
		let path_joint_list = if is_valid {
			skeleton.get_joint_chain(joint_index_list[0], joint_index_list[joint_count - 1]).into_iter().map(|joint_index| (joint_index, joint_index_list.iter().position(|index| *index == joint_index))).collect()
		}
		else {
			Vec::new()
		};
		let root_parent_index = if is_valid {
			skeleton.get_parent_index(joint_index_list[0])
		}
		else {
			None
		};
		let mut root_depth = 0;
		let mut ancestor_index = root_parent_index;
		while let Some(index) = ancestor_index {
			root_depth += 1;
			ancestor_index = skeleton.get_parent_index(index);
		}
		let state = SpringBoneJointState { previous_tail: [0.0; 3], current_tail: [0.0; 3], rest_direction: [0.0; 3], rest_rotation: [0.0, 0.0, 0.0, 1.0], length: 0.0, gravity: [0.0; 3], turn_rotation: [0.0, 0.0, 0.0, 1.0] };
		SpringBoneChain3D {
			joint_index_list: joint_index_list.to_vec(),
			is_valid,
			path_joint_list,
			root_depth,
			root_parent_index,
			settings_list: vec![SpringBoneSettings3D::default(); joint_count],
			collider_index_list: None,
			center_joint_index: None,
			end_length: 0.0,
			is_started: false,
			state_list: vec![state; joint_count],
			center_position: [0.0; 3],
			center_rotation: [0.0, 0.0, 0.0, 1.0],
		}
	}

	//==============================================================================
	/// 관절 목록 반환.
	///
	/// # 돌려줌
	/// 뿌리 쪽에서 끝 쪽 차례의 관절 번호.
	//==============================================================================
	pub fn get_joint_indices(&self) -> &[usize] {
		&self.joint_index_list
	}

	//==============================================================================
	/// 모든 관절의 값 설정.
	///
	/// # 인자
	/// - `settings`: 값.
	//==============================================================================
	pub fn set_settings(&mut self, settings: SpringBoneSettings3D) {
		self.settings_list.fill(settings);
	}

	//==============================================================================
	/// 관절 하나의 값 설정.
	///
	/// # 인자
	/// - `position`: 사슬에서의 자리. (0 부터, 없는 자리면 무시한다)
	/// - `settings`: 값.
	//==============================================================================
	pub fn set_joint_settings(&mut self, position: usize, settings: SpringBoneSettings3D) {
		if let Some(joint_settings) = self.settings_list.get_mut(position) {
			*joint_settings = settings;
		}
	}

	//==============================================================================
	/// 관절 하나의 값 반환.
	///
	/// # 인자
	/// - `position`: 사슬에서의 자리.
	///
	/// # 돌려줌
	/// 값. (없는 자리면 None)
	//==============================================================================
	pub fn get_joint_settings(&self, position: usize) -> Option<&SpringBoneSettings3D> {
		self.settings_list.get(position)
	}

	//==============================================================================
	/// 부딪힐 충돌체 설정.
	///
	/// # 인자
	/// - `collider_index_list`: 충돌체 번호 목록. (SpringBoneSystem3D::add_collider 가 돌려준 것, 빈 목록이면 부딪히지 않는다, None 이면 모두, 기본 None)
	//==============================================================================
	pub fn set_collider_indices(&mut self, collider_index_list: Option<Vec<usize>>) {
		self.collider_index_list = collider_index_list;
	}

	//==============================================================================
	/// 가운데 관절 설정.
	///
	/// # 인자
	/// - `joint_index`: 가운데 관절 번호. (사슬의 첫 관절이나 그 조상. None 이면 월드 공간에서 센다, 기본 None)
	//==============================================================================
	pub fn set_center_joint(&mut self, joint_index: Option<usize>) {
		self.center_joint_index = joint_index;
		self.is_started = false;
	}

	//==============================================================================
	/// 마지막 관절의 끝 길이 설정.
	///
	/// # 인자
	/// - `end_length`: 마지막 관절 뒤로 둘 길이. (모델 공간, 앞 뼈의 방향으로 잇는다, 0 이면 마지막 관절은 돌지 않는다, 기본 0)
	//==============================================================================
	pub fn set_end_length(&mut self, end_length: f64) {
		self.end_length = js_max(end_length, 0.0);
		self.is_started = false;
	}

	//==============================================================================
	/// 멈춘 자리에서 다시 시작. (다음 갱신이 받은 자세에서 시작한다)
	//==============================================================================
	pub fn reset(&mut self) {
		self.is_started = false;
	}

	//==============================================================================
	/// 갱신. (안쪽용, SpringBoneSystem3D::update 가 부른다)
	//==============================================================================
	fn update(&mut self, pose: &mut Pose3D, frame: &SpringBoneFrame3D) {
		let joint_count = self.joint_index_list.len();
		let simulated_count = if self.end_length > 0.0 {
			joint_count
		}
		else {
			joint_count.saturating_sub(1)
		};
		if !self.is_valid || simulated_count < 1 {
			return;
		}
		self.read_rest(pose, frame, simulated_count);
		let root_position = read_vector(pose.get_model_values(), self.joint_index_list[0] * POSE3D_JOINT_VALUE_COUNT);
		if !self.is_started {
			// 받은 자세에서 멈춘 채로 시작한다.
			let mut head = root_position;
			for state in self.state_list[..simulated_count].iter_mut() {
				for component_index in 0..3 {
					head[component_index] += state.rest_direction[component_index] * state.length;
				}
				state.current_tail = head;
				state.previous_tail = head;
			}
			self.is_started = true;
		}
		else {
			self.carry_tails(pose, frame, simulated_count);
		}
		if let Some(center_joint_index) = self.center_joint_index {
			pose.update_model_transform_path(center_joint_index);
			self.center_position = read_vector(pose.get_model_values(), center_joint_index * POSE3D_JOINT_VALUE_COUNT);
			self.center_rotation = read_quaternion(pose.get_model_values(), center_joint_index * POSE3D_JOINT_VALUE_COUNT + 3);
		}
		for _step_index in 0..frame.step_count {
			self.step(root_position, frame, simulated_count, 1.0, true);
		}
		self.step(root_position, frame, simulated_count, frame.remain_ratio, false);

		// 돈 만큼 관절 회전을 적는다. (사이 관절의 모델 공간 값도 맞춰 간다)
		for (joint_index, position) in self.path_joint_list.iter() {
			pose.update_model_transform(*joint_index);
			if let Some(position) = position.filter(|position| *position < simulated_count) {
				let state = &self.state_list[position];
				pose.write_model_rotation(*joint_index, multiply_quaternion(state.turn_rotation, state.rest_rotation));
			}
		}
	}

	//==============================================================================
	/// 받은 자세의 방향, 길이, 돌림과 중력 읽기.
	//==============================================================================
	fn read_rest(&mut self, pose: &mut Pose3D, frame: &SpringBoneFrame3D, simulated_count: usize) {
		if let Some(root_parent_index) = self.root_parent_index {
			pose.update_model_transform_path(root_parent_index);
		}
		for (joint_index, _position) in self.path_joint_list.iter() {
			pose.update_model_transform(*joint_index);
		}
		let model_values = pose.get_model_values();
		let current_transform = &frame.current_transform;
		for position in 0..simulated_count {
			let joint_offset = self.joint_index_list[position] * POSE3D_JOINT_VALUE_COUNT;
			let joint_position = read_vector(model_values, joint_offset);
			let (rest_direction, length) = match self.joint_index_list.get(position + 1) {
				Some(next_joint_index) => {
					let next_position = read_vector(model_values, *next_joint_index * POSE3D_JOINT_VALUE_COUNT);
					normalize_vector([next_position[0] - joint_position[0], next_position[1] - joint_position[1], next_position[2] - joint_position[2]])
				}
				None => {
					// 마지막 관절의 끝은 앞 뼈의 방향으로 잇는다. (관절이 하나면 부모에서 오는 방향)
					let end_direction = if position > 0 {
						self.state_list[position - 1].rest_direction
					}
					else {
						let parent_position = match self.root_parent_index {
							Some(root_parent_index) => {
								read_vector(model_values, root_parent_index * POSE3D_JOINT_VALUE_COUNT)
							}
							None => {
								[0.0; 3]
							}
						};
						[joint_position[0] - parent_position[0], joint_position[1] - parent_position[1], joint_position[2] - parent_position[2]]
					};
					let (rest_direction, direction_length) = normalize_vector(end_direction);
					(
						rest_direction,
						if direction_length > 0.0 {
							self.end_length
						}
						else {
							0.0
						},
					)
				}
			};

			// 중력은 월드 방향이라 물체의 돌림을 되돌린다. (세기는 월드 길이라 크기로 나눈다)
			let settings = &self.settings_list[position];
			let gravity_scale = STEP_TIME * settings.gravity_power / current_transform.scale;
			let gravity = rotate_vector_inverse(current_transform.rotation, [settings.gravity_direction.x * gravity_scale, settings.gravity_direction.y * gravity_scale, settings.gravity_direction.z * gravity_scale]);
			let state = &mut self.state_list[position];
			state.rest_rotation = read_quaternion(model_values, joint_offset + 3);
			state.rest_direction = rest_direction;
			state.length = length;
			state.gravity = gravity;
		}
	}

	//==============================================================================
	/// 끝자리를 이번 갱신의 모델 공간으로 옮기기. (가운데 관절이 있으면 그것을 따라, 없으면 월드에서 제자리)
	//==============================================================================
	fn carry_tails(&mut self, pose: &mut Pose3D, frame: &SpringBoneFrame3D, simulated_count: usize) {
		if let Some(center_joint_index) = self.center_joint_index {
			pose.update_model_transform_path(center_joint_index);
			let center_offset = center_joint_index * POSE3D_JOINT_VALUE_COUNT;
			let new_position = read_vector(pose.get_model_values(), center_offset);
			let new_rotation = read_quaternion(pose.get_model_values(), center_offset + 3);
			let (old_position, old_rotation) = (self.center_position, self.center_rotation);
			let carry = |tail: [f64; 3]| {
				let local = rotate_vector_inverse(old_rotation, [tail[0] - old_position[0], tail[1] - old_position[1], tail[2] - old_position[2]]);
				let rotated = rotate_vector(new_rotation, local);
				[new_position[0] + rotated[0], new_position[1] + rotated[1], new_position[2] + rotated[2]]
			};
			for state in self.state_list[..simulated_count].iter_mut() {
				state.previous_tail = carry(state.previous_tail);
				state.current_tail = carry(state.current_tail);
			}
			return;
		}
		let previous = &frame.previous_transform;
		let current = &frame.current_transform;
		let carry = |tail: [f64; 3]| {
			let rotated = rotate_vector(previous.rotation, [tail[0] * previous.scale, tail[1] * previous.scale, tail[2] * previous.scale]);
			let local = rotate_vector_inverse(current.rotation, [previous.position[0] + rotated[0] - current.position[0], previous.position[1] + rotated[1] - current.position[1], previous.position[2] + rotated[2] - current.position[2]]);
			[local[0] / current.scale, local[1] / current.scale, local[2] / current.scale]
		};
		for state in self.state_list[..simulated_count].iter_mut() {
			state.previous_tail = carry(state.previous_tail);
			state.current_tail = carry(state.current_tail);
		}
	}

	//==============================================================================
	/// 한 걸음. (뿌리에서 끝으로, 다음 끝자리 쪽으로 ratio 만큼 간다. 적어 두는 걸음이면 끝자리를 바꾼다)
	//==============================================================================
	fn step(&mut self, root_position: [f64; 3], frame: &SpringBoneFrame3D, simulated_count: usize, ratio: f64, is_stored: bool) {
		// 첫 관절의 자리는 받은 자세에서, 다음부터는 앞 관절의 끝이다.
		let mut head = root_position;
		let mut turn_rotation = [0.0, 0.0, 0.0, 1.0];
		for position in 0..simulated_count {
			let settings = self.settings_list[position];
			let state = &mut self.state_list[position];
			let mut tail = head;
			if state.length >= POSE_MATH_EPSILON {
				// 앞 관절이 돈 만큼 돌린 쉬는 방향.
				let rest_direction = rotate_vector(turn_rotation, state.rest_direction);
				let stiffness_scale = STEP_TIME * settings.stiffness / frame.current_transform.scale;
				let mut offset = [0.0; 3];
				for component_index in 0..3 {
					let current_tail = state.current_tail[component_index];
					let inertia = (current_tail - state.previous_tail[component_index]) * (1.0 - settings.drag_force);
					let movement = inertia + rest_direction[component_index] * stiffness_scale + state.gravity[component_index];
					offset[component_index] = current_tail + movement * ratio - head[component_index];
				}

				// 끝 방향. 길이를 지키고 충돌체 밖으로 돌린다.
				let (mut direction, offset_length) = normalize_vector(offset);
				if offset_length < POSE_MATH_EPSILON {
					direction = rest_direction;
				}
				direction = resolve_collisions(self.collider_index_list.as_deref(), &frame.collider_list, head, direction, state.length, settings.hit_radius);
				turn_rotation = multiply_quaternion(calculate_rotation_between(rest_direction, direction, None), turn_rotation);
				for component_index in 0..3 {
					tail[component_index] = head[component_index] + direction[component_index] * state.length;
				}
			}
			if is_stored {
				state.previous_tail = state.current_tail;
				state.current_tail = tail;
			}
			state.turn_rotation = turn_rotation;
			head = tail;
		}
	}
}

//==============================================================================
/// 충돌체 밖으로 돌린 끝 방향.
//==============================================================================
fn resolve_collisions(collider_index_list: Option<&[usize]>, collider_list: &[PlacedCollider], head: [f64; 3], direction: [f64; 3], length: f64, hit_radius: f64) -> [f64; 3] {
	let mut direction = direction;
	for _pass_index in 0..COLLISION_PASS_COUNT {
		let mut is_pushed = false;
		match collider_index_list {
			Some(collider_index_list) => {
				for collider_index in collider_index_list {
					if let Some(collider) = collider_list.get(*collider_index) {
						is_pushed = push_from_collider(collider, head, &mut direction, length, hit_radius) || is_pushed;
					}
				}
			}
			None => {
				for collider in collider_list {
					is_pushed = push_from_collider(collider, head, &mut direction, length, hit_radius) || is_pushed;
				}
			}
		}
		if !is_pushed {
			break;
		}
	}
	direction
}

//==============================================================================
/// 충돌체 하나 밖으로 끝 방향 돌리기. (밀었으면 참)
/// - 끝은 관절을 가운데로 한 뼈 길이의 구 위에 있다. 충돌체의 가장 가까운 점과의 거리가 반지름의 합이 되는 각까지 돌린다.
//==============================================================================
fn push_from_collider(collider: &PlacedCollider, head: [f64; 3], direction: &mut [f64; 3], length: f64, hit_radius: f64) -> bool {
	let radius = collider.radius + hit_radius;
	if !(radius > 0.0) {
		return false;
	}
	let start = collider.start;
	let segment = [collider.end[0] - start[0], collider.end[1] - start[1], collider.end[2] - start[2]];
	let segment_squared = segment[0] * segment[0] + segment[1] * segment[1] + segment[2] * segment[2];
	let mut is_pushed = false;
	for _iteration_index in 0..CAPSULE_ITERATION_COUNT {
		// 충돌체의 축에서 끝에 가장 가까운 점까지의 옮김.
		let difference = [head[0] + direction[0] * length - start[0], head[1] + direction[1] * length - start[1], head[2] + direction[2] * length - start[2]];
		let along = if segment_squared > 0.0 {
			js_min(js_max((difference[0] * segment[0] + difference[1] * segment[1] + difference[2] * segment[2]) / segment_squared, 0.0), 1.0)
		}
		else {
			0.0
		};
		let gap = [difference[0] - segment[0] * along, difference[1] - segment[1] * along, difference[2] - segment[2] * along];
		if gap[0] * gap[0] + gap[1] * gap[1] + gap[2] * gap[2] >= radius * radius * (1.0 - POSE_MATH_EPSILON) {
			return is_pushed;
		}
		let (center_direction, distance) = normalize_vector([start[0] + segment[0] * along - head[0], start[1] + segment[1] * along - head[1], start[2] + segment[2] * along - head[2]]);
		if distance < POSE_MATH_EPSILON {
			// 관절이 충돌체의 가운데에 있어 돌려도 거리가 같다.
			return is_pushed;
		}
		is_pushed = true;
		let cosine = (length * length + distance * distance - radius * radius) / (2.0 * length * distance);
		if cosine <= -1.0 {
			// 어느 쪽으로 돌려도 닿는다. (가장 먼 쪽)
			*direction = [-center_direction[0], -center_direction[1], -center_direction[2]];
			return is_pushed;
		}
		let sine = js_max(1.0 - cosine * cosine, 0.0).sqrt();
		let towards = direction[0] * center_direction[0] + direction[1] * center_direction[1] + direction[2] * center_direction[2];
		let (mut side_direction, side_length) = normalize_vector([direction[0] - center_direction[0] * towards, direction[1] - center_direction[1] * towards, direction[2] - center_direction[2] * towards]);
		if side_length < POSE_MATH_EPSILON {
			side_direction = calculate_perpendicular_vector(center_direction);
		}
		for component_index in 0..3 {
			direction[component_index] = center_direction[component_index] * cosine + side_direction[component_index] * sine;
		}
	}
	is_pushed
}

//==============================================================================
/// 스프링 본 모음. (모델 하나의 사슬과 충돌체)
/// - 프레임마다 애니메이션과 IK 로 셈한 자세를 받아 사슬 관절의 회전을 고친다. 자세는 프레임마다 새로 셈한 것이어야 한다.
///   (고친 자세를 다시 주면 흔들린 자리가 새 쉬는 방향이 된다. Animator3D::update 는 늘 새로 셈한다)
/// - 물체가 월드에서 움직이면 set_model_transform 을 update 앞에 부른다. 부르지 않으면 물체의 움직임은 흔들림에 들지 않는다.
///   순간 이동을 했으면 reset 을 부른다.
/// - 조상 쪽 사슬부터 돌린다. (사슬 끝에 다른 사슬이 매달려도 된다)
///
/// # 예제
/// 머리카락이 머리의 공에 걸려 흘러내리기
/// ```rust
/// use std::rc::Rc;
/// use vanilla::experimental::animation3d::{Pose3D, Skeleton3D, SkeletonJoint3D, SpringBoneChain3D, SpringBoneCollider3D, SpringBoneSettings3D, SpringBoneSystem3D};
/// use vanilla::{Quaternion, Vector3};
///
/// let create_joint = |name: &str, parent_index: Option<usize>, x: f64, y: f64| SkeletonJoint3D { name: name.to_string(), parent_index, translation: Vector3::create(x, y, 0.0), rotation: Quaternion::identity(), scale: Vector3::one() };
/// let skeleton = Rc::new(Skeleton3D::new(vec![create_joint("head", None, 0.0, 1.5), create_joint("hair0", Some(0), 0.05, 0.12), create_joint("hair1", Some(1), 0.1, 0.0), create_joint("hair2", Some(2), 0.1, 0.0)], Vec::new()));
/// let mut spring_bone_system = SpringBoneSystem3D::new(&skeleton);
/// spring_bone_system.add_collider(SpringBoneCollider3D::create_sphere(0, Vector3::zero(), 0.12));
/// let mut hair_chain = SpringBoneChain3D::new(&skeleton, &[1, 2, 3]);
/// hair_chain.set_settings(SpringBoneSettings3D { stiffness: 0.05, gravity_power: 0.5, hit_radius: 0.01, ..SpringBoneSettings3D::default() });
/// spring_bone_system.add_chain(hair_chain);
///
/// let mut pose = Pose3D::new(skeleton);
/// for _frame_index in 0..300 {
/// 	pose.set_to_bind();
/// 	spring_bone_system.update(&mut pose, 1.0 / 60.0);
/// }
/// let head_position = pose.get_model_position(0);
/// let hair_position = pose.get_model_position(3);
/// assert!(hair_position.y < 1.5);
/// assert!(hair_position.distance(head_position) >= 0.13 - 1.0e-6);
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct SpringBoneSystem3D {
	collider_list: Vec<SpringBoneCollider3D>,
	/// 더한 차례.
	chain_list: Vec<SpringBoneChain3D>,
	/// 조상 쪽부터의 사슬 번호.
	ordered_chain_list: Vec<usize>,
	frame: SpringBoneFrame3D,
	/// 걷고 남은 시간. (초)
	remain_time: f64,
	/// 관절 수. (없는 관절의 충돌체를 거른다)
	joint_count: usize,
	/// 물체의 자리를 한 번이라도 받았는지.
	is_transform_set: bool,
}

impl SpringBoneSystem3D {
	//==============================================================================
	/// 생성.
	///
	/// # 인자
	/// - `skeleton`: 뼈대. (사슬과 충돌체도 같은 뼈대의 관절 번호를 쓴다)
	///
	/// # 돌려줌
	/// 사슬과 충돌체가 없는 모음.
	//==============================================================================
	pub fn new(skeleton: &Skeleton3D) -> SpringBoneSystem3D {
		let transform = ModelTransform { position: [0.0; 3], rotation: [0.0, 0.0, 0.0, 1.0], scale: 1.0 };
		SpringBoneSystem3D {
			collider_list: Vec::new(),
			chain_list: Vec::new(),
			ordered_chain_list: Vec::new(),
			frame: SpringBoneFrame3D { step_count: 0, remain_ratio: 0.0, collider_list: Vec::new(), previous_transform: transform, current_transform: transform },
			remain_time: 0.0,
			joint_count: skeleton.get_joint_count(),
			is_transform_set: false,
		}
	}

	//==============================================================================
	/// VRM 의 glTF JSON 에서 짓기. (extensions.VRMC_springBone 1.0 의 공과 캡슐 충돌체, 충돌체 묶음, 스프링, center)
	///
	/// # 인자
	/// - `skeleton`: 그 파일의 모델에서 지은 뼈대. (Skeleton3D::create_from_model, 노드 번호 = 관절 번호)
	/// - `json`: glTF JSON. (SkinnedModel::read_glb_chunks 의 json)
	///
	/// # 돌려줌
	/// 새 모음. (확장이 없으면 None, 관절이 차례로 자손이 아닌 스프링은 돌지 않는다)
	//==============================================================================
	pub fn create_from_vrm_json(skeleton: &Skeleton3D, json: &Value) -> Option<SpringBoneSystem3D> {
		let extension = json.get("extensions")?.get("VRMC_springBone")?;
		let read_vector = |value: Option<&Value>| match value.and_then(|value| value.as_array()) {
			Some(values) => {
				let read_component = |component_index: usize| values.get(component_index).and_then(|component| component.as_f64()).unwrap_or(0.0);
				Vector3::create(read_component(0), read_component(1), read_component(2))
			}
			None => {
				Vector3::zero()
			}
		};
		let read_number = |value: &Value, name: &str, default_value: f64| value.get(name).and_then(|number| number.as_f64()).unwrap_or(default_value);
		let read_index = |value: Option<&Value>| value.and_then(|value| value.as_u64()).map(|index| index as usize).unwrap_or(usize::MAX);
		let read_list = |value: &Value, name: &str| value.get(name).and_then(|list| list.as_array()).cloned().unwrap_or_default();
		let mut spring_bone_system = SpringBoneSystem3D::new(skeleton);
		for collider in read_list(extension, "colliders") {
			let joint_index = read_index(collider.get("node"));
			let shape = &collider["shape"];
			if let Some(capsule) = shape.get("capsule") {
				spring_bone_system.add_collider(SpringBoneCollider3D::create_capsule(joint_index, read_vector(capsule.get("offset")), read_vector(capsule.get("tail")), read_number(capsule, "radius", 0.0)));
			}
			else {
				let sphere = &shape["sphere"];
				spring_bone_system.add_collider(SpringBoneCollider3D::create_sphere(joint_index, read_vector(sphere.get("offset")), read_number(sphere, "radius", 0.0)));
			}
		}
		let collider_group_list = read_list(extension, "colliderGroups");
		for spring in read_list(extension, "springs") {
			let joint_list = read_list(&spring, "joints");
			let joint_index_list: Vec<usize> = joint_list.iter().map(|joint| read_index(joint.get("node"))).collect();
			let mut chain = SpringBoneChain3D::new(skeleton, &joint_index_list);
			for (position, joint) in joint_list.iter().enumerate() {
				let default_settings = SpringBoneSettings3D::default();
				chain.set_joint_settings(
					position,
					SpringBoneSettings3D {
						stiffness: read_number(joint, "stiffness", default_settings.stiffness),
						gravity_power: read_number(joint, "gravityPower", default_settings.gravity_power),
						gravity_direction: match joint.get("gravityDir") {
							Some(gravity_direction) => {
								read_vector(Some(gravity_direction))
							}
							None => {
								default_settings.gravity_direction
							}
						},
						drag_force: read_number(joint, "dragForce", default_settings.drag_force),
						hit_radius: read_number(joint, "hitRadius", default_settings.hit_radius),
					},
				);
			}
			let mut collider_index_list: Vec<usize> = Vec::new();
			for group_index in read_list(&spring, "colliderGroups") {
				if let Some(collider_group) = collider_group_list.get(read_index(Some(&group_index))) {
					for collider_index in read_list(collider_group, "colliders") {
						let collider_index = read_index(Some(&collider_index));
						if !collider_index_list.contains(&collider_index) {
							collider_index_list.push(collider_index);
						}
					}
				}
			}
			chain.set_collider_indices(Some(collider_index_list));
			let center_joint_index = read_index(spring.get("center"));
			if center_joint_index < skeleton.get_joint_count() {
				chain.set_center_joint(Some(center_joint_index));
			}
			spring_bone_system.add_chain(chain);
		}
		Some(spring_bone_system)
	}

	//==============================================================================
	/// 충돌체 더하기.
	///
	/// # 인자
	/// - `collider`: 충돌체.
	///
	/// # 돌려줌
	/// 충돌체 번호. (0 부터)
	//==============================================================================
	pub fn add_collider(&mut self, collider: SpringBoneCollider3D) -> usize {
		self.collider_list.push(collider);
		self.collider_list.len() - 1
	}

	//==============================================================================
	/// 충돌체 목록 반환.
	///
	/// # 돌려줌
	/// 충돌체 목록.
	//==============================================================================
	pub fn get_colliders(&self) -> &[SpringBoneCollider3D] {
		&self.collider_list
	}

	//==============================================================================
	/// 사슬 더하기.
	///
	/// # 인자
	/// - `chain`: 사슬.
	///
	/// # 돌려줌
	/// 사슬 번호. (0 부터)
	//==============================================================================
	pub fn add_chain(&mut self, chain: SpringBoneChain3D) -> usize {
		let chain_index = self.chain_list.len();
		let mut insert_index = self.ordered_chain_list.len();
		while insert_index > 0 && self.chain_list[self.ordered_chain_list[insert_index - 1]].root_depth > chain.root_depth {
			insert_index -= 1;
		}
		self.ordered_chain_list.insert(insert_index, chain_index);
		self.chain_list.push(chain);
		chain_index
	}

	//==============================================================================
	/// 사슬 목록 반환.
	///
	/// # 돌려줌
	/// 더한 차례의 사슬 목록.
	//==============================================================================
	pub fn get_chains(&self) -> &[SpringBoneChain3D] {
		&self.chain_list
	}

	//==============================================================================
	/// 사슬 반환. (변경용, 원본은 살아 있는 목록을 내준다)
	///
	/// # 인자
	/// - `chain_index`: 사슬 번호. (add_chain 이 돌려준 것)
	///
	/// # 돌려줌
	/// 바꿀 수 있는 사슬. (없는 번호면 None)
	//==============================================================================
	pub fn get_chain_mut(&mut self, chain_index: usize) -> Option<&mut SpringBoneChain3D> {
		self.chain_list.get_mut(chain_index)
	}

	//==============================================================================
	/// 물체의 월드 자리 설정. (update 앞에, 움직일 때마다)
	///
	/// # 인자
	/// - `position`: 월드 자리.
	/// - `rotation`: 월드 돌림. (단위 쿼터니언)
	/// - `scale`: 크기. (세 축이 같은 크기, 0 보다 커야 한다, 보통 1)
	//==============================================================================
	pub fn set_model_transform(&mut self, position: Vector3, rotation: Quaternion, scale: f64) {
		self.frame.current_transform = ModelTransform {
			position: [position.x, position.y, position.z],
			rotation: [rotation.x, rotation.y, rotation.z, rotation.w],
			scale: if scale > 0.0 {
				scale
			}
			else {
				1.0
			},
		};
		if !self.is_transform_set {
			// 처음 받은 자리까지는 움직인 것이 아니다.
			self.is_transform_set = true;
			self.frame.previous_transform = self.frame.current_transform;
		}
	}

	//==============================================================================
	/// 멈춘 자리에서 다시 시작. (순간 이동이나 장면을 바꾼 뒤, 다음 갱신이 받은 자세에서 시작한다)
	//==============================================================================
	pub fn reset(&mut self) {
		self.remain_time = 0.0;
		for chain in self.chain_list.iter_mut() {
			chain.reset();
		}
	}

	//==============================================================================
	/// 갱신. (자세의 사슬 관절 회전을 고친다)
	///
	/// # 인자
	/// - `pose`: 이번 프레임에 셈한 자세.
	/// - `delta_time`: 지난 프레임부터의 시간. (초, 음수면 0 으로 본다)
	//==============================================================================
	pub fn update(&mut self, pose: &mut Pose3D, delta_time: f64) {
		if delta_time > 0.0 {
			self.remain_time += delta_time;
		}
		let mut step_count = (self.remain_time / STEP_TIME + STEP_COUNT_TOLERANCE).floor();
		if step_count > MAXIMUM_STEP_COUNT {
			step_count = MAXIMUM_STEP_COUNT;
			self.remain_time = 0.0;
		}
		else {
			self.remain_time = js_max(self.remain_time - step_count * STEP_TIME, 0.0);
		}
		self.frame.step_count = step_count as usize;
		self.frame.remain_ratio = js_min(self.remain_time / STEP_TIME, 1.0);
		self.update_colliders(pose);
		for chain_index in self.ordered_chain_list.iter() {
			self.chain_list[*chain_index].update(pose, &self.frame);
		}
		self.frame.previous_transform = self.frame.current_transform;
	}

	//==============================================================================
	/// 충돌체의 모델 공간 자리 셈하기.
	//==============================================================================
	fn update_colliders(&mut self, pose: &mut Pose3D) {
		self.frame.collider_list.clear();
		for collider in self.collider_list.iter() {
			if collider.joint_index >= self.joint_count {
				// 없는 관절의 충돌체는 닿지 않게 한다.
				self.frame.collider_list.push(PlacedCollider { start: [0.0; 3], end: [0.0; 3], radius: f64::NEG_INFINITY });
				continue;
			}
			pose.update_model_transform_path(collider.joint_index);
			let joint_offset = collider.joint_index * POSE3D_JOINT_VALUE_COUNT;
			let model_values = pose.get_model_values();
			let joint_position = read_vector(model_values, joint_offset);
			let joint_rotation = read_quaternion(model_values, joint_offset + 3);
			let joint_scale = read_vector(model_values, joint_offset + 7);
			let place = |point: Vector3| {
				let rotated = rotate_vector(joint_rotation, [joint_scale[0] * point.x, joint_scale[1] * point.y, joint_scale[2] * point.z]);
				[rotated[0] + joint_position[0], rotated[1] + joint_position[1], rotated[2] + joint_position[2]]
			};
			let start = place(collider.offset);
			let end = match collider.tail {
				Some(tail) => {
					place(tail)
				}
				None => {
					start
				}
			};
			let largest_scale = js_max(js_max(joint_scale[0].abs(), joint_scale[1].abs()), joint_scale[2].abs());
			self.frame.collider_list.push(PlacedCollider { start, end, radius: collider.radius * largest_scale });
		}
	}
}
