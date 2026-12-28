//==============================================================================
//! 3D 물리의 몸. (강체)
//! - 초안: 0.4.0 뒤 기능, API 가 바뀔 수 있다. 원본 src/experimental/physics3d/body3d.js 와 같은 API, 같은 셈이다.
//! - 자리는 몸의 원점, 속도는 질량 중심의 속도다. (유니티 Rigidbody 와 같다)
//! - 원본과 다른 점: 사용자 값은 PhysicsUserData3D(Rc<dyn Any>, 견줌은 같은 값을 가리키는지)다.
//==============================================================================
use super::physicsid3d::{BodyId3D, ShapeId3D};
use super::physicsmath3d::{invert_symmetric, is_usable_number, is_usable_rotation, is_usable_vector, rotate_symmetric, write_rotation_matrix, InertiaTensor3D};
use super::PhysicsUserData3D;
use crate::base::quaternion::Quaternion;
use crate::base::vector3::Vector3;
use crate::experimental::jsmath::js_max;
use crate::experimental::physics2d::body2d::NO_INDEX;
use crate::experimental::physics2d::physicsmath2d::PhysicsMath2D;

//==============================================================================
/// 몸의 종류.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BodyType3D {
	/// 정적. (움직이지 않고 질량이 무한한 것처럼 군다, 땅과 벽)
	Static = 0,
	/// 운동학. (속도대로만 움직이고 힘과 부딪힘에 밀리지 않는다, 움직이는 발판)
	Kinematic = 1,
	/// 동적. (힘, 중력, 부딪힘으로 움직인다)
	Dynamic = 2,
}

//==============================================================================
/// 축 잠금. (비트를 더해 쓴다, 월드 축)
///
/// # 예제
/// 넘어지지 않는 몸
/// ```rust
/// use vanilla::experimental::physics3d::MotionLock3D;
///
/// assert_eq!(MotionLock3D::ROTATION, MotionLock3D::ROTATION_X | MotionLock3D::ROTATION_Y | MotionLock3D::ROTATION_Z);
/// ```
//==============================================================================
pub struct MotionLock3D;

impl MotionLock3D {
	/// 잠그지 않는다.
	pub const NONE: u32 = 0;
	/// x 로 옮겨 가지 않는다.
	pub const POSITION_X: u32 = 1;
	/// y 로 옮겨 가지 않는다.
	pub const POSITION_Y: u32 = 2;
	/// z 로 옮겨 가지 않는다.
	pub const POSITION_Z: u32 = 4;
	/// 어디로도 옮겨 가지 않는다.
	pub const POSITION: u32 = 7;
	/// x 축으로 돌지 않는다.
	pub const ROTATION_X: u32 = 8;
	/// y 축으로 돌지 않는다.
	pub const ROTATION_Y: u32 = 16;
	/// z 축으로 돌지 않는다.
	pub const ROTATION_Z: u32 = 32;
	/// 돌지 않는다.
	pub const ROTATION: u32 = 56;
}

//==============================================================================
/// 몸 정의. (create_body 에 넘기는 값)
///
/// # 예제
/// 떨어지는 동적 몸 정의
/// ```rust
/// use vanilla::Vector3;
/// use vanilla::experimental::physics3d::{BodyDefinition3D, BodyType3D, MotionLock3D, PhysicsMath3D};
///
/// let mut body_definition = BodyDefinition3D::new();
/// body_definition.body_type = BodyType3D::Dynamic;
/// body_definition.position = Vector3::create(0.0, 5.0, 0.0);
/// body_definition.rotation = PhysicsMath3D::compute_rotation(Vector3::create(0.0, 0.0, 1.0), 0.3);
/// body_definition.motion_locks = MotionLock3D::ROTATION_X | MotionLock3D::ROTATION_Z;
/// assert_eq!(body_definition.gravity_scale, 1.0);
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq)]
pub struct BodyDefinition3D {
	/// 종류. (기본 정적)
	pub body_type: BodyType3D,
	/// 몸의 원점 자리. (월드)
	pub position: Vector3,
	/// 돌림. (단위 쿼터니언)
	pub rotation: Quaternion,
	/// 처음 선속도. (원점의 속도가 아니라 질량 중심의 속도)
	pub linear_velocity: Vector3,
	/// 처음 각속도. (월드, 초당 라디안)
	pub angular_velocity: Vector3,
	/// 선속도 감쇠. (기본 0)
	pub linear_damping: f64,
	/// 각속도 감쇠. (기본 0)
	pub angular_damping: f64,
	/// 중력 배율. (기본 1)
	pub gravity_scale: f64,
	/// 잠들 수 있는지. (기본 true)
	pub enable_sleep: bool,
	/// 깨어 있는 채로 시작할지. (기본 true)
	pub is_awake: bool,
	/// 총알인지. (기본 false, true 면 움직이는 몸도 뚫지 않게 본다. 정적 모양은 모든 동적 몸이 본다)
	pub is_bullet: bool,
	/// 축 잠금. (MotionLock3D 비트의 합, 기본 0)
	pub motion_locks: u32,
	/// 사용자 값.
	pub user_data: PhysicsUserData3D,
}

impl Default for BodyDefinition3D {
	//==============================================================================
	/// 기본값. (new 와 같다)
	//==============================================================================
	fn default() -> BodyDefinition3D {
		BodyDefinition3D::new()
	}
}

