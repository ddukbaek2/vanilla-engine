//==============================================================================
//! 2D 물리의 모양 정의, 거르기, 모양.
//! - 원본 src/physics2d/shape2d.js 와 같은 API, 같은 셈이다.
//! - 원본과 다른 점: 사용자 값(user_data)은 PhysicsUserData2D(Rc<dyn Any>, 견줌은 같은 값을 가리키는지)다. 거르기 비트는 u32, 무리 번호는 i32 다.
//==============================================================================
// 옮긴 원문: Box2D 3 의 셈에서 옮김, MIT, THIRD_PARTY_LICENSES.md
use crate::base::jsmath::{js_max, js_min};
use super::geometry2d::{Capsule2D, Circle2D, Polygon2D, Segment2D, ShapeGeometry2D, ShapeType2D, PHYSICS2D_MAXIMUM_POLYGON_VERTICES};
use super::narrowphase2d::{fill_world_shape, WorldShape2D};
use super::physicsid2d::{BodyId2D, ShapeId2D};
use super::physicsuserdata2d::PhysicsUserData2D;
use crate::base::physicsmath2d::{is_usable_number, is_usable_vector_2d};
use crate::base::vector2::Vector2;
use crate::base::aabb2d::AABB2D;

//==============================================================================
/// 충돌 거르기. (분류, 마스크, 무리)
/// - 두 모양은 (A 분류 & B 마스크) 와 (B 분류 & A 마스크) 가 모두 0 이 아닐 때 부딪힌다. 비트는 32 개다. (유니티 2D 의 층 32 개와 같은 수)
/// - 무리 번호가 0 이 아니고 서로 같으면 분류, 마스크보다 먼저 본다. 양수면 늘 부딪히고 음수면 늘 지나친다. (Box2D 의 groupIndex 와 같은 규칙)
///
/// # 예제
/// 플레이어와 적만 부딪히게
/// ```rust
/// use vanilla::CollisionFilter2D;
///
/// let mut player_filter = CollisionFilter2D::new();
/// player_filter.category_bits = 0x0002;
/// player_filter.mask_bits = 0x0004;
/// let mut enemy_filter = CollisionFilter2D::new();
/// enemy_filter.category_bits = 0x0004;
/// enemy_filter.mask_bits = 0x0002;
/// assert!(player_filter.should_collide(&enemy_filter));
/// assert!(!player_filter.should_collide(&player_filter));
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CollisionFilter2D {
	/// 이 모양의 분류 비트. (기본 1)
	pub category_bits: u32,
	/// 부딪힐 분류 비트. (기본 모두)
	pub mask_bits: u32,
	/// 무리 번호. (0 이면 쓰지 않는다)
	pub group_index: i32,
}

impl Default for CollisionFilter2D {
	//==============================================================================
	/// 기본값. (new 와 같다)
	//==============================================================================
	fn default() -> CollisionFilter2D {
		CollisionFilter2D::new()
	}
}

impl CollisionFilter2D {
	//==============================================================================
	/// 생성. (분류 1, 마스크 모두, 무리 0)
	///
	/// # 돌려줌
	/// 새 거르기.
	//==============================================================================
	pub fn new() -> CollisionFilter2D {
		CollisionFilter2D {
			category_bits: 1,
			mask_bits: u32::MAX,
			group_index: 0,
		}
	}

	//==============================================================================
	/// 다른 거르기와 부딪히는지.
	///
	/// # 인자
	/// - `other`: 견줄 거르기.
	///
	/// # 돌려줌
	/// 부딪히면 true.
	//==============================================================================
	pub fn should_collide(&self, other: &CollisionFilter2D) -> bool {
		should_filters_collide(self.category_bits, self.mask_bits, self.group_index, other.category_bits, other.mask_bits, other.group_index)
	}
}

//==============================================================================
/// 두 거르기 값이 부딪히는지.
//==============================================================================
pub(crate) fn should_filters_collide(category_bits_a: u32, mask_bits_a: u32, group_index_a: i32, category_bits_b: u32, mask_bits_b: u32, group_index_b: i32) -> bool {
	if group_index_a == group_index_b && group_index_a != 0 {
		return group_index_a > 0;
	}
	(category_bits_a & mask_bits_b) != 0 && (category_bits_b & mask_bits_a) != 0
}

//==============================================================================
/// 질의 거르기. (광선, 겹침 질의가 찾을 모양)
/// - (모양 분류 & 질의 마스크) 와 (모양 마스크 & 질의 분류) 가 모두 0 이 아닌 모양만 찾는다. (Box2D 의 b2QueryFilter 와 같다)
///
/// # 예제
/// 2 번 분류만 찾는 질의
/// ```rust
/// use vanilla::QueryFilter2D;
///
/// let mut query_filter = QueryFilter2D::new();
/// query_filter.mask_bits = 0x0002;
/// assert_eq!(query_filter.category_bits, 1);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QueryFilter2D {
	/// 질의의 분류 비트. (기본 1)
	pub category_bits: u32,
	/// 찾을 분류 비트. (기본 모두)
	pub mask_bits: u32,
}

