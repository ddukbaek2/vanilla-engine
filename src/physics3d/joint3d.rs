//==============================================================================
//! 3D 물리의 이음매. (거리, 공, 경첩, 미닫이, 고정, 바퀴, 모터, 마우스)
//! - 원본 src/physics3d/joint3d.js 와 같은 API, 같은 셈이다.
//! - 이음매마다 두 몸에 틀(닻과 돌림)을 하나씩 둔다. 두 틀이 겹친 것이 각도 0, 자리 0 이고, 도는 축과 옮겨 가는 축은 틀의 x 축이다. (유니티 이음매의 기본 축과 같다)
//!   정의의 set_world_frame 이 월드의 닻과 축에서 두 틀을 셈해 준다.
//! - 풀이는 하위 걸음마다 지금 자리에서 축을 다시 셈하는 부드러운 구속이다. 닻은 세 방향을 함께, 나머지는 한 줄씩 푼다. (Erin Catto, GDC 2011 Soft Constraints)
//==============================================================================
use super::body3d::{Body3D, MotionLock3D};
use super::physicsid3d::{BodyId3D, JointId3D};
use super::physicsmath3d::{choose_number, choose_usable_number, invert_symmetric, is_usable_number, write_rotation_matrix, PhysicsMath3D};
use super::physicsworld3d::PhysicsWorld3D;
use super::solver3d::{apply_solver_impulse, compute_axis_inertia, StepContext3D, BODY_DELTA, BODY_INVERSE_INERTIA, BODY_MATRIX, BODY_STRIDE};
use super::PhysicsUserData3D;
use crate::base::quaternion::Quaternion;
use crate::base::vector3::Vector3;
use crate::base::jsmath::{js_max, js_min};
use crate::physics3d::body3d::NO_INDEX;
use crate::base::physicsmath2d::PhysicsMath2D;
use crate::base::softness::{make_softness, Softness};

/// 푸는 때. (웜 스타트)
pub(crate) const JOINT_MODE_WARM_START: u8 = 0;
/// 풀기.
pub(crate) const JOINT_MODE_SOLVE: u8 = 1;
/// 이완.
pub(crate) const JOINT_MODE_RELAX: u8 = 2;
/// 셈 자리의 칸. (A 의 팔 3, A 의 세 축 9, B 의 팔 3, B 의 세 축 9, 두 닻 사이 3, 풀 줄 9, 줄의 유효 역질량에 더할 몫 1)
const WORK_ARM_A: usize = 0;
const WORK_AXIS_A: usize = 3;
const WORK_ARM_B: usize = 12;
const WORK_AXIS_B: usize = 15;
const WORK_SEPARATION: usize = 24;
const WORK_ROW: usize = 27;
const WORK_ROW_LOCK: usize = 36;
/// 마우스 이음매가 도는 것을 누그러뜨리는 진동수와 감쇠비. (목표 돌림 없이 속도만 줄인다)
const MOUSE_ANGULAR_HERTZ: f64 = 0.5;
const MOUSE_ANGULAR_DAMPING_RATIO: f64 = 0.1;

//==============================================================================
/// 이음매의 종류.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum JointType3D {
	/// 거리.
	Distance = 0,
	/// 공.
	Ball = 1,
	/// 경첩.
	Hinge = 2,
	/// 미닫이.
	Slider = 3,
	/// 고정.
	Weld = 4,
	/// 바퀴.
	Wheel = 5,
	/// 모터. (두 몸의 상대 속도와 상대 자리를 정한 힘 안에서 맞춘다)
	Motor = 6,
	/// 마우스. (몸의 한 점을 월드의 목표 자리로 부드럽게 끈다)
	Mouse = 7,
}

//==============================================================================
/// 거리 이음매 정의.
/// - 두 닻 사이를 정한 길이로 잇는다. 막대거나, enableSpring 이면 용수철이고 한도를 둘 수 있다.
///
/// # 예제
/// 천장에 막대로 매단 공
/// ```rust
/// use vanilla::Vector3;
/// use vanilla::physics3d::{BodyDefinition3D, BodyType3D, DistanceJointDefinition3D, PhysicsWorld3D, ShapeDefinition3D, Sphere3D, WorldDefinition3D};
///
/// let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
/// let ceiling_id = world.create_body(&BodyDefinition3D::new());
/// let mut ball_definition = BodyDefinition3D::new();
/// ball_definition.body_type = BodyType3D::Dynamic;
/// ball_definition.position = Vector3::create(0.0, -2.0, 0.0);
/// let ball_id = world.create_body(&ball_definition);
/// world.create_shape(ball_id, &ShapeDefinition3D::new(), Sphere3D::create(Vector3::zero(), 0.5));
/// let mut joint_definition = DistanceJointDefinition3D::new();
/// joint_definition.body_id_a = Some(ceiling_id);
/// joint_definition.body_id_b = Some(ball_id);
/// joint_definition.length = 2.0;
/// let joint_id = world.create_distance_joint(&joint_definition).expect("joint");
/// for _ in 0..60 {
/// 	world.step(1.0 / 60.0, 4);
/// }
/// assert_eq!(joint_id.get_index(), 0);
/// assert!(world[ball_id].get_position().y < -1.5);
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq)]
pub struct DistanceJointDefinition3D {
	/// 첫 몸.
	pub body_id_a: Option<BodyId3D>,
	/// 둘째 몸.
	pub body_id_b: Option<BodyId3D>,
	/// 첫 몸 기준 닻.
	pub local_anchor_a: Vector3,
	/// 둘째 몸 기준 닻.
	pub local_anchor_b: Vector3,
	/// 쉬는 길이. (기본 1)
	pub length: f64,
	/// 용수철로 할지. (기본 false이면 막대)
	pub enable_spring: bool,
	/// 용수철 진동수. (헤르츠, 기본 0)
	pub hertz: f64,
	/// 용수철 감쇠비. (기본 0)
	pub damping_ratio: f64,
	/// 길이 한도를 쓸지. (용수철일 때만, 기본 false)
	pub enable_limit: bool,
	/// 가장 짧은 길이.
	pub min_length: f64,
	/// 가장 긴 길이.
	pub max_length: f64,
	/// 두 몸끼리 부딪힐지. (기본 false)
	pub collide_connected: bool,
	/// 사용자 값.
	pub user_data: PhysicsUserData3D,
}

impl Default for DistanceJointDefinition3D {
	//==============================================================================
	/// 기본값. (new 와 같다)
	//==============================================================================
	fn default() -> DistanceJointDefinition3D {
		DistanceJointDefinition3D::new()
	}
}

impl DistanceJointDefinition3D {
	//==============================================================================
	/// 생성.
	///
	/// # 돌려줌
	/// 새 정의.
	//==============================================================================
	pub fn new() -> DistanceJointDefinition3D {
		DistanceJointDefinition3D {
			body_id_a: None,
			body_id_b: None,
			local_anchor_a: Vector3::zero(),
			local_anchor_b: Vector3::zero(),
			length: 1.0,
			enable_spring: false,
			hertz: 0.0,
			damping_ratio: 0.0,
			enable_limit: false,
			min_length: 0.0,
			max_length: f64::MAX,
			collide_connected: false,
			user_data: PhysicsUserData3D::default(),
		}
	}
}

//==============================================================================
/// 공 이음매 정의.
/// - 두 닻을 한 점에 묶고 어느 쪽으로든 돌게 한다. 어깨와 사슬에 쓴다. 원뿔 한도는 두 틀의 x 축 사이 각도, 비틀림 한도는 x 축 둘레 각도다.
///
/// # 예제
/// 천장에 점으로 매단 공
/// ```rust
/// use vanilla::Vector3;
/// use vanilla::physics3d::{BodyDefinition3D, BodyType3D, BallJointDefinition3D, PhysicsWorld3D, ShapeDefinition3D, Sphere3D, WorldDefinition3D};
///
/// let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
/// let ceiling_id = world.create_body(&BodyDefinition3D::new());
/// let mut ball_definition = BodyDefinition3D::new();
/// ball_definition.body_type = BodyType3D::Dynamic;
/// ball_definition.position = Vector3::create(0.0, -2.0, 0.0);
/// let ball_id = world.create_body(&ball_definition);
/// world.create_shape(ball_id, &ShapeDefinition3D::new(), Sphere3D::create(Vector3::zero(), 0.5));
/// let mut joint_definition = BallJointDefinition3D::new();
/// joint_definition.body_id_a = Some(ceiling_id);
/// joint_definition.body_id_b = Some(ball_id);
/// joint_definition.set_world_frame(&world, Vector3::zero(), Vector3::create(0.0, -1.0, 0.0), None);
/// let joint_id = world.create_ball_joint(&joint_definition).expect("joint");
/// for _ in 0..60 {
/// 	world.step(1.0 / 60.0, 4);
/// }
/// assert_eq!(joint_id.get_index(), 0);
/// assert!(world[ball_id].get_position().y < -1.5);
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq)]
pub struct BallJointDefinition3D {
	/// 첫 몸.
	pub body_id_a: Option<BodyId3D>,
	/// 둘째 몸.
	pub body_id_b: Option<BodyId3D>,
	/// 첫 몸 기준 닻.
	pub local_anchor_a: Vector3,
	/// 둘째 몸 기준 닻.
	pub local_anchor_b: Vector3,
	/// 첫 몸 기준 틀의 돌림.
	pub local_rotation_a: Quaternion,
	/// 둘째 몸 기준 틀의 돌림.
	pub local_rotation_b: Quaternion,
	/// 원뿔 한도를 쓸지. (기본 false)
	pub enable_cone_limit: bool,
	/// x 축이 벌어질 수 있는 가장 큰 각도. (라디안)
	pub cone_angle: f64,
	/// 비틀림 한도를 쓸지. (기본 false)
	pub enable_twist_limit: bool,
	/// 가장 작은 비틀림 각도. (라디안)
	pub lower_twist_angle: f64,
	/// 가장 큰 비틀림 각도. (라디안)
	pub upper_twist_angle: f64,
	/// 두 몸끼리 부딪힐지. (기본 false)
	pub collide_connected: bool,
	/// 사용자 값.
	pub user_data: PhysicsUserData3D,
}

impl Default for BallJointDefinition3D {
	//==============================================================================
	/// 기본값. (new 와 같다)
	//==============================================================================
	fn default() -> BallJointDefinition3D {
		BallJointDefinition3D::new()
	}
}

impl BallJointDefinition3D {
	//==============================================================================
	/// 생성.
	///
	/// # 돌려줌
	/// 새 정의.
	//==============================================================================
	pub fn new() -> BallJointDefinition3D {
		BallJointDefinition3D {
			body_id_a: None,
			body_id_b: None,
			local_anchor_a: Vector3::zero(),
			local_anchor_b: Vector3::zero(),
			local_rotation_a: Quaternion::identity(),
			local_rotation_b: Quaternion::identity(),
			enable_cone_limit: false,
			cone_angle: 0.0,
			enable_twist_limit: false,
			lower_twist_angle: 0.0,
			upper_twist_angle: 0.0,
			collide_connected: false,
			user_data: PhysicsUserData3D::default(),
		}
	}

	//==============================================================================
	/// 월드의 닻과 축에서 두 몸의 틀 셈하기. (body_id_a, body_id_b 를 먼저 넣는다, 지금 두 몸의 자리에서 각도와 자리가 0 이 된다)
	///
	/// # 인자
	/// - `world`: 두 몸이 든 월드.
	/// - `anchor`: 닻. (월드)
	/// - `axis`: 틀의 x 축. (월드)
	/// - `second_axis`: 각도 0 을 정하는 틀의 z 축. (월드, None 이면 알아서 고른다)
	//==============================================================================
	pub fn set_world_frame(&mut self, world: &PhysicsWorld3D, anchor: Vector3, axis: Vector3, second_axis: Option<Vector3>) {
		if let Some(frame) = compute_world_frame(world, self.body_id_a, self.body_id_b, anchor, axis, second_axis) {
			(self.local_anchor_a, self.local_anchor_b, self.local_rotation_a, self.local_rotation_b) = frame;
		}
	}
}

//==============================================================================
/// 경첩 이음매 정의.
/// - 두 닻을 한 점에 묶고 틀의 x 축으로만 돌게 한다. 문과 바퀴 축에 쓴다. 각도는 A 틀의 y 축에서 B 틀의 y 축까지다.
///
/// # 예제
/// z 축으로만 흔들리는 추
/// ```rust
/// use vanilla::Vector3;
/// use vanilla::physics3d::{BodyDefinition3D, BodyType3D, HingeJointDefinition3D, PhysicsWorld3D, ShapeDefinition3D, Sphere3D, WorldDefinition3D};
///
/// let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
/// let ceiling_id = world.create_body(&BodyDefinition3D::new());
/// let mut ball_definition = BodyDefinition3D::new();
/// ball_definition.body_type = BodyType3D::Dynamic;
/// ball_definition.position = Vector3::create(0.0, -2.0, 0.0);
/// let ball_id = world.create_body(&ball_definition);
/// world.create_shape(ball_id, &ShapeDefinition3D::new(), Sphere3D::create(Vector3::zero(), 0.5));
/// let mut joint_definition = HingeJointDefinition3D::new();
/// joint_definition.body_id_a = Some(ceiling_id);
/// joint_definition.body_id_b = Some(ball_id);
/// joint_definition.set_world_frame(&world, Vector3::zero(), Vector3::create(0.0, 0.0, 1.0), None);
/// joint_definition.enable_limit = true;
/// joint_definition.lower_angle = -0.5;
/// joint_definition.upper_angle = 0.5;
/// let joint_id = world.create_hinge_joint(&joint_definition).expect("joint");
/// for _ in 0..60 {
/// 	world.step(1.0 / 60.0, 4);
/// }
/// assert_eq!(joint_id.get_index(), 0);
/// assert!(world[ball_id].get_position().y < -1.5);
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq)]
pub struct HingeJointDefinition3D {
	/// 첫 몸.
	pub body_id_a: Option<BodyId3D>,
	/// 둘째 몸.
	pub body_id_b: Option<BodyId3D>,
	/// 첫 몸 기준 닻.
	pub local_anchor_a: Vector3,
	/// 둘째 몸 기준 닻.
	pub local_anchor_b: Vector3,
	/// 첫 몸 기준 틀의 돌림.
	pub local_rotation_a: Quaternion,
	/// 둘째 몸 기준 틀의 돌림.
	pub local_rotation_b: Quaternion,
	/// 용수철을 쓸지. (기본 false)
	pub enable_spring: bool,
	/// 용수철 진동수. (헤르츠, 기본 0)
	pub hertz: f64,
	/// 용수철 감쇠비. (기본 0)
	pub damping_ratio: f64,
	/// 용수철이 끄는 각도. (라디안, 기본 0)
	pub target_angle: f64,
	/// 모터를 쓸지. (기본 false)
	pub enable_motor: bool,
	/// 모터의 가장 큰 돌림힘.
	pub max_motor_torque: f64,
	/// 모터 각속도. (초당 라디안)
	pub motor_speed: f64,
	/// 각도 한도를 쓸지. (기본 false)
	pub enable_limit: bool,
	/// 가장 작은 각도. (라디안, -파이 이상)
	pub lower_angle: f64,
	/// 가장 큰 각도. (라디안, 파이 이하)
	pub upper_angle: f64,
	/// 두 몸끼리 부딪힐지. (기본 false)
	pub collide_connected: bool,
	/// 사용자 값.
	pub user_data: PhysicsUserData3D,
}

impl Default for HingeJointDefinition3D {
	//==============================================================================
	/// 기본값. (new 와 같다)
	//==============================================================================
	fn default() -> HingeJointDefinition3D {
		HingeJointDefinition3D::new()
	}
}

impl HingeJointDefinition3D {
	//==============================================================================
	/// 생성.
	///
	/// # 돌려줌
	/// 새 정의.
	//==============================================================================
	pub fn new() -> HingeJointDefinition3D {
		HingeJointDefinition3D {
			body_id_a: None,
			body_id_b: None,
			local_anchor_a: Vector3::zero(),
			local_anchor_b: Vector3::zero(),
			local_rotation_a: Quaternion::identity(),
			local_rotation_b: Quaternion::identity(),
			enable_spring: false,
			hertz: 0.0,
			damping_ratio: 0.0,
			target_angle: 0.0,
			enable_motor: false,
			max_motor_torque: 0.0,
			motor_speed: 0.0,
			enable_limit: false,
			lower_angle: 0.0,
			upper_angle: 0.0,
			collide_connected: false,
			user_data: PhysicsUserData3D::default(),
		}
	}

