//==============================================================================
//! 2D 물리의 이음매. (거리, 경첩, 미닫이, 고정, 바퀴)
//! - 원본 src/physics2d/joint2d.js 와 같은 API, 같은 셈이다.
//! - 원본과 다른 점: 정의의 몸 아이디는 Option 이다. (원본은 null) 사용자 값은 PhysicsUserData2D(Rc<dyn Any>, 견줌은 같은 값을 가리키는지)다.
//==============================================================================
// 옮긴 원문: Box2D 3 의 셈에서 옮김, MIT, THIRD_PARTY_LICENSES.md
use crate::base::jsmath::{js_max, js_min};
use super::body2d::{Body2D, NO_INDEX};
use super::physicsid2d::{BodyId2D, JointId2D};
use super::physicsworld2d::PhysicsWorld2D;
use crate::base::physicsmath2d::{choose_number, choose_usable_number, is_usable_number, PhysicsMath2D};
use super::physicsuserdata2d::PhysicsUserData2D;
use crate::base::vector2::Vector2;
use super::solver2d::{read_solver_body, write_solver_velocity, SolverBody2D, StepContext2D};
use crate::base::softness::{make_softness, Softness};

/// 길이 한도의 기본 위쪽. (사실상 끝이 없다)
const HUGE_LENGTH: f64 = 1e18;

// 마우스 이음매가 도는 것을 누그러뜨리는 진동수와 감쇠비. (목표 각도 없이 속도만 줄인다)
const MOUSE_ANGULAR_HERTZ: f64 = 0.5;
const MOUSE_ANGULAR_DAMPING_RATIO: f64 = 0.1;
/// 준비 때 센 유효 질량을 지금의 몇 배까지 그대로 쓸지. (2 부터는 풀수록 어긋난다)
const AXIS_MASS_LIMIT: f64 = 1.5;

//==============================================================================
/// 이음매의 종류.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum JointType2D {
	/// 거리. (두 점 사이 길이를 지키거나 용수철, 밧줄)
	Distance = 0,
	/// 경첩. (한 점을 공유하고 돈다, 모터와 각도 한도)
	Hinge = 1,
	/// 미닫이. (돌지 않고 축 위로만 옮겨 간다, 서랍과 승강기)
	Slider = 2,
	/// 고정. (자리와 각도를 함께 묶는다, 부드럽게 할 수 있다)
	Weld = 3,
	/// 바퀴. (축 위에서 용수철로 오르내리고 돈다, 수레의 바퀴)
	Wheel = 4,
	/// 모터. (두 몸의 상대 속도와 상대 자리를 정한 힘 안에서 맞춘다)
	Motor = 5,
	/// 마우스. (몸의 한 점을 월드의 목표 자리로 부드럽게 끈다)
	Mouse = 6,
}

//==============================================================================
/// 거리 이음매 정의.
/// - enable_spring 이 false 면 두 닻 사이 길이를 단단히 지킨다. true 면 hertz, damping_ratio 의 용수철이고, hertz 가 0 이면 한도(min_length, max_length)만 남는 밧줄이다.
///
/// # 예제
/// 천장에 매단 추
/// ```rust
/// use vanilla::{BodyDefinition2D, BodyType2D, Circle2D, DistanceJointDefinition2D, PhysicsWorld2D, ShapeDefinition2D, Vector2, WorldDefinition2D};
///
/// let mut world = PhysicsWorld2D::new(&WorldDefinition2D::new(1.0));
/// let ceiling_id = world.create_body(&BodyDefinition2D::new());
/// let mut bob_definition = BodyDefinition2D::new();
/// bob_definition.body_type = BodyType2D::Dynamic;
/// bob_definition.position = Vector2::create(3.0, 0.0);
/// let bob_id = world.create_body(&bob_definition);
/// world.create_shape(bob_id, &ShapeDefinition2D::new(), Circle2D::create(Vector2::zero(), 0.25));
/// let mut joint_definition = DistanceJointDefinition2D::new();
/// joint_definition.body_id_a = Some(ceiling_id);
/// joint_definition.body_id_b = Some(bob_id);
/// joint_definition.length = 3.0;
/// world.create_distance_joint(&joint_definition);
/// for _ in 0..60 {
/// 	world.step(1.0 / 60.0, 4);
/// }
/// assert!((world[bob_id].get_position().length() - 3.0).abs() < 0.01);
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq)]
pub struct DistanceJointDefinition2D {
	/// 첫 몸.
	pub body_id_a: Option<BodyId2D>,
	/// 둘째 몸.
	pub body_id_b: Option<BodyId2D>,
	/// 첫 몸 기준 닻.
	pub local_anchor_a: Vector2,
	/// 둘째 몸 기준 닻.
	pub local_anchor_b: Vector2,
	/// 쉬는 길이. (기본 1)
	pub length: f64,
	/// 용수철로 할지. (기본 false)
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
	pub user_data: PhysicsUserData2D,
}

impl Default for DistanceJointDefinition2D {
	//==============================================================================
	/// 기본값. (new 와 같다)
	//==============================================================================
	fn default() -> DistanceJointDefinition2D {
		DistanceJointDefinition2D::new()
	}
}

impl DistanceJointDefinition2D {
	//==============================================================================
	/// 생성.
	///
	/// # 돌려줌
	/// 새 정의.
	//==============================================================================
	pub fn new() -> DistanceJointDefinition2D {
		DistanceJointDefinition2D {
			body_id_a: None,
			body_id_b: None,
			local_anchor_a: Vector2::zero(),
			local_anchor_b: Vector2::zero(),
			length: 1.0,
			enable_spring: false,
			hertz: 0.0,
			damping_ratio: 0.0,
			enable_limit: false,
			min_length: 0.0,
			max_length: HUGE_LENGTH,
			collide_connected: false,
			user_data: PhysicsUserData2D::default(),
		}
	}
}

//==============================================================================
/// 경첩 이음매 정의.
/// - 두 몸의 닻이 한 점에 겹치고 그 둘레로 돈다. 이음매 각도는 (B 의 돌림 - A 의 돌림 - reference_angle) 이다.
///
/// # 예제
/// 모터로 도는 바퀴
/// ```rust
/// use vanilla::{BodyDefinition2D, BodyType2D, Circle2D, HingeJointDefinition2D, PhysicsWorld2D, ShapeDefinition2D, Vector2, WorldDefinition2D};
///
/// let mut world = PhysicsWorld2D::new(&WorldDefinition2D::new(1.0));
/// let ground_id = world.create_body(&BodyDefinition2D::new());
/// let mut wheel_definition = BodyDefinition2D::new();
/// wheel_definition.body_type = BodyType2D::Dynamic;
/// let wheel_id = world.create_body(&wheel_definition);
/// world.create_shape(wheel_id, &ShapeDefinition2D::new(), Circle2D::create(Vector2::zero(), 0.5));
/// let mut joint_definition = HingeJointDefinition2D::new();
/// joint_definition.body_id_a = Some(ground_id);
/// joint_definition.body_id_b = Some(wheel_id);
/// joint_definition.enable_motor = true;
/// joint_definition.motor_speed = 2.0;
/// joint_definition.max_motor_torque = 100.0;
/// world.create_hinge_joint(&joint_definition);
/// for _ in 0..30 {
/// 	world.step(1.0 / 60.0, 4);
/// }
/// assert!((world[wheel_id].get_angular_velocity() - 2.0).abs() < 1e-6);
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq)]
pub struct HingeJointDefinition2D {
	/// 첫 몸.
	pub body_id_a: Option<BodyId2D>,
	/// 둘째 몸.
	pub body_id_b: Option<BodyId2D>,
	/// 첫 몸 기준 닻.
	pub local_anchor_a: Vector2,
	/// 둘째 몸 기준 닻.
	pub local_anchor_b: Vector2,
	/// 이음매 각도 0 일 때 B 와 A 의 돌림 차이. (라디안)
	pub reference_angle: f64,
	/// 각도 용수철을 쓸지. (target_angle 쪽으로)
	pub enable_spring: bool,
	/// 용수철 진동수. (헤르츠)
	pub hertz: f64,
	/// 용수철 감쇠비.
	pub damping_ratio: f64,
	/// 용수철이 끄는 이음매 각도. (라디안, 기본 0)
	pub target_angle: f64,
	/// 모터를 쓸지.
	pub enable_motor: bool,
	/// 모터의 가장 큰 돌림힘.
	pub max_motor_torque: f64,
	/// 모터 각속도. (초당 라디안)
	pub motor_speed: f64,
	/// 각도 한도를 쓸지.
	pub enable_limit: bool,
	/// 가장 작은 이음매 각도. (라디안)
	pub lower_angle: f64,
	/// 가장 큰 이음매 각도. (라디안)
	pub upper_angle: f64,
	/// 두 몸끼리 부딪힐지. (기본 false)
	pub collide_connected: bool,
	/// 사용자 값.
	pub user_data: PhysicsUserData2D,
}

impl Default for HingeJointDefinition2D {
	//==============================================================================
	/// 기본값. (new 와 같다)
	//==============================================================================
	fn default() -> HingeJointDefinition2D {
		HingeJointDefinition2D::new()
	}
}

impl HingeJointDefinition2D {
	//==============================================================================
	/// 생성.
	///
	/// # 돌려줌
	/// 새 정의.
	//==============================================================================
	pub fn new() -> HingeJointDefinition2D {
		HingeJointDefinition2D {
			body_id_a: None,
			body_id_b: None,
			local_anchor_a: Vector2::zero(),
			local_anchor_b: Vector2::zero(),
			reference_angle: 0.0,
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
			user_data: PhysicsUserData2D::default(),
		}
	}

	//==============================================================================
	/// 월드의 닻에서 두 몸의 닻과 기준 각도 셈하기. (body_id_a, body_id_b 를 먼저 넣는다, 지금 두 몸의 자리에서 이음매 각도가 0 이 된다)
	///
	/// # 인자
	/// - `world`: 두 몸이 든 월드.
	/// - `anchor`: 닻. (월드)
	//==============================================================================
	pub fn set_world_frame(&mut self, world: &PhysicsWorld2D, anchor: Vector2) {
		if let Some(frame) = compute_world_frame(world, self.body_id_a, self.body_id_b, anchor, Vector2::zero()) {
			(self.local_anchor_a, self.local_anchor_b, self.reference_angle, _) = frame;
		}
	}
}

//==============================================================================
/// 미닫이 이음매 정의.
/// - 두 몸이 서로 돌지 않고 B 의 닻이 A 의 축(local_axis_a) 위로만 옮겨 간다. 이음매 자리는 축을 따라 A 의 닻에서 B 의 닻까지다. 서랍과 승강기에 쓴다.
///
/// # 예제
/// 모터로 오르는 승강기
/// ```rust
/// use vanilla::{BodyDefinition2D, BodyType2D, PhysicsWorld2D, Polygon2D, ShapeDefinition2D, SliderJointDefinition2D, Vector2, WorldDefinition2D};
///
/// let mut world = PhysicsWorld2D::new(&WorldDefinition2D::new(1.0));
/// let shaft_id = world.create_body(&BodyDefinition2D::new());
/// let mut lift_definition = BodyDefinition2D::new();
/// lift_definition.body_type = BodyType2D::Dynamic;
/// let lift_id = world.create_body(&lift_definition);
/// world.create_shape(lift_id, &ShapeDefinition2D::new(), Polygon2D::make_box(1.0, 0.1));
/// let mut joint_definition = SliderJointDefinition2D::new();
/// joint_definition.body_id_a = Some(shaft_id);
/// joint_definition.body_id_b = Some(lift_id);
/// joint_definition.set_world_frame(&world, Vector2::zero(), Vector2::create(0.0, -1.0));
/// joint_definition.enable_motor = true;
/// joint_definition.motor_speed = 2.0;
/// joint_definition.max_motor_force = 100.0;
/// joint_definition.enable_limit = true;
/// joint_definition.upper_translation = 1.5;
/// let joint_id = world.create_slider_joint(&joint_definition).expect("joint");
/// for _ in 0..90 {
/// 	world.step(1.0 / 60.0, 4);
/// }
/// assert!((world.get_joint_translation(joint_id) - 1.5).abs() < 0.01);
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq)]
pub struct SliderJointDefinition2D {
	/// 첫 몸.
	pub body_id_a: Option<BodyId2D>,
	/// 둘째 몸.
	pub body_id_b: Option<BodyId2D>,
	/// 첫 몸 기준 닻.
	pub local_anchor_a: Vector2,
	/// 둘째 몸 기준 닻.
	pub local_anchor_b: Vector2,
	/// 첫 몸 기준 축. (길이는 맞춘다, 기본 (1, 0) 은 화면의 오른쪽)
	pub local_axis_a: Vector2,
	/// 묶을 때 B 와 A 의 돌림 차이. (라디안)
	pub reference_angle: f64,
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
	pub user_data: PhysicsUserData2D,
}

