//==============================================================================
//! 3D 물리 월드.
//! - 원본 src/physics3d/physicsworld3d.js 와 같은 API, 같은 셈이다.
//! - 강체(정적, 운동학, 동적), 모양(공, 캡슐, 상자, 볼록 다면체, 삼각형 메시, 높이판), 이음매(거리, 공, 경첩, 미닫이, 고정, 바퀴, 모터, 마우스)를 들고 걸음을 돌린다. 메시와 높이판은 동적 몸에 붙이지 못한다.
//!   기능은 유니티 Rigidbody 와 Collider, 언리얼 Chaos 강체, 고도 RigidBody3D 의 바닥을 기준으로 했다.
//! - 넓은 단계는 동적 AABB 나무(DynamicTree3D), 좁은 단계는 거리(GJK)와 분리축, 면 자르기, 풀이기는 2D 물리와 같은 부드러운 걸음이다.
//!   붙어 있는 몸끼리 섬으로 묶어 가만히 있으면 섬째 재운다. 빠른 몸은 정적 모양을 뚫지 않게 맞닿는 때를 찾아 멈춘다.
//! - 결정론: 셈은 모두 f64 이고 삼각 함수는 직접 짰다. 같은 차례로 만들고 같은 step 을 부르면 원본의 같은 월드와 결과가 비트까지 같다.
//! - step(time_step, sub_step_count) 는 그 시간만큼 한 걸음, advance(time_delta) 는 고정 걸음(FixedStepper)으로 쌓아 돌리고 그리기 보간 몫을 돌려준다.
//! - 사건(닿음 시작과 끝, 세게 부딪힘, 센서 들어옴과 나감)은 step 마다 새로 모이고 다음 step 까지 읽을 수 있다.
//! - 원본과 다른 점: 몸과 모양과 이음매는 get_body, get_body_mut 처럼 빌려 쓰고 world[body_id] 로도 읽는다. 질의(cast_ray 같은)는 순간 이동을 반영하느라 &mut self 다.
//==============================================================================
// 옮긴 원문: 걸음의 차례와 기본값은 Box2D 3 의 셈에서 옮김, MIT, THIRD_PARTY_LICENSES.md
use super::body3d::{apply_motion_locks, set_body_rotation, update_body_transform, Body3D, BodyDefinition3D, BodyType3D};
use super::geometry3d::{ShapeGeometry3D, ShapeType3D};
use super::joint3d::{compute_anchor_distance, compute_axis_translation, compute_hinge_angle, compute_steering_angle, compute_twist_angle, measure_joint, prepare_joint, solve_joint, BallJointDefinition3D, DistanceJointDefinition3D, HingeJointDefinition3D, Joint3D, JointType3D, MotorJointDefinition3D, MouseJointDefinition3D, SliderJointDefinition3D, WeldJointDefinition3D, WheelJointDefinition3D, JOINT_MODE_RELAX, JOINT_MODE_SOLVE, JOINT_MODE_WARM_START};
use super::narrowphase3d::{collide_convex_shapes, reduce_contact_points, CollisionWork3D, CONTACT_POINT_STRIDE};
use super::physicsid3d::{BodyId3D, JointId3D, ShapeId3D};
use super::physicsmath3d::{choose_number, choose_usable_number, invert_symmetric, is_usable_number, is_usable_rotation, is_usable_vector, write_rotation_matrix};
use super::query3d::{cast_shape_on_shape, compute_shape_impact, compute_shape_penetration, is_shape_overlapped, ray_cast_shape, BodySweep3D, QueryWork3D};
use super::shape3d::{compute_shape_core_radius, compute_shape_extent, compute_shape_mass, find_closest_point_on_shape, load_shape_triangle, move_shape, query_shape_triangles, set_shape_geometry, should_filters_collide, QueryFilter3D, Shape3D, ShapeDefinition3D};
use super::solver3d::{apply_manifold_restitution, integrate_body_position, integrate_body_velocity, load_solver_body, load_static_solver_body, order_contacts, prepare_manifold, solve_manifold, store_manifold_impulses, warm_start_manifold, Contact3D, Manifold3D, StepContext3D, BODY_ROTATION, BODY_STRIDE, MANIFOLD_STRIDE};
use super::trianglecollision3d::{append_to_cluster, collide_triangle, compact_cluster, get_cluster_base, TriangleWork3D};
use super::PhysicsUserData3D;
use crate::base::quaternion::Quaternion;
use crate::base::vector3::Vector3;
use crate::base::jsmath::{js_max, js_min};
use crate::physics3d::body3d::NO_INDEX;
use crate::base::softness::make_softness;
use crate::base::aabb3d::AABB3D;
use crate::base::dynamictree3d::DynamicTree3D;
use crate::misc::fixedstepper::FixedStepper;
use std::collections::HashMap;
use std::f64::consts::PI;
use std::ops::{Index, IndexMut};

/// 닿음 짝 열쇠의 위쪽 배수. (작은 모양 번호 x 이 값 + 큰 모양 번호)
const CONTACT_KEY_MULTIPLIER: u64 = 4294967296;
/// 한 하위 걸음에 도는 가장 큰 각도.
const MAXIMUM_ROTATION: f64 = 0.25 * PI;
/// 잠들기 전에 가만히 있어야 하는 시간. (초)
const TIME_TO_SLEEP: f64 = 0.5;
/// 앞 걸음의 매니폴드와 이어 보는 법선 기울기의 코사인.
const MATCH_ALIGNMENT: f64 = 0.9;
/// 두 몸이 이만큼(허용 오차에 대한 비) 넘게 움직이기 전에는 지난번에 고른 기준 면을 다시 쓴다.
const CACHE_MOTION: f64 = 0.5;
/// 순간 이동한 몸의 움직인 거리에 더하는 값. (고른 면을 다시 쓰지 않게)
const TELEPORT_MOTION: f64 = 1000.0;
/// 한 걸음을 나누는 하위 걸음의 최대 수. (이보다 많이 청하면 이 수로 나눈다)
const MAXIMUM_SUB_STEP_COUNT: u32 = 256;

//==============================================================================
/// 월드 정의. (PhysicsWorld3D 에 넘기는 값)
/// - length_units_per_meter 는 1 미터가 몇 길이 단위인지다. 허용 오차(0.005 m), 앞질러 보기 거리, 뚱뚱한 상자 여유, 잠들 속력 같은 안쪽 길이와 아래 기본값이 이 값에 맞춰진다.
/// - 3D 는 y 가 위라서 기본 중력은 (0, -10 x length_units_per_meter, 0) 이다.
///
/// # 예제
/// 1 미터가 1 인 월드 정의
/// ```rust
/// use vanilla::physics3d::WorldDefinition3D;
///
/// let world_definition = WorldDefinition3D::new(1.0);
/// assert_eq!(world_definition.gravity.y, -10.0);
/// assert_eq!(world_definition.contact_hertz, 30.0);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorldDefinition3D {
	/// 1 미터의 길이 단위 수.
	pub length_units_per_meter: f64,
	/// 중력 가속도. (길이 단위 / 초의 제곱)
	pub gravity: Vector3,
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

impl Default for WorldDefinition3D {
	//==============================================================================
	/// 기본값. (1 미터가 1 길이 단위)
	//==============================================================================
	fn default() -> WorldDefinition3D {
		WorldDefinition3D::new(1.0)
	}
}

impl WorldDefinition3D {
	//==============================================================================
	/// 생성. (2D 물리와 같은 기본값을 length_units_per_meter 에 맞춘다)
	///
	/// # 인자
	/// - `length_units_per_meter`: 1 미터의 길이 단위 수. (0 보다 커야 한다, 아니면 1)
	///
	/// # 돌려줌
	/// 새 정의.
	//==============================================================================
	pub fn new(length_units_per_meter: f64) -> WorldDefinition3D {
		let units_per_meter = if length_units_per_meter > 0.0 && is_usable_number(length_units_per_meter) {
			length_units_per_meter
		}
		else {
			1.0
		};
		WorldDefinition3D {
			length_units_per_meter: units_per_meter,
			gravity: Vector3::create(0.0, -10.0 * units_per_meter, 0.0),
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
/// use vanilla::Vector3;
/// use vanilla::physics3d::{BodyDefinition3D, BodyType3D, Box3D, PhysicsWorld3D, ShapeDefinition3D, Sphere3D, WorldDefinition3D};
///
/// let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
/// let ground_id = world.create_body(&BodyDefinition3D::new());
/// world.create_shape(ground_id, &ShapeDefinition3D::new(), Box3D::make_box(5.0, 0.5, 5.0));
/// let mut ball_definition = BodyDefinition3D::new();
/// ball_definition.body_type = BodyType3D::Dynamic;
/// ball_definition.position = Vector3::create(0.0, 1.0, 0.0);
/// let ball_id = world.create_body(&ball_definition);
/// world.create_shape(ball_id, &ShapeDefinition3D::new(), Sphere3D::create(Vector3::zero(), 0.25));
/// let mut begin_count = 0;
/// for _ in 0..60 {
/// 	world.step(1.0 / 60.0, 4);
/// 	begin_count += world.get_contact_begin_events().len();
/// }
/// assert_eq!(begin_count, 1);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContactEvent3D {
	/// 첫 모양.
	pub shape_id_a: ShapeId3D,
	/// 둘째 모양.
	pub shape_id_b: ShapeId3D,
}

//==============================================================================
/// 세게 부딪힌 사건. (소리나 파편을 낼 때)
/// - ShapeDefinition3D::enable_hit_events 를 켠 모양이 WorldDefinition3D::hit_event_threshold 보다 빠르게 부딪힌 걸음에 난다.
///
/// # 예제
/// 맞은 속력 읽기
/// ```rust
/// use vanilla::Vector3;
/// use vanilla::physics3d::{ContactHitEvent3D, ShapeId3D};
///
/// let hit_event = ContactHitEvent3D {
/// 	shape_id_a: ShapeId3D::new(0, 0),
/// 	shape_id_b: ShapeId3D::new(1, 0),
/// 	point: Vector3::zero(),
/// 	normal: Vector3::create(0.0, 1.0, 0.0),
/// 	approach_speed: 4.5,
/// 	impulse: 9.0,
/// };
/// assert_eq!(hit_event.approach_speed, 4.5);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContactHitEvent3D {
	/// 첫 모양.
	pub shape_id_a: ShapeId3D,
	/// 둘째 모양.
	pub shape_id_b: ShapeId3D,
	/// 부딪힌 자리. (월드, 접점들의 가운데)
	pub point: Vector3,
	/// 첫 모양에서 둘째 모양으로 가는 법선.
	pub normal: Vector3,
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
/// use vanilla::physics3d::{SensorEvent3D, ShapeId3D};
///
/// let sensor_event = SensorEvent3D {
/// 	sensor_shape_id: ShapeId3D::new(0, 0),
/// 	visitor_shape_id: ShapeId3D::new(1, 0),
/// };
/// assert_eq!(sensor_event.visitor_shape_id.get_index(), 1);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SensorEvent3D {
	/// 센서 모양.
	pub sensor_shape_id: ShapeId3D,
	/// 들어오거나 나간 모양.
	pub visitor_shape_id: ShapeId3D,
}

//==============================================================================
/// 광선 결과.
///
/// # 예제
/// 광선 결과 만들기
/// ```rust
/// use vanilla::Vector3;
/// use vanilla::physics3d::{RayResult3D, ShapeId3D};
///
/// let ray_result = RayResult3D {
/// 	shape_id: ShapeId3D::new(0, 0),
/// 	point: Vector3::create(1.0, 2.0, 3.0),
/// 	normal: Vector3::create(0.0, 1.0, 0.0),
/// 	fraction: 0.5,
/// };
/// assert_eq!(ray_result.fraction, 0.5);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RayResult3D {
	/// 맞은 모양.
	pub shape_id: ShapeId3D,
	/// 맞은 점. (월드)
	pub point: Vector3,
	/// 맞은 겉면의 바깥쪽 법선.
	pub normal: Vector3,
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
/// use vanilla::Vector3;
/// use vanilla::physics3d::{ShapeCastResult3D, ShapeId3D};
///
/// let cast_result = ShapeCastResult3D {
/// 	shape_id: ShapeId3D::new(0, 0),
/// 	point: Vector3::create(1.0, 2.0, 3.0),
/// 	normal: Vector3::create(0.0, 1.0, 0.0),
/// 	fraction: 0.25,
/// };
/// assert_eq!(cast_result.fraction, 0.25);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShapeCastResult3D {
	/// 맞은 모양.
	pub shape_id: ShapeId3D,
	/// 맞닿은 점. (맞은 모양 위, 월드)
	pub point: Vector3,
	/// 맞은 겉면의 바깥쪽 법선.
	pub normal: Vector3,
	/// 옮긴 거리의 몫. (이 몫만큼 옮기면 맞닿는다)
	pub fraction: f64,
}

//==============================================================================
/// 가장 가까운 점 결과.
///
/// # 예제
/// 가장 가까운 점 결과 만들기
/// ```rust
/// use vanilla::Vector3;
/// use vanilla::physics3d::{ClosestPointResult3D, ShapeId3D};
///
/// let closest_result = ClosestPointResult3D {
/// 	shape_id: ShapeId3D::new(0, 0),
/// 	point: Vector3::create(1.0, 0.0, 0.0),
/// 	distance: 2.0,
/// };
/// assert_eq!(closest_result.distance, 2.0);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClosestPointResult3D {
	/// 가장 가까운 모양.
	pub shape_id: ShapeId3D,
	/// 그 모양에서 가장 가까운 점. (월드, 물은 점이 속에 들었으면 그 점)
	pub point: Vector3,
	/// 물은 점까지의 거리. (속에 들었으면 0)
	pub distance: f64,
}

//==============================================================================
/// 걸어 다니는 모양이 막힌 자리 하나. (안에서 쓴다, 캐릭터 컨트롤러)
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub(crate) struct MoverHit3D {
	pub(crate) shape_id: ShapeId3D,
	/// 쓸기면 몫, 겹침이면 깊이.
	pub(crate) amount: f64,
	/// 모양 위의 점.
	pub(crate) point: Vector3,
	/// 모양의 바깥 방향.
	pub(crate) normal: Vector3,
}