	//==============================================================================
	/// 월드의 닻과 축에서 두 몸의 틀 셈하기. (body_id_a, body_id_b 를 먼저 넣는다, 지금 두 몸의 자리에서 각도와 자리가 0 이 된다)
	///
	/// # 인자
	/// - `world`: 두 몸이 든 월드.
	/// - `anchor`: 닻. (월드)
	/// - `axis`: 틀의 x 축. (월드)
	/// - `second_axis`: 각도 0 을 정하는 틀의 z 축. (월드, None 이면 알아서 고른다)
	//==============================================================================
	pub fn set_world_frame(&mut self, world: &PhysicsWorld3D, anchor: Vector3, axis: Vector3, second_axis: Option<Vector3>) {
		if let Some(frame) = compute_world_frame(world, self.body_id_a, self.body_id_b, anchor, axis, second_axis) {
			(self.local_anchor_a, self.local_anchor_b, self.local_rotation_a, self.local_rotation_b) = frame;
		}
	}
}

//==============================================================================
/// 미닫이 이음매 정의.
/// - 돌지 못하게 묶고 A 틀의 x 축으로만 옮겨 가게 한다. 서랍과 승강기에 쓴다.
///
/// # 예제
/// 아래로만 미끄러지는 추
/// ```rust
/// use vanilla::Vector3;
/// use vanilla::physics3d::{BodyDefinition3D, BodyType3D, SliderJointDefinition3D, PhysicsWorld3D, ShapeDefinition3D, Sphere3D, WorldDefinition3D};
///
/// let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
/// let ceiling_id = world.create_body(&BodyDefinition3D::new());
/// let mut ball_definition = BodyDefinition3D::new();
/// ball_definition.body_type = BodyType3D::Dynamic;
/// ball_definition.position = Vector3::create(0.0, -2.0, 0.0);
/// let ball_id = world.create_body(&ball_definition);
/// world.create_shape(ball_id, &ShapeDefinition3D::new(), Sphere3D::create(Vector3::zero(), 0.5));
/// let mut joint_definition = SliderJointDefinition3D::new();
/// joint_definition.body_id_a = Some(ceiling_id);
/// joint_definition.body_id_b = Some(ball_id);
/// joint_definition.set_world_frame(&world, Vector3::create(0.0, -2.0, 0.0), Vector3::create(0.0, -1.0, 0.0), None);
/// joint_definition.enable_limit = true;
/// joint_definition.upper_translation = 1.0;
/// let joint_id = world.create_slider_joint(&joint_definition).expect("joint");
/// for _ in 0..60 {
/// 	world.step(1.0 / 60.0, 4);
/// }
/// assert_eq!(joint_id.get_index(), 0);
/// assert!(world[ball_id].get_position().y < -1.5);
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq)]
pub struct SliderJointDefinition3D {
	/// 첫 몸.
	pub body_id_a: Option<BodyId3D>,
	/// 둘째 몸.
	pub body_id_b: Option<BodyId3D>,
	/// 첫 몸 기준 닻.
	pub local_anchor_a: Vector3,
	/// 둘째 몸 기준 닻.
	pub local_anchor_b: Vector3,
	/// 첫 몸 기준 틀의 돌림.
	pub local_rotation_a: Quaternion,
	/// 둘째 몸 기준 틀의 돌림.
	pub local_rotation_b: Quaternion,
	/// 용수철을 쓸지. (기본 false)
	pub enable_spring: bool,
	/// 용수철 진동수. (헤르츠, 기본 0)
	pub hertz: f64,
	/// 용수철 감쇠비. (기본 0)
	pub damping_ratio: f64,
	/// 용수철이 끄는 자리. (기본 0)
	pub target_translation: f64,
	/// 모터를 쓸지. (기본 false)
	pub enable_motor: bool,
	/// 모터의 가장 큰 힘.
	pub max_motor_force: f64,
	/// 모터 속력. (초당 길이)
	pub motor_speed: f64,
	/// 자리 한도를 쓸지. (기본 false)
	pub enable_limit: bool,
	/// 가장 작은 자리.
	pub lower_translation: f64,
	/// 가장 큰 자리.
	pub upper_translation: f64,
	/// 두 몸끼리 부딪힐지. (기본 false)
	pub collide_connected: bool,
	/// 사용자 값.
	pub user_data: PhysicsUserData3D,
}

impl Default for SliderJointDefinition3D {
	//==============================================================================
	/// 기본값. (new 와 같다)
	//==============================================================================
	fn default() -> SliderJointDefinition3D {
		SliderJointDefinition3D::new()
	}
}

impl SliderJointDefinition3D {
	//==============================================================================
	/// 생성.
	///
	/// # 돌려줌
	/// 새 정의.
	//==============================================================================
	pub fn new() -> SliderJointDefinition3D {
		SliderJointDefinition3D {
			body_id_a: None,
			body_id_b: None,
			local_anchor_a: Vector3::zero(),
			local_anchor_b: Vector3::zero(),
			local_rotation_a: Quaternion::identity(),
			local_rotation_b: Quaternion::identity(),
			enable_spring: false,
			hertz: 0.0,
			damping_ratio: 0.0,
			target_translation: 0.0,
			enable_motor: false,
			max_motor_force: 0.0,
			motor_speed: 0.0,
			enable_limit: false,
			lower_translation: 0.0,
			upper_translation: 0.0,
			collide_connected: false,
			user_data: PhysicsUserData3D::default(),
		}
	}

	//==============================================================================
	/// 월드의 닻과 축에서 두 몸의 틀 셈하기. (body_id_a, body_id_b 를 먼저 넣는다, 지금 두 몸의 자리에서 각도와 자리가 0 이 된다)
	///
	/// # 인자
	/// - `world`: 두 몸이 든 월드.
	/// - `anchor`: 닻. (월드)
	/// - `axis`: 틀의 x 축. (월드)
	/// - `second_axis`: 각도 0 을 정하는 틀의 z 축. (월드, None 이면 알아서 고른다)
	//==============================================================================
	pub fn set_world_frame(&mut self, world: &PhysicsWorld3D, anchor: Vector3, axis: Vector3, second_axis: Option<Vector3>) {
		if let Some(frame) = compute_world_frame(world, self.body_id_a, self.body_id_b, anchor, axis, second_axis) {
			(self.local_anchor_a, self.local_anchor_b, self.local_rotation_a, self.local_rotation_b) = frame;
		}
	}
}

//==============================================================================
/// 고정 이음매 정의.
/// - 두 몸을 자리와 돌림까지 붙인다. 진동수를 주면 용수철처럼 휜다.
///
/// # 예제
/// 천장에 붙인 공
/// ```rust
/// use vanilla::Vector3;
/// use vanilla::physics3d::{BodyDefinition3D, BodyType3D, WeldJointDefinition3D, PhysicsWorld3D, ShapeDefinition3D, Sphere3D, WorldDefinition3D};
///
/// let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
/// let ceiling_id = world.create_body(&BodyDefinition3D::new());
/// let mut ball_definition = BodyDefinition3D::new();
/// ball_definition.body_type = BodyType3D::Dynamic;
/// ball_definition.position = Vector3::create(0.0, -2.0, 0.0);
/// let ball_id = world.create_body(&ball_definition);
/// world.create_shape(ball_id, &ShapeDefinition3D::new(), Sphere3D::create(Vector3::zero(), 0.5));
/// let mut joint_definition = WeldJointDefinition3D::new();
/// joint_definition.body_id_a = Some(ceiling_id);
/// joint_definition.body_id_b = Some(ball_id);
/// joint_definition.set_world_frame(&world, Vector3::create(0.0, -1.0, 0.0), Vector3::create(1.0, 0.0, 0.0), None);
/// let joint_id = world.create_weld_joint(&joint_definition).expect("joint");
/// for _ in 0..60 {
/// 	world.step(1.0 / 60.0, 4);
/// }
/// assert_eq!(joint_id.get_index(), 0);
/// assert!(world[ball_id].get_position().y < -1.5);
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq)]
pub struct WeldJointDefinition3D {
	/// 첫 몸.
	pub body_id_a: Option<BodyId3D>,
	/// 둘째 몸.
	pub body_id_b: Option<BodyId3D>,
	/// 첫 몸 기준 닻.
	pub local_anchor_a: Vector3,
	/// 둘째 몸 기준 닻.
	pub local_anchor_b: Vector3,
	/// 첫 몸 기준 틀의 돌림.
	pub local_rotation_a: Quaternion,
	/// 둘째 몸 기준 틀의 돌림.
	pub local_rotation_b: Quaternion,
	/// 자리 용수철 진동수. (0 이면 단단함)
	pub linear_hertz: f64,
	/// 자리 용수철 감쇠비.
	pub linear_damping_ratio: f64,
	/// 돌림 용수철 진동수. (0 이면 단단함)
	pub angular_hertz: f64,
	/// 돌림 용수철 감쇠비.
	pub angular_damping_ratio: f64,
	/// 두 몸끼리 부딪힐지. (기본 false)
	pub collide_connected: bool,
	/// 사용자 값.
	pub user_data: PhysicsUserData3D,
}

impl Default for WeldJointDefinition3D {
	//==============================================================================
	/// 기본값. (new 와 같다)
	//==============================================================================
	fn default() -> WeldJointDefinition3D {
		WeldJointDefinition3D::new()
	}
}

impl WeldJointDefinition3D {
	//==============================================================================
	/// 생성.
	///
	/// # 돌려줌
	/// 새 정의.
	//==============================================================================
	pub fn new() -> WeldJointDefinition3D {
		WeldJointDefinition3D {
			body_id_a: None,
			body_id_b: None,
			local_anchor_a: Vector3::zero(),
			local_anchor_b: Vector3::zero(),
			local_rotation_a: Quaternion::identity(),
			local_rotation_b: Quaternion::identity(),
			linear_hertz: 0.0,
			linear_damping_ratio: 0.0,
			angular_hertz: 0.0,
			angular_damping_ratio: 0.0,
			collide_connected: false,
			user_data: PhysicsUserData3D::default(),
		}
	}

	//==============================================================================
	/// 월드의 닻과 축에서 두 몸의 틀 셈하기. (body_id_a, body_id_b 를 먼저 넣는다, 지금 두 몸의 자리에서 각도와 자리가 0 이 된다)
	///
	/// # 인자
	/// - `world`: 두 몸이 든 월드.
	/// - `anchor`: 닻. (월드)
	/// - `axis`: 틀의 x 축. (월드)
	/// - `second_axis`: 각도 0 을 정하는 틀의 z 축. (월드, None 이면 알아서 고른다)
	//==============================================================================
	pub fn set_world_frame(&mut self, world: &PhysicsWorld3D, anchor: Vector3, axis: Vector3, second_axis: Option<Vector3>) {
		if let Some(frame) = compute_world_frame(world, self.body_id_a, self.body_id_b, anchor, axis, second_axis) {
			(self.local_anchor_a, self.local_anchor_b, self.local_rotation_a, self.local_rotation_b) = frame;
		}
	}
}

//==============================================================================
/// 바퀴 이음매 정의.
/// - 바퀴(B)가 차체(A) 틀의 x 축으로 오르내리고, 그 축 둘레로 꺾이고, B 틀의 z 축으로 구른다.
///
/// # 예제
/// 위아래로 받치고 z 축으로 구르는 바퀴
/// ```rust
/// use vanilla::Vector3;
/// use vanilla::physics3d::{BodyDefinition3D, BodyType3D, WheelJointDefinition3D, PhysicsWorld3D, ShapeDefinition3D, Sphere3D, WorldDefinition3D};
///
/// let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
/// let ceiling_id = world.create_body(&BodyDefinition3D::new());
/// let mut ball_definition = BodyDefinition3D::new();
/// ball_definition.body_type = BodyType3D::Dynamic;
/// ball_definition.position = Vector3::create(0.0, -2.0, 0.0);
/// let ball_id = world.create_body(&ball_definition);
/// world.create_shape(ball_id, &ShapeDefinition3D::new(), Sphere3D::create(Vector3::zero(), 0.5));
/// let mut joint_definition = WheelJointDefinition3D::new();
/// joint_definition.body_id_a = Some(ceiling_id);
/// joint_definition.body_id_b = Some(ball_id);
/// joint_definition.set_world_frame(&world, Vector3::create(0.0, -2.0, 0.0), Vector3::create(0.0, 1.0, 0.0), Some(Vector3::create(0.0, 0.0, 1.0)));
/// joint_definition.hertz = 4.0;
/// joint_definition.enable_motor = true;
/// joint_definition.max_motor_torque = 10.0;
/// joint_definition.motor_speed = 5.0;
/// let joint_id = world.create_wheel_joint(&joint_definition).expect("joint");
/// for _ in 0..60 {
/// 	world.step(1.0 / 60.0, 4);
/// }
/// assert_eq!(joint_id.get_index(), 0);
/// assert!(world[ball_id].get_position().y < -1.5);
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq)]
pub struct WheelJointDefinition3D {
	/// 첫 몸.
	pub body_id_a: Option<BodyId3D>,
	/// 둘째 몸.
	pub body_id_b: Option<BodyId3D>,
	/// 첫 몸 기준 닻.
	pub local_anchor_a: Vector3,
	/// 둘째 몸 기준 닻.
	pub local_anchor_b: Vector3,
	/// 첫 몸 기준 틀의 돌림.
	pub local_rotation_a: Quaternion,
	/// 둘째 몸 기준 틀의 돌림.
	pub local_rotation_b: Quaternion,
	/// 오르내림 용수철을 쓸지. (기본 true)
	pub enable_spring: bool,
	/// 용수철 진동수. (기본 1)
	pub hertz: f64,
	/// 용수철 감쇠비. (기본 0.7)
	pub damping_ratio: f64,
	/// 오르내림 한도를 쓸지. (기본 false)
	pub enable_limit: bool,
	/// 가장 작은 오르내림 자리.
	pub lower_translation: f64,
	/// 가장 큰 오르내림 자리.
	pub upper_translation: f64,
	/// 구르는 모터를 쓸지. (기본 false)
	pub enable_motor: bool,
	/// 모터의 가장 큰 돌림힘.
	pub max_motor_torque: f64,
	/// 모터 각속도. (초당 라디안)
	pub motor_speed: f64,
	/// 꺾을 각도. (라디안, 기본 0)
	pub steering_angle: f64,
	/// 꺾임 용수철 진동수. (0 이면 단단하게 맞춘다)
	pub steering_hertz: f64,
	/// 꺾임 용수철 감쇠비. (기본 1)
	pub steering_damping_ratio: f64,
	/// 두 몸끼리 부딪힐지. (기본 false)
	pub collide_connected: bool,
	/// 사용자 값.
	pub user_data: PhysicsUserData3D,
}

impl Default for WheelJointDefinition3D {
	//==============================================================================
	/// 기본값. (new 와 같다)
	//==============================================================================
	fn default() -> WheelJointDefinition3D {
		WheelJointDefinition3D::new()
	}
}

impl WheelJointDefinition3D {
	//==============================================================================
	/// 생성.
	///
	/// # 돌려줌
	/// 새 정의.
	//==============================================================================
	pub fn new() -> WheelJointDefinition3D {
		WheelJointDefinition3D {
			body_id_a: None,
			body_id_b: None,
			local_anchor_a: Vector3::zero(),
			local_anchor_b: Vector3::zero(),
			local_rotation_a: Quaternion::identity(),
			local_rotation_b: Quaternion::identity(),
			enable_spring: true,
			hertz: 1.0,
			damping_ratio: 0.7,
			enable_limit: false,
			lower_translation: 0.0,
			upper_translation: 0.0,
			enable_motor: false,
			max_motor_torque: 0.0,
			motor_speed: 0.0,
			steering_angle: 0.0,
			steering_hertz: 0.0,
			steering_damping_ratio: 1.0,
			collide_connected: false,
			user_data: PhysicsUserData3D::default(),
		}
	}

	//==============================================================================
	/// 월드의 닻과 축에서 두 몸의 틀 셈하기. (body_id_a, body_id_b 를 먼저 넣는다, 지금 두 몸의 자리에서 각도와 자리가 0 이 된다)
	///
	/// # 인자
	/// - `world`: 두 몸이 든 월드.
	/// - `anchor`: 닻. (월드)
	/// - `axis`: 오르내리고 꺾이는 축. (월드)
	/// - `second_axis`: 구르는 축. (월드, None 이면 알아서 고른다)
	//==============================================================================
	pub fn set_world_frame(&mut self, world: &PhysicsWorld3D, anchor: Vector3, axis: Vector3, second_axis: Option<Vector3>) {
		if let Some(frame) = compute_world_frame(world, self.body_id_a, self.body_id_b, anchor, axis, second_axis) {
			(self.local_anchor_a, self.local_anchor_b, self.local_rotation_a, self.local_rotation_b) = frame;
		}
	}
}

