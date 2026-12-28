//==============================================================================
//! 3D 물리의 캐릭터 컨트롤러. (힘이 아니라 정한 이동으로 걷는 캡슐)
//! - 초안: 0.4.0 뒤 기능, API 가 바뀔 수 있다. 원본 src/experimental/physics3d/charactercontroller3d.js 와 같은 API, 같은 셈이다.
//! - move_by 에 이번 프레임의 이동을 넘기면 벽을 따라 미끄러지고, 계단을 오르내리고, 한도보다 가파른 비탈은 오르지 못하고 미끄러져 내리고, 내리막과 계단에서 땅에 붙는다.
//! - 중력과 점프는 쓰는 쪽이 세로 속도로 셈해 이동에 더한다. 땅에 섰으면(is_grounded) 세로 속도를 0 으로 되돌린다. 위로 옮기는 동안은 땅에 붙지 않는다.
//! - 월드에 몸을 만들지 않는다. 다른 몸이 캐릭터에 부딪히게 하려면 운동학 몸을 따로 만들어 함께 옮기고 set_ignored_body 로 빼 준다.
//! - 동적 몸은 벽처럼 막기만 한다. 밀려면 get_hits 로 부딪힌 자리를 보고 힘이나 충격을 준다.
//! - 움직이는 발판을 타려면 월드의 걸음 뒤, move_by 앞에 follow_ground 를 부른다. 발판이 밀고 들어온 만큼은 move_by 가 저절로 빠져나온다.
//! - 자리는 캡슐의 가운데다. 발끝은 get_foot_position 이고, 땅에서 겉두께만큼 떠 있다.
//==============================================================================
use super::geometry3d::Capsule3D;
use super::physicsid3d::{BodyId3D, ShapeId3D};
use super::physicsmath3d::{choose_usable_number, is_usable_number, is_usable_vector, PhysicsMath3D};
use super::physicsworld3d::{MoverHit3D, PhysicsWorld3D};
use super::shape3d::{move_shape, set_shape_geometry, QueryFilter3D, Shape3D};
use crate::base::vector3::Vector3;
use crate::experimental::jsmath::{js_max, js_min};
use crate::experimental::physics2d::body2d::NO_INDEX;
use crate::experimental::physics2d::physicsmath2d::PhysicsMath2D;
use std::f64::consts::PI;

/// 한 번 옮길 때 벽을 따라 미끄러지는 최대 수.
const MAXIMUM_SLIDE_COUNT: usize = 6;
/// 겹친 것에서 빠져나오기를 되풀이하는 최대 수.
const MAXIMUM_RECOVER_COUNT: usize = 6;
/// 겉면을 재려고 모서리 안쪽으로 들어가는 거리. (겉두께에 대한 비)
const PROBE_DEPTH: f64 = 1.0;
/// 겉면을 재려고 위에서 내려 보는 높이. (겉두께에 대한 비)
const PROBE_HEIGHT: f64 = 4.0;
/// 위나 아래를 보는 면으로 치는 기울기. (법선의 가로 길이)
const ABOVE_ALIGNMENT: f64 = 0.01;
// 캡슐의 가장 작은 반지름. (0 이면 부딪힐 겉면이 없다)
const MINIMUM_RADIUS: f64 = 0.0001;
/// 돌리지 않는 행렬.
const IDENTITY_MATRIX: [f64; 9] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];

//==============================================================================
/// 캐릭터가 막힌 쪽. (비트를 더해 쓴다)
///
/// # 예제
/// 위와 옆이 함께 막혔는지 보기
/// ```rust
/// use vanilla::experimental::physics3d::CharacterCollision3D;
///
/// let collisions = CharacterCollision3D::SIDES | CharacterCollision3D::ABOVE;
/// assert!(collisions & CharacterCollision3D::ABOVE != 0);
/// ```
//==============================================================================
pub struct CharacterCollision3D;

impl CharacterCollision3D {
	/// 막히지 않았다.
	pub const NONE: u32 = 0;
	/// 옆이 막혔다. (벽, 걸을 수 없는 비탈)
	pub const SIDES: u32 = 1;
	/// 위가 막혔다. (천장)
	pub const ABOVE: u32 = 2;
	/// 걸을 수 있는 땅에 섰다.
	pub const BELOW: u32 = 4;
}

