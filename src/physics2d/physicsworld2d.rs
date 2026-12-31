//==============================================================================
//! 2D 물리 월드.
//! - 원본 src/physics2d/physicsworld2d.js 와 같은 API, 같은 셈이다.
//! - 강체(정적, 운동학, 동적), 모양(원, 캡슐, 선분, 볼록 다각형, 사슬), 이음매(거리, 경첩, 미닫이, 고정, 바퀴, 모터, 마우스)를 들고 걸음을 돌린다.
//!   기능은 Box2D 3(Erin Catto)와 유니티 2D 물리(Rigidbody2D, Collider2D)를 기준으로 했다.
//! - 넓은 단계는 동적 AABB 나무(DynamicTree2D), 좁은 단계는 분리축과 변 자르기, 풀이기는 부드러운 걸음(하위 걸음, 웜 스타트, 부드러운 구속, 이완, 반발),
//!   붙어 있는 몸끼리 섬으로 묶어 가만히 있으면 섬째 재운다.
//! - 결정론: 셈은 모두 f64 이고 삼각 함수는 직접 짰다. 같은 차례로 만들고 같은 step 을 부르면 원본의 같은 월드와 결과가 비트까지 같다.
//!   (짝 찾기는 열쇠 차례로 닿음을 만들고, 해시 표는 찾기에만 쓰며 훑기는 늘 칸 차례다)
//! - step(time_step, sub_step_count) 는 그 시간만큼 한 걸음, advance(time_delta) 는 고정 걸음(FixedStepper)으로 쌓아 돌리고 그리기 보간 몫을 돌려준다.
//! - 사건(닿음 시작과 끝, 세게 부딪힘, 센서 들어옴과 나감)은 step 마다 새로 모이고 다음 step 까지 읽을 수 있다.
//! - 좌표는 엔진 2D 화면과 같다. x 는 오른쪽, y 는 아래로 크고, 각도는 라디안이며 양수가 화면에서 시계 방향이다. (3D 물리는 y 가 위다)
//!   길이 단위는 WorldDefinition2D 의 length_units_per_meter 로 정한다. 화소로 쓰면 1 미터를 몇 화소로 볼지 준다. (50 ~ 100 이 흔하다)
//! - 빠른 몸은 지나온 길을 되짚어 정적 모양을 뚫지 않게 하고, BodyDefinition2D 의 is_bullet 이면 움직이는 몸도 뚫지 않는다.
//! - 원본과 다른 점: 몸과 모양과 이음매는 get_body, get_body_mut 처럼 빌려 쓰고 world[body_id] 로도 읽는다. 질의(cast_ray 같은)는 순간 이동을 반영하느라 &mut self 다.
//! - 아직 없는 것: 몸 종류 바꾸기, 여러 스레드.
//==============================================================================
// 옮긴 원문: Box2D 3 의 셈에서 옮김, MIT, THIRD_PARTY_LICENSES.md
use super::body2d::{Body2D, BodyDefinition2D, BodyType2D, MotionLock2D, NO_INDEX};
use super::distance2d::compute_distance;
use super::geometry2d::{Segment2D, ShapeGeometry2D, ShapeType2D};
use super::joint2d::{compute_relative_angle, prepare_joint, set_joint_limits, solve_joint, warm_start_joint, DistanceJointDefinition2D, HingeJointDefinition2D, Joint2D, JointType2D, MotorJointDefinition2D, MouseJointDefinition2D, SliderJointDefinition2D, WeldJointDefinition2D, WheelJointDefinition2D};
use super::narrowphase2d::{collide_shapes, test_point_in_world_shape, WorldShape2D};
use super::physicsid2d::{BodyId2D, JointId2D, ShapeId2D};
use super::physicsuserdata2d::PhysicsUserData2D;
use super::query2d::{cast_shape_on_shape, compute_shape_impact, compute_shape_penetration, is_shape_overlapped, ray_cast_shape, BodySweep2D, QueryWork2D};
use super::shape2d::{compute_shape_core_radius, compute_shape_extent, compute_shape_mass, move_shape, set_one_way_direction, set_shape_geometry, should_filters_collide, ChainDefinition2D, QueryFilter2D, Shape2D, ShapeDefinition2D};
use super::solver2d::{apply_contact_restitution, integrate_rotation, prepare_contact, solve_contact, warm_start_contact, Contact2D, OneWayState2D, SolverBody2D, StepContext2D, STATIC_SOLVER_BODY};
use crate::base::aabb2d::AABB2D;
use crate::base::dynamictree2d::DynamicTree2D;
use crate::base::jsmath::{js_max, js_min};
use crate::base::physicsmath2d::{choose_number, choose_usable_number, is_usable_number, is_usable_vector_2d, PhysicsMath2D};
use crate::base::softness::make_softness;
use crate::base::vector2::Vector2;
use crate::misc::fixedstepper::FixedStepper;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::ops::{Index, IndexMut};

/// 닿음 짝 열쇠의 위쪽 배수. (작은 모양 번호 x 이 값 + 큰 모양 번호)
const CONTACT_KEY_MULTIPLIER: u64 = 4294967296;
/// 한 하위 걸음에 도는 가장 큰 각도. (Box2D 의 B2_MAX_ROTATION = 0.25 파이)
const MAXIMUM_ROTATION: f64 = 0.25 * std::f64::consts::PI;
/// 잠들기 전에 가만히 있어야 하는 시간. (초, Box2D 의 B2_TIME_TO_SLEEP)
const TIME_TO_SLEEP: f64 = 0.5;
/// 한쪽만 막는 발판이 받치는 쪽으로 볼 법선 기울기의 코사인.
const ONE_WAY_ALIGNMENT: f64 = 0.4;
/// 한 걸음을 나누는 하위 걸음의 최대 수. (이보다 많이 청하면 이 수로 나눈다)
const MAXIMUM_SUB_STEP_COUNT: u32 = 256;

//==============================================================================
/// 월드 정의. (PhysicsWorld2D 에 넘기는 값)
/// - length_units_per_meter 는 1 미터가 몇 길이 단위인지다. 화소로 쓰면 50 처럼 준다. 허용 오차(0.005 m), 앞질러 보기 거리, 뚱뚱한 상자 여유,
///   잠들 속력 같은 안쪽 길이와 아래 기본값이 이 값에 맞춰진다. (Box2D 의 b2SetLengthUnitsPerMeter 와 같은 뜻)
/// - 엔진 화면은 y 가 아래로 커서 기본 중력은 (0, 10 x length_units_per_meter) 다.
///
/// # 예제
/// 화소 단위 월드 정의
/// ```rust
/// use vanilla::WorldDefinition2D;
///
/// let world_definition = WorldDefinition2D::new(50.0);
/// assert_eq!(world_definition.gravity.y, 500.0);
/// assert_eq!(world_definition.restitution_threshold, 50.0);
/// assert_eq!(world_definition.contact_hertz, 30.0);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorldDefinition2D {
	/// 1 미터의 길이 단위 수.
	pub length_units_per_meter: f64,
	/// 중력 가속도. (길이 단위 / 초의 제곱)
	pub gravity: Vector2,
	/// 잠자기를 쓸지. (기본 true)
	pub enable_sleep: bool,
	/// 빠른 몸이 정적 모양을 뚫지 않게 볼지. (기본 true)
	pub enable_continuous: bool,
	/// 닿음의 부드러움 진동수. (기본 30)
	pub contact_hertz: f64,
	/// 닿음의 감쇠비. (기본 10)
	pub contact_damping_ratio: f64,
	/// 이음매의 부드러움 진동수. (기본 60)
	pub joint_hertz: f64,
	/// 이음매의 감쇠비. (기본 2)
	pub joint_damping_ratio: f64,
	/// 이 속력보다 느리게 부딪히면 튀지 않는다. (기본 1 m/s)
	pub restitution_threshold: f64,
	/// 이 속력보다 빠르게 부딪히면 세게 부딪힌 사건을 낸다. (기본 1 m/s)
	pub hit_event_threshold: f64,
	/// 겹침을 밀어내는 가장 큰 속력. (기본 3 m/s)
	pub maximum_contact_push_speed: f64,
	/// 몸의 가장 큰 속력. (기본 400 m/s)
	pub maximum_linear_speed: f64,
}

impl Default for WorldDefinition2D {
	//==============================================================================
	/// 기본값. (1 미터가 1 길이 단위)
	//==============================================================================
	fn default() -> WorldDefinition2D {
		WorldDefinition2D::new(1.0)
	}
}

impl WorldDefinition2D {
	//==============================================================================
	/// 생성. (Box2D 3.0 의 기본값을 length_units_per_meter 에 맞춘다)
	///
	/// # 인자
	/// - `length_units_per_meter`: 1 미터의 길이 단위 수. (0 보다 커야 한다, 아니면 1)
	///
	/// # 돌려줌
	/// 새 정의.
	//==============================================================================
	pub fn new(length_units_per_meter: f64) -> WorldDefinition2D {
		let units_per_meter = if length_units_per_meter > 0.0 && is_usable_number(length_units_per_meter) {
			length_units_per_meter
		}
		else {
			1.0
		};
		WorldDefinition2D {
			length_units_per_meter: units_per_meter,
			gravity: Vector2::create(0.0, 10.0 * units_per_meter),
			enable_sleep: true,
			enable_continuous: true,
			contact_hertz: 30.0,
			contact_damping_ratio: 10.0,
			joint_hertz: 60.0,
			joint_damping_ratio: 2.0,
			restitution_threshold: 1.0 * units_per_meter,
			hit_event_threshold: 1.0 * units_per_meter,
			maximum_contact_push_speed: 3.0 * units_per_meter,
			maximum_linear_speed: 400.0 * units_per_meter,
		}
	}
}

//==============================================================================
/// 닿음 사건. (닿기 시작하거나 끝난 모양 짝)
///
/// # 예제
/// 닿기 시작한 짝 세기
/// ```rust
/// use vanilla::{BodyDefinition2D, BodyType2D, Circle2D, PhysicsWorld2D, Polygon2D, ShapeDefinition2D, Vector2, WorldDefinition2D};
///
/// let mut world = PhysicsWorld2D::new(&WorldDefinition2D::new(1.0));
/// let ground_id = world.create_body(&BodyDefinition2D::new());
/// world.create_shape(ground_id, &ShapeDefinition2D::new(), Polygon2D::make_box(5.0, 0.5));
/// let mut ball_definition = BodyDefinition2D::new();
/// ball_definition.body_type = BodyType2D::Dynamic;
/// ball_definition.position = Vector2::create(0.0, -1.0);
/// let ball_id = world.create_body(&ball_definition);
/// world.create_shape(ball_id, &ShapeDefinition2D::new(), Circle2D::create(Vector2::zero(), 0.25));
/// let mut begin_count = 0;
/// for _ in 0..60 {
/// 	world.step(1.0 / 60.0, 4);
/// 	begin_count += world.get_contact_begin_events().len();
/// }
/// assert_eq!(begin_count, 1);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContactEvent2D {
	/// 첫 모양.
	pub shape_id_a: ShapeId2D,
	/// 둘째 모양.
	pub shape_id_b: ShapeId2D,
}

//==============================================================================
/// 세게 부딪힌 사건. (소리나 파편을 낼 때)
/// - ShapeDefinition2D 의 enable_hit_events 를 켠 모양이 WorldDefinition2D 의 hit_event_threshold 보다 빠르게 부딪힌 걸음에 난다.
///
/// # 예제
/// 맞은 속력 읽기
/// ```rust
/// use vanilla::{ContactHitEvent2D, ShapeId2D, Vector2};
///
/// let hit_event = ContactHitEvent2D {
/// 	shape_id_a: ShapeId2D::new(0, 0),
/// 	shape_id_b: ShapeId2D::new(1, 0),
/// 	point: Vector2::zero(),
/// 	normal: Vector2::create(0.0, -1.0),
/// 	approach_speed: 4.5,
/// 	impulse: 9.0,
/// };
/// assert_eq!(hit_event.approach_speed, 4.5);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContactHitEvent2D {
	/// 첫 모양.
	pub shape_id_a: ShapeId2D,
	/// 둘째 모양.
	pub shape_id_b: ShapeId2D,
	/// 부딪힌 자리. (월드, 접점들의 가운데)
	pub point: Vector2,
	/// 첫 모양에서 둘째 모양으로 가는 법선.
	pub normal: Vector2,
	/// 다가오던 속력.
	pub approach_speed: f64,
	/// 그 걸음의 법선 충격.
	pub impulse: f64,
}

//==============================================================================
/// 센서 사건. (센서에 들어오거나 나간 모양)
///
/// # 예제
/// 센서 사건 만들기
/// ```rust
/// use vanilla::{SensorEvent2D, ShapeId2D};
///
/// let sensor_event = SensorEvent2D { sensor_shape_id: ShapeId2D::new(0, 0), visitor_shape_id: ShapeId2D::new(1, 0) };
/// assert_eq!(sensor_event.visitor_shape_id.get_index(), 1);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SensorEvent2D {
	/// 센서 모양.
	pub sensor_shape_id: ShapeId2D,
	/// 들어오거나 나간 모양.
	pub visitor_shape_id: ShapeId2D,
}

//==============================================================================
/// 광선 결과.
///
/// # 예제
/// 광선 결과 만들기
/// ```rust
/// use vanilla::{RayResult2D, ShapeId2D, Vector2};
///
/// let ray_result = RayResult2D { shape_id: ShapeId2D::new(0, 0), point: Vector2::create(1.0, 2.0), normal: Vector2::create(0.0, -1.0), fraction: 0.5 };
/// assert_eq!(ray_result.fraction, 0.5);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RayResult2D {
	/// 맞은 모양.
	pub shape_id: ShapeId2D,
	/// 맞은 점. (월드)
	pub point: Vector2,
	/// 맞은 겉면의 바깥쪽 법선.
	pub normal: Vector2,
	/// 광선 위 몫. (0 이면 시작점, 1 이면 끝점)
	pub fraction: f64,
}

//==============================================================================
/// 모양 쓸기 결과.
/// - 처음부터 겹쳐 있었으면 fraction 이 0 이고 법선은 옮기는 방향의 반대다.
///
/// # 예제
/// 쓸기 결과 만들기
/// ```rust
/// use vanilla::{ShapeCastResult2D, ShapeId2D, Vector2};
///
/// let cast_result = ShapeCastResult2D {
/// 	shape_id: ShapeId2D::new(0, 0),
/// 	point: Vector2::create(1.0, 2.0),
/// 	normal: Vector2::create(0.0, -1.0),
/// 	fraction: 0.25,
/// };
/// assert_eq!(cast_result.fraction, 0.25);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShapeCastResult2D {
	/// 맞은 모양.
	pub shape_id: ShapeId2D,
	/// 맞닿은 점. (맞은 모양 위, 월드)
	pub point: Vector2,
	/// 맞은 겉면의 바깥쪽 법선.
	pub normal: Vector2,
	/// 옮긴 거리의 몫. (이 몫만큼 옮기면 맞닿는다)
	pub fraction: f64,
}

//==============================================================================
/// 가장 가까운 점 결과.
///
/// # 예제
/// 가장 가까운 점 결과 만들기
/// ```rust
/// use vanilla::{ClosestPointResult2D, ShapeId2D, Vector2};
///
/// let closest_result = ClosestPointResult2D {
/// 	shape_id: ShapeId2D::new(0, 0),
/// 	point: Vector2::create(1.0, 0.0),
/// 	distance: 2.0,
/// };
/// assert_eq!(closest_result.distance, 2.0);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClosestPointResult2D {
	/// 가장 가까운 모양.
	pub shape_id: ShapeId2D,
	/// 그 모양에서 가장 가까운 점. (월드, 물은 점이 속에 들었으면 그 점)
	pub point: Vector2,
	/// 물은 점까지의 거리. (속에 들었으면 0)
	pub distance: f64,
}

//==============================================================================
/// 걸어 다니는 모양이 막힌 자리 하나. (안에서 쓴다, 캐릭터 컨트롤러)
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub(crate) struct MoverHit2D {
	pub(crate) shape_id: ShapeId2D,
	/// 쓸기면 몫, 겹침이면 깊이.
	pub(crate) amount: f64,
	/// 모양 위의 점.
	pub(crate) point: Vector2,
	/// 모양의 바깥 방향.
	pub(crate) normal: Vector2,
}

//==============================================================================
/// 사슬이 선분 하나를 만들 때 이웃한 점. (안에서 쓴다)
//==============================================================================
#[derive(Clone, Copy, Debug)]
struct ChainLink2D {
	is_one_sided: bool,
	previous: Option<Vector2>,
	next: Option<Vector2>,
}

//==============================================================================
/// 2D 물리 월드.
///
/// # 예제
/// 상자를 떨어뜨려 땅에 쌓기
/// ```rust
/// use vanilla::{BodyDefinition2D, BodyType2D, PhysicsWorld2D, Polygon2D, Segment2D, ShapeDefinition2D, Vector2, WorldDefinition2D};
///
/// let mut world = PhysicsWorld2D::new(&WorldDefinition2D::new(1.0));
/// let ground_id = world.create_body(&BodyDefinition2D::new());
/// world.create_shape(ground_id, &ShapeDefinition2D::new(), Segment2D::create(Vector2::create(-10.0, 0.0), Vector2::create(10.0, 0.0)));
/// let mut box_id_list = Vec::new();
/// for index in 0..3 {
/// 	let mut body_definition = BodyDefinition2D::new();
/// 	body_definition.body_type = BodyType2D::Dynamic;
/// 	body_definition.position = Vector2::create(0.0, -0.5 - index as f64 * 1.1);
/// 	let body_id = world.create_body(&body_definition);
/// 	world.create_shape(body_id, &ShapeDefinition2D::new(), Polygon2D::make_box(0.5, 0.5));
/// 	box_id_list.push(body_id);
/// }
/// for _ in 0..180 {
/// 	world.step(1.0 / 60.0, 4);
/// }
/// let top_body = &world[box_id_list[2]];
/// assert!((top_body.get_position().y + 2.5).abs() < 0.02);
/// assert!(!top_body.is_awake());
/// ```
//==============================================================================
pub struct PhysicsWorld2D {
	length_units_per_meter: f64,
	gravity_x: f64,
	gravity_y: f64,
	enable_sleep: bool,
	enable_continuous: bool,
	contact_hertz: f64,
	contact_damping_ratio: f64,
	joint_hertz: f64,
	joint_damping_ratio: f64,
	restitution_threshold: f64,
	hit_event_threshold: f64,
	maximum_contact_push_speed: f64,
	maximum_linear_speed: f64,
	pub(crate) linear_slop: f64,
	speculative_distance: f64,
	aabb_margin: f64,
	sleep_threshold: f64,
	pub(crate) body_list: Vec<Option<Body2D>>,
	body_generation_list: Vec<u32>,
	body_free_list: Vec<usize>,
	pub(crate) shape_list: Vec<Option<Shape2D>>,
	shape_generation_list: Vec<u32>,
	shape_free_list: Vec<usize>,
	pub(crate) joint_list: Vec<Option<Joint2D>>,
	joint_generation_list: Vec<u32>,
	joint_free_list: Vec<usize>,
	pub(crate) contact_list: Vec<Contact2D>,
	contact_free_list: Vec<usize>,
	contact_table: HashMap<u64, usize>,
	tree: DynamicTree2D<usize>,
	move_buffer: Vec<usize>,
	shape_moved_list: Vec<bool>,
	solver_body_list: Vec<SolverBody2D>,
	solver_body_count: usize,
	/// 이번 걸음에 푸는 닿음의 칸 번호.
	active_contact_list: Vec<usize>,
	/// 이번 걸음에 푸는 이음매의 칸 번호.
	active_joint_list: Vec<usize>,
	/// 이번 걸음에 길을 되짚어 볼 빠른 몸의 칸 번호.
	fast_body_list: Vec<usize>,
	query_work: QueryWork2D,
	/// 가장 가까운 점 찾기에 쓰는 점 모양.
	query_point: WorldShape2D,
	contact_begin_event_list: Vec<ContactEvent2D>,
	contact_end_event_list: Vec<ContactEvent2D>,
	contact_hit_event_list: Vec<ContactHitEvent2D>,
	sensor_begin_event_list: Vec<SensorEvent2D>,
	sensor_end_event_list: Vec<SensorEvent2D>,
	/// 걸음 사이에 없앤 것까지 모아 두었다가 다음 걸음에 내는 끝 사건.
	pending_contact_end_event_list: Vec<ContactEvent2D>,
	pending_sensor_end_event_list: Vec<SensorEvent2D>,
	fixed_stepper: FixedStepper,
	sub_step_count: u32,
	interpolation_alpha: f64,
}