//==============================================================================
/// 모터 이음매 정의.
/// - A 에 대한 B 의 상대 속도(linear_velocity, angular_velocity)와 상대 자리, 돌림(용수철)을 정한 힘 안에서 맞춘다. 힘이 모자라면 밀린다.
/// - 속도 쪽은 max_motor_force, max_motor_torque 가 0 보다 클 때, 용수철 쪽은 linear_hertz, angular_hertz 가 0 보다 클 때 든다. 둘을 같이 쓸 수 있다.
/// - 용수철만 켜면 A 를 따라다니는 몸이 된다. 손에 든 물건처럼 돌림까지 따라가게 하려면 A 를 운동학 몸으로 두고 옮긴다.
///
/// # 예제
/// 손을 따라다니는 상자
/// ```rust
/// use vanilla::Vector3;
/// use vanilla::physics3d::{BodyDefinition3D, BodyType3D, Box3D, MotorJointDefinition3D, PhysicsWorld3D, ShapeDefinition3D, WorldDefinition3D};
///
/// let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
/// let mut hand_definition = BodyDefinition3D::new();
/// hand_definition.body_type = BodyType3D::Kinematic;
/// hand_definition.position = Vector3::create(0.0, 2.0, 0.0);
/// let hand_id = world.create_body(&hand_definition);
/// let mut box_definition = BodyDefinition3D::new();
/// box_definition.body_type = BodyType3D::Dynamic;
/// box_definition.position = Vector3::create(1.0, 0.0, 0.0);
/// let box_id = world.create_body(&box_definition);
/// world.create_shape(box_id, &ShapeDefinition3D::new(), Box3D::make_box(0.2, 0.2, 0.2));
/// let mut joint_definition = MotorJointDefinition3D::new();
/// joint_definition.body_id_a = Some(hand_id);
/// joint_definition.body_id_b = Some(box_id);
/// joint_definition.linear_hertz = 6.0;
/// joint_definition.angular_hertz = 6.0;
/// world.create_motor_joint(&joint_definition);
/// for _ in 0..120 {
/// 	world.step(1.0 / 60.0, 4);
/// }
/// let position = world[box_id].get_position();
/// assert!(position.x.abs() < 0.01 && (position.y - 2.0).abs() < 0.05);
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq)]
pub struct MotorJointDefinition3D {
	/// 첫 몸. (기준)
	pub body_id_a: Option<BodyId3D>,
	/// 둘째 몸. (움직일 몸)
	pub body_id_b: Option<BodyId3D>,
	/// 첫 몸 기준 닻. (용수철이 끄는 자리)
	pub local_anchor_a: Vector3,
	/// 둘째 몸 기준 닻. (힘을 받는 자리)
	pub local_anchor_b: Vector3,
	/// 첫 몸 기준 틀의 돌림. (용수철이 두 틀을 겹친다)
	pub local_rotation_a: Quaternion,
	/// 둘째 몸 기준 틀의 돌림.
	pub local_rotation_b: Quaternion,
	/// A 에 대한 B 의 속도. (월드 방향, A 가 돌면 A 의 그 자리가 움직이는 속도에서 잰다)
	pub linear_velocity: Vector3,
	/// 속도를 맞추는 가장 큰 힘. (0 이면 맞추지 않음)
	pub max_motor_force: f64,
	/// A 에 대한 B 의 각속도. (월드 방향, 초당 라디안)
	pub angular_velocity: Vector3,
	/// 각속도를 맞추는 가장 큰 돌림힘. (0 이면 맞추지 않음)
	pub max_motor_torque: f64,
	/// 자리 용수철 진동수. (0 이면 용수철 없음)
	pub linear_hertz: f64,
	/// 자리 용수철 감쇠비.
	pub linear_damping_ratio: f64,
	/// 자리 용수철의 가장 큰 힘. (기본은 끝없음)
	pub max_spring_force: f64,
	/// 돌림 용수철 진동수. (0 이면 용수철 없음)
	pub angular_hertz: f64,
	/// 돌림 용수철 감쇠비.
	pub angular_damping_ratio: f64,
	/// 돌림 용수철의 가장 큰 돌림힘. (기본은 끝없음)
	pub max_spring_torque: f64,
	/// 두 몸끼리 부딪힐지. (기본 false)
	pub collide_connected: bool,
	/// 사용자 값.
	pub user_data: PhysicsUserData3D,
}

impl Default for MotorJointDefinition3D {
	//==============================================================================
	/// 기본값. (new 와 같다)
	//==============================================================================
	fn default() -> MotorJointDefinition3D {
		MotorJointDefinition3D::new()
	}
}

impl MotorJointDefinition3D {
	//==============================================================================
	/// 생성.
	///
	/// # 돌려줌
	/// 새 정의.
	//==============================================================================
	pub fn new() -> MotorJointDefinition3D {
		MotorJointDefinition3D {
			body_id_a: None,
			body_id_b: None,
			local_anchor_a: Vector3::zero(),
			local_anchor_b: Vector3::zero(),
			local_rotation_a: Quaternion::identity(),
			local_rotation_b: Quaternion::identity(),
			linear_velocity: Vector3::zero(),
			max_motor_force: 0.0,
			angular_velocity: Vector3::zero(),
			max_motor_torque: 0.0,
			linear_hertz: 0.0,
			linear_damping_ratio: 1.0,
			max_spring_force: f64::INFINITY,
			angular_hertz: 0.0,
			angular_damping_ratio: 1.0,
			max_spring_torque: f64::INFINITY,
			collide_connected: false,
			user_data: PhysicsUserData3D::default(),
		}
	}

	//==============================================================================
	/// 월드의 닻에서 두 몸의 틀 셈하기. (body_id_a, body_id_b 를 먼저 넣는다, 용수철이 지금 두 몸의 자리와 돌림을 지키게 된다)
	///
	/// # 인자
	/// - `world`: 두 몸이 든 월드.
	/// - `anchor`: 닻. (월드)
	//==============================================================================
	pub fn set_world_frame(&mut self, world: &PhysicsWorld3D, anchor: Vector3) {
		if let Some(frame) = compute_world_frame(world, self.body_id_a, self.body_id_b, anchor, Vector3::create(1.0, 0.0, 0.0), None) {
			(self.local_anchor_a, self.local_anchor_b, self.local_rotation_a, self.local_rotation_b) = frame;
		}
	}
}

//==============================================================================
/// 마우스 이음매 정의.
/// - B 의 닻을 월드의 목표 자리(target)로 용수철처럼 끈다. 마우스나 손가락으로 몸을 집어 옮길 때 쓴다. 순간 이동이 아니라 힘이라 벽에 걸리고 남을 민다.
/// - 잡을 때 set_world_frame 으로 잡은 자리를 정하고, 끄는 동안 Joint3D::set_target 으로 목표를 옮기고, 놓을 때 destroy_joint 로 없앤다.
/// - A 는 힘을 받지 않는다. 움직이지 않는 몸(땅)을 준다.
///
/// # 예제
/// 상자를 집어 옮기기
/// ```rust
/// use vanilla::Vector3;
/// use vanilla::physics3d::{BodyDefinition3D, BodyType3D, Box3D, MouseJointDefinition3D, PhysicsWorld3D, ShapeDefinition3D, WorldDefinition3D};
///
/// let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
/// let ground_id = world.create_body(&BodyDefinition3D::new());
/// let mut box_definition = BodyDefinition3D::new();
/// box_definition.body_type = BodyType3D::Dynamic;
/// let box_id = world.create_body(&box_definition);
/// world.create_shape(box_id, &ShapeDefinition3D::new(), Box3D::make_box(0.5, 0.5, 0.5));
/// let mut joint_definition = MouseJointDefinition3D::new();
/// joint_definition.body_id_a = Some(ground_id);
/// joint_definition.body_id_b = Some(box_id);
/// joint_definition.set_world_frame(&world, Vector3::zero());
/// let joint_id = world.create_mouse_joint(&joint_definition).expect("joint");
/// world.get_joint_mut(joint_id).expect("joint").set_target(Vector3::create(3.0, 2.0, 0.0));
/// for _ in 0..120 {
/// 	world.step(1.0 / 60.0, 4);
/// }
/// assert!((world[box_id].get_position().x - 3.0).abs() < 0.05);
/// world.destroy_joint(joint_id);
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq)]
pub struct MouseJointDefinition3D {
	/// 첫 몸. (움직이지 않는 몸, 힘을 받지 않는다)
	pub body_id_a: Option<BodyId3D>,
	/// 둘째 몸. (끌 몸)
	pub body_id_b: Option<BodyId3D>,
	/// 둘째 몸 기준 닻. (잡은 자리)
	pub local_anchor_b: Vector3,
	/// 목표 자리. (월드)
	pub target: Vector3,
	/// 용수철 진동수. (기본 4, 클수록 바짝 따라온다, 0 이면 끌지 않음)
	pub hertz: f64,
	/// 용수철 감쇠비. (기본 1)
	pub damping_ratio: f64,
	/// 가장 큰 힘. (기본은 끝없음, 무거운 몸을 못 들게 하려면 정한다)
	pub max_force: f64,
	/// 두 몸끼리 부딪힐지. (기본 true)
	pub collide_connected: bool,
	/// 사용자 값.
	pub user_data: PhysicsUserData3D,
}

impl Default for MouseJointDefinition3D {
	//==============================================================================
	/// 기본값. (new 와 같다)
	//==============================================================================
	fn default() -> MouseJointDefinition3D {
		MouseJointDefinition3D::new()
	}
}

impl MouseJointDefinition3D {
	//==============================================================================
	/// 생성.
	///
	/// # 돌려줌
	/// 새 정의.
	//==============================================================================
	pub fn new() -> MouseJointDefinition3D {
		MouseJointDefinition3D {
			body_id_a: None,
			body_id_b: None,
			local_anchor_b: Vector3::zero(),
			target: Vector3::zero(),
			hertz: 4.0,
			damping_ratio: 1.0,
			max_force: f64::INFINITY,
			collide_connected: true,
			user_data: PhysicsUserData3D::default(),
		}
	}

	//==============================================================================
	/// 월드의 잡은 자리에서 닻과 목표 정하기. (body_id_b 를 먼저 넣는다)
	///
	/// # 인자
	/// - `world`: 몸이 든 월드.
	/// - `anchor`: 잡은 자리. (월드)
	//==============================================================================
	pub fn set_world_frame(&mut self, world: &PhysicsWorld3D, anchor: Vector3) {
		if let Some(body_b) = self.body_id_b.and_then(|body_id| world.get_body(body_id)) {
			self.local_anchor_b = body_b.get_local_point(anchor);
			self.target = anchor;
		}
	}
}

//==============================================================================
/// 월드의 닻과 축으로 두 몸의 틀 셈하기. (첫 몸 기준 닻, 둘째 몸 기준 닻, 첫 몸 기준 돌림, 둘째 몸 기준 돌림, 몸이 없으면 None)
//==============================================================================
fn compute_world_frame(world: &PhysicsWorld3D, body_id_a: Option<BodyId3D>, body_id_b: Option<BodyId3D>, anchor: Vector3, axis: Vector3, second_axis: Option<Vector3>) -> Option<(Vector3, Vector3, Quaternion, Quaternion)> {
	let body_a = world.get_body(body_id_a?)?;
	let body_b = world.get_body(body_id_b?)?;
	let frame_rotation = PhysicsMath3D::compute_frame_rotation(axis, second_axis);
	Some((
		body_a.get_local_point(anchor),
		body_b.get_local_point(anchor),
		PhysicsMath3D::compute_relative_rotation(body_a.get_rotation(), frame_rotation),
		PhysicsMath3D::compute_relative_rotation(body_b.get_rotation(), frame_rotation),
	))
}

//==============================================================================
/// 이음매. (두 몸을 잇는 구속 하나)
/// - PhysicsWorld3D 의 create_distance_joint, create_hinge_joint 같은 함수로 만들고 get_joint(joint_id) 로 얻는다.
/// - 값을 바꾸면 다음 걸음에 두 몸이 깬다.
///
/// # 예제
/// 도는 문의 모터 바꾸기
/// ```rust
/// use vanilla::Vector3;
/// use vanilla::physics3d::{BodyDefinition3D, BodyType3D, HingeJointDefinition3D, PhysicsWorld3D, ShapeDefinition3D, Sphere3D, WorldDefinition3D};
///
/// let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
/// let ceiling_id = world.create_body(&BodyDefinition3D::new());
/// let mut ball_definition = BodyDefinition3D::new();
/// ball_definition.body_type = BodyType3D::Dynamic;
/// ball_definition.position = Vector3::create(0.0, -2.0, 0.0);
/// let ball_id = world.create_body(&ball_definition);
/// world.create_shape(ball_id, &ShapeDefinition3D::new(), Sphere3D::create(Vector3::zero(), 0.5));
/// let mut joint_definition = HingeJointDefinition3D::new();
/// joint_definition.body_id_a = Some(ceiling_id);
/// joint_definition.body_id_b = Some(ball_id);
/// joint_definition.set_world_frame(&world, Vector3::create(0.0, -2.0, 0.0), Vector3::create(0.0, 1.0, 0.0), None);
/// let joint_id = world.create_hinge_joint(&joint_definition).expect("joint");
/// let joint = world.get_joint_mut(joint_id).expect("joint");
/// joint.set_motor_enabled(true);
/// joint.set_max_motor_torque(100.0);
/// joint.set_motor_speed(2.0);
/// world.step(1.0 / 60.0, 4);
/// assert!((world[ball_id].get_angular_velocity().y - 2.0).abs() < 1e-9);
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct Joint3D {
	pub(crate) id: JointId3D,
	pub(crate) joint_type: JointType3D,
	pub(crate) body_index_a: usize,
	pub(crate) body_index_b: usize,
	pub(crate) body_id_a: BodyId3D,
	pub(crate) body_id_b: BodyId3D,
	pub(crate) local_anchor_ax: f64,
	pub(crate) local_anchor_ay: f64,
	pub(crate) local_anchor_az: f64,
	pub(crate) local_anchor_bx: f64,
	pub(crate) local_anchor_by: f64,
	pub(crate) local_anchor_bz: f64,
	pub(crate) local_rotation_ax: f64,
	pub(crate) local_rotation_ay: f64,
	pub(crate) local_rotation_az: f64,
	pub(crate) local_rotation_aw: f64,
	pub(crate) local_rotation_bx: f64,
	pub(crate) local_rotation_by: f64,
	pub(crate) local_rotation_bz: f64,
	pub(crate) local_rotation_bw: f64,
	pub(crate) collide_connected: bool,
	pub(crate) user_data: PhysicsUserData3D,
	pub(crate) rest_length: f64,
	pub(crate) min_length: f64,
	pub(crate) max_length: f64,
	pub(crate) enable_spring: bool,
	pub(crate) hertz: f64,
	pub(crate) damping_ratio: f64,
	/// 용수철이 끄는 각도나 자리.
	pub(crate) spring_target: f64,
	pub(crate) enable_motor: bool,
	/// 미닫이면 힘.
	pub(crate) max_motor_torque: f64,
	pub(crate) motor_speed: f64,
	/// 공이면 비틀림 한도.
	pub(crate) enable_limit: bool,
	pub(crate) lower_limit: f64,
	pub(crate) upper_limit: f64,
	pub(crate) enable_cone_limit: bool,
	pub(crate) cone_angle: f64,
	pub(crate) linear_hertz: f64,
	pub(crate) linear_damping_ratio: f64,
	/// 바퀴면 꺾임 용수철.
	pub(crate) angular_hertz: f64,
	pub(crate) angular_damping_ratio: f64,
	pub(crate) steering_angle: f64,
	pub(crate) motor_velocity_x: f64,
	pub(crate) motor_velocity_y: f64,
	pub(crate) motor_velocity_z: f64,
	pub(crate) motor_angular_velocity_x: f64,
	pub(crate) motor_angular_velocity_y: f64,
	pub(crate) motor_angular_velocity_z: f64,
	pub(crate) max_motor_force: f64,
	pub(crate) max_spring_force: f64,
	pub(crate) max_spring_torque: f64,
	pub(crate) target_x: f64,
	pub(crate) target_y: f64,
	pub(crate) target_z: f64,
	pub(crate) solver_offset_a: usize,
	pub(crate) solver_offset_b: usize,
	/// 걸음 처음의 틀. (work 의 앞 27 칸과 같은 꼴, 끝 셋은 질량 중심 사이)
	pub(crate) frame: [f64; 27],
	pub(crate) work: [f64; 37],
	pub(crate) mass: [f64; 6],
	/// 두 몸이 모두 밀리지 않는 축에만, 잠기지 않았을 때의 역질량. (아니면 0)
	pub(crate) locked_inverse_mass: [f64; 3],
	/// 두 몸이 모두 돌지 않는 축에만, 잠기지 않았을 때의 역관성. (아니면 0)
	pub(crate) locked_inverse_inertia: [f64; 3],
	pub(crate) inverse_mass: [f64; 6],
	pub(crate) spring_softness: Softness,
	pub(crate) linear_softness: Softness,
	pub(crate) angular_softness: Softness,
	/// 0 ~ 2 닻, 3 ~ 5 돌림, 6 용수철, 7 모터, 8 아래 한도, 9 위 한도, 10 원뿔. (모터와 마우스는 0 ~ 2 자리 용수철, 3 ~ 5 돌림 용수철, 6 ~ 8 속도, 9 ~ 11 각속도)
	pub(crate) impulses: [f64; 12],
	pub(crate) is_wake_requested: bool,
}