//==============================================================================
/// 캐릭터가 부딪힌 자리 하나.
///
/// # 예제
/// 부딪힌 동적 몸 밀기
/// ```rust
/// use vanilla::Vector3;
/// use vanilla::experimental::physics3d::{BodyDefinition3D, BodyType3D, Box3D, CharacterController3D, PhysicsWorld3D, ShapeDefinition3D, WorldDefinition3D};
///
/// let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
/// let mut body_definition = BodyDefinition3D::new();
/// body_definition.body_type = BodyType3D::Dynamic;
/// body_definition.position = Vector3::create(1.0, 0.5, 0.0);
/// let body_id = world.create_body(&body_definition);
/// world.create_shape(body_id, &ShapeDefinition3D::new(), Box3D::make_box(0.5, 0.5, 0.5));
/// let mut controller = CharacterController3D::new(0.4, 1.8);
/// controller.move_by(&mut world, Vector3::create(0.5, 0.0, 0.0));
/// for hit in controller.get_hits() {
/// 	let hit_body_id = world[hit.shape_id].get_body_id();
/// 	world[hit_body_id].apply_linear_impulse(hit.normal.multiply_scalar(-100.0), hit.point, true);
/// }
/// assert!(world[body_id].get_linear_velocity().x > 0.0);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CharacterHit3D {
	/// 부딪힌 모양.
	pub shape_id: ShapeId3D,
	/// 부딪힌 점. (월드)
	pub point: Vector3,
	/// 모양의 바깥 방향. (월드, 단위)
	pub normal: Vector3,
	/// 부딪힐 때 가려던 이동. (월드)
	pub translation: Vector3,
}

//==============================================================================
/// 캐릭터 컨트롤러. (힘이 아니라 정한 이동으로 걷는 캡슐)
///
/// # 예제
/// 걷고 뛰어오르는 캐릭터
/// ```rust
/// use vanilla::Vector3;
/// use vanilla::experimental::physics3d::{BodyDefinition3D, Box3D, CharacterController3D, PhysicsWorld3D, ShapeDefinition3D, WorldDefinition3D};
///
/// let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
/// let ground_id = world.create_body(&BodyDefinition3D::new());
/// world.create_shape(ground_id, &ShapeDefinition3D::new(), Box3D::make_offset_box(20.0, 0.5, 20.0, Vector3::create(0.0, -0.5, 0.0), vanilla::Quaternion::identity()));
///
/// let mut controller = CharacterController3D::new(0.4, 1.8);
/// controller.set_foot_position(Vector3::create(0.0, 0.1, 0.0));
/// let time_step = 1.0 / 60.0;
/// let mut vertical_speed = 0.0;
/// for _ in 0..60 {
/// 	vertical_speed = if controller.is_grounded() { 0.0 } else { vertical_speed - 10.0 * time_step };
/// 	controller.move_by(&mut world, Vector3::create(3.0 * time_step, vertical_speed * time_step, 0.0));
/// }
/// assert!(controller.is_grounded());
/// assert!((controller.get_position().x - 3.0).abs() < 1e-6);
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct CharacterController3D {
	/// 캡슐의 반지름.
	radius: f64,
	/// 캡슐의 온 키. (양 끝 반구까지)
	height: f64,
	/// 겉두께. (모양과 떼어 두는 거리)
	skin_width: f64,
	/// 오를 수 있는 턱의 높이.
	step_height: f64,
	/// 걸을 수 있는 비탈의 한도. (라디안)
	slope_limit: f64,
	/// 비탈 한도의 코사인.
	slope_cosine: f64,
	/// 땅에 붙으려고 내려 보는 거리.
	ground_snap_distance: f64,
	/// 위 방향. (단위)
	up_direction: Vector3,
	/// 부딪힐 모양 거르기.
	query_filter: QueryFilter3D,
	/// 부딪히지 않을 몸.
	ignored_body_id: Option<BodyId3D>,
	/// 부딪히지 않을 몸의 칸 번호. (move_by 동안)
	ignored_body_index: usize,
	/// 캡슐 가운데 자리.
	position: Vector3,
	/// 겉두께까지 두른 캡슐.
	mover_data: Shape3D,
	/// 캡슐을 다시 지어야 하는지.
	is_shape_changed: bool,
	/// 걸을 수 있는 땅에 섰는지.
	grounded: bool,
	/// 선 땅의 법선.
	ground_normal: Vector3,
	/// 땅에 닿은 점.
	ground_point: Vector3,
	/// 선 땅의 모양.
	ground_shape_id: Option<ShapeId3D>,
	/// 지난 move_by 에서 막힌 쪽.
	collisions: u32,
	/// 지난 move_by 에서 부딪힌 자리.
	hit_list: Vec<CharacterHit3D>,
}

