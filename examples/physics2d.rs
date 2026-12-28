//==============================================================================
// 2D 물리 예제. (원본 vanilla.js 의 examples/physics2d 와 같은 장면)
// - 좌표는 화면과 같다. x 는 오른쪽, y 는 아래로 크고 길이는 화소다. 각도는 라디안이고 양수가 화면에서 시계 방향이다.
// - 캐릭터(CharacterController2D)가 걷고 뛴다. 한쪽만 막는 발판은 아래에서 지나가고, 벨트와 움직이는 발판과 승강기는 캐릭터를 싣는다.
// - 이음매: 경첩 다리와 모터로 도는 풍차, 거리 이음매 진자, 바퀴 이음매 수레, 고정 이음매 다이빙대, 미닫이 이음매 승강기.
// - 상자 피라미드, 튀는 공, 캡슐, 둥근 육각형, 센서 칸(안에 무언가 있으면 칠한다), 광선(맞은 점과 법선), RigidBody2D 컴포넌트로 움직이는 Paint 노드.
// - 화살표 키나 A, D 로 걷고 스페이스로 뛰고 아래 키로 발판을 내려간다. 키를 누르기 전에는 정해 둔 길을 돈다.
// - 월드와 캐릭터는 고정 걸음(1/60 초, 하위 걸음 4)으로 같이 돈다. PHYSICS2D_PRESTEP=180 을 주면 처음에 180 걸음을 돌고 멈춘다. (원본 ?prestep=180, 두 엔진의 찍은 화면을 견줄 때)
// - 실행: cargo run --example physics2d
//   검증용으로 창 없이 찍으려면 PHYSICS2D_PRESTEP=180 VANILLA_CAPTURE_PATH=<폴더>/shot_{frame}.png VANILLA_CAPTURE_FRAMES=10 VANILLA_CAPTURE_EXIT=1 을 준다.
//==============================================================================

use std::cell::RefCell;
use std::rc::Rc;
use vanilla::{
	BodyDefinition2D, BodyId2D, BodyType2D, Capsule2D, ChainDefinition2D, CharacterCollision2D, CharacterController2D, Circle2D, Color, DistanceJointDefinition2D, Engine, EngineConfiguration, FixedStepper, Graphic, HingeJointDefinition2D, JointId2D, Paint, PhysicsDebugDraw2D,
	PhysicsMath2D, PhysicsWorld2D, Pivot, Polygon2D, QueryFilter2D, Rect, RigidBody2D, Scene, SceneBase, Segment2D, ShapeDefinition2D, SliderJointDefinition2D, Text, TextAlign, Vector2, WeldJointDefinition2D, WheelJointDefinition2D, WorldDefinition2D,
};