impl PhysicsWorld2D {
	//==============================================================================
	/// 생성.
	///
	/// # 인자
	/// - `world_definition`: 월드 정의.
	///
	/// # 돌려줌
	/// 빈 월드.
	//==============================================================================
	pub fn new(world_definition: &WorldDefinition2D) -> PhysicsWorld2D {
		let units_per_meter = if world_definition.length_units_per_meter > 0.0 && is_usable_number(world_definition.length_units_per_meter) {
			world_definition.length_units_per_meter
		}
		else {
			1.0
		};
		let fallback = WorldDefinition2D::new(units_per_meter);
		let gravity = if is_usable_vector_2d(world_definition.gravity) {
			world_definition.gravity
		}
		else {
			fallback.gravity
		};
		let linear_slop = 0.005 * units_per_meter;
		PhysicsWorld2D {
			length_units_per_meter: units_per_meter,
			gravity_x: gravity.x,
			gravity_y: gravity.y,
			enable_sleep: world_definition.enable_sleep,
			enable_continuous: world_definition.enable_continuous,
			contact_hertz: js_max(0.0, choose_usable_number(world_definition.contact_hertz, fallback.contact_hertz)),
			contact_damping_ratio: js_max(0.0, choose_usable_number(world_definition.contact_damping_ratio, fallback.contact_damping_ratio)),
			joint_hertz: js_max(0.0, choose_usable_number(world_definition.joint_hertz, fallback.joint_hertz)),
			joint_damping_ratio: js_max(0.0, choose_usable_number(world_definition.joint_damping_ratio, fallback.joint_damping_ratio)),
			restitution_threshold: js_max(0.0, choose_number(world_definition.restitution_threshold, fallback.restitution_threshold)),
			hit_event_threshold: js_max(0.0, choose_number(world_definition.hit_event_threshold, fallback.hit_event_threshold)),
			maximum_contact_push_speed: js_max(0.0, choose_number(world_definition.maximum_contact_push_speed, fallback.maximum_contact_push_speed)),
			maximum_linear_speed: js_max(0.0, choose_number(world_definition.maximum_linear_speed, fallback.maximum_linear_speed)),
			linear_slop,
			speculative_distance: 4.0 * linear_slop,
			aabb_margin: 0.05 * units_per_meter,
			sleep_threshold: 0.05 * units_per_meter,
			body_list: Vec::new(),
			body_generation_list: Vec::new(),
			body_free_list: Vec::new(),
			shape_list: Vec::new(),
			shape_generation_list: Vec::new(),
			shape_free_list: Vec::new(),
			joint_list: Vec::new(),
			joint_generation_list: Vec::new(),
			joint_free_list: Vec::new(),
			contact_list: Vec::new(),
			contact_free_list: Vec::new(),
			contact_table: HashMap::new(),
			tree: DynamicTree2D::new(),
			move_buffer: Vec::new(),
			shape_moved_list: Vec::new(),
			solver_body_list: Vec::new(),
			solver_body_count: 0,
			active_contact_list: Vec::new(),
			active_joint_list: Vec::new(),
			fast_body_list: Vec::new(),
			query_work: QueryWork2D::new(),
			query_point: WorldShape2D::new(),
			contact_begin_event_list: Vec::new(),
			contact_end_event_list: Vec::new(),
			contact_hit_event_list: Vec::new(),
			sensor_begin_event_list: Vec::new(),
			sensor_end_event_list: Vec::new(),
			pending_contact_end_event_list: Vec::new(),
			pending_sensor_end_event_list: Vec::new(),
			fixed_stepper: FixedStepper::new(1.0 / 60.0, 5),
			sub_step_count: 4,
			interpolation_alpha: 1.0,
		}
	}

	//==============================================================================
	/// 1 미터의 길이 단위 수 반환.
	///
	/// # 돌려줌
	/// 1 미터의 길이 단위 수.
	//==============================================================================
	pub fn get_length_units_per_meter(&self) -> f64 {
		self.length_units_per_meter
	}

	//==============================================================================
	/// 중력 설정. (잠든 몸은 깨우지 않는다)
	///
	/// # 인자
	/// - `gravity`: 중력 가속도.
	//==============================================================================
	pub fn set_gravity(&mut self, gravity: Vector2) {
		if !is_usable_vector_2d(gravity) {
			return;
		}
		self.gravity_x = gravity.x;
		self.gravity_y = gravity.y;
	}

	//==============================================================================
	/// 중력 반환.
	///
	/// # 돌려줌
	/// 중력 가속도.
	//==============================================================================
	pub fn get_gravity(&self) -> Vector2 {
		Vector2::create(self.gravity_x, self.gravity_y)
	}

	//==============================================================================
	/// 잠자기를 쓸지 설정. (끄면 모든 몸을 깨운다)
	///
	/// # 인자
	/// - `enable_sleep`: 잠자기를 쓸지.
	//==============================================================================
	pub fn set_sleep_enabled(&mut self, enable_sleep: bool) {
		self.enable_sleep = enable_sleep;
		if !enable_sleep {
			for body in self.body_list.iter_mut().flatten() {
				if body.body_type != BodyType2D::Static {
					body.is_awake = true;
					body.sleep_time = 0.0;
				}
			}
		}
	}

	//==============================================================================
	/// 잠자기를 쓰는지.
	///
	/// # 돌려줌
	/// 잠자기를 쓰면 true.
	//==============================================================================
	pub fn is_sleep_enabled(&self) -> bool {
		self.enable_sleep
	}

	//==============================================================================
	/// 빠른 몸이 정적 모양을 뚫지 않게 볼지 설정. (연속 충돌)
	///
	/// # 인자
	/// - `enable_continuous`: 볼지.
	//==============================================================================
	pub fn set_continuous_enabled(&mut self, enable_continuous: bool) {
		self.enable_continuous = enable_continuous;
	}

	//==============================================================================
	/// 연속 충돌을 쓰는지.
	///
	/// # 돌려줌
	/// 쓰면 참.
	//==============================================================================
	pub fn is_continuous_enabled(&self) -> bool {
		self.enable_continuous
	}

	//==============================================================================
	/// 넓은 단계 나무 반환. (살펴보기용, 사용자 값은 모양 칸 번호)
	///
	/// # 돌려줌
	/// 모양의 뚱뚱한 상자를 든 나무.
	//==============================================================================
	pub fn get_broad_phase_tree(&self) -> &DynamicTree2D<usize> {
		&self.tree
	}

	//==============================================================================
	/// 몸 만들기.
	///
	/// # 인자
	/// - `body_definition`: 몸 정의.
	///
	/// # 돌려줌
	/// 새 몸의 아이디.
	//==============================================================================
	pub fn create_body(&mut self, body_definition: &BodyDefinition2D) -> BodyId2D {
		let index = if let Some(free_index) = self.body_free_list.pop() {
			free_index
		}
		else {
			self.body_list.push(None);
			self.body_generation_list.push(0);
			self.body_list.len() - 1
		};
		let generation = self.body_generation_list[index];
		let mut data = Body2D::new_empty(BodyId2D::new(index, generation));
		data.body_type = body_definition.body_type;
		let position = if is_usable_vector_2d(body_definition.position) {
			body_definition.position
		}
		else {
			Vector2::zero()
		};
		let rotation = PhysicsMath2D::compute_rotation(choose_usable_number(body_definition.angle, 0.0));
		data.position_x = position.x;
		data.position_y = position.y;
		data.rotation_cosine = rotation.cosine;
		data.rotation_sine = rotation.sine;
		save_previous_transform(&mut data);
		data.update_center();
		data.motion_locks = body_definition.motion_locks & 7;
		if data.body_type != BodyType2D::Static {
			let linear_velocity = if is_usable_vector_2d(body_definition.linear_velocity) {
				body_definition.linear_velocity
			}
			else {
				Vector2::zero()
			};
			data.linear_velocity_x = linear_velocity.x;
			data.linear_velocity_y = linear_velocity.y;
			data.angular_velocity = choose_usable_number(body_definition.angular_velocity, 0.0);
			data.apply_motion_locks();
		}
		data.linear_damping = js_max(0.0, choose_number(body_definition.linear_damping, 0.0));
		data.angular_damping = js_max(0.0, choose_number(body_definition.angular_damping, 0.0));
		data.gravity_scale = choose_usable_number(body_definition.gravity_scale, 1.0);
		data.enable_sleep = body_definition.enable_sleep;
		data.is_awake = data.body_type != BodyType2D::Static && body_definition.is_awake;
		data.is_bullet = body_definition.is_bullet;
		data.user_data = body_definition.user_data.clone();
		let body_id = data.id;
		self.body_list[index] = Some(data);
		self.update_body_mass(index);
		body_id
	}

	//==============================================================================
	/// 몸 없애기. (붙은 이음매와 모양도 없앤다)
	///
	/// # 인자
	/// - `body_id`: 없앨 몸.
	//==============================================================================
	pub fn destroy_body(&mut self, body_id: BodyId2D) {
		let Some(index) = self.resolve_body_index(body_id) else {
			return;
		};
		let joint_index_list = self.body_list[index].as_ref().map(|body| body.joint_index_list.clone()).unwrap_or_default();
		for joint_index in joint_index_list {
			let joint_id = self.joint_list[joint_index].as_ref().expect("이음매").id;
			self.destroy_joint(joint_id);
		}
		let shape_id_list = self.body_list[index].as_ref().map(|body| body.shape_id_list.clone()).unwrap_or_default();
		for shape_id in shape_id_list {
			self.destroy_shape_internal(shape_id, false);
		}
		self.body_list[index] = None;
		self.body_generation_list[index] += 1;
		self.body_free_list.push(index);
	}

	//==============================================================================
	/// 몸 종류 바꾸기. (부서져 떨어지는 문, 손에 들었다 놓는 물건, 멈춰 세운 상자)
	///
	/// 만든 뒤에 몸의 종류를 바꾼다. 모양, 이음매, 아이디, 자리는 그대로다.
	/// - 질량을 바로 다시 셈하고, 닿아 있거나 이음매로 이은 몸을 깨운다.
	/// - 정적 몸이 되면 속도와 힘이 0 이 된다. 다른 종류가 되면 깨어나고, 움직이던 속도를 이어 간다.
	/// - 새 종류로는 부딪히지 않는 짝의 닿음은 끝난다. (끝 사건을 낸다)
	///
	/// # 인자
	/// - `body_id`: 몸 아이디.
	/// - `body_type`: 새 종류.
	///
	/// # 돌려줌
	/// 그 종류가 되었으면 참. (이미 그 종류여도 참, 몸이 없거나 될 수 없는 종류면 거짓)
	///
	/// # 예제
	/// ```
	/// use vanilla::physics2d::{BodyDefinition2D, BodyType2D, PhysicsWorld2D, Polygon2D, ShapeDefinition2D, WorldDefinition2D};
	///
	/// let mut world = PhysicsWorld2D::new(&WorldDefinition2D::new(1.0));
	/// let crate_id = world.create_body(&BodyDefinition2D::new());
	/// world.create_shape(crate_id, &ShapeDefinition2D::new(), Polygon2D::make_box(0.5, 0.5));
	/// world.advance(0.5);
	/// assert_eq!(world[crate_id].get_position().y, 0.0);
	/// assert!(world.set_body_type(crate_id, BodyType2D::Dynamic));
	/// world.advance(0.5);
	/// assert!(world[crate_id].get_position().y != 0.0);
	/// ```
	//==============================================================================
	pub fn set_body_type(&mut self, body_id: BodyId2D, body_type: BodyType2D) -> bool {
		let Some(index) = self.resolve_body_index(body_id) else {
			return false;
		};
		let data = self.body_list[index].as_ref().expect("몸");
		if data.body_type == body_type {
			return true;
		}
		let joint_index_list = data.joint_index_list.clone();
		let shape_id_list = data.shape_id_list.clone();
		// 기대거나 디디던 몸은 잠들어 있어도 다시 셈해야 한다.
		for contact_index in 0..self.contact_list.len() {
			let contact = &self.contact_list[contact_index];
			let (body_index_a, body_index_b) = (contact.body_index_a, contact.body_index_b);
			if contact.is_alive && contact.is_touching && !contact.is_sensor && (body_index_a == index || body_index_b == index) {
				self.wake_body_index(body_index_a);
				self.wake_body_index(body_index_b);
			}
		}
		for joint_index in joint_index_list {
			let joint_data = self.joint_list[joint_index].as_ref().expect("이음매");
			let (body_index_a, body_index_b) = (joint_data.body_index_a, joint_data.body_index_b);
			self.wake_body_index(body_index_a);
			self.wake_body_index(body_index_b);
		}
		let data = self.body_list[index].as_mut().expect("몸");
		data.body_type = body_type;
		data.is_awake = body_type != BodyType2D::Static;
		data.sleep_time = 0.0;
		if body_type == BodyType2D::Static {
			data.linear_velocity_x = 0.0;
			data.linear_velocity_y = 0.0;
			data.angular_velocity = 0.0;
		}
		if body_type != BodyType2D::Dynamic {
			data.force_x = 0.0;
			data.force_y = 0.0;
			data.torque = 0.0;
		}
		let (old_center_x, old_center_y) = (data.center_x, data.center_y);
		self.update_body_mass(index);
		let data = self.body_list[index].as_mut().expect("몸");
		if body_type != BodyType2D::Dynamic {
			// 질량 중심이 원점으로 돌아왔으니 원점의 속도가 그대로이게 고친다. (동적 몸은 update_body_mass 가 고친다)
			data.linear_velocity_x += -data.angular_velocity * (data.center_y - old_center_y);
			data.linear_velocity_y += data.angular_velocity * (data.center_x - old_center_x);
		}
		data.apply_motion_locks();
		for contact_index in 0..self.contact_list.len() {
			let contact = &self.contact_list[contact_index];
			if contact.is_alive && (contact.body_index_a == index || contact.body_index_b == index) && !self.should_shapes_collide(contact.shape_index_a, contact.shape_index_b) {
				self.destroy_contact(contact_index);
			}
		}
		// 상자의 여유가 종류마다 다르고, 새로 부딪히게 된 짝을 찾아야 한다.
		for shape_id in shape_id_list {
			self.synchronize_proxy(shape_id.get_index(), true);
		}
		true
	}

	//==============================================================================
	/// 몸 아이디의 칸 번호. (없거나 세대가 다르면 None)
	//==============================================================================
	fn resolve_body_index(&self, body_id: BodyId2D) -> Option<usize> {
		let index = body_id.get_index();
		if index >= self.body_list.len() || self.body_list[index].is_none() || self.body_generation_list[index] != body_id.get_generation() {
			return None;
		}
		Some(index)
	}

	//==============================================================================
	/// 몸 반환.
	///
	/// # 인자
	/// - `body_id`: 몸 아이디.
	///
	/// # 돌려줌
	/// 몸. (없으면 None)
	//==============================================================================
	pub fn get_body(&self, body_id: BodyId2D) -> Option<&Body2D> {
		let index = self.resolve_body_index(body_id)?;
		self.body_list[index].as_ref()
	}

	//==============================================================================
	/// 몸 반환. (변경용)
	///
	/// # 인자
	/// - `body_id`: 몸 아이디.
	///
	/// # 돌려줌
	/// 몸. (없으면 None)
	//==============================================================================
	pub fn get_body_mut(&mut self, body_id: BodyId2D) -> Option<&mut Body2D> {
		let index = self.resolve_body_index(body_id)?;
		self.body_list[index].as_mut()
	}

	//==============================================================================
	/// 살아 있는 몸 아이디 목록. (칸 차례)
	///
	/// # 돌려줌
	/// 몸 아이디 목록.
	//==============================================================================
	pub fn get_body_ids(&self) -> Vec<BodyId2D> {
		self.body_list.iter().flatten().map(|body| body.id).collect()
	}

