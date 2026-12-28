//==============================================================================
//! 3D 물리의 모양 자료. (거르기, 모양 정의, 붙은 모양)
//! - 초안: 0.4.0 뒤 기능, API 가 바뀔 수 있다. 원본 src/experimental/physics3d/shape3d.js 와 같은 API, 같은 셈이다.
//! - 원본과 다른 점: 사용자 값은 PhysicsUserData3D(Rc<dyn Any>, 견줌은 같은 값을 가리키는지)다.
//==============================================================================
use super::distance3d::{compute_distance, compute_triangle_barycentric, DistanceWork3D};
use super::geometry3d::{create_box_hull, HeightFieldData3D, ShapeGeometry3D, ShapeType3D, Sphere3D, TriangleMeshData3D};
use super::hullbuilder3d::{compute_hull_mass, HullData3D};
use super::narrowphase3d::{move_world_shape, set_world_shape_hull, WorldShape3D};
use super::physicsid3d::{BodyId3D, ShapeId3D};
use super::physicsmath3d::{is_usable_number, is_usable_rotation, is_usable_vector};
use super::trianglecollision3d::{load_height_field_triangle, load_mesh_triangle, query_height_field_triangles, query_mesh_triangles, TriangleWork3D};
use super::PhysicsUserData3D;
use crate::base::vector3::Vector3;
use crate::experimental::jsmath::{js_max, js_min};
use crate::experimental::spatial::aabb3d::AABB3D;
use std::f64::consts::PI;
use std::rc::Rc;

//==============================================================================
/// 충돌 거르기. (분류, 마스크, 무리)
/// - 두 모양은 (A 분류 & B 마스크) 와 (B 분류 & A 마스크) 가 모두 0 이 아닐 때 부딪힌다. 비트는 32 개다. (유니티의 층 32 개와 같은 수)
/// - 무리 번호가 0 이 아니고 서로 같으면 분류, 마스크보다 먼저 본다. 양수면 늘 부딪히고 음수면 늘 지나친다. (Box3D 의 groupIndex 와 같은 규칙)
///
/// # 예제
/// 플레이어와 적만 부딪히게
/// ```rust
/// use vanilla::experimental::physics3d::CollisionFilter3D;
///
/// let mut player_filter = CollisionFilter3D::new();
/// player_filter.category_bits = 0x0002;
/// player_filter.mask_bits = 0x0004;
/// let mut enemy_filter = CollisionFilter3D::new();
/// enemy_filter.category_bits = 0x0004;
/// enemy_filter.mask_bits = 0x0002;
/// assert!(player_filter.should_collide(&enemy_filter));
/// assert!(!player_filter.should_collide(&player_filter));
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CollisionFilter3D {
	/// 이 모양의 분류 비트. (기본 1)
	pub category_bits: u32,
	/// 부딪힐 분류 비트. (기본 모두)
	pub mask_bits: u32,
	/// 무리 번호. (0 이면 쓰지 않는다)
	pub group_index: i32,
}

impl Default for CollisionFilter3D {
	//==============================================================================
	/// 기본값. (new 와 같다)
	//==============================================================================
	fn default() -> CollisionFilter3D {
		CollisionFilter3D::new()
	}
}