//==============================================================================
// 전역 상수 목록.
//==============================================================================
// 화면 크기. (기준 해상도)
const VIEW_WIDTH: f64 = 1280.0;
const VIEW_HEIGHT: f64 = 720.0;
// 1 미터의 화소 수. (중력은 기본값 (0, 10) 미터라 화면 아래로 500 화소)
const PIXELS_PER_METER: f64 = 50.0;
// 한 걸음의 시간과 하위 걸음 수.
const STEP_SECONDS: f64 = 1.0 / 60.0;
const SUB_STEP_COUNT: u32 = 4;
// 움직이는 발판, 승강기, 수레가 방향을 바꾸는 걸음 수.
const TURN_STEPS: u32 = 120;
const PLATFORM_SPEED: f64 = 80.0;
const LIFT_SPEED: f64 = 90.0;
const CART_SPEED: f64 = 6.0;
// 바닥의 높이와 벨트.
const GROUND_Y: f64 = 640.0;
const BELT_CENTER: Vector2 = Vector2::create(320.0, 638.0);
const BELT_HALF_SIZE: Vector2 = Vector2::create(70.0, 6.0);
const BELT_SPEED: f64 = 100.0;
// 한쪽만 막는 발판. (가운데 x, y, 반 너비)
const ONE_WAY_PLATFORMS: [[f64; 3]; 3] = [[330.0, 535.0, 60.0], [200.0, 440.0, 60.0], [370.0, 335.0, 70.0]];
const ONE_WAY_HALF_HEIGHT: f64 = 5.0;
// 광선.
const RAY_ORIGIN: Vector2 = Vector2::create(60.0, 180.0);
const RAY_TRANSLATION: Vector2 = Vector2::create(600.0, 440.0);
// 센서 칸.
const SENSOR_CENTER: Vector2 = Vector2::create(1080.0, 600.0);
const SENSOR_HALF_SIZE: Vector2 = Vector2::create(40.0, 40.0);
// 캐릭터. (화소, 화소/초)
const CHARACTER_RADIUS: f64 = 13.0;
const CHARACTER_HEIGHT: f64 = 48.0;
const CHARACTER_START: Vector2 = Vector2::create(260.0, 600.0);
const WALK_SPEED: f64 = 180.0;
const JUMP_SPEED: f64 = 500.0;
const FALL_ACCELERATION: f64 = 1000.0;
const PUSH_FORCE: f64 = 900000.0;
const CHARACTER_WEIGHT: f64 = 600000.0;
// 키를 누르기 전에 도는 길. (목표 x 와 발의 높이, x 가 0 이면 움직이는 발판, 마지막 값은 뛰어서 가는지)
const TOUR_POINTS: [(f64, f64, bool); 12] = [
	(330.0, 530.0, true),
	(200.0, 435.0, true),
	(350.0, 330.0, true),
	(425.0, 330.0, false),
	(560.0, 340.0, true),
	(735.0, 330.0, true),
	(0.0, 330.0, true),
	(1190.0, 325.0, true),
	(1100.0, 640.0, false),
	(860.0, 640.0, false),
	(680.0, 640.0, false),
	(300.0, 632.0, false),
];
const TOUR_TIMEOUT_STEPS: u32 = 260;
// 색.
const BACKGROUND_COLOR: Color = Color::create(0.106, 0.122, 0.165, 1.0);
const RAY_COLOR: Color = Color::create(1.0, 0.42, 0.38, 1.0);
const SENSOR_ACTIVE_COLOR: Color = Color::create(0.30, 0.80, 0.90, 0.35);
const NODE_BOX_COLOR: Color = Color::create(1.0, 0.44, 0.38, 1.0);
const ONE_WAY_COLOR: Color = Color::create(1.0, 0.82, 0.29, 1.0);
const CHARACTER_COLOR: Color = Color::create(1.0, 0.82, 0.29, 1.0);

//==============================================================================
// 2D 물리 예제 씬.
//==============================================================================
struct Physics2DScene {
	scene_base: SceneBase,
	world: Rc<RefCell<PhysicsWorld2D>>,
	ground_id: BodyId2D,
	// 움직이는 발판. (운동학 몸)
	platform_id: BodyId2D,
	lift_joint_id: Option<JointId2D>,
	wheel_joint_id_list: Vec<JointId2D>,
	controller: CharacterController2D,
	// 캐릭터를 따라다니는 운동학 몸. (센서와 떨어지는 것들이 캐릭터를 본다)
	character_id: BodyId2D,
	fall_speed: f64,
	// 키를 누르기 전이라 정해 둔 길을 도는지.
	is_touring: bool,
	tour_index: usize,
	tour_step_count: u32,
	// 다음 걸음에 뛸지. (프레임과 걸음의 수가 달라도 놓치지 않는다)
	is_jump_requested: bool,
	step_count: u32,
	sensor_visitor_count: i64,
	prestep_count: u32,
	stepper: FixedStepper,
}

impl Physics2DScene {
	//==============================================================================
	// 생성. (prestep_count 는 처음에 돌고 멈출 걸음 수, 0 이면 멈추지 않는다)
	//==============================================================================
	fn new(prestep_count: u32) -> Physics2DScene {
		let mut world = PhysicsWorld2D::new(&WorldDefinition2D::new(PIXELS_PER_METER));
		let ground_id = world.create_body(&BodyDefinition2D::new());

		// 움직이는 발판.
		let mut platform_definition = BodyDefinition2D::new();
		platform_definition.body_type = BodyType2D::Kinematic;
		platform_definition.position = Vector2::create(815.0, 336.0);
		platform_definition.linear_velocity = Vector2::create(PLATFORM_SPEED, 0.0);
		let platform_id = world.create_body(&platform_definition);

		// 캐릭터와 그 몸. (제 몸에는 막히지 않는다)
		let mut controller = CharacterController2D::new(CHARACTER_RADIUS, CHARACTER_HEIGHT);
		controller.set_skin_width(1.0);
		controller.set_step_height(14.0);
		controller.set_ground_snap_distance(10.0);
		controller.set_foot_position(CHARACTER_START);
		let mut character_definition = BodyDefinition2D::new();
		character_definition.body_type = BodyType2D::Kinematic;
		character_definition.position = controller.get_position();
		let character_id = world.create_body(&character_definition);
		controller.set_ignored_body(Some(character_id));
		Physics2DScene {
			scene_base: SceneBase::new(),
			world: Rc::new(RefCell::new(world)),
			ground_id,
			platform_id,
			lift_joint_id: None,
			wheel_joint_id_list: Vec::new(),
			controller,
			character_id,
			fall_speed: 0.0,
			is_touring: true,
			tour_index: 0,
			tour_step_count: 0,
			is_jump_requested: false,
			step_count: 0,
			sensor_visitor_count: 0,
			prestep_count,
			stepper: FixedStepper::new(STEP_SECONDS, 5),
		}
	}