	//==============================================================================
	/// 몸의 질량, 질량 중심, 회전 관성 다시 셈.
	//==============================================================================
	fn update_body_mass(&mut self, body_index: usize) {
		let shape_list = &self.shape_list;
		let Some(data) = self.body_list[body_index].as_mut() else {
			return;
		};
		data.is_mass_dirty = false;
		data.mass = 0.0;
		data.inverse_mass = 0.0;
		data.rotational_inertia = 0.0;
		data.inverse_inertia = 0.0;
		data.maximum_extent = 0.0;
		data.core_radius = f64::MAX;
		let old_center_x = data.center_x;
		let old_center_y = data.center_y;
		data.local_center_x = 0.0;
		data.local_center_y = 0.0;
		if data.body_type != BodyType2D::Dynamic {
			data.update_center();
			for shape_id in data.shape_id_list.iter() {
				let shape_data = shape_list[shape_id.get_index()].as_ref().expect("모양");
				data.maximum_extent = js_max(data.maximum_extent, compute_shape_extent(shape_data, 0.0, 0.0));
			}
			return;
		}
		let mut mass = 0.0;
		let mut local_center_x = 0.0;
		let mut local_center_y = 0.0;
		let mut rotational_inertia = 0.0;
		for shape_id in data.shape_id_list.iter() {
			let shape_data = shape_list[shape_id.get_index()].as_ref().expect("모양");
			if shape_data.density == 0.0 {
				continue;
			}
			let mass_data = compute_shape_mass(shape_data);
			mass += mass_data[0];
			local_center_x += mass_data[0] * mass_data[1];
			local_center_y += mass_data[0] * mass_data[2];
			rotational_inertia += mass_data[3] + mass_data[0] * (mass_data[1] * mass_data[1] + mass_data[2] * mass_data[2]);
		}
		if mass > 0.0 {
			data.mass = mass;
			data.inverse_mass = 1.0 / mass;
			local_center_x *= data.inverse_mass;
			local_center_y *= data.inverse_mass;
		}
		else {
			// 질량이 없는 동적 몸은 1 로 둔다. (떨어지기는 하되 돌지 않는다)
			data.mass = 1.0;
			data.inverse_mass = 1.0;
			rotational_inertia = 0.0;
		}
		if rotational_inertia > 0.0 && (data.motion_locks & MotionLock2D::ROTATION) == 0 {
			data.rotational_inertia = rotational_inertia - data.mass * (local_center_x * local_center_x + local_center_y * local_center_y);
			data.inverse_inertia = if data.rotational_inertia > 0.0 {
				1.0 / data.rotational_inertia
			}
			else {
				0.0
			};
		}
		data.local_center_x = local_center_x;
		data.local_center_y = local_center_y;
		data.update_center();
		// 질량 중심이 옮겨졌으면 원점의 속도가 그대로이게 질량 중심 속도를 고친다.
		data.linear_velocity_x += -data.angular_velocity * (data.center_y - old_center_y);
		data.linear_velocity_y += data.angular_velocity * (data.center_x - old_center_x);
		data.apply_motion_locks();
		for shape_id in data.shape_id_list.iter() {
			let shape_data = shape_list[shape_id.get_index()].as_ref().expect("모양");
			data.maximum_extent = js_max(data.maximum_extent, compute_shape_extent(shape_data, local_center_x, local_center_y));
			if !shape_data.is_sensor {
				data.core_radius = js_min(data.core_radius, compute_shape_core_radius(shape_data));
			}
		}
	}

	//==============================================================================
	/// 모양 만들기.
	///
	/// # 인자
	/// - `body_id`: 붙일 몸.
	/// - `shape_definition`: 모양 정의.
	/// - `geometry`: 모양. (원, 캡슐, 선분, 볼록 다각형, 몸 기준)
	///
	/// # 돌려줌
	/// 새 모양 아이디. (몸이 없거나 모양이 잘못되면 None)
	//==============================================================================
	pub fn create_shape(&mut self, body_id: BodyId2D, shape_definition: &ShapeDefinition2D, geometry: impl Into<ShapeGeometry2D>) -> Option<ShapeId2D> {
		self.create_shape_internal(body_id, shape_definition, &geometry.into(), None)
	}

	//==============================================================================
	/// 모양 만들기. (link 는 사슬의 선분이면 이웃한 점과 막는 쪽, 아니면 None, 안에서 쓴다)
	///
	/// # 인자
	/// - `body_id`: 붙일 몸.
	/// - `shape_definition`: 모양 정의.
	/// - `geometry`: 기하.
	/// - `link`: { is_one_sided, previous, next } (previous 와 next 는 Vector2 나 None)
	//==============================================================================
	fn create_shape_internal(&mut self, body_id: BodyId2D, shape_definition: &ShapeDefinition2D, geometry: &ShapeGeometry2D, link: Option<ChainLink2D>) -> Option<ShapeId2D> {
		let body_index = self.resolve_body_index(body_id)?;
		let mut data = Shape2D::new_empty();
		if !set_shape_geometry(&mut data, geometry) {
			return None;
		}
		let index = if let Some(free_index) = self.shape_free_list.pop() {
			free_index
		}
		else {
			self.shape_list.push(None);
			self.shape_generation_list.push(0);
			self.shape_moved_list.push(false);
			self.shape_list.len() - 1
		};
		let generation = self.shape_generation_list[index];
		let (body_type, position_x, position_y, rotation_cosine, rotation_sine) = {
			let body_data = self.body_list[body_index].as_ref().expect("몸");
			(body_data.body_type, body_data.position_x, body_data.position_y, body_data.rotation_cosine, body_data.rotation_sine)
		};
		data.id = ShapeId2D::new(index, generation);
		data.body_id = body_id;
		data.body_index = body_index;
		data.density = js_max(0.0, choose_usable_number(shape_definition.density, 1.0));
		data.friction = js_max(0.0, choose_usable_number(shape_definition.friction, 0.6));
		data.restitution = js_max(0.0, choose_usable_number(shape_definition.restitution, 0.0));
		data.rolling_resistance = js_max(0.0, choose_usable_number(shape_definition.rolling_resistance, 0.0));
		data.surface_speed = choose_usable_number(shape_definition.surface_speed, 0.0);
		data.is_one_way = shape_definition.is_one_way;
		set_one_way_direction(&mut data, shape_definition.one_way_direction);
		if let Some(link) = link {
			data.is_chain = true;
			data.is_one_sided = link.is_one_sided;
			if let Some(previous) = link.previous {
				data.has_previous = true;
				data.previous_x = previous.x;
				data.previous_y = previous.y;
			}
			if let Some(next) = link.next {
				data.has_next = true;
				data.next_x = next.x;
				data.next_y = next.y;
			}
		}
		data.category_bits = shape_definition.filter.category_bits;
		data.mask_bits = shape_definition.filter.mask_bits;
		data.group_index = shape_definition.filter.group_index;
		data.is_sensor = shape_definition.is_sensor;
		data.enable_sensor_events = shape_definition.enable_sensor_events;
		data.enable_contact_events = shape_definition.enable_contact_events;
		data.enable_hit_events = shape_definition.enable_hit_events;
		data.user_data = shape_definition.user_data.clone();
		move_shape(&mut data, position_x, position_y, rotation_cosine, rotation_sine);
		let aabb = data.aabb;
		let margin = if body_type == BodyType2D::Static {
			0.0
		}
		else {
			self.aabb_margin
		};
		data.fat_aabb.set(aabb.min_x - margin, aabb.min_y - margin, aabb.max_x + margin, aabb.max_y + margin);
		data.proxy_id = self.tree.create_proxy(&data.fat_aabb, u32::MAX, index);
		let shape_id = data.id;
		self.shape_list[index] = Some(data);
		self.body_list[body_index].as_mut().expect("몸").shape_id_list.push(shape_id);
		self.shape_moved_list[index] = false;
		self.push_moved_shape(index);
		self.update_body_mass(body_index);
		Some(shape_id)
	}

	//==============================================================================
	/// 사슬 만들기. (이은 선분 모양들, 선분마다 모양 아이디)
	///
	/// # 인자
	/// - `body_id`: 붙일 몸.
	/// - `chain_definition`: 사슬 정의.
	///
	/// # 돌려줌
	/// 선분 모양 아이디 목록. (몸이 없거나 점이 2 개보다 적으면 빈 목록)
	//==============================================================================
	pub fn create_chain(&mut self, body_id: BodyId2D, chain_definition: &ChainDefinition2D) -> Vec<ShapeId2D> {
		let mut shape_id_list = Vec::new();
		// 겹친 점은 하나로 본다. (길이 0 인 선분은 법선이 없다)
		let mut points: Vec<Vector2> = Vec::new();
		for &point in chain_definition.points.iter() {
			if !is_usable_vector_2d(point) {
				return shape_id_list;
			}
			let is_repeated = points.last().is_some_and(|last| is_same_point(*last, point));
			if !is_repeated {
				points.push(point);
			}
		}
		if chain_definition.is_loop && points.len() > 1 && is_same_point(points[0], points[points.len() - 1]) {
			points.pop();
		}
		let point_count = points.len();
		if point_count < 2 {
			return shape_id_list;
		}
		let mut shape_definition = ShapeDefinition2D::new();
		shape_definition.density = 0.0;
		shape_definition.friction = chain_definition.friction;
		shape_definition.restitution = chain_definition.restitution;
		shape_definition.rolling_resistance = chain_definition.rolling_resistance;
		shape_definition.surface_speed = chain_definition.surface_speed;
		shape_definition.filter = chain_definition.filter;
		shape_definition.user_data = chain_definition.user_data.clone();
		let is_loop = chain_definition.is_loop && point_count > 2;
		let segment_count = if is_loop {
			point_count
		}
		else {
			point_count - 1
		};
		for index in 0..segment_count {
			let segment = Segment2D::create(points[index], points[(index + 1) % point_count]);
			let mut link = ChainLink2D {
				is_one_sided: chain_definition.is_one_sided,
				previous: None,
				next: None,
			};
			if is_loop || index > 0 {
				link.previous = Some(points[(index + point_count - 1) % point_count]);
			}
			if is_loop || index + 2 < point_count {
				link.next = Some(points[(index + 2) % point_count]);
			}
			if let Some(shape_id) = self.create_shape_internal(body_id, &shape_definition, &segment.into(), Some(link)) {
				shape_id_list.push(shape_id);
			}
		}
		shape_id_list
	}

	//==============================================================================
	/// 모양 없애기. (닿음을 지우고 몸의 질량을 다시 셈한다)
	///
	/// # 인자
	/// - `shape_id`: 없앨 모양.
	//==============================================================================
	pub fn destroy_shape(&mut self, shape_id: ShapeId2D) {
		self.destroy_shape_internal(shape_id, true);
	}

	//==============================================================================
	/// 모양 없애기. (update_mass 가 false 면 질량을 다시 셈하지 않는다)
	//==============================================================================
	fn destroy_shape_internal(&mut self, shape_id: ShapeId2D, update_mass: bool) {
		let Some(index) = self.resolve_shape_index(shape_id) else {
			return;
		};
		for contact_index in 0..self.contact_list.len() {
			let contact = &self.contact_list[contact_index];
			if contact.is_alive && (contact.shape_index_a == index || contact.shape_index_b == index) {
				let body_index_a = contact.body_index_a;
				let body_index_b = contact.body_index_b;
				self.wake_body_index(body_index_a);
				self.wake_body_index(body_index_b);
				self.destroy_contact(contact_index);
			}
		}
		let (proxy_id, body_index) = {
			let data = self.shape_list[index].as_ref().expect("모양");
			(data.proxy_id, data.body_index)
		};
		self.tree.destroy_proxy(proxy_id);
		if let Some(body_data) = self.body_list[body_index].as_mut() {
			if let Some(list_index) = body_data.shape_id_list.iter().position(|candidate| *candidate == shape_id) {
				body_data.shape_id_list.remove(list_index);
			}
		}
		self.shape_list[index] = None;
		self.shape_generation_list[index] += 1;
		self.shape_moved_list[index] = false;
		self.shape_free_list.push(index);
		if update_mass {
			self.update_body_mass(body_index);
		}
	}

	//==============================================================================
	/// 모양 아이디의 칸 번호. (없거나 세대가 다르면 None)
	//==============================================================================
	fn resolve_shape_index(&self, shape_id: ShapeId2D) -> Option<usize> {
		let index = shape_id.get_index();
		if index >= self.shape_list.len() || self.shape_list[index].is_none() || self.shape_generation_list[index] != shape_id.get_generation() {
			return None;
		}
		Some(index)
	}

	//==============================================================================
	/// 모양 반환.
	///
	/// # 인자
	/// - `shape_id`: 모양 아이디.
	///
	/// # 돌려줌
	/// 모양. (없으면 None)
	//==============================================================================
	pub fn get_shape(&self, shape_id: ShapeId2D) -> Option<&Shape2D> {
		let index = self.resolve_shape_index(shape_id)?;
		self.shape_list[index].as_ref()
	}

	//==============================================================================
	/// 모양 반환. (변경용)
	///
	/// # 인자
	/// - `shape_id`: 모양 아이디.
	///
	/// # 돌려줌
	/// 모양. (없으면 None)
	//==============================================================================
	pub fn get_shape_mut(&mut self, shape_id: ShapeId2D) -> Option<&mut Shape2D> {
		let index = self.resolve_shape_index(shape_id)?;
		self.shape_list[index].as_mut()
	}

	//==============================================================================
	/// 옮겨진 모양을 짝 찾기 목록에 넣기.
	//==============================================================================
	fn push_moved_shape(&mut self, shape_index: usize) {
		if self.shape_moved_list[shape_index] {
			return;
		}
		self.shape_moved_list[shape_index] = true;
		self.move_buffer.push(shape_index);
	}

	//==============================================================================
	/// 몸 깨우기. (칸 번호)
	//==============================================================================
	fn wake_body_index(&mut self, body_index: usize) {
		if let Some(data) = self.body_list[body_index].as_mut() {
			if data.body_type != BodyType2D::Static {
				data.is_awake = true;
				data.sleep_time = 0.0;
			}
		}
	}

	//==============================================================================
	/// 이음매 만들기. (공통, 새 이음매 칸 번호)
	//==============================================================================
	fn create_joint_internal(&mut self, joint_type: JointType2D, body_id_a: Option<BodyId2D>, body_id_b: Option<BodyId2D>, local_anchor_a: Vector2, local_anchor_b: Vector2, collide_connected: bool, user_data: PhysicsUserData2D) -> Option<usize> {
		let body_index_a = self.resolve_body_index(body_id_a?)?;
		let body_index_b = self.resolve_body_index(body_id_b?)?;
		if body_index_a == body_index_b || !is_usable_vector_2d(local_anchor_a) || !is_usable_vector_2d(local_anchor_b) {
			return None;
		}
		let index = if let Some(free_index) = self.joint_free_list.pop() {
			free_index
		}
		else {
			self.joint_list.push(None);
			self.joint_generation_list.push(0);
			self.joint_list.len() - 1
		};
		let generation = self.joint_generation_list[index];
		let body_id_a = self.body_list[body_index_a].as_ref().expect("몸").id;
		let body_id_b = self.body_list[body_index_b].as_ref().expect("몸").id;
		let mut data = Joint2D::new_empty(JointId2D::new(index, generation), joint_type, body_id_a, body_id_b);
		data.local_anchor_a_x = local_anchor_a.x;
		data.local_anchor_a_y = local_anchor_a.y;
		data.local_anchor_b_x = local_anchor_b.x;
		data.local_anchor_b_y = local_anchor_b.y;
		data.collide_connected = collide_connected;
		data.user_data = user_data;
		self.joint_list[index] = Some(data);
		self.body_list[body_index_a].as_mut().expect("몸").joint_index_list.push(index);
		self.body_list[body_index_b].as_mut().expect("몸").joint_index_list.push(index);

		// 서로 부딪히지 않는 이음매면 이미 있는 두 몸 사이 닿음을 지운다.
		if !collide_connected {
			for contact_index in 0..self.contact_list.len() {
				let contact = &self.contact_list[contact_index];
				if !contact.is_alive {
					continue;
				}
				let is_pair = (contact.body_index_a == body_index_a && contact.body_index_b == body_index_b) || (contact.body_index_a == body_index_b && contact.body_index_b == body_index_a);
				if is_pair {
					self.destroy_contact(contact_index);
				}
			}
		}
		self.wake_body_index(body_index_a);
		self.wake_body_index(body_index_b);
		Some(index)
	}

	//==============================================================================
	/// 축이 있는 이음매 만들기. (미닫이와 바퀴, 축이 0 이면 None, 안에서 쓴다)
	///
	/// # 인자
	/// - `type`: 이음매 종류. (JointType2D)
	/// - `definition`: 이음매 정의.
	//==============================================================================
	fn create_axis_joint_internal(&mut self, joint_type: JointType2D, body_id_a: Option<BodyId2D>, body_id_b: Option<BodyId2D>, local_anchor_a: Vector2, local_anchor_b: Vector2, local_axis_a: Vector2, collide_connected: bool, user_data: PhysicsUserData2D) -> Option<usize> {
		if !is_usable_vector_2d(local_axis_a) {
			return None;
		}
		let axis_length = (local_axis_a.x * local_axis_a.x + local_axis_a.y * local_axis_a.y).sqrt();
		if axis_length <= 0.0 || axis_length.is_nan() {
			return None;
		}
		let index = self.create_joint_internal(joint_type, body_id_a, body_id_b, local_anchor_a, local_anchor_b, collide_connected, user_data)?;
		let data = self.joint_list[index].as_mut().expect("이음매");
		data.local_axis_a_x = local_axis_a.x / axis_length;
		data.local_axis_a_y = local_axis_a.y / axis_length;
		Some(index)
	}

	//==============================================================================
	/// 거리 이음매 만들기.
	///
	/// # 인자
	/// - `definition`: 거리 이음매 정의.
	///
	/// # 돌려줌
	/// 새 이음매 아이디. (몸이 없으면 None)
	//==============================================================================
	pub fn create_distance_joint(&mut self, definition: &DistanceJointDefinition2D) -> Option<JointId2D> {
		let index = self.create_joint_internal(JointType2D::Distance, definition.body_id_a, definition.body_id_b, definition.local_anchor_a, definition.local_anchor_b, definition.collide_connected, definition.user_data.clone())?;
		let linear_slop = self.linear_slop;
		let data = self.joint_list[index].as_mut().expect("이음매");
		data.length = js_max(linear_slop, choose_usable_number(definition.length, 1.0));
		set_joint_limits(data, definition.min_length, definition.max_length);
		data.enable_spring = definition.enable_spring;
		data.hertz = js_max(0.0, choose_usable_number(definition.hertz, 0.0));
		data.damping_ratio = js_max(0.0, choose_usable_number(definition.damping_ratio, 0.0));
		data.enable_limit = definition.enable_limit;
		Some(data.id)
	}

	//==============================================================================
	/// 경첩 이음매 만들기.
	///
	/// # 인자
	/// - `definition`: 경첩 이음매 정의.
	///
	/// # 돌려줌
	/// 새 이음매 아이디. (몸이 없으면 None)
	//==============================================================================
	pub fn create_hinge_joint(&mut self, definition: &HingeJointDefinition2D) -> Option<JointId2D> {
		let index = self.create_joint_internal(JointType2D::Hinge, definition.body_id_a, definition.body_id_b, definition.local_anchor_a, definition.local_anchor_b, definition.collide_connected, definition.user_data.clone())?;
		let data = self.joint_list[index].as_mut().expect("이음매");
		data.reference_angle = PhysicsMath2D::unwind_angle(choose_usable_number(definition.reference_angle, 0.0));
		data.enable_spring = definition.enable_spring;
		data.hertz = js_max(0.0, choose_usable_number(definition.hertz, 0.0));
		data.damping_ratio = js_max(0.0, choose_usable_number(definition.damping_ratio, 0.0));
		data.spring_target = choose_usable_number(definition.target_angle, 0.0);
		data.enable_motor = definition.enable_motor;
		data.max_motor_torque = js_max(0.0, choose_number(definition.max_motor_torque, 0.0));
		data.motor_speed = choose_usable_number(definition.motor_speed, 0.0);
		data.enable_limit = definition.enable_limit;
		set_joint_limits(data, definition.lower_angle, definition.upper_angle);
		Some(data.id)
	}