impl Default for QueryFilter2D {
	//==============================================================================
	/// 기본값. (new 와 같다)
	//==============================================================================
	fn default() -> QueryFilter2D {
		QueryFilter2D::new()
	}
}

impl QueryFilter2D {
	//==============================================================================
	/// 생성. (분류 1, 마스크 모두)
	///
	/// # 돌려줌
	/// 새 질의 거르기.
	//==============================================================================
	pub fn new() -> QueryFilter2D {
		QueryFilter2D {
			category_bits: 1,
			mask_bits: u32::MAX,
		}
	}
}

//==============================================================================
/// 모양 정의. (create_shape 에 넘기는 값)
///
/// # 예제
/// 잘 튀는 모양
/// ```rust
/// use vanilla::ShapeDefinition2D;
///
/// let mut shape_definition = ShapeDefinition2D::new();
/// shape_definition.density = 2.0;
/// shape_definition.restitution = 0.8;
/// assert_eq!(shape_definition.friction, 0.6);
/// assert!(!shape_definition.is_sensor);
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq)]
pub struct ShapeDefinition2D {
	/// 밀도. (넓이당 질량, 기본 1)
	pub density: f64,
	/// 마찰 계수. (기본 0.6, 두 모양의 값은 곱의 제곱근으로 섞는다)
	pub friction: f64,
	/// 반발 계수. (기본 0, 두 모양의 값은 큰 쪽을 쓴다)
	pub restitution: f64,
	/// 구름 저항. (보통 0 ~ 1, 기본 0 이면 구르는 원과 캡슐이 평지에서 멈추지 않는다. 두 모양의 값은 큰 쪽을 쓰고, 버티는 돌림힘의 한도는 이 값 x 두 모양의 반지름 가운데 큰 것 x 누르는 힘이다. 반지름은 원, 캡슐, 모서리가 둥근 다각형에 있다)
	pub rolling_resistance: f64,
	/// 표면 속도. (컨베이어 벨트, 초당 길이, 기본 0. 양수면 겉면이 화면에서 시계 방향으로 돌아 윗면이 오른쪽으로 간다)
	pub surface_speed: f64,
	/// 충돌 거르기.
	pub filter: CollisionFilter2D,
	/// 한쪽만 막는 발판인지. (기본 거짓, one_way_direction 쪽에서 온 것만 받치고 나머지는 지나간다)
	pub is_one_way: bool,
	/// 한쪽만 막는 발판이 받치는 쪽. (몸 기준 방향, 기본 (0, -1) 은 화면의 위)
	pub one_way_direction: Vector2,
	/// 센서인지. (부딪히지 않고 겹침 사건만 낸다, 기본 false)
	pub is_sensor: bool,
	/// 센서에 들어가고 나갈 때 사건을 낼지. (기본 true)
	pub enable_sensor_events: bool,
	/// 닿기 시작과 끝 사건을 낼지. (기본 true)
	pub enable_contact_events: bool,
	/// 세게 부딪힌 사건을 낼지. (기본 거짓, 두 모양 가운데 하나만 켜도 낸다)
	pub enable_hit_events: bool,
	/// 사용자 값.
	pub user_data: PhysicsUserData2D,
}

impl Default for ShapeDefinition2D {
	//==============================================================================
	/// 기본값. (new 와 같다)
	//==============================================================================
	fn default() -> ShapeDefinition2D {
		ShapeDefinition2D::new()
	}
}

impl ShapeDefinition2D {
	//==============================================================================
	/// 생성. (밀도 1, 마찰 0.6, 반발 0, 구름 저항 0)
	///
	/// # 돌려줌
	/// 새 정의.
	//==============================================================================
	pub fn new() -> ShapeDefinition2D {
		ShapeDefinition2D {
			density: 1.0,
			friction: 0.6,
			restitution: 0.0,
			rolling_resistance: 0.0,
			surface_speed: 0.0,
			filter: CollisionFilter2D::new(),
			is_one_way: false,
			one_way_direction: Vector2::create(0.0, -1.0),
			is_sensor: false,
			enable_sensor_events: true,
			enable_contact_events: true,
			enable_hit_events: false,
			user_data: PhysicsUserData2D::default(),
		}
	}
}