impl Joint3D {
	//==============================================================================
	/// 빈 이음매 자료. (월드가 채운다)
	//==============================================================================
	pub(crate) fn new_empty() -> Joint3D {
		Joint3D {
			id: JointId3D::new(0, 0),
			joint_type: JointType3D::Distance,
			body_index_a: NO_INDEX,
			body_index_b: NO_INDEX,
			body_id_a: BodyId3D::new(0, 0),
			body_id_b: BodyId3D::new(0, 0),
			local_anchor_ax: 0.0,
			local_anchor_ay: 0.0,
			local_anchor_az: 0.0,
			local_anchor_bx: 0.0,
			local_anchor_by: 0.0,
			local_anchor_bz: 0.0,
			local_rotation_ax: 0.0,
			local_rotation_ay: 0.0,
			local_rotation_az: 0.0,
			local_rotation_aw: 1.0,
			local_rotation_bx: 0.0,
			local_rotation_by: 0.0,
			local_rotation_bz: 0.0,
			local_rotation_bw: 1.0,
			collide_connected: false,
			user_data: PhysicsUserData3D::default(),
			rest_length: 1.0,
			min_length: 0.0,
			max_length: f64::MAX,
			enable_spring: false,
			hertz: 0.0,
			damping_ratio: 0.0,
			spring_target: 0.0,
			enable_motor: false,
			max_motor_torque: 0.0,
			motor_speed: 0.0,
			enable_limit: false,
			lower_limit: 0.0,
			upper_limit: 0.0,
			enable_cone_limit: false,
			cone_angle: 0.0,
			linear_hertz: 0.0,
			linear_damping_ratio: 0.0,
			angular_hertz: 0.0,
			angular_damping_ratio: 0.0,
			steering_angle: 0.0,
			motor_velocity_x: 0.0,
			motor_velocity_y: 0.0,
			motor_velocity_z: 0.0,
			motor_angular_velocity_x: 0.0,
			motor_angular_velocity_y: 0.0,
			motor_angular_velocity_z: 0.0,
			max_motor_force: 0.0,
			max_spring_force: 0.0,
			max_spring_torque: 0.0,
			target_x: 0.0,
			target_y: 0.0,
			target_z: 0.0,
			solver_offset_a: 0,
			solver_offset_b: 0,
			frame: [0.0; 27],
			work: [0.0; 37],
			mass: [0.0; 6],
			locked_inverse_mass: [0.0; 3],
			locked_inverse_inertia: [0.0; 3],
			inverse_mass: [0.0; 6],
			spring_softness: Softness::new(),
			linear_softness: Softness::new(),
			angular_softness: Softness::new(),
			impulses: [0.0; 12],
			is_wake_requested: false,
		}
	}

	//==============================================================================
	/// 아이디 반환.
	///
	/// # 돌려줌
	/// 이 이음매의 아이디.
	//==============================================================================
	pub fn get_id(&self) -> JointId3D {
		self.id
	}

	//==============================================================================
	/// 종류 반환.
	///
	/// # 돌려줌
	/// 종류.
	//==============================================================================
	pub fn get_type(&self) -> JointType3D {
		self.joint_type
	}

	//==============================================================================
	/// 첫 몸의 아이디 반환.
	///
	/// # 돌려줌
	/// 몸 아이디.
	//==============================================================================
	pub fn get_body_id_a(&self) -> BodyId3D {
		self.body_id_a
	}

	//==============================================================================
	/// 둘째 몸의 아이디 반환.
	///
	/// # 돌려줌
	/// 몸 아이디.
	//==============================================================================
	pub fn get_body_id_b(&self) -> BodyId3D {
		self.body_id_b
	}

	//==============================================================================
	/// 첫 몸 기준 닻 반환.
	///
	/// # 돌려줌
	/// 닻.
	//==============================================================================
	pub fn get_local_anchor_a(&self) -> Vector3 {
		Vector3::create(self.local_anchor_ax, self.local_anchor_ay, self.local_anchor_az)
	}

	//==============================================================================
	/// 둘째 몸 기준 닻 반환.
	///
	/// # 돌려줌
	/// 닻.
	//==============================================================================
	pub fn get_local_anchor_b(&self) -> Vector3 {
		Vector3::create(self.local_anchor_bx, self.local_anchor_by, self.local_anchor_bz)
	}

	//==============================================================================
	/// 첫 몸 기준 틀의 돌림 반환.
	///
	/// # 돌려줌
	/// 돌림.
	//==============================================================================
	pub fn get_local_rotation_a(&self) -> Quaternion {
		Quaternion::create(self.local_rotation_ax, self.local_rotation_ay, self.local_rotation_az, self.local_rotation_aw)
	}

	//==============================================================================
	/// 둘째 몸 기준 틀의 돌림 반환.
	///
	/// # 돌려줌
	/// 돌림.
	//==============================================================================
	pub fn get_local_rotation_b(&self) -> Quaternion {
		Quaternion::create(self.local_rotation_bx, self.local_rotation_by, self.local_rotation_bz, self.local_rotation_bw)
	}

	//==============================================================================
	/// 쉬는 길이 설정. (거리 이음매)
	///
	/// # 인자
	/// - `length`: 쉬는 길이. (0 보다 커야 한다)
	//==============================================================================
	pub fn set_length(&mut self, length: f64) {
		if length > 0.0 && is_usable_number(length) {
			self.rest_length = length;
			self.is_wake_requested = true;
		}
	}

	//==============================================================================
	/// 쉬는 길이 반환. (거리 이음매)
	///
	/// # 돌려줌
	/// 쉬는 길이.
	//==============================================================================
	pub fn get_length(&self) -> f64 {
		self.rest_length
	}

	//==============================================================================
	/// 용수철을 쓸지 설정. (거리, 경첩, 미닫이, 바퀴의 오르내림)
	///
	/// # 인자
	/// - `enable_spring`: 쓸지.
	//==============================================================================
	pub fn set_spring_enabled(&mut self, enable_spring: bool) {
		self.enable_spring = enable_spring;
		self.impulses[6] = 0.0;
		self.is_wake_requested = true;
	}

	//==============================================================================
	/// 용수철을 쓰는지.
	///
	/// # 돌려줌
	/// 쓰면 true.
	//==============================================================================
	pub fn is_spring_enabled(&self) -> bool {
		self.enable_spring
	}

	//==============================================================================
	/// 용수철 진동수 설정.
	///
	/// # 인자
	/// - `hertz`: 진동수. (헤르츠, 0 이상)
	//==============================================================================
	pub fn set_spring_hertz(&mut self, hertz: f64) {
		self.hertz = js_max(0.0, choose_usable_number(hertz, self.hertz));
		self.is_wake_requested = true;
	}

	//==============================================================================
	/// 용수철 감쇠비 설정.
	///
	/// # 인자
	/// - `damping_ratio`: 감쇠비. (0 이상)
	//==============================================================================
	pub fn set_spring_damping_ratio(&mut self, damping_ratio: f64) {
		self.damping_ratio = js_max(0.0, choose_usable_number(damping_ratio, self.damping_ratio));
		self.is_wake_requested = true;
	}

	//==============================================================================
	/// 용수철이 끄는 곳 설정. (경첩은 각도, 미닫이와 바퀴는 자리)
	///
	/// # 인자
	/// - `spring_target`: 각도나 자리.
	//==============================================================================
	pub fn set_spring_target(&mut self, spring_target: f64) {
		self.spring_target = choose_usable_number(spring_target, self.spring_target);
		self.is_wake_requested = true;
	}

	//==============================================================================
	/// 용수철이 끄는 곳 반환.
	///
	/// # 돌려줌
	/// 각도나 자리.
	//==============================================================================
	pub fn get_spring_target(&self) -> f64 {
		self.spring_target
	}

	//==============================================================================
	/// 모터를 쓸지 설정. (경첩, 미닫이, 바퀴의 구름)
	///
	/// # 인자
	/// - `enable_motor`: 쓸지.
	//==============================================================================
	pub fn set_motor_enabled(&mut self, enable_motor: bool) {
		self.enable_motor = enable_motor;
		self.impulses[7] = 0.0;
		self.is_wake_requested = true;
	}

	//==============================================================================
	/// 모터를 쓰는지.
	///
	/// # 돌려줌
	/// 쓰면 true.
	//==============================================================================
	pub fn is_motor_enabled(&self) -> bool {
		self.enable_motor
	}

	//==============================================================================
	/// 모터 속력 설정.
	///
	/// # 인자
	/// - `motor_speed`: 초당 라디안. (미닫이는 초당 길이)
	//==============================================================================
	pub fn set_motor_speed(&mut self, motor_speed: f64) {
		self.motor_speed = choose_usable_number(motor_speed, self.motor_speed);
		self.is_wake_requested = true;
	}

	//==============================================================================
	/// 모터 속력 반환.
	///
	/// # 돌려줌
	/// 모터 속력.
	//==============================================================================
	pub fn get_motor_speed(&self) -> f64 {
		self.motor_speed
	}

	//==============================================================================
	/// 모터의 가장 큰 돌림힘 설정. (경첩, 미닫이, 바퀴, 모터 이음매)
	///
	/// # 인자
	/// - `max_motor_torque`: 돌림힘. (미닫이는 힘, 0 이상)
	//==============================================================================
	pub fn set_max_motor_torque(&mut self, max_motor_torque: f64) {
		self.max_motor_torque = js_max(0.0, choose_number(max_motor_torque, self.max_motor_torque));
		self.is_wake_requested = true;
	}

	//==============================================================================
	/// 지난 하위 걸음에 모터가 준 돌림힘 반환.
	///
	/// # 인자
	/// - `inverse_sub_step_time`: 하위 걸음 시간의 역수. (걸음 1/60 초, 하위 걸음 4 면 240)
	///
	/// # 돌려줌
	/// 돌림힘. (미닫이는 힘, 모터 이음매는 각속도를 맞춘 돌림힘의 크기)
	//==============================================================================
	pub fn get_motor_torque(&self, inverse_sub_step_time: f64) -> f64 {
		if self.joint_type == JointType3D::Motor {
			return inverse_sub_step_time * (self.impulses[9] * self.impulses[9] + self.impulses[10] * self.impulses[10] + self.impulses[11] * self.impulses[11]).sqrt();
		}
		inverse_sub_step_time * self.impulses[7]
	}

	//==============================================================================
	/// 한도를 쓸지 설정. (거리는 길이, 공은 비틀림, 경첩은 각도, 미닫이와 바퀴는 자리)
	///
	/// # 인자
	/// - `enable_limit`: 쓸지.
	//==============================================================================
	pub fn set_limit_enabled(&mut self, enable_limit: bool) {
		self.enable_limit = enable_limit;
		self.impulses[8] = 0.0;
		self.impulses[9] = 0.0;
		self.is_wake_requested = true;
	}

	//==============================================================================
	/// 한도를 쓰는지.
	///
	/// # 돌려줌
	/// 쓰면 true.
	//==============================================================================
	pub fn is_limit_enabled(&self) -> bool {
		self.enable_limit
	}

	//==============================================================================
	/// 한도 설정. (거꾸로 주면 바꿔 넣는다)
	///
	/// # 인자
	/// - `lower`: 아래 한도.
	/// - `upper`: 위 한도.
	//==============================================================================
	pub fn set_limits(&mut self, lower: f64, upper: f64) {
		if lower.is_nan() || upper.is_nan() {
			return;
		}
		let low = js_min(lower, upper);
		let high = js_max(lower, upper);
		if self.joint_type == JointType3D::Distance {
			self.min_length = js_max(0.0, low);
			self.max_length = js_max(0.0, high);
		}
		else {
			self.lower_limit = low;
			self.upper_limit = high;
		}
		self.impulses[8] = 0.0;
		self.impulses[9] = 0.0;
		self.is_wake_requested = true;
	}

	//==============================================================================
	/// 아래 한도 반환.
	///
	/// # 돌려줌
	/// 아래 한도.
	//==============================================================================
	pub fn get_lower_limit(&self) -> f64 {
		if self.joint_type == JointType3D::Distance {
			return self.min_length;
		}
		self.lower_limit
	}

	//==============================================================================
	/// 위 한도 반환.
	///
	/// # 돌려줌
	/// 위 한도.
	//==============================================================================
	pub fn get_upper_limit(&self) -> f64 {
		if self.joint_type == JointType3D::Distance {
			return self.max_length;
		}
		self.upper_limit
	}

	//==============================================================================
	/// 원뿔 한도 설정. (공 이음매)
	///
	/// # 인자
	/// - `enable_cone_limit`: 쓸지.
	/// - `cone_angle`: 벌어질 수 있는 가장 큰 각도. (라디안, 0 이상)
	//==============================================================================
	pub fn set_cone_limit(&mut self, enable_cone_limit: bool, cone_angle: f64) {
		self.enable_cone_limit = enable_cone_limit;
		self.cone_angle = js_max(0.0, choose_number(cone_angle, self.cone_angle));
		self.impulses[10] = 0.0;
		self.is_wake_requested = true;
	}

	//==============================================================================
	/// 꺾을 각도 설정. (바퀴 이음매)
	///
	/// # 인자
	/// - `steering_angle`: 각도. (라디안)
	//==============================================================================
	pub fn set_steering_angle(&mut self, steering_angle: f64) {
		self.steering_angle = choose_usable_number(steering_angle, self.steering_angle);
		self.is_wake_requested = true;
	}

	//==============================================================================
	/// 꺾을 각도 반환. (바퀴 이음매)
	///
	/// # 돌려줌
	/// 각도. (라디안)
	//==============================================================================
	pub fn get_steering_angle(&self) -> f64 {
		self.steering_angle
	}

	//==============================================================================
	/// 닻 용수철 설정. (고정 이음매는 진동수가 0 이면 단단함, 모터 이음매와 마우스 이음매는 0 이면 용수철 없음)
	///
	/// # 인자
	/// - `hertz`: 진동수.
	/// - `damping_ratio`: 감쇠비.
	//==============================================================================
	pub fn set_linear_spring(&mut self, hertz: f64, damping_ratio: f64) {
		self.linear_hertz = js_max(0.0, choose_usable_number(hertz, self.linear_hertz));
		self.linear_damping_ratio = js_max(0.0, choose_usable_number(damping_ratio, self.linear_damping_ratio));
		self.is_wake_requested = true;
	}

	//==============================================================================
	/// 돌림 용수철 설정. (고정 이음매의 돌림과 바퀴의 꺾임은 진동수가 0 이면 단단함, 모터 이음매는 0 이면 용수철 없음)
	///
	/// # 인자
	/// - `hertz`: 진동수.
	/// - `damping_ratio`: 감쇠비.
	//==============================================================================
	pub fn set_angular_spring(&mut self, hertz: f64, damping_ratio: f64) {
		self.angular_hertz = js_max(0.0, choose_usable_number(hertz, self.angular_hertz));
		self.angular_damping_ratio = js_max(0.0, choose_usable_number(damping_ratio, self.angular_damping_ratio));
		self.is_wake_requested = true;
	}

	//==============================================================================
	/// A 에 대한 B 의 속도 설정. (모터 이음매)
	///
	/// # 인자
	/// - `linear_velocity`: 속도. (월드 방향)
	//==============================================================================
	pub fn set_linear_velocity(&mut self, linear_velocity: Vector3) {
		self.motor_velocity_x = choose_usable_number(linear_velocity.x, self.motor_velocity_x);
		self.motor_velocity_y = choose_usable_number(linear_velocity.y, self.motor_velocity_y);
		self.motor_velocity_z = choose_usable_number(linear_velocity.z, self.motor_velocity_z);
		self.is_wake_requested = true;
	}

	//==============================================================================
	/// A 에 대한 B 의 속도 반환. (모터 이음매)
	///
	/// # 돌려줌
	/// 속도. (월드 방향)
	//==============================================================================
	pub fn get_linear_velocity(&self) -> Vector3 {
		Vector3::create(self.motor_velocity_x, self.motor_velocity_y, self.motor_velocity_z)
	}