impl Default for SliderJointDefinition2D {
	//==============================================================================
	/// 기본값. (new 와 같다)
	//==============================================================================
	fn default() -> SliderJointDefinition2D {
		SliderJointDefinition2D::new()
	}
}

impl SliderJointDefinition2D {
	//==============================================================================
	/// 생성. (모터, 한도, 용수철 없음)
	///
	/// # 돌려줌
	/// 새 정의.
	//==============================================================================
	pub fn new() -> SliderJointDefinition2D {
		SliderJointDefinition2D {
			body_id_a: None,
			body_id_b: None,
			local_anchor_a: Vector2::zero(),
			local_anchor_b: Vector2::zero(),
			local_axis_a: Vector2::create(1.0, 0.0),
			reference_angle: 0.0,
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
			user_data: PhysicsUserData2D::default(),
		}
	}

	//==============================================================================
	/// 월드의 닻과 축에서 두 몸의 틀 셈하기. (body_id_a, body_id_b 를 먼저 넣는다, 지금 두 몸의 자리에서 이음매 자리가 0 이 된다)
	///
	/// # 인자
	/// - `world`: 두 몸이 든 월드.
	/// - `anchor`: 닻. (월드)
	/// - `axis`: 옮겨 가는 축. (월드)
	//==============================================================================
	pub fn set_world_frame(&mut self, world: &PhysicsWorld2D, anchor: Vector2, axis: Vector2) {
		if let Some(frame) = compute_world_frame(world, self.body_id_a, self.body_id_b, anchor, axis) {
			(self.local_anchor_a, self.local_anchor_b, self.reference_angle, self.local_axis_a) = frame;
		}
	}
}

//==============================================================================
/// 고정 이음매 정의.
/// - 헤르츠가 0 이면 단단히 묶는다. 0 보다 크면 그 진동수의 용수철로 휜다. (나뭇가지, 출렁이는 다리)
///
/// # 예제
/// 두 상자를 붙이기
/// ```rust
/// use vanilla::{BodyDefinition2D, BodyType2D, PhysicsWorld2D, Polygon2D, ShapeDefinition2D, Vector2, WeldJointDefinition2D, WorldDefinition2D};
///
/// let mut world = PhysicsWorld2D::new(&WorldDefinition2D::new(1.0));
/// let first_id = world.create_body(&BodyDefinition2D::new());
/// let mut second_definition = BodyDefinition2D::new();
/// second_definition.body_type = BodyType2D::Dynamic;
/// second_definition.position = Vector2::create(1.0, 0.0);
/// let second_id = world.create_body(&second_definition);
/// world.create_shape(second_id, &ShapeDefinition2D::new(), Polygon2D::make_box(0.5, 0.5));
/// let mut joint_definition = WeldJointDefinition2D::new();
/// joint_definition.body_id_a = Some(first_id);
/// joint_definition.body_id_b = Some(second_id);
/// joint_definition.local_anchor_a = Vector2::create(0.5, 0.0);
/// joint_definition.local_anchor_b = Vector2::create(-0.5, 0.0);
/// world.create_weld_joint(&joint_definition);
/// for _ in 0..60 {
/// 	world.step(1.0 / 60.0, 4);
/// }
/// assert!(world[second_id].get_position().y.abs() < 0.01);
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq)]
pub struct WeldJointDefinition2D {
	/// 첫 몸.
	pub body_id_a: Option<BodyId2D>,
	/// 둘째 몸.
	pub body_id_b: Option<BodyId2D>,
	/// 첫 몸 기준 닻.
	pub local_anchor_a: Vector2,
	/// 둘째 몸 기준 닻.
	pub local_anchor_b: Vector2,
	/// 묶을 때 B 와 A 의 돌림 차이. (라디안)
	pub reference_angle: f64,
	/// 자리 용수철 진동수. (0 이면 단단함)
	pub linear_hertz: f64,
	/// 자리 용수철 감쇠비.
	pub linear_damping_ratio: f64,
	/// 각도 용수철 진동수. (0 이면 단단함)
	pub angular_hertz: f64,
	/// 각도 용수철 감쇠비.
	pub angular_damping_ratio: f64,
	/// 두 몸끼리 부딪힐지. (기본 false)
	pub collide_connected: bool,
	/// 사용자 값.
	pub user_data: PhysicsUserData2D,
}

impl Default for WeldJointDefinition2D {
	//==============================================================================
	/// 기본값. (new 와 같다)
	//==============================================================================
	fn default() -> WeldJointDefinition2D {
		WeldJointDefinition2D::new()
	}
}

impl WeldJointDefinition2D {
	//==============================================================================
	/// 생성.
	///
	/// # 돌려줌
	/// 새 정의.
	//==============================================================================
	pub fn new() -> WeldJointDefinition2D {
		WeldJointDefinition2D {
			body_id_a: None,
			body_id_b: None,
			local_anchor_a: Vector2::zero(),
			local_anchor_b: Vector2::zero(),
			reference_angle: 0.0,
			linear_hertz: 0.0,
			linear_damping_ratio: 0.0,
			angular_hertz: 0.0,
			angular_damping_ratio: 0.0,
			collide_connected: false,
			user_data: PhysicsUserData2D::default(),
		}
	}

	//==============================================================================
	/// 월드의 닻에서 두 몸의 닻과 기준 각도 셈하기. (body_id_a, body_id_b 를 먼저 넣는다, 지금 두 몸의 자리에서 이음매 각도가 0 이 된다)
	///
	/// # 인자
	/// - `world`: 두 몸이 든 월드.
	/// - `anchor`: 닻. (월드)
	//==============================================================================
	pub fn set_world_frame(&mut self, world: &PhysicsWorld2D, anchor: Vector2) {
		if let Some(frame) = compute_world_frame(world, self.body_id_a, self.body_id_b, anchor, Vector2::zero()) {
			(self.local_anchor_a, self.local_anchor_b, self.reference_angle, _) = frame;
		}
	}
}

//==============================================================================
/// 바퀴 이음매 정의.
/// - B 의 닻이 A 의 축(local_axis_a) 위에만 있고 축을 따라 용수철로 오르내린다. B 는 자유롭게 돌고 모터로 돌릴 수 있다.
///
/// # 예제
/// 수레 바퀴
/// ```rust
/// use vanilla::{Vector2, WheelJointDefinition2D};
///
/// let mut joint_definition = WheelJointDefinition2D::new();
/// joint_definition.local_axis_a = Vector2::create(0.0, 1.0);
/// joint_definition.hertz = 4.0;
/// joint_definition.enable_motor = true;
/// joint_definition.motor_speed = 10.0;
/// assert!(joint_definition.enable_spring);
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq)]
pub struct WheelJointDefinition2D {
	/// 차체 몸.
	pub body_id_a: Option<BodyId2D>,
	/// 바퀴 몸.
	pub body_id_b: Option<BodyId2D>,
	/// 차체 기준 닻.
	pub local_anchor_a: Vector2,
	/// 바퀴 기준 닻.
	pub local_anchor_b: Vector2,
	/// 차체 기준 오르내림 축. (단위 길이로 맞춘다)
	pub local_axis_a: Vector2,
	/// 축 용수철을 쓸지. (기본 true)
	pub enable_spring: bool,
	/// 용수철 진동수. (기본 1)
	pub hertz: f64,
	/// 용수철 감쇠비. (기본 0.7)
	pub damping_ratio: f64,
	/// 모터를 쓸지.
	pub enable_motor: bool,
	/// 모터의 가장 큰 돌림힘.
	pub max_motor_torque: f64,
	/// 모터 각속도. (초당 라디안)
	pub motor_speed: f64,
	/// 축 위 자리 한도를 쓸지.
	pub enable_limit: bool,
	/// 가장 작은 축 위 자리.
	pub lower_translation: f64,
	/// 가장 큰 축 위 자리.
	pub upper_translation: f64,
	/// 두 몸끼리 부딪힐지. (기본 false)
	pub collide_connected: bool,
	/// 사용자 값.
	pub user_data: PhysicsUserData2D,
}

impl Default for WheelJointDefinition2D {
	//==============================================================================
	/// 기본값. (new 와 같다)
	//==============================================================================
	fn default() -> WheelJointDefinition2D {
		WheelJointDefinition2D::new()
	}
}

impl WheelJointDefinition2D {
	//==============================================================================
	/// 생성.
	///
	/// # 돌려줌
	/// 새 정의.
	//==============================================================================
	pub fn new() -> WheelJointDefinition2D {
		WheelJointDefinition2D {
			body_id_a: None,
			body_id_b: None,
			local_anchor_a: Vector2::zero(),
			local_anchor_b: Vector2::zero(),
			local_axis_a: Vector2::create(0.0, 1.0),
			enable_spring: true,
			hertz: 1.0,
			damping_ratio: 0.7,
			enable_motor: false,
			max_motor_torque: 0.0,
			motor_speed: 0.0,
			enable_limit: false,
			lower_translation: 0.0,
			upper_translation: 0.0,
			collide_connected: false,
			user_data: PhysicsUserData2D::default(),
		}
	}

	//==============================================================================
	/// 월드의 닻과 축에서 두 몸의 틀 셈하기. (body_id_a, body_id_b 를 먼저 넣는다, 지금 두 몸의 자리에서 이음매 자리가 0 이 된다)
	///
	/// # 인자
	/// - `world`: 두 몸이 든 월드.
	/// - `anchor`: 닻. (월드)
	/// - `axis`: 옮겨 가는 축. (월드)
	//==============================================================================
	pub fn set_world_frame(&mut self, world: &PhysicsWorld2D, anchor: Vector2, axis: Vector2) {
		if let Some(frame) = compute_world_frame(world, self.body_id_a, self.body_id_b, anchor, axis) {
			(self.local_anchor_a, self.local_anchor_b, _, self.local_axis_a) = frame;
		}
	}
}

//==============================================================================
/// 모터 이음매 정의.
/// - A 에 대한 B 의 상대 속도(linear_velocity, motor_speed)와 상대 자리(용수철)를 정한 힘 안에서 맞춘다. 힘이 모자라면 밀린다.
/// - 속도 쪽은 max_motor_force, max_motor_torque 가 0 보다 클 때, 용수철 쪽은 linear_hertz, angular_hertz 가 0 보다 클 때 든다. 둘을 같이 쓸 수 있다.
/// - 속도를 0 으로 두고 힘만 주면 위에서 내려다보는 게임의 바닥 마찰이 된다. 용수철만 켜면 A 를 따라다니는 몸이 된다.
///
/// # 예제
/// 위에서 내려다보는 게임의 바닥 마찰
/// ```rust
/// use vanilla::{BodyDefinition2D, BodyType2D, Circle2D, MotorJointDefinition2D, PhysicsWorld2D, ShapeDefinition2D, Vector2, WorldDefinition2D};
///
/// let mut world_definition = WorldDefinition2D::new(1.0);
/// world_definition.gravity = Vector2::zero();
/// let mut world = PhysicsWorld2D::new(&world_definition);
/// let floor_id = world.create_body(&BodyDefinition2D::new());
/// let mut puck_definition = BodyDefinition2D::new();
/// puck_definition.body_type = BodyType2D::Dynamic;
/// puck_definition.linear_velocity = Vector2::create(4.0, 0.0);
/// let puck_id = world.create_body(&puck_definition);
/// world.create_shape(puck_id, &ShapeDefinition2D::new(), Circle2D::create(Vector2::zero(), 0.5));
/// let mut joint_definition = MotorJointDefinition2D::new();
/// joint_definition.body_id_a = Some(floor_id);
/// joint_definition.body_id_b = Some(puck_id);
/// joint_definition.max_motor_force = world[puck_id].get_mass() * 5.0;
/// joint_definition.max_motor_torque = 1.0;
/// world.create_motor_joint(&joint_definition);
/// for _ in 0..60 {
/// 	world.step(1.0 / 60.0, 4);
/// }
/// assert!(world[puck_id].get_linear_velocity().x.abs() < 0.001);
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq)]
pub struct MotorJointDefinition2D {
	/// 첫 몸. (기준)
	pub body_id_a: Option<BodyId2D>,
	/// 둘째 몸. (움직일 몸)
	pub body_id_b: Option<BodyId2D>,
	/// 첫 몸 기준 닻. (용수철이 끄는 자리)
	pub local_anchor_a: Vector2,
	/// 둘째 몸 기준 닻. (힘을 받는 자리)
	pub local_anchor_b: Vector2,
	/// 각도 용수철이 맞추는 B 와 A 의 돌림 차이. (라디안)
	pub reference_angle: f64,
	/// A 에 대한 B 의 속도. (월드 방향, A 가 돌면 A 의 그 자리가 움직이는 속도에서 잰다)
	pub linear_velocity: Vector2,
	/// 속도를 맞추는 가장 큰 힘. (0 이면 맞추지 않음)
	pub max_motor_force: f64,
	/// A 에 대한 B 의 각속도. (초당 라디안)
	pub motor_speed: f64,
	/// 각속도를 맞추는 가장 큰 돌림힘. (0 이면 맞추지 않음)
	pub max_motor_torque: f64,
	/// 자리 용수철 진동수. (0 이면 용수철 없음)
	pub linear_hertz: f64,
	/// 자리 용수철 감쇠비.
	pub linear_damping_ratio: f64,
	/// 자리 용수철의 가장 큰 힘. (기본은 끝없음)
	pub max_spring_force: f64,
	/// 각도 용수철 진동수. (0 이면 용수철 없음)
	pub angular_hertz: f64,
	/// 각도 용수철 감쇠비.
	pub angular_damping_ratio: f64,
	/// 각도 용수철의 가장 큰 돌림힘. (기본은 끝없음)
	pub max_spring_torque: f64,
	/// 두 몸끼리 부딪힐지. (기본 false)
	pub collide_connected: bool,
	/// 사용자 값.
	pub user_data: PhysicsUserData2D,
}