	//==============================================================================
	/// 미닫이 이음매 만들기.
	///
	/// # 인자
	/// - `definition`: 미닫이 이음매 정의.
	///
	/// # 돌려줌
	/// 새 이음매 아이디. (몸이 없거나 축이 0 이면 None)
	//==============================================================================
	pub fn create_slider_joint(&mut self, definition: &SliderJointDefinition2D) -> Option<JointId2D> {
		let index = self.create_axis_joint_internal(JointType2D::Slider, definition.body_id_a, definition.body_id_b, definition.local_anchor_a, definition.local_anchor_b, definition.local_axis_a, definition.collide_connected, definition.user_data.clone())?;
		let data = self.joint_list[index].as_mut().expect("이음매");
		data.reference_angle = PhysicsMath2D::unwind_angle(choose_usable_number(definition.reference_angle, 0.0));
		data.enable_spring = definition.enable_spring;
		data.hertz = js_max(0.0, choose_usable_number(definition.hertz, 0.0));
		data.damping_ratio = js_max(0.0, choose_usable_number(definition.damping_ratio, 0.0));
		data.spring_target = choose_usable_number(definition.target_translation, 0.0);
		data.enable_motor = definition.enable_motor;
		data.max_motor_torque = js_max(0.0, choose_number(definition.max_motor_force, 0.0));
		data.motor_speed = choose_usable_number(definition.motor_speed, 0.0);
		data.enable_limit = definition.enable_limit;
		set_joint_limits(data, definition.lower_translation, definition.upper_translation);
		Some(data.id)
	}

	//==============================================================================
	/// 고정 이음매 만들기.
	///
	/// # 인자
	/// - `definition`: 고정 이음매 정의.
	///
	/// # 돌려줌
	/// 새 이음매 아이디. (몸이 없으면 None)
	//==============================================================================
	pub fn create_weld_joint(&mut self, definition: &WeldJointDefinition2D) -> Option<JointId2D> {
		let index = self.create_joint_internal(JointType2D::Weld, definition.body_id_a, definition.body_id_b, definition.local_anchor_a, definition.local_anchor_b, definition.collide_connected, definition.user_data.clone())?;
		let data = self.joint_list[index].as_mut().expect("이음매");
		data.reference_angle = PhysicsMath2D::unwind_angle(choose_usable_number(definition.reference_angle, 0.0));
		data.linear_hertz = js_max(0.0, choose_usable_number(definition.linear_hertz, 0.0));
		data.linear_damping_ratio = js_max(0.0, choose_usable_number(definition.linear_damping_ratio, 0.0));
		data.angular_hertz = js_max(0.0, choose_usable_number(definition.angular_hertz, 0.0));
		data.angular_damping_ratio = js_max(0.0, choose_usable_number(definition.angular_damping_ratio, 0.0));
		Some(data.id)
	}

	//==============================================================================
	/// 바퀴 이음매 만들기.
	///
	/// # 인자
	/// - `definition`: 바퀴 이음매 정의.
	///
	/// # 돌려줌
	/// 새 이음매 아이디. (몸이 없거나 축 길이가 0 이면 None)
	//==============================================================================
	pub fn create_wheel_joint(&mut self, definition: &WheelJointDefinition2D) -> Option<JointId2D> {
		let index = self.create_axis_joint_internal(JointType2D::Wheel, definition.body_id_a, definition.body_id_b, definition.local_anchor_a, definition.local_anchor_b, definition.local_axis_a, definition.collide_connected, definition.user_data.clone())?;
		let data = self.joint_list[index].as_mut().expect("이음매");
		data.enable_spring = definition.enable_spring;
		data.hertz = js_max(0.0, choose_usable_number(definition.hertz, 0.0));
		data.damping_ratio = js_max(0.0, choose_usable_number(definition.damping_ratio, 0.0));
		data.enable_motor = definition.enable_motor;
		data.max_motor_torque = js_max(0.0, choose_number(definition.max_motor_torque, 0.0));
		data.motor_speed = choose_usable_number(definition.motor_speed, 0.0);
		data.enable_limit = definition.enable_limit;
		set_joint_limits(data, definition.lower_translation, definition.upper_translation);
		Some(data.id)
	}

	//==============================================================================
	/// 모터 이음매 만들기.
	///
	/// # 인자
	/// - `definition`: 모터 이음매 정의.
	///
	/// # 돌려줌
	/// 새 이음매 아이디. (몸이 없으면 None)
	//==============================================================================
	pub fn create_motor_joint(&mut self, definition: &MotorJointDefinition2D) -> Option<JointId2D> {
		let index = self.create_joint_internal(JointType2D::Motor, definition.body_id_a, definition.body_id_b, definition.local_anchor_a, definition.local_anchor_b, definition.collide_connected, definition.user_data.clone())?;
		let data = self.joint_list[index].as_mut().expect("이음매");
		data.reference_angle = PhysicsMath2D::unwind_angle(choose_usable_number(definition.reference_angle, 0.0));
		data.motor_velocity_x = choose_usable_number(definition.linear_velocity.x, 0.0);
		data.motor_velocity_y = choose_usable_number(definition.linear_velocity.y, 0.0);
		data.max_motor_force = js_max(0.0, choose_number(definition.max_motor_force, 0.0));
		data.motor_speed = choose_usable_number(definition.motor_speed, 0.0);
		data.max_motor_torque = js_max(0.0, choose_number(definition.max_motor_torque, 0.0));
		data.linear_hertz = js_max(0.0, choose_usable_number(definition.linear_hertz, 0.0));
		data.linear_damping_ratio = js_max(0.0, choose_usable_number(definition.linear_damping_ratio, 0.0));
		data.max_spring_force = js_max(0.0, choose_number(definition.max_spring_force, 0.0));
		data.angular_hertz = js_max(0.0, choose_usable_number(definition.angular_hertz, 0.0));
		data.angular_damping_ratio = js_max(0.0, choose_usable_number(definition.angular_damping_ratio, 0.0));
		data.max_spring_torque = js_max(0.0, choose_number(definition.max_spring_torque, 0.0));
		Some(data.id)
	}

	//==============================================================================
	/// 마우스 이음매 만들기.
	///
	/// # 인자
	/// - `definition`: 마우스 이음매 정의.
	///
	/// # 돌려줌
	/// 새 이음매 아이디. (몸이 없으면 None)
	//==============================================================================
	pub fn create_mouse_joint(&mut self, definition: &MouseJointDefinition2D) -> Option<JointId2D> {
		if !is_usable_vector_2d(definition.target) {
			return None;
		}
		let index = self.create_joint_internal(JointType2D::Mouse, definition.body_id_a, definition.body_id_b, Vector2::zero(), definition.local_anchor_b, definition.collide_connected, definition.user_data.clone())?;
		let data = self.joint_list[index].as_mut().expect("이음매");
		data.target_x = definition.target.x;
		data.target_y = definition.target.y;
		data.linear_hertz = js_max(0.0, choose_usable_number(definition.hertz, 0.0));
		data.linear_damping_ratio = js_max(0.0, choose_usable_number(definition.damping_ratio, 0.0));
		data.max_spring_force = js_max(0.0, choose_number(definition.max_force, 0.0));
		Some(data.id)
	}

	//==============================================================================
	/// 이음매 없애기. (두 몸을 깨우고, 서로 부딪히지 않던 이음매면 다시 짝을 찾는다)
	///
	/// # 인자
	/// - `joint_id`: 없앨 이음매.
	//==============================================================================
	pub fn destroy_joint(&mut self, joint_id: JointId2D) {
		let Some(index) = self.resolve_joint_index(joint_id) else {
			return;
		};
		let (body_index_a, body_index_b, collide_connected) = {
			let data = self.joint_list[index].as_ref().expect("이음매");
			(data.body_index_a, data.body_index_b, data.collide_connected)
		};
		self.wake_body_index(body_index_a);
		self.wake_body_index(body_index_b);
		for body_index in [body_index_a, body_index_b] {
			let body_data = self.body_list[body_index].as_mut().expect("몸");
			if let Some(list_index) = body_data.joint_index_list.iter().position(|candidate| *candidate == index) {
				body_data.joint_index_list.remove(list_index);
			}
			if !collide_connected {
				// 다시 부딪히게 두 몸의 모양을 새로 짝짓는다.
				let shape_id_list = body_data.shape_id_list.clone();
				for shape_id in shape_id_list {
					self.push_moved_shape(shape_id.get_index());
				}
			}
		}
		self.joint_list[index] = None;
		self.joint_generation_list[index] += 1;
		self.joint_free_list.push(index);
	}

	//==============================================================================
	/// 이음매 아이디의 칸 번호. (없거나 세대가 다르면 None)
	//==============================================================================
	fn resolve_joint_index(&self, joint_id: JointId2D) -> Option<usize> {
		let index = joint_id.get_index();
		if index >= self.joint_list.len() || self.joint_list[index].is_none() || self.joint_generation_list[index] != joint_id.get_generation() {
			return None;
		}
		Some(index)
	}

	//==============================================================================
	/// 이음매 반환.
	///
	/// # 인자
	/// - `joint_id`: 이음매 아이디.
	///
	/// # 돌려줌
	/// 이음매. (없으면 None)
	//==============================================================================
	pub fn get_joint(&self, joint_id: JointId2D) -> Option<&Joint2D> {
		let index = self.resolve_joint_index(joint_id)?;
		self.joint_list[index].as_ref()
	}

	//==============================================================================
	/// 이음매 반환. (변경용)
	///
	/// # 인자
	/// - `joint_id`: 이음매 아이디.
	///
	/// # 돌려줌
	/// 이음매. (없으면 None)
	//==============================================================================
	pub fn get_joint_mut(&mut self, joint_id: JointId2D) -> Option<&mut Joint2D> {
		let index = self.resolve_joint_index(joint_id)?;
		self.joint_list[index].as_mut()
	}

	//==============================================================================
	/// 이음매의 지금 각도 반환. (경첩이 처음 각도에서 돈 만큼)
	///
	/// # 인자
	/// - `joint_id`: 이음매 아이디.
	///
	/// # 돌려줌
	/// 각도. (라디안, 경첩이 아니거나 없으면 0)
	//==============================================================================
	pub fn get_joint_angle(&self, joint_id: JointId2D) -> f64 {
		let Some(data) = self.get_joint(joint_id) else {
			return 0.0;
		};
		if data.joint_type != JointType2D::Hinge {
			return 0.0;
		}
		let body_a = self.body_list[data.body_index_a].as_ref().expect("몸");
		let body_b = self.body_list[data.body_index_b].as_ref().expect("몸");
		PhysicsMath2D::unwind_angle(compute_relative_angle(body_b.rotation_cosine, body_b.rotation_sine, body_a.rotation_cosine, body_a.rotation_sine) - data.reference_angle)
	}

	//==============================================================================
	/// 이음매의 지금 자리 반환. (미닫이와 바퀴는 축 위 거리, 거리 이음매는 두 닻 사이 길이)
	///
	/// # 인자
	/// - `joint_id`: 이음매 아이디.
	///
	/// # 돌려줌
	/// 자리. (자리가 없는 이음매거나 없으면 0)
	//==============================================================================
	pub fn get_joint_translation(&self, joint_id: JointId2D) -> f64 {
		let Some(data) = self.get_joint(joint_id) else {
			return 0.0;
		};
		let body_a = self.body_list[data.body_index_a].as_ref().expect("몸");
		let body_b = self.body_list[data.body_index_b].as_ref().expect("몸");
		let anchor_a_x = body_a.rotation_cosine * data.local_anchor_a_x - body_a.rotation_sine * data.local_anchor_a_y + body_a.position_x;
		let anchor_a_y = body_a.rotation_sine * data.local_anchor_a_x + body_a.rotation_cosine * data.local_anchor_a_y + body_a.position_y;
		let delta_x = body_b.rotation_cosine * data.local_anchor_b_x - body_b.rotation_sine * data.local_anchor_b_y + body_b.position_x - anchor_a_x;
		let delta_y = body_b.rotation_sine * data.local_anchor_b_x + body_b.rotation_cosine * data.local_anchor_b_y + body_b.position_y - anchor_a_y;
		if data.joint_type == JointType2D::Distance {
			return (delta_x * delta_x + delta_y * delta_y).sqrt();
		}
		if data.joint_type == JointType2D::Slider || data.joint_type == JointType2D::Wheel {
			let axis_x = body_a.rotation_cosine * data.local_axis_a_x - body_a.rotation_sine * data.local_axis_a_y;
			let axis_y = body_a.rotation_sine * data.local_axis_a_x + body_a.rotation_cosine * data.local_axis_a_y;
			return axis_x * delta_x + axis_y * delta_y;
		}
		0.0
	}

	//==============================================================================
	/// 살아 있는 이음매 아이디 목록. (칸 차례)
	///
	/// # 돌려줌
	/// 이음매 아이디 목록.
	//==============================================================================
	pub fn get_joint_ids(&self) -> Vec<JointId2D> {
		self.joint_list.iter().flatten().map(|joint| joint.id).collect()
	}

	//==============================================================================
	/// 몸 수 반환.
	///
	/// # 돌려줌
	/// 살아 있는 몸 수.
	//==============================================================================
	pub fn get_body_count(&self) -> usize {
		self.body_list.len() - self.body_free_list.len()
	}

	//==============================================================================
	/// 깨어 있는 몸 수 반환. (정적 몸 빼고)
	///
	/// # 돌려줌
	/// 깨어 있는 몸 수.
	//==============================================================================
	pub fn get_awake_body_count(&self) -> usize {
		self.body_list.iter().flatten().filter(|body| body.body_type != BodyType2D::Static && body.is_awake).count()
	}

	//==============================================================================
	/// 모양 수 반환.
	///
	/// # 돌려줌
	/// 살아 있는 모양 수.
	//==============================================================================
	pub fn get_shape_count(&self) -> usize {
		self.shape_list.len() - self.shape_free_list.len()
	}

	//==============================================================================
	/// 이음매 수 반환.
	///
	/// # 돌려줌
	/// 살아 있는 이음매 수.
	//==============================================================================
	pub fn get_joint_count(&self) -> usize {
		self.joint_list.len() - self.joint_free_list.len()
	}

	//==============================================================================
	/// 닿음 수 반환. (뚱뚱한 상자가 겹친 짝, 닿지 않은 것과 센서 포함)
	///
	/// # 돌려줌
	/// 닿음 수.
	//==============================================================================
	pub fn get_contact_count(&self) -> usize {
		self.contact_list.len() - self.contact_free_list.len()
	}

	//==============================================================================
	/// 지난 걸음의 닿기 시작 사건 목록. (다음 step 이나 advance 까지 쓴다)
	///
	/// # 돌려줌
	/// 닿기 시작 사건.
	//==============================================================================
	pub fn get_contact_begin_events(&self) -> &[ContactEvent2D] {
		&self.contact_begin_event_list
	}

	//==============================================================================
	/// 지난 걸음의 닿기 끝 사건 목록. (모양을 없애 끝난 것 포함)
	///
	/// # 돌려줌
	/// 닿기 끝 사건.
	//==============================================================================
	pub fn get_contact_end_events(&self) -> &[ContactEvent2D] {
		&self.contact_end_event_list
	}

	//==============================================================================
	/// 지난 걸음의 세게 부딪힌 사건 목록. (ShapeDefinition2D.enable_hit_events 를 켠 모양만, 다음 step 까지 쓴다)
	///
	/// # 돌려줌
	/// 세게 부딪힌 사건.
	//==============================================================================
	pub fn get_contact_hit_events(&self) -> &[ContactHitEvent2D] {
		&self.contact_hit_event_list
	}

	//==============================================================================
	/// 지난 걸음의 센서 들어옴 사건 목록. (다음 step 이나 advance 까지 쓴다)
	///
	/// # 돌려줌
	/// 센서 들어옴 사건.
	//==============================================================================
	pub fn get_sensor_begin_events(&self) -> &[SensorEvent2D] {
		&self.sensor_begin_event_list
	}

	//==============================================================================
	/// 지난 걸음의 센서 나감 사건 목록. (센서나 모양을 없애 나간 것 포함)
	///
	/// # 돌려줌
	/// 센서 나감 사건.
	//==============================================================================
	pub fn get_sensor_end_events(&self) -> &[SensorEvent2D] {
		&self.sensor_end_event_list
	}

	//==============================================================================
	/// 고정 걸음 시간 설정. (advance 가 쓴다, 기본 1 / 60, 0 보다 커야 한다)
	///
	/// # 인자
	/// - `step_seconds`: 한 걸음의 시간. (초)
	//==============================================================================
	pub fn set_fixed_step_seconds(&mut self, step_seconds: f64) {
		self.fixed_stepper.set_step_seconds(step_seconds);
	}

	//==============================================================================
	/// 고정 걸음 시간 반환.
	///
	/// # 돌려줌
	/// 한 걸음의 시간. (초)
	//==============================================================================
	pub fn get_fixed_step_seconds(&self) -> f64 {
		self.fixed_stepper.get_step_seconds()
	}

	//==============================================================================
	/// 하위 걸음 수 설정. (advance 가 쓴다, 기본 4, 1 이상)
	///
	/// # 인자
	/// - `sub_step_count`: 한 걸음의 하위 걸음 수.
	//==============================================================================
	pub fn set_sub_step_count(&mut self, sub_step_count: u32) {
		self.sub_step_count = limit_sub_step_count(sub_step_count);
	}

	//==============================================================================
	/// 하위 걸음 수 반환.
	///
	/// # 돌려줌
	/// 한 걸음의 하위 걸음 수.
	//==============================================================================
	pub fn get_sub_step_count(&self) -> u32 {
		self.sub_step_count
	}