	//==============================================================================
	/// A 에 대한 B 의 각속도 설정. (모터 이음매)
	///
	/// # 인자
	/// - `angular_velocity`: 각속도. (월드 방향, 초당 라디안)
	//==============================================================================
	pub fn set_angular_velocity(&mut self, angular_velocity: Vector3) {
		self.motor_angular_velocity_x = choose_usable_number(angular_velocity.x, self.motor_angular_velocity_x);
		self.motor_angular_velocity_y = choose_usable_number(angular_velocity.y, self.motor_angular_velocity_y);
		self.motor_angular_velocity_z = choose_usable_number(angular_velocity.z, self.motor_angular_velocity_z);
		self.is_wake_requested = true;
	}

	//==============================================================================
	/// A 에 대한 B 의 각속도 반환. (모터 이음매)
	///
	/// # 돌려줌
	/// 각속도. (월드 방향, 초당 라디안)
	//==============================================================================
	pub fn get_angular_velocity(&self) -> Vector3 {
		Vector3::create(self.motor_angular_velocity_x, self.motor_angular_velocity_y, self.motor_angular_velocity_z)
	}

	//==============================================================================
	/// 속도를 맞추는 가장 큰 힘 설정. (모터 이음매)
	///
	/// # 인자
	/// - `max_motor_force`: 힘. (0 이상, 0 이면 맞추지 않음)
	//==============================================================================
	pub fn set_max_motor_force(&mut self, max_motor_force: f64) {
		self.max_motor_force = js_max(0.0, choose_number(max_motor_force, self.max_motor_force));
		self.is_wake_requested = true;
	}

	//==============================================================================
	/// 자리 용수철의 가장 큰 힘 설정. (모터 이음매와 마우스 이음매)
	///
	/// # 인자
	/// - `max_spring_force`: 힘. (0 이상)
	//==============================================================================
	pub fn set_max_spring_force(&mut self, max_spring_force: f64) {
		self.max_spring_force = js_max(0.0, choose_number(max_spring_force, self.max_spring_force));
		self.is_wake_requested = true;
	}

	//==============================================================================
	/// 돌림 용수철의 가장 큰 돌림힘 설정. (모터 이음매)
	///
	/// # 인자
	/// - `max_spring_torque`: 돌림힘. (0 이상)
	//==============================================================================
	pub fn set_max_spring_torque(&mut self, max_spring_torque: f64) {
		self.max_spring_torque = js_max(0.0, choose_number(max_spring_torque, self.max_spring_torque));
		self.is_wake_requested = true;
	}

	//==============================================================================
	/// 목표 자리 설정. (마우스 이음매)
	///
	/// # 인자
	/// - `target`: 목표 자리. (월드)
	//==============================================================================
	pub fn set_target(&mut self, target: Vector3) {
		if is_usable_number(target.x) && is_usable_number(target.y) && is_usable_number(target.z) {
			self.target_x = target.x;
			self.target_y = target.y;
			self.target_z = target.z;
			self.is_wake_requested = true;
		}
	}