	//==============================================================================
	// 맵. (바닥과 벽, 사슬 비탈, 벨트, 한쪽만 막는 발판, 움직이는 발판, 센서 칸)
	//==============================================================================
	fn create_map(&mut self) {
		let world = &mut *self.world.borrow_mut();
		let shape_definition = ShapeDefinition2D::new();
		world.create_shape(self.ground_id, &shape_definition, Segment2D::create(Vector2::create(220.0, GROUND_Y), Vector2::create(1240.0, GROUND_Y)));
		world.create_shape(self.ground_id, &shape_definition, Segment2D::create(Vector2::create(1240.0, GROUND_Y), Vector2::create(1240.0, 130.0)));
		let mut chain_definition = ChainDefinition2D::new();
		chain_definition.points = vec![Vector2::create(40.0, 130.0), Vector2::create(40.0, 470.0), Vector2::create(110.0, 560.0), Vector2::create(220.0, GROUND_Y)];
		world.create_chain(self.ground_id, &chain_definition);
		world.create_shape(self.ground_id, &shape_definition, Polygon2D::make_offset_box(30.0, 5.0, Vector2::create(730.0, 335.0), 0.0));

		// 벨트. (윗면이 화면 오른쪽으로 나른다)
		let mut belt_definition = ShapeDefinition2D::new();
		belt_definition.surface_speed = BELT_SPEED;
		world.create_shape(self.ground_id, &belt_definition, Polygon2D::make_offset_box(BELT_HALF_SIZE.x, BELT_HALF_SIZE.y, BELT_CENTER, 0.0));

		// 한쪽만 막는 발판. (받치는 쪽은 처음 값이 위다)
		let mut one_way_definition = ShapeDefinition2D::new();
		one_way_definition.is_one_way = true;
		for [x, y, half_width] in ONE_WAY_PLATFORMS {
			world.create_shape(self.ground_id, &one_way_definition, Polygon2D::make_offset_box(half_width, ONE_WAY_HALF_HEIGHT, Vector2::create(x, y), 0.0));
		}
		world.create_shape(self.platform_id, &shape_definition, Polygon2D::make_box(45.0, 6.0));

		// 센서 칸.
		let mut sensor_definition = ShapeDefinition2D::new();
		sensor_definition.is_sensor = true;
		let sensor_body_id = world.create_body(&BodyDefinition2D::new());
		world.create_shape(sensor_body_id, &sensor_definition, Polygon2D::make_offset_box(SENSOR_HALF_SIZE.x, SENSOR_HALF_SIZE.y, SENSOR_CENTER, 0.0));
	}