	//==============================================================================
	/// 프레임 시간만큼 고정 걸음으로 나아가기. (그리기 보간 몫을 돌려준다)
	/// - 원본처럼 FixedStepper 로 돈다. 한 프레임에 5 걸음까지 돌고, 그러고도 남은 시간은 버린다.
	/// - 사건 목록은 이번에 돈 걸음 모두의 것이다. 걸음이 없던 프레임에는 비어 있다.
	///
	/// # 인자
	/// - `time_delta`: 이번 프레임의 시간. (초)
	///
	/// # 돌려줌
	/// 앞 걸음과 지금 걸음 사이 몫. (0 ~ 1, Body2D::get_interpolated_position 에 준다)
	//==============================================================================
	pub fn advance(&mut self, time_delta: f64) -> f64 {
		let sub_step_count = self.sub_step_count;
		// 걸음 함수가 월드를 빌려야 해서 고정 걸음을 잠깐 꺼내 돌리고 돌려 넣는다.
		let mut fixed_stepper = std::mem::take(&mut self.fixed_stepper);
		// step 은 앞 걸음의 사건을 비운다. 여러 걸음의 사건을 모두 모으고, 걸음이 없으면 비워 지난 사건을 다시 읽지 않게 한다.
		let mut contact_begin_event_list = Vec::new();
		let mut contact_end_event_list = Vec::new();
		let mut contact_hit_event_list = Vec::new();
		let mut sensor_begin_event_list = Vec::new();
		let mut sensor_end_event_list = Vec::new();
		self.interpolation_alpha = fixed_stepper.advance(time_delta, |step_seconds| {
			self.step(step_seconds, sub_step_count);
			contact_begin_event_list.append(&mut self.contact_begin_event_list);
			contact_end_event_list.append(&mut self.contact_end_event_list);
			contact_hit_event_list.append(&mut self.contact_hit_event_list);
			sensor_begin_event_list.append(&mut self.sensor_begin_event_list);
			sensor_end_event_list.append(&mut self.sensor_end_event_list);
			true
		});
		self.contact_begin_event_list = contact_begin_event_list;
		self.contact_end_event_list = contact_end_event_list;
		self.contact_hit_event_list = contact_hit_event_list;
		self.sensor_begin_event_list = sensor_begin_event_list;
		self.sensor_end_event_list = sensor_end_event_list;
		self.fixed_stepper = fixed_stepper;
		self.interpolation_alpha
	}

	//==============================================================================
	/// 지난 advance 의 보간 몫 반환.
	///
	/// # 돌려줌
	/// 보간 몫. (0 ~ 1)
	//==============================================================================
	pub fn get_interpolation_alpha(&self) -> f64 {
		self.interpolation_alpha
	}

	//==============================================================================
	/// 한 걸음. (짝 찾기, 닿음점, 섬과 깨우기, 풀이, 잠자기)
	///
	/// # 인자
	/// - `time_step`: 걸음 시간. (초, 0 이면 닿음만 고친다)
	/// - `sub_step_count`: 하위 걸음 수. (1 이상, 보통 4)
	//==============================================================================
	pub fn step(&mut self, time_step: f64, sub_step_count: u32) {
		self.contact_begin_event_list.clear();
		self.contact_hit_event_list.clear();
		self.sensor_begin_event_list.clear();
		for data in self.body_list.iter_mut().flatten() {
			save_previous_transform(data);
		}
		let is_running = time_step > 0.0 && is_usable_number(time_step) && is_usable_number(1.0 / time_step);
		self.apply_pending_changes();
		self.update_pairs();
		self.collide(if is_running {
			time_step
		}
		else {
			0.0
		});
		// 끝 사건은 모두 여기까지에서 난다. (앞 걸음 뒤에 없앤 것, 거르기, 짝과 닿음점)
		std::mem::swap(&mut self.contact_end_event_list, &mut self.pending_contact_end_event_list);
		std::mem::swap(&mut self.sensor_end_event_list, &mut self.pending_sensor_end_event_list);
		self.pending_contact_end_event_list.clear();
		self.pending_sensor_end_event_list.clear();
		if !is_running {
			return;
		}
		let step_count = limit_sub_step_count(sub_step_count);
		let inverse_time_step = 1.0 / time_step;
		let sub_step_time = time_step / step_count as f64;
		let inverse_sub_step_time = step_count as f64 * inverse_time_step;
		let contact_hertz = js_min(self.contact_hertz, 0.25 * inverse_sub_step_time);
		let joint_hertz = js_min(self.joint_hertz, 0.125 * inverse_sub_step_time);
		let context = StepContext2D {
			time_step,
			inverse_time_step,
			sub_step_time,
			inverse_sub_step_time,
			contact_softness: make_softness(contact_hertz, self.contact_damping_ratio, sub_step_time),
			static_softness: make_softness(2.0 * contact_hertz, self.contact_damping_ratio, sub_step_time),
			joint_softness: make_softness(joint_hertz, self.joint_damping_ratio, sub_step_time),
			restitution_threshold: self.restitution_threshold,
			maximum_bias_velocity: self.maximum_contact_push_speed,
			maximum_linear_speed: self.maximum_linear_speed,
			maximum_angular_speed: MAXIMUM_ROTATION * inverse_sub_step_time,
			gravity_x: self.gravity_x,
			gravity_y: self.gravity_y,
			contact_hertz,
			joint_damping_ratio: self.joint_damping_ratio,
		};
		self.build_islands();
		self.prepare_solver(&context);
		self.solve_sub_steps(&context, step_count);
		self.finish_solver();
		self.finalize_bodies(&context);
		self.update_sleep();
	}

	//==============================================================================
	/// 걸음 사이에 바뀐 것 반영. (질량, 이음매 깨우기, 거르기, 순간 이동)
	//==============================================================================
	fn apply_pending_changes(&mut self) {
		for body_index in 0..self.body_list.len() {
			let is_mass_dirty = self.body_list[body_index].as_ref().map(|body| body.is_mass_dirty).unwrap_or(false);
			if is_mass_dirty {
				self.update_body_mass(body_index);
			}
		}
		for joint_index in 0..self.joint_list.len() {
			let wake_pair = match self.joint_list[joint_index].as_mut() {
				Some(joint) if joint.is_wake_requested => {
					joint.is_wake_requested = false;
					Some((joint.body_index_a, joint.body_index_b))
				}
				_ => None,
			};
			if let Some((body_index_a, body_index_b)) = wake_pair {
				self.wake_body_index(body_index_a);
				self.wake_body_index(body_index_b);
			}
		}
		for shape_index in 0..self.shape_list.len() {
			let is_filter_dirty = match self.shape_list[shape_index].as_mut() {
				Some(shape) if shape.is_filter_dirty => {
					shape.is_filter_dirty = false;
					true
				}
				_ => false,
			};
			if !is_filter_dirty {
				continue;
			}
			for contact_index in 0..self.contact_list.len() {
				let contact = &self.contact_list[contact_index];
				if contact.is_alive && (contact.shape_index_a == shape_index || contact.shape_index_b == shape_index) {
					let should_collide = self.should_shapes_collide(contact.shape_index_a, contact.shape_index_b);
					if !should_collide {
						// 디디던 것이 막지 않게 되면 잠든 몸도 떨어져야 한다.
						let (body_index_a, body_index_b) = (contact.body_index_a, contact.body_index_b);
						self.wake_body_index(body_index_a);
						self.wake_body_index(body_index_b);
						self.destroy_contact(contact_index);
					}
				}
			}
			self.push_moved_shape(shape_index);
		}
		for contact_index in 0..self.contact_list.len() {
			let contact = &self.contact_list[contact_index];
			if !contact.is_alive || contact.is_sensor {
				continue;
			}
			// 표면 속도나 막는 쪽이 바뀌면 잠든 몸도 다시 본다.
			let is_dirty_a = self.shape_list[contact.shape_index_a].as_ref().expect("모양").is_surface_dirty;
			let is_dirty_b = self.shape_list[contact.shape_index_b].as_ref().expect("모양").is_surface_dirty;
			if is_dirty_a || is_dirty_b {
				let (body_index_a, body_index_b) = (contact.body_index_a, contact.body_index_b);
				self.wake_body_index(body_index_a);
				self.wake_body_index(body_index_b);
			}
		}
		for shape_data in self.shape_list.iter_mut().flatten() {
			shape_data.is_surface_dirty = false;
		}
		self.synchronize_transform_changes();
	}

	//==============================================================================
	/// 순간 이동한 몸의 모양 상자와 나무 고치기. (닿아 있던 몸을 깨운다, 안에서 쓴다)
	//==============================================================================
	fn synchronize_transform_changes(&mut self) {
		// 닿아 있던 몸은 디디던 것을 잃었을 수 있다. (옮긴 몸이 많아도 닿기는 한 번만 훑는다)
		if self.body_list.iter().flatten().any(|body| body.is_transform_dirty) {
			for contact_index in 0..self.contact_list.len() {
				let contact = &self.contact_list[contact_index];
				let (body_index_a, body_index_b) = (contact.body_index_a, contact.body_index_b);
				let is_moved = |body_index: usize| self.body_list[body_index].as_ref().is_some_and(|body| body.is_transform_dirty);
				if contact.is_alive && contact.is_touching && !contact.is_sensor && (is_moved(body_index_a) || is_moved(body_index_b)) {
					self.wake_body_index(body_index_a);
					self.wake_body_index(body_index_b);
				}
			}
		}
		for body_index in 0..self.body_list.len() {
			let (position_x, position_y, rotation_cosine, rotation_sine, shape_id_list) = match self.body_list[body_index].as_mut() {
				Some(body) if body.is_transform_dirty => {
					body.is_transform_dirty = false;
					(body.position_x, body.position_y, body.rotation_cosine, body.rotation_sine, body.shape_id_list.clone())
				}
				_ => continue,
			};
			for shape_id in shape_id_list {
				let shape_index = shape_id.get_index();
				move_shape(self.shape_list[shape_index].as_mut().expect("모양"), position_x, position_y, rotation_cosine, rotation_sine);
				self.synchronize_proxy(shape_index, true);
			}
		}
	}

	//==============================================================================
	/// 모양의 상자가 뚱뚱한 상자를 벗어났으면 나무에서 옮기기. (안에서 쓴다)
	///
	/// # 인자
	/// - `shape_index`: 모양 칸 번호.
	/// - `is_forced`: 참이면 벗어나지 않았어도 옮긴다.
	//==============================================================================
	fn synchronize_proxy(&mut self, shape_index: usize, is_forced: bool) {
		let shape_data = self.shape_list[shape_index].as_mut().expect("모양");
		let is_contained = shape_data.fat_aabb.contains(&shape_data.aabb);
		if is_contained && !is_forced {
			return;
		}
		let margin = if self.body_list[shape_data.body_index].as_ref().expect("몸").body_type == BodyType2D::Static {
			0.0
		}
		else {
			self.aabb_margin
		};
		let aabb = shape_data.aabb;
		shape_data.fat_aabb.set(aabb.min_x - margin, aabb.min_y - margin, aabb.max_x + margin, aabb.max_y + margin);
		self.tree.move_proxy(shape_data.proxy_id, &shape_data.fat_aabb);
		self.push_moved_shape(shape_index);
	}

	//==============================================================================
	/// 몸의 모든 모양을 지금 자리로 옮기기. (안에서 쓴다)
	//==============================================================================
	fn synchronize_body_shapes(&mut self, body_index: usize) {
		let (position_x, position_y, rotation_cosine, rotation_sine, shape_count) = {
			let data = self.body_list[body_index].as_ref().expect("몸");
			(data.position_x, data.position_y, data.rotation_cosine, data.rotation_sine, data.shape_id_list.len())
		};
		for list_index in 0..shape_count {
			let shape_index = self.body_list[body_index].as_ref().expect("몸").shape_id_list[list_index].get_index();
			move_shape(self.shape_list[shape_index].as_mut().expect("모양"), position_x, position_y, rotation_cosine, rotation_sine);
			self.synchronize_proxy(shape_index, false);
		}
	}

	//==============================================================================
	/// 두 모양이 닿음을 가질 수 있는지.
	//==============================================================================
	fn should_shapes_collide(&self, shape_index_a: usize, shape_index_b: usize) -> bool {
		let shape_a = self.shape_list[shape_index_a].as_ref().expect("모양");
		let shape_b = self.shape_list[shape_index_b].as_ref().expect("모양");
		if shape_a.body_index == shape_b.body_index {
			return false;
		}
		let body_a = self.body_list[shape_a.body_index].as_ref().expect("몸");
		let body_b = self.body_list[shape_b.body_index].as_ref().expect("몸");
		if shape_a.is_sensor || shape_b.is_sensor {
			// 센서는 운동학 몸이 드나드는 것도 본다. (정적끼리만 보지 않는다)
			if body_a.body_type == BodyType2D::Static && body_b.body_type == BodyType2D::Static {
				return false;
			}
			if shape_a.is_sensor && shape_b.is_sensor {
				return false;
			}
			if (shape_a.is_sensor && !shape_b.enable_sensor_events) || (shape_b.is_sensor && !shape_a.enable_sensor_events) {
				return false;
			}
		}
		else if (body_a.body_type != BodyType2D::Dynamic && body_b.body_type != BodyType2D::Dynamic) || (shape_a.shape_type == ShapeType2D::Segment && shape_b.shape_type == ShapeType2D::Segment) {
			return false;
		}
		// 서로 부딪히지 않는 이음매로 이은 두 몸.
		for &joint_index in body_a.joint_index_list.iter() {
			let joint = self.joint_list[joint_index].as_ref().expect("이음매");
			if !joint.collide_connected && (joint.body_index_a == shape_b.body_index || joint.body_index_b == shape_b.body_index) {
				return false;
			}
		}
		should_filters_collide(shape_a.category_bits, shape_a.mask_bits, shape_a.group_index, shape_b.category_bits, shape_b.mask_bits, shape_b.group_index)
	}

	//==============================================================================
	/// 옮겨진 모양의 새 짝 찾기. (나무 질의, 열쇠 차례로 닿음을 만든다)
	//==============================================================================
	fn update_pairs(&mut self) {
		let mut key_list: Vec<u64> = Vec::new();
		{
			let tree = &self.tree;
			let shape_moved_list = &self.shape_moved_list;
			for &shape_index in self.move_buffer.iter() {
				let Some(shape_data) = self.shape_list[shape_index].as_ref() else {
					continue;
				};
				if !shape_moved_list[shape_index] {
					continue;
				}
				tree.query(&shape_data.fat_aabb, u32::MAX, |proxy_id| {
					let other_index = *tree.get_user_data(proxy_id).expect("모양 번호");
					if other_index == shape_index {
						return true;
					}
					// 둘 다 옮겨졌으면 번호가 작은 쪽에서 한 번만 넣는다.
					if shape_moved_list[other_index] && other_index < shape_index {
						return true;
					}
					let minimum_index = shape_index.min(other_index) as u64;
					let maximum_index = shape_index.max(other_index) as u64;
					key_list.push(minimum_index * CONTACT_KEY_MULTIPLIER + maximum_index);
					true
				});
			}
		}
		for &shape_index in self.move_buffer.iter() {
			self.shape_moved_list[shape_index] = false;
		}
		self.move_buffer.clear();
		key_list.sort_unstable();
		let mut previous_key = u64::MAX;
		for key in key_list {
			if key == previous_key {
				continue;
			}
			previous_key = key;
			if self.contact_table.contains_key(&key) {
				continue;
			}
			let shape_index_a = (key / CONTACT_KEY_MULTIPLIER) as usize;
			let shape_index_b = (key - (shape_index_a as u64) * CONTACT_KEY_MULTIPLIER) as usize;
			if !self.should_shapes_collide(shape_index_a, shape_index_b) {
				continue;
			}
			self.create_contact(shape_index_a, shape_index_b, key);
		}
	}

	//==============================================================================
	/// 닿음 만들기. (원은 늘 B 쪽)
	//==============================================================================
	fn create_contact(&mut self, shape_index1: usize, shape_index2: usize, key: u64) {
		let mut shape_index_a = shape_index1;
		let mut shape_index_b = shape_index2;
		let type1 = self.shape_list[shape_index1].as_ref().expect("모양").shape_type;
		let type2 = self.shape_list[shape_index2].as_ref().expect("모양").shape_type;
		if type1 == ShapeType2D::Circle && type2 != ShapeType2D::Circle {
			shape_index_a = shape_index2;
			shape_index_b = shape_index1;
		}
		let index = if let Some(free_index) = self.contact_free_list.pop() {
			free_index
		}
		else {
			self.contact_list.push(Contact2D::new());
			self.contact_list.len() - 1
		};
		let shape_a = self.shape_list[shape_index_a].as_ref().expect("모양");
		let shape_b = self.shape_list[shape_index_b].as_ref().expect("모양");
		let contact = &mut self.contact_list[index];
		contact.shape_index_a = shape_index_a;
		contact.shape_index_b = shape_index_b;
		contact.body_index_a = shape_a.body_index;
		contact.body_index_b = shape_b.body_index;
		contact.key = key;
		contact.is_sensor = shape_a.is_sensor || shape_b.is_sensor;
		contact.is_touching = false;
		contact.is_alive = true;
		contact.one_way_state = OneWayState2D::None;
		contact.manifold.point_count = 0;
		self.contact_table.insert(key, index);
	}

	//==============================================================================
	/// 닿음 지우기. (닿아 있었으면 끝 사건을 낸다)
	//==============================================================================
	fn destroy_contact(&mut self, contact_index: usize) {
		if self.contact_list[contact_index].is_touching {
			push_end_event(&self.shape_list, &self.contact_list[contact_index], &mut self.pending_contact_end_event_list, &mut self.pending_sensor_end_event_list);
		}
		let contact = &mut self.contact_list[contact_index];
		self.contact_table.remove(&contact.key);
		contact.is_alive = false;
		contact.is_touching = false;
		contact.manifold.point_count = 0;
		self.contact_free_list.push(contact_index);
	}