//==============================================================================
/// 사슬 정의. (create_chain 에 넘기는 값, 이은 선분들)
/// - 점 i 와 i + 1 을 잇는 선분 모양을 하나씩 만든다. is_loop 면 마지막 점과 첫 점도 잇는다. (땅의 굴곡, 방의 벽)
/// - 이웃한 선분을 서로 알아서 평평하거나 오목한 이음매에 걸려 튀지 않는다. (Box2D 의 유령 꼭짓점과 같은 뜻)
/// - 처음에는 양쪽을 막는다. is_one_sided 면 앞면에서 온 것만 막고 뒤에서 온 것은 지나간다. 점을 왼쪽에서 오른쪽으로 적으면 앞면이 화면의 위다.
///
/// # 예제
/// 굽은 땅 사슬
/// ```rust
/// use vanilla::{ChainDefinition2D, Vector2};
///
/// let mut chain_definition = ChainDefinition2D::new();
/// chain_definition.points = vec![Vector2::create(0.0, 300.0), Vector2::create(200.0, 320.0), Vector2::create(400.0, 300.0)];
/// assert!(!chain_definition.is_loop);
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq)]
pub struct ChainDefinition2D {
	/// 점들. (몸 기준, 2 개 이상)
	pub points: Vec<Vector2>,
	/// 끝과 처음을 이을지. (기본 false)
	pub is_loop: bool,
	/// 앞면만 막을지. (기본 거짓)
	pub is_one_sided: bool,
	/// 마찰 계수. (기본 0.6)
	pub friction: f64,
	/// 반발 계수. (기본 0)
	pub restitution: f64,
	/// 구름 저항. (기본 0, ShapeDefinition2D 와 같다)
	pub rolling_resistance: f64,
	/// 표면 속도. (기본 0, 양수면 앞면이 점을 적은 차례로 간다)
	pub surface_speed: f64,
	/// 충돌 거르기.
	pub filter: CollisionFilter2D,
	/// 사용자 값. (선분마다 같은 값)
	pub user_data: PhysicsUserData2D,
}

impl Default for ChainDefinition2D {
	//==============================================================================
	/// 기본값. (new 와 같다)
	//==============================================================================
	fn default() -> ChainDefinition2D {
		ChainDefinition2D::new()
	}
}

impl ChainDefinition2D {
	//==============================================================================
	/// 생성. (점 없음)
	///
	/// # 돌려줌
	/// 새 정의.
	//==============================================================================
	pub fn new() -> ChainDefinition2D {
		ChainDefinition2D {
			points: Vec::new(),
			is_loop: false,
			is_one_sided: false,
			friction: 0.6,
			restitution: 0.0,
			rolling_resistance: 0.0,
			surface_speed: 0.0,
			filter: CollisionFilter2D::new(),
			user_data: PhysicsUserData2D::default(),
		}
	}
}

//==============================================================================
/// 모양. (몸에 붙은 충돌 모양 하나)
/// - PhysicsWorld2D::create_shape 로 만들고 get_shape(shape_id) 로 얻는다.
///
/// # 예제
/// 모양의 재질 바꾸기
/// ```rust
/// use vanilla::{BodyDefinition2D, Circle2D, PhysicsWorld2D, ShapeDefinition2D, ShapeType2D, Vector2, WorldDefinition2D};
///
/// let mut world = PhysicsWorld2D::new(&WorldDefinition2D::new(1.0));
/// let body_id = world.create_body(&BodyDefinition2D::new());
/// let shape_id = world.create_shape(body_id, &ShapeDefinition2D::new(), Circle2D::create(Vector2::zero(), 2.0)).expect("shape");
/// let shape = world.get_shape_mut(shape_id).expect("shape");
/// shape.set_friction(0.2);
/// shape.set_restitution(0.5);
/// assert_eq!(shape.get_type(), ShapeType2D::Circle);
/// assert_eq!(shape.get_friction(), 0.2);
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct Shape2D {
	pub(crate) id: ShapeId2D,
	pub(crate) body_id: BodyId2D,
	pub(crate) body_index: usize,
	pub(crate) shape_type: ShapeType2D,
	pub(crate) center_x: f64,
	pub(crate) center_y: f64,
	pub(crate) count: usize,
	pub(crate) vertex_x: [f64; 8],
	pub(crate) vertex_y: [f64; 8],
	pub(crate) normal_x: [f64; 8],
	pub(crate) normal_y: [f64; 8],
	pub(crate) radius: f64,
	pub(crate) density: f64,
	pub(crate) friction: f64,
	pub(crate) restitution: f64,
	pub(crate) rolling_resistance: f64,
	pub(crate) category_bits: u32,
	pub(crate) mask_bits: u32,
	pub(crate) group_index: i32,
	pub(crate) is_sensor: bool,
	pub(crate) enable_sensor_events: bool,
	pub(crate) enable_contact_events: bool,
	pub(crate) enable_hit_events: bool,
	pub(crate) surface_speed: f64,
	pub(crate) is_one_way: bool,
	pub(crate) one_way_x: f64,
	pub(crate) one_way_y: f64,
	pub(crate) is_chain: bool,
	pub(crate) is_one_sided: bool,
	pub(crate) has_previous: bool,
	pub(crate) previous_x: f64,
	pub(crate) previous_y: f64,
	pub(crate) has_next: bool,
	pub(crate) next_x: f64,
	pub(crate) next_y: f64,
	pub(crate) user_data: PhysicsUserData2D,
	pub(crate) proxy_id: usize,
	/// 지금 자리의 모양.
	pub(crate) world_shape: WorldShape2D,
	pub(crate) aabb: AABB2D,
	pub(crate) fat_aabb: AABB2D,
	pub(crate) is_filter_dirty: bool,
	/// 표면 속도나 한쪽 막기가 바뀌었는지. (닿은 몸을 깨운다)
	pub(crate) is_surface_dirty: bool,
}