impl Default for MotorJointDefinition2D {
	//==============================================================================
	/// 기본값. (new 와 같다)
	//==============================================================================
	fn default() -> MotorJointDefinition2D {
		MotorJointDefinition2D::new()
	}
}

impl MotorJointDefinition2D {
	//==============================================================================
	/// 생성.
	///
	/// # 돌려줌
	/// 새 정의.
	//==============================================================================
	pub fn new() -> MotorJointDefinition2D {
		MotorJointDefinition2D {
			body_id_a: None,
			body_id_b: None,
			local_anchor_a: Vector2::zero(),
			local_anchor_b: Vector2::zero(),
			reference_angle: 0.0,
			linear_velocity: Vector2::zero(),
			max_motor_force: 0.0,
			motor_speed: 0.0,
			max_motor_torque: 0.0,
			linear_hertz: 0.0,
			linear_damping_ratio: 1.0,
			max_spring_force: f64::INFINITY,
			angular_hertz: 0.0,
			angular_damping_ratio: 1.0,
			max_spring_torque: f64::INFINITY,
			collide_connected: false,
			user_data: PhysicsUserData2D::default(),
		}
	}

	//==============================================================================
	/// 월드의 닻에서 두 몸의 닻과 기준 각도 셈하기. (body_id_a, body_id_b 를 먼저 넣는다, 용수철이 지금 두 몸의 자리를 지키게 된다)
	///
	/// # 인자
	/// - `world`: 두 몸이 든 월드.
	/// - `anchor`: 닻. (월드)
	//==============================================================================
	pub fn set_world_frame(&mut self, world: &PhysicsWorld2D, anchor: Vector2) {
		if let Some(frame) = compute_world_frame(world, self.body_id_a, self.body_id_b, anchor, Vector2::zero()) {
			(self.local_anchor_a, self.local_anchor_b, self.reference_angle, _) = frame;
		}
	}
}

//==============================================================================
/// 마우스 이음매 정의.
/// - B 의 닻을 월드의 목표 자리(target)로 용수철처럼 끈다. 마우스나 손가락으로 몸을 집어 옮길 때 쓴다. 순간 이동이 아니라 힘이라 벽에 걸리고 남을 민다.
/// - 잡을 때 set_world_frame 으로 잡은 자리를 정하고, 끄는 동안 Joint2D::set_target 으로 목표를 옮기고, 놓을 때 destroy_joint 로 없앤다.
/// - A 는 힘을 받지 않는다. 움직이지 않는 몸(땅)을 준다.
///
/// # 예제
/// 상자를 집어 옮기기
/// ```rust
/// use vanilla::{BodyDefinition2D, BodyType2D, MouseJointDefinition2D, PhysicsWorld2D, Polygon2D, ShapeDefinition2D, Vector2, WorldDefinition2D};
///
/// let mut world = PhysicsWorld2D::new(&WorldDefinition2D::new(1.0));
/// let ground_id = world.create_body(&BodyDefinition2D::new());
/// let mut box_definition = BodyDefinition2D::new();
/// box_definition.body_type = BodyType2D::Dynamic;
/// let box_id = world.create_body(&box_definition);
/// world.create_shape(box_id, &ShapeDefinition2D::new(), Polygon2D::make_box(0.5, 0.5));
/// let mut joint_definition = MouseJointDefinition2D::new();
/// joint_definition.body_id_a = Some(ground_id);
/// joint_definition.body_id_b = Some(box_id);
/// joint_definition.set_world_frame(&world, Vector2::create(0.0, 0.0));
/// let joint_id = world.create_mouse_joint(&joint_definition).expect("joint");
/// world.get_joint_mut(joint_id).expect("joint").set_target(Vector2::create(3.0, -2.0));
/// for _ in 0..120 {
/// 	world.step(1.0 / 60.0, 4);
/// }
/// assert!((world[box_id].get_position().x - 3.0).abs() < 0.05);
/// world.destroy_joint(joint_id);
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq)]
pub struct MouseJointDefinition2D {
	/// 첫 몸. (움직이지 않는 몸, 힘을 받지 않는다)
	pub body_id_a: Option<BodyId2D>,
	/// 둘째 몸. (끌 몸)
	pub body_id_b: Option<BodyId2D>,
	/// 둘째 몸 기준 닻. (잡은 자리)
	pub local_anchor_b: Vector2,
	/// 목표 자리. (월드)
	pub target: Vector2,
	/// 용수철 진동수. (기본 4, 클수록 바짝 따라온다, 0 이면 끌지 않음)
	pub hertz: f64,
	/// 용수철 감쇠비. (기본 1)
	pub damping_ratio: f64,
	/// 가장 큰 힘. (기본은 끝없음, 무거운 몸을 못 들게 하려면 정한다)
	pub max_force: f64,
	/// 두 몸끼리 부딪힐지. (기본 true)
	pub collide_connected: bool,
	/// 사용자 값.
	pub user_data: PhysicsUserData2D,
}

impl Default for MouseJointDefinition2D {
	//==============================================================================
	/// 기본값. (new 와 같다)
	//==============================================================================
	fn default() -> MouseJointDefinition2D {
		MouseJointDefinition2D::new()
	}
}

impl MouseJointDefinition2D {
	//==============================================================================
	/// 생성.
	///
	/// # 돌려줌
	/// 새 정의.
	//==============================================================================
	pub fn new() -> MouseJointDefinition2D {
		MouseJointDefinition2D {
			body_id_a: None,
			body_id_b: None,
			local_anchor_b: Vector2::zero(),
			target: Vector2::zero(),
			hertz: 4.0,
			damping_ratio: 1.0,
			max_force: f64::INFINITY,
			collide_connected: true,
			user_data: PhysicsUserData2D::default(),
		}
	}

	//==============================================================================
	/// 월드의 잡은 자리에서 닻과 목표 정하기. (body_id_b 를 먼저 넣는다)
	///
	/// # 인자
	/// - `world`: 몸이 든 월드.
	/// - `anchor`: 잡은 자리. (월드)
	//==============================================================================
	pub fn set_world_frame(&mut self, world: &PhysicsWorld2D, anchor: Vector2) {
		if let Some(body_b) = self.body_id_b.and_then(|body_id| world.get_body(body_id)) {
			self.local_anchor_b = body_b.get_local_point(anchor);
			self.target = anchor;
		}
	}
}

//==============================================================================
/// 월드의 닻과 축에서 두 몸의 틀 셈하기. (첫 몸 기준 닻, 둘째 몸 기준 닻, 기준 각도, 첫 몸 기준 축, 몸이 없으면 None)
//==============================================================================
fn compute_world_frame(world: &PhysicsWorld2D, body_id_a: Option<BodyId2D>, body_id_b: Option<BodyId2D>, anchor: Vector2, axis: Vector2) -> Option<(Vector2, Vector2, f64, Vector2)> {
	let body_a = world.get_body(body_id_a?)?;
	let body_b = world.get_body(body_id_b?)?;
	let rotation_a = body_a.get_rotation();
	let rotation_b = body_b.get_rotation();
	let reference_angle = compute_relative_angle(rotation_b.cosine, rotation_b.sine, rotation_a.cosine, rotation_a.sine);
	Some((body_a.get_local_point(anchor), body_b.get_local_point(anchor), reference_angle, body_a.get_local_vector(axis)))
}

//==============================================================================
/// 이음매. (두 몸을 잇는 구속 하나)
/// - PhysicsWorld2D::create_distance_joint 같은 함수로 만들고 get_joint(joint_id) 로 얻는다.
/// - 설정을 바꾸면 다음 걸음 앞에서 두 몸을 깨운다.
///
/// # 예제
/// 모터 속도 바꾸기
/// ```rust
/// use vanilla::{BodyDefinition2D, BodyType2D, HingeJointDefinition2D, PhysicsWorld2D, WorldDefinition2D};
///
/// let mut world = PhysicsWorld2D::new(&WorldDefinition2D::new(1.0));
/// let ground_id = world.create_body(&BodyDefinition2D::new());
/// let mut body_definition = BodyDefinition2D::new();
/// body_definition.body_type = BodyType2D::Dynamic;
/// let body_id = world.create_body(&body_definition);
/// let mut joint_definition = HingeJointDefinition2D::new();
/// joint_definition.body_id_a = Some(ground_id);
/// joint_definition.body_id_b = Some(body_id);
/// let joint_id = world.create_hinge_joint(&joint_definition).expect("joint");
/// let joint = world.get_joint_mut(joint_id).expect("joint");
/// joint.set_motor_enabled(true);
/// joint.set_max_motor_torque(10.0);
/// joint.set_motor_speed(-1.5);
/// assert!(joint.is_motor_enabled());
/// assert_eq!(joint.get_motor_speed(), -1.5);
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct Joint2D {
	pub(crate) id: JointId2D,
	pub(crate) joint_type: JointType2D,
	pub(crate) body_index_a: usize,
	pub(crate) body_index_b: usize,
	pub(crate) body_id_a: BodyId2D,
	pub(crate) body_id_b: BodyId2D,
	pub(crate) local_anchor_a_x: f64,
	pub(crate) local_anchor_a_y: f64,
	pub(crate) local_anchor_b_x: f64,
	pub(crate) local_anchor_b_y: f64,
	pub(crate) reference_angle: f64,
	pub(crate) collide_connected: bool,
	pub(crate) user_data: PhysicsUserData2D,
	pub(crate) is_wake_requested: bool,
	pub(crate) length: f64,
	pub(crate) min_length: f64,
	pub(crate) max_length: f64,
	pub(crate) enable_spring: bool,
	pub(crate) hertz: f64,
	pub(crate) damping_ratio: f64,
	pub(crate) enable_motor: bool,
	pub(crate) max_motor_torque: f64,
	pub(crate) motor_speed: f64,
	pub(crate) enable_limit: bool,
	pub(crate) spring_target: f64,
	pub(crate) lower_limit: f64,
	pub(crate) upper_limit: f64,
	pub(crate) linear_hertz: f64,
	pub(crate) linear_damping_ratio: f64,
	pub(crate) angular_hertz: f64,
	pub(crate) angular_damping_ratio: f64,
	pub(crate) local_axis_a_x: f64,
	pub(crate) local_axis_a_y: f64,
	pub(crate) motor_velocity_x: f64,
	pub(crate) motor_velocity_y: f64,
	pub(crate) max_motor_force: f64,
	pub(crate) max_spring_force: f64,
	pub(crate) max_spring_torque: f64,
	pub(crate) target_x: f64,
	pub(crate) target_y: f64,
	pub(crate) linear_impulse_x: f64,
	pub(crate) linear_impulse_y: f64,
	pub(crate) angular_impulse: f64,
	pub(crate) axial_impulse: f64,
	pub(crate) spring_impulse: f64,
	pub(crate) motor_impulse: f64,
	pub(crate) lower_impulse: f64,
	pub(crate) upper_impulse: f64,
	pub(crate) perpendicular_impulse: f64,
	pub(crate) motor_linear_impulse_x: f64,
	pub(crate) motor_linear_impulse_y: f64,
	pub(crate) solver_index_a: usize,
	pub(crate) solver_index_b: usize,
	pub(crate) inverse_mass_a_x: f64,
	pub(crate) inverse_mass_a_y: f64,
	pub(crate) inverse_mass_b_x: f64,
	pub(crate) inverse_mass_b_y: f64,
	pub(crate) inverse_inertia_a: f64,
	pub(crate) inverse_inertia_b: f64,
	/// 두 몸이 모두 x 로 밀리지 않을 때만, 잠기지 않았을 때의 역질량. (아니면 0)
	pub(crate) locked_inverse_mass_x: f64,
	pub(crate) locked_inverse_mass_y: f64,
	pub(crate) frame_a_x: f64,
	pub(crate) frame_a_y: f64,
	pub(crate) frame_b_x: f64,
	pub(crate) frame_b_y: f64,
	pub(crate) delta_center_x: f64,
	pub(crate) delta_center_y: f64,
	pub(crate) delta_angle: f64,
	pub(crate) axis_a_x: f64,
	pub(crate) axis_a_y: f64,
	pub(crate) axial_mass: f64,
	pub(crate) perpendicular_mass: f64,
	pub(crate) motor_mass: f64,
	pub(crate) spring_softness: Softness,
	pub(crate) linear_softness: Softness,
	pub(crate) angular_softness: Softness,
	pub(crate) distance_softness: Softness,
}