	//==============================================================================
	/// 닿음점 고치기. (깨어 있는 몸이 낀 닿음만)
	//==============================================================================
	fn collide(&mut self, time_step: f64) {
		let mut old_id_list = [0u32; 2];
		let mut old_normal_impulse_list = [0.0; 2];
		let mut old_tangent_impulse_list = [0.0; 2];
		for contact_index in 0..self.contact_list.len() {
			if !self.contact_list[contact_index].is_alive {
				continue;
			}
			let (shape_index_a, shape_index_b, body_index_a, body_index_b) = {
				let contact = &self.contact_list[contact_index];
				(contact.shape_index_a, contact.shape_index_b, contact.body_index_a, contact.body_index_b)
			};
			let is_overlapped = {
				let shape_a = self.shape_list[shape_index_a].as_ref().expect("모양");
				let shape_b = self.shape_list[shape_index_b].as_ref().expect("모양");
				let body_a = self.body_list[body_index_a].as_ref().expect("몸");
				let body_b = self.body_list[body_index_b].as_ref().expect("몸");
				let is_active_a = body_a.body_type != BodyType2D::Static && body_a.is_awake;
				let is_active_b = body_b.body_type != BodyType2D::Static && body_b.is_awake;
				if !is_active_a && !is_active_b {
					continue;
				}
				shape_a.fat_aabb.overlaps(&shape_b.fat_aabb)
			};
			if !is_overlapped {
				self.destroy_contact(contact_index);
				continue;
			}
			let shape_a = self.shape_list[shape_index_a].as_ref().expect("모양");
			let shape_b = self.shape_list[shape_index_b].as_ref().expect("모양");
			let body_a = self.body_list[body_index_a].as_ref().expect("몸");
			let body_b = self.body_list[body_index_b].as_ref().expect("몸");
			let contact = &mut self.contact_list[contact_index];
			let was_touching = contact.is_touching;
			if contact.is_sensor {
				let is_inside = is_shape_overlapped(&shape_a.world_shape, &shape_b.world_shape, &mut self.query_work);
				contact.is_touching = is_inside;
				if is_inside && !was_touching {
					let (sensor_shape, visitor_shape) = if shape_a.is_sensor {
						(shape_a, shape_b)
					}
					else {
						(shape_b, shape_a)
					};
					if visitor_shape.enable_sensor_events {
						self.sensor_begin_event_list.push(SensorEvent2D {
							sensor_shape_id: sensor_shape.id,
							visitor_shape_id: visitor_shape.id,
						});
					}
				}
				else if !is_inside && was_touching {
					push_end_event(&self.shape_list, contact, &mut self.pending_contact_end_event_list, &mut self.pending_sensor_end_event_list);
				}
				continue;
			}
			let manifold = &mut contact.manifold;
			let old_point_count = manifold.point_count;
			if old_point_count == 0 {
				contact.rolling_impulse = 0.0;
			}
			for point_index in 0..old_point_count {
				old_id_list[point_index] = manifold.points[point_index].id;
				old_normal_impulse_list[point_index] = manifold.points[point_index].normal_impulse;
				old_tangent_impulse_list[point_index] = manifold.points[point_index].tangent_impulse;
			}
			collide_shapes(&shape_a.world_shape, &shape_b.world_shape, self.speculative_distance, self.linear_slop, manifold);
			if shape_a.is_one_way || shape_b.is_one_way {
				update_one_way(contact, shape_a, shape_b, body_a, body_b, time_step, self.speculative_distance);
			}
			else {
				contact.one_way_state = OneWayState2D::None;
			}
			let manifold = &mut contact.manifold;
			for point_index in 0..manifold.point_count {
				let manifold_point = &mut manifold.points[point_index];
				manifold_point.normal_impulse = 0.0;
				manifold_point.tangent_impulse = 0.0;
				for old_index in 0..old_point_count {
					if old_id_list[old_index] == manifold_point.id {
						manifold_point.normal_impulse = old_normal_impulse_list[old_index];
						manifold_point.tangent_impulse = old_tangent_impulse_list[old_index];
						break;
					}
				}
			}
			let is_touching = manifold.point_count > 0;
			contact.is_touching = is_touching;
			if is_touching && !was_touching {
				if shape_a.enable_contact_events || shape_b.enable_contact_events {
					self.contact_begin_event_list.push(ContactEvent2D {
						shape_id_a: shape_a.id,
						shape_id_b: shape_b.id,
					});
				}
			}
			else if !is_touching && was_touching {
				push_end_event(&self.shape_list, contact, &mut self.pending_contact_end_event_list, &mut self.pending_sensor_end_event_list);
			}
		}
	}

	//==============================================================================
	/// 섬 짓기와 깨우기. (닿은 닿음과 이음매로 이은 정적 아닌 몸들, 안에서 쓴다)
	//==============================================================================
	fn build_islands(&mut self) {
		let body_count = self.body_list.len();
		for body_index in 0..body_count {
			if let Some(data) = self.body_list[body_index].as_mut() {
				data.island_parent = if data.body_type == BodyType2D::Static {
					NO_INDEX
				}
				else {
					body_index
				};
			}
		}
		for contact_index in 0..self.contact_list.len() {
			let contact = &self.contact_list[contact_index];
			if !contact.is_alive || contact.is_sensor || !contact.is_touching {
				continue;
			}
			let (body_index_a, body_index_b) = (contact.body_index_a, contact.body_index_b);
			if island_parent_of(&self.body_list, body_index_a) == NO_INDEX || island_parent_of(&self.body_list, body_index_b) == NO_INDEX {
				continue;
			}
			link_islands(&mut self.body_list, body_index_a, body_index_b);
		}
		for joint_index in 0..self.joint_list.len() {
			let Some(joint) = self.joint_list[joint_index].as_ref() else {
				continue;
			};
			let (body_index_a, body_index_b) = (joint.body_index_a, joint.body_index_b);
			if island_parent_of(&self.body_list, body_index_a) == NO_INDEX || island_parent_of(&self.body_list, body_index_b) == NO_INDEX {
				continue;
			}
			link_islands(&mut self.body_list, body_index_a, body_index_b);
		}
		// 깨어 있는 몸이 하나라도 있는 섬은 모두 깨운다.
		let mut island_awake_list = vec![false; body_count];
		for body_index in 0..body_count {
			let is_awake_member = match self.body_list[body_index].as_ref() {
				Some(data) => data.island_parent != NO_INDEX && data.is_awake,
				None => false,
			};
			if is_awake_member {
				let root = find_island_root(&mut self.body_list, body_index);
				island_awake_list[root] = true;
			}
		}
		for body_index in 0..body_count {
			let is_sleeping_member = match self.body_list[body_index].as_ref() {
				Some(data) => data.island_parent != NO_INDEX && !data.is_awake,
				None => false,
			};
			if is_sleeping_member {
				let root = find_island_root(&mut self.body_list, body_index);
				if island_awake_list[root] {
					let data = self.body_list[body_index].as_mut().expect("몸");
					data.is_awake = true;
					data.sleep_time = 0.0;
				}
			}
		}
	}

	//==============================================================================
	/// 풀이 몸과 닿음, 이음매 준비. (안에서 쓴다)
	//==============================================================================
	fn prepare_solver(&mut self, context: &StepContext2D) {
		// 풀이 몸.
		let mut solver_body_count = 0;
		for body_index in 0..self.body_list.len() {
			let Some(data) = self.body_list[body_index].as_mut() else {
				continue;
			};
			data.solver_index = NO_INDEX;
			if data.body_type == BodyType2D::Static || !data.is_awake {
				continue;
			}
			if solver_body_count >= self.solver_body_list.len() {
				self.solver_body_list.push(STATIC_SOLVER_BODY);
			}
			let solver_body = &mut self.solver_body_list[solver_body_count];
			solver_body.body_index = body_index;
			solver_body.linear_velocity_x = data.linear_velocity_x;
			solver_body.linear_velocity_y = data.linear_velocity_y;
			solver_body.angular_velocity = data.angular_velocity;
			solver_body.delta_position_x = 0.0;
			solver_body.delta_position_y = 0.0;
			solver_body.delta_rotation_cosine = 1.0;
			solver_body.delta_rotation_sine = 0.0;
			solver_body.inverse_mass_x = if (data.motion_locks & MotionLock2D::POSITION_X) != 0 {
				0.0
			}
			else {
				data.inverse_mass
			};
			solver_body.inverse_mass_y = if (data.motion_locks & MotionLock2D::POSITION_Y) != 0 {
				0.0
			}
			else {
				data.inverse_mass
			};
			solver_body.inverse_inertia = data.inverse_inertia;
			data.solver_index = solver_body_count;
			solver_body_count += 1;
		}
		self.solver_body_count = solver_body_count;

		// 닿음과 이음매 준비.
		self.active_contact_list.clear();
		for contact_index in 0..self.contact_list.len() {
			let contact = &mut self.contact_list[contact_index];
			if !contact.is_alive || contact.is_sensor || !contact.is_touching {
				continue;
			}
			let body_a = self.body_list[contact.body_index_a].as_ref().expect("몸");
			let body_b = self.body_list[contact.body_index_b].as_ref().expect("몸");
			if body_a.solver_index == NO_INDEX && body_b.solver_index == NO_INDEX {
				continue;
			}
			let shape_a = self.shape_list[contact.shape_index_a].as_ref().expect("모양");
			let shape_b = self.shape_list[contact.shape_index_b].as_ref().expect("모양");
			contact.friction = (shape_a.friction * shape_b.friction).sqrt();
			contact.restitution = js_max(shape_a.restitution, shape_b.restitution);
			contact.rolling_resistance = js_max(shape_a.rolling_resistance, shape_b.rolling_resistance) * js_max(shape_a.radius, shape_b.radius);
			contact.surface_speed = shape_a.surface_speed + shape_b.surface_speed;
			prepare_contact(contact, body_a, body_b, &self.solver_body_list, context);
			self.active_contact_list.push(contact_index);
		}
		self.active_joint_list.clear();
		for joint_index in 0..self.joint_list.len() {
			let Some(joint) = self.joint_list[joint_index].as_mut() else {
				continue;
			};
			let body_a = self.body_list[joint.body_index_a].as_ref().expect("몸");
			let body_b = self.body_list[joint.body_index_b].as_ref().expect("몸");
			if body_a.solver_index == NO_INDEX && body_b.solver_index == NO_INDEX {
				continue;
			}
			prepare_joint(joint, body_a, body_b, &self.solver_body_list, context);
			self.active_joint_list.push(joint_index);
		}
	}

	//==============================================================================
	/// 하위 걸음과 반발. (안에서 쓴다)
	//==============================================================================
	fn solve_sub_steps(&mut self, context: &StepContext2D, sub_step_count: u32) {
		let sub_step_time = context.sub_step_time;
		for _ in 0..sub_step_count {
			integrate_velocities(&self.body_list, &mut self.solver_body_list[..self.solver_body_count], context);
			for &joint_index in self.active_joint_list.iter() {
				warm_start_joint(self.joint_list[joint_index].as_ref().expect("이음매"), &mut self.solver_body_list);
			}
			for &contact_index in self.active_contact_list.iter() {
				warm_start_contact(&self.contact_list[contact_index], &mut self.solver_body_list);
			}
			for &joint_index in self.active_joint_list.iter() {
				solve_joint(self.joint_list[joint_index].as_mut().expect("이음매"), &mut self.solver_body_list, context, true);
			}
			for &contact_index in self.active_contact_list.iter() {
				solve_contact(&mut self.contact_list[contact_index], &mut self.solver_body_list, context, true);
			}
			for solver_body in self.solver_body_list[..self.solver_body_count].iter_mut() {
				let (rotation_cosine, rotation_sine) = integrate_rotation(solver_body.delta_rotation_cosine, solver_body.delta_rotation_sine, sub_step_time * solver_body.angular_velocity);
				solver_body.delta_rotation_cosine = rotation_cosine;
				solver_body.delta_rotation_sine = rotation_sine;
				solver_body.delta_position_x += sub_step_time * solver_body.linear_velocity_x;
				solver_body.delta_position_y += sub_step_time * solver_body.linear_velocity_y;
			}
			for &joint_index in self.active_joint_list.iter() {
				solve_joint(self.joint_list[joint_index].as_mut().expect("이음매"), &mut self.solver_body_list, context, false);
			}
			for &contact_index in self.active_contact_list.iter() {
				solve_contact(&mut self.contact_list[contact_index], &mut self.solver_body_list, context, false);
			}
		}
		for &contact_index in self.active_contact_list.iter() {
			apply_contact_restitution(&mut self.contact_list[contact_index], &mut self.solver_body_list, context);
		}
	}

	//==============================================================================
	/// 풀이 마무리. (세게 부딪힌 사건, 안에서 쓴다)
	//==============================================================================
	fn finish_solver(&mut self) {
		for &contact_index in self.active_contact_list.iter() {
			let contact = &self.contact_list[contact_index];
			let shape_a = self.shape_list[contact.shape_index_a].as_ref().expect("모양");
			let shape_b = self.shape_list[contact.shape_index_b].as_ref().expect("모양");
			if !shape_a.enable_hit_events && !shape_b.enable_hit_events {
				continue;
			}
			let manifold = &contact.manifold;
			let mut approach_speed = 0.0;
			let mut impulse = 0.0;
			let mut point_x = 0.0;
			let mut point_y = 0.0;
			for manifold_point in manifold.points[..manifold.point_count].iter() {
				point_x += manifold_point.point_x;
				point_y += manifold_point.point_y;
				if manifold_point.maximum_normal_impulse > 0.0 {
					impulse += manifold_point.maximum_normal_impulse;
					approach_speed = js_max(approach_speed, -manifold_point.relative_velocity);
				}
			}
			if approach_speed <= self.hit_event_threshold || approach_speed.is_nan() {
				continue;
			}
			let scale = 1.0 / manifold.point_count as f64;
			self.contact_hit_event_list.push(ContactHitEvent2D {
				shape_id_a: shape_a.id,
				shape_id_b: shape_b.id,
				point: Vector2::create(point_x * scale, point_y * scale),
				normal: Vector2::create(manifold.normal_x, manifold.normal_y),
				approach_speed,
				impulse,
			});
		}
	}

	//==============================================================================
	/// 몸 마무리. (자리, 돌림, 연속 충돌, 상자, 잠들 시간, 안에서 쓴다)
	//==============================================================================
	fn finalize_bodies(&mut self, context: &StepContext2D) {
		self.fast_body_list.clear();
		for solver_index in 0..self.solver_body_count {
			let solver_body = self.solver_body_list[solver_index];
			let body_index = solver_body.body_index;
			let data = self.body_list[body_index].as_mut().expect("몸");
			data.linear_velocity_x = solver_body.linear_velocity_x;
			data.linear_velocity_y = solver_body.linear_velocity_y;
			data.angular_velocity = solver_body.angular_velocity;
			let cosine = solver_body.delta_rotation_cosine * data.rotation_cosine - solver_body.delta_rotation_sine * data.rotation_sine;
			let sine = solver_body.delta_rotation_sine * data.rotation_cosine + solver_body.delta_rotation_cosine * data.rotation_sine;
			let center_x = data.center_x + solver_body.delta_position_x;
			let center_y = data.center_y + solver_body.delta_position_y;
			place_body(data, center_x, center_y, cosine, sine);
			data.force_x = 0.0;
			data.force_y = 0.0;
			data.torque = 0.0;
			let speed = (data.linear_velocity_x * data.linear_velocity_x + data.linear_velocity_y * data.linear_velocity_y).sqrt();
			let maximum_velocity = speed + data.angular_velocity.abs() * data.maximum_extent;
			// 밀어내기로 움직인 것도 본다. (다른 구속이 계속 밀고 있을 수 있다)
			let delta_length = (solver_body.delta_position_x * solver_body.delta_position_x + solver_body.delta_position_y * solver_body.delta_position_y).sqrt();
			let turn = if solver_body.delta_rotation_cosine < 0.0 {
				1.0
			}
			else {
				solver_body.delta_rotation_sine.abs()
			};
			let maximum_delta = delta_length + turn * data.maximum_extent;
			let sleep_velocity = js_max(maximum_velocity, 0.5 * context.inverse_time_step * maximum_delta);
			if !self.enable_sleep || !data.enable_sleep || sleep_velocity > self.sleep_threshold {
				data.sleep_time = 0.0;
			}
			else {
				data.sleep_time += context.time_step;
			}
			if self.enable_continuous && data.body_type == BodyType2D::Dynamic && maximum_delta > 0.5 * data.core_radius {
				self.fast_body_list.push(body_index);
				continue;
			}
			self.synchronize_body_shapes(body_index);
		}
		// 총알은 다른 몸이 모두 자리를 잡은 뒤에 본다.
		for is_bullet in [false, true] {
			for list_index in 0..self.fast_body_list.len() {
				let body_index = self.fast_body_list[list_index];
				if self.body_list[body_index].as_ref().expect("몸").is_bullet == is_bullet {
					self.solve_continuous(body_index, is_bullet);
				}
			}
		}
	}

	//==============================================================================
	/// 빠른 몸이 지나온 길에서 맞닿는 때를 찾아 거기에 세우기. (안에서 쓴다)
	//==============================================================================
	fn solve_continuous(&mut self, body_index: usize, is_bullet: bool) {
		let sweep = create_body_sweep(self.body_list[body_index].as_ref().expect("몸"));
		let mut fraction = 1.0;
		let shape_count = self.body_list[body_index].as_ref().expect("몸").shape_id_list.len();
		for list_index in 0..shape_count {
			let data = self.body_list[body_index].as_ref().expect("몸");
			let shape_index = data.shape_id_list[list_index].get_index();
			let moving_data = self.shape_list[shape_index].as_mut().expect("모양");
			// 처음 상자와 끝 상자를 함께 담은 상자.
			let start_aabb = moving_data.aabb;
			move_shape(moving_data, data.position_x, data.position_y, data.rotation_cosine, data.rotation_sine);
			if moving_data.is_sensor {
				continue;
			}
			let shape_data = self.shape_list[shape_index].as_ref().expect("모양");
			let swept_aabb = AABB2D::create(js_min(start_aabb.min_x, shape_data.aabb.min_x), js_min(start_aabb.min_y, shape_data.aabb.min_y), js_max(start_aabb.max_x, shape_data.aabb.max_x), js_max(start_aabb.max_y, shape_data.aabb.max_y));
			let extent = compute_shape_extent(shape_data, data.local_center_x, data.local_center_y);
			let core_radius = compute_shape_core_radius(shape_data);
			let mut work = std::mem::replace(&mut self.query_work, QueryWork2D::new());
			let world = &*self;
			world.tree.query(&swept_aabb, u32::MAX, |proxy_id| {
				let other_index = *world.tree.get_user_data(proxy_id).expect("모양 번호");
				let other_data = world.shape_list[other_index].as_ref().expect("모양");
				let other_body = world.body_list[other_data.body_index].as_ref().expect("몸");
				if other_data.is_sensor || other_data.body_index == body_index {
					return true;
				}
				if other_body.body_type != BodyType2D::Static && (!is_bullet || other_body.is_bullet) {
					return true;
				}
				let should_collide = world.should_shapes_collide(shape_index, other_index);
				if !should_collide {
					return true;
				}
				let is_one_way = shape_data.is_one_way || other_data.is_one_way;
				if is_one_way && world.is_passing_one_way(shape_index, other_index) {
					return true;
				}
				let impact = compute_shape_impact(&other_data.world_shape, shape_data, &sweep, extent, core_radius, world.linear_slop, fraction, &mut work);
				if impact < fraction && (!is_one_way || is_one_way_blocked(other_data, shape_data, other_body, data, work.distance.normal_x, work.distance.normal_y)) {
					fraction = impact;
				}
				true
			});
			self.query_work = work;
		}
		if fraction < 1.0 {
			let rest = 1.0 - fraction;
			let data = self.body_list[body_index].as_mut().expect("몸");
			place_body(data, rest * sweep.start_x + fraction * sweep.end_x, rest * sweep.start_y + fraction * sweep.end_y, rest * sweep.start_cosine + fraction * sweep.end_cosine, rest * sweep.start_sine + fraction * sweep.end_sine);
		}
		self.synchronize_body_shapes(body_index);
	}