impl CollisionFilter3D {
	//==============================================================================
	/// 생성. (분류 1, 마스크 모두, 무리 0)
	///
	/// # 돌려줌
	/// 새 거르기.
	//==============================================================================
	pub fn new() -> CollisionFilter3D {
		CollisionFilter3D {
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
	pub fn should_collide(&self, other: &CollisionFilter3D) -> bool {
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
/// - (모양 분류 & 질의 마스크) 와 (모양 마스크 & 질의 분류) 가 모두 0 이 아닌 모양만 찾는다. (Box3D 의 b2QueryFilter 와 같다)
///
/// # 예제
/// 2 번 분류만 찾는 질의
/// ```rust
/// use vanilla::experimental::physics3d::QueryFilter3D;
///
/// let mut query_filter = QueryFilter3D::new();
/// query_filter.mask_bits = 0x0002;
/// assert_eq!(query_filter.category_bits, 1);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QueryFilter3D {
	/// 질의의 분류 비트. (기본 1)
	pub category_bits: u32,
	/// 찾을 분류 비트. (기본 모두)
	pub mask_bits: u32,
}

impl Default for QueryFilter3D {
	//==============================================================================
	/// 기본값. (new 와 같다)
	//==============================================================================
	fn default() -> QueryFilter3D {
		QueryFilter3D::new()
	}
}

impl QueryFilter3D {
	//==============================================================================
	/// 생성. (분류 1, 마스크 모두)
	///
	/// # 돌려줌
	/// 새 질의 거르기.
	//==============================================================================
	pub fn new() -> QueryFilter3D {
		QueryFilter3D {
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
/// use vanilla::experimental::physics3d::ShapeDefinition3D;
///
/// let mut shape_definition = ShapeDefinition3D::new();
/// shape_definition.density = 2.0;
/// shape_definition.restitution = 0.8;
/// assert_eq!(shape_definition.friction, 0.6);
/// assert!(!shape_definition.is_sensor);
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq)]
pub struct ShapeDefinition3D {
	/// 밀도. (부피당 질량, 기본 1)
	pub density: f64,
	/// 마찰 계수. (기본 0.6, 두 모양의 값은 곱의 제곱근으로 섞는다)
	pub friction: f64,
	/// 반발 계수. (기본 0, 두 모양의 값은 큰 쪽을 쓴다)
	pub restitution: f64,
	/// 구름 저항. (보통 0 ~ 1, 기본 0 이면 구르는 공과 캡슐이 평지에서 멈추지 않는다. 두 모양의 값은 큰 쪽을 쓰고, 버티는 돌림힘의 한도는 이 값 x 두 모양의 반지름 가운데 큰 것 x 누르는 힘이다. 반지름은 공과 캡슐만 있다)
	pub rolling_resistance: f64,
	/// 충돌 거르기.
	pub filter: CollisionFilter3D,
	/// 센서인지. (부딪히지 않고 겹침 사건만 낸다, 기본 false)
	pub is_sensor: bool,
	/// 센서에 들어가고 나갈 때 사건을 낼지. (기본 true)
	pub enable_sensor_events: bool,
	/// 닿기 시작과 끝 사건을 낼지. (기본 true)
	pub enable_contact_events: bool,
	/// 세게 부딪힌 사건을 낼지. (기본 false, 두 모양 가운데 하나만 켜도 낸다)
	pub enable_hit_events: bool,
	/// 사용자 값.
	pub user_data: PhysicsUserData3D,
}

impl Default for ShapeDefinition3D {
	//==============================================================================
	/// 기본값. (new 와 같다)
	//==============================================================================
	fn default() -> ShapeDefinition3D {
		ShapeDefinition3D::new()
	}
}

impl ShapeDefinition3D {
	//==============================================================================
	/// 생성. (밀도 1, 마찰 0.6, 반발 0, 구름 저항 0)
	///
	/// # 돌려줌
	/// 새 정의.
	//==============================================================================
	pub fn new() -> ShapeDefinition3D {
		ShapeDefinition3D {
			density: 1.0,
			friction: 0.6,
			restitution: 0.0,
			rolling_resistance: 0.0,
			filter: CollisionFilter3D::new(),
			is_sensor: false,
			enable_sensor_events: true,
			enable_contact_events: true,
			enable_hit_events: false,
			user_data: PhysicsUserData3D::default(),
		}
	}
}

//==============================================================================
/// 모양. (몸에 붙은 충돌 모양 하나)
/// - PhysicsWorld3D::create_shape 로 만들고 get_shape(shape_id) 로 얻는다.
///
/// # 예제
/// 모양의 재질 바꾸기
/// ```rust
/// use vanilla::Vector3;
/// use vanilla::experimental::physics3d::{BodyDefinition3D, PhysicsWorld3D, ShapeDefinition3D, ShapeType3D, Sphere3D, WorldDefinition3D};
///
/// let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
/// let body_id = world.create_body(&BodyDefinition3D::new());
/// let shape_id = world.create_shape(body_id, &ShapeDefinition3D::new(), Sphere3D::create(Vector3::zero(), 2.0)).expect("shape");
/// let shape = world.get_shape_mut(shape_id).expect("shape");
/// shape.set_friction(0.2);
/// shape.set_restitution(0.5);
/// assert_eq!(shape.get_type(), ShapeType3D::Sphere);
/// assert_eq!(shape.get_friction(), 0.2);
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct Shape3D {
	pub(crate) id: ShapeId3D,
	pub(crate) body_id: BodyId3D,
	pub(crate) body_index: usize,
	pub(crate) shape_type: ShapeType3D,
	pub(crate) geometry: ShapeGeometry3D,
	/// 볼록 모양의 월드 자리.
	pub(crate) world_shape: WorldShape3D,
	/// 메시와 높이판.
	pub(crate) mesh: Option<Rc<TriangleMeshData3D>>,
	pub(crate) height_field: Option<Rc<HeightFieldData3D>>,
	/// 몸 기준 상자. (최소 셋, 최대 셋)
	pub(crate) local_bounds: [f64; 6],
	/// 마지막으로 옮긴 몸 원점과 회전.
	pub(crate) position_x: f64,
	pub(crate) position_y: f64,
	pub(crate) position_z: f64,
	pub(crate) matrix: [f64; 9],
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
	pub(crate) user_data: PhysicsUserData3D,
	pub(crate) proxy_id: usize,
	pub(crate) aabb: AABB3D,
	pub(crate) fat_aabb: AABB3D,
	pub(crate) is_filter_dirty: bool,
}

impl Shape3D {
	//==============================================================================
	/// 빈 모양 자료. (월드가 채운다)
	//==============================================================================
	pub(crate) fn new_empty() -> Shape3D {
		Shape3D {
			id: ShapeId3D::new(0, 0),
			body_id: BodyId3D::new(0, 0),
			body_index: 0,
			shape_type: ShapeType3D::Sphere,
			geometry: ShapeGeometry3D::Sphere(Sphere3D::new()),
			world_shape: WorldShape3D::new(),
			mesh: None,
			height_field: None,
			local_bounds: [0.0; 6],
			position_x: 0.0,
			position_y: 0.0,
			position_z: 0.0,
			matrix: [0.0; 9],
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
			user_data: PhysicsUserData3D::default(),
			proxy_id: 0,
			aabb: AABB3D::new(),
			fat_aabb: AABB3D::new(),
			is_filter_dirty: false,
		}
	}

	//==============================================================================
	/// 두 쪽 다 막는 메시인지.
	//==============================================================================
	pub(crate) fn is_double_sided_mesh(&self) -> bool {
		match &self.mesh {
			Some(mesh) => mesh.is_double_sided,
			None => false,
		}
	}

	//==============================================================================
	/// 아이디 반환.
	///
	/// # 돌려줌
	/// 이 모양의 아이디.
	//==============================================================================
	pub fn get_id(&self) -> ShapeId3D {
		self.id
	}

	//==============================================================================
	/// 붙은 몸의 아이디 반환.
	///
	/// # 돌려줌
	/// 몸 아이디.
	//==============================================================================
	pub fn get_body_id(&self) -> BodyId3D {
		self.body_id
	}

	//==============================================================================
	/// 모양의 종류 반환.
	///
	/// # 돌려줌
	/// 종류.
	//==============================================================================
	pub fn get_type(&self) -> ShapeType3D {
		self.shape_type
	}

	//==============================================================================
	/// 모양 반환. (몸 기준 좌표, 만들 때 넘긴 것)
	///
	/// # 돌려줌
	/// 모양의 복사본.
	//==============================================================================
	pub fn get_geometry(&self) -> ShapeGeometry3D {
		self.geometry.clone()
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
	/// - `rolling_resistance`: 구름 저항. (0 이상, 보통 0 ~ 1, 공과 캡슐이 닿은 짝에만 걸린다)
	///
	/// # 예제
	/// 평지에서 멈추는 공
	/// ```rust
	/// use vanilla::{Quaternion, Vector3};
	/// use vanilla::experimental::physics3d::{BodyDefinition3D, BodyType3D, Box3D, PhysicsWorld3D, ShapeDefinition3D, Sphere3D, WorldDefinition3D};
	///
	/// let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
	/// let ground_id = world.create_body(&BodyDefinition3D::new());
	/// world.create_shape(ground_id, &ShapeDefinition3D::new(), Box3D::make_offset_box(20.0, 0.5, 20.0, Vector3::create(0.0, -0.5, 0.0), Quaternion::identity()));
	/// let mut body_definition = BodyDefinition3D::new();
	/// body_definition.body_type = BodyType3D::Dynamic;
	/// body_definition.position = Vector3::create(0.0, 0.5, 0.0);
	/// body_definition.linear_velocity = Vector3::create(2.0, 0.0, 0.0);
	/// let ball_id = world.create_body(&body_definition);
	/// let shape_id = world.create_shape(ball_id, &ShapeDefinition3D::new(), Sphere3D::create(Vector3::zero(), 0.5)).expect("shape");
	/// world.get_shape_mut(shape_id).expect("shape").set_rolling_resistance(0.1);
	/// for _ in 0..300 {
	/// 	world.step(1.0 / 60.0, 4);
	/// }
	/// assert!(world.get_body(ball_id).expect("body").get_linear_velocity().length() < 0.001);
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
	pub fn set_filter(&mut self, filter: &CollisionFilter3D) {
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
	pub fn get_filter(&self) -> CollisionFilter3D {
		CollisionFilter3D {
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

	//==============================================================================
	/// 월드 좌표의 경계 상자 반환. (마지막 걸음의 자리)
	///
	/// # 돌려줌
	/// 경계 상자.
	//==============================================================================
	pub fn get_aabb(&self) -> AABB3D {
		self.aabb
	}

	//==============================================================================
	/// 월드 점에서 이 모양까지 가장 가까운 점 반환. (마지막 걸음의 자리)
	///
	/// # 인자
	/// - `world_point`: 월드 점.
	///
	/// # 돌려줌
	/// 모양의 겉이나 속의 점. (점이 모양 속이면 그 점, 메시와 높이판은 겉면만 본다)
	//==============================================================================
	pub fn get_closest_point(&self, world_point: Vector3) -> Vector3 {
		let mut work = DistanceWork3D::default();
		let mut triangle = TriangleWork3D::new();
		find_closest_point_on_shape(self, world_point.x, world_point.y, world_point.z, f64::MAX, &mut triangle, &mut work);
		Vector3::create(work.point_ax, work.point_ay, work.point_az)
	}
}

//==============================================================================
/// 모양 자료에 모양을 넣기. (받을 수 없는 모양이면 false)
//==============================================================================
pub(crate) fn set_shape_geometry(data: &mut Shape3D, geometry: &ShapeGeometry3D) -> bool {
	match geometry {
		ShapeGeometry3D::Sphere(sphere) => {
			if !(sphere.radius > 0.0) || !is_usable_number(sphere.radius) || !is_usable_vector(sphere.center) {
				return false;
			}
			set_round_geometry(data, ShapeType3D::Sphere, sphere.center, sphere.center, sphere.radius);
		}
		ShapeGeometry3D::Capsule(capsule) => {
			if !(capsule.radius > 0.0) || !is_usable_number(capsule.radius) || !is_usable_vector(capsule.center1) || !is_usable_vector(capsule.center2) {
				return false;
			}
			let shape_type = if capsule.center1 == capsule.center2 {
				ShapeType3D::Sphere
			}
			else {
				ShapeType3D::Capsule
			};
			set_round_geometry(data, shape_type, capsule.center1, capsule.center2, capsule.radius);
		}
		ShapeGeometry3D::Box(geometry_box) => {
			if !(geometry_box.half_width > 0.0) || !(geometry_box.half_height > 0.0) || !(geometry_box.half_depth > 0.0) {
				return false;
			}
			if !is_usable_number(geometry_box.half_width) || !is_usable_number(geometry_box.half_height) || !is_usable_number(geometry_box.half_depth) || !is_usable_vector(geometry_box.center) || !is_usable_rotation(geometry_box.rotation) {
				return false;
			}
			data.shape_type = ShapeType3D::Box;
			let hull = create_box_hull(geometry_box);
			set_world_shape_hull(&mut data.world_shape, ShapeType3D::Box, Rc::new(hull), 0.0);
			data.world_shape.half_width = geometry_box.half_width;
			data.world_shape.half_height = geometry_box.half_height;
			data.world_shape.half_depth = geometry_box.half_depth;
		}
		ShapeGeometry3D::ConvexHull(convex_hull) => {
			data.shape_type = ShapeType3D::ConvexHull;
			set_world_shape_hull(&mut data.world_shape, ShapeType3D::ConvexHull, convex_hull.hull.clone(), 0.0);
		}
		ShapeGeometry3D::TriangleMesh(triangle_mesh) => {
			data.shape_type = ShapeType3D::TriangleMesh;
			data.local_bounds.copy_from_slice(&triangle_mesh.data.node_bounds[..6]);
			data.mesh = Some(triangle_mesh.data.clone());
		}
		ShapeGeometry3D::HeightField(height_field) => {
			data.shape_type = ShapeType3D::HeightField;
			let field = &height_field.data;
			data.local_bounds = [0.0, field.minimum_height, 0.0, (field.column_count - 1) as f64 * field.cell_width, field.maximum_height, (field.row_count - 1) as f64 * field.cell_depth];
			data.height_field = Some(field.clone());
		}
	}
	data.geometry = geometry.clone();
	true
}

//==============================================================================
/// 공과 캡슐 넣기. (점 하나나 둘의 다면체 자료로 둔다)
//==============================================================================
fn set_round_geometry(data: &mut Shape3D, shape_type: ShapeType3D, center1: Vector3, center2: Vector3, radius: f64) {
	data.shape_type = shape_type;
	let mut vertices = vec![center1.x, center1.y, center1.z];
	if shape_type == ShapeType3D::Capsule {
		vertices.extend_from_slice(&[center2.x, center2.y, center2.z]);
	}
	let hull = HullData3D {
		vertex_count: vertices.len() / 3,
		vertices,
		face_starts: vec![0],
		..HullData3D::default()
	};
	set_world_shape_hull(&mut data.world_shape, shape_type, Rc::new(hull), radius);
}

//==============================================================================
/// 모양의 질량. ([질량, 중심 xyz, 중심에 대한 xx yy zz xy xz yz], 메시와 높이판은 0)
//==============================================================================
pub(crate) fn compute_shape_mass(data: &Shape3D) -> [f64; 10] {
	let shape = &data.world_shape;
	let density = data.density;
	if data.shape_type == ShapeType3D::TriangleMesh || data.shape_type == ShapeType3D::HeightField {
		return [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
	}
	let vertices = &shape.hull.vertices;
	let radius = shape.radius;
	if data.shape_type == ShapeType3D::Sphere {
		let mass = density * (4.0 / 3.0) * PI * radius * radius * radius;
		let inertia = 0.4 * mass * radius * radius;
		return [mass, vertices[0], vertices[1], vertices[2], inertia, inertia, inertia, 0.0, 0.0, 0.0];
	}
	if data.shape_type == ShapeType3D::Capsule {
		// 원기둥과 반구 둘. (축을 따라, 축에 수직으로)
		let axis_x = vertices[3] - vertices[0];
		let axis_y = vertices[4] - vertices[1];
		let axis_z = vertices[5] - vertices[2];
		let length = (axis_x * axis_x + axis_y * axis_y + axis_z * axis_z).sqrt();
		let cylinder_mass = density * PI * radius * radius * length;
		let sphere_mass = density * (4.0 / 3.0) * PI * radius * radius * radius;
		let axial = 0.5 * cylinder_mass * radius * radius + 0.4 * sphere_mass * radius * radius;
		let lateral = cylinder_mass * (length * length / 12.0 + 0.25 * radius * radius) + sphere_mass * (0.4 * radius * radius + 0.375 * radius * length + 0.25 * length * length);
		let unit_x = axis_x / length;
		let unit_y = axis_y / length;
		let unit_z = axis_z / length;
		let difference = axial - lateral;
		return [
			cylinder_mass + sphere_mass, 0.5 * (vertices[0] + vertices[3]), 0.5 * (vertices[1] + vertices[4]), 0.5 * (vertices[2] + vertices[5]),
			lateral + difference * unit_x * unit_x, lateral + difference * unit_y * unit_y, lateral + difference * unit_z * unit_z,
			difference * unit_x * unit_y, difference * unit_x * unit_z, difference * unit_y * unit_z,
		];
	}
	let mut mass_data = compute_hull_mass(&shape.hull);
	for index in 0..10 {
		if index == 0 || index > 3 {
			mass_data[index] = mass_data[index] * density;
		}
	}
	mass_data
}

//==============================================================================
/// 모양을 몸 자리로 옮기고 월드 상자를 고치기.
//==============================================================================
pub(crate) fn move_shape(data: &mut Shape3D, position_x: f64, position_y: f64, position_z: f64, matrix: &[f64]) {
	if data.shape_type == ShapeType3D::TriangleMesh || data.shape_type == ShapeType3D::HeightField {
		data.position_x = position_x;
		data.position_y = position_y;
		data.position_z = position_z;
		for index in 0..9 {
			data.matrix[index] = matrix[index];
		}
		let bounds = &data.local_bounds;
		let center_x = 0.5 * (bounds[0] + bounds[3]);
		let center_y = 0.5 * (bounds[1] + bounds[4]);
		let center_z = 0.5 * (bounds[2] + bounds[5]);
		let extent_x = 0.5 * (bounds[3] - bounds[0]);
		let extent_y = 0.5 * (bounds[4] - bounds[1]);
		let extent_z = 0.5 * (bounds[5] - bounds[2]);
		let world_x = matrix[0] * center_x + matrix[1] * center_y + matrix[2] * center_z + position_x;
		let world_y = matrix[3] * center_x + matrix[4] * center_y + matrix[5] * center_z + position_y;
		let world_z = matrix[6] * center_x + matrix[7] * center_y + matrix[8] * center_z + position_z;
		let world_extent_x = matrix[0].abs() * extent_x + matrix[1].abs() * extent_y + matrix[2].abs() * extent_z;
		let world_extent_y = matrix[3].abs() * extent_x + matrix[4].abs() * extent_y + matrix[5].abs() * extent_z;
		let world_extent_z = matrix[6].abs() * extent_x + matrix[7].abs() * extent_y + matrix[8].abs() * extent_z;
		data.aabb.set(world_x - world_extent_x, world_y - world_extent_y, world_z - world_extent_z, world_x + world_extent_x, world_y + world_extent_y, world_z + world_extent_z);
		return;
	}
		move_world_shape(&mut data.world_shape, position_x, position_y, position_z, matrix);
	write_world_shape_bounds(&data.world_shape, &mut data.aabb);
}

//==============================================================================
/// 월드로 옮긴 볼록 모양의 상자 쓰기.
//==============================================================================
pub(crate) fn write_world_shape_bounds(shape: &WorldShape3D, aabb: &mut AABB3D) {
	let vertices = &shape.vertices;
	let mut min_x = vertices[0];
	let mut min_y = vertices[1];
	let mut min_z = vertices[2];
	let mut max_x = vertices[0];
	let mut max_y = vertices[1];
	let mut max_z = vertices[2];
	for index in 1..shape.vertex_count {
		let x = vertices[index * 3];
		let y = vertices[index * 3 + 1];
		let z = vertices[index * 3 + 2];
		if x < min_x {
			min_x = x;
		}
		if y < min_y {
			min_y = y;
		}
		if z < min_z {
			min_z = z;
		}
		if x > max_x {
			max_x = x;
		}
		if y > max_y {
			max_y = y;
		}
		if z > max_z {
			max_z = z;
		}
	}
	let radius = shape.radius;
	aabb.set(min_x - radius, min_y - radius, min_z - radius, max_x + radius, max_y + radius, max_z + radius);
}

//==============================================================================
/// 몸 기준 점에서 모양의 가장 먼 곳까지의 거리.
//==============================================================================
pub(crate) fn compute_shape_extent(data: &Shape3D, center_x: f64, center_y: f64, center_z: f64) -> f64 {
	let mut maximum_squared = 0.0;
	if data.shape_type == ShapeType3D::TriangleMesh || data.shape_type == ShapeType3D::HeightField {
		for corner in 0..8 {
			let x = data.local_bounds[if (corner & 1) != 0 { 3 } else { 0 }] - center_x;
			let y = data.local_bounds[if (corner & 2) != 0 { 4 } else { 1 }] - center_y;
			let z = data.local_bounds[if (corner & 4) != 0 { 5 } else { 2 }] - center_z;
			maximum_squared = js_max(maximum_squared, x * x + y * y + z * z);
		}
		return maximum_squared.sqrt();
	}
	let hull = &data.world_shape.hull;
	for index in 0..hull.vertex_count {
		let x = hull.vertices[index * 3] - center_x;
		let y = hull.vertices[index * 3 + 1] - center_y;
		let z = hull.vertices[index * 3 + 2] - center_z;
		maximum_squared = js_max(maximum_squared, x * x + y * y + z * z);
	}
	maximum_squared.sqrt() + data.world_shape.radius
}

//==============================================================================
/// 모양 속에 드는 공의 반지름. (얇은 것을 뚫을 만큼 빠른지 볼 때 쓴다)
//==============================================================================
pub(crate) fn compute_shape_core_radius(data: &Shape3D) -> f64 {
	if data.shape_type == ShapeType3D::Sphere || data.shape_type == ShapeType3D::Capsule {
		return data.world_shape.radius;
	}
	if data.shape_type == ShapeType3D::TriangleMesh || data.shape_type == ShapeType3D::HeightField {
		return f64::MAX;
	}
	let shape = &data.world_shape;
	let hull = &shape.hull;
	let mut minimum = f64::MAX;
	for face in 0..hull.face_count {
		let distance = hull.face_offsets[face] - (hull.face_normals[face * 3] * shape.local_center_x + hull.face_normals[face * 3 + 1] * shape.local_center_y + hull.face_normals[face * 3 + 2] * shape.local_center_z);
		minimum = js_min(minimum, distance);
	}
	minimum
}

//==============================================================================
/// 월드 상자와 겹치는 메시, 높이판 삼각형 찾기. (번호를 triangle.triangleList 에)
//==============================================================================
pub(crate) fn query_shape_triangles(data: &Shape3D, min_x: f64, min_y: f64, min_z: f64, max_x: f64, max_y: f64, max_z: f64, triangle: &mut TriangleWork3D) {
	// 월드 상자를 몸 기준 상자로. (돌린 만큼 넉넉하게)
	let matrix = &data.matrix;
	let center_x = 0.5 * (min_x + max_x) - data.position_x;
	let center_y = 0.5 * (min_y + max_y) - data.position_y;
	let center_z = 0.5 * (min_z + max_z) - data.position_z;
	let extent_x = 0.5 * (max_x - min_x);
	let extent_y = 0.5 * (max_y - min_y);
	let extent_z = 0.5 * (max_z - min_z);
	let local_x = matrix[0] * center_x + matrix[3] * center_y + matrix[6] * center_z;
	let local_y = matrix[1] * center_x + matrix[4] * center_y + matrix[7] * center_z;
	let local_z = matrix[2] * center_x + matrix[5] * center_y + matrix[8] * center_z;
	let local_extent_x = matrix[0].abs() * extent_x + matrix[3].abs() * extent_y + matrix[6].abs() * extent_z;
	let local_extent_y = matrix[1].abs() * extent_x + matrix[4].abs() * extent_y + matrix[7].abs() * extent_z;
	let local_extent_z = matrix[2].abs() * extent_x + matrix[5].abs() * extent_y + matrix[8].abs() * extent_z;
	if let Some(mesh) = &data.mesh {
		query_mesh_triangles(triangle, mesh, local_x - local_extent_x, local_y - local_extent_y, local_z - local_extent_z, local_x + local_extent_x, local_y + local_extent_y, local_z + local_extent_z);
	}
	else if let Some(height_field) = &data.height_field {
		query_height_field_triangles(triangle, height_field, local_x - local_extent_x, local_y - local_extent_y, local_z - local_extent_z, local_x + local_extent_x, local_y + local_extent_y, local_z + local_extent_z);
	}
}

//==============================================================================
/// 메시나 높이판의 삼각형을 월드로 옮기기.
//==============================================================================
pub(crate) fn load_shape_triangle(data: &Shape3D, index: usize, triangle: &mut TriangleWork3D) {
	if let Some(mesh) = &data.mesh {
		load_mesh_triangle(triangle, mesh, index, data.position_x, data.position_y, data.position_z, &data.matrix);
	}
	else if let Some(height_field) = &data.height_field {
		load_height_field_triangle(triangle, height_field, index, data.position_x, data.position_y, data.position_z, &data.matrix);
	}
}

//==============================================================================
/// 월드 점에서 모양까지 가장 가까운 점 찾기. (답은 work 의 distance, normal, pointA, 모양에서 점으로)
/// - 점이 볼록 모양 속이면 distance 는 0 이고 pointA 는 그 점이다. maximumDistance 안에 없으면 거짓이다.
//==============================================================================
pub(crate) fn find_closest_point_on_shape(data: &Shape3D, point_x: f64, point_y: f64, point_z: f64, maximum_distance: f64, triangle: &mut TriangleWork3D, work: &mut DistanceWork3D) -> bool {
	if data.shape_type == ShapeType3D::TriangleMesh || data.shape_type == ShapeType3D::HeightField {
		let mut best_distance = maximum_distance;
		let mut is_found = false;
		let mut best_x = 0.0;
		let mut best_y = 0.0;
		let mut best_z = 0.0;
		// 가까운 데부터 넓혀 가며 찾는다.
		let bounds = &data.aabb;
		let far_x = js_max((point_x - bounds.min_x).abs(), (point_x - bounds.max_x).abs());
		let far_y = js_max((point_y - bounds.min_y).abs(), (point_y - bounds.max_y).abs());
		let far_z = js_max((point_z - bounds.min_z).abs(), (point_z - bounds.max_z).abs());
		let farthest = js_min(maximum_distance, far_x + far_y + far_z);
		let mut reach = js_min(farthest, 0.0625 * (far_x + far_y + far_z));
		for _ in 0..8 {
			query_shape_triangles(data, point_x - reach, point_y - reach, point_z - reach, point_x + reach, point_y + reach, point_z + reach, triangle);
			let triangle_count = triangle.triangle_list.len();
			for list_index in 0..triangle_count {
				load_shape_triangle(data, triangle.triangle_list[list_index], triangle);
				compute_triangle_barycentric(triangle.vertices[0] - point_x, triangle.vertices[1] - point_y, triangle.vertices[2] - point_z, triangle.vertices[3] - point_x, triangle.vertices[4] - point_y, triangle.vertices[5] - point_z, triangle.vertices[6] - point_x, triangle.vertices[7] - point_y, triangle.vertices[8] - point_z, &mut triangle.barycentric);
				let closest_x = triangle.barycentric[0] * triangle.vertices[0] + triangle.barycentric[1] * triangle.vertices[3] + triangle.barycentric[2] * triangle.vertices[6];
				let closest_y = triangle.barycentric[0] * triangle.vertices[1] + triangle.barycentric[1] * triangle.vertices[4] + triangle.barycentric[2] * triangle.vertices[7];
				let closest_z = triangle.barycentric[0] * triangle.vertices[2] + triangle.barycentric[1] * triangle.vertices[5] + triangle.barycentric[2] * triangle.vertices[8];
				let delta_x = point_x - closest_x;
				let delta_y = point_y - closest_y;
				let delta_z = point_z - closest_z;
				let distance = (delta_x * delta_x + delta_y * delta_y + delta_z * delta_z).sqrt();
				if distance < best_distance || (!is_found && distance <= best_distance) {
					best_distance = distance;
					is_found = true;
					best_x = closest_x;
					best_y = closest_y;
					best_z = closest_z;
				}
			}
			if (is_found && best_distance <= reach) || reach >= farthest {
				break;
			}
			reach = js_min(farthest, 2.0 * reach);
		}
		if !is_found {
			return false;
		}
		write_closest_result(work, best_x, best_y, best_z, point_x, point_y, point_z, best_distance);
		return true;
	}
	let shape = &data.world_shape;
	triangle.scratch_normal[0] = point_x;
	triangle.scratch_normal[1] = point_y;
	triangle.scratch_normal[2] = point_z;
	compute_distance(&shape.vertices, shape.vertex_count, &triangle.scratch_normal, 1, 0.0, 0.0, 0.0, work);
	if work.distance <= shape.radius {
		write_closest_result(work, point_x, point_y, point_z, point_x, point_y, point_z, 0.0);
		return true;
	}
	let distance = work.distance - shape.radius;
	if distance > maximum_distance {
		return false;
	}
	write_closest_result(work, work.point_ax + shape.radius * work.normal_x, work.point_ay + shape.radius * work.normal_y, work.point_az + shape.radius * work.normal_z, point_x, point_y, point_z, distance);
	true
}

//==============================================================================
/// 가장 가까운 점의 답 쓰기.
//==============================================================================
fn write_closest_result(work: &mut DistanceWork3D, closest_x: f64, closest_y: f64, closest_z: f64, point_x: f64, point_y: f64, point_z: f64, distance: f64) {
	work.point_ax = closest_x;
	work.point_ay = closest_y;
	work.point_az = closest_z;
	work.point_bx = point_x;
	work.point_by = point_y;
	work.point_bz = point_z;
	work.distance = distance;
	let scale = if distance > 0.0 {
		1.0 / distance
	}
	else {
		0.0
	};
	work.normal_x = (point_x - closest_x) * scale;
	work.normal_y = (point_y - closest_y) * scale;
	work.normal_z = (point_z - closest_z) * scale;
}