impl BodyDefinition3D {
	//==============================================================================
	/// 생성. (원점의 정적 몸)
	///
	/// # 돌려줌
	/// 새 정의.
	//==============================================================================
	pub fn new() -> BodyDefinition3D {
		BodyDefinition3D {
			body_type: BodyType3D::Static,
			position: Vector3::zero(),
			rotation: Quaternion::identity(),
			linear_velocity: Vector3::zero(),
			angular_velocity: Vector3::zero(),
			linear_damping: 0.0,
			angular_damping: 0.0,
			gravity_scale: 1.0,
			enable_sleep: true,
			is_awake: true,
			is_bullet: false,
			motion_locks: MotionLock3D::NONE,
			user_data: PhysicsUserData3D::default(),
		}
	}
}

//==============================================================================
/// 몸. (강체 하나)
/// - PhysicsWorld3D::create_body 로 만들고 get_body(body_id) 로 얻는다.
/// - 속도, 힘, 자리를 바꾸면 몸이 깬다. 잠든 섬의 다른 몸도 다음 걸음에 같이 깬다.
///
/// # 예제
/// 몸에 힘과 충격 주기
/// ```rust
/// use vanilla::Vector3;
/// use vanilla::experimental::physics3d::{BodyDefinition3D, BodyType3D, Box3D, PhysicsWorld3D, ShapeDefinition3D, WorldDefinition3D};
///
/// let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
/// let mut body_definition = BodyDefinition3D::new();
/// body_definition.body_type = BodyType3D::Dynamic;
/// let body_id = world.create_body(&body_definition);
/// world.create_shape(body_id, &ShapeDefinition3D::new(), Box3D::make_box(0.5, 0.5, 0.5));
/// let body = world.get_body_mut(body_id).expect("body");
/// body.apply_linear_impulse_to_center(Vector3::create(2.0, 0.0, 0.0), true);
/// world.step(1.0 / 60.0, 4);
/// assert!((world[body_id].get_linear_velocity().x - 2.0).abs() < 1e-12);
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct Body3D {
	pub(crate) id: BodyId3D,
	pub(crate) body_type: BodyType3D,
	pub(crate) position_x: f64,
	pub(crate) position_y: f64,
	pub(crate) position_z: f64,
	pub(crate) rotation_x: f64,
	pub(crate) rotation_y: f64,
	pub(crate) rotation_z: f64,
	pub(crate) rotation_w: f64,
	/// 회전 행렬. (줄 먼저)
	pub(crate) matrix: [f64; 9],
	pub(crate) center_x: f64,
	pub(crate) center_y: f64,
	pub(crate) center_z: f64,
	pub(crate) local_center_x: f64,
	pub(crate) local_center_y: f64,
	pub(crate) local_center_z: f64,
	pub(crate) previous_position_x: f64,
	pub(crate) previous_position_y: f64,
	pub(crate) previous_position_z: f64,
	pub(crate) previous_rotation_x: f64,
	pub(crate) previous_rotation_y: f64,
	pub(crate) previous_rotation_z: f64,
	pub(crate) previous_rotation_w: f64,
	pub(crate) linear_velocity_x: f64,
	pub(crate) linear_velocity_y: f64,
	pub(crate) linear_velocity_z: f64,
	pub(crate) angular_velocity_x: f64,
	pub(crate) angular_velocity_y: f64,
	pub(crate) angular_velocity_z: f64,
	pub(crate) force_x: f64,
	pub(crate) force_y: f64,
	pub(crate) force_z: f64,
	pub(crate) torque_x: f64,
	pub(crate) torque_y: f64,
	pub(crate) torque_z: f64,
	pub(crate) mass: f64,
	pub(crate) inverse_mass: f64,
	/// 몸 기준 관성. (xx yy zz xy xz yz)
	pub(crate) local_inertia: [f64; 6],
	pub(crate) local_inverse_inertia: [f64; 6],
	/// 지금 돌림의 월드 역관성. (잠근 축은 0)
	pub(crate) world_inverse_inertia: [f64; 6],
	/// 관성이 축마다 달라 저절로 축이 흔들리는지.
	pub(crate) is_gyroscopic: bool,
	pub(crate) linear_damping: f64,
	pub(crate) angular_damping: f64,
	pub(crate) gravity_scale: f64,
	pub(crate) motion_locks: u32,
	pub(crate) is_bullet: bool,
	pub(crate) is_awake: bool,
	pub(crate) enable_sleep: bool,
	pub(crate) sleep_time: f64,
	pub(crate) is_transform_dirty: bool,
	/// 질량 중심에서 가장 먼 곳까지.
	pub(crate) maximum_extent: f64,
	/// 만들어진 뒤로 움직인 거리의 합. (모양의 가장 먼 곳이 움직인 만큼을 넉넉하게)
	pub(crate) motion: f64,
	/// 모양 속에 드는 가장 작은 공의 반지름.
	pub(crate) core_radius: f64,
	pub(crate) shape_id_list: Vec<ShapeId3D>,
	pub(crate) joint_index_list: Vec<usize>,
	pub(crate) user_data: PhysicsUserData3D,
	pub(crate) solver_index: usize,
	pub(crate) island_parent: usize,
}