	//==============================================================================
	// 이음매로 지은 것. (경첩 다리와 풍차, 거리 이음매 진자, 바퀴 이음매 수레, 고정 이음매 다이빙대, 미닫이 이음매 승강기)
	// - 거리와 바퀴 이음매는 몸의 자리로 적고, 나머지는 set_world_frame 으로 월드의 자리 하나에서 두 몸의 값을 얻는다.
	//==============================================================================
	fn create_machines(&mut self) {
		let world = &mut *self.world.borrow_mut();
		let shape_definition = ShapeDefinition2D::new();

		// 다리. (판 열 장을 경첩 열하나로 잇는다)
		let plank_count = 10;
		let mut previous_id = self.ground_id;
		for index in 0..=plank_count {
			let mut next_id = self.ground_id;
			if index < plank_count {
				next_id = create_dynamic_body(world, 453.0 + index as f64 * 26.0, 333.0, 0.0);
				world.create_shape(next_id, &shape_definition, Polygon2D::make_box(13.0, 3.0));
			}
			let mut hinge_definition = HingeJointDefinition2D::new();
			hinge_definition.body_id_a = Some(previous_id);
			hinge_definition.body_id_b = Some(next_id);
			hinge_definition.set_world_frame(world, Vector2::create(440.0 + index as f64 * 26.0, 333.0));
			world.create_hinge_joint(&hinge_definition);
			previous_id = next_id;
		}

		// 풍차. (모터가 화면에서 시계 방향으로 돌린다)
		let windmill_id = create_dynamic_body(world, 860.0, 470.0, 0.0);
		world.create_shape(windmill_id, &shape_definition, Polygon2D::make_box(56.0, 5.0));
		world.create_shape(windmill_id, &shape_definition, Polygon2D::make_box(5.0, 56.0));
		let mut windmill_definition = HingeJointDefinition2D::new();
		windmill_definition.body_id_a = Some(self.ground_id);
		windmill_definition.body_id_b = Some(windmill_id);
		windmill_definition.set_world_frame(world, Vector2::create(860.0, 470.0));
		windmill_definition.enable_motor = true;
		windmill_definition.motor_speed = 1.5;
		windmill_definition.max_motor_torque = 50000000.0;
		world.create_hinge_joint(&windmill_definition);

		// 진자.
		let bob_id = create_dynamic_body(world, 730.0, 120.0, 0.0);
		world.create_shape(bob_id, &shape_definition, Circle2D::create(Vector2::zero(), 14.0));
		let mut pendulum_definition = DistanceJointDefinition2D::new();
		pendulum_definition.body_id_a = Some(self.ground_id);
		pendulum_definition.body_id_b = Some(bob_id);
		pendulum_definition.local_anchor_a = Vector2::create(620.0, 120.0);
		pendulum_definition.length = 110.0;
		world.create_distance_joint(&pendulum_definition);

		// 수레.
		let chassis_id = create_dynamic_body(world, 870.0, 604.0, 0.0);
		world.create_shape(chassis_id, &shape_definition, Polygon2D::make_box(40.0, 10.0));
		for offset_x in [-28.0, 28.0] {
			let wheel_id = create_dynamic_body(world, 870.0 + offset_x, 626.0, 0.0);
			world.create_shape(wheel_id, &shape_definition, Circle2D::create(Vector2::zero(), 14.0));
			let mut wheel_definition = WheelJointDefinition2D::new();
			wheel_definition.body_id_a = Some(chassis_id);
			wheel_definition.body_id_b = Some(wheel_id);
			wheel_definition.local_anchor_a = Vector2::create(offset_x, 22.0);
			wheel_definition.hertz = 4.0;
			wheel_definition.damping_ratio = 0.7;
			wheel_definition.enable_motor = true;
			wheel_definition.motor_speed = CART_SPEED;
			wheel_definition.max_motor_torque = 2000000.0;
			self.wheel_joint_id_list.extend(world.create_wheel_joint(&wheel_definition));
		}

		// 다이빙대. (각도만 부드럽게 붙들어 휜다)
		let board_id = create_dynamic_body(world, 1190.0, 330.0, 0.0);
		world.create_shape(board_id, &shape_definition, Polygon2D::make_box(50.0, 5.0));
		let mut weld_definition = WeldJointDefinition2D::new();
		weld_definition.body_id_a = Some(self.ground_id);
		weld_definition.body_id_b = Some(board_id);
		weld_definition.set_world_frame(world, Vector2::create(1240.0, 330.0));
		weld_definition.angular_hertz = 4.0;
		weld_definition.angular_damping_ratio = 0.3;
		world.create_weld_joint(&weld_definition);

		// 승강기. (축은 위쪽이라 이동 거리가 클수록 높다)
		let lift_id = create_dynamic_body(world, 1185.0, 625.0, 0.0);
		world.create_shape(lift_id, &shape_definition, Polygon2D::make_box(40.0, 6.0));
		let mut lift_definition = SliderJointDefinition2D::new();
		lift_definition.body_id_a = Some(self.ground_id);
		lift_definition.body_id_b = Some(lift_id);
		lift_definition.set_world_frame(world, Vector2::create(1185.0, 625.0), Vector2::create(0.0, -1.0));
		lift_definition.enable_motor = true;
		lift_definition.motor_speed = LIFT_SPEED;
		lift_definition.max_motor_force = 5000000.0;
		lift_definition.enable_limit = true;
		lift_definition.lower_translation = 0.0;
		lift_definition.upper_translation = 170.0;
		self.lift_joint_id = world.create_slider_joint(&lift_definition);
	}