	//==============================================================================
	/// 두 모양이 한쪽만 막는 발판을 지나는 중인지. (안에서 쓴다)
	//==============================================================================
	fn is_passing_one_way(&self, shape_index_a: usize, shape_index_b: usize) -> bool {
		let key = shape_index_a.min(shape_index_b) as u64 * CONTACT_KEY_MULTIPLIER + shape_index_a.max(shape_index_b) as u64;
		self.contact_table.get(&key).is_some_and(|contact_index| self.contact_list[*contact_index].one_way_state == OneWayState2D::Passing)
	}

	//==============================================================================
	/// 잠자기. (섬의 모든 몸이 충분히 가만히 있었으면 섬째 재운다, 안에서 쓴다)
	//==============================================================================
	fn update_sleep(&mut self) {
		if !self.enable_sleep {
			return;
		}
		let body_count = self.body_list.len();
		let mut island_sleep_time_list = vec![f64::INFINITY; body_count];
		for body_index in 0..body_count {
			let sleep_time = match self.body_list[body_index].as_ref() {
				Some(data) if data.island_parent != NO_INDEX => data.sleep_time,
				_ => continue,
			};
			let root = find_island_root(&mut self.body_list, body_index);
			island_sleep_time_list[root] = js_min(island_sleep_time_list[root], sleep_time);
		}
		for body_index in 0..body_count {
			let is_awake_member = match self.body_list[body_index].as_ref() {
				Some(data) => data.island_parent != NO_INDEX && data.is_awake,
				None => false,
			};
			if !is_awake_member {
				continue;
			}
			let root = find_island_root(&mut self.body_list, body_index);
			if island_sleep_time_list[root] >= TIME_TO_SLEEP {
				let data = self.body_list[body_index].as_mut().expect("몸");
				data.is_awake = false;
				data.linear_velocity_x = 0.0;
				data.linear_velocity_y = 0.0;
				data.angular_velocity = 0.0;
			}
		}
	}

	//==============================================================================
	/// 모양이 질의 거르기를 지나는지.
	//==============================================================================
	fn is_query_passed(shape_data: &Shape2D, query_filter: &QueryFilter2D) -> bool {
		(shape_data.category_bits & query_filter.mask_bits) != 0 && (shape_data.mask_bits & query_filter.category_bits) != 0
	}

	//==============================================================================
	/// 광선 쏘기. (지나는 모양마다 callback, 센서는 맞지 않는다)
	/// - callback(shape_id, point, normal, fraction) 이 돌려주는 값: 0 이면 멈춘다, 음수면 그 모양을 무시한다,
	///   그 밖에는 그 몫으로 광선을 줄인다. 가장 가까운 것만 원하면 fraction 을, 모두 원하면 1 을 돌려준다.
	///
	/// # 인자
	/// - `origin`: 시작점.
	/// - `translation`: 끝점까지의 이동.
	/// - `query_filter`: 질의 거르기.
	/// - `callback`: (shape_id, point, normal, fraction) -> 새 몫.
	//==============================================================================
	pub fn cast_ray(&mut self, origin: Vector2, translation: Vector2, query_filter: &QueryFilter2D, mut callback: impl FnMut(ShapeId2D, Vector2, Vector2, f64) -> f64) {
		if !is_usable_vector_2d(origin) || !is_usable_vector_2d(translation) {
			return;
		}
		self.synchronize_transform_changes();
		let tree = &self.tree;
		let shape_list = &self.shape_list;
		let work = &mut self.query_work;
		tree.ray_cast(origin.x, origin.y, translation.x, translation.y, u32::MAX, |proxy_id, maximum_fraction| {
			let shape_index = *tree.get_user_data(proxy_id).expect("모양 번호");
			let shape_data = shape_list[shape_index].as_ref().expect("모양");
			let is_passed = PhysicsWorld2D::is_query_passed(shape_data, query_filter);
			if shape_data.is_sensor || !is_passed {
				return -1.0;
			}
			let is_hit = ray_cast_shape(&shape_data.world_shape, origin.x, origin.y, translation.x, translation.y, maximum_fraction, work);
			if !is_hit {
				return -1.0;
			}
			callback(shape_data.id, Vector2::create(work.point_x, work.point_y), Vector2::create(work.normal_x, work.normal_y), work.fraction)
		});
	}

	//==============================================================================
	/// 가장 가까운 맞음 찾기.
	///
	/// # 인자
	/// - `origin`: 시작점.
	/// - `translation`: 끝점까지의 이동.
	/// - `query_filter`: 질의 거르기.
	///
	/// # 돌려줌
	/// 가장 가까운 맞음. (없으면 None)
	//==============================================================================
	pub fn cast_ray_closest(&mut self, origin: Vector2, translation: Vector2, query_filter: &QueryFilter2D) -> Option<RayResult2D> {
		let mut closest_result = None;
		self.cast_ray(origin, translation, query_filter, |shape_id, point, normal, fraction| {
			closest_result = Some(RayResult2D {
				shape_id,
				point,
				normal,
				fraction,
			});
			fraction
		});
		closest_result
	}

	//==============================================================================
	/// 광선이 지나는 모든 맞음 찾기. (모양마다 처음 맞은 하나, 가까운 것부터)
	///
	/// # 인자
	/// - `origin`: 시작점.
	/// - `translation`: 끝점까지의 이동.
	/// - `query_filter`: 질의 거르기.
	///
	/// # 돌려줌
	/// 맞음 목록.
	//==============================================================================
	pub fn cast_ray_all(&mut self, origin: Vector2, translation: Vector2, query_filter: &QueryFilter2D) -> Vec<RayResult2D> {
		let mut result_list = Vec::new();
		self.cast_ray(origin, translation, query_filter, |shape_id, point, normal, fraction| {
			result_list.push(RayResult2D { shape_id, point, normal, fraction });
			1.0
		});
		result_list.sort_by(|first, second| compare_hits(first.fraction, first.shape_id.get_index(), second.fraction, second.shape_id.get_index()));
		result_list
	}

	//==============================================================================
	/// 모양을 옮기며 맞닿는 모양 찾기. (돌지 않고 곧게, 센서는 맞지 않는다)
	/// - callback 이 돌려주는 값은 cast_ray 와 같다. 처음부터 겹친 모양은 몫 0 으로 맞는다.
	///
	/// # 인자
	/// - `geometry`: 옮길 모양. (position, angle 기준)
	/// - `position`: 옮길 모양의 처음 자리.
	/// - `angle`: 옮길 모양의 돌림. (라디안)
	/// - `translation`: 옮길 거리.
	/// - `query_filter`: 질의 거르기.
	/// - `callback`: (shape_id, point, normal, fraction) => number
	//==============================================================================
	pub fn cast_shape(&mut self, geometry: impl Into<ShapeGeometry2D>, position: Vector2, angle: f64, translation: Vector2, query_filter: &QueryFilter2D, mut callback: impl FnMut(ShapeId2D, Vector2, Vector2, f64) -> f64) {
		if !is_usable_vector_2d(translation) {
			return;
		}
		self.synchronize_transform_changes();
		let Some(query_data) = create_query_shape(&geometry.into(), position, angle) else {
			return;
		};
		let skin = 0.01 * self.linear_slop;
		let tree = &self.tree;
		let shape_list = &self.shape_list;
		let work = &mut self.query_work;
		tree.box_cast(&query_data.aabb, translation.x, translation.y, u32::MAX, |proxy_id, maximum_fraction| {
			let shape_index = *tree.get_user_data(proxy_id).expect("모양 번호");
			let shape_data = shape_list[shape_index].as_ref().expect("모양");
			let is_passed = PhysicsWorld2D::is_query_passed(shape_data, query_filter);
			if shape_data.is_sensor || !is_passed {
				return -1.0;
			}
			let is_hit = cast_shape_on_shape(&shape_data.world_shape, &query_data.world_shape, translation.x, translation.y, maximum_fraction, skin, false, work);
			if !is_hit {
				return -1.0;
			}
			callback(shape_data.id, Vector2::create(work.point_x, work.point_y), Vector2::create(work.normal_x, work.normal_y), work.fraction)
		});
	}

	//==============================================================================
	/// 모양을 옮겨 가장 먼저 맞닿는 것 찾기.
	///
	/// # 인자
	/// - `geometry`: 옮길 모양. (position, angle 기준)
	/// - `position`: 옮길 모양의 처음 자리.
	/// - `angle`: 옮길 모양의 돌림. (라디안)
	/// - `translation`: 옮길 거리.
	/// - `query_filter`: 질의 거르기.
	///
	/// # 돌려줌
	/// 가장 먼저 맞닿는 것. (없으면 None)
	//==============================================================================
	pub fn cast_shape_closest(&mut self, geometry: impl Into<ShapeGeometry2D>, position: Vector2, angle: f64, translation: Vector2, query_filter: &QueryFilter2D) -> Option<ShapeCastResult2D> {
		let mut closest_result = None;
		self.cast_shape(geometry, position, angle, translation, query_filter, |shape_id, point, normal, fraction| {
			closest_result = Some(ShapeCastResult2D { shape_id, point, normal, fraction });
			fraction
		});
		closest_result
	}

	//==============================================================================
	/// 모양을 옮기며 맞닿는 모든 것 찾기. (모양마다 처음 맞닿는 하나, 가까운 것부터)
	///
	/// # 인자
	/// - `geometry`: 옮길 모양. (position, angle 기준)
	/// - `position`: 옮길 모양의 처음 자리.
	/// - `angle`: 옮길 모양의 돌림. (라디안)
	/// - `translation`: 옮길 거리.
	/// - `query_filter`: 질의 거르기.
	///
	/// # 돌려줌
	/// 맞닿음 목록.
	//==============================================================================
	pub fn cast_shape_all(&mut self, geometry: impl Into<ShapeGeometry2D>, position: Vector2, angle: f64, translation: Vector2, query_filter: &QueryFilter2D) -> Vec<ShapeCastResult2D> {
		let mut result_list = Vec::new();
		self.cast_shape(geometry, position, angle, translation, query_filter, |shape_id, point, normal, fraction| {
			result_list.push(ShapeCastResult2D { shape_id, point, normal, fraction });
			1.0
		});
		result_list.sort_by(|first, second| compare_hits(first.fraction, first.shape_id.get_index(), second.fraction, second.shape_id.get_index()));
		result_list
	}

	//==============================================================================
	/// 상자와 겹치는 모양 찾기. (모양의 경계 상자로 본다, callback 이 false 면 멈춘다)
	///
	/// # 인자
	/// - `aabb`: 찾을 상자.
	/// - `query_filter`: 질의 거르기.
	/// - `callback`: (shape_id) -> 이어 갈지.
	//==============================================================================
	pub fn overlap_aabb(&mut self, aabb: &AABB2D, query_filter: &QueryFilter2D, mut callback: impl FnMut(ShapeId2D) -> bool) {
		self.synchronize_transform_changes();
		let tree = &self.tree;
		let shape_list = &self.shape_list;
		tree.query(aabb, u32::MAX, |proxy_id| {
			let shape_index = *tree.get_user_data(proxy_id).expect("모양 번호");
			let shape_data = shape_list[shape_index].as_ref().expect("모양");
			let is_passed = PhysicsWorld2D::is_query_passed(shape_data, query_filter);
			if !is_passed || !shape_data.aabb.overlaps(aabb) {
				return true;
			}
			callback(shape_data.id)
		});
	}

	//==============================================================================
	/// 점을 담은 모양 찾기. (callback 이 false 면 멈춘다)
	///
	/// # 인자
	/// - `point`: 월드 점.
	/// - `query_filter`: 질의 거르기.
	/// - `callback`: (shape_id) -> 이어 갈지.
	//==============================================================================
	pub fn overlap_point(&mut self, point: Vector2, query_filter: &QueryFilter2D, mut callback: impl FnMut(ShapeId2D) -> bool) {
		if !is_usable_vector_2d(point) {
			return;
		}
		self.synchronize_transform_changes();
		let tree = &self.tree;
		let shape_list = &self.shape_list;
		let point_aabb = AABB2D::create(point.x, point.y, point.x, point.y);
		tree.query(&point_aabb, u32::MAX, |proxy_id| {
			let shape_index = *tree.get_user_data(proxy_id).expect("모양 번호");
			let shape_data = shape_list[shape_index].as_ref().expect("모양");
			if !PhysicsWorld2D::is_query_passed(shape_data, query_filter) {
				return true;
			}
			if !test_point_in_world_shape(&shape_data.world_shape, point.x, point.y) {
				return true;
			}
			callback(shape_data.id)
		});
	}

	//==============================================================================
	/// 모양과 겹치는 모양 찾기. (닿기만 한 것은 빼고 파고든 것만, callback 이 false 면 멈춘다)
	///
	/// # 인자
	/// - `geometry`: 질의 모양. (position, angle 기준)
	/// - `position`: 질의 모양의 자리.
	/// - `angle`: 질의 모양의 돌림. (라디안)
	/// - `query_filter`: 질의 거르기.
	/// - `callback`: (shape_id) -> 이어 갈지.
	//==============================================================================
	pub fn overlap_shape(&mut self, geometry: impl Into<ShapeGeometry2D>, position: Vector2, angle: f64, query_filter: &QueryFilter2D, mut callback: impl FnMut(ShapeId2D) -> bool) {
		self.synchronize_transform_changes();
		let Some(query_data) = create_query_shape(&geometry.into(), position, angle) else {
			return;
		};
		let tree = &self.tree;
		let shape_list = &self.shape_list;
		let work = &mut self.query_work;
		tree.query(&query_data.aabb, u32::MAX, |proxy_id| {
			let shape_index = *tree.get_user_data(proxy_id).expect("모양 번호");
			let shape_data = shape_list[shape_index].as_ref().expect("모양");
			if !PhysicsWorld2D::is_query_passed(shape_data, query_filter) {
				return true;
			}
			if !is_shape_overlapped(&shape_data.world_shape, &query_data.world_shape, work) {
				return true;
			}
			callback(shape_data.id)
		});
	}

	//==============================================================================
	/// 점에서 가장 가까운 모양과 그 위의 점 찾기. (센서는 보지 않는다)
	///
	/// # 인자
	/// - `point`: 월드 점.
	/// - `maximum_distance`: 찾을 거리. (0 이상)
	/// - `query_filter`: 질의 거르기.
	///
	/// # 돌려줌
	/// 가장 가까운 것. (없으면 None)
	//==============================================================================
	pub fn find_closest_point(&mut self, point: Vector2, maximum_distance: f64, query_filter: &QueryFilter2D) -> Option<ClosestPointResult2D> {
		if !is_usable_vector_2d(point) || maximum_distance.is_nan() {
			return None;
		}
		self.synchronize_transform_changes();
		self.query_point.vertex_x[0] = point.x;
		self.query_point.vertex_y[0] = point.y;
		let query_point = &self.query_point;
		let tree = &self.tree;
		let shape_list = &self.shape_list;
		let work = &mut self.query_work.distance;
		let reach = js_max(0.0, maximum_distance);
		let search_aabb = AABB2D::create(point.x - reach, point.y - reach, point.x + reach, point.y + reach);
		let mut best_distance = reach;
		let mut closest_result: Option<ClosestPointResult2D> = None;
		tree.query(&search_aabb, u32::MAX, |proxy_id| {
			let shape_index = *tree.get_user_data(proxy_id).expect("모양 번호");
			let shape_data = shape_list[shape_index].as_ref().expect("모양");
			let is_passed = PhysicsWorld2D::is_query_passed(shape_data, query_filter);
			if shape_data.is_sensor || !is_passed {
				return true;
			}
			let world_shape = &shape_data.world_shape;
			compute_distance(world_shape, query_point, 0.0, 0.0, work);
			let distance = js_max(0.0, work.distance - world_shape.radius);
			if distance > best_distance || (closest_result.is_some() && distance == best_distance) {
				return true;
			}
			best_distance = distance;
			let closest_point = if distance > 0.0 {
				Vector2::create(work.point_a_x + world_shape.radius * work.normal_x, work.point_a_y + world_shape.radius * work.normal_y)
			}
			else {
				point
			};
			closest_result = Some(ClosestPointResult2D {
				shape_id: shape_data.id,
				point: closest_point,
				distance,
			});
			true
		});
		closest_result
	}

	//==============================================================================
	/// 걸어 다니는 모양을 옮기며 처음 막는 모양 찾기. (캐릭터 컨트롤러가 쓴다, 센서와 그 몸은 뺀다)
	/// - 이미 닿았거나 겹친 모양은 더 파고들 때만 막는다. 한쪽만 막는 발판은 받치는 쪽에서 올 때만 막는다.
	///
	/// # 인자
	/// - `mover_data`: 옮길 볼록 모양. (자리까지 옮겨 둔 것)
	/// - `translation`: 이동.
	/// - `query_filter`: 질의 거르기.
	/// - `ignored_body_index`: 뺄 몸의 칸 번호. (없으면 -1)
	/// - `is_one_way_ignored`: 한쪽만 막는 모양을 지나갈지.
	//==============================================================================
	pub(crate) fn cast_mover(&mut self, mover_data: &Shape2D, translation: Vector2, query_filter: &QueryFilter2D, ignored_body_index: usize, is_one_way_ignored: bool) -> Option<MoverHit2D> {
		self.synchronize_transform_changes();
		let skin = 0.01 * self.linear_slop;
		let speculative_distance = self.speculative_distance;
		let body_list = &self.body_list;
		let tree = &self.tree;
		let shape_list = &self.shape_list;
		let work = &mut self.query_work;
		let mut closest_hit: Option<MoverHit2D> = None;
		tree.box_cast(&mover_data.aabb, translation.x, translation.y, u32::MAX, |proxy_id, maximum_fraction| {
			let shape_index = *tree.get_user_data(proxy_id).expect("모양 번호");
			let shape_data = shape_list[shape_index].as_ref().expect("모양");
			let is_passed = PhysicsWorld2D::is_query_passed(shape_data, query_filter);
			if shape_data.is_sensor || !is_passed || shape_data.body_index == ignored_body_index || (shape_data.is_one_way && is_one_way_ignored) {
				return -1.0;
			}
			if shape_data.is_one_way {
				// 이미 지나가는 중인 발판은 막지 않는다.
				let is_deep = compute_shape_penetration(&shape_data.world_shape, &mover_data.world_shape, work) && work.fraction > speculative_distance;
				if is_deep {
					return -1.0;
				}
			}
			let is_hit = cast_shape_on_shape(&shape_data.world_shape, &mover_data.world_shape, translation.x, translation.y, maximum_fraction, skin, true, work);
			if !is_hit || closest_hit.is_some_and(|hit| work.fraction >= hit.amount) {
				return -1.0;
			}
			if shape_data.is_one_way && !is_one_way_side(shape_data, body_list[shape_data.body_index].as_ref().expect("몸"), work.normal_x, work.normal_y) {
				return -1.0;
			}
			closest_hit = Some(MoverHit2D {
				shape_id: shape_data.id,
				amount: work.fraction,
				point: Vector2::create(work.point_x, work.point_y),
				normal: Vector2::create(work.normal_x, work.normal_y),
			});
			work.fraction
		});
		closest_hit
	}