impl Body3D {
	//==============================================================================
	/// 빈 몸 자료. (월드가 채운다)
	//==============================================================================
	pub(crate) fn new_empty() -> Body3D {
		Body3D {
			id: BodyId3D::new(0, 0),
			body_type: BodyType3D::Static,
			position_x: 0.0,
			position_y: 0.0,
			position_z: 0.0,
			rotation_x: 0.0,
			rotation_y: 0.0,
			rotation_z: 0.0,
			rotation_w: 1.0,
			matrix: [0.0; 9],
			center_x: 0.0,
			center_y: 0.0,
			center_z: 0.0,
			local_center_x: 0.0,
			local_center_y: 0.0,
			local_center_z: 0.0,
			previous_position_x: 0.0,
			previous_position_y: 0.0,
			previous_position_z: 0.0,
			previous_rotation_x: 0.0,
			previous_rotation_y: 0.0,
			previous_rotation_z: 0.0,
			previous_rotation_w: 1.0,
			linear_velocity_x: 0.0,
			linear_velocity_y: 0.0,
			linear_velocity_z: 0.0,
			angular_velocity_x: 0.0,
			angular_velocity_y: 0.0,
			angular_velocity_z: 0.0,
			force_x: 0.0,
			force_y: 0.0,
			force_z: 0.0,
			torque_x: 0.0,
			torque_y: 0.0,
			torque_z: 0.0,
			mass: 0.0,
			inverse_mass: 0.0,
			local_inertia: [0.0; 6],
			local_inverse_inertia: [0.0; 6],
			world_inverse_inertia: [0.0; 6],
			is_gyroscopic: false,
			linear_damping: 0.0,
			angular_damping: 0.0,
			gravity_scale: 1.0,
			motion_locks: 0,
			is_bullet: false,
			is_awake: true,
			enable_sleep: true,
			sleep_time: 0.0,
			is_transform_dirty: false,
			maximum_extent: 0.0,
			motion: 0.0,
			core_radius: 0.0,
			shape_id_list: Vec::new(),
			joint_index_list: Vec::new(),
			user_data: PhysicsUserData3D::default(),
			solver_index: NO_INDEX,
			island_parent: NO_INDEX,
		}
	}

	//==============================================================================
	/// 아이디 반환.
	///
	/// # 돌려줌
	/// 이 몸의 아이디.
	//==============================================================================
	pub fn get_id(&self) -> BodyId3D {
		self.id
	}

	//==============================================================================
	/// 종류 반환.
	///
	/// # 돌려줌
	/// 종류.
	//==============================================================================
	pub fn get_type(&self) -> BodyType3D {
		self.body_type
	}

	//==============================================================================
	/// 원점 자리 반환.
	///
	/// # 돌려줌
	/// 몸 원점의 월드 자리.
	//==============================================================================
	pub fn get_position(&self) -> Vector3 {
		Vector3::create(self.position_x, self.position_y, self.position_z)
	}

	//==============================================================================
	/// 돌림 반환.
	///
	/// # 돌려줌
	/// 몸의 돌림. (단위 쿼터니언)
	//==============================================================================
	pub fn get_rotation(&self) -> Quaternion {
		Quaternion::create(self.rotation_x, self.rotation_y, self.rotation_z, self.rotation_w)
	}

	//==============================================================================
	/// 자리와 돌림을 바로 옮기기. (순간 이동, 몸을 깨운다)
	///
	/// # 인자
	/// - `position`: 원점의 새 자리.
	/// - `rotation`: 새 돌림. (길이를 맞춰 넣는다)
	//==============================================================================
	pub fn set_transform(&mut self, position: Vector3, rotation: Quaternion) {
		if !is_usable_vector(position) || !is_usable_rotation(rotation) {
			return;
		}
		set_body_rotation(self, rotation.x, rotation.y, rotation.z, rotation.w);
		self.position_x = position.x;
		self.position_y = position.y;
		self.position_z = position.z;
		self.previous_position_x = self.position_x;
		self.previous_position_y = self.position_y;
		self.previous_position_z = self.position_z;
		self.previous_rotation_x = self.rotation_x;
		self.previous_rotation_y = self.rotation_y;
		self.previous_rotation_z = self.rotation_z;
		self.previous_rotation_w = self.rotation_w;
		update_body_transform(self);
		self.is_transform_dirty = true;
		self.wake();
	}

	//==============================================================================
	/// 운동학 몸을 다음 걸음에 목표 자리로 옮길 속도 정하기. (유니티 MovePosition, MoveRotation 과 같은 쓰임)
	///
	/// # 인자
	/// - `position`: 목표 원점 자리.
	/// - `rotation`: 목표 돌림. (단위 쿼터니언)
	/// - `time_step`: 다음 걸음의 시간. (초)
	//==============================================================================
	pub fn set_target_transform(&mut self, position: Vector3, rotation: Quaternion, time_step: f64) {
		if self.body_type == BodyType3D::Static || !(time_step > 0.0) || !is_usable_number(1.0 / time_step) || !is_usable_vector(position) || !is_usable_rotation(rotation) {
			return;
		}
		let mut matrix = [0.0; 9];
		write_rotation_matrix(rotation.x, rotation.y, rotation.z, rotation.w, &mut matrix, 0);
		let target_center_x = matrix[0] * self.local_center_x + matrix[1] * self.local_center_y + matrix[2] * self.local_center_z + position.x;
		let target_center_y = matrix[3] * self.local_center_x + matrix[4] * self.local_center_y + matrix[5] * self.local_center_z + position.y;
		let target_center_z = matrix[6] * self.local_center_x + matrix[7] * self.local_center_y + matrix[8] * self.local_center_z + position.z;
		let inverse_time_step = 1.0 / time_step;
		self.linear_velocity_x = inverse_time_step * (target_center_x - self.center_x);
		self.linear_velocity_y = inverse_time_step * (target_center_y - self.center_y);
		self.linear_velocity_z = inverse_time_step * (target_center_z - self.center_z);
		// 목표까지 남은 회전. (목표 x 지금의 켤레, 짧은 쪽)
		let mut delta_x = -rotation.w * self.rotation_x + rotation.x * self.rotation_w - rotation.y * self.rotation_z + rotation.z * self.rotation_y;
		let mut delta_y = -rotation.w * self.rotation_y + rotation.x * self.rotation_z + rotation.y * self.rotation_w - rotation.z * self.rotation_x;
		let mut delta_z = -rotation.w * self.rotation_z - rotation.x * self.rotation_y + rotation.y * self.rotation_x + rotation.z * self.rotation_w;
		let mut delta_w = rotation.w * self.rotation_w + rotation.x * self.rotation_x + rotation.y * self.rotation_y + rotation.z * self.rotation_z;
		if delta_w < 0.0 {
			delta_x = -delta_x;
			delta_y = -delta_y;
			delta_z = -delta_z;
			delta_w = -delta_w;
		}
		let sine = (delta_x * delta_x + delta_y * delta_y + delta_z * delta_z).sqrt();
		let angle = 2.0 * PhysicsMath2D::compute_atan2(sine, delta_w);
		let scale = if sine > 0.0 { inverse_time_step * angle / sine } else { 0.0 };
		self.angular_velocity_x = scale * delta_x;
		self.angular_velocity_y = scale * delta_y;
		self.angular_velocity_z = scale * delta_z;
		apply_motion_locks(self);
		self.wake();
	}