	//==============================================================================
	// 떨어지는 것. (상자 피라미드, 튀는 공, 캡슐, 둥근 육각형)
	//==============================================================================
	fn create_props(&mut self) {
		let world = &mut *self.world.borrow_mut();
		let shape_definition = ShapeDefinition2D::new();
		let row_count = 6;
		for row in 0..row_count {
			for column in 0..row_count - row {
				let body_id = create_dynamic_body(world, 560.0 + (column as f64 - (row_count - row - 1) as f64 * 0.5) * 34.0, 623.0 - row as f64 * 34.0, 0.0);
				world.create_shape(body_id, &shape_definition, Polygon2D::make_box(16.0, 16.0));
			}
		}
		let mut ball_definition = ShapeDefinition2D::new();
		ball_definition.restitution = 0.5;
		for index in 0..6 {
			let body_id = create_dynamic_body(world, 490.0 + index as f64 * 30.0, 150.0 + (index % 3) as f64 * 40.0, 0.0);
			world.create_shape(body_id, &ball_definition, Circle2D::create(Vector2::zero(), 10.0));
		}
		let diver_id = create_dynamic_body(world, 1165.0, 180.0, 0.0);
		world.create_shape(diver_id, &ball_definition, Circle2D::create(Vector2::zero(), 12.0));
		for index in 0..2 {
			let body_id = create_dynamic_body(world, 330.0 + index as f64 * 40.0, 250.0 - index as f64 * 40.0, 0.4 * index as f64);
			world.create_shape(body_id, &shape_definition, Capsule2D::create(Vector2::create(-14.0, 0.0), Vector2::create(14.0, 0.0), 8.0));
		}
		let mut hexagon_point_list = Vec::new();
		for index in 0..6 {
			let rotation = PhysicsMath2D::compute_rotation(index as f64 * std::f64::consts::PI / 3.0);
			hexagon_point_list.push(Vector2::create(16.0 * rotation.cosine, 16.0 * rotation.sine));
		}
		let hexagon_id = create_dynamic_body(world, 560.0, 390.0, 0.2);
		if let Some(hexagon) = Polygon2D::make_polygon(&hexagon_point_list, 3.0) {
			world.create_shape(hexagon_id, &shape_definition, hexagon);
		}
	}

	//==============================================================================
	// 한 걸음. (기계의 방향을 바꾸고, 캐릭터를 옮기고, 월드를 걷는다)
	// - direction 은 걷는 쪽(-1 왼쪽, 0 멈춤, 1 오른쪽), is_dropping 은 한쪽만 막는 발판 아래로 내려갈지다.
	//==============================================================================
	fn step_world(&mut self, direction: f64, is_dropping: bool) {
		if self.step_count % TURN_STEPS == 0 {
			let side = if self.step_count / TURN_STEPS % 2 == 0 {
				1.0
			}
			else {
				-1.0
			};
			let world = &mut *self.world.borrow_mut();
			world[self.platform_id].set_linear_velocity(Vector2::create(PLATFORM_SPEED * side, 0.0));
			if let Some(lift_joint_id) = self.lift_joint_id {
				world[lift_joint_id].set_motor_speed(LIFT_SPEED * side);
			}
			for &joint_id in &self.wheel_joint_id_list {
				world[joint_id].set_motor_speed(CART_SPEED * side);
			}
		}
		// 캐릭터를 옮기고, 그 몸이 이번 걸음에 같은 자리에 닿게 한다. 걸음 뒤에는 밟은 것이 움직인 만큼 따라간다.
		let walk_direction = if self.is_touring {
			self.read_tour()
		}
		else {
			direction
		};
		self.move_character(walk_direction, is_dropping);
		let world = &mut *self.world.borrow_mut();
		world[self.character_id].set_target_transform(self.controller.get_position(), 0.0, STEP_SECONDS);
		world.step(STEP_SECONDS, SUB_STEP_COUNT);
		self.controller.follow_ground(world, STEP_SECONDS);
		self.sensor_visitor_count += world.get_sensor_begin_events().len() as i64 - world.get_sensor_end_events().len() as i64;
		self.step_count += 1;
	}