impl Shape2D {
	//==============================================================================
	/// 빈 모양 자료. (월드가 채운다)
	//==============================================================================
	pub(crate) fn new_empty() -> Shape2D {
		Shape2D {
			id: ShapeId2D::new(0, 0),
			body_id: BodyId2D::new(0, 0),
			body_index: 0,
			shape_type: ShapeType2D::Circle,
			center_x: 0.0,
			center_y: 0.0,
			count: 0,
			vertex_x: [0.0; 8],
			vertex_y: [0.0; 8],
			normal_x: [0.0; 8],
			normal_y: [0.0; 8],
			radius: 0.0,
			density: 1.0,
			friction: 0.6,
			restitution: 0.0,
			rolling_resistance: 0.0,
			category_bits: 1,
			mask_bits: u32::MAX,
			group_index: 0,
			is_sensor: false,
			enable_sensor_events: true,
			enable_contact_events: true,
			enable_hit_events: false,
			surface_speed: 0.0,
			is_one_way: false,
			one_way_x: 0.0,
			one_way_y: -1.0,
			is_chain: false,
			is_one_sided: false,
			has_previous: false,
			previous_x: 0.0,
			previous_y: 0.0,
			has_next: false,
			next_x: 0.0,
			next_y: 0.0,
			user_data: PhysicsUserData2D::default(),
			proxy_id: usize::MAX,
			world_shape: WorldShape2D::new(),
			aabb: AABB2D::new(),
			fat_aabb: AABB2D::new(),
			is_filter_dirty: false,
			is_surface_dirty: false,
		}
	}

	//==============================================================================
	/// 아이디 반환.
	///
	/// # 돌려줌
	/// 이 모양의 아이디.
	//==============================================================================
	pub fn get_id(&self) -> ShapeId2D {
		self.id
	}

	//==============================================================================
	/// 붙은 몸의 아이디 반환.
	///
	/// # 돌려줌
	/// 몸 아이디.
	//==============================================================================
	pub fn get_body_id(&self) -> BodyId2D {
		self.body_id
	}

	//==============================================================================
	/// 모양의 종류 반환.
	///
	/// # 돌려줌
	/// 종류.
	//==============================================================================
	pub fn get_type(&self) -> ShapeType2D {
		self.shape_type
	}

	//==============================================================================
	/// 모양 반환. (몸 기준 좌표의 복사본)
	///
	/// # 돌려줌
	/// 원, 캡슐, 선분, 볼록 다각형 가운데 하나.
	//==============================================================================
	pub fn get_geometry(&self) -> ShapeGeometry2D {
		match self.shape_type {
			ShapeType2D::Circle => ShapeGeometry2D::Circle(Circle2D::create(Vector2::create(self.center_x, self.center_y), self.radius)),
			ShapeType2D::Capsule => ShapeGeometry2D::Capsule(Capsule2D::create(Vector2::create(self.vertex_x[0], self.vertex_y[0]), Vector2::create(self.vertex_x[1], self.vertex_y[1]), self.radius)),
			ShapeType2D::Segment => ShapeGeometry2D::Segment(Segment2D::create(Vector2::create(self.vertex_x[0], self.vertex_y[0]), Vector2::create(self.vertex_x[1], self.vertex_y[1]))),
			ShapeType2D::Polygon => {
				let mut vertices = Vec::with_capacity(self.count);
				let mut normals = Vec::with_capacity(self.count);
				for index in 0..self.count {
					vertices.push(Vector2::create(self.vertex_x[index], self.vertex_y[index]));
					normals.push(Vector2::create(self.normal_x[index], self.normal_y[index]));
				}
				let centroid = Polygon2D::compute_centroid(&vertices);
				ShapeGeometry2D::Polygon(Polygon2D {
					vertices,
					normals,
					centroid,
					radius: self.radius,
				})
			}
		}
	}

	//==============================================================================
	/// 밀도 반환.
	///
	/// # 돌려줌
	/// 밀도.
	//==============================================================================
	pub fn get_density(&self) -> f64 {
		self.density
	}

	//==============================================================================
	/// 마찰 계수 설정. (다음 걸음부터)
	///
	/// # 인자
	/// - `friction`: 마찰 계수. (0 이상)
	//==============================================================================
	pub fn set_friction(&mut self, friction: f64) {
		if !is_usable_number(friction) {
			return;
		}
		self.friction = js_max(friction, 0.0);
	}

	//==============================================================================
	/// 마찰 계수 반환.
	///
	/// # 돌려줌
	/// 마찰 계수.
	//==============================================================================
	pub fn get_friction(&self) -> f64 {
		self.friction
	}

	//==============================================================================
	/// 반발 계수 설정. (다음 걸음부터)
	///
	/// # 인자
	/// - `restitution`: 반발 계수. (0 이상, 1 이면 튄 속력을 거의 그대로 돌려준다)
	//==============================================================================
	pub fn set_restitution(&mut self, restitution: f64) {
		if !is_usable_number(restitution) {
			return;
		}
		self.restitution = js_max(restitution, 0.0);
	}