impl CharacterController3D {
	//==============================================================================
	/// 생성. (겉두께는 반지름의 5%, 계단 높이와 땅 붙기는 키의 6 분의 1, 비탈 한도는 45 도에서 시작한다)
	///
	/// # 인자
	/// - `radius`: 캡슐의 반지름.
	/// - `height`: 캡슐의 온 키. (양 끝 반구까지, 반지름의 두 배보다 작으면 공)
	///
	/// # 돌려줌
	/// 원점에 선 캐릭터 제어기.
	//==============================================================================
	pub fn new(radius: f64, height: f64) -> CharacterController3D {
		let radius = js_max(MINIMUM_RADIUS, choose_usable_number(radius, 0.4));
		let height = js_max(2.0 * radius, choose_usable_number(height, 1.8));
		let step_height = height / 6.0;
		let slope_limit = 0.25 * PI;
		let up_direction = Vector3::create(0.0, 1.0, 0.0);
		CharacterController3D {
			radius,
			height,
			skin_width: 0.05 * radius,
			step_height,
			slope_limit,
			slope_cosine: PhysicsMath2D::compute_rotation(slope_limit).cosine,
			ground_snap_distance: step_height,
			up_direction,
			query_filter: QueryFilter3D::new(),
			ignored_body_id: None,
			ignored_body_index: NO_INDEX,
			position: Vector3::zero(),
			mover_data: Shape3D::new_empty(),
			is_shape_changed: true,
			grounded: false,
			ground_normal: up_direction,
			ground_point: Vector3::zero(),
			ground_shape_id: None,
			collisions: CharacterCollision3D::NONE,
			hit_list: Vec::new(),
		}
	}

	//==============================================================================
	/// 캡슐 크기 설정. (발끝 자리는 그대로 둔다, 웅크리기와 일어서기)
	/// - 키울 때는 머리 위가 비었는지 PhysicsWorld3D::overlap_shape 로 먼저 본다.
	///
	/// # 인자
	/// - `radius`: 반지름.
	/// - `height`: 온 키. (양 끝 반구까지)
	//==============================================================================
	pub fn set_size(&mut self, radius: f64, height: f64) {
		if !is_usable_number(radius) || !is_usable_number(height) {
			return;
		}
		let foot_position = self.get_foot_position();
		self.radius = js_max(MINIMUM_RADIUS, radius);
		self.height = js_max(2.0 * self.radius, height);
		self.is_shape_changed = true;
		self.set_foot_position(foot_position);
	}

	//==============================================================================
	/// 캡슐 반지름 반환.
	///
	/// # 돌려줌
	/// 반지름.
	//==============================================================================
	pub fn get_radius(&self) -> f64 {
		self.radius
	}

	//==============================================================================
	/// 캡슐 키 반환.
	///
	/// # 돌려줌
	/// 온 키. (양 끝 반구까지)
	//==============================================================================
	pub fn get_height(&self) -> f64 {
		self.height
	}

	//==============================================================================
	/// 겉두께 설정. (모양과 늘 떼어 두는 거리, 너무 얇으면 끼고 두꺼우면 떠 보인다)
	///
	/// # 인자
	/// - `skin_width`: 겉두께. (0 보다 커야 한다, 반지름의 5% 쯤)
	//==============================================================================
	pub fn set_skin_width(&mut self, skin_width: f64) {
		if !is_usable_number(skin_width) {
			return;
		}
		self.skin_width = js_max(0.0001 * self.radius, skin_width);
		self.is_shape_changed = true;
	}

	//==============================================================================
	/// 겉두께 반환.
	///
	/// # 돌려줌
	/// 겉두께.
	//==============================================================================
	pub fn get_skin_width(&self) -> f64 {
		self.skin_width
	}

	//==============================================================================
	/// 오를 수 있는 턱의 높이 설정.
	///
	/// # 인자
	/// - `step_height`: 높이. (0 이면 턱을 오르지 않는다)
	//==============================================================================
	pub fn set_step_height(&mut self, step_height: f64) {
		if !is_usable_number(step_height) {
			return;
		}
		self.step_height = js_max(0.0, step_height);
	}

	//==============================================================================
	/// 오를 수 있는 턱의 높이 반환.
	///
	/// # 돌려줌
	/// 높이.
	//==============================================================================
	pub fn get_step_height(&self) -> f64 {
		self.step_height
	}

	//==============================================================================
	/// 걸을 수 있는 비탈의 한도 설정. (이보다 가파르면 벽처럼 막히고, 그 위에서는 미끄러져 내린다)
	///
	/// # 인자
	/// - `slope_limit`: 기울기 한도. (라디안, 0 부터 반의 파이까지)
	//==============================================================================
	pub fn set_slope_limit(&mut self, slope_limit: f64) {
		if slope_limit.is_nan() {
			return;
		}
		self.slope_limit = js_min(js_max(0.0, slope_limit), 0.5 * PI);
		self.slope_cosine = PhysicsMath2D::compute_rotation(self.slope_limit).cosine;
	}