	//==============================================================================
	/// 목표 자리 반환. (마우스 이음매)
	///
	/// # 돌려줌
	/// 목표 자리. (월드)
	//==============================================================================
	pub fn get_target(&self) -> Vector3 {
		Vector3::create(self.target_x, self.target_y, self.target_z)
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
/// 이음매 풀이 준비. (닻의 팔과 이음매 축을 월드로, 용수철 부드러움)
//==============================================================================
pub(crate) fn prepare_joint(joint: &mut Joint3D, body_a: &Body3D, body_b: &Body3D, context: &StepContext3D) {
	joint.solver_offset_a = body_a.solver_index.wrapping_add(1) * BODY_STRIDE;
	joint.solver_offset_b = body_b.solver_index.wrapping_add(1) * BODY_STRIDE;
	// 축이 잠긴 몸은 그 축으로 밀리지 않아 닻의 팔만 유효 질량에 남고, 팔이 짧아지면 충격이 끝없이 커진다. 잠긴 축에 몸의 질량을 더해 막는다.
	joint.locked_inverse_mass = [MotionLock3D::POSITION_X, MotionLock3D::POSITION_Y, MotionLock3D::POSITION_Z].map(|motion_lock| compute_locked_inverse_mass(joint, body_a, body_b, motion_lock));
	joint.locked_inverse_inertia = [MotionLock3D::ROTATION_X, MotionLock3D::ROTATION_Y, MotionLock3D::ROTATION_Z].map(|motion_lock| compute_locked_inverse_inertia(joint, body_a, body_b, motion_lock));
	write_joint_frame(&mut joint.frame, 0, joint.local_anchor_ax, joint.local_anchor_ay, joint.local_anchor_az, joint.local_rotation_ax, joint.local_rotation_ay, joint.local_rotation_az, joint.local_rotation_aw, body_a);
	write_joint_frame(&mut joint.frame, 12, joint.local_anchor_bx, joint.local_anchor_by, joint.local_anchor_bz, joint.local_rotation_bx, joint.local_rotation_by, joint.local_rotation_bz, joint.local_rotation_bw, body_b);
	joint.frame[24] = body_b.center_x - body_a.center_x;
	joint.frame[25] = body_b.center_y - body_a.center_y;
	joint.frame[26] = body_b.center_z - body_a.center_z;
	joint.spring_softness = make_softness(joint.hertz, joint.damping_ratio, context.sub_step_time);
	joint.linear_softness = if joint.linear_hertz > 0.0 {
		make_softness(joint.linear_hertz, joint.linear_damping_ratio, context.sub_step_time)
	}
	else {
		context.joint_softness
	};
	joint.angular_softness = if joint.angular_hertz > 0.0 {
		make_softness(joint.angular_hertz, joint.angular_damping_ratio, context.sub_step_time)
	}
	else {
		context.joint_softness
	};
	if joint.joint_type == JointType3D::Mouse {
		// 마우스 이음매는 A 가 힘을 받지 않는다. (첫 칸은 멈춘 몸)
		joint.solver_offset_a = 0;
		joint.frame[0] = 0.0;
		joint.frame[1] = 0.0;
		joint.frame[2] = 0.0;
		joint.frame[24] = body_b.center_x - joint.target_x;
		joint.frame[25] = body_b.center_y - joint.target_y;
		joint.frame[26] = body_b.center_z - joint.target_z;
		joint.angular_softness = make_softness(MOUSE_ANGULAR_HERTZ, MOUSE_ANGULAR_DAMPING_RATIO, context.sub_step_time);
	}
	if joint.joint_type == JointType3D::Motor || joint.joint_type == JointType3D::Mouse {
		// 꺼진 쪽은 쌓인 충격을 지운다. (웜 스타트가 밀지 않게)
		let is_mouse = joint.joint_type == JointType3D::Mouse;
		clear_impulses(joint, 0, joint.linear_hertz > 0.0 && joint.max_spring_force > 0.0);
		clear_impulses(joint, 3, is_mouse || (joint.angular_hertz > 0.0 && joint.max_spring_torque > 0.0));
		clear_impulses(joint, 6, joint.max_motor_force > 0.0);
		clear_impulses(joint, 9, joint.max_motor_torque > 0.0);
	}
}

//==============================================================================
/// 두 몸이 모두 밀리지 않는 축의 역질량. (잠기지 않았을 때의 값, 하나라도 밀리면 0)
//==============================================================================
fn compute_locked_inverse_mass(joint: &Joint3D, body_a: &Body3D, body_b: &Body3D, motion_lock: u32) -> f64 {
	let inverse_mass_a = if joint.joint_type == JointType3D::Mouse {
		0.0
	}
	else {
		body_a.inverse_mass
	};
	let inverse_mass_b = body_b.inverse_mass;
	let is_movable = (inverse_mass_a > 0.0 && (body_a.motion_locks & motion_lock) == 0) || (inverse_mass_b > 0.0 && (body_b.motion_locks & motion_lock) == 0);
	if is_movable {
		0.0
	}
	else {
		inverse_mass_a + inverse_mass_b
	}
}

//==============================================================================
/// 두 몸이 모두 돌지 않는 축의 역관성. (잠기지 않았을 때 세 축의 평균, 하나라도 돌면 0)
//==============================================================================
fn compute_locked_inverse_inertia(joint: &Joint3D, body_a: &Body3D, body_b: &Body3D, motion_lock: u32) -> f64 {
	let inverse_inertia_a = if joint.joint_type == JointType3D::Mouse {
		0.0
	}
	else {
		(body_a.local_inverse_inertia[0] + body_a.local_inverse_inertia[1] + body_a.local_inverse_inertia[2]) / 3.0
	};
	let inverse_inertia_b = (body_b.local_inverse_inertia[0] + body_b.local_inverse_inertia[1] + body_b.local_inverse_inertia[2]) / 3.0;
	let is_movable = (inverse_inertia_a > 0.0 && (body_a.motion_locks & motion_lock) == 0) || (inverse_inertia_b > 0.0 && (body_b.motion_locks & motion_lock) == 0);
	if is_movable {
		0.0
	}
	else {
		inverse_inertia_a + inverse_inertia_b
	}
}

//==============================================================================
/// 쓰지 않는 충격 세 칸 지우기. (is_used 면 그대로 둔다)
//==============================================================================
fn clear_impulses(joint: &mut Joint3D, slot: usize, is_used: bool) {
	if !is_used {
		joint.impulses[slot..slot + 3].fill(0.0);
	}
}

//==============================================================================
/// 몸 하나의 이음매 틀 쓰기. (질량 중심에서 닻까지 3, x 축 3, y 축 3, z 축 3)
//==============================================================================
pub(crate) fn write_joint_frame(target: &mut [f64], offset: usize, anchor_x: f64, anchor_y: f64, anchor_z: f64, rotation_x: f64, rotation_y: f64, rotation_z: f64, rotation_w: f64, body: &Body3D) {
	let matrix = &body.matrix;
	let arm_x = anchor_x - body.local_center_x;
	let arm_y = anchor_y - body.local_center_y;
	let arm_z = anchor_z - body.local_center_z;
	target[offset] = matrix[0] * arm_x + matrix[1] * arm_y + matrix[2] * arm_z;
	target[offset + 1] = matrix[3] * arm_x + matrix[4] * arm_y + matrix[5] * arm_z;
	target[offset + 2] = matrix[6] * arm_x + matrix[7] * arm_y + matrix[8] * arm_z;
	let mut local = [0.0; 9];
	write_rotation_matrix(rotation_x, rotation_y, rotation_z, rotation_w, &mut local, 0);
	for axis in 0..3 {
		let x = local[axis];
		let y = local[axis + 3];
		let z = local[axis + 6];
		let slot = offset + 3 + axis * 3;
		target[slot] = matrix[0] * x + matrix[1] * y + matrix[2] * z;
		target[slot + 1] = matrix[3] * x + matrix[4] * y + matrix[5] * z;
		target[slot + 2] = matrix[6] * x + matrix[7] * y + matrix[8] * z;
	}
}

//==============================================================================
/// 지금 하위 걸음의 이음매 틀. (걸음 처음의 틀을 걸음 회전으로 돌리고, 닻 사이 벡터를 셈한다)
//==============================================================================
fn update_joint_frame(joint: &mut Joint3D, bodies: &[f64]) {
	for side in 0..2 {
		let matrix = (if side == 0 { joint.solver_offset_a } else { joint.solver_offset_b }) + BODY_MATRIX;
		for index in 0..4 {
			let slot = side * 12 + index * 3;
			let x = joint.frame[slot];
			let y = joint.frame[slot + 1];
			let z = joint.frame[slot + 2];
			joint.work[slot] = bodies[matrix] * x + bodies[matrix + 1] * y + bodies[matrix + 2] * z;
			joint.work[slot + 1] = bodies[matrix + 3] * x + bodies[matrix + 4] * y + bodies[matrix + 5] * z;
			joint.work[slot + 2] = bodies[matrix + 6] * x + bodies[matrix + 7] * y + bodies[matrix + 8] * z;
		}
	}
	for axis in 0..3 {
		joint.work[WORK_SEPARATION + axis] = joint.frame[24 + axis] + bodies[joint.solver_offset_b + BODY_DELTA + axis] - bodies[joint.solver_offset_a + BODY_DELTA + axis] + joint.work[WORK_ARM_B + axis] - joint.work[WORK_ARM_A + axis];
	}
}

//==============================================================================
/// 곧은 줄 쓰기. (축을 따라 두 닻이 멀어지는 속도, 축은 A 에 붙어 돈다)
//==============================================================================
fn write_linear_row(work: &mut [f64], axis_x: f64, axis_y: f64, axis_z: f64) {
	let arm_x = work[WORK_SEPARATION] + work[WORK_ARM_A];
	let arm_y = work[WORK_SEPARATION + 1] + work[WORK_ARM_A + 1];
	let arm_z = work[WORK_SEPARATION + 2] + work[WORK_ARM_A + 2];
	work[WORK_ROW] = axis_x;
	work[WORK_ROW + 1] = axis_y;
	work[WORK_ROW + 2] = axis_z;
	work[WORK_ROW + 3] = arm_y * axis_z - arm_z * axis_y;
	work[WORK_ROW + 4] = arm_z * axis_x - arm_x * axis_z;
	work[WORK_ROW + 5] = arm_x * axis_y - arm_y * axis_x;
	work[WORK_ROW + 6] = work[WORK_ARM_B + 1] * axis_z - work[WORK_ARM_B + 2] * axis_y;
	work[WORK_ROW + 7] = work[WORK_ARM_B + 2] * axis_x - work[WORK_ARM_B] * axis_z;
	work[WORK_ROW + 8] = work[WORK_ARM_B] * axis_y - work[WORK_ARM_B + 1] * axis_x;
	work[WORK_ROW_LOCK] = 0.0;
}

//==============================================================================
/// 도는 줄 쓰기. (축을 두고 B 가 A 에 대해 도는 속도)
//==============================================================================
fn write_angular_row(joint: &mut Joint3D, axis_x: f64, axis_y: f64, axis_z: f64) {
	let locked = joint.locked_inverse_inertia;
	let work = &mut joint.work;
	work[WORK_ROW] = 0.0;
	work[WORK_ROW + 1] = 0.0;
	work[WORK_ROW + 2] = 0.0;
	work[WORK_ROW + 3] = axis_x;
	work[WORK_ROW + 4] = axis_y;
	work[WORK_ROW + 5] = axis_z;
	work[WORK_ROW + 6] = axis_x;
	work[WORK_ROW + 7] = axis_y;
	work[WORK_ROW + 8] = axis_z;
	work[WORK_ROW_LOCK] = locked[0] * axis_x * axis_x + locked[1] * axis_y * axis_y + locked[2] * axis_z * axis_z;
}

//==============================================================================
/// 줄 뒤집기. (위쪽 한도에 쓴다)
//==============================================================================
fn negate_row(work: &mut [f64]) {
	for index in 0..9 {
		work[WORK_ROW + index] = -work[WORK_ROW + index];
	}
}

//==============================================================================
/// 줄 하나 풀기. (웜 스타트면 쌓인 충격만 준다)
//==============================================================================
fn solve_row(joint: &mut Joint3D, bodies: &mut [f64], mode: u8, slot: usize, bias: f64, mass_scale: f64, impulse_scale: f64, lower_impulse: f64, upper_impulse: f64) {
	let offset_a = joint.solver_offset_a;
	let offset_b = joint.solver_offset_b;
	let linear_x = joint.work[WORK_ROW];
	let linear_y = joint.work[WORK_ROW + 1];
	let linear_z = joint.work[WORK_ROW + 2];
	let angular_ax = joint.work[WORK_ROW + 3];
	let angular_ay = joint.work[WORK_ROW + 4];
	let angular_az = joint.work[WORK_ROW + 5];
	let angular_bx = joint.work[WORK_ROW + 6];
	let angular_by = joint.work[WORK_ROW + 7];
	let angular_bz = joint.work[WORK_ROW + 8];
	let mut impulse = joint.impulses[slot];
	if mode != JOINT_MODE_WARM_START {
		let inverse_mass = (bodies[offset_a + 9] + bodies[offset_b + 9]) * linear_x * linear_x + (bodies[offset_a + 10] + bodies[offset_b + 10]) * linear_y * linear_y + (bodies[offset_a + 11] + bodies[offset_b + 11]) * linear_z * linear_z
			+ compute_axis_inertia(bodies, offset_a + BODY_INVERSE_INERTIA, angular_ax, angular_ay, angular_az) + compute_axis_inertia(bodies, offset_b + BODY_INVERSE_INERTIA, angular_bx, angular_by, angular_bz);
		if !(inverse_mass > 0.0) {
			return;
		}
		let locked = joint.locked_inverse_mass;
		let locked_inverse_mass = locked[0] * linear_x * linear_x + locked[1] * linear_y * linear_y + locked[2] * linear_z * linear_z + joint.work[WORK_ROW_LOCK];
		let velocity = (bodies[offset_b] - bodies[offset_a]) * linear_x + (bodies[offset_b + 1] - bodies[offset_a + 1]) * linear_y + (bodies[offset_b + 2] - bodies[offset_a + 2]) * linear_z
			+ (bodies[offset_b + 3] * angular_bx + bodies[offset_b + 4] * angular_by + bodies[offset_b + 5] * angular_bz) - (bodies[offset_a + 3] * angular_ax + bodies[offset_a + 4] * angular_ay + bodies[offset_a + 5] * angular_az);
		let old_impulse = joint.impulses[slot];
		let new_impulse = js_max(lower_impulse, js_min(upper_impulse, old_impulse - mass_scale * (velocity + bias) / (inverse_mass + locked_inverse_mass) - impulse_scale * old_impulse));
		joint.impulses[slot] = new_impulse;
		impulse = new_impulse - old_impulse;
	}
	apply_solver_impulse(bodies, offset_a, -1.0, impulse * linear_x, impulse * linear_y, impulse * linear_z, impulse * angular_ax, impulse * angular_ay, impulse * angular_az);
	apply_solver_impulse(bodies, offset_b, 1.0, impulse * linear_x, impulse * linear_y, impulse * linear_z, impulse * angular_bx, impulse * angular_by, impulse * angular_bz);
}

//==============================================================================
/// 어긋남을 없애는 줄 풀기. (이완 때는 속도만 맞춘다, 용수철로 묶은 것은 늘 부드럽게)
//==============================================================================
fn solve_equality_row(joint: &mut Joint3D, bodies: &mut [f64], mode: u8, slot: usize, error: f64, bias_rate: f64, mass_scale: f64, impulse_scale: f64, is_soft: bool) {
	if mode == JOINT_MODE_RELAX && !is_soft {
		solve_row(joint, bodies, mode, slot, 0.0, 1.0, 0.0, -f64::MAX, f64::MAX);
		return;
	}
	solve_row(joint, bodies, mode, slot, bias_rate * error, mass_scale, impulse_scale, -f64::MAX, f64::MAX);
}

//==============================================================================
/// 한도 줄 풀기. (gap 이 양수면 닿을 만큼만 다가가게, 음수면 밀어낸다)
//==============================================================================
fn solve_limit_row(joint: &mut Joint3D, bodies: &mut [f64], context: &StepContext3D, mode: u8, slot: usize, gap: f64) {
	if gap > 0.0 {
		solve_row(joint, bodies, mode, slot, gap * context.inverse_sub_step_time, 1.0, 0.0, 0.0, f64::MAX);
		return;
	}
	if mode == JOINT_MODE_RELAX {
		solve_row(joint, bodies, mode, slot, 0.0, 1.0, 0.0, 0.0, f64::MAX);
		return;
	}
	let softness = context.joint_softness;
	let bias = js_max(softness.bias_rate * gap, -context.maximum_bias_velocity);
	solve_row(joint, bodies, mode, slot, bias, softness.mass_scale, softness.impulse_scale, 0.0, f64::MAX);
}

//==============================================================================
/// 유효 질량 행렬 뒤집기. (축이 잠겨 뒤집을 수 없으면 남은 축만 뒤집는다)
//==============================================================================
fn invert_joint_mass(mass: &mut [f64; 6], target: &mut [f64; 6]) {
	if invert_symmetric(mass, target) {
		return;
	}
	let is_locked = [!(mass[0] > 0.0), !(mass[1] > 0.0), !(mass[2] > 0.0)];
	if !is_locked[0] && !is_locked[1] && !is_locked[2] {
		return;
	}
	for axis in 0..3 {
		if is_locked[axis] {
			mass[axis] = 1.0;
		}
	}
	if is_locked[0] || is_locked[1] {
		mass[3] = 0.0;
	}
	if is_locked[0] || is_locked[2] {
		mass[4] = 0.0;
	}
	if is_locked[1] || is_locked[2] {
		mass[5] = 0.0;
	}
	invert_symmetric(mass, target);
	for axis in 0..3 {
		if is_locked[axis] {
			target[axis] = 0.0;
		}
	}
}

//==============================================================================
/// 유효 역질량 행렬에 잠긴 축의 몫 더하기. (팔도 힘을 받지 않는 축은 그대로 0)
//==============================================================================
fn add_locked_mass(joint: &mut Joint3D) {
	for axis in 0..3 {
		if joint.mass[axis] > 0.0 {
			joint.mass[axis] += joint.locked_inverse_mass[axis];
		}
	}
}

//==============================================================================
/// 닻 묶음의 유효 질량 행렬 셈하기. (inverseMass 에, 뒤집을 수 없으면 0)
//==============================================================================
fn compute_point_mass(joint: &mut Joint3D, bodies: &[f64]) {
	for index in 0..6 {
		joint.mass[index] = 0.0;
	}
	add_point_mass(bodies, joint.solver_offset_a, joint.work[WORK_ARM_A], joint.work[WORK_ARM_A + 1], joint.work[WORK_ARM_A + 2], &mut joint.mass);
	add_point_mass(bodies, joint.solver_offset_b, joint.work[WORK_ARM_B], joint.work[WORK_ARM_B + 1], joint.work[WORK_ARM_B + 2], &mut joint.mass);
	add_locked_mass(joint);
	invert_joint_mass(&mut joint.mass, &mut joint.inverse_mass);
}

//==============================================================================
/// 돌림 묶음의 유효 관성 행렬 셈하기. (inverseMass 에, 뒤집을 수 없으면 0)
//==============================================================================
fn compute_angular_mass(joint: &mut Joint3D, bodies: &[f64]) {
	for index in 0..6 {
		joint.mass[index] = bodies[joint.solver_offset_a + BODY_INVERSE_INERTIA + index] + bodies[joint.solver_offset_b + BODY_INVERSE_INERTIA + index];
	}
	invert_joint_mass(&mut joint.mass, &mut joint.inverse_mass);
}

//==============================================================================
/// 줄을 풀어도 두 닻의 상대 속도가 바뀌지 않게 줄에 닻 충격을 섞기. (computePointMass 뒤에)
/// - 한 줄씩 따로 풀면 팔이 긴 이음매에서 모터와 한도가 닻 묶음과 다투느라 더디게 모인다. 섞은 줄은 닻이 묶인 채 도는 진짜 관성을 본다.
//==============================================================================
fn blend_point_impulse(joint: &mut Joint3D, bodies: &[f64]) {
	let offset_a = joint.solver_offset_a;
	let offset_b = joint.solver_offset_b;
	let inertia_a = offset_a + BODY_INVERSE_INERTIA;
	let inertia_b = offset_b + BODY_INVERSE_INERTIA;
	let arm_ax = joint.work[WORK_ARM_A];
	let arm_ay = joint.work[WORK_ARM_A + 1];
	let arm_az = joint.work[WORK_ARM_A + 2];
	let arm_bx = joint.work[WORK_ARM_B];
	let arm_by = joint.work[WORK_ARM_B + 1];
	let arm_bz = joint.work[WORK_ARM_B + 2];
	let row_ax = joint.work[WORK_ROW + 3];
	let row_ay = joint.work[WORK_ROW + 4];
	let row_az = joint.work[WORK_ROW + 5];
	let row_bx = joint.work[WORK_ROW + 6];
	let row_by = joint.work[WORK_ROW + 7];
	let row_bz = joint.work[WORK_ROW + 8];
	let spin_ax = bodies[inertia_a] * row_ax + bodies[inertia_a + 3] * row_ay + bodies[inertia_a + 4] * row_az;
	let spin_ay = bodies[inertia_a + 3] * row_ax + bodies[inertia_a + 1] * row_ay + bodies[inertia_a + 5] * row_az;
	let spin_az = bodies[inertia_a + 4] * row_ax + bodies[inertia_a + 5] * row_ay + bodies[inertia_a + 2] * row_az;
	let spin_bx = bodies[inertia_b] * row_bx + bodies[inertia_b + 3] * row_by + bodies[inertia_b + 4] * row_bz;
	let spin_by = bodies[inertia_b + 3] * row_bx + bodies[inertia_b + 1] * row_by + bodies[inertia_b + 5] * row_bz;
	let spin_bz = bodies[inertia_b + 4] * row_bx + bodies[inertia_b + 5] * row_by + bodies[inertia_b + 2] * row_bz;
	// 줄의 단위 충격이 닻에 내는 상대 속도와, 그것을 지우는 닻 충격.
	let velocity_x = (bodies[offset_a + 9] + bodies[offset_b + 9]) * joint.work[WORK_ROW] + (spin_by * arm_bz - spin_bz * arm_by) + (spin_ay * arm_az - spin_az * arm_ay);
	let velocity_y = (bodies[offset_a + 10] + bodies[offset_b + 10]) * joint.work[WORK_ROW + 1] + (spin_bz * arm_bx - spin_bx * arm_bz) + (spin_az * arm_ax - spin_ax * arm_az);
	let velocity_z = (bodies[offset_a + 11] + bodies[offset_b + 11]) * joint.work[WORK_ROW + 2] + (spin_bx * arm_by - spin_by * arm_bx) + (spin_ax * arm_ay - spin_ay * arm_ax);
	let impulse_x = -(joint.inverse_mass[0] * velocity_x + joint.inverse_mass[3] * velocity_y + joint.inverse_mass[4] * velocity_z);
	let impulse_y = -(joint.inverse_mass[3] * velocity_x + joint.inverse_mass[1] * velocity_y + joint.inverse_mass[5] * velocity_z);
	let impulse_z = -(joint.inverse_mass[4] * velocity_x + joint.inverse_mass[5] * velocity_y + joint.inverse_mass[2] * velocity_z);
	joint.work[WORK_ROW] += impulse_x;
	joint.work[WORK_ROW + 1] += impulse_y;
	joint.work[WORK_ROW + 2] += impulse_z;
	joint.work[WORK_ROW + 3] += arm_ay * impulse_z - arm_az * impulse_y;
	joint.work[WORK_ROW + 4] += arm_az * impulse_x - arm_ax * impulse_z;
	joint.work[WORK_ROW + 5] += arm_ax * impulse_y - arm_ay * impulse_x;
	joint.work[WORK_ROW + 6] += arm_by * impulse_z - arm_bz * impulse_y;
	joint.work[WORK_ROW + 7] += arm_bz * impulse_x - arm_bx * impulse_z;
	joint.work[WORK_ROW + 8] += arm_bx * impulse_y - arm_by * impulse_x;
}

//==============================================================================
/// 줄을 풀어도 두 몸의 상대 각속도가 바뀌지 않게 줄에 돌림 충격을 섞기. (computeAngularMass 뒤에, 미닫이가 쓴다)
//==============================================================================
fn blend_angular_impulse(joint: &mut Joint3D, bodies: &[f64]) {
	let inertia_a = joint.solver_offset_a + BODY_INVERSE_INERTIA;
	let inertia_b = joint.solver_offset_b + BODY_INVERSE_INERTIA;
	let row_ax = joint.work[WORK_ROW + 3];
	let row_ay = joint.work[WORK_ROW + 4];
	let row_az = joint.work[WORK_ROW + 5];
	let row_bx = joint.work[WORK_ROW + 6];
	let row_by = joint.work[WORK_ROW + 7];
	let row_bz = joint.work[WORK_ROW + 8];
	let spin_x = bodies[inertia_a] * row_ax + bodies[inertia_a + 3] * row_ay + bodies[inertia_a + 4] * row_az + (bodies[inertia_b] * row_bx + bodies[inertia_b + 3] * row_by + bodies[inertia_b + 4] * row_bz);
	let spin_y = bodies[inertia_a + 3] * row_ax + bodies[inertia_a + 1] * row_ay + bodies[inertia_a + 5] * row_az + (bodies[inertia_b + 3] * row_bx + bodies[inertia_b + 1] * row_by + bodies[inertia_b + 5] * row_bz);
	let spin_z = bodies[inertia_a + 4] * row_ax + bodies[inertia_a + 5] * row_ay + bodies[inertia_a + 2] * row_az + (bodies[inertia_b + 4] * row_bx + bodies[inertia_b + 5] * row_by + bodies[inertia_b + 2] * row_bz);
	let torque_x = -(joint.inverse_mass[0] * spin_x + joint.inverse_mass[3] * spin_y + joint.inverse_mass[4] * spin_z);
	let torque_y = -(joint.inverse_mass[3] * spin_x + joint.inverse_mass[1] * spin_y + joint.inverse_mass[5] * spin_z);
	let torque_z = -(joint.inverse_mass[4] * spin_x + joint.inverse_mass[5] * spin_y + joint.inverse_mass[2] * spin_z);
	joint.work[WORK_ROW + 3] += torque_x;
	joint.work[WORK_ROW + 4] += torque_y;
	joint.work[WORK_ROW + 5] += torque_z;
	joint.work[WORK_ROW + 6] += torque_x;
	joint.work[WORK_ROW + 7] += torque_y;
	joint.work[WORK_ROW + 8] += torque_z;
}

//==============================================================================
/// 두 닻을 한 점에 묶기. (세 방향을 함께 푼다, computePointMass 뒤에, 충격 칸 0 ~ 2)
//==============================================================================
fn solve_point_block(joint: &mut Joint3D, bodies: &mut [f64], mode: u8) {
	let offset_a = joint.solver_offset_a;
	let offset_b = joint.solver_offset_b;
	let arm_ax = joint.work[WORK_ARM_A];
	let arm_ay = joint.work[WORK_ARM_A + 1];
	let arm_az = joint.work[WORK_ARM_A + 2];
	let arm_bx = joint.work[WORK_ARM_B];
	let arm_by = joint.work[WORK_ARM_B + 1];
	let arm_bz = joint.work[WORK_ARM_B + 2];
	let mut impulse_x = joint.impulses[0];
	let mut impulse_y = joint.impulses[1];
	let mut impulse_z = joint.impulses[2];
	if mode != JOINT_MODE_WARM_START {
		let softness = joint.linear_softness;
		let is_biased = mode == JOINT_MODE_SOLVE || joint.linear_hertz > 0.0;
		let bias_rate = if is_biased {
			softness.bias_rate
		}
		else {
			0.0
		};
		let mass_scale = if is_biased {
			softness.mass_scale
		}
		else {
			1.0
		};
		let impulse_scale = if is_biased {
			softness.impulse_scale
		}
		else {
			0.0
		};
		let velocity_x = bodies[offset_b] + (bodies[offset_b + 4] * arm_bz - bodies[offset_b + 5] * arm_by) - bodies[offset_a] - (bodies[offset_a + 4] * arm_az - bodies[offset_a + 5] * arm_ay) + bias_rate * joint.work[WORK_SEPARATION];
		let velocity_y = bodies[offset_b + 1] + (bodies[offset_b + 5] * arm_bx - bodies[offset_b + 3] * arm_bz) - bodies[offset_a + 1] - (bodies[offset_a + 5] * arm_ax - bodies[offset_a + 3] * arm_az) + bias_rate * joint.work[WORK_SEPARATION + 1];
		let velocity_z = bodies[offset_b + 2] + (bodies[offset_b + 3] * arm_by - bodies[offset_b + 4] * arm_bx) - bodies[offset_a + 2] - (bodies[offset_a + 3] * arm_ay - bodies[offset_a + 4] * arm_ax) + bias_rate * joint.work[WORK_SEPARATION + 2];
		impulse_x = -mass_scale * (joint.inverse_mass[0] * velocity_x + joint.inverse_mass[3] * velocity_y + joint.inverse_mass[4] * velocity_z) - impulse_scale * joint.impulses[0];
		impulse_y = -mass_scale * (joint.inverse_mass[3] * velocity_x + joint.inverse_mass[1] * velocity_y + joint.inverse_mass[5] * velocity_z) - impulse_scale * joint.impulses[1];
		impulse_z = -mass_scale * (joint.inverse_mass[4] * velocity_x + joint.inverse_mass[5] * velocity_y + joint.inverse_mass[2] * velocity_z) - impulse_scale * joint.impulses[2];
		joint.impulses[0] += impulse_x;
		joint.impulses[1] += impulse_y;
		joint.impulses[2] += impulse_z;
	}
	apply_solver_impulse(bodies, offset_a, -1.0, impulse_x, impulse_y, impulse_z, arm_ay * impulse_z - arm_az * impulse_y, arm_az * impulse_x - arm_ax * impulse_z, arm_ax * impulse_y - arm_ay * impulse_x);
	apply_solver_impulse(bodies, offset_b, 1.0, impulse_x, impulse_y, impulse_z, arm_by * impulse_z - arm_bz * impulse_y, arm_bz * impulse_x - arm_bx * impulse_z, arm_bx * impulse_y - arm_by * impulse_x);
}

//==============================================================================
/// 몸 하나의 닻이 더하는 역질량 행렬. (역질량 + 팔 x 역관성 x 팔의 전치)
//==============================================================================
fn add_point_mass(bodies: &[f64], offset: usize, arm_x: f64, arm_y: f64, arm_z: f64, target: &mut [f64]) {
	let inertia = offset + BODY_INVERSE_INERTIA;
	let xx = bodies[inertia];
	let yy = bodies[inertia + 1];
	let zz = bodies[inertia + 2];
	let xy = bodies[inertia + 3];
	let xz = bodies[inertia + 4];
	let yz = bodies[inertia + 5];
	let a00 = arm_y * xz - arm_z * xy;
	let a01 = arm_y * yz - arm_z * yy;
	let a02 = arm_y * zz - arm_z * yz;
	let a10 = arm_z * xx - arm_x * xz;
	let a11 = arm_z * xy - arm_x * yz;
	let a12 = arm_z * xz - arm_x * zz;
	let a20 = arm_x * xy - arm_y * xx;
	let a21 = arm_x * yy - arm_y * xy;
	target[0] += bodies[offset + 9] + (a02 * arm_y - a01 * arm_z);
	target[1] += bodies[offset + 10] + (a10 * arm_z - a12 * arm_x);
	target[2] += bodies[offset + 11] + (a21 * arm_x - a20 * arm_y);
	target[3] += a00 * arm_z - a02 * arm_x;
	target[4] += a01 * arm_x - a00 * arm_y;
	target[5] += a11 * arm_x - a10 * arm_y;
}

//==============================================================================
/// 두 틀의 돌림을 묶기. (세 줄, isPinned 면 닻도 묶은 채로, 충격 칸 3 ~ 5)
//==============================================================================
fn solve_angular_lock(joint: &mut Joint3D, bodies: &mut [f64], mode: u8, is_pinned: bool) {
	// 어긋난 돌림. (세 축의 외적을 모은 것의 반, 축 x 사인)
	let mut error_x = 0.0;
	let mut error_y = 0.0;
	let mut error_z = 0.0;
	for axis in 0..3 {
		let first = WORK_AXIS_A + axis * 3;
		let second = WORK_AXIS_B + axis * 3;
		error_x += 0.5 * (joint.work[first + 1] * joint.work[second + 2] - joint.work[first + 2] * joint.work[second + 1]);
		error_y += 0.5 * (joint.work[first + 2] * joint.work[second] - joint.work[first] * joint.work[second + 2]);
		error_z += 0.5 * (joint.work[first] * joint.work[second + 1] - joint.work[first + 1] * joint.work[second]);
	}
	let softness = joint.angular_softness;
	for axis in 0..3 {
		let slot = WORK_AXIS_A + axis * 3;
		let axis_x = joint.work[slot];
		let axis_y = joint.work[slot + 1];
		let axis_z = joint.work[slot + 2];
		write_angular_row(joint, axis_x, axis_y, axis_z);
		if is_pinned {
			blend_point_impulse(joint, bodies);
		}
		solve_equality_row(joint, bodies, mode, 3 + axis, error_x * axis_x + error_y * axis_y + error_z * axis_z, softness.bias_rate, softness.mass_scale, softness.impulse_scale, joint.angular_hertz > 0.0);
	}
}

//==============================================================================
/// 용수철, 모터, 한도 줄 풀기. (지금 줄에 대해, 충격 칸 6 용수철, 7 모터, 8 아래, 9 위)
//==============================================================================
fn solve_drive(joint: &mut Joint3D, bodies: &mut [f64], context: &StepContext3D, mode: u8, value: f64) {
	if joint.enable_spring {
		let softness = joint.spring_softness;
		solve_row(joint, bodies, mode, 6, softness.bias_rate * (value - joint.spring_target), softness.mass_scale, softness.impulse_scale, -f64::MAX, f64::MAX);
	}
	if joint.enable_motor {
		let maximum_impulse = context.sub_step_time * joint.max_motor_torque;
		solve_row(joint, bodies, mode, 7, -joint.motor_speed, 1.0, 0.0, -maximum_impulse, maximum_impulse);
	}
	if joint.enable_limit {
		solve_limit_row(joint, bodies, context, mode, 8, value - joint.lower_limit);
		negate_row(&mut joint.work);
		solve_limit_row(joint, bodies, context, mode, 9, joint.upper_limit - value);
	}
}

//==============================================================================
/// 이음매 풀기. (웜 스타트, 풀기, 이완을 mode 로 가른다)
//==============================================================================
pub(crate) fn solve_joint(joint: &mut Joint3D, bodies: &mut [f64], context: &StepContext3D, mode: u8) {
	update_joint_frame(joint, bodies);
	if joint.joint_type == JointType3D::Distance {
		solve_distance_joint(joint, bodies, context, mode);
	}
	else if joint.joint_type == JointType3D::Ball {
		compute_point_mass(joint, bodies);
		solve_point_block(joint, bodies, mode);
		solve_ball_limits(joint, bodies, context, mode);
	}
	else if joint.joint_type == JointType3D::Hinge {
		solve_hinge_joint(joint, bodies, context, mode);
	}
	else if joint.joint_type == JointType3D::Slider {
		solve_slider_joint(joint, bodies, context, mode);
	}
	else if joint.joint_type == JointType3D::Weld {
		compute_point_mass(joint, bodies);
		solve_point_block(joint, bodies, mode);
		solve_angular_lock(joint, bodies, mode, true);
	}
	else if joint.joint_type == JointType3D::Motor || joint.joint_type == JointType3D::Mouse {
		solve_motor_joint(joint, bodies, context, mode);
	}
	else {
		solve_wheel_joint(joint, bodies, context, mode);
	}
}

//==============================================================================
/// 거리 이음매. (막대거나, 한도가 있는 용수철)
//==============================================================================
fn solve_distance_joint(joint: &mut Joint3D, bodies: &mut [f64], context: &StepContext3D, mode: u8) {
	let separation_x = joint.work[WORK_SEPARATION];
	let separation_y = joint.work[WORK_SEPARATION + 1];
	let separation_z = joint.work[WORK_SEPARATION + 2];
	let distance = (separation_x * separation_x + separation_y * separation_y + separation_z * separation_z).sqrt();
	let scale = if distance > 0.0 {
		1.0 / distance
	}
	else {
		0.0
	};
	let axis_x = separation_x * scale;
	let axis_y = separation_y * scale;
	let axis_z = separation_z * scale;
	// 축이 두 닻을 잇는 선이라 A 의 팔은 닻까지다.
	write_linear_row(&mut joint.work, axis_x, axis_y, axis_z);
	joint.work[WORK_ROW + 3] = joint.work[WORK_ARM_A + 1] * axis_z - joint.work[WORK_ARM_A + 2] * axis_y;
	joint.work[WORK_ROW + 4] = joint.work[WORK_ARM_A + 2] * axis_x - joint.work[WORK_ARM_A] * axis_z;
	joint.work[WORK_ROW + 5] = joint.work[WORK_ARM_A] * axis_y - joint.work[WORK_ARM_A + 1] * axis_x;
	if joint.enable_spring && joint.min_length < joint.max_length {
		if joint.hertz > 0.0 {
			let softness = joint.spring_softness;
			solve_row(joint, bodies, mode, 6, softness.bias_rate * (distance - joint.rest_length), softness.mass_scale, softness.impulse_scale, -f64::MAX, f64::MAX);
		}
		if joint.enable_limit {
			solve_limit_row(joint, bodies, context, mode, 8, distance - joint.min_length);
			negate_row(&mut joint.work);
			solve_limit_row(joint, bodies, context, mode, 9, joint.max_length - distance);
		}
		return;
	}
	let softness = context.joint_softness;
	solve_equality_row(joint, bodies, mode, 0, distance - joint.rest_length, softness.bias_rate, softness.mass_scale, softness.impulse_scale, false);
}

//==============================================================================
/// 공 이음매의 원뿔 한도와 비틀림 한도.
//==============================================================================
fn solve_ball_limits(joint: &mut Joint3D, bodies: &mut [f64], context: &StepContext3D, mode: u8) {
	let axis_ax = joint.work[WORK_AXIS_A];
	let axis_ay = joint.work[WORK_AXIS_A + 1];
	let axis_az = joint.work[WORK_AXIS_A + 2];
	let axis_bx = joint.work[WORK_AXIS_B];
	let axis_by = joint.work[WORK_AXIS_B + 1];
	let axis_bz = joint.work[WORK_AXIS_B + 2];
	let alignment = axis_ax * axis_bx + axis_ay * axis_by + axis_az * axis_bz;
	if joint.enable_cone_limit {
		let cross_x = axis_ay * axis_bz - axis_az * axis_by;
		let cross_y = axis_az * axis_bx - axis_ax * axis_bz;
		let cross_z = axis_ax * axis_by - axis_ay * axis_bx;
		let sine = (cross_x * cross_x + cross_y * cross_y + cross_z * cross_z).sqrt();
		if sine > 1e-9 {
			let angle = PhysicsMath2D::compute_atan2(sine, alignment);
			write_angular_row(joint, -cross_x / sine, -cross_y / sine, -cross_z / sine);
			blend_point_impulse(joint, bodies);
			solve_limit_row(joint, bodies, context, mode, 10, joint.cone_angle - angle);
		}
	}
	if joint.enable_limit && alignment > -0.999 {
		// 비틀림. (상대 회전의 x 축 몫, 축은 두 x 축의 가운데)
		let angle = compute_twist_angle(&joint.work);
		let scale = 1.0 / (1.0 + alignment);
		write_angular_row(joint, scale * (axis_ax + axis_bx), scale * (axis_ay + axis_by), scale * (axis_az + axis_bz));
		blend_point_impulse(joint, bodies);
		solve_limit_row(joint, bodies, context, mode, 8, angle - joint.lower_limit);
		negate_row(&mut joint.work);
		solve_limit_row(joint, bodies, context, mode, 9, joint.upper_limit - angle);
	}
}

//==============================================================================
/// 두 틀의 비틀림 각도. (상대 회전 쿼터니언의 x 와 w 로)
//==============================================================================
pub(crate) fn compute_twist_angle(work: &[f64]) -> f64 {
	let r00 = work[WORK_AXIS_A] * work[WORK_AXIS_B] + work[WORK_AXIS_A + 1] * work[WORK_AXIS_B + 1] + work[WORK_AXIS_A + 2] * work[WORK_AXIS_B + 2];
	let r11 = work[WORK_AXIS_A + 3] * work[WORK_AXIS_B + 3] + work[WORK_AXIS_A + 4] * work[WORK_AXIS_B + 4] + work[WORK_AXIS_A + 5] * work[WORK_AXIS_B + 5];
	let r22 = work[WORK_AXIS_A + 6] * work[WORK_AXIS_B + 6] + work[WORK_AXIS_A + 7] * work[WORK_AXIS_B + 7] + work[WORK_AXIS_A + 8] * work[WORK_AXIS_B + 8];
	let r21 = work[WORK_AXIS_A + 6] * work[WORK_AXIS_B + 3] + work[WORK_AXIS_A + 7] * work[WORK_AXIS_B + 4] + work[WORK_AXIS_A + 8] * work[WORK_AXIS_B + 5];
	let r12 = work[WORK_AXIS_A + 3] * work[WORK_AXIS_B + 6] + work[WORK_AXIS_A + 4] * work[WORK_AXIS_B + 7] + work[WORK_AXIS_A + 5] * work[WORK_AXIS_B + 8];
	2.0 * PhysicsMath2D::compute_atan2(r21 - r12, 1.0 + r00 + r11 + r22)
}

//==============================================================================
/// 경첩 이음매. (x 축으로만 돈다)
//==============================================================================
fn solve_hinge_joint(joint: &mut Joint3D, bodies: &mut [f64], context: &StepContext3D, mode: u8) {
	compute_point_mass(joint, bodies);
	solve_point_block(joint, bodies, mode);

	// 두 x 축을 맞춘다.
	let angle = compute_hinge_angle(&joint.work);
	let hinge_x = joint.work[WORK_AXIS_A];
	let hinge_y = joint.work[WORK_AXIS_A + 1];
	let hinge_z = joint.work[WORK_AXIS_A + 2];
	let error_x = hinge_y * joint.work[WORK_AXIS_B + 2] - hinge_z * joint.work[WORK_AXIS_B + 1];
	let error_y = hinge_z * joint.work[WORK_AXIS_B] - hinge_x * joint.work[WORK_AXIS_B + 2];
	let error_z = hinge_x * joint.work[WORK_AXIS_B + 1] - hinge_y * joint.work[WORK_AXIS_B];
	let softness = context.joint_softness;
	for axis in 1..3 {
		let slot = WORK_AXIS_A + axis * 3;
		let axis_x = joint.work[slot];
		let axis_y = joint.work[slot + 1];
		let axis_z = joint.work[slot + 2];
		write_angular_row(joint, axis_x, axis_y, axis_z);
		blend_point_impulse(joint, bodies);
		solve_equality_row(joint, bodies, mode, 3 + axis, error_x * axis_x + error_y * axis_y + error_z * axis_z, softness.bias_rate, softness.mass_scale, softness.impulse_scale, false);
	}
	write_angular_row(joint, hinge_x, hinge_y, hinge_z);
	blend_point_impulse(joint, bodies);
	solve_drive(joint, bodies, context, mode, angle);
}

//==============================================================================
/// 경첩의 각도. (A 의 y 축에서 B 의 y 축까지, x 축 둘레로)
//==============================================================================
pub(crate) fn compute_hinge_angle(work: &[f64]) -> f64 {
	let sine = work[WORK_AXIS_B + 3] * work[WORK_AXIS_A + 6] + work[WORK_AXIS_B + 4] * work[WORK_AXIS_A + 7] + work[WORK_AXIS_B + 5] * work[WORK_AXIS_A + 8];
	let cosine = work[WORK_AXIS_B + 3] * work[WORK_AXIS_A + 3] + work[WORK_AXIS_B + 4] * work[WORK_AXIS_A + 4] + work[WORK_AXIS_B + 5] * work[WORK_AXIS_A + 5];
	PhysicsMath2D::compute_atan2(sine, cosine)
}

//==============================================================================
/// A 의 y, z 축 방향으로 어긋난 자리를 없애기. (축 하나만 남기는 이음매, isLocked 면 돌림도 묶은 채로, 충격 칸 1, 2)
//==============================================================================
fn solve_side_rows(joint: &mut Joint3D, bodies: &mut [f64], context: &StepContext3D, mode: u8, is_locked: bool) {
	let softness = context.joint_softness;
	for axis in 1..3 {
		let slot = WORK_AXIS_A + axis * 3;
		let axis_x = joint.work[slot];
		let axis_y = joint.work[slot + 1];
		let axis_z = joint.work[slot + 2];
		let error = joint.work[WORK_SEPARATION] * axis_x + joint.work[WORK_SEPARATION + 1] * axis_y + joint.work[WORK_SEPARATION + 2] * axis_z;
		write_linear_row(&mut joint.work, axis_x, axis_y, axis_z);
		if is_locked {
			blend_angular_impulse(joint, bodies);
		}
		solve_equality_row(joint, bodies, mode, axis, error, softness.bias_rate, softness.mass_scale, softness.impulse_scale, false);
	}
}

//==============================================================================
/// 두 닻의 x 축 위 거리.
//==============================================================================
pub(crate) fn compute_axis_translation(work: &[f64]) -> f64 {
	work[WORK_SEPARATION] * work[WORK_AXIS_A] + work[WORK_SEPARATION + 1] * work[WORK_AXIS_A + 1] + work[WORK_SEPARATION + 2] * work[WORK_AXIS_A + 2]
}

//==============================================================================
/// 두 닻 사이 거리.
//==============================================================================
pub(crate) fn compute_anchor_distance(work: &[f64]) -> f64 {
	(work[WORK_SEPARATION] * work[WORK_SEPARATION] + work[WORK_SEPARATION + 1] * work[WORK_SEPARATION + 1] + work[WORK_SEPARATION + 2] * work[WORK_SEPARATION + 2]).sqrt()
}

//==============================================================================
/// 바퀴가 꺾인 각도. (A 의 z 축에서 B 의 z 축까지, A 의 x 축 둘레로)
//==============================================================================
pub(crate) fn compute_steering_angle(work: &[f64]) -> f64 {
	let sine = -(work[WORK_AXIS_B + 6] * work[WORK_AXIS_A + 3] + work[WORK_AXIS_B + 7] * work[WORK_AXIS_A + 4] + work[WORK_AXIS_B + 8] * work[WORK_AXIS_A + 5]);
	let cosine = work[WORK_AXIS_B + 6] * work[WORK_AXIS_A + 6] + work[WORK_AXIS_B + 7] * work[WORK_AXIS_A + 7] + work[WORK_AXIS_B + 8] * work[WORK_AXIS_A + 8];
	PhysicsMath2D::compute_atan2(sine, cosine)
}

//==============================================================================
/// 미닫이 이음매. (x 축으로만 옮겨 간다)
//==============================================================================
fn solve_slider_joint(joint: &mut Joint3D, bodies: &mut [f64], context: &StepContext3D, mode: u8) {
	let translation = compute_axis_translation(&joint.work);
	let axis_x = joint.work[WORK_AXIS_A];
	let axis_y = joint.work[WORK_AXIS_A + 1];
	let axis_z = joint.work[WORK_AXIS_A + 2];
	solve_angular_lock(joint, bodies, mode, false);
	compute_angular_mass(joint, bodies);
	solve_side_rows(joint, bodies, context, mode, true);
	write_linear_row(&mut joint.work, axis_x, axis_y, axis_z);
	blend_angular_impulse(joint, bodies);
	solve_drive(joint, bodies, context, mode, translation);
}

//==============================================================================
/// 바퀴 이음매. (A 의 x 축으로 오르내리고 그 둘레로 꺾이며, B 의 z 축으로 구른다)
//==============================================================================
fn solve_wheel_joint(joint: &mut Joint3D, bodies: &mut [f64], context: &StepContext3D, mode: u8) {
	let axis_x = joint.work[WORK_AXIS_A];
	let axis_y = joint.work[WORK_AXIS_A + 1];
	let axis_z = joint.work[WORK_AXIS_A + 2];
	let spin_x = joint.work[WORK_AXIS_B + 6];
	let spin_y = joint.work[WORK_AXIS_B + 7];
	let spin_z = joint.work[WORK_AXIS_B + 8];

	// 구르는 모터.
	if joint.enable_motor {
		let maximum_impulse = context.sub_step_time * joint.max_motor_torque;
		write_angular_row(joint, spin_x, spin_y, spin_z);
		solve_row(joint, bodies, mode, 7, -joint.motor_speed, 1.0, 0.0, -maximum_impulse, maximum_impulse);
	}

	// 꺾임. (A 의 z 축에서 구르는 축까지의 각도를 목표에 맞춘다)
	let steering = compute_steering_angle(&joint.work);
	let steering_softness = joint.angular_softness;
	write_angular_row(joint, axis_x, axis_y, axis_z);
	solve_equality_row(joint, bodies, mode, 3, steering - joint.steering_angle, steering_softness.bias_rate, steering_softness.mass_scale, steering_softness.impulse_scale, joint.angular_hertz > 0.0);

	// 구르는 축은 오르내림 축에 수직이다.
	let softness = context.joint_softness;
	let tilt = spin_x * axis_x + spin_y * axis_y + spin_z * axis_z;
	write_angular_row(joint, spin_y * axis_z - spin_z * axis_y, spin_z * axis_x - spin_x * axis_z, spin_x * axis_y - spin_y * axis_x);
	solve_equality_row(joint, bodies, mode, 4, tilt, softness.bias_rate, softness.mass_scale, softness.impulse_scale, false);

	// 오르내림 용수철과 한도.
	let translation = compute_axis_translation(&joint.work);
	write_linear_row(&mut joint.work, axis_x, axis_y, axis_z);
	if joint.enable_spring {
		let spring_softness = joint.spring_softness;
		solve_row(joint, bodies, mode, 6, spring_softness.bias_rate * (translation - joint.spring_target), spring_softness.mass_scale, spring_softness.impulse_scale, -f64::MAX, f64::MAX);
	}
	if joint.enable_limit {
		solve_limit_row(joint, bodies, context, mode, 8, translation - joint.lower_limit);
		negate_row(&mut joint.work);
		solve_limit_row(joint, bodies, context, mode, 9, joint.upper_limit - translation);
	}
	solve_side_rows(joint, bodies, context, mode, false);
}

//==============================================================================
/// 모터와 마우스 이음매. (돌림 용수철, 각속도, 자리 용수철, 속도를 차례로, 힘은 벡터의 길이로 자른다)
//==============================================================================
fn solve_motor_joint(joint: &mut Joint3D, bodies: &mut [f64], context: &StepContext3D, mode: u8) {
	let is_mouse = joint.joint_type == JointType3D::Mouse;
	let sub_step_time = context.sub_step_time;
	// 마우스 이음매는 목표 돌림 없이 도는 속도만 누그러뜨린다.
	let has_angular_spring = is_mouse || (joint.angular_hertz > 0.0 && joint.max_spring_torque > 0.0);
	if has_angular_spring || joint.max_motor_torque > 0.0 {
		compute_angular_mass(joint, bodies);
	}
	if has_angular_spring {
		let softness = joint.angular_softness;
		joint.work[WORK_ROW] = 0.0;
		joint.work[WORK_ROW + 1] = 0.0;
		joint.work[WORK_ROW + 2] = 0.0;
		if !is_mouse {
			write_rotation_error(&mut joint.work);
			for axis in 0..3 {
				joint.work[WORK_ROW + axis] *= softness.bias_rate;
			}
		}
		let maximum_impulse = if is_mouse {
			f64::INFINITY
		}
		else {
			sub_step_time * joint.max_spring_torque
		};
		solve_vector_block(joint, bodies, mode, 3, true, softness.mass_scale, softness.impulse_scale, maximum_impulse);
	}
	if joint.max_motor_torque > 0.0 {
		joint.work[WORK_ROW] = -joint.motor_angular_velocity_x;
		joint.work[WORK_ROW + 1] = -joint.motor_angular_velocity_y;
		joint.work[WORK_ROW + 2] = -joint.motor_angular_velocity_z;
		solve_vector_block(joint, bodies, mode, 9, true, 1.0, 0.0, sub_step_time * joint.max_motor_torque);
	}
	let has_linear_spring = joint.linear_hertz > 0.0 && joint.max_spring_force > 0.0;
	if has_linear_spring || joint.max_motor_force > 0.0 {
		// A 도 B 의 닻 자리에서 힘을 받는다. (떨어져 있어도 두 힘이 한 점에서 맞서 저절로 돌지 않는다)
		joint.mass = [0.0; 6];
		add_point_mass(bodies, joint.solver_offset_a, joint.work[WORK_SEPARATION] + joint.work[WORK_ARM_A], joint.work[WORK_SEPARATION + 1] + joint.work[WORK_ARM_A + 1], joint.work[WORK_SEPARATION + 2] + joint.work[WORK_ARM_A + 2], &mut joint.mass);
		add_point_mass(bodies, joint.solver_offset_b, joint.work[WORK_ARM_B], joint.work[WORK_ARM_B + 1], joint.work[WORK_ARM_B + 2], &mut joint.mass);
		add_locked_mass(joint);
		invert_joint_mass(&mut joint.mass, &mut joint.inverse_mass);
	}
	if has_linear_spring {
		let softness = joint.linear_softness;
		for axis in 0..3 {
			joint.work[WORK_ROW + axis] = softness.bias_rate * joint.work[WORK_SEPARATION + axis];
		}
		solve_vector_block(joint, bodies, mode, 0, false, softness.mass_scale, softness.impulse_scale, sub_step_time * joint.max_spring_force);
	}
	if joint.max_motor_force > 0.0 {
		joint.work[WORK_ROW] = -joint.motor_velocity_x;
		joint.work[WORK_ROW + 1] = -joint.motor_velocity_y;
		joint.work[WORK_ROW + 2] = -joint.motor_velocity_z;
		solve_vector_block(joint, bodies, mode, 6, false, 1.0, 0.0, sub_step_time * joint.max_motor_force);
	}
}

//==============================================================================
/// 두 틀의 어긋난 돌림 쓰기. (축 x 각도, 풀 줄의 앞 세 칸에, 반 바퀴까지 바르다)
//==============================================================================
fn write_rotation_error(work: &mut [f64; 37]) {
	let mut sine_x = 0.0;
	let mut sine_y = 0.0;
	let mut sine_z = 0.0;
	let mut trace = 0.0;
	for axis in 0..3 {
		let first = WORK_AXIS_A + axis * 3;
		let second = WORK_AXIS_B + axis * 3;
		sine_x += 0.5 * (work[first + 1] * work[second + 2] - work[first + 2] * work[second + 1]);
		sine_y += 0.5 * (work[first + 2] * work[second] - work[first] * work[second + 2]);
		sine_z += 0.5 * (work[first] * work[second + 1] - work[first + 1] * work[second]);
		trace += work[first] * work[second] + work[first + 1] * work[second + 1] + work[first + 2] * work[second + 2];
	}
	let sine = f64::sqrt(sine_x * sine_x + sine_y * sine_y + sine_z * sine_z);
	let cosine = 0.5 * (trace - 1.0);
	if sine > 1e-9 {
		let scale = PhysicsMath2D::compute_atan2(sine, cosine) / sine;
		work[WORK_ROW] = sine_x * scale;
		work[WORK_ROW + 1] = sine_y * scale;
		work[WORK_ROW + 2] = sine_z * scale;
		return;
	}
	work[WORK_ROW] = sine_x;
	work[WORK_ROW + 1] = sine_y;
	work[WORK_ROW + 2] = sine_z;
	if cosine > 0.0 {
		return;
	}
	// 꼭 반 바퀴. (사인이 0 이라, 돌림 행렬 2aa - 1 의 가장 큰 열에서 축을 얻는다)
	let mut best_axis = 0;
	let mut best_diagonal = -1.0;
	for axis in 0..3 {
		let diagonal = work[WORK_AXIS_A + axis] * work[WORK_AXIS_B + axis] + work[WORK_AXIS_A + 3 + axis] * work[WORK_AXIS_B + 3 + axis] + work[WORK_AXIS_A + 6 + axis] * work[WORK_AXIS_B + 6 + axis];
		if diagonal > best_diagonal {
			best_diagonal = diagonal;
			best_axis = axis;
		}
	}
	let scale = std::f64::consts::PI / f64::sqrt(2.0 * (best_diagonal + 1.0));
	for axis in 0..3 {
		let element = work[WORK_AXIS_A + best_axis] * work[WORK_AXIS_B + axis] + work[WORK_AXIS_A + 3 + best_axis] * work[WORK_AXIS_B + 3 + axis] + work[WORK_AXIS_A + 6 + best_axis] * work[WORK_AXIS_B + 6 + axis];
		let unit = if axis == best_axis {
			1.0
		}
		else {
			0.0
		};
		work[WORK_ROW + axis] = scale * (element + unit);
	}
}

//==============================================================================
/// 세 방향을 함께 풀고 충격의 길이를 자르기. (더할 속도는 풀 줄의 앞 세 칸, 유효 질량은 inverse_mass)
//==============================================================================
fn solve_vector_block(joint: &mut Joint3D, bodies: &mut [f64], mode: u8, slot: usize, is_angular: bool, mass_scale: f64, impulse_scale: f64, maximum_impulse: f64) {
	let offset_a = joint.solver_offset_a;
	let offset_b = joint.solver_offset_b;
	let mut arm_ax = 0.0;
	let mut arm_ay = 0.0;
	let mut arm_az = 0.0;
	let mut arm_bx = 0.0;
	let mut arm_by = 0.0;
	let mut arm_bz = 0.0;
	if !is_angular {
		arm_ax = joint.work[WORK_SEPARATION] + joint.work[WORK_ARM_A];
		arm_ay = joint.work[WORK_SEPARATION + 1] + joint.work[WORK_ARM_A + 1];
		arm_az = joint.work[WORK_SEPARATION + 2] + joint.work[WORK_ARM_A + 2];
		arm_bx = joint.work[WORK_ARM_B];
		arm_by = joint.work[WORK_ARM_B + 1];
		arm_bz = joint.work[WORK_ARM_B + 2];
	}
	let mut impulse_x = joint.impulses[slot];
	let mut impulse_y = joint.impulses[slot + 1];
	let mut impulse_z = joint.impulses[slot + 2];
	if mode != JOINT_MODE_WARM_START {
		let mut velocity_x = joint.work[WORK_ROW];
		let mut velocity_y = joint.work[WORK_ROW + 1];
		let mut velocity_z = joint.work[WORK_ROW + 2];
		if is_angular {
			velocity_x += bodies[offset_b + 3] - bodies[offset_a + 3];
			velocity_y += bodies[offset_b + 4] - bodies[offset_a + 4];
			velocity_z += bodies[offset_b + 5] - bodies[offset_a + 5];
		}
		else {
			velocity_x += bodies[offset_b] + (bodies[offset_b + 4] * arm_bz - bodies[offset_b + 5] * arm_by) - bodies[offset_a] - (bodies[offset_a + 4] * arm_az - bodies[offset_a + 5] * arm_ay);
			velocity_y += bodies[offset_b + 1] + (bodies[offset_b + 5] * arm_bx - bodies[offset_b + 3] * arm_bz) - bodies[offset_a + 1] - (bodies[offset_a + 5] * arm_ax - bodies[offset_a + 3] * arm_az);
			velocity_z += bodies[offset_b + 2] + (bodies[offset_b + 3] * arm_by - bodies[offset_b + 4] * arm_bx) - bodies[offset_a + 2] - (bodies[offset_a + 3] * arm_ay - bodies[offset_a + 4] * arm_ax);
		}
		let old_impulse_x = joint.impulses[slot];
		let old_impulse_y = joint.impulses[slot + 1];
		let old_impulse_z = joint.impulses[slot + 2];
		let mut new_impulse_x = old_impulse_x - mass_scale * (joint.inverse_mass[0] * velocity_x + joint.inverse_mass[3] * velocity_y + joint.inverse_mass[4] * velocity_z) - impulse_scale * old_impulse_x;
		let mut new_impulse_y = old_impulse_y - mass_scale * (joint.inverse_mass[3] * velocity_x + joint.inverse_mass[1] * velocity_y + joint.inverse_mass[5] * velocity_z) - impulse_scale * old_impulse_y;
		let mut new_impulse_z = old_impulse_z - mass_scale * (joint.inverse_mass[4] * velocity_x + joint.inverse_mass[5] * velocity_y + joint.inverse_mass[2] * velocity_z) - impulse_scale * old_impulse_z;
		let impulse_length = f64::sqrt(new_impulse_x * new_impulse_x + new_impulse_y * new_impulse_y + new_impulse_z * new_impulse_z);
		if impulse_length > maximum_impulse {
			let impulse_ratio = maximum_impulse / impulse_length;
			new_impulse_x *= impulse_ratio;
			new_impulse_y *= impulse_ratio;
			new_impulse_z *= impulse_ratio;
		}
		joint.impulses[slot] = new_impulse_x;
		joint.impulses[slot + 1] = new_impulse_y;
		joint.impulses[slot + 2] = new_impulse_z;
		impulse_x = new_impulse_x - old_impulse_x;
		impulse_y = new_impulse_y - old_impulse_y;
		impulse_z = new_impulse_z - old_impulse_z;
	}
	if is_angular {
		apply_solver_impulse(bodies, offset_a, -1.0, 0.0, 0.0, 0.0, impulse_x, impulse_y, impulse_z);
		apply_solver_impulse(bodies, offset_b, 1.0, 0.0, 0.0, 0.0, impulse_x, impulse_y, impulse_z);
		return;
	}
	apply_solver_impulse(bodies, offset_a, -1.0, impulse_x, impulse_y, impulse_z, arm_ay * impulse_z - arm_az * impulse_y, arm_az * impulse_x - arm_ax * impulse_z, arm_ax * impulse_y - arm_ay * impulse_x);
	apply_solver_impulse(bodies, offset_b, 1.0, impulse_x, impulse_y, impulse_z, arm_by * impulse_z - arm_bz * impulse_y, arm_bz * impulse_x - arm_bx * impulse_z, arm_bx * impulse_y - arm_by * impulse_x);
}

//==============================================================================
/// 몸 둘의 지금 자리에서 이음매의 틀 셈하기. (걸음 밖에서 각도와 자리를 물을 때)
//==============================================================================
pub(crate) fn measure_joint(joint: &mut Joint3D, body_a: &Body3D, body_b: &Body3D) {
	write_joint_frame(&mut joint.work, 0, joint.local_anchor_ax, joint.local_anchor_ay, joint.local_anchor_az, joint.local_rotation_ax, joint.local_rotation_ay, joint.local_rotation_az, joint.local_rotation_aw, body_a);
	write_joint_frame(&mut joint.work, 12, joint.local_anchor_bx, joint.local_anchor_by, joint.local_anchor_bz, joint.local_rotation_bx, joint.local_rotation_by, joint.local_rotation_bz, joint.local_rotation_bw, body_b);
	joint.work[WORK_SEPARATION] = body_b.center_x - body_a.center_x + joint.work[WORK_ARM_B] - joint.work[WORK_ARM_A];
	joint.work[WORK_SEPARATION + 1] = body_b.center_y - body_a.center_y + joint.work[WORK_ARM_B + 1] - joint.work[WORK_ARM_A + 1];
	joint.work[WORK_SEPARATION + 2] = body_b.center_z - body_a.center_z + joint.work[WORK_ARM_B + 2] - joint.work[WORK_ARM_A + 2];
}