impl Joint2D {
	//==============================================================================
	/// 빈 이음매 자료. (월드가 채운다)
	//==============================================================================
	pub(crate) fn new_empty(id: JointId2D, joint_type: JointType2D, body_id_a: BodyId2D, body_id_b: BodyId2D) -> Joint2D {
		Joint2D {
			id,
			joint_type,
			body_index_a: body_id_a.get_index(),
			body_index_b: body_id_b.get_index(),
			body_id_a,
			body_id_b,
			local_anchor_a_x: 0.0,
			local_anchor_a_y: 0.0,
			local_anchor_b_x: 0.0,
			local_anchor_b_y: 0.0,
			reference_angle: 0.0,
			collide_connected: false,
			user_data: PhysicsUserData2D::default(),
			is_wake_requested: false,
			length: 1.0,
			min_length: 0.0,
			max_length: HUGE_LENGTH,
			enable_spring: false,
			hertz: 0.0,
			damping_ratio: 0.0,
			enable_motor: false,
			max_motor_torque: 0.0,
			motor_speed: 0.0,
			enable_limit: false,
			spring_target: 0.0,
			lower_limit: 0.0,
			upper_limit: 0.0,
			linear_hertz: 0.0,
			linear_damping_ratio: 0.0,
			angular_hertz: 0.0,
			angular_damping_ratio: 0.0,
			local_axis_a_x: 0.0,
			local_axis_a_y: 1.0,
			motor_velocity_x: 0.0,
			motor_velocity_y: 0.0,
			max_motor_force: 0.0,
			max_spring_force: 0.0,
			max_spring_torque: 0.0,
			target_x: 0.0,
			target_y: 0.0,
			linear_impulse_x: 0.0,
			linear_impulse_y: 0.0,
			angular_impulse: 0.0,
			axial_impulse: 0.0,
			spring_impulse: 0.0,
			motor_impulse: 0.0,
			lower_impulse: 0.0,
			upper_impulse: 0.0,
			perpendicular_impulse: 0.0,
			motor_linear_impulse_x: 0.0,
			motor_linear_impulse_y: 0.0,
			solver_index_a: NO_INDEX,
			solver_index_b: NO_INDEX,
			inverse_mass_a_x: 0.0,
			inverse_mass_a_y: 0.0,
			inverse_mass_b_x: 0.0,
			inverse_mass_b_y: 0.0,
			inverse_inertia_a: 0.0,
			inverse_inertia_b: 0.0,
			locked_inverse_mass_x: 0.0,
			locked_inverse_mass_y: 0.0,
			frame_a_x: 0.0,
			frame_a_y: 0.0,
			frame_b_x: 0.0,
			frame_b_y: 0.0,
			delta_center_x: 0.0,
			delta_center_y: 0.0,
			delta_angle: 0.0,
			axis_a_x: 0.0,
			axis_a_y: 0.0,
			axial_mass: 0.0,
			perpendicular_mass: 0.0,
			motor_mass: 0.0,
			spring_softness: Softness::new(),
			linear_softness: Softness::new(),
			angular_softness: Softness::new(),
			distance_softness: Softness::new(),
		}
	}

	//==============================================================================
	/// 아이디 반환.
	///
	/// # 돌려줌
	/// 이 이음매의 아이디.
	//==============================================================================
	pub fn get_id(&self) -> JointId2D {
		self.id
	}

	//==============================================================================
	/// 종류 반환.
	///
	/// # 돌려줌
	/// 종류.
	//==============================================================================
	pub fn get_type(&self) -> JointType2D {
		self.joint_type
	}

	//==============================================================================
	/// 첫 몸 아이디 반환.
	///
	/// # 돌려줌
	/// 첫 몸 아이디.
	//==============================================================================
	pub fn get_body_id_a(&self) -> BodyId2D {
		self.body_id_a
	}

	//==============================================================================
	/// 둘째 몸 아이디 반환.
	///
	/// # 돌려줌
	/// 둘째 몸 아이디.
	//==============================================================================
	pub fn get_body_id_b(&self) -> BodyId2D {
		self.body_id_b
	}

	//==============================================================================
	/// 첫 몸 기준 닻 반환.
	///
	/// # 돌려줌
	/// 첫 몸 기준 닻.
	//==============================================================================
	pub fn get_local_anchor_a(&self) -> Vector2 {
		Vector2::create(self.local_anchor_a_x, self.local_anchor_a_y)
	}

	//==============================================================================
	/// 둘째 몸 기준 닻 반환.
	///
	/// # 돌려줌
	/// 둘째 몸 기준 닻.
	//==============================================================================
	pub fn get_local_anchor_b(&self) -> Vector2 {
		Vector2::create(self.local_anchor_b_x, self.local_anchor_b_y)
	}