//==============================================================================
/// 3D 물리 월드.
///
/// # 예제
/// 상자를 떨어뜨려 땅에 쌓기
/// ```rust
/// use vanilla::Vector3;
/// use vanilla::physics3d::{BodyDefinition3D, BodyType3D, Box3D, PhysicsWorld3D, ShapeDefinition3D, WorldDefinition3D};
///
/// let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
/// let mut ground_definition = BodyDefinition3D::new();
/// ground_definition.position = Vector3::create(0.0, -0.5, 0.0);
/// let ground_id = world.create_body(&ground_definition);
/// world.create_shape(ground_id, &ShapeDefinition3D::new(), Box3D::make_box(10.0, 0.5, 10.0));
/// let mut box_id_list = Vec::new();
/// for index in 0..3 {
/// 	let mut body_definition = BodyDefinition3D::new();
/// 	body_definition.body_type = BodyType3D::Dynamic;
/// 	body_definition.position = Vector3::create(0.0, 0.5 + index as f64 * 1.1, 0.0);
/// 	let body_id = world.create_body(&body_definition);
/// 	world.create_shape(body_id, &ShapeDefinition3D::new(), Box3D::make_box(0.5, 0.5, 0.5));
/// 	box_id_list.push(body_id);
/// }
/// for _ in 0..180 {
/// 	world.step(1.0 / 60.0, 4);
/// }
/// let top_body = &world[box_id_list[2]];
/// assert!((top_body.get_position().y - 2.5).abs() < 0.02);
/// assert!(!top_body.is_awake());
/// ```
//==============================================================================
pub struct PhysicsWorld3D {
	length_units_per_meter: f64,
	gravity_x: f64,
	gravity_y: f64,
	gravity_z: f64,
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
	linear_slop: f64,
	speculative_distance: f64,
	aabb_margin: f64,
	sleep_threshold: f64,
	pub(crate) body_list: Vec<Option<Body3D>>,
	body_generation_list: Vec<u32>,
	body_free_list: Vec<usize>,
	pub(crate) shape_list: Vec<Option<Shape3D>>,
	shape_generation_list: Vec<u32>,
	shape_free_list: Vec<usize>,
	pub(crate) joint_list: Vec<Option<Joint3D>>,
	joint_generation_list: Vec<u32>,
	joint_free_list: Vec<usize>,
	pub(crate) contact_list: Vec<Contact3D>,
	contact_free_list: Vec<usize>,
	contact_table: HashMap<u64, usize>,
	tree: DynamicTree3D<usize>,
	move_buffer: Vec<usize>,
	shape_moved_list: Vec<bool>,
	pair_key_list: Vec<u64>,
	// 걸음 동안 쓰는 자리. (걸음마다 새로 만들지 않는다)
	context: StepContext3D,
	collision_work: CollisionWork3D,
	triangle_work: TriangleWork3D,
	query_work: QueryWork3D,
	old_manifold_count: usize,
	old_manifolds: Vec<Manifold3D>,
	solver_body_index_list: Vec<usize>,
	solver_bodies: Vec<f64>,
	constraint_count: usize,
	constraints: Vec<f64>,
	/// 매니폴드마다 두 몸의 첫 칸.
	constraint_bodies: Vec<usize>,
	constraint_point_counts: Vec<usize>,
	/// 이번 걸음에 풀 닿음. (닿음 칸 차례)
	touching_contact_list: Vec<usize>,
	/// 이번 걸음에 풀 닿음. (푸는 차례)
	active_contact_list: Vec<usize>,
	/// 풀 닿음마다 두 몸의 풀이 칸.
	contact_pairs: Vec<(usize, usize)>,
	contact_order: Vec<usize>,
	/// 풀이 칸마다 안 움직이는 몸에서의 층.
	body_levels: Vec<usize>,
	level_starts: Vec<usize>,
	active_joint_list: Vec<usize>,
	fast_body_list: Vec<usize>,
	island_awake_list: Vec<bool>,
	island_sleep_time_list: Vec<f64>,
	contact_begin_event_list: Vec<ContactEvent3D>,
	contact_end_event_list: Vec<ContactEvent3D>,
	/// 다음 step 이 끝날 때 보일 닿기 끝 사건. (걸음 사이에 모양을 없애 끝난 것부터)
	pending_contact_end_event_list: Vec<ContactEvent3D>,
	contact_hit_event_list: Vec<ContactHitEvent3D>,
	sensor_begin_event_list: Vec<SensorEvent3D>,
	sensor_end_event_list: Vec<SensorEvent3D>,
	pending_sensor_end_event_list: Vec<SensorEvent3D>,
	fixed_stepper: FixedStepper,
	sub_step_count: u32,
	interpolation_alpha: f64,
}