	//==============================================================================
	// 캐릭터 옮기기. (떨어지고, 뛰고, 걷고, 부딪힌 동적 몸을 민다)
	//==============================================================================
	fn move_character(&mut self, direction: f64, is_dropping: bool) {
		let world = &mut *self.world.borrow_mut();
		self.controller.set_one_way_ignored(is_dropping);
		let is_grounded = self.controller.is_grounded();
		if is_grounded {
			self.fall_speed = 0.0;
		}
		if self.is_jump_requested && is_grounded {
			self.fall_speed = -JUMP_SPEED;
		}
		self.is_jump_requested = false;
		self.fall_speed += FALL_ACCELERATION * STEP_SECONDS;
		self.controller.move_by(world, Vector2::create(direction * WALK_SPEED * STEP_SECONDS, self.fall_speed * STEP_SECONDS));
		if (self.controller.get_collisions() & CharacterCollision2D::ABOVE) != 0 {
			self.fall_speed = 0.0;
		}
		for hit in self.controller.get_hits() {
			let body_id = world[hit.shape_id].get_body_id();
			let body = &mut world[body_id];
			if body.get_type() != BodyType2D::Dynamic {
				continue;
			}
			// 아래에 있는 것은 몸무게로 누르고, 옆에 있는 것은 걷는 쪽으로 민다.
			let force = if hit.normal.y < -0.7 {
				Vector2::create(0.0, CHARACTER_WEIGHT)
			}
			else {
				Vector2::create(direction * PUSH_FORCE, 0.0)
			};
			body.apply_force(force, hit.point, true);
		}
	}

	//==============================================================================
	// 정해 둔 길. (목표 쪽으로 걷고, 높은 곳이나 막힌 곳에서 뛴다, 돌려주는 값은 걷는 쪽)
	//==============================================================================
	fn read_tour(&mut self) -> f64 {
		let foot = self.controller.get_foot_position();
		let (point_x, target_y, is_jumping) = TOUR_POINTS[self.tour_index];
		let platform_x = self.world.borrow()[self.platform_id].get_position().x;
		let target_x = if point_x == 0.0 {
			platform_x
		}
		else {
			point_x
		};
		let distance = target_x - foot.x;
		let is_grounded = self.controller.is_grounded();
		self.tour_step_count += 1;
		if (distance.abs() < 10.0 && is_grounded && (foot.y - target_y).abs() < 40.0) || self.tour_step_count > TOUR_TIMEOUT_STEPS {
			self.tour_index = (self.tour_index + 1) % TOUR_POINTS.len();
			self.tour_step_count = 0;
			return 0.0;
		}
		// 움직이는 발판은 가까이 올 때, 다이빙대는 발판이 다가갔을 때 건넌다.
		if is_grounded && foot.y < 345.0 && ((point_x == 0.0 && foot.x < 765.0 && platform_x > 860.0) || (point_x == 1190.0 && foot.x < 1060.0 && platform_x < 950.0)) {
			return 0.0;
		}
		let is_blocked = (self.controller.get_collisions() & CharacterCollision2D::SIDES) != 0;
		if is_grounded && (is_blocked || (is_jumping && self.tour_step_count < 130 && distance.abs() < 190.0 && (foot.y > target_y + 20.0 || distance.abs() > 60.0))) {
			self.is_jump_requested = true;
		}
		if distance.abs() < 6.0 {
			return 0.0;
		}
		if distance > 0.0 {
			1.0
		}
		else {
			-1.0
		}
	}

	//==============================================================================
	// 글 노드.
	//==============================================================================
	fn create_text(&mut self, position: Vector2, text_value: &str, font_size: f64) {
		let root_id = self.scene_base.get_root_id();
		let node_tree = self.scene_base.get_node_tree_mut();
		let node_id = node_tree.create_child(root_id, "text");
		let node = &mut node_tree[node_id];
		node.set_pivot(Pivot::MIDDLE_CENTER);
		node.set_local_position(position);
		node.set_content_size(Vector2::create(900.0, font_size * 1.4));
		let text = node.add_component(Text::create_with_text(text_value, font_size));
		text.set_text_color("#ffffff");
		text.set_text_align(TextAlign::Center);
	}
}

//==============================================================================
// 동적 몸 하나 만들기.
//==============================================================================
fn create_dynamic_body(world: &mut PhysicsWorld2D, x: f64, y: f64, angle: f64) -> BodyId2D {
	let mut body_definition = BodyDefinition2D::new();
	body_definition.body_type = BodyType2D::Dynamic;
	body_definition.position = Vector2::create(x, y);
	body_definition.angle = angle;
	world.create_body(&body_definition)
}

impl Scene for Physics2DScene {
	fn get_scene_base(&self) -> &SceneBase {
		&self.scene_base
	}

	fn get_scene_base_mut(&mut self) -> &mut SceneBase {
		&mut self.scene_base
	}