	//==============================================================================
	/// 질량 중심의 월드 자리 반환.
	///
	/// # 돌려줌
	/// 질량 중심. (월드)
	//==============================================================================
	pub fn get_world_center_of_mass(&self) -> Vector3 {
		Vector3::create(self.center_x, self.center_y, self.center_z)
	}

	//==============================================================================
	/// 질량 중심의 몸 기준 자리 반환.
	///
	/// # 돌려줌
	/// 질량 중심. (몸 기준)
	//==============================================================================
	pub fn get_local_center_of_mass(&self) -> Vector3 {
		Vector3::create(self.local_center_x, self.local_center_y, self.local_center_z)
	}

	//==============================================================================
	/// 선속도 설정. (정적 몸은 무시, 0 이 아니면 깨운다, 잠근 축은 0)
	///
	/// # 인자
	/// - `linear_velocity`: 질량 중심의 새 속도.
	//==============================================================================
	pub fn set_linear_velocity(&mut self, linear_velocity: Vector3) {
		if !is_usable_vector(linear_velocity) {
			return;
		}
		if self.body_type == BodyType3D::Static {
			return;
		}
		if linear_velocity.x * linear_velocity.x + linear_velocity.y * linear_velocity.y + linear_velocity.z * linear_velocity.z > 0.0 {
			self.wake();
		}
		self.linear_velocity_x = linear_velocity.x;
		self.linear_velocity_y = linear_velocity.y;
		self.linear_velocity_z = linear_velocity.z;
		apply_motion_locks(self);
	}

	//==============================================================================
	/// 선속도 반환.
	///
	/// # 돌려줌
	/// 질량 중심의 속도.
	//==============================================================================
	pub fn get_linear_velocity(&self) -> Vector3 {
		Vector3::create(self.linear_velocity_x, self.linear_velocity_y, self.linear_velocity_z)
	}

	//==============================================================================
	/// 각속도 설정. (정적 몸은 무시, 0 이 아니면 깨운다, 잠근 축은 0)
	///
	/// # 인자
	/// - `angular_velocity`: 새 각속도. (월드, 초당 라디안)
	//==============================================================================
	pub fn set_angular_velocity(&mut self, angular_velocity: Vector3) {
		if !is_usable_vector(angular_velocity) {
			return;
		}
		if self.body_type == BodyType3D::Static {
			return;
		}
		if angular_velocity.x * angular_velocity.x + angular_velocity.y * angular_velocity.y + angular_velocity.z * angular_velocity.z > 0.0 {
			self.wake();
		}
		self.angular_velocity_x = angular_velocity.x;
		self.angular_velocity_y = angular_velocity.y;
		self.angular_velocity_z = angular_velocity.z;
		apply_motion_locks(self);
	}

	//==============================================================================
	/// 각속도 반환.
	///
	/// # 돌려줌
	/// 각속도. (월드, 초당 라디안)
	//==============================================================================
	pub fn get_angular_velocity(&self) -> Vector3 {
		Vector3::create(self.angular_velocity_x, self.angular_velocity_y, self.angular_velocity_z)
	}

	//==============================================================================
	/// 월드 점의 속도 반환. (선속도 + 각속도 x 질량 중심에서 그 점까지)
	///
	/// # 인자
	/// - `world_point`: 월드 점.
	///
	/// # 돌려줌
	/// 그 점의 속도.
	//==============================================================================
	pub fn get_world_point_velocity(&self, world_point: Vector3) -> Vector3 {
		let offset_x = world_point.x - self.center_x;
		let offset_y = world_point.y - self.center_y;
		let offset_z = world_point.z - self.center_z;
		Vector3::create(
			self.linear_velocity_x + self.angular_velocity_y * offset_z - self.angular_velocity_z * offset_y,
			self.linear_velocity_y + self.angular_velocity_z * offset_x - self.angular_velocity_x * offset_z,
			self.linear_velocity_z + self.angular_velocity_x * offset_y - self.angular_velocity_y * offset_x
		)
	}