	//==============================================================================
	/// 반발 계수 반환.
	///
	/// # 돌려줌
	/// 반발 계수.
	//==============================================================================
	pub fn get_restitution(&self) -> f64 {
		self.restitution
	}

	//==============================================================================
	/// 구름 저항 설정. (다음 걸음부터)
	///
	/// # 인자
	/// - `rolling_resistance`: 구름 저항. (0 이상, 보통 0 ~ 1, 원과 캡슐처럼 반지름이 있는 모양이 닿은 짝에만 걸린다)
	///
	/// # 예제
	/// 평지에서 멈추는 공
	/// ```rust
	/// use vanilla::{BodyDefinition2D, BodyType2D, Circle2D, PhysicsWorld2D, Segment2D, ShapeDefinition2D, Vector2, WorldDefinition2D};
	///
	/// let mut world = PhysicsWorld2D::new(&WorldDefinition2D::new(1.0));
	/// let ground_id = world.create_body(&BodyDefinition2D::new());
	/// world.create_shape(ground_id, &ShapeDefinition2D::new(), Segment2D::create(Vector2::create(-20.0, 0.0), Vector2::create(20.0, 0.0)));
	/// let mut body_definition = BodyDefinition2D::new();
	/// body_definition.body_type = BodyType2D::Dynamic;
	/// body_definition.position = Vector2::create(0.0, -0.5);
	/// body_definition.linear_velocity = Vector2::create(2.0, 0.0);
	/// let ball_id = world.create_body(&body_definition);
	/// let shape_id = world.create_shape(ball_id, &ShapeDefinition2D::new(), Circle2D::create(Vector2::create(0.0, 0.0), 0.5)).expect("shape");
	/// world.get_shape_mut(shape_id).expect("shape").set_rolling_resistance(0.1);
	/// for _ in 0..300 {
	/// 	world.step(1.0 / 60.0, 4);
	/// }
	/// assert!(world.get_body(ball_id).expect("body").get_linear_velocity().x.abs() < 0.001);
	/// ```
	//==============================================================================
	pub fn set_rolling_resistance(&mut self, rolling_resistance: f64) {
		if !is_usable_number(rolling_resistance) {
			return;
		}
		self.rolling_resistance = js_max(0.0, rolling_resistance);
	}

	//==============================================================================
	/// 구름 저항 반환.
	///
	/// # 돌려줌
	/// 구름 저항.
	//==============================================================================
	pub fn get_rolling_resistance(&self) -> f64 {
		self.rolling_resistance
	}

	//==============================================================================
	/// 표면 속도 설정. (컨베이어 벨트, 닿은 몸을 깨운다)
	///
	/// # 인자
	/// - `surface_speed`: 표면 속도. (초당 길이, 양수면 겉면이 화면에서 시계 방향으로 돌아 윗면이 오른쪽으로 간다)
	///
	/// # 예제
	/// 상자를 오른쪽으로 나르는 벨트
	/// ```rust
	/// use vanilla::{BodyDefinition2D, BodyType2D, PhysicsWorld2D, Polygon2D, ShapeDefinition2D, Vector2, WorldDefinition2D};
	///
	/// let mut world = PhysicsWorld2D::new(&WorldDefinition2D::new(1.0));
	/// let belt_id = world.create_body(&BodyDefinition2D::new());
	/// let belt_shape_id = world.create_shape(belt_id, &ShapeDefinition2D::new(), Polygon2D::make_box(20.0, 0.5)).expect("shape");
	/// world.get_shape_mut(belt_shape_id).expect("shape").set_surface_speed(2.0);
	/// let mut body_definition = BodyDefinition2D::new();
	/// body_definition.body_type = BodyType2D::Dynamic;
	/// body_definition.position = Vector2::create(0.0, -1.0);
	/// let box_id = world.create_body(&body_definition);
	/// world.create_shape(box_id, &ShapeDefinition2D::new(), Polygon2D::make_box(0.5, 0.5));
	/// for _ in 0..120 {
	/// 	world.step(1.0 / 60.0, 4);
	/// }
	/// assert!((world.get_body(box_id).expect("body").get_linear_velocity().x - 2.0).abs() < 0.01);
	/// ```
	//==============================================================================
	pub fn set_surface_speed(&mut self, surface_speed: f64) {
		if !is_usable_number(surface_speed) || self.surface_speed == surface_speed {
			return;
		}
		self.surface_speed = surface_speed;
		self.is_surface_dirty = true;
	}

	//==============================================================================
	/// 표면 속도 반환.
	///
	/// # 돌려줌
	/// 표면 속도.
	//==============================================================================
	pub fn get_surface_speed(&self) -> f64 {
		self.surface_speed
	}

	//==============================================================================
	/// 한쪽만 막는 발판으로 둘지 설정. (이미 지나가던 것은 빠져나갈 때까지 지나간다)
	///
	/// # 인자
	/// - `is_one_way`: 참이면 한쪽만 막는다.
	//==============================================================================
	pub fn set_one_way(&mut self, is_one_way: bool) {
		self.is_one_way = is_one_way;
		self.is_surface_dirty = true;
	}