	//==============================================================================
	/// 걸을 수 있는 비탈의 한도 반환.
	///
	/// # 돌려줌
	/// 기울기 한도. (라디안)
	//==============================================================================
	pub fn get_slope_limit(&self) -> f64 {
		self.slope_limit
	}

	//==============================================================================
	/// 땅에 붙는 거리 설정. (땅에 서 있다가 이만큼 안에 땅이 있으면 내리막과 내려가는 계단에서 떨어지지 않고 붙는다)
	///
	/// # 인자
	/// - `ground_snap_distance`: 거리. (0 이면 붙지 않는다)
	//==============================================================================
	pub fn set_ground_snap_distance(&mut self, ground_snap_distance: f64) {
		if !is_usable_number(ground_snap_distance) {
			return;
		}
		self.ground_snap_distance = js_max(0.0, ground_snap_distance);
	}

	//==============================================================================
	/// 땅에 붙는 거리 반환.
	///
	/// # 돌려줌
	/// 거리.
	//==============================================================================
	pub fn get_ground_snap_distance(&self) -> f64 {
		self.ground_snap_distance
	}

	//==============================================================================
	/// 위 방향 설정. (캡슐이 서는 방향, 기본 y)
	///
	/// # 인자
	/// - `up_direction`: 위 방향. (길이는 맞추지 않아도 된다, 길이가 0 이면 그대로 둔다)
	//==============================================================================
	pub fn set_up_direction(&mut self, up_direction: Vector3) {
		if !(up_direction.length() > 0.0) || !is_usable_vector(up_direction) {
			return;
		}
		self.up_direction = up_direction.normalize();
		self.is_shape_changed = true;
	}

	//==============================================================================
	/// 위 방향 반환.
	///
	/// # 돌려줌
	/// 위 방향. (단위)
	//==============================================================================
	pub fn get_up_direction(&self) -> Vector3 {
		self.up_direction
	}

	//==============================================================================
	/// 부딪힐 모양 거르기 설정.
	///
	/// # 인자
	/// - `query_filter`: 질의 거르기. (값을 베껴 둔다)
	//==============================================================================
	pub fn set_query_filter(&mut self, query_filter: &QueryFilter3D) {
		self.query_filter = *query_filter;
	}

	//==============================================================================
	/// 부딪히지 않을 몸 설정. (캐릭터와 함께 옮기는 운동학 몸)
	///
	/// # 인자
	/// - `body_id`: 몸 아이디. (없으면 None)
	//==============================================================================
	pub fn set_ignored_body(&mut self, body_id: Option<BodyId3D>) {
		self.ignored_body_id = body_id;
	}

	//==============================================================================
	/// 자리 설정. (순간 이동, 부딪힘을 보지 않는다)
	///
	/// # 인자
	/// - `position`: 캡슐 가운데 자리. (월드)
	//==============================================================================
	pub fn set_position(&mut self, position: Vector3) {
		if !is_usable_vector(position) {
			return;
		}
		self.position = position;
	}

	//==============================================================================
	/// 자리 반환.
	///
	/// # 돌려줌
	/// 캡슐 가운데 자리. (월드)
	//==============================================================================
	pub fn get_position(&self) -> Vector3 {
		self.position
	}

	//==============================================================================
	/// 발끝 자리 설정. (순간 이동, 부딪힘을 보지 않는다)
	///
	/// # 인자
	/// - `foot_position`: 캡슐 맨 아래 자리. (월드)
	//==============================================================================
	pub fn set_foot_position(&mut self, foot_position: Vector3) {
		if !is_usable_vector(foot_position) {
			return;
		}
		self.position = foot_position.add(self.up_direction.multiply_scalar(0.5 * self.height));
	}

	//==============================================================================
	/// 발끝 자리 반환.
	///
	/// # 돌려줌
	/// 캡슐 맨 아래 자리. (월드, 땅에 서면 땅에서 겉두께만큼 위다)
	//==============================================================================
	pub fn get_foot_position(&self) -> Vector3 {
		self.position.subtract(self.up_direction.multiply_scalar(0.5 * self.height))
	}

	//==============================================================================
	/// 걸을 수 있는 땅에 섰는지. (지난 move_by 의 끝에서)
	///
	/// # 돌려줌
	/// 섰으면 true.
	//==============================================================================
	pub fn is_grounded(&self) -> bool {
		self.grounded
	}