	//==============================================================================
	/// 힘을 월드 점에 주기. (동적 몸만, 다음 걸음 동안 걸리고 걸음 뒤에 지운다)
	/// - wake 가 거짓이고 몸이 잠들어 있으면 주지 않는다.
	///
	/// # 인자
	/// - `force`: 힘. (월드)
	/// - `world_point`: 힘을 주는 월드 점.
	/// - `wake`: 몸을 깨울지.
	//==============================================================================
	pub fn apply_force(&mut self, force: Vector3, world_point: Vector3, wake: bool) {
		if !is_usable_vector(force) || !is_usable_vector(world_point) {
			return;
		}
		let is_applied = self.prepare_apply(wake);
		if !is_applied {
			return;
		}
		let offset_x = world_point.x - self.center_x;
		let offset_y = world_point.y - self.center_y;
		let offset_z = world_point.z - self.center_z;
		self.force_x += force.x;
		self.force_y += force.y;
		self.force_z += force.z;
		self.torque_x += offset_y * force.z - offset_z * force.y;
		self.torque_y += offset_z * force.x - offset_x * force.z;
		self.torque_z += offset_x * force.y - offset_y * force.x;
	}

	//==============================================================================
	/// 힘을 질량 중심에 주기. (동적 몸만)
	///
	/// # 인자
	/// - `force`: 힘. (월드)
	/// - `wake`: 몸을 깨울지.
	//==============================================================================
	pub fn apply_force_to_center(&mut self, force: Vector3, wake: bool) {
		if !is_usable_vector(force) {
			return;
		}
		let is_applied = self.prepare_apply(wake);
		if !is_applied {
			return;
		}
		self.force_x += force.x;
		self.force_y += force.y;
		self.force_z += force.z;
	}

	//==============================================================================
	/// 돌림힘 주기. (동적 몸만)
	///
	/// # 인자
	/// - `torque`: 돌림힘. (월드)
	/// - `wake`: 몸을 깨울지.
	//==============================================================================
	pub fn apply_torque(&mut self, torque: Vector3, wake: bool) {
		if !is_usable_vector(torque) {
			return;
		}
		let is_applied = self.prepare_apply(wake);
		if !is_applied {
			return;
		}
		self.torque_x += torque.x;
		self.torque_y += torque.y;
		self.torque_z += torque.z;
	}

	//==============================================================================
	/// 충격을 월드 점에 주기. (동적 몸만, 속도를 바로 바꾼다)
	///
	/// # 인자
	/// - `impulse`: 충격. (월드)
	/// - `world_point`: 충격을 주는 월드 점.
	/// - `wake`: 몸을 깨울지.
	//==============================================================================
	pub fn apply_linear_impulse(&mut self, impulse: Vector3, world_point: Vector3, wake: bool) {
		if !is_usable_vector(impulse) || !is_usable_vector(world_point) {
			return;
		}
		let is_applied = self.prepare_apply(wake);
		if !is_applied {
			return;
		}
		let offset_x = world_point.x - self.center_x;
		let offset_y = world_point.y - self.center_y;
		let offset_z = world_point.z - self.center_z;
		self.linear_velocity_x += self.inverse_mass * impulse.x;
		self.linear_velocity_y += self.inverse_mass * impulse.y;
		self.linear_velocity_z += self.inverse_mass * impulse.z;
		add_angular_impulse(self, offset_y * impulse.z - offset_z * impulse.y, offset_z * impulse.x - offset_x * impulse.z, offset_x * impulse.y - offset_y * impulse.x);
		apply_motion_locks(self);
	}

	//==============================================================================
	/// 충격을 질량 중심에 주기. (동적 몸만)
	///
	/// # 인자
	/// - `impulse`: 충격. (월드)
	/// - `wake`: 몸을 깨울지.
	//==============================================================================
	pub fn apply_linear_impulse_to_center(&mut self, impulse: Vector3, wake: bool) {
		if !is_usable_vector(impulse) {
			return;
		}
		let is_applied = self.prepare_apply(wake);
		if !is_applied {
			return;
		}
		self.linear_velocity_x += self.inverse_mass * impulse.x;
		self.linear_velocity_y += self.inverse_mass * impulse.y;
		self.linear_velocity_z += self.inverse_mass * impulse.z;
		apply_motion_locks(self);
	}

	//==============================================================================
	/// 각 충격 주기. (동적 몸만)
	///
	/// # 인자
	/// - `impulse`: 각 충격. (월드)
	/// - `wake`: 몸을 깨울지.
	//==============================================================================
	pub fn apply_angular_impulse(&mut self, impulse: Vector3, wake: bool) {
		if !is_usable_vector(impulse) {
			return;
		}
		let is_applied = self.prepare_apply(wake);
		if !is_applied {
			return;
		}
		add_angular_impulse(self, impulse.x, impulse.y, impulse.z);
	}

	//==============================================================================
	/// 힘이나 충격을 줄 수 있는지 보고 필요하면 깨우기.
	//==============================================================================
	fn prepare_apply(&mut self, wake: bool) -> bool {
		if self.body_type != BodyType3D::Dynamic {
			return false;
		}
		if wake {
			self.wake();
		}
		self.is_awake
	}

	//==============================================================================
	/// 질량 반환.
	///
	/// # 돌려줌
	/// 질량. (정적, 운동학 몸은 0)
	//==============================================================================
	pub fn get_mass(&self) -> f64 {
		self.mass
	}

	//==============================================================================
	/// 질량 중심에 대한 몸 기준 관성 텐서 반환.
	///
	/// # 돌려줌
	/// 관성 텐서. (몸 기준 축, 정적, 운동학 몸은 0)
	//==============================================================================
	pub fn get_local_inertia_tensor(&self) -> InertiaTensor3D {
		let inertia = &self.local_inertia;
		InertiaTensor3D::create(inertia[0], inertia[1], inertia[2], inertia[3], inertia[4], inertia[5])
	}