impl PhysicsWorld3D {
	//==============================================================================
	/// 생성.
	///
	/// # 인자
	/// - `world_definition`: 월드 정의.
	///
	/// # 돌려줌
	/// 빈 월드.
	//==============================================================================
	pub fn new(world_definition: &WorldDefinition3D) -> PhysicsWorld3D {
		let units_per_meter = if world_definition.length_units_per_meter > 0.0 && is_usable_number(world_definition.length_units_per_meter) {
			world_definition.length_units_per_meter
		}
		else {
			1.0
		};
		let fallback = WorldDefinition3D::new(units_per_meter);
		let gravity = if is_usable_vector(world_definition.gravity) {
			world_definition.gravity
		}
		else {
			fallback.gravity
		};
		let linear_slop = 0.005 * units_per_meter;
		let mut solver_bodies = vec![0.0; BODY_STRIDE];
		load_static_solver_body(&mut solver_bodies);
		PhysicsWorld3D {
			length_units_per_meter: units_per_meter,
			gravity_x: gravity.x,
			gravity_y: gravity.y,
			gravity_z: gravity.z,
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
			tree: DynamicTree3D::new(),
			move_buffer: Vec::new(),
			shape_moved_list: Vec::new(),
			pair_key_list: Vec::new(),
			context: StepContext3D::new(),
			collision_work: CollisionWork3D::new(),
			triangle_work: TriangleWork3D::new(),
			query_work: QueryWork3D::new(),
			old_manifold_count: 0,
			old_manifolds: Vec::new(),
			solver_body_index_list: Vec::new(),
			solver_bodies,
			constraint_count: 0,
			constraints: Vec::new(),
			constraint_bodies: Vec::new(),
			constraint_point_counts: Vec::new(),
			touching_contact_list: Vec::new(),
			active_contact_list: Vec::new(),
			contact_pairs: Vec::new(),
			contact_order: Vec::new(),
			body_levels: Vec::new(),
			level_starts: Vec::new(),
			active_joint_list: Vec::new(),
			fast_body_list: Vec::new(),
			island_awake_list: Vec::new(),
			island_sleep_time_list: Vec::new(),
			contact_begin_event_list: Vec::new(),
			contact_end_event_list: Vec::new(),
			pending_contact_end_event_list: Vec::new(),
			contact_hit_event_list: Vec::new(),
			sensor_begin_event_list: Vec::new(),
			sensor_end_event_list: Vec::new(),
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
	pub fn set_gravity(&mut self, gravity: Vector3) {
		if !is_usable_vector(gravity) {
			return;
		}
		self.gravity_x = gravity.x;
		self.gravity_y = gravity.y;
		self.gravity_z = gravity.z;
	}

	//==============================================================================
	/// 중력 반환.
	///
	/// # 돌려줌
	/// 중력 가속도.
	//==============================================================================
	pub fn get_gravity(&self) -> Vector3 {
		Vector3::create(self.gravity_x, self.gravity_y, self.gravity_z)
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
				if body.body_type != BodyType3D::Static {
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
	/// 쓰면 true.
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
	pub fn get_broad_phase_tree(&self) -> &DynamicTree3D<usize> {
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
	pub fn create_body(&mut self, body_definition: &BodyDefinition3D) -> BodyId3D {
		let index = if let Some(free_index) = self.body_free_list.pop() {
			free_index
		}
		else {
			self.body_list.push(None);
			self.body_generation_list.push(0);
			self.body_list.len() - 1
		};
		let mut data = Body3D::new_empty();
		data.id = BodyId3D::new(index, self.body_generation_list[index]);
		data.body_type = body_definition.body_type;
		let position = choose_usable_vector(body_definition.position);
		data.position_x = position.x;
		data.position_y = position.y;
		data.position_z = position.z;
		set_body_rotation(&mut data, body_definition.rotation.x, body_definition.rotation.y, body_definition.rotation.z, body_definition.rotation.w);
		save_previous_transform(&mut data);
		update_body_transform(&mut data);
		data.motion_locks = body_definition.motion_locks & 63;
		if data.body_type != BodyType3D::Static {
			let linear_velocity = choose_usable_vector(body_definition.linear_velocity);
			let angular_velocity = choose_usable_vector(body_definition.angular_velocity);
			data.linear_velocity_x = linear_velocity.x;
			data.linear_velocity_y = linear_velocity.y;
			data.linear_velocity_z = linear_velocity.z;
			data.angular_velocity_x = angular_velocity.x;
			data.angular_velocity_y = angular_velocity.y;
			data.angular_velocity_z = angular_velocity.z;
			apply_motion_locks(&mut data);
		}
		data.linear_damping = js_max(0.0, choose_number(body_definition.linear_damping, 0.0));
		data.angular_damping = js_max(0.0, choose_number(body_definition.angular_damping, 0.0));
		data.gravity_scale = choose_usable_number(body_definition.gravity_scale, 1.0);
		data.enable_sleep = body_definition.enable_sleep;
		data.is_awake = data.body_type != BodyType3D::Static && body_definition.is_awake;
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
	pub fn destroy_body(&mut self, body_id: BodyId3D) {
		let Some(index) = self.resolve_body_index(body_id) else {
			return;
		};
		let (joint_index_list, shape_id_list) = {
			let data = self.body_list[index].as_ref().expect("몸");
			(data.joint_index_list.clone(), data.shape_id_list.clone())
		};
		for joint_index in joint_index_list {
			let joint_id = self.joint_list[joint_index].as_ref().expect("이음매").id;
			self.destroy_joint(joint_id);
		}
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
	/// - 삼각형 메시나 높이맵이 붙은 몸은 동적 몸이 되지 못한다. (create_shape 와 같은 한도)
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
	/// use vanilla::physics3d::{BodyDefinition3D, BodyType3D, Box3D, PhysicsWorld3D, ShapeDefinition3D, WorldDefinition3D};
	///
	/// let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
	/// let crate_id = world.create_body(&BodyDefinition3D::new());
	/// world.create_shape(crate_id, &ShapeDefinition3D::new(), Box3D::make_box(0.5, 0.5, 0.5));
	/// world.advance(0.5);
	/// assert_eq!(world[crate_id].get_position().y, 0.0);
	/// assert!(world.set_body_type(crate_id, BodyType3D::Dynamic));
	/// world.advance(0.5);
	/// assert!(world[crate_id].get_position().y < 0.0);
	/// ```
	//==============================================================================
	pub fn set_body_type(&mut self, body_id: BodyId3D, body_type: BodyType3D) -> bool {
		let Some(index) = self.resolve_body_index(body_id) else {
			return false;
		};
		let data = self.body_list[index].as_ref().expect("몸");
		if data.body_type == body_type {
			return true;
		}
		if body_type == BodyType3D::Dynamic && data.shape_id_list.iter().any(|shape_id| self.shape_list[shape_id.get_index()].as_ref().expect("모양").shape_type >= ShapeType3D::TriangleMesh) {
			return false;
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
		data.is_awake = body_type != BodyType3D::Static;
		data.sleep_time = 0.0;
		if body_type == BodyType3D::Static {
			data.linear_velocity_x = 0.0;
			data.linear_velocity_y = 0.0;
			data.linear_velocity_z = 0.0;
			data.angular_velocity_x = 0.0;
			data.angular_velocity_y = 0.0;
			data.angular_velocity_z = 0.0;
		}
		if body_type != BodyType3D::Dynamic {
			data.force_x = 0.0;
			data.force_y = 0.0;
			data.force_z = 0.0;
			data.torque_x = 0.0;
			data.torque_y = 0.0;
			data.torque_z = 0.0;
		}
		self.update_body_mass(index);
		apply_motion_locks(self.body_list[index].as_mut().expect("몸"));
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
	fn resolve_body_index(&self, body_id: BodyId3D) -> Option<usize> {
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
	pub fn get_body(&self, body_id: BodyId3D) -> Option<&Body3D> {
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
	pub fn get_body_mut(&mut self, body_id: BodyId3D) -> Option<&mut Body3D> {
		let index = self.resolve_body_index(body_id)?;
		self.body_list[index].as_mut()
	}

	//==============================================================================
	/// 살아 있는 몸 아이디 목록. (칸 차례)
	///
	/// # 돌려줌
	/// 몸 아이디 목록.
	//==============================================================================
	pub fn get_body_ids(&self) -> Vec<BodyId3D> {
		self.body_list.iter().flatten().map(|body| body.id).collect()
	}

	//==============================================================================
	/// 몸의 질량, 질량 중심, 관성 텐서 다시 셈.
	//==============================================================================
	fn update_body_mass(&mut self, body_index: usize) {
		let shape_list = &self.shape_list;
		let Some(data) = self.body_list[body_index].as_mut() else {
			return;
		};
		data.mass = 0.0;
		data.inverse_mass = 0.0;
		data.local_inertia = [0.0; 6];
		data.local_inverse_inertia = [0.0; 6];
		data.is_gyroscopic = false;
		data.maximum_extent = 0.0;
		data.core_radius = f64::MAX;
		let old_center_x = data.center_x;
		let old_center_y = data.center_y;
		let old_center_z = data.center_z;
		data.local_center_x = 0.0;
		data.local_center_y = 0.0;
		data.local_center_z = 0.0;
		if data.body_type == BodyType3D::Dynamic {
			let mut mass_list = Vec::new();
			let mut mass = 0.0;
			let mut center_x = 0.0;
			let mut center_y = 0.0;
			let mut center_z = 0.0;
			for shape_id in &data.shape_id_list {
				let shape_data = shape_list[shape_id.get_index()].as_ref().expect("모양");
				if shape_data.density == 0.0 {
					continue;
				}
				let mass_data = compute_shape_mass(shape_data);
				mass_list.push(mass_data);
				mass += mass_data[0];
				center_x += mass_data[0] * mass_data[1];
				center_y += mass_data[0] * mass_data[2];
				center_z += mass_data[0] * mass_data[3];
			}
			if mass > 0.0 {
				data.mass = mass;
				data.inverse_mass = 1.0 / mass;
				center_x *= data.inverse_mass;
				center_y *= data.inverse_mass;
				center_z *= data.inverse_mass;
				// 모양마다의 관성을 몸의 질량 중심으로 옮겨 더한다. (평행축)
				let inertia = &mut data.local_inertia;
				for mass_data in &mass_list {
					let offset_x = mass_data[1] - center_x;
					let offset_y = mass_data[2] - center_y;
					let offset_z = mass_data[3] - center_z;
					inertia[0] += mass_data[4] + mass_data[0] * (offset_y * offset_y + offset_z * offset_z);
					inertia[1] += mass_data[5] + mass_data[0] * (offset_x * offset_x + offset_z * offset_z);
					inertia[2] += mass_data[6] + mass_data[0] * (offset_x * offset_x + offset_y * offset_y);
					inertia[3] += mass_data[7] - mass_data[0] * offset_x * offset_y;
					inertia[4] += mass_data[8] - mass_data[0] * offset_x * offset_z;
					inertia[5] += mass_data[9] - mass_data[0] * offset_y * offset_z;
				}
				invert_symmetric(inertia, &mut data.local_inverse_inertia);
				let average = (inertia[0] + inertia[1] + inertia[2]) / 3.0;
				let mut difference = 0.0;
				for index in 0..6 {
					let value = if index < 3 {
						inertia[index] - average
					}
					else {
						inertia[index]
					};
					difference = js_max(difference, value.abs());
				}
				data.is_gyroscopic = difference > 0.000001 * average;
				data.local_center_x = center_x;
				data.local_center_y = center_y;
				data.local_center_z = center_z;
			}
			else {
				// 질량이 없는 동적 몸은 1 로 둔다. (떨어지기는 하되 돌지 않는다)
				data.mass = 1.0;
				data.inverse_mass = 1.0;
			}
		}
		update_body_transform(data);
		// 질량 중심이 옮겨졌으면 원점의 속도가 그대로이게 질량 중심 속도를 고친다.
		let shift_x = data.center_x - old_center_x;
		let shift_y = data.center_y - old_center_y;
		let shift_z = data.center_z - old_center_z;
		data.linear_velocity_x += data.angular_velocity_y * shift_z - data.angular_velocity_z * shift_y;
		data.linear_velocity_y += data.angular_velocity_z * shift_x - data.angular_velocity_x * shift_z;
		data.linear_velocity_z += data.angular_velocity_x * shift_y - data.angular_velocity_y * shift_x;
		for shape_index in 0..data.shape_id_list.len() {
			let shape_data = shape_list[data.shape_id_list[shape_index].get_index()].as_ref().expect("모양");
			data.maximum_extent = js_max(data.maximum_extent, compute_shape_extent(shape_data, data.local_center_x, data.local_center_y, data.local_center_z));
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
	/// - `geometry`: 모양. (몸 기준)
	///
	/// # 돌려줌
	/// 새 모양 아이디. (몸이 없거나, 모양이 잘못됐거나, 동적 몸에 메시나 높이판을 붙이면 None)
	//==============================================================================
	pub fn create_shape(&mut self, body_id: BodyId3D, shape_definition: &ShapeDefinition3D, geometry: impl Into<ShapeGeometry3D>) -> Option<ShapeId3D> {
		let body_index = self.resolve_body_index(body_id)?;
		let geometry = geometry.into();
		let mut data = Shape3D::new_empty();
		if !set_shape_geometry(&mut data, &geometry) {
			return None;
		}
		let body_data = self.body_list[body_index].as_mut().expect("몸");
		if body_data.body_type == BodyType3D::Dynamic && data.shape_type >= ShapeType3D::TriangleMesh {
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
		data.id = ShapeId3D::new(index, self.shape_generation_list[index]);
		data.body_id = body_data.id;
		data.body_index = body_index;
		data.density = js_max(0.0, choose_usable_number(shape_definition.density, 1.0));
		data.friction = js_max(0.0, choose_usable_number(shape_definition.friction, 0.6));
		data.restitution = js_max(0.0, choose_usable_number(shape_definition.restitution, 0.0));
		data.rolling_resistance = js_max(0.0, choose_usable_number(shape_definition.rolling_resistance, 0.0));
		data.category_bits = shape_definition.filter.category_bits;
		data.mask_bits = shape_definition.filter.mask_bits;
		data.group_index = shape_definition.filter.group_index;
		data.is_sensor = shape_definition.is_sensor;
		data.enable_sensor_events = shape_definition.enable_sensor_events;
		data.enable_contact_events = shape_definition.enable_contact_events;
		data.enable_hit_events = shape_definition.enable_hit_events;
		data.user_data = shape_definition.user_data.clone();
		let shape_id = data.id;
		body_data.shape_id_list.push(shape_id);

		move_shape(&mut data, body_data.position_x, body_data.position_y, body_data.position_z, &body_data.matrix);
		let margin = if body_data.body_type == BodyType3D::Static {
			0.0
		}
		else {
			self.aabb_margin
		};
		data.fat_aabb = expand_aabb(&data.aabb, margin);
		data.proxy_id = self.tree.create_proxy(&data.fat_aabb, u32::MAX, index);
		self.shape_list[index] = Some(data);
		self.shape_moved_list[index] = false;
		self.push_moved_shape(index);
		self.update_body_mass(body_index);
		Some(shape_id)
	}

	//==============================================================================
	/// 모양 없애기. (닿음을 지우고 몸의 질량을 다시 셈한다)
	///
	/// # 인자
	/// - `shape_id`: 없앨 모양.
	//==============================================================================
	pub fn destroy_shape(&mut self, shape_id: ShapeId3D) {
		self.destroy_shape_internal(shape_id, true);
	}

	//==============================================================================
	/// 모양 없애기. (update_mass 가 false 면 질량을 다시 셈하지 않는다)
	//==============================================================================
	fn destroy_shape_internal(&mut self, shape_id: ShapeId3D, update_mass: bool) {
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
	fn resolve_shape_index(&self, shape_id: ShapeId3D) -> Option<usize> {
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
	pub fn get_shape(&self, shape_id: ShapeId3D) -> Option<&Shape3D> {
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
	pub fn get_shape_mut(&mut self, shape_id: ShapeId3D) -> Option<&mut Shape3D> {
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
			if data.body_type != BodyType3D::Static {
				data.is_awake = true;
				data.sleep_time = 0.0;
			}
		}
	}

	//==============================================================================
	/// 이음매 만들기. (공통, 종류마다의 값은 fill 이 채운다)
	//==============================================================================
	fn create_joint_internal(&mut self, joint_type: JointType3D, body_ids: (Option<BodyId3D>, Option<BodyId3D>), anchors: (Vector3, Vector3), rotations: (Quaternion, Quaternion), collide_connected: bool, user_data: &PhysicsUserData3D, fill: impl FnOnce(&mut Joint3D)) -> Option<JointId3D> {
		let body_index_a = self.resolve_body_index(body_ids.0?)?;
		let body_index_b = self.resolve_body_index(body_ids.1?)?;
		if body_index_a == body_index_b || !is_usable_vector(anchors.0) || !is_usable_vector(anchors.1) || !is_usable_rotation(rotations.0) || !is_usable_rotation(rotations.1) {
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
		let mut data = Joint3D::new_empty();
		data.id = JointId3D::new(index, self.joint_generation_list[index]);
		data.joint_type = joint_type;
		data.body_index_a = body_index_a;
		data.body_index_b = body_index_b;
		data.body_id_a = self.body_list[body_index_a].as_ref().expect("몸").id;
		data.body_id_b = self.body_list[body_index_b].as_ref().expect("몸").id;
		data.local_anchor_ax = anchors.0.x;
		data.local_anchor_ay = anchors.0.y;
		data.local_anchor_az = anchors.0.z;
		data.local_anchor_bx = anchors.1.x;
		data.local_anchor_by = anchors.1.y;
		data.local_anchor_bz = anchors.1.z;
		data.local_rotation_ax = rotations.0.x;
		data.local_rotation_ay = rotations.0.y;
		data.local_rotation_az = rotations.0.z;
		data.local_rotation_aw = rotations.0.w;
		data.local_rotation_bx = rotations.1.x;
		data.local_rotation_by = rotations.1.y;
		data.local_rotation_bz = rotations.1.z;
		data.local_rotation_bw = rotations.1.w;
		data.collide_connected = collide_connected;
		data.user_data = user_data.clone();
		fill(&mut data);
		let joint_id = data.id;
		self.joint_list[index] = Some(data);
		self.body_list[body_index_a].as_mut().expect("몸").joint_index_list.push(index);
		self.body_list[body_index_b].as_mut().expect("몸").joint_index_list.push(index);

		// 서로 부딪히지 않는 이음매면 이미 있는 두 몸 사이 닿음을 지운다.
		if !collide_connected {
			for contact_index in 0..self.contact_list.len() {
				let contact = &self.contact_list[contact_index];
				let is_pair = (contact.body_index_a == body_index_a && contact.body_index_b == body_index_b) || (contact.body_index_a == body_index_b && contact.body_index_b == body_index_a);
				if contact.is_alive && is_pair {
					self.destroy_contact(contact_index);
				}
			}
		}
		self.wake_body_index(body_index_a);
		self.wake_body_index(body_index_b);
		Some(joint_id)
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
	pub fn create_distance_joint(&mut self, definition: &DistanceJointDefinition3D) -> Option<JointId3D> {
		let linear_slop = self.linear_slop;
		let rotations = (Quaternion::identity(), Quaternion::identity());
		self.create_joint_internal(JointType3D::Distance, (definition.body_id_a, definition.body_id_b), (definition.local_anchor_a, definition.local_anchor_b), rotations, definition.collide_connected, &definition.user_data, |data| {
			data.rest_length = js_max(linear_slop, choose_usable_number(definition.length, 1.0));
			data.min_length = js_max(0.0, js_min(choose_number(definition.min_length, 0.0), choose_number(definition.max_length, 0.0)));
			data.max_length = js_max(choose_number(definition.min_length, 0.0), choose_number(definition.max_length, 0.0));
			data.enable_spring = definition.enable_spring;
			data.hertz = js_max(0.0, choose_usable_number(definition.hertz, 0.0));
			data.damping_ratio = js_max(0.0, choose_usable_number(definition.damping_ratio, 0.0));
			data.enable_limit = definition.enable_limit;
		})
	}

	//==============================================================================
	/// 공 이음매 만들기.
	///
	/// # 인자
	/// - `definition`: 공 이음매 정의.
	///
	/// # 돌려줌
	/// 새 이음매 아이디. (몸이 없으면 None)
	//==============================================================================
	pub fn create_ball_joint(&mut self, definition: &BallJointDefinition3D) -> Option<JointId3D> {
		self.create_joint_internal(JointType3D::Ball, (definition.body_id_a, definition.body_id_b), (definition.local_anchor_a, definition.local_anchor_b), (definition.local_rotation_a, definition.local_rotation_b), definition.collide_connected, &definition.user_data, |data| {
			data.enable_cone_limit = definition.enable_cone_limit;
			data.cone_angle = js_max(0.0, choose_number(definition.cone_angle, 0.0));
			data.enable_limit = definition.enable_twist_limit;
			data.lower_limit = js_min(choose_number(definition.lower_twist_angle, 0.0), choose_number(definition.upper_twist_angle, 0.0));
			data.upper_limit = js_max(choose_number(definition.lower_twist_angle, 0.0), choose_number(definition.upper_twist_angle, 0.0));
		})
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
	pub fn create_hinge_joint(&mut self, definition: &HingeJointDefinition3D) -> Option<JointId3D> {
		self.create_joint_internal(JointType3D::Hinge, (definition.body_id_a, definition.body_id_b), (definition.local_anchor_a, definition.local_anchor_b), (definition.local_rotation_a, definition.local_rotation_b), definition.collide_connected, &definition.user_data, |data| {
			data.enable_spring = definition.enable_spring;
			data.hertz = js_max(0.0, choose_usable_number(definition.hertz, 0.0));
			data.damping_ratio = js_max(0.0, choose_usable_number(definition.damping_ratio, 0.0));
			data.spring_target = choose_usable_number(definition.target_angle, 0.0);
			data.enable_motor = definition.enable_motor;
			data.max_motor_torque = js_max(0.0, choose_number(definition.max_motor_torque, 0.0));
			data.motor_speed = choose_usable_number(definition.motor_speed, 0.0);
			data.enable_limit = definition.enable_limit;
			data.lower_limit = js_min(choose_number(definition.lower_angle, 0.0), choose_number(definition.upper_angle, 0.0));
			data.upper_limit = js_max(choose_number(definition.lower_angle, 0.0), choose_number(definition.upper_angle, 0.0));
		})
	}

	//==============================================================================
	/// 미닫이 이음매 만들기.
	///
	/// # 인자
	/// - `definition`: 미닫이 이음매 정의.
	///
	/// # 돌려줌
	/// 새 이음매 아이디. (몸이 없으면 None)
	//==============================================================================
	pub fn create_slider_joint(&mut self, definition: &SliderJointDefinition3D) -> Option<JointId3D> {
		self.create_joint_internal(JointType3D::Slider, (definition.body_id_a, definition.body_id_b), (definition.local_anchor_a, definition.local_anchor_b), (definition.local_rotation_a, definition.local_rotation_b), definition.collide_connected, &definition.user_data, |data| {
			data.enable_spring = definition.enable_spring;
			data.hertz = js_max(0.0, choose_usable_number(definition.hertz, 0.0));
			data.damping_ratio = js_max(0.0, choose_usable_number(definition.damping_ratio, 0.0));
			data.spring_target = choose_usable_number(definition.target_translation, 0.0);
			data.enable_motor = definition.enable_motor;
			data.max_motor_torque = js_max(0.0, choose_number(definition.max_motor_force, 0.0));
			data.motor_speed = choose_usable_number(definition.motor_speed, 0.0);
			data.enable_limit = definition.enable_limit;
			data.lower_limit = js_min(choose_number(definition.lower_translation, 0.0), choose_number(definition.upper_translation, 0.0));
			data.upper_limit = js_max(choose_number(definition.lower_translation, 0.0), choose_number(definition.upper_translation, 0.0));
		})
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
	pub fn create_weld_joint(&mut self, definition: &WeldJointDefinition3D) -> Option<JointId3D> {
		self.create_joint_internal(JointType3D::Weld, (definition.body_id_a, definition.body_id_b), (definition.local_anchor_a, definition.local_anchor_b), (definition.local_rotation_a, definition.local_rotation_b), definition.collide_connected, &definition.user_data, |data| {
			data.linear_hertz = js_max(0.0, choose_usable_number(definition.linear_hertz, 0.0));
			data.linear_damping_ratio = js_max(0.0, choose_usable_number(definition.linear_damping_ratio, 0.0));
			data.angular_hertz = js_max(0.0, choose_usable_number(definition.angular_hertz, 0.0));
			data.angular_damping_ratio = js_max(0.0, choose_usable_number(definition.angular_damping_ratio, 0.0));
		})
	}

	//==============================================================================
	/// 바퀴 이음매 만들기.
	///
	/// # 인자
	/// - `definition`: 바퀴 이음매 정의. (A 가 차체, B 가 바퀴)
	///
	/// # 돌려줌
	/// 새 이음매 아이디. (몸이 없으면 None)
	//==============================================================================
	pub fn create_wheel_joint(&mut self, definition: &WheelJointDefinition3D) -> Option<JointId3D> {
		self.create_joint_internal(JointType3D::Wheel, (definition.body_id_a, definition.body_id_b), (definition.local_anchor_a, definition.local_anchor_b), (definition.local_rotation_a, definition.local_rotation_b), definition.collide_connected, &definition.user_data, |data| {
			data.enable_spring = definition.enable_spring;
			data.hertz = js_max(0.0, choose_usable_number(definition.hertz, 0.0));
			data.damping_ratio = js_max(0.0, choose_usable_number(definition.damping_ratio, 0.0));
			data.enable_limit = definition.enable_limit;
			data.lower_limit = js_min(choose_number(definition.lower_translation, 0.0), choose_number(definition.upper_translation, 0.0));
			data.upper_limit = js_max(choose_number(definition.lower_translation, 0.0), choose_number(definition.upper_translation, 0.0));
			data.enable_motor = definition.enable_motor;
			data.max_motor_torque = js_max(0.0, choose_number(definition.max_motor_torque, 0.0));
			data.motor_speed = choose_usable_number(definition.motor_speed, 0.0);
			data.steering_angle = choose_usable_number(definition.steering_angle, 0.0);
			data.angular_hertz = js_max(0.0, choose_usable_number(definition.steering_hertz, 0.0));
			data.angular_damping_ratio = js_max(0.0, choose_usable_number(definition.steering_damping_ratio, 0.0));
		})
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
	pub fn create_motor_joint(&mut self, definition: &MotorJointDefinition3D) -> Option<JointId3D> {
		self.create_joint_internal(JointType3D::Motor, (definition.body_id_a, definition.body_id_b), (definition.local_anchor_a, definition.local_anchor_b), (definition.local_rotation_a, definition.local_rotation_b), definition.collide_connected, &definition.user_data, |data| {
			data.motor_velocity_x = choose_usable_number(definition.linear_velocity.x, 0.0);
			data.motor_velocity_y = choose_usable_number(definition.linear_velocity.y, 0.0);
			data.motor_velocity_z = choose_usable_number(definition.linear_velocity.z, 0.0);
			data.max_motor_force = js_max(0.0, choose_number(definition.max_motor_force, 0.0));
			data.motor_angular_velocity_x = choose_usable_number(definition.angular_velocity.x, 0.0);
			data.motor_angular_velocity_y = choose_usable_number(definition.angular_velocity.y, 0.0);
			data.motor_angular_velocity_z = choose_usable_number(definition.angular_velocity.z, 0.0);
			data.max_motor_torque = js_max(0.0, choose_number(definition.max_motor_torque, 0.0));
			data.linear_hertz = js_max(0.0, choose_usable_number(definition.linear_hertz, 0.0));
			data.linear_damping_ratio = js_max(0.0, choose_usable_number(definition.linear_damping_ratio, 0.0));
			data.max_spring_force = js_max(0.0, choose_number(definition.max_spring_force, 0.0));
			data.angular_hertz = js_max(0.0, choose_usable_number(definition.angular_hertz, 0.0));
			data.angular_damping_ratio = js_max(0.0, choose_usable_number(definition.angular_damping_ratio, 0.0));
			data.max_spring_torque = js_max(0.0, choose_number(definition.max_spring_torque, 0.0));
		})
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
	pub fn create_mouse_joint(&mut self, definition: &MouseJointDefinition3D) -> Option<JointId3D> {
		if !is_usable_vector(definition.target) {
			return None;
		}
		let rotations = (Quaternion::identity(), Quaternion::identity());
		self.create_joint_internal(JointType3D::Mouse, (definition.body_id_a, definition.body_id_b), (Vector3::zero(), definition.local_anchor_b), rotations, definition.collide_connected, &definition.user_data, |data| {
			data.target_x = definition.target.x;
			data.target_y = definition.target.y;
			data.target_z = definition.target.z;
			data.linear_hertz = js_max(0.0, choose_usable_number(definition.hertz, 0.0));
			data.linear_damping_ratio = js_max(0.0, choose_usable_number(definition.damping_ratio, 0.0));
			data.max_spring_force = js_max(0.0, choose_number(definition.max_force, 0.0));
		})
	}

	//==============================================================================
	/// 이음매 없애기. (두 몸을 깨우고, 서로 부딪히지 않던 이음매면 다시 짝을 찾는다)
	///
	/// # 인자
	/// - `joint_id`: 없앨 이음매.
	//==============================================================================
	pub fn destroy_joint(&mut self, joint_id: JointId3D) {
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
			body_data.joint_index_list.retain(|&joint_index| joint_index != index);
			if !collide_connected {
				let shape_index_list: Vec<usize> = body_data.shape_id_list.iter().map(|shape_id| shape_id.get_index()).collect();
				for shape_index in shape_index_list {
					self.push_moved_shape(shape_index);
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
	fn resolve_joint_index(&self, joint_id: JointId3D) -> Option<usize> {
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
	pub fn get_joint(&self, joint_id: JointId3D) -> Option<&Joint3D> {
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
	pub fn get_joint_mut(&mut self, joint_id: JointId3D) -> Option<&mut Joint3D> {
		let index = self.resolve_joint_index(joint_id)?;
		self.joint_list[index].as_mut()
	}

	//==============================================================================
	/// 살아 있는 이음매 아이디 목록. (칸 차례)
	///
	/// # 돌려줌
	/// 이음매 아이디 목록.
	//==============================================================================
	pub fn get_joint_ids(&self) -> Vec<JointId3D> {
		self.joint_list.iter().flatten().map(|joint| joint.id).collect()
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
	/// 이음매의 지금 각도 반환. (경첩은 도는 각도, 공은 비틀림, 바퀴는 꺾임)
	///
	/// # 인자
	/// - `joint_id`: 이음매 아이디.
	///
	/// # 돌려줌
	/// 각도. (라디안, 각도가 없는 이음매거나 없으면 0)
	//==============================================================================
	pub fn get_joint_angle(&self, joint_id: JointId3D) -> f64 {
		let Some((joint_type, work)) = self.measure_joint_internal(joint_id) else {
			return 0.0;
		};
		match joint_type {
			JointType3D::Hinge => compute_hinge_angle(&work),
			JointType3D::Ball => compute_twist_angle(&work),
			JointType3D::Wheel => compute_steering_angle(&work),
			_ => 0.0,
		}
	}

	//==============================================================================
	/// 이음매의 지금 자리 반환. (미닫이와 바퀴는 x 축 위 거리, 거리 이음매는 두 닻 사이 길이)
	///
	/// # 인자
	/// - `joint_id`: 이음매 아이디.
	///
	/// # 돌려줌
	/// 자리. (자리가 없는 이음매거나 없으면 0)
	//==============================================================================
	pub fn get_joint_translation(&self, joint_id: JointId3D) -> f64 {
		let Some((joint_type, work)) = self.measure_joint_internal(joint_id) else {
			return 0.0;
		};
		match joint_type {
			JointType3D::Slider | JointType3D::Wheel => compute_axis_translation(&work),
			JointType3D::Distance => compute_anchor_distance(&work),
			_ => 0.0,
		}
	}

	//==============================================================================
	/// 이음매의 틀을 두 몸의 지금 자리로 셈하기. (종류와 셈 자리, 없으면 None)
	//==============================================================================
	fn measure_joint_internal(&self, joint_id: JointId3D) -> Option<(JointType3D, [f64; 36])> {
		let mut data = self.get_joint(joint_id)?.clone();
		let body_a = self.body_list[data.body_index_a].as_ref().expect("몸");
		let body_b = self.body_list[data.body_index_b].as_ref().expect("몸");
		measure_joint(&mut data, body_a, body_b);
		Some((data.joint_type, data.work))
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
		self.body_list.iter().flatten().filter(|body| body.body_type != BodyType3D::Static && body.is_awake).count()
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
	pub fn get_contact_begin_events(&self) -> &[ContactEvent3D] {
		&self.contact_begin_event_list
	}

	//==============================================================================
	/// 지난 걸음의 닿기 끝 사건 목록. (걸음 사이에 모양을 없애 끝난 것은 그다음 걸음의 목록에 든다)
	///
	/// # 돌려줌
	/// 닿기 끝 사건.
	//==============================================================================
	pub fn get_contact_end_events(&self) -> &[ContactEvent3D] {
		&self.contact_end_event_list
	}

	//==============================================================================
	/// 지난 걸음의 센서 들어옴 사건 목록. (다음 step 이나 advance 까지 쓴다)
	///
	/// # 돌려줌
	/// 센서 들어옴 사건.
	//==============================================================================
	pub fn get_sensor_begin_events(&self) -> &[SensorEvent3D] {
		&self.sensor_begin_event_list
	}

	//==============================================================================
	/// 지난 걸음의 센서 나감 사건 목록. (걸음 사이에 센서나 모양을 없애 나간 것은 그다음 걸음의 목록에 든다)
	///
	/// # 돌려줌
	/// 센서 나감 사건.
	//==============================================================================
	pub fn get_sensor_end_events(&self) -> &[SensorEvent3D] {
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
		self.sub_step_count = sub_step_count.clamp(1, MAXIMUM_SUB_STEP_COUNT);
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
	/// 앞 걸음과 지금 걸음 사이 몫. (0 ~ 1, Body3D::get_interpolated_position 에 준다)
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
	/// 지난 걸음의 세게 부딪힌 사건 목록. (ShapeDefinition3D::enable_hit_events 를 켠 모양만, 다음 step 까지 쓴다)
	///
	/// # 돌려줌
	/// 세게 부딪힌 사건.
	//==============================================================================
	pub fn get_contact_hit_events(&self) -> &[ContactHitEvent3D] {
		&self.contact_hit_event_list
	}

	//==============================================================================
	/// 한 걸음. (짝 찾기, 접점, 섬과 깨우기, 풀이, 연속 충돌, 잠자기)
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
		self.apply_pending_changes();
		self.update_pairs();
		self.collide();
		// 끝 사건은 모두 여기까지에서 난다. (앞 걸음 뒤에 없앤 것, 거르기, 짝과 접점)
		self.contact_end_event_list = std::mem::take(&mut self.pending_contact_end_event_list);
		self.sensor_end_event_list = std::mem::take(&mut self.pending_sensor_end_event_list);
		if !(time_step > 0.0) || !is_usable_number(time_step) || !is_usable_number(1.0 / time_step) {
			return;
		}
		let step_count = sub_step_count.clamp(1, MAXIMUM_SUB_STEP_COUNT) as usize;
		let context = &mut self.context;
		context.time_step = time_step;
		context.inverse_time_step = 1.0 / time_step;
		context.sub_step_time = time_step / step_count as f64;
		context.inverse_sub_step_time = step_count as f64 * context.inverse_time_step;
		let contact_hertz = js_min(self.contact_hertz, 0.25 * context.inverse_sub_step_time);
		let joint_hertz = js_min(self.joint_hertz, 0.125 * context.inverse_sub_step_time);
		context.contact_softness = make_softness(contact_hertz, self.contact_damping_ratio, context.sub_step_time);
		context.static_softness = make_softness(2.0 * contact_hertz, self.contact_damping_ratio, context.sub_step_time);
		context.joint_softness = make_softness(joint_hertz, self.joint_damping_ratio, context.sub_step_time);
		context.restitution_threshold = self.restitution_threshold;
		context.maximum_bias_velocity = self.maximum_contact_push_speed;
		context.maximum_linear_speed = self.maximum_linear_speed;
		context.maximum_angular_speed = MAXIMUM_ROTATION * context.inverse_sub_step_time;
		context.gravity_x = self.gravity_x;
		context.gravity_y = self.gravity_y;
		context.gravity_z = self.gravity_z;
		self.build_islands();
		self.prepare_solver();
		self.solve_sub_steps(step_count);
		self.finish_solver();
		self.finalize_bodies();
		self.update_sleep();
	}

	//==============================================================================
	/// 걸음 사이에 바뀐 것 반영. (이음매 깨우기, 거르기, 순간 이동)
	//==============================================================================
	fn apply_pending_changes(&mut self) {
		for joint_index in 0..self.joint_list.len() {
			let (body_index_a, body_index_b) = match self.joint_list[joint_index].as_mut() {
				Some(joint_data) if joint_data.is_wake_requested => {
					joint_data.is_wake_requested = false;
					(joint_data.body_index_a, joint_data.body_index_b)
				}
				_ => continue,
			};
			self.wake_body_index(body_index_a);
			self.wake_body_index(body_index_b);
		}
		for shape_index in 0..self.shape_list.len() {
			match self.shape_list[shape_index].as_mut() {
				Some(shape_data) if shape_data.is_filter_dirty => {
					shape_data.is_filter_dirty = false;
				}
				_ => continue,
			}
			for contact_index in 0..self.contact_list.len() {
				let contact = &self.contact_list[contact_index];
				if contact.is_alive && (contact.shape_index_a == shape_index || contact.shape_index_b == shape_index) && !self.should_shapes_collide(contact.shape_index_a, contact.shape_index_b) {
					// 디디던 것이 막지 않게 되면 잠든 몸도 떨어져야 한다.
					let (body_index_a, body_index_b) = (contact.body_index_a, contact.body_index_b);
					self.wake_body_index(body_index_a);
					self.wake_body_index(body_index_b);
					self.destroy_contact(contact_index);
				}
			}
			self.push_moved_shape(shape_index);
		}
		self.synchronize_transform_changes();
	}

	//==============================================================================
	/// 순간 이동한 몸의 모양 상자와 나무 고치기. (닿아 있던 몸을 깨운다)
	//==============================================================================
	fn synchronize_transform_changes(&mut self) {
		let mut touch_table = self.collect_moved_touches();
		for body_index in 0..self.body_list.len() {
			match self.body_list[body_index].as_mut() {
				Some(data) if data.is_transform_dirty => {
					data.is_transform_dirty = false;
					data.motion += TELEPORT_MOTION * self.length_units_per_meter;
				}
				_ => continue,
			}
			self.synchronize_body_shapes(body_index, true);
			// 닿아 있던 몸은 디디던 것을 잃었을 수 있다.
			for (body_index_a, body_index_b) in touch_table.remove(&body_index).unwrap_or_default() {
				self.wake_body_index(body_index_a);
				self.wake_body_index(body_index_b);
			}
		}
	}

	//==============================================================================
	/// 순간 이동한 몸마다 닿아 있던 것 모으기. (옮긴 몸이 많아도 닿기는 한 번만 훑는다)
	///
	/// # 돌려줌
	/// 몸의 칸 번호 → 닿은 두 몸의 칸 번호들.
	//==============================================================================
	fn collect_moved_touches(&self) -> HashMap<usize, Vec<(usize, usize)>> {
		let mut touch_table: HashMap<usize, Vec<(usize, usize)>> = self.body_list.iter().enumerate().filter(|(_, data)| data.as_ref().is_some_and(|data| data.is_transform_dirty)).map(|(body_index, _)| (body_index, Vec::new())).collect();
		if touch_table.is_empty() {
			return touch_table;
		}
		for contact in self.contact_list.iter().filter(|contact| contact.is_alive && contact.is_touching && !contact.is_sensor) {
			for body_index in [contact.body_index_a, contact.body_index_b] {
				if let Some(touch_list) = touch_table.get_mut(&body_index) {
					touch_list.push((contact.body_index_a, contact.body_index_b));
				}
			}
		}
		touch_table
	}

	//==============================================================================
	/// 모양의 상자가 뚱뚱한 상자를 벗어났으면 나무에서 옮기기.
	//==============================================================================
	fn synchronize_proxy(&mut self, shape_index: usize, is_forced: bool) {
		let shape_data = self.shape_list[shape_index].as_mut().expect("모양");
		if shape_data.fat_aabb.contains(&shape_data.aabb) && !is_forced {
			return;
		}
		let body_data = self.body_list[shape_data.body_index].as_ref().expect("몸");
		let margin = if body_data.body_type == BodyType3D::Static {
			0.0
		}
		else {
			self.aabb_margin
		};
		shape_data.fat_aabb = expand_aabb(&shape_data.aabb, margin);
		self.tree.move_proxy(shape_data.proxy_id, &shape_data.fat_aabb);
		self.push_moved_shape(shape_index);
	}

	//==============================================================================
	/// 몸의 모든 모양을 지금 자리로 옮기기.
	//==============================================================================
	fn synchronize_body_shapes(&mut self, body_index: usize, is_forced: bool) {
		let shape_count = self.body_list[body_index].as_ref().expect("몸").shape_id_list.len();
		for list_index in 0..shape_count {
			let shape_index = {
				let data = self.body_list[body_index].as_ref().expect("몸");
				let shape_index = data.shape_id_list[list_index].get_index();
				move_shape(self.shape_list[shape_index].as_mut().expect("모양"), data.position_x, data.position_y, data.position_z, &data.matrix);
				shape_index
			};
			self.synchronize_proxy(shape_index, is_forced);
		}
	}

	//==============================================================================
	/// 두 모양이 닿음을 가질 수 있는지.
	//==============================================================================
	fn should_shapes_collide(&self, shape_index_a: usize, shape_index_b: usize) -> bool {
		let shape_a = self.shape_list[shape_index_a].as_ref().expect("모양");
		let shape_b = self.shape_list[shape_index_b].as_ref().expect("모양");
		let body_a = self.body_list[shape_a.body_index].as_ref().expect("몸");
		let body_b = self.body_list[shape_b.body_index].as_ref().expect("몸");
		should_pair_collide(shape_a, shape_b, body_a, body_b, &self.joint_list)
	}

	//==============================================================================
	/// 옮겨진 모양의 새 짝 찾기. (나무 질의, 열쇠 차례로 닿음을 만든다)
	//==============================================================================
	fn update_pairs(&mut self) {
		let mut key_list = std::mem::take(&mut self.pair_key_list);
		key_list.clear();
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
		for &key in &key_list {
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
		self.pair_key_list = key_list;
	}

	//==============================================================================
	/// 닿음 만들기. (종류 번호가 큰 모양이 늘 A 쪽)
	//==============================================================================
	fn create_contact(&mut self, shape_index1: usize, shape_index2: usize, key: u64) {
		let type1 = self.shape_list[shape_index1].as_ref().expect("모양").shape_type;
		let type2 = self.shape_list[shape_index2].as_ref().expect("모양").shape_type;
		let (shape_index_a, shape_index_b) = if type1 < type2 {
			(shape_index2, shape_index1)
		}
		else {
			(shape_index1, shape_index2)
		};
		let index = if let Some(free_index) = self.contact_free_list.pop() {
			free_index
		}
		else {
			self.contact_list.push(Contact3D::new());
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
		contact.manifold_count = 0;
		contact.constraint_start = NO_INDEX;
		contact.has_separating_axis = false;
		contact.cached_feature = 0;
		self.contact_table.insert(key, index);
	}

	//==============================================================================
	/// 닿음 지우기. (닿아 있었으면 끝 사건을 낸다)
	//==============================================================================
	fn destroy_contact(&mut self, contact_index: usize) {
		let contact = &mut self.contact_list[contact_index];
		if contact.is_touching {
			push_end_event(&self.shape_list, contact, &mut self.pending_contact_end_event_list, &mut self.pending_sensor_end_event_list);
		}
		self.contact_table.remove(&contact.key);
		contact.is_alive = false;
		contact.is_touching = false;
		contact.manifold_count = 0;
		self.contact_free_list.push(contact_index);
	}

	//==============================================================================
	/// 접점 고치기. (깨어 있는 몸이 낀 닿음만)
	//==============================================================================
	fn collide(&mut self) {
		for contact_index in 0..self.contact_list.len() {
			if !self.contact_list[contact_index].is_alive {
				continue;
			}
			let contact = &mut self.contact_list[contact_index];
			let shape_a = self.shape_list[contact.shape_index_a].as_ref().expect("모양");
			let shape_b = self.shape_list[contact.shape_index_b].as_ref().expect("모양");
			let body_a = self.body_list[contact.body_index_a].as_ref().expect("몸");
			let body_b = self.body_list[contact.body_index_b].as_ref().expect("몸");
			let is_active_a = body_a.body_type != BodyType3D::Static && body_a.is_awake;
			let is_active_b = body_b.body_type != BodyType3D::Static && body_b.is_awake;
			if !is_active_a && !is_active_b {
				continue;
			}
			if !shape_a.fat_aabb.overlaps(&shape_b.fat_aabb) {
				self.destroy_contact(contact_index);
				continue;
			}
			let was_touching = contact.is_touching;
			if contact.is_sensor {
				let aabb = &shape_b.aabb;
				let is_inside = is_shape_overlapped(shape_a, &shape_b.world_shape, aabb.min_x, aabb.min_y, aabb.min_z, aabb.max_x, aabb.max_y, aabb.max_z, &mut self.query_work);
				contact.is_touching = is_inside;
				if is_inside && !was_touching {
					let (sensor_shape, visitor_shape) = if shape_a.is_sensor {
						(shape_a, shape_b)
					}
					else {
						(shape_b, shape_a)
					};
					if visitor_shape.enable_sensor_events {
						self.sensor_begin_event_list.push(SensorEvent3D {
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

			// 앞 걸음의 매니폴드를 빼 두고 새로 짓는다.
			self.old_manifold_count = contact.manifold_count;
			std::mem::swap(&mut contact.manifolds, &mut self.old_manifolds);
			contact.manifold_count = 0;
			if shape_a.shape_type >= ShapeType3D::TriangleMesh {
				collide_triangles(contact, shape_a, shape_b, body_b, self.speculative_distance, self.linear_slop, &mut self.collision_work, &mut self.triangle_work);
			}
			else {
				let work = &mut self.collision_work;
				work.has_separating_axis = contact.has_separating_axis;
				work.separating_x = contact.separating_x;
				work.separating_y = contact.separating_y;
				work.separating_z = contact.separating_z;
				let motion = body_a.motion + body_b.motion;
				work.cached_feature = if motion - contact.cached_motion < CACHE_MOTION * self.linear_slop {
					contact.cached_feature
				}
				else {
					0
				};
				work.cached_face = contact.cached_face;
				work.is_feature_fresh = false;
				collide_convex_shapes(&shape_a.world_shape, &shape_b.world_shape, self.speculative_distance, self.linear_slop, work);
				if work.is_feature_fresh {
					contact.cached_feature = work.cached_feature;
					contact.cached_face = work.cached_face;
					contact.cached_motion = motion;
				}
				contact.has_separating_axis = work.has_separating_axis;
				contact.separating_x = work.separating_x;
				contact.separating_y = work.separating_y;
				contact.separating_z = work.separating_z;
				store_convex_manifold(contact, body_b, self.linear_slop, work);
			}
			for index in 0..contact.manifold_count {
				match_manifold(&mut contact.manifolds[index], &self.old_manifolds, self.old_manifold_count, 4.0 * self.speculative_distance * self.speculative_distance);
			}

			let is_touching = contact.manifold_count > 0;
			contact.is_touching = is_touching;
			if is_touching && !was_touching {
				if shape_a.enable_contact_events || shape_b.enable_contact_events {
					self.contact_begin_event_list.push(ContactEvent3D {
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
	/// 섬 짓기와 깨우기. (닿은 닿음과 이음매로 이은 정적 아닌 몸들, 깨어 있는 몸이 하나라도 있으면 모두 깨운다)
	//==============================================================================
	fn build_islands(&mut self) {
		let body_count = self.body_list.len();
		self.island_awake_list.clear();
		self.island_awake_list.resize(body_count, false);
		for body_index in 0..body_count {
			if let Some(data) = self.body_list[body_index].as_mut() {
				data.island_parent = if data.body_type == BodyType3D::Static {
					NO_INDEX
				}
				else {
					body_index
				};
			}
		}
		for contact in &self.contact_list {
			if !contact.is_alive || contact.is_sensor || !contact.is_touching {
				continue;
			}
			if island_parent_of(&self.body_list, contact.body_index_a) == NO_INDEX || island_parent_of(&self.body_list, contact.body_index_b) == NO_INDEX {
				continue;
			}
			link_islands(&mut self.body_list, contact.body_index_a, contact.body_index_b);
		}
		for joint_data in self.joint_list.iter().flatten() {
			if island_parent_of(&self.body_list, joint_data.body_index_a) == NO_INDEX || island_parent_of(&self.body_list, joint_data.body_index_b) == NO_INDEX {
				continue;
			}
			link_islands(&mut self.body_list, joint_data.body_index_a, joint_data.body_index_b);
		}
		for body_index in 0..body_count {
			let is_awake = matches!(self.body_list[body_index].as_ref(), Some(data) if data.island_parent != NO_INDEX && data.is_awake);
			if is_awake {
				let root = find_island_root(&mut self.body_list, body_index);
				self.island_awake_list[root] = true;
			}
		}
		for body_index in 0..body_count {
			let is_sleeping = matches!(self.body_list[body_index].as_ref(), Some(data) if data.island_parent != NO_INDEX && !data.is_awake);
			if is_sleeping {
				let root = find_island_root(&mut self.body_list, body_index);
				if self.island_awake_list[root] {
					let data = self.body_list[body_index].as_mut().expect("몸");
					data.is_awake = true;
					data.sleep_time = 0.0;
				}
			}
		}
	}

	//==============================================================================
	/// 풀이 배열 채우기. (깨어 있는 몸, 이음매, 닿은 매니폴드)
	//==============================================================================
	fn prepare_solver(&mut self) {
		self.solver_body_index_list.clear();
		for body_index in 0..self.body_list.len() {
			let Some(data) = self.body_list[body_index].as_mut() else {
				continue;
			};
			data.solver_index = NO_INDEX;
			if data.body_type != BodyType3D::Static && data.is_awake {
				data.solver_index = self.solver_body_index_list.len();
				self.solver_body_index_list.push(body_index);
			}
		}
		let solver_body_count = self.solver_body_index_list.len();
		if self.solver_bodies.len() < (solver_body_count + 1) * BODY_STRIDE {
			self.solver_bodies.resize((solver_body_count * 2 + 1) * BODY_STRIDE, 0.0);
		}
		for solver_index in 0..solver_body_count {
			let data = self.body_list[self.solver_body_index_list[solver_index]].as_ref().expect("몸");
			load_solver_body(&mut self.solver_bodies, (solver_index + 1) * BODY_STRIDE, data);
		}

		// 풀 이음매.
		self.active_joint_list.clear();
		for joint_index in 0..self.joint_list.len() {
			let Some(joint_data) = self.joint_list[joint_index].as_mut() else {
				continue;
			};
			let body_a = self.body_list[joint_data.body_index_a].as_ref().expect("몸");
			let body_b = self.body_list[joint_data.body_index_b].as_ref().expect("몸");
			if body_a.solver_index == NO_INDEX && body_b.solver_index == NO_INDEX {
				continue;
			}
			prepare_joint(joint_data, body_a, body_b, &self.context);
			self.active_joint_list.push(joint_index);
		}

		// 풀 닿음과 매니폴드 수.
		self.active_contact_list.clear();
		self.touching_contact_list.clear();
		self.contact_pairs.clear();
		let mut constraint_count = 0;
		for contact_index in 0..self.contact_list.len() {
			let contact = &mut self.contact_list[contact_index];
			contact.constraint_start = NO_INDEX;
			if !contact.is_alive || contact.is_sensor || !contact.is_touching {
				continue;
			}
			let body_a = self.body_list[contact.body_index_a].as_ref().expect("몸");
			let body_b = self.body_list[contact.body_index_b].as_ref().expect("몸");
			if body_a.solver_index == NO_INDEX && body_b.solver_index == NO_INDEX {
				continue;
			}
			self.touching_contact_list.push(contact_index);
			let level_index_a = if body_a.body_type == BodyType3D::Dynamic { body_a.solver_index.wrapping_add(1) } else { 0 };
			let level_index_b = if body_b.body_type == BodyType3D::Dynamic { body_b.solver_index.wrapping_add(1) } else { 0 };
			self.contact_pairs.push((level_index_a, level_index_b));
		}
		// 바닥에서 먼 닿음부터 푸는 차례로.
		order_contacts(&self.contact_pairs, &mut self.body_levels, self.solver_body_index_list.len() + 1, &mut self.level_starts, &mut self.contact_order);
		for &order_index in &self.contact_order {
			let contact_index = self.touching_contact_list[order_index];
			let contact = &mut self.contact_list[contact_index];
			contact.constraint_start = constraint_count;
			constraint_count += contact.manifold_count;
			self.active_contact_list.push(contact_index);
		}
		self.constraint_count = constraint_count;
		if self.constraint_point_counts.len() < constraint_count {
			self.constraints.resize(constraint_count * 2 * MANIFOLD_STRIDE, 0.0);
			self.constraint_bodies.resize(constraint_count * 4, 0);
			self.constraint_point_counts.resize(constraint_count * 2, 0);
		}
		for &contact_index in &self.active_contact_list {
			let contact = &self.contact_list[contact_index];
			let body_a = self.body_list[contact.body_index_a].as_ref().expect("몸");
			let body_b = self.body_list[contact.body_index_b].as_ref().expect("몸");
			let shape_a = self.shape_list[contact.shape_index_a].as_ref().expect("모양");
			let shape_b = self.shape_list[contact.shape_index_b].as_ref().expect("모양");
			let friction = (shape_a.friction * shape_b.friction).sqrt();
			let restitution = js_max(shape_a.restitution, shape_b.restitution);
			let rolling_resistance = calculate_rolling_resistance(shape_a, shape_b);
			let softness = if body_a.inverse_mass == 0.0 || body_b.inverse_mass == 0.0 {
				&self.context.static_softness
			}
			else {
				&self.context.contact_softness
			};
			// 정적 몸은 NO_INDEX 라 하나를 더하면 칸 0 이다.
			let offset_a = body_a.solver_index.wrapping_add(1) * BODY_STRIDE;
			let offset_b = body_b.solver_index.wrapping_add(1) * BODY_STRIDE;
			for index in 0..contact.manifold_count {
				let constraint = contact.constraint_start + index;
				let manifold = &contact.manifolds[index];
				self.constraint_bodies[constraint * 2] = offset_a;
				self.constraint_bodies[constraint * 2 + 1] = offset_b;
				self.constraint_point_counts[constraint] = manifold.point_count;
				prepare_manifold(&mut self.constraints, constraint * MANIFOLD_STRIDE, manifold, friction, restitution, rolling_resistance, softness, body_a, body_b, &self.solver_bodies, offset_a, offset_b);
			}
		}
	}

	//==============================================================================
	/// 하위 걸음 돌리기.
	//==============================================================================
	fn solve_sub_steps(&mut self, sub_step_count: usize) {
		let context = &self.context;
		let bodies = &mut self.solver_bodies[..];
		let constraints = &mut self.constraints[..];
		let constraint_bodies = &self.constraint_bodies[..];
		let point_counts = &self.constraint_point_counts[..];
		let constraint_count = self.constraint_count;
		let joint_list = &mut self.joint_list[..];
		let active_joint_list = &self.active_joint_list[..];
		let mut matrix = [0.0; 9];
		for _ in 0..sub_step_count {
			for (solver_index, &body_index) in self.solver_body_index_list.iter().enumerate() {
				let data = self.body_list[body_index].as_ref().expect("몸");
				if data.body_type == BodyType3D::Dynamic {
					integrate_body_velocity(bodies, (solver_index + 1) * BODY_STRIDE, data, context);
				}
			}
			solve_joints(joint_list, active_joint_list, bodies, context, JOINT_MODE_WARM_START);
			for constraint in 0..constraint_count {
				warm_start_manifold(constraints, constraint * MANIFOLD_STRIDE, point_counts[constraint], bodies, constraint_bodies[constraint * 2], constraint_bodies[constraint * 2 + 1]);
			}
			solve_joints(joint_list, active_joint_list, bodies, context, JOINT_MODE_SOLVE);
			for constraint in 0..constraint_count {
				solve_manifold(constraints, constraint * MANIFOLD_STRIDE, point_counts[constraint], bodies, constraint_bodies[constraint * 2], constraint_bodies[constraint * 2 + 1], context.inverse_sub_step_time, context.maximum_bias_velocity, true);
			}
			for (solver_index, &body_index) in self.solver_body_index_list.iter().enumerate() {
				let data = self.body_list[body_index].as_ref().expect("몸");
				integrate_body_position(bodies, (solver_index + 1) * BODY_STRIDE, data, context.sub_step_time, context.maximum_angular_speed, &mut matrix);
			}
			solve_joints(joint_list, active_joint_list, bodies, context, JOINT_MODE_RELAX);
			for constraint in 0..constraint_count {
				solve_manifold(constraints, constraint * MANIFOLD_STRIDE, point_counts[constraint], bodies, constraint_bodies[constraint * 2], constraint_bodies[constraint * 2 + 1], context.inverse_sub_step_time, context.maximum_bias_velocity, false);
			}
		}
		for constraint in 0..constraint_count {
			apply_manifold_restitution(constraints, constraint * MANIFOLD_STRIDE, point_counts[constraint], bodies, constraint_bodies[constraint * 2], constraint_bodies[constraint * 2 + 1], context.restitution_threshold);
		}
	}

	//==============================================================================
	/// 충격 되적기와 세게 부딪힌 사건.
	//==============================================================================
	fn finish_solver(&mut self) {
		for &contact_index in &self.active_contact_list {
			let contact = &mut self.contact_list[contact_index];
			let mut hardest = NO_INDEX;
			let mut hardest_speed = self.hit_event_threshold;
			for index in 0..contact.manifold_count {
				let manifold = &mut contact.manifolds[index];
				store_manifold_impulses(&self.constraints, (contact.constraint_start + index) * MANIFOLD_STRIDE, manifold);
				if manifold.approach_speed > hardest_speed {
					hardest_speed = manifold.approach_speed;
					hardest = index;
				}
			}
			if hardest == NO_INDEX {
				continue;
			}
			let shape_a = self.shape_list[contact.shape_index_a].as_ref().expect("모양");
			let shape_b = self.shape_list[contact.shape_index_b].as_ref().expect("모양");
			if !shape_a.enable_hit_events && !shape_b.enable_hit_events {
				continue;
			}
			let manifold = &contact.manifolds[hardest];
			let mut point_x = 0.0;
			let mut point_y = 0.0;
			let mut point_z = 0.0;
			for index in 0..manifold.point_count {
				point_x += manifold.points[index * 3];
				point_y += manifold.points[index * 3 + 1];
				point_z += manifold.points[index * 3 + 2];
			}
			let scale = 1.0 / manifold.point_count as f64;
			self.contact_hit_event_list.push(ContactHitEvent3D {
				shape_id_a: shape_a.id,
				shape_id_b: shape_b.id,
				point: Vector3::create(point_x * scale, point_y * scale, point_z * scale),
				normal: Vector3::create(manifold.normal_x, manifold.normal_y, manifold.normal_z),
				approach_speed: manifold.approach_speed,
				impulse: manifold.hit_impulse,
			});
		}
	}

	//==============================================================================
	/// 몸 마무리. (자리, 돌림, 연속 충돌, 상자, 잠들 시간)
	//==============================================================================
	fn finalize_bodies(&mut self) {
		let time_step = self.context.time_step;
		let inverse_time_step = self.context.inverse_time_step;
		let mut fast_body_list = std::mem::take(&mut self.fast_body_list);
		fast_body_list.clear();
		for solver_index in 0..self.solver_body_index_list.len() {
			let body_index = self.solver_body_index_list[solver_index];
			let data = self.body_list[body_index].as_mut().expect("몸");
			let offset = (solver_index + 1) * BODY_STRIDE;
			let solved = &self.solver_bodies[offset..offset + BODY_STRIDE];
			data.linear_velocity_x = solved[0];
			data.linear_velocity_y = solved[1];
			data.linear_velocity_z = solved[2];
			data.angular_velocity_x = solved[3];
			data.angular_velocity_y = solved[4];
			data.angular_velocity_z = solved[5];
			let delta_x = solved[6];
			let delta_y = solved[7];
			let delta_z = solved[8];
			let x = solved[BODY_ROTATION];
			let y = solved[BODY_ROTATION + 1];
			let z = solved[BODY_ROTATION + 2];
			let w = solved[BODY_ROTATION + 3];
			let center_x = data.center_x + delta_x;
			let center_y = data.center_y + delta_y;
			let center_z = data.center_z + delta_z;
			let rotation_x = w * data.rotation_x + x * data.rotation_w + y * data.rotation_z - z * data.rotation_y;
			let rotation_y = w * data.rotation_y - x * data.rotation_z + y * data.rotation_w + z * data.rotation_x;
			let rotation_z = w * data.rotation_z + x * data.rotation_y - y * data.rotation_x + z * data.rotation_w;
			let rotation_w = w * data.rotation_w - x * data.rotation_x - y * data.rotation_y - z * data.rotation_z;
			set_body_rotation(data, rotation_x, rotation_y, rotation_z, rotation_w);
			place_body_center(data, center_x, center_y, center_z);
			data.force_x = 0.0;
			data.force_y = 0.0;
			data.force_z = 0.0;
			data.torque_x = 0.0;
			data.torque_y = 0.0;
			data.torque_z = 0.0;

			let speed = (data.linear_velocity_x * data.linear_velocity_x + data.linear_velocity_y * data.linear_velocity_y + data.linear_velocity_z * data.linear_velocity_z).sqrt();
			let angular_speed = (data.angular_velocity_x * data.angular_velocity_x + data.angular_velocity_y * data.angular_velocity_y + data.angular_velocity_z * data.angular_velocity_z).sqrt();
			let maximum_velocity = speed + angular_speed * data.maximum_extent;
			let delta_length = (delta_x * delta_x + delta_y * delta_y + delta_z * delta_z).sqrt();
			let half_sine = (x * x + y * y + z * z).sqrt();
			let maximum_delta = delta_length + 2.0 * half_sine * data.maximum_extent;
			data.motion += maximum_delta;
			// 밀어내기로 움직인 것도 본다. (다른 구속이 계속 밀고 있을 수 있다)
			let sleep_velocity = js_max(maximum_velocity, 0.5 * inverse_time_step * maximum_delta);
			if !self.enable_sleep || !data.enable_sleep || sleep_velocity > self.sleep_threshold {
				data.sleep_time = 0.0;
			}
			else {
				data.sleep_time += time_step;
			}
			if self.enable_continuous && data.body_type == BodyType3D::Dynamic && maximum_delta > 0.5 * data.core_radius {
				fast_body_list.push(body_index);
				continue;
			}
			self.synchronize_body_shapes(body_index, false);
		}
		// 총알은 다른 몸이 모두 자리를 잡은 뒤에 본다.
		for &body_index in &fast_body_list {
			if !self.body_list[body_index].as_ref().expect("몸").is_bullet {
				self.solve_continuous(body_index, false);
			}
		}
		for &body_index in &fast_body_list {
			if self.body_list[body_index].as_ref().expect("몸").is_bullet {
				self.solve_continuous(body_index, true);
			}
		}
		self.fast_body_list = fast_body_list;
	}

	//==============================================================================
	/// 빠른 몸이 지나온 길에서 맞닿는 때를 찾아 거기에 세우기. (is_bullet 이면 움직이는 몸도 본다, 총알끼리는 보지 않는다)
	//==============================================================================
	fn solve_continuous(&mut self, body_index: usize, is_bullet: bool) {
		let mut sweep = BodySweep3D::default();
		let mut fraction = 1.0;
		{
			let data = self.body_list[body_index].as_ref().expect("몸");
			let mut matrix = [0.0; 9];
			write_rotation_matrix(data.previous_rotation_x, data.previous_rotation_y, data.previous_rotation_z, data.previous_rotation_w, &mut matrix, 0);
			write_body_sweep(&mut sweep, data, &matrix);
		}
		let shape_count = self.body_list[body_index].as_ref().expect("몸").shape_id_list.len();
		for list_index in 0..shape_count {
			let data = self.body_list[body_index].as_ref().expect("몸");
			let shape_index = data.shape_id_list[list_index].get_index();
			let shape_data = self.shape_list[shape_index].as_mut().expect("모양");
			// 처음 상자와 끝 상자를 함께 담은 상자.
			let start_aabb = shape_data.aabb;
			move_shape(shape_data, data.position_x, data.position_y, data.position_z, &data.matrix);
			if shape_data.is_sensor {
				continue;
			}
			let swept_aabb = AABB3D::combine(&start_aabb, &shape_data.aabb);
			let shape_list = &self.shape_list;
			let body_list = &self.body_list;
			let joint_list = &self.joint_list;
			let query_work = &mut self.query_work;
			let linear_slop = self.linear_slop;
			let shape_data = shape_list[shape_index].as_ref().expect("모양");
			let extent = compute_shape_extent(shape_data, data.local_center_x, data.local_center_y, data.local_center_z);
			let core_radius = compute_shape_core_radius(shape_data);
			let tree = &self.tree;
			tree.query(&swept_aabb, u32::MAX, |proxy_id| {
				let other_index = *tree.get_user_data(proxy_id).expect("모양 번호");
				let other_data = shape_list[other_index].as_ref().expect("모양");
				let other_body = body_list[other_data.body_index].as_ref().expect("몸");
				if other_data.is_sensor || other_data.body_index == body_index {
					return true;
				}
				if other_body.body_type != BodyType3D::Static && (!is_bullet || other_body.is_bullet) {
					return true;
				}
				if !should_pair_collide(shape_data, other_data, data, other_body, joint_list) {
					return true;
				}
				fraction = compute_shape_impact(other_data, &shape_data.world_shape, &sweep, extent, core_radius, linear_slop, fraction, swept_aabb.min_x, swept_aabb.min_y, swept_aabb.min_z, swept_aabb.max_x, swept_aabb.max_y, swept_aabb.max_z, query_work);
				true
			});
		}
		if fraction < 1.0 {
			place_swept_body(self.body_list[body_index].as_mut().expect("몸"), &sweep, fraction);
		}
		self.synchronize_body_shapes(body_index, false);
	}

	//==============================================================================
	/// 잠자기. (섬의 모든 몸이 충분히 가만히 있었으면 섬째 재운다)
	//==============================================================================
	fn update_sleep(&mut self) {
		if !self.enable_sleep {
			return;
		}
		let body_count = self.body_list.len();
		self.island_sleep_time_list.clear();
		self.island_sleep_time_list.resize(body_count, f64::MAX);
		for body_index in 0..body_count {
			let sleep_time = match self.body_list[body_index].as_ref() {
				Some(data) if data.island_parent != NO_INDEX => data.sleep_time,
				_ => continue,
			};
			let root = find_island_root(&mut self.body_list, body_index);
			self.island_sleep_time_list[root] = js_min(self.island_sleep_time_list[root], sleep_time);
		}
		for body_index in 0..body_count {
			let is_awake = matches!(self.body_list[body_index].as_ref(), Some(data) if data.island_parent != NO_INDEX && data.is_awake);
			if !is_awake {
				continue;
			}
			let root = find_island_root(&mut self.body_list, body_index);
			if self.island_sleep_time_list[root] >= TIME_TO_SLEEP {
				let data = self.body_list[body_index].as_mut().expect("몸");
				data.is_awake = false;
				data.linear_velocity_x = 0.0;
				data.linear_velocity_y = 0.0;
				data.linear_velocity_z = 0.0;
				data.angular_velocity_x = 0.0;
				data.angular_velocity_y = 0.0;
				data.angular_velocity_z = 0.0;
			}
		}
	}

	//==============================================================================
	/// 모양이 질의 거르기를 지나는지.
	//==============================================================================
	fn is_query_passed(shape_data: &Shape3D, query_filter: &QueryFilter3D) -> bool {
		shape_data.category_bits & query_filter.mask_bits != 0 && shape_data.mask_bits & query_filter.category_bits != 0
	}

	//==============================================================================
	/// 광선 쏘기. (지나는 모양마다 callback, 센서는 맞지 않는다, 모양 속에서 시작하면 그 모양은 맞지 않는다)
	/// - callback(shape_id, point, normal, fraction) 이 돌려주는 값: 0 이면 멈춘다, 음수면 그 모양을 무시한다,
	///   그 밖에는 그 몫으로 광선을 줄인다. 가장 가까운 것만 원하면 fraction 을, 모두 원하면 1 을 돌려준다.
	///
	/// # 인자
	/// - `origin`: 시작점.
	/// - `translation`: 끝점까지의 이동.
	/// - `query_filter`: 질의 거르기.
	/// - `callback`: (shape_id, point, normal, fraction) -> 새 몫.
	//==============================================================================
	pub fn cast_ray(&mut self, origin: Vector3, translation: Vector3, query_filter: &QueryFilter3D, mut callback: impl FnMut(ShapeId3D, Vector3, Vector3, f64) -> f64) {
		if !is_usable_vector(origin) || !is_usable_vector(translation) {
			return;
		}
		self.synchronize_transform_changes();
		let tree = &self.tree;
		let shape_list = &self.shape_list;
		let work = &mut self.query_work;
		tree.ray_cast(origin.x, origin.y, origin.z, translation.x, translation.y, translation.z, u32::MAX, |proxy_id, maximum_fraction| {
			let shape_index = *tree.get_user_data(proxy_id).expect("모양 번호");
			let shape_data = shape_list[shape_index].as_ref().expect("모양");
			if shape_data.is_sensor || !PhysicsWorld3D::is_query_passed(shape_data, query_filter) {
				return -1.0;
			}
			if !ray_cast_shape(shape_data, origin.x, origin.y, origin.z, translation.x, translation.y, translation.z, maximum_fraction, work) {
				return -1.0;
			}
			callback(shape_data.id, Vector3::create(work.point_x, work.point_y, work.point_z), Vector3::create(work.normal_x, work.normal_y, work.normal_z), work.fraction)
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
	pub fn cast_ray_closest(&mut self, origin: Vector3, translation: Vector3, query_filter: &QueryFilter3D) -> Option<RayResult3D> {
		let mut closest_result = None;
		self.cast_ray(origin, translation, query_filter, |shape_id, point, normal, fraction| {
			closest_result = Some(RayResult3D {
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
	pub fn cast_ray_all(&mut self, origin: Vector3, translation: Vector3, query_filter: &QueryFilter3D) -> Vec<RayResult3D> {
		let mut result_list = Vec::new();
		self.cast_ray(origin, translation, query_filter, |shape_id, point, normal, fraction| {
			result_list.push(RayResult3D {
				shape_id,
				point,
				normal,
				fraction,
			});
			1.0
		});
		result_list.sort_by(|first, second| compare_hits(first.fraction, first.shape_id, second.fraction, second.shape_id));
		result_list
	}

	//==============================================================================
	/// 모양을 옮기며 맞닿는 모양 찾기. (돌지 않고 곧게, 센서는 맞지 않는다)
	/// - callback 이 돌려주는 값은 cast_ray 와 같다. 처음부터 겹친 모양은 몫 0 으로 맞는다.
	///
	/// # 인자
	/// - `geometry`: 옮길 모양. (position, rotation 기준, 메시와 높이판은 안 된다)
	/// - `position`: 옮길 모양의 처음 자리.
	/// - `rotation`: 옮길 모양의 돌림. (단위 쿼터니언)
	/// - `translation`: 옮길 거리.
	/// - `query_filter`: 질의 거르기.
	/// - `callback`: (shape_id, point, normal, fraction) -> 새 몫.
	//==============================================================================
	pub fn cast_shape(&mut self, geometry: impl Into<ShapeGeometry3D>, position: Vector3, rotation: Quaternion, translation: Vector3, query_filter: &QueryFilter3D, mut callback: impl FnMut(ShapeId3D, Vector3, Vector3, f64) -> f64) {
		if !is_usable_vector(translation) {
			return;
		}
		self.synchronize_transform_changes();
		let Some(query_data) = create_query_shape(&geometry.into(), position, rotation) else {
			return;
		};
		let tree = &self.tree;
		let shape_list = &self.shape_list;
		let work = &mut self.query_work;
		let skin = 0.01 * self.linear_slop;
		tree.box_cast(&query_data.aabb, translation.x, translation.y, translation.z, u32::MAX, |proxy_id, maximum_fraction| {
			let shape_index = *tree.get_user_data(proxy_id).expect("모양 번호");
			let shape_data = shape_list[shape_index].as_ref().expect("모양");
			if shape_data.is_sensor || !PhysicsWorld3D::is_query_passed(shape_data, query_filter) {
				return -1.0;
			}
			if !cast_shape_on_shape(shape_data, &query_data.world_shape, translation.x, translation.y, translation.z, maximum_fraction, skin, false, work) {
				return -1.0;
			}
			callback(shape_data.id, Vector3::create(work.point_x, work.point_y, work.point_z), Vector3::create(work.normal_x, work.normal_y, work.normal_z), work.fraction)
		});
	}

	//==============================================================================
	/// 모양을 옮겨 가장 먼저 맞닿는 것 찾기.
	///
	/// # 인자
	/// - `geometry`: 옮길 모양.
	/// - `position`: 옮길 모양의 처음 자리.
	/// - `rotation`: 옮길 모양의 돌림.
	/// - `translation`: 옮길 거리.
	/// - `query_filter`: 질의 거르기.
	///
	/// # 돌려줌
	/// 가장 먼저 맞닿는 것. (없으면 None)
	//==============================================================================
	pub fn cast_shape_closest(&mut self, geometry: impl Into<ShapeGeometry3D>, position: Vector3, rotation: Quaternion, translation: Vector3, query_filter: &QueryFilter3D) -> Option<ShapeCastResult3D> {
		let mut closest_result = None;
		self.cast_shape(geometry, position, rotation, translation, query_filter, |shape_id, point, normal, fraction| {
			closest_result = Some(ShapeCastResult3D {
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
	/// 모양을 옮기며 맞닿는 모든 것 찾기. (모양마다 처음 맞닿는 하나, 가까운 것부터)
	///
	/// # 인자
	/// - `geometry`: 옮길 모양.
	/// - `position`: 옮길 모양의 처음 자리.
	/// - `rotation`: 옮길 모양의 돌림.
	/// - `translation`: 옮길 거리.
	/// - `query_filter`: 질의 거르기.
	///
	/// # 돌려줌
	/// 맞닿음 목록.
	//==============================================================================
	pub fn cast_shape_all(&mut self, geometry: impl Into<ShapeGeometry3D>, position: Vector3, rotation: Quaternion, translation: Vector3, query_filter: &QueryFilter3D) -> Vec<ShapeCastResult3D> {
		let mut result_list = Vec::new();
		self.cast_shape(geometry, position, rotation, translation, query_filter, |shape_id, point, normal, fraction| {
			result_list.push(ShapeCastResult3D {
				shape_id,
				point,
				normal,
				fraction,
			});
			1.0
		});
		result_list.sort_by(|first, second| compare_hits(first.fraction, first.shape_id, second.fraction, second.shape_id));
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
	pub fn overlap_aabb(&mut self, aabb: &AABB3D, query_filter: &QueryFilter3D, mut callback: impl FnMut(ShapeId3D) -> bool) {
		self.synchronize_transform_changes();
		let tree = &self.tree;
		let shape_list = &self.shape_list;
		tree.query(aabb, u32::MAX, |proxy_id| {
			let shape_index = *tree.get_user_data(proxy_id).expect("모양 번호");
			let shape_data = shape_list[shape_index].as_ref().expect("모양");
			if !PhysicsWorld3D::is_query_passed(shape_data, query_filter) || !shape_data.aabb.overlaps(aabb) {
				return true;
			}
			callback(shape_data.id)
		});
	}

	//==============================================================================
	/// 점을 담은 모양 찾기. (메시와 높이판은 속이 없어 찾지 않는다, callback 이 false 면 멈춘다)
	///
	/// # 인자
	/// - `point`: 월드 점.
	/// - `query_filter`: 질의 거르기.
	/// - `callback`: (shape_id) -> 이어 갈지.
	//==============================================================================
	pub fn overlap_point(&mut self, point: Vector3, query_filter: &QueryFilter3D, mut callback: impl FnMut(ShapeId3D) -> bool) {
		if !is_usable_vector(point) {
			return;
		}
		self.synchronize_transform_changes();
		let tree = &self.tree;
		let shape_list = &self.shape_list;
		let triangle_work = &mut self.triangle_work;
		let distance_work = &mut self.query_work.distance;
		let point_aabb = AABB3D::create(point.x, point.y, point.z, point.x, point.y, point.z);
		tree.query(&point_aabb, u32::MAX, |proxy_id| {
			let shape_index = *tree.get_user_data(proxy_id).expect("모양 번호");
			let shape_data = shape_list[shape_index].as_ref().expect("모양");
			if !PhysicsWorld3D::is_query_passed(shape_data, query_filter) || shape_data.shape_type >= ShapeType3D::TriangleMesh {
				return true;
			}
			if !find_closest_point_on_shape(shape_data, point.x, point.y, point.z, 0.0, triangle_work, distance_work) {
				return true;
			}
			callback(shape_data.id)
		});
	}

	//==============================================================================
	/// 모양과 겹치는 모양 찾기. (닿기만 한 것은 빼고 파고든 것만, callback 이 false 면 멈춘다)
	///
	/// # 인자
	/// - `geometry`: 질의 모양. (position, rotation 기준, 메시와 높이판은 안 된다)
	/// - `position`: 질의 모양의 자리.
	/// - `rotation`: 질의 모양의 돌림. (단위 쿼터니언)
	/// - `query_filter`: 질의 거르기.
	/// - `callback`: (shape_id) -> 이어 갈지.
	//==============================================================================
	pub fn overlap_shape(&mut self, geometry: impl Into<ShapeGeometry3D>, position: Vector3, rotation: Quaternion, query_filter: &QueryFilter3D, mut callback: impl FnMut(ShapeId3D) -> bool) {
		self.synchronize_transform_changes();
		let Some(query_data) = create_query_shape(&geometry.into(), position, rotation) else {
			return;
		};
		let aabb = &query_data.aabb;
		let tree = &self.tree;
		let shape_list = &self.shape_list;
		let work = &mut self.query_work;
		tree.query(aabb, u32::MAX, |proxy_id| {
			let shape_index = *tree.get_user_data(proxy_id).expect("모양 번호");
			let shape_data = shape_list[shape_index].as_ref().expect("모양");
			if !PhysicsWorld3D::is_query_passed(shape_data, query_filter) {
				return true;
			}
			if !is_shape_overlapped(shape_data, &query_data.world_shape, aabb.min_x, aabb.min_y, aabb.min_z, aabb.max_x, aabb.max_y, aabb.max_z, work) {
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
	pub fn find_closest_point(&mut self, point: Vector3, maximum_distance: f64, query_filter: &QueryFilter3D) -> Option<ClosestPointResult3D> {
		if !is_usable_vector(point) || maximum_distance.is_nan() {
			return None;
		}
		self.synchronize_transform_changes();
		let tree = &self.tree;
		let shape_list = &self.shape_list;
		let triangle_work = &mut self.triangle_work;
		let work = &mut self.query_work.distance;
		let reach = js_max(0.0, maximum_distance);
		let search_aabb = AABB3D::create(point.x - reach, point.y - reach, point.z - reach, point.x + reach, point.y + reach, point.z + reach);
		let mut best_distance = reach;
		let mut closest_result: Option<ClosestPointResult3D> = None;
		tree.query(&search_aabb, u32::MAX, |proxy_id| {
			let shape_index = *tree.get_user_data(proxy_id).expect("모양 번호");
			let shape_data = shape_list[shape_index].as_ref().expect("모양");
			if shape_data.is_sensor || !PhysicsWorld3D::is_query_passed(shape_data, query_filter) {
				return true;
			}
			let is_found = find_closest_point_on_shape(shape_data, point.x, point.y, point.z, best_distance, triangle_work, work);
			if is_found && (closest_result.is_none() || work.distance < best_distance) {
				best_distance = work.distance;
				closest_result = Some(ClosestPointResult3D {
					shape_id: shape_data.id,
					point: Vector3::create(work.point_ax, work.point_ay, work.point_az),
					distance: work.distance,
				});
			}
			true
		});
		closest_result
	}
	//==============================================================================
	/// 걸어 다니는 모양을 옮기며 처음 막는 모양 찾기. (캐릭터 컨트롤러가 쓴다, 센서와 그 몸은 뺀다)
	/// - 이미 닿았거나 겹친 모양은 더 파고들 때만 막는다.
	//==============================================================================
	pub(crate) fn cast_mover(&mut self, mover_data: &Shape3D, translation: Vector3, query_filter: &QueryFilter3D, ignored_body_index: usize) -> Option<MoverHit3D> {
		self.synchronize_transform_changes();
		let tree = &self.tree;
		let shape_list = &self.shape_list;
		let work = &mut self.query_work;
		let skin = 0.01 * self.linear_slop;
		let mut closest_hit: Option<MoverHit3D> = None;
		tree.box_cast(&mover_data.aabb, translation.x, translation.y, translation.z, u32::MAX, |proxy_id, maximum_fraction| {
			let shape_index = *tree.get_user_data(proxy_id).expect("모양 번호");
			let shape_data = shape_list[shape_index].as_ref().expect("모양");
			if shape_data.is_sensor || !PhysicsWorld3D::is_query_passed(shape_data, query_filter) || shape_data.body_index == ignored_body_index {
				return -1.0;
			}
			if !cast_shape_on_shape(shape_data, &mover_data.world_shape, translation.x, translation.y, translation.z, maximum_fraction, skin, true, work) {
				return -1.0;
			}
			if closest_hit.as_ref().is_some_and(|hit| work.fraction >= hit.amount) {
				return -1.0;
			}
			closest_hit = Some(MoverHit3D {
				shape_id: shape_data.id,
				amount: work.fraction,
				point: Vector3::create(work.point_x, work.point_y, work.point_z),
				normal: Vector3::create(work.normal_x, work.normal_y, work.normal_z),
			});
			work.fraction
		});
		closest_hit
	}

	//==============================================================================
	/// 걸어 다니는 모양이 가장 깊이 겹친 모양 찾기. (캐릭터 컨트롤러가 쓴다, 센서와 그 몸은 뺀다, 답의 amount 는 깊이다)
	//==============================================================================
	pub(crate) fn find_mover_penetration(&mut self, mover_data: &Shape3D, query_filter: &QueryFilter3D, ignored_body_index: usize) -> Option<MoverHit3D> {
		self.synchronize_transform_changes();
		let tree = &self.tree;
		let shape_list = &self.shape_list;
		let work = &mut self.query_work;
		let aabb = &mover_data.aabb;
		let mut deepest_hit: Option<MoverHit3D> = None;
		tree.query(aabb, u32::MAX, |proxy_id| {
			let shape_index = *tree.get_user_data(proxy_id).expect("모양 번호");
			let shape_data = shape_list[shape_index].as_ref().expect("모양");
			if shape_data.is_sensor || !PhysicsWorld3D::is_query_passed(shape_data, query_filter) || shape_data.body_index == ignored_body_index {
				return true;
			}
			let is_penetrated = compute_shape_penetration(shape_data, &mover_data.world_shape, aabb.min_x, aabb.min_y, aabb.min_z, aabb.max_x, aabb.max_y, aabb.max_z, work);
			if is_penetrated && !deepest_hit.as_ref().is_some_and(|hit| work.fraction <= hit.amount) {
				deepest_hit = Some(MoverHit3D {
					shape_id: shape_data.id,
					amount: work.fraction,
					point: Vector3::create(work.point_x, work.point_y, work.point_z),
					normal: Vector3::create(work.normal_x, work.normal_y, work.normal_z),
				});
			}
			true
		});
		deepest_hit
	}

	//==============================================================================
	/// 모양 하나에만 광선을 쏘아 겉면의 법선 얻기. (캐릭터 컨트롤러가 모서리에 닿았을 때 쓴다, 맞지 않으면 None)
	//==============================================================================
	pub(crate) fn probe_shape_normal(&mut self, shape_id: ShapeId3D, origin: Vector3, translation: Vector3) -> Option<Vector3> {
		let shape_index = self.resolve_shape_index(shape_id)?;
		let shape_data = self.shape_list[shape_index].as_ref()?;
		let work = &mut self.query_work;
		if !ray_cast_shape(shape_data, origin.x, origin.y, origin.z, translation.x, translation.y, translation.z, 1.0, work) {
			return None;
		}
		Some(Vector3::create(work.normal_x, work.normal_y, work.normal_z))
	}

}

//==============================================================================
/// 풀 이음매를 모두 한 번 풀기.
//==============================================================================
fn solve_joints(joint_list: &mut [Option<Joint3D>], active_joint_list: &[usize], bodies: &mut [f64], context: &StepContext3D, mode: u8) {
	for &joint_index in active_joint_list {
		solve_joint(joint_list[joint_index].as_mut().expect("이음매"), bodies, context, mode);
	}
}

//==============================================================================
/// 두 모양이 닿음을 가질 수 있는지. (몸 종류, 센서, 이음매, 거르기)
//==============================================================================
fn should_pair_collide(shape_a: &Shape3D, shape_b: &Shape3D, body_a: &Body3D, body_b: &Body3D, joint_list: &[Option<Joint3D>]) -> bool {
	if shape_a.body_index == shape_b.body_index {
		return false;
	}
	if shape_a.shape_type >= ShapeType3D::TriangleMesh && shape_b.shape_type >= ShapeType3D::TriangleMesh {
		return false;
	}
	if shape_a.is_sensor || shape_b.is_sensor {
		// 센서는 운동학 몸이 드나드는 것도 본다. (정적끼리만 보지 않는다)
		if body_a.body_type == BodyType3D::Static && body_b.body_type == BodyType3D::Static {
			return false;
		}
		if shape_a.is_sensor && shape_b.is_sensor {
			return false;
		}
		if (shape_a.is_sensor && !shape_b.enable_sensor_events) || (shape_b.is_sensor && !shape_a.enable_sensor_events) {
			return false;
		}
	}
	else if body_a.body_type != BodyType3D::Dynamic && body_b.body_type != BodyType3D::Dynamic {
		return false;
	}
	// 서로 부딪히지 않는 이음매로 이은 두 몸.
	for &joint_index in &body_a.joint_index_list {
		let joint_data = joint_list[joint_index].as_ref().expect("이음매");
		if !joint_data.collide_connected && (joint_data.body_index_a == shape_b.body_index || joint_data.body_index_b == shape_b.body_index) {
			return false;
		}
	}
	should_filters_collide(shape_a.category_bits, shape_a.mask_bits, shape_a.group_index, shape_b.category_bits, shape_b.mask_bits, shape_b.group_index)
}

//==============================================================================
/// 여유만큼 부풀린 상자.
//==============================================================================
fn expand_aabb(aabb: &AABB3D, margin: f64) -> AABB3D {
	AABB3D::create(aabb.min_x - margin, aabb.min_y - margin, aabb.min_z - margin, aabb.max_x + margin, aabb.max_y + margin, aabb.max_z + margin)
}

//==============================================================================
/// 맞음 둘의 차례. (몫이 작은 것, 같으면 모양 번호가 작은 것 먼저)
//==============================================================================
fn compare_hits(fraction1: f64, shape_id1: ShapeId3D, fraction2: f64, shape_id2: ShapeId3D) -> std::cmp::Ordering {
	if fraction1 != fraction2 {
		return fraction1.total_cmp(&fraction2);
	}
	shape_id1.get_index().cmp(&shape_id2.get_index())
}

//==============================================================================
/// 질의 모양 만들기. (볼록 모양만, 메시와 높이판이거나 잘못된 모양이면 None)
//==============================================================================
fn create_query_shape(geometry: &ShapeGeometry3D, position: Vector3, rotation: Quaternion) -> Option<Shape3D> {
	let mut query_data = Shape3D::new_empty();
	if !set_shape_geometry(&mut query_data, geometry) || !is_usable_vector(position) || !is_usable_rotation(rotation) || query_data.shape_type >= ShapeType3D::TriangleMesh {
		return None;
	}
	let mut matrix = [0.0; 9];
	write_rotation_matrix(rotation.x, rotation.y, rotation.z, rotation.w, &mut matrix, 0);
	move_shape(&mut query_data, position.x, position.y, position.z, &matrix);
	Some(query_data)
}

//==============================================================================
/// 닿음이 끝난 사건 넣기. (센서면 센서 나감)
//==============================================================================
fn push_end_event(shape_list: &[Option<Shape3D>], contact: &Contact3D, contact_end_event_list: &mut Vec<ContactEvent3D>, sensor_end_event_list: &mut Vec<SensorEvent3D>) {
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
			sensor_end_event_list.push(SensorEvent3D {
				sensor_shape_id: sensor_shape.id,
				visitor_shape_id: visitor_shape.id,
			});
		}
		return;
	}
	if shape_a.enable_contact_events || shape_b.enable_contact_events {
		contact_end_event_list.push(ContactEvent3D {
			shape_id_a: shape_a.id,
			shape_id_b: shape_b.id,
		});
	}
}

//==============================================================================
/// 몸의 섬 부모. (없거나 정적이면 NO_INDEX)
//==============================================================================
fn island_parent_of(body_list: &[Option<Body3D>], body_index: usize) -> usize {
	body_list[body_index].as_ref().map(|body| body.island_parent).unwrap_or(NO_INDEX)
}

//==============================================================================
/// 섬의 뿌리 찾기. (경로 반 줄이기)
//==============================================================================
fn find_island_root(body_list: &mut [Option<Body3D>], body_index: usize) -> usize {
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
fn link_islands(body_list: &mut [Option<Body3D>], body_index_a: usize, body_index_b: usize) {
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
/// 몸의 지금 자리를 앞 자리로 적어 두기.
//==============================================================================
fn save_previous_transform(data: &mut Body3D) {
	data.previous_position_x = data.position_x;
	data.previous_position_y = data.position_y;
	data.previous_position_z = data.position_z;
	data.previous_rotation_x = data.rotation_x;
	data.previous_rotation_y = data.rotation_y;
	data.previous_rotation_z = data.rotation_z;
	data.previous_rotation_w = data.rotation_w;
}

//==============================================================================
/// 지금 돌림에서 질량 중심이 그 자리에 오게 몸을 놓기.
//==============================================================================
fn place_body_center(data: &mut Body3D, center_x: f64, center_y: f64, center_z: f64) {
	update_body_transform(data);
	let matrix = data.matrix;
	data.position_x = center_x - (matrix[0] * data.local_center_x + matrix[1] * data.local_center_y + matrix[2] * data.local_center_z);
	data.position_y = center_y - (matrix[3] * data.local_center_x + matrix[4] * data.local_center_y + matrix[5] * data.local_center_z);
	data.position_z = center_z - (matrix[6] * data.local_center_x + matrix[7] * data.local_center_y + matrix[8] * data.local_center_z);
	data.center_x = center_x;
	data.center_y = center_y;
	data.center_z = center_z;
}

//==============================================================================
/// 몸이 걸음 동안 지나온 길 적기.
//==============================================================================
fn write_body_sweep(sweep: &mut BodySweep3D, data: &Body3D, previous_matrix: &[f64]) {
	sweep.local_center_x = data.local_center_x;
	sweep.local_center_y = data.local_center_y;
	sweep.local_center_z = data.local_center_z;
	sweep.start_x = previous_matrix[0] * data.local_center_x + previous_matrix[1] * data.local_center_y + previous_matrix[2] * data.local_center_z + data.previous_position_x;
	sweep.start_y = previous_matrix[3] * data.local_center_x + previous_matrix[4] * data.local_center_y + previous_matrix[5] * data.local_center_z + data.previous_position_y;
	sweep.start_z = previous_matrix[6] * data.local_center_x + previous_matrix[7] * data.local_center_y + previous_matrix[8] * data.local_center_z + data.previous_position_z;
	sweep.end_x = data.center_x;
	sweep.end_y = data.center_y;
	sweep.end_z = data.center_z;
	// 짧은 쪽으로 돌게 끝 돌림의 부호를 맞춘다.
	let alignment = data.previous_rotation_x * data.rotation_x + data.previous_rotation_y * data.rotation_y + data.previous_rotation_z * data.rotation_z + data.previous_rotation_w * data.rotation_w;
	let sign = if alignment < 0.0 {
		-1.0
	}
	else {
		1.0
	};
	sweep.start_rotation[0] = data.previous_rotation_x;
	sweep.start_rotation[1] = data.previous_rotation_y;
	sweep.start_rotation[2] = data.previous_rotation_z;
	sweep.start_rotation[3] = data.previous_rotation_w;
	sweep.end_rotation[0] = sign * data.rotation_x;
	sweep.end_rotation[1] = sign * data.rotation_y;
	sweep.end_rotation[2] = sign * data.rotation_z;
	sweep.end_rotation[3] = sign * data.rotation_w;
	// 돈 각도의 넉넉한 어림. (반각의 사인에 파이를 곱하면 각도보다 작지 않다)
	let cosine = js_min(1.0, alignment.abs());
	let half_sine = (js_max(0.0, 1.0 - cosine * cosine)).sqrt();
	sweep.angle = (if half_sine < 0.5 { 2.2 } else { PI }) * half_sine;
}

//==============================================================================
/// 지나온 길의 그 몫에 몸 세우기.
//==============================================================================
fn place_swept_body(data: &mut Body3D, sweep: &BodySweep3D, fraction: f64) {
	let rest = 1.0 - fraction;
	let start = &sweep.start_rotation;
	let end = &sweep.end_rotation;
	set_body_rotation(data, rest * start[0] + fraction * end[0], rest * start[1] + fraction * end[1], rest * start[2] + fraction * end[2], rest * start[3] + fraction * end[3]);
	place_body_center(data, rest * sweep.start_x + fraction * sweep.end_x, rest * sweep.start_y + fraction * sweep.end_y, rest * sweep.start_z + fraction * sweep.end_z);
}

//==============================================================================
/// 두 모양의 구름 저항 길이. (두 계수 가운데 큰 것 x 두 반지름 가운데 큰 것. 반지름은 공과 캡슐만 있고, 이 길이에 누르는 힘을 곱한 것이 버티는 돌림힘의 한도다)
//==============================================================================
fn calculate_rolling_resistance(shape_a: &Shape3D, shape_b: &Shape3D) -> f64 {
	let rolling_resistance = js_max(shape_a.rolling_resistance, shape_b.rolling_resistance);
	if !(rolling_resistance > 0.0) {
		return 0.0;
	}
	let read_radius = |shape: &Shape3D| if matches!(shape.shape_type, ShapeType3D::Sphere | ShapeType3D::Capsule) { shape.world_shape.radius } else { 0.0 };
	rolling_resistance * js_max(read_radius(shape_a), read_radius(shape_b))
}

//==============================================================================
/// 닿음에 매니폴드 하나 더하고 고른 접점을 적기.
//==============================================================================
fn append_manifold(contact: &mut Contact3D, body_b: &Body3D, normal_x: f64, normal_y: f64, normal_z: f64, points: &[f64], base: usize, selected: &[usize], count: usize) {
	if contact.manifolds.len() <= contact.manifold_count {
		contact.manifolds.push(Manifold3D::default());
	}
	let manifold = &mut contact.manifolds[contact.manifold_count];
	contact.manifold_count += 1;
	manifold.normal_x = normal_x;
	manifold.normal_y = normal_y;
	manifold.normal_z = normal_z;
	manifold.point_count = count;
	manifold.friction_x = 0.0;
	manifold.friction_y = 0.0;
	manifold.friction_z = 0.0;
	manifold.twist_impulse = 0.0;
	manifold.rolling_impulse = [0.0; 3];
	for index in 0..count {
		let source = base + selected[index] * CONTACT_POINT_STRIDE;
		manifold.points[index * 3] = points[source];
		manifold.points[index * 3 + 1] = points[source + 1];
		manifold.points[index * 3 + 2] = points[source + 2];
		manifold.anchors[index * 3] = points[source] - body_b.center_x;
		manifold.anchors[index * 3 + 1] = points[source + 1] - body_b.center_y;
		manifold.anchors[index * 3 + 2] = points[source + 2] - body_b.center_z;
		manifold.separations[index] = points[source + 3];
		manifold.identifiers[index] = points[source + 4];
		manifold.normal_impulses[index] = 0.0;
	}
}

//==============================================================================
/// 볼록 모양끼리의 접점을 매니폴드 하나로.
//==============================================================================
fn store_convex_manifold(contact: &mut Contact3D, body_b: &Body3D, linear_slop: f64, work: &mut CollisionWork3D) {
	if work.point_count == 0 {
		return;
	}
	let mut count = work.point_count;
	if count > 4 {
		count = reduce_contact_points(&work.points, 0, work.point_count, work.normal_x, work.normal_y, work.normal_z, linear_slop, &mut work.selected);
	}
	else {
		for index in 0..count {
			work.selected[index] = index;
		}
	}
	append_manifold(contact, body_b, work.normal_x, work.normal_y, work.normal_z, &work.points, 0, &work.selected, count);
}

//==============================================================================
/// 메시나 높이판과 볼록 모양의 매니폴드들 짓기.
//==============================================================================
fn collide_triangles(contact: &mut Contact3D, shape_a: &Shape3D, shape_b: &Shape3D, body_b: &Body3D, speculative_distance: f64, linear_slop: f64, work: &mut CollisionWork3D, triangle: &mut TriangleWork3D) {
	let aabb = &shape_b.aabb;
	query_shape_triangles(shape_a, aabb.min_x - speculative_distance, aabb.min_y - speculative_distance, aabb.min_z - speculative_distance, aabb.max_x + speculative_distance, aabb.max_y + speculative_distance, aabb.max_z + speculative_distance, triangle);
	let is_double_sided = shape_a.is_double_sided_mesh();
	triangle.cluster_count = 0;
	let triangle_count = triangle.triangle_list.len();
	for list_index in 0..triangle_count {
		load_shape_triangle(shape_a, triangle.triangle_list[list_index], triangle);
		collide_triangle(triangle, is_double_sided, &shape_b.world_shape, speculative_distance, linear_slop, work);
		append_to_cluster(triangle, linear_slop, work);
	}
	for cluster in 0..triangle.cluster_count {
		compact_cluster(triangle, cluster, linear_slop, work);
		let count = triangle.cluster_point_counts[cluster];
		for index in 0..count {
			work.selected[index] = index;
		}
		append_manifold(contact, body_b, triangle.cluster_normals[cluster * 3], triangle.cluster_normals[cluster * 3 + 1], triangle.cluster_normals[cluster * 3 + 2], &triangle.cluster_points, get_cluster_base(cluster), &work.selected, count);
	}
}

//==============================================================================
/// 앞 걸음의 매니폴드에서 충격 이어 오기. (법선이 가장 비슷한 것, 점은 번호로, 없으면 가까운 점으로)
//==============================================================================
fn match_manifold(manifold: &mut Manifold3D, old_manifolds: &[Manifold3D], old_manifold_count: usize, maximum_distance_squared: f64) {
	let mut best_alignment = MATCH_ALIGNMENT;
	let mut best_index = NO_INDEX;
	for index in 0..old_manifold_count {
		let old = &old_manifolds[index];
		let alignment = manifold.normal_x * old.normal_x + manifold.normal_y * old.normal_y + manifold.normal_z * old.normal_z;
		if alignment > best_alignment {
			best_alignment = alignment;
			best_index = index;
		}
	}
	if best_index == NO_INDEX {
		return;
	}
	let old = &old_manifolds[best_index];
	manifold.friction_x = old.friction_x;
	manifold.friction_y = old.friction_y;
	manifold.friction_z = old.friction_z;
	manifold.twist_impulse = old.twist_impulse;
	manifold.rolling_impulse = old.rolling_impulse;
	let mut used_bits = 0u32;
	let mut unmatched_bits = 0u32;
	for index in 0..manifold.point_count {
		let mut is_matched = false;
		for old_index in 0..old.point_count {
			if (used_bits & (1 << old_index)) == 0 && old.identifiers[old_index] == manifold.identifiers[index] {
				manifold.normal_impulses[index] = old.normal_impulses[old_index];
				used_bits = used_bits | (1 << old_index);
				is_matched = true;
				break;
			}
		}
		if !is_matched {
			unmatched_bits = unmatched_bits | (1 << index);
		}
	}
	for index in 0..manifold.point_count {
		if (unmatched_bits & (1 << index)) == 0 {
			continue;
		}
		let mut best_distance = maximum_distance_squared;
		let mut best_old = NO_INDEX;
		for old_index in 0..old.point_count {
			if (used_bits & (1 << old_index)) != 0 {
				continue;
			}
			let delta_x = manifold.anchors[index * 3] - old.anchors[old_index * 3];
			let delta_y = manifold.anchors[index * 3 + 1] - old.anchors[old_index * 3 + 1];
			let delta_z = manifold.anchors[index * 3 + 2] - old.anchors[old_index * 3 + 2];
			let distance_squared = delta_x * delta_x + delta_y * delta_y + delta_z * delta_z;
			if distance_squared < best_distance {
				best_distance = distance_squared;
				best_old = old_index;
			}
		}
		if best_old != NO_INDEX {
			manifold.normal_impulses[index] = old.normal_impulses[best_old];
			used_bits = used_bits | (1 << best_old);
		}
	}
}

impl Index<BodyId3D> for PhysicsWorld3D {
	type Output = Body3D;

	//==============================================================================
	/// 몸 찾기. (없는 아이디면 멈춘다)
	//==============================================================================
	fn index(&self, body_id: BodyId3D) -> &Body3D {
		self.get_body(body_id).expect("없는 몸 아이디")
	}
}

impl IndexMut<BodyId3D> for PhysicsWorld3D {
	//==============================================================================
	/// 몸 찾기. (변경용, 없는 아이디면 멈춘다)
	//==============================================================================
	fn index_mut(&mut self, body_id: BodyId3D) -> &mut Body3D {
		self.get_body_mut(body_id).expect("없는 몸 아이디")
	}
}

impl Index<ShapeId3D> for PhysicsWorld3D {
	type Output = Shape3D;

	//==============================================================================
	/// 모양 찾기. (없는 아이디면 멈춘다)
	//==============================================================================
	fn index(&self, shape_id: ShapeId3D) -> &Shape3D {
		self.get_shape(shape_id).expect("없는 모양 아이디")
	}
}

impl IndexMut<ShapeId3D> for PhysicsWorld3D {
	//==============================================================================
	/// 모양 찾기. (변경용, 없는 아이디면 멈춘다)
	//==============================================================================
	fn index_mut(&mut self, shape_id: ShapeId3D) -> &mut Shape3D {
		self.get_shape_mut(shape_id).expect("없는 모양 아이디")
	}
}

impl Index<JointId3D> for PhysicsWorld3D {
	type Output = Joint3D;

	//==============================================================================
	/// 이음매 찾기. (없는 아이디면 멈춘다)
	//==============================================================================
	fn index(&self, joint_id: JointId3D) -> &Joint3D {
		self.get_joint(joint_id).expect("없는 이음매 아이디")
	}
}

impl IndexMut<JointId3D> for PhysicsWorld3D {
	//==============================================================================
	/// 이음매 찾기. (변경용, 없는 아이디면 멈춘다)
	//==============================================================================
	fn index_mut(&mut self, joint_id: JointId3D) -> &mut Joint3D {
		self.get_joint_mut(joint_id).expect("없는 이음매 아이디")
	}
}

//==============================================================================
/// 셈에 넣어도 되는 벡터면 그대로, 아니면 0.
//==============================================================================
fn choose_usable_vector(vector: Vector3) -> Vector3 {
	if is_usable_vector(vector) {
		vector
	}
	else {
		Vector3::zero()
	}
}