	//==============================================================================
	/// 선 땅의 법선 반환.
	///
	/// # 돌려줌
	/// 법선. (서 있지 않으면 위 방향)
	//==============================================================================
	pub fn get_ground_normal(&self) -> Vector3 {
		if self.grounded {
			self.ground_normal
		}
		else {
			self.up_direction
		}
	}

	//==============================================================================
	/// 선 땅의 모양 반환.
	///
	/// # 돌려줌
	/// 모양 아이디. (서 있지 않으면 None)
	//==============================================================================
	pub fn get_ground_shape_id(&self) -> Option<ShapeId3D> {
		if self.grounded {
			self.ground_shape_id
		}
		else {
			None
		}
	}

	//==============================================================================
	/// 선 땅이 움직이는 속도 반환. (움직이는 발판에서 뛰어오를 때 이 속도를 물려받는다)
	///
	/// # 인자
	/// - `world`: 월드.
	///
	/// # 돌려줌
	/// 땅에 닿은 점의 속도. (서 있지 않거나 땅이 없어졌으면 0)
	//==============================================================================
	pub fn get_ground_velocity(&self, world: &PhysicsWorld3D) -> Vector3 {
		let shape = self.get_ground_shape_id().and_then(|shape_id| world.get_shape(shape_id));
		match shape.and_then(|shape| world.get_body(shape.get_body_id())) {
			Some(body) => body.get_world_point_velocity(self.ground_point),
			None => Vector3::zero(),
		}
	}

	//==============================================================================
	/// 지난 move_by 에서 막힌 쪽 반환.
	///
	/// # 돌려줌
	/// CharacterCollision3D 의 비트.
	//==============================================================================
	pub fn get_collisions(&self) -> u32 {
		self.collisions
	}

	//==============================================================================
	/// 선 점이 땅과 함께 움직인 거리. (월드가 걸은 뒤의 몸에서 거꾸로 셈한다)
	/// - 도는 발판에서는 속도에 시간을 곱하면 원의 접선으로 나가 조금씩 바깥으로 밀린다. 돈 만큼 돌려서 옮긴다.
	//==============================================================================
	fn compute_ground_translation(&self, world: &PhysicsWorld3D, time_step: f64) -> Vector3 {
		let shape = self.get_ground_shape_id().and_then(|shape_id| world.get_shape(shape_id));
		let Some(body) = shape.and_then(|shape| world.get_body(shape.get_body_id())) else {
			return Vector3::zero();
		};
		let movement = body.get_linear_velocity().multiply_scalar(time_step);
		let angular_velocity = body.get_angular_velocity();
		let speed = angular_velocity.length();
		if !(speed > 0.0) {
			return movement;
		}
		let center = body.get_world_center_of_mass();
		let lever = self.ground_point.subtract(center.subtract(movement));
		center.add(PhysicsMath3D::rotate_vector(PhysicsMath3D::compute_rotation(angular_velocity, speed * time_step), lever)).subtract(self.ground_point)
	}

	//==============================================================================
	/// 지난 move_by 에서 부딪힌 자리 반환. (부딪힌 차례, 선 땅도 든다)
	///
	/// # 돌려줌
	/// 부딪힌 자리 목록.
	//==============================================================================
	pub fn get_hits(&self) -> &[CharacterHit3D] {
		&self.hit_list
	}

	//==============================================================================
	/// 선 땅이 움직인 만큼 함께 옮기기. (움직이는 발판, 프레임마다 월드의 걸음 뒤, move_by 앞에 부른다)
	/// - 땅에 선 채로 옮기고, 사이에 벽이나 천장이 있으면 막힌다. 내려가는 발판은 move_by 의 땅 붙기가 따라간다.
	///
	/// # 인자
	/// - `world`: 월드.
	/// - `time_step`: 월드가 걸은 시간. (초)
	//==============================================================================
	pub fn follow_ground(&mut self, world: &mut PhysicsWorld3D, time_step: f64) {
		let translation = self.compute_ground_translation(world, time_step);
		if !(translation.length_squared() > 0.0) || !is_usable_vector(translation) {
			return;
		}
		self.prepare(world);
		let collisions = self.collisions;
		let hit_list = std::mem::take(&mut self.hit_list);
		let ground_normal = self.ground_normal;
		let start_position = self.position;
		let up = self.up_direction;
		let rise = translation.dot(up);
		if rise > 0.0 {
			self.move_up(world, rise);
		}
		self.move_sideways(world, translation.subtract(up.multiply_scalar(rise)), false);
		self.ground_point = self.ground_point.add(self.position.subtract(start_position));
		self.ground_normal = ground_normal;
		self.collisions = collisions;
		self.hit_list = hit_list;
	}