	//==============================================================================
	/// 질량 중심에 대한 각운동량 반환.
	///
	/// # 돌려줌
	/// 각운동량. (월드)
	//==============================================================================
	pub fn get_angular_momentum(&self) -> Vector3 {
		let mut inertia = [0.0; 6];
		rotate_symmetric(&self.matrix, 0, &self.local_inertia, &mut inertia, 0);
		Vector3::create(
			inertia[0] * self.angular_velocity_x + inertia[3] * self.angular_velocity_y + inertia[4] * self.angular_velocity_z,
			inertia[3] * self.angular_velocity_x + inertia[1] * self.angular_velocity_y + inertia[5] * self.angular_velocity_z,
			inertia[4] * self.angular_velocity_x + inertia[5] * self.angular_velocity_y + inertia[2] * self.angular_velocity_z
		)
	}

	//==============================================================================
	/// 선속도 감쇠 설정.
	///
	/// # 인자
	/// - `linear_damping`: 선속도 감쇠. (0 이상)
	//==============================================================================
	pub fn set_linear_damping(&mut self, linear_damping: f64) {
		if linear_damping.is_nan() {
			return;
		}
		self.linear_damping = js_max(0.0, linear_damping);
	}

	//==============================================================================
	/// 선속도 감쇠 반환.
	///
	/// # 돌려줌
	/// 선속도 감쇠.
	//==============================================================================
	pub fn get_linear_damping(&self) -> f64 {
		self.linear_damping
	}

	//==============================================================================
	/// 각속도 감쇠 설정.
	///
	/// # 인자
	/// - `angular_damping`: 각속도 감쇠. (0 이상)
	//==============================================================================
	pub fn set_angular_damping(&mut self, angular_damping: f64) {
		if angular_damping.is_nan() {
			return;
		}
		self.angular_damping = js_max(0.0, angular_damping);
	}

	//==============================================================================
	/// 각속도 감쇠 반환.
	///
	/// # 돌려줌
	/// 각속도 감쇠.
	//==============================================================================
	pub fn get_angular_damping(&self) -> f64 {
		self.angular_damping
	}

	//==============================================================================
	/// 중력 배율 설정.
	///
	/// # 인자
	/// - `gravity_scale`: 중력 배율.
	//==============================================================================
	pub fn set_gravity_scale(&mut self, gravity_scale: f64) {
		if !is_usable_number(gravity_scale) {
			return;
		}
		self.gravity_scale = gravity_scale;
	}

	//==============================================================================
	/// 중력 배율 반환.
	///
	/// # 돌려줌
	/// 중력 배율.
	//==============================================================================
	pub fn get_gravity_scale(&self) -> f64 {
		self.gravity_scale
	}

	//==============================================================================
	/// 축 잠금 설정. (잠근 축의 속도를 지우고 몸을 깨운다)
	///
	/// # 인자
	/// - `motion_locks`: MotionLock3D 비트의 합.
	//==============================================================================
	pub fn set_motion_locks(&mut self, motion_locks: u32) {
		self.motion_locks = motion_locks & 63;
		update_world_inertia(self);
		apply_motion_locks(self);
		self.wake();
	}

	//==============================================================================
	/// 축 잠금 반환.
	///
	/// # 돌려줌
	/// MotionLock3D 비트의 합.
	//==============================================================================
	pub fn get_motion_locks(&self) -> u32 {
		self.motion_locks
	}

	//==============================================================================
	/// 총알인지 설정. (움직이는 몸도 뚫지 않게 보는지)
	///
	/// # 인자
	/// - `is_bullet`: 총알이면 true.
	//==============================================================================
	pub fn set_bullet(&mut self, is_bullet: bool) {
		self.is_bullet = is_bullet;
	}

	//==============================================================================
	/// 총알인지.
	///
	/// # 돌려줌
	/// 총알이면 true.
	//==============================================================================
	pub fn is_bullet(&self) -> bool {
		self.is_bullet
	}

	//==============================================================================
	/// 깨어 있는지.
	///
	/// # 돌려줌
	/// 깨어 있으면 true.
	//==============================================================================
	pub fn is_awake(&self) -> bool {
		self.is_awake
	}

	//==============================================================================
	/// 깨우거나 재우기. (재우면 속도를 0 으로 두고, 섬의 다른 몸이 깨어 있으면 다음 걸음에 다시 깬다)
	///
	/// # 인자
	/// - `is_awake`: 깨울지.
	//==============================================================================
	pub fn set_awake(&mut self, is_awake: bool) {
		if self.body_type == BodyType3D::Static {
			return;
		}
		if is_awake {
			self.wake();
			return;
		}
		self.is_awake = false;
		self.sleep_time = 0.0;
		self.linear_velocity_x = 0.0;
		self.linear_velocity_y = 0.0;
		self.linear_velocity_z = 0.0;
		self.angular_velocity_x = 0.0;
		self.angular_velocity_y = 0.0;
		self.angular_velocity_z = 0.0;
		self.force_x = 0.0;
		self.force_y = 0.0;
		self.force_z = 0.0;
		self.torque_x = 0.0;
		self.torque_y = 0.0;
		self.torque_z = 0.0;
	}

	//==============================================================================
	/// 깨우기. (잠든 시간을 지운다, 안에서도 쓴다)
	//==============================================================================
	pub(crate) fn wake(&mut self) {
		if self.body_type == BodyType3D::Static {
			return;
		}
		self.is_awake = true;
		self.sleep_time = 0.0;
	}

	//==============================================================================
	/// 잠들 수 있게 할지 설정. (끄면 깨운다)
	///
	/// # 인자
	/// - `enable_sleep`: 잠들 수 있게 할지.
	//==============================================================================
	pub fn set_sleep_enabled(&mut self, enable_sleep: bool) {
		self.enable_sleep = enable_sleep;
		if !enable_sleep {
			self.wake();
		}
	}