	//==============================================================================
	/// 한쪽만 막는 발판인지.
	///
	/// # 돌려줌
	/// 한쪽만 막으면 참.
	//==============================================================================
	pub fn is_one_way(&self) -> bool {
		self.is_one_way
	}

	//==============================================================================
	/// 한쪽만 막는 발판이 받치는 쪽 설정.
	///
	/// # 인자
	/// - `direction`: 받치는 쪽. (몸 기준 방향, 길이는 맞춘다. 0 이면 무시)
	//==============================================================================
	pub fn set_one_way_direction(&mut self, direction: Vector2) {
		set_one_way_direction(self, direction);
		self.is_surface_dirty = true;
	}

	//==============================================================================
	/// 한쪽만 막는 발판이 받치는 쪽 반환.
	///
	/// # 돌려줌
	/// 단위 방향. (몸 기준)
	//==============================================================================
	pub fn get_one_way_direction(&self) -> Vector2 {
		Vector2::create(self.one_way_x, self.one_way_y)
	}

	//==============================================================================
	/// 센서인지.
	///
	/// # 돌려줌
	/// 센서면 true.
	//==============================================================================
	pub fn is_sensor(&self) -> bool {
		self.is_sensor
	}

	//==============================================================================
	/// 충돌 거르기 설정. (다음 걸음 앞에서 닿음을 다시 고른다)
	///
	/// # 인자
	/// - `filter`: 새 거르기.
	//==============================================================================
	pub fn set_filter(&mut self, filter: &CollisionFilter2D) {
		self.category_bits = filter.category_bits;
		self.mask_bits = filter.mask_bits;
		self.group_index = filter.group_index;
		self.is_filter_dirty = true;
	}