	//==============================================================================
	// 초기화. (맵, 이음매로 지은 것, 떨어지는 것, 캐릭터, 노드와 제목)
	//==============================================================================
	fn initialize(&mut self, _engine: &Engine) {
		self.scene_base.get_root_mut().set_content_size(Vector2::create(VIEW_WIDTH, VIEW_HEIGHT));
		self.create_map();
		self.create_machines();
		self.create_props();
		let node_body_id = {
			let world = &mut *self.world.borrow_mut();
			let node_body_id = create_dynamic_body(world, 120.0, 300.0, 0.3);
			world.create_shape(node_body_id, &ShapeDefinition2D::new(), Polygon2D::make_box(16.0, 16.0));
			let half_length = CHARACTER_HEIGHT / 2.0 - CHARACTER_RADIUS;
			world.create_shape(self.character_id, &ShapeDefinition2D::new(), Capsule2D::create(Vector2::create(0.0, -half_length), Vector2::create(0.0, half_length), CHARACTER_RADIUS));
			node_body_id
		};

		for _ in 0..self.prestep_count {
			self.step_world(0.0, false);
		}

		// RigidBody2D 로 움직이는 Paint 노드. (붙일 때 몸 자리에 놓인다)
		let root_id = self.scene_base.get_root_id();
		let node_tree = self.scene_base.get_node_tree_mut();
		let box_id = node_tree.create_child(root_id, "box");
		node_tree[box_id].set_pivot(Pivot::MIDDLE_CENTER);
		node_tree[box_id].set_content_size(Vector2::create(32.0, 32.0));
		node_tree[box_id].add_component(Paint::new()).set_color(NODE_BOX_COLOR);
		let mut rigid_body = RigidBody2D::new();
		rigid_body.set_body(self.world.clone(), node_body_id);
		node_tree[box_id].add_component(rigid_body);

		self.create_text(Vector2::create(VIEW_WIDTH / 2.0, 44.0), "PHYSICS 2D", 34.0);
		self.create_text(Vector2::create(VIEW_WIDTH / 2.0, 76.0), "arrow keys to walk, space to jump, down to drop through a platform", 17.0);
		self.create_text(Vector2::create(VIEW_WIDTH / 2.0, VIEW_HEIGHT - 28.0), "VANILLAPUNCH.COM", 17.0);
	}

	//==============================================================================
	// 갱신. (키와 손가락을 읽고, 고정 걸음으로 돈다)
	// - 손가락은 화면 왼쪽 반의 왼쪽과 오른쪽이 걷기, 오른쪽 반이 뛰기다.
	//==============================================================================
	fn tick(&mut self, time_delta: f64) {
		if self.prestep_count == 0 {
			let (is_left, is_right, is_jumping, is_dropping) = {
				let engine = Engine::get_engine().expect("engine");
				let input_manager = engine.get_input_manager();
				let mut is_left = input_manager.is_key_pressed("ArrowLeft") || input_manager.is_key_pressed("KeyA");
				let mut is_right = input_manager.is_key_pressed("ArrowRight") || input_manager.is_key_pressed("KeyD");
				let mut is_jumping = input_manager.is_key_just_pressed("Space") || input_manager.is_key_just_pressed("ArrowUp") || input_manager.is_key_just_pressed("KeyW");
				let is_dropping = input_manager.is_key_pressed("ArrowDown") || input_manager.is_key_pressed("KeyS");
				for touch_point in input_manager.get_touch_points() {
					let x = touch_point.view_position.x;
					is_left |= x < VIEW_WIDTH / 4.0;
					is_right |= x >= VIEW_WIDTH / 4.0 && x < VIEW_WIDTH / 2.0;
					is_jumping |= x >= VIEW_WIDTH / 2.0;
				}
				(is_left, is_right, is_jumping, is_dropping)
			};
			if is_left || is_right || is_jumping || is_dropping {
				self.is_touring = false;
			}
			self.is_jump_requested |= is_jumping;
			let direction = is_right as i32 as f64 - is_left as i32 as f64;
			let mut step_count = 0;
			self.stepper.advance(time_delta, |_| {
				step_count += 1;
				true
			});
			for _ in 0..step_count {
				self.step_world(direction, is_dropping);
			}
		}
		self.scene_base.tick(time_delta);
	}

	//==============================================================================
	// 이전 출력. (배경)
	//==============================================================================
	fn pre_draw(&mut self, graphic: &mut Graphic) {
		let engine = Engine::get_engine().unwrap();
		let view_manager = engine.get_view_manager();
		let canvas_native_size = view_manager.get_canvas_native_size();
		view_manager.apply_canvas_native_rect(graphic);
		graphic.set_fill_color(BACKGROUND_COLOR);
		graphic.draw_rect(Rect::create(0.0, 0.0, canvas_native_size.x, canvas_native_size.y));
		view_manager.apply_view_rect(graphic);
	}