	//==============================================================================
	/// 잠들 수 있는지.
	///
	/// # 돌려줌
	/// 잠들 수 있으면 true.
	//==============================================================================
	pub fn is_sleep_enabled(&self) -> bool {
		self.enable_sleep
	}

	//==============================================================================
	/// 붙은 모양 아이디 목록 반환. (복사본, 붙인 차례)
	///
	/// # 돌려줌
	/// 모양 아이디 목록.
	//==============================================================================
	pub fn get_shape_ids(&self) -> Vec<ShapeId3D> {
		self.shape_id_list.clone()
	}

	//==============================================================================
	/// 몸 기준 점을 월드 점으로.
	///
	/// # 인자
	/// - `local_point`: 몸 기준 점.
	///
	/// # 돌려줌
	/// 월드 점.
	//==============================================================================
	pub fn get_world_point(&self, local_point: Vector3) -> Vector3 {
		let matrix = &self.matrix;
		Vector3::create(
			matrix[0] * local_point.x + matrix[1] * local_point.y + matrix[2] * local_point.z + self.position_x,
			matrix[3] * local_point.x + matrix[4] * local_point.y + matrix[5] * local_point.z + self.position_y,
			matrix[6] * local_point.x + matrix[7] * local_point.y + matrix[8] * local_point.z + self.position_z
		)
	}

	//==============================================================================
	/// 월드 점을 몸 기준 점으로.
	///
	/// # 인자
	/// - `world_point`: 월드 점.
	///
	/// # 돌려줌
	/// 몸 기준 점.
	//==============================================================================
	pub fn get_local_point(&self, world_point: Vector3) -> Vector3 {
		let matrix = &self.matrix;
		let offset_x = world_point.x - self.position_x;
		let offset_y = world_point.y - self.position_y;
		let offset_z = world_point.z - self.position_z;
		Vector3::create(
			matrix[0] * offset_x + matrix[3] * offset_y + matrix[6] * offset_z,
			matrix[1] * offset_x + matrix[4] * offset_y + matrix[7] * offset_z,
			matrix[2] * offset_x + matrix[5] * offset_y + matrix[8] * offset_z
		)
	}

	//==============================================================================
	/// 몸 기준 방향을 월드 방향으로.
	///
	/// # 인자
	/// - `local_vector`: 몸 기준 방향.
	///
	/// # 돌려줌
	/// 월드 방향.
	//==============================================================================
	pub fn get_world_vector(&self, local_vector: Vector3) -> Vector3 {
		let matrix = &self.matrix;
		Vector3::create(
			matrix[0] * local_vector.x + matrix[1] * local_vector.y + matrix[2] * local_vector.z,
			matrix[3] * local_vector.x + matrix[4] * local_vector.y + matrix[5] * local_vector.z,
			matrix[6] * local_vector.x + matrix[7] * local_vector.y + matrix[8] * local_vector.z
		)
	}

	//==============================================================================
	/// 월드 방향을 몸 기준 방향으로.
	///
	/// # 인자
	/// - `world_vector`: 월드 방향.
	///
	/// # 돌려줌
	/// 몸 기준 방향.
	//==============================================================================
	pub fn get_local_vector(&self, world_vector: Vector3) -> Vector3 {
		let matrix = &self.matrix;
		Vector3::create(
			matrix[0] * world_vector.x + matrix[3] * world_vector.y + matrix[6] * world_vector.z,
			matrix[1] * world_vector.x + matrix[4] * world_vector.y + matrix[7] * world_vector.z,
			matrix[2] * world_vector.x + matrix[5] * world_vector.y + matrix[8] * world_vector.z
		)
	}

	//==============================================================================
	/// 앞 걸음과 지금 걸음 사이의 원점 자리. (그리기 보간, alpha 는 PhysicsWorld3D.advance 가 돌려준 몫)
	///
	/// # 인자
	/// - `alpha`: 섞는 몫. (0 이면 앞 걸음, 1 이면 지금 걸음)
	///
	/// # 돌려줌
	/// 보간한 자리.
	//==============================================================================
	pub fn get_interpolated_position(&self, alpha: f64) -> Vector3 {
		Vector3::create(
			self.previous_position_x + alpha * (self.position_x - self.previous_position_x),
			self.previous_position_y + alpha * (self.position_y - self.previous_position_y),
			self.previous_position_z + alpha * (self.position_z - self.previous_position_z)
		)
	}

	//==============================================================================
	/// 앞 걸음과 지금 걸음 사이의 돌림. (짧은 쪽으로 섞어 길이를 맞춘다)
	///
	/// # 인자
	/// - `alpha`: 섞는 몫. (0 이면 앞 걸음, 1 이면 지금 걸음)
	///
	/// # 돌려줌
	/// 보간한 돌림.
	//==============================================================================
	pub fn get_interpolated_rotation(&self, alpha: f64) -> Quaternion {
		let alignment = self.previous_rotation_x * self.rotation_x + self.previous_rotation_y * self.rotation_y + self.previous_rotation_z * self.rotation_z + self.previous_rotation_w * self.rotation_w;
		let sign = if alignment < 0.0 { -1.0 } else { 1.0 };
		let x = self.previous_rotation_x + alpha * (sign * self.rotation_x - self.previous_rotation_x);
		let y = self.previous_rotation_y + alpha * (sign * self.rotation_y - self.previous_rotation_y);
		let z = self.previous_rotation_z + alpha * (sign * self.rotation_z - self.previous_rotation_z);
		let w = self.previous_rotation_w + alpha * (sign * self.rotation_w - self.previous_rotation_w);
		let length = (x * x + y * y + z * z + w * w).sqrt();
		Quaternion::create(x / length, y / length, z / length, w / length)
	}