	//==============================================================================
	/// 충돌 거르기 반환.
	///
	/// # 돌려줌
	/// 거르기.
	//==============================================================================
	pub fn get_filter(&self) -> CollisionFilter2D {
		CollisionFilter2D {
			category_bits: self.category_bits,
			mask_bits: self.mask_bits,
			group_index: self.group_index,
		}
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

	//==============================================================================
	/// 월드 좌표의 경계 상자 반환. (마지막 걸음의 자리)
	///
	/// # 돌려줌
	/// 경계 상자.
	//==============================================================================
	pub fn get_aabb(&self) -> AABB2D {
		self.aabb
	}
}

//==============================================================================
/// 한쪽만 막는 발판의 방향을 단위 벡터로 넣기. (안에서 쓴다)
//==============================================================================
pub(crate) fn set_one_way_direction(data: &mut Shape2D, direction: Vector2) {
	if !is_usable_vector_2d(direction) {
		return;
	}
	let length = (direction.x * direction.x + direction.y * direction.y).sqrt();
	if !(length > 0.0) {
		return;
	}
	data.one_way_x = direction.x / length;
	data.one_way_y = direction.y / length;
}

//==============================================================================
/// 볼록 다각형으로 쓸 수 있는 값인지. (꼭짓점이 도는 방향, 볼록함, 법선, 안에서 쓴다)
//==============================================================================
fn is_usable_polygon(polygon: &Polygon2D) -> bool {
	let count = polygon.vertices.len();
	if count < 3 || count > PHYSICS2D_MAXIMUM_POLYGON_VERTICES || polygon.normals.len() != count {
		return false;
	}
	if !is_usable_number(polygon.radius) || polygon.radius < 0.0 || !is_usable_vector_2d(polygon.centroid) {
		return false;
	}
	for index in 0..count {
		if !is_usable_vector_2d(polygon.vertices[index]) || !is_usable_vector_2d(polygon.normals[index]) {
			return false;
		}
	}
	for index in 0..count {
		let vertex = polygon.vertices[index];
		let next_vertex = polygon.vertices[(index + 1) % count];
		let last_vertex = polygon.vertices[(index + 2) % count];
		let normal = polygon.normals[index];
		let edge_x = next_vertex.x - vertex.x;
		let edge_y = next_vertex.y - vertex.y;
		let length = (edge_x * edge_x + edge_y * edge_y).sqrt();
		let turn = edge_x * (last_vertex.y - next_vertex.y) - edge_y * (last_vertex.x - next_vertex.x);
		let alignment = normal.x * edge_y - normal.y * edge_x;
		if !(length > 0.0) || !(turn > 0.0) || !(alignment > 0.999 * length) || !(alignment < 1.001 * length) {
			return false;
		}
	}
	true
}

//==============================================================================
/// 모양 자료에 모양을 넣기. (받을 수 있는 모양이면 true)
//==============================================================================
pub(crate) fn set_shape_geometry(data: &mut Shape2D, geometry: &ShapeGeometry2D) -> bool {
	match geometry {
		ShapeGeometry2D::Circle(circle) => {
			if !(circle.radius > 0.0) || !is_usable_number(circle.radius) || !is_usable_vector_2d(circle.center) {
				return false;
			}
			data.shape_type = ShapeType2D::Circle;
			data.center_x = circle.center.x;
			data.center_y = circle.center.y;
			data.radius = circle.radius;
			data.count = 0;
			true
		}
		ShapeGeometry2D::Capsule(_) | ShapeGeometry2D::Segment(_) => {
			let (is_capsule, point1, point2, radius) = match geometry {
				ShapeGeometry2D::Capsule(capsule) => (true, capsule.center1, capsule.center2, capsule.radius),
				ShapeGeometry2D::Segment(segment) => (false, segment.point1, segment.point2, 0.0),
				_ => return false,
			};
			let axis_x = point2.x - point1.x;
			let axis_y = point2.y - point1.y;
			let length = (axis_x * axis_x + axis_y * axis_y).sqrt();
			if !is_usable_vector_2d(point1) || !is_usable_vector_2d(point2) {
				return false;
			}
			if is_capsule && (!(radius > 0.0) || !is_usable_number(radius)) {
				return false;
			}
			if !(length > 0.0) {
				return is_capsule && set_shape_geometry(data, &ShapeGeometry2D::Circle(Circle2D::create(point1, radius)));
			}
			data.shape_type = if is_capsule {
				ShapeType2D::Capsule
			}
			else {
				ShapeType2D::Segment
			};
			data.count = 2;
			data.vertex_x[0] = point1.x;
			data.vertex_y[0] = point1.y;
			data.vertex_x[1] = point2.x;
			data.vertex_y[1] = point2.y;
			data.normal_x[0] = axis_y / length;
			data.normal_y[0] = -axis_x / length;
			data.normal_x[1] = -data.normal_x[0];
			data.normal_y[1] = -data.normal_y[0];
			data.radius = radius;
			data.center_x = 0.5 * (point1.x + point2.x);
			data.center_y = 0.5 * (point1.y + point2.y);
			true
		}
		ShapeGeometry2D::Polygon(polygon) => {
			let count = polygon.vertices.len();
			if !is_usable_polygon(polygon) {
				return false;
			}
			data.shape_type = ShapeType2D::Polygon;
			data.count = count;
			for index in 0..count {
				data.vertex_x[index] = polygon.vertices[index].x;
				data.vertex_y[index] = polygon.vertices[index].y;
				data.normal_x[index] = polygon.normals[index].x;
				data.normal_y[index] = polygon.normals[index].y;
			}
			data.radius = polygon.radius;
			data.center_x = polygon.centroid.x;
			data.center_y = polygon.centroid.y;
			true
		}
	}
}

//==============================================================================
/// 모양의 질량. ([질량, 중심 x, 중심 y, 질량 중심에 대한 회전 관성])
//==============================================================================
pub(crate) fn compute_shape_mass(data: &Shape2D) -> [f64; 4] {
	let density = data.density;
	match data.shape_type {
		ShapeType2D::Circle => {
			let radius_squared = data.radius * data.radius;
			let mass = density * std::f64::consts::PI * radius_squared;
			return [mass, data.center_x, data.center_y, mass * 0.5 * radius_squared];
		}
		ShapeType2D::Segment => {
			return [0.0, data.center_x, data.center_y, 0.0];
		}
		ShapeType2D::Capsule => {
			let radius = data.radius;
			let radius_squared = radius * radius;
			let axis_x = data.vertex_x[1] - data.vertex_x[0];
			let axis_y = data.vertex_y[1] - data.vertex_y[0];
			let length = (axis_x * axis_x + axis_y * axis_y).sqrt();
			let box_mass = density * (2.0 * radius * length);
			let circle_mass = density * std::f64::consts::PI * radius_squared;
			let mass = box_mass + circle_mass;
			// 반원 둘은 각자 중심이 원 중심에서 4r / (3 파이) 만큼 바깥이다. (평행축 정리로 캡슐 중심에 옮긴다)
			let semicircle_offset = 4.0 * radius / (3.0 * std::f64::consts::PI);
			let half_length = 0.5 * length;
			let circle_inertia = circle_mass * (0.5 * radius_squared + half_length * half_length + 2.0 * half_length * semicircle_offset);
			let box_inertia = box_mass * (4.0 * radius_squared + length * length) / 12.0;
			return [mass, data.center_x, data.center_y, circle_inertia + box_inertia];
		}
		ShapeType2D::Polygon => {}
	}

	// 다각형. (둥근 반지름이 있으면 꼭짓점을 이웃 법선의 가운데 쪽으로 반지름 x 루트 2 만큼 밀어 어림한다)
	let count = data.count;
	let mut point_x = [0.0; 8];
	let mut point_y = [0.0; 8];
	for index in 0..count {
		point_x[index] = data.vertex_x[index];
		point_y[index] = data.vertex_y[index];
		if data.radius > 0.0 {
			let previous = (index + count - 1) % count;
			let middle_x = data.normal_x[previous] + data.normal_x[index];
			let middle_y = data.normal_y[previous] + data.normal_y[index];
			let middle_length = (middle_x * middle_x + middle_y * middle_y).sqrt();
			let push_distance = std::f64::consts::SQRT_2 * data.radius;
			point_x[index] += push_distance * middle_x / middle_length;
			point_y[index] += push_distance * middle_y / middle_length;
		}
	}
	let origin_x = point_x[0];
	let origin_y = point_y[0];
	let mut area = 0.0;
	let mut center_x = 0.0;
	let mut center_y = 0.0;
	let mut rotational_inertia = 0.0;
	for index in 1..count - 1 {
		let edge1_x = point_x[index] - origin_x;
		let edge1_y = point_y[index] - origin_y;
		let edge2_x = point_x[index + 1] - origin_x;
		let edge2_y = point_y[index + 1] - origin_y;
		let cross = edge1_x * edge2_y - edge1_y * edge2_x;
		let triangle_area = 0.5 * cross;
		area += triangle_area;
		center_x += triangle_area * (edge1_x + edge2_x) / 3.0;
		center_y += triangle_area * (edge1_y + edge2_y) / 3.0;
		let integral_x = edge1_x * edge1_x + edge2_x * edge1_x + edge2_x * edge2_x;
		let integral_y = edge1_y * edge1_y + edge2_y * edge1_y + edge2_y * edge2_y;
		rotational_inertia += (0.25 / 3.0 * cross) * (integral_x + integral_y);
	}
	let mass = density * area;
	center_x /= area;
	center_y /= area;
	// 첫 꼭짓점에 대한 관성을 질량 중심으로 옮긴다.
	let inertia = density * rotational_inertia - mass * (center_x * center_x + center_y * center_y);
	[mass, origin_x + center_x, origin_y + center_y, inertia]
}

//==============================================================================
/// 모양의 월드 경계 상자를 aabb 에 적기.
//==============================================================================
pub(crate) fn compute_shape_aabb(data: &Shape2D, position_x: f64, position_y: f64, cosine: f64, sine: f64, aabb: &mut AABB2D) {
	if data.shape_type == ShapeType2D::Circle {
		let center_x = cosine * data.center_x - sine * data.center_y + position_x;
		let center_y = sine * data.center_x + cosine * data.center_y + position_y;
		aabb.set(center_x - data.radius, center_y - data.radius, center_x + data.radius, center_y + data.radius);
		return;
	}
	let mut minimum_x = f64::INFINITY;
	let mut minimum_y = f64::INFINITY;
	let mut maximum_x = f64::NEG_INFINITY;
	let mut maximum_y = f64::NEG_INFINITY;
	for index in 0..data.count {
		let vertex_x = cosine * data.vertex_x[index] - sine * data.vertex_y[index] + position_x;
		let vertex_y = sine * data.vertex_x[index] + cosine * data.vertex_y[index] + position_y;
		minimum_x = js_min(minimum_x, vertex_x);
		minimum_y = js_min(minimum_y, vertex_y);
		maximum_x = js_max(maximum_x, vertex_x);
		maximum_y = js_max(maximum_y, vertex_y);
	}
	aabb.set(minimum_x - data.radius, minimum_y - data.radius, maximum_x + data.radius, maximum_y + data.radius);
}

//==============================================================================
/// 모양을 몸의 자리로 옮기기. (월드 모양과 경계 상자, 안에서 쓴다)
//==============================================================================
pub(crate) fn move_shape(data: &mut Shape2D, position_x: f64, position_y: f64, cosine: f64, sine: f64) {
	data.world_shape = fill_world_shape(data, position_x, position_y, cosine, sine);
	let mut aabb = data.aabb;
	compute_shape_aabb(data, position_x, position_y, cosine, sine, &mut aabb);
	data.aabb = aabb;
}

//==============================================================================
/// 몸 질량 중심에서 모양의 가장 먼 거리. (잠자기 속력에 쓴다)
//==============================================================================
pub(crate) fn compute_shape_extent(data: &Shape2D, local_center_x: f64, local_center_y: f64) -> f64 {
	if data.shape_type == ShapeType2D::Circle {
		let difference_x = data.center_x - local_center_x;
		let difference_y = data.center_y - local_center_y;
		return (difference_x * difference_x + difference_y * difference_y).sqrt() + data.radius;
	}
	let mut maximum_distance_squared: f64 = 0.0;
	for index in 0..data.count {
		let difference_x = data.vertex_x[index] - local_center_x;
		let difference_y = data.vertex_y[index] - local_center_y;
		maximum_distance_squared = js_max(maximum_distance_squared, difference_x * difference_x + difference_y * difference_y);
	}
	maximum_distance_squared.sqrt() + data.radius
}

//==============================================================================
/// 모양 속에 드는 원의 반지름. (안에서 쓴다, 빠른 몸인지 가르고 뚫지 않게 볼 때의 크기)
//==============================================================================
pub(crate) fn compute_shape_core_radius(data: &Shape2D) -> f64 {
	if data.count < 3 {
		return data.radius;
	}
	let mut minimum_distance = f64::MAX;
	for index in 0..data.count {
		let distance = data.normal_x[index] * (data.vertex_x[index] - data.center_x) + data.normal_y[index] * (data.vertex_y[index] - data.center_y);
		minimum_distance = js_min(minimum_distance, distance);
	}
	js_max(0.0, minimum_distance) + data.radius
}