	//==============================================================================
	/// 옮기기. (월드의 걸음과 따로, 프레임마다 한 번 부른다)
	/// - 가로 이동은 벽과 가파른 비탈을 따라 미끄러지고, 땅에 서 있었으면 비탈을 따라 오르내리고 턱을 오른다.
	/// - 세로 이동이 위로면 천장까지 오르고, 아니면 땅까지 내려가 선다.
	///
	/// # 인자
	/// - `world`: 월드.
	/// - `translation`: 이번에 옮길 이동. (속도 x 시간)
	///
	/// # 돌려줌
	/// 막힌 쪽. (CharacterCollision3D 의 비트)
	//==============================================================================
	pub fn move_by(&mut self, world: &mut PhysicsWorld3D, translation: Vector3) -> u32 {
		self.prepare(world);
		let was_grounded = self.grounded;
		let start_position = self.position;
		self.collisions = CharacterCollision3D::NONE;
		self.hit_list.clear();
		self.recover(world);
		let up = self.up_direction;
		let usable_translation = if is_usable_vector(translation) {
			translation
		}
		else {
			Vector3::zero()
		};
		let rise = usable_translation.dot(up);
		let horizontal = usable_translation.subtract(up.multiply_scalar(rise));
		let is_walking = was_grounded && rise <= 0.0;
		if !is_walking {
			self.grounded = false;
			self.ground_normal = up;
		}
		if rise > 0.0 {
			self.move_up(world, rise);
		}
		self.move_sideways(world, horizontal, is_walking);
		if rise <= 0.0 {
			self.move_down(world, -rise, is_walking);
		}
		// 셈할 수 없는 자리로 가면 옮기지 않은 것으로 둔다.
		if !is_usable_vector(self.position) {
			self.position = start_position;
		}
		self.collisions
	}

	//==============================================================================
	/// 옮길 캡슐 준비하기.
	//==============================================================================
	fn prepare(&mut self, world: &PhysicsWorld3D) {
		if self.is_shape_changed {
			self.is_shape_changed = false;
			let offset = self.up_direction.multiply_scalar(0.5 * self.height - self.radius);
			let capsule = Capsule3D::create(offset.multiply_scalar(-1.0), offset, self.radius + self.skin_width);
			set_shape_geometry(&mut self.mover_data, &capsule.into());
		}
		self.ignored_body_index = match self.ignored_body_id {
			Some(body_id) if world.get_body(body_id).is_some() => body_id.get_index(),
			_ => NO_INDEX,
		};
	}

	//==============================================================================
	/// 지금 자리에서 쓸어 처음 막는 것 찾기.
	//==============================================================================
	fn cast(&mut self, world: &mut PhysicsWorld3D, translation: Vector3) -> Option<MoverHit3D> {
		if !(translation.length_squared() > 0.0) {
			return None;
		}
		move_shape(&mut self.mover_data, self.position.x, self.position.y, self.position.z, &IDENTITY_MATRIX);
		world.cast_mover(&self.mover_data, translation, &self.query_filter, self.ignored_body_index)
	}

	//==============================================================================
	/// 부딪힌 자리 적기.
	//==============================================================================
	fn record_hit(&mut self, hit: &MoverHit3D, translation: Vector3, collision: u32) {
		self.collisions |= collision;
		self.hit_list.push(CharacterHit3D {
			shape_id: hit.shape_id,
			point: hit.point,
			normal: hit.normal,
			translation,
		});
	}

	//==============================================================================
	/// 겹친 모양에서 빠져나오기. (움직이는 발판과 몸이 밀고 들어온 만큼)
	//==============================================================================
	fn recover(&mut self, world: &mut PhysicsWorld3D) {
		let tolerance = 0.000001 * (self.radius + self.skin_width);
		for _ in 0..MAXIMUM_RECOVER_COUNT {
			move_shape(&mut self.mover_data, self.position.x, self.position.y, self.position.z, &IDENTITY_MATRIX);
			match world.find_mover_penetration(&self.mover_data, &self.query_filter, self.ignored_body_index) {
				Some(hit) if hit.amount > tolerance => {
					self.position = self.position.add(hit.normal.multiply_scalar(hit.amount));
				}
				_ => return,
			}
		}
	}