	//==============================================================================
	/// 사용자 값 설정.
	///
	/// # 인자
	/// - `user_data`: 사용자 값.
	//==============================================================================
	pub fn set_user_data(&mut self, user_data: PhysicsUserData3D) {
		self.user_data = user_data;
	}

	//==============================================================================
	/// 사용자 값 반환.
	///
	/// # 돌려줌
	/// 사용자 값.
	//==============================================================================
	pub fn get_user_data(&self) -> &PhysicsUserData3D {
		&self.user_data
	}
}

//==============================================================================
/// 몸의 회전 행렬, 질량 중심, 월드 역관성을 지금 자리와 돌림에서 다시 셈.
//==============================================================================
pub(crate) fn update_body_transform(data: &mut Body3D) {
	write_rotation_matrix(data.rotation_x, data.rotation_y, data.rotation_z, data.rotation_w, &mut data.matrix, 0);
	let matrix = &data.matrix;
	data.center_x = matrix[0] * data.local_center_x + matrix[1] * data.local_center_y + matrix[2] * data.local_center_z + data.position_x;
	data.center_y = matrix[3] * data.local_center_x + matrix[4] * data.local_center_y + matrix[5] * data.local_center_z + data.position_y;
	data.center_z = matrix[6] * data.local_center_x + matrix[7] * data.local_center_y + matrix[8] * data.local_center_z + data.position_z;
	update_world_inertia(data);
}

//==============================================================================
/// 월드 역관성 셈하기. (축을 잠갔으면 풀린 축만 남긴 관성을 뒤집는다)
//==============================================================================
pub(crate) fn update_world_inertia(data: &mut Body3D) {
	let lock_bits = data.motion_locks & MotionLock3D::ROTATION;
	if lock_bits == 0 {
		rotate_symmetric(&data.matrix, 0, &data.local_inverse_inertia, &mut data.world_inverse_inertia, 0);
		return;
	}
	let target = &mut data.world_inverse_inertia;
	if lock_bits == MotionLock3D::ROTATION || data.local_inverse_inertia[0] == 0.0 {
		for index in 0..6 {
			target[index] = 0.0;
		}
		return;
	}
	let mut inertia = [0.0; 6];
	rotate_symmetric(&data.matrix, 0, &data.local_inertia, &mut inertia, 0);
	let is_locked_x = (lock_bits & MotionLock3D::ROTATION_X) != 0;
	let is_locked_y = (lock_bits & MotionLock3D::ROTATION_Y) != 0;
	let is_locked_z = (lock_bits & MotionLock3D::ROTATION_Z) != 0;
	if is_locked_x {
		inertia[0] = 1.0;
	}
	if is_locked_y {
		inertia[1] = 1.0;
	}
	if is_locked_z {
		inertia[2] = 1.0;
	}
	if is_locked_x || is_locked_y {
		inertia[3] = 0.0;
	}
	if is_locked_x || is_locked_z {
		inertia[4] = 0.0;
	}
	if is_locked_y || is_locked_z {
		inertia[5] = 0.0;
	}
	invert_symmetric(&inertia, target);
	if is_locked_x {
		target[0] = 0.0;
	}
	if is_locked_y {
		target[1] = 0.0;
	}
	if is_locked_z {
		target[2] = 0.0;
	}
}

//==============================================================================
/// 몸의 돌림을 길이를 맞춰 넣기. (길이가 0 이면 회전 없음)
//==============================================================================
pub(crate) fn set_body_rotation(data: &mut Body3D, x: f64, y: f64, z: f64, w: f64) {
	let length = (x * x + y * y + z * z + w * w).sqrt();
	if !(length > 0.0) || !is_usable_number(length) {
		data.rotation_x = 0.0;
		data.rotation_y = 0.0;
		data.rotation_z = 0.0;
		data.rotation_w = 1.0;
		return;
	}
	data.rotation_x = x / length;
	data.rotation_y = y / length;
	data.rotation_z = z / length;
	data.rotation_w = w / length;
}

//==============================================================================
/// 각 충격을 각속도로. (월드 역관성)
//==============================================================================
fn add_angular_impulse(data: &mut Body3D, impulse_x: f64, impulse_y: f64, impulse_z: f64) {
	let inverse = &data.world_inverse_inertia;
	data.angular_velocity_x += inverse[0] * impulse_x + inverse[3] * impulse_y + inverse[4] * impulse_z;
	data.angular_velocity_y += inverse[3] * impulse_x + inverse[1] * impulse_y + inverse[5] * impulse_z;
	data.angular_velocity_z += inverse[4] * impulse_x + inverse[5] * impulse_y + inverse[2] * impulse_z;
}

//==============================================================================
/// 잠근 축의 속도 지우기.
//==============================================================================
pub(crate) fn apply_motion_locks(data: &mut Body3D) {
	let locks = data.motion_locks;
	if locks == 0 {
		return;
	}
	if (locks & MotionLock3D::POSITION_X) != 0 {
		data.linear_velocity_x = 0.0;
	}
	if (locks & MotionLock3D::POSITION_Y) != 0 {
		data.linear_velocity_y = 0.0;
	}
	if (locks & MotionLock3D::POSITION_Z) != 0 {
		data.linear_velocity_z = 0.0;
	}
	if (locks & MotionLock3D::ROTATION_X) != 0 {
		data.angular_velocity_x = 0.0;
	}
	if (locks & MotionLock3D::ROTATION_Y) != 0 {
		data.angular_velocity_y = 0.0;
	}
	if (locks & MotionLock3D::ROTATION_Z) != 0 {
		data.angular_velocity_z = 0.0;
	}
}