	//==============================================================================
	/// 쉬는 길이 설정. (거리 이음매)
	///
	/// # 인자
	/// - `length`: 쉬는 길이.
	//==============================================================================
	pub fn set_length(&mut self, length: f64) {
		if length > 0.0 && is_usable_number(length) {
			self.length = length;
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
		self.length
	}

	//==============================================================================
	/// 용수철을 쓸지 설정. (거리, 경첩, 미닫이, 바퀴의 오르내림)
	///
	/// # 인자
	/// - `enable_spring`: 용수철을 쓸지.
	//==============================================================================
	pub fn set_spring_enabled(&mut self, enable_spring: bool) {
		self.enable_spring = enable_spring;
		self.axial_impulse = 0.0;
		self.spring_impulse = 0.0;
		self.is_wake_requested = true;
	}

	//==============================================================================
	/// 용수철을 쓰는지.
	///
	/// # 돌려줌
	/// 용수철을 쓰면 true.
	//==============================================================================
	pub fn is_spring_enabled(&self) -> bool {
		self.enable_spring
	}

	//==============================================================================
	/// 용수철 진동수 설정. (헤르츠)
	///
	/// # 인자
	/// - `hertz`: 진동수.
	//==============================================================================
	pub fn set_spring_hertz(&mut self, hertz: f64) {
		self.hertz = js_max(0.0, choose_usable_number(hertz, self.hertz));
		self.is_wake_requested = true;
	}

	//==============================================================================
	/// 용수철 감쇠비 설정.
	///
	/// # 인자
	/// - `damping_ratio`: 감쇠비.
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
	/// - `enable_motor`: 모터를 쓸지.
	//==============================================================================
	pub fn set_motor_enabled(&mut self, enable_motor: bool) {
		self.enable_motor = enable_motor;
		self.motor_impulse = 0.0;
		self.is_wake_requested = true;
	}

	//==============================================================================
	/// 모터를 쓰는지.
	///
	/// # 돌려줌
	/// 모터를 쓰면 true.
	//==============================================================================
	pub fn is_motor_enabled(&self) -> bool {
		self.enable_motor
	}

	//==============================================================================
	/// 모터 속력 설정. (경첩, 미닫이, 바퀴, 모터 이음매의 각속도)
	///
	/// # 인자
	/// - `motor_speed`: 초당 라디안. (미닫이는 초당 길이)
	//==============================================================================
	pub fn set_motor_speed(&mut self, motor_speed: f64) {
		self.motor_speed = choose_usable_number(motor_speed, self.motor_speed);
		self.is_wake_requested = true;
	}

	//==============================================================================
	/// 모터 각속도 반환.
	///
	/// # 돌려줌
	/// 모터 각속도.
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
	/// 돌림힘. (미닫이는 힘)
	//==============================================================================
	pub fn get_motor_torque(&self, inverse_sub_step_time: f64) -> f64 {
		inverse_sub_step_time * self.motor_impulse
	}

	//==============================================================================
	/// 한도를 쓸지 설정. (거리는 길이, 경첩은 각도, 미닫이와 바퀴는 자리)
	///
	/// # 인자
	/// - `enable_limit`: 한도를 쓸지.
	//==============================================================================
	pub fn set_limit_enabled(&mut self, enable_limit: bool) {
		self.enable_limit = enable_limit;
		self.lower_impulse = 0.0;
		self.upper_impulse = 0.0;
		self.is_wake_requested = true;
	}

	//==============================================================================
	/// 한도를 쓰는지.
	///
	/// # 돌려줌
	/// 한도를 쓰면 true.
	//==============================================================================
	pub fn is_limit_enabled(&self) -> bool {
		self.enable_limit
	}

	//==============================================================================
	/// 한도 설정. (거리 이음매는 길이, 경첩 이음매는 각도(라디안), 미닫이와 바퀴 이음매는 축 위 자리)
	///
	/// # 인자
	/// - `lower`: 아래 한도.
	/// - `upper`: 위 한도. (lower 보다 작으면 둘을 바꾼다)
	//==============================================================================
	pub fn set_limits(&mut self, lower: f64, upper: f64) {
		if lower.is_nan() || upper.is_nan() {
			return;
		}
		set_joint_limits(self, lower, upper);
		self.lower_impulse = 0.0;
		self.upper_impulse = 0.0;
		self.is_wake_requested = true;
	}

	//==============================================================================
	/// 아래 한도 반환.
	///
	/// # 돌려줌
	/// 아래 한도.
	//==============================================================================
	pub fn get_lower_limit(&self) -> f64 {
		if self.joint_type == JointType2D::Distance {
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
		if self.joint_type == JointType2D::Distance {
			return self.max_length;
		}
		self.upper_limit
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
	/// 각도 용수철 설정. (고정 이음매는 진동수가 0 이면 단단함, 모터 이음매는 0 이면 용수철 없음)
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
	pub fn set_linear_velocity(&mut self, linear_velocity: Vector2) {
		self.motor_velocity_x = choose_usable_number(linear_velocity.x, self.motor_velocity_x);
		self.motor_velocity_y = choose_usable_number(linear_velocity.y, self.motor_velocity_y);
		self.is_wake_requested = true;
	}

	//==============================================================================
	/// A 에 대한 B 의 속도 반환. (모터 이음매)
	///
	/// # 돌려줌
	/// 속도. (월드 방향)
	//==============================================================================
	pub fn get_linear_velocity(&self) -> Vector2 {
		Vector2::create(self.motor_velocity_x, self.motor_velocity_y)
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
	/// 각도 용수철의 가장 큰 돌림힘 설정. (모터 이음매)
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
	pub fn set_target(&mut self, target: Vector2) {
		if is_usable_number(target.x) && is_usable_number(target.y) {
			self.target_x = target.x;
			self.target_y = target.y;
			self.is_wake_requested = true;
		}
	}

	//==============================================================================
	/// 목표 자리 반환. (마우스 이음매)
	///
	/// # 돌려줌
	/// 목표 자리. (월드)
	//==============================================================================
	pub fn get_target(&self) -> Vector2 {
		Vector2::create(self.target_x, self.target_y)
	}

	//==============================================================================
	/// 사용자 값 설정.
	///
	/// # 인자
	/// - `user_data`: 사용자 값.
	//==============================================================================
	pub fn set_user_data(&mut self, user_data: PhysicsUserData2D) {
		self.user_data = user_data;
	}

	//==============================================================================
	/// 사용자 값 반환.
	///
	/// # 돌려줌
	/// 사용자 값.
	//==============================================================================
	pub fn get_user_data(&self) -> &PhysicsUserData2D {
		&self.user_data
	}
}

//==============================================================================
/// 한도를 이음매 자료에 넣기. (거꾸로 주면 바꾸고 끝없는 값은 자른다, 안에서 쓴다)
//==============================================================================
pub(crate) fn set_joint_limits(data: &mut Joint2D, lower: f64, upper: f64) {
	if lower.is_nan() || upper.is_nan() {
		return;
	}
	let minimum = js_max(-HUGE_LENGTH, js_min(js_min(lower, upper), HUGE_LENGTH));
	let maximum = js_max(-HUGE_LENGTH, js_min(js_max(lower, upper), HUGE_LENGTH));
	if data.joint_type == JointType2D::Distance {
		data.min_length = js_max(0.0, minimum);
		data.max_length = js_max(0.0, maximum);
	}
	else {
		data.lower_limit = minimum;
		data.upper_limit = maximum;
	}
}

//==============================================================================
/// B 회전과 A 회전 사이 각도. (결정론 아크탄젠트)
//==============================================================================
pub(crate) fn compute_relative_angle(cosine_b: f64, sine_b: f64, cosine_a: f64, sine_a: f64) -> f64 {
	let sine = sine_b * cosine_a - cosine_b * sine_a;
	let cosine = cosine_b * cosine_a + sine_b * sine_a;
	PhysicsMath2D::compute_atan2(sine, cosine)
}

//==============================================================================
/// 한 방향의 유효 역질량에 더할 잠긴 축의 몫. (잠긴 축이 없으면 0)
//==============================================================================
fn compute_locked_inverse_mass(joint: &Joint2D, axis_x: f64, axis_y: f64) -> f64 {
	joint.locked_inverse_mass_x * axis_x * axis_x + joint.locked_inverse_mass_y * axis_y * axis_y
}

//==============================================================================
/// 유효 역질량에 잠긴 축의 몫 더하기. (팔도 힘을 받지 않으면 그대로 0)
//==============================================================================
fn add_locked_mass(mass_inverse: f64, locked_inverse_mass: f64) -> f64 {
	if mass_inverse > 0.0 {
		mass_inverse + locked_inverse_mass
	}
	else {
		0.0
	}
}

//==============================================================================
/// 한 방향의 유효 질량. (작은 걸음 사이에 축과 팔이 돌아 준비 때 값이 지금의 두 배에 가까워지면 풀 때마다 어긋남이 커진다. 그때만 지금 값으로 바꾼다)
//==============================================================================
fn choose_axis_mass(joint: &Joint2D, prepared_mass: f64, axis_x: f64, axis_y: f64, cross_a: f64, cross_b: f64) -> f64 {
	let mass_inverse = (joint.inverse_mass_a_x + joint.inverse_mass_b_x) * axis_x * axis_x + (joint.inverse_mass_a_y + joint.inverse_mass_b_y) * axis_y * axis_y + joint.inverse_inertia_a * cross_a * cross_a + joint.inverse_inertia_b * cross_b * cross_b + compute_locked_inverse_mass(joint, axis_x, axis_y);
	if mass_inverse * prepared_mass > AXIS_MASS_LIMIT {
		1.0 / mass_inverse
	}
	else {
		prepared_mass
	}
}

//==============================================================================
/// 2x2 대칭 행렬 풀기. ([x, y])
//==============================================================================
fn solve_symmetric22(a11: f64, a12: f64, a22: f64, bx: f64, by: f64) -> [f64; 2] {
	let mut determinant = a11 * a22 - a12 * a12;
	if determinant == 0.0 && a12 == 0.0 {
		// 한 축이 잠긴 몸. (남은 축만 푼다)
		let x = if a11 > 0.0 {
			bx / a11
		}
		else {
			0.0
		};
		let y = if a22 > 0.0 {
			by / a22
		}
		else {
			0.0
		};
		return [x, y];
	}
	if determinant != 0.0 {
		determinant = 1.0 / determinant;
	}
	[determinant * (a22 * bx - a12 * by), determinant * (a11 * by - a12 * bx)]
}

//==============================================================================
/// 이음매 풀이 준비.
///
/// # 인자
/// - `body_data_a`: BodyData2D.
/// - `body_data_b`: BodyData2D.
/// - `solver_body_list`: SolverBody2D[].
/// - `context`: StepContext2D.
//==============================================================================
pub(crate) fn prepare_joint(joint: &mut Joint2D, body_data_a: &Body2D, body_data_b: &Body2D, solver_body_list: &[SolverBody2D], context: &StepContext2D) {
	// 마우스 이음매는 A 가 힘을 받지 않는다.
	joint.solver_index_a = if joint.joint_type == JointType2D::Mouse {
		NO_INDEX
	}
	else {
		body_data_a.solver_index
	};
	joint.solver_index_b = body_data_b.solver_index;
	let solver_body_a = read_solver_body(solver_body_list, joint.solver_index_a);
	let solver_body_b = read_solver_body(solver_body_list, joint.solver_index_b);
	let inverse_mass_a_x = solver_body_a.inverse_mass_x;
	let inverse_mass_a_y = solver_body_a.inverse_mass_y;
	let inverse_mass_b_x = solver_body_b.inverse_mass_x;
	let inverse_mass_b_y = solver_body_b.inverse_mass_y;
	let inverse_inertia_a = solver_body_a.inverse_inertia;
	let inverse_inertia_b = solver_body_b.inverse_inertia;
	joint.inverse_mass_a_x = inverse_mass_a_x;
	joint.inverse_mass_a_y = inverse_mass_a_y;
	joint.inverse_mass_b_x = inverse_mass_b_x;
	joint.inverse_mass_b_y = inverse_mass_b_y;
	joint.inverse_inertia_a = inverse_inertia_a;
	joint.inverse_inertia_b = inverse_inertia_b;
	// 축이 잠긴 몸은 그 축으로 밀리지 않아 닻의 팔만 유효 질량에 남고, 팔이 짧아지면 충격이 끝없이 커진다. 잠긴 축에 몸의 질량을 더해 막는다.
	let plain_inverse_mass = if joint.joint_type == JointType2D::Mouse {
		body_data_b.inverse_mass
	}
	else {
		body_data_a.inverse_mass + body_data_b.inverse_mass
	};
	joint.locked_inverse_mass_x = if inverse_mass_a_x + inverse_mass_b_x > 0.0 {
		0.0
	}
	else {
		plain_inverse_mass
	};
	joint.locked_inverse_mass_y = if inverse_mass_a_y + inverse_mass_b_y > 0.0 {
		0.0
	}
	else {
		plain_inverse_mass
	};
	// 닻. (질량 중심 기준, 월드 방향)
	let local_offset_a_x = joint.local_anchor_a_x - body_data_a.local_center_x;
	let local_offset_a_y = joint.local_anchor_a_y - body_data_a.local_center_y;
	let local_offset_b_x = joint.local_anchor_b_x - body_data_b.local_center_x;
	let local_offset_b_y = joint.local_anchor_b_y - body_data_b.local_center_y;
	joint.frame_a_x = body_data_a.rotation_cosine * local_offset_a_x - body_data_a.rotation_sine * local_offset_a_y;
	joint.frame_a_y = body_data_a.rotation_sine * local_offset_a_x + body_data_a.rotation_cosine * local_offset_a_y;
	joint.frame_b_x = body_data_b.rotation_cosine * local_offset_b_x - body_data_b.rotation_sine * local_offset_b_y;
	joint.frame_b_y = body_data_b.rotation_sine * local_offset_b_x + body_data_b.rotation_cosine * local_offset_b_y;
	joint.delta_center_x = body_data_b.center_x - body_data_a.center_x;
	joint.delta_center_y = body_data_b.center_y - body_data_a.center_y;
	let relative_angle = compute_relative_angle(body_data_b.rotation_cosine, body_data_b.rotation_sine, body_data_a.rotation_cosine, body_data_a.rotation_sine);
	joint.delta_angle = PhysicsMath2D::unwind_angle(relative_angle - joint.reference_angle);
	let angular_mass_inverse = inverse_inertia_a + inverse_inertia_b;
	let sub_step_time = context.sub_step_time;
	if joint.joint_type == JointType2D::Distance {
		let separation_x = joint.frame_b_x - joint.frame_a_x + joint.delta_center_x;
		let separation_y = joint.frame_b_y - joint.frame_a_y + joint.delta_center_y;
		let separation_length = (separation_x * separation_x + separation_y * separation_y).sqrt();
		let mut axis_x = 0.0;
		let mut axis_y = 0.0;
		if separation_length > 0.0 {
			axis_x = separation_x / separation_length;
			axis_y = separation_y / separation_length;
		}
		let cross_a = joint.frame_a_x * axis_y - joint.frame_a_y * axis_x;
		let cross_b = joint.frame_b_x * axis_y - joint.frame_b_y * axis_x;
		let mass_inverse = (inverse_mass_a_x + inverse_mass_b_x) * axis_x * axis_x + (inverse_mass_a_y + inverse_mass_b_y) * axis_y * axis_y + inverse_inertia_a * cross_a * cross_a + inverse_inertia_b * cross_b * cross_b;
		joint.axial_mass = if mass_inverse > 0.0 {
			1.0 / (mass_inverse + compute_locked_inverse_mass(joint, axis_x, axis_y))
		}
		else {
			0.0
		};
		joint.distance_softness = make_softness(2.0 * context.contact_hertz, context.joint_damping_ratio, sub_step_time);
		joint.spring_softness = make_softness(joint.hertz, joint.damping_ratio, sub_step_time);
	}
	else if joint.joint_type == JointType2D::Hinge {
		joint.axial_mass = if angular_mass_inverse > 0.0 {
			1.0 / angular_mass_inverse
		}
		else {
			0.0
		};
		joint.spring_softness = make_softness(joint.hertz, joint.damping_ratio, sub_step_time);
	}
	else if joint.joint_type == JointType2D::Weld {
		joint.axial_mass = if angular_mass_inverse > 0.0 {
			1.0 / angular_mass_inverse
		}
		else {
			0.0
		};
		joint.linear_softness = if joint.linear_hertz == 0.0 {
			context.joint_softness
		}
		else {
			make_softness(joint.linear_hertz, joint.linear_damping_ratio, sub_step_time)
		};
		joint.angular_softness = if joint.angular_hertz == 0.0 {
			context.joint_softness
		}
		else {
			make_softness(joint.angular_hertz, joint.angular_damping_ratio, sub_step_time)
		};
	}
	else if joint.joint_type == JointType2D::Motor {
		joint.axial_mass = if angular_mass_inverse > 0.0 {
			1.0 / angular_mass_inverse
		}
		else {
			0.0
		};
		// 꺼진 쪽은 쌓인 충격을 지운다. (웜 스타트가 밀지 않게)
		if joint.angular_hertz <= 0.0 || joint.max_spring_torque <= 0.0 {
			joint.angular_impulse = 0.0;
		}
		if joint.max_motor_torque <= 0.0 {
			joint.motor_impulse = 0.0;
		}
		if joint.max_motor_force <= 0.0 {
			joint.motor_linear_impulse_x = 0.0;
			joint.motor_linear_impulse_y = 0.0;
		}
		joint.linear_softness = make_softness(joint.linear_hertz, joint.linear_damping_ratio, sub_step_time);
		joint.angular_softness = make_softness(joint.angular_hertz, joint.angular_damping_ratio, sub_step_time);
	}
	else if joint.joint_type == JointType2D::Mouse {
		joint.frame_a_x = 0.0;
		joint.frame_a_y = 0.0;
		joint.delta_center_x = body_data_b.center_x - joint.target_x;
		joint.delta_center_y = body_data_b.center_y - joint.target_y;
		joint.axial_mass = if angular_mass_inverse > 0.0 {
			1.0 / angular_mass_inverse
		}
		else {
			0.0
		};
		joint.linear_softness = make_softness(joint.linear_hertz, joint.linear_damping_ratio, sub_step_time);
		joint.angular_softness = make_softness(MOUSE_ANGULAR_HERTZ, MOUSE_ANGULAR_DAMPING_RATIO, sub_step_time);
	}
	else {
		joint.axis_a_x = body_data_a.rotation_cosine * joint.local_axis_a_x - body_data_a.rotation_sine * joint.local_axis_a_y;
		joint.axis_a_y = body_data_a.rotation_sine * joint.local_axis_a_x + body_data_a.rotation_cosine * joint.local_axis_a_y;
		let offset_x = joint.delta_center_x + joint.frame_b_x - joint.frame_a_x;
		let offset_y = joint.delta_center_y + joint.frame_b_y - joint.frame_a_y;
		let perpendicular_x = -joint.axis_a_y;
		let perpendicular_y = joint.axis_a_x;
		let perpendicular_cross_a = (offset_x + joint.frame_a_x) * perpendicular_y - (offset_y + joint.frame_a_y) * perpendicular_x;
		let perpendicular_cross_b = joint.frame_b_x * perpendicular_y - joint.frame_b_y * perpendicular_x;
		let perpendicular_mass_inverse = (inverse_mass_a_x + inverse_mass_b_x) * perpendicular_x * perpendicular_x + (inverse_mass_a_y + inverse_mass_b_y) * perpendicular_y * perpendicular_y + inverse_inertia_a * perpendicular_cross_a * perpendicular_cross_a + inverse_inertia_b * perpendicular_cross_b * perpendicular_cross_b;
		joint.perpendicular_mass = if perpendicular_mass_inverse > 0.0 {
			1.0 / (perpendicular_mass_inverse + compute_locked_inverse_mass(joint, perpendicular_x, perpendicular_y))
		}
		else {
			0.0
		};
		let axial_cross_a = (offset_x + joint.frame_a_x) * joint.axis_a_y - (offset_y + joint.frame_a_y) * joint.axis_a_x;
		let axial_cross_b = joint.frame_b_x * joint.axis_a_y - joint.frame_b_y * joint.axis_a_x;
		let axial_mass_inverse = (inverse_mass_a_x + inverse_mass_b_x) * joint.axis_a_x * joint.axis_a_x + (inverse_mass_a_y + inverse_mass_b_y) * joint.axis_a_y * joint.axis_a_y + inverse_inertia_a * axial_cross_a * axial_cross_a + inverse_inertia_b * axial_cross_b * axial_cross_b;
		joint.axial_mass = if axial_mass_inverse > 0.0 {
			1.0 / (axial_mass_inverse + compute_locked_inverse_mass(joint, joint.axis_a_x, joint.axis_a_y))
		}
		else {
			0.0
		};
		joint.motor_mass = if angular_mass_inverse > 0.0 {
			1.0 / angular_mass_inverse
		}
		else {
			0.0
		};
		joint.spring_softness = make_softness(joint.hertz, joint.damping_ratio, sub_step_time);
	}
	if (joint.joint_type == JointType2D::Motor || joint.joint_type == JointType2D::Mouse) && (joint.linear_hertz <= 0.0 || joint.max_spring_force <= 0.0) {
		joint.linear_impulse_x = 0.0;
		joint.linear_impulse_y = 0.0;
	}
}

//==============================================================================
/// 이음매 웜 스타트.
///
/// # 인자
/// - `solver_body_list`: SolverBody2D[].
//==============================================================================
pub(crate) fn warm_start_joint(joint: &Joint2D, solver_body_list: &mut [SolverBody2D]) {
	let solver_body_a = read_solver_body(solver_body_list, joint.solver_index_a);
	let solver_body_b = read_solver_body(solver_body_list, joint.solver_index_b);
	let inverse_mass_a_x = joint.inverse_mass_a_x;
	let inverse_mass_a_y = joint.inverse_mass_a_y;
	let inverse_mass_b_x = joint.inverse_mass_b_x;
	let inverse_mass_b_y = joint.inverse_mass_b_y;
	let inverse_inertia_a = joint.inverse_inertia_a;
	let inverse_inertia_b = joint.inverse_inertia_b;
	let anchor_a_x = solver_body_a.delta_rotation_cosine * joint.frame_a_x - solver_body_a.delta_rotation_sine * joint.frame_a_y;
	let anchor_a_y = solver_body_a.delta_rotation_sine * joint.frame_a_x + solver_body_a.delta_rotation_cosine * joint.frame_a_y;
	let anchor_b_x = solver_body_b.delta_rotation_cosine * joint.frame_b_x - solver_body_b.delta_rotation_sine * joint.frame_b_y;
	let anchor_b_y = solver_body_b.delta_rotation_sine * joint.frame_b_x + solver_body_b.delta_rotation_cosine * joint.frame_b_y;
	let impulse_x;
	let impulse_y;
	let angular_impulse_a;
	let angular_impulse_b;
	if joint.joint_type == JointType2D::Distance {
		let separation_x = solver_body_b.delta_position_x - solver_body_a.delta_position_x + joint.delta_center_x + anchor_b_x - anchor_a_x;
		let separation_y = solver_body_b.delta_position_y - solver_body_a.delta_position_y + joint.delta_center_y + anchor_b_y - anchor_a_y;
		let separation_length = (separation_x * separation_x + separation_y * separation_y).sqrt();
		let mut axis_x = 0.0;
		let mut axis_y = 0.0;
		if separation_length > 0.0 {
			axis_x = separation_x / separation_length;
			axis_y = separation_y / separation_length;
		}
		let axial_impulse = joint.axial_impulse + joint.lower_impulse - joint.upper_impulse;
		impulse_x = axial_impulse * axis_x;
		impulse_y = axial_impulse * axis_y;
		angular_impulse_a = anchor_a_x * impulse_y - anchor_a_y * impulse_x;
		angular_impulse_b = anchor_b_x * impulse_y - anchor_b_y * impulse_x;
	}
	else if joint.joint_type == JointType2D::Hinge {
		let axial_impulse = joint.spring_impulse + joint.motor_impulse + joint.lower_impulse - joint.upper_impulse;
		impulse_x = joint.linear_impulse_x;
		impulse_y = joint.linear_impulse_y;
		angular_impulse_a = anchor_a_x * impulse_y - anchor_a_y * impulse_x + axial_impulse;
		angular_impulse_b = anchor_b_x * impulse_y - anchor_b_y * impulse_x + axial_impulse;
	}
	else if joint.joint_type == JointType2D::Weld {
		impulse_x = joint.linear_impulse_x;
		impulse_y = joint.linear_impulse_y;
		angular_impulse_a = anchor_a_x * impulse_y - anchor_a_y * impulse_x + joint.angular_impulse;
		angular_impulse_b = anchor_b_x * impulse_y - anchor_b_y * impulse_x + joint.angular_impulse;
	}
	else if joint.joint_type == JointType2D::Motor || joint.joint_type == JointType2D::Mouse {
		impulse_x = joint.linear_impulse_x + joint.motor_linear_impulse_x;
		impulse_y = joint.linear_impulse_y + joint.motor_linear_impulse_y;
		let turn_impulse = joint.angular_impulse + joint.motor_impulse;
		let lever_a_x = solver_body_b.delta_position_x - solver_body_a.delta_position_x + joint.delta_center_x + anchor_b_x;
		let lever_a_y = solver_body_b.delta_position_y - solver_body_a.delta_position_y + joint.delta_center_y + anchor_b_y;
		angular_impulse_a = lever_a_x * impulse_y - lever_a_y * impulse_x + turn_impulse;
		angular_impulse_b = anchor_b_x * impulse_y - anchor_b_y * impulse_x + turn_impulse;
	}
	else {
		let offset_x = solver_body_b.delta_position_x - solver_body_a.delta_position_x + joint.delta_center_x + anchor_b_x - anchor_a_x;
		let offset_y = solver_body_b.delta_position_y - solver_body_a.delta_position_y + joint.delta_center_y + anchor_b_y - anchor_a_y;
		let axis_x = solver_body_a.delta_rotation_cosine * joint.axis_a_x - solver_body_a.delta_rotation_sine * joint.axis_a_y;
		let axis_y = solver_body_a.delta_rotation_sine * joint.axis_a_x + solver_body_a.delta_rotation_cosine * joint.axis_a_y;
		let perpendicular_x = -axis_y;
		let perpendicular_y = axis_x;
		let axial_cross_a = (offset_x + anchor_a_x) * axis_y - (offset_y + anchor_a_y) * axis_x;
		let axial_cross_b = anchor_b_x * axis_y - anchor_b_y * axis_x;
		let perpendicular_cross_a = (offset_x + anchor_a_x) * perpendicular_y - (offset_y + anchor_a_y) * perpendicular_x;
		let perpendicular_cross_b = anchor_b_x * perpendicular_y - anchor_b_y * perpendicular_x;
		let is_slider = joint.joint_type == JointType2D::Slider;
		let axial_impulse = joint.spring_impulse + joint.lower_impulse - joint.upper_impulse + (if is_slider {
			joint.motor_impulse
		}
		else {
			0.0
		});
		let turn_impulse = if is_slider {
			joint.angular_impulse
		}
		else {
			joint.motor_impulse
		};
		impulse_x = axial_impulse * axis_x + joint.perpendicular_impulse * perpendicular_x;
		impulse_y = axial_impulse * axis_y + joint.perpendicular_impulse * perpendicular_y;
		angular_impulse_a = axial_impulse * axial_cross_a + joint.perpendicular_impulse * perpendicular_cross_a + turn_impulse;
		angular_impulse_b = axial_impulse * axial_cross_b + joint.perpendicular_impulse * perpendicular_cross_b + turn_impulse;
	}
	if joint.solver_index_a != NO_INDEX {
		let solver_body = &mut solver_body_list[joint.solver_index_a];
		solver_body.linear_velocity_x -= inverse_mass_a_x * impulse_x;
		solver_body.linear_velocity_y -= inverse_mass_a_y * impulse_y;
		solver_body.angular_velocity -= inverse_inertia_a * angular_impulse_a;
	}
	if joint.solver_index_b != NO_INDEX {
		let solver_body = &mut solver_body_list[joint.solver_index_b];
		solver_body.linear_velocity_x += inverse_mass_b_x * impulse_x;
		solver_body.linear_velocity_y += inverse_mass_b_y * impulse_y;
		solver_body.angular_velocity += inverse_inertia_b * angular_impulse_b;
	}
}

//==============================================================================
/// 이음매 풀기. (use_bias 면 어긋남을 부드럽게 바로잡고, 아니면 속도만 맞춘다)
///
/// # 인자
/// - `solver_body_list`: SolverBody2D[].
/// - `context`: StepContext2D.
//==============================================================================
pub(crate) fn solve_joint(joint: &mut Joint2D, solver_body_list: &mut [SolverBody2D], context: &StepContext2D, use_bias: bool) {
	let solver_body_a = read_solver_body(solver_body_list, joint.solver_index_a);
	let solver_body_b = read_solver_body(solver_body_list, joint.solver_index_b);
	let inverse_mass_a_x = joint.inverse_mass_a_x;
	let inverse_mass_a_y = joint.inverse_mass_a_y;
	let inverse_mass_b_x = joint.inverse_mass_b_x;
	let inverse_mass_b_y = joint.inverse_mass_b_y;
	let inverse_inertia_a = joint.inverse_inertia_a;
	let inverse_inertia_b = joint.inverse_inertia_b;
	let mut velocity_a_x = solver_body_a.linear_velocity_x;
	let mut velocity_a_y = solver_body_a.linear_velocity_y;
	let mut angular_velocity_a = solver_body_a.angular_velocity;
	let mut velocity_b_x = solver_body_b.linear_velocity_x;
	let mut velocity_b_y = solver_body_b.linear_velocity_y;
	let mut angular_velocity_b = solver_body_b.angular_velocity;
	let anchor_a_x = solver_body_a.delta_rotation_cosine * joint.frame_a_x - solver_body_a.delta_rotation_sine * joint.frame_a_y;
	let anchor_a_y = solver_body_a.delta_rotation_sine * joint.frame_a_x + solver_body_a.delta_rotation_cosine * joint.frame_a_y;
	let anchor_b_x = solver_body_b.delta_rotation_cosine * joint.frame_b_x - solver_body_b.delta_rotation_sine * joint.frame_b_y;
	let anchor_b_y = solver_body_b.delta_rotation_sine * joint.frame_b_x + solver_body_b.delta_rotation_cosine * joint.frame_b_y;
	let delta_position_x = solver_body_b.delta_position_x - solver_body_a.delta_position_x;
	let delta_position_y = solver_body_b.delta_position_y - solver_body_a.delta_position_y;
	let is_fixed_rotation = inverse_inertia_a + inverse_inertia_b == 0.0;
	let joint_softness = context.joint_softness;
	let inverse_sub_step_time = context.inverse_sub_step_time;
	let sub_step_time = context.sub_step_time;
	if joint.joint_type == JointType2D::Distance {
		let separation_x = delta_position_x + joint.delta_center_x + anchor_b_x - anchor_a_x;
		let separation_y = delta_position_y + joint.delta_center_y + anchor_b_y - anchor_a_y;
		let length = (separation_x * separation_x + separation_y * separation_y).sqrt();
		let mut axis_x = 0.0;
		let mut axis_y = 0.0;
		if length > 0.0 {
			axis_x = separation_x / length;
			axis_y = separation_y / length;
		}
		let cross_a = anchor_a_x * axis_y - anchor_a_y * axis_x;
		let cross_b = anchor_b_x * axis_y - anchor_b_y * axis_x;
		let axial_mass = choose_axis_mass(joint, joint.axial_mass, axis_x, axis_y, cross_a, cross_b);
		let is_soft = joint.enable_spring && (joint.min_length < joint.max_length || !joint.enable_limit);
		if is_soft {
			if joint.hertz > 0.0 {
				let relative_velocity_x = velocity_b_x - angular_velocity_b * anchor_b_y - velocity_a_x + angular_velocity_a * anchor_a_y;
				let relative_velocity_y = velocity_b_y + angular_velocity_b * anchor_b_x - velocity_a_y - angular_velocity_a * anchor_a_x;
				let speed = axis_x * relative_velocity_x + axis_y * relative_velocity_y;
				let spring_softness = joint.spring_softness;
				let bias = spring_softness.bias_rate * (length - joint.length);
				let impulse = -spring_softness.mass_scale * axial_mass * (speed + bias) - spring_softness.impulse_scale * joint.axial_impulse;
				joint.axial_impulse += impulse;
				velocity_a_x -= inverse_mass_a_x * impulse * axis_x;
				velocity_a_y -= inverse_mass_a_y * impulse * axis_y;
				angular_velocity_a -= inverse_inertia_a * impulse * cross_a;
				velocity_b_x += inverse_mass_b_x * impulse * axis_x;
				velocity_b_y += inverse_mass_b_y * impulse * axis_y;
				angular_velocity_b += inverse_inertia_b * impulse * cross_b;
			}
			if joint.enable_limit {
				for side in 0..2 {
					let sign = if side == 0 {
						1.0
					}
					else {
						-1.0
					};
					let constraint = if side == 0 {
						length - joint.min_length
					}
					else {
						joint.max_length - length
					};
					let mut bias = 0.0;
					let mut mass_scale = 1.0;
					let mut impulse_scale = 0.0;
					if constraint > 0.0 {
						bias = constraint * inverse_sub_step_time;
					}
					else if use_bias {
						bias = joint_softness.bias_rate * constraint;
						mass_scale = joint_softness.mass_scale;
						impulse_scale = joint_softness.impulse_scale;
					}
					let relative_velocity_x = velocity_b_x - angular_velocity_b * anchor_b_y - velocity_a_x + angular_velocity_a * anchor_a_y;
					let relative_velocity_y = velocity_b_y + angular_velocity_b * anchor_b_x - velocity_a_y - angular_velocity_a * anchor_a_x;
					let speed = sign * (axis_x * relative_velocity_x + axis_y * relative_velocity_y);
					let old_impulse = if side == 0 {
						joint.lower_impulse
					}
					else {
						joint.upper_impulse
					};
					let mut impulse = -mass_scale * axial_mass * (speed + bias) - impulse_scale * old_impulse;
					let new_impulse = js_max(old_impulse + impulse, 0.0);
					impulse = new_impulse - old_impulse;
					if side == 0 {
						joint.lower_impulse = new_impulse;
					}
					else {
						joint.upper_impulse = new_impulse;
					}
					let applied_impulse = sign * impulse;
					velocity_a_x -= inverse_mass_a_x * applied_impulse * axis_x;
					velocity_a_y -= inverse_mass_a_y * applied_impulse * axis_y;
					angular_velocity_a -= inverse_inertia_a * applied_impulse * cross_a;
					velocity_b_x += inverse_mass_b_x * applied_impulse * axis_x;
					velocity_b_y += inverse_mass_b_y * applied_impulse * axis_y;
					angular_velocity_b += inverse_inertia_b * applied_impulse * cross_b;
				}
			}
		}
		else {
			let relative_velocity_x = velocity_b_x - angular_velocity_b * anchor_b_y - velocity_a_x + angular_velocity_a * anchor_a_y;
			let relative_velocity_y = velocity_b_y + angular_velocity_b * anchor_b_x - velocity_a_y - angular_velocity_a * anchor_a_x;
			let speed = axis_x * relative_velocity_x + axis_y * relative_velocity_y;
			let mut bias = 0.0;
			let mut mass_scale = 1.0;
			let mut impulse_scale = 0.0;
			if use_bias {
				let distance_softness = joint.distance_softness;
				bias = distance_softness.bias_rate * (length - joint.length);
				mass_scale = distance_softness.mass_scale;
				impulse_scale = distance_softness.impulse_scale;
			}
			let impulse = -mass_scale * axial_mass * (speed + bias) - impulse_scale * joint.axial_impulse;
			joint.axial_impulse += impulse;
			velocity_a_x -= inverse_mass_a_x * impulse * axis_x;
			velocity_a_y -= inverse_mass_a_y * impulse * axis_y;
			angular_velocity_a -= inverse_inertia_a * impulse * cross_a;
			velocity_b_x += inverse_mass_b_x * impulse * axis_x;
			velocity_b_y += inverse_mass_b_y * impulse * axis_y;
			angular_velocity_b += inverse_inertia_b * impulse * cross_b;
		}
	}
	else if joint.joint_type == JointType2D::Hinge || joint.joint_type == JointType2D::Weld {
		let relative_angle = compute_relative_angle(solver_body_b.delta_rotation_cosine, solver_body_b.delta_rotation_sine, solver_body_a.delta_rotation_cosine, solver_body_a.delta_rotation_sine);
		if joint.joint_type == JointType2D::Hinge {
			// 각도 용수철.
			if joint.enable_spring && joint.hertz > 0.0 && !is_fixed_rotation {
				let spring_softness = joint.spring_softness;
				let angle = PhysicsMath2D::unwind_angle(relative_angle + joint.delta_angle - joint.spring_target);
				let bias = spring_softness.bias_rate * angle;
				let angular_speed = angular_velocity_b - angular_velocity_a;
				let impulse = -spring_softness.mass_scale * joint.axial_mass * (angular_speed + bias) - spring_softness.impulse_scale * joint.spring_impulse;
				joint.spring_impulse += impulse;
				angular_velocity_a -= inverse_inertia_a * impulse;
				angular_velocity_b += inverse_inertia_b * impulse;
			}
			// 모터.
			if joint.enable_motor && !is_fixed_rotation {
				let angular_speed = angular_velocity_b - angular_velocity_a - joint.motor_speed;
				let mut impulse = -joint.axial_mass * angular_speed;
				let old_impulse = joint.motor_impulse;
				let maximum_impulse = sub_step_time * joint.max_motor_torque;
				joint.motor_impulse = js_max(-maximum_impulse, js_min(old_impulse + impulse, maximum_impulse));
				impulse = joint.motor_impulse - old_impulse;
				angular_velocity_a -= inverse_inertia_a * impulse;
				angular_velocity_b += inverse_inertia_b * impulse;
			}
			// 각도 한도.
			if joint.enable_limit && !is_fixed_rotation {
				let joint_angle = PhysicsMath2D::unwind_angle(joint.delta_angle + relative_angle);
				for side in 0..2 {
					let sign = if side == 0 {
						1.0
					}
					else {
						-1.0
					};
					let constraint = if side == 0 {
						joint_angle - joint.lower_limit
					}
					else {
						joint.upper_limit - joint_angle
					};
					let mut bias = 0.0;
					let mut mass_scale = 1.0;
					let mut impulse_scale = 0.0;
					if constraint > 0.0 {
						bias = constraint * inverse_sub_step_time;
					}
					else if use_bias {
						bias = joint_softness.bias_rate * constraint;
						mass_scale = joint_softness.mass_scale;
						impulse_scale = joint_softness.impulse_scale;
					}
					let angular_speed = sign * (angular_velocity_b - angular_velocity_a);
					let old_impulse = if side == 0 {
						joint.lower_impulse
					}
					else {
						joint.upper_impulse
					};
					let mut impulse = -joint.axial_mass * mass_scale * (angular_speed + bias) - impulse_scale * old_impulse;
					let new_impulse = js_max(old_impulse + impulse, 0.0);
					impulse = new_impulse - old_impulse;
					if side == 0 {
						joint.lower_impulse = new_impulse;
					}
					else {
						joint.upper_impulse = new_impulse;
					}
					angular_velocity_a -= inverse_inertia_a * sign * impulse;
					angular_velocity_b += inverse_inertia_b * sign * impulse;
				}
			}
		}
		else {
			// 고정 각도.
			let mut bias = 0.0;
			let mut mass_scale = 1.0;
			let mut impulse_scale = 0.0;
			if use_bias || joint.angular_hertz > 0.0 {
				let angular_softness = joint.angular_softness;
				bias = angular_softness.bias_rate * PhysicsMath2D::unwind_angle(relative_angle + joint.delta_angle);
				mass_scale = angular_softness.mass_scale;
				impulse_scale = angular_softness.impulse_scale;
			}
			let angular_speed = angular_velocity_b - angular_velocity_a;
			let impulse = -joint.axial_mass * mass_scale * (angular_speed + bias) - impulse_scale * joint.angular_impulse;
			joint.angular_impulse += impulse;
			angular_velocity_a -= inverse_inertia_a * impulse;
			angular_velocity_b += inverse_inertia_b * impulse;
		}
		// 점 맞추기. (두 닻이 한 점)
		let mut bias_x = 0.0;
		let mut bias_y = 0.0;
		let mut mass_scale = 1.0;
		let mut impulse_scale = 0.0;
		let point_softness = if joint.joint_type == JointType2D::Weld {
			joint.linear_softness
		}
		else {
			joint_softness
		};
		let is_point_biased = use_bias || (joint.joint_type == JointType2D::Weld && joint.linear_hertz > 0.0);
		if is_point_biased {
			let separation_x = delta_position_x + anchor_b_x - anchor_a_x + joint.delta_center_x;
			let separation_y = delta_position_y + anchor_b_y - anchor_a_y + joint.delta_center_y;
			bias_x = point_softness.bias_rate * separation_x;
			bias_y = point_softness.bias_rate * separation_y;
			mass_scale = point_softness.mass_scale;
			impulse_scale = point_softness.impulse_scale;
		}
		let relative_velocity_x = velocity_b_x - angular_velocity_b * anchor_b_y - velocity_a_x + angular_velocity_a * anchor_a_y;
		let relative_velocity_y = velocity_b_y + angular_velocity_b * anchor_b_x - velocity_a_y - angular_velocity_a * anchor_a_x;
		let k11 = inverse_mass_a_x + inverse_mass_b_x + anchor_a_y * anchor_a_y * inverse_inertia_a + anchor_b_y * anchor_b_y * inverse_inertia_b;
		let k12 = -anchor_a_y * anchor_a_x * inverse_inertia_a - anchor_b_y * anchor_b_x * inverse_inertia_b;
		let k22 = inverse_mass_a_y + inverse_mass_b_y + anchor_a_x * anchor_a_x * inverse_inertia_a + anchor_b_x * anchor_b_x * inverse_inertia_b;
		let solution = solve_symmetric22(add_locked_mass(k11, joint.locked_inverse_mass_x), k12, add_locked_mass(k22, joint.locked_inverse_mass_y), relative_velocity_x + bias_x, relative_velocity_y + bias_y);
		let impulse_x = -mass_scale * solution[0] - impulse_scale * joint.linear_impulse_x;
		let impulse_y = -mass_scale * solution[1] - impulse_scale * joint.linear_impulse_y;
		joint.linear_impulse_x += impulse_x;
		joint.linear_impulse_y += impulse_y;
		velocity_a_x -= inverse_mass_a_x * impulse_x;
		velocity_a_y -= inverse_mass_a_y * impulse_y;
		angular_velocity_a -= inverse_inertia_a * (anchor_a_x * impulse_y - anchor_a_y * impulse_x);
		velocity_b_x += inverse_mass_b_x * impulse_x;
		velocity_b_y += inverse_mass_b_y * impulse_y;
		angular_velocity_b += inverse_inertia_b * (anchor_b_x * impulse_y - anchor_b_y * impulse_x);
	}
	else if joint.joint_type == JointType2D::Motor || joint.joint_type == JointType2D::Mouse {
		let is_mouse = joint.joint_type == JointType2D::Mouse;
		// 각도 용수철. (마우스 이음매는 목표 각도 없이 도는 속도만 누그러뜨린다)
		if !is_fixed_rotation && (is_mouse || (joint.angular_hertz > 0.0 && joint.max_spring_torque > 0.0)) {
			let angular_softness = joint.angular_softness;
			let mut bias = 0.0;
			if !is_mouse {
				let relative_angle = compute_relative_angle(solver_body_b.delta_rotation_cosine, solver_body_b.delta_rotation_sine, solver_body_a.delta_rotation_cosine, solver_body_a.delta_rotation_sine);
				bias = angular_softness.bias_rate * PhysicsMath2D::unwind_angle(relative_angle + joint.delta_angle);
			}
			let old_impulse = joint.angular_impulse;
			let maximum_impulse = if is_mouse {
				f64::INFINITY
			}
			else {
				sub_step_time * joint.max_spring_torque
			};
			let wanted_impulse = old_impulse - angular_softness.mass_scale * joint.axial_mass * (angular_velocity_b - angular_velocity_a + bias) - angular_softness.impulse_scale * old_impulse;
			joint.angular_impulse = js_max(-maximum_impulse, js_min(wanted_impulse, maximum_impulse));
			let impulse = joint.angular_impulse - old_impulse;
			angular_velocity_a -= inverse_inertia_a * impulse;
			angular_velocity_b += inverse_inertia_b * impulse;
		}

		// 각속도.
		if !is_fixed_rotation && joint.max_motor_torque > 0.0 {
			let old_impulse = joint.motor_impulse;
			let maximum_impulse = sub_step_time * joint.max_motor_torque;
			let wanted_impulse = old_impulse - joint.axial_mass * (angular_velocity_b - angular_velocity_a - joint.motor_speed);
			joint.motor_impulse = js_max(-maximum_impulse, js_min(wanted_impulse, maximum_impulse));
			let impulse = joint.motor_impulse - old_impulse;
			angular_velocity_a -= inverse_inertia_a * impulse;
			angular_velocity_b += inverse_inertia_b * impulse;
		}

		// 자리 용수철(side 0)과 속도(side 1). A 도 B 의 닻 자리에서 힘을 받는다. (떨어져 있어도 두 힘이 한 점에서 맞서 저절로 돌지 않는다)
		let lever_a_x = delta_position_x + joint.delta_center_x + anchor_b_x;
		let lever_a_y = delta_position_y + joint.delta_center_y + anchor_b_y;
		let k11 = inverse_mass_a_x + inverse_mass_b_x + lever_a_y * lever_a_y * inverse_inertia_a + anchor_b_y * anchor_b_y * inverse_inertia_b;
		let k12 = -lever_a_y * lever_a_x * inverse_inertia_a - anchor_b_y * anchor_b_x * inverse_inertia_b;
		let k22 = inverse_mass_a_y + inverse_mass_b_y + lever_a_x * lever_a_x * inverse_inertia_a + anchor_b_x * anchor_b_x * inverse_inertia_b;
		for side in 0..2 {
			let is_spring = side == 0;
			let maximum_force = if is_spring {
				joint.max_spring_force
			}
			else {
				joint.max_motor_force
			};
			if maximum_force <= 0.0 || (is_spring && joint.linear_hertz <= 0.0) {
				continue;
			}
			let mut bias_x = -joint.motor_velocity_x;
			let mut bias_y = -joint.motor_velocity_y;
			let mut mass_scale = 1.0;
			let mut impulse_scale = 0.0;
			if is_spring {
				let linear_softness = joint.linear_softness;
				bias_x = linear_softness.bias_rate * (lever_a_x - anchor_a_x);
				bias_y = linear_softness.bias_rate * (lever_a_y - anchor_a_y);
				mass_scale = linear_softness.mass_scale;
				impulse_scale = linear_softness.impulse_scale;
			}
			let relative_velocity_x = velocity_b_x - angular_velocity_b * anchor_b_y - velocity_a_x + angular_velocity_a * lever_a_y;
			let relative_velocity_y = velocity_b_y + angular_velocity_b * anchor_b_x - velocity_a_y - angular_velocity_a * lever_a_x;
			let solution = solve_symmetric22(add_locked_mass(k11, joint.locked_inverse_mass_x), k12, add_locked_mass(k22, joint.locked_inverse_mass_y), relative_velocity_x + bias_x, relative_velocity_y + bias_y);
			let old_impulse_x = if is_spring {
				joint.linear_impulse_x
			}
			else {
				joint.motor_linear_impulse_x
			};
			let old_impulse_y = if is_spring {
				joint.linear_impulse_y
			}
			else {
				joint.motor_linear_impulse_y
			};
			let mut new_impulse_x = old_impulse_x - mass_scale * solution[0] - impulse_scale * old_impulse_x;
			let mut new_impulse_y = old_impulse_y - mass_scale * solution[1] - impulse_scale * old_impulse_y;
			let maximum_impulse = sub_step_time * maximum_force;
			let impulse_length = (new_impulse_x * new_impulse_x + new_impulse_y * new_impulse_y).sqrt();
			if impulse_length > maximum_impulse {
				let impulse_ratio = maximum_impulse / impulse_length;
				new_impulse_x *= impulse_ratio;
				new_impulse_y *= impulse_ratio;
			}
			if is_spring {
				joint.linear_impulse_x = new_impulse_x;
				joint.linear_impulse_y = new_impulse_y;
			}
			else {
				joint.motor_linear_impulse_x = new_impulse_x;
				joint.motor_linear_impulse_y = new_impulse_y;
			}
			let impulse_x = new_impulse_x - old_impulse_x;
			let impulse_y = new_impulse_y - old_impulse_y;
			velocity_a_x -= inverse_mass_a_x * impulse_x;
			velocity_a_y -= inverse_mass_a_y * impulse_y;
			angular_velocity_a -= inverse_inertia_a * (lever_a_x * impulse_y - lever_a_y * impulse_x);
			velocity_b_x += inverse_mass_b_x * impulse_x;
			velocity_b_y += inverse_mass_b_y * impulse_y;
			angular_velocity_b += inverse_inertia_b * (anchor_b_x * impulse_y - anchor_b_y * impulse_x);
		}
	}
	else {
		// 미닫이와 바퀴.
		let is_slider = joint.joint_type == JointType2D::Slider;
		let offset_x = delta_position_x + joint.delta_center_x + anchor_b_x - anchor_a_x;
		let offset_y = delta_position_y + joint.delta_center_y + anchor_b_y - anchor_a_y;
		let axis_x = solver_body_a.delta_rotation_cosine * joint.axis_a_x - solver_body_a.delta_rotation_sine * joint.axis_a_y;
		let axis_y = solver_body_a.delta_rotation_sine * joint.axis_a_x + solver_body_a.delta_rotation_cosine * joint.axis_a_y;
		let translation = axis_x * offset_x + axis_y * offset_y;
		let axial_cross_a = (offset_x + anchor_a_x) * axis_y - (offset_y + anchor_a_y) * axis_x;
		let axial_cross_b = anchor_b_x * axis_y - anchor_b_y * axis_x;
		let axial_mass = choose_axis_mass(joint, joint.axial_mass, axis_x, axis_y, axial_cross_a, axial_cross_b);
		// 모터.
		if joint.enable_motor && is_slider {
			let speed = axis_x * (velocity_b_x - velocity_a_x) + axis_y * (velocity_b_y - velocity_a_y) + axial_cross_b * angular_velocity_b - axial_cross_a * angular_velocity_a;
			let mut impulse = axial_mass * (joint.motor_speed - speed);
			let old_impulse = joint.motor_impulse;
			let maximum_impulse = sub_step_time * joint.max_motor_torque;
			joint.motor_impulse = js_max(-maximum_impulse, js_min(old_impulse + impulse, maximum_impulse));
			impulse = joint.motor_impulse - old_impulse;
			velocity_a_x -= inverse_mass_a_x * impulse * axis_x;
			velocity_a_y -= inverse_mass_a_y * impulse * axis_y;
			angular_velocity_a -= inverse_inertia_a * impulse * axial_cross_a;
			velocity_b_x += inverse_mass_b_x * impulse * axis_x;
			velocity_b_y += inverse_mass_b_y * impulse * axis_y;
			angular_velocity_b += inverse_inertia_b * impulse * axial_cross_b;
		}
		else if joint.enable_motor && !is_fixed_rotation {
			let angular_speed = angular_velocity_b - angular_velocity_a - joint.motor_speed;
			let mut impulse = -joint.motor_mass * angular_speed;
			let old_impulse = joint.motor_impulse;
			let maximum_impulse = sub_step_time * joint.max_motor_torque;
			joint.motor_impulse = js_max(-maximum_impulse, js_min(old_impulse + impulse, maximum_impulse));
			impulse = joint.motor_impulse - old_impulse;
			angular_velocity_a -= inverse_inertia_a * impulse;
			angular_velocity_b += inverse_inertia_b * impulse;
		}
		// 축 용수철. (진짜 용수철이라 이완에도 준다)
		if joint.enable_spring && joint.hertz > 0.0 {
			let spring_softness = joint.spring_softness;
			let bias = spring_softness.bias_rate * (translation - joint.spring_target);
			let speed = axis_x * (velocity_b_x - velocity_a_x) + axis_y * (velocity_b_y - velocity_a_y) + axial_cross_b * angular_velocity_b - axial_cross_a * angular_velocity_a;
			let impulse = -spring_softness.mass_scale * axial_mass * (speed + bias) - spring_softness.impulse_scale * joint.spring_impulse;
			joint.spring_impulse += impulse;
			velocity_a_x -= inverse_mass_a_x * impulse * axis_x;
			velocity_a_y -= inverse_mass_a_y * impulse * axis_y;
			angular_velocity_a -= inverse_inertia_a * impulse * axial_cross_a;
			velocity_b_x += inverse_mass_b_x * impulse * axis_x;
			velocity_b_y += inverse_mass_b_y * impulse * axis_y;
			angular_velocity_b += inverse_inertia_b * impulse * axial_cross_b;
		}
		// 축 위 자리 한도.
		if joint.enable_limit {
			for side in 0..2 {
				let sign = if side == 0 {
					1.0
				}
				else {
					-1.0
				};
				let constraint = if side == 0 {
					translation - joint.lower_limit
				}
				else {
					joint.upper_limit - translation
				};
				let mut bias = 0.0;
				let mut mass_scale = 1.0;
				let mut impulse_scale = 0.0;
				if constraint > 0.0 {
					bias = constraint * inverse_sub_step_time;
				}
				else if use_bias {
					bias = joint_softness.bias_rate * constraint;
					mass_scale = joint_softness.mass_scale;
					impulse_scale = joint_softness.impulse_scale;
				}
				let speed = sign * (axis_x * (velocity_b_x - velocity_a_x) + axis_y * (velocity_b_y - velocity_a_y) + axial_cross_b * angular_velocity_b - axial_cross_a * angular_velocity_a);
				let old_impulse = if side == 0 {
					joint.lower_impulse
				}
				else {
					joint.upper_impulse
				};
				let mut impulse = -axial_mass * mass_scale * (speed + bias) - impulse_scale * old_impulse;
				let new_impulse = js_max(old_impulse + impulse, 0.0);
				impulse = new_impulse - old_impulse;
				if side == 0 {
					joint.lower_impulse = new_impulse;
				}
				else {
					joint.upper_impulse = new_impulse;
				}
				let applied_impulse = sign * impulse;
				velocity_a_x -= inverse_mass_a_x * applied_impulse * axis_x;
				velocity_a_y -= inverse_mass_a_y * applied_impulse * axis_y;
				angular_velocity_a -= inverse_inertia_a * applied_impulse * axial_cross_a;
				velocity_b_x += inverse_mass_b_x * applied_impulse * axis_x;
				velocity_b_y += inverse_mass_b_y * applied_impulse * axis_y;
				angular_velocity_b += inverse_inertia_b * applied_impulse * axial_cross_b;
			}
		}
		// 축에서 벗어나지 않게. (미닫이는 돌지도 않게 둘을 함께 푼다)
		let perpendicular_x = -axis_y;
		let perpendicular_y = axis_x;
		let mut bias = 0.0;
		let mut mass_scale = 1.0;
		let mut impulse_scale = 0.0;
		if use_bias {
			bias = joint_softness.bias_rate * (perpendicular_x * offset_x + perpendicular_y * offset_y);
			mass_scale = joint_softness.mass_scale;
			impulse_scale = joint_softness.impulse_scale;
		}
		let perpendicular_cross_a = (offset_x + anchor_a_x) * perpendicular_y - (offset_y + anchor_a_y) * perpendicular_x;
		let perpendicular_cross_b = anchor_b_x * perpendicular_y - anchor_b_y * perpendicular_x;
		let speed = perpendicular_x * (velocity_b_x - velocity_a_x) + perpendicular_y * (velocity_b_y - velocity_a_y) + perpendicular_cross_b * angular_velocity_b - perpendicular_cross_a * angular_velocity_a;
		let impulse;
		let mut angular_impulse = 0.0;
		if is_slider {
			let mut angular_bias = 0.0;
			if use_bias {
				let relative_angle = compute_relative_angle(solver_body_b.delta_rotation_cosine, solver_body_b.delta_rotation_sine, solver_body_a.delta_rotation_cosine, solver_body_a.delta_rotation_sine);
				angular_bias = joint_softness.bias_rate * PhysicsMath2D::unwind_angle(relative_angle + joint.delta_angle);
			}
			let angular_speed = angular_velocity_b - angular_velocity_a;
			let k11 = (inverse_mass_a_x + inverse_mass_b_x) * perpendicular_x * perpendicular_x + (inverse_mass_a_y + inverse_mass_b_y) * perpendicular_y * perpendicular_y + inverse_inertia_a * perpendicular_cross_a * perpendicular_cross_a + inverse_inertia_b * perpendicular_cross_b * perpendicular_cross_b;
			let k12 = inverse_inertia_a * perpendicular_cross_a + inverse_inertia_b * perpendicular_cross_b;
			let k22 = if is_fixed_rotation {
				1.0
			}
			else {
				inverse_inertia_a + inverse_inertia_b
			};
			let solution = solve_symmetric22(add_locked_mass(k11, compute_locked_inverse_mass(joint, perpendicular_x, perpendicular_y)), k12, k22, speed + bias, angular_speed + angular_bias);
			impulse = -mass_scale * solution[0] - impulse_scale * joint.perpendicular_impulse;
			angular_impulse = -mass_scale * solution[1] - impulse_scale * joint.angular_impulse;
		}
		else {
			let perpendicular_mass = choose_axis_mass(joint, joint.perpendicular_mass, perpendicular_x, perpendicular_y, perpendicular_cross_a, perpendicular_cross_b);
			impulse = -mass_scale * perpendicular_mass * (speed + bias) - impulse_scale * joint.perpendicular_impulse;
		}
		joint.perpendicular_impulse += impulse;
		joint.angular_impulse += angular_impulse;
		velocity_a_x -= inverse_mass_a_x * impulse * perpendicular_x;
		velocity_a_y -= inverse_mass_a_y * impulse * perpendicular_y;
		angular_velocity_a -= inverse_inertia_a * (impulse * perpendicular_cross_a + angular_impulse);
		velocity_b_x += inverse_mass_b_x * impulse * perpendicular_x;
		velocity_b_y += inverse_mass_b_y * impulse * perpendicular_y;
		angular_velocity_b += inverse_inertia_b * (impulse * perpendicular_cross_b + angular_impulse);
	}
	write_solver_velocity(solver_body_list, joint.solver_index_a, velocity_a_x, velocity_a_y, angular_velocity_a);
	write_solver_velocity(solver_body_list, joint.solver_index_b, velocity_b_x, velocity_b_y, angular_velocity_b);
}