	//==============================================================================
	/// 닿은 자리의 땅 법선. (걸을 수 없으면 null)
	/// - 캡슐의 둥근 끝이 모서리에 닿으면 닿은 법선이 기운다. 그때는 모서리 바로 안쪽의 겉면을 재고, 턱 높이 안의 모서리만 디딘다.
	//==============================================================================
	fn find_walkable_normal(&self, world: &mut PhysicsWorld3D, hit: &MoverHit3D, position: Vector3) -> Option<Vector3> {
		let up = self.up_direction;
		let alignment = hit.normal.dot(up);
		if alignment >= self.slope_cosine {
			return Some(hit.normal);
		}
		if alignment <= 0.0 {
			return None;
		}
		let edge_height = hit.point.subtract(position).dot(up) + 0.5 * self.height;
		if edge_height > self.step_height + self.skin_width {
			return None;
		}
		let inward = up.multiply_scalar(alignment).subtract(hit.normal).normalize();
		let origin = hit.point.add(inward.multiply_scalar(PROBE_DEPTH * self.skin_width)).add(up.multiply_scalar(PROBE_HEIGHT * self.skin_width));
		let normal = world.probe_shape_normal(hit.shape_id, origin, up.multiply_scalar(-2.0 * PROBE_HEIGHT * self.skin_width))?;
		if normal.dot(up) < self.slope_cosine {
			return None;
		}
		Some(normal)
	}

	//==============================================================================
	/// 위로 옮기기. (천장에 닿으면 멈춘다)
	//==============================================================================
	fn move_up(&mut self, world: &mut PhysicsWorld3D, distance: f64) {
		let translation = self.up_direction.multiply_scalar(distance);
		let Some(hit) = self.cast(world, translation) else {
			self.position = self.position.add(translation);
			return;
		};
		self.position = self.position.add(translation.multiply_scalar(hit.amount));
		self.record_hit(&hit, translation, CharacterCollision3D::ABOVE);
	}

	//==============================================================================
	/// 옆으로 옮기기. (땅을 따라 걷고, 벽을 따라 미끄러지고, 턱을 오른다)
	//==============================================================================
	fn move_sideways(&mut self, world: &mut PhysicsWorld3D, translation: Vector3, is_walking: bool) {
		let up = self.up_direction;
		let mut remaining = translation;
		let mut previous_wall: Option<Vector3> = None;
		for _ in 0..MAXIMUM_SLIDE_COUNT {
			if !(remaining.length_squared() > 0.0) {
				return;
			}
			// 가로 빠르기를 지키며 땅의 기울기를 따른다.
			let slope = -remaining.dot(self.ground_normal) / self.ground_normal.dot(up);
			let step = remaining.add(up.multiply_scalar(slope));
			let Some(hit) = self.cast(world, step) else {
				self.position = self.position.add(step);
				return;
			};
			self.position = self.position.add(step.multiply_scalar(hit.amount));
			remaining = remaining.multiply_scalar(1.0 - hit.amount);
			let alignment = hit.normal.dot(up);
			if alignment >= self.slope_cosine {
				// 걸을 수 있는 비탈이면 그 비탈을 따라 이어 간다.
				self.ground_normal = hit.normal;
				self.record_hit(&hit, step, CharacterCollision3D::NONE);
				continue;
			}
			if is_walking {
				let climbed = self.climb_step(world, remaining);
				if climbed > 0.0 {
					remaining = remaining.multiply_scalar(js_max(0.0, 1.0 - climbed));
					continue;
				}
			}
			self.record_hit(&hit, step, CharacterCollision3D::SIDES);
			// 벽과 가파른 비탈은 곧게 선 벽으로 보고 따라 미끄러진다.
			let wall = hit.normal.subtract(up.multiply_scalar(alignment));
			let wall_length = wall.length();
			if wall_length <= ABOVE_ALIGNMENT {
				return;
			}
			let wall_normal = wall.multiply_scalar(1.0 / wall_length);
			let push = remaining.dot(wall_normal);
			remaining = remaining.subtract(wall_normal.multiply_scalar(js_min(0.0, push)));
			if previous_wall.is_some_and(|previous| remaining.dot(previous) < 0.0) {
				// 두 벽이 만든 귀퉁이.
				return;
			}
			if push >= 0.0 {
				// 비탈을 오르다 머리나 발이 걸린 자리.
				return;
			}
			previous_wall = Some(wall_normal);
		}
	}