	//==============================================================================
	/// 걸어 다니는 모양이 가장 깊이 겹친 모양 찾기. (캐릭터 컨트롤러가 쓴다, 센서와 그 몸은 뺀다)
	///
	/// # 인자
	/// - `mover_data`: 옮길 볼록 모양. (자리까지 옮겨 둔 것)
	/// - `query_filter`: 질의 거르기.
	/// - `ignored_body_index`: 뺄 몸의 칸 번호. (없으면 -1)
	/// - `is_one_way_ignored`: 한쪽만 막는 모양을 지나갈지.
	//==============================================================================
	pub(crate) fn find_mover_penetration(&mut self, mover_data: &Shape2D, query_filter: &QueryFilter2D, ignored_body_index: usize, is_one_way_ignored: bool) -> Option<MoverHit2D> {
		self.synchronize_transform_changes();
		let speculative_distance = self.speculative_distance;
		let body_list = &self.body_list;
		let tree = &self.tree;
		let shape_list = &self.shape_list;
		let work = &mut self.query_work;
		let mut deepest_hit: Option<MoverHit2D> = None;
		tree.query(&mover_data.aabb, u32::MAX, |proxy_id| {
			let shape_index = *tree.get_user_data(proxy_id).expect("모양 번호");
			let shape_data = shape_list[shape_index].as_ref().expect("모양");
			let is_passed = PhysicsWorld2D::is_query_passed(shape_data, query_filter);
			if shape_data.is_sensor || !is_passed || shape_data.body_index == ignored_body_index || (shape_data.is_one_way && is_one_way_ignored) {
				return true;
			}
			let is_penetrated = compute_shape_penetration(&shape_data.world_shape, &mover_data.world_shape, work);
			if !is_penetrated || deepest_hit.is_some_and(|hit| work.fraction <= hit.amount) {
				return true;
			}
			if shape_data.is_one_way && (work.fraction > speculative_distance || !is_one_way_side(shape_data, body_list[shape_data.body_index].as_ref().expect("몸"), work.normal_x, work.normal_y)) {
				return true;
			}
			deepest_hit = Some(MoverHit2D {
				shape_id: shape_data.id,
				amount: work.fraction,
				point: Vector2::create(work.point_x, work.point_y),
				normal: Vector2::create(work.normal_x, work.normal_y),
			});
			true
		});
		deepest_hit
	}

	//==============================================================================
	/// 모양 하나에만 광선을 쏘아 겉면의 법선 얻기. (캐릭터 컨트롤러가 모서리에 닿았을 때 쓴다)
	///
	/// # 인자
	/// - `shape_id`: 모양 아이디.
	/// - `origin`: 시작점.
	/// - `translation`: 이동.
	///
	/// # 돌려줌
	/// 법선. (맞지 않으면 None)
	//==============================================================================
	pub(crate) fn probe_shape_normal(&mut self, shape_id: ShapeId2D, origin: Vector2, translation: Vector2) -> Option<Vector2> {
		let shape_index = self.resolve_shape_index(shape_id)?;
		let shape_data = self.shape_list[shape_index].as_ref()?;
		let work = &mut self.query_work;
		let is_hit = ray_cast_shape(&shape_data.world_shape, origin.x, origin.y, translation.x, translation.y, 1.0, work);
		if !is_hit {
			return None;
		}
		Some(Vector2::create(work.normal_x, work.normal_y))
	}
}

//==============================================================================
/// 맞음 둘의 차례. (몫이 작은 것, 같으면 모양 번호가 작은 것 먼저, 안에서 쓴다)
//==============================================================================
fn compare_hits(fraction1: f64, index1: usize, fraction2: f64, index2: usize) -> Ordering {
	if fraction1 != fraction2 {
		return if fraction1 < fraction2 {
			Ordering::Less
		}
		else {
			Ordering::Greater
		};
	}
	index1.cmp(&index2)
}

//==============================================================================
/// 같은 자리의 점인지. (안에서 쓴다)
//==============================================================================
fn is_same_point(point1: Vector2, point2: Vector2) -> bool {
	point1.x == point2.x && point1.y == point2.y
}

//==============================================================================
/// 질의 모양 만들기. (잘못된 모양이면 None, 안에서 쓴다)
//==============================================================================
fn create_query_shape(geometry: &ShapeGeometry2D, position: Vector2, angle: f64) -> Option<Shape2D> {
	let mut query_data = Shape2D::new_empty();
	let is_valid = set_shape_geometry(&mut query_data, geometry);
	if !is_valid || !is_usable_vector_2d(position) || !is_usable_number(angle) {
		return None;
	}
	let rotation = PhysicsMath2D::compute_rotation(angle);
	move_shape(&mut query_data, position.x, position.y, rotation.cosine, rotation.sine);
	Some(query_data)
}

//==============================================================================
/// 몸의 지금 자리를 앞 자리로 적어 두기. (안에서 쓴다)
//==============================================================================
fn save_previous_transform(data: &mut Body2D) {
	data.previous_position_x = data.position_x;
	data.previous_position_y = data.position_y;
	data.previous_rotation_cosine = data.rotation_cosine;
	data.previous_rotation_sine = data.rotation_sine;
}

//==============================================================================
/// 질량 중심이 그 자리에 오게 몸을 돌려 놓기. (돌림의 길이는 1 로 맞춘다, 안에서 쓴다)
//==============================================================================
fn place_body(data: &mut Body2D, center_x: f64, center_y: f64, cosine: f64, sine: f64) {
	let magnitude = (cosine * cosine + sine * sine).sqrt();
	if magnitude > 0.0 {
		let inverse_magnitude = 1.0 / magnitude;
		data.rotation_cosine = cosine * inverse_magnitude;
		data.rotation_sine = sine * inverse_magnitude;
	}
	data.center_x = center_x;
	data.center_y = center_y;
	data.position_x = center_x - (data.rotation_cosine * data.local_center_x - data.rotation_sine * data.local_center_y);
	data.position_y = center_y - (data.rotation_sine * data.local_center_x + data.rotation_cosine * data.local_center_y);
}

//==============================================================================
/// 몸이 걸음 동안 지나온 길 적기. (안에서 쓴다)
//==============================================================================
fn create_body_sweep(data: &Body2D) -> BodySweep2D {
	let chord_x = data.rotation_cosine - data.previous_rotation_cosine;
	let chord_y = data.rotation_sine - data.previous_rotation_sine;
	let chord_squared = chord_x * chord_x + chord_y * chord_y;
	BodySweep2D {
		local_center_x: data.local_center_x,
		local_center_y: data.local_center_y,
		start_x: data.previous_rotation_cosine * data.local_center_x - data.previous_rotation_sine * data.local_center_y + data.previous_position_x,
		start_y: data.previous_rotation_sine * data.local_center_x + data.previous_rotation_cosine * data.local_center_y + data.previous_position_y,
		end_x: data.center_x,
		end_y: data.center_y,
		start_cosine: data.previous_rotation_cosine,
		start_sine: data.previous_rotation_sine,
		end_cosine: data.rotation_cosine,
		end_sine: data.rotation_sine,
		// 돌림을 곧게 섞을 때 가장 빠른 각속도. (현의 길이 / 반각의 코사인)
		angle: chord_squared.sqrt() / js_max(0.25, js_max(0.0, 1.0 - 0.25 * chord_squared).sqrt()),
	}
}

//==============================================================================
/// 그 법선이 한쪽만 막는 발판이 받치는 쪽인지. (법선은 발판의 바깥쪽, 안에서 쓴다)
//==============================================================================
fn is_one_way_side(shape_data: &Shape2D, body_data: &Body2D, normal_x: f64, normal_y: f64) -> bool {
	let direction_x = body_data.rotation_cosine * shape_data.one_way_x - body_data.rotation_sine * shape_data.one_way_y;
	let direction_y = body_data.rotation_sine * shape_data.one_way_x + body_data.rotation_cosine * shape_data.one_way_y;
	direction_x * normal_x + direction_y * normal_y > ONE_WAY_ALIGNMENT
}

//==============================================================================
/// 한쪽만 막는 발판이 낀 짝이 막히는 쪽으로 닿았는지. (법선은 A 에서 B 로, 안에서 쓴다)
//==============================================================================
fn is_one_way_blocked(shape_a: &Shape2D, shape_b: &Shape2D, body_a: &Body2D, body_b: &Body2D, normal_x: f64, normal_y: f64) -> bool {
	let is_blocked_a = !shape_a.is_one_way || is_one_way_side(shape_a, body_a, normal_x, normal_y);
	let is_blocked_b = !shape_b.is_one_way || is_one_way_side(shape_b, body_b, -normal_x, -normal_y);
	is_blocked_a && is_blocked_b
}

//==============================================================================
/// 한쪽만 막는 발판이 이 짝을 막는지 정하고, 지나는 중이면 닿음점을 지우기. (안에서 쓴다)
/// - 닿기 시작할 때 받치는 쪽에서 왔으면 막고, 떨어질 때까지 그대로 둔다. 지나던 것도 받치는 쪽으로 다 빠져나오면 그때부터 막는다.
//==============================================================================
fn update_one_way(contact: &mut Contact2D, shape_a: &Shape2D, shape_b: &Shape2D, body_a: &Body2D, body_b: &Body2D, time_step: f64, tolerance: f64) {
	let manifold = &mut contact.manifold;
	if manifold.point_count == 0 {
		contact.one_way_state = OneWayState2D::None;
		return;
	}
	let normal_x = manifold.normal_x;
	let normal_y = manifold.normal_y;
	let mut deepest = manifold.points[0];
	if manifold.point_count > 1 && manifold.points[1].separation < deepest.separation {
		deepest = manifold.points[1];
	}
	let is_blocked = is_one_way_blocked(shape_a, shape_b, body_a, body_b, normal_x, normal_y);
	if !is_blocked {
		contact.one_way_state = OneWayState2D::Passing;
	}
	else if contact.one_way_state == OneWayState2D::None {
		// 앞 걸음에 받치는 쪽 바깥에 있었는지.
		let velocity_a_x = body_a.linear_velocity_x - body_a.angular_velocity * (deepest.point_y - body_a.center_y);
		let velocity_a_y = body_a.linear_velocity_y + body_a.angular_velocity * (deepest.point_x - body_a.center_x);
		let velocity_b_x = body_b.linear_velocity_x - body_b.angular_velocity * (deepest.point_y - body_b.center_y);
		let velocity_b_y = body_b.linear_velocity_y + body_b.angular_velocity * (deepest.point_x - body_b.center_x);
		let normal_velocity = normal_x * (velocity_b_x - velocity_a_x) + normal_y * (velocity_b_y - velocity_a_y);
		let is_outside = deepest.separation - normal_velocity * time_step >= -tolerance;
		contact.one_way_state = if is_outside {
			OneWayState2D::Solid
		}
		else {
			OneWayState2D::Passing
		};
	}
	else if deepest.separation >= 0.0 {
		contact.one_way_state = OneWayState2D::Solid;
	}
	if contact.one_way_state == OneWayState2D::Passing {
		manifold.point_count = 0;
	}
}

//==============================================================================
/// 하위 걸음 수를 1 부터 최대 수까지로 맞추기. (안에서 쓴다)
//==============================================================================
fn limit_sub_step_count(sub_step_count: u32) -> u32 {
	sub_step_count.clamp(1, MAXIMUM_SUB_STEP_COUNT)
}

//==============================================================================
/// 닿음이 끝난 사건 넣기. (센서면 센서 나감)
//==============================================================================
fn push_end_event(shape_list: &[Option<Shape2D>], contact: &Contact2D, contact_end_event_list: &mut Vec<ContactEvent2D>, sensor_end_event_list: &mut Vec<SensorEvent2D>) {
	let shape_a = shape_list[contact.shape_index_a].as_ref().expect("모양");
	let shape_b = shape_list[contact.shape_index_b].as_ref().expect("모양");
	if contact.is_sensor {
		let (sensor_shape, visitor_shape) = if shape_a.is_sensor {
			(shape_a, shape_b)
		}
		else {
			(shape_b, shape_a)
		};
		if visitor_shape.enable_sensor_events {
			sensor_end_event_list.push(SensorEvent2D {
				sensor_shape_id: sensor_shape.id,
				visitor_shape_id: visitor_shape.id,
			});
		}
		return;
	}
	if shape_a.enable_contact_events || shape_b.enable_contact_events {
		contact_end_event_list.push(ContactEvent2D {
			shape_id_a: shape_a.id,
			shape_id_b: shape_b.id,
		});
	}
}

//==============================================================================
/// 몸의 섬 부모. (없거나 정적이면 NO_INDEX)
//==============================================================================
fn island_parent_of(body_list: &[Option<Body2D>], body_index: usize) -> usize {
	body_list[body_index].as_ref().map(|body| body.island_parent).unwrap_or(NO_INDEX)
}

//==============================================================================
/// 섬의 뿌리 찾기. (경로 반 줄이기)
//==============================================================================
fn find_island_root(body_list: &mut [Option<Body2D>], body_index: usize) -> usize {
	let mut index = body_index;
	loop {
		let parent = island_parent_of(body_list, index);
		if parent == index {
			return index;
		}
		let grand_parent = island_parent_of(body_list, parent);
		body_list[index].as_mut().expect("몸").island_parent = grand_parent;
		index = grand_parent;
	}
}

//==============================================================================
/// 두 몸의 섬 잇기. (번호가 작은 뿌리 쪽으로)
//==============================================================================
fn link_islands(body_list: &mut [Option<Body2D>], body_index_a: usize, body_index_b: usize) {
	let root_a = find_island_root(body_list, body_index_a);
	let root_b = find_island_root(body_list, body_index_b);
	if root_a == root_b {
		return;
	}
	if root_a < root_b {
		body_list[root_b].as_mut().expect("몸").island_parent = root_a;
	}
	else {
		body_list[root_a].as_mut().expect("몸").island_parent = root_b;
	}
}

//==============================================================================
/// 속도 적분. (중력, 힘, 감쇠, 속력 한도, 동적 몸만)
//==============================================================================
fn integrate_velocities(body_list: &[Option<Body2D>], solver_body_list: &mut [SolverBody2D], context: &StepContext2D) {
	let sub_step_time = context.sub_step_time;
	let maximum_linear_speed = context.maximum_linear_speed;
	let maximum_angular_speed = context.maximum_angular_speed;
	for solver_body in solver_body_list.iter_mut() {
		let data = body_list[solver_body.body_index].as_ref().expect("몸");
		if data.body_type != BodyType2D::Dynamic {
			continue;
		}
		let linear_damping_factor = 1.0 / (1.0 + sub_step_time * data.linear_damping);
		let angular_damping_factor = 1.0 / (1.0 + sub_step_time * data.angular_damping);
		let linear_velocity_delta_x = sub_step_time * solver_body.inverse_mass_x * (data.force_x + data.mass * data.gravity_scale * context.gravity_x);
		let linear_velocity_delta_y = sub_step_time * solver_body.inverse_mass_y * (data.force_y + data.mass * data.gravity_scale * context.gravity_y);
		let angular_velocity_delta = sub_step_time * solver_body.inverse_inertia * data.torque;
		let mut velocity_x = linear_velocity_delta_x + linear_damping_factor * solver_body.linear_velocity_x;
		let mut velocity_y = linear_velocity_delta_y + linear_damping_factor * solver_body.linear_velocity_y;
		let mut angular_velocity = angular_velocity_delta + angular_damping_factor * solver_body.angular_velocity;
		let speed_squared = velocity_x * velocity_x + velocity_y * velocity_y;
		if speed_squared > maximum_linear_speed * maximum_linear_speed {
			let ratio = maximum_linear_speed / speed_squared.sqrt();
			velocity_x *= ratio;
			velocity_y *= ratio;
		}
		if angular_velocity * angular_velocity > maximum_angular_speed * maximum_angular_speed {
			angular_velocity = if angular_velocity > 0.0 {
				maximum_angular_speed
			}
			else {
				-maximum_angular_speed
			};
		}
		solver_body.linear_velocity_x = velocity_x;
		solver_body.linear_velocity_y = velocity_y;
		solver_body.angular_velocity = angular_velocity;
	}
}

impl Index<BodyId2D> for PhysicsWorld2D {
	type Output = Body2D;

	//==============================================================================
	/// 몸 찾기. (없는 아이디면 멈춘다)
	//==============================================================================
	fn index(&self, body_id: BodyId2D) -> &Body2D {
		self.get_body(body_id).expect("없는 몸 아이디")
	}
}

impl IndexMut<BodyId2D> for PhysicsWorld2D {
	//==============================================================================
	/// 몸 찾기. (변경용, 없는 아이디면 멈춘다)
	//==============================================================================
	fn index_mut(&mut self, body_id: BodyId2D) -> &mut Body2D {
		self.get_body_mut(body_id).expect("없는 몸 아이디")
	}
}

impl Index<ShapeId2D> for PhysicsWorld2D {
	type Output = Shape2D;

	//==============================================================================
	/// 모양 찾기. (없는 아이디면 멈춘다)
	//==============================================================================
	fn index(&self, shape_id: ShapeId2D) -> &Shape2D {
		self.get_shape(shape_id).expect("없는 모양 아이디")
	}
}

impl IndexMut<ShapeId2D> for PhysicsWorld2D {
	//==============================================================================
	/// 모양 찾기. (변경용, 없는 아이디면 멈춘다)
	//==============================================================================
	fn index_mut(&mut self, shape_id: ShapeId2D) -> &mut Shape2D {
		self.get_shape_mut(shape_id).expect("없는 모양 아이디")
	}
}

impl Index<JointId2D> for PhysicsWorld2D {
	type Output = Joint2D;

	//==============================================================================
	/// 이음매 찾기. (없는 아이디면 멈춘다)
	//==============================================================================
	fn index(&self, joint_id: JointId2D) -> &Joint2D {
		self.get_joint(joint_id).expect("없는 이음매 아이디")
	}
}

impl IndexMut<JointId2D> for PhysicsWorld2D {
	//==============================================================================
	/// 이음매 찾기. (변경용, 없는 아이디면 멈춘다)
	//==============================================================================
	fn index_mut(&mut self, joint_id: JointId2D) -> &mut Joint2D {
		self.get_joint_mut(joint_id).expect("없는 이음매 아이디")
	}
}