	//==============================================================================
	// 출력. (센서 칸, 물리 모양, 발판과 벨트의 표시, 캐릭터, 광선, 노드)
	//==============================================================================
	fn draw(&mut self, graphic: &mut Graphic) {
		if self.sensor_visitor_count > 0 {
			graphic.set_fill_color(SENSOR_ACTIVE_COLOR);
			graphic.draw_rect(Rect::create(SENSOR_CENTER.x - SENSOR_HALF_SIZE.x, SENSOR_CENTER.y - SENSOR_HALF_SIZE.y, SENSOR_HALF_SIZE.x * 2.0, SENSOR_HALF_SIZE.y * 2.0));
		}
		let hit = {
			let mut world = self.world.borrow_mut();
			PhysicsDebugDraw2D::draw(&world, graphic, 2.0);
			world.cast_ray_closest(RAY_ORIGIN, RAY_TRANSLATION, &QueryFilter2D::new())
		};

		// 한쪽만 막는 발판의 받치는 면과, 벨트가 나르는 쪽으로 흐르는 눈금.
		graphic.set_stroke_color(ONE_WAY_COLOR);
		for [x, y, half_width] in ONE_WAY_PLATFORMS {
			graphic.draw_line(&[Vector2::create(x - half_width, y - ONE_WAY_HALF_HEIGHT), Vector2::create(x + half_width, y - ONE_WAY_HALF_HEIGHT)], 3.0);
		}
		let mut offset = self.step_count as f64 * BELT_SPEED * STEP_SECONDS % 20.0;
		while offset < BELT_HALF_SIZE.x * 2.0 {
			let x = BELT_CENTER.x - BELT_HALF_SIZE.x + offset;
			graphic.draw_line(&[Vector2::create(x, BELT_CENTER.y - 5.0), Vector2::create(x, BELT_CENTER.y + 1.0)], 2.0);
			offset += 20.0;
		}

		// 캐릭터. (캡슐)
		let position = self.controller.get_position();
		let half_length = CHARACTER_HEIGHT / 2.0 - CHARACTER_RADIUS;
		graphic.set_fill_color(CHARACTER_COLOR);
		graphic.draw_circle(Vector2::create(position.x, position.y - half_length), CHARACTER_RADIUS);
		graphic.draw_circle(Vector2::create(position.x, position.y + half_length), CHARACTER_RADIUS);
		graphic.draw_rect(Rect::create(position.x - CHARACTER_RADIUS, position.y - half_length, CHARACTER_RADIUS * 2.0, half_length * 2.0));

		// 광선. (맞은 점까지 선, 맞은 점의 원, 법선)
		graphic.set_stroke_color(RAY_COLOR);
		graphic.set_fill_color(RAY_COLOR);
		match hit {
			None => {
				graphic.draw_line(&[RAY_ORIGIN, Vector2::create(RAY_ORIGIN.x + RAY_TRANSLATION.x, RAY_ORIGIN.y + RAY_TRANSLATION.y)], 2.0);
			}
			Some(hit) => {
				graphic.draw_line(&[RAY_ORIGIN, hit.point], 2.0);
				graphic.draw_circle(hit.point, 5.0);
				graphic.draw_line(&[hit.point, Vector2::create(hit.point.x + hit.normal.x * 24.0, hit.point.y + hit.normal.y * 24.0)], 2.0);
			}
		}
		self.scene_base.draw(graphic);
	}
}

//==============================================================================
// 시작.
//==============================================================================
fn main() {
	vanilla_nativegraphics::install();
	let prestep_count = std::env::var("PHYSICS2D_PRESTEP").ok().and_then(|text| text.parse::<u32>().ok()).unwrap_or(0);
	let mut engine_configuration = EngineConfiguration::new();
	engine_configuration.title = String::from("Physics 2D");
	engine_configuration.auto_resize_on_window_resize = true;
	engine_configuration.reference_resolution_size = Vector2::create(VIEW_WIDTH, VIEW_HEIGHT);
	engine_configuration.use_statistics = false;
	let engine = Engine::new(engine_configuration);
	if let Err(error) = engine.run(Box::new(Physics2DScene::new(prestep_count))) {
		eprintln!("{}", error);
		std::process::exit(1);
	}
}