	//==============================================================================
	/// 턱 오르기. (턱 높이만큼 올라가 앞으로 가고 다시 내려와 걸을 수 있는 땅이면 그 자리로)
	//==============================================================================
	fn climb_step(&mut self, world: &mut PhysicsWorld3D, remaining: Vector3) -> f64 {
		if !(self.step_height > 0.0) {
			return 0.0;
		}
		let up = self.up_direction;
		let start_position = self.position;
		let rise = up.multiply_scalar(self.step_height);
		let rise_amount = self.cast(world, rise).map_or(1.0, |hit| hit.amount);
		if !(rise_amount * self.step_height > self.skin_width) {
			return 0.0;
		}
		self.position = self.position.add(rise.multiply_scalar(rise_amount));

		// 천천히 걸어도 발이 턱 위에 걸치게 적어도 겉두께의 두 배는 나아간다.
		let length = remaining.length();
		let reach = js_max(1.0, 2.0 * self.skin_width / length);
		let forward = remaining.multiply_scalar(reach);
		let forward_amount = self.cast(world, forward).map_or(1.0, |hit| hit.amount);
		if !(forward_amount * reach * length > self.skin_width) {
			self.position = start_position;
			return 0.0;
		}
		self.position = self.position.add(forward.multiply_scalar(forward_amount));

		let fall = up.multiply_scalar(-rise_amount * self.step_height);
		let Some(ground_hit) = self.cast(world, fall) else {
			self.position = self.position.add(fall);
			return forward_amount * reach;
		};
		// 턱의 높이는 디딜 점에서 지금 딛고 있는 점까지다. (둥근 발끝이 모서리에 걸치면 발끝은 턱보다 낮다)
		let landing = self.position.add(fall.multiply_scalar(ground_hit.amount));
		let foot_height = start_position.dot(up) - 0.5 * self.height;
		let climb_height = ground_hit.point.dot(up) - js_max(foot_height, self.ground_point.dot(up));
		let normal = self.find_walkable_normal(world, &ground_hit, landing);
		match normal {
			Some(normal) if !(climb_height > self.step_height + self.skin_width) => {
				self.position = landing;
				self.ground_normal = normal;
				self.ground_point = ground_hit.point;
				forward_amount * reach
			}
			_ => {
				self.position = start_position;
				0.0
			}
		}
	}

	//==============================================================================
	/// 아래로 옮기기. (땅에 서거나, 가파른 비탈을 따라 미끄러지거나, 떨어진다)
	//==============================================================================
	fn move_down(&mut self, world: &mut PhysicsWorld3D, distance: f64, is_walking: bool) {
		self.grounded = false;
		self.ground_normal = self.up_direction;
		if self.slide_down(world, distance, true) {
			return;
		}
		// 바로 밑(걷고 있었으면 붙는 거리 안)에 걸을 수 있는 땅이 있으면 선다. 없으면 제자리다.
		let position = self.position;
		let snap = js_max(self.skin_width, if is_walking { self.ground_snap_distance } else { 0.0 });
		if !self.slide_down(world, snap, false) {
			self.position = position;
		}
	}

	//==============================================================================
	/// 걸을 수 있는 땅에 닿을 때까지 내려가기. (걸을 수 없는 자리는 겉면을 따라 미끄러진다)
	//==============================================================================
	fn slide_down(&mut self, world: &mut PhysicsWorld3D, distance: f64, is_recorded: bool) -> bool {
		let up = self.up_direction;
		let mut remaining = up.multiply_scalar(-distance);
		let mut previous_normal: Option<Vector3> = None;
		for _ in 0..MAXIMUM_SLIDE_COUNT {
			let Some(hit) = self.cast(world, remaining) else {
				self.position = self.position.add(remaining);
				return false;
			};
			if self.land(world, &hit, remaining) {
				return true;
			}
			self.position = self.position.add(remaining.multiply_scalar(hit.amount));
			if is_recorded {
				self.record_hit(&hit, remaining, CharacterCollision3D::SIDES);
			}
			remaining = remaining.multiply_scalar(1.0 - hit.amount);
			let mut next = remaining.subtract(hit.normal.multiply_scalar(remaining.dot(hit.normal)));
			if let Some(previous) = previous_normal.filter(|&previous| next.dot(previous) < 0.0) {
				// 두 면이 만든 골을 따라.
				let crease = previous.cross(hit.normal).normalize();
				next = crease.multiply_scalar(remaining.dot(crease));
			}
			if !(next.dot(up) < 0.0) {
				return false;
			}
			remaining = next;
			previous_normal = Some(hit.normal);
		}
		false
	}

	//==============================================================================
	/// 닿은 자리가 걸을 수 있는 땅이면 서기.
	//==============================================================================
	fn land(&mut self, world: &mut PhysicsWorld3D, hit: &MoverHit3D, translation: Vector3) -> bool {
		let landing = self.position.add(translation.multiply_scalar(hit.amount));
		let Some(normal) = self.find_walkable_normal(world, hit, landing) else {
			return false;
		};
		self.position = landing;
		self.grounded = true;
		self.ground_normal = normal;
		self.ground_point = hit.point;
		self.ground_shape_id = Some(hit.shape_id);
		self.record_hit(hit, translation, CharacterCollision3D::BELOW);
		true
	}
}
